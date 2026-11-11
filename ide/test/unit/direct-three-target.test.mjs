import assert from "node:assert/strict";
import { test } from "node:test";
import * as THREE from "three";
import { buildDirectThreeScene, disposeDirectThreeScene } from "../../src/three-target.js";

function fixture() {
  return {
    manifest: {
      aitna_three: 2,
      shape: "mini",
      uv_layers: 1,
      textures: [],
      parts: [
        {
          id: "mini::slab",
          name: "mini__slab",
          owner: null,
          vertex_offset: 0, vertex_count: 3,
          index_offset: 0, index_count: 3,
          groups: [{ start: 0, count: 3, material: 0 }],
          materials: [{
            name: "clay",
            pbrMetallicRoughness: {
              baseColorFactor: [0.5, 0.25, 0.1, 1],
              metallicFactor: 0.1,
              roughnessFactor: 0.8,
            },
          }],
        },
        {
          id: "mini::other",
          name: "mini__other",
          owner: null,
          vertex_offset: 3, vertex_count: 3,
          index_offset: 3, index_count: 3,
          groups: [{ start: 0, count: 3, material: 0 }],
          materials: [{
            name: "other",
            pbrMetallicRoughness: {
              baseColorFactor: [0.2, 0.6, 0.9, 1],
              metallicFactor: 0,
              roughnessFactor: 0.6,
            },
          }],
        },
      ],
    },
    positions: new Float32Array([
      0, 0, 0, 1, 0, 0, 0, 0, 1,
      2, 0, 0, 3, 0, 0, 2, 0, 1,
    ]),
    indices: new Uint32Array([0, 1, 2, 0, 1, 2]),
    uvs: new Float32Array([
      0, 1, 1, 1, 0, 0,
      0, 1, 1, 1, 0, 0,
    ]),
    textureBytes: new Uint8Array(0),
  };
}

test("direct scene constructs Z-up meshes, groups and UVs without GLB", async () => {
  const data = fixture();
  const { root, partMeshes, bytes } = await buildDirectThreeScene(data);
  assert.equal(root.children.length, 2);
  assert.equal(partMeshes.get("mini__slab").length, 1);
  assert.equal(root.children[0].userData.partId, "mini::slab");
  assert.deepEqual(Array.from(root.children[0].geometry.getAttribute("position").array),
    [0, 0, 0, 1, 0, 0, 0, 0, 1]);
  assert.deepEqual(Array.from(root.children[1].geometry.index.array), [0, 1, 2]);
  assert.deepEqual(Array.from(root.children[0].geometry.getAttribute("uv").array),
    [0, 1, 1, 1, 0, 0]);
  assert.equal(root.children[0].geometry.groups[0].count, 3);
  assert.equal(root.children[0].material.name, "clay");
  assert.equal(bytes, data.positions.byteLength + data.indices.byteLength + data.uvs.byteLength);
  disposeDirectThreeScene(root);
});

test("direct scene preserves texture UV channel, filtering and color spaces", async () => {
  const data = fixture();
  data.manifest.uv_layers = 2;
  data.uvs = new Float32Array([
    ...data.uvs,
    0.1, 0.2, 0.5, 0.2, 0.1, 0.8,
    0.2, 0.3, 0.6, 0.3, 0.2, 0.9,
  ]);
  data.manifest.textures = [{
    offset: 0, length: 4, mime: "image/png", sampler: 2,
  }];
  data.textureBytes = new Uint8Array([137, 80, 78, 71]);
  const material = data.manifest.parts[0].materials[0];
  material.pbrMetallicRoughness.baseColorFactor = [1, 1, 1, 1];
  material.pbrMetallicRoughness.baseColorTexture = { index: 0, texCoord: 1 };
  material.pbrMetallicRoughness.metallicRoughnessTexture = { index: 0, texCoord: 0 };
  material.normalTexture = { index: 0, texCoord: 0 };
  let closed = 0;
  let decoded = 0;
  const { root } = await buildDirectThreeScene(data, {
    decodeImage: async (blob) => {
      assert.equal(blob.type, "image/png");
      decoded++;
      return { width: 4, height: 4, close: () => { closed++; } };
    },
  });
  const mesh = root.children[0];
  assert.equal(decoded, 1, "one image is decoded once for all channels");
  assert.equal(mesh.material.map.channel, 1);
  assert.equal(mesh.material.map.flipY, false);
  assert.equal(mesh.material.map.colorSpace, THREE.SRGBColorSpace);
  assert.equal(mesh.material.map.magFilter, THREE.NearestFilter);
  assert.equal(mesh.material.metalnessMap, mesh.material.roughnessMap);
  assert.equal(mesh.material.metalnessMap.colorSpace, THREE.NoColorSpace);
  assert.equal(mesh.material.normalMap, mesh.material.roughnessMap);
  assert.deepEqual(Array.from(mesh.geometry.getAttribute("uv1").array),
    Array.from(new Float32Array([0.1, 0.2, 0.5, 0.2, 0.1, 0.8])));
  disposeDirectThreeScene(root);
  assert.equal(closed, 1, "decoded image released with old scene");
});

test("direct scene refuses malformed geometry, UVs and texture records", async () => {
  const bad = fixture();
  bad.manifest.aitna_three = 1;
  await assert.rejects(() => buildDirectThreeScene(bad), /unsupported scene manifest/);
  const badIndex = fixture();
  badIndex.indices[0] = 42;
  await assert.rejects(() => buildDirectThreeScene(badIndex), /invalid index/);
  const badRange = fixture();
  badRange.manifest.parts[1].vertex_offset = 99;
  await assert.rejects(() => buildDirectThreeScene(badRange), /vertex buffer range/);
  const badGroup = fixture();
  badGroup.manifest.parts[1].groups[0].material = 5;
  await assert.rejects(() => buildDirectThreeScene(badGroup), /material group/);
  const badUv = fixture();
  badUv.uvs = new Float32Array(2);
  await assert.rejects(() => buildDirectThreeScene(badUv), /UV layer layout/);
  const badTex = fixture();
  badTex.manifest.textures = [{ offset: 0, length: 100, mime: "image/png", sampler: 0 }];
  await assert.rejects(() => buildDirectThreeScene(badTex), /image buffer range/);
});

test("direct scene refuses unsupported material semantics", async () => {
  const bad = fixture();
  bad.manifest.parts[0].materials[0].pbrMetallicRoughness.transmission = 0.3;
  await assert.rejects(() => buildDirectThreeScene(bad), /transmissive material/);
});
