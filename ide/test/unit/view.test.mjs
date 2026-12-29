import assert from "node:assert/strict";
import test from "node:test";
import { Orbit } from "../../src/view/orbit.js";
import { panelParams, valueText } from "../../src/view/panel.js";

test("the panel leaves the clocks out and keeps the order of the source", () => {
  const asset = { channels: [{ name: "clock" }], params: { a: {}, b: {}, clock: {} } };
  const source = "part = shape {\n  param a: count = 1\n}\nmain = shape {\n  param b: count = 1\n"
    + "  param clock: angle = 0\n  param a: count = 1\n}";
  assert.deepEqual(panelParams(asset, source).map(([name]) => name), ["b", "a"]);
});

test("a value shows the digits that its range needs", () => {
  assert.equal(valueText("angle", Math.PI / 2), "90°");
  assert.equal(valueText("count", 7), "7");
  assert.equal(valueText("ratio", 0.00352, 1), "0.00");
  assert.equal(valueText("distance", 0.0034, 0.003), "0.00340");
});

test("the camera stays above the ground and inside the zoom limits, and reset restores it", () => {
  const orbit = new Orbit(0.5, 1);
  orbit.turn(100, -1000);
  orbit.zoomBy(1000);
  assert.ok(orbit.polar <= 1.62 && orbit.zoom <= 5);
  orbit.reset();
  assert.deepEqual([orbit.azimuth, orbit.polar, orbit.zoom], [0.5, 1, 1]);
});

test("a released turn runs out", () => {
  const orbit = new Orbit(0, 1);
  orbit.speed = 2;
  let steps = 0;
  while (orbit.step(1 / 60)) steps++;
  assert.ok(steps > 10 && steps < 120 && orbit.speed === 0);
});
