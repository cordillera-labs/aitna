/**
 * The build-update notice's pure logic (plan §8, "Cache invalidation and the
 * update notice", agent-plans/2026-08-08-static-serverless-ide.md): the
 * focus-check throttle, the build-id compare, and the dismiss-until-changed
 * rule. No DOM, no fetch — `src/main.js` wires this to the page.
 */
import assert from "node:assert/strict";
import { test } from "node:test";
import { shouldCheck, isStale, shouldNotify, CHECK_INTERVAL_MS } from "../../src/version-check.js";

test("shouldCheck: always true on the first check", () => {
  assert.equal(shouldCheck(null, Date.now()), true);
});

test("shouldCheck: false inside the throttle window", () => {
  const last = 1_000_000;
  assert.equal(shouldCheck(last, last + CHECK_INTERVAL_MS - 1), false);
});

test("shouldCheck: true once the throttle window elapses", () => {
  const last = 1_000_000;
  assert.equal(shouldCheck(last, last + CHECK_INTERVAL_MS), true);
  assert.equal(shouldCheck(last, last + CHECK_INTERVAL_MS + 1), true);
});

test("shouldCheck: honors a custom interval", () => {
  assert.equal(shouldCheck(0, 500, 1000), false);
  assert.equal(shouldCheck(0, 1000, 1000), true);
});

test("isStale: true when the remote build id differs", () => {
  assert.equal(isStale("abc123", "def456"), true);
});

test("isStale: false when the ids agree", () => {
  assert.equal(isStale("abc123", "abc123"), false);
});

test("isStale: false on a missing or malformed remote id — fail silently, never nag", () => {
  assert.equal(isStale("abc123", undefined), false);
  assert.equal(isStale("abc123", null), false);
  assert.equal(isStale("abc123", ""), false);
  assert.equal(isStale("abc123", 42), false);
});

test("shouldNotify: true the first time a build id is seen", () => {
  assert.equal(shouldNotify(null, "def456"), true);
});

test("shouldNotify: false once THAT build id was dismissed", () => {
  assert.equal(shouldNotify("def456", "def456"), false);
});

test("shouldNotify: true again once a NEWER build id shows up", () => {
  // Dismissing the notice for build B must not suppress a later notice for
  // build C — the visitor should hear about C even though B is stale news.
  assert.equal(shouldNotify("def456", "ghi789"), true);
});
