//! Share links: a read-only web page for one file of a vault on the server.
//!
//! Someone with the server token asks for a link (`POST …/share?name=<path>`) and gets a
//! random id. Anyone who knows `/s/<id>` can then read that file's current version, without
//! a token, until the link is removed (`DELETE /shares/<id>`). Notes are shown as a web page;
//! other files are sent as they are. The list of links lives in `.emerald/shares.json` in the
//! server folder, which the file API can't read or write because its name starts with a dot.
use super::{access, atomic, bad, ErrResp, Scope, Vault};
use axum::{
    extract::{Path as UrlPath, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use pulldown_cmark::{html, CowStr, Event, Options, Parser, Tag};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

/// One shared file: which vault (`None` is the main vault) and its path in that vault.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Share {
    pub vault: Option<String>,
    pub name: String,
}
/// A share link as the server lists it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub id: String,
    pub vault: Option<String>,
    pub name: String,
}
type Shares = BTreeMap<String, Share>;

fn store(root: &Path) -> std::path::PathBuf {
    root.join(".emerald").join("shares.json")
}
fn load(root: &Path) -> Shares {
    fs::read(store(root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn save(root: &Path, s: &Shares) -> Result<(), ErrResp> {
    atomic(&store(root), &serde_json::to_vec_pretty(s).map_err(bad)?).map_err(bad)
}
/// 22 random letters and digits (about 130 bits), so links can't be guessed.
fn new_id() -> String {
    use rand::Rng;
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::thread_rng();
    (0..22).map(|_| A[rng.gen_range(0..A.len())] as char).collect()
}
fn vault_of(s: &Scope) -> Option<String> {
    match s {
        Scope::Main => None,
        Scope::Named(n) => Some(n.trim().to_owned()),
    }
}
fn scope_of(vault: &Option<String>) -> Scope {
    match vault {
        None => Scope::Main,
        Some(n) => Scope::Named(n.clone()),
    }
}
#[derive(Deserialize)]
pub(crate) struct Name {
    name: String,
}
/// Make (or return the existing) link for a file the server has.
fn share_in(v: &Vault, h: &HeaderMap, s: Scope, q: Name) -> Result<Json<Link>, ErrResp> {
    access::check_vault(v, h, &s)?;
    let _g = v.lock.lock().unwrap();
    s.key()?;
    if !s.file(v, &q.name)?.is_file() {
        return Err((StatusCode::NOT_FOUND, "The server doesn't have this file yet. Sync, then try again.".into()));
    }
    let want = Share { vault: vault_of(&s), name: q.name };
    let mut all = load(&v.root);
    let id = match all.iter().find(|(_, sh)| **sh == want) {
        Some((id, _)) => id.clone(),
        None => {
            let id = new_id();
            all.insert(id.clone(), want.clone());
            save(&v.root, &all)?;
            id
        }
    };
    Ok(Json(Link { id, vault: want.vault, name: want.name }))
}
pub(crate) async fn share_main(State(v): State<Vault>, h: HeaderMap, Query(q): Query<Name>) -> Result<Json<Link>, ErrResp> {
    share_in(&v, &h, Scope::Main, q)
}
pub(crate) async fn share_named(State(v): State<Vault>, h: HeaderMap, UrlPath(n): UrlPath<String>, Query(q): Query<Name>) -> Result<Json<Link>, ErrResp> {
    share_in(&v, &h, Scope::Named(n), q)
}
/// `GET /shares`: the share links of every vault the token opens.
pub(crate) async fn list(State(v): State<Vault>, h: HeaderMap) -> Result<Json<Vec<Link>>, ErrResp> {
    let who = access::who(&v, &h)?;
    let _g = v.lock.lock().unwrap();
    Ok(Json(load(&v.root).into_iter().filter(|(_, s)| who.opens(s.vault.as_deref().unwrap_or(""))).map(|(id, s)| Link { id, vault: s.vault, name: s.name }).collect()))
}
/// `DELETE /shares/{id}`: the link stops working. Removing one that is gone is fine.
pub(crate) async fn remove(State(v): State<Vault>, h: HeaderMap, UrlPath(id): UrlPath<String>) -> Result<StatusCode, ErrResp> {
    let who = access::who(&v, &h)?;
    let _g = v.lock.lock().unwrap();
    let mut all = load(&v.root);
    if all.get(&id).is_some_and(|s| !who.opens(s.vault.as_deref().unwrap_or(""))) {
        return Err((StatusCode::FORBIDDEN, "This vault isn't shared with you".into()));
    }
    if all.remove(&id).is_some() {
        save(&v.root, &all)?;
    }
    Ok(StatusCode::NO_CONTENT)
}
/// `GET /s/{id}`: the shared file, to anyone with the link.
pub(crate) async fn view(State(v): State<Vault>, UrlPath(id): UrlPath<String>) -> Response {
    let found = {
        let _g = v.lock.lock().unwrap();
        load(&v.root).get(&id).cloned().and_then(|s| {
            let p = scope_of(&s.vault).file(&v, &s.name).ok()?;
            Some((s.name, fs::read(p).ok()?))
        })
    };
    let Some((name, bytes)) = found else {
        return page(StatusCode::NOT_FOUND, "Link not found", "<h1>This link doesn't work</h1><p>The note was removed, moved, or is no longer shared.</p>");
    };
    let leaf = name.rsplit('/').next().unwrap_or(&name);
    let ext = leaf.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    if ext == "md" || ext == "markdown" {
        let title = leaf.rsplit_once('.').map_or(leaf, |(s, _)| s);
        let text = String::from_utf8_lossy(&bytes);
        // A note that starts with its own `# Heading` doesn't get the file name above it too.
        let has_heading = strip_front_matter(&text).lines().find(|l| !l.trim().is_empty()).is_some_and(|l| l.starts_with("# "));
        let head = if has_heading { String::new() } else { format!("<h1 class=\"title\">{}</h1>\n", escape(title)) };
        let body = format!("{head}{}", render(&text));
        return page(StatusCode::OK, title, &body);
    }
    let (kind, inline) = match ext.as_str() {
        "png" => ("image/png", true),
        "jpg" | "jpeg" => ("image/jpeg", true),
        "gif" => ("image/gif", true),
        "webp" => ("image/webp", true),
        "pdf" => ("application/pdf", true),
        "txt" => ("text/plain; charset=utf-8", true),
        _ => ("application/octet-stream", false),
    };
    let mut r = bytes.into_response();
    let hd = r.headers_mut();
    hd.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    let disp = format!("{}; filename=\"{}\"", if inline { "inline" } else { "attachment" }, leaf.replace(['"', '\\'], "_"));
    if let Ok(d) = HeaderValue::from_str(&disp) {
        hd.insert(header::CONTENT_DISPOSITION, d);
    }
    // No scripts, ever, even if someone shares an HTML or SVG file.
    hd.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; sandbox"));
    common_headers(hd);
    r
}
fn common_headers(hd: &mut HeaderMap) {
    hd.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    hd.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    hd.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    hd.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
}
fn page(status: StatusCode, title: &str, body: &str) -> Response {
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<meta name=\"robots\" content=\"noindex\"><title>{}</title><style>{CSS}</style></head>\
<body><main>{body}</main><footer>Shared read-only with Emerald</footer></body></html>",
        escape(title)
    );
    let mut r = (status, html).into_response();
    let hd = r.headers_mut();
    hd.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    hd.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; img-src https: data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"));
    common_headers(hd);
    r
}
const CSS: &str = ":root{color-scheme:light dark;--fg:#1d2420;--muted:#5d6b63;--bg:#fbfcfb;--line:#dfe6e1;--code:#eef3ef;--accent:#1f8a5b}\
@media(prefers-color-scheme:dark){:root{--fg:#e3e9e5;--muted:#9aa8a0;--bg:#121614;--line:#2a322d;--code:#1b211e;--accent:#4cc38a}}\
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.65 system-ui,-apple-system,'Segoe UI',Roboto,sans-serif}\
main{max-width:760px;margin:0 auto;padding:40px 22px 24px}h1,h2,h3,h4{line-height:1.25;margin:1.4em 0 .5em}.title{margin-top:0}\
a{color:var(--accent)}pre,code{font:14px/1.5 ui-monospace,Consolas,monospace;background:var(--code);border-radius:6px}\
code{padding:.1em .35em}pre{padding:12px 14px;overflow-x:auto}pre code{padding:0;background:none}\
blockquote{margin:1em 0;padding:.2em 1em;border-left:3px solid var(--line);color:var(--muted)}\
table{border-collapse:collapse;display:block;overflow-x:auto}th,td{border:1px solid var(--line);padding:6px 10px}\
img{max-width:100%}hr{border:0;border-top:1px solid var(--line)}li:has(>input){list-style:none;margin-left:-1.3em}\
footer{max-width:760px;margin:0 auto;padding:16px 22px 40px;color:var(--muted);font-size:13px;border-top:1px solid var(--line)}";

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
    o
}
/// Only web, mail and in-page links survive; anything else (other notes, `javascript:`) goes nowhere.
fn safe_url(u: CowStr<'_>) -> CowStr<'_> {
    let l = u.trim().to_ascii_lowercase();
    if l.starts_with("https://") || l.starts_with("http://") || l.starts_with("mailto:") || l.starts_with('#') {
        u
    } else {
        CowStr::Borrowed("#")
    }
}
/// `[[Note]]`, `[[Note|shown text]]` and `![[file]]` become plain text: the other notes
/// aren't shared, so there is nothing to link to.
fn unwiki(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("[[") {
        let Some(j) = rest[i + 2..].find("]]") else { break };
        let inner = &rest[i + 2..i + 2 + j];
        if inner.contains('\n') {
            out.push_str(&rest[..i + 2]);
            rest = &rest[i + 2..];
            continue;
        }
        let before = rest[..i].strip_suffix('!').unwrap_or(&rest[..i]);
        out.push_str(before);
        let shown = inner.split_once('|').map_or(inner, |(_, a)| a);
        let shown = shown.split_once('#').map_or(shown, |(n, _)| if n.is_empty() { shown } else { n });
        out.push_str(shown.trim_end_matches(".md"));
        rest = &rest[i + 2 + j + 2..];
    }
    out.push_str(rest);
    out
}
/// A note as HTML: front matter left out, raw HTML shown as text, links made safe.
pub fn render(md: &str) -> String {
    let md = strip_front_matter(md);
    let md = unwiki(md);
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let events = Parser::new_ext(&md, opts).map(|e| match e {
        Event::Html(h) | Event::InlineHtml(h) => Event::Text(h),
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => Event::Start(Tag::Link { link_type, dest_url: safe_url(dest_url), title, id }),
        Event::Start(Tag::Image { link_type, dest_url, title, id }) => Event::Start(Tag::Image { link_type, dest_url: safe_url(dest_url), title, id }),
        e => e,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}
fn strip_front_matter(md: &str) -> &str {
    let Some(rest) = md.strip_prefix("---\n").or_else(|| md.strip_prefix("---\r\n")) else { return md };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return &rest[at..];
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_html_and_scripts_are_shown_as_text() {
        let h = render("Hi <script>alert(1)</script>\n\n<div onclick=x>a</div>\n");
        assert!(!h.contains("<script"), "{h}");
        assert!(!h.contains("<div"), "{h}");
        assert!(h.contains("&lt;script&gt;"), "{h}");
    }
    #[test]
    fn only_safe_links_survive() {
        let h = render("[a](javascript:alert(1)) [b](https://example.org) [c](Other.md) ![i](data:x)");
        assert!(!h.contains("javascript"), "{h}");
        assert!(h.contains("href=\"https://example.org\""), "{h}");
        assert!(!h.contains("Other.md"), "{h}");
    }
    #[test]
    fn wiki_links_become_text_and_front_matter_goes() {
        let h = render("---\ntags: [x]\n---\nSee [[Folder/Note|the note]] and [[Plain]] and ![[pic.png]].\n- [x] done\n");
        assert!(!h.contains("tags"), "{h}");
        assert!(h.contains("See the note and Plain and pic.png."), "{h}");
        assert!(h.contains("checkbox"), "{h}");
    }
}
