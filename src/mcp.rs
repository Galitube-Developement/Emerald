//! A Model Context Protocol server for the desktop app (Settings › Experimental), so AI
//! assistants on this computer can read and change the notes of the vault that is open in
//! Emerald, and see or open the note the user is looking at.
//!
//! It speaks MCP's Streamable HTTP transport in its simplest form: every JSON-RPC message
//! is a `POST /mcp` answered with one JSON response (no server-sent events). It listens on
//! 127.0.0.1 only, wants `Authorization: Bearer <token>`, and refuses requests from web
//! pages of other sites (DNS rebinding).
use crate::{atomic, target, valid_name};
use anyhow::{anyhow, ensure, Result};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use subtle::ConstantTimeEq;

/// What the app shares with the server: which vault is in front, which note is open, and
/// the notes an assistant asked to show.
#[derive(Default)]
pub struct Session {
    pub token: Mutex<String>,
    /// The vault of the window the user last worked in.
    pub vault: Mutex<Option<PathBuf>>,
    /// The name of the vault in front when the user hasn't shared it with assistants.
    pub denied: Mutex<Option<String>>,
    /// The note open in that window, as a vault path like `Projects/Plan.md`.
    pub open: Mutex<Option<String>>,
    /// Notes to show, for the window of that vault to open on its next frame.
    pub show: Mutex<Vec<String>>,
    /// Called after something was queued in `show`, to wake the window.
    pub wake: Mutex<Option<Box<dyn Fn() + Send>>>,
}
pub const PATH: &str = "/mcp";
pub fn router(s: Arc<Session>) -> Router {
    Router::new().route(PATH, post(handle).get(no_stream).delete(no_stream)).with_state(s)
}
/// There is no event stream to open and no session to end.
async fn no_stream() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}
fn allowed_origin(h: &HeaderMap) -> bool {
    let Some(o) = h.get("origin") else { return true };
    let Some(rest) = o.to_str().ok().and_then(|o| o.split_once("://")).map(|(_, r)| r) else { return false };
    let authority = rest.split('/').next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}
async fn handle(State(s): State<Arc<Session>>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    if !allowed_origin(&h) {
        return (StatusCode::FORBIDDEN, "Requests from web pages are not allowed").into_response();
    }
    let token = s.token.lock().unwrap().clone();
    let ok = h
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|v| !token.is_empty() && bool::from(v.trim().as_bytes().ct_eq(token.as_bytes())));
    if !ok {
        return (StatusCode::UNAUTHORIZED, "Send the token from Emerald's Settings › Experimental").into_response();
    }
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return Json(error(Value::Null, -32700, &format!("Parse error: {e}"))).into_response(),
    };
    match tokio::task::spawn_blocking(move || answer(&s, msg)).await {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => StatusCode::ACCEPTED.into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}
fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}
/// The reply to one JSON-RPC message; `None` for notifications, which get no reply.
pub fn answer(s: &Session, msg: Value) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg["method"].as_str().unwrap_or("");
    let params = &msg["params"];
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let version = if ["2024-11-05", "2025-03-26", "2025-06-18"].contains(&asked) { asked } else { "2025-06-18" };
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "emerald", "title": "Emerald", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call(s, name, &args) {
                Ok(text) => json!({"content": [{"type": "text", "text": text}], "isError": false}),
                Err(e) => json!({"content": [{"type": "text", "text": e.to_string()}], "isError": true}),
            }
        }
        _ => return Some(error(id, -32601, &format!("Unknown method {method}"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}
const INSTRUCTIONS: &str = "Emerald is a Markdown notebook. Notes are .md files in the vault folder the user has open; paths are relative and use '/', like 'Projects/Plan.md'. Links between notes are written [[Note name]]. Call get_open_note to see what the user is looking at. Changes you make appear in Emerald at once; deleted notes go to Emerald's trash.";

fn tools() -> Value {
    let path = json!({"type": "string", "description": "Path in the vault, like 'Projects/Plan.md'. '.md' is added when there is no extension."});
    json!([
        {"name": "get_open_note", "title": "Get the open note", "description": "The note the user has open in Emerald right now, with its text, and the vault's folder name.",
         "inputSchema": {"type": "object", "properties": {}}, "annotations": {"readOnlyHint": true}},
        {"name": "list_notes", "title": "List notes", "description": "Every file in the vault, or in one folder of it, one path per line.",
         "inputSchema": {"type": "object", "properties": {"folder": {"type": "string", "description": "Only this folder, like 'Projects'. Leave out for the whole vault."}}}, "annotations": {"readOnlyHint": true}},
        {"name": "read_note", "title": "Read a note", "description": "The full text of a note.",
         "inputSchema": {"type": "object", "properties": {"path": path}, "required": ["path"]}, "annotations": {"readOnlyHint": true}},
        {"name": "search_notes", "title": "Search notes", "description": "Notes whose path or text contains the words (any case), with the matching lines.",
         "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "integer", "description": "Most notes to return, default 20."}}, "required": ["query"]}, "annotations": {"readOnlyHint": true}},
        {"name": "write_note", "title": "Write a note", "description": "Create a note, or replace a note's whole text. Folders are created as needed.",
         "inputSchema": {"type": "object", "properties": {"path": path, "content": {"type": "string", "description": "The complete Markdown text."}}, "required": ["path", "content"]}},
        {"name": "append_to_note", "title": "Append to a note", "description": "Add text at the end of a note, on a new line. Creates the note if it doesn't exist.",
         "inputSchema": {"type": "object", "properties": {"path": path, "text": {"type": "string"}}, "required": ["path", "text"]}},
        {"name": "move_note", "title": "Move or rename a note", "description": "Move a note to another folder or give it another name. Fails if the destination exists.",
         "inputSchema": {"type": "object", "properties": {"from": path, "to": path}, "required": ["from", "to"]}},
        {"name": "delete_note", "title": "Delete a note", "description": "Move a note to Emerald's trash, where the user can restore it.",
         "inputSchema": {"type": "object", "properties": {"path": path}, "required": ["path"]}, "annotations": {"destructiveHint": true}},
        {"name": "open_note", "title": "Show a note", "description": "Open a note in the user's Emerald window, to show them something.",
         "inputSchema": {"type": "object", "properties": {"path": path}, "required": ["path"]}}
    ])
}
fn arg<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a[k].as_str().ok_or_else(|| anyhow!("Missing \"{k}\""))
}
/// A vault path from what the assistant sent: `/` separators, no leading `./` or `/`, `.md` added.
pub fn note_path(p: &str) -> Result<String> {
    let p = p.trim().replace('\\', "/");
    let p = p.trim_start_matches("./").trim_matches('/');
    ensure!(!p.is_empty(), "Give a note path");
    let leaf = p.rsplit('/').next().unwrap_or(p);
    let p = if leaf.contains('.') { p.to_owned() } else { format!("{p}.md") };
    valid_name(&p).map_err(|_| anyhow!("\"{p}\" isn't a valid note path"))?;
    Ok(p)
}
fn vault(s: &Session) -> Result<PathBuf> {
    s.vault.lock().unwrap().clone().ok_or_else(|| match s.denied.lock().unwrap().as_deref() {
        Some(name) => anyhow!("The vault \"{name}\" open in Emerald isn't shared with AI assistants. The user can share it in Emerald under Settings › Experimental"),
        None => anyhow!("No vault is open in Emerald"),
    })
}
fn files(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.path().strip_prefix(root).ok()?.to_str().map(|s| s.replace(std::path::MAIN_SEPARATOR, "/")))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}
fn call(s: &Session, name: &str, a: &Value) -> Result<String> {
    let root = vault(s)?;
    match name {
        "get_open_note" => {
            let vault_name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match s.open.lock().unwrap().clone() {
                Some(n) => {
                    let text = fs::read_to_string(target(&root, &n)?).unwrap_or_default();
                    Ok(format!("Vault: {vault_name}\nOpen note: {n}\n\n{text}"))
                }
                None => Ok(format!("Vault: {vault_name}\nNo note is open.")),
            }
        }
        "list_notes" => {
            let folder = a["folder"].as_str().unwrap_or("").trim().trim_matches('/').replace('\\', "/");
            let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
            let list: Vec<String> = files(&root).into_iter().filter(|f| f.starts_with(&prefix)).collect();
            Ok(if list.is_empty() { "No files.".into() } else { list.join("\n") })
        }
        "read_note" => {
            let p = note_path(arg(a, "path")?)?;
            fs::read_to_string(target(&root, &p)?).map_err(|e| anyhow!("Can't read {p}: {e}"))
        }
        "search_notes" => {
            let q = arg(a, "query")?.to_lowercase();
            let words: Vec<&str> = q.split_whitespace().collect();
            ensure!(!words.is_empty(), "Give some words to search for");
            let limit = a["limit"].as_u64().unwrap_or(20).clamp(1, 200) as usize;
            let mut out = Vec::new();
            for f in files(&root).into_iter().filter(|f| f.ends_with(".md")) {
                let text = fs::read_to_string(root.join(&f)).unwrap_or_default();
                let hay = format!("{}\n{}", f.to_lowercase(), text.to_lowercase());
                if !words.iter().all(|w| hay.contains(w)) {
                    continue;
                }
                let lines: Vec<String> = text
                    .lines()
                    .enumerate()
                    .filter(|(_, l)| words.iter().any(|w| l.to_lowercase().contains(w)))
                    .take(3)
                    .map(|(i, l)| format!("  {}: {}", i + 1, l.chars().take(200).collect::<String>()))
                    .collect();
                out.push(format!("{f}\n{}", lines.join("\n")).trim_end().to_owned());
                if out.len() >= limit {
                    break;
                }
            }
            Ok(if out.is_empty() { "No notes match.".into() } else { out.join("\n") })
        }
        "write_note" => {
            let p = note_path(arg(a, "path")?)?;
            let existed = target(&root, &p)?.exists();
            atomic(&target(&root, &p)?, arg(a, "content")?.as_bytes())?;
            Ok(format!("{} {p}", if existed { "Replaced" } else { "Created" }))
        }
        "append_to_note" => {
            let p = note_path(arg(a, "path")?)?;
            let file = target(&root, &p)?;
            let mut text = fs::read_to_string(&file).unwrap_or_default();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(arg(a, "text")?);
            atomic(&file, text.as_bytes())?;
            Ok(format!("Appended to {p}"))
        }
        "move_note" => {
            let from = note_path(arg(a, "from")?)?;
            let mut to = note_path(arg(a, "to")?)?;
            // "Move to folder X/" keeps the name.
            if arg(a, "to")?.trim().ends_with('/') {
                to = format!("{}/{}", to.trim_end_matches(".md"), from.rsplit('/').next().unwrap_or(&from));
            }
            let src = target(&root, &from)?;
            let dst = target(&root, &to)?;
            ensure!(src.is_file(), "There is no note {from}");
            ensure!(!dst.exists(), "{to} already exists");
            if let Some(d) = dst.parent() {
                fs::create_dir_all(d)?;
            }
            fs::rename(src, dst)?;
            Ok(format!("Moved {from} to {to}"))
        }
        "delete_note" => {
            let p = note_path(arg(a, "path")?)?;
            let src = target(&root, &p)?;
            ensure!(src.is_file(), "There is no note {p}");
            let dir = root.join(".trash");
            fs::create_dir_all(&dir)?;
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            fs::rename(&src, dir.join(format!("{stamp}-{}", p.replace('/', "__"))))?;
            Ok(format!("Moved {p} to Emerald's trash"))
        }
        "open_note" => {
            let p = note_path(arg(a, "path")?)?;
            ensure!(target(&root, &p)?.is_file(), "There is no note {p}");
            s.show.lock().unwrap().push(p.clone());
            if let Some(w) = s.wake.lock().unwrap().as_ref() {
                w();
            }
            Ok(format!("Opened {p} in Emerald"))
        }
        _ => Err(anyhow!("Unknown tool {name}")),
    }
}
/// A new random token for the MCP server.
pub fn new_token() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    (0..40).map(|_| char::from(b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"[rng.gen_range(0..57)])).collect()
}
/// The text the user copies to an AI assistant so it can connect.
pub fn setup_prompt(port: u16, token: &str) -> String {
    let url = format!("http://127.0.0.1:{port}{PATH}");
    format!(
        "Emerald, my Markdown notebook, is running on this computer with an MCP server, so you can work in my notes together with me.\n\n\
MCP server (Streamable HTTP): {url}\n\
Header: Authorization: Bearer {token}\n\n\
Connect to it if you aren't yet:\n\
- Claude Code: claude mcp add --transport http emerald {url} --header \"Authorization: Bearer {token}\"\n\
- Codex: add to ~/.codex/config.toml:\n  [mcp_servers.emerald]\n  url = \"{url}\"\n  http_headers = {{ Authorization = \"Bearer {token}\" }}\n\
- Other apps (Cursor, VS Code, Claude Desktop with a bridge…): an HTTP MCP server with that URL and header.\n\n\
Then use the emerald tools: get_open_note shows the note I'm looking at; list_notes, search_notes and read_note find things; write_note, append_to_note, move_note and delete_note change notes (I see changes in Emerald at once; deleted notes go to Emerald's trash); open_note shows me a note. The server only works while Emerald is open on this computer. Keep the token private."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session(root: &Path) -> Session {
        let s = Session::default();
        *s.vault.lock().unwrap() = Some(root.to_owned());
        s
    }
    fn tool(s: &Session, name: &str, args: Value) -> (bool, String) {
        let r = answer(s, json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}})).unwrap();
        (r["result"]["isError"].as_bool().unwrap(), r["result"]["content"][0]["text"].as_str().unwrap().to_owned())
    }
    #[test]
    fn handshake_and_tool_list() {
        let s = Session::default();
        let r = answer(&s, json!({"jsonrpc": "2.0", "id": 7, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}})).unwrap();
        assert_eq!(r["id"], 7);
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert!(answer(&s, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let names: Vec<String> = answer(&s, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        assert!(names.contains(&"get_open_note".to_owned()) && names.contains(&"write_note".to_owned()));
        assert_eq!(answer(&s, json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})).unwrap()["error"]["code"], -32601);
    }
    #[test]
    fn tools_work_on_the_open_vault() {
        let dir = tempfile::tempdir().unwrap();
        let s = session(dir.path());
        assert_eq!(tool(&s, "write_note", json!({"path": "Projects/Plan", "content": "# Plan\nship it"})), (false, "Created Projects/Plan.md".into()));
        tool(&s, "append_to_note", json!({"path": "Projects/Plan.md", "text": "- tests"}));
        assert_eq!(tool(&s, "read_note", json!({"path": "Projects/Plan"})).1, "# Plan\nship it\n- tests");
        assert!(tool(&s, "search_notes", json!({"query": "SHIP"})).1.contains("Projects/Plan.md\n  2: ship it"));
        assert_eq!(tool(&s, "move_note", json!({"from": "Projects/Plan.md", "to": "Archive/"})).1, "Moved Projects/Plan.md to Archive/Plan.md");
        assert_eq!(tool(&s, "list_notes", json!({})).1, "Archive/Plan.md");
        *s.open.lock().unwrap() = Some("Archive/Plan.md".into());
        assert!(tool(&s, "get_open_note", json!({})).1.contains("Open note: Archive/Plan.md"));
        assert!(!tool(&s, "open_note", json!({"path": "Archive/Plan"})).0);
        assert_eq!(*s.show.lock().unwrap(), vec!["Archive/Plan.md".to_owned()]);
        assert!(!tool(&s, "delete_note", json!({"path": "Archive/Plan.md"})).0);
        assert!(!dir.path().join("Archive/Plan.md").exists());
        assert_eq!(fs::read_dir(dir.path().join(".trash")).unwrap().count(), 1);
    }
    #[test]
    fn paths_stay_inside_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let s = session(dir.path());
        for bad in ["../outside.md", ".trash/x.md", "a/../../b.md", "C:/Windows/x.md"] {
            let (err, msg) = tool(&s, "write_note", json!({"path": bad, "content": "x"}));
            assert!(err, "{bad}: {msg}");
        }
        assert!(tool(&s, "read_note", json!({"path": "missing"})).0);
    }
    #[test]
    fn http_wants_the_token_and_answers_json() {
        let dir = tempfile::tempdir().unwrap();
        let s = Arc::new(session(dir.path()));
        *s.token.lock().unwrap() = "secret-token".into();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}{PATH}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let app = router(s);
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async move {
                axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app).await.unwrap();
            })
        });
        let c = reqwest::blocking::Client::new();
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}});
        assert_eq!(c.post(&url).json(&init).send().unwrap().status(), 401);
        assert_eq!(c.post(&url).bearer_auth("wrong").json(&init).send().unwrap().status(), 401);
        let evil = c.post(&url).bearer_auth("secret-token").header("origin", "https://evil.example").json(&init).send().unwrap();
        assert_eq!(evil.status(), 403);
        let r: Value = c.post(&url).bearer_auth("secret-token").json(&init).send().unwrap().json().unwrap();
        assert_eq!(r["result"]["serverInfo"]["name"], "emerald");
        let n = c.post(&url).bearer_auth("secret-token").json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).send().unwrap();
        assert_eq!(n.status(), 202);
        assert_eq!(c.get(&url).bearer_auth("secret-token").send().unwrap().status(), 405);
    }
    #[test]
    fn only_local_pages_may_call() {
        let mut h = HeaderMap::new();
        assert!(allowed_origin(&h));
        h.insert("origin", "http://localhost:3000".parse().unwrap());
        assert!(allowed_origin(&h));
        h.insert("origin", "https://evil.example".parse().unwrap());
        assert!(!allowed_origin(&h));
        h.insert("origin", "http://127.0.0.1.evil.example".parse().unwrap());
        assert!(!allowed_origin(&h));
    }
}
