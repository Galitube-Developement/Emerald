# Settings in groups (design, 2026-12-10)

## Intent
Vault and sync settings are spread over five or six places on the desktop and three or four
on Android, and some of them do the same thing under different names. Settings should be
sorted into a few named groups, each thing in exactly one place, so people find what they
look for without guessing. Ships as 2.4.2, through Nightly first.

## Goals / non-goals
- Goal: a grouped Settings navigation (SYNC, GENERAL, PREFERENCES, PLUGINS, ABOUT), the
  same groups on desktop and Android.
- Goal: every setting and action exists once, with one name.
- Goal: one vault manager. The sidebar's separate "All vaults…" window opens
  Settings › Vaults instead.
- Goal: every "Settings › …" path in the app, README, AGENTS.md, SERVER_SETUP.md, Play
  listing and mobile README points at the new place.
- Non-goal: new settings or new features. Only moving, splitting and renaming.
- Non-goal: changing how sync, pairing or the built-in server work, or what is stored in the
  settings file (the stored prefs keep their fields, so 2.4.1 settings load unchanged).
- Anti-goal: a hint or link that sends someone to a page that no longer exists.
- Anti-goal: a reshuffle that makes a common task (connect sync, add a phone, switch vault)
  take more clicks than today.

## Approaches
1. **Named groups in the navigation, flat pages (picked).** The Obsidian-style sidebar: group
   headings with pages under them. Each page keeps today's row style. Least new UI; maps
   onto the existing `Section` enum and the Android settings list.
2. One merged "Vaults & Sync" page. Everything in one place, but a very long page on a phone,
   and it still mixes per-vault and app-wide settings. Rejected.
3. Vault cards with a detail page per vault. Tidy, but one tap deeper for the most common
   task and a bigger rewrite. Rejected for now.

## Structure

```
SYNC
  Sync           this vault's server connection: status, Sync now, Change server,
                 Disconnect, conflicts, Show log; the connect form when not set up
                 (Pair with a code / Address and token)
  Devices        Add another device (code + QR), This computer is the server
                 (was a tab in Sync and a part of System)
  Hosted Sync    rent a ready-made server (unchanged content)

GENERAL
  Vaults         this vault (folder, Reveal, Trash, Remove or delete), Add a vault
                 (New vault, Import a folder, Open from server, Open a folder), Your vaults
  System         Sync in the background, Start at login            (desktop only)
  Updates        channel, Check automatically, Check now           (hidden in the Play build)

PREFERENCES
  Appearance     Theme, Colour, Text size
  Editor         Readable line length, Preview beside the editor, Highlight Markdown
                 (Android: Readable line length, Monospace editor)
  Shortcuts      desktop; Android shows Gestures here (moved out of About)

PLUGINS
  Core plugins   the plugin list with on/off toggles and search (no options inside it)
  Daily notes    Folder, Date format, Template           ┐ a page per plugin that has options,
  Templates      Templates folder, {{date}}/{{time}}     │ listed only while that plugin is on
  Unique note    Folder, Name format                     │
  File recovery  Snapshot interval, Keep for             ┘

ABOUT
  About          version, channel, links
```

## Decisions
- Sync becomes per-vault only. Pairing a new device and the built-in server move to Devices,
  because they belong to the app, not to one vault.
- The Sync plugin toggle stays in Core plugins. When it is off, the Sync and Devices pages
  show one line, "Sync is off", with a toggle, instead of sending people to Plugins.
- The Vaults page stops repeating the sync status beyond one line ("Synced with … / Not
  synced") that links to Sync.
- Labels: "Import a folder…", "Open from server…", "New vault…", "Open a folder…" everywhere
  (the vault window's "Use a folder I have…" and "Get one from my server…" go away with it).
- Android Settings list shows the group headings above its rows, with only the pages the
  app already has: SYNC (Sync, Devices), GENERAL (Vaults, Updates), PREFERENCES (Appearance,
  Editor, Gestures), ABOUT. Hosted Sync and the plugin pages stay desktop-only (no new
  features). Devices on Android holds "Add another device" (moved out of Sync). The More tab keeps
  "Switch vault" (a quick sheet) and "Settings"; its separate "Sync" row stays, since it also
  shows the sync state.
- Old entry points (command palette ids `settings`, `vaults`, `system`, `updates`, `emerald://`
  links, toasts that open Settings) map to the new pages. `emerald://pair` still opens Sync.

## Rollout
Branch `settings-groups` → PR to `main`. Before merging, push it to `premade` so Nightly
builds and the desktop app is tried for real (pull requests don't build the desktop app).
Then merge, bump to 2.4.2 with a CHANGELOG section, push `main` for the Stable release.

## Left to the builder
- Exact wording of page descriptions, kept in the current voice.
- Which icon each new page uses, from `assets/icons` (new SVGs only where none fits).
