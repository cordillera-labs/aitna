/**
 * The compiler half of `<aitna-view level="sliders">`: it shows the model for new parameter
 * values, with the real compiler in ONE worker for the whole page.
 *
 * A slider goes the shortest way that is exact:
 *   1. INSTANT (`shared/instant.js`): the value reaches only joints and numbers of materials. The next frame
 *      shows it, and nothing compiles.
 *   2. LIVE: a build of the model at the time where the clock stands. It leaves the motion out,
 *      so it is on screen first. During a drag one build follows the other, each with the newest value.
 *      A newer value never stops the one that runs: a drag that is quicker than a build would show nothing.
 *   3. SETTLE: when the slider rests, the motion for the new values. The clock then goes on.
 *   4. LINK: the search for the sliders that are instant from now on.
 *   5. AHEAD (`shared/ahead.js`): a build of each other option that changes only a decal. A pick then shows it at once.
 *      This step waits for `want`: a page that the reader only looks at does not do it.
 * Before the reader touches a slider, `prepare` takes the steps 3 and 4 for the values of the source.
 *
 * A slider that WILL be instant does not start this again when it moves before step 4 is done. The steps go on
 * for the values that they started with (`base`), and the newest values are on screen with the link.
 *
 * The worker holds one build session (`shared/session-worker.js`), so the models take turns. A build gives a
 * SNAPSHOT (`shared/three-target.js`). A browser that cannot draw one gets a GLB with baked textures.
 */
import viewerWorkerUrl from "./viewer-worker.js?worker&url";
import { Ahead } from "../../shared/ahead.js";
import { clocksAt } from "../../shared/clip.js";
import { InstantSliders } from "../../shared/instant.js";
import { isHue } from "../../shared/params.js";
import { followed } from "../../shared/slider-link.mjs";
import { callWorker, makeWorkerClient, spawnClient } from "../../shared/worker-client.js";

const TIMEOUT_MS = 60_000;
const REST_MS = 150;                       // the slider rests: make the motion
const BAKE_MS = 400;
const AHEAD_MS = 600;                      // the reader rests after a change: build the other options of a pick
const TEXTURE_PX = 256;                    // as PREVIEW_BAKE_PX of the IDE
const PIECES_PX = 512;                     // a bake at the full size takes 10 s for the crate, and this one 1 s
const TARGET = "three";
const STEPS = ["live", "settle", "bake", "link", "prepare", "ahead"];   // the first one goes first

const models = new Set();
let client = null;
let generation = 0;
let opened = null;                         // { model, key, asset } of the session in the worker
let running = false;
let snapshots = true;                      // false after this browser refused one

// A browser refuses a worker script from another origin. A page that embeds the viewer
// from another site gets a local worker that imports the script.
function createWorker() {
  const url = new URL(viewerWorkerUrl, import.meta.url);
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
const call = (op, more) => callWorker(client, { op, gen: generation, ...more });
const unlike = (a, b) => [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((n) => a[n] !== b[n]);
const keyOf = (params) => JSON.stringify(Object.entries(params).sort(([a], [b]) => (a < b ? -1 : 1)));

/**
 * One model.
 *
 * `stage` is the picture (`View` of `stage.js`): `time`, `known()`, `show(source, options)` and `adjust(numbers)`.
 * `asset` has the params and the channels of the source, or it is null before the first build. `manual`
 * holds the values of the clocks while the reader poses the model by hand. `posed` has the joints of that pose: a
 * build with the motion has the clocks free, so its own joints stand somewhere else.
 *
 * `on` gets the events: `busy(what)`, with "model", "motion" or ""; `picture({ asset, params, final, moving })` after each
 * new picture; `error(reason)`, where the last good model stays; `instant(names)`, the instant sliders; and
 * `caughtUp()`, when the link shows values that waited for it.
 */
export class LiveModel {
  constructor({ source, path, asset = null, manual = {}, clip = "", stage, on }) {
    Object.assign(this, { source, path, asset, manual, clip, stage, on, values: {}, base: {}, soon: null, late: false, unbaked: false,
      revision: 0, needs: null, hand: false, tracks: null, rigged: null, posed: null,
      ahead: new Ahead(), interest: null, full: false, moves: 0, whole: false });
    this.instant = new InstantSliders({
      program: () => path,
      params: () => this.asset?.params ?? {},
      overrides: () => this.params,
      tracks: () => this.tracks,
      changed: () => on.instant(this.instant?.sliders ?? new Set()),
      left() {},
      show: ({ rests, materials, tracks }) => {
        const joints = this.asset.joints.map((j) => (rests.has(j.id) ? { ...j, rest: rests.get(j.id) } : j));
        if (!stage.adjust({ asset: { ...this.asset, joints }, materials, tracks, hand: this.hand })) return false;
        this.asset = { ...this.asset, joints };
        this.posed = this.hand ? joints : null;
        this.tracks = tracks;
        return true;
      },
    });
    models.add(this);
  }

  // `values` are those of the panel, and `base` those that the steps build. `soon` has the instant sliders of the last
  // link, or null before the first one. `late`: the newest values wait for the link. `unbaked`: the bake comes after it.
  // `interest` is the param that the reader went to last, "" for the panel as a whole, or null before that.
  // `full`: each option of the values of now is prepared.

  /** The values of the picture: those of the panel, and in a pose by hand those of the clocks. */
  get params() { return this.hand ? { ...this.values, ...this.manual } : this.values; }

  /** The key of the builds that are made ahead: the motion of a clip is in them. */
  get program() { return `${this.path}|${this.clip}`; }

  /** Build the first model, for a page without a prebuilt one. */
  start() { this.build("settle"); this.on.busy("model"); }

  /** The reader can go to the sliders soon: get ready, and show nothing of it. */
  prepare() { if (this.idle && !this.instant.holds) { this.needs = "prepare"; pump(); } }

  /** The reader goes to the control `name`, or to the panel (""): its other options come first. */
  want(name) {
    if (name || this.interest === null) this.interest = name;
    if (this.soon && !this.needs && !this.full) { this.needs = "ahead"; pump(); }
  }

  /** The step when nothing else waits. */
  get last() { return this.interest === null ? null : "ahead"; }

  /** Does nothing wait? The options that the worker makes ahead do not count. */
  get idle() { return !this.needs || this.needs === "ahead"; }

  /** Do the newest values wait for the link that the steps make now? */
  get waits() { return !this.instant.shown && unlike(this.base, this.values).length > 0; }

  // Before the first link a hue and a pick of a colour are a guess. `link` builds the model when the guess is wrong.
  #soon(name) {
    const { kind } = this.asset?.params[name] ?? {};
    return this.soon ? this.soon.has(name) : isHue({ name, kind }) || String(kind).toLowerCase() === "vec3";
  }

  /** Show these values. Only the newest request counts. Answers true when they are on screen now. */
  change(values, hand = this.hand) {
    const sameHand = hand === this.hand;
    this.interest = unlike(this.values, values)[0] ?? this.interest ?? "";
    this.moves++;
    this.full = false;
    this.values = { ...values };
    this.hand = hand;
    this.instant.change();
    if (this.instant.holds) {
      this.instant.frame();
      if (this.instant.shown) {
        if (!this.needs) { this.needs = "ahead"; pump(); }
        return true;
      }
    }
    const ready = snapshots && !hand && sameHand && this.ahead.find(this.program, this.asset, values, this.stage.known());
    if (ready) { this.#swap(ready); return true; }
    if (!this.instant.holds && snapshots && sameHand && unlike(this.base, values).every((n) => this.#soon(n))) {
      this.late = true;
      if (this.idle) { this.needs = "prepare"; pump(); }
      this.on.busy("model");
      return false;
    }
    this.build(snapshots ? "live" : "settle");
    this.on.busy("model");
    return false;
  }

  /** Play the clip `name`. The sliders keep their values. */
  play(name) {
    this.clip = name;
    this.instant.change();
    this.build("settle");
    this.on.busy("motion");
  }

  // Show a build that is here. The exact build follows, with its link and the other options.
  async #swap({ three }) {
    this.build("settle");
    this.whole = true;
    const { base: params, asset, tracks } = this;     // the asset differs in its finishes alone
    try {
      if (!await this.stage.show({ three, asset, tracks }, { hand: null })) return;
    } catch (error) { console.warn("aitna-view: a build that was made ahead:", error); return; }
    this.on.picture({ asset, params, final: true, moving: true });
  }

  /** The clocks take the joints again. */
  letGo() {
    this.hand = false;
    if (this.needs === "live") return;     // the build on its way gives the motion too
    this.instant.change();
    this.instant.frame();
    if (!this.instant.shown) { this.build("settle"); this.on.busy("motion"); }
  }

  /** The GLB of the pieces of each `break`, or `{ error }`. The values are those at the call of `sent`. */
  async pieces(sent) {
    const missing = await startCompiler();
    if (missing) return { error: `The compiler did not load: ${missing}` };
    sent();
    const reply = await callWorker(client, { op: "pieces", source: this.source, path: this.path, params: this.values, overlays: {},
      target: TARGET, size: PIECES_PX });
    return reply.ok ? reply.buf : { error: reply.error };
  }

  /** Build the newest values, from this step on. */
  build(step) { this.revision++; this.late = this.whole = this.full = false; this.base = { ...this.values }; this.needs = step; pump(); }

  stop() { models.delete(this); this.needs = null; this.revision++; }
}

async function pump() {
  if (running) return;
  running = true;
  try {
    for (;;) {
      const [model] = [...models].filter((m) => m.needs).sort((a, b) => STEPS.indexOf(a.needs) - STEPS.indexOf(b.needs));
      if (!model) return;
      models.delete(model);                // turn the models: this one goes to the end
      models.add(model);
      await run[model.needs](model);
    }
  } finally { running = false; }
}

// Is this step still wanted? A new value ends it, and so does a slider of another model, which goes first.
const still = (model) => {
  const { revision } = model;
  return () => revision === model.revision && ![...models].some((m) => m !== model && m.needs === "live");
};

// Do not call this for a build that a newer value follows: that value would get no build.
function refuse(model, reason) {
  model.needs = null;
  model.on.busy("");
  model.on.error(String(reason).trim());
}

// Open a session, or keep the one that has these values. Answers the asset, or null.
async function open(model, params, current) {
  const key = keyOf({ ...params, "": model.clip }), { revision } = model;
  if (opened?.model === model && opened.key === key) return opened.asset;
  const missing = await startCompiler();
  if (!current()) return null;
  if (missing) { refuse(model, `The compiler did not load: ${missing}`); return null; }
  generation++;
  opened = null;
  const reply = await call("session_open", { source: model.source, path: model.path, params, overlays: {}, clip: model.clip });
  if (reply.ok) opened = { model, key, asset: { ...reply.value.asset, seeds: reply.value.seeds }, moves: false };
  if (!current()) return null;
  if (!reply.ok) { if (revision === model.revision) refuse(model, reply.error); return null; }
  return opened.asset;
}

// Make the motion of the session, one message for each compile.
async function motion(current) {
  while (!opened.moves) {
    const step = await call("session_motion_step");
    if (!current()) return false;
    if (!step.ok || !step.value.more) opened.moves = true;
  }
  return true;
}

const run = {
  ahead,

  // A newer value does not stop this build.
  async live(model) {
    const { revision, base: values, hand } = model;
    const alive = () => models.has(model);
    const clocks = hand ? model.manual : clocksAt(model.asset, model.stage.time, model.rigged);
    const asset = await open(model, { ...values, ...clocks }, alive);
    if (!asset) return;
    const reply = await call("session_three", { stage: "rest", known: model.stage.known() });
    if (!alive()) return;
    if (!reply.ok) { if (revision === model.revision) refuse(model, reply.error); return; }
    try {
      if (!await model.stage.show({ three: reply.three, asset }, { frozen: true, hand: hand && asset.joints })) return;
    } catch (error) { noSnapshots(error); model.needs = "settle"; return; }
    model.asset = asset;
    model.posed = hand ? asset.joints : null;
    model.tracks = null;
    model.instant.built(values);
    model.on.picture({ asset, params: values, final: false, moving: false });
    if (revision !== model.revision) return;
    model.needs = "settle";
    model.on.busy(asset.channels.length && !hand ? "motion" : "");
  },

  settle: (model) => settle(model, REST_MS),
  prepare: (model) => settle(model, 0),

  // The textures that a snapshot left out, or those of a GLB.
  async bake(model) {
    const current = still(model);
    await pause(BAKE_MS);
    if (!current()) return;
    if (model.waits) { model.unbaked = true; model.needs = "link"; return; }
    const { base: values } = model;
    const asset = await open(model, values, current);
    if (!asset || !await motion(current)) return;
    let reply;
    if (snapshots) reply = await call("session_three", { stage: "full", known: model.stage.known() });
    else {
      const begun = reply = await call("session_bake_begin", { target: TARGET });
      for (let index = 0; current() && reply.ok && index < begun.value.steps; index++) {
        reply = await call("session_bake_step", { index });
      }
      if (current() && reply.ok) reply = await call("session_bake_finish", { target: TARGET });
    }
    if (!current()) return;
    model.needs = !snapshots ? null : model.instant.holds ? model.last : "link";
    // The model on screen is right, only its textures are small, so this is no refusal.
    if (!reply.ok) { console.warn("aitna-view: the full textures failed:", reply.error); return; }
    await model.stage.show(snapshots ? { three: reply.three, asset, tracks: model.tracks } : reply.buf, { hand: model.hand && model.posed });
    model.instant.built(values);
    model.instant.frame();
    model.on.picture({ asset, params: values, final: true, moving: true });
  },

  async link(model) {
    const current = still(model);
    const asset = await open(model, model.base, current);
    if (!asset || !await motion(current)) return;
    let reply;
    do {
      for (let more = true; more;) {
        const step = await call("session_link_step");
        if (!current()) return;
        more = step.ok && step.value.more;
      }
      reply = await call("session_link");
      if (!current()) return;
    } while (reply.ok && reply.value.again);
    model.needs = model.unbaked ? "bake" : model.last;
    model.unbaked = false;
    let link = reply.ok ? reply.value.link : null;
    const late = unlike(model.base, model.values);
    try { model.instant.take(link); } catch (error) {
      console.warn("aitna-view: no instant sliders:", error);
      model.instant.take(link = null);
    }
    model.soon = new Set(model.instant.sliders);
    if (!model.late) return;
    // The link holds the values of `base`. It cannot show a new value of a param that it does not follow.
    if (link && late.every((n) => model.soon.has(n) || model.instant.follows(n))) {
      model.instant.change();
      model.instant.frame();
    } else model.instant.take(null);
    if (model.instant.shown || !late.length) { model.late = false; model.on.caughtUp(); return; }
    model.build("live");
    model.on.busy("model");
  },
};

// The other options of a pick. The reader can move a slider at any time, and each message is short.
async function ahead(model) {
  const { revision, moves, interest } = model;
  const current = () => revision === model.revision && moves === model.moves && interest === model.interest && [...models].every((m) => m.idle);
  await pause(moves ? AHEAD_MS : REST_MS);
  if (!current()) return;
  if (snapshots && !model.hand) {
    model.full = await model.ahead.fill({ program: model.program, source: model.source, path: model.path, clip: model.clip, asset: model.asset, params: model.values,
      skip: model.instant.sliders, first: interest, known: () => model.stage.known(), call, isCurrent: current });
  }
  if (current()) model.needs = null;
}

function noSnapshots(error) {
  console.warn("aitna-view: this browser draws the model with textures:", error);
  snapshots = false;
}

async function settle(model, wait) {
  const current = still(model);
  if (wait) await pause(wait);
  if (!current()) return;
  const { base: values, hand } = model;
  // A GLB carries its own pose, so a pose by hand needs the build for it.
  const asset = await open(model, hand && !snapshots ? model.params : values, current);
  if (!asset || !await motion(current)) return;
  if (hand && !snapshots) model.posed = asset.joints;
  const refit = !Object.keys(values).length;                   // Reset also gives the first framing
  const table = await call("session_tracks");
  let reply = null;
  if (snapshots) {
    // the picture of a build that was made ahead has its full textures
    reply = await call("session_three", { stage: model.whole ? "full" : "preview", size: TEXTURE_PX, known: model.stage.known() });
    if (!current()) return;
    if (!table.ok || !reply.ok) { refuse(model, table.error || reply.error); return; }
    const tracks = followed(table.value);
    try {
      if (!await model.stage.show({ three: reply.three, asset, tracks }, { refit, hand: hand && model.posed })) return;
      model.tracks = tracks;
      model.rigged = new Set(asset.channels.map((c) => c.name).filter((n) => tracks.channels?.[n] || tracks.parts?.[n]));
      if (!current()) { model.asset = asset; return; }
    } catch (error) {
      noSnapshots(error);
      if (!current()) return;
    }
  }
  if (!snapshots) {
    reply = await call("session_realize", { stage: "preview", target: TARGET, size: TEXTURE_PX });
    if (!current()) return;
    if (!reply.ok) { refuse(model, reply.error); return; }
    await model.stage.show(reply.buf, { refit, hand: hand && model.posed });
    if (!current()) return;
  }
  model.asset = asset;
  model.instant.built(values);
  model.needs = reply.final === false ? "bake" : snapshots ? "link" : null;
  model.unbaked = false;
  model.on.picture({ asset, params: values, final: reply.final !== false, moving: true });
  model.on.busy(model.waits ? "model" : "");
}
