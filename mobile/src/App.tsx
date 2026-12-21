import { useEffect, useState } from "react";
import { api, openedFile, PLAY, type AppView, type OpenedFile } from "./api";
import { Compare } from "./components/Compare";
import { FileView } from "./components/FileView";
import { BrowsePage, HomeLevel, useEdgeSwipe } from "./components/Browse";
import { Graph } from "./components/Graph";
import { LinksSheet, Peek } from "./components/LinksSheet";
import { NoteView } from "./components/NoteView";
import { Palette } from "./components/Palette";
import { Settings } from "./components/Settings";
import { Trash } from "./components/Trash";
import { Welcome } from "./components/Welcome";
import { StoreProvider, useStore, type Theme } from "./store";
import { applyTheme, type Seed } from "./theme";
import { UIProvider, useUI } from "./ui";

export function App() {
  return (
    <UIProvider>
      <Boot />
    </UIProvider>
  );
}

/** The saved theme, for the screens shown before a vault is open. */
function bootTheme() {
  try {
    const st = JSON.parse(localStorage.getItem("emerald.settings") ?? "{}");
    const light = st.theme === "light" || ((st.theme ?? "system") === "system" && matchMedia("(prefers-color-scheme: light)").matches);
    applyTheme(st.accent ?? "emerald", !light);
  } catch {
    applyTheme("emerald", true);
  }
}
bootTheme();

function Boot() {
  const file = useOpenedFile();
  return (
    <>
      <Vaults />
      {file.current && <FileView key={file.current.uri + file.n} file={file.current} onClose={file.close} />}
    </>
  );
}

/** A Markdown file another app handed over: asked for at start, and each time Emerald comes
 *  back to the front (Android delivers a new one to the running app). */
function useOpenedFile() {
  const ui = useUI();
  const [current, setCurrent] = useState<OpenedFile | null>(null);
  const [n, setN] = useState(0);
  useEffect(() => {
    const ask = () =>
      openedFile()
        .then((f) => {
          if (f) {
            setCurrent(f);
            setN((x) => x + 1);
          }
        })
        .catch((e) => ui.error(e));
    void ask();
    const back = () => document.visibilityState === "visible" && void ask();
    document.addEventListener("visibilitychange", back);
    return () => document.removeEventListener("visibilitychange", back);
  }, []);
  return { current, n, close: () => setCurrent(null) };
}

function Vaults() {
  const [view, setView] = useState<AppView | null>(null);
  const load = async () => {
    await api.vaultRestore().catch(() => null);
    setView(await api.appState());
  };
  useEffect(() => void load(), []);
  if (!view) return <div className="splash" />;
  if (!view.current) return <Welcome onDone={load} hasVaults={view.vaults.length > 0} />;
  return (
    <StoreProvider key={view.current} view={view}>
      <Shell onVaultsChanged={load} />
    </StoreProvider>
  );
}

function useTheme(theme: Theme, accent: Seed, textSize: number) {
  useEffect(() => {
    const q = matchMedia("(prefers-color-scheme: light)");
    const apply = () => applyTheme(accent, !(theme === "light" || (theme === "system" && q.matches)));
    apply();
    q.addEventListener("change", apply);
    return () => q.removeEventListener("change", apply);
  }, [theme, accent]);
  useEffect(() => {
    document.documentElement.style.setProperty("--text-size", `${textSize}px`);
  }, [textSize]);
}

/** Once a day, look for a newer release and offer it in a snackbar. */
function useUpdateNotice() {
  const s = useStore();
  const ui = useUI();
  useEffect(() => {
    // Google Play updates its own version.
    if (PLAY) return;
    const KEY = "emerald.updateChecked";
    // Not on the first day: someone who just installed doesn't need an update notice.
    const first = Number(localStorage.getItem("emerald.firstRun") ?? 0) || (localStorage.setItem("emerald.firstRun", String(Date.now())), Date.now());
    if (Date.now() - first < 86_400_000) return;
    if (Date.now() - Number(localStorage.getItem(KEY) ?? 0) < 86_400_000) return;
    const t = setTimeout(() => {
      api
        .updateCheck()
        .then((u) => {
          localStorage.setItem(KEY, String(Date.now()));
          if (u && !u.older) ui.toast(`Emerald ${u.version} is available`, { label: "View", run: () => s.setOverlay({ kind: "settings", section: "updates" }) });
        })
        .catch(() => undefined);
    }, 5_000);
    return () => clearTimeout(t);
  }, []);
}

function Shell({ onVaultsChanged }: { onVaultsChanged: () => void }) {
  const s = useStore();
  useTheme(s.settings.theme, s.settings.accent, s.settings.textSize);
  useUpdateNotice();
  useEdgeSwipe();
  // Tapping a #tag in a note (and the old search event) opens Search.
  useEffect(() => {
    const h = (e: Event) => s.browse("search", (e as CustomEvent<string>).detail ?? "");
    window.addEventListener("emerald:search", h);
    return () => window.removeEventListener("emerald:search", h);
  });
  // Switching or removing a vault re-runs the boot step so the whole state starts fresh.
  useEffect(() => {
    if (s.view.current !== s.vault || s.view.vaults.length === 0) onVaultsChanged();
  }, [s.view]);
  const o = s.overlay;
  return (
    <div className="shell">
      {s.open ? <NoteView /> : <HomeLevel />}
      {o?.kind === "browse" && <BrowsePage tab={o.tab} />}
      {o?.kind === "palette" && <Palette />}
      {o?.kind === "graph" && <Graph />}
      {o?.kind === "settings" && <Settings section={o.section} />}
      {o?.kind === "trash" && <Trash />}
      {o?.kind === "compare" && <Compare copy={o.copy} />}
      {o?.kind === "links" && <LinksSheet />}
      {o?.kind === "peek" && <Peek path={o.path} />}
    </div>
  );
}
