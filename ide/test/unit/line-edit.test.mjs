import assert from "node:assert/strict";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { poseAt, rigOf } from "../../shared/clip.js";
import { createLineEdit } from "../../src/history/line-edit.js";

function line({ ms = 0, refuse = () => false } = {}) {
  const built = [], made = [];
  const timers = new Set();
  const edit = createLineEdit({
    state: { source: "s", files: {}, params: { a: 1 } },
    build: async ({ params }) => { await wait(ms); built.push(params); return !refuse(params); },
    commit: async ({ params }, { kind, by }) => { await wait(2); made.push([params, kind, by]); },
    later: (fn) => { timers.add(fn); return fn; }, cancel: (fn) => timers.delete(fn),
  });
  return { edit, built, made, rest: () => { for (const fn of [...timers]) { timers.delete(fn); fn(); } } };
}

test("a drag is one small edit, and the states between two builds are skipped", async () => {
  const { edit, built, made, rest } = line({ ms: 5 });
  edit.hold(true);
  for (const a of [2, 3, undefined, 5]) edit.change("a", a);
  await wait(30);
  assert.deepEqual(built, [{ a: 2 }, { a: 5 }]);
  rest();
  assert.equal(made.length, 0, "the pointer is down");
  edit.hold(false);
  rest();
  await edit.settle();
  assert.deepEqual(made, [[{ a: 5 }, "slider", "human"]]);
});

test("`settle` waits for the build and makes the version at once", async () => {
  const { edit, made } = line({ ms: 5 });
  edit.change("a", 2);
  edit.change("b", 7);
  await edit.settle();
  assert.deepEqual(made.at(-1)[0], { a: 2, b: 7 });
  edit.change("a", undefined, "reset");
  await edit.settle();
  assert.deepEqual(made.at(-1), [{ b: 7 }, "reset", "human"]);
});

test("values that do not build make no version, and the last good ones do", async () => {
  const { edit, made } = line({ refuse: ({ a }) => a > 5 });
  edit.change("a", 4);
  await wait(5);
  edit.change("a", 9);
  await edit.settle();
  assert.deepEqual(made, [[{ a: 4 }, "slider", "human"]]);
  assert.equal(edit.params.a, 9);
});

test("two models with one clock are at the same phase, and each starts at the value of its source", () => {
  const asset = (rest) => ({ params: { turn: { kind: "angle", default: rest } }, channels: [{ name: "turn", domain: [0, 2], mode: "loop", period: 2 }],
    joints: [{ id: "hinge", dof: "turn", kind: "hinge", axis: [0, 0, 1], pivot: [0, 0, 0], rest, parent: null }],
    parts: [{ id: "arm::a", owner: "hinge" }, { id: "base", owner: null }] });
  const angle = (rig, t) => { const m = poseAt(rig, t).get("arm__a"); return Math.atan2(m[4], m[0]); };
  const [a, b] = [rigOf(asset(0), null), rigOf(asset(1), null)];
  assert.equal(a.loop, 2);
  assert.ok(Math.abs(angle(a, 0)) < 1e-9 && Math.abs(angle(a, 1) - 1) < 1e-9 && Math.abs(angle(a, 2)) < 1e-9);
  assert.ok(Math.abs(angle(b, 0) - 1) < 1e-9);
  const param = (value) => ({ ...asset(0), joints: [{ ...asset(0).joints[0], id: "hinge", dof: "az", rest: value }] });
  const table = { channels: { turn: { values: [0, 2], joints: { hinge: [0, 2] } } } };
  assert.equal(angle(rigOf(param(1.5), table), 0.5), angle(rigOf(param(0), table), 0.5), "the value of a version does not move its phase");
  assert.equal(rigOf({ ...asset(0), joints: [] }, { channels: {}, parts: {} }), null, "a channel that changes a shape moves nothing here");
});
