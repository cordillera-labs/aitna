# Direct Three.js realization target — live browser scenes without the GLB round-trip

**Date:** 2026-11-10  
**Status:** Phases 0 to 2 are BUILT, and the direct viewport is the default (RULED 2026-12-29; §9 says what differs from the plan). The instant sliders of materials and motions are BUILT (§10), and a pick of a colour or of a number is one of them (§10.6). Phases 3 and 4 are not built and UNRATIFIED.  
**Scope:** Add a first-class `three` realization target alongside `bpy` and configurable `glb` export, initially for the static browser IDE. Preserve the Typed IR contract, existing GLB exporter, and Blender backend.  
**Retirement:** Ratify actual choices in `DECISIONS.md`; park deliberate omissions in `DEFERRED.md`; move this plan to `agent-plans/completed/` after the accepted phases ship.

## 0. Objective and user experience

The browser link is the product. A person opens an Aitna design in a browser and immediately edits, poses, and explores it together with AI agents, without waiting for an asset export or shader recompilation cycle. Independent human and agent branches should eventually render simultaneously and share unchanged GPU resources. Native execution can be a higher-capability route later, but must not become a prerequisite for working in the browser.

The first enabling step is smaller and measurable: **make Three.js a real-time realization target of Aitna's typed IR, not a consumer of a freshly serialized GLB on every geometry change**.

Aitna still supports three different consumers of the same denotation:

| Target | Purpose | Output and execution |
| --- | --- | --- |
| `bpy` | Blender authoring, offline rendering, interchange and reference parity | Blender Python objects / scene operations via the existing Python backend |
| `glb` | Portable, self-contained export to downstream consumers | GLB bytes; consumer capabilities selected by the **existing** export profile and independent quality knobs |
| `three` | Interactive browser modeling / preview / GPU computation | Versioned live-scene snapshots and deltas consumed by a persistent Three.js scene adapter; no GLB intermediary |

**Naming rule:** `three` as a *realization target* is NOT `--target three` for `aitna export glb`. The latter already means a **GLB consumer profile** in `rust/aitna-core/src/profile.rs`. Do not overload, silently rename, or remove that option. When adding a general target selector, represent format/backend and GLB consumer profile as separate dimensions; keep CLI/API compatibility and decide the exact public spelling in a separate review.

The direct target is not another source language, a GLB replacement for exports, a second geometry semantics implementation, or a promise that arbitrary Aitna field algebra already runs on WebGPU.

## 1. Current implementation audit (main, 2026-11-10)

Verified entry points:

- `DECISIONS.md`, Architecture: typed IR is the backend-neutral denotational contract; backends are mechanical lowerings. Preserve this invariant.
- `ide/src/main.js`: `THREE.WebGLRenderer` and `GLTFLoader`; `showModel()` calls `loader.parse(buf,...)`, re-roots GLB meshes, converts their Y-up positions back to Aitna Z-up, removes and disposes the old group. This creates churn even when many parts are unchanged. A separate staged preview deliberately reopens **actual exported GLB bytes** to validate consumer fidelity; preserve it.
- `ide/src/core-worker.js`: dedicated compile/build workers, generation cancellation, a `BuildSession`, progressive `mesh` / `preview` / `full` stages. The interactive geometry path currently returns GLB bytes.
- `rust/aitna-wasm/src/realize/session.rs`: `BuildSession` already holds parsed program, compiled `AssetIR`, `Realized` parts, animation and staged bakes. This is the best initial **reuse point**, not a reason to add another realization engine.
- `rust/aitna-wasm/src/realize.rs`: `realize_parts()` evaluates each `PartNode.geo` using `aitna_core::realize::realize_value`, resolves finishes and rig data; `build_glb()` then performs glTF-specific packing/material and animation lowering. Split the common realized scene from the GLB writer, without changing either one's behavior.
- `rust/aitna-core/src/realize.rs`: deterministic triangle `Mesh` with position, triangle, provenance and texture-space metadata; the Rust pure-math realizer explicitly declines unsupported geometry. Do not invent support or silently drop parts in the direct target.
- `rust/aitna-core/src/ir.rs`: `AssetIR` has named parts, joints, anchors, instances, finishes and source provenance. Part IDs are useful but not sufficient alone as a future universal resource identity.
- `ide/src/agent/tools.js`: agents already have `outline`, source editing, checker-gated edits and span-exact rewrites. `outline` is a **parse-only authored tree**, not yet a validated mutable Typed IR.
- `ide/package-lock.json` pins Three.js **0.169.0**; WebGPU/TSL work needs a separate, tested upgrade. No requirement for the first direct-scene slice to block on that upgrade.
- `agent-plans/2026-10-22-live-edit-pipeline.md`: established performance metrics, staged preview and cancel/stale-build behavior. Extend its measurements; do not discard its good existing work.
- `agent-plans/2026-08-06-target-consumer-profiles.md`: GLB profiles are capability policies, distinct from render targets and texture-quality knobs.
- `agent-plans/2026-11-04-domain-field-algebra-and-specialized-consumers.md`: complementary longer-term field-consumer design; still unratified, not a prerequisite.

A first direct target should eliminate GLB construction/parsing **for interactive work**, while retaining existing CPU mesh realization until we have evidence that particular field or deformation stages benefit from GPU computation.

## 2. Core invariants

1. **One semantics:** `AssetIR` remains backend-neutral and versioned. A Three.js target must not interpret missing geometry meaning or redefine CSG, normals, UV charts, material field mathematics, rig frames, or coordinate transforms.
2. **Three realizers, no format conflation:** Blender, portable GLB with consumer profile/quality knobs, and direct Three.js are independent target choices. All emit explicit capability/refusal diagnostics. The GLB profile `three` still means a GLB consumed by Three.js.
3. **Source remains portable:** direct IR edits and future agent edits may have a fast preview path, but committed/exported models must have an equivalent validated Aitna source representation. The initial target does not require changing this authoring contract.
4. **No invalid scenes:** errors or unsupported features keep the last valid displayed revision; never silently fall back to a visually wrong model or claim successful complete realization of a partially dropped model.
5. **Revision-aware:** every scene snapshot/delta has a base and result revision/generation, schema version and enough identity to reject out-of-order writes. No old async result may clobber a new one.
6. **Correct resource lifetime:** shared geometry, textures and materials are not disposed while any visible branch uses them. Identity and refcounts/liveness must be explicit.
7. **Browser first:** works statically with Wasm and browser APIs, without accounts, a remote modeling backend, Blender, a GPU-specific binary extension or mandatory isolation headers. WebGPU capability is detected at runtime.
8. **Performance is measured, not presumed:** the direct target is allowed to reuse CPU meshes; no mandatory GPU-native compiler or full shader compiler in this initial feature.

## 3. Backend boundaries and contract

### 3.1 Separate realized scene data from GLB packing

Extract a Rust-side internal, typed `RealizedScene` (name provisional) that is produced from `AssetIR` and the existing realizer/finish/rig logic. It should be usable both by the unchanged GLB writer and the new `three` scene serializer. Prefer factoring the existing `Realized`/`PartOut` flow over a parallel implementation. Review whether material sampling and rig transform calculations currently hidden inside `build_glb` need pure target-neutral helpers; extract only with tests.

The scene description should capture, as applicable:
- stable authored/instance part identity and parentage; rig nodes, attachment and rest transforms;
- geometry/index buffers, normals, UV/texture-space mapping, provenance for picking, material primitive/slot assignments, bounds;
- material definitions and image/raster/flow inputs with explicit color-space and sampler semantics;
- animation channels, resolved joint/DOF identity and visible parameters;
- capability/refusal and timing reports, with per-part error visibility.

The first backend may expose CPU-realized mesh data and baked textures. A future field-graph/GPU-compute representation should be an **additional representation of a semantic node**, not a change to the meaning of `AssetIR`.

### 3.2 Transport as data, not generated JavaScript

Define a small versioned `ThreeSceneSnapshot` and `ThreeSceneDelta` protocol consumed by `ide/src/three-target/` (proposed directory). Prefer transferable binary `ArrayBuffer` payloads and small metadata, rather than encoding float arrays as JSON. Do not generate JS source with arbitrary executable snippets.

Minimum delta operations, to be refined with the spike:
- add/remove/reparent a stable scene node;
- bind/rebind a shared geometry/material/texture resource by content identity;
- replace an allocation when topology/layout changes;
- update a contiguous attribute-buffer range for unchanged layout;
- update parameter, transform, material scalar, pose or animation bindings;
- update diagnostics/bounds/picking metadata for the affected node.

Provide a whole-snapshot bootstrap first. Add deltas incrementally, based on measured edits. Do not overbuild an open-ended generic scene-protocol framework before direct mesh display works.

### 3.3 Identity, invalidation and transaction application

Use two distinct keys:
- **Scene node identity:** qualified shape/instance/part/primitive ID stable across revisions where semantics permit. Verify that replicated/instanced parts are not aliased accidentally.
- **Resource identity:** digest of canonical resource inputs **including** geometry layout, UV splits/material slot requirements, bake configuration and relevant precision/coordinate policies, not just a string part name.

Maintain a revisioned dependency/cache table, noting whether each update changes only transforms/parameters, attribute values, topology, finish/texture data, rig structure or export-only metadata. The existing geometry hash can bootstrap this, but a single whole-scene hash does not deliver per-part incrementality.

Snapshots apply transactionally. Validate protocol/schema/resource sizes and base revision before modifying the displayed scene. Stage newly allocated objects, then activate a coherent revision; free replaced resources only after references have been retired. A stale build is discarded. The current last-good renderer/diagnostics behavior is retained.

### 3.4 Coordinate, material and rig correctness

Aitna is Z-up; glTF is Y-up. The current viewer undoes the GLB conversion after loading. Direct Three.js must use an **explicit single Aitna-to-Three coordinate convention**, not apply the old GLB undo to already Z-up data. Preserve winding, negative-scale handling, per-primitive bounding boxes, correct normal transforms and picking provenance.

The existing GLB writer splits vertex/corner UVs and material primitives as needed. The direct target must match the **semantic appearance**, not share an inadequate vertex layout just to save transfers. Test multi-material meshes, triplanar/surface-chart texture sources, normal/bump conventions, color spaces, tiling, animation and mirrored instances. Preserve rigs and per-part world matrices without the detour through GLB node names.

Where browser live capabilities are not equivalent to a glTF profile, make the differences explicit rather than silently downgrading. The staged GLB preview remains a consumer-parity test, not necessarily the same render implementation.

## 4. Three.js GPU model and escape hatches

### First shipping stage: WebGL-friendly direct meshes

Keep `WebGLRenderer` during the initial direct-mesh spike. Use `THREE.BufferGeometry`, `BufferAttribute`, `Mesh`, `Group`, and material/texture objects directly; retain mesh objects with stable identities; use `addUpdateRange()` plus `needsUpdate` where the attribute layout supports partial uploads. Replace a geometry allocation, not the entire scene, when topology or attribute sizes change. This immediately removes the GLB round trip without depending on WebGPU support.

### WebGPU capability spike: latest supported Three.js + TSL

Independently update Three.js in a bounded migration branch/commit (the lockfile currently uses 0.169.0). Test `WebGPURenderer`, TSL, compute, storage-buffer update/copy paths, and resource interop on supported browsers. Ensure a correct WebGL fallback for unsupported browser/device combinations. Do not assume compute code can transparently run under WebGL.

Experimental GPU workloads, each separately benchmarked against CPU/Wasm:
- changing vertices/deformations through WebGPU compute without GPU readback;
- evaluating a bounded Aitna scalar/vector field representation held in GPU buffers;
- pose correction/skinning and independent branch evaluation;
- procedural appearance without raster re-baking where semantically equivalent.

A GPU field interpreter (data-driven, precompiled shader) is a possible fast path; generating a specialized shader is **optional async optimization**. Shader/pipeline compilation is a host-side browser/driver operation. Never require a new shader to be compiled for each parameter change or agent edit.

Do not claim Three.js exposes every WebGPU primitive or that arbitrary private Three.js-owned GPU buffers can safely be handed to raw `GPUDevice` code. A low-level WebGPU escape hatch, with explicit resource ownership, is a **measured, reviewed fallback**, not the design's starting assumption.

## 5. Phased implementation and acceptance gates

### Phase 0 — Baselines, capability audit, and fidelity fixtures (no behavior change)

1. Instrument existing live path in `ide/src/main.js`, `core-worker.js` and Rust stage timers: check/compile, part realization, GLB write, transfer, GLTFLoader parse, scene swap, texture bake and first visible frame.
2. Record size, p50/p95 latency, memory allocations and object/resource churn for representative small, medium and heavy corpus models; also identify cold/Wasm initialization and shader warmup separately.
3. Select fixtures covering primitive geometry, CSG or explicit refusal, multi-finish textures, rigged/posed models, instances, mirrored geometry, animations, and changes isolated to one part/material.
4. Establish screenshot and semantic parity against current work viewport, GLB staged preview and existing Blender/golden suites with explicit tolerances. A Three.js renderer screenshot is not proof that a GLB export is correct.

**Gate:** reproducible before-state telemetry and a stable fixture set; failures are visible, not silently excluded.

### Phase 1 — Direct scene snapshot target (first functional milestone)

1. Factor reusable `RealizedScene` output from the existing `BuildSession` path. Avoid duplicated mesh/finish algorithms or a second compilation.
2. Export a new Wasm/session operation to return a direct scene snapshot plus transferables and diagnostic review.
3. Add a Three.js adapter module that creates geometries, finishes and rig nodes directly from the snapshot; preserve picking, selection, camera, controls, pose and progressive display.
4. Put the work viewport behind a development selector/feature flag: `direct three` versus `legacy GLB`. Do not silently switch all users before parity tests pass.
5. Keep `aitna export glb`, the profile table, and the staged export-fidelity view untouched except for pure shared-code extraction.

**Gate:** same fixture models render directly in the static browser IDE; the interactive work-viewport request makes **zero GLB writer / GLTFLoader.parse calls**; staged/export views still consume actual GLB bytes and pass existing export tests. If the realizer refuses, the direct target refuses with an actionable diagnostic.

### Phase 2 — Incremental resource updates

1. Introduce stable node and resource identities and a per-part/material dependency map.
2. Emit deltas for transforms/poses/material parameters first; then localized geometry replacements; then partial attribute ranges for layout-stable changes.
3. Use transferable buffers, sparse changes, structural sharing, and resource lifetime accounting; no unnecessary full-scene disposal.
4. Preserve generation cancellation and last-good preview semantics across worker messages; quantify buffer copying between Wasm, workers, JS and GPU.
5. Diff semantic/realized inputs, not old/new GLB bytes. If a change is unsupported by a delta operation, use a **valid direct snapshot fallback**, not GLB.

**Gate:** editing one part preserves unaffected mesh and material object identities; modifying a parameter does not run mesh realization; stale deltas cannot win; memory does not grow after repeated edits/branch closures.

### Phase 3 — WebGPU/TSL experiment behind a capability gate

1. Upgrade Three.js and test the WebGPU renderer on a small fixed support matrix, retaining WebGL for ordinary direct meshes.
2. Implement and benchmark one simple GPU-native deformation or bounded field evaluator sourced from the SAME Aitna semantic representation, with CPU/Wasm fallback.
3. Prove correct GPU-resident updates and resource lifetime without frame-blocking shader recompilation, and compare quality/runtime to existing CPU realization.
4. If measured wins justify it, add typed GPU-field instructions or a TSL lowering for a **documented subset**. Unsupported fields fall back or report explicit capability loss; never reinterpret them.

**Gate:** interactive edits show measurable improvement on supported devices without breaking browser-only availability or introducing shader compilation into every edit.

### Phase 4 — Revisioned agent/human variants (follow-up integration, not a Phase-1 blocker)

1. Connect the structure drawer and agent tools to a shared **validated semantic edit transaction** API; do not give agents arbitrary unchecked access to the lowered GPU IR. The current outline is parse-only and is not a ready mutable typed model.
2. Each transaction branches from a known revision, commits a checked semantic edit, updates its direct Three.js preview and schedules source rewriting asynchronously on a separate worker. Export/save require equivalent validated source for the committed revision.
3. Apply branching structural sharing to CPU scene/resource graph and GPU allocations. Keep independently active branch previews, with adaptive rendering under memory/frame budgets.
4. Add graph equivalence/reparse round-trip tests and concurrent conflicting-edit tests. Do not make Phase 1 depend on inventing a complete CRDT, DAG history editor or GPU-resident parser.

**Gate:** two or more branches can be modified and previewed without cross-branch state corruption, source/scene revision skew or premature GPU resource disposal. Scale to more branches only after memory and frame scheduling have measured budgets.

## 6. Verification matrix

Tests must exercise actual static-browser Wasm builds, not only JS mocks.

| Test | Required evidence |
| --- | --- |
| Target separation | `three` direct scene does not emit GLB; `glb --target three` still uses consumer profile; `bpy` unchanged |
| Semantic parity | same sourced geometry/rig/materials within established numeric/visual tolerances; unsupported coverage reported |
| Multi-material / texture | same per-corner UV and slot attribution without shared-buffer double transforms |
| Transform conventions | world/local positions, Z-up, rotation, normal orientation, mirrors and bounding boxes |
| Dynamic update | parameter / material / pose without full realization; one changed part leaves others' identity intact |
| Topology change | correct reallocation and stale-resource release, no partial invalid geometry |
| Async generations | out-of-order replies and successive edits cannot resurrect superseded scenes |
| Agent edits | validated direct semantic mutations; revision-tagged worker source output; round-trip source equivalence |
| Branch sharing | reference counts, stable resource sharing, independently animated states and correct disposal |
| Browser fallback | static hosting works with WebGL; WebGPU feature detection/refusal is accurate |
| Export regression | `emit_glb` golden/profile, staged GLB preview and Blender tests remain valid |
| Performance | latency including first visible frame, CPU/GPU memory and transfers reported on explicit hardware/browser |

Instrument per-stage percentiles and representative object/resource counts. Treat **same-frame parameter response**, **sub-100 ms ordinary localized edits**, and **several simultaneous responsive branch previews** as *aspirational experience targets* requiring baselines, budgets and device stratification—not promises or automatic merge gates. Avoid making full-corpus geometry re-realization part of every mouse movement.

## 7. Risks and containment

- **Hidden GLB writer semantics:** some UV splitting, rest rig nodes, material animation or color-space logic currently lives inside `build_glb`. Survey and factor pure semantic helpers before direct lowering. Do not clone subtly divergent code.
- **IR versus authored outline:** the structure drawer is parse-only; a validated editable semantic graph and source rewrite transaction are separate future milestones. Do not expose arbitrary mutable IR because a source span exists.
- **Unsupported Rust geometry:** current Rust realizer returns `unsupported` for some Geo nodes. Keep refusals and parity records; adding `three` must not silently invent substitute meshes.
- **Three.js upgrade:** `WebGPURenderer`/TSL API and behavior have evolved from 0.169.0. Pin a tested version; stage upgrade independently from the direct-snapshot migration for blameability and rollback.
- **GPU execution model:** compute, storage buffer semantics and shader compilation have practical backend constraints. Test capabilities rather than assuming portability.
- **GPU/JS memory:** shared resources, transferables and variant previews can leak or overallocate without explicit retention and budgets. Track resource counts and GPU-device loss recovery.
- **Different renderers have different pixels:** physical-lighting and material fidelity depend on renderer settings and extensions; test geometry/semantics separately from screenshot tolerance.
- **Performance regressions:** a faster path to the same expensive CPU mesh does not make that mesh instant. Prioritize invalidation and latency instrumentation, then GPU specialization for measured bottlenecks.

## 8. Concrete implementation handoff

Suggested starting sequence for the implementing agent:

1. Read `CLAUDE.md`, `DECISIONS.md`, `RESEARCH.md`, this plan, `agent-plans/2026-10-22-live-edit-pipeline.md`, `agent-plans/2026-08-06-target-consumer-profiles.md`, and the domain-field plan. Do not treat the field plan's unratified source/IR changes as approved.
2. Reproduce the current `showModel` GLB path and record the baseline from existing pipeline timings.
3. Trace `BuildSession::prepare` / `realize_parts` / `assemble` / `build_glb` to identify the minimal typed common scene contract. Write an extraction seam with parity tests before adding JS behavior.
4. Land Phase 1 as the smallest reviewable working slice; test with `ide/test/browser`, `ide/test/wasm-smoke.mjs`, Rust realizer/export tests and the applicable repo conformance gates.
5. Keep direct work viewport behind a switch until real browser screenshots and export parity pass.
6. Add Phase 2 in small changes (pose/material first, part reuse second, attribute ranges third), each accompanied by a test that proves no unrelated resource recreation.
7. Run Phase 3 as an independently measured WebGPU capability spike; stop or defer when unsupported rather than delaying Phase 1.

**Questions for review, not assumed decisions:** (a) should the direct adapter transport be an owned binary schema from day one or a JSON-metadata + transferable-buffer envelope first? (b) what is the right public target-selection CLI spelling that avoids the existing GLB profile `--target`? (c) which exact first GPU-native field/deformation fixture demonstrates an advantage without altering Aitna semantics? (d) how much cross-branch GPU resource identity should be designed into Phase 1 versus added in Phase 2/4?

This plan seeks a fast, testable path to direct Three.js today while preserving the option of fully GPU-resident procedural scenes and native rendering tomorrow.

## 9. What is built (2026-12-29)

| Part | File |
| --- | --- |
| The one vertex packer of the GLB writer and the direct viewport | `rust/aitna-wasm/src/realize/pack.rs` |
| The snapshot: a manifest, and the bytes of the resources that the caller does not have | `rust/aitna-wasm/src/realize/three.rs` |
| A texture tree as a fragment shader | `rust/aitna-core/src/shader.rs`, `pattern.glsl` |
| The scene and its resources | `ide/src/three-target.js` |

**The definition stays in Rust.** `texbake.rs` defines each kernel, and `pattern.glsl` is its twin.
A Rust test writes the values of `texbake` at fixed points to `ide/test/shader/kernels.json`, and a
browser test evaluates the GLSL at the same points. The tolerance is 0.25/255 in linear RGB. The
largest difference over 48 cases is 1.1e-4. A second gate compares a pixel with the mean of 256 exact
samples inside it.

**No picture is a guess.** These take the bake of the GLB writer: an image leaf, a decal that is no mask (§10.8), a flow
trace, a tree that the export reports (`W-TEX-UNITS`, `W-TEX-SPACE`, `W-TEX-TREE`), more work than 12
leaves (`shader::MAX_WORK`: a `wave`, a `gradient` and `rings` count as a quarter of a leaf, because each is one
function of one number), and a part with more than 32 768 cells of a pattern (`shader::fits`). A slot takes the bake as
a whole. If the driver refuses a shader, each slot does.

**A number compiles no shader.** The text depends on the shape of the tree, and each number is a
uniform. The corpus has at most four shapes in one asset.

**A key names a content.** Phase 2 needs no delta protocol: the viewport sends the keys that it has,
and the core leaves those bytes out. A generation that a newer one replaces never becomes visible.

Measured in headless Chromium with a software GPU, from the end of the debounce to the frame of FULL
quality, on 2f7a688a:

| | GLB viewport | direct viewport |
| --- | --- | --- |
| open `night_runner` | 7.0 s | 1.0 s |
| open `sensor_tower` | 10.4 s | 2.6 s |
| open `planetary_gearbox` | 4.4 s | 1.1 s |
| edit one `pitch:` of `night_runner` | 5.8 s | 0.8 s |
| edit one gear of `planetary_gearbox` | 3.0 s | 0.2 s |

The first frame is not always faster. The GLB viewport shows a small design with no texture first (0.2 s
for `pattern_coupons`, full quality after 7 to 9 s), and the direct viewport waits for its shaders (0.6 to
0.8 s, and that is the full quality).
Not measured: a phone, a real GPU, the shader compile time of a Windows driver (ANGLE on Direct3D).

**Ruled by the user, 2026-12-29** (DECISIONS, "The direct viewport is the default, and an export is as
sharp"):

1. The direct viewport is the default of the IDE, and the cells of the variation sheet follow it. The GLB
   viewport stays as the choice "As exported". It also shows a build that the direct one cannot: a scene with
   more than four UV sets, or a bundle with no build session.
2. An export gets larger textures for finer patterns. That is work of its own, not of this plan.

The staged preview stays on GLB bytes. It is the test of the exported file, so a direct picture there would
answer another question.

The sheet needs one thing that the viewport does not: it has no pose engine, so a snapshot holds the matrix
of the rest pose for each part (`rest_matrices`). It is not faster for that (four cells of `octopod_strider`: 7.9
and 8.4 s), because a cell bakes at 256 texels.

## 10. Instant sliders: materials and motions (BUILT 2026-12-29)

A slider whose param reaches only the numbers of a material, or the rest of a joint, shows its new value in
the next frame. No compile runs before that frame. The exact build starts when the slider rests, and it
replaces the picture.

| Part | File |
| --- | --- |
| The tape, the program `slot = f(params)`, and the search for the params that have one | `rust/aitna-core/src/link.rs` |
| The materials of the link, and the second witness for them | `rust/aitna-wasm/src/realize/link.rs` |
| The evaluation of a program in the browser | `ide/src/slider-link.mjs` |
| When a slider is instant, and what the frame shows | `ide/src/instant.js` |

### 10.1 What the sliders of the corpus change

`cargo run --release -p aitna-wasm --example param_classes -- FILE…` compares the pictures of two builds for
each param. The count is over the examples of the IDE and the two gallery models with a param and no
example, for a step of 1/50 of the domain.

| What changes | sliders and choices | channels |
| --- | --- | --- |
| the numbers of materials | 22 | 7 |
| the places of rigid parts | 9 | 10 |
| both | 1 | 1 |
| the vertices, with one topology | 19 | 1 |
| the topology, or the list of parts | 46 | 0 |
| nothing | 1 | 2 |
| **all** | **98** | **21** |

So 32 of 98 sliders are in reach of a link with no vertices. 51 of the 119 params feed more than one kind of
change, and in most of them one kind is a vertex.

**28 of these 32 are instant.** The other four: `paint_style` of `night_runner` is a choice, `step_height`
of `hexapod` also sets a size, `lamp_power` of `portal_harbor_crane` is in a raster, and `livery_scale` of
`night_runner` has a mean that the program does not follow (10.5).

### 10.2 The three ways that were compared

| Way | Cost for one value | Verdict |
| --- | --- | --- |
| the compiler follows each number, and the client evaluates a program | 4 to 24 µs, and 0.01 to 2.3 ms with the table of each channel | chosen |
| the worker runs the program again with no mesh | 40 to 270 ms native, and more in the browser; the worker is busy while a build runs | no frame rate |
| samples of the value, and a line between them | none | right only where the function is a line, and a proof of that needs the first way |

### 10.3 How a wrong picture is impossible by default

1. **The type refuses.** A `Num` of a param that is followed has a mark. Each operation that the tape
   knows gives a mark to its result. Each other read of the f64 makes the params below it LOST, with the
   source line that read it as the reason. A new head of the language is thus refused until somebody teaches it.
2. **Two compiles must agree.** The search compiles again at a point far from the values of the build. Each
   part, anchor, joint, channel and finish must be equal, except the numbers with a program, and that program
   must give the number of the build.
3. **The lowering of a material is run again** at the two ends and two places of each slider, and at four
   points where all sliders move. The shader text must stay, and each number must be the one of the program.
4. **A threshold is a guard.** Where the lowering asks `x > 0`, the program holds only on the side of the
   build. On the other side it gives no value, and the slider waits for the build. The domain of a param of an
   instance is such a threshold too: a value outside it is an `E-CONSTR` of the build, so the program stops at
   the edge of that domain. A param of an instance with a choice set gives the guard "the distance to the nearest
   choice is 0". A number of copies, and each other number that the code rounds, gives the guard "it rounds to the
   same whole number" (`link::one_of`, `link::rounds`).

What the tape follows: `+ − × ÷`, `neg`, `abs`, `floor`, `ceil`, `min`, `max`, `mod`, `sqrt`, the
trigonometric functions, the numbers of a material and of a pattern, and the DOF of a hinge, a slide or a
travel. What it refuses: a size or a place of a solid, a condition, `where`, `hash`,
`frame:`, an image, the place or a texture of a decal, a flow trace, a choice that decides one of these, and each head that is not in the first list.

**The rule is all or nothing.** A slider is instant when the program gives EVERY number that its param
reaches. A slider that also bends a part waits for its build, as before, so the viewport never shows one half
of a change. The Variants tab marks each instant slider with ⚡, and the badge of the viewport says "live · the
exact build follows". A model with a change that waits says "stale · rebuilding…", and no slider is
instant until that build is complete.

### 10.4 The contract with a client

The link is data. A program is a list of steps over the params, with no name of a viewer in it.
`Program::from_json` and `Program::eval` are the reference, and any client of the core can use them. The
fixture `ide/test/fixtures/link-programs.json` holds each operation with its values, for a twin in another
language. A later step can give the vertices of a part as outputs of the same program.

The link of a build stays good while the source and each param outside the link stay. So the build after an
instant slider makes no new search.

### 10.5 What is measured, and what is open

From the input event to the end of the frame with the new value, headless Chromium with a software GPU, a
shared machine with 4 cores, the median of 20. Both columns are this branch: the first one has the link
switched off, and it is not a build of `main`. Other jobs ran beside it, with a load of 4 at the start and 9 at the
end, so only the two numbers of one row compare:

| | with a build, as before | instant | one frame of the model |
| --- | --- | --- | --- |
| `paint_hue` of `iris_hatch` | 853 ms | 76 ms | 47 ms |
| `z` of `stewart_platform` | 797 ms | 211 ms | 74 ms |
| `paint_hue` of `night_runner` | 1948 ms | 295 ms | 143 ms |

The first column holds the debounce of 300 ms. The second one is two to three frames of the software GPU, so a
real graphics card shows it sooner. That is not measured.

The search costs two compiles and 11 to 38 ms, native: 127 ms for `stewart_platform` and 560 ms for
`night_runner`. It runs after the build, when the author is idle, and it stops between two compiles when a newer
build starts. A compile with no search takes the time that it took before, to the noise of the measurement (5 %), and
the IR and the GLB have the same bytes. The program is 5 to 25 kB of JSON. The wasm bundle grows by 27 kB of
brotli (1.6 %), and the size baseline moves with that reason.

`rust/aitna-wasm/tests/slider_link.rs` compares the numbers with a new build at random values: 42 points on the
examples and 1,785 points on 595 random programs, to 1e-6. CI runs three examples and 40
random programs, in one minute. It also breaks a step of a program, and the
comparison fails.

A build of an instant slider waits until the pointer lets go. A build draws the Variants tab again, and that takes
the slider from the pointer.

Open:

- `livery_scale`: TECH_DEBT, "The mean of a pattern under a `smoothstep` depends on the pitch".
- A param that sets a size needs vertices as functions of the params. 19 sliders have only that. UNRATIFIED.

### 10.6 A pick of a colour or of a number (BUILT 2026-12-31)

`param tint: Vec3 in <navy, sand> = navy` is a slider with two places. Before, each pick ended the link,
because the elaboration puts the option in the place of each read (`picks.rs`), and the evaluator reads no pick.

1. **The program stays open.** `picks::leave_open` makes a second elaboration for the trace. Each read of
   the pick is there a name that no source can write, and the tape gives its value. An instance that takes the pick
   must know EACH option of it, as the same thing. So the open program is the same program for each option, and a
   program that holds for one option holds for all.
2. **The components are three params** of the program, `tint.0` to `tint.2`. When one is lost, all are. The link
   carries the value of each option (`picks`), and the client gives the three numbers of the chosen one. The wire
   form is version 2.
3. **A number that is picked** (`param x: ratio in <low, high> = low`) needs no second elaboration. The trace
   runs at another option, because the build accepts no value between two options.
4. **A pick takes no other slider with it.** An option can give a material another form: a light goes on, a
   pattern goes away. The witness then refuses the material, with each slider of it. So the search runs again with
   no such pick (`Linker::again`, `again` in the reply of `session_link`), and the other sliders stay instant.

A pick stays a build when an option reads a param or another pick, when it reaches a size, a place or a
condition, when each other option changes a count, and when it picks a material, a solid or a shape.

`inlay` of `inlaid_table` is instant now, and so is `lift`, which moves a joint. `band`, `size_r`, `tall` and `curve`
change solids, `pairs` is a count, and `slant` turns the `frame:` of a wood, which the tape does not follow.

| From the click to the frame with the new wood, `inlaid_table`, median of 5 | |
| --- | --- |
| with a build (the link switched off) | 14.6 s |
| instant | 0.65 s |
| one frame of the model | 0.60 s |

This is headless Chromium with a software GPU on a shared machine with 4 cores and a load of 12, so only the ratio
says something: the pick costs one frame. The search for the link is one compile longer than before (1.3 s
native for this model, the worst one), and the lowerings of the witness take 1 s.

**A livery** (BUILT 2026-12-31). `livery` of `strike_craft` is an index that functions turn into colours, and
`condition` is an index that also gives the worn paint its copies. Three things made them wait:

1. The wings are an instance, and its `livery` has a choice set. Now a guard says "one of these values".
2. `map(count: min(condition, 1))` read the index. Now a guard keeps the count. The search takes only another option
   that the guards of the first compile allow, so a pick with no such option leaves the search alone.
3. The worn paint of the hull is a tree of 19 leaves, and 15 of them are a `wave`, so it was a raster. It has a shader
   now. Two constants that were equal by chance shared one uniform, so one condition had another shader text than
   the others. Now each constant has its own.

`livery` is instant in each condition. `condition` is instant between worn, rust and decay. From fresh to one of
these it is a build, because the ship then gets the parts that carry the worn paint.

| From the click to the frame with the new look, page of `strike_craft` | with a build | instant |
| --- | --- | --- |
| `livery`, fresh | 1.1 to 1.4 s | 0.23 to 0.27 s |
| `livery`, worn | 1.0 to 1.2 s | 0.24 to 0.27 s |
| `condition`, worn to rust or decay | 1.2 s | 0.24 to 0.27 s |

This is headless Chromium with a software GPU, one run for each option. The worn hull as a shader and as a raster
differ in 0.3 % of the pixels by more than 24 of 255, and the shader is sharper.

### 10.7 The paint below a decal, and the pieces of a `break` (BUILT 2026-12-31)

`paint` of `breakable_crate` waited for a build, because the raster of its stencil held the paint too.

1. **The host of a decal is a number.** The composite of the decals is affine in the colour of the host, so the
   snapshot keeps the two apart (§10.8). The GLB keeps its one raster.
2. **The pieces take the numbers of the model.** When a slider writes numbers of materials alone, the pieces on screen
   get the same ones (`Explosion.recolour`, `DirectScene.lend`), and nothing breaks again. The key is the name of the
   material: one finish pass gives the names, and the model and the pieces both come from it.
   `the_paint_of_the_crate_is_instant_on_its_pieces_too` compares the file of the pieces with the link at each option.
3. **All or nothing.** The pieces break again, as before, when one material of the link is a pattern (a shader in
   the model, and a raster in the file of the pieces), or when a slider of the link also moves a joint.
4. A pick while the pieces are made is on them when they come. New pieces are made from the newest values.

Measured on the page of the crate, in headless Chromium with a software GPU: 2.0 s and 4.4 s from the click to the
painted pieces with a new break, and 0.2 to 0.5 s now, which is two frames. The paint and the stencil differ by
rounding alone from pieces that a new break painted.

### 10.8 The decals are masks (BUILT 2026-12-31)

The user asked for a new colour of a decal at once, also on a textured surface. The raster of the GLB holds the decals
and the host together, so each new colour was a new raster, and one decal took the pattern shader from its host.

1. **The host keeps its own look:** a number, a pattern shader or a raster, as if it had no decal.
2. **Each material of the decals is one mask and two rows of numbers.** With `wᵢ` the mask of material `i`, each
   channel is `c = (1 − Σwᵢ)·host + Σwᵢ·cᵢ + paint`. The core bakes `wᵢ` with the raster code of the export
   (`decal::Stack::bake`, with the unit colours for paint), so the masks hold the edges and the order of the marks.
   One texture holds three masks. `paint` is a raster of the channels that a texture or a picture gives, times its mask.
3. **The numbers are sliders.** Colour, roughness, metal and light of each decal and of its host follow the link. What
   changes a mask or a raster is refused: the place of a mark, and a number in a texture of a decal.
4. **The limits.** A slot with more than 6 materials of decals, with a flow trace, or with bumps in a decal on a textured
   host takes the raster of the GLB (`realize/masks.rs::split`). The pieces of a `break` come from a GLB, so a patterned
   host has a raster there, and another colour breaks the pieces again.

The shader reads the masks at each pixel of the screen, and the raster of a GLB has fixed pixels. So the pattern below a
decal is sharper than in the export. On two test plates the mean difference to the GLB viewport is 0.7 of 255, and the
picture of a pick and that of its build are equal in each pixel (`direct-viewport.test.mjs`).

The masks have the form that an export with layers can use: the host alone, a mask, and one factor for its colour.

### 10.9 The options of a pick, built ahead (BUILT 2026-12-31)

An emblem, a hull number, or no emblem at all is another mask, so no program of numbers gives it. When the model is on screen
and nobody waits, the worker builds the other options (`ide/shared/ahead.js`). A pick then puts
that build on screen: no compile, no bake. It is exact, because it is the full build of these values. The exact build
still follows, with its link and the next options.

- **What counts.** An option counts when its parts, joints and motion are those of the present model (`formOf`), so only the
  finishes differ. One compile answers that. At the first option with another shape the param is left alone.
- **When.** The editor does it while it is idle. The viewer waits for the reader (`LiveModel.want`): the pointer or a finger on
  the panel, the keyboard focus in it, or the first change of a control. The param of that control comes first. A finger alone
  does not load the compiler, because it may only scroll. So on a phone the work starts after the first change.
- **How many.** The 8 nearest options of each param, and 16 builds in one run. When the reader goes to a param
  that had no turn, another run starts with it. A param `index in 0..99` has its
  4 neighbours on each side. A far number takes a build as before, and its neighbours are ready after that.
- **The memory.** 24 MB of snapshots in the page, and the oldest goes first. A snapshot leaves out what is on screen, so
  one option is 3 to 45 kB on the strike craft. It takes no memory of the GPU before the pick.
- **Nothing is stale.** The key is the program with all values of the params. Another program drops everything.
- **Who waits.** Each option is two messages to the worker, a compile and a snapshot. A slider waits for one of them at most.

On the strike craft with a test plate of decals, page of the viewer, headless Chromium with a software GPU, from the
click to the frame with the new decal: 0.83 to 1.18 s before, and 0.27 to 0.51 s now (0.73 s for the first pick, which also
compiles a shader). The new model is in the scene after 0.09 to 0.25 s, and the rest is the time of two frames.

A page that nobody touches builds no option. On a phone it sends no message to the compiler at all. With a mouse it still
loads the compiler and makes the sliders ready, one time, 1.2 s after the page: 5.9 s of the worker for the strike craft.
After the pointer reaches a row, its first option is ready in 1.1 to 1.6 s, and each other one takes 0.6 to 1.2 s more. A pick
after 1.3 s on the row of the emblem is on screen in 0.40 s. A pick after 1 s is too early, and it takes the 1.0 to 1.1 s of a build.

## 11. The live build: a drag of any other slider (BUILT 2026-12-30)

A slider that is not instant (§10) moves a solid, so its new value needs a build. During a drag the IDE
builds again and again, and each picture is an exact build of one value. `ide/src/live-build.js` holds the order:

- One build runs at a time, and there is no queue. A build in flight goes on to its picture, and the next one
  takes the NEWEST value. If each new value stopped the build before it, a quick drag would show nothing.
- The old picture stays until the new one is complete. The model, its joints and its pose change between the same
  two frames, and the camera does not move.
- The checker, the review, the outline, the textures and the controls wait for the release. A slot that needs a
  raster keeps the raster on screen where the part still has the UV that it reads.
- The last value gets its live picture, and then ONE full build follows. The history holds one version for a drag.
- An edit, an undo or a pick stops the live builds until the next press.

**The clocks.** The tables of a motion can cost more than the model: 19 compiles for `iris_hatch`. So a live build
takes the present value of each clock as a param, and it needs no table. The pose is exact, and the
motion goes in steps of one build. After the release the clocks stand at the last picture until the full build has
its tables, and the motion then goes on from there.

From the input event with a value to the frame that shows it, headless Chromium with a software GPU, wasm, a
shared machine with 4 cores and a load of 4 to 5 from other jobs (the median of one drag of 8 s, and the largest):

| | input to picture | largest | one build | pictures each second |
| --- | --- | --- | --- | --- |
| `body_h` of `hazard_bollard` | 40 ms | 73 ms | 39 ms | 15.4 |
| `shaft_depth` of `iris_hatch` | 446 ms | 601 ms | 385 ms | 2.5 |
| `boom_length` of `portal_harbor_crane` | 500 ms | 814 ms | 417 ms | 2.3 |
| `outreach` of `portal_harbor_crane` | 642 ms | 901 ms | 531 ms | 1.9 |
| `stature` of `octopod_strider` | 1011 ms | 1130 ms | 923 ms | 1.1 |
| `edge` of `bombe_chest` | 1465 ms | 1511 ms | 931 ms | 1.1 |
| `bulge` of `bombe_chest` | 2390 ms | 2455 ms | 2260 ms | 0.45 |

At a load of 7 to 8 the same drags gave 0.3 to 1.5 pictures each second.

Open: the two large parts of a build are the compile (`ir`) and the solids that change. The software GPU and
the build worker share the four cores, so a machine with a graphics card is quicker. That is not measured.

## 12. The exact clock (BUILT 2026-12-30)

The user ruled: "animations and a live view should both follow the exact curve". The tables of a motion had 24
samples and a player goes straight between two of them. At the phase 0.9 of `portal_harbor_crane` that put a part
6 cm from its place, on a crane with a boom of 4.65 m.

**A joint is evaluated at the time of the frame.** After the tables, the core compiles the joints ONE more time with
each clock as a live param of the tape of §10, and gives each DOF as a program of the clocks (`Curves` in
`aitna-core/src/anim.rs`, the key `curves` in the envelope of the browser). It is plain data with no three.js in it, so
another client of the core can read it. The client evaluates all joints in 4 to 24 µs for a frame, so samples are not
necessary. A turn goes along its arc, because the program gives the angle.

- **The tables are the proof.** A joint keeps its program only where the program gives the value of EVERY sample to
  1e-9 of it. With two clocks or more, one more compile moves all of them together, because a table moves one.
  A joint that fails keeps its table.
- In all 16 examples each joint that a clock moves has a program. The greatest difference from a new build at the same
  moment is 9e-16. The tables were away by 6e-2 on the crane at phase 0.9.
- An instant slider gives the programs its new value, so the motion stays exact during that drag also.
- The side by side view and the live view of the editor take the same path.

**A part that a clock moves with no joint** has a table of poses, because the tape does not follow the matrices of a
solid. Each span now gets the samples that keep the straight way half a pixel from the motion, where the whole
motion fills 1000 pixels. Between two poses a turn goes along its arc about the point that moves least. A circle
with no turn gets about 100 poses. Each pose is a compile, in the idle time after the picture, and
a table stops at 400 poses.

Open: the clip of an exported GLB keeps its keys, because its format has no functions. A DOF with a `hash` of the
clock keeps a table of 24 samples. The size of 1000 pixels is a constant and does not follow the zoom.
