// Run with `npm test` (Node's built-in test runner; Node 23.6+ runs TypeScript as is).
import { test } from "node:test";
import assert from "node:assert/strict";
import { parsePairLink } from "../src/pairlink.ts";

// The same link the desktop's emerald::pair_link builds (Rust url crate encoding).
const desktop = "emerald://pair?server=http%3A%2F%2F192.168.1.20%3A7878&code=K7QM-9XAT&vault=My+Notes+%26+Ideas";

test("reads a full pairing link", () => {
  assert.deepEqual(parsePairLink(desktop), { server: "http://192.168.1.20:7878", code: "K7QM-9XAT", vault: "My Notes & Ideas" });
});

test("a link without a vault", () => {
  assert.deepEqual(parsePairLink("emerald://pair?server=https%3A%2F%2Fnotes.example.org&code=K7QM-9XAT"), {
    server: "https://notes.example.org",
    code: "K7QM-9XAT",
    vault: null,
  });
});

test("a plain web address fills only the server", () => {
  assert.deepEqual(parsePairLink(" https://notes.example.org/ "), { server: "https://notes.example.org/", code: null, vault: null });
});

test("anything else is not a pairing link", () => {
  assert.equal(parsePairLink("hello"), null);
  assert.equal(parsePairLink("emerald://open?x=1"), null);
  assert.equal(parsePairLink("emerald://pair?server=x"), null);
  assert.equal(parsePairLink("emerald://pair?code=K7QM-9XAT"), null);
  assert.equal(parsePairLink("mailto:me@example.org"), null);
});

// Android WebViews before Chromium 130 parse `emerald://pair?…` with an empty hostname.
test("reads the link on WebViews with the old URL rules", () => {
  const Real = globalThis.URL;
  class OldURL extends Real {
    get hostname() {
      return this.protocol === "emerald:" ? "" : super.hostname;
    }
  }
  globalThis.URL = OldURL as typeof URL;
  try {
    assert.equal(parsePairLink(desktop)?.vault, "My Notes & Ideas");
  } finally {
    globalThis.URL = Real;
  }
});
