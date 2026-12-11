// Command palette: jump to any note (recent first), run any command or change a setting,
// like Ctrl+P on the desktop. The last row searches the notes' text for what was typed.
import { useMemo, useRef, useState, useEffect } from "react";
import { folderOf, fuzzy, leaf, stem } from "../api";
import { Icon, type IconName } from "../icons";
import { useStore } from "../store";
import { useBack, useUI } from "../ui";

interface Cmd {
  icon: IconName;
  label: string;
  run: () => void;
}

export function Palette() {
  const s = useStore();
  const ui = useUI();
  const [q, setQ] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const close = () => s.setOverlay(null);
  useBack(true, close);
  useEffect(() => input.current?.focus(), []);

  const commands: Cmd[] = [
    { icon: "plus", label: "New note", run: () => s.newNote() },
    { icon: "folderPlus", label: "New folder", run: () => s.newFolder() },
    { icon: "today", label: "Open today's note", run: s.daily },
    { icon: "search", label: "Search notes", run: () => s.browse("search", "") },
    { icon: "graph", label: "Graph view", run: () => s.setOverlay({ kind: "graph" }) },
    { icon: "sync", label: "Sync now", run: () => s.syncNow() },
    { icon: "trash", label: "Trash", run: () => s.setOverlay({ kind: "trash" }) },
    { icon: "vault", label: "Switch vault", run: () => s.setOverlay({ kind: "settings", section: "vaults" }) },
    { icon: "cloud", label: "Sync settings", run: () => s.setOverlay({ kind: "settings", section: "sync" }) },
    { icon: "devices", label: "Devices", run: () => s.setOverlay({ kind: "settings", section: "devices" }) },
    { icon: "theme", label: "Appearance", run: () => s.setOverlay({ kind: "settings", section: "appearance" }) },
    { icon: "theme", label: "Dark theme", run: () => s.setSettings({ theme: "dark" }) },
    { icon: "theme", label: "Light theme", run: () => s.setSettings({ theme: "light" }) },
    { icon: "theme", label: "Theme: follow the system", run: () => s.setSettings({ theme: "system" }) },
    { icon: "text", label: "Larger text", run: () => textSize(1) },
    { icon: "text", label: "Smaller text", run: () => textSize(-1) },
    { icon: "settings", label: "Settings", run: () => s.setOverlay({ kind: "settings" }) },
    ...(s.open
      ? ([
          { icon: "link", label: "Links and backlinks", run: () => s.setOverlay({ kind: "links" }) },
          { icon: "copy", label: "Copy link to this note", run: () => s.copyLink(s.open!) },
          { icon: "trash", label: "Move this note to Trash", run: () => s.remove(s.open!) },
        ] as Cmd[])
      : []),
  ];

  function textSize(d: number) {
    const v = Math.max(13, Math.min(24, s.settings.textSize + d));
    s.setSettings({ textSize: v });
    ui.toast(`Text size ${v}`);
  }

  const recent = useMemo(() => {
    const files = new Map(s.tree.files.map((f) => [f.path, f.modified]));
    return [...s.notes].sort((a, b) => (files.get(b) ?? 0) - (files.get(a) ?? 0));
  }, [s.notes, s.tree]);

  const results = useMemo(() => {
    const notes = recent
      .map((n) => ({ kind: "note" as const, n, score: q ? fuzzy(stem(n), q) : 0 }))
      .filter((x) => x.score !== null);
    const cmds = commands.map((c) => ({ kind: "cmd" as const, c, score: q ? fuzzy(c.label, q) : -1 })).filter((x) => x.score !== null);
    const all = [...notes, ...cmds];
    if (q) all.sort((a, b) => b.score! - a.score!);
    return all.slice(0, 60);
  }, [q, recent]);

  const exact = s.notes.some((n) => stem(n).toLowerCase() === q.trim().toLowerCase() || leaf(n).toLowerCase() === q.trim().toLowerCase());

  return (
    <div className="palette">
      <div className="palette-head">
        <button className="icon-btn" onClick={close} aria-label="Close">
          <Icon name="back" />
        </button>
        <input ref={input} value={q} placeholder="Jump to a note or run a command" enterKeyHint="go" onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => {
          if (e.key !== "Enter") return;
          const first = results[0];
          if (!first) return;
          if (first.kind === "note") void s.openNote(first.n);
          else {
            close();
            first.c.run();
          }
        }} />
      </div>
      <div className="palette-list">
        {q.trim() && !exact && (
          <button className="palette-row" onClick={() => s.openNote(q.trim().replace(/\.md$/, "") + ".md")}>
            <Icon name="plus" size={18} />
            <span>
              Create “{q.trim()}”
            </span>
          </button>
        )}
        {results.map((r) =>
          r.kind === "note" ? (
            <button key={"n" + r.n} className="palette-row" onClick={() => s.openNote(r.n)}>
              <Icon name="note" size={18} />
              <span>{leaf(r.n)}</span>
              <span className="muted small">{folderOf(r.n)}</span>
            </button>
          ) : (
            <button
              key={"c" + r.c.label}
              className="palette-row cmd"
              onClick={() => {
                close();
                r.c.run();
              }}
            >
              <Icon name={r.c.icon} size={18} />
              <span>{r.c.label}</span>
            </button>
          ),
        )}
        {q.trim() && (
          <button
            className="palette-row cmd"
            onClick={() => {
              close();
              s.browse("search", q.trim());
            }}
          >
            <Icon name="search" size={18} />
            <span>Search notes for “{q.trim()}”</span>
          </button>
        )}
      </div>
    </div>
  );
}
