//! Several windows in one Emerald. Each window shows one vault in its own `Notebook`. The
//! first window is eframe's root viewport; the others are deferred viewports, so each one
//! repaints on its own (a window on a hidden Wayland workspace doesn't hold up the rest).
use super::instance::{Instance, Request};
use super::*;
use egui::util::IdTypeMap;
use anyhow::Result;
use egui::{ViewportBuilder, ViewportCommand, ViewportId};
use std::sync::{Arc, Mutex};

/// Every open window's viewport, so threads can wake whichever window waits for them.
static VIEWPORTS: Mutex<Vec<ViewportId>> = Mutex::new(Vec::new());
/// Which vault each window shows.
static OPEN: Mutex<Vec<(PathBuf, ViewportId)>> = Mutex::new(Vec::new());
/// The notes open in each window's tabs (vault, note, window). A note is open in one
/// window only: opening it elsewhere brings that window forward instead.
static NOTES: Mutex<Vec<(PathBuf, String, ViewportId)>> = Mutex::new(Vec::new());
/// What the windows asked the window loop to do.
static ASKED: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
enum Ask {
    /// Open a vault in a window: always a new one with `new`, else the one showing it.
    Vault(PathBuf, bool),
    /// Bring this window forward and show the note in it.
    Note(ViewportId, String),
}
/// The window loop's context while it runs.
static CTX: Mutex<Option<egui::Context>> = Mutex::new(None);

/// Wake every window, from a thread that finished something one of them waits for.
pub fn wake(ctx: &egui::Context) {
    ctx.request_repaint_of(ViewportId::ROOT);
    for id in VIEWPORTS.lock().unwrap().iter() {
        ctx.request_repaint_of(*id);
    }
}
fn ask(a: Ask) {
    ASKED.lock().unwrap().push(a);
    if let Some(ctx) = CTX.lock().unwrap().as_ref() {
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}
/// Open `path` in a new window (`new`), or bring forward a window that shows it already.
pub fn open_window(path: PathBuf, new: bool) {
    ask(Ask::Vault(path, new));
}
/// If another window than `mine` has `note` of vault `root` open, bring that window forward
/// with the note showing, and say so.
pub fn show_note_elsewhere(mine: ViewportId, root: &Path, note: &str) -> bool {
    let other = NOTES.lock().unwrap().iter().find(|(r, n, id)| *id != mine && r == root && n == note).map(|(_, _, id)| *id);
    if let Some(id) = other {
        ask(Ask::Note(id, note.to_owned()));
    }
    other.is_some()
}
/// Whether a window other than the one showing `mine` has `path` open.
pub fn open_elsewhere(mine: &Path, path: &Path) -> bool {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    path != mine && OPEN.lock().unwrap().iter().any(|(p, _)| *p == path)
}

/// Run `f` with this window's widget state (scroll offsets, text cursors, undo, panel
/// widths) in place of the shared one, so windows don't trade it. The state egui keeps
/// for the whole pass (text selection, drag and drop) stays with the pass.
fn with_data<R>(ctx: &egui::Context, data: &mut IdTypeMap, f: impl FnOnce() -> R) -> R {
    let swap = |data: &mut IdTypeMap| {
        let labels = egui::text_selection::LabelSelectionState::load(ctx);
        let dnd = ctx.data(|d| d.get_temp::<egui::DragAndDrop>(egui::Id::NULL));
        ctx.data_mut(|d| std::mem::swap(d, data));
        labels.store(ctx);
        ctx.data_mut(|d| match dnd {
            Some(x) => d.insert_temp(egui::Id::NULL, x),
            None => drop(d.remove_temp::<egui::DragAndDrop>(egui::Id::NULL)),
        });
    };
    swap(data);
    let r = f();
    swap(data);
    r
}

/// Where the first window was and how big, so it opens the same way next time (after a
/// restart or an update too). In logical points, as the window system counts them.
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Clone, Copy, Default)]
struct Geometry {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    maximized: bool,
}
fn geometry_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("window.json"))
}
/// The saved geometry, if there is one.
fn saved_geometry() -> Option<Geometry> {
    let g: Geometry = load_json(geometry_file());
    (g != Geometry::default()).then_some(g)
}
impl Geometry {
    /// Its size and place are usable (a window only ever maximized has none).
    fn sized(&self) -> bool {
        self.w >= 400. && self.h >= 300. && self.w < 20_000. && self.h < 20_000. && self.x.is_finite() && self.y.is_finite()
    }
}
/// The first window's viewport: like the others, but where and as big as it was last time.
fn root_viewport() -> ViewportBuilder {
    let mut v = note_viewport();
    if let Some(g) = saved_geometry() {
        if g.sized() {
            v = v.with_inner_size([g.w, g.h]).with_position([g.x, g.y]);
        }
        v = v.with_maximized(g.maximized);
    }
    v
}

/// A note window: on Windows without the system's title bar, since it draws its own.
fn note_viewport() -> ViewportBuilder {
    viewport().with_decorations(!titlebar::ON)
}
/// The window's size, icon and app ID, for the first window and every later one.
pub fn viewport() -> ViewportBuilder {
    // On Linux the app ID (Wayland app_id, X11 WM_CLASS) must match the installed
    // dev.emerald.Vault.desktop, or docks show a generic icon named "Unknown".
    let viewport = ViewportBuilder::default().with_inner_size([1060., 720.]).with_app_id("dev.emerald.Vault").with_title("Emerald");
    // On macOS, the Dock icon comes from the app bundle's AppIcon.icns. Setting a
    // runtime window icon here overrides it with the generic window PNG in the Dock.
    // Leaving it unset is no better: eframe then puts its own "e" icon in the Dock.
    // An empty icon is the one value that makes eframe leave the Dock icon alone.
    #[cfg(target_os = "macos")]
    let viewport = viewport.with_icon(egui::IconData::default());
    #[cfg(not(target_os = "macos"))]
    let viewport = {
        static ICON: std::sync::OnceLock<Arc<egui::IconData>> = std::sync::OnceLock::new();
        let icon = ICON.get_or_init(|| {
            let icon = image::load_from_memory(include_bytes!("../../../assets/emerald-256.png")).expect("valid Emerald app icon").into_rgba8();
            let (width, height) = icon.dimensions();
            Arc::new(egui::IconData { rgba: icon.into_raw(), width, height })
        });
        viewport.with_icon(icon.clone())
    };
    viewport
}
/// The vault folder's sync state, shared by every window that shows it, so their sync
/// passes take turns instead of running over each other.
pub fn shared_vault(path: PathBuf) -> Result<Vault> {
    static VAULTS: Mutex<Vec<Vault>> = Mutex::new(Vec::new());
    let v = Vault::new(path, String::new())?;
    let mut all = VAULTS.lock().unwrap();
    if let Some(known) = all.iter().find(|k| k.root == v.root) {
        return Ok(known.clone());
    }
    all.push(v.clone());
    Ok(v)
}
fn title(nb: &Notebook) -> String {
    match nb.vault.root.file_name() {
        Some(n) => format!("{} – Emerald", n.to_string_lossy()),
        None => "Emerald".into(),
    }
}

struct Win {
    id: ViewportId,
    nb: Arc<Mutex<Notebook>>,
    data: Arc<Mutex<IdTypeMap>>,
}
impl Win {
    fn new(id: ViewportId, nb: Notebook) -> Self {
        Self { id, nb: Arc::new(Mutex::new(nb)), data: Default::default() }
    }
}

/// The windows of one run of the window loop. It ends when the last window closes.
struct Shell {
    /// The first one is the root viewport.
    wins: Vec<Win>,
    next: u64,
    rx: Arc<Mutex<mpsc::Receiver<Request>>>,
    pending: Vec<PathBuf>,
    /// The window used last, which "open Emerald" without a vault brings forward.
    focused: ViewportId,
    root_title: String,
    /// The first window's geometry as last saved, and since when it differs, unsaved.
    geometry: Option<Geometry>,
    moved: Option<Instant>,
}

/// Show windows until the last one closes: one for each of `opens` (`None` is the vault
/// used last). `first` is (first run, open the log), for the first window Emerald shows.
pub fn run(inst: &Instance, opens: Vec<Option<PathBuf>>, first: Option<(bool, bool)>) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: root_viewport(),
        vsync: VSYNC,
        // OpenGL flickers on some Windows drivers; DirectX via wgpu does not.
        #[cfg(windows)]
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    let (rx, wake) = (inst.rx.clone(), inst.wake.clone());
    let r = eframe::run_native(
        "Emerald",
        options,
        Box::new(move |cc| {
            fonts(&cc.egui_ctx);
            *wake.lock().unwrap() = Some(cc.egui_ctx.clone());
            *CTX.lock().unwrap() = Some(cc.egui_ctx.clone());
            let mut opens = opens.into_iter().map(|p| p.unwrap_or_else(startup_vault));
            let mut nb = Notebook::new(opens.next().unwrap_or_else(startup_vault))?;
            let link = PENDING_LINK.lock().unwrap().take();
            if let Some((first_run, verbose)) = first {
                nb.show_log = verbose;
                let flag = nb.vault.root.join(".emerald-tour");
                if link.is_some() {
                    // Someone clicked a connect link: show what it asks for instead of the tour.
                    let _ = fs::write(flag, "");
                } else if first_run {
                    // Offer to import a folder or download a server vault before the tour.
                    nb.welcome = true;
                    let _ = fs::write(flag, "");
                } else if !flag.exists() {
                    nb.tour = Some(0);
                    let _ = fs::write(flag, "");
                }
            }
            if let Some(l) = link {
                nb.open_link(&l);
            }
            Ok(Box::new(Shell { wins: vec![Win::new(ViewportId::ROOT, nb)], next: 0, rx, pending: opens.collect(), focused: ViewportId::ROOT, root_title: String::new(), geometry: saved_geometry(), moved: None }))
        }),
    );
    *inst.wake.lock().unwrap() = None;
    *CTX.lock().unwrap() = None;
    VIEWPORTS.lock().unwrap().clear();
    OPEN.lock().unwrap().clear();
    ASKED.lock().unwrap().clear();
    r
}

impl Shell {
    /// Remember the first window's size and place, once it has stopped moving for a moment
    /// (or right away when it closes), so dragging doesn't write the file every frame.
    fn keep_geometry(&mut self, ctx: &egui::Context, closing: bool) {
        let (outer, inner, maximized, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if minimized {
            return;
        }
        // egui's points grow with the zoom; the window system's don't.
        let z = ctx.zoom_factor();
        let now = match (outer, inner) {
            // While maximized, keep the size to come back to and only note the state.
            _ if maximized => self.geometry.map(|g| Geometry { maximized: true, ..g }).unwrap_or(Geometry { maximized: true, ..Default::default() }),
            (Some(o), Some(i)) => Geometry { x: o.min.x * z, y: o.min.y * z, w: i.width() * z, h: i.height() * z, maximized: false },
            _ => return,
        };
        if Some(now) == self.geometry {
            self.moved = None;
            return;
        }
        let since = *self.moved.get_or_insert_with(Instant::now);
        if closing || since.elapsed() >= Duration::from_millis(500) {
            save_json(geometry_file(), &now);
            self.geometry = Some(now);
            self.moved = None;
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
    fn focus(&self, ctx: &egui::Context, id: ViewportId) {
        #[cfg(target_os = "macos")]
        mac::unhide();
        ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
    }
    /// Open a window on `path`: a new one with `new`, else the one that shows it already.
    fn open(&mut self, ctx: &egui::Context, path: Option<PathBuf>, new: bool) {
        let Some(path) = path else {
            return self.focus(ctx, self.focused);
        };
        let path = fs::canonicalize(&path).unwrap_or(path);
        if !new {
            if let Some(w) = self.wins.iter().find(|w| w.id == self.focused && w.nb.lock().unwrap().vault.root == path).or_else(|| self.wins.iter().find(|w| w.nb.lock().unwrap().vault.root == path)) {
                return self.focus(ctx, w.id);
            }
        }
        match Notebook::new(path) {
            Ok(mut nb) => {
                // Notes the other windows have open stay there; this window starts without them.
                let taken: Vec<String> = NOTES.lock().unwrap().iter().filter(|(r, ..)| *r == nb.vault.root).map(|(_, n, _)| n.clone()).collect();
                nb.tabs.retain(|t| !taken.contains(t));
                if taken.contains(&nb.doc.name) {
                    nb.doc = Default::default();
                    if let Some(t) = nb.tabs.last().cloned() {
                        let _ = nb.load(t);
                    }
                }
                nb.secondary = true;
                nb.say("Vault opened");
                self.next += 1;
                let id = ViewportId::from_hash_of(("emerald-window", self.next));
                nb.viewport = id;
                self.wins.push(Win::new(id, nb));
            }
            Err(e) => self.wins[0].nb.lock().unwrap().fail(e),
        }
    }
}

impl eframe::App for Shell {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // Requests from other starts of Emerald, and from the windows themselves.
        let mut opens: Vec<Option<PathBuf>> = self.pending.drain(..).map(Some).collect();
        while let Ok(mut r) = self.rx.lock().unwrap().try_recv() {
            r.accept();
            match r {
                Request::Open(p, _) => opens.push(p),
                Request::Link(l, _) => {
                    let id = self.wins.iter().find(|w| w.id == self.focused).map_or(ViewportId::ROOT, |w| w.id);
                    if let Some(w) = self.wins.iter().find(|w| w.id == id) {
                        w.nb.lock().unwrap().open_link(&l);
                    }
                    self.focus(ctx, id);
                    ctx.request_repaint_of(id);
                }
                Request::Sync => {
                    for w in &self.wins {
                        let mut nb = w.nb.lock().unwrap();
                        if nb.sync_state != SyncState::Off {
                            nb.sync_wanted = true;
                        }
                    }
                    wake(ctx);
                }
                // The tray icon's "Quit Emerald": close every window and don't stay behind.
                Request::Quit => {
                    NO_BACKGROUND.store(true, Ordering::Relaxed);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        for p in opens {
            self.open(ctx, p, false);
        }
        let asked: Vec<Ask> = ASKED.lock().unwrap().drain(..).collect();
        for a in asked {
            match a {
                Ask::Vault(p, new) => self.open(ctx, Some(p), new),
                Ask::Note(id, note) => {
                    if let Some(w) = self.wins.iter().find(|w| w.id == id) {
                        let mut nb = w.nb.lock().unwrap();
                        if let Err(e) = nb.open(note) {
                            nb.fail(e);
                        }
                        self.focus(ctx, id);
                        ctx.request_repaint_of(id);
                    }
                }
            }
        }

        // Closing to install an update: every window goes, and Emerald quits.
        let quitting = NO_BACKGROUND.load(Ordering::Relaxed);
        if quitting && self.wins.len() > 1 {
            for w in self.wins.drain(1..) {
                let _ = w.nb.lock().unwrap().save();
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        for w in &self.wins {
            if ctx.input_for(w.id, |i| i.viewport().focused) == Some(true) {
                self.focused = w.id;
            }
        }

        // The first window.
        let closing = {
            let root = &self.wins[0];
            let mut nb = root.nb.lock().unwrap();
            with_data(ctx, &mut root.data.lock().unwrap(), || nb.frame(ctx));
            if titlebar::ON {
                titlebar::resize_edges(ctx);
            }
            let t = title(&nb);
            if t != self.root_title {
                ctx.send_viewport_cmd(ViewportCommand::Title(t.clone()));
                self.root_title = t;
            }
            nb.closing
        };
        self.keep_geometry(ctx, closing);
        // On macOS, closing the last window keeps Emerald open, like other Mac apps: it hides
        // (the notes are saved already) and comes back when its Dock icon is clicked. Cmd+Q,
        // the menu's Quit and installing an update still quit.
        #[cfg(target_os = "macos")]
        let closing = if closing && self.wins.len() == 1 && !quitting && !ctx.input(|i| i.modifiers.mac_cmd && i.key_down(egui::Key::Q)) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.wins[0].nb.lock().unwrap().closing = false;
            mac::hide();
            false
        } else {
            closing
        };
        if closing && (self.wins.len() == 1 || quitting) {
            // The last window closes and the window loop ends. On Windows a closed window is
            // only destroyed once the loop runs again, which background sync doesn't do: hide
            // it now, while the loop still runs, or it stays on screen, frozen.
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        if closing && self.wins.len() > 1 && !quitting {
            // Closing the first window would end them all. It takes over another window's
            // vault and place instead, and that window goes.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            let i = self.wins.iter().position(|w| w.id == self.focused).filter(|&i| i > 0).unwrap_or(self.wins.len() - 1);
            let other = self.wins.remove(i);
            let (outer, inner, maximized) = ctx.input_for(other.id, |i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().maximized));
            {
                let mut old = self.wins[0].nb.lock().unwrap();
                let mut nb = other.nb.lock().unwrap();
                nb.secondary = false;
                nb.closing = false;
                nb.viewport = ViewportId::ROOT;
                nb.adopt_updates(&mut old);
            }
            self.wins[0].nb = other.nb;
            self.wins[0].data = other.data;
            if maximized == Some(true) {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
                if let Some(r) = outer {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(r.min));
                }
                if let Some(r) = inner {
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(r.size()));
                }
            }
            self.focused = ViewportId::ROOT;
            ctx.request_repaint();
        }

        // The other windows: each paints itself when it needs to.
        self.wins.retain(|w| w.id == ViewportId::ROOT || !w.nb.lock().unwrap().closing);
        for w in self.wins.iter().skip(1) {
            let t = title(&w.nb.lock().unwrap());
            let (nb, data) = (w.nb.clone(), w.data.clone());
            ctx.show_viewport_deferred(w.id, note_viewport().with_title(t), move |ctx, _| {
                let mut nb = nb.lock().unwrap();
                with_data(ctx, &mut data.lock().unwrap(), || nb.frame(ctx));
                if titlebar::ON {
                    titlebar::resize_edges(ctx);
                }
                if nb.closing {
                    // The first window drops it from the list.
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
            });
        }
        *VIEWPORTS.lock().unwrap() = self.wins.iter().map(|w| w.id).collect();
        let (mut open, mut notes) = (Vec::new(), Vec::new());
        for w in &self.wins {
            let nb = w.nb.lock().unwrap();
            open.push((nb.vault.root.clone(), w.id));
            for t in nb.tabs.iter().chain(std::iter::once(&nb.doc.name)).filter(|t| !t.is_empty()) {
                notes.push((nb.vault.root.clone(), t.clone(), w.id));
            }
        }
        *OPEN.lock().unwrap() = open;
        *NOTES.lock().unwrap() = notes;
    }
}

/// Hiding and showing the whole app on macOS, the way the red button of a Mac app's last
/// window does. A hidden app comes back when its Dock icon is clicked.
#[cfg(target_os = "macos")]
mod mac {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    fn app() -> *mut AnyObject {
        unsafe { msg_send![class!(NSApplication), sharedApplication] }
    }
    pub fn hide() {
        let app = app();
        if !app.is_null() {
            unsafe {
                let _: () = msg_send![app, hide: std::ptr::null_mut::<AnyObject>()];
            }
        }
    }
    pub fn unhide() {
        let app = app();
        if !app.is_null() {
            unsafe {
                let _: () = msg_send![app, unhide: std::ptr::null_mut::<AnyObject>()];
            }
        }
    }
}
