import assert from "node:assert/strict";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { missedPill } from "../../src/review-pill.js";
import { progressText, reviewWithin, stoppedRows } from "../../src/review-rows.js";

const row = (code, reason = "unfinished") => ({ code, reason, msg: "the review did not get to this check" });
const FIRST = { advisories: [{ code: "W-FLOAT", parts: ["cap"] }], not_run: [row("W-OVERLAP"), row("W-CLASH")] };
const REST = { advisories: [{ code: "W-FLOAT", parts: ["cap"] }], not_run: [row("W-FRAME-JUMP"), row("W-CLASH")] };
const ALL = { advisories: [{ code: "W-CLASH", parts: ["a", "b"] }], not_run: [] };

test("the pill says how far a review is", () => {
  assert.equal(progressText(null), "review running…");
  assert.equal(progressText(FIRST), "first checks done, review running…");
  assert.equal(progressText(REST), "checks done, motion check running…");
});

test("a review that stops keeps its rows, and each check that is left says why", () => {
  const rows = stoppedRows({ ...REST, not_run: [row("W-CLASH"), row("W-OVERLAP", "tier")] }, "stopped by hand");
  assert.deepEqual(rows.advisories, REST.advisories);
  assert.deepEqual(rows.not_run.map((n) => n.msg), ["the review did not get to this check: stopped by hand",
    "the review did not get to this check"]);
  assert.equal(missedPill(rows.not_run).text, "⚠ 1 check incomplete");
});

test("a review in time is the whole answer", async () => {
  const ask = async (onRows) => { onRows(FIRST); await wait(5); return { ok: true, value: ALL }; };
  assert.deepEqual(await reviewWithin(ask, 500), { ok: true, value: ALL });
});

test("a long review answers with the newest rows, and waits for the first ones", async () => {
  const long = (first) => async (onRows) => { await wait(first); onRows(FIRST); onRows(REST); return new Promise(() => {}); };
  for (const first of [1, 40]) {
    const { ok, value } = await reviewWithin(long(first), 20);
    assert.equal(ok, true);
    assert.deepEqual(value.advisories, REST.advisories);
    assert.deepEqual(value.not_run.map((n) => n.code), ["W-FRAME-JUMP", "W-CLASH"]);
    assert.match(value.not_run[0].msg, /the review was stopped after 0\.02 s/);
  }
});

test("a review that fails keeps the rows it has, and else fails", async () => {
  const no = { ok: false, error: "the build passed the time limit" };
  const { ok, value } = await reviewWithin(async (onRows) => { onRows(REST); return no; }, 500);
  assert.equal(ok, true);
  assert.match(value.not_run[0].msg, /time limit/);
  assert.deepEqual(await reviewWithin(async () => no, 500), no);
});
