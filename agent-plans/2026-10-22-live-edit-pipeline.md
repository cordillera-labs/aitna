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
**Step 2 (§4 step 2, "Cheap wins") is BUILT 2026-10-24** on
`perf/pipeline-cheap-wins`: one compile for each edit (the build session,
`aitna_wasm::BuildSession`), the cancel of a stale build with ruling P3's
stale mark, and the progressive render. On `kalliope` the P1 p95 fell from
1.913 s to 0.878 s, under the 1 s target; the measurement is §2.2.
**The staged full bake (a follow-up of step 2) is BUILT 2026-10-24** on
`perf/bake-per-material`: the full stage bakes one material for each worker
message, so a new edit cancels a full bake between two materials. For
`solar_concentrator`, an edit during the full bake now draws its first frame
5.0 to 5.5 s later (before: 19.6 to 25.4 s); the measurement is §2.3.
**The first frame before the motion (goal of 2026-12-28) is BUILT** on
`perf/first-frame-before-tracks`: the measurement is §2.3.1.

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

### 2.2 The step 2 measurement (2026-10-24, `kalliope`, evidence only)

The browser report after each part of step 2, on the same machine, over the
same 307 programs in the same order, a 30 s limit
(`node ide/tools/pipeline-timings.mjs browser`). Each run served its own
bundle on its own port (RESEARCH, "The live-edit step 2": a server that
another checkout left on port 55190 answered the first two runs). The
"before" run is a clean build of `fa61524`. `corpus` is the P1 metric, the
first frame of the new mesh; `full` is the second number, the frame of the
full-quality GLB.

| Run | p50 s | p90 s | p95 s | p99 s | > 1 s | bake class p95 s |
|---|---|---|---|---|---|---|
| before (`fa61524`) | 0.206 | 1.045 | 1.913 | 18.949 | 33 | 4.685 |
| part 1, one compile (`1b99a1f`) | 0.209 | 1.043 | 1.983 | 19.520 | 30 | 4.290 |
| part 2, cancel and P3 (`6a31e78`) | 0.211 | 1.162 | 1.937 | 19.426 | 32 | 4.547 |
| part 3, progressive render (`8c47bfc`) | **0.203** | **0.398** | **0.878** | **4.021** | 14 | 0.709 |
| part 3, the full-quality frame | 0.209 | 1.085 | 1.945 | 21.741 | 31 | — |

`coral_heatsink` and `smoothmin_probe` time out in every row (the `sdf`
class); they count at 30 s.

- **Part 1.** The `evaluate` calls over the corpus fell from 3443 to 2426,
  and the `evaluate` self time from 19.9 s to 15.4 s. The percentiles did not
  move beyond the noise of this machine (a single program varies by up to
  ±30 % between runs). The compiles that remain are the per-key compiles of
  the coupled channels, which bind a different value each (RESEARCH). The
  part-1 run lost three programs (`console_deck`, `iris_vent`,
  `mining_crawler`) to a geometry-channel rebuild that cancelled the edit's
  build; part 2 fixes it, so its n is 299 again (2510 `evaluate` calls).
- **Part 2** changes nothing that this report sees: it opens each program
  once, so no build is ever stale. `ide/test/browser/live-edit.test.mjs`
  grades the cancel and the stale mark.
- **Part 3** moves the bake out of the first frame. The 40 programs of the
  bake class draw their first frame at p95 0.709 s (before: 4.685 s);
  `solar_concentrator` at 3.94 s (before: 18.95 s, now dominated by 26
  compiles: 3.45 s of `evaluate`). The preview bakes cost 4.6 s summed over
  the 40, the full bakes 57.5 s. The full-quality frame is where it was
  (p95 1.945 s); its p99 is 2.8 s later for `solar_concentrator`, which pays
  the preview, a third glTF parse and the idle check.
- **The preview size is 256 px** (`main.js`, `PREVIEW_BAKE_PX`): `texbake::PX`,
  the smallest size that the automatic rule chooses, so the saving falls on
  the per-texel atlas (up to 16× fewer texels than its 1024 cap). The
  render-parity measurement found the bake size at its noise floor at normal
  view, but it compared the automatic size with 2048, not with 256
  (TECH_DEBT, "The preview bake size is chosen, not measured").

The ratchet's metrics still read the first frame (`corpus_p95`); the `full`
row is reported, not gated.

**Native**, after step 2 (release CLI, `78fcb00`; the export makes one full
build, so only the key-compile memo reaches it): p50 0.007 s, p90 0.649 s,
p95 1.148 s, p99 5.780 s (step 0: 0.007, 0.646, 1.267, 5.889). The
`evaluate` share fell from 10.5 % to 8.0 % of the self time;
`solar_concentrator` takes 11.66 s (step 0: 12.39 s).

### 2.3 The staged full bake (2026-10-24, `kalliope`, evidence only)

**The change.** `BuildSession` has three new methods. `bake_begin` plans the
full bake and returns the number of stages. `bake_step(i)` bakes the rasters of
ONE material. `bake_finish` writes the GLB from the baked rasters. The IDE
(`main.js`, `sessionBakeFull`) sends one worker message for each stage, so
the generation check of the worker (`core-worker.js`, `sessionOp`) runs
between two materials. An edit now waits for at most ONE material bake.

- **The order of the stages is the order of the GLB writer**: parts in order,
  slots in order, the first slot of each material name. The order has no
  other use. The IDE shows the result only after `bake_finish`, and the
  result does not depend on the order (the test runs the stages in reverse).
  A "largest material first" order would win nothing without a partial
  display. A partial display needs a writer that accepts a document with
  some textures missing, which is a larger change (DEFERRED if wanted).
- **The result is the same bytes.** `bake_finish` equals `realize_full` for
  every program of the corpus on the `generic` profile
  (`tests/build_session.rs`), with the stages in reverse order. The stages
  move the work, not the result.
- **The size of a stage.** `solar_concentrator` has 76 stages. The largest
  two are 2.6 s and 2.4 s native (two tile bakes); the 24 atlas bakes are
  0.5 to 0.9 s. The finish takes 0.04 s. In the browser, a stage is about 3
  times longer than native.

**Measurement.** An edit to `solar_concentrator` (one `cyl` height) 2.5 s
after the preview frame, so during the full bake. The time runs from the
edit to the first frame of the new build; it includes the 0.4 s debounce.
`ide/dist` of `752b847` against this change, on the same machine:

| Run | edit to first frame, s | IR of the new build, s |
|---|---|---|
| before, run 1 | 25.4 | 19.2 |
| before, run 2 | 19.6 | 14.5 |
| after, run 1 | 5.5 | 0.32 |
| after, run 2 | 5.0 | not recorded |

Before, the new IR waited for the rest of the full bake, which was a single
wasm call. After, it waits for one stage. The first frame is then the cost of
a normal first frame of `solar_concentrator` (§2.2: 3.9 s to 6.6 s).

**The corpus report does not see this change.** It opens each program once,
so no build is ever cancelled. The runs of the staged build against `752b847`
differ by less than the difference between two runs of the SAME bundle:

| Run | first frame p95 s | p99 s | full frame p95 s | p99 s | bake after the first frame, s |
|---|---|---|---|---|---|
| `752b847` run 1 | 1.568 | 6.299 | 3.118 | 30.0 | 97.7 |
| `752b847` run 2 | 1.196 | 5.693 | 2.225 | 27.5 | 71.8 |
| staged run 1 | 1.853 | 6.573 | 3.200 | 30.0 | 104.3 |
| staged run 2 | 1.179 | 5.039 | 2.421 | 27.6 | 74.5 |
| staged run 3 (final code, with the payer fix) | 0.987 | 7.418 | 2.828 | 30.0 | 87.2 |

Run 1 of each bundle was the slower one. The machine has 4 cores and another
agent shares it, so the load differs from run to run. The p99 of run 3 is `weld_probe`, an `sdf` program
that the staged bake does not touch. The staged bundle matches the old one within that noise, run 2
against run 2 (first frame p95 1.179 s against 1.196 s). The tool prints the
HEAD of the checkout as its label, also for the old bundle, which it served
from a copy of the `752b847` build.

The browser test `an edit cancels a full bake between two materials`
(`ide/test/browser/live-edit.test.mjs`) grades the cancel: on
`tex_patterns_probe` the full bake takes 8.0 s, and the new first frame comes
7.0 s before the old full bake would have ended.

### 2.3.1 The first frame before the motion (2026-12-28, a 4-core container, evidence only)

**The change.** The IDE draws the first frame from the meshes at the rest pose
(`BuildSession::realize_rest`), and it asks for the motion after that. The motion is
the table that poses the coupled joints and the clip of the GLB. Both read one set of
joint rests (`anim::Motion`), which one compile makes for all keys where the clock
moves joints alone, also inside an instance (`compile::joint_rests`). Where that does
not hold, `motion_step` runs one compile for each worker message, and a newer edit
stops the rest. No clock of the corpus needs it.

**Measurement.** Headless Chromium with SwiftShader, each program in a fresh page. A
cell holds the range of two or three runs, or one run. "Motion" is the first frame that
the table poses; before the change, it was the first frame. The param change is one
slider to another value of its domain. Seconds. An example with no coupled joint has no
motion of its own.

| Example | First frame before | First frame | Motion | Param change: first frame before | First frame | Motion |
|---|---|---|---|---|---|---|
| `portal_harbor_crane` | 6.98-8.80 | 1.14-1.35 | 1.44-1.64 | 7.87-8.09 | 0.57-0.66 | 0.91-0.98 |
| `sensor_tower` | 8.83 | 2.39-2.99 | 2.61-3.27 | no param | | |
| `solar_concentrator` | 2.72-2.77 | 0.55-0.64 | 0.83-0.89 | 2.23 | 0.25-0.34 | 0.42-0.54 |
| `hexapod` | 0.39-0.44 | 0.16-0.18 | 0.18-0.31 | no param | | |
| `gear_spinner_beacon` | 0.31 | 0.35-0.37 | | 0.20 | 0.17-0.28 | |
| `gyro_gimbal` | 0.19 | 0.21-0.22 | | no param | | |
| `spectrum_ring` | 0.17 | 0.15-0.22 | | no param | | |
| `iris_hatch` | 0.14-0.16 | 0.17-0.22 | | 0.13 | 0.09-0.19 | |
| `chalice` | 0.14 | 0.12-0.15 | | no param | | |
| `hazard_bollard` | 0.07 | 0.07-0.13 | | 0.06 | 0.05-0.08 | |
| `faceted_gem` | 0.05 | 0.04-0.07 | | no param | | |

The light examples take the same time as before, inside the noise of this machine.

**`sensor_tower` is over 2 s, and its meshes take the time:** in the run of 2.99 s, 2.5 s
is the realize of 35 parts. `mast::mast` takes a third of it, and two equal cameras cost the
same boolean twice. Step 3 (a mesh cache by the hash of the part) removes the second
camera and most of a param change. A cold first mesh needs a faster boolean or
step 4 (workers).

**One compile is cheaper too.** The instructions of a parse and a compile (callgrind):
`portal_harbor_crane` 1297 M before and 601 M now, `solar_concentrator` 329 M and 215 M.
About a third of the rest is the round trip of a part through JSON (`serde`): the IR
holds each part as a JSON value, and the seat pass reads it back.

### 2.3.2 The mesh cache (2026-12-28, a 4-core container, evidence only)

The session build of the first frame (`realize_rest`) in Node, on the wasm of the
IDE. A cell holds two runs, in milliseconds. "Before" is the branch without the cache.

| Edit | Before | With the cache | Parts from the cache |
|---|---|---|---|
| `sensor_tower`, first build | 1829, 1769 | 1785, 1858 | 0 of 35 |
| `sensor_tower`, `alert` | 1508, 1488 | 193, 212 | 35 of 35 |
| `night_runner`, `paint_hue` | 1418, 1575 | 575, 605 | 63 of 63 |
| `night_runner`, a new `wheelbase` | 1370-1629 | 1361-1665 | 5 of 63 |
| `night_runner`, back to a `wheelbase` of 2 builds ago | 1370, 1372 | 588, 489 | 63 of 63 |
| `portal_harbor_crane`, `tower_height` | 335, 308 | 215, 202 | 109 of 116 |
| `portal_harbor_crane`, `portal_height` | 332, 254 | 348, 323 | 56 of 116 |

The cache does not make a first build faster, nor an edit that moves or reshapes most
parts. **The memory of the wasm instance:** `sensor_tower` 31 MB before and 39 MB with the
cache; `night_runner` 88 MB before and 181 MB after a series of `wheelbase` values, where
it holds three builds. The store itself holds 9.8 MB for `sensor_tower`, and 42.9, 85.8
and 118.4 MB for one, two and three builds of `night_runner`. Three full builds are about
129 MB, so the cap of 128 MB drops the oldest entries there.

The proof: 805 slider series (a, b, a, b) over 338 programs of the corpus and of the IDE
examples, where each build equals a build with an empty cache. The test drives 840 series
over 373 programs. The other 35 programs make no mesh: 24 parser cases, 3 library modules
and 8 flat corpus copies that find no library. The IDE examples hold their libraries, so
they cover 5 of the 8.

### 2.3.3 A part in its own frame (2026-12-29, the same container, evidence only)

The key of 2.3.2 held the place of a part. Now a part realizes in its own frame and the
key holds its shape (DECISIONS, "A part is realized in its own frame"). The first frame
build in Node, in milliseconds, medians of 3 to 9 runs in turn. Rows without a mark come
from a prototype with the same output; the two marked rows are from the final code.

| Build | Cache of 2.3.2 | Own frame |
|---|---|---|
| `hexapod`, first build | 1288 | 702 |
| `planetary_gearbox`, first build | 880 | 716 |
| `sensor_tower`, first build | 2164 | 1760 |
| `iris_hatch`, first build | 962 | 888 |
| `portal_harbor_crane`, first build | 714 | 619 |
| `solar_concentrator`, first build | 681 | 629 |
| `night_runner`, first build (final) | 1894 | 1867 |
| `hexapod`, `ride_height` | 1084 | 362 |
| `iris_hatch`, `housing_depth` | 495 | 228 |
| `portal_harbor_crane`, `portal_height` | 332 | 231 |
| `night_runner`, `body_width` (final) | 1561 | 1574 |

`night_runner` has few equal shapes, so it gains nothing. Its wasm memory after three
builds is 181 MB, and it was 188 MB.

### 2.4 Bundle size and the wasm profile (2026-10-24, `kalliope`, evidence only)

The IDE wasm bundle was 1.31 MB after brotli, against the soft budget of
1 MiB (1,048,576 B). A `twiggy` run found no embedded asset: the size is code
spread over `aitna_core`. This section asks what a smaller bundle costs in speed. The target of §1 is the first frame
under 1 s at p95, so the speed decides, not the download size.

**The variants.** Each variant builds from `86ae1f8` into its own target
directory and its own `ide/dist`. Every bundle goes through `wasm-bindgen`,
`wasm-opt -Oz` and `brotli -q 11` (`rust/aitna-wasm/build-wasm.sh`).

| | Profile | `opt-level` |
|---|---|---|
| A | `release` (control: no LTO, 16 codegen units) | 3 |
| B | `wasm-release`: fat LTO, 1 codegen unit | 3 |
| C | `wasm-release` | `s` |
| D | `wasm-release` | `z` |

**Size and build time** (a cold build on 4 cores, dependencies included):

| | raw B | after `wasm-opt -Oz` B | brotli B | against A | cargo build s |
|---|---|---|---|---|---|
| A | 6,529,736 | 4,969,003 | 1,312,961 | - | 92 |
| B | 5,451,706 | 4,503,411 | 1,241,766 | -5.4 % | 157 |
| C | 6,268,937 | 3,780,617 | 1,083,529 | -17.5 % | 108 |
| D | 6,534,766 | 3,116,125 | 937,466 | -28.6 % | 94 |

Only D is under the budget, and C is 3.3 % over it. The raw size does not
predict the final size: C and D are as large as A before `wasm-opt`, and
`wasm-opt -Oz` removes 40 to 52 % of them (RESEARCH, "The `opt-level` of the
wasm profile").

**Speed.** Five runs of the browser corpus report for each variant
(`node ide/tools/pipeline-timings.mjs browser`, 299 programs, a 30 s limit),
interleaved A B C D, A B C D, and so on. Each variant ran from its own bundle
on its own port. The classes of the two programs that time out (`sdf`) come
from a native report. The cells hold the median of the five runs, and the
range from the minimum to the maximum in brackets. Times are in seconds.

| Metric | A | B | C | D |
|---|---|---|---|---|
| first frame p50 | 0.237 (0.209-0.257) | 0.237 (0.204-0.271) | 0.252 (0.213-0.267) | 0.238 (0.216-0.265) |
| first frame p90 | 0.467 (0.395-0.568) | 0.489 (0.405-0.570) | 0.524 (0.408-0.670) | 0.532 (0.508-0.781) |
| **first frame p95** | 1.079 (0.991-1.212) | 1.298 (0.880-1.353) | 1.393 (1.013-1.459) | 1.385 (1.287-1.675) |
| first frame p99 | 5.078 (4.016-11.598) | 6.017 (3.903-9.013) | 6.899 (5.028-9.075) | 8.287 (7.422-9.832) |
| full frame p95 | 2.035 (1.943-2.937) | 2.190 (1.949-3.014) | 2.701 (2.245-2.989) | 3.658 (3.270-3.851) |
| full frame p99 | 26.4 (21.6-30.0) | 28.0 (21.5-30.0) | 30.0 (26.8-30.0) | 30.0 (30.0-30.0) |
| class `sdf` p50 (4 programs) | 4.165 (3.933-5.023) | 4.451 (3.903-5.735) | 4.356 (3.930-9.075) | 6.385 (5.991-8.709) |
| class `bake` p50 (40) | 0.246 (0.240-0.285) | 0.279 (0.245-0.309) | 0.285 (0.237-0.310) | 0.274 (0.247-0.303) |
| class `bake` p95 | 0.731 (0.669-1.064) | 0.835 (0.789-1.081) | 0.731 (0.730-1.141) | 0.737 (0.672-0.854) |
| `solar_concentrator` | 5.078 (3.764-11.598) | 6.017 (3.693-7.522) | 6.160 (5.028-8.101) | 8.287 (7.422-9.832) |
| stage split: `evaluate` | 20.6 (16.4-25.9) | 20.3 (16.1-26.5) | 24.2 (19.6-27.5) | 35.6 (33.1-39.9) |
| stage split: `realize` | 14.2 (13.0-17.1) | 14.3 (12.0-16.3) | 17.0 (15.3-19.3) | 23.1 (20.1-25.2) |
| stage split: `sdf` | 4.5 (4.1-5.2) | 4.9 (4.1-5.9) | 4.8 (4.1-9.4) | 6.8 (6.3-9.1) |
| stage split: IDE (`ide_other`) | 64.4 (54.7-70.3) | 65.3 (55.7-74.6) | 66.9 (54.7-71.3) | 59.8 (54.7-67.3) |
| bake after the first frame | 69.3 (61.0-72.1) | 71.3 (59.8-82.2) | 83.5 (72.5-93.9) | 101.9 (92.8-125.8) |

The stage rows are the self time summed over the 299 programs. `bake` is 0
in the first frame by design (step 2), so its row is the bake after the
first frame. The class `sdf` p95 is 30 s in every run (the two programs that
time out count at the limit).

**Wasm instantiate time**, with the download excluded (headless Chromium,
the bytes in memory, `WebAssembly.compile` and the `wasm-bindgen` start-up,
10 runs in each of 3 passes, median of the pass medians):

| | compile ms | compile and start-up ms |
|---|---|---|
| A | 14.7 | 20.1 |
| B | 13.7 | 18.1 |
| C | 12.5 | 17.0 |
| D | 10.3 | 14.0 |

The engine compiles the module lazily and tiers up after the start, so this
is the cost to the first call, not the cost of the optimised code.

**Where the noise is larger than the difference.**

- The machine drifts. Variant A alone shows an `evaluate` plus `realize` time
  of 29.8, 30.1, 36.2, 40.9 and 40.1 s over its five runs: +35 % with no
  change of code. The interleaving makes the drift hit every variant, but it
  widens every range above.
- A against B: every row differs by less than its own range. The ratio of
  `evaluate` plus `realize` to A in the same round has the median 1.04 (rounds
  0.94, 1.11, 1.06, 1.04, 0.84). The first frame p95 ratio has the median
  1.16 and the rounds 0.85 to 1.32. **B is not measurably different from A**
  on speed. The p95 difference in the table is inside the range of A.
- A against C: the rows `first frame p50`, `p90`, `class bake` and the IDE
  stage differ by less than the range. The `evaluate` plus `realize` ratio in
  the same round has the median 1.17 (rounds 0.96 to 1.37), and the bake after
  the first frame 1.21. C is slower by about 10 to 20 %, but one round in five
  shows it equal to A.
- B against C: the ranges overlap on every row. Do not state a difference
  between them from the percentiles alone.
- D against A: D is slower beyond the noise in the `evaluate`, `realize`,
  `sdf` and post-frame bake rows. The same-round ratio of `evaluate` plus
  `realize` has the median 1.75 and the range 1.34 to 2.15; every round is
  above 1.3. The first frame p95 of D (1.29 to 1.68 s) is above the whole
  range of A in every run.
- The IDE stage (`ide_other`, 54.7 to 74.6 s over all runs) does not depend on
  the wasm profile. Its range, 36 % from the minimum to the maximum, shows the noise floor of
  this machine.
- The p99 rows depend on two to four programs (`solar_concentrator` and the
  `sdf` class). One run of A has 11.6 s there. Do not read a p99 difference.

**Recommendation.** Ship B: the `wasm-release` profile with `opt-level` 3.

- B costs 5 % of the brotli size and no measured speed. Its price is the build
  time: 157 s against 92 s for a cold build of the wasm crate. The native
  `release` profile does not change.
- Neither `s` nor `z` reaches the budget at a price that §1 allows. C is still
  3.3 % over 1 MiB. D is under it by 10 %, and costs about 75 % of the
  `evaluate` plus `realize` time, a first frame p95 above 1.2 s in every
  round, and a post-frame bake 1.5 times longer. The first frame under 1 s at
  p95 is the target of this plan, and A already sits at 1.0 to 1.2 s on this
  machine in the report of a 299-program corpus.
- C is the middle case. It saves 13 % of the size of B (158 kB) and appears to
  cost 10 to 20 % of the compute. Ask for C only if a later measurement on the
  reference machine `phobos` shows its cost inside 5 %.
- The download happens once and the browser caches it. Every edit pays the
  compute. The budget is soft; the p95 target is the contract.
- The fixed budget is the wrong guard. The ratchet replaced it on 2026-10-25
  (DECISIONS, "The fixed wasm budget is replaced by a size ratchet"; TECH_DEBT,
  "The wasm bundle is large, and a ratchet guards its growth").

The profile change also lets `opt-level` change per variant without an edit:
`CARGO_PROFILE_WASM_RELEASE_OPT_LEVEL=s rust/aitna-wasm/build-wasm.sh`.
`AITNA_WASM_PROFILE` and `CARGO_TARGET_DIR` select the profile and the
output directory of the script.

**Method limits.** One machine (`kalliope`, 4 cores). The browser is the
snap Chromium. A bundle ran one corpus pass at a time, and nothing else ran
on the machine, but the drift above shows the machine is not a constant. The
`phobos` baseline does not exist yet (§4 step 0).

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
2. **Cheap wins.** BUILT 2026-10-24 (§2.2). The build also compiles once for
   each edit: the build session gives the IR, the tracks and every realize
   stage from one compile.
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
     settings (BUILT 2026-12-28 for the build session, with the whole input as the
     key; DECISIONS, "The mesh cache keys a shape by its whole payload");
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
