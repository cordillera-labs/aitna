/**
 * Web Worker: draws the cells of ONE variation sheet.
 *
 * One WebGL context on one OffscreenCanvas draws every cell, one after the
 * other, and each frame leaves as an ImageBitmap. A context for each cell would
 * pass the browser's context limit. The GLB parse and the draw run here and not
 * on the main thread, so the editor and the live viewport keep their frames.
 *
 * All cells share ONE camera, fitted to all the models together. A size
 * difference between two variants is therefore visible as a size difference.
 * The union grows while variants arrive, so this worker keeps each model until
 * the sheet is complete and draws the older cells again when the framing moves.
 *
 * In:   { op: "init", width, height, direction: [x, y, z] }
 *       { op: "add", index, buf }      GLB bytes of one cell
 *       { op: "finish" }               no more cells will come
 * Out:  { op: "image", index, bitmap }
 *       { op: "error", index, error }  this cell's GLB did not load
 *       { op: "fatal", error }         this browser cannot draw a sheet
 *       { op: "done" }                 every image is final; all is released
 */
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";

const FOV = 28;             // a long lens: variants compare better with less perspective
const MARGIN = 1.1;
const OUTLINE = 16;         // support directions that stand for a model's silhouette

const loader = new GLTFLoader();
const models = new Map();   // cell index -> { root, box, outline, framing }
const union = new THREE.Box3();
let stage = null;           // { renderer, canvas, scene, camera, key, floor, env }
let direction = new THREE.Vector3(0.9, -1.1, 0.65).normalize();
let framing = 0;            // increases each time the union grows
let parsing = 0;
let finishing = false;
let timer = null;

// The studio that metal reflects: a dim room, a large softbox above the camera's
// left and a cool strip behind. It is a small computed texture. The stock
// `RoomEnvironment` costs a scene render and a blur of a 256-pixel cube, which
// took most of the time to the first cell on a machine with no GPU.
function studio() {
  const w = 128, h = 64;
  const data = new Float32Array(w * h * 4);
  const box = new THREE.Vector3(0.7, -1.2, 1.6).normalize();
  const strip = new THREE.Vector3(-1, 1, 0.5).normalize();
  const dir = new THREE.Vector3();
  for (let j = 0; j < h; j++) {
    const lat = ((j + 0.5) / h - 0.5) * Math.PI;
    for (let i = 0; i < w; i++) {
      const lon = ((i + 0.5) / w - 0.5) * 2 * Math.PI;
      dir.set(Math.cos(lat) * Math.cos(lon), Math.sin(lat), Math.cos(lat) * Math.sin(lon));
      const room = 0.22 + 0.5 * THREE.MathUtils.smoothstep(dir.z, -0.3, 1);
      const soft = 3 * THREE.MathUtils.smoothstep(dir.dot(box), 0.8, 0.92);
      const cool = 2.5 * THREE.MathUtils.smoothstep(dir.dot(strip), 0.82, 0.95);
      data.set([room + soft + cool * 0.6, room * 1.04 + soft + cool * 0.8,
        room * 1.12 + soft * 0.97 + cool, 1], (j * w + i) * 4);
    }
  }
  const texture = new THREE.DataTexture(data, w, h, THREE.RGBAFormat, THREE.FloatType,
    THREE.EquirectangularReflectionMapping);
  texture.minFilter = texture.magFilter = THREE.LinearFilter;
  texture.needsUpdate = true;
  return texture;
}

function init({ width, height, direction: dir }) {
  if (dir) direction.set(...dir).normalize();
  const canvas = new OffscreenCanvas(width, height);
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
  renderer.setSize(width, height, false);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.NoToneMapping;      // as the live viewport draws
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;

  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x212b3a);
  const pmrem = new THREE.PMREMGenerator(renderer);
  const sky = studio();
  const env = pmrem.fromEquirectangular(sky);
  sky.dispose();
  pmrem.dispose();
  scene.environment = env.texture;
  scene.environmentIntensity = 0.62;
  const key = new THREE.DirectionalLight(0xffffff, 1.6);
  key.castShadow = true;
  key.shadow.mapSize.set(1024, 1024);
  const rim = new THREE.DirectionalLight(0x9fc4ff, 0.6);
  rim.position.set(-2, 2, 1);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(1, 1),
    new THREE.ShadowMaterial({ opacity: 0.5 }));
  floor.receiveShadow = true;
  scene.add(key, key.target, rim, floor);
  const camera = new THREE.PerspectiveCamera(FOV, width / height, 0.01, 100);
  camera.up.set(0, 0, 1);                 // Aitna is Z-up
  stage = { renderer, canvas, scene, camera, key, floor, env };
}

// The screen axes of the shared camera, which never turns during a sheet.
function screenAxes() {
  const right = new THREE.Vector3().crossVectors(stage.camera.up, direction);
  if (right.lengthSq() < 1e-6) right.set(1, 0, 0);
  right.normalize();
  return { right, up: new THREE.Vector3().crossVectors(direction, right) };
}

// The vertices that lie farthest in each of OUTLINE screen directions. They
// stand for the silhouette: the corners of a bounding box lie far outside a
// round model, and a camera fitted to them leaves the model small in its cell.
function outlineOf(root) {
  const { right, up } = screenAxes();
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

// Fit the camera to every silhouette: centre them on the screen, and take the
// smallest distance that shows them all.
function frame() {
  const { camera, key } = stage;
  const centre = union.getCenter(new THREE.Vector3());
  const radius = Math.max(1e-4, union.getSize(new THREE.Vector3()).length() / 2);
  const { right, up } = screenAxes();
  const points = [...models.values()].flatMap((m) => m.outline).map((p) => {
    const q = p.clone().sub(centre);
    return { x: q.dot(right), y: q.dot(up), z: q.dot(direction) };
  });
  const tanV = Math.tan(THREE.MathUtils.degToRad(FOV / 2)) / MARGIN;
  const tanH = tanV * camera.aspect;
  let sx = 0, sy = 0, distance = radius;
  for (let pass = 0; pass < 4; pass++) {
    distance = radius * 0.1;
    for (const p of points) {
      distance = Math.max(distance, p.z + Math.abs(p.x - sx) / tanH, p.z + Math.abs(p.y - sy) / tanV);
    }
    const xs = points.map((p) => (p.x - sx) / (distance - p.z));
    const ys = points.map((p) => (p.y - sy) / (distance - p.z));
    sx += (Math.max(...xs) + Math.min(...xs)) / 2 * distance;
    sy += (Math.max(...ys) + Math.min(...ys)) / 2 * distance;
  }
  const target = centre.clone().addScaledVector(right, sx).addScaledVector(up, sy);
  camera.position.copy(target).addScaledVector(direction, distance);
  camera.lookAt(target);
  camera.near = Math.max(radius * 0.01, distance - radius * 2.5);
  camera.far = distance + radius * 12;
  camera.updateProjectionMatrix();

  key.position.copy(centre).add(new THREE.Vector3(0.7, -1.2, 2.2).normalize()
    .multiplyScalar(radius * 4));
  key.target.position.copy(centre);
  const s = key.shadow.camera;
  s.left = s.bottom = -radius * 1.6;
  s.right = s.top = radius * 1.6;
  s.near = radius * 0.5;
  s.far = radius * 9;
  s.updateProjectionMatrix();
  key.shadow.normalBias = radius * 0.01;
  key.shadow.bias = -0.0009;
  stage.floor.scale.setScalar(radius * 12);
}

function draw(index) {
  const model = models.get(index);
  const { renderer, canvas, scene, camera, floor } = stage;
  const centre = model.box.getCenter(new THREE.Vector3());
  floor.position.set(centre.x, centre.y, model.box.min.z);
  scene.add(model.root);
  renderer.render(scene, camera);
  scene.remove(model.root);
  model.framing = framing;
  const bitmap = canvas.transferToImageBitmap();
  self.postMessage({ op: "image", index, bitmap }, [bitmap]);
}

function release(root) {
  root.traverse((o) => {
    if (!o.isMesh) return;
    o.geometry?.dispose();
    for (const m of Array.isArray(o.material) ? o.material : [o.material]) {
      for (const value of Object.values(m || {})) {
        if (!value?.isTexture) continue;
        value.source?.data?.close?.();    // the ImageBitmap behind the texture
        value.dispose();
      }
      m?.dispose();
    }
  });
}

// Draw ONE cell for each turn of the event loop, so a cell that arrives is not
// kept waiting behind the older cells that only need the new framing.
function schedule() {
  if (timer == null) timer = setTimeout(step, 0);
}
function step() {
  timer = null;
  const due = [...models].filter(([, m]) => m.framing !== framing);
  if (due.length) {
    const [index] = due.find(([, m]) => m.framing === null) || due[0];
    try { draw(index); } catch (e) {
      self.postMessage({ op: "error", index, error: `draw: ${e.message || e}` });
      release(models.get(index).root);
      models.delete(index);
    }
    schedule();
  } else if (finishing && !parsing) {
    for (const { root } of models.values()) release(root);
    models.clear();
    stage.env.dispose();
    stage.renderer.dispose();
    stage.renderer.forceContextLoss();
    self.postMessage({ op: "done" });
  }
}

async function add({ index, buf }) {
  parsing++;
  try {
    const gltf = await new Promise((res, rej) => loader.parse(buf, "", res, rej));
    // The file is Y-up; one rotation on the root gives Aitna's Z-up frame and
    // leaves the node hierarchy, so the model stands in its rest pose.
    const root = new THREE.Group();
    root.rotation.x = Math.PI / 2;
    root.add(gltf.scene);
    root.updateMatrixWorld(true);
    root.traverse((o) => { if (o.isMesh) o.castShadow = o.receiveShadow = true; });
    const box = new THREE.Box3().setFromObject(root);
    if (box.isEmpty()) throw new Error("the model has no visible geometry");
    models.set(index, { root, box, outline: outlineOf(root), framing: null });
    if (!union.containsBox(box)) {
      union.union(box);
      framing++;
      frame();
    }
  } catch (e) {
    self.postMessage({ op: "error", index, error: e.message || String(e) });
  } finally {
    parsing--;
    schedule();
  }
}

self.onmessage = ({ data }) => {
  try {
    if (data.op === "init") init(data);
    else if (data.op === "add") { if (stage) add(data); }
    else if (data.op === "finish") { finishing = true; if (stage) schedule(); }
  } catch (e) {
    self.postMessage({ op: "fatal", error: e.message || String(e) });
  }
};
