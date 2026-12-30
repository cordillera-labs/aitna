/**
 * The history (`src/history/`) without a browser: the rules on the fixtures of
 * `test/fixtures/history/`, which another reader of the file can use too, and the version store on
 * plain memory. `test/browser/history.test.mjs` holds the same store on IndexedDB.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { labelFor, lineDiff, shortText } from "../../src/history/changes.js";
import { readHistory } from "../../src/history/file.js";
import { createHistory } from "../../src/history/history.js";
import { createRecorder } from "../../src/history/recorder.js";
import { memoryStore, StoreError } from "../../src/history/store.js";
import { ideasOf, layoutTree, lineTo, neighbour, rowText, tipsOf, withAgents } from "../../src/history/tree.js";

const raw = (name) => readFileSync(new URL(`../fixtures/history/${name}`, import.meta.url), "utf8");
const cases = (name) => JSON.parse(raw(name)).cases;
const state = (source, params = {}, files = {}) => ({ path: "cup.aitna", source, files, params });
const SOURCE = "cup = shape {\n  param bulge: ratio in 0..1 = 0.6\n  part body = ball(bulge)\n}\n";
const fresh = async (options) => {
  const history = createHistory(memoryStore(), options);
  return { history, handle: await history.open("cup.aitna") };
};

for (const { name, before, after, kind, label } of cases("changes.json"))
  test(`label: ${name}`, () => assert.equal(labelFor(before, after, kind), label));

test("tree: an agent at work has a card below its last version, and one that made nothing below its start", () => {
  const list = [{ id: "a", parents: [], at: 1, by: "human" }, { id: "b", parents: ["a"], at: 5, by: "agent", turn: "t" }];
  const agents = [{ id: "t", base: "a", tip: "b", turn: "t", at: 2, state: "working" },
    { id: "u", base: "a", tip: null, turn: "u", at: 3, state: "failed" }, { id: "v", base: "a", tip: "b", turn: "v", at: 4, state: "done" }];
  const { items } = layoutTree(withAgents(list, agents));
  assert.deepEqual(items.map((i) => [i.id, i.kind, i.row, i.column, i.parent]), [["a", "checkpoint", 0, 0, null],
    ["row:b", "row", 1, 0, "a"], ["agent:t", "checkpoint", 2, 0, "row:b"], ["agent:u", "checkpoint", 1, 1, "a"]],
    "the agent that started first is on the left");
});

test("tree: the versions side by side are the newest ends of the branches, without the archived ones", () => {
  const list = [{ id: "a", parents: [], at: 1 }, ...["b", "c", "d", "e", "f"].map((id, i) => ({ id, parents: ["a"], at: 9 - i })),
    { id: "g", parents: ["f"], at: 10, archived: true }];
  assert.deepEqual(ideasOf(list), ["e", "d", "c", "b"]);
  assert.deepEqual(ideasOf(list, 9)[0], "f", "its only child is archived, so it is an end");
  assert.deepEqual(ideasOf(list.slice(0, 1)), ["a"]);
});

for (const { name, versions, options, items } of cases("tree.json"))
  test(`tree: ${name}`, () => assert.deepEqual(layoutTree(versions, options).items, items));

test("the text of a row", () => {
  for (const { by, text } of JSON.parse(raw("tree.json")).rows) assert.equal(rowText(by.map((who) => ({ by: who }))), text);
});

test("the name of a checkpoint is the start of the request, cut at a word", () => {
  assert.equal(shortText("add  a\nhandle"), "add a handle");
  const long = shortText("Make the bowl of the cup much rounder, and then add a handle that a big hand can hold");
  assert.equal(long, "Make the bowl of the cup much rounder, and then add a…");
  assert.equal(shortText("x".repeat(90)).length, 60);
});

for (const { name, events, versions, checkpoints = [] } of cases("recorder.json")) {
  test(`recorder: ${name}`, () => {
    let now = 0;
    const timers = new Set();
    const made = [], points = [];
    let ticket = null;
    const recorder = createRecorder({
      commit: (value, { kind, by, turn }) => { made.push([value, kind, by, ...(turn ? [turn] : [])]); return value; },
      checkpoint: (states, { turn }) => points.push([turn, ...states]),
      later: (fn, ms) => { const timer = { at: now + ms, fn }; timers.add(timer); return timer; },
      cancel: (timer) => timers.delete(timer),
    });
    for (const event of events) {
      if (event.do === "wait") {
        now += event.ms;
        for (const timer of [...timers]) if (timer.at <= now) { timers.delete(timer); timer.fn(); }
      } else if (event.do === "touch") recorder.touch(event.kind, event.key, event.by);
      else if (event.do === "ticket") ticket = recorder.ticket();
      else if (event.do === "ask") recorder.ask({ turn: event.turn }, { idle: event.idle });
      else if (event.do === "compiled") recorder.compiled(event.late ? ticket : recorder.ticket(), event.state);
      else if (event.do === "hold") recorder.hold(event.on);
      else if (event.do === "begin") recorder.begin(event.kind);
      else recorder[event.do]();
    }
    assert.deepEqual(made, versions);
    assert.deepEqual(points, checkpoints);
  });
}

test("a line diff shows the changed lines with their neighbours", () => {
  assert.deepEqual(lineDiff("a\nb\nc\nd\ne\nf", "a\nb\nc\nX\ne\nf", 1), [
    { op: "…", count: 2 }, { op: " ", text: "c" }, { op: "-", text: "d" }, { op: "+", text: "X" },
    { op: " ", text: "e" }, { op: "…", count: 1 }]);
  assert.deepEqual(lineDiff("a", "a"), [{ op: "…", count: 1 }]);
});

test("A to B, back to A, then C: both branches stay after a new start", async () => {
  const store = memoryStore();
  const history = createHistory(store);
  const cup = await history.open("cup.aitna");
  const a = await history.record(cup, state(SOURCE));
  const b = await history.record(cup, state(SOURCE, { bulge: 0.8 }), { kind: "slider" });
  await history.go(cup, a.id);
  const c = await history.record(cup, state(SOURCE.replace("ball", "cube"), {}, { "lid.aitna": "lid" }));
  assert.deepEqual([b.parents, c.parents], [[a.id], [a.id]]);

  const again = createHistory(store);
  const back = await again.open("cup.aitna");
  assert.equal(back.current, c.id);
  assert.deepEqual(tipsOf(back.versions.values()).sort(), [b.id, c.id].sort());
  assert.deepEqual(lineTo(back.versions.values(), c.id), [a.id, c.id]);
  assert.deepEqual(await again.state(back, b.id), state(SOURCE, { bulge: 0.8 }));
  assert.deepEqual(await again.state(back, c.id), state(SOURCE.replace("ball", "cube"), {}, { "lid.aitna": "lid" }));
  const texts = await store.tx(["texts"], false, (t) => t.texts.all());
  assert.equal(texts.length, 3, "a text that two versions share is stored once");
});

test("the same state makes no version; the same state on another branch does", async () => {
  const { history, handle } = await fresh();
  const a = await history.record(handle, state(SOURCE));
  assert.equal(await history.record(handle, state(SOURCE)), null);
  await history.record(handle, state(SOURCE, { bulge: 0.8 }));
  const twin = await history.record(handle, state(SOURCE), { kind: "reset" });
  assert.notEqual(twin.id, a.id);
  assert.equal(handle.versions.size, 3);
});

test("a version under a given parent leaves the current one alone", async () => {
  const { history, handle } = await fresh();
  const a = await history.record(handle, state(SOURCE));
  const b = await history.record(handle, state(SOURCE, { bulge: 0.7 }));
  const c = await history.record(handle, state(SOURCE, { bulge: 0.9 }), { kind: "agent", by: "agent" },
    { parent: a.id, move: false });
  assert.deepEqual([c.parents, c.by, handle.current], [[a.id], "agent", b.id]);
});

test("the hand-back of a request makes one named checkpoint, and it stays after a new start", async () => {
  const store = memoryStore();
  const history = createHistory(store);
  const handle = await history.open("cup.aitna");
  const act = { kind: "agent", by: "agent", turn: "r1" };
  const first = await history.record(handle, state(SOURCE));
  const a = await history.record(handle, state(SOURCE, { bulge: 0.7 }), act);
  const b = await history.record(handle, state(SOURCE.replace("ball", "cube"), { bulge: 0.9 }), act);
  const request = "Make the cup rounder than it is, and use a cube for the body, please";
  await history.handBack(handle, [a.id, b.id], { request });
  const c = await history.record(handle, state(SOURCE, { bulge: 0.1 }), act);
  await history.handBack(handle, [c.id]);                       // an outside agent gives no text
  const d = await history.record(handle, state(SOURCE, { bulge: 0.2 }), act);
  await history.mark(handle, d.id, { name: "mine" });
  await history.handBack(handle, [d.id], { request });

  const again = await createHistory(store).open("cup.aitna");
  const show = (v) => [v.checkpoint, v.name, v.request, v.turn];
  assert.deepEqual([first, a, b, c, d].map((v) => show(again.versions.get(v.id))), [
    [true, "", "", undefined], [false, "", "", "r1"],
    [true, "Make the cup rounder than it is, and use a cube for the…", request, "r1"],
    [true, again.versions.get(c.id).label, "", "r1"], [true, "mine", request, "r1"]]);
  assert.equal(again.versions.size, 5);
});

test("two tabs that start one design make one tree", async () => {
  const store = memoryStore();
  const [one, two] = [createHistory(store), createHistory(store)];
  const [x, y] = [await one.open("cup.aitna"), await two.open("cup.aitna")];
  const a = await one.record(x, state(SOURCE));
  const b = await two.record(y, state(SOURCE, { bulge: 0.8 }));
  assert.equal(x.id, y.id);
  assert.deepEqual(y.versions.get(b.id).parents, [a.id]);
  assert.equal(y.versions.size, 2);
});

test("a refused write stores nothing, says so, and the next one stores both", async () => {
  const store = memoryStore();
  let refuse = true;
  const real = store.tx;
  store.tx = (names, write, body) => real(names, write, async (t) => {
    const answer = await body(t);
    if (refuse && write && names.includes("versions")) throw new StoreError("no space", true);
    return answer;
  });
  const history = createHistory(store);
  const handle = await history.open("cup.aitna");
  await history.record(handle, state(SOURCE));
  assert.equal(handle.problem, "full");
  assert.deepEqual(await real(["texts"], false, (t) => t.texts.all()), []);
  assert.equal((await history.state(handle, handle.current)).source, SOURCE, "this tab still has it");
  refuse = false;
  await history.record(handle, state(SOURCE, { bulge: 0.8 }));
  assert.equal(handle.problem, "");
  assert.equal((await createHistory(store).open("cup.aitna")).versions.size, 2);
});

test("a history file goes in and comes out with its unknown fields", async () => {
  const file = readHistory(raw("file-v1.aitna-history"));
  assert.equal(file.ok, true, file.error);
  const { history } = await fresh();
  const first = await history.read(raw("file-v1.aitna-history"), "mug.aitna");
  assert.match(first.source, /part handle/);
  const mug = await history.open("mug.aitna");
  assert.deepEqual([mug.current, mug.versions.get("v2").star, mug.versions.get("v2").name], ["v3", true, "the round one"]);
  assert.equal((await history.unfinished(mug, "v2")).params.bulge, 0.9);

  const out = JSON.parse(await history.write(mug, "cup.aitna"));
  const was = JSON.parse(raw("file-v1.aitna-history"));
  assert.deepEqual(out.studio, was.studio);
  assert.equal(out.versions[1].score, 7);
  const whole = (f) => f.versions.map((v) => ({ star: false, name: "", archived: false, checkpoint: false, request: "", ...v, source: f.texts[v.source] }));
  assert.deepEqual(whole(out), whole(was));
  assert.deepEqual([out.format, out.version, out.name, out.current], ["aitna-history", 1, "cup.aitna", "v3"]);
});

for (const { name, file, error } of cases("refused.json")) {
  test(`a history file is refused: ${name}`, async () => {
    const { history } = await fresh();
    await assert.rejects(() => history.read(JSON.stringify(file), "x.aitna"), new RegExp(error));
    assert.equal((await history.open("x.aitna")).versions.size, 0);
  });
}

test("deleting a design keeps the texts of the others", async () => {
  const { history, handle } = await fresh();
  await history.record(handle, state(SOURCE));
  const other = await history.open("other.aitna");
  await history.record(other, { ...state(SOURCE), path: "other.aitna" });
  await history.record(other, { ...state("x"), path: "other.aitna" });
  await history.remove("other.aitna");
  assert.equal((await history.open("other.aitna")).versions.size, 0);
  assert.equal((await history.store.tx(["texts"], false, (t) => t.texts.all())).length, 1);
});

test("the picture cache has a limit, and the versions stay", async () => {
  let clock = 1000;
  const { history, handle } = await fresh({ now: () => clock++, pictureBytes: 250 });
  const ids = [];
  for (let i = 0; i < 4; i++) {
    ids.push((await history.record(handle, state(SOURCE, { bulge: i / 10 }))).id);
    await history.putPicture(handle, ids[i], { size: 100 });
  }
  assert.deepEqual([...await history.pictureIds(handle)].sort(), ids.slice(2).sort());
  assert.equal(handle.versions.size, 4);
});

test("300 versions: a new one and the tree stay fast", async () => {
  const { history, handle } = await fresh();
  const big = SOURCE + "# filler\n".repeat(1500);
  for (let i = 0; i < 300; i++) {
    if (i && i % 25 === 0) await history.go(handle, [...handle.versions.keys()][i >> 1]);
    await history.record(handle, state(`${big}# ${i}`));
  }
  const start = performance.now();
  await history.record(handle, state(`${big}# last`));
  const layout = layoutTree(handle.versions.values());
  assert.ok(performance.now() - start < 100, `${performance.now() - start} ms`);
  assert.ok(neighbour(layout, layout.items[0].id, "ArrowDown"));
  const places = new Set(layout.items.map((i) => `${i.row}/${i.column}`));
  assert.equal(places.size, layout.items.length, "two cards share a place");
});
