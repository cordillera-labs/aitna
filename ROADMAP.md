# Aitna — Roadmap (execution sequencing)

The **ordered plan** from where the port is today to the ratified end state: the
whole `.aitna → interactive in-browser model` pipeline running client-side in wasm,
with interactive editing. This file owns SEQUENCING and STATUS; the *why* behind the
destination lives in `DECISIONS.md` (see "Deployment target: a self-contained web
IDE", "The Typed IR is THE contract", "E-ANIM is the load-bearing invariant",
"Animation lowers to node-TRS + morph weights"). When a phase's rationale isn't
obvious, it points back there — this file does not re-litigate ratified decisions.

## The spine

```
.aitna ─▶ parse ─▶ check ─▶ compile_ir ─▶ AssetIR ─▶ evaluate ─▶ mesh/scene ─▶ GLB / three.js
         └─────────── Rust, byte-exact vs Python goldens ──────────┘  └── ε-equivalence gates ──┘
                                            AssetIR is the frozen handoff (IDE material targeting
                                            already reads it; interactive editing taps this seam)
```

Two agreed-but-unimplemented design changes cut across this spine and are
sequenced in `agent-plans/2026-07-23-sorts-and-recovery.md`: **straightness as a facet of `PATH`**
(so `slide` requires a straight rail and `segment(…)` is the checked coercion),
and **diagnostic recovery modes** (one evaluation semantics, two exit policies —
the prerequisite for incremental IDE editing). Both are normative-first:
reference + spec + goldens, then the port.

`AssetIR` is the backend-neutral contract. Everything LEFT of `evaluate` is
deterministic descriptor/float data → gated **byte-exact** against the Python
goldens. Everything from mesh baking RIGHT cannot reproduce Blender's CSG/bmesh
output bit-for-bit → gated by **geometric ε-equivalence**, per the ratified
`mesh == denote(ir)` within-ε principle (DECISIONS: "The Typed IR is THE contract").

## The verification-regime boundary (the load-bearing fork)

The byte-exact regime survives PAST the compile/eval boundary — because the
evaluator's output splits, and the split is NOT where you'd first guess:

- **Placement baking is still floats+transforms** → stays byte-exact portable.
  `chart.py`'s *analytic* `surface_chart`/`sample`/arc-length, and on-mount
  combinators (`grid/ring … on S of {…}` → `PartNode` `Xf` transforms). No mesh
  kernel is touched. Determinism risks: (1) SUMMATION — **match the reference's
  ACTUAL construct, do not blanket-apply anything.** CPython 3.12's builtin `sum()`
  IS Neumaier-compensated (verified: `sum([1,1e16,1,-1e16]) == 2.0`, not `0.0`), and
  every `chart.py` arc-length is a builtin `sum(seglen)` / `sum(per)` — so those
  MUST use `neumaier_sum` to byte-match; use a naive fold ONLY where the reference
  uses an explicit `acc += x` running-total loop. (2) new `atan2` / `hypot`, and
  CPython's SCALED `math.dist` algorithm — all bit-exactness-UNPROVEN, curved tier
  only (the flat tier is trig-free and sum-free: `sqrt` on a dot, already proven).
  See RESEARCH.md.
- **Mesh baking crosses the line** → byte-exact dies here, ε-equivalence begins.
  emboss/engrave → `MeshData` + `Op(diff …)` booleans, and curve→mesh tessellation
  (sweep/loft/revolve). Different CSG algorithm ⇒ different vertex order,
  triangulation, and boolean topology than Blender. The gate becomes
  volume/bbox/topology invariants + sampled surface distance under tolerance, and
  eventually golden *renders*.

**Design intent: push byte-exact as far as placement transforms (Phase 2) before
crossing into mesh baking (Phase 3).** It's free rigor we still have on that side of
the line; crossing early throws it away. Adopting the ε regime + picking the CSG
kernel is a deliberate Phase-3-entry pivot, not something a slice stumbles into.

## Status (2026-07-23)

- **Phase 1 COMPLETE (`e4e3d7e`).** parse → check → `compile_ir` → byte-exact
  `ir_wire` is ported and green; materials/finishes unified into the IR (v2); and
  region/selector finish targets have landed — both hazard_bollard gates are
  un-ignored + byte-exact, and ZERO `#[ignore]`d tests remain in `rust/`. The
  byte-exact IR/wire port (everything LEFT of `evaluate`) is feature-complete.
- **Phase 2 COMPLETE (`55ed82c`).** The full analytic chart tier is ported
  byte-exact: flat kernel + `@`-sample (`ff81b3e`), on-mount grid/linear (`5b13b71`),
  ring/radial (`70cceec`), curved hosts cyl/cone/sphere (`a72f5d4`), sweep
  ribbon/tube (`ec72175`), revolve+loft (`e748550`), caps/faces/tubular +
  selector_region planar/tubular finish targets (`55ed82c`). 52 eval_geo gates green;
  no analytic `not-ported` chart stub remains. The `hypot`/`math.dist` byte-exact
  boundary was CROSSED, not hit — CPython `vector_norm` ports 0-ULP (`vecnorm.rs`,
  RESEARCH.md `7eca573`). So the analytic tier reaches all the way to the mesh line.
- **KNOWN GAP (not a Phase-2 blocker): `scatter` is not in the IR.** `scatter … on S`
  is surface-charted but lives only in the realizer (`_call_scatter`), NOT in
  `expand.py`/`ir.py` — so its deterministic (seeded) placements never reach the
  `ir_wire`. This is the SAME shape as the old materials-not-in-IR issue; a future
  "scatter-into-IR" normative slice (reference + spec + goldens first) would fold it
  in. Flagged for a design call, not fixed autonomously.
- **Phase 3a COMPLETE (`02ee9b6`).** Relief MeshData GENERATION is byte-exact for
  BOTH disjoint marks (`b2c87ed`, tread_plate's 10 MeshData nodes) and interacting/
  overlapping marks (`02ee9b6`, the §3.9 2-D sweep-line arrangement + snap-weld). The
  arrangement was a byte-exact-limit CANDIDATE and HELD — the crux was Python
  banker's `round()` (`round_ties_even`) + dtoa correct-rounding for the weld/sort
  keys. The eval_geo evaluator-reach sweep reproduces all direct golden parts.
- **All stamp COMBINATORS ported byte-exact (`cdb3ec5`).** `STAMP_HEADS` (place/map/
  ring/radial/linear/grid/chain/scatter) + `mirror`, across chart-free-bare, on-surface,
  `place()`, and raw-geo→`Group` forms, each gated by a probe. This closed a real gap
  the earlier "exhausted" note missed: only the on-surface/`place` forms were gated;
  chart-free BARE `grid`/`radial`/`ring`/`linear`/`map`, `chain` (sequential AABB fold +
  cross-copy leaf-joint wiring), `scatter` (`_hash01` FNV-1a + `round_ties_even`), and
  the `Geo::Group` "stamp-as-value" variant were all unported. `scatter` turned out to
  be IN the IR (a `Group` of hash-placed `Xf`), not the normative gap earlier believed —
  a straight port. ZERO `#[ignore]`d gates remain.
- **CORRECTION — byte-exact parity is NOT confirmed (whole-corpus differential, `00f08d9`).**
  Earlier "exhausted / confirmed" claims were true ONLY for the ~36 curated goldens, which
  gave a FALSE all-clear. The new `grammar_freeze/ir_equiv.py` (reference `compile_ir` vs
  Rust `aitna compile` across all 232 corpus files) found: 5 PASS, 57 PROV-ONLY, 152 SKIP
  (unported tail), **60 structural FAIL**, 23 ref-fail. (That PASS 5 was a stale-binary
  artifact — the true figure was 6; the freshness guard landed later, with the ratchet.)
  The 60 FAILs cluster: dropped
  anchors ×20, instance/joint edge order+count ×21, finish-target component dropped ×8,
  joint axis/rest ×6+, relief-span probe artifacts ×2, singletons. The port emits PARTIAL
  output (not an error) on these, so they hid as green. Triage (real-bug vs unported-cascade
  vs probe-artifact) → `IR_DIFFERENTIAL_TRIAGE.md`. **Fixes landed (`dacc3c1`→`ccd8470`):
  FAIL 60→20** — RC1 anchors (@-derived face), RC2 part-owner edge order, RC4 finish
  targets, RC5 frame-member axis, RC6 `@axis` mount, each with permanent gates. Two
  findings reshaped the count: (a) RC3 instance-joint-membership edges were fixed
  byte-exact but revealed the ~11 instance/composite assets' real blocker is **C4
  seat-baking** (seated-instance `Xf(world_seat)` + `to:<inst>.<port>` in the seated
  frame — a large deferred slice); (b) RC7 was a MISDIAGNOSIS — the relief arrangement
  was always byte-exact; `strip_prov` just wasn't stripping per-face `spans` source
  positions (fixed in `ir_equiv.py`), which reclassified ~40 provenance-only diffs
  FAIL→PROV-ONLY. (Textures ARE byte-exact — full coverage minted green, `5048ff9`.)
- **TAIL-PORT CAMPAIGN COMPLETE (`a173ed3`→`8bd4195`). SKIP 150→37, FAIL 20→10,
  PROV-ONLY 100→248.** Landed in three waves, every slice gated by a minted probe and
  verified against the full battery before merge:
  · **raw-geo stamp bridge** — the `of`-in-static-geo bucket 27→**0**. `combinator_of` was
    gated on the closure body instancing a sibling sub-shape, so a combinator over RAW
    GEOMETRY never matched. One bridge; it was a prerequisite for **65 of the 150 SKIPs**.
  · `where` (a one-line no-op — it reaches neither `evaluator.py` nor `ir.py`), `fn`
    (closures; bodies evaluate in the DEFINING env), the `rect`/`circle`/`catmull`/`elbow`
    path family + the generic geo→`Path` joint rail, the 2-D profile prims, the symbolic
    geo-op nodes, `fracture`, `edges`, `∂`, `weld`, `segment`, `smoothmin`/`offset`/`emit`,
    scatter `poisson`/`voronoi`, distributed charted marks, the scalar math table.
  · **Two byte-exactness bugs found that were NOT port gaps**: (a) `pathmath` computed a
    naive `sqrt(Σ)` where the reference uses `math.dist`, and a naive norm where the
    reference's `sum()` is Neumaier — two divergent `sample_polyline`s existed and the
    travel sampler called the wrong one (~18%/~9% last-ULP divergence, wire-visible);
    (b) the IR wire's float formatting did not match Python `repr` (`pyjson.rs`). The
    second was invisible to `ir_equiv`, which byte-compared only for PASS and fell back
    to parsed-JSON for PROV-ONLY — so a formatting-only divergence silently demoted
    PASS→PROV-ONLY and never showed as FAIL. **That hole is closed**: `ir_equiv` now
    decides PROV-ONLY with a TYPED walk (raw number text + json type retained), so
    int-vs-float, bool-vs-int, ±0.0 and float SPELLING all reach FAIL; the counts are a
    committed ratchet (`ir_equiv_baseline.json`) enforced by `--gate` from
    `rust/aitna-cli/tests/ir_equiv_gate.rs`; and a stale Rust binary is refused
    (`grammar_freeze/rust_bin.py`). Sweeping the 248 PROV-ONLY shapes with the typed
    comparator found exactly ONE further real divergence — `hanging_chain`'s `0.0` vs
    `-0.0` mat4 element, pinned as an OPEN DESIGN QUESTION in `TECH_DEBT.md`.
- **C4a COMPLETE (`38aab3c`→`d51c1fe`). `ir_equiv` FAIL 10 → 0.** The mate solver,
  the world-seat DAG and the `Xf` bake are ported byte-exact. Whole-corpus
  differential, scoped state (`9b562bb`) → now: PASS 6 → 6, PROV-ONLY 248 → 301,
  SKIP 37 → 12, **FAIL 10 → 0**, ref-fail 28 → 23; structural parity holds on
  307/307 shapes Rust compiles. 603 Rust tests, 0 failures, **0 `#[ignore]`s**.
  Slices, in order: `seat.rs` (the mate primitives + `_attach_mat`), `_relieved`,
  three minted differential probes, the seat pass wired into `compile_static`, and
  the joint-`by:` mount desugar. The phase order is the contract and is not
  negotiable — parts → reliefs → attaches → fold `world_attach_mats` → bake `Xf`
  + write the seat back into `env` → joints → un-seat → finishes.
- **Three of the retired plan's load-bearing claims were DISPROVEN. Do not
  re-derive them.**
  · *"The 9 FAILs come free with the solver."* No. Every one of the ten seats an
    **instance**, not a direct part, by that instance's own port (`by:foot`), and
    nine then read a SECOND instance port as a joint target (`to:mast.top`,
    `to:head.tilt_ax`, `to:base.top.up`, `to:chest.track`) — which the plan's own
    table classified as C4b. What made it tractable is that the reference's
    `::`-namespaced anchor NODES ride the wire **un-posed** (`aitna/ir.py:850-871`),
    so no `_pose_rig` of the wire layer is needed: a value-level `PortRec` (the
    sub-shape's anchors keyed bare, posed by the pipe transforms and then by the
    seat) plus a per-member `Xf` bake covers it. That slice was ~740 non-comment
    lines of Rust — inside C4a's MEDIUM budget, not the LARGE C4b slice.
  · *"`cooling_towers` needs its own triage."* Done, and it was unrelated to the
    solver: grandchild (depth-2 nested-instance) finish propagation, where the port
    had only the first half of `evaluator.py:2588-2598` (21 finishes against the
    reference's 27). Fixed in `a4dbfb7`; recorded under DEFERRED.md's C6 entry.
  · *"FAIL is held at 10 by one PIN (`hanging_chain`'s `-0.0`)."* False.
    `KNOWN_DIVERGENCES` hits are excused before the FAIL bucket is formed
    (`grammar_freeze/ir_equiv.py:552`), so `hanging_chain` was never among the 10 —
    all ten were the mate cluster. It still fires, still lands PROV-ONLY, still
    undecided (TECH_DEBT).
  Mis-counted too: the `attach` SKIP bucket was **24** shapes, not 23, and the
  corpus carries **43** `attach` statements, not 42. Re-counting from the AST
  (`5ca516a`) moved five of the plan's seven per-form buckets and split a sixth:
  `to:(<planar …>) at:(u,v)` (3 statements, the only arm that reads `at:`) and
  `to:(<planar …> @ (u,v))` (13 — the largest target bucket in the corpus, and a
  Frame arm that never looks at `at:`) were listed as one. The moral for the next
  plan: count the corpus from the AST, not from a taxonomy.
- Residual unported tail (the 12 SKIPs): `attach` **8** — the whole of C4b, being 4
  stamped/instanced subjects (`_distribute_attach`) and 4 anonymous instance
  subjects; `Field`-head call **3** (cross-module `fn` — needs the module-`Env` /
  `base_dir` tier, `DEFERRED.md`); `of [list]` cycling **1** (`orbital_dock`'s
  `ring … of [nav_beacon, squat_beacon]`, which surfaces as
  `unbound name 'nav_beacon'`). Every other former SKIP bucket — `leg`,
  pipe-rhs/`panel`, `height`, `with`, stamp-closure-with-locals — closed during
  the campaign. C4b is scoped in `DEFERRED.md`, including one bail that is now
  stale and cheap to remove.
- **The gate battery grew with the epic.** Besides `ir_equiv`'s typed comparator /
  ratchet / stale-binary guard (above): diagnostic parity widened — the W tier from
  9 of 19 codes (filtered on BOTH sides, so a Rust over-emission was invisible) to
  all 19 unfiltered, and the I tier from 2 ad-hoc single-code count files to a
  generated `I_EXPECT` gating the whole 20-code tier (11 codes / 442 fires / 80
  assets live in the corpus), with `grammar_freeze/diag_surface.py` left behind as
  the standing every-code audit; see TODO.md for the E-tier remainder.
  `same_source_gate` went from 11 curated probes to the full corpus (272 sources),
  which is the only thing gating the STATEMENT layer. `_neg_08` is committed, so
  `conformance` pins 9 of 9 negatives.
- **Phase 3b is the real frontier — BLOCKED, needs you.** Boolean EXECUTION →
  render mesh is the ε-regime and is (a) toolchain-blocked (cmake/clang/emscripten/
  wasm-pack absent — see Phase 3 below) and (b) needs a DESIGN call on the ε-gate. The
  `manifold` kernel is ratified; its wasm/cross-platform-determinism spike is the entry
  gate and runs BEFORE any 3b code. This is where "the limit of what can be analytically
  proven byte identical" actually lands.

---

## Phase 1 — finish the IR/wire port  ·  byte-exact  ·  DONE (`e4e3d7e`)

**Goal:** zero Python `ir_wire` bytes the Rust port can't reproduce.
- Region/selector **finish targets** in `compile.rs::finish_target` (lateral
  cyl/cone/sphere + planarplane + named-surface resolution). No trig, no mesh.
- **Exit:** both hazard_bollard gates un-ignored + green; no golden regresses;
  strict-superset invariant holds both style modes.

## Phase 2 — chart analytic + placement baking  ·  byte-exact  ·  DONE (`55ed82c`)

**Goal:** port the part of the evaluator that stays float-deterministic, so it's
gated the cheap way before we cross the mesh line.
- Port `chart.py`'s analytic layer: `Chart` + `surface_chart` dispatch (flat tier
  first: `_flat_chart`, `_planar_on_solid`, `_axis_basis`, `_subrange`, `_side`,
  `Xf/Bevel` peel), then the curved tier (`_cylindrical/_conical/_spherical`,
  `_sweep_ribbon`, `_revolve_shell`, `_loft_ribbon`, `_section_frames`).
- Port the evaluator's **placement** baking: `_chart_frames`/`_chart_layout`/
  `_axis_positions`/`_layout_overflow` → `grid/linear/ring/radial … on S of {…}`
  bakes `PartNode` `Xf` transforms (the 12 keypad keys, etc.). Transforms only —
  NOT the relief mesh.
- Also port `@`-sample placement metadata (`ir.py::_sample_mount_basis`) already
  scoped as a small compile_ir slice.
- **New primitives required:** `atan2`, `hypot` in the Rust math layer; route every
  arc-length/centroid sum through `neumaier_sum`. Prove trig byte-exactness on a
  curved probe EARLY (this is the phase's chief risk).
- **Gate:** byte-exact `ir_wire`/postfreeze goldens — mint post-freeze twins for the
  on-mount fixtures (airlock_keypad grid is trig-free, do it first; then a
  `ring_on_face_probe`, then curved probes). Normative-first: goldens land in the
  Python reference + spec §3.8 BEFORE the Rust port, per DECISIONS.
- **Exit:** on-mount placements (flat + curved) byte-exact; keypad's `grid on
  keypad_zone` gated from source.

## Phase 3 — mesh kernel + relief/CSG baking  ·  ε-equivalence  ·  the pivot

**The phase splits 3a (byte-exact, NON-blocked) / 3b (ε, blocked).** The relief
`MeshData` in the `ir_wire` golden is a SYMBOLIC `Op(diff, host, MeshData)` tree —
the booleans are NOT executed in the IR. So:
- **Phase 3a — relief MeshData GENERATION.** `arrange.region_meshes` (§3.9, pure
  arithmetic, zero bmesh) + the evaluator's `MeshData`/`Op` relief wrapping →
  byte-exact symbolic geo, gated against the EXISTING `tread_plate` ir_wire golden
  (extend `eval_geo`'s `SUPPORTED_TAGS` to `MeshData`). NO manifold, NO cmake — this
  is still the byte-exact tier. Determinism watch: neumaier region sums + endpoint-
  exact welds (RESEARCH.md 1e-7 off-line hang). Do the disjoint-mark case first
  (tread_plate), then interacting/overlapping marks.
- **Phase 3b — boolean EXECUTION + tessellation → final render mesh.** This is the
  ε-regime and the ONLY part blocked: the ratified `manifold` kernel builds via CMake
  C++ (`manifold3d`/`manifold-csg-sys`) and a bounded build here panics at `cmake
  configure: not found`. Box has `g++` + `wasm32` target but lacks `cmake`, `clang`,
  `emscripten`, `wasm-pack` (the last needed for the native-vs-wasm determinism spike,
  the true entry gate). Provision those (via the VM bootstrap, not ad-hoc) — or pick a
  pure-Rust CSG — and DESIGN the ε-gate (volume / AABB / genus / sampled-surface-
  distance + tolerance) before 3b code.

**Goal:** produce real mesh geometry in Rust. This is where the verification regime
changes and the CSG kernel is chosen.
- **Decision at phase entry (do NOT defer into a slice):** the CSG/mesh kernel.
  DECISIONS names `manifold` (C++/wasm) as the candidate for the load-bearing risk;
  Rust-native CSG crates (e.g. mesh-tools and peers) are the alternative. Pick on:
  wasm size/perf, boolean robustness, determinism across platforms, and
  build/glue cost. Record the choice back into DECISIONS.
- Stand up the **ε-equivalence gate** BEFORE porting geometry: volume, AABB, genus/
  component count, and sampled nearest-surface distance vs the Blender-baked golden
  mesh, under a documented tolerance. This replaces byte-exact for everything
  downstream.
- Port emboss/engrave relief (`_relief_mesh`, `_disc/_quad_grid`, `_resolve_relief`/
  `_apply_reliefs`, `arrange.region_meshes`) and curve→mesh tessellation for
  sweep/loft/revolve. Close the checker's relief host-must-be-SOLID E-CAP gap.
- **Risk:** boolean robustness on real assets (co-planar faces, near-degenerate
  cuts). RESEARCH.md warns 1e-7 off-line welds hung the reference arrangement —
  the Rust kernel must be at least as robust.
- **Exit:** the gallery corpus realizes to mesh in Rust within ε of the Blender
  goldens; no Blender in the interactive path for geometry.

## Phase 4 — browser backend: GLB / three.js emit  ·  render-golden  ·  the payoff

**Goal:** the mesh/scene reaches the browser and animates client-side.
- Emit the ratified animation IR (DECISIONS: "Animation lowers to node-TRS + morph
  weights"): static meshes + rig manifest wire once; joints drive node-TRS with
  zero round-trips (E-ANIM makes this sound). Target GLB → three/threlte, and/or a
  wasm GLB producer.
- Wire the interactive-editing loop through `AssetIR` (the IDE's material targeting
  already lives here) — edit source → re-compile in wasm → re-realize only on a
  geometry-hash change, re-pose otherwise.
- **Gate:** golden renders + the pose loop running client-side; GPU/EEVEE parity
  spot-checks where a headless-GL limitation blocked earlier visual confirmation
  (TODO.md: travelling-trace glow).
- **Exit:** `.aitna` → interactive model in the browser, end to end.

---

## Phase 5 — budget-aware export lowering (static-merge pass)  ·  ε + render-golden  ·  post-payoff

**Status: the merge is BUILT and on by default (2026-12-31, `--merge parts|all|none`;
DECISIONS, "An export merges the copies inside a named part"). Atlases and budgets are open. Plan: `agent-plans/2026-08-18-static-merge-and-scene-budget-export.md`.**

**Goal:** a profile-gated export pass that makes compiled assets scene-budget
viable for real-time consumers, without touching the authored representation.
- Part-per-mesh GLBs blow a game scene's draw-call budget after a handful of
  assets — the acknowledged wall for code-native export generally, and unsolved
  by any system in the space. The fix belongs in the exporter because only the
  program still knows what moves.
- Merge by **rigid-motion group**, not by part: bucket geometry by (nearest
  animated ancestor node, material, render-state flags) and fuse within
  buckets. Liveness is DERIVED from joints/DOF/anim bindings (E-ANIM makes
  "nearest animated ancestor" well-defined at export), never hand-listed.
  Parts animated together still fuse: a wheel's spokes + hub sharing one
  material become one mesh under the wheel's spin node.
- Pass order is load-bearing: per-part UVs → atlas per bucket → fuse. Never
  unwrap a fused mesh (measured ~6× island penalty).
- Rides the ratified per-target-consumer-profile seam
  (`agent-plans/2026-08-06-target-consumer-profiles.md`); opt-in, never the
  default — single-asset export keeps the kit-of-parts structure.
- **Gate:** fused vs unfused render-golden equality in rest pose and across a
  pose sweep of every joint/DOF; per-fixture draw-call assertions; UV-island
  counts as a regression metric.
- **Exit:** a scene of compiled assets renders within a stated draw-call
  budget with all authored animation intact.

---

## Beyond the spine — verification surface (design threads, unsequenced)

**`agent-plans/2026-08-18-constraint-assertions-and-output-verification.md`**:
(1) constraint assertions — machine-checkable dimensional/structural specs
(anchor path + measure recipe + comparator + tolerance) authored in or beside
the program and checked against compiled output, with a four-way outcome per
constraint (passed / measured-fail / unaddressable anchor / missing artifact);
(2) a reference-free integrity lint for compiled output (watertight/manifold
census, joint axis-on-moving-part + collision-free sweep validity, primitive
residual). Neither gates the spine: the lint needs the Phase-3 mesh kernel,
the assertion checker needs Phase-4 export naming. Both are open-toolchain —
they verify programs and carry no data pipeline.

**`agent-plans/2026-08-18-parameter-space-sampling.md`**: a program with
declared geometry domains is already a procedural generator — sample the
declared ranges with a vector and realize; one program denotes a family of
assets, the vector (+ program hash) is the variant's reproducible identity.
Constraint assertions (above) act as the validity oracle via rejection
sampling; composes with the Phase-5 merge pass for scene population.
Near-free: domain expansion already exists (checker, IDE posing); the
sampler is that expansion plus a vector→value map. Its IDE surface — a generator panel
(per-param controls, seed/randomize, pin, variant gallery, variant-as-URL) —
is flagged as a **strong early-showcase candidate** (Alex 2026-08-18): thin
UI over the shipped static-IDE machinery, needs nothing from Phases 3–5,
gated only on fixing the plan's Q1/Q2 vector conventions.

---

## Cross-cutting invariants (hold in every phase)

- **Normative-first.** Any behavior/shape change lands in the Python reference +
  `spec/` + goldens BEFORE the Rust port. New fixtures are post-freeze twins.
- **Strict-superset checker.** `python_codes ⊆ rust_codes`, styles OFF and ON, stays
  green through all phases (DECISIONS: "The Rust checker is a STRICT SUPERSET").
- **IR wire is frozen + versioned.** A shape change bumps MAJOR + re-golds; additive
  fields bump minor and stay forward-compatible.
- **The regime boundary is a contract, not a convenience.** Byte-exact through
  Phase 2; ε-equivalence from Phase 3. Do not smuggle mesh-derived floats into a
  byte-exact gate, and do not relax a placement-transform gate to ε to dodge a
  determinism bug — fix the determinism (Neumaier / bit-exact trig) instead.
