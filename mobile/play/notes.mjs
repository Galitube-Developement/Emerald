// Reads a release-notes-<version>.txt file, written the way the Play Console takes pasted
// notes: one <de-DE>…</de-DE> block per language. Used by upload.mjs.

/** Google Play's limit for the notes of one language, in characters. */
export const MAX_NOTES = 500;

/** The notes per language, as [{ language, text }]; throws when there are none or one is too long. */
export function parseNotes(source) {
  const notes = [];
  for (const m of source.matchAll(/<([a-z]{2,3}(?:-[A-Z]{2})?)>([\s\S]*?)<\/\1>/g)) {
    const text = m[2].trim();
    if (!text) throw new Error(`The ${m[1]} notes are empty.`);
    if ([...text].length > MAX_NOTES) throw new Error(`The ${m[1]} notes have ${[...text].length} characters; Google Play takes at most ${MAX_NOTES}.`);
    notes.push({ language: m[1], text });
  }
  if (!notes.length) throw new Error("No notes found: write them as <de-DE>…</de-DE> and <en-US>…</en-US>.");
  return notes;
}

/** The notes file for a version: 2.5.0-beta.3 uses release-notes-2.5.0.txt. */
export function notesFile(version) {
  return `release-notes-${version.split("-")[0]}.txt`;
}
