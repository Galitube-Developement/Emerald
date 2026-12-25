//! Access for other people: a token of their own that opens only the vaults the owner picked.
//!
//! The owner (whoever holds the server token) asks for a one-time code with `POST /access`.
//! Redeeming it at `/pair/redeem`, like any pairing code, makes a new random token. Only its
//! hash is kept, in `.emerald/access.json` in the server folder, next to the vaults it opens.
//! An entry counts only while the server token it was made under is in use, so changing that
//! token locks everyone out, as it always did.
use super::{atomic, bad, digest, vault_name, ErrResp, Scope, Vault};
use axum::{
    extract::{Path as UrlPath, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// What a pairing code opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Pass {
    /// The whole server, for the owner's own devices.
    Full,
    /// Only these vaults (`""` is the main vault), for the person called `name`.
    Vaults { name: String, vaults: Vec<String> },
}
/// Someone with access to some vaults, as the server lists them to the owner.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Guest {
    pub id: String,
    pub name: String,
    pub vaults: Vec<String>,
}
#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    #[serde(flatten)]
    guest: Guest,
    /// Hash of the person's token.
    token: String,
    /// Hash of the server token this was made under.
    owner: String,
}
/// Who sent a request.
pub(crate) enum Access {
    Owner,
    Guest(Vec<String>),
}
impl Access {
    /// Whether they may use the vault with this key (`""` is the main vault).
    pub(crate) fn opens(&self, vault: &str) -> bool {
        match self {
            Access::Owner => true,
            Access::Guest(v) => v.iter().any(|n| n == vault),
        }
    }
}
fn store(root: &Path) -> std::path::PathBuf {
    root.join(".emerald").join("access.json")
}
/// The entries that count under the current server token. A list that can't be read is an
/// error, so saving never replaces it with an empty one.
fn load(v: &Vault) -> anyhow::Result<Vec<Entry>> {
    let all: Vec<Entry> = match fs::read(store(&v.root)) {
        Ok(b) => serde_json::from_slice(&b)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    let owner = digest(v.token.as_bytes());
    Ok(all.into_iter().filter(|e| e.owner == owner).collect())
}
fn save(v: &Vault, all: &[Entry]) -> Result<(), ErrResp> {
    atomic(&store(&v.root), &serde_json::to_vec_pretty(all).map_err(bad)?).map_err(bad)
}
/// Who the request's token belongs to, or 401.
pub(crate) fn who(v: &Vault, h: &HeaderMap) -> Result<Access, ErrResp> {
    if v.auth(h) {
        return Ok(Access::Owner);
    }
    let sent = h.get("authorization").and_then(|t| t.to_str().ok()).and_then(|t| t.strip_prefix("Bearer "));
    if let Some(t) = sent.filter(|t| !t.is_empty()) {
        let hash = digest(t.as_bytes());
        // A server error rather than 401, so a passing read problem doesn't look like
        // revoked access.
        let all = load(v).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Couldn't read the access list: {e}")))?;
        if let Some(e) = all.into_iter().find(|e| e.token == hash) {
            return Ok(Access::Guest(e.guest.vaults));
        }
    }
    Err((StatusCode::UNAUTHORIZED, "Authentication required".into()))
}
/// Let the request through only if its token opens this vault.
pub(crate) fn check_vault(v: &Vault, h: &HeaderMap, s: &Scope) -> Result<(), ErrResp> {
    let who = who(v, h)?;
    if who.opens(&s.key()?) {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, "This vault isn't shared with you".into()))
    }
}
/// Let the request through only with the server token itself.
pub(crate) fn check_owner(v: &Vault, h: &HeaderMap) -> Result<(), ErrResp> {
    match who(v, h)? {
        Access::Owner => Ok(()),
        Access::Guest(_) => Err((StatusCode::FORBIDDEN, "Only the owner of this server can do that".into())),
    }
}
/// Turn a redeemed code into a token: the server token, or a new one for some vaults.
pub(crate) fn token_for(v: &Vault, pass: Pass) -> Result<String, ErrResp> {
    let Pass::Vaults { name, vaults } = pass else {
        return Ok(v.token.clone());
    };
    let token = hex::encode(rand::random::<[u8; 32]>());
    let _g = v.lock.lock().unwrap();
    let mut all = load(v).map_err(bad)?;
    all.push(Entry {
        guest: Guest { id: hex::encode(rand::random::<[u8; 8]>()), name, vaults },
        token: digest(token.as_bytes()),
        owner: digest(v.token.as_bytes()),
    });
    save(v, &all)?;
    Ok(token)
}
#[derive(Deserialize)]
pub(crate) struct Invite {
    #[serde(default)]
    name: String,
    vaults: Vec<String>,
}
/// `POST /access` with `{"name": "Anna", "vaults": ["Team"]}`: a one-time pairing code that
/// opens only those vaults.
pub(crate) async fn invite(State(v): State<Vault>, h: HeaderMap, Json(i): Json<Invite>) -> Result<String, ErrResp> {
    check_owner(&v, &h)?;
    let mut vaults: Vec<String> = Vec::new();
    for n in &i.vaults {
        let n = if n.is_empty() { "" } else { vault_name(n).map_err(bad)? };
        if !vaults.iter().any(|x| x == n) {
            vaults.push(n.to_owned());
        }
    }
    if vaults.is_empty() {
        return Err(bad("Pick at least one vault"));
    }
    let name: String = i.name.trim().chars().filter(|c| !c.is_control()).take(100).collect();
    Ok(v.pairing.issue_for(Pass::Vaults { name, vaults }))
}
/// `GET /access`: who has access to only some vaults.
pub(crate) async fn list(State(v): State<Vault>, h: HeaderMap) -> Result<Json<Vec<Guest>>, ErrResp> {
    check_owner(&v, &h)?;
    let _g = v.lock.lock().unwrap();
    Ok(Json(load(&v).map_err(bad)?.into_iter().map(|e| e.guest).collect()))
}
/// `DELETE /access/{id}`: their token stops working. Removing one that is gone is fine.
pub(crate) async fn remove(State(v): State<Vault>, h: HeaderMap, UrlPath(id): UrlPath<String>) -> Result<StatusCode, ErrResp> {
    check_owner(&v, &h)?;
    let _g = v.lock.lock().unwrap();
    let mut all = load(&v).map_err(bad)?;
    all.retain(|e| e.guest.id != id);
    save(&v, &all)?;
    Ok(StatusCode::NO_CONTENT)
}
