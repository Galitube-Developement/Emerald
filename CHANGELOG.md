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
the next minor version with `-beta.<run>` or `-nightly.<run>` (the five newest of each are
kept), with notes from `## Unreleased`.

## Unreleased

- **Settings › Hosted Sync**: rent a ready-made sync server from the Emerald shop if you'd rather not run one. It is optional, and every feature stays free.
- `emerald://pair` links and QR codes from the shop or another device fill in Settings › Sync. You still press Pair and Connect.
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
