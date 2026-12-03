// The note's links, the notes linking here (with the sentence around each link) and its
// outline, in a bottom sheet. Plus Peek: a quick look at a linked note.
import { useEffect, useRef, useState } from "react";
import { api, folderOf, leaf, type Backlink, type Heading } from "../api";
import { Icon } from "../icons";
import { render } from "../markdown";
import { useStore } from "../store";
import { Sheet } from "../ui";

type Tab = "backlinks" | "links" | "outline";

export function LinksSheet() {
  const s = useStore();
  const [tab, setTab] = useState<Tab>("backlinks");
  const [back, setBack] = useState<Backlink[] | null>(null);
  const [outline, setOutline] = useState<Heading[] | null>(null);
  const path = s.open!;
  const meta = s.index.find((n) => n.path === path);
  useEffect(() => {
    void api.backlinks(path).then(setBack);
    void api.outline(path).then(setOutline);
  }, [path]);
  // Start on the first tab with something in it.
  const picked = useRef(false);
  useEffect(() => {
    if (picked.current || back === null || outline === null) return;
    picked.current = true;
    if (back.length === 0) setTab(meta?.links.length ? "links" : outline.length ? "outline" : "backlinks");
  }, [back, outline]);
  const close = () => s.setOverlay(null);
  return (
    <Sheet title={leaf(path)} onClose={close}>
      <nav className="tabs">
        <button className={tab === "backlinks" ? "on" : ""} onClick={() => setTab("backlinks")}>
          Linked from {back ? `(${back.length})` : ""}
        </button>
        <button className={tab === "links" ? "on" : ""} onClick={() => setTab("links")}>
          Links {meta ? `(${meta.links.length})` : ""}
        </button>
        <button className={tab === "outline" ? "on" : ""} onClick={() => setTab("outline")}>
          Outline
        </button>
      </nav>
      <div className="list">
        {tab === "backlinks" &&
          (back?.length ? (
            back.map((b) => (
              <button key={b.from} className="hit" onClick={() => s.openNote(b.from)}>
                <div className="hit-title">
                  <Icon name="note" size={16} /> {leaf(b.from)} <span className="muted small">{folderOf(b.from)}</span>
                </div>
                {b.context && <div className="hit-snippet">{b.context}</div>}
              </button>
            ))
          ) : (
            <p className="muted pad">No other note links here yet.</p>
          ))}
        {tab === "links" &&
          (meta?.links.length ? (
            meta.links.map((l) => (
              <button key={l} className="hit" onClick={() => s.openNote(l)}>
                <div className="hit-title">
                  <Icon name="link" size={16} /> {leaf(l)} {!s.notes.includes(l) && <span className="muted small">not written yet</span>}
                </div>
              </button>
            ))
          ) : (
            <p className="muted pad">This note doesn't link anywhere. Type [[ to add a link.</p>
          ))}
        {tab === "outline" &&
          (outline?.length ? (
            outline.map((h) => (
              <button key={h.line} className="outline-row" style={{ paddingLeft: 12 + (h.level - 1) * 16 }} onClick={() => s.openNote(path, { line: h.line })}>
                {h.text}
              </button>
            ))
          ) : (
            <p className="muted pad">No headings in this note.</p>
          ))}
      </div>
    </Sheet>
  );
}

export function Peek({ path }: { path: string }) {
  const s = useStore();
  const [text, setText] = useState<string | null>(null);
  useEffect(() => {
    void api.read(path).then(setText);
  }, [path]);
  const exists = s.notes.includes(path);
  return (
    <Sheet
      title={leaf(path)}
      onClose={() => s.setOverlay(null)}
      actions={
        <button className="primary small" onClick={() => s.openNote(path)}>
          {exists ? "Open" : "Create"}
        </button>
      }
    >
      {exists ? (
        <article className="preview peek" dangerouslySetInnerHTML={{ __html: text === null ? "" : render(text) }} />
      ) : (
        <p className="muted pad">This note doesn't exist yet. Create it to start writing.</p>
      )}
    </Sheet>
  );
}
