# Aitna IDE (v0)

Web editor + live renderer for Aitna assets. Edit `.aitna` source with syntax
highlighting and live diagnostics; the model renders in a three.js viewport
with orbit controls; params, animation channels, and every joint DOF are
interactive controls.

**The page is STATIC.** The compile loop — check, IR, animation tables, mesh
build — runs in the browser over the `aitna-wasm` bundle. Designs live in
browser storage. Eight examples and the two reference documents ship inside the
bundle. Export writes `.aitna` and `.glb` straight from the browser, and a
design travels between browsers as a link. Serve `ide/dist` from any file
server and the editor works with no server process at all.

The Python service is OPTIONAL. Direct modelling, checker-gated structured
edits, and face paint run through Rust/WASM, so all authoring works on a static
page with no Blender dependency.

## Build

**Two steps, in this order.**

```bash
rust/aitna-wasm/build-wasm.sh               # → ide/src/wasm (FIRST)
cd ide && npm ci && npm run build           # → ide/dist
```

`ide/src/wasm/` is generated and gitignored, so a fresh checkout has no copy
until you build one. A STALE copy used to fail silently: the JS glue drops any
argument the older `.wasm` does not declare, so a parameter added on the Rust
side simply did nothing in the page. That is how the export target selector went
inert — the local glue took four arguments where the Rust took six, and every
browser-built GLB was `generic` whatever the user picked.

Two checks now make that impossible to miss:

- `npm run wasm-smoke` asserts `version()` and
  `realize_glb_with_overlays.length === 6` BEFORE any other check.
- The IDE itself reads both at start-up and writes `stale wasm bundle` into the
  build pill, with the rebuild command, on a mismatch.

`wasm-opt` is skipped when the local binaryen is older than 116 (v108 drops the
growable externref table wasm-bindgen emits, and the module then dies at init).
The unoptimized binary is correct and stays inside the brotli budget; a machine
with binaryen ≥ 116 produces a smaller one.

## Serve

```bash
# Static, no service — the deployment target.
python3 -m http.server --directory ide/dist --bind 0.0.0.0 8080

# With the service, which adds Blender-backed face-paint synthesis.
python3 -m aitna.service --port 5177 --ui ide/dist

# UI development with hot reload (proxies /api to a service on 5177).
cd ide && npm run dev        # http://127.0.0.1:5199
```

No COOP/COEP headers are needed: the wasm module is single-threaded and does not
import a shared memory, so every ordinary static host serves it. Serve `.wasm`
as `application/wasm` (Python 3.12's `mimetypes` already does) and turn brotli
on — it takes the binary from about 4.0 MB to about 890 kB.

A page served over plain HTTP from another machine is not a SECURE CONTEXT.
`localStorage` works there; `showSaveFilePicker`/`showDirectoryPicker` do not.
Use `localhost`, or serve the LAN over HTTPS, to exercise those.

### Deploy requirements: cache headers

`npm run build` content-hashes every asset under `dist/assets/` (wasm,
workers, docs, examples), so those are IMMUTABLE — serve them with a
long-lived, `immutable` cache header. Two files are NOT hashed and need
different treatment from the static host:

- **`dist/index.html`** — serve `no-cache` (etag revalidation), never a long
  max-age. It is the one entry point a stale cache can silently pin.
- **`dist/version.json`** — serve `no-cache` too. The running page fetches it
  with `cache: "no-store"` on window focus and compares its build id
  (the git commit of HEAD at build time) against its own baked-in id; a
  mismatch shows a dismissible "a new version is available" banner with a
  reload button. A cached `version.json` defeats that check silently, with
  no error to notice.

There is no service worker and no polling loop — see
`agent-plans/2026-08-08-static-serverless-ide.md` §8 for the full design.

## Tests

```bash
npm test              # unit checks + build + isolated browser regressions
npm run test:unit     # pose-engine conformance + the share-link round trip
npm run test:regression # build, then run the production browser suite
npm run test:browser  # browser suite only, against the existing dist/
npm run wasm-smoke    # the bundle: staleness gate, compile loop, realize vs CLI
npm run records-smoke  # the AF-14 instance-records export + the path-law match
npm run static-smoke  # the whole loop against a static server with NO service —
                       # export .aitna/.glb, a share link opened in a fresh page,
                       # the docs panel — all with nothing running
npm run visual         # desktop + phone screenshots for manual layout review
npm run smoke         # the service path: direct modelling, cross-file rewrites
npm run check-examples  # the bundled examples match the corpus
npm run check-docs      # the bundled reference docs match spec/
```

`npm run wasm-smoke` needs `cargo build --release -p aitna-cli`; the browser
regressions and the two smokes need chromium (`CHROMIUM_PATH`, default
`/snap/bin/chromium`). The regression suite uses Node's test runner for named,
isolated cases and a shared plain-static-server fixture—no Python Aitna service.
`npm run visual` writes ignored PNG evidence to `test/artifacts/visual/`; run it
after `npm run build` and inspect the phone captures before changing responsive UI.

## Workspace (loading and saving designs)

Designs live in **this browser's storage**, behind the five-function seam in
`src/workspace.js` (`list`, `read`, `write`, `remove`, `lastFile`). Every
function is `async`, so moving the store to IndexedDB later changes that one
file. The file dropdown lists your designs above the read-only examples.

- **Autosave** writes the buffer on the compile debounce, on
  `visibilitychange`, and on `beforeunload`. A failed write (a full store) is
  stated in the check pill — never silent.
- **`Ctrl-S` exports.** Autosave already persisted the design, so the button
  downloads a `.aitna` file. That file is the only DURABLE copy.
- **Examples are copy-on-write.** An example opens read-only; the first edit
  forks it into the workspace under its own name, suffixing on a collision
  (`hexapod-2.aitna`). The pristine example always survives.
- **A shared link is ALSO copy-on-write, with one difference.** It opens as a
  transient buffer (see "Share by URL" below); an example auto-forks on its
  first edit, but a shared design does not — it forks only when you click
  "save a copy", so a stray keystroke on a stranger's link never lands
  silently in your workspace.
- **Reopen** lands on the design you last edited; a first visit opens the first
  example. Opening an example or a shared link never changes what "last
  edited" means.
- **Clearing site data deletes every design.** There is no server copy, by
  direction. The notice beside the file list says so.
- **Two tabs on one design race**, because `localStorage` has no transactions.
  The IDE warns on another tab's write; it never silently reloads over yours.

## Export

`export glb` builds the current design through the SAME browser realizer the
viewport uses, at the profile `#target-select` holds, and downloads the bytes.
It refuses — never a stale or partial file — while a build is running, while
the checker has an error, or before the first compile finishes; the refusal
states which. The file name always comes from the design's own name, for both
`.aitna` (`Ctrl-S` / the export button) and `.glb`.

## Share by URL

`share` computes a link that carries the whole design: source, camera pose,
geometry params, the target consumer profile, and each animation channel's
play state and phase. The payload lives entirely after the `#` — a fragment is
never sent to any server, so a static host and every access log in front of it
never see a shared design's source. It is deflate-compressed and base64url-
encoded, versioned (`#a1.…`), and capped at 8,000 characters; over the cap the
IDE refuses and points at file export instead of ever emitting a truncated
link. A posed rig's joint DOFs travel only when you check "share this pose" in
the share dialog — an ordinary share carries the rest position.

Opening a link never touches your own work: it loads as a transient, read-only
buffer (see "Workspace" above) and the FIRST build of a just-opened link gets a
tighter timeout than your own designs do, because it is source from someone
you may not know — see `src/main.js`'s `SHARE_BUILD_TIMEOUT_MS` comment for the
reasoning. `src/share.js` holds the encode/decode logic and runs unchanged
under plain node, which is what `test/share-roundtrip.mjs` exercises directly.

## Bundled examples

Eight assets ship inside the bundle, inlined at build time
(`import.meta.glob(..., { query: "?raw", eager: true })`), so an example cannot
404, cannot race the first paint, and works from a `file://` URL.

**The set lives in ONE place: the `EXAMPLES` table in
`ide/tools/sync-examples.mjs`.** That script copies the sources into
`ide/src/examples/` and generates the caption manifest beside them, the way
`grammar_freeze/gen_conformance.py` keeps the Rust corpus. Change the table and
re-run `npm run sync-examples`; nothing else needs an edit. `npm run
check-examples` fails when a copy has drifted from the corpus.

The set is PROVISIONAL — plan Q4 in
`agent-plans/2026-08-08-static-serverless-ide.md` is unruled.

## Experimental direct Three.js target

The work viewport uses the GLB-backed renderer by default. To switch to the
experimental **direct Three.js** backend, open **Settings → Viewport renderer**
and select **Direct Three.js (experimental)**. The choice persists in this
browser and can be changed at any time without reloading or editing the URL.
On mobile, open **Menu → Viewport renderer**. The legacy `?direct-three` URL
parameter remains a default only if no saved renderer preference exists.
The direct backend requires a current Rust/Wasm bundle with
`BuildSession.realize_three`:

1. Compile/check using the normal browser Wasm session.
2. Realize the same Rust meshes as the GLB exporter.
3. Transfer native Z-up positions/indices and a versioned part/material manifest
   to Three.js; bypass GLB assembly and `GLTFLoader.parse`.
4. Keep the existing pose, selection and camera controls.

Direct Three.js now accepts baked procedural/image material channels where the
existing GLB material rasterizer can lower them, including surface atlases,
per-corner UVs, generated/chart projections, packed metallic/roughness,
normal maps and emissive maps. The images are decoded and uploaded through
Three.js without GLB serialization. **Still experimental:** transmission and
unrepresentable material expressions are refused, full-scene snapshot replacement
is still used instead of incremental GPU patches, and WebGPU compute is not yet
enabled. Use the
default viewport for those assets. GLB export, its consumer-profile setting
(including `--target three`), Blender output and the staged actual-GLB preview
remain unchanged. CI runs `ide/test/unit/direct-three-target.test.mjs`; the
Rust native snapshot test covers coordinates, buffer offsets and refusal.

## How the loop works

- **Edit** → debounced wasm `check_module` → lint markers (full checker
  diagnostics, the same envelope `/api/check` returns).
- Valid → wasm `ir_wire` → canonical asset IR (the `aitna/ir.py` wire format)
  rebuilds the controls and pose data, plus a **geometry hash**.
- Hash changed → wasm `realize_glb_with_overlays` rebuilds the meshes in the
  browser. Hash unchanged (param defaults, `animate` lines, joint exprs,
  comments) → **nothing rebuilds** — E-ANIM guarantees animated params never
  change meshes, so posing is entirely client-side.
- With a service present, a build the wasm realizer refuses falls back to
  `/api/glb` (the warm Blender worker). With no service it does not: the
  refusal is stated in the build pill instead.

Two Web Workers run the same `src/core-worker.js`: a COMPILE worker for
check/IR/tracks, and a BUILD worker for realize. They are separate because a
wasm module is single-threaded — a seconds-long build sharing the compile worker
would stall diagnostics for its whole run.
- **Direct modelling**: the right-edge tool rail switches interaction modes —
  select (Q), move (W), rotate (E), scale (R); H toggles the anchor/mount
  handles, Esc deselects. Clicking geometry selects it (amber bbox + props
  panel + source-span highlight in the editor); dragging the gizmo commits a
  span-exact rewrite of the authored literal (`aitna/rewrite.py`) and the
  model rebuilds. Rotate/scale grey out when the selection can't take them.
  The Rust/WASM rewriter is span-exact and works with no service.
- **Learnable-Programming affordances** (worrydream.com/LearnableProgramming):
  hovering a numeric literal in the code probes its role (`/api/probe`: call
  head, arg slot, vector component, owning statement) and draws an in-scene
  dimension line / offset arrow on the affected part — instanced parts light
  up ALL their stamps. Press-and-drag horizontally on any number to scrub it
  (step = the literal's own decimal precision, Shift = 10x finer); the source
  updates live and the model follows through the normal compile loop.
  The Rust probe is parse-only, so it works with no service. Scrubbing is a
  plain text edit through the normal compile loop.
- **Structure tree**: the left pane's bottom bar toggles source and tree views
  independently (either or both, VS-Code style). The tree is the AUTHORED
  structure (the `outline` wasm export, parse-only, so it needs no service):
  one node per source construct — a
  mirrored assembly is one `mirror ×2` node nesting its sub-shape once, never
  per-stamp copies. Clicking a node selects the first stamp in the scene and
  jumps/highlights the authored statement; scene selection highlights back.
- **Posing** runs in `src/pose.mjs` — the JS port of `aitna/rigmath.py`,
  conformance-tested against `aitna/golden/rigmath_golden.json`
  (`npm test`). Coupled drivers (a param feeding joint DOF expressions)
  interpolate the DOF tables the wasm `channel_tracks` export bakes — the port
  of `service.py::channel_tracks`, graded against it by
  `rust/aitna-core/tests/ide_envelope_equiv.rs`.
- Geometry is loaded ONCE per hash as a rest GLB; the client re-roots each
  part mesh (vertex data is dof-0 world-baked, rotated back from the
  exporter's Y-up) and drives per-part world matrices every frame.

## Layout

- `src/main.js` — app: editor (CodeMirror 6), viewport (three), controls.
- `src/core-worker.js` — the wasm boundary, in a Web Worker. Two instances: the
  compile worker and the build worker.
- `src/workspace.js` — the browser-storage seam for designs.
- `src/share.js` — share-by-URL encode/decode (deflate-raw + base64url); plain
  JS over Web Streams, so it runs unchanged under node
  (`test/share-roundtrip.mjs`) as well as in the browser.
- `src/examples/` — the bundled showcase, copied by `tools/sync-examples.mjs`.
- `src/docs/` — the two bundled reference documents, copied by
  `tools/sync-docs.mjs`, lazy-loaded per tab (`import.meta.glob`, not eager).
- `src/pose.mjs` — pose engine (rigmath port; keep in lockstep, run `npm test`).
- `src/lang.js` — Aitna CodeMirror language (keep word sets in sync with
  `aitna/vocab.py` / the cheatsheet).
- `test/pose-conformance.mjs` — golden-vector conformance (node, no browser).
- `test/share-roundtrip.mjs` — share-link round trip + measured character
  counts (node, no browser).
- `test/browser/` — focused production-browser regressions with isolated
  storage/pages and shared server/browser fixtures. Add a case here whenever a
  user-visible bug is fixed; assertions should express the broken invariant,
  not screenshot pixels.
- `test/static-smoke.mjs` — the no-service milestone, driven headlessly:
  compile/build/pose/save, export `.aitna`/`.glb`, a share link opened in a
  fresh page, the docs panel.
- `test/visual-smoke.mjs` — desktop and phone screenshot harness; its ignored
  PNGs make responsive-layout iteration inspectable without brittle pixel goldens.
- Service endpoints (the optional half): see the `aitna/service.py` docstring.

## Not yet

Outstanding IDE work (chat agent backend, imported sub-shapes in the tree,
motion-path ghosts, param-hover values, the rotate-commit pivot caveat) is
tracked privately, not in this repo. Deliberate v0 cuts still standing:

- Material-channel animation preview (`flow`/emission pulses) — the game
  drives those procedurally; the IDE shows static materials.
- Incremental compile: every edit recompiles the whole shape today (fast
  enough for current assets); a future backend IR could support compiling
  just the changed sub-tree.
- `showSaveFilePicker` (Chromium's native save dialog, overwriting the file a
  design came from) is not wired for either export format — both download as
  a plain anchor click, which works everywhere. It is a pure upgrade, not a
  gap in what export can do.
