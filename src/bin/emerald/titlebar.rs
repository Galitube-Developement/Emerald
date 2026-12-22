//! Emerald's own title bar on Windows, in place of the system's. The note windows are made
//! without decorations; this bar moves the window, maximizes it on a double click and holds
//! the minimize, maximize and close buttons, and the window's edges resize it.
use super::*;
use egui::{Align, Align2, Layout, ResizeDirection, Sense, ViewportCommand};

/// Whether note windows use this bar instead of the system's title bar.
pub const ON: bool = cfg!(windows);
/// The bar's height.
pub const H: f32 = 34.;
/// How far from the window's edge the pointer resizes it.
const EDGE: f32 = 5.;

/// Emerald's logo as a texture, made once per window.
fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("emerald-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let img = image::load_from_memory(include_bytes!("../../../assets/emerald-256.png")).expect("valid Emerald app icon").into_rgba8();
    let img = image::imageops::resize(&img, 64, 64, image::imageops::FilterType::Lanczos3);
    let pixels = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    let t = ctx.load_texture("emerald-logo", pixels, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// One of the window buttons: 46 wide, the bar's height, like the system's own.
fn window_button(ui: &mut egui::Ui, icon: &str, tip: &str, close: bool) -> egui::Response {
    let p = pal();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(46., H), Sense::click());
    if r.hovered() {
        let fill = if close { Color32::from_rgb(196, 43, 28) } else { m3::over(p.side, p.text, 0.08) };
        ui.painter().rect_filled(rect, 0., fill);
    }
    let c = if close && r.hovered() { Color32::WHITE } else if r.hovered() { p.text } else { p.muted };
    egui::Image::new(svg(icon)).tint(c).paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(15.)));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
    r.on_hover_text(tip)
}

/// Windows 11 rounds a window's corners only when it has the system's frame. Ask for them on
/// every window of this process (Windows keeps a maximized window square by itself). Done once
/// per window; on Windows 10 the request is simply ignored.
#[cfg(windows)]
fn round_corners(ctx: &egui::Context) {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId};
    let id = egui::Id::new("rounded-corners");
    if ctx.data(|d| d.get_temp::<bool>(id)).is_some() {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, true));
    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> BOOL {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == unsafe { GetCurrentProcessId() } {
            let pref = DWMWCP_ROUND;
            unsafe { DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const _ as *const _, std::mem::size_of_val(&pref) as u32) };
        }
        1
    }
    unsafe { EnumWindows(Some(each), 0) };
}
#[cfg(not(windows))]
fn round_corners(_: &egui::Context) {}

/// The bar, across the top of the window. `title` sits in the middle; `buttons` adds the
/// app's own buttons left of the window buttons (laid out right to left).
pub fn bar(ctx: &egui::Context, title: &str, buttons: impl FnOnce(&mut egui::Ui)) {
    let p = pal();
    let logo = logo(ctx);
    round_corners(ctx);
    egui::TopBottomPanel::top("titlebar").exact_height(H).show_separator_line(false).frame(egui::Frame::new().fill(p.side)).show(ctx, |ui| {
        let rect = ui.max_rect();
        // The empty bar moves the window. It is registered first, so the buttons on it win.
        let drag = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, title, egui::FontId::proportional(12.5), p.muted);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.add_space(12.);
            egui::Image::from_texture(egui::load::SizedTexture::from_handle(&logo))
                .fit_to_exact_size(Vec2::splat(16.))
                .paint_at(ui, Rect::from_center_size(egui::pos2(ui.cursor().left() + 8., rect.center().y), Vec2::splat(16.)));
            ui.add_space(24.);
            ui.add(egui::Label::new(egui::RichText::new("Emerald").size(12.5).color(p.muted)).selectable(false));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                if window_button(ui, "close", "Close", true).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                let (icon, tip) = if maximized { ("copy", "Restore") } else { ("max", "Maximize") };
                if window_button(ui, icon, tip, false).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                if window_button(ui, "min", "Minimize", false).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                ui.add_space(8.);
                ui.spacing_mut().item_spacing.x = 2.;
                buttons(ui);
            });
        });
    });
}

/// Resize the window from its edges, which a window without decorations doesn't do by itself.
/// Call it after everything else, so its cursor wins.
pub fn resize_edges(ctx: &egui::Context) {
    let (maximized, fullscreen) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().fullscreen.unwrap_or(false)));
    if maximized || fullscreen {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let r = ctx.screen_rect();
    let (l, rt, t, b) = (pos.x - r.left() < EDGE, r.right() - pos.x < EDGE, pos.y - r.top() < EDGE, r.bottom() - pos.y < EDGE);
    use ResizeDirection as D;
    let (dir, cursor) = match (l, rt, t, b) {
        (true, _, true, _) => (D::NorthWest, egui::CursorIcon::ResizeNorthWest),
        (_, true, true, _) => (D::NorthEast, egui::CursorIcon::ResizeNorthEast),
        (true, _, _, true) => (D::SouthWest, egui::CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (D::SouthEast, egui::CursorIcon::ResizeSouthEast),
        (true, _, _, _) => (D::West, egui::CursorIcon::ResizeWest),
        (_, true, _, _) => (D::East, egui::CursorIcon::ResizeEast),
        (_, _, true, _) => (D::North, egui::CursorIcon::ResizeNorth),
        (_, _, _, true) => (D::South, egui::CursorIcon::ResizeSouth),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}
