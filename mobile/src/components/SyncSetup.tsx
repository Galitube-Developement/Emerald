// Connect to an Emerald server: pair with a one-time code or enter address and token,
// then pick the server vault. Used by Settings › Sync and by the first-start screen.
import { useState } from "react";
import { api, canScan, cancelScan, errText, scanQr } from "../api";
import { parsePairLink } from "../pairlink";
import { Icon } from "../icons";
import { useBack, useUI } from "../ui";
import { Scanner } from "./Scanner";

export type Credentials = { server: string; token: string | null };

/** Step 1: reach the server. Calls `onReady` with the server's named vaults and, after
 *  scanning a QR code that names one, the vault to use. */
export function ConnectForm({ onReady, busyLabel }: { onReady: (c: Credentials, vaults: string[], vault?: string) => void; busyLabel?: string }) {
  const ui = useUI();
  const [mode, setMode] = useState<"code" | "token">("code");
  const [server, setServer] = useState("");
  const [code, setCode] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  // The camera covers the app; Back closes it instead of the screen behind it.
  useBack(scanning, () => void cancelScan());
  const pair = async (server: string, code: string, vault?: string) => {
    const vaults = await api.syncPair(server, code);
    onReady({ server, token: null }, vaults, vault);
  };
  const scan = async () => {
    setProblem(null);
    let text: string | null;
    setScanning(true);
    try {
      text = await scanQr();
    } catch (e) {
      setProblem(errText(e));
      return;
    } finally {
      setScanning(false);
    }
    if (text === null) return;
    const link = parsePairLink(text);
    if (!link) {
      setProblem("That QR code isn't from Emerald. On the computer, open Settings › Devices › Add another device.");
      return;
    }
    setServer(link.server);
    if (!link.code) {
      ui.toast("No pairing code in that QR code. Enter one below");
      return;
    }
    setMode("code");
    setCode(link.code);
    setBusy(true);
    try {
      await pair(link.server, link.code, link.vault ?? undefined);
    } catch (e) {
      setProblem(errText(e));
    } finally {
      setBusy(false);
    }
  };
  const go = async () => {
    setBusy(true);
    setProblem(null);
    try {
      if (mode === "code") {
        await pair(server, code);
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
  return (
    <div className="form">
      {scanning && <Scanner />}
      {canScan && (
        <>
          <button className="primary wide" disabled={busy} onClick={scan}>
            <Icon name="qr" size={18} />
            Scan QR code
          </button>
          <span className="muted small">Or enter the address and code below.</span>
        </>
      )}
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
        <input value={server} placeholder="notes.example.org or 192.168.1.20:7878" inputMode="url" autoCapitalize="none" autoCorrect="off" onChange={(e) => setServer(e.target.value)} />
      </label>
      {mode === "code" ? (
        <label>
          Pairing code
          <input value={code} placeholder="K7QM-9XAT" autoCapitalize="characters" autoCorrect="off" onChange={(e) => setCode(e.target.value)} />
          <span className="muted small">On a computer that already syncs: Settings › Devices › Add another device. Or run emerald-server --pair.</span>
        </label>
      ) : (
        <label>
          Server token
          <input value={token} type="password" autoCapitalize="none" autoCorrect="off" onChange={(e) => setToken(e.target.value)} />
          <span className="muted small">
            The token from the server's settings, at least 32 characters{token.trim() ? ` (${token.trim().length} so far)` : ""}.
          </span>
        </label>
      )}
      {problem && <p className="error-text">{problem}</p>}
      <button className={canScan ? "wide" : "primary wide"} disabled={busy || !server.trim() || (mode === "code" ? !code.trim() : token.trim().length < 32)} onClick={go}>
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
