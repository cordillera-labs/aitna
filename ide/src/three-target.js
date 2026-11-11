/**
 * Direct Three.js realization target, protocol v1.
 *
 * The Rust/Wasm realizer supplies already-realized Z-up meshes, grouped by
 * semantic part ID. This adapter creates native THREE objects without GLB,
 * GLTFLoader or glTF coordinate conversions. Live deltas will extend this
 * protocol after snapshot parity is established.
 */
import * as THREE from "three";

function finite(value, label) {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error("three: invalid " + label);
  }
  return value;
}

function materialFromPbr(record) {
  const pbr = record.pbr || {};
  const base = pbr.base_color;
  if (!Array.isArray(base) || base.length < 3) {
    throw new Error("three: missing base color in " + record.name);
  }
  const color = new THREE.Color().setRGB(
    ...base.slice(0, 3).map((x) => finite(x, "base color")),
    THREE.LinearSRGBColorSpace,
  );
  const transmission = finite(pbr.transmission ?? 0, "transmission");
  if (transmission !== 0) {
    throw new Error("three: transmissive material " + record.name + " needs an explicit lowering");
  }
  const alpha = finite(pbr.alpha ?? base[3] ?? 1, "opacity");
  const material = new THREE.MeshStandardMaterial({
    name: String(record.name || "aitna_default"),
    color,
    metalness: finite(pbr.metallic ?? 0, "metalness"),
    roughness: finite(pbr.roughness ?? 0.85, "roughness"),
    opacity: alpha,
    transparent: alpha < 1,
  });
  if (Array.isArray(pbr.emission_color)) {
    const c = pbr.emission_color;
    material.emissive.setRGB(
      ...c.slice(0, 3).map((x) => finite(x, "emission color")),
      THREE.LinearSRGBColorSpace,
    );
    material.emissiveIntensity = finite(pbr.emission_strength ?? 0, "emission strength");
  }
  return material;
}

function validRange(offset, count, total, label) {
  if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(count)
      || offset < 0 || count < 0 || offset + count > total) {
    throw new Error("three: invalid " + label + " buffer range");
  }
}

/**
 * Constructs one snapshot. Caller owns resource disposal after replacing it.
 *
 * @param {{manifest:object,positions:Float32Array,indices:Uint32Array}} data
 * @returns {{root:THREE.Group,partMeshes:Map<string,THREE.Mesh[]>,bytes:number}}
 */
export function buildDirectThreeScene(data) {
  const { manifest, positions, indices } = data || {};
  if (manifest?.aitna_three !== 1 || !Array.isArray(manifest.parts)) {
    throw new Error("three: unsupported scene manifest");
  }
  if (!(positions instanceof Float32Array) || !(indices instanceof Uint32Array)
      || positions.length % 3 !== 0) {
    throw new Error("three: malformed geometry buffers");
  }
  const root = new THREE.Group();
  const partMeshes = new Map();
  const seen = new Set();
  for (const part of manifest.parts) {
    if (typeof part.id !== "string" || seen.has(part.id)) {
      throw new Error("three: duplicate or invalid part ID");
    }
    seen.add(part.id);
    validRange(part.vertex_offset, part.vertex_count, positions.length / 3, "vertex");
    validRange(part.index_offset, part.index_count, indices.length, "index");
    if (part.index_count % 3 !== 0 || !Array.isArray(part.materials)
        || part.materials.length === 0 || !Array.isArray(part.groups)) {
      throw new Error("three: malformed part " + part.id);
    }
    const vertexArray = positions.subarray(
      part.vertex_offset * 3, (part.vertex_offset + part.vertex_count) * 3,
    );
    const indexArray = indices.subarray(
      part.index_offset, part.index_offset + part.index_count,
    );
    for (const v of vertexArray) finite(v, "vertex");
    for (const i of indexArray) {
      if (i >= part.vertex_count) throw new Error("three: invalid index in " + part.id);
    }
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.BufferAttribute(vertexArray, 3));
    geometry.setIndex(new THREE.BufferAttribute(indexArray, 1));
    let groupTotal = 0;
    for (const group of part.groups) {
      validRange(group.start, group.count, part.index_count, "group");
      if (!Number.isSafeInteger(group.material) || group.material < 0
          || group.material >= part.materials.length || group.count % 3 !== 0
          || group.start !== groupTotal) {
        throw new Error("three: invalid material group on " + part.id);
      }
      geometry.addGroup(group.start, group.count, group.material);
      groupTotal += group.count;
    }
    if (groupTotal !== part.index_count) {
      throw new Error("three: incomplete material groups on " + part.id);
    }
    geometry.computeVertexNormals();
    geometry.computeBoundingBox();
    geometry.computeBoundingSphere();
    const materials = part.materials.map(materialFromPbr);
    const mesh = new THREE.Mesh(geometry, materials.length === 1 ? materials[0] : materials);
    mesh.name = part.name || part.id;
    mesh.matrixAutoUpdate = false;
    mesh.userData.partId = part.id;
    mesh.userData.partName = part.name || part.id.replaceAll("::", "__");
    root.add(mesh);
    const key = mesh.userData.partName;
    if (!partMeshes.has(key)) partMeshes.set(key, []);
    partMeshes.get(key).push(mesh);
  }
  return { root, partMeshes, bytes: positions.byteLength + indices.byteLength };
}
