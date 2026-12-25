// The home level of the app: Home · Notes · Search · More in a Material 3 navigation bar.
// Notes and Search also open over a note (a tapped #tag, a swipe in from the left edge),
// as a page that Back closes.
import { useEffect, useMemo, useRef, useState } from "react";
import { api, folderOf, leaf, type Hit } from "../api";
import { neighbour } from "../fling";
import { useFling, usePullToRefresh } from "../gestures";
import { haptic } from "../haptics";
import { Icon, type IconName } from "../icons";
import { useStore, type Tab } from "../store";
import { ActionSheet, Empty, Sheet, useBack } from "../ui";
import { FileTree } from "./FileTree";
import { Home } from "./Home";

const TABS: Array<[Tab, IconName, string]> = [
  ["home", "home", "Home"],
  ["notes", "folder", "Notes"],
  ["search", "search", "Search"],
  ["more", "more", "More"],
];

/** What you see while no note is open: the current tab and the navigation bar. */
export function HomeLevel() {
  const s = useStore();
  const [vaultMenu, setVaultMenu] = useState(false);
  // Back on another tab goes to Home first, as Android apps with a navigation bar do.
  useBack(s.tab !== "home" && !s.overlay, () => s.setTab("home"));
  // Snackbars sit above the navigation bar while it shows.
  useEffect(() => {
    document.documentElement.classList.add("has-nav");
    return () => document.documentElement.classList.remove("has-nav");
  }, []);
  useKeyboardClass();
  const go = (t: Tab) => {
    if (t === "search") s.browse("search", s.tab === "search" ? s.query : undefined);
    else s.setTab(t);
  };
  const page = (dir: "left" | "right") => {
    const t = neighbour(TABS.map(([t]) => t), s.tab, dir);
    if (!t) return;
    haptic.tick();
    go(t);
  };
  const fling = useFling(
    () => page("left"),
    () => page("right"),
  );

  const title =
    s.tab === "notes" ? (
      <button className="vault-name" onClick={() => setVaultMenu(true)} aria-label="Switch vault">
        <span>{s.vault}</span>
        <Icon name="chev" size={14} className="rot90" />
      </button>
    ) : s.tab === "more" ? (
      <span className="name">More</span>
    ) : s.tab === "search" ? null : (
      <span className="name">{s.vault}</span>
    );

  return (
    <main className="note home-level" {...fling}>
      {s.tab !== "search" && (
        <header className="topbar">
          <div className="title-area">
            <div className="title">{title}</div>
          </div>
          {s.tab === "home" && (
            <button className="icon-btn" onClick={() => s.browse("search", "")} aria-label="Search">
              <Icon name="search" />
            </button>
          )}
          {s.tab === "notes" && <NotesActions />}
        </header>
      )}
      {s.tab === "home" && <Home />}
      {s.tab === "notes" && <NotesScreen />}
      {s.tab === "search" && <SearchScreen />}
      {s.tab === "more" && <MoreScreen />}
      {(s.tab === "home" || s.tab === "notes") && (
        <button className="fab" onClick={() => s.newNote()} aria-label="New note">
          <Icon name="plus" size={24} />
        </button>
      )}
      <nav className="navbar">
        {TABS.map(([t, icon, label]) => (
          <button
            key={t}
            className={s.tab === t ? "on" : ""}
            aria-current={s.tab === t ? "page" : undefined}
            onClick={() => go(t)}
          >
            <span className="nav-icon ripple-host">
              <Icon name={icon} />
            </span>
            <span>{label}</span>
          </button>
        ))}
      </nav>
      {vaultMenu && <VaultMenu onClose={() => setVaultMenu(false)} />}
    </main>
  );
}

/** Notes or Search over an open note. */
export function BrowsePage({ tab }: { tab: "notes" | "search" }) {
  const s = useStore();
  const close = () => s.setOverlay(null);
  useBack(true, close);
  const fling = useFling(undefined, close);
  return (
    <div className="page browse" {...fling}>
      {tab === "notes" ? (
        <header className="topbar">
          <button className="icon-btn" onClick={close} aria-label="Back">
            <Icon name="back" />
          </button>
          <div className="title-area">
            <div className="title">
              <span className="name">{s.vault}</span>
            </div>
          </div>
          <NotesActions />
        </header>
      ) : null}
      {tab === "notes" ? <NotesScreen /> : <SearchScreen onBack={close} />}
    </div>
  );
}

function NotesActions() {
  const s = useStore();
  const [sortMenu, setSortMenu] = useState(false);
  return (
    <>
      <button className="icon-btn" onClick={() => s.newFolder()} aria-label="New folder">
        <Icon name="folderPlus" />
      </button>
      <button className="icon-btn" onClick={() => setSortMenu(true)} aria-label="Sort">
        <Icon name="sort" />
      </button>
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
    </>
  );
}

/** Folders and notes, then the Trash. Pull down to sync. */
function NotesScreen() {
  const s = useStore();
  const pull = usePullToRefresh(() => {
    if (s.sync.info) void s.syncNow();
    else void s.refresh();
  });
  const [trashed, setTrashed] = useState(0);
  useEffect(() => {
    void api
      .trashList()
      .then((t) => setTrashed(t.length))
      .catch(() => undefined);
  }, [s.tree]);
  return (
    <div className="screen" {...pull.props}>
      <div ref={pull.indicator} className="pull-indicator">
        <Icon name="sync" />
      </div>
      {s.conflicts.length > 0 && (
        <button className="conflict-bar" onClick={() => s.setOverlay({ kind: "compare", copy: s.conflicts[0] })}>
          <Icon name="warn" size={18} />
          {s.conflicts.length} conflict{s.conflicts.length === 1 ? "" : "s"}: review
        </button>
      )}
      {s.tree.files.length === 0 && s.tree.dirs.length === 0 ? (
        <Empty icon="note" title="No notes yet">
          <button className="primary" onClick={() => s.newNote()}>
            Write your first note
          </button>
        </Empty>
      ) : (
        <FileTree />
      )}
      <button className="trash-row" onClick={() => s.setOverlay({ kind: "trash" })}>
        <Icon name="trash" size={20} />
        <span>Trash</span>
        {trashed > 0 && <span className="count">{trashed}</span>}
      </button>
      <SyncStatus />
    </div>
  );
}

/** Search notes; before you type, the tags to search by. */
function SearchScreen({ onBack }: { onBack?: () => void }) {
  const s = useStore();
  const input = useRef<HTMLInputElement>(null);
  const [hits, setHits] = useState<Hit[]>([]);
  const [busy, setBusy] = useState(false);
  const query = s.query;
  // "Search" (not a tapped #tag) brings up the keyboard.
  useEffect(() => {
    if (!query) setTimeout(() => input.current?.focus(), 50);
  }, [s.searchFocus]);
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
  const tags = useMemo(() => {
    const m = new Map<string, number>();
    for (const n of s.index) for (const t of n.tags) m.set(t, (m.get(t) ?? 0) + 1);
    return [...m.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [s.index]);

  return (
    <>
      <header className="topbar search-bar">
        <div className="search-box">
          {onBack ? (
            <button className="icon-btn small" onClick={onBack} aria-label="Back">
              <Icon name="back" size={20} />
            </button>
          ) : (
            <Icon name="search" size={20} />
          )}
          <input
            ref={input}
            value={query}
            placeholder="Search notes"
            enterKeyHint="search"
            onChange={(e) => s.setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
          {query && (
            <button className="icon-btn small" onClick={() => (s.setQuery(""), input.current?.focus())} aria-label="Clear search">
              <Icon name="close" size={18} />
            </button>
          )}
        </div>
      </header>
      <div className="screen">
        {!query.trim() ? (
          tags.length > 0 ? (
            <>
              <div className="list-head">
                <span className="muted">Tags</span>
              </div>
              <div className="tag-chips">
                {tags.map(([t, n]) => (
                  <button key={t} className="chip" onClick={() => s.setQuery(t)}>
                    {t} <span className="muted small">{n}</span>
                  </button>
                ))}
              </div>
              <p className="muted small hint">Search matches note names, text and #tags.</p>
            </>
          ) : (
            <Empty icon="search" title="Search your notes">
              Matches note names, text and #tags.
            </Empty>
          )
        ) : (
          <>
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
          </>
        )}
      </div>
    </>
  );
}

function MoreScreen() {
  const s = useStore();
  const [vaultMenu, setVaultMenu] = useState(false);
  const row = (icon: IconName, label: string, hint: string, run: () => void) => (
    <button className="more-row" onClick={run}>
      <Icon name={icon} />
      <span className="more-text">
        <span>{label}</span>
        <span className="muted small">{hint}</span>
      </span>
    </button>
  );
  return (
    <div className="screen more">
      {row("today", "Today's note", "A note for each day, in Daily", s.daily)}
      {row("graph", "Graph", "How your notes link to each other", () => s.setOverlay({ kind: "graph" }))}
      {row("cmd", "Commands", "Jump to a note or run any command", () => s.setOverlay({ kind: "palette" }))}
      {row("trash", "Trash", "Deleted notes, ready to restore", () => s.setOverlay({ kind: "trash" }))}
      {row("vault", "Switch vault", `Now: ${s.vault}`, () => setVaultMenu(true))}
      {row("cloud", "Sync", s.sync.info ? s.sync.info.server : "Off: notes stay on this phone", () => s.setOverlay({ kind: "settings", section: "sync" }))}
      {row("settings", "Settings", "Sync, vaults, appearance", () => s.setOverlay({ kind: "settings" }))}
      <SyncStatus />
      {vaultMenu && <VaultMenu onClose={() => setVaultMenu(false)} />}
    </div>
  );
}

export function SyncStatus() {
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
    </Sheet>
  );
}

/** Swipe in from the left screen edge: Notes (over the open note, or as the tab). */
/** Marks the page with `keyboard-open` while the on-screen keyboard is up, so the
 *  navigation bar can step aside. The app ends where the keyboard starts (see
 *  android/MainActivity.kt), so the keyboard shows as a shorter window while a text
 *  field has focus. */
function useKeyboardClass() {
  useEffect(() => {
    const root = document.documentElement;
    let width = innerWidth;
    let tallest = innerHeight;
    const update = () => {
      if (innerWidth !== width) {
        // Rotated: start over.
        width = innerWidth;
        tallest = innerHeight;
      }
      tallest = Math.max(tallest, innerHeight);
      const el = document.activeElement as HTMLElement | null;
      const typing = !!el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
      root.classList.toggle("keyboard-open", typing && innerHeight < tallest - 150);
    };
    addEventListener("resize", update);
    addEventListener("focusin", update);
    addEventListener("focusout", update);
    return () => {
      removeEventListener("resize", update);
      removeEventListener("focusin", update);
      removeEventListener("focusout", update);
      root.classList.remove("keyboard-open");
    };
  }, []);
}

export function useEdgeSwipe() {
  const s = useStore();
  const ref = useRef(s);
  ref.current = s;
  useEffect(() => {
    let st: { x: number; y: number; t: number } | null = null;
    const down = (e: TouchEvent) => {
      const t = e.touches[0];
      st = e.touches.length === 1 && t.clientX <= 24 && !document.querySelector(".scrim, .page, .palette, .graph") ? { x: t.clientX, y: t.clientY, t: Date.now() } : null;
    };
    const move = (e: TouchEvent) => {
      if (!st) return;
      const t = e.touches[0];
      const dx = t.clientX - st.x;
      const dy = Math.abs(t.clientY - st.y);
      if (dy > 40) st = null;
      else if (dx > 60) {
        st = null;
        haptic.tick();
        ref.current.browse("notes");
      }
    };
    document.addEventListener("touchstart", down, { passive: true });
    document.addEventListener("touchmove", move, { passive: true });
    const drop = () => (st = null);
    document.addEventListener("touchcancel", drop, { passive: true });
    return () => {
      document.removeEventListener("touchcancel", drop);
      document.removeEventListener("touchstart", down);
      document.removeEventListener("touchmove", move);
    };
  }, []);
}
