//! One Emerald per user. The first one to start listens on a local port and writes how to
//! reach it to `instance.json`; starting Emerald again hands the request (open a window,
//! maybe on a vault) to that one and exits. Windows, background sync and the tray icon all
//! live in the process that owns the instance.
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// How long a new start waits for a background process that is finishing a sync pass.
const HANDOVER_WAIT: Duration = Duration::from_secs(90);

/// Something another start, or the tray icon, asks the running Emerald to do.
pub enum Request {
    /// Open a window: on this vault, or (without one) bring Emerald to the front. The
    /// connection, when another start asked, gets "ok" once the request is accepted.
    Open(Option<PathBuf>, Option<TcpStream>),
    /// Fill in Settings › Sync from an emerald:// link, in a window (opening one if needed).
    Link(String, Option<TcpStream>),
    /// Sync every vault now.
    Sync,
    /// Leave background sync (the tray icon's "Quit").
    #[cfg_attr(not(windows), allow(dead_code))]
    Quit,
}
impl Request {
    /// Tell the start that asked that it can exit: this process takes care of it.
    pub fn accept(&mut self) {
        if let Request::Open(_, Some(s)) | Request::Link(_, Some(s)) = self {
            let _ = s.write_all(b"ok");
        }
    }
}

/// Where the running Emerald can be reached.
#[derive(serde::Serialize, serde::Deserialize)]
struct Handle {
    port: u16,
    /// Proves a request comes from this user's Emerald, not another program on the computer.
    key: String,
}
fn handle_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("instance.json"))
}
fn read_handle() -> Option<Handle> {
    serde_json::from_slice(&fs::read(handle_file()?).ok()?).ok()
}

/// Send one request and wait at most `wait` for the answer. `None` when nothing listens.
fn ask(h: &Handle, what: &str, wait: Duration) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, h.port).into(), Duration::from_secs(2)).ok()?;
    let _ = s.set_read_timeout(Some(wait));
    let _ = writeln!(s, "{} {what}", h.key);
    let mut answer = String::new();
    // A request that isn't accepted is answered by closing the connection.
    let _ = s.read_to_string(&mut answer);
    Some(answer)
}
fn alive(h: &Handle) -> bool {
    ask(h, "ping", Duration::from_secs(5)).is_some_and(|a| a == "pong")
}

/// The running Emerald, owned by this process.
pub struct Instance {
    key: String,
    /// For the tray icon's requests.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub tx: mpsc::Sender<Request>,
    pub rx: Arc<Mutex<mpsc::Receiver<Request>>>,
    /// The window loop's context while windows are open, to wake it for a request.
    pub wake: Arc<Mutex<Option<egui::Context>>>,
}
impl Instance {
    /// Stop being the instance, so the next start runs on its own.
    pub fn release(&self) {
        if let Some(p) = handle_file() {
            if read_handle().is_some_and(|h| h.key == self.key) {
                let _ = fs::remove_file(p);
            }
        }
    }
}

/// Become the instance, or hand `open` to the one that runs and return `None`. A start
/// for background sync only (`background`) never hands anything over: it just isn't needed.
/// `link` is an emerald:// link to hand over instead of `open`.
pub fn claim(open: Option<&Path>, background: bool, link: Option<&str>) -> Option<Instance> {
    if let Some(h) = read_handle().filter(alive) {
        if background {
            return None;
        }
        let request = match link {
            Some(l) => format!("link {l}"),
            None => format!("open {}", open.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()),
        };
        // "ok": it opens the window. Closed without an answer: it was a background process
        // that can't open windows (macOS), and it has finished and exited, so carry on here.
        if ask(&h, &request, HANDOVER_WAIT).as_deref() == Some("ok") {
            return None;
        }
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let key = hex::encode(rand::random::<[u8; 32]>());
    save_json(handle_file(), &Handle { port, key: key.clone() });
    let (tx, rx) = mpsc::channel();
    let inst = Instance { key: key.clone(), tx: tx.clone(), rx: Arc::new(Mutex::new(rx)), wake: Default::default() };
    let wake = inst.wake.clone();
    std::thread::Builder::new()
        .name("instance".into())
        .spawn(move || serve(listener, key, tx, wake))
        .ok()?;
    Some(inst)
}

fn serve(listener: TcpListener, key: String, tx: mpsc::Sender<Request>, wake: Arc<Mutex<Option<egui::Context>>>) {
    for s in listener.incoming().flatten() {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        if BufReader::new(&s).read_line(&mut line).is_err() {
            continue;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let (given, rest) = line.split_once(' ').unwrap_or((line, ""));
        if !bool::from(subtle::ConstantTimeEq::ct_eq(given.as_bytes(), key.as_bytes())) {
            continue;
        }
        let (cmd, arg) = rest.split_once(' ').unwrap_or((rest, ""));
        let mut s = s;
        let req = match cmd {
            "ping" => {
                let _ = s.write_all(b"pong");
                continue;
            }
            "open" => Request::Open((!arg.is_empty()).then(|| PathBuf::from(arg)), Some(s)),
            "link" if !arg.is_empty() => Request::Link(arg.to_owned(), Some(s)),
            "sync" => Request::Sync,
            _ => continue,
        };
        if tx.send(req).is_err() {
            return;
        }
        if let Some(ctx) = wake.lock().unwrap().as_ref() {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}
