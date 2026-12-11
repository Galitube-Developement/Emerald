//! Styles for Markdown source text, so the editor can highlight it while the text itself
//! stays exactly as typed. Every byte gets a style; the result is a list of runs that
//! together cover the whole text.

use std::ops::Range;

/// What a run of Markdown source is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Text,
    /// Syntax characters such as `#`, `**` or backticks.
    Marker,
    /// Inline `code`.
    Code,
    /// A line inside a fenced code block.
    CodeBlock,
    /// The visible part of a `[[wiki link]]` or `[link](url)`.
    Link,
    /// The brackets and URL around a link.
    LinkMarker,
    /// `#tag`
    Tag,
    /// List bullets, numbers, `>` and a checked task box.
    ListMarker,
    /// Quoted text and finished tasks.
    Quiet,
    /// A ` ^block-id` at the end of a line.
    BlockId,
    /// `---`
    Rule,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub kind: Kind,
    /// Heading level 1–6, or 0.
    pub heading: u8,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// Set in monospace (code and code fences).
    pub mono: bool,
}

/// Style runs (byte ranges) covering all of `text`.
pub fn styles(text: &str) -> Vec<(Range<usize>, Style)> {
    let mut st = vec![Style::default(); text.len()];
    let mut at = 0;
    let mut fence = false;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let trimmed = body.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = !fence;
            fill(&mut st[at..at + body.len()], Style { kind: Kind::Marker, mono: true, ..Default::default() });
        } else if fence {
            fill(&mut st[at..at + body.len()], Style { kind: Kind::CodeBlock, mono: true, ..Default::default() });
        } else {
            line_styles(body, &mut st[at..at + body.len()]);
        }
        at += line.len();
    }
    let mut runs: Vec<(Range<usize>, Style)> = Vec::new();
    for (i, s) in st.into_iter().enumerate() {
        match runs.last_mut() {
            Some((r, last)) if *last == s => r.end = i + 1,
            _ => runs.push((i..i + 1, s)),
        }
    }
    runs
}

fn fill(st: &mut [Style], s: Style) {
    for x in st {
        *x = s;
    }
}

/// Byte offset where a trailing ` ^block-id` starts.
fn block_id_start(line: &str) -> Option<usize> {
    let t = line.trim_end();
    let i = t.rfind(" ^")?;
    let id = &t[i + 2..];
    (i > 0 && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some(i)
}

fn heading_level(s: &str) -> Option<usize> {
    let n = s.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&n) && s.as_bytes().get(n) == Some(&b' ')).then_some(n)
}

fn is_rule(s: &str) -> bool {
    let t = s.trim();
    t.len() >= 3 && ["-", "*", "_"].iter().any(|c| t.chars().all(|x| x.to_string() == *c || x == ' ') && t.contains(c))
}

/// Length of a list marker such as `- `, `* `, `+ ` or `12. ` at the start of `s`.
fn list_marker(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        return Some(2);
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    (digits > 0 && digits <= 9 && matches!(b.get(digits), Some(b'.' | b')')) && b.get(digits + 1) == Some(&b' ')).then_some(digits + 2)
}

fn line_styles(body: &str, st: &mut [Style]) {
    let mut end = body.len();
    if let Some(i) = block_id_start(body) {
        fill(&mut st[i..], Style { kind: Kind::BlockId, ..Default::default() });
        end = i;
    }
    let t = &body[..end];
    let ws = t.len() - t.trim_start().len();
    let rest = &t[ws..];
    let mut base = Style::default();
    let mut start = ws;
    if let Some(level) = heading_level(rest) {
        base.heading = level as u8;
        base.bold = true;
        fill(&mut st[ws..ws + level + 1], Style { kind: Kind::Marker, ..base });
        start = ws + level + 1;
    } else if is_rule(rest) {
        fill(&mut st[..end], Style { kind: Kind::Rule, ..Default::default() });
        return;
    } else if rest.starts_with('>') {
        let n = if rest.starts_with("> ") { 2 } else { 1 };
        fill(&mut st[ws..ws + n], Style { kind: Kind::ListMarker, ..Default::default() });
        base.kind = Kind::Quiet;
        base.italic = true;
        start = ws + n;
    } else if let Some(n) = list_marker(rest) {
        fill(&mut st[ws..ws + n], Style { kind: Kind::ListMarker, ..Default::default() });
        start = ws + n;
        let after = &t[start..];
        if after.starts_with("[ ] ") {
            fill(&mut st[start..start + 3], Style { kind: Kind::Marker, ..Default::default() });
            start += 3;
        } else if after.starts_with("[x] ") || after.starts_with("[X] ") {
            fill(&mut st[start..start + 3], Style { kind: Kind::ListMarker, ..Default::default() });
            start += 3;
            base.kind = Kind::Quiet;
            base.strike = true;
        }
    }
    inline(&t[start..], &mut st[start..end], base);
}

/// Where the closing `marker` for an opening one ends up: preceded by a non-space, and
/// for a single `*` or `_` not part of a doubled one.
fn find_close(s: &str, from: usize, marker: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = from + 1;
    while i + marker.len() <= s.len() {
        // Compared as bytes: `i` steps through every byte, also inside characters such as
        // "–" that take several, where slicing the string would panic.
        if b[i..].starts_with(marker.as_bytes()) && !b[i - 1].is_ascii_whitespace() {
            let single = marker.len() == 1;
            let doubled = single && (b.get(i + 1) == Some(&b[i]) || b[i - 1] == b[i]);
            let word_after = marker == "_" && b.get(i + 1).is_some_and(|c| c.is_ascii_alphanumeric());
            if !doubled && !word_after {
                return Some(i);
            }
            if doubled && single {
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    None
}

fn inline(s: &str, st: &mut [Style], base: Style) {
    fill(st, base);
    let b = s.as_bytes();
    let marker = Style { kind: Kind::Marker, heading: base.heading, bold: base.bold, ..Default::default() };
    let link_marker = Style { kind: Kind::LinkMarker, ..marker };
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'`' => {
                if let Some(j) = s[i + 1..].find('`').map(|j| i + 1 + j) {
                    let code = Style { kind: Kind::Code, mono: true, heading: base.heading, ..Default::default() };
                    fill(&mut st[i..=i], Style { kind: Kind::Marker, ..code });
                    fill(&mut st[i + 1..j], code);
                    fill(&mut st[j..=j], Style { kind: Kind::Marker, ..code });
                    i = j + 1;
                    continue;
                }
            }
            b'[' if s[i..].starts_with("[[") => {
                if let Some(j) = s[i + 2..].find("]]").map(|j| i + 2 + j) {
                    fill(&mut st[i..i + 2], link_marker);
                    fill(&mut st[i + 2..j], Style { kind: Kind::Link, ..base });
                    // `[[target|label]]` shows its label: the target and bar are syntax.
                    if let Some(bar) = s[i + 2..j].find('|') {
                        fill(&mut st[i + 2..i + 3 + bar], link_marker);
                    }
                    fill(&mut st[j..j + 2], link_marker);
                    i = j + 2;
                    continue;
                }
            }
            b'[' => {
                let close = s[i + 1..].find("](").map(|c| i + 1 + c);
                if let Some(c) = close.filter(|c| !s[i + 1..*c].contains(']')) {
                    if let Some(e) = s[c + 2..].find(')').map(|e| c + 2 + e) {
                        fill(&mut st[i..=i], link_marker);
                        inline(&s[i + 1..c], &mut st[i + 1..c], Style { kind: Kind::Link, ..base });
                        fill(&mut st[c..=e], link_marker);
                        i = e + 1;
                        continue;
                    }
                }
            }
            c @ (b'*' | b'_' | b'~') => {
                let double = b.get(i + 1) == Some(&c);
                if c == b'~' && !double {
                    i += 1;
                    continue;
                }
                let m = if double { 2 } else { 1 };
                let next_ok = s[i + m..].chars().next().is_some_and(|x| !x.is_whitespace());
                let prev_ok = c != b'_' || i == 0 || !b[i - 1].is_ascii_alphanumeric();
                if next_ok && prev_ok {
                    if let Some(j) = find_close(s, i + m - 1, &s[i..i + m]).filter(|j| *j > i + m) {
                        let mut inner = base;
                        match (c, double) {
                            (b'~', _) => inner.strike = true,
                            (_, true) => inner.bold = true,
                            _ => inner.italic = true,
                        }
                        inline(&s[i + m..j], &mut st[i + m..j], inner);
                        fill(&mut st[i..i + m], marker);
                        fill(&mut st[j..j + m], marker);
                        i = j + m;
                        continue;
                    }
                }
                i += m;
                continue;
            }
            b'#' if i == 0 || b[i - 1].is_ascii_whitespace() => {
                let len = s[i + 1..].find(|c: char| !(c.is_alphanumeric() || "-_/".contains(c))).unwrap_or(s.len() - i - 1);
                let tag = &s[i + 1..i + 1 + len];
                if !tag.is_empty() && !tag.chars().all(|c| c.is_ascii_digit()) {
                    fill(&mut st[i..i + 1 + len], Style { kind: Kind::Tag, ..base });
                    i += 1 + len;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// A part of a Markdown document for display: running text, a pipe table, or a fenced code
/// block (its language as written after the fence, and the code without the fences).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Segment {
    Text(String),
    Table(Table),
    Code { lang: String, code: String },
}

/// Horizontal alignment of a table column.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A pipe table: Markdown source of each cell, header first.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Table {
    pub align: Vec<Align>,
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The fence that opens a fenced code block on this line (already trimmed at the start),
/// such as "```" or "~~~~".
fn fence_open(t: &str) -> Option<String> {
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let f: String = t.chars().take_while(|x| *x == c).collect();
    // A backtick fence's info string can't hold backticks.
    (f.len() >= 3 && !(c == '`' && t[f.len()..].contains('`'))).then_some(f)
}
/// Whether this line (trimmed at the start, indented `indent`) closes the block `fence` opened.
fn fence_close(t: &str, indent: usize, fence: &str) -> bool {
    let c = fence.chars().next().unwrap_or('`');
    let t = t.trim_end();
    indent < 4 && t.starts_with(fence) && t.trim_start_matches(c).is_empty()
}

/// Split Markdown into running text, top-level pipe tables and top-level fenced code blocks,
/// so tables can be laid out to fit the width they get and code gets its own block. Tables
/// and code inside quotes or lists stay in the text.
pub fn segments(md: &str) -> Vec<Segment> {
    let lines: Vec<&str> = md.split_inclusive('\n').collect();
    let mut out = Vec::new();
    let mut text = String::new();
    let mut fence: Option<String> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        let indent = line.len() - t.len();
        if let Some(f) = &fence {
            if fence_close(t, indent, f) {
                fence = None;
            }
            text.push_str(line);
            i += 1;
            continue;
        }
        if let Some(f) = fence_open(t).filter(|_| indent < 4) {
            // At the left edge the block is the document's own; indented it may belong to a
            // list item, so it stays in the text.
            if indent == 0 {
                let lang = t[f.len()..].split_whitespace().next().unwrap_or("").to_owned();
                let mut code = String::new();
                let mut j = i + 1;
                while j < lines.len() {
                    let l = lines[j];
                    let lt = l.trim_start();
                    if fence_close(lt, l.len() - lt.len(), &f) {
                        break;
                    }
                    code.push_str(l);
                    j += 1;
                }
                if !text.is_empty() {
                    out.push(Segment::Text(std::mem::take(&mut text)));
                }
                if code.ends_with('\n') {
                    code.pop();
                    if code.ends_with('\r') {
                        code.pop();
                    }
                }
                out.push(Segment::Code { lang, code });
                i = j + 1;
                continue;
            }
            fence = Some(f);
            text.push_str(line);
            i += 1;
            continue;
        }
        // A table starts with a header row and a delimiter row, after a blank line or a block.
        let after_paragraph = text.lines().last().is_some_and(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
        if indent < 4 && !after_paragraph && t.contains('|') && i + 1 < lines.len() {
            let header = cells(line);
            if let Some(align) = delimiter(lines[i + 1]) {
                if align.len() == header.len() {
                    let n = align.len();
                    let fit = |mut r: Vec<String>| {
                        r.resize(n, String::new());
                        r
                    };
                    let mut rows = Vec::new();
                    let mut j = i + 2;
                    while j < lines.len() && !lines[j].trim().is_empty() && lines[j].contains('|') {
                        rows.push(fit(cells(lines[j])));
                        j += 1;
                    }
                    if !text.is_empty() {
                        out.push(Segment::Text(std::mem::take(&mut text)));
                    }
                    out.push(Segment::Table(Table { align, header, rows }));
                    i = j;
                    continue;
                }
            }
        }
        text.push_str(line);
        i += 1;
    }
    if !text.is_empty() {
        out.push(Segment::Text(text));
    }
    out
}

/// Where the task list boxes are, in order: the byte offset of the mark inside each `[ ]`,
/// `[x]` or `[X]` that starts a list item (also in quotes and nested lists). Fenced code
/// doesn't count. The preview's checkboxes are these, in the same order.
pub fn task_marks(md: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut fence: Option<String> = None;
    let mut at = 0;
    for line in md.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let t = line.trim_start();
        let indent = line.len() - t.len();
        if let Some(f) = &fence {
            if fence_close(t, indent, f) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = fence_open(t).filter(|_| indent < 4) {
            fence = Some(f);
            continue;
        }
        // Quote markers, then the list marker.
        let mut rest = t;
        while let Some(r) = rest.strip_prefix('>') {
            rest = r.trim_start();
        }
        let after = match rest.strip_prefix(['-', '*', '+']) {
            Some(r) => r,
            None => {
                let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                if digits == 0 || digits > 9 {
                    continue;
                }
                match rest[digits..].strip_prefix(['.', ')']) {
                    Some(r) => r,
                    None => continue,
                }
            }
        };
        if !after.starts_with([' ', '\t']) {
            continue;
        }
        let item = after.trim_start_matches([' ', '\t']);
        let b = item.as_bytes();
        if b.len() >= 4 && b[0] == b'[' && matches!(b[1], b' ' | b'x' | b'X') && b[2] == b']' && matches!(b[3], b' ' | b'\t') {
            out.push(start + line.len() - item.len() + 1);
        }
    }
    out
}

/// The cells of a table row: split at `|` outside code spans and not escaped.
fn cells(line: &str) -> Vec<String> {
    let mut s = line.trim();
    s = s.strip_prefix('|').unwrap_or(s);
    if s.ends_with('|') && !s.ends_with("\\|") {
        s = &s[..s.len() - 1];
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut tick = 0usize;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push('|');
                chars.next();
            }
            '`' => {
                let mut n = 1;
                while chars.peek() == Some(&'`') {
                    n += 1;
                    chars.next();
                }
                cur.push_str(&"`".repeat(n));
                if tick == 0 {
                    tick = n;
                } else if tick == n {
                    tick = 0;
                }
            }
            '|' if tick == 0 => out.push(std::mem::take(&mut cur).trim().to_owned()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_owned());
    out
}

/// The alignments of a delimiter row like `|:--|:-:|--:|`, or `None` if it isn't one.
fn delimiter(line: &str) -> Option<Vec<Align>> {
    if !line.contains('-') {
        return None;
    }
    cells(line)
        .iter()
        .map(|c| {
            let d = c.trim();
            let core = d.trim_start_matches(':').trim_end_matches(':');
            (!core.is_empty() && core.chars().all(|x| x == '-')).then(|| match (d.starts_with(':'), d.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of every run of `kind`.
    fn of(text: &str, kind: Kind) -> Vec<&str> {
        styles(text).into_iter().filter(|(_, s)| s.kind == kind).map(|(r, _)| &text[r]).collect()
    }

    #[test]
    fn runs_cover_the_text() {
        let text = "# Té\n**b** *i* `c` [[L]] [x](u) #tag ~~s~~ ^id-1\n```\ncode\n```\n> q\n- [x] done\n---\n";
        let runs = styles(text);
        assert_eq!(runs.first().unwrap().0.start, 0);
        assert_eq!(runs.last().unwrap().0.end, text.len());
        assert!(runs.windows(2).all(|w| w[0].0.end == w[1].0.start));
    }

    #[test]
    fn headings_and_emphasis() {
        let runs = styles("## Goals now");
        assert_eq!(runs[0], (0..3, Style { kind: Kind::Marker, heading: 2, bold: true, ..Default::default() }));
        assert_eq!(runs[1].1.heading, 2);
        assert_eq!(of("a **bold** b", Kind::Marker), vec!["**", "**"]);
        let s = styles("a **bold** b");
        assert!(s.iter().any(|(r, st)| &"a **bold** b"[r.clone()] == "bold" && st.bold));
        let s = styles("an *it* and snake_case_word");
        assert!(s.iter().any(|(r, st)| &"an *it* and snake_case_word"[r.clone()] == "it" && st.italic));
        assert_eq!(of("snake_case_word", Kind::Marker), Vec::<&str>::new());
        assert_eq!(of("2 * 3 * 4", Kind::Marker), Vec::<&str>::new());
    }

    #[test]
    fn links_code_tags_and_ids() {
        assert_eq!(of("see [[Plan#Goals]] now", Kind::Link), vec!["Plan#Goals"]);
        assert_eq!(of("see [[Plan]] now", Kind::LinkMarker), vec!["[[", "]]"]);
        assert_eq!(of("see [[Projects/Plan|the plan]] now", Kind::Link), vec!["the plan"]);
        assert_eq!(of("see [[Projects/Plan|the plan]] now", Kind::LinkMarker), vec!["[[Projects/Plan|", "]]"]);
        assert_eq!(of("a [site](https://x.y) b", Kind::Link), vec!["site"]);
        assert_eq!(of("a [site](https://x.y) b", Kind::LinkMarker), vec!["[", "](https://x.y)"]);
        assert_eq!(of("run `cargo **x**` ok", Kind::Code), vec!["cargo **x**"]);
        assert_eq!(of("hi #rust and #1 or a#b", Kind::Tag), vec!["#rust"]);
        assert_eq!(of("Ship it ^k3x9qa", Kind::BlockId), vec![" ^k3x9qa"]);
        assert_eq!(of("```rs\nlet x = 1;\n```", Kind::CodeBlock), vec!["let x = 1;"]);
        assert_eq!(of("# not\n```\n# code\n```", Kind::CodeBlock), vec!["# code"]);
    }

    #[test]
    fn lists_quotes_and_rules() {
        assert_eq!(of("- item\n  12. sub", Kind::ListMarker), vec!["- ", "12. "]);
        assert_eq!(of("- [x] done", Kind::ListMarker), vec!["- [x]"]);
        assert_eq!(of("- [x] done", Kind::Quiet), vec![" done"]);
        assert_eq!(of("- [ ] todo", Kind::Marker), vec!["[ ]"]);
        assert_eq!(of("> wise words", Kind::Quiet), vec!["wise words"]);
        assert_eq!(of("---", Kind::Rule), vec!["---"]);
        assert_eq!(of("-- x", Kind::Rule), Vec::<&str>::new());
    }

    #[test]
    fn tables_are_split_out() {
        let md = "# T\n\n| A | B |\n|---|:-:|\n| `x|y` | [l](u) |\n| one |\n\nafter\n```\n| a | b |\n|---|---|\n```\n";
        let seg = segments(md);
        assert_eq!(seg.len(), 4);
        assert_eq!(seg[0], Segment::Text("# T\n\n".into()));
        let Segment::Table(t) = &seg[1] else { panic!() };
        assert_eq!(t.header, ["A", "B"]);
        assert_eq!(t.align, [Align::Left, Align::Center]);
        assert_eq!(t.rows, [vec!["`x|y`".to_owned(), "[l](u)".into()], vec!["one".into(), String::new()]]);
        assert_eq!(seg[2], Segment::Text("\nafter\n".into()));
        // A table inside a code block is code.
        assert_eq!(seg[3], Segment::Code { lang: String::new(), code: "| a | b |\n|---|---|".into() });
        // Not a table: a paragraph line directly above, or no delimiter row.
        assert_eq!(segments("text\n| a |\n|---|\n").len(), 1);
        assert_eq!(segments("| a | b |\n| c | d |\n").len(), 1);
    }

    #[test]
    fn characters_of_several_bytes_never_break_styling() {
        // This line closed Emerald on start: "*" searched for its closing "*" byte by byte
        // and sliced the text inside the "–".
        let line = "- *Draft – v2 [[Plan]]* and **bold – x** `c – d` _a – b_ ~~s – t~~ #tag–x";
        let runs = styles(line);
        assert_eq!(runs.last().unwrap().0.end, line.len());
        // Every marker next to every multi-byte character, at every position.
        for ch in ["–", "é", "😀", "→"] {
            for m in ["*", "**", "_", "__", "~~", "`", "[[", "]]", "[", "](", ")", "#", "> ", "- ", "- [ ] "] {
                for n in 0..4 {
                    let text = format!("{}{m}{}{ch}{m}{}", ch.repeat(n), ch.repeat(2 - n % 2), ch.repeat(n));
                    let runs = styles(&text);
                    assert!(runs.windows(2).all(|w| w[0].0.end == w[1].0.start), "{text}");
                }
            }
        }
    }

    #[test]
    fn code_blocks_are_split_out() {
        let seg = segments("Run:\n```rust title\nlet a = 1;\n\nlet b = 2;\n```\nDone\n");
        assert_eq!(seg, [Segment::Text("Run:\n".into()), Segment::Code { lang: "rust".into(), code: "let a = 1;\n\nlet b = 2;".into() }, Segment::Text("Done\n".into())]);
        // A longer fence holds a shorter one; an open fence runs to the end.
        let seg = segments("~~~~\n~~~\n~~~~\n````md\nx");
        assert_eq!(seg, [Segment::Code { lang: String::new(), code: "~~~".into() }, Segment::Code { lang: "md".into(), code: "x".into() }]);
        // Inside a list item it stays in the text.
        assert_eq!(segments("- item\n  ```\n  code\n  ```\n").len(), 1);
    }

    #[test]
    fn task_boxes_are_found_in_order() {
        let md = "- [ ] one\n  - [x] two\n> * [X] quoted\n1. [ ] numbered\n```\n- [ ] code\n```\n- [] no\n-[ ] no\n- [ ]\ntext [ ] no\n";
        let marks: Vec<char> = task_marks(md).into_iter().map(|i| md.as_bytes()[i] as char).collect();
        assert_eq!(marks, [' ', 'x', 'X', ' ']);
        let at = task_marks(md);
        assert_eq!(&md[at[1] - 1..at[1] + 2], "[x]");
        assert_eq!(&md[at[3] - 1..at[3] + 2], "[ ]");
        assert!(md[at[3]..].starts_with(" ] numbered"));
    }
}
