import assert from "node:assert/strict";
import { test } from "node:test";
import { phaseOfValue, sweepValue, trackDofs } from "../../src/pose.mjs";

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
