// A Markdown file opened from another app ("Open with" in a file manager, a download, an
// attachment). It shows over everything else, outside any vault: read it rendered, or edit
// the Markdown, and changes are saved back to that app's file a second after typing stops.
// Nothing is copied into a vault, synced or added to the vault list.
import { useEffect, useRef, useState } from "react";
import { errText, saveOpenedFile, type OpenedFile } from "../api";
import { Icon } from "../icons";
import { render, toggleTask } from "../markdown";
import { useBack, useUI } from "../ui";

export function FileView({ file, onClose }: { file: OpenedFile; onClose: () => void }) {
  const ui = useUI();
  const [text, setText] = useState(file.text);
  const [editing, setEditing] = useState(false);
  const [problem, setProblem] = useState<string | null>(file.writable ? null : "Read only: the app that opened this file doesn't let Emerald change it.");
  const dirty = useRef(false);
  const timer = useRef(0);
  const latest = useRef(text);
  latest.current = text;

  const save = async () => {
    clearTimeout(timer.current);
    if (!dirty.current) return;
    dirty.current = false;
    try {
      await saveOpenedFile(file.uri, latest.current);
      setProblem(null);
    } catch (e) {
      dirty.current = true;
      setProblem(errText(e));
    }
  };
  const change = (t: string) => {
    setText(t);
    dirty.current = true;
    clearTimeout(timer.current);
    timer.current = window.setTimeout(save, 1000);
  };
  // Save what's left when the file closes or Emerald goes to the background.
  useEffect(() => {
    const away = () => document.visibilityState === "hidden" && void save();
    document.addEventListener("visibilitychange", away);
    return () => {
      document.removeEventListener("visibilitychange", away);
      void save();
    };
  }, []);
  const close = () => {
    void save();
    onClose();
  };
  // Back leaves editing first, then closes the file.
  useBack(true, () => (editing ? setEditing(false) : close()));

  const click = (e: React.MouseEvent) => {
    const el = e.target as HTMLElement;
    const task = el.closest("input[data-task]") as HTMLInputElement | null;
    if (task) {
      e.preventDefault();
      if (!file.writable) return;
      change(toggleTask(latest.current, Number(task.dataset.task)));
      return;
    }
    // Links to other notes would need a vault to resolve; say so instead of failing quietly.
    if (el.closest("a[data-target]")) {
      e.preventDefault();
      ui.error("Links to other notes work inside a vault.");
    }
  };

  return (
    <main className="note file-view">
      <header className="topbar">
        <button className="icon-btn" onClick={close} aria-label="Close file">
          <Icon name="close" />
        </button>
        <div className="title-area">
          <div className="title">
            <div className="crumb">Opened file · not in a vault</div>
            <span className="name">{file.name}</span>
          </div>
        </div>
        {file.writable && (
          <button className="icon-btn" onClick={() => setEditing(!editing)} aria-label={editing ? "Read" : "Edit"}>
            <Icon name={editing ? "eye" : "edit"} />
          </button>
        )}
      </header>
      {problem && <div className="file-problem">{problem}</div>}
      <div className="note-scroll">
        {editing ? (
          <textarea className="file-editor" value={text} onChange={(e) => change(e.target.value)} spellCheck autoCapitalize="sentences" aria-label="File text" autoFocus />
        ) : (
          <article className="preview" onClick={click} dangerouslySetInnerHTML={{ __html: render(text) }} />
        )}
      </div>
    </main>
  );
}
