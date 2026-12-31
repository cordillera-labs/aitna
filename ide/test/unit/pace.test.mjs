import test from "node:test";
import assert from "node:assert/strict";
import { Pace, STEPS } from "../../shared/pace.js";

// `cost(scale)` gives the seconds of a frame on some machine.
function run(pace, cost, frames) { for (let i = 0; i < frames; i++) pace.frame(cost(pace.scale)); return pace.scale; }

test("a fast machine keeps all pixels, also with single long frames", () => {
  const pace = new Pace();
  for (let i = 0; i < 2000; i++) pace.frame(i % 20 ? 1 / 60 : 0.4);
  assert.equal(pace.scale, 1);
});

test("a machine that is slow for its pixels gets fewer, and it stays there", () => {
  const pace = new Pace();
  const cost = (s) => 0.045 * s * s;
  run(pace, cost, 200);
  assert.equal(pace.scale, STEPS[1]);
  const seen = new Set();
  for (let i = 0; i < 5000; i++) { pace.frame(cost(pace.scale)); seen.add(pace.scale); }
  assert.deepEqual([...seen], [STEPS[1]]);
});

test("a step that does not help goes back, and no other step follows", () => {
  const pace = new Pace();
  assert.equal(run(pace, () => 1 / 30, 5000), 1);
  assert.equal(pace.stuck, true);
});

test("more pixels are tried one time only when they are too slow", () => {
  const pace = new Pace();
  const cost = (s) => (s === 1 ? 0.04 : 0.016);
  run(pace, cost, 48);
  let changes = 0, was = pace.scale;
  for (let i = 0; i < 20000; i++) { pace.frame(cost(pace.scale)); if (pace.scale !== was) { changes++; was = pace.scale; } }
  assert.equal(pace.scale, STEPS[1]);
  assert.equal(changes, 2);
});

test("the pixels come back when the machine is fast again, and with another model", () => {
  const pace = new Pace();
  run(pace, (s) => 0.05 * s, 100);
  assert.ok(pace.scale < 1);
  assert.equal(run(pace, () => 1 / 60, 1000), 1);
  run(pace, (s) => 0.05 * s, 100);
  pace.reset();
  assert.equal(pace.scale, 1);
});

test("a very slow machine gets fewer pixels after a few frames", () => {
  const pace = new Pace();
  run(pace, (s) => 0.5 * s * s, 5);
  assert.equal(pace.scale, STEPS[1]);
});
