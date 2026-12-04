# Play Console: Data safety and App content answers

Answers for the Google Play version (`ch.galitubeproductions.emerald`), matching
`privacy-policy.md`. Check them again whenever the app adds a library or a permission.

## Data safety

**Does your app collect or share any of the required user data types?** Yes: ML Kit in the
QR scanner (Google Play services) sends diagnostics to Google, and sync sends notes off the
device. Google counts data the app transmits off the device as collected; whether notes sent
to the user's own server fall under that is not spelled out, so the table below declares them
(optional, for app functionality, not shared). That is the safer answer: under-declaring is
what gets apps rejected.

**Is all collected data encrypted in transit?** ML Kit: yes. Sync: only if the release build
allows HTTPS alone. Pairing with a computer's built-in server on the local network may use
plain HTTP; check `usesCleartextTraffic` in the generated manifest of the first Play build.
If plain HTTP is possible, answer No.

**Do you provide a way for users to request that their data be deleted?** Answer according
to the current form. Emerald itself stores no user data, and the privacy policy says so.

Data types to declare for ML Kit (check them against Google's current
"ML Kit Android data disclosure" page before submitting, since Google words it there):

| Category | Type | Collected | Shared | Optional | Purpose |
|---|---|---|---|---|---|
| App info and performance | Crash logs, Diagnostics | Yes | No | No | Analytics |
| Device or other IDs | Device or other IDs | Yes | No | No | Analytics |
| Files and docs | Files and docs (notes, only to the user's own server) | Yes | No | Yes | App functionality |

Not collected: personal info, location, messages, photos and videos (the camera image stays
on the device), contacts, financial info, health, web browsing, app activity.

## App content

| Form | Answer |
|---|---|
| Privacy policy | Public URL of `privacy-policy.md` |
| Ads | No ads |
| App access | Some functions are restricted: sync needs an Emerald Server. Give reviewers a test server address, a test vault and a token (or a pairing code that does not expire before review), plus the steps: More › Settings › Sync. |
| Content rating | IARC questionnaire, category "Utility, Productivity, Communication or Other"; no violence, sexual content, gambling or user-to-user communication |
| Target audience | 13 and over (not designed for children) |
| News app | No |
| Government app | No |
| Financial features | None |
| Health | None |
| Permissions | Camera (QR pairing), Internet, Vibrate. No request to install packages. |
