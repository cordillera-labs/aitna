/**
 * The history of the designs: a tree of versions, and the way back to each of them.
 *
 * This module holds no DOM code and no IndexedDB code. It writes through the storage
 * interface of `store.js`, and each view (the panel, the comparison, an agent)
 * reads the same object.
 *
 * A VERSION never changes after it is written:
 *   { id, parents, source, files, params, by, kind, label, at, turn }
 * `source` is the key of the program text, and `files` maps the name of each imported
 * workspace file to its key. `params` holds the preview values that differ from the program.
 * `by` is "human", "agent" or "sampler". `at` is in milliseconds since 1970, UTC. The versions
 * that anybody made during one request to an agent have the same `turn`.
 *
 * The MARKS can change, so they are stored beside the versions: `star`, `name`, `archived`,
 * `checkpoint`, and `request`, the full text that a person sent to the agent. `isCheckpoint` in
 * `tree.js` says which versions are checkpoints.
 *
 * A STATE is the content of a version with its texts: `{ path, source, files, params }`.
 *
 * A HANDLE is one design that is open in this tab: `{ path, id, current, versions, … }`.
 * `current` is the version that this tab works on. Two tabs can work on two versions of one
 * design: each new version names its own parent, so both lines stay.
 *
 * WHAT PARALLEL AGENTS NEED: `record(handle, state, act, { parent, move: false })` puts a new
 * version under ANY version and leaves `current` alone.
 */
import { changesBetween, labelFor, lineDiff, shortText } from "./changes.js";
import { readHistory, writeHistory } from "./file.js";
import { TABLES } from "./store.js";
import { byAge } from "./tree.js";

const NO_MARKS = { star: false, name: "", archived: false, checkpoint: false, request: "" };
const MARKS = Object.keys(NO_MARKS);
// The marks of `row`, each with its own type.
const marksOf = (row = {}) => Object.fromEntries(MARKS.map((key) =>
  [key, typeof NO_MARKS[key] === "string" ? String(row[key] || "") : !!row[key]]));
const HERE = ["unsaved", "unfinished"];         // facts of this tab, never written
const PICTURE_BYTES = 40e6;                     // the picture cache of all the designs
const DAY = 86_400_000;

const recordOf = (v) => Object.fromEntries(Object.entries(v)
  .filter(([key]) => !MARKS.includes(key) && !HERE.includes(key) && key !== "design"));
const sorted = (object = {}) => Object.fromEntries(Object.entries(object).sort(([a], [b]) => (a < b ? -1 : 1)));
const equal = (a, b) => JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));

// `crypto.randomUUID` and `crypto.subtle` need a secure context, and a page on a local
// network over HTTP has none.
export const newId = () => Array.from(crypto.getRandomValues(new Uint8Array(12)),
  (byte) => byte.toString(16).padStart(2, "0")).join("");

/** The key of a text: its length and two 53-bit hashes. `putText` handles two texts with one key. */
export function textKey(text) {
  const half = (seed) => {
    let a = 0xdeadbeef ^ seed, b = 0x41c6ce57 ^ seed;
    for (let i = 0; i < text.length; i++) {
      const c = text.charCodeAt(i);
      a = Math.imul(a ^ c, 2654435761);
      b = Math.imul(b ^ c, 1597334677);
    }
    a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
    b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
    return (4294967296 * (2097151 & b) + (a >>> 0)).toString(36);
  };
  return `${text.length.toString(36)}-${half(0)}-${half(7)}`;
}
async function putText(texts, text) {
  for (let key = textKey(text); ; key += "~") {
    const row = await texts.get(key);
    if (row && row.text !== text) continue;
    if (!row) await texts.put({ key, text });
    return key;
  }
}

/**
 * `channel` is a BroadcastChannel, or anything with `postMessage` and `onmessage`: it tells the
 * other tabs that a design has a new version.
 */
export function createHistory(store, { now = Date.now, channel = null, pictureBytes = PICTURE_BYTES } = {}) {
  const open = new Set();
  const listeners = new Set();
  const cache = new Map();                      // text key -> text
  let line = Promise.resolve();                 // the writes, one after the other
  const emit = (handle, what) => { for (const fn of listeners) fn(handle, what); };
  const inLine = (job) => {
    const mine = line.then(job);
    line = mine.catch(() => {});
    return mine;
  };
  const tell = (handle) => { try { channel?.postMessage({ design: handle.id }); } catch { /* closed */ } };

  async function load(handle) {
    const found = await store.tx(["designs", "versions", "marks", "unfinished"], false, async (t) => {
      const design = handle.id ? await t.designs.get(handle.id)
        : (await t.designs.all("path", handle.path))[0];
      if (!design) return null;
      const [versions, marks, unfinished] = await Promise.all(["versions", "marks", "unfinished"]
        .map((table) => t[table].all("design", design.id)));
      return { design, versions, marks, unfinished };
    });
    const unsaved = [...handle.versions.values()].filter((v) => v.unsaved);
    handle.versions = new Map();
    if (!found) {
      if (!unsaved.length) Object.assign(handle, { id: null, current: null });
    } else {
      Object.assign(handle, { id: found.design.id, extra: found.design.extra || {} });
      const marks = new Map(found.marks.map((row) => [row.id, row]));
      const kept = new Set(found.unfinished.map((row) => row.id));
      for (const { design, ...record } of found.versions.sort(byAge)) {
        handle.versions.set(record.id, { ...record, ...marksOf(marks.get(record.id)), unfinished: kept.has(record.id) });
      }
      if (!handle.versions.has(handle.current)) handle.current = found.design.current;
    }
    for (const v of unsaved) if (!handle.versions.has(v.id)) handle.versions.set(v.id, v);
    return handle;
  }

  if (channel) {
    channel.onmessage = ({ data }) => {
      for (const handle of open)
        if (handle.id && handle.id === data?.design) inLine(() => load(handle)).then(() => emit(handle, "versions"), () => {});
    };
  }

  async function textOf(key) {
    if (!cache.has(key)) {
      const row = await store.tx(["texts"], false, (t) => t.texts.get(key));
      if (!row) throw new Error("a text of this version is missing");
      cache.set(key, row.text);
    }
    return cache.get(key);
  }
  async function read(handle, { source, files, params }) {
    const entries = await Promise.all(Object.entries(files).map(async ([name, key]) => [name, await textOf(key)]));
    return { path: handle.path, source: await textOf(source), files: Object.fromEntries(entries), params: { ...params } };
  }
  const versionOf = (handle, id) => {
    const v = handle.versions.get(id);
    if (!v) throw new Error("this version is not in the history");
    return v;
  };

  // Write each version that is not stored yet. A refused write leaves them in this tab, and the
  // next version tries again.
  async function save(handle) {
    const jobs = [...handle.versions.values()].filter((v) => v.unsaved);
    if (!jobs.length || handle.transient) return;
    const write = () => store.tx(["designs", "versions", "texts", "marks"], true, async (t) => {
      let design = handle.id ? await t.designs.get(handle.id) : (await t.designs.all("path", handle.path))[0];
      const met = !!design && !handle.id;       // another tab made this design first
      design ||= { id: handle.id || newId(), path: handle.path, current: null, extra: handle.extra };
      const done = [];
      for (const v of jobs) {
        const record = recordOf(v);
        const parents = [];
        for (const id of record.parents)
          if (done.some((d) => d.id === id) || await t.versions.get([design.id, id])) parents.push(id);
        if (!parents.length && met && design.current && !done.length) parents.push(design.current);
        record.parents = parents;
        record.source = await putText(t.texts, cache.get(v.source));
        record.files = Object.fromEntries(await Promise.all(Object.entries(v.files)
          .map(async ([name, key]) => [name, await putText(t.texts, cache.get(key))])));
        await t.versions.put({ ...record, design: design.id });
        if (MARKS.some((key) => v[key]))
          await t.marks.put({ design: design.id, id: v.id, ...marksOf(v) });
        done.push(record);
      }
      design.current = handle.current;
      await t.designs.put(design);
      return { id: design.id, met, done };
    });
    try {
      const { id, met, done } = await write().catch(async (error) => {
        if (!error.full) throw error;
        await clearPictures();                  // the only part that can be made again
        return write();
      });
      handle.id = id;
      for (const record of done) {
        const v = handle.versions.get(record.id);
        Object.assign(v, record);
        delete v.unsaved;
      }
      handle.problem = "";
      if (met) await load(handle);
      tell(handle);
    } catch (error) {
      handle.problem = error.full ? "full" : "failed";
      handle.reason = error.message;
    }
  }

  function clearPictures() {
    return store.tx(["pictures", "pictureInfo"], true, async (t) => {
      for (const table of [t.pictures, t.pictureInfo])
        for (const key of await table.keys()) await table.delete(key);
    });
  }

  const api = {
    store,
    on(fn) { listeners.add(fn); return () => listeners.delete(fn); },

    /**
     * The design at `path`. A design with no history has no versions yet. With `transient`
     * nothing is stored until `rename` gives the design a name of the user's own: a design
     * from a share link.
     */
    async open(path, { transient = false } = {}) {
      for (const kept of open) if (kept.held && kept.path === path) return kept;
      const handle = { path, transient, held: 0, id: null, current: null, versions: new Map(), extra: {}, problem: "", reason: "" };
      if (!transient) await load(handle);
      open.add(handle);
      return handle;
    },
    close(handle) { if (!handle.held) open.delete(handle); },
    /** Somebody works in this design while the page can show another one: keep its one handle. */
    hold(handle) {
      handle.held++;
      let done = false;
      return () => { if (!done) { done = true; handle.held--; } };
    },

    /**
     * Make a version of `state` under `parent` (the current version when it is not given), and go
     * to it unless `move` is false. Answers the version, or null when nothing changed.
     */
    record(handle, state, { kind = "type", by = "human", label, turn } = {}, { parent, move = true } = {}) {
      return inLine(async () => {
        const base = handle.versions.get(parent ?? handle.current) || null;
        const keep = (text) => { const key = textKey(text); cache.set(key, text); return key; };
        const next = { source: keep(state.source),
          files: Object.fromEntries(Object.entries(state.files).map(([name, text]) => [name, keep(text)])),
          params: sorted(state.params) };
        if (base && base.source === next.source && equal(base.files, next.files) && equal(base.params, next.params))
          return null;
        const before = base && await read(handle, base);
        const last = Math.max(0, ...[...handle.versions.values()].map((v) => v.at));
        const v = { id: newId(), parents: base ? [base.id] : [], ...next, by, kind,
          label: label || labelFor(before, state, kind), at: Math.max(now(), last + 1),
          ...(turn ? { turn } : {}), ...NO_MARKS, checkpoint: !base, unfinished: false, unsaved: true };
        handle.versions.set(v.id, v);
        if (move || !base) handle.current = v.id;
        await save(handle);
        emit(handle, "versions");
        return v;
      });
    },

    /** The texts and the values of a version. */
    state: async (handle, id) => read(handle, versionOf(handle, id)),

    /** Work on this version from now on. No version changes. */
    go(handle, id) {
      versionOf(handle, id);
      return inLine(async () => {
        handle.current = id;
        emit(handle, "current");
        if (!handle.id) return;
        await store.tx(["designs"], true, async (t) => {
          const design = await t.designs.get(handle.id);
          if (design) await t.designs.put({ ...design, current: id });
        }).catch((error) => { handle.problem = error.full ? "full" : "failed"; handle.reason = error.message; });
      });
    },

    /** Change some marks of a version. */
    mark(handle, id, change) {
      const v = versionOf(handle, id);
      for (const key of MARKS) if (key in change) v[key] = change[key];
      emit(handle, "marks");
      return inLine(async () => {
        if (!handle.id) return;
        await store.tx(["marks"], true, (t) => t.marks.put({ design: handle.id, id, ...marksOf(v) }))
          .then(() => tell(handle),
            (error) => { handle.problem = error.full ? "full" : "failed"; handle.reason = error.message; });
      });
    },

    /**
     * An agent hands the work back. `ids` are the versions that it made, oldest first, and the last
     * one becomes a checkpoint. Its name is `name`, or the start of `request`, or else what the
     * request changed. A name that a person gave stays.
     */
    async handBack(handle, ids, { request = "", name = "" } = {}) {
      const last = versionOf(handle, ids.at(-1));
      const base = handle.versions.get(versionOf(handle, ids[0]).parents[0]);
      const [before, after] = await Promise.all([base && read(handle, base), read(handle, last)]);
      const title = shortText(name || request) || labelFor(before, after, "agent");
      return api.mark(handle, last.id, { checkpoint: true, request, name: last.name || title });
    },

    /** What changed from version `a` to version `b`, with the changed lines of each text. */
    async compare(handle, a, b) {
      const [before, after] = await Promise.all([a, b].map((id) => api.state(handle, id)));
      const { params, locked, items, files } = changesBetween(before, after);
      const texts = [["", before.source, after.source],
        ...files.map((name) => [name, before.files[name] ?? "", after.files[name] ?? ""])]
        .filter(([, x, y]) => x !== y).map(([name, x, y]) => ({ name: name || handle.path, lines: lineDiff(x, y) }));
      return { params, locked, items, texts };
    },

    /** Keep a text with an error beside the version that it came from. One for each version. */
    keepUnfinished(handle, id, state) {
      const v = versionOf(handle, id);
      return inLine(async () => {
        if (!handle.id) return;
        await store.tx(["texts", "unfinished"], true, async (t) => {
          const files = {};
          for (const [name, text] of Object.entries(state.files)) files[name] = await putText(t.texts, text);
          await t.unfinished.put({ design: handle.id, id, source: await putText(t.texts, state.source),
            files, params: sorted(state.params) });
        });
        v.unfinished = true;
        emit(handle, "marks");
      });
    },
    async unfinished(handle, id) {
      const row = await store.tx(["unfinished"], false, (t) => t.unfinished.get([handle.id, id]));
      return row ? read(handle, row) : null;
    },
    dropUnfinished(handle, id) {
      return inLine(async () => {
        await store.tx(["unfinished"], true, (t) => t.unfinished.delete([handle.id, id]));
        versionOf(handle, id).unfinished = false;
        emit(handle, "marks");
      });
    },

    /** The design has a new name: an example became the user's own design. */
    rename(handle, path) {
      return inLine(async () => {
        handle.path = path;
        handle.transient = false;
        await store.tx(["designs"], true, async (t) => {
          for (const other of await t.designs.all("path", path))      // the history of a lost file
            if (other.id !== handle.id) await t.designs.put({ ...other, path: `lost:${other.id}` });
          const design = handle.id && await t.designs.get(handle.id);
          if (design) await t.designs.put({ ...design, path });
        }).catch((error) => { handle.problem = error.full ? "full" : "failed"; handle.reason = error.message; });
        await save(handle);
        emit(handle, "versions");
      });
    },

    /** Delete the design at `path` with all its versions. */
    remove(path) {
      return inLine(() => store.tx(Object.keys(TABLES), true, async (t) => {
        for (const { id } of await t.designs.all("path", path)) {
          await t.designs.delete(id);
          for (const table of ["versions", "marks", "unfinished", "pictures", "pictureInfo"])
            for (const row of await t[table].all("design", id)) await t[table].delete([id, row.id]);
        }
        const used = new Set();
        for (const table of [t.versions, t.unfinished])
          for (const row of await table.all()) for (const key of [row.source, ...Object.values(row.files)]) used.add(key);
        for (const key of await t.texts.keys()) if (!used.has(key)) await t.texts.delete(key);
      }));
    },

    /** The history file of the design (`file.js`). */
    async write(handle, name = handle.path) {
      const versions = [...handle.versions.values()].sort(byAge)
        .map(({ unsaved, unfinished, ...v }) => v);
      const unfinished = !handle.id ? [] : (await store.tx(["unfinished"], false,
        (t) => t.unfinished.all("design", handle.id))).map(({ design, ...row }) => row);
      const texts = new Map();
      for (const v of [...versions, ...unfinished])
        for (const key of [v.source, ...Object.values(v.files)]) texts.set(key, await textOf(key));
      return writeHistory({ name, current: handle.current, versions: inOrder(versions), texts, unfinished, extra: handle.extra });
    },

    /**
     * Store a history file as the design `path`, which must have no history. Answers the state of
     * its current version, or throws with the reason. Nothing is stored after a refusal.
     */
    async read(text, path) {
      const file = readHistory(text);
      if (!file.ok) throw new Error(file.error);
      const design = newId();
      await inLine(() => store.tx(["designs", "versions", "marks", "texts", "unfinished"], true, async (t) => {
        for (const other of await t.designs.all("path", path)) await t.designs.put({ ...other, path: `lost:${other.id}` });
        const keys = new Map();
        for (const [key, body] of file.texts) keys.set(key, await putText(t.texts, body));
        const own = (row) => ({ ...row, design, source: keys.get(row.source),
          files: Object.fromEntries(Object.entries(row.files).map(([name, key]) => [name, keys.get(key)])) });
        for (const v of file.versions) {
          await t.versions.put(own(recordOf(v)));
          if (MARKS.some((key) => v[key]))
            await t.marks.put({ design, id: v.id, ...marksOf(v) });
        }
        for (const row of file.unfinished) await t.unfinished.put(own(row));
        await t.designs.put({ id: design, path, current: file.current, extra: file.extra });
      }));
      const v = file.versions.find(({ id }) => id === file.current);
      return { path, source: file.texts.get(v.source), params: { ...v.params },
        files: Object.fromEntries(Object.entries(v.files).map(([name, key]) => [name, file.texts.get(key)])) };
    },

    // ---- the pictures: a cache with a size limit ---------------------------------
    async pictureIds(handle) {
      if (!handle.id) return new Set();
      return new Set((await store.tx(["pictureInfo"], false, (t) => t.pictureInfo.all("design", handle.id)))
        .map((row) => row.id));
    },
    async picture(handle, id) {
      if (!handle.id) return null;
      const { row, info } = await store.tx(["pictures", "pictureInfo"], false, async (t) => ({
        row: await t.pictures.get([handle.id, id]), info: await t.pictureInfo.get([handle.id, id]) }));
      if (info && now() - info.used > DAY)
        store.tx(["pictureInfo"], true, (t) => t.pictureInfo.put({ ...info, used: now() })).catch(() => {});
      return row?.blob || null;
    },
    /** Keep a picture. The pictures that nobody looked at for the longest time go first. */
    async putPicture(handle, id, blob) {
      if (!handle.id || !handle.versions.has(id)) return;
      await store.tx(["pictures", "pictureInfo"], true, async (t) => {
        const rows = (await t.pictureInfo.all()).sort((a, b) => a.used - b.used);
        let total = rows.reduce((sum, row) => sum + row.bytes, blob.size);
        for (const row of rows) {
          if (total <= pictureBytes) break;
          total -= row.bytes;
          await t.pictures.delete([row.design, row.id]);
          await t.pictureInfo.delete([row.design, row.id]);
        }
        await t.pictures.put({ design: handle.id, id, blob });
        await t.pictureInfo.put({ design: handle.id, id, bytes: blob.size, used: now() });
      }).catch(() => {});                       // a cache that cannot grow is no fault
    },
    clearPictures,
  };
  return api;
}

// The file wants each parent before its children. The clock of two tabs can disagree.
function inOrder(versions) {
  const by = new Map(versions.map((v) => [v.id, v]));
  const out = new Set();
  for (const v of versions) {
    const stack = [v];
    while (stack.length) {
      const top = stack.at(-1);
      const wait = top.parents.map((id) => by.get(id)).filter((p) => p && !out.has(p));
      if (wait.length) stack.push(...wait);
      else { out.add(top); stack.pop(); }
    }
  }
  return [...out];
}
