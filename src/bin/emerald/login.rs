//! "Start at login": an entry the operating system runs when the user logs in. It starts
//! Emerald with `--login`, which syncs in the background if that is turned on and opens
//! the window otherwise. The entry itself is the setting, so what Settings shows is what
//! the system will do, even after the user removes it with the system's own tools.
use anyhow::{Context, Result};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::path::PathBuf;

/// The program and arguments the login entry runs.
fn command() -> Result<Vec<String>> {
    #[cfg(target_os = "linux")]
    {
        // Inside Flatpak the binary's path only exists in the sandbox.
        if let Ok(id) = std::env::var("FLATPAK_ID") {
            return Ok(vec!["flatpak".into(), "run".into(), id, "--login".into()]);
        }
        // An AppImage runs from a temporary mount; the image file is what stays.
        if let Some(image) = std::env::var_os("APPIMAGE") {
            return Ok(vec![image.to_string_lossy().into_owned(), "--login".into()]);
        }
    }
    let exe = std::env::current_exe().context("Couldn't find Emerald's program file")?;
    Ok(vec![exe.to_string_lossy().into_owned(), "--login".into()])
}

#[cfg(target_os = "linux")]
fn entry() -> Result<PathBuf> {
    // Flatpak points the config folder into the sandbox; autostart is read from the real one.
    let dir = if std::env::var_os("FLATPAK_ID").is_some() { dirs::home_dir().map(|h| h.join(".config")) } else { dirs::config_dir() };
    Ok(dir.context("Missing configuration directory")?.join("autostart/dev.emerald.Vault.desktop"))
}
#[cfg(target_os = "linux")]
fn write_entry(cmd: &[String]) -> Result<()> {
    /// Quote an argument as the Desktop Entry spec asks for `Exec`.
    fn quote(a: &str) -> String {
        if !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:+,@".contains(c)) {
            return a.to_owned();
        }
        let mut q = String::from("\"");
        for c in a.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                q.push('\\');
            }
            q.push(c);
        }
        q.push('"');
        // `%` starts a field code, and a literal one is written twice.
        q.replace('%', "%%")
    }
    let exec: Vec<String> = cmd.iter().map(|a| quote(a)).collect();
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Emerald\nComment=Sync your Emerald vaults in the background\nExec={}\nIcon=dev.emerald.Vault\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec.join(" ")
    );
    let p = entry()?;
    std::fs::create_dir_all(p.parent().unwrap())?;
    emerald::atomic(&p, text.as_bytes()).with_context(|| format!("Couldn't write {}", p.display()))
}

#[cfg(target_os = "macos")]
fn entry() -> Result<PathBuf> {
    Ok(dirs::home_dir().context("Missing home directory")?.join("Library/LaunchAgents/dev.emerald.vault.login.plist"))
}
#[cfg(target_os = "macos")]
fn write_entry(cmd: &[String]) -> Result<()> {
    fn xml(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }
    let args: String = cmd.iter().map(|a| format!("\t\t<string>{}</string>\n", xml(a))).collect();
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t<string>dev.emerald.vault.login</string>\n\t<key>ProgramArguments</key>\n\t<array>\n{args}\t</array>\n\t<key>RunAtLoad</key>\n\t<true/>\n\t<key>LimitLoadToSessionType</key>\n\t<string>Aqua</string>\n\t<key>ProcessType</key>\n\t<string>Interactive</string>\n</dict>\n</plist>\n"
    );
    let p = entry()?;
    std::fs::create_dir_all(p.parent().unwrap())?;
    emerald::atomic(&p, text.as_bytes()).with_context(|| format!("Couldn't write {}", p.display()))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn enabled() -> bool {
    entry().is_ok_and(|p| p.exists())
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn set(on: bool) -> Result<()> {
    if on {
        return write_entry(&command()?);
    }
    match std::fs::remove_file(entry()?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE: &str = "Emerald";
#[cfg(windows)]
fn run_key(write: bool) -> std::io::Result<winreg::RegKey> {
    use winreg::enums::*;
    let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
    if write {
        hkcu.create_subkey(RUN_KEY).map(|(k, _)| k)
    } else {
        hkcu.open_subkey(RUN_KEY)
    }
}
#[cfg(windows)]
pub fn enabled() -> bool {
    run_key(false).and_then(|k| k.get_value::<String, _>(VALUE)).is_ok()
}
#[cfg(windows)]
pub fn set(on: bool) -> Result<()> {
    let key = run_key(true).context("Couldn't open the list of programs that start at login")?;
    if on {
        let cmd = command()?;
        let line = format!("\"{}\" {}", cmd[0], cmd[1..].join(" "));
        key.set_value(VALUE, &line).context("Couldn't add Emerald to the programs that start at login")?;
    } else {
        match key.delete_value(VALUE) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).context("Couldn't remove Emerald from the programs that start at login"),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn enabled() -> bool {
    false
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn set(_: bool) -> Result<()> {
    anyhow::bail!("Starting at login isn't supported on this system")
}

/// Point an existing entry at this copy of Emerald, in case the app was moved or updated
/// to a new place since the entry was made.
pub fn refresh() {
    if enabled() {
        let _ = set(true);
    }
}
