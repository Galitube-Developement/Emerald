//! Check GitHub for a newer Emerald release, download the installer for this computer,
//! verify it against the release's SHA256SUMS, and start it.
use super::*;
use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/Galitube-Developement/Emerald/releases?per_page=30";
/// Release notes end here; what follows is the same install text on every release.
const NOTES_END: &str = "<!-- end of changes -->";
/// The install text that releases before the changelog carried instead of notes.
const OLD_BOILERPLATE: &str = "Rust Markdown client and self-hosted sync server.";

/// The version of this build, such as `2.4.0` or `2.4.1-nightly.57`. Release builds of
/// a beta or nightly set `EMERALD_VERSION`; everything else uses the version in Cargo.toml.
pub const VERSION: &str = match option_env!("EMERALD_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// Which releases this computer is offered.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channel {
    /// Releases from `main` only.
    #[default]
    Stable,
    /// Stable releases and betas: builds of the BetaAlpha branch (`v2.4.1-beta.12`), and
    /// tags with `-beta`, `-alpha` or `-rc`.
    Beta,
    /// Everything, including builds of the premade branch (`v2.4.1-nightly.57`).
    Nightly,
}
impl Channel {
    pub const ALL: [Channel; 3] = [Channel::Stable, Channel::Beta, Channel::Nightly];
    pub fn label(self) -> &'static str {
        match self {
            Channel::Stable => "Stable",
            Channel::Beta => "Beta",
            Channel::Nightly => "Nightly",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Channel::Stable => "Tested releases. Recommended.",
            Channel::Beta => "Beta and alpha versions: new features before they are released, which may still have rough edges.",
            Channel::Nightly => "A build of the latest changes, made every time they are pushed. Expect bugs.",
        }
    }
    /// Whether a release with this tag belongs to the channel.
    fn takes(self, tag: &str, prerelease: bool) -> bool {
        let pre = parse(tag).and_then(|v| v.pre);
        let beta = match pre.as_deref().and_then(|p| p.first()) {
            None => !prerelease,
            Some(Ident::Text(t)) => ["alpha", "beta", "rc"].contains(&t.to_ascii_lowercase().as_str()),
            Some(Ident::Num(_)) => false,
        };
        match self {
            Channel::Stable => !prerelease && pre.is_none(),
            Channel::Beta => beta || (pre.is_none() && !prerelease),
            Channel::Nightly => true,
        }
    }
}

/// A newer release than the one running.
#[derive(Clone, Debug)]
pub struct Release {
    /// Version without the leading `v`, such as `2.1.3`.
    pub version: String,
    /// The release page, for reading the notes or downloading by hand.
    pub page: String,
    /// What changed, newest version first: every release after the running one, as
    /// `(version, Markdown notes)`. Releases without notes are left out.
    pub changes: Vec<(String, String)>,
    /// An older version than the one running: the newest of a channel the user switched to.
    /// Installing it reinstalls Emerald.
    pub older: bool,
    /// The client installer for this computer and the checksum list, when the release has them.
    installer: Option<(String, String)>,
    sums: Option<String>,
}
impl Release {
    /// Whether "Update now" can download and start an installer for this computer.
    pub fn installable(&self) -> bool {
        self.installer.is_some() && self.sums.is_some()
    }
}
#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}
#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}
fn client(timeout: u64) -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        // GitHub sends release downloads through a redirect to its file storage.
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent(format!("Emerald/{VERSION}"))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout))
        .build()?)
}
/// One dot-separated part of a pre-release tag: `beta`, `57`.
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Ident {
    // Numbers sort before words, as semantic versioning has it.
    Num(u64),
    Text(String),
}
#[derive(PartialEq, Eq, Debug)]
struct Version {
    nums: (u64, u64, u64),
    /// `beta.1` in `2.4.0-beta.1`. A version without one is the release itself.
    pre: Option<Vec<Ident>>,
}
impl Ord for Version {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        // 2.4.0-beta.1 < 2.4.0-beta.2 < 2.4.0-nightly.3 < 2.4.0.
        self.nums.cmp(&o.nums).then_with(|| match (&self.pre, &o.pre) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(a), Some(b)) => a.cmp(b),
        })
    }
}
impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
/// `2.1.3`, `v2.1.3` or `2.4.0-beta.1`. Build metadata after `+` is ignored.
fn parse(v: &str) -> Option<Version> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next()?;
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let nums = (it.next()??, it.next().unwrap_or(Some(0))?, it.next().unwrap_or(Some(0))?);
    if it.next().is_some() {
        return None;
    }
    let pre = match pre {
        Some(p) if !p.is_empty() => Some(p.split('.').map(|i| i.parse().map(Ident::Num).unwrap_or_else(|_| Ident::Text(i.to_owned()))).collect()),
        Some(_) => return None,
        None => None,
    };
    Some(Version { nums, pre })
}
/// Whether `candidate` is a later version than `current`.
pub fn newer(current: &str, candidate: &str) -> bool {
    matches!((parse(current), parse(candidate)), (Some(a), Some(b)) if b > a)
}
/// The release file that installs the client on this computer.
fn installer_name() -> Option<&'static str> {
    if cfg!(all(target_os = "android", target_arch = "aarch64")) {
        // The Android app (mobile/) installs from its APK.
        Some("Emerald-Client_Android_arm64.apk")
    } else if cfg!(target_os = "android") {
        None
    } else if cfg!(windows) {
        Some("Emerald-Client_Windows_x64.msi")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("Emerald-Client_macOS_Arm64.dmg")
    } else if cfg!(target_os = "macos") {
        Some("Emerald-Client_macOS_Intel_x64.dmg")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        // Installed from the Flatpak bundle, or from the .deb package.
        Some(if std::env::var_os("FLATPAK_ID").is_some() { "Emerald-Client_Linux_x64.flatpak" } else { "Emerald-Client_Linux_x64.deb" })
    } else {
        None
    }
}
/// Ask GitHub for the latest release on `channel`. `None` means this version is up to date.
/// Right after switching channels (`switched`), the channel's newest release is offered even
/// when it is older than this version, so going back to Stable can go back to its version.
/// `EMERALD_PRETEND_VERSION` makes the check act as that version, to try the update window.
pub fn check(channel: Channel, switched: bool) -> Result<Option<Release>> {
    let current = std::env::var("EMERALD_PRETEND_VERSION").unwrap_or_else(|_| VERSION.to_owned());
    // EMERALD_RELEASES points the check at another release list, to try it out.
    let url = std::env::var("EMERALD_RELEASES").unwrap_or_else(|_| RELEASES.to_owned());
    check_at(&url, &current, channel, switched)
}
/// The changes part of a release's notes, without the install text after it.
fn changes_of(body: &str) -> Option<String> {
    let notes = body.split(NOTES_END).next().unwrap_or_default().trim();
    (!notes.is_empty() && !notes.starts_with(OLD_BOILERPLATE)).then(|| notes.to_owned())
}
fn check_at(url: &str, current: &str, channel: Channel, switched: bool) -> Result<Option<Release>> {
    let list: Vec<GhRelease> = client(15)?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()?
        .error_for_status()?
        .json()?;
    let mut in_channel: Vec<GhRelease> = list.into_iter().filter(|r| !r.draft && parse(&r.tag_name).is_some() && channel.takes(&r.tag_name, r.prerelease)).collect();
    in_channel.sort_by(|a, b| parse(&b.tag_name).cmp(&parse(&a.tag_name)));
    let older = !in_channel.first().is_some_and(|r| newer(current, &r.tag_name));
    if older {
        // Nothing newer. After a switch, offer the channel's newest unless it is this version.
        let newest = in_channel.into_iter().next().filter(|r| switched && parse(&r.tag_name) != parse(current));
        return Ok(newest.map(|r| release(r, Vec::new(), true)));
    }
    let mut newer_ones = in_channel.into_iter().filter(|r| newer(current, &r.tag_name));
    let r = newer_ones.next().expect("a newer release");
    let newer_ones: Vec<GhRelease> = newer_ones.collect();
    // Nightly builds of the same work share their notes: show those once.
    let mut changes: Vec<(String, String)> = Vec::new();
    for (v, notes) in newer_ones.iter().filter_map(|x| Some((version(&x.tag_name), changes_of(x.body.as_deref()?)?))) {
        if !changes.iter().any(|(_, n)| *n == notes) {
            changes.push((v, notes));
        }
    }
    Ok(Some(release(r, changes, false)))
}
fn version(tag: &str) -> String {
    tag.trim_start_matches(['v', 'V']).to_owned()
}
/// What to offer for `r`; `changes` are the notes of the releases after it, newest first.
fn release(r: GhRelease, mut changes: Vec<(String, String)>, older: bool) -> Release {
    if let Some(notes) = r.body.as_deref().and_then(changes_of) {
        // Shared notes go under the newest version that has them.
        changes.retain(|(_, n)| *n != notes);
        changes.insert(0, (version(&r.tag_name), notes));
    }
    let url_of = |name: &str| r.assets.iter().find(|a| a.name == name).map(|a| a.browser_download_url.clone());
    Release {
        version: version(&r.tag_name),
        installer: installer_name().and_then(|n| Some((n.to_owned(), url_of(n)?))),
        sums: url_of("SHA256SUMS"),
        changes,
        page: r.html_url.clone(),
        older,
    }
}
/// The expected SHA-256 of `name` in a `sha256sum` listing.
fn expected_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then(|| hash.trim().to_ascii_lowercase())
    })
}
/// Download this computer's installer into `dir` and check it against SHA256SUMS.
pub fn download(r: &Release, dir: &Path) -> Result<PathBuf> {
    let ((name, url), sums) = match (&r.installer, &r.sums) {
        (Some(i), Some(s)) => (i, s),
        _ => anyhow::bail!("This release has no installer for this computer. Download it from the release page."),
    };
    let http = client(600)?;
    let sums = http.get(sums).send()?.error_for_status()?.text()?;
    let want = expected_hash(&sums, name).ok_or_else(|| anyhow!("The release doesn't list a checksum for {name}"))?;
    let data = http.get(url).send()?.error_for_status()?.bytes()?;
    ensure!(digest(&data) == want, "The downloaded installer doesn't match its checksum. Try again later.");
    let path = dir.join(name);
    atomic(&path, &data)?;
    Ok(path)
}
/// Where installers are downloaded. Inside the Flatpak sandbox this folder is also visible
/// to the host, which has to install the bundle.
pub fn download_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("Emerald").join("update")
}
/// A folder the Windows installer saved for Emerald (`InstallDir` or `VaultsDir`), without
/// its trailing backslash.
#[cfg(windows)]
pub fn installer_folder(name: &str) -> Option<PathBuf> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\Galitube Productions\\Emerald").ok()?;
    let dir: String = key.get_value(name).ok()?;
    let dir = dir.trim().trim_end_matches(['\\', '/']);
    // A drive root like "D:" needs its backslash back, or it means "D:'s current folder".
    (!dir.is_empty()).then(|| PathBuf::from(if dir.ends_with(':') { format!("{dir}\\") } else { dir.to_owned() }))
}
#[cfg(not(windows))]
pub fn installer_folder(_name: &str) -> Option<PathBuf> {
    None
}
/// The msiexec properties that install an update into the folders picked at the first install.
/// The installer finds them in the registry by itself; passing them also covers a downgrade,
/// which uninstalls first. No trailing backslash: msiexec would read `\"` as a quote.
fn msi_folders(install: Option<PathBuf>, vaults: Option<PathBuf>) -> String {
    let prop = |k: &str, v: Option<PathBuf>| {
        v.map(|v| v.display().to_string().trim_end_matches('\\').to_owned()).filter(|v| !v.is_empty() && !v.ends_with(':') && !v.contains('"')).map(|v| format!(" {k}=\"{v}\"")).unwrap_or_default()
    };
    (prop("INSTALL", install) + &prop("VAULTSDIR", vaults)).replace('\'', "''")
}
/// The Windows downgrade: an elevated script that removes the installed Emerald and installs
/// the older MSI, and the command that waits for this process to end, runs it and restarts.
fn downgrade_scripts(path: &Path, script: &Path, exe: &Path, pid: &str, folders: &str) -> (String, String) {
    let q = |p: &Path| p.display().to_string().replace('\'', "''");
    let body = format!(
        "$ErrorActionPreference = 'Continue'\r\n\
         Get-ChildItem 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall' | Get-ItemProperty |\r\n\
         Where-Object {{ $_.DisplayName -eq 'Emerald' -and $_.PSChildName -like '{{*' }} |\r\n\
         ForEach-Object {{ Start-Process msiexec -ArgumentList ('/x ' + $_.PSChildName + ' /passive') -Wait }}\r\n\
         Start-Process msiexec -ArgumentList ('/i \"' + '{}' + '\" /passive{}') -Wait\r\n",
        q(path),
        folders
    );
    let outer = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
         Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList ('-NoProfile -ExecutionPolicy Bypass -File \"' + '{}' + '\"'); \
         Start-Process '{}'",
        q(script),
        q(exe)
    );
    (body, outer)
}
/// Install the downloaded update (an `older` version reinstalls Emerald). Returns `true` when
/// Emerald must quit now: a helper then waits for it to close, installs the version and
/// starts it again. Returns `false` when the installer was only opened for the user to finish.
pub fn install(path: &Path, older: bool) -> Result<bool> {
    let pid = std::process::id().to_string();
    let exe = std::env::current_exe()?;
    let spawn = |c: &mut std::process::Command| c.spawn().map(|_| ()).map_err(|e| anyhow!("Couldn't start the installer: {e}"));
    if cfg!(windows) && older {
        // Installers up to 2.3.2 refuse to replace a newer version, so remove the installed
        // Emerald first (settings and vaults stay), then install. One elevated script, so
        // Windows asks for permission once.
        let script = path.with_extension("ps1");
        let folders = msi_folders(installer_folder("InstallDir"), installer_folder("VaultsDir"));
        let (body, outer) = downgrade_scripts(path, &script, &exe, &pid, &folders);
        atomic(&script, body.as_bytes())?;
        spawn(std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &outer]))?;
        return Ok(true);
    }
    if cfg!(windows) {
        // The MSI replaces the installed version (MajorUpgrade); /passive shows only progress.
        let q = |p: &Path| p.display().to_string().replace('\'', "''");
        let folders = msi_folders(installer_folder("InstallDir"), installer_folder("VaultsDir"));
        let script = format!(
            "$m='{}'; $e='{}'; Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
             Start-Process msiexec -ArgumentList ('/i \"' + $m + '\" /passive{folders}') -Wait; Start-Process $e",
            q(path),
            q(&exe)
        );
        spawn(std::process::Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]))?;
        return Ok(true);
    }
    if cfg!(target_os = "macos") {
        // Replace the running Emerald.app with the one in the disk image, then reopen it. If
        // the app can't be replaced (no write access), open the disk image instead.
        let bundle = exe.ancestors().nth(3).filter(|b| b.extension().is_some_and(|e| e == "app"));
        let Some(bundle) = bundle else {
            spawn(std::process::Command::new("open").arg(path))?;
            return Ok(false);
        };
        const SCRIPT: &str = r#"pid=$1 dmg=$2 app=$3
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
mnt=$(mktemp -d)
if hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$dmg" >/dev/null && [ -d "$mnt/Emerald.app" ]; then
  rm -rf "$app.old"
  if mv "$app" "$app.old"; then
    if ditto "$mnt/Emerald.app" "$app"; then rm -rf "$app.old"; else rm -rf "$app"; mv "$app.old" "$app"; fi
    hdiutil detach "$mnt" >/dev/null
    open "$app"
    exit
  fi
  hdiutil detach "$mnt" >/dev/null
fi
open "$dmg""#;
        spawn(std::process::Command::new("sh").args(["-c", SCRIPT, "sh", &pid]).arg(path).arg(bundle))?;
        return Ok(true);
    }
    if std::env::var_os("FLATPAK_ID").is_some() {
        // The host installs the bundle; the new version starts once this one has closed.
        const SCRIPT: &str = r#"flatpak install --user -y --reinstall "$1" && sleep 2 && flatpak run dev.emerald.Vault"#;
        spawn(std::process::Command::new("flatpak-spawn").args(["--host", "sh", "-c", SCRIPT, "sh"]).arg(path))?;
        return Ok(true);
    }
    // Debian and Ubuntu: install with a graphical password prompt, then start again. Without
    // pkexec or apt, or if the user cancels, open the package in the software installer.
    const SCRIPT: &str = r#"pid=$1 deb=$2 exe=$3
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
if command -v pkexec >/dev/null && command -v apt-get >/dev/null && pkexec apt-get install -y --allow-downgrades "$deb"; then
  exec "$exe"
fi
xdg-open "$deb""#;
    spawn(std::process::Command::new("sh").args(["-c", SCRIPT, "sh", &pid]).arg(path).arg(&exe))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_compare_by_number() {
        assert!(newer("2.1.2", "v2.1.3"));
        assert!(newer("2.1.9", "2.1.10"));
        assert!(newer("2.1.3", "3.0"));
        assert!(!newer("2.1.3", "v2.1.3"));
        assert!(!newer("2.2.0", "2.1.9"));
        assert!(!newer("2.1.3", "nightly"));
        assert!(!newer("2.1.3", "2.1.3-beta"));
    }
    #[test]
    fn prereleases_come_before_their_release() {
        assert!(newer("2.4.0-beta.1", "2.4.0-beta.2"));
        assert!(newer("2.4.0-beta.9", "2.4.0-beta.10"));
        assert!(newer("2.4.0-beta.2", "2.4.0"));
        assert!(newer("2.3.1", "2.3.2-nightly.4"));
        assert!(newer("2.3.2-nightly.4", "2.3.2-nightly.12"));
        assert!(!newer("2.4.0", "2.4.0-nightly.99"));
        assert!(!newer("2.4.0-rc.1", "2.4.0-beta.5"));
    }
    #[test]
    fn channels_pick_their_releases() {
        use Channel::*;
        assert!(Stable.takes("v2.4.0", false));
        assert!(!Stable.takes("v2.4.0-beta.1", true));
        assert!(!Stable.takes("v2.4.0", true));
        assert!(Beta.takes("v2.4.0", false));
        assert!(Beta.takes("v2.4.0-beta.1", true));
        assert!(Beta.takes("v2.4.0-RC.1", true));
        assert!(!Beta.takes("v2.4.1-nightly.57", true));
        assert!(Nightly.takes("v2.4.1-nightly.57", true));
        assert!(Nightly.takes("v2.4.0-beta.1", true));
        assert!(Nightly.takes("v2.4.0", false));
    }
    #[test]
    fn downgrade_script_removes_then_installs() {
        let (body, outer) = downgrade_scripts(Path::new(r"C:\Users\O'Neil\AppData\Local\Emerald\update\Emerald.msi"), Path::new(r"C:\u\Emerald.ps1"), Path::new(r"C:\Program Files\Emerald\emerald.exe"), "42", &msi_folders(Some(r"D:\Apps\Emerald\".into()), None));
        println!("--- script\n{body}\n--- command\n{outer}");
        let remove = body.find("/x ").unwrap();
        let install = body.find("/i ").unwrap();
        assert!(remove < install);
        assert!(body.contains("O''Neil"), "single quotes are doubled for PowerShell");
        assert!(outer.contains("Wait-Process -Id 42") && outer.contains("-Verb RunAs"));
    }
    #[test]
    fn updates_keep_the_chosen_folders() {
        let f = msi_folders(Some(r"D:\Apps\Emerald\".into()), Some(r"E:\O'Neil\Vaults".into()));
        assert_eq!(f, r#" INSTALL="D:\Apps\Emerald" VAULTSDIR="E:\O''Neil\Vaults""#);
        assert_eq!(msi_folders(None, None), "");
        assert_eq!(msi_folders(Some(r"D:\".into()), None), "", "a drive root is left to the registry");
    }
    #[test]
    fn checksums_are_found_by_file_name() {
        let sums = "AB12  Emerald-Client_Windows_x64.msi\ncd34 *Emerald-Client_Linux_x64.deb\n";
        assert_eq!(expected_hash(sums, "Emerald-Client_Windows_x64.msi").as_deref(), Some("ab12"));
        assert_eq!(expected_hash(sums, "Emerald-Client_Linux_x64.deb").as_deref(), Some("cd34"));
        assert_eq!(expected_hash(sums, "Emerald-Client_macOS_Arm64.dmg"), None);
    }
    #[test]
    fn notes_skip_install_text_and_old_boilerplate() {
        assert_eq!(changes_of("- Fixed a bug

<!-- end of changes -->

Install it.").as_deref(), Some("- Fixed a bug"));
        assert_eq!(changes_of("Rust Markdown client and self-hosted sync server. Install the client."), None);
        assert_eq!(changes_of("<!-- end of changes -->
Install it."), None);
        assert_eq!(changes_of("Hand-written notes").as_deref(), Some("Hand-written notes"));
    }
    #[test]
    fn changes_cover_every_newer_release() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let rel = |tag: &str, body: &str| serde_json::json!({"tag_name": tag, "html_url": "p", "body": body});
        let list = serde_json::json!([
            rel("v2.3.0", "- C
<!-- end of changes -->
Install"),
            rel("v2.2.6", "Rust Markdown client and self-hosted sync server."),
            rel("v2.4.0", "- D"),
            rel("v2.2.5", "- B"),
            rel("v2.2.4", "- A"),
            serde_json::json!({"tag_name": "v2.5.0-beta.1", "html_url": "p", "body": "- E", "prerelease": true}),
        ]);
        listener.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            let app = axum::Router::new().route("/list", axum::routing::get(move || async move { axum::Json(list) }));
            tokio::runtime::Runtime::new().unwrap().block_on(async move {
                axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app).await.unwrap();
            })
        });
        let r = check_at(&format!("{base}/list"), "2.2.4", Channel::Stable, false).unwrap().expect("newer release");
        assert_eq!(r.version, "2.4.0");
        let got: Vec<_> = r.changes.iter().map(|(v, n)| (v.as_str(), n.as_str())).collect();
        assert_eq!(got, [("2.4.0", "- D"), ("2.3.0", "- C"), ("2.2.5", "- B")]);
        let beta = check_at(&format!("{base}/list"), "2.2.4", Channel::Beta, false).unwrap().expect("newer beta");
        assert_eq!(beta.version, "2.5.0-beta.1");
        assert_eq!(beta.changes.len(), 4);
        assert!(check_at(&format!("{base}/list"), "2.5.0-beta.1", Channel::Stable, false).unwrap().is_none());
        // Back to Stable from the beta: only right after switching is the older 2.4.0 offered.
        let back = check_at(&format!("{base}/list"), "2.5.0-beta.1", Channel::Stable, true).unwrap().expect("older stable");
        assert_eq!((back.version.as_str(), back.older), ("2.4.0", true));
        assert_eq!(back.changes, [("2.4.0".to_owned(), "- D".to_owned())]);
        assert!(check_at(&format!("{base}/list"), "2.4.0", Channel::Stable, true).unwrap().is_none());
        assert!(!check_at(&format!("{base}/list"), "2.2.4", Channel::Stable, true).unwrap().unwrap().older);
    }
    #[test]
    fn downloads_are_verified() {
        // A fake GitHub: the release API, the checksum list and the installer.
        let installer = b"installer bytes".to_vec();
        let good = digest(&installer);
        let dir = tempfile::tempdir().unwrap();
        let name = installer_name().unwrap_or("Emerald-Client_Linux_x64.deb");
        for (hash, ok) in [(good, true), ("0".repeat(64), false)] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let release = serde_json::json!([{
                "tag_name": "v99.0.0", "html_url": format!("{base}/page"), "body": "notes",
                "assets": [
                    {"name": name, "browser_download_url": format!("{base}/installer")},
                    {"name": "SHA256SUMS", "browser_download_url": format!("{base}/sums")},
                ]
            }]);
            let sums = format!("{hash}  {name}\n");
            let body = installer.clone();
            listener.set_nonblocking(true).unwrap();
            std::thread::spawn(move || {
                let app = axum::Router::new()
                    .route("/latest", axum::routing::get(move || async move { axum::Json(release) }))
                    .route("/sums", axum::routing::get(move || async move { sums }))
                    .route("/installer", axum::routing::get(move || async move { body }));
                tokio::runtime::Runtime::new().unwrap().block_on(async move {
                    axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app).await.unwrap();
                })
            });
            let r = check_at(&format!("{base}/latest"), "2.1.3", Channel::Stable, false).unwrap().expect("newer release");
            assert_eq!(r.version, "99.0.0");
            assert!(check_at(&format!("{base}/latest"), "99.0.0", Channel::Stable, false).unwrap().is_none());
            if installer_name().is_none() {
                return;
            }
            let got = download(&r, dir.path());
            assert_eq!(got.is_ok(), ok, "{got:?}");
            if ok {
                assert_eq!(fs::read(got.unwrap()).unwrap(), installer);
            }
        }
    }
}
