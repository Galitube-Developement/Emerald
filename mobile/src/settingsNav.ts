// The Settings pages and the groups they are listed under, like the desktop's Settings window.
export type Section = "sync" | "devices" | "vaults" | "updates" | "appearance" | "editor" | "gestures" | "about";

export const GROUPS: ReadonlyArray<readonly [string, readonly Section[]]> = [
  ["Sync", ["sync", "devices"]],
  ["General", ["vaults", "updates"]],
  ["Preferences", ["appearance", "editor", "gestures"]],
  ["About", ["about"]],
];

export const LABELS: Record<Section, string> = {
  sync: "Sync",
  devices: "Devices",
  vaults: "Vaults",
  updates: "Updates",
  appearance: "Appearance",
  editor: "Editor",
  gestures: "Gestures",
  about: "About",
};

/** The groups to list. Google Play delivers the Play version's updates, so it has no Updates page. */
export function groups(play: boolean): Array<[string, Section[]]> {
  return GROUPS.map(([name, ids]): [string, Section[]] => [name, ids.filter((id) => !(play && id === "updates"))]).filter(([, ids]) => ids.length > 0);
}
