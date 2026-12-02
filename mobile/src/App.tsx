import { useEffect, useState } from "react";
import { api, type AppView } from "./api";
import { Compare } from "./components/Compare";
import { Drawer } from "./components/Drawer";
import { Graph } from "./components/Graph";
import { LinksSheet, Peek } from "./components/LinksSheet";
import { NoteView } from "./components/NoteView";
import { Palette } from "./components/Palette";
import { Settings } from "./components/Settings";
import { Trash } from "./components/Trash";
import { Welcome } from "./components/Welcome";
import { StoreProvider, useStore, type Theme } from "./store";
import { UIProvider } from "./ui";

export function App() {
  return (
    <UIProvider>
      <Boot />
    </UIProvider>
  );
}

function Boot() {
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

function useTheme(theme: Theme, textSize: number) {
  useEffect(() => {
    const q = matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      const light = theme === "light" || (theme === "system" && q.matches);
      document.documentElement.dataset.theme = light ? "light" : "dark";
    };
    apply();
    q.addEventListener("change", apply);
    return () => q.removeEventListener("change", apply);
  }, [theme]);
  useEffect(() => {
    document.documentElement.style.setProperty("--text-size", `${textSize}px`);
  }, [textSize]);
}

function Shell({ onVaultsChanged }: { onVaultsChanged: () => void }) {
  const s = useStore();
  useTheme(s.settings.theme, s.settings.textSize);
  // Switching or removing a vault re-runs the boot step so the whole state starts fresh.
  useEffect(() => {
    if (s.view.current !== s.vault || s.view.vaults.length === 0) onVaultsChanged();
  }, [s.view]);
  const o = s.overlay;
  return (
    <div className="shell">
      <NoteView />
      <Drawer />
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
