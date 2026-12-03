// App-wide state: the open vault, its files and link index, the open note with
// back/forward history, sync status and settings, plus the note actions every screen uses.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, onSynced, onSyncError, badName, conflictOriginal, errText, folderOf, leaf, stem, type AppView, type NoteMeta, type SyncInfo, type SyncResult, type Tree } from "./api";
import { copy } from "./clipboard";
import { haptic } from "./haptics";
import type { Seed } from "./theme";
import { useUI } from "./ui";

export type Theme = "system" | "dark" | "light";
export type SortBy = "name" | "modified" | "created";
export interface Settings {
  theme: Theme;
  /** Material 3 accent: the seed colour every other colour is made from. */
  accent: Seed;
  textSize: number;
  readable: boolean;
  monoEditor: boolean;
  sort: SortBy;
}
const DEFAULTS: Settings = { theme: "system", accent: "emerald", textSize: 16, readable: true, monoEditor: false, sort: "name" };

/** The screens of the bottom navigation bar, shown while no note is open. */
export type Tab = "home" | "notes" | "search" | "more";

export type Overlay =
  | { kind: "palette" }
  | { kind: "graph" }
  | { kind: "settings"; section?: "sync" | "appearance" | "vaults" | "updates" | "about" }
  | { kind: "trash" }
  | { kind: "compare"; copy: string }
  | { kind: "links" }
  | { kind: "peek"; path: string }
  /** Notes or Search over an open note, so Back returns to it. */
  | { kind: "browse"; tab: "notes" | "search" };

export type SyncState = "off" | "idle" | "syncing" | "error";

interface Store {
  view: AppView;
  vault: string | null;
  tree: Tree;
  index: NoteMeta[];
  notes: string[];
  conflicts: string[];
  /** The open note; null on the home screen. */
  open: string | null;
  /** Notes opened lately, newest first, for the home screen. */
  recent: string[];
  canBack: boolean;
  canForward: boolean;
  /** Increases when the open note changed on disk (sync, rename), so the editor reloads it. */
  reload: number;
  tab: Tab;
  /** The Search screen's query. */
  query: string;
  /** Increases when Search should bring up the keyboard. */
  searchFocus: number;
  overlay: Overlay | null;
  /** The title of the open note should start in edit mode (new notes, Rename). */
  titlePending: boolean;
  /** Where the editor should put the cursor when it opens: "end" for today's note. */
  focusPending: React.MutableRefObject<"start" | "end" | null>;
  settings: Settings;
  sync: { state: SyncState; message: string; last: Date | null; info: SyncInfo | null };
  /** Ask the open note's editor to write pending changes now. */
  flush: React.MutableRefObject<() => Promise<void>>;

  setTab: (t: Tab) => void;
  setQuery: (q: string) => void;
  /** Show Notes or Search: as a tab from the home level, over the note when one is open. */
  browse: (tab: "notes" | "search", query?: string) => void;
  editTitle: () => void;
  takeTitle: () => void;
  setOverlay: (o: Overlay | null) => void;
  setSettings: (p: Partial<Settings>) => void;
  refresh: () => Promise<void>;
  refreshApp: () => Promise<void>;
  openNote: (path: string, opts?: { line?: number }) => Promise<void>;
  openLink: (from: string, target: string) => Promise<void>;
  back: () => void;
  forward: () => void;
  /** Close the note and go to the home screen. */
  closeNote: () => Promise<void>;
  pendingLine: React.MutableRefObject<number | null>;
  newNote: (folder?: string) => Promise<void>;
  newFolder: (parent?: string) => Promise<void>;
  rename: (path: string) => Promise<void>;
  renameTo: (path: string, to: string) => Promise<boolean>;
  move: (path: string, folder: string) => Promise<void>;
  duplicate: (path: string) => Promise<void>;
  remove: (path: string) => Promise<void>;
  copyLink: (path: string) => Promise<void>;
  daily: () => Promise<void>;
  syncNow: (quiet?: boolean) => Promise<void>;
  /** Called after a save so a connected vault syncs once typing pauses. */
  scheduleSync: () => void;
  switchVault: (name: string) => Promise<void>;
}

const Ctx = createContext<Store>(null!);
export const useStore = () => useContext(Ctx);

function loadSettings(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem("emerald.settings") ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

export function StoreProvider({ view: initial, children }: { view: AppView; children: ReactNode }) {
  const ui = useUI();
  const [view, setView] = useState(initial);
  const [tree, setTree] = useState<Tree>({ files: [], dirs: [] });
  const [index, setIndex] = useState<NoteMeta[]>([]);
  const [hist, setHist] = useState<{ stack: string[]; at: number }>({ stack: [], at: -1 });
  const [reload, setReload] = useState(0);
  const [tab, setTab] = useState<Tab>("home");
  const [query, setQuery] = useState("");
  const [searchFocus, setSearchFocus] = useState(0);
  const [titlePending, setTitlePending] = useState(false);
  const focusPending = useRef<"start" | "end" | null>(null);
  const [overlay, setOverlay] = useState<Overlay | null>(null);
  const [settings, setAll] = useState(loadSettings);
  const [sync, setSync] = useState<Store["sync"]>({ state: "off", message: "", last: null, info: null });
  const flush = useRef<() => Promise<void>>(async () => {});
  const pendingLine = useRef<number | null>(null);
  const syncTimer = useRef(0);
  // Fixed for this provider: switching vaults mounts a fresh one (see App.tsx).
  const vault = initial.current;
  // On the home screen no note is open; the history starts over with the next one.
  const [home, setHome] = useState(true);
  const [recent, setRecent] = useState<string[]>([]);
  const open = !home && hist.at >= 0 ? hist.stack[hist.at] : null;
  const openRef = useRef(open);
  openRef.current = open;

  const setSettings = (p: Partial<Settings>) =>
    setAll((s) => {
      const n = { ...s, ...p };
      localStorage.setItem("emerald.settings", JSON.stringify(n));
      return n;
    });

  const refresh = useCallback(async () => {
    try {
      const [t, i] = await Promise.all([api.tree(), api.index()]);
      setTree(t);
      setIndex(i);
    } catch (e) {
      ui.error(e);
    }
  }, []);
  const refreshApp = useCallback(async () => setView(await api.appState()), []);

  const notes = useMemo(() => tree.files.filter((f) => f.path.endsWith(".md")).map((f) => f.path), [tree]);
  const conflicts = useMemo(() => tree.files.map((f) => f.path).filter((p) => conflictOriginal(p) !== null), [tree]);

  // ---------------------------------------------------------------- navigation
  const RECENT = `emerald.recent.${vault}`;
  const saveRecent = (f: (r: string[]) => string[]) =>
    setRecent((r) => {
      const n = f(r).slice(0, 20);
      localStorage.setItem(RECENT, JSON.stringify(n));
      return n;
    });
  const remember = (p: string) => saveRecent((r) => [p, ...r.filter((x) => x !== p)]);
  const openNote = async (path: string, opts?: { line?: number }) => {
    await flush.current();
    if (!(await api.exists(path))) {
      await api.write(path, "");
      await refresh();
    }
    pendingLine.current = opts?.line ?? null;
    // From the home screen a note starts a new trail; from a note, Back returns to it.
    const fresh = openRef.current === null;
    setHome(false);
    setHist((h) => {
      if (!fresh && h.stack[h.at] === path) return h;
      const stack = fresh ? [path] : [...h.stack.slice(0, h.at + 1), path].slice(-50);
      return { stack, at: stack.length - 1 };
    });
    if (opts?.line !== undefined) setReload((r) => r + 1);
    remember(path);
    setOverlay(null);
  };
  const openLink = async (from: string, target: string) => {
    try {
      const [note, anchor] = target.split("#");
      const path = note.trim() ? await api.resolve(from, target) : from;
      let line: number | undefined;
      if (anchor) {
        const text = await api.read(path);
        const a = anchor.replace(/^\^/, "").toLowerCase();
        const lines = text.split("\n");
        const i = anchor.startsWith("^")
          ? lines.findIndex((l) => l.endsWith(" ^" + a))
          : lines.findIndex((l) => /^#{1,6} /.test(l) && l.replace(/^#+ /, "").trim().toLowerCase() === a);
        const j = i >= 0 ? i : lines.findIndex((l) => l.toLowerCase().includes(a));
        if (j >= 0) line = j;
      }
      await openNote(path, { line });
    } catch (e) {
      ui.error(e);
    }
  };
  const closeNote = async () => {
    await flush.current();
    setHome(true);
    setHist({ stack: [], at: -1 });
  };
  const step = (d: number) => {
    void flush.current().then(() =>
      setHist((h) => {
        const at = Math.max(0, Math.min(h.stack.length - 1, h.at + d));
        if (at !== h.at) remember(h.stack[at]);
        return { ...h, at };
      }),
    );
  };

  // ---------------------------------------------------------------- note actions
  const replacePath = (from: string, to: string) => {
    const map = (p: string) => (p === from ? to : from.endsWith("/") && p.startsWith(from) ? to + p.slice(from.length) : p);
    setHist((h) => ({ ...h, stack: h.stack.map(map) }));
    saveRecent((r) => [...new Set(r.map(map))]);
  };
  const renameTo = async (path: string, to: string) => {
    if (to === path) return true;
    try {
      await flush.current();
      await api.rename(path, to);
      replacePath(path, to);
      await refresh();
      return true;
    } catch (e) {
      ui.error(e);
      return false;
    }
  };
  const rename = async (path: string) => {
    const isDir = path.endsWith("/");
    const name = isDir ? leaf(path.slice(0, -1)) : leaf(path);
    const v = await ui.ask({ title: isDir ? "Rename folder" : "Rename note", value: name, confirm: "Rename", validate: (s) => (s.includes("/") ? "Use Move to put it in another folder" : badName(s)) });
    if (!v) return;
    const parent = folderOf(path);
    await renameTo(path, isDir ? `${parent}${v}/` : `${parent}${v}.md`);
  };
  const move = async (path: string, folder: string) => {
    const name = path.endsWith("/") ? leaf(path.slice(0, -1)) + "/" : path.split("/").pop()!;
    if (await renameTo(path, folder + name)) ui.toast(`Moved to ${folder || "the top level"}`);
  };
  const newNote = async (folder = "") => {
    try {
      const p = await api.createNote(folder);
      await refresh();
      await openNote(p);
      // Let the title be typed straight away, as Ctrl+N does on the desktop. The title
      // picks this up when it appears; then Enter moves on to the text.
      setTitlePending(true);
      focusPending.current = null;
    } catch (e) {
      ui.error(e);
    }
  };
  const newFolder = async (parent = "") => {
    const v = await ui.ask({ title: parent ? `New folder in ${stem(parent).replace(/\/$/, "")}` : "New folder", placeholder: "Folder name", confirm: "Create", validate: badName });
    if (!v) return;
    try {
      await api.createFolder(parent + v);
      await refresh();
    } catch (e) {
      ui.error(e);
    }
  };
  const duplicate = async (path: string) => {
    try {
      const p = await api.duplicate(path);
      await refresh();
      await openNote(p);
    } catch (e) {
      ui.error(e);
    }
  };
  const remove = async (path: string) => {
    try {
      if (path === openRef.current) await flush.current();
      const file = await api.trash(path);
      haptic.warning();
      // Drop the note (or every note in the folder) from the history.
      setHist((h) => {
        const keep = h.stack.filter((p) => p !== path && !(path.endsWith("/") && p.startsWith(path)));
        const cur = h.stack[h.at];
        const at = keep.indexOf(cur);
        // Trashing the only note on the trail goes home.
        if (keep.length === 0) setHome(true);
        return { stack: keep, at: at >= 0 ? at : keep.length - 1 };
      });
      saveRecent((r) => r.filter((p) => p !== path && !(path.endsWith("/") && p.startsWith(path))));
      await refresh();
      scheduleSync();
      ui.toast(`Moved ${path.endsWith("/") ? leaf(path.slice(0, -1)) : leaf(path)} to Trash`, {
        label: "Undo",
        run: async () => {
          try {
            const back = await api.trashRestore(file);
            await refresh();
            if (back.endsWith(".md")) await openNote(back);
            scheduleSync();
          } catch (e) {
            ui.error(e);
          }
        },
      });
    } catch (e) {
      ui.error(e);
    }
  };
  const copyLink = async (path: string) => {
    await copy(`[[${stem(path)}]]`);
    ui.toast("Link copied");
  };
  const daily = async () => {
    try {
      const p = await api.daily();
      await refresh();
      focusPending.current = "end";
      await openNote(p);
    } catch (e) {
      ui.error(e);
    }
  };

  // ---------------------------------------------------------------- sync
  const applySync = async (r: SyncResult) => {
    setSync((s) => ({ ...s, state: "idle", message: r.message, last: new Date() }));
    if (r.received > 0 || r.conflicts > 0) {
      await refresh();
      if (openRef.current && r.receivedFiles.includes(openRef.current)) setReload((x) => x + 1);
    }
    if (r.conflicts > 0) {
      haptic.warning();
      ui.toast(`${r.conflicts} note${r.conflicts === 1 ? "" : "s"} changed on two devices. Both versions were kept`);
    }
  };
  const syncing = useRef(false);
  const syncNow = async (quiet = false) => {
    if (syncing.current) return;
    syncing.current = true;
    try {
      await flush.current();
      setSync((s) => ({ ...s, state: s.info ? "syncing" : "off" }));
      const r = await api.syncNow();
      if (r) {
        await applySync(r);
        if (!quiet) ui.toast(r.message);
      } else if (!quiet) {
        setOverlay({ kind: "settings", section: "sync" });
      }
    } catch (e) {
      setSync((s) => ({ ...s, state: "error", message: errText(e) }));
      if (!quiet) ui.error(e);
    } finally {
      syncing.current = false;
    }
  };
  const scheduleSync = () => {
    clearTimeout(syncTimer.current);
    syncTimer.current = window.setTimeout(() => void syncNow(true), 3000);
  };

  // Load the vault: files, sync settings, the note open last time.
  useEffect(() => {
    if (!vault) return;
    setHist({ stack: [], at: -1 });
    setHome(true);
    let r: string[] = [];
    try {
      r = JSON.parse(localStorage.getItem(RECENT) ?? "[]");
    } catch {
      /* start empty */
    }
    // The note open last time, from before the home screen existed.
    const last = localStorage.getItem(`emerald.last.${vault}`);
    if (last && !r.includes(last)) r.unshift(last);
    localStorage.removeItem(`emerald.last.${vault}`);
    setRecent(r.filter((p) => typeof p === "string"));
    (async () => {
      await refresh();
      const info = await api.syncInfo().catch(() => null);
      setSync({ state: info ? "idle" : "off", message: "", last: null, info });
    })();
  }, [vault]);

  // Changes the server pushed while the app is open.
  useEffect(() => {
    const un = [
      onSynced((r) => r.vault === vault && void applySync(r)),
      onSyncError((msg) => setSync((s) => ({ ...s, state: "error", message: msg }))),
    ];
    return () => un.forEach((p) => p.then((f) => f()));
  }, [vault]);

  // Save and sync when the app goes to the background.
  useEffect(() => {
    const h = () => {
      if (document.visibilityState === "hidden") void flush.current().then(() => sync.info && syncNow(true));
    };
    document.addEventListener("visibilitychange", h);
    return () => document.removeEventListener("visibilitychange", h);
  }, [sync.info]);

  const switchVault = async (name: string) => {
    try {
      await flush.current();
      await api.vaultOpen(name);
      await refreshApp();
      setOverlay(null);
    } catch (e) {
      ui.error(e);
    }
  };

  // Settings › Sync changes the connection; pick it up when the sheet closes.
  useEffect(() => {
    if (overlay === null && vault) void api.syncInfo().then((info) => setSync((s) => ({ ...s, info, state: info ? (s.state === "off" ? "idle" : s.state) : "off" })));
  }, [overlay, vault]);

  const store: Store = {
    view,
    vault,
    tree,
    index,
    notes,
    conflicts,
    open,
    recent,
    canBack: !!open && hist.at > 0,
    canForward: hist.at < hist.stack.length - 1,
    reload,
    tab,
    query,
    searchFocus,
    overlay,
    titlePending,
    focusPending,
    settings,
    sync,
    flush,
    pendingLine,
    setTab,
    setQuery,
    browse: (t, q) => {
      if (q !== undefined) setQuery(q);
      if (t === "search" && !q) setSearchFocus((n) => n + 1);
      if (openRef.current) setOverlay({ kind: "browse", tab: t });
      else {
        setOverlay(null);
        setTab(t);
      }
    },
    editTitle: () => setTitlePending(true),
    takeTitle: () => setTitlePending(false),
    setOverlay,
    setSettings,
    refresh,
    refreshApp,
    openNote,
    openLink,
    back: () => step(-1),
    forward: () => step(1),
    closeNote,
    newNote,
    newFolder,
    rename,
    renameTo,
    move,
    duplicate,
    remove,
    copyLink,
    daily,
    syncNow,
    scheduleSync,
    switchVault,
  };
  return <Ctx.Provider value={store}>{children}</Ctx.Provider>;
}
