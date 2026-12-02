//! File operations on one local vault folder: list, read, write, rename, trash, search and
//! the link index. Paths are vault-relative with `/` separators and are checked with the
//! same rules as the sync server (`emerald::target`), so nothing can escape the folder.

use crate::notes;
use anyhow::{anyhow, ensure, Result};
use emerald::{atomic, target};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: String,
    /// Milliseconds since 1970.
    pub modified: i64,
    pub created: i64,
    pub size: u64,
}

#[derive(Serialize, Default, Debug)]
pub struct Tree {
    pub files: Vec<FileInfo>,
    /// Every folder as `Projects/2026/`, including empty ones.
    pub dirs: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct NoteMeta {
    pub path: String,
    pub title: Option<String>,
    pub tags: Vec<String>,
    /// Resolved targets of this note's `[[links]]`.
    pub links: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct Backlink {
    pub from: String,
    pub context: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Hit {
    pub path: String,
    /// The matched line, shortened, and the char range of the match inside it.
    pub snippet: String,
    pub start: usize,
    pub end: usize,
    /// Zero-based line of the match, or `None` when only the path matched.
    pub line: Option<usize>,
}

#[derive(Serialize, Debug)]
pub struct TrashItem {
    pub file: String,
    pub path: String,
    pub when: String,
}

#[derive(Serialize, Debug)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub line: usize,
}

fn millis(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

pub struct Local {
    pub root: PathBuf,
}

impl Local {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn path(&self, name: &str) -> Result<PathBuf> {
        target(&self.root, name.trim_end_matches('/'))
    }

    pub fn tree(&self) -> Result<Tree> {
        let mut out = Tree::default();
        for entry in walkdir::WalkDir::new(&self.root)
            .min_depth(1)
            .into_iter()
            .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
        {
            let e = entry?;
            let Some(rel) = e.path().strip_prefix(&self.root).ok().and_then(|r| r.to_str()).map(|s| s.replace(std::path::MAIN_SEPARATOR, "/")) else {
                continue;
            };
            if e.file_type().is_dir() {
                out.dirs.push(format!("{rel}/"));
            } else if e.file_type().is_file() {
                let m = e.metadata()?;
                out.files.push(FileInfo { path: rel, modified: millis(m.modified()), created: millis(m.created()), size: m.len() });
            }
        }
        out.files.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));
        out.dirs.sort();
        Ok(out)
    }

    /// All Markdown notes with their text.
    pub fn notes(&self) -> Result<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        for f in self.tree()?.files {
            if f.path.ends_with(".md") {
                if let Ok(b) = fs::read(self.root.join(&f.path)) {
                    out.insert(f.path, String::from_utf8_lossy(&b).into_owned());
                }
            }
        }
        Ok(out)
    }

    pub fn read(&self, name: &str) -> Result<String> {
        let p = self.path(name)?;
        match fs::read(&p) {
            Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn write(&self, name: &str, text: &str) -> Result<()> {
        let p = self.path(name)?;
        if fs::read(&p).ok().as_deref() == Some(text.as_bytes()) {
            return Ok(());
        }
        atomic(&p, text.as_bytes())
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).map(|p| p.exists()).unwrap_or(false)
    }

    /// A free name like `Folder/Untitled 2.md` for a new note in `folder` (`""` or `A/B/`).
    pub fn free_name(&self, folder: &str, base: &str) -> String {
        let folder = if folder.is_empty() || folder.ends_with('/') { folder.to_owned() } else { format!("{folder}/") };
        (1..)
            .map(|i| if i == 1 { format!("{folder}{base}.md") } else { format!("{folder}{base} {i}.md") })
            .find(|n| !self.exists(n))
            .unwrap()
    }

    pub fn create_note(&self, folder: &str) -> Result<String> {
        let n = self.free_name(folder, "Untitled");
        atomic(&self.path(&n)?, b"")?;
        Ok(n)
    }

    pub fn create_folder(&self, name: &str) -> Result<()> {
        let p = self.path(name)?;
        ensure!(!p.exists(), "\"{name}\" already exists");
        fs::create_dir_all(p)?;
        Ok(())
    }

    /// Rename or move a note or folder. Fails if the destination is taken.
    pub fn rename(&self, from: &str, to: &str) -> Result<()> {
        let (a, b) = (self.path(from)?, self.path(to)?);
        ensure!(a.exists(), "\"{from}\" doesn't exist any more");
        // A case-only rename on a case-insensitive disk points at the same file.
        ensure!(!b.exists() || from.eq_ignore_ascii_case(to), "\"{}\" already exists", to.trim_end_matches('/'));
        if let Some(p) = b.parent() {
            fs::create_dir_all(p)?;
        }
        fs::rename(a, b)?;
        Ok(())
    }

    pub fn duplicate(&self, name: &str) -> Result<String> {
        let stem = name.trim_end_matches(".md");
        let (folder, leaf) = (notes::folder_of(stem), notes::leaf_file(stem));
        let n = self.free_name(folder, &format!("{leaf} copy"));
        fs::copy(self.path(name)?, self.path(&n)?)?;
        Ok(n)
    }

    fn trash_dir(&self) -> PathBuf {
        self.root.join(".trash")
    }

    /// Move a note or folder into the vault's `.trash` folder (not synced) and return the
    /// entry's file name for undo.
    pub fn trash(&self, name: &str) -> Result<String> {
        let name = name.trim_end_matches('/');
        let p = self.path(name)?;
        ensure!(p.exists(), "\"{name}\" doesn't exist any more");
        let dir = self.trash_dir();
        fs::create_dir_all(&dir)?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let flat = name.replace('/', "__");
        let mut file = format!("{stamp}-{flat}");
        let mut i = 2;
        while dir.join(&file).exists() {
            // Two deletions of the same name within one second: number the second one.
            file = match flat.rsplit_once('.') {
                Some((s, ext)) => format!("{stamp}-{s} {i}.{ext}"),
                None => format!("{stamp}-{flat} {i}"),
            };
            i += 1;
        }
        fs::rename(p, dir.join(&file))?;
        Ok(file)
    }

    pub fn trash_list(&self) -> Result<Vec<TrashItem>> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(self.trash_dir()) {
            for e in rd.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if let Some((path, when)) = notes::trash_entry(&file) {
                    out.push(TrashItem { file, path, when });
                }
            }
        }
        out.sort_by(|a, b| b.file.cmp(&a.file));
        Ok(out)
    }

    fn trash_file(&self, file: &str) -> Result<PathBuf> {
        ensure!(!file.contains(['/', '\\']) && !file.starts_with('.') && notes::trash_entry(file).is_some(), "Unknown trash entry");
        Ok(self.trash_dir().join(file))
    }

    /// Put a trashed entry back where it was. Returns its path.
    pub fn restore(&self, file: &str) -> Result<String> {
        let from = self.trash_file(file)?;
        let (name, _) = notes::trash_entry(file).ok_or_else(|| anyhow!("Unknown trash entry"))?;
        let to = self.path(&name)?;
        ensure!(!to.exists(), "\"{name}\" already exists");
        if let Some(p) = to.parent() {
            fs::create_dir_all(p)?;
        }
        fs::rename(from, to)?;
        Ok(name)
    }

    pub fn delete_forever(&self, file: &str) -> Result<()> {
        let p = self.trash_file(file)?;
        if p.is_dir() {
            fs::remove_dir_all(p)?;
        } else {
            fs::remove_file(p)?;
        }
        Ok(())
    }

    pub fn empty_trash(&self) -> Result<()> {
        let d = self.trash_dir();
        if d.exists() {
            fs::remove_dir_all(d)?;
        }
        Ok(())
    }

    /// Every note's title, tags and resolved links, for the sidebar, graph and `[[` picker.
    pub fn index(&self) -> Result<Vec<NoteMeta>> {
        let all = self.notes()?;
        let idx = notes::Links::new(all.keys());
        Ok(all
            .iter()
            .map(|(n, t)| NoteMeta { path: n.clone(), title: notes::title(t), tags: notes::tags(t), links: idx.targets(n, t) })
            .collect())
    }

    pub fn backlinks(&self, name: &str) -> Result<Vec<Backlink>> {
        let all = self.notes()?;
        let mut names: Vec<&String> = all.keys().collect();
        let owned = name.to_owned();
        if !all.contains_key(name) {
            names.push(&owned);
        }
        let idx = notes::Links::new(names);
        Ok(all
            .iter()
            .filter(|(n, t)| n.as_str() != name && notes::links(t).any(|l| idx.resolve(n, &l) == name))
            .map(|(n, t)| Backlink { from: n.clone(), context: notes::link_context(t, n, name, &idx) })
            .collect())
    }

    pub fn resolve(&self, from: &str, target: &str) -> Result<String> {
        let (note, _) = notes::split_target(target);
        let Some(note) = note else { return Ok(from.to_owned()) };
        let all: BTreeSet<String> = self.tree()?.files.into_iter().map(|f| f.path).collect();
        Ok(notes::Links::new(&all).resolve(from, &note))
    }

    /// Notes whose path or text contains every word of `query` (case-insensitive). `#tag`
    /// words match tags only. Path matches come first.
    pub fn search(&self, query: &str) -> Result<Vec<Hit>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut by_path = Vec::new();
        let mut by_text = Vec::new();
        for (n, t) in self.notes()? {
            let low = t.to_lowercase();
            let path_low = n.to_lowercase();
            let tags = notes::tags(&t);
            let ok = words.iter().all(|w| {
                if w.starts_with('#') && w.len() > 1 {
                    tags.iter().any(|t| t == w || t.starts_with(&format!("{w}/")))
                } else {
                    path_low.contains(w.as_str()) || low.contains(w.as_str())
                }
            });
            if !ok {
                continue;
            }
            let first = &words[0];
            if path_low.contains(first.as_str()) {
                by_path.push(Hit { path: n.clone(), snippet: String::new(), start: 0, end: 0, line: None });
                continue;
            }
            let found = t.lines().enumerate().find(|(_, l)| l.to_lowercase().contains(first.as_str()));
            let (line, snippet, start, end) = match found {
                Some((i, l)) => snippet_of(l, first).map_or((None, String::new(), 0, 0), |(s, a, b)| (Some(i), s, a, b)),
                None => (None, String::new(), 0, 0),
            };
            by_text.push(Hit { path: n, snippet, start, end, line });
        }
        by_path.extend(by_text);
        by_path.truncate(200);
        Ok(by_path)
    }

    pub fn outline(&self, name: &str) -> Result<Vec<Heading>> {
        Ok(notes::outline(&self.read(name)?).into_iter().map(|(level, text, line)| Heading { level, text, line }).collect())
    }

    /// Settle a sync conflict: write the merged text to the original note and move the
    /// conflict copy to the trash.
    pub fn resolve_conflict(&self, copy: &str, text: &str) -> Result<String> {
        let orig = notes::conflict_original(copy).ok_or_else(|| anyhow!("\"{copy}\" isn't a conflict copy"))?;
        self.write(&orig, text)?;
        self.trash(copy)?;
        Ok(orig)
    }
}

/// The part of `line` around the first match of `word` (lowercase), at most ~120 chars,
/// with the match's char range inside the snippet.
fn snippet_of(line: &str, word: &str) -> Option<(String, usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let low: Vec<char> = line.to_lowercase().chars().collect();
    // Lowercasing can change the length of some characters; fall back to the whole line then.
    let w: Vec<char> = word.chars().collect();
    let pos = if low.len() == chars.len() { (0..low.len()).find(|&i| low[i..].starts_with(&w))? } else { 0 };
    let from = pos.saturating_sub(40);
    let to = (pos + w.len() + 80).min(chars.len());
    let mut s: String = chars[from..to].iter().collect();
    let mut start = pos - from;
    if from > 0 {
        s.insert(0, '…');
        start += 1;
    }
    if to < chars.len() {
        s.push('…');
    }
    Some((s.trim_end().to_owned(), start, start + w.len()))
}

/// Folder that holds the app's local vaults, one subfolder per vault.
pub fn vaults_dir(data: &Path) -> PathBuf {
    data.join("vaults")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> (tempfile::TempDir, Local) {
        let d = tempfile::tempdir().unwrap();
        let l = Local::new(d.path().to_owned());
        (d, l)
    }

    #[test]
    fn notes_are_created_renamed_and_trashed() {
        let (_d, v) = vault();
        let a = v.create_note("").unwrap();
        assert_eq!(a, "Untitled.md");
        assert_eq!(v.create_note("").unwrap(), "Untitled 2.md");
        v.create_folder("Projects").unwrap();
        v.write("Projects/Plan.md", "# Plan\nsee [[Untitled]] #work").unwrap();
        v.rename("Untitled.md", "Projects/Idea.md").unwrap();
        assert!(v.exists("Projects/Idea.md") && !v.exists("Untitled.md"));
        assert!(v.rename("Untitled 2.md", "Projects/Plan.md").is_err());
        assert_eq!(v.duplicate("Projects/Plan.md").unwrap(), "Projects/Plan copy.md");

        let t = v.trash("Projects/Idea.md").unwrap();
        assert!(!v.exists("Projects/Idea.md"));
        let list = v.trash_list().unwrap();
        assert_eq!(list[0].path, "Projects/Idea.md");
        assert_eq!(v.restore(&t).unwrap(), "Projects/Idea.md");
        assert!(v.exists("Projects/Idea.md"));
        // The trash is a dot folder, so it never shows up in the tree (or in sync).
        v.trash("Untitled 2.md").unwrap();
        assert!(v.tree().unwrap().files.iter().all(|f| !f.path.starts_with('.')));
        assert!(v.restore("../x").is_err());
        assert!(v.write("../escape.md", "x").is_err());
    }

    #[test]
    fn search_index_and_backlinks() {
        let (_d, v) = vault();
        v.write("Projects/Plan.md", "# Plan\nShip the Android app #work").unwrap();
        v.write("Daily/2026-12-02.md", "- Worked on [[Plan|the plan]] today").unwrap();
        let hits = v.search("android").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(&hits[0].snippet[hits[0].start..hits[0].end].to_lowercase(), "android");
        assert_eq!(v.search("#work").unwrap()[0].path, "Projects/Plan.md");
        assert_eq!(v.search("daily").unwrap()[0].line, None);
        let idx = v.index().unwrap();
        let daily = idx.iter().find(|n| n.path.starts_with("Daily")).unwrap();
        assert_eq!(daily.links, vec!["Projects/Plan.md"]);
        let back = v.backlinks("Projects/Plan.md").unwrap();
        assert_eq!(back[0].from, "Daily/2026-12-02.md");
        assert_eq!(back[0].context.as_deref(), Some("Worked on the plan today"));
        assert_eq!(v.resolve("Daily/x.md", "Plan#Goals").unwrap(), "Projects/Plan.md");
    }

    #[test]
    fn conflicts_are_settled() {
        let (_d, v) = vault();
        v.write("Idea.md", "theirs").unwrap();
        v.write("Idea-conflict-0123456789abcdef.md", "mine").unwrap();
        assert_eq!(v.resolve_conflict("Idea-conflict-0123456789abcdef.md", "both").unwrap(), "Idea.md");
        assert_eq!(v.read("Idea.md").unwrap(), "both");
        assert!(!v.exists("Idea-conflict-0123456789abcdef.md"));
    }
}
