/**
 * The storage interface of the history, and its two forms: IndexedDB and plain memory.
 *
 * A store has ONE function:
 *
 *   store.tx(tables, write, body)
 *
 * `body` gets one object for each named table, with `get(key)`, `put(row)`, `delete(key)`,
 * `all(index, value)` and `keys()`; each answers a promise. Either every write of a body is
 * stored or none is: a throw, a full disk and a crash all leave the store as it was. Two
 * bodies that write one table never run at the same time, also from two tabs. A body must
 * wait for nothing but its tables.
 *
 * `history.js` holds the logic on top. Another host of the editor brings its own storage: it needs
 * only this function.
 */
export const TABLES = {
  designs: { key: "id", index: "path" },                   // one row for each design
  versions: { key: ["design", "id"], index: "design" },    // never changed after the first write
  marks: { key: ["design", "id"], index: "design" },       // star, name, archived
  texts: { key: "key" },                                   // each text once
  unfinished: { key: ["design", "id"], index: "design" },  // a text with an error, by the version it came from
  pictures: { key: ["design", "id"], index: "design" },    // a cache
  pictureInfo: { key: ["design", "id"], index: "design" }, // its sizes and dates
};
const NAME = "aitna-history";
const DB_VERSION = 1;

/** A write that the store refused. `full` is true when the browser has no more space. */
export class StoreError extends Error {
  constructor(message, full = false) {
    super(message);
    this.name = "StoreError";
    this.full = full;
  }
}

/** `tables` is the form of another store, for example that of the chats (`agent/chats.js`). */
export function memoryStore({ tables = TABLES } = {}) {
  const data = Object.fromEntries(Object.keys(tables).map((name) => [name, new Map()]));
  let last = Promise.resolve();
  const text = JSON.stringify;
  const run = async (names, write, body) => {
    const copy = Object.fromEntries(names.map((name) => [name, write ? new Map(data[name]) : data[name]]));
    const t = Object.fromEntries(names.map((name) => {
      const { key, index } = tables[name];
      const keyOf = (row) => (Array.isArray(key) ? key.map((k) => row[k]) : row[key]);
      return [name, {
        get: async (k) => copy[name].get(text(k)),
        put: async (row) => { copy[name].set(text(keyOf(row)), row); },
        delete: async (k) => { copy[name].delete(text(k)); },
        all: async (by, value) => [...copy[name].values()].filter((row) => !by || row[index] === value),
        keys: async () => [...copy[name].values()].map(keyOf),
      }];
    }));
    const answer = await body(t);
    if (write) Object.assign(data, copy);
    return answer;
  };
  return {
    kind: "memory",
    tx(names, write, body) {
      const mine = last.then(() => run(names, write, body));
      last = mine.catch(() => {});
      return mine;
    },
    close() {},
  };
}

const settled = (request) => new Promise((resolve, reject) => {
  request.onsuccess = () => resolve(request.result);
  request.onerror = () => reject(request.error);
});
const isFull = (error) => error?.name === "QuotaExceededError";

/** Open the store of this browser. Rejects when the browser has none (a private window can). */
export function browserStore({ name = NAME, tables = TABLES, timeoutMs = 2000 } = {}) {
  return new Promise((resolve, reject) => {
    const give = setTimeout(() => reject(new StoreError("the browser storage did not answer")), timeoutMs);
    let open;
    try { open = indexedDB.open(name, DB_VERSION); } catch (e) { clearTimeout(give); reject(e); return; }
    open.onupgradeneeded = () => {
      for (const [table, { key, index }] of Object.entries(tables)) {
        const made = open.result.createObjectStore(table, { keyPath: key });
        if (index) made.createIndex(index, index);
      }
    };
    open.onerror = () => { clearTimeout(give); reject(open.error); };
    open.onsuccess = () => {
      clearTimeout(give);
      const db = open.result;
      db.onversionchange = () => db.close();           // a newer editor in another tab goes first
      resolve({
        kind: "browser",
        close: () => db.close(),
        async tx(names, write, body) {
          const tx = db.transaction(names, write ? "readwrite" : "readonly");
          const done = new Promise((ok, no) => {
            tx.oncomplete = () => ok();
            tx.onabort = () => no(tx.error);
          });
          done.catch(() => {});
          const t = Object.fromEntries(names.map((table) => {
            const rows = tx.objectStore(table);
            return [table, {
              get: (key) => settled(rows.get(key)),
              put: (row) => settled(rows.put(row)),
              delete: (key) => settled(rows.delete(key)),
              all: (by, value) => settled(by ? rows.index(by).getAll(value) : rows.getAll()),
              keys: () => settled(rows.getAllKeys()),
            }];
          }));
          try {
            const answer = await body(t);
            await done;
            return answer;
          } catch (error) {
            try { tx.abort(); } catch { /* it ended already */ }
            const why = isFull(tx.error) ? tx.error : error || tx.error;
            throw new StoreError(String(why?.message || why || "the write was stopped"), isFull(why));
          }
        },
      });
    };
  });
}
