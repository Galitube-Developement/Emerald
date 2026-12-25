<div align="center">

<img src="assets/emerald-256.png" alt="Emerald logo" width="128" height="128">

# Emerald

**Your notes. Your folder. Your server.**

A fast, native Markdown notebook written in Rust, plus an optional sync server you host yourself.
No account, no cloud lock-in, no telemetry. Just `.md` files you own.

[![Stable](https://img.shields.io/github/v/release/Galitube-Developement/Emerald?sort=semver&color=2ecc71&label=stable&cacheSeconds=3600)](https://github.com/Galitube-Developement/Emerald/releases/latest)
[![Beta](https://img.shields.io/github/v/release/Galitube-Developement/Emerald?include_prereleases&sort=semver&filter=*-beta*&color=f0a73a&label=beta&cacheSeconds=3600)](https://github.com/Galitube-Developement/Emerald/releases)
[![Nightly](https://img.shields.io/github/v/release/Galitube-Developement/Emerald?include_prereleases&sort=semver&filter=*-nightly*&color=8e44ad&label=nightly&cacheSeconds=3600)](https://github.com/Galitube-Developement/Emerald/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-2ecc71)](LICENSE.md)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust)](https://www.rust-lang.org)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-555)
[![Discord](https://img.shields.io/badge/Discord-join%20us-5865F2?logo=discord&logoColor=white)](https://discord.gg/tdwvcUE59N)

<a href="https://www.opensourcealternatives.to"><img src="https://www.opensourcealternatives.to/badge-osa.svg" alt="As seen on Open Source Alternatives"></a>

[**⬇ Download**](#download) · [Tour](#tour) · [Features](#features) · [Shortcuts](#shortcuts) · [Self-host sync](#self-host) · [Build from source](#build) · [Discord](https://discord.gg/tdwvcUE59N)

</div>

<p align="center">
  <picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/editor-light.png"><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/editor-dark.png"><img src="docs/screenshots/editor-dark.png" alt="Emerald editing a note, with the file tree on the left and backlinks on the right" width="900"></picture><br>
  <sub>🌗 Emerald comes in a <b>dark</b> and a <b>light</b> theme, or follows your system (Settings › Appearance). These screenshots match your GitHub theme.</sub>
</p>

---

## ⚡ At a glance

| | |
|:--|:--|
| 📦 **~5 MB** | Client installer. The sync server is about 1 MB. |
| 🦀 **~8,000 lines** | of Rust for the client, server and sync engine combined. |
| 🖥️ **5 installers** | MSI, macOS DMG (Apple Silicon and Intel), Debian `.deb` and Flatpak. |
| 📝 **100% plain Markdown** | Every note is an ordinary `.md` file. Open it with any editor. |
| 🔒 **0 accounts, 0 telemetry** | Nothing leaves your machine unless you point it at your own server. |
| 💾 **1-second autosave** | Notes save as soon as you stop typing. |
| ⬆️ **In-app updates** | Emerald tells you when a new version is out and installs it on Windows, macOS and Linux with one click. |
| 🔄 **Live sync** | Changes from another computer arrive in about a second. Your own changes upload when you save, when you pause for a few seconds, and when a file in the vault folder changes. |

---

<a id="download"></a>

## ⬇ Download

Grab the latest build for your platform from the [releases page](https://github.com/Galitube-Developement/Emerald/releases/latest):

| Platform | Notebook client | Sync server (optional) |
|:--|:--|:--|
| 🪟 **Windows** x64 | [Emerald-Client_Windows_x64.msi](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Client_Windows_x64.msi) | [Emerald-Server_Windows_x64.msi](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Server_Windows_x64.msi) |
| 🍎 **macOS** Apple Silicon | [Emerald-Client_macOS_Arm64.dmg](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Client_macOS_Arm64.dmg) | [Emerald-Server_macOS_Arm64.dmg](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Server_macOS_Arm64.dmg) |
| 🍎 **macOS** Intel | [Emerald-Client_macOS_Intel_x64.dmg](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Client_macOS_Intel_x64.dmg) | [Emerald-Server_macOS_Intel_x64.dmg](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Server_macOS_Intel_x64.dmg) |
| 🐧 **Linux** Debian / Ubuntu | [Emerald-Client_Linux_x64.deb](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Client_Linux_x64.deb) | [Emerald-Server_Linux_x64.deb](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Server_Linux_x64.deb) |
| 🐧 **Linux** Flatpak | [Emerald-Client_Linux_x64.flatpak](https://github.com/Galitube-Developement/Emerald/releases/latest/download/Emerald-Client_Linux_x64.flatpak) | — |

Checksums are in [`SHA256SUMS`](https://github.com/Galitube-Developement/Emerald/releases/latest/download/SHA256SUMS). Desktop signing and macOS notarization depend on the release; check its notes, SIGNING.json when supplied, and the native package signatures. Unsigned or unfamiliar applications can trigger operating-system warnings.

Prefer to build it yourself? `cargo run --locked --bin emerald` works too.

📱 **Android: closed testing on Google Play.** The Android app is in a closed test on Google Play. To join, email [hi@galitube.de](mailto:hi@galitube.de) with the Google account you use on your phone, and you'll be added as a tester.

---

<a id="tour"></a>

## 📸 A quick tour

Every screenshot comes in both themes: switch GitHub between light and dark mode to see the other one. In Emerald, pick **Dark**, **Light** or **System** under **Settings › Appearance**.

<p align="center">
  <picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/preview-beside-light.png"><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/preview-beside-dark.png"><img src="docs/screenshots/preview-beside-dark.png" alt="The Markdown source and its rendered preview side by side" width="900"></picture><br>
  <sub><b>Preview beside the editor.</b> Write Markdown on the left and see it rendered on the right (Ctrl+E).</sub>
</p>

<p align="center">
  <picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/graph-light.png"><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/graph-dark.png"><img src="docs/screenshots/graph-dark.png" alt="Graph view of linked notes, coloured by folder" width="900"></picture><br>
  <sub><b>Graph view.</b> Every note and link, coloured by folder (Ctrl+G).</sub>
</p>

<table>
  <tr>
    <td width="50%"><picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/command-palette-light.png"><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/command-palette-dark.png"><img src="docs/screenshots/command-palette-dark.png" alt="Command palette listing matching notes and commands"></picture><br><sub><b>Command palette.</b> Jump to any note or run any command (Ctrl+P).</sub></td>
    <td width="50%"><picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/search-light.png"><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/search-dark.png"><img src="docs/screenshots/search-dark.png" alt="Search results with the matching text highlighted"></picture><br><sub><b>Instant search.</b> Matches paths, text and tags, shown in context.</sub></td>
  </tr>
  <tr>
    <td width="50%"><picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/tags-light.png"><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/tags-dark.png"><img src="docs/screenshots/tags-dark.png" alt="Tags tab listing every tag with its note count"></picture><br><sub><b>Tags.</b> Every <code>#tag</code> in the vault, with how many notes use it.</sub></td>
    <td width="50%"><picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.png"><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/settings-dark.png"><img src="docs/screenshots/settings-dark.png" alt="Settings window on the Appearance section"></picture><br><sub><b>Settings.</b> Sync, appearance, vaults, update channels and more.</sub></td>
  </tr>
</table>

---

<a id="features"></a>

## ✨ Features

- 🚀 **Native and lightweight.** A real Rust desktop window (egui), not a browser in disguise. It starts fast and stays small.
- 🗂️ **Several vaults, one server.** Keep work, personal and project notes in separate vaults. Import a folder you already have and Emerald uploads it to your server, or download a server vault on another computer.
- 📂 **Your folder is the database.** Notes live in `Documents/Emerald` by default, or any folder you choose with `--vault`. Use Git, Dropbox or another editor alongside Emerald.
- ✍️ **Preview beside the editor.** The Markdown is highlighted as you type, and the button at the top of a note (or Ctrl+E) shows the rendered note next to it. Lists and checkboxes continue when you press Enter.
- 🔗 **Linked thinking.** Type `[[` to link notes. Short links like `[[Plan]]` find the note in the same folder or anywhere in the vault, the way Obsidian does. The side panel shows every note linking here, with the sentence each link sits in, plus an outline and a local graph.
- 🕸️ **Graph view.** See how your notes connect with Ctrl+G, coloured by folder.
- 🏷️ **Tags.** Write `#idea` in any note; the sidebar's Tags tab lists them all.
- 🔍 **Instant search.** Matches paths, text and tags. Press Enter to open the first hit.
- 🎯 **Command palette.** Ctrl+P / Ctrl+K jumps to any note or runs any command.
- 📅 **Daily notes.** One click opens today's dated entry.
- 👁️ **Markdown preview.** Rendered right inside the app.
- 🗑️ **Safe deletes.** Deleted notes go to the Trash, with a ten-second undo toast.
- 🎨 **Light, dark or system theme.** Plus zoom controls and restored tabs every time you reopen a vault.
- 🔄 **Self-hosted sync with real conflict handling.** Offline edits on two machines never overwrite each other. Emerald highlights what differs and lets you take either side, or both, for each changed part.
- 🤝 **Pair devices with a code.** No token to copy: a device that already syncs shows a one-time code, and the new device types it in. Or let **this computer be the server** for your home network, with no separate install.
- 🤖 **AI memory ready.** Agents can use your Emerald server as a persistent, human-readable memory. See [AGENTS.md](AGENTS.md).

---

## 🚀 Open a notebook

Install the Emerald client package or run `cargo run --locked --bin emerald`. It opens a native Rust desktop window and stores notes in Documents/Emerald by default. Version 1.1 and later open existing 1.0 vaults and reuse their sync settings. To work in another folder, run:

```bash
emerald --vault "/path/to/notes"
```

### 🗂️ Multiple vaults and importing a folder

On first launch Emerald asks how you want to start: **Start writing** (opens a short Welcome note with two tips), **Use a folder I already have**, or **Get my notes from my Emerald server**. Click the vault name in the status bar to switch vaults in one click, or choose **Manage vaults…** in that menu, which opens **Settings › Vaults**: every vault with its note count and sync status.

- **Import a folder…** Pick a folder of notes on this computer (for example an existing Markdown or Obsidian folder). Emerald checks every file first and lists any it can't sync, such as names containing `? * : |` or files over 64 MB. It also checks every `[[link]]` and tells you whether they all lead somewhere, or lists the ones that don't. The folder stays where it is: nothing is moved or copied locally. With **Upload to my sync server** checked, it is uploaded to the server as its own vault and kept in sync.
- **Connect to a server…** Enter the server once, then download one of its vaults into a new folder, or create a new vault on the server. New and downloaded vaults go into **Folder for new vaults** (by default `Documents/Emerald Vaults/<name>`; the Windows installer lets you pick it). Afterwards Emerald asks whether AI assistants may use the vault (Settings › Experimental).
- **New vault…** Creates an empty vault, optionally synced as a new server vault.
- **Your vaults** lists every vault you've opened. Click **Open** to switch, or **Remove** to drop it from the list (its folder is kept).

Every vault is a full copy on **both** sides. On your computer it is an ordinary folder of `.md` files, so other programs (editors, Git, backup tools, scripts) can open and change it directly; Emerald syncs those changes too. On the server each vault is a folder: `<server folder>/Vaults/<vault name>/…` with the vault's own subfolders inside. The server token opens every vault on it; to give someone else only some of them, use **Settings › Devices** and **Share vaults with someone else**.

<a id="shortcuts"></a>

### ⌨️ Shortcuts

| Key | Action |
| --- | --- |
| Ctrl+N | New note (the title is selected so you can name it right away) |
| Ctrl+O or Ctrl+Shift+F | Search notes (Enter opens the first hit, Esc clears) |
| Ctrl+P or Ctrl+K | Jump to a note or run a command (recent notes first; arrow keys to choose) |
| Ctrl+G | Toggle graph view |
| Ctrl+W | Close the current tab |
| Ctrl+\\ | Show or hide the sidebar |
| Alt+↑ / Alt+↓ | Previous or next note in the file tree |
| Ctrl+S | Save and sync now (notes also save and sync when you pause for a few seconds) |
| Ctrl+Shift+L | Copy a link to the current line or the selected text |
| Click / Shift+click a link | Preview the note on the side / open it (Ctrl+click in the editor) |
| Ctrl+= / Ctrl+− / Ctrl+0 | Zoom in, out, reset |

<details>
<summary><b>Getting around the interface</b></summary>

**New note** and **New folder** are at the top of the sidebar. The bar at its bottom switches between **Files**, **Search**, **Tags** and **Bookmarks**, and opens **Today**'s daily note, the **Graph** and **Commands** (Ctrl+K); the gear at the left of the status bar opens Settings. Right-click a note for Rename, Move to folder, Duplicate, Copy link, Reveal and Move to Trash; right-click a folder to add a note to it or rename it. **New folder** creates a real, empty folder. Deleting needs no confirmation: the note goes to the Trash and a toast offers Undo for ten seconds. Links to attachments such as `![[chart.png]]` open the file in its own app. Reading view (rendered, read-only) is the eye button beside the note's title. Click a note's title to rename it; its folder is shown above as a breadcrumb. Type `[[` to link a note; links can be followed from the links row, from Preview, from the **Linked from** panel on the right, and with Ctrl+click in the editor. Clicking a link shows the note in a side preview; Shift+click opens it. Links can point into a note: `[[Plan#Goals]]` to a heading, `[[Plan#^k3x9qa]]` to one line, `[[Plan#some words]]` to a piece of text. Right-click in the editor (or press Ctrl+Shift+L) to copy a link to the current line or selection; a line gets a short ` ^id` at its end so the link survives edits. The sort button orders the file tree by name, last edited or created. In the graph, click a dot to preview the note and Shift+click or double-click to open it. Deleted notes go to the Trash (vault name menu or Ctrl+P) and can be undone from the toast for ten seconds.

The bottom bar holds the vault switcher (click the vault name for recent vaults), the note count, and the sync status. **Settings** (gear icon) is sorted into groups: **Sync** (Sync, Devices, Hosted Sync), **General** (Vaults, System, Updates), **Preferences** (Appearance for theme, colour and text size; Editor for readable line length and Markdown highlighting; Shortcuts), **Plugins** (Core plugins, plus a page for each plugin that has options) and **About**. Emerald runs once per user: starting it again (from the Start menu, a launcher or `emerald --vault <folder>`) brings its window forward or opens the vault in a new window of the same Emerald. **Ctrl+Shift+N** opens another window on the same vault, and **Open a vault in a new window…** (in the vault menu and the command palette, or right-click a vault) opens any vault in a window of its own. A note is open in one window at a time: opening a note that another window has open brings that window forward with the note. Closing the first window leaves the others open. **Settings › System** has two switches. **Sync in the background** (on by default) keeps your vaults syncing after you close the last window, and keeps serving your other devices if this computer is their server: on Windows an Emerald icon stays in the notification area (click it to open a window again, right-click to sync now or quit); on macOS and Linux Emerald keeps running without a window until you open it again. It syncs every vault in your list that has a server set up and writes what it did to `background.log` in Emerald's configuration folder. **Start at login** starts Emerald when you log in: in the background if background sync is on, otherwise with its window. Open tabs are restored the next time you open the vault. When a new release is out, Emerald offers to install it: The update window lists **What's new** in every release since your version. **Update now** downloads the installer for your system, checks it against the release's SHA256SUMS, closes Emerald, installs the update and opens it again (Windows asks for permission, Linux asks for your password; on macOS, if the app can't be replaced, the disk image opens instead). **Settings › Vaults** lists your vaults; **Remove…** either takes a vault off the list (its folder stays) or, after you type its name, moves the folder to the system trash. That works for the open vault too: Emerald switches to another one first. Emerald reopens the vault you used last. **Settings › Updates** picks the update channel, checks on demand, and can turn the twice-daily check off: **Stable** offers releases from the `main` branch only, **Beta** also offers beta and alpha builds from the `BetaAlpha` branch, and **Nightly** also offers a build of the latest changes from the `premade` branch. Every push to `BetaAlpha` or `premade` publishes such a build automatically, numbered for the next minor version (such as `2.4.0-beta.12`), so patch releases from `main` stay below them. Switching channels offers the new channel's newest version, even when it is older than yours: going back to Stable can reinstall the stable version, after a warning that features only your version has won't be there. Your notes, vaults and settings stay. If you keep your version instead, Emerald offers the next one that is newer. The check only asks GitHub for the latest release; nothing about you or your notes is sent. **Settings › About** shows the version.

Create notes using paths such as `Projects/Ideas`. Save with Ctrl+S or Cmd+S. Preview renders Markdown. Follow a `[[Projects/Ideas]]` link using the links above the editor, or inspect the graph and backlinks. Search matches paths, text and tags. Daily note opens today's dated entry. You can put binary attachments in the vault using your file manager; they stay on that computer, because only notes (`.md`) sync.

</details>

### 📁 Where things are stored

- **Vault:** the folder passed with `--vault` (default Documents/Emerald). Notes are plain `.md` files.
- **Sync connection:** `%APPDATA%/Emerald/<hash>.json` on Windows (the platform config dir elsewhere), one per vault, or the `EMERALD_SERVER`, `EMERALD_TOKEN` and optional `EMERALD_VAULT` environment variables (these apply to every vault).
- **Vault list:** `app.json` in the same configuration folder.
- **Sync state:** `.emerald-sync-*.json` inside the vault.

---

<a id="self-host"></a>

## 💚 Hosted sync (optional)

Don't want to run a server? Under **Settings › Hosted Sync**, **Rent a server…** opens the shop at [shop.galitube.de](https://shop.galitube.de). After checkout you get your own Emerald server with an HTTPS address and backups, and the shop's **Connect a device** button sets up each computer and phone for you. Renting pays for Emerald's development. Every feature stays free, and hosting your own server, described below, costs nothing.

Shop operators: the Paymenter extension, the Pterodactyl egg and the Caddy setup are in [integrations/paymenter](integrations/paymenter/README.md).

### Links that connect a server

Shops, hosting panels and scripts can hand out links (or QR codes of them) that fill in **Settings › Sync**:

| Link | What it does |
|---|---|
| `emerald://pair?server=<url>&code=<pairing code>[&vault=<name>]` | Fills in the server and a one-time pairing code (from `POST /pair` or `emerald-server --pair`). The user presses **Pair**, then **Connect**. |
| `emerald://connect?server=<url>[&vault=<name>]` | Fills in only the address; the user enters the token. |

URL-encode the values. The server must use HTTPS, except on this computer or the home network. Links never carry the token, and Emerald refuses links that try. A link never connects by itself. The desktop installers register `emerald://` on Windows and Linux (Flatpak and `.deb`). On macOS, enter the address and code in Settings › Sync for now.

## 🌐 Host your own sync server

> Keep every device in sync without handing your notes to anyone. The server stores them as ordinary files in a folder you pick.

See [SERVER_SETUP.md](SERVER_SETUP.md) for platform-specific installation and token setup.

Install the separate Emerald Server package on a machine with persistent storage. Pick a dedicated folder and generate a random shared secret (for example, with a password manager). The service account needs write access to that folder. In a Linux or macOS terminal:

```bash
read -rs EMERALD_TOKEN
export EMERALD_TOKEN
emerald-server --folder "/path/to/server-vault"
```

On Windows, the MSI installs the executable under Program Files. In PowerShell 7:

```powershell
$env:EMERALD_TOKEN = Read-Host -MaskInput "Server token"
& "$env:ProgramFiles\Emerald Server\emerald-server.exe" --folder "D:\EmeraldVault"
```

Both commands start a foreground process on 127.0.0.1:7878. With Docker, use the `ghcr.io/galitube-developement/emerald-server` image instead (see [SERVER_SETUP.md](SERVER_SETUP.md#run-with-docker)). `GET /health` answers `ok` without a token, for monitoring. On macOS, open the server DMG and run its PKG first. For remote clients, configure an HTTPS reverse proxy on the server. For example, with Caddy and a DNS name pointing to the machine:

```caddy
notes.example.org {
    reverse_proxy 127.0.0.1:7878
}
```

In each client, open **Settings › Sync** (or click **Sync off** in the bottom bar). The easiest way is **Pair with a code**: enter the server's address and a one-time code from `emerald-server --pair` or from **Add another device** on a computer that already syncs. Or choose **Address and token** and enter the HTTPS address and the same token, optionally a **Server vault** name (leave it empty for the server's main vault; **Test** lists the existing ones), press **Test**, then **Connect**. To sync only on your home network without installing anything else, choose **This computer is the server** on one computer: Emerald serves its vaults to the others while it is open. To bring a folder you already have onto the server, use **Settings › Vaults › Import a folder…** instead. Connected clients save and sync when you press Ctrl+S, when you stop typing or clicking for three seconds, and when another program (an editor, a file manager, an AI agent) adds, changes or deletes a file in the vault folder. When another client uploads a change, the server tells every connected client and they download it within about a second, like a streaming drive (this needs Emerald Server 2.2 or later; with an older server, clients check every ten seconds while you are idle). A file that can't be synced, for example one that another program has locked or whose name contains `? * : |`, is skipped and listed in the log instead of stopping the sync. Syncing never blocks renaming or deleting; the bottom bar shows when the last sync happened. For testing on one machine use http://127.0.0.1:7878. The client saves the connection, including the token, in the current user's configuration directory outside the vault. Alternatively supply both EMERALD_SERVER and EMERALD_TOKEN in the client's environment.

<details>
<summary><b>How sync handles conflicts, deletions and limits</b></summary>

Sync compares file contents against the last sync, including renames (delete and create) and deletions. A concurrent change rejected by the server can be retried. If both clients edited a note offline, the remote version takes its original name and the local edit gets a conflict filename. The status bar then shows an amber **⚠ 1 conflict: review** in place of the green synced state. Clicking it opens **Compare**, which highlights each part that differs and lets you take the other computer's version, this computer's, or both, part by part, then **Save merged note** (the copy moves to the Trash). **Settings › Sync** lists every conflict too. A concurrent deletion and edit preserves the edited content.

- File transfers support up to 64 MiB per upload.
- Dot-prefixed paths and symlinks are excluded.
- Use separate directories for client and server, and a single server process per server vault.
- Only Markdown notes (`.md`) sync. Pictures and other files stay on the computer they are on.
- The server token grants access to every vault on that server. Someone who joins with a code from **Share vaults with someone else** gets a token of their own that opens only the vaults you picked.
- On the server, the top-level `Vaults` folder holds the named vaults. The main vault (used by clients that leave **Server vault** empty, and by Emerald 2.0) can't contain a top-level folder with that name.
- Maintain backups independently of sync.

</details>

---

<a id="build"></a>

## 🛠 Build packages

Install stable Rust and run:

```bash
cargo build --locked --release
python3 packaging/package.py
```

On Windows use Python and WiX 5 on PATH. On macOS the script uses pkgbuild and hdiutil. On Debian/Ubuntu it uses dpkg-deb. Output goes to dist/. The client packages are MSI, DMG and Debian. A separate Flatpak build uses `bash packaging/flatpak.sh` with the Freedesktop 25.08 SDK and runtime. The server packages are MSI, a PKG inside a DMG, and Debian. They install the server executable for manual startup. The GitHub Actions workflow builds packages on their respective platforms. Desktop signing and macOS notarization are optional and disabled by default; see [packaging/SIGNING.md](packaging/SIGNING.md) for certificates, Actions settings, validation and the per-release SIGNING.json report.

To release, list the changes under `## Unreleased` in [CHANGELOG.md](CHANGELOG.md), rename that heading to the new version, and bump the version in `Cargo.toml` and `packaging/package.py`. When that reaches `main`, the workflow publishes the release with that section as its notes, and Emerald shows them under **What's new** in the update window. The release stops if the section is missing.

---

## 🌍 Translations

Emerald is in English for now. Translations for the desktop and Android apps are planned. This table shows how far each language has got:

| Language | Desktop | Android |
|---|---|---|
| English | ![100%](https://img.shields.io/badge/100%25-2ecc71) | ![100%](https://img.shields.io/badge/100%25-2ecc71) |
| Deutsch | ![0%](https://img.shields.io/badge/0%25-planned-555) | ![0%](https://img.shields.io/badge/0%25-planned-555) |

Want Emerald in your language? [Open an issue](https://github.com/Galitube-Developement/Emerald/issues) and say which one.

---

## 🧭 Current scope

**Available now:** the native desktop editor, local folders, Markdown preview, note links, backlinks, graph, search, daily notes and automatic self-hosted sync. The client currently loads the Markdown text of the vault to search and build links.

**In testing:** the Android app, in a closed test on Google Play. Email [hi@galitube.de](mailto:hi@galitube.de) to join.

**Not in this release:** canvas, plugin compatibility, rich embeds, version history, an iOS app and end-to-end encryption.

---

<div align="center">

Made with 💚 by **Galitube Productions** · [MIT licensed](LICENSE.md) · Icons by [Lucide](https://lucide.dev) ([ISC](assets/icons/LICENSE-lucide.txt))

If Emerald makes your notes feel like *yours* again, consider giving the repo a ⭐

</div>
