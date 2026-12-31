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
 * With `each`, a cell has a camera of its own instead: a small part then fills its picture,
 * and a picture of the history does not depend on the versions that are drawn beside it. No other
 * cell moves that camera, so the worker draws the cell once and lets its model go.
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
import { aim, axesOf, cellEnvironment, cellRenderer, cellScene, compileShaders, fit, FOV, outlineOf } from "../../shared/cell-stage.js";
import { release } from "../../shared/studio.js";
import { DirectScene } from "../../shared/three-target.js";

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
  const renderer = cellRenderer(canvas);
  renderer.setSize(width, height, false);
  const env = cellEnvironment(renderer);
  const camera = new THREE.PerspectiveCamera(FOV, width / height, 0.01, 100);
  camera.up.set(0, 0, 1);                 // Aitna is Z-up
  stage = { renderer, canvas, camera, env, ...cellScene(env) };
}

// Fit the camera to every silhouette of `shown`, whose box is `box`: centre them on the screen, and take the
// smallest distance that shows them all.
function frame(shown, box) {
  const { camera, light } = stage;
  const centre = box.getCenter(new THREE.Vector3());
  const radius = Math.max(1e-4, box.getSize(new THREE.Vector3()).length() / 2);
  const points = [...shown].flatMap((m) => m.outline);
  aim(camera, fit(points, centre, radius, axesOf(direction), camera.aspect), direction, radius);
  light(centre, radius);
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
  try { await compileShaders(renderer, root, camera, scene); } catch (error) { release(root); throw error; }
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
    models.set(index, { root, box, outline: outlineOf(root, axesOf(direction)), framing: null, parts: each ? partBoxes(root) : undefined });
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
