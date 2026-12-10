// Run with `npm test`. The Settings pages and the groups they are listed under.
import { test } from "node:test";
import assert from "node:assert/strict";
import { GROUPS, groups, LABELS } from "../src/settingsNav.ts";

test("every section once", () => {
  const all = GROUPS.flatMap(([, ids]) => ids);
  assert.equal(all.length, 8);
  assert.equal(new Set(all).size, 8);
  for (const id of all) assert.ok(LABELS[id], `label for ${id}`);
});

test("play hides updates", () => {
  assert.ok(!groups(true).flatMap(([, ids]) => ids).includes("updates"));
  assert.ok(groups(false).flatMap(([, ids]) => ids).includes("updates"));
});

test("group names", () => {
  assert.deepEqual(GROUPS.map(([n]) => n), ["Sync", "General", "Preferences", "About"]);
});

test("every overlay section is a page", () => {
  const all = GROUPS.flatMap(([, ids]) => ids);
  for (const id of ["sync", "appearance", "vaults", "updates", "about"] as const) assert.ok(all.includes(id), id);
});
