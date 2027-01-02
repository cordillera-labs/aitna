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
// The page loads the multi-MB `.wasm` one time and gives it to each worker.
//
// Message in:  { id, op, … }
//   op "init"     { module } — the compiled module (`shared-module.js`). The other
//                 messages wait for it. It has no reply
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
//   The BUILD SESSION ops (the build worker; see `../shared/session-worker.js`):
//   op "supersede"       { gen }   — a newer build started; drop older ones
//   op "session_open"    { gen, source, path, params, overlays, clip } — compile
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
//   op "session_link"    { gen, shaders } — `{ link, refused }` after the last step,
//                        or `{ again: true }`: take the steps again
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
import { realizeReply, serve } from "../shared/session-worker.js";

// The page gives the compiled module. The policy of this worker lets it load nothing but scripts of the bundle.
const given = new Promise((resolve) => {
  self.addEventListener("message", ({ data }) => { if (data?.op === "init") resolve(data.module); });
});

async function load() {
  const [mod, compiled] = await Promise.all([import("./wasm/aitna_wasm.js"), given]);
  if (!compiled) throw new Error("the compiler did not load");
  await mod.default({ module_or_path: compiled });
  return mod;
}

function realize(mod, { source, path, params, overlays, target, keys, sizes, geometry, textures, merge }) {
  const out = mod.realize_glb_with_overlays(
    source,
    path,
    JSON.stringify(params || {}),
    JSON.stringify(overlays || {}),
    undefined,             // clips_json — the IDE builds the whole-asset loop
    target || "generic",
    keys ? JSON.stringify(keys) : undefined,
    sizes && JSON.stringify(sizes), // {size, sizes: {walnut: 2048}, max}; none is automatic
    geometry,              // the detail of the mesh: "low", "standard" or "high"; none is "standard"
    textures,              // the detail of the textures, in the same words
    merge,                 // the draws: "parts", "all" or "none"; undefined adds no merge to the review
  );
  return realizeReply(out);
}

// The ops of the editor alone. The build session and the pieces are in `shared/session-worker.js`.
function editorOp(mod, msg) {
  const { id, op } = msg;
  if (op === "realize") return realize(mod, msg);
  let json;
  if (op === "check") {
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
    return { ok: true, value: { count } };
  } else if (op === "version") {
    return { ok: true, value: { version: mod.version(),
      realize_arity: mod.realize_glb_with_overlays.length,
      session: typeof mod.BuildSession?.prototype?.realize_rest === "function",
      three: typeof mod.BuildSession?.prototype?.realize_three === "function" } };
  } else return null;
  return { json };
}

serve(load, editorOp);
