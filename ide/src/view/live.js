/**
 * The compiler half of `<aitna-view level="sliders">`: it builds the model again for
 * new parameter values, with the real compiler in ONE worker for the whole page.
 *
 * The worker holds one build session (`core-worker.js`), so the models take turns. A
 * build has two parts. The FAST part gives the mesh, the motion and small textures. The
 * FULL part bakes the textures at their full size. It starts when nobody has moved a
 * slider for a moment, and a new value stops it between two materials.
 */
import coreWorkerUrl from "../core-worker.js?worker&url";
import { callWorker, makeWorkerClient, spawnClient } from "../worker-client.js";

const TIMEOUT_MS = 60_000;
const IDLE_MS = 400;
const TEXTURE_PX = 256;                    // as PREVIEW_BAKE_PX of the IDE
const TARGET = "three";

const models = new Set();
let client = null;
let generation = 0;
let holder = null;                         // the model of the open session
let running = false;

// A browser refuses a worker script from another origin. A page that embeds the viewer
// from another site gets a local worker that imports the script.
function createWorker() {
  const url = new URL(coreWorkerUrl, import.meta.url);
  if (url.origin === location.origin) return new Worker(url, { type: "module" });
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
 * One model. `onModel(bytes, { asset, final })` gets each picture, `onError(reason)` a
 * refusal: the last good model stays. `onBusy(busy)` reports the fast part.
 */
export class LiveModel {
  constructor({ source, path, onModel, onError, onBusy }) {
    Object.assign(this, { source, path, onModel, onError, onBusy, params: {}, needs: null, revision: 0 });
    models.add(this);
  }

  /** Build with these parameter values. Only the newest request counts. */
  build(params) {
    this.params = { ...params };
    this.revision++;
    this.needs = "fast";
    this.onBusy(true);
    pump();
  }

  stop() { models.delete(this); this.needs = null; this.revision++; }
}

async function pump() {
  if (running) return;
  running = true;
  try {
    for (;;) {
      const waiting = [...models];
      const fast = waiting.find((m) => m.needs === "fast");
      const model = fast || waiting.find((m) => m.needs === "full");
      if (!model) return;
      if (!fast) {
        const { revision } = model;
        await pause(IDLE_MS);
        if (revision !== model.revision || [...models].some((m) => m.needs === "fast")) continue;
      }
      // Turn the models: the one that just ran goes to the end.
      if (models.delete(model)) models.add(model);
      await (fast ? buildFast(model) : buildFull(model));
    }
  } finally { running = false; }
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
  const reply = await call("session_realize", { stage: "preview", target: TARGET, size: TEXTURE_PX });
  if (!current()) return;
  if (!reply.ok) { refuse(model, reply.error); return; }
  model.asset = ir.asset;
  model.needs = reply.final === false ? "full" : null;
  model.onBusy(false);
  await model.onModel(reply.buf, { asset: ir.asset, final: reply.final !== false });
}

async function buildFull(model) {
  const { revision } = model;
  // A slider of another model goes first. This model keeps its request.
  const current = () => revision === model.revision && ![...models].some((m) => m.needs === "fast");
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
  await model.onModel(reply.buf, { asset: model.asset, final: true });
}
