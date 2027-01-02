import assert from "node:assert/strict";
import { test } from "node:test";
import {
  canRandomizeVariant, describeVariant, hueColour, isHue, pendingVariantValues, sampleVariant,
} from "../../src/variants.js";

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

test("an index is a whole number too", () => {
  const v = describeVariant("pattern_no", { kind: "index", domain: [0, 50], default: 4 });
  assert.equal(v.type, "integer-range");
  for (const r of [0, 0.123, 0.999]) assert.ok(Number.isInteger(sampleVariant(v, () => r)));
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


test("randomization samples discrete choices, including exactly two options", () => {
  const two = describeVariant("gear", {
    kind: "count", domain: [12, 20], choice_labels: ["small", "large"], default: 12,
  });
  assert.equal(canRandomizeVariant(two), true);
  assert.equal(sampleVariant(two, () => 0), 12);
  assert.equal(sampleVariant(two, () => 0.49999), 12);
  assert.equal(sampleVariant(two, () => 0.5), 20);
  assert.equal(sampleVariant(two, () => 1), 20);
  const three = describeVariant("teeth", {
    kind: "count", domain: [12, 16, 20],
    choice_labels: [null, null, null], default: 16,
  });
  assert.equal(sampleVariant(three, () => 0.333333), 12);
  assert.equal(sampleVariant(three, () => 0.5), 16);
  assert.equal(sampleVariant(three, () => 0.999999), 20);
});

test("integer ranges sample inclusive endpoints; continuous ranges stay continuous", () => {
  const count = describeVariant("teeth", {
    kind: "count", domain: [3, 6], default: 4,
  });
  assert.equal(sampleVariant(count, () => 0), 3);
  assert.equal(sampleVariant(count, () => 0.25), 4);
  assert.equal(sampleVariant(count, () => 0.5), 5);
  assert.equal(sampleVariant(count, () => 0.999999), 6);
  const distance = describeVariant("height", {
    kind: "distance", domain: [0.9, 1.7], default: 1.35,
  });
  assert.ok(Math.abs(sampleVariant(distance, () => 0.5) - 1.3) < 1e-10);
  assert.equal(sampleVariant(distance, () => 0), 0.9);
});

test("randomization leaves unbounded and non-varying parameters alone", () => {
  for (const meta of [
    { kind: "distance", default: 1 },
    { kind: "count", domain: [4, 4], default: 4 },
    { kind: "count", domain: [4, 4], choice_labels: [null], default: 4 },
    { kind: "distance", domain: [5, 2], default: 4 },
  ]) {
    const variant = describeVariant("value", meta);
    assert.equal(canRandomizeVariant(variant), false);
    assert.equal(sampleVariant(variant, () => { throw Error("RNG must not be called"); }), null);
  }
});

test("pending previews include only values differing from authored defaults, even when locked", () => {
  const params = {
    teeth: {kind: "count", domain: [12, 16, 20], choice_labels: [null, null, null], default: 16},
    height: {kind: "distance", domain: [1, 2], default: 1.5},
    rim: {kind: "distance", domain: [0, 1], default: 0.5},
  };
  assert.deepEqual(pendingVariantValues(params, {}), {});
  assert.deepEqual(pendingVariantValues(params,
    {teeth: 16, height: 1.75, rim: 0.5, unknown: 123}), {height: 1.75});
  assert.deepEqual(pendingVariantValues(params,
    {teeth: 20, height: 1.75}), {teeth: 20, height: 1.75});
});

test("a ratio that is named a hue gets the colour strip", () => {
  assert.ok(isHue({ name: "paint_hue", kind: "ratio" }) && isHue({ name: "hue", kind: "ratio" }));
  assert.ok(!isHue({ name: "hue_shift", kind: "ratio" }) && !isHue({ name: "paint_hue", kind: "count" }));
  assert.equal(hueColour(0.5), "hsl(180 92% 50%)");
});
