//! Core plugins: features the user switches on or off in Settings › Core plugins.
//!
//! A plugin that is off costs nothing: the app skips its code, keeps none of its data in
//! memory and starts no threads for it. Everything here is plain text work on the open
//! note, so a plugin that is on stays cheap too.
use chrono::{DateTime, Local};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Plugin {
    Backlinks,
    Bookmarks,
    CommandPalette,
    DailyNotes,
    FileRecovery,
    Files,
    Footnotes,
    Graph,
    NoteComposer,
    OutgoingLinks,
    Outline,
    PagePreview,
    Properties,
    QuickSwitcher,
    RandomNote,
    Search,
    SlashCommands,
    Slides,
    Sync,
    TagsView,
    Templates,
    UniqueNote,
    WordCount,
    Workspaces,
}

impl Plugin {
    /// Every plugin, in the order Settings lists them (by name).
    pub const ALL: [Plugin; 24] = [
        Self::Backlinks,
        Self::Bookmarks,
        Self::CommandPalette,
        Self::DailyNotes,
        Self::FileRecovery,
        Self::Files,
        Self::Footnotes,
        Self::Graph,
        Self::NoteComposer,
        Self::OutgoingLinks,
        Self::Outline,
        Self::PagePreview,
        Self::Properties,
        Self::QuickSwitcher,
        Self::RandomNote,
        Self::Search,
        Self::SlashCommands,
        Self::Slides,
        Self::Sync,
        Self::TagsView,
        Self::Templates,
        Self::UniqueNote,
        Self::WordCount,
        Self::Workspaces,
    ];
    /// The key it is saved under. Never change one: it would reset the user's choice.
    pub fn id(self) -> &'static str {
        match self {
            Self::Backlinks => "backlinks",
            Self::Bookmarks => "bookmarks",
            Self::CommandPalette => "command-palette",
            Self::DailyNotes => "daily-notes",
            Self::FileRecovery => "file-recovery",
            Self::Files => "files",
            Self::Footnotes => "footnotes",
            Self::Graph => "graph",
            Self::NoteComposer => "note-composer",
            Self::OutgoingLinks => "outgoing-links",
            Self::Outline => "outline",
            Self::PagePreview => "page-preview",
            Self::Properties => "properties",
            Self::QuickSwitcher => "quick-switcher",
            Self::RandomNote => "random-note",
            Self::Search => "search",
            Self::SlashCommands => "slash-commands",
            Self::Slides => "slides",
            Self::Sync => "sync",
            Self::TagsView => "tags",
            Self::Templates => "templates",
            Self::UniqueNote => "unique-note",
            Self::WordCount => "word-count",
            Self::Workspaces => "workspaces",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Backlinks => "Backlinks",
            Self::Bookmarks => "Bookmarks",
            Self::CommandPalette => "Command palette",
            Self::DailyNotes => "Daily notes",
            Self::FileRecovery => "File recovery",
            Self::Files => "Files",
            Self::Footnotes => "Footnotes view",
            Self::Graph => "Graph view",
            Self::NoteComposer => "Note composer",
            Self::OutgoingLinks => "Outgoing links",
            Self::Outline => "Outline",
            Self::PagePreview => "Page preview",
            Self::Properties => "Properties view",
            Self::QuickSwitcher => "Quick switcher",
            Self::RandomNote => "Random note",
            Self::Search => "Search",
            Self::SlashCommands => "Slash commands",
            Self::Slides => "Slides",
            Self::Sync => "Sync",
            Self::TagsView => "Tags view",
            Self::Templates => "Templates",
            Self::UniqueNote => "Unique note creator",
            Self::WordCount => "Word count",
            Self::Workspaces => "Workspaces",
        }
    }
    pub fn desc(self) -> &'static str {
        match self {
            Self::Backlinks => "Show the notes that link to the current note, with the sentence around each link, in the side panel.",
            Self::Bookmarks => "Save shortcuts to notes you use often. Star a note with the button at its top; find it under Bookmarks in the sidebar.",
            Self::CommandPalette => "Use Ctrl+K or Ctrl+P and begin typing to run a command or jump to a note.",
            Self::DailyNotes => "Create or open today's daily note, in a folder and date format you choose, optionally from a template.",
            Self::FileRecovery => "Keep earlier versions of your notes on this computer and restore one after an accidental change. Snapshots stay outside the vault and are never synced.",
            Self::Files => "Browse the files and folders in your vault in the sidebar.",
            Self::Footnotes => "List the footnotes of the current note ([^1]) in the side panel.",
            Self::Graph => "Visualize the relationships between your notes, for the whole vault or around the current note.",
            Self::NoteComposer => "Merge a note into another one, or extract the selected text into a new note and link it.",
            Self::OutgoingLinks => "Show the notes the current note links to, and the files it attaches.",
            Self::Outline => "Show the headings of the current note in the side panel; click one to go there.",
            Self::PagePreview => "Click a link to preview the note beside the editor. When this is off, links open the note.",
            Self::Properties => "Show the properties (YAML front matter) of the current note in the side panel.",
            Self::QuickSwitcher => "Jump to other notes with your keyboard: Ctrl+O. Search moves to Ctrl+Shift+F.",
            Self::RandomNote => "Open a random note to rediscover or review it, from the command palette.",
            Self::Search => "Search for words in all notes from the sidebar.",
            Self::SlashCommands => "Type / at the start of a line to insert headings, lists, tables, the date, a template and more.",
            Self::Slides => "Present a note as slides. Separate slides with a line holding only ---.",
            Self::Sync => "Keep this vault in sync with an Emerald server. When this is off, nothing is uploaded or downloaded.",
            Self::TagsView => "List all #tags and how many notes use each in the sidebar.",
            Self::Templates => "Insert a note from your templates folder, with {{title}}, {{date}} and {{time}} filled in.",
            Self::UniqueNote => "Create notes named with a timestamp, for zettelkasten or slip-box workflows.",
            Self::WordCount => "Show the word and character count of the current note in the status bar.",
            Self::Workspaces => "Save the open tabs and panels as a named workspace and switch back to it later.",
        }
    }
    /// On for someone who never changed it.
    pub fn default_on(self) -> bool {
        !matches!(self, Self::Footnotes | Self::RandomNote | Self::SlashCommands | Self::Slides | Self::UniqueNote | Self::Workspaces)
    }
    /// It has options under its gear button.
    pub fn has_options(self) -> bool {
        matches!(self, Self::DailyNotes | Self::FileRecovery | Self::Templates | Self::UniqueNote)
    }
}

/// The plugins' saved choices and options.
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct PluginPrefs {
    /// Plugins the user switched away from their default, by id. Only differences are
    /// kept, so a new plugin starts at its own default.
    pub switched: BTreeMap<String, bool>,
    pub daily_folder: String,
    pub daily_format: String,
    /// A note whose text a new daily note starts with; empty for none.
    pub daily_template: String,
    pub templates_folder: String,
    pub template_date: String,
    pub template_time: String,
    pub unique_folder: String,
    pub unique_format: String,
    /// At most one snapshot of a note this often.
    pub recovery_minutes: u32,
    /// Snapshots older than this are deleted.
    pub recovery_days: u32,
}
impl Default for PluginPrefs {
    fn default() -> Self {
        Self {
            switched: BTreeMap::new(),
            daily_folder: "Daily".into(),
            daily_format: "%Y-%m-%d".into(),
            daily_template: String::new(),
            templates_folder: "Templates".into(),
            template_date: "%Y-%m-%d".into(),
            template_time: "%H:%M".into(),
            unique_folder: String::new(),
            unique_format: "%Y%m%d%H%M".into(),
            recovery_minutes: 5,
            recovery_days: 7,
        }
    }
}
impl PluginPrefs {
    pub fn is_on(&self, p: Plugin) -> bool {
        self.switched.get(p.id()).copied().unwrap_or(p.default_on())
    }
    pub fn set(&mut self, p: Plugin, on: bool) {
        if on == p.default_on() {
            self.switched.remove(p.id());
        } else {
            self.switched.insert(p.id().into(), on);
        }
    }
    /// Today's (or any day's) daily note, as `Daily/2026-12-01.md`.
    pub fn daily_name(&self, now: DateTime<Local>) -> String {
        in_folder(&self.daily_folder, &stamp(now, &self.daily_format, "%Y-%m-%d"))
    }
    /// A timestamped name for a new note, before making it unique.
    pub fn unique_name(&self, now: DateTime<Local>) -> String {
        in_folder(&self.unique_folder, &stamp(now, &self.unique_format, "%Y%m%d%H%M"))
    }
    /// The templates folder as a path prefix, like `Templates/`, or empty for the whole vault.
    pub fn templates_prefix(&self) -> String {
        let f = self.templates_folder.trim().trim_matches('/');
        if f.is_empty() {
            String::new()
        } else {
            format!("{f}/")
        }
    }
    /// A template's text with its placeholders filled in.
    pub fn fill(&self, template: &str, title: &str, now: DateTime<Local>) -> String {
        fill_template(template, title, now, &self.template_date, &self.template_time)
    }
}

/// `{folder}/{name}.md`, without a leading slash for the top level.
fn in_folder(folder: &str, name: &str) -> String {
    let f = folder.trim().trim_matches('/');
    // A format may produce characters file names can't hold, like the colon in 09:05.
    let name: String = name.trim().trim_matches('/').chars().map(|c| if matches!(c, ':' | '\\' | '*' | '?' | '"' | '<' | '>' | '|') { '-' } else { c }).collect();
    if f.is_empty() {
        format!("{name}.md")
    } else {
        format!("{f}/{name}.md")
    }
}

/// The format is usable: chrono panics on display for an invalid one, so check first.
pub fn valid_format(fmt: &str) -> bool {
    !fmt.trim().is_empty() && chrono::format::StrftimeItems::new(fmt).all(|i| !matches!(i, chrono::format::Item::Error))
}
/// `now` in `fmt`, or in `fallback` when `fmt` isn't a valid format.
pub fn stamp(now: DateTime<Local>, fmt: &str, fallback: &str) -> String {
    now.format(if valid_format(fmt) { fmt } else { fallback }).to_string()
}

/// Fill `{{title}}`, `{{date}}`, `{{time}}`, and `{{date:FORMAT}}` / `{{time:FORMAT}}`.
pub fn fill_template(template: &str, title: &str, now: DateTime<Local>, date_fmt: &str, time_fmt: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = after[..end].trim();
        let (name, fmt) = key.split_once(':').map_or((key, None), |(n, f)| (n.trim(), Some(f.trim())));
        match (name, fmt) {
            ("title", _) => out.push_str(title),
            ("date", f) => out.push_str(&stamp(now, f.unwrap_or(date_fmt), "%Y-%m-%d")),
            ("time", f) => out.push_str(&stamp(now, f.unwrap_or(time_fmt), "%H:%M")),
            _ => out.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Words and characters in `text`.
pub fn word_count(text: &str) -> (usize, usize) {
    // A word is a run of letters or digits; punctuation and Markdown marks don't count.
    let words = text.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’' || c == '-' || c == '_')).filter(|w| w.chars().any(char::is_alphanumeric)).count();
    (words, text.chars().count())
}

/// The note's footnotes in the order they are first used: label and definition, if any.
/// Definitions that are never used come last.
pub fn footnotes(text: &str) -> Vec<(String, Option<String>)> {
    let mut defs: BTreeMap<String, String> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut fence = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if let Some(rest) = t.strip_prefix("[^") {
            if let Some((label, def)) = rest.split_once("]:") {
                if !label.is_empty() && !label.contains(']') {
                    defs.insert(label.to_owned(), def.trim().to_owned());
                    continue;
                }
            }
        }
        let mut s = t;
        while let Some(i) = s.find("[^") {
            let r = &s[i + 2..];
            match r.find(']') {
                Some(j) if j > 0 => {
                    let label = &r[..j];
                    if !order.iter().any(|o| o == label) {
                        order.push(label.to_owned());
                    }
                    s = &r[j + 1..];
                }
                _ => break,
            }
        }
    }
    let mut out: Vec<(String, Option<String>)> = order.iter().map(|l| (l.clone(), defs.get(l).cloned())).collect();
    for (l, d) in defs {
        if !order.contains(&l) {
            out.push((l, Some(d)));
        }
    }
    out
}

/// The note's properties: the `key: value` lines of its YAML front matter. List items
/// (`  - a`) join their key's value with commas.
pub fn properties(text: &str) -> Vec<(String, String)> {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for line in lines {
        let t = line.trim_end();
        if t == "---" || t == "..." {
            return out;
        }
        if let Some(item) = t.trim_start().strip_prefix("- ").filter(|_| t.starts_with(' ') || t.starts_with('-')) {
            if let Some((_, v)) = out.last_mut() {
                if !v.is_empty() {
                    v.push_str(", ");
                }
                v.push_str(unquote(item.trim()));
            }
            continue;
        }
        if let Some((k, v)) = t.split_once(':') {
            if !k.starts_with(' ') && !k.trim().is_empty() {
                let v = v.trim();
                let v = v.strip_prefix('[').and_then(|v| v.strip_suffix(']')).map_or_else(|| unquote(v).to_owned(), |l| l.split(',').map(|x| unquote(x.trim())).collect::<Vec<_>>().join(", "));
                out.push((k.trim().to_owned(), v));
            }
        }
    }
    // No closing line: it wasn't front matter.
    Vec::new()
}
fn unquote(s: &str) -> &str {
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))).unwrap_or(s)
}

/// A note split into slides at lines holding only `---` (outside code blocks). Empty
/// slides are left out.
pub fn slides(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut fence = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
        }
        if !fence && t == "---" {
            out.push(std::mem::take(&mut cur));
            continue;
        }
        cur.push_str(line);
        cur.push('\n');
    }
    out.push(cur);
    out.retain(|s| !s.trim().is_empty());
    out
}

/// Where the cursor goes in a slash command's text; without it, the cursor goes to the end.
pub const CURSOR: &str = "{cursor}";
/// What a slash command inserts. Commands without text do something else (see the app).
pub const SLASH: [(&str, &str, &str); 15] = [
    ("h1", "Heading 1", "# "),
    ("h2", "Heading 2", "## "),
    ("h3", "Heading 3", "### "),
    ("bullet", "Bulleted list", "- "),
    ("number", "Numbered list", "1. "),
    ("task", "Task", "- [ ] "),
    ("quote", "Quote", "> "),
    ("callout", "Callout", "> [!note]\n> {cursor}"),
    ("code", "Code block", "```\n{cursor}\n```"),
    ("table", "Table", "| Column | Column |\n| --- | --- |\n| | |"),
    ("divider", "Divider", "---\n"),
    ("link", "Link to a note", "[[{cursor}"),
    ("date", "Today's date", ""),
    ("time", "Current time", ""),
    ("template", "Insert template…", ""),
];
/// A `/command` being typed at the start of a line: where the `/` is (in chars) and
/// what follows it.
pub fn slash_at(text: &str, cursor: usize) -> Option<(usize, String)> {
    let before: String = text.chars().take(cursor).collect();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &before[line_start..];
    let slash = line.find('/')?;
    if !line[..slash].trim().is_empty() {
        return None;
    }
    let q = &line[slash + 1..];
    if q.chars().any(|c| !c.is_alphanumeric() && c != ' ') || q.len() > 24 || q.starts_with(' ') {
        return None;
    }
    Some((before[..line_start + slash].chars().count(), q.to_owned()))
}

// ---------------------------------------------------------------- file recovery

/// Where the snapshots of one note in one vault are kept.
pub fn snapshot_dir(base: &Path, vault_root: &Path, note: &str) -> PathBuf {
    // Short hashes keep the path well under Windows' length limit.
    let short = |b: &[u8]| emerald::digest(b)[..16].to_owned();
    base.join(short(vault_root.to_string_lossy().as_bytes())).join(short(note.as_bytes()))
}
fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// A note's snapshots, newest first: (seconds since 1970, file).
pub fn snapshots(dir: &Path) -> Vec<(u64, PathBuf)> {
    let mut v: Vec<(u64, PathBuf)> = fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".md")).and_then(|n| n.parse().ok()).map(|t| (t, e.path()))).collect())
        .unwrap_or_default();
    v.sort_by_key(|s| std::cmp::Reverse(s.0));
    v
}
/// Keep `text` as a snapshot of the note, unless the newest one is younger than `every`
/// or already holds the same text. Snapshots older than `keep` are deleted. Says whether
/// it wrote one.
pub fn snapshot(dir: &Path, text: &str, now: SystemTime, every: Duration, keep: Duration) -> anyhow::Result<bool> {
    let list = snapshots(dir);
    let now_s = secs(now);
    for (t, p) in &list {
        if now_s.saturating_sub(*t) > keep.as_secs() {
            let _ = fs::remove_file(p);
        }
    }
    if let Some((t, p)) = list.first() {
        if now_s.saturating_sub(*t) < every.as_secs() || fs::read_to_string(p).is_ok_and(|old| old == text) {
            return Ok(false);
        }
    }
    fs::create_dir_all(dir)?;
    // Two snapshots in one second (forced ones) take the next free second.
    let mut s = now_s.max(list.first().map_or(0, |l| l.0 + 1));
    while dir.join(format!("{s}.md")).exists() {
        s += 1;
    }
    emerald::atomic(&dir.join(format!("{s}.md")), text.as_bytes())?;
    Ok(true)
}
/// When a snapshot was taken, in local time.
pub fn snapshot_time(t: u64) -> DateTime<Local> {
    DateTime::from(UNIX_EPOCH + Duration::from_secs(t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 1, 9, 5, 0).unwrap()
    }
    #[test]
    fn defaults_and_switching() {
        let mut p = PluginPrefs::default();
        assert!(p.is_on(Plugin::Backlinks) && !p.is_on(Plugin::Slides));
        p.set(Plugin::Slides, true);
        p.set(Plugin::Backlinks, false);
        assert!(p.is_on(Plugin::Slides) && !p.is_on(Plugin::Backlinks));
        p.set(Plugin::Backlinks, true);
        assert!(!p.switched.contains_key("backlinks"), "only changes from the default are kept");
        let ids: std::collections::BTreeSet<_> = Plugin::ALL.iter().map(|p| p.id()).collect();
        assert_eq!(ids.len(), Plugin::ALL.len(), "ids are unique");
    }
    #[test]
    fn daily_and_unique_names() {
        let mut p = PluginPrefs::default();
        assert_eq!(p.daily_name(at()), "Daily/2026-12-01.md");
        p.daily_folder = "/Journal/".into();
        p.daily_format = "%d.%m.%Y".into();
        assert_eq!(p.daily_name(at()), "Journal/01.12.2026.md");
        p.daily_format = "%Q bad".into();
        assert_eq!(p.daily_name(at()), "Journal/2026-12-01.md", "an invalid format falls back");
        assert_eq!(p.unique_name(at()), "202612010905.md");
        p.unique_format = "%H:%M".into();
        assert_eq!(p.unique_name(at()), "09-05.md", "characters files can't hold are replaced");
    }
    #[test]
    fn templates_fill_placeholders() {
        let p = PluginPrefs::default();
        assert_eq!(p.fill("# {{title}}\n{{date}} {{time}} {{date:%Y}} {{other}} {{", "Plan", at()), "# Plan\n2026-12-01 09:05 2026 {{other}} {{");
    }
    #[test]
    fn counts_words() {
        assert_eq!(word_count("# Hello, world!\n- it's a well-known [[link]] 42").0, 7);
        assert_eq!(word_count("").0, 0);
    }
    #[test]
    fn finds_footnotes() {
        let t = "A claim[^1] and another[^b].\n\n[^b]: Second.\n[^1]: First.\n[^x]: Unused.\n```\n[^c]\n```";
        assert_eq!(
            footnotes(t),
            vec![("1".into(), Some("First.".into())), ("b".into(), Some("Second.".into())), ("x".into(), Some("Unused.".into()))]
        );
        assert_eq!(footnotes("missing[^m]"), vec![("m".into(), None)]);
    }
    #[test]
    fn reads_properties() {
        let t = "---\ntitle: \"Plan\"\ntags: [a, b]\naliases:\n  - One\n  - Two\n---\nBody: not a property";
        assert_eq!(properties(t), vec![("title".into(), "Plan".into()), ("tags".into(), "a, b".into()), ("aliases".into(), "One, Two".into())]);
        assert!(properties("---\nno end").is_empty());
        assert!(properties("text\n---\na: b\n---").is_empty());
    }
    #[test]
    fn splits_slides() {
        assert_eq!(slides("# One\n---\n\n---\n# Two\n```\n---\n```\n"), vec!["# One\n".to_owned(), "# Two\n```\n---\n```\n".to_owned()]);
    }
    #[test]
    fn slash_only_at_line_start() {
        assert_eq!(slash_at("text\n/he", 8), Some((5, "he".into())));
        assert_eq!(slash_at("  /", 3), Some((2, String::new())));
        assert_eq!(slash_at("a/b", 3), None);
        assert_eq!(slash_at("/a/b", 4), None);
        assert_eq!(slash_at("ünï\n/x", 6), Some((4, "x".into())));
    }
    #[test]
    fn snapshots_are_throttled_and_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("n");
        let t0 = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let min = Duration::from_secs(60);
        let day = Duration::from_secs(86_400);
        assert!(snapshot(&d, "one", t0, min, day).unwrap());
        assert!(!snapshot(&d, "two", t0 + Duration::from_secs(10), min, day).unwrap(), "too soon");
        assert!(!snapshot(&d, "one", t0 + Duration::from_secs(120), min, day).unwrap(), "same text");
        assert!(snapshot(&d, "two", t0 + Duration::from_secs(120), min, day).unwrap());
        assert!(snapshot(&d, "three", t0 + Duration::from_secs(120), Duration::ZERO, day).unwrap(), "forced");
        assert_eq!(snapshots(&d).len(), 3);
        assert!(snapshot(&d, "four", t0 + day * 2, min, day).unwrap());
        assert_eq!(snapshots(&d).len(), 1, "old snapshots are deleted");
    }
}
