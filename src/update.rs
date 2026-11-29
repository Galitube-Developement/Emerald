//! Check GitHub for a newer Emerald release, download the installer for this computer,
//! verify it against the release's SHA256SUMS, and start it.
use super::*;
use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/Galitube-Developement/Emerald/releases?per_page=30";
/// Release notes end here; what follows is the same install text on every release.
const NOTES_END: &str = "<!-- end of changes -->";
/// The install text that releases before the changelog carried instead of notes.
const OLD_BOILERPLATE: &str = "Rust Markdown client and self-hosted sync server.";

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
        .user_agent(concat!("Emerald/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout))
        .build()?)
}
/// `2.1.3` or `v2.1.3` as numbers. Anything after a `-` (a pre-release tag) is ignored.
fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split(['-', '+']).next()?;
    let mut it = v.split('.').map(|p| p.parse::<u64>().ok());
    let r = (it.next()??, it.next().unwrap_or(Some(0))?, it.next().unwrap_or(Some(0))?);
    it.next().is_none().then_some(r)
}
/// Whether `candidate` is a later version than `current`.
pub fn newer(current: &str, candidate: &str) -> bool {
    matches!((parse(current), parse(candidate)), (Some(a), Some(b)) if b > a)
}
/// The release file that installs the client on this computer.
fn installer_name() -> Option<&'static str> {
    if cfg!(windows) {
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
/// Ask GitHub for the latest release. `None` means this version is up to date.
/// `EMERALD_PRETEND_VERSION` makes the check act as that version, to try the update window.
pub fn check() -> Result<Option<Release>> {
    let current = std::env::var("EMERALD_PRETEND_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned());
    check_at(RELEASES, &current)
}
/// The changes part of a release's notes, without the install text after it.
fn changes_of(body: &str) -> Option<String> {
    let notes = body.split(NOTES_END).next().unwrap_or_default().trim();
    (!notes.is_empty() && !notes.starts_with(OLD_BOILERPLATE)).then(|| notes.to_owned())
}
fn check_at(url: &str, current: &str) -> Result<Option<Release>> {
    let list: Vec<GhRelease> = client(15)?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()?
        .error_for_status()?
        .json()?;
    let mut newer_ones: Vec<GhRelease> = list.into_iter().filter(|r| !r.draft && !r.prerelease && newer(current, &r.tag_name)).collect();
    newer_ones.sort_by_key(|r| std::cmp::Reverse(parse(&r.tag_name)));
    let mut newer_ones = newer_ones.into_iter();
    let Some(r) = newer_ones.next() else {
        return Ok(None);
    };
    let version = |tag: &str| tag.trim_start_matches(['v', 'V']).to_owned();
    let changes = std::iter::once(&r)
        .chain(newer_ones.as_slice())
        .filter_map(|x| Some((version(&x.tag_name), changes_of(x.body.as_deref()?)?)))
        .collect();
    let url_of = |name: &str| r.assets.iter().find(|a| a.name == name).map(|a| a.browser_download_url.clone());
    Ok(Some(Release {
        version: version(&r.tag_name),
        installer: installer_name().and_then(|n| Some((n.to_owned(), url_of(n)?))),
        sums: url_of("SHA256SUMS"),
        changes,
        page: r.html_url.clone(),
    }))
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
/// Install the downloaded update. Returns `true` when Emerald must quit now: a helper then
/// waits for it to close, installs the new version and starts it again. Returns `false`
/// when the installer was only opened for the user to finish.
pub fn install(path: &Path) -> Result<bool> {
    let pid = std::process::id().to_string();
    let exe = std::env::current_exe()?;
    let spawn = |c: &mut std::process::Command| c.spawn().map(|_| ()).map_err(|e| anyhow!("Couldn't start the installer: {e}"));
    if cfg!(windows) {
        // The MSI replaces the installed version (MajorUpgrade); /passive shows only progress.
        let q = |p: &Path| p.display().to_string().replace('\'', "''");
        let script = format!(
            "$m='{}'; $e='{}'; Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
             Start-Process msiexec -ArgumentList ('/i \"' + $m + '\" /passive') -Wait; Start-Process $e",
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
if command -v pkexec >/dev/null && command -v apt-get >/dev/null && pkexec apt-get install -y "$deb"; then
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
        ]);
        listener.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            let app = axum::Router::new().route("/list", axum::routing::get(move || async move { axum::Json(list) }));
            tokio::runtime::Runtime::new().unwrap().block_on(async move {
                axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app).await.unwrap();
            })
        });
        let r = check_at(&format!("{base}/list"), "2.2.4").unwrap().expect("newer release");
        assert_eq!(r.version, "2.4.0");
        let got: Vec<_> = r.changes.iter().map(|(v, n)| (v.as_str(), n.as_str())).collect();
        assert_eq!(got, [("2.4.0", "- D"), ("2.3.0", "- C"), ("2.2.5", "- B")]);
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
            let r = check_at(&format!("{base}/latest"), "2.1.3").unwrap().expect("newer release");
            assert_eq!(r.version, "99.0.0");
            assert!(check_at(&format!("{base}/latest"), "99.0.0").unwrap().is_none());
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
