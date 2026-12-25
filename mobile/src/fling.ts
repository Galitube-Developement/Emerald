// What counts as a sideways fling, apart from the touch handling in gestures.ts so it can be
// tested without a phone.

export interface Fling {
  /** Where the finger went down, in px from the left edge. */
  x: number;
  dx: number;
  dy: number;
  /** How long the finger was down. */
  ms: number;
}

/** "left", "right", or null for a tap, a scroll, a slow drag or a swipe from the screen edge. */
export function flingDirection({ x, dx, dy, ms }: Fling): "left" | "right" | null {
  // The left edge belongs to the drawer gesture (and to Android's own back gesture).
  if (x < 28 || ms >= 500 || Math.abs(dx) < 80 || Math.abs(dy) > Math.abs(dx) * 0.6) return null;
  return dx < 0 ? "left" : "right";
}

/** The neighbour of `at` in that direction: a fling to the left shows what is on the right. */
export function neighbour<T>(all: readonly T[], at: T, dir: "left" | "right"): T | undefined {
  const i = all.indexOf(at);
  return i < 0 ? undefined : all[i + (dir === "left" ? 1 : -1)];
}
