import assert from "node:assert/strict";
import { test } from "node:test";
import { jointWorlds } from "../../shared/pose.mjs";

// An IR 6.0 joint carries its EXACT pivot / axis / rest in `x` (ruling Q16)
// beside their lowering. The pose port reads the lowering, so a 6.0 joint
// poses exactly as the same joint without the record.
const base = {
  id: "ride", kind: "slide", parent: null,
  pivot: [0.25, 0, 0], axis: [0.3, 0, 0], rest: 0.09,
};
const exact = {
  ...base,
  x: {
    pivot: [["rat", "1/4"], ["rat", "0"], ["rat", "0"]],
    axis: [["rat", "3/10"], ["rat", "0"], ["rat", "0"]],
    rest: ["rat", "9/100"],
  },
};

test("a 6.0 joint with an exact record poses as its lowering", () => {
  for (const dof of [undefined, 0, 0.5, -1.25]) {
    const dofs = dof === undefined ? {} : { ride: dof };
    const a = jointWorlds([base], dofs).get("ride");
    const b = jointWorlds([exact], dofs).get("ride");
    assert.deepEqual(b, a, `dof ${dof}`);
  }
});
