/**
 * The design workspace — the user's own files, in the browser.
 *
 * The IDE used to read and write designs through the Python service
 * (`GET /api/files`, `GET`/`PUT /api/file`, rooted at `designs/`). A statically
 * served page has no server, so the workspace lives in browser storage instead.
 *
 * This module is the SEAM, and the seam is the point. Five functions —
 * `list`, `read`, `write`, `remove`, `lastFile` — plus the naming helpers.
 * Every one is `async`, even though `localStorage` is synchronous, so moving
 * the backing store to IndexedDB later changes THIS FILE and nothing else.
 *
 * Why `localStorage` today (plan §2): a design is 0.7–17 kB of text and the
 * whole 275-file eval corpus is 640 kB, so the ~5 MB origin quota is two orders
 * of magnitude away. The GLB is never stored — it is a pure function of the
 * source, the params and the profile, and the wasm realizer rebuilds it — which
 * removes the one argument that would force IndexedDB.
 *
 * What the store holds:
 *   aitna-ws:<path>       one design's source text
 *   aitna-ws-index        the JSON array of paths, so `list()` costs one read
 *   aitna-ide-last-file   the design to reopen (already used before this file)
 *
 * Known limits, both deliberate:
 *   * Clearing site data deletes every design. There is no server copy, by
 *     direction. `main.js` says so in the UI and offers export.
 *   * Two tabs editing one design race, and the last write wins.
 *     `localStorage` has no transactions. `onExternalChange` reports the
 *     collision so the IDE can warn instead of silently reloading.
 */

const PREFIX = "aitna-ws:";
const INDEX_KEY = "aitna-ws-index";
const LAST_FILE_KEY = "aitna-ide-last-file";

/** Thrown when the store refuses a write. `quota` marks the recoverable case. */
export class WorkspaceError extends Error {
  constructor(message, quota = false) {
    super(message);
    this.name = "WorkspaceError";
    this.quota = quota;
  }
}

function readIndex() {
  try {
    const raw = JSON.parse(localStorage.getItem(INDEX_KEY) || "[]");
    return Array.isArray(raw) ? raw.filter((p) => typeof p === "string") : [];
  } catch {
    return [];
  }
}

function writeIndex(paths) {
  localStorage.setItem(INDEX_KEY, JSON.stringify([...paths].sort()));
}

/**
 * A design name the store accepts: one flat `NAME.aitna`, no directory, no
 * traversal. The flat name space is the service's own (`_safe_rel` plus a
 * `.aitna` extension), and `import` resolves siblings in one directory, so a
 * flat workspace resolves every import the bundled examples can express.
 */
export function safeName(name) {
  const base = String(name || "").split(/[\\/]/).pop().trim();
  const stem = base.replace(/\.aitna$/i, "").replace(/[^A-Za-z0-9._-]/g, "_");
  if (!stem || stem.startsWith(".")) throw new WorkspaceError(`bad design name: ${name}`);
  return `${stem}.aitna`;
}

/** The design paths in the workspace, sorted. */
export async function list() {
  return readIndex().sort();
}

/** One design's source, or `null` when the workspace has no such design. */
export async function read(path) {
  const v = localStorage.getItem(PREFIX + safeName(path));
  return v === null ? null : v;
}

/**
 * Write one design. Throws a `WorkspaceError` with `quota` set when the store
 * is full — a silent autosave failure would lose the user's work, so the
 * caller MUST surface this.
 */
export async function write(path, source) {
  const name = safeName(path);
  try {
    localStorage.setItem(PREFIX + name, String(source));
  } catch (e) {
    const quota = e instanceof DOMException
      && (e.name === "QuotaExceededError" || e.code === 22);
    throw new WorkspaceError(
      quota ? "browser storage is full — export this design to a file" : String(e.message || e),
      quota,
    );
  }
  const idx = readIndex();
  if (!idx.includes(name)) writeIndex([...idx, name]);
  return name;
}

/** Delete one design. Deleting a design that is not there is not an error. */
export async function remove(path) {
  const name = safeName(path);
  localStorage.removeItem(PREFIX + name);
  writeIndex(readIndex().filter((p) => p !== name));
}

/** The design to reopen, or `null`. Pass a path to set it. */
export async function lastFile(path) {
  if (path === undefined) return localStorage.getItem(LAST_FILE_KEY);
  if (path === null) localStorage.removeItem(LAST_FILE_KEY);
  else localStorage.setItem(LAST_FILE_KEY, safeName(path));
  return path;
}

/**
 * A free name near `want`: `want` itself when the workspace has no such
 * design, else `want-2`, `want-3`, … On a collision the workspace SUFFIXES; it
 * never overwrites. Overwriting a design is the one unrecoverable action in a
 * store with no server backup.
 */
export async function freeName(want) {
  const name = safeName(want);
  const taken = new Set(readIndex());
  if (!taken.has(name)) return name;
  const stem = name.replace(/\.aitna$/, "");
  for (let n = 2; ; n++) {
    const cand = `${stem}-${n}.aitna`;
    if (!taken.has(cand)) return cand;
  }
}

/**
 * Report a write another TAB made to a design this tab holds. `localStorage`
 * fires `storage` only in the OTHER tabs, which is exactly the collision the
 * IDE must warn about.
 */
export function onExternalChange(fn) {
  window.addEventListener("storage", (e) => {
    if (!e.key || !e.key.startsWith(PREFIX)) return;
    fn(e.key.slice(PREFIX.length));
  });
}

/** Total bytes the designs occupy — the number the storage notice reports. */
export async function usage() {
  let n = 0;
  for (const p of readIndex()) n += (localStorage.getItem(PREFIX + p) || "").length;
  return n;
}
