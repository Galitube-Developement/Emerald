// Run with `npm test` (Node's built-in test runner; Node 23.6+ runs TypeScript as is).
import { test } from "node:test";
import assert from "node:assert/strict";
import { escapeTaskNumbers } from "../src/tasknumbers.ts";

test("a task starting with a number keeps it as text", () => {
  assert.equal(escapeTaskNumbers("- [x] 1. Commands\n- [ ] 12) Two"), "- [x] 1\\. Commands\n- [ ] 12\\) Two");
});

test("tasks in quotes and nested lists", () => {
  assert.equal(escapeTaskNumbers("> - [ ] 3. a\n  * [X] 4. b"), "> - [ ] 3\\. a\n  * [X] 4\\. b");
});

test("ordinary lists and task text are left alone", () => {
  const src = "1. one\n- [ ] Beispiel 2. x\n- 1. nested\n- [ ] 2024.12 report";
  assert.equal(escapeTaskNumbers(src), src);
});

test("fenced code is left alone", () => {
  const src = "```md\n- [x] 1. in code\n```\n- [x] 1. out";
  assert.equal(escapeTaskNumbers(src), "```md\n- [x] 1. in code\n```\n- [x] 1\\. out");
});
