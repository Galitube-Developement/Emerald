// First start: start writing, or get notes from an Emerald server.
import { useState } from "react";
import { api, badName } from "../api";
import { Icon } from "../icons";
import { useUI } from "../ui";
import { ConnectForm, VaultChoice, type Credentials } from "./SyncSetup";

export function Welcome({ onDone, hasVaults }: { onDone: () => void; hasVaults: boolean }) {
  const ui = useUI();
  const [step, setStep] = useState<"start" | "server" | "pick" | "busy">("start");
  const [creds, setCreds] = useState<{ c: Credentials; vaults: string[] } | null>(null);

  const startWriting = async () => {
    try {
      await api.vaultCreate("Notes", true);
      onDone();
    } catch (e) {
      ui.error(e);
    }
  };
  const named = async () => {
    const name = await ui.ask({ title: "New vault", placeholder: "Vault name", confirm: "Create", validate: (v) => (v.includes("/") ? "Vault names can't contain /" : badName(v)) });
    if (!name) return;
    try {
      await api.vaultCreate(name, false);
      onDone();
    } catch (e) {
      ui.error(e);
    }
  };
  // `from` is passed when a scanned QR code picks the vault before the state has updated.
  const download = async (vault: string | null, from = creds) => {
    if (!from) return;
    setStep("busy");
    try {
      const r = await api.vaultFromServer(from.c.server, from.c.token, vault);
      ui.toast(r.message);
      onDone();
    } catch (e) {
      ui.error(e);
      setStep("pick");
    }
  };

  return (
    <div className="welcome">
      <img src="/emerald.png" width={88} height={88} alt="" />
      <h1>Emerald</h1>
      <p className="muted">Your notes. Your folder. Your server.</p>
      {step === "start" && (
        <div className="choices">
          <button className="choice" onClick={startWriting}>
            <Icon name="edit" />
            <div>
              <div>Start writing</div>
              <div className="muted small">A new vault with a short welcome note</div>
            </div>
          </button>
          <button className="choice" onClick={() => setStep("server")}>
            <Icon name="cloud" />
            <div>
              <div>Get my notes from my Emerald server</div>
              <div className="muted small">Pair with a code from your computer, or use the server token</div>
            </div>
          </button>
          <button className="choice" onClick={named}>
            <Icon name="vault" />
            <div>
              <div>Empty vault</div>
              <div className="muted small">Choose a name and start from nothing</div>
            </div>
          </button>
          {hasVaults && <p className="muted small">Your other vaults are under Settings › Vaults.</p>}
        </div>
      )}
      {step === "server" && (
        <div className="choices">
          <ConnectForm
            onReady={(c, vaults, vault) => {
              const from = { c, vaults };
              setCreds(from);
              setStep("pick");
              if (vault && vaults.includes(vault)) void download(vault, from);
            }}
          />
          <button className="ghost wide" onClick={() => setStep("start")}>
            Back
          </button>
        </div>
      )}
      {step === "pick" && creds && (
        <div className="choices">
          <VaultChoice vaults={creds.vaults} onPick={(v) => download(v)} />
          <button className="ghost wide" onClick={() => setStep("server")}>
            Back
          </button>
        </div>
      )}
      {step === "busy" && <p className="muted">Downloading your notes…</p>}
    </div>
  );
}
