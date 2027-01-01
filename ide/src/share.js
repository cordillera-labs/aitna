/**
 * Share by URL — the design travels in the URL FRAGMENT, never a query
 * parameter (plan `agent-plans/2026-08-08-static-serverless-ide.md` §6.1). A
 * fragment is never sent to the server, so a static host, any CDN in front of
 * it, and every access log along the way never see a visitor's source.
 *
 * This module is plain JS over Web Streams (`CompressionStream` /
 * `DecompressionStream`) and `btoa`/`atob` — no dependency, and it runs the
 * same in the browser and under plain node (both carry these globals), so
 * `test/share-roundtrip.mjs` imports it directly.
 *
 * Wire format: `a1.<base64url>`, where the version token is readable BEFORE
 * any decoding (§6.5) and the payload is deflate-raw-compressed JSON:
 *
 *   { v: 1, name, src, view: { camera, profile, params, anim, pose? } }
 *
 * `view.pose` (joint DOF overrides) is present only when the sender chose to
 * share a deliberately posed rig (§6.4) — every other field always travels.
 */

export const VERSION = "a1";
/** Encoded characters, cap (plan §6.3): clears the corpus maximum by 36%. */
export const CAP_CHARS = 8000;

function hasStreams() {
  return typeof CompressionStream === "function" && typeof DecompressionStream === "function";
}

async function pump(stream, bytes) {
  const writer = stream.writable.getWriter();
  const p = writer.write(bytes).then(() => writer.close());
  const chunks = [];
  const reader = stream.readable.getReader();
  // Drain concurrently with the write so a large payload cannot deadlock a
  // stream whose internal buffer is smaller than the input.
  const draining = (async () => {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      chunks.push(value);
    }
  })();
  await Promise.all([p, draining]);
  let total = 0;
  for (const c of chunks) total += c.length;
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) { out.set(c, off); off += c.length; }
  return out;
}

const deflateRaw = (bytes) => pump(new CompressionStream("deflate-raw"), bytes);
const inflateRaw = (bytes) => pump(new DecompressionStream("deflate-raw"), bytes);

function toBase64Url(bytes) {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64Url(s) {
  const b64 = s.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (s.length % 4)) % 4);
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

/**
 * Encode a share payload (the `{v, name, src, view}` object) into a fragment
 * string, WITHOUT the leading `#`. Never returns a link past `CAP_CHARS` —
 * over the cap the caller must offer file export instead, not a truncated
 * link.
 *
 * `{ok: false, reason}` on: no `CompressionStream` (pre-16.4 Safari and
 * similar), or the encoded payload is over the cap.
 */
export async function encodeShare(payload) {
  if (!hasStreams()) {
    return { ok: false, reason: "this browser can't compress a share link — "
      + "export the .aitna file instead" };
  }
  const json = JSON.stringify(payload);
  const raw = new TextEncoder().encode(json);
  const compressed = await deflateRaw(raw);
  const fragment = `${VERSION}.${toBase64Url(compressed)}`;
  if (fragment.length > CAP_CHARS) {
    return { ok: false, reason: `this design is too large to share as a link `
      + `(${fragment.length} characters, cap ${CAP_CHARS}) — export the .aitna file instead`,
      length: fragment.length };
  }
  return { ok: true, fragment, length: fragment.length };
}

/**
 * Decode a fragment string (without the leading `#`) back into the payload
 * object. The version token is read BEFORE any decompression — an unknown
 * version refuses with a clear message and NEVER attempts a parse it does not
 * understand (§6.5): a mangled parse would produce a program the sender never
 * wrote, attributed to the sender.
 */
export async function decodeShare(fragment) {
  const s = String(fragment || "");
  if (!s) return { ok: false, reason: "empty link" };
  const dot = s.indexOf(".");
  const version = dot < 0 ? s : s.slice(0, dot);
  if (version !== VERSION) {
    return { ok: false, reason: "this link was made by a newer version of the Aitna editor; "
      + "reload the page to update" };
  }
  if (!hasStreams()) {
    return { ok: false, reason: "this browser can't open a compressed share link — "
      + "it needs Safari 16.4+ or a current Chrome/Firefox" };
  }
  const body = s.slice(dot + 1);
  let payload;
  try {
    const compressed = fromBase64Url(body);
    const raw = await inflateRaw(compressed);
    payload = JSON.parse(new TextDecoder().decode(raw));
  } catch {
    return { ok: false, reason: "this link could not be read — it may be corrupted" };
  }
  if (!payload || typeof payload !== "object" || typeof payload.src !== "string") {
    return { ok: false, reason: "this link could not be read — it may be corrupted" };
  }
  return { ok: true, value: payload };
}
