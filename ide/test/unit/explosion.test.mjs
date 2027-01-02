/** The pieces of a `break` take the numbers of the model on screen (`shared/explosion.js`, `DirectScene.lend`). */
import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import * as THREE from "three";
import { Explosion } from "../../shared/explosion.js";
import { DirectScene } from "../../shared/three-target.js";

// `Explosion` makes its slider with these alone.
beforeEach(() => {
  globalThis.document = { createElement: () => ({ setAttribute() {}, addEventListener() {}, replaceChildren() {},
    append() {}, style: { setProperty() {} }, classList: { add() {}, toggle() {} } }) };
});

const pbr = (rgb, more) => ({ pbr: { pbrMetallicRoughness: { baseColorFactor: [...rgb, 1], metallicFactor: 0,
  roughnessFactor: 0.5, ...more } } });
const GREEN = [0.25, 0.5, 0.125], NAVY = [0, 0.125, 0.5];
// one mask, of a white stencil
const MARKS = { uv: "uv", masks: [{ index: 0 }], rows: [[1, 1, 1, 0.5], [0, 0, 0, 0]] };

// The model of a crate: `paint`, a stencil over the paint, and oak with a pattern.
async function crate(rgb = GREEN) {
  const materials = { paint: pbr(rgb), stencil: { ...pbr(rgb), marks: MARKS },
    oak: { ...pbr([1, 1, 1]), shader: { glsl: "", channels: ["base_colour"], inputs: [], constants: [[1, 1, 1, 1]] } } };
  const data = new Uint8Array(new Float32Array([0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0]).buffer);
  new Uint32Array(data.buffer, 36, 3).set([0, 0, 0]);
  const closed = [];
  const scene = new DirectScene({ decodeImage: async () => ({ width: 1, height: 1, close: () => closed.push("model") }) });
  const built = await scene.build({ data, manifest: { aitna_three: 5, shape: "crate", kernels: "", materials,
    textures: [{ key: "t", sampler: 1, mime: "image/png", offset: 0, length: 4 }],
    parts: Object.keys(materials).map((name) => ({ id: name, name, materials: [name], geometry: { key: name, vertices: 3,
      indices: 3, index: 36, groups: [{ start: 0, count: 3, material: 0 }],
      attributes: [{ name: "position", size: 3, offset: 0 }] } })) } });
  scene.commit(built);
  const adjust = (to, ink) => scene.adjust(["paint", "stencil"].map((name) => ({ name, constants: [],
    marks: name === "stencil" && ink ? ink.map((x, i) => [0, i, x]) : [],
    pbr: to.map((x, i) => [["pbrMetallicRoughness", "baseColorFactor", i], x]) })));
  return { scene, adjust, closed };
}

// The same materials as `GLTFLoader` reads them from the file of the pieces.
function loaded() {
  const material = (name, rgb, map = null) => {
    const m = new THREE.MeshStandardMaterial({ name, map, roughness: 0.5, metalness: 0 });
    m.color.setRGB(...rgb, THREE.LinearSRGBColorSpace);
    return m;
  };
  return { paint: material("paint", GREEN), stencil: material("stencil", [1, 1, 1], new THREE.Texture()),
    oak: material("oak", [1, 1, 1], new THREE.Texture()) };
}

const rgbOf = (m) => m.color.toArray();

test("a material of the pieces takes the numbers of its name, and a pattern has none to give", async () => {
  const { scene, adjust, closed } = await crate();
  const { paint, stencil, oak } = loaded();
  adjust(NAVY);
  assert.equal(scene.lend("oak", oak), null, "a pattern is a shader in the model and a raster in the file");
  assert.equal(scene.lend("rope", paint), null, "the model has no such material");
  assert.equal(scene.lend("paint", oak), null, "a raster stands for the colour");
  const raster = stencil.map;
  let freed = 0;
  raster.addEventListener("dispose", () => { freed++; });
  for (const m of [paint, stencil]) scene.lend(m.name, m)();
  assert.deepEqual([rgbOf(paint), rgbOf(stencil), freed], [NAVY, NAVY, 1]);
  assert.equal(stencil.map, null, "the raster with the old paint is gone");
  const { version } = stencil;
  const shader = { ...THREE.ShaderLib.standard, uniforms: {} };
  stencil.onBeforeCompile(shader);
  const row = shader.uniforms.aitnaMarkRows.value[0];
  assert.deepEqual(row.toArray(), [1, 1, 1, 0.5]);
  adjust(GREEN, [0.5, 0.25, 0]);
  scene.lend("stencil", stencil)();
  assert.deepEqual([rgbOf(stencil), row.toArray(), stencil.version], [GREEN, [0.5, 0.25, 0, 0.5], version],
    "the next colours need no new shader");
  assert.match(shader.fragmentShader, /aitnaKeep_ \* diffuseColor\.rgb \+ aitnaW\[0\] \* aitnaMarkRows\[0\]\.rgb/);
  scene.clear();
  assert.deepEqual(closed, [], "the pieces still show the picture of the stencil");
});

// An explosion whose requests the test answers with a file, by a stand-in for `GLTFLoader`.
async function pulled() {
  const model = await crate();
  const { GLTFLoader } = await import("three/addons/loaders/GLTFLoader.js");
  GLTFLoader.prototype.parseAsync = async (materials) => {
    const root = new THREE.Group();
    const node = new THREE.Group();
    node.userData.aitna_break = 0;
    for (const m of Object.values(materials)) node.add(new THREE.Mesh(new THREE.BufferGeometry(), m));
    root.add(node);
    return { scene: root };
  };
  const answers = [], reads = [];
  const pieces = new Explosion({ scene: new THREE.Scene(), bar: { replaceChildren() {} }, cancel() {},
    restOf: () => null, lend: (name, m) => model.scene.lend(name, m),
    request: (sent) => new Promise((resolve) => { answers.push(resolve); reads.push(sent); }) });
  return { ...model, pieces, answers, reads };
}
const PAINTED = ["paint", "stencil"];
const settled = () => new Promise((r) => setTimeout(r));

test("new paint is on the pieces at once, and nothing breaks again", async () => {
  const { pieces, answers, adjust } = await pulled();
  pieces.program([["box"]], "green");
  pieces.value = 0.5;
  pieces.idle();
  const file = loaded();
  answers[0](file);
  await settled();
  assert.ok(pieces.ready);
  adjust(NAVY);
  pieces.program([["box"]], "navy", PAINTED);
  assert.ok(pieces.ready, "the pieces are those of the new program");
  assert.deepEqual([rgbOf(file.paint), rgbOf(file.stencil), rgbOf(file.oak)], [NAVY, NAVY, [1, 1, 1]]);
  await pieces.idle();
  assert.equal(answers.length, 1);

  pieces.program([["box"]], "other cracks");
  assert.equal(pieces.ready, false);
  assert.equal(answers.length, 2, "another pattern of cracks needs new pieces");
});

test("a pick while the pieces are made is on them when they come", async () => {
  const { pieces, answers, adjust } = await pulled();
  pieces.program([["box"]], "green");
  pieces.idle();
  adjust(NAVY);
  pieces.program([["box"]], "navy", PAINTED);
  const file = loaded();
  answers[0](file);
  await settled();
  assert.ok(pieces.ready);
  assert.deepEqual(rgbOf(file.paint), NAVY);
  assert.equal(answers.length, 1);
});

test("a material that cannot take its numbers breaks the pieces again", async () => {
  const { pieces, answers, adjust } = await pulled();
  pieces.program([["box"]], "green");
  pieces.value = 0.5;
  pieces.idle();
  const file = loaded();
  answers[0](file);
  await settled();
  adjust(NAVY);
  pieces.program([["box"]], "navy", [...PAINTED, "oak"]);
  assert.equal(pieces.ready, false);
  assert.deepEqual(rgbOf(file.paint), GREEN, "all of the materials change, or none");
  assert.equal(answers.length, 2);
});

test("a request that reads a newer program makes the pieces of that program, one time", async () => {
  const { pieces, answers, reads } = await pulled();
  pieces.program([["box"]], "first");
  pieces.value = 0.5;
  pieces.idle();
  pieces.program([["box"]], "second");           // the compiler still loads
  reads[0]();
  answers[0](loaded());
  await settled();
  assert.ok(pieces.ready);
  assert.equal(answers.length, 1);
});
