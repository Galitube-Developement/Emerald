//! Background sync: after the window closes, a small process without a window keeps the
//! vaults syncing (and keeps serving them, if this computer is the server). On Windows it
//! shows an icon in the notification area; on macOS and Linux it runs quietly. Opening
//! Emerald again stops it first, so only one of them syncs a vault at a time.
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// Sync this often without any sign of a change, to catch servers that can't announce them.
const EVERY: Duration = Duration::from_secs(60);
/// How long the window waits for a running pass to finish before it opens anyway.
const STOP_WAIT: Duration = Duration::from_secs(90);

/// Where a running background process can be reached, so the window can stop it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Handle {
    port: u16,
    /// Proves a request comes from this user's Emerald, not another program on the computer.
    key: String,
}
fn handle_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("background.json"))
}
fn read_handle() -> Option<Handle> {
    serde_json::from_slice(&fs::read(handle_file()?).ok()?).ok()
}
fn log_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("background.log"))
}
fn log(m: impl std::fmt::Display) {
    let Some(p) = log_file() else { return };
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {m}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// Ask a background process to do something and wait at most `wait` for its answer.
/// `None` when none is running.
fn ask(h: &Handle, what: &str, wait: Duration) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, h.port).into(), Duration::from_secs(2)).ok()?;
    let _ = s.set_read_timeout(Some(wait));
    let _ = writeln!(s, "{} {what}", h.key);
    let mut answer = String::new();
    // The process closes the connection when it exits, which is the real answer to "stop".
    let _ = s.read_to_string(&mut answer);
    Some(answer)
}

/// Stop the background process, if one runs, and wait until it has finished its sync pass
/// and exited. The window calls this before it opens a vault.
pub fn stop_running() {
    let Some(h) = read_handle() else { return };
    if alive(&h) {
        ask(&h, "stop", STOP_WAIT);
    } else if let Some(p) = handle_file() {
        // It crashed or the computer restarted: the file is all that's left of it.
        let _ = fs::remove_file(p);
    }
}
fn alive(h: &Handle) -> bool {
    ask(h, "ping", Duration::from_secs(5)).is_some_and(|a| a == "pong")
}
fn running() -> bool {
    read_handle().is_some_and(|h| alive(&h))
}

/// The vaults worth keeping in sync: those Emerald knows about that have a server set up.
fn vaults_to_sync(prefs: &Prefs) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in prefs.recent.iter().filter(|p| p.is_dir()) {
        let p = fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        if !out.contains(&p) && Vault::new(p.clone(), String::new()).is_ok_and(|v| sync::configured(&v)) {
            out.push(p);
        }
    }
    out
}
/// Whether closing the window should leave a background process running.
pub fn wanted(prefs: &Prefs) -> bool {
    prefs.background_sync && (prefs.host.is_some() || !vaults_to_sync(prefs).is_empty())
}

/// Start the background process and return right away. It outlives this one.
pub fn spawn() {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--background").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        // Its own process group, so closing the terminal Emerald was started from doesn't end it.
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    if let Err(e) = cmd.spawn() {
        log(format!("couldn't start background sync: {e}"));
    }
}
/// Open the Emerald window. Its start stops this process.
#[cfg(windows)]
fn open_window() {
    let Ok(exe) = std::env::current_exe() else { return };
    if let Err(e) = std::process::Command::new(exe).spawn() {
        log(format!("couldn't open Emerald: {e}"));
    }
}

/// Wakes the sync workers: on a request, a change on the server or in a vault folder.
#[derive(Clone)]
struct Workers {
    stop: Arc<AtomicBool>,
    wake: Arc<Mutex<Vec<mpsc::Sender<()>>>>,
}
impl Workers {
    fn sync_now(&self) {
        for tx in self.wake.lock().unwrap().iter() {
            let _ = tx.send(());
        }
    }
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Keep one vault in sync until told to stop.
fn worker(root: PathBuf, rx: mpsc::Receiver<()>, w: Workers) {
    let Ok(vault) = Vault::new(root.clone(), String::new()) else { return };
    let name = root.display().to_string();
    while !w.stopping() {
        let wait = match sync::run(vault.clone()) {
            Ok(s) => {
                if s.sent + s.received > 0 || s.conflicts > 0 {
                    log(format!("{name}: {s}"));
                }
                EVERY
            }
            Err(e) if e.downcast_ref::<sync::ChangedDuringSync>().is_some() => SETTLE,
            Err(e) => {
                log(format!("{name}: sync error: {e:#}"));
                ERROR_SYNC
            }
        };
        // The pass's own downloads show up as changes in the folder; they aren't news.
        while rx.try_recv().is_ok() {}
        match rx.recv_timeout(wait) {
            Ok(()) if !w.stopping() => {
                // Let a burst of changes settle into one pass.
                std::thread::sleep(SETTLE);
                while rx.try_recv().is_ok() {}
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            _ => return,
        }
    }
}
/// Ask the server, in a loop, to say when the vault changes there, like the window does.
fn listen(root: PathBuf, tx: mpsc::Sender<()>, w: Workers) {
    let Ok(vault) = Vault::new(root, String::new()) else { return };
    let mut token = String::new();
    while !w.stopping() {
        let Some(c) = sync::connection(&vault) else { return };
        match sync::wait_for_change(&c, &token) {
            Ok(Some(t)) => {
                if !token.is_empty() && t != token && tx.send(()).is_err() {
                    return;
                }
                token = t;
            }
            Ok(None) => return,
            Err(_) => {
                token = "offline".into();
                std::thread::sleep(Duration::from_secs(10));
            }
        }
    }
}
/// Files that other programs (or AI agents) change in a vault folder.
fn watch(root: &Path, tx: mpsc::Sender<()>) -> Option<notify::RecommendedWatcher> {
    let base = root.to_path_buf();
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        if matches!(ev.kind, notify::EventKind::Access(_)) {
            return;
        }
        // Hidden names hold the trash, sync state and half-written temporary files.
        let news = ev.paths.iter().any(|p| p.strip_prefix(&base).is_ok_and(|rel| !rel.as_os_str().is_empty() && !rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))));
        if news {
            let _ = tx.send(());
        }
    })
    .ok()?;
    w.watch(root, notify::RecursiveMode::Recursive).ok()?;
    Some(w)
}

/// Serve the stop, sync and ping requests from the window.
fn serve(listener: TcpListener, key: String, w: Workers, done: mpsc::Sender<TcpStream>) {
    for s in listener.incoming().flatten() {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        if BufReader::new(&s).read_line(&mut line).is_err() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let given = parts.next().unwrap_or_default();
        if !bool::from(subtle::ConstantTimeEq::ct_eq(given.as_bytes(), key.as_bytes())) {
            continue;
        }
        let mut s = s;
        match parts.next() {
            Some("ping") => {
                let _ = s.write_all(b"pong");
            }
            Some("sync") => w.sync_now(),
            Some("stop") => {
                // Answered by closing the connection once everything has stopped.
                let _ = done.send(s);
                return;
            }
            _ => {}
        }
    }
}

/// Run as the background process: `emerald --background`.
pub fn run() {
    if running() {
        return;
    }
    if let Some(p) = log_file() {
        // Keep the log short: only what happened since the window last closed.
        let _ = fs::write(p, "");
    }
    let prefs: Prefs = load_json(prefs_file());
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) {
        Ok(l) => l,
        Err(e) => return log(format!("couldn't start: {e}")),
    };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    let key = hex::encode(rand::random::<[u8; 32]>());
    save_json(handle_file(), &Handle { port, key: key.clone() });
    log("background sync started");

    // Serve the other devices, if this computer is their server. The window that just
    // closed may still hold the port for a moment.
    if let Some(h) = &prefs.host {
        let mut tries = 0;
        while let Err(e) = start_host(h) {
            tries += 1;
            if tries == 20 {
                log(format!("built-in server: {e:#}"));
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    let w = Workers { stop: Default::default(), wake: Default::default() };
    let mut threads = Vec::new();
    let mut watchers = Vec::new();
    for root in vaults_to_sync(&prefs) {
        let (tx, rx) = mpsc::channel();
        w.wake.lock().unwrap().push(tx.clone());
        watchers.extend(watch(&root, tx.clone()));
        let (r, wl) = (root.clone(), w.clone());
        std::thread::spawn(move || listen(r, tx, wl));
        let wl = w.clone();
        threads.push(std::thread::spawn(move || worker(root, rx, wl)));
    }

    let (done_tx, done_rx) = mpsc::channel::<TcpStream>();
    {
        let (w, key, done_tx) = (w.clone(), key.clone(), done_tx.clone());
        std::thread::spawn(move || serve(listener, key, w, done_tx));
    }
    // The tray icon runs on this thread on Windows; elsewhere, wait for the window's stop.
    // The window waiting for this process to stop, held until it really has.
    #[cfg(windows)]
    let (open, caller) = tray::run(&w, done_rx);
    #[cfg(not(windows))]
    let caller = done_rx.recv().ok();

    // Finish the passes that are running, then go.
    w.stop.store(true, Ordering::Relaxed);
    w.sync_now();
    drop(watchers);
    for t in threads {
        let _ = t.join();
    }
    if let Some(p) = handle_file() {
        if read_handle().is_some_and(|h| h.key == key) {
            let _ = fs::remove_file(p);
        }
    }
    log("background sync stopped");
    drop(caller);
    #[cfg(windows)]
    if open {
        open_window();
    }
}

/// The icon in the Windows notification area, with a menu to open Emerald, sync or quit.
#[cfg(windows)]
mod tray {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};

    fn icon() -> Option<tray_icon::Icon> {
        let img = image::load_from_memory(include_bytes!("../../../assets/emerald-32.png")).ok()?.into_rgba8();
        let (w, h) = img.dimensions();
        tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()
    }

    /// Show the icon until the user quits or opens Emerald, or the window asks this process
    /// to stop. Returns whether Emerald should open afterwards, and the window that asked.
    pub fn run(w: &Workers, stop: mpsc::Receiver<TcpStream>) -> (bool, Option<TcpStream>) {
        let open = MenuItem::new("Open Emerald", true, None);
        let sync_now = MenuItem::new("Sync now", true, None);
        let quit = MenuItem::new("Quit background sync", true, None);
        let menu = Menu::new();
        let _ = menu.append_items(&[&open, &sync_now, &PredefinedMenuItem::separator(), &quit]);
        let tray = TrayIconBuilder::new().with_tooltip("Emerald is syncing in the background").with_menu(Box::new(menu)).with_menu_on_left_click(false);
        let tray = match icon() {
            Some(i) => tray.with_icon(i),
            None => tray,
        };
        let _tray = match tray.build() {
            Ok(t) => t,
            Err(e) => {
                // No notification area (a locked-down desktop): keep syncing without an icon.
                log(format!("no tray icon: {e}"));
                return (false, stop.recv().ok());
            }
        };
        loop {
            // Pump this thread's window messages: the icon and its menu live on them.
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if let Ok(caller) = stop.try_recv() {
                return (false, Some(caller));
            }
            while let Ok(e) = MenuEvent::receiver().try_recv() {
                if e.id == open.id() {
                    return (true, None);
                }
                if e.id == quit.id() {
                    return (false, None);
                }
                if e.id == sync_now.id() {
                    w.sync_now();
                }
            }
            while let Ok(e) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    return (true, None);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
