/**
 * SEVERAL IDEAS for one request: a group of 1 to 4 agents that start together, each on a branch of its own
 * (`sessions.js`). A group has all its PLACES from the first moment, in one order that never changes. An idea fills
 * its own place, and a place whose agent failed or was stopped stays and says so.
 *
 *   start(group, place)    -> the record of an agent (`sessions.js`), with the id of the place. Throws the reason
 *   stopAgent(id)
 *   changed()              a place changed
 *   ended(group, place)    one agent ended: a notice
 *   storage                `sessionStorage`: a reload of this tab shows the group again
 *
 * `open` also keeps on the group what the caller gives beside the ideas, for `start`.
 *
 * What a view reads (`placesOf`): { id, name, state, words, detail, tip, picture, answer }. `state` is "waiting", "working",
 * "ready", "failed" or "stopped", and `words` is the state as a sentence part.
 *
 * This module is PURE: `test/unit/ideas.test.mjs`.
 */
import { newId } from "../history/history.js";

export const MOST_IDEAS = 4;
const KEEP = 8;                    // groups in the storage
const KEY = "aitna-ide-ideas";

/** The directions of the ideas when the person gives only a number. */
const DIRECTIONS = [
  ["Direct", "Take the most direct reading of the request, and make it well."],
  ["Simple", "Look for the calmest and simplest form that answers the request."],
  ["Bold", "Look for a bold form with a strong silhouette."],
  ["Unexpected", "Look for a construction that the user does not expect, and that still answers the request."],
];
export const directions = (count) => DIRECTIONS.slice(0, count).map(([name, brief]) => ({ name, brief }));

const oneLine = (text, most) => {
  const line = String(text ?? "").replace(/\s+/g, " ").trim();
  return line.length > most ? `${line.slice(0, most - 1).trimEnd()}…` : line;
};
/** The ideas of a tool call, as `{ ideas }` or `{ error }`. */
export function readIdeas(list) {
  if (!Array.isArray(list) || list.length < 2 || list.length > MOST_IDEAS)
    return { error: `give 2 to ${MOST_IDEAS} ideas. For one idea, edit the design yourself` };
  const ideas = list.map((idea) => ({ name: oneLine(idea?.name, 32), brief: String(idea?.brief ?? "").trim() }));
  if (ideas.some(({ name, brief }) => !name || !brief)) return { error: "each idea needs a name and a brief" };
  if (new Set(ideas.map(({ name }) => name.toLowerCase())).size < ideas.length) return { error: "each idea needs a name of its own" };
  return { ideas };
}

/** The request as the agent of one place reads it. */
export function briefOf(group, place) {
  const others = group.places.filter((other) => other !== place).map((other) => `“${other.name}”`);
  return `The user asked: ${group.request}\n\nThe user gets ${group.places.length} separate ideas, and each has an agent of its own. `
    + `Make ONE of them: “${place.name}”. ${place.brief}\n\nOther agents make ${others.join(", ")} at the same time. `
    + "Make yours clearly different from those, and do not make them too.";
}

const CHECKS = new Set(["check", "realize", "screenshot", "set_pose", "set_params", "sample_sheet"]);
export const DOES = {
  get_source: "reads the program", outline: "reads the program", probe: "reads the program", pose_state: "reads the pose",
  search_docs: "reads the language pages", read_doc: "reads the language pages", list_rewrites: "reads the program", set_source: "writes the program", edit_source: "changes the program",
  apply_rewrite: "moves a part", check: "reads the diagnostics", realize: "measures the parts", screenshot: "looks at the model",
  set_params: "tries other values", set_pose: "moves a joint", sample_sheet: "looks at many variants", start_ideas: "starts the ideas",
};
/** The state of an agent in words: the same on the card, in the lists and beside a model. */
export function wordsOf(state, { now = "", detail = "", step = "" }) {
  if (state === "waiting") return "waiting";
  if (state === "ready") return "ready";
  if (state === "working") {
    if (now === "stops") return "working: stops";
    return `${CHECKS.has(step) ? "checking" : "working"}: ${DOES[step] || (now === "starts" ? "starts" : "thinks")}`;
  }
  const reason = [now === "stopped" ? "" : now, detail].filter(Boolean).join(": ");
  return reason ? `${state}: ${reason}` : state;
}

export function createIdeas({ start, stopAgent, changed = () => {}, ended = () => {}, storage = null }) {
  const groups = [];               // oldest first
  let leaving = false;             // the page goes away

  // A place is { id, name, brief, agent, own }: `agent` is the live record, and `own` is the state before it starts or after a reload.
  function show(place) {
    const { agent, own } = place;
    let state = own?.state || (agent.state === "done" ? "ready" : agent.state);
    const from = own || agent;
    let { now, detail } = from;
    const tip = agent?.tip ?? own?.tip ?? null;
    if (state === "ready" && !tip) { state = "failed"; now = "it changed nothing"; detail = ""; }
    return { id: place.id, name: place.name, state, words: wordsOf(state, { now, detail, step: from.step }), tip,
      detail: detail || "", answer: from.answer || "", picture: agent?.picture ?? null };
  }
  const placesOf = (group) => group.places.map(show);
  const works = ({ state }) => state === "waiting" || state === "working";

  function save() {
    if (leaving) return;
    try {
      const rows = groups.filter((group) => group.handle.id).slice(-KEEP).map(({ id, handle, request, at, places }) => ({ id,
        design: handle.id, request: oneLine(request, 400), at, places: places.map((place) => {
          const { name, state, tip } = show(place);
          const { now, detail, answer } = place.own || place.agent;
          return { id: place.id, name, state, tip, now, detail: oneLine(detail, 400), answer: oneLine(answer, 400) };
        }) }));
      const others = read().filter((row) => !groups.some((group) => group.id === row.id));
      storage?.setItem(KEY, JSON.stringify([...others, ...rows].slice(-KEEP)));
    } catch { /* a full storage loses the card after a reload, and nothing else */ }
  }
  function read() {
    try { const rows = JSON.parse(storage?.getItem(KEY)); return Array.isArray(rows) ? rows : []; } catch { return []; }
  }
  const touch = () => { save(); changed(); };

  async function run(group, place) {
    try {
      const agent = await start(group, place);
      place.agent = agent;
      const stop = place.own?.state === "stopped";     // the person did not wait for the start
      place.own = null;
      if (stop) stopAgent(place.id);
      touch();
      await agent.done;
    } catch (error) {
      if (place.own?.state !== "stopped")
        place.own = { state: "failed", now: "it did not start", detail: String(error?.message || error) };
    }
    touch();
    ended(group, show(place));
  }

  return {
    /**
     * Open a group and start its agents. All the places are there when this function answers, before any
     * agent runs. `group.done` resolves when the last one ended.
     */
    open({ handle, request, ideas, ...more }) {
      const group = { ...more, id: newId(), handle, request, at: Date.now(), places: ideas.map(({ name, brief }) => ({ id: newId(), name, brief,
        agent: null, own: { state: "waiting" } })) };
      groups.push(group);
      touch();
      group.done = Promise.all(group.places.map((place) => run(group, place)));
      return group;
    },
    placesOf,
    groups: () => groups,
    find: (id) => {
      for (const group of groups) {
        const place = group.places.find((one) => one.id === id);
        if (place) return { group, place: show(place) };
      }
      return null;
    },
    working: () => groups.flatMap(placesOf).filter(works).length,
    stop(id) {
      const place = groups.flatMap((group) => group.places).find((one) => one.id === id);
      if (!place || !works(show(place))) return;
      if (place.agent) { stopAgent(id); return; }
      place.own = { state: "stopped", now: "stopped" };
      touch();
    },
    /** The page goes away (true) or is back (false). The end of a call that the browser cuts off then is no failure. */
    leave(on) { leaving = on; },
    /** Something of an agent changed. */
    touch,
    /** Take the groups that ended away: the person cleared the chat. */
    clear() {
      for (let i = groups.length; i--;) if (!placesOf(groups[i]).some(works)) groups.splice(i, 1);
      try { storage?.removeItem(KEY); } catch { /* no storage */ }
      touch();
    },
    /**
     * The groups that this tab had before a reload, for the design that opens now. No agent goes on after
     * a reload. `tipOf(id)` is the last version of the agent `id` in the history, or null. Answers the
     * places whose agent the reload ended.
     */
    restore(handle, tipOf) {
      const cut = [];
      for (const row of read()) {
        if (row.design !== handle.id || groups.some((group) => group.id === row.id)) continue;
        const places = row.places.map(({ id, name, state, ...own }) => {
          const place = { id, name, brief: "", agent: null, own: { ...own, state, tip: tipOf(id) } };
          if (works({ state })) {
            place.own = { ...place.own, state: "stopped", now: "the page was loaded again" };
            cut.push(place);
          }
          return place;
        });
        groups.push({ id: row.id, handle, request: row.request, at: row.at, places, done: Promise.resolve() });
      }
      groups.sort((a, b) => a.at - b.at);
      if (cut.length) touch(); else changed();
      return cut;
    },
  };
}

/** The counts of a group: "3 ideas · 1 ready · 2 working". */
export function countText(places) {
  const count = (...states) => places.filter(({ state }) => states.includes(state)).length;
  const parts = [["ready", count("ready")], ["working", count("waiting", "working")], ["failed", count("failed")], ["stopped", count("stopped")]];
  return [`${places.length} ideas`, ...parts.filter(([, n]) => n).map(([word, n]) => `${n} ${word}`)].join(" · ");
}
/** The line of a group whose last agent ended, or "". */
export function endText(places) {
  if (places.some(({ state }) => state === "waiting" || state === "working")) return "";
  const ready = places.filter(({ state }) => state === "ready").length;
  if (ready === places.length) return `All ${ready} ideas are ready.`;
  return ready ? `${ready} of ${places.length} ideas ${ready === 1 ? "is" : "are"} ready. The others ended.` : "No idea is ready.";
}
