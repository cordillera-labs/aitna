# Live-edit pipeline — a new render less than 1 s after a source edit

**Date:** 2026-10-22
**Status:** RATIFIED 2026-10-22: Alex ruled P1–P5 (§8), with P1 amended
(DECISIONS, "The live-edit pipeline target and order"). **Step 0 (§4 step 1,
"Instrument") is BUILT 2026-10-24** on `perf/pipeline-timings`: the stage
recorder `aitna_core::timings`, `--timings` on `aitna export glb` and
`aitna review`, the `timings` field of the wasm envelopes, the IDE's P1 record,
and the corpus report with its ratchet (`ide/tools/pipeline-timings.mjs`). The
measurement is §2.1. What remains of step 0: the `phobos` baseline (the gate
is not active on any machine until it is recorded) and the CI wiring.

---

## 1. The target

Alex, 2026-10-22: end-to-end GLB creation must be fast enough that live
editing in the IDE has a reasonable UX. The rough target is **less than 1 s
from a source edit to the new render**. Incremental compilation may become
necessary.

The operational target (ruling P1, as amended by Alex 2026-10-22):

- **Measured in the IDE**, on the wasm build in the browser, from the END of
  the edit debounce (the moment the IDE starts the recompile) to the first
  frame that shows the new mesh. The 400 ms debounce is UX timing, not part
  of the target.
- **At the 95th percentile of the corpus,** with a separate, stated budget
  for the heavy classes in §2.
- **On a self-hosted runner as the reference machine:** `phobos` first;
  `zebes` is the alternative. The ratchet of §4 step 1 runs there.

## 2. Where the time goes today

Measured 2026-10-22 with the native release CLI (`aitna export glb`, main
before the appearance stack), all 304 eval and gallery programs, 6 in
parallel, a 30 s limit:

| Percentile | Seconds |
|---|---|
| p50 | 0.04 |
| p90 | 0.69 |
| p99 | 9.6 |

27 of 304 programs take more than 1 s; 3 do not finish in 30 s. The slow
programs fall in three classes:

- **SDF meshing:** `coral_heatsink`, `smoothmin_probe` (> 30 s).
- **Texture bake:** `chipped_fire_extinguisher` 9.6 s, `tex_ring_probe` 8.5 s,
  `scuffed_deck_plate` 8.4 s, `tread_plate` 4.7 s, `pattern_coupons` 4.4 s.
- **`solar_concentrator`** (152 parts): compile 0.11 s, realize 0.07 s,
  review 6.8 s, textures 14 s, export 167 s. A bisect is in progress; the
  asset was fast when it was added (2026-08-10).

The browser is slower than these numbers: the wasm build is single-threaded.
The IDE also waits 400 ms after a keystroke before it recompiles
(`main.js`, `compileTimer = setTimeout(recompile, 400)`). That debounce is
outside the target (P1).

The appearance stack (#27, #29, #30) replaces the texture tile bake with a
per-texel atlas bake. Step 0 measures it (§2.1).

### 2.1 The step 0 measurement (2026-10-24, `kalliope`, evidence only)

`kalliope` is not the reference machine (P1 names `phobos`), so these numbers
are evidence, not a baseline. Both runs are serial, with a 30 s limit, over the
307 programs of `aitna/eval/` and `aitna/gallery/` outside `lib/`
(`node ide/tools/pipeline-timings.mjs native|browser`). A percentile is the
nearest-rank value; a timeout counts at 30 s.

**Native** (release CLI, the `total_ms` of the core record; 305 built, 2 timed out):

| Set | n | p50 s | p90 s | p95 s | p99 s | max s |
|---|---|---|---|---|---|---|
| corpus | 307 | 0.007 | 0.646 | 1.267 | 5.889 | 30 (timeout) |
| sdf | 4 | 3.738 | 30 | 30 | 30 | 30 |
| bake | 40 | 0.646 | 2.328 | 3.353 | 12.389 | 12.389 |
| solar | 1 | 12.389 | | | | |

20 programs take more than 1 s. The self time summed over the corpus: bake
68.9 %, realize 13.3 %, evaluate 10.5 %, sdf 6.1 %, everything else < 1 %.
The five slowest: `coral_heatsink` and `smoothmin_probe` (timeout; the last
stage they reached is `sdf`), `solar_concentrator` 12.4 s (bake 10.7 s),
`pattern_coupons` 5.9 s (bake 5.9 s), `weld_probe` 3.7 s (sdf 3.7 s).

`solar_concentrator` is no longer the 167 s export of §2: the native export is
12.4 s, of which the bake is 10.7 s (atlas 4.8 s, tile 5.9 s), evaluate 1.5 s
in 26 compiles, realize 25 ms for 152 parts.

**The appearance stack's bake.** Over the corpus the per-texel atlas bake
(`solid_bakes`, span label `atlas:…`) costs 33.4 s in 24 programs, and the
tile bake 11.8 s. The atlas bake dominates each slow textured program:
`pattern_coupons` 5.2 of 5.9 s, `solar_concentrator` 4.8 of 12.4 s,
`tex_patterns_probe` 3.0 of 3.4 s, `tex_ring_probe` 2.8 of 3.1 s,
`grimy_workbench` 2.1 of 2.3 s, `tex_channels_probe` 1.8 of 2.1 s,
`worn_tool_chest` 1.7 of 2.0 s, `chipped_fire_extinguisher` 1.5 of 1.7 s.
Step 5's bake budget starts from these numbers.

**Browser** (headless Chromium with SwiftShader, the IDE's own recompile, the
P1 metric, from the start of `recompile` to the first frame; 297 built, 2
timed out, 4 refused, 4 skipped):

| Set | n | p50 s | p90 s | p95 s | p99 s | max s |
|---|---|---|---|---|---|---|
| corpus | 299 | 0.222 | 1.181 | **2.018** | 20.627 | 30 (timeout) |
| sdf | 4 | 4.114 | 30 | 30 | 30 | 30 |
| bake | 40 | 0.851 | 3.060 | 4.751 | 20.627 | 20.627 |
| solar | 1 | 20.627 | | | | |

So the P1 target (p95 < 1 s) is missed by about 2× on this machine: 33
programs take more than 1 s, and 266 of the 297 that built take less. The
split summed over the corpus: bake 37.2 %, `ide_other` 34.7 %, evaluate
13.4 %, realize 9.1 %, sdf 2.8 %, the glTF parse 1.6 %. `ide_other` is the
time outside the core: its median is 165 ms per program, of which the first
`renderer.render` of the new model is 91 ms (p95 181 ms) and the wait for the
next animation frame is 48 ms. The worker calls summed: `realize` 90.2 s,
`tracks` 10.6 s, `ir` 2.2 s, `check` 2.1 s. The five slowest:
`coral_heatsink` and `smoothmin_probe` (the IDE's 30 s worker timeout),
`solar_concentrator` 20.6 s (bake 15.1 s), `pattern_coupons` 9.7 s (bake
8.9 s), `tex_patterns_probe` 4.8 s (bake 4.5 s); then `weld_probe` 4.1 s
(sdf 4.0 s) and `orbital_dock` 3.7 s (evaluate 3.1 s). The atlas bake in the
browser: 42.2 s over 24 programs (tile 16.2 s). Stage by stage over the corpus,
the wasm build is slower than native by 1.1× (sdf), 1.3× (bake) and 1.6×
(realize). The browser's `evaluate` is 3.1× the native one, because the IDE
compiles in `ir`, `tracks` and `realize`, and the export compiles once.

The four refused programs (`cap_probe`, `dish_sensor_bowl`, `parts_drawer`,
`sweep_tube_probe`) have checker errors: the IDE stops at `check`, and the
native export, which does not run the checker, builds them. The four skipped
programs import a `lib/` file, which the flat browser workspace cannot hold
(TECH_DEBT).

Two findings for step 2 and step 3 (RESEARCH has both):

- **One edit compiles the asset at least three times.** The IDE calls `ir`,
  `tracks` and `realize`, and each one runs `evaluate`. The animation sampler
  inside the realize compiles once more per key: up to 101 compiles in one
  native export (`harbor_crane`, `mining_crawler`). A compile cache at the
  stage boundary (step 3) removes most of this.
- **The first frame after a model swap is not free.** In headless Chromium the
  `renderer.render` that first draws a new model takes about 60–300 ms
  (three.js compiles the new materials' shaders on that call, in software).

## 3. The stages

```
source ─▶ parse ─▶ check ─▶ evaluate (exact) ─▶ lower (f64, once)
                                   │                   │
                                   │                   ├─▶ realize (mesh per part) ─▶ finish / bake ─▶ GLB write ─▶ viewer
                                   │                   │
                                   └──────────────────────▶ review (B-*, reads exact values and the realized mesh)
```

- **Parse, check, evaluate** are fast (`solar_concentrator`: 0.11 s
  together). The exact value layer costs 1.12× in Python and 1.24× in Rust
  (zfight plan §J.4, §J.6).
- **Lower** rounds each exact value once. Its cost is small.
- **Realize, bake, review** are where the time goes (§2).

### 3.2 The stages in the code (step 0)

`aitna_core::timings::Stage` is the one definition. Each span sits in the
function that runs the stage, so the CLI and the wasm build time the same
code. A stage's number is its SELF time: a stage that runs inside another
counts for itself.

| Stage | The code it covers |
|---|---|
| `parse` | `parser::parse` (an imported module's parse too) |
| `check` | `checker::check` and `Sem::run`. The GLB export does not run it; the IDE runs it in its own call. |
| `evaluate` | `compile::compile_static_with_params`, source to IR. The f64 lowering has no boundary of its own: each `exactnum::Num` carries its f64 from the moment it is made. |
| `realize` | `realize::realize_value`, per part (labelled with the part id by the drivers) |
| `sdf` | `sdf::close`, `sdf::smin`, `sdf::offset`, inside a realize |
| `finish` | `finish::apply_finishes` (selectors and slots; no raster) |
| `bake` | per material in `aitna-wasm`: the atlas bake of a solid slot (`atlas:<slot>`) and `gltf_material` for a textured slot (`<slot>`) |
| `animate` | `anim::bake_clip`, `bake_named_clips`, `bake_material_clip`, `channel_tracks`; their per-key compiles count as `evaluate` |
| `glb_write` | `aitna-wasm`'s `build_glb`, the bakes taken out |
| `review` | `review::review`; its part realize counts as `realize` |

The §3 diagram has no `animate` stage, and the code has one; it has a `lower`
stage, and the code has none.

### 3.1 Analysis runs beside the render, not in front of it

The review (`B-*` advisories) reads the exact values and the realized mesh. It
does not produce the render. So it runs CONCURRENTLY with finish, bake and GLB
write, and its result reaches the IDE as advisories after the render.

One arithmetic, not two. The evaluator computes exact values, and the lowering
rounds them once. A second float arithmetic beside the exact one would round
at every step and could decide a count or a `where` differently, so the
render and the analysis would describe two different objects (the Q10
ruling). The wire carries both forms: the exact chain beside the rounded
matrix (`Xf`), and the exact joint record beside the f64 fields (Q16). The
analysis reads the exact form; the realizer reads the f64 form.

**What blocks output.** A checker or evaluator error (`E-*`) stops the
pipeline before realize, as today; those stages are fast. A review finding is
advisory and never blocks. If a later stage finds a defect for which no output
may exist, the pipeline discards the stages it ran in parallel. Ruling P3
decides whether the live preview still shows the last good render with the
error marked, or shows nothing. The recommendation is: the preview keeps the
last good render and marks it stale; a file export is withheld.

## 4. The approach, in order

Each step is measured against §1 before the next one starts.

1. **Instrument (step 0).** Each stage reports its time: an envelope field in
   the wasm results and `--timings` on the CLI. A corpus timing report, native
   and in headless Chromium, becomes a ratchet: a change that makes the p95 or
   a heavy-class budget worse fails it. Measure the appearance stack's bake
   here.
2. **Cheap wins.**
   - Cancel an in-flight build when a new edit arrives (a generation counter
     checked between stages; terminating a worker reloads the wasm, which is
     slow). The debounce is outside the target, so it stays a UX setting.
   - **Progressive render:** show the mesh untextured as soon as realize
     finishes, then the textures. Bake a preview raster first: the
     render-parity measurement found the bake size invisible at normal view,
     so a small preview bake costs little in quality. Refine it while the
     author is idle.
3. **Caches at the stage boundaries.** The IR is a pure value, so each stage
   is a function of its input, and its output can be cached by a content hash
   of that input:
   - a part's mesh, keyed by the hash of its IR subtree and the realize
     settings;
   - a material's bake, keyed by its texture tree, its charts and the bake
     size;
   - a review pair's verdict, keyed by the two parts' hashes.

   An edit usually changes one part, so most of the next build is cache hits.
   This needs a canonical IR (Q14 gives one for values) and stable part
   identity across edits.
4. **Parallel workers.** Parts realize independently, and materials bake
   independently, so a pool of workers can split them. Wasm threads need
   `SharedArrayBuffer`, which needs cross-origin isolation headers that a
   static host may not set; a pool of separate workers does not. Ruling P4.
5. **The heavy kernels.** SDF meshing and the per-texel bake get their own
   profiles and budgets: resolution tiers for the preview, and work that
   scales with the visible detail.
6. **Incremental compilation, if 1–5 do not reach the target.** A
   query-based compiler (each binding, part and file a memoized query with
   tracked dependencies) recomputes only what an edit reaches, also inside
   parse, check and evaluate. Step 3 already gives most of the win at the
   coarse boundaries; this step is for the remainder.

## 5. What the language already gives

- **The denotation is a pure value.** No stage has hidden state, so a cache
  key is a hash, and a cache hit is always correct.
- **Parts are independent until composition.** A part's mesh depends on its
  own IR subtree, its placement and its finish.
- **The exact layer and the canonical wire form** (Q13, Q14) make the hash of
  equal values equal.

## 6. Risks

- **Cache keys must cover every input.** A key that misses an input (a
  realize setting, an import's content, a target profile) shows a stale mesh.
  The ratchet must include a check that a cached build equals a clean build.
- **Per-part cost is not uniform.** One heavy part can hold the whole build.
  Step 2's progressive render shows the other parts first.
- **The browser is the measure.** Native numbers guide the work, but the
  target is in the IDE.

## 7. What this plan does not change

The denotation, the wire meaning and the realizers' outputs. Every step is a
change in WHEN and HOW OFTEN a stage runs, not in what it computes. A cached or
parallel build must equal a clean serial build bit for bit.

## 8. Rulings needed

| ID | Question | Recommendation |
|---|---|---|
| **P1** | The target: p95 of the corpus, in the browser, keystroke to first frame, < 1 s on a reference machine; heavy classes (SDF, large bakes) get their own stated budgets. | RULED, amended: from the end of the debounce; reference machine `phobos` (or `zebes`). |
| **P2** | Analysis runs beside the render on one exact arithmetic; no second float arithmetic (§3.1). | RULED (YES). |
| **P3** | A blocking defect found after the render started: the preview keeps the last good render marked stale; a file export is withheld. | RULED (YES). |
| **P4** | Parallelism by a pool of workers first; wasm threads only if the host can set cross-origin isolation headers. | RULED (YES). |
| **P5** | Order: instrument, cheap wins, stage caches, parallel workers, heavy kernels, then query-based incremental compilation only if needed (§4). | RULED (YES). |

## How this file retires

Each ruling goes to `DECISIONS.md`. When the ratchet shows the target met on
the corpus, this file moves to `agent-plans/completed/`.
