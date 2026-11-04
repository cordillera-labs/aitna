# Resolution-invariant denotation — exact curves in the value layer, sampling in the realizer

**Status:** north star (§C) RATIFIED 2026-08-01, filed in DECISIONS.md.
**2026-08-15, Alex:** the wire principle is ratified in the same direction.
The wire represents the form ANALYTICALLY — exact primitives and
compositions, closed-form unless mathematics forbids a closed form — and
BACKEND-AGNOSTIC: no realizer's sample count, mesh detail, or capability
leaks into the wire. (Stated while approving the relief-finish spans change;
see DECISIONS, the relief-identity entry.) Alex's rider on §A.1: an
AUTHORED `segments:`/`cuts:` count is exact denotation — the author asked
for that faceted form — and belongs on the wire. The defect is only the
DEFAULT: a count the author did not write is a sampling decision, and the
wire must not present it as denotation. The implied wire shape is an
optional count — present when authored, absent when the realizer is to
choose n from the tolerance budget.
**Phases:** D1, D2, D3, D4, D5 (DONE-with-residue) and D6 DONE (D3 and D4 pending the owner's golden review). Riders 2, 3 and 6 ANSWERED; 1, 4, 5 open. The inventory GREW on 2026-08-13: `bevel`/`round` segments put a sample count on the WIRE itself (§A.1). The curve-family inventory and future targets (SVG, hyperbezier watch) are §F, filed 2026-08-15. Spawned 2026-08-01 by Alex's
redirect on the depth law's tier 2: *tessellation resolution is to become a
configurable render parameter* (previews vs final renders, per-backend styles).
A configurable resolution is only sound if the DENOTATION — values, charts,
placement, validity, the wire — never reads a sample count. Today it does, in
one structural place and many consumers.

## A. The structural fact

There is exactly one bottleneck: `_geo_path_pts` / `_prim_rim`
(`aitna/bpy/evaluator.py:1568`, `:1594`; Rust `chart.rs:802`, `:756`). Every
path-flavoured denotation — `@ t`, joint axes, travel paths, tube charts,
revolve shells, loft ribbons, tube caps — goes through it, and it returns a
POLYLINE with no curve identity attached. The fixed constants are therefore not
mesher details; they are the *definition* of "the curve" for the whole value
layer.

## B. The inventory (measured 2026-08-01)

Sampling sources and their DENOTATION-COUPLED consumers. The byte-pairing map
(every Python constant's Rust twins) is at the end — three-way for catmull,
because `sem.rs` carries an independent transcription.

| source | constant | denotation-coupled consumers |
|---|---|---|
| `circle` (`evaluator.py:939`) | seg = 48 | `@ t` frames; joint axis chord (`:5200` — degenerates to a ZERO chord on a closed circle); travel `JointNode.path` — the 49 samples ride the WIRE verbatim (`ir.py:1101`); mount basis (`ir.py:486`, `compile.rs:740`); tube chart `E_v` = inscribed 48-gon perimeter = 0.9992862·2πr (`chart.py:863`), which feeds `_axis_positions` → every mounted seat's v; `contains` / W-LAYOUT |
| `_prim_rim` (`evaluator.py:1594`) | disc 48 / ngon exact / quad exact | same set. ngon/quad rims are already exact polylines. |
| `catmull` (`pathmath.py:10`) | spp = 10 | all of the above via `G.Path`; I-TRAVEL-SEG (`checker.py:2844`) |
| `arc` value (`evaluator.py:1685`) | steps = 24 | all of the above |
| `arc` lint (`pathmath.py:66`) | n = 48 | I-TRAVEL-SEG reasons about a 49-point arc while the VALUE is 25 points — the lint and the value disagree today (see D1) |
| `elbow` fillet (`evaluator.py:1708`) | steps = 8 | all of the above; a quadratic Bézier's arc length IS closed-form |
| relief footprint probes (`evaluator.py:4102`) | k = 24 — **GONE, D6** | E-CAP validity and boolean grouping — the coincidence verdict was a direct function of k |
| `sustained_turn_fraction` (`pathmath.py:92`) | probes = 400 | I-TRAVEL-SEG |
| `_HOST_SEG` (`evaluator.py:3931`) | 48 | borderline: the mesher's facet count leaking into a mark's seat — the sagitta sink shifts placement by `R(1−cos(π/48))` |
| `bevel` / `round` segments (`evaluator.py:2387`, `eval.rs`'s shared arm) | 1 (bevel) / 4 (round) | **the WIRE ITSELF** — `Geo::Bevel { segments }` serializes the count (`{"$":"Bevel","segments":4,…}`), so every IR consumer reads a sample count directly. Added 2026-08-13, see §A.1 |

### A.1 `bevel` / `round` segments — a fixed COUNT where a tolerance belongs

Filed 2026-08-13 (Alex), after `round`'s default came up while adding `floor`/`ceil`.
`bevel` and `round` share one eval arm and emit the same node; the only difference is
the default cut count, `1` for a chamfer and `4` for a fillet. The count is not a
realizer detail — it is a FIELD OF THE WIRE:

```json
{"$": "Bevel", "child": {…}, "segments": 4, "sel": null, "width": 0.05}
```

The defect is not the number, it is that the number is RADIUS-BLIND. A 90° edge
filleted with n segments deviates from the true arc by `r·(1 − cos(45°/n))`, so a
fixed n holds the ANGLE and lets the ERROR scale with the radius:

| segments | facet angle | error | at `round(0.012)` | at `round(0.1)` |
|---|---|---|---|---|
| 1 (`bevel` default) | 90° | 29.3% of r | 3.5 mm | 29.3 mm |
| 4 (`round` default) | 22.5° | 1.92% of r | 0.23 mm | 1.92 mm |
| 8 | 11.2° | 0.48% of r | 0.06 mm | 0.48 mm |
| 16 | 5.6° | 0.12% of r | 0.014 mm | 0.14 mm |

The corpus hides it: 21 files call `round`, and the radii are small
(`round(chamber_fillet)` ×8, `round(0.012)`, `round(0.01)`), where 4 segments is a
quarter of a millimetre. At `round(0.1)` the same default is 1.9 mm and reads as
faceted on a close render.

**The fix this plan implies:** the count is a SAMPLING decision, so the wire should
carry the fillet's exact denotation (width + selector) and the realizer should choose
n from the resolution budget — `n = ceil(45° / acos(1 − tol/r))` holds the sagitta
instead of the angle, making a 0.5 mm fillet cheap and a 100 mm fillet smooth.
`segments:`/`cuts:` stays as the author's deliberate override, which is how a chamfer
(`segments:1`) is expressed on purpose rather than by default.

**Why NOT to just raise the default to 8 first:** it re-tessellates every filleted
solid in the corpus, moving `mesh_equiv` goldens across those 21 files — a reviewed
regen that has to be undone when the tolerance rule lands. Take it with the rest of
the sampling work.

Open with the rest of the phase list; nothing here is ratified.

REALIZER-ONLY (allowed to sample, off the change list): `realize.py` facet
counts, `_disc_grid`/quad-grid tessellation (builds `MeshData`, which never
reaches the wire), `_mark_poly_2d`, `_voronoi_coords`, preview poses.

Where closed-form exactness is IMPOSSIBLE: arc length / `@ t` inversion on a
cubic Catmull-Rom, and the turn integral over one. The seating plan's §F.9
pattern ([2026-07-31-seating-and-frame-consumers.md](2026-07-31-seating-and-frame-consumers.md)) applies:
fixed-NODE Gauss-Legendre quadrature + fixed-count Newton inversion — a
deterministic function of the source with a statable bound, trading a
sampling constant for a better-converging normative one. Everything else —
circles, arcs, ngons, quads, quadratic Béziers, the disc/rect footprint
coincidence test — is closed-form reachable.

## C. The design north star (for ratification)

1. **A Path VALUE carries its exact pieces** (line / arc / cubic, with
   coefficients); the sampled polyline becomes a realizer product, produced at
   the backend's chosen resolution. The bottleneck returns pieces.
2. **Denotation consumers read pieces**: closed forms where they exist;
   fixed-node quadrature (normative constants) where they do not.
3. **The wire carries curves, not samples**: `JointNode.path` (travel) moves
   from a 49-point polyline to the exact piece list — a wire-format change and
   a golden review, likely the largest single diff of the thread.
4. **Then, and only then, resolution becomes a knob**: a transpiler/render
   parameter (quality profiles) consumed exclusively by the realizer.

## D. Work breakdown (each independently falsifiable)

1. **DONE** (`84ba1ad`). **Bug fixes, independent of the design:** (a) the arc
   value-vs-lint constant mismatch (24 vs 48 — the lint's own contract,
   `pathmath.py:1-3`, says it must reason about the same curve); (b) `sector`
   has no rim branch despite its docstring — a sector spine silently returns
   `None` and `@ t` passes the base through unchanged (`evaluator.py:482`),
   Rust mirroring the omission.
   Landed as `pathmath.ARC_STEPS = 24`, single-sourced by the value
   (`evaluator.py::_call_arc`) and the lint (`pathmath.arc_points`'s bare
   default); Rust twin `pathmath::ARC_STEPS` + `pathmath::arc_points`, with
   sem.rs's independent `pm_arc_points` transcription deleted in favor of the
   shared function. Corpus measurement: 289 files, zero I-TRAVEL-SEG verdict
   flips at 24 vs 48 (none currently fire). The sector rim is the arc from a0
   to a1 at ARC_STEPS plus the two radial edges through the centre, u=0 at
   rim(a0); no corpus use of sector-as-spine exists today, so no golden moved
   (91/91 post-freeze goldens still match).
2. **DONE.** **Curve identity on `G.Path`** — pieces alongside the constructor;
   the bottleneck returns them; nothing reads them yet.

   **The representation.** `Path` gains `pieces`, an ordered list of four kinds
   (`geo.py`, `geo.rs::Piece`), each with its own natural parameter t ∈ [0, 1]:

   | kind | fields | who mints it |
   |---|---|---|
   | `Line` | `a`, `b` | `rect` (4), `polyline` (n−1), `elbow` (2, or the 2 legs), `segment` (1), quad rim (4), ngon rim (n), sector rim (2 radial) |
   | `Arc` | `center`, `radius`, `a0`, `a1`, `u`, `v` | `circle` (1 full), `arc` (1), disc rim (1 full), sector rim (1) |
   | `QuadBez` | `p0`, `p1`, `p2` (Bézier) | `elbow`'s fillet (1) |
   | `Cubic` | `c0..c3` (POWER basis), `end` | `catmull` (1 per span) |

   `p(t) = center + radius·(cos θ·u + sin θ·v)`, `θ = a0 + (a1 − a0)·t`: the
   plane rides as its two basis vectors, not as a normal, because a normal
   leaves the 0-angle direction undefined. Every constructor mints `u = +X`,
   `v = +Y` today — measured, not assumed: all path construction is in the
   canonical XY plane.

   **Power basis for `Cubic`, and why.** `catmull_rom` already evaluates in the
   power basis, so minting a piece copies coefficients instead of changing
   basis, and D3's derivative tests (step 8 of the seating plan reads `r'(v)`
   and `r''(v)` sign-constancy in closed form) read them directly. `end` is
   carried because `c0+c1+c2+c3` in floats is not the control point the span
   interpolates.

   **The fillet stays QUADRATIC.** Degree elevation to a cubic is exact in ℝ,
   but the elevated coefficients `(p0+2p1)/3` are not representable, so the
   cubic evaluation is not bit-equal to the Bernstein form the constructor
   samples — and bit-equality IS this phase's deliverable. One more kind costs
   less than a broken invariant.

   **The coherence invariant.** For every minting constructor, `pts` is EXACTLY
   the sampling of `pieces` at today's constants — bit-equal
   (`struct.pack`/`to_bits`), not approximately:
   `test_eval.py::test_path_pieces` (24 assertions) and
   `chart.rs::piece_coherence` (11 tests). The shared sampler is TEST-ONLY in
   both front ends (it becomes the realizer's sampler in D5). Its convention:
   each piece samples inclusively at t = i/n and a following piece drops its
   first sample; `Line`/`QuadBez`/`Cubic` PIN their endpoints, so a piece ends
   ON the point it interpolates rather than on the rounding of its own
   polynomial at t = 1. This is what makes D3 safe — the before/after
   equivalence is already machine-checked at the representation level.

   **Pieces are LOCAL and off the wire.** A transform stays an `Xf` wrapper;
   `_geo_path_pieces` / `chart::geo_path_pieces` return `(pieces, mat)` and the
   consumer composes. `Path.pieces` carries `metadata={"wire": False}`
   (`geo_to_json` skips it) and `#[serde(skip)]` — no golden moved anywhere.

   ONE HOLE, deliberate: the `sweep … along <rim>` rail rebuild
   (`evaluator.py::_call_sweep`, `eval.rs`) makes a `Path` from world-baked rim
   points and mints NO pieces, because baking is exactly what §E.6 defers.
3. **DONE (pending the owner's golden review).** **Exact extents and `@ t`.**
   The arithmetic is `spec/aitna_operational_semantics.md` §3.7.1 "Exact curve
   arithmetic" — normative down to the arithmetic order — implemented by
   `aitna/bpy/curve.py` and `rust/aitna-core/src/curve.rs`. Closed forms for
   `Line` / `Arc` / `QuadBez` (with two exact componentwise-zero degenerate
   branches); composite Gauss-Legendre for `Cubic`, 5 nodes per panel over
   `K = 24` panels, the nodes DERIVED from integer literals and `sqrt` rather
   than transcribed; a fixed 8-step safeguarded Newton for the inversion.
   Rider §E.2 is answered with measured bounds (below).

   Consumers moved: the chart EXTENTS (`_sweep_tube_chart` `E_u`/`E_v`,
   `_sweep_ribbon` `E_u`, `_revolve_shell` `E_v` + `rmin`/`rmax`,
   `_revolve_end_cap` both, `_loft_ribbon` `E_u`), `@ t` (`_ev_At`,
   `_sweep_end_cap`, the travel joint's pose and its distance-typed `plen`), the
   joint-axis chord, and the mount basis `plen`/tangent.

   **The line this phase draws.** An EXTENT is the denotation and goes exact; a
   chart's INTERIOR sampler (`rail_at`, `sec_at`, `mer_at`, the loft ribbon's
   `samp`) keeps walking the sampled polyline, because it has to land on the
   realized mesh and the realizer still tessellates at the D2 constants. The
   residual between the two is the chord defect of those constants (0.0714 % on
   a 48-segment circle) and it goes to zero as D5's resolution parameter rises —
   which is the property the thread exists to buy. Carried in TECH_DEBT with D5
   as its exit.

   Corpus fallout (294 files, before/after IR wire): 14 files, 21 field paths,
   **zero structural or non-numeric changes**. Four classes and nothing else —
   travel `axis`/`pivot` (the `@ t` tangent, now the true tangent instead of the
   containing chord; max 0.057 absolute on a unit vector), seat pose matrices
   (the extent shift; max 6.4e-5 relative), the mount basis (1.9e-16 relative),
   and one distance-typed travel `rest` (1.8e-4 relative). `rigmath_golden.json`
   did NOT move — the rig pose contract is unchanged.
4. **DONE — golden review PASSED (Alex ratified the 3.0 bump, 2026-08-02: exact
   is what the wire is for).** **The wire carries curves.**
   `JointNode.path` — a sampled polyline — is REMOVED; `JointNode.path_pieces`
   carries the travel rail's EXACT curve in WORLD space, as tagged geo pieces.
   Wire **3.0**: a MAJOR bump, because a v2 reader given a v3 wire finds no
   `path` and poses every travel joint at the IDENTITY (the reasoning is in
   DECISIONS, "D4's wire form"). The mount basis needed no change — it was
   already a derived scalar and vector, moved to the exact curve in D3.

   **The canonical sampler became spec text.** §3.7.1 gains "Canonical
   sampling": the per-piece counts (Line 1, Arc 48 on a full turn else 24,
   QuadBez 8, Cubic 10), the junction rule, the endpoint pinning, and the
   `Arc` angle's multiply-before-divide order. D2's test-only sampler is now
   `curve.sample_pieces` / `curve::sample_pieces`, driven by the coherence
   suites in both front ends and ported to JS as `pose.mjs::samplePieces`.
   `rigmath`, `render.py`'s travel driver, `realize.py` and the IDE all read
   pieces and sample canonically.

   **Measured fallout.** 103 wire goldens changed — 98 by the version line
   ONLY, 5 by the version line plus the path field — and **zero** other
   structural or numeric change. `rigmath_golden.json` did not move. Over the
   corpus, all 25 travel rails and all 434 spine reads sample BIT-EQUAL to the
   pre-D4 polyline, under both orders (bake-then-sample and
   sample-then-transform). `check_path_migration`
   (`test_ir_wire_postfreeze.py`) holds the pre-D4 polylines and pins that
   equality permanently.

   ONE HOLE, inherited from D2 and unchanged: the `sweep … along <rim>` rail
   bake mints no pieces, so a travel joint on one takes the §E.6 fallback — the
   sampled polyline written as one `Line` per span. No corpus program reaches
   it.
5. **DONE-with-residue.** **The knob**: `realize.py` gains `Quality` (a named
   tessellation multiplier) and `set_quality(name, tess_scale)`. Three published
   profiles — `preview` (0.5×), `standard` (1.0×, TODAY's constants exactly),
   `fine` (2.0×) — plus the `tess_scale` escape hatch, layered on top. The CLI
   surface: `aitna/bpy/render.py --quality NAME --tess-scale F` (the inside-
   Blender entry) and `aitna/bpy/transpile.py` passing both through (the
   outside driver). Flag naming is PROVISIONAL, pending the owner — it is a
   UX surface, conservatively implemented and revisable.

   **What the profile scales, single-sourced:** `realize.py`'s own facet
   constants (`_CYL_SEG`, `_SPH_SEG`, and every `_bm_cone`/`_bm_disc`/
   `_bm_annulus`/`_bm_sector` default, plus `Revolve`'s SCREW `mod.steps`) via
   `_scaled(n) = max(3, round(n * mult))`; and — new this phase — the polyline
   the REALIZER meshes for a `G.Path` value (`_extrude_wall`, `_profile_section`,
   `_open_profile_obj`, `_bm_sweep`'s rail, `_profile_loops_3d`), read from
   `path.pieces` via `curve.sample_pieces` at a per-piece count scaled by the
   profile — `Line` stays at its canonical 1 (a straight edge gains nothing from
   extra colinear points), curved kinds (`Arc`/`QuadBez`/`Cubic`) scale. At
   `mult == 1.0` every scaled count equals the canonical one, and D4 already
   measured `curve.sample_pieces` at canonical counts bit-equal to `path.pts` —
   so the default profile reproduces today's mesh exactly, by construction, not
   by a second code path kept in sync by hand.

   **One HARD-RULE landmine found and closed.** `evaluator.py::_faces_count` /
   `_edges_count` (`map (faces s)` / `map (edges s)`) realize a solid to COUNT
   its topology and size a `Group` — a DENOTATION read that happens to go
   through the realizer to get it. Left alone, a `Group`'s LENGTH would become
   a function of `--quality`. Closed with `realize.canonical_quality()`, a
   context manager pinning `mult == 1.0` for the call's duration; both call
   sites use it. Verified directly (not just by absence of a corpus hit): a
   `cyl`'s face count is 50 at preview/standard/fine alike, `with` the guard in
   place, in a probe run under Blender.

   **The residue — chart interior samplers, deliberately NOT touched.** Before
   this phase, `chart.py`'s `rail_at`/`sec_at`/`mer_at` and the realizer's own
   mesh read the SAME fixed constants, so a mounted part's computed pose and
   the mesh under it came from the identical polygon. This phase's hard rule —
   nothing denotation-coupled reads the profile — keeps the chart samplers
   fixed, so that coincidence now only holds at `--quality standard`. Narrowed
   in `TECH_DEBT.md` ("A chart's EXTENT is exact; its interior sampler still
   walks the polyline") rather than retired: rider 4 (`_HOST_SEG`'s sagitta
   sink) has to land first, as its own mark-seating decision, before the two
   samplers can safely share a resolution.

   **Byte-identity proof (default output, no flag).** `--quality standard
   --tess-scale 1.0` (today's implicit behaviour) reproduces every constant
   exactly: `round(48 * 1.0) == 48`. Measured directly (Blender headless, no
   flags vs explicit `--quality standard --tess-scale 1.0`), vertex count +
   face count + a sorted-multiset SHA-256 of every vertex coordinate, on
   `duct_elbow.aitna`, `chalice.aitna`, `guard_rail.aitna`, `travel_probe.aitna`:
   IDENTICAL on all four. `aitna/bpy/test_geo.py`: 166/166 passed, unchanged.
   (One corpus asset, `fastener_rail.aitna`, was found to have PRE-EXISTING
   vertex-order/position nondeterminism across repeated builds AT THE SAME
   quality — unrelated to this phase, not investigated further here, swapped
   out of the proof set for `guard_rail.aitna`.)

   **The invariance proof (the thread's point).** IR compiled (`ir.compile_ir`
   → `ir.asset_to_json` → SHA-256) at `preview`/`standard`/`fine`, alongside a
   mesh build at each, for four curve-heavy corpus assets:

   | asset | category | IR hash | verts (preview/standard/fine) |
   |---|---|---|---|
   | `duct_elbow.aitna` | tube mount (sweep) | fixed | 256 / 496 / 976 |
   | `chalice.aitna` | revolve | fixed | 312 / 624 / 1248 |
   | `guard_rail.aitna` | swept rail (all-`Line` pieces) | fixed | 96 / 96 / 96 |
   | `travel_probe.aitna` | travel rail | fixed | 8 / 8 / 8 |

   The IR hash is IDENTICAL across all three profiles for all four assets — the
   knob turns, the denotation does not. `duct_elbow` and `chalice` show the
   mesh moving with it (roughly halving/doubling, since their profiles carry
   `Arc`/`Cubic` pieces). `guard_rail`'s sweep rail is `polyline`-built — all
   `Line` pieces — so its canonical count (1) never scales; its vertex count
   holding flat at 96 is the CORRECT reading of "a straight edge gains nothing
   from resolution," not a miss. `travel_probe`'s `car` is a bare cube parented
   to a travel joint; travel pose sampling reads `curve.sample_pieces` at its
   OWN canonical count always (`render.py::keyframe_joint`, unaffected by
   `set_quality` by construction — it never calls into `_mesh_pts`), so neither
   its IR nor its mesh was ever going to move.

   **Rust scope: measured, not assumed.** `rust/aitna-core` has no mesher at
   all — `relief.rs::HOST_SEG` is the ONLY realizer-shaped facet constant on the
   Rust side, and it exists to mirror `evaluator.py::_HOST_SEG` for the mark
   sagitta sink (denotation-side, rider 4, untouched this phase). Nothing in
   Rust builds a `bmesh`-equivalent output, so there is nothing for this phase
   to parameterize there; scoped out with this note rather than assumed.
6. **DONE.** **Relief footprint classifier** rewritten on closed-form
   coincidence (`evaluator.py::_fp_relation`, `relief.rs::fp_relation`). No
   probe count enters any verdict.

   **The lattice as found** — `disjoint` | `a_in_b` | `b_in_a` | `straddle` |
   `coincident`, over disc and quad footprints, with exactly TWO consumers, both
   in `_apply_reliefs`: `== "coincident"` raises E-CAP and drops a mark, and
   `!= "disjoint"` groups two marks into one arrangement. The three containment
   verdicts are therefore INDISTINGUISHABLE downstream; they survive because the
   tests and `fuzz.relief_relation_audit` assert them.

   **The predicates.** A face gate on the normals (unchanged) comes first. Then
   the pair reduces to 2-D when the two normals are BIT-EQUAL — measured: 730 of
   the 730 corpus pairs that pass the face gate. The plane offset rides as a
   constant height compared against `ztol` (the exact-zero test on it is a
   landmine — RESEARCH). Containment and disjointness read the exact extremes of
   `_fp_side`'s distance over each outline (a segment's min/max to a point, a
   rim's `||c| ± r|`, Liang–Barsky for outline-meets-rectangle). Coincidence is
   "the outlines RUN TOGETHER over the whole stretch where they pair up" — the
   only constant-free reading (RESEARCH: a positive-length run in a band of
   positive width catches every transversal crossing). Non-parallel planes carry
   no 2-D relation: clear of each other's slab is disjoint, otherwise an
   interaction, never a refusal.

   **Boundary conventions, now exact.** Tangency is a straddle — internal or
   external, the rims meet at one point, so nothing runs together and no
   containment holds by more than the band. A crossing is a straddle at EVERY
   angle. A near-parallel edge pair inside the band IS coincident (an exact
   parallelism test would have missed it). A zero-size footprint never runs
   together with anything.

   **Corpus measurement:** 292 files, 2364 `_fp_relation` calls, verdicts
   IDENTICAL before and after (2342 disjoint / 13 straddle / 9 b_in_a; the
   corpus mints no coincident pair). Zero realized-geometry change follows by
   construction. `fuzz --relations`: 800/800 manufactured seam configs correct.
   Suites: run_tests 604, test_eval 963, geo 166, rigmath, ir_wire 12/12 +
   91/91 post-freeze, cargo test 409+183+…, clippy clean, same_source_equiv
   clean.

Step 8 of the seating plan (the depth-law tier 2, drafted 2026-08-01) binds to
exact PIECES already and is sequenced to land on phase 2's foundation — or
before it, if it stays silent on extents.

## E. Open questions

1. Golden fallout strategy for phase 3: one big reviewed regold vs staging
   exact-extents behind the wire minor bump.
2. **ANSWERED in D3, filed in spec §3.7.1.** Composite Gauss-Legendre, 5 nodes
   per panel, `K = 24` panels per cubic piece, no early exit; 8 safeguarded-Newton
   steps for the inversion. Measured over the 107 distinct cubic pieces the
   corpus evaluates, against the same rule at 1024 panels: worst RELATIVE error
   3.5e-12. The sweep — `K = 8`: 2.2e-8, `12`: 2.9e-10, `16`: 5.2e-11, `24`:
   3.5e-12, `32`: 2.4e-13 — is in the spec. The inversion residual reaches the
   quadrature floor by 6 steps and does not move after, so 8 carries two steps of
   margin. The 5-node constants are DERIVED from integer literals and `sqrt`,
   never transcribed, so the two front ends cannot drift on a pasted digit — a
   choice worth keeping for any future quadrature.
3. **ANSWERED and LANDED in D4.** Pieces only; the canonical sampler is spec
   text (§3.7.1, "Canonical sampling"), giving backends a published
   consistency target without a count on the wire. The wire form and the
   version call are in DECISIONS, "D4's wire form".
4. `_HOST_SEG`'s sagitta sink: exact-surface seat vs declared-facet seat for
   marks — the mark analogue of the depth-law question.
5. I-TRAVEL-SEG's `sharp_thresh` vertex exclusion has no continuous-curve
   analogue — the lint needs a curve-native reformulation in phase 2.
7. **Symbolic planes for `B-ZFIGHT` coplanarity — RECORDED 2026-08-13 as this
   plan's destination.** Alex ratified the interim rule the same day
   (DECISIONS.md, "B-ZFIGHT coplanarity is an exact predicate"): exact
   `orient3d`-style coplanarity on evaluated f64 vertices, the rounded plane
   key demoted to a candidate filter. The interim rule's residue is
   computation-path noise — two expressions that denote ONE plane can evaluate
   to planes `3e-16` apart (`conveyor_tee`'s two cleats), and the exact
   predicate then honestly answers "not coplanar". The destination is the same
   move this plan makes for curves: a planar face carries the plane it was
   GENERATED from (prim parameter + transform), and coplanarity compares
   design values. When a phase gives faces a symbolic plane, retire the
   interim rule's evaluated-float comparison and delete this rider.
   **DESIGNED 2026-10-19** in
   [2026-10-19-zfight-visibility-precision.md](2026-10-19-zfight-visibility-precision.md):
   the number type (an algebraic tier, exact arithmetic in a number field
   `ℚ(ζ_N)(√d…)` with `4 | N`, plus a constructive-real fallback after Boehm
   2020), the
   three comparison outcomes, and the consumer's visibility model. That plan
   also MEASURED the residue in the reference: the reference applies each
   transform in float32 arithmetic, so the residue is about `4e-9`, not
   `3e-16`. Applying the transform in f64 removes that part (its Part 0.1).
6. **ANSWERED in D3 — (b) for the general case, (c) narrowly for the residue.**
   An `Arc` under a non-uniform scale is an ELLIPSE and no piece kind holds one.

   **The measurement** (2026-08-02, 294 corpus files, 458 spine reads, taken by
   instrumenting `_geo_path_pts` and classifying the matrix
   `_geo_path_pieces` carries): 272 identity, 183 similarity, **1 non-uniform,
   0 shear**. Every DENOTATION consumer — `@ t`, `_sweep_tube_chart`,
   `_meridian_pts`, `_loft_ribbon`, `_sweep_end_cap`, the joint axis, the mount
   basis — reads identity or similarity ONLY. The single non-uniform site is
   `hanging_chain.aitna`'s oval link, `circle(r) |> scale((1, k, 1))` — the
   ellipse-rail idiom the cheatsheet TEACHES (line 127), and it reaches
   `_call_sweep`'s rail bake, which mints no pieces, so no piece survives to be
   misread. That last fact is why (c)-as-REFUSAL was never available: refusing a
   non-uniform scale on a path-valued transform would break a documented idiom.

   **What landed.** Route (b) as the general law, and cheaply: arc length is a
   SIMILARITY INVARIANT up to the scale factor `s`, so every arc-length fraction
   is invariant and `@ t` inverts in the piece's own frame with only the point
   and tangent going through the matrix. A reflection is a similarity, so
   `mirror` needs no special case. Route (c) covers only the residue: a CURVED
   piece under a NON-similarity refuses the exact read and the consumer keeps its
   sampled answer (`curve.exact_read`, spec §3.7.1). A refusal is never a
   diagnostic. An all-`Line` piece list passes under any affine map, measured
   between its transformed endpoints.

   **For whoever needs (a) later** — and the ellipse-rail idiom means somebody
   will, the moment a tube chart on one wants a true extent: it costs ONE field
   change, not a new kind. `Arc`'s stored form is already
   `p(t) = c + radius·(cos θ·u + sin θ·v)`. Drop the shared `radius` and let `u`
   and `v` be arbitrary CONJUGATE SEMI-DIAMETERS and the same formula is exactly
   the affine image of a circle — `M` maps `(c, u, v)` to `(M·c + τ, M·u, M·v)`,
   closed under every affine map, with the circle recovered as `|u| = |v|`,
   `u·v = 0`. `Line`, `QuadBez` and `Cubic` are polynomials and already closed;
   `Arc` is the only kind that is not. Its arc length then needs the Gauss-
   Legendre machinery rider 2 built anyway, and the closed form stays available
   on the `|u| = |v| ⟂` special case so nothing regresses.

## F. The curve-family inventory and future targets (2026-08-15, Alex)

Filed from the curve-family survey. The value layer already holds `Line`,
`Arc`, `QuadBez`, `Cubic` (phase D) with Gauss-Legendre arc length
(rider 2). The survey grades candidate families by what is CLOSED-FORM in
arc length `s`, because `s` is what charts, `@ t`, seat positions and
travel consume.

**Tier 1 — complete the core set with two kinds:**

- **`Catenary`** — the filament rest shape
  ([2026-08-14-filament-connectors.md](2026-08-14-filament-connectors.md)).
  Fully closed-form IN `s`: `x(s) = a·asinh(s/a)`, `y(s) = √(a² + s²)`,
  `θ(s) = atan(s/a)`, `κ(s) = a/(a² + s²)` — no quadrature anywhere, the
  best wire citizen in the table. The AUTHORED denotation is the
  constraint (two anchor frames, a declared length or sag, the gravity
  direction), not the coefficient: the solve for `a` is transcendental
  but monotone, and the wire carries the constraint per the 2026-08-15
  wire law. The plane is the span of the chord and gravity; a vertical
  chord is a checker refusal. Relatives, for the filament plan: the
  ELASTIC catenary (stretchy strands; known closed-form parametric
  solution) and the ELASTICA (bending stiffness; Jacobi elliptic
  functions — approximation notes below).
- **`Helix`** — the corkscrew/spring/thread class, our only native-3D
  curve; position, arc length and curvature all closed-form.

Honest tension, recorded: `QuadBez`/`Cubic` arc length is quadrature, so
`@ t` on a spline is exact-TO-TOLERANCE. This is the one Tier-1 place
where the wire law's "unless mathematics forbids a closed form" clause
does real work. Catmull stays sugar that lowers to exact piecewise
`Cubic` — no new kind.

**Tier 2 — add when a consumer demands:** the elliptical arc (the
conjugate-semi-diameter field change §E already costs out; arc length is
the elliptic integral E) and the Euler spiral (`κ` linear in `s`,
position via Fresnel integrals) if curvature-continuous fillets ever
become a want.

**Deliberately NOT supported: NURBS.** We author; we do not import STEP.
Knot vectors and rational weights are an interchange answer to a question
this language does not ask, and no export target of ours consumes them.

**Future target — SVG interop (Alex, 2026-08-15: "legit").** Two distinct
routes, and both are in scope eventually:

1. **SVG as texture**: import or inline an SVG, RASTERIZED during realize
   and export — a decal/mark source. This is a realizer/bake concern, not
   a value-layer concern: the denotation is the vector source; the raster
   is sampling, which is exactly where this plan puts sampling.
2. **SVG as paths**: elliptical-arc support (Tier 2) plus the families we
   already hold cover the SVG path grammar; fonts are quadratic/cubic
   outlines, so this route also serves
   [2026-08-06-self-crossing-sweeps-and-text-paths.md](2026-08-06-self-crossing-sweeps-and-text-paths.md).

**Watch: hyperbezier** (linebender.org/blog/hyperbezier — Levien).
Intrinsic Cesàro form `κ(s) = (as+b)/(cs²+ds+1)^1.5` with closed-form
`θ(s)`; Euler spirals and arcs are special cases; approximates elastica
(the stiff-filament shape). Blog-stage: the parameter mapping is a
self-described first draft, the family is planar, and position needs
quadrature. Not a wire kind today. Alex's authoring impression from the
interactive demo (2026-08-15): it handles MORE NATURALLY than a standard
Bézier — worth re-evaluating for the authoring surface when Linebender
ships the spline work.

### F.1 3D coverage, the expected-family audit, and the stdlib tier (2026-08-15, Alex)

**3D coverage of §F as filed:** `Helix` is the only natively non-planar
kind. `Line` is trivially 3D; `QuadBez`/`Cubic` are 3D when their control
points are non-coplanar. `Arc`, `Catenary`, and both Tier-2 families are
planar curves embedded by a frame.

**The audit — families a typical author expects, none currently
expressible as an exact curve:** the circle involute (`s = r·t²/2`,
closed-form — gear teeth), the cycloid family (cycloidal gears, cams,
spirograph marks), the Archimedean and logarithmic spirals (coils,
volutes; both closed-form in `s`), the tapered/conic helix (springs,
seashell forms; closed-form in the linear-radius case), the sine wave
and the torus knot (quadrature; decorative).

**The ruling (Alex, 2026-08-15): three tiers, not two.** A family that
does not earn a wire kind can ship as a STANDARD-LIBRARY function —
importable (`import "x" as y`, the mechanism `assets/lib/` already
uses), not part of the core language. A stdlib curve `fn` emits an
explicit path of EXISTING wire kinds (cubic pieces, arcs) fit to a
stated tolerance. The approximation is therefore AUTHORED, and by the
§A.1 rider an authored approximation is denotation — the wire law holds
with no new kinds and no synthesized sampling.

The test that sorts a family into a tier: does a DENOTATION CONSUMER
need its exactness — a chart on it, a seat riding it, `@ t` frames, a
lint reasoning about its curvature? If yes, it is a wire-kind candidate
(Tier 1/2). If it is only ever realized geometry, it is stdlib.

| family | tier | why |
|---|---|---|
| circle involute | Tier-2 candidate | a seat on a gear flank and any future mesh-contact lint want the exact curve; fully closed-form |
| cycloid / epi- / hypocycloid | stdlib, promotable | decorative and cam uses are realize-only; promote the day a gear/cam lint reads it |
| Archimedean spiral | stdlib | coils and ramps are realize-only; closed-form fit is cheap |
| logarithmic spiral | stdlib | volutes/shells; same |
| tapered/conic helix | stdlib, promotable | if charts on tapered springs show up, it graduates beside `Helix` |
| sine wave | stdlib | decorative; arc length is quadrature anyway |
| torus knot | stdlib | decorative only |

Open sub-questions: the stdlib curve fns' home and naming
(`assets/lib/` vs a dedicated curves module), the tolerance parameter's
spelling (an explicit argument keeps the §A.1 authored-count analogy
exact), and whether `library_compat` is the right conformance home for
their goldens.
