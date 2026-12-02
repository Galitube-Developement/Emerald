// Settle a sync conflict part by part: for each stretch that differs, keep the other
// device's version, this phone's, or both. Same idea as the desktop's Compare window.
import { useEffect, useMemo, useState } from "react";
import { api, conflictOriginal, leaf } from "../api";
import { lineDiff, type Hunk } from "../diff";
import { haptic } from "../haptics";
import { useStore } from "../store";
import { Sheet, useUI } from "../ui";

type Pick = "theirs" | "mine" | "both";

export function Compare({ copy }: { copy: string }) {
  const s = useStore();
  const ui = useUI();
  const original = conflictOriginal(copy)!;
  const [texts, setTexts] = useState<{ theirs: string; mine: string } | null>(null);
  const [picks, setPicks] = useState<Record<number, Pick>>({});
  useEffect(() => {
    void Promise.all([api.read(original), api.read(copy)]).then(([theirs, mine]) => setTexts({ theirs, mine }));
  }, [copy]);
  const hunks: Hunk[] = useMemo(() => (texts ? lineDiff(texts.theirs, texts.mine) : []), [texts]);
  const changed = hunks.map((h, i) => ("theirs" in h ? i : -1)).filter((i) => i >= 0);
  const close = () => s.setOverlay(null);

  const merged = () =>
    hunks
      .flatMap((h, i) => {
        if ("same" in h) return h.same;
        const p = picks[i] ?? "theirs";
        return p === "theirs" ? h.theirs : p === "mine" ? h.mine : [...h.theirs, ...h.mine];
      })
      .join("\n");

  const save = async (text: string) => {
    try {
      await s.flush.current();
      const p = await api.conflictResolve(copy, text);
      haptic.success();
      ui.toast(`Resolved conflict in ${leaf(p)}`);
      await s.refresh();
      s.scheduleSync();
      const next = s.conflicts.find((c) => c !== copy);
      if (next) s.setOverlay({ kind: "compare", copy: next });
      else await s.openNote(p);
    } catch (e) {
      ui.error(e);
    }
  };

  return (
    <Sheet full title={`Compare ${leaf(original)}`} onClose={close}>
      {!texts ? null : (
        <>
          <p className="muted small">
            This note changed on two devices. Choose a version for each part that differs ({changed.length} part{changed.length === 1 ? "" : "s"}).
          </p>
          <div className="compare">
            {hunks.map((h, i) =>
              "same" in h ? (
                <pre key={i} className="same">
                  {h.same.length > 6 ? [...h.same.slice(0, 2), "⋯", ...h.same.slice(-2)].join("\n") : h.same.join("\n")}
                </pre>
              ) : (
                <div key={i} className="hunk">
                  <button className={"side theirs" + ((picks[i] ?? "theirs") !== "mine" ? " on" : "")} onClick={() => setPicks({ ...picks, [i]: "theirs" })}>
                    <span className="label">Other device</span>
                    <pre>{h.theirs.join("\n") || "(nothing)"}</pre>
                  </button>
                  <button className={"side mine" + ((picks[i] ?? "theirs") !== "theirs" ? " on" : "")} onClick={() => setPicks({ ...picks, [i]: "mine" })}>
                    <span className="label">This phone</span>
                    <pre>{h.mine.join("\n") || "(nothing)"}</pre>
                  </button>
                  <button className={"small both" + (picks[i] === "both" ? " on" : "")} onClick={() => setPicks({ ...picks, [i]: "both" })}>
                    Keep both
                  </button>
                </div>
              ),
            )}
          </div>
          <div className="sticky-actions">
            <button className="ghost" onClick={close}>
              Decide later
            </button>
            <button onClick={() => save(texts.mine)}>Keep this phone's</button>
            <button className="primary" onClick={() => save(merged())}>
              Save merged note
            </button>
          </div>
        </>
      )}
    </Sheet>
  );
}
