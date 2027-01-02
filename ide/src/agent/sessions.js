/**
 * All the agents that work on branches (`session.js` is one of them): the start, the model loop, what each one
 * does now, the end, and the stop.
 *
 *   deps.history            the history (`history/history.js`)
 *   deps.session            what every session gets: `lease`, `paint`, `look`, `sheet`
 *   deps.drawn(handle, id, blob)   the picture of a version
 *   deps.released(handle)   no session works in this design now
 *   deps.changed()          a card changed
 *
 * An AGENT here is a plain record that a view can read:
 *   { id, handle, base, turn, at, request, name, state, now, step, detail, answer, picture, cost, tip }
 * `name` is the short name of its idea, or "". `step` is the tool that it uses now, or "".
 * `state` is "working", "done", "stopped" or "failed". `now` is the line of the card, `detail` the full
 * reason of the end, and `cost` is `{ requests, input, output, usd }`.
 */
import { newId } from "../history/history.js";
import { runAgentTurn, STOP_REASONS } from "./loop.js";
import { createSession } from "./session.js";
import { troubleText } from "./trouble.js";

// Short: the card of an agent is 150 px wide.
const DOES = {
  get_source: "reads", outline: "reads", probe: "reads", pose_state: "reads", list_rewrites: "reads",
  set_source: "writes", edit_source: "changes", apply_rewrite: "moves a part", check: "checks",
  realize: "measures", screenshot: "looks", set_params: "tries values", set_pose: "moves a joint",
  sample_sheet: "tries variants",
};
/** What the agent does, for its card. */
export const doingText = (tool) => DOES[tool] || "works";

/** The end of a loop, as `{ state, now, detail }`. */
export function endOf({ stop, detail, trouble }, limits = {}) {
  const say = (state, now, more = "") => ({ state, now, detail: more });
  switch (stop) {
    case STOP_REASONS.DONE: return say("done", "ready");
    case STOP_REASONS.INTERRUPTED: return say("stopped", "stopped");
    case STOP_REASONS.TOOL_CEILING: return say("failed", "stopped at the limit of tool calls", `The limit is ${limits.maxToolCalls} tool calls for one request.`);
    case STOP_REASONS.STEP_CEILING: return say("failed", "stopped at the limit of model calls");
    case STOP_REASONS.HARD_STOP: return say("failed", "stopped at the spend limit", `The limit is $${limits.hardStopUsd}. The settings of the chat have it.`);
    case STOP_REASONS.REFUSAL: return say("failed", "the model declined", detail || "");
    case STOP_REASONS.MAX_TOKENS: return say("failed", "the answer was cut off", detail.replaceAll("**", ""));
    case STOP_REASONS.CONTEXT_FULL: return say("failed", "the work is too long for the model");
    default: return say("failed", "the model call failed", trouble ? troubleText(trouble).replaceAll("**", "") : detail || "unknown error");
  }
}

export function createSessions({ history, session: shared, drawn, released, changed }) {
  const agents = new Map();
  const sessions = new Map();

  /**
   * Start one agent. `connection` is `{ provider, fetchImpl, limits, system, text, spent }`: `text` is the request as the
   * model reads it, and `spent()` is the money that counts against the limit beside the cost of this agent,
   * and `failed` is for the failure log.
   * Answers the record. `record.done` resolves at the end.
   */
  async function start({ handle, base, request, locked, tier, path, connection, id = newId(), name = "" }) {
    const release = history.hold(handle);
    const turn = id;
    const agent = { id, handle, base, turn, at: Date.now(), request, name, state: "working", now: "starts", step: "", detail: "", answer: "",
      picture: null, cost: { requests: 0, input: 0, output: 0, usd: 0 }, get tip() { return session?.tip ?? null; } };
    let session = null;
    const say = (now, step = "") => {
      if (agent.state !== "working" || agent.now === "stops" || (agent.now === now && agent.step === step)) return;
      Object.assign(agent, { now, step });
      changed();
    };
    try {
      const state = await history.state(handle, base);
      session = createSession({ start: { state: { ...state, path }, base, locked, tier }, deps: { ...shared,
        record: (next, parent) => history.record(handle, next, { kind: "agent", by: "agent", turn }, { parent, move: false }),
        drawn: (id, blob) => { agent.picture = blob; drawn(handle, id, blob); changed(); },
        changed } });
    } catch (error) { release(); released(handle); throw error; }
    agents.set(agent.id, agent);
    sessions.set(agent.id, session);
    changed();
    agent.done = work(agent, session, connection, say).finally(() => { release(); released(handle); changed(); });
    return agent;
  }

  async function work(agent, session, { provider, fetchImpl, limits = {}, system, text, spent = () => 0, failed }, say) {
    const messages = [];
    provider.pushUser(messages, text);
    let result;
    try {
      result = await runAgentTurn({ provider, system, messages, host: session.host, limits, budget: agent.cost,
        signal: session.signal, spent: () => spent(agent),
        fetchImpl: (...args) => { agent.cost.requests++; say(agent.cost.requests > 1 ? `thinks · step ${agent.cost.requests}` : "thinks"); return fetchImpl(...args); },
        events: {
          assistant: ({ text: said }) => { if (said.trim()) agent.answer = said.trim(); },
          tool: ({ phase, name }) => { if (phase === "start") say(doingText(name), name); },
          usage: changed,
          failed,
        } });
    } catch (error) { result = { stop: STOP_REASONS.ERROR, detail: String(error?.message || error) }; }

    const end = endOf(result, limits);
    if (agent.tip) {
      // A last text with an error stays beside the last good version.
      if (session.isBroken()) {
        await history.keepUnfinished(agent.handle, agent.tip, session.state()).catch(() => {});
        if (end.state === "done") Object.assign(end, { now: "ended with an error in its text", state: "failed",
          detail: "This is its last good version. The text with the error is beside it." });
      }
      await history.handBack(agent.handle, [...session.versions], { request: agent.request, name: agent.name });
    } else if (end.state === "done") {
      Object.assign(end, session.isBroken() && session.state().source !== (await history.state(agent.handle, agent.base)).source
        ? { state: "failed", now: "made no program that builds" } : { now: "changed nothing" });
    }
    Object.assign(agent, end);
  }

  const working = (agent) => agent.state === "working";
  let gone = 0;                    // the money of the agents that left the list
  const forget = (id) => { gone += agents.get(id).cost.usd; agents.delete(id); sessions.delete(id); };
  return {
    start,
    /** The agents of a design, oldest first. */
    of: (handle) => [...agents.values()].filter((agent) => agent.handle === handle),
    count: () => [...agents.values()].filter(working).length,
    /** The money of all the agents of this tab, in USD. */
    spent: () => gone + [...agents.values()].reduce((sum, { cost }) => sum + cost.usd, 0),
    stop(id) {
      const agent = agents.get(id);
      if (!agent || !working(agent)) return;
      sessions.get(id).cancel();
      agent.now = "stops";
      changed();
    },
    /** Take the card of an agent that ended off the tree. */
    dismiss(id) {
      if (!agents.has(id) || working(agents.get(id))) return;
      forget(id);
      changed();
    },
    /** The design goes away. */
    async drop(handle) {
      const mine = [...agents.values()].filter((agent) => agent.handle === handle);
      for (const { id } of mine) sessions.get(id).cancel();
      await Promise.all(mine.map((agent) => agent.done));
      for (const { id } of mine) forget(id);
    },
  };
}
