import assert from "node:assert/strict";
import { test } from "node:test";
import { countDesigns, designText, importsOf, onlyPoses } from "../../src/design-count.js";

const choice = (...domain) => ({ kind: "index", domain, choice_labels: domain.map(() => null), default: domain[0] });
const range = (kind, a, b) => ({ kind, domain: [a, b], default: a });
const text = (params, source, imported) => designText(countDesigns(params, source, imported));

test("the count multiplies choices, whole-number ranges and switches", () => {
  const params = { style: choice(0, 1, 2), ribs: range("count", 2.5, 6.5), lit: { kind: "bool", domain: null, default: 1 } };
  assert.equal(countDesigns(params).designs, 24n);                     // 3 options, 3..6, two values
  assert.equal(text(params), "24 designs");
});

test("a two-value choice is two designs, and a repeated value is one", () => {
  assert.equal(text({ size: choice(12, 20) }), "2 designs");
  assert.equal(text({ size: choice(12, 12, 20) }), "2 designs");
});

test("a continuous parameter is named and not counted", () => {
  const w = range("distance", 1, 2);
  assert.equal(text({ style: choice(0, 1), w }), "2 designs, with 1 slider on each one");
  assert.equal(text({ w, h: w }), "Any number of designs, from 2 sliders");
  assert.equal(text({ w, n: { kind: "count", domain: null, default: 3 } }),
    "Any number of designs, from 1 slider and 1 number with no limit");
  assert.equal(text({ fixed: range("distance", 1, 1) }), "");
  assert.equal(text({}), "");
});

test("a `where` in the file or in an import makes the count an upper limit", () => {
  const params = { style: choice(0, 1, 2) };
  assert.equal(text(params, "a = shape {\n  where w > 1\n}"), "Up to 3 designs");
  assert.equal(text(params, "a = shape { where w > 1"), "Up to 3 designs");
  assert.equal(text(params, "a = shape {}", ["b = shape {\n  where w > 1\n}"]), "Up to 3 designs");
  assert.equal(text(params, "a = shape {\n  # where the hinge sits\n  part p = q  # where\n}"), "3 designs");
});

test("a parameter that only a joint reads is a pose", () => {
  const source = "a = shape {\n  param gait: index in <0, 1> = 0   # gait\n"
    + "  param style: index in <0, 1, 2> = 0\n  part p = cube(1 + style)\n"
    + "  joint j = spin p to:hub -> t = gait * 2 + style\n}";
  assert.equal(onlyPoses("gait", source), true);
  assert.equal(onlyPoses("style", source), false);
  assert.equal(onlyPoses("missing", source), false);
  assert.equal(text({ gait: choice(0, 1), style: choice(0, 1, 2) }, source), "3 designs");
});

test("a count beyond 2^53 is exact", () => {
  const params = Object.fromEntries(Array.from({ length: 20 }, (_, i) => [`p${i}`, choice(0, 1, 2, 3, 4, 5, 6)]));
  assert.equal(text(params), "79,792,266,297,612,001 designs");
});

test("imports are read, and the standard library is not a file", () => {
  assert.deepEqual(importsOf('import "lib/a" as a\nimport std "b" as b\n# import "c"\nimport "d"\n'), ["lib/a", "d"]);
});
