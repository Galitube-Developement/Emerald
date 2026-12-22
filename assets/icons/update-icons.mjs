// Fetch the desktop client's icons from Lucide (https://lucide.dev, ISC license), the icon
// library Emerald uses on every platform. The Android app uses the same version through the
// lucide-react package, so both show the same icons.
//
//   node assets/icons/update-icons.mjs            # the version in mobile/package-lock.json
//   node assets/icons/update-icons.mjs 1.89.0     # a given version
//
// To add an icon, find it on lucide.dev, add a line below (Emerald's name: Lucide's name),
// run this script and add the name to `svg()` in src/bin/emerald.rs.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const icons = {
  side: "panel-left",
  more: "ellipsis",
  min: "minus",
  max: "square",
  split: "columns-2",
  panel: "panel-right",
  files: "files",
  search: "search",
  graph: "waypoints",
  today: "calendar",
  pal: "square-terminal",
  cmd: "square-terminal",
  sync: "refresh-cw",
  set: "settings",
  new: "square-pen",
  folder: "folder-plus",
  dir: "folder",
  vault: "vault",
  sort: "arrow-down-wide-narrow",
  collapse: "chevrons-down-up",
  close: "x",
  plus: "plus",
  chev: "chevron-right",
  back: "arrow-left",
  fwd: "arrow-right",
  theme: "sun-moon",
  keys: "keyboard",
  info: "info",
  system: "monitor-cog",
  update: "download",
  note: "file-text",
  plug: "puzzle",
  star: "star",
  starred: "star",
  slides: "presentation",
  read: "eye",
  copy: "copy",
  check: "check",
  heart: "heart",
  cloud: "cloud",
  edit: "pencil",
  history: "history",
  devices: "monitor-smartphone",
  template: "layout-template",
  lab: "flask-conical",
  tag: "tag",
};
// Drawn filled instead of as an outline.
const filled = new Set(["starred"]);

const here = dirname(fileURLToPath(import.meta.url));
const lock = JSON.parse(readFileSync(join(here, "../../mobile/package-lock.json"), "utf8"));
const version = process.argv[2] ?? lock.packages["node_modules/lucide-react"].version;

for (const [name, lucide] of Object.entries(icons)) {
  const res = await fetch(`https://unpkg.com/lucide-static@${version}/icons/${lucide}.svg`, { redirect: "follow" });
  if (!res.ok) throw new Error(`${lucide}: HTTP ${res.status}`);
  const body = (await res.text())
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<svg[^>]*>/, "")
    .replace(/<\/svg>\s*$/, "")
    .replace(/\s*\n\s*/g, "")
    .replaceAll("currentColor", "white")
    .trim();
  if (!body.startsWith("<")) throw new Error(`${lucide}: unexpected content`);
  // egui tints the icon, so it is drawn in white; currentColor would come out black.
  const fill = filled.has(name) ? "white" : "none";
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="${fill}" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${body}</svg>\n`;
  writeFileSync(join(here, `${name}.svg`), svg);
}
console.log(`Wrote ${Object.keys(icons).length} icons from Lucide ${version}.`);
