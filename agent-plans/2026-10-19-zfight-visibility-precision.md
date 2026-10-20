# `B-ZFIGHT` answers "will this render with z-fight artifacts" — an exact gap, a consumer's visibility model

**Status: DIRECTION AGREED by Alex 2026-10-19 (in session). NOT FILED in
DECISIONS. No Part below is ratified.** Revised 2026-10-19 after design review
round 1 on PR #11 (the review comment holds the 13 findings; §H maps each one
to the change it caused). **Part 0.1 SHIPPED 2026-10-20** (#13, with the
follow-up #14); §B and §D record the outcome. Do not implement a Part without checking this line
and DECISIONS. This plan carries rider 7 of
[2026-08-01-resolution-invariant-denotation.md](2026-08-01-resolution-invariant-denotation.md)
("symbolic planes for `B-ZFIGHT` coplanarity") from a recorded destination to a
design. It also adds one input to the review that
[2026-08-06-target-consumer-profiles.md](2026-08-06-target-consumer-profiles.md)
may supply (§C.5).

**How this file retires.** Each Part retires into DECISIONS (ratified) or
DEFERRED (parked). When Parts 1, 2, 3 and 5 ship, rider 7 is deleted from its
plan, the interim float rule in DECISIONS ("B-ZFIGHT coplanarity is an exact
predicate") is marked SUPERSEDED by Part 5's ruling, and this file moves to
`completed/`. Part 4 can ship before or after them. Part 6 is parked (§E).

## A. The question

An author wants to know one thing: **will this model show z-fight artifacts in
the renderer I target?** The answer depends on two things that belong to
different owners:

1. **The model.** How far apart are two co-facing surfaces, exactly? This is a
   fact about the denotation. No renderer setting changes it.
2. **The consumer.** At what separation does the target renderer stop
   resolving two surfaces? This is a fact about the renderer, its settings and
   the exported mesh: a Cycles still, a game engine with a configurable depth
   buffer and LoD meshes, a web viewer, or (later) a GPU shader that
   ray-marches the SDF.

The current rule mixes the two. It decides coincidence on the realized mesh
and has no model of the consumer. The redesign gives each question its owner:
the exact layer computes the gap, a render target supplies the visibility
model, and the advisory reports the threshold at which the gap becomes
visible. The author then decides if that threshold matters for their use.

## B. The evidence (2026-10-19)

`blender --background --python aitna/bpy/test_geo.py` fails two fixtures on
`main` (`03f3dd3`) and on PR #10 (`4786df7`), with identical output:
`zfight fires on flush exposed coincidence [standard]` and
`degenerate instancing` (seeds 11, 19, 23, 31, 35, 39, all `radial`).

**The bisect.** Good at `182b1ce`, bad at `a432e3a`. The first bad commit is
`ef12bf4` ("review: the four review-rule redesigns land in both kernels",
2026-08-13). Its message defers the Blender run to the bake, and no later
session ran `test_geo`. The failures are deterministic. The TODO note that
blamed a GPU-less sandbox and boolean nondeterminism was wrong, and is
corrected.

**Failure 1 — the decal (cross-part half).** `ZF_DECAL` puts a
`cube((0.4, 0.4, 0.02)) |> move((0, 0, 0.04))` on a `cube((1, 1, 0.1))`. The
two top faces are at `z = 0.1/2` and `z = 0.04 + 0.01`: one design value. The
two faces key to different exact planes:

| Face | Exact plane key `(A, B, C, D)` | `D / C` | Arithmetic that produced it |
|---|---|---|---|
| floor top | `(0, 0, 268435456, 13421773)` | `0.0500000007…` | `f32(0.05)` |
| decal top | `(0, 0, 67108864, 3355443)` | `0.0499999970…` | `f32(f32(0.01) + f32(0.04))` |

**The cause is float32 ARITHMETIC, not float32 storage.** Storing the f64
values in float32 gives equal values: `f32(0.04 + 0.01) == f32(0.1/2)`. The
decal's key is the float32 SUM. `realize.py::_bake` and `_xform_mesh` convert
the composed f64 `G.Mat4` to a float32 `mathutils.Matrix` (`_m4`) and apply it
to float32 vertices (`bm.transform`, `mesh.transform`). The Rust port composes
and applies in f64, where `0.04 + 0.01 == 0.05`, and fires `B-ZFIGHT` on the
same source. **The two kernels disagree, and the reference is the one that is
wrong:** Blender renders this pair with z-fight.

The ratified interim rule expected a residue of computation-path noise, and
measured it as `3e-16`, the f64 noise of `conveyor_tee`. The reference adds a
float32 rounding at every transform, so its residue is about `4e-9`. Part 0.1
(§D) applies the transform in f64, which returns the reference to the
residue the ruling measured.

**Failure 2 — radial copies (within-part half).** The fuzz case
`radial(count: 7, radius: 0) of { cyl(0.345, 0.448) }` stacks 7 copies of a
48-segment cylinder, each rotated by `2π/7`. `ef12bf4` changed the identity
test from a `1e-4` centroid grid to "the same vertex set on the same exact
plane", and no two copies have the same vertex set, so the pass is silent. The
7 top caps DO share one exact plane key (the rotation about Z has the exact row
`(0, 0, 1)`, so `z` stays bit-exact), and they overlap: the part z-fights.

The cause is NOT the 48-gon symmetry. Measured over the fuzz seeds: counts 3,
5 and 7 fail, counts 4 and 6 pass. `count: 3` divides 48, so its rotation does
map the 48-gon onto itself, and it still fails: the rotated float vertices
round to different values. Why counts 4 and 6 round to identical values is not
investigated.

**After Part 0.1 (2026-10-20).** Seeds 19 and 31 (`count: 3`) now PASS: their
failure was the float32 transform rounding, which confirms the diagnosis above.
Seeds 11, 23, 35 and 39 (counts 7, 7, 5 and 7) still fail. For those counts the
copies' vertices are distinct in the denotation, so only Part 0.2 or the exact
layer can catch them. `test_geo.py` is at 185 passed, 1 failed on `main`.

**What failure 2 says about any mesh rule.** The caps share an exact key only
because the rotation is about Z. A radial about a tilted axis, or a mirror
across a plane that is not an axis plane, also moves the plane of each copy by
a few ulps. An exact test on the mesh then misses it, which is failure 1
again. A tolerance on the mesh needs a bound, and the only bound that is not
arbitrary is the consumer's (§C.3). So no rule that reads only the mesh can
answer §A.

**The queued ruling, re-read.** TODO and TECH_DEBT ("Only kernel-touched parts
are quantized to f32") queue "uniform f32 quantization" as the exit for the
`mixed-precision` divergence. An earlier draft of this plan said that exit
would make Rust ALSO miss the decal. That is wrong: quantizing Rust's final
f64 mesh rounds `0.05` once, and both faces stay equal. The divergence comes
from the reference's float32 ARITHMETIC, which Part 0.1 removes. Re-measure
the `mixed-precision` class after Part 0.1, before that ruling is taken.

## C. The design

### C.1 Two layers

```
exact layer (denotation)          consumer layer (render target)
  gap g between two parallel   →    visibility model V(target)   →  advisory:
  co-facing planes: proved 0,       "separation s is resolved at      "g apart; z-fights beyond
  or a proved interval              view distance z iff s > Δ(z)"      z* under target T"
  [g⁻, g⁺]
```

The exact layer never reads a tolerance. The consumer layer never reads the
mesh's floats to decide coincidence. The only number that crosses from one
layer to the other is the gap interval.

### C.2 The exact layer: planes from the denotation

**Scope: parallel co-facing planes.** The gap `g` is the distance between two
PARALLEL planes whose normals point the same way. Two planes that are not
parallel meet in a line, and a gap is not defined. A pair whose normals are
parallel only to within `p` is UNDECIDED on the normal and is treated as
parallel. The in-plane overlap of the two regions stays the existing exact test
(`coplanar.coincident_region`), projected through the plane frame of the
shared normal.

**Plane provenance (rider 7).** A planar face carries the plane it was
generated from: the prim's own face plane in the prim's parameters, mapped by
the chain of placing operations (`move`, `rotate`, `scale`, `mirror`, and the
instance transforms of `radial`, `linear`, `grid`). The review compares those
planes. It does not refit a plane to vertices. A face with no generating plane
is handled in §C.6.

**The number type: two tiers.** H.-J. Boehm, *Towards an API for the Real
Numbers* (PLDI 2020, doi:10.1145/3385412.3386037), represents a value as a
rational times ONE symbolic factor (`1`, `π`, `√r`, `eʳ`, `ln r`, sin/tan of
`πr`), with a constructive real behind it. That form is NOT closed under `+`.
A plane offset after a rotation is `x·cos θ − y·sin θ + t`, which is a sum of
two such values, so it falls to the bare constructive real, where equality is
undecidable. Boehm's form alone would leave the tilted-axis case of §B
UNDECIDED. This plan therefore uses two tiers:

1. **The algebraic tier (exact, decidable).** Exact arithmetic in the number
   field `K = ℚ(ζ_N)(√d₁, …, √d_k)`:
   - `ζ_N = e^{2πi/N}`. Every angle given as a rational number of turns
     `p/q` puts `q` into `N = lcm(q, …)`. Then `cos(2πp/q)` and `sin(2πp/q)`
     lie in `ℚ(ζ_N)`.
   - Each `√d` is the norm of a rational axis or vector:
     `geo.py::Mat4.axis_angle` normalizes the axis, which brings `√|a|²`. A
     `mirror` stays rational, because `nnᵀ/|n|²` is rational.
   - `K` is a field, so it is closed under `+ − × ÷`: the whole transform chain
     stays in it. Equality is a reduction to a canonical basis followed by a
     comparison of rational coefficients. A nonzero value of `K` has a sign
     that numeric refinement always finds in finite time, so `APART` is always
     decided.
   - **The degree budget.** `[K : ℚ]` is `φ(N) · 2^k` at most (less when a
     radical already lies in `ℚ(ζ_N)`: the only quadratic subfield of `ℚ(ζ₇)`
     is `ℚ(√−7)`, so `[ℚ(ζ₇, √2, √3) : ℚ] = 24`). Three coprime turn
     denominators grow it fast: turns of `1/7`, `1/9` and `1/11` give
     `N = 693` and `φ(693) = 360`. Part 1 sets a normative degree ceiling. A
     comparison whose field exceeds it goes to the second tier and is reported
     as such.
2. **The constructive tier (sound, not always decided).** A constructive real
   for every value outside `K`: an angle given in bare radians (`rotz(0.3)`),
   `exp`, `ln`, a `catenary`'s `cosh`. The only FREE transcendental symbol is
   `π`, which Lindemann's theorem proves transcendental, so polynomials in `π`
   with coefficients in `K` compare exactly. No other transcendental is a free
   symbol: `π` together with `eʳ` or `ln r` as independent symbols needs
   Schanuel's conjecture. In this tier, `EQUAL` needs a symbolic identity, and
   `APART` needs a numeric proof of a gap. A symbolic difference alone proves
   nothing.

**The three outcomes.** Each comparison of two parallel co-facing planes ends
in one of three states, at the normative evaluation precision `p` (one
constant, identical in both kernels, set by Part 1):

| State | Meaning | The exact layer reports |
|---|---|---|
| `EQUAL` | proved in `K`, or by a symbolic identity in the constructive tier | `g = 0` |
| `APART` | the sign of `g` is proved | an interval `[g⁻, g⁺]` with `g⁻ > 0` |
| `UNDECIDED` | the constructive tier only: the approximation `ĝ` has `|ĝ| < p` and no identity holds | the interval `[0, 2p]` (an approximation within `p` of `g`, with `|ĝ| < p`, gives `|g| < 2p`) |

`UNDECIDED` occurs only in the constructive tier. The condition that keeps it
on the firing side of every render target is `2p < Δ_T(z_near)` for every
target `T` (§C.3): the bound must lie below the finest separation any target
resolves, at its near plane. Then no verdict depends on the boundary.

**Implementations.** Rust: the algebraic tier is written in-house (polynomial
arithmetic modulo the field's defining polynomials, over big integers). For
the constructive tier, two crates implement the Boehm paper: `realistic`
(0.8.2, 2026-08-12, Apache-2.0, `num-bigint`; the author marks it
"unfinished", performance not measured) and `hyperreal` (0.13.0, 2026-06-08,
Apache-2.0, descends from `realistic`; bounded sign refinement returns
`Option`, which is the `UNDECIDED` contract; pre-1.0, 4 breaking releases).
`hyperreal`'s `PartialEq` compares structure, not value: do not use `==` on
its values. Every symbolic shortcut in either crate is a claim of equality, so
the review uses a listed subset of operations only, pinned, and graded against
the Python twin. Python: the reference is stdlib-only, so both tiers are
written on `fractions.Fraction` and Python integers. Parity needs the same
canonical basis, the same simplification rules, the same degree ceiling and
the same `p` in both kernels, graded on one committed fixture, as
`grammar_freeze/coplanar_cases.json` is today. Some computer algebra systems
test zero by ASSUMING Schanuel's conjecture; a library chosen here must not.

**Scope and cost.** Reals are computed per GENERATED plane, not per triangle.
Radial, linear and grid copies multiply the planes, so a float prefilter
(the plane key of today, rounded) selects the candidate pairs, and the exact
layer decides only those. The prefilter must probe its neighbor buckets, as
the ratified ruling already requires, so that a bucket edge cannot hide a pair.

**The residue the exact plane does not remove.** The in-plane region test and
the exposure probes still read each kernel's own mesh floats (the
`coplanar.py` docstring, §2). A region that one kernel's mesh overlaps and the
other's does not stays a kernel divergence, now with a named cause. Part 5
records it, or extends the exact layer to the region. Part 0.1 makes both
kernels round from the same f64 values, which shrinks it.

### C.3 The consumer layer: visibility models

A render target names one visibility model and its parameters. A model maps a
view distance `z` to the smallest separation `Δ(z)` the consumer resolves. Each
row below is a first-order statement to verify in Part 4, not a measured fact.

| Model | Consumer | `Δ(z)`, first order | Parameters |
|---|---|---|---|
| `raster-fixed` | conventional projection, fixed-point depth (D16, D24) | `z² / (n · 2ᵇ)` | bits `b`, near plane `n` |
| `raster-revz-float` | reversed-Z, D32F | `≈ z · 2⁻²³` | — |
| `raytrace` | Cycles and other path tracers | not a depth buffer: intersection precision and the self-intersection offset; to measure | scene scale |
| `sdf` | a shader that ray-marches the field | the union surface is well defined; a tie in `min` decides the MATERIAL, so a coincident pair of different finishes flickers in colour, not in depth | march epsilon |

`raster-fixed` follows from the depth mapping `d(z) = (f/(f−n))(1 − n/z)`. Its
slope is `≈ n/z²` for `f ≫ n`, so one depth step `2⁻ᵇ` covers `z²/(n · 2ᵇ)`.

**The exported positions are part of the consumer.** A raster consumer renders
the EXPORTED vertices, not `g`. GLB positions are float32, and
`KHR_mesh_quantization` allows 16-bit positions. Let `q` be the position step
at the asset's coordinate magnitude: the float32 spacing there, or the
quantized step `extent / 2¹⁶`. If `g < q`, the two exported faces may round to
the SAME positions (exported gap `0`) or to adjacent ones (exported gap `q`).
The model therefore uses `g_exp = 0` when `g < q`. The `raytrace` and `sdf`
rows read the scene in their own precision and are measured in Part 4.

**The inversion.** For an exported gap `g_exp`, the review solves
`g_exp = Δ(z*)` for the view distance `z*` beyond which the consumer stops
resolving the pair: `z* = √(g_exp · n · 2ᵇ)` for `raster-fixed`,
`z* ≈ g_exp · 2²³` for `raster-revz-float`. `g_exp = 0` gives `z* = 0`.

### C.4 The advisory

`B-ZFIGHT` fires when `z*` is less than the render target's maximum view
distance for the asset. It has three messages. All state exact numbers, so the
author can judge their own case:

- **`EQUAL`, or `g_exp = 0`:** "parts 'decal' and 'floor' have coincident
  co-facing faces at z = 1/20 (0.05), exposed over 0.16000 of shared area.
  Which face the renderer shows depends on draw order and the depth test, not
  on the model; any change of transform or LoD makes it flicker." (Coincident
  triangles with identical vertices depth-test the same way every frame, so a
  static render can be stable. The defect is that the visible face does not
  follow from the source.)
- **`APART`:** "parts 'a' and 'b' have co-facing faces 1.0e-5 apart. Under
  target T (raster-fixed, 24-bit, near 0.1) they z-fight beyond 4.10 m. The
  target's maximum view distance is 50 m." (`√(1e-5 · 0.1 · 2²⁴) = 4.10`.)
- **`UNDECIDED`:** the same as `APART`, with the upper bound `2p` in place of
  `g`, and the words "not decided; at most 2p apart".

With no render target, the review reports `EQUAL` pairs, plus the gap of any
pair below a fixed report floor. The report floor states a number. It does not
judge it.

### C.5 How a render target reaches the review

Today the review knows only TIERS (`standard`, `intensive`). It has no notion
of a consumer. The GLB export profiles (`rust/aitna-core/src/profile.rs`;
target-consumer-profiles plan) are GLB CONSUMERS: `three`, `unity`, and the
others. The visibility parameters are CAMERA and SCENE settings (the near
plane, the depth format), and Cycles is not a GLB profile at all. So the
review takes a RENDER TARGET, a separate input:

- **Fields:** `visibility.model`, the model's parameters (`bits`, `near`), the
  position precision of the export (`float32`, or a `KHR_mesh_quantization`
  bit count), and `max_view_distance`.
- **Sources:** a GLB profile MAY name a default render target (for example
  `three` names `raster-fixed`, 24-bit). The CLI and the IDE MAY take one
  directly (`--render-target`). A Blender render names `raytrace`.
- **No target:** the most conservative model in the list, stated in the
  advisory.

The spelling of the input, and which built-in targets ship, is Q3.

### C.6 Faces with no generating plane, and inexact provenance

Some planar faces have no generating plane the exact layer can name:
`bevel` chamfers, `hull`, SDF meshing (`smin`), `shell` (solidify), relief,
partial-`revolve` and `sector` caps, and prim facets at the segment resolution
of a curved prim. Some VALUES are inexact for a structural reason: they come
from a realized mesh (`evaluator.py`'s `_faces_count` runs a lazy realize;
seat depths that `B-SEAT-APPROX` reports as not analytic).

**The verdict:** such a face, or a plane built from such a value, carries
INEXACT PROVENANCE. The review then falls back to today's mesh rule for that
pair: the exact key on the mesh floats, which after Part 0.1 are the f64
values rounded once. The advisory says the comparison is mesh-level. Part 2's
survey lists every source of inexact provenance; the corpus count of
mesh-level comparisons is the measure of how much Part 2 reaches.

**How a plane id reaches a mesh face.** The Rust port already carries
per-triangle provenance through the boolean kernel in `MeshGL.face_id`
(`rust/aitna-core/src/csg.rs`, the comment block at `per_face_ids`). The
Blender realizer already stamps provenance per face (`realize.py::realize`
calls `_stamp_prov`), and the exact boolean carries those stamps. Part 3
extends both to carry the generating-plane id.

## D. The interim, before Part 1

1. **Part 0.1 — apply the transform in f64 (cross-part half).** `_bake` and
   `_xform_mesh` apply the composed f64 `G.Mat4` to each vertex in Python
   floats and write each vertex once. Both kernels then round the same f64
   value. Failure 1 is expected to go green with no tolerance, and the
   kernels' f64 path noise (`0.1 + 0.2` against `0.3`) stays as the ratified
   ruling measured it. It changes every Blender-baked mesh by at most one
   float32 rounding, so it ships with a deliberate regold.

   **SHIPPED 2026-10-20 as #13, and the outcome differs from this paragraph's
   prediction in one point.** Applying the matrix in f64 to the STORED vertex
   is still two roundings, because the bmesh builders stored the local
   positions in float32 first (`f32(−f32(0.04) + 0.04) = 8.9e-10`, not `0`).
   So #13 also makes the builders emit f64 local positions, and each vertex is
   stored as `f32(M · p)`, once (RESEARCH, "One float32 rounding per vertex
   needs f64 from the PRIMITIVE"). The decal passes. 18 pins retired. Four
   were added, each graded against the exact design values: `draped_cable` ×2
   (`mixed-precision`, a Rust-side defect), `block_and_tackle` `B-CARRY`
   (`f64-exactness`, a strict test at an exact tie), and `align_probe`
   `B-OVERLAP` (a reference defect in the contact band, FIXED by #14, whose
   pin is deleted). Still two roundings: `create_uvsphere`, and the sweep,
   loft, skin, fill and revolve builders.
2. **Part 0.2 — positive area for the within-part half.** Two co-facing faces
   in ONE part on the same exact plane are doubled when their in-plane overlap
   has positive area. Three cautions before adoption:
   - It may bring back the false positives that RESEARCH ("`B-ZFIGHT` reads a
     MESH…", item 4) removed: two distinct slivers on `console`'s
     `indicator_row` and on `hanging_chain`'s `chain_body` overlap on float
     coordinates. Run it over the corpus first, and compare against item 4.
   - `coincident_region` intersects one part's union with another part's. The
     within-part test needs each face against the union of the rest of its own
     part, which is `O(n²)` per plane without a prefilter.
   - It inherits the limit of §B: copies that rounding moves apart are missed.
3. **No tolerance.** A float32 tolerance in the reference alone breaks parity
   in the other direction.
4. **Docs.** RESEARCH records the float32 arithmetic residue. TECH_DEBT
   corrects the claim that the rule "catches every degenerate-instancing case".
   TODO corrects the GPU-less-sandbox hypothesis and caveats the queued f32
   ruling.

## E. Work breakdown (no Part is ratified)

- **Part 0 — the interim (§D).**
- **Part 1 — the number type (§C.2).** Measure first: over the corpus, the
  share of angles that are rational turns, the largest field degree a plane
  comparison needs, and the count of constructive-tier comparisons. Then write
  the algebraic tier in both kernels, choose the constructive crate
  (`hyperreal` or `realistic`, each against the listed operations, cost per
  plane, and termination on every corpus plane), and write the Python twin.
  Set `p`, the degree ceiling and the canonical basis as normative constants.
  Grade both kernels on one committed fixture.
- **Part 2 — an exact value chain from the parser to lowering.** Today exactness
  is lost before the evaluator runs. Python's `Num.val` is a `float`
  (`aitna/ast.py`); the Rust AST keeps the literal's text. Every number is
  affected, not only angles: a cube's size feeds the plane offset `D`, `deg` is
  `math.radians` (`vocab.py`), and both evaluators collapse angles to f64
  (`evaluator.py`'s `rotz` builds `G.Mat4.rot("z", self.eval(…))`;
  `eval.rs`'s `rotx|roty|rotz` arm calls `as_f64()` then `Mat4::rot`). The IR's
  `Xf` (`aitna/bpy/geo.py`) holds a `Mat4`, and the wire writes 16 floats.
  Part 2 changes five things (Alex, 2026-10-19: direction agreed for 1 to 4):
  1. **Each numeric value carries an exact SHADOW beside its f64.** The
     language keeps its f64 semantics: comparisons, `floor`, counts, `if` and
     every builtin read the f64, so no program changes meaning. The shadow is
     an exact value of §C.2 (a `K` element, or a constructive expression), or
     INEXACT (§C.6). An operation the exact layer does not model gives
     INEXACT. A branch taken on an f64 comparison whose exact comparison
     disagrees is a tie the review reports, not a silent shadow.
  2. **Angles have a canonical exact form: TURNS,** an exact rational, when the
     angle is a rational multiple of a full turn (`(1/7)◌`, `45°`, `pi/4`,
     `frac * tau` with `frac` rational). Otherwise the shadow is a constructive
     radian expression (a bare `rotz(0.3)`). Unit conversions are exact: `q°`
     is `q/360` turns, `pi/4` is `1/8` turn. Turns are canonical because they
     give the fastest comparisons: equality is `p₁q₂ = p₂q₁`, reduction by
     whole turns is an integer operation, and `N` comes from the denominator.
  3. **`Xf` carries exact parameters, not a float matrix:** the operation, the
     axis, the exact angle, the exact translation. The float `Mat4` becomes a
     product of lowering, which evaluates `cospi`/`sinpi` on the rational turn.
  4. **Composition stays a chain until lowering,** and one canonical form is
     stored, not the authored unit: `90°` and `0.25◌` compare equal with no
     case split. The authored spelling survives in the source, because IDE
     edits splice numbers into the AST through `source_ref`.
  5. **The wire.** An exact value is a tagged expression over a CLOSED node
     set: `rat` (a pair of decimal integer STRINGS, reduced, positive
     denominator — JSON numbers lose integers above 2⁵³, and the IDE reads the
     wire in JavaScript), `turns` (a `rat`), `pi`, `sqrt`, `cospi`, `sinpi`,
     `add`, `mul`, `neg`, `inv`, and `inexact` (the f64 only). A closed set of
     data nodes keeps IR Invariant 5 ("no behavior smuggling"): nothing on the
     wire is code. Exact lengths such as `2*pi*r` or `sqrt(2)` use the same
     nodes. This changes the meaning of `Xf` on the wire, so it is an IR MAJOR
     change. Each consumer (Blender, Rust, the IDE, GLB export) lowers the
     chain itself, so the lowering gets its own golden parity fixture.

  **Survey first:** every place the Python parser, the Python evaluator, the
  Rust evaluator and the IR builder collapse a value to a float, and every
  source of inexact provenance (§C.6).
- **Part 3 — plane provenance through placement and booleans.** Each planar
  face of a prim, extrude cap, sweep end and loft cap gets its generating
  plane, mapped by the Part 2 chain. A face of a boolean result is a piece of
  an input face and inherits its plane id, through `MeshGL.face_id` in Rust
  and the face stamps in Blender (§C.6).
- **Part 4 — visibility models.** Verify each row of §C.3, measure `raytrace`
  and `sdf`, and define the render-target input of §C.5.
- **Part 5 — the advisory.** The three messages of §C.4, the regold of
  `aitna/golden/geo_review/`, the retirement of the float rule, and the record
  of the residual region divergence (§C.2).
- **Part 6 — LoD. PARKED** (DEFERRED, "`B-ZFIGHT` per LoD level"). LoD does not
  change a consumer's depth buffer; it changes the MESH, and decimation can
  create or remove coincidences. The review would run per exported level, each
  with its view-distance band. Trigger: Aitna exports LoD levels.

## F. Open questions (LIVE)

- ~~**Q1.**~~ CLOSED 2026-10-20: Part 0.1 (#13) turned failure 1 green.
- **Q2.** The values of `p`, the degree ceiling, and the report floor with no
  render target.
- **Q3.** The render-target input (§C.5): its spelling, the built-in targets,
  and the default maximum view distance when a target does not state one.
- **Q4.** The declaration of an intentional coplanar layer: engines draw an
  intended coplanar layer, such as a decal, with depth bias or a decal
  material. Aitna could let the author declare the layer, the export lowers it
  to the target's mechanism, and the review stays silent for that pair. The
  spelling and the per-target lowering are open. An author must not silence
  the review with a hidden offset: that is the ambiguous authoring §A reports.
- **Q5.** Is a plane the only surface this needs? Two coaxial cylinder walls of
  equal radius z-fight too. The same exact layer applies to a cylinder's axis
  and radius, but this plan does not design it.
- **Q6.** Angle-unit suffixes (§G). Not a prerequisite of any Part except that
  their exactness needs Part 2.
- **Q7.** Part 2.1's tie report: when an f64 comparison and its exact shadow
  disagree, is that an advisory, an error, or silent? It changes program
  meaning only if the language ever switches its comparisons to the exact
  value, which this plan does not propose.

## G. Angle-unit suffixes (a language-surface question, 2026-10-19)

**Status: Alex LEANS to `◌` for turns (2026-10-19). Not ratified.** This
section is a side question. The exact layer does not need it.

**Why it is here.** With Part 2, the exact layer reads the value chain, so it
sees `pi/4`, `deg(30)` and `frac * tau` as rational multiples of `π` without any
suffix. These land in the algebraic tier (§C.2). A unit suffix adds two things:

1. **Every decimal angle literal becomes exact.** `rotz(0.785)` is not
   `π/4`, and `cos(0.785)` is transcendental. With a unit suffix, `0.125◌`
   (turns) and `45°` (degrees) are rational multiples of a full turn for any
   decimal.
2. **The float realizer can evaluate `cospi`/`sinpi`** on the rational
   fraction of a turn. These are exact at quarter turns. `cos(π/2)` in f64 is
   `6.1e-17`, so a quarter rotation today puts noise into an axis-aligned
   transform. Neither Python `math` nor Rust `std` has `sinpi`; it is a short
   argument reduction in each kernel. This gain holds even if the exact layer
   never ships.

**The shape of the change.** Two POSTFIX unit operators:

| Suffix | Unit | ASCII twin | Canonical exact value (Part 2) |
|---|---|---|---|
| `°` (U+00B0) | degree | `deg(x)` (exists) | `x/360` turns |
| `◌` (U+25CC) | turn | `turns(q)` (new) | `q` turns |

**CORRECTED 2026-10-19 (twice).** An earlier draft said both suffixes denote
radians and the change is only lexical. That is wrong: both parsers and both
evaluators collapse every angle to an f64 before the IR exists, so a lexical
change gains no exactness. The suffixes have an exactness effect only with
Part 2's exact value chain, whose canonical angle is exact turns. Without
Part 2 they are only a spelling.

A draft also called them glued `NUM` suffixes "on the precedent of `%`". They
are not: `(1/7)◌` (§G.1) applies the unit to a parenthesized EXPRESSION, so the
unit is a postfix operator in the grammar, not part of the `NUM` token. The
grammar work this needs, all of it open:

- **A GRAMMAR_SPEC §3 rule.** The operand is a `NUM` or a parenthesized
  expression. The operator binds tighter than every binary operator and
  tighter than prefix `-`, so `-0.25◌` is `-(0.25◌)`.
- **Gluedness.** The operator is GLUED to its operand, as `%` is. `0.25 ◌` and
  `(1/7) ◌` are parse errors that name the glued form.
- **The divisor rule.** A unit operator anywhere in a divisor is an error:
  `1/7◌` and `a/(b)◌` both. The message suggests `(a/b)◌`.
- **The result sort is `Angle`** (the numeric-sorts plan,
  `agent-plans/2026-07-29-numeric-sorts.md`).
- **One code point.** The lexer takes exactly ONE suffix code point and never
  the combining marks that follow it.
- **All three parsers and `same_source_equiv`.** The Python RD parser, the PEG
  parser and the Rust parser each implement the rule, and
  `grammar_freeze.same_source_equiv --strict` grades them.
- **`cospi` and `sinpi` join `aitna/golden/fmath_golden.json`,** because
  `fmath` is the normative trigonometry of both kernels.

**The glyph survey for turns.** Every candidate below passes the hard rules: it
is not an identifier character, and NFKC leaves it unchanged. "Mono" counts the
monospace fonts that carry the glyph, of 7 on the survey machine.

| Glyph | Mono | Result |
|---|---|---|
| `◌` DOTTED CIRCLE | 3 | **chosen (leaning).** A whole circle with nothing marked: `1◌` reads as one full turn. Shows no direction. |
| `◷` WHITE CIRCLE WITH UPPER RIGHT QUADRANT | 2 | runner-up. The marked quadrant invites `1◷` = a quarter turn; it can look like a clock dial (clockwise). |
| `⌒` ARC | 2 | an arc of no defined size; looks like `~` at small sizes |
| `◠`, `◜◝◞◟` | 2 | picture a fraction, so they read as a half or a quarter turn |
| `⅁` TURNED SANS-SERIF CAPITAL G | 1 | no established meaning; the mnemonic is a pun |
| `↺`, `⟲`, `⥀`, `⥁` | 0–2 | show a direction; a `mirror` makes the drawn direction wrong |
| `⌽` APL CIRCLE STILE | 2 | APL rotate, but it looks like `φ`, which is an Aitna constant |
| `⌮` ALL AROUND-PROFILE | 0 | the GD&T "all around" symbol, with another meaning in CAD |
| `⍜`, `⧂` | 1–2 | no meaning for a turn |
| `⎋` | 2 | the Escape key symbol (ISO/IEC 9995-7) |
| `꩜`, `֍`, `֎`, `࿊` (spirals) | 0 | a spiral never closes; several are religious or cultural symbols |
| `τ`, `θ` | — | identifiers; `0.25τ` would be implicit multiplication |

**The checks on `◌`.** It is a base character: category `So`, combining class
`0`, no decomposition, East Asian Width `N` (single-width in every terminal;
`°` is `A`). UAX #29 segmentation, measured with the Rust
`unicode-segmentation` 1.13.3 crate, makes `◌` its own grapheme cluster in
`rotz(0.25◌)`. It never combines with the character BEFORE it. A combining
mark AFTER it attaches, as it does after any base character. Both lexers
already refuse a stray combining mark outside an identifier (Python
`LexError`, Rust `REJECT … lex error: unexpected '\u{301}'`), so `0.25◌\u{301}`
cannot mean anything.

**The residual risks, all minor:**

- **The placeholder convention.** Unicode charts use `◌` as the base for a
  combining mark, and shapers DRAW a `◌` under a mark with no base. A screen
  can then show `◌́` where the file has no U+25CC. The lexer refuses the
  orphan mark. Its message should say "a combining mark with no base
  character; the dotted circle on screen is drawn by the font, not in the
  source".
- **Bidi.** `◌` is a neutral (`ON`); `°` is a European terminator (`ET`),
  which stays with its number. In a line that also holds right-to-left text,
  the DISPLAY can separate `◌` from its number. Every Aitna operator already
  behaves this way.
- **Look-alikes.** `°` is the only look-alike that could change meaning
  without an error, and Alex checked visually that the two are distinct.
  `0.25o` is a parse error, because the grammar has no juxtaposition. `○` is
  not in the grammar.
- **Font coverage — NOT a blocker (Alex, 2026-10-19).** The IDE owns its font
  stack (`ide/src/style.css`), so the IDE ships a font that carries `◌` if its
  current fonts do not. An author whose own editor lacks the glyph writes the
  ASCII twin `turns(q)`, which denotes the same value.

**To decide.** A blind-author eval probe asks what `1◌` and `0.25◌` mean. The
reading `1◌` = one full turn is the pass condition. The probe also measures
whether authors find the suffix from the cheatsheet at all.

### G.1 Probe round 1 — Haiku, 2026-10-19

**On Haiku at Alex's request.** The ratified probe policy names Sonnet
(DECISIONS, "Naming decisions on the language surface are eval-validated
before shipping"), so this round is a first signal, not a ratifying round.
Each probe was cold, with no tools and no context about the design. There
were 5 runs per variant.

| Variant | Input | Result |
|---|---|---|
| V1 | `rotz(0.25◌)`, `0.5◌`, `1◌`, `45°`, `pi/4`; no explanation | 3/5 turns (90°, 180°, 360°). 2/5 a small unit (one "a quarter of a degree", one radians). 0/5 read `1◌` as a quarter turn. 5/5 got the `°` and `pi/4` controls. Confidence 55–60 %. |
| V2 | the same with `◷` | 2/5 turns. 1/5 said "turns" but gave 0.25, 0.5, 1. 2/5 answered 0 for EVERY part, the controls included; one read the glyph as a clock or a time-of-day unit. Confidence 25–55 %. |
| V3 | a one-line entry (`0.25◌` is turns, `turns(0.25)` is the twin); write 90°, 30°, 3/8 turn, one 7-fold step, 270° with `◌` | 5/5 correct meaning (`0.25◌`, `0.375◌`, `0.75◌`; `1◌` = 360°). 5/5 ROUNDED 1/12 and 1/7 to decimals (6 to 17 digits). 3/5 said the values were not exact; 2/5 asked if `1/12◌` parses. |

**Findings.**

1. `◌` beats `◷` cold. The quarter misreading feared for `◷` did not appear.
   The clock reading did, and it broke the probes' reading of the controls.
2. With one line of documentation, the meaning of `◌` is not a problem.
3. **A suffix on `NUM` only defeats the exactness it exists for.** Authors
   round a fraction that does not terminate: `0.142857◌` is rational, but it
   is not `1/7`, and seven such steps do not close the circle. The exact layer
   reports that as `APART`, which is correct for the source and not what the
   author meant.
4. **A precedence trap.** If the suffix binds to `NUM`, as `%` does, `1/7◌`
   parses as `1 / (7◌)`: a valid expression with a silently wrong value.

**Revisions for round 2.**

- The suffix also applies to a parenthesized expression: `(1/7)◌` is a seventh
  of a turn.
- An angle suffix in a DIVISOR (`a / b◌`, `a / b°`) is an error, not an
  advisory. No author means "divided by an angle". The message suggests
  `(a/b)◌`.
- The cheatsheet entry shows a fraction example, because the probes copied the
  example's form.

### G.2 Probe round 2 — Sonnet, 2026-10-19

The entry given to every probe, with no other context and no tools:

> **Angles.** A bare number is radians: `rotz(pi/2)`. Two unit suffixes: `45°`
> is degrees, and `◌` is turns, where `1◌` is one full rotation: `0.25◌` is a
> quarter turn. A suffix glues to a number or to a parenthesized expression, so
> a fraction with no exact decimal is written `(1/7)◌` (a seventh of a turn).
> `turns(q)` is the ASCII spelling of `q◌`. A unit suffix inside a divisor, as
> in `1/7◌`, is an error.

The requests: 90°, 30°, 3/8 turn, one 7-fold step, 270°, half a 12-fold step,
40°. There were 5 runs per variant.

| Variant | Instruction | Result |
|---|---|---|
| V4 | use `◌` in every call | 10/10 cells exact in all 5 runs: `0.25◌`, `(1/12)◌`, `0.375◌` (one run `(3/8)◌`), `(1/7)◌`, `0.75◌`, `(1/24)◌`, `(1/9)◌` for 40°. `1◌` = 360 in 5/5. No run rounded a fraction. No run wrote `1/7◌`. No run reported anything unclear. |
| V5 | choose the spelling | 5/5 identical: `°` for each request stated in degrees (`90°`, `30°`, `270°`, `40°`), `◌` for each request stated as a fraction of a rotation (`0.375◌`, `(1/7)◌`, `(1/24)◌`). Every reason given was the same rule: "degrees where the request was in degrees, turns where it was a fraction of a rotation". |

**Findings.**

1. **The revision closes the round-1 defect.** With the parenthesized form
   documented, 0 of 35 fraction cells were rounded, against 10 of 10 in
   round 1. Every answer is exact: each degree value and each turn value is a
   rational multiple of a full turn.
2. **Authors use both suffixes, each for its own purpose.** Given the choice,
   authors write the unit the request was stated in. That supports shipping
   `°` and `◌` together: neither one replaces the other.
3. **The meaning of `1◌` is stable.** 5/5 in V4, and 5/5 in Haiku round 1 V3.

**Limits of this round.**

- The entry states the parenthesized form and the divisor error. The round
  shows that authors FOLLOW the entry. It does not show that the divisor error
  is never hit: nobody wrote `1/7◌`, but the entry warned them.
- The answers across runs are nearly identical. Five Sonnet runs on one
  prompt give little variance, so the sample has less information than its
  size suggests.
- These are micro-probes, not asset authoring. The ratifying evidence is a
  blind-author round with the `aitna-eval` skill, from the full cheatsheet,
  after the suffixes exist in both lexers.

## H. Design review round 1 (PR #11) — what each finding changed

| # | Finding (short) | Change |
|---|---|---|
| 1 | the decal is float32 ARITHMETIC, not storage; the f32-quantization caveat was wrong | §B rewritten; the queued ruling re-read; Part 0.1 (f64 transform) added; RESEARCH entry 5 corrected |
| 2 | the algebraic tier was never defined; Boehm's form is not closed under `+` | §C.2: the two tiers, the field `K`, the degree budget and ceiling, the `π`-only free-symbol rule (Schanuel) |
| 3 | Part 2 understated: the parser, all numbers, Rust, semantics, the wire, mesh-derived values | Part 2 rewritten: the exact shadow beside the f64, the closed wire node set, the survey list; Q7 |
| 4 | faces with no generating plane; how a plane id reaches a face | §C.6: inexact provenance and the mesh-level fallback; `MeshGL.face_id` and `_stamp_prov` cited; Part 3 |
| 5 | the gap is defined only for parallel planes; the region still reads kernel floats | §C.2 scope paragraph; the residue paragraph; Part 5 records it |
| 6 | the failure-2 diagnosis; Part 0.2 cautions | §B failure 2 corrected (count 3 divides 48 and fails); §D.2 cautions (item-4 slivers, `O(n²)`, corpus run first) |
| 7 | the consumer model left out the exported positions; profiles are not render targets | §C.3 exported-position term `g_exp`; §C.5 the render-target input; Q3 |
| 8 | the example said 2.42 m | §C.4: 4.10 m, with the calculation |
| 9 | `UNDECIDED` bound is `2p`; `p` normative | §C.2 table and the `2p < Δ_T(z_near)` condition |
| 10 | the retirement steps contradicted each other; LoD has no exit | the header (Parts 1, 2, 3, 5); Q1; Part 6 PARKED in DEFERRED |
| 11 | TODO, STATE OF PLAY and TECH_DEBT pointers stale | TODO caveats and a dated STATE OF PLAY note; TECH_DEBT pointer |
| 12 | `(1/7)◌` is a postfix operator, not a `%`-style suffix | §G: the grammar work list (rule, gluedness, divisor, sort, parsers, `fmath`) |
| 13 | "every renderer" overstated; plane count underestimated | §C.4 `EQUAL` message reworded; §C.2 float prefilter |

