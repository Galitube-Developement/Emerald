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
  let u: URL;
  try {
    u = new URL(text.trim());
  } catch {
    return null;
  }
  if (u.protocol === "http:" || u.protocol === "https:") return { server: text.trim(), code: null, vault: null };
  if (u.protocol !== "emerald:" || u.hostname !== "pair") return null;
  const get = (k: string) => u.searchParams.get(k)?.trim() || null;
  const server = get("server");
  const code = get("code");
  return server && code ? { server, code, vault: get("vault") } : null;
}
