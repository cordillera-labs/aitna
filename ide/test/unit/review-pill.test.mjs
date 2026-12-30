import assert from "node:assert/strict";
import { test } from "node:test";
import { missedPill } from "../../src/review-pill.js";

const clash = { code: "W-CLASH", reason: "tier", msg: "1 joint or param can move (lift)" };
const overlap = { code: "W-OVERLAP", reason: "tier", msg: "2 pairs meet" };
const error = { code: "W-CLASH", reason: "error", msg: "a pose does not compile" };

test("a check that the level does not do is no fault", () => {
  assert.deepEqual(missedPill([clash]), { className: "pill", text: "joints not tested at this level",
    title: "W-CLASH (tier): 1 joint or param can move (lift)" });
  assert.equal(missedPill([overlap]).text, "overlaps not measured at this level");
  const both = missedPill([clash, overlap]);
  assert.deepEqual([both.className, both.text], ["pill", "2 checks not done at this level"]);
});

test("a check with no answer keeps the warning, and the count is of those alone", () => {
  const pill = missedPill([clash, error]);
  assert.deepEqual([pill.className, pill.text], ["pill warn", "⚠ 1 check incomplete"]);
  assert.match(pill.title, /^W-CLASH \(error\).*\n\nW-CLASH \(tier\)/);
});
