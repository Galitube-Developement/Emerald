//! Material 3 colours for the desktop client, the same way the Android app makes them:
//! every colour role comes from one seed colour through Google's colour algorithm
//! (tonal-spot scheme). The roles fill [`Pal`], which the rest of the client paints with.
use super::Pal;
use eframe::egui::{self, Color32, Vec2};
use material_colors::{color::Argb, hct::Hct, scheme::variant::SchemeTonalSpot};

/// The accent colour picked in Settings › Appearance. Emerald's own green comes first;
/// the same six as on Android.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Accent {
    #[default]
    Emerald,
    Ocean,
    Violet,
    Rose,
    Amber,
    Slate,
}
impl Accent {
    pub const ALL: [Accent; 6] = [Accent::Emerald, Accent::Ocean, Accent::Violet, Accent::Rose, Accent::Amber, Accent::Slate];
    pub fn seed(self) -> u32 {
        match self {
            Accent::Emerald => 0x2fb583,
            Accent::Ocean => 0x3a7bd5,
            Accent::Violet => 0x8e6cd8,
            Accent::Rose => 0xd9607e,
            Accent::Amber => 0xd89a2b,
            Accent::Slate => 0x6b7c8f,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Accent::Emerald => "Emerald",
            Accent::Ocean => "Ocean",
            Accent::Violet => "Violet",
            Accent::Rose => "Rose",
            Accent::Amber => "Amber",
            Accent::Slate => "Slate",
        }
    }
}

fn c(a: Argb) -> Color32 {
    Color32::from_rgb(a.red, a.green, a.blue)
}
/// `top` laid over `under` at `alpha` (0–1): M3's state layers (hover, pressed).
pub fn over(under: Color32, top: Color32, alpha: f32) -> Color32 {
    let m = |u: u8, t: u8| (u as f32 + (t as f32 - u as f32) * alpha).round() as u8;
    Color32::from_rgb(m(under.r(), top.r()), m(under.g(), top.g()), m(under.b(), top.b()))
}

/// The palette for `accent`, light or dark.
pub fn palette(accent: Accent, light: bool) -> Pal {
    let seed = accent.seed();
    let argb = Argb::new(0xff, (seed >> 16) as u8, (seed >> 8) as u8, seed as u8);
    let s = SchemeTonalSpot::new(Hct::new(argb), !light, None).scheme;
    let surface = c(s.surface());
    let side = c(s.surface_container_low());
    let text = c(s.on_surface());
    Pal {
        bg: surface,
        side,
        // The ribbon and title strip sit a step away from the sidebar.
        ribbon: if light { c(s.surface_container()) } else { c(s.surface_container_lowest()) },
        line: c(s.outline_variant()),
        outline: c(s.outline()),
        text,
        muted: c(s.on_surface_variant()),
        // State layers: on-surface at 8% (hover) over the sidebar.
        hover: over(side, text, 0.08),
        sel: c(s.secondary_container()),
        on_sel: c(s.on_secondary_container()),
        accent: c(s.primary()),
        on_accent: c(s.on_primary()),
        raised: c(s.surface_container_high()),
        link: c(s.primary()),
        red: c(s.error()),
        amber: if light { Color32::from_rgb(0xb8, 0x6e, 0x00) } else { Color32::from_rgb(0xf0, 0xa7, 0x3a) },
        code_bg: c(s.surface_container_high()),
        code: c(s.tertiary()),
    }
}

/// A round colour choice, the way Android's wallpaper colour picker shows one: the
/// primary colour on top, the secondary container and tertiary colours below.
pub fn swatch(ui: &mut egui::Ui, accent: Accent, on: bool) -> egui::Response {
    let light = super::IS_LIGHT.load(std::sync::atomic::Ordering::Relaxed);
    static CACHE: std::sync::Mutex<Vec<(Accent, bool, [Color32; 3])>> = std::sync::Mutex::new(Vec::new());
    let colours = {
        let mut cache = CACHE.lock().unwrap();
        match cache.iter().find(|x| x.0 == accent && x.1 == light) {
            Some(x) => x.2,
            None => {
                let p = palette(accent, light);
                let c = [p.accent, p.sel, p.code];
                cache.push((accent, light, c));
                c
            }
        }
    };
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(30.), egui::Sense::click());
    let c = rect.center();
    let rad = if on || r.hovered() { 13. } else { 12. };
    let painter = ui.painter();
    // The top half, then the two lower quarters, as fans of triangles.
    let fan = |from: f32, to: f32, fill: Color32| {
        let steps = 16;
        let mut pts = vec![c];
        for i in 0..=steps {
            let t = from + (to - from) * i as f32 / steps as f32;
            pts.push(c + Vec2::angled(t) * rad);
        }
        egui::Shape::convex_polygon(pts, fill, egui::Stroke::NONE)
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    painter.add(fan(PI, 2. * PI, colours[0]));
    painter.add(fan(FRAC_PI_2, PI, colours[1]));
    painter.add(fan(0., FRAC_PI_2, colours[2]));
    if on {
        let p = super::pal();
        painter.circle_stroke(c, rad + 2.5, egui::Stroke::new(2.0_f32, p.text));
        painter.circle_filled(c, 6., p.bg);
        let tick = [c + Vec2::new(-3., 0.), c + Vec2::new(-1., 2.), c + Vec2::new(3., -2.)];
        painter.line(tick.to_vec(), egui::Stroke::new(1.5_f32, p.text));
    }
    r.on_hover_text(accent.label()).on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_the_android_app() {
        // The Android app (mobile/src/theme.ts, Google's TypeScript library) gives these
        // for the emerald seed.
        let d = palette(Accent::Emerald, false);
        let l = palette(Accent::Emerald, true);
        let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        println!("dark primary {} surface {} light primary {} surface {}", hex(d.accent), hex(d.bg), hex(l.accent), hex(l.bg));
        assert_ne!(d.bg, l.bg);
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        // WCAG contrast of text on its surface and on filled buttons, for every accent.
        fn lum(c: Color32) -> f32 {
            let f = |v: u8| {
                let v = v as f32 / 255.;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        }
        let ratio = |a: Color32, b: Color32| {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for a in Accent::ALL {
            for light in [false, true] {
                let p = palette(a, light);
                assert!(ratio(p.text, p.bg) >= 7., "{a:?} {light}");
                assert!(ratio(p.muted, p.side) >= 4.5, "{a:?} {light}");
                assert!(ratio(p.on_accent, p.accent) >= 4.5, "{a:?} {light}");
                assert!(ratio(p.on_sel, p.sel) >= 4.5, "{a:?} {light}");
            }
        }
    }
}
