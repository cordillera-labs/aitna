// Web Worker: realizes an Aitna buffer to a GLB off the main thread, so a
// seconds-long build (a heavy sweep/boolean corpus asset) never freezes the
// editor. One module worker per (re)spawn, `type: "module"` so it can `import`
// the same wasm-bindgen ES-module bundle the old main-thread path used
// (rust/aitna-wasm/build-wasm.sh → ide/src/wasm/). Lazily inited on the FIRST
// message (not at worker construction) — spawning the worker is cheap;
// fetching the multi-MB `.wasm` is not, and stays deferred until a build is
// actually attempted.
//
// Message in:  { id, source, path, params, overlays, target }
//   `overlays` is `{ "<path>": "<source>", … }` — the IDE's existing DIRTY
//   buffer map (see `getOverlays()` in main.js), passed straight through to
//   `realize_glb_with_overlays` so an `import`ed sibling that is itself an
//   unsaved edit resolves from memory.
//
//   `target` is the TARGET CONSUMER PROFILE word (`aitna_core::profile`) —
//   omitted or empty means `generic`, the core-glTF floor, which is what every
//   caller written before the profile existed gets.
//
//   A sibling with no unsaved edit is not
//   in the map — wasm has no filesystem to fall back to, so that import fails
//   to resolve and the compile reports a top-level error, same as any other
//   compile-reject: the caller reads that as "server must build" and retries
//   over `/api/glb`, where the server's disk-backed resolver serves it.
//
// Message out (always exactly one reply per request `id`):
//   { id, ok: true,  buf: ArrayBuffer /* transferred */, review }
//   { id, ok: false }                                    — server must build
//
// Never throws back across the boundary: every failure — module load,
// malformed JSON, a wasm panic — is caught and answered as `ok: false`.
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

self.onmessage = async (ev) => {
  const { id, source, path, params, overlays, target } = ev.data || {};
  try {
    const mod = await ensureInit();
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
    out.free();
    if (review.error || !glb.length) {
      self.postMessage({ id, ok: false });
      return;
    }
    const advisories = review.parts.filter((p) => p.error).map((p) => ({
      code: "B-SKIP", msg: p.error, parts: [p.name],
    }));
    // transfer the underlying buffer — zero-copy across the worker boundary.
    self.postMessage(
      { id, ok: true, buf: glb.buffer, review: { parts: review.parts.length, advisories } },
      [glb.buffer],
    );
  } catch (e) {
    console.warn("wasm realize worker: build failed — server must build:", e);
    self.postMessage({ id, ok: false });
  }
};
