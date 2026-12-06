//! Background sync: while no window is open, Emerald keeps the vaults syncing (and keeps
//! serving them, if this computer is the server). On Windows it shows an icon in the
//! notification area; on macOS and Linux it runs quietly. Opening a window ends it, after
//! the running passes finish, so only one part of Emerald syncs a vault at a time.
use super::instance::{Instance, Request};
use super::*;
use std::io::Write;
use std::sync::{Arc, Mutex};

/// Background sync is running (no window is open). The tray icon's tooltip follows it.
pub static RUNNING: AtomicBool = AtomicBool::new(false);

/// Sync this often without any sign of a change, to catch servers that can't announce them.
const EVERY: Duration = Duration::from_secs(60);

fn log_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("background.log"))
}
fn log(m: impl std::fmt::Display) {
    let Some(p) = log_file() else { return };
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {m}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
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
/// Whether Emerald should keep running for background sync once its last window closes.
pub fn wanted(prefs: &Prefs) -> bool {
    prefs.background_sync && (prefs.host.is_some() || !vaults_to_sync(prefs).is_empty())
}

/// Start a fresh Emerald for background sync and return right away. On macOS a process
/// that has shown windows can't stay behind without them (the system would keep sending
/// it events nobody reads), so a new one takes over there.
#[cfg(target_os = "macos")]
pub fn spawn() {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--background").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
    if let Err(e) = cmd.spawn() {
        log(format!("couldn't start background sync: {e}"));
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

/// Sync in the background until a window is wanted or the user quits. Returns the windows
/// to open (an empty list never comes back), or `None` to quit Emerald.
pub fn run(inst: &Instance) -> Option<Vec<Option<PathBuf>>> {
    if let Some(p) = log_file() {
        // Keep the log short: only what happened since the last window closed.
        let _ = fs::write(p, "");
    }
    let prefs: Prefs = load_json(prefs_file());
    log("background sync started");

    // Serve the other devices, if this computer is their server. It may already run from
    // the windows; a process that just started may find the port still held for a moment.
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

    RUNNING.store(true, Ordering::Relaxed);
    let rx = inst.rx.lock().unwrap();
    let opens = loop {
        match rx.recv() {
            Ok(mut r @ Request::Open(..)) => {
                r.accept();
                let Request::Open(p, _) = r else { unreachable!() };
                break Some(vec![p]);
            }
            Ok(mut r @ Request::Link(..)) => {
                r.accept();
                let Request::Link(l, _) = r else { unreachable!() };
                // The window that opens picks the link up.
                *PENDING_LINK.lock().unwrap() = Some(l);
                break Some(vec![None]);
            }
            Ok(Request::Sync) => w.sync_now(),
            Ok(Request::Quit) | Err(_) => break None,
        }
    };
    drop(rx);

    RUNNING.store(false, Ordering::Relaxed);
    // Finish the passes that are running, then hand over.
    w.stop.store(true, Ordering::Relaxed);
    w.sync_now();
    drop(watchers);
    for t in threads {
        let _ = t.join();
    }
    log("background sync stopped");
    opens
}

/// The icon in the Windows notification area, with a menu to open Emerald, sync or quit.
/// It shows for as long as Emerald runs, with windows open or syncing in the background.
#[cfg(windows)]
pub mod tray {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};

    fn icon() -> Option<tray_icon::Icon> {
        let img = image::load_from_memory(include_bytes!("../../../assets/emerald-32.png")).ok()?.into_rgba8();
        let (w, h) = img.dimensions();
        tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()
    }

    const OPEN_TIP: &str = "Emerald";
    const BACKGROUND_TIP: &str = "Emerald is syncing in the background";

    /// Show the icon on a thread of its own (its window messages stay apart from those of
    /// Emerald's windows) until Emerald exits. Clicks become requests; `wake` wakes the
    /// windows, while they are open, to handle them.
    pub fn show(tx: mpsc::Sender<Request>, wake: Arc<Mutex<Option<egui::Context>>>) {
        std::thread::spawn(move || {
            let open = MenuItem::new("Open Emerald", true, None);
            let sync_now = MenuItem::new("Sync now", true, None);
            let quit = MenuItem::new("Quit Emerald", true, None);
            let menu = Menu::new();
            let _ = menu.append_items(&[&open, &sync_now, &PredefinedMenuItem::separator(), &quit]);
            let mut background = RUNNING.load(Ordering::Relaxed);
            let tray = TrayIconBuilder::new().with_tooltip(if background { BACKGROUND_TIP } else { OPEN_TIP }).with_menu(Box::new(menu)).with_menu_on_left_click(false);
            let tray = match icon() {
                Some(i) => tray.with_icon(i),
                None => tray,
            };
            let tray = match tray.build() {
                Ok(t) => t,
                // No notification area (a locked-down desktop): keep syncing without an icon.
                Err(e) => return log(format!("no tray icon: {e}")),
            };
            let send = |r: Request| {
                let _ = tx.send(r);
                if let Some(ctx) = wake.lock().unwrap().as_ref() {
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                }
            };
            loop {
                let now = RUNNING.load(Ordering::Relaxed);
                if now != background {
                    background = now;
                    let _ = tray.set_tooltip(Some(if now { BACKGROUND_TIP } else { OPEN_TIP }));
                }
                // Pump this thread's window messages: the icon and its menu live on them.
                unsafe {
                    let mut msg: MSG = std::mem::zeroed();
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                while let Ok(e) = MenuEvent::receiver().try_recv() {
                    let r = if e.id == open.id() {
                        Request::Open(None, None)
                    } else if e.id == quit.id() {
                        Request::Quit
                    } else if e.id == sync_now.id() {
                        Request::Sync
                    } else {
                        continue;
                    };
                    send(r);
                }
                while let Ok(e) = TrayIconEvent::receiver().try_recv() {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        send(Request::Open(None, None));
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
}
