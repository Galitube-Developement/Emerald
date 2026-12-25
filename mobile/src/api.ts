// Typed wrappers around the Rust commands in src-tauri/src/lib.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface VaultInfo {
  name: string;
  notes: number;
  server: string | null;
  serverVault: string | null;
}
export interface AppView {
  vaults: VaultInfo[];
  current: string | null;
  version: string;
  channel: Channel;
}
/** The Google Play version (`STORE=play` in build-apk.sh): Play delivers its updates, so
 *  Settings › Updates and the daily update check are left out. */
export const PLAY = import.meta.env.VITE_STORE === "play";
/** Which releases Settings › Updates offers. */
export type Channel = "Stable" | "Beta" | "Nightly";
/** A newer release found by the update check. */
export interface UpdateInfo {
  version: string;
  page: string;
  /** [version, Markdown notes], newest first. */
  changes: Array<[string, string]>;
  /** An older version: the newest of a channel just switched to. */
  older: boolean;
  /** Whether the release has an APK for this phone. */
  installable: boolean;
}
export interface FileInfo {
  path: string;
  modified: number;
  created: number;
  size: number;
}
export interface Tree {
  files: FileInfo[];
  dirs: string[];
}
export interface NoteMeta {
  path: string;
  title: string | null;
  tags: string[];
  links: string[];
}
export interface Backlink {
  from: string;
  context: string | null;
}
export interface Hit {
  path: string;
  snippet: string;
  start: number;
  end: number;
  line: number | null;
}
export interface TrashItem {
  file: string;
  path: string;
  when: string;
}
export interface Heading {
  level: number;
  text: string;
  line: number;
}
export interface SyncResult {
  vault: string;
  message: string;
  sent: number;
  received: number;
  conflicts: number;
  receivedFiles: string[];
  skipped: string[];
}
export interface SyncInfo {
  server: string;
  serverVault: string | null;
}

export const api = {
  appState: () => invoke<AppView>("app_state"),
  vaultRestore: () => invoke<string | null>("vault_restore"),
  vaultOpen: (name: string) => invoke<void>("vault_open", { name }),
  vaultCreate: (name: string, welcome: boolean) => invoke<void>("vault_create", { name, welcome }),
  vaultRemove: (name: string, del: boolean) => invoke<void>("vault_remove", { name, delete: del }),
  vaultFromServer: (server: string, token: string | null, vault: string | null) =>
    invoke<SyncResult>("vault_from_server", { server, token, vault }),

  tree: () => invoke<Tree>("tree"),
  read: (path: string) => invoke<string>("note_read", { path }),
  write: (path: string, text: string) => invoke<void>("note_write", { path, text }),
  exists: (path: string) => invoke<boolean>("note_exists", { path }),
  createNote: (folder: string) => invoke<string>("note_create", { folder }),
  createFolder: (path: string) => invoke<void>("folder_create", { path }),
  rename: (from: string, to: string) => invoke<void>("rename", { from, to }),
  duplicate: (path: string) => invoke<string>("duplicate", { path }),
  trash: (path: string) => invoke<string>("trash", { path }),
  trashList: () => invoke<TrashItem[]>("trash_list"),
  trashRestore: (file: string) => invoke<string>("trash_restore", { file }),
  trashDelete: (file: string) => invoke<void>("trash_delete", { file }),
  trashEmpty: () => invoke<void>("trash_empty"),
  index: () => invoke<NoteMeta[]>("index"),
  backlinks: (path: string) => invoke<Backlink[]>("backlinks", { path }),
  outline: (path: string) => invoke<Heading[]>("outline", { path }),
  resolve: (from: string, target: string) => invoke<string>("resolve", { from, target }),
  search: (query: string) => invoke<Hit[]>("search", { query }),
  daily: () => invoke<string>("daily"),
  conflictResolve: (copy: string, text: string) => invoke<string>("conflict_resolve", { copy, text }),

  syncInfo: () => invoke<SyncInfo | null>("sync_info"),
  syncNow: () => invoke<SyncResult | null>("sync_now"),
  syncPair: (server: string, code: string) => invoke<string[]>("sync_pair", { server, code }),
  syncTest: (server: string, token: string | null, vault: string | null) =>
    invoke<[string, string[]]>("sync_test", { server, token, vault }),
  syncConnect: (server: string, token: string | null, vault: string | null, create: boolean) =>
    invoke<SyncResult>("sync_connect", { server, token, vault, create }),
  syncDisconnect: () => invoke<void>("sync_disconnect"),
  syncIssueCode: () => invoke<string>("sync_issue_code"),
  syncPeople: () => invoke<People>("sync_people"),
  /** A one-time code for someone else that opens only these vaults ("" is the main vault). */
  syncIssueGuest: (name: string, vaults: string[]) => invoke<string>("sync_issue_guest", { name, vaults }),
  syncRemoveGuest: (id: string) => invoke<void>("sync_remove_guest", { id }),
  updateCheck: (switched = false) => invoke<UpdateInfo | null>("update_check", { switched }),
  updateChannel: (channel: Channel) => invoke<void>("update_channel", { channel }),
  /** "installing": Android's installer is open. "permission": allow Emerald to install apps first. */
  updateInstall: () => invoke<"installing" | "permission">("update_install"),
};

/** The server's vaults, and who has access to only some of them. */
export interface People {
  vaults: string[];
  guests: Array<{ id: string; name: string; vaults: string[] }>;
}

export function onSynced(cb: (r: SyncResult) => void): Promise<UnlistenFn> {
  return listen<SyncResult>("synced", (e) => cb(e.payload));
}
export function onSyncError(cb: (msg: string) => void): Promise<UnlistenFn> {
  return listen<string>("sync-error", (e) => cb(e.payload));
}

// ----------------------------------------------------------------- path helpers

/** `Projects/Plan.md` -> `Plan`. */
export const leaf = (p: string) => stem(p).split("/").pop() ?? p;
/** `Projects/Plan.md` -> `Projects/Plan`. */
export const stem = (p: string) => p.replace(/\.md$/, "");
/** `Projects/Plan.md` -> `Projects/`, or "". */
export const folderOf = (p: string) => {
  const i = p.replace(/\/$/, "").lastIndexOf("/");
  return i < 0 ? "" : p.slice(0, i + 1);
};
export const isNote = (p: string) => p.endsWith(".md");
/** `Notes/Idea-conflict-0123456789abcdef.md` -> `Notes/Idea.md`. */
export function conflictOriginal(p: string): string | null {
  const m = /^(.*)-conflict-[0-9a-f]{16}(\.[^./]+)$/i.exec(p);
  return m ? m[1] + m[2] : null;
}
/** The characters the server refuses in a name. */
export function badName(name: string): string | null {
  for (const part of name.split("/")) {
    if (!part.trim()) return "Enter a name";
    if (part.startsWith(".")) return "Names can't start with a dot";
    if (/[ .]$/.test(part)) return "Names can't end with a space or dot";
    if (/[<>:"\\|?*\u0000-\u001f]/.test(part)) return 'Names can\'t contain < > : " \\ | ? *';
  }
  return null;
}

/** Subsequence match score (higher is better), or null — the desktop palette's rule. */
export function fuzzy(hay: string, q: string): number | null {
  if (!q) return 0;
  const h = hay.toLowerCase();
  const n = q.toLowerCase();
  const i = h.indexOf(n);
  if (i >= 0) return 1000 - i - h.length;
  let pos = 0;
  let gaps = 0;
  for (const c of n) {
    const j = h.indexOf(c, pos);
    if (j < 0) return null;
    gaps += j - pos;
    pos = j + 1;
  }
  return 500 - gaps - h.length;
}

/** Whether this device can scan QR codes (the camera plugin exists only on phones). */
export const canScan = /Android|iPhone|iPad/i.test(navigator.userAgent);

/** Open the camera and return the text of the first QR code seen, or null when the
 *  person backs out. Throws when camera access is refused. */
export async function scanQr(): Promise<string | null> {
  const bs = await import("@tauri-apps/plugin-barcode-scanner");
  let state: string | null | undefined;
  try {
    state = await bs.checkPermissions();
    if (state !== "granted") state = await bs.requestPermissions();
  } catch {
    state = null;
  }
  if (state === null || state === undefined) throw new Error("The camera can't be opened on this device. Enter the address and code instead.");
  if (state !== "granted") throw new Error("Emerald needs the camera to scan the code. Allow it in Android's app settings, or enter the code instead.");
  try {
    // Windowed: the camera shows behind the app, which draws the scanner screen on top
    // (components/Scanner.tsx). The keyboard goes away first.
    (document.activeElement as HTMLElement | null)?.blur?.();
    const r = await bs.scan({ windowed: true, formats: [bs.Format.QRCode] });
    return r.content || null;
  } catch (e) {
    // cancelScan() makes the scan reject with "cancelled".
    if (/cancel/i.test(errText(e))) return null;
    throw e;
  }
}

/** Switch the flashlight of a running scan. `available` is false while the camera is still
 *  starting and on phones without a flash. */
export function torch(on: boolean): Promise<{ on: boolean; available: boolean }> {
  return invoke("torch", { on });
}

/** Close the camera view of a running scanQr(), which then returns null. The camera
 *  view has no close button of its own, so the Back button calls this. */
export async function cancelScan(): Promise<void> {
  const bs = await import("@tauri-apps/plugin-barcode-scanner");
  await bs.cancel().catch(() => undefined);
}

export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

/** A Markdown file another app asked Emerald to open (Android's "Open with"). It isn't in
 *  any vault: it is read from and saved back to that app's file. */
export interface OpenedFile {
  uri: string;
  name: string;
  text: string;
  /** False when the app that handed it over only allows reading. */
  writable: boolean;
}
/** The file waiting to be shown, once; null when there is none. */
export function openedFile(): Promise<OpenedFile | null> {
  return invoke("opened_file");
}
export function saveOpenedFile(uri: string, text: string): Promise<void> {
  return invoke("save_opened_file", { uri, text });
}
