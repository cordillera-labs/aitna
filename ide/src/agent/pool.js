/**
 * The compile pool: a few core workers for everything that is not the live design.
 *
 * The agents, the variation sheet and the pictures of the history LEASE a worker for one sequence of calls,
 * because a build session needs all its calls in one worker. The leases go out in the order of
 * the requests, and a lease with `first` (the person asked for it) goes before the others.
 *
 * THE PERSON FIRST. Before each call of the others the pool waits while `busy()` says that the
 * person edits or that the live design builds. A call that runs already goes to its end: a wasm call
 * has no pause. The wait has a limit, so the agents go on when a person types for a long time.
 *
 * This module is PURE: `create(onCrash)` makes a client `{ call(msg, deadline, onRows), stop() }` (`sheet/engine.js`), and
 * the unit tests give one without a worker.
 */
const YIELD_MS = 4000;
const IDLE_MS = 10_000;
const STEP_MS = 40;
const ENDED = { ok: false, error: "this work was stopped" };

export function createPool({ size, create, busy = () => false, idleMs = IDLE_MS, yieldMs = YIELD_MS }) {
  const free = [];                  // { client, gen, timer }
  const waiting = [];               // { go, first }
  let out = 0;                      // the leases that somebody holds
  let most = 0;

  function drop(slot) {
    clearTimeout(slot.timer);
    slot.dead = true;
    slot.client.stop();
    const at = free.indexOf(slot);
    if (at >= 0) free.splice(at, 1);
  }
  async function take() {
    const slot = free.pop();
    if (slot) { clearTimeout(slot.timer); return slot; }
    const made = { client: null, gen: 0, dead: false, timer: null, onCrash: null };
    made.client = await create(() => { made.dead = true; made.onCrash?.(); });
    return made;
  }
  function pump() {
    while (waiting.length && out < size) {
      out++;
      most = Math.max(most, out);
      const at = waiting.findIndex((w) => w.first);
      const [next] = waiting.splice(Math.max(0, at), 1);
      take().then(next.go);
    }
  }
  function back(slot) {
    out--;
    if (slot.dead) slot.client.stop();
    else {
      slot.onCrash = null;
      free.push(slot);
      slot.timer = setTimeout(() => drop(slot), idleMs);
    }
    pump();
  }

  /**
   * Answers `{ call(msg, deadline), stop() }`. After `stop`, or after an abort of `signal`, each call answers
   * `ok: false`. It never rejects. Every lease needs its `stop`.
   */
  async function lease({ first = false, signal, onCrash = () => {} } = {}) {
    const slot = signal?.aborted ? null : await new Promise((go) => {
      const ticket = { first, go: (s) => { signal?.removeEventListener("abort", leave); go(s); } };
      const leave = () => {
        const at = waiting.indexOf(ticket);
        if (at >= 0) { waiting.splice(at, 1); go(null); }
      };
      signal?.addEventListener("abort", leave, { once: true });
      waiting.push(ticket);
      pump();
    });
    if (!slot) return { call: async () => ENDED, stop() {} };
    // The worker drops a build session of an older generation, and each lease counts from 1.
    const before = slot.gen;
    let over = false, runs = false;
    const stop = () => {
      if (over) return;
      over = true;
      signal?.removeEventListener("abort", stop);
      if (runs) slot.dead = true;          // a wasm call cannot be interrupted
      back(slot);
    };
    slot.onCrash = () => { if (!over) onCrash(); };
    if (signal?.aborted) stop();
    else signal?.addEventListener("abort", stop, { once: true });
    return {
      stop,
      async call(msg, deadline, onRows) {
        if (!first) {
          const limit = performance.now() + yieldMs;
          while (!over && busy() && performance.now() < limit) await new Promise((go) => setTimeout(go, STEP_MS));
        }
        if (over) return ENDED;
        if (slot.dead) return { ok: false, error: "the build worker stopped" };
        runs = true;
        const message = "gen" in msg ? { ...msg, gen: before + msg.gen } : msg;
        slot.gen = Math.max(slot.gen, message.gen || 0);
        const reply = await slot.client.call(message, deadline, onRows);
        runs = false;
        if (reply.dead) slot.dead = true;    // a trap leaves the module of the worker broken
        return over ? ENDED : reply;
      },
    };
  }
  return { lease, size, stats: () => ({ out, most, free: free.length, waiting: waiting.length }) };
}
