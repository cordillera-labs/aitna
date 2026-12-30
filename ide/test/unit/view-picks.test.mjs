/** The viewer panel and the labels of `site/models.json`, for a param that picks a named thing. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { labelOptions } from "../../shared/picks.js";
import { describeVariant } from "../../src/variants.js";
import { createPanel } from "../../src/view/panel.js";

const NAMES = ["twin_blade", "turbine", "aero_cover", "split_y"];
const LABELS = ["Twin blade", "Turbine", "Aero", "Split Y"];
const pick = (options) => ({ kind: "Shape", domain: null, default: options[0], options });

// The panel needs few things of a page, so a small stand-in for an element is enough.
class Element {
  constructor(tag) {
    Object.assign(this, { tag, children: [], attributes: {}, style: { setProperty() {} },
      classList: { toggle() {} } });
  }
  append(...nodes) { this.children.push(...nodes); }
  replaceChildren(...nodes) { this.children = nodes; }
  setAttribute(name, value) { this.attributes[name] = value; }
  addEventListener() {}
  all(tag) {
    return this.children.flatMap((c) => (c instanceof Element ? [...(c.tag === tag ? [c] : []), ...c.all(tag)] : []));
  }
}
before(() => { globalThis.document = { createElement: (tag) => new Element(tag) }; });
after(() => { delete globalThis.document; });

function panel(meta, random) {
  const box = new Element("div");
  const sent = [];
  createPanel(box, [["wheel_style", meta]], { onChange: (values) => sent.push(values), random });
  return { box, sent, texts: (tag) => box.all(tag).map((el) => el.textContent) };
}

test("a label stands at the place of its option, and the value stays the name", () => {
  const meta = pick(NAMES);
  assert.equal(labelOptions(meta, LABELS), true);
  assert.deepEqual(describeVariant("wheel_style", meta).options.map((o) => [o.value, o.label]),
    NAMES.map((name, i) => [name, LABELS[i]]));
  const { box, sent, texts } = panel(meta);
  assert.deepEqual(texts("span"), LABELS);
  const radios = box.all("input");
  assert.deepEqual(radios.map((r) => r.checked), [true, false, false, false]);
  radios[1].onchange();
  assert.deepEqual(sent, [{ wheel_style: "turbine" }], "the build gets the name");
  assert.deepEqual(radios.map((r) => r.checked), [false, true, false, false]);
  radios[0].onchange();
  assert.deepEqual(sent[1], {}, "the default is no override");
});

test("without labels the panel shows the names as words, in a menu too", () => {
  const words = (names) => names.map((n) => n.replaceAll("_", " "));
  assert.deepEqual(panel(pick(NAMES)).texts("span"), words(NAMES));
  const many = [...NAMES, "disc", "mesh"];
  const { box, sent, texts } = panel(pick(many), () => 0.99);
  assert.deepEqual(texts("option"), words(many));
  const [select] = box.all("select");
  assert.equal(select.selectedIndex, 0);
  select.value = "4";
  select.onchange();
  assert.deepEqual(sent, [{ wheel_style: "disc" }]);
  box.all("button").find((b) => b.textContent === "Random").onclick();
  assert.deepEqual(sent[1], { wheel_style: "mesh" });
});

test("labels that do not fit the options are refused, for a pick and for a number", () => {
  assert.equal(labelOptions(pick(NAMES), LABELS.slice(1)), false);
  assert.equal(labelOptions(undefined, LABELS), false);
  assert.equal(labelOptions({ kind: "distance", domain: [0, 1] }, ["a", "b"]), false);
  const index = { kind: "index", domain: [0, 1], choice_labels: [null, null], default: 0 };
  assert.equal(labelOptions(index, ["Off", "On"]), true);
  assert.deepEqual(describeVariant("x", index).options, [{ value: 0, label: "Off" }, { value: 1, label: "On" }]);
});

test("models.json has one label for each option of night_runner", () => {
  const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
  const { choices } = JSON.parse(read("../../site/models.json")).models
    .find((model) => model.name === "night_runner");
  const source = read("../../../aitna/gallery/night_runner.aitna");
  const entry = source.slice(source.lastIndexOf("= shape {"));
  for (const [name, labels] of Object.entries(choices)) {
    const [, options] = new RegExp(`param ${name}: \\w+ in <(.*)>`).exec(entry);
    assert.equal(options.split(",").length, labels.length, name);
  }
});
