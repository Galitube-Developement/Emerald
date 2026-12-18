import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { MAX_NOTES, notesFile, parseNotes } from "../play/notes.mjs";

test("notes are read per language", () => {
  assert.deepEqual(parseNotes("<de-DE>\nHallo\n</de-DE>\n<en-US>\nHello\n</en-US>\n"), [
    { language: "de-DE", text: "Hallo" },
    { language: "en-US", text: "Hello" },
  ]);
});

test("notes longer than Google Play allows are refused", () => {
  assert.throws(() => parseNotes(`<en-US>${"x".repeat(MAX_NOTES + 1)}</en-US>`), /at most/);
});

test("a file without language blocks is refused", () => {
  assert.throws(() => parseNotes("Just text"), /No notes/);
});

test("a beta uses the notes of its version", () => {
  assert.equal(notesFile("2.5.0-beta.3"), "release-notes-2.5.0.txt");
  assert.equal(notesFile("2.5.0"), "release-notes-2.5.0.txt");
});

test("every notes file in mobile/play can be uploaded", () => {
  const dir = new URL("../play/", import.meta.url);
  for (const f of readdirSync(dir).filter((f) => /^release-notes-.*\.txt$/.test(f))) {
    assert.doesNotThrow(() => parseNotes(readFileSync(new URL(f, dir), "utf8")), f);
  }
});
