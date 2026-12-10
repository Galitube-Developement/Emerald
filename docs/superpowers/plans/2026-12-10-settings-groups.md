# Settings in groups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Sort Settings into named groups (SYNC, GENERAL, PREFERENCES, PLUGINS, ABOUT) on desktop and Android, with each setting in exactly one place, and ship it as 2.4.2.

**Architecture:** Desktop: the `Section` enum and the group layout move into a small module with unit tests; `settings_window` draws group headings and dispatches to one function per page. Pages are split out of today's functions (Devices from Sync, Editor from Appearance, one page per plugin with options). Android: the same groups as a pure TypeScript module with a Node test; `Settings.tsx` renders them. A Node test checks every "Settings › …" path in the repo against the new pages.

**Tech Stack:** Rust 2021 + egui (desktop, `src/bin/emerald.rs`), React + TypeScript + Tauri (Android, `mobile/`), Node's built-in test runner.

**Spec:** `docs/superpowers/specs/2026-12-10-settings-groups-design.md`

## Global Constraints

- No new settings or features; only moving, splitting and renaming. Stored prefs keep their fields (2.4.1 settings files load unchanged).
- Labels everywhere: "New vault…", "Import a folder…", "Open from server…", "Open a folder…".
- Group headings, desktop: `SYNC`, `GENERAL`, `PREFERENCES`, `PLUGINS`, `ABOUT` (10.5 px, muted, as the current "SETTINGS" label). Android: "Sync", "General", "Preferences", "About" in the primary colour.
- Android shows no Hosted Sync, System, Shortcuts or plugin pages; Updates is hidden when `PLAY` is true.
- Plugin option pages are listed only while their plugin is on.
- Voice of all copy: the current one (plain, second person, short sentences).
- Release: CHANGELOG `## 2.4.2` section in the version-bump commit; `Cargo.toml` version `2.4.2`.

## Review Focus

- A page whose plugin is turned off while that page is open: the window falls back to Core plugins, it does not show an empty page or panic. (Task 1 test `page_falls_back_when_plugin_off`, Task 2 wiring.)
- Old entry points: command-palette ids `settings`, `plugins`, `vaults`, `system`, `updates`, `shortcuts`, `appearance`, the `emerald://pair` link, the status-bar sync button and toasts open the right new page. (Task 1 test `old_ids_map_to_pages`.)
- Sync plugin off: Sync and Devices show the "Sync is off" toggle; the status-bar "Sync off" click opens Sync, not Plugins. (Task 3.)
- Every "Settings › …" path in app strings and docs names a page that exists. (Task 7 test.)
- Android opened with `section: "sync"` from `store.tsx` (first-start pairing) and from the update toast (`section: "updates"`) still lands on those pages; a removed id never leaves the screen blank. (Task 6 test `every overlay section is a page`.)

---

### Task 1: Desktop navigation model

**Files:**
- Create: `src/bin/emerald/settings_nav.rs`
- Modify: `src/bin/emerald.rs` (remove `enum Section` at :1862-1873, add `mod settings_nav; use settings_nav::Section;` beside the other `mod` lines)

**Interfaces:**
- Produces:
  - `pub enum Section { Sync, Devices, Hosted, Vaults, System, Updates, Appearance, Editor, Shortcuts, Plugins, DailyNotes, Templates, UniqueNote, FileRecovery, About }` with `#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]`, default `Sync`.
  - `pub const GROUPS: [(&str, &[Section]); 5]` in the order of the spec's structure.
  - `impl Section { pub fn label(self) -> &'static str; pub fn icon(self) -> &'static str; pub fn title_desc(self) -> (&'static str, &'static str); pub fn plugin(self) -> Option<Plugin>; pub fn from_id(id: &str) -> Option<Section>; }`
  - `pub fn visible(s: Section, on: impl Fn(Plugin) -> bool) -> bool` (false for a plugin page whose plugin is off)
  - `pub fn shown(s: Section, on: impl Fn(Plugin) -> bool) -> Section` (returns `Plugins` when `visible` is false, else `s`)

- [ ] **Step 1: Write the failing tests** in `settings_nav.rs` under `#[cfg(test)]`:
  - `every_section_once`: flattening `GROUPS` gives each of the 15 variants exactly once.
  - `group_names`: `GROUPS.map(|g| g.0) == ["SYNC","GENERAL","PREFERENCES","PLUGINS","ABOUT"]`.
  - `plugin_pages`: `DailyNotes.plugin()==Some(Plugin::DailyNotes)`, same for Templates, UniqueNote, FileRecovery; every other variant `None`; and `p.has_options()` is true exactly for the plugins some section maps to.
  - `page_falls_back_when_plugin_off`: `shown(Section::Templates, |_| false) == Section::Plugins`; `shown(Section::Templates, |_| true) == Section::Templates`; `shown(Section::Sync, |_| false) == Section::Sync`.
  - `old_ids_map_to_pages`: `from_id("settings")==Some(Sync)`, `"plugins"→Plugins`, `"vaults"→Vaults`, `"system"→System`, `"updates"→Updates`, `"shortcuts"→Shortcuts`, `"appearance"→Appearance`, `"devices"→Devices`, `"editor"→Editor`, `"nonsense"→None`.
  - Labels: Sync "Sync", Devices "Devices", Hosted "Hosted Sync", Vaults "Vaults", System "System", Updates "Updates", Appearance "Appearance", Editor "Editor", Shortcuts "Shortcuts", Plugins "Core plugins", DailyNotes "Daily notes", Templates "Templates", UniqueNote "Unique note", FileRecovery "File recovery", About "About".

- [ ] **Step 2: Run them and confirm they fail** — `cargo test --bin emerald settings_nav` → FAIL (module doesn't exist).

- [ ] **Step 3: Implement the module.** Titles and descriptions: keep today's text for existing pages (`settings_window` :5731-5741); new ones: Sync "This vault's connection to an Emerald server.", Devices "Connect a phone or another computer, or let this computer be the server.", Appearance "How Emerald looks.", Editor "How writing and reading notes behaves.", plugin pages "Options of the <name> plugin." (UniqueNote title "Unique note creator"). Icons: Sync `sync`, Devices `devices` (new SVG, see Task 3), Hosted `heart`, Vaults `folder`, System `system`, Updates `update`, Appearance `theme`, Editor `edit` (new SVG), Shortcuts `keys`, Plugins `plug`, DailyNotes `today`, Templates `files`, UniqueNote `note`, FileRecovery `history` (new SVG), About `info`. The scroll-area id salt `section as u8` keeps working because the enum stays field-less.

- [ ] **Step 4: Run them and confirm they pass** — `cargo test --bin emerald settings_nav` → 6 passed.

- [ ] **Step 5: Commit** — `git commit -m "Settings: grouped navigation model"`

### Task 2: Grouped Settings window, Editor page

**Files:**
- Modify: `src/bin/emerald.rs` `settings_window` (:5677-5866), command palette ids (:5292-5350, :5390-5405)
- Create: `assets/icons/edit.svg`, `assets/icons/history.svg`, `assets/icons/devices.svg` (24×24, `stroke="white"`, width 2, round caps, like the others) and add `"edit" => ico!("edit")`, `"history" => ico!("history")`, `"devices" => ico!("devices")` to `fn svg` (:277)

**Interfaces:**
- Consumes: Task 1 `GROUPS`, `Section::{label, icon, title_desc}`, `visible`, `shown`.
- Produces: `fn editor_section(&mut self, ui: &mut egui::Ui)`; `fn appearance_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context)` (today's inline Appearance block, minus the three rows that move).

- [ ] **Step 1:** Replace the nav loop with one over `GROUPS`: a heading per group (the "SETTINGS" label style, 12 px space above every group but the first), then the group's sections filtered by `visible`. Plugin pages draw indented 12 px with 26 px rows; others keep 28 px. Before drawing, `section = shown(section, |p| self.on(p))`.
- [ ] **Step 2:** Move "Readable line length", "Preview beside the editor", "Highlight Markdown" into `editor_section`; Appearance keeps Theme, Colour, Text size.
- [ ] **Step 3:** Title/description from `title_desc`; dispatch every variant (`Devices`, plugin pages and `Editor` call the functions from Tasks 3-4).
- [ ] **Step 4:** Palette: map ids through `Section::from_id`; add entries "Devices (add a phone or computer)" → `devices` and "Editor settings" → `editor`.
- [ ] **Step 5: Verify** — `cargo build` succeeds; `cargo test --bin emerald` passes; run the app, open Settings: five groups, Editor holds the three toggles, Appearance three rows.
- [ ] **Step 6: Commit** — `git commit -m "Settings: groups in the sidebar, Editor page"`

### Task 3: Sync and Devices pages

**Files:**
- Modify: `src/bin/emerald.rs` `sync_section` (:6102-6330), `host_section` (:5912), status bar sync click (:4447-4470), `hosted_section` buttons (:2751-2830), link handler (:2776-2815)

**Interfaces:**
- Produces: `fn devices_section(&mut self, ui: &mut egui::Ui, result: &mut Result<()>)`; `fn sync_off_banner(&mut self, ui: &mut egui::Ui) -> bool` (draws the banner and returns true when the Sync plugin is off).

- [ ] **Step 1:** `sync_off_banner`: when `!self.on(Plugin::Sync)`, a framed row "Sync is off" / "Turn the Sync plugin on to connect this vault." with a `toggle` that calls `set_plugin(Plugin::Sync, true)`; `sync_section` and `devices_section` return right after it.
- [ ] **Step 2:** Move "Add another device…" and `issued_box` out of the connected branch of `sync_section` into `devices_section` under a "Add another device" heading, followed by a "This computer is the server" heading and `host_section`. Everything `host_section` shows today (folder picker, toggle, serving card, its own Add another device) moves with it unchanged.
- [ ] **Step 3:** In `sync_section` drop segment 2 ("This computer is the server") from the mode picker; a `sync_mode` of 2 loaded from state is treated as 0. Below the connected card add a muted line "To connect a phone or another computer, open Devices." whose "Devices" sets `self.settings = Some(Section::Devices)`.
- [ ] **Step 4:** Status bar: "Sync off" now opens `Section::Sync` (the banner turns it on). Hosted Sync "I already rented one" keeps opening Sync.
- [ ] **Step 5: Verify** — `cargo build`; in the app: Sync shows no host tab and the Devices link; Devices shows code + QR and the host toggle; with the Sync plugin off both pages show the banner and turning it on brings the page back.
- [ ] **Step 6: Commit** — `git commit -m "Settings: Devices page for pairing and the built-in server"`

### Task 4: Core plugins and plugin pages

**Files:**
- Modify: `src/bin/emerald.rs` `plugins_section` (:7267-7310), remove `plugin_open` (field :2268 area and its init)

**Interfaces:**
- Consumes: `Section::plugin`, `plugin_options(&mut self, ui, pl)` (unchanged).
- Produces: `fn plugin_page(&mut self, ui: &mut egui::Ui, s: Section)` → `plugin_options(ui, s.plugin().unwrap())`.

- [ ] **Step 1:** In the plugin list, the gear button (still disabled while the plugin is off) sets `self.settings = Some(<that plugin's Section>)` instead of expanding options inline. Delete the inline frame and `plugin_open`.
- [ ] **Step 2:** Dispatch the four plugin sections to `plugin_page`.
- [ ] **Step 3:** Update in-app hints: "Settings › Plugins › Daily notes" → "Settings › Daily notes"; "Turn on the Templates plugin in Settings › Plugins…" → "…in Settings › Core plugins…"; "choose another folder in Settings › Plugins" → "…in Settings › Templates".
- [ ] **Step 4: Verify** — `cargo build`; in the app: turning Unique note creator on adds its page to the sidebar; turning it off while on that page shows Core plugins.
- [ ] **Step 5: Commit** — `git commit -m "Settings: a page per plugin with options"`

### Task 5: One vault manager

**Files:**
- Modify: `src/bin/emerald.rs` `vaults_section` (:7625-7680), `vault_window` (:6612-6720), sidebar vault menu (:4395-4420)

**Interfaces:**
- Consumes: `start_setup(SetupKind)`, `ask_remove_vault`, `shell::open_window(path, true)`, `self.vault_win`.

- [ ] **Step 1:** Sidebar menu: "All vaults, new vault, import…" becomes "Manage vaults…" and sets `self.settings = Some(Section::Vaults)`.
- [ ] **Step 2:** `vaults_section`: "This vault" shows one sync line ("Synced with "X" on S" / "Not synced") with a "Sync settings" link to `Section::Sync`; buttons Reveal in file manager, Trash…, Remove or delete…. "Add a vault": New vault…, Import a folder…, Open from server…, Open a folder… (the last sets `self.vault_win = Some(String::new())`). Vault card context menu gains "Open in new window" before "Remove or delete…".
- [ ] **Step 3:** `vault_window`: remove its New / "Use a folder I have…" / "Get one from my server…" row; title "Open a folder" when not `vault_win_new`. It stays the picker for "Open a vault in a new window…" and for opening any folder.
- [ ] **Step 4: Verify** — `cargo build`; sidebar "Manage vaults…" opens Settings › Vaults; each Add button opens its setup window; "Open a vault in a new window…" still works.
- [ ] **Step 5: Commit** — `git commit -m "Settings: Vaults is the one place to manage vaults"`

### Task 6: Android Settings in groups

**Files:**
- Create: `mobile/src/settingsNav.ts`, `mobile/tests/settingsNav.test.ts`
- Modify: `mobile/src/components/Settings.tsx`, `mobile/src/store.tsx:29`, `mobile/src/components/Palette.tsx:31-40`, `mobile/src/components/Browse.tsx:311-314`, `mobile/src/icons.tsx`

**Interfaces:**
- Produces (`settingsNav.ts`, no imports):
  - `export type Section = "sync" | "devices" | "vaults" | "updates" | "appearance" | "editor" | "gestures" | "about";`
  - `export const GROUPS: ReadonlyArray<readonly [string, readonly Section[]]>` = Sync [sync, devices], General [vaults, updates], Preferences [appearance, editor, gestures], About [about].
  - `export function groups(play: boolean): Array<[string, Section[]]>` (drops `updates` when `play`).
  - `export const LABELS: Record<Section, string>`.

- [ ] **Step 1: Write the failing tests** in `settingsNav.test.ts`: `every section once` (flattened GROUPS has 8 unique ids); `play hides updates` (`groups(true)` has no "updates", `groups(false)` has it); `group names` (["Sync","General","Preferences","About"]); `every overlay section is a page` ("sync", "appearance", "vaults", "updates", "about" — the ids `store.tsx`, `App.tsx` and `Palette.tsx` open today — are all in GROUPS).
- [ ] **Step 2: Run and confirm failure** — `cd mobile && node --experimental-strip-types --test tests/` → settingsNav tests FAIL (module missing).
- [ ] **Step 3: Implement `settingsNav.ts`;** `store.tsx` overlay type uses its `Section`.
- [ ] **Step 4:** `Settings.tsx`: render `groups(PLAY)` as `<h4 className="settings-group">` headings (primary colour, 12 px, 600) above the rows; each row shows a one-line hint under its label as in the prototype. New `DevicesSection` holds "Add another device" (moved from `SyncSection`); `SyncSection` ends with "To connect another device, open Devices." linking there. `EditorSection` holds "Readable line length" and "Monospace editor" (moved from Appearance). `GesturesSection` holds the gestures list (moved from About).
- [ ] **Step 5:** Palette "Sync settings" stays; add "Devices" → `{kind:"settings", section:"devices"}`. More-tab "Settings" hint: "Sync, vaults, appearance". Add `devices`, `edit`, `hand` icons to `icons.tsx`.
- [ ] **Step 6: Run** — `node --experimental-strip-types --test tests/` → all pass; `npm run build` passes; `npm run dev:mock` shows the grouped list.
- [ ] **Step 7: Commit** — `git commit -m "Android: Settings in groups, Devices and Editor pages"`

### Task 7: Every "Settings ›" path points somewhere real

**Files:**
- Create: `mobile/tests/settings-paths.test.ts`
- Modify: every file it reports (expected: `README.md`, `AGENTS.md`, `SERVER_SETUP.md`, `mobile/README.md`, `mobile/play/*.md`, `integrations/paymenter/README.md`, strings in `src/bin/emerald.rs`, `src/bin/emerald-server.rs`, `src/sync.rs`, `src/bin/emerald/instance.rs`, `mobile/src/**`), `CHANGELOG.md`

- [ ] **Step 1: Write the test.** Read every `.md`, `.rs`, `.ts`, `.tsx` under the repo root (skip `node_modules`, `target`, `docs/superpowers`, and in `CHANGELOG.md` everything from the first `## 2.` heading on). For each occurrence of `Settings › `, find the longest entry of `ALLOWED` the text starts with; fail with file:line if there is none, or if that entry is followed by ` › `. `ALLOWED`: `Settings › Sync`, `Settings › Sync › Pair with a code`, `Settings › Sync › Scan QR code`, `Settings › Devices`, `Settings › Devices › Add another device`, `Settings › Devices › This computer is the server`, `Settings › Hosted Sync`, `Settings › Vaults`, `Settings › Vaults › Open from server`, `Settings › Vaults › Import a folder`, `Settings › System`, `Settings › Updates`, `Settings › Appearance`, `Settings › Editor`, `Settings › Shortcuts`, `Settings › Gestures`, `Settings › Core plugins`, `Settings › Daily notes`, `Settings › Templates`, `Settings › Unique note`, `Settings › File recovery`, `Settings › About`, `Settings › Apps` (Windows, in SERVER_SETUP.md).
- [ ] **Step 2: Run and confirm failure** — `node --experimental-strip-types --test tests/settings-paths.test.ts` → FAIL listing "Settings › Sync › Add another device", "Settings › Sync › This computer is the server", "Settings › Plugins".
- [ ] **Step 3:** Fix each reported line (Add another device and This computer is the server → under Devices; Plugins → Core plugins or the plugin's page). Add to `CHANGELOG.md` under `## Unreleased`: "Settings are sorted into groups: Sync, General, Preferences, Plugins and About. Pairing a phone and **This computer is the server** are under **Settings › Devices**, editor options under **Settings › Editor**, and each plugin with options has its own page." and "Android: Settings are grouped the same way, with new **Devices** and **Editor** pages."
- [ ] **Step 4: Run** — the test passes; `cargo build` passes.
- [ ] **Step 5: Commit** — `git commit -m "Point every Settings path at the new pages"`

### Task 8: Nightly, PR and 2.4.2

- [ ] **Step 1:** Push branch `settings-groups`; open a PR to `main` (body: the spec link, the prototype link, the page moves, how it was verified).
- [ ] **Step 2:** Push the same commits to `premade` so the Nightly workflow builds desktop packages. Confirm the `packages.yml` run succeeds; the user tries the Nightly build.
- [ ] **Step 3 (after the user confirms the Nightly):** On the branch, rename `## Unreleased` to `## 2.4.2`, set `Cargo.toml` `version = "2.4.2"` (and `Cargo.lock`'s emerald entry), commit "Release 2.4.2", merge the PR into `main`. Confirm the Stable release run publishes 2.4.2 with the changelog section.
