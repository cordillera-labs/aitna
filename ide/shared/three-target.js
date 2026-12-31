/**
 * The DIRECT viewport: an Aitna scene snapshot as Three.js objects, with no GLB
 * between. `rust/aitna-wasm/src/realize/three.rs` makes the snapshot, and its
 * module text is the contract.
 *
 * The picture is that of the GLB viewport. So a material here reads a glTF record
 * by the rules of `GLTFLoader`, and a vertex has the normal, the tangent and the
 * UV that the GLB writer gives it. One thing differs: a procedural pattern is a
 * fragment shader, not a raster.
 *
 * Each geometry, texture and material has a KEY, a digest of its content. A
 * `DirectScene` keeps the resources that the model on screen uses. A new snapshot
 * takes them again by key, so an edit of one part uploads one part.
 */
import * as THREE from "three";

const VERSION = 5;
const GL_ATTRIBUTES = { 2: 2, 3: 3, 4: 4 };
// The distance from the centre of a pixel to each height sample, in pixels: its edge.
const STEP = "0.5";
const INPUT = { P: "aitnaP", G: "aitnaG", N: "aitnaN", U0: "uv", U1: "uv1", U2: "uv2", U3: "uv3" };

function fail(why) {
  throw new Error(`three: ${why}`);
}

function finite(value, label) {
  return typeof value === "number" && Number.isFinite(value) ? value : fail(`invalid ${label}`);
}

const linear = (rgb, label) => new THREE.Color().setRGB(
  ...rgb.slice(0, 3).map((x) => finite(x, label)), THREE.LinearSRGBColorSpace);

// ---- the pattern shader ------------------------------------------------------

// Put the pattern of a slot into the standard material. Each channel that the
// slot names takes the value of its tree in place of the factor and the raster.
function patternShader(material, { glsl, constants, inputs, channels }, kernels) {
  const has = new Set(channels);
  const type = (i) => (i.startsWith("U") ? "vec2" : "vec3");
  // the arguments of `aitnaSurface` and `aitnaHeight`, each with an offset
  const args = (offset, sign) => ["P", "G", "N", "U0", "U1", "U2", "U3"].map((i) => (
    inputs.includes(i) ? `vAitna${i}${offset ? ` ${sign} ${offset}(vAitna${i}) * reach` : ""}`
      : `${type(i)}(0.0)`)).join(", ");
  const surface = ["base_colour", "emission", "roughness", "metallic"].some((c) => has.has(c));
  const uniform = { value: constants.map((c) => new THREE.Vector4(...c)) };
  material.userData.aitnaK = uniform.value;

  material.onBeforeCompile = (shader) => {
    shader.uniforms.aitnaK = uniform;
    const varyings = inputs.map((i) => `varying ${type(i)} vAitna${i};`).join("\n");
    // Three.js declares `uv` always, and `uv1` to `uv3` for a raster that reads them.
    const attributes = inputs.filter((i) => i !== "U0").map((i) => (i.startsWith("U")
      ? `#ifndef USE_UV${i[1]}\nattribute vec2 ${INPUT[i]};\n#endif`
      : `attribute vec3 ${INPUT[i]};`)).join("\n");
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", `#include <common>\n${attributes}\n${varyings}`)
      .replace("#include <begin_vertex>", `#include <begin_vertex>\n${
        inputs.map((i) => `vAitna${i} = ${INPUT[i]};`).join("\n")}`);

    const after = (chunk, text) => {
      const at = `#include <${chunk}>`;
      if (!shader.fragmentShader.includes(at)) fail(`no shader chunk ${chunk}`);
      shader.fragmentShader = shader.fragmentShader.replace(at, `${at}\n${text}`);
    };
    after("common", `${varyings}
vec3 aitnaWP, aitnaWG, aitnaWN; vec2 aitnaWU0, aitnaWU1, aitnaWU2, aitnaWU3;
${kernels}
${glsl}`);
    // the size of one pixel in each coordinate
    after("color_fragment", `${inputs.map((i) => (
      `aitnaW${i} = max(abs(dFdx(vAitna${i})), abs(dFdy(vAitna${i})));`)).join("\n")}
vec3 aitnaBase = diffuseColor.rgb, aitnaGlow = vec3(0.0);
float aitnaRough = roughness, aitnaMetal = metalness;
${surface ? `aitnaSurface(${args("")}, aitnaBase, aitnaGlow, aitnaRough, aitnaMetal);` : ""}
diffuseColor.rgb = aitnaBase;`);
    if (has.has("roughness")) after("roughnessmap_fragment", "roughnessFactor = aitnaRough;");
    if (has.has("metallic")) after("metalnessmap_fragment", "metalnessFactor = aitnaMetal;");
    if (has.has("emission")) after("emissivemap_fragment", "totalEmissiveRadiance = aitnaGlow;");
    // The normal of the height field, from the change of the height across the pixel
    // (Mikkelsen, "Bump Mapping Unparametrized Surfaces on the GPU"). The height is in
    // metres, as the scene is. The mean of the normals of the four quarters of the
    // pixel stands for the pixel, as a mipmap of a baked normal map does; with one
    // normal a fine relief sparkles from far. A step below 10 µm reads the noise of a
    // float32, so `reach` keeps the step at that length when the camera is near.
    if (has.has("normal")) {
      after("normal_fragment_maps", `{
  // vViewPosition points to the camera, so the surface position is its negative
  vec3 sx = -dFdx(vViewPosition), sy = -dFdy(vViewPosition);
  float reach = max(${STEP}, 1e-5 / max(max(length(sx), length(sy)), 1e-9));
  float h = aitnaHeight(${args("")});
  vec4 dh = vec4(aitnaHeight(${args("dFdx", "+")}) - h, h - aitnaHeight(${args("dFdx", "-")}),
                 aitnaHeight(${args("dFdy", "+")}) - h, h - aitnaHeight(${args("dFdy", "-")}));
  dh *= AITNA_RELIEF / reach;
  vec3 rx = cross(sy, normal), ry = cross(normal, sx);
  float det = dot(sx, rx);
  vec3 flat_ = abs(det) * normal, sum = vec3(0.0);
  rx *= sign(det); ry *= sign(det);
  for (int i = 0; i < 4; i++) {
    sum += normalize(flat_ - dh[i & 1] * rx - dh[2 + (i >> 1)] * ry);
  }
  normal = normalize(sum);
}`);
    }
  };
  // Two materials of one tree shape share one program.
  const text = `${inputs}|${channels}|${glsl}`;
  material.customProgramCacheKey = () => text;
}

// ---- the decals over their host ------------------------------------------------

// The masks of a material: `{ uv, textures, rows }`. Not in `userData`, because a copy of a material copies that.
const MASKS = new WeakMap();
/** The numbers of the pattern and of the decals of a material: the writes of a slider link go there. */
export const rowsOf = (mat) => ({ constants: mat.userData.aitnaK, marks: MASKS.get(mat)?.rows });

// Put the decals of a slot over the look of its host, which can be a number, a raster or a pattern. The formula is
// in `rust/aitna-wasm/src/realize/marks.rs`. Each step goes before the chunk that reads its channel.
function showMarks(material, { uv, masks, rows, colour, gloss, light }, texture) {
  const own = {
    uv,
    textures: Object.fromEntries([
      ...masks.map((m, i) => [`aitnaMask${i}`, texture(m, THREE.NoColorSpace)]),
      ...(colour ? [["aitnaMarkColour", texture(colour, THREE.SRGBColorSpace)]] : []),
      ...(gloss ? [["aitnaMarkGloss", texture(gloss, THREE.NoColorSpace)]] : []),
      ...(light ? [["aitnaMarkLight", texture(light, THREE.SRGBColorSpace)]] : [])]),
    rows: rows.map((r) => new THREE.Vector4(...r)),
  };
  MASKS.set(material, own);
  const below = material.onBeforeCompile;
  const names = Object.keys(own.textures);
  const count = rows.length / 2;
  // the sum over the materials of the mask times the look
  const sum = (value) => Array.from({ length: count }, (_, i) => `aitnaW[${i}] * ${value(i)}`).join(" + ");
  const paint = (name, part) => (own.textures[name] ? ` + texture2D(${name}, vAitnaMark).${part}` : "");
  material.onBeforeCompile = (shader, renderer) => {
    below.call(material, shader, renderer);
    shader.uniforms.aitnaMarkRows = { value: own.rows };
    for (const name of names) shader.uniforms[name] = { value: own.textures[name] };
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", `#include <common>\n${uv === "uv" ? "" : `attribute vec2 ${uv};\n`}varying vec2 vAitnaMark;`)
      .replace("#include <begin_vertex>", `#include <begin_vertex>\nvAitnaMark = ${uv};`);
    const before = (chunk, text) => {
      const at = `#include <${chunk}>`;
      if (!shader.fragmentShader.includes(at)) fail(`no shader chunk ${chunk}`);
      shader.fragmentShader = shader.fragmentShader.replace(at, `${text}\n${at}`);
    };
    before("common", `varying vec2 vAitnaMark;
uniform vec4 aitnaMarkRows[${rows.length}];
${names.map((n) => `uniform sampler2D ${n};`).join("\n")}
float aitnaW[${count}], aitnaKeep_;`);
    before("alphamap_fragment", `${masks.map((_, i) => `vec3 aitnaM${i} = texture2D(aitnaMask${i}, vAitnaMark).rgb;`).join("\n")}
aitnaKeep_ = 1.0;
${Array.from({ length: count }, (_, i) => `aitnaKeep_ -= aitnaW[${i}] = aitnaM${Math.floor(i / 3)}.${"xyz"[i % 3]};`).join("\n")}
aitnaKeep_ = max(aitnaKeep_, 0.0);
diffuseColor.rgb = aitnaKeep_ * diffuseColor.rgb + ${sum((i) => `aitnaMarkRows[${2 * i}].rgb`)}${paint("aitnaMarkColour", "rgb")};`);
    before("metalnessmap_fragment", `roughnessFactor = aitnaKeep_ * roughnessFactor + ${sum((i) => `aitnaMarkRows[${2 * i}].a`)}${paint("aitnaMarkGloss", "g")};`);
    before("normal_fragment_begin", `metalnessFactor = aitnaKeep_ * metalnessFactor + ${sum((i) => `aitnaMarkRows[${2 * i + 1}].a`)}${paint("aitnaMarkGloss", "b")};`);
    // A decal lies flat over the bumps of its host. On a host with none, the normal map is that of the decals.
    if (uv !== "uv") before("clearcoat_normal_fragment_begin", `normal /= max(dot(normal, nonPerturbedNormal), 1e-3);
normal = normalize(mix(nonPerturbedNormal, normal, aitnaKeep_));`);
    before("lights_physical_fragment", `totalEmissiveRadiance = aitnaKeep_ * totalEmissiveRadiance + ${sum((i) => `aitnaMarkRows[${2 * i + 1}].rgb`)}${paint("aitnaMarkLight", "rgb")};`);
  };
  const key = material.customProgramCacheKey;
  // The key of a plain material is the text of its hook, which is the same for each number of masks.
  const plain = !Object.hasOwn(material, "customProgramCacheKey");
  const text = `marks|${uv}|${count}|${names}`;
  material.customProgramCacheKey = () => (plain ? text : `${key.call(material)}|${text}`);
}

// ---- a glTF material record, by the rules of `GLTFLoader` ----------------------

function standardMaterial(name, { pbr: rec, shader, marks }, texture, kernels) {
  const pbr = rec.pbrMetallicRoughness || {};
  const ext = rec.extensions || {};
  const base = pbr.baseColorFactor || [1, 1, 1, 1];
  const glass = ext.KHR_materials_transmission || ext.KHR_materials_ior;
  const mat = glass ? new THREE.MeshPhysicalMaterial() : new THREE.MeshStandardMaterial();
  mat.name = name;
  mat.color = linear(base, "base colour");
  mat.opacity = finite(base[3] ?? 1, "opacity");
  mat.metalness = finite(pbr.metallicFactor ?? 1, "metalness");
  mat.roughness = finite(pbr.roughnessFactor ?? 1, "roughness");
  if (rec.alphaMode === "BLEND") {
    mat.transparent = true;
    mat.depthWrite = false;
  }
  if (glass) {
    mat.transmission = finite(ext.KHR_materials_transmission?.transmissionFactor ?? 0, "transmission");
    mat.ior = finite(ext.KHR_materials_ior?.ior ?? 1.5, "ior");
  }
  if (rec.emissiveFactor) mat.emissive = linear(rec.emissiveFactor, "emission");
  mat.emissiveIntensity = finite(
    ext.KHR_materials_emissive_strength?.emissiveStrength ?? 1, "emission strength");
  if (pbr.baseColorTexture) mat.map = texture(pbr.baseColorTexture, THREE.SRGBColorSpace);
  if (pbr.metallicRoughnessTexture) {
    mat.metalnessMap = mat.roughnessMap = texture(pbr.metallicRoughnessTexture, THREE.NoColorSpace);
  }
  if (rec.normalTexture) mat.normalMap = texture(rec.normalTexture, THREE.NoColorSpace);
  if (rec.emissiveTexture) mat.emissiveMap = texture(rec.emissiveTexture, THREE.SRGBColorSpace);
  if (shader) patternShader(mat, shader, kernels);
  if (marks) showMarks(mat, marks, texture);
  return mat;
}

// Where a number of a material record is in the material of `standardMaterial`. The
// answer writes the number, or is null for a number that only another material can show.
function writerOf(mat, path) {
  const [group, key, i, last] = path;
  const colour = (c, k) => ("rgb"[k] ? (x) => { c["rgb"[k]] = x; } : null);
  if (group === "pbrMetallicRoughness") {
    if (key === "baseColorFactor") return i === 3 ? (x) => { mat.opacity = x; } : colour(mat.color, i);
    if (key === "metallicFactor") return (x) => { mat.metalness = x; };
    if (key === "roughnessFactor") return (x) => { mat.roughness = x; };
  }
  if (group === "emissiveFactor") return colour(mat.emissive, key);
  if (group === "extensions") {
    if (key === "KHR_materials_emissive_strength") return (x) => { mat.emissiveIntensity = x; };
    if (key === "KHR_materials_transmission" && !last) return (x) => { mat.transmission = x; };
    if (key === "KHR_materials_ior") return (x) => { mat.ior = x; };
  }
  return null;
}

// ---- the resources -------------------------------------------------------------

const decodeBitmap = (blob) => createImageBitmap(blob, {
  // the texture's colour space, not the decoder, says how to read a texel
  colorSpaceConversion: "none", premultiplyAlpha: "none", imageOrientation: "none",
});

function readGeometry(rec, data, id) {
  const view = (Type, offset, count) => {
    const bytes = count * Type.BYTES_PER_ELEMENT;
    if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(count) || offset < 0 || count < 0
        || offset % 4 || offset + bytes > data.byteLength) fail(`invalid buffer range on ${id}`);
    // a copy, so that one small part does not keep the whole snapshot alive
    return new Type(data.buffer.slice(data.byteOffset + offset, data.byteOffset + offset + bytes));
  };
  const geometry = new THREE.BufferGeometry();
  for (const { name, size, offset } of rec.attributes) {
    if (!GL_ATTRIBUTES[size]) fail(`invalid attribute ${name} on ${id}`);
    geometry.setAttribute(name,
      new THREE.BufferAttribute(view(Float32Array, offset, size * rec.vertices), size));
  }
  const index = view(Uint32Array, rec.index, rec.indices);
  if (index.some((i) => i >= rec.vertices)) fail(`invalid index in ${id}`);
  geometry.setIndex(new THREE.BufferAttribute(index, 1));
  let end = 0;
  for (const g of rec.groups) {
    if (g.start !== end || g.count % 3) fail(`invalid material group on ${id}`);
    end += g.count;
    geometry.addGroup(g.start, g.count, g.material);
  }
  if (end !== rec.indices) fail(`incomplete material groups on ${id}`);
  geometry.computeBoundingBox();
  geometry.computeBoundingSphere();
  geometry.userData.closed = rec.closed === true;   // for the x-ray view
  return geometry;
}

// The images that a material outside of the scene shows too (`DirectScene.lend`).
const lent = new WeakSet();
const MAPS = ["map", "metalnessMap", "roughnessMap", "normalMap", "emissiveMap"];
// Each texture of a material, with the attribute that it reads.
const reads = (mat) => {
  const { uv, textures } = MASKS.get(mat) ?? { textures: {} };
  return [...MAPS.map((slot) => mat[slot]).filter(Boolean).map((t) => [t, t.channel ? `uv${t.channel}` : "uv"]),
    ...Object.values(textures).map((t) => [t, uv])];
};
const DISPOSE = {
  geometries: (g) => g.dispose(),
  materials: (m) => m.dispose(),
  images: (i) => { if (!lent.has(i)) i.close?.(); },
  textures: (t) => t.dispose(),
};
const emptyStore = () => Object.fromEntries(Object.keys(DISPOSE).map((k) => [k, new Map()]));

/** The model of the direct viewport, and the resources that it shares with the next. */
export class DirectScene {
  #live = emptyStore();
  #decode;

  constructor({ decodeImage = decodeBitmap } = {}) {
    this.#decode = decodeImage;
  }

  /** The keys that a snapshot can leave out: the geometries and images on screen. */
  known() {
    return [...this.#live.geometries.keys(), ...this.#live.images.keys()];
  }

  /**
   * Build the scene of a snapshot. The model on screen does not change: call
   * `commit` to take the new one, or `abandon` to drop it.
   *
   * With `keepRasters`, a slot whose snapshot has no raster keeps the material on screen,
   * if that one has a raster and each part has the UV that it reads. So a snapshot with no
   * textures does not take them off the model.
   *
   * @param {{manifest: object, data: Uint8Array}} snapshot
   */
  async build({ manifest, data } = {}, { keepRasters = false } = {}) {
    if (manifest?.aitna_three !== VERSION || !Array.isArray(manifest.parts)
        || !(data instanceof Uint8Array)) fail("unsupported scene manifest");
    const live = this.#live;
    const next = emptyStore();
    // Take a resource by key: from this scene, from the one on screen, or new.
    const take = (kind, key, make) => {
      const have = next[kind].get(key) ?? live[kind].get(key) ?? make();
      next[kind].set(key, have);
      return have;
    };
    const built = { root: new THREE.Group(), partMeshes: new Map(), next, bytes: data.byteLength };
    built.root.userData.directThree = true;
    try {
      const images = await Promise.all(manifest.textures.map(async (t) => {
        const have = live.images.get(t.key);
        if (have) return have;
        if (!["image/png", "image/jpeg"].includes(t.mime) || !(t.length > 0)
            || t.offset + t.length > data.byteLength) fail("invalid image");
        return this.#decode(new Blob([data.subarray(t.offset, t.offset + t.length)],
          { type: t.mime }));
      }));
      manifest.textures.forEach((t, i) => {
        // two records of one image decode it twice, and one of the two serves
        if (take("images", t.key, () => images[i]) !== images[i]) images[i].close?.();
      });
      const texture = (info, colorSpace) => {
        const rec = manifest.textures[info.index];
        const channel = info.texCoord ?? 0;
        if (!rec || channel > 3 || info.extensions) fail("unsupported texture reference");
        return take("textures", [rec.key, rec.sampler, channel, colorSpace].join("/"), () => {
          const tex = new THREE.Texture(next.images.get(rec.key));
          tex.flipY = false;               // the UVs are glTF's: V runs down the image
          tex.channel = channel;
          tex.colorSpace = colorSpace;
          // the five samplers of the GLB writer (`build_glb`)
          const [repeat, nearest, decal] = [[0, 2], [2, 3], [4]]
            .map((list) => list.includes(rec.sampler));
          tex.wrapS = tex.wrapT = repeat ? THREE.RepeatWrapping : THREE.ClampToEdgeWrapping;
          tex.magFilter = nearest ? THREE.NearestFilter : THREE.LinearFilter;
          tex.minFilter = decal ? THREE.LinearFilter
            : nearest ? THREE.NearestMipmapLinearFilter : THREE.LinearMipmapLinearFilter;
          if (decal) tex.generateMipmaps = false;
          tex.needsUpdate = true;
          return tex;
        });
      };
      const material = (name) => {
        const rec = manifest.materials[name] ?? { pbr: {
          pbrMetallicRoughness: { baseColorFactor: [0.72, 0.72, 0.74, 1], metallicFactor: 0,
            roughnessFactor: 0.85 } } };
        // An index in the record names a texture of THIS manifest, so the key holds
        // the keys of the textures too.
        const text = JSON.stringify([name, rec, JSON.stringify(rec).includes('"index"')
          ? manifest.textures.map((t) => t.key) : null]);
        const mat = take("materials", text,
          () => standardMaterial(name ?? "aitna_default", rec, texture, manifest.kernels));
        // a material from the last scene brings its textures
        bring(mat);
        return mat;
      };
      const bring = (mat) => {
        const own = new Set(reads(mat).map(([t]) => t));
        for (const [k, t] of live.textures) {
          if (!own.has(t)) continue;
          next.textures.set(k, t);
          const image = k.slice(0, k.indexOf("/"));
          if (live.images.has(image)) next.images.set(image, live.images.get(image));
        }
      };
      // The material on screen with a raster that this snapshot leaves out, or nothing.
      const kept = (name, geometry) => {
        const rec = manifest.materials[name];
        if (!keepRasters || !rec || rec.shader || JSON.stringify(rec).includes('"index"')) return null;
        const [key, mat] = [...live.materials].find(([, m]) => m.name === name && reads(m).length) ?? [];
        if (!mat || reads(mat).some(([, uv]) => !geometry.hasAttribute(uv))) return null;
        next.materials.set(key, mat);
        bring(mat);
        return mat;
      };
      const seen = new Set();
      for (const part of manifest.parts) {
        if (typeof part.id !== "string" || seen.has(part.id)) fail("duplicate or invalid part id");
        seen.add(part.id);
        const geometry = take("geometries", part.geometry.key, () => (part.geometry.attributes
          ? readGeometry(part.geometry, data, part.id) : fail(`missing geometry of ${part.id}`)));
        const materials = part.materials.map((name, i) => (
          geometry.groups.some((g) => g.materialIndex === i)
            ? kept(name, geometry) ?? material(name) : null));
        if (geometry.groups.some((g) => !materials[g.materialIndex])) {
          fail(`invalid material group on ${part.id}`);
        }
        // Three.js compiles each entry of the list, and a slot with no triangle has no
        // material: another one takes its place, which nothing draws.
        const any = materials.find(Boolean);
        const mesh = new THREE.Mesh(geometry,
          materials.length === 1 ? any : materials.map((m) => m ?? any));
        mesh.name = part.name;
        // What fills the part, for the x-ray view: runs of the index with a material each. The
        // copies of an array can have different ones.
        mesh.userData.inside = (part.inside ?? []).map(({ start, count, material: name }) => (
          { start, count, material: kept(name, geometry) ?? material(name) }));
        mesh.matrixAutoUpdate = false;     // the pose engine owns the matrices
        // the rest pose, for a view with no pose engine (the variation sheet)
        if (part.rest) mesh.matrix.fromArray(part.rest);
        mesh.userData.partId = part.id;
        mesh.userData.partName = part.id.replaceAll("::", "__");
        built.root.add(mesh);
        const list = built.partMeshes.get(mesh.userData.partName) ?? [];
        list.push(mesh);
        built.partMeshes.set(mesh.userData.partName, list);
      }
      built.reused = built.root.children.filter((m) => (
        live.geometries.has(manifest.parts.find((p) => p.id === m.userData.partId).geometry.key))).length;
      built.fresh = [...next.materials].some(([k]) => !live.materials.has(k));
      return built;
    } catch (error) {
      this.abandon(built);
      throw error;
    }
  }

  /** Take `built` as the model on screen, and release what it does not use. */
  commit(built) {
    const old = this.#live;
    this.#live = built.next;
    release(old, built.next);
  }

  /** Release what `built` made, and keep the model on screen. */
  abandon(built) {
    release(built.next, this.#live);
  }

  /**
   * Write new numbers into the materials on screen: the `materials` of `SliderLink.at`.
   * All of them, or none: `false` when this scene does not hold one of the numbers. The
   * programs of the shaders do not change, so nothing compiles.
   */
  adjust(materials) {
    const writes = [];
    const changed = new Set();
    for (const { name, pbr, constants, marks } of materials) {
      const mats = [...this.#live.materials].filter(([, m]) => m.name === name);
      for (const [key, mat] of mats) {
        for (const [path, x] of pbr) {
          const write = writerOf(mat, path);
          if (!write) return false;
          writes.push(() => write(x));
        }
        for (const [rows, list] of [[rowsOf(mat).constants, constants], [rowsOf(mat).marks, marks]]) {
          for (const [row, col, x] of list) {
            if (!rows?.[row]) return false;
            writes.push(() => rows[row].setComponent(col, x));
          }
        }
        changed.add(key);
      }
    }
    for (const write of writes) write();
    // A key is the digest of a content, and this content is new. A snapshot must not take
    // such a material again.
    for (const key of changed) {
      if (typeof key !== "string") continue;
      this.#live.materials.set(Symbol(key), this.#live.materials.get(key));
      this.#live.materials.delete(key);
    }
    return true;
  }

  /**
   * Can `mat`, a material of the same name in a file with rasters (the pieces of a `break`), show what the scene
   * shows under that name? The answer is the function that writes it, or `null`: a pattern is a shader here and a
   * raster there. The numbers of the scene are those of `adjust`.
   */
  lend(name, mat) {
    const own = [...this.#live.materials.values()].find((m) => m.name === name);
    const has = (m) => MAPS.some((slot) => m[slot]);
    if (!own || own.type !== mat.type || own.userData.aitnaK) return null;
    const marks = MASKS.get(own);
    // the raster of the file holds what the masks and the numbers show; another raster is not in the scene
    if (has(own) || (marks ? marks.uv !== "uv" || !(MASKS.has(mat) || has(mat)) : has(mat))) return null;
    return () => {
      const old = new Set(MAPS.map((slot) => mat[slot]).filter(Boolean));
      mat.copy(own);
      for (const t of old) { t.dispose(); t.source?.data?.close?.(); }
      if (!marks || MASKS.get(mat) === marks) return;
      // the numbers are those of the scene from here on: the two materials share the rows
      MASKS.set(mat, marks);
      for (const t of Object.values(marks.textures)) lent.add(t.image);
      mat.onBeforeCompile = own.onBeforeCompile;
      mat.customProgramCacheKey = own.customProgramCacheKey;
      mat.needsUpdate = true;
    };
  }

  /** Release every resource. The viewport shows another model. */
  clear() {
    this.commit({ next: emptyStore() });
  }
}

function release(from, keep) {
  for (const [kind, free] of Object.entries(DISPOSE)) {
    for (const [key, r] of from[kind]) if (keep[kind].get(key) !== r) free(r);
  }
}
