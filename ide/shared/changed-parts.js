/**
 * The parts that a change made new glow for a moment, THROUGH the model. A slider can change a part that
 * lies inside, such as the dovetails of a drawer, and the picture then looks the same as before.
 *
 *   const glow = new ChangedParts(scene);
 *   const names = changedParts(before, built.partMeshes);    `before` is `shapesOf(partMeshes)` of the last model
 *   glow.show(names.flatMap((n) => built.partMeshes.get(n)));
 *   glow.step(dt)     call it for each frame, after the pose. True while it glows
 *   glow.follow(meshes)    the same parts in a new build of the model: the glow goes on with these meshes
 *   glow.clear()
 *
 * Two snapshots share the geometry of an equal part (`three-target.js`), so a part changed when it has another
 * geometry. A new color or finish shows itself, and it does not count.
 */
import * as THREE from "three";

const SECONDS = 1.6;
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
  #pairs = [];             // [the mesh of the model, its copy]
  #left = 0;               // seconds
  constructor(scene) { this.#scene = scene; }

  get on() { return this.#left > 0; }

  /** The copies share the geometry of the model, so clear them before the model goes. */
  show(meshes, seconds = SECONDS) {
    this.clear();
    if (!meshes.length) return;
    this.#material ??= material();
    this.#pairs = meshes.map((mesh) => {
      const copy = new THREE.Mesh(mesh.geometry, this.#material);
      copy.matrixAutoUpdate = copy.matrixWorldAutoUpdate = false;
      copy.renderOrder = 10;
      copy.raycast = () => {};
      this.#scene.add(copy);
      return [mesh, copy];
    });
    this.#left = seconds;
    this.step(0);
  }

  follow(meshes) { if (this.#left) this.show(meshes, this.#left); }

  step(dt) {
    if (!this.#left) return false;
    this.#left = Math.max(0, this.#left - dt);
    if (!this.#left) { this.clear(); return false; }
    this.#material.uniforms.strength.value = Math.min(1, this.#left / (0.7 * SECONDS));
    for (const [mesh, copy] of this.#pairs) copy.matrixWorld.copy(mesh.matrixWorld);
    return true;
  }

  clear() {
    for (const [, copy] of this.#pairs) this.#scene.remove(copy);
    this.#pairs = [];
    this.#left = 0;
  }

  dispose() { this.clear(); this.#material?.dispose(); this.#material = null; }
}
