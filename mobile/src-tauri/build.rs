fn main() {
    // `STORE=play` (build-apk.sh) builds the Google Play version: Play delivers updates, so
    // the in-app updater and its installer plugin are left out (`#[cfg(play)]`).
    println!("cargo::rustc-check-cfg=cfg(play)");
    println!("cargo::rerun-if-env-changed=STORE");
    if std::env::var("STORE").as_deref() == Ok("play") {
        println!("cargo::rustc-cfg=play");
    }
    tauri_build::build()
}
