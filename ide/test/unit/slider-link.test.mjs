import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as THREE from "three";
import { InstantSliders } from "../../shared/instant.js";
import { followed, program, SliderLink } from "../../shared/slider-link.mjs";
import { DirectScene } from "../../shared/three-target.js";

const link = (over = {}) => ({
  version: 3, picks: {}, sliders: ["p"], channels: ["t"], baked: [], joints: ["m::j"],
  program: { params: ["p", "t"], tables: [], guards: [], outputs: [3, 4],
    steps: [["param", 0], ["param", 1], ["const", 2], ["mul", 0, 2], ["add", 1, 3]] },
  materials: { paint: { pbr: [[["pbrMetallicRoughness", "baseColorFactor", 1], 0]],
    constants: [[1, 2, 0]], marks: [] } },
  ...over,
});

test("the program gives the values that the core gives", () => {
  const cases = JSON.parse(readFileSync(
    new URL("../fixtures/link-programs.json", import.meta.url), "utf8"));
  assert.ok(cases.length > 10);
  const seen = new Set();
  for (const { program: p, points } of cases) {
    for (const [op] of p.steps) seen.add(op);
    const run = program(p);
    for (const [x, want] of points) {
      const got = run(x);
      if (want === null) { assert.equal(got, null); continue; }
      want.forEach((w, i) => assert.ok(Math.abs(got[i] - w) <= 1e-12 * Math.max(1, Math.abs(w)),
        `${JSON.stringify(x)}: ${got[i]} and ${w}`));
    }
  }
  assert.equal(seen.size, 23, "each operation has a case");
});

test("an unknown program is refused", () => {
  const p = link().program;
  assert.throws(() => program({ ...p, steps: [["warp", 0, 0]] }));
  assert.throws(() => program({ ...p, steps: [["add", 0, 1]] }), "a step reads a later step");
  assert.throws(() => new SliderLink(link({ version: 1 })));
});

test("a guard and a number that is not finite give no value", () => {
  const p = link().program;
  assert.equal(program({ ...p, guards: [[3, 1, true]] })([0.2, 0]), null);
  assert.deepEqual(program({ ...p, guards: [[3, 1, true]] })([0.7, 0]), [1.4, 1.4]);
  assert.equal(program({ ...p, steps: [["param", 0], ["param", 1], ["const", 0], ["div", 0, 2],
    ["add", 1, 3]] })([1, 0]), null);
});

test("the link gives the rests, the materials and the table of each channel", () => {
  const l = new SliderLink(link({ program: { ...link().program, outputs: [4, 3] },
    materials: { paint: { pbr: [], constants: [[0, 0, 1]], marks: [] } } }));
  const tracks = { samples: 2, channels: { t: { values: [0, 1], joints: { "m::j": [9, 9], "m::k": [5, 6] } } } };
  const out = l.at((n) => ({ p: 3, t: 0.5 })[n], tracks);
  assert.deepEqual([...out.rests], [["m::j", 6.5]]);
  assert.deepEqual(out.materials, [{ name: "paint", pbr: [], constants: [[0, 0, 6]], marks: [] }]);
  assert.deepEqual(out.tracks.channels.t.joints, { "m::j": [6, 7], "m::k": [5, 6] });
  assert.deepEqual(tracks.channels.t.joints["m::j"], [9, 9], "the table of the build stays");
  // a table whose channel is not in the program cannot follow
  assert.equal(l.at(() => 0, { channels: { u: { values: [0], joints: { "m::j": [1] } } } }), null);
});

test("the exact motion of a build follows the clock, and then the sliders of the link", () => {
  assert.equal(followed(null), null);
  const plain = { channels: {} };
  assert.equal(followed(plain), plain);
  // the build has a function for `m::j` and `m::other`, and the link has one for `m::j`
  const curves = { joints: ["m::j", "m::other"], program: { ...link().program, params: ["t"],
    steps: [["param", 0], ["add", 0, 0]], outputs: [1, 0], guards: [] } };
  const own = followed({ samples: 2, curves,
    channels: { t: { values: [0, 1], joints: { "m::j": [0, 2] } } } });
  assert.deepEqual(own.follow(() => 0.25), { "m::j": 0.5, "m::other": 0.25 });
  const l = new SliderLink(link({ program: { ...link().program, outputs: [4, 3] },
    materials: { paint: { pbr: [], constants: [[0, 0, 1]], marks: [] } } }));
  const at = (p, tracks) => l.at((n) => ({ p, t: 0.5 })[n], tracks).tracks;
  const first = at(3, own);
  assert.deepEqual(first.follow(() => 0.25), { "m::j": 6.25, "m::other": 0.25 });
  // a later value reads the functions of the build again, and not those of the value before it
  const second = at(4, first);
  assert.equal(second.own, own.follow);
  assert.equal(second.follow(() => 0.25)["m::j"], 8.25);
  assert.equal(first.follow(() => 0.25)["m::j"], 6.25, "the older pose stays");
});

const tint = { ...link().program, params: ["p", "t", "tint.0", "tint.2"],
  steps: [["param", 0], ["param", 2], ["param", 3], ["mul", 0, 1], ["mul", 0, 2]], outputs: [3, 4] };
const picks = { tint: { dusk: [0.25, 7, 0.5], "lib.sand": [0.5, 7, 0.125] } };

test("a pick gives the numbers of its option, and an unknown option gives none", () => {
  const l = new SliderLink(link({ sliders: ["p", "tint"], channels: [], joints: [], program: tint, picks,
    materials: { paint: { pbr: [], constants: [[0, 0, 0], [0, 2, 1]], marks: [] } } }));
  const at = (option) => l.at((n) => ({ p: 2, t: 0, tint: option })[n])?.materials[0].constants;
  assert.deepEqual(at("dusk"), [[0, 0, 0.5], [0, 2, 1]]);
  assert.deepEqual(at("lib.sand"), [[0, 0, 1], [0, 2, 0.25]]);
  for (const unknown of ["mud", "constructor", undefined, 1]) assert.equal(at(unknown), undefined);
});

// ---- the controller ------------------------------------------------------------

function ide(over = {}) {
  const state = { program: "a", params: { p: { default: 1 }, t: { default: 0 }, size: { default: 4 },
    style: { default: "plain" } }, overrides: {}, tracks: null, shows: [], refuse: false, marks: 0, left: 0 };
  const sliders = new InstantSliders({
    program: () => state.program, params: () => state.params, overrides: () => state.overrides,
    tracks: () => state.tracks, changed: () => { state.marks++; }, left: () => { state.left++; },
    show: (next) => { if (state.refuse) return false; state.shows.push(next); return true; },
  });
  sliders.take(link(over));
  sliders.frame();
  state.shows.length = 0;
  return { state, sliders };
}

test("a covered slider shows its newest value one time in a frame", () => {
  const { state, sliders } = ide();
  for (const p of [2, 3, 5]) { state.overrides = { p }; sliders.change(); }
  assert.ok(sliders.shown);
  sliders.frame();
  sliders.frame();
  assert.equal(state.shows.length, 1);
  assert.equal(state.shows[0].rests.get("m::j"), 10);
  sliders.built({ p: 5 });
  assert.equal(sliders.shown, false);
  assert.ok(sliders.holds, "the link is still good, and the build needs no new one");
});

test("a build of an older value does not take the picture back", () => {
  const { state, sliders } = ide();
  state.overrides = { p: 2 }; sliders.change(); sliders.frame();
  state.overrides = { p: 3 }; sliders.change(); sliders.frame();
  sliders.built({ p: 2 });
  assert.ok(sliders.shown);
  sliders.frame();
  assert.equal(state.shows.at(-1).rests.get("m::j"), 6);
});

test("another slider, a pick, and an edit end the link", () => {
  for (const change of [(s) => { s.overrides = { p: 2, size: 5 }; },
    (s) => { s.overrides = { p: 2, style: "wide" }; }, (s) => { s.program = "b"; }]) {
    const { state, sliders } = ide();
    const marks = state.marks;
    change(state);
    assert.equal(sliders.holds, false);
    sliders.change();
    sliders.frame();
    assert.equal(sliders.shown, false);
    assert.equal(state.shows.length, 0, "the viewport shows no half of a change");
    assert.ok(state.marks > marks, "the marks of the sliders go");
  }
});

test("a pick that the link follows keeps the link, and shows its option", () => {
  const { state, sliders } = ide({ sliders: ["p", "style"], joints: [], picks: { style: { plain: [1, 0, 0], wide: [4, 0, 0] } },
    program: { ...tint, params: ["p", "t", "style.0"], steps: [["param", 0], ["param", 2], ["mul", 0, 1]], outputs: [2] },
    materials: { paint: { pbr: [], constants: [[0, 0, 0]], marks: [] } } });
  state.overrides = { style: "wide" };
  sliders.change();
  sliders.frame();
  assert.ok(sliders.shown);
  assert.deepEqual(state.shows.at(-1).materials[0].constants, [[0, 0, 4]]);
  sliders.built({});
  assert.ok(sliders.shown, "the build of the other option does not take the picture back");
  sliders.built({ style: "wide" });
  assert.equal(sliders.shown, false);
  assert.ok(sliders.holds);
  state.overrides = { style: "mud" };
  sliders.change();
  sliders.frame();
  assert.equal(sliders.shown, false, "an option that the link does not know waits for the build");
});

test("a link that ends while the screen is ahead says so one time", () => {
  for (const end of [(s) => s.change(), (s) => s.built({}), (s) => s.take(null)]) {
    const { state, sliders } = ide();
    state.overrides = { p: 2 }; sliders.change(); sliders.frame();
    state.overrides = { p: 2, style: "wide" };
    end(sliders);
    sliders.change();
    assert.equal(state.left, 1);
  }
  const { state, sliders } = ide();
  state.overrides = { p: 2 }; sliders.change(); sliders.frame(); sliders.built({ p: 2 });
  state.program = "b"; sliders.change();
  assert.equal(state.left, 0, "the screen shows the build");
});

test("a number that the viewport cannot write waits for the build", () => {
  const { state, sliders } = ide();
  state.refuse = true;
  state.overrides = { p: 2 }; sliders.change(); sliders.frame();
  assert.equal(sliders.shown, false);
});

test("the link names the materials that it paints, while the screen has the newest numbers", () => {
  const { state, sliders } = ide({ joints: [], program: { ...link().program, outputs: [0] },
    materials: { paint: { pbr: [], constants: [[0, 0, 0]], marks: [] } } });
  assert.deepEqual(sliders.painted, ["paint"]);
  state.overrides = { p: 2 };
  assert.equal(sliders.painted, null, "the next frame writes it");
  sliders.change();
  assert.equal(sliders.frame(), true);
  assert.equal(sliders.frame(), false);
  assert.deepEqual(sliders.painted, ["paint"]);
  sliders.built({ p: 2 });
  assert.deepEqual(sliders.painted, ["paint"], "the build has the same numbers");
  state.refuse = true;
  state.overrides = { p: 3 };
  sliders.change();
  assert.equal(sliders.frame(), false);
  assert.equal(sliders.painted, null, "the viewport refused it");
  assert.equal(ide().sliders.painted, null, "a slider of this link moves a joint too");
});

// ---- the viewport ----------------------------------------------------------------

async function painted() {
  const material = { pbr: { name: "paint", pbrMetallicRoughness: {
    baseColorFactor: [0.5, 0.25, 0.1, 1], metallicFactor: 0.1, roughnessFactor: 0.8 } } };
  const pos = new Float32Array([0, 0, 0, 1, 0, 0, 0, 0, 1]);
  const normal = new Float32Array([0, -1, 0, 0, -1, 0, 0, -1, 0]);
  const data = new Uint8Array(84);
  data.set(new Uint8Array(pos.buffer), 0);
  data.set(new Uint8Array(normal.buffer), 36);
  data.set(new Uint8Array(new Uint32Array([0, 1, 2]).buffer), 72);
  const snapshot = { data, manifest: { aitna_three: 5, shape: "m", kernels: "", textures: [],
    materials: { paint: material },
    parts: [{ id: "m::a", name: "m__a", materials: ["paint"], geometry: { key: "g", vertices: 3,
      indices: 3, index: 72, groups: [{ start: 0, count: 3, material: 0 }],
      attributes: [{ name: "position", size: 3, offset: 0 }, { name: "normal", size: 3, offset: 36 }] } }] } };
  const scene = new DirectScene();
  const built = await scene.build(snapshot);
  scene.commit(built);
  const meshOf = (b) => [b.partMeshes.get("m__a")[0].material].flat()[0];
  return { scene, snapshot, meshOf, mat: meshOf(built) };
}

test("the viewport writes all numbers or none", async () => {
  const { scene, mat } = await painted();
  assert.ok(mat instanceof THREE.Material);
  const green = [["pbrMetallicRoughness", "baseColorFactor", 1], 0.75];
  assert.ok(scene.adjust([{ name: "paint", pbr: [green], constants: [], marks: [] }]));
  assert.equal(mat.color.g, 0.75);
  assert.equal(scene.adjust([{ name: "paint", pbr: [[green[0], 0.1], [["unknown"], 1]], constants: [], marks: [] }]), false);
  assert.equal(scene.adjust([{ name: "paint", pbr: [], constants: [[0, 0, 1]], marks: [] }]), false);
  assert.equal(mat.color.g, 0.75);
});

test("a material with new numbers is no resource of a later build", async () => {
  const { scene, snapshot, meshOf, mat } = await painted();
  scene.adjust([{ name: "paint", pbr: [[["pbrMetallicRoughness", "baseColorFactor", 1], 0.75]], constants: [], marks: [] }]);
  const again = await scene.build(snapshot);
  assert.notEqual(meshOf(again), mat);
  assert.equal(meshOf(again).color.g, 0.25, "the build shows its own value");
});
