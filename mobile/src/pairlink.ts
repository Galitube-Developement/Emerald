// Pairing links from a QR code on a computer or `emerald-server --pair`:
// `emerald://pair?server=<url>&code=<one-time code>[&vault=<name>]` (built by the desktop's
// `emerald::pair_link`). A QR holding only a web address fills in the server.

export interface PairLink {
  server: string;
  /** The one-time pairing code; null when the QR held only an address. */
  code: string | null;
  /** The server vault to sync, if the computer named one. */
  vault: string | null;
}

/** Read what a scanned QR code says, or null when it is not for Emerald. */
export function parsePairLink(text: string): PairLink | null {
  const t = text.trim();
  // Read the query by hand: older Android WebViews don't parse custom schemes like
  // `emerald://pair` into a hostname.
  const m = /^emerald:\/\/pair\/?\?(.*)$/is.exec(t);
  if (!m) {
    if (!/^https?:\/\//i.test(t)) return null;
    try {
      new URL(t);
    } catch {
      return null;
    }
    return { server: t, code: null, vault: null };
  }
  const q = new URLSearchParams(m[1].split("#")[0]);
  const get = (k: string) => q.get(k)?.trim() || null;
  const server = get("server");
  const code = get("code");
  return server && code ? { server, code, vault: get("vault") } : null;
}
