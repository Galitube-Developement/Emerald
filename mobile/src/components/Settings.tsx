// Settings in groups (Sync, General, Preferences, About), like the desktop's Settings window.
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { api, badName, errText, PLAY, type Channel, type People, type SyncInfo, type UpdateInfo } from "../api";
import { copy } from "../clipboard";
import { haptic } from "../haptics";
import { render } from "../markdown";
import { Icon, type IconName } from "../icons";
import { groups, LABELS, type Section } from "../settingsNav";
import { useStore, type Theme } from "../store";
import { roles, SEEDS, type Seed } from "../theme";
import { useBack, useUI } from "../ui";
import { ConnectForm, VaultChoice, type Credentials } from "./SyncSetup";

const ICONS: Record<Section, IconName> = {
  sync: "cloud",
  devices: "devices",
  vaults: "vault",
  updates: "update",
  appearance: "theme",
  editor: "edit",
  gestures: "hand",
  about: "info",
};
// Google Play delivers the Play version's updates.
const GROUPED = groups(PLAY);

export function Settings({ section }: { section?: Section }) {
  const s = useStore();
  const [at, setAt] = useState<Section | null>(section ?? null);
  const close = () => s.setOverlay(null);
  useBack(true, () => (at && !section ? setAt(null) : close()));
  const title = at ? LABELS[at] : "Settings";
  const hints: Record<Section, string> = {
    sync: s.sync.info ? s.sync.info.server : "Off: notes stay on this phone",
    devices: "Add a phone or computer",
    vaults: s.view.vaults.length === 1 ? "1 vault" : `${s.view.vaults.length} vaults`,
    updates: `${s.view.channel} channel`,
    appearance: `${s.settings.theme[0].toUpperCase() + s.settings.theme.slice(1)} theme, colour, text size`,
    editor: "Line length, font",
    gestures: "Swipes and holds",
    about: `Emerald ${s.view.version}`,
  };
  return (
    <div className="page">
      <header className="topbar">
        <button className="icon-btn" onClick={() => (at && !section ? setAt(null) : close())} aria-label="Back">
          <Icon name="back" />
        </button>
        <div className="title-area">
          <div className="title">
            <span className="name">{title}</span>
          </div>
        </div>
      </header>
      <div className="page-body">
        {!at &&
          GROUPED.map(([group, ids]) => (
            <div key={group}>
              <h4 className="settings-group">{group}</h4>
              {ids.map((id) => (
                <button key={id} className="settings-row" onClick={() => setAt(id)}>
                  <Icon name={ICONS[id]} />
                  <span>
                    {LABELS[id]}
                    <small className="row-hint muted">{hints[id]}</small>
                  </span>
                  <Icon name="chev" size={16} />
                </button>
              ))}
            </div>
          ))}
        {at === "sync" && <SyncSection go={setAt} />}
        {at === "devices" && <DevicesSection go={setAt} />}
        {at === "appearance" && <AppearanceSection />}
        {at === "vaults" && <VaultsSection />}
        {at === "updates" && !PLAY && <UpdatesSection />}
        {at === "editor" && <EditorSection />}
        {at === "gestures" && <GesturesSection />}
        {at === "about" && <AboutSection />}
      </div>
    </div>
  );
}

function SyncSection({ go }: { go: (s: Section) => void }) {
  const s = useStore();
  const ui = useUI();
  const [info, setInfo] = useState<SyncInfo | null | undefined>(undefined);
  const [creds, setCreds] = useState<{ c: Credentials; vaults: string[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const load = () => api.syncInfo().then(setInfo);
  useEffect(() => void load(), []);

  // `from` is passed when a scanned QR code picks the vault before the state has updated.
  const connect = async (vault: string | null, create: boolean, from = creds) => {
    if (!from) return;
    setBusy(true);
    try {
      const r = await api.syncConnect(from.c.server, from.c.token, vault, create);
      haptic.success();
      ui.toast(`Connected. ${r.message}`);
      setCreds(null);
      await load();
      await s.refresh();
    } catch (e) {
      ui.error(e);
    } finally {
      setBusy(false);
    }
  };

  if (info === undefined) return null;
  if (info) {
    return (
      <div className="section">
        <div className="card">
          <div className="row gap">
            <Icon name="cloud" />
            <div>
              <div>{info.server}</div>
              <div className="muted small">{info.serverVault ? `Server vault “${info.serverVault}”` : "The server's main vault"}</div>
            </div>
          </div>
          <p className="muted small">
            {s.sync.state === "error" ? `Problem: ${s.sync.message}` : s.sync.message || "Changes from other devices arrive within about a second while the app is open."}
          </p>
        </div>
        <button className="wide primary" onClick={() => s.syncNow()}>
          <Icon name="sync" size={18} /> Sync now
        </button>
        <p className="muted small">
          To connect another device, open{" "}
          <button className="link-btn" onClick={() => go("devices")}>
            Devices
          </button>
          .
        </p>
        <h3>Stop syncing</h3>
        <button
          className="wide danger-outline"
          onClick={async () => {
            if (!(await ui.confirm("Stop syncing this vault?", "Notes stay on this phone and on the server. You can connect again later.", "Disconnect", true))) return;
            await api.syncDisconnect().catch(ui.error);
            await load();
          }}
        >
          Disconnect
        </button>
      </div>
    );
  }
  return (
    <div className="section">
      <p className="muted">Keep this vault in sync with your other devices. Nothing is sent anywhere else.</p>
      {busy ? (
        <p className="muted">Uploading and downloading notes…</p>
      ) : creds ? (
        <VaultChoice vaults={creds.vaults} allowCreate={s.vault ?? ""} onPick={connect} />
      ) : (
        <ConnectForm
          onReady={(c, vaults, vault) => {
            const from = { c, vaults };
            setCreds(from);
            // Only connect straight away when the QR names the vault this one already is;
            // otherwise ask, so this vault's notes don't go into another vault by surprise.
            if (vault && vault === s.vault && vaults.includes(vault)) void connect(vault, false, from);
          }}
        />
      )}
    </div>
  );
}

function DevicesSection({ go }: { go: (s: Section) => void }) {
  const ui = useUI();
  const [info, setInfo] = useState<SyncInfo | null | undefined>(undefined);
  const [code, setCode] = useState<string | null>(null);
  useEffect(() => void api.syncInfo().then(setInfo), []);
  if (info === undefined) return null;
  // A pairing code needs the server, so this only works while the vault is synced.
  if (!info) {
    return (
      <div className="section">
        <p className="muted">
          Devices connect through your Emerald server. Set this vault up under{" "}
          <button className="link-btn" onClick={() => go("sync")}>
            Sync
          </button>{" "}
          first.
        </p>
      </div>
    );
  }
  return (
    <div className="section">
      <h3>Add another device</h3>
      <p className="muted small">
        For your own devices: it opens every vault on the server. Make a one-time code and type it on the other device under Settings › Sync › Pair with a code. It works once, for ten minutes.
      </p>
      {code ? (
        <button className="pair-code" onClick={() => copy(code).then(() => ui.toast("Code copied"))}>
          {code}
        </button>
      ) : (
        <button className="wide" onClick={() => api.syncIssueCode().then(setCode).catch(ui.error)}>
          Make a pairing code
        </button>
      )}
      <ShareVaults />
    </div>
  );
}

/** Give someone else a code for only some of the server's vaults, and end their access. */
function ShareVaults() {
  const ui = useUI();
  const [people, setPeople] = useState<People | null>(null);
  const [problem, setProblem] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const [name, setName] = useState("");
  const [code, setCode] = useState<string | null>(null);
  const load = () =>
    api
      .syncPeople()
      .then((p) => (setPeople(p), setProblem("")))
      .catch((e) => setProblem(errText(e)));
  useEffect(() => void load(), []);
  const label = (v: string) => v || "Main vault";
  const toggle = (v: string, on: boolean) => {
    setPicked((p) => (on ? [...p, v] : p.filter((x) => x !== v)));
    // A code on screen no longer matches the choice.
    setCode(null);
  };
  return (
    <>
      <h3>Share vaults with someone else</h3>
      <p className="muted small">They can read and edit the vaults you turn on here, and see no others.</p>
      {problem && <p className="muted small">{problem}</p>}
      {!problem && people && (
        <>
          {[...people.vaults, ""].map((v) => (
            <Toggle key={v} label={label(v)} on={picked.includes(v)} set={(on) => toggle(v, on)} />
          ))}
          <div className="form">
            <label>
              Their name, for your list
              <input value={name} onChange={(e) => (setName(e.target.value), setCode(null))} />
            </label>
          </div>
          {code ? (
            <button className="pair-code" onClick={() => copy(code).then(() => ui.toast("Code copied"))}>
              {code}
            </button>
          ) : (
            <button className="wide" disabled={picked.length === 0} onClick={() => api.syncIssueGuest(name.trim(), picked).then(setCode).catch(ui.error)}>
              Make a code for these vaults
            </button>
          )}
          {people.guests.length > 0 && <h3>Who has access</h3>}
          {people.guests.map((g) => (
            <button
              key={g.id}
              className="vault-row"
              onClick={async () => {
                const who = g.name || "this person";
                if (!(await ui.confirm(`End access for ${who}?`, "Their devices stop syncing at once. Notes they already have stay with them.", "End access", true))) return;
                await api.syncRemoveGuest(g.id).catch(ui.error);
                await load();
              }}
            >
              <Icon name="devices" />
              <div>
                <div>{g.name || "No name"}</div>
                <div className="muted small">{g.vaults.map(label).join(", ")}</div>
              </div>
              <Icon name="close" size={16} />
            </button>
          ))}
        </>
      )}
    </>
  );
}

function AppearanceSection() {
  const s = useStore();
  const st = s.settings;
  const themes: Array<[Theme, string]> = [
    ["system", "System"],
    ["dark", "Dark"],
    ["light", "Light"],
  ];
  return (
    <div className="section">
      <h3>Theme</h3>
      <div className="segmented wide">
        {themes.map(([t, l]) => (
          <button key={t} className={st.theme === t ? "on" : ""} onClick={() => s.setSettings({ theme: t })}>
            {st.theme === t && <Icon name="check" size={18} />}
            {l}
          </button>
        ))}
      </div>
      <h3>Colour</h3>
      <div className="swatches">
        {(Object.keys(SEEDS) as Seed[]).map((k) => {
          // Show each choice the way it will look: its primary and container colours.
          const r = roles(SEEDS[k], document.documentElement.dataset.theme !== "light");
          return (
            <button
              key={k}
              className={"swatch" + (st.accent === k ? " on" : "")}
              aria-label={k[0].toUpperCase() + k.slice(1)}
              onClick={() => s.setSettings({ accent: k })}
              // Like Android's wallpaper colour picker: primary on top, secondary and
              // tertiary below.
              style={{ background: `conic-gradient(from 90deg, ${r["secondary-container"]} 0 90deg, ${r.tertiary} 90deg 180deg, ${r.primary} 180deg 360deg)` }}
            >
              {st.accent === k && <Icon name="check" size={20} />}
            </button>
          );
        })}
      </div>
      <p className="muted small">Every colour in the app is made from this one, the Material 3 way.</p>
      <h3>Text size</h3>
      <div className="row gap">
        <span className="small">A</span>
        <input type="range" min={13} max={24} value={st.textSize} onChange={(e) => s.setSettings({ textSize: Number(e.target.value) })} />
        <span style={{ fontSize: 22 }}>A</span>
      </div>
    </div>
  );
}

function EditorSection() {
  const s = useStore();
  const st = s.settings;
  return (
    <div className="section">
      <Toggle label="Readable line length" hint="Keep lines short on wide screens and tablets" on={st.readable} set={(v) => s.setSettings({ readable: v })} />
      <Toggle label="Monospace editor" hint="Write in a fixed-width font" on={st.monoEditor} set={(v) => s.setSettings({ monoEditor: v })} />
    </div>
  );
}

function Toggle({ label, hint, on, set }: { label: string; hint?: string; on: boolean; set: (v: boolean) => void }) {
  return (
    <button className="toggle-row" onClick={() => set(!on)}>
      <div>
        <div>{label}</div>
        {hint && <div className="muted small">{hint}</div>}
      </div>
      <span className={"switch" + (on ? " on" : "")}>
        <span className="thumb">{on && <Icon name="check" size={16} />}</span>
      </span>
    </button>
  );
}

function VaultsSection() {
  const s = useStore();
  const ui = useUI();
  const [fromServer, setFromServer] = useState<{ c: Credentials; vaults: string[] } | null>(null);
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);

  const create = async () => {
    const name = await ui.ask({ title: "New vault", placeholder: "Vault name", confirm: "Create", validate: (v) => (v.includes("/") ? "Vault names can't contain /" : badName(v)) });
    if (!name) return;
    try {
      await api.vaultCreate(name, false);
      await s.refreshApp();
    } catch (e) {
      ui.error(e);
    }
  };
  const remove = async (name: string) => {
    const choice = await ui.ask({
      title: `Remove “${name}”?`,
      message: `To also delete its notes from this phone, type the vault's name. Leave it empty to only take it off the list. Copies on your server are kept either way.`,
      placeholder: name,
      confirm: "Remove",
      danger: true,
      validate: (v) => (v === "" || v === name ? null : "Type the vault's name exactly, or leave it empty"),
    });
    if (choice === null) return;
    try {
      await api.vaultRemove(name, choice === name);
      await s.refreshApp();
    } catch (e) {
      ui.error(e);
    }
  };
  const download = async (vault: string | null, from = fromServer) => {
    if (!from) return;
    setBusy(true);
    try {
      const r = await api.vaultFromServer(from.c.server, from.c.token, vault);
      ui.toast(`Downloaded. ${r.message}`);
      setFromServer(null);
      setAdding(false);
      await s.refreshApp();
    } catch (e) {
      ui.error(errText(e));
    } finally {
      setBusy(false);
    }
  };

  if (adding) {
    return (
      <div className="section">
        <h3>Open from server</h3>
        {busy ? (
          <p className="muted">Downloading notes…</p>
        ) : fromServer ? (
          <VaultChoice vaults={fromServer.vaults} onPick={(v) => download(v)} />
        ) : (
          <ConnectForm
            onReady={(c, vaults, vault) => {
              const from = { c, vaults };
              setFromServer(from);
              if (vault && vaults.includes(vault)) void download(vault, from);
            }}
          />
        )}
        <button className="wide ghost" onClick={() => setAdding(false)}>
          Cancel
        </button>
      </div>
    );
  }
  return (
    <div className="section">
      <div className="list">
        {s.view.vaults.map((v) => (
          <div key={v.name} className="vault-row static">
            <Icon name={v.server ? "cloud" : "phone"} />
            <div>
              <div>
                {v.name} {v.name === s.vault && <span className="badge">open</span>}
              </div>
              <div className="muted small">
                {v.notes} notes · {v.server ? `syncs with ${v.server}` : "only on this phone"}
              </div>
            </div>
            <div className="row">
              {v.name !== s.vault && (
                <button className="small" onClick={() => s.switchVault(v.name)}>
                  Open
                </button>
              )}
              <button className="small ghost" onClick={() => remove(v.name)}>
                Remove…
              </button>
            </div>
          </div>
        ))}
      </div>
      <button className="wide" onClick={create}>
        <Icon name="plus" size={18} /> New vault…
      </button>
      <button className="wide" onClick={() => setAdding(true)}>
        <Icon name="cloud" size={18} /> Open from server…
      </button>
    </div>
  );
}

const CHANNELS: Array<[Channel, string]> = [
  ["Stable", "Tested releases."],
  ["Beta", "New features before they are released; may have rough edges."],
  ["Nightly", "A build of the latest changes, made every time they are pushed. Expect bugs."],
];

function UpdatesSection() {
  const s = useStore();
  const ui = useUI();
  const [channel, setChannel] = useState<Channel>(s.view.channel);
  // undefined: checking; null: up to date.
  const [found, setFound] = useState<UpdateInfo | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const check = (switched = false) => {
    setFound(undefined);
    setError(null);
    api.updateCheck(switched).then(setFound, (e) => {
      setFound(null);
      setError(errText(e));
    });
  };
  useEffect(() => check(), []);

  const pick = async (c: Channel) => {
    if (c === channel) return;
    setChannel(c);
    await api.updateChannel(c).catch(ui.error);
    check(true);
  };
  const install = async () => {
    setInstalling(true);
    try {
      const r = await api.updateInstall();
      if (r === "permission") ui.toast("Allow Emerald to install apps, then come back and tap Install again.");
    } catch (e) {
      ui.error(e);
    } finally {
      setInstalling(false);
    }
  };

  return (
    <div className="section">
      <p className="muted">
        This is Emerald {s.view.version}. Updates come from Emerald's releases on GitHub and are checked against the release's checksums before installing.
      </p>
      <h3>Channel</h3>
      <div className="segmented wide">
        {CHANNELS.map(([c]) => (
          <button key={c} className={channel === c ? "on" : ""} onClick={() => pick(c)}>
            {channel === c && <Icon name="check" size={18} />}
            {c}
          </button>
        ))}
      </div>
      <p className="muted small">{CHANNELS.find((x) => x[0] === channel)![1]}</p>
      {found === undefined ? (
        <p className="muted">Checking for updates…</p>
      ) : found ? (
        <div className="card update-card">
          <div className="row gap">
            <Icon name="update" />
            <div>
              <div>{found.older ? `Emerald ${found.version} (older)` : `Emerald ${found.version} is available`}</div>
              <div className="muted small">{found.older ? "Installing it replaces this newer version." : `You have ${s.view.version}.`}</div>
            </div>
          </div>
          {found.changes.length > 0 && (
            <div className="update-notes">
              {found.changes.map(([v, notes]) => (
                <div key={v}>
                  <h4>{v}</h4>
                  <div className="md" dangerouslySetInnerHTML={{ __html: render(notes) }} />
                </div>
              ))}
            </div>
          )}
          {found.installable ? (
            <button className="wide primary" disabled={installing} onClick={install}>
              <Icon name="update" size={18} /> {installing ? "Downloading…" : "Install"}
            </button>
          ) : (
            <p className="muted small">This release has no Android app. Get it from the release page.</p>
          )}
          <button className="wide ghost" onClick={() => void openUrl(found.page).catch(() => undefined)}>
            Release page
          </button>
        </div>
      ) : (
        <p className="muted">{error ? `Couldn't check for updates: ${error}` : "Emerald is up to date."}</p>
      )}
      <button className="wide" disabled={found === undefined} onClick={() => check()}>
        <Icon name="sync" size={18} /> Check now
      </button>
    </div>
  );
}

function AboutSection() {
  const s = useStore();
  return (
    <div className="section about">
      <img src="/emerald.png" width={72} height={72} alt="" />
      <h2>Emerald for Android</h2>
      <p className="muted">Version {s.view.version} · preview{PLAY ? " · updates through Google Play" : ""}</p>
      <p>Your notes are plain Markdown files. They sync only with an Emerald server you run yourself. No account, no telemetry.</p>
    </div>
  );
}

function GesturesSection() {
  return (
    <div className="section">
      <ul className="gestures">
        <li>Swipe sideways on the home screen: the next or previous tab</li>
        <li>Swipe in from the left edge: notes, search and tags</li>
        <li>Back in a note: the previous note you came from, then the home screen</li>
        <li>Swipe a note in the list to the left: move it to the Trash</li>
        <li>Long-press a note or folder: rename, move, duplicate, copy link</li>
        <li>Pull down on the note list: sync now</li>
        <li>Swipe sideways in a note: back and forward; with nothing to go back to, your notes</li>
        <li>Long-press a link in Preview: peek at the note</li>
        <li>Graph: drag to pan, pinch to zoom, double-tap a dot to open</li>
        <li>Drag a sheet down by its handle to close it</li>
      </ul>
    </div>
  );
}
