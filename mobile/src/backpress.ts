// What a back press does once nothing on screen wants it (the home screen is showing):
// the first press only says how to leave, a second one soon after closes the app.

/** How long after the hint a second press still closes the app, in milliseconds. */
export const EXIT_WINDOW_MS = 2_000;

/**
 * `lastHint` is when the hint was last shown (0 for never). Returns whether to close the
 * app, and the new `lastHint`.
 */
export function homeBack(now: number, lastHint: number): { exit: boolean; lastHint: number } {
  if (lastHint > 0 && now - lastHint <= EXIT_WINDOW_MS) return { exit: true, lastHint: 0 };
  return { exit: false, lastHint: now };
}
