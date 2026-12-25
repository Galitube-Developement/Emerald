// An in-memory stand-in for the Rust side, for working on the interface in a plain browser:
// `npm run dev:mock`, then open http://localhost:1420. Never part of the app build.
import { mockIPC } from "@tauri-apps/api/mocks";
/** The ?openfile sample file is handed over once, like Android does. */
let openedShown = false;

const files = new Map<string, { text: string; modified: number }>();
const now = Date.now();
const seed: Record<string, string> = {
  "Welcome.md": "# Welcome to Emerald\n\nSwipe in from the left edge for your notes. Link notes with [[Projects/Roadmap|the roadmap]] and tag them #idea.\n\n- [x] Install the app\n- [ ] Pair with the server\n- [ ] Write something\n",
  "Projects/Roadmap.md": "# Roadmap\n\n## Goals\n\nShip the **Android** app. See [[Ideas]] and [[Daily/2026-12-01]].\n\n#work #mobile\n",
  "Projects/Ideas.md": "# Ideas\n\n- Graph gestures\n- Widgets #idea\n",
  "Daily/2026-12-01.md": "# Monday\n\n- Worked on [[Roadmap]] all day\n",
  "Reading/Deep Work.md": "# Deep Work\n\n> Focus is a skill.\n\n```rust\nfn main() {}\n```\n",
};
Object.entries(seed).forEach(([k, v], i) => files.set(k, { text: v, modified: now - i * 3600_000 }));
const trashed = new Map<string, { path: string; text: string; modified: number }>();
const dirs = new Set(["Projects/", "Daily/", "Reading/", "Archive/"]);

const tags = (t: string) => [...new Set([...t.matchAll(/(?:^|\s)#([\p{L}\p{N}_/-]*\p{L}[\p{L}\p{N}_/-]*)/gu)].map((m) => "#" + m[1].toLowerCase()))];
const resolve = (from: string, target: string) => {
  const name = target.split("#")[0].trim().replace(/\.md$/, "") + ".md";
  const near = from.slice(0, from.lastIndexOf("/") + 1) + name;
  if (files.has(near)) return near;
  if (files.has(name)) return name;
  return [...files.keys()].find((k) => k.toLowerCase().endsWith("/" + name.toLowerCase())) ?? name;
};
const links = (from: string, t: string) => [...new Set([...t.matchAll(/\[\[([^\]|#\n]+)/g)].map((m) => resolve(from, m[1])))];

export function installMock() {
  // ?fresh starts without a vault, to see the first-start screen.
  let fresh = new URLSearchParams(location.search).has("fresh");
  let synced = !fresh;
  let guests = [{ id: "1", name: "Anna", vaults: ["Team"] }];
  let cancelScan = () => {};
  let channel = "Nightly";
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, string>;
    switch (cmd) {
      case "app_state":
        if (fresh) return { vaults: [], current: null, version: "2.4.0-nightly.37", channel };
        return { vaults: [{ name: "Notes", notes: files.size, server: synced ? "https://notes.example.org" : null, serverVault: "Notes" }], current: "Notes", version: "2.4.0-nightly.37", channel };
      case "update_check":
        return {
          version: "2.4.0-nightly.38",
          page: "https://github.com/Galitube-Developement/Emerald/releases",
          changes: [["2.4.0-nightly.38", "- The search field appears when you tap **Search**\n- In-app updates on Android"]],
          older: false,
          installable: true,
        };
      case "update_channel":
        channel = (args as { channel: string }).channel;
        return null;
      case "update_install":
        return new Promise((r) => setTimeout(() => r("installing"), 1200));
      case "vault_restore":
        return fresh ? null : "Notes";
      case "vault_create":
      case "vault_from_server":
        fresh = false;
        return cmd === "vault_create" ? null : { vault: "Notes", message: "Downloaded 5 notes" };
      case "sync_pair":
        return new Promise((r, e) => setTimeout(() => (a.code.replace(/[^a-z0-9]/gi, "").length === 8 ? r(["Notes", "Work"]) : e("That pairing code isn't valid or has expired")), 600));
      case "tree":
        return {
          files: [...files.entries()].map(([path, f]) => ({ path, modified: f.modified, created: f.modified, size: f.text.length })),
          dirs: [...dirs],
        };
      case "index":
        return [...files.entries()].map(([path, f]) => ({ path, title: null, tags: tags(f.text), links: links(path, f.text) }));
      case "note_read":
        return files.get(a.path)?.text ?? "";
      case "note_write":
        files.set(a.path, { text: a.text, modified: Date.now() });
        return null;
      case "note_exists":
        return files.has(a.path);
      case "note_create": {
        let n = `${a.folder}Untitled.md`;
        for (let i = 2; files.has(n); i++) n = `${a.folder}Untitled ${i}.md`;
        files.set(n, { text: "", modified: Date.now() });
        return n;
      }
      case "rename": {
        const f = files.get(a.from);
        if (f) {
          files.delete(a.from);
          files.set(a.to, f);
        }
        return null;
      }
      case "trash": {
        const file = "20261202-120000-" + a.path.replace(/\//g, "__");
        const f = files.get(a.path);
        if (f) trashed.set(file, { path: a.path, ...f });
        files.delete(a.path);
        return file;
      }
      case "trash_list":
        return [...trashed.entries()].map(([file, t]) => ({ file, path: t.path, when: "just now" }));
      case "trash_restore": {
        const t = trashed.get(a.file);
        trashed.delete(a.file);
        if (t) files.set(t.path, { text: t.text, modified: t.modified });
        return t?.path ?? "";
      }
      case "backlinks":
        return [...files.entries()].filter(([p, f]) => p !== a.path && links(p, f.text).includes(a.path)).map(([from]) => ({ from, context: "Worked on the roadmap all day" }));
      case "outline":
        return (files.get(a.path)?.text ?? "").split("\n").flatMap((l, line) => (/^#{1,6} /.test(l) ? [{ level: l.indexOf(" "), text: l.replace(/^#+ /, ""), line }] : []));
      case "resolve":
        return resolve(a.from, a.target);
      case "search":
        return [...files.entries()]
          .filter(([p, f]) => (p + f.text).toLowerCase().includes(a.query.toLowerCase()))
          .map(([path, f]) => {
            const line = f.text.split("\n").findIndex((l) => l.toLowerCase().includes(a.query.toLowerCase()));
            const s = line >= 0 ? f.text.split("\n")[line] : "";
            const i = s.toLowerCase().indexOf(a.query.toLowerCase());
            return { path, snippet: s, start: Math.max(0, i), end: Math.max(0, i) + a.query.length, line: line >= 0 ? line : null };
          });
      case "daily":
        files.set("Daily/2026-12-02.md", files.get("Daily/2026-12-02.md") ?? { text: "# Wednesday, December 2, 2026\n\n", modified: Date.now() });
        return "Daily/2026-12-02.md";
      case "sync_info":
        return synced ? { server: "https://notes.example.org", serverVault: "Notes" } : null;
      case "sync_now":
        return synced ? { vault: "Notes", message: "Up to date", sent: 0, received: 0, conflicts: 0, receivedFiles: [], skipped: [] } : null;
      case "sync_connect":
        synced = true;
        return { vault: "Notes", message: "Connected. 5 notes uploaded", sent: 5, received: 0, conflicts: 0, receivedFiles: [], skipped: [] };
      case "sync_disconnect":
        synced = false;
        return null;
      case "sync_issue_code":
      case "sync_issue_guest":
        console.log("pairing code for", args);
        return "K7QM-9XAT";
      case "sync_people":
        return { vaults: ["Notes", "Team"], guests: guests };
      case "sync_remove_guest":
        guests = guests.filter((g) => g.id !== a.id);
        return null;
      case "plugin:event|listen":
        return 1;
      // Scanning a QR code from a computer's Settings › Devices › Add another device.
      case "plugin:barcode-scanner|check_permissions":
      case "plugin:barcode-scanner|request_permissions":
        return { camera: "granted" };
      case "plugin:barcode-scanner|scan":
        // Finds a code after 3 s, unless Back cancels the scan first.
        return new Promise((resolve, reject) => {
          const t = setTimeout(() => resolve({ content: "emerald://pair?server=http%3A%2F%2F192.168.1.20%3A7878&code=K7QM-9XAT&vault=Work", format: "QR_CODE" }), 3000);
          cancelScan = () => (clearTimeout(t), reject("cancelled"));
        });
      // A file "opened from another app": add ?openfile to the dev server's address.
      case "opened_file":
        if (!location.search.includes("openfile") || openedShown) return null;
        openedShown = true;
        return { uri: "content://downloads/1", name: "Shopping list.md", text: "# Shopping list\n\nFrom the *Files* app.\n\n- [ ] Milk\n- [x] Bread\n\nSee [[Recipes]].\n", writable: true };
      case "save_opened_file":
        console.log("saved opened file", args);
        return null;
      case "torch":
        return { on: !!(args as { on?: boolean }).on, available: true };
      case "plugin:barcode-scanner|cancel":
        cancelScan();
        return null;
      default:
        return null;
    }
  });
}
