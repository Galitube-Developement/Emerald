//! Settings › Experimental › AI connection: the MCP server (see `emerald::mcp`) running
//! inside the app while it is on.
use anyhow::Result;
use emerald::mcp::Session;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// The saved settings of the AI connection; `None` in the preferences means off.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq)]
pub struct McpPrefs {
    pub port: u16,
    pub token: String,
    /// The vaults assistants may use. `None` is every vault: the setting from before vaults
    /// could be chosen one by one, kept for connections made then.
    #[serde(default)]
    pub vaults: Option<Vec<PathBuf>>,
}
impl Default for McpPrefs {
    fn default() -> Self {
        Self { port: 7879, token: emerald::mcp::new_token(), vaults: Some(Vec::new()) }
    }
}
impl McpPrefs {
    /// Assistants may read and change this vault.
    pub fn allows(&self, vault: &Path) -> bool {
        self.vaults.as_ref().is_none_or(|v| v.iter().any(|p| p == vault))
    }
    /// Let assistants use this vault, or stop them.
    pub fn set_allowed(&mut self, vault: &Path, on: bool) {
        let list = self.vaults.get_or_insert_with(Vec::new);
        list.retain(|p| p != vault);
        if on {
            list.push(vault.to_owned());
        }
    }
}
struct Running {
    port: u16,
    session: Arc<Session>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Start the server on 127.0.0.1, or keep the running one (taking over a new token).
pub fn start(p: &McpPrefs) -> Result<()> {
    let mut slot = RUNNING.lock().unwrap();
    if let Some(r) = slot.as_ref() {
        if r.port == p.port {
            *r.session.token.lock().unwrap() = p.token.clone();
            return Ok(());
        }
    }
    if let Some(mut old) = slot.take() {
        if let Some(s) = old.stop.take() {
            let _ = s.send(());
        }
    }
    let session = Arc::new(Session::default());
    *session.token.lock().unwrap() = p.token.clone();
    let listener = std::net::TcpListener::bind(("127.0.0.1", p.port))
        .map_err(|e| anyhow::anyhow!("Couldn't use port {} for the AI connection: {e}", p.port))?;
    listener.set_nonblocking(true)?;
    let app = emerald::mcp::router(session.clone());
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    std::thread::Builder::new().name("mcp server".into()).spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            if let Ok(l) = tokio::net::TcpListener::from_std(listener) {
                let _ = axum::serve(l, app).with_graceful_shutdown(async { let _ = rx.await; }).await;
            }
        });
    })?;
    *slot = Some(Running { port: p.port, session, stop: Some(tx) });
    Ok(())
}
/// Stop the server; its port is free again right after.
pub fn stop() {
    if let Some(mut r) = RUNNING.lock().unwrap().take() {
        if let Some(s) = r.stop.take() {
            let _ = s.send(());
        }
    }
}
/// The running server's port.
pub fn port() -> Option<u16> {
    RUNNING.lock().unwrap().as_ref().map(|r| r.port)
}
/// The running server's shared state.
pub fn session() -> Option<Arc<Session>> {
    RUNNING.lock().unwrap().as_ref().map(|r| r.session.clone())
}
