# Resolution-invariant denotation — exact curves in the value layer, sampling in the realizer

**Status:** north star (§C) RATIFIED 2026-08-01, filed in DECISIONS.md; phases D1 and D2 DONE, D3–D6 pending, riders (§E) open. Spawned 2026-08-01 by Alex's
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
| `circle` (`evaluator.py:939`) | seg = 48 | `@ t` frames; joint axis chord (`:5200` — degenerates to a ZERO chord on a closed circle); travel `JointNode.path` — the 49 samples ride the WIRE verbatim (`ir.py:1101`); mount basis (`ir.py:486`, `compile.rs:740`); tube chart `E_v` = inscribed 48-gon perimeter ≈ 0.9986·2πr (`chart.py:863`), which feeds `_axis_positions` → every mounted seat's v; `contains` / W-LAYOUT |
| `_prim_rim` (`evaluator.py:1594`) | disc 48 / ngon exact / quad exact | same set. ngon/quad rims are already exact polylines. |
| `catmull` (`pathmath.py:10`) | spp = 10 | all of the above via `G.Path`; I-TRAVEL-SEG (`checker.py:2844`) |
| `arc` value (`evaluator.py:1685`) | steps = 24 | all of the above |
| `arc` lint (`pathmath.py:66`) | n = 48 | I-TRAVEL-SEG reasons about a 49-point arc while the VALUE is 25 points — the lint and the value disagree today (see D1) |
| `elbow` fillet (`evaluator.py:1708`) | steps = 8 | all of the above; a quadratic Bézier's arc length IS closed-form |
| relief footprint probes (`evaluator.py:4102`) | k = 24 | E-CAP validity and boolean grouping — the coincidence verdict is a direct function of k |
| `sustained_turn_fraction` (`pathmath.py:92`) | probes = 400 | I-TRAVEL-SEG |
| `_HOST_SEG` (`evaluator.py:3931`) | 48 | borderline: the mesher's facet count leaking into a mark's seat — the sagitta sink shifts placement by `R(1−cos(π/48))` |

REALIZER-ONLY (allowed to sample, off the change list): `realize.py` facet
counts, `_disc_grid`/quad-grid tessellation (builds `MeshData`, which never
reaches the wire), `_mark_poly_2d`, `_voronoi_coords`, preview poses.

Where closed-form exactness is IMPOSSIBLE: arc length / `@ t` inversion on a
cubic Catmull-Rom, and the turn integral over one. The §F.9 pattern applies:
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
3. **Exact extents and `@ t`** for the closed-form curves; the catmull
   quadrature with its normative constants. EVERY chart-extent byte in the
   corpus moves (the 48-gon ≈ 0.9986 factor) — this is the thread's main
   golden review, and it should land as ONE reviewed regold, not a trickle.
4. **The wire**: travel `path`, mount basis. Wire-format change; golden
   review; reader compatibility per the MAJOR.minor rules.
5. **The knob**: realizer resolution parameter, quality profiles, transpiler
   flag. Realizer-only by construction after 2–4.
6. **Relief footprint classifier** rewritten on closed-form coincidence — a
   genuine rewrite, scoped separately.

Step 8 of the seating plan (the depth-law tier 2, drafted 2026-08-01) binds to
exact PIECES already and is sequenced to land on phase 2's foundation — or
before it, if it stays silent on extents.

## E. Open questions

1. Golden fallout strategy for phase 3: one big reviewed regold vs staging
   exact-extents behind the wire minor bump.
2. The catmull quadrature's node count and Newton iteration count (normative;
   propose with measured error bounds, same style as tier 2's N = 64).
3. Whether `JointNode.path`'s wire form is the piece list or piece list plus a
   DECLARED sample count for dumb readers.
4. `_HOST_SEG`'s sagitta sink: exact-surface seat vs declared-facet seat for
   marks — the mark analogue of the depth-law question.
5. I-TRAVEL-SEG's `sharp_thresh` vertex exclusion has no continuous-curve
   analogue — the lint needs a curve-native reformulation in phase 2.
6. **An `Arc` under a non-uniform scale is an ELLIPSE, and no piece kind holds
   one.** D2 stores pieces LOCAL to the value and leaves the transform in its
   `Xf` wrapper, so the question does not arise while nothing reads pieces. The
   first consumer that composes the carried matrix must answer it. Three routes
   are open, and the choice is not obvious: (a) add an `Ellipse` kind (an arc
   with two radii — closed under affine maps, and its arc length then needs the
   quadrature of rider 2 anyway); (b) keep the piece list local and make every
   consumer read in the piece's own frame, pushing the matrix through the
   consumer's own math; (c) refuse a non-uniform scale on a path-valued
   transform. The corpus has no measurement yet — take one with the first
   consumer, because the answer changes which of `E_v`, `@ t` and the seating
   descriptor can stay closed-form.
