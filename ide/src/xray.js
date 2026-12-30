/**
 * X-RAY, a prototype: a cut that moves through the model on screen
 * (agent-plans/2026-12-30-xray-view.md). `?xray` in the address turns it on.
 *
 * The cut is a control of the view. It changes no part, no pose and no build: it adds
 * objects of its own to the scene, and it puts back each material when it goes off.
 * Its seam to the viewport is the argument of `attach`.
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
 * A UNIT is a skin that closes: a part of the direct viewport, or a fragment of a piece of
 * a `break` (`view/explosion.js`), whose file has one mesh for each of its materials.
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
vec3 cutP, cutG, cutV;`);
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
      // the pattern and the light read the point on the cut
      .split("\n").map((l) => (/^\s*varying/.test(l) ? l : l
        .replace(/\bvAitnaP\b/g, "cutP").replace(/\bvAitnaG\b/g, "cutG")
        .replace(/\bvViewPosition\b/g, "cutV"))).join("\n");
    shader.fragmentShader = put(src, "void main() {", `void main() {
  // where the ray leaves the removed region; the fragment is at t = 1
  vec3 ray = vCutW - cameraPosition;
  float enter = 0.0, leave = 1e20; int last = -1;
  for (int i = 0; i < ${MAX}; i++) {
    if (i >= cutCount) break;
    float along = dot(ray, cutPlane[i].xyz), gap = cutPlane[i].w - dot(cameraPosition, cutPlane[i].xyz);
    if (along > 0.0) enter = max(enter, gap / along);
    else if (along < 0.0 && gap / along < leave) { leave = gap / along; last = i; }
    else if (along == 0.0 && gap >= 0.0) leave = -1.0;
  }
  bool cutOut = cutGone(vCutW) || last < 0 || leave <= enter || leave > 1.0001;
  if (last < 0) { last = 0; leave = 1.0; }
  vec3 at = cameraPosition + leave * ray;
  vec3 cutN = normalize((viewMatrix * vec4(cutPlane[last].xyz, 0.0)).xyz);
  cutP = (cutToP * vec4(at, 1.0)).xyz;
  cutG = (cutToG * vec4(cutP, 1.0)).xyz;
  cutV = -(viewMatrix * vec4(at, 1.0)).xyz;`);
  };
  mat.customProgramCacheKey = () => `${source.customProgramCacheKey()}|cut-cap`;
  return mat;
}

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

/** The number of edges that do not close in one skin of several geometries: 0 for the
 *  skin of a solid, all for a sheet with two sides. */
export function openEdges(geometries) {
  const box = new THREE.Box3();
  for (const g of geometries) box.union(new THREE.Box3().setFromBufferAttribute(g.getAttribute("position")));
  const { center, radius } = box.getBoundingSphere(new THREE.Sphere());
  const step = Math.max(radius, 1e-9) * 4e-6;
  const ids = new Map();
  // an edge of a closed skin runs as many times in each direction
  const edges = new Map();
  let volume = 0;
  const corners = [0, 1, 2].map(() => new THREE.Vector3());
  for (const geometry of geometries) {
    const pos = geometry.getAttribute("position");
    const index = geometry.index.array;
    const id = new Uint32Array(pos.count);
    for (let i = 0; i < pos.count; i++) {
      const k = `${Math.round(pos.getX(i) / step)},${Math.round(pos.getY(i) / step)},${Math.round(pos.getZ(i) / step)}`;
      id[i] = ids.get(k) ?? (ids.set(k, ids.size), ids.size - 1);
    }
    for (let i = 0; i < index.length; i += 3) {
      const t = [id[index[i]], id[index[i + 1]], id[index[i + 2]]];
      if (t[0] === t[1] || t[1] === t[2] || t[2] === t[0]) continue;
      for (let k = 0; k < 3; k++) {
        const [a, b] = [t[k], t[(k + 1) % 3]];
        const key = Math.min(a, b) * 0x4000000 + Math.max(a, b);
        edges.set(key, (edges.get(key) ?? 0) + (a < b ? 1 : -1));
      }
      const [a, b, c] = corners.map((v, k) => v.fromBufferAttribute(pos, index[i + k]).sub(center));
      volume += a.dot(b.cross(c)) / 6;
    }
  }
  let open = 0;
  for (const v of edges.values()) if (v) open++;
  if (open) return open;
  // A sheet with two sides closes too, and it has no inside.
  return volume > 1e-8 * radius ** 3 ? 0 : edges.size;
}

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

// The units of a model: `{ name, meshes, inside, space }`. `inside` is the material of the
// cut face, and `space()` takes a point of the world to the texture space of that face.
function unitsOf(roots, facts) {
  const units = [];
  const fillings = new Map();
  // the material that covers the largest part, for a part that names no filling
  const look = (meshes) => {
    const count = new Map();
    for (const mesh of meshes) {
      const list = [mesh.material].flat();
      const groups = Array.isArray(mesh.material) ? mesh.geometry.groups
        : [{ materialIndex: 0, count: mesh.geometry.index.count }];
      for (const g of groups) count.set(list[g.materialIndex], (count.get(list[g.materialIndex]) ?? 0) + g.count);
    }
    return [...count].sort((a, b) => b[1] - a[1])[0][0];
  };
  const [model, ...groups] = roots;
  for (const mesh of model.children) {
    if (!mesh.isMesh) continue;
    const { partName: name, inside } = mesh.userData;
    fillings.set(name, inside);
    units.push({ name, meshes: [mesh], inside: inside ?? look([mesh]),
      space: (m) => m.copy(mesh.matrixWorld).invert().premultiply(facts(mesh.geometry).matrix) });
  }
  for (const group of groups) {
    group.traverse((node) => {
      const name = node.userData.aitna_part_id?.replaceAll("::", "__");
      if (!name) return;
      const meshes = node.isMesh ? [node] : node.children.filter((c) => c.isMesh);
      if (!meshes.length) return;
      // a fragment is in the coordinates of its part, with the axes of glTF
      units.push({ name, meshes, inside: fillings.get(name) ?? look(meshes),
        space: (m) => m.copy(node.matrixWorld).invert().premultiply(Z_UP) });
    });
  }
  return units;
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
  /** @param {{scene: THREE.Scene, camera: THREE.Camera, roots: () => THREE.Object3D[]}} view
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
    this.facts = new WeakMap();
    this.closed = new WeakMap();
    this.ghostMaterial = ghostMaterial(this.uniforms);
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
    return this.units.map(({ name, open, inside }) => ({ name, open, inside: inside.name,
      whole: this.whole.has(name) }));
  }

  factsOf(geometry) {
    let f = this.facts.get(geometry);
    if (!f) this.facts.set(geometry, f = textureMap(geometry));
    return f;
  }

  openOf(meshes) {
    const [first] = meshes;
    if (!this.closed.has(first.geometry)) this.closed.set(first.geometry, openEdges(meshes.map((m) => m.geometry)));
    return this.closed.get(first.geometry);
  }

  remove() {
    for (const u of this.units) {
      for (const d of u.draws) {
        if (d.mesh.material === d.cut) d.mesh.material = d.source;
        d.capGeometry?.dispose();
      }
      for (const [, copy] of u.copies) copy.dispose();
      u.cap?.dispose();
    }
    this.units = [];
    this.root.clear();
    this.root.removeFromParent();
    this.shown = "";
  }

  apply(roots) {
    this.remove();
    this.shown = this.signature(roots);
    this.view.scene.add(this.root);
    this.box = new THREE.Box3().setFromObject(roots[0]);
    const twin = (geometry, material, order) => {
      const t = new THREE.Mesh(geometry, material);
      t.matrixAutoUpdate = t.matrixWorldAutoUpdate = false;   // `frame` writes its place
      t.renderOrder = order;
      t.raycast = () => {};
      this.root.add(t);
      return t;
    };
    this.units = unitsOf(roots, (g) => this.factsOf(g));
    for (const unit of this.units) {
      Object.assign(unit, { open: this.openOf(unit.meshes), copies: new Map(), draws: [] });
      const copyOf = (m) => {
        if (!unit.copies.has(m)) unit.copies.set(m, openMaterial(m, this.uniforms, unit.open > 0));
        return unit.copies.get(m);
      };
      const whole = this.whole.has(unit.name);
      if (!unit.open && !whole) {
        unit.own = { cutToP: { value: new THREE.Matrix4() },
          cutToG: { value: this.factsOf(unit.meshes[0].geometry).box } };
        unit.cap = capMaterial(unit.inside, this.uniforms, unit.own);
      }
      for (const mesh of unit.meshes) {
        const source = mesh.material;
        const draw = { mesh, source, cut: source };
        unit.draws.push(draw);
        if (whole) continue;
        mesh.material = draw.cut = Array.isArray(source) ? source.map(copyOf) : copyOf(source);
        if (unit.cap) {
          // the same buffers with no groups, for one material
          const g = draw.capGeometry = new THREE.BufferGeometry();
          g.setIndex(mesh.geometry.index);
          for (const [k, a] of Object.entries(mesh.geometry.attributes)) g.setAttribute(k, a);
          g.boundingSphere = mesh.geometry.boundingSphere;
          draw.cap = twin(g, unit.cap, 0);
        }
        draw.ghost = twin(mesh.geometry, this.ghostMaterial, 5);
      }
    }
  }

  // Changes when the scene has other meshes, or when the user keeps another part whole.
  signature(roots) {
    return `${roots.map((r) => `${r.id}:${r.children.length}`)}|${[...this.whole]}`;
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
    const roots = this.view.roots();
    if (this.signature(roots) !== this.shown) this.apply(roots);
    this.planes();
    for (const { draws, copies, cap, own, space, inside } of this.units) {
      // a slider of the editor writes its number into the material itself
      for (const [from, to] of copies) follow(from, to);
      if (cap) {
        follow(inside, cap);
        space(own.cutToP.value);
      }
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

  /** The part that a ray sees through the cut. A cut face belongs to its part. */
  pick(raycaster) {
    const hits = [];
    for (const { name, meshes } of this.units) {
      for (const mesh of meshes) {
        if (!seen(mesh)) continue;
        const { material } = mesh;
        mesh.material = this.both ??= new THREE.MeshBasicMaterial({ side: THREE.DoubleSide });
        for (const hit of raycaster.intersectObject(mesh, false)) {
          if (this.whole.has(name) || !this.gone(hit.point)) hits.push({ name, distance: hit.distance });
        }
        mesh.material = material;
      }
    }
    return hits.sort((a, b) => a.distance - b.distance)[0]?.name ?? null;
  }
}

// ---- the panel of the prototype --------------------------------------------------

const STYLE = `
#xray{position:absolute;left:12px;bottom:12px;z-index:30;display:grid;gap:8px;width:248px;padding:12px;
  border-radius:10px;background:#141a22ee;border:1px solid #2a3440;color:#dbe4ee;font:13px/1.35 system-ui,sans-serif}
#xray .row{display:flex;gap:4px;align-items:center}
#xray button{flex:1;padding:6px 4px;border:1px solid #2f3b49;border-radius:6px;background:#1b232d;color:inherit;font:inherit;cursor:pointer}
#xray button[aria-pressed=true]{background:#27577f;border-color:#4aa3ff}
#xray button:focus-visible,#xray input:focus-visible{outline:2px solid #4aa3ff;outline-offset:1px}
#xray input{width:100%;margin:0;accent-color:#4aa3ff}
#xray .note{color:#9fb0c2;font-size:12px}
#xray[data-on=false] .more{display:none}`;

/** Start the prototype on the viewport of the editor. */
export function attach({ scene, camera, canvas, roots }) {
  const xray = new Xray({ scene, camera, roots });
  const style = document.createElement("style");
  style.textContent = STYLE;
  document.head.append(style);
  const panel = document.createElement("section");
  panel.id = "xray";
  panel.setAttribute("aria-label", "X-ray");
  canvas.parentElement.append(panel);
  let keep = false;

  const button = (text, pressed, act, title) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = text;
    if (title) b.title = title;
    b.setAttribute("aria-pressed", String(pressed));
    b.addEventListener("click", () => { act(); draw(); });
    return b;
  };
  const row = (...items) => {
    const r = document.createElement("div");
    r.className = "row more";
    r.append(...items);
    return r;
  };
  const slider = document.createElement("input");
  Object.assign(slider, { type: "range", min: 0, max: 1, step: 0.001, value: xray.at });
  slider.setAttribute("aria-label", "Position of the cut");
  slider.addEventListener("input", () => xray.set({ at: Number(slider.value) }));

  function draw() {
    panel.dataset.on = String(xray.on);
    slider.value = xray.at;
    const top = document.createElement("div");
    top.className = "row";
    top.append(button("X-ray", xray.on, () => { xray.face(); xray.set({ on: !xray.on }); }));
    const flat = xray.shape === "plane";
    const face = (k) => {
      if (!flat || xray.direction === k) xray.set({ flip: { ...xray.flip, [k]: -xray.flip[k] } });
      else xray.set({ direction: k });
    };
    const sign = (k) => `${xray.flip[k] > 0 ? "+" : "\u2212"}${k.toUpperCase()}`;
    const note = document.createElement("div");
    note.className = "note more";
    const open = xray.report().filter((p) => p.open).length;
    note.textContent = [keep ? "Click a part to keep it whole, or to cut it again." : "",
      open ? `${open} open ${open === 1 ? "part has" : "parts have"} no inside, so no cut face.` : ""]
      .filter(Boolean).join(" ");
    panel.replaceChildren(top,
      row(button("Plane", flat, () => xray.set({ shape: "plane" })),
        button("Corner", !flat, () => { xray.face(); xray.set({ shape: "octant" }); })),
      row(...["x", "y", "z"].map((k) => button(sign(k), flat && xray.direction === k, () => face(k),
        flat ? "Cut along this axis; click again for the other side" : "Take the corner from the other side")),
      ...(flat ? [button("View", xray.direction === "view", () => xray.set({ direction: "view" }))] : [])),
      row(slider),
      row(button("Ghost", xray.ghost, () => xray.set({ ghost: !xray.ghost }), "Show the removed side"),
        button("Keep whole", keep, () => { keep = !keep; })),
      note);
  }

  // A click, and not a drag of the camera.
  let down = null;
  canvas.addEventListener("pointerdown", (e) => { down = [e.clientX, e.clientY]; }, true);
  canvas.addEventListener("pointerup", (e) => {
    if (!xray.on || !keep || !down || Math.hypot(e.clientX - down[0], e.clientY - down[1]) > 4) return;
    const r = canvas.getBoundingClientRect();
    const ray = new THREE.Raycaster();
    ray.setFromCamera(new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1,
      1 - ((e.clientY - r.top) / r.height) * 2), camera);
    const name = xray.pick(ray);
    // the click is for the cut, so the editor must not select the part too
    canvas.dispatchEvent(new PointerEvent("pointercancel", { pointerId: e.pointerId }));
    if (!name) return;
    if (!xray.whole.delete(name)) xray.whole.add(name);
    draw();
  }, true);
  draw();
  window.__xray = Object.assign(xray, { draw });
  return xray;
}
