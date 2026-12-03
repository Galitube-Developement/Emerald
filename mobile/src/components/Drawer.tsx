// The sidebar: new note/folder, Files / Search / Tags tabs (search field on its tab), and the bottom bar
// with Today, Graph, Commands, Settings and the sync status. It slides in from the left
// edge under the finger and slides back out the same way.
import { useEffect, useMemo, useRef, useState } from "react";
import { api, folderOf, leaf, type Hit } from "../api";
import { usePullToRefresh } from "../gestures";
import { haptic } from "../haptics";
import { Icon } from "../icons";
import { useStore } from "../store";
import { ActionSheet, Empty, Sheet, useBack } from "../ui";
import { FileTree } from "./FileTree";

type Tab = "files" | "search" | "tags";

/** Width of the strip at the left screen edge that starts the open gesture. */
const EDGE = 24;

export function Drawer() {
  const s = useStore();
  const panel = useRef<HTMLDivElement>(null);
  const scrim = useRef<HTMLDivElement>(null);
  const [tab, setTab] = useState<Tab>("files");
  const [query, setQuery] = useState("");
  const [vaultMenu, setVaultMenu] = useState(false);
  const searchInput = useRef<HTMLInputElement>(null);
  useBack(s.drawer, () => s.setDrawer(false));

  // Tapping a #tag in a note searches for it.
  useEffect(() => {
    const h = (e: Event) => {
      const q = (e as CustomEvent<string>).detail;
      setQuery(q);
      setTab("search");
      s.setDrawer(true);
      // "Search notes" (not a tapped #tag) brings up the keyboard, even if Search was
      // already the open tab and autoFocus has nothing new to do.
      if (!q) setTimeout(() => searchInput.current?.focus(), 250);
    };
    window.addEventListener("emerald:search", h);
    return () => window.removeEventListener("emerald:search", h);
  }, []);

  // Follow the finger: from the left edge when closed, anywhere when open.
  useEffect(() => {
    let st: { x: number; y: number; w: number; open: boolean; dx: number; locked: "h" | "v" | null; t: number } | null = null;
    const pos = (dx: number) => {
      if (!panel.current || !scrim.current || !st) return;
      const off = st.open ? Math.min(0, dx) : Math.min(0, -st.w + dx);
      panel.current.style.transition = "none";
      panel.current.style.transform = `translateX(${off}px)`;
      scrim.current.style.transition = "none";
      scrim.current.style.opacity = String(1 + off / st.w);
      scrim.current.style.pointerEvents = "auto";
    };
    const down = (e: TouchEvent) => {
      if (e.touches.length !== 1 || document.querySelector(".scrim:not(.drawer-scrim)")) return;
      const t = e.touches[0];
      const open = s.drawer;
      if (!open && t.clientX > EDGE) return;
      st = { x: t.clientX, y: t.clientY, w: panel.current?.offsetWidth ?? 320, open, dx: 0, locked: null, t: Date.now() };
    };
    const move = (e: TouchEvent) => {
      if (!st) return;
      const t = e.touches[0];
      const dx = t.clientX - st.x;
      const dy = t.clientY - st.y;
      if (!st.locked && Math.hypot(dx, dy) > 10) st.locked = Math.abs(dx) > Math.abs(dy) ? "h" : "v";
      if (st.locked === "v") {
        st = null;
        return;
      }
      if (st.locked === "h") {
        if (st.open && dx > 0) return;
        st.dx = dx;
        pos(dx);
        if (e.cancelable) e.preventDefault();
      }
    };
    const up = () => {
      if (!st) return;
      const { open, dx, w, locked, t } = st;
      st = null;
      if (!panel.current || !scrim.current) return;
      panel.current.style.transition = "";
      panel.current.style.transform = "";
      scrim.current.style.transition = "";
      scrim.current.style.opacity = "";
      scrim.current.style.pointerEvents = "";
      if (locked !== "h") return;
      const fling = Math.abs(dx) > 30 && Date.now() - t < 250;
      if (!open && (dx > w / 3 || (fling && dx > 0))) {
        haptic.tick();
        s.setDrawer(true);
      } else if (open && (dx < -w / 3 || (fling && dx < 0))) {
        s.setDrawer(false);
      }
    };
    document.addEventListener("touchstart", down, { passive: true });
    document.addEventListener("touchmove", move, { passive: false });
    document.addEventListener("touchend", up);
    document.addEventListener("touchcancel", up);
    return () => {
      document.removeEventListener("touchstart", down);
      document.removeEventListener("touchmove", move);
      document.removeEventListener("touchend", up);
      document.removeEventListener("touchcancel", up);
    };
  }, [s.drawer]);

  const onQuery = (q: string) => {
    setQuery(q);
    if (q && tab !== "search") setTab("search");
  };

  return (
    <>
      <div ref={scrim} className={"drawer-scrim scrim" + (s.drawer ? " show" : "")} onClick={() => s.setDrawer(false)} />
      <aside ref={panel} className={"drawer" + (s.drawer ? " open" : "")}>
        <header className="drawer-head">
          <button className="vault-name" onClick={() => setVaultMenu(true)}>
            <Icon name="vault" size={18} />
            <span>{s.vault}</span>
            <Icon name="chev" size={14} className="rot90" />
          </button>
          <div className="row gap">
            <button className="pill" onClick={() => s.newNote()}>
              <Icon name="plus" size={18} /> New note
            </button>
            <button className="pill" onClick={() => s.newFolder()}>
              <Icon name="folderPlus" size={18} /> New folder
            </button>
          </div>
          <nav className="tabs">
            {(["files", "search", "tags"] as Tab[]).map((t) => (
              <button key={t} className={tab === t ? "on" : ""} onClick={() => setTab(t)}>
                {t[0].toUpperCase() + t.slice(1)}
              </button>
            ))}
          </nav>
          {/* The search field belongs to the Search tab: it appears when you ask to search. */}
          {tab === "search" && (
            <div className="search-box">
              <Icon name="search" size={18} />
              <input
                ref={searchInput}
                autoFocus={!query}
                value={query}
                placeholder="Search notes"
                enterKeyHint="search"
                onChange={(e) => onQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                  if (e.key === "Escape") {
                    onQuery("");
                    setTab("files");
                  }
                }}
              />
              {query && (
                <button className="icon-btn small" onClick={() => onQuery("")} aria-label="Clear search">
                  <Icon name="close" size={16} />
                </button>
              )}
            </div>
          )}
        </header>

        {tab === "files" && <FilesTab />}
        {tab === "search" && <SearchTab query={query} />}
        {tab === "tags" && <TagsTab onTag={(t) => onQuery(t)} />}

        {s.conflicts.length > 0 && (
          <button className="conflict-bar" onClick={() => s.setOverlay({ kind: "compare", copy: s.conflicts[0] })}>
            <Icon name="warn" size={18} />
            {s.conflicts.length} conflict{s.conflicts.length === 1 ? "" : "s"}: review
          </button>
        )}
        <footer className="drawer-foot">
          <div className="foot-buttons">
            <button onClick={s.daily}>
              <Icon name="today" />
              <span>Today</span>
            </button>
            <button onClick={() => s.setOverlay({ kind: "graph" })}>
              <Icon name="graph" />
              <span>Graph</span>
            </button>
            <button onClick={() => s.setOverlay({ kind: "palette" })}>
              <Icon name="cmd" />
              <span>Commands</span>
            </button>
            <button onClick={() => s.setOverlay({ kind: "settings" })}>
              <Icon name="settings" />
              <span>Settings</span>
            </button>
          </div>
          <SyncStatus />
        </footer>
      </aside>
      {vaultMenu && <VaultMenu onClose={() => setVaultMenu(false)} />}
    </>
  );
}

function SyncStatus() {
  const s = useStore();
  const { state, last, message } = s.sync;
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((x) => x + 1), 30_000);
    return () => clearInterval(t);
  }, []);
  const ago = last ? relative(last) : null;
  const text =
    state === "off" ? "Sync off" : state === "syncing" ? "Syncing…" : state === "error" ? "Can't reach the server" : ago ? `Synced ${ago}` : "Sync on";
  return (
    <button
      className={"sync-status " + state}
      title={message}
      onClick={() => (state === "off" ? s.setOverlay({ kind: "settings", section: "sync" }) : s.syncNow())}
    >
      <span className="dot" />
      <span>{text}</span>
      <span className="muted">· {s.notes.length} notes</span>
      {state !== "off" && <Icon name="sync" size={16} className={state === "syncing" ? "spin" : ""} />}
    </button>
  );
}

function relative(d: Date) {
  const s = Math.round((Date.now() - d.getTime()) / 1000);
  if (s < 45) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function FilesTab() {
  const s = useStore();
  const pull = usePullToRefresh(() => {
    if (s.sync.info) void s.syncNow();
    else void s.refresh();
  });
  const [sortMenu, setSortMenu] = useState(false);
  return (
    <div className="drawer-body" {...pull.props}>
      <div ref={pull.indicator} className="pull-indicator">
        <Icon name="sync" />
      </div>
      <div className="list-head">
        <span className="muted">Notes</span>
        <button className="icon-btn small" onClick={() => setSortMenu(true)} aria-label="Sort">
          <Icon name="sort" size={18} />
        </button>
      </div>
      {s.tree.files.length === 0 && s.tree.dirs.length === 0 ? (
        <Empty icon="note" title="No notes yet">
          <button className="primary" onClick={() => s.newNote()}>
            Write your first note
          </button>
        </Empty>
      ) : (
        <FileTree />
      )}
      {sortMenu && (
        <ActionSheet
          title="Sort notes by"
          onClose={() => setSortMenu(false)}
          actions={[
            { icon: s.settings.sort === "name" ? "check" : "rename", label: "Name", run: () => s.setSettings({ sort: "name" }) },
            { icon: s.settings.sort === "modified" ? "check" : "edit", label: "Last edited", run: () => s.setSettings({ sort: "modified" }) },
            { icon: s.settings.sort === "created" ? "check" : "plus", label: "Created", run: () => s.setSettings({ sort: "created" }) },
          ]}
        />
      )}
    </div>
  );
}

function SearchTab({ query }: { query: string }) {
  const s = useStore();
  const [hits, setHits] = useState<Hit[]>([]);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!query.trim()) return setHits([]);
    setBusy(true);
    const t = setTimeout(
      () =>
        api
          .search(query)
          .then(setHits)
          .catch(() => setHits([]))
          .finally(() => setBusy(false)),
      150,
    );
    return () => clearTimeout(t);
  }, [query, s.tree]);
  if (!query.trim()) return <Empty icon="search" title="Search your notes">Matches paths, text and #tags.</Empty>;
  return (
    <div className="drawer-body">
      <div className="list-head">
        <span className="muted">{busy ? "Searching…" : `${hits.length} result${hits.length === 1 ? "" : "s"}`}</span>
      </div>
      {hits.map((h) => (
        <button key={h.path} className="hit" onClick={() => s.openNote(h.path, h.line !== null ? { line: h.line } : undefined)}>
          <div className="hit-title">
            <Icon name="note" size={16} />
            {leaf(h.path)}
            <span className="muted small">{folderOf(h.path)}</span>
          </div>
          {h.snippet && (
            <div className="hit-snippet">
              {[...h.snippet].slice(0, h.start).join("")}
              <mark>{[...h.snippet].slice(h.start, h.end).join("")}</mark>
              {[...h.snippet].slice(h.end).join("")}
            </div>
          )}
        </button>
      ))}
    </div>
  );
}

function TagsTab({ onTag }: { onTag: (t: string) => void }) {
  const s = useStore();
  const tags = useMemo(() => {
    const m = new Map<string, number>();
    for (const n of s.index) for (const t of n.tags) m.set(t, (m.get(t) ?? 0) + 1);
    return [...m.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [s.index]);
  if (!tags.length) return <Empty icon="tag" title="No tags yet">Write #idea in any note to tag it.</Empty>;
  return (
    <div className="drawer-body">
      {tags.map(([t, n]) => (
        <button key={t} className="tag-row" onClick={() => onTag(t)}>
          <span className="tag">{t}</span>
          <span className="count">{n}</span>
        </button>
      ))}
    </div>
  );
}

function VaultMenu({ onClose }: { onClose: () => void }) {
  const s = useStore();
  return (
    <Sheet title="Vaults" onClose={onClose}>
      <div className="list">
        {s.view.vaults.map((v) => (
          <button
            key={v.name}
            className={"vault-row" + (v.name === s.vault ? " on" : "")}
            onClick={() => {
              onClose();
              if (v.name !== s.vault) void s.switchVault(v.name);
            }}
          >
            <Icon name={v.server ? "cloud" : "phone"} />
            <div>
              <div>{v.name}</div>
              <div className="muted small">
                {v.notes} notes · {v.server ? `synced${v.serverVault ? ` with “${v.serverVault}”` : ""}` : "only on this phone"}
              </div>
            </div>
            {v.name === s.vault && <Icon name="check" />}
          </button>
        ))}
      </div>
      <button
        className="wide"
        onClick={() => {
          onClose();
          s.setOverlay({ kind: "settings", section: "vaults" });
        }}
      >
        All vaults, new vault, open from server…
      </button>
      <button
        className="wide ghost"
        onClick={() => {
          onClose();
          s.setOverlay({ kind: "trash" });
        }}
      >
        <Icon name="trash" size={18} /> Trash
      </button>
    </Sheet>
  );
}
