import assert from "node:assert/strict";
import { test } from "node:test";
import { buildDirectThreeScene } from "../../src/three-target.js";

function fixture() {
  return {
    manifest: {
      aitna_three: 1,
      shape: "mini",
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
            pbr: { base_color: [0.5, 0.25, 0.1, 1], metallic: 0.1, roughness: 0.8 },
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
            pbr: { base_color: [0.2, 0.6, 0.9, 1], metallic: 0, roughness: 0.6 },
          }],
        },
      ],
    },
    positions: new Float32Array([
      0, 0, 0,   1, 0, 0,   0, 0, 1,
      2, 0, 0,   3, 0, 0,   2, 0, 1,
    ]),
    indices: new Uint32Array([0, 1, 2, 0, 1, 2]),
  };
}

test("direct scene constructs named Z-up meshes from transferable buffers", () => {
  const data = fixture();
  const { root, partMeshes, bytes } = buildDirectThreeScene(data);
  assert.equal(root.children.length, 2);
  assert.equal(partMeshes.get("mini__slab").length, 1);
  assert.equal(root.children[0].userData.partId, "mini::slab");
  assert.deepEqual(Array.from(root.children[0].geometry.getAttribute("position").array),
    [0, 0, 0, 1, 0, 0, 0, 0, 1]);
  assert.deepEqual(Array.from(root.children[1].geometry.index.array), [0, 1, 2]);
  assert.equal(root.children[0].geometry.groups[0].count, 3);
  assert.equal(root.children[0].material.name, "clay");
  assert.equal(bytes, data.positions.byteLength + data.indices.byteLength);
  for (const mesh of root.children) {
    mesh.geometry.dispose();
    mesh.material.dispose();
  }
});

test("direct scene refuses malformed and stale-layout snapshots", () => {
  const bad = fixture();
  bad.manifest.aitna_three = 2;
  assert.throws(() => buildDirectThreeScene(bad), /unsupported scene manifest/);
  const badIndex = fixture();
  badIndex.indices[0] = 42;
  assert.throws(() => buildDirectThreeScene(badIndex), /invalid index/);
  const badRange = fixture();
  badRange.manifest.parts[1].vertex_offset = 99;
  assert.throws(() => buildDirectThreeScene(badRange), /vertex buffer range/);
  const badGroup = fixture();
  badGroup.manifest.parts[1].groups[0].material = 5;
  assert.throws(() => buildDirectThreeScene(badGroup), /material group/);
});

test("direct scene refuses unsupported material semantics", () => {
  const bad = fixture();
  bad.manifest.parts[0].materials[0].pbr.transmission = 0.3;
  assert.throws(() => buildDirectThreeScene(bad), /transmissive material/);
});
