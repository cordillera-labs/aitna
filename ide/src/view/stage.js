/**
 * The 3D half of `<aitna-view>`: it loads a model, plays its clip and draws it. A model is
 * a GLB, or a snapshot of the compiler (`three-target.js`), whose patterns are shaders.
 *
 * ONE WebGL context draws every element of the page. A browser allows about 16
 * contexts and fewer on a phone. The shared renderer draws a view into its own
 * canvas, and the element copies the pixels to a 2D canvas. That canvas keeps its
 * last picture when the view is released.
 *
 * The picture has a transparent background with a soft shadow on the ground, so
 * the page behind it is the studio.
 */
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { MeshoptDecoder } from "three/addons/libs/meshopt_decoder.module.js";
import { compileShaders } from "../../shared/cell-stage.js";
import { ChangedParts, changedParts, shapesOf } from "../../shared/changed-parts.js";
import { dofsAt, ownersOf, poseAt, rigOf } from "../../shared/clip.js";
import { jointLocal, matmul, partWorlds, sweepValue, translate } from "../../shared/pose.mjs";
import { Explosion } from "../../shared/explosion.js";
import { Pace } from "../../shared/pace.js";
import { animationNames, clipNames, shownAnimations } from "../../shared/clips.js";
import { release, studio } from "../../shared/studio.js";
import { DirectScene } from "../../shared/three-target.js";
import { Orbit } from "./orbit.js";

const FOV = 26;
const MARGIN = 1.06;
const MAX_RATIO = 2;               // the largest device pixel ratio that is drawn
const FIT_POSES = 8;               // poses of the clip that the framing must hold
const OUTLINE = 24;                // directions on the screen that stand for the silhouette of a mesh
const TURNTABLE = 0.16;            // radians for each second, for a model with no clip
const SHARP = 160;                 // milliseconds of rest before the picture gets all its pixels back
const DEFAULT_VIEW = [0.9, -1.1, 0.65];

const loader = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder);
const active = new Set();
let shared = null;                 // { renderer, canvas, environment }
let ticking = false;
let last = 0;
let first = true;                  // the next frame has no moving frame before it
let sharpen = 0;                   // the timer of the picture with all its pixels
const pace = new Pace();

// The light of the pictures: a white room with a bright ceiling, one long softbox on each
// side and a dark floor. A metal shows its shape by the edges between these areas.
const { smoothstep } = THREE.MathUtils;
const LAMPS = [[[0.9, -0.5, 0.75], 5], [[-0.8, -0.75, 0.55], 2.6], [[-0.25, 1, 0.6], 3.2]]
  .map(([d, power]) => [new THREE.Vector3(...d).normalize(), power]);
function softboxes(dir) {
  let v = 0.06 + 0.5 * smoothstep(dir.z, -0.15, 0.25) + 0.9 * smoothstep(dir.z, 0.55, 1);
  for (const [lamp, power] of LAMPS) v += power * smoothstep(dir.dot(lamp), 0.86, 0.95);
  return [v, v, v * 1.03];
}

function gl() {
  if (shared) return shared;
  const canvas = document.createElement("canvas");
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true });
  renderer.setClearColor(0x000000, 0);
  renderer.toneMapping = THREE.NeutralToneMapping;   // as `tools/readme/studio.py`
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.VSMShadowMap;
  renderer.shadowMap.autoUpdate = false;             // `paint` says when a shadow changes
  renderer.setScissorTest(true);
  const pmrem = new THREE.PMREMGenerator(renderer);
  const sky = studio(softboxes);
  const environment = pmrem.fromEquirectangular(sky).texture;
  sky.dispose();
  pmrem.dispose();
  shared = { renderer, canvas, environment };
  // The browser can take the context away. Three restores its own state; the
  // environment is a render target and must be made again.
  canvas.addEventListener("webglcontextrestored", () => {
    shared = null;
    for (const view of active) view.relight();
  });
  return shared;
}

function tick(now) {
  const dt = Math.min(0.1, (now - last) / 1000);
  if (!first) pace.frame((now - last) / 1000);
  first = false;
  last = now;
  let more = false;
  for (const view of active) more = view.step(dt) || more;
  ticking = more;
  if (more) requestAnimationFrame(tick);
  else {
    pace.rest();
    clearTimeout(sharpen);
    sharpen = setTimeout(() => { for (const view of active) view.sharpen(); }, SHARP);
  }
}

function wake() {
  if (ticking) return;
  ticking = true;
  first = true;
  clearTimeout(sharpen);
  last = performance.now();
  requestAnimationFrame(tick);
}

/** The bytes of a GLB from `url`. The build stores a GLB with gzip, because a static host seldom compresses one. */
export async function fetchModel(url, signal) {
  const reply = await fetch(url, { signal });
  if (!reply.ok) throw new Error(`${url}: ${reply.status}`);
  const bytes = await reply.arrayBuffer();
  const head = new Uint8Array(bytes, 0, 2);
  if (head[0] !== 0x1f || head[1] !== 0x8b) return bytes;
  return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
}

// The exporter samples the jump of a belt back to its start as one fast slide
// (AUTHORING_ISSUES AF-112). The belt runs on instead: its marks repeat, so the
// loop still closes. `tools/readme/studio.py::run_on` is the same rule.
function runOn(clip) {
  for (const { name, times, values } of clip.tracks) {
    const n = times.length;
    if (!name.endsWith(".position") || n < 4) continue;
    for (let axis = 0; axis < 3; axis++) {
      const at = (k) => values[(n - k) * 3 + axis];
      const step = at(2) - at(3), jump = at(1) - at(2);
      if (jump * step < 0 && Math.abs(jump) > 5 * Math.abs(step)) {
        values[(n - 1) * 3 + axis] = at(2) + step;
      }
    }
  }
}

const TO_YUP = new THREE.Matrix4().makeRotationX(-Math.PI / 2);
const TO_ZUP = TO_YUP.clone().invert();

export class View {
  /**
   * `canvas` is the 2D canvas of the element. `direction` points from the model to
   * the camera, Z up. `aspect` is the shape of the poster: the model fits a frame of
   * this shape, and the frame fits the canvas as `object-fit: contain` does.
   */
  constructor(canvas, { direction, aspect = null, start = 0, onFrame = () => {} } = {}) {
    this.canvas = canvas;
    this.context = canvas.getContext("2d");
    this.aspect = aspect;
    this.onFrame = onFrame;
    this.time = start;
    this.playing = false;
    this.visible = false;
    this.dirty = false;
    this.model = null;
    this.parts = new DirectScene();           // the resources that two snapshots share
    this.fit = null;
    const d = new THREE.Vector3(...(direction || DEFAULT_VIEW)).normalize();
    this.orbit = new Orbit(Math.atan2(d.y, d.x), Math.acos(d.z), () => this.redraw());
    this.camera = new THREE.PerspectiveCamera(FOV, 1, 0.01, 100);
    this.camera.up.set(0, 0, 1);
    this.scene = new THREE.Scene();
    this.scene.environmentIntensity = 0.75;
    this.key = new THREE.DirectionalLight(0xffffff, 1.9);
    this.key.castShadow = true;
    this.key.shadow.mapSize.set(1024, 1024);
    this.key.shadow.radius = 9;
    this.rim = new THREE.DirectionalLight(0xbcd4ff, 0.5);
    this.floor = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.ShadowMaterial({ opacity: 0.32 }));
    this.floor.receiveShadow = true;
    this.scene.add(this.key, this.key.target, this.rim, this.rim.target, this.floor);
    this.glow = new ChangedParts(this.scene);
    this.settled = null;                      // the shapes of the last model with its motion
    this.glowing = null;                      // the new shapes of the last build without one
    this.pieces = null;                       // the explosion slider (`breaks`)
    active.add(this);
  }

  get duration() { return this.model?.clip?.duration || 0; }

  /** True when the picture can move: a clip plays, and a model without one turns. */
  get moves() { return !!this.model; }

  /**
   * Swap a model in: the bytes of a GLB, or `{ three, asset, tracks }` of the compiler. The
   * time and the camera stay. It throws when the browser cannot draw a snapshot, and the
   * model on screen stays.
   *
   * `frozen` shows a build of ONE time of the clock, so the clock stands. `hand` is the list of the joints
   * of a pose by hand, and it holds them. The parts that differ from the last whole model glow, and
   * the answer counts them in `changed`.
   */
  async show(source, { refit = false, frozen = false, hand = null } = {}) {
    const turn = this.turn = (this.turn || 0) + 1;
    // The first pose by hand goes there from the pose of the clip.
    const from = hand && !this.held && this.model?.meshes ? this.dofsNow() : null;
    const model = source.three ? await this.fromSnapshot(source, turn) : await this.fromGlb(source, turn);
    if (!model) return null;
    this.model = model;
    this.held = null;
    this.frozen = frozen;
    this.shade();
    if (refit) pace.reset();
    this.mark(model, frozen);
    this.scene.add(model.root);
    this.scene.environment = gl().environment;
    // A build of one time says too little about the room that the motion needs.
    if (!frozen) this.measure(refit);
    if (hand) this.hold(hand, from ? 0.3 : 0, from);
    else if (frozen) this.hold(this.atClock(source.asset), 0);
    this.redraw();
    return model;
  }

  // Compare the shapes with those of the last whole model, and let the new ones glow.
  mark(model, frozen) {
    model.changed = 0;
    if (!model.meshes) { this.settled = null; this.glow.clear(); return; }
    const parts = new Map(model.meshes.map(({ name, list }) => [name, list]));
    model.count = parts.size;
    if (this.settled) {
      const names = changedParts(this.settled, parts);
      const key = names.map((n) => parts.get(n).map((m) => m.geometry.uuid)).join();
      model.changed = names.length;
      // The build with the motion follows the build of the same values, and it is no other change.
      if (this.glowing !== null && (!frozen || key === this.glowing)) this.glow.follow(parts);
      else if (names.length) this.glow.show(names, parts);
      else if (frozen) this.glow.clear();
      else this.glow.follow(parts);
      this.glowing = key;
    }
    if (!frozen) { this.settled = shapesOf(parts); this.glowing = null; }
  }

  /** The keys of the resources on screen, which a new snapshot can leave out. */
  known() { return this.model?.meshes ? this.parts.known() : []; }

  // The joints of a build that has the clocks as params. A channel that moves a joint directly is no param.
  atClock(asset) {
    const direct = new Map((rigOf(asset, null)?.channels ?? []).map((ch) => (
      [ch.joint, sweepValue(ch.meta, (this.time / ch.period) % 1)])));
    return asset.joints.map((j) => (direct.has(j.id) ? { ...j, rest: direct.get(j.id) } : j));
  }

  /**
   * Write new numbers into the model on screen (`shared/instant.js`): its materials, its joints and the table of its
   * channels. `hand` holds the joints at rest, in place of the clip. False when this model cannot take them.
   */
  adjust({ asset, materials, tracks, hand }) {
    const { model } = this;
    if (!model?.meshes || !this.parts.adjust(materials)) return false;
    model.joints = asset.joints;
    this.motionOf(model, asset, tracks);
    this.shade();
    if (hand) this.hold(asset.joints, this.held ? this.held.seconds * (1 - this.held.at) : 0.3);
    else this.held = null;
    this.redraw();
    return true;
  }

  // The clip of a GLB starts each channel at the start of its domain. The first model is a GLB,
  // so a snapshot does the same and the motion does not jump.
  motionOf(model, asset, tracks) {
    model.rig = rigOf(asset, tracks);
    for (const channel of model.rig?.channels ?? []) channel.start = 0;
    model.clip = model.rig && { duration: model.rig.loop };
  }

  async fromSnapshot({ three, asset, tracks }, turn) {
    const built = await this.parts.build(three, { keepRasters: true });
    const { root } = built;
    try {
      root.traverse((o) => { if (o.isMesh) o.castShadow = o.receiveShadow = true; });
      if (built.fresh && turn === this.turn) {
        this.scene.environment = gl().environment;
        await compileShaders(gl().renderer, root, this.camera, this.scene);
      }
    } catch (error) { this.parts.abandon(built); throw error; }
    if (turn !== this.turn) { this.parts.abandon(built); return null; }
    this.drop(built);
    const meshes = [...built.partMeshes].map(([name, list]) => ({ name, list, rest: list.map((m) => m.matrix.clone()) }));
    const model = { root, mixer: null, meshes, joints: asset.joints, owner: ownersOf(asset), extras: {}, names: asset.clips ?? clipNames(asset.channels) };
    this.motionOf(model, asset, tracks);
    return model;
  }

  async fromGlb(bytes, turn) {
    const gltf = await loader.parseAsync(bytes, "");
    if (turn !== this.turn) { release(gltf.scene); return null; }
    const root = new THREE.Group();
    root.rotation.x = Math.PI / 2;            // the file is Y-up, Aitna is Z-up
    root.add(gltf.scene);
    root.traverse((o) => { if (o.isMesh) o.castShadow = o.receiveShadow = true; });
    const clips = shownAnimations(gltf.animations, this.clip);
    let mixer = null;
    if (clips.length) {
      mixer = new THREE.AnimationMixer(gltf.scene);
      for (const clip of clips) { runOn(clip); mixer.clipAction(clip).play(); }
    }
    this.drop();
    const joints = new Map();
    const moving = [];                        // the parts that move with no joint, at rest
    root.traverse((o) => {
      if (o.userData.aitna_joint_id) joints.set(o.userData.aitna_joint_id, o);
      if (o.userData.aitna_motion_of) {
        moving.push({ node: o, position: o.position.clone(), quaternion: o.quaternion.clone(),
          scale: o.scale.clone() });
      }
    });
    return { root, mixer, clip: clips[0] || null, clips, animations: gltf.animations, joints, moving, extras: gltf.scene.userData || {} };
  }

  /** The names of the clips of the model on screen. */
  get clips() { return this.model?.names ?? (this.model?.animations ? animationNames(this.model.animations) : []); }

  /** Play the clip `name` from its start. False when the model on screen needs a build for it. */
  play(name) {
    this.clip = name;
    const { model } = this;
    if (!model?.mixer) return false;
    model.mixer.stopAllAction();
    model.clips = shownAnimations(model.animations, name);
    model.clip = model.clips[0];
    for (const clip of model.clips) { runOn(clip); model.mixer.clipAction(clip).play(); }
    this.seek(0);
    return true;
  }

  relight() { if (this.model) { this.shade(); this.scene.environment = gl().environment; this.redraw(); } }

  /** Release the model, but not what the snapshot `next` uses again. The 2D canvas keeps the last picture. */
  drop(next = null) {
    if (next) this.parts.commit(next);
    if (!this.model) return;
    this.model.mixer?.stopAllAction();
    this.scene.remove(this.model.root);
    if (!this.model.meshes) release(this.model.root);
    else if (!next) this.parts.clear();
    this.model = null;
  }

  dispose() {
    this.turn = (this.turn || 0) + 1;
    this.glow.dispose();
    this.drop();
    this.key.shadow.dispose();
    this.floor.geometry.dispose();
    this.floor.material.dispose();
    active.delete(this);
  }

  pose(time) {
    const { mixer, root, rig, meshes, joints, owner } = this.model;
    if (!this.held) {
      mixer?.setTime(time);
      if (rig) this.place(poseAt(rig, time));
      else if (meshes && joints.length) this.place(partWorlds(joints, owner, this.dofsNow()));   // no clock: a slider moves them
    } else if (meshes) this.place(partWorlds(this.held.records, this.model.owner, this.held.dofs));
    root.updateMatrixWorld(true);
  }

  // Write the places of the parts of a snapshot. A part that is not in `places` is at rest.
  place(places) {
    for (const { name, list, rest } of this.model.meshes) {
      const at = places.get(name);
      list.forEach((mesh, i) => (at ? mesh.matrix.set(...at) : mesh.matrix.copy(rest[i])));
    }
  }

  // The joint values of the picture now, for a snapshot.
  dofsNow() {
    const { joints, rig } = this.model;
    return { ...Object.fromEntries(joints.map((j) => [j.id, j.rest ?? 0])),
      ...(this.held ? this.held.dofs : rig && dofsAt(rig, this.time)) };
  }

  /**
   * Hold the joints at the values `rest` of these records, in place of the clip. The pose
   * law is `pose.mjs`. With `seconds` the joints go there from where they are.
   */
  hold(records, seconds = 0, before = null) {
    if (!this.model) return;
    this.shade();
    if (this.model.meshes) {
      const from = before ?? this.dofsNow();
      const targets = records.map((j) => {
        const to = j.rest ?? 0, by = to - (from[j.id] ?? to);
        // A joint that turns takes the short way.
        return { id: j.id, to, by: ["slide", "travel"].includes(j.kind) ? by : by - 2 * Math.PI * Math.round(by / (2 * Math.PI)) };
      });
      this.held = { records, targets, dofs: from, seconds, at: 0 };
      this.approach(0);
      this.redraw();
      return;
    }
    const by = new Map(records.map((j) => [j.id, j]));
    const m = new THREE.Matrix4();
    const targets = [];
    for (const j of records) {
      const node = this.model.joints.get(j.id);
      if (!node) continue;
      const parent = by.get(j.parent);
      const local = jointLocal(j, j.rest);
      const [x, y, z] = parent && parent.kind !== "travel" ? parent.pivot : [0, 0, 0];
      m.set(...matmul(translate([-x, -y, -z]), local)).premultiply(TO_YUP).multiply(TO_ZUP);
      const to = { node, position: new THREE.Vector3(), quaternion: new THREE.Quaternion(),
        position0: node.position.clone(), quaternion0: node.quaternion.clone() };
      m.decompose(to.position, to.quaternion, new THREE.Vector3());
      targets.push(to);
    }
    // The file is the build for these values, so its other parts go to their rest pose.
    for (const rest of this.model.moving) {
      const { node } = rest;
      targets.push({ ...rest, position0: node.position.clone(),
        quaternion0: node.quaternion.clone(), scale0: node.scale.clone() });
    }
    this.held = { targets, seconds, at: 0 };
    this.approach(0);
    this.redraw();
  }

  approach(dt) {
    const { held } = this;
    if (!held || held.at >= 1) return false;
    held.at = held.seconds ? Math.min(1, held.at + dt / held.seconds) : 1;
    const k = held.at * (2 - held.at);
    if (held.records) {
      held.dofs = Object.fromEntries(held.targets.map(({ id, to, by }) => [id, to - by * (1 - k)]));
      return true;
    }
    for (const { node, position0, position, quaternion0, quaternion, scale0, scale } of held.targets) {
      node.position.lerpVectors(position0, position, k);
      node.quaternion.slerpQuaternions(quaternion0, quaternion, k);
      if (scale) node.scale.lerpVectors(scale0, scale, k);
    }
    return true;
  }

  /** Give the joints back to the clip. */
  letGo() {
    if (!this.held) return;
    this.held = null;
    const { mixer, clips } = this.model || {};
    // The mixer writes only values that changed since its last write, so it starts again.
    if (mixer) { mixer.stopAllAction(); clips.forEach((clip) => mixer.clipAction(clip).play()); }
    this.redraw();
  }

  // The vertices of each mesh that lie farthest in OUTLINE directions of the first screen.
  // The silhouette is the measure, because the corners of a bounding box lie far
  // outside a round model.
  outline() {
    const { right, up } = this.orbit.home();
    const v = new THREE.Vector3();
    const out = [];
    this.model.root.traverse((o) => {
      const at = o.isMesh && o.geometry.getAttribute("position");
      if (!at) return;
      const best = Array.from({ length: OUTLINE }, (_, k) => {
        const c = Math.cos(2 * Math.PI * k / OUTLINE), s = Math.sin(2 * Math.PI * k / OUTLINE);
        return { d: right.map((r, axis) => c * r + s * up[axis]), reach: -Infinity, i: 0 };
      });
      for (let i = 0; i < at.count; i++) {
        v.fromBufferAttribute(at, i).applyMatrix4(o.matrixWorld);
        for (const b of best) {
          const reach = b.d[0] * v.x + b.d[1] * v.y + b.d[2] * v.z;
          if (reach > b.reach) { b.reach = reach; b.i = i; }
        }
      }
      out.push({ o, at, picks: [...new Set(best.map((b) => b.i))] });
    });
    return out;
  }

  // ---- the pieces of a `break` ------------------------------------------------
  /** Add the slider that pulls the pieces apart, in the element `bar`. `request()` gives the bytes of the pieces. */
  breaks({ bar, request, cancel = () => {}, value = 0, changed }) {
    this.pieces = new Explosion({ scene: this.scene, bar, request, cancel, restOf: () => null, name: "pull apart",
      lend: (name, mat) => this.parts.lend(name, mat),
      changed: () => { this.shade(); this.redraw(); changed?.(); } });
    this.pieces.value = value;
    this.apart = value;
  }

  // The meshes of a part: those of a snapshot, or the nodes of a GLB.
  meshesOf(part) {
    const { meshes, root } = this.model;
    if (meshes) return meshes.find((m) => m.name === part)?.list ?? [];
    const out = [];
    root.traverse((o) => { if (o.userData.aitna_part_id?.replaceAll("::", "__") === part) out.push(o); });
    return out;
  }

  pullApart() { this.pieces?.frame(() => null, (part) => this.meshesOf(part)); }

  // The framing holds the pieces at their first place, and it moves out for a wider one.
  fitNow() {
    const { fit, wide, apart, pieces } = this;
    if (!wide || !pieces || pieces.value <= apart) return fit;
    const k = (pieces.value - apart) / (1 - apart);
    return { target: fit.target.clone().lerp(wide.target, k), distance: fit.distance + (Math.max(fit.distance, wide.distance) - fit.distance) * k,
      radius: Math.max(fit.radius, wide.radius) };
  }

  /** The shapes changed, so the shadow is old. */
  shade() { this.shaded = null; }

  // The shadow changes with the pose and not with the camera. So a model that only turns before the
  // camera keeps its shadow, and its shapes are drawn one time and not two times.
  shadowKey() {
    const { model, held, time } = this;
    return held ? `held ${held.at}` : model.clip ? `clip ${time}` : "rest";
  }

  // The size of the model over its clip, and from it the light, the ground and the camera.
  measure(refit) {
    const box = new THREE.Box3();
    const points = [];
    const v = new THREE.Vector3();
    const poses = this.duration ? FIT_POSES : 1;
    this.pose(0);
    const outline = this.outline();
    for (let k = 0; k < poses; k++) {
      this.pose((k / poses) * this.duration);
      for (const { o, at, picks } of outline) {
        for (const i of picks) {
          v.fromBufferAttribute(at, i).applyMatrix4(o.matrixWorld);
          box.expandByPoint(v);
          points.push(v.x, v.y, v.z);
        }
      }
    }
    box.union(new THREE.Box3().setFromObject(this.model.root, true));
    this.pose(this.time);
    const centre = box.getCenter(new THREE.Vector3());
    // A model with no clip turns, so the framing must hold it from every side.
    for (let k = 1, n = this.duration ? 0 : points.length; k < FIT_POSES && n; k++) {
      const c = Math.cos(2 * Math.PI * k / FIT_POSES), s = Math.sin(2 * Math.PI * k / FIT_POSES);
      for (let i = 0; i < n; i += 3) {
        const x = points[i] - centre.x, y = points[i + 1] - centre.y;
        points.push(centre.x + c * x - s * y, centre.y + s * x + c * y, points[i + 2]);
      }
    }
    const radius = Math.max(1e-4, box.getSize(v).length() / 2);
    this.floor.position.set(centre.x, centre.y, box.min.z - radius * 0.001);
    this.floor.scale.setScalar(radius * 14);
    const { key, rim } = this;
    key.position.set(0.28, -0.5, 2.2).normalize().multiplyScalar(radius * 4).add(centre);
    key.target.position.copy(centre);
    rim.position.set(-2, 2, 1).add(centre);
    rim.target.position.copy(centre);
    if (this.pieces?.ready) {
      // the farthest corners of the pieces when they are apart in full
      const apart = this.pieces.value;
      const reach = [];
      for (const at of [this.apart, 1]) {
        this.pieces.value = at;
        this.pullApart();
        const far = [...points];
        for (const group of this.pieces.groups) {
          group.updateMatrixWorld(true);
          group.traverse((o) => {
            if (!o.isMesh) return;
            o.geometry.computeBoundingBox();
            const { min, max } = o.geometry.boundingBox;
            for (let i = 0; i < 8; i++) {
              v.set(i & 1 ? max.x : min.x, i & 2 ? max.y : min.y, i & 4 ? max.z : min.z).applyMatrix4(o.matrixWorld);
              far.push(v.x, v.y, v.z);
            }
          });
        }
        reach.push(this.frame(far, centre, radius * 1.4));
      }
      this.pieces.value = apart;
      this.pullApart();
      [this.near, this.wide] = reach;
    }
    const s = key.shadow.camera;
    s.left = s.bottom = -radius * 1.3;
    s.right = s.top = radius * 1.3;
    s.near = radius;
    s.far = radius * 8;
    s.updateProjectionMatrix();
    key.shadow.normalBias = radius * 0.004;
    key.shadow.bias = -0.0004;
    // The shadow belongs to the picture: a cut shadow shows the edge of the canvas.
    const light = v.subVectors(key.position, centre).normalize();
    for (let i = 0, n = points.length; i < n; i += 3) {
      const fall = (points[i + 2] - box.min.z) / light.z;
      points.push(points[i] - light.x * fall, points[i + 1] - light.y * fall, box.min.z);
    }
    const next = this.near && this.wide ? this.near : this.frame(points, centre, radius);
    // A new size of the model must be visible as a new size, so the framing moves
    // only when the model does not fit any more.
    if (refit || !this.fit || next.distance > this.fit.distance * 1.02) this.fit = next;
    this.fit.radius = Math.max(radius, this.fit.radius);
  }

  // The smallest distance that shows every point from the first direction, and the
  // point that the camera looks at.
  frame(points, centre, radius) {
    const { right, up, back } = this.orbit.home();
    const q = [];
    for (let i = 0; i < points.length; i += 3) {
      const x = points[i] - centre.x, y = points[i + 1] - centre.y, z = points[i + 2] - centre.z;
      const dot = (a) => x * a[0] + y * a[1] + z * a[2];
      q.push([dot(right), dot(up), dot(back)]);
    }
    const tanV = Math.tan(THREE.MathUtils.degToRad(FOV / 2)) / MARGIN;
    const extent = (aspect) => {
      let sx = 0, sy = 0, distance = 0, wide = 1;
      for (let pass = 0; pass < 5; pass++) {
        distance = radius * 0.1;
        for (const [x, y, z] of q) {
          distance = Math.max(distance, z + Math.abs(x - sx) / (tanV * aspect), z + Math.abs(y - sy) / tanV);
        }
        let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
        for (const [x, y, z] of q) {
          const w = distance - z, px = (x - sx) / w, py = (y - sy) / w;
          x0 = Math.min(x0, px); x1 = Math.max(x1, px); y0 = Math.min(y0, py); y1 = Math.max(y1, py);
        }
        sx += (x0 + x1) / 2 * distance;
        sy += (y0 + y1) / 2 * distance;
        wide = (x1 - x0) / (y1 - y0);
      }
      return { sx, sy, distance, wide };
    };
    this.aspect ||= Math.min(2, Math.max(1, extent(1.4).wide));
    const { sx, sy, distance } = extent(this.aspect);
    const target = centre.clone().addScaledVector(new THREE.Vector3(...right), sx)
      .addScaledVector(new THREE.Vector3(...up), sy);
    return { target, distance, radius };
  }

  // The picture stands, so it gets the pixels that it did not have while it moved.
  sharpen() { if (this.model && this.visible && this.drawn < 1) this.draw(1); }

  redraw() { this.dirty = true; if (this.visible) wake(); }
  setVisible(on) { this.visible = on; if (on) this.redraw(); }
  setPlaying(on) { this.playing = on; this.redraw(); }
  seek(time) { this.time = time; this.redraw(); }

  // One turn of the shared loop. Answers true while this view needs more turns.
  step(dt) {
    if (!this.visible || !this.model) return false;
    const { orbit, duration } = this;
    const approaching = this.approach(dt);
    if (this.frozen) { /* the build of this picture has one time only */ }
    else if (this.playing && duration) this.time = (this.time + dt) % duration;
    else if (this.playing && !orbit.held) orbit.azimuth += TURNTABLE * dt;
    const coasting = orbit.step(dt);
    const glows = this.glow.on;
    this.glowed = dt;
    if (glows || this.dirty || (this.playing && !this.frozen) || coasting || approaching) this.draw();
    return (this.playing && !this.frozen) || coasting || approaching || glows;
  }

  draw(scale = pace.scale) {
    const { canvas } = this;
    const ratio = Math.min(MAX_RATIO, globalThis.devicePixelRatio || 1) * scale;
    const w = Math.round(canvas.clientWidth * ratio), h = Math.round(canvas.clientHeight * ratio);
    if (!w || !h) return;                     // a hidden element: the next resize draws it
    this.dirty = false;
    this.drawn = scale;
    this.paint(w, h);
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    else this.context.clearRect(0, 0, w, h);
    this.context.drawImage(shared.canvas, 0, shared.canvas.height - h, w, h, 0, 0, w, h);
    this.onFrame(this.time);
  }

  paint(w, h) {
    const { renderer, canvas } = gl();
    if (canvas.width < w || canvas.height < h) {
      renderer.setSize(Math.max(canvas.width, w), Math.max(canvas.height, h), false);
    }
    this.pose(this.time);
    this.pullApart();
    this.glow.step(this.glowed || 0);
    this.glowed = 0;
    const { camera, orbit } = this, fit = this.fitNow();
    // `contain`: a canvas narrower than the frame moves the vertical angle out.
    const aspect = w / h;
    const half = Math.tan(THREE.MathUtils.degToRad(FOV / 2)) * Math.max(1, this.aspect / aspect);
    camera.aspect = aspect;
    camera.fov = THREE.MathUtils.radToDeg(2 * Math.atan(half));
    const back = orbit.direction();
    const distance = fit.distance / orbit.zoom;
    camera.position.set(...back).multiplyScalar(distance).add(fit.target);
    camera.lookAt(fit.target);
    camera.near = Math.max(fit.radius * 0.02, distance - fit.radius * 2.5);
    camera.far = distance + fit.radius * 10;
    camera.updateProjectionMatrix();
    renderer.setViewport(0, 0, w, h);
    renderer.setScissor(0, 0, w, h);
    const shadow = this.shadowKey();
    renderer.shadowMap.needsUpdate = shadow !== this.shaded;
    this.shaded = shadow;
    renderer.render(this.scene, camera);
  }

  /** The picture at one size, as a canvas. The site build makes the posters with it. */
  snapshot(w, h, background = null) {
    this.paint(w, h);
    const out = document.createElement("canvas");
    out.width = w;
    out.height = h;
    const c = out.getContext("2d");
    if (background) { c.fillStyle = background; c.fillRect(0, 0, w, h); }
    c.drawImage(shared.canvas, 0, shared.canvas.height - h, w, h, 0, 0, w, h);
    return out;
  }
}
