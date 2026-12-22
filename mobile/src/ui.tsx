// Shared building blocks: bottom sheets, action sheets, dialogs, toasts and the Android
// back button.
import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { homeBack } from "./backpress";
import { useDragDown } from "./gestures";
import { Icon, type IconName } from "./icons";

// ------------------------------------------------------------------- back button

/**
 * Android's back button (and back gesture). Each press runs the topmost registered handler,
 * such as "close this sheet", "close this note" or "back to Home". When none wants it, the
 * home screen is showing: the first press says how to leave, a second one soon after closes
 * the app (`homeBack`).
 *
 * In the app the press comes from Tauri (`onBackButtonPress`, registered in `UIProvider`).
 * In a browser (the dev build) it goes through the page's history instead: one extra
 * history entry is kept on top, and once nothing wants a press the next one leaves.
 */
const backStack: Array<() => boolean> = [];
let native = false;
let guarded = false;
function guard() {
  if (!guarded && !native) {
    history.pushState({ emerald: true }, "");
    guarded = true;
  }
}
/** Run the topmost handler that wants the press; false when none does. */
function runBack(): boolean {
  for (let i = backStack.length - 1; i >= 0; i--) {
    if (backStack[i]()) return true;
  }
  return false;
}
window.addEventListener("popstate", () => {
  if (native) return;
  guarded = false;
  if (runBack()) guard();
  // Nothing wanted it: the next press leaves the app.
});

/** Take over the back button in the app. Resolves to a function that gives it back. */
async function nativeBack(hint: () => void): Promise<() => void> {
  if (!("__TAURI_INTERNALS__" in window)) return () => {};
  const { onBackButtonPress, exit } = await import("@tauri-apps/api/app");
  let lastHint = 0;
  const listener = await onBackButtonPress(() => {
    if (runBack()) {
      lastHint = 0;
      return;
    }
    const r = homeBack(Date.now(), lastHint);
    lastHint = r.lastHint;
    if (r.exit) void exit(0);
    else hint();
  });
  native = true;
  return () => {
    native = false;
    void listener.unregister();
  };
}

/** While `active`, the back button calls `handler` (return false to pass it on). */
export function useBack(active: boolean, handler: () => boolean | void) {
  const ref = useRef(handler);
  ref.current = handler;
  useEffect(() => {
    if (!active) return;
    const fn = () => ref.current() !== false;
    backStack.push(fn);
    guard();
    return () => {
      const i = backStack.lastIndexOf(fn);
      if (i >= 0) backStack.splice(i, 1);
    };
  }, [active]);
}

// ------------------------------------------------------------------- sheets

export function Sheet({ title, onClose, children, full, actions }: { title?: ReactNode; onClose: () => void; children: ReactNode; full?: boolean; actions?: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const drag = useDragDown(ref, onClose);
  useBack(true, onClose);
  return (
    <div className="scrim" onClick={onClose}>
      <div ref={ref} className={"sheet" + (full ? " full" : "")} onClick={(e) => e.stopPropagation()}>
        <div className="sheet-handle" {...drag}>
          <span />
        </div>
        {(title || actions) && (
          <div className="sheet-head" {...drag}>
            <h2>{title}</h2>
            {actions}
          </div>
        )}
        <div className="sheet-body">{children}</div>
      </div>
    </div>
  );
}

export interface Action {
  icon: IconName;
  label: string;
  danger?: boolean;
  run: () => void;
}

export function ActionSheet({ title, actions, onClose }: { title?: string; actions: Action[]; onClose: () => void }) {
  return (
    <Sheet title={title} onClose={onClose}>
      <div className="actions">
        {actions.map((a) => (
          <button
            key={a.label}
            className={"action" + (a.danger ? " destructive" : "")}
            onClick={() => {
              onClose();
              a.run();
            }}
          >
            <Icon name={a.icon} />
            <span>{a.label}</span>
          </button>
        ))}
      </div>
    </Sheet>
  );
}

// ------------------------------------------------------------------- dialogs

interface AskOpts {
  title: string;
  message?: string;
  value?: string;
  placeholder?: string;
  confirm?: string;
  danger?: boolean;
  /** Without an input field: a yes/no question. */
  noInput?: boolean;
  /** Text the person must type exactly to confirm (for deleting a vault). */
  mustType?: string;
  validate?: (v: string) => string | null;
  /** Select this part of the value, e.g. the name without the folder. */
  select?: [number, number];
}
type Pending = AskOpts & { resolve: (v: string | null) => void };

interface Toast {
  id: number;
  text: string;
  action?: { label: string; run: () => void };
  kind?: "error" | "info";
}

interface UI {
  ask: (o: AskOpts) => Promise<string | null>;
  confirm: (title: string, message?: string, confirm?: string, danger?: boolean) => Promise<boolean>;
  toast: (text: string, action?: Toast["action"], kind?: Toast["kind"]) => void;
  error: (e: unknown) => void;
}
const Ctx = createContext<UI>(null!);
export const useUI = () => useContext(Ctx);

export function UIProvider({ children }: { children: ReactNode }) {
  const [pending, setPending] = useState<Pending | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const next = useRef(1);
  const ui: UI = {
    ask: (o) => new Promise((resolve) => setPending({ ...o, resolve })),
    confirm: (title, message, confirm, danger) =>
      new Promise((resolve) => setPending({ title, message, confirm, danger, noInput: true, resolve: (v) => resolve(v !== null) })),
    // One snackbar at a time; the next waits its turn (at most three wait).
    toast: (text, action, kind) => {
      const id = next.current++;
      setToasts((t) => [...t, { id, text, action, kind }].slice(-4));
    },
    error: (e) => {
      const text = typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
      ui.toast(text, undefined, "error");
    },
  };
  const latest = useRef(ui);
  latest.current = ui;
  useEffect(() => {
    let release: (() => void) | undefined;
    let gone = false;
    nativeBack(() => latest.current.toast("Press back again to close Emerald", undefined, "info"))
      .then((r) => (gone ? r() : (release = r)))
      // Without it, the page's history still handles the button.
      .catch(() => {});
    return () => {
      gone = true;
      release?.();
    };
  }, []);
  const shown = toasts[0];
  const dismiss = (id: number) => setToasts((x) => x.filter((y) => y.id !== id));
  useEffect(() => {
    if (!shown) return;
    const t = setTimeout(() => dismiss(shown.id), shown.action ? 8_000 : 3_500);
    return () => clearTimeout(t);
  }, [shown?.id]);
  return (
    <Ctx.Provider value={ui}>
      {children}
      {pending && <Dialog p={pending} close={() => setPending(null)} />}
      <div className="toasts">
        {toasts.slice(0, 1).map((t) => (
          <div key={t.id} className={"toast " + (t.kind ?? "")} onClick={() => dismiss(t.id)}>
            <span>{t.text}</span>
            {t.action && (
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  t.action!.run();
                  dismiss(t.id);
                }}
              >
                {t.action.label}
              </button>
            )}
          </div>
        ))}
      </div>
    </Ctx.Provider>
  );
}

function Dialog({ p, close }: { p: Pending; close: () => void }) {
  const [v, setV] = useState(p.value ?? "");
  // Say what's wrong only once something was typed; before that the disabled button is enough.
  const [typed, setTyped] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const done = (r: string | null) => {
    p.resolve(r);
    close();
  };
  useBack(true, () => done(null));
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    el.focus();
    const [a, b] = p.select ?? [0, el.value.length];
    el.setSelectionRange(a, b);
  }, []);
  const problem = p.noInput ? null : p.mustType !== undefined ? (v === p.mustType ? null : "") : p.validate?.(v) ?? (v.trim() ? null : "");
  const ok = () => problem === null && done(p.noInput ? "" : v.trim());
  return (
    <div className="scrim center" onClick={() => done(null)}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h2>{p.title}</h2>
        {p.message && <p className="muted">{p.message}</p>}
        {!p.noInput && (
          <input
            ref={input}
            value={v}
            placeholder={p.placeholder}
            autoCapitalize="sentences"
            onChange={(e) => (setV(e.target.value), setTyped(true))}
            onKeyDown={(e) => e.key === "Enter" && ok()}
          />
        )}
        {problem && typed && <p className="error-text">{problem}</p>}
        <div className="dialog-buttons">
          <button className="ghost" onClick={() => done(null)}>
            Cancel
          </button>
          <button className={p.danger ? "danger" : "primary"} disabled={problem !== null} onClick={ok}>
            {p.confirm ?? "OK"}
          </button>
        </div>
      </div>
    </div>
  );
}

export function Empty({ icon, title, children }: { icon: IconName; title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <Icon name={icon} size={40} />
      <h3>{title}</h3>
      {children}
    </div>
  );
}
