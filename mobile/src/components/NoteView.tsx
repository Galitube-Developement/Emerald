// The open note: top bar (sidebar, back/forward, title, Edit/Preview, more), then the
// editor or the rendered note. Saves a second after typing stops.
import { useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, badName, folderOf, leaf } from "../api";
import { useFling } from "../gestures";
import { haptic } from "../haptics";
import { Icon } from "../icons";
import { render, toggleTask } from "../markdown";
import { useStore } from "../store";
import { ActionSheet, useBack, useUI } from "../ui";
import { Home } from "./Home";
import { MovePicker } from "./FileTree";
import { Editor } from "./Editor";

export function NoteView() {
  const s = useStore();
  const ui = useUI();
  const [text, setText] = useState("");
  const [loaded, setLoaded] = useState<string | null>(null);
  const [mode, setMode] = useState<"edit" | "preview">(s.settings.openInPreview ? "preview" : "edit");
  const [menu, setMenu] = useState(false);
  const [moving, setMoving] = useState(false);
  // The top app bar takes a tonal colour once the note scrolls under it (M3).
  const [scrolled, setScrolled] = useState(false);
  const dirty = useRef(false);
  const timer = useRef(0);
  const latest = useRef({ path: null as string | null, text: "" });
  latest.current = { path: loaded, text };

  const save = async () => {
    clearTimeout(timer.current);
    const { path, text } = latest.current;
    if (!dirty.current || !path) return;
    dirty.current = false;
    try {
      await api.write(path, text);
      s.scheduleSync();
    } catch (e) {
      dirty.current = true;
      ui.error(e);
    }
  };
  s.flush.current = save;

  // Load the note when it opens, or when sync or a rename changed it on disk.
  useEffect(() => {
    const path = s.open;
    if (!path) {
      setLoaded(null);
      return;
    }
    let gone = false;
    (async () => {
      // Unsaved typing in a note that sync just replaced: keep it as a conflict copy
      // so neither version is lost.
      if (dirty.current && latest.current.path === path) {
        const copy = path.replace(/\.md$/, `-conflict-${Array.from(crypto.getRandomValues(new Uint8Array(8)), (b) => b.toString(16).padStart(2, "0")).join("")}.md`);
        await api.write(copy, latest.current.text).catch(() => undefined);
        dirty.current = false;
        void s.refresh();
      }
      const t = await api.read(path).catch((e) => (ui.error(e), ""));
      if (gone) return;
      dirty.current = false;
      setText(t);
      setLoaded(path);
      if (s.pendingLine.current !== null) setMode("edit");
    })();
    return () => {
      gone = true;
    };
  }, [s.open, s.reload]);

  // Android's back button: back along the notes followed from here, then to the home screen.
  useBack(!!s.open && !s.drawer && !s.overlay, () => (s.canBack ? s.back() : void s.closeNote()));

  const change = (t: string) => {
    setText(t);
    dirty.current = true;
    clearTimeout(timer.current);
    timer.current = window.setTimeout(save, 1000);
  };

  if (!s.open || loaded !== s.open) {
    return (
      <main className="note">
        <TopBar title={null} mode={mode} setMode={setMode} onMore={() => undefined} />
        {!s.open && <Home />}
        <Fab />
      </main>
    );
  }

  const path = s.open;
  return (
    <main className={"note" + (scrolled ? " scrolled" : "")}>
      <TopBar title={path} mode={mode} setMode={setMode} onMore={() => setMenu(true)} />
      <div className={"note-scroll" + (s.settings.readable ? " readable" : "")} onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 4)}>
        {mode === "edit" ? (
          <Editor key={path} text={text} onChange={change} mono={s.settings.monoEditor} />
        ) : (
          <Preview path={path} text={text} onChange={change} />
        )}
      </div>
      {menu && (
        <ActionSheet
          title={leaf(path)}
          onClose={() => setMenu(false)}
          actions={[
            { icon: "link", label: "Links, backlinks and outline", run: () => s.setOverlay({ kind: "links" }) },
            { icon: "copy", label: "Copy link to this note", run: () => s.copyLink(path) },
            { icon: "rename", label: "Rename", run: () => window.dispatchEvent(new CustomEvent("emerald:rename-title")) },
            { icon: "move", label: "Move to folder", run: () => setMoving(true) },
            { icon: "duplicate", label: "Duplicate", run: () => s.duplicate(path) },
            { icon: "graph", label: "Graph", run: () => s.setOverlay({ kind: "graph" }) },
            { icon: "trash", label: "Move to Trash", danger: true, run: () => s.remove(path) },
          ]}
        />
      )}
      <Fab />
      {moving && <MovePicker path={path} onClose={() => setMoving(false)} />}
    </main>
  );
}

/** Floating action button for a new note. Hidden while the keyboard is up (see CSS). */
function Fab() {
  const s = useStore();
  return (
    <button className="fab" onClick={() => s.newNote()} aria-label="New note">
      <Icon name="edit" size={24} />
    </button>
  );
}

function TopBar({ title, mode, setMode, onMore }: { title: string | null; mode: string; setMode: (m: "edit" | "preview") => void; onMore: () => void }) {
  const s = useStore();
  return (
    <header className="topbar">
      {s.open ? (
        // In a note: back along the notes followed from here, then home.
        <button className="icon-btn" onClick={() => (s.canBack ? s.back() : void s.closeNote())} aria-label={s.canBack ? "Back" : "Close note"}>
          <Icon name="back" />
        </button>
      ) : (
        <button className="icon-btn" onClick={() => s.setDrawer(true)} aria-label="Notes">
          <Icon name="menu" />
        </button>
      )}
      <div className="title-area">
        {title ? (
          <Title path={title} />
        ) : (
          !s.open && (
            <div className="title">
              <span className="name">{s.vault}</span>
            </div>
          )
        )}
      </div>
      {!s.open && (
        <button className="icon-btn" onClick={() => window.dispatchEvent(new CustomEvent("emerald:search", { detail: "" }))} aria-label="Search">
          <Icon name="search" />
        </button>
      )}
      {title && (
        <>
          <div className="segmented">
            <button className={mode === "edit" ? "on" : ""} onClick={() => setMode("edit")} aria-label="Edit">
              <Icon name="edit" size={18} />
            </button>
            <button className={mode === "preview" ? "on" : ""} onClick={() => setMode("preview")} aria-label="Preview">
              <Icon name="eye" size={18} />
            </button>
          </div>
          <button className="icon-btn" onClick={onMore} aria-label="More">
            <Icon name="more" />
          </button>
        </>
      )}
      {s.sync.state === "error" && <span className="sync-dot error" title={s.sync.message} />}
    </header>
  );
}

/** The note's folder and name. Tap the name to rename the note. */
function Title({ path }: { path: string }) {
  const s = useStore();
  const [editing, setEditing] = useState(false);
  const [v, setV] = useState(leaf(path));
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => setV(leaf(path)), [path]);
  useEffect(() => {
    const h = () => setEditing(true);
    window.addEventListener("emerald:rename-title", h);
    return () => window.removeEventListener("emerald:rename-title", h);
  }, []);
  useEffect(() => {
    if (editing) requestAnimationFrame(() => input.current?.select());
  }, [editing]);
  const commit = async () => {
    setEditing(false);
    const name = v.trim();
    if (!name || name === leaf(path) || badName(name) || name.includes("/")) return setV(leaf(path));
    if (!(await s.renameTo(path, `${folderOf(path)}${name}.md`))) setV(leaf(path));
  };
  const folder = folderOf(path);
  return (
    <div className="title">
      {folder && <div className="crumb">{folder.slice(0, -1).replace(/\//g, " › ")}</div>}
      {editing ? (
        <input
          ref={input}
          value={v}
          onChange={(e) => setV(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") input.current?.blur();
            if (e.key === "Escape") {
              setV(leaf(path));
              setEditing(false);
            }
          }}
        />
      ) : (
        <button className="name" onClick={() => setEditing(true)}>
          {leaf(path)}
        </button>
      )}
    </div>
  );
}

/** The rendered note. Tap a link to open it, long-press to peek; tap a checkbox to tick it;
 * fling sideways to go back or forward. */
function Preview({ path, text, onChange }: { path: string; text: string; onChange: (t: string) => void }) {
  const s = useStore();
  const fling = useFling(s.canForward ? s.forward : undefined, s.canBack ? s.back : undefined);
  const long = useRef<{ t: number; fired: boolean; x: number; y: number } | null>(null);
  const meta = s.index.find((n) => n.path === path);
  const html = render(text);

  const onClick = (e: React.MouseEvent) => {
    const el = e.target as HTMLElement;
    if (long.current?.fired) {
      e.preventDefault();
      return;
    }
    const a = el.closest("a");
    if (el instanceof HTMLInputElement && el.dataset.task) {
      e.preventDefault();
      haptic.tick();
      onChange(toggleTask(text, Number(el.dataset.task)));
    } else if (a?.dataset.target) {
      void s.openLink(path, a.dataset.target);
    } else if (a?.dataset.tag) {
      window.dispatchEvent(new CustomEvent("emerald:search", { detail: a.dataset.tag }));
    } else if (a?.dataset.href) {
      const href = a.dataset.href;
      if (/^https?:|^mailto:/i.test(href)) void openUrl(href).catch(() => undefined);
      else void s.openLink(path, decodeURIComponent(href).replace(/\.md$/, ""));
    }
  };
  const down = (e: React.PointerEvent) => {
    const a = (e.target as HTMLElement).closest("a.wikilink") as HTMLElement | null;
    if (!a) return;
    const st = { t: 0, fired: false, x: e.clientX, y: e.clientY };
    st.t = window.setTimeout(async () => {
      st.fired = true;
      haptic.press();
      const target = await api.resolve(path, a.dataset.target!);
      s.setOverlay({ kind: "peek", path: target });
    }, 450);
    long.current = st;
  };
  const up = () => {
    if (long.current) clearTimeout(long.current.t);
    setTimeout(() => (long.current = null), 0);
  };
  return (
    <div {...fling}>
      <article
        className="preview"
        onClick={onClick}
        onPointerDown={down}
        onPointerUp={up}
        onPointerCancel={up}
        onPointerMove={(e) => long.current && Math.hypot(e.clientX - long.current.x, e.clientY - long.current.y) > 10 && up()}
        onContextMenu={(e) => e.preventDefault()}
        dangerouslySetInnerHTML={{ __html: html || '<p class="muted">This note is empty. Tap the pencil to write.</p>' }}
      />
      {meta && meta.links.length > 0 && (
        <div className="link-chips">
          {meta.links.map((l) => (
            <button key={l} className={"chip" + (s.notes.includes(l) ? "" : " missing")} onClick={() => s.openNote(l)}>
              <Icon name="link" size={14} /> {leaf(l)}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
