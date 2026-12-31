import assert from "node:assert/strict";
import { test } from "node:test";
import * as THREE from "three";
import { DirectScene } from "../../shared/three-target.js";

const CLAY = { pbr: { name: "clay", pbrMetallicRoughness: {
  baseColorFactor: [0.5, 0.25, 0.1, 1], metallicFactor: 0.1, roughnessFactor: 0.8 } } };

// A snapshot of one-triangle parts, as `realize/three.rs` writes it. `known` leaves
// out the bytes, as the core does.
function snapshot(parts, { materials = { clay: CLAY }, textures = [], known = [] } = {}) {
  const bytes = [];
  const push = (typed) => {
    while (bytes.length % 4) bytes.push(0);
    const at = bytes.length;
    bytes.push(...new Uint8Array(typed.buffer));
    return at;
  };
  const manifest = {
    aitna_three: 3, shape: "mini", kernels: "", materials,
    textures: textures.map((t) => (known.includes(t.key) ? t
      : { ...t, offset: push(new Uint8Array([137, 80, 78, 71])), length: 4 })),
    parts: parts.map(({ id, size = 1, material = "clay", extra = [] }) => {
      const key = `${id}/${size}`;
      const geometry = { key, vertices: 3, indices: 3,
        groups: [{ start: 0, count: 3, material: 0 }] };
      if (!known.includes(key)) {
        geometry.attributes = [
          ["position", 3, [0, 0, 0, size, 0, 0, 0, 0, 1]],
          ["normal", 3, [0, -1, 0, 0, -1, 0, 0, -1, 0]], ...extra,
        ].map(([name, n, v]) => ({ name, size: n, offset: push(new Float32Array(v)) }));
        geometry.index = push(new Uint32Array([0, 1, 2]));
      }
      return { id, name: id.replaceAll("::", "__"), geometry, materials: [material] };
    }),
  };
  return { manifest, data: new Uint8Array(bytes) };
}

const meshOf = (built, name) => built.partMeshes.get(name)[0];
const disposals = (thing) => {
  let n = 0;
  thing.addEventListener("dispose", () => { n++; });
  return () => n;
};

test("a snapshot becomes Z-up meshes with the normals of the core", async () => {
  const built = await new DirectScene().build(snapshot([{ id: "mini::slab" }, { id: "mini::b" }]));
  assert.equal(built.root.children.length, 2);
  const mesh = meshOf(built, "mini__slab");
  assert.equal(mesh.userData.partId, "mini::slab");
  assert.deepEqual([...mesh.geometry.getAttribute("position").array], [0, 0, 0, 1, 0, 0, 0, 0, 1]);
  assert.deepEqual([...mesh.geometry.getAttribute("normal").array.slice(0, 3)], [0, -1, 0]);
  assert.equal(mesh.material.name, "clay");
  assert.equal(mesh.material.roughness, 0.8);
  assert.equal(mesh.material, meshOf(built, "mini__b").material, "one material for one record");
});

test("an edit replaces the changed part and releases only what nothing uses", async () => {
  const scene = new DirectScene();
  const first = await scene.build(snapshot([{ id: "a" }, { id: "b" }]));
  scene.commit(first);
  const [a, b] = ["a", "b"].map((n) => meshOf(first, n).geometry);
  const [freedA, freedB] = [disposals(a), disposals(b)];
  const second = await scene.build(
    snapshot([{ id: "a" }, { id: "b", size: 2 }], { known: scene.known() }));
  assert.equal(second.reused, 1);
  assert.equal(second.fresh, false, "no new material, so no shader to compile");
  assert.equal(meshOf(second, "a").geometry, a);
  assert.equal(freedB(), 0, "the old model is on screen until the commit");
  scene.commit(second);
  assert.deepEqual([freedA(), freedB()], [0, 1]);
  assert.equal(meshOf(second, "a").material, meshOf(first, "a").material);
  scene.clear();
  assert.equal(freedA(), 1);
  assert.deepEqual(scene.known(), []);
});

test("a build that a newer one replaces releases its own resources alone", async () => {
  const scene = new DirectScene();
  const first = await scene.build(snapshot([{ id: "a" }]));
  scene.commit(first);
  const late = await scene.build(snapshot([{ id: "a" }, { id: "b" }], { known: scene.known() }));
  const [keep, drop] = ["a", "b"].map((n) => disposals(meshOf(late, n).geometry));
  scene.abandon(late);
  assert.deepEqual([keep(), drop()], [0, 1]);
});

test("a texture keeps its UV set, sampler and colour space, and decodes once", async () => {
  const map = (texCoord = 0) => ({ index: 0, texCoord });
  const painted = { pbr: { name: "painted", pbrMetallicRoughness: {
    baseColorTexture: map(1), metallicRoughnessTexture: map() }, normalTexture: map() } };
  const uv = [0, 1, 1, 1, 0, 0];
  const parts = [{ id: "a", material: "painted", extra: [["uv", 2, uv], ["uv1", 2, uv],
    ["tangent", 4, [1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1]]] }];
  const input = { materials: { painted }, textures: [{ key: "t", sampler: 2, mime: "image/png" }] };
  let decoded = 0;
  let closed = 0;
  const scene = new DirectScene({ decodeImage: async (blob) => {
    assert.equal(blob.type, "image/png");
    decoded++;
    return { width: 4, height: 4, close: () => { closed++; } };
  } });
  const built = await scene.build(snapshot(parts, input));
  scene.commit(built);
  const { material } = meshOf(built, "a");
  assert.equal(material.map.channel, 1);
  assert.equal(material.map.flipY, false);
  assert.equal(material.map.colorSpace, THREE.SRGBColorSpace);
  assert.equal(material.map.magFilter, THREE.NearestFilter);
  assert.equal(material.metalnessMap, material.roughnessMap);
  assert.equal(material.normalMap.colorSpace, THREE.NoColorSpace);
  // the next build has the image already, and keeps the textures of the material
  const freed = disposals(material.map);
  const again = await scene.build(snapshot(parts, { ...input, known: scene.known() }));
  scene.commit(again);
  assert.deepEqual([decoded, closed, freed()], [1, 0, 0]);
  scene.clear();
  assert.deepEqual([closed, freed()], [1, 1]);
});

test("glass and light read the extensions as GLTFLoader does", async () => {
  const rec = { pbr: { alphaMode: "BLEND", emissiveFactor: [1, 0.5, 0],
    pbrMetallicRoughness: { baseColorFactor: [1, 1, 1, 0.4], metallicFactor: 0 },
    extensions: { KHR_materials_transmission: { transmissionFactor: 0.9 },
      KHR_materials_ior: { ior: 1.45 }, KHR_materials_emissive_strength: { emissiveStrength: 3 } } } };
  const built = await new DirectScene().build(
    snapshot([{ id: "a", material: "glass" }], { materials: { glass: rec } }));
  const { material } = meshOf(built, "a");
  assert.ok(material.isMeshPhysicalMaterial);
  assert.deepEqual([material.transmission, material.ior, material.opacity, material.transparent,
    material.depthWrite, material.emissiveIntensity], [0.9, 1.45, 0.4, true, false, 3]);
});

test("two patterns of one shape share a program, and differ in their numbers", async () => {
  const rec = (n) => ({ ...CLAY, shader: { glsl: "#define AITNA_BASE_COLOUR\n", channels: ["base_colour"],
    inputs: ["P"], constants: [[n, 0, 0, 1]] } });
  const at = [["aitnaP", 3, [0, 0, 0, 1, 0, 0, 0, 0, 1]]];
  const built = await new DirectScene().build(snapshot([
    { id: "a", material: "x", extra: at }, { id: "b", material: "y", extra: at },
  ], { materials: { x: rec(1), y: rec(2) } }));
  const [x, y] = ["a", "b"].map((n) => meshOf(built, n).material);
  assert.notEqual(x, y);
  assert.equal(x.customProgramCacheKey(), y.customProgramCacheKey());
  const shader = { uniforms: {}, ...THREE.ShaderLib.standard };
  y.onBeforeCompile(shader);
  assert.equal(shader.uniforms.aitnaK.value[0].x, 2);
  assert.match(shader.vertexShader, /vAitnaP = aitnaP;/);
  assert.match(shader.fragmentShader, /aitnaSurface\(vAitnaP, /);
});

test("a malformed snapshot is refused and releases what it made", async () => {
  const scene = new DirectScene();
  const refuse = async (change, why) => {
    const s = snapshot([{ id: "a" }, { id: "b" }]);
    change(s);
    await assert.rejects(() => scene.build(s), why);
  };
  await refuse((s) => { s.manifest.aitna_three = 2; }, /unsupported scene manifest/);
  await refuse((s) => { s.manifest.parts[1].id = "a"; }, /duplicate/);
  await refuse((s) => { s.manifest.parts[1].geometry.index = 1e6; }, /buffer range/);
  await refuse((s) => { s.manifest.parts[1].geometry.vertices = 2; }, /invalid index/);
  await refuse((s) => { s.manifest.parts[1].geometry.groups[0].count = 0; }, /incomplete/);
  await refuse((s) => { s.manifest.parts[1].geometry.groups[0].material = 5; }, /material group/);
  await refuse((s) => { delete s.manifest.parts[1].geometry.attributes; }, /missing geometry of b/);
  assert.deepEqual(scene.known(), []);
});

test("a snapshot with no raster keeps the raster on screen where the UV fits", async () => {
  const uv = ["uv", 2, [0, 1, 1, 1, 0, 0]];
  const textured = { pbr: { name: "painted", pbrMetallicRoughness: {
    baseColorTexture: { index: 0, texCoord: 0 } } } };
  const bare = { pbr: { name: "painted", pbrMetallicRoughness: { baseColorFactor: [1, 0, 0, 1] } } };
  let closed = 0;
  const scene = new DirectScene({ decodeImage: async () => ({ width: 4, height: 4, close: () => { closed++; } }) });
  const first = await scene.build(snapshot([{ id: "a", material: "painted", extra: [uv] }],
    { materials: { painted: textured }, textures: [{ key: "t", sampler: 2, mime: "image/png" }] }));
  scene.commit(first);
  const old = meshOf(first, "a").material;
  const parts = [{ id: "a", size: 2, material: "painted", extra: [uv] },
    { id: "b", size: 2, material: "painted" }];
  const input = { materials: { painted: bare } };
  const next = snapshot(parts, input);
  next.manifest.parts[0].inside = [{ start: 0, count: 3, material: "painted" }];
  const live = await scene.build(next, { keepRasters: true });
  assert.equal(meshOf(live, "a").material, old);
  assert.equal(meshOf(live, "a").userData.inside[0].material, old, "the cut face of the x-ray keeps it too");
  assert.notEqual(meshOf(live, "b").material, old, "a part with no UV cannot show the raster");
  scene.commit(live);
  assert.equal(closed, 0);
  assert.ok(old.map.image, "the texture and its image stay");
  const plain = await scene.build(snapshot(parts, input));
  assert.equal(meshOf(plain, "a").material.map, null);
  scene.commit(plain);
  assert.equal(closed, 1);
});
