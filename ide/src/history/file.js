/**
 * The history file: a design with all its versions, as one JSON text.
 *
 * `ide/HISTORY_FORMAT.md` is the contract, and `test/fixtures/history/` holds files that each
 * reader must accept or refuse. This module is PURE: no DOM, no storage.
 */
export const FORMAT = "aitna-history";
export const FORMAT_VERSION = 1;
export const FILE_ENDING = ".aitna-history";

const KNOWN = ["format", "version", "name", "current", "texts", "versions", "unfinished"];
const isObject = (value) => !!value && typeof value === "object" && !Array.isArray(value);

/**
 * `versions` are records as the file holds them, except that `source` and `files` name keys of
 * the Map `texts`. `extra` holds the unknown fields of the file that the design came from.
 */
export function writeHistory({ name, current, versions, texts, unfinished = [], extra = {} }) {
  const used = {};
  const use = (key) => { used[key] = texts.get(key); };
  for (const v of [...versions, ...unfinished]) {
    use(v.source);
    for (const key of Object.values(v.files)) use(key);
  }
  return `${JSON.stringify({ format: FORMAT, version: FORMAT_VERSION, name, current,
    versions, unfinished, texts: used, ...extra }, null, 1)}\n`;
}

/**
 * Read a history file. Answers `{ ok: true, name, current, versions, texts, unfinished,
 * extra }`, or `{ ok: false, error }` with a reason that a person can read. A file is
 * accepted as a whole or refused as a whole.
 */
export function readHistory(text) {
  const no = (error) => ({ ok: false, error });
  let file;
  try { file = JSON.parse(text); } catch { return no("This file is not a history file: it is not JSON."); }
  if (!isObject(file) || file.format !== FORMAT) return no("This file is not an Aitna history file.");
  if (!Number.isInteger(file.version) || file.version < 1) return no("The file has no version number.");
  if (file.version > FORMAT_VERSION)
    return no(`The file has format version ${file.version}, and this editor reads up to ${FORMAT_VERSION}. Use a newer editor.`);
  if (typeof file.name !== "string" || !file.name) return no("The file does not name its design.");
  if (!isObject(file.texts) || Object.values(file.texts).some((t) => typeof t !== "string"))
    return no("The table of texts is damaged.");
  if (!Array.isArray(file.versions) || !file.versions.length) return no("The file has no versions.");

  const texts = new Map(Object.entries(file.texts));
  const stateError = (v) => {
    if (!isObject(v.files) || !isObject(v.params)) return "has no files or no parameters";
    for (const key of [v.source, ...Object.values(v.files)])
      if (typeof key !== "string" || !texts.has(key)) return "names a text that is not in the file";
    // a slider holds a number, and a pick the text of its option: `knob`, `railgun(len: 2)`
    if (Object.values(v.params).some((x) => typeof x === "string" ? !x.trim() : !Number.isFinite(x)))
      return "has a parameter that is not a number or an option";
    return "";
  };
  const seen = new Set();
  for (const [i, v] of file.versions.entries()) {
    const which = `Version ${i + 1}`;
    if (!isObject(v) || typeof v.id !== "string" || !v.id) return no(`${which} has no id.`);
    if (seen.has(v.id)) return no(`${which} has the id of another version.`);
    if (!Array.isArray(v.parents) || v.parents.some((p) => typeof p !== "string"))
      return no(`${which} has a damaged list of parents.`);
    // Each parent comes before its children, so the graph has no cycle.
    if (v.parents.some((p) => !seen.has(p))) return no(`${which} names a parent that does not come before it.`);
    if (typeof v.at !== "number" || !Number.isFinite(v.at)) return no(`${which} has no time.`);
    const bad = stateError(v);
    if (bad) return no(`${which} ${bad}.`);
    seen.add(v.id);
  }
  if (!seen.has(file.current)) return no("The file does not say which version is the current one.");
  const unfinished = file.unfinished ?? [];
  if (!Array.isArray(unfinished)
      || unfinished.some((u) => !isObject(u) || !seen.has(u.id) || stateError(u)))
    return no("The unfinished texts are damaged.");
  const extra = Object.fromEntries(Object.entries(file).filter(([key]) => !KNOWN.includes(key)));
  return { ok: true, name: file.name, current: file.current, versions: file.versions, texts,
    unfinished, extra };
}
