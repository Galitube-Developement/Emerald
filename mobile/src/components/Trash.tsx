// The vault's Trash: restore or delete notes moved there, here or on the desktop.
import { useEffect, useState } from "react";
import { api, leaf, type TrashItem } from "../api";
import { Icon } from "../icons";
import { useStore } from "../store";
import { Empty, Sheet, useUI } from "../ui";

export function Trash() {
  const s = useStore();
  const ui = useUI();
  const [items, setItems] = useState<TrashItem[] | null>(null);
  const load = () => api.trashList().then(setItems).catch(ui.error);
  useEffect(() => void load(), []);
  const restore = async (t: TrashItem) => {
    try {
      const p = await api.trashRestore(t.file);
      await s.refresh();
      s.scheduleSync();
      ui.toast(`Restored ${leaf(p)}`);
      await load();
    } catch (e) {
      ui.error(e);
    }
  };
  const del = async (t: TrashItem) => {
    if (!(await ui.confirm(`Delete “${leaf(t.path)}” for good?`, "This can't be undone.", "Delete", true))) return;
    await api.trashDelete(t.file).catch(ui.error);
    await load();
  };
  const empty = async () => {
    if (!(await ui.confirm("Empty the Trash?", `${items?.length ?? 0} items will be deleted for good.`, "Empty Trash", true))) return;
    await api.trashEmpty().catch(ui.error);
    await load();
  };
  return (
    <Sheet
      full
      title="Trash"
      onClose={() => s.setOverlay(null)}
      actions={
        items?.length ? (
          <button className="small danger-outline" onClick={empty}>
            Empty
          </button>
        ) : undefined
      }
    >
      {items && items.length === 0 && <Empty icon="trash" title="The Trash is empty">Deleted notes wait here until you empty it.</Empty>}
      <div className="list">
        {items?.map((t) => (
          <div key={t.file} className="vault-row static">
            <Icon name={t.path.endsWith(".md") ? "note" : "folder"} />
            <div>
              <div>{leaf(t.path)}</div>
              <div className="muted small">
                {t.path} · deleted {t.when}
              </div>
            </div>
            <div className="row">
              <button className="small" onClick={() => restore(t)}>
                Restore
              </button>
              <button className="icon-btn small" aria-label="Delete for good" onClick={() => del(t)}>
                <Icon name="close" size={18} />
              </button>
            </div>
          </div>
        ))}
      </div>
    </Sheet>
  );
}
