// Web Worker: the whole Aitna core, off the main thread.
//
// The IDE runs TWO instances of this file (see `main.js`):
//
//   * the COMPILE worker — `check`, `ir`, `tracks`. Every keystroke lands here,
//     so it must never wait behind anything.
//   * the BUILD worker — `realize`. One build can run for seconds on a heavy
//     sweep or boolean asset, and a wasm module is single-threaded, so a build
//     sharing the compile worker would stall diagnostics for its whole run.
//
// One module worker per (re)spawn, `type: "module"` so it can `import` the
// wasm-bindgen ES-module bundle (rust/aitna-wasm/build-wasm.sh → ide/src/wasm/).
// Lazily inited on the FIRST message, not at construction — spawning a worker
// is cheap; fetching the multi-MB `.wasm` is not, and stays deferred until work
// actually arrives.
//
// Message in:  { id, op, … }
//   op "realize"  { source, path, params, overlays, target }
//   op "check"    { source, path, overlays, styles }
//   op "ir"       { source, path, params, overlays }
//   op "tracks"   { source, path, overlays, samples }
//   op "probe"    { source, line, col }
//   op "rewrite"  { source, rewriteOp, body }
//   op "edit"     { source, editOp, body, path, overlays }
//   op "synthesize" { source, path, part, point, normal, shape, params, overlays }
//   op "outline"  { source }
//   op "instance_records" { source, path, params, overlays }
//   op "version"  {}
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
//   realize: { id, ok: true, buf: ArrayBuffer /* transferred */, review, timings }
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

function ensureInit() {
  if (wasmMod) return Promise.resolve(wasmMod);
  if (!initPromise) {
    initPromise = import("./wasm/aitna_wasm.js").then(async (mod) => {
      await mod.default(); // fetches aitna_wasm_bg.wasm relative to this worker module
      wasmMod = mod;
      return mod;
    });
  }
  return initPromise;
}

function realize(mod, { source, path, params, overlays, target }) {
  const out = mod.realize_glb_with_overlays(
    source,
    path,
    JSON.stringify(params || {}),
    JSON.stringify(overlays || {}),
    undefined,             // clips_json — the IDE builds the whole-asset loop
    target || "generic",
  );
  const review = JSON.parse(out.review());
  const glb = out.glb();
  // An older bundle has no `timings` accessor; the record is then absent.
  let timings = null;
  if (typeof out.timings === "function") {
    try { timings = JSON.parse(out.timings()); } catch { timings = null; }
  }
  out.free();
  if (review.error || !glb.length) {
    return { ok: false, error: review.error || "the realizer produced no mesh" };
  }
  const advisories = review.parts.filter((p) => p.error).map((p) => ({
    code: "B-SKIP", msg: p.error, parts: [p.name],
  }));
  // The realizer's OWN advisories — the `W-ANIM-*` set (`aitna-wasm/src/realize.rs`)
  // that says which declared channels the exported clip does not carry. This
  // worker rebuilt the envelope from the per-part errors alone and dropped
  // them, so the IDE could not tell a visitor that a design animates on screen
  // and is silent in the file. Two shapes meet here: a part error uses `msg` +
  // `parts`, the realizer uses `message` + `channel`. Normalize to `msg` (the
  // key `main.js` reads) and keep `channel`, which only the realizer sets.
  for (const a of review.advisories || []) {
    advisories.push({
      code: a.code,
      msg: a.message || a.msg || "",
      parts: Array.isArray(a.parts) ? a.parts : [],
      channel: a.channel || "",
    });
  }
  return {
    ok: true,
    buf: glb.buffer,
    timings,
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
      parts: review.parts.length,
      advisories,
      target: review.target || null,
      animation: review.animation || null,
    },
    transfer: [glb.buffer],
  };
}

self.onmessage = async (ev) => {
  const msg = ev.data || {};
  const { id, op } = msg;
  try {
    const mod = await ensureInit();
    if (op === "realize") {
      const r = realize(mod, msg);
      const { transfer, ...body } = r;
      self.postMessage({ id, ...body }, transfer || []);
      return;
    }
    let json;
    if (op === "check") {
      json = mod.check_module(msg.source, msg.path, JSON.stringify(msg.overlays || {}),
        msg.styles || "");
    } else if (op === "ir") {
      json = mod.ir_wire(msg.source, msg.path, JSON.stringify(msg.params || {}),
        JSON.stringify(msg.overlays || {}));
    } else if (op === "tracks") {
      json = mod.channel_tracks(msg.source, msg.path, JSON.stringify(msg.overlays || {}),
        msg.samples || 0);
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
    } else if (op === "version") {
      self.postMessage({ id, ok: true, value: { version: mod.version(),
        realize_arity: mod.realize_glb_with_overlays.length } });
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
    const error = (e && e.message) || String(e);
    console.warn(`aitna core worker: ${op} failed:`, error);
    self.postMessage({ id, ok: false, error });
  }
};
