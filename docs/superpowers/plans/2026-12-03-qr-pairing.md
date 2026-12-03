# QR Pairing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pair the Android app with a computer or server by scanning a QR code instead of typing.

**Architecture:** A pairing link `emerald://pair?server=…&code=…[&vault=…]` is built in the shared
`emerald` crate, rendered as a QR by the desktop app and `emerald-server --pair`, and read by the
phone, which redeems the code through the existing `sync_pair` command.

**Tech Stack:** Rust (egui desktop, axum server, `qrcode` crate), Tauri 2.12 + React (Android),
`tauri-plugin-barcode-scanner`.

**Spec:** `docs/superpowers/specs/2026-12-03-qr-pairing-design.md`

## Global Constraints

- The QR never contains the server token; only address, one-time code (10 min, single use) and optional vault.
- Link scheme exactly `emerald://pair`, query keys `server`, `code`, `vault`, values URL-encoded.
- Tauri stays on `~2.12` (Rust and npm); the scanner plugin version must build against it.
- Scanner is Android/iOS only; desktop/mock builds hide the Scan button.
- Changelog entries go under `## Unreleased` in `CHANGELOG.md`; work lands on `premade` (Nightly).

## Review Focus

- A vault name with spaces or `&` (`My Notes & Ideas`) round-trips through the link unchanged.
- Scanning an unrelated QR (a web shop URL without `code`) only fills the address and says no code was found.
- Built-in server with no LAN address: QR is not shown (a `127.0.0.1` link is useless to a phone); the text explains why.
- An expired or used code from a scanned QR shows the existing "wrong, used or expired" error, and the form keeps the address.
- The QR's `vault` is not on the server (renamed/deleted): fall back to the vault list instead of failing.

---

### Task 1: Pair link helpers and server terminal QR

**Files:**
- Modify: `src/lib.rs` (next to `normalize_pair_code`), `Cargo.toml` (add `qrcode = { version = "0.14", default-features = false }`, `url` if not already present via reqwest re-export), `src/bin/emerald-server.rs`

**Interfaces:**
- Produces: `pub struct PairLink { pub server: String, pub code: String, pub vault: Option<String> }`,
  `pub fn pair_link(server: &str, code: &str, vault: Option<&str>) -> String`,
  `pub fn parse_pair_link(s: &str) -> Option<PairLink>`,
  `pub fn qr_terminal(text: &str) -> String` (Unicode half-block rendering, dark-on-light quiet zone).

- [ ] **Step 1: Tests** `pair_link_round_trips` (server `http://192.168.1.20:7878`, code `K7QM-9XAT`, vault `My Notes & Ideas` → parse gives the same three values), `pair_link_without_vault` (`vault == None`, no `vault=` in the string), `parse_rejects_other_links` (`https://example.org`, `emerald://open?x=1`, `emerald://pair?server=x` without code → `None`).
- [ ] **Step 2:** `cargo test --locked --lib pair_link` fails (not defined).
- [ ] **Step 3:** Implement with `url::Url`/`form_urlencoded` (reqwest's `Url` re-export is fine).
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5:** `emerald-server --pair`: needs `--public-url <url>` optional arg; print the code as today, and when `--public-url` is given also print `qr_terminal(pair_link(public_url, code, None))` plus the link. Without it print a hint to pass `--public-url`. (The listen address is often `127.0.0.1` behind a proxy, so it cannot be guessed.)
- [ ] **Step 6:** Commit "Pairing links and a QR from emerald-server --pair".

### Task 2: Desktop QR in "Add another device" and phone shortcut

**Files:** Modify `src/bin/emerald.rs` (`issued_box` ~5785, `turn_on_host` ~5734, `host_section` ~5683)

**Interfaces:** Consumes `emerald::pair_link`. Produces `fn qr_texture(ctx: &egui::Context, text: &str) -> egui::TextureHandle` (cached by text in the app state field `qr: Option<(String, egui::TextureHandle)>`).

- [ ] **Step 1:** Test `qr_image_has_quiet_zone` for a pure helper `fn qr_pixels(text: &str) -> (usize, Vec<bool>)` (side length > 21, first row all light).
- [ ] **Step 2:** `issued_box` shows the QR (about 180 px, black on white regardless of theme) left of the Address/Code grid, encoding `pair_link(address, code, sync vault)`. Text: "Scan with Emerald on your phone, or enter:". If `address` still starts with `http://127.0.0.1` (no LAN), skip the QR and show "This computer isn't on a network, so other devices can't reach it."
- [ ] **Step 3:** After `turn_on_host` succeeds, call `self.issue_code()` so the QR appears straight away; the host intro text mentions the phone ("…your other devices, like your phone, on the same network").
- [ ] **Step 4:** `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings` clean; run the app, turn on the built-in server, check the QR shows and scans with a phone camera app into the expected link.
- [ ] **Step 5:** Commit "Desktop: QR code for adding a phone".

### Task 3: Phone scanner and automatic pairing

**Files:**
- Modify: `mobile/package.json` (`@tauri-apps/plugin-barcode-scanner`), `mobile/src-tauri/Cargo.toml` (mobile-only `tauri-plugin-barcode-scanner`), `mobile/src-tauri/src/lib.rs` (register plugin under the same `cfg` as haptics), `mobile/src-tauri/capabilities/mobile.json` (`barcode-scanner:allow-scan`, `allow-cancel`, `allow-check-permissions`, `allow-request-permissions`), `mobile/src/api.ts`, `mobile/src/components/SyncSetup.tsx`, `Welcome.tsx`, `Settings.tsx`.

**Interfaces:**
- Produces in `api.ts`: `parsePairLink(text: string): { server: string; code: string | null; vault: string | null } | null` (bare http(s) URL → code null), `scanQr(): Promise<string | null>` (null when cancelled or unavailable), `canScan: boolean` (true on Android/iOS, false in mock/desktop).
- `ConnectForm`'s `onReady(c, vaults, vault?: string)`; callers pick `vault` directly when `vaults.includes(vault)`, otherwise show `VaultChoice`.

- [ ] **Step 1:** Tests for `parsePairLink` mirroring Task 1 (round trip with `My Notes & Ideas`; plain `https://notes.example.org` → code null; `hello` → null). Run with `npx tsx` script or vitest-free `node --test` on a small `.test.ts` compiled by tsc — use whatever runs without adding a test framework; otherwise an assertion block in `mock.ts` dev mode.
- [ ] **Step 2:** Implement `parsePairLink` with `URL`/`URLSearchParams`.
- [ ] **Step 3:** `ConnectForm`: a tonal "Scan QR code" button (camera icon) above the fields when `canScan`. On a full link: set server/code, switch to code mode, pair immediately. On a bare URL: fill server, toast "No pairing code in that QR — enter it below". Unknown text: show error "That QR code isn't from Emerald".
- [ ] **Step 4:** Wire `vault` auto-pick in Welcome (download), Settings connect (line ~137, `connect(v,false)`) and Settings download (~269).
- [ ] **Step 5:** `npm run build` in `mobile/` (tsc + vite) passes; `cargo check` for `mobile/src-tauri` passes on the host target.
- [ ] **Step 6:** Commit "Android: scan a QR code to pair".

### Task 4: Release notes and push

- [ ] Add under `## Unreleased` in `CHANGELOG.md`: QR pairing on Android, QR in desktop Add another device, built-in server shows the QR right after turning on, `emerald-server --pair --public-url`.
- [ ] Update `SERVER_SETUP.md` `--pair` section and `mobile/README.md` for the scanner.
- [ ] Full `cargo test --locked`, clippy, `npm run build`; commit; push to `premade` after the user's go-ahead; update the memory vault's Current-State.
