// A joint of a turned copy has `rail_turn` (AF-39). A pose that loses it is wrong.
import assert from "node:assert/strict";
import { test } from "node:test";
import { jointLocal } from "../../src/pose.mjs";
import { poseJoint, rigKey } from "../../src/view/pose-table.js";

const joint = {
  id: "ride", kind: "travel", parent: null, pivot: [0, 0, 0], axis: [0, 0, 1], rest: 0.5,
  path_pieces: [{ $: "Line", a: [0, 0, 0], b: [0, 0, 1] }],
};
const turned = { ...joint, rail_turn: [0, -1, 0, 1, 0, 0, 0, 0, 1] };

test("the fields that a pose reads include the turn of the rail", () => {
  assert.deepEqual(jointLocal(poseJoint(turned), 0.3), jointLocal(turned, 0.3));
  assert.notDeepEqual(jointLocal(turned, 0.3), jointLocal(joint, 0.3));
  assert.ok(!("rail_turn" in poseJoint(joint)));
});

test("a new turn of the rail needs a new rig", () => {
  const key = (j) => rigKey({ geo_hash: "h", asset: { joints: [j] } });
  assert.notEqual(key(turned), key(joint));
});
