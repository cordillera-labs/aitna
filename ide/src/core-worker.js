// Web Worker: the whole Aitna core, off the main thread.
//
// The IDE runs THREE instances of this file (see `main.js`):
//
//   * the COMPILE worker — `check` (and `ir`, `tracks` when the bundle has no
//     build session). Every keystroke lands here, so it must never wait
//     behind anything.
//   * the BUILD worker — the build session (`session_*`, below): one compile
//     for each edit gives the IR, the tracks and the realize stages. One build
//     can run for seconds on a heavy sweep or boolean asset, and a wasm module
//     is single-threaded, so a build sharing the compile worker would stall
//     diagnostics for its whole run.
//
//   * the REVIEW worker — the geometry review (`review`). It starts after the
//     final frame of a build, realizes every part again and can run for
//     seconds, so it must delay neither the diagnostics nor the next build.
//     Its worker spawns with the first review.
//
// One module worker per (re)spawn, `type: "module"` so it can `import` the
// wasm-bindgen ES-module bundle (rust/aitna-wasm/build-wasm.sh → ide/src/wasm/).
// Lazily inited on the FIRST message, not at construction — spawning a worker
// is cheap; fetching the multi-MB `.wasm` is not, and stays deferred until work
// actually arrives.
//
// Message in:  { id, op, … }
//   op "init"     { module } — a compiled module (`shared-module.js`), before every
//                 other message. It has no reply
//   op "realize"  { source, path, params, overlays, target }
//   op "pieces"   { source, path, params, overlays, target, size } — the GLB of the pieces
//                 of each `break`; its `buf` is empty when nothing breaks
//   op "check"    { source, path, overlays, styles }
//   op "ir"       { source, path, params, overlays }
//   op "tracks"   { source, path, params, overlays, samples }
//   op "review"   { source, path, params, overlays, tier } — the
//                 `aitna review --json` envelope: `advisories`, and `not_run`,
//                 the rules this core did not complete
//   op "probe"    { source, line, col }
//   op "rewrite"  { source, rewriteOp, body }
//   op "edit"     { source, editOp, body, path, overlays }
//   op "synthesize" { source, path, part, point, normal, shape, params, overlays }
//   op "outline"  { source }
//   op "instance_records" { source, path, params, overlays }
//   op "clip_keys" { duration, grid, keys } — the key count of an export
//   op "version"  {}
//
//   The BUILD SESSION ops (the build worker; see `sessionOp` below):
//   op "supersede"       { gen }   — a newer build started; drop older ones
//   op "session_open"    { gen, source, path, params, overlays } — compile
//                        once, answer the `ir` envelope
//   op "session_motion_step" { gen } — make some of the joint rests that the
//                        tracks and the clip read, at most one compile;
//                        answers `{ more }`
//   op "session_jump_step" { gen } — search the tracks for the jumps of the
//                        joints, at most one compile; `value.more` as above.
//                        `session_tracks` then has two samples at each jump
//   op "session_tracks"  { gen, samples } — the `tracks` envelope
//   op "session_realize" { gen, stage: "rest" | "mesh" | "preview" | "full",
//                        target, size }
//   op "session_bake_begin"  { gen, target } — plan the STAGED full bake;
//                        answers `{ steps }`
//   op "session_bake_step"   { gen, index } — bake the rasters of material `index`
//   op "session_bake_finish" { gen, target } — the realize reply of the full GLB
//   op "session_link_step" { gen } — search for the sliders that need no compile
//                        (`slider-link.mjs`), at most one compile; `value.more` as above
//   op "session_link"    { gen, shaders } — `{ link, refused }` after the last step
//   op "session_motion_notes" { gen, target } — the motion that a GLB cannot show
//   op "session_close"   { gen }
//   A session op of a generation older than the newest one seen answers
//   `{ id, ok: false, stale: true, error: "stale build" }`.
//
//   `params` values are JSON numbers (INEXACT) or rational strings ("1/10",
//   exact; `aitna_core::compile::params_from_json`).
//
//   `overlays` is `{ "<path>": "<source>", … }` — the workspace map (see
//   `getOverlays()` in main.js). wasm has no filesystem, so this map IS the
//   file system: an `import` of a path the map does not carry is a genuine
//   `E-IMPORT`, not a reason to ask a server.
//
//   `target` is the TARGET CONSUMER PROFILE word (`aitna_core::profile`) —
//   omitted or empty means `generic`, the core-glTF floor.
//
// Message out (always exactly one reply per request `id`):
//   realize: { id, ok: true, buf: ArrayBuffer /* transferred */, review, timings, final }
//            (`final` is false for a session preview: never export it)
//   others:  { id, ok: true, value: <the parsed envelope> }
//
//   `timings` (realize) and `value.timings` (check, ir, tracks) are the core's
//   stage record (`aitna_core::timings`): `{ total_ms, unstaged_ms,
//   stages: [{ stage, ms, calls }], spans: [{ stage, label, ms, self_ms }] }`.
//   They are a measurement; nothing in the IDE's output reads them.
//   failure: { id, ok: false, error: "<reason>" }
//
// Never throws back across the boundary: every failure — module load, malformed
// JSON, a wasm panic — is caught and answered as `ok: false` with its reason.
let wasmMod = null;
let initPromise = null;

function ensureInit(compiled) {
  if (wasmMod) return Promise.resolve(wasmMod);
  if (!initPromise) {
    initPromise = import("./wasm/aitna_wasm.js").then(async (mod) => {
      // with no module it fetches aitna_wasm_bg.wasm relative to this worker module
      await mod.default(compiled && { module_or_path: compiled });
      wasmMod = mod;
      return mod;
    });
  }
  return initPromise;
}

function realize(mod, { source, path, params, overlays, target, keys, size }) {
  const out = mod.realize_glb_with_overlays(
    source,
    path,
    JSON.stringify(params || {}),
    JSON.stringify(overlays || {}),
    undefined,             // clips_json — the IDE builds the whole-asset loop
    target || "generic",
    keys ? JSON.stringify(keys) : undefined,
    size || undefined,     // texture_size — none is the automatic size of the target
  );
  return realizeReply(out);
}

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
function realizeReply(out) {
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

function noteGeneration(gen) {
  if (typeof gen !== "number") return;
  if (gen > latestGen) latestGen = gen;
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
    session = { gen, s };
    return { json: s.ir_wire() };
  }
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

const SESSION_OPS = new Set(["supersede", "session_open", "session_close", "session_motion_step", "session_jump_step", "session_tracks", "session_motion_notes",
  "session_link_step", "session_link",
  "session_realize", "session_three", "session_bake_begin", "session_bake_step", "session_bake_finish"]);

self.onmessage = async (ev) => {
  const msg = ev.data || {};
  const { id, op } = msg;
  if (op === "init") { ensureInit(msg.module).catch(() => {}); return; }   // the next op reports a failure
  try {
    const mod = await ensureInit();
    if (op === "realize") {
      const r = realize(mod, msg);
      const { transfer, ...body } = r;
      self.postMessage({ id, ...body }, transfer || []);
      return;
    }
    if (op === "pieces") {
      const { buffer } = mod.pieces_glb_with_overlays(msg.source, msg.path, JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}), msg.target || "generic", msg.size || undefined);
      self.postMessage({ id, ok: true, buf: buffer }, [buffer]);
      return;
    }
    let json;
    if (SESSION_OPS.has(op)) {
      const r = sessionOp(mod, msg);
      if (!("json" in r)) {
        const { transfer, ...body } = r;
        self.postMessage({ id, ...body }, transfer || []);
        return;
      }
      json = r.json;
    } else if (op === "check") {
      json = mod.check_module(msg.source, msg.path, JSON.stringify(msg.overlays || {}),
        msg.styles || "");
    } else if (op === "ir") {
      json = mod.ir_wire(msg.source, msg.path, JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}));
    } else if (op === "tracks") {
      json = mod.channel_tracks(msg.source, msg.path, JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}),
        msg.samples || 0);
    } else if (op === "review") {
      json = mod.review_module(msg.source, msg.path, JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}), msg.tier || "standard",
        (rows) => self.postMessage({ id, rows: JSON.parse(rows) }));
    } else if (op === "review_options") {
      json = mod.review_options(msg.source, msg.path, JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}), msg.tier || "standard", msg.at || 0);
    } else if (op === "pick_preview") {
      // the program that shows one option of a pick; an unknown name throws
      json = JSON.stringify({
        source: mod.pick_preview_source(msg.source, msg.path, msg.param, msg.option) });
    } else if (op === "outline") {
      // Parse-only, so it takes the source alone: the reference handler
      // (`service.py::_outline`) ignores the `path` the IDE used to send.
      json = mod.outline(msg.source);
    } else if (op === "instance_records") {
      // AF-14's opt-in overlay (rust/aitna-wasm/src/lib.rs::instance_records).
      // A SEPARATE recompile from "ir" — the panel asks for it lazily on
      // selection, never on the keystroke compile loop.
      json = mod.instance_records(msg.source, msg.path, JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}));
    } else if (op === "probe") {
      // A malformed edit returns `{probe:null}`, not a worker failure.
      json = mod.probe(msg.source, msg.line, msg.col);
    } else if (op === "rewrite") {
      json = mod.rewrite(msg.source, msg.rewriteOp, JSON.stringify(msg.body || {}));
    } else if (op === "edit") {
      json = mod.edit(msg.source, msg.editOp, JSON.stringify(msg.body || {}), msg.path || "",
        JSON.stringify(msg.overlays || {}));
    } else if (op === "synthesize") {
      json = mod.synthesize(msg.source, msg.path, msg.part, JSON.stringify(msg.point),
        JSON.stringify(msg.normal || null), msg.shape || "", JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}));
    } else if (op === "clip_keys") {
      const count = mod.clip_keys(msg.duration, msg.grid, JSON.stringify(msg.keys));
      self.postMessage({ id, ok: true, value: { count } });
      return;
    } else if (op === "version") {
      self.postMessage({ id, ok: true, value: { version: mod.version(),
        realize_arity: mod.realize_glb_with_overlays.length,
        session: typeof mod.BuildSession?.prototype?.realize_rest === "function",
        three: typeof mod.BuildSession?.prototype?.realize_three === "function" } });
      return;
    } else {
      self.postMessage({ id, ok: false, error: `unknown op ${op}` });
      return;
    }
    const value = JSON.parse(json);
    // A compile refusal is an ENVELOPE, not an exception (the core never
    // throws for one). Hand it back as a failure so one call site handles both.
    if (value && typeof value.error === "string") {
      self.postMessage({ id, ok: false, error: value.error });
      return;
    }
    self.postMessage({ id, ok: true, value });
  } catch (e) {
    const text = (e && e.message) || String(e);
    // A trap stops the module in the middle of a call: its stack pointer and its borrows
    // stay as they were, so each later call can fail. The IDE starts a new worker.
    const dead = e instanceof RangeError || e instanceof WebAssembly.RuntimeError;
    const error = dead ? `the compiler stopped and starts again (${text})` : text;
    console.warn(`aitna core worker: ${op} failed:`, error);
    self.postMessage({ id, ok: false, error, dead });
  }
};
