use anyhow::{anyhow, ensure, Result};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path as UrlPath, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, put},
    Json, Router,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use subtle::ConstantTimeEq;
pub type Index = BTreeMap<String, String>;
pub fn digest(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}
pub fn atomic(p: &Path, b: &[u8]) -> Result<()> {
    let parent = p.parent().ok_or_else(|| anyhow!("Missing parent"))?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(b)?;
    tmp.as_file().sync_all()?;
    tmp.persist(p)?;
    Ok(())
}
fn valid_part(part: &str) -> Result<()> {
    ensure!(
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with([' ', '.'])
            && !part
                .chars()
                .any(|c| c.is_control() || "<>:\"\\|?*".contains(c)),
        "Invalid vault path"
    );
    let stem = part.split('.').next().unwrap().to_ascii_uppercase();
    ensure!(
        !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !(stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit()),
        "Reserved name"
    );
    Ok(())
}
/// Check that a relative vault path is one the server accepts, without touching the disk.
pub fn valid_name(name: &str) -> Result<()> {
    name.split('/').try_for_each(valid_part)
}
pub fn target(root: &Path, name: &str) -> Result<PathBuf> {
    let mut p = root.to_owned();
    for part in name.split('/') {
        valid_part(part)?;
        p.push(part);
        ensure!(!p.is_symlink(), "Symlinks are unsupported");
    }
    Ok(p)
}
/// Whether a file is a note. Only notes sync; pictures and other files stay on the computer
/// they are on.
pub fn is_note(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("md"))
}
/// Server folder that holds the named vaults: `<server folder>/Vaults/<name>/…`.
pub const VAULTS_DIR: &str = "Vaults";
fn is_reserved_top(first: &str) -> bool {
    first.eq_ignore_ascii_case(VAULTS_DIR)
}
/// Check a server vault name: one folder name, no slashes, at most 100 characters.
pub fn vault_name(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 100 && !name.contains('/'),
        "Enter a vault name without slashes"
    );
    valid_part(name).map_err(|_| anyhow!("That vault name can't be used as a folder name"))?;
    Ok(name)
}
pub fn index(root: &Path) -> Result<Index> {
    walk(root, false)
}
/// What [`scan`] found in a local vault folder.
#[derive(Default)]
pub struct Scan {
    pub files: Index,
    /// Files with valid names that could not be read right now (locked by another program,
    /// a symbolic link, a cloud placeholder that won't download…). Sync leaves these names
    /// alone instead of treating them as deleted.
    pub unreadable: std::collections::BTreeSet<String>,
    /// One line per file that was left out, and why.
    pub problems: Vec<String>,
    /// Every folder in the vault, as `Projects/2026/`, so empty ones can be shown too.
    pub dirs: std::collections::BTreeSet<String>,
}
/// Like [`index`], but a file that can't be read or synced is reported and skipped instead
/// of failing the whole vault. A folder that can't be listed still fails, because its files
/// would otherwise look deleted.
pub fn scan(root: &Path) -> Result<Scan> {
    let mut out = Scan::default();
    for entry in walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
    {
        let e = entry?;
        if e.file_type().is_dir() {
            if let Some(d) = e.path().strip_prefix(root).ok().and_then(|r| r.to_str()) {
                out.dirs.insert(format!("{}/", d.replace(std::path::MAIN_SEPARATOR, "/")));
            }
            continue;
        }
        let rel = e.path().strip_prefix(root)?;
        let Some(n) = rel.to_str().map(|s| s.replace(std::path::MAIN_SEPARATOR, "/")) else {
            out.problems.push(format!("{}: the name isn't valid Unicode", rel.to_string_lossy()));
            continue;
        };
        if valid_name(&n).is_err() {
            out.problems.push(format!("{n}: the name can't be synced (it contains < > : \" \\ | ? * or ends with a space or dot)"));
            continue;
        }
        let read = if e.path_is_symlink() || e.file_type().is_symlink() {
            Err(anyhow!("symbolic links can't be synced"))
        } else {
            fs::read(e.path()).map_err(Into::into)
        };
        match read {
            Ok(b) => {
                out.files.insert(n, digest(&b));
            }
            Err(err) => {
                out.problems.push(format!("{n}: {err}"));
                out.unreadable.insert(n);
            }
        }
    }
    Ok(out)
}
/// Like [`index`], but leaves out the top-level `Vaults` folder of a server root.
fn index_main(root: &Path) -> Result<Index> {
    walk(root, true)
}
fn walk(root: &Path, skip_vaults: bool) -> Result<Index> {
    let mut out = Index::new();
    for entry in walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            !n.starts_with('.') && !(skip_vaults && e.depth() == 1 && e.file_type().is_dir() && is_reserved_top(&n))
        })
    {
        let e = entry?;
        if e.file_type().is_file() {
            let n = e
                .path()
                .strip_prefix(root)?
                .to_str()
                .ok_or_else(|| anyhow!("Non Unicode path"))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            let p = target(root, &n)?;
            out.insert(n, digest(&fs::read(p)?));
        }
    }
    Ok(out)
}
/// Tells waiting clients when a vault on the server changes, so they can download the new
/// version right away instead of polling.
pub struct Feed {
    /// Random per server start, so a client never mistakes a restarted server's counter
    /// for one it has already seen.
    epoch: u64,
    gens: Mutex<std::collections::HashMap<String, u64>>,
    tx: tokio::sync::watch::Sender<()>,
}
impl Default for Feed {
    fn default() -> Self {
        Self { epoch: rand::random(), gens: Default::default(), tx: tokio::sync::watch::channel(()).0 }
    }
}
impl Feed {
    /// The current change token of one vault (`""` is the main vault).
    fn token(&self, vault: &str) -> String {
        let g = self.gens.lock().unwrap().get(vault).copied().unwrap_or(0);
        format!("{:016x}-{g}", self.epoch)
    }
    fn bump(&self, vault: &str) {
        *self.gens.lock().unwrap().entry(vault.to_owned()).or_default() += 1;
        self.tx.send_replace(());
    }
}
#[derive(Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub token: String,
    pub lock: Arc<Mutex<()>>,
    pub feed: Arc<Feed>,
    pub pairing: Arc<Pairing>,
}
/// How long a pairing code works after it is made.
pub const PAIR_TTL: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// One-time codes that let a new device fetch a token without anyone typing it: the server
/// token, or one that opens only some vaults ([`access`]).
/// A code is made by someone who already holds the token (or by the server operator at
/// start) and works once, for ten minutes. Wrong guesses pause redeeming for everyone.
#[derive(Default)]
pub struct Pairing {
    codes: Mutex<std::collections::HashMap<String, (std::time::Instant, access::Pass)>>,
    /// Recent failed redeem attempts, to slow down guessing.
    fails: Mutex<Vec<std::time::Instant>>,
}
/// Letters and digits that can't be mistaken for each other when read aloud or retyped.
const PAIR_ALPHABET: &[u8] = b"ACDEFGHJKMNPQRTUVWXY34679";
impl Pairing {
    /// A fresh code like `K7QM-9XAT` for the whole server.
    pub fn issue(&self) -> String {
        self.issue_for(access::Pass::Full)
    }
    pub fn issue_for(&self, pass: access::Pass) -> String {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        let raw: String = (0..8).map(|_| PAIR_ALPHABET[rng.gen_range(0..PAIR_ALPHABET.len())] as char).collect();
        let code = format!("{}-{}", &raw[..4], &raw[4..]);
        let mut codes = self.codes.lock().unwrap();
        codes.retain(|_, (t, _)| t.elapsed() < PAIR_TTL);
        codes.insert(raw, (std::time::Instant::now(), pass));
        code
    }
    /// Use up a code. Says what it opens; `None` when unknown, used or expired, or when too
    /// many wrong codes were tried in the last minute.
    pub fn redeem(&self, code: &str) -> Option<access::Pass> {
        let mut fails = self.fails.lock().unwrap();
        fails.retain(|t| t.elapsed() < std::time::Duration::from_secs(60));
        if fails.len() >= 10 {
            return None;
        }
        let key = normalize_pair_code(code);
        let pass = self.codes.lock().unwrap().remove(&key).filter(|(t, _)| t.elapsed() < PAIR_TTL).map(|(_, p)| p);
        if pass.is_none() {
            fails.push(std::time::Instant::now());
        }
        pass
    }
}
/// `k7qm 9xat`, `K7QM-9XAT` and `K7QM9XAT` are the same code.
pub fn normalize_pair_code(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}
impl Vault {
    pub fn new(root: PathBuf, token: String) -> Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self {
            root: root.canonicalize()?,
            token,
            lock: Default::default(),
            feed: Default::default(),
            pairing: Default::default(),
        })
    }
    pub fn auth(&self, h: &HeaderMap) -> bool {
        h.get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .is_some_and(|v| bool::from(v.as_bytes().ct_eq(self.token.as_bytes())))
    }
}
type ErrResp = (StatusCode, String);
fn bad(e: impl ToString) -> ErrResp {
    (StatusCode::BAD_REQUEST, e.to_string())
}
/// Which vault a request is for: the server's main folder, or a named vault under `Vaults/`.
enum Scope {
    Main,
    Named(String),
}
impl Scope {
    /// The key this vault's changes are counted under.
    fn key(&self) -> Result<String, ErrResp> {
        match self {
            Scope::Main => Ok(String::new()),
            Scope::Named(n) => Ok(vault_name(n).map_err(bad)?.to_owned()),
        }
    }
    fn root(&self, v: &Vault) -> Result<PathBuf, ErrResp> {
        match self {
            Scope::Main => Ok(v.root.clone()),
            Scope::Named(n) => {
                let n = vault_name(n).map_err(bad)?;
                target(&v.root, &format!("{VAULTS_DIR}/{n}")).map_err(bad)
            }
        }
    }
    fn file(&self, v: &Vault, name: &str) -> Result<PathBuf, ErrResp> {
        if matches!(self, Scope::Main) && is_reserved_top(name.split('/').next().unwrap_or("")) {
            return Err(bad("The Vaults folder is reserved for named vaults"));
        }
        let p = target(&self.root(v)?, name).map_err(bad)?;
        if matches!(self, Scope::Main) {
            // The disk may know a folder by a second name, such as Windows' short EMERAL~1 for
            // .emerald. Look at where the path really leads.
            let real = p.ancestors().find(|a| a.exists()).and_then(|a| a.canonicalize().ok());
            let first = real.as_deref().and_then(|r| r.strip_prefix(&v.root).ok()).map(|r| r.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default());
            if first.is_none_or(|f| f.starts_with('.') || is_reserved_top(&f)) {
                return Err(bad("Invalid vault path"));
            }
        }
        Ok(p)
    }
}
fn list_in(v: &Vault, h: &HeaderMap, s: Scope) -> Result<Json<Index>, ErrResp> {
    access::check_vault(v, h, &s)?;
    let _g = v.lock.lock().unwrap();
    let root = s.root(v)?;
    Ok(Json(match s {
        Scope::Main => index_main(&root).map_err(bad)?,
        // A vault nobody has written to yet is simply empty.
        Scope::Named(_) if !root.exists() => Index::new(),
        Scope::Named(_) => index(&root).map_err(bad)?,
    }))
}
#[derive(Deserialize)]
struct File {
    name: String,
    base: Option<String>,
}
fn read_in(v: &Vault, h: &HeaderMap, s: Scope, q: File) -> Result<Response, ErrResp> {
    access::check_vault(v, h, &s)?;
    let p = s.file(v, &q.name)?;
    Ok(fs::read(p).map_err(bad)?.into_response())
}
fn change(v: &Vault, h: &HeaderMap, s: Scope, q: File, b: Option<Bytes>) -> Result<StatusCode, ErrResp> {
    access::check_vault(v, h, &s)?;
    let _g = v.lock.lock().unwrap();
    let p = s.file(v, &q.name)?;
    // Files stored by an earlier version stay listed, readable and deletable: older clients
    // delete their own copy of a file that disappears from the list.
    if b.is_some() && !is_note(&q.name) {
        return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "Only Markdown notes (.md) sync".into()));
    }
    let old = match fs::read(&p) {
        Ok(b) => digest(&b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(bad(e)),
    };
    if q.base.as_ref() != Some(&old) {
        return Err((
            StatusCode::CONFLICT,
            "File changed. Reload before saving.".into(),
        ));
    }
    if let Some(bytes) = b {
        atomic(&p, &bytes).map_err(bad)?
    } else if !old.is_empty() {
        fs::remove_file(p).map_err(bad)?
    }
    v.feed.bump(&s.key()?);
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: String,
}
/// `GET …/changes?after=<token>`: answer with the vault's change token as soon as it differs
/// from `after`, or after 25 seconds with the unchanged token. Clients call it in a loop to
/// hear about other clients' uploads within a second.
async fn changes_in(v: Vault, h: HeaderMap, s: Scope, a: After) -> Result<String, ErrResp> {
    access::check_vault(&v, &h, &s)?;
    let key = s.key()?;
    let mut rx = v.feed.tx.subscribe();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(25);
    loop {
        let now = v.feed.token(&key);
        if now != a.after || tokio::time::timeout_at(deadline, rx.changed()).await.is_err() {
            return Ok(now);
        }
    }
}
async fn list(State(v): State<Vault>, h: HeaderMap) -> Result<Json<Index>, ErrResp> {
    list_in(&v, &h, Scope::Main)
}
async fn read(State(v): State<Vault>, h: HeaderMap, Query(q): Query<File>) -> Result<Response, ErrResp> {
    read_in(&v, &h, Scope::Main, q)
}
async fn write(State(v): State<Vault>, h: HeaderMap, Query(q): Query<File>, b: Bytes) -> Result<StatusCode, ErrResp> {
    change(&v, &h, Scope::Main, q, Some(b))
}
async fn remove(State(v): State<Vault>, h: HeaderMap, Query(q): Query<File>) -> Result<StatusCode, ErrResp> {
    change(&v, &h, Scope::Main, q, None)
}
async fn named_list(State(v): State<Vault>, h: HeaderMap, UrlPath(n): UrlPath<String>) -> Result<Json<Index>, ErrResp> {
    list_in(&v, &h, Scope::Named(n))
}
async fn named_read(State(v): State<Vault>, h: HeaderMap, UrlPath(n): UrlPath<String>, Query(q): Query<File>) -> Result<Response, ErrResp> {
    read_in(&v, &h, Scope::Named(n), q)
}
async fn named_write(State(v): State<Vault>, h: HeaderMap, UrlPath(n): UrlPath<String>, Query(q): Query<File>, b: Bytes) -> Result<StatusCode, ErrResp> {
    change(&v, &h, Scope::Named(n), q, Some(b))
}
async fn named_remove(State(v): State<Vault>, h: HeaderMap, UrlPath(n): UrlPath<String>, Query(q): Query<File>) -> Result<StatusCode, ErrResp> {
    change(&v, &h, Scope::Named(n), q, None)
}
async fn changes(State(v): State<Vault>, h: HeaderMap, Query(a): Query<After>) -> Result<String, ErrResp> {
    changes_in(v, h, Scope::Main, a).await
}
async fn named_changes(State(v): State<Vault>, h: HeaderMap, UrlPath(n): UrlPath<String>, Query(a): Query<After>) -> Result<String, ErrResp> {
    changes_in(v, h, Scope::Named(n), a).await
}
/// `GET /vaults`: the named vaults the token opens, sorted.
async fn vaults(State(v): State<Vault>, h: HeaderMap) -> Result<Json<Vec<String>>, ErrResp> {
    let who = access::who(&v, &h)?;
    let _g = v.lock.lock().unwrap();
    let mut out = Vec::new();
    match fs::read_dir(v.root.join(VAULTS_DIR)) {
        Ok(dir) => {
            for e in dir {
                let e = e.map_err(bad)?;
                let n = e.file_name().to_string_lossy().into_owned();
                if e.file_type().map_err(bad)?.is_dir() && vault_name(&n).is_ok() && who.opens(&n) {
                    out.push(n);
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(bad(e)),
    }
    out.sort_by_key(|n| n.to_lowercase());
    Ok(Json(out))
}
/// `PUT /vaults/{name}`: create an empty named vault. Creating one that exists is fine.
async fn create_vault(State(v): State<Vault>, h: HeaderMap, UrlPath(n): UrlPath<String>) -> Result<StatusCode, ErrResp> {
    let s = Scope::Named(n);
    access::check_vault(&v, &h, &s)?;
    let _g = v.lock.lock().unwrap();
    fs::create_dir_all(s.root(&v)?).map_err(bad)?;
    Ok(StatusCode::NO_CONTENT)
}
/// `POST /pair`: make a one-time pairing code. Needs the token.
async fn pair_issue(State(v): State<Vault>, h: HeaderMap) -> Result<String, ErrResp> {
    access::check_owner(&v, &h)?;
    Ok(v.pairing.issue())
}
#[derive(Deserialize)]
struct Redeem {
    code: String,
}
/// `POST /pair/redeem` with `{"code": "..."}`: trade a pairing code for a token.
async fn pair_redeem(State(v): State<Vault>, Json(r): Json<Redeem>) -> Result<Json<serde_json::Value>, ErrResp> {
    let pass = v.pairing.redeem(&r.code).ok_or((StatusCode::FORBIDDEN, "That pairing code is wrong, used or expired".to_owned()))?;
    Ok(Json(serde_json::json!({ "token": access::token_for(&v, pass)? })))
}
/// `GET /health`: answers 200 without a token, so hosting panels and monitors can tell that
/// the server is up. It says nothing about the notes.
async fn health() -> &'static str {
    "ok"
}
pub fn api() -> Router<Vault> {
    Router::new()
        .route("/health", get(health))
        .route("/pair", axum::routing::post(pair_issue))
        .route("/pair/redeem", axum::routing::post(pair_redeem))
        .route("/access", get(access::list).post(access::invite))
        .route("/access/{id}", axum::routing::delete(access::remove))
        .route("/files", get(list))
        .route("/file", get(read).put(write).delete(remove))
        .route("/changes", get(changes))
        .route("/vaults", get(vaults))
        .route("/vaults/{vault}", put(create_vault))
        .route("/vaults/{vault}/files", get(named_list))
        .route("/vaults/{vault}/file", get(named_read).put(named_write).delete(named_remove))
        .route("/vaults/{vault}/changes", get(named_changes))
        .route("/share", axum::routing::post(share::share_main))
        .route("/vaults/{vault}/share", axum::routing::post(share::share_named))
        .route("/shares", get(share::list))
        .route("/shares/{id}", axum::routing::delete(share::remove))
        .route("/s/{id}", get(share::view))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
}
pub mod access;
pub mod markdown;
pub mod mcp;
pub mod pairlink;
pub mod share;
pub use pairlink::{pair_link, parse_pair_link, PairLink};
pub mod sync;
pub mod update;
