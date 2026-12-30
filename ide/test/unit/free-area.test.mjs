import assert from "node:assert/strict";
import { test } from "node:test";
import { freeArea } from "../../src/view/free-area.js";

const TOOLS = { left: 370, top: 10, right: 404, bottom: 330 };

test("no cover gives the whole viewport", () => {
  assert.deepEqual(freeArea(400, 300, []), { left: 0, top: 0, right: 400, bottom: 300 });
});
test("a narrow viewport puts the model below the card and beside the tools", () => {
  const card = { left: 90, top: 44, right: 360, bottom: 200 };
  assert.deepEqual(freeArea(414, 700, [TOOLS, card], 1), { left: 0, top: 208, right: 362, bottom: 700 });
});
test("a wide viewport puts it beside the card when that shows it larger", () => {
  const card = { left: 700, top: 10, right: 968, bottom: 600 };
  assert.deepEqual(freeArea(1000, 640, [card], 1), { left: 0, top: 0, right: 692, bottom: 640 });
});
test("a viewport that is covered whole still has an answer", () => {
  assert.deepEqual(freeArea(100, 100, [{ left: 0, top: 0, right: 100, bottom: 100 }]), { left: 0, top: 0, right: 100, bottom: 100 });
});
