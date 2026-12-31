/**
 * The rule that says when the work becomes a new version, and which version is a checkpoint.
 *
 * This module is PURE: the caller gives the clock and the timer. `test/fixtures/history/
 * recorder.json` holds its cases: a list of events, and the versions that must follow.
 *
 * The page tells the recorder three things:
 *   touch(kind, key, by)  a person or a tool changed the design. `key` names the thing that
 *                         changed, so two touches with one key are one action that goes on.
 *                         Each touch by "agent" is an action of its own
 *   compiled(ticket, s)   the program of state `s` compiles. `ticket()` gives the ticket when
 *                         the state is read, before the compile starts
 *   refused()             the program has an error
 *
 * ONE ACTION IS ONE VERSION. A typing pause and a slider wait until the hand rests
 * (`REST_MS`); `hold` says that a pointer is down. Each other action is complete at once.
 * `begin` and `end` put everything between them into one version: a paint that needs two
 * edits. A program with an error makes no version.
 *
 * A REQUEST TO AN AGENT IS ONE CHECKPOINT. `ask` opens a request, and `handBack` closes it. The
 * agent and the person both make versions while it is open. At the end the last version of the
 * agent becomes the checkpoint, so a request that changed nothing makes none.
 */
export const REST_MS = { type: 1500, slider: 600 };

/** Who makes a version of each kind. The rest is "human". */
const MAKER = { random: "sampler", agent: "agent" };

/**
 * `commit(state, { kind, by, turn })` makes a version. `turn` is `about.turn` of the open request. `checkpoint(made, request)` gets the answers of
 * `commit` for the versions that the agent made in `request`, oldest first.
 */
export function createRecorder({ commit, checkpoint = () => {}, later = (fn, ms) => setTimeout(fn, ms), cancel = clearTimeout }) {
  let act = null;            // the newest change: { kind, by, key }
  let n = 0;                 // counts the changes
  let ready = null;          // a state that compiles and waits: { act, state, n }
  let held = false;
  let timer = null;
  let group = null;          // { act, depth, ready }
  let request = null;        // { about, made }
  let idleTimer = null;
  let waiting = [];

  const stop = () => { cancel(timer); timer = null; };
  const answered = () => { const list = waiting; waiting = []; for (const go of list) go(); };
  function flush() {
    stop();
    const now = ready;
    ready = null;
    if (!now) return Promise.resolve(null);
    const { kind, by } = now.act;
    const made = commit(now.state, { kind, by, turn: request?.about.turn });
    if (by === "agent" && request) request.made.push(made);
    return made;
  }
  function rest() {
    stop();
    if (ready && !held) timer = later(() => { timer = null; flush(); }, REST_MS[ready.act.kind] ?? 0);
  }
  const make = (kind, key, by = MAKER[kind] || "human") => (by === "agent"
    ? { kind: "agent", key: `agent:${n}`, by } : { kind, key: `${kind}:${key}`, by });

  // `more` adds to what the start of the request said about it. Answers null when the agent made nothing.
  function handBack(more) {
    cancel(idleTimer);
    const done = request;
    request = null;
    return done?.made.length ? checkpoint(done.made, { ...done.about, ...more }) : null;
  }

  return {
    touch(kind, key = "", by) {
      n++;
      if (group) return;
      const next = make(kind, key, by);
      if (ready && ready.act.key !== next.key) flush();
      stop();
      act = next;
    },
    /** What the state that the caller reads now belongs to. */
    ticket: () => ({ act: group?.act || act || make("type", ""), n }),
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
    /** Everything up to `end` is one version. */
    begin(kind) {
      if (group) { group.depth++; return; }
      flush();
      group = { act: make(kind, ""), depth: 1, ready: null };
    },
    end() {
      if (!group || --group.depth > 0) return Promise.resolve(null);
      const done = group;
      group = null;
      if (done.ready) { flush(); ready = { act: done.act, state: done.ready, n }; }
      act = null;
      return flush();
    },
    /**
     * A request to an agent starts. `about` goes to `checkpoint` as it is. A request with `idle`
     * has no end that the agent tells: a silence of that time after `rested` ends it.
     */
    ask(about, { idle = 0 } = {}) {
      cancel(idleTimer);
      if (request && (!request.idle || idle)) return;      // one more call in the open request
      flush();               // the edits before the request do not belong to it
      handBack();
      request = { about, made: [], idle };
    },
    /** A tool call of an outside agent is complete. */
    rested() {
      if (!request?.idle) return;
      cancel(idleTimer);
      idleTimer = later(() => handBack(), request.idle);
    },
    handBack,
    /** Make the version that waits now. */
    flush,
    /** Resolves at the next answer of the compiler. */
    next: () => new Promise((go) => waiting.push(go)),
  };
}
