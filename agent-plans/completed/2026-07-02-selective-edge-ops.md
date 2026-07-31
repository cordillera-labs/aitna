# Edge geometry + selective edge operations — scope

**Date:** 2026-07-01
**Status:** COMPLETE — all suites green (see Run log below).

**Goal (two coupled deliverables):**
1. `edges`/`∂`/`∩` become **first-class Path geometry** — a value usable anywhere a Path
   (or Group of Paths) is valid: a `sweep` rail, a `map` target, etc. Not a bevel-only
   token.
2. `bevel`/`round` become **selective** — chamfer/fillet only the edges an edge value
   names, instead of only the current global "all edges" form.

Together these close the last fuzz-found realizer gap (`edges`) and light up an entire
feature the checker + cheatsheet already promise but the evaluator/realizer never built.

**What the user gets:**
- `beam |> round (edges beam direction:(1,0,0)) radius:0.03` — round only the long edges.
- `plate |> bevel (∂ (planar on plate normal:(0,0,1))) radius:0.02` — chamfer the top rim.
- `sweep pipe along (edges frame direction:(0,0,1))` — run a pipe up every vertical edge
  (edges as real rail geometry).

Today all three type-check and then mis-evaluate or error.

---

## Current state (verified in code, 2026-07-01)

The **checker** is complete (checker.py): `edges s direction:/normal:` types as
`group_of(Path, Framed, Incident)` (3342); `∂`/`∩` typed for `(∂ top) ∩ (∂ front)`
(2607/2756); `bevel`/`round` accept global radius OR `<edge-selector> radius:r` (3138,
3197); `_solid_edge_ok` (3661) requires the selector be a `Path{Incident}` / `Group` of
such (an edge *on a solid*).

The **evaluator/realizer** implement almost none: `∂` is a no-op pass-through
(evaluator.py:216); `∩` always `_boolean`s (219), so `(∂a)∩(∂b)` wrongly intersects
solids; `edges` has no handler → dropped; `_xf_bevel`/`_xf_round` (1398) read only a width
and emit a **global** `G.Bevel`. `_bevel` (realize.py:495) is the BEVEL modifier,
`limit_method='ANGLE'`.

---

## Design — edges are REAL Path geometry with provenance

`edges`/`∂`/`∩` evaluate to a **Group of Paths** carrying the actual edge polylines
(sampled world points + frames) AND a provenance tag (the source solid + edge identity).
This is a realize-level node (like `faces`/`G.Faces`): `G.Edges(child, by, vec)` whose
realize extracts + filters the child solid's bmesh edges into Path polylines.

Dual use falls out of one representation:
- **As geometry** (sweep rail, map, …): use the polyline points directly. This is why it
  must be real Paths, not a predicate — a rail needs coordinates.
- **As a bevel/round selector**: resolve the Paths back to the subject solid's bmesh edges
  by **exact position match**. This is robust *here* (unlike general fp edge-matching)
  because both the selector's edges and the bevel subject come from the **same
  deterministic solid expression** — endpoints coincide to full precision, so the match is
  exact, not approximate. Provenance (edge index) is a fast path when it survives; position
  match is the reliable fallback.

`direction:`/`normal:` are **filters applied at edges-eval time** (they need the solid's
geometry to test each edge), narrowing which edges become Paths.

**Rejected:** the earlier "deferred predicate only" design — it couldn't serve as a rail.
**Also rejected:** matching floating segments from an *unrelated* solid (fragile); we only
ever position-match within one deterministic source, which is exact.

---

## Multiplicity — what a value of MANY paths means (the decision the user flagged)

An edge value is generally several edges. Three sub-decisions, with recommendations:

**M1 — connectivity assembly (recommended).** Raw bmesh edges are 2-vertex segments;
assemble edges that share a vertex into **maximal polylines / loops** (reuse the
`_boundary_loops` walk). Consequences:
- `∂ face` → **one closed Path** (the rim loop), not N segments.
- `(∂A) ∩ (∂B)` → **one Path** (the shared edge/chain).
- `edges s direction:(0,0,1)` on a box → **4 disjoint Paths** (genuinely disconnected —
  stays a group of 4).
So the group's cardinality reflects real connectivity, and the common "boundary loop"
case is the single-Path a rail wants.

**M2 — a Group of Paths used where ONE Path is expected → MAP (recommended).** Consistent
with Aitna's existing "per-element op maps over a `Group{Uniform}`" rule. So
`edges … |> sweep prof` sweeps EACH assembled path → a Group of tubes; `∂face |> sweep`
(one loop) → one tube. No special-casing: it's the group-map rule already in the language.
(Alternative — error and force the author to index/assemble — rejected as less ergonomic
and inconsistent with the rest of the language.)

**M3 — a Group selector for bevel/round → UNION of all its edges (recommended).** "Round
these edges" means every edge across every path in the value. Bevel resolves the whole
group to one bmesh edge set and bevels it in a single pass (clean seams at shared verts).

These three are the substantive semantic calls; flag any you'd steer differently before
S1 (they set the value model everything else builds on).

---

## Item order & commit points (contract: commit green, stop on red — as E7 plan)

Gate suites (before AND after each item): `python3 -m aitna.tests` (401/19/... + geo),
`blender --background -P aitna/bpy/test_geo.py`. Baseline: checker/eval 401, lib 19, geo 55.

### S1 — `G.Edges` node + realizer: edges as a Group of Paths (geometry first)
- geo.py: `G.Edges(child, by, vec, provenance)`; realize.py: extract child bmesh edges,
  apply the `direction`/`normal` filter, **assemble by connectivity (M1)** into polyline
  Paths, tag provenance. A bare `edges …` part realizes to Path geometry (like a Path,
  not renderable solid on its own — but valid as a value).
- evaluator.py: `_call_edges(s, direction:/normal:)` → `G.Edges(...)`.
- **Gate:** geo test — `edges (cube 1) direction:(0,0,1)` assembles to 4 Paths; `∂ (planar
  on (cube 1) normal:(0,0,1))` to 1 closed loop of 4 verts. World-vert assertions.
  **Commit S1.**

### S2 — `∂` / `∩` produce edge geometry (fix the checker↔eval mismatch)
- `_ev_Unary` `∂` on a face selector → the face's boundary loop (a `G.Edges`/Path); closed
  Solid keeps the existing checker error (no single boundary).
- `_ev_Bin`: both operands edge-valued + `∩` → the **shared** edges (intersection of the
  two edge sets, by shared bmesh edge); else the existing solid `_boolean` (regression-safe).
- **Gate:** eval/geo — `(∂ topface) ∩ (∂ frontface)` → one shared edge Path; two solids
  `a ∩ b` still boolean. **Commit S2.**

### S3 — edges usable as a rail / map target (the "anywhere a Path is valid" deliverable)
- Ensure `G.Edges` flows into `sweep`'s rail and `map`. Apply **M2 (group→map)**: a
  multi-path edge value swept → a Group of swept solids; a single loop → one. Reuse the
  existing group-map machinery; do NOT add a sweep-specific path.
- **Gate:** geo — `sweep (disc 0.05) along (edges (cube 1) direction:(0,0,1))` builds 4
  tubes; `sweep … along (∂ face)` builds one loop tube. **Commit S3.**

### S4 — selective `bevel`/`round` (evaluator)
- `_xf_bevel`/`_xf_round`: if `pos[0]` is an edge value, read width from `radius:` and emit
  `G.Bevel(width, subj, sel=<edge value>)`; global form unchanged. Add `sel` to `G.Bevel`.
- **Gate:** eval — selective form carries a non-None `sel`; global stays `sel=None`.
  **Commit S4.**

### S5 — realizer: resolve selector → bmesh edges, selective bevel (the payload)
- `Bevel` dispatch: `sel is None` → global `_bevel`. Else build subj bmesh, resolve `sel`
  to a bmesh edge set by **exact position match** (M3: union across the group), then
  `bmesh.ops.bevel(bm, geom=<edges>, offset=width, segments=2, affect='EDGES', profile=…)`.
  Decide global-vs-selective realize unification (ops.bevel vs modifier+weights) here; note
  it. Confirm a selective bevel then a later global op compose.
- **Gate:** geo — a cube rounded on only its +X edges has more faces than base, fewer than
  a global round, and only the +X band moved; a top-rim bevel touches only the top-Z band.
  **Commit S5.**

### S6 — fuzzer + cheatsheet + eval r19
- fuzz.py: generator for `edges` (as rail AND as bevel selector); add `edges` to
  COVERAGE_OPS (51→52); remove `edges` from the parked-gaps note (set closed). Coverage +
  soundness green.
- cheatsheet: verify/extend `edges`/`∂`/`∩`, `bevel`/`round` selective, and the new
  edges-as-rail use + the M1/M2/M3 semantics; worked examples that now build.
- eval r19 (blind Sonnet): briefs needing selective rounding (rounded-lip console,
  chamfered beam) AND one needing edges-as-rail (piping/beading run along an edge). Check +
  build + render + FINDINGS + commit.

---

## Animation interaction (edges-as-geometry composes with the anim model)

The glowing-wireframe use case (`edges s |> sweep <thin profile>` → emissive tubes) sits
entirely inside the shipped animation contract (node-TRS + morph + material-channel
keyframes; NO per-frame mesh rebuild):

- **Pulsing glow** — a param driving the tube material's `emission_strength` pulses over
  the frame range. Already shipped (render.py material-channel anim); works the moment
  edges-as-rail lands. Nothing new.
- **Travelling trace** (a bright band flowing along the edges) — a gradient/pulse node
  reads the tube's along-length UV and an animated param offsets its position. Shader-only,
  exports as a scrolling emissive. **Dependency:** the sweep realizer must emit an
  **arc-length U** (distance along the rail) — it does NOT today (`_bm_sweep`, line 313).
  Add arc-length UVs to the sweep tube as part of S3, else there's no coordinate for a
  trace to travel along. This is the one genuinely new geometry requirement the effect
  imposes.
- **M1 synergy** — connectivity assembly makes arc-length **continuous across a chain/loop**,
  so a trace flows smoothly around the whole assembled polyline instead of restarting per
  bmesh segment. M1 isn't just for rails; it's what makes edge-trace animation read right.
- **Rides the rig** — tubes finished onto a part move with that part's node TRS (baked seat
  nodes), so a glowing wireframe on a moving limb follows it. Composes for free.
- **Contract boundary (be honest):** animating the edge *selection/topology* over time
  (edges appearing/disappearing as real geometry) is NOT realtime — topology is a discrete/
  offline knob. But most "draw-on" looks are achievable as a shader **reveal** (a wipe along
  the arc-length U), which stays within the material-channel contract. Only genuine
  geometry-growth stays offline/preview.

## Risks / design forks (stop-and-ask if hit)

1. **Face resolution on split/curved faces (main risk).** `∂ (planar on s normal:n)` must
   find the right bmesh face(s) after baking/booleans. Reuse the precise-finish face
   resolver (normal-dot + optional index). If a boolean split a face or a curved solid
   makes the normal ambiguous, selection may under/over-match — STOP and surface it rather
   than ship a bevel/rail that silently grabs the wrong edges.
2. **Position-match determinism.** The exact-match resolution assumes the selector's solid
   and the bevel subject realize to identical coords. True for `s |> bevel (edges s …)`
   (same expression). If an author bevels solid A with `edges B` of a *different* solid,
   the checker's `_solid_edge_ok`/Incident should already forbid it — confirm it does; if
   not, that's a checker tightening, not a realizer hack.
3. **Multiplicity semantics (M1/M2/M3).** These are genuine language decisions, not
   implementation details — they define the edge-value model. Recommendations above; if any
   is wrong for how you want the language to feel, that's a fork to settle before S1.

## Estimate
~6 commits (S1–S6), larger than `fracture` (2). Now delivers TWO things — edge geometry
(rail/map) and selective bevel — off one `G.Edges` value, so the extra scope over the
predicate-only version is mostly S3 (rail/map wiring) + connectivity assembly in S1.

## Run log

**Baseline** (fb746b0 parent): checker/eval 401, lib 19, geo 55.

- **S1+S2** `871e486` — edges/∂/∩ as first-class Path geometry (G.Edges; connectivity
  assembly M1; ∂ face-rim → boundary loop; ∂A∩∂B → shared edge; solid∩ still booleans).
  geo 56.
- **S3** `397757a` — edges as sweep rail (M2 group-map); ∂ made Framed (rail-usable);
  _bm_sweep arc-length UVs; edge tubes skip _heal_sweep (kept UVs, no 35k remesh). geo 56.
- **S4+S5** `423882f` — selective bevel/round: evaluator dispatch + realize
  _bevel_selective (exact-position match → bmesh.ops.bevel). Corners: full + PARTIAL
  handled (cube rim/verticals, single shared edge, triangular-prism apex). geo 57.
- **S6a** `fb746b0` — fuzz (edges/∂ generators, coverage 53/53, parked-gaps note closed);
  cheatsheet edge-geometry + M1/M2/M3 docs. Fuzz-build 150 seeds clean.
- **animation** `b515b3f` — pulsing (composes) + TRAVELLING TRACE: MaterialDef.flow/
  flow_width → a UV-U scrolling emissive band (aitna_flow Value node keyframed per frame).
  geo 58. Verified structurally (EEVEE unavailable on this VM's software GL).
- **S6 eval** `a61228f` — r19-edges 4/4 blind authors discovered edge selection /
  selective bevel (corner:mitre) / edges-as-rail / flow. Generalized fix: flow keeps a
  faint ambient wire + bright pulse; cheatsheet clarifies emission_strength = band peak.
- **gallery** (this commit) — 4 showcase pieces: neon_lattice_spire, faceted_gem,
  gyro_gimbal, riven_monolith (cross-feature fracture + edge-trace). All build + render.

- **boolean-split-face `∂` fix** (this commit) — Risk #1 exercised and CLOSED. A prior
  boolean splits a face into coplanar fragments sharing interior seam edges; the old
  `∂` collected *all* edges of every selected fragment, so the seams leaked into the rim
  (bevel/sweep would chew them). Fixed `_raw_segments` boundary mode to return the
  TOPOLOGICAL boundary of the selected region — edges incident to exactly one selected
  fragment — so only the outer rim + hole loops survive; clean primitive faces are
  unchanged (each edge borders one selected + one side face). Regression test in
  `test_edges` computes the ground-truth boundary from the mesh and asserts `∂` == it
  (seams strictly excluded). Verified visually: a through-notched slab's swept `∂` traces
  only the rim + hole, no seam tubes across the top.

- **closed-rail seam mitre** (later commit) — a closed rail's seam corner was un-mitred
  (one-sided tangents at the duplicated start/end) and double-capped. Fixed: treat a
  closed rail as a true cycle (cyclic tangents, cyclic bridge, no end caps). `test_edges`
  asserts the closed rim tube is a 2-manifold (nm1==0).
- **curved-face `∂`** — exercised (`test_curved_boundary`): cyl top circle, cyl-side
  facet-cone merged to one full-height loop, sphere-cap latitude. Works; `normal:` on a
  curved wall is a facet cone (documented in the cheatsheet). r20 eval confirmed cold
  (filleted_drum + the holed-plate rim discoverability fix).
- **closed-loop holonomy** (this commit) — measured: a genuinely irregular NON-planar
  closed rail drifts ~2.5° at the seam (planar rims / circles / symmetric solid-edge
  cycles are exactly 0, which is why nothing had broken). Closed it anyway with a global
  twist-correction pass (unwind the drift linearly by arc length) → per-quad twist is now
  UNIFORM around the loop (seam is no longer special). `test_closed_loop_no_seam_twist`
  asserts uniformity + planar no-op. Distinct from the checker's odd-π Möbius guard (a
  future explicit-twist-arg concern, unchanged).

**Final:** all suites green (checker/eval, lib 19, geo 60, coverage 53/53). No
stop-condition hit. All three flagged risks (split-face, closed-rail seam, curved-face
`∂`) exercised + fixed/confirmed; the sweep-robustness story is complete (open + closed,
planar + non-planar, all seamless). Risk #3 multiplicity (M1/M2/M3) shipped as
recommended. The ONLY item still open is the travelling-trace VISUAL confirmation, which
needs a GPU/EEVEE pass (all geometry + keyframes verified here on software GL).
