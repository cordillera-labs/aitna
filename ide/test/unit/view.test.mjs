import assert from "node:assert/strict";
import test from "node:test";
import { Orbit } from "../../src/view/orbit.js";
import { PoseTable } from "../../src/view/pose-table.js";
import { hueColour, isHue, panelParams, valueText } from "../../src/view/panel.js";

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

test("a pose table gives the exact joints at its places, and close ones between them", () => {
  const law = (v) => [{ id: "a", kind: "slide", rest: Math.sin(v) }, { id: "b", kind: "hinge", rest: Math.cos(v) }];
  const table = new PoseTable("x", { y: 2, x: 0.1 }, [-0.2, 0.2]);
  while (!table.complete) table.add(law(table.next().x));
  assert.deepEqual(table.next().y, 2);
  assert.ok(Math.abs(table.at(0.2)[0] - Math.sin(0.2)) < 1e-15);
  assert.ok(Math.abs(table.at(0.13)[1] - Math.cos(0.13)) < 1e-6);
  assert.equal(PoseTable.keyOf("x", { x: 1, y: 2 }), PoseTable.keyOf("x", { y: 2, x: 9 }));
});

test("a pose table takes the short way over the jump of atan2", () => {
  const table = new PoseTable("x", {}, [3, 3.4]);
  while (!table.complete) {
    const v = table.next().x;
    table.add([{ kind: "hinge", rest: Math.atan2(Math.sin(v), Math.cos(v)) }]);
  }
  assert.ok(Math.abs(table.at(3.27)[0] - 3.27) < 1e-9);
});

test("a ratio that is named a hue gets the colour strip", () => {
  assert.ok(isHue({ name: "paint_hue", kind: "ratio" }) && isHue({ name: "hue", kind: "ratio" }));
  assert.ok(!isHue({ name: "hue_shift", kind: "ratio" }) && !isHue({ name: "paint_hue", kind: "count" }));
  assert.equal(hueColour(0.5), "hsl(180 92% 50%)");
});
