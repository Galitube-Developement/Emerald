//! Note text helpers shared in spirit with the desktop client (`src/bin/emerald.rs`):
//! tags, `[[links]]`, link resolution, backlink context, conflict copies and trash names.
//! They follow the same rules so a vault behaves the same on the phone and the computer.

use std::collections::{BTreeSet, HashMap};

/// `#tags` in a note, lowercase, once each. Headings (`# Title`) and `#` inside words don't count.
pub fn tags(text: &str) -> Vec<String> {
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

/// The targets of every `[[target|label]]`, as typed: `Note`, `Note#Heading`, `#^block`.
pub fn raw_links(text: &str) -> impl Iterator<Item = &str> + '_ {
    text.split("[[")
        .skip(1)
        .filter_map(|s| s.split_once("]]"))
        .map(|(s, _)| s.split('|').next().unwrap_or(s).trim())
        .filter(|s| !s.contains('\n') && !s.is_empty())
}

/// Split a link target into its note and the part after `#`, if any. A link like
/// `[[#Heading]]` points into the note it is written in, so its note is `None`.
pub fn split_target(raw: &str) -> (Option<String>, Option<String>) {
    let (note, anchor) = match raw.split_once('#') {
        Some((n, a)) => (n.trim(), Some(a.trim()).filter(|a| !a.is_empty()).map(str::to_owned)),
        None => (raw.trim(), None),
    };
    ((!note.is_empty()).then(|| note_name(note)), anchor)
}

/// The notes a text links to, one entry per link, ignoring links into the same note and
/// links to attachments such as `![[chart.png]]`.
pub fn links(text: &str) -> impl Iterator<Item = String> + '_ {
    raw_links(text).filter(|r| attachment(r).is_none()).filter_map(|r| split_target(r).0)
}

/// The file a link like `[[chart.png]]` names, when it names a file other than a note.
pub fn attachment(raw: &str) -> Option<&str> {
    let t = raw.split(['#', '|']).next()?.trim();
    let (_, ext) = t.rsplit_once('.')?;
    ((1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) && !ext.chars().all(|c| c.is_ascii_digit()) && !ext.eq_ignore_ascii_case("md")).then_some(t)
}

pub fn note_name(name: &str) -> String {
    let name = name.trim();
    if name.ends_with(".md") {
        name.to_owned()
    } else {
        format!("{name}.md")
    }
}

/// `Projects/Plan.md` -> `Plan.md`.
pub fn leaf_file(n: &str) -> &str {
    n.rsplit('/').next().unwrap_or(n)
}

/// Folder part including the trailing slash, or "".
pub fn folder_of(n: &str) -> &str {
    match n.rfind('/') {
        Some(i) => &n[..=i],
        None => "",
    }
}

/// How many leading folders two folder paths (`a/b/`) have in common.
fn shared_folders(a: &str, b: &str) -> usize {
    a.split_terminator('/').zip(b.split_terminator('/')).take_while(|(x, y)| x == y).count()
}

/// Finds the note a link means, the way Obsidian does: `[[Plan]]` written in
/// `Projects/Roadmap.md` reaches `Projects/Plan.md`, or any `Plan.md` in the vault when
/// the name is unique.
pub struct Links<'a> {
    names: BTreeSet<&'a str>,
    by_leaf: HashMap<String, Vec<&'a str>>,
}

impl<'a> Links<'a> {
    pub fn new(names: impl IntoIterator<Item = &'a String>) -> Self {
        let mut l = Links { names: Default::default(), by_leaf: Default::default() };
        for n in names {
            l.names.insert(n.as_str());
            l.by_leaf.entry(leaf_file(n).to_lowercase()).or_default().push(n.as_str());
        }
        l
    }

    /// The note `target` (a `Name.md` from `split_target`) means when written in `from`.
    /// A target nothing matches is returned unchanged, so following it creates that note.
    pub fn resolve(&self, from: &str, target: &str) -> String {
        let near = format!("{}{target}", folder_of(from));
        if self.names.contains(near.as_str()) {
            return near;
        }
        if self.names.contains(target) {
            return target.to_owned();
        }
        let low = target.to_lowercase();
        let Some(found) = self.by_leaf.get(leaf_file(&low)) else {
            return target.to_owned();
        };
        let tail = format!("/{low}");
        let here = folder_of(from);
        found
            .iter()
            .filter(|n| {
                let l = n.to_lowercase();
                l == low || l.ends_with(&tail)
            })
            .min_by_key(|n| (std::cmp::Reverse(shared_folders(here, folder_of(n))), n.len(), n.to_string()))
            .map_or_else(|| target.to_owned(), |n| n.to_string())
    }

    /// The notes `text` (written in `from`) links to, resolved, once each.
    pub fn targets(&self, from: &str, text: &str) -> Vec<String> {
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
pub fn link_context(text: &str, from: &str, to: &str, idx: &Links) -> Option<String> {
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

/// `Notes/Idea-conflict-0123456789abcdef.md` -> `Notes/Idea.md`.
pub fn conflict_original(n: &str) -> Option<String> {
    let (base, ext) = n.rsplit_once('.')?;
    let (orig, hash) = base.rsplit_once("-conflict-")?;
    (hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("{orig}.{ext}"))
}

/// `.trash/20261128-110501-Work__Plan.md` -> (`Work/Plan.md`, `2026-11-28 11:05`).
/// The same layout as the desktop client, so either can restore the other's deletions.
pub fn trash_entry(file: &str) -> Option<(String, String)> {
    let (date, rest) = file.split_once('-')?;
    let (time, flat) = rest.split_once('-')?;
    if date.len() != 8 || time.len() != 6 || !date.chars().chain(time.chars()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let when = format!("{}-{}-{} {}:{}", &date[..4], &date[4..6], &date[6..], &time[..2], &time[2..4]);
    Some((flat.replace("__", "/"), when))
}

/// The first `# Heading` of a note, if it has one.
pub fn title(text: &str) -> Option<String> {
    text.lines().find_map(|l| l.strip_prefix("# ")).map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// Headings of a note as (level, text, line number), skipping code blocks.
pub fn outline(text: &str) -> Vec<(usize, String, usize)> {
    let mut out = Vec::new();
    let mut in_code = false;
    for (i, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && line[level..].starts_with(' ') {
            out.push((level, line[level..].trim().to_owned(), i));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_found_but_not_headings() {
        assert_eq!(tags("# Title\nSome #idea and #Work/plan, not a#b\n```\n#code\n```"), vec!["#idea", "#work/plan"]);
        assert!(tags("#123 only digits").is_empty());
    }

    #[test]
    fn links_resolve_like_obsidian() {
        let names: Vec<String> = ["Projects/Plan.md", "Plan.md", "Reading/Deep Work.md"].iter().map(|s| s.to_string()).collect();
        let l = Links::new(&names);
        assert_eq!(l.resolve("Projects/Roadmap.md", "Plan.md"), "Projects/Plan.md");
        assert_eq!(l.resolve("Daily/x.md", "Plan.md"), "Plan.md");
        assert_eq!(l.resolve("Daily/x.md", "deep work.md"), "Reading/Deep Work.md");
        assert_eq!(l.resolve("Daily/x.md", "New.md"), "New.md");
        assert_eq!(l.targets("a.md", "[[Plan]] [[Plan|again]] ![[chart.png]] [[#Heading]]"), vec!["Plan.md"]);
    }

    #[test]
    fn backlinks_show_the_linking_sentence() {
        let names: Vec<String> = vec!["Projects/Roadmap.md".into(), "Daily/d.md".into()];
        let idx = Links::new(&names);
        assert_eq!(
            link_context("# Day\n\n- Worked on [[Projects/Roadmap|the roadmap]] all day\n", "Daily/d.md", "Projects/Roadmap.md", &idx).as_deref(),
            Some("Worked on the roadmap all day")
        );
    }

    #[test]
    fn conflict_and_trash_names() {
        assert_eq!(conflict_original("A/Idea-conflict-0123456789abcdef.md").as_deref(), Some("A/Idea.md"));
        assert_eq!(conflict_original("Idea-conflict-xyz.md"), None);
        assert_eq!(trash_entry("20261128-110501-Work__Plan.md"), Some(("Work/Plan.md".into(), "2026-11-28 11:05".into())));
        assert_eq!(trash_entry("notes.md"), None);
    }

    #[test]
    fn outline_and_title() {
        let t = "# Plan\n\n## Goals\n```\n# not\n```\n### Steps";
        assert_eq!(title(t).as_deref(), Some("Plan"));
        assert_eq!(outline(t), vec![(1, "Plan".into(), 0), (2, "Goals".into(), 2), (3, "Steps".into(), 6)]);
    }
}
