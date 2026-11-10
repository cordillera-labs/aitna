import assert from "node:assert/strict";
import { test } from "node:test";
import { describeVariant } from "../../src/variants.js";

test("choice sets retain identity even with exactly two values", () => {
  const two = describeVariant("size", {
    kind: "count", domain: [12, 20], choice_labels: ["small", "large"], default: 12,
  });
  assert.equal(two.type, "choice");
  assert.deepEqual(two.options, [
    { value: 12, label: "small" }, { value: 20, label: "large" },
  ]);
  const anonymous = describeVariant("teeth", {
    kind: "count", domain: [12, 16, 20],
    choice_labels: [null, null, null], default: 16,
  });
  assert.equal(anonymous.type, "choice");
  assert.deepEqual(anonymous.options.map((o) => o.label), ["12", "16", "20"]);
});

test("count ranges snap to integer bounds, unlike continuous dimensions", () => {
  const count = describeVariant("rib_count", {
    kind: "count", domain: [1.2, 6.9], default: 4,
  });
  assert.equal(count.type, "integer-range");
  assert.equal(count.min, 2);
  assert.equal(count.max, 6);
  assert.equal(count.value, 4);
  const distance = describeVariant("column_height", {
    kind: "distance", domain: [0.9, 1.7], default: 1.35,
  }, { column_height: 1.5 });
  assert.equal(distance.type, "range");
  assert.equal(distance.value, 1.5);
  assert.equal(distance.defaultValue, 1.35);
  assert.equal(distance.hasOverride, true);
});

test("unbounded parameters use numeric fields without invented ranges", () => {
  const unbounded = describeVariant("radius", { kind: "distance", default: 1 });
  assert.equal(unbounded.type, "number");
  assert.equal(unbounded.min, null);
  assert.equal(unbounded.max, null);
  const invalidCount = describeVariant("count", {
    kind: "count", domain: [0.1, 0.9], default: 0.5,
  });
  assert.match(invalidCount.error, /No integer values/);
});
