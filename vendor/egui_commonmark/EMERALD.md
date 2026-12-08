# egui_commonmark 0.20.0, changed for Emerald

A copy of [egui_commonmark](https://github.com/lampsitter/egui_commonmark) 0.20.0 from
crates.io (MIT or Apache-2.0, see the licence files here), used through `[patch.crates-io]`
in Emerald's `Cargo.toml`. Every change is marked with an `Emerald:` comment:

- `src/lib.rs`: `List::start_item` returns the item's marker instead of drawing it, and
  `List::marker` draws it. A task item's bullet is left out, so its checkbox stands there.
- `src/parsers/pulldown.rs`: the marker is drawn with the event after the item starts (a
  `TaskListMarker` means a task), the checkbox gets the same gap as a bullet, and a heading
  that is the very first thing gets no blank line above it.

To update: copy the new release over this folder (leaving out `.cargo-ok`,
`.cargo_vcs_info.json`, `Cargo.lock` and `Cargo.toml.orig`), apply the changes again and
keep this file.
