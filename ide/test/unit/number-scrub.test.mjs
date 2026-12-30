import assert from "node:assert/strict";
import { test } from "node:test";
import { scrubbed } from "../../src/number-scrub.js";

test("one step of a drag is one unit of the last digit in the text", () => {
  assert.equal(scrubbed("0.25", 3), "0.28");
  assert.equal(scrubbed("0.25", 3, true), "0.253");
  assert.equal(scrubbed("40", -2), "38");
  assert.equal(scrubbed("-0.1", 1), "0");
  assert.equal(scrubbed("1e-05", 2), "0.00003");
  assert.equal(scrubbed("1.5E-3", -1), "0.0014");
  assert.equal(scrubbed("1e5", 2), "300000");
  assert.equal(scrubbed("1e5", 1, true), "110000");
  assert.equal(scrubbed("1e-300", 4), "5e-300");
});
