/**
 * The parts that a change made new glow for a moment, THROUGH the model. A slider can change a part that
 * lies inside, such as the dovetails of a drawer, and the picture then looks the same as before.
 *
 *   const glow = new ChangedParts(scene);
 *   const names = changedParts(before, built.partMeshes);    `before` is `shapesOf(partMeshes)` of the last model
 *   glow.show(names, built.partMeshes);
 *   glow.step(dt)     call it for each frame, after the pose, with the seconds since the last one. True while it glows
 *   glow.follow(partMeshes)    a new build of the same shapes: the glow goes on with these meshes
 *   glow.clear()
 *
 * EACH CHANGE GIVES THE SAME SIGN: the glow comes, it flashes two times and it goes (`glowAt`). Only the time since
 * the last change decides, so no later build can hold the glow or cut it. A change during a glow starts the sign
 * again from the strength of now, so a drag glows until its last value. A copy has the place of its part in each frame.
 *
 * Two snapshots share the geometry of an equal part (`three-target.js`), so a part changed when it has another
 * geometry. A new color or finish shows itself, and it does not count.
 */
import * as THREE from "three";

const KEYS = [[0, 1], [0.3, 1], [0.6, 0.25], [0.9, 1], [1.1, 1], [1.8, 0]];      // [seconds since the change, strength]
const CALM = [[0, 0.7], [1.1, 0.7], [1.8, 0]];                                   // the same with no flash
const RISE = 6;                    // the most that the strength changes in a second
const SLOWEST = 0.1;               // a frame counts for no more seconds, so a slow frame hides no flash
const MOST = 0.6;                  // no glow when more of the parts are new: then the picture shows it

/** The geometries of each part: Map part name -> [geometry]. */
export const shapesOf = (partMeshes) =>
  new Map([...partMeshes].map(([name, meshes]) => [name, meshes.map((m) => m.geometry)]));

/** The names of the parts that are new or have another shape. */
export function changedParts(before, partMeshes) {
  return [...partMeshes].filter(([name, meshes]) => {
    const old = before.get(name);
    return !old || old.length !== meshes.length || meshes.some((m, i) => m.geometry !== old[i]);
  }).map(([name]) => name);
}

/** Does a glow help? Not when nothing changed, and not when nearly all of the model did. */
export const worthGlow = (changed, all) => changed > 0 && changed <= Math.max(1, MOST * all);

/** The strength of the glow, 0 to 1, at a time after the last change. `calm` leaves the flashes out. */
export function glowAt(seconds, calm = false) {
  const keys = calm ? CALM : KEYS;
  const i = keys.findIndex(([t]) => t > seconds);
  if (i < 0) return 0;
  const [t0, a] = keys[i - 1], [t1, b] = keys[i];
  return a + (b - a) * THREE.MathUtils.smoothstep(seconds, t0, t1);
}

const calm = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)");
const material = () => new THREE.ShaderMaterial({
  uniforms: { tint: { value: new THREE.Color(0xff5a14) }, strength: { value: 1 } },
  vertexShader: `varying vec3 n; varying vec3 v;
void main() { vec4 p = modelViewMatrix * vec4(position, 1.0); n = normalMatrix * normal; v = -p.xyz; gl_Position = projectionMatrix * p; }`,
  fragmentShader: `uniform vec3 tint; uniform float strength; varying vec3 n; varying vec3 v;
void main() { float edge = 1.0 - abs(dot(normalize(n), normalize(v)));
gl_FragColor = vec4(tint, strength * (0.1 + 0.6 * edge * edge));
#include <colorspace_fragment>
}`,
  transparent: true, depthTest: false, depthWrite: false,
});

export class ChangedParts {
  #scene;
  #material = null;
  #names = [];
  #pairs = [];             // [the mesh of the model, its copy]
  #age = 0;                // seconds since the last change
  #strength = 0;
  constructor(scene) { this.#scene = scene; }

  get on() { return this.#names.length > 0; }

  /** The parts `names` of the model `partMeshes` changed. */
  show(names, partMeshes) {
    if (!names.length) { this.clear(); return; }
    this.#names = [...names];
    this.#age = 0;
    this.#copy(partMeshes);
  }

  /** The copies share the geometry of the model, so call this before the next frame of a new one. */
  follow(partMeshes) { if (this.on) this.#copy(partMeshes); }

  #copy(partMeshes) {
    this.#remove();
    this.#material ??= material();
    this.#pairs = this.#names.flatMap((name) => partMeshes.get(name) ?? []).map((mesh) => {
      const copy = new THREE.Mesh(mesh.geometry, this.#material);
      copy.matrixAutoUpdate = copy.matrixWorldAutoUpdate = false;
      copy.renderOrder = 10;
      copy.raycast = () => {};
      this.#scene.add(copy);
      return [mesh, copy];
    });
    this.#place();
  }

  #place() {
    this.#material.uniforms.strength.value = this.#strength;
    for (const [mesh, copy] of this.#pairs) copy.matrixWorld.copy(mesh.matrixWorld);
  }

  step(dt) {
    if (!this.on) return false;
    const by = Math.min(SLOWEST, Math.max(0, dt));
    this.#age += by;
    const to = glowAt(this.#age, calm?.matches);
    this.#strength += Math.min(RISE * by, Math.max(-RISE * by, to - this.#strength));
    if (this.#age >= KEYS.at(-1)[0]) { this.clear(); return false; }
    this.#place();
    return true;
  }

  #remove() {
    for (const [, copy] of this.#pairs) this.#scene.remove(copy);
    this.#pairs = [];
  }

  clear() {
    this.#remove();
    this.#names = [];
    this.#strength = 0;
  }

  dispose() { this.clear(); this.#material?.dispose(); this.#material = null; }
}
