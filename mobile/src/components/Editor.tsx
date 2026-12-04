// The note editor: CodeMirror with live preview (only the line being edited shows its
// Markdown), a formatting bar above the keyboard, lists that continue on Enter, note
// suggestions after `[[`, and an "Open …" chip when the cursor is in a link.
import { useEffect, useMemo, useRef, useState } from "react";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, keymap, placeholder } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, redo, redoDepth, undo, undoDepth } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, fuzzy, leaf, stem } from "../api";
import { haptic } from "../haptics";
import { Icon, type IconName } from "../icons";
import { livePreview, type LiveHandlers } from "../livepreview";
import { useStore } from "../store";

/** Open `[[` link at the caret: where the name starts and what was typed so far. */
function pickAt(line: string, col: number): { at: number; q: string } | null {
  const before = line.slice(0, col);
  const at = before.lastIndexOf("[[");
  if (at < 0) return null;
  const q = before.slice(at + 2);
  if (/[\]|]/.test(q)) return null;
  // Inside a link that's already closed: that's for the "Open …" chip, not suggestions.
  const after = line.slice(col);
  const close = after.indexOf("]]");
  const open = after.indexOf("[[");
  if (close >= 0 && (open < 0 || close < open)) return null;
  return { at: at + 2, q };
}

/** The [[link]] around column `col`, if any: its target. */
function linkAt(line: string, col: number): string | null {
  for (const m of line.matchAll(/\[\[([^\]\n]+?)\]\]/g)) {
    if (col >= m.index! && col <= m.index! + m[0].length) return m[1].split("|")[0].split("#")[0].trim() || null;
  }
  return null;
}

/** Cycle the task box on a line: plain → `- [ ]` → `- [x]` → `- [ ]`. */
export function cycleTask(line: string): string {
  if (/^\s*([-*+]|\d+[.)]) \[ \] /.test(line)) return line.replace("[ ]", "[x]");
  if (/^\s*([-*+]|\d+[.)]) \[[xX]\] /.test(line)) return line.replace(/\[[xX]\]/, "[ ]");
  if (/^\s*[-*+] /.test(line)) return line.replace(/^(\s*)[-*+] /, "$1- [ ] ");
  return line.replace(/^(\s*)/, "$1- [ ] ");
}

export function Editor({ path, text, onChange, mono }: { path: string; text: string; onChange: (t: string) => void; mono: boolean }) {
  const s = useStore();
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const [focused, setFocused] = useState(false);
  const [caret, setCaret] = useState<{ line: string; col: number; pos: number }>({ line: "", col: 0, pos: 0 });
  const [tip, setTip] = useState<string | null>(null);
  // How many steps Undo and Redo can go, to grey out their buttons.
  const [depth, setDepth] = useState({ undo: 0, redo: 0 });
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  // What a tap on a link, tag or checkbox does; read at tap time so it sees fresh state.
  const handlers = useRef<LiveHandlers>(null!);
  handlers.current = {
    link: (t) => void s.openLink(path, t),
    href: (href) => {
      if (/^https?:|^mailto:/i.test(href)) void openUrl(href).catch(() => undefined);
      else void s.openLink(path, decodeURIComponent(href).replace(/\.md$/, ""));
    },
    tag: (t) => s.browse("search", t),
    peek: async (t) => {
      haptic.press();
      s.setOverlay({ kind: "peek", path: await api.resolve(path, t) });
    },
    exists: (t) => {
      const name = t.split("#")[0].trim().toLowerCase().replace(/\.md$/, "");
      return !name || s.notes.some((n) => stem(n).toLowerCase() === name || leaf(n).toLowerCase() === name || stem(n).toLowerCase().endsWith("/" + name));
    },
  };

  useEffect(() => {
    const v = new EditorView({
      parent: host.current!,
      state: EditorState.create({
        doc: text,
        extensions: [
          history(),
          markdown({ base: markdownLanguage }),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          EditorView.lineWrapping,
          placeholder("Start writing…"),
          EditorView.contentAttributes.of({ spellcheck: "true", autocapitalize: "sentences", autocorrect: "on", "aria-label": "Note text" }),
          livePreview(handlers),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) onChangeRef.current(u.state.doc.toString());
            if (u.transactions.length) setDepth({ undo: undoDepth(u.state), redo: redoDepth(u.state) });
            if (u.focusChanged) setFocused(u.view.hasFocus);
            if (u.docChanged || u.selectionSet) {
              const head = u.state.selection.main.head;
              const line = u.state.doc.lineAt(head);
              setCaret({ line: line.text, col: head - line.from, pos: head });
            }
          }),
        ],
      }),
    });
    view.current = v;
    // Jump to a line (from search, the outline or a `#heading` link) without opening the keyboard.
    const line = s.pendingLine.current;
    if (line !== null) {
      s.pendingLine.current = null;
      const l = v.state.doc.line(Math.min(v.state.doc.lines, line + 1));
      v.dispatch({ selection: EditorSelection.range(l.from, l.to), effects: EditorView.scrollIntoView(l.from, { y: "center" }) });
    }
    // Today's note opens ready to type at its end.
    const want = s.focusPending.current;
    if (want) {
      s.focusPending.current = null;
      requestAnimationFrame(() => {
        v.focus();
        v.dispatch({ selection: { anchor: want === "end" ? v.state.doc.length : 0 }, scrollIntoView: true });
      });
    }
    // A new note's title: Enter moves on to the text.
    const focus = (e: Event) => {
      const end = (e as CustomEvent<string | undefined>).detail === "end";
      v.focus();
      if (end) v.dispatch({ selection: { anchor: v.state.doc.length }, scrollIntoView: true });
    };
    window.addEventListener("emerald:focus-editor", focus);
    return () => {
      window.removeEventListener("emerald:focus-editor", focus);
      v.destroy();
      view.current = null;
    };
  }, []);

  // ---------------------------------------------------------------- suggestions and links
  const pick = focused ? pickAt(caret.line, caret.col) : null;
  const suggestions = useMemo(() => {
    if (!pick) return [];
    return s.notes
      .filter((n) => n !== s.open)
      .map((n) => ({ n, score: fuzzy(stem(n), pick.q) }))
      .filter((x) => x.score !== null)
      .sort((a, b) => b.score! - a.score!)
      .slice(0, 6)
      .map((x) => x.n);
  }, [pick?.q, pick?.at, s.notes]);
  const here = focused && !pick ? linkAt(caret.line, caret.col) : null;

  const choose = (note: string) => {
    const v = view.current;
    if (!v || !pick) return;
    // Short name when it's unique in the vault, as Obsidian writes it.
    const short = leaf(note);
    const unique = s.notes.filter((n) => leaf(n).toLowerCase() === short.toLowerCase()).length === 1;
    const name = unique ? short : stem(note);
    const lineFrom = caret.pos - caret.col;
    const from = lineFrom + pick.at;
    const closes = v.state.sliceDoc(caret.pos, caret.pos + 2) === "]]";
    const to = caret.pos + (closes ? 2 : 0);
    v.dispatch({ changes: { from, to, insert: name + "]]" }, selection: { anchor: from + name.length + 2 } });
  };

  // ---------------------------------------------------------------- toolbar
  const run = (f: (v: EditorView) => void) => {
    const v = view.current;
    if (!v) return;
    f(v);
    v.focus();
  };
  const wrap = (mark: string) =>
    run((v) =>
      v.dispatch(
        v.state.changeByRange((r) => {
          const sel = v.state.sliceDoc(r.from, r.to);
          if (sel.length >= mark.length * 2 && sel.startsWith(mark) && sel.endsWith(mark)) {
            return { changes: { from: r.from, to: r.to, insert: sel.slice(mark.length, -mark.length) }, range: EditorSelection.range(r.from, r.to - mark.length * 2) };
          }
          return { changes: [{ from: r.from, insert: mark }, { from: r.to, insert: mark }], range: EditorSelection.range(r.from + mark.length, r.to + mark.length) };
        }),
      ),
    );
  /** Change every selected line. */
  const lines = (fn: (line: string) => string) =>
    run((v) => {
      const { from, to } = v.state.selection.main;
      const a = v.state.doc.lineAt(from);
      const b = v.state.doc.lineAt(to);
      const changes = [];
      for (let n = a.number; n <= b.number; n++) {
        const l = v.state.doc.line(n);
        const t = fn(l.text);
        if (t !== l.text) changes.push({ from: l.from, to: l.to, insert: t });
      }
      const cs = v.state.changes(changes);
      v.dispatch({ changes: cs, selection: { anchor: cs.mapPos(v.state.doc.line(b.number).to, 1) } });
    });
  const heading = () =>
    lines((l) => {
      const m = /^(#{1,6}) /.exec(l);
      if (!m) return "# " + l;
      return m[1].length >= 3 ? l.slice(m[0].length) : "#" + l;
    });
  const bullet = () => lines((l) => (/^\s*[-*+] (?!\[)/.test(l) ? l.replace(/^(\s*)[-*+] /, "$1") : l.replace(/^(\s*)/, "$1- ")));
  const insert = (t: string) =>
    run((v) => v.dispatch(v.state.replaceSelection(t)));

  const tools: Array<[IconName, string, () => void, boolean?]> = [
    ["undo", "Undo", () => run(undo), depth.undo === 0],
    ["redo", "Redo", () => run(redo), depth.redo === 0],
    ["bold", "Bold", () => wrap("**")],
    ["italic", "Italic", () => wrap("*")],
    ["heading", "Heading", heading],
    ["bullets", "List", bullet],
    ["task", "Checkbox", () => lines(cycleTask)],
    ["link", "Link a note", () => insert("[[")],
    ["tag", "Tag", () => insert("#")],
    ["outdent", "Outdent", () => lines((l) => l.replace(/^( {1,2}|\t)/, ""))],
    ["indent", "Indent", () => lines((l) => "  " + l)],
  ];

  // Long-press a toolbar button to see its name; a long press doesn't run it.
  const press = useRef<{ timer: number; fired: boolean }>({ timer: 0, fired: false });
  const tipTimer = useRef(0);
  const toolProps = (label: string, action: () => void) => ({
    "aria-label": label,
    onPointerDown: (e: React.PointerEvent) => {
      // Keep the keyboard open: don't let the button take focus.
      e.preventDefault();
      press.current.fired = false;
      clearTimeout(press.current.timer);
      press.current.timer = window.setTimeout(() => {
        press.current.fired = true;
        haptic.tick();
        clearTimeout(tipTimer.current);
        setTip(label);
      }, 450);
    },
    onPointerUp: () => {
      clearTimeout(press.current.timer);
      if (press.current.fired) tipTimer.current = window.setTimeout(() => setTip(null), 1200);
    },
    onPointerLeave: () => clearTimeout(press.current.timer),
    onContextMenu: (e: React.MouseEvent) => e.preventDefault(),
    onClick: () => {
      if (press.current.fired) return;
      action();
    },
  });

  return (
    <>
      <div ref={host} className={"cm-host" + (mono ? " mono" : "")} />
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
          {here && (
            <div className="suggestions">
              <button className="open-link" onPointerDown={(e) => e.preventDefault()} onClick={() => void s.openLink(path, here)}>
                <Icon name="link" size={16} />
                <span>Open {leaf(here)}</span>
                <Icon name="fwd" size={16} />
              </button>
            </div>
          )}
          {tip && <div className="tool-tip">{tip}</div>}
          <div className="tools">
            {tools.map(([icon, label, action, off]) => (
              <button key={label} {...toolProps(label, action)} disabled={off}>
                <Icon name={icon} size={20} />
              </button>
            ))}
            <button {...toolProps("Hide keyboard", () => view.current?.contentDOM.blur())}>
              <Icon name="hide" size={20} />
            </button>
          </div>
        </div>
      )}
    </>
  );
}
