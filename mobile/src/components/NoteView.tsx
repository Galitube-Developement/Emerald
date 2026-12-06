// The open note: top bar (back, title, more), then the live-preview editor and the notes
// it links to. Saves a second after typing stops.
import { useEffect, useRef, useState } from "react";
import { api, badName, folderOf, leaf } from "../api";
import { useFling } from "../gestures";
import { Icon } from "../icons";
import { useStore } from "../store";
import { ActionSheet, useBack, useUI } from "../ui";
import { MovePicker } from "./FileTree";
import { Editor } from "./Editor";

export function NoteView() {
  const s = useStore();
  const ui = useUI();
  // The text the editor opens with; while typing, the newest text lives in `latest`.
  const [text, setText] = useState("");
  const [loaded, setLoaded] = useState<string | null>(null);
  const [menu, setMenu] = useState(false);
  const [moving, setMoving] = useState(false);
  // The top app bar takes a tonal colour once the note scrolls under it (M3).
  const [scrolled, setScrolled] = useState(false);
  const dirty = useRef(false);
  const timer = useRef(0);
  const latest = useRef<{ path: string | null; text: () => string }>({ path: null, text: () => "" });

  const save = async () => {
    clearTimeout(timer.current);
    const { path } = latest.current;
    if (!dirty.current || !path) return;
    const text = latest.current.text();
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
  useEffect(
    () => () => {
      s.flush.current = async () => {};
    },
    [],
  );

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
        await api.write(copy, latest.current.text()).catch(() => undefined);
        dirty.current = false;
        void s.refresh();
      }
      const t = await api.read(path).catch((e) => (ui.error(e), ""));
      if (gone) return;
      dirty.current = false;
      latest.current = { path, text: () => t };
      setText(t);
      setLoaded(path);
    })();
    return () => {
      gone = true;
    };
  }, [s.open, s.reload]);

  // Android's back button: back along the notes followed from here, then to the home screen.
  useBack(!!s.open && !s.overlay, () => (s.canBack ? s.back() : void s.closeNote()));

  // No state change while typing: the editor holds the text, so the note view doesn't
  // render again on every keystroke.
  const change = (t: () => string) => {
    latest.current = { path: loaded, text: t };
    dirty.current = true;
    clearTimeout(timer.current);
    timer.current = window.setTimeout(save, 1000);
  };

  const fling = useFling(s.canForward ? s.forward : undefined, s.canBack ? s.back : undefined);
  if (!s.open || loaded !== s.open) {
    return (
      <main className="note">
        <TopBar title={null} onMore={() => undefined} />
      </main>
    );
  }

  const path = s.open;
  const meta = s.index.find((n) => n.path === path);
  return (
    <main className={"note" + (scrolled ? " scrolled" : "")}>
      <TopBar title={path} onMore={() => setMenu(true)} />
      <div className={"note-scroll" + (s.settings.readable ? " readable" : "")} onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 4)} {...fling}>
        <Editor key={`${path}:${s.reload}`} path={path} text={text} onChange={change} mono={s.settings.monoEditor} />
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
      {menu && (
        <ActionSheet
          title={leaf(path)}
          onClose={() => setMenu(false)}
          actions={[
            { icon: "link", label: "Links, backlinks and outline", run: () => s.setOverlay({ kind: "links" }) },
            { icon: "copy", label: "Copy link to this note", run: () => s.copyLink(path) },
            { icon: "rename", label: "Rename", run: s.editTitle },
            { icon: "move", label: "Move to folder", run: () => setMoving(true) },
            { icon: "duplicate", label: "Duplicate", run: () => s.duplicate(path) },
            { icon: "graph", label: "Graph", run: () => s.setOverlay({ kind: "graph" }) },
            { icon: "trash", label: "Move to Trash", danger: true, run: () => s.remove(path) },
          ]}
        />
      )}
      {moving && <MovePicker path={path} onClose={() => setMoving(false)} />}
    </main>
  );
}

function TopBar({ title, onMore }: { title: string | null; onMore: () => void }) {
  const s = useStore();
  return (
    <header className="topbar">
      {/* Back along the notes followed from here, then to the home level. */}
      <button className="icon-btn" onClick={() => (s.canBack ? s.back() : void s.closeNote())} aria-label={s.canBack ? "Back" : "Close note"}>
        <Icon name="back" />
      </button>
      <div className="title-area">{title && <Title path={title} />}</div>
      {title && (
        <button className="icon-btn" onClick={onMore} aria-label="More">
          <Icon name="more" />
        </button>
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
  // A new note (or Rename) asks for the title; it may ask before this title exists, so
  // the request waits in the store until here.
  useEffect(() => {
    if (!s.titlePending) return;
    s.takeTitle();
    setEditing(true);
  }, [s.titlePending, path]);
  useEffect(() => {
    if (editing) requestAnimationFrame(() => input.current?.select());
  }, [editing]);
  const committing = useRef(false);
  useEffect(() => {
    if (editing) committing.current = false;
  }, [editing]);
  const commit = async (next?: boolean) => {
    // Enter commits, then the field's blur would commit again.
    if (committing.current) return;
    committing.current = true;
    setEditing(false);
    // Enter moves on to the text, as in a new document.
    if (next) requestAnimationFrame(() => window.dispatchEvent(new CustomEvent("emerald:focus-editor", { detail: "end" })));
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
          onBlur={() => void commit()}
          enterKeyHint="next"
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              void commit(true);
            }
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
