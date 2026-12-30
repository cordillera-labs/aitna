/**
 * The client side of `core-worker.js`: requests with an id, a time limit for each
 * request, and a respawn after a crash or a timeout. The IDE (`main.js`) and the
 * embeddable viewer (`view/live.js`) use it.
 *
 * `enabled: false` keeps a client without a worker: a respawn then only fails the
 * requests that wait. `create` makes the worker.
 */
let requestId = 0;

const coreWorker = () =>
  new Worker(new URL("./core-worker.js", import.meta.url), { type: "module" });

export function makeWorkerClient(name, timeoutMs, { enabled = true, create = coreWorker } = {}) {
  return {
    name,
    enabled,
    create,
    worker: null,
    gen: 0,                    // bumps on every (re)spawn — a reply tagged with
                               // a stale generation is dropped, not resolved
                               // against the wrong pending map
    pending: new Map(),        // request id -> { gen, resolve, timer }
    timeoutMs,
  };
}

export function spawnClient(c) {
  c.gen += 1;
  const gen = c.gen;
  const w = c.create();
  w.onmessage = (ev) => {
    const msg = ev.data || {};
    const pending = c.pending.get(msg.id);
    if (!pending || pending.gen !== gen) return;   // stale — superseded worker
    if (msg.rows) { pending.onRows?.(msg.rows); return; }    // the review goes on
    c.pending.delete(msg.id);
    clearTimeout(pending.timer);
    pending.resolve(msg);
    // a trap leaves the module of the worker broken: `core-worker.js` says so
    if (msg.dead) respawnClient(c);
  };
  w.onerror = (e) => {
    console.warn(`aitna ${c.name} worker crashed — respawning:`, e.message || e);
    respawnClient(c);
  };
  c.worker = w;
}

// Kill the worker (if any), fail every request still waiting on it, then spawn
// a fresh one. `gen` guards against a reply from the OLD worker racing in after
// the respawn and resolving the wrong pending entry.
export function respawnClient(c, reason = `${c.name} worker restarted`) {
  if (c.worker) { try { c.worker.terminate(); } catch { /* already dead */ } }
  for (const pending of c.pending.values()) {
    clearTimeout(pending.timer);
    pending.resolve({ ok: false, error: reason });
  }
  c.pending.clear();
  if (c.enabled) spawnClient(c);
}

// One request. Resolves to the worker's reply — `{ok:true, …}` or
// `{ok:false, error}` — and NEVER rejects, so every call site handles the
// failure in one place. `onRows` gets the rows of a review that goes on (`review-rows.js`).
export function callWorker(c, msg, transfer, onRows) {
  if (!c.worker) return Promise.resolve({ ok: false, error: `${c.name} worker not ready` });
  const id = ++requestId;
  const gen = c.gen;
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      console.warn(`aitna ${c.name} worker timed out after ${c.timeoutMs}ms — respawning`);
      // resolves this (and every other pending) request
      respawnClient(c, `the ${c.name} took more than ${c.timeoutMs / 1000} s and was stopped`);
    }, c.timeoutMs);
    c.pending.set(id, { gen, timer, resolve, onRows });
    try {
      c.worker.postMessage({ id, ...msg }, transfer || []);
    } catch (e) {
      clearTimeout(timer);
      c.pending.delete(id);
      resolve({ ok: false, error: String(e.message || e) });
    }
  });
}
