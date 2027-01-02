/**
 * The variation sheet's sampler. It is pure, so a parameter table is enough to
 * grade it: the same seed gives the same values, one parameter never changes
 * another one's values, and a lock holds in every cell.
 */
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  parseSeed, captionOrder, planSheet, refuseValues, splitSavedValues, unitValue, valueText, variantAccepts,
} from "../../src/sheet/sampler.js";
import { sheetRequest, sheetRow } from "../../src/sheet/request.js";
import { describeVariant } from "../../src/variants.js";

const PARAMS = {
  height: { kind: "distance", domain: [0.9, 1.7], default: 1.35 },
  ribs: { kind: "count", domain: [2, 24], default: 12 },
  teeth: { kind: "count", domain: [12, 16, 20], choice_labels: [null, null, null], default: 16 },
  size: { kind: "distance", domain: [1, 3], choice_labels: ["small", "large_one"], default: 1 },
};
const valuesOf = (plan, name) => plan.cells.map((cell) =>
  cell.varied.find((v) => v.name === name)?.value);

test("the generator is pinned: a change to it changes every published seed", () => {
  // These numbers are the contract that one seed gives one sheet in every
  // browser and every release. They are not a fixture to refresh.
  assert.equal(unitValue(1, 0, "height"), 0.42780201020650566);
  assert.equal(unitValue(1, 1, "height"), 0.8407705144491047);
  assert.equal(unitValue(2, 0, "größe"), 0.6081751105375588);
});

test("the generator covers the unit interval evenly", () => {
  const bins = new Array(10).fill(0);
  for (let i = 0; i < 5000; i++) {
    const r = unitValue(7, i % 16, `p${i}`);
    assert.ok(r >= 0 && r < 1);
    bins[Math.floor(r * 10)]++;
  }
  for (const n of bins) assert.ok(n > 400 && n < 600, `uneven bins: ${bins}`);
});

test("the same seed gives the same sheet; another seed gives another", () => {
  const plan = (seed) => planSheet({ params: PARAMS, seed, count: 9 });
  assert.deepEqual(plan(5), plan(5));
  assert.notDeepEqual(valuesOf(plan(5), "height"), valuesOf(plan(6), "height"));
  assert.equal(plan(5).cells.length, 9);
});

test("a new parameter, or another order, does not change the other values", () => {
  const before = planSheet({ params: PARAMS, seed: 3 });
  const after = planSheet({ seed: 3, params: {
    added: { kind: "ratio", domain: [0, 1], default: 0.5 },
    ...Object.fromEntries(Object.entries(PARAMS).reverse()),
  } });
  for (const name of Object.keys(PARAMS))
    assert.deepEqual(valuesOf(after, name), valuesOf(before, name), name);
});

test("a larger sheet starts with the cells of the smaller one", () => {
  const small = planSheet({ params: PARAMS, seed: 3, count: 4 });
  const large = planSheet({ params: PARAMS, seed: 3, count: 16 });
  assert.deepEqual(large.cells.slice(0, 4), small.cells);
});

test("every sample is a member of its declared domain, in every mode", () => {
  for (const mode of ["random", "near", "extremes"]) {
    for (let seed = 0; seed < 40; seed++) {
      for (const cell of planSheet({ params: PARAMS, mode, seed, count: 16 }).cells) {
        for (const { name, value } of cell.varied)
          assert.ok(variantAccepts(describeVariant(name, PARAMS[name]), value),
            `${mode} seed ${seed}: ${name} = ${value}`);
      }
    }
  }
});

test("choices and integer ranges reach every member", () => {
  const seen = { ribs: new Set(), teeth: new Set() };
  for (let seed = 0; seed < 60; seed++) {
    const plan = planSheet({ params: PARAMS, seed, count: 16 });
    for (const name of Object.keys(seen)) valuesOf(plan, name).forEach((v) => seen[name].add(v));
  }
  assert.equal(seen.ribs.size, 23);
  assert.deepEqual([...seen.teeth].sort(), [12, 16, 20]);
});

test("a locked parameter keeps its current value in every cell of every mode", () => {
  for (const mode of ["random", "near", "extremes"]) {
    const plan = planSheet({ params: PARAMS, mode, seed: 9, count: 16,
      overrides: { height: 1.1 }, locked: new Set(["height", "teeth"]) });
    assert.ok(plan.cells.length);
    assert.deepEqual(plan.varied, ["ribs", "size"]);
    for (const cell of plan.cells) {
      assert.equal(cell.overrides.height, 1.1);
      assert.equal("teeth" in cell.overrides, false, "a lock on the source default stays unset");
      assert.equal(cell.varied.some((v) => v.name === "height" || v.name === "teeth"), false);
    }
  }
});

test("a pin holds a given value, and it never releases a lock", () => {
  const plan = planSheet({ params: PARAMS, seed: 1, pins: { ribs: 5, height: 1.6 },
    overrides: { height: 1.1 }, locked: new Set(["height"]) });
  for (const cell of plan.cells) {
    assert.equal(cell.overrides.ribs, 5);
    assert.equal(cell.overrides.height, 1.1);
  }
});

test("extremes changes one parameter at a time, to each end of its domain", () => {
  const plan = planSheet({ params: PARAMS, mode: "extremes", count: 9, overrides: { ribs: 7 } });
  assert.deepEqual(plan.cells.map((c) => c.varied), [
    [{ name: "height", value: 0.9, end: "low" }], [{ name: "height", value: 1.7, end: "high" }],
    [{ name: "ribs", value: 2, end: "low" }], [{ name: "ribs", value: 24, end: "high" }],
    [{ name: "teeth", value: 12, end: "low" }], [{ name: "teeth", value: 20, end: "high" }],
    [{ name: "size", value: 1, end: "low" }], [{ name: "size", value: 3, end: "high" }],
  ]);
  assert.equal(plan.cells[0].overrides.ribs, 7, "the other parameters keep their live value");
  assert.equal(plan.note, "");
});

test("extremes says which part of the parameters it shows, and a seed picks others", () => {
  const params = Object.fromEntries("abcdefgh".split("").map((name) =>
    [name, { kind: "ratio", domain: [0, 1], default: 0.5 }]));
  const names = (seed) => {
    const plan = planSheet({ params, mode: "extremes", count: 9, seed });
    assert.equal(plan.cells.length, 8, "both ends of 4 parameters");
    assert.match(plan.note, /4 of 8/);
    return plan.cells.map((cell) => cell.varied[0].name).join("");
  };
  assert.ok(new Set([1, 2, 3, 4, 5].map(names)).size > 1);
});

test("near starts at the chosen variant and stays close to it", () => {
  const plan = planSheet({ params: PARAMS, mode: "near", seed: 4, count: 16,
    overrides: { height: 1.68, ribs: 20 } });
  assert.equal(plan.cells[0].origin, true);
  assert.equal(plan.cells[0].overrides.height, 1.68);
  assert.equal(plan.cells[0].overrides.ribs, 20);
  for (const value of valuesOf(plan, "height")) assert.ok(value >= 1.56 && value <= 1.7);
  for (const value of valuesOf(plan, "ribs")) assert.ok(value >= 17 && value <= 23);
  assert.ok(new Set(valuesOf(plan, "height")).size > 5);
});

test("continuous samples are short numbers, also in a narrow domain far from zero", () => {
  const params = { gap: { kind: "distance", domain: [1000, 1000.02], default: 1000.01 } };
  const values = valuesOf(planSheet({ params, seed: 2 }), "gap");
  assert.ok(new Set(values).size > 6, `the rounding collapsed the domain: ${values}`);
  for (const value of valuesOf(planSheet({ params: PARAMS, seed: 2 }), "height"))
    assert.ok(String(value).length <= 6, String(value));
});

test("parameters with no finite varying domain are held, and can leave no sheet", () => {
  const plan = planSheet({ params: { r: { kind: "distance", default: 1 } } });
  assert.deepEqual(plan.cells, []);
  assert.deepEqual(plan.held, ["r"]);
});

test("a playing channel's current value stays out of the sheet", () => {
  for (const cell of planSheet({ params: PARAMS, overrides: { beam: 0.36, ribs: 7 },
    locked: new Set(["ribs"]) }).cells) {
    assert.equal("beam" in cell.overrides, false);
    assert.equal(cell.overrides.ribs, 7);
  }
});

test("a value equal to the source default is no override", () => {
  const plan = planSheet({ params: PARAMS, mode: "extremes", overrides: { size: 3 } });
  const low = plan.cells.find((c) => c.varied[0].name === "size" && c.varied[0].end === "low");
  assert.equal("size" in low.overrides, false);
});

test("seeds are whole 32-bit numbers, and captions use the authored choice names", () => {
  assert.equal(parseSeed(" 42 "), 42);
  assert.equal(parseSeed(0), 0);
  for (const bad of ["", "-1", "1.5", "x", "4294967296", null]) assert.equal(parseSeed(bad), null);
  const size = describeVariant("size", PARAMS.size);
  assert.equal(valueText(size, 3), "large one");
  assert.equal(valueText(describeVariant("height", PARAMS.height), 1.23456789), "1.2346");
});

test("values from a caller stay in the domain, and never move a lock", () => {
  const refuse = (values) => refuseValues(PARAMS, new Set(["height"]), { height: 1.1 }, values);
  assert.equal(refuse({ ribs: 5, teeth: 20, height: 1.1 }), "");
  assert.match(refuse({ height: 1.2 }), /height is locked at 1\.1/);
  assert.match(refuse({ ribs: 25 }), /outside its domain: 2\.\.24/);
  assert.match(refuse({ ribs: 5.5 }), /outside its domain/);
  assert.match(refuse({ teeth: 13 }), /12, 16, 20/);
  assert.match(refuse({ ribs: "5" }), /outside its domain/);
  assert.match(refuse({ girth: 1 }), /no parameter named girth.*height, ribs/);
  assert.match(refuse(null), /object/);
});

test("a saved view keeps the values that the model accepts, and names the others", () => {
  const { kept, refused } = splitSavedValues(PARAMS, { height: 1.2, teeth: 13, girth: 1 });
  assert.deepEqual(kept, { height: 1.2 });
  assert.equal(refused.length, 2);
  assert.match(refused[0], /teeth = 13 is outside its domain: 12, 16, 20/);
  assert.match(refused[1], /no parameter named girth/);
});

test("a sheet request fills its defaults and refuses what a sheet cannot do", () => {
  const model = { params: PARAMS, locked: new Set(["height"]), overrides: {} };
  assert.deepEqual(sheetRequest({}, model), { count: 9, seed: 1, mode: "random", pins: {} });
  assert.match(sheetRequest({ count: 17 }, model).error, /1 to 16/);
  assert.match(sheetRequest({ seed: -1 }, model).error, /seed/);
  assert.match(sheetRequest({ mode: "all" }, model).error, /random, extremes, near/);
  assert.match(sheetRequest({ pin: { height: 1 } }, model).error, /locked/);
});

test("a sheet row states the number, the result, the values and the reason", () => {
  assert.equal(sheetRow({ index: 0, state: "built", overrides: {}, reason: "", warning: "" }),
    "1 built | all defaults");
  assert.equal(sheetRow({ index: 4, state: "refused", overrides: { ribs: 5, height: 1.2 },
    reason: "where a > b\nwhere c > d", warning: "" }),
  "5 refused | ribs=5 height=1.2 | where a > b; where c > d");
});

test("a caption puts choice sets first, then the widest ranges", () => {
  const range = (lo, hi) => ({ kind: "distance", domain: [lo, hi], default: lo });
  const params = { depth: range(1.9, 2.1), gap: range(0, 1), reach: range(-2, 1),
    style: { kind: "index", domain: [0, 1, 2], choice_labels: [null, null, null], default: 0 },
    teeth: { kind: "count", domain: [5, 7], choice_labels: [null, null], default: 5 } };
  const varied = Object.keys(params).map((name) => ({ name, value: 0 }));
  assert.deepEqual(captionOrder(params, varied).map(({ name }) => name),
    ["style", "teeth", "reach", "gap", "depth"]);
  assert.equal(varied[0].name, "depth", "the caption order must not reorder the plan");
});
