// Upload the Google Play app bundle to a testing track, with the release notes for its
// version, and send it to review. Run by the "play-upload" job in packages.yml:
//
//   node mobile/play/upload.mjs <bundle.aab> <version>
//
// PLAY_SERVICE_ACCOUNT_JSON is the key of a Google Cloud service account that may release
// to this app in the Play Console; without it nothing is uploaded. PLAY_TRACK is the track,
// "alpha" (the closed test) by default. No packages needed: Node 22's fetch and crypto.
import { createSign } from "node:crypto";
import { readFileSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { notesFile, parseNotes } from "./notes.mjs";

const PACKAGE = "ch.galitubeproductions.emerald";
const API = `https://androidpublisher.googleapis.com/androidpublisher/v3/applications/${PACKAGE}`;
const UPLOAD = `https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications/${PACKAGE}`;

const [bundle, version] = process.argv.slice(2);
if (!bundle || !version) throw new Error("Usage: node upload.mjs <bundle.aab> <version>");
const track = process.env.PLAY_TRACK || "alpha";

// The notes first: a missing or too long file should fail before anything is uploaded.
const here = dirname(fileURLToPath(import.meta.url));
const file = join(here, notesFile(version));
if (!existsSync(file)) throw new Error(`Missing ${notesFile(version)} in mobile/play: write the Play release notes for this version first.`);
const releaseNotes = parseNotes(readFileSync(file, "utf8"));

const key = process.env.PLAY_SERVICE_ACCOUNT_JSON;
if (!key) {
  console.log("::notice::PLAY_SERVICE_ACCOUNT_JSON is not set, so nothing was uploaded to Google Play.");
  process.exit(0);
}

/** An access token for the Play Developer API, from the service account's key. */
async function token() {
  const sa = JSON.parse(key);
  const b64 = (v) => Buffer.from(typeof v === "string" ? v : JSON.stringify(v)).toString("base64url");
  const now = Math.floor(Date.now() / 1000);
  const claims = { iss: sa.client_email, scope: "https://www.googleapis.com/auth/androidpublisher", aud: sa.token_uri, iat: now, exp: now + 3600 };
  const unsigned = `${b64({ alg: "RS256", typ: "JWT" })}.${b64(claims)}`;
  const signature = createSign("RSA-SHA256").update(unsigned).sign(sa.private_key, "base64url");
  const res = await fetch(sa.token_uri, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ grant_type: "urn:ietf:params:oauth:grant-type:jwt-bearer", assertion: `${unsigned}.${signature}` }),
  });
  if (!res.ok) throw new Error(`Sign-in with the service account failed: HTTP ${res.status} ${await res.text()}`);
  return (await res.json()).access_token;
}

const auth = { authorization: `Bearer ${await token()}` };
async function call(method, url, body, headers = { "content-type": "application/json" }) {
  const res = await fetch(url, { method, headers: { ...auth, ...headers }, body: body === undefined ? undefined : headers["content-type"] === "application/json" ? JSON.stringify(body) : body });
  if (!res.ok) throw new Error(`${method} ${url.replace(/\?.*/, "")}: HTTP ${res.status} ${await res.text()}`);
  return res.status === 204 ? {} : res.json();
}

// Everything happens in one edit, which only takes effect when committed.
const edit = await call("POST", `${API}/edits`, {});
console.log(`Uploading ${bundle}…`);
const { versionCode } = await call("POST", `${UPLOAD}/edits/${edit.id}/bundles?uploadType=media`, readFileSync(bundle), { "content-type": "application/octet-stream" });
console.log(`Uploaded version code ${versionCode}.`);
await call("PUT", `${API}/edits/${edit.id}/tracks/${track}`, {
  track,
  releases: [{ name: version, versionCodes: [String(versionCode)], status: "completed", releaseNotes }],
});
await call("POST", `${API}/edits/${edit.id}:commit`);
console.log(`Emerald ${version} (version code ${versionCode}) is on the "${track}" track and was sent to review.`);
