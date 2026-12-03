//! Pairing links: what a QR code on one device holds so another device can connect
//! without typing. `emerald://pair?server=<url>&code=<one-time code>[&vault=<name>]`.
//! The link never carries the server token, only a code that works once for ten minutes.

/// What a pairing link says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairLink {
    pub server: String,
    pub code: String,
    pub vault: Option<String>,
}

/// Build the link for a server address, a pairing code and, optionally, the vault to pick.
pub fn pair_link(server: &str, code: &str, vault: Option<&str>) -> String {
    let mut u = reqwest::Url::parse("emerald://pair").expect("static URL");
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("server", server).append_pair("code", code);
        if let Some(v) = vault {
            q.append_pair("vault", v);
        }
    }
    u.into()
}

/// Read a pairing link. `None` for anything that is not a complete `emerald://pair` link.
pub fn parse_pair_link(s: &str) -> Option<PairLink> {
    let u = reqwest::Url::parse(s.trim()).ok()?;
    if u.scheme() != "emerald" || u.host_str() != Some("pair") {
        return None;
    }
    let (mut server, mut code, mut vault) = (None, None, None);
    for (k, v) in u.query_pairs() {
        let v = v.trim().to_owned();
        match &*k {
            "server" if !v.is_empty() => server = Some(v),
            "code" if !v.is_empty() => code = Some(v),
            "vault" if !v.is_empty() => vault = Some(v),
            _ => {}
        }
    }
    Some(PairLink { server: server?, code: code?, vault })
}

/// A QR code for `text` drawn with Unicode half blocks, for printing in a terminal. Dark
/// modules are drawn as spaces on a light quiet zone, so it scans on dark terminals too.
pub fn qr_terminal(text: &str) -> String {
    let (side, dark) = qr_modules(text);
    let light = |x: usize, y: usize| y >= side || !dark[y * side + x];
    let mut out = String::new();
    for y in (0..side).step_by(2) {
        for x in 0..side {
            out.push(match (light(x, y), light(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push('\n');
    }
    out
}

/// The modules of a QR code for `text` with a four-module quiet zone: the side length and
/// one `true` per dark module, row by row.
pub fn qr_modules(text: &str) -> (usize, Vec<bool>) {
    const QUIET: usize = 4;
    // Pairing links are short; medium error correction keeps the code small and robust.
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).expect("pairing links fit in a QR code");
    let w = code.width();
    let colors = code.to_colors();
    let side = w + 2 * QUIET;
    let mut dark = vec![false; side * side];
    for y in 0..w {
        for x in 0..w {
            dark[(y + QUIET) * side + x + QUIET] = colors[y * w + x] == qrcode::Color::Dark;
        }
    }
    (side, dark)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_link_round_trips() {
        let s = pair_link("http://192.168.1.20:7878", "K7QM-9XAT", Some("My Notes & Ideas"));
        assert!(s.starts_with("emerald://pair?"));
        assert_eq!(
            parse_pair_link(&s),
            Some(PairLink { server: "http://192.168.1.20:7878".into(), code: "K7QM-9XAT".into(), vault: Some("My Notes & Ideas".into()) })
        );
    }

    #[test]
    fn pair_link_without_vault() {
        let s = pair_link("https://notes.example.org", "K7QM-9XAT", None);
        assert!(!s.contains("vault="));
        assert_eq!(parse_pair_link(&s).unwrap().vault, None);
    }

    #[test]
    fn parse_rejects_other_links() {
        assert_eq!(parse_pair_link("https://example.org"), None);
        assert_eq!(parse_pair_link("emerald://open?x=1"), None);
        assert_eq!(parse_pair_link("emerald://pair?server=x"), None);
        assert_eq!(parse_pair_link("emerald://pair?server=&code=K7QM"), None);
        assert_eq!(parse_pair_link("hello"), None);
    }

    #[test]
    fn qr_has_quiet_zone() {
        let (side, dark) = qr_modules("emerald://pair?server=http%3A%2F%2F10.0.0.2%3A7878&code=K7QM-9XAT");
        assert!(side > 21 + 8);
        assert_eq!(dark.len(), side * side);
        assert!(dark[..side].iter().all(|d| !d), "first row is light");
        assert!(dark[4 * side + 4], "finder pattern corner is dark");
    }

    #[test]
    fn qr_decodes_back_to_the_link() {
        let link = pair_link("http://192.168.1.20:7878", "K7QM-9XAT", Some("My Notes & Ideas"));
        let (side, dark) = qr_modules(&link);
        let scale = 4;
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(side * scale, side * scale, |x, y| if dark[(y / scale) * side + x / scale] { 0 } else { 255 });
        let grids = img.detect_grids();
        assert_eq!(grids.len(), 1);
        let (_, text) = grids[0].decode().unwrap();
        assert_eq!(text, link);
    }

    #[test]
    fn terminal_qr_has_one_line_per_two_rows() {
        let (side, _) = qr_modules("x");
        assert_eq!(qr_terminal("x").lines().count(), side.div_ceil(2));
    }
}
