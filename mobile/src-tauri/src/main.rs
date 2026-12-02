// Desktop entry point, only used to try the app with `npm run tauri dev` on a computer.
// Android starts the app through `emerald_mobile_lib::run` (see `mobile_entry_point`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    emerald_mobile_lib::run()
}
