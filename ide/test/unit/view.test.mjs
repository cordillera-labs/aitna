import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import test from "node:test";
import { Orbit } from "../../src/view/orbit.js";
import * as THREE from "three";
import { ChangedParts, changedParts, glowAt, shapesOf } from "../../shared/changed-parts.js";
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

test("only a part with another geometry counts as changed", () => {
  const mesh = (geometry) => ({ geometry });
  const a = {}, b = {}, c = {};
  const before = shapesOf(new Map([["top", [mesh(a)]], ["leg", [mesh(b), mesh(c)]]]));
  assert.deepEqual(changedParts(before, new Map([["top", [mesh(a)]], ["leg", [mesh(b), mesh({})]]])), ["leg"]);
  assert.deepEqual(changedParts(before, new Map([["top", [mesh(a)]], ["leg", [mesh(b)]], ["new", [mesh(a)]]])), ["leg", "new"]);
});

const parts = (...names) => new Map(names.map((name) => [name, [new THREE.Mesh(new THREE.BufferGeometry())]]));

test("a glow flashes two times and always ends", () => {
  const at = Array.from({ length: 200 }, (_, i) => glowAt(i / 100));
  const peaks = at.filter((v, i) => v === 1 && at[i + 1] < 1).length;
  assert.deepEqual([peaks, at.at(-1), Math.max(...at)], [2, 0, 1]);
  assert.ok(at.every((v, i) => !i || glowAt(i / 100, true) <= glowAt((i - 1) / 100, true)), "the calm glow flashes");
  const scene = new THREE.Scene();
  const glow = new ChangedParts(scene);
  for (const frame of [1 / 60, 0.05, 2]) {                 // the last one is a frame of a slow machine
    glow.show(["a"], parts("a", "b"));
    let seconds = 0, frames = 0;
    // a new build of the same model each few frames holds nothing and cuts nothing
    while (glow.step(frame)) { seconds += Math.min(0.1, frame); if (++frames % 5 === 0) glow.follow(parts("a", "b")); }
    assert.ok(Math.abs(seconds - 1.8) < 0.11, `${frame}: ${seconds}`);
    assert.equal(scene.children.length, 0);
  }
});

test("a glow stands where its part stands, in each frame", () => {
  const scene = new THREE.Scene();
  const glow = new ChangedParts(scene);
  const model = parts("drawer");
  const [mesh] = model.get("drawer");
  glow.show(["drawer"], model);
  for (const x of [1, 2]) {
    mesh.matrixWorld.makeTranslation(x, 0, 0);
    glow.step(0.016);
    assert.equal(scene.children[0].matrixWorld.elements[12], x);
  }
  const next = parts("drawer");
  next.get("drawer")[0].matrixWorld.makeTranslation(3, 0, 0);
  glow.follow(next);
  assert.deepEqual([scene.children.length, scene.children[0].matrixWorld.elements[12]], [1, 3]);
});

test("the shared files need nothing of the editor or of the viewer", () => {
  const dir = new URL("../../shared/", import.meta.url);
  const files = readdirSync(dir, { recursive: true }).filter((f) => /\.m?js$/.test(f));
  assert.ok(files.some((f) => f.startsWith("shaders/")));
  for (const file of files)
    for (const [, from] of readFileSync(new URL(file, dir), "utf8").matchAll(/^(?:import|export)[^;]*?from "([^"]+)"/gm)) {
      const inside = from.startsWith(".") && new URL(from, new URL(file, dir)).href.startsWith(dir.href);
      assert.ok(from === "three" || from.startsWith("three/") || inside, `${file} imports ${from}`);
    }
});

test("the viewer takes nothing of the editor", () => {
  const dir = new URL("../../src/view/", import.meta.url);
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".js")))
    for (const [, from] of readFileSync(new URL(file, dir), "utf8").matchAll(/(?:from |import\()"([^"]+)"/g))
      assert.ok(!from.startsWith(".") || /^(\.\/|\.\.\/\.\.\/shared\/|\.\.\/wasm-viewer\/)/.test(from), `${file} imports ${from}`);
});
