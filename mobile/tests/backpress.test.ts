import { test } from "node:test";
import assert from "node:assert/strict";
import { EXIT_WINDOW_MS, homeBack } from "../src/backpress.ts";

test("the first press on the home screen only shows the hint", () => {
  assert.deepEqual(homeBack(10_000, 0), { exit: false, lastHint: 10_000 });
});

test("a second press soon after closes the app", () => {
  assert.deepEqual(homeBack(10_000 + EXIT_WINDOW_MS, 10_000), { exit: true, lastHint: 0 });
});

test("a second press too late shows the hint again", () => {
  assert.deepEqual(homeBack(10_001 + EXIT_WINDOW_MS, 10_000), { exit: false, lastHint: 10_001 + EXIT_WINDOW_MS });
});
