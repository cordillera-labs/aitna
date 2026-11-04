# Part F — the staged preview: design review (2026-08-18, read-only)

Findings ranked by severity. Each is (plan claim / code / what an
implementer gets wrong / one-line fix). Slice 1 was IMPLEMENTED from
this review on 2026-08-18 — see the plan section's status line.

### F1 — "byte-for-byte what a consumer engine receives" is true only for a three.js-shaped consumer (CRITICAL)

- Plan (2026-08-14-agent-connected-ide.md, Part F): "the REAL export
  bytes — `realize_glb` for the selected consumer profile … byte-for-byte
  what a consumer engine receives."
- Code: `rust/aitna-core/src/profile.rs:92-99` — the `three` row is
  `animation_pointer: false` ("three.js core GLTFLoader has NO pointer
  support"); zero `KHR_animation_pointer` hits in three ^0.169.0's
  GLTFLoader. `babylon`/`unity` rows are `animation_pointer: true` and
  `rust/aitna-wasm/src/realize.rs:426-437` bakes MaterialClip pointer
  channels for them.
- Wrong: select `babylon`, stage the bytes, three.js silently drops the
  pointer tracks — a fidelity claim structurally false for 4 of 7 profiles.
- Fix: pin the staged view to the `three` profile and say so in the UI.

### F2 — the staged scene is glTF Y-up; every camera/ground constant in the IDE is Z-up (CRITICAL, unnamed blocker)

- Code: the exporter writes Y-up vertex data AND node translations
  (`realize.rs:877` `yup(v) = (x, z, -y)`, node TRS at `:992-993`). The
  work view undoes it per-geometry (`main.js` `yupToZup`) because it
  re-roots meshes flat and owns matrices. Part F must KEEP the hierarchy
  (AnimationMixer drives nodes) → must stay Y-up internally. The camera
  (`camera.up.set(0,0,1)`), grid, controls target, and `fitCamera` offset
  are all Z-up.
- Wrong: reuse the work camera → the model lies on its side; "fix" by
  rotating geometry → node clips stop composing.
- Fix: wrap `gltf.scene` in a root Group rotated by `yupToZup`; the Z-up
  constants transfer unchanged and node-local clips stay intact.

### F3 — the GLB's own clips are a measured SUBSET of the live view (MAJOR)

- Code: `anim.rs:21,816,834` — a `geom` channel reaches no node and is
  not sampled and does not stretch the loop; `material` channels reach a
  node only under a pointer profile (never under the default `generic`).
  Travel joints DO export (`node_local_trs`/`rest_node_trs`).
- Measured (`aitna anim --json`, 307 corpus files): 100 animate; 20 have
  NO node clip at all; 4 partial. Of 8 bundled IDE examples: gyro_gimbal
  (material-only), iris_hatch (geom), spectrum_ring (geom) export
  NOTHING; gear_spinner_beacon exports joints but not its beam material
  channel. 3 of 5 animated bundled examples fully static in staged mode.
- The core names the gap (`W-ANIM-GEOM`/`W-ANIM-MATERIAL`,
  `realize.rs:508-524`; `review.animation` at `:476-479`) but
  `core-worker.js:75-85` DISCARDS review.advisories and never forwards
  review.animation; also the wasm writes `message` where applyReview
  reads `a.msg`.
- Fix: forward review.animation + W-ANIM-* through the worker; show
  "N channels are not in the exported clip" in staged mode.

### F4 — turntables do not exist, and the current GIF path cannot produce one (MAJOR)

- `gifBytes` varies channel PHASE only; camera never moves; button
  disabled when `channels.size == 0` — exactly the static assets a
  turntable is for (207 of 307 corpus files have no channel).
- Adjacent shipped defect: `gifBytes` is synchronous; a geom channel only
  moves via the async recompile path, never triggered by
  `renderCaptureFrame` — today's GIF of spectrum_ring/iris_hatch is 24
  identical frames with a success pill. (Filed in TECH_DEBT; FIXED in
  slice 1 by awaiting per-frame recompile, measured 24-333 ms/frame.)
- Size: the LZW writer emits ~1.13 B/px (no dictionary matching); a
  480x270 24-frame turntable ≈ 3.5 MB. "Presentation-quality turntable"
  needs a compressing writer (or WebM) before it is honest.
- Fix: the turntable is its OWN deferred capture item — an orbit about
  the target, gated on a model being present.

### F5 — no supersampled render target exists anywhere (MAJOR)

- Zero hits for WebGLRenderTarget/setRenderTarget in ide/src. Capture
  size = pane size x devicePixelRatio (≤2); GIF long edge capped at 480.
- Fix: capture renders at an explicitly sized target (named constant,
  DPR-independent); parameterize renderCaptureFrame/gifBytes over
  (renderer, scene, camera).

### F6 — the staged framing is only half deterministic (MODERATE)

- `fitCamera` IS deterministic (center + (0.9,-1.1,0.65)·diag) but runs
  once; the user's orbit then owns the camera; share links override it;
  pixel size rides DPR.
- Also: a travel part differs from the work view by ~8e-4 at rest BY
  DESIGN (the two travel-rest laws, RESEARCH:2210-2227) — a
  live-vs-artifact view shows it and it is not a bug.
- Fix: the gallery path calls fitCamera immediately before capture at a
  fixed pixel size; the travel-rest note goes in the plan.

### F7 — one renderer or two? The design does not say, and both answers cost (MODERATE)

- Renderer/scene/camera are module globals; shadowMap off; toneMapping
  unset. A second WebGLRenderer doubles VRAM on the ≤700px layout
  (PMREM cubemap + shadow map + duplicate materials). A mode switch
  makes toneMapping/shadowMap saved-restored state and recompiles
  material programs per toggle.
- Fix (chosen): one renderer, one canvas; staged mode swaps scene+camera
  and saves/restores renderer state; work scene stays resident; staged
  scene disposed on exit; key light's shadow camera fitted to the bbox.

### F8 — alpha is a context-creation parameter, not a later toggle (MODERATE)

- `new THREE.WebGLRenderer({canvas, antialias:true})` — alpha defaults
  false; transparent marketing PNGs need it at context creation.
- Theme is a non-issue: no light theme exists; background is hardcoded.
- Fix: DECIDE now (alpha:true from the start, or alpha export explicitly
  out of scope for launch). OPEN — Alex's call, parked in the plan.

### F9 — two stale premises (MINOR, but changes the scope)

- The profile selector already SHIPPED (2026-08-06: profile.rs,
  #target-select); and `wasmRealize` already realizes the work view at
  `exportTarget` and loads it through GLTFLoader — the export round-trip
  property already holds in the shipped work view. Part F's genuinely
  new content is (a) staging and (b) clip replay; only (b) exercises
  anything new, and (b) covers 76% of animated assets (F3).

### F10 — no status, no breakdown, no acceptance test; contradicts the parity definition (MINOR)

- "Full parity" = rows 1, 3, 4 — Part F is NOT launch-gating, yet calls
  itself "the gallery/launch render path". The launch gallery can ship
  on the simple-shaded capture if needed.
- Fix: status line + __ideTest hook (captureStagedScreenshotBytesTest),
  added in slice 1.

## Verdict

Implementable after the fixes — no redesign. Two seeded doubts killed by
measurement: the profile selector exists; travel joints DO export; no
theme conflict. Unfixed, the section yields a sideways model (F2), a
false fidelity badge (F1), and an un-keepable turntable promise (F4).

## Slice scope

SLICE 1 (SHIPPED 2026-08-18): staging (one renderer, saved/restored
state, bbox-fitted shadow), the Y-up wrap, clip replay pinned to
`three` with the profile named, the coverage note through core-worker,
sized DPR-independent capture with parameterized paths, the geom-GIF
await fix, the __ideTest hooks.

DEFERRED, each with its reason: turntable orbit capture (needs a
compressing writer before "presentation-quality" is honest); alpha
(decide the context flag — OPEN); pointer-profile replay (three.js
cannot read the channels); geometry-channel motion in staged mode
(needs re-realize + GLB reload per frame — work-view-only capability).
