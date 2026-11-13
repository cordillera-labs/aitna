/**
 * Live Three.js realization target. Aitna/Wasm sends baked images, UVs and
 * geometry directly; GLB serialization and GLTFLoader are never involved.
 * Texture channel semantics follow the existing GLB material rasterizer.
 */
import * as THREE from "three";

function finite(value, label) {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error("three: invalid " + label);
  }
  return value;
}

function validRange(offset, count, total, label) {
  if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(count)
      || offset < 0 || count < 0 || offset + count > total) {
    throw new Error("three: invalid " + label + " buffer range");
  }
}

function colorFactor(values, fallback, label) {
  const nums = Array.isArray(values) ? values : fallback;
  if (nums.length < 3) throw new Error("three: missing " + label);
  return new THREE.Color().setRGB(
    ...nums.slice(0, 3).map((x) => finite(x, label)),
    THREE.LinearSRGBColorSpace,
  );
}

function materialsFromGltf(record, getTexture) {
  const pbr = record.pbrMetallicRoughness || record.pbr || {};
  const base = pbr.baseColorFactor || pbr.base_color || [0.72, 0.72, 0.74, 1];
  const alpha = finite(
    record.alphaMode === "BLEND" ? (base[3] ?? 1) : (pbr.alpha ?? base[3] ?? 1),
    "opacity",
  );
  const transmission = finite(
    record.extensions?.KHR_materials_transmission?.transmissionFactor
      ?? pbr.transmission ?? 0, "transmission",
  );
  if (transmission !== 0) {
    throw new Error("three: transmissive material " + record.name + " needs a separate lowering");
  }
  const mat = new THREE.MeshStandardMaterial({
    name: String(record.name || "aitna_default"),
    color: colorFactor(base, [0.72, 0.72, 0.74], "base color"),
    metalness: finite(pbr.metallicFactor ?? pbr.metallic ?? 0, "metalness"),
    roughness: finite(pbr.roughnessFactor ?? pbr.roughness ?? 0.85, "roughness"),
    opacity: alpha,
    transparent: record.alphaMode === "BLEND" || alpha < 1,
  });
  const emission = record.emissiveFactor || pbr.emission_color;
  if (Array.isArray(emission)) {
    mat.emissive = colorFactor(emission, [0, 0, 0], "emission color");
    mat.emissiveIntensity = finite(
      record.extensions?.KHR_materials_emissive_strength?.emissiveStrength
        ?? pbr.emission_strength ?? 1, "emission strength",
    );
  }
  if (pbr.baseColorTexture) mat.map = getTexture(pbr.baseColorTexture, "color");
  if (pbr.metallicRoughnessTexture) {
    mat.metalnessMap = getTexture(pbr.metallicRoughnessTexture, "data");
    mat.roughnessMap = getTexture(pbr.metallicRoughnessTexture, "data");
  }
  if (record.normalTexture) mat.normalMap = getTexture(record.normalTexture, "data");
  if (record.emissiveTexture) {
    mat.emissiveMap = getTexture(record.emissiveTexture, "color");
    // glTF uses white when emission comes exclusively from its texture.
    if (!emission) mat.emissive.setRGB(1, 1, 1, THREE.LinearSRGBColorSpace);
  }
  return mat;
}

/**
 * Release a replaced direct scene, including its decoded ImageBitmap memory.
 * Never close a bitmap while a material still references its texture.
 */
export function disposeDirectThreeScene(root) {
  if (!root) return;
  const seen = new Set();
  root.traverse((o) => {
    if (!o.isMesh) return;
    if (o.geometry && !seen.has(o.geometry)) {
      o.geometry.dispose();
      seen.add(o.geometry);
    }
    for (const m of (Array.isArray(o.material) ? o.material : [o.material])) {
      if (!m || seen.has(m)) continue;
      seen.add(m);
      for (const slot of ["map", "metalnessMap", "roughnessMap", "normalMap", "emissiveMap"]) {
        const tex = m[slot];
        if (tex && !seen.has(tex)) {
          tex.dispose();
          seen.add(tex);
        }
      }
      m.dispose();
    }
  });
  for (const tex of root.userData.directTextures?.values() || []) {
    if (!seen.has(tex)) tex.dispose();
  }
  for (const bitmap of root.userData.directBitmaps || []) bitmap.close?.();
}

/**
 * @param {{manifest:object,positions:Float32Array,indices:Uint32Array,
 *          uvs:Float32Array,textureBytes:Uint8Array}} data
 * @param {{decodeImage?:(blob:Blob)=>Promise<ImageBitmap>}} options
 * @returns {Promise<{root:THREE.Group,partMeshes:Map<string,THREE.Mesh[]>,bytes:number}>}
 */
export async function buildDirectThreeScene(data, options = {}) {
  const { manifest, positions, indices, uvs, textureBytes } = data || {};
  if (manifest?.aitna_three !== 2 || !Array.isArray(manifest.parts)
      || !Array.isArray(manifest.textures)) {
    throw new Error("three: unsupported scene manifest");
  }
  if (!(positions instanceof Float32Array) || !(indices instanceof Uint32Array)
      || !(uvs instanceof Float32Array) || !(textureBytes instanceof Uint8Array)
      || positions.length % 3 !== 0) {
    throw new Error("three: malformed geometry or texture buffers");
  }
  const layers = manifest.uv_layers;
  const totalVertices = positions.length / 3;
  if (!Number.isSafeInteger(layers) || layers < 1 || layers > 4
      || uvs.length !== layers * totalVertices * 2) {
    throw new Error("three: invalid UV layer layout");
  }
  const root = new THREE.Group();
  root.userData.directThree = true;
  root.userData.directBitmaps = [];
  const partMeshes = new Map();
  try {
    // Retain the raw texel transfer semantics of glTF's ImageBitmapLoader:
    // shader texture color spaces, not the browser decoder, determine decoding.
    const decoder = options.decodeImage || ((blob) => createImageBitmap(blob, {
      colorSpaceConversion: "none", premultiplyAlpha: "none", imageOrientation: "none",
    }));
    const bitmaps = [];
    for (const tex of manifest.textures) {
      validRange(tex.offset, tex.length, textureBytes.length, "image");
      if (!["image/png", "image/jpeg"].includes(tex.mime) || tex.length === 0) {
        throw new Error("three: unsupported image payload");
      }
      if (![0, 1, 2, 3].includes(tex.sampler)) {
        throw new Error("three: unsupported image sampler");
      }
      const blob = new Blob(
        [textureBytes.subarray(tex.offset, tex.offset + tex.length)],
        { type: tex.mime },
      );
      const bitmap = await decoder(blob);
      if (!bitmap || !(bitmap.width > 0) || !(bitmap.height > 0)) {
        throw new Error("three: failed to decode image");
      }
      root.userData.directBitmaps.push(bitmap);
      bitmaps.push(bitmap);
    }
    const textureCache = new Map();
    const getTexture = (info, colorKind) => {
      const index = info?.index;
      const channel = info?.texCoord ?? 0;
      if (!Number.isSafeInteger(index) || index < 0 || index >= bitmaps.length
          || !Number.isSafeInteger(channel) || channel < 0 || channel >= layers
          || info.extensions?.KHR_texture_transform) {
        throw new Error("three: unsupported texture reference or UV set");
      }
      const key = index + "/" + channel + "/" + colorKind;
      let texture = textureCache.get(key);
      if (!texture) {
        const spec = manifest.textures[index];
        texture = new THREE.Texture(bitmaps[index]);
        texture.flipY = false; // GLB UV convention is already in the payload.
        texture.channel = channel;
        texture.colorSpace = colorKind === "color" ? THREE.SRGBColorSpace : THREE.NoColorSpace;
        texture.wrapS = texture.wrapT = spec.sampler % 2
          ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
        texture.magFilter = spec.sampler >= 2 ? THREE.NearestFilter : THREE.LinearFilter;
        texture.needsUpdate = true;
        textureCache.set(key, texture);
      }
      return texture;
    };
    // Keep shared texture references reachable for disposal even if an
    // exception occurs partway through material/geometry construction.
    root.userData.directTextures = textureCache;
    const seen = new Set();
    for (const part of manifest.parts) {
      if (typeof part.id !== "string" || seen.has(part.id)) {
        throw new Error("three: duplicate or invalid part ID");
      }
      seen.add(part.id);
      validRange(part.vertex_offset, part.vertex_count, totalVertices, "vertex");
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
      for (let layer = 0; layer < layers; layer++) {
        const off = (layer * totalVertices + part.vertex_offset) * 2;
        const attribute = new THREE.BufferAttribute(uvs.subarray(
          off, off + part.vertex_count * 2,
        ), 2);
        geometry.setAttribute(layer === 0 ? "uv" : "uv" + layer, attribute);
      }
      let total = 0;
      for (const group of part.groups) {
        validRange(group.start, group.count, part.index_count, "group");
        if (!Number.isSafeInteger(group.material) || group.material < 0
            || group.material >= part.materials.length || group.count % 3 !== 0
            || group.start !== total) {
          throw new Error("three: invalid material group on " + part.id);
        }
        geometry.addGroup(group.start, group.count, group.material);
        total += group.count;
      }
      if (total !== part.index_count) {
        throw new Error("three: incomplete material groups on " + part.id);
      }
      geometry.computeVertexNormals();
      geometry.computeBoundingBox();
      geometry.computeBoundingSphere();
      const materials = part.materials.map((mat) => materialsFromGltf(mat, getTexture));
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
    return {
      root, partMeshes,
      bytes: positions.byteLength + indices.byteLength + uvs.byteLength + textureBytes.byteLength,
    };
  } catch (error) {
    disposeDirectThreeScene(root);
    throw error;
  }
}
