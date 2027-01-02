/**
 * Agents on branches without a browser: the pool, one session, and several at one time. A fake worker
 * stands for the compiler: a text with "BROKEN" has an error, and `param NAME = N` declares a parameter.
 */
import assert from "node:assert/strict";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { createPool } from "../../src/agent/pool.js";
import { createSession } from "../../src/agent/session.js";
import { createSessions } from "../../src/agent/sessions.js";
import { createHistory } from "../../src/history/history.js";
import { memoryStore } from "../../src/history/store.js";

const START = "cup = shape {\n  param size = 1\n  part body = cube(1)\n}";
const withPart = (name) => START.replace("\n}", `\n  part ${name} = ball(1)\n}`);

function fakeWorker(log = [], ms = 2) {
  return (onCrash) => {
    let stopped = false, end = () => {};
    const answer = ({ op, source }) => {
      if (op === "check") return { value: { parsed: true, diagnostics: source.includes("BROKEN")
        ? [{ code: "E-NAME", severity: "error", line: 1, col: 1, msg: "no" }] : [] } };
      if (op === "ir") {
        const params = Object.fromEntries([...source.matchAll(/param (\w+) = (\S+)/g)]
          .map(([, name, value]) => [name, { kind: "number", default: Number(value),
            ...(source.includes("SMALL") ? { domain: [0, 1] } : {}) }]));
        return { value: { asset: { shape: "cup", params, channels: [], joints: [], parts: [] } } };
      }
      if (op === "edit") return { value: { source: `${source}\n# edited` } };
      return { value: { asset: { parts: [], joints: [], channels: [] } }, review: { advisories: [] }, three: {} };
    };
    return {
      async call(msg) {
        log.push(msg);
        const slow = msg.op === "check" && msg.source.includes("SLOW");
        await (slow ? new Promise((go) => { end = go; }) : wait(ms));       // a slow call ends with its worker
        if (msg.op === "crash") { onCrash(); return { ok: false, error: "crash" }; }
        return stopped ? { ok: false, error: "stopped" } : { ok: true, ...answer(msg) };
      },
      stop() { stopped = true; log.push("stop"); end(); },
    };
  };
}

test("the pool: never more leases than its size, the person first, and one count of generations", async () => {
  const log = [];
  const pool = createPool({ size: 2, create: async (crash) => fakeWorker(log)(crash), idleMs: 5 });
  const [a, b] = [await pool.lease(), await pool.lease()];
  const order = [];
  const c = pool.lease().then((l) => { order.push("agent"); l.stop(); });
  const d = pool.lease({ first: true }).then((l) => { order.push("person"); l.stop(); });
  await a.call({ op: "session_open", gen: 1, source: "" });
  await a.call({ op: "session_open", gen: 2, source: "" });
  assert.deepEqual(pool.stats(), { out: 2, most: 2, free: 0, waiting: 2 });
  a.stop();
  await Promise.all([c, d]);
  assert.deepEqual(order, ["person", "agent"]);
  const again = await pool.lease();
  await again.call({ op: "session_open", gen: 1, source: "" });
  assert.deepEqual(log.filter((m) => m.gen).map((m) => m.gen), [1, 2, 3], "a build session of an old lease is never newer");
  again.stop();
  b.stop();
  assert.equal((await b.call({ op: "check", source: "" })).ok, false);
  await wait(30);
  assert.equal(pool.stats().free, 0, "an idle pool holds no worker");
});

test("the pool: a cancel ends a call that runs and a request that waits, and a crash costs one worker", async () => {
  const log = [];
  const pool = createPool({ size: 1, create: async (crash) => fakeWorker(log)(crash) });
  const stop = new AbortController();
  const held = await pool.lease({ signal: stop.signal });
  const waits = pool.lease({ signal: stop.signal });
  held.call({ op: "check", source: "SLOW" });
  await wait(5);
  stop.abort();
  assert.equal((await (await waits).call({ op: "check", source: "" })).ok, false);
  assert.ok(log.includes("stop"), "the worker of a call that runs ends");
  const next = await pool.lease();
  assert.equal((await next.call({ op: "check", source: "" })).ok, true, "the next lease has a new worker");
  assert.equal((await next.call({ op: "crash" })).ok, false);
  assert.match((await next.call({ op: "check", source: "" })).error, /worker stopped/);
  next.stop();
  const last = await pool.lease();
  assert.equal((await last.call({ op: "check", source: "" })).ok, true);
  last.stop();
  assert.equal(pool.stats().out, 0);
});

test("the pool: an agent waits while the person edits, and not for ever", async () => {
  let busy = true;
  const pool = createPool({ size: 1, create: async (crash) => fakeWorker()(crash), busy: () => busy, yieldMs: 150 });
  const lease = await pool.lease();
  const time = async (job) => { const from = performance.now(); await job; return performance.now() - from; };
  assert.ok(await time(lease.call({ op: "check", source: "" })) >= 145);
  setTimeout(() => { busy = false; }, 30);
  assert.ok(await time(lease.call({ op: "check", source: "" })) < 120);
  busy = true;
  lease.stop();
  const person = await pool.lease({ first: true });
  assert.ok(await time(person.call({ op: "check", source: "" })) < 40);
  person.stop();
});

// A model that gives the tool calls of `script`, one for each step. A step gets the last tool result.
function model(script) {
  const heard = [];
  let step = 0;
  const provider = {
    pushUser: (messages, text) => messages.push({ text }), pushAssistant() {},
    pushToolResults: (messages, results) => heard.push(...results.map((r) => r.result)),
    buildRequest: () => ({ url: "", headers: {}, body: {} }),
    parseResponse: (json) => json,
  };
  const fetchImpl = async (url, { signal }) => {
    const next = script[step++];
    const made = typeof next === "function" ? await next(heard.at(-1), signal) : next;
    return { ok: true, json: async () => ({ usage: { input: 10, output: 5 }, stopReason: "stop", text: made ? "" : "Ready.",
      toolCalls: made ? [{ id: step, name: made[0], input: made[1] }] : [] }) };
  };
  return { heard, connection: { provider, fetchImpl, system: "", text: "" } };
}
const write = (source) => (last) => ["set_source", { source, revision: last.revision }];
const READ = ["get_source", {}];

async function bench() {
  const history = createHistory(memoryStore());
  const handle = await history.open("cup.aitna");
  const base = await history.record(handle, { path: "cup.aitna", source: START, files: { "lib.aitna": "x" }, params: { size: 2 } });
  const pool = createPool({ size: 2, create: async (crash) => fakeWorker()(crash) });
  const pictures = [];
  const agents = createSessions({ history, session: { lease: pool.lease, look: () => ({ direct: true, timeoutMs: 5000 }),
    paint: async () => ({ blob: new Blob(["x"]), parts: [] }), sheet: () => ({ ok: true, rows: [] }) },
  drawn: (h, id) => pictures.push(id), released() {}, changed() {} });
  const start = (request, script, more) => {
    const { connection, heard } = model(script);
    return agents.start({ handle, base: base.id, request, tier: "standard", path: "cup.aitna", connection: { ...connection, ...more } })
      .then((agent) => ({ agent, heard }));
  };
  const line = async (agent) => Promise.all([...handle.versions.values()].filter((v) => v.turn === agent.turn)
    .map(async (v) => ({ ...v, text: (await history.state(handle, v.id)).source })));
  return { history, handle, base, agents, start, line, pool, pictures };
}

test("two agents that write at one time have two lines, and the person stays where they are", async () => {
  const b = await bench();
  const [one, two] = await Promise.all([
    b.start("a lid", [READ, write(withPart("lid")), write(withPart("lid").replace("ball", "cube"))]),
    b.start("a handle", [READ, write(withPart("handle")), (last) => ["set_params", { values: { size: 3 } }]]),
  ]);
  // The person edits in between.
  const mine = await b.history.record(b.handle, { path: "cup.aitna", source: withPart("mine"), files: {}, params: {} });
  await Promise.all([one.agent.done, two.agent.done]);
  assert.equal(b.handle.current, mine.id);
  const [lid, handle] = [await b.line(one.agent), await b.line(two.agent)];
  assert.deepEqual([lid.length, handle.length], [2, 2]);
  for (const line of [lid, handle]) {
    assert.deepEqual(line.map((v) => v.parents[0]), [b.base.id, line[0].id], "each line starts at the version of the start");
    assert.deepEqual(line.map((v) => [v.by, v.checkpoint, v.files]), [["agent", false, b.base.files], ["agent", true, b.base.files]]);
  }
  assert.ok(lid.every((v) => /lid/.test(v.text) && !/handle|mine/.test(v.text)));
  assert.ok(handle.every((v) => /handle/.test(v.text) && !/lid|mine/.test(v.text)));
  assert.deepEqual([lid[1].params, handle[1].params, lid[1].name], [{ size: 2 }, { size: 3 }, "a lid"]);
  assert.deepEqual([one.agent.state, one.agent.answer, one.agent.cost.requests, one.agent.cost.input], ["done", "Ready.", 4, 40]);
  await wait(20);
  assert.ok(b.pictures.includes(lid[1].id) && b.pictures.includes(handle[1].id));
  assert.equal(b.pool.stats().out, 0, "every worker is back");
});

test("a revision belongs to one session", async () => {
  const b = await bench();
  let other;
  const first = await b.start("a", [READ, (last) => { other = last.revision; return write(withPart("lid"))(last); }]);
  await first.agent.done;
  const second = await b.start("b", [READ, write(withPart("x")), () => ["set_source", { source: withPart("y"), revision: "nothing" }],
    () => ["edit_source", { op: "delete", args: {}, revision: other }]]);
  await second.agent.done;
  assert.deepEqual(second.heard.map((r) => r.ok), [true, true, false, false]);
  assert.match(second.heard[3].source, /part x/);
  assert.equal((await b.line(second.agent)).length, 1);
});

test("a failure and a cancel keep the last good version, and the others go on", async () => {
  const b = await bench();
  const bad = await b.start("fails", [READ, write(withPart("lid")), write("BROKEN"), () => { throw new Error("503"); }]);
  const stuck = await b.start("stops", [READ, write(withPart("a")), write("SLOW")]);
  const good = await b.start("works", [READ, write(withPart("b"))]);
  await Promise.all([bad.agent.done, good.agent.done]);
  await wait(20);
  b.agents.stop(stuck.agent.id);
  await stuck.agent.done;
  assert.deepEqual([bad, stuck, good].map(({ agent }) => agent.state), ["failed", "stopped", "done"]);
  assert.match(bad.agent.detail, /503/);
  assert.equal(bad.heard[2].errors, 1, "the agent reads the error");
  for (const { agent } of [bad, stuck, good]) {
    const line = await b.line(agent);
    assert.deepEqual(line.map((v) => [v.checkpoint, v.name]), [[true, agent.request]]);
  }
  assert.equal((await b.history.unfinished(b.handle, bad.agent.tip)).source, "BROKEN", "the text with the error stays beside it");
  assert.deepEqual([b.agents.count(), b.pool.stats().out, b.handle.held], [0, 0, 0]);
});

test("a value outside its domain makes no version, and the agent reads why and can set another one", async () => {
  const b = await bench();                 // the version of the person holds size: 2
  const small = `${START}\n# SMALL`;
  const { agent, heard } = await b.start("x", [READ, write(small), ["set_params", { values: { size: 5 } }],
    ["set_params", { values: { size: 0.5 } }], null]);
  await agent.done;
  assert.match(JSON.stringify(heard[1]), /E-CONSTR.*size = 2 is outside its domain: 0\.\.1/);
  assert.match(heard[2].error, /size = 5 is outside its domain/);
  assert.equal(heard[3].ok, true);
  assert.deepEqual((await b.line(agent)).map((v) => [v.text, v.params]), [[small, { size: 0.5 }]]);
});

test("an agent with no version keeps its card until the person closes it", async () => {
  const b = await bench();
  const nothing = await b.start("what is this?", []);
  const broken = await b.start("x", [READ, write("BROKEN")]);
  const poor = await b.start("y", [READ], { limits: { hardStopUsd: 1 }, spent: () => 2 });
  await Promise.all([nothing, broken, poor].map(({ agent }) => agent.done));
  assert.deepEqual([nothing, broken, poor].map(({ agent }) => [agent.state, agent.now]), [["done", "changed nothing"],
    ["failed", "made no program that builds"], ["failed", "stopped at the spend limit"]]);
  assert.equal(poor.agent.cost.requests, 0);
  assert.equal(b.handle.versions.size, 1);
  b.agents.dismiss(nothing.agent.id);
  assert.equal(b.agents.of(b.handle).length, 2);
});

test("a session keeps the handle of its design, and the page can open the design again", async () => {
  const b = await bench();
  let go;
  const { agent } = await b.start("a lid", [READ, async (last) => { await new Promise((r) => { go = r; }); return write(withPart("lid"))(last); }]);
  await wait(20);
  b.history.close(b.handle);
  assert.equal(await b.history.open("cup.aitna"), b.handle);
  go();
  await agent.done;
  assert.equal(b.handle.versions.size, 2);
});

test("realize does not wait for a long review: it answers with the first rows and ends the worker", async () => {
  const log = [];
  const rows = { advisories: [{ code: "W-FLOAT", parts: ["lid"] }],
    not_run: [{ code: "W-CLASH", reason: "unfinished", msg: "the review did not get to this check" }] };
  const pool = createPool({ size: 1, create: async (crash) => {
    const worker = fakeWorker(log)(crash);
    return { ...worker, call: (msg, until, onRows) => {
      if (msg.op !== "review") return worker.call(msg, until);
      onRows(rows);
      return new Promise(() => {});
    } };
  } });
  const { host } = createSession({
    start: { state: { path: "cup.aitna", source: START, files: {}, params: {} }, base: "v1", tier: "mechanism" },
    deps: { lease: pool.lease, look: () => ({ direct: true, timeoutMs: 5000 }), reviewMs: 20, record: async () => null,
      paint: async () => ({ blob: new Blob(["x"]), parts: [] }), drawn() {}, changed() {} } });
  const told = await host.realizeSummary();
  assert.equal(told.ok, true);
  assert.deepEqual(told.advisories, rows.advisories);
  assert.match(told.not_run[0].msg, /did not get to this check: the review was stopped after 0\.02 s/);
  assert.equal(log.at(-1), "stop", "a review that nobody reads does not go on");
  assert.equal((await host.check()).parsed, true, "the next call has a new worker");
});
