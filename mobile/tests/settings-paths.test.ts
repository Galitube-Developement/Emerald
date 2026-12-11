import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { join, relative } from "node:path";

// Every "Settings › ..." path in strings and docs must name a page that exists.
const ROOT = fileURLToPath(new URL("../..", import.meta.url));
const ALLOWED = [
  "Settings › Sync",
  "Settings › Sync › Pair with a code",
  "Settings › Sync › Scan QR code",
  "Settings › Devices",
  "Settings › Devices › Add another device",
  "Settings › Devices › This computer is the server",
  "Settings › Hosted Sync",
  "Settings › Vaults",
  "Settings › Vaults › Open from server",
  "Settings › Vaults › Import a folder",
  "Settings › System",
  "Settings › Updates",
  "Settings › Appearance",
  "Settings › Editor",
  "Settings › Shortcuts",
  "Settings › Gestures",
  "Settings › Core plugins",
  "Settings › Daily notes",
  "Settings › Templates",
  "Settings › Unique note",
  "Settings › File recovery",
  "Settings › About",
  "Settings › Apps", // Windows' own Settings, in SERVER_SETUP.md
];
const SKIP_DIRS = new Set(["node_modules", "target", ".git", ".superpowers", "dist", "build", "gen"]);
const EXTS = [".md", ".rs", ".ts", ".tsx"];

function* walk(dir: string): Generator<string> {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (SKIP_DIRS.has(e.name)) continue;
      if (relative(ROOT, p) === join("docs", "superpowers")) continue;
      yield* walk(p);
    } else if (EXTS.some((x) => e.name.endsWith(x))) yield p;
  }
}

test("every Settings › path names an existing page", () => {
  const bad: string[] = [];
  for (const file of walk(ROOT)) {
    const rel = relative(ROOT, file);
    if (file === fileURLToPath(import.meta.url)) continue; // this file quotes the paths
    let lines = readFileSync(file, "utf8").split("\n");
    if (rel === "CHANGELOG.md") {
      const i = lines.findIndex((l) => l.startsWith("## 2."));
      if (i >= 0) lines = lines.slice(0, i);
    }
    lines.forEach((line, n) => {
      let from = 0;
      for (;;) {
        const at = line.indexOf("Settings › ", from);
        if (at < 0) break;
        from = at + 1;
        const text = line.slice(at);
        const hit = ALLOWED.filter((a) => text.startsWith(a) && !/^\p{L}/u.test(text.slice(a.length))).sort(
          (a, b) => b.length - a.length,
        )[0];
        if (!hit) bad.push(`${rel}:${n + 1}: unknown page in "${text.slice(0, 50)}"`);
        else if (text.slice(hit.length).startsWith(" › ")) bad.push(`${rel}:${n + 1}: no such sub-page after "${hit}": "${text.slice(0, 60)}"`);
      }
    });
  }
  assert.deepEqual(bad, [], "Settings paths that don't exist:\n" + bad.join("\n"));
});
