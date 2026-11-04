# Plan — the realizer port (client-side wasm geometry, no Blender)

**Date:** 2026-08-03
**Status:** SURVEYED; Part 7's Q-b..Q-f RATIFIED 2026-08-03 (`DECISIONS.md`,
"Realizer port: five Part-7 rulings ratified") — Q-a and the build order stay
open pending the Part 5 spike. The prior ratified decision this plan builds
on is `DECISIONS.md` "Geometry backend: a MESH kernel (`manifold`) + our
sampler + `gltf-json`" (2026-07-22, provisional-until-spiked). This plan
REFRESHES that decision's evidence, names the gaps it left open, and
proposes the entry gate and build order.
**How this file retires:** each Part below lands in `DECISIONS.md`
(ratified) or `DEFERRED.md` (parked with a trigger); the file then moves to
`agent-plans/completed/`.

**Thesis.** The IDE must realize a model client-side, in a wasm bundle, with
no Blender and no server geometry process (Alex, 2026-08-02 — the ruling that
retired the lean build tier). The Python reference realizes through Blender
(`aitna/bpy/realize.py`). The port's problem is NOT "pick a kernel" — that
decision exists. The problem is four named gaps the kernel decision does not
cover, plus a conformance instrument that must exist BEFORE any meshing code.

**Provenance.** Two survey passes on 2026-08-03: (a) a repo inventory of every
`Geo` node the dispatcher at `realize.py:1542` handles, what `test_geo.py`
asserts, and what Rust already has; (b) a web survey of the 2026 Rust/wasm
kernel landscape (crates.io API, GitHub API, upstream release notes — URLs in
Part 6). Corpus counts are greps over the 290 real-asset files
(`aitna/eval/programs` + `aitna/gallery`).

---

## Part 1 — what the reference realizer actually does (the surface to port)

Four buckets, by what each operation leans on:

1. **Pure math, portable now (much already ported).** `Xf`, `Prim`
   (`realize.py:554`, closed-form vertex generation), `Faces`/`Fill`/
   `Section`-bisect, `Revolve` sampling (Blender `SCREW` = rotate-and-stitch),
   `Sweep`/`Loft`/`Skin`/`Bridge` stitching (`realize.py:247-519`), `Fracture`
   cell construction, relief `MeshData` generation (ported: `relief.rs`), and
   ALL of `chart.py` (zero `bpy` imports; largely ported as `seat.rs`).
2. **Robust-topology algorithms to reimplement.** `Bevel`
   (`realize.py:689,717` — Blender `BEVEL` modifier / `bmesh.ops.bevel`),
   `Shell`/`Extrude` solidify (`realize.py:729,739`), `Hull` (convex hull).
   These are mesh-local MODIFIER algorithms, not CSG. No surveyed kernel
   ships bevel. Blender's implementations are GPL — a port must come from
   first principles or a permissive source (same class of constraint as
   `DEFERRED.md` "Geometry-kernel direction for mesh unwrap").
3. **CSG-kernel-bound.** `Op` union/diff/intersect (`realize.py:677`,
   Blender `BOOLEAN` solver `EXACT`), the 3-D leg of `_planar_boolean`
   (`realize.py:610`), `Fracture`'s per-cell intersect. This is the ratified
   `manifold` swap.
4. **SDF/voxel-grid-bound — the undesigned gap.** `weld … fillet:r`
   (`_sdf_close`, `realize.py:1352`), `smoothmin` (`_sdf_smin`,
   `realize.py:1387`), `Offset` on a closed Solid (`_sdf_offset`,
   `realize.py:752`), and the selective `_heal_sweep` voxel remesh
   (`realize.py:519`). All are hand-rolled Geometry-Nodes SDF pipelines.
   No ratified Rust design covers them. Manifold has `LevelSet` (SDF→mesh)
   but NO 3-D mesh offset (upstream issue #192, open since 2022) and no
   fillet.

Corpus pressure (of 290 real assets): `bevel(` 93 · `∪` 55 · `extrude(` 54 ·
`sweep(` 40 · `∖` 28 · `round(` 21 · `weld` 21 · `mirror(` 17 · `thicken(` 14 ·
`∩` 13 · `emboss`/`engrave` 12/11 · `revolve(` 11 · `shell(` 6 ·
`fracture(` 5 · `loft(` 4 · `smoothmin(`/`offset(`/`bridge(` 2 each ·
`hull(`/`fill(`/`skin(`/`section(` 0 (synthetic tests only — post-MVP).

**Reading:** bevel is the single largest coverage item, ahead of union. The
kernel choice does not touch it. Bucket 2 is the largest unbudgeted work item
in the whole port, and Part 5's spike must size it.

## Part 2 — the conformance instrument (build FIRST, before meshing code)

Two physical facts fix the instrument's shape:

- Blender stores mesh coordinates in single precision (devtalk, "Arithmetic
  types in Blender"). A differential against Blender-baked goldens cannot
  exceed ~1e-7 relative agreement, whatever kernel we pick.
- A different CSG kernel produces different triangulations by design
  (`DECISIONS.md` already declares bug-for-bug Blender triangulation a
  non-goal).

So the byte-exact tier ends at the sampler, and the mesh differential is an
ε-gate by necessity, not by choice. `test_geo.py` (85 tests, 294 assertion
sites) already asserts in exactly this regime: watertightness, island counts,
count orderings, volumes, rounded normals, raycast-vs-oracle within 2e-3
(`test_relief_fuzz`, `test_geo.py:3966`). ROADMAP Phase 3b names the metric
set: **volume, AABB, genus/component count, sampled nearest-surface distance
vs the Blender-baked golden, under a documented tolerance.**

**Proposed instrument** (in `ir_equiv`'s spirit — a ratcheted whole-corpus
matrix): `mesh_equiv.py` bakes each corpus asset once through Blender (golden,
committed or cached) and once through the Rust realizer, compares the metric
set per part, and scores PASS/SKIP/FAIL against a committed baseline JSON.
Movement is red in either direction. SKIP enumerates unported ops, so the
port's progress is measured the same way the evaluator's was.

**Status: the instrument is BUILT (2026-08-03).** `grammar_freeze/mesh_equiv.py`
bakes each of the 290 corpus assets through the Blender reference and commits
a METRIC VECTOR per part to `aitna/golden/mesh_equiv/` — one file per asset:
286 assets, 1527 parts, 0 ref-fail, 7 partial, 4 library modules with no
shape. The Rust side is graded through a specified `aitna realize --json`
contract that emits the RAW MESH; the metrics are computed Python-side from
it, so there is exactly one metric implementation and a divergence can never
be two implementations disagreeing. The CLI has no `realize` subcommand
today, so the committed baseline is all-SKIP (1527) — the port's progress is
that number falling, recorded by `--update-baseline` in the same commit as
the change that earns it. The gate needs no Blender; only the bake does.
Tolerances (volume 1e-4 relative, AABB 1e-5·diag, probe distance 1e-4·diag,
integer topology exact) are pinned in the baseline JSON and the gate refuses
an unre-pinned change to them. Two Part-2 claims are now measured rather
than assumed: the bake found Blender's EXACT boolean is NONDETERMINISTIC on
`fuel_depot`'s tangent cylinder∪cap union — the float metrics hold, the
integer ones flip — direct evidence for the ratified kernel swap, pinned in
`REFERENCE_UNSTABLE` (RESEARCH has the entry); and a full independent
re-bake reproduces every other golden exactly.

**Part 2 is COMPLETE (2026-08-03).** `rust/aitna-cli/tests/mesh_equiv_gate.rs`
— the twin of `ir_equiv_gate.rs` — landed with `aitna realize`. It runs
`mesh_equiv --gate` under `cargo test`, needs no Blender, and skips (does
not fail) when python3 or `grammar_freeze` is unavailable.

**Byte-exact sub-tier that survives:** the sampler. The wire carries exact
curve pieces; the canonical sampling recipe is spec text (`DECISIONS.md`,
"the line between an EXTENT and a SAMPLER"). Rust's sampler output must be
bit-equal to Python's — that differential is exact, and it is separate from
the ε mesh gate.

## Part 3 — determinism: the load-bearing risk is libm, not the kernel

Evidence (2026-08-03):

- Wasm 3.0 (2025-09-17) specifies a fully deterministic profile; f64
  arithmetic is bit-reproducible across engines. The one deliberate
  non-determinism is relaxed SIMD, which Rust emits only under an explicit
  `+relaxed-simd` target feature.
- Manifold v3.5.0 (2026-05-23) shipped cross-platform determinism with a CI
  determinism check (upstream releases, PRs #1606/#1623/#1594).
- The residual: transcendentals. `sqrt` is a wasm instruction (correctly
  rounded, safe); `sin`/`cos`/`atan2`/`hypot` are library code and differ
  between glibc, musl, and the `libm` crate. ROADMAP Phase 2 already names
  trig byte-exactness as the chief risk. It is THE determinism risk of the
  whole port.

**Proposed decisions to ratify:** (a) route every transcendental in both
front ends through ONE vendored implementation, gated by a probe, before any
kernel work; (b) build wasm with fixed-width SIMD on, relaxed SIMD forbidden,
single-threaded (no SharedArrayBuffer / COOP+COEP hosting constraint), with a
CI guard on the target features.

## Part 4 — the kernel evidence refresh (2026-08-03)

The 2026-07-22 decision named `manifold` via FFI and left a spike blocked on
cmake/emscripten. Two facts change that:

- **`manifold-rust`** (crates.io 0.9.2, 2026-07-23, Apache-2.0): a pure-Rust
  port of Manifold v3.5.0, listed in upstream's own README bindings table.
  Claims all 520 upstream tests pass with bit-identical results, validated by
  boolean-by-boolean trace comparison against the C++ reference; deps are
  only `clipper2-rust` (BSL-1.0) + `num-traits` (+ optional rayon, off by
  default, claimed determinism-preserving). Builds for
  `wasm32-unknown-unknown` with no emscripten and no cmake; live wasm demo.
  Risks: four months old, one author, 14 stars, 340 downloads — zero
  third-party battle-testing. The bit-exactness claim is CHECKABLE (Part 5).
- The FFI path (`manifold-csg` 0.3.3, Apache-2.0 OR MIT, same C++ kernel)
  remains the documented fallback if `manifold-rust` stalls: FFI for native,
  the upstream emscripten build for the browser — two builds, one meaning.

Alternatives re-checked and still rejected: `boolmesh` and `fidget` are
MPL-2.0 (file-level copyleft — same vendoring objection as Blender's GPL);
`csgrs` published version is BSP CSG (the coplanar failure class we already
hit) and its rewrite is unreleased; `truck-shapeops` is two years stale;
`monstertruck` claims fillets but is newer and less adopted than
`manifold-rust`; OCCT-in-wasm is ~4 MB brotli and has no Rust parity path.
Full B-rep and full SDF both re-found the language's meaning — `DECISIONS.md`
fixes Aitna's geometry meaning as mesh-boolean; that argument stands.

Industry read: every 2026 project with client-side browser geometry chose a
mesh kernel (OpenSCAD made Manifold its default backend in 2025; Blender
itself uses Manifold) or paid the OCCT wasm bill; Zoo/KittyCAD, which chose a
bespoke B-rep kernel, runs it server-side and streams video — the exact trade
this project refuses.

**Proposed narrowing to ratify:** keep the `manifold` decision; make
`manifold-rust` the primary candidate and the FFI binding the fallback.

## Part 5 — the entry spike (replaces the toolchain-blocked one)

The old spike needed cmake + emscripten. The new one needs only cargo +
`wasm-pack`/`wasm-opt`. Outputs, each a number or a diff, none optional:

1. **Parity check on the port's claim.** Build C++ Manifold v3.5.0 once (CI
   or any box with cmake), run both it and `manifold-rust` over a corpus
   sample of boolean trees, compare triangle-for-triangle. Until this runs,
   the crate's README is the only evidence.
2. **Native↔wasm determinism.** The same boolean tree on x86-64 native and
   in-browser wasm, bit-compared (relaxed SIMD off).
3. **Bundle size.** `wasm-opt -Oz` + brotli size of a realizer bundle with
   `manifold-rust` linked; state a budget. OCCT's ~4 MB is the ceiling to
   beat easily; the open question is 300 KB vs 1.5 MB.
4. **Bevel sizing.** Read one permissively-licensed bevel implementation and
   `realize.py`'s corner-termination notes; produce a work estimate for a
   from-first-principles port of solidify + bevel. If bevel's corner handling
   is genuinely intricate, it is bigger than the kernel choice — the plan
   must know before committing a build order.

## Part 5a — SPIKE RECORD (run 2026-08-03; scratchpad crate `manifold-spike`,
`repro.sh` reruns every measurement)

**Q-a verdict: YES, under two conditions, both ours to satisfy.** 25
scenarios (booleans, six coplanar classes, hulls, a 13-deep tree) against
upstream C++ v3.5.2 built locally: bit-identical on 21/25 and geometrically
identical on 25/25, GIVEN (a) f32-quantized input coordinates and (b) forced
per-operation evaluation. Causes are structural, not bugs: `from_mesh_gl64`
DOWNCASTS f64→f32 on import (`manifold_meshgl.rs:443`), and C++ evaluates
its CSG tree LAZILY with re-association while the Rust port is eager. The
two residual diffs are `volume()`'s `.abs()` and a quickhull emission order
— neither changes geometry. Crate suite: 521/521 with the C++-reference
submodule supplied (the crates.io tarball EXCLUDES those fixtures — 15
tests cannot run from the published artifact; vendor or CI-fetch the
submodule). One known open divergence upstream: `test_cpp_perturb3`.

**Integration hazards (each needs a gate in aitna-core):**
- Mesh I/O is f32 both directions whatever the type says; quantize
  deliberately and document it. Same precision regime as Blender — Part 2's
  ε reasoning survives unchanged.
- Weld tolerance is f32-derived: a 1e-9 gap welds shut, a 1e-6 gap does
  not (measured on a [-1,1]³ box).
- Errors are values, never panics (no panic on any malformed input tried).
  BUT three silent-wrong-answer classes: self-intersecting closed input is
  accepted with a wrong divergence volume; zero-thickness input returns
  NoError with 0 tris; coplanar `∩` returns a NON-EMPTY zero-volume shell —
  `is_empty()` is not an emptiness test, check `volume()`.
- `volume()` returns `.abs()` — it hides an inverted solid.
- `batch_boolean` is a naive left fold, NOT a batch: 144 disjoint cutters
  cost 2.5 s via batch vs 0.7 s sequential. Bevel needs its own
  cutter-merge strategy.
- API richer than assumed: `level_set`, `minkowski_sum/difference`,
  `slice`, `split_by_plane`, `refine_to_tolerance`, `ray_cast`, `min_gap`.
  Still no offset, no bevel.

**Determinism (output 2): native x86-64 and wasm-under-Node hashed
IDENTICAL** over all 25 scenarios — stable across repeats, processes,
opt levels, ±simd128, ±rayon. The wasm module imports NOTHING (no
host-float escape). Target features: default set, no simd128, no
relaxed-simd. **libm skew is real and measured**: sin/cos/tan differ from
glibc on 3–4% of a 4096-point sweep, atan2 on 19%, hypot 15% — all ≤1 ULP;
`sqrt` 0/4096 (wasm instruction). The trig-scenario hash match was luck
(π/16 multiples miss the skew set), not a property. Confirms Q-e's
vendor-libm-first ordering exactly.

**Size (output 3): ~78 KB brotli** for booleans+hull at opt-level=z;
**~147 KB brotli kitchen-sink** at opt-level=3 (raw 562 KB, before any
`wasm-opt -Oz`). Q-f's 1 MB soft budget cleared by ~7×. wasm speed ≈
native parity (0.163 s vs 0.15 s for the full scenario set).

**Bevel sizing (output 4): MEDIUM — Q-b stands, no reopen.** What Aitna
owes is thinner than Part 1 feared: `_bevel` sets only width/segments/
angle-limit (40°); `corner:`/`taper:` are checker-accepted but evaluator-
DROPPED today; 228 corpus call sites are 100% uniform-width, only 7
selective, none pass `segments:`; test_geo asserts face-count ordering
only. No permissively-licensed 3-D mesh edge bevel exists to borrow.
**Recommended route: cutter-CSG** — one wedge/rolling-ball cutter per
selected edge, subtract (union for concave); corner miters, termination
and cleanup fall out of the exact boolean. Flat faces survive exactly —
the SDF route is NOT viable for bevel (0.003 radii on order-1 parts ≈
1000³ voxels, and it destroys the flat faces `faces normal:` selection
needs across 54 files). Estimates: coplanar-region merge 2–3 d ·
extrude 1–2 d · thicken 2 d · shell <1 d · global bevel 1–1.5 wk ·
selective 2–4 d · `round(` ≈0. Bucket-2 total ≈ 3–4 weeks equivalent.

## Part 6 — proposed build order (after the spike, gated by Part 2's instrument)

1. `mesh_equiv` instrument + Blender-baked goldens + baseline (all-SKIP).
2. Vendored transcendental layer + byte-exact trig probe (Part 3a).
3. Prims + Xf + the sampler lathe/sweep/loft stitching (bucket 1 — pure math,
   moves the most corpus files per unit work with zero kernel risk).
   **DONE 2026-08-03** — `rust/aitna-core/src/realize.rs` +
   `aitna realize --json`. `mesh_equiv` moved **0 PASS / 1527 SKIP / 0 FAIL →
   926 PASS / 601 SKIP / 0 FAIL** (61% of every graded part), baseline
   re-pinned. Covered: all 11 prim kinds, `Xf` (with the reflection
   winding law), `Group` concatenation, `MeshData`, `Revolve`, `Sweep`
   along a `Path` rail, `Loft`, and the rig REST pose. Three landmines
   are in RESEARCH: the opposite ring phase of `create_cone` vs
   `create_circle`, the inward winding the `SCREW` lathe leaves, and the
   travel joint's exact-vs-polyline rest sample.
   **Two bucket-1 constructs did NOT close, for a structural reason:**
   `Sweep` along an `Edges` rail (10 parts) and `Bridge` (2 parts) both
   read the reference's exact mesh TOPOLOGY — Blender's `bm.edges` list
   and its n-gon faces — which the ratified decision declares a non-goal.
   They need coplanar-region merge first, so they move to step 5 beside
   bevel. `Skin`/`Fill`/`Hull`/`Section` have no `Geo` variant in
   `geo.rs` at all (zero corpus usage) and stay post-MVP.
4. Booleans via the ratified kernel (`Op`, `_planar_boolean`'s 3-D leg,
   fracture cells) — unblocks ∪/∖/∩ (96 asset-uses combined).
   **DONE 2026-08-03** — `rust/aitna-core/src/csg.rs`, the ONE site that calls
   `manifold-rust`. `mesh_equiv` moved **926 PASS / 601 SKIP / 0 FAIL →
   1006 PASS / 516 SKIP / 5 FAIL**. The seven-point integration contract is
   satisfied item by item, each named at the code that satisfies it.
   Three route decisions:
   * **The planar leg does NOT thicken.** The reference gives both coplanar
     operands 0.02 of thickness, runs the 3-D solver in general position,
     bisects the result back at the plane and re-fills the section. The kernel
     ships `CrossSection`, an exact 2-D polygon boolean (clipper2), so the port
     asks the 2-D question directly. Same set — the reference's slabs straddle
     the plane symmetrically, so its bisected section IS the 2-D boolean — with
     no slab thickness, no bisect and no re-fill.
   * **The n-ary fold is a sequential LEFT fold**, `((m₀ ∪ m₁) ∪ m₂) ∪ …`, the
     order the reference's `_join` accumulates in. `batch_boolean` is not
     called anywhere; `csg::fold_union` is the only n-ary entry point.
   * **No post-boolean cleanup pass.** The reference's `_clean_coincident`
     exists to fuse the coincident faces its solver leaves; the kernel does not
     leave them. The graded metrics did not ask for an equivalent.
   Two constructs are REFUSED by name rather than shipped, each with its
   evidence in RESEARCH: `Geo::Fracture{dist:voronoi|poisson}` (the reference's
   `_convex_cell` builds open cells and loses half the volume), and — not
   refused but reported — the five coincident-face-contact parts where Blender
   keeps two components and the kernel returns one. The second is a LIVE
   question for the coordinator: the port cannot match it by construction, and
   two of the five move `probe_dist`, which `REFERENCE_UNSTABLE` does not
   excuse as written.
5. Solidify + shell, then bevel (bucket 2, sized by spike output 4; bevel is
   93 assets and the largest single item). Coplanar-region merge is the first
   item here, and step 3 now also waits on it for `Sweep{Edges}` + `Bridge`.
   **The SOLIDIFY family is DONE 2026-08-03** — `rust/aitna-core/src/
   solidify.rs`: `Extrude` (with `thicken`, which the evaluator lowers to the
   same node), `Shell`, and the OPEN-surface leg of `Offset`. `mesh_equiv`
   moved **1011 PASS / 516 SKIP / 0 FAIL → 1172 PASS / 352 SKIP / 3 FAIL**,
   and to **1175 PASS / 352 SKIP / 0 FAIL** once the three were ruled on the
   same day (the reference fix and the one new pin below).
   Every rule is BLACK-BOX MEASURED off Blender 5.2, as ruling Q-b requires;
   the module docstring lists each measurement beside the case that fixes it.
   Three findings are in RESEARCH: `offset = 1.0` grows a shell OUTWARD (the
   reference's own comment says inward), even thickness weights each face by
   the TURN angle `|π − θ|` (every obvious alternative was measured and is
   wrong), and a triangulated cap breaks that weight unless the corners at a
   vertex are merged BY PLANE first — a first-order error, not a rounding one.
   The 3 FAILs were reference-side, both RULED same day (none was a port
   defect): `sensor_mast_array::mast` is a third instance of the pinned
   coincident-face union class (the cone base is tangent to the mast
   cylinder's top cap) — pinned; the two `cooling_towers::*__hazard_collar`
   parts hit the orientation-dependent planar-boolean winding — a REFERENCE
   bug, fixed at the source (see the P5a addendum below Part 6).
   Coplanar-region merge is still open for bevel; the local per-vertex merge
   `even_scales` does is not a substitute for it.
   **COPLANAR-REGION MERGE + BEVEL + `Sweep{Edges}` + `Bridge` LANDED
   2026-08-03** — `region.rs`, `bevel.rs`, `edges.rs`, `bridge.rs`.
   `mesh_equiv` moved **1175 PASS / 352 SKIP / 0 FAIL → 1425 PASS / 66 SKIP /
   36 FAIL**. The four bevel/edges/bridge SKIP blocks (279 + 10 + 2) are gone;
   the 66 that remain are the SDF bucket (`Weld` 46, `Smin` 6, closed-solid
   `Offset` 4) plus the refused `Fracture` cells (9) and two singletons.
   **The 36 FAILs are NOT signed off — see the residual list below.**
   * **The cutter-CSG route is REFUTED by measurement**, so the port does not
     take it. A size-2 cube at width 0.2 comes back with 8 corner TRIANGLES;
     the union of one half-space wedge per edge leaves the three chamfer planes
     meeting at a POINT, `0.87·w` away. Clipping the wedges at their end
     vertices changes nothing, because those planes lie outside the solid. A
     cutter route needs a per-VERTEX cutter whose geometry IS the corner
     polygon — so the constructive route is strictly less work and carries no
     kernel risk. RESEARCH holds the measurement.
   * Every rule in `bevel.rs` is a black-box measurement of Blender 5.2, as
     ruling Q-b requires: the corner formula `X = V + (w/S)(â + b̂)` with
     `S = n·(â × b̂)`; the terminating bevel's STOP POINT (the selective cube
     comes back as two octagons and no corner face); the GLOBAL clamp (a
     2-cube unioned with a 0.2-thick slab takes the slab's 0.1 everywhere);
     the round's circular arc and its spherical corner patch.
   * `region.rs` decides membership against a FIXED seed plane, never
     pairwise, so a curved surface cannot chain into one region at any
     tolerance.
   * `Sweep{Edges}` and `Bridge` close on the merge, as step 3 predicted.

**Part 6 step 5 residual — 36 FAILs, coordinator ruling needed.** They fall in
four classes, none of them a SKIP the port can honestly name:
   1. **The round's vertex patch (about 18 parts, `nautilus_ornament`'s eight
      chambers, `chalice::foot`, `scan_pylon_cluster`, `debris_field`,
      `hexapod`, `orbital_ring`, `wall_hook`, `dish_sensor_bowl`,
      `boundary_probe::nut_round`, `maintenance_gantry`).** MEASURED: Blender's
      ADJ vertex mesh at `segments = 4` is 19 points and 12 quads, ALL exactly
      `w` from the corner incentre — the port reproduces that SURFACE but not
      its PARAMETERISATION (three `3x3` blocks meeting at the sphere's mean
      direction; a Coons or a normalised-mean fit of the block centre both land
      ~1e-3 off Blender's `(0.878455, 0.878455, 0.966402)`). Two inscribed
      polygonisations of one spherical cap do not enclose the same volume, so
      the residual is a DENSITY choice: `segments`-deep leaves 1.6e-4 relative
      on the measured cube, `segments/2`-deep 5.0e-5. The port ships
      `segments/2`. Residuals are 1e-5..5e-4 relative in volume and up to
      3e-3 absolute in the sampled distances.
   2. **A chamfer on a BOOLEAN result (14 parts).** The chamfer is EXACT on
      every measured primitive case (cube, 8-gon and 48-gon lathes, the
      L-notch, the selective cube) and drifts by 1e-4..5e-3 relative on a
      union. A bisection on 2026-08-03 named the mechanism and moved two parts
      out of the class — `scan_pylon_cluster::dish` is a `shell`/boolean
      divergence that PRE-DATES the bevel (measured on the pre-bevel union),
      and `instrument_console::cabinet` is a zero-volume flat plate whose two
      loft profiles are coplanar, so it has no end cap to shrink. What remains
      is a TERMINATION difference: on `lib/turret::body` the two meshes agree
      on every vertex but two, where the reference stops the bevel at the
      corner where one face ENDS against another and the port insets it into
      the neighbouring face. TECH_DEBT holds the evidence and the exit.
   3. **`Sweep{Edges}` polyline SPLIT (2 parts).** The port assembles the same
      SET of segments; which maximal polyline each lands in follows CPython set
      order in the reference (RESEARCH already records this), and the split
      changes the component count and the end caps.
   4. **`Bridge` on a COPLANAR cap pair (1 part, `tank_bridge`).** The cap
      pick is a TIE there, and the flat band `bmesh.ops.bridge_loops` lays
      between two coplanar rims is not reproduced in detail. Volume and AABB
      agree exactly; one sampled distance does not.
   The baseline is DELIBERATELY NOT re-pinned: pinning it would record
   `FAIL 0 → 36`.
6. SDF trio (`weld fillet:`, `smoothmin`, closed-solid `offset`) via a small
   implicit+isosurface path (`fast-surface-nets` is MIT OR Apache-2.0 and
   maintained; Manifold `LevelSet` is the alternative). Decide whether this
   path's output sits inside or outside the ε-gate.
   **DONE 2026-08-05.** `rust/aitna-core/src/sdf.rs`: grid + per-column
   ray-cast winding sign + close/smin/offset, isosurface via
   `fast-surface-nets 0.2.1`; the reference's voxel/band formulas verbatim.
   INSIDE the ε-gate, per the docstring's reserved treatment: the
   discretization residue (6e-4..1e-2 rel volume) is pinned per part in
   `_SDF_WAVE` class S1. The wave also settled: weld is a `_join`
   CONCATENATION, not a union (RESEARCH; goldens pin the double-count; the
   port matches, and a weld operand of a kernel boolean becomes the
   fold-union of its leaves — `realize_boolean_operand`); two reference
   defects fixed at the source (`_sdf_smin` one-operand union + band
   truncation, 3992801; cavity-island winding through recalc, d068968,
   mirrored port-side in `csg.rs`); two reference artifacts pinned (S2/S3/
   S4) and one OPEN reference defect pinned S5 (`conveyor_curved` cleats,
   TODO). Corpus: 1510 PASS / 17 SKIP / 0 FAIL (the 182b1ce commit
   message says 1503 — an arithmetic slip; the pinned baseline is 1510).
   The 8 non-Fracture SKIPs were then root-caused (the Group-operand
   follow-up refuted the concatenation hypothesis by measurement): 7 are
   genuine LEAF defects (buoy_cleats' swept tube self-crosses — 87
   measured triangle-crossing pairs; mounted_bracket's bolt bevel
   self-intersects at the head/shank seam), 1 is f32 quantization at
   magnitude (yellow_super — RESEARCH). TODO holds all three.
   **Fracture closed 2026-08-05:** `_convex_cell` fixed reference-side
   (cap per cut), goldens rebaked, the Rust refusal deleted — 5 of 9
   PASS, the construction-vertex residue pinned (`_FRACTURE_WAVE`).
   Final: 1515 PASS / 8 SKIP / 0 FAIL; every remaining SKIP is one of
   the three leaf-defect classes above.
7. Post-MVP: `hull`, `fill`, `skin`, `section` (zero real-asset usage).
8. IDE cutover: replace `POST /api/glb` (`aitna/service.py:578`, Blender
   subprocess at `:278`) with the wasm realizer + `gltf-json` export.
   **DONE 2026-08-05.** `rust/aitna-wasm::realize_glb` (hand-emitted GLB —
   `gltf-json` rejected on measurement: fixed-shape document, serde_json
   already a dependency), per-part review envelope with named refusals;
   the IDE lazy-loads the module after first paint and `rebuildMeshes`
   prefers it, with `/api/glb` as the automatic fallback (imports, load
   failure, top-level error, `?server-glb`). Bundle 775,920 B brotli =
   74% of the Q-f budget, wasm-opt skipped (binaryen v108 corrupts the
   module — RESEARCH). Parity: 24 parts across 3 assets vs the CLI,
   positions inside the f32 cast. Parked: overlay import resolution,
   per-finish materials (TODO "wasm realizer: imports").

**P5a addendum (2026-08-03, post-fix):** the two `hazard_collar` FAILs the
solidify wave surfaced were a REFERENCE bug, fixed per the ratified
fix-the-reference-first policy: `_planar_boolean` wound its rebuilt profile
by world orientation, so a rotated copy could extrude the wrong way. The fix
(11 lines, `realize.py:658`) winds the profile to the operand surface's own
normal. Blast radius: 3 assets, 7 parts (`cooling_towers` collars,
`iris_hatch::blade_ring`, `nautilus_ornament` chambers 0/1/4/5 — the whorl
was a visibly broken staircase); every delta volume-invariant. Goldens
rebaked; both Blender suites green.

## Part 7 — open questions (Q-b..Q-f RATIFIED 2026-08-03 — see DECISIONS.md,
"Realizer port: five Part-7 rulings ratified"; Q-a stays LIVE)

- **Q-a — SETTLED BY MEASUREMENT 2026-08-03 (Part 5a): YES, conditional.**
  Bit-parity with C++ v3.5.2 holds given f32-quantized input and forced
  per-op evaluation; geometric parity 25/25. `manifold-rust` is the
  kernel; the FFI fallback stays documented but unneeded. Adoption
  conditions and the silent-wrong-answer gates are in Part 5a.
- **Q-b — RATIFIED.** Bevel/solidify from first principles, never from
  Blender source (GPL). Condition: reopens if the spike's sizing pass
  (output 4) comes back huge.
- **Q-c — RATIFIED.** SDF trio on our own grid + `fast-surface-nets`
  (MIT OR Apache-2.0), inside the ε-gate with its own documented tolerance.
- **Q-d — RATIFIED.** Metric-vector goldens (volume, AABB,
  genus/components, sampled surface distances), committed — not baked
  meshes, not a bake-on-demand cache.
- **Q-e — RATIFIED.** Both front ends vendor the Rust `libm` crate's
  algorithms for the functions the geometry uses; one deliberate regold,
  byte-exact probe first, before any kernel work. CPython's `math` cannot
  be normative — it delegates to the platform libm.
- **Q-f — RATIFIED.** ≤ 1 MB brotli, SOFT: the realizer bundle lazy-loads
  after the IDE interface is functional, so an overshoot is a reviewed
  finding, not a rejection.

**Spike toolchain note (this box, checked 2026-08-03):** `manifold-rust`
needs only cargo (wasm32-unknown-unknown target already installed). Missing
for the spike: `cmake` (C++ reference build for output 1 — g++ is present),
`binaryen` (`wasm-opt`) and `brotli` (output 3). `sudo apt install cmake
binaryen brotli` covers it; the determinism leg (output 2) can run under
Node, so `wasm-pack`/emscripten stay unnecessary.

Key sources: github.com/elalish/manifold (+releases, issue #192),
github.com/larsbrubaker/manifold-rust, github.com/zmerlynn/manifold-csg,
webassembly.org/news/2025-09-17-wasm-3.0, github.com/mkeeter/fidget,
github.com/virtualritz/monstertruck, openscad Manifold-default threads,
Blender devtalk "Arithmetic types in Blender".
