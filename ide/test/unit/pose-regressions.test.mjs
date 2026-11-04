import assert from "node:assert/strict";
import { test } from "node:test";
import { trackDofs } from "../../src/pose.mjs";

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
