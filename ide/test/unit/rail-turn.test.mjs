// A joint of a turned copy has `rail_turn` (AF-39). A pose that loses it is wrong.
import assert from "node:assert/strict";
import { test } from "node:test";
import { jointLocal } from "../../shared/pose.mjs";

const joint = {
  id: "ride", kind: "travel", parent: null, pivot: [0, 0, 0], axis: [0, 0, 1], rest: 0.5,
  path_pieces: [{ $: "Line", a: [0, 0, 0], b: [0, 0, 1] }],
};

test("a pose reads the turn of the rail", () => {
  const turned = { ...joint, rail_turn: [0, -1, 0, 1, 0, 0, 0, 0, 1] };
  assert.notDeepEqual(jointLocal(turned, 0.3), jointLocal(joint, 0.3));
});
