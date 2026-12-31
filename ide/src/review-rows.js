/**
 * A geometry review gives its rows in steps. The rows of the model at rest are there first, and the rules about
 * motion take the longest. Each step is a full envelope: `not_run` names the checks that are left, with the reason
 * `unfinished`. So the last step is a true answer when no other one comes.
 */
const MOTION = new Set(["W-CLASH", "W-LEAN", "W-DETACH", "W-FRAME-JUMP"]);
/** How long an agent waits for a complete review when the first rows are there. */
export const AGENT_WAIT_MS = 10_000;

const left = (rows) => (rows?.not_run || []).filter((n) => n.reason === "unfinished");

/** The words of the pill while the review runs, from the rows that are there. */
export function progressText(rows) {
  if (!rows) return "review running…";
  return left(rows).every((n) => MOTION.has(n.code)) ? "checks done, motion check running…"
    : "first checks done, review running…";
}

/** The rows of a review that does not go on, with `why` for each check that is left. */
export const stoppedRows = (rows, why) => ({ ...rows, not_run: (rows.not_run || []).map((n) =>
  (n.reason === "unfinished" ? { ...n, msg: `${n.msg}: ${why}` } : n)) });

/**
 * The answer of `ask(onRows)`, a review: `{ ok, value | error }`. After `ms` it is the rows that are there, or the
 * first ones to come. A review that fails after its first rows keeps them.
 */
export async function reviewWithin(ask, ms = AGENT_WAIT_MS) {
  let rows = null, timer = null, first = () => {};
  const some = new Promise((go) => { first = go; });
  const answer = ask((value) => { rows = value; first(); });
  const late = Promise.all([some, new Promise((go) => { timer = setTimeout(go, ms); })]).then(() => null);
  const reply = await Promise.race([answer, late]);
  clearTimeout(timer);
  if (reply?.ok || !rows) return reply;
  const why = reply ? reply.error : `the review was stopped after ${ms / 1000} s`;
  return { ok: true, value: stoppedRows(rows, why) };
}
