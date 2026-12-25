import assert from "node:assert/strict";
import test from "node:test";
import { flingDirection, neighbour } from "../src/fling.ts";

test("a quick sideways swipe is a fling; taps, scrolls, slow drags and edge swipes are not", () => {
  const f = { x: 200, dx: -120, dy: 10, ms: 200 };
  assert.equal(flingDirection(f), "left");
  assert.equal(flingDirection({ ...f, dx: 120 }), "right");
  assert.equal(flingDirection({ ...f, dx: -30 }), null);
  assert.equal(flingDirection({ ...f, dy: 100 }), null);
  assert.equal(flingDirection({ ...f, ms: 800 }), null);
  assert.equal(flingDirection({ ...f, x: 10, dx: 120 }), null);
});

test("flinging pages through the tabs and stops at both ends", () => {
  const tabs = ["home", "notes", "search", "more"];
  assert.equal(neighbour(tabs, "home", "left"), "notes");
  assert.equal(neighbour(tabs, "notes", "right"), "home");
  assert.equal(neighbour(tabs, "home", "right"), undefined);
  assert.equal(neighbour(tabs, "more", "left"), undefined);
});
