// Connect to an Emerald server: pair with a one-time code or enter address and token,
// then pick the server vault. Used by Settings › Sync and by the first-start screen.
import { useState } from "react";
import { api, errText } from "../api";
import { Icon } from "../icons";
import { useUI } from "../ui";

export type Credentials = { server: string; token: string | null };

/** Step 1: reach the server. Calls `onReady` with the server's named vaults. */
export function ConnectForm({ onReady, busyLabel }: { onReady: (c: Credentials, vaults: string[]) => void; busyLabel?: string }) {
  const ui = useUI();
  const [mode, setMode] = useState<"code" | "token">("code");
  const [server, setServer] = useState("");
  const [code, setCode] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const go = async () => {
    setBusy(true);
    setProblem(null);
    try {
      if (mode === "code") {
        const vaults = await api.syncPair(server, code);
        onReady({ server, token: null }, vaults);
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
          <span className="muted small">On a computer that already syncs: Settings › Sync › Add another device. Or run emerald-server --pair.</span>
        </label>
      ) : (
        <label>
          Server token
          <input value={token} type="password" autoCapitalize="none" autoCorrect="off" onChange={(e) => setToken(e.target.value)} />
        </label>
      )}
      {problem && <p className="error-text">{problem}</p>}
      <button className="primary wide" disabled={busy || !server.trim() || (mode === "code" ? !code.trim() : token.trim().length < 32)} onClick={go}>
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
