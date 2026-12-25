use super::*;
use reqwest::blocking::Client;
use std::collections::BTreeSet;
#[derive(serde::Serialize, Deserialize)]
#[derive(Clone)]
pub struct Connection {
    pub server: String,
    pub token: String,
    /// Named vault on the server (`Vaults/<name>/`). `None` syncs with the server's main folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
}
fn config_file(v: &Vault) -> Result<PathBuf> {
    config_for(&v.root)
}
fn config_for(root: &Path) -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .ok_or_else(|| anyhow!("Missing configuration directory"))?
        .join("Emerald")
        .join(format!(
            "{}.json",
            digest(root.to_string_lossy().as_bytes())
        )))
}
/// An address as people type it, made into a URL: `127.0.0.1:7878` becomes
/// `http://127.0.0.1:7878`, `notes.example.org` becomes `https://notes.example.org`.
pub fn normalize_server(server: &str) -> String {
    let s = server.trim().trim_end_matches('/');
    if s.is_empty() || s.contains("://") {
        return s.to_owned();
    }
    let host = s.split([':', '/']).next().unwrap_or(s);
    let local = host == "localhost" || host.starts_with("127.") || s.starts_with("[::1]") || is_home_network(host);
    format!("{}://{s}", if local { "http" } else { "https" })
}
/// A host on a home or office network (private IPv4 range or a `.local` name). Plain
/// http:// is allowed there so a computer can serve its own vaults to the others nearby.
pub fn is_home_network(host: &str) -> bool {
    if host.ends_with(".local") {
        return true;
    }
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_private() || ip.is_link_local(),
        Err(_) => false,
    }
}
fn server_url(server: &str) -> Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(&normalize_server(server))?;
    ensure!(
        url.scheme() == "https"
            || (url.scheme() == "http"
                && url.host_str().is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]") || is_home_network(h))),
        "Use HTTPS for a remote server"
    );
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Enter a server URL without credentials or query"
    );
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url)
}
/// The address that one vault's `files` and `file` endpoints hang off.
fn vault_url(server: &str, vault: Option<&str>) -> Result<reqwest::Url> {
    let mut url = server_url(server)?;
    if let Some(name) = vault {
        let name = vault_name(name)?;
        url.path_segments_mut()
            .map_err(|_| anyhow!("Invalid server URL"))?
            .pop_if_empty()
            .extend(["vaults", name, ""]);
    }
    Ok(url)
}
fn client(short: bool) -> Result<Client> {
    // A sync pass may move files of up to 64 MiB, so it gets a longer limit. Either way a
    // dead connection ends with an error instead of leaving the pass running forever.
    let secs = if short { 10 } else { 300 };
    Ok(Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(secs))
        .build()?)
}
/// A local file changed while a sync pass was running, so the pass stopped before it could
/// overwrite or upload a stale copy. Nothing is lost: the next pass picks the change up.
#[derive(Debug)]
pub struct ChangedDuringSync(pub String);
impl std::fmt::Display for ChangedDuringSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} changed during sync", self.0)
    }
}
impl std::error::Error for ChangedDuringSync {}
/// The hash of a local file now, or `None` if it doesn't exist.
fn local_hash(p: &Path) -> Result<Option<String>> {
    match fs::read(p) {
        Ok(b) => Ok(Some(digest(&b))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn configure(v: &Vault, mut c: Connection) -> Result<()> {
    server_url(&c.server)?;
    ensure!(c.token.len() >= 32, "Enter the server token");
    c.vault = match c.vault.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(n) => Some(vault_name(n)?.to_owned()),
    };
    atomic(&config_file(v)?, &serde_json::to_vec(&c)?)
}
/// The connection this vault syncs with, from the environment or its saved settings.
pub fn connection(v: &Vault) -> Option<Connection> {
    env_connection().or_else(|| serde_json::from_slice(&fs::read(config_file(v).ok()?).ok()?).ok())
}
/// Trade a pairing code (from `emerald-server --pair` or another device's Settings) for
/// the server token.
pub fn pair(server: &str, code: &str) -> Result<String> {
    let r = client(true)?.post(server_url(server)?.join("pair/redeem")?).json(&serde_json::json!({ "code": code })).send()?;
    ensure!(r.status() != reqwest::StatusCode::NOT_FOUND, "This server can't pair devices yet. Update emerald-server, or enter the token instead");
    ensure!(r.status() != reqwest::StatusCode::FORBIDDEN, "That pairing code is wrong, used or expired. Make a new one and try again");
    let v: serde_json::Value = r.error_for_status()?.json()?;
    v["token"].as_str().map(str::to_owned).ok_or_else(|| anyhow!("The server sent no token"))
}
/// Ask the server for a one-time pairing code, for adding another device.
pub fn issue_pair(c: &Connection) -> Result<String> {
    let r = client(true)?.post(server_url(&c.server)?.join("pair")?).bearer_auth(&c.token).send()?;
    ensure!(r.status() != reqwest::StatusCode::NOT_FOUND, "This server can't pair devices yet. Update emerald-server to the latest version");
    ensure!(r.status() != reqwest::StatusCode::FORBIDDEN, "Only the owner of this server can add devices. Ask them for another code");
    Ok(r.error_for_status()?.text()?)
}
const NO_GUESTS: &str = "This server can't share single vaults yet. Update emerald-server to the latest version";
const OWNER_ONLY: &str = "Only the owner of this server can choose who sees which vault";
/// Ask the server for a one-time code that opens only `vaults` (`""` is the main vault), for
/// someone else. An older server has no such route, so it can't hand out full access instead.
pub fn issue_guest(c: &Connection, name: &str, vaults: &[String]) -> Result<String> {
    let r = client(true)?.post(server_url(&c.server)?.join("access")?).bearer_auth(&c.token).json(&serde_json::json!({ "name": name, "vaults": vaults })).send()?;
    ensure!(r.status() != reqwest::StatusCode::NOT_FOUND, NO_GUESTS);
    ensure!(r.status() != reqwest::StatusCode::FORBIDDEN, OWNER_ONLY);
    Ok(r.error_for_status()?.text()?)
}
/// Who has access to only some of the server's vaults.
pub fn guests(c: &Connection) -> Result<Vec<crate::access::Guest>> {
    let r = client(true)?.get(server_url(&c.server)?.join("access")?).bearer_auth(&c.token).send()?;
    ensure!(r.status() != reqwest::StatusCode::NOT_FOUND, NO_GUESTS);
    ensure!(r.status() != reqwest::StatusCode::FORBIDDEN, OWNER_ONLY);
    Ok(r.error_for_status()?.json()?)
}
/// End someone's access. What they already downloaded stays on their device.
pub fn remove_guest(c: &Connection, id: &str) -> Result<()> {
    let mut url = server_url(&c.server)?;
    url.path_segments_mut().map_err(|_| anyhow!("Invalid server URL"))?.pop_if_empty().extend(["access", id]);
    client(true)?.delete(url).bearer_auth(&c.token).send()?.error_for_status()?;
    Ok(())
}
/// Named vaults on a server, sorted by name.
pub fn vaults(server: &str, token: &str) -> Result<Vec<String>> {
    let r = client(true)?.get(server_url(server)?.join("vaults")?).bearer_auth(token).send()?;
    ensure!(
        r.status() != reqwest::StatusCode::NOT_FOUND,
        "This server has no named vaults. Update emerald-server to version 2.1 or later"
    );
    Ok(r.error_for_status()?.json()?)
}
/// Create an empty named vault on the server. Succeeds if it already exists.
pub fn create_vault(server: &str, token: &str, name: &str) -> Result<()> {
    let mut url = server_url(server)?;
    url.path_segments_mut()
        .map_err(|_| anyhow!("Invalid server URL"))?
        .pop_if_empty()
        .extend(["vaults", vault_name(name)?]);
    let r = client(true)?.put(url).bearer_auth(token).send()?;
    ensure!(
        r.status() != reqwest::StatusCode::NOT_FOUND && r.status() != reqwest::StatusCode::METHOD_NOT_ALLOWED,
        "This server has no named vaults. Update emerald-server to version 2.1 or later"
    );
    ensure!(r.status() != reqwest::StatusCode::FORBIDDEN, "You don't have access to that vault. Pick one that is shared with you, or ask the owner of the server");
    r.error_for_status()?;
    Ok(())
}
/// A read-only web link to one file of this vault on the server, for anyone who has it.
/// The server must already have the file (sync first). Asking twice gives the same link.
pub fn share(c: &Connection, name: &str) -> Result<String> {
    let r = client(true)?.post(vault_url(&c.server, c.vault.as_deref())?.join("share")?).query(&[("name", name)]).bearer_auth(&c.token).send()?;
    // An older server answers 404 with an empty body for a route it doesn't know.
    if matches!(r.status(), reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::METHOD_NOT_ALLOWED) {
        let why = r.text().unwrap_or_default();
        ensure!(!why.trim().is_empty(), "This server can't share notes yet. Update emerald-server to version 2.5 or later");
        anyhow::bail!("{why}");
    }
    let link: crate::share::Link = r.error_for_status()?.json()?;
    share_url(&c.server, &link.id)
}
/// The web address of a share link.
pub fn share_url(server: &str, id: &str) -> Result<String> {
    Ok(server_url(server)?.join(&format!("s/{id}"))?.to_string())
}
/// This vault's share links on the server, as `(id, path in the vault)`.
pub fn shares(c: &Connection) -> Result<Vec<(String, String)>> {
    let r = client(true)?.get(server_url(&c.server)?.join("shares")?).bearer_auth(&c.token).send()?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let all: Vec<crate::share::Link> = r.error_for_status()?.json()?;
    let mine = c.vault.as_deref().map(str::trim);
    Ok(all.into_iter().filter(|l| l.vault.as_deref() == mine).map(|l| (l.id, l.name)).collect())
}
/// Turn a share link off; its address stops working at once.
pub fn unshare(c: &Connection, id: &str) -> Result<()> {
    let mut url = server_url(&c.server)?;
    url.path_segments_mut().map_err(|_| anyhow!("Invalid server URL"))?.pop_if_empty().extend(["shares", id]);
    client(true)?.delete(url).bearer_auth(&c.token).send()?.error_for_status()?;
    Ok(())
}
/// What one sync pass did.
#[derive(Default, Clone, Debug)]
pub struct Summary {
    pub sent: usize,
    pub received: usize,
    pub conflicts: usize,
    /// Which files went each way, for the log: `(name, sent)`.
    pub moved: Vec<(String, bool)>,
    /// Local files the pass left alone, and why.
    pub skipped: Vec<String>,
}
impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.sent + self.received == 0 && self.conflicts == 0 {
            return write!(f, "Up to date");
        }
        write!(f, "Sent {}, received {}", self.sent, self.received)?;
        if self.conflicts > 0 {
            write!(f, ", {} conflict{} saved as copies", self.conflicts, if self.conflicts == 1 { "" } else { "s" })?;
        }
        let names: Vec<String> = self.moved.iter().take(4).map(|(n, up)| format!("{} {n}", if *up { "↑" } else { "↓" })).collect();
        if !names.is_empty() {
            write!(f, ": {}", names.join(", "))?;
            if self.moved.len() > 4 {
                write!(f, " and {} more", self.moved.len() - 4)?;
            }
        }
        if !self.skipped.is_empty() {
            write!(f, ", {} file{} skipped", self.skipped.len(), if self.skipped.len() == 1 { "" } else { "s" })?;
        }
        Ok(())
    }
}
fn env_connection() -> Option<Connection> {
    match (std::env::var("EMERALD_SERVER"), std::env::var("EMERALD_TOKEN")) {
        (Ok(server), Ok(token)) => Some(Connection {
            server,
            token,
            vault: std::env::var("EMERALD_VAULT").ok().filter(|n| !n.trim().is_empty()),
        }),
        _ => None,
    }
}
/// The configured server address, the named server vault (if any), and whether they come
/// from environment variables.
pub fn current(v: &Vault) -> Option<(String, Option<String>, bool)> {
    if let Some(c) = env_connection() {
        return Some((c.server, c.vault, true));
    }
    let c: Connection = serde_json::from_slice(&fs::read(config_file(v).ok()?).ok()?).ok()?;
    Some((c.server, c.vault, false))
}
/// Forget the saved connection for this vault. Environment variables are left alone.
pub fn disconnect(v: &Vault) -> Result<()> {
    forget(&v.root)
}
/// Forget the saved connection of a vault folder, for example after deleting the folder.
pub fn forget(root: &Path) -> Result<()> {
    match fs::remove_file(config_for(root)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
pub fn run(v: Vault) -> Result<Summary> {
    let c = match env_connection() {
        Some(c) => c,
        None => serde_json::from_slice(
            &fs::read(config_file(&v)?)
                .map_err(|_| anyhow!("Configure a server in Sync settings"))?,
        )?,
    };
    run_with(v, c)
}
/// One sync pass with an explicit connection, for clients that keep their own settings
/// (the Android app stores its connection in its private app folder).
pub fn run_with(v: Vault, c: Connection) -> Result<Summary> {
    let _guard = v.lock.lock().unwrap();
    let url = vault_url(&c.server, c.vault.as_deref())?;
    let token = c.token;
    let http = client(false)?;
    let remote: Index = http
        .get(url.join("files")?)
        .bearer_auth(&token)
        .send()?
        .error_for_status()?
        .json()?;
    let Scan { files: local, unreadable, problems, .. } = scan(&v.root)?;
    let state = v.root.join(format!(
        ".emerald-sync-{}.json",
        digest(url.as_str().as_bytes())
    ));
    let mut base: Index = match fs::read(&state) {
        Ok(b) => serde_json::from_slice(&b)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Index::new(),
        Err(e) => return Err(e.into()),
    };
    let names: BTreeSet<_> = local
        .keys()
        .chain(remote.keys())
        .chain(base.keys())
        // Only notes sync. Other files stay as they are on both sides, also ones an earlier
        // version uploaded, so nobody's pictures are deleted.
        .filter(|n| is_note(n) && !unreadable.contains(*n))
        .cloned()
        .collect();
    let mut sum = Summary { skipped: problems, ..Summary::default() };
    for n in names {
        let (l, r, b) = (local.get(&n), remote.get(&n), base.get(&n));
        let p = target(&v.root, &n)?;
        let mut end = r.cloned();
        if l != r {
            let file = url.join("file")?;
            if r == b {
                let params = [
                    ("name", n.as_str()),
                    ("base", r.map(String::as_str).unwrap_or("")),
                ];
                let req = if let Some(hash) = l {
                    let data = match fs::read(&p) {
                        Ok(d) if &digest(&d) == hash => d,
                        _ => return Err(ChangedDuringSync(n).into()),
                    };
                    http.put(file).body(data)
                } else {
                    // Don't delete the server copy if the file has come back meanwhile.
                    if local_hash(&p)?.is_some() {
                        return Err(ChangedDuringSync(n).into());
                    }
                    http.delete(file)
                };
                req.query(&params)
                    .bearer_auth(&token)
                    .send()?
                    .error_for_status()?;
                end = l.cloned();
                sum.sent += 1;
                sum.moved.push((n.clone(), true));
            } else {
                sum.received += 1;
                sum.moved.push((n.clone(), false));
                let incoming = if let Some(hash) = r {
                    let data = http
                        .get(file)
                        .query(&[("name", &n)])
                        .bearer_auth(&token)
                        .send()?
                        .error_for_status()?
                        .bytes()?;
                    ensure!(&digest(&data) == hash, "Remote file changed during sync");
                    Some(data)
                } else {
                    None
                };
                // The user (or another program) may have saved, renamed or deleted the
                // file since the pass started. Stop rather than overwrite that change.
                if local_hash(&p)?.as_ref() != l {
                    return Err(ChangedDuringSync(n).into());
                }
                if l != b {
                    if l.is_some() {
                        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("bin");
                        let copy = p.with_file_name(format!(
                            "{}-conflict-{:016x}.{}",
                            p.file_stem().unwrap().to_string_lossy(),
                            rand::random::<u64>(),
                            ext
                        ));
                        fs::copy(&p, copy)?;
                    }
                    sum.conflicts += 1;
                }
                if let Some(data) = incoming {
                    atomic(&p, &data)?
                } else if p.exists() {
                    fs::remove_file(p)?
                }
            }
        }
        if let Some(h) = end {
            base.insert(n, h);
        } else {
            base.remove(&n);
        }
        atomic(&state, &serde_json::to_vec(&base)?)?;
    }
    Ok(sum)
}
/// Wait until the server vault changes, for at most about 25 seconds. Returns the vault's
/// change token, which differs from `after` when something changed, or `None` when the
/// server is older than 2.2 and can't tell (the client then just syncs every few seconds).
pub fn wait_for_change(c: &Connection, after: &str) -> Result<Option<String>> {
    let url = vault_url(&c.server, c.vault.as_deref())?.join("changes")?;
    let r = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(60))
        .build()?
        .get(url)
        .query(&[("after", after)])
        .bearer_auth(&c.token)
        .send()?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(Some(r.error_for_status()?.text()?))
}
pub fn configured(v: &Vault) -> bool {
    (std::env::var("EMERALD_SERVER").is_ok() && std::env::var("EMERALD_TOKEN").is_ok())
        || config_file(v).map(|p| p.exists()).unwrap_or(false)
}
pub fn test(server: &str, token: &str, vault: Option<&str>) -> Result<String> {
    let vault = vault.map(str::trim).filter(|n| !n.is_empty());
    let url = vault_url(server, vault)?;
    let r = client(true)?.get(url.join("files")?).bearer_auth(token).send()?;
    ensure!(
        vault.is_none() || r.status() != reqwest::StatusCode::NOT_FOUND,
        "This server has no named vaults. Update emerald-server to version 2.1 or later"
    );
    let n: Index = r.error_for_status()?.json()?;
    Ok(match vault {
        Some(name) => format!("The server answered and accepted the token. Its vault \"{name}\" holds {} file{}.", n.len(), if n.len() == 1 { "" } else { "s" }),
        None => format!("The server answered and accepted the token. It holds {} file{}.", n.len(), if n.len() == 1 { "" } else { "s" }),
    })
}

/// What an `emerald://` link asks for. Shops and hosting panels hand these out, for example
/// `emerald://pair?server=https://s-12.sync.example.org&code=K7QM-9XAT&vault=Notes`, as a
/// button or a QR code. Emerald only fills in Settings › Sync with them; the user still
/// confirms before anything connects.
#[derive(Debug, PartialEq)]
pub struct Link {
    /// The server, checked like a typed address: HTTPS, or plain HTTP on this computer or the
    /// home network.
    pub server: String,
    /// A one-time pairing code (`emerald://pair`). `emerald://connect` links carry none.
    pub code: Option<String>,
    pub vault: Option<String>,
}
/// Read an `emerald://pair?…` or `emerald://connect?…` link. Links never carry the token.
pub fn parse_link(link: &str) -> Result<Link> {
    let url = reqwest::Url::parse(link.trim())?;
    ensure!(url.scheme() == "emerald", "Not an emerald:// link");
    let action = url.host_str().unwrap_or_default().to_ascii_lowercase();
    ensure!(action == "pair" || action == "connect", "Emerald does not know the link action \"{action}\"");
    let (mut server, mut code, mut vault) = (None, None, None);
    for (k, v) in url.query_pairs() {
        let v = v.trim().to_owned();
        match &*k {
            "server" => server = Some(v),
            "code" => code = Some(v),
            "vault" => vault = Some(v).filter(|v| !v.is_empty()),
            "token" => anyhow::bail!("Links must not carry the server token. Ask for a pairing link instead."),
            _ => {}
        }
    }
    let server = server.filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("The link names no server"))?;
    server_url(&server)?;
    if let Some(v) = &vault {
        vault_name(v)?;
    }
    let code = if action == "pair" {
        let c = code.ok_or_else(|| anyhow!("The pairing link carries no code"))?;
        ensure!(crate::normalize_pair_code(&c).len() == 8, "The pairing code in the link is not valid");
        Some(c)
    } else {
        None
    };
    Ok(Link { server: normalize_server(&server), code, vault })
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_fill_in_a_server_but_never_a_token() {
        let l = parse_link("emerald://pair?server=https%3A%2F%2Fs-12.sync.example.org&code=K7QM-9XAT&vault=My%20Notes").unwrap();
        assert_eq!(l, Link { server: "https://s-12.sync.example.org".into(), code: Some("K7QM-9XAT".into()), vault: Some("My Notes".into()) });
        let l = parse_link("emerald://connect?server=notes.example.org").unwrap();
        assert_eq!((l.server.as_str(), l.code), ("https://notes.example.org", None));
        assert!(parse_link("emerald://pair?server=127.0.0.1:7878&code=k7qm9xat").is_ok());
        // Remote servers need HTTPS.
        assert!(parse_link("emerald://pair?server=http://8.8.8.8:7878&code=K7QM-9XAT").is_err());
        assert!(parse_link("emerald://pair?server=https://a.example.org").is_err());
        assert!(parse_link("emerald://pair?server=https://a.example.org&code=SHORT").is_err());
        assert!(parse_link("emerald://connect?server=https://a.example.org&token=abc").is_err());
        assert!(parse_link("emerald://delete?server=https://a.example.org").is_err());
        assert!(parse_link("https://a.example.org").is_err());
        assert!(parse_link("emerald://connect?server=https://a.example.org&vault=..").is_err());
    }
    use super::*;
    #[test]
    fn typed_addresses_get_a_scheme() {
        assert_eq!(normalize_server("127.0.0.1:7878"), "http://127.0.0.1:7878");
        assert_eq!(normalize_server(" localhost:7878/ "), "http://localhost:7878");
        assert_eq!(normalize_server("notes.example.org"), "https://notes.example.org");
        assert_eq!(normalize_server("https://notes.example.org/"), "https://notes.example.org");
        assert_eq!(normalize_server("http://10.0.0.5:7878"), "http://10.0.0.5:7878");
        assert_eq!(normalize_server("192.168.1.20:7878"), "http://192.168.1.20:7878");
        assert_eq!(normalize_server("desktop.local:7878"), "http://desktop.local:7878");
        assert!(server_url("http://192.168.1.20:7878").is_ok());
        assert!(server_url("http://8.8.8.8:7878").is_err());
    }
    #[test]
    fn devices_pair_with_a_one_time_code() {
        let token = "p".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        let c = Connection { server: url.clone(), token: token.clone(), vault: None };
        // Hosting panels check that the server is up without the token.
        assert_eq!(reqwest::blocking::get(format!("{url}/health")).unwrap().text().unwrap(), "ok");
        let code = issue_pair(&c).unwrap();
        assert_eq!(code.len(), 9);
        assert!(pair(&url, "WRONG-CODE").is_err());
        // Any case and spacing works, once.
        assert_eq!(pair(&url, &code.to_lowercase().replace('-', " ")).unwrap(), token);
        assert!(pair(&url, &code).is_err());
        // Making a code needs the token.
        assert!(issue_pair(&Connection { token: "x".repeat(40), ..c }).is_err());
    }
    use std::time::Instant;
    fn serve(dir: &Path, token: &str) -> String {
        let app = crate::api().with_state(Vault::new(dir.to_owned(), token.to_owned()).unwrap());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async move {
                let l = tokio::net::TcpListener::from_std(listener).unwrap();
                axum::serve(l, app).await.unwrap();
            })
        });
        format!("http://127.0.0.1:{}", addr.port())
    }
    fn sync_with(local: &Path, url: &str, token: &str, vault: Option<&str>) -> Summary {
        let v = Vault::new(local.to_owned(), String::new()).unwrap();
        // Skip the per-user config file so tests never touch real settings.
        run_with(v, Connection { server: url.into(), token: token.into(), vault: vault.map(Into::into) }).unwrap()
    }
    #[test]
    fn share_links_show_a_note_until_removed() {
        let token = "t".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        let local = tempfile::tempdir().unwrap();
        fs::create_dir_all(local.path().join("Projects")).unwrap();
        fs::write(local.path().join("Projects/Plan.md"), "# Plan\n\n<script>x</script> [[Other]]").unwrap();
        let c = Connection { server: url.clone(), token: token.clone(), vault: Some("Work".into()) };
        // Not on the server yet.
        assert!(share(&c, "Projects/Plan.md").unwrap_err().to_string().contains("Sync"));
        sync_with(local.path(), &url, &token, Some("Work"));
        let link = share(&c, "Projects/Plan.md").unwrap();
        assert_eq!(share(&c, "Projects/Plan.md").unwrap(), link, "same link twice");
        assert!(link.starts_with(&format!("{url}/s/")));
        let page = Client::new().get(&link).send().unwrap();
        assert_eq!(page.status(), reqwest::StatusCode::OK);
        assert!(page.headers()["content-security-policy"].to_str().unwrap().contains("default-src 'none'"));
        let html = page.text().unwrap();
        assert!(html.matches("Plan</h1>").count() == 1 && html.contains("Other") && !html.contains("<script>"), "{html}");
        // Listing needs the token and only shows this vault's links.
        let id = link.rsplit('/').next().unwrap().to_owned();
        assert_eq!(shares(&c).unwrap(), vec![(id.clone(), "Projects/Plan.md".to_owned())]);
        assert!(shares(&Connection { vault: None, ..c.clone() }).unwrap().is_empty());
        assert!(shares(&Connection { token: "x".repeat(40), ..c.clone() }).is_err());
        // A guessed id shows nothing, and the shares file can't be read through the file API.
        assert_eq!(Client::new().get(format!("{url}/s/nope")).send().unwrap().status(), reqwest::StatusCode::NOT_FOUND);
        let hidden = Client::new().get(format!("{url}/file")).query(&[("name", ".emerald/shares.json")]).bearer_auth(&token).send().unwrap();
        assert_eq!(hidden.status(), reqwest::StatusCode::BAD_REQUEST);
        unshare(&c, &id).unwrap();
        assert_eq!(Client::new().get(&link).send().unwrap().status(), reqwest::StatusCode::NOT_FOUND);
    }
    #[test]
    fn named_vaults_are_separate_from_the_main_vault() {
        let token = "t".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        assert_eq!(vaults(&url, &token).unwrap(), Vec::<String>::new());

        // Import: an existing folder uploads into Vaults/<name>/.
        let imported = tempfile::tempdir().unwrap();
        fs::create_dir_all(imported.path().join("Projects")).unwrap();
        fs::write(imported.path().join("Projects/Plan.md"), "# Plan").unwrap();
        fs::write(imported.path().join("Inbox.md"), "hi").unwrap();
        create_vault(&url, &token, "Work Notes").unwrap();
        assert_eq!(vaults(&url, &token).unwrap(), vec!["Work Notes".to_owned()]);
        let s = sync_with(imported.path(), &url, &token, Some("Work Notes"));
        assert_eq!(s.sent, 2);
        assert_eq!(fs::read_to_string(server.path().join("Vaults/Work Notes/Projects/Plan.md")).unwrap(), "# Plan");

        // The main vault does not see, and cannot write into, the named vaults.
        let main = tempfile::tempdir().unwrap();
        fs::write(main.path().join("Main.md"), "main").unwrap();
        assert_eq!(sync_with(main.path(), &url, &token, None).sent, 1);
        assert!(!main.path().join("Vaults").exists());
        assert_eq!(test(&url, &token, None).unwrap(), "The server answered and accepted the token. It holds 1 file.");
        let blocked = Client::new()
            .put(format!("{url}/file"))
            .query(&[("name", "Vaults/Work Notes/x.md"), ("base", "")])
            .bearer_auth(&token)
            .body("x")
            .send()
            .unwrap();
        assert_eq!(blocked.status(), reqwest::StatusCode::BAD_REQUEST);

        // A second computer downloads the named vault into an empty folder.
        let other = tempfile::tempdir().unwrap();
        let s = sync_with(other.path(), &url, &token, Some("Work Notes"));
        assert_eq!(s.received, 2);
        assert_eq!(fs::read_to_string(other.path().join("Inbox.md")).unwrap(), "hi");
        assert!(!other.path().join("Main.md").exists());

        // Bad names and wrong tokens are refused.
        assert!(create_vault(&url, &token, "../escape").is_err());
        assert!(create_vault(&url, &token, ".hidden").is_err());
        assert!(vaults(&url, &"x".repeat(40)).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn odd_local_files_are_skipped_not_fatal() {
        let token = "t".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        let a = tempfile::tempdir().unwrap();
        fs::write(a.path().join("Shared.md"), "from a").unwrap();
        assert_eq!(sync_with(a.path(), &url, &token, None).sent, 1);

        // Client B has an unsyncable name and a symbolic link where the server has a note.
        let b = tempfile::tempdir().unwrap();
        fs::write(b.path().join("bad?.md"), "x").unwrap();
        fs::write(b.path().join("Mine.md"), "from b").unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("t.md"), "outside").unwrap();
        std::os::unix::fs::symlink(elsewhere.path().join("t.md"), b.path().join("Shared.md")).unwrap();
        let s = sync_with(b.path(), &url, &token, None);
        assert_eq!((s.sent, s.received, s.skipped.len()), (1, 0, 2), "{s:?}");
        // The server copy behind the link is neither deleted nor overwritten.
        assert_eq!(fs::read_to_string(server.path().join("Shared.md")).unwrap(), "from a");
        assert_eq!(fs::read_to_string(server.path().join("Mine.md")).unwrap(), "from b");
    }
    #[test]
    fn clients_hear_about_changes_right_away() {
        let token = "t".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        create_vault(&url, &token, "Notes").unwrap();
        let c = Connection { server: url.clone(), token: token.clone(), vault: Some("Notes".into()) };
        let first = wait_for_change(&c, "").unwrap().unwrap();
        let waiter = {
            let (c, first) = (c.clone(), first.clone());
            std::thread::spawn(move || {
                let t = Instant::now();
                (wait_for_change(&c, &first).unwrap().unwrap(), t.elapsed())
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        // A change in another vault doesn't wake it; one in this vault does.
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("x.md"), "x").unwrap();
        sync_with(other.path(), &url, &token, None);
        let mine = tempfile::tempdir().unwrap();
        fs::write(mine.path().join("y.md"), "y").unwrap();
        sync_with(mine.path(), &url, &token, Some("Notes"));
        let (next, took) = waiter.join().unwrap();
        assert_ne!(next, first);
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
        assert_eq!(wait_for_change(&c, "").unwrap().unwrap(), next);
    }
    #[test]
    fn only_notes_sync_and_attachments_stay_where_they_are() {
        let token = "t".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        let local = tempfile::tempdir().unwrap();
        fs::write(local.path().join("Note.md"), "a").unwrap();
        fs::write(local.path().join("chart.png"), "img").unwrap();
        fs::write(local.path().join("zz.MD"), "z").unwrap();
        // An earlier version synced the picture: it is on the server and in the saved state.
        fs::write(server.path().join("chart.png"), "img").unwrap();
        let state = local.path().join(format!(".emerald-sync-{}.json", digest(vault_url(&url, None).unwrap().as_str().as_bytes())));
        fs::write(&state, serde_json::to_vec(&Index::from([("chart.png".to_owned(), digest(b"img"))])).unwrap()).unwrap();
        fs::write(local.path().join("new.pdf"), "pdf").unwrap();
        fs::write(server.path().join("other.zip"), "zip").unwrap();
        let s = sync_with(local.path(), &url, &token, None);
        assert_eq!((s.sent, s.received, s.skipped.len()), (2, 0, 0), "{s:?}");
        assert!(local.path().join("chart.png").exists() && server.path().join("chart.png").exists());
        assert!(local.path().join("new.pdf").exists() && !server.path().join("new.pdf").exists());
        assert!(!local.path().join("other.zip").exists());
        // Gone from either side: the other side keeps its copy.
        fs::remove_file(server.path().join("chart.png")).unwrap();
        sync_with(local.path(), &url, &token, None);
        assert!(local.path().join("chart.png").exists());
        fs::remove_file(local.path().join("chart.png")).unwrap();
        fs::write(server.path().join("chart.png"), "img").unwrap();
        sync_with(local.path(), &url, &token, None);
        assert!(server.path().join("chart.png").exists());
        // The server refuses other files itself, and still lists the old ones, because an
        // older client would delete its own copy of a file that vanished from the list.
        let put = |n: &str| Client::new().put(format!("{url}/file")).query(&[("name", n), ("base", "")]).bearer_auth(&token).body("x").send().unwrap().status();
        assert_eq!(put("evil.exe"), reqwest::StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(put("md"), reqwest::StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(put("ok.md"), reqwest::StatusCode::NO_CONTENT);
        let list: Index = Client::new().get(format!("{url}/files")).bearer_auth(&token).send().unwrap().json().unwrap();
        assert!(list.contains_key("chart.png"));
    }
    #[test]
    fn the_main_vault_opens_neither_named_vaults_nor_the_server_files() {
        let token = "o".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        create_vault(&url, &token, "Private").unwrap();
        fs::write(server.path().join("Vaults/Private/Diary.md"), "secret").unwrap();
        let owner = Connection { server: url.clone(), token: token.clone(), vault: None };
        let guest = pair(&url, &issue_guest(&owner, "Ben", &[String::new()]).unwrap()).unwrap();
        assert!(test(&url, &guest, None).is_ok());
        assert!(vaults(&url, &guest).unwrap().is_empty());
        assert!(test(&url, &guest, Some("Private")).unwrap_err().to_string().contains("403"));
        // Windows can give .emerald a second, short name without the dot, such as EMERAL~1.
        let mut names = vec![".emerald".to_owned()];
        #[cfg(windows)]
        {
            let out = std::process::Command::new("cmd").args(["/c", "dir", "/x", "/a"]).current_dir(server.path()).output().unwrap();
            let out = String::from_utf8_lossy(&out.stdout).into_owned();
            let line = out.lines().find(|l| l.trim_end().ends_with(".emerald")).unwrap().to_owned();
            names.extend(line.split_whitespace().find(|w| w.contains('~')).map(str::to_owned));
        }
        println!("names tried: {names:?}");
        for n in &names {
            for f in ["access.json", "new.md"] {
                let get = Client::new().get(format!("{url}/file")).query(&[("name", format!("{n}/{f}"))]).bearer_auth(&guest).send().unwrap();
                assert!(!get.status().is_success(), "{n}/{f}");
                let put = Client::new().put(format!("{url}/file")).query(&[("name", format!("{n}/{f}")), ("base", String::new())]).bearer_auth(&guest).body("x").send().unwrap();
                assert!(!put.status().is_success(), "{n}/{f}");
            }
        }
        // Ordinary new folders still work.
        let put = Client::new().put(format!("{url}/file")).query(&[("name", "a/b/c.md"), ("base", "")]).bearer_auth(&guest).body("x").send().unwrap();
        assert!(put.status().is_success());
    }
    #[test]
    fn someone_else_gets_only_the_vaults_you_picked() {
        let token = "o".repeat(40);
        let server = tempfile::tempdir().unwrap();
        let url = serve(server.path(), &token);
        for v in ["Private", "Team"] {
            create_vault(&url, &token, v).unwrap();
        }
        let owner = Connection { server: url.clone(), token: token.clone(), vault: Some("Private".into()) };
        let local = tempfile::tempdir().unwrap();
        fs::write(local.path().join("Diary.md"), "secret").unwrap();
        sync_with(local.path(), &url, &token, Some("Private"));
        let secret_link = share(&owner, "Diary.md").unwrap();
        let secret_id = secret_link.rsplit('/').next().unwrap();

        assert!(issue_guest(&owner, "Anna", &[]).is_err(), "no vaults");
        let code = issue_guest(&owner, "Anna", &["Team".into()]).unwrap();
        let guest = pair(&url, &code).unwrap();
        assert!(pair(&url, &code).is_err(), "works once");
        assert!(guest.len() >= 32 && guest != token);

        // Their vault works in full, and connecting (create + test) does too.
        assert_eq!(vaults(&url, &guest).unwrap(), vec!["Team".to_owned()]);
        create_vault(&url, &guest, "Team").unwrap();
        test(&url, &guest, Some("Team")).unwrap();
        let theirs = tempfile::tempdir().unwrap();
        fs::write(theirs.path().join("Plan.md"), "plan").unwrap();
        assert_eq!(sync_with(theirs.path(), &url, &guest, Some("Team")).sent, 1);
        let g = Connection { server: url.clone(), token: guest.clone(), vault: Some("Team".into()) };
        assert!(wait_for_change(&g, "").unwrap().is_some());
        share(&g, "Plan.md").unwrap();

        // Everything else is refused, with 403 rather than the 404 of an old server.
        use reqwest::{Method, StatusCode};
        let status = |m: Method, path: &str| Client::new().request(m, format!("{url}/{path}")).bearer_auth(&guest).json(&serde_json::json!({ "name": "x", "vaults": ["Private"] })).send().unwrap().status();
        for (m, path) in [
            (Method::GET, "files"),
            (Method::GET, "file?name=a.md"),
            (Method::PUT, "file?name=a.md&base="),
            (Method::DELETE, "file?name=a.md&base="),
            (Method::GET, "changes"),
            (Method::POST, "share?name=a.md"),
            (Method::GET, "vaults/Private/files"),
            (Method::GET, "vaults/Private/file?name=Diary.md"),
            (Method::PUT, "vaults/Private/file?name=a.md&base="),
            (Method::DELETE, "vaults/Private/file?name=Diary.md&base="),
            (Method::GET, "vaults/Private/changes"),
            (Method::POST, "vaults/Private/share?name=Diary.md"),
            (Method::PUT, "vaults/Private"),
            (Method::PUT, "vaults/New"),
            (Method::POST, "pair"),
            (Method::POST, "access"),
            (Method::GET, "access"),
            (Method::DELETE, "access/abc"),
        ] {
            assert_eq!(status(m.clone(), path), StatusCode::FORBIDDEN, "{m} {path}");
        }
        let seen: Vec<crate::share::Link> = Client::new().get(format!("{url}/shares")).bearer_auth(&guest).send().unwrap().json().unwrap();
        assert!(seen.iter().all(|l| l.vault.as_deref() == Some("Team")) && seen.len() == 1);
        assert_eq!(status(Method::DELETE, &format!("shares/{secret_id}")), StatusCode::FORBIDDEN);
        assert_eq!(Client::new().get(&secret_link).send().unwrap().status(), StatusCode::OK);

        // The token itself isn't stored, access survives a restart, and ends with the owner's token.
        assert!(!fs::read_to_string(server.path().join(".emerald/access.json")).unwrap().contains(&guest));
        let again = serve(server.path(), &token);
        assert_eq!(vaults(&again, &guest).unwrap(), vec!["Team".to_owned()]);
        assert!(vaults(&serve(server.path(), &"n".repeat(40)), &guest).is_err());

        // The owner sees who has access and can end it.
        let list = guests(&owner).unwrap();
        assert_eq!((list.len(), list[0].name.as_str(), list[0].vaults.clone()), (1, "Anna", vec!["Team".to_owned()]));
        remove_guest(&owner, &list[0].id).unwrap();
        assert!(vaults(&url, &guest).is_err());
        assert!(guests(&owner).unwrap().is_empty());
        // The owner's own devices still get everything.
        assert_eq!(pair(&url, &issue_pair(&owner).unwrap()).unwrap(), token);
    }
}
