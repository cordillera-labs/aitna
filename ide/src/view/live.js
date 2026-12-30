/**
 * The compiler half of `<aitna-view level="sliders">`: it builds the model again for
 * new parameter values, with the real compiler in ONE worker for the whole page.
 *
 * The worker holds one build session (`core-worker.js`), so the models take turns. A
 * build gives a SNAPSHOT (`three-target.js`): the mesh, the motion, and each pattern as a
 * shader, which is sharp at once. A model whose patterns are all shaders needs no more.
 *
 * Without a snapshot (a pattern with no shader, or a driver that refuses one) a build has
 * two parts. The FAST part gives the mesh, the motion and small textures. The FULL part
 * bakes the textures at their full size. It starts when nobody has moved a slider for a
 * moment, and a new value stops it between two materials.
 *
 * A slider that moves joints only needs neither part (`move`, and `pose-table.js`).
 */
import coreWorkerUrl from "../core-worker.js?worker&url";
import { callWorker, makeWorkerClient, spawnClient } from "../worker-client.js";
import { PoseTable, rigKey } from "./pose-table.js";

const TIMEOUT_MS = 60_000;
const IDLE_MS = 400;
const TEXTURE_PX = 256;                    // as PREVIEW_BAKE_PX of the IDE
const TARGET = "three";

const models = new Set();
let client = null;
let generation = 0;
let holder = null;                         // the model of the open session
let running = false;
let snapshots = true;                      // false after this browser refused one

// A browser refuses a worker script from another origin. A page that embeds the viewer
// from another site gets a local worker that imports the script.
function createWorker() {
  const url = new URL(coreWorkerUrl, import.meta.url);
  if (url.origin === self.origin) return new Worker(url, { type: "module" });
  const shim = new Blob([`import ${JSON.stringify(url.href)};`], { type: "text/javascript" });
  return new Worker(URL.createObjectURL(shim), { type: "module" });
}

/** Load the compiler. Answers "" or the reason why it is not available. */
let starting = null;
export function startCompiler() {
  starting ||= (async () => {
    if (!client) {
      client = makeWorkerClient("compiler", TIMEOUT_MS, { create: createWorker });
      spawnClient(client);
    }
    const reply = await callWorker(client, { op: "version" });
    if (!reply.ok) starting = null;        // the next request tries again
    return reply.ok ? "" : reply.error;
  })();
  return starting;
}

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * One model. `onModel(bytes, { asset, params })` gets each picture, where `bytes` is a GLB or
 * `{ three, asset, tracks }` (it throws when the browser cannot draw that), and `onPose(joints)` each
 * pose. `onError(reason)` gets a refusal: the last good model stays. `onBusy(busy)` reports
 * the fast part. `rig` is the `rigKey` of the model on screen.
 */
export class LiveModel {
  constructor({ source, path, rig = null, onModel, onPose, onError, onBusy }) {
    Object.assign(this, { source, path, rig, onModel, onPose, onError, onBusy, params: {},
      needs: null, revision: 0, moved: null, table: null, meshes: new Set() });
    models.add(this);
  }

  /** Build with these parameter values. Only the newest request counts. */
  build(params) {
    this.params = { ...params };
    this.revision++;
    this.table = null;
    this.needs = "fast";
    this.onBusy(true);
    pump();
  }

  /**
   * Show these values, and expect that they only move joints. `slider` is `{ name, domain }`
   * when one slider changed. When the compiler answers another mesh, this becomes `build`.
   */
  move(params, slider = null) {
    if (slider && this.meshes.has(slider.name)) { this.build(params); return; }
    if (this.needs === "fast") { this.build(params); return; }     // a new mesh is on its way
    this.params = { ...params };
    this.revision++;
    this.moved = slider?.name;
    if (slider) this.aim(params, slider);
    if (slider && this.table?.complete) this.onPose(this.pose(this.table.at(params[slider.name] ?? slider.value)));
    this.needs = "move";
    pump();
  }

  /** The reader goes to this slider: compile the places of its table before the first move. */
  aim(params, { name, domain }) {
    if (!domain || this.meshes.has(name)) { this.table = null; return; }
    if (this.table?.key === PoseTable.keyOf(name, params)) return;
    this.table = new PoseTable(name, { ...params }, domain);
    pump();
  }

  pose(rests) { return this.joints.map((j, i) => ({ ...j, rest: rests[i] })); }

  stop() { models.delete(this); this.needs = null; this.table = null; this.revision++; }
}

const urgent = (m) => m.needs === "fast" || m.needs === "move";
const unfilled = (m) => m.table && !m.table.complete;

async function pump() {
  if (running) return;
  running = true;
  try {
    for (;;) {
      const waiting = [...models];
      const model = waiting.find(urgent) || waiting.find(unfilled) || waiting.find((m) => m.needs === "full");
      if (!model) return;
      // Turn the models: the one that just ran goes to the end.
      if (models.delete(model)) models.add(model);
      if (model.needs === "fast") { await buildFast(model); continue; }
      // During a drag the exact pose and the next place of the table take turns.
      if (model.needs === "move" || unfilled(model)) {
        if (model.needs === "move") await moveOnce(model);
        if (unfilled(model)) await fillTable(model);
        continue;
      }
      const { revision } = model;
      await pause(IDLE_MS);
      if (revision === model.revision && !waiting.some(urgent)) await buildFull(model);
    }
  } finally { running = false; }
}

async function compile(model, params) {
  const missing = await startCompiler();
  if (missing) return { ok: false, error: `The compiler did not load: ${missing}` };
  return callWorker(client, { op: "ir", source: model.source, path: model.path, params, overlays: {} });
}

// The exact pose for the newest values. A complete table already showed them, so the
// compile then waits until the slider rests.
async function moveOnce(model) {
  const { revision, params } = model;
  if (model.table?.complete) {
    await pause(IDLE_MS / 2);
    if (revision !== model.revision) return;
  }
  const reply = await compile(model, params);
  const newest = revision === model.revision;
  if (!models.has(model) || model.needs !== "move") return;
  if (!reply.ok) { if (newest) refuse(model, reply.error); return; }
  if (rigKey(reply.value) !== model.rig) {
    if (model.moved) model.meshes.add(model.moved);
    model.build(model.params);
    return;
  }
  model.joints = reply.value.asset.joints;
  if (newest) model.needs = null;
  // An older answer still shows the way during a drag, unless the table knows better.
  if (newest || !model.table?.complete) model.onPose(model.joints);
}

async function fillTable(model) {
  const { table } = model;
  const reply = await compile(model, table.next());
  if (model.table !== table) return;
  if (!reply.ok) { model.table = null; return; }       // a move reports the refusal
  if (rigKey(reply.value) !== model.rig) { model.meshes.add(table.name); model.table = null; return; }
  model.joints = reply.value.asset.joints;
  table.add(model.joints);
}

const call = (op, more) => callWorker(client, { op, gen: generation, ...more });

// Open a session. Answers the IR, or null after a refusal or a newer request.
async function open(model, current) {
  const missing = await startCompiler();
  if (!current()) return null;
  if (missing) { refuse(model, `The compiler did not load: ${missing}`); return null; }
  generation++;
  holder = null;
  const reply = await call("session_open", { source: model.source, path: model.path, params: model.params, overlays: {} });
  if (!current()) return null;
  if (!reply.ok) { refuse(model, reply.error); return null; }
  holder = model;
  // The motion comes in steps, one message for each compile.
  for (;;) {
    const step = await call("session_motion_step");
    if (!current()) return null;
    if (!step.ok || !step.value.more) return reply.value;
  }
}

function refuse(model, reason) {
  model.needs = null;
  model.onBusy(false);
  model.onError(String(reason).trim());
}

async function buildFast(model) {
  const { revision } = model;
  const current = () => revision === model.revision;
  const ir = await open(model, current);
  if (!ir) return;
  model.asset = ir.asset;
  if (snapshots) {
    const [three, tracks] = [await call("session_three", { stage: "preview", size: TEXTURE_PX }), await call("session_tracks")];
    if (!current()) return;
    if (three.ok && tracks.ok) {
      try {
        await model.onModel({ three: three.three, asset: ir.asset, tracks: tracks.value },
          { asset: ir.asset, params: model.params, final: three.final });
        if (!current()) return;
        model.rig = rigKey(ir);
        model.needs = three.final ? null : "full";
        model.onBusy(false);
        return;
      } catch (error) {
        console.warn("aitna-view: this browser draws the model with textures:", error);
        snapshots = false;
        if (!current()) return;
      }
    }
  }
  const reply = await call("session_realize", { stage: "preview", target: TARGET, size: TEXTURE_PX });
  if (!current()) return;
  if (!reply.ok) { refuse(model, reply.error); return; }
  model.rig = rigKey(ir);
  model.needs = reply.final === false ? "full" : null;
  model.onBusy(false);
  await model.onModel(reply.buf, { asset: ir.asset, params: model.params, final: reply.final !== false });
}

async function buildFull(model) {
  const { revision } = model;
  // A slider of another model goes first. This model keeps its request.
  const current = () => revision === model.revision && ![...models].some(urgent);
  if (holder !== model && !(await open(model, current))) return;
  const begun = await call("session_bake_begin", { target: TARGET });
  if (!current()) return;
  let reply = begun;
  for (let index = 0; reply.ok && index < begun.value.steps; index++) {
    reply = await call("session_bake_step", { index });
    if (!current()) return;
  }
  if (reply.ok) reply = await call("session_bake_finish", { target: TARGET });
  if (!current()) return;
  model.needs = null;
  // The model on screen is right, only its textures are small, so this is no refusal.
  if (!reply.ok) { console.warn("aitna-view: the full textures failed:", reply.error); return; }
  await model.onModel(reply.buf, { asset: model.asset, params: model.params, final: true });
}
