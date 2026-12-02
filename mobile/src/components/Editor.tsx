// The Markdown editor: a plain text area with a formatting bar above the keyboard,
// lists that continue on Enter, and note suggestions after typing `[[`.
import { useEffect, useMemo, useRef, useState } from "react";
import { fuzzy, leaf, stem } from "../api";
import { Icon, type IconName } from "../icons";
import { useStore } from "../store";

/** Replace `start..end` with `text`, keeping the system undo history where possible. */
function replaceRange(el: HTMLTextAreaElement, start: number, end: number, text: string, select?: [number, number]) {
  el.focus();
  el.setSelectionRange(start, end);
  if (!document.execCommand("insertText", false, text)) {
    el.setRangeText(text, start, end, "end");
    el.dispatchEvent(new Event("input", { bubbles: true }));
  }
  if (select) el.setSelectionRange(select[0], select[1]);
}

/** The text after Enter at `at` inside a list item, or null when Enter needs no help. */
export function continueList(text: string, at: number): { text: string; caret: number } | null {
  const lineStart = text.lastIndexOf("\n", at - 1) + 1;
  const line = text.slice(lineStart, at);
  const m = /^(\s*)([-*+]|(\d+)([.)]))( \[[ xX]\])?(\s+)/.exec(line);
  if (!m) return null;
  const [whole, indent, bullet, num, delim, task, space] = m;
  // Enter on an empty item ends the list.
  if (line.length === whole.length && text.slice(at, text.indexOf("\n", at) < 0 ? text.length : text.indexOf("\n", at)).trim() === "") {
    return { text: text.slice(0, lineStart) + text.slice(at), caret: lineStart };
  }
  const next = indent + (num ? `${Number(num) + 1}${delim}` : bullet) + (task ? " [ ]" : "") + space;
  return { text: text.slice(0, at) + "\n" + next + text.slice(at), caret: at + 1 + next.length };
}

/** Open `[[` link at the caret: where the name starts and what was typed so far. */
function pickAt(text: string, caret: number): { start: number; q: string } | null {
  const before = text.slice(0, caret);
  const at = before.lastIndexOf("[[");
  if (at < 0) return null;
  const q = before.slice(at + 2);
  if (/[\n\]]/.test(q)) return null;
  return { start: at + 2, q };
}

export function Editor({ text, onChange, mono }: { text: string; onChange: (t: string) => void; mono: boolean }) {
  const s = useStore();
  const ref = useRef<HTMLTextAreaElement>(null);
  const [pick, setPick] = useState<{ start: number; q: string } | null>(null);
  const [focused, setFocused] = useState(false);

  // Jump to a line (from search, the outline or a `#heading` link).
  useEffect(() => {
    const line = s.pendingLine.current;
    const el = ref.current;
    if (line === null || !el) return;
    s.pendingLine.current = null;
    const lines = text.split("\n");
    const pos = lines.slice(0, line).reduce((n, l) => n + l.length + 1, 0);
    requestAnimationFrame(() => {
      el.setSelectionRange(pos, pos + (lines[line]?.length ?? 0));
      const lh = parseFloat(getComputedStyle(el).lineHeight) || 24;
      el.closest(".note-scroll")?.scrollTo({ top: Math.max(0, line * lh - 120), behavior: "smooth" });
    });
  }, [s.reload, text === "" ? 0 : 1]);

  // Enter on Android keyboards arrives as `beforeinput`, not always as a key event.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const h = (e: InputEvent) => {
      if (e.inputType !== "insertLineBreak" && e.inputType !== "insertParagraph") return;
      if (el.selectionStart !== el.selectionEnd) return;
      const r = continueList(el.value, el.selectionStart);
      if (!r) return;
      e.preventDefault();
      const at = el.selectionStart;
      // Express the change as one replacement so it can be undone.
      let a = 0;
      while (a < at && r.text[a] === el.value[a]) a++;
      const tailOld = el.value.length;
      const tailNew = r.text.length;
      let b = 0;
      while (b < tailOld - a && b < tailNew - a && el.value[tailOld - 1 - b] === r.text[tailNew - 1 - b]) b++;
      replaceRange(el, a, tailOld - b, r.text.slice(a, tailNew - b), [r.caret, r.caret]);
    };
    el.addEventListener("beforeinput", h);
    return () => el.removeEventListener("beforeinput", h);
  }, []);

  // Keep the text area as tall as its text, so the page scrolls as one.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = el.scrollHeight + "px";
  }, [text]);

  const suggestions = useMemo(() => {
    if (!pick) return [];
    return s.notes
      .filter((n) => n !== s.open)
      .map((n) => ({ n, score: fuzzy(stem(n), pick.q) }))
      .filter((x) => x.score !== null)
      .sort((a, b) => b.score! - a.score!)
      .slice(0, 6)
      .map((x) => x.n);
  }, [pick, s.notes]);

  const update = (el: HTMLTextAreaElement) => {
    onChange(el.value);
    setPick(pickAt(el.value, el.selectionStart));
  };
  const choose = (note: string) => {
    const el = ref.current;
    if (!el || !pick) return;
    // Short name when it's unique in the vault, as Obsidian writes it.
    const short = leaf(note);
    const unique = s.notes.filter((n) => leaf(n).toLowerCase() === short.toLowerCase()).length === 1;
    const name = unique ? short : stem(note);
    const closes = el.value.slice(el.selectionStart, el.selectionStart + 2) === "]]";
    const end = el.selectionStart + (closes ? 2 : 0);
    replaceRange(el, pick.start, end, name + "]]");
    setPick(null);
  };

  // ---------------------------------------------------------------- toolbar
  const wrap = (mark: string) => {
    const el = ref.current!;
    const [a, b] = [el.selectionStart, el.selectionEnd];
    const sel = el.value.slice(a, b);
    if (sel.startsWith(mark) && sel.endsWith(mark) && sel.length >= mark.length * 2) {
      replaceRange(el, a, b, sel.slice(mark.length, -mark.length), [a, b - mark.length * 2]);
    } else {
      replaceRange(el, a, b, mark + sel + mark, [a + mark.length, b + mark.length]);
    }
  };
  /** Change the start of every selected line. */
  const lines = (fn: (line: string) => string) => {
    const el = ref.current!;
    const v = el.value;
    const a = v.lastIndexOf("\n", el.selectionStart - 1) + 1;
    let b = v.indexOf("\n", el.selectionEnd);
    if (b < 0) b = v.length;
    const out = v.slice(a, b).split("\n").map(fn).join("\n");
    replaceRange(el, a, b, out, [a + out.length, a + out.length]);
  };
  const heading = () =>
    lines((l) => {
      const m = /^(#{1,6}) /.exec(l);
      if (!m) return "# " + l;
      return m[1].length >= 3 ? l.slice(m[0].length) : "#" + l;
    });
  const bullet = () => lines((l) => (/^\s*[-*+] (?!\[)/.test(l) ? l.replace(/^(\s*)[-*+] /, "$1") : l.replace(/^(\s*)/, "$1- ")));
  const task = () =>
    lines((l) =>
      /^\s*[-*+] \[[ xX]\] /.test(l) ? l.replace(/^(\s*)[-*+] \[[ xX]\] /, "$1") : /^\s*[-*+] /.test(l) ? l.replace(/^(\s*)[-*+] /, "$1- [ ] ") : l.replace(/^(\s*)/, "$1- [ ] "),
    );
  const indent = () => lines((l) => "  " + l);
  const outdent = () => lines((l) => l.replace(/^( {1,2}|\t)/, ""));
  const insert = (t: string) => {
    const el = ref.current!;
    replaceRange(el, el.selectionStart, el.selectionEnd, t);
    update(el);
  };

  const tools: Array<[IconName, string, () => void]> = [
    ["bold", "Bold", () => wrap("**")],
    ["italic", "Italic", () => wrap("*")],
    ["heading", "Heading", heading],
    ["bullets", "List", bullet],
    ["task", "Checkbox", task],
    ["link", "Link a note", () => insert("[[")],
    ["tag", "Tag", () => insert("#")],
    ["outdent", "Outdent", outdent],
    ["indent", "Indent", indent],
  ];

  return (
    <>
      <textarea
        ref={ref}
        className={"editor" + (mono ? " mono" : "")}
        value={text}
        placeholder="Start writing…"
        spellCheck
        autoCapitalize="sentences"
        onChange={(e) => update(e.currentTarget)}
        onSelect={(e) => setPick(pickAt(e.currentTarget.value, e.currentTarget.selectionStart))}
        onFocus={() => setFocused(true)}
        onBlur={() => setTimeout(() => setFocused(false), 150)}
      />
      {focused && (
        <div className="keyboard-bar">
          {pick && suggestions.length > 0 && (
            <div className="suggestions">
              {suggestions.map((n) => (
                <button key={n} onPointerDown={(e) => e.preventDefault()} onClick={() => choose(n)}>
                  <Icon name="note" size={16} />
                  <span>{leaf(n)}</span>
                  <span className="muted small">{n.includes("/") ? n.slice(0, n.lastIndexOf("/")) : ""}</span>
                </button>
              ))}
            </div>
          )}
          <div className="tools">
            {tools.map(([icon, label, run]) => (
              // Keep the keyboard open: don't let the button take focus.
              <button key={label} aria-label={label} onPointerDown={(e) => e.preventDefault()} onClick={run}>
                <Icon name={icon} size={20} />
              </button>
            ))}
            <button aria-label="Hide keyboard" onPointerDown={(e) => e.preventDefault()} onClick={() => ref.current?.blur()}>
              <Icon name="hide" size={20} />
            </button>
          </div>
        </div>
      )}
    </>
  );
}
