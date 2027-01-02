/** The params that pick a named thing (`src/picks/`): records, keys, old values, pictures. */
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  cssColour, droppedText, hasPicks, isPick, optionAdvisories, paramLine, radioTarget, splitValues,
} from "../../shared/picks.js";
import { colourFromIr, createPickPictures, textKey } from "../../src/picks/pictures.js";
import {
  canRandomizeVariant, describeVariant, pendingVariantValues, sampleVariant,
} from "../../src/variants.js";
import {
  captionOrder, MAX_OPTION_CELLS, planSheet, refuseValues, sheetMode, valueText, variantAccepts,
} from "../../src/sheet/sampler.js";
import { sheetRequest, sheetRow } from "../../src/sheet/request.js";
import { countDesigns } from "../../src/design-count.js";
import { panelParams, valueText as viewText } from "../../src/view/panel.js";

const pick = (kind, options, dflt) => ({ kind, domain: null, default: dflt ?? options[0], options });
const PARAMS = {
  inlay: pick("Material", ["fresh", "aged", "maple"], "aged"),
  handle: pick("Solid", ["knob", "lever"]),
  dorsal: pick("Shape", ["twin_cannon", "railgun(len: 2)"]),
  width: { kind: "distance", domain: [0.5, 2], default: 1 },
};
const without = (...names) => Object.fromEntries(Object.entries(PARAMS)
  .filter(([name]) => !names.includes(name)));

test("a pick is a choice whose values and labels are the names", () => {
  const variant = describeVariant("dorsal", PARAMS.dorsal, { dorsal: "railgun(len: 2)" });
  assert.equal(variant.type, "choice");
  assert.equal(variant.pick, "Shape");
  assert.equal(variant.look, "picture");
  assert.equal(variant.title, "Dorsal");
  assert.deepEqual(variant.options.map((o) => o.label), ["twin_cannon", "railgun(len: 2)"]);
  assert.deepEqual([variant.value, variant.defaultValue, variant.error],
    ["railgun(len: 2)", "twin_cannon", ""]);
  assert.equal(describeVariant("tint", pick("Vec3", ["navy"])).look, "colour");
  assert.ok(isPick({ kind: "vec3" }) && !isPick(PARAMS.width) && !isPick({}));
  assert.ok(hasPicks(PARAMS) && !hasPicks({ width: PARAMS.width }) && !hasPicks());
  assert.match(describeVariant("x", pick("Solid", [])).error, /no options/);
});

test("the code that handles a choice handles a pick", () => {
  const variant = describeVariant("inlay", PARAMS.inlay);
  assert.equal(canRandomizeVariant(variant), true);
  assert.equal(sampleVariant(variant, () => 0.99), "maple");
  assert.deepEqual(pendingVariantValues(PARAMS, { inlay: "maple", handle: "knob" }), { inlay: "maple" });
  assert.equal(countDesigns(PARAMS).designs, 12n);
  assert.equal(countDesigns(PARAMS).sliders, 1);
  assert.equal(valueText(variant, "maple"), "maple");
  assert.equal(valueText(variant, "gone"), "gone");
  assert.equal(viewText("Solid", "lever"), "lever", "the viewer shows a name");
  assert.deepEqual(panelParams({ params: PARAMS }).map(([name]) => name), Object.keys(PARAMS));
  assert.equal(captionOrder(PARAMS, [{ name: "width" }, { name: "handle" }])[0].name, "handle");
});

test("the keys of a radio group", () => {
  assert.deepEqual(["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp", "Home", "End", "Tab", "a"]
    .map((key) => radioTarget(key, 2, 3)), [0, 0, 1, 1, 0, 2, null, null]);
  assert.equal(radioTarget("ArrowLeft", 0, 3), 2);
});

test("an old value that no longer fits is dropped alone, with a full message", () => {
  const { values, dropped } = splitValues(PARAMS,
    { handle: 2, inlay: "brass", dorsal: "railgun(len: 2)", width: 1.5, ribs: 4, lid: "oak" });
  assert.deepEqual(values, { dorsal: "railgun(len: 2)", width: 1.5, ribs: 4 });
  assert.deepEqual(dropped.map((row) => row.name), ["handle", "inlay", "lid"]);
  assert.equal(droppedText(dropped[0]),
    "handle: the saved value “2” is not one of its options, so it is now “knob”. Choose from: knob, lever.");
  assert.match(droppedText(dropped[1]), /inlay.*“brass”.*now “aged”.*fresh, aged, maple/);
  assert.match(droppedText(dropped[2]), /no parameter lid/);
  // a pick that became a number, and the exact fraction that a number can be
  const back = splitValues(PARAMS, { width: "wide" });
  assert.match(droppedText(back.dropped[0]), /width: the saved value “wide” is not a number, so it is now 1\./);
  assert.deepEqual(splitValues(PARAMS, { width: "3/2" }).values, { width: "3/2" });
  assert.deepEqual(splitValues(PARAMS, {}), { values: {}, dropped: [] });
});

test("the options sheet shows each option of each pick once, one pick at a time", () => {
  const overrides = { handle: "lever", width: 1.5 };
  const plan = planSheet({ params: PARAMS, overrides, mode: "options", count: 4 });
  assert.deepEqual(plan.varied, ["inlay", "handle", "dorsal"]);
  assert.deepEqual(plan.held, ["width"]);
  assert.equal(plan.cells[0].origin, true);
  assert.deepEqual(plan.cells[0].overrides, overrides);
  assert.deepEqual(plan.cells.slice(1).map((cell) => cell.varied), [
    [{ name: "inlay", value: "fresh" }], [{ name: "inlay", value: "maple" }],
    [{ name: "handle", value: "knob" }], [{ name: "dorsal", value: "railgun(len: 2)" }],
  ]);
  // the other params stay as they are; a value equal to the default is absent
  assert.deepEqual(plan.cells[1].overrides, { handle: "lever", width: 1.5, inlay: "fresh" });
  assert.deepEqual(plan.cells[3].overrides, { width: 1.5 });
  assert.equal(sheetRow({ index: 1, state: "built", overrides: plan.cells[1].overrides }),
    "2 built | handle=lever width=1.5 inlay=fresh");
});

test("a lock and a pin hold a pick, and a long option sheet says what it leaves out", () => {
  const plan = planSheet({ params: PARAMS, mode: "options", locked: new Set(["inlay"]),
    pins: { handle: "lever" } });
  assert.deepEqual(plan.varied, ["dorsal"]);
  assert.ok(plan.cells.every((cell) => cell.overrides.handle === "lever" && !cell.overrides.inlay));
  const names = Array.from({ length: 60 }, (_, i) => `m${i}`);
  const long = planSheet({ params: { m: pick("Material", names) }, mode: "options" });
  assert.equal(long.cells.length, MAX_OPTION_CELLS);
  assert.match(long.note, /47 of 59/);
  assert.equal(planSheet({ params: { width: PARAMS.width }, mode: "options" }).cells.length, 0);
});

test("the other modes sample the numbers and hold the picks", () => {
  for (const mode of ["random", "near", "extremes"]) {
    const plan = planSheet({ params: PARAMS, overrides: { inlay: "maple" }, mode, count: 9 });
    assert.deepEqual(plan.varied, ["width"], mode);
    assert.ok(plan.cells.every((cell) => cell.overrides.inlay === "maple"
      && !("handle" in cell.overrides)), mode);
  }
  const only = planSheet({ params: without("width"), mode: "random" });
  assert.equal(only.cells.length, 5);
  assert.match(only.note, /each option/);
});

test("a design with picks starts with the options mode", () => {
  assert.equal(sheetMode(null, PARAMS), "options");
  assert.equal(sheetMode("random", PARAMS), "random");
  assert.equal(sheetMode(null, { width: PARAMS.width }), "random");
  assert.equal(sheetMode("options", { width: PARAMS.width }), "random");
  const model = { params: PARAMS, locked: new Set(), overrides: {} };
  assert.equal(sheetRequest({}, model).mode, "options");
  assert.equal(sheetRequest({ pin: { handle: "lever" } }, model).error, undefined);
  assert.match(sheetRequest({ pin: { handle: "crank" } }, model).error, /knob, lever/);
});

test("a caller sets a pick by name, and a refusal lists the names", () => {
  const refuse = (values, locked = new Set()) => refuseValues(PARAMS, locked, {}, values);
  assert.equal(refuse({ handle: "lever", width: 2 }), "");
  assert.equal(refuse({ handle: 1 }), "handle picks a Solid, and 1 is not one of its options: knob, lever");
  assert.match(refuse({ width: "lever" }), /width = lever is outside its domain/);
  assert.match(refuse({ handle: "lever" }, new Set(["handle"])), /handle is locked at knob/);
  assert.equal(variantAccepts(describeVariant("handle", PARAMS.handle), "knob"), true);
});

test("the review rows of the options name the param, and a broken option is an error", () => {
  const rows = optionAdvisories([
    { param: "handle", option: "lever", error: null, advisories: [
      { code: "W-FLOAT", stage: "review", parts: ["grip"], msg: "with `handle` = `lever`: floats" }] },
    { param: "dorsal", option: "bad", error: "no such port", advisories: [] },
  ]);
  assert.deepEqual(rows.map((row) => [row.code, row.param, row.parts]),
    [["W-FLOAT", "handle", ["grip"]], ["E-OPTION", "dorsal", []]]);
  assert.match(rows[1].msg, /`dorsal` = `bad`.*no such port/);
  assert.deepEqual(optionAdvisories(undefined), []);
  const [fault, row] = optionAdvisories([{ loadout: "scout", error: "no such port", advisories: [{ code: "W-FLOAT", parts: [] }] }]);
  assert.match(fault.msg, /^with the loadout `scout` the model does not build: no such port/);
  assert.deepEqual([row.loadout, "param" in row], ["scout", false]);
  assert.equal(paramLine("a = shape {\n  param scout: count = 1\n  loadout scout = [x = 1]\n}", "scout", "loadout"), 3);
  const source = "a = shape {\n  param handles: count = 1\n  param handle: Solid in <a, b> = a\n}";
  assert.equal(paramLine(source, "handle"), 3);
  assert.equal(paramLine(source, "none"), 0);
});

test("a square has the colour on screen of the linear numbers in the IR", () => {
  assert.equal(cssColour([0, 1, 0.2158605]), "rgb(0 255 128)");
  assert.equal(cssColour([0, 2, 0]), "", "a place, not a colour");
  assert.equal(cssColour({ $: "Texture" }), "");
  const ir = (base_colour) => ({ asset: { finishes: [{ material: { base_colour } }] } });
  assert.deepEqual(colourFromIr(ir([1, 1, 1]), "Material"), { colour: "rgb(255 255 255)" });
  assert.equal(colourFromIr(ir({}), "Material"), null, "a pattern needs a picture");
  assert.match(colourFromIr(ir([3, 0, 0]), "Vec3").reason, /not a colour: \(3, 0, 0\)/);
  assert.deepEqual(colourFromIr({ drops: [{ message: "no" }] }, "Vec3"), { reason: "no" });
});

// ---- the picture store, with a compiler and an engine that only count -------------------
function store({ source = "v1", hold = false } = {}) {
  const log = { asked: [], built: [], painted: 0, cancelled: 0 };
  const state = { source, path: "a.aitna", params: without("width"), busy: false, imports: [] };
  const pictures = createPickPictures({
    snapshot: () => state.params && ({ job: { source: state.source, path: state.path, overlays: {} },
      params: state.params, imports: state.imports }),
    busy: () => state.busy,
    idle: async () => { state.idled?.(); },
    toUrl: (bitmap) => `url:${bitmap.name}`,
    onChange: () => { log.painted++; },
    async ask(msg) {
      log.asked.push(msg.op);
      if (msg.op === "pick_preview")
        return { ok: true, value: { source: `${state.source}|${msg.param}|${msg.option}` } };
      return msg.source.includes("maple")
        ? { ok: true, value: { asset: { finishes: [{ material: { base_colour: { $: "Texture" } } }] } } }
        : { ok: true, value: { asset: { finishes: [{ material: { base_colour: [0, 0, 0] } }] } } };
    },
    build({ cells, onCell, each, workers }) {
      assert.ok(each && workers === 1);
      log.built.push(cells.map((cell) => cell.source.split("|")[2]));
      if (hold) return { done: new Promise(() => {}), cancel: () => { log.cancelled++; } };
      for (const { index, source: text } of cells)
        onCell(index, text.includes("railgun") ? { state: "failed", reason: "no rail" }
          : { state: "built", bitmap: { name: text, close() {} }, warning: "" });
      return { done: Promise.resolve(), cancel() {} };
    },
  });
  return { pictures, log, state };
}

test("colours come from the IR, the rest from one build, and a failure keeps its reason", async () => {
  const { pictures, log } = store();
  assert.equal(pictures.get("handle", "knob"), null, "a plain tile until the picture is there");
  await pictures.wake();
  assert.deepEqual(pictures.get("inlay", "fresh"), { colour: "rgb(0 0 0)" });
  assert.match(pictures.get("inlay", "maple").url, /maple/);
  assert.match(pictures.get("handle", "lever").url, /lever/);
  assert.deepEqual(pictures.get("dorsal", "railgun(len: 2)"), { reason: "no rail" });
  assert.deepEqual(log.built, [["maple", "knob", "lever", "twin_cannon", "railgun(len: 2)"]]);
});

test("the cache is keyed by content: only a changed program or import makes a picture", async () => {
  const { pictures, log, state } = store();
  await pictures.wake();
  const asked = log.asked.length;
  await pictures.wake();
  assert.equal(log.asked.length, asked, "the same source asks nothing");
  state.source = "v2";
  await pictures.wake();
  assert.equal(log.built.length, 2);
  state.source = "v1";
  await pictures.wake();
  assert.equal(log.built.length, 2, "the first source is still in the cache");
  assert.match(pictures.get("handle", "knob").url, /v1/);
  state.imports = ["changed"];
  await pictures.wake();
  assert.equal(log.built.length, 3);
  assert.notEqual(textKey("ab"), textKey("ba"));
});

test("a build of the user stops the pictures, and another design does not show them", async () => {
  const { pictures, log, state } = store({ hold: true });
  pictures.wake();
  await new Promise((r) => setTimeout(r, 20));
  assert.equal(log.built.length, 1);
  pictures.pause();
  assert.equal(log.cancelled, 1);
  assert.ok(pictures.get("inlay", "fresh"));
  pictures.forget("a.aitna");
  assert.ok(pictures.get("inlay", "fresh"), "the same design keeps them");
  pictures.forget("b.aitna");
  assert.equal(pictures.get("inlay", "fresh"), null);

  // nothing starts while the editor works
  const waiting = store();
  waiting.state.busy = true;
  let turns = 0;
  waiting.state.idled = () => { if (++turns === 3) waiting.state.busy = false; };
  await waiting.pictures.wake();
  assert.equal(turns, 3);
  assert.equal(waiting.log.built.length, 1);
  waiting.state.params = null;
  await waiting.pictures.wake();
  assert.equal(waiting.log.built.length, 1, "no picks, no work");
});
