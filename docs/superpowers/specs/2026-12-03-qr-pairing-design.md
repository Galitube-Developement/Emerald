# QR pairing for the Android app (design, 2026-12-03)

## Intent
Setting up the phone should not need typing. The computer shows a QR code; the phone
scans it and is connected. Syncing phone and computer on the same network without a
separate server should be one button away.

## Goals / non-goals
- Goal: scan a QR on first setup and when adding a server on the phone.
- Goal: one-click "sync with a phone on this network" on the desktop (computer hosts).
- Non-goal: the phone acting as a server (decided: the computer hosts).
- Non-goal: new conflict handling; three-way merge and the Compare screens stay as they are.
- Anti-goal: a QR that leaks the long-lived server token.

## Approaches
1. **QR with address + one-time pairing code (picked).** Reuses `POST /pair` and
   `/pair/redeem`; a photographed QR is useless after 10 minutes or one use.
2. QR with address + token: no server round trip, but the token is permanent and grants
   every vault. Rejected for that reason.
3. Show only the address and have the user type it: still typing. Rejected.

## Design
- Link format: `emerald://pair?server=<url>&code=<code>[&vault=<name>]`, query values
  URL-encoded. The scanner also accepts a bare `http(s)://` address (fills the address only).
- Rust: `emerald::pair_link(server, code, vault)` and `emerald::parse_pair_link`, unit-tested.
- Desktop: Settings › Sync › Add another device shows the QR (crate `qrcode`) next to the
  code. With no server set up, a "Sync with a phone on this network" action turns on the
  built-in server and shows the QR with this computer's LAN address.
- `emerald-server --pair` prints the QR in the terminal (Unicode half blocks).
- Phone: "Scan QR code" in the connect form (first start and Settings › Sync) using
  `tauri-plugin-barcode-scanner`. A full link pairs immediately and, with `vault`, picks
  that vault without asking; otherwise the vault list follows as today.
- Release: `## Unreleased` in CHANGELOG.md, pushed to `premade` for the next Nightly.

## Left to the builder
QR sizing/colours in the UI, exact copy, error messages for unreadable codes.
