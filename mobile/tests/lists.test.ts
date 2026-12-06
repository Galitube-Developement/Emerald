import { test } from "node:test";
import assert from "node:assert/strict";
import { applyListStyle, bulletGlyph, listStyleOf } from "../src/lists.ts";

test("recognises each list style", () => {
  assert.equal(listStyleOf("- a"), "bullet");
  assert.equal(listStyleOf("* a"), "dash");
  assert.equal(listStyleOf("  + a"), "arrow");
  assert.equal(listStyleOf("12. a"), "number");
  assert.equal(listStyleOf("3) a"), "number");
  assert.equal(listStyleOf("plain"), null);
  assert.equal(listStyleOf("-no space"), null);
});

test("plain lines become a list", () => {
  assert.deepEqual(applyListStyle(["a", "b"], "dash"), ["* a", "* b"]);
  assert.deepEqual(applyListStyle(["a", "b"], "arrow"), ["+ a", "+ b"]);
  assert.deepEqual(applyListStyle([""], "bullet"), ["- "]);
});

test("numbers count up and keep indentation", () => {
  assert.deepEqual(applyListStyle(["a", "b", "  c", "  d", "e"], "number"), ["1. a", "2. b", "  1. c", "  2. d", "3. e"]);
});

test("a numbered list goes on from the line above", () => {
  assert.deepEqual(applyListStyle(["c"], "number", "2. b"), ["3. c"]);
  assert.deepEqual(applyListStyle(["c"], "number", "- b"), ["1. c"]);
});

test("switching style keeps task boxes", () => {
  assert.deepEqual(applyListStyle(["- [ ] a", "- [x] b"], "number"), ["1. [ ] a", "2. [x] b"]);
  assert.deepEqual(applyListStyle(["1. a", "2. b"], "dash"), ["* a", "* b"]);
});

test("the same style again removes the list", () => {
  assert.deepEqual(applyListStyle(["* a", "", "* b"], "dash"), ["a", "", "b"]);
  assert.deepEqual(applyListStyle(["1. a", "2. b"], "number"), ["a", "b"]);
});

test("glyphs", () => {
  assert.equal(bulletGlyph("-"), "•");
  assert.equal(bulletGlyph("*"), "–");
  assert.equal(bulletGlyph("+"), "›");
});
