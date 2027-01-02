/** Where the drawer of a phone rests after a drag. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { restAt } from "../../src/phone/drawer.js";

test("the drawer stays where the finger leaves it, and a throw goes to the next step", () => {
  const heights = { closed: 73, half: 340, full: 700 };
  const rest = (height, speed = 0) => { const { state, height: at } = restAt(height, speed, heights); return [state, at]; };
  assert.deepEqual([rest(220), rest(480), rest(600)], [["half", 220], ["half", 480], ["half", 600]]);
  assert.deepEqual([rest(100), rest(660)], [["closed", 73], ["full", 700]], "near an end");
  assert.deepEqual([rest(120, 1), rest(400, 1), rest(700, 1)], [["half", 340], ["full", 700], ["full", 700]], "up");
  assert.deepEqual([rest(650, -1), rest(300, -1), rest(73, -1)], [["half", 340], ["closed", 73], ["closed", 73]], "down");
});
