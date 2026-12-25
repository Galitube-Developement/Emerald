#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use anyhow::{ensure, Result};
use clap::Parser;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use emerald::{atomic, digest, index, sync, target, update, Index, Vault};
use notify::Watcher;
#[path = "emerald/background.rs"]
mod background;
#[path = "emerald/instance.rs"]
mod instance;
#[path = "emerald/fileview.rs"]
mod fileview;
#[path = "emerald/login.rs"]
mod login;
#[path = "emerald/shell.rs"]
mod shell;
#[path = "emerald/titlebar.rs"]
mod titlebar;
use plugins::{Plugin, PluginPrefs};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};
#[path = "emerald/plugins.rs"]
mod plugins;
#[path = "emerald/m3.rs"]
mod m3;
#[path = "emerald/settings_nav.rs"]
mod settings_nav;
#[path = "emerald/ai.rs"]
mod ai;
use settings_nav::{page, shown, visible, Section, GROUPS};
/// How long the user must stop typing or clicking before the open note is saved and synced.
const PAUSE: Duration = Duration::from_secs(3);
/// While the user stays away, sync this often to pick up changes from other computers.
const IDLE_SYNC: Duration = Duration::from_secs(10);
/// How often Emerald asks GitHub whether a newer version is out.
const UPDATE_CHECK: Duration = Duration::from_secs(12 * 60 * 60);
/// After a sync error, wait this long before trying again on its own.
const ERROR_SYNC: Duration = Duration::from_secs(30);
/// Wait for files that other programs write into the vault to settle before syncing them.
const SETTLE: Duration = Duration::from_secs(1);
/// The shop page for a rented sync server (Settings › Hosted Sync).
const HOSTED_URL: &str = "https://shop.galitube.de/products/emerald-sync?ref=emerald-app";
/// How to run a sync server yourself.
const SELF_HOST_URL: &str = "https://github.com/Galitube-Developement/Emerald/blob/main/SERVER_SETUP.md";

#[derive(Parser)]
#[command(version)]
struct Args {
    #[arg(long)]
    vault: Option<PathBuf>,
    /// Open the log pane at start
    #[arg(long)]
    verbose: bool,
    /// Keep the vaults syncing without opening a window (what closing the last window
    /// leaves running)
    #[arg(long)]
    background: bool,
    /// Started by the system at login: sync in the background if that is turned on,
    /// otherwise open the window
    #[arg(long, hide = true)]
    login: bool,
    /// An emerald://pair or emerald://connect link, as a shop or another device hands out.
    /// It fills in Settings › Sync; nothing connects until you confirm. A Markdown file
    /// instead opens on its own in a small window, outside any vault.
    link: Option<String>,
}
/// Set when Emerald closes to install an update: nothing may keep running then.
static NO_BACKGROUND: AtomicBool = AtomicBool::new(false);
/// An emerald:// link waiting for a window: from this start's command line, or handed over
/// by another start. The next window to open (or the focused one) fills in Settings › Sync.
static PENDING_LINK: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The vault made on first launch: `Emerald` in the chosen vaults folder, else Documents/Emerald.
fn default_vault() -> PathBuf {
    chosen_vaults_folder().unwrap_or_else(|| dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default()).join("Emerald")
}
/// The folder for vaults the user chose: in Settings › Vaults, else in the Windows installer.
fn chosen_vaults_folder() -> Option<PathBuf> {
    // Read once per settings change: the setup window asks on every frame.
    static CACHE: std::sync::Mutex<Option<(u64, Option<PathBuf>)>> = std::sync::Mutex::new(None);
    let gen = PREFS_GEN.load(Ordering::Relaxed);
    let mut c = CACHE.lock().unwrap();
    if let Some((_, v)) = c.as_ref().filter(|(g, _)| *g == gen) {
        return v.clone();
    }
    let prefs: Prefs = load_json(prefs_file());
    let v = prefs.vaults_folder.or_else(installer_vaults_folder).filter(|p| !p.as_os_str().is_empty());
    *c = Some((gen, v.clone()));
    v
}
/// The vaults folder picked in the Windows installer (saved in the registry by the MSI).
#[cfg(not(test))]
fn installer_vaults_folder() -> Option<PathBuf> {
    update::installer_folder("VaultsDir")
}
#[cfg(test)]
fn installer_vaults_folder() -> Option<PathBuf> {
    None
}
/// The vault to open at start: the one used last that still exists, else the default. Opening
/// the default every time used to put it back in the list after the user removed it.
fn startup_vault() -> PathBuf {
    let prefs: Prefs = load_json(prefs_file());
    prefs.recent.into_iter().find(|p| p.is_dir()).unwrap_or_else(default_vault)
}
/// Wayland compositors (Hyprland, Sway, ...) stop sending frame callbacks to a window
/// on a hidden workspace. With vsync, the next buffer swap then blocks the UI thread
/// until the window is shown again; meanwhile Wayland events pile up and the
/// compositor may drop the connection, which crashes the app. Emerald only repaints
/// on input and timers, and compositors don't tear, so Linux runs without vsync.
const VSYNC: bool = !cfg!(target_os = "linux");
fn main() -> eframe::Result<()> {
    let args = Args::parse();
    // A file opened from the file manager gets its own window and process. It shares nothing
    // with the vaults, so it doesn't need (or wait for) the running Emerald.
    if let Some(file) = args.link.as_deref().and_then(fileview::file_arg) {
        return fileview::run(file);
    }
    let background = args.background || (args.login && background::wanted(&load_json(prefs_file())));
    let vault = args.vault.map(|p| std::path::absolute(&p).unwrap_or(p));
    // One Emerald per user: if one runs, it opens the window and this start ends here.
    // An emerald:// link always opens a window, never just background sync.
    let link = args.link.filter(|l| !background && l.lines().count() == 1);
    let Some(inst) = instance::claim(vault.as_deref(), background, link.as_deref()) else {
        return Ok(());
    };
    login::refresh();
    // The tray icon stays for as long as Emerald runs.
    #[cfg(windows)]
    background::tray::show(inst.tx.clone(), inst.wake.clone());
    let first_run = vault.is_none() && prefs_file().is_some_and(|p| !p.exists());
    let mut first = Some((first_run, args.verbose));
    *PENDING_LINK.lock().unwrap() = link;
    let mut opens = if background { Vec::new() } else { vec![vault] };
    let result = loop {
        if opens.is_empty() {
            match background::run(&inst) {
                Some(o) => opens = o,
                None => break Ok(()),
            }
        }
        if let Err(e) = shell::run(&inst, std::mem::take(&mut opens), first.take()) {
            break Err(e);
        }
        // The last window closed.
        if NO_BACKGROUND.load(Ordering::Relaxed) || !background::wanted(&load_json(prefs_file())) {
            break Ok(());
        }
        #[cfg(target_os = "macos")]
        {
            inst.release();
            background::spawn();
            return Ok(());
        }
    };
    inst.release();
    result
}

// ---------------------------------------------------------------- theme

/// The colours the client paints with: Material 3 colour roles made from the accent the
/// user picked (see m3.rs), light or dark.
struct Pal {
    /// Editor surface.
    bg: Color32,
    /// Sidebar and side panels (surface container low).
    side: Color32,
    ribbon: Color32,
    /// Dividers (outline variant).
    line: Color32,
    /// Borders that must be seen: outlined buttons, text fields (outline).
    outline: Color32,
    text: Color32,
    muted: Color32,
    hover: Color32,
    /// Selected rows, tabs and toggles (secondary container), and the text on them.
    sel: Color32,
    on_sel: Color32,
    /// Primary: filled buttons, links, the cursor, focus.
    accent: Color32,
    /// Text on an accent-filled button.
    on_accent: Color32,
    /// Dialogs, menus and cards (surface container high).
    raised: Color32,
    link: Color32,
    red: Color32,
    amber: Color32,
    /// Background and text of code in the editor.
    code_bg: Color32,
    code: Color32,
}
static IS_LIGHT: AtomicBool = AtomicBool::new(false);
/// The palette in use. Replaced (and the old one leaked, a few hundred bytes) only when the
/// theme or accent changes.
static PAL: std::sync::atomic::AtomicPtr<Pal> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
fn pal() -> &'static Pal {
    let p = PAL.load(Ordering::Acquire);
    if p.is_null() {
        set_pal(m3::palette(m3::Accent::default(), false))
    } else {
        // SAFETY: PAL only ever holds pointers from Box::leak, which are never freed.
        unsafe { &*p }
    }
}
fn set_pal(p: Pal) -> &'static Pal {
    let p: &'static mut Pal = Box::leak(Box::new(p));
    PAL.store(p, Ordering::Release);
    p
}
fn fonts(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../../assets/Inter-Regular.ttf"))),
    );
    fonts.font_data.insert(
        "inter-bold".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../../assets/Inter-SemiBold.ttf"))),
    );
    // Inter first; keep egui's bundled fonts as fallbacks for symbols such as ⟳.
    let fallback = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.insert(egui::FontFamily::Proportional, [vec!["inter".to_owned()], fallback.clone()].concat());
    fonts.families.insert(egui::FontFamily::Name("bold".into()), [vec!["inter-bold".to_owned()], fallback].concat());
    // Monospace stays egui's bundled code font, for code in the editor and preview.
    ctx.set_fonts(fonts);
    // egui keeps a dark and a light style and picks one by the system theme. Both get these
    // proportions, or a window that starts in light mode gets egui's defaults instead.
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily, FontId, TextStyle};
        // Compact, desktop-tool proportions.
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.)),
            (TextStyle::Body, FontId::proportional(13.)),
            (TextStyle::Button, FontId::proportional(13.)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
            (TextStyle::Heading, FontId::new(15., FontFamily::Name("bold".into()))),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(6., 4.);
        s.spacing.button_padding = Vec2::new(8., 3.);
        s.spacing.interact_size.y = 22.;
        s.spacing.window_margin = egui::Margin::same(12);
        s.spacing.menu_margin = egui::Margin::same(5);
        s.spacing.scroll = egui::style::ScrollStyle::solid();
    });
}
fn apply_theme(ctx: &egui::Context, light: bool, accent: m3::Accent) {
    IS_LIGHT.store(light, Ordering::Relaxed);
    let p = set_pal(m3::palette(accent, light));
    let mut v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = p.bg;
    // Windows, menus and popups float on a raised surface (M3 surface container high).
    v.window_fill = p.raised;
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.side;
    // Selected text: the primary colour, light enough that the text stays readable.
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    // Selected rows, tabs and toggles: the secondary container with its own text colour.
    v.selection.stroke = egui::Stroke::new(1.0_f32, p.on_sel);
    v.text_cursor.stroke = egui::Stroke::new(2.0_f32, p.accent);
    v.hyperlink_color = p.link;
    v.window_stroke = egui::Stroke::new(1.0_f32, p.line);
    // M3 shapes, scaled to a desktop's denser layout: large for windows, medium for menus.
    v.window_corner_radius = egui::CornerRadius::same(16);
    v.menu_corner_radius = egui::CornerRadius::same(10);
    let shade = |a: u8| Color32::from_black_alpha(if light { a / 3 } else { a });
    v.window_shadow = egui::Shadow { offset: [0, 10], blur: 28, spread: 0, color: shade(120) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: shade(90) };
    // Buttons are pills; text fields and other boxes get M3's small rounding.
    let r = egui::CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, p.line);
    // Plain buttons are M3 tonal buttons: a quiet container that darkens or lightens under
    // the pointer, without an outline.
    w.inactive.weak_bg_fill = p.raised;
    w.inactive.bg_fill = p.bg;
    w.inactive.bg_stroke = egui::Stroke::new(1.0_f32, p.line);
    w.hovered.weak_bg_fill = m3::over(p.raised, p.text, 0.08);
    w.hovered.bg_fill = m3::over(p.bg, p.text, 0.08);
    w.hovered.bg_stroke = egui::Stroke::new(1.0_f32, p.outline);
    w.active.weak_bg_fill = m3::over(p.raised, p.text, 0.12);
    w.active.bg_fill = p.sel;
    // egui draws keyboard focus with the "active" look, so this is also the focus ring.
    w.active.bg_stroke = egui::Stroke::new(1.5_f32, p.accent);
    // Text colour via the widget strokes rather than override_text_color, which would
    // also repaint hyperlinks in plain text colour.
    for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        x.corner_radius = r;
        x.fg_stroke.color = p.text;
    }
    w.open.weak_bg_fill = p.sel;
    w.open.fg_stroke.color = p.on_sel;
    // Use these colours whichever theme egui thinks is current, and tell it which one that
    // is, so it doesn't switch to its own style (and the title bar matches).
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.set_theme(if light { egui::Theme::Light } else { egui::Theme::Dark });
}
// Icons are from Lucide (lucide.dev); assets/icons/update-icons.mjs fetches them.
macro_rules! ico {
    ($n:literal) => {
        egui::include_image!(concat!("../../assets/icons/", $n, ".svg"))
    };
}
fn svg(name: &str) -> egui::ImageSource<'static> {
    match name {
        "side" => ico!("side"),
        "split" => ico!("split"),
        "files" => ico!("files"),
        "search" => ico!("search"),
        "graph" => ico!("graph"),
        "today" => ico!("today"),
        "pal" => ico!("pal"),
        "sync" => ico!("sync"),
        "set" => ico!("set"),
        "new" => ico!("new"),
        "folder" => ico!("folder"),
        "dir" => ico!("dir"),
        "sort" => ico!("sort"),
        "collapse" => ico!("collapse"),
        "close" => ico!("close"),
        "plus" => ico!("plus"),
        "chev" => ico!("chev"),
        "back" => ico!("back"),
        "fwd" => ico!("fwd"),
        "theme" => ico!("theme"),
        "keys" => ico!("keys"),
        "info" => ico!("info"),
        "system" => ico!("system"),
        "update" => ico!("update"),
        "note" => ico!("note"),
        "cmd" => ico!("cmd"),
        "plug" => ico!("plug"),
        "star" => ico!("star"),
        "more" => ico!("more"),
        "min" => ico!("min"),
        "max" => ico!("max"),
        "starred" => ico!("starred"),
        "tag" => ico!("tag"),
        "slides" => ico!("slides"),
        "read" => ico!("read"),
        "copy" => ico!("copy"),
        "check" => ico!("check"),
        "heart" => ico!("heart"),
        "edit" => ico!("edit"),
        "history" => ico!("history"),
        "devices" => ico!("devices"),
        "vault" => ico!("vault"),
        "cloud" => ico!("cloud"),
        "template" => ico!("template"),
        "lab" => ico!("lab"),
        _ => ico!("panel"),
    }
}
/// Obsidian-style icon button: 30x28, muted icon, hover/selected background.
fn ib(ui: &mut egui::Ui, name: &str, tip: &str, on: bool) -> egui::Response {
    ib_w(ui, name, tip, on, 30.)
}
/// `ib`, `w` wide.
fn ib_w(ui: &mut egui::Ui, name: &str, tip: &str, on: bool, w: f32) -> egui::Response {
    let p = pal();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 28.), egui::Sense::click());
    // M3 icon button: a pill state layer on hover, the secondary container when selected.
    if on || r.hovered() {
        let fill = if on { p.sel } else { m3::over(ui.visuals().panel_fill, p.text, 0.08) };
        ui.painter().rect_filled(rect, 14., if on && r.hovered() { m3::over(p.sel, p.on_sel, 0.08) } else { fill });
    }
    let c = if on { p.on_sel } else if r.hovered() { p.text } else { p.muted };
    egui::Image::new(svg(name))
        .tint(c)
        .fit_to_exact_size(Vec2::splat(18.))
        .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(18.)));
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, tip));
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// Emerald's logo as a texture, decoded once (egui's image loaders here only do SVG).
fn logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::new("emerald-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let img = image::load_from_memory(include_bytes!("../../assets/emerald-128.png")).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let t = ctx.load_texture("emerald-logo", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}
/// A list row in the M3 navigation style: the full width of the list, a pill-shaped state
/// layer on hover and the secondary container when it is the open note.
fn nav_row(ui: &mut egui::Ui, selected: bool, text: &str) -> egui::Response {
    nav_row_sense(ui, selected, text, egui::Sense::click())
}
/// [`nav_row`] that can also be dragged (file tree rows).
fn nav_row_sense(ui: &mut egui::Ui, selected: bool, text: &str, sense: egui::Sense) -> egui::Response {
    let p = pal();
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 24.), sense);
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            Some(if r.hovered() { m3::over(p.sel, p.on_sel, 0.08) } else { p.sel })
        } else if r.hovered() {
            Some(m3::over(ui.visuals().panel_fill, p.text, 0.08))
        } else {
            None
        };
        if let Some(f) = fill {
            ui.painter().rect_filled(rect, 12., f);
        }
        let color = if selected { p.on_sel } else { p.text };
        let galley = egui::WidgetText::from(egui::RichText::new(text).color(color)).into_galley(ui, Some(egui::TextWrapMode::Truncate), w - 16., egui::TextStyle::Button);
        ui.painter().galley(Pos2::new(rect.left() + 8., rect.center().y - galley.size().y / 2.), galley, color);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 12., egui::Stroke::new(1.5_f32, p.accent), egui::StrokeKind::Inside);
    }
    r
}
/// `#tags` in a note, lowercase, once each. Headings (`# Title`) and `#` inside words don't count.
fn tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        for i in 0..chars.len() {
            if chars[i] != '#' || (i > 0 && !chars[i - 1].is_whitespace() && chars[i - 1] != '(') {
                continue;
            }
            let tag: String = chars[i + 1..].iter().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/')).collect();
            if tag.chars().any(|c| c.is_alphabetic()) {
                let t = format!("#{}", tag.to_lowercase());
                if !out.contains(&t) {
                    out.push(t);
                }
            }
        }
    }
    out
}
fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let p = pal();
    // M3 filled button: a primary pill.
    ui.add(egui::Button::new(egui::RichText::new(text).color(p.on_accent).strong()).fill(p.accent).stroke(egui::Stroke::NONE).corner_radius(14).min_size(Vec2::new(0., 26.)))
}
/// A dialog that dims the window behind it. Esc, its × button and, when `outside` is set,
/// a click beside it close it: the second value says it should close. Wider dialogs shrink
/// to fit the window.
fn dialog<R>(ctx: &egui::Context, id: &str, title: &str, width: f32, outside: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> (R, bool) {
    let p = pal();
    let screen = ctx.screen_rect();
    let w = width.min(screen.width() - 48.).max(240.);
    let area = egui::Modal::default_area(egui::Id::new(id)).anchor(egui::Align2::CENTER_TOP, [0., (screen.height() * 0.09).clamp(24., 90.)]);
    // M3 dialog: a raised surface with large rounding.
    let frame = egui::Frame::window(&ctx.style()).fill(p.raised).inner_margin(egui::Margin::symmetric(22, 18)).corner_radius(20);
    let mut x = false;
    let m = egui::Modal::new(egui::Id::new(id)).area(area).frame(frame).backdrop_color(Color32::from_black_alpha(if IS_LIGHT.load(Ordering::Relaxed) { 70 } else { 120 })).show(ctx, |ui| {
        ui.set_width(w);
        ui.set_max_height(screen.height() - 140.);
        if !title.is_empty() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).size(16.).family(egui::FontFamily::Name("bold".into())).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    x = ib(ui, "close", "Close (Esc)", false).clicked();
                });
            });
            ui.add_space(6.);
        }
        add(ui)
    });
    let esc = m.is_top_modal && !m.any_popup_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    (m.inner, x || esc || (outside && m.backdrop_response.clicked()))
}
/// A vault as people know it: its name in bold, the folder in small text beside it.
fn vault_row(ui: &mut egui::Ui, path: &Path, current: bool) -> egui::Response {
    let p = pal();
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.), egui::Sense::click());
    if r.hovered() || current {
        ui.painter().rect_filled(rect, 6., if current { p.sel } else { p.hover });
    }
    let icon = Rect::from_center_size(Pos2::new(rect.left() + 16., rect.center().y), Vec2::splat(16.));
    egui::Image::new(svg("dir")).tint(if current { p.accent } else { p.muted }).paint_at(ui, icon);
    ui.painter().text(Pos2::new(rect.left() + 34., rect.top() + 11.), egui::Align2::LEFT_CENTER, &name, egui::FontId::new(14., egui::FontFamily::Name("bold".into())), p.text);
    // One line, cut with "…" at the end when it is too long; the whole path shows on hover.
    let font = egui::FontId::proportional(11.5);
    let shown = elide_end(ui, &home_relative(path), &font, rect.width() - 44.);
    ui.painter().text(Pos2::new(rect.left() + 34., rect.top() + 20.), egui::Align2::LEFT_TOP, shown, font, p.muted);
    r.on_hover_text(plain_path(path).display().to_string()).on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// What the vault list shows about one vault, read once when the list opens.
struct VaultInfo {
    path: PathBuf,
    notes: usize,
    sync: Option<String>,
}
fn vault_info(path: &Path) -> VaultInfo {
    let notes = walkdir::WalkDir::new(path)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "md"))
        .take(100_000)
        .count();
    let sync = Vault::new(path.to_owned(), String::new()).ok().and_then(|v| sync::current(&v)).map(|(server, name, _)| {
        let host = reqwest::Url::parse(&server).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or(server);
        match name {
            Some(n) => format!("syncs \"{n}\" on {host}"),
            None => format!("syncs with {host}"),
        }
    });
    VaultInfo { path: path.to_owned(), notes, sync }
}
/// A vault as a card: name, folder, note count and whether it syncs.
fn vault_card(ui: &mut egui::Ui, v: &VaultInfo, current: bool) -> egui::Response {
    let p = pal();
    let name = v.path.file_name().map_or_else(|| v.path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.), egui::Sense::click());
    let fill = if current { p.sel } else if r.hovered() { p.hover } else { p.side };
    ui.painter().rect(rect, 8., fill, egui::Stroke::new(1.0_f32, if current { p.accent } else { p.line }), egui::StrokeKind::Inside);
    let icon = Rect::from_center_size(Pos2::new(rect.left() + 20., rect.center().y), Vec2::splat(18.));
    egui::Image::new(svg("dir")).tint(if current { p.accent } else { p.muted }).paint_at(ui, icon);
    ui.painter().text(Pos2::new(rect.left() + 40., rect.top() + 17.), egui::Align2::LEFT_CENTER, &name, egui::FontId::new(14.5, egui::FontFamily::Name("bold".into())), p.text);
    let status = format!("{} · {}{}", plural(v.notes, "note"), v.sync.as_deref().unwrap_or("not synced"), if current { " · open now" } else { "" });
    ui.painter().text(Pos2::new(rect.left() + 40., rect.top() + 36.), egui::Align2::LEFT_CENTER, status, egui::FontId::proportional(12.), if v.sync.is_some() { p.accent } else { p.muted });
    let font = egui::FontId::proportional(11.5);
    let room = rect.width() - 260.;
    if room > 60. {
        let shown = elide_end(ui, &home_relative(&v.path), &font, room);
        ui.painter().text(Pos2::new(rect.right() - 14., rect.top() + 11.), egui::Align2::RIGHT_CENTER, shown, font, p.muted);
    }
    r.on_hover_text(plain_path(&v.path).display().to_string()).on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// Colours for folders in the graph, distinct in both themes.
fn folder_colour(i: usize) -> Color32 {
    const C: [(u8, u8, u8); 8] = [(0x4c, 0x8b, 0xf5), (0xf2, 0x8c, 0x28), (0xb3, 0x6b, 0xe0), (0xe6, 0x4d, 0x6b), (0x2a, 0xb7, 0xb7), (0xd4, 0xb1, 0x06), (0x8c, 0x9e, 0x5e), (0xc7, 0x6d, 0x3e)];
    let (r, g, b) = C[i % C.len()];
    Color32::from_rgb(r, g, b)
}
/// A folder written the way this system writes it: `C:\Users\…` on Windows, with the
/// home folder as `~` on macOS and Linux.
fn home_relative(path: &Path) -> String {
    let path = plain_path(path);
    if cfg!(windows) {
        return path.display().to_string();
    }
    match dirs::home_dir().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
/// `text` on one line at most `max` wide: cut at the end with "…" when it is longer.
fn elide_end(ui: &egui::Ui, text: &str, font: &egui::FontId, max: f32) -> String {
    let width = |t: String| ui.fonts(|f| f.layout_no_wrap(t, font.clone(), Color32::WHITE).size().x);
    if width(text.to_owned()) <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    // The longest start that still fits with the "…" after it.
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(chars[..mid].iter().collect::<String>() + "…") <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_owned() + "…"
}
fn muted(t: impl Into<String>) -> egui::RichText {
    egui::RichText::new(t.into()).color(pal().muted)
}
/// A key cap such as `Ctrl`, for shortcuts.
fn kbd(ui: &mut egui::Ui, key: &str) {
    let p = pal();
    egui::Frame::new()
        .fill(p.bg)
        .stroke(egui::Stroke::new(1.0_f32, p.line))
        .corner_radius(3)
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| ui.label(egui::RichText::new(key).size(11.).color(p.muted)));
}
/// A shortcut such as `Ctrl+Shift+L` as key caps; alternatives are separated by ", ".
fn shortcut(ui: &mut egui::Ui, keys: &str) {
    ui.spacing_mut().item_spacing.x = 3.;
    for (n, alt) in keys.split(", ").enumerate() {
        if n > 0 {
            ui.label(muted("or").size(11.));
        }
        if alt.contains(' ') || alt == "+" {
            kbd(ui, alt);
        } else {
            for k in alt.split('+').filter(|k| !k.is_empty()) {
                kbd(ui, k);
            }
        }
    }
}
/// An on/off switch.
fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let p = pal();
    // M3 switch: an outlined track with a small grey handle when off; a primary track
    // with a larger handle when on.
    let (rect, mut r) = ui.allocate_exact_size(Vec2::new(36., 20.), egui::Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    // Animations are shared by all windows: keep each window's apart.
    let t = ui.ctx().animate_bool_responsive(r.id.with(ui.ctx().viewport_id()), *on);
    let track = if *on { p.accent } else { p.raised };
    ui.painter().rect(rect, 10., track, egui::Stroke::new(if *on { 0.0_f32 } else { 1.5 }, p.outline), egui::StrokeKind::Inside);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    let knob = if *on { p.on_accent } else { p.outline };
    let size = egui::lerp(5.0..=7.0, t) + if r.hovered() { 0.5 } else { 0.0 };
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), size, knob);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// A settings row: title and description on the left, the control on the right.
fn setting(ui: &mut egui::Ui, title: &str, desc: &str, control: impl FnOnce(&mut egui::Ui)) {
    let p = pal();
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 230.).max(160.);
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.label(egui::RichText::new(title).color(p.text));
            if !desc.is_empty() {
                ui.label(egui::RichText::new(desc).small().color(p.muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
    ui.add_space(4.);
    ui.separator();
    ui.add_space(4.);
}
/// A row of joined buttons choosing one value.
fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let p = pal();
    let mut changed = false;
    egui::Frame::new().fill(Color32::TRANSPARENT).stroke(egui::Stroke::new(1.0_f32, p.outline)).corner_radius(14).inner_margin(2).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        // Read left to right even inside a right-to-left row.
        let rtl = ui.layout().prefer_right_to_left();
        let ordered: Vec<&(T, &str)> = if rtl { options.iter().rev().collect() } else { options.iter().collect() };
        for (v, label) in ordered {
            let on = *value == *v;
            let b = egui::Button::new(egui::RichText::new(*label).color(if on { p.on_sel } else { p.text })).fill(if on { p.sel } else { Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).corner_radius(12);
            if ui.add(b).clicked() && !on {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}
/// Like `segmented`, but spanning the whole width: the choices share it equally, and their
/// labels shorten with "…" when it gets narrow, so the row never wraps or overflows.
fn segmented_fill<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let p = pal();
    let mut changed = false;
    if options.is_empty() {
        return false;
    }
    egui::Frame::new().fill(Color32::TRANSPARENT).stroke(egui::Stroke::new(1.0_f32, p.outline)).corner_radius(14).inner_margin(2).show(ui, |ui| {
        let gap = 2.;
        ui.spacing_mut().item_spacing.x = gap;
        let n = options.len() as f32;
        let w = ((ui.available_width() - gap * (n - 1.)) / n).floor().max(16.);
        ui.horizontal(|ui| {
            for (v, label) in options {
                let on = *value == *v;
                let b = egui::Button::new(egui::RichText::new(*label).color(if on { p.on_sel } else { p.text }))
                    .truncate()
                    .fill(if on { p.sel } else { Color32::TRANSPARENT })
                    .stroke(egui::Stroke::NONE)
                    .corner_radius(12);
                let r = ui.add_sized([w, 22.], b).on_hover_text(*label);
                if r.clicked() && !on {
                    *value = *v;
                    changed = true;
                }
            }
        });
    });
    changed
}
/// Lay `add` out in a column at most `max` wide, centred in the space available.
fn centered<R>(ui: &mut egui::Ui, max: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let avail = ui.available_width();
    if avail <= max {
        return add(ui);
    }
    let left = ui.cursor().min.x + ((avail - max) / 2.).floor();
    let rect = Rect::from_min_max(Pos2::new(left, ui.cursor().min.y), Pos2::new(left + max, ui.max_rect().bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), add).inner
}
/// Show Markdown so it always fits the width it gets: pipe tables are laid out here, with
/// columns shared out across the available width and cell text wrapped, instead of growing
/// past the edge (which also widened every paragraph after the table). Fenced code gets its
/// own block with a Copy button.
///
/// With `tasks`, the task list boxes can be ticked: the result is then the number of the box
/// that was clicked, counting the boxes of `md` in order (`markdown::task_marks`).
fn show_markdown(ui: &mut egui::Ui, cache: &mut CommonMarkCache, md: &str, tasks: bool) -> Option<usize> {
    use emerald::markdown::{segments, task_marks, Segment};
    let width = ui.available_width();
    let mut clicked = None;
    ui.vertical(|ui| {
        ui.set_max_width(width);
        // Boxes in the text segments before this one.
        let mut before = 0;
        for (i, seg) in segments(md).iter().enumerate() {
            ui.push_id(("md-seg", i), |ui| match seg {
                Segment::Text(t) if tasks => {
                    let mut m = t.clone();
                    CommonMarkViewer::new().show_mut(ui, cache, &mut m);
                    let marks = task_marks(t);
                    if m != *t {
                        // The box whose mark changed.
                        if let Some(k) = marks.iter().position(|&at| m.as_bytes().get(at) != t.as_bytes().get(at)) {
                            clicked = Some(before + k);
                        }
                    }
                    before += marks.len();
                }
                Segment::Text(t) => {
                    CommonMarkViewer::new().show(ui, cache, t);
                }
                Segment::Table(t) => {
                    ui.add_space(4.);
                    markdown_table(ui, cache, t);
                }
                Segment::Code { lang, code } => code_block(ui, lang, code),
            });
        }
    });
    clicked
}
/// A fenced code block: a header with the language and a Copy button at its right end, then
/// the code in monospace, scrolling sideways when a line is too long instead of wrapping.
fn code_block(ui: &mut egui::Ui, lang: &str, code: &str) {
    let p = pal();
    let id = ui.id().with("code");
    let now = ui.input(|i| i.time);
    let copied = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|t| now - t < 1.6);
    if copied {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    ui.add_space(4.);
    egui::Frame::new().fill(p.code_bg).stroke(egui::Stroke::new(1.0_f32, p.line)).corner_radius(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        // Header: language on the left, Copy on the right.
        let head = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 30.));
        ui.allocate_rect(head, egui::Sense::hover());
        if !lang.is_empty() {
            ui.painter().text(Pos2::new(head.left() + 12., head.center().y), egui::Align2::LEFT_CENTER, lang, egui::FontId::proportional(11.5), p.muted);
        }
        let label = if copied { "Copied" } else { "Copy" };
        let font = egui::FontId::proportional(12.);
        let text_w = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font.clone(), p.text).size().x);
        let btn = Rect::from_min_max(Pos2::new(head.right() - 4. - (8. + 14. + 5. + text_w + 9.), head.top() + 3.), Pos2::new(head.right() - 4., head.bottom() - 3.));
        let r = ui.interact(btn, id.with("copy"), egui::Sense::click());
        if r.hovered() {
            ui.painter().rect_filled(btn, 6., p.hover);
        }
        let c = if copied { p.accent } else if r.hovered() { p.text } else { p.muted };
        egui::Image::new(svg(if copied { "check" } else { "copy" })).tint(c).paint_at(ui, Rect::from_center_size(Pos2::new(btn.left() + 8. + 7., btn.center().y), Vec2::splat(14.)));
        ui.painter().text(Pos2::new(btn.left() + 8. + 14. + 5., btn.center().y), egui::Align2::LEFT_CENTER, label, font, c);
        if r.on_hover_text("Copy the code").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            ui.ctx().copy_text(code.to_owned());
            ui.data_mut(|d| d.insert_temp(id, now));
        }
        ui.painter().hline(head.x_range(), head.bottom(), egui::Stroke::new(1.0_f32, p.line));
        // The code, selectable. Long lines wrap inside the block, so nothing is cut off at the
        // right edge and no scroll bar sits under the code.
        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 9, bottom: 10 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut job = egui::text::LayoutJob::single_section(
                code.to_owned(),
                egui::TextFormat { font_id: mono.clone(), color: p.text, line_height: Some(mono.size * 1.5), ..Default::default() },
            );
            job.wrap.max_width = ui.available_width();
            job.wrap.break_anywhere = true;
            ui.add(egui::Label::new(job).selectable(true).wrap_mode(egui::TextWrapMode::Wrap));
        });
    });
    ui.add_space(6.);
}
/// Column widths for a table `avail` wide, from what each column needs at the least (its
/// longest word) and at the most (its longest cell on one line), the way browsers lay out
/// tables: everything on one line if it fits, otherwise the space beyond the least is shared
/// by what each column still wants, and if even the least doesn't fit it is scaled down.
fn table_widths(least: &[f32], most: &[f32], avail: f32) -> Vec<f32> {
    let (lo, hi): (f32, f32) = (least.iter().sum(), most.iter().sum());
    if hi <= avail {
        return most.to_vec();
    }
    if lo >= avail {
        return least.iter().map(|w| w * avail / lo).collect();
    }
    let t = (avail - lo) / (hi - lo);
    least.iter().zip(most).map(|(l, m)| l + (m - l) * t).collect()
}
fn markdown_table(ui: &mut egui::Ui, cache: &mut CommonMarkCache, t: &emerald::markdown::Table) {
    let p = pal();
    let (padx, pady) = (8., 4.);
    let cols = t.align.len();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let avail = ui.available_width().floor() - 1.;
    // Width of text on one line, code spans in monospace.
    let bold = egui::FontId::new(font.size, egui::FontFamily::Name("bold".into()));
    let span = |s: &str, head: bool| {
        s.split('`').enumerate().map(|(i, part)| {
            let f = if i % 2 == 1 { mono.clone() } else if head { bold.clone() } else { font.clone() };
            ui.fonts(|fs| fs.layout_no_wrap(wiki_to_plain(part), f, Color32::WHITE).size().x)
        }).sum::<f32>()
    };
    let cells = |c: usize| std::iter::once((&t.header[c], true)).chain(t.rows.iter().map(move |r| (&r[c], false)));
    let pad = 2. * padx + 4.;
    let most: Vec<f32> = (0..cols).map(|c| cells(c).map(|(s, h)| span(s, h) + pad).fold(pad + 8., f32::max)).collect();
    // The longest word, but no column insists on more than 40 % of the width.
    let least: Vec<f32> = (0..cols).map(|c| cells(c).flat_map(|(s, h)| s.split_whitespace().map(move |w| (w, h))).map(|(w, h)| span(w, h) + pad).fold(pad + 8., f32::max).min(avail * 0.4).min(most[c])).collect();
    let widths = table_widths(&least, &most, avail);
    let left = ui.cursor().min.x;
    let top = ui.cursor().min.y;
    let mut lines = vec![top];
    for (r, row) in std::iter::once(&t.header).chain(&t.rows).enumerate() {
        let bg = ui.painter().add(egui::Shape::Noop);
        let resp = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            for (c, cell) in row.iter().enumerate() {
                let w = widths[c];
                ui.allocate_ui_with_layout(egui::vec2(w, 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(w);
                    egui::Frame::new().inner_margin(egui::Margin::symmetric(padx as i8, pady as i8)).show(ui, |ui| {
                        ui.set_width(w - 2. * padx);
                        if r == 0 {
                            ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::new(font.size, egui::FontFamily::Name("bold".into())));
                        }
                        ui.push_id(("cell", r, c), |ui| CommonMarkViewer::new().show(ui, cache, cell));
                    });
                });
            }
        });
        let rect = Rect::from_min_max(Pos2::new(left, resp.response.rect.top()), Pos2::new(left + widths.iter().sum::<f32>(), resp.response.rect.bottom()));
        if r == 0 {
            ui.painter().set(bg, egui::Shape::rect_filled(rect, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, p.code_bg));
        } else if r % 2 == 0 {
            ui.painter().set(bg, egui::Shape::rect_filled(rect, 0., p.hover.gamma_multiply(0.5)));
        }
        lines.push(rect.bottom());
        ui.add_space(-ui.spacing().item_spacing.y);
    }
    let bottom = *lines.last().unwrap_or(&top);
    let right = left + widths.iter().sum::<f32>();
    let stroke = egui::Stroke::new(1.0_f32, p.line);
    let painter = ui.painter();
    painter.rect_stroke(Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom)), 4., stroke, egui::StrokeKind::Inside);
    for y in &lines[1..lines.len() - 1] {
        painter.hline(left..=right, *y, stroke);
    }
    let mut x = left;
    for w in &widths[..cols.saturating_sub(1)] {
        x += w;
        painter.vline(x, top..=bottom, stroke);
    }
    ui.add_space(ui.spacing().item_spacing.y);
}
/// Table cell text roughly as shown: Markdown markers and link targets dropped.
fn wiki_to_plain(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' | '*' | '_' | '[' | ']' | '\\' => {}
            '(' if out.ends_with('\u{1}') => {
                out.pop();
                for d in chars.by_ref() {
                    if d == ')' {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
        if c == ']' && chars.peek() == Some(&'(') {
            out.push('\u{1}');
        }
    }
    out.replace('\u{1}', "")
}
/// Rendered Markdown reads a little larger than the interface around it.
fn reading_style(ui: &mut egui::Ui) {
    let st = ui.style_mut();
    st.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(EDITOR_SIZE));
    st.text_styles.insert(egui::TextStyle::Heading, egui::FontId::new(22., egui::FontFamily::Name("bold".into())));
    st.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.));
    st.spacing.item_spacing.y = 6.;
}
/// The widest the note column grows with "Readable line length" on.
const READABLE: f32 = 760.;
/// Side margin of the panes and header in the side-by-side view.
const SPLIT_PAD: i8 = 24;
/// Body text size in the editor.
const EDITOR_SIZE: f32 = 14.5;
/// Height of the row of note tabs, and of the header rows of the panels beside it.
const TAB_H: f32 = 34.;
/// Lay out Markdown source with its syntax highlighted. The text itself is unchanged, so
/// cursor positions stay the same as in plain text.
fn markdown_galley(ui: &egui::Ui, text: &str, wrap: f32) -> std::sync::Arc<egui::Galley> {
    use emerald::markdown::{styles, Kind};
    let p = pal();
    let mut job = egui::text::LayoutJob::default();
    // A mistake in the highlighting must never close Emerald: the open note is laid out again
    // on the next start, so it would close every time. Show the text unstyled instead.
    let runs = std::panic::catch_unwind(|| styles(text)).unwrap_or_else(|_| vec![(0..text.len(), Default::default())]);
    for (r, st) in runs {
        let mono = st.mono;
        let size = match st.heading {
            1 => 22.,
            2 => 19.,
            3 => 16.5,
            4 => 15.5,
            _ if st.kind == Kind::BlockId => 12.,
            _ if mono => EDITOR_SIZE - 1.5,
            _ => EDITOR_SIZE,
        };
        let family = if mono {
            egui::FontFamily::Monospace
        } else if st.bold {
            egui::FontFamily::Name("bold".into())
        } else {
            egui::FontFamily::Proportional
        };
        let color = match st.kind {
            Kind::Marker | Kind::LinkMarker | Kind::BlockId | Kind::Rule => p.muted,
            Kind::Link => p.link,
            Kind::Tag | Kind::ListMarker => p.accent,
            Kind::Quiet => p.muted,
            Kind::Code => p.code,
            Kind::Text | Kind::CodeBlock => p.text,
        };
        let row = if st.heading > 0 { size * 1.45 } else { EDITOR_SIZE * 1.5 };
        job.append(
            &text[r],
            0.,
            egui::TextFormat {
                font_id: egui::FontId::new(size, family),
                color,
                background: if mono { p.code_bg } else { Color32::TRANSPARENT },
                italics: st.italic,
                strikethrough: if st.strike { egui::Stroke::new(1.0_f32, p.muted) } else { egui::Stroke::NONE },
                line_height: Some(row),
                valign: egui::Align::Center,
                ..Default::default()
            },
        );
    }
    job.wrap.max_width = wrap;
    ui.fonts(|f| f.layout_job(job))
}

// ---------------------------------------------------------------- pure helpers

fn banner_flag(root: &Path) -> PathBuf {
    root.join(".emerald-nobanner")
}
/// Open `[[` link at the cursor: (char index where the name starts, cursor, typed name).
fn pick_at(text: &str, cursor: usize) -> Option<(usize, usize, String)> {
    let before: String = text.chars().take(cursor).collect();
    let at = before.rfind("[[")?;
    let q = &before[at + 2..];
    if q.contains(['\n', ']']) {
        return None;
    }
    Some((before[..at].chars().count() + 2, cursor, q.to_owned()))
}
/// The targets of every `[[target|label]]`, as typed: `Note`, `Note#Heading`, `#^block`.
fn raw_links(text: &str) -> impl Iterator<Item = &str> + '_ {
    text.split("[[")
        .skip(1)
        .filter_map(|s| s.split_once("]]"))
        .map(|(s, _)| s.split('|').next().unwrap_or(s).trim())
        .filter(|s| !s.contains('\n') && !s.is_empty())
}
/// Split a link target into its note and the part after `#`, if any. A link like
/// `[[#Heading]]` points into the note it is written in, so its note is `None`.
fn split_target(raw: &str) -> (Option<String>, Option<String>) {
    let (note, anchor) = match raw.split_once('#') {
        Some((n, a)) => (n.trim(), Some(a.trim()).filter(|a| !a.is_empty()).map(str::to_owned)),
        None => (raw.trim(), None),
    };
    ((!note.is_empty()).then(|| note_name(note)), anchor)
}
/// The notes a text links to, one entry per link, ignoring links into the same note and
/// links to attachments such as `![[chart.png]]`.
fn links(text: &str) -> impl Iterator<Item = String> + '_ {
    raw_links(text).filter(|r| attachment(r).is_none()).filter_map(|r| split_target(r).0)
}
/// The file a link like `[[chart.png]]` or `[[Files/report.pdf]]` names, when it names a
/// file other than a note: an extension of up to five letters that isn't `.md` or a number.
fn attachment(raw: &str) -> Option<&str> {
    let t = raw.split(['#', '|']).next()?.trim();
    let (_, ext) = t.rsplit_once('.')?;
    ((1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) && !ext.chars().all(|c| c.is_ascii_digit()) && !ext.eq_ignore_ascii_case("md")).then_some(t)
}
/// Open a file with the program the system uses for it.
fn open_file(path: &Path) {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener).arg(path).spawn();
}
/// A stretch of two versions of a note: lines both share, or lines that differ.
#[derive(Debug, PartialEq)]
enum Hunk {
    Same(Vec<String>),
    Changed { theirs: Vec<String>, mine: Vec<String> },
}
/// Line-by-line differences between two versions (longest common subsequence). Very long
/// notes are compared as one changed block rather than slowly.
fn line_diff(theirs: &str, mine: &str) -> Vec<Hunk> {
    let a: Vec<&str> = theirs.lines().collect();
    let b: Vec<&str> = mine.lines().collect();
    let mut out: Vec<Hunk> = Vec::new();
    let push = |out: &mut Vec<Hunk>, same: Option<&str>, t: Option<&str>, m: Option<&str>| match (same, out.last_mut()) {
        (Some(l), Some(Hunk::Same(v))) => v.push(l.to_owned()),
        (Some(l), _) => out.push(Hunk::Same(vec![l.to_owned()])),
        (None, Some(Hunk::Changed { theirs, mine })) => {
            theirs.extend(t.map(str::to_owned));
            mine.extend(m.map(str::to_owned));
        }
        (None, _) => out.push(Hunk::Changed { theirs: t.map(str::to_owned).into_iter().collect(), mine: m.map(str::to_owned).into_iter().collect() }),
    };
    if a.len() * b.len() > 4_000_000 {
        out.push(Hunk::Changed { theirs: a.iter().map(|s| s.to_string()).collect(), mine: b.iter().map(|s| s.to_string()).collect() });
        return out;
    }
    // lcs[i][j]: common lines of a[i..] and b[j..].
    let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] = if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            push(&mut out, Some(a[i]), None, None);
            i += 1;
            j += 1;
        } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
            push(&mut out, None, None, Some(b[j]));
            j += 1;
        } else {
            push(&mut out, None, Some(a[i]), None);
            i += 1;
        }
    }
    out
}
/// Put a note back together from its hunks, taking each changed one from the side picked:
/// 0 the server's, 1 mine, 2 both (server's first).
fn merge_hunks(hunks: &[Hunk], picks: &[u8]) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut k = 0;
    for h in hunks {
        match h {
            Hunk::Same(v) => lines.extend(v.iter().map(String::as_str)),
            Hunk::Changed { theirs, mine } => {
                let p = picks.get(k).copied().unwrap_or(1);
                k += 1;
                if p != 1 {
                    lines.extend(theirs.iter().map(String::as_str));
                }
                if p != 0 {
                    lines.extend(mine.iter().map(String::as_str));
                }
            }
        }
    }
    let mut s = lines.join("\n");
    s.push('\n');
    s
}
/// Marks the link picker's "Create note" row.
const NEW_LINK: &str = "\u{1}new:";
/// What Enter does on a list line: the text and cursor after continuing the list, or after
/// ending it when the item is empty. `None` when the cursor isn't in a list item.
fn continue_list(text: &str, at: usize) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let at = at.min(chars.len());
    let start = chars[..at].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    let end = chars[start..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| start + i);
    let line: String = chars[start..end].iter().collect();
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let rest = &line[indent.len()..];
    let (marker, next) = if let Some(r) = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] "].iter().find(|m| rest.starts_with(**m)) {
        (r.to_string(), format!("{}[ ] ", &r[..2]))
    } else if let Some(m) = ["- ", "* ", "+ ", "> "].iter().find(|m| rest.starts_with(**m)) {
        (m.to_string(), m.to_string())
    } else {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let after = &rest[digits.len()..];
        let dot = [". ", ") "].iter().find(|d| after.starts_with(**d))?;
        let n: u64 = digits.parse().ok()?;
        (format!("{digits}{dot}"), format!("{}{dot}", n + 1))
    };
    let body_at = start + indent.chars().count() + marker.chars().count();
    if at < body_at {
        return None;
    }
    let mut out: String;
    if rest[marker.len()..].trim().is_empty() {
        // Enter on an empty item ends the list.
        out = chars[..start].iter().collect();
        let pos = out.chars().count();
        out.extend(chars[end..].iter());
        return Some((out, pos));
    }
    out = chars[..at].iter().collect();
    out.push('\n');
    out.push_str(&indent);
    out.push_str(&next);
    let pos = out.chars().count();
    out.extend(chars[at..].iter());
    Some((out, pos))
}
/// Tab and Shift+Tab in the editor, on the selection `a..b` (character positions). Shift+Tab
/// takes one indent (a tab or up to four spaces) off every line the selection touches. Tab
/// puts a tab in front of each of those lines when the selection spans lines or the line is
/// a list item (which nests it); otherwise it types a tab in place of the selection.
/// Returns the new text and selection.
fn tab_key(text: &str, a: usize, b: usize, outdent: bool) -> (String, usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let (a, b) = (a.min(b).min(chars.len()), a.max(b).min(chars.len()));
    let first = chars[..a].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    // A selection that ends right after a line break doesn't take in the line after it.
    let last = if b > a && chars[b - 1] == '\n' { b - 1 } else { b };
    let multi = chars[a..b].contains(&'\n');
    let line: String = chars[first..].iter().take_while(|c| **c != '\n').collect();
    let rest = line.trim_start_matches([' ', '\t']);
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let list = ["- ", "* ", "+ "].iter().any(|m| rest.starts_with(m)) || (digits > 0 && [". ", ") "].iter().any(|d| rest[digits..].starts_with(d)));
    if !outdent && !multi && !list {
        let mut out: String = chars[..a].iter().collect();
        out.push('\t');
        out.extend(&chars[b..]);
        return (out, a + 1, a + 1);
    }
    let mut starts = vec![first];
    starts.extend((first..last).filter(|&i| chars[i] == '\n').map(|i| i + 1));
    let (mut na, mut nb) = (a, b);
    let mut out = String::with_capacity(text.len() + starts.len());
    let mut i = 0;
    for s in starts {
        out.extend(&chars[i..s]);
        i = s;
        if outdent {
            let n = if chars.get(s) == Some(&'\t') { 1 } else { chars[s..].iter().take(4).take_while(|c| **c == ' ').count() };
            i = s + n;
            na -= n.min(a.saturating_sub(s));
            nb -= n.min(b.saturating_sub(s));
        } else {
            out.push('\t');
            if a > s || (a == s && a == b) {
                na += 1;
            }
            if b >= s {
                nb += 1;
            }
        }
    }
    out.extend(&chars[i..]);
    (out, na, nb)
}
/// Finds the note a link means, the way Obsidian does: `[[Plan]]` written in
/// `Projects/Roadmap.md` reaches `Projects/Plan.md`, or any `Plan.md` in the vault when
/// the name is unique. Build one per pass over many links; it indexes note names once.
struct Links<'a> {
    names: std::collections::BTreeSet<&'a str>,
    /// Lowercase file name (`plan.md`) -> every note with that name.
    by_leaf: std::collections::HashMap<String, Vec<&'a str>>,
}
impl<'a> Links<'a> {
    fn new(names: impl IntoIterator<Item = &'a String>) -> Self {
        let mut l = Links { names: Default::default(), by_leaf: Default::default() };
        for n in names {
            l.names.insert(n.as_str());
            l.by_leaf.entry(leaf_file(n).to_lowercase()).or_default().push(n.as_str());
        }
        l
    }
    fn exists(&self, n: &str) -> bool {
        self.names.contains(n)
    }
    /// The note `target` (a `Name.md` from `split_target`) means when written in `from`.
    /// A target nothing matches is returned unchanged, so following it creates that note.
    fn resolve(&self, from: &str, target: &str) -> String {
        // The linking note's own folder first, as in Obsidian, then the path as written.
        let near = format!("{}{target}", folder_of(from));
        if self.exists(&near) {
            return near;
        }
        if self.exists(target) {
            return target.to_owned();
        }
        let low = target.to_lowercase();
        let Some(found) = self.by_leaf.get(leaf_file(&low)) else {
            return target.to_owned();
        };
        // `[[Website/Plan]]` must match the end of the path, not just the file name.
        let tail = format!("/{low}");
        let here = folder_of(from);
        found
            .iter()
            .filter(|n| {
                let l = n.to_lowercase();
                l == low || l.ends_with(&tail)
            })
            // Closest to the linking note first, then the shortest path, as Obsidian does.
            .min_by_key(|n| (std::cmp::Reverse(shared_folders(here, folder_of(n))), n.len(), n.to_string()))
            .map_or_else(|| target.to_owned(), |n| n.to_string())
    }
    /// The notes `text` (written in `from`) links to, resolved, once each.
    fn targets(&self, from: &str, text: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in links(text) {
            let n = self.resolve(from, &t);
            if !out.contains(&n) {
                out.push(n);
            }
        }
        out
    }
}
/// The line of `text` (written in `from`) holding a link to `to`, with link brackets
/// turned into plain words, shortened to fit a panel.
fn link_context(text: &str, from: &str, to: &str, idx: &Links) -> Option<String> {
    let line = text.lines().find(|l| links(l).any(|t| idx.resolve(from, &t) == to))?;
    let mut plain = String::new();
    let mut rest = line.trim().trim_start_matches(['-', '*', '>', '#', ' ']);
    while let Some(i) = rest.find("[[") {
        plain.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find("]]") {
            Some(j) => {
                let inner = &after[..j];
                let shown = inner.split_once('|').map_or_else(|| inner.rsplit('/').next().unwrap_or(inner).split('#').next().unwrap_or(inner), |x| x.1);
                plain.push_str(shown);
                rest = &after[j + 2..];
            }
            None => {
                plain.push_str(after);
                rest = "";
            }
        }
    }
    plain.push_str(rest);
    let plain = plain.trim().to_owned();
    Some(if plain.chars().count() > 140 { plain.chars().take(139).collect::<String>() + "…" } else { plain })
}
/// `Projects/Plan.md` -> `Plan.md`.
fn leaf_file(n: &str) -> &str {
    n.rsplit('/').next().unwrap_or(n)
}
/// How many leading folders two folder paths (`a/b/`) have in common.
fn shared_folders(a: &str, b: &str) -> usize {
    a.split_terminator('/').zip(b.split_terminator('/')).take_while(|(x, y)| x == y).count()
}
/// Links in first-seen order without repeats.
#[cfg(test)]
fn unique_links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in links(text) {
        if !out.contains(&l) {
            out.push(l)
        }
    }
    out
}
/// Link targets as typed (with their `#` part), in first-seen order without repeats.
fn unique_raw_links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in raw_links(text) {
        if !out.iter().any(|o| o == l) {
            out.push(l.to_owned())
        }
    }
    out
}
/// The target of the `[[link]]` around char index `at`, as typed.
fn link_at(text: &str, at: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let line_start = chars[..at.min(chars.len())].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
    let line_end = chars[line_start..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| line_start + i);
    let line: String = chars[line_start..line_end].iter().collect();
    let col = at - line_start;
    let mut from = 0;
    while let Some(i) = line[from..].find("[[") {
        let open = from + i;
        let close = open + 2 + line[open + 2..].find("]]")?;
        let (a, b) = (line[..open].chars().count(), line[..close + 2].chars().count());
        if (a..=b).contains(&col) {
            let inner = &line[open + 2..close];
            return Some(inner.split('|').next().unwrap_or(inner).trim().to_owned()).filter(|t| !t.is_empty());
        }
        from = close + 2;
    }
    None
}
/// The block ID a line ends with, as in `Some text ^ab12cd`.
fn block_id(line: &str) -> Option<&str> {
    let (rest, id) = line.trim_end().rsplit_once(" ^")?;
    (!rest.trim().is_empty() && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some(id)
}
/// A heading line's level and text.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let text = line[level..].strip_prefix(' ')?;
    (1..=6).contains(&level).then(|| (level, text.trim().trim_end_matches('#').trim()))
}
/// Where `[[Note#anchor]]` points inside `text`, as a char range. The anchor is a block ID
/// (`^ab12cd`), a heading, or otherwise a piece of text, matched without regard to case.
fn find_anchor(text: &str, anchor: &str) -> Option<(usize, usize)> {
    let chars = |b: usize| text[..b].chars().count();
    let mut at = 0;
    if let Some(id) = anchor.strip_prefix('^') {
        for line in text.split_inclusive('\n') {
            if block_id(line) == Some(id) {
                let body = line.trim_end().rsplit_once(" ^").map_or("", |x| x.0);
                return Some((chars(at), chars(at + body.len())));
            }
            at += line.len();
        }
        return None;
    }
    for line in text.split_inclusive('\n') {
        if heading(line).is_some_and(|(_, h)| h.eq_ignore_ascii_case(anchor) || h.to_lowercase() == anchor.to_lowercase()) {
            return Some((chars(at), chars(at + line.trim_end().len())));
        }
        at += line.len();
    }
    let (low, q) = (text.to_lowercase(), anchor.to_lowercase());
    match low.find(&q) {
        // Lowercasing kept the byte offsets, so they apply to the original text.
        Some(i) if low.len() == text.len() => Some((chars(i), chars(i + q.len()))),
        _ => text.find(anchor).map(|i| (chars(i), chars(i + anchor.len()))),
    }
}
/// The lines `[[Note#anchor]]` refers to: a heading's whole section, or the paragraph
/// that holds the linked line or words.
fn anchor_excerpt(text: &str, anchor: &str) -> Option<String> {
    let (start, _) = find_anchor(text, anchor)?;
    let lines: Vec<&str> = text.lines().collect();
    let mut row = text.chars().take(start).filter(|c| *c == '\n').count();
    row = row.min(lines.len().saturating_sub(1));
    let (from, to) = if let Some((level, _)) = heading(lines[row]).filter(|_| !anchor.starts_with('^')) {
        let end = lines[row + 1..].iter().position(|l| heading(l).is_some_and(|(lv, _)| lv <= level)).map_or(lines.len(), |i| row + 1 + i);
        (row, end)
    } else {
        // A paragraph ends at a blank line or a heading; a heading right above it stays.
        let from = match lines[..row].iter().rposition(|l| l.trim().is_empty() || heading(l).is_some()) {
            Some(i) if heading(lines[i]).is_some() => i,
            Some(i) => i + 1,
            None => 0,
        };
        let to = lines[row + 1..].iter().position(|l| l.trim().is_empty() || heading(l).is_some()).map_or(lines.len(), |i| row + 1 + i);
        (from, to)
    };
    Some(lines[from..to].join("\n"))
}
/// How a link target reads in lists: `Plan › Goals`.
fn target_label(note: &str, anchor: Option<&str>) -> String {
    match anchor {
        Some(a) => format!("{} › {}", leaf(note), a.strip_prefix('^').map_or(a, |_| "linked line")),
        None => leaf(note).to_owned(),
    }
}
/// A short random block ID such as `k3x9qa`.
fn new_block_id() -> String {
    use rand::Rng;
    let mut r = rand::thread_rng();
    (0..6).map(|_| char::from(b"abcdefghijklmnopqrstuvwxyz0123456789"[r.gen_range(0..36)])).collect()
}
/// The note without a leading YAML front matter block (`---` ... `---`), which the preview
/// would otherwise show as a run-on paragraph.
fn strip_front_matter(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return text;
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if matches!(line.trim_end(), "---" | "...") {
            return &rest[at..];
        }
    }
    text
}
/// Drop the ` ^id` block markers from line ends, so the preview doesn't show them.
fn strip_block_ids(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|l| match block_id(l) {
            Some(id) => {
                let body = &l.trim_end()[..l.trim_end().len() - id.len() - 2];
                format!("{body}{}", if l.ends_with('\n') { "\n" } else { "" })
            }
            None => l.to_owned(),
        })
        .collect()
}
fn note_name(name: &str) -> String {
    let name = name.trim();
    if name.ends_with(".md") {
        name.to_owned()
    } else {
        format!("{name}.md")
    }
}
fn stem(n: &str) -> &str {
    n.trim_end_matches(".md")
}
/// Last path segment without `.md`.
fn leaf(n: &str) -> &str {
    stem(n).rsplit('/').next().unwrap_or(n)
}
/// Folder part including the trailing slash, or "".
fn folder_of(n: &str) -> &str {
    match n.rfind('/') {
        Some(i) => &n[..=i],
        None => "",
    }
}
/// Turn `[[Note]]` and `[[Note|label]]` into Markdown links the preview can follow.
fn wiki_to_md(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("[[") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find("]]") {
            Some(j) if !after[..j].contains('\n') && !after[..j].trim().is_empty() => {
                let inner = &after[..j];
                let target = inner.split('|').next().unwrap_or(inner).trim();
                let label = match inner.split_once('|') {
                    Some((_, l)) => l.trim().to_owned(),
                    None => match split_target(target) {
                        (Some(n), a) => target_label(&n, a.as_deref()),
                        (None, a) => a.unwrap_or_default(),
                    },
                };
                out.push_str(&format!("[{label}](<emerald:{target}>)"));
                rest = &after[j + 2..];
            }
            _ => {
                out.push_str("[[");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
/// `Notes/Idea-conflict-0123456789abcdef.md` -> `Notes/Idea.md`.
fn conflict_original(n: &str) -> Option<String> {
    let (base, ext) = n.rsplit_once('.')?;
    let (orig, hash) = base.rsplit_once("-conflict-")?;
    (hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("{orig}.{ext}"))
}
/// `.trash/20261128-110501-Work__Plan.md` -> (`Work/Plan.md`, `2026-11-28 11:05`).
fn trash_entry(file: &str) -> Option<(String, String)> {
    let (date, rest) = file.split_once('-')?;
    let (time, flat) = rest.split_once('-')?;
    if date.len() != 8 || time.len() != 6 {
        return None;
    }
    let when = format!("{}-{}-{} {}:{}", &date[..4], &date[4..6], &date[6..], &time[..2], &time[2..4]);
    Some((flat.replace("__", "/"), when))
}
/// Subsequence match score (higher is better), or None.
fn fuzzy(hay: &str, q: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let hay = hay.to_lowercase();
    let q = q.to_lowercase();
    if let Some(i) = hay.find(&q) {
        return Some(1000 - i as i32 - hay.len() as i32);
    }
    let mut it = hay.chars();
    let mut gaps = 0;
    for c in q.chars() {
        let mut found = false;
        for h in it.by_ref() {
            if h == c {
                found = true;
                break;
            }
            gaps += 1;
        }
        if !found {
            return None;
        }
    }
    Some(500 - gaps)
}
/// Char positions in `hay` that `q` matched, for highlighting (same rules as `fuzzy`).
fn fuzzy_hits(hay: &str, q: &str) -> Vec<usize> {
    let hay: Vec<char> = hay.chars().flat_map(char::to_lowercase).collect();
    let q: Vec<char> = q.chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() || hay.len() < q.len() {
        return Vec::new();
    }
    if let Some(i) = (0..=hay.len() - q.len()).find(|i| hay[*i..*i + q.len()] == q[..]) {
        return (i..i + q.len()).collect();
    }
    let mut out = Vec::new();
    let mut qi = 0;
    for (i, h) in hay.iter().enumerate() {
        if qi < q.len() && *h == q[qi] {
            out.push(i);
            qi += 1;
        }
    }
    out
}
fn ago(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    match s {
        0..=9 => "just now".into(),
        10..=59 => format!("{s} s ago"),
        60..=3599 => format!("{} min ago", s / 60),
        _ => format!("{} h ago", s / 3600),
    }
}
fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}
/// Without Windows' `\\?\` prefix, which canonical paths carry and the Recycle Bin rejects.
fn plain_path(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path.to_owned(),
    }
}
/// A folder's own name, for messages.
fn leaf_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}
fn reveal(path: &Path) {
    let dir = if path.is_dir() { path.to_path_buf() } else { path.parent().map(Path::to_path_buf).unwrap_or_default() };
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener).arg(dir).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drops_in_the_file_tree() {
        assert!(can_drop("Inbox.md", "Projects/"));
        assert!(!can_drop("Projects/Plan.md", "Projects/"), "already there");
        assert!(can_drop("Projects/Plan.md", ""));
        assert!(!can_drop("Inbox.md", ""), "already at the top");
        assert!(can_drop("Projects/", "Archive/"));
        assert!(!can_drop("Projects/", "Projects/"), "not into itself");
        assert!(!can_drop("Projects/", "Projects/2026/"), "not into its own folder");
        assert!(!can_drop("Archive/Projects/", "Archive/"));
    }
    #[test]
    fn front_matter_is_left_out_of_the_preview() {
        assert_eq!(strip_front_matter("---\ntitle: A\ntype: b\n---\n# A\n"), "# A\n");
        assert_eq!(strip_front_matter("---\r\ntitle: A\r\n---\r\nText"), "Text");
        assert_eq!(strip_front_matter("# A\n---\n"), "# A\n---\n");
        assert_eq!(strip_front_matter("---\nnever closed\n"), "---\nnever closed\n");
    }
    #[test]
    fn windows_prefix_is_dropped_for_the_trash() {
        assert_eq!(plain_path(Path::new(r"\\?\C:\Users\me\Emerald")), PathBuf::from(r"C:\Users\me\Emerald"));
        assert_eq!(plain_path(Path::new(r"\\?\UNC\host\share")), PathBuf::from(r"\\?\UNC\host\share"));
        assert_eq!(plain_path(Path::new("/home/me/Emerald")), PathBuf::from("/home/me/Emerald"));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn removed_vaults_stay_removed_and_can_be_deleted() {
        // Point every per-user folder at a scratch directory.
        let home = tempfile::tempdir().unwrap();
        for (k, d) in [("HOME", ""), ("XDG_CONFIG_HOME", "config"), ("XDG_DATA_HOME", "data"), ("XDG_DOCUMENTS_DIR", "Documents")] {
            std::env::set_var(k, home.path().join(d));
        }
        let mk = |n: &str| {
            let p = home.path().join(n);
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("Note.md"), n).unwrap();
            fs::canonicalize(p).unwrap()
        };
        let (a, b, c) = (mk("A"), mk("B"), mk("C"));
        Notebook::new(a.clone()).unwrap();
        Notebook::new(c.clone()).unwrap();
        let mut nb = Notebook::new(b.clone()).unwrap();
        assert_eq!(nb.prefs.recent, vec![b.clone(), c.clone(), a.clone()]);

        // Removing from the list keeps the folder, and a restart doesn't bring it back.
        nb.drop_vault(&a, None).unwrap();
        assert!(a.join("Note.md").exists());
        assert_eq!(startup_vault(), b);
        let nb2 = Notebook::new(startup_vault()).unwrap();
        assert_eq!(nb2.prefs.recent, vec![b.clone(), c.clone()]);

        // Deleting the open vault switches to another one first.
        nb.drop_vault(&b, Some(true)).unwrap();
        assert!(!b.exists());
        assert_eq!(nb.vault.root, c);
        assert_eq!(startup_vault(), c);

        // The last vault goes to the trash; Emerald falls back to a fresh default vault.
        nb.drop_vault(&c, Some(false)).unwrap();
        assert!(!c.exists());
        assert!(fs::read_dir(home.path().join("data/Trash/files")).unwrap().count() == 1);
        assert_eq!(nb.vault.root, fs::canonicalize(default_vault()).unwrap());
        assert!(!nb.prefs.recent.contains(&c));
    }
    #[test]
    fn picker_opens_after_double_bracket() {
        assert_eq!(pick_at("hi [[", 5), Some((5, 5, String::new())));
        assert_eq!(pick_at("hi [[Wel", 8), Some((5, 8, "Wel".into())));
        assert_eq!(pick_at("é [[Wé", 6), Some((4, 6, "Wé".into())));
    }
    #[test]
    fn picker_closes_when_link_ends() {
        assert_eq!(pick_at("[[a]] b", 7), None);
        assert_eq!(pick_at("[[a\nb", 5), None);
        assert_eq!(pick_at("plain", 5), None);
    }
    #[test]
    fn links_are_deduplicated_and_aliases_dropped() {
        assert_eq!(unique_links("[[A]] [[B|bee]] [[A]] [[ ]]"), vec!["A.md", "B.md"]);
    }
    #[test]
    fn links_point_into_notes() {
        assert_eq!(split_target("Plan#Goals"), (Some("Plan.md".into()), Some("Goals".into())));
        assert_eq!(split_target("#^ab12"), (None, Some("^ab12".into())));
        assert_eq!(split_target("Plan#"), (Some("Plan.md".into()), None));
        assert_eq!(unique_links("[[A#x]] [[A]] [[#y]] [[B#^z|bee]]"), vec!["A.md", "B.md"]);
        assert_eq!(unique_raw_links("[[A#x]] [[A]] [[A#x|again]]"), vec!["A#x", "A"]);
        let text = "# Intro\nHello World\n\n## Goals\nShip it ^k3x9qa\nmore\n# Next\nend";
        assert_eq!(find_anchor(text, "goals"), Some((21, 29)));
        assert_eq!(find_anchor(text, "^k3x9qa"), Some((30, 37)));
        assert_eq!(find_anchor(text, "hello world"), Some((8, 19)));
        assert_eq!(find_anchor(text, "missing"), None);
        assert_eq!(anchor_excerpt(text, "Goals").as_deref(), Some("## Goals\nShip it ^k3x9qa\nmore"));
        assert_eq!(anchor_excerpt(text, "^k3x9qa").as_deref(), Some("## Goals\nShip it ^k3x9qa\nmore"));
        assert_eq!(anchor_excerpt(text, "World").as_deref(), Some("# Intro\nHello World"));
        assert_eq!(strip_block_ids("a ^x1\nb\n"), "a\nb\n");
        assert_eq!(block_id("^x1"), None);
        assert_eq!(find_anchor("é Wörter hier", "wörter"), Some((2, 8)));
        assert_eq!(link_at("x [[A#b|c]] y\n[[Z]]", 4).as_deref(), Some("A#b"));
        assert_eq!(link_at("x [[A]] y", 9), None);
        assert_eq!(link_at("x\n[[Zé]]", 4).as_deref(), Some("Zé"));
    }
    #[test]
    fn conflicts_diff_and_merge_by_block() {
        let theirs = "# Inbox\n\n- Call the plumber (done)\n- Laptop edit\nend\n";
        let mine = "# Inbox\n\n- Call the plumber\n- Desktop edit\nend\n";
        let h = line_diff(theirs, mine);
        assert_eq!(h.len(), 3);
        assert_eq!(h[0], Hunk::Same(vec!["# Inbox".into(), "".into()]));
        assert_eq!(h[1], Hunk::Changed { theirs: vec!["- Call the plumber (done)".into(), "- Laptop edit".into()], mine: vec!["- Call the plumber".into(), "- Desktop edit".into()] });
        assert_eq!(merge_hunks(&h, &[0]), theirs);
        assert_eq!(merge_hunks(&h, &[1]), mine);
        assert_eq!(merge_hunks(&h, &[2]), "# Inbox\n\n- Call the plumber (done)\n- Laptop edit\n- Call the plumber\n- Desktop edit\nend\n");
        assert_eq!(line_diff("a\nb\n", "a\nb\n"), vec![Hunk::Same(vec!["a".into(), "b".into()])]);
    }
    #[test]
    fn backlinks_show_the_linking_sentence() {
        let names: Vec<String> = ["Projects/Roadmap.md".to_string(), "Daily/d.md".to_string()].into();
        let idx = Links::new(&names);
        assert_eq!(link_context("# Day\n\n- Worked on [[Projects/Roadmap|the roadmap]] all day\n", "Daily/d.md", "Projects/Roadmap.md", &idx).as_deref(), Some("Worked on the roadmap all day"));
        assert_eq!(link_context("See [[Roadmap#Goals]].", "Projects/x.md", "Projects/Roadmap.md", &idx).as_deref(), Some("See Roadmap."));
        assert_eq!(link_context("nothing", "Daily/d.md", "Projects/Roadmap.md", &idx), None);
    }
    #[test]
    fn attachment_links_are_files() {
        assert_eq!(attachment("chart.png"), Some("chart.png"));
        assert_eq!(attachment("Files/report.pdf|the report"), Some("Files/report.pdf"));
        assert_eq!(attachment("Plan v1.2"), None);
        assert_eq!(attachment("Plan.md"), None);
        assert_eq!(attachment("Plan"), None);
        assert_eq!(unique_links("![[chart.png]] [[Plan]]"), vec!["Plan.md"]);
    }
    #[test]
    fn tags_are_found_but_not_headings() {
        assert_eq!(tags("# Title\nWork on #Idea and #work/2026 today.\nemail me@x#no\n```\n#code\n```\n#idea again #123"), vec!["#idea", "#work/2026"]);
    }
    #[test]
    fn tab_indents_and_outdents() {
        // In running text Tab types a tab in place of the selection.
        assert_eq!(tab_key("ab", 1, 1, false), ("a\tb".into(), 2, 2));
        assert_eq!(tab_key("abc", 1, 2, false), ("a\tc".into(), 2, 2));
        // On a list item it nests the whole item, wherever the cursor is.
        assert_eq!(tab_key("- a\n- b", 6, 6, false), ("- a\n\t- b".into(), 7, 7));
        // Several lines: each gets one, the selection grows with them.
        assert_eq!(tab_key("x\ny\nz", 0, 3, false), ("\tx\n\ty\nz".into(), 0, 5));
        // A selection ending at a line start leaves that line alone.
        assert_eq!(tab_key("x\ny\n", 0, 2, false), ("\tx\ny\n".into(), 0, 3));
        // Shift+Tab takes a tab or up to four spaces off each line.
        assert_eq!(tab_key("\t- a\n      b", 2, 10, true), ("- a\n  b".into(), 1, 5));
        assert_eq!(tab_key("no indent", 3, 3, true), ("no indent".into(), 3, 3));
    }
    #[test]
    fn enter_continues_and_ends_lists() {
        assert_eq!(continue_list("- Eggs", 6), Some(("- Eggs\n- ".into(), 9)));
        assert_eq!(continue_list("  * a", 5), Some(("  * a\n  * ".into(), 10)));
        assert_eq!(continue_list("1. one", 6), Some(("1. one\n2. ".into(), 10)));
        assert_eq!(continue_list("- [x] done", 10), Some(("- [x] done\n- [ ] ".into(), 17)));
        assert_eq!(continue_list("x\n- \ny", 4), Some(("x\n\ny".into(), 2)));
        assert_eq!(continue_list("plain", 5), None);
        assert_eq!(continue_list("- a", 1), None);
        assert_eq!(continue_list("-not a list", 11), None);
    }
    #[test]
    fn short_links_find_notes_like_obsidian() {
        let names: Vec<String> = ["Projects/Website/Roadmap.md", "Projects/Website/Design system.md", "Reading/Deep Work.md", "Reading/Atomic Habits.md", "Plan.md", "Work/Plan.md", "Home/Plan.md", "Home/Kids/Plan.md"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let l = Links::new(&names);
        // Same folder.
        assert_eq!(l.resolve("Projects/Website/Roadmap.md", "Design system.md"), "Projects/Website/Design system.md");
        assert_eq!(l.resolve("Reading/Deep Work.md", "Atomic Habits.md"), "Reading/Atomic Habits.md");
        // Unique name anywhere, any case.
        assert_eq!(l.resolve("Daily/2026-11-20.md", "deep work.md"), "Reading/Deep Work.md");
        // Full paths still work.
        assert_eq!(l.resolve("Daily/x.md", "Reading/Deep Work.md"), "Reading/Deep Work.md");
        // Ambiguous names: exact path first, then the closest folder, then the shortest path.
        assert_eq!(l.resolve("Daily/x.md", "Plan.md"), "Plan.md");
        assert_eq!(l.resolve("Home/Kids/Notes.md", "Plan.md"), "Home/Kids/Plan.md");
        assert_eq!(l.resolve("Home/Notes.md", "Plan.md"), "Home/Plan.md");
        // A partial path matches the end of a note's path.
        assert_eq!(l.resolve("x.md", "Kids/Plan.md"), "Home/Kids/Plan.md");
        assert_eq!(l.resolve("x.md", "Website/Roadmap.md"), "Projects/Website/Roadmap.md");
        // Nothing matches: unchanged, so following it creates the note.
        assert_eq!(l.resolve("Projects/Website/Roadmap.md", "Launch checklist.md"), "Launch checklist.md");
        assert_eq!(l.targets("Projects/Website/Roadmap.md", "[[Design system]] [[Design system#Colors]] [[Deep Work]]"), vec!["Projects/Website/Design system.md", "Reading/Deep Work.md"]);
    }
    #[test]
    fn wiki_links_become_markdown() {
        assert_eq!(wiki_to_md("see [[Work/Plan]]."), "see [Plan](<emerald:Work/Plan>).");
        assert_eq!(wiki_to_md("[[A|the a]]"), "[the a](<emerald:A>)");
        assert_eq!(wiki_to_md("open [[ only"), "open [[ only");
        assert_eq!(wiki_to_md("[[Plan#Goals]]"), "[Plan › Goals](<emerald:Plan#Goals>)");
    }
    #[test]
    fn names_split_into_parts() {
        assert_eq!(leaf("Work/Meetings/Kickoff.md"), "Kickoff");
        assert_eq!(folder_of("Work/Meetings/Kickoff.md"), "Work/Meetings/");
        assert_eq!(folder_of("Top.md"), "");
    }
    #[test]
    fn conflict_copies_map_to_originals() {
        assert_eq!(conflict_original("A/Idea-conflict-0123456789abcdef.md").as_deref(), Some("A/Idea.md"));
        assert_eq!(conflict_original("Idea-conflict-xyz.md"), None);
        assert_eq!(conflict_original("Idea.md"), None);
    }
    #[test]
    fn trash_names_decode() {
        assert_eq!(
            trash_entry("20261128-110501-Work__Plan.md"),
            Some(("Work/Plan.md".into(), "2026-11-28 11:05".into()))
        );
        assert_eq!(trash_entry("junk.md"), None);
    }
    #[test]
    fn import_scan_lists_files_that_cannot_sync() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("Projects")).unwrap();
        fs::create_dir_all(d.path().join(".obsidian")).unwrap();
        fs::write(d.path().join("Projects/Plan.md"), "# Plan").unwrap();
        fs::write(d.path().join("photo.png"), [0u8, 159, 146, 150]).unwrap();
        fs::write(d.path().join(".obsidian/app.json"), "{}").unwrap();
        fs::write(d.path().join("Latin1.md"), [0x63u8, 0x61, 0x66, 0xe9]).unwrap();
        let s = scan_folder(d.path()).unwrap();
        assert_eq!((s.notes, s.files), (1, 2));
        assert_eq!(s.problems, vec!["Latin1.md: not UTF-8 text".to_owned()]);
        if cfg!(unix) {
            fs::write(d.path().join("What?.md"), "x").unwrap();
            assert_eq!(scan_folder(d.path()).unwrap().problems.len(), 2);
        }
        assert!(scan_folder(&d.path().join("missing")).is_err());
    }
    #[test]
    fn import_checks_every_link() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(".obsidian")).unwrap();
        fs::create_dir_all(d.path().join("Projects")).unwrap();
        fs::write(d.path().join("Projects/Plan.md"), "See [[Goals]] and ![[chart.png]] and [[Gone]] and [[Plan v1.2]]").unwrap();
        fs::write(d.path().join("Projects/Goals.md"), "Back to [[Plan#Top]], [[missing.pdf]]").unwrap();
        fs::write(d.path().join("Projects/chart.png"), [1u8]).unwrap();
        fs::write(d.path().join("Plan v1.2.md"), "x").unwrap();
        let s = scan_folder(d.path()).unwrap();
        assert!(s.obsidian);
        assert_eq!(s.links, 6);
        assert_eq!(s.broken, vec![("Projects/Goals.md".to_owned(), "missing.pdf".to_owned()), ("Projects/Plan.md".to_owned(), "Gone".to_owned())]);
    }
    #[test]
    fn fuzzy_hits_mark_matched_chars() {
        assert_eq!(fuzzy_hits("New note", "note"), vec![4, 5, 6, 7]);
        assert_eq!(fuzzy_hits("Open graph view", "ogv"), vec![0, 5, 11]);
        assert_eq!(fuzzy_hits("abc", ""), Vec::<usize>::new());
    }
    #[test]
    fn fuzzy_prefers_contiguous_matches() {
        assert!(fuzzy("Website redesign", "web").unwrap() > fuzzy("Weekly sync", "wey").unwrap_or(-1));
        assert!(fuzzy("Kickoff", "kff").is_some());
        assert!(fuzzy("Kickoff", "zz").is_none());
    }
}

// ---------------------------------------------------------------- persisted settings

#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy, PartialEq)]
enum ThemePref {
    #[default]
    System,
    Dark,
    Light,
}
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Prefs {
    theme: ThemePref,
    /// The colour every other colour is made from (Material 3).
    #[serde(default)]
    accent: m3::Accent,
    recent: Vec<PathBuf>,
    /// The user turned off the automatic update check.
    #[serde(default)]
    no_update_check: bool,
    /// Which releases are offered: stable only, or betas and nightly builds too.
    #[serde(default)]
    update_channel: update::Channel,
    /// A version the user chose to skip: it isn't offered again, a later one is.
    #[serde(default)]
    skip_version: Option<String>,
    /// Let notes use the full window width instead of a comfortable reading column.
    #[serde(default)]
    full_width: bool,
    /// Show Markdown source plainly in the editor, without highlighting.
    #[serde(default)]
    plain_editor: bool,
    /// Show the rendered note beside the editor.
    #[serde(default)]
    side_preview: bool,
    /// This computer serves vaults to the other devices while Emerald is open.
    #[serde(default)]
    host: Option<HostPrefs>,
    /// Keep syncing (and serving) after the window closes, in a process without a window.
    #[serde(default = "yes")]
    background_sync: bool,
    /// Which core plugins are on, and their options (Settings › Core plugins).
    #[serde(default)]
    plugins: PluginPrefs,
    /// The AI connection (Settings › Experimental); `None` is off.
    #[serde(default)]
    mcp: Option<ai::McpPrefs>,
    /// The user chose "Not now and stop reminding" when asked to use a vault with AI.
    #[serde(default)]
    ai_no_remind: bool,
    /// Where new and downloaded vaults go (Settings › Vaults); `None` is the folder chosen in
    /// the Windows installer, else `Documents/Emerald Vaults`.
    #[serde(default)]
    vaults_folder: Option<PathBuf>,
}
fn yes() -> bool {
    true
}
/// Settings of the server built into the app ("This computer is the server").
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq)]
struct HostPrefs {
    /// Where the served copy of the vaults is kept, apart from the vaults themselves.
    folder: PathBuf,
    token: String,
    port: u16,
}
/// "Share vaults with someone else" on the Devices page.
#[derive(Default)]
struct People {
    name: String,
    /// The server's vaults (`""` is its main vault), and whether the new code opens them.
    vaults: Vec<(String, bool)>,
    guests: Vec<emerald::access::Guest>,
    /// The server and vault folder the lists were read for.
    loaded: Option<(String, PathBuf)>,
    rx: Option<mpsc::Receiver<Result<PeopleLists>>>,
    problem: Option<String>,
}
/// The server's named vaults, and who has access to some of them.
type PeopleLists = (Vec<String>, Vec<emerald::access::Guest>);
/// A server vault's name as people read it.
fn server_vault_label(name: &str) -> &str {
    if name.is_empty() {
        "Main vault"
    } else {
        name
    }
}
/// The running built-in server, shared by every vault opened in this window.
static HOST: std::sync::Mutex<Option<(emerald::Vault, u16)>> = std::sync::Mutex::new(None);
/// Start serving `h.folder` on every network interface, unless it already runs.
fn start_host(h: &HostPrefs) -> Result<()> {
    let mut slot = HOST.lock().unwrap();
    if slot.as_ref().is_some_and(|(_, port)| *port == h.port) {
        return Ok(());
    }
    let state = emerald::Vault::new(h.folder.clone(), h.token.clone())?;
    let listener = std::net::TcpListener::bind(("0.0.0.0", h.port)).map_err(|e| anyhow::anyhow!("Couldn't use port {} for the built-in server: {e}", h.port))?;
    listener.set_nonblocking(true)?;
    let app = emerald::api().with_state(state.clone());
    std::thread::Builder::new().name("built-in server".into()).spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            if let Ok(l) = tokio::net::TcpListener::from_std(listener) {
                let _ = axum::serve(l, app).await;
            }
        });
    })?;
    *slot = Some((state, h.port));
    Ok(())
}
/// A QR code as a texture: one pixel per module, drawn sharp at any size. Black on white
/// in both themes, because scanners expect dark modules on a light background.
fn qr_texture(ctx: &egui::Context, text: &str) -> egui::TextureHandle {
    let (side, dark) = emerald::pairlink::qr_modules(text);
    let pixels = dark.iter().map(|&d| if d { Color32::BLACK } else { Color32::WHITE }).collect();
    ctx.load_texture("pairing-qr", egui::ColorImage { size: [side, side], pixels }, egui::TextureOptions::NEAREST)
}
/// This computer's address on the local network, as other devices would type it.
fn lan_address() -> Option<std::net::IpAddr> {
    // Connecting a UDP socket sends nothing; it only asks the OS which interface it would use.
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.255.255:9").or_else(|_| s.connect("10.255.255.255:9")).ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}
/// How the file tree and search results are ordered.
#[derive(serde::Serialize, serde::Deserialize, Default, PartialEq, Clone, Copy)]
enum SortMode {
    #[default]
    NameAsc,
    NameDesc,
    EditedNew,
    EditedOld,
    CreatedNew,
    CreatedOld,
}
impl SortMode {
    const ALL: [SortMode; 6] = [Self::NameAsc, Self::NameDesc, Self::EditedNew, Self::EditedOld, Self::CreatedNew, Self::CreatedOld];
    fn label(self) -> &'static str {
        match self {
            Self::NameAsc => "Name (A–Z)",
            Self::NameDesc => "Name (Z–A)",
            Self::EditedNew => "Last edited (newest first)",
            Self::EditedOld => "Last edited (oldest first)",
            Self::CreatedNew => "Created (newest first)",
            Self::CreatedOld => "Created (oldest first)",
        }
    }
    /// Sort key for a note: its time for the time-based orders, `None` for names.
    fn time(self, t: &Times) -> Option<SystemTime> {
        match self {
            Self::NameAsc | Self::NameDesc => None,
            Self::EditedNew | Self::EditedOld => Some(t.0),
            Self::CreatedNew | Self::CreatedOld => Some(t.1),
        }
    }
    /// Put `items` (name, time) in this order. Folders pass their newest note's time.
    fn arrange<T>(self, items: &mut [(T, Option<SystemTime>)]) {
        match self {
            Self::NameAsc => {}
            Self::NameDesc => items.reverse(),
            Self::EditedNew | Self::CreatedNew => items.sort_by_key(|i| std::cmp::Reverse(i.1)),
            Self::EditedOld | Self::CreatedOld => items.sort_by_key(|i| i.1),
        }
    }
}
/// A note's (last modified, created) times. Where the file system doesn't record a
/// creation time, the modification time stands in for it.
type Times = (SystemTime, SystemTime);
fn file_times(p: &Path) -> Option<Times> {
    let m = fs::metadata(p).ok()?;
    let modified = m.modified().ok()?;
    Some((modified, m.created().unwrap_or(modified)))
}
#[derive(serde::Serialize, serde::Deserialize, Default, PartialEq, Clone)]
struct Session {
    tabs: Vec<String>,
    active: String,
    sidebar: bool,
    /// Read by older versions; `sort` replaces it.
    sort_desc: bool,
    #[serde(default)]
    sort: SortMode,
    hide_links: bool,
    /// Folders the user collapsed in the file tree, as `Projects/2026/`. New folders start open.
    #[serde(default)]
    closed: std::collections::BTreeSet<String>,
    /// Notes opened most recently, newest first, for the command palette.
    #[serde(default)]
    recent: Vec<String>,
    /// Bookmarked notes, in the order they were added.
    #[serde(default)]
    bookmarks: Vec<String>,
    /// Saved layouts, by name.
    #[serde(default)]
    workspaces: BTreeMap<String, Workspace>,
}
/// A saved layout: open tabs, the active one, and which panels show.
#[derive(serde::Serialize, serde::Deserialize, Default, PartialEq, Clone)]
struct Workspace {
    tabs: Vec<String>,
    active: String,
    sidebar: bool,
    hide_links: bool,
}
/// What the command palette lists.
#[derive(Default, PartialEq, Clone, Copy)]
enum PalMode {
    /// Notes and commands.
    #[default]
    All,
    /// Notes only (the quick switcher).
    Notes,
    /// Notes in the templates folder, to insert one.
    Template,
    /// Notes to merge the open one into.
    Merge,
}
fn config_dir() -> Option<PathBuf> {
    // For trying a build beside the installed Emerald: its own settings, and its own
    // single-instance handle, so it doesn't hand its window over to the running one.
    if let Some(d) = std::env::var_os("EMERALD_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    dirs::config_dir().map(|d| d.join("Emerald"))
}
fn load_json<T: serde::de::DeserializeOwned + Default>(p: Option<PathBuf>) -> T {
    p.and_then(|p| fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn save_json<T: serde::Serialize>(p: Option<PathBuf>, v: &T) {
    if let Some(p) = p {
        if let Some(d) = p.parent() {
            let _ = fs::create_dir_all(d);
        }
        if let Ok(b) = serde_json::to_vec_pretty(v) {
            let _ = atomic(&p, &b);
        }
    }
}
/// Bumped whenever a window saves the settings, so the other windows load them again.
static PREFS_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Save the settings that every window shares.
fn store_prefs(p: &Prefs) -> u64 {
    save_json(prefs_file(), p);
    PREFS_GEN.fetch_add(1, Ordering::Relaxed) + 1
}
fn prefs_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("app.json"))
}
fn session_file(root: &Path) -> Option<PathBuf> {
    config_dir().map(|d| d.join(format!("session-{}.json", digest(root.to_string_lossy().as_bytes()))))
}

// ---------------------------------------------------------------- state

#[derive(Default, PartialEq, Clone, Copy)]
enum View {
    #[default]
    Edit,
    Preview,
    Graph,
}
#[derive(PartialEq, Clone, Copy)]
enum SetupKind {
    /// Create a new, empty local vault.
    New,
    /// Use an existing folder on this computer and upload it to the server.
    Import,
    /// Download a vault that already exists on the server.
    Server,
}
/// What a pre-import scan of a folder found.
struct Scan {
    files: usize,
    notes: usize,
    bytes: u64,
    problems: Vec<String>,
    /// The folder is an Obsidian vault (it has a `.obsidian` folder).
    obsidian: bool,
    /// How many `[[links]]` the notes hold, and the ones that lead nowhere: (note, link).
    links: usize,
    broken: Vec<(String, String)>,
}
/// The "New vault", "Import folder" and "Open from server" window.
struct VaultSetup {
    kind: SetupKind,
    folder: String,
    name: String,
    name_edited: bool,
    folder_edited: bool,
    sync: bool,
    /// Reuse the server address and token of the vault that is open now.
    same_server: bool,
    server: String,
    token: String,
    remote: Option<Vec<String>>,
    list_rx: Option<mpsc::Receiver<Result<Vec<String>>>>,
    scan: Option<(String, Scan)>,
    msg: Option<String>,
    job: Option<mpsc::Receiver<Result<()>>>,
    /// The connection the running job is preparing.
    pending: Option<(PathBuf, sync::Connection)>,
    /// Opened from the first-launch welcome window.
    from_welcome: bool,
    /// Connect to a server: make a new vault there instead of downloading one.
    create: bool,
}
/// The "Remove vault" dialog.
struct RemoveVault {
    path: PathBuf,
    name: String,
    notes: usize,
    /// The server and server vault it syncs with, if any.
    synced: Option<String>,
    /// The second step, deleting the folder, is showing.
    delete: bool,
    typed: String,
    error: Option<String>,
    /// Moving to the trash failed, so offer to delete for good.
    permanent: bool,
}
/// A connection test's message, and the server's named vaults when it lists them.
type TestResult = (String, Option<Vec<String>>);
/// A redeemed pairing code: the server token and the server's vaults, if it listed them.
type Paired = (String, Option<Vec<String>>);
/// The File recovery window: the snapshots (time, file), the chosen one, and its text.
type Recovery = (Vec<(u64, PathBuf)>, usize, String);
#[derive(PartialEq)]
enum SyncState {
    Off,
    Idle,
    Syncing,
    Error(String),
}

/// The side preview of a linked note.
#[derive(Clone)]
struct Peek {
    note: String,
    anchor: Option<String>,
    /// Earlier previews, for the back button.
    back: Vec<(String, Option<String>)>,
}
#[derive(Default)]
struct Document {
    name: String,
    text: String,
    saved: String,
    dirty: bool,
}

/// Things the file tree's menus ask the app to do.
enum Act {
    Open(String),
    /// Show a note in the side preview, at the part after `#` if given.
    Peek(String, Option<String>),
    /// Open a note in the editor and select the part after `#` if given.
    Jump(String, Option<String>),
    Rename(String),
    Move(String),
    Duplicate(String),
    Delete(String),
    NewIn(String),
    RenameFolder(String),
    Reveal(String),
    /// Copy a note's or folder's full path on disk.
    CopyPath(String),
    /// Open an attachment (image, PDF…) in the system's own app.
    OpenFile(String),
    /// Move a note, or a folder (ending in `/`), into a folder (`""` is the top level).
    MoveTo(String, String),
    /// Ask the sync server for a read-only web link to a note.
    Share(String),
}
/// What is being dragged in the file tree: a note, or a folder ending in `/`.
struct Dragged(String);
/// Whether `item` (a note, or a folder ending in `/`) can be dropped into `folder`: not
/// where it already is, and a folder not into itself or one of its own folders.
fn can_drop(item: &str, folder: &str) -> bool {
    folder_of(item.trim_end_matches('/')) != folder && !(item.ends_with('/') && folder.starts_with(item))
}
/// Highlight a drop target in the file tree.
fn drop_mark(ui: &egui::Ui, rect: Rect) {
    ui.painter().rect_stroke(rect.expand(1.), 10., egui::Stroke::new(1.5_f32, pal().accent), egui::StrokeKind::Inside);
}

#[derive(Default)]
struct Tree {
    dirs: BTreeMap<String, Tree>,
    files: Vec<(String, String)>,
}
impl Tree {
    /// A folder with nothing in it yet (`rest` like `Projects/2026/`).
    fn add_dir(&mut self, rest: &str) {
        if let Some((d, r)) = rest.split_once('/') {
            if !d.is_empty() {
                self.dirs.entry(d.to_owned()).or_default().add_dir(r);
            }
        }
    }
    fn add(&mut self, full: &str, rest: &str) {
        match rest.split_once('/') {
            Some((d, r)) => self.dirs.entry(d.to_owned()).or_default().add(full, r),
            None => self.files.push((full.to_owned(), stem(rest).to_owned())),
        }
    }
    /// Every folder in the tree, as `Projects/2026/`.
    fn folders(&self, path: &str, out: &mut std::collections::BTreeSet<String>) {
        for (d, t) in &self.dirs {
            let full = format!("{path}{d}/");
            t.folders(&full, out);
            out.insert(full);
        }
    }
    /// The newest (or, for the oldest-first orders, still the newest) time among the
    /// folder's notes, so a folder sorts by its most recent activity.
    fn newest(&self, sort: SortMode, times: &BTreeMap<String, Times>) -> Option<SystemTime> {
        let files = self.files.iter().filter_map(|(f, _)| times.get(f).and_then(|t| sort.time(t)));
        let dirs = self.dirs.values().filter_map(|d| d.newest(sort, times));
        files.chain(dirs).max()
    }
    /// Notes in the order the tree shows them, skipping collapsed folders.
    fn order(&self, path: &str, sort: SortMode, times: &BTreeMap<String, Times>, closed: &std::collections::BTreeSet<String>, out: &mut Vec<String>) {
        let mut dirs: Vec<_> = self.dirs.iter().map(|d| (d, d.1.newest(sort, times))).collect();
        let mut files: Vec<_> = self.files.iter().map(|f| (f, times.get(&f.0).and_then(|t| sort.time(t)).or(Some(SystemTime::now())))).collect();
        sort.arrange(&mut dirs);
        sort.arrange(&mut files);
        for ((d, t), _) in dirs {
            let full = format!("{path}{d}/");
            if !closed.contains(&full) {
                t.order(&full, sort, times, closed, out);
            }
        }
        out.extend(files.into_iter().map(|((full, _), _)| full.clone()));
    }
    #[allow(clippy::too_many_arguments)]
    fn show(&self, ui: &mut egui::Ui, path: &str, cur: &str, act: &mut Option<Act>, sort: SortMode, times: &BTreeMap<String, Times>, closed: &mut std::collections::BTreeSet<String>) {
        let mut dirs: Vec<_> = self.dirs.iter().map(|d| (d, d.1.newest(sort, times))).collect();
        let mut files: Vec<_> = self.files.iter().map(|f| (f, times.get(&f.0).and_then(|t| sort.time(t)).or(Some(SystemTime::now())))).collect();
        sort.arrange(&mut dirs);
        sort.arrange(&mut files);
        for ((d, t), _) in dirs {
            let full = format!("{path}{d}/");
            // The open state lives in the session, so it survives a restart.
            let open = !closed.contains(&full);
            // A folder row: arrow, folder icon and name, so folders and notes look different.
            // Per window: windows share open/close animations, and the same folder may be open
            // in one window and closed in another.
            let id = ui.make_persistent_id(("dir", &full, ui.ctx().viewport_id()));
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
            state.set_open(open);
            let p = pal();
            let (toggle, header, _) = state
                .show_header(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 5.;
                    ui.add(egui::Image::new(svg("dir")).tint(p.muted).fit_to_exact_size(Vec2::splat(14.)));
                    ui.add(egui::Label::new(egui::RichText::new(d).color(p.text)).selectable(false).sense(egui::Sense::click_and_drag())).on_hover_cursor(egui::CursorIcon::PointingHand)
                })
                .body(|ui| t.show(ui, &full, cur, act, sort, times, closed));
            header.inner.dnd_set_drag_payload(Dragged(full.clone()));
            let row = header.response.rect.union(toggle.rect);
            if header.response.dnd_hover_payload::<Dragged>().is_some_and(|d| can_drop(&d.0, &full)) {
                drop_mark(ui, row);
            }
            if let Some(d) = header.response.dnd_release_payload::<Dragged>() {
                if can_drop(&d.0, &full) {
                    *act = Some(Act::MoveTo(d.0.clone(), full.clone()));
                }
            }
            if toggle.clicked() || header.inner.clicked() {
                if open {
                    closed.insert(full.clone());
                } else {
                    closed.remove(&full);
                }
            }
            header.inner.context_menu(|ui| {
                if ui.button("New note here").clicked() {
                    *act = Some(Act::NewIn(full.clone()));
                    ui.close_menu();
                }
                if ui.button("Rename folder…").clicked() {
                    *act = Some(Act::RenameFolder(full.clone()));
                    ui.close_menu();
                }
                if ui.button("Move folder…").clicked() {
                    *act = Some(Act::Move(full.clone()));
                    ui.close_menu();
                }
                if ui.button("Copy path").clicked() {
                    *act = Some(Act::CopyPath(full.clone()));
                    ui.close_menu();
                }
                if ui.button("Reveal in file manager").clicked() {
                    *act = Some(Act::Reveal(full.clone()));
                    ui.close_menu();
                }
            });
        }
        for ((full, name), _) in files {
            let r = nav_row_sense(ui, full == cur, name, egui::Sense::click_and_drag());
            if r.clicked() {
                *act = Some(Act::Open(full.clone()))
            }
            r.dnd_set_drag_payload(Dragged(full.clone()));
            let into = folder_of(full);
            if r.dnd_hover_payload::<Dragged>().is_some_and(|d| can_drop(&d.0, into)) && !into.is_empty() {
                drop_mark(ui, r.rect);
            }
            if let Some(d) = r.dnd_release_payload::<Dragged>() {
                if can_drop(&d.0, into) && !into.is_empty() {
                    *act = Some(Act::MoveTo(d.0.clone(), into.to_owned()));
                }
            }
            r.context_menu(|ui| {
                let mut pick = |ui: &mut egui::Ui, label: &str, a: Act| {
                    if ui.button(label).clicked() {
                        *act = Some(a);
                        ui.close_menu();
                    }
                };
                pick(ui, "Open", Act::Open(full.clone()));
                pick(ui, "Rename…", Act::Rename(full.clone()));
                pick(ui, "Move to folder…", Act::Move(full.clone()));
                pick(ui, "Duplicate", Act::Duplicate(full.clone()));
                pick(ui, "Share link…", Act::Share(full.clone()));
                if ui.button("Copy link").clicked() {
                    ui.ctx().copy_text(format!("[[{}]]", stem(full)));
                    ui.close_menu();
                }
                pick(ui, "Copy path", Act::CopyPath(full.clone()));
                pick(ui, "Reveal in file manager", Act::Reveal(full.clone()));
                ui.separator();
                if ui.button(egui::RichText::new("Move to Trash").color(pal().red)).clicked() {
                    *act = Some(Act::Delete(full.clone()));
                    ui.close_menu();
                }
            });
        }
    }
}

struct Notebook {
    vault: Vault,
    notes: BTreeMap<String, String>,
    /// Every folder in the vault, empty ones included, as `Projects/2026/`.
    folders: std::collections::BTreeSet<String>,
    doc: Document,
    tabs: Vec<String>,
    /// Notes opened most recently, newest first.
    recent: Vec<String>,
    view: View,
    // sidebar
    sidebar: bool,
    sort: SortMode,
    /// Each note's modified and created times, for sorting.
    times: BTreeMap<String, Times>,
    collapse: bool,
    /// Collapsed folders in the file tree (see `Session::closed`).
    closed: std::collections::BTreeSet<String>,
    query: String,
    /// The sidebar tab: 0 files, 1 search results, 2 tags.
    side_tab: u8,
    focus_search: bool,
    new_folder: Option<String>,
    folder_err: Option<String>,
    // prompts
    move_win: Option<(String, String)>,
    share_win: Option<ShareWin>,
    folder_rename: Option<(String, String)>,
    confirm_delete: Option<String>,
    // editor
    title: String,
    focus_title: bool,
    select_title: bool,
    focus_editor: bool,
    last_edit: Option<Instant>,
    pick: Option<(usize, usize, String)>,
    pick_sel: usize,
    /// The editor's last selection, as a char range.
    last_sel: Option<(usize, usize)>,
    /// Select this part of the open note (the `#` part of a link) once it is shown.
    jump: Option<String>,
    peek: Option<Peek>,
    peek_cache: CommonMarkCache,
    hide_links: bool,
    /// The context panel's tab: 0 links, 1 outline, 2 local graph.
    ctx_tab: u8,
    // status
    status: String,
    status_err: bool,
    status_at: Instant,
    undo: Option<(String, PathBuf, Instant)>,
    /// How many notes linked to the note in the undo toast.
    undo_links: usize,
    log: Vec<String>,
    show_log: bool,
    // sync
    sync_state: SyncState,
    last_sync: Option<Instant>,
    banner_off: bool,
    pending: Option<mpsc::Receiver<Result<sync::Summary>>>,
    /// When the last sync pass started.
    last_auto_sync: Instant,
    close_after_sync: bool,
    /// Sync as soon as the running pass, if any, has finished.
    sync_wanted: bool,
    /// The last keypress, click or scroll. Saving and syncing wait until the user pauses.
    last_input: Instant,
    /// Watches the vault folder for files that other programs add, change or delete.
    watcher: Option<notify::RecommendedWatcher>,
    watch_tried: bool,
    fs_rx: Option<mpsc::Receiver<PathBuf>>,
    /// When the watcher last reported a change the app didn't make itself.
    fs_changed: Option<Instant>,
    /// Every file in the vault with its hash, as of the last refresh or save.
    files: Index,
    /// Files left out of the vault list and of sync, and why.
    skipped: Vec<String>,
    /// Hears from the server when another client uploads a change.
    remote_rx: Option<mpsc::Receiver<()>>,
    /// Keeps the listener thread alive; it stops when this notebook is dropped.
    alive: std::sync::Arc<()>,
    /// Its window is closing: everything is saved and nothing waits for a sync pass.
    closing: bool,
    /// Not the first window: it leaves the automatic update check to that one.
    secondary: bool,
    /// The version of the shared settings this window has loaded (see `store_prefs`).
    prefs_gen: u64,
    /// The vault picker ("Open a vault in a new window…") opens the picked vault in a new window.
    vault_win_new: bool,
    /// The window this notebook is shown in.
    viewport: egui::ViewportId,
    remove_vault: Option<RemoveVault>,
    /// The vault a "Use this vault with AI?" question is showing for.
    ai_ask: Option<PathBuf>,
    // updates
    update_check: Option<mpsc::Receiver<Result<Option<update::Release>>>>,
    /// The running check was started from Settings, so "up to date" is worth saying.
    update_manual: bool,
    /// The next check follows a channel switch: it may offer an older version.
    update_switched: bool,
    /// Why the last update check failed, if it did.
    update_failed: Option<String>,
    last_update_check: Option<Instant>,
    /// A newer release, once a check has found one.
    update: Option<update::Release>,
    update_prompt: bool,
    update_job: Option<mpsc::Receiver<Result<PathBuf>>>,
    update_msg: Option<(bool, String)>,
    // windows
    palette: bool,
    /// The palette was already on screen last frame, so a click outside it closes it.
    pal_was_open: bool,
    pal_query: String,
    pal_sel: usize,
    vault_win: Option<String>,
    /// The vault list's cards, read when it opens.
    vault_infos: Option<Vec<VaultInfo>>,
    setup: Option<VaultSetup>,
    welcome: bool,
    tour: Option<usize>,
    tour_rects: [Option<Rect>; 5],
    /// Where the status bar's top edge was last frame, so the sidebar's bottom bar lines up with it.
    status_top: Option<f32>,
    settings: Option<Section>,
    edit_server: bool,
    server: String,
    server_vault: String,
    server_vaults: Option<Vec<String>>,
    secret: String,
    show_secret: bool,
    test_rx: Option<mpsc::Receiver<Result<TestResult>>>,
    test_msg: Option<(bool, String)>,
    trash: bool,
    trash_confirm: Option<String>,
    compare: Option<String>,
    /// How to connect in Settings › Sync: 0 pairing code, 1 address and token, 2 built-in server.
    sync_mode: u8,
    pair_code: String,
    /// Where the built-in server keeps its copy, while choosing it.
    host_folder: String,
    pair_rx: Option<mpsc::Receiver<Result<Paired>>>,
    /// A pairing code this device made for another one, and when.
    issued: Option<(String, Instant)>,
    issue_rx: Option<mpsc::Receiver<Result<String>>>,
    /// The vaults the shown code opens, when it is for someone else.
    issued_vaults: Option<Vec<String>>,
    people: People,
    /// The QR code drawn for the current pairing link, and the link it shows.
    qr: Option<(String, egui::TextureHandle)>,
    /// For each changed part in the conflict view: 0 other computer, 1 this one, 2 both.
    merge_picks: Vec<u8>,
    // graph
    gpos: BTreeMap<String, Vec2>,
    gzoom: f32,
    gpan: Vec2,
    gfilter: String,
    glocal: bool,
    glabels: bool,
    // plugins
    pal_mode: PalMode,
    bookmarks: Vec<String>,
    workspaces: BTreeMap<String, Workspace>,
    /// The `/command` being typed in the editor: where its `/` is, and the text after it.
    slash: Option<(usize, String)>,
    slash_sel: usize,
    /// The slide shown while presenting the open note.
    slide: Option<usize>,
    /// The File recovery window: the open note's snapshots, the chosen one and its text.
    recovery: Option<Recovery>,
    /// Naming the note that "Extract selection" creates: (name, selected range).
    extract: Option<(String, (usize, usize))>,
    /// Naming a workspace to save.
    ws_name: Option<String>,
    /// Settings › Core plugins: the search text.
    plugin_query: String,
    /// The editor widget's id, to move its cursor from outside it.
    editor_id: Option<egui::Id>,
    /// Put the editor's cursor here (a char index) the next time it shows.
    cursor_to: Option<usize>,
    /// When each note was last snapshotted in this run, so saves don't list the disk each time.
    snapped: BTreeMap<String, Instant>,
    // misc
    prefs: Prefs,
    light: Option<(bool, m3::Accent)>,
    saved_session: Session,
    cache: CommonMarkCache,
}

impl Notebook {
    fn new(path: PathBuf) -> Result<Self> {
        let mut prefs: Prefs = load_json(prefs_file());
        let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        prefs.recent.retain(|p| p != &canon);
        prefs.recent.insert(0, canon);
        store_prefs(&prefs);
        let session: Session = load_json(session_file(&path));
        let mut app = Self {
            vault: shell::shared_vault(path)?,
            notes: Default::default(),
            doc: Default::default(),
            tabs: Vec::new(),
            recent: Vec::new(),
            folders: Default::default(),
            view: View::Edit,
            sidebar: true,
            sort: SortMode::NameAsc,
            times: BTreeMap::new(),
            collapse: false,
            closed: Default::default(),
            query: String::new(),
            side_tab: 0,
            focus_search: false,
            new_folder: None,
            folder_err: None,
            move_win: None,
            share_win: None,
            folder_rename: None,
            confirm_delete: None,
            title: String::new(),
            focus_title: false,
            select_title: false,
            focus_editor: false,
            last_edit: None,
            pick: None,
            pick_sel: 0,
            last_sel: None,
            jump: None,
            peek: None,
            peek_cache: Default::default(),
            hide_links: false,
            ctx_tab: 0,
            status: String::new(),
            status_err: false,
            status_at: Instant::now(),
            undo: None,
            undo_links: 0,
            log: Vec::new(),
            show_log: false,
            sync_state: SyncState::Off,
            last_sync: None,
            banner_off: false,
            pending: None,
            last_auto_sync: Instant::now(),
            close_after_sync: false,
            sync_wanted: false,
            last_input: Instant::now(),
            watcher: None,
            watch_tried: false,
            fs_rx: None,
            fs_changed: None,
            files: Index::new(),
            skipped: Vec::new(),
            remote_rx: None,
            alive: Default::default(),
            closing: false,
            secondary: false,
            prefs_gen: PREFS_GEN.load(Ordering::Relaxed),
            vault_win_new: false,
            viewport: egui::ViewportId::ROOT,
            remove_vault: None,
            ai_ask: None,
            update_check: None,
            update_manual: false,
            update_switched: false,
            update_failed: None,
            last_update_check: None,
            update: None,
            update_prompt: false,
            update_job: None,
            update_msg: None,
            palette: false,
            pal_was_open: false,
            pal_query: String::new(),
            pal_sel: 0,
            vault_win: None,
            vault_infos: None,
            setup: None,
            welcome: false,
            tour: None,
            tour_rects: [None; 5],
            status_top: None,
            settings: None,
            edit_server: false,
            server: String::new(),
            server_vault: String::new(),
            server_vaults: None,
            secret: String::new(),
            show_secret: false,
            test_rx: None,
            test_msg: None,
            trash: false,
            trash_confirm: None,
            compare: None,
            sync_mode: 0,
            pair_code: String::new(),
            host_folder: String::new(),
            pair_rx: None,
            issued: None,
            issue_rx: None,
            issued_vaults: None,
            people: People::default(),
            qr: None,
            merge_picks: Vec::new(),
            gpos: BTreeMap::new(),
            gzoom: 1.,
            gpan: Vec2::ZERO,
            gfilter: String::new(),
            glocal: false,
            glabels: true,
            pal_mode: PalMode::All,
            bookmarks: Vec::new(),
            workspaces: BTreeMap::new(),
            slash: None,
            slash_sel: 0,
            slide: None,
            recovery: None,
            extract: None,
            ws_name: None,
            plugin_query: String::new(),
            editor_id: None,
            cursor_to: None,
            snapped: BTreeMap::new(),
            prefs,
            light: None,
            saved_session: Session::default(),
            cache: Default::default(),
        };
        app.refresh()?;
        if sync::configured(&app.vault) {
            app.sync_state = SyncState::Idle;
            app.sync_wanted = true;
        }
        app.banner_off = banner_flag(&app.vault.root).exists();
        // Restore the previous session for this vault.
        if session != Session::default() {
            app.sidebar = session.sidebar;
            app.sort = if session.sort == SortMode::NameAsc && session.sort_desc { SortMode::NameDesc } else { session.sort };
            app.hide_links = session.hide_links;
            app.closed = session.closed.clone();
            app.recent = session.recent.clone();
            app.bookmarks = session.bookmarks.clone();
            app.workspaces = session.workspaces.clone();
            app.tabs = session.tabs.iter().filter(|t| app.notes.contains_key(*t)).cloned().collect();
            let active = if app.tabs.contains(&session.active) { Some(session.active.clone()) } else { app.tabs.last().cloned() };
            if let Some(a) = active {
                app.load(a)?;
                app.focus_editor = false;
            }
        }
        // Serve vaults to the other devices again, if this computer is their server.
        if let Some(h) = app.prefs.host.clone() {
            if let Err(e) = start_host(&h) {
                app.log_line(format!("built-in server: {e:#}"));
                app.fail(format!("The built-in server couldn't start: {e}"));
            }
        }
        if let Some(m) = app.prefs.mcp.clone() {
            if let Err(e) = ai::start(&m) {
                app.log_line(format!("AI connection: {e:#}"));
            }
        }
        app.saved_session = app.session();
        Ok(app)
    }
    fn session(&self) -> Session {
        Session {
            tabs: self.tabs.clone(),
            active: self.doc.name.clone(),
            sidebar: self.sidebar,
            sort_desc: self.sort == SortMode::NameDesc,
            sort: self.sort,
            hide_links: self.hide_links,
            closed: self.closed.clone(),
            recent: self.recent.clone(),
            bookmarks: self.bookmarks.clone(),
            workspaces: self.workspaces.clone(),
        }
    }
    /// The plugin is switched on.
    fn on(&self, p: Plugin) -> bool {
        self.prefs.plugins.is_on(p)
    }
    fn say(&mut self, m: impl Into<String>) {
        self.status = m.into();
        self.status_err = false;
        self.status_at = Instant::now();
    }
    fn fail(&mut self, e: impl std::fmt::Display) {
        let m = e.to_string();
        self.log_line(format!("error: {m}"));
        self.status = m;
        self.status_err = true;
        self.status_at = Instant::now();
    }
    fn busy(&self) -> bool {
        self.pending.is_some()
    }
    fn refresh(&mut self) -> Result<()> {
        // One odd file (locked by another program, an unsyncable name) must not hide the
        // rest of the vault, so it is skipped and reported once in the log.
        let scan = emerald::scan(&self.vault.root)?;
        let mut notes = BTreeMap::new();
        let mut times = BTreeMap::new();
        for n in scan.files.keys().filter(|n| n.ends_with(".md")) {
            let path = target(&self.vault.root, n)?;
            if let Ok(b) = fs::read(&path) {
                notes.insert(n.clone(), String::from_utf8_lossy(&b).into_owned());
                if let Some(t) = file_times(&path) {
                    times.insert(n.clone(), t);
                }
            }
        }
        self.notes = notes;
        self.times = times;
        self.files = scan.files;
        self.folders = scan.dirs;
        self.report_skipped(scan.problems);
        Ok(())
    }
    /// Log files that can't be read or synced, once each time the list changes.
    fn report_skipped(&mut self, problems: Vec<String>) {
        if problems != self.skipped {
            for m in &problems {
                self.log_line(format!("skipped {m}"));
            }
            self.skipped = problems;
        }
    }
    /// Read the vault again after something else changed it, and show the open note's new
    /// text unless it has unsaved edits.
    fn reread(&mut self) -> Result<()> {
        let active_name = self.doc.name.clone();
        let active_hash = self.doc.saved.clone();
        self.refresh()?;
        if !active_name.is_empty() {
            match self.notes.get(&active_name) {
                Some(text) if digest(text.as_bytes()) != active_hash => {
                    // Update the open note only when its file actually changed, without
                    // stealing focus or switching views.
                    if !self.doc.dirty {
                        self.doc.text = text.clone();
                        self.doc.saved = digest(text.as_bytes());
                    }
                }
                None if !self.doc.saved.is_empty() => {
                    self.tabs.retain(|t| t != &active_name);
                    self.doc = Document::default();
                    self.title.clear();
                    self.pick = None;
                }
                _ => {}
            }
        }
        Ok(())
    }
    /// Start watching the vault folder, so files that other programs (or AI agents) add,
    /// change or delete show up and sync without waiting.
    fn watch(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.watch_tried, true) {
            return;
        }
        self.listen(ctx);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if matches!(ev.kind, notify::EventKind::Access(_)) {
                return;
            }
            for p in ev.paths {
                let _ = tx.send(p);
            }
            shell::wake(&ctx);
        })
        .and_then(|mut w| w.watch(&self.vault.root, notify::RecursiveMode::Recursive).map(|_| w));
        match watcher {
            Ok(w) => {
                self.watcher = Some(w);
                self.fs_rx = Some(rx);
            }
            Err(e) => self.log_line(format!("can't watch the vault folder for changes: {e}")),
        }
    }
    // ------------------------------------------------------------ updates
    fn check_for_update(&mut self, ctx: &egui::Context, manual: bool) {
        // A check the user asks for replaces one that runs (perhaps on another channel).
        if self.update_check.is_some() && !manual {
            return;
        }
        self.last_update_check = Some(Instant::now());
        self.update_manual = manual;
        let (tx, rx) = mpsc::channel();
        self.update_check = Some(rx);
        let ctx = ctx.clone();
        let channel = self.prefs.update_channel;
        let switched = std::mem::take(&mut self.update_switched);
        std::thread::spawn(move || {
            let _ = tx.send(update::check(channel, switched));
            shell::wake(&ctx);
        });
    }
    /// Check for a newer version at start and twice a day, and finish a running download.
    fn updates(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update_check {
            if let Ok(r) = rx.try_recv() {
                self.update_check = None;
                self.update_failed = r.as_ref().err().map(|e| e.to_string());
                match r {
                    Ok(Some(rel)) => {
                        let skipped = self.prefs.skip_version.as_deref() == Some(rel.version.as_str());
                        let seen = self.update.as_ref().is_some_and(|u| u.version == rel.version);
                        if self.update_manual || (!skipped && !seen) {
                            self.update_prompt = true;
                            self.update_msg = None;
                        }
                        self.log_line(format!("update: Emerald {} is available", rel.version));
                        self.update = Some(rel);
                    }
                    Ok(None) => {
                        self.update = None;
                        if self.update_manual {
                            self.say(format!("Emerald {} is up to date", update::VERSION));
                        }
                    }
                    Err(e) => {
                        // Only worth a log line; it says nothing about the user's notes.
                        self.log_line(format!("(updates) couldn't check for a new version: {e}"));
                        if self.update_manual {
                            self.fail(format!("Couldn't check for updates: {e}"));
                        }
                    }
                }
            }
        }
        if let Some(rx) = &self.update_job {
            if let Ok(r) = rx.try_recv() {
                self.update_job = None;
                let older = self.update.as_ref().is_some_and(|u| u.older);
                match r.and_then(|path| update::install(&path, older)) {
                    Ok(true) => {
                        // A helper installs the new version once Emerald has closed.
                        if let Err(e) = self.save() {
                            self.fail(e);
                        } else {
                            self.say("Installing the update…");
                            NO_BACKGROUND.store(true, Ordering::Relaxed);
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Ok(false) => self.update_msg = Some((false, "The installer is open. Finish it, then start Emerald again.".into())),
                    Err(e) => self.update_msg = Some((true, format!("{e:#}"))),
                }
            }
        }
        if !self.prefs.no_update_check && !self.secondary {
            match self.last_update_check {
                Some(t) if t.elapsed() < UPDATE_CHECK => ctx.request_repaint_after(UPDATE_CHECK - t.elapsed()),
                _ => self.check_for_update(ctx, false),
            }
        }
    }
    fn update_window(&mut self, ctx: &egui::Context) {
        if !self.update_prompt || self.welcome || self.tour.is_some() || self.setup.is_some() {
            return;
        }
        let Some(rel) = self.update.clone() else {
            self.update_prompt = false;
            return;
        };
        let p = pal();
        let downloading = self.update_job.is_some();
        let channel = self.prefs.update_channel.label();
        let title = if rel.older { "Older version" } else { "Update available" };
        let (_, close) = dialog(ctx, "update", title, 440., !downloading, |ui| {
            if rel.older {
                ui.heading(format!("Emerald {} on the {channel} channel", rel.version));
                ui.label(muted(format!("You have version {}, which is newer.", update::VERSION)));
                ui.add_space(6.);
                ui.label(
                    egui::RichText::new(
                        "Installing an older version reinstalls Emerald. Features that only your current version has won't be there, and what they saved may be ignored. Your notes, vaults and settings stay.",
                    )
                    .color(p.amber),
                );
                ui.add_space(8.);
                ui.label(egui::RichText::new(format!("About {}", rel.version)).strong().color(p.text));
            } else {
                ui.heading(format!("Emerald {} is available", rel.version));
                ui.label(muted(format!("You have version {}.", update::VERSION)));
                ui.add_space(8.);
                ui.label(egui::RichText::new("What's new").strong().color(p.text));
            }
            if rel.changes.is_empty() {
                ui.label(muted("This release has no notes. The release page may say more."));
            } else {
                let several = rel.changes.len() > 1;
                egui::ScrollArea::vertical().id_salt("update-changes").max_height(260.).show(ui, |ui| {
                    for (version, notes) in &rel.changes {
                        if several {
                            ui.add_space(4.);
                            ui.label(egui::RichText::new(format!("Version {version}")).color(p.muted));
                        }
                        CommonMarkViewer::new().show(ui, &mut self.cache, notes);
                    }
                });
            }
            ui.add_space(6.);
            if downloading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Downloading and checking the installer…");
                });
            } else if let Some((err, m)) = &self.update_msg {
                ui.label(egui::RichText::new(m).color(if *err { p.red } else { p.muted }));
            }
            if rel.installable() && !downloading {
                let how = if cfg!(windows) && rel.older {
                    "Emerald closes, removes this version, installs the older one and opens again. Windows asks for permission first."
                } else if cfg!(windows) {
                    "Emerald closes, installs the update and opens again. Windows asks for permission first."
                } else if cfg!(target_os = "macos") {
                    "Emerald closes, replaces itself with the new version and opens again."
                } else if std::env::var_os("FLATPAK_ID").is_some() {
                    "Emerald closes, installs the new Flatpak and opens again."
                } else {
                    "Emerald closes, asks for your password to install the package, and opens again."
                };
                ui.label(egui::RichText::new(how).small().color(p.muted));
            }
            ui.add_space(4.);
            ui.horizontal(|ui| {
                let (label, fill) = if rel.older { ("Install older version", p.amber) } else { ("Update now", p.accent) };
                if rel.installable() && ui.add_enabled(!downloading, egui::Button::new(egui::RichText::new(label).color(p.on_accent)).fill(fill)).clicked() {
                    match self.save() {
                        Err(e) => self.update_msg = Some((true, e.to_string())),
                        Ok(()) => {
                            self.update_msg = None;
                            let (tx, rx) = mpsc::channel();
                            self.update_job = Some(rx);
                            let (rel, ctx) = (rel.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                let _ = tx.send(update::download(&rel, &update::download_dir()));
                                shell::wake(&ctx);
                            });
                        }
                    }
                }
                if ui.button("Release page").clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(&rel.page));
                }
                if ui.add_enabled(!downloading, egui::Button::new(if rel.older { "Keep my version" } else { "Later" })).clicked() {
                    self.update_prompt = false;
                }
                if !rel.older && ui.add_enabled(!downloading, egui::Button::new("Skip this version")).on_hover_text("Don't offer this version again").clicked() {
                    self.prefs.skip_version = Some(rel.version.clone());
                    self.save_prefs();
                    self.update_prompt = false;
                }
            });
        });
        if close && !downloading {
            self.update_prompt = false;
        }
    }
    /// Settings › Hosted Sync: renting a ready-made server, which also funds development.
    fn hosted_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = pal();
        ui.label(egui::RichText::new("Every feature in Emerald is free, and stays free.").strong());
        ui.label(muted("Sync runs through an Emerald server. You can run one yourself on any computer at no cost. If you would rather not, rent one from us: it is set up for you, and what you pay keeps Emerald going."));
        ui.add_space(10.);
        ui.label(egui::RichText::new("A rented server comes with").color(p.text));
        ui.add_space(2.);
        for item in [
            "Ready a few minutes after checkout, nothing to install",
            "Its own HTTPS address, reachable from anywhere",
            "Daily backups and server updates done for you",
            "One link or QR code connects each computer and phone",
            "Your notes stay in a server of your own, not shared with other customers",
        ] {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("✓").color(p.accent));
                ui.label(item);
            });
        }
        ui.add_space(10.);
        ui.horizontal(|ui| {
            if primary(ui, "Rent a server…").on_hover_text("Opens shop.galitube.de in your browser").clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(HOSTED_URL));
            }
            if ui.button("I already rented one").on_hover_text("Connect with the pairing link or code from the shop").clicked() {
                self.settings = Some(Section::Sync);
                self.sync_mode = 0;
                if sync::current(&self.vault).is_some() {
                    self.edit_server = true;
                }
            }
            if ui.button("Run my own server…").clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(SELF_HOST_URL));
            }
        });
        ui.add_space(6.);
        ui.label(egui::RichText::new("The shop opens in your browser. Emerald sends nothing about you or your notes. After checkout, the shop shows a Connect button that opens Emerald and fills in the server for you.").small().color(p.muted));
    }
    /// Fill in Settings › Sync from an `emerald://` link. The user still presses Pair or
    /// Connect, so a link alone never changes where notes go.
    fn open_link(&mut self, link: &str) {
        match sync::parse_link(link) {
            Ok(l) => {
                self.settings = Some(Section::Sync);
                self.edit_server = sync::current(&self.vault).is_some();
                self.server = l.server.clone();
                self.server_vault = l.vault.unwrap_or_default();
                self.server_vaults = None;
                self.secret.clear();
                let host = url_host(&l.server);
                let replace = if self.edit_server { " Pairing replaces the server this vault syncs with now." } else { "" };
                match l.code {
                    Some(code) => {
                        self.sync_mode = 0;
                        self.pair_code = code;
                        self.test_msg = Some((true, format!("A link filled in the server {host}. If you trust it, press Pair.{replace}")));
                    }
                    None => {
                        self.sync_mode = 1;
                        self.test_msg = Some((true, format!("A link filled in the server {host}. Enter its token to connect.")));
                    }
                }
            }
            Err(e) => {
                self.settings = Some(Section::Sync);
                self.test_msg = Some((false, format!("The link could not be used: {e}")));
            }
        }
    }
    fn about_section(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new(format!("Emerald {}", update::VERSION)).strong());
        if self.prefs.update_channel != update::Channel::Stable {
            ui.label(muted(format!("{} channel", self.prefs.update_channel.label())));
        }
        ui.add_space(6.);
        ui.label(muted("Markdown notes in plain files, synced with your own server."));
        ui.add_space(6.);
        if ui.button("Updates…").clicked() {
            self.settings = Some(Section::Updates);
        }
    }
    /// Settings › Updates: the release channel and the update check.
    fn updates_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = pal();
        setting(ui, "Update channel", self.prefs.update_channel.about(), |ui| {
            let before = self.prefs.update_channel;
            egui::ComboBox::from_id_salt("update-channel").selected_text(before.label()).width(110.).show_ui(ui, |ui| {
                for c in update::Channel::ALL {
                    ui.selectable_value(&mut self.prefs.update_channel, c, c.label()).on_hover_text(c.about());
                }
            });
            if self.prefs.update_channel != before {
                self.save_prefs();
                // What was found on the old channel may not belong to the new one.
                self.update = None;
                self.update_prompt = false;
                self.update_switched = true;
                self.check_for_update(ctx, true);
            }
        });
        if self.prefs.update_channel == update::Channel::Stable && update::VERSION.contains('-') {
            ui.label(egui::RichText::new(format!("You have the pre-release {}. Switching here offers the newest stable version to install instead; otherwise Emerald keeps yours until a stable release is newer.", update::VERSION)).small().color(p.muted));
            ui.add_space(6.);
        }
        setting(ui, "Check automatically", "Ask GitHub for a newer version at start and twice a day. Nothing about you or your notes is sent.", |ui| {
            let mut auto = !self.prefs.no_update_check;
            if toggle(ui, &mut auto).changed() {
                self.prefs.no_update_check = !auto;
                self.save_prefs();
            }
        });
        ui.add_space(8.);
        ui.label(egui::RichText::new(format!("You have Emerald {}.", update::VERSION)).strong());
        match &self.update {
            Some(rel) => {
                ui.horizontal(|ui| {
                    if rel.older {
                        ui.label(egui::RichText::new(format!("The {} channel is at {}, older than yours.", self.prefs.update_channel.label(), rel.version)).color(p.amber));
                    } else {
                        ui.label(egui::RichText::new(format!("Version {} is available.", rel.version)).color(p.accent));
                    }
                    if ui.button(if rel.older { "Show…" } else { "Show update…" }).clicked() {
                        self.update_prompt = true;
                    }
                });
            }
            None if self.update_check.is_some() => {}
            None if self.update_failed.is_some() => {
                ui.label(egui::RichText::new(format!("Couldn't check for updates: {}", self.update_failed.as_deref().unwrap_or_default())).color(p.red));
            }
            None if self.last_update_check.is_some() => {
                ui.label(muted(format!("Up to date. Last checked {}.", self.last_update_check.map(ago).unwrap_or_default())));
            }
            None => {}
        }
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let checking = self.update_check.is_some();
            if ui.add_enabled(!checking, egui::Button::new("Check now")).clicked() {
                self.check_for_update(ctx, true);
            }
            if checking {
                ui.spinner();
            }
        });
    }
    /// Ask the server, in a loop, to say when the vault changes there. Another client's
    /// upload then reaches this one within about a second, like a streaming drive.
    fn listen(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.remote_rx = Some(rx);
        let alive = std::sync::Arc::downgrade(&self.alive);
        let vault = self.vault.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut token = String::new();
            while alive.strong_count() > 0 {
                let Some(c) = sync::connection(&vault) else {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                };
                match sync::wait_for_change(&c, &token) {
                    Ok(Some(t)) => {
                        // The first answer only tells us where the server is.
                        if !token.is_empty() && t != token && tx.send(()).is_ok() {
                            shell::wake(&ctx);
                        }
                        token = t;
                    }
                    // The server is too old to tell; regular syncing still works.
                    Ok(None) => return,
                    Err(_) => {
                        // Sync once the server is back, in case something changed meanwhile.
                        token = "offline".into();
                        std::thread::sleep(Duration::from_secs(10));
                    }
                }
            }
        });
    }
    /// Note watcher events that show a change the app hasn't seen yet. Its own saves and the
    /// files a sync pass downloads are already in `files`, so they don't count.
    fn outside_changes(&mut self) {
        let Some(rx) = &self.fs_rx else { return };
        let paths: std::collections::BTreeSet<PathBuf> = rx.try_iter().collect();
        if paths.iter().any(|p| self.is_news(p)) {
            self.fs_changed = Some(Instant::now());
        }
    }
    fn is_news(&self, p: &Path) -> bool {
        let Ok(rel) = p.strip_prefix(&self.vault.root) else { return false };
        let Some(n) = rel.to_str().map(|s| s.replace(std::path::MAIN_SEPARATOR, "/")) else { return false };
        // Hidden names hold the trash, sync state and half-written temporary files.
        if n.is_empty() || n.split('/').any(|part| part.starts_with('.')) {
            return false;
        }
        let inside = format!("{n}/");
        match fs::metadata(p) {
            Ok(m) if m.is_dir() => emerald::scan(p).map(|s| s.files).map_or(true, |i| i.iter().any(|(k, h)| self.files.get(&format!("{inside}{k}")) != Some(h))),
            Ok(_) => fs::read(p).map_or(true, |b| self.files.get(&n) != Some(&digest(&b))),
            Err(_) => self.files.contains_key(&n) || self.files.keys().any(|k| k.starts_with(&inside)),
        }
    }
    fn load(&mut self, n: String) -> Result<()> {
        let path = target(&self.vault.root, &n)?;
        let (text, saved) = match fs::read_to_string(path) {
            Ok(t) => {
                let h = digest(t.as_bytes());
                (t, h)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), String::new()),
            Err(e) => return Err(e.into()),
        };
        if !self.tabs.contains(&n) {
            self.tabs.push(n.clone());
        }
        self.recent.retain(|r| *r != n);
        self.recent.insert(0, n.clone());
        self.recent.truncate(20);
        self.doc = Document { name: n, text, saved, dirty: false };
        self.title = leaf(&self.doc.name).to_owned();
        self.focus_editor = true;
        self.last_edit = None;
        if self.view == View::Graph {
            self.view = View::Edit;
        }
        Ok(())
    }
    fn fresh_in(&self, folder: &str) -> String {
        let mut i = 0;
        loop {
            let n = if i == 0 { format!("{folder}Untitled.md") } else { format!("{folder}Untitled {i}.md") };
            if !self.notes.contains_key(&n) && !self.tabs.contains(&n) {
                return n;
            }
            i += 1;
        }
    }
    /// Open a new untitled note with its title selected, ready to be named.
    fn new_note(&mut self, folder: &str) -> Result<()> {
        let n = self.fresh_in(folder);
        self.open(n)?;
        self.focus_title = true;
        self.select_title = true;
        self.focus_editor = false;
        Ok(())
    }
    fn rename_to(&mut self, to: String) -> Result<()> {
        let to = note_name(&to);
        if to == self.doc.name {
            return Ok(());
        }
        ensure!(!self.notes.contains_key(&to), "A note called \"{}\" already exists", stem(&to));
        self.save()?;
        let from = self.checked_path()?;
        let dest = target(&self.vault.root, &to)?;
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p)?
        }
        if from.exists() {
            fs::rename(from, dest)?;
        }
        let old = std::mem::replace(&mut self.doc.name, to.clone());
        if let Some(t) = self.notes.remove(&old) {
            self.notes.insert(to.clone(), t);
        }
        if let Some(t) = self.times.remove(&old) {
            self.times.insert(to.clone(), t);
        }
        for t in self.tabs.iter_mut().chain(self.recent.iter_mut()).chain(self.bookmarks.iter_mut()) {
            if *t == old {
                *t = to.clone()
            }
        }
        self.title = leaf(&to).to_owned();
        self.say(format!("Renamed to {}", stem(&to)));
        Ok(())
    }
    fn open(&mut self, n: String) -> Result<()> {
        // A note is open in one window only: show it where it is.
        if shell::show_note_elsewhere(self.viewport, &self.vault.root, &n) {
            return Ok(());
        }
        self.save()?;
        self.load(n)
    }
    fn checked_path(&self) -> Result<PathBuf> {
        let path = target(&self.vault.root, &self.doc.name)?;
        let hash = match fs::read(&path) {
            Ok(b) => digest(&b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };
        ensure!(hash == self.doc.saved, "File changed on disk. Copy your edits before reloading.");
        Ok(path)
    }
    fn save(&mut self) -> Result<()> {
        if self.doc.name.is_empty() || (!self.doc.dirty && !self.doc.saved.is_empty()) || (self.doc.text.is_empty() && self.doc.saved.is_empty()) {
            return Ok(());
        }
        let path = self.checked_path()?;
        // Keep the version about to be overwritten, at most once every few minutes.
        if self.on(Plugin::FileRecovery) {
            let every = Duration::from_secs(60 * u64::from(self.prefs.plugins.recovery_minutes.max(1)));
            if self.snapped.get(&self.doc.name).is_none_or(|t| t.elapsed() >= every) {
                if let Some(old) = self.notes.get(&self.doc.name).filter(|t| !t.trim().is_empty()).cloned() {
                    self.snapshot_note(&old, every);
                }
            }
        }
        atomic(&path, self.doc.text.as_bytes())?;
        if let Some(t) = file_times(&path) {
            self.times.insert(self.doc.name.clone(), t);
        }
        self.notes.insert(self.doc.name.clone(), self.doc.text.clone());
        self.doc.saved = digest(self.doc.text.as_bytes());
        self.files.insert(self.doc.name.clone(), self.doc.saved.clone());
        self.doc.dirty = false;
        self.say("Saved");
        Ok(())
    }
    fn close_tab(&mut self, tab: &str) -> Result<()> {
        if tab == self.doc.name {
            self.save()?;
        }
        self.tabs.retain(|t| t != tab);
        if tab == self.doc.name {
            match self.tabs.last().cloned() {
                Some(n) => self.load(n)?,
                None => {
                    self.doc = Document::default();
                    self.title.clear();
                }
            }
        }
        Ok(())
    }
    /// What clicking the link `raw`, written in note `from`, does: preview the note on the
    /// side, or with `full` (Shift held) open it. Notes that don't exist yet open, so they
    /// can be written, and links within the open note jump there.
    fn link_act(&self, from: &str, raw: &str, full: bool) -> Act {
        if let Some(file) = attachment(raw) {
            return Act::OpenFile(self.find_file(from, file));
        }
        let (note, anchor) = split_target(raw);
        let note = note.map_or_else(|| from.to_owned(), |n| self.resolve(from, &n));
        let exists = self.notes.contains_key(&note) || note == self.doc.name;
        if full || !exists || (note == self.doc.name && from == self.doc.name) {
            Act::Jump(note, anchor)
        } else {
            Act::Peek(note, anchor)
        }
    }
    fn peek_at(&mut self, note: String, anchor: Option<String>) {
        let back = match self.peek.take() {
            Some(p) if p.note != note || p.anchor != anchor => {
                let mut b = p.back;
                b.push((p.note, p.anchor));
                b
            }
            Some(p) => p.back,
            None => Vec::new(),
        };
        self.peek = Some(Peek { note, anchor, back });
    }
    /// Copy a link to the selected words, or to the line at the cursor. A plain line gets a
    /// block ID (` ^k3x9qa`) at its end so the link keeps working when the text moves.
    fn copy_anchor_link(&mut self, ctx: &egui::Context, sel: (usize, usize), whole_line: bool) {
        let note = stem(&self.doc.name).to_owned();
        let chars: Vec<char> = self.doc.text.chars().collect();
        let (a, b) = (sel.0.min(chars.len()), sel.1.min(chars.len()));
        let picked: String = chars[a..b].iter().collect();
        let picked = picked.trim();
        if !whole_line && !picked.is_empty() && !picked.contains(['\n', '[', ']', '|', '#', '^']) && picked.chars().count() <= 120 {
            ctx.copy_text(format!("[[{note}#{picked}]]"));
            self.say("Copied a link to the selected text");
            return;
        }
        let start = chars[..a].iter().rposition(|c| *c == '\n').map_or(0, |i| i + 1);
        let end = chars[start..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| start + i);
        let line: String = chars[start..end].iter().collect();
        if line.trim().is_empty() {
            self.fail("Put the cursor on a line with text to link to it.");
            return;
        }
        let anchor = if let Some((_, h)) = heading(&line).filter(|(_, h)| !h.contains(['[', ']', '|', '#', '^'])) {
            h.to_owned()
        } else if let Some(id) = block_id(&line) {
            format!("^{id}")
        } else {
            let id = new_block_id();
            let tail = line.trim_end().chars().count();
            let mut text: String = chars[..start + tail].iter().collect();
            text.push_str(&format!(" ^{id}"));
            text.extend(chars[start + tail..].iter());
            self.doc.text = text;
            self.doc.dirty = true;
            self.last_edit = Some(Instant::now());
            format!("^{id}")
        };
        ctx.copy_text(format!("[[{note}#{anchor}]]"));
        self.say("Copied a link to this line. Paste it into any note.");
    }
    /// The context panel shows when a note is open and has links or an outline to show.
    fn context_visible(&self, backlinks: &[String]) -> bool {
        !self.doc.name.is_empty() && !self.hide_links && self.view != View::Graph && self.slide.is_none() && {
            let text = &self.doc.text;
            (self.on(Plugin::Backlinks) && !backlinks.is_empty())
                || (self.on(Plugin::OutgoingLinks) && !unique_raw_links(text).is_empty())
                || (self.on(Plugin::Outline) && text.lines().filter(|l| heading(l).is_some()).count() >= 2)
                || (self.on(Plugin::Footnotes) && text.contains("[^") && !plugins::footnotes(text).is_empty())
                || (self.on(Plugin::Properties) && text.starts_with("---") && !plugins::properties(text).is_empty())
        }
    }
    /// The side panel's tabs whose plugins are on: (id, label).
    fn context_tabs(&self, backlinks: usize) -> Vec<(u8, String)> {
        let mut v = Vec::new();
        if self.on(Plugin::Backlinks) {
            v.push((0, format!("Links {backlinks}")));
        } else if self.on(Plugin::OutgoingLinks) {
            v.push((0, "Links".to_owned()));
        }
        if self.on(Plugin::Outline) {
            v.push((1, "Outline".to_owned()));
        }
        if self.on(Plugin::Graph) {
            v.push((2, "Graph".to_owned()));
        }
        if self.on(Plugin::Footnotes) {
            v.push((3, "Footnotes".to_owned()));
        }
        if self.on(Plugin::Properties) && self.doc.text.starts_with("---") {
            v.push((4, "Properties".to_owned()));
        }
        v
    }
    /// Notes linking here, each with the sentence the link sits in, then notes linked from here.
    fn links_tab(&mut self, ui: &mut egui::Ui, backlinks: &[String], act: &mut Option<Act>) {
        let p = pal();
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let shift = ui.input(|i| i.modifiers.shift);
        let me = self.doc.name.clone();
        let show_back = self.on(Plugin::Backlinks);
        if show_back {
            ui.label(egui::RichText::new(format!("Linked from ({})", backlinks.len())).strong().color(p.muted));
        }
        if show_back && backlinks.is_empty() {
            ui.label(muted(format!("No notes link here yet. Type [[{}]] in another note.", leaf(&me))).small());
        }
        // Folders with many backlinks (daily notes, meetings) fold into one row.
        let mut by_folder: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
        for n in backlinks {
            by_folder.entry(folder_of(n)).or_default().push(n);
        }
        let idx = self.link_index();
        let mut row = |ui: &mut egui::Ui, n: &String| {
            let text = self.notes.get(n).map(String::as_str).unwrap_or("");
            ui.add_space(3.);
            if ui.link(egui::RichText::new(leaf(n)).strong()).on_hover_text(format!("{}\nClick to preview, Shift+click to open", stem(n))).clicked() {
                let at = Some(format!("[[{}", stem(&me)));
                *act = Some(if shift { Act::Jump(n.clone(), at) } else { Act::Peek(n.clone(), at) });
            }
            if let Some(c) = link_context(text, n, &me, &idx) {
                ui.label(egui::RichText::new(c).small().color(p.muted));
            }
        };
        for (folder, notes) in &by_folder {
            if notes.len() > 4 {
                let title = format!("{} in {}", notes.len(), if folder.is_empty() { "the top level" } else { folder.trim_end_matches('/') });
                egui::CollapsingHeader::new(egui::RichText::new(title).color(p.muted)).id_salt(("bl", *folder, ui.ctx().viewport_id())).show(ui, |ui| {
                    for n in notes {
                        row(ui, n);
                    }
                });
            } else {
                for n in notes {
                    row(ui, n);
                }
            }
        }
        drop(idx);
        let outgoing = if self.on(Plugin::OutgoingLinks) { unique_raw_links(&self.doc.text) } else { Vec::new() };
        if !outgoing.is_empty() {
            ui.add_space(12.);
            ui.label(egui::RichText::new(format!("Links to ({})", outgoing.len())).strong().color(p.muted));
            for raw in outgoing {
                if let Some(file) = attachment(&raw) {
                    if ui.link(egui::RichText::new(format!("📎 {}", leaf_file(file)))).on_hover_text("Open the file").clicked() {
                        *act = Some(self.link_act(&me, &raw, shift));
                    }
                    continue;
                }
                let (note, anchor) = split_target(&raw);
                let n = note.map_or_else(|| me.clone(), |n| self.resolve(&me, &n));
                let exists = self.notes.contains_key(&n) || n == me;
                let label = target_label(&n, anchor.as_deref());
                let text = if exists { egui::RichText::new(label) } else { egui::RichText::new(format!("{label} (new)")).color(p.muted) };
                let tip = if exists { format!("{}\nClick to preview, Shift+click to open", stem(&n)) } else { format!("{} doesn't exist yet. Click to create it.", stem(&n)) };
                if ui.link(text).on_hover_text(tip).clicked() {
                    *act = Some(self.link_act(&me, &raw, shift));
                }
            }
        }
    }
    /// The open note's headings; click one to go there.
    fn outline_tab(&mut self, ui: &mut egui::Ui, act: &mut Option<Act>) {
        let p = pal();
        let heads: Vec<(usize, String)> = self.doc.text.lines().filter_map(heading).map(|(l, t)| (l, t.to_owned())).collect();
        if heads.is_empty() {
            ui.label(muted("No headings yet. Start a line with # to add one.").small());
        }
        let top = heads.iter().map(|h| h.0).min().unwrap_or(1);
        for (level, text) in heads {
            ui.horizontal(|ui| {
                ui.add_space(((level - top) * 12) as f32);
                let rt = egui::RichText::new(&text).color(if level == top { p.text } else { p.muted });
                if ui.add(egui::Label::new(rt).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    *act = Some(Act::Jump(self.doc.name.clone(), Some(text.clone())));
                }
            });
        }
    }
    /// The open note and its neighbours: notes it links to and notes linking to it.
    fn local_graph(&mut self, ui: &mut egui::Ui, backlinks: &[String], act: &mut Option<Act>) {
        let p = pal();
        let me = self.doc.name.clone();
        let mut near: Vec<(String, bool)> = backlinks.iter().map(|b| (b.clone(), true)).collect();
        for t in self.link_index().targets(&me, &self.doc.text) {
            if t != me && self.notes.contains_key(&t) && !near.iter().any(|(n, _)| *n == t) {
                near.push((t, false));
            }
        }
        let w = ui.available_width();
        let (resp, painter) = ui.allocate_painter(Vec2::new(w, w.max(220.)), egui::Sense::click());
        let r = resp.rect;
        let c = r.center();
        let rad = r.width().min(r.height()) / 2. - 34.;
        let n = near.len().max(1);
        let hover = resp.hover_pos();
        let mut hit = None;
        for (i, (name, inbound)) in near.iter().enumerate() {
            let pos = c + Vec2::angled(i as f32 * std::f32::consts::TAU / n as f32 - std::f32::consts::FRAC_PI_2) * rad;
            let on = hover.is_some_and(|h| h.distance(pos) < 12.);
            painter.line_segment([c, pos], (if on { 1.8_f32 } else { 1.0 }, if on { p.accent } else { p.line }));
            painter.circle_filled(pos, if on { 7. } else { 5. }, if *inbound { p.accent } else { p.muted });
            let mut label = leaf(name).to_owned();
            if label.chars().count() > 16 {
                label = label.chars().take(15).collect::<String>() + "…";
            }
            // Many neighbours: name them on hover only, so the labels don't pile up.
            if on || near.len() <= 8 {
                painter.text(pos + Vec2::new(0., 8.), egui::Align2::CENTER_TOP, label, egui::FontId::proportional(11.), if on { p.text } else { p.muted });
            }
            if on {
                hit = Some(name.clone());
            }
        }
        painter.circle_filled(c, 8., p.accent);
        painter.circle_stroke(c, 11., (1.5_f32, p.text));
        painter.text(c + Vec2::new(0., 13.), egui::Align2::CENTER_TOP, leaf(&me), egui::FontId::new(12., egui::FontFamily::Name("bold".into())), p.text);
        if near.is_empty() {
            painter.text(c + Vec2::new(0., -30.), egui::Align2::CENTER_CENTER, "No linked notes yet", egui::FontId::proportional(12.), p.muted);
        }
        if let Some(h) = hit {
            if resp.clicked() {
                *act = Some(if ui.input(|i| i.modifiers.shift) { Act::Jump(h, None) } else { Act::Peek(h, None) });
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("●").color(p.accent));
            ui.label(egui::RichText::new("links here").small().color(p.muted));
            ui.label(egui::RichText::new("●").color(p.muted));
            ui.label(egui::RichText::new("linked from here").small().color(p.muted));
        });
        ui.label(egui::RichText::new("Hover to see names, click to preview. Ctrl+G shows every note.").small().color(p.muted));
    }
    /// What to type inside `[[ ]]` to reach `m` (a note, `Note#Heading` or a new name) from
    /// the open note: just its name when that is enough, else its full path.
    fn link_text(&self, m: &str) -> String {
        if let Some(n) = m.strip_prefix(NEW_LINK) {
            return n.to_owned();
        }
        let (note, anchor) = match m.split_once('#') {
            Some((n, a)) => (n, Some(a)),
            None => (m, None),
        };
        let note = if note.is_empty() {
            String::new()
        } else {
            let full = note_name(note);
            let short = leaf(&full);
            if self.resolve(&self.doc.name, &note_name(short)) == full { short.to_owned() } else { stem(&full).to_owned() }
        };
        match anchor {
            Some(a) => format!("{note}#{a}"),
            None => note,
        }
    }
    /// The attachment a link names: next to the note, as written, or anywhere by file name.
    fn find_file(&self, from: &str, file: &str) -> String {
        let near = format!("{}{file}", folder_of(from));
        if self.files.contains_key(&near) {
            return near;
        }
        if self.files.contains_key(file) {
            return file.to_owned();
        }
        let low = leaf_file(file).to_lowercase();
        self.files.keys().find(|k| leaf_file(k).to_lowercase() == low).cloned().unwrap_or_else(|| file.to_owned())
    }
    /// The note a link target (`Name.md`) written in `from` means. See [`Links`].
    fn resolve(&self, from: &str, target: &str) -> String {
        self.link_index().resolve(from, target)
    }
    fn link_index(&self) -> Links<'_> {
        Links::new(self.notes.keys().chain((!self.notes.contains_key(&self.doc.name) && !self.doc.name.is_empty()).then_some(&self.doc.name)))
    }
    fn backlinks_of(&self, name: &str) -> Vec<String> {
        let idx = self.link_index();
        self.notes
            .iter()
            .filter(|(n, t)| n.as_str() != name && links(t).any(|p| idx.resolve(n, &p) == name))
            .map(|(n, _)| n.clone())
            .collect()
    }
    fn delete_note(&mut self, name: &str) -> Result<()> {
        if self.doc.name != name {
            self.open(name.to_owned())?;
        }
        let path = self.checked_path()?;
        if path.exists() {
            let dir = self.vault.root.join(".trash");
            fs::create_dir_all(&dir)?;
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            let dest = dir.join(format!("{stamp}-{}", name.replace('/', "__")));
            fs::rename(&path, &dest)?;
            self.undo = Some((name.to_owned(), dest, Instant::now()));
        }
        self.notes.remove(name);
        self.tabs.retain(|t| t != name);
        self.doc = Document::default();
        self.title.clear();
        if let Some(n) = self.tabs.last().cloned() {
            self.load(n)?;
        }
        self.say(format!("Moved {} to Trash", leaf(name)));
        Ok(())
    }
    fn restore(&mut self, name: &str, from: &Path) -> Result<()> {
        let to = target(&self.vault.root, name)?;
        ensure!(!to.exists(), "A note called \"{}\" already exists", stem(name));
        if let Some(p) = to.parent() {
            fs::create_dir_all(p)?
        }
        fs::rename(from, to)?;
        self.refresh()?;
        self.open(name.to_owned())?;
        self.say(format!("Restored {}", leaf(name)));
        Ok(())
    }
    fn rename_folder(&mut self, from: &str, to: &str) -> Result<()> {
        let to = format!("{}/", to.trim().trim_matches('/'));
        ensure!(to != "/", "Enter a folder name");
        if to == from {
            return Ok(());
        }
        self.save()?;
        let src = target(&self.vault.root, from.trim_end_matches('/'))?;
        let dst = target(&self.vault.root, to.trim_end_matches('/'))?;
        ensure!(!dst.exists(), "A folder called \"{}\" already exists", to.trim_end_matches('/'));
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p)?
        }
        fs::rename(src, dst)?;
        let remap = |n: &str| match n.strip_prefix(from) {
            Some(rest) => format!("{to}{rest}"),
            None => n.to_owned(),
        };
        self.tabs = self.tabs.iter().map(|t| remap(t)).collect();
        self.recent = self.recent.iter().map(|t| remap(t)).collect();
        self.bookmarks = self.bookmarks.iter().map(|t| remap(t)).collect();
        self.closed = self.closed.iter().map(|f| remap(f)).collect();
        if !self.doc.name.is_empty() {
            self.doc.name = remap(&self.doc.name);
        }
        self.refresh()?;
        self.say(format!("Renamed folder to {}", to.trim_end_matches('/')));
        Ok(())
    }
    fn duplicate(&mut self, name: &str) -> Result<()> {
        self.save()?;
        let text = self.notes.get(name).cloned().unwrap_or_default();
        let base = stem(name);
        let mut i = 1;
        let copy = loop {
            let c = format!("{base} copy{}.md", if i == 1 { String::new() } else { format!(" {i}") });
            if !self.notes.contains_key(&c) {
                break c;
            }
            i += 1;
        };
        atomic(&target(&self.vault.root, &copy)?, text.as_bytes())?;
        self.notes.insert(copy.clone(), text);
        self.open(copy)
    }
    fn conflicts(&self) -> Vec<String> {
        self.notes.keys().filter(|n| conflict_original(n).is_some()).cloned().collect()
    }
    fn log_line(&mut self, m: String) {
        let t = chrono::Local::now().format("%H:%M:%S");
        self.log.push(format!("{t}  {m}"));
        if self.log.len() > 500 {
            self.log.remove(0);
        }
    }
    /// Save the open note, then sync it right away (Ctrl+S, "Save now").
    fn save_and_sync(&mut self, ctx: &egui::Context) -> Result<()> {
        self.save()?;
        if self.sync_state != SyncState::Off && self.on(Plugin::Sync) {
            self.sync(ctx)?;
        }
        Ok(())
    }
    /// Save the open note and start a sync pass. If one is already running, another
    /// starts as soon as it ends, so nothing saved meanwhile waits for the next pause.
    fn sync(&mut self, ctx: &egui::Context) -> Result<()> {
        if self.busy() {
            self.sync_wanted = true;
            return Ok(());
        }
        self.save()?;
        self.sync_wanted = false;
        self.last_auto_sync = Instant::now();
        let vault = self.vault.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.sync_state = SyncState::Syncing;
        std::thread::spawn(move || {
            let _ = tx.send(sync::run(vault));
            shell::wake(&ctx);
        });
        Ok(())
    }
    fn poll(&mut self, ctx: &egui::Context) -> Result<()> {
        let Some(rx) = &self.pending else {
            return Ok(());
        };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(e) => Err(e.into()),
        };
        self.pending = None;
        if self.close_after_sync {
            let _ = self.save();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Settle the sync state first: if reading the vault again fails, the status must
        // still leave "Syncing…" and show what went wrong.
        let reread = self.reread();
        match result {
            Ok(s) => {
                if s.sent + s.received > 0 || s.conflicts > 0 {
                    self.log_line(format!("sync: {s}"));
                }
                self.report_skipped(s.skipped);
                self.sync_state = SyncState::Idle;
                self.last_sync = Some(Instant::now());
            }
            Err(e) if e.downcast_ref::<sync::ChangedDuringSync>().is_some() => {
                // Someone edited a file mid-pass. Try again once things settle.
                self.log_line(format!("sync: {e}, trying again"));
                self.sync_state = SyncState::Idle;
                self.fs_changed = Some(Instant::now());
            }
            Err(e) => {
                let m = format!("{e:#}");
                self.log_line(format!("sync error: {m}"));
                self.sync_state = SyncState::Error(m);
            }
        }
        reread
    }
    // ------------------------------------------------------------ graph
    /// Draws the graph; returns a clicked note, and whether to open it rather than preview it.
    fn graph(&mut self, ui: &mut egui::Ui) -> Option<(String, bool)> {
        let p = pal();
        let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::click_and_drag());
        let r = response.rect;
        let idx = self.link_index();
        let all_edges: Vec<(String, String)> = self
            .notes
            .iter()
            .flat_map(|(a, t)| idx.targets(a, t).into_iter().filter(|l| self.notes.contains_key(l) && l != a).map(|l| (a.clone(), l)).collect::<Vec<_>>())
            .collect();
        drop(idx);
        let f = self.gfilter.to_lowercase();
        let cur = self.doc.name.clone();
        let names: Vec<String> = self
            .notes
            .keys()
            .filter(|k| f.is_empty() || k.to_lowercase().contains(&f))
            .filter(|k| !self.glocal || cur.is_empty() || **k == cur || all_edges.iter().any(|(a, b)| (a == *k && *b == cur) || (b == *k && *a == cur)))
            .cloned()
            .collect();
        let edges: Vec<(String, String)> = all_edges.into_iter().filter(|(a, b)| names.contains(a) && names.contains(b)).collect();
        let n = names.len();
        if n == 0 {
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "No notes match", egui::FontId::proportional(14.), p.muted);
            return None;
        }
        self.gpos.retain(|k, _| self.notes.contains_key(k));
        for (i, k) in names.iter().enumerate() {
            self.gpos.entry(k.clone()).or_insert_with(|| Vec2::angled(i as f32 * std::f32::consts::TAU / n.max(1) as f32) * 160.);
        }
        // force layout: repulsion, springs, gentle pull to centre
        let mut force: BTreeMap<String, Vec2> = names.iter().map(|k| (k.clone(), Vec2::ZERO)).collect();
        for i in 0..n {
            for j in i + 1..n {
                let d = self.gpos[&names[i]] - self.gpos[&names[j]];
                let l = d.length().max(1.);
                let f = d / l * (9000. / (l * l)).min(20.);
                *force.get_mut(&names[i]).unwrap() += f;
                *force.get_mut(&names[j]).unwrap() -= f;
            }
        }
        for (a, b) in &edges {
            let d = self.gpos[b] - self.gpos[a];
            let l = d.length().max(1.);
            let f = d / l * (l - 110.) * 0.02;
            *force.get_mut(a).unwrap() += f;
            *force.get_mut(b).unwrap() -= f;
        }
        let dragged_id = egui::Id::new("graph-drag");
        let mut dragging: Option<String> = ui.data(|d| d.get_temp(dragged_id));
        let to_screen = |v: Vec2, z: f32, pan: Vec2| r.center() + (v * z) + pan;
        let hit = response
            .hover_pos()
            .and_then(|h| names.iter().find(|k| to_screen(self.gpos[*k], self.gzoom, self.gpan).distance(h) < 14.).cloned());
        if response.drag_started() {
            dragging = hit.clone();
        }
        if response.drag_stopped() {
            dragging = None;
        }
        if response.dragged() {
            match &dragging {
                Some(k) => {
                    let z = self.gzoom;
                    *self.gpos.get_mut(k).unwrap() += response.drag_delta() / z;
                }
                None => self.gpan += response.drag_delta(),
            }
        }
        ui.data_mut(|d| match &dragging {
            Some(k) => d.insert_temp(dragged_id, k.clone()),
            None => d.remove::<String>(dragged_id),
        });
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0. {
                self.gzoom = (self.gzoom * (1. + scroll * 0.002)).clamp(0.3, 3.);
            }
        }
        let mut moving = 0f32;
        for (k, f) in force {
            if dragging.as_ref() != Some(&k) {
                let cur = self.gpos[&k];
                let step = (f - cur * 0.01) * 0.5;
                moving = moving.max(step.length());
                *self.gpos.get_mut(&k).unwrap() += step;
            }
        }
        // Repaint only while the layout is still settling or being dragged.
        if moving > 0.05 || dragging.is_some() {
            if VSYNC {
                ui.ctx().request_repaint();
            } else {
                // Without vsync, keep the per-frame simulation near 60 steps a second.
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }
        let (z, pan) = (self.gzoom, self.gpan);
        let near: Vec<&String> = match &hit {
            Some(h) => edges.iter().filter_map(|(a, b)| if a == h { Some(b) } else if b == h { Some(a) } else { None }).collect(),
            None => Vec::new(),
        };
        let dimc = if IS_LIGHT.load(Ordering::Relaxed) { Color32::from_gray(0xc4) } else { Color32::from_gray(0x55) };
        // Each top-level folder gets its own colour, so projects, people and daily notes
        // read as groups. Notes at the top level keep the accent colour.
        let tops: Vec<&str> = {
            let mut t: Vec<&str> = names.iter().filter_map(|k| k.split_once('/').map(|x| x.0)).collect();
            t.sort();
            t.dedup();
            t
        };
        let colour = |k: &str| match k.split_once('/') {
            Some((top, _)) => folder_colour(tops.iter().position(|t| *t == top).unwrap_or(0)),
            None => p.accent,
        };
        for (a, b) in &edges {
            let on = hit.as_ref().is_some_and(|h| h == a || h == b);
            painter.line_segment([to_screen(self.gpos[a], z, pan), to_screen(self.gpos[b], z, pan)], (if on { 1.8_f32 } else { 1.0 }, if on { p.accent } else { dimc }));
        }
        let mut placed: Vec<Rect> = Vec::new();
        let mut labels = Vec::new();
        for k in &names {
            let pos = to_screen(self.gpos[k], z, pan);
            let lit = hit.as_ref() == Some(k) || near.contains(&k);
            let dim = hit.is_some() && !lit;
            painter.circle_filled(pos, if hit.as_ref() == Some(k) { 8. } else { 6. } * z.sqrt(), if dim { dimc } else { colour(k) });
            if *k == self.doc.name {
                painter.circle_stroke(pos, 10. * z.sqrt(), (1.5_f32, p.text));
            }
            if self.peek.as_ref().is_some_and(|pk| pk.note == *k) {
                painter.circle_stroke(pos, 12. * z.sqrt(), (2.0_f32, p.accent));
            }
            if self.glabels || lit {
                let mut label = leaf(k).to_owned();
                if label.chars().count() > 24 {
                    label = label.chars().take(23).collect::<String>() + "\u{2026}";
                }
                // Skip a label that would overlap one already drawn, unless it matters now.
                let galley = painter.layout_no_wrap(label, egui::FontId::proportional(13.), if dim { p.muted } else { p.text });
                let at = pos + Vec2::new(-galley.size().x / 2., 10. * z.sqrt());
                let rect = Rect::from_min_size(at, galley.size()).expand(2.);
                let must = lit || *k == self.doc.name;
                if must || !placed.iter().any(|r: &Rect| r.intersects(rect)) {
                    placed.push(rect);
                    labels.push((at, galley));
                }
            }
        }
        for (at, galley) in labels {
            painter.galley(at, galley, p.text);
        }
        // Legend: which colour is which folder.
        let mut y = r.top() + 8.;
        for (i, t) in tops.iter().enumerate().take(10) {
            painter.circle_filled(Pos2::new(r.left() + 10., y + 7.), 5., folder_colour(i));
            painter.text(Pos2::new(r.left() + 20., y + 7.), egui::Align2::LEFT_CENTER, *t, egui::FontId::proportional(12.), p.muted);
            y += 18.;
        }
        if let Some(h) = &hit {
            response.clone().on_hover_text(stem(h));
            if response.double_clicked() || (response.clicked() && ui.input(|i| i.modifiers.shift)) {
                return Some((h.clone(), true));
            }
            if response.clicked() {
                return Some((h.clone(), false));
            }
        }
        None
    }
}

// ---------------------------------------------------------------- frame

impl Notebook {
    /// Save the settings, which every window shares.
    fn save_prefs(&mut self) {
        self.prefs_gen = store_prefs(&self.prefs);
    }
    /// Take over the update state of a window that closes, like switching vaults does.
    fn adopt_updates(&mut self, from: &mut Notebook) {
        self.last_update_check = from.last_update_check;
        self.update = from.update.take();
        self.update_check = from.update_check.take();
        self.update_job = from.update_job.take();
    }
    /// One frame of this notebook's window.
    fn frame(&mut self, ctx: &egui::Context) {
        // Another window changed the settings.
        let gen = PREFS_GEN.load(Ordering::Relaxed);
        if gen != self.prefs_gen {
            self.prefs = load_json(prefs_file());
            self.prefs_gen = gen;
        }
        // Theme: follow the system unless the user picked one.
        let light = match self.prefs.theme {
            ThemePref::Light => true,
            ThemePref::Dark => false,
            ThemePref::System => ctx.system_theme() == Some(egui::Theme::Light),
        };
        if self.light != Some((light, self.prefs.accent)) {
            apply_theme(ctx, light, self.prefs.accent);
            self.light = Some((light, self.prefs.accent));
        }
        let p = pal();
        if let Err(e) = self.poll(ctx) {
            self.fail(e);
        }
        let busy = self.busy();
        if ctx.input(|i| i.viewport().close_requested()) {
            if busy {
                // Let the running sync finish, then close by itself.
                self.close_after_sync = true;
                self.say("Finishing sync, then closing…");
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose)
            } else if let Err(e) = self.save() {
                self.fail(e);
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose)
            } else {
                self.closing = true;
            }
        }
        self.watch(ctx);
        self.updates(ctx);
        self.ai_bridge(ctx);
        if self.remote_rx.as_ref().is_some_and(|rx| rx.try_iter().count() > 0) && self.sync_state != SyncState::Off && self.on(Plugin::Sync) {
            // Another client changed the server vault: fetch it now, even mid-typing.
            self.sync_wanted = true;
        }
        if !busy {
            // A finished pass has refreshed `files`, so its own downloads don't count here.
            self.outside_changes();
        }
        // Saving and syncing wait while the user is typing or clicking, and happen once
        // they pause. That keeps a pass from running underneath every keystroke.
        let acted = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut | egui::Event::PointerButton { .. } | egui::Event::MouseWheel { .. }
                )
            })
        });
        if acted {
            self.last_input = Instant::now();
        }
        let quiet = self.last_input.elapsed();
        let paused = quiet >= PAUSE;
        let mut wake: Option<Duration> = None;
        let mut soon = |d: Duration| wake = Some(wake.map_or(d, |w| w.min(d)));
        if self.doc.dirty {
            if paused {
                if let Err(e) = self.save() {
                    self.fail(e);
                }
            } else {
                soon(PAUSE - quiet);
            }
        }
        // Files that other programs wrote into the vault: show them, then sync them.
        if let Some(t) = self.fs_changed.filter(|_| !busy) {
            if t.elapsed() >= SETTLE {
                self.fs_changed = None;
                if let Err(e) = self.reread() {
                    self.fail(e);
                }
                if self.sync_state != SyncState::Off {
                    self.sync_wanted = true;
                }
            } else {
                soon(SETTLE - t.elapsed());
            }
        }
        if self.sync_state != SyncState::Off && !busy && self.on(Plugin::Sync) {
            let error = matches!(self.sync_state, SyncState::Error(_));
            let since = self.last_auto_sync.elapsed();
            let every = if error { ERROR_SYNC } else { IDLE_SYNC };
            // One pass when a pause begins, then every few seconds while it lasts.
            let pause_began = self.last_auto_sync < self.last_input + PAUSE;
            let due = self.sync_wanted || (paused && ((pause_began && !error) || since >= every));
            if due {
                if let Err(e) = self.sync(ctx) {
                    self.fail(e);
                }
            } else if paused {
                soon(every.saturating_sub(since));
            } else {
                soon(PAUSE - quiet);
            }
        }
        if let Some(d) = wake {
            ctx.request_repaint_after(d.max(Duration::from_millis(50)));
        }
        // Remember the session whenever it changes.
        let s = self.session();
        if s != self.saved_session {
            save_json(session_file(&self.vault.root), &s);
            self.saved_session = s;
        }
        let mut result: Result<()> = Ok(());
        let mut act: Option<Act> = None;
        let mut want_new: Option<String> = None;
        let mut want_daily = false;
        if !self.on(Plugin::Search) {
            self.query.clear();
        }

        // ---------------- shortcuts
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::N)) {
            shell::open_window(self.vault.root.clone(), true);
        }
        let (k_new, k_open, k_graph, k_close, k_pal, k_save) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::N),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::O),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::G),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::W),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::P) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::K),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::S),
            )
        });
        let k_link = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::L));
        let k_search = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::F));
        // Ctrl+O is the quick switcher when that plugin is on, search otherwise.
        let k_find = k_search || (k_open && !self.on(Plugin::QuickSwitcher));
        if k_open && self.on(Plugin::QuickSwitcher) {
            self.open_palette(PalMode::Notes);
        }
        // Ctrl+Shift+E first: Ctrl+E would take it too.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::E)) {
            self.toggle_reading();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::E)) && !self.doc.name.is_empty() && self.view != View::Graph {
            self.toggle_side_preview();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Backslash)) {
            self.sidebar = !self.sidebar;
        }
        // Alt+Up / Alt+Down: the previous or next note in the file tree.
        let (prev, next) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp), i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown)));
        if prev || next {
            let mut tree = Tree::default();
            for n in self.notes.keys() {
                tree.add(n, n);
            }
            let mut order = Vec::new();
            tree.order("", self.sort, &self.times, &self.closed, &mut order);
            if !order.is_empty() {
                let at = order.iter().position(|n| *n == self.doc.name);
                let to = match (at, next) {
                    (Some(i), true) => (i + 1).min(order.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
                    (None, _) => 0,
                };
                if order[to] != self.doc.name {
                    act = Some(Act::Open(order[to].clone()));
                }
            }
        }
        if k_link && !self.doc.name.is_empty() && self.view == View::Edit {
            let sel = self.last_sel.unwrap_or((0, 0));
            self.copy_anchor_link(ctx, sel, false);
        }
        if self.peek.is_some() && ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.peek = None;
        }
        let (zin, zout, zreset) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Equals) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Plus),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Minus),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num0),
            )
        });
        if zin || zout || zreset {
            let z = if zreset { 1. } else if zin { ctx.zoom_factor() + 0.1 } else { ctx.zoom_factor() - 0.1 };
            ctx.set_zoom_factor(z.clamp(0.7, 2.0));
        }
        if k_pal && self.on(Plugin::CommandPalette) {
            if self.palette && self.pal_mode == PalMode::All {
                self.palette = false;
            } else {
                self.open_palette(PalMode::All);
            }
        }
        if k_new {
            want_new = Some(String::new());
        }
        if k_find && self.on(Plugin::Search) {
            self.sidebar = true;
            self.focus_search = true
        }
        if k_graph && self.on(Plugin::Graph) {
            self.view = if self.view == View::Graph { View::Edit } else { View::Graph }
        }
        if k_save {
            result = self.save_and_sync(ctx)
        }
        if k_close && !self.doc.name.is_empty() {
            let tab = self.doc.name.clone();
            result = self.close_tab(&tab);
        }

        // ---------------- title bar (Windows: the window has no system title bar)
        if titlebar::ON {
            self.title_bar(ctx);
        }

        // ---------------- sidebar
        self.tour_rects[1] = None;
        if self.sidebar {
            let side = egui::SidePanel::left("vault")
                .default_width(250.)
                .width_range(180.0..=480.)
                .frame(egui::Frame::new().fill(p.side).stroke(egui::Stroke::new(1.0_f32, p.line)).inner_margin(egui::Margin { left: 8, right: 8, top: 10, bottom: 8 }))
                .show(ctx, |ui| {
                    // Long names are truncated so the panel never resizes itself.
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    // Floating scroll bars overlay the list instead of adding width to it.
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
                    ui.horizontal(|ui| {
                        ui.set_min_height(TAB_H);
                        if primary(ui, "+ New note").on_hover_text("Ctrl+N").clicked() {
                            want_new = Some(String::new());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ib(ui, "collapse", "Collapse all folders", false).clicked() {
                                self.collapse = true
                            }
                            let sort_id = ui.make_persistent_id("sort-menu");
                            let r = ib(ui, "sort", &format!("Sort: {}", self.sort.label()), self.sort != SortMode::NameAsc);
                            if r.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(sort_id));
                            }
                            egui::popup_below_widget(ui, sort_id, &r, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                                ui.set_min_width(210.);
                                ui.label(muted("Sort notes by"));
                                for m in SortMode::ALL {
                                    if ui.selectable_label(self.sort == m, m.label()).clicked() {
                                        self.sort = m;
                                    }
                                }
                            });
                            if ib(ui, "folder", "New folder", self.new_folder.is_some()).clicked() {
                                self.new_folder = Some(String::new());
                                self.folder_err = None;
                            }
                        });
                    });
                    ui.add_space(6.);
                    if let Some(mut name) = self.new_folder.take() {
                        let mut keep = true;
                        ui.add_space(4.);
                        ui.label(muted("New folder name"));
                        ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let create = ui.button("Create").clicked();
                            let r = ui.add(egui::TextEdit::singleline(&mut name).id(egui::Id::new("new-folder")).hint_text(muted("e.g. Recipes")).desired_width(ui.available_width()));
                            if name.is_empty() && !r.has_focus() && self.folder_err.is_none() {
                                r.request_focus();
                            }
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                keep = false;
                            }
                            if create || enter {
                                let n = name.trim().trim_matches('/');
                                if n.is_empty() {
                                    self.folder_err = Some("Type a folder name first.".into());
                                } else {
                                    match target(&self.vault.root, n).and_then(|d| fs::create_dir_all(&d).map_err(Into::into)) {
                                        Ok(()) => {
                                            self.folders.insert(format!("{n}/"));
                                            self.closed.remove(&format!("{n}/"));
                                            self.say(format!("Created folder {n}. Right-click it to add a note."));
                                            keep = false;
                                        }
                                        Err(e) => self.folder_err = Some(friendly(&e)),
                                    }
                                }
                            }
                        }));
                        if let Some(e) = &self.folder_err {
                            ui.label(egui::RichText::new(e).color(p.red).small());
                        }
                        if ui.small_button("Cancel").clicked() {
                            keep = false;
                        }
                        if keep {
                            self.new_folder = Some(name);
                        }
                    }
                    ui.add_space(4.);
                    let collapse_now = std::mem::take(&mut self.collapse);
                    let q = self.query.to_lowercase();
                    // Files, Search, Tags and Bookmarks tabs (in the bottom bar), so the mode is
                    // always visible. Asking for
                    // search (Ctrl+O, the ribbon, a command) or a query (a tag) opens Search.
                    if (self.focus_search || !q.is_empty()) && self.side_tab != 2 {
                        self.side_tab = 1;
                    }
                    // Only the tabs whose plugins are on.
                    let mut opts: Vec<(u8, &str, &str)> = Vec::new();
                    for (id, plugin, icon, label) in [(0, Plugin::Files, "files", "Files"), (1, Plugin::Search, "search", "Search"), (2, Plugin::TagsView, "tag", "Tags"), (3, Plugin::Bookmarks, "star", "Bookmarks")] {
                        if self.on(plugin) {
                            opts.push((id, icon, label));
                        }
                    }
                    if !opts.iter().any(|o| o.0 == self.side_tab) {
                        self.side_tab = opts.first().map_or(0, |o| o.0);
                    }
                    ui.add_space(2.);
                    // The search field belongs to the Search tab: it shows only there.
                    // Laid out right to left so the clear button takes its space first and
                    // the field fills the rest; sizing the field from a guessed button
                    // width made the panel grow a little every frame.
                    let search_on = self.on(Plugin::Search);
                    let search_hint = if self.on(Plugin::QuickSwitcher) { "Search notes   Ctrl+Shift+F" } else { "Search notes   Ctrl+O" };
                    if search_on && self.side_tab == 1 { ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.query.is_empty() && ui.add(egui::Button::new(muted("×")).frame(false)).on_hover_text("Clear search").clicked() {
                            self.query.clear();
                        }
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.query)
                                .id(egui::Id::new("search"))
                                .hint_text(muted(search_hint))
                                .margin(egui::Margin::symmetric(8, 5))
                                .desired_width(ui.available_width()),
                        );
                        if std::mem::take(&mut self.focus_search) {
                            r.request_focus()
                        }
                        if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            // Escape closes search: back to the file list and the note.
                            self.query.clear();
                            self.side_tab = 0;
                            self.focus_editor = true;
                        } else if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let q = self.query.to_lowercase();
                            if let Some(n) = self.notes.iter().find(|(n, t)| !q.is_empty() && (n.to_lowercase().contains(&q) || t.to_lowercase().contains(&q))) {
                                act = Some(Act::Open(n.0.clone()))
                            }
                        }
                    })); }
                    if self.side_tab == 1 {
                        ui.add_space(4.);
                    }
                    let q = self.query.to_lowercase();
                    // The bottom bar sits below the line where the status bar starts.
                    let bottom = ui.max_rect().bottom() + 8.;
                    let line_y = self.status_top.filter(|y| *y < bottom - 20. && *y > ui.max_rect().top()).unwrap_or(bottom - 34.);
                    let list_h = (line_y - 4. - ui.cursor().top()).max(80.);
                    egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(list_h).show(ui, |ui| {
                        if opts.is_empty() {
                            ui.add_space(8.);
                            ui.label(muted("Files, Search, Tags and Bookmarks are off. Turn them on in Settings › Core plugins."));
                            return;
                        }
                        if self.side_tab == 3 {
                            let marks: Vec<String> = self.bookmarks.iter().filter(|b| self.notes.contains_key(*b) || **b == self.doc.name).cloned().collect();
                            if marks.is_empty() {
                                ui.add_space(8.);
                                ui.label(muted("No bookmarks yet. Click the star at the top of a note to add it here."));
                            }
                            let mut drop: Option<String> = None;
                            for b in marks {
                                let r = nav_row(ui, b == self.doc.name, leaf(&b)).on_hover_text(stem(&b));
                                if r.clicked() {
                                    act = Some(Act::Open(b.clone()));
                                }
                                r.context_menu(|ui| {
                                    if ui.button("Remove bookmark").clicked() {
                                        drop = Some(b.clone());
                                        ui.close_menu();
                                    }
                                });
                            }
                            if let Some(b) = drop {
                                self.bookmarks.retain(|x| *x != b);
                            }
                            return;
                        }
                        if self.side_tab == 2 {
                            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                            for t in self.notes.values() {
                                for tag in tags(t) {
                                    *counts.entry(tag).or_default() += 1;
                                }
                            }
                            if counts.is_empty() {
                                ui.add_space(8.);
                                ui.label(muted("No tags yet. Write #idea or #work in a note to tag it."));
                            }
                            for (tag, n) in counts {
                                ui.horizontal(|ui| {
                                    if ui.selectable_label(self.query == tag, egui::RichText::new(&tag).color(p.accent)).clicked() {
                                        self.query = tag.clone();
                                        self.side_tab = 1;
                                    }
                                    ui.label(muted(n.to_string()).small());
                                });
                            }
                            return;
                        }
                        if q.is_empty() && self.side_tab != 0 {
                            ui.add_space(8.);
                            ui.label(muted("Type to search all notes. Esc closes search."));
                            return;
                        }
                        if q.is_empty() {
                            let mut tree = Tree::default();
                            for n in self.notes.keys() {
                                tree.add(n, n);
                            }
                            for d in &self.folders {
                                tree.add_dir(d);
                            }
                            if !self.doc.name.is_empty() && !self.notes.contains_key(&self.doc.name) {
                                tree.add(&self.doc.name, &self.doc.name);
                            }
                            if self.notes.is_empty() && self.doc.name.is_empty() {
                                ui.add_space(12.);
                                ui.label(muted("No notes yet."));
                                ui.label(muted("Press + New note to write your first one."));
                            }
                            let mut all = std::collections::BTreeSet::new();
                            tree.folders("", &mut all);
                            if collapse_now {
                                self.closed = all;
                            } else if !all.is_empty() {
                                // Forget folders that no longer exist.
                                self.closed.retain(|f| all.contains(f));
                            }
                            tree.show(ui, "", &self.doc.name, &mut act, self.sort, &self.times, &mut self.closed);
                            tree_drop_zone(ui, &mut act);
                            return;
                        }
                        let mut hits = 0;
                        let mut ordered: Vec<_> = self.notes.iter().map(|e| (e, self.times.get(e.0).and_then(|t| self.sort.time(t)))).collect();
                        self.sort.arrange(&mut ordered);
                        for ((n, t), _) in ordered {
                            let title_hit = n.to_lowercase().contains(&q);
                            let line = t.lines().find(|l| l.to_lowercase().contains(&q));
                            if !title_hit && line.is_none() {
                                continue;
                            }
                            hits += 1;
                            let r = ui.selectable_label(*n == self.doc.name, egui::RichText::new(leaf(n)).strong().color(p.text));
                            let r = r.on_hover_text(stem(n));
                            if r.clicked() {
                                act = Some(Act::Open(n.clone()))
                            }
                            let folder = folder_of(n);
                            if !folder.is_empty() {
                                ui.label(egui::RichText::new(folder.trim_end_matches('/')).small().color(p.muted));
                            }
                            if let Some(l) = line {
                                let l = l.trim();
                                let low = l.to_lowercase();
                                let mut job = egui::text::LayoutJob::default();
                                let fmt = egui::TextFormat { font_id: egui::FontId::proportional(12.), color: p.muted, ..Default::default() };
                                let hl = egui::TextFormat { color: p.accent, ..fmt.clone() };
                                // Start the snippet at a word boundary a little before the hit.
                                let at = low.find(&q).unwrap_or(0);
                                let start = if low.len() == l.len() && at > 24 {
                                    let from = (0..=at - 24).rev().find(|i| l.is_char_boundary(*i)).unwrap_or(0);
                                    l[from..at].find(' ').map(|s| from + s + 1).unwrap_or(from)
                                } else {
                                    0
                                };
                                let seg = &l[start..];
                                let lowseg = seg.to_lowercase();
                                let lead = if start > 0 { "…" } else { "" };
                                match lowseg.find(&q).filter(|_| lowseg.len() == seg.len()) {
                                    Some(i) => {
                                        let end = i + q.len();
                                        job.append(&format!("{lead}{}", &seg[..i]), 0., fmt.clone());
                                        job.append(&seg[i..end], 0., hl);
                                        job.append(&seg[end..], 0., fmt);
                                    }
                                    None => job.append(&format!("{lead}{seg}"), 0., fmt),
                                }
                                // Indent with real space: a leading_space on the job is not
                                // counted by truncation and widened the panel every frame.
                                ui.horizontal(|ui| {
                                    ui.add_space(8.);
                                    ui.label(job);
                                });
                            }
                            ui.add_space(5.);
                        }
                        if hits == 0 {
                            ui.add_space(8.);
                            ui.label(muted(format!("Nothing matches \"{}\".", self.query)));
                            if ui.button(format!("Create note \"{}\"", self.query.trim())).clicked() {
                                act = Some(Act::Open(note_name(self.query.trim())));
                                self.query.clear();
                            }
                        }
                    });
                    // Bottom bar, icons only: the sidebar tabs on the left, Today, Graph and
                    // Commands on the right. Its top line continues the status bar's.
                    let outer = ui.max_rect().expand(8.);
                    ui.painter().hline(outer.x_range(), line_y, ui.visuals().widgets.noninteractive.bg_stroke);
                    let bar_rect = Rect::from_min_max(Pos2::new(ui.max_rect().left(), line_y + 1.), Pos2::new(ui.max_rect().right(), bottom));
                    let tools = [Plugin::DailyNotes, Plugin::Graph, Plugin::CommandPalette].iter().filter(|&&pl| self.on(pl)).count();
                    let tabs = if opts.len() > 1 { opts.len() } else { 0 };
                    let gap = 2.;
                    let n = (tabs + tools).max(1) as f32;
                    // Narrow sidebars shrink the buttons instead of cutting them off.
                    let w = ((bar_rect.width() - 8. - gap * (n - 1.)) / n).floor().clamp(18., 30.);
                    let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    bar_ui.set_clip_rect(outer);
                    bar_ui.spacing_mut().item_spacing.x = gap;
                    let mut picked = None;
                    if tabs > 0 {
                        for (id, icon, label) in &opts {
                            if ib_w(&mut bar_ui, icon, label, self.side_tab == *id, w).clicked() && self.side_tab != *id {
                                picked = Some(*id);
                            }
                        }
                    }
                    bar_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Right to left: the last one is drawn first.
                        if self.on(Plugin::CommandPalette) && ib_w(ui, "pal", "Commands: find a note or run any command (Ctrl+K)", self.palette, w).clicked() {
                            if self.palette {
                                self.palette = false;
                            } else {
                                self.open_palette(PalMode::All);
                            }
                        }
                        let graph = self.view == View::Graph;
                        if self.on(Plugin::Graph) && ib_w(ui, "graph", "Graph of all notes (Ctrl+G)", graph, w).clicked() {
                            self.view = if graph { View::Edit } else { View::Graph };
                        }
                        if self.on(Plugin::DailyNotes) && ib_w(ui, "today", "Today's daily note", false, w).clicked() {
                            want_daily = true;
                        }
                    });
                    if let Some(id) = picked {
                        self.side_tab = id;
                        match id {
                            0 | 3 => self.query.clear(),
                            1 => self.focus_search = true,
                            _ => {}
                        }
                        ui.ctx().request_repaint();
                    }
                    self.tour_rects[0] = Some(bar_rect);
                });
            self.tour_rects[1] = Some(side.response.rect);
        }

        // ---------------- linked-from panel
        // Finding backlinks reads every note, so it only runs while the plugin is on.
        let backlinks = if self.doc.name.is_empty() || !self.on(Plugin::Backlinks) { Vec::new() } else { self.backlinks_of(&self.doc.name) };
        if let Some(pk) = self.peek.clone() {
            let shift = ctx.input(|i| i.modifiers.shift);
            egui::SidePanel::right("peek")
                .default_width(380.)
                .width_range(260.0..=720.)
                .frame(egui::Frame::new().fill(p.side).stroke(egui::Stroke::new(1.0_f32, p.line)).inner_margin(egui::Margin::symmetric(14, 10)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(TAB_H);
                        if !pk.back.is_empty() && ib(ui, "back", "Back", false).clicked() {
                            if let Some(pk) = self.peek.as_mut() {
                                if let Some((n, a)) = pk.back.pop() {
                                    pk.note = n;
                                    pk.anchor = a;
                                }
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ib(ui, "close", "Close preview (Esc)", false).clicked() {
                                self.peek = None;
                            }
                            if primary(ui, "Open").on_hover_text("Open in the editor. Shift+click a link to open it directly.").clicked() {
                                act = Some(Act::Jump(pk.note.clone(), pk.anchor.clone()));
                            }
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.label(egui::RichText::new(leaf(&pk.note)).size(17.).family(egui::FontFamily::Name("bold".into())).color(p.text)).on_hover_text(stem(&pk.note));
                            });
                        });
                    });
                    ui.add_space(6.);
                    let f = folder_of(&pk.note);
                    if !f.is_empty() {
                        ui.label(egui::RichText::new(f.trim_end_matches('/').replace('/', " › ")).small().color(p.muted));
                        ui.add_space(4.);
                    }
                    let text = if pk.note == self.doc.name { Some(self.doc.text.clone()) } else { self.notes.get(&pk.note).cloned() };
                    let Some(text) = text else {
                        ui.add_space(8.);
                        ui.label(muted(format!("\"{}\" doesn't exist yet.", leaf(&pk.note))));
                        if ui.button("Create it").clicked() {
                            act = Some(Act::Jump(pk.note.clone(), None));
                        }
                        return;
                    };
                    let targets = unique_raw_links(&text);
                    for t in &targets {
                        self.peek_cache.add_link_hook(format!("emerald:{t}"));
                    }
                    egui::ScrollArea::vertical().id_salt(("peek", &pk.note)).auto_shrink([false, false]).show(ui, |ui| {
                        reading_style(ui);
                        if let Some(a) = &pk.anchor {
                            match anchor_excerpt(&text, a) {
                                Some(ex) => {
                                    egui::Frame::new()
                                        .fill(p.bg)
                                        .stroke(egui::Stroke::new(1.0_f32, p.accent))
                                        .corner_radius(8)
                                        .inner_margin(egui::Margin::symmetric(12, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(egui::RichText::new("Linked passage").small().color(p.accent));
                                            ui.push_id("peek-excerpt", |ui| {
                                                show_markdown(ui, &mut self.peek_cache, &wiki_to_md(&strip_block_ids(&ex)), false);
                                            });
                                        });
                                    ui.add_space(10.);
                                    ui.label(egui::RichText::new("Whole note").small().color(p.muted));
                                }
                                None => {
                                    ui.label(egui::RichText::new(format!("Couldn't find \"{a}\" in this note.")).small().color(p.amber));
                                }
                            }
                        }
                        ui.push_id("peek-note", |ui| {
                            show_markdown(ui, &mut self.peek_cache, &wiki_to_md(&strip_block_ids(&text)), false);
                        });
                    });
                    for t in targets {
                        if self.peek_cache.get_link_hook(&format!("emerald:{t}")) == Some(true) {
                            act = Some(match self.link_act(&pk.note, &t, shift) {
                                // Inside the preview, a link to the open note previews it too.
                                Act::Jump(n, a) if !shift && n == self.doc.name && pk.note != self.doc.name => Act::Peek(n, a),
                                other => other,
                            });
                        }
                    }
                });
        } else if self.context_visible(&backlinks) {
            let mut close_panel = false;
            egui::SidePanel::right("context")
                .default_width(260.)
                .width_range(200.0..=420.)
                .frame(egui::Frame::new().fill(p.side).stroke(egui::Stroke::new(1.0_f32, p.line)).inner_margin(egui::Margin::symmetric(12, 10)))
                .show(ctx, |ui| {
                    let opts = self.context_tabs(backlinks.len());
                    if !opts.iter().any(|o| o.0 == self.ctx_tab) {
                        self.ctx_tab = opts.first().map_or(0, |o| o.0);
                    }
                    ui.horizontal(|ui| {
                        ui.set_min_height(TAB_H);
                        let opts: Vec<(u8, &str)> = opts.iter().map(|(i, l)| (*i, l.as_str())).collect();
                        let w = ui.available_width() - 34.;
                        ui.allocate_ui(Vec2::new(w, 28.), |ui| segmented_fill(ui, &mut self.ctx_tab, &opts));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ib(ui, "close", "Hide this panel", false).clicked() {
                                close_panel = true;
                            }
                        });
                    });
                    ui.add_space(8.);
                    // Like the sidebar: the list stops at the line where the status bar starts,
                    // and that line runs on under this panel.
                    let bottom = ui.max_rect().bottom() + 10.;
                    let line_y = self.status_top.filter(|y| *y < bottom - 20. && *y > ui.max_rect().top()).unwrap_or(bottom - 34.);
                    ui.painter().hline(egui::Rangef::new(ui.max_rect().left() - 12., ui.max_rect().right() + 12.), line_y, ui.visuals().widgets.noninteractive.bg_stroke);
                    let list_h = (line_y - 4. - ui.cursor().top()).max(80.);
                    egui::ScrollArea::vertical().id_salt("context").auto_shrink([false, false]).max_height(list_h).show(ui, |ui| match self.ctx_tab {
                        1 => self.outline_tab(ui, &mut act),
                        2 => self.local_graph(ui, &backlinks, &mut act),
                        3 => self.footnotes_tab(ui),
                        4 => self.properties_tab(ui),
                        _ => self.links_tab(ui, &backlinks, &mut act),
                    });
                });
            if close_panel {
                self.hide_links = true;
            }
        }
        // ---------------- status bar
        let status_bar = egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::new().fill(p.ribbon).inner_margin(egui::Margin::symmetric(10, 3)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ib(ui, "set", "Settings", self.settings.is_some()).clicked() {
                        self.settings = if self.settings.is_some() { None } else { Some(Section::Appearance) };
                    }
                    let vname = self.vault.root.file_name().map_or(String::new(), |n| n.to_string_lossy().into());
                    let vaults: Vec<PathBuf> = self.prefs.recent.iter().skip(1).cloned().collect();
                    ui.menu_button(egui::RichText::new(format!("{vname} ⌄")).family(egui::FontFamily::Name("bold".into())).size(13.), |ui| {
                        ui.set_min_width(280.);
                        if vault_row(ui, &self.vault.root, true).on_hover_text("Right-click to open it in another window too").secondary_clicked() {
                            shell::open_window(self.vault.root.clone(), true);
                            ui.close_menu();
                        }
                        for v in vaults.iter().filter(|v| v.is_dir()).take(6) {
                            let r = vault_row(ui, v, false).on_hover_text("Click to switch, right-click to open in a new window");
                            if r.clicked() {
                                let v = v.clone();
                                self.go_to(v);
                                ui.close_menu();
                            }
                            if r.secondary_clicked() {
                                shell::open_window(v.clone(), true);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button("Manage vaults…").clicked() {
                            self.settings = Some(Section::Vaults);
                            ui.close_menu();
                        }
                        if ui.button("Open a vault in a new window…").clicked() {
                            self.new_window();
                            ui.close_menu();
                        }
                        if ui.button("Reveal vault folder").clicked() {
                            reveal(&self.vault.root);
                            ui.close_menu();
                        }
                        if ui.button("Trash…").clicked() {
                            self.trash = true;
                            ui.close_menu();
                        }
                    })
                    .response
                    .on_hover_text("Switch vault");
                    ui.label(egui::RichText::new(plural(self.notes.len(), "note")).size(13.).color(p.muted));
                    let fresh = self.status_err || self.status_at.elapsed() < Duration::from_secs(6);
                    if !self.status.is_empty() && fresh {
                        let c = if self.status_err { p.red } else { p.muted };
                        ui.label(egui::RichText::new(format!("· {}", self.status)).size(13.).color(c));
                        if !self.status_err {
                            ctx.request_repaint_after(Duration::from_secs(6));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let nconf = self.conflicts().len();
                        let offered = self.update.as_ref().filter(|u| self.prefs.skip_version.as_deref() != Some(u.version.as_str()));
                        if let Some((v, older)) = offered.map(|u| (u.version.clone(), u.older)) {
                            let (text, colour, tip) = if older {
                                (format!("⬇ {v} available"), p.amber, "An older version, from the update channel you switched to")
                            } else {
                                (format!("⬆ Update to {v}"), p.accent, "A newer version of Emerald is available")
                            };
                            if ui.add(egui::Button::new(egui::RichText::new(text).size(12.5).color(colour)).frame(false)).on_hover_text(tip).clicked() {
                                self.update_prompt = true;
                            }
                        }
                        let sync_on = self.on(Plugin::Sync);
                        let (txt, col, tip) = match &self.sync_state {
                            _ if !sync_on => ("Sync off".to_owned(), p.muted, "The Sync plugin is off. Click to turn it on in Settings › Sync".to_owned()),
                            // A conflict needs a decision, so it replaces the reassuring green.
                            _ if nconf > 0 => (format!("⚠ {}: review", plural(nconf, "conflict")), p.amber, "Both sides edited the same note. Click to compare and choose.".to_owned()),
                            SyncState::Off => ("Sync off".to_owned(), p.muted, "Click to set up sync".to_owned()),
                            SyncState::Syncing => ("⟳ Syncing…".to_owned(), p.muted, "Syncing with the server".to_owned()),
                            SyncState::Idle => {
                                let txt = match self.last_sync {
                                    Some(t) => format!("● Synced {}", ago(t)),
                                    None => "● Sync on".to_owned(),
                                };
                                (txt, p.accent, "Click for sync details".to_owned())
                            }
                            SyncState::Error(e) => ("● Sync error".to_owned(), p.red, format!("{e}\nClick for details")),
                        };
                        let r = ui.add(egui::Button::new(egui::RichText::new(txt).size(12.5).color(col)).frame(false)).on_hover_text(tip);
                        if r.clicked() {
                            // One conflict opens straight into the comparison.
                            match self.conflicts().as_slice() {
                                _ if !sync_on => self.settings = Some(Section::Sync),
                                [one] => self.compare = Some(one.clone()),
                                _ => self.settings = Some(Section::Sync),
                            }
                        }
                        if self.sync_state == SyncState::Idle && self.last_sync.is_some() {
                            ctx.request_repaint_after(Duration::from_secs(10));
                        }
                        if self.on(Plugin::WordCount) && !self.doc.name.is_empty() {
                            let (w, c) = plugins::word_count(strip_front_matter(&self.doc.text));
                            ui.label(egui::RichText::new(format!("{} · {}", plural(w, "word"), plural(c, "character"))).size(12.5).color(p.muted));
                        }
                    });
                });
            });
        self.tour_rects[3] = Some(status_bar.response.rect);
        if self.status_top != Some(status_bar.response.rect.top()) {
            self.status_top = Some(status_bar.response.rect.top());
            ctx.request_repaint();
        }

        // ---------------- central
        let central = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(24, 10)))
            .show(ctx, |ui| {
                if self.view == View::Graph {
                    ui.horizontal(|ui| {
                        ui.heading("Graph");
                        ui.add(egui::TextEdit::singleline(&mut self.gfilter).hint_text(muted("Filter notes")).desired_width(160.));
                        ui.add_enabled(!self.doc.name.is_empty(), egui::Checkbox::new(&mut self.glocal, "Only around current note"));
                        ui.checkbox(&mut self.glabels, "Labels");
                        if ui.button("Reset view").clicked() {
                            self.gzoom = 1.;
                            self.gpan = Vec2::ZERO;
                            self.gpos.clear();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close graph").clicked() {
                                self.view = View::Edit
                            }
                        });
                    });
                    ui.label(muted("Click a note to preview it. Shift+click or double-click opens it. Drag to move, scroll to zoom."));
                    if let Some((n, full)) = self.graph(ui) {
                        act = Some(if full { Act::Jump(n, None) } else { Act::Peek(n, None) })
                    }
                    return;
                }
                if let Some(i) = self.slide {
                    if !self.doc.name.is_empty() && self.on(Plugin::Slides) {
                        self.slides_view(ui, i);
                        return;
                    }
                    self.slide = None;
                }
                // Tabs scroll sideways instead of pushing the rest of the window. The open note's
                // tab is filled and marked by an accent bar at its foot.
                let mut close: Option<String> = None;
                let mut active_x: Option<egui::Rangef> = None;
                let tabs_out = egui::ScrollArea::horizontal()
                    .id_salt("tabs")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(2., 0.);
                        let row = ui.horizontal(|ui| {
                            ui.set_min_height(TAB_H);
                            if ib(ui, "side", if self.sidebar { "Hide the sidebar (Ctrl+\\)" } else { "Show the sidebar (Ctrl+\\)" }, false).clicked() {
                                self.sidebar = !self.sidebar;
                            }
                            ui.add_space(4.);
                            for tab in self.tabs.clone() {
                                let mut title = leaf(&tab).to_owned();
                                if title.chars().count() > 22 {
                                    title = title.chars().take(21).collect::<String>() + "…";
                                }
                                if self.doc.dirty && tab == self.doc.name {
                                    title.push_str(" ●")
                                }
                                let active = tab == self.doc.name;
                                let back = ui.painter().add(egui::Shape::Noop);
                                let f = egui::Frame::new()
                                    .inner_margin(egui::Margin { left: 12, right: 6, top: 0, bottom: 0 })
                                    .show(ui, |ui| {
                                        ui.set_min_height(TAB_H);
                                        ui.spacing_mut().item_spacing.x = 6.;
                                        let l = ui.add(egui::Label::new(egui::RichText::new(title).color(if active { p.text } else { p.muted })).selectable(false).sense(egui::Sense::click()));
                                        let l = l.on_hover_text(stem(&tab)).on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if l.clicked() {
                                            act = Some(Act::Open(tab.clone()));
                                        }
                                        if l.middle_clicked() {
                                            close = Some(tab.clone());
                                        }
                                        if ui.add(egui::Button::new(muted("×")).frame(false)).on_hover_text("Close tab (Ctrl+W)").clicked() {
                                            close = Some(tab.clone());
                                        }
                                    });
                                let fill = if active { p.side } else if ui.rect_contains_pointer(f.response.rect) { p.hover } else { Color32::TRANSPARENT };
                                ui.painter().set(back, egui::Shape::rect_filled(f.response.rect, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, fill));
                                if active {
                                    active_x = Some(f.response.rect.x_range());
                                }
                            }
                            ui.add_space(2.);
                            if ui.add(egui::Button::new(egui::RichText::new("+").size(16.).color(p.muted)).frame(false)).on_hover_text("New note (Ctrl+N)").clicked() {
                                want_new = Some(String::new());
                            }
                        });
                        row.response.rect
                    });
                if let Some(t) = close {
                    result = self.close_tab(&t);
                }
                // No line under the tabs, only the open tab's accent bar.
                let clip = tabs_out.inner_rect;
                let y = tabs_out.inner.bottom();
                if let Some(x) = active_x {
                    let x = egui::Rangef::new(x.min.max(clip.left()), x.max.min(clip.right()));
                    if x.max > x.min {
                        ui.painter().rect_filled(Rect::from_x_y_ranges(x, egui::Rangef::new(y - 2., y)), 0., p.accent);
                    }
                }
                ui.add_space(6.);
                if self.doc.name.is_empty() {
                    // The start page: the vault, shortcuts as M3 tonal buttons, and the notes
                    // edited last, like the home screen of the Android app.
                    let mut recent: Vec<(String, SystemTime)> = self.notes.keys().filter_map(|n| Some((n.clone(), self.times.get(n)?.0))).collect();
                    recent.sort_by(|a, b| b.1.cmp(&a.1));
                    recent.truncate(6);
                    let tall = 150. + 40. * 5. + if recent.is_empty() { 0. } else { 40. + 26. * recent.len() as f32 };
                    ui.add_space(((ui.available_height() - tall) * 0.4).max(16.));
                    centered(ui, 380., |ui| {
                        ui.vertical_centered(|ui| {
                            if let Some(t) = logo(ui.ctx()) {
                                ui.add(egui::Image::new(&t).fit_to_exact_size(Vec2::splat(56.)).corner_radius(16));
                            }
                            ui.add_space(6.);
                            let name = self.vault.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            ui.label(egui::RichText::new(name).size(22.).family(egui::FontFamily::Name("bold".into())).color(p.text));
                            ui.label(muted(if self.notes.is_empty() { "Welcome to Emerald. Start with a note.".to_owned() } else { plural(self.notes.len(), "note") }));
                        });
                        ui.add_space(16.);
                        let b = |ui: &mut egui::Ui, i: &str, t: &str, k: &str| {
                            let img = egui::Image::new(svg(i)).tint(pal().on_sel).fit_to_exact_size(Vec2::splat(16.));
                            let btn = egui::Button::image_and_text(img, egui::RichText::new(t).color(pal().on_sel)).shortcut_text(muted(k)).fill(pal().sel).stroke(egui::Stroke::NONE).corner_radius(18.);
                            ui.add_sized([ui.available_width(), 36.], btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                        };
                        ui.spacing_mut().item_spacing.y = 6.;
                        if b(ui, "new", "New note", "Ctrl+N") {
                            want_new = Some(String::new());
                        }
                        if self.on(Plugin::QuickSwitcher) && b(ui, "note", "Open a note", "Ctrl+O") {
                            self.open_palette(PalMode::Notes);
                        }
                        if self.on(Plugin::Search) && b(ui, "search", "Search notes", if self.on(Plugin::QuickSwitcher) { "Ctrl+Shift+F" } else { "Ctrl+O" }) {
                            self.sidebar = true;
                            self.focus_search = true
                        }
                        if self.on(Plugin::DailyNotes) && b(ui, "today", "Today's daily note", "") {
                            want_daily = true;
                        }
                        if self.on(Plugin::Graph) && b(ui, "graph", "Graph view", "Ctrl+G") {
                            self.view = View::Graph
                        }
                        if !recent.is_empty() {
                            ui.add_space(18.);
                            ui.label(egui::RichText::new("Recently edited").color(p.accent).strong());
                            ui.add_space(2.);
                            ui.spacing_mut().item_spacing.y = 2.;
                            for (n, t) in recent {
                                let when = t.elapsed().map(|d| match d.as_secs() {
                                    0..=59 => "just now".to_owned(),
                                    s @ 60..=3599 => format!("{} min ago", s / 60),
                                    s @ 3600..=86_399 => format!("{} h ago", s / 3600),
                                    s => plural((s / 86_400) as usize, "day") + " ago",
                                });
                                let folder = folder_of(&n).trim_end_matches('/');
                                let r = nav_row(ui, false, leaf(&n)).on_hover_text(stem(&n));
                                // Folder and age on the right of the row, in small muted text.
                                let side = [folder, when.as_deref().unwrap_or("")].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
                                ui.painter().text(Pos2::new(r.rect.right() - 10., r.rect.center().y), egui::Align2::RIGHT_CENTER, side, egui::FontId::proportional(11.), p.muted);
                                if r.clicked() {
                                    act = Some(Act::Open(n.clone()));
                                }
                            }
                        }
                    });
                    return;
                }
                let col = if self.prefs.full_width { f32::INFINITY } else { READABLE };
                // Side by side, the header spans both panes, with the same side margins.
                let split = self.view == View::Edit && self.prefs.side_preview;
                let head_col = if split { f32::INFINITY } else { col };
                let head_pad = if split { SPLIT_PAD } else { 0 };
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(head_pad, 0)).show(ui, |ui| centered(ui, head_col, |ui| {
                    // Ask about sync only once someone has a real collection of notes.
                    if self.sync_state == SyncState::Off && !self.banner_off && self.notes.len() >= 10 {
                        ui.horizontal(|ui| {
                            ui.label(muted("Want these notes on another device?"));
                            if ui.link("Set up sync").clicked() {
                                self.settings = Some(Section::Sync)
                            }
                            if ui.add(egui::Button::new(muted("×")).frame(false)).on_hover_text("Don't show again").clicked() {
                                self.banner_off = true;
                                let _ = fs::write(banner_flag(&self.vault.root), "");
                            }
                        });
                    }
                    // Title: the note's own name, with its folder as a breadcrumb.
                    let folder = folder_of(&self.doc.name).to_owned();
                    if !folder.is_empty() {
                        // Indented like the title and the text, which sit inside a 4 px margin.
                        ui.horizontal(|ui| {
                            ui.add_space(4.);
                            ui.label(muted(folder.trim_end_matches('/').replace('/', " › ") + " ›"));
                        });
                    }
                    let current = leaf(&self.doc.name).to_owned();
                    let hovering = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 34.)));
                    let editing = ui.memory(|m| m.has_focus(egui::Id::new("title")));
                    let frame = egui::Frame::new()
                        .stroke(egui::Stroke::new(1.0_f32, if hovering || editing { p.line } else { Color32::TRANSPARENT }))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(4, 0));
                    // The title and the note's buttons share one line: buttons on the right,
                    // the title in the rest, so the title lines up with the text below.
                    let t = ui
                        .horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let more = egui::Button::image(egui::Image::new(svg("more")).tint(p.muted).fit_to_exact_size(Vec2::splat(18.))).frame(false).min_size(Vec2::new(30., 28.));
                                egui::menu::menu_custom_button(ui, more, |ui| {
                                    if ui.button("Rename").clicked() {
                                        self.focus_title = true;
                                        self.select_title = true;
                                        ui.close_menu();
                                    }
                                    if ui.button("Move to folder…").clicked() {
                                        self.move_win = Some((self.doc.name.clone(), folder.trim_end_matches('/').to_owned()));
                                        ui.close_menu();
                                    }
                                    if ui.button("Duplicate").clicked() {
                                        act = Some(Act::Duplicate(self.doc.name.clone()));
                                        ui.close_menu();
                                    }
                                    if self.on(Plugin::Templates) && ui.button("Insert template…").clicked() {
                                        self.open_palette(PalMode::Template);
                                        ui.close_menu();
                                    }
                                    if self.on(Plugin::NoteComposer) {
                                        let sel = self.last_sel.filter(|(a, b)| a != b);
                                        if ui.add_enabled(sel.is_some(), egui::Button::new("Extract selection to new note…")).on_disabled_hover_text("Select some text in the note first").clicked() {
                                            self.extract = sel.map(|s| (String::new(), s));
                                            ui.close_menu();
                                        }
                                        if ui.button("Merge into another note…").clicked() {
                                            self.open_palette(PalMode::Merge);
                                            ui.close_menu();
                                        }
                                    }
                                    if self.on(Plugin::Slides) && ui.button("Present as slides").on_hover_text("Separate slides with a line holding only ---").clicked() {
                                        self.slide = Some(0);
                                        ui.close_menu();
                                    }
                                    if self.on(Plugin::FileRecovery) && ui.button("Recover an earlier version…").clicked() {
                                        self.open_recovery();
                                        ui.close_menu();
                                    }
                                    if ui.button(if self.view == View::Preview { "Edit" } else { "Reading view" }).on_hover_text("Rendered, read-only view of the note").clicked() {
                                        self.view = if self.view == View::Preview { View::Edit } else { View::Preview };
                                        ui.close_menu();
                                    }
                                    if ui.button("Save now").on_hover_text("Save and sync now. Notes also save and sync when you pause for a few seconds").clicked() {
                                        result = self.save_and_sync(ctx);
                                        ui.close_menu();
                                    }
                                    if ui.button("Reload from disk").on_hover_text("Discard this editor buffer and read the file again").clicked() {
                                        result = self.load(self.doc.name.clone());
                                        ui.close_menu();
                                    }
                                    if ui.button("Reveal in file manager").clicked() {
                                        act = Some(Act::Reveal(self.doc.name.clone()));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button(egui::RichText::new("Move to Trash").color(p.red)).clicked() {
                                        self.confirm_delete = Some(self.doc.name.clone());
                                        ui.close_menu();
                                    }
                                });
                                let reading = self.view == View::Preview;
                                if ib(ui, "read", if reading { "Back to editing (Ctrl+Shift+E)" } else { "Reading view: only the rendered note (Ctrl+Shift+E)" }, reading).clicked() {
                                    self.toggle_reading();
                                }
                                if !reading && ib(ui, "split", "Preview beside the editor (Ctrl+E)", self.prefs.side_preview).clicked() {
                                    self.toggle_side_preview();
                                }
                                if self.on(Plugin::Bookmarks) {
                                    let marked = self.bookmarks.contains(&self.doc.name);
                                    if ib(ui, if marked { "starred" } else { "star" }, if marked { "Remove bookmark" } else { "Bookmark this note" }, marked).clicked() {
                                        let n = self.doc.name.clone();
                                        self.toggle_bookmark(&n);
                                    }
                                }
                                if self.hide_links && !self.context_tabs(backlinks.len()).is_empty() && ui.button(if self.on(Plugin::Backlinks) { format!("Links {} · Outline", backlinks.len()) } else { "Side panel".to_owned() }).on_hover_text("Show the side panel with links, outline and a local graph").clicked() {
                                    self.hide_links = false;
                                }
                                if self.view == View::Preview && ui.button("✎ Back to editing").on_hover_text("You're in reading view").clicked() {
                                    self.view = View::Edit;
                                }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| frame
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let hint = if editing { "Enter to rename" } else if hovering && !self.busy() { "click to rename" } else { "" };
                                    ui.add_sized([110., 20.], egui::Label::new(muted(hint)));
                                    egui::TextEdit::singleline(&mut self.title)
                                        .id(egui::Id::new("title"))
                                        .font(egui::FontId::new(22., egui::FontFamily::Name("bold".into())))
                                        .margin(egui::Margin::ZERO)
                                        .frame(false)
                                        .desired_width(ui.available_width())
                                        .show(ui)
                                })
                                .inner
                            })
                            .inner
                        })
                        .inner).inner
                            })
                            .inner
                        })
                        .inner;
                    ui.add_space(6.);
                    self.tour_rects[2] = Some(t.response.rect.expand(4.));
                    let t_resp = t.response.clone().on_hover_text("Click to rename this note");
                    if std::mem::take(&mut self.focus_title) {
                        t_resp.request_focus();
                    }
                    if std::mem::take(&mut self.select_title) {
                        let mut st = t.state.clone();
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(self.title.chars().count()))));
                        st.store(ui.ctx(), t_resp.id);
                    }
                    if t_resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.title = current.clone();
                        ui.memory_mut(|m| m.surrender_focus(t_resp.id));
                    } else if t_resp.lost_focus() {
                        let typed = self.title.trim().to_owned();
                        if typed.is_empty() {
                            self.title = current.clone();
                        } else if typed != current {
                            // A name with a slash is a full path; otherwise keep the folder.
                            let to = if typed.contains('/') { typed } else { format!("{folder}{typed}") };
                            if let Err(e) = self.rename_to(to) {
                                result = Err(e);
                                self.title = current.clone();
                            }
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            self.focus_editor = true;
                        }
                    }
                    // Outgoing links, by note name, once each, unless the side panel lists them.
                    let outgoing = if !self.on(Plugin::OutgoingLinks) || self.context_visible(&backlinks) || self.peek.is_some() { Vec::new() } else { unique_raw_links(&self.doc.text) };
                    if !outgoing.is_empty() {
                        let shift = ui.input(|i| i.modifiers.shift);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(muted("Links:"));
                            for raw in outgoing {
                                if let Some(file) = attachment(&raw) {
                                    if ui.link(format!("📎 {}", leaf_file(file))).on_hover_text("Open the file").clicked() {
                                        act = Some(self.link_act(&self.doc.name, &raw, shift));
                                    }
                                    continue;
                                }
                                let (note, anchor) = split_target(&raw);
                                let n = note.map_or_else(|| self.doc.name.clone(), |n| self.resolve(&self.doc.name, &n));
                                let exists = self.notes.contains_key(&n) || n == self.doc.name;
                                let label = target_label(&n, anchor.as_deref());
                                let text = if exists { egui::RichText::new(label) } else { egui::RichText::new(format!("{label} (new)")).color(p.muted) };
                                let tip = if exists { format!("{}\nClick to preview, Shift+click to open", stem(&n)) } else { format!("{} doesn't exist yet. Click to create it.", stem(&n)) };
                                if ui.link(text).on_hover_text(tip).clicked() {
                                    act = Some(self.link_act(&self.doc.name, &raw, shift))
                                }
                            }
                        });
                    }
                }));
                ui.add_space(4.);
                if split {
                    // Markdown on the left, the rendered note on the right: two equal panes with
                    // the same margins, a divider between them, each scrolling on its own.
                    let area = ui.available_rect_before_wrap();
                    let mid = area.center().x.round();
                    let pad = SPLIT_PAD as f32;
                    let top = area.top() + 2.;
                    ui.painter().vline(mid, area.top()..=area.bottom(), egui::Stroke::new(1.0_f32, p.line));
                    let panes = [
                        ("Markdown", "split-editor", Rect::from_min_max(Pos2::new(area.left() + pad, top), Pos2::new(mid - pad, area.bottom()))),
                        ("Preview", "split-preview", Rect::from_min_max(Pos2::new(mid + pad, top), Pos2::new(area.right() - pad, area.bottom()))),
                    ];
                    for (i, (label, id, rect)) in panes.into_iter().enumerate() {
                        if rect.width() < 40. {
                            continue;
                        }
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
                            ui.label(egui::RichText::new(label).size(11.).color(p.muted));
                            ui.add_space(6.);
                            egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
                                centered(ui, col, |ui| {
                                    let a = if i == 0 { self.editor(ui) } else { self.rendered(ui) };
                                    if a.is_some() {
                                        act = a;
                                    }
                                })
                            });
                        });
                    }
                    ui.allocate_rect(area, egui::Sense::hover());
                } else {
                    egui::ScrollArea::vertical().id_salt("document").show(ui, |ui| centered(ui, col, |ui| {
                        let a = if self.view == View::Edit { self.editor(ui) } else { self.rendered(ui) };
                        if a.is_some() {
                            act = a;
                        }
                    }));
                }
            });
        if self.doc.name.is_empty() {
            self.tour_rects[2] = Some(central.response.rect.shrink(40.));
        }

        // ---------------- deferred actions
        if let Some(folder) = want_new {
            if let Err(e) = self.new_note(&folder) {
                result = Err(e);
            }
        }
        if want_daily {
            if let Err(e) = self.open_daily() {
                result = Err(e);
            }
        }
        // Without Page preview, a link opens its note instead of previewing it.
        let act = match act {
            Some(Act::Peek(n, a)) if !self.on(Plugin::PagePreview) => Some(Act::Jump(n, a)),
            a => a,
        };
        if let Some(a) = act {
            let r = match a {
                Act::Open(n) => self.open(n),
                Act::Peek(n, a) => {
                    self.peek_at(n, a);
                    Ok(())
                }
                Act::Jump(n, a) => {
                    let opened = if n == self.doc.name { Ok(()) } else { self.open(n) };
                    opened.map(|_| {
                        if a.is_some() {
                            self.view = View::Edit;
                        }
                        self.jump = a;
                        self.peek = None;
                    })
                }
                Act::Rename(n) => self.open(n).map(|_| {
                    self.focus_title = true;
                    self.select_title = true;
                    self.focus_editor = false;
                }),
                Act::Move(n) => {
                    self.move_win = Some((n.clone(), folder_of(n.trim_end_matches('/')).trim_end_matches('/').to_owned()));
                    Ok(())
                }
                Act::Duplicate(n) => self.duplicate(&n),
                Act::Delete(n) => {
                    self.confirm_delete = Some(n);
                    Ok(())
                }
                Act::NewIn(f) => self.new_note(&f),
                Act::RenameFolder(f) => {
                    self.folder_rename = Some((f.clone(), f.trim_end_matches('/').to_owned()));
                    Ok(())
                }
                Act::MoveTo(item, folder) => self.move_item(&item, &folder),
                Act::Share(n) => self.start_share(n),
                Act::Reveal(n) => target(&self.vault.root, n.trim_end_matches('/')).map(|p| reveal(&p)),
                Act::CopyPath(n) => target(&self.vault.root, n.trim_end_matches('/')).map(|p| {
                    let p = plain_path(&p).display().to_string();
                    ctx.copy_text(p.clone());
                    self.say(format!("Copied {p}"));
                }),
                Act::OpenFile(n) => match target(&self.vault.root, &n) {
                    Ok(p) if p.is_file() => {
                        open_file(&p);
                        Ok(())
                    }
                    _ => Err(anyhow::anyhow!("\"{n}\" isn't in this vault")),
                },
            };
            if let Err(e) = r {
                result = Err(e);
            }
        }

        // ---------------- windows
        self.palette_window(ctx, &mut result);
        self.settings_window(ctx, &mut result);
        self.prompts(ctx, &mut result, &backlinks);
        self.trash_window(ctx, &mut result);
        self.compare_window(ctx, &mut result);
        self.share_window(ctx, &mut result);
        self.undo_toast(ctx, &mut result);
        self.vault_window(ctx);
        self.update_window(ctx);
        self.remove_vault_window(ctx);
        self.welcome_window(ctx);
        self.setup_window(ctx);
        self.ai_ask_window(ctx);
        self.tour_window(ctx, &mut result);
        self.recovery_window(ctx);
        self.plugin_prompts(ctx, &mut result);
        if self.show_log {
            let (_, close) = dialog(ctx, "log", "Log", 620., true, |ui| {
                egui::ScrollArea::vertical().max_height(360.).stick_to_bottom(true).show(ui, |ui| {
                    if self.log.is_empty() {
                        ui.label(muted("Nothing logged yet."));
                    }
                    for l in &self.log {
                        ui.label(egui::RichText::new(l.as_str()).size(12.));
                    }
                });
            });
            self.show_log = !close;
        }
        if let Err(e) = result {
            self.fail(e);
        }
        hand_over_clickables(ctx);
    }
}

/// Under the file tree while something is dragged: drop here to move it to the top level.
/// Also draws the name of what is dragged beside the pointer.
fn tree_drop_zone(ui: &mut egui::Ui, act: &mut Option<Act>) {
    let ctx = ui.ctx().clone();
    let Some(d) = egui::DragAndDrop::payload::<Dragged>(&ctx) else { return };
    let p = pal();
    if let Some(pos) = ctx.pointer_interact_pos() {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("tree-drag")));
        let name = d.0.trim_end_matches('/').rsplit('/').next().unwrap_or(&d.0).trim_end_matches(".md").to_owned();
        let galley = painter.layout_no_wrap(name, egui::FontId::proportional(13.), p.on_sel);
        let rect = Rect::from_min_size(pos + Vec2::new(14., 10.), galley.size() + Vec2::new(18., 10.));
        painter.rect_filled(rect, 10., p.sel);
        painter.galley(rect.min + Vec2::new(9., 5.), galley, p.on_sel);
    }
    if !can_drop(&d.0, "") {
        return;
    }
    ui.add_space(6.);
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.), egui::Sense::hover());
    let over = r.dnd_hover_payload::<Dragged>().is_some();
    ui.painter().rect_stroke(rect, 10., egui::Stroke::new(1.5_f32, if over { p.accent } else { p.muted }), egui::StrokeKind::Inside);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Drop here for the top level", egui::FontId::proportional(13.), if over { p.accent } else { p.muted });
    if let Some(d) = r.dnd_release_payload::<Dragged>() {
        *act = Some(Act::MoveTo(d.0.clone(), String::new()));
    }
}
/// The "Share link" window of one note.
struct ShareWin {
    note: String,
    state: ShareState,
}
enum ShareState {
    /// Waiting for the server.
    Asking(mpsc::Receiver<Result<String>>, bool),
    /// The server didn't have the note yet: a sync pass runs, then we ask again.
    Syncing,
    Ready(String),
    Stopping(mpsc::Receiver<Result<()>>),
    Failed(String),
}
fn open_link(url: &str) {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener).arg(url).spawn();
}
impl Notebook {
    /// Move a note, or a folder ending in `/`, into `into` (a folder ending in `/`, or `""`
    /// for the top level), on disk. Sync then moves it on the server too.
    fn move_item(&mut self, item: &str, into: &str) -> Result<()> {
        if item.ends_with('/') {
            let name = item.trim_end_matches('/').rsplit('/').next().unwrap_or(item);
            ensure!(!(into.starts_with(item)), "A folder can't go into itself");
            let to = format!("{into}{name}");
            if format!("{to}/") == item {
                return Ok(());
            }
            self.rename_folder(item, &to)?;
            self.say(format!("Moved folder {name} to {}", if into.is_empty() { "the top level" } else { into.trim_end_matches('/') }));
            return Ok(());
        }
        let to = format!("{into}{}", item.rsplit('/').next().unwrap_or(item));
        if to == item {
            return Ok(());
        }
        ensure!(!self.notes.contains_key(&to) && !target(&self.vault.root, &to)?.exists(), "\"{}\" already has a note called \"{}\"", if into.is_empty() { "The top level" } else { into.trim_end_matches('/') }, leaf(item));
        if self.doc.name == item {
            self.rename_to(to.clone())?;
        } else {
            self.save()?;
            let src = target(&self.vault.root, item)?;
            let dst = target(&self.vault.root, &to)?;
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p)?;
            }
            fs::rename(src, dst)?;
            if let Some(t) = self.notes.remove(item) {
                self.notes.insert(to.clone(), t);
            }
            if let Some(t) = self.times.remove(item) {
                self.times.insert(to.clone(), t);
            }
            for t in self.tabs.iter_mut().chain(self.recent.iter_mut()).chain(self.bookmarks.iter_mut()) {
                if t == item {
                    *t = to.clone()
                }
            }
        }
        self.refresh()?;
        self.say(format!("Moved {} to {}", leaf(item), if into.is_empty() { "the top level" } else { into.trim_end_matches('/') }));
        Ok(())
    }
    /// Ask the server for a share link; the window shows how it goes.
    fn start_share(&mut self, note: String) -> Result<()> {
        ensure!(self.on(Plugin::Sync), "Turn on the Sync plugin to share notes (Settings › Core plugins)");
        ensure!(sync::connection(&self.vault).is_some(), "Share links come from your Emerald server. Connect this vault to one first (Settings › Sync)");
        self.save()?;
        let rx = self.ask_share(&note);
        self.share_win = Some(ShareWin { note, state: ShareState::Asking(rx, true) });
        Ok(())
    }
    fn ask_share(&self, note: &str) -> mpsc::Receiver<Result<String>> {
        let (tx, rx) = mpsc::channel();
        let c = sync::connection(&self.vault);
        let note = note.to_owned();
        std::thread::spawn(move || {
            let r = match c {
                Some(c) => sync::share(&c, &note),
                None => Err(anyhow::anyhow!("This vault isn't connected to a server")),
            };
            let _ = tx.send(r);
        });
        rx
    }
    fn share_window(&mut self, ctx: &egui::Context, result: &mut Result<()>) {
        let Some(mut w) = self.share_win.take() else { return };
        let p = pal();
        // Move the state along.
        let next = match &w.state {
            ShareState::Asking(rx, first) => match rx.try_recv() {
                Ok(Ok(link)) => Some(ShareState::Ready(link)),
                // The server doesn't have the note yet: sync once, then ask again.
                Ok(Err(e)) if *first && e.to_string().contains("Sync, then try again") => {
                    if let Err(e) = self.sync(ctx) {
                        *result = Err(e);
                    }
                    Some(ShareState::Syncing)
                }
                Ok(Err(e)) => Some(ShareState::Failed(friendly(&e))),
                Err(_) => None,
            },
            ShareState::Syncing if !self.busy() && !self.sync_wanted => Some(ShareState::Asking(self.ask_share(&w.note), false)),
            ShareState::Stopping(rx) => match rx.try_recv() {
                Ok(Ok(())) => {
                    self.say(format!("Stopped sharing {}", leaf(&w.note)));
                    return;
                }
                Ok(Err(e)) => Some(ShareState::Failed(friendly(&e))),
                Err(_) => None,
            },
            _ => None,
        };
        if let Some(n) = next {
            w.state = n;
        }
        if matches!(w.state, ShareState::Asking(..) | ShareState::Syncing | ShareState::Stopping(_)) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let mut keep = true;
        let mut stop = None;
        let (_, close) = dialog(ctx, "share", "Share link", 480., true, |ui| {
            ui.label(format!("Anyone with the link can read \"{}\" in a web browser, without an account or the app. They can't change it.", leaf(&w.note)));
            ui.add_space(8.);
            match &w.state {
                ShareState::Asking(..) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(muted("Asking your server for a link…"));
                    });
                }
                ShareState::Syncing => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(muted("Syncing the note to your server first…"));
                    });
                }
                ShareState::Stopping(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(muted("Turning the link off…"));
                    });
                }
                ShareState::Failed(e) => {
                    ui.label(egui::RichText::new(e.as_str()).color(p.red));
                }
                ShareState::Ready(link) => {
                    let mut shown = link.clone();
                    ui.add(egui::TextEdit::singleline(&mut shown).desired_width(f32::INFINITY));
                    ui.add_space(4.);
                    let host = link.split("://").nth(1).unwrap_or("").split(['/', ':']).next().unwrap_or("");
                    if matches!(host, "127.0.0.1" | "localhost") || sync::is_home_network(host) {
                        ui.label(egui::RichText::new("Your server is on this computer or your home network, so the link only works there.").small().color(p.muted));
                    }
                    ui.label(egui::RichText::new("The page always shows the version on your server. Moving or renaming the note turns the link off; share it again for a new one.").small().color(p.muted));
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        if primary(ui, "Copy link").clicked() {
                            ui.ctx().copy_text(link.clone());
                            self.say("Link copied");
                        }
                        if ui.button("Open in browser").clicked() {
                            open_link(link);
                        }
                        if ui.button(egui::RichText::new("Stop sharing").color(p.red)).clicked() {
                            stop = link.rsplit('/').next().map(str::to_owned);
                        }
                    });
                }
            }
            ui.add_space(6.);
            if ui.button("Close").clicked() {
                keep = false;
            }
        });
        if let Some(id) = stop {
            let (tx, rx) = mpsc::channel();
            let c = sync::connection(&self.vault);
            std::thread::spawn(move || {
                let _ = tx.send(c.ok_or_else(|| anyhow::anyhow!("This vault isn't connected to a server")).and_then(|c| sync::unshare(&c, &id)));
            });
            w.state = ShareState::Stopping(rx);
        }
        if keep && !close {
            self.share_win = Some(w);
        }
    }
    /// Tell the AI connection which vault and note this window shows, and open the notes
    /// an assistant asked to show.
    fn ai_bridge(&mut self, ctx: &egui::Context) {
        let Some(s) = ai::session() else { return };
        let focused = ctx.input(|i| i.focused);
        let mine = s.vault.lock().unwrap().as_deref() == Some(self.vault.root.as_path());
        if !self.prefs.mcp.as_ref().is_some_and(|m| m.allows(&self.vault.root)) {
            // Not shared: while this window is in front, assistants see no vault at all.
            if focused {
                let name = leaf_of(&self.vault.root);
                if mine || s.denied.lock().unwrap().as_deref() != Some(name.as_str()) {
                    *s.vault.lock().unwrap() = None;
                    *s.open.lock().unwrap() = None;
                    *s.denied.lock().unwrap() = Some(name);
                }
            }
            return;
        }
        if focused || (s.vault.lock().unwrap().is_none() && s.denied.lock().unwrap().is_none()) {
            *s.denied.lock().unwrap() = None;
            if !mine {
                *s.vault.lock().unwrap() = Some(self.vault.root.clone());
                let c = ctx.clone();
                *s.wake.lock().unwrap() = Some(Box::new(move || shell::wake(&c)));
            }
            let open = (!self.doc.name.is_empty()).then(|| self.doc.name.clone());
            let mut slot = s.open.lock().unwrap();
            if *slot != open {
                *slot = open;
            }
        }
        if !mine {
            return;
        }
        let show = std::mem::take(&mut *s.show.lock().unwrap());
        if let Some(n) = show.last() {
            let r = self.refresh().and_then(|_| if self.doc.name == *n { Ok(()) } else { self.open(n.clone()) });
            if let Err(e) = r {
                self.fail(e);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
    /// Settings › Experimental.
    fn experimental_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, result: &mut Result<()>) {
        let p = pal();
        ui.label(egui::RichText::new("These features are new and may still change.").small().color(p.muted));
        ui.add_space(8.);
        let mut on = self.prefs.mcp.is_some();
        setting(
            ui,
            "AI connection (MCP)",
            "Let AI assistants on this computer (Claude, Codex, Cursor and other MCP apps) read and change the notes of the vaults you share with them, and see which note you have open, while Emerald runs.",
            |ui| {
                if toggle(ui, &mut on).changed() {
                    if on {
                        let mut m = ai::McpPrefs::default();
                        m.set_allowed(&self.vault.root, true);
                        if let Err(e) = ai::start(&m) {
                            *result = Err(e);
                        }
                        self.prefs.mcp = Some(m);
                    } else {
                        ai::stop();
                        self.prefs.mcp = None;
                    }
                    self.save_prefs();
                }
            },
        );
        let Some(mut m) = self.prefs.mcp.clone() else { return };
        let url = format!("http://127.0.0.1:{}{}", m.port, emerald::mcp::PATH);
        if ai::port() == Some(m.port) {
            ui.label(egui::RichText::new(format!("Running at {url}")).color(p.accent));
        } else {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Not running. The port may be in use by another program.").color(p.red));
                if ui.button("Try again").clicked() {
                    if let Err(e) = ai::start(&m) {
                        *result = Err(e);
                    }
                }
            });
        }
        ui.add_space(8.);
        ui.label("Copy the prompt and paste it into a chat with your AI assistant. It says how to connect and what the assistant can do.");
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if primary(ui, "Copy prompt for your AI").clicked() {
                ctx.copy_text(emerald::mcp::setup_prompt(m.port, &m.token));
                self.say("Prompt copied. Paste it into your AI assistant.");
            }
            if ui.button("Copy token").clicked() {
                ctx.copy_text(m.token.clone());
                self.say("Token copied");
            }
            if ui.button("New token").on_hover_text("The old token stops working; connected assistants need the new prompt.").clicked() {
                m.token = emerald::mcp::new_token();
                if let Err(e) = ai::start(&m) {
                    *result = Err(e);
                }
                self.prefs.mcp = Some(m.clone());
                self.save_prefs();
                self.say("New token made. Give your assistant the new prompt.");
            }
        });
        ui.add_space(10.);
        ui.label(egui::RichText::new("Vaults the AI can use").strong());
        let mut every = m.vaults.is_none();
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui.radio_value(&mut every, false, "Only the vaults I choose").changed();
            changed |= ui.radio_value(&mut every, true, "Every vault").changed();
        });
        if changed {
            m.vaults = if every { None } else { Some(vec![self.vault.root.clone()]) };
        }
        if !every {
            let mut vaults: Vec<PathBuf> = self.prefs.recent.iter().filter(|v| v.is_dir()).cloned().collect();
            if !vaults.contains(&self.vault.root) {
                vaults.insert(0, self.vault.root.clone());
            }
            for v in &vaults {
                let mut on = m.allows(v);
                let label = if *v == self.vault.root { format!("{} (open now)", leaf_of(v)) } else { leaf_of(v) };
                if ui.checkbox(&mut on, label).on_hover_text(plain_path(v).display().to_string()).changed() {
                    m.set_allowed(v, on);
                    changed = true;
                }
            }
            ui.label(egui::RichText::new("While a vault that isn't ticked is open, assistants can't see any notes.").small().color(p.muted));
        }
        if changed {
            self.prefs.mcp = Some(m.clone());
            self.save_prefs();
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.label("Port");
            let mut port = m.port;
            let r = ui.add(egui::DragValue::new(&mut port).range(1024..=65535));
            if r.changed() {
                m.port = port;
            }
            if (r.lost_focus() || r.drag_stopped()) && self.prefs.mcp.as_ref().is_some_and(|o| o.port != m.port) {
                if let Err(e) = ai::start(&m) {
                    *result = Err(e);
                }
                self.prefs.mcp = Some(m.clone());
                self.save_prefs();
            } else if r.changed() {
                self.prefs.mcp = Some(m.clone());
            }
        });
        ui.add_space(8.);
        ui.label(egui::RichText::new("Only programs on this computer can reach it, and only with the token. Anyone with the token can read and change your notes while Emerald is open, so keep it private. Notes an assistant deletes go to the Trash.").small().color(p.muted));
    }
}
/// The system's hand cursor over everything that reacts to a click (buttons, rows, tabs,
/// cards, checkboxes), not only over the widgets that ask for it themselves. Text fields keep
/// their I-beam and things that are dragged keep the arrow.
fn hand_over_clickables(ctx: &egui::Context) {
    if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::Default || ctx.dragged_id().is_some() {
        return;
    }
    let hovered = ctx.interaction_snapshot(|s| s.hovered.clone());
    let clickable = hovered.iter().any(|id| ctx.read_response(*id).is_some_and(|r| r.enabled() && r.sense.senses_click() && !r.sense.senses_drag()));
    if clickable {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

impl Notebook {
    /// The note editor. Returns what a Ctrl+click on a link asks for.
    /// The open note rendered as formatted text; clicking a note link previews or opens it.
    fn rendered(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        reading_style(ui);
        let md = wiki_to_md(&strip_block_ids(strip_front_matter(&self.doc.text)));
        let targets = unique_raw_links(&self.doc.text);
        for t in &targets {
            self.cache.add_link_hook(format!("emerald:{t}"));
        }
        // Ticking a box in the preview ticks it in the note, like typing x in the editor.
        if let Some(k) = show_markdown(ui, &mut self.cache, &md, true) {
            self.toggle_task(k);
        }
        let shift = ui.input(|i| i.modifiers.shift);
        let mut act = None;
        for t in targets {
            if self.cache.get_link_hook(&format!("emerald:{t}")) == Some(true) {
                act = Some(self.link_act(&self.doc.name, &t, shift));
            }
        }
        act
    }
    /// Tick or untick the note's `k`-th task box (counted after the front matter, the way the
    /// preview shows them). The mark is one character either way, so the editor's cursor
    /// stays where it was.
    fn toggle_task(&mut self, k: usize) {
        let body = self.doc.text.len() - strip_front_matter(&self.doc.text).len();
        let Some(at) = emerald::markdown::task_marks(&self.doc.text[body..]).get(k).map(|a| body + a) else {
            return;
        };
        let mark = if self.doc.text.as_bytes()[at] == b' ' { "x" } else { " " };
        self.doc.text.replace_range(at..at + 1, mark);
        self.doc.dirty = true;
        self.last_edit = Some(Instant::now());
    }
    /// Switch between editing and reading view (only the rendered note, no Markdown).
    fn toggle_reading(&mut self) {
        if self.doc.name.is_empty() || self.view == View::Graph {
            return;
        }
        self.view = if self.view == View::Preview { View::Edit } else { View::Preview };
        if self.view == View::Edit {
            self.focus_editor = true;
        }
    }
    /// Show or hide the rendered note beside the editor. From reading view it goes back to editing.
    fn toggle_side_preview(&mut self) {
        if self.view == View::Preview {
            self.view = View::Edit;
            self.prefs.side_preview = true;
        } else {
            self.prefs.side_preview = !self.prefs.side_preview;
        }
        self.save_prefs();
    }
    fn editor(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let p = pal();
        let eid = ui.make_persistent_id("doceditor");
        self.editor_id = Some(eid);
        if let Some(c) = self.cursor_to.take() {
            let mut st = egui::TextEdit::load_state(ui.ctx(), eid).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(c))));
            st.store(ui.ctx(), eid);
            self.focus_editor = true;
        }
        let mut ret = None;
        let (cur_name, cur_text) = (self.doc.name.clone(), self.doc.text.clone());
        let matches_for = |pick: &Option<(usize, usize, String)>, notes: &BTreeMap<String, String>| -> Vec<String> {
            match pick {
                // After `#`, suggest that note's headings.
                Some((_, _, q)) if q.contains('#') => {
                    let (n, h) = q.split_once('#').unwrap_or((q, ""));
                    let target = Links::new(notes.keys()).resolve(&cur_name, &note_name(n));
                    let text = if n.trim().is_empty() { Some(&cur_text) } else { notes.get(&target).or((target == cur_name).then_some(&cur_text)) };
                    let Some(text) = text else { return Vec::new() };
                    let mut m: Vec<(i32, String)> = text.lines().filter_map(heading).filter_map(|(_, t)| fuzzy(t, h).map(|s| (s, format!("{n}#{t}")))).collect();
                    m.sort_by_key(|x| std::cmp::Reverse(x.0));
                    m.into_iter().take(6).map(|x| x.1).collect()
                }
                Some((_, _, q)) => {
                    // Never suggest the note being written in.
                    let mut m: Vec<(i32, String)> = notes.keys().filter(|n| **n != cur_name).filter_map(|n| fuzzy(stem(n), q).map(|s| (s, n.clone()))).collect();
                    m.sort_by_key(|x| std::cmp::Reverse(x.0));
                    let mut out: Vec<String> = m.into_iter().take(6).map(|x| x.1).collect();
                    // Offer to create the note when nothing has exactly that name.
                    let typed = q.trim();
                    let low = typed.to_lowercase();
                    if !typed.is_empty() && !notes.keys().any(|n| leaf(n).to_lowercase() == low || stem(n).to_lowercase() == low) {
                        out.push(format!("{NEW_LINK}{typed}"));
                    }
                    out
                }
                None => Vec::new(),
            }
        };
        let matches = matches_for(&self.pick, &self.notes);
        // Select the linked part of the note, and scroll it into view below.
        let mut jumped = None;
        if let Some(a) = self.jump.take() {
            match find_anchor(&self.doc.text, &a) {
                Some((s, e)) => {
                    let mut st = egui::TextEdit::load_state(ui.ctx(), eid).unwrap_or_default();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(s), egui::text::CCursor::new(e))));
                    st.store(ui.ctx(), eid);
                    self.focus_editor = true;
                    jumped = Some(s);
                }
                None => self.fail(format!("Couldn't find \"{a}\" in {}", leaf(&self.doc.name))),
            }
        }
        let mut insert: Option<String> = None;
        if self.pick.is_some() && !matches.is_empty() {
            let (take, up, down, esc) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            });
            if down {
                self.pick_sel = (self.pick_sel + 1).min(matches.len() - 1);
            }
            if up {
                self.pick_sel = self.pick_sel.saturating_sub(1);
            }
            if take {
                insert = Some(matches[self.pick_sel.min(matches.len() - 1)].clone())
            }
            if esc {
                self.pick = None;
            }
        }
        // Slash commands: the same keys choose from their list.
        let slash_on = self.on(Plugin::SlashCommands);
        let slash_list = |q: &str| -> Vec<usize> {
            let mut m: Vec<(i32, usize)> = plugins::SLASH.iter().enumerate().filter_map(|(i, c)| fuzzy(c.1, q).map(|s| (s, i))).collect();
            m.sort_by_key(|x| std::cmp::Reverse(x.0));
            m.into_iter().map(|x| x.1).collect()
        };
        let mut slash_pick: Option<usize> = None;
        if !slash_on {
            self.slash = None;
        }
        if let Some((_, q)) = self.slash.clone() {
            let list = slash_list(&q);
            if !list.is_empty() && insert.is_none() {
                let (take, up, down, esc) = ui.input_mut(|i| {
                    (
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    )
                });
                if down {
                    self.slash_sel = (self.slash_sel + 1).min(list.len() - 1);
                }
                if up {
                    self.slash_sel = self.slash_sel.saturating_sub(1);
                }
                if take {
                    slash_pick = Some(list[self.slash_sel.min(list.len() - 1)]);
                }
                if esc {
                    self.slash = None;
                }
            }
        }
        // Enter continues a list ("- ", "1. ", "- [ ] "), or ends it on an empty item.
        if insert.is_none() && (self.pick.is_none() || matches.is_empty()) && ui.memory(|m| m.has_focus(eid)) && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.is_none()) {
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), eid) {
                if let Some(c) = st.cursor.char_range().filter(|c| c.primary == c.secondary) {
                    if let Some((text, pos)) = continue_list(&self.doc.text, c.primary.index) {
                        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                        self.doc.text = text;
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(pos))));
                        st.store(ui.ctx(), eid);
                        self.doc.dirty = true;
                        self.last_edit = Some(Instant::now());
                    }
                }
            }
        }
        // Tab indents inside the note instead of moving on to the next button or link
        // (the editor keeps the focus, see lock_focus below). Shift+Tab is checked first:
        // a key without modifiers would take it too.
        if insert.is_none() && slash_pick.is_none() && ui.memory(|m| m.has_focus(eid)) {
            let tab = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) {
                    Some(true)
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
                    Some(false)
                } else {
                    None
                }
            });
            if let (Some(outdent), Some(mut st)) = (tab, egui::TextEdit::load_state(ui.ctx(), eid)) {
                let c = st.cursor.char_range().map_or((0, 0), |c| (c.primary.index, c.secondary.index));
                let (text, a, b) = tab_key(&self.doc.text, c.0.min(c.1), c.0.max(c.1), outdent);
                if text != self.doc.text {
                    self.doc.text = text;
                    self.doc.dirty = true;
                    self.last_edit = Some(Instant::now());
                }
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(a), egui::text::CCursor::new(b))));
                st.store(ui.ctx(), eid);
            }
        }
        let plain = self.prefs.plain_editor;
        let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
            if plain {
                let mut job = egui::text::LayoutJob::simple(text.to_owned(), egui::FontId::proportional(EDITOR_SIZE), pal().text, wrap);
                job.sections.iter_mut().for_each(|s| s.format.line_height = Some(EDITOR_SIZE * 1.5));
                ui.fonts(|f| f.layout_job(job))
            } else {
                markdown_galley(ui, text, wrap)
            }
        };
        let out = egui::TextEdit::multiline(&mut self.doc.text)
            .id(eid)
            .layouter(&mut layouter)
            .frame(false)
            .lock_focus(true)
            .hint_text(muted("Start typing… type [[ to link another note. Ctrl+click a link to preview it."))
            .desired_width(f32::INFINITY)
            .desired_rows(26)
            .show(ui);
        let r = out.response.clone();
        let cursor = out.cursor_range.map(|c| c.primary.ccursor.index);
        if let Some(s) = jumped {
            let at = out.galley.pos_from_cursor(&out.galley.from_ccursor(egui::text::CCursor::new(s)));
            ui.scroll_to_rect(at.translate(out.galley_pos.to_vec2()), Some(egui::Align::Center));
        } else if r.has_focus() && self.doc.text != cur_text {
            // Keep the line being written in view, with a little room below it. egui only does
            // this for its own edits, not for Enter continuing a list, Tab, or a picked link,
            // and only up to the very edge. Typing after scrolling away brings it back too.
            if let Some(c) = out.cursor_range {
                let at = out.galley.pos_from_cursor(&c.primary).translate(out.galley_pos.to_vec2());
                ui.scroll_to_rect(at.expand2(Vec2::new(0., EDITOR_SIZE * 2.)), None);
            }
        }
        if r.has_focus() {
            if let Some(c) = out.cursor_range {
                let (a, b) = (c.primary.ccursor.index, c.secondary.ccursor.index);
                self.last_sel = Some((a.min(b), a.max(b)));
            }
        }
        // Ctrl+click a link to preview it, Ctrl+Shift+click to open it.
        let mods = ui.input(|i| i.modifiers);
        if r.clicked() && mods.command {
            if let Some(raw) = cursor.and_then(|c| link_at(&self.doc.text, c)) {
                ret = Some(self.link_act(&self.doc.name, &raw, mods.shift));
            }
        }
        let mut copy: Option<bool> = None;
        r.context_menu(|ui| {
            let sel = self.last_sel.filter(|(a, b)| a != b);
            if sel.is_some() && ui.button("Copy link to selected text").on_hover_text("Ctrl+Shift+L").clicked() {
                copy = Some(false);
                ui.close_menu();
            }
            if ui.button("Copy link to this line").on_hover_text(if sel.is_none() { "Ctrl+Shift+L" } else { "" }).clicked() {
                copy = Some(true);
                ui.close_menu();
            }
            if ui.button("Copy link to this note").clicked() {
                ui.ctx().copy_text(format!("[[{}]]", stem(&self.doc.name)));
                ui.close_menu();
            }
        });
        if let Some(line) = copy {
            let sel = self.last_sel.unwrap_or((0, 0));
            self.copy_anchor_link(ui.ctx(), sel, line);
        }
        let before_pick = self.pick.clone();
        if r.has_focus() {
            // Suggestions appear while typing a link, not when clicking into an existing one.
            let now = cursor.and_then(|c| pick_at(&self.doc.text, c)).filter(|_| r.changed() || self.pick.is_some());
            if now.as_ref().map(|x| &x.2) != self.pick.as_ref().map(|x| &x.2) {
                self.pick_sel = 0;
            }
            self.pick = now;
        } else if insert.is_none() {
            self.pick = None
        }
        if self.pick != before_pick {
            ui.ctx().request_repaint();
        }
        if slash_on && slash_pick.is_none() {
            let before = self.slash.clone();
            if r.has_focus() && self.pick.is_none() {
                let now = cursor.and_then(|c| plugins::slash_at(&self.doc.text, c)).filter(|_| r.changed() || self.slash.is_some());
                if now.as_ref().map(|x| &x.1) != self.slash.as_ref().map(|x| &x.1) {
                    self.slash_sel = 0;
                }
                self.slash = now;
            } else if !r.has_focus() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
                // Kept while a click is under way: it may be choosing from the list.
                self.slash = None;
            }
            if self.slash != before {
                ui.ctx().request_repaint();
            }
        }
        if let (Some((s, q)), true) = (self.slash.clone(), slash_pick.is_none()) {
            let list = slash_list(&q);
            if !list.is_empty() {
                let crect = out.galley.pos_from_cursor(&out.galley.from_ccursor(egui::text::CCursor::new(s + 1 + q.chars().count())));
                let at = out.galley_pos + crect.left_bottom().to_vec2() + Vec2::new(0., 4.);
                egui::Area::new(egui::Id::new("slashpop")).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(220.);
                        egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                            for (row, i) in list.iter().enumerate() {
                                let r = ui.selectable_label(row == self.slash_sel, plugins::SLASH[*i].1);
                                if row == self.slash_sel {
                                    r.scroll_to_me(None);
                                }
                                if r.clicked() {
                                    slash_pick = Some(*i);
                                }
                            }
                        });
                        ui.label(egui::RichText::new("↑↓ choose · Enter insert · Esc close").small().color(p.muted));
                    });
                });
            }
        }
        if let (Some(i), Some((s, q))) = (slash_pick, self.slash.take()) {
            self.run_slash(i, s, s + 1 + q.chars().count());
            r.request_focus();
        }
        let matches = matches_for(&self.pick, &self.notes);
        if let (Some((s, c, _)), false) = (self.pick.clone(), matches.is_empty()) {
            // Anchor the suggestions just below the text cursor.
            let crect = out.galley.pos_from_cursor(&out.galley.from_ccursor(egui::text::CCursor::new(c)));
            let at = out.galley_pos + crect.left_bottom().to_vec2() + Vec2::new(0., 4.);
            egui::Area::new(egui::Id::new("pickpop")).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(240.);
                    for (i, m) in matches.iter().enumerate() {
                        ui.horizontal(|ui| {
                            // A heading reads as "Risks  in Plan"; a note as "Plan  Projects".
                            let (main, side) = match (m.strip_prefix(NEW_LINK), m.split_once('#')) {
                                (Some(n), _) => (format!("+ Create \"{n}\""), "new note".to_owned()),
                                (None, Some((n, h))) => (h.to_owned(), if n.is_empty() { "in this note".to_owned() } else { format!("in {}", leaf(n)) }),
                                (None, None) => (leaf(m).to_owned(), folder_of(m).trim_end_matches('/').to_owned()),
                            };
                            if ui.selectable_label(i == self.pick_sel, main).clicked() {
                                insert = Some(m.clone())
                            }
                            if !side.is_empty() {
                                ui.label(egui::RichText::new(side).small().color(p.muted));
                            }
                        });
                    }
                    ui.label(egui::RichText::new("↑↓ choose · Enter insert · Esc close").small().color(p.muted));
                });
            });
            if let Some(m) = insert.take() {
                let chars: Vec<char> = self.doc.text.chars().collect();
                let mut text: String = chars[..s].iter().collect();
                text.push_str(&self.link_text(&m));
                text.push_str("]]");
                let end = text.chars().count();
                // Skip a closing "]]" the user already typed.
                let mut rest = c.min(chars.len());
                if chars.get(rest) == Some(&']') && chars.get(rest + 1) == Some(&']') {
                    rest += 2;
                }
                text.extend(chars[rest..].iter());
                self.doc.text = text;
                if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), eid) {
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
                    st.store(ui.ctx(), eid);
                }
                self.pick = None;
                self.doc.dirty = true;
                self.last_edit = Some(Instant::now());
                r.request_focus();
            }
        }
        if std::mem::take(&mut self.focus_editor) {
            r.request_focus()
        }
        if r.changed() {
            self.doc.dirty = true;
            self.last_edit = Some(Instant::now());
        }
        ret
    }

    /// The window's own title bar: the open note and vault in the middle, Sync and the
    /// command palette beside the window buttons.
    fn title_bar(&mut self, ctx: &egui::Context) {
        let vault = self.vault.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let title = if self.doc.name.is_empty() { vault } else { format!("{} – {vault}", leaf(&self.doc.name)) };
        let (sync, pal_on, pal_open) = (self.on(Plugin::Sync), self.on(Plugin::CommandPalette), self.palette && self.pal_mode == PalMode::All);
        let (mut want_sync, mut want_pal) = (false, false);
        titlebar::bar(ctx, &title, |ui| {
            if pal_on && ib(ui, "pal", "Command palette (Ctrl+P)", pal_open).clicked() {
                want_pal = true;
            }
            if sync && ib(ui, "sync", "Sync now", false).clicked() {
                want_sync = true;
            }
        });
        if want_pal {
            if pal_open {
                self.palette = false;
            } else {
                self.open_palette(PalMode::All);
            }
        }
        if want_sync {
            if let Err(e) = self.run_command(ctx, "sync") {
                self.fail(e);
            }
        }
    }
    fn run_command(&mut self, ctx: &egui::Context, id: &str) -> Result<()> {
        if let Some(sec) = Section::from_id(id) {
            self.settings = Some(sec);
            return Ok(());
        }
        match id {
            "new" => self.new_note("")?,
            "folder" => {
                self.sidebar = true;
                self.new_folder = Some(String::new());
            }
            "graph" => self.view = View::Graph,
            "daily" => self.open_daily()?,
            "switcher" => self.open_palette(PalMode::Notes),
            "random" => self.open_random()?,
            "unique" => self.new_unique()?,
            "template" => self.open_palette(PalMode::Template),
            "merge" => self.open_palette(PalMode::Merge),
            "extract" => match self.last_sel.filter(|(a, b)| a != b) {
                Some(sel) => self.extract = Some((String::new(), sel)),
                None => self.fail("Select the text to extract first."),
            },
            "slides" => self.slide = Some(0),
            "recovery" => self.open_recovery(),
            "bookmark" => {
                let n = self.doc.name.clone();
                self.toggle_bookmark(&n);
            }
            "ws-save" => self.ws_name = Some(String::new()),
            "search" => {
                self.sidebar = true;
                self.focus_search = true;
                self.view = View::Edit;
            }
            "side" => self.sidebar = !self.sidebar,
            "split" => self.toggle_side_preview(),
            "links" => self.hide_links = !self.hide_links,
            "sync" => {
                if self.sync_state == SyncState::Off {
                    self.settings = Some(Section::Sync)
                } else {
                    self.sync(ctx)?
                }
            }
            "theme" => {
                self.prefs.theme = if IS_LIGHT.load(Ordering::Relaxed) { ThemePref::Dark } else { ThemePref::Light };
                self.save_prefs();
            }
            "log" => self.show_log = true,
            "vault" => self.vault_win = Some(String::new()),
            "new-window" => shell::open_window(self.vault.root.clone(), true),
            "vault-window" => self.new_window(),
            "vault-new" => self.start_setup(SetupKind::New),
            "vault-import" => self.start_setup(SetupKind::Import),
            "vault-server" => self.start_setup(SetupKind::Server),
            "trash" => self.trash = true,
            "tour" => self.tour = Some(0),
            "rename" => {
                self.focus_title = true;
                self.select_title = true;
            }
            "move" => self.move_win = Some((self.doc.name.clone(), folder_of(&self.doc.name).trim_end_matches('/').to_owned())),
            "delete" => self.confirm_delete = Some(self.doc.name.clone()),
            "preview" => self.toggle_reading(),
            "copy-link" => {
                let sel = self.last_sel.unwrap_or((0, 0));
                self.copy_anchor_link(ctx, sel, false);
            }
            n => {
                if let Some(n) = n.strip_prefix("note:") {
                    self.open(n.to_owned())?
                } else if let Some(t) = n.strip_prefix("tpl:") {
                    self.insert_template(t)?
                } else if let Some(t) = n.strip_prefix("merge:") {
                    self.merge_into(t)?
                } else if let Some(w) = n.strip_prefix("ws:") {
                    self.load_workspace(w)?
                } else if let Some(w) = n.strip_prefix("ws-del:") {
                    self.workspaces.remove(w);
                    self.say(format!("Deleted workspace {w}"));
                }
            }
        }
        Ok(())
    }

    fn palette_window(&mut self, ctx: &egui::Context, result: &mut Result<()>) {
        if !self.palette {
            self.pal_was_open = false;
            return;
        }
        let p = pal();
        let mode = self.pal_mode;
        let mut cmds: Vec<(String, &str, &str)> = vec![
            ("New note".into(), "Ctrl+N", "new"),
            ("New folder".into(), "", "folder"),
            ("Search notes".into(), "Ctrl+O", "search"),
            ("Open today's daily note".into(), "", "daily"),
            ("Open graph view".into(), "Ctrl+G", "graph"),
            ("Toggle sidebar".into(), "", "side"),
            ("Toggle \"Linked from\" panel".into(), "", "links"),
            ("Sync now".into(), "", "sync"),
            ("Settings".into(), "", "settings"),
            ("Devices (add a phone or computer)".into(), "", "devices"),
            ("Editor settings".into(), "", "editor"),
            ("Switch light / dark theme".into(), "", "theme"),
            ("Open another vault…".into(), "", "vault"),
            ("New window".into(), "Ctrl+Shift+N", "new-window"),
            ("Open a vault in a new window…".into(), "", "vault-window"),
            ("New vault…".into(), "", "vault-new"),
            ("Import a folder…".into(), "", "vault-import"),
            ("Connect to a server (get or create a vault)…".into(), "", "vault-server"),
            ("Manage vaults…".into(), "", "vaults"),
            ("System settings (background sync, start at login)".into(), "", "system"),
            ("Update settings (stable, beta or nightly)".into(), "", "updates"),
            ("Show trash".into(), "", "trash"),
            ("Show log".into(), "", "log"),
            ("Keyboard shortcuts".into(), "", "shortcuts"),
            ("Show tour".into(), "", "tour"),
            ("Core plugins".into(), "", "plugins"),
        ];
        cmds.retain(|c| match c.2 {
            "daily" => self.on(Plugin::DailyNotes),
            "graph" => self.on(Plugin::Graph),
            "search" => self.on(Plugin::Search),
            "sync" => self.on(Plugin::Sync),
            _ => true,
        });
        let ws: Vec<String> = self.workspaces.keys().cloned().collect();
        let mut owned: Vec<(String, String)> = Vec::new();
        if self.on(Plugin::QuickSwitcher) {
            cmds.push(("Quick switcher: open a note".into(), "Ctrl+O", "switcher"));
        }
        if self.on(Plugin::RandomNote) {
            cmds.push(("Open a random note".into(), "", "random"));
        }
        if self.on(Plugin::UniqueNote) {
            cmds.push(("Create a unique note".into(), "", "unique"));
        }
        if self.on(Plugin::Workspaces) {
            cmds.push(("Save the layout as a workspace…".into(), "", "ws-save"));
            for w in &ws {
                owned.push((format!("Load workspace: {w}"), format!("ws:{w}")));
                owned.push((format!("Delete workspace: {w}"), format!("ws-del:{w}")));
            }
        }
        for (l, id) in &owned {
            cmds.push((l.clone(), "", id.as_str()));
        }
        if !self.doc.name.is_empty() {
            if self.on(Plugin::Templates) {
                cmds.push(("Insert template…".into(), "", "template"));
            }
            if self.on(Plugin::NoteComposer) {
                cmds.push(("Merge current note into another note…".into(), "", "merge"));
                cmds.push(("Extract selection to new note…".into(), "", "extract"));
            }
            if self.on(Plugin::Slides) {
                cmds.push(("Present current note as slides".into(), "", "slides"));
            }
            if self.on(Plugin::FileRecovery) {
                cmds.push(("Recover an earlier version of this note…".into(), "", "recovery"));
            }
            if self.on(Plugin::Bookmarks) {
                cmds.push((if self.bookmarks.contains(&self.doc.name) { "Remove bookmark" } else { "Bookmark current note" }.into(), "", "bookmark"));
            }
        }
        if !self.doc.name.is_empty() {
            cmds.push(("Rename current note".into(), "", "rename"));
            cmds.push(("Move current note to folder…".into(), "", "move"));
            cmds.push(("Toggle reading view".into(), "Ctrl+Shift+E", "preview"));
            cmds.push(("Toggle preview beside the editor".into(), "Ctrl+E", "split"));
            cmds.push(("Copy link to the current line or selection".into(), "Ctrl+Shift+L", "copy-link"));
            cmds.push(("Delete current note".into(), "", "delete"));
        }
        let q = self.pal_query.trim().to_owned();
        let mut shown: Vec<(String, String, String, bool)> = Vec::new();
        if matches!(mode, PalMode::Template | PalMode::Merge) {
            // Pick a template, or the note to merge into.
            let prefix = self.prefs.plugins.templates_prefix();
            let (pre, skip) = if mode == PalMode::Template { (prefix.as_str(), "") } else { ("", self.doc.name.as_str()) };
            let mut notes: Vec<(i32, &String)> = self.notes.keys().filter(|n| n.starts_with(pre) && n.as_str() != skip).filter_map(|n| fuzzy(stem(n), &q).map(|s| (s, n))).collect();
            notes.sort_by_key(|x| std::cmp::Reverse(x.0));
            let tag = if mode == PalMode::Template { "tpl" } else { "merge" };
            for (_, n) in notes.into_iter().take(40) {
                shown.push((leaf(n).to_owned(), folder_of(n).trim_end_matches('/').to_owned(), format!("{tag}:{n}"), true));
            }
            cmds.clear();
        } else if mode == PalMode::Notes && q.is_empty() {
            for t in self.recent.iter().filter(|t| **t != self.doc.name && self.notes.contains_key(*t)).take(12) {
                shown.push((leaf(t).to_owned(), folder_of(t).trim_end_matches('/').to_owned(), format!("note:{t}"), true));
            }
        } else if mode == PalMode::Notes {
            let mut notes: Vec<(i32, &String)> = self.notes.keys().filter_map(|n| fuzzy(stem(n), &q).map(|s| (s, n))).collect();
            notes.sort_by_key(|x| std::cmp::Reverse(x.0));
            for (_, n) in notes.into_iter().take(40) {
                shown.push((leaf(n).to_owned(), folder_of(n).trim_end_matches('/').to_owned(), format!("note:{n}"), true));
            }
        } else if q.is_empty() {
            // Recently opened notes first.
            for t in self.recent.iter().filter(|t| **t != self.doc.name && self.notes.contains_key(*t)).take(6) {
                shown.push((leaf(t).to_owned(), folder_of(t).trim_end_matches('/').to_owned(), format!("note:{t}"), true));
            }
        } else {
            let mut notes: Vec<(i32, &String)> = self.notes.keys().filter_map(|n| fuzzy(stem(n), &q).map(|s| (s, n))).collect();
            notes.sort_by_key(|x| std::cmp::Reverse(x.0));
            for (_, n) in notes.into_iter().take(8) {
                shown.push((leaf(n).to_owned(), folder_of(n).trim_end_matches('/').to_owned(), format!("note:{n}"), true));
            }
        }
        if mode == PalMode::Notes {
            cmds.clear();
        }
        let mut c: Vec<(i32, (String, &str, &str))> = cmds.into_iter().filter_map(|x| fuzzy(&x.0, &q).map(|s| (s, x))).collect();
        c.sort_by_key(|x| std::cmp::Reverse(x.0));
        for (_, (l, k, id)) in c {
            shown.push((l, k.to_owned(), id.to_owned(), false));
        }
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if !shown.is_empty() {
            if down {
                self.pal_sel = (self.pal_sel + 1) % shown.len();
            }
            if up {
                self.pal_sel = (self.pal_sel + shown.len() - 1) % shown.len();
            }
            self.pal_sel = self.pal_sel.min(shown.len() - 1);
        }
        let mut chosen: Option<String> = None;
        let before = self.pal_query.clone();
        let frame = egui::Frame::window(&ctx.style()).inner_margin(0).fill(p.side);
        let win = egui::Window::new("palette")
            .title_bar(false)
            .resizable(false)
            .frame(frame)
            .anchor(egui::Align2::CENTER_TOP, [0., 72.])
            .min_width(560.)
            .max_width(560.)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                // Search field with an icon, borderless like a title.
                egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Image::new(svg("search")).tint(p.muted).fit_to_exact_size(Vec2::splat(16.)));
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.pal_query)
                                .frame(false)
                                .font(egui::FontId::proportional(15.))
                                .hint_text(muted(match mode {
                                    PalMode::All => "Jump to a note or run a command…",
                                    PalMode::Notes => "Find a note…",
                                    PalMode::Template => "Choose a template…",
                                    PalMode::Merge => "Merge this note into…",
                                }))
                                .desired_width(f32::INFINITY),
                        );
                        r.request_focus();
                    });
                });
                let line = ui.available_rect_before_wrap();
                ui.painter().hline(line.x_range(), line.top(), egui::Stroke::new(1.0_f32, p.line));
                egui::ScrollArea::vertical().max_height(380.).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add_space(4.);
                    let w = ui.available_width();
                    let mut last_note = None;
                    for (i, (label, key, id, is_note)) in shown.iter().enumerate() {
                        if last_note != Some(*is_note) {
                            let head = match mode {
                                PalMode::Template => "TEMPLATES",
                                PalMode::Merge => "MERGE INTO",
                                _ if *is_note => if q.is_empty() { "RECENT" } else { "NOTES" },
                                _ => "COMMANDS",
                            };
                            ui.add_space(4.);
                            egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 3)).show(ui, |ui| {
                                ui.label(egui::RichText::new(head).size(10.5).color(p.muted).extra_letter_spacing(0.6));
                            });
                            last_note = Some(*is_note);
                        }
                        let sel = i == self.pal_sel;
                        let (rect, b) = ui.allocate_exact_size(Vec2::new(w, 28.), egui::Sense::click());
                        let row = rect.shrink2(Vec2::new(6., 1.));
                        if sel {
                            ui.painter().rect_filled(row, 4., p.sel);
                            ui.painter().rect_filled(Rect::from_min_size(row.min, Vec2::new(2.5, row.height())), 1., p.accent);
                        } else if b.hovered() {
                            ui.painter().rect_filled(row, 4., p.hover);
                        }
                        let icon = Rect::from_center_size(Pos2::new(row.left() + 18., row.center().y), Vec2::splat(14.));
                        egui::Image::new(svg(if *is_note { "note" } else { "cmd" })).tint(if sel { p.accent } else { p.muted }).paint_at(ui, icon);
                        // The label with the typed letters highlighted.
                        let hits = fuzzy_hits(label, &q);
                        let mut job = egui::text::LayoutJob::default();
                        for (ci, ch) in label.chars().enumerate() {
                            let hit = hits.contains(&ci);
                            let fmt = egui::TextFormat {
                                font_id: egui::FontId::new(13., if hit { egui::FontFamily::Name("bold".into()) } else { egui::FontFamily::Proportional }),
                                color: if hit { p.accent } else { p.text },
                                ..Default::default()
                            };
                            job.append(&ch.to_string(), 0., fmt);
                        }
                        let galley = ui.fonts(|f| f.layout_job(job));
                        let text_pos = Pos2::new(row.left() + 34., row.center().y - galley.size().y / 2.);
                        let label_w = galley.size().x;
                        ui.painter().galley(text_pos, galley, p.text);
                        // Folder (notes) or shortcut (commands) on the right.
                        if *is_note {
                            if !key.is_empty() {
                                ui.painter().text(Pos2::new(text_pos.x + label_w + 10., row.center().y), egui::Align2::LEFT_CENTER, key, egui::FontId::proportional(11.5), p.muted);
                            }
                        } else if !key.is_empty() {
                            let keys_rect = Rect::from_min_max(Pos2::new(row.center().x, row.top()), Pos2::new(row.right() - 8., row.bottom()));
                            ui.scope_builder(egui::UiBuilder::new().max_rect(keys_rect).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                                ui.spacing_mut().item_spacing.x = 3.;
                                let keys: Vec<&str> = key.split('+').collect();
                                for k in keys.iter().rev() {
                                    kbd(ui, k);
                                }
                            });
                        }
                        if sel && (up || down) {
                            b.scroll_to_me(None);
                        }
                        if b.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                            self.pal_sel = i;
                        }
                        if b.clicked() {
                            chosen = Some(id.clone())
                        }
                    }
                    if shown.is_empty() {
                        egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| match mode {
                            PalMode::Template => {
                                ui.label(muted(format!("No templates in the folder \"{}\". Put notes there to use them as templates, or choose another folder in Settings › Templates.", self.prefs.plugins.templates_folder.trim())));
                            }
                            PalMode::Merge => {
                                ui.label(muted("No matches."));
                            }
                            _ => {
                                ui.label(muted("No matches."));
                                ui.add_space(4.);
                                if ui.button(format!("Create note \"{q}\"")).clicked() {
                                    chosen = Some(format!("note:{}", note_name(&q)));
                                }
                            }
                        });
                    }
                    ui.add_space(4.);
                });
                // Key hints.
                egui::Frame::new().fill(p.ribbon).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        for (k, what) in [("↑↓", "navigate"), ("Enter", "open"), ("Esc", "close")] {
                            kbd(ui, k);
                            ui.label(muted(what).size(11.));
                            ui.add_space(8.);
                        }
                    });
                });
            });
        // A click anywhere outside closes it, like Esc. Not on the frame it opened: the click
        // that opened it (on the Commands button) is outside it too.
        let outside = self.pal_was_open && win.is_some_and(|s| s.response.clicked_elsewhere());
        self.pal_was_open = true;
        if self.pal_query != before {
            self.pal_sel = 0;
        }
        if enter {
            let create = matches!(mode, PalMode::All | PalMode::Notes) && !q.is_empty();
            chosen = shown.get(self.pal_sel).map(|s| s.2.clone()).or_else(|| create.then(|| format!("note:{}", note_name(&q))));
        }
        // Close first: a command may open the palette again in another mode.
        self.palette = !esc && !outside && chosen.is_none();
        if !self.palette {
            self.pal_mode = PalMode::All;
        }
        if let Some(id) = chosen {
            if let Err(e) = self.run_command(ctx, &id) {
                *result = Err(e);
            }
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context, result: &mut Result<()>) {
        let Some(mut section) = self.settings else {
            return;
        };
        // Pages navigate to other pages (or close Settings) by setting `self.settings`;
        // the sidebar sets the local `section`. `start` tells the two apart at the end.
        let start = section;
        let p = pal();
        // Esc closes Settings unless a field is being typed in or a dialog sits on top of it.
        let on_top = self.compare.is_none() && !self.show_log;
        let mut open = !(on_top && ctx.input(|i| i.key_pressed(egui::Key::Escape))) || ctx.memory(|m| m.focused().is_some());
        let frame = egui::Frame::window(&ctx.style()).inner_margin(0).fill(p.bg).corner_radius(16);
        const NAV: f32 = 176.;
        let screen = ctx.screen_rect();
        // Taller windows get a taller Settings, so the page list (plugins included) fits.
        let (w, h) = (780_f32.min(screen.width() - 32.), 720_f32.min(screen.height() - 72.).max(540_f32.min(screen.height() - 32.)));
        let area = egui::Modal::default_area(egui::Id::new("settings")).anchor(egui::Align2::CENTER_TOP, [0., (screen.height() - h - 30.).clamp(16., 48.)]);
        let modal = egui::Modal::new(egui::Id::new("settings"))
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(if IS_LIGHT.load(Ordering::Relaxed) { 70 } else { 120 }))
            .show(ctx, |ui| {
                let full = Rect::from_min_size(ui.max_rect().min, Vec2::new(w, h));
                ui.allocate_rect(full, egui::Sense::hover());
                let nav_rect = Rect::from_min_size(full.min, Vec2::new(NAV, h));
                ui.painter().rect_filled(nav_rect, egui::CornerRadius { nw: 15, sw: 15, ne: 0, se: 0 }, p.side);
                ui.painter().vline(nav_rect.right(), nav_rect.y_range(), egui::Stroke::new(1.0_f32, p.line));
                // Navigation.
                ui.scope_builder(egui::UiBuilder::new().max_rect(nav_rect.shrink2(Vec2::new(8., 12.))), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    section = shown(section, |pl| self.on(pl));
                    egui::ScrollArea::vertical().id_salt("settings-nav").auto_shrink([false, false]).show(ui, |ui| {
                        for (gi, (group, secs)) in GROUPS.iter().enumerate() {
                            if gi > 0 {
                                ui.add_space(12.);
                            }
                            ui.label(egui::RichText::new(*group).size(10.5).color(p.muted).extra_letter_spacing(0.6));
                            ui.add_space(6.);
                            for &sec in secs.iter().filter(|s| visible(**s, |pl| self.on(pl))) {
                                let sub = sec.plugin().is_some();
                                let (indent, row) = if sub { (12., 26.) } else { (0., 28.) };
                                let on = section == sec;
                                let (full_row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row), egui::Sense::hover());
                                let rect = Rect::from_min_max(Pos2::new(full_row.left() + indent, full_row.top()), full_row.max);
                                let r = ui.interact(rect, ui.id().with(("settings-nav", sec as u8)), egui::Sense::click());
                                if on || r.hovered() {
                                    ui.painter().rect_filled(rect, 4., if on { p.sel } else { p.hover });
                                }
                                let c = if on { p.text } else { p.muted };
                                egui::Image::new(svg(sec.icon())).tint(if on { p.accent } else { c }).paint_at(ui, Rect::from_center_size(Pos2::new(rect.left() + 16., rect.center().y), Vec2::splat(15.)));
                                ui.painter().text(Pos2::new(rect.left() + 32., rect.center().y), egui::Align2::LEFT_CENTER, sec.label(), egui::FontId::proportional(13.), c);
                                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    section = sec;
                                }
                            }
                        }
                    });
                });
                // Content.
                let body = Rect::from_min_max(Pos2::new(nav_rect.right() + 1., full.top()), Pos2::new(full.left() + w, full.top() + h));
                ui.scope_builder(egui::UiBuilder::new().max_rect(body.shrink2(Vec2::new(24., 16.))), |ui| {
                    let (title, desc) = section.title_desc();
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(title).size(18.).family(egui::FontFamily::Name("bold".into())).color(p.text));
                            if !desc.is_empty() {
                                ui.label(muted(desc));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            if ib(ui, "close", "Close (Esc)", false).clicked() {
                                open = false;
                            }
                        });
                    });
                    ui.add_space(8.);
                    ui.separator();
                    ui.add_space(6.);
                    egui::ScrollArea::vertical().id_salt(("settings", section as u8)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width() - 8.);
                        match section {
                            Section::Sync => self.sync_section(ui, ctx, result),
                            Section::Hosted => self.hosted_section(ui, ctx),
                            Section::Appearance => self.appearance_section(ui, ctx),
                            Section::Editor => self.editor_section(ui),
                            Section::Devices => self.devices_section(ui, result),
                            Section::DailyNotes | Section::Templates | Section::UniqueNote | Section::FileRecovery => self.plugin_page(ui, section),
                            Section::Vaults => self.vaults_section(ui),
                            Section::System => self.system_section(ui, result),
                            Section::Updates => self.updates_section(ui, ctx),
                            Section::Experimental => self.experimental_section(ui, ctx, result),
                            Section::About => self.about_section(ui),
                            Section::Plugins => self.plugins_section(ui),
                            Section::Shortcuts => {
                                for (k, d) in [
                                    ("Ctrl+P, Ctrl+K", "Jump to a note or run a command"),
                                    ("Ctrl+N", "New note"),
                                    ("Ctrl+Shift+N", "New window on this vault"),
                                    ("Ctrl+O", "Quick switcher: open a note (search when it is off)"),
                                    ("Ctrl+Shift+F", "Search notes"),
                                    ("/", "At the start of a line: slash commands (when that plugin is on)"),
                                    ("Ctrl+G", "Graph view"),
                                    ("Ctrl+E", "Preview beside the editor"),
                                    ("Ctrl+Shift+E", "Reading view: only the rendered note"),
                                    ("Tab, Shift+Tab", "In the editor: indent or outdent (the selected lines)"),
                                    ("Ctrl+W", "Close tab"),
                                    ("Ctrl+\\", "Show or hide the sidebar"),
                                    ("Alt+↑, Alt+↓", "Previous or next note in the file tree"),
                                    ("Ctrl+S", "Save and sync now"),
                                    ("Ctrl+Shift+L", "Copy a link to the line or selection"),
                                    ("[[", "Link a note, or part of one with [[Note#Heading]]"),
                                    ("Click", "On a link: preview the note on the side"),
                                    ("Shift+Click", "On a link: open the note"),
                                    ("Ctrl+Click", "On a link in the editor: preview it"),
                                    ("Ctrl+=, Ctrl+−, Ctrl+0", "Zoom in, out, reset"),
                                    ("Esc", "Close search, palette, preview or rename"),
                                ] {
                                    ui.horizontal(|ui| {
                                        let lw = ui.available_width() - 230.;
                                        ui.allocate_ui_with_layout(Vec2::new(lw, 20.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            ui.set_width(lw);
                                            ui.add(egui::Label::new(egui::RichText::new(d).color(p.text)).truncate());
                                        });
                                        shortcut(ui, k);
                                    });
                                    ui.add_space(3.);
                                    ui.separator();
                                    ui.add_space(3.);
                                }
                            }
                        }
                    });
                });
            });
        if on_top && modal.backdrop_response.clicked() {
            open = false;
        }
        // Opening a vault setup window replaces Settings.
        // A page set `self.settings` during the frame: another page wins over the sidebar's
        // `section`; None means the page closed Settings.
        let next = match self.settings {
            Some(s) if s != start => s,
            Some(_) => section,
            None => {
                open = false;
                section
            }
        };
        self.settings = (open && self.setup.is_none()).then_some(next);
        if !open {
            self.vault_infos = None;
            self.secret.clear();
            self.edit_server = false;
        }
    }

    /// Settings › Appearance: theme, colour and text size.
    fn appearance_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        setting(ui, "Theme", "Follow the system, or always use dark or light.", |ui| {
            if segmented(ui, &mut self.prefs.theme, &[(ThemePref::System, "System"), (ThemePref::Dark, "Dark"), (ThemePref::Light, "Light")]) {
                self.save_prefs();
            }
        });
        setting(ui, "Colour", "Every colour in Emerald is made from this one, the Material 3 way.", |ui| {
            // Right to left: the last choice comes first.
            for a in m3::Accent::ALL.iter().rev() {
                if m3::swatch(ui, *a, self.prefs.accent == *a).clicked() && self.prefs.accent != *a {
                    self.prefs.accent = *a;
                    self.save_prefs();
                }
            }
        });
        setting(ui, "Text size", "Zoom the whole window. Ctrl+= / Ctrl+− / Ctrl+0.", |ui| {
            let z = ctx.zoom_factor();
            if ui.button("Reset").clicked() {
                ctx.set_zoom_factor(1.);
            }
            if ui.button("+").clicked() {
                ctx.set_zoom_factor((z + 0.1).clamp(0.7, 2.));
            }
            ui.add_sized([44., 22.], egui::Label::new(format!("{:.0}%", z * 100.)));
            if ui.button("−").clicked() {
                ctx.set_zoom_factor((z - 0.1).clamp(0.7, 2.));
            }
        });
    }

    /// Settings › Editor: how notes are written and read.
    fn editor_section(&mut self, ui: &mut egui::Ui) {
        setting(ui, "Readable line length", "Keep notes in a comfortable column instead of the full window width.", |ui| {
            let mut on = !self.prefs.full_width;
            if toggle(ui, &mut on).changed() {
                self.prefs.full_width = !on;
                self.save_prefs();
            }
        });
        setting(ui, "Preview beside the editor", "Show the rendered note next to the Markdown while you write. The button at the top of a note (or Ctrl+E) switches it too.", |ui| {
            if toggle(ui, &mut self.prefs.side_preview).changed() {
                self.save_prefs();
            }
        });
        setting(ui, "Highlight Markdown", "Show headings, emphasis, code and links styled while you edit.", |ui| {
            let mut on = !self.prefs.plain_editor;
            if toggle(ui, &mut on).changed() {
                self.prefs.plain_editor = !on;
                self.save_prefs();
            }
        });
    }

    /// Settings › Devices: pair a phone or another computer, or serve vaults from this one.
    fn devices_section(&mut self, ui: &mut egui::Ui, result: &mut Result<()>) {
        if self.sync_off_banner(ui) {
            return;
        }
        let p = pal();
        ui.label(egui::RichText::new("Add another device").strong());
        ui.label(muted("Scan the QR code with Emerald on your phone, or type the code under Settings › Sync › Pair with a code. It works once, for ten minutes."));
        ui.add_space(6.);
        // A code comes from the server this vault syncs with, so it needs a connection that
        // Emerald manages itself (not one set by environment variables).
        let can_issue = sync::current(&self.vault).is_some_and(|(_, _, env)| !env);
        if can_issue {
            if primary(ui, "Add another device…").on_hover_text("Get a one-time code to connect a phone, laptop or other computer").clicked() {
                self.issue_code();
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label(egui::RichText::new("A code comes from the server this vault syncs with. Connect this vault under ").small().color(p.muted));
                if ui.add(egui::Button::new(egui::RichText::new("Sync").small().color(p.accent)).frame(false)).clicked() {
                    self.settings = Some(Section::Sync);
                }
                let hint = if self.prefs.host.is_some() { ", or press \"Sync this vault through it\" below." } else { ", or turn on \"This computer is the server\" below." };
                ui.label(egui::RichText::new(hint).small().color(p.muted));
            });
        }
        if self.issued_vaults.is_none() {
            self.issued_box(ui);
        }
        if can_issue {
            ui.add_space(14.);
            self.people_section(ui);
        }
        ui.add_space(14.);
        ui.label(egui::RichText::new("This computer is the server").strong());
        ui.add_space(4.);
        self.host_section(ui, result);
    }

    /// Give someone else a code for only some of the server's vaults, and end their access.
    fn people_section(&mut self, ui: &mut egui::Ui) {
        let Some(c) = sync::connection(&self.vault) else { return };
        let p = pal();
        ui.label(egui::RichText::new("Share vaults with someone else").strong());
        ui.label(muted("They can read and edit the vaults you tick, and see no others. \"Add another device\" above is for your own devices: it opens every vault on the server."));
        ui.add_space(6.);
        let key = (c.server.clone(), self.vault.root.clone());
        if self.people.loaded.as_ref() != Some(&key) {
            self.people = People { loaded: Some(key), ..People::default() };
            self.load_people(&c, None);
        }
        if let Some(rx) = &self.people.rx {
            match rx.try_recv() {
                Ok(r) => {
                    self.people.rx = None;
                    match r {
                        Ok((names, guests)) => {
                            let on: Vec<String> = self.people.vaults.iter().filter(|(_, on)| *on).map(|(n, _)| n.clone()).collect();
                            self.people.vaults = names.into_iter().chain([String::new()]).map(|n| (n.clone(), on.contains(&n))).collect();
                            self.people.guests = guests;
                            self.people.problem = None;
                        }
                        Err(e) => self.people.problem = Some(friendly(&e)),
                    }
                }
                Err(_) => {
                    ui.label(muted("Asking the server…"));
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        if let Some(why) = self.people.problem.clone() {
            ui.label(egui::RichText::new(why).color(p.amber));
            if ui.small_button("Try again").clicked() {
                self.load_people(&c, None);
            }
            return;
        }
        if self.people.vaults.is_empty() {
            return;
        }
        let mut changed = false;
        for (name, on) in &mut self.people.vaults {
            changed |= ui.checkbox(on, server_vault_label(name)).changed();
        }
        // The code on screen no longer matches the ticks.
        if changed && self.issued_vaults.take().is_some() {
            self.issued = None;
            self.issue_rx = None;
        }
        ui.add_space(4.);
        let picked: Vec<String> = self.people.vaults.iter().filter(|(_, on)| *on).map(|(n, _)| n.clone()).collect();
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.people.name).hint_text(muted("Their name, for your list")).desired_width(200.));
            if ui.add_enabled(!picked.is_empty(), egui::Button::new("Make a code")).on_disabled_hover_text("Tick at least one vault").clicked() {
                let name = self.people.name.trim().to_owned();
                let (tx, rx) = mpsc::channel();
                self.issued = None;
                self.issue_rx = Some(rx);
                self.issued_vaults = Some(picked.clone());
                let c = c.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(sync::issue_guest(&c, &name, &picked));
                });
            }
        });
        if self.issued_vaults.is_some() {
            self.issued_box(ui);
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.label(muted(if self.people.guests.is_empty() { "Nobody else has access yet." } else { "Who has access" }));
            if ui.small_button("Refresh").on_hover_text("People appear here once they have used their code").clicked() {
                self.load_people(&c, None);
            }
        });
        let mut end = None;
        for g in &self.people.guests {
            ui.horizontal(|ui| {
                let vaults: Vec<&str> = g.vaults.iter().map(|v| server_vault_label(v)).collect();
                let who = if g.name.is_empty() { "No name" } else { &g.name };
                if ui.small_button("End access").on_hover_text("Their devices stop syncing at once. Notes they already have stay with them.").clicked() {
                    end = Some(g.id.clone());
                }
                ui.add(egui::Label::new(format!("{who}: {}", vaults.join(", "))).truncate());
            });
        }
        if end.is_some() {
            self.load_people(&c, end);
        }
    }
    /// Read the server's vaults and who has access, after ending one person's access if asked.
    fn load_people(&mut self, c: &sync::Connection, end: Option<String>) {
        let (tx, rx) = mpsc::channel();
        self.people.rx = Some(rx);
        self.people.problem = None;
        let c = c.clone();
        std::thread::spawn(move || {
            let r = (|| {
                if let Some(id) = end {
                    sync::remove_guest(&c, &id)?;
                }
                // Asked first: only the owner may, and an older server says so here.
                let guests = sync::guests(&c)?;
                Ok((sync::vaults(&c.server, &c.token)?, guests))
            })();
            let _ = tx.send(r);
        });
    }

    /// A muted sentence ending in a "Devices" link to that page.
    fn devices_link(&mut self, ui: &mut egui::Ui, before: &str) {
        let p = pal();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.label(muted(before));
            if ui.add(egui::Button::new(egui::RichText::new("Devices").color(p.accent)).frame(false)).clicked() {
                self.settings = Some(Section::Devices);
            }
            ui.label(muted("."));
        });
    }

    /// Shown on the Sync and Devices pages while the Sync plugin is off. True when it is off,
    /// so the page has nothing else to draw.
    fn sync_off_banner(&mut self, ui: &mut egui::Ui) -> bool {
        if self.on(Plugin::Sync) {
            return false;
        }
        let p = pal();
        let mut on = false;
        egui::Frame::new().fill(p.side).stroke(egui::Stroke::new(1.0_f32, p.line)).corner_radius(8).inner_margin(12).show(ui, |ui| {
            setting(ui, "Sync is off", "Turn the Sync plugin on to connect this vault.", |ui| {
                toggle(ui, &mut on);
            });
        });
        if on {
            self.set_plugin(Plugin::Sync, true);
        }
        true
    }

    /// A plugin's own options page.
    fn plugin_page(&mut self, ui: &mut egui::Ui, s: Section) {
        if let Some(pl) = s.plugin() {
            self.plugin_options(ui, pl);
        }
    }

    /// Settings › System: background sync and starting at login.
    fn system_section(&mut self, ui: &mut egui::Ui, result: &mut Result<()>) {
        let p = pal();
        let (where_, how) = if cfg!(windows) {
            ("in the notification area", "Click its icon to open a window again; right-click to sync now or quit.")
        } else if cfg!(target_os = "macos") {
            ("without a window or Dock icon", "Opening Emerald shows a window again.")
        } else {
            ("without a window", "Opening Emerald shows a window again.")
        };
        setting(
            ui,
            "Sync in the background",
            &format!("When you close the window, Emerald keeps your vaults in sync {where_}. {how}"),
            |ui| {
                if toggle(ui, &mut self.prefs.background_sync).changed() {
                    self.save_prefs();
                }
            },
        );
        if self.prefs.background_sync && !background::wanted(&self.prefs) {
            ui.label(egui::RichText::new("None of your vaults syncs with a server yet, so there is nothing to do in the background.").small().color(p.muted));
            ui.add_space(6.);
        }
        if self.prefs.host.is_some() && self.prefs.background_sync {
            ui.label(egui::RichText::new("This computer also keeps serving your other devices while the window is closed.").small().color(p.muted));
            ui.add_space(6.);
        }
        let desc = if self.prefs.background_sync {
            "Start Emerald when you log in to this computer. It starts syncing in the background, without opening a window."
        } else {
            "Open Emerald when you log in to this computer."
        };
        setting(ui, "Start at login", desc, |ui| {
            let mut on = login::enabled();
            if toggle(ui, &mut on).changed() {
                if let Err(e) = login::set(on) {
                    *result = Err(e);
                }
            }
        });
    }

    /// "This computer is the server": serve vaults to the other devices on this network.
    fn host_section(&mut self, ui: &mut egui::Ui, result: &mut Result<()>) {
        let p = pal();
        let Some(h) = self.prefs.host.clone() else {
            ui.label("Emerald keeps a second copy of your vaults in a folder on this computer and shares it with your other devices on the same network, like your phone. They sync whenever this computer is on with Emerald open.");
            ui.add_space(4.);
            ui.label(egui::RichText::new("Works on your home or office network. To sync from anywhere, run emerald-server on an always-on machine instead (see SERVER_SETUP.md).").small().color(p.muted));
            ui.add_space(8.);
            ui.label("Keep the shared copy in");
            if self.host_folder.is_empty() {
                self.host_folder = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("Emerald Server").display().to_string();
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.host_folder).desired_width(320.));
                if ui.button("Browse…").clicked() {
                    if let Some(f) = pick_folder(&self.host_folder) {
                        self.host_folder = f.display().to_string();
                    }
                }
            });
            ui.label(egui::RichText::new("Use a folder of its own, not this vault's folder.").small().color(p.muted));
            ui.add_space(8.);
            if primary(ui, "Turn on and sync this vault").clicked() {
                if let Err(e) = self.turn_on_host() {
                    *result = Err(e);
                }
            }
            return;
        };
        let lan = lan_address().map(|ip| format!("http://{ip}:{}", h.port));
        ui.label(egui::RichText::new("● This computer is serving your vaults").color(p.accent).strong());
        ui.label(muted(format!("Address for your other devices: {}", lan.as_deref().unwrap_or("(not on a network)"))));
        ui.add(egui::Label::new(muted(format!("Shared copy: {}", home_relative(&h.folder)))).truncate()).on_hover_text(plain_path(&h.folder).display().to_string());
        ui.add_space(6.);
        let here = sync::current(&self.vault).is_some_and(|(srv, _, _)| srv.contains(&format!("127.0.0.1:{}", h.port)));
        ui.horizontal(|ui| {
            if !here && primary(ui, "Sync this vault through it").clicked() {
                if let Err(e) = self.connect_to_host(&h) {
                    *result = Err(e);
                }
            }
            if ui.button("Turn off").on_hover_text("Stop offering vaults to other devices. The shared copy stays in its folder.").clicked() {
                self.prefs.host = None;
                self.save_prefs();
                self.say("The built-in server stops when you close Emerald");
            }
        });
    }
    fn turn_on_host(&mut self) -> Result<()> {
        let folder = PathBuf::from(self.host_folder.trim());
        ensure!(!folder.as_os_str().is_empty(), "Choose a folder for the shared copy");
        let canon = fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone());
        ensure!(!canon.starts_with(&self.vault.root) && !self.vault.root.starts_with(&canon), "Choose a folder outside this vault for the shared copy");
        let token = hex::encode(rand::random::<[u8; 24]>());
        let mut last = None;
        for port in 7878..7890 {
            let h = HostPrefs { folder: folder.clone(), token: token.clone(), port };
            match start_host(&h) {
                Ok(()) => {
                    self.prefs.host = Some(h.clone());
                    self.save_prefs();
                    self.connect_to_host(&h)?;
                    // Show the QR code for the phone straight away.
                    self.issue_code();
                    return Ok(());
                }
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| anyhow::anyhow!("No free port for the built-in server")))
    }
    /// Point this vault's sync at the built-in server, as a named vault called after its folder.
    fn connect_to_host(&mut self, h: &HostPrefs) -> Result<()> {
        let name = leaf_of(&self.vault.root);
        let c = sync::Connection { server: format!("http://127.0.0.1:{}", h.port), token: h.token.clone(), vault: Some(name.clone()) };
        sync::create_vault(&c.server, &c.token, &name)?;
        sync::configure(&self.vault, c)?;
        self.sync_state = SyncState::Idle;
        self.last_sync = None;
        self.sync_wanted = true;
        self.say(format!("Syncing \"{name}\" through this computer"));
        Ok(())
    }
    /// Make a pairing code for another device: from the built-in server directly, or by
    /// asking the server this vault syncs with.
    fn issue_code(&mut self) {
        self.issued = None;
        self.issue_rx = None;
        self.issued_vaults = None;
        if let Some((state, _)) = HOST.lock().unwrap().as_ref() {
            if sync::current(&self.vault).is_some_and(|(srv, _, _)| srv.starts_with("http://127.0.0.1:")) {
                self.issued = Some((state.pairing.issue(), Instant::now()));
                return;
            }
        }
        let Some(c) = sync::connection(&self.vault) else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        self.issue_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(sync::issue_pair(&c));
        });
    }
    /// The pairing code and address to type on the new device.
    fn issued_box(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        if let Some(rx) = &self.issue_rx {
            match rx.try_recv() {
                Ok(Ok(code)) => {
                    self.issued = Some((code, Instant::now()));
                    self.issue_rx = None;
                }
                Ok(Err(e)) => {
                    self.issue_rx = None;
                    self.fail(friendly(&e));
                }
                Err(_) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                    ui.label(muted("Asking the server for a code…"));
                }
            }
        }
        let Some((code, at)) = self.issued.clone() else { return };
        let left = emerald::PAIR_TTL.saturating_sub(at.elapsed());
        if left.is_zero() {
            self.issued = None;
            return;
        }
        let (server, vault) = sync::current(&self.vault).map(|c| (c.0, c.1)).unwrap_or_default();
        // For someone else, the link names their vault, never the one open here.
        let vault = match self.issued_vaults.as_deref() {
            None => vault,
            Some([only]) if !only.is_empty() => Some(only.clone()),
            Some(_) => None,
        };
        let local = server.starts_with("http://127.0.0.1:") || server.starts_with("http://localhost:");
        let address = match (local, lan_address()) {
            (true, Some(ip)) => format!("http://{ip}:{}", server.rsplit(':').next().unwrap_or("7878")),
            _ => server,
        };
        // A loopback address is useless to another device, so no QR code for it.
        let reachable = !address.starts_with("http://127.0.0.1:") && !address.starts_with("http://localhost:");
        let link = emerald::pair_link(&address, &code, vault.as_deref());
        let qr = reachable.then(|| {
            if self.qr.as_ref().is_none_or(|(l, _)| *l != link) {
                self.qr = Some((link.clone(), qr_texture(ui.ctx(), &link)));
            }
            self.qr.as_ref().map(|(_, t)| t.clone()).expect("just set")
        });
        ui.add_space(8.);
        egui::Frame::new().fill(p.side).stroke(egui::Stroke::new(1.0_f32, p.accent)).corner_radius(8).inner_margin(12).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                if let Some(t) = &qr {
                    ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(180.)).corner_radius(6))
                        .on_hover_text("Scan with Emerald on your phone: Settings › Sync › Scan QR code");
                    ui.add_space(12.);
                }
                ui.vertical(|ui| {
                    let how = if qr.is_some() {
                        "Scan the code with Emerald on your phone, or open Settings › Sync › Pair with a code on the new device and enter:"
                    } else {
                        "On the new device, open Settings › Sync › Pair with a code and enter:"
                    };
                    ui.label(egui::RichText::new(how).color(p.text));
                    ui.add_space(4.);
                    egui::Grid::new("pairing").num_columns(2).spacing([12., 6.]).show(ui, |ui| {
                        ui.label(muted("Address"));
                        ui.label(egui::RichText::new(&address).monospace().size(15.).color(p.text));
                        ui.end_row();
                        ui.label(muted("Code"));
                        ui.label(egui::RichText::new(&code).monospace().size(22.).strong().color(p.accent));
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        if ui.small_button("Copy both").clicked() {
                            ui.ctx().copy_text(format!("{address}  {code}"));
                        }
                        ui.label(egui::RichText::new(format!("Works once, for {} more min.", left.as_secs() / 60 + 1)).small().color(p.muted));
                    });
                    if !reachable {
                        ui.label(egui::RichText::new("This computer isn't on a network, so other devices can't reach it yet. Connect to Wi-Fi or a network cable.").small().color(p.amber));
                    }
                });
            });
        });
        ui.ctx().request_repaint_after(Duration::from_secs(20));
    }
    /// Show every problem with the sync form at once. True when there are none.
    fn show_problems(&mut self, problems: &[String]) -> bool {
        if problems.is_empty() {
            return true;
        }
        self.test_msg = Some((false, problems.join("\n")));
        false
    }
    fn sync_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, result: &mut Result<()>) {
        if self.sync_off_banner(ui) {
            return;
        }
        let p = pal();
        let current = sync::current(&self.vault);
        if let (Some((server, remote_vault, env)), false) = (&current, self.edit_server) {
            let (txt, col) = match &self.sync_state {
                SyncState::Syncing => ("Syncing…".to_owned(), p.muted),
                SyncState::Error(e) => (format!("Last sync failed: {e}"), p.red),
                _ => (format!("Synced {}", self.last_sync.map(ago).unwrap_or_else(|| "— waiting for first pass".into())), p.accent),
            };
            ui.label(egui::RichText::new(txt).color(col));
            let hosting = self.prefs.host.as_ref().filter(|h| server.contains(&format!("127.0.0.1:{}", h.port)));
            match (hosting, lan_address()) {
                (Some(h), Some(ip)) => ui.label(format!("Server: this computer · others connect to http://{ip}:{}", h.port)),
                (Some(_), None) => ui.label("Server: this computer"),
                _ => ui.label(format!("Server: {server}")),
            };
            ui.label(format!("Server vault: {}", remote_vault.as_deref().unwrap_or("main vault")));
            if *env {
                ui.label(muted("Set by the EMERALD_SERVER, EMERALD_TOKEN and EMERALD_VAULT environment variables."));
            }
            ui.label(muted("Changes from other computers arrive within seconds. Yours sync when you save, when you pause for a few seconds, and when files in the vault folder change."));
            ui.add_space(6.);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.busy(), egui::Button::new("Sync now")).clicked() {
                    if let Err(e) = self.sync(ctx) {
                        *result = Err(e);
                    }
                }
                if !env && ui.button("Change server…").clicked() {
                    self.edit_server = true;
                    self.server = server.clone();
                    self.server_vault = remote_vault.clone().unwrap_or_default();
                    self.server_vaults = None;
                    self.test_msg = None;
                }
                if !env && ui.button("Disconnect").on_hover_text("Stop syncing this vault. Your notes stay on this computer.").clicked() {
                    match sync::disconnect(&self.vault) {
                        Ok(()) => {
                            self.sync_state = SyncState::Off;
                            self.last_sync = None;
                            self.say("Sync turned off");
                        }
                        Err(e) => *result = Err(e),
                    }
                }
                if ui.button("Show log").clicked() {
                    self.show_log = true;
                }
            });
            if !*env {
                ui.add_space(6.);
                self.devices_link(ui, "To connect a phone or another computer, open ");
            }
            let conflicts = self.conflicts();
            if !conflicts.is_empty() {
                ui.add_space(10.);
                ui.label(egui::RichText::new(format!("{} {} a decision", plural(conflicts.len(), "conflict"), if conflicts.len() == 1 { "needs" } else { "need" })).color(p.amber).strong());
                ui.label(muted("Both sides edited these notes. Compare them and keep the version you want."));
                for c in conflicts {
                    ui.horizontal(|ui| {
                        ui.label(conflict_original(&c).map(|o| stem(&o).to_owned()).unwrap_or_default());
                        if ui.small_button("Compare…").clicked() {
                            self.compare = Some(c.clone());
                        }
                    });
                }
            }
            return;
        }
        ui.label(egui::RichText::new("Keep this vault the same on several computers").strong());
        ui.label(muted("Your notes sync through an Emerald server that you own: this computer, or one that is always on."));
        ui.add_space(8.);
        ui.horizontal(|ui| segmented(ui, &mut self.sync_mode, &[(0, "Pair with a code"), (1, "Address and token")]));
        ui.add_space(4.);
        self.devices_link(ui, "To let this computer be the server, open ");
        ui.add_space(6.);
        // Pairing: the address plus a one-time code; the token arrives by itself.
        if let Some(rx) = &self.pair_rx {
            if let Ok(r) = rx.try_recv() {
                self.pair_rx = None;
                match r {
                    Ok((token, list)) => {
                        self.secret = token;
                        self.pair_code.clear();
                        if let Some([only]) = list.as_deref() {
                            if self.server_vault.trim().is_empty() {
                                self.server_vault = only.clone();
                            }
                        }
                        self.server_vaults = list;
                        self.test_msg = Some((true, "Paired. Pick the vault to sync below, then press Connect.".into()));
                    }
                    Err(e) => self.test_msg = Some((false, friendly(&e))),
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        let paired = self.sync_mode == 0 && self.secret.trim().chars().count() >= 32;
        ui.label("Server address");
        let r = ui.add(egui::TextEdit::singleline(&mut self.server).hint_text(muted("e.g. 192.168.1.20:7878 or notes.example.org")).desired_width(360.));
        if r.changed() && paired {
            self.secret.clear();
        }
        if self.sync_mode == 0 {
            if !paired {
                ui.add_space(4.);
                ui.label("Pairing code");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.pair_code).hint_text(muted("K7QM-9XAT")).font(egui::TextStyle::Monospace).desired_width(140.));
                    let busy = self.pair_rx.is_some();
                    let ready = !self.server.trim().is_empty() && emerald::normalize_pair_code(&self.pair_code).len() == 8;
                    if ui.add_enabled(ready && !busy, egui::Button::new(egui::RichText::new(if busy { "Pairing…" } else { "Pair" }).color(p.on_accent).strong()).fill(p.accent)).clicked() {
                        self.server = sync::normalize_server(&self.server);
                        let (tx, rx) = mpsc::channel();
                        let (srv, code, c) = (self.server.clone(), self.pair_code.clone(), ctx.clone());
                        self.pair_rx = Some(rx);
                        self.test_msg = None;
                        std::thread::spawn(move || {
                            let r = sync::pair(&srv, &code).map(|t| {
                                let list = sync::vaults(&srv, &t).ok();
                                (t, list)
                            });
                            let _ = tx.send(r);
                            shell::wake(&c);
                        });
                    }
                });
                ui.label(egui::RichText::new("On a computer that already syncs, open Settings › Devices › Add another device. Or start the server with emerald-server --pair. A rented server shows its code in the shop.").small().color(p.muted));
                if self.edit_server && ui.button("Cancel").clicked() {
                    self.edit_server = false;
                    self.pair_code.clear();
                    self.test_msg = None;
                }
                if let Some((ok, m)) = &self.test_msg {
                    ui.add_space(4.);
                    ui.label(egui::RichText::new(m.as_str()).color(if *ok { p.accent } else { p.red }));
                }
                return;
            }
        } else {
            ui.add_space(4.);
            ui.label("Server token");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.secret).password(!self.show_secret).desired_width(300.));
                ui.checkbox(&mut self.show_secret, "Show");
            });
            ui.label(egui::RichText::new(format!("The EMERALD_TOKEN the server was started with, at least 32 characters ({} typed).", self.secret.chars().count())).small().color(p.muted));
        }
        ui.add_space(4.);
        ui.label("Server vault");
        ui.add(egui::TextEdit::singleline(&mut self.server_vault).hint_text(muted("Empty: the server's main vault")).desired_width(300.));
        if let Some(list) = &self.server_vaults {
            if list.is_empty() {
                ui.label(egui::RichText::new("The server has no named vaults yet. Type a name to create one.").small().color(p.muted));
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("On the server:").small().color(p.muted));
                    for n in list {
                        if ui.selectable_label(self.server_vault.trim() == n, n.as_str()).clicked() {
                            self.server_vault = n.clone();
                        }
                    }
                });
            }
        } else {
            ui.label(egui::RichText::new("Each server can hold several vaults. Press Test to list them.").small().color(p.muted));
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            let testing = self.test_rx.is_some();
            let problems = form_problems(&self.server, &self.secret);
            if ui.add_enabled(!testing, egui::Button::new(if testing { "Testing…" } else { "Test" })).clicked() && self.show_problems(&problems) {
                self.server = sync::normalize_server(&self.server);
                let (tx, rx) = mpsc::channel();
                let (s, t) = (self.server.trim().to_owned(), self.secret.trim().to_owned());
                let v = self.server_vault.trim().to_owned();
                let c = ctx.clone();
                self.test_msg = None;
                self.test_rx = Some(rx);
                std::thread::spawn(move || {
                    let r = sync::test(&s, &t, Some(&v)).map(|m| (m, sync::vaults(&s, &t).ok()));
                    let _ = tx.send(r);
                    shell::wake(&c);
                });
            }
            if primary(ui, "Connect").clicked() && self.show_problems(&problems) {
                self.server = sync::normalize_server(&self.server);
                let vault = Some(self.server_vault.trim().to_owned()).filter(|n| !n.is_empty());
                let c = sync::Connection { server: self.server.trim().to_owned(), token: self.secret.trim().to_owned(), vault };
                let created = match &c.vault {
                    // Named vaults are created on first connect, so they show up for other clients.
                    Some(n) => sync::create_vault(&c.server, &c.token, n),
                    None => Ok(()),
                };
                match created.and_then(|_| sync::configure(&self.vault, c)) {
                    Ok(()) => {
                        self.secret.clear();
                        self.edit_server = false;
                        self.sync_state = SyncState::Idle;
                        self.last_sync = None;
                        self.sync_wanted = true;
                        self.test_msg = None;
                        self.say("Sync connected");
                    }
                    Err(e) => self.test_msg = Some((false, friendly(&e))),
                }
            }
            if self.edit_server && ui.button("Cancel").clicked() {
                self.edit_server = false;
                self.secret.clear();
                self.test_msg = None;
            }
        });
        if let Some(rx) = &self.test_rx {
            if let Ok(r) = rx.try_recv() {
                self.test_msg = Some(match r {
                    Ok((m, list)) => {
                        self.server_vaults = list;
                        (true, format!("{m} Nothing is synced yet: press Connect to start."))
                    }
                    Err(e) => (false, friendly(&e)),
                });
                self.test_rx = None;
            }
        }
        if let Some((ok, m)) = &self.test_msg {
            ui.add_space(4.);
            ui.label(egui::RichText::new(m.as_str()).color(if *ok { p.accent } else { p.red }));
        }
    }

    /// Delete confirmation, move-to-folder and folder rename prompts.
    fn prompts(&mut self, ctx: &egui::Context, result: &mut Result<()>, backlinks_cur: &[String]) {
        // Deleting is safe without asking: the note goes to the Trash and the toast offers Undo.
        if let Some(name) = self.confirm_delete.take() {
            let linked = if name == self.doc.name { backlinks_cur.len() } else { self.backlinks_of(&name).len() };
            match self.delete_note(&name) {
                Ok(()) => self.undo_links = linked,
                Err(e) => *result = Err(e),
            }
        }
        if let Some((note, mut folder)) = self.move_win.take() {
            let mut keep = true;
            let mut go = false;
            let is_folder = note.ends_with('/');
            let name = if is_folder { note.trim_end_matches('/').rsplit('/').next().unwrap_or(&note).to_owned() } else { leaf(&note).to_owned() };
            let mut folders: Vec<String> = self.folders.iter().filter(|f| can_drop(&note, f)).map(|f| f.trim_end_matches('/').to_owned()).collect();
            folders.sort_by_key(|f| f.to_lowercase());
            let (_, close) = dialog(ctx, "move", if is_folder { "Move folder" } else { "Move note" }, 440., true, |ui| {
                ui.label(format!("Move \"{name}\" to folder"));
                let r = ui.add(egui::TextEdit::singleline(&mut folder).hint_text(muted("Folder, e.g. Projects/2026 (empty = top level)")).desired_width(340.));
                r.request_focus();
                go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.label(muted("Or pick one. You can also drag notes and folders onto a folder in the file list."));
                egui::ScrollArea::vertical().max_height(160.).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if can_drop(&note, "") && ui.small_button("Top level").clicked() {
                            folder.clear();
                            go = true;
                        }
                        for f in &folders {
                            if ui.small_button(f.as_str()).clicked() {
                                folder = f.clone();
                                go = true;
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    go |= primary(ui, "Move").clicked();
                    if ui.button("Cancel").clicked() {
                        keep = false
                    }
                });
            });
            keep &= !close;
            if go {
                let f = folder.trim().trim_matches('/');
                let into = if f.is_empty() { String::new() } else { format!("{f}/") };
                if let Err(e) = self.move_item(&note, &into) {
                    *result = Err(e);
                }
            } else if keep {
                self.move_win = Some((note, folder));
            }
        }
        if let Some((from, mut to)) = self.folder_rename.take() {
            let mut keep = true;
            let mut go = false;
            let (_, close) = dialog(ctx, "rename-folder", "Rename folder", 380., true, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut to).desired_width(300.));
                r.request_focus();
                go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.label(muted("Notes inside move with it. Short links like [[Note]] keep working; full paths are not rewritten."));
                ui.horizontal(|ui| {
                    go |= primary(ui, "Rename").clicked();
                    if ui.button("Cancel").clicked() {
                        keep = false
                    }
                });
            });
            keep &= !close;
            if go {
                if let Err(e) = self.rename_folder(&from, &to) {
                    *result = Err(e);
                }
            } else if keep {
                self.folder_rename = Some((from, to));
            }
        }
    }

    fn undo_toast(&mut self, ctx: &egui::Context, result: &mut Result<()>) {
        let Some((name, from, at)) = self.undo.clone() else {
            return;
        };
        if at.elapsed() > Duration::from_secs(10) {
            self.undo = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let p = pal();
        egui::Area::new(egui::Id::new("undo-toast")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_BOTTOM, [0., -40.]).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("Moved \"{}\" to Trash", leaf(&name)));
                    if self.undo_links > 0 {
                        ui.label(egui::RichText::new(format!("· {} {} to it", plural(self.undo_links, "note"), if self.undo_links == 1 { "links" } else { "link" })).color(p.amber));
                    }
                    if ui.add(egui::Button::new(egui::RichText::new("Undo").strong().color(p.accent))).clicked() {
                        self.undo = None;
                        if let Err(e) = self.restore(&name, &from) {
                            *result = Err(e);
                        }
                    }
                    if ui.add(egui::Button::new(muted("×")).frame(false)).clicked() {
                        self.undo = None;
                    }
                });
            });
        });
    }

    fn trash_window(&mut self, ctx: &egui::Context, result: &mut Result<()>) {
        if !self.trash {
            return;
        }
        let p = pal();
        let dir = self.vault.root.join(".trash");
        let mut items: Vec<String> = fs::read_dir(&dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        items.sort();
        items.reverse();
        let (_, close) = dialog(ctx, "trash", "Trash", 580., true, |ui| {
            if items.is_empty() {
                ui.label(muted("Trash is empty."));
            }
            egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                for f in &items {
                    let (name, when) = trash_entry(f).unwrap_or((f.clone(), String::new()));
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(230., 18.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_width(230.);
                            ui.add(egui::Label::new(stem(&name)).truncate()).on_hover_text(f);
                        });
                        ui.allocate_ui_with_layout(Vec2::new(110., 18.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_width(110.);
                            ui.label(muted(&when));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if self.trash_confirm.as_deref() == Some(f.as_str()) {
                                if ui.add(egui::Button::new(egui::RichText::new("Confirm delete").color(Color32::WHITE)).fill(p.red)).clicked() {
                                    if let Err(e) = fs::remove_file(dir.join(f)) {
                                        *result = Err(e.into());
                                    }
                                    self.trash_confirm = None;
                                }
                            } else if ui.small_button("Delete forever").clicked() {
                                self.trash_confirm = Some(f.clone());
                            }
                            if ui.small_button("Restore").clicked() {
                                if let Err(e) = self.restore(&name, &dir.join(f)) {
                                    *result = Err(e);
                                }
                            }
                        });
                    });
                }
            });
        });
        if close {
            self.trash = false;
            self.trash_confirm = None;
        }
    }

    fn compare_window(&mut self, ctx: &egui::Context, result: &mut Result<()>) {
        let Some(copy) = self.compare.clone() else {
            return;
        };
        let Some(orig) = conflict_original(&copy) else {
            self.compare = None;
            return;
        };
        let theirs = self.notes.get(&orig).cloned().unwrap_or_default();
        let mine = self.notes.get(&copy).cloned().unwrap_or_default();
        // Some(text): replace the note with it and trash the copy. The copy is the user's
        // own edit; the note under the original name is what the server had.
        let mut choice: Option<String> = None;
        let hunks = line_diff(&theirs, &mine);
        let nchanged = hunks.iter().filter(|h| matches!(h, Hunk::Changed { .. })).count();
        if self.merge_picks.len() != nchanged {
            self.merge_picks = vec![1; nchanged];
        }
        let p = pal();
        let (_, close) = dialog(ctx, "compare", &format!("Conflict: {}", stem(&orig)), 900., false, |ui| {
            ui.label(muted(format!(
                "This note was changed here and on another computer. {} differ{}. Pick a side for each, or keep both.",
                plural(nchanged, "part"),
                if nchanged == 1 { "s" } else { "" }
            )));
            ui.add_space(6.);
            let colw = (ui.available_width() - 12.) / 2.;
            egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() - 300.).max(160.)).show(ui, |ui| {
                let mut k = 0;
                let line = |ui: &mut egui::Ui, t: &str, fill: Color32, w: f32| {
                    egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(6, 1)).show(ui, |ui| {
                        ui.set_width(w - 12.);
                        ui.add(egui::Label::new(egui::RichText::new(if t.is_empty() { " " } else { t }).monospace().size(12.5).color(p.text)).wrap());
                    });
                };
                for h in &hunks {
                    match h {
                        Hunk::Same(v) => {
                            let show: Vec<&String> = if v.len() > 6 { v.iter().take(2).chain(v.iter().skip(v.len() - 2)).collect() } else { v.iter().collect() };
                            for (i, l) in show.iter().enumerate() {
                                if v.len() > 6 && i == 2 {
                                    ui.label(muted(format!("   … {} unchanged lines", v.len() - 4)).small());
                                }
                                ui.label(egui::RichText::new(if l.is_empty() { " " } else { l.as_str() }).monospace().size(12.5).color(p.muted));
                            }
                        }
                        Hunk::Changed { theirs: t, mine: m } => {
                            let pick = self.merge_picks[k];
                            ui.add_space(4.);
                            ui.horizontal_top(|ui| {
                                for (side, lines, fill, on) in [("Other computer", t, Color32::from_rgba_unmultiplied(220, 80, 80, 26), pick != 1), ("This computer", m, Color32::from_rgba_unmultiplied(46, 204, 113, 26), pick != 0)] {
                                    ui.vertical(|ui| {
                                        ui.set_width(colw);
                                        ui.label(egui::RichText::new(side).small().color(if on { p.text } else { p.muted }));
                                        if lines.is_empty() {
                                            ui.label(muted("(nothing here)").small());
                                        }
                                        for l in lines.iter() {
                                            line(ui, l, if on { fill } else { Color32::TRANSPARENT }, colw);
                                        }
                                    });
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(muted("Use").small());
                                segmented(ui, &mut self.merge_picks[k], &[(0, "Other computer"), (1, "This computer"), (2, "Both")]);
                            });
                            ui.add_space(6.);
                            k += 1;
                        }
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if primary(ui, "Save merged note").on_hover_text("Write the note with the parts you picked").clicked() {
                    choice = Some(merge_hunks(&hunks, &self.merge_picks));
                }
                if ui.button("Use other computer's version").clicked() {
                    choice = Some(theirs.clone());
                }
                if ui.button("Use this computer's version").clicked() {
                    choice = Some(mine.clone());
                }
                if ui.button("Decide later").on_hover_text("Leave both notes as they are").clicked() {
                    self.compare = None;
                }
            });
        });
        if let Some(text) = choice {
            let r = (|| -> Result<()> {
                self.save()?;
                if text != theirs {
                    atomic(&target(&self.vault.root, &orig)?, text.as_bytes())?;
                }
                let dir = self.vault.root.join(".trash");
                fs::create_dir_all(&dir)?;
                let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
                fs::rename(target(&self.vault.root, &copy)?, dir.join(format!("{stamp}-{}", copy.replace('/', "__"))))?;
                self.refresh()?;
                self.tabs.retain(|t| *t != copy);
                if self.doc.name == copy || self.doc.name == orig {
                    self.load(orig.clone())?;
                }
                self.say(format!("Resolved conflict in {}", leaf(&orig)));
                Ok(())
            })();
            if let Err(e) = r {
                *result = Err(e);
            }
            self.compare = None;
        } else if close {
            self.compare = None;
        }
        if self.compare.is_none() {
            self.merge_picks.clear();
        }
    }

    fn vault_window(&mut self, ctx: &egui::Context) {
        let Some(mut path) = self.vault_win.take() else {
            return;
        };
        let mut keep = true;
        let mut go = false;
        let mut open_now: Option<PathBuf> = None;
        let mut remove: Option<PathBuf> = None;
        let p = pal();
        let missing = !path.trim().is_empty() && !Path::new(path.trim()).is_dir();
        if self.vault_infos.is_none() {
            self.vault_infos = Some(self.prefs.recent.iter().filter(|v| v.is_dir()).map(|v| vault_info(v)).collect());
        }
        let infos = self.vault_infos.take().unwrap_or_default();
        let new_window = self.vault_win_new;
        let (title, hint) = if new_window {
            ("Open in a new window", "Click a vault to open it in a window of its own.")
        } else {
            ("Open a folder", "Click a vault to switch to it, or pick any folder of notes below.")
        };
        let (_, close) = dialog(ctx, "open-vault", title, 560., true, |ui| {
            ui.label(muted(hint));
            ui.add_space(6.);
            egui::ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                for v in &infos {
                    let here = v.path == self.vault.root;
                    let r = vault_card(ui, v, here);
                    if r.clicked() && (!here || new_window) {
                        open_now = Some(v.path.clone());
                    }
                    r.context_menu(|ui| {
                        if ui.button("Open in new window").clicked() {
                            shell::open_window(v.path.clone(), true);
                            keep = false;
                            ui.close_menu();
                        }
                        if ui.button("Reveal in file manager").clicked() {
                            reveal(&v.path);
                            ui.close_menu();
                        }
                        if ui.button("Remove or delete…").clicked() {
                            remove = Some(v.path.clone());
                            ui.close_menu();
                        }
                    });
                    ui.add_space(4.);
                }
            });
            ui.add_space(8.);
            ui.label(muted("Open any folder"));
            ui.horizontal(|ui| {
                if ui.button("Browse…").clicked() {
                    if let Some(f) = pick_folder(&path) {
                        path = f.display().to_string();
                        go = true;
                    }
                }
                let r = ui.add(egui::TextEdit::singleline(&mut path).hint_text(muted("/path/to/notes")).desired_width(ui.available_width() - 70.));
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !missing;
                if missing {
                    if primary(ui, "Create").on_hover_text("Create this folder and open it as a vault").clicked() {
                        let d = PathBuf::from(path.trim());
                        match fs::create_dir_all(&d) {
                            Ok(()) => open_now = Some(d),
                            Err(e) => self.fail(e),
                        }
                    }
                } else if ui.add_enabled(!path.trim().is_empty() && Path::new(path.trim()) != self.vault.root, egui::Button::new("Open")).clicked() {
                    go = true;
                }
            });
            if missing {
                ui.label(egui::RichText::new("That folder doesn't exist yet. Create makes it and opens it.").small().color(p.amber));
            }
        });
        self.vault_infos = Some(infos);
        if let Some(v) = remove {
            keep = false;
            self.ask_remove_vault(v);
        }
        if go && !missing {
            open_now = Some(PathBuf::from(path.trim()));
        }
        if let Some(d) = open_now {
            if std::mem::take(&mut self.vault_win_new) {
                shell::open_window(d, true);
            } else {
                self.go_to(d);
            }
        } else if keep && !close {
            self.vault_win = Some(path)
        }
        if self.vault_win.is_none() {
            self.vault_infos = None;
            self.vault_win_new = false;
        }
    }
    /// Pick a vault to open in a new window.
    fn new_window(&mut self) {
        self.vault_win = Some(String::new());
        self.vault_win_new = true;
    }

    /// The first note in a new vault: opened right away so there's something to type into.
    fn write_welcome_note(&mut self) -> Result<()> {
        let name = "Welcome.md".to_owned();
        let text = "Everything you write here is saved as a plain Markdown file, so other apps can open it too.\n\n## Try it\n\n- Type below this list. Notes save on their own.\n- Press Enter at the end of this line to add a bullet.\n- Type two square brackets to link a note, like [[Ideas]]. Clicking a link to a note that doesn't exist yet creates it.\n- Press Ctrl+K to find a note or run any command.\n\n## Next\n\n- [ ] Rename this note by clicking its title\n- [ ] Create a note with Ctrl+N\n- [ ] Set up sync later in Settings, if you want these notes on another computer\n";
        atomic(&target(&self.vault.root, &name)?, text.as_bytes())?;
        self.refresh()?;
        self.open(name)
    }
    fn tour_window(&mut self, ctx: &egui::Context, _result: &mut Result<()>) {
        let Some(step) = self.tour else {
            return;
        };
        // Tips wait while a dialog is open.
        if self.welcome || self.setup.is_some() || self.settings.is_some() || self.vault_win.is_some() || self.compare.is_some() || self.trash || self.show_log || self.palette {
            return;
        }
        // Two tips, shown once a note is open, pointing at what they describe.
        const STEPS: [(&str, &str, usize); 2] = [
            ("Just start typing", "Your note saves on its own. Type [[ to link another note; lists continue when you press Enter. Click the title to rename.", 4),
            ("Find anything", "Ctrl+K jumps to any note or runs any command. Your notes and folders are listed here; right-click one for more.", 1),
        ];
        let p = pal();
        let step = step.min(STEPS.len() - 1);
        // Index 4 is "the editor" and needs no highlight.
        let target = if STEPS[step].2 == 4 { None } else { self.tour_rects[STEPS[step].2].or(self.tour_rects[0]) };
        if let Some(r) = target {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("tour-spot")));
            painter.rect_stroke(r.shrink(2.), 8., egui::Stroke::new(2.5_f32, p.accent), egui::StrokeKind::Inside);
        }
        let screen = ctx.screen_rect();
        let pos = match (STEPS[step].2, target) {
            // The writing tip sits in the editor's bottom corner, clear of the text.
            (4, _) => Pos2::new(screen.right() - 340., screen.bottom() - 190.),
            (1, Some(r)) => Pos2::new((r.right() + 12.).min(screen.right() - 320.), r.top() + 60.),
            // Below the title, or inside the highlight when it fills the editor.
            (_, Some(r)) => Pos2::new((r.left() + 20.).min(screen.right() - 340.), if r.bottom() + 180. > screen.bottom() { r.top() + 20. } else { r.bottom() + 12. }),
            _ => Pos2::new(60., 60.),
        };
        let mut next = Some(step);
        egui::Window::new(format!("tour{step}")).title_bar(false).resizable(false).fixed_pos(pos).fixed_size([300., 0.]).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.label(muted(format!("Tip {} of {}", step + 1, STEPS.len())));
            ui.label(egui::RichText::new(STEPS[step].0).strong().size(16.));
            ui.label(STEPS[step].1);
            ui.add_space(6.);
            ui.horizontal(|ui| {
                if step + 1 == STEPS.len() {
                    if primary(ui, "Got it").clicked() {
                        next = None;
                        self.focus_editor = true;
                    }
                } else if primary(ui, "Next").clicked() {
                    next = Some(step + 1);
                }
                if step + 1 < STEPS.len() && ui.add(egui::Button::new(muted("Skip")).frame(false)).clicked() {
                    next = None;
                    self.focus_editor = true;
                }
            });
        });
        self.tour = next;
    }
}

// ---------------------------------------------------------------- plugins

/// Where File recovery keeps its snapshots: beside the app's settings, outside every vault.
fn snapshots_base() -> Option<PathBuf> {
    config_dir().map(|d| d.join("snapshots"))
}
/// A text field in a plugin's options. Says whether it changed.
fn option_field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) -> bool {
    ui.horizontal(|ui| {
        ui.add_sized([150., 20.], egui::Label::new(egui::RichText::new(label).color(pal().text)));
        ui.add(egui::TextEdit::singleline(value).hint_text(muted(hint)).desired_width(ui.available_width().min(260.))).changed()
    })
    .inner
}

impl Notebook {
    fn open_palette(&mut self, mode: PalMode) {
        self.palette = true;
        self.pal_mode = mode;
        self.pal_query.clear();
        self.pal_sel = 0;
    }
    fn set_plugin(&mut self, pl: Plugin, on: bool) {
        self.prefs.plugins.set(pl, on);
        save_json(prefs_file(), &self.prefs);
        if !on {
            // Let go of what the plugin held.
            match pl {
                Plugin::Graph => {
                    if self.view == View::Graph {
                        self.view = View::Edit;
                    }
                    self.gpos = BTreeMap::new();
                }
                Plugin::PagePreview => self.peek = None,
                Plugin::Slides => self.slide = None,
                Plugin::SlashCommands => self.slash = None,
                Plugin::FileRecovery => {
                    self.recovery = None;
                    self.snapped = BTreeMap::new();
                }
                Plugin::NoteComposer => self.extract = None,
                Plugin::Workspaces => self.ws_name = None,
                Plugin::CommandPalette if self.pal_mode == PalMode::All => self.palette = false,
                _ => {}
            }
        }
        self.say(format!("{} is {}", pl.name(), if on { "on" } else { "off" }));
    }
    // ---------------- daily notes, unique notes, random note, bookmarks, workspaces
    fn open_daily(&mut self) -> Result<()> {
        let name = self.prefs.plugins.daily_name(chrono::Local::now());
        let fresh = !self.notes.contains_key(&name);
        self.open(name)?;
        let tpl = self.prefs.plugins.daily_template.trim().to_owned();
        if fresh && self.doc.text.is_empty() && !tpl.is_empty() {
            match self.notes.get(&note_name(&tpl)) {
                Some(t) => {
                    self.doc.text = self.prefs.plugins.fill(t, leaf(&self.doc.name), chrono::Local::now());
                    self.doc.dirty = true;
                    self.last_edit = Some(Instant::now());
                }
                None => self.fail(format!("The daily note template \"{tpl}\" wasn't found. Check Settings › Daily notes.")),
            }
        }
        Ok(())
    }
    fn new_unique(&mut self) -> Result<()> {
        let base = self.prefs.plugins.unique_name(chrono::Local::now());
        let mut name = base.clone();
        let mut i = 1;
        while self.notes.contains_key(&name) || self.tabs.contains(&name) {
            name = format!("{} {i}.md", stem(&base));
            i += 1;
        }
        self.open(name)
    }
    fn open_random(&mut self) -> Result<()> {
        use rand::seq::IteratorRandom;
        match self.notes.keys().filter(|n| **n != self.doc.name).choose(&mut rand::thread_rng()).cloned() {
            Some(n) => self.open(n),
            None => {
                self.say("There's no other note to open yet.");
                Ok(())
            }
        }
    }
    fn toggle_bookmark(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        if self.bookmarks.iter().any(|b| b == name) {
            self.bookmarks.retain(|b| b != name);
            self.say(format!("Removed the bookmark of {}", leaf(name)));
        } else {
            self.bookmarks.push(name.to_owned());
            self.say(format!("Bookmarked {}. Find it under Bookmarks in the sidebar.", leaf(name)));
        }
    }
    fn load_workspace(&mut self, name: &str) -> Result<()> {
        let Some(w) = self.workspaces.get(name).cloned() else {
            return Ok(());
        };
        self.save()?;
        self.tabs = w.tabs.into_iter().filter(|t| self.notes.contains_key(t)).collect();
        self.sidebar = w.sidebar;
        self.hide_links = w.hide_links;
        self.view = View::Edit;
        self.peek = None;
        match if self.tabs.contains(&w.active) { Some(w.active) } else { self.tabs.last().cloned() } {
            Some(a) => self.load(a)?,
            None => {
                self.doc = Document::default();
                self.title.clear();
            }
        }
        self.say(format!("Workspace {name}"));
        Ok(())
    }
    // ---------------- editing helpers: templates, slash commands, note composer
    /// Replace the chars `range` of the open note with `text` and put the cursor after it,
    /// or where `text` holds the cursor marker.
    fn insert_text(&mut self, range: (usize, usize), text: &str) {
        let (at, text) = match text.find(plugins::CURSOR) {
            Some(i) => (text[..i].chars().count(), text.replacen(plugins::CURSOR, "", 1)),
            None => (text.chars().count(), text.to_owned()),
        };
        let chars: Vec<char> = self.doc.text.chars().collect();
        let a = range.0.min(chars.len());
        let b = range.1.clamp(a, chars.len());
        let mut out: String = chars[..a].iter().collect();
        out.push_str(&text);
        out.extend(chars[b..].iter());
        self.doc.text = out;
        self.doc.dirty = true;
        self.last_edit = Some(Instant::now());
        self.last_sel = Some((a + at, a + at));
        self.cursor_to = Some(a + at);
        if self.view == View::Preview {
            self.view = View::Edit;
        }
    }
    fn insert_template(&mut self, name: &str) -> Result<()> {
        let Some(t) = self.notes.get(name).cloned() else {
            anyhow::bail!("The template \"{}\" wasn't found", stem(name));
        };
        if self.doc.name.is_empty() {
            self.new_note("")?;
        }
        let filled = self.prefs.plugins.fill(&t, leaf(&self.doc.name), chrono::Local::now());
        let end = self.doc.text.chars().count();
        let sel = self.last_sel.unwrap_or((end, end));
        self.insert_text(sel, &filled);
        self.say(format!("Inserted the template {}", leaf(name)));
        Ok(())
    }
    /// Run the slash command `i`, replacing the `/command` typed at chars `start..end`.
    fn run_slash(&mut self, i: usize, start: usize, end: usize) {
        let (id, _, text) = plugins::SLASH[i];
        let pp = &self.prefs.plugins;
        let now = chrono::Local::now();
        let text = match id {
            "date" => plugins::stamp(now, &pp.template_date, "%Y-%m-%d"),
            "time" => plugins::stamp(now, &pp.template_time, "%H:%M"),
            _ => text.to_owned(),
        };
        self.insert_text((start, end), &text);
        if id == "template" {
            if self.on(Plugin::Templates) {
                self.open_palette(PalMode::Template);
            } else {
                self.fail("Turn on the Templates plugin in Settings › Core plugins to insert templates.");
            }
        }
    }
    /// Note composer: append the open note to `into`, then move the open note to the Trash.
    fn merge_into(&mut self, into: &str) -> Result<()> {
        ensure!(!self.doc.name.is_empty() && into != self.doc.name, "Open the note to merge first");
        self.save()?;
        let from = self.doc.name.clone();
        let theirs = self.notes.get(into).cloned().unwrap_or_default();
        if self.on(Plugin::FileRecovery) && !theirs.trim().is_empty() {
            self.snapshot_of(into, &theirs, Duration::ZERO);
        }
        let mine = self.doc.text.trim().to_owned();
        let merged = if theirs.trim().is_empty() { format!("{mine}\n") } else { format!("{}\n\n{mine}\n", theirs.trim_end()) };
        let path = target(&self.vault.root, into)?;
        atomic(&path, merged.as_bytes())?;
        self.files.insert(into.to_owned(), digest(merged.as_bytes()));
        if let Some(t) = file_times(&path) {
            self.times.insert(into.to_owned(), t);
        }
        self.notes.insert(into.to_owned(), merged);
        self.delete_note(&from)?;
        self.undo = None;
        self.open(into.to_owned())?;
        self.say(format!("Merged {} into {}. The original is in the Trash.", leaf(&from), leaf(into)));
        Ok(())
    }
    /// Note composer: move the chars `sel` of the open note into a new note `name` and
    /// link to it where they were.
    fn extract_note(&mut self, name: &str, sel: (usize, usize)) -> Result<()> {
        let name = name.trim().trim_matches('/');
        ensure!(!name.is_empty(), "Type a name for the new note");
        let folder = folder_of(&self.doc.name).to_owned();
        let new = note_name(&if name.contains('/') { name.to_owned() } else { format!("{folder}{name}") });
        ensure!(!self.notes.contains_key(&new) && new != self.doc.name, "A note called \"{}\" already exists", stem(&new));
        let chars: Vec<char> = self.doc.text.chars().collect();
        let (a, b) = (sel.0.min(chars.len()), sel.1.min(chars.len()));
        ensure!(a < b, "Select the text to extract first");
        let part: String = chars[a..b].iter().collect::<String>().trim().to_owned() + "\n";
        let path = target(&self.vault.root, &new)?;
        ensure!(!path.exists(), "A file called \"{}\" already exists", stem(&new));
        atomic(&path, part.as_bytes())?;
        self.files.insert(new.clone(), digest(part.as_bytes()));
        if let Some(t) = file_times(&path) {
            self.times.insert(new.clone(), t);
        }
        self.notes.insert(new.clone(), part);
        let link = format!("[[{}]]", self.link_text(&new));
        self.insert_text((a, b), &link);
        self.say(format!("Moved the selection into {} and linked it", leaf(&new)));
        Ok(())
    }
    fn plugin_prompts(&mut self, ctx: &egui::Context, result: &mut Result<()>) {
        if let Some((mut name, sel)) = self.extract.take() {
            let mut keep = true;
            let mut go = false;
            let (_, close) = dialog(ctx, "extract", "Extract selection to new note", 420., true, |ui| {
                ui.label(muted("The selected text moves into the new note, and a link to it takes its place."));
                ui.add_space(4.);
                let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text(muted("Name of the new note")).desired_width(f32::INFINITY));
                r.request_focus();
                go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    go |= primary(ui, "Extract").clicked();
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            keep &= !close;
            if go {
                match self.extract_note(&name, sel) {
                    Ok(()) => {}
                    Err(e) => {
                        *result = Err(e);
                        self.extract = Some((name, sel));
                    }
                }
            } else if keep {
                self.extract = Some((name, sel));
            }
        }
        if let Some(mut name) = self.ws_name.take() {
            let mut keep = true;
            let mut go = false;
            let (_, close) = dialog(ctx, "workspace", "Save workspace", 380., true, |ui| {
                ui.label(muted("Saves the open tabs and which panels show. Load it again from the command palette."));
                ui.add_space(4.);
                let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text(muted("e.g. Writing")).desired_width(f32::INFINITY));
                r.request_focus();
                go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    go |= primary(ui, "Save").clicked();
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            keep &= !close;
            let n = name.trim().to_owned();
            if go && !n.is_empty() {
                let w = Workspace { tabs: self.tabs.clone(), active: self.doc.name.clone(), sidebar: self.sidebar, hide_links: self.hide_links };
                self.workspaces.insert(n.clone(), w);
                self.say(format!("Saved workspace {n}"));
            } else if keep {
                self.ws_name = Some(name);
            }
        }
    }
    // ---------------- file recovery
    fn snapshot_of(&mut self, note: &str, text: &str, every: Duration) {
        let Some(dir) = snapshots_base().map(|b| plugins::snapshot_dir(&b, &self.vault.root, note)) else {
            return;
        };
        let keep = Duration::from_secs(86_400 * u64::from(self.prefs.plugins.recovery_days.max(1)));
        match plugins::snapshot(&dir, text, SystemTime::now(), every, keep) {
            Ok(_) => {
                self.snapped.insert(note.to_owned(), Instant::now());
            }
            Err(e) => self.log_line(format!("file recovery: {e:#}")),
        }
    }
    fn snapshot_note(&mut self, text: &str, every: Duration) {
        let n = self.doc.name.clone();
        self.snapshot_of(&n, text, every);
    }
    fn open_recovery(&mut self) {
        if self.doc.name.is_empty() {
            return;
        }
        let list = snapshots_base().map(|b| plugins::snapshots(&plugins::snapshot_dir(&b, &self.vault.root, &self.doc.name))).unwrap_or_default();
        let text = list.first().and_then(|(_, p)| fs::read_to_string(p).ok()).unwrap_or_default();
        self.recovery = Some((list, 0, text));
    }
    fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some((list, mut sel, mut text)) = self.recovery.take() else {
            return;
        };
        let p = pal();
        let mut restore = false;
        let mut pick: Option<usize> = None;
        let (_, close) = dialog(ctx, "recovery", &format!("Earlier versions of {}", leaf(&self.doc.name)), 760., true, |ui| {
            if list.is_empty() {
                ui.label(muted(format!(
                    "No earlier versions yet. When you change this note, Emerald keeps the version before, at most every {} minutes, for {} days.",
                    self.prefs.plugins.recovery_minutes.max(1),
                    self.prefs.plugins.recovery_days.max(1)
                )));
                return;
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(210.);
                    egui::ScrollArea::vertical().id_salt("snapshots").max_height(380.).show(ui, |ui| {
                        for (i, (t, _)) in list.iter().enumerate() {
                            let when = plugins::snapshot_time(*t).format("%a %e %b %Y, %H:%M").to_string();
                            if ui.selectable_label(i == sel, when).clicked() && i != sel {
                                pick = Some(i);
                            }
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::Frame::new().fill(p.side).corner_radius(6).inner_margin(10).show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("snapshot-text").max_height(340.).auto_shrink([false, false]).show(ui, |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&text).monospace().size(12.5).color(p.text)).wrap());
                        });
                    });
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        restore = primary(ui, "Restore this version").on_hover_text("Put this text in the editor. The current text is kept as a snapshot first.").clicked();
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                    });
                });
            });
        });
        if let Some(i) = pick {
            sel = i;
            text = list.get(i).and_then(|(_, f)| fs::read_to_string(f).ok()).unwrap_or_default();
        }
        if restore {
            let current = self.doc.text.clone();
            if !current.trim().is_empty() {
                self.snapshot_note(&current, Duration::ZERO);
            }
            let when = list.get(sel).map(|(t, _)| plugins::snapshot_time(*t).format("%e %b, %H:%M").to_string()).unwrap_or_default();
            let end = self.doc.text.chars().count();
            self.insert_text((0, end), &text.replace(plugins::CURSOR, ""));
            // Put the cursor at the start, not after the whole text.
            self.cursor_to = Some(0);
            self.say(format!("Restored the version from {}", when.trim()));
            return;
        }
        if !close {
            self.recovery = Some((list, sel, text));
        }
    }
    // ---------------- side panel tabs
    fn footnotes_tab(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let notes = plugins::footnotes(&self.doc.text);
        if notes.is_empty() {
            ui.label(muted("No footnotes. Write text[^1] and, on its own line, [^1]: the note.").small());
        }
        for (label, def) in notes {
            ui.horizontal_top(|ui| {
                ui.label(egui::RichText::new(format!("[{label}]")).color(p.accent));
                match def {
                    Some(d) => ui.label(egui::RichText::new(d).color(p.text)),
                    None => ui.label(egui::RichText::new("Not defined yet").color(p.amber)),
                };
            });
            ui.add_space(4.);
        }
    }
    fn properties_tab(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let props = plugins::properties(&self.doc.text);
        if props.is_empty() {
            ui.label(muted("No properties. Start the note with --- lines holding key: value pairs.").small());
        }
        egui::Grid::new("props").num_columns(2).spacing([12., 6.]).show(ui, |ui| {
            for (k, v) in props {
                ui.label(egui::RichText::new(k).color(p.muted));
                ui.label(egui::RichText::new(if v.is_empty() { "—".to_owned() } else { v }).color(p.text));
                ui.end_row();
            }
        });
    }
    // ---------------- slides
    fn slides_view(&mut self, ui: &mut egui::Ui, at: usize) {
        let p = pal();
        let slides = plugins::slides(&wiki_to_md(&strip_block_ids(strip_front_matter(&self.doc.text))));
        let n = slides.len().max(1);
        let mut i = at.min(n - 1);
        let (next, prev, first, last, esc) = ui.input_mut(|inp| {
            (
                inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) || inp.consume_key(egui::Modifiers::NONE, egui::Key::Space) || inp.consume_key(egui::Modifiers::NONE, egui::Key::PageDown),
                inp.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) || inp.consume_key(egui::Modifiers::NONE, egui::Key::PageUp),
                inp.consume_key(egui::Modifiers::NONE, egui::Key::Home),
                inp.consume_key(egui::Modifiers::NONE, egui::Key::End),
                inp.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        let mut close = esc;
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(svg("slides")).tint(p.muted).fit_to_exact_size(Vec2::splat(16.)));
            ui.label(egui::RichText::new(leaf(&self.doc.name)).strong().color(p.text));
            ui.label(muted(format!("Slide {} of {n}", i + 1)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Exit (Esc)").clicked() {
                    close = true;
                }
                if ui.add_enabled(i + 1 < n, egui::Button::new("Next ›")).clicked() {
                    i += 1;
                }
                if ui.add_enabled(i > 0, egui::Button::new("‹ Back")).clicked() {
                    i -= 1;
                }
            });
        });
        ui.separator();
        if next {
            i = (i + 1).min(n - 1);
        }
        if prev {
            i = i.saturating_sub(1);
        }
        if first {
            i = 0;
        }
        if last {
            i = n - 1;
        }
        egui::ScrollArea::vertical().id_salt(("slide", i)).auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(ui.available_height() * 0.06);
            centered(ui, 900., |ui| {
                reading_style(ui);
                // Larger text, so the slide reads from across a room.
                for f in ui.style_mut().text_styles.values_mut() {
                    f.size *= 1.6;
                }
                match slides.get(i) {
                    Some(s) => {
                        ui.push_id(("slide-md", i), |ui| show_markdown(ui, &mut self.cache, s, false));
                    }
                    None => {
                        ui.label(muted("This note is empty. Write slides separated by lines holding only ---."));
                    }
                }
            });
        });
        self.slide = if close { None } else { Some(i) };
    }
    // ---------------- Settings › Core plugins
    fn plugins_section(&mut self, ui: &mut egui::Ui) {
        let p = pal();
        ui.add(egui::TextEdit::singleline(&mut self.plugin_query).hint_text(muted("Search plugins…")).margin(egui::Margin::symmetric(8, 5)).desired_width(f32::INFINITY));
        let count = Plugin::ALL.iter().filter(|x| self.on(**x)).count();
        ui.label(egui::RichText::new(format!("{count} of {} on", Plugin::ALL.len())).small().color(p.muted));
        ui.add_space(8.);
        let q = self.plugin_query.trim().to_lowercase();
        let mut any = false;
        for pl in Plugin::ALL {
            if !q.is_empty() && !pl.name().to_lowercase().contains(&q) && !pl.desc().to_lowercase().contains(&q) {
                continue;
            }
            any = true;
            let mut on = self.on(pl);
            let mut changed = false;
            let mut gear = false;
            setting(ui, pl.name(), pl.desc(), |ui| {
                changed = toggle(ui, &mut on).changed();
                if pl.has_options() {
                    ui.add_enabled_ui(on, |ui| {
                        gear = ib(ui, "set", "Options", false).clicked();
                    });
                }
            });
            if changed {
                self.set_plugin(pl, on);
            }
            if gear {
                if let Some(sec) = page(pl) {
                    self.settings = Some(sec);
                }
            }
        }
        if !any {
            ui.label(muted(format!("No plugin matches \"{}\".", self.plugin_query.trim())));
        }
    }
    fn plugin_options(&mut self, ui: &mut egui::Ui, pl: Plugin) {
        let p = pal();
        let now = chrono::Local::now();
        let before = self.prefs.plugins.clone();
        let bad = |ui: &mut egui::Ui, fmt: &str| {
            if !plugins::valid_format(fmt) {
                ui.label(egui::RichText::new("That isn't a valid date format; the default is used.").small().color(p.red));
            }
        };
        let pp = &mut self.prefs.plugins;
        match pl {
            Plugin::DailyNotes => {
                option_field(ui, "Folder", &mut pp.daily_folder, "Top level");
                option_field(ui, "Date format", &mut pp.daily_format, "%Y-%m-%d");
                bad(ui, &pp.daily_format);
                option_field(ui, "Template", &mut pp.daily_template, "e.g. Templates/Daily");
                ui.label(muted(format!("Today's note: {}", stem(&pp.daily_name(now)))).small());
                ui.label(muted("Formats use %Y year, %m month, %d day, %A weekday, %B month name.").small());
            }
            Plugin::Templates => {
                option_field(ui, "Templates folder", &mut pp.templates_folder, "Templates");
                option_field(ui, "{{date}} format", &mut pp.template_date, "%Y-%m-%d");
                bad(ui, &pp.template_date);
                option_field(ui, "{{time}} format", &mut pp.template_time, "%H:%M");
                bad(ui, &pp.template_time);
                ui.label(muted("In a template, {{title}} becomes the note's name and {{date}} and {{time}} the current date and time. {{date:%A}} picks its own format.").small());
            }
            Plugin::UniqueNote => {
                option_field(ui, "Folder", &mut pp.unique_folder, "Top level");
                option_field(ui, "Name format", &mut pp.unique_format, "%Y%m%d%H%M");
                bad(ui, &pp.unique_format);
                ui.label(muted(format!("A note created now: {}", stem(&pp.unique_name(now)))).small());
            }
            Plugin::FileRecovery => {
                ui.horizontal(|ui| {
                    ui.add_sized([150., 20.], egui::Label::new(egui::RichText::new("Snapshot at most every").color(p.text)));
                    ui.add(egui::DragValue::new(&mut pp.recovery_minutes).range(1..=240).suffix(" min"));
                });
                ui.horizontal(|ui| {
                    ui.add_sized([150., 20.], egui::Label::new(egui::RichText::new("Keep snapshots for").color(p.text)));
                    ui.add(egui::DragValue::new(&mut pp.recovery_days).range(1..=365).suffix(" days"));
                });
                ui.label(muted("Snapshots are kept on this computer, outside the vault, and never synced. Restore one from a note's ••• menu.").small());
            }
            _ => {}
        }
        if self.prefs.plugins != before {
            save_json(prefs_file(), &self.prefs);
        }
    }
}

// ---------------------------------------------------------------- vaults

/// Where new and downloaded vaults go by default: the chosen folder, else `Documents/Emerald Vaults`.
fn vaults_home() -> PathBuf {
    chosen_vaults_folder().unwrap_or_else(|| dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("Emerald Vaults"))
}
fn pick_folder(start: &str) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new();
    let start = Path::new(start.trim());
    if let Some(dir) = start.ancestors().find(|a| a.is_dir()) {
        d = d.set_directory(dir);
    }
    d.pick_folder()
}
fn is_empty_dir(p: &Path) -> bool {
    match fs::read_dir(p) {
        Ok(mut d) => d.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}
fn human_size(b: u64) -> String {
    match b {
        0..=1023 => format!("{b} B"),
        1024..=1_048_575 => format!("{:.0} KB", b as f64 / 1024.),
        _ => format!("{:.1} MB", b as f64 / 1_048_576.),
    }
}
/// Check that every file in a folder can be opened and synced, before importing it.
fn scan_folder(root: &Path) -> Result<Scan> {
    ensure!(root.is_dir(), "Choose a folder that exists on this computer");
    let mut s = Scan { files: 0, notes: 0, bytes: 0, problems: Vec::new(), obsidian: root.join(".obsidian").is_dir(), links: 0, broken: Vec::new() };
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut others: std::collections::BTreeSet<String> = Default::default();
    let entries = walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'));
    for entry in entries {
        let e = match entry {
            Ok(e) => e,
            Err(err) => {
                s.problems.push(err.to_string());
                continue;
            }
        };
        let rel = e.path().strip_prefix(root).unwrap_or(e.path());
        let Some(n) = rel.to_str().map(|n| n.replace(std::path::MAIN_SEPARATOR, "/")) else {
            s.problems.push(format!("{}: the name isn't valid Unicode", rel.display()));
            continue;
        };
        if e.path_is_symlink() {
            s.problems.push(format!("{n}: symbolic links can't be synced"));
            continue;
        }
        if !e.file_type().is_file() {
            continue;
        }
        if target(root, &n).is_err() {
            s.problems.push(format!("{n}: rename it without < > : \" \\ | ? * and without a dot or space at the end"));
            continue;
        }
        let len = e.metadata().map(|m| m.len()).unwrap_or(0);
        if len > 64 * 1024 * 1024 {
            s.problems.push(format!("{n}: larger than the 64 MB sync limit"));
            continue;
        }
        if n.ends_with(".md") {
            match fs::read_to_string(e.path()) {
                Ok(t) => {
                    texts.insert(n.clone(), t);
                }
                Err(_) => {
                    s.problems.push(format!("{n}: not UTF-8 text"));
                    continue;
                }
            }
            s.notes += 1;
        } else {
            others.insert(leaf_file(&n).to_lowercase());
        }
        s.files += 1;
        s.bytes += len;
    }
    // Check every link the way Emerald will follow it, so nothing breaks unnoticed.
    let idx = Links::new(texts.keys());
    for (n, t) in &texts {
        for raw in raw_links(t) {
            let (Some(target), _) = split_target(raw) else { continue };
            s.links += 1;
            // `![[diagram.png]]` and `[[report.pdf]]` point at attachments, not notes.
            if let Some(file) = attachment(raw) {
                if !others.contains(&leaf_file(file).to_lowercase()) {
                    s.broken.push((n.clone(), raw.to_owned()));
                }
                continue;
            }
            if !idx.exists(&idx.resolve(n, &target)) {
                s.broken.push((n.clone(), raw.to_owned()));
            }
        }
    }
    Ok(s)
}

impl Notebook {
    /// Open another vault in place of this one.
    /// Show another vault: in this window, or by bringing forward the window that has it.
    fn go_to(&mut self, p: PathBuf) {
        if shell::open_elsewhere(&self.vault.root, &p) {
            shell::open_window(p, false);
        } else if let Err(e) = self.switch_to(p, false) {
            self.fail(e);
        }
    }
    fn switch_to(&mut self, p: PathBuf, sync_now: bool) -> Result<()> {
        self.vault_infos = None;
        self.save()?;
        let mut nb = Notebook::new(p)?;
        nb.secondary = self.secondary;
        nb.viewport = self.viewport;
        nb.log = std::mem::take(&mut self.log);
        nb.show_log = self.show_log;
        // Opening another vault doesn't check for updates again or forget a found one.
        nb.last_update_check = self.last_update_check;
        nb.update = self.update.take();
        nb.update_check = self.update_check.take();
        nb.update_job = self.update_job.take();
        if sync_now && nb.sync_state != SyncState::Off {
            nb.sync_wanted = true;
        }
        nb.say("Vault opened");
        *self = nb;
        Ok(())
    }
    fn start_setup(&mut self, kind: SetupKind) {
        let from_env = sync::current(&self.vault).is_some_and(|c| c.2);
        let has_server = sync::connection(&self.vault).is_some() && !from_env;
        let mut st = VaultSetup {
            kind,
            folder: String::new(),
            name: String::new(),
            name_edited: false,
            folder_edited: false,
            sync: kind != SetupKind::New || has_server,
            same_server: has_server,
            server: String::new(),
            token: String::new(),
            remote: None,
            list_rx: None,
            scan: None,
            msg: None,
            job: None,
            pending: None,
            from_welcome: std::mem::take(&mut self.welcome),
            create: false,
        };
        if kind != SetupKind::Import {
            st.folder = vaults_home().display().to_string();
        }
        if kind == SetupKind::Server && has_server {
            self.list_remote(&mut st);
        }
        self.settings = None;
        self.setup = Some(st);
    }
    /// The connection a setup would use, without its vault name.
    fn setup_connection(&self, st: &VaultSetup) -> Result<sync::Connection> {
        if st.same_server {
            let mut c = sync::connection(&self.vault).ok_or_else(|| anyhow::anyhow!("This vault isn't connected to a server"))?;
            c.vault = None;
            Ok(c)
        } else {
            Ok(sync::Connection { server: sync::normalize_server(&st.server), token: st.token.trim().to_owned(), vault: None })
        }
    }
    fn list_remote(&self, st: &mut VaultSetup) {
        match self.setup_connection(st) {
            Ok(c) => {
                let (tx, rx) = mpsc::channel();
                st.list_rx = Some(rx);
                st.msg = None;
                std::thread::spawn(move || {
                    let _ = tx.send(sync::vaults(&c.server, &c.token));
                });
            }
            Err(e) => st.msg = Some(friendly(&e)),
        }
    }
    /// Check the form and start the server part of a setup in the background.
    fn begin_setup(&self, st: &mut VaultSetup, ctx: &egui::Context) -> Result<()> {
        let folder = PathBuf::from(st.folder.trim());
        ensure!(!st.folder.trim().is_empty(), "Choose a folder");
        ensure!(st.kind == SetupKind::Import || !st.name.trim().is_empty(), "Enter a name for the vault");
        match st.kind {
            SetupKind::Import => {
                let scan = scan_folder(&folder)?;
                let bad = !scan.problems.is_empty();
                st.scan = Some((st.folder.trim().to_owned(), scan));
                ensure!(!bad, "Fix the files listed above, then import again");
            }
            SetupKind::New | SetupKind::Server => {
                ensure!(is_empty_dir(&folder), "That folder already has files in it. Choose a new or empty folder");
            }
        }
        let mut c = if st.sync { Some(self.setup_connection(st)?) } else { None };
        if let Some(c) = &mut c {
            c.vault = Some(emerald::vault_name(&st.name)?.to_owned());
        }
        let (tx, rx) = mpsc::channel();
        let kind = st.kind;
        let create = st.create;
        let job = c.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = (|| -> Result<()> {
                let Some(c) = job else { return Ok(()) };
                let name = c.vault.clone().unwrap_or_default();
                let list = sync::vaults(&c.server, &c.token)?;
                let exists = list.iter().any(|n| n.eq_ignore_ascii_case(&name));
                if kind == SetupKind::Server && !create {
                    ensure!(exists, "The server has no vault named \"{name}\". Choose one from the list, or New vault on the server");
                } else if kind == SetupKind::Server {
                    ensure!(!exists, "The server already has a vault named \"{name}\". Pick it in the list to download it");
                    sync::create_vault(&c.server, &c.token, &name)?;
                } else {
                    ensure!(!exists, "The server already has a vault named \"{name}\". Choose another name, or use Connect to a server to download it");
                    sync::create_vault(&c.server, &c.token, &name)?;
                }
                Ok(())
            })();
            let _ = tx.send(r);
            shell::wake(&ctx);
        });
        st.job = Some(rx);
        st.pending = Some((folder, c.unwrap_or(sync::Connection { server: String::new(), token: String::new(), vault: None })));
        Ok(())
    }
    /// The server is ready: save the connection and open the vault.
    fn finish_setup(&mut self, st: VaultSetup) -> Result<()> {
        let (folder, c) = st.pending.ok_or_else(|| anyhow::anyhow!("Nothing to set up"))?;
        let synced = st.sync && !c.server.is_empty();
        fs::create_dir_all(&folder)?;
        if st.sync {
            sync::configure(&Vault::new(folder.clone(), String::new())?, c)?;
        }
        let old = self.vault.root.clone();
        let old_empty = index(&old).map(|i| i.is_empty()).unwrap_or(false);
        self.switch_to(folder, true)?;
        if st.from_welcome {
            // The empty default vault made on first launch is no longer needed.
            if old_empty && old != self.vault.root {
                let _ = fs::remove_file(old.join(".emerald-tour"));
                if fs::remove_dir(&old).is_ok() {
                    self.prefs.recent.retain(|p| p != &old);
                    self.save_prefs();
                }
            }
            let _ = fs::write(self.vault.root.join(".emerald-tour"), "");
            self.tour = Some(0);
        }
        self.say(match st.kind {
            SetupKind::Import if st.sync => "Folder imported. Uploading it to the server…",
            SetupKind::Import => "Folder opened as a vault",
            SetupKind::Server if st.create => "Vault created on the server",
            SetupKind::Server => "Downloading the vault from the server…",
            SetupKind::New => "Vault created",
        });
        if synced {
            self.offer_ai(self.vault.root.clone());
        }
        Ok(())
    }
    /// Ask whether assistants may use a vault that was just connected to a server, unless the
    /// user asked not to be reminded or already shares it.
    fn offer_ai(&mut self, vault: PathBuf) {
        let shared = self.prefs.mcp.as_ref().is_some_and(|m| m.allows(&vault));
        if !self.prefs.ai_no_remind && !shared {
            self.ai_ask = Some(vault);
        }
    }
    /// The "Use this vault with AI?" question.
    fn ai_ask_window(&mut self, ctx: &egui::Context) {
        let Some(vault) = self.ai_ask.clone() else { return };
        if self.setup.is_some() || self.welcome {
            return;
        }
        let p = pal();
        let mut answer = None;
        let (_, close) = dialog(ctx, "ai-ask", "Use this vault with AI?", 440., false, |ui| {
            ui.label(format!("Let AI assistants on this computer (Claude, Codex, Cursor and other MCP apps) read and change the notes in \"{}\"?", leaf_of(&vault)));
            ui.add_space(4.);
            ui.label(
                egui::RichText::new(if self.prefs.mcp.is_some() {
                    "The AI connection is already on. This adds the vault to the ones it can use."
                } else {
                    "This turns on the AI connection (Settings › Experimental) for this vault only. You can change it there at any time."
                })
                .small()
                .color(p.muted),
            );
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Use with AI").clicked() {
                    answer = Some(0);
                }
                if ui.button("Not now").clicked() {
                    answer = Some(1);
                }
                if ui.button("Not now and stop reminding").on_hover_text("Don't ask again for other vaults. Share vaults in Settings › Experimental.").clicked() {
                    answer = Some(2);
                }
            });
        });
        let answer = answer.or(close.then_some(1));
        let Some(a) = answer else { return };
        self.ai_ask = None;
        match a {
            0 => {
                let fresh = self.prefs.mcp.is_none();
                let mut m = self.prefs.mcp.clone().unwrap_or_default();
                m.set_allowed(&vault, true);
                if let Err(e) = ai::start(&m) {
                    self.fail(e);
                }
                self.prefs.mcp = Some(m);
                self.save_prefs();
                if fresh {
                    // The assistant still needs the prompt with the address and token.
                    self.settings = Some(Section::Experimental);
                    self.say("AI connection on. Copy the prompt for your AI assistant.");
                } else {
                    self.say(format!("AI assistants can now use {}", leaf_of(&vault)));
                }
            }
            2 => {
                self.prefs.ai_no_remind = true;
                self.save_prefs();
            }
            _ => {}
        }
    }

    fn vaults_section(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("This vault").strong());
        ui.add(egui::Label::new(muted(home_relative(&self.vault.root))).truncate()).on_hover_text(plain_path(&self.vault.root).display().to_string());
        let (line, link) = match sync::current(&self.vault) {
            Some((server, v, _)) => (format!("Synced with {} on {server}", v.map(|v| format!("\"{v}\"")).unwrap_or_else(|| "the main vault".into())), "Sync settings"),
            None => ("Not synced".to_owned(), "Set up sync"),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(muted(line));
            if ui.link(link).clicked() {
                self.settings = Some(Section::Sync);
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Reveal in file manager").clicked() {
                reveal(&self.vault.root);
            }
            if ui.button("Trash…").clicked() {
                self.trash = true;
            }
            if ui.button("Remove or delete…").on_hover_text("Remove this vault from Emerald, or delete it from this computer").clicked() {
                self.ask_remove_vault(self.vault.root.clone());
            }
        });
        ui.add_space(10.);
        ui.label(egui::RichText::new("Folder for new vaults").strong());
        let home = vaults_home();
        ui.add(egui::Label::new(muted(home_relative(&home))).truncate()).on_hover_text(plain_path(&home).display().to_string());
        ui.horizontal(|ui| {
            if ui.button("Change…").on_hover_text("New vaults and vaults downloaded from a server go here. Existing vaults stay where they are.").clicked() {
                if let Some(f) = pick_folder(&home.display().to_string()) {
                    self.prefs.vaults_folder = Some(f);
                    self.save_prefs();
                }
            }
            if self.prefs.vaults_folder.is_some() && ui.button("Use the default").clicked() {
                self.prefs.vaults_folder = None;
                self.save_prefs();
            }
        });
        ui.add_space(10.);
        ui.label(egui::RichText::new("Add a vault").strong());
        ui.horizontal_wrapped(|ui| {
            if ui.button("New vault…").on_hover_text("Create an empty vault").clicked() {
                self.start_setup(SetupKind::New);
            }
            if ui.button("Import a folder…").on_hover_text("Use a folder of Markdown or Obsidian notes and upload it to your server").clicked() {
                self.start_setup(SetupKind::Import);
            }
            if ui.button("Connect to a server…").on_hover_text("Download a vault from your sync server, or create a new one there").clicked() {
                self.start_setup(SetupKind::Server);
            }
            if ui.button("Open a folder…").on_hover_text("Open any folder as a vault").clicked() {
                self.vault_win = Some(String::new());
            }
        });
        ui.add_space(10.);
        ui.label(egui::RichText::new("Your vaults").strong());
        let mut remove = None;
        if self.vault_infos.is_none() {
            self.vault_infos = Some(self.prefs.recent.iter().filter(|v| v.is_dir()).map(|v| vault_info(v)).collect());
        }
        let infos = self.vault_infos.take().unwrap_or_default();
        let mut switch = None;
        for v in &infos {
            let here = v.path == self.vault.root;
            let r = vault_card(ui, v, here);
            if r.clicked() && !here {
                switch = Some(v.path.clone());
            }
            r.context_menu(|ui| {
                if ui.button("Open in new window").clicked() {
                    shell::open_window(v.path.clone(), true);
                    ui.close_menu();
                }
                if ui.button("Remove or delete…").clicked() {
                    remove = Some(v.path.clone());
                    ui.close_menu();
                }
            });
            ui.add_space(4.);
        }
        self.vault_infos = Some(infos);
        if let Some(v) = switch {
            self.vault_infos = None;
            self.go_to(v);
        }
        if let Some(v) = remove {
            self.ask_remove_vault(v);
        }
    }
    fn ask_remove_vault(&mut self, path: PathBuf) {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (notes, synced) = if path.is_dir() {
            let notes = emerald::scan(&path).map_or(0, |s| s.files.keys().filter(|n| n.ends_with(".md")).count());
            let synced = Vault::new(path.clone(), String::new()).ok().and_then(|v| sync::current(&v)).map(|(server, v, _)| match v {
                Some(v) => format!("\"{v}\" on {server}"),
                None => format!("the main vault on {server}"),
            });
            (notes, synced)
        } else {
            (0, None)
        };
        self.remove_vault = Some(RemoveVault { path, name, notes, synced, delete: false, typed: String::new(), error: None, permanent: false });
    }
    /// Take a vault out of Emerald and, with `delete`, off this computer: `Some(false)` moves
    /// the folder to the system trash, `Some(true)` deletes it for good.
    fn drop_vault(&mut self, path: &Path, delete: Option<bool>) -> Result<()> {
        ensure!(!shell::open_elsewhere(&self.vault.root, path), "This vault is open in another window. Close that window first");
        if *path == self.vault.root {
            // Open another vault first. The default one is created if there is no other.
            let next = self.prefs.recent.iter().find(|p| *p != path && p.is_dir() && !shell::open_elsewhere(path, p)).cloned();
            let next = next.or_else(|| Some(default_vault()).filter(|d| fs::canonicalize(d).map_or(true, |d| d != path)));
            let next = next.ok_or_else(|| anyhow::anyhow!("Create or open another vault first"))?;
            let old = self.vault.clone();
            self.switch_to(next, false)?;
            // Let a sync pass that was still running in the old vault finish first.
            drop(old.lock.lock());
        }
        self.prefs.recent.retain(|p| p != path);
        self.save_prefs();
        let Some(permanent) = delete else {
            self.say(format!("Removed {} from Emerald. Its folder is still on this computer.", leaf_of(path)));
            return Ok(());
        };
        if path.exists() {
            if permanent {
                fs::remove_dir_all(path)?;
            } else {
                trash::delete(plain_path(path)).map_err(|e| anyhow::anyhow!("Couldn't move the folder to the trash: {e}"))?;
            }
        }
        // Forget the folder's saved connection and open tabs.
        let _ = sync::forget(path);
        if let Some(f) = session_file(path) {
            let _ = fs::remove_file(f);
        }
        self.say(format!("Deleted {}{}", leaf_of(path), if permanent { "" } else { " (moved to the trash)" }));
        Ok(())
    }
    fn remove_vault_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.remove_vault.take() else {
            return;
        };
        let p = pal();
        let here = st.path == self.vault.root;
        let mut close = false;
        let mut act: Option<Option<bool>> = None;
        let m = egui::Modal::new(egui::Id::new("remove-vault")).show(ctx, |ui| {
            ui.set_width(400.);
            ui.heading(format!("Remove \"{}\"?", st.name));
            ui.label(egui::RichText::new(st.path.display().to_string()).small().color(p.muted));
            ui.add_space(4.);
            ui.label(format!("{} in this folder.", plural(st.notes, "note")));
            match &st.synced {
                Some(s) => ui.label(muted(format!("Synced with {s}. Deleting it here leaves the server copy alone."))),
                None => ui.label(egui::RichText::new("Not synced with a server: this folder is the only copy.").color(p.amber)),
            };
            if here {
                ui.label(muted("This vault is open. Emerald switches to another vault first."));
            }
            ui.add_space(8.);
            if !st.delete {
                ui.horizontal(|ui| {
                    if ui.button("Remove from list").on_hover_text("Emerald forgets this vault. The folder and its notes stay on this computer.").clicked() {
                        act = Some(None);
                    }
                    if ui.add(egui::Button::new(egui::RichText::new("Delete from this computer…").color(Color32::WHITE)).fill(p.red)).clicked() {
                        st.delete = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            } else {
                ui.label(format!("Type {} to delete the folder and everything in it.", st.name));
                let r = ui.add(egui::TextEdit::singleline(&mut st.typed).hint_text(muted("Vault name")).desired_width(f32::INFINITY));
                r.request_focus();
                let ok = st.typed.trim() == st.name;
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    let label = if st.permanent { "Delete permanently" } else { "Move to trash" };
                    if ui.add_enabled(ok, egui::Button::new(egui::RichText::new(label).color(Color32::WHITE)).fill(p.red)).clicked() {
                        act = Some(Some(st.permanent));
                    }
                    if ui.button("Back").clicked() {
                        st.delete = false;
                        st.typed.clear();
                    }
                });
            }
            if let Some(e) = &st.error {
                ui.add_space(4.);
                ui.label(egui::RichText::new(e).color(p.red));
            }
        });
        if let Some(delete) = act {
            match self.drop_vault(&st.path, delete) {
                Ok(()) => close = true,
                Err(e) => {
                    // The trash isn't available everywhere (some Linux setups, Flatpak):
                    // offer to delete for good, still behind the typed name.
                    st.permanent |= delete == Some(false);
                    st.error = Some(if st.permanent && delete == Some(false) { format!("{e:#}. You can delete it permanently instead.") } else { format!("{e:#}") });
                }
            }
        }
        if !close && !m.should_close() {
            self.remove_vault = Some(st);
        }
    }

    fn welcome_window(&mut self, ctx: &egui::Context) {
        if !self.welcome {
            return;
        }
        let mut pick = None;
        let mut move_to: Option<PathBuf> = None;
        let p = pal();
        let (_, close) = dialog(ctx, "welcome", "Welcome to Emerald", 440., false, |ui| {
            ui.label(muted("Your notes are plain Markdown files in a folder on this computer."));
            ui.add_space(10.);
            let mut choice = |ui: &mut egui::Ui, title: &str, text: &str, k: Option<SetupKind>, main: bool| {
                let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.), egui::Sense::click());
                let fill = if main { p.accent } else if r.hovered() { p.hover } else { p.side };
                ui.painter().rect(rect, 8., fill, egui::Stroke::new(1.0_f32, if main { p.accent } else { p.line }), egui::StrokeKind::Inside);
                let (tc, sc) = if main { (p.on_accent, p.on_accent.gamma_multiply(0.85)) } else { (p.text, p.muted) };
                ui.painter().text(Pos2::new(rect.left() + 14., rect.top() + 17.), egui::Align2::LEFT_CENTER, title, egui::FontId::new(14.5, egui::FontFamily::Name("bold".into())), tc);
                // One line inside the card: a long folder path ends in "…" (all of it on hover).
                let font = egui::FontId::proportional(12.);
                let shown = elide_end(ui, text, &font, rect.width() - 28.);
                let r = if shown != text { r.on_hover_text(text) } else { r };
                ui.painter().text(Pos2::new(rect.left() + 14., rect.top() + 36.), egui::Align2::LEFT_CENTER, shown, font, sc);
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    pick = Some(k);
                }
                ui.add_space(6.);
            };
            choice(ui, "Start writing", &format!("New notes are saved in {}", home_relative(&self.vault.root)), None, true);
            choice(ui, "Use a folder I already have…", "Markdown or Obsidian notes; they stay where they are", Some(SetupKind::Import), false);
            choice(ui, "Connect to my Emerald server…", "Get a vault from it, or create a new one there", Some(SetupKind::Server), false);
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("Vaults are saved in {}.", home_relative(&vaults_home()))).small().color(p.muted));
                if ui.link(egui::RichText::new("Change…").small()).clicked() {
                    move_to = pick_folder(&vaults_home().display().to_string());
                }
            });
        });
        if let Some(f) = move_to {
            self.prefs.vaults_folder = Some(f);
            self.save_prefs();
            // Start over in the new folder: the empty first vault isn't needed where it was.
            let old = self.vault.root.clone();
            let next = default_vault();
            if self.notes.is_empty() && fs::canonicalize(&next).map_or(true, |n| n != old) {
                match fs::create_dir_all(&next).map_err(anyhow::Error::from).and_then(|_| self.switch_to(next, false)) {
                    Ok(()) => {
                        let _ = fs::remove_file(old.join(".emerald-tour"));
                        if fs::remove_dir(&old).is_ok() {
                            self.prefs.recent.retain(|p| p != &old);
                            self.save_prefs();
                        }
                        self.welcome = true;
                    }
                    Err(e) => self.fail(e),
                }
            }
            return;
        }
        if close {
            pick = Some(None);
        }
        match pick {
            Some(None) => {
                self.welcome = false;
                if self.notes.is_empty() {
                    if let Err(e) = self.write_welcome_note() {
                        self.fail(e);
                    }
                }
                self.tour = Some(0);
            }
            Some(Some(k)) => self.start_setup(k),
            None => {}
        }
    }

    fn setup_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.setup.take() else {
            return;
        };
        let p = pal();
        // Background results.
        if let Some(rx) = &st.list_rx {
            if let Ok(r) = rx.try_recv() {
                st.list_rx = None;
                match r {
                    Ok(list) => st.remote = Some(list),
                    Err(e) => st.msg = Some(friendly(&e)),
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if let Some(rx) = &st.job {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    st.job = None;
                    let back = st.from_welcome;
                    if let Err(e) = self.finish_setup(st) {
                        self.fail(&e);
                        self.welcome = back;
                    }
                    return;
                }
                Ok(Err(e)) => {
                    st.job = None;
                    st.pending = None;
                    st.msg = Some(friendly(&e));
                }
                Err(_) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        let working = st.job.is_some();
        let from_env = sync::current(&self.vault).is_some_and(|c| c.2);
        let has_server = sync::connection(&self.vault).is_some() && !from_env;
        let current_server = sync::current(&self.vault).map(|c| c.0).unwrap_or_default();
        let title = match st.kind {
            SetupKind::New => "New vault",
            SetupKind::Import => "Import a folder",
            SetupKind::Server => "Connect to a server",
        };
        let mut keep = true;
        let mut go = false;
        let mut refresh = false;
        let (_, close) = dialog(ctx, "setup", title, 480., false, |ui| {
            ui.add_enabled_ui(!working, |ui| {
                // ---- local folder
                match st.kind {
                    SetupKind::Import => {
                        ui.label("Folder on this computer");
                        ui.horizontal(|ui| {
                            let r = ui.add(egui::TextEdit::singleline(&mut st.folder).hint_text(muted("/path/to/notes")).desired_width(330.));
                            let mut chosen = r.lost_focus();
                            if ui.button("Browse…").clicked() {
                                if let Some(f) = pick_folder(&st.folder) {
                                    st.folder = f.display().to_string();
                                    chosen = true;
                                }
                            }
                            if chosen && !st.folder.trim().is_empty() {
                                st.msg = None;
                                match scan_folder(Path::new(st.folder.trim())) {
                                    Ok(scan) => st.scan = Some((st.folder.trim().to_owned(), scan)),
                                    Err(e) => {
                                        st.scan = None;
                                        st.msg = Some(e.to_string());
                                    }
                                }
                            }
                        });
                        if !st.name_edited {
                            st.name = Path::new(st.folder.trim()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        }
                        if let Some((_, scan)) = st.scan.as_ref().filter(|(f, _)| f == st.folder.trim()) {
                            ui.label(muted(format!("{}, {} in all ({}).", plural(scan.notes, "note"), plural(scan.files, "file"), human_size(scan.bytes))));
                            if scan.obsidian {
                                ui.label(egui::RichText::new("This is an Obsidian vault. Its notes and links work as they are; Obsidian's own settings folder is left out.").small().color(p.muted));
                            }
                            if scan.links > 0 && scan.broken.is_empty() {
                                ui.label(egui::RichText::new(format!("✓ All {} links lead to a note or file.", scan.links)).small().color(p.accent));
                            } else if !scan.broken.is_empty() {
                                ui.label(egui::RichText::new(format!("{} of {} links lead nowhere yet (they already did before importing):", scan.broken.len(), scan.links)).small().color(p.amber));
                                egui::ScrollArea::vertical().id_salt("broken").max_height(90.).show(ui, |ui| {
                                    for (n, l) in scan.broken.iter().take(100) {
                                        ui.label(egui::RichText::new(format!("{}: [[{l}]]", stem(n))).small().color(p.muted));
                                    }
                                });
                            }
                            if !scan.problems.is_empty() {
                                ui.label(egui::RichText::new(format!("{} can't be synced:", plural(scan.problems.len(), "file"))).color(p.red));
                                egui::ScrollArea::vertical().max_height(120.).show(ui, |ui| {
                                    for m in scan.problems.iter().take(50) {
                                        ui.label(egui::RichText::new(m.as_str()).small().color(p.red));
                                    }
                                });
                            }
                        }
                        ui.label(egui::RichText::new("Emerald works on the folder where it is. Nothing is moved or copied on this computer.").small().color(p.muted));
                    }
                    SetupKind::New | SetupKind::Server => {}
                }
                // ---- server
                if st.kind == SetupKind::New || st.kind == SetupKind::Import {
                    ui.add_space(6.);
                    let label = if st.kind == SetupKind::Import { "Upload to my sync server and keep it in sync" } else { "Sync with my server" };
                    ui.add_enabled(!from_env, egui::Checkbox::new(&mut st.sync, label));
                }
                if from_env {
                    ui.label(egui::RichText::new("EMERALD_SERVER is set, so every vault syncs with the server and vault it names.").small().color(p.muted));
                    st.sync = st.kind == SetupKind::Server;
                }
                if st.sync {
                    ui.add_space(4.);
                    if has_server {
                        ui.horizontal(|ui| {
                            refresh |= ui.radio_value(&mut st.same_server, true, format!("Same server as this vault ({current_server})")).changed();
                        });
                        refresh |= ui.radio_value(&mut st.same_server, false, "Another server").changed();
                    }
                    if !st.same_server {
                        ui.label("Server address");
                        let a = ui.add(egui::TextEdit::singleline(&mut st.server).hint_text(muted("https://notes.example.org")).desired_width(360.));
                        ui.label("Server token");
                        let b = ui.add(egui::TextEdit::singleline(&mut st.token).password(true).desired_width(360.));
                        if (a.changed() || b.changed()) && st.kind == SetupKind::Server {
                            st.remote = None;
                        }
                        // Enter in the token field connects right away.
                        if b.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && st.kind == SetupKind::Server && st.list_rx.is_none() {
                            refresh = true;
                        }
                    }
                    ui.add_space(4.);
                }
                if st.sync && st.kind == SetupKind::Server {
                    match &st.remote {
                        None => {
                            ui.horizontal(|ui| {
                                if st.list_rx.is_some() {
                                    ui.spinner();
                                    ui.label(muted("Connecting…"));
                                } else if primary(ui, "Connect").clicked() {
                                    refresh = true;
                                }
                            });
                            ui.label(egui::RichText::new("Then pick a vault on the server to download, or make a new one.").small().color(p.muted));
                        }
                        Some(list) => {
                            let list = list.clone();
                            if list.is_empty() {
                                st.create = true;
                            }
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Vaults on the server").strong());
                                if st.list_rx.is_some() {
                                    ui.spinner();
                                } else if ui.small_button("Refresh").clicked() {
                                    refresh = true;
                                }
                            });
                            egui::ScrollArea::vertical().id_salt("server-vaults").max_height(160.).show(ui, |ui| {
                                for n in &list {
                                    if ui.radio(!st.create && st.name.trim() == n, n.as_str()).on_hover_text("Download this vault").clicked() {
                                        st.name = n.clone();
                                        st.name_edited = true;
                                        st.create = false;
                                    }
                                }
                                if ui.radio(st.create, "+ New vault on the server").clicked() && !st.create {
                                    st.create = true;
                                    st.name.clear();
                                }
                            });
                            if list.is_empty() {
                                ui.label(egui::RichText::new("The server has no vaults yet. Name the first one:").small().color(p.muted));
                            }
                            if st.create {
                                ui.label("Name of the new vault");
                                if ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(300.)).changed() {
                                    st.name_edited = true;
                                }
                            }
                        }
                    }
                }
                if st.sync && st.kind != SetupKind::Server {
                    ui.label("Name on the server");
                    let r = ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(300.));
                    if r.changed() {
                        st.name_edited = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if st.list_rx.is_some() {
                            ui.spinner();
                        } else if ui.small_button(if st.remote.is_some() { "Refresh list" } else { "List server vaults" }).clicked() {
                            refresh = true;
                        }
                        if let Some(list) = &st.remote {
                            if list.is_empty() {
                                ui.label(egui::RichText::new("No named vaults on the server yet.").small().color(p.muted));
                            }
                            for n in list {
                                ui.label(egui::RichText::new(n.as_str()).color(p.muted)).on_hover_text("Already on the server");
                            }
                        }
                    });
                    ui.label(egui::RichText::new("Stored on the server under Vaults/<name>/, next to your other vaults.").small().color(p.muted));
                }
                // ---- local folder for new / downloaded vaults (after connecting, for a server)
                if st.kind != SetupKind::Import && !(st.kind == SetupKind::Server && st.sync && st.remote.is_none()) {
                    if st.kind == SetupKind::New && !st.sync {
                        ui.add_space(4.);
                        ui.label("Name");
                        if ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(300.)).changed() {
                            st.name_edited = true;
                        }
                    }
                    if !st.folder_edited {
                        st.folder = vaults_home().join(st.name.trim()).display().to_string();
                    }
                    ui.add_space(4.);
                    ui.label("Folder on this computer");
                    ui.horizontal(|ui| {
                        if ui.add(egui::TextEdit::singleline(&mut st.folder).desired_width(330.)).changed() {
                            st.folder_edited = true;
                        }
                        if ui.button("Browse…").on_hover_text("Choose where the vault folder goes").clicked() {
                            if let Some(f) = pick_folder(&st.folder) {
                                st.folder = if is_empty_dir(&f) { f } else { f.join(st.name.trim()) }.display().to_string();
                                st.folder_edited = true;
                            }
                        }
                    });
                    ui.label(egui::RichText::new("A new or empty folder.").small().color(p.muted));
                }
            });
            if let Some(m) = &st.msg {
                ui.add_space(4.);
                ui.label(egui::RichText::new(m.as_str()).color(p.red));
            }
            ui.add_space(6.);
            ui.horizontal(|ui| {
                let label = match st.kind {
                    SetupKind::Import => "Import",
                    SetupKind::New => "Create vault",
                    SetupKind::Server if st.create => "Create and sync",
                    SetupKind::Server => "Download",
                };
                if working {
                    ui.spinner();
                    ui.label(muted("Checking the server…"));
                } else if st.kind == SetupKind::Server && st.remote.is_none() {
                    // The Connect button above comes first.
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                } else {
                    go = primary(ui, label).clicked();
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                }
            });
        });
        keep &= !(close && !working);
        if refresh {
            st.remote = None;
            self.list_remote(&mut st);
        }
        if go {
            st.msg = None;
            if let Err(e) = self.begin_setup(&mut st, ctx) {
                st.msg = Some(friendly(&e));
            }
        }
        if keep {
            self.setup = Some(st);
        } else if st.from_welcome {
            self.welcome = true;
        }
    }
}

/// What is wrong with a server address and token, all at once, in plain words.
fn form_problems(server: &str, token: &str) -> Vec<String> {
    let mut out = Vec::new();
    let s = sync::normalize_server(server);
    if s.is_empty() {
        out.push("Enter the server's address, such as https://notes.example.org or 127.0.0.1:7878.".to_owned());
    } else if s.starts_with("http://") && !(s.contains("://localhost") || s.contains("://127.") || s.contains("://[::1]")) {
        out.push("Other computers must be reached over https://. Only a server on this computer can use http://.".to_owned());
    }
    let n = token.trim().chars().count();
    if n == 0 {
        out.push("Enter the server token (the EMERALD_TOKEN the server was started with).".to_owned());
    } else if n < 32 {
        out.push(format!("The token is {n} characters; it needs at least 32."));
    }
    out
}
/// Plain-language versions of common connection errors.
fn friendly(e: &anyhow::Error) -> String {
    let m = format!("{e:#}");
    if m.contains("Use HTTPS") {
        "Other computers must be reached over https://. For a server on this computer use http://127.0.0.1:7878. See SERVER_SETUP.md for HTTPS.".into()
    } else if m.contains("Enter the server token") {
        "The token must be at least 32 characters. Copy the EMERALD_TOKEN value the server was started with.".into()
    } else if m.contains("401") {
        "The server rejected the token. Check it matches EMERALD_TOKEN on the server.".into()
    } else if m.contains("403 Forbidden") {
        "This vault isn't shared with you. Ask the owner of the server for access.".into()
    } else if m.contains("relative URL") || m.contains("invalid") && m.contains("URL") {
        "That doesn't look like an address. Start with https:// or http://127.0.0.1:7878.".into()
    } else if m.contains("connect") || m.contains("timed out") || m.contains("dns") {
        format!("Couldn't reach the server. Is emerald-server running at that address? ({m})")
    } else {
        m
    }
}
/// The host of a server URL, to show the user which server a link points at.
fn url_host(server: &str) -> String {
    reqwest::Url::parse(server).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| server.to_owned())
}
