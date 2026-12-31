/**
 * X-RAY: a cut that moves through the model on screen (agent-plans/2026-12-30-xray-view.md).
 *
 * The cut is a control of the view. It changes no part, no pose and no build: it adds
 * objects of its own to the scene, and it puts back each material when it goes off.
 * Its seam to the viewport is the argument of `XrayTool`.
 *
 * THE REMOVED REGION is the common part of one half-space (a plane) or of three (an
 * octant): the points with `dot(n, p) > d` for each plane. It is convex.
 *
 * ONE PASS FOR ALL CAPS, with no stencil. Take a ray from the camera that leaves the
 * removed region at the point X, and the first surface behind X. If that surface is the
 * BACK of a closed part, then the ray was inside that part, and so is X. So the picture
 * is right when each back face shades the point X of its ray, with the normal of the
 * plane, and the depth test finds the first surface. Each part costs one more draw, and
 * the number of parts or of planes adds no pass.
 *
 * What a back face says is true for a closed part only. An open one gets no cap.
 *
 * THE DEPTH OF A CUT FACE. The depth test above needs the depth of the back face, and all
 * that the scene draws later (the grid, an open part, a part that stays whole) needs the depth
 * of X. So the winner of each pixel marks the stencil, and one draw over the picture then
 * writes the depth of X where a cap won.
 *
 * A UNIT is a skin that closes: a part of the direct viewport, or a fragment of a piece of
 * a `break` (`shared/explosion.js`), whose file has one mesh for each of its materials.
 */
import * as THREE from "three";

const MAX = 3;
const FACE_LIGHT = 0.35;
const Z_UP = new THREE.Matrix4().makeRotationX(Math.PI / 2);
const HEAD = `
uniform vec4 cutPlane[${MAX}]; uniform int cutCount;
varying highp vec3 vCutW;
bool cutGone(vec3 p) {
  if (cutCount == 0) return false;
  for (int i = 0; i < ${MAX}; i++) if (i < cutCount && dot(p, cutPlane[i].xyz) <= cutPlane[i].w) return false;
  return true;
}
`;

// Where the ray through `to` leaves the removed region: `cameraPosition + leave * ray`, on the plane
// `last`. `cutOut` when it does not leave the region before `most` times its length.
const RAY = (to, most) => `
  vec3 ray = ${to} - cameraPosition;
  float enter = 0.0, leave = 1e20; int last = -1;
  for (int i = 0; i < ${MAX}; i++) {
    if (i >= cutCount) break;
    float along = dot(ray, cutPlane[i].xyz), gap = cutPlane[i].w - dot(cameraPosition, cutPlane[i].xyz);
    if (along > 0.0) enter = max(enter, gap / along);
    else if (along < 0.0 && gap / along < leave) { leave = gap / along; last = i; }
    else if (along == 0.0 && gap >= 0.0) leave = -1.0;
  }
  bool cutOut = last < 0 || leave <= enter || leave > ${most};
  if (last < 0) { last = 0; leave = 1.0; }
  vec3 at = cameraPosition + leave * ray;`;
// The order of the draws: the closed parts and their caps at 0, then the depth of the caps, and
// then the rest.
const [DEPTH, REST] = [0.5, 0.75];
const mark = (mat, ref) => Object.assign(mat, { stencilWrite: true, stencilRef: ref,
  stencilFunc: THREE.AlwaysStencilFunc, stencilZPass: THREE.ReplaceStencilOp });

const expand = (src) => src.replace(/^[ \t]*#include +<([\w./]+)>/gm,
  (_, name) => expand(THREE.ShaderChunk[name]));
const put = (src, at, text) => {
  if (!src.includes(at)) throw new Error(`xray: the shader has no ${at}`);
  return src.replace(at, text);
};

const VERTEX = (src) => put(put(src, "#include <common>", "#include <common>\nvarying highp vec3 vCutW;"),
  "#include <project_vertex>",
  "#include <project_vertex>\nvCutW = (modelMatrix * vec4(transformed, 1.0)).xyz;");

// A copy of `source` that draws nothing in the removed region.
function openMaterial(source, uniforms, both) {
  const mat = source.clone();
  if (both) mat.side = THREE.DoubleSide;
  else mark(mat, 0);
  mat.onBeforeCompile = (shader, renderer) => {
    source.onBeforeCompile(shader, renderer);
    Object.assign(shader.uniforms, uniforms);
    shader.vertexShader = VERTEX(shader.vertexShader);
    // at the end: a derivative next to a discarded pixel has no value
    shader.fragmentShader = put(put(shader.fragmentShader, "#include <common>", `#include <common>\n${HEAD}`),
      "#include <opaque_fragment>", "if (cutGone(vCutW)) discard;\n#include <opaque_fragment>");
  };
  mat.customProgramCacheKey = () => `${source.customProgramCacheKey()}|cut-open`;
  return mat;
}

// A copy of `source` for the back faces of one part: it shades the cut face.
function capMaterial(source, uniforms, own) {
  const mat = source.clone();
  mat.side = THREE.BackSide;
  mark(mat, 1);
  mat.normalMap = null;             // a raster lies on the surface, not in the part
  // Two parts that touch: the back of the first lies on the front of the second. One
  // distance for each face, because a face at a sharp angle must not pass the others.
  Object.assign(mat, { polygonOffset: true, polygonOffsetFactor: 0, polygonOffsetUnits: -16 });
  mat.onBeforeCompile = (shader, renderer) => {
    source.onBeforeCompile(shader, renderer);
    Object.assign(shader.uniforms, uniforms, own);
    shader.vertexShader = VERTEX(shader.vertexShader);
    let src = put(shader.fragmentShader, "#include <common>", `#include <common>\n${HEAD}
uniform mat4 cutToP, cutToG; uniform float cutLight;
vec3 cutP, cutG, cutM, cutV;`);
    src = put(src, "#include <normal_fragment_begin>",
      "#include <normal_fragment_begin>\nnormal = cutN; nonPerturbedNormal = cutN;");
    // the relief of a surface is not in the part
    src = put(src, "#include <lights_physical_fragment>", "normal = cutN;\n#include <lights_physical_fragment>");
    // The light of the room does not reach a cut that is deep in a machine, so the
    // face has a little light of its own.
    src = put(src, "#include <opaque_fragment>", `if (cutOut) discard;
outgoingLight += cutLight * diffuseColor.rgb;
#include <opaque_fragment>`);
    src = expand(src)
      // the mean colour of a raster stands for the inside
      .replace(/texture2D\(\s*(map|roughnessMap|metalnessMap|emissiveMap)\s*,\s*(\w+)\s*\)/g,
        "textureLod($1, $2, 14.0)")
      // a decal is on the surface alone
      .replace(/texture2D\(aitnaMa\w+, vAitnaMark\)/g, "vec4(0.0)")
      // the pattern and the light read the point on the cut
      .split("\n").map((l) => (/^\s*varying/.test(l) ? l : l
        .replace(/\bvAitnaP\b/g, "cutP").replace(/\bvAitnaG\b/g, "cutG").replace(/\bvAitnaN\b/g, "cutM")
        .replace(/\bvViewPosition\b/g, "cutV"))).join("\n");
    shader.fragmentShader = put(src, "void main() {", `void main() {
  // the fragment is at t = 1
${RAY("vCutW", "1.0001")}
  cutOut = cutOut || cutGone(vCutW);
  vec3 cutN = normalize((viewMatrix * vec4(cutPlane[last].xyz, 0.0)).xyz);
  cutP = (cutToP * vec4(at, 1.0)).xyz;
  cutG = (cutToG * vec4(cutP, 1.0)).xyz;
  // the normal of the cut face in the texture space: on the border of two cells it says which one shows
  cutM = normalize(transpose(inverse(mat3(cutToP))) * cutPlane[last].xyz);
  cutV = -(viewMatrix * vec4(at, 1.0)).xyz;`);
  };
  mat.customProgramCacheKey = () => `${source.customProgramCacheKey()}|cut-cap`;
  return mat;
}

// Writes the depth of the cut faces, and no colour. One triangle covers the picture.
const depthMaterial = (uniforms) => new THREE.ShaderMaterial({
  uniforms, colorWrite: false, depthFunc: THREE.AlwaysDepth,
  stencilWrite: true, stencilWriteMask: 0, stencilRef: 1, stencilFunc: THREE.EqualStencilFunc,
  vertexShader: `varying highp vec3 vCutW;
void main() {
  gl_Position = vec4(position.xy, 1.0, 1.0);
  vec4 far = inverse(projectionMatrix * viewMatrix) * gl_Position; vCutW = far.xyz / far.w;
}`,
  fragmentShader: `${HEAD} uniform highp mat4 projectionMatrix;
void main() {${RAY("vCutW", "1.0")}
  if (cutOut) discard;
  vec4 clip = projectionMatrix * viewMatrix * vec4(at, 1.0);
  gl_FragDepth = 0.5 + 0.5 * clip.z / clip.w;
}`,
});

const ghostMaterial = (uniforms) => new THREE.ShaderMaterial({
  uniforms: { ...uniforms, tint: { value: new THREE.Color(0x9cc4ff) } },
  transparent: true, depthWrite: false,
  vertexShader: `varying highp vec3 vCutW; varying vec3 vN, vV;
void main() {
  vec4 w = modelMatrix * vec4(position, 1.0); vCutW = w.xyz;
  vec4 v = viewMatrix * w; vV = -v.xyz; vN = normalMatrix * normal; gl_Position = projectionMatrix * v;
}`,
  fragmentShader: `${HEAD} uniform vec3 tint; varying vec3 vN, vV;
void main() {
  if (!cutGone(vCutW)) discard;
  float edge = 1.0 - abs(dot(normalize(vN), normalize(vV)));
  gl_FragColor = vec4(tint, 0.035 + 0.35 * edge * edge * edge);
  #include <colorspace_fragment>
}`,
});

// ---- facts of a geometry -----------------------------------------------------

// The affine map that takes each `from` to its `to` with the least error, as three rows
// of four, and the largest error. `rows` gives `[x, y, z, u, v, w, weight]`.
function affine(rows) {
  const c = [0, 0, 0];
  let all = 0;
  for (const r of rows) { for (let k = 0; k < 3; k++) c[k] += r[k] * r[6]; all += r[6]; }
  for (let k = 0; k < 3; k++) c[k] /= all;
  let size = 1e-12;
  for (const r of rows) for (let k = 0; k < 3; k++) size = Math.max(size, Math.abs(r[k] - c[k]));
  const m = Array.from({ length: 4 }, () => new Float64Array(7));
  for (const r of rows) {
    const x = [(r[0] - c[0]) / size, (r[1] - c[1]) / size, (r[2] - c[2]) / size, 1];
    for (let a = 0; a < 4; a++) {
      for (let b = 0; b < 4; b++) m[a][b] += r[6] * x[a] * x[b];
      for (let b = 0; b < 3; b++) m[a][4 + b] += r[6] * x[a] * r[3 + b];
    }
  }
  for (let k = 0; k < 4; k++) {
    let p = k;
    for (let r = k + 1; r < 4; r++) if (Math.abs(m[r][k]) > Math.abs(m[p][k])) p = r;
    [m[k], m[p]] = [m[p], m[k]];
    if (Math.abs(m[k][k]) < 1e-14) m[k][k] = 1e-14;
    for (let r = 0; r < 4; r++) {
      if (r === k) continue;
      const f = m[r][k] / m[k][k];
      for (let b = k; b < 7; b++) m[r][b] -= f * m[k][b];
    }
  }
  const at = (r, k) => m[r][4 + k] / m[r][r];
  const out = [0, 1, 2].map((k) => {
    const a = [at(0, k) / size, at(1, k) / size, at(2, k) / size];
    return [...a, at(3, k) - a[0] * c[0] - a[1] * c[1] - a[2] * c[2]];
  });
  let error = 0;
  for (const r of rows) {
    if (r[6] < 1) continue;
    out.forEach((l, k) => {
      error = Math.max(error, Math.abs(l[0] * r[0] + l[1] * r[1] + l[2] * r[2] + l[3] - r[3 + k]));
    });
  }
  return { rows: out, error };
}

/**
 * The map from the position to the texture space of a CUT FACE: a pattern is a function of
 * the texture space, so this map puts it on a face inside the part.
 *
 * The kernel gives a face that a boolean makes the coordinates of the part itself, also when
 * the bodies of the part have maps of their own (a row of turned teeth). The x-ray does the
 * same, so it shows the face that the boolean makes. A mesh that several copies share stands
 * in a frame of its own; then all its corners agree on one map, and that is the map.
 */
export function textureMap(geometry) {
  const matrix = new THREE.Matrix4();
  const box = new THREE.Matrix4();
  const tex = geometry.getAttribute("aitnaP");
  const gen = geometry.getAttribute("aitnaG");
  const pos = geometry.getAttribute("position");
  if (!tex && !gen) return { matrix, box, error: 0 };
  const every = Math.max(1, Math.floor(pos.count / 4000));
  const fit = (from, to, into) => {
    const rows = [];
    for (let i = 0; i < pos.count; i += every) {
      rows.push([from.getX(i), from.getY(i), from.getZ(i), to.getX(i), to.getY(i), to.getZ(i), 1]);
    }
    const map = affine(rows);
    if (map.error < 1e-5) into.set(...map.rows.flat(), 0, 0, 0, 1);
    return map.error;
  };
  const error = tex ? fit(pos, tex, matrix) : 0;
  // `G` is `P` in the box of the texture space
  if (gen) fit(tex ?? pos, gen, box);
  return { matrix, box, error };
}

// The units of a model: `{ name, id, closed, meshes, inside, space }`. `inside` has the materials of
// the cut face, with the runs of the index that each one fills (none: all of it). `space()` takes a
// point of the world to the texture space of that face. `sourceOf` gives the own material of a mesh.
function unitsOf(roots, facts, sourceOf) {
  const units = [];
  const fillings = new Map();
  // the material that covers the largest part, for a part that names no filling
  const look = (meshes) => {
    const count = new Map();
    for (const mesh of meshes) {
      const material = sourceOf(mesh);
      const list = [material].flat();
      const groups = Array.isArray(material) ? mesh.geometry.groups
        : [{ materialIndex: 0, count: mesh.geometry.index.count }];
      for (const g of groups) count.set(list[g.materialIndex], (count.get(list[g.materialIndex]) ?? 0) + g.count);
    }
    return [{ material: [...count].sort((a, b) => b[1] - a[1])[0][0] }];
  };
  const [model, ...groups] = roots;
  for (const mesh of model.children) {
    if (!mesh.isMesh) continue;
    const { partName: name } = mesh.userData;
    const inside = [];
    for (const { material, ...run } of mesh.userData.inside ?? []) {
      const own = inside.find((f) => f.material === material);
      if (own) own.runs.push(run);
      else inside.push({ material, runs: [run] });
    }
    fillings.set(name, inside);
    units.push({ name, id: mesh.userData.partId, closed: mesh.geometry.userData.closed === true, meshes: [mesh],
      inside: inside.length ? inside : look([mesh]),
      space: (m) => m.copy(mesh.matrixWorld).invert().premultiply(facts(mesh.geometry).matrix) });
  }
  for (const group of groups) {
    group.traverse((node) => {
      const id = node.userData.aitna_part_id;
      if (!id) return;
      const name = id.replaceAll("::", "__");
      const meshes = node.isMesh ? [node] : node.children.filter((c) => c.isMesh);
      if (!meshes.length) return;
      // The kernel cuts a fragment from a solid, so it closes. It is in the coordinates of its
      // part, with the axes of glTF.
      const fills = fillings.get(name) ?? [];
      const own = fills.find((f) => f.material.name === node.userData.aitna_inside) ?? fills[0];
      units.push({ name, id, closed: true, meshes, inside: own ? [{ material: own.material }] : look(meshes),
        space: (m) => m.copy(node.matrixWorld).invert().premultiply(Z_UP) });
    });
  }
  return units;
}

// The index with the triangles of each filling together, and a group of `geometry` for each. The
// copies of an array can alternate, and one draw for each run would cost one for each copy.
function sorted(index, fills, geometry) {
  const array = new index.array.constructor(index.count);
  let at = 0;
  fills.forEach(({ runs }, i) => {
    const start = at;
    for (const run of runs) {
      array.set(index.array.subarray(run.start, run.start + run.count), at);
      at += run.count;
    }
    geometry.addGroup(start, at - start, i);
  });
  return new THREE.BufferAttribute(array, 1);
}

// Does the viewport show `o`? The explosion slider hides a part that breaks.
function seen(o) {
  for (let at = o; at; at = at.parent) if (!at.visible) return false;
  return true;
}

function follow(from, to) {
  to.color.copy(from.color);
  to.emissive.copy(from.emissive);
  for (const k of ["roughness", "metalness", "opacity", "emissiveIntensity", "transmission", "ior"]) {
    if (k in from) to[k] = from[k];
  }
}

// ---- the tool ----------------------------------------------------------------

export class Xray {
  /** @param {{scene: THREE.Scene, camera: THREE.Camera, roots: () => THREE.Object3D[],
   *    compile: (root: THREE.Object3D) => Promise<boolean>}} view
   *    `roots` gives the model and then the groups of its pieces */
  constructor(view) {
    this.view = view;
    this.on = false;
    this.shape = "plane";           // or "octant"
    this.direction = "y";           // x, y, z, or "view"
    this.flip = { x: 1, y: -1, z: 1 };
    this.at = 0.5;                  // 0 removes nothing, 1 removes all
    this.ghost = true;
    this.whole = new Set();         // the names of the parts that the cut leaves
    this.uniforms = {
      cutPlane: { value: Array.from({ length: MAX }, () => new THREE.Vector4()) },
      cutCount: { value: 0 },
      cutLight: { value: FACE_LIGHT },
    };
    this.root = new THREE.Group();
    this.root.name = "xray";
    this.units = [];
    this.old = [];                  // the units of the last cut, until a frame shows the new one
    this.shown = this.wanted = "";  // the signature of the cut on screen, and of the last one asked
    this.compiled = new Set();
    this.facts = new WeakMap();
    this.ghostMaterial = ghostMaterial(this.uniforms);
    this.cover = new THREE.Mesh(new THREE.BufferGeometry().setAttribute("position",
      new THREE.Float32BufferAttribute([-1, -1, 0, 3, -1, 0, -1, 3, 0], 3)), depthMaterial(this.uniforms));
    Object.assign(this.cover, { renderOrder: DEPTH, frustumCulled: false, raycast: () => {} });
    const before = view.scene.onBeforeRender;
    // Three.js calls this after the matrices and before it lists what it draws.
    view.scene.onBeforeRender = (...args) => {
      before.apply(view.scene, args);
      this.renderer = args[0];
      this.frame();
    };
  }

  /** Turn each side of the cut to the camera. */
  face() {
    const to = this.view.camera.position.clone().sub(
      new THREE.Box3().setFromObject(this.view.roots()[0]).getCenter(new THREE.Vector3()));
    this.flip = { x: to.x < 0 ? -1 : 1, y: to.y < 0 ? -1 : 1, z: to.z < 0 ? -1 : 1 };
  }

  set(change) {
    Object.assign(this, change);
    if (!this.on) this.remove();
  }

  /** The state of the units, for the panel and for a test. */
  report() {
    return this.units.map(({ name, closed, inside }) => ({ name, closed, inside: inside.map((f) => f.material.name).join(", "),
      whole: this.whole.has(name) }));
  }

  factsOf(geometry) {
    let f = this.facts.get(geometry);
    if (!f) this.facts.set(geometry, f = textureMap(geometry));
    return f;
  }

  #drop(units) {
    for (const u of units) {
      for (const { mesh, capGeometry: g } of u.draws) {
        if (!g) continue;
        // `dispose` deletes each buffer that the geometry names, and these are those of the part.
        // The part that the renderer drew last would then have none, and vanish.
        for (const name of Object.keys(g.attributes)) g.deleteAttribute(name);
        if (g.index === mesh.geometry.index) g.setIndex(null);
        g.dispose();
      }
      for (const copy of u.copies.values()) copy.dispose();
      for (const cap of u.caps) cap.dispose();
    }
  }

  // The meshes of the viewport as they were.
  #restore() {
    for (const { draws } of this.units) {
      for (const d of draws) {
        if (d.mesh.material === d.cut) d.mesh.material = d.source;
        d.mesh.renderOrder = 0;
      }
    }
  }

  /** Put back each material of the viewport, and take the cut out of the scene. */
  remove() {
    this.#restore();
    this.#drop([...this.units, ...this.old]);
    this.units = this.old = [];
    this.root.clear();
    this.root.removeFromParent();
    this.shown = this.wanted = "";
    this.compiled.clear();
  }

  // The materials and the added objects of a cut through `roots`; the scene does not change.
  #build(roots) {
    const added = [];
    const twin = (geometry, material, order) => {
      const t = new THREE.Mesh(geometry, material);
      t.matrixAutoUpdate = t.matrixWorldAutoUpdate = false;   // `frame` writes its place
      t.renderOrder = order;
      t.raycast = () => {};
      added.push(t);
      return t;
    };
    const units = unitsOf(roots, (g) => this.factsOf(g), (mesh) => this.sourceOf(mesh));
    for (const unit of units) {
      Object.assign(unit, { copies: new Map(), draws: [], caps: [] });
      const copyOf = (m) => {
        if (!unit.copies.has(m)) unit.copies.set(m, openMaterial(m, this.uniforms, !unit.closed));
        return unit.copies.get(m);
      };
      const whole = this.whole.has(unit.name);
      if (unit.closed && !whole) {
        unit.own = { cutToP: { value: new THREE.Matrix4() },
          cutToG: { value: this.factsOf(unit.meshes[0].geometry).box } };
        unit.caps = unit.inside.map((f) => capMaterial(f.material, this.uniforms, unit.own));
      }
      for (const mesh of unit.meshes) {
        // a mesh of the cut on screen has the copy, and the source is under it
        const source = this.sourceOf(mesh);
        const draw = { mesh, source, cut: source };
        unit.draws.push(draw);
        if (whole) continue;
        draw.cut = Array.isArray(source) ? source.map(copyOf) : copyOf(source);
        if (unit.caps.length) {
          // the same buffers, with one group for each filling and not for each look
          const g = draw.capGeometry = new THREE.BufferGeometry();
          g.setIndex(unit.caps.length > 1 ? sorted(mesh.geometry.index, unit.inside, g) : mesh.geometry.index);
          for (const [k, a] of Object.entries(mesh.geometry.attributes)) g.setAttribute(k, a);
          g.boundingSphere = mesh.geometry.boundingSphere;
          draw.cap = twin(g, unit.caps.length > 1 ? unit.caps : unit.caps[0], 0);
        }
        draw.ghost = twin(mesh.geometry, this.ghostMaterial, 5);
      }
    }
    return { units, added };
  }

  sourceOf(mesh) {
    for (const { draws } of this.units) for (const d of draws) if (d.mesh === mesh && mesh.material === d.cut) return d.source;
    return mesh.material;
  }

  /**
   * Take a cut through `roots`. A new shader takes a second to compile, so the model stays
   * whole on screen until `compile` has all of them. A shader that the last cut had compiles
   * no more, so an edit of a number or of a part does not show the model whole.
   */
  apply(roots) {
    const sign = this.wanted = this.signature(roots);
    const { units, added } = this.#build(roots);
    const materials = units.flatMap((u) => [...u.copies.values(), ...u.caps]);
    const fresh = materials.filter((m) => !this.compiled.has(m.customProgramCacheKey()));
    const take = () => {
      this.#restore();
      // The programs of the last cut live until a frame has the new ones.
      this.old.push(...this.units);
      this.units = units;
      this.root.clear();
      this.root.add(this.cover, ...added);
      this.view.scene.add(this.root);
      this.box = new THREE.Box3().setFromObject(roots[0]);
      for (const { draws, caps } of units) {
        for (const d of draws) {
          d.mesh.material = d.cut;
          d.mesh.renderOrder = caps.length ? 0 : REST;
        }
      }
      for (const m of materials) this.compiled.add(m.customProgramCacheKey());
      this.shown = sign;
    };
    if (!fresh.length) { take(); return; }
    // each fresh material once, on the mesh that shows it
    const stage = new THREE.Group();
    for (const u of units) {
      for (const d of u.draws) {
        stage.add(new THREE.Mesh(d.mesh.geometry, d.cut));
        if (d.cap) stage.add(new THREE.Mesh(d.capGeometry, d.cap.material));
      }
    }
    stage.add(new THREE.Mesh(units[0]?.meshes[0].geometry, this.ghostMaterial));
    stage.add(new THREE.Mesh(this.cover.geometry, this.cover.material));
    this.view.compile(stage).then((good) => {
      // a driver that refuses a shader of the cut leaves the model whole
      if (good !== false && this.on && this.wanted === sign) take();
      else this.#drop(units);
    });
  }

  // Changes when the scene has other meshes, or when the user keeps another part whole.
  signature(roots) {
    return `${roots.map((r) => `${r.id}:${r.children.length}:${r.userData.look ?? ""}`)}|${[...this.whole]}`;
  }

  planes() {
    const { box, uniforms } = this;
    const size = box.getSize(new THREE.Vector3());
    const pad = size.length() * 1e-4;
    const list = [];
    const plane = (n, lo, hi) => list.push([n, hi + pad - this.at * (hi - lo + 2 * pad)]);
    const span = (n) => {
      const c = [0, 1, 2, 3, 4, 5, 6, 7].map((i) => n.x * (i & 1 ? box.max.x : box.min.x)
        + n.y * (i & 2 ? box.max.y : box.min.y) + n.z * (i & 4 ? box.max.z : box.min.z));
      return [Math.min(...c), Math.max(...c)];
    };
    const axis = (k) => new THREE.Vector3().setComponent("xyz".indexOf(k), this.flip[k]);
    if (this.shape === "octant") for (const k of "xyz") plane(axis(k), ...span(axis(k)));
    else {
      // the side that looks at the camera goes away
      const n = this.direction === "view"
        ? this.view.camera.getWorldDirection(new THREE.Vector3()).negate() : axis(this.direction);
      plane(n, ...span(n));
    }
    list.forEach(([n, d], i) => uniforms.cutPlane.value[i].set(n.x, n.y, n.z, d));
    uniforms.cutCount.value = list.length;
  }

  frame() {
    if (!this.on) return;
    if (this.old.length && this.seenNew) this.#drop(this.old.splice(0));
    const roots = this.view.roots();
    if (this.signature(roots) !== this.wanted) this.apply(roots);
    this.seenNew = this.shown === this.wanted;
    if (!this.box) return;
    this.planes();
    for (const { draws, copies, caps, own, space, inside } of this.units) {
      // a slider of the editor writes its number into the material itself
      for (const [from, to] of copies) follow(from, to);
      caps.forEach((cap, i) => follow(inside[i].material, cap));
      if (caps.length) space(own.cutToP.value);
      for (const { mesh, cap: face, ghost } of draws) {
        const shown = seen(mesh);
        for (const t of [face, ghost]) if (t) { t.visible = shown; t.matrixWorld.copy(mesh.matrixWorld); }
        if (ghost) ghost.visible = shown && this.ghost;
      }
    }
  }

  gone(p) {
    return this.uniforms.cutPlane.value.slice(0, this.uniforms.cutCount.value)
      .every((c) => c.x * p.x + c.y * p.y + c.z * p.z > c.w);
  }

  /** The part that a ray meets first behind the cut: `{ name, part, distance }`. A cut face
   *  belongs to its part. */
  pick(raycaster) {
    const hits = [];
    for (const { name, id, meshes } of this.units) {
      for (const mesh of meshes) {
        if (!seen(mesh)) continue;
        const { material } = mesh;
        mesh.material = this.both ??= new THREE.MeshBasicMaterial({ side: THREE.DoubleSide });
        for (const hit of raycaster.intersectObject(mesh, false)) {
          if (this.whole.has(name) || !this.gone(hit.point)) hits.push({ name, part: id, distance: hit.distance });
        }
        mesh.material = material;
      }
    }
    return hits.sort((a, b) => a.distance - b.distance)[0] ?? null;
  }
}

// ---- the bar -------------------------------------------------------------------

/**
 * The tool in the editor: the button in the tool bar opens it, and `bar` holds its controls.
 * While "Keep whole" is on, a click in the viewport is for the cut: `click` takes it.
 */
export class XrayTool {
  #bar; #button; #changed; #keep = false; #slider;

  constructor({ bar, button, changed, ...view }) {
    this.cut = new Xray(view);
    this.#bar = bar;
    this.#button = button;
    this.#changed = changed;
    this.#slider = Object.assign(document.createElement("input"),
      { type: "range", min: 0, max: 1, step: 0.001, id: "xray-slider" });
    this.#slider.setAttribute("aria-label", "position of the cut");
    this.#slider.addEventListener("input", () => this.cut.set({ at: Number(this.#slider.value) }));
    this.#draw();
  }

  get on() { return this.cut.on; }

  toggle(on = !this.on) {
    if (on) this.cut.face();
    this.cut.set({ on });
    this.#draw();
  }

  set(change) { this.cut.set(change); this.#draw(); }

  /** A click in the viewport: true when it was for the cut. */
  click(raycaster) {
    if (!this.on || !this.#keep) return false;
    const { whole } = this.cut;
    const name = this.cut.pick(raycaster)?.name;
    if (name && !whole.delete(name)) whole.add(name);
    this.#draw();
    return true;
  }

  #draw() {
    const { cut } = this;
    this.#bar.hidden = !cut.on;
    this.#button.classList.toggle("on", cut.on);
    this.#button.setAttribute("aria-pressed", String(cut.on));
    this.#changed?.();
    if (!cut.on) return;
    this.#slider.value = cut.at;
    const make = (text, title, pressed, act) => {
      const b = Object.assign(document.createElement("button"), { type: "button", textContent: text, title });
      b.classList.toggle("on", pressed);
      b.setAttribute("aria-pressed", String(pressed));
      b.addEventListener("click", () => { act(); this.#draw(); });
      return b;
    };
    const group = (label, ...items) => {
      const g = document.createElement("div");
      g.className = "xray-group";
      g.setAttribute("role", "group");
      g.setAttribute("aria-label", label);
      g.append(...items);
      return g;
    };
    const flat = cut.shape === "plane";
    const side = (k) => {
      const now = flat && cut.direction === k;
      const turn = !flat || now;
      const name = `${turn && cut.flip[k] < 0 ? "\u2212" : ""}${k.toUpperCase()}`;
      return make(name, turn ? "remove the other side" : `cut across ${k.toUpperCase()}`, now, () => {
        if (turn) cut.set({ flip: { ...cut.flip, [k]: -cut.flip[k] } });
        else cut.set({ direction: k });
      });
    };
    const kept = cut.whole.size;
    this.#bar.replaceChildren(
      group("shape of the cut",
        make("plane", "cut with one plane", flat, () => cut.set({ shape: "plane" })),
        make("corner", "remove a corner", !flat, () => { cut.face(); cut.set({ shape: "octant" }); })),
      group("direction", ...["x", "y", "z"].map(side), ...(flat
        ? [make("view", "cut across your view", cut.direction === "view", () => cut.set({ direction: "view" }))] : [])),
      this.#slider,
      group("parts",
        make("ghost", "show the removed side as a ghost", cut.ghost, () => cut.set({ ghost: !cut.ghost })),
        make(kept ? `whole ${kept}` : "whole", "click a part to keep it whole, or to cut it again", this.#keep,
          () => { this.#keep = !this.#keep; })));
  }
}
