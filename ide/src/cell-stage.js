/**
 * How the IDE draws a version of a design outside the main viewport: the light, the ground, the framing, and the
 * check of the shaders. The variation sheet and the pictures of the history (`sheet/render-worker.js`) and
 * the live models side by side (`view/live-views.js`) use it, so one version looks the same in all of them.
 */
import * as THREE from "three";
import { studio } from "./studio.js";

export const FOV = 28;      // a long lens: versions compare better with less perspective
const MARGIN = 1.1;
const OUTLINE = 16;         // support directions that stand for a model's silhouette

export function cellRenderer(canvas, options = {}) {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, ...options });
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.NoToneMapping;      // as the live viewport draws
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  return renderer;
}

/** The light that metal reflects, as a render target of `renderer`. */
export function cellEnvironment(renderer) {
  const pmrem = new THREE.PMREMGenerator(renderer);
  const sky = studio();
  const env = pmrem.fromEquirectangular(sky);
  sky.dispose();
  pmrem.dispose();
  return env;
}

/** A scene with its lights and its ground. `light(centre, radius)` puts them around a model. */
export function cellScene(env) {
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x212b3a);
  scene.environment = env.texture;
  scene.environmentIntensity = 0.62;
  const key = new THREE.DirectionalLight(0xffffff, 1.6);
  key.castShadow = true;
  key.shadow.mapSize.set(1024, 1024);
  const rim = new THREE.DirectionalLight(0x9fc4ff, 0.6);
  rim.position.set(-2, 2, 1);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.ShadowMaterial({ opacity: 0.5 }));
  floor.receiveShadow = true;
  scene.add(key, key.target, rim, floor);
  return {
    scene, key, floor,
    light(centre, radius) {
      key.position.copy(centre).add(new THREE.Vector3(0.7, -1.2, 2.2).normalize().multiplyScalar(radius * 4));
      key.target.position.copy(centre);
      const s = key.shadow.camera;
      s.left = s.bottom = -radius * 1.6;
      s.right = s.top = radius * 1.6;
      s.near = radius * 0.5;
      s.far = radius * 9;
      s.updateProjectionMatrix();
      key.shadow.normalBias = radius * 0.01;
      key.shadow.bias = -0.0009;
      floor.scale.setScalar(radius * 12);
    },
    dispose() { key.shadow.dispose(); floor.geometry.dispose(); floor.material.dispose(); },
  };
}

/** The screen axes of a camera that looks along `-direction`, with Z up. */
export function axesOf(direction) {
  const right = new THREE.Vector3().crossVectors(new THREE.Vector3(0, 0, 1), direction);
  if (right.lengthSq() < 1e-6) right.set(1, 0, 0);
  right.normalize();
  return { right, up: new THREE.Vector3().crossVectors(direction, right), direction };
}

/**
 * The vertices that lie farthest in each of OUTLINE screen directions. They stand for the
 * silhouette: the corners of a bounding box lie far outside a round model, and a camera
 * fitted to them leaves the model small in its cell.
 */
export function outlineOf(root, { right, up }) {
  const best = Array.from({ length: OUTLINE }, (_, i) => {
    const angle = (2 * Math.PI * i) / OUTLINE;
    return { x: Math.cos(angle), y: Math.sin(angle), reach: -Infinity, point: new THREE.Vector3() };
  });
  const v = new THREE.Vector3();
  const local = new THREE.Matrix4();
  root.traverse((o) => {
    const positions = o.isMesh && o.geometry.getAttribute("position");
    if (!positions) return;
    for (let copy = 0; copy < (o.isInstancedMesh ? o.count : 1); copy++) {
      local.copy(o.matrixWorld);
      if (o.isInstancedMesh) { const m = new THREE.Matrix4(); o.getMatrixAt(copy, m); local.multiply(m); }
      for (let i = 0; i < positions.count; i++) {
        v.fromBufferAttribute(positions, i).applyMatrix4(local);
        const x = v.dot(right), y = v.dot(up);
        for (const b of best) {
          const reach = b.x * x + b.y * y;
          if (reach > b.reach) { b.reach = reach; b.point.copy(v); }
        }
      }
    }
  });
  return best.map((b) => b.point);
}

/** The smallest distance that shows all `points`, and the point that the camera looks at. */
export function fit(points, centre, radius, { right, up, direction }, aspect, fov = FOV) {
  const seen = points.map((p) => {
    const q = p.clone().sub(centre);
    return { x: q.dot(right), y: q.dot(up), z: q.dot(direction) };
  });
  const tanV = Math.tan(THREE.MathUtils.degToRad(fov / 2)) / MARGIN;
  const tanH = tanV * aspect;
  let sx = 0, sy = 0, distance = radius;
  for (let pass = 0; pass < 4; pass++) {
    distance = radius * 0.1;
    for (const p of seen) {
      distance = Math.max(distance, p.z + Math.abs(p.x - sx) / tanH, p.z + Math.abs(p.y - sy) / tanV);
    }
    const xs = seen.map((p) => (p.x - sx) / (distance - p.z));
    const ys = seen.map((p) => (p.y - sy) / (distance - p.z));
    sx += (Math.max(...xs) + Math.min(...xs)) / 2 * distance;
    sy += (Math.max(...ys) + Math.min(...ys)) / 2 * distance;
  }
  return { distance, target: centre.clone().addScaledVector(right, sx).addScaledVector(up, sy) };
}

/** Put the camera at `distance` from `target`. `direction` points from the model to the camera. */
export function aim(camera, { target, distance }, direction, radius) {
  camera.position.copy(target).addScaledVector(direction, distance);
  camera.lookAt(target);
  camera.near = Math.max(radius * 0.01, distance - radius * 2.5);
  camera.far = distance + radius * 12;
  camera.updateProjectionMatrix();
}

/** Compile the shaders of `root` for `scene`. It throws when the driver refuses a pattern. */
export async function compileShaders(renderer, root, camera, scene) {
  let refused = "";
  renderer.debug.onShaderError = (gl, program, vertex, fragment) => {
    refused = gl.getShaderInfoLog(fragment) || "the driver refused a pattern";
  };
  try {
    await renderer.compileAsync(root, camera, scene);
    root.traverse((o) => {
      for (const m of [o.material].flat()) if (m) renderer.properties.get(m).currentProgram?.getUniforms();
    });
  } finally { renderer.debug.onShaderError = null; }
  if (refused) throw new Error(refused);
}
