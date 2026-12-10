# Google Play store listing

Texts for the Play Console (Grow users › Store presence › Main store listing). German is
the default language, English is added as a translation. Limits: app name 30 characters,
short description 80, full description 4000.

## Deutsch (de-DE)

**App-Name**

```
Emerald: Markdown-Notizen
```

**Kurzbeschreibung**

```
Markdown-Notizen auf dem Handy, synchron mit deinem eigenen Emerald Server.
```

**Vollständige Beschreibung**

```
Emerald speichert deine Notizen als gewöhnliche Markdown-Dateien. Auf dem Handy schreibst du in denselben Vaults wie am Computer; synchronisiert wird über einen Emerald Server, den du selbst betreibst. Ein Konto bei uns gibt es nicht, und wir bekommen deine Notizen nie zu sehen.

Diese Version ist eine Vorschau für Tester. Die App ist derzeit auf Englisch.

SCHREIBEN
• Live-Vorschau: Markdown-Zeichen erscheinen nur in der Zeile, die du gerade bearbeitest
• Formatierungsleiste über der Tastatur, Listen laufen bei Enter weiter
• [[Links]] zwischen Notizen mit Vorschlägen beim Tippen, #Tags und abhakbare Checkboxen
• Tägliche Notizen unter Daily/JJJJ-MM-TT.md

FINDEN
• Suche in Dateinamen, Text und #Tags
• Befehlspalette für Notizen, Text, Design und Sync
• Backlinks mit Kontext, Gliederung und ausgehende Links in einem Bottom Sheet
• Graph-Ansicht aller Notizen oder nur der Nachbarn der aktuellen Notiz

ORDNEN
• Mehrere Vaults: leer anlegen, vom Server öffnen, wechseln, entfernen
• Dateibaum mit Ordnern, Sortierung nach Name, Bearbeitungs- oder Erstelldatum
• Papierkorb im Ordner .trash des Vaults, im selben Format wie am Desktop; Wiederherstellen geht auf beiden Geräten

SYNCHRONISIEREN
• Mit jedem Emerald Server, im Hauptvault oder (ab Server 2.1) in einem benannten Vault
• Koppeln per QR-Code: am Computer unter Settings › Devices › Add another device, mit einem Einmal-Code oder mit Adresse und Token
• Änderungen anderer Geräte kommen ohne Warten an (Emerald Server 2.2 oder neuer)
• Bei Konflikten vergleichst du beide Fassungen Abschnitt für Abschnitt

BEDIENUNG
• Material Design 3, sechs Akzentfarben, helles, dunkles oder System-Design
• Gesten: vom linken Rand wischen öffnet die Notizen, nach links wischen verschiebt in den Papierkorb, nach unten ziehen synchronisiert

NOCH NICHT ENTHALTEN
Anhänge und Bilder, Syntaxhervorhebung im Editor, Hintergrund-Sync bei geschlossener App und Widgets.

Emerald ist Open Source (MIT-Lizenz). Desktop-Client und Server für Windows, macOS und Linux findest du auf GitHub: github.com/Galitube-Developement/Emerald
```

## English (en-US)

**App name**

```
Emerald: Markdown Notes
```

**Short description**

```
Markdown notes on your phone, synced with an Emerald server you run yourself.
```

**Full description**

```
Emerald keeps your notes as ordinary Markdown files. On your phone you write in the same vaults as on your computer, and they sync through an Emerald server you run yourself. There is no account with us, and your notes never pass through our hands.

This version is a preview for testers.

WRITE
• Live preview: Markdown symbols show only on the line you are editing
• Formatting bar above the keyboard; lists continue when you press Enter
• [[Links]] between notes with suggestions as you type, #tags and tappable checkboxes
• Daily notes in Daily/YYYY-MM-DD.md

FIND
• Search file names, text and #tags
• Command palette for notes, text, theme and sync
• Backlinks with context, outline and outgoing links in a bottom sheet
• Graph view of all notes, or only the neighbours of the current one

ORGANISE
• Several vaults: create empty ones, open one from your server, switch and remove them
• File tree with folders, sorted by name, last edited or created
• Trash in the vault's .trash folder, in the same layout as the desktop app, so either can restore

SYNC
• With any Emerald Server, in its main vault or (from server 2.1) a named vault
• Pair by scanning the QR code from a computer's Settings › Devices › Add another device, with a one-time code, or with address and token
• Changes from other devices arrive without waiting (Emerald Server 2.2 or later)
• For conflicts, compare both versions part by part

LOOK AND FEEL
• Material Design 3 with six accent colours and a light, dark or system theme
• Gestures: swipe in from the left edge for your notes, swipe a note left to move it to the Trash, pull down to sync

NOT YET INCLUDED
Attachments and images, syntax highlighting in the editor, background sync while the app is closed, and widgets.

Emerald is open source under the MIT licence. The desktop app and the server for Windows, macOS and Linux are on GitHub: github.com/Galitube-Developement/Emerald
```

## Other listing fields

| Field | Value |
|---|---|
| App category | Productivity |
| Tags | Notes, Markdown, Productivity |
| Contact email | an address you check (shown publicly) |
| Website | the Emerald website |
| Privacy policy | public URL of `privacy-policy.md` (for example on the Emerald website) |

## Graphics

| Asset | Requirement | Source |
|---|---|---|
| App icon | 512 × 512 PNG, 32-bit, square (Play rounds it) | `graphics/icon-play-512.png`; `graphics/icon-rounded-512.png` is for elsewhere |
| Feature graphic | 1024 × 500 PNG or JPEG, no transparency | `graphics/feature-graphic-1024x500.png` |
| Phone screenshots | 2 to 8, 16:9 or 9:16, 320–3840 px per side | from a phone or emulator: Home, editor with live preview, Notes tree, graph, sync pairing |
