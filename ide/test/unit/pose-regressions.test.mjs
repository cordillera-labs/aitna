import assert from "node:assert/strict";
import { test } from "node:test";
import { matmul, partMotion, phaseOfValue, quatAxisAngle, quatToMat4, sweepValue, trackDofs,
  translate } from "../../shared/pose.mjs";

test("rotational tracks cross the atan2 branch cut by the shortest arc", () => {
  const epsilon = 0.04;
  const track = {
    values: [0, 1],
    joints: {
      yaw: [Math.PI - epsilon, -Math.PI + epsilon],
      slide: [Math.PI - epsilon, -Math.PI + epsilon],
    },
  };

  const midpoint = trackDofs(track, 0.5, new Set(["yaw"]));

  assert.ok(Math.abs(Math.abs(midpoint.yaw) - Math.PI) < 1e-12,
    `yaw took the long arc through ${midpoint.yaw}`);
  assert.ok(Math.abs(midpoint.slide) < 1e-12,
    "non-rotational tracks must retain ordinary linear interpolation");
});

test("a channel can start at the value on screen", () => {
  const metas = [
    { kind: "angle", domain: [0, 2 * Math.PI], mode: "loop" },
    { kind: "angle", domain: [-1.05, 1.05], mode: "pingpong" },
    { kind: "ratio", domain: [0, 1], mode: "" },
    { kind: "distance", domain: [0.1, 0.5], mode: "once" },
    { kind: "angle", domain: null, mode: "" },
  ];
  for (const meta of metas) {
    const [lo, hi] = meta.domain || [0, 2 * Math.PI];
    for (const u of [0, 0.1, 0.5, 0.9, 1]) {
      const v = lo + (hi - lo) * u;
      const phase = phaseOfValue(meta, v);
      assert.ok(phase >= 0 && phase <= 1, `${JSON.stringify(meta)} at ${v}: phase ${phase}`);
      // the end of a loop is its start
      const want = u === 1 && sweepValue(meta, 1) === lo && sweepValue(meta, 0.5) !== hi ? lo : v;
      assert.ok(Math.abs(sweepValue(meta, phase) - want) < 1e-9,
        `${JSON.stringify(meta)} at ${v}: phase ${phase} gives ${sweepValue(meta, phase)}`);
    }
    // outside the domain: the nearer end
    assert.equal(sweepValue(meta, phaseOfValue(meta, lo - 1)), lo);
  }
});

test("a part with no joint scales about its pivot, along the axes of its node", () => {
  const q = quatAxisAngle([0, 0, 1], 0.7), pivot = [0.3, -0.2, 0.1];
  const table = { values: [0, 1], parts: { "a::b": {
    frame: [pivot, q], t: [pivot, pivot], q: [q, q], s: [[1, 1, 1], [1, 3, 1]] } } };
  const place = (m, p) => [0, 4, 8].map((r) => m[r] * p[0] + m[r + 1] * p[1] + m[r + 2] * p[2] + m[r + 3]);
  const near = (a, b) => a.forEach((x, i) => assert.ok(Math.abs(x - b[i]) < 1e-12, `${a} is not ${b}`));

  near(partMotion(table, 0).get("a::b"), [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
  const half = partMotion(table, 0.5).get("a::b");
  near(place(half, pivot), pivot);
  // one unit along the scaled axis becomes two
  const along = place(quatToMat4(q), [0, 1, 0]);
  near(place(half, pivot.map((x, i) => x + along[i])), pivot.map((x, i) => x + 2 * along[i]));
});

test("a part with no joint turns on the short arc between two samples", () => {
  const at = (a) => quatAxisAngle([0, 0, 1], a);
  const table = { values: [0, 2], parts: { p: {
    frame: [[0, 0, 0], at(0)], t: [[0, 0, 0], [1, 0, 0]], q: [at(0), at(1)], s: [[1, 1, 1], [1, 1, 1]] } } };
  const m = partMotion(table, 1).get("p"), want = matmul(translate([0.5, 0, 0]), quatToMat4(at(0.5)));
  m.forEach((x, i) => assert.ok(Math.abs(x - want[i]) < 1e-12));
});
