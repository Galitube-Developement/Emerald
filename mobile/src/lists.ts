// List styles for the editor's List picker. Markdown has three bullet markers and they
// all mean the same to other apps, so the editor gives each its own look:
// `- ` dots, `* ` dashes, `+ ` arrows. Numbered lists use `1. `.

export type ListStyle = "bullet" | "dash" | "arrow" | "number";

export const LIST_STYLES: Array<{ style: ListStyle; label: string; sample: string }> = [
  { style: "bullet", label: "Bullets", sample: "•" },
  { style: "dash", label: "Dashes", sample: "–" },
  { style: "arrow", label: "Arrows", sample: "›" },
  { style: "number", label: "Numbers", sample: "1." },
];

const MARKER: Record<Exclude<ListStyle, "number">, string> = { bullet: "-", dash: "*", arrow: "+" };

/** The glyph live preview draws for a bullet marker. */
export function bulletGlyph(marker: string): string {
  return marker === "*" ? "–" : marker === "+" ? "›" : "•";
}

// Indent, list marker, and a task box that stays when the style changes.
const ITEM = /^(\s*)(?:([-*+])|(\d+)[.)]) (\[[ xX]\] )?/;

/** The list style of a line, or null when it isn't a list item. */
export function listStyleOf(line: string): ListStyle | null {
  const m = ITEM.exec(line);
  if (!m) return null;
  if (m[3] !== undefined) return "number";
  return m[2] === "*" ? "dash" : m[2] === "+" ? "arrow" : "bullet";
}

/**
 * Give `lines` the list style `style`; if every non-empty line has it already, take the
 * list marker away instead. `before` is the line above the first one, so a numbered list
 * that's being extended counts on from it.
 */
export function applyListStyle(lines: string[], style: ListStyle, before = ""): string[] {
  const items = lines.filter((l) => l.trim() !== "");
  const off = items.length > 0 && items.every((l) => listStyleOf(l) === style);
  // The next number at each indent.
  const next = new Map<string, number>();
  const prev = ITEM.exec(before);
  if (prev && prev[3] !== undefined) next.set(prev[1], Number(prev[3]) + 1);
  return lines.map((line) => {
    if (line.trim() === "" && lines.length > 1) return line;
    const m = ITEM.exec(line);
    const indent = m ? m[1] : /^\s*/.exec(line)![0];
    const task = m?.[4] ?? "";
    const rest = line.slice(m ? m[0].length : indent.length);
    if (off) return indent + rest;
    let marker: string;
    if (style === "number") {
      const n = next.get(indent) ?? 1;
      next.set(indent, n + 1);
      // Deeper levels count again from 1 under each item.
      for (const k of next.keys()) if (k.length > indent.length) next.delete(k);
      marker = `${n}.`;
    } else {
      marker = MARKER[style];
    }
    return `${indent}${marker} ${task}${rest}`;
  });
}
