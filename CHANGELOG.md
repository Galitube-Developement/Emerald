# Changelog

What changed in each release. The release workflow copies the section for the version in
`Cargo.toml` into the GitHub release, and Emerald shows it under **What's new** when it
offers the update. A release fails if its section is missing, so add one before bumping the
version.

Write for people who use Emerald: one line per change, starting with what they will notice.
Collect changes under `## Unreleased` and rename that heading to the new version (for
example `## 2.3.0`) in the commit that bumps the version.

Each update channel has a branch: `main` is Stable, `BetaAlpha` is Beta, `premade` is
Nightly. Pre-releases need no version bump: every push to `BetaAlpha` or `premade` publishes
the next minor version with `-beta.N` or `-nightly.N` (counting from 1) (the five newest of each are kept),
with notes from `## Unreleased`.

## Unreleased

- Share single vaults with someone else: under **Settings › Devices**, tick the vaults and make a code. The person who uses it sees and edits only those vaults, and you can end their access at any time. Your server needs this version too. Devices that are already paired keep access to every vault
- Only notes (`.md`) sync now. Pictures and other files stay on the computer they are on; nothing that was already synced is deleted. Update all your devices together with the server: an older Emerald stops with a sync error when it tries to upload another kind of file
- Android: swipe sideways on the home screen to change tabs, and swipe right in a note to go back to your notes. Swiping over a wide table or code block scrolls it instead of leaving the note
- Android: sliding your finger after a long press on a note no longer moves it to the Trash

## 2.5.0

- Share a note as a web link: right-click a note › **Share link…**. Anyone with the link can read the note in a browser, without an account; they can't change it. The link always shows the version on your sync server, and **Stop sharing** turns it off. Needs a vault that syncs with Emerald Server 2.5 or later.
- Move notes and folders by dragging them onto a folder in the file list, or under the list for the top level. Folders have **Move folder…** in their menu, and the move window lists every folder, empty ones too. Moves happen on disk and, when the vault syncs, on the server.
- New **Settings › Experimental** page with **AI connection (MCP)**: AI assistants on this computer (Claude, Codex, Cursor and others) can read, search, write, move and delete the notes of the open vault, see which note you have open, and open notes for you. **Copy prompt for your AI** gives you the text to paste into the assistant. Only programs on this computer can connect, with a token. Desktop only.
- Easier sync setup: **Connect to a server…** (Settings › Vaults, the welcome window and the command palette) asks for the server once, lists its vaults, and lets you download one or make a **New vault on the server** in the same window.
- After you connect a vault to a server, Emerald asks **Use this vault with AI?**: **Use with AI**, **Not now**, or **Not now and stop reminding**. The AI connection now works per vault: in Settings › Experimental choose **Only the vaults I choose** (tick each one) or **Every vault**. Connections set up before keep using every vault.
- New Windows installer: choose where Emerald is installed and where your vaults are saved. Updates keep both folders and still install in the background.
- Choose the folder for new and downloaded vaults in **Settings › Vaults › Folder for new vaults**, or from the welcome window on first start (all desktop systems).
- The sidebar's bottom bar holds everything as icons: Files, Search, Tags and Bookmarks on the left, Today, Graph and Commands on the right. Hover one to see its name. Its top line now continues the status bar's.
- macOS: the Dock keeps the Emerald icon while Emerald is open, instead of switching to a plain "e".
- Open a Markdown file straight from your file manager: right-click a `.md` file › **Open with › Emerald** (Windows, Linux). It opens on its own in a small window to read, edit or view side by side (Ctrl+E), and saves back to that file. Your vaults, sync and the AI connection don't see it. Not yet on macOS.
- Right-click a note or folder › **Copy path** copies its full path on disk.
- The editor keeps the line you're writing in view, with some room below it, also when Enter continues a list or Tab indents. If you scrolled away, typing brings you back.
- New look for the note tabs: they sit right on the line under them, and the open note's tab is marked with an accent line.
- Windows: Emerald has its own title bar instead of the system's, with the open note and vault in the middle, **Sync now** and the command palette next to minimize, maximize and close. Drag it to move the window, double-click it to maximize; the edges resize the window. On Windows 11 the corners stay rounded (square when maximized). Linux and macOS keep the system title bar.
- Tidier layout: the note's buttons (bookmark, side by side, reading view and the ••• menu) sit on the title's line instead of a row of their own, and the title starts exactly where the text does. The sidebar, the tabs and the side panels share one header height, with no lines under them, and the status bar's line continues under the side panel. Settings uses more of a tall window, so the whole page list fits.
- macOS: closing the last window keeps Emerald running and hides it, like other Mac apps; click the Dock icon to bring it back. Cmd+Q quits. (Not yet tried on a Mac.)
- Android: open Markdown files from other apps. In your file manager choose **Open with › Emerald**: the file shows over the app, where you can read it, tick its tasks and edit it. Changes are saved back to that file; nothing is copied into a vault or synced.
- Android: the back button no longer closes the app by surprise. It steps back to the home screen first; there, it asks you to press back again, and a second press within two seconds closes Emerald.
- Server: new share-link endpoints (`POST …/share`, `GET /shares`, `DELETE /shares/<id>`) and the public, read-only page `/s/<id>`.

## 2.4.6

- New icons everywhere, from the Lucide icon set: Settings shows a gear instead of a sun, the sidebar button shows a sidebar, Vaults a vault, Hosted Sync a cloud and Templates a template. The Android app uses the same icons.

## 2.4.5

- Fixed: a task whose text starts with a number, such as `- [x] 1. Buy milk`, shows in the preview as one line again, with its checkbox, instead of an empty bullet and the number on the line below. This also applies to Android.

## 2.4.2

- Code blocks in the preview have their own box: the language at the top left, a **Copy** button at the top right that shows **Copied** once it worked, and long lines wrap inside the box instead of being cut off.
- Tick tasks in the preview: clicking a checkbox there ticks or unticks it in the note.
- Tasks in the preview show their checkbox where the bullet goes, so their text lines up with the other list items. A heading at the top of a note now starts at the same height as in the editor.
- **Reading view** has its own button (the eye) next to the side-by-side button, and the shortcut **Ctrl+Shift+E**.
- **Tab** in the editor indents instead of jumping to the next link or button. On a list item it nests the item, with several lines selected it indents them all, and **Shift+Tab** takes the indent off again.
- A click outside the command palette closes it.
- Everything you can click shows the hand cursor when you point at it.
- Folder paths show the way your system writes them (`C:\Users\…` on Windows) and end in "…" when they are too long, instead of running past the edge of the welcome window and the vault lists. Point at one to see all of it.
- Settings are sorted into groups: Sync, General, Preferences, Plugins and About. Pairing a phone and **This computer is the server** are under **Settings › Devices**, editor options under **Settings › Editor**, and each plugin with options has its own page.
- Android: Settings are grouped the same way, with new **Devices** and **Editor** pages.

## 2.4.1

- Fixed: Emerald closed right after starting, every time, when the open note had bold or italic text with a character such as "–" in it (for example `**2026-12-06 – note**`). Should highlighting ever fail again, the note shows as plain text instead.

## 2.4.0

- With several windows open, folders in the file list no longer flicker open and closed when you move or resize a window or it syncs: each window keeps its folders as you left them.
- The Android app is in a closed test on Google Play. To join, email [hi@galitube.de](mailto:hi@galitube.de) with the Google account you use on your phone.
- Android: **Undo** and **Redo** are now the first buttons in the bar above the keyboard, so a change you didn't mean can be taken back.
- Android: the app icon on your home screen now looks like the one in the Play Store; the gem is no longer cut off at the edges.
- Android: holding a tab in the bottom bar lights up only its pill, not the whole width of the tab.
- Tables in the preview now fit the pane: columns share the available width and long cells wrap onto more lines, so nothing is cut off at the right edge in the side-by-side view or reading view. Text after a wide table no longer runs past the edge either.
- Connect your phone by scanning a QR code: **Settings › Sync › Add another device** on the computer now shows a QR code next to the pairing code. In the Android app, tap **Scan QR code** on the first-start screen, in **Settings › Sync** or under **Settings › Vaults › Open from server**. It fills in the address and code, pairs, and picks the same vault as the computer.
- Sync phone and computer without a separate server: turning on **Settings › Sync › This computer is the server** shows the QR code for your phone straight away. Both sync while they are on the same network and Emerald is open on the computer.
- `emerald-server --pair --public-url https://notes.example.org` also prints the QR code in the terminal.
- Switching the update channel offers that channel's newest version, even an older one: going back from Beta or Nightly to Stable can install the stable version again. Emerald warns first that this reinstalls it and that newer features won't be there.
- Emerald looks the same in light and dark mode on Windows: a window that started in light mode used to lose Emerald's spacing and text sizes.
- Background sync: after you close the last window, Emerald keeps your vaults in sync (and keeps serving your other devices, if this computer is their server). On Windows it sits in the notification area; on macOS and Linux it runs without a window until you open Emerald again. Turn it off in **Settings › System**.
- Several windows in one Emerald: **Ctrl+Shift+N** opens another window on the same vault, and **Open a vault in a new window…** opens any vault beside the one you have. Opening a note that another window already shows brings that window forward instead of opening the note twice.
- Emerald runs only once: starting it again brings the running Emerald forward (or opens the vault you asked for in a new window) instead of starting a second copy.
- Start at login, in **Settings › System**: Emerald starts with your computer and syncs in the background, or opens its window if background sync is off.
- **Settings › Plugins**: turn features on or off. A plugin that is off uses no memory or processor time.
- New plugins: Bookmarks, Templates, Slash commands, Note composer (merge notes, extract a selection), File recovery (earlier versions of a note, kept outside the vault), Slides, Word count, Footnotes view, Properties view, Random note, Unique note creator and Workspaces.
- Daily notes can use your own folder, date format and template.
- Quick switcher: Ctrl+O opens a note by name; search moves to Ctrl+Shift+F (Ctrl+O searches again when the plugin is off).
- Backlinks, Outgoing links, Outline, Graph view, Page preview, Files, Search, Tags view, Command palette and Sync are plugins too, so you can switch off what you don't use.
- On Windows the Emerald icon stays in the notification area for as long as Emerald runs, not only during background sync. Its **Quit Emerald** closes every window.
- The sidebar tabs (Files, Search, Tags, Bookmarks) and the side panel tabs fill their row and shorten to fit a narrow panel instead of wrapping onto a second line.
- Emerald remembers its window size, position and whether it was maximized, after closing, restarting or updating.
- **Settings › Hosted Sync**: rent a ready-made sync server from the Emerald shop if you'd rather not run one. It is optional, and every feature stays free.
- Clicking an `emerald://pair` link (the shop's **Open in Emerald**, or a pairing link from another device) opens Emerald with the server and code filled in. You still press Pair and Connect.
- The server logs a line when it starts listening, and answers `GET /health` without a token, for monitoring.
- The server is available as a Docker image, `ghcr.io/galitube-developement/emerald-server`.

## 2.3.2

- Update channels, in the new **Settings › Updates**: stay on **Stable**, or try new features early on **Beta** or **Nightly** (a build of the latest changes).

## 2.3.1

- The preview leaves out YAML front matter at the top of a note.
- Preview beside the editor: the new button at the top of a note (or Ctrl+E) shows the rendered note next to the Markdown. It replaces live preview, which left many elements unformatted.

## 2.3.0

- The update window shows **What's new**: the changes in every release since your version.
- New layout: sidebar tabs, a context panel, backlinks with the text around each link, and a graph coloured by folder.
- Live-preview editing.
- Pair devices with a one-time code, and let this computer be the sync server.
- Vault home screen with cards; vaults are listed by name everywhere.
- Clearer sync setup and conflict status, with a diff and merge for conflicts.
- Short `[[links]]` resolve like in Obsidian, lists continue on Enter, and the link picker and command palette are easier to use.
- Real dialogs, a friendlier first run, empty folders, and delete with undo.
- Import checks every link, and attachment links open the file.
- Accessibility and visual fixes.

## 2.2.4

- Preview linked notes on the side, link into notes, and sort notes by time.
- A more compact look with a highlighted editor, reworked settings and a new palette.
- The window stays responsive on hidden Wayland workspaces.

## 2.2.3

- Emerald's name and icon show in Linux docks.
- Server install commands stop at the first failed step.

## 2.2.2

- The file tree remembers which folders are collapsed.

## 2.2.1

- Removed vaults stay removed, and vaults can be deleted from the app.

## 2.2.0

- In-app updater for Windows, macOS and Linux.
- The server streams changes to clients, and sync never gets stuck on "Syncing…".
