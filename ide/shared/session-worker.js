/**
 * The half of a compiler worker that the editor and the viewer share: the build session, the
 * pieces of a `break`, and the frame round each request. `src/core-worker.js` (the editor) and
 * `src/view/viewer-worker.js` give it their own wasm bundle. The header of the first lists the
 * messages.
 */
import { formOf } from "./ahead.js";
import { clipNames, shownChannels } from "./clips.js";

// The advisories of a review: the error of each part, and the notes of the realizer.
function advisoriesOf(review) {
  const advisories = review.parts.filter((p) => p.error).map((p) => ({
    code: "E-DROP", stage: "build", msg: p.error, parts: [p.name], line: p.line || 0,
  }));
  // The realizer's OWN advisories — the `W-ANIM-*` set (`aitna-wasm/src/realize.rs`)
  // that says which declared channels the exported clip does not carry. This
  // worker rebuilt the envelope from the per-part errors alone and dropped
  // them, so the IDE could not tell a visitor that a design animates on screen
  // and is silent in the file. Two shapes meet here: a part error uses `msg` +
  // `parts`, the realizer uses `message` + `channel`. Normalize to `msg` (the
  // key `main.js` reads) and keep `channel`, which only the realizer sets.
  for (const a of review.advisories || []) advisories.push(noteRow(a));
  return advisories;
}

// The wire of the asset has the channels of the outermost shape. A copy of a shape that moves by
// itself has channels too (`copies`), and a view plays them all in the same way.
export function withCopies(reply) {
  if (!reply?.copies) return reply;
  const { copies, ...value } = reply;
  const { asset } = value;
  return { ...value, asset: { ...asset, channels: [...asset.channels, ...copies.channels],
    params: { ...asset.params, ...copies.params } } };
}

// The value as a view reads it: with the channels of the copies, and with those of the clip `clip` only.
function inView(value, clip) {
  const shown = withCopies(value);
  if (shown?.asset?.channels) {
    shown.asset.clips = clipNames(shown.asset.channels);
    shown.asset.channels = shownChannels(shown.asset, clip);
  }
  return shown;
}

const noteRow = (a) => ({
  code: a.code,
  stage: a.stage,
  msg: a.message || a.msg || "",
  parts: Array.isArray(a.parts) ? a.parts : [],
  channel: a.channel || "",
});

// The reply for one `RealizeOut` (the one-call realize or a session stage).
// `final` is `false` for a PREVIEW of the build session (the untextured mesh
// or the small preview bake): the IDE shows it and never exports it.
export function realizeReply(out) {
  const review = JSON.parse(out.review());
  const glb = out.glb();
  // An older bundle has no `timings` accessor; the record is then absent.
  let timings = null;
  if (typeof out.timings === "function") {
    try { timings = JSON.parse(out.timings()); } catch { timings = null; }
  }
  const final = typeof out.is_final === "function" ? out.is_final() : true;
  out.free();
  if (review.error || !glb.length) {
    return { ok: false, error: review.error || "the realizer produced no mesh" };
  }
  const advisories = advisoriesOf(review);
  return {
    ok: true,
    buf: glb.buffer,
    timings,
    final,
    // `target` carries the TARGET CONSUMER PROFILE the realizer actually used
    // (`aitna_core::profile`) — the IDE's export path states which profile
    // built the file from THIS, not from the dropdown's live value, so the
    // stated profile is what the bytes actually are.
    //
    // `animation` is the exported node clip: its duration, key count and the
    // joints it drives. A design whose only channels are material or geometry
    // channels has NO node clip, so this field is absent — that absence is the
    // fact the staged preview reports.
    review: {
      parts: review.parts.filter((p) => !p.error).length,      // the parts in the file
      advisories,
      target: review.target || null,
      animation: review.animation || null,
      // At `low` and `high`: the error, and each part that keeps the mesh of `standard`.
      geometry: review.geometry_detail || null,
      // Of an export: the level of the merge, with the draws before and after.
      merge: review.merge || null,
      textures: review.texture_detail || null,
      // False when no texture of the model follows the detail.
      texturesFollow: !!review.texture_bake?.budget,
      // The materials that a limit holds at a smaller texture than they ask for.
      heldBack: (review.texture_bake?.budget?.refused || []).map((r) => r.material),
      triangles: review.parts.reduce((n, p) => n + (p.tris || 0), 0),
      // What a first frame leaves out (`BuildSession::realize_rest`).
      omits: review.omits || [],
      // Each image that does not load, with the parts and channels that use it.
      failedImages: review.failed_images || [],
    },
    transfer: [glb.buffer],
  };
}


// The reply for one snapshot of the direct viewport (`ThreeSceneOut`): a manifest,
// and one buffer with the bytes that the main thread does not have. `three-target.js`
// reads both.
function threeReply(out) {
  const { review, ...manifest } = JSON.parse(out.manifest());
  const data = out.data();
  const timings = JSON.parse(out.timings());
  out.free();
  return {
    ok: true,
    three: { manifest, data },
    timings,
    final: !review.omits.length,
    review: {
      parts: review.parts.filter((p) => !p.error).length,
      advisories: advisoriesOf(review),
      omits: review.omits,
    },
    transfer: [data.buffer],
  };
}

// ---- the build session (live-edit plan, step 2) -----------------------------
// ONE `BuildSession` (rust/aitna-wasm/src/realize/session.rs) per build: it
// compiles the source once, and the IR, the tracks and every realize stage
// read that one compile. The main thread numbers each build with a
// GENERATION; a session op names the generation it belongs to.
//
// `latestGen` is the newest generation this worker has seen. A message of an
// older generation is STALE: the worker drops it without running it and
// answers `{ ok: false, stale: true }`. The worker reads its messages one at a
// time, so it checks the generation between stages: a stage that already runs
// runs to its end, and the next stage of a stale build does not start. The
// worker is never terminated for this — a respawn loads the wasm again, which
// is slow.
let session = null;        // { gen, s: BuildSession }
let latestGen = 0;
let other = null;          // { s, hash }: the session of `ahead`

function dropOther() { other?.s.free(); other = null; }

function noteGeneration(gen) {
  if (typeof gen !== "number") return;
  if (gen > latestGen) { latestGen = gen; dropOther(); }
  if (session && session.gen < latestGen) {
    session.s.free();
    session = null;
  }
}

// The session of generation `gen`, or null when that build is stale or has
// no session (a respawned worker holds none).
function sessionOf(gen) {
  return session && session.gen === gen ? session.s : null;
}

const STALE = { ok: false, stale: true, error: "stale build" };

// The sum of stage records (`aitna_core::timings`): the bake steps of a
// staged full bake and the finish read as one record, like the one-call
// realize. Spans keep their order, the steps first.
function mergeTimings(finish, steps) {
  const stages = new Map();
  for (const rec of [...steps, finish]) {
    for (const st of rec.stages || []) {
      const have = stages.get(st.stage) || { stage: st.stage, ms: 0, calls: 0 };
      have.ms += st.ms;
      have.calls += st.calls;
      stages.set(st.stage, have);
    }
  }
  const sum = (k) => [...steps, finish].reduce((a, r) => a + (r[k] || 0), 0);
  return {
    ...finish,
    total_ms: sum("total_ms"),
    unstaged_ms: sum("unstaged_ms"),
    stages: [...stages.values()],
    spans: [...steps, finish].flatMap((r) => r.spans || []),
    joint_rests: {
      shared: [...steps, finish].reduce((a, r) => a + (r.joint_rests?.shared || 0), 0),
      alone: [...steps, finish].reduce((a, r) => a + (r.joint_rests?.alone || 0), 0),
    },
  };
}

// One session op. Returns the reply body, or `{ json }` for an envelope that
// the common path below parses.
function sessionOp(mod, msg) {
  const { op, gen } = msg;
  noteGeneration(gen);
  if (op === "supersede") return { ok: true, value: { gen: latestGen } };
  if (gen < latestGen) return STALE;
  if (op === "session_open") {
    if (session) { session.s.free(); session = null; }
    const s = new mod.BuildSession(msg.source, msg.path, JSON.stringify(msg.params || {}),
      JSON.stringify(msg.overlays || {}));
    if (msg.background) s.skip_shapes?.();
    if (msg.clip) s.show_clip?.(msg.clip);
    session = { gen, s };
    return { json: s.ir_wire() };
  }
  if (op === "session_ahead" || op === "session_ahead_three") return ahead(mod, msg);
  const s = sessionOf(gen);
  if (op === "session_close") {
    if (s) { s.free(); session = null; }
    return { ok: true, value: {} };
  }
  if (!s) return STALE;
  if (op === "session_three") {
    return threeReply(s.realize_three(msg.stage, msg.size || 0, JSON.stringify(msg.known || []),
      msg.shaders !== false));
  }
  // The motion (the tracks and the clip) is STAGED as the full bake below is: one
  // message for each compile, so a newer edit waits for at most one.
  if (op === "session_motion_step") {
    const t = s.motion_step();
    if (t) (session.motionTimings ||= []).push(JSON.parse(t));
    return { ok: true, value: { more: !!t } };
  }
  if (op === "session_motion_notes") {
    const notes = JSON.parse(s.motion_notes?.(msg.target || "generic") || "[]");
    return { ok: true, value: notes.map(noteRow) };
  }
  if (op === "session_jump_step") return { ok: true, value: { more: !!s.jump_step?.() } };
  if (op === "session_link_step") return { ok: true, value: { more: !!s.link_step?.() } };
  if (op === "session_link") {
    return { ok: true, value: s.slider_link ? JSON.parse(s.slider_link(msg.shaders !== false))
      : { link: null, refused: [] } };
  }
  if (op === "session_tracks") {
    const value = JSON.parse(s.channel_tracks(msg.samples || 0));
    if (value.error) return { ok: false, error: value.error };
    if (value.timings) value.timings = mergeTimings(value.timings, session.motionTimings || []);
    return { ok: true, value };
  }
  // The STAGED full bake (live-edit plan, step 2 follow-up): `begin` plans it
  // and returns the stage count, each `step` bakes ONE material, and `finish`
  // writes the GLB, whose bytes equal those of `session_realize` "full". Each
  // op is a message of its own, so the generation check above runs between
  // two materials: a newer edit waits for at most one material bake.
  if (op === "session_bake_begin") {
    session.bakeTimings = [];
    return { ok: true, value: { steps: s.bake_begin(msg.target || "generic") } };
  }
  if (op === "session_bake_step") {
    const t = s.bake_step(msg.index);
    if (t) (session.bakeTimings ||= []).push(JSON.parse(t));
    return { ok: true, value: {} };
  }
  if (op === "session_bake_finish") {
    const reply = realizeReply(s.bake_finish(msg.target || "generic"));
    if (reply.ok && reply.timings) {
      reply.timings = mergeTimings(reply.timings, session.bakeTimings || []);
    }
    return reply;
  }
  if (op === "session_realize") {
    const target = msg.target || "generic";
    const out = msg.stage === "rest" ? s.realize_rest(target)
      : msg.stage === "mesh" ? s.realize_mesh(target)
      : msg.stage === "preview" ? s.realize_preview(target, msg.size)
      : s.realize_full(target);
    return realizeReply(out);
  }
  return { ok: false, error: `unknown op ${op}` };
}

// The model at other values (`ahead.js`), beside the session: a compile, and then a snapshot at the full size. Two
// messages, so that a newer build waits for one of them at most. `same` is false when more than the finishes differ
// from the model with the form `msg.form`. Nothing is realized then.
function ahead(mod, msg) {
  if (msg.op === "session_ahead") {
    dropOther();
    const s = new mod.BuildSession(msg.source, msg.path, JSON.stringify(msg.params), JSON.stringify(msg.overlays || {}));
    if (msg.clip) s.show_clip?.(msg.clip);
    const { error, asset, geo_hash: hash } = inView(JSON.parse(s.ir_wire()), msg.clip);
    const same = !error && formOf(asset) === msg.form;
    if (same) other = { s, hash }; else s.free();
    return error ? { ok: false, error } : { ok: true, value: { same } };
  }
  if (!other) return STALE;
  const { s, hash } = other;
  try {
    return { ...threeReply(s.realize_three("full", 0, JSON.stringify(msg.known), msg.shaders !== false)), hash };
  } finally { dropOther(); }
}

const SESSION_OPS = new Set(["supersede", "session_open", "session_close", "session_motion_step", "session_jump_step", "session_tracks", "session_motion_notes",
  "session_link_step", "session_link", "session_ahead", "session_ahead_three",
  "session_realize", "session_three", "session_bake_begin", "session_bake_step", "session_bake_finish"]);

/** The GLB of the pieces of each `break`: an empty buffer when nothing breaks. */
function pieces(mod, msg) {
  const { buffer } = mod.pieces_glb_with_overlays(msg.source, msg.path, JSON.stringify(msg.params || {}),
    JSON.stringify(msg.overlays || {}), msg.target || "generic", msg.sizes && JSON.stringify(msg.sizes));
  return { ok: true, buf: buffer, transfer: [buffer] };
}

/**
 * Answer the messages of this worker. `load(compiled)` gives the ready wasm module. `more(mod, msg)` does
 * the ops of one app: it answers `{ json }`, a whole reply, or null for an op that it does not know.
 *
 * It never throws back across the boundary: a load failure, malformed JSON and a wasm panic
 * are each a reply `ok: false` with the reason.
 */
export function serve(load, more = () => null) {
  let starting = null;
  const ready = (compiled) => (starting ||= load(compiled));
  self.onmessage = async (ev) => {
    const msg = ev.data || {};
    const { id, op } = msg;
    if (op === "init") { ready(msg.module).catch(() => {}); return; }   // the next op reports a failure
    try {
      const mod = await ready();
      const reply = (SESSION_OPS.has(op) ? sessionOp(mod, msg) : op === "pieces" ? pieces(mod, msg) : more(mod, msg))
        ?? { ok: false, error: `unknown op ${op}` };
      if (!("json" in reply)) {
        const { transfer, ...body } = reply;
        self.postMessage({ id, ...body }, transfer || []);
        return;
      }
      const value = JSON.parse(reply.json);
      // A compile refusal is an ENVELOPE, not an exception (the core never
      // throws for one). Hand it back as a failure so one call site handles both.
      if (value && typeof value.error === "string") {
        self.postMessage({ id, ok: false, error: value.error });
        return;
      }
      self.postMessage({ id, ok: true, value: inView(value, msg.clip) });
    } catch (e) {
      const text = (e && e.message) || String(e);
      // A trap stops the module in the middle of a call: its stack pointer and its borrows
      // stay as they were, so each later call can fail. The client starts a new worker.
      const dead = e instanceof RangeError || e instanceof WebAssembly.RuntimeError;
      const error = dead ? `the compiler stopped and starts again (${text})` : text;
      console.warn(`aitna core worker: ${op} failed:`, error);
      self.postMessage({ id, ok: false, error, dead });
    }
  };
}
