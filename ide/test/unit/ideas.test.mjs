import assert from "node:assert/strict";
import { test } from "node:test";
import { briefOf, countText, createIdeas, directions, endText, readIdeas, wordsOf } from "../../src/agent/ideas.js";
import { dispatchTool, START_IDEAS, TOOL_NAMES } from "../../src/agent/tools.js";

const handle = { id: "d1" };
const THREE = ["Arc", "Bar", "Knot"].map((name) => ({ name, brief: `make a ${name}` }));
const later = () => { let go, fail; const wait = new Promise((a, b) => { go = a; fail = b; }); return { wait, go, fail }; };
const tick = () => new Promise((go) => setTimeout(go));
const memory = () => { const m = new Map(); return { getItem: (k) => m.get(k) ?? null, setItem: (k, v) => m.set(k, v), removeItem: (k) => m.delete(k) }; };

function stage(storage = memory()) {
  const gates = {}, agents = {}, stopped = [], told = [];
  const ideas = createIdeas({ storage,
    async start(group, place) {
      await (gates[place.name] = later()).wait;
      const end = later();
      const agent = { id: place.id, state: "working", now: "starts", step: "", detail: "", answer: "", picture: null, tip: null, done: end.wait,
        end(state, more = {}) { Object.assign(agent, { state }, more); end.go(); } };
      agents[place.name] = agent;
      return agent;
    },
    stopAgent: (id) => stopped.push(id),
    ended: (group, place) => told.push([place.name, place.words]) });
  return { ideas, gates, agents, stopped, told, storage };
}

test("all the places are there at once, keep their order, and fill in any order", async () => {
  const { ideas, gates, agents, told } = stage();
  const group = ideas.open({ handle, request: "three handles", ideas: THREE });
  const see = () => ideas.placesOf(group).map(({ name, words }) => `${name} ${words}`);
  assert.deepEqual(see(), ["Arc waiting", "Bar waiting", "Knot waiting"]);
  assert.equal(countText(ideas.placesOf(group)), "3 ideas · 3 working");
  for (const name of ["Arc", "Bar", "Knot"]) gates[name].go();
  await tick();
  Object.assign(agents.Arc, { now: "changes", step: "edit_source" });
  Object.assign(agents.Bar, { now: "looks", step: "screenshot" });
  Object.assign(agents.Knot, { now: "thinks · step 2" });
  assert.deepEqual(see(), ["Arc working: changes the program", "Bar checking: looks at the model", "Knot working: thinks"]);
  agents.Knot.end("done", { tip: "v3", now: "ready" });
  await tick();
  assert.equal(countText(ideas.placesOf(group)), "3 ideas · 1 ready · 2 working");
  assert.equal(endText(ideas.placesOf(group)), "");
  agents.Arc.end("failed", { now: "the model call failed", detail: "the server is full", tip: null });
  agents.Bar.end("done", { now: "changed nothing", tip: null });
  await group.done;
  assert.deepEqual(see(), ["Arc failed: the model call failed: the server is full", "Bar failed: it changed nothing", "Knot ready"]);
  assert.equal(countText(ideas.placesOf(group)), "3 ideas · 1 ready · 2 failed");
  assert.equal(endText(ideas.placesOf(group)), "1 of 3 ideas is ready. The others ended.");
  assert.deepEqual(told.map(([name]) => name).sort(), ["Arc", "Bar", "Knot"]);
  assert.equal(ideas.working(), 0);
});

test("a stop before the start, a stop at work, and a start that fails", async () => {
  const { ideas, gates, agents, stopped } = stage();
  const group = ideas.open({ handle, request: "r", ideas: THREE });
  const [arc, bar] = group.places;
  ideas.stop(arc.id);
  assert.equal(ideas.find(arc.id).place.words, "stopped");
  gates.Arc.go(); gates.Bar.go(); gates.Knot.fail(new Error("no model is connected"));
  await tick();
  assert.deepEqual(stopped, [arc.id], "the agent that started late stops at once");
  ideas.stop(bar.id);
  assert.deepEqual(stopped, [arc.id, bar.id]);
  agents.Arc.end("stopped", { now: "stopped" });
  agents.Bar.end("stopped", { now: "stopped", tip: "v2" });
  await group.done;
  assert.deepEqual(ideas.placesOf(group).map((p) => p.words), ["stopped", "stopped", "failed: it did not start: no model is connected"]);
  assert.equal(endText(ideas.placesOf(group)), "No idea is ready.");
});

test("a reload keeps the ends, and says that it ended the agents at work", async () => {
  const first = stage();
  const group = first.ideas.open({ handle, request: "three", ideas: THREE });
  first.gates.Arc.go(); first.gates.Bar.go();
  await tick();
  first.agents.Arc.end("done", { tip: "a1", now: "ready", answer: "An arc." });
  await tick();
  // the browser cuts the calls off when the page goes, and that is no failure of an agent
  first.ideas.leave(true);
  first.agents.Bar.end("failed", { now: "the model call failed", detail: "Failed to fetch" });
  await tick();
  const next = stage(first.storage).ideas;
  assert.deepEqual(next.restore({ id: "another" }, () => null), []);
  assert.equal(next.groups().length, 0);
  const cut = next.restore(handle, (id) => ({ [group.places[0].id]: "a1", [group.places[1].id]: "b7" })[id] ?? null);
  assert.deepEqual(cut.map((p) => p.name), ["Bar", "Knot"]);
  assert.deepEqual(next.placesOf(next.groups()[0]).map((p) => [p.words, p.tip]),
    [["ready", "a1"], ["stopped: the page was loaded again", "b7"], ["stopped: the page was loaded again", null]]);
  assert.equal(next.working(), 0);
  assert.deepEqual(next.restore(handle, () => null), [], "one time");
  next.clear();
  assert.equal(next.groups().length, 0);
  assert.equal(stage(first.storage).ideas.restore(handle, () => null).length, 0);
});

test("a clear keeps the group whose agents work", async () => {
  const { ideas, gates } = stage();
  ideas.open({ handle, request: "r", ideas: THREE });
  gates.Arc.go();
  ideas.clear();
  assert.equal(ideas.groups().length, 1);
});

test("the tool reads 2 to 4 named ideas, and only the agent of the chat has it", async () => {
  assert.ok(!TOOL_NAMES.includes(START_IDEAS.name));
  assert.equal((await dispatchTool({}, "start_ideas", { ideas: THREE })).ok, false);
  const got = [];
  const host = { startIdeas: (list) => { got.push(list); return { ok: true }; } };
  assert.equal((await dispatchTool(host, "start_ideas", { ideas: THREE })).ok, true);
  assert.deepEqual(got, [THREE]);
  for (const bad of [undefined, [], THREE.slice(1, 2), [...THREE, ...THREE], [THREE[0], THREE[0]], [THREE[0], { name: "x" }]])
    assert.equal((await dispatchTool(host, "start_ideas", { ideas: bad })).ok, false);
  assert.match(readIdeas([{ name: "a  very\nlong name that no place on the card can hold", brief: "b" }, THREE[0]]).ideas[0].name, /^a very long.*…$/);
});

test("an agent of an idea has the language pages, and its card says so when it reads one", () => {
  for (const step of ["search_docs", "read_doc"]) {
    assert.ok(TOOL_NAMES.includes(step));
    assert.equal(wordsOf("working", { step }), "working: reads the language pages");
  }
});

test("each agent reads the request, its own idea, and the names of the others", () => {
  const list = directions(4);
  assert.equal(new Set(list.map(({ name }) => name)).size, 4);
  const group = { request: "a handle", places: list };
  const text = briefOf(group, list[1]);
  assert.match(text, /^The user asked: a handle\n/);
  assert.match(text, /ONE of them: “Simple”/);
  assert.match(text, /“Direct”, “Bold”, “Unexpected”/);
});
