//! Emerald for Android: the Rust side of the app. The React interface calls the commands
//! below through Tauri's `invoke`. Vaults are ordinary folders of Markdown files in the
//! app's private storage and sync with an Emerald server through the same engine as the
//! desktop client (`emerald::sync`).

mod notes;
mod vault;

use anyhow::{anyhow, ensure, Result};
use emerald::sync::{self, Connection};
use emerald::update::{self, Channel, Release};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{Emitter, Manager, State};
use vault::Local;

/// What the app remembers between launches, in `<app data>/app.json`. Holds the server
/// token, so it stays in the app's private storage and is never shown to the interface.
#[derive(Serialize, Deserialize, Default)]
struct Config {
    #[serde(default)]
    vaults: Vec<String>,
    #[serde(default)]
    last: Option<String>,
    /// Sync connection per local vault name.
    #[serde(default)]
    connections: BTreeMap<String, Connection>,
    /// Which releases Settings › Updates offers. Nightly until the app is in a stable
    /// release: only nightly builds carry the APK so far.
    #[serde(default = "nightly")]
    channel: Channel,
}

fn nightly() -> Channel {
    Channel::Nightly
}

struct Open {
    name: String,
    vault: emerald::Vault,
    local: Local,
    /// Set to stop the live-sync thread of this vault.
    stop: Arc<AtomicBool>,
}

struct App {
    data: PathBuf,
    config: Mutex<Config>,
    open: Mutex<Option<Arc<Open>>>,
    /// A token obtained with a pairing code, kept until the person picks a server vault.
    paired: Mutex<Option<(String, String)>>,
    /// One sync lock per vault, shared by every pass on it (live thread or manual).
    locks: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
    /// The newer release the last update check found, for "Install".
    update: Mutex<Option<Release>>,
    /// Where updates are downloaded: the app's cache folder, which Android's package
    /// installer can read through the app's file provider.
    cache: PathBuf,
}

impl App {
    fn load(data: PathBuf, cache: PathBuf) -> Self {
        let config = fs::read(data.join("app.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| Config { channel: nightly(), ..Default::default() });
        Self { data, config: Mutex::new(config), open: Mutex::new(None), paired: Mutex::new(None), locks: Default::default(), update: Mutex::new(None), cache }
    }
    fn save(&self, c: &Config) -> Result<()> {
        emerald::atomic(&self.data.join("app.json"), &serde_json::to_vec_pretty(c)?)
    }
    fn current(&self) -> Result<Arc<Open>> {
        self.open.lock().unwrap().clone().ok_or_else(|| anyhow!("Open a vault first"))
    }
    fn root(&self, name: &str) -> PathBuf {
        vault::vaults_dir(&self.data).join(name)
    }
    fn connection(&self, name: &str) -> Option<Connection> {
        self.config.lock().unwrap().connections.get(name).cloned()
    }
}

type Shared<'a> = State<'a, Arc<App>>;

/// Run blocking work (disk, network) off the async runtime and turn errors into text for
/// the interface.
async fn blocking<T: Send + 'static>(app: &Arc<App>, f: impl FnOnce(&App) -> Result<T> + Send + 'static) -> Result<T, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || f(&app)).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}

// ------------------------------------------------------------------- vaults

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VaultInfo {
    name: String,
    notes: usize,
    /// Server address and server vault when this vault syncs.
    server: Option<String>,
    server_vault: Option<String>,
}

#[derive(Serialize)]
struct AppView {
    vaults: Vec<VaultInfo>,
    current: Option<String>,
    version: &'static str,
    channel: Channel,
}

fn view(app: &App) -> AppView {
    let c = app.config.lock().unwrap();
    let vaults = c
        .vaults
        .iter()
        .map(|n| {
            let notes = Local::new(app.root(n)).tree().map(|t| t.files.iter().filter(|f| f.path.ends_with(".md")).count()).unwrap_or(0);
            let conn = c.connections.get(n);
            VaultInfo { name: n.clone(), notes, server: conn.map(|c| c.server.clone()), server_vault: conn.and_then(|c| c.vault.clone()) }
        })
        .collect();
    AppView { vaults, current: app.open.lock().unwrap().as_ref().map(|o| o.name.clone()), version: update::VERSION, channel: c.channel }
}

#[tauri::command]
async fn app_state(app: Shared<'_>) -> Result<AppView, String> {
    blocking(&app, |a| Ok(view(a))).await
}

fn open_vault(app: &App, handle: &tauri::AppHandle, name: &str) -> Result<()> {
    let name = emerald::vault_name(name)?.to_owned();
    let root = app.root(&name);
    let mut vault = emerald::Vault::new(root.clone(), String::new())?;
    vault.lock = app.locks.lock().unwrap().entry(name.clone()).or_default().clone();
    let open = Arc::new(Open { name: name.clone(), local: Local::new(vault.root.clone()), vault, stop: Arc::new(AtomicBool::new(false)) });
    if let Some(old) = app.open.lock().unwrap().replace(open.clone()) {
        old.stop.store(true, Ordering::Relaxed);
    }
    {
        let mut c = app.config.lock().unwrap();
        if !c.vaults.contains(&name) {
            c.vaults.push(name.clone());
        }
        c.last = Some(name.clone());
        app.save(&c)?;
    }
    if let Some(conn) = app.connection(&name) {
        start_live(handle.clone(), open, conn);
    }
    Ok(())
}

/// Open the vault used last (or the only one). Returns its name, or `None` on first start.
#[tauri::command]
async fn vault_restore(app: Shared<'_>, handle: tauri::AppHandle) -> Result<Option<String>, String> {
    blocking(&app, move |a| {
        let last = {
            let c = a.config.lock().unwrap();
            c.last.clone().filter(|l| c.vaults.contains(l)).or_else(|| c.vaults.first().cloned())
        };
        if let Some(n) = &last {
            open_vault(a, &handle, n)?;
        }
        Ok(last)
    })
    .await
}

#[tauri::command]
async fn vault_open(app: Shared<'_>, handle: tauri::AppHandle, name: String) -> Result<(), String> {
    blocking(&app, move |a| open_vault(a, &handle, &name)).await
}

/// Make a new, empty local vault and open it. With `welcome`, it starts with a short note.
#[tauri::command]
async fn vault_create(app: Shared<'_>, handle: tauri::AppHandle, name: String, welcome: bool) -> Result<(), String> {
    blocking(&app, move |a| {
        let name = emerald::vault_name(&name)?.to_owned();
        ensure!(!a.config.lock().unwrap().vaults.contains(&name), "You already have a vault called \"{name}\"");
        let root = a.root(&name);
        fs::create_dir_all(&root)?;
        if welcome && fs::read_dir(&root)?.next().is_none() {
            emerald::atomic(&root.join("Welcome.md"), WELCOME.as_bytes())?;
        }
        open_vault(a, &handle, &name)
    })
    .await
}

const WELCOME: &str = "# Welcome to Emerald\n\nEvery note is a plain Markdown file. A few things to try:\n\n- Swipe in from the left edge for your notes, search and tags.\n- Type `[[` to link another note, like [[Ideas]].\n- Write a #tag anywhere to group notes.\n- Long-press a note in the list for rename, move and more.\n- Swipe a note in the list to the left to delete it (you can undo).\n- Pull down on the note list to sync with your Emerald server.\n";

/// Take a vault off the list; with `delete`, also delete its folder on this phone.
/// Server copies are never touched.
#[tauri::command]
async fn vault_remove(app: Shared<'_>, name: String, delete: bool) -> Result<(), String> {
    blocking(&app, move |a| {
        {
            let mut open = a.open.lock().unwrap();
            if open.as_ref().is_some_and(|o| o.name == name) {
                if let Some(o) = open.take() {
                    o.stop.store(true, Ordering::Relaxed);
                }
            }
        }
        let mut c = a.config.lock().unwrap();
        c.vaults.retain(|v| *v != name);
        c.connections.remove(&name);
        if c.last.as_deref() == Some(name.as_str()) {
            c.last = None;
        }
        a.save(&c)?;
        if delete {
            let root = a.root(emerald::vault_name(&name)?);
            if root.exists() {
                fs::remove_dir_all(root)?;
            }
        }
        Ok(())
    })
    .await
}

// ------------------------------------------------------------------- notes

#[tauri::command]
async fn tree(app: Shared<'_>) -> Result<vault::Tree, String> {
    blocking(&app, |a| a.current()?.local.tree()).await
}

#[tauri::command]
async fn note_read(app: Shared<'_>, path: String) -> Result<String, String> {
    blocking(&app, move |a| a.current()?.local.read(&path)).await
}

#[tauri::command]
async fn note_write(app: Shared<'_>, path: String, text: String) -> Result<(), String> {
    blocking(&app, move |a| a.current()?.local.write(&path, &text)).await
}

#[tauri::command]
async fn note_exists(app: Shared<'_>, path: String) -> Result<bool, String> {
    blocking(&app, move |a| Ok(a.current()?.local.exists(&path))).await
}

#[tauri::command]
async fn note_create(app: Shared<'_>, folder: String) -> Result<String, String> {
    blocking(&app, move |a| a.current()?.local.create_note(&folder)).await
}

#[tauri::command]
async fn folder_create(app: Shared<'_>, path: String) -> Result<(), String> {
    blocking(&app, move |a| a.current()?.local.create_folder(&path)).await
}

#[tauri::command]
async fn rename(app: Shared<'_>, from: String, to: String) -> Result<(), String> {
    blocking(&app, move |a| a.current()?.local.rename(&from, &to)).await
}

#[tauri::command]
async fn duplicate(app: Shared<'_>, path: String) -> Result<String, String> {
    blocking(&app, move |a| a.current()?.local.duplicate(&path)).await
}

#[tauri::command]
async fn trash(app: Shared<'_>, path: String) -> Result<String, String> {
    blocking(&app, move |a| a.current()?.local.trash(&path)).await
}

#[tauri::command]
async fn trash_list(app: Shared<'_>) -> Result<Vec<vault::TrashItem>, String> {
    blocking(&app, |a| a.current()?.local.trash_list()).await
}

#[tauri::command]
async fn trash_restore(app: Shared<'_>, file: String) -> Result<String, String> {
    blocking(&app, move |a| a.current()?.local.restore(&file)).await
}

#[tauri::command]
async fn trash_delete(app: Shared<'_>, file: String) -> Result<(), String> {
    blocking(&app, move |a| a.current()?.local.delete_forever(&file)).await
}

#[tauri::command]
async fn trash_empty(app: Shared<'_>) -> Result<(), String> {
    blocking(&app, |a| a.current()?.local.empty_trash()).await
}

#[tauri::command]
async fn index(app: Shared<'_>) -> Result<Vec<vault::NoteMeta>, String> {
    blocking(&app, |a| a.current()?.local.index()).await
}

#[tauri::command]
async fn backlinks(app: Shared<'_>, path: String) -> Result<Vec<vault::Backlink>, String> {
    blocking(&app, move |a| a.current()?.local.backlinks(&path)).await
}

#[tauri::command]
async fn outline(app: Shared<'_>, path: String) -> Result<Vec<vault::Heading>, String> {
    blocking(&app, move |a| a.current()?.local.outline(&path)).await
}

#[tauri::command]
async fn resolve(app: Shared<'_>, from: String, target: String) -> Result<String, String> {
    blocking(&app, move |a| a.current()?.local.resolve(&from, &target)).await
}

#[tauri::command]
async fn search(app: Shared<'_>, query: String) -> Result<Vec<vault::Hit>, String> {
    blocking(&app, move |a| a.current()?.local.search(&query)).await
}

/// Today's daily note, `Daily/YYYY-MM-DD.md` as on the desktop. Created if missing.
#[tauri::command]
async fn daily(app: Shared<'_>) -> Result<String, String> {
    blocking(&app, |a| {
        let o = a.current()?;
        let today = chrono::Local::now().date_naive();
        let name = format!("Daily/{today}.md");
        if !o.local.exists(&name) {
            o.local.write(&name, &format!("# {}\n\n", today.format("%A, %B %-d, %Y")))?;
        }
        Ok(name)
    })
    .await
}

#[tauri::command]
async fn conflict_resolve(app: Shared<'_>, copy: String, text: String) -> Result<String, String> {
    blocking(&app, move |a| a.current()?.local.resolve_conflict(&copy, &text)).await
}

// ------------------------------------------------------------------- sync

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SyncResult {
    vault: String,
    message: String,
    sent: usize,
    received: usize,
    conflicts: usize,
    /// Files that changed on this phone, so the open note can be reloaded.
    received_files: Vec<String>,
    skipped: Vec<String>,
}

fn run_sync(open: &Open, conn: Connection) -> Result<SyncResult> {
    // A file saved during the pass stops it safely; the next pass picks the change up.
    let mut tries = 0;
    let sum = loop {
        match sync::run_with(open.vault.clone(), conn.clone()) {
            Err(e) if e.is::<sync::ChangedDuringSync>() && tries < 3 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(400));
            }
            r => break r?,
        }
    };
    Ok(SyncResult {
        vault: open.name.clone(),
        message: sum.to_string(),
        sent: sum.sent,
        received: sum.received,
        conflicts: sum.conflicts,
        received_files: sum.moved.iter().filter(|(_, up)| !up).map(|(n, _)| n.clone()).collect(),
        skipped: sum.skipped.clone(),
    })
}

/// Listen for changes on the server and download them right away (Emerald Server 2.2+),
/// or check every ten seconds with older servers. Emits `synced` and `sync-error`.
fn start_live(handle: tauri::AppHandle, open: Arc<Open>, conn: Connection) {
    std::thread::spawn(move || {
        let mut after = String::new();
        let mut failures = 0u32;
        while !open.stop.load(Ordering::Relaxed) {
            let wait = sync::wait_for_change(&conn, &after);
            if open.stop.load(Ordering::Relaxed) {
                break;
            }
            match wait {
                Ok(Some(token)) if token == after => continue,
                Ok(token) => {
                    if token.is_none() {
                        std::thread::sleep(Duration::from_secs(10));
                    }
                    match run_sync(&open, conn.clone()) {
                        Ok(r) => {
                            failures = 0;
                            after = token.unwrap_or_default();
                            let _ = handle.emit("synced", r);
                        }
                        Err(e) => {
                            failures += 1;
                            let _ = handle.emit("sync-error", format!("{e:#}"));
                            std::thread::sleep(Duration::from_secs(5 * failures.min(12) as u64));
                        }
                    }
                }
                Err(e) => {
                    failures += 1;
                    if failures == 3 {
                        let _ = handle.emit("sync-error", format!("{e:#}"));
                    }
                    // Offline or the server is down: back off up to a minute.
                    std::thread::sleep(Duration::from_secs(5 * failures.min(12) as u64));
                }
            }
        }
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncInfo {
    server: String,
    server_vault: Option<String>,
}

#[tauri::command]
async fn sync_info(app: Shared<'_>) -> Result<Option<SyncInfo>, String> {
    blocking(&app, |a| {
        let o = a.current()?;
        Ok(a.connection(&o.name).map(|c| SyncInfo { server: c.server, server_vault: c.vault }))
    })
    .await
}

#[tauri::command]
async fn sync_now(app: Shared<'_>) -> Result<Option<SyncResult>, String> {
    blocking(&app, |a| {
        let o = a.current()?;
        match a.connection(&o.name) {
            Some(c) => run_sync(&o, c).map(Some),
            None => Ok(None),
        }
    })
    .await
}

/// The token to use: the one typed in, or the one a pairing code just fetched.
fn token_for(a: &App, server: &str, token: Option<String>) -> Result<String> {
    if let Some(t) = token.filter(|t| !t.trim().is_empty()) {
        return Ok(t.trim().to_owned());
    }
    if let Some((s, t)) = a.paired.lock().unwrap().clone() {
        if s == sync::normalize_server(server) {
            return Ok(t);
        }
    }
    if let Ok(o) = a.current() {
        if let Some(c) = a.connection(&o.name).filter(|c| c.server == sync::normalize_server(server)) {
            return Ok(c.token);
        }
    }
    Err(anyhow!("Enter the server token or a pairing code"))
}

/// Trade a pairing code for the server token (kept here, never sent to the interface) and
/// list the server's named vaults.
#[tauri::command]
async fn sync_pair(app: Shared<'_>, server: String, code: String) -> Result<Vec<String>, String> {
    blocking(&app, move |a| {
        let server = sync::normalize_server(&server);
        let token = sync::pair(&server, &code)?;
        *a.paired.lock().unwrap() = Some((server.clone(), token.clone()));
        Ok(sync::vaults(&server, &token).unwrap_or_default())
    })
    .await
}

/// Check an address and token and list the server's named vaults.
#[tauri::command]
async fn sync_test(app: Shared<'_>, server: String, token: Option<String>, vault: Option<String>) -> Result<(String, Vec<String>), String> {
    blocking(&app, move |a| {
        let token = token_for(a, &server, token)?;
        let msg = sync::test(&server, &token, vault.as_deref())?;
        Ok((msg, sync::vaults(&server, &token).unwrap_or_default()))
    })
    .await
}

/// Connect the open vault to a server vault (`None` = the server's main vault), creating
/// the server vault if asked, and run the first sync.
#[tauri::command]
async fn sync_connect(app: Shared<'_>, handle: tauri::AppHandle, server: String, token: Option<String>, vault: Option<String>, create: bool) -> Result<SyncResult, String> {
    blocking(&app, move |a| {
        let o = a.current()?;
        let server = sync::normalize_server(&server);
        let token = token_for(a, &server, token)?;
        ensure!(token.len() >= 32, "That token is too short. Server tokens have at least 32 characters");
        let vault = vault.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        if let (Some(v), true) = (&vault, create) {
            sync::create_vault(&server, &token, v)?;
        }
        sync::test(&server, &token, vault.as_deref())?;
        let conn = Connection { server, token, vault };
        {
            let mut c = a.config.lock().unwrap();
            c.connections.insert(o.name.clone(), conn.clone());
            a.save(&c)?;
        }
        *a.paired.lock().unwrap() = None;
        let r = run_sync(&o, conn)?;
        open_vault(a, &handle, &o.name)?;
        Ok(r)
    })
    .await
}

#[tauri::command]
async fn sync_disconnect(app: Shared<'_>, handle: tauri::AppHandle) -> Result<(), String> {
    blocking(&app, move |a| {
        let o = a.current()?;
        {
            let mut c = a.config.lock().unwrap();
            c.connections.remove(&o.name);
            a.save(&c)?;
        }
        open_vault(a, &handle, &o.name)
    })
    .await
}

/// A one-time code another device can use to connect to the same server.
#[tauri::command]
async fn sync_issue_code(app: Shared<'_>) -> Result<String, String> {
    blocking(&app, |a| {
        let o = a.current()?;
        let c = a.connection(&o.name).ok_or_else(|| anyhow!("Connect this vault to a server first"))?;
        sync::issue_pair(&c)
    })
    .await
}

/// The server's vaults, and who has access to only some of them (Settings › Devices).
#[derive(Serialize)]
struct People {
    vaults: Vec<String>,
    guests: Vec<emerald::access::Guest>,
}
fn synced_connection(a: &App) -> Result<Connection> {
    let o = a.current()?;
    a.connection(&o.name).ok_or_else(|| anyhow!("Connect this vault to a server first"))
}
#[tauri::command]
async fn sync_people(app: Shared<'_>) -> Result<People, String> {
    blocking(&app, |a| {
        let c = synced_connection(a)?;
        // Asked first: only the owner may, and an older server says so here.
        let guests = sync::guests(&c)?;
        Ok(People { vaults: sync::vaults(&c.server, &c.token)?, guests })
    })
    .await
}
/// A one-time code for someone else that opens only `vaults` (`""` is the main vault).
#[tauri::command]
async fn sync_issue_guest(app: Shared<'_>, name: String, vaults: Vec<String>) -> Result<String, String> {
    blocking(&app, move |a| sync::issue_guest(&synced_connection(a)?, &name, &vaults)).await
}
#[tauri::command]
async fn sync_remove_guest(app: Shared<'_>, id: String) -> Result<(), String> {
    blocking(&app, move |a| sync::remove_guest(&synced_connection(a)?, &id)).await
}

/// Download a server vault into a new local vault of the same name and open it.
#[tauri::command]
async fn vault_from_server(app: Shared<'_>, handle: tauri::AppHandle, server: String, token: Option<String>, vault: Option<String>) -> Result<SyncResult, String> {
    blocking(&app, move |a| {
        let server = sync::normalize_server(&server);
        let token = token_for(a, &server, token)?;
        let vault = vault.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let name = vault.clone().unwrap_or_else(|| "Notes".to_owned());
        let name = emerald::vault_name(&name)?.to_owned();
        ensure!(!a.config.lock().unwrap().vaults.contains(&name), "You already have a vault called \"{name}\" on this phone");
        sync::test(&server, &token, vault.as_deref())?;
        fs::create_dir_all(a.root(&name))?;
        {
            let mut c = a.config.lock().unwrap();
            c.connections.insert(name.clone(), Connection { server, token, vault });
            a.save(&c)?;
        }
        *a.paired.lock().unwrap() = None;
        open_vault(a, &handle, &name)?;
        let o = a.current()?;
        run_sync(&o, a.connection(&name).unwrap())
    })
    .await
}

// ------------------------------------------------------------------ updates

/// A newer release, as Settings › Updates shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    version: String,
    page: String,
    /// `(version, Markdown notes)`, newest first.
    changes: Vec<(String, String)>,
    /// An older version: the newest of a channel just switched to.
    older: bool,
    /// Whether the release has an APK for this phone.
    installable: bool,
}

/// Ask GitHub for a newer release on the chosen channel. `None`: up to date.
#[tauri::command]
async fn update_check(app: Shared<'_>, switched: bool) -> Result<Option<UpdateInfo>, String> {
    blocking(&app, move |a| {
        let channel = a.config.lock().unwrap().channel;
        let r = update::check(channel, switched)?;
        let info = r.as_ref().map(|r| UpdateInfo { version: r.version.clone(), page: r.page.clone(), changes: r.changes.clone(), older: r.older, installable: r.installable() });
        *a.update.lock().unwrap() = r;
        Ok(info)
    })
    .await
}

#[tauri::command]
async fn update_channel(app: Shared<'_>, channel: Channel) -> Result<(), String> {
    blocking(&app, move |a| {
        let mut c = a.config.lock().unwrap();
        c.channel = channel;
        a.save(&c)
    })
    .await
}

/// Download the APK found by the last check, verify it against the release's SHA256SUMS
/// and hand it to Android's installer. Returns `"permission"` when Android first needs
/// the person to allow Emerald to install apps; they come back and tap Install again.
#[tauri::command]
async fn update_install(app: Shared<'_>, handle: tauri::AppHandle) -> Result<&'static str, String> {
    let path = blocking(&app, |a| {
        let r = a.update.lock().unwrap().clone().ok_or_else(|| anyhow!("Check for updates first"))?;
        let dir = a.cache.join("update");
        // Only the newest download is kept.
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        update::download(&r, &dir)
    })
    .await?;
    install_apk(&handle, &path)
}

/// The Android package the Kotlin plugins are in; build-apk.sh moves them there. The Google
/// Play version is its own app, so it can sit next to the APK from GitHub.
#[cfg(all(target_os = "android", not(play)))]
const ANDROID_PACKAGE: &str = "dev.emerald.mobile";
#[cfg(all(target_os = "android", play))]
const ANDROID_PACKAGE: &str = "ch.galitubeproductions.emerald";

#[cfg(all(target_os = "android", not(play)))]
struct Installer(tauri::plugin::PluginHandle<tauri::Wry>);

/// The Kotlin half (android/InstallerPlugin.kt, copied into the generated Android project
/// by build-apk.sh) opens the system installer for an APK in the cache folder.
#[cfg(all(target_os = "android", not(play)))]
fn installer_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("installer")
        .setup(|app, api| {
            let h = api.register_android_plugin(ANDROID_PACKAGE, "InstallerPlugin")?;
            app.manage(Installer(h));
            Ok(())
        })
        .build()
}

#[cfg(all(target_os = "android", not(play)))]
fn install_apk(handle: &tauri::AppHandle, path: &std::path::Path) -> Result<&'static str, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        needs_permission: bool,
    }
    let a: Answer = handle
        .state::<Installer>()
        .0
        .run_mobile_plugin("install", serde_json::json!({ "path": path.display().to_string() }))
        .map_err(|e| format!("Couldn't open the installer: {e}"))?;
    Ok(if a.needs_permission { "permission" } else { "installing" })
}

#[cfg(all(not(target_os = "android"), not(play)))]
fn install_apk(_: &tauri::AppHandle, path: &std::path::Path) -> Result<&'static str, String> {
    Err(format!("Downloaded to {}. Installing works on Android only.", path.display()))
}

/// The Google Play version is updated by Play; the interface never offers an install.
#[cfg(play)]
fn install_apk(_: &tauri::AppHandle, _: &std::path::Path) -> Result<&'static str, String> {
    Err("Updates come from Google Play.".into())
}

#[cfg(target_os = "android")]
struct Torch(tauri::plugin::PluginHandle<tauri::Wry>);

/// The QR scanner's flashlight. The Kotlin half (android/TorchPlugin.kt, copied by
/// build-apk.sh) drives the light through the camera of the running scan.
#[cfg(target_os = "android")]
fn torch_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("torch")
        .setup(|app, api| {
            let h = api.register_android_plugin(ANDROID_PACKAGE, "TorchPlugin")?;
            app.manage(Torch(h));
            Ok(())
        })
        .build()
}

/// Switch the scanner's flashlight. Answers whether it is on, and whether there is one
/// (false while the camera is still starting and on phones without a flash).
#[derive(Serialize, Deserialize)]
struct TorchState {
    on: bool,
    available: bool,
}

#[tauri::command]
fn torch(handle: tauri::AppHandle, on: bool) -> Result<TorchState, String> {
    #[cfg(target_os = "android")]
    {
        handle.state::<Torch>().0.run_mobile_plugin("set", serde_json::json!({ "on": on })).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (handle, on);
        Ok(TorchState { on: false, available: false })
    }
}

#[cfg(target_os = "android")]
struct OpenFile(tauri::plugin::PluginHandle<tauri::Wry>);

/// Markdown files opened from other apps. The Kotlin half (android/OpenFilePlugin.kt,
/// copied by build-apk.sh) takes the file Android hands over and reads and writes it.
#[cfg(target_os = "android")]
fn open_file_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("openfile")
        .setup(|app, api| {
            let h = api.register_android_plugin(ANDROID_PACKAGE, "OpenFilePlugin")?;
            app.manage(OpenFile(h));
            Ok(())
        })
        .build()
}

/// A file another app asked Emerald to open, outside any vault.
#[derive(Serialize, Deserialize, Default)]
struct OpenedFile {
    uri: Option<String>,
    name: Option<String>,
    text: Option<String>,
    writable: Option<bool>,
}

/// The file waiting to be shown, once: later calls answer with no file until another one
/// is handed over.
#[tauri::command]
fn opened_file(handle: tauri::AppHandle) -> Result<Option<OpenedFile>, String> {
    #[cfg(target_os = "android")]
    {
        let f: OpenedFile = handle.state::<OpenFile>().0.run_mobile_plugin("pending", serde_json::json!({})).map_err(|e| e.to_string())?;
        Ok(f.uri.is_some().then_some(f))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(None)
    }
}

/// Write an opened file back where it came from.
#[tauri::command]
fn save_opened_file(handle: tauri::AppHandle, uri: String, text: String) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        handle.state::<OpenFile>().0.run_mobile_plugin::<serde_json::Value>("save", serde_json::json!({ "uri": uri, "text": text })).map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (handle, uri, text);
        Err("Opening files from other apps works on Android only.".into())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_clipboard_manager::init()).plugin(tauri_plugin_opener::init());
    #[cfg(mobile)]
    {
        builder = builder.plugin(tauri_plugin_haptics::init()).plugin(tauri_plugin_barcode_scanner::init());
    }
    #[cfg(target_os = "android")]
    {
        builder = builder.plugin(torch_plugin()).plugin(open_file_plugin());
    }
    #[cfg(all(target_os = "android", not(play)))]
    {
        builder = builder.plugin(installer_plugin());
    }
    builder
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            fs::create_dir_all(vault::vaults_dir(&data))?;
            let cache = app.path().app_cache_dir()?;
            app.manage(Arc::new(App::load(data, cache)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            torch,
            opened_file,
            save_opened_file,
            app_state,
            vault_restore,
            vault_open,
            vault_create,
            vault_remove,
            vault_from_server,
            tree,
            note_read,
            note_write,
            note_exists,
            note_create,
            folder_create,
            rename,
            duplicate,
            trash,
            trash_list,
            trash_restore,
            trash_delete,
            trash_empty,
            index,
            backlinks,
            outline,
            resolve,
            search,
            daily,
            conflict_resolve,
            sync_info,
            sync_now,
            sync_pair,
            sync_test,
            sync_connect,
            sync_disconnect,
            sync_issue_code,
            sync_people,
            sync_issue_guest,
            sync_remove_guest,
            update_check,
            update_channel,
            update_install,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Emerald");
}
