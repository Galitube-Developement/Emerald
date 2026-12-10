// Markdown to safe HTML for Preview, with Emerald's `[[links]]`, `#tags` and tappable
// task checkboxes.
import { Marked, type TokenizerAndRendererExtension } from "marked";
import DOMPurify from "dompurify";
import { escapeTaskNumbers } from "./tasknumbers";

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

const wikilink: TokenizerAndRendererExtension = {
  name: "wikilink",
  level: "inline",
  start: (src) => src.match(/!?\[\[/)?.index,
  tokenizer(src) {
    const m = /^(!?)\[\[([^\]\n]+?)\]\]/.exec(src);
    if (!m) return undefined;
    const [target, label] = m[2].split("|");
    return { type: "wikilink", raw: m[0], embed: m[1] === "!", target: target.trim(), label: (label ?? "").trim() };
  },
  renderer(t) {
    const target: string = t.target;
    const shown = t.label || target.replace(/^.*\//, "").replace(/#\^?/, " › ");
    const cls = t.embed ? "wikilink embed" : "wikilink";
    return `<a class="${cls}" data-target="${esc(target)}">${esc(shown)}</a>`;
  },
};

const tag: TokenizerAndRendererExtension = {
  name: "tag",
  level: "inline",
  start: (src) => {
    const m = /(^|[\s(])#[\p{L}\p{N}_/-]*\p{L}/u.exec(src);
    return m ? m.index + m[1].length : undefined;
  },
  tokenizer(src) {
    const m = /^#([\p{L}\p{N}_/-]*\p{L}[\p{L}\p{N}_/-]*)/u.exec(src);
    if (!m) return undefined;
    return { type: "tag", raw: m[0], tag: m[1].toLowerCase() };
  },
  renderer(t) {
    return `<a class="tag" data-tag="#${esc(t.tag)}">#${esc(t.tag)}</a>`;
  },
};

let taskIndex = 0;
const md = new Marked({
  gfm: true,
  breaks: false,
  extensions: [wikilink, tag],
  renderer: {
    checkbox({ checked }) {
      return `<input type="checkbox" data-task="${taskIndex++}"${checked ? " checked" : ""}> `;
    },
    link({ href, title, tokens }) {
      const text = this.parser.parseInline(tokens);
      return `<a class="external" data-href="${esc(href)}"${title ? ` title="${esc(title)}"` : ""}>${text}</a>`;
    },
    heading({ tokens, depth, text }) {
      const id = text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-");
      return `<h${depth} data-heading="${esc(id)}">${this.parser.parseInline(tokens)}</h${depth}>`;
    },
  },
});

export function render(src: string): string {
  taskIndex = 0;
  // Block references (` ^k3x9qa` at a line end) are for links, not for reading.
  const html = md.parse(escapeTaskNumbers(src.replace(/ \^[a-z0-9]{6}$/gm, "")), { async: false }) as string;
  return DOMPurify.sanitize(html, { ADD_ATTR: ["data-target", "data-tag", "data-task", "data-href", "data-heading"] });
}

/** Flip the `n`th task checkbox (`- [ ]` / `- [x]`) in the Markdown source. */
export function toggleTask(src: string, n: number): string {
  let i = 0;
  let inCode = false;
  return src
    .split("\n")
    .map((line) => {
      if (/^\s*```/.test(line)) inCode = !inCode;
      if (inCode) return line;
      const m = /^(\s*(?:[-*+]|\d+[.)])\s+)\[( |x|X)\]/.exec(line);
      if (!m) return line;
      if (i++ !== n) return line;
      return m[1] + (m[2] === " " ? "[x]" : "[ ]") + line.slice(m[0].length);
    })
    .join("\n");
}
