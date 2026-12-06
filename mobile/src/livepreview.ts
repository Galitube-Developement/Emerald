// Live preview for the CodeMirror editor: the note reads as rendered text, and only the
// line being edited shows its Markdown. Headings, emphasis, code, quotes, rules, links,
// [[wikilinks]], #tags, bullets and checkboxes are drawn in place; links, tags and
// checkboxes stay tappable while writing.
import { type Range } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";
import { Decoration, EditorView, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { bulletGlyph } from "./lists";

export interface LiveHandlers {
  /** A [[wikilink]] target was tapped. */
  link: (target: string) => void;
  /** A Markdown link or bare URL was tapped. */
  href: (href: string) => void;
  tag: (tag: string) => void;
  /** Long-press on a [[wikilink]]. */
  peek: (target: string) => void;
  /** Whether a link target names an existing note, to dim links to missing ones. */
  exists: (target: string) => boolean;
}

class Checkbox extends WidgetType {
  constructor(readonly checked: boolean) {
    super();
  }
  eq(o: Checkbox) {
    return o.checked === this.checked;
  }
  toDOM() {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = this.checked;
    box.className = "cm-task-box";
    box.setAttribute("aria-label", this.checked ? "Done" : "To do");
    return box;
  }
  ignoreEvent() {
    return false;
  }
}

/** A bullet: `-` draws a dot, `*` a dash and `+` an arrow (see lists.ts). */
class Bullet extends WidgetType {
  constructor(readonly glyph: string) {
    super();
  }
  eq(o: Bullet) {
    return o.glyph === this.glyph;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-bullet";
    s.textContent = this.glyph;
    return s;
  }
}
const BULLETS = new Map(["-", "*", "+"].map((m) => [m, Decoration.replace({ widget: new Bullet(bulletGlyph(m)) })]));
const NUMBER = Decoration.mark({ class: "cm-listnum" });

class Rule extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-rule";
    return s;
  }
}

const hide = Decoration.replace({});
const WIKI = /\[\[([^\]\n]+?)\]\]/g;
const TAG = /(^|[\s(])(#[\p{L}\p{N}_/-]*\p{L}[\p{L}\p{N}_/-]*)/gu;
const URL_RE = /\bhttps?:\/\/[^\s<>()]+[^\s<>().,;:!?'"]/g;

/** Lines that show their Markdown: the ones holding a cursor, while the editor has focus. */
function activeLines(view: EditorView): Set<number> {
  const out = new Set<number>();
  if (!view.hasFocus) return out;
  for (const r of view.state.selection.ranges) {
    const a = view.state.doc.lineAt(r.from).number;
    const b = view.state.doc.lineAt(r.to).number;
    for (let n = a; n <= b; n++) out.add(n);
  }
  return out;
}

function build(view: EditorView, h: LiveHandlers): DecorationSet {
  const { state } = view;
  const doc = state.doc;
  const active = activeLines(view);
  const isActive = (pos: number) => active.has(doc.lineAt(pos).number);
  const cursorIn = (a: number, b: number) => view.hasFocus && state.selection.ranges.some((r) => r.from <= b && r.to >= a);
  const out: Range<Decoration>[] = [];
  const lineClass = (pos: number, cls: string) => out.push(Decoration.line({ class: cls }).range(doc.lineAt(pos).from));
  // Ranges inside code, where links and tags aren't links and tags.
  const code: Array<[number, number]> = [];
  // Ranges already drawn as Markdown links, so bare URLs inside them are left alone.
  const linked: Array<[number, number]> = [];

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (n) => {
        const name = n.name;
        const heading = /^ATXHeading(\d)$/.exec(name);
        if (heading) {
          lineClass(n.from, `cm-h cm-h${heading[1]}`);
          return;
        }
        switch (name) {
          case "HeaderMark": {
            if (!isActive(n.from) && n.node.parent?.name.startsWith("ATXHeading")) {
              const end = doc.sliceString(n.to, n.to + 1) === " " ? n.to + 1 : n.to;
              out.push(hide.range(n.from, end));
            }
            return;
          }
          case "Emphasis":
            out.push(Decoration.mark({ class: "cm-em" }).range(n.from, n.to));
            return;
          case "StrongEmphasis":
            out.push(Decoration.mark({ class: "cm-strong" }).range(n.from, n.to));
            return;
          case "Strikethrough":
            out.push(Decoration.mark({ class: "cm-strike" }).range(n.from, n.to));
            return;
          case "InlineCode":
            code.push([n.from, n.to]);
            out.push(Decoration.mark({ class: "cm-code" }).range(n.from, n.to));
            return;
          case "EmphasisMark":
          case "StrikethroughMark":
            if (!isActive(n.from)) out.push(hide.range(n.from, n.to));
            return;
          case "CodeMark":
            if (n.node.parent?.name === "InlineCode" && !isActive(n.from)) out.push(hide.range(n.from, n.to));
            return;
          case "FencedCode":
          case "CodeBlock": {
            code.push([n.from, n.to]);
            for (let p = n.from; p <= n.to; ) {
              const line = doc.lineAt(p);
              lineClass(line.from, "cm-codeblock");
              p = line.to + 1;
            }
            return false;
          }
          case "Blockquote": {
            for (let p = n.from; p <= n.to; ) {
              const line = doc.lineAt(p);
              lineClass(line.from, "cm-quote");
              p = line.to + 1;
            }
            return;
          }
          case "QuoteMark": {
            if (!isActive(n.from)) {
              const end = doc.sliceString(n.to, n.to + 1) === " " ? n.to + 1 : n.to;
              out.push(hide.range(n.from, end));
            }
            return;
          }
          case "HorizontalRule":
            if (!isActive(n.from)) out.push(Decoration.replace({ widget: new Rule() }).range(n.from, n.to));
            return;
          case "Link": {
            const marks = [];
            let url = "";
            for (let c = n.node.firstChild; c; c = c.nextSibling) {
              if (c.name === "LinkMark") marks.push(c);
              if (c.name === "URL") url = doc.sliceString(c.from, c.to);
            }
            // [text](url): hide the brackets and the address, keep the text tappable.
            if (marks.length >= 2 && url && doc.sliceString(n.from, n.from + 1) === "[") {
              linked.push([n.from, n.to]);
              const textFrom = marks[0].to;
              const textTo = marks[1].from;
              out.push(Decoration.mark({ class: "cm-link", attributes: { "data-href": url } }).range(textFrom, textTo));
              if (!isActive(n.from)) {
                out.push(hide.range(n.from, textFrom));
                out.push(hide.range(textTo, n.to));
              }
            }
            return false;
          }
          case "ListMark": {
            const item = n.node.parent;
            const task = item?.getChild("Task");
            const marker = task?.getChild("TaskMarker");
            if (marker) {
              // "- [ ] " becomes a checkbox, unless the cursor is inside it.
              const end = doc.sliceString(marker.to, marker.to + 1) === " " ? marker.to + 1 : marker.to;
              const checked = /x/i.test(doc.sliceString(marker.from, marker.to));
              lineClass(n.from, checked ? "cm-task cm-done" : "cm-task");
              if (!cursorIn(n.from, end - 1)) out.push(Decoration.replace({ widget: new Checkbox(checked) }).range(n.from, end));
            } else if (item?.parent?.name === "BulletList" && !isActive(n.from)) {
              out.push(BULLETS.get(doc.sliceString(n.from, n.to))!.range(n.from, n.to));
            } else if (item?.parent?.name === "OrderedList") {
              out.push(NUMBER.range(n.from, n.to));
            }
            return;
          }
        }
      },
    });
  }

  const inCode = (a: number) => code.some(([f, t]) => a >= f && a < t);
  for (const { from, to } of view.visibleRanges) {
    const text = doc.sliceString(from, to);
    for (const m of text.matchAll(WIKI)) {
      const a = from + m.index!;
      const b = a + m[0].length;
      if (inCode(a)) continue;
      const inner = m[1];
      const bar = inner.indexOf("|");
      const target = bar >= 0 ? inner.slice(0, bar) : inner;
      const cls = "cm-wikilink" + (h.exists(target) ? "" : " missing");
      if (isActive(a)) {
        out.push(Decoration.mark({ class: cls + " raw", attributes: { "data-target": target } }).range(a, b));
      } else {
        const labelFrom = bar >= 0 ? a + 2 + bar + 1 : a + 2;
        out.push(hide.range(a, labelFrom));
        out.push(Decoration.mark({ class: cls, attributes: { "data-target": target } }).range(labelFrom, b - 2));
        out.push(hide.range(b - 2, b));
      }
    }
    for (const m of text.matchAll(TAG)) {
      const a = from + m.index! + m[1].length;
      if (inCode(a) || isHeadingMark(view, a)) continue;
      out.push(Decoration.mark({ class: "cm-tag", attributes: { "data-tag": m[2] } }).range(a, a + m[2].length));
    }
    for (const m of text.matchAll(URL_RE)) {
      const a = from + m.index!;
      if (inCode(a) || linked.some(([f, t]) => a >= f && a < t)) continue;
      out.push(Decoration.mark({ class: "cm-link", attributes: { "data-href": m[0] } }).range(a, a + m[0].length));
    }
  }
  return Decoration.set(out, true);
}

/** "#" at the start of a heading line is Markdown, not a tag. */
function isHeadingMark(view: EditorView, pos: number) {
  const line = view.state.doc.lineAt(pos);
  return pos === line.from && /^#{1,6}(\s|$)/.test(line.text);
}

/** Toggle `[ ]` / `[x]` in the task item that starts at `pos`. */
function toggleTaskAt(view: EditorView, pos: number) {
  const line = view.state.doc.lineAt(pos);
  const m = /^(\s*(?:[-*+]|\d+[.)]) \[)([ xX])\]/.exec(line.text);
  if (!m) return;
  const at = line.from + m[1].length;
  view.dispatch({ changes: { from: at, to: at + 1, insert: m[2] === " " ? "x" : " " } });
}

/**
 * What the decorations depend on besides the text: the lines showing their Markdown and,
 * on those lines, whether a cursor touches a task box. Moving the cursor along a line
 * leaves it unchanged, so typing and caret moves don't redraw the whole view.
 */
function selectionKey(view: EditorView): string {
  if (!view.hasFocus) return "";
  const doc = view.state.doc;
  return view.state.selection.ranges
    .map((r) => {
      const a = doc.lineAt(r.from);
      const b = doc.lineAt(r.to);
      // A task box ends within the first few columns after the indent.
      const box = /^\s*(?:[-*+]|\d+[.)]) \[/.test(a.text) ? Math.min(r.from - a.from, a.text.length - a.text.trimStart().length + 8) : -1;
      return `${a.number}-${b.number}:${box}`;
    })
    .join(",");
}

/** Live preview with tappable links, tags and checkboxes. `handlers` is read at tap time. */
export function livePreview(handlers: { current: LiveHandlers }) {
  const plugin = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      key: string;
      constructor(view: EditorView) {
        this.decorations = build(view, handlers.current);
        this.key = selectionKey(view);
      }
      update(u: ViewUpdate) {
        const key = u.selectionSet || u.focusChanged ? selectionKey(u.view) : this.key;
        if (u.docChanged || u.viewportChanged || key !== this.key || syntaxTree(u.startState) !== syntaxTree(u.state)) {
          this.decorations = build(u.view, handlers.current);
        }
        this.key = key;
      }
    },
    { decorations: (v) => v.decorations },
  );

  // Taps: act on touchend when the finger didn't move, so scrolling over a link doesn't
  // open it; a long press on a wikilink peeks. Mouse clicks (and tests) use mousedown.
  let touch: { el: HTMLElement; x: number; y: number; timer: number; fired: boolean } | null = null;
  const target = (e: Event) => (e.target as HTMLElement).closest<HTMLElement>(".cm-wikilink, .cm-link, .cm-tag, .cm-task-box");
  const act = (view: EditorView, el: HTMLElement) => {
    const h = handlers.current;
    if (el.classList.contains("cm-task-box")) toggleTaskAt(view, view.posAtDOM(el));
    else if (el.dataset.target) h.link(el.dataset.target);
    else if (el.dataset.href) h.href(el.dataset.href);
    else if (el.dataset.tag) h.tag(el.dataset.tag);
  };
  const tappable = (el: HTMLElement) => !el.classList.contains("raw");
  const events = EditorView.domEventHandlers({
    touchstart(e, view) {
      const el = target(e);
      if (!el || !tappable(el)) return false;
      const t = e.touches[0];
      const st = { el, x: t.clientX, y: t.clientY, timer: 0, fired: false };
      if (el.dataset.target) {
        st.timer = window.setTimeout(() => {
          st.fired = true;
          handlers.current.peek(el.dataset.target!);
        }, 450);
      }
      touch = st;
      void view;
      return false;
    },
    touchmove(e) {
      if (!touch) return false;
      const t = e.touches[0];
      if (Math.hypot(t.clientX - touch.x, t.clientY - touch.y) > 10) {
        clearTimeout(touch.timer);
        touch = null;
      }
      return false;
    },
    touchend(e, view) {
      if (!touch) return false;
      const st = touch;
      touch = null;
      clearTimeout(st.timer);
      // Keep the keyboard down and the caret where it was.
      e.preventDefault();
      if (!st.fired) act(view, st.el);
      return true;
    },
    mousedown(e, view) {
      const el = target(e);
      if (!el || !tappable(el)) return false;
      e.preventDefault();
      act(view, el);
      return true;
    },
  });
  return [plugin, events];
}
