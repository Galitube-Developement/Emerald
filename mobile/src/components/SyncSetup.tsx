// Connect to an Emerald server: scan the pairing QR code from the computer, or type the
// address with a one-time code or the token, then pick the server vault. Used by
// Settings › Sync and by the first-start screen.
import { useState } from "react";
import { checkPermissions, Format, requestPermissions, scan } from "@tauri-apps/plugin-barcode-scanner";
import { api, errText, parsePair } from "../api";
import { Icon } from "../icons";
import { useUI } from "../ui";

export type Credentials = { server: string; token: string | null };

/** Step 1: reach the server. Calls `onReady` with the server's named vaults. */
export function ConnectForm({ onReady, busyLabel }: { onReady: (c: Credentials, vaults: string[]) => void; busyLabel?: string }) {
  const ui = useUI();
  const [manual, setManual] = useState(false);
  const [mode, setMode] = useState<"code" | "token">("code");
  const [server, setServer] = useState("");
  const [code, setCode] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const go = async (pair?: { server: string; code: string }) => {
    setBusy(true);
    setProblem(null);
    try {
      if (pair || mode === "code") {
        const [srv, c] = pair ? [pair.server, pair.code] : [server, code];
        const vaults = await api.syncPair(srv, c);
        onReady({ server: srv, token: null }, vaults);
      } else {
        const [msg, vaults] = await api.syncTest(server, token, null);
        ui.toast(msg);
        onReady({ server, token }, vaults);
      }
    } catch (e) {
      setProblem(errText(e));
    } finally {
      setBusy(false);
    }
  };
  const scanCode = async () => {
    setProblem(null);
    try {
      let p = await checkPermissions();
      if (p !== "granted") p = await requestPermissions();
      if (p !== "granted") {
        setProblem("Emerald needs the camera to scan the code. You can also enter it by hand.");
        return;
      }
      const r = await scan({ formats: [Format.QRCode], windowed: false });
      const pair = parsePair(r.content);
      if (!pair) {
        setProblem("That isn't an Emerald pairing code. On the computer, open Settings › Sync › Add another device.");
        return;
      }
      setServer(pair.server);
      setCode(pair.code);
      await go(pair);
    } catch (e) {
      const t = errText(e);
      if (!/cancel/i.test(t)) setProblem(t);
    }
  };
  // A pasted pairing link fills in both fields.
  const onServer = (v: string) => {
    const pair = parsePair(v);
    if (pair) {
      setServer(pair.server);
      setCode(pair.code);
      setMode("code");
    } else setServer(v);
  };

  if (!manual) {
    return (
      <div className="form">
        <p className="muted">Sync needs Emerald running on your computer or on a server. Without it, your notes stay on this phone.</p>
        <button className="primary wide" disabled={busy} onClick={scanCode}>
          <Icon name="scan" size={20} />
          {busy ? (busyLabel ?? "Connecting…") : "Scan the code from your computer"}
        </button>
        <p className="muted small">On the computer: Settings › Sync › Add another device shows the code.</p>
        {problem && <p className="error-text">{problem}</p>}
        <button className="ghost wide" onClick={() => setManual(true)}>
          Enter it by hand
        </button>
      </div>
    );
  }
  return (
    <div className="form">
      <div className="segmented wide">
        <button className={mode === "code" ? "on" : ""} onClick={() => setMode("code")}>
          {mode === "code" && <Icon name="check" size={18} />}
          Pair with a code
        </button>
        <button className={mode === "token" ? "on" : ""} onClick={() => setMode("token")}>
          {mode === "token" && <Icon name="check" size={18} />}
          Address and token
        </button>
      </div>
      <label>
        Server address
        <input value={server} placeholder="notes.example.org or 192.168.1.20:7878" inputMode="url" autoCapitalize="none" autoCorrect="off" onChange={(e) => onServer(e.target.value)} />
      </label>
      {mode === "code" ? (
        <label>
          Pairing code
          <input value={code} placeholder="K7QM-9XAT" autoCapitalize="characters" autoCorrect="off" onChange={(e) => setCode(e.target.value)} />
          <span className="muted small">On a computer that already syncs: Settings › Sync › Add another device. Or run emerald-server --pair.</span>
        </label>
      ) : (
        <label>
          Server token
          <input value={token} type="password" autoCapitalize="none" autoCorrect="off" onChange={(e) => setToken(e.target.value)} />
          <span className="muted small">
            The token from the server's settings, at least 32 characters
            {token && token.trim().length < 32 ? ` (${token.trim().length} so far)` : ""}.
          </span>
        </label>
      )}
      {problem && <p className="error-text">{problem}</p>}
      <button className="primary wide" disabled={busy || !server.trim() || (mode === "code" ? !code.trim() : token.trim().length < 32)} onClick={() => void go()}>
        {busy ? (busyLabel ?? "Connecting…") : "Continue"}
      </button>
    </div>
  );
}

/** Step 2: which server vault. `null` is the server's main vault. */
export function VaultChoice({ vaults, allowCreate, onPick }: { vaults: string[]; allowCreate?: string; onPick: (vault: string | null, create: boolean) => void }) {
  const [name, setName] = useState(allowCreate ?? "");
  return (
    <div className="list">
      <p className="muted">Which vault on the server?</p>
      {vaults.map((v) => (
        <button key={v} className="vault-row" onClick={() => onPick(v, false)}>
          <Icon name="cloud" />
          <div>{v}</div>
          <Icon name="chev" size={16} />
        </button>
      ))}
      <button className="vault-row" onClick={() => onPick(null, false)}>
        <Icon name="vault" />
        <div>
          <div>Main vault</div>
          <div className="muted small">The server's main folder, used by Emerald 2.0</div>
        </div>
        <Icon name="chev" size={16} />
      </button>
      {allowCreate !== undefined && (
        <div className="form">
          <label>
            Or a new server vault
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder="Vault name" />
          </label>
          <button className="wide" disabled={!name.trim()} onClick={() => onPick(name.trim(), true)}>
            Create “{name.trim() || "…"}” and upload this vault
          </button>
        </div>
      )}
    </div>
  );
}
