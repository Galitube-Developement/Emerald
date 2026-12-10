// The QR scanner's screen. The camera runs behind the app (a windowed scan, see scanQr in
// api.ts), so this draws everything on top of it: a dimmed frame with a clear square to aim
// at, what to scan, a close button and the flashlight.
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { cancelScan, torch } from "../api";
import { haptic } from "../haptics";
import { Icon } from "../icons";

export function Scanner() {
  const [light, setLight] = useState<{ on: boolean; available: boolean }>({ on: false, available: false });

  useEffect(() => {
    // The app's own background would hide the camera.
    document.documentElement.classList.add("scanning");
    // The camera takes a moment to start; ask until it says whether it has a flash.
    let tries = 0;
    let stop = false;
    const probe = async () => {
      if (stop) return;
      const s = await torch(false).catch(() => null);
      if (stop) return;
      if (s?.available) setLight(s);
      else if (tries++ < 10) setTimeout(probe, 400);
    };
    setTimeout(probe, 400);
    return () => {
      stop = true;
      document.documentElement.classList.remove("scanning");
    };
  }, []);

  const toggle = async () => {
    haptic.tick();
    const s = await torch(!light.on).catch(() => null);
    if (s) setLight(s);
  };

  return createPortal(
    <div className="scanner" role="dialog" aria-label="Scan QR code">
      <div className="scanner-top">
        <button className="scanner-btn" onClick={() => void cancelScan()} aria-label="Close the scanner">
          <Icon name="close" />
        </button>
      </div>
      <div className="scanner-text">
        <h2>Scan the QR code</h2>
        <p>On your computer: Settings › Devices › Add another device</p>
      </div>
      <div className="scanner-frame" aria-hidden>
        <span className="corner tl" />
        <span className="corner tr" />
        <span className="corner bl" />
        <span className="corner br" />
        <span className="scanner-line" />
      </div>
      <div className="scanner-bottom">
        {light.available && (
          <button className={"scanner-btn big" + (light.on ? " on" : "")} onClick={() => void toggle()} aria-label={light.on ? "Turn the flashlight off" : "Turn the flashlight on"} aria-pressed={light.on}>
            <Icon name={light.on ? "flash" : "flashOff"} size={26} />
          </button>
        )}
        {light.available && <span className="scanner-label">{light.on ? "Flashlight on" : "Flashlight"}</span>}
      </div>
    </div>,
    document.body,
  );
}
