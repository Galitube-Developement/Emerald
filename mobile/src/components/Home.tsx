// The home screen: what you see when no note is open. Notes opened lately, notes edited
// lately, and shortcuts to today's note, search and the graph. Back in a note returns here.
import { useMemo } from "react";
import { folderOf, leaf } from "../api";
import { Icon, type IconName } from "../icons";
import { useStore } from "../store";
import { Empty } from "../ui";

export function Home() {
  const s = useStore();
  const meta = useMemo(() => new Map(s.index.map((m) => [m.path, m])), [s.index]);
  const files = useMemo(() => new Map(s.tree.files.map((f) => [f.path, f])), [s.tree]);
  const opened = s.recent.filter((p) => files.has(p)).slice(0, 6);
  const edited = s.tree.files
    .filter((f) => f.path.endsWith(".md") && !opened.includes(f.path))
    .sort((a, b) => b.modified - a.modified)
    .slice(0, 10)
    .map((f) => f.path);

  const row = (p: string) => {
    const title = meta.get(p)?.title || leaf(p).replace(/\.md$/, "");
    const folder = folderOf(p);
    const when = files.get(p)?.modified;
    return (
      <button key={p} className="home-row" onClick={() => s.openNote(p)}>
        <Icon name="note" size={20} />
        <span className="home-row-text">
          <span className="home-row-title">{title}</span>
          <span className="muted small">
            {folder ? folder.replace(/\/$/, "") + " · " : ""}
            {when ? ago(when) : ""}
          </span>
        </span>
      </button>
    );
  };
  const chip = (icon: IconName, label: string, run: () => void) => (
    <button className="chip" onClick={run}>
      <Icon name={icon} size={18} /> {label}
    </button>
  );

  return (
    <div className="home">
      <div className="chips">
        {chip("today", "Today", s.daily)}
        {chip("search", "Search", () => window.dispatchEvent(new CustomEvent("emerald:search", { detail: "" })))}
        {chip("graph", "Graph", () => s.setOverlay({ kind: "graph" }))}
      </div>
      {s.notes.length === 0 ? (
        <Empty icon="note" title="No notes yet">
          <p className="muted">Tap the pencil to write your first note.</p>
        </Empty>
      ) : (
        <>
          {opened.length > 0 && (
            <section>
              <h3>Recently opened</h3>
              {opened.map(row)}
            </section>
          )}
          {edited.length > 0 && (
            <section>
              <h3>Recently edited</h3>
              {edited.map(row)}
            </section>
          )}
          <button className="wide ghost" onClick={() => s.setDrawer(true)}>
            All notes
          </button>
        </>
      )}
    </div>
  );
}

function ago(ms: number) {
  const m = Math.round((Date.now() - ms) / 60_000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  if (d < 7) return d === 1 ? "yesterday" : `${d} days ago`;
  return new Date(ms).toLocaleDateString([], { day: "numeric", month: "short", year: new Date(ms).getFullYear() === new Date().getFullYear() ? undefined : "numeric" });
}
