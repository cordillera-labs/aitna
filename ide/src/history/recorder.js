/**
 * The rule that says when the work becomes a new version.
 *
 * This module is PURE: the caller gives the clock and the timer. `test/fixtures/history/
 * recorder.json` holds its cases: a list of events, and the versions that must follow.
 *
 * The page tells the recorder three things:
 *   touch(kind, key)     a person or a tool changed the design. `key` names the thing that
 *                        changed, so two touches with one key are one action that goes on
 *   compiled(ticket, s)  the program of state `s` compiles. `ticket()` gives the ticket when
 *                        the state is read, before the compile starts
 *   refused()            the program has an error
 *
 * ONE ACTION IS ONE VERSION. A typing pause and a slider wait until the hand rests
 * (`REST_MS`); `hold` says that a pointer is down. Each other action is complete at once.
 * `begin` and `end` put everything between them into one version: a request to an agent, or
 * a paint that needs two edits. A program with an error makes no version.
 */
export const REST_MS = { type: 1500, slider: 600 };

/** Who makes a version of each kind. The rest is "human". */
const MAKER = { random: "sampler", agent: "agent" };

export function createRecorder({ commit, later = (fn, ms) => setTimeout(fn, ms), cancel = clearTimeout }) {
  let act = null;            // the newest change: { kind, by, key }
  let n = 0;                 // counts the changes
  let ready = null;          // a state that compiles and waits: { act, state, n }
  let held = false;
  let timer = null;
  let group = null;          // { act, depth, ready, idle }
  let idleTimer = null;
  let waiting = [];

  const stop = () => { cancel(timer); timer = null; };
  const answered = () => { const list = waiting; waiting = []; for (const go of list) go(); };
  function flush() {
    stop();
    const now = ready;
    ready = null;
    return now ? commit(now.state, { kind: now.act.kind, by: now.act.by }) : Promise.resolve(null);
  }
  function rest() {
    stop();
    if (ready && !held) timer = later(() => { timer = null; flush(); }, REST_MS[ready.act.kind] ?? 0);
  }
  const make = (kind, key, by) => ({ kind, key: `${kind}:${key}`, by: by || MAKER[kind] || "human" });

  function end() {
    if (!group || --group.depth > 0) return Promise.resolve(null);
    const done = group;
    group = null;
    cancel(idleTimer);
    if (done.ready) { flush(); ready = { act: done.act, state: done.ready, n }; }
    act = null;
    return flush();
  }

  return {
    touch(kind, key = "", by) {
      if (group?.idle && !group.busy) end();
      if (group) { n++; return; }
      n++;
      const next = make(kind, key, by);
      if (ready && ready.act.key !== next.key) flush();
      stop();
      act = next;
    },
    /** What the state that the caller reads now belongs to. */
    ticket: () => ({ act: group?.act || act || make("type", "", "human"), n }),
    compiled(ticket, state) {
      if (group && ticket.act === group.act) group.ready = state;
      else {
        if (ready && ready.act.key !== ticket.act.key) flush();
        ready = { act: ticket.act, state, n: ticket.n };
        if (REST_MS[ticket.act.kind] === undefined) flush();
        else if (ticket.n === n) rest();
      }
      answered();
    },
    refused() {
      rest();                // the last state that compiled is still a version
      answered();
    },
    /** A pointer is down (true) or up (false). */
    hold(on) {
      held = on;
      if (on) stop();
      else if (ready && ready.n === n) rest();
    },
    /** Everything up to `end` is one version. `idle` ends it after that time with no `begin`. */
    begin(kind, { by, idle = 0 } = {}) {
      if (group && !group.idle) { group.depth++; return; }
      if (group) { cancel(idleTimer); group.busy = true; return; }
      flush();
      group = { act: make(kind, "", by), depth: 1, ready: null, idle, busy: true };
    },
    end() {
      if (!group?.idle) return end();
      group.busy = false;
      cancel(idleTimer);
      idleTimer = later(end, group.idle);
      return Promise.resolve(null);
    },
    /** Make the version that waits now. */
    flush: () => (group?.idle ? end() : flush()),
    inGroup: () => !!group,
    /** Resolves at the next answer of the compiler. */
    next: () => new Promise((go) => waiting.push(go)),
  };
}
