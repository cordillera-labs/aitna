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
 * With `each`, a cell has a camera of its own instead: the pictures of the history do not
 * depend on the versions that are drawn beside them. No other cell moves that camera, so the worker
 * draws the cell once and lets its model go.
 *
 * In:   { op: "init", width, height, direction: [x, y, z], each }
 *       { op: "add", index, buf }      GLB bytes of one cell, or
 *       { op: "add", index, three, pose }  its direct snapshot (`three-target.js`). `pose` is a
 *                                      list of [part name, world matrix at rest, posed one]
 *       { op: "finish" }               no more cells will come
 * Out:  { op: "image", index, bitmap, parts }   `parts` (with `each`): the box of each part
 *                                      at rest, `{ name, min, max }`
 *       { op: "error", index, error }  this cell's GLB did not load
 *       { op: "fatal", error }         this browser cannot draw a sheet
 *       { op: "done" }                 every image is final; all is released
 */
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { release, studio } from "../studio.js";
import { DirectScene } from "../three-target.js";

const FOV = 28;             // a long lens: variants compare better with less perspective
const MARGIN = 1.1;
const OUTLINE = 16;         // support directions that stand for a model's silhouette

const loader = new GLTFLoader();
const models = new Map();   // cell index -> { root, box, outline, framing }
const union = new THREE.Box3();
let stage = null;           // { renderer, canvas, scene, camera, key, floor, env }
let direction = new THREE.Vector3(0.9, -1.1, 0.65).normalize();
let each = false;           // one camera for each cell, and not one for all
let framing = 0;            // increases each time the union grows
let parsing = 0;
let finishing = false;
let timer = null;

function init({ width, height, direction: dir, each: own }) {
  each = !!own;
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

// Fit the camera to every silhouette of `shown`, whose box is `union`: centre them on the screen, and take the
// smallest distance that shows them all.
function frame(shown, union) {
  const { camera, key } = stage;
  const centre = union.getCenter(new THREE.Vector3());
  const radius = Math.max(1e-4, union.getSize(new THREE.Vector3()).length() / 2);
  const { right, up } = screenAxes();
  const points = [...shown].flatMap((m) => m.outline).map((p) => {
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
  if (each) frame([model], model.box);
  floor.position.set(centre.x, centre.y, model.box.min.z);
  scene.add(model.root);
  renderer.render(scene, camera);
  scene.remove(model.root);
  model.framing = framing;
  const bitmap = canvas.transferToImageBitmap();
  self.postMessage({ op: "image", index, bitmap, parts: model.parts }, [bitmap]);
  if (each) { release(model.root); models.delete(index); }
}

// The geometry of a snapshot is in the frame of the design at rest. A GLB has its parts as nodes.
function partBoxes(root) {
  const boxes = new Map();
  root.traverse((o) => {
    if (!o.isMesh) return;
    const direct = o.userData.partName;
    const box = direct ? o.geometry.boundingBox : new THREE.Box3().setFromObject(o);
    const name = direct || o.name || o.parent?.name;
    if (!box.isEmpty()) boxes.set(name, (boxes.get(name) || new THREE.Box3()).union(box));
  });
  return [...boxes].map(([name, { min, max }]) => ({ name, min: min.toArray(), max: max.toArray() }))
    .sort((a, b) => a.name.localeCompare(b.name));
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

// The model of a GLB. The file is Y-up; one rotation on the root gives Aitna's Z-up frame
// and leaves the node hierarchy, so the model stands in its rest pose.
async function fromGlb(buf) {
  const gltf = await new Promise((res, rej) => loader.parse(buf, "", res, rej));
  const root = new THREE.Group();
  root.rotation.x = Math.PI / 2;
  root.add(gltf.scene);
  return root;
}

// The model of a snapshot. It is Z-up, and each part names its place in the rest pose.
async function fromSnapshot(three, pose = []) {
  const { root, partMeshes } = await new DirectScene().build(three);
  for (const [name, rest, posed] of pose) {
    const move = new THREE.Matrix4().set(...posed).multiply(new THREE.Matrix4().set(...rest).invert());
    for (const mesh of partMeshes.get(name) || []) mesh.matrix.premultiply(move);
  }
  const { renderer, camera, scene } = stage;
  let refused = "";
  renderer.debug.onShaderError = (gl, program, vertex, fragment) => {
    refused = gl.getShaderInfoLog(fragment) || "the driver refused a pattern";
  };
  await renderer.compileAsync(root, camera, scene);
  root.traverse((o) => {
    for (const m of [o.material].flat()) {
      if (m) renderer.properties.get(m).currentProgram?.getUniforms();
    }
  });
  renderer.debug.onShaderError = null;
  if (refused) { release(root); throw new Error(refused); }
  return root;
}

async function add({ index, buf, three, pose }) {
  parsing++;
  try {
    const root = await (three ? fromSnapshot(three, pose) : fromGlb(buf));
    root.updateMatrixWorld(true);
    root.traverse((o) => { if (o.isMesh) o.castShadow = o.receiveShadow = true; });
    const box = new THREE.Box3().setFromObject(root);
    if (box.isEmpty()) throw new Error("the model has no visible geometry");
    models.set(index, { root, box, outline: outlineOf(root), framing: null, parts: each ? partBoxes(root) : undefined });
    if (!each && !union.containsBox(box)) {
      union.union(box);
      framing++;
      frame(models.values(), union);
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
