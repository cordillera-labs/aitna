import test from "node:test";
import assert from "node:assert/strict";
import { isLoadout, loadoutBar, loadoutsOf, wireNumber } from "../../shared/loadouts.js";

const PARAMS = {
  long: { kind: "distance", domain: [0.5, 2], default: 1 },
  turn: { kind: "angle", domain: [-1, 1], default: 0 },
  size: { kind: "ratio", domain: [0.5, 0.75, 1], choice_labels: [null, null, null], default: 0.75 },
  paint: { kind: "Vec3", domain: null, default: "moss", options: ["moss", "brick"] },
};
const ASSET = { loadouts: [
  { name: "small_one", values: { long: "7/10", turn: ["mul", ["rat", "1/12"], ["pi"]], paint: "brick" } },
  { name: "plain", values: { long: "1", hidden: "3" } },
] };

test("a value of the IR is a number", () => {
  assert.equal(wireNumber(0.25), 0.25);
  assert.equal(wireNumber("7/10"), 0.7);
  assert.equal(wireNumber("-3"), -3);
  assert.ok(Math.abs(wireNumber(["turns", ["rat", "1/24"]]) - Math.PI / 12) < 1e-15);
  assert.ok(Math.abs(wireNumber(["inv", ["sqrt", ["add", ["rat", "3"], ["neg", ["rat", "1"]]]]]) - Math.SQRT1_2) < 1e-15);
  assert.ok(Number.isNaN(wireNumber(["a_later_operation", ["pi"]])));
});

test("a loadout has what differs from the defaults, and the defaults come first", () => {
  const all = loadoutsOf(ASSET, PARAMS);
  assert.deepEqual(all.map((l) => l.name), ["default", "small_one", "plain"]);
  assert.deepEqual(all[1].values, { long: 0.7, turn: Math.PI / 12, paint: "brick" });
  assert.deepEqual([all[0].values, all[2].values], [{}, {}]);
  assert.deepEqual(loadoutsOf({}, PARAMS), []);
  assert.equal(loadoutsOf({ loadouts: [{ name: "a", values: { size: "1/2" } }] }, PARAMS)[1].values.size, 0.5);
});

test("the values on screen belong to a loadout or to none", () => {
  const [, small] = loadoutsOf(ASSET, PARAMS);
  assert.ok(isLoadout(small, { ...small.values, size: 0.75 }, PARAMS));
  assert.ok(!isLoadout(small, { ...small.values, size: 1 }, PARAMS));
  assert.ok(!isLoadout(small, {}, PARAMS));
});

test("the row marks the loadout on screen, and a changed one goes back", () => {
  const made = (tag) => ({
    tag, dataset: {}, children: [], attributes: {}, classes: new Set(),
    setAttribute(k, v) { this.attributes[k] = v; },
    append(...all) { this.children.push(...all); },
    classList: { toggle() {} },
  });
  globalThis.document = { createElement: made };
  try {
    const all = loadoutsOf(ASSET, PARAMS), went = [];
    const bar = loadoutBar(all, PARAMS, (l) => went.push(l.name));
    const look = () => bar.el.children.map((b) => [b.textContent, b.attributes["aria-pressed"]]);
    bar.show({});
    assert.deepEqual(look(), [["Default", "true"], ["Small one", "false"], ["Plain", "false"]]);
    bar.show(all[1].values);
    bar.show({ ...all[1].values, long: 0.9 });
    assert.deepEqual(look(), [["Default", "false"], ["Small one, changed", "false"], ["Plain", "false"]]);
    bar.el.children[1].onclick();
    assert.deepEqual([went, bar.last()], [["small_one"], "small_one"]);
  } finally { delete globalThis.document; }
});
