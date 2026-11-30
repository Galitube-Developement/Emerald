fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/emerald.ico");
    // Windows builds (also those made on another system) carry the icon and the names that
    // Explorer and Task Manager show. Without a FileDescription, Task Manager lists the
    // process by its file name, "emerald".
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for (binary, name) in [("emerald", "Emerald"), ("emerald-server", "Emerald Server")] {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/emerald.ico")
            .set("FileDescription", name)
            .set("ProductName", name)
            .set("CompanyName", "Galitube Productions")
            .set("OriginalFilename", &format!("{binary}.exe"));
        res.compile_for(binary).expect("embed Windows resources");
    }
}
