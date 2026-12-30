/**
 * Several live models on ONE canvas, under one camera.
 *
 * WHY ONE CANVAS. A browser holds 16 WebGL contexts for a page, and the next one ends the oldest. One context also
 * lets the models share what is equal: a part with the same key is one geometry and one material on the graphics
 * processor, in whatever number of models it stands (MEASURED: `agent-plans/2026-12-30-parallel-agents.md`, §7).
 *
 * The page lays out a CELL (an element) for each model. The canvas lies behind the cells, and each
 * model is drawn in the rectangle of its cell. Only the cells that changed are drawn: a new model draws its own
 * cell, and a turn of the camera draws all of them. The shadow of a model does not depend on the camera, so a turn
 * does not draw it again. A set of views at rest costs nothing.
 *
 *   const views = createLiveViews(container, orbit);   `orbit` is an `Orbit` (`orbit.js`), which all the cells turn
 *   await views.show(key, cell, { three | buf })       a snapshot (`three-target.js`) or a GLB; throws when it cannot draw
 *   With `still` the camera stays where it is: a slider moves one model, and the others do not jump.
 *   views.fit()                                        the camera holds all the models again
 *   views.outgrows(key)                                true when a change made this model larger than its cell
 *   views.rig(key, rig)                                how the model moves (`clip.js`), or null
 *   views.play(on) · views.playing                     one clock for all the cells
 *   views.known()                                      the keys that a new snapshot can leave out
 *   views.remove(key) · views.redraw() · views.dispose() · views.stats()
 */
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { poseAt } from "../../shared/clip.js";
import { aim, axesOf, cellEnvironment, cellRenderer, cellScene, compileShaders, fit, FOV, outlineOf } from "../../shared/cell-stage.js";
import { release } from "../../shared/studio.js";
import { DirectScene } from "../../shared/three-target.js";

const MAX_RATIO = 2;               // the largest device pixel ratio that is drawn
const SLOW_MS = 45;                // a turn with frames slower than this draws fewer pixels until it ends
const LEAST = 0.4;                 // the smallest share of the pixels of one side
const REST_MS = 160;               // a turn ended when nothing moved for this time
const SAMPLES = 12;                // the framing holds a clip at this number of times
const LONGEST = 60;                // seconds of a clip that the framing looks at
const SIDES = 8;                   // the framing holds a model from this number of sides

const loader = new GLTFLoader();

export function createLiveViews(container, orbit) {
  const canvas = document.createElement("canvas");
  canvas.className = "live-canvas";
  canvas.setAttribute("aria-hidden", "true");
  container.prepend(canvas);
  // The canvas keeps its picture, so one cell can be drawn and the others stay.
  const renderer = cellRenderer(canvas, { preserveDrawingBuffer: true, alpha: true });
  renderer.setClearColor(0x000000, 0);
  renderer.setScissorTest(true);
  let env = cellEnvironment(renderer);
  const camera = new THREE.PerspectiveCamera(FOV, 1, 0.01, 100);
  camera.up.set(0, 0, 1);

  const views = new Map();         // key -> { cell, root, parts, stage, box, outline, store, rig, reach }
  const turns = new Map();         // key -> the newest call of `show`
  const cells = new Map();         // key -> its element. The frames follow its size and its place
  const parts = new DirectScene();
  const dirty = new Set();
  let playing = false, time = 0;   // the clock, in seconds
  let all = false, frame = 0, last = 0, over = false, lost = false;
  let sharp = 1, rest = 0;         // the share of the pixels in a turn, and the timer that runs until its end
  let drew = 0, slow = 0;          // when the last frame of the turn drew, and how long it took
  let framing = null;              // { target, distance, radius, aspect }
  let line = Promise.resolve();    // one build at a time: each one looks for the parts of the others
  const count = { frames: 0, cells: 0, ms: 0 };

  // ---- the parts that the models share --------------------------------------
  // `parts` holds the resources of all the models together, so a new model finds each equal part there.
  function keepParts() {
    const next = { geometries: new Map(), materials: new Map(), images: new Map(), textures: new Map() };
    for (const { store } of views.values())
      for (const kind of Object.keys(next)) for (const [key, thing] of store?.[kind] || []) next[kind].set(key, thing);
    parts.commit({ next });
  }

  // ---- the camera -----------------------------------------------------------
  // The points that stand for a model, turned around the axis through `centre` to each side.
  const sidesOf = (v, axes, centre) => [...v.outline ||= outlineOf(v.root, axes), ...cornersOf(v.reach)].flatMap((p) =>
    Array.from({ length: SIDES }, (_, k) => p.clone().sub(centre).applyAxisAngle(camera.up, 2 * Math.PI * k / SIDES).add(centre)));
  // A model that a slider changed keeps the camera, so it can reach over the edge of its cell.
  function reachesOver(v) {
    const axes = axesOf(new THREE.Vector3(...orbit.direction(orbit.start))), { target, distance, aspect } = framing;
    const tan = Math.tan(THREE.MathUtils.degToRad(FOV / 2));
    return sidesOf(v, axes, target).some((p) => {
      p.sub(target);
      const far = distance - p.dot(axes.direction);
      return far <= 0 || Math.abs(p.dot(axes.right)) > tan * aspect * far || Math.abs(p.dot(axes.up)) > tan * far;
    });
  }
  // One camera holds all the models at one scale, from each side.
  function reframe() {
    framing = null;
    const shown = [...views.values()];
    if (!shown.length) return;
    const box = shown.reduce((sum, v) => sum.union(v.box).union(v.reach), new THREE.Box3());
    const centre = box.getCenter(new THREE.Vector3());
    const radius = Math.max(1e-4, box.getSize(new THREE.Vector3()).length() / 2);
    const axes = axesOf(new THREE.Vector3(...orbit.direction(orbit.start)));
    const points = shown.flatMap((v) => sidesOf(v, axes, centre));
    const { width, height } = shown[0].cell.getBoundingClientRect();
    const aspect = width && height ? width / height : 4 / 3;
    framing = { ...fit(points, centre, radius, axes, aspect), radius, aspect };
    // A turn goes around the axis of the models, so the target moves onto it. The picture from the first side stays.
    const { target } = framing, onAxis = centre.clone();
    onAxis.z += target.clone().sub(centre).dot(axes.up) / axes.up.z;
    framing.distance += target.clone().sub(onAxis).dot(axes.direction);
    framing.target = onAxis;
    for (const v of shown) { v.over = false; v.stage.light(centre, radius); v.stage.key.shadow.needsUpdate = true; }
    all = true;
  }

  // ---- the frames -----------------------------------------------------------
  function drawCell(view, from, ratio) {
    const at = view.cell.getBoundingClientRect();
    const w = Math.round(at.width * ratio), h = Math.round(at.height * ratio);
    const x = Math.round((at.left - from.left) * ratio), y = canvas.height - Math.round((at.top - from.top) * ratio) - h;
    if (!w || !h || x + w <= 0 || y + h <= 0 || x >= canvas.width || y >= canvas.height) return;
    const direction = new THREE.Vector3(...orbit.direction());
    camera.aspect = w / h;
    // A cell that is narrower than the framing moves the vertical angle out.
    const half = Math.tan(THREE.MathUtils.degToRad(FOV / 2)) * Math.max(1, framing.aspect / camera.aspect);
    camera.fov = THREE.MathUtils.radToDeg(2 * Math.atan(half));
    aim(camera, { target: framing.target, distance: framing.distance / orbit.zoom }, direction, framing.radius);
    renderer.setViewport(x, y, w, h);
    renderer.setScissor(x, y, w, h);
    renderer.render(view.stage.scene, camera);
    count.cells++;
  }
  function draw() {
    const from = container.getBoundingClientRect();
    const ratio = Math.min(MAX_RATIO, globalThis.devicePixelRatio || 1) * (rest || playing ? sharp : 1);
    if (!from.width || !from.height || lost) return;
    const started = performance.now();
    const w = Math.round(from.width * ratio), h = Math.round(from.height * ratio);
    if (canvas.width !== w || canvas.height !== h) {
      renderer.setSize(w, h, false);
      all = true;
    }
    if (all) {
      renderer.setScissor(0, 0, w, h);
      renderer.clear();
    }
    if (playing) for (const view of views.values()) pose(view);
    if (framing) for (const [key, view] of views) if (all || dirty.has(key)) drawCell(view, from, ratio);
    all = false;
    dirty.clear();
    count.frames++;
    count.ms = performance.now() - started;
  }
  function wake() {
    if (frame || over) return;
    frame = requestAnimationFrame((now) => {
      frame = 0;
      const coasts = orbit.step(Math.min(0.1, (now - last) / 1000)) && !orbit.held;
      if (playing) { time += Math.min(0.1, (now - last) / 1000); all = true; }
      last = now;
      if (coasts) moved();
      // The browser gives no frame while the graphics processor is behind, so the time from a frame that drew
      // to the next frame is the measure.
      const moves = rest || playing;
      if (moves && drew) {
        slow = Math.min(1000, now - drew);
        if (slow > SLOW_MS) sharp = Math.max(LEAST, sharp * 0.7);
        else if (slow < SLOW_MS / 2) sharp = Math.min(1, sharp * 1.1);
      }
      drew = moves && all ? now : 0;
      if (all || dirty.size) draw();
      if (moves) wake();
    });
  }
  function redraw() { all = true; wake(); }
  // A turn draws every cell in each frame. A slow machine draws them with fewer pixels, and sharp again at the end.
  function moved() {
    clearTimeout(rest);
    rest = setTimeout(() => { rest = 0; if (sharp < 1) redraw(); }, REST_MS + 4 * slow);
    redraw();
  }
  orbit.changed = moved;
  const resized = new ResizeObserver(() => { if (views.size) reframe(); redraw(); });
  resized.observe(container);

  // The browser can take the context away. Three.js makes its own resources again, and the light is a
  // render target, so it is made here.
  canvas.addEventListener("webglcontextlost", () => { lost = true; });
  canvas.addEventListener("webglcontextrestored", () => {
    lost = false;
    env = cellEnvironment(renderer);
    for (const { stage } of views.values()) { stage.scene.environment = env.texture; stage.key.shadow.needsUpdate = true; }
    redraw();
  });

  // ---- the clip -------------------------------------------------------------
  function pose(view) {
    if (!view.rig || !view.parts) return;
    const places = poseAt(view.rig, time);
    for (const [name, meshes] of view.parts) {
      const place = places.get(name);
      if (place) for (const mesh of meshes) mesh.matrix.set(...place);
    }
    view.stage.key.shadow.needsUpdate = true;
  }
  // The room that the parts of a model need while the clip plays, from their vertices: the box of a turned box is
  // much larger, and the models would then stand small in their cells.
  function reachOf({ rig, parts }) {
    const reach = new THREE.Box3(), at = new THREE.Matrix4(), v = new THREE.Vector3();
    for (let i = 0; rig && parts && i < SAMPLES; i++) {
      const places = poseAt(rig, Math.min(LONGEST, rig.loop) * i / SAMPLES);
      for (const [name, meshes] of parts) {
        const place = places.get(name);
        if (!place) continue;
        at.set(...place);
        for (const { geometry: { attributes: { position } } } of meshes)
          for (let k = 0; k < position.count; k++) reach.expandByPoint(v.fromBufferAttribute(position, k).applyMatrix4(at));
      }
    }
    return reach;
  }
  const cornersOf = ({ min, max }) => (min.x > max.x ? [] : Array.from({ length: 8 }, (_, i) =>
    new THREE.Vector3(i & 1 ? max.x : min.x, i & 2 ? max.y : min.y, i & 4 ? max.z : min.z)));

  // ---- the models -----------------------------------------------------------
  function drop(key) {
    const view = views.get(key);
    if (!view) return;
    views.delete(key);
    dirty.delete(key);
    view.stage.scene.remove(view.root);
    view.stage.dispose();
    if (!view.store) release(view.root);
  }
  async function build({ three, buf }) {
    if (!three) {
      const gltf = await loader.parseAsync(buf, "");
      const root = new THREE.Group();
      root.rotation.x = Math.PI / 2;            // the file is Y-up, Aitna is Z-up
      root.add(gltf.scene);
      return { root, parts: null, store: null, fresh: true, abandon: () => release(root) };
    }
    const built = await parts.build(three);
    return { root: built.root, parts: built.partMeshes, store: built.next, fresh: built.fresh, abandon: () => parts.abandon(built) };
  }
  async function add(key, cell, model, turn, still) {
    const current = () => !over && turns.get(key) === turn;
    if (!current()) return false;
    const { root, parts: meshes, store, fresh, abandon } = await build(model);
    const old = views.get(key);
    const stage = old?.stage || cellScene(env);
    stage.key.shadow.autoUpdate = false;
    try {
      root.traverse((o) => { if (o.isMesh) o.castShadow = o.receiveShadow = true; });
      root.updateMatrixWorld(true);
      const box = new THREE.Box3().setFromObject(root);
      if (box.isEmpty()) throw new Error("the model has no visible geometry");
      if (store && fresh) await compileShaders(renderer, root, camera, stage.scene);
      if (!current()) { if (!old) stage.dispose(); abandon(); return false; }
      if (old) { stage.scene.remove(old.root); if (!old.store) release(old.root); }
      stage.scene.add(root);
      const centre = box.getCenter(new THREE.Vector3());
      stage.floor.position.set(centre.x, centre.y, box.min.z);
      views.set(key, { cell, root, parts: meshes, stage, box, store, outline: null, rig: null,
        reach: still && old ? old.reach : new THREE.Box3() });
    } catch (error) {
      if (!old) stage.dispose();
      abandon();
      throw error;
    }
    keepParts();
    if (still && framing) {
      const view = views.get(key);
      view.over = reachesOver(view);
      stage.key.shadow.needsUpdate = true;
      dirty.add(key);
      wake();
      return true;
    }
    const before = framing, waiting = all;
    reframe();
    // The other cells stay as they are when the camera did not move.
    if (before && before.distance === framing.distance && before.target.equals(framing.target)) { all = waiting; dirty.add(key); }
    wake();
    return true;
  }

  return {
    canvas,
    /** Answers false when a newer call, or `remove`, came in the meantime. */
    show(key, cell, model, { still = false } = {}) {
      const turn = {};
      turns.set(key, turn);
      cells.set(key, cell);
      resized.observe(cell);
      const mine = line.then(() => add(key, cell, model, turn, still));
      line = mine.catch(() => {});
      return mine;
    },
    remove(key) {
      turns.delete(key);
      if (cells.has(key)) resized.unobserve(cells.get(key));
      cells.delete(key);
      if (!views.has(key)) return;
      drop(key);
      line = line.then(keepParts);         // a build that runs can hold a part of this model
      reframe();
      redraw();
    },
    redraw,
    /** Fit the camera to the models as they are now. */
    fit() { reframe(); wake(); },
    outgrows: (key) => !!views.get(key)?.over,
    known: () => parts.known(),
    rig(key, rig, { still = false } = {}) {
      const view = views.get(key);
      if (!view) return;
      view.rig = rig;
      if (time) pose(view);
      dirty.add(key);
      if (!still) { view.reach = reachOf(view); reframe(); }
      wake();
    },
    play(on) {
      playing = on;
      redraw();
    },
    get playing() { return playing; },
    get time() { return time; },
    dispose() {
      over = true;
      playing = false;
      cancelAnimationFrame(frame);
      clearTimeout(rest);
      resized.disconnect();
      turns.clear();
      for (const key of [...views.keys()]) drop(key);
      // A build that still runs finds its parts in the store, and `abandon` releases them.
      line.then(() => { parts.clear(); env.dispose(); renderer.dispose(); renderer.forceContextLoss(); });
      canvas.remove();
    },
    stats: () => ({ ...count, views: views.size, moves: !!rest, playing, time, sharp, geometries: renderer.info.memory.geometries,
      programs: renderer.info.programs.length }),
    /** Draw all the cells now and wait for the graphics processor: a measurement. */
    measure() {
      all = true;
      const started = performance.now();
      draw();
      const gl = renderer.getContext();
      const page = performance.now() - started;
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
      return { page, frame: performance.now() - started };
    },
  };
}
