# Emerald for Android (preview)

The Android app for Emerald, built with [Tauri 2](https://tauri.app): a React + TypeScript
interface (`src/`) on top of a Rust core (`src-tauri/`) that reuses the desktop client's
sync engine (`emerald::sync`) unchanged. Vaults are plain Markdown folders in the app's
private storage and sync with any Emerald Server.

## Features

- Bottom navigation: Home (recent notes), Notes (file tree, with the Trash at the end), Search, More (graph, commands, vaults, sync, settings); Back in a note returns along the links you followed, then home
- Vaults: start writing, create empty vaults, open a vault from your server, switch and remove vaults
- Files tree with folders, sorting (name, last edited, created) and folding
- Live-preview editor: Markdown shows only on the line you're editing; `[[links]]`, `#tags` and checkboxes stay tappable; an "Open …" chip when the cursor is in a link
- Formatting bar above the keyboard with Undo and Redo (long-press a button for its name), lists that continue on Enter, `[[` note suggestions, outgoing-link chips
- Search (paths, text, `#tags`), command palette (notes, text, theme, text size, Sync now, Trash), daily notes (`Daily/YYYY-MM-DD.md`)
- Links, backlinks with context, and outline in a bottom sheet
- Graph view with folder colours and a "This note" local graph
- Trash in the vault's `.trash` folder (same layout as the desktop, so either can restore)
- Sync: scan the QR code from a computer's Settings › Devices › Add another device, pair with a one-time code or address + token, named or main server vault, live updates
- In-app updates: Settings › Updates checks GitHub releases (Stable, Beta or Nightly), verifies the APK against the release's SHA256SUMS and opens Android's installer
  (Emerald Server 2.2+), "Add another device" codes, and part-by-part conflict Compare
- Material Design 3: colour roles from one seed colour (six accents to pick), M3 components (navigation bar, FAB, bottom sheets, dialogs, snackbars, switches, segmented buttons, ripples), light, dark or system theme, text size, readable line length, monospace editor

## Gestures

| Gesture | Action |
| --- | --- |
| Swipe in from the left edge | Open your notes |
| Swipe a note or folder to the left | Move it to the Trash, with Undo |
| Long-press a note or folder | Rename, move, duplicate, copy link, new note here… |
| Pull down on the note list | Sync now |
| Swipe sideways on the home screen | Next / previous tab |
| Swipe sideways in a note | Back / forward through opened notes; with nothing to go back to, your notes |
| Swipe right on the note list or search over a note | Close it |
| Long-press a link in a note | Peek at the note |
| Graph: drag, pinch, tap, double-tap | Pan, zoom, select, open |
| Drag a sheet down by its handle | Close it |
| Android back button | Closes sheets, then goes back through notes |

## Develop

Requirements: Node 22, Rust stable, and for Android: JDK 17, the Android SDK and NDK
(`ANDROID_HOME`, `NDK_HOME`) plus `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android i686-linux-android`.

```bash
cd mobile
npm install
npm run dev:mock        # interface only, in a browser, with an in-memory sample vault
npm run tauri dev       # full app in a desktop window (needs webkit2gtk on Linux)
npm run android:init    # once: generates src-tauri/gen/android and the app icons
npm run android:dev     # on a connected phone or emulator
npm run android:build   # release APK (sign it before installing)
```

`cargo test` in `src-tauri/` runs the Rust tests (vault files, trash, search, links).

The GitHub Actions workflow `.github/workflows/android.yml` builds a debug APK on every push
to `mobile-android`; download it from the run's artifacts and install it on your phone.

## Google Play version

`STORE=play bash build-apk.sh` builds the version for Google Play: a signed app bundle
(`dist/Emerald-Client_Android.aab`, 64-bit ARM and x86) without the in-app updater, since
Play delivers its updates. Settings › Updates, the daily update check, the installer plugin
and the permission to install apps are left out (`PLAY` in `src/api.ts`, `cfg(play)` in
`src-tauri`). The workflow `.github/workflows/play.yml` builds it for a tag such as
`play/v2.4.0`; upload the artifact to a testing track in the Play Console. It is its own app,
`ch.galitubeproductions.emerald` (the APK from GitHub is `dev.emerald.mobile`), so both can
be installed side by side.

## Not yet

Editor syntax highlighting, attachments and images, folder rename link updates, home-screen
widgets, background sync while the app is closed, and iOS.
