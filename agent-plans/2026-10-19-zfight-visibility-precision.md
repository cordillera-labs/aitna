# `B-ZFIGHT` answers "will this render with z-fight artifacts" — an exact gap, a consumer's visibility model

**Status: DIRECTION RATIFIED by Alex 2026-10-19** (DECISIONS, "`B-ZFIGHT`
answers with an exact gap from the denotation and a visibility model from a
render target"). **Part 2's approach is RATIFIED as a direction** (DECISIONS, "The value
layer is EXACT; a float is a lowering", 2026-10-20). **No other Part is
ratified. Part 0.1 SHIPPED** (#13, with the
follow-up #14). **Part 1 is IMPLEMENTED, not ratified** (2026-10-20, branch
`worktree-agent-acdd5805cb7f00110`): the number type in both kernels, its
constants and its parity fixture, as a standalone module that nothing calls
yet (§E Part 1, §J.5). **Part 2 is RELEASED as IR 6.0** (approved by
Alex 2026-10-22; built on `zfight/part2-exact-values`, PR #28, the release on
`zfight/ir6-release`; §E Part 2, §J.6, §J.8): SHIPPED on merge. The
development switch is deleted. **Part 3 is SURVEYED and DESIGNED, and its rulings Q17 to Q25 are RATIFIED**
(Alex, 2026-10-22; branch `zfight/part3-survey`; §E Part 3, §K, DECISIONS).
**Part 0.2 is BLOCKED** until the within-part rule is designed
to meet the goal of a useful authoring lint (Alex, 2026-10-19; §D.2); its direction is ruled (Q11). Revised
after design review round 1 (PR #11; §H) and round 2 (PR #15; §I), and with
the measurements of §J. Do not implement a Part without checking this line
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

**After Part 0.1 (2026-10-19).** Seeds 19 and 31 (`count: 3`) now PASS: their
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

**Scope: co-facing planes that are parallel or NEARLY parallel.** Two faces
whose normals point the same way and differ by less than the angle bound
`θ_max` are a candidate pair. For an exactly parallel pair, `g` is the
distance between the planes. For a nearly parallel pair, the two planes meet
in a line and no single distance exists, so `g` is the MAXIMUM separation of
the two planes over their in-plane overlap. An exact test that called such a
pair "not parallel" would be failure 1 again, on the normal: `rotz(0.785)`
against `rotz(π/4)` differs by `4e-4` rad, and over a 0.5 overlap the faces
are at most `2e-4` apart, which z-fights. `θ_max` is Q8. The in-plane overlap
stays the existing exact test (`coplanar.coincident_region`), projected through
the plane frame of one of the two normals.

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
     `p/q` puts `q` into `N = lcm(4, q, …)`. The factor 4 is required:
     `cos(2πp/q) = (ζ + ζ⁻¹)/2` lies in `ℚ(ζ_q)`, but
     `sin(2πp/q) = (ζ − ζ⁻¹)/2i` needs `i`, and `i ∈ ℚ(ζ_N)` only when
     `4 | N`. (Example: `ℚ(ζ₇)`'s Gauss sum is `i√7`, so its only quadratic
     subfield is `ℚ(√−7)` and `i ∉ ℚ(ζ₇)`; `sin(2π/7)` is a root of
     `64x⁶ − 112x⁴ + 56x² − 7`.) An equivalent choice is the real field
     `ℚ(cos 2π/N)` with `4 | N`.
   - Each `√d` is the norm of a rational axis or vector:
     `geo.py::Mat4.axis_angle` normalizes the axis, which brings `√|a|²`. A
     `mirror` stays rational, because `nnᵀ/|n|²` is rational.
   - `K` is a field, so it is closed under `+ − × ÷`: the whole transform chain
     stays in it. Equality is a reduction to a canonical basis followed by a
     comparison of rational coefficients. A nonzero value of `K` has a sign
     that numeric refinement always finds in finite time, so `APART` is always
     decided.
   - **The degree budget.** `[K : ℚ]` is `φ(N) · 2^k` at most (less when a
     radical already lies in `ℚ(ζ_N)`). With the factor 4:
     `[ℚ(ζ₂₈, √2, √3) : ℚ] = 48`, and turns of `1/7`, `1/9` and `1/11` give
     `N = lcm(4, 693) = 2772` and `φ(2772) = 720`. Part 1 sets a normative
     degree ceiling. A comparison whose field exceeds it goes to the second
     tier and is reported as such. The corpus measurement (§J.2) puts the
     worst asset at degree 320 with the factor 4.
2. **The constructive tier (sound, not always decided).** A constructive real
   for every value outside `K`: an angle given in bare radians (`rotz(0.3)`),
   `exp`, `ln`, a `catenary`'s `cosh`, `atan2`. **One free transcendental
   symbol per comparison is sound, never two.** Either `π` (Lindemann proves
   it transcendental), or `w = e^{i/L}` for bare RATIONAL radian angles with a
   common denominator `L` (Lindemann–Weierstrass proves `e^α` transcendental
   for algebraic `α ≠ 0`, so `cos(r)` and `sin(r)` for rational `r` lie in
   `K(w)`, and polynomial identity in `w` decides equality). Not both, and no
   `eʳ` or `ln r` beside them: independence of two such symbols needs
   Schanuel's conjecture. Outside that, `EQUAL` needs a symbolic identity, and
   `APART` needs a numeric proof of a gap. A symbolic difference alone proves
   nothing.

**The three outcomes.** Each comparison of two parallel co-facing planes ends
in one of three states, at the normative evaluation precision `p` (one
constant, identical in both kernels, set by Part 1):

| State | Meaning | The exact layer reports |
|---|---|---|
| `EQUAL` | proved in `K`, or by a symbolic identity in the constructive tier | `g = 0` |
| `APART` | the sign of `g` is proved (in the constructive tier: `|ĝ| > p`) | an interval `[g⁻, g⁺]` with `g⁻ > 0` |
| `UNDECIDED` | the constructive tier only: the approximation `ĝ` has `|ĝ| < p` and no identity holds | the interval `[0, 2p]` (an approximation within `p` of `g`, with `|ĝ| < p`, gives `|g| < 2p`) |

`UNDECIDED` occurs only in the constructive tier, and it always FIRES: the
review treats it as `g_exp = 0` (§C.3). For a raster target that is the same
verdict the inversion gives anyway when `2p < Δ_T(n)`, because then
`z*(2p) < n`. The render-target input validates that condition: a
`raster-fixed` target with `near < 2p · 2ᵇ` is refused with a message. The
condition cannot be checked for `raytrace` or `sdf` until Part 4 measures them,
which is why the simpler rule, "UNDECIDED fires", is the rule.

**Implementations.** (Superseded in part by Part 1, §J.5: NEITHER crate below
passed the measurement, and the Rust constructive tier is a port of the
Python twin.) Rust: the algebraic tier is written in-house (polynomial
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
A canonical element of `K` hashes, so exactly parallel planes in `K` group by
hash, as the exact integer key does today (DECISIONS, "B-ZFIGHT coplanarity
is an exact predicate": the exact key made the neighbor-bucket probe
unnecessary). A float prefilter is needed only for NEARLY parallel pairs and
for constructive values. Its buckets must be wider than `2p` in offset and
`θ_max` in angle, and it must probe its neighbor buckets.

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
the EXPORTED vertices, composed with the exported NODE transforms in its own
float32 arithmetic, not `g`. Two facts set the error:

- GLB positions are float32, and `KHR_mesh_quantization` allows 16-bit
  positions.
- The GLB export writes joint nodes with a rest TRS and owned parts with
  `translation: −pivot` (`rust/aitna-wasm/src/realize.rs`, the node writers
  near lines 1251–1259 and 1516–1530). The consumer composes those in float32,
  which is failure 1's mechanism inside the consumer.

So let `q_eff` be the position error of a face after export: the float32 or
quantized step at the magnitudes of its local positions AND of each node
translation in its chain. Rounding moves a vertex of a plane with unit normal
`n̂` along `n̂` by up to `‖n̂‖₁ · q_eff / 2`, so the exported gap is an
interval: `g_exp ∈ [max(0, g − ‖n̂‖₁ · q_eff), g + ‖n̂‖₁ · q_eff]`. The
inversion reads the LOWER bound. A lower bound of 0 means the exported faces
can coincide. The `raytrace` and `sdf` rows read the scene in their own
precision and are measured in Part 4.

**The inversion.** For the lower bound `g_exp⁻` (which already uses `g⁻` from
the exact layer), the review solves `g_exp⁻ = Δ(z*)` for the view distance
`z*` beyond which the consumer stops resolving the pair:
`z* = √(g_exp⁻ · n · 2ᵇ)` for `raster-fixed`, `z* ≈ g_exp⁻ · 2²³` for
`raster-revz-float`. `g_exp⁻ = 0` gives `z* = 0`.

### C.4 The advisory

`B-ZFIGHT` fires when `z*` is less than the render target's maximum view
distance for the asset. It has three messages. All state exact numbers, so the
author can judge their own case:

- **`EQUAL`:** "parts 'decal' and 'floor' have coincident
  co-facing faces at z = 1/20 (0.05), exposed over 0.16000 of shared area.
  Which face the renderer shows depends on draw order and the depth test, not
  on the model; any change of transform or LoD makes it flicker." (Coincident
  triangles with identical vertices depth-test the same way every frame, so a
  static render can be stable. The defect is that the visible face does not
  follow from the source.)
- **`APART`:** "parts 'a' and 'b' have co-facing faces 1.0e-5 apart. Under
  target T (raster-fixed, 24-bit, near 0.1) they z-fight beyond 4.10 m. The
  target's maximum view distance is 50 m." (`√(1e-5 · 0.1 · 2²⁴) = 4.10`.)
- **`APART`, but the export can make the faces coincide (`g_exp⁻ = 0`):**
  "faces 1.0e-9 apart, below the export step (3.7e-9 at this position under
  target T); the exported faces can coincide." The word "coincident" is used
  only for `EQUAL`.
- **`UNDECIDED`:** "not decided; at most 2p apart", and the verdict of
  `g_exp⁻ = 0`.

**With no render target:** the review reports `EQUAL` pairs, plus each pair
that fires on at least one built-in target, and names that target (ruled,
Q2). The report floor is therefore the target table, not a free constant.
There is no "most conservative model": the `Δ` curves of the models cross, so
no model is conservative at every distance.

**What the review does not report (ruled, Q4).** Intentional coplanarity is
implicit in the authoring constructs, and the compiler resolves it: a mount
seats by the seating-depth law, `emboss` and `engrave` move a relief by an
authored depth, and a flush decal is painted into the host's material with no
geometry. `B-ZFIGHT` reports coplanarity that no construct explains. A
construct whose realization still leaves coplanar co-facing faces is a
compiler defect, and the construct's own advisory reports it.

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
- **Sources:** a render-target TABLE, keyed by name, may give a default per
  GLB profile name (for example `three` → `raster-fixed`, 24-bit). The fields
  stay OUT of the `Profile` struct: `profile.rs` states what a consumer CAN
  READ, never a scene setting, and its rows are measured, not guessed. The CLI
  and the IDE may take a target directly (`--render-target`). A Cycles render
  names `raytrace`; an EEVEE render rasterizes and names a raster model.
- **Validation:** a target whose parameters break the `UNDECIDED` condition of
  §C.2 is refused.
- **No target:** §C.4.
- **The export records its settings (ruled, Q3).** The render target, the
  export profile and the other export settings go into the export as metadata
  (in a GLB, the `extras` of `asset`). A format with no metadata field carries
  them in a comment.

Q3 is ruled: a setting of the IDE and the CLI; named built-in targets (Part 4); the default maximum view distance is the distance where the asset's extent covers less than one pixel, from the target's resolution and field of view.

### C.6 Faces with no generating plane, and inexact provenance

Some planar faces have no generating plane the exact layer can name:
`bevel` chamfers, `hull`, SDF meshing (`smin`), `shell` (solidify), relief,
partial-`revolve` and `sector` caps, and prim facets at the segment resolution
of a curved prim. Some VALUES are inexact for a structural reason: they come
from samples, an iterative solve or a realized mesh. The Part 2 survey (§J.3)
lists them: a sweep's or a path's box and `@ center` (read off `rail.pts`),
path length and `@ t` (quadrature plus Newton), sweep and loft charts, the seat
inset (bisection), relief meshes, and the FRAMES that `map (faces …)` reads
from a realized mesh. (`_faces_count` itself returns an exact integer.)

**The verdict:** such a face, or a plane built from such a value, carries
INEXACT PROVENANCE. The review then compares that face's MESH floats, which are
rationals, exactly:

- the gap between the mesh plane and the other face is computed exactly from
  the floats, and widened by a stated realizer error, giving the same three
  states and the same `z*` report as §C.4;
- for a MIXED pair (one exact face, one mesh face), the mesh vertices are
  tested against the exact plane, which is decidable;
- the advisory says the comparison is mesh-level.

The fallback set can be large: every face through `hull`, `smin`, `shell`,
relief, remesh, an untagged boolean operand, or a merged kernel face (below).
Part 2 counts it per asset; that count is the measure of how much Part 2
reaches.

**How a plane id reaches a mesh face — not solved by the existing provenance.**
- Rust carries per-triangle provenance through the boolean kernel in
  `MeshGL.face_id` (`rust/aitna-core/src/csg.rs`, `per_face_ids`). But the id
  is constant across the kernel's OWN coplanar face (`coplanar_id`), it is
  assigned first-wins (`face_prov.entry(..).or_insert`), and a whole operand
  goes untagged when pairing fails. Two generating planes that the kernel
  merges into one face — exactly the near-coplanar candidates — keep one id.
- Blender stamps ONE id per geometry node (`realize.py::_stamp_prov`; one id
  for all faces of a prim), and remesh drops the stamps.

So Part 3 designs per-face generating-plane ids in the prim builders, and
defines the verdict for a kernel face that holds more than one generating
plane: inexact provenance, reported. Part 2's survey counts both cases.

(2026-10-22: §K.1 corrects the first bullet. The kernel itself keeps a
per-triangle reference to the input triangle. The id is constant across a
kernel face because the PORT makes it so, in `per_face_ids`, to keep the
kernel output unchanged. §K.5 keeps that rule and gives a merged face a
MERGED record in place of a first-wins id. §K.8 also narrows the list at the
head of this section: the facets of a curved prim DO have an exact plane, in
`Q(ζ_N)` of the segment count, and a bevel flat keeps its input plane; only
the bevel strips and corners are new.)

## D. The interim, before Part 1

1. **Part 0.1 — apply the transform in f64 (cross-part half).** `_bake` and
   `_xform_mesh` apply the composed f64 `G.Mat4` to each vertex in Python
   floats and write each vertex once. Both kernels then round the same f64
   value. Failure 1 is expected to go green with no tolerance, and the
   kernels' f64 path noise (`0.1 + 0.2` against `0.3`) stays as the ratified
   ruling measured it. It changes every Blender-baked mesh by at most one
   float32 rounding, so it ships with a deliberate regold.

   **SHIPPED 2026-10-19 as #13, and the outcome differs from this paragraph's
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
2. **Part 0.2 — positive area for the within-part half. BLOCKED (Alex,
   2026-10-19)** until the within-part rule is designed to meet the goal of a
   useful authoring lint (DECISIONS, the `B-ZFIGHT` direction entry). The
   candidate rule: two co-facing faces in ONE part on the same exact plane are
   doubled when their in-plane overlap has positive area. It was MEASURED on
   the corpus (§J.1): it catches the radial fixtures and finds real overlaps
   today's identity test misses, but it also fires on boolean residue that only
   a tolerance could separate, and it costs about 23 times more. The four
   radial `test_geo.py` seeds stay red until the design lands. The measurement
   also found a contradiction in `coplanar.coincident_region` on
   `tower_crane`'s `yellow_super`, which is under investigation as possible
   shipped-code defect (§J.1).
3. **No tolerance.** A float32 tolerance in the reference alone breaks parity
   in the other direction.
4. **Docs.** RESEARCH records the float32 arithmetic residue. TECH_DEBT
   corrects the claim that the rule "catches every degenerate-instancing case".
   TODO corrects the GPU-less-sandbox hypothesis and caveats the queued f32
   ruling.

## E. Work breakdown (no Part is ratified)

- **Part 0 — the interim (§D).**
- **Part 1 — the number type (§C.2).** The first measurement is done (§J.2):
  86 % of the corpus's transform angles are rational turns (73 % straight from
  the source, 13 % through parameter defaults), 5.8 % are bare radians, and
  the worst field degree is 320 with the factor 4. Still to measure: the
  count of constructive-tier COMPARISONS (not sites), and the share of bare
  radians that are rational (the `w = e^{i/L}` tier of §C.2). Then write
  the algebraic tier in both kernels, choose the constructive crate
  (`hyperreal` or `realistic`, each against the listed operations, cost per
  plane, and termination on every corpus plane), and write the Python twin.
  Set `p`, the degree ceiling and the canonical basis as normative constants.
  Grade both kernels on one committed fixture.

  **IMPLEMENTED 2026-10-20, not ratified** (§J.5 has the measurements). The
  modules: `aitna/exact_field.py`, `aitna/exact_real.py`, `aitna/exact.py`;
  `rust/aitna-core/src/exact_field.rs`, `exact_real.rs`, `exact.rs`. The
  fixture: `grammar_freeze/exact_cases.json` (48 cases, generated by
  `grammar_freeze/gen_exact_cases.py`), graded by `aitna/test_exact.py` (in
  the Python gate) and `rust/aitna-core/tests/exact_parity.rs`. The
  measurement script: `tools/measure_exact.py`. Nothing in the evaluator, the
  IR or the wire calls the modules: that is Part 2.

  **The normative constants of Part 1.** The plan does not say where they
  belong in `spec/`. The proposal is a new section "Exact values" in
  `spec/aitna_operational_semantics.md`, filed when Part 2 makes them
  observable; until then this list is the record. Each is a constant of the
  same name in both kernels, and the fixture asserts the values.

  | Constant | Value | Ruled by | Meaning |
  |---|---|---|---|
  | `P_BITS` | 64 | Q2 | `p = 2^-64`, absolute |
  | `DEGREE_CEILING` | 512 | Q2 (provisional) | the largest field degree of the algebraic tier |
  | `NODE_CAP` | 256 | Alex, 2026-10-20 (PR #19; §J.5) | above it, a constructive comparison is INEXACT |
  | `EVAL_BITS` | 128 | Part 1 | the numeric step reads `a - b` to `2^-128` |
  | `PRE_BITS` | 72 | Part 1 | a coarse first read; it never changes the outcome of the read at 128 bits |
  | `SYM_TERM_CAP` | 4096 | Part 1 | the largest polynomial (and product of term counts) of the symbolic step |
  | `TRIAL_BOUND` | 2^16 | Part 1 | a radicand is factored by trial division below it; an unfactored cofactor makes `sqrt` constructive |
  | `LOWER_BOUND_CAP` | 2^15 bits | Part 1 | the engine's deepest search for a nonzero magnitude |

  **The canonical basis (normative).** A field is `(N, P)`: `N` is 1 or a
  multiple of 4, and `P` is the sorted primes `p` whose `√p` is NOT in
  `Q(ζ_N)` (an odd `p` with `p ∤ N`, or `p = 2` with `8 ∤ N`). An element is a
  map from `(S, e)` to a nonzero rational, for the basis element
  `ζ_N^e ∏_{p∈S} √p`. The exponents are the Zumbroich basis (the one GAP uses)
  with one change: for an odd prime the dropped leading digit is `p − 1`, not
  `0`, so `1` is a basis element and a rational is one term. In symbols: with
  `c_p = e (N/p^ν)^{-1} mod p^ν` and `t_p = ⌊c_p / p^{ν−1}⌋`, `ζ_N^e` is in the
  basis iff `t_p ≠ p − 1` for each odd `p | N` and `t_2 = 0`
  (`exact_field.py::Field._reduce_root`). The field of a value is the
  compositum of the fields of its leaves; it is not reduced to the smallest
  field that holds the value (TECH_DEBT; Part 5 needs it to hash).

  **What Part 1 decided beyond the plan text** (judgement calls, not
  ratified):
  1. **No crate for the constructive tier.** `hyperreal` 0.13.0 does not
     terminate when it constructs nested trigonometry, and `realistic` 0.8.2
     has no `atan2` (§J.5). The Rust engine is a line-for-line port of the
     Python twin, so the two kernels compute the SAME digits, and the
     fixture pins the integer `A` of every numeric case. This removes the
     band in which two different engines could disagree.
  2. **The symbolic step proves EQUAL by a FORMAL identity** in a Laurent
     polynomial ring over `K` whose atoms are `π`, `w = e^{i/L}` and each
     opaque sub-tree (by structure). A formal identity is a proof for any
     atoms, so the step is sound with two symbols too; §C.2's one-symbol rule
     is the condition under which it is also COMPLETE. The step never
     proves APART: the numeric step does.
  3. **INEXACT is a fourth outcome of the API,** returned only by the node
     cap. It is a route, not a verdict: the caller lowers the values (Q9) or
     compares the mesh (§C.6).
  4. **The node count counts TREES** (a shared sub-tree once per use), after
     the fold, in which each maximal algebraic sub-expression is one leaf.
  5. **`sqrt` in the algebraic tier takes a rational only** (an axis norm is
     one, §C.2). The `sqrt` of an irrational value is constructive.
  6. **The leaf field of `cospi(r)` is `Q(ζ_N)`, `N = lcm(4, q)`**, `q` the
     denominator of the turn `r/2`, except that a value Niven's theorem makes
     rational is in `Q`.
  7. **An APART from the algebraic tier has its sign at any gap** (refinement
     until the sign is proved); only the constructive tier reports UNDECIDED.
- **Part 2 — an exact value chain from the parser to lowering.** Today exactness
  is lost before the evaluator runs. Python's `Num.val` is a `float`
  (`aitna/ast.py`); the Rust AST keeps the literal's text. Every number is
  affected, not only angles: a cube's size feeds the plane offset `D`, `deg` is
  `math.radians` (`vocab.py`), and both evaluators collapse angles to f64
  (`evaluator.py`'s `rotz` builds `G.Mat4.rot("z", self.eval(…))`;
  `eval.rs`'s `rotx|roty|rotz` arm calls `as_f64()` then `Mat4::rot`). The IR's
  `Xf` (`aitna/bpy/geo.py`) holds a `Mat4`, and the wire writes 16 floats.
  Part 2 changes five things. **Its approach is ratified (Q10, Alex
  2026-10-20): the value layer is EXACT, and a float is a lowering** (DECISIONS,
  "The value layer is EXACT; a float is a lowering"). An earlier draft put an
  exact SHADOW beside an f64 value layer; that is superseded.
  1. **Each numeric value IS its exact design value.** It is an exact value of
     §C.2 (a `K` element, or a constructive expression), or an explicitly
     INEXACT f64 (§C.6) where no exact form exists. The evaluator computes
     with exact values; a backend lowers them to floats.
     - **Discrete operations decide on the exact value:** comparisons,
       `where`, `floor`, `ceil`, `round`, `count:` and every `int(round(…))`
       count, `min`/`max` selection, `abs`, indexing. `floor(L / pitch)` is 3
       when the design value is 3, even where today's f64 arithmetic gives
       `2.999…` and 2. A program whose f64 arithmetic decided differently
       therefore CHANGES MEANING; that is correct by the denotation, and the
       corpus count of such ties is measured before implementation (§J.4). The
       language has no `if`; the Part 2 survey found about 40 such call sites in
       Python and 25 in Rust, plus about 10 internal tolerance branches that
       change structure (§J.3).
     - **On an INEXACT operand,** a discrete operation decides on the f64 and
       its result is exact (an integer is exact), so inexactness does not
       spread through counts.
     - **The first scope is the algebraic tier:** literals, constants, field
       arithmetic, transform parameters, prim sizes, ring and radial steps
       (§J.2: about 86 % of the corpus's transform angles). Everything else is
       INEXACT until it moves into an exact tier, one operation at a time.
     - **Implementation shape.** Python: an `Exact` number class that does NOT
       subclass `float`, so each of the 121 `float(…)` coercions in
       `evaluator.py` becomes an explicit lowering point or raises. Rust:
       `Val::Num(f64)` becomes `Val::Num(Exact)`, one type swap through the
       same roughly 70 patterns and 86 `as_f64()` calls (§J.3). Constructive
       values stay lazy until a lowering asks for digits.
     - **Ruled (Q9):** a `param_values` input crosses the API as a rational
       STRING, part of this Part; a frame `map (faces …)` reads from a
       realized mesh is INEXACT, and a frame the IR names exactly stays
       exact; an undecidable discrete operation decides on the f64 lowering.
       **Still to state** (Q9):
       animation (the exact layer reads the rest pose); imports (the library
       IR and instance records carry the exact `Xf` chain); a canonical form
       for constructive trees (IR Invariant 4, determinism). The depth cap
       that sends a runaway constructive tree to INEXACT is ruled (Q2): a
       normative node count that Part 1 sets.
     - **The regold.** Lowering from exact values rounds once, where today's
       arithmetic rounds at every step, so most goldens change bits once (IR
       wire, mesh, review), as one deliberate regold. It also removes the f64
       path noise behind the `f64-exactness` pin class (`0.1 + 0.2` against
       `0.3`; `conveyor_tee`'s `3e-16`), because both kernels round the same
       exact value.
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
     `add`, `mul`, `neg`, `inv`, and `inexact` (the f64 only). The set has no
     `exp`, `ln` or `cosh` node, so those constructive values cross the wire
     as `inexact` and the review evaluates them from the source. A closed set of
     data nodes keeps IR Invariant 5 ("no behavior smuggling"): nothing on the
     wire is code. Exact lengths such as `2*pi*r` or `sqrt(2)` use the same
     nodes. This changes the meaning of `Xf` on the wire, so it is an IR MAJOR
     change. Each consumer (Blender, Rust, the IDE, GLB export) lowers the
     chain itself, so the lowering gets its own golden parity fixture.

  **The survey is done (§J.3).** It found about 80 Python and 85 Rust functions
  to change. It named four approaches, and Q10 chose a fifth (above): (a) fold
  exact values from the AST at review time; (b) a separate exact evaluator
  keyed by source span and copy path; (c) a narrow exact shadow beside the f64;
  (d) recovering exact turns from the f64, which is unsound. Its two blocker
  candidates were for a SHADOW (no room in Rust's `Val` types; a silent loss
  through a Python `float` subclass). Under the ratified approach they become
  the type swap and the explicit lowering points of item 1.

  **RELEASED as IR 6.0 (2026-10-22, branch `zfight/ir6-release`; §J.8):**
  `IR_MAJOR` = 6 in both kernels, the switch below deleted, the wire
  goldens regolded. The rest of this paragraph is the history of the build.

  **IMPLEMENTED 2026-10-21 behind the IR 6.0 development switch, not
  released** (branch `zfight/part2-exact-values`; §J.6 has the measurements).
  The switch is `aitna/ir6.py` / `aitna_core::ir6` (`AITNA_IR6=1`), OFF by
  default, after the 4.0 build order: with it OFF both kernels compute in f64
  and emit 5.x, byte-identical to every golden. Unlike the 4.0 switch it
  governs the value layer AND the wire, because an exact value layer under a
  5.x wire would change the bits of the 5.x goldens. The RELEASE commit that
  turns 6.0 on and regolds is NOT made: ruling S9 lets other 6.0 constructs
  join it. `tools/ir6_release_regold.sh` is the prepared regold; §J.6 lists
  every golden it changes and why. `spec/aitna_operational_semantics.md` §7.1
  is the normative text of the switch-ON behaviour.

  The modules: `aitna/exactnum.py` and `rust/aitna-core/src/exactnum.rs` (the
  number `Exact` / `Num`, its lowering, its canonical wire form),
  `rust/aitna-core/src/wire6.rs` (the `$x` side records and the 6.0 rewrite),
  the exact `Mat4` in `aitna/bpy/geo.py` and `rust/aitna-core/src/mat4.rs`.
  The fixture: `grammar_freeze/exact_lowering_cases.json` (70 cases,
  `grammar_freeze/gen_exact_lowering.py`), graded by `aitna/test_exactnum.py`
  (in the Python gate) and `rust/aitna-core/tests/exactnum_parity.rs`. With
  the switch ON, `grammar_freeze/ir_equiv` gives 432 / 432 shapes byte-exact
  between the kernels.

  **The rulings Q13, Q14 and Q15, BUILT 2026-10-22** (same branch, same
  switch; DECISIONS, "The exact value layer's wire form and its frames"):
  Q13, an INEXACT value is a bare JSON number and a reader refuses an
  `inexact` node; Q14, `exact_field.reduce` writes each coefficient in the
  smallest field that holds it, so equal values write equal bytes (the
  fixture's `equal_bytes` groups); Q15, the stamp `Frame` binder,
  `frame(...)` / `pivot(...)` of exact inputs and `solid @ center` /
  `about: center` are exact frames, which closes the `rotation_pivot`
  mismatch with the switch ON. The second half of Q15, `@ (u, v)` on a prim
  face, is NOT built: it reads a chart, and charts are a lowering in the first
  scope. It is PARKED in DEFERRED ("An exact frame for `@ (u, v)` on a prim
  face"), with its trigger.

  **The pre-release items, BUILT 2026-10-22:** the API entry points take a
  rational-string parameter (`compile::params_from_json`, read by the CLI
  `--params`, the wasm entry points, `ide.rs` and `synthesize.rs`); the wasm
  module honours the switch (`ir6_set`, `?ir6=1` in the IDE); the checker's
  `W-WHERE-REST` folds on the value layer; and the Rust evaluator calls
  `hash` and `rand` (`exactnum::hash01_num` / `rand_num`), which it did not
  call before. The IDE's JavaScript needs no change: it reads no exact
  position.

  **Exact joint pivots, axes and rests, BUILT 2026-10-22** (Q16 below, its
  recommendation taken): an `axis(...)` / `segment(...)` value of exact points
  and a selector of an exact frame carry their exact pair (`XTup`,
  `compile::XAnchor`); a joint row computes its exact pivot, axis and rest
  beside the f64 ones (a frame, axis or segment target, posed exactly by the
  seat; the exact rest, scaled for a ratio slide and a ratio hinge), and an
  instance pose carries the record by the pseudovector law. The joint and
  anchor nodes keep the lowering in their fields and carry the exact values in
  `x` on the 6.0 wire. The JavaScript pose port reads the lowering. With the
  switch ON, 432 / 432 shapes are byte-exact between the kernels. Nothing in
  the Part 2 scope is open before the release commit.

  **What the build decided beyond the plan text** (judgement calls, not
  ratified):
  1. **The number is a polynomial in `π` over `K`,** not `K` alone: `π` is
     the one formal symbol that §C.2 already proves decidable (Lindemann), so
     `pi / 4`, `deg(45)` and `2 * pi * r` stay exact and their turns are
     read off the `π` coefficient. Division is exact only by one term `c π^m`.
  2. **The first scope is closed and the same in both kernels.** The value
     layer (literals, constants, arithmetic, `sqrt`, trigonometry of `r π`,
     the discrete operations, indices, counts, parameter values), the
     transform constructors (`move`, `scale`, `rot*`, `rotate`, `mirror`'s
     reflection), the layouts (`linear`, `ring`/`radial`, `grid`, `map`),
     prim params, extrude heights and revolve angles. EVERYTHING else lowers
     at an explicit point: `_v3` / `v3()`, a frame VALUE (a binder, an
     anchor, `f.origin`), a chart coordinate (`_axis_positions`), a
     `connect` endpoint, an AABB anchor, a seat. The Python evaluator is duck
     typed, so an exact value reaches more code than the Rust port reaches;
     each place where that made the kernels disagree became an explicit
     lowering point (RESEARCH, "An exact value in a duck-typed kernel").
  3. **A geo node holds the lowering, and the exact value rides in a side
     record (`x`, `$x`).** Every realizer, chart and review keeps reading
     floats; only the 6.0 codec reads the record. A `Mat4` keeps its 16
     exact entries AND its chain: the entries compose exactly, the chain is
     what the wire carries.
  4. **A matrix given entry by entry is INEXACT.** The exact matrices are a
     closed list of constructors and their products and inverses, so the
     Python port cannot become exact where the Rust port is not.
  5. **The chain is not normalized.** Two adjacent translations stay two
     factors; the identity is the empty chain `[]`; an inverse or a
     reflection is one `mat` factor of 12 exact entries.
  6. **The wire's `inexact` node is a bare JSON number** (Q13, RULED).
- **Part 3 — plane provenance through placement and booleans. NEEDS A
  REDESIGN before it can be ratified** (round 2, finding 4). Each planar face
  of a prim, extrude cap, sweep end and loft cap gets its generating plane,
  mapped by the Part 2 chain. A face of a boolean result is a piece of an input
  face and inherits its plane id. The existing provenance cannot carry it
  (§C.6): Rust's `MeshGL.face_id` groups by the kernel's coplanarity, and
  Blender stamps one id per node. Part 3 designs per-face ids in the builders
  and the verdict for a merged kernel face.
  **Direction RULED 2026-10-20 (Alex)** (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): in Rust, carry a plane id per
  triangle through the kernel IF the kernel keeps a reference from each output
  triangle to its input triangle; in Blender, test each output face against the
  candidate planes within the stated realizer error; where neither works, the
  face is INEXACT and reported. The first step is to read what the kernel keeps.

  **SURVEYED and DESIGNED 2026-10-22, not ratified** (branch
  `zfight/part3-survey`; §K holds the survey, the measurements and the
  design). The answer to the first step: **the kernel keeps the reference.**
  Each output triangle of a `manifold-rust` boolean holds a copy of the
  reference of the input triangle it was cut from, and the export writes its
  `face_id` per triangle (§K.1). The constraint is that `face_id` takes part in
  the kernel's face identity, so a plane id must be constant across each
  kernel coplanar face, or the kernel output changes. The design (§K.5) adds a
  third per-triangle layer, the PLANE layer, beside `prov` and `tex`: each
  builder states the exact plane of each planar face from its exact
  parameters, each `Xf` maps the plane by its exact matrix, the kernel carries
  the plane id in the same `face_id` channel as `(prov, tex)`, and a kernel
  face that holds two exact planes gets one MERGED record, which the review
  resolves per triangle. Under the design every row of §J.7 gets its true
  verdict, except row 12, which also needs the Part 0.2 exposure
  test, and seven rows that other work owns (§K.6: a realizer fix, the parked
  charted frame, Part 0.2). The design needs no new wire field. The work
  breakdown is §K.7, and the open questions are Q17 to Q25 (§F).
- **Part 4 — visibility models.** Verify each row of §C.3, measure `raytrace`
  and `sdf`, and define the render-target input of §C.5. The built-in targets
  are NAMED consumers, because an author knows the engine, not its depth
  format (Q3): Unreal, Unity, Blender (EEVEE and Cycles separately), Maya (the
  viewport and Arnold separately), and the web (three.js). A consumer whose
  defaults differ by pipeline (for example Unity's URP and HDRP) gets one target
  per pipeline. Each target's model and parameters are MEASURED or read from
  the consumer's documentation, with the source recorded, as `profile.rs` rows
  are.
- **Part 5 — the advisory.** The three messages of §C.4, the regold of
  `aitna/golden/geo_review/`, the retirement of the float rule, and the record
  of the residual region divergence (§C.2).
- **Part 6 — LoD. PARKED** (DEFERRED, "`B-ZFIGHT` per LoD level"). LoD does not
  change a consumer's depth buffer; it changes the MESH, and decimation can
  create or remove coincidences. The review would run per exported level, each
  with its view-distance band. Trigger: Aitna exports LoD levels.

## F. Open questions (LIVE)

- ~~**Q1.**~~ CLOSED 2026-10-19: Part 0.1 (#13) turned failure 1 green.
- ~~**Q2.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): `p = 2⁻⁶⁴` absolute; the
  degree ceiling is 512, provisional; the depth cap is a normative node count
  that Part 1 sets; with no render target, the review reports a pair that
  fires on at least one built-in target and names it. The measurements that
  can revise the ceiling are in DEFERRED.
- ~~**Q3.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): the render target is a setting
  of the IDE and the CLI, never source; an export records its settings as
  metadata (§C.5). The built-in targets are NAMED consumers (Unreal, Unity,
  Blender's EEVEE and Cycles, Maya, the web), each mapped to a visibility
  model by Part 4. The default maximum view distance is the distance where the
  asset's extent covers less than one pixel.
- ~~**Q4.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): NO declaration. Intentional
  coplanarity is implicit in the authoring constructs (mount, relief, decal),
  and the compiler resolves each to a correct output. `B-ZFIGHT` reports
  coplanarity that no construct explains. A construct whose realization still
  leaves coplanar faces is a compiler defect that its own advisory reports.
- ~~**Q5.**~~ PARKED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): coaxial curved walls are in
  DEFERRED, with a corpus count as the trigger.
- ~~**Q6.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact
  value layer and the `B-ZFIGHT` inputs"): `turns(q)` and the `◌` suffix are
  both ratified, in the shape of §G. Their exactness needs Part 2; the
  `cospi`/`sinpi` gain does not.
- ~~**Q7.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): the regold commit lists each
  tie that changes an output; no advisory (§J.4).
- ~~**Q12.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): a computation over realized mesh
  data is a lowering; it decides exactly on its floats. A decision with a
  documented intent inside it (the relief's equal-area tie rule) uses a float
  filter in front of an exact predicate.
- ~~**Q8.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): no free constant. A pair with
  an overlap diameter `L` at angle `θ` is a candidate only if
  `L · sin θ ≤ Δ_T(z_max)`; with no target, the bound comes from the built-in
  targets. The prefilter uses the part extent as `L`.
- ~~**Q9.**~~ RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): `param_values` cross the API
  as rational strings, in Part 2; a frame read from a realized mesh is
  INEXACT, and a frame the IR names exactly (an `@` anchor on a prim face)
  stays exact; a discrete operation that cannot decide a constructive value
  decides on its f64 lowering; the exact layer reads the rest pose; the library
  IR carries the exact `Xf` chain; a constructive tree keeps its construction
  order, with no normalization beyond the algebraic tier.
- ~~**Q10.**~~ RULED 2026-10-20 (Alex): the value layer is EXACT and a float is
  a lowering — "the long-term direction of the language, in line with the
  philosophy that the denotation is renderer-agnostic" (DECISIONS). The first
  scope is the algebraic tier.
- **Q11.** The within-part rule (Part 0.2 STAYS BLOCKED until designed).
  DIRECTION RULED 2026-10-20 (Alex) (DECISIONS, "Rulings on the exact value layer and the `B-ZFIGHT` inputs"): first, overlaps between the
  instances of ONE instancing operator (`radial`, `linear`, `grid`, scatter),
  decided from the exact instance transforms; later, pairs from distinct
  generating planes, after Part 3. Boolean residue shares its operand's plane,
  so neither step needs a tolerance. Its inputs are §J.1 and §J.7.2 (the
  exposure test reads the pair only, so a third part or a sealed cavity gives a
  false positive; probes `covered_bottoms`, `sealed_cavity`; and the within-part
  rule reads the mesh, not the solid; probe `welded_slab_stack`, whose cause was a
  reference defect, FIXED 6f8b2a1: the within-part rule still reads the mesh). Still to
  design: the message, the exposure test, and the cost on the corpus.
- ~~**Q13.**~~ RULED 2026-10-21 (Alex) as recommended (DECISIONS, "The exact value layer's wire form and its frames"). Found by the Part 2 build. How does the 6.0 wire spell an
  INEXACT value? Change 5 lists an `inexact` node. The build writes a bare
  JSON number instead, at every position, because no exact expression can
  hold an inexact leaf (an operation with an inexact operand is inexact), so
  a tagged `["inexact", f]` would only appear where a bare number already
  says the same. **Recommendation:** keep the bare number and drop `inexact`
  from the node set; a reader tells the two apart by the JSON type (a number
  is an f64, a list headed by a node name is exact).
- ~~**Q14.**~~ RULED 2026-10-21 (Alex) as recommended (DECISIONS, "The exact value layer's wire form and its frames"). Found by the Part 2 build. The canonical wire form of an
  irrational value depends on the field the value was computed in: the field
  is the compositum of its leaves and is not reduced (the Part 1 TECH_DEBT), so
  `sqrt(2)` and `2 cospi(1/4)` are equal but write different bytes. Both
  kernels build the same field for the same program, so the 6.0 wire is
  deterministic and the kernels agree (432 / 432). **Recommendation:** reduce
  each coefficient to the smallest field that holds it before the 6.0 release,
  so that equal values write equal bytes; the reduction is the same one Part 5
  needs to hash a plane.
- ~~**Q15.**~~ RULED 2026-10-21 (Alex) as recommended (DECISIONS, "The exact value layer's wire form and its frames"). Found by the Part 2 build. Ruling Q9 says a frame the IR
  names exactly (an `@` anchor on a prim face, a stamp frame) stays exact. The
  first scope makes every frame VALUE inexact (a `Frame` binder, an anchor,
  `f.origin`, `@ center`), because the Rust `Val::Frame` holds f64 arrays and
  an exact frame needs the exact AABB of a posed prim in both kernels.
  **Recommendation:** make frames exact as the next step of the scope, in this
  order: the stamp `Frame` binder (its matrix is exact already), then `@` on a
  prim face (the exact `_prim_aabb` through the exact `Xf` chain).

- ~~**Q15, second half.**~~ PARKED 2026-10-22: an exact frame for `@ (u, v)`
  on a prim face reads a chart, and a chart is f64 in the first scope. It waits
  until the charts move into an exact tier (DEFERRED, "An exact frame for
  `@ (u, v)` on a prim face", which gives the trigger).
- ~~**Q16.**~~ RULED 2026-10-22 (Alex): (b), as built (DECISIONS, "The exact value layer's wire form and its frames"). Found by the exact-joint
  build. Where does the exact pivot, axis and rest of a joint go on the 6.0
  wire? (a) in place of the f64 fields, as a prim's params and a `Mat4`
  chain do; (b) BESIDE them, in a record `x`, with the fields holding the
  lowering. (a) makes every rig consumer an exact reader: the rig math, the
  glTF export, the review and the IDE's JavaScript pose port, which would need
  a correctly rounded lowering of `cospi`, `sqrt` and `π` in JavaScript.
  **Recommendation (built): (b).** The lowering is unique (correctly rounded),
  so every consumer reads the same f64 with no exact reader, and the record
  serves the consumers that need the exact value (the review, a later
  `B-ZFIGHT` Part). The cost is the bytes of the record. The same rule holds
  for an `axis` or `frame` anchor node.

The questions below were opened by the Part 3 survey and design (§K,
2026-10-22). None is ruled.

- **Q17.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The verdict for a merged kernel face.** A kernel coplanar face can
  hold triangles of two DIFFERENT exact planes (the kernel groups within its
  own tolerance). (a) Give each exact plane its own `face_id` and let the
  kernel keep the two faces apart: the kernel output changes at those faces
  (at most 368 faces in 17 files, §K.1). (b) Give the whole face one MERGED
  record that lists the candidate planes; the kernel output stays
  bit-identical, and the review resolves each output triangle against the
  candidates (§K.5, D4). **Recommendation: (b).** It keeps the ratified law that
  a layer on `face_id` does not change the kernel output (RESEARCH, "The
  kernel's `face_id` can carry a second triangle layer"), and the resolution
  routine is the same one the Blender reference uses (D8).
- **Q18.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **Facet planes.** The side facets of `cyl`, `cone`, `sphere` and
  `revolve` depend on the segment count, not on the denotation of a curved
  surface. (a) INEXACT. (b) EXACT with a `facet` flag: the plane is exact in
  `K` for the normative segment count, and the message says that the two
  tessellations coincide. **Recommendation: (b).** Both kernels use the same
  segment counts, so two equal cylinders on one axis DO z-fight in every
  consumer (§J.7 row 1), and so do a 32-gon and its quarter turn (§J.7.1 row
  11; §J.7.3 item 1 reaches the same conclusion). Different tessellations of
  one curved surface stay with the parked Q5.
- **Q19.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The exact vertex lowering.** A leaf vertex whose local position and
  matrix are exact is lowered ONCE from its exact image
  (`Mat4::xform_point_x`, then the correctly rounded lowering), so equal
  exact coordinates give equal floats and the rounding keeps their order.
  (a) Every exact vertex. (b) Rational vertices only in the first scope; a
  vertex in an irrational field (a facet vertex `r cos(2πk/n)`) keeps today's
  f64 path. **Recommendation: (b), then measure (a).** The law that makes it
  sound: the lowering of an exact vertex is a function of its exact value
  only. In (b), a value is rational or it is not, so two vertices with one
  exact value take one path. Measure the cost of `K` arithmetic per vertex
  (§J.4: 36 µs per sparse multiply in Python) before (a).
- **Q20.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The in-plane region residue.** Two faces on one exact plane can
  touch along a line in the denotation (§J.7 row 10) while their realized
  triangles overlap by a sliver. **Recommendation:** decide the region
  EXACTLY when both faces are exact leaf polygons (D6); otherwise read the
  realized triangles in the exact plane's frame, and do not fire on an
  overlap whose width is below the stated realizer error of Q24. Report such
  an overlap in the review's details as mesh-level, with its width.
- **Q21.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The Blender reference: test only, or stamp and verify.** The ruling
  says the reference tests each output face against the candidate planes.
  (a) Test each final face against every plane of the leaves behind its
  `aitna_prov` id. (b) Test each LEAF face against its leaf's planes, where the
  error is one f32 rounding, stamp the result in a face attribute
  `aitna_plane`, let the EXACT boolean and the join carry it, and verify each
  final face against its stamped plane. **Recommendation: (b).** It is the
  ruled test, applied where the test is tight. The candidate set of (a) is
  every copy of a `mirror` or `radial` leaf, which makes ambiguity common.
- **Q22.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The `align_z` snap band.** `eval.rs::align_z` and
  `aitna/bpy/evaluator.py::_align_z` return the identity when the unit span direction
  has `z > 0.99999`. Inside that band the realized strut axis is `+Z`, not the
  span, so the strut does not reach its end frames. An exact cap plane from
  the span would then disagree with the mesh. **Recommendation:** make the
  branch exact (`d` parallel to `+Z` or `−Z`), in both kernels, as a defect
  fix with its own regold, before Part 3 builds the strut planes.
- **Q23.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The `extrude` and `shell` second sheet.** Today both caps of an
  extrude, and both skins of a shell, carry the profile's provenance id.
  **Recommendation:** the plane layer gives the second sheet its own plane
  record (the profile plane moved by `h` along the unit normal, exact when
  `|N|²` is rational), and the provenance layer stays as it is.
- **Q24.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The stated realizer error.** §C.6 and Q20 widen a mesh-level
  comparison by a realizer error, and each kernel must state its value.
  **Recommendation:** Rust: the kernel's export tolerance
  (`max(tolerance, f32::EPSILON · bbox scale)`, `manifold_meshgl.rs`
  `get_mesh_gl`) plus one f32 step of `csg::quantize`. Blender: the weld radius
  of `realize.py::_clean_coincident` (`1e-6`, or `_COARSE_WELD = 5e-5` when it
  is gated) plus one f32 step. Each value is a constant beside the code that
  causes it, and the review reads it from there.
- **Q25.** RULED 2026-10-22 (Alex): the recommendation below (DECISIONS, "Rulings on `B-ZFIGHT` Part 3"). **The landing order with Part 0.2** (§J.7.2 item (d), §K.7). Carrying
  the plane value through a union cures the mixed precision of §J.7.1 rows 13
  to 15, 22 and 23, and turns row 12 (`block_and_tackle`, a sealed cavity) into
  a Rust false positive. **Recommendation:** slice 3.3 (the kernel carry) lands
  with or after the scene-level exposure test of Part 0.2. Slices 3.1 and 3.2
  can land first; they do not move row 12.

## G. Angle-unit suffixes (a language-surface question, 2026-10-19)

**Status: RATIFIED by Alex 2026-10-20 (Q6): `turns(q)` and the `◌` suffix, in the shape below** (the postfix operators, gluedness, the divisor rule, the one-code-point rule).
**BUILT 2026-12-27** in the spec, the three parsers, both checkers and both
evaluators. The wire does not change: a unit gives the exact turn that IR 6.0
already carries. As built:

- **The divisor error is `E-UNIT-DIV`, a checker code** (GRAMMAR_SPEC §9.1;
  DECISIONS Q6). It covers a unit at any depth of the divisor.
- **The result sort is `Scalar`, as for `deg`.** The checker has no sort that
  marks an angle result; the numeric-sorts plan owns that design.
- **`cospi`/`sinpi` have no production caller yet.** The exact layer gives the
  exact quarter turn, and it lowers each entry once. `fmath` holds the two
  functions, and the golden pins them, for the realizer that needs them.
- **Still to do:** the blind-author `aitna-eval` round of §G.2.

This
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
- **The other GRAMMAR_SPEC sections:** §1.3 (two new tokens; today a stray
  `°` is a lex error), the §4 precedence table (a postfix-unit row above
  unary), the §6 glued list, and §9.1's pass classification for the divisor
  error.
- **`frac◌` is refused.** The operand is a `NUM` or a parenthesized
  expression, not a name. The message points to `turns(frac)` or `(frac)◌`.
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
| `◌` DOTTED CIRCLE | 3 | **chosen (ratified 2026-10-20).** A whole circle with nothing marked: `1◌` reads as one full turn. Shows no direction. |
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


## I. Design review round 2 (PR #15) — what each finding changed

Round 2 found 8 of the 13 round-1 findings CLOSED and 5 PARTLY closed, and the
revision added 1 blocker and 4 major errors. The direction was ratified the
same day (DECISIONS, the `B-ZFIGHT` direction entry).

| # | Finding (short) | Change |
|---|---|---|
| 1 | BLOCKER: `sin` of a rational turn needs `i`, which is in `ℚ(ζ_N)` only when `4 \| N` | §C.2: `N = lcm(4, q, …)`; the degree examples become 48 and 720 |
| 2 | near-parallel pairs were silent | §C.2 scope: `g` is the maximum separation over the overlap within `θ_max`; Q8 |
| 3 | `g_exp` must be an interval from the face's exported node chain | §C.3: the interval with `q_eff`; the inversion reads the lower bound; §C.4 wording |
| 4 | `MeshGL.face_id` groups by the kernel's coplanarity; Blender stamps one id per node | §C.6 and Part 3: per-face ids in the builders, a merged-face verdict; Part 3 needs a redesign |
| 5 | the shadow semantics were under-specified | Part 2.1: discrete operations decide on the f64, continuous ones carry the shadow; Q9; the wire states `exp`/`ln`/`cosh` cross as `inexact` |
| 6 | bare rational radians are decidable too | §C.2: one free transcendental per comparison, `π` or `w = e^{i/L}` |
| 7 | the `UNDECIDED` condition as a validation rule | §C.2: UNDECIDED fires; §C.5 validation; APART is `\|ĝ\| > p` |
| 8 | which bound the advisory inverts | §C.3: the lower bound |
| 9 | "no target" contradicted itself | §C.4: report floor only; no "most conservative model" |
| 10 | near plane and depth format do not belong in `Profile` | §C.5: a render-target table keyed by profile name; EEVEE rasterizes |
| 11 | the mesh-level fallback could not report a gap | §C.6: an exact float gap widened by a stated realizer error; mixed pairs |
| 12 | canonical `K` elements hash | §C.2: a float prefilter only for near-parallel pairs and constructive values |
| 13 | §G's grammar list was incomplete | §G: §1.3, §4, §6, §9.1; `frac◌` refused |
| 14 | stale text and dates | dates corrected to 2026-10-19 (local); rider 7's summary; TODO caveats |

## J. Measurements (2026-10-19)

Each was run on `main` after #14, by an agent in its own scratch worktree. None
of them changed the repository. The scripts and full outputs are in the session
scratch area, so the numbers below are the record.

### J.1 Part 0.2 on the corpus (Blender)

- **Fixtures.** The degenerate-instancing audit: 36/40 with today's rule
  (seeds 11, 23, 35, 39 fail), 40/40 with the variant. With the variant,
  `test_geo.py` gives 186 passed, 0 failed. The variant kept today's exposure
  test (the pair must face air); without it, buried faces fire too.
- **Corpus** (294 assets built): today's rule fires on 3 parts in 3 assets
  (`millipede_drone/legs`, `tower_crane/base_static`, `weld_probe/mixed`); the
  variant fires on 15 parts in 12 assets, the 3 included.
- **Real overlaps it adds:** `kerb_stripes`, `orbital_ring/pods` (overlap ratio
  0.65 to 1.0), `studded_plate/studs`, `valve_stand/wheel__spokes`,
  `draped_cable/clamps`, `iris_hatch` (cause not traced), and
  `console/indicator_row`. The last one is RESEARCH item 4's "false positive",
  and it is REAL: the lenses are 0.018 apart with radius 0.018.
  `hanging_chain/chain_body` does not fire.
- **Artifacts it adds:** `fracture_probe/tie_down`, `tie_up` and
  `cooling_towers/tower_b__hazard_collar`, with overlap areas from `5e-33` to
  `2.3e-8`. The smallest real overlap is `8.2e-6`. An area floor in between
  would separate them, but it would be a tolerance.
- **A contradiction:** on `tower_crane/yellow_super`, one 47-gon face overlaps
  the UNION of two neighbours by `0.0162`, while `coincident_region` against
  each neighbour alone returns `None`. An overlap with a union is bounded by
  the sum of the pairwise overlaps, so one answer is wrong. The cross-part
  rule that ships today uses `coincident_region`, so this is under
  investigation as a possible shipped-code defect.
- **Cost** of the within-part pass: 11 s → 253 s over the corpus; up to about
  900 times on one asset (`junction_box_v2`, 0.02 s → 18 s).

### J.2 Part 1: angles and field degree (static, 310 files)

- **Transform angles (347 sites):** 72.9 % exact rational turns from the
  source, 12.7 % rational through parameter defaults, 5.8 % bare radians
  (20 sites), 8.6 % not statically known (`atan2`-derived tilts in
  `tower_crane`, `harbor_crane`, `solar_tracker`; `yaw:free`; animated
  channels; shape-argument angles).
- **Near-miss decimals** among the bare radians: `hazard_pad_tile`'s
  `rotz 0.785` (about `π/4`), `service_bot`'s `±3.14`, `radar_sentry`'s
  `6.283` — the case §G's suffixes exist for.
- **Joint ranges** are 42 % bare radians, but a range endpoint is a limit, not
  a transform.
- **Field degree** (computed WITHOUT the factor 4 of §C.2; double each value):
  183 of 310 assets have `N = 1`, 281 have `N ≤ 12`, and the worst is
  `gear_spinner_beacon` (`N = 400`, degree 160, so 320 with the factor 4). The
  high values come from decimal coefficients (`tau*0.65`, `deg(35)`), not from
  symmetry. No `rotate` axis needs a `√d`; 4 assets have a non-unit normal.
- **Other transcendentals:** no `exp`, `ln`, `cosh` or `pow`. 18 `sqrt` sites
  of non-squares are in lengths. `atan2` feeds 10 rotation sites.
- **Blind spots:** shape-call parameter overrides, imported modules, normals
  measured from geometry, and pose-time motion are not resolved.

### J.3 Part 2: where values collapse to floats (both kernels, read in code)

- **Parser:** Python drops the literal text (`parser_postfreeze.py`,
  `val=float(t.val)`; `%` literals round twice). Rust keeps the text
  (`ast.rs`, `Num(String)`) until evaluation.
- **Shadowable:** constants, `deg`, `√`, arithmetic, every prim size,
  transforms, and ring and radial steps (already exact `k/count` turns before
  `× τ`). `phi` fits the algebraic tier.
- **Inherently inexact:** §C.6's list.
- **Language branch sites:** the language has no `if`. About 40 Python and 25
  Rust call sites branch or count on a number, plus about 10 internal tolerance
  branches that change structure (the revolve fold, the mirror cardinal test,
  the halfspace arms, `_make_frame`'s reference axis). Rust's `eval_bin` has no
  comparison arm; the checker folds `where` comparisons at the parameter
  defaults (filed in TECH_DEBT).
- **IR:** `Xf.mat` is the core change, plus prim sizes, `Revolve.angle` and
  sector angles (to turns), group stamps, and joint pivot, axis and rest. A
  MAJOR bump touches 104 wire goldens, the readers in both kernels, and the
  IDE's bundled IR spec copy (whose example is already stale at
  `"aitna_ir": 2`).
- **Size and blockers:** Part 2 above.

### J.4 Part 2 under the ratified approach: ties and cost (2026-10-20)

**Method.** A prototype exact number rode beside today's f64 through the Python
parser, checker and evaluator, over all 310 corpus files and 421 shapes, with
no source edits (patched builtins). The exact value is a `Fraction` from the
literal TEXT, or a polynomial in `π` with rational coefficients. Exact sources:
`pi`/`tau`, `deg`, `√` of a perfect square, trig of multiples of 30° and 45°,
and the `hash` outputs (`h/2³²`). Each discrete operation computed both
decisions. With the prototype on, all 421 IR wires stayed byte-identical to an
unpatched run. That needed Python 3.12's Neumaier `sum()` (RESEARCH already
records this landmine). **Blind spots:** a value in an irrational part of `K`
(`√2/2`, a 1/7 turn) counts as INEXACT, so a tie that needs `K` beyond `ℚ` is
not seen; parameter overrides are not run; ties downstream of a first tie are
not chased.

**Ties: NONE at the language level.**

| Discrete operation | Exact operands | Inexact | Ties |
|---|---|---|---|
| `where` comparisons (checker fold) | 36 | 0 | 0 |
| counts (`int(round(…))`) | 13 538 | 1 | 0 |
| `int()` (scatter pick, quarter turn) | 712 | 0 | 0 |
| hash input quantization | 6 085 | 0 | 0 |
| `floor` / `ceil` | 904 | 2 342 | 0 |
| language `min`/`max`/`mod`/`abs` | 461 | 4 | 12, element-level, equal results |
| structural tolerance branches (revolve fold, mirror cardinal, halfspace arms, `_make_frame`, `_roll_frame`, joint `closed`/`cyclic`) | 923 | 0 | 0 |

There are 427 INTERNAL ties, out of 1.9 M exact internal decisions. All are
f64 noise against an exact `0` or an exact equality. Three change an output,
and each change moves TOWARD the documented intent:
- `arrange.py`'s `face_span`: two relief footprints of exactly equal area
  (`9/100`) now follow the documented rule "ties go to the later span". Only
  face-provenance spans on the wire change (`traction_plate`,
  `overlap_relief_probe`); the geometry does not.
- `max(0, sin(phase))` at `phase = π` gives a joint `rest` of exactly `0`
  instead of `5e-17` (`octopod_strider`, `hexapod`, `strider_mech`).
- `double_clevis`: one AABB value moves by `1.7e-18`.

So Q7's migration is small: the regold moves spans and values at noise level,
and no program changes meaning in the corpus.

**Cost (evaluation only, best of 3).** The corpus total is 9.20 s → 86.3 s
(9.4×). The slow assets are 7 to 13× slower: `stamp_seal` 2.95 → 36.1 s,
`dist_mark_probe` 2.63 → 28.3 s, `block_and_tackle` 0.35 → 4.28 s. Almost all
of it is `arrange.py::_conform`, the relief arrangement: about 20 M exact
`+ − ×` at about 1.5 µs each, dominated by `Fraction` normalization. The
prototype carries both values, so 9.4× is an upper bound for rationals alone.

**Number-field cost.** A micro-benchmark of multiplication modulo
`Φ₈₀₀` (degree 320, the worst asset's field with the factor 4), in pure
Python:

| Operation | Time per multiply |
|---|---|
| float × float | 0.04 µs |
| `Fraction` × `Fraction` | 0.6–1.1 µs |
| `K`, sparse element (`cos`-like, 2 terms) | 36 µs |
| `K`, dense element, Kronecker big-int multiply | 1.0–2.6 ms |
| `K`, dense element, dense modulus (a radical tower) | 15–17 ms |

**What it means for implementation.**
1. **Ties are not the risk.** No count, `where`, `floor` or `round` changes.
2. **Rationals cost about 10× in Python,** concentrated in the relief
   arrangement. That code computes on mesh-like polygons, so it is a candidate
   to stay INEXACT, or to become a lowering.
3. **`K` is the real risk.** An arrangement-sized workload (about 20 M
   operations) at degree 320 would take hours. So the implementation must
   store each value in the SMALLEST field that holds it (most corpus values
   are rational), apply the degree ceiling per VALUE, not per asset, and keep
   dense field arithmetic out of mesh-scale loops.

### J.5 Part 1: the comparison API on the corpus, and the crate choice (2026-10-20)

**Method.** `tools/measure_exact.py` compiles all 316 corpus files (429
shapes) with the Python evaluator, with `geo.Mat4`'s constructors patched to
keep the chain of factors that built each matrix. Angles are recovered from
their f64 as a rational turn (`limit_denominator(10^4)` within 1e-14), else as
a rational number of radians; lengths as the shortest decimal. Each planar face
of a `box`, `cyl`, `cone`, `prism` or flat prim is mapped through its chain as
an exact expression. A pair is two faces whose f64 unit normals agree to 1e-9
and whose offsets differ by at most 1e-6; `compare` grades
`w2 (n1·n1)` against `w1 (n1·n2)`. **Blind spots:** 1 093 prims sit under a
matrix with no shadow (a frame placement, an inverse) and are not measured;
extrudes, sweeps, revolves, bevels and the other non-prim faces are not
measured; parameter overrides are not run. The trees are therefore a PROXY for
the trees Part 2 will build.

**Planes and pairs.** 8 714 planes; by field degree:
`{1: 7900, 4: 458, 8: 228, 12: 54, 16: 48, 24: 24, 48: 2}`. 572 planes (6.6 %)
are constructive, all for a transcendental leaf (a bare radian or an
`acos`-derived axis). 20 332 pairs: 20 082 algebraic (field degree at most 12),
250 constructive.

**Comparisons sent to the constructive tier, per ceiling** (the DEFERRED
measurement):

| Ceiling | 64 | 128 | 256 | 512 |
|---|---|---|---|---|
| Pairs sent to the constructive tier | 250 | 250 | 250 | 250 |
| Of them, for the degree | 0 | 0 | 0 | 0 |

No pair exceeds degree 12, so the ceiling sends no comparison anywhere in this
range: the 250 are constructive for their transcendental leaves. §J.2's degree
320 is a per-ASSET compositum of every angle in the file; a comparison reads
two planes only.

**The constructive pairs.** All 250 terminate in both kernels. Outcomes: 200
EQUAL by identity, 50 APART, 0 UNDECIDED. (Before the formal atoms of the
symbolic step, 30 of the EQUAL pairs were UNDECIDED: two structurally equal
planes behind an `acos`-derived axis, `truss_probe`.) Node counts: median 98,
maximum 244 (`truss_probe`).

**Cost at `p = 2⁻⁶⁴`, per constructive pair:**

| Kernel | Median | Maximum | Total (250 pairs) |
|---|---|---|---|
| Python (`aitna/exact.py`) | 1.5 ms | 46 ms | 0.59 s |
| Rust (`exact.rs`, release) | 0.8 ms | 14 ms | 0.78 s |

**The corpus differential.** `AITNA_EXACT_DUMP=… cargo test --release -p
aitna-core --test exact_parity -- --ignored corpus_dump`: all 20 332 pairs get
the same state, sign, tier, field degree and node count in both kernels.

**`NODE_CAP = 256`, RULED by Alex 2026-10-20 on PR #19.** Part 1 first set
1024 (4.2 times the corpus maximum of 244). The ruling lowered it: at 1024 the
deepest tree costs 44 s in Rust release and 79–87 s in Python, so one asset
could stall a compile. At 256 the deepest tree costs 0.5 s and 0.9 s, and
the corpus keeps its margin: the largest constructive tree still has 244
nodes (counted as the cap counts, after the fold and once per use), so no
corpus pair goes INEXACT, and all 20 332 pairs still agree between the
kernels. The margin is 12 nodes (5 %); the DEFERRED re-measurement on Part
2's real trees decides whether it is enough.

| Tree at the cap of 256 | Python | Rust release | Rust debug |
|---|---|---|---|
| 254 nested `cos(x)` (256 nodes, the deepest and slowest tree at the cap; APART) | 0.86 s | 0.51 s | 2.4 s |
| 85 nested `cos(x + 1/7)` (255 nodes, the fixture's `node_cap_deep`; APART) | 0.05 s | 0.05 s | 0.19 s |

The two rows run on a 16 KB thread (release) and a 64 KB thread (debug), and
with a Python recursion limit of 100.

The cost of a tree at the FIRST cap of 1024, by its shape (the record behind
the ruling):

| Tree at the cap | Python | Rust (release) |
|---|---|---|
| a sum of 170 bare-radian cosines, against its reverse (1 018 nodes; EQUAL by identity) | 0.05 s | 0.11 s |
| the same with a `1e-12` gap (1 020 nodes; APART) | 0.08 s | 0.05 s |
| 204 nested `sin(x)/2 + c` steps (1 022 nodes; APART) | 1.0 s | 0.44 s |
| 340 nested `cos(x + 1/7)` (1 020 nodes, a fixture case; APART) | 2.6 s | 1.4 s |
| 1 022 nested `cos(x)` (1 024 nodes, the deepest and slowest tree at the cap; APART) | 79 s | 44 s |

A deep chain is the expensive shape: each level asks its child for about 13
more bits, so the innermost reads thousands of bits, and the cost grows
faster than the square of the depth (0.5 s at 254 levels, 44 s at 1 022, Rust
release).

**Iterative evaluation (2026-10-20, PR #19 review).** The first version of
the engine recursed once per tree level, and a tree at the cap needed 1 MB of
Rust stack (Alex: too much). Now no walk in either kernel recurses once per
tree level. The engine's nodes are state machines (Rust) and generators
(Python) that make REQUESTS for a child's digits, driven by an explicit stack
(`exact_real.rs::run`, `exact_real.py::run`); the fold, the node count, the
degree, the symbolic step (with `lin`), the conversion to the engine, the
`defs` resolution and the JSON literal reader are post-order passes over an
explicit stack; the Rust trees also drop without recursion. The request order
is unchanged, so the fixture `grammar_freeze/exact_cases.json` passes with no
regold (its numeric integers `A` included), and the corpus differential again
gives 0 differences in 20 332 pairs. Measured on one machine, in sequence:

| Measurement | Before | After |
|---|---|---|
| Rust release stack, 340 nested `cos(x + 1/7)` | needs 512 KB (fails at 256 KB) | passes at 16 KB |
| Rust release stack, 1 022 nested `cos(x)` | needs 1 MB (fails at 512 KB) | passes at 16 KB |
| Rust debug stack, 340 nested `cos(x + 1/7)` | needs 2 MB (fails at 1 MB) | passes at 64 KB |
| Rust debug, 1 022 nested `cos(x)` | OVERFLOWS a 2 MB thread (passes at 8 MB, 232 s) | passes at 64 KB, 266 s |
| Python, the same two trees | `RecursionError` at the default limit of 1 000; ran with the limit raised to 32 768 | passes with the limit at 100 |
| Rust release time, 340 / 1 022 nested | 1.57 s / 44.6 s | 1.57 s / 43.2 s |
| Rust debug time, 340 nested | 9.5 s | 9.2 s |
| Python time, 340 / 1 022 nested | 2.65 s / 79.1 s | 2.68 s / 86.9 s |
| The 250 corpus constructive pairs, Python (best of 5 per pair) | median 2.71 ms, max 21.6 ms | median 2.81 ms, max 20.6 ms |
| The same, Rust release (one run per pair) | median 1.18 ms, max 21.7 ms | median 1.20 ms, max 23.9 ms |

The time did not improve: the cost is the big-integer arithmetic of the
series, not the call overhead. In Python the generator driver costs about
10 % on the deepest chain. The committed tests hold the result: the Rust
fixture runs on a 64 KB thread, a `neg` chain at the cap (the deepest tree
under it; 1 024 nodes then, 256 since the ruling) is parsed, compared and
dropped on a 64 KB thread, and the Python suite runs the fixture and that
chain with 60 frames of recursion left. (The table above measured the cap of
1024.)

**The crate choice: neither.** Each candidate was graded on the operations of
§C.2, the cost per plane and termination, with the same trees:

| | `hyperreal` 0.13.0 | `realistic` 0.8.2 | the port of the Python twin |
|---|---|---|---|
| `atan2` | yes | NO | yes |
| the 122 distinct corpus comparisons | 0.033 s total, max 0.8 ms | 0.058 s, max 1.3 ms | (Rust, as above) |
| agrees with the Python engine (`|ΔA| <= 1` at 128 bits) | 122 / 122 | 122 / 122 | identical `A` |
| `cos` nested 5 deep | does NOT terminate (> 20 s, at CONSTRUCTION) | 0.3 ms | terminates |
| `sin` nested 4 deep | does NOT terminate (> 100 s) | — | terminates |
| `cos(x + 1/7)` nested 20 deep | — | 2.5 ms | — |
| `cos(x + 1/7)` nested 340 deep | — | — | 1.4 s |

`hyperreal` fails termination, and `realistic` lacks an operation the plan
lists. A port of the Python engine passes both, computes the same integers as
the Python kernel (so the fixture pins `A`, and no band of disagreement
remains), and adds only `num-bigint` and its siblings to the build.
`realistic` was not timed at 340 levels, so the two engines are not compared
on the deep shape; the corpus does not contain it.


### J.6 Part 2 as built: parity, reach, ties, cost and the regold (2026-10-21)

**Parity.** With the IR 6.0 switch ON, `grammar_freeze/ir_equiv` gives 432 /
432 shapes byte-exact between the two kernels (the same count as OFF; again
after Q13 to Q15, 2026-10-22), and the 70 cases of
`grammar_freeze/exact_lowering_cases.json` give identical
canonical forms, lowerings, signs, floors, rounds, results and chain lowerings
in both kernels. `mesh_equiv_gate` (release) passes OFF and ON.

**Reach** (Python, the 432 corpus shapes, the 6.0 wires):

| Node | Exact | All |
|---|---|---|
| `Prim` (every numeric param exact) | 4 630 (96 %) | 4 818 |
| `Mat4` (an exact chain) | 4 310 (70 %) | 6 122 |
| `Extrude.height` | 410 (87 %) | 474 |
| `Revolve.angle` | 11 (100 %) | 11 |

The factors of the exact chains: 3 623 `translate`, 1 175 `rot`, 175 `scale`,
24 `axis_angle`, 1 `mat`. The inexact matrices are the charted layouts, the
seats, the scatter and the frame-derived poses (frames are outside the first
scope; Q15).

**Ties (ruling Q7).** Each corpus shape was compiled OFF and ON, and the 6.0
wire was lowered back to 5.x for the comparison. No shape changes structure.
227 shapes are byte-identical; 205 differ only at the rounding of the
lowering: the largest change is 1.8e-15 (`banked_racetrack`, a joint pivot),
and the typical change is the exact zero of `cos(π/2)` replacing `6.1e-17`. No
value moves by more than 1e-9. **No tie changes an output.** The build met
one candidate on the way, `orbital_ring`: a charted `linear` with
`spread:(1/16, 0)` lays a pod exactly on a sample vertex of its rail when the
chart coordinate is exact, and the exact and the f64 coordinates pick
different neighbouring segments. Chart coordinates are a lowering in the first
scope (`_axis_positions`), so the release does not carry this change; it
returns when charts move into an exact tier. The language-level probe
`floor(0.3 / 0.1)` is 2 OFF and 3 ON (`aitna/test_exactnum.py`); no corpus
asset reaches such a tie (§J.4).

**Cost** (best of 3, one machine, under load from other jobs):

| Kernel | OFF | ON | Ratio |
|---|---|---|---|
| Python evaluator, `compile_ir` of 432 shapes | 11.27 s | 12.65 s | 1.12× |
| Rust release CLI, `compile --json` of the corpus | 0.81 s | 1.01 s | 1.24× |

The slowest Python shapes: `stamp_seal` 3.43 → 3.55 s, `dist_mark_probe`
3.10 → 3.18 s, `control_pedestal` 1.19 → 1.17 s, `block_and_tackle` 0.37 →
0.44 s, `solar_concentrator` 0.30 → 0.44 s (1.4×), `cooling_towers` 0.10 →
0.23 s (2.3×, the largest ratio: its ring frames are in `Q(ζ_N)` fields). The
§J.4 risk did not occur: the relief arrangement and every chart stay on floats
(Q12), and 96 % of the prims and most coefficients are rationals, which stay
`Fraction` / `BigRational`.

**The gates with the switch ON** (what the release commit meets):

- Python, suite by suite: `run_tests` 822 / 822, `test_eval` 1 071 / 1 071,
  `test_ir`, `test_import_guard`, `test_arrange`, `test_fmath`, `test_coplanar`,
  `test_exact`, `test_exactnum`, `library_compat` pass. `test_ir_wire` fails
  its 13 goldens (6.0 != 5.0), its reader rule (a 6.0 reader accepts the
  "next" major 6) and its 5 migration checks (`migrate_wire` writes 5.x);
  `test_ir_wire_postfreeze` fails its 92 goldens, and then stops at its
  path-migration check (a 6.0 reader refuses a 5.x golden); `test_rigmath`
  fails the 4 `ide/test/fixtures/` port fixtures. Blender: `test_geo` 191 / 192
  (the same radial seeds 11, 23, 35, 39 as OFF; §B), `test_rig_parity` passes.
- Rust `cargo test -p aitna-core --no-fail-fast`: 876 passed, 190 failed:
  `eval_geo` 171 (the post-freeze goldens), `review` unit tests 13 (their test
  wires are 5.x), `wire_migration` 2, `ir_wire` 1, `ide_envelope_equiv` 1, and
  `rotation_pivot` 2. The two `rotation_pivot` cases compare `about: center`
  and `rotate(a, F)` with the hand-written `move |> rot |> move`: the lowered
  matrices are equal, but the hand-written pivot is exact and the measured one
  (an AABB centre, a frame origin) is not, so the 6.0 chains differ. The
  rotation-pivot law ("byte-identical to the manual spelling") then holds on
  the lowering only, until frames and AABB anchors are exact (Q15).
- `same_source_equiv --strict` and `clippy -D warnings` pass ON and OFF.

**The gates after Q13 to Q15 and the pre-release items (2026-10-22).** OFF,
every gate is green with no regold: the Python gate, `test_rig_parity`,
`test_geo` 191 / 192 (the radial seeds, as on `main`), `same_source_equiv
--strict`, `ir_equiv --gate`, the oracle, clippy, `cargo test --workspace`
apart from `geo_review_equiv_gate`, which runs out of its time budget in a
debug build (it passes in release), and `mesh_equiv_gate` (release). ON, the
Python suites are as above (`run_tests` 822, `test_eval` 1 071,
`test_exactnum` with the new checks). `cargo test --workspace` ON: 960
passed, 191 failed: `eval_geo` 171, `review` unit tests 13, `wire_migration`
2, `ir_wire` 1, `ide_envelope_equiv` 1, `geo_review_equiv_gate` 2 (the debug
time budget, as OFF), and one more than before, `aitna-wasm`'s
`realize_glb` byte pin of `weld_probe` (the GLB moves with the 9 values the
lowering re-rounds). `rotation_pivot` passes ON (ruling Q15).

**The exact joints, and the browser check (2026-10-22).** Reach on the 432
corpus shapes with the switch ON: of 570 joints, 369 have an exact pivot and
axis (65 %), 472 an exact rest (83 %), 291 all three (51 %); 177 of the 248
`axis` / `frame` anchors carry an exact record (71 %). `ir_equiv` ON stays
432 / 432 byte-exact. The ON regold preview in a copy of the tree changes the
same files as before (13 + 92 IR goldens, the 4 IDE fixtures, which now carry
the joint records); on the regolded files `node ide/test/pose-conformance.mjs`,
`test_rigmath` and `test_rig_parity` pass, and `rigmath_golden.json` keeps its
bytes.

The IDE browser check: the wasm bundle built with `wasm-bindgen` 0.2.129, the
production bundle (`vite build`), `wasm-smoke.mjs` (all checks pass), and
`npm run test:unit` (50 / 50). In headless Chromium, five examples (hexapod and
solar_concentrator with joints, gyro_gimbal, iris_hatch, chalice) compiled,
realized and posed with the switch OFF and with `?ir6=1`: the asset is 5.0
OFF and 6.0 ON, all 84 joints carry the exact record ON, the posed part counts
are equal, the mesh signatures are equal, and the largest joint difference is
2.7e-15. The GLB export (the release CLI, OFF against ON): the BIN chunks of
iris_hatch and chalice are byte-equal; hexapod, gyro_gimbal and
solar_concentrator differ in vertex order only (the vertex sets agree within
8.7e-16, the accessor bounds within 2.7e-15), and the JSON chunks differ in
the length of re-rounded numbers. solar_concentrator does not finish a browser
build inside the 30 s worker budget, OFF or ON, and `main`'s bundle does not
either (the wasm realize takes about 200 s on this machine with `main` and
with this branch); the browser regression suite's solar test times out for the
same reason.

**The geometry review with the switch ON.** `geo_review_equiv_gate` fails ON
(2 / 2 tiers): the Rust review's f64 vertices are the exact lowering, so the
documented `f64-exactness` class (exact coplanarity over each kernel's own
vertex stream; Blender reads f32) moves. 8 known divergences go STALE and 2
new ones appear (`bench_grinder`, `conveyor_tee`). The build at `a5b4b8d`,
before the exact joints, gives the same 2, so the cause is the value layer,
not the joints. The Blender reference does not move ON. The release re-pins
the table (`tools/ir6_release_regold.sh`, item 9). Section J.7 grades the ten
against the exact truth: the class is not one defect, and the re-pin must keep
the rows the probes hold.

**The regold of the release commit** (`tools/ir6_release_regold.sh`; measured
by running it in a copy of the tree):

| Golden | Files | Why it changes |
|---|---|---|
| `aitna/golden/ir_wire/` | 13 of 13 | the 6.0 header and the exact encodings; 10 lower back to the same 5.x bytes, and 3 also re-round values (`corkscrew` 46 values, `spectrum_ring` 80, `hazard_bollard` 1; at most 2.2e-15) |
| `aitna/golden/ir_wire_postfreeze/` | 92 of 92 | the same; 73 lower back to the same 5.x bytes, 19 re-round values (`truss_probe` 96, `spectrum_ring` 80, `raw_stamp_probe` 70, `dist_mark_probe` 40, and 15 more with 1 to 19 values each; at most 2.2e-15) |
| `ide/test/fixtures/` | 4 | `belt_curve`, `hinge_walker`, `rail_slider`, `rail_traveler`: the JS port's copy of the compiled IR |

No other golden changes: `rigmath_golden.json`, `fmath_golden.json`, the AST and
conformance corpora, `grammar_freeze/exact_cases.json` and the ratchet
baselines of `ir_equiv`, `mesh_equiv` and the Blender gates keep their bytes
and counts. Besides the regold, the code half of the release must (1) set
`IR_MAJOR = 6` in both kernels and delete the switch (with the wasm export
`ir6_set` and the IDE's `?ir6=1` flag), (2) make `migrate_wire` /
`AssetIR::migrate` read a 5.x wire (a 5.x wire is valid 6.0 content: every
number is an INEXACT f64 and a `Mat4` keeps `m`; only the header changes), (3)
rewrite the `review.rs` test wires as 6.0, and (4) re-pin the `weld_probe`
digest of `rust/aitna-wasm/tests/realize_glb.rs`. The `rotation_pivot`
expectations need no change since Q15, and the IDE's JavaScript reads no
exact position (TECH_DEBT, "The exact value layer's Part 2", item 4).

### J.7 The ten review divergences against the exact truth (2026-10-22)

Branch `zfight/review-divergences`, from `zfight/part2-exact-values`. Section J.6
said the ten divergences are the `f64-exactness` class and that no side is wrong.
That is not true of every row. For each case the truth is computed from the
denotation: the 6.0 wire's `rat` records give the exact coordinates (a rational
`translate`, a quarter turn, a prim size), and the plane, the facing and the
overlap follow. The truth of the strut caps follows from one argument: every
member of one span has the same unit normal, the same midpoint and the same
length, so the end-cap plane `n · p = n · bot` does not depend on the thickness.
The columns are the `B-ZFIGHT` verdict of the Blender reference (`ref`), the Rust
review with the switch OFF (`off`) and ON (`on`). `ok` is the true verdict,
`FN` a false negative, `FP` a false positive.

| # | Asset | Pair | Exact truth | ref | off | on | Cause |
|---|---|---|---|---|---|---|---|
| 1 | `conveyor_straight` | `roller_far` + `roller_near` | z-fight. Equal cylinders on one axis, side planes equal, gap 0 over x in [-0.28, 0.28] | ok | FN | ok | OFF: the `roty(pi/2)` cosine 6e-17 splits the planes. ON: removed |
| 2 | `conveyor_tee` | `left_cleats__2__cleat` + `left_rail_b` | z-fight. Both +y faces in y = 11/100, overlap x in [-0.22, -0.18], z in [0.06, 0.0775], gap 0 | ok | FN | ok | OFF: path noise (0.10999999999999999 against 0.11000000000000001). ON: removed |
| 3 | `conveyor_tee` | `left_rail_b` + `right_cleats__6__cleat` | z-fight, the same as 2 on the cleat at x in [-0.32, -0.28] | ok | FN | ok | as 2 |
| 4 | `conveyor_tee` | `right_cleats__6__cleat` + `right_rail_a` | z-fight, both -y faces in y = -11/100 | ok | FN | ok | as 2 |
| 5 | `truss_probe` | `a_default` + `b_cyl` | z-fight. The end caps of one span share the plane `n · p = n · bot` for any thickness; the vertices lie within 2e-16 of it | FN | ok | FN | ref: float32 witness noise keys the caps apart. ON: the strut frame has no exact form (`align_z` takes an `acos`) |
| 6 | `truss_probe` | `a_default` + `c_unknown` | z-fight, as 5 | FN | ok | FN | as 5 |
| 7 | `truss_probe` | `b_cyl` + `d_bare` | z-fight, as 5 | FN | ok | FN | as 5 |
| 8 | `truss_probe` | `c_unknown` + `d_bare` | z-fight, as 5 | FN | ok | FN | as 5 |
| 9 | `bench_grinder` | `spindle` + `wheel` | z-fight. Shaft cap x = 23/100; wheel face x = 43/200 + 3/200 = 23/100; the cap lies inside the face; gap 0 | ok | ok | FN | ON: the wheel face is 0.215 + 0.015 = 0.22999999999999998 in f64 |
| 10 | `conveyor_tee` | `junction_cap` + `out_rail_a` and `out_rail_b` | NO z-fight. `junction_cap` y max = 7/50, `out_rail_a` y min = 61/400 - 1/80 = 7/50; the faces share one line, shared area 0 | ok | ok | FP | ON: the rail face is 0.1525 - 0.0125 = 0.13999999999999999; the sliver has area > 0 |

Row 10 holds two pairs, so the ten cases are 8 stale pins plus 2 new assets (3
new advisories). The pair `b_cyl` + `c_unknown` of `truss_probe` is a true
z-fight that ALL three sides miss; it is not a divergence, so no pin names it.
Rows 5 to 8 also show that the OFF path fires by chance of the noise: it reports
5 of the 6 pairs of the strut, the ON path 1 of 6 (`a_default` + `d_bare`, which have
the same size), the reference 1 of 6, and the truth is 6 of 6.

**Classification.**

- **Rows 1 to 4: no defect that survives the switch.** The reference is right.
  Rust OFF is a false negative from f64 path noise, which the ON path removes.
  The four pins retire with the release commit, as J.6 says.
- **Rows 5 to 8: a false negative in the reference AND in Rust ON.** Both sides
  are wrong in the same way for two different reasons. The pins hide this.
  Rust OFF is right only by chance. No tolerance can fix it. The exit is Part 3:
  the cap carries the plane the construction meant, and the plane of an
  `align_z` frame needs a constructive-real form (Part 1) because it takes an
  `acos`.
- **Rows 9 and 10: Rust ON is wrong, the reference is right.** The new rows are
  not the `f64-exactness` class of two kernels rounding apart. They are one
  defect of the ON path: Part 2 makes the matrix exact, but the realizer applies
  the f64 matrix to f64 local vertices. A vertex is two roundings, and the
  review reads a plane exactly from those floats. The Blender f32 store hides the
  1-ulp error in both cases, by accident. The defect is not in a review rule and
  not at a tolerance boundary: the two faces ARE coincident (row 9) or ARE NOT
  overlapping (row 10) in the denotation.
- **No row is "no ground truth yet".** Every face in the ten cases has an exact
  plane (a box face, a cylinder cap, a strut cap). The side faces of a cylinder
  (row 1) are facets at the segment resolution, and they are coincident because
  both cylinders use one tessellation.

**What the fix needs, and why it is not built here.** The cheap candidates were
tested against the design. (a) A tolerance in the review breaks the parity in the
other direction (section D, item 3) and the exact rule is ratified. (b) Rounding
once the product of the EXACT matrix and the LOWERED local vertex fixes rows 9 and
10, but it is a heuristic: the lowered local vertex has its own error, and it does
not reach the cylinder, the bevel or the strut frame. (c) An exact vertex lowering
`round(M · p)` needs `p` exact. The box corners are rationals, but the cylinder
facets are `cos` and `sin` of `2 pi k / n`. So the exit is Part 3 plus an exact
vertex lowering for the exact prims, and it needs the ruling of Part 3's
redesign. The tests are written and expect the failure.

**The tests.** `grammar_freeze/zfight_probes/` holds five reduced probes, each with
its exact coordinates in the header: `twin_cylinders` (row 1), `cleat_flush_rail`
(rows 2 to 4), `strut_caps` (rows 5 to 8), `flush_spindle_wheel` (row 9) and
`shared_edge_rails` (row 10). `grammar_freeze/zfight_probes.py --check` grades the
reference (committed in `reference.json`, baked with Blender 5.2.2), Rust OFF and
Rust ON against the truth. A wrong side carries a STRICT expected-failure entry
with its class, its cause and the Part that retires it: the check fails when the
verdict changes, in either direction. `rust/aitna-cli/tests/zfight_probe_gate.rs`
runs it in `cargo test`. The result today:

| Probe | truth | ref | off | on |
|---|---|---|---|---|
| `twin_cylinders` | z-fight | ok | FN | ok |
| `cleat_flush_rail` | z-fight | ok | FN | ok |
| `strut_caps` | z-fight | FN | ok | FN |
| `flush_spindle_wheel` | z-fight | ok | FN | FN |
| `shared_edge_rails` | silent | ok | FP | FP |

The OFF column differs from the assets in two probes. `bench_grinder` fires OFF
by chance (23 of its 48 wheel vertices hold x = 0.23), and the reduced wheel does
not. The `shared_edge_rails` rail is one ulp off with the switch OFF as well as ON.
Part 3 owns
the `on` expected failures of `strut_caps`, `flush_spindle_wheel` and
`shared_edge_rails`, and the reference `strut_caps` entry. The `off` entries retire
with the release commit, which deletes the switch.

**Unresolved.** (1) The release re-pin of `KNOWN_DIVERGENCES` must not delete
rows 5 to 9 as "gone": the defect is still there, and the probes now hold it.
(2) The 14 other known pins are classified below (J.7.1). (3) The exposure rule
reads the PAIR only: row 10 reports the bottom plane z = 0.06, where the
`base_slab` is a third part under both. J.7.2 files it as an input to Part 0.2.

#### J.7.1 The 14 other `B-ZFIGHT` pins (2026-10-22)

These pins stay with the switch ON: `align_probe`, `block_and_tackle`,
`booster_tile`, `draped_cable` (2), `iris_hatch`, `sphere_grid_probe` (5),
`strider_mech` (2) and `tower_crane`. The other known pins are not `B-ZFIGHT`
(`conveyor_curved` `B-EMPTY` ×8, `gantry_arm` and `tower_crane` `B-FLOAT`) and
are out of scope. The method is the one of J.7: the exact coordinates come from
the 6.0 wire's `rat` records, and the mesh facts come from `aitna.coplanar` on the
vertex streams of each side (`ref` is the Blender reference). The truth is the
verdict for a viewer OUTSIDE the parts, which is what "exposed to view" means.

| # | Asset | Pair | Exact truth | ref | off | on | Cause and class |
|---|---|---|---|---|---|---|---|
| 11 | `align_probe` | `stud_centred` + `stud_flat` | z-fight. Two coaxial cylinders of equal radius, so the smooth side surfaces are ONE surface. A quarter turn maps the 32-gon onto itself, so the facet planes are equal. Overlap z in [0, 0.06], visible above the slab top z = 0.05 | ok (40 planes) | FN | FN | The facet vertices are float `cos`/`sin`: the turned cylinder's planes differ by 7e-18 and key apart. Probe `quarter_turn_studs`. **Part 3 scope: facet planes (J.7.3 item 1)** |
| 12 | `block_and_tackle` | `hook` + `lower_block` | The faces ARE coincident: the shank cap and the cavity floor lie in z = -1.4 - 0.11 = -1.51, both face up, gap 0. The cavity is SEALED (a closed shell), so NO viewer sees them. **Visible truth: silent** | FP | ok by chance | ok by chance | ref: the pair-only exposure test calls the cavity air (J.7.2). Rust: `hook` is a union (float32, z = -1.5099999904632568), `lower_block` is plain float64 (z = -1.51): mixed precision keys two planes. Curing the mixed precision turns Rust into a false positive. Probe `sealed_cavity`. **Part 0.2 / Q11** |
| 13 | `booster_tile` | `base_plate` + `border_recess` | z-fight. Plate top z = 3/100; ring top z = 3/200 + 3/200 = 3/100; co-facing, overlap over \|x\| in [0.42, 0.45], gap 0 | ok | FN | FN | Mixed precision: the union part is float32 (0.029999999329447746), the plain part float64 (0.03). Probe `mixed_precision_tops`. **Part 3, booster (J.7.3 item 2)** |
| 14 | `draped_cable` | `clamps` + `post_left` | z-fight. Clamp cap z = 9/10 + 1/50 = 23/25; bracket arm top z = 23/25; co-facing; the cap overlaps the arm strip (area 0.00115), gap 0 | ok | FN | FN | Mixed precision: the union `post_left` is float32 (0.9200000166893005), the group `clamps` float64 (0.92). **Part 3, boolean (item 2)** |
| 15 | `draped_cable` | `clamps` + `post_right` | z-fight, as 14 | ok | FN | FN | as 14 |
| 16 | `iris_hatch` | `blade_ring` + `rim` | NO z-fight. A bevelled flat lies inside r = 0.4545; the rim starts at r = 0.46; the regions are 0.0055 apart | ok | FP | FP | The Rust realizer leaves the bottom flat of one of the six leaves out to r = 0.46 (24 vertices on z = 0), so a sliver of 0.00012 overlaps. A geometry difference between the realizers, not a plane question. The old pin `region-boundary` is the wrong reason. Probe `bevel_leaf_ring`. **FIXED 6f8b2a1 (2026-10-22): the 2-D boolean left a noise edge of 9.5e-7 that clamped the bevel of the leaf turned 240 degrees; `csg::drop_noise_vertices`. Rust OFF and ON are now ok**; the old pin is deleted |
| 17 to 21 | `sphere_grid_probe` | `grid_studs` 10+11, 10+8, 10+9, 11+8, 8+9 | z-fight. The first and the last row sit on the poles, where all four columns land at one point turned by a quarter turn; the square stud maps onto itself, so the four studs are one solid four times. The truth is 12 pairs (6 per pole) | ok (12) | FN (7) | FN (7) | The chart frames are lowered floats (Q12); the -z pole keeps 1 of its 6 pairs. Probe `pole_studs`. **Needs the exact charted frame (DEFERRED) before Part 3 (item 3)** |
| 22 | `strider_mech` | `legs__0__shin` + `legs__0__shin_bone` | z-fight. `shin` is `shin_bone ∪ foot_pad`, so it contains the bone: the box faces x = -0.229 and x = 0.331 are in both parts, gap 0 | ok | FN | FN | Mixed precision (float32 against float64: 2e-9 apart). **Part 3, boolean (item 2)** |
| 23 | `strider_mech` | `legs__1__shin` + `legs__1__shin_bone` | z-fight, as 22 | ok | FN | FN | as 22 |
| 24 | `tower_crane` | `base_static` (within one part) | NO z-fight. The part is a union of welded stacked slabs and pads; the solid has no internal face | FP | ok | ok | Blender's union leaves a doubled -Z face in z = 0.28 (a seam of the stack). The within-part rule reads the mesh, not the solid. Probe `welded_slab_stack`. **FIXED 6f8b2a1 (2026-10-22): not a doubled face but a wrong solid. The reference gave `_join` (a self-overlapping concatenation) to the EXACT solver, which dropped two of the four slabs; now `use_self`. The reference is now ok** |

Over the 24 rows the reference was wrong in rows 5 to 8, 12 and 24 (24 is FIXED), and right in
the other 18. Rust ON is wrong in rows 5 to 11, 13 to 23 (row 12 and row 24 are
right, row 12 by chance). Rust OFF is wrong in rows 1 to 4, 11, 13 to 23. Read
the table row by row, not as a score: the classes differ. No row is "no ground
truth yet": every face has a defined truth. Rows 11, 17 to 21 and the facets of
row 1 have a truth that today's value layer cannot REACH, which is what Part 3
and the charted frame are for.

#### J.7.2 Input to Part 0.2 and Q11: the exposure test (filed 2026-10-22)

**The issue.** The cross-part rule asks whether a point just outside the shared
region is air for the TWO parts. It does not ask whether a viewer can see the
point. Two cases follow, both shared by the reference and the port:

1. **A third part covers the faces.** `conveyor_tee` (row 10): the bottoms of
   `junction_cap` and of `out_rail_a` lie in z = 0.06 on `base_slab`. The review
   reports the plane `(0, 0, -1)` at offset -0.06. The same applies to a stud
   whose side lies inside a slab (`align_probe`, row 11, below z = 0.05).
   Probe `covered_bottoms`: two blocks on a slab with coincident bottoms; the
   reference and Rust OFF and ON all fire, and the truth is silence.
2. **A sealed cavity of the same part.** `block_and_tackle` (row 12): the shank
   cap lies on the floor of a closed shell. Probe `sealed_cavity`: the reference
   fires; Rust is silent only by the vertex rounding of row 9.

**What Part 0.2 / Q11 must decide.** (a) The exposure test needs a visibility
model of the whole scene, or at least of the parts that touch the region, not of
the pair. Section C.3's visibility models already take a consumer; the test must
say whether "exposed" means "outside the union of ALL solids" (case 1) and
"reachable from infinity" (case 2). (b) The fix changes the corpus counts in
both directions: it retires false positives like rows 10 and 12 and it must keep
`conveyor_tee`'s cleats against the rails (rows 2 to 4), which ARE visible. (c)
It interacts with the within-part rule: the doubled-face test uses the same
exposure test. (d) Curing the mixed precision (Part 3) turns row 12 into a Rust
false positive, so the two must land together or the table above moves. Both
probes pin today's behaviour with a strict expected failure that points here.

#### J.7.3 What the 14 rows change in the scope of Part 3

Part 3 (plane provenance, direction ruled 2026-10-20) carries a plane id per
face through placement and booleans. The rows show five things its current design
does not carry:

1. **Facet planes of tessellated curved prims (rows 11 and 1).** §C.6 lists "prim
   facets at the segment resolution of a curved prim" as faces with NO generating
   plane. That is too weak. The smooth cylinders coincide exactly and the facets of
   an `n`-gon coincide after a quarter turn. The facet plane of a cylinder needs
   an exact form in the cyclotomic field of its segment count (`exact_field`
   already holds `Q(zeta_N)`), composed with the exact chain. Without it, every
   rotated copy of a cylinder is "inexact provenance" and the review is blind to
   it. Decide the segment count as part of the denotation (the resolution plan).
2. **Booleans and the stored precision (rows 13, 14, 15, 22, 23).** The design says
   a boolean face inherits the plane of its input face. The comparison must be
   between exact plane VALUES, because the faces of a union and of a plain part
   come from different kernels and hold different floats (mixed precision). A
   plane ID equal on both sides would not work: `shin` and `shin_bone` have two
   generating prims with equal planes. So Part 3 needs a canonical plane VALUE,
   not only an id. A plane that survives a bevel (row 9: the flat keeps the plane
   of the input face) must be listed as inherited: §C.6 names the bevel as
   "no generating plane" for the chamfers only.
3. **Charted placement (rows 17 to 21).** A stud placed by `grid ... on surface`
   has a frame from a chart. Charts are a lowering (Q12), and the second half of
   Q15 is parked. Part 3 cannot give such a face an exact plane until the charted
   frame is exact. This is a NEW dependency of Part 3 on a parked item
   (DEFERRED, "An exact frame for `@ (u, v)` on a prim face"). Without it the
   pole studs stay inexact provenance.
4. **Regions, not only planes (row 16).** Part 3 makes the PLANE exact. The overlap
   of two coplanar faces is still computed from the mesh regions. Row 16 is a
   wrong region (the realizer's bevelled flat), so an exact plane does not help.
   The region of a face with inexact provenance stays a mesh fact, and the
   realizer's geometry must be right. This is a limit of the design, not a gap.
5. **The strut frame (rows 5 to 8).** `align_z` takes an `acos`. The plane needs
   Part 1's constructive reals, or the strut frame becomes an exact construction
   (a rotation that takes `z` to `d` built from `d` and the length by field
   operations and one `sqrt`, with no `acos`). The second is cheaper and is a
   change to the language's `connect`, not to Part 3.

None of the 14 rows removes a Part. Items 1 and 3 widen Part 3 (a cyclotomic
facet plane, a dependency on the exact charted frame). Items 2 and 4 change its
interface (a plane VALUE, and a region that stays mesh-level). Row 12 moves
work to Part 0.2. Row 24 was a reference fix (FIXED 6f8b2a1), not Part 0.2.

**The probes of J.7.1 and J.7.2.** Seven new probes join the five of J.7:
`mixed_precision_tops` (13, 14, 15, 22, 23), `quarter_turn_studs` (11),
`pole_studs` (17 to 21), `covered_bottoms` and `sealed_cavity` (J.7.2, 12),
`bevel_leaf_ring` (16) and `welded_slab_stack` (24). `grammar_freeze/zfight_probes.py`
holds `RELEASED = False`. The 6.0 release commit sets it to `True`: the `off`
column is not run, and `check()` names every `off` entry the commit must delete.
The rows whose only wrong side was `off` (`twin_cylinders`, `cleat_flush_rail`)
then pass with no other edit.

### J.8 The IR 6.0 release (2026-10-22)

Branch `zfight/ir6-release`, from `zfight/review-divergences` (PR #32). Four
commits: the code half, the regold, the `geo_review_equiv` re-pin, and these
docs.

**The code half.** `IR_MAJOR` = 6 in both kernels. The switch is deleted:
`aitna/ir6.py`, `aitna_core::ir6`, every `enabled()` (its f64 branch removed),
the wasm `ir6_set` / `ir6_enabled` exports and the IDE's `?ir6=1` flag.
`migrate_wire` / `AssetIR::migrate` read a 5.x wire by its header; the 5.x
fixtures are the 5.0 goldens of `hinge_walker` and `tex_image_probe`
(`aitna/golden/ir_wire_5x_fixtures/`). The migration checks compare with the
fresh compile LOWERED to f64, up to one rounding per exact value (the 3.x
`hazard_bollard` fixture has 1 such value). The path-migration contract gains
a second pinned, tolerance-free table, `travel_path_lowering_deltas.json` (53
samples). The `review.rs` test wires carry the 6.0 header; `eval_geo`, the
geo round trip of `ir_wire.rs` and `ide::ir_envelope` / `geo_hash` read and
write the 6.0 wire form. The `weld_probe` GLB digest is re-pinned.
`zfight_probes.py` has `RELEASED = True` and no `off` entries.

**The regold.** 13 + 92 IR goldens and the 4 IDE fixtures; `rigmath_golden.json`
keeps its bytes. Lowered to f64, no golden changes structure (no tie changes
an output, ruling Q7); 83 lower to their 5.x values and 22 re-round values,
by at most 2.22e-15 (the commit message lists them by value class).

**The re-pin.** Rows 1 to 4 of §J.7 drop; rows 5 to 8 stay as
`shared-false-negative` (both sides wrong, so the pin is silent and is not
counted stale; the probe `strut_caps` holds it); rows 9 and 10 are added as
`vertex-rounding`; `iris_hatch` becomes `realizer` and `tower_crane`
`reference-artifact` (§J.7.1). Baselines: standard pass 294, known 27, fail 0;
animation pass 291, known 38, fail 0.

## K. Part 3: plane provenance — the survey and the design (2026-10-22)

**Status: SURVEYED and DESIGNED; Q17 to Q25 RATIFIED by Alex 2026-10-22
(DECISIONS).** Branch `zfight/part3-survey`,
from `zfight/part2-exact-values`. Alex made Part 3 the next `B-ZFIGHT` work on
2026-10-22, because Part 3 is where the precision defects of §J.7 get fixed.
§J.7 came from the branch `zfight/review-divergences` (PR #32), merged here.
§K.6 decides all 24 rows of §J.7 and §J.7.1, and §K.8 takes up each scope
finding of §J.7.3. No code changed. The measurements used a temporary counter in `csg.rs`
(not committed) and a static script over the 6.0 wires, both in the session
scratch area. The numbers below are the record.

### K.1 The survey: what the kernel keeps

**The kernel keeps a reference from each output triangle to its input
triangle.** In `manifold-rust` 0.9.2, every triangle holds a `TriRef`
(`types.rs:928`) with four fields: `mesh_id`, `original_id`, `face_id` and
`coplanar_id`.

- At import, `face_id` is the caller's `MeshGL.face_id` of that triangle
  (`manifold_meshgl.rs:131`).
- In a boolean, `boolean_result_assemble.rs::update_reference` (lines 20–35)
  replaces the reference of each output triangle with a COPY of the reference
  of the input triangle it was cut from, in operand `P` or operand `Q`.
- At export, `get_mesh_gl` writes `face_id` per output triangle, or
  `coplanar_id` when the caller gave none (`manifold_meshgl.rs:296`).

So a per-triangle id rides the kernel with no loss, and the condition of the
ruled direction holds. Four properties limit how the port can use the field:

1. **`face_id` is part of the kernel's face identity.** `TriRef::same_face`
   compares `mesh_id`, `coplanar_id` and `face_id` (`types.rs:940`), and
   `edge_op::collapse_edge` refuses or restricts a collapse across two faces
   (`edge_op.rs:200–209`). An id that varies inside one kernel coplanar face
   changes the output (the 1680-against-1656 vertex measurement in RESEARCH).
   For this reason `csg::per_face_ids` makes the id constant across each kernel
   face, and the first triangle wins. The first-wins rule is a choice of the
   PORT, not a limit of the kernel.
2. **A degenerate triangle can take the reference of its neighbour.**
   `edge_op::recursive_edge_swap` copies the reference of `tri1` onto `tri0`
   when it swaps the long edge of a degenerate triangle (`edge_op.rs:396`). That
   triangle has an area below the kernel tolerance, so the plane it then names
   holds no area of the face.
3. **The kernel computes on f32 positions.** `csg::quantize` rounds each
   coordinate once at import, and each new kernel vertex lies within the
   kernel tolerance of its input plane. The plane id names the exact plane; the
   realized triangle is the residue.
4. **`run_original_id` is not used.** It names the operand only, and the kernel
   sorts its output by it (RESEARCH).

**Measured over the corpus** (322 files, `aitna review --tier=standard`, IR 6.0
switch ON, release build):

| Quantity | Count |
|---|---|
| operand imports (`to_kernel`) | 2 141 |
| triangles imported | 949 706 |
| kernel coplanar faces of those imports | 647 298 |
| faces whose triangles carry more than one `prov` id (first-wins drops one) | 173, in 16 files |
| faces whose triangles carry more than one exact FLOAT plane key (`exact2d::face_plane`) | 368, in 17 files (1 588 triangles) |
| faces with both | 6 |
| imports that went to the kernel untagged (`per_face_ids` returned `None`) | 15 (11 584 triangles) |
| 3-D booleans | 1 125 |
| their output triangles | 1 019 940 |
| output triangles with a carried port id | 999 665 (98.0 %) |
| booleans that took the planar leg (`planar_boolean`, no carry) | 77 |

The 368 faces are an UPPER bound on the kernel faces that hold two different
exact planes, because a float key splits one exact plane wherever its vertices
round apart. The largest counts are `tower_crane` (104), `solar_tracker` (96),
`cooling_towers` (36), `sensor_mast_array` (34) and `gauge_pod` (32). Their
tilts come from `atan2` or from ring frames, so most of their planes are
INEXACT or lie in an irrational field.

### K.2 The survey: what the Rust realizer can carry

**The realizer drops the exact chain at its entry.** Part 2 puts the exact
records on four node kinds only: `Geo::Mat4.x`, `Geo::Prim.x`,
`Geo::Extrude.x` and `Geo::Revolve.x` (`geo.rs:170–187`; `wire6.rs` rewrites
these four). `realize.rs` reads none of them:

- each arm that reads an `Xf` matrix rebuilds it with `Mat4::of(a)`, which sets
  `x: None` (`unwrap_xf` line 933, `slab_leaf` 1956,
  `realize_boolean_operand_dispatch` 2242, `realize_dispatch` 2411);
- the root accumulator is `realize_in(g, &Mat4::IDENT)` (line 1834), and
  `Mat4::IDENT` is not exact, so the product is f64 from the root even when `x`
  is kept (`Mat4::ident()`, `mat4.rs:79`, is the exact identity);
- the prim, extrude and revolve arms read the f64 `params`, `height` and
  `angle`.

A vertex is therefore four roundings, not two: the lowered parameter, the f64
local vertex (`r * libm::cos(a)` in `bm_cone`), the lowered matrix entries, and
`Mesh::transform` (`xform_point`, an f64 multiply-add). §J.7 rows 9 and 10 are
this chain.

**The exact tools exist.** `Mat4::xform_point_x` maps an exact point, and
`Mat4::xform_dir_x(n, DirLaw::Covector)` maps an exact plane normal by `M⁻ᵀ`
(`mat4.rs:256`, `583`). `Mesh` already carries a second per-triangle layer with
its own table, `tex` / `tex_maps`. `Mesh::transform` and `Mesh::compose_tex`
compose it, and `Mesh::push_tri_from` copies it. A plane layer has the same
shape.

**Each construct.** The column "exact plane" says whether the face's
generating plane has an exact form in the denotation. The columns "Rust" and
"Blender" say whether each realizer can carry an id from that plane to its
output triangles: "yes" means with the work of §K.5; "no" means the realizer
makes new geometry with no source face.

| Construct | Planar faces and their generating plane | Exact plane in the denotation? | Rust (`realize.rs`) | Blender (`realize.py`) |
|---|---|---|---|---|
| `box` / `cube` (`bm_box`) | 6 faces, `x = lo.x`, …, `z = hi.z` | yes, rational | yes: fixed face order, 2 triangles each | yes: `_bm_box` has a fixed face order |
| `cyl`, `prism` (`bm_cone`) | caps `z = ±h/2`; side `k`: `u_k · p = r cos(π/n)`, `u_k` at azimuth `1/4 − (k + 1/2)/n` turns | caps yes; prism sides yes (in `K`); cyl sides are FACETS (Q18) | yes: side quads, then the two cap fans | by the leaf test (Q21); `create_cone` does not label faces |
| `cone` | caps; facet `k` (formula in `bm_cone`) | caps yes; sides are FACETS | yes | by the leaf test |
| `sphere` (`bm_sphere`, `create_uvsphere`) | the band quads are planar trapezoids | FACETS only | yes | by the leaf test; the builder still rounds twice |
| `disc`, `ngon`, `quad`, `polygon`, `annulus`, `sector` | one face, `z = 0` | yes when the points are exact | yes: one face | yes |
| `extrude` of a region (`solidify`) | the profile cap; the far cap is the profile plane moved by `h` along the unit normal; one wall per boundary edge | caps yes (the far cap needs `√|N|²`, Q23); walls yes when the profile points are exact | caps yes (`push_tri_from` copies them; today both caps carry ONE `prov`); walls are new | the profile carries; Solidify makes the far cap and the walls in f32 (leaf test) |
| `extrude` of an open path (`extrude_wall`) | one wall per segment | yes when the path is exact | yes, per quad | yes, per quad |
| `sweep` (`bm_sweep`) | the end caps: `n = rail[1] − rail[0]`, `d = n · rail[0]`; walls on straight runs | not in the first scope: the rail is f64 (`Path.pts`) | caps are rebuilt with no source | caps explicit; walls per edge |
| `loft` (`bm_loft`) | the caps, on the planes of the two profiles | not in the first scope (the profiles are realized under the identity) | caps are new faces | caps explicit; bands from `bridge_loops` |
| `revolve`, full | band quads (FACETS of the turn) | FACETS, exact in `K` from the exact turn (`Revolve.x`) | yes | SCREW in f32; leaf test |
| `revolve`, partial | the two meridian caps, the second one turned by the exact `angle` | yes | yes (the cap faces at the end of `bm_revolve`) | SCREW caps; leaf test |
| `bevel` / `round` (`bevel.rs`) | the inset faces stay on the input plane; strips and corners are new | insets yes (the input plane); strips no in the first scope | insets yes (`push_tri_from(…, r.src[ti])`); strips and corners are new | the modifier copies the attribute to the insets; a new face takes a neighbour's value (verify, Q24) |
| `shell` (`solidify(…, true)`) | the inner skin is the input faces; the outer skin is offset by `t` | inner yes; outer yes only where the offset is exact (Q23) | inner yes; outer is a copy with one `prov` | Solidify in f32 |
| `offset` of an open sheet (`surface_offset`) | the sheet keeps its plane | yes | yes (a clone) | — |
| SDF trio: closed `offset`, `weld … fillet:`, `smoothmin` (`sdf.rs`) | none: a marching surface | no | no | no (the remesh drops the layer) |
| `hull` | the hull facets | no | not in the Rust evaluator | no (`convex_hull` makes a new bmesh) |
| relief: `emboss`, `engrave` (`relief.rs`) | top and floor on the host plane moved by the depth | not in the first scope (Q12: a lowering over mesh data) | per face `spans`; no plane | per face spans; no plane |
| `fracture` cells (`convex_cell`) | box faces and the bisector planes of `hash` seeds | the source faces yes; the cut faces no (f64 seeds) | source faces through the kernel; cut faces new | the same |
| union / diff / intersect (3-D, `csg::boolean`) | each output face lies on an operand face | the operand's plane | yes (§K.1) | yes: the EXACT solver copies the face attribute (`test_geo.py` checks it for `aitna_prov`) |
| planar leg (`csg::planar_boolean`, `_planar_boolean`) | all output on one plane | the operands' plane | yes when both operands carry ONE exact plane; else no | the layer is dropped |
| `mirror`, `radial` / `ring`, `linear`, `grid`, `map` | instance transforms of the leaf | yes when the matrix is exact (`reflect_x`, `rot_n` at `k/count` turns, `translate_n`) | yes (an `Xf` maps the plane table) | yes (each leaf is baked under its own matrix) |
| `scatter` | instance transforms | no: the matrices are f64 | no | no |
| a seat, a charted layout, a frame placement | instance transforms | a seat yes (`mat.x`); charts, and frames read from a mesh, no (Q15, second half) | as the matrix | as the matrix |
| `connect … with strut` (`strut_geo`, `align_z`) | end caps `d · x = d · q` and `d · x = d · p`, `d = q − p`; the box sides need the rotation | caps yes when the end points are exact (no `acos` is needed); sides need an exact align matrix | not today: `frame_origin` reads the f64 `m`, and `align_z` is `axis_angle(…, acos)`; also the snap band (Q22) | the same (`_align_z`) |
| text | — | — | not in the Rust evaluator | — |

### K.3 The survey: what the Blender reference can stamp or test

- **The layer.** `_stamp_prov` writes one id per SOURCE SPAN onto each face
  that is still at 0 (`realize.py:2048–2079`). So all faces of a prim, and all
  copies of a `mirror` or `radial` leaf, share one id. Nothing names a plane.
- **What carries a face attribute.** The EXACT boolean solver (`_boolean`,
  `mod.solver = "EXACT"`), the join, `_recalc_preserve_cavities`, the bevel
  insets and Solidify.
- **What drops it.** `_planar_boolean` (a new bmesh), the hull, the SDF remesh,
  and the builders that make a fresh bmesh (sweep, loft, skin, fill, bridge,
  fracture cells). Their faces take the node's own id.
- **What merges it.** `_clean_coincident` ends each boolean. Its
  `remove_doubles` welds at `1e-6` (`_COARSE_WELD = 5e-5` when it is gated), so
  a vertex can move off its plane. Its `dissolve_limit(angle_limit=0.001)`
  merges adjacent near-coplanar faces with no regard to the attribute, and the
  merged face keeps the value of one survivor. This is the Blender form of the
  merged kernel face.
- **The exact inputs are in reach.** In the `Prim` arm, the exact prim record
  `g.x` and the exact matrix `mat.x` are both in scope. `_bake` uses neither: it
  calls `xform_point` on f64 locals, which takes the f64 entries.
- **Rounding.** One f32 rounding per vertex holds for the leaf prims (Part
  0.1), the relief mesh and the open-path extrude wall. Solidify, SCREW, the
  sweep, the loft and `create_uvsphere` still round more than once.

### K.4 Reach: how many faces can get an exact plane

This is a static count over the IR 6.0 wires of 402 shapes and 2 120 parts,
from the geometry tree only. A planar generating face counts as EXACT when the
parameters of its leaf are exact and every `Mat4` between the part root and the
leaf carries an exact chain. It counts as CHAIN when a matrix above it has no
exact chain, PARAM when a leaf parameter is a float, and DROP when an SDF
operation is above it. The rows "under a boolean" and "under a bevel" count the
faces that need the kernel carry (§K.1) or the bevel carry (§K.2). The facets of
curved prims are counted apart. The face counts are estimates: a box is 6
faces; a `cyl` or `cone` is 2 caps and 48 facets; a flat prim is 1; an
`extrude`, `sweep` or `loft` is 2 caps (walls not counted); a prism is 2 caps
(sides not counted).

| Planar generating faces | Count | Share |
|---|---|---|
| EXACT, under no operation | 4 866 | 30 % |
| EXACT, under a boolean | 1 580 | 10 % |
| EXACT, under a bevel | 1 882 | 12 % |
| CHAIN (a matrix with no exact chain) | 5 292 | 33 % |
| PARAM (a float parameter) | 622 | 4 % |
| DROP (under the SDF trio) | 1 676 | 10 % |
| `sweep` / `loft` caps (f64 rails) | 222 | 1 % |
| relief faces (counted as 1 per mesh) | 128 | 1 % |
| **all** | **16 268** | |

Facets: 263 312 in all, of which 78 560 (30 %) are EXACT.

So about 51 % of the planar generating faces can carry an exact plane when the
realizer reads the exact chain, and one more third waits on exact matrices. The
inexact matrices come from the scatter, the charted layouts, the frame
placements and the struts. The five assets with the most prims under an inexact
matrix are `riveted_bulkhead` (328), `scatter_dist_probe` (142), `cobble_tile`
(110), `gauges` (102) and `tower_crane` (81). 270 of the 402 shapes have no prim
under an inexact matrix. Per part: 1 413 parts are all EXACT, 74 are mixed, and
633 have no exact face.

### K.5 The design

**D1. The plane layer.** `Mesh` gets a third per-triangle layer, `plane`: an
index into a table `planes`, with the invariants of `prov` and `tex` (empty, or
one entry per triangle, padded on append). Index 0 is INEXACT. A table entry is
one of two kinds:

- `Exact { n: [Exact; 3], d: Exact, facet: bool }`: the oriented plane
  `n · x = d`, where `n` is the outward normal of the face;
- `Merged { candidates: Vec<u32> }`: a kernel face, or a Blender dissolve, that
  holds more than one exact plane (D4).

The canonical form of an exact plane divides `n` and `d` by `|n_i|`, where
`n_i` is the first nonzero component of `n`. The sign of `n_i` is decidable in
`K` (§C.2), so the division keeps the orientation. With the Q14 reduction, two
equal oriented planes then write equal bytes, and the table interns them by
those bytes. A table belongs to one mesh, not to the asset. **The review
compares the plane VALUE (the canonical bytes), never the index.** So the two
kernels need not intern in one order, and two faces from different generating
prims with one plane are one plane: `strider_mech`'s `shin` is
`shin_bone ∪ foot_pad`, and its box faces have the plane values of
`shin_bone`'s (§J.7.1 rows 22, 23). An index names a table row, nothing more.

**D2. The builders state their planes.** Each builder that makes a planar face
states the plane of that face in its own exact parameters, read from `Prim.x`,
`Extrude.x` or `Revolve.x`: the six box planes, the two cyl caps, the facet
planes (`facet: true`), the profile plane of an extrude and its far cap, the
meridian caps of a partial revolve. A builder whose parameters are not exact
writes index 0. The builders already emit face by face (§K.2), so a builder
writes one plane index per face, beside its `prov`.

**D3. The realizer reads the exact chain.** Each `Xf` arm keeps
`Geo::Mat4.x` in place of `Mat4::of(a)`, and the root accumulator is
`Mat4::ident()`. `Mesh::transform` maps each table entry: the normal by
`xform_dir_x(n, DirLaw::Covector)` (that is, `M⁻ᵀ n`; it stays the outward
normal when the determinant is negative, because `transform` also flips the
winding), and `d` by the image of one exact point of the plane. An entry under
an inexact matrix becomes index 0. **The exact vertex lowering (Q19):** a leaf
vertex with a rational local position under a rational matrix is lowered once
from `xform_point_x`. Equal exact coordinates then give equal floats, and the
rounding is monotone, so it keeps `≤`: an exact shared edge on an axis stays a
shared edge in the floats.

**D4. The kernel carry.** The plane index rides `face_id` with the provenance
id and the texture map, as a TRIPLE: `csg::pair_ids` keys on
`(prov, texture map, plane bytes)` and maps the output ids back to the three
layers. `per_face_ids` keeps its rule that the id is constant across each
kernel coplanar face, and adds one rule for the plane:

- all triangles of the kernel face carry one exact plane (by bytes): that plane;
- they carry two or more distinct exact planes: a `Merged` entry that lists
  them (Q17);
- a triangle carries index 0: the kernel face is INEXACT.

The kernel then sees the partition it sees today, so its output stays
bit-identical (the RESEARCH law for a layer on `face_id`). The 368 faces of §K.1
become `Merged` entries or INEXACT; they do not change the geometry. The review
resolves a `Merged` triangle by the verification routine of D8: it tests the
triangle's vertices exactly against each candidate, within the stated realizer
error (Q24). If exactly one candidate passes, the triangle takes it; otherwise
the triangle is INEXACT. `prov` keeps its first-wins rule, for parity with the
reference. The planar leg carries the plane when both operands carry one and
the same exact plane, and writes index 0 otherwise.

**D5. The modelling operations.** An operation that copies a triangle copies
its plane index (`push_tri_from`): the group and the join, the bevel insets,
the first sheet of an extrude or a shell, the open-sheet offset, the bridge
sources. An operation that makes a face writes a plane only where its own exact
inputs state one: the second sheet of an extrude or a shell (Q23), the walls of
an extrude with an exact profile, and the strut caps (D7). Every other new face
is index 0: bevel strips and corners, sweep and loft caps, the SDF trio, relief
faces, fracture cut faces, scatter copies. A bevel region that `region::merge`
builds from two exact planes is a merged face, with the verdict of D4.

**D6. How the review uses the planes.** For each part, each world triangle
reads its plane entry.

1. **Grouping.** Exact triangles group by the canonical bytes of their plane.
   INEXACT triangles keep today's rule: the exact plane key from their floats
   (`exact2d::face_plane`), compared exactly, and the advisory says that the
   comparison is mesh-level (§C.6). In a mixed pair (one exact face, one
   INEXACT face) the review tests the vertices of the INEXACT face exactly
   against the exact plane.
2. **The gap.** Two groups with the same bytes are `EQUAL`. Two exact planes
   with parallel normals and different `d` are `APART`, with an exact gap.
   Nearly parallel pairs follow Q8. Part 5 makes the messages; Part 3 delivers
   the planes.
3. **The region.** Inside one exact plane, the review decides the coincident
   region EXACTLY when both faces are exact leaf polygons: each vertex is the
   exact image of an exact local vertex, and no boolean cut the face. The
   region test then runs on the exact vertices, in the plane frame of the exact
   normal. Otherwise the region test reads the realized triangles in the same
   frame, and an overlap narrower than the stated realizer error does not fire
   (Q20).
4. **Exposure.** The probes and the ray parity stay on the mesh floats, as
   today (§C.2, the residue paragraph).

**D7. The strut.** The cap planes come from the end points, not from the strut
frame: `d · x = d · q` facing `+d`, and `d · x = d · p` facing `−d`, with
`d = q − p`. The end points are exact when the frame sets are exact (a `ring`
with exact parameters), so `strut_geo` must read the exact origin (`Mat4.x`)
and not the f64 `m` that `frame_origin` reads. A cap needs no `acos`. The side
faces need the rotation. Its exact form is algebraic: the rotation that takes
`+Z` onto `d/|d|` has its entries in `ℚ(d)(√|d|², √(d_x² + d_y²))`. So a later
step can give `align_z` an exact matrix. The snap band of Q22 is fixed first.

**D8. The Blender reference.** The recommended form (Q21): at each LEAF, after
`_bake`, the builder tests the f32 vertices of each face exactly against the
leaf's own exact planes (from `g.x` and `mat.x`, with `exactnum` and
`exact_field`), within one f32 rounding of each vertex. The planes of one leaf
are few and far apart, so exactly one passes. The builder writes the index of
that plane into a face attribute `aitna_plane`. The EXACT boolean and the join
carry it, as they carry `aitna_prov`. At the review, each final face is
VERIFIED against its stamped plane within the stated realizer error (Q24). A
face that fails is INEXACT. A face that also passes another candidate of its
part is a merged face (D4). The operations that drop the attribute give 0.

**D9. The wire and the IR. No new wire field.** The exact inputs of each plane
in the first scope ride the 6.0 wire already: `Prim.x`, `Extrude.x`,
`Revolve.x` and `Mat4.x`. A plane id is a product of each realizer and lives in
its mesh, as `prov` does. This follows the Q16 rule (the exact value rides
beside the f64, and only the consumers that need it read it): the review is
that consumer, and it reads the records that the wire already has. Two inputs
do not ride the wire exactly: the strut's end points (its `Xf` holds an f64
`axis_angle`), and the rails and profiles of `sweep` and `loft`. The strut fix
is an exact `Mat4` chain on its `Xf` (D7), with no new node. The rails wait for
the charts (DEFERRED, the second half of Q15). The GLB export carries no plane
id. The advisory can print the exact plane in the 6.0 canonical form (Part 5).

### K.6 Each §J.7 row under the design

| # | Pair | Truth | How the design decides it | Needs |
|---|---|---|---|---|
| 1 | `conveyor_straight` `roller_far` + `roller_near` | z-fight | the side facets of two equal cylinders on one axis have equal exact facet planes; the realized facets overlap over the shared length | D2 facets (Q18), D3 |
| 2–4 | `conveyor_tee` cleats + rails | z-fight | box faces under rational chains, both `y = 11/100` (or `−11/100`): one plane; the exact rectangles overlap with positive area | D2, D3, D6 |
| 5–8 | `truss_probe` strut caps | z-fight | each strut of one span has the cap plane `d · x = d · p` for any thickness, so all caps of a span have one canonical plane; the thin cap lies inside the thick cap | D7, Q22, exact `ring` frame origins |
| 9 | `bench_grinder` `spindle` + `wheel` | z-fight | the shaft cap is `x = 23/100` (the `cyl` cap under an exact quarter turn); the wheel face is `x = 43/200 + 3/200 = 23/100` exactly, and `bevel` carries it on the inset; one plane; the realized overlap is the shaft disc, much wider than the realizer error | D2, D3, D5 (bevel insets) |
| 10 | `conveyor_tee` `junction_cap` + `out_rail_a`, `out_rail_b` | no z-fight | both top faces are `z = 1/10`: one plane; the exact rectangles meet on the line `y = 7/50`, so the exact region has area 0 and the review is silent; with D3 the floats also agree (`round(7/50)` on both sides) | D3 (exact vertex lowering), D6.3 |

The 14 rows of §J.7.1:

| # | Pair | Truth | How the design decides it | Needs |
|---|---|---|---|---|
| 11 | `align_probe` `stud_centred` + `stud_flat` | z-fight | a quarter turn maps the 32-gon onto itself, so the exact facet planes (in `Q(ζ_N)`, `N = lcm(4, 64)`) are equal values; the realized facets overlap over z in [0, 0.06]; the part below the slab top is the exposure question of §J.7.2 | D2 facets (Q18), D3 |
| 12 | `block_and_tackle` `hook` + `lower_block` | silent (a sealed cavity) | the shank cap and the cavity floor have one plane value, z = −151/100; the union carries the cap's plane through the kernel; so the review FIRES, a false positive, until the exposure test of §J.7.2 reads the scene | D4, and Part 0.2 together (Q25) |
| 13 | `booster_tile` `base_plate` + `border_recess` | z-fight | both tops are z = 3/100 by value; the union's f32 float `0.029999999329447746` no longer matters, because the kernel carries the plane value | D3, D4 |
| 14, 15 | `draped_cable` `clamps` + `post_left`, `post_right` | z-fight | both are z = 23/25 by value; the union `post_*` carries it through the kernel | D3, D4 |
| 16 | `iris_hatch` `blade_ring` + `rim` | silent | the planes are equal values, and the region decides; the faces are not exact leaf polygons (a bevel flat), so the region is mesh-level and the Rust realizer's wrong flat still overlaps; NOT decided by Part 3 | a realizer fix (`mesh_equiv`) |
| 17–21 | `sphere_grid_probe` `grid_studs` | z-fight (12 pairs) | the stud frames come from a chart, so their matrices are inexact and the faces are INEXACT; the review stays mesh-level, as today; with an exact charted frame, the four studs at a pole are one square turned by quarter turns, so the plane values are equal | the parked exact charted frame (DEFERRED, "An exact frame for `@ (u, v)` on a prim face"), then D2, D3 |
| 22, 23 | `strider_mech` `legs__*__shin` + `legs__*__shin_bone` | z-fight | the union `shin` carries the box planes of its operand `shin_bone`; equal VALUES, though two generating prims | D1 (value, not index), D4 |
| 24 | `tower_crane` `base_static` (within one part) | silent | a within-part question on Blender's doubled seam; Part 3 does not change the within-part rule | Part 0.2 |

The pair `b_cyl` + `c_unknown` of `truss_probe`, which every side misses today,
is a z-fight by the argument of rows 5 to 8, and D7 decides it the same way.

Of the 24 rows, the design decides 16 correctly by itself (1 to 11, 13 to 15,
22 and 23), one only together with Part 0.2 (12), and
leaves 7 to other work: 16 (a realizer fix), 17 to 21 (the exact charted frame)
and 24 (Part 0.2). (Rows 1 to 4 are right today with the switch ON; the design
keeps them right.)
The probes in `grammar_freeze/zfight_probes/` (branch `zfight/review-divergences`)
are the acceptance tests: each STRICT expected failure that names Part 3 must
change to a pass.

### K.7 Work breakdown (ratified with Q17 to Q25)

1. **3.1 The realizer reads the exact chain** (both kernels): keep
   `Geo::Mat4.x`, start at `Mat4::ident()`, and lower rational leaf vertices
   once (D3, Q19). This alone makes `shared_edge_rails` (row 10) silent in the
   floats. It changes mesh bits, so it rides the 6.0 release regold or a regold
   of its own.
2. **3.2 The plane layer and the prim builders** (D1, D2), the `Xf` and group
   carry, and the review grouping by plane (D6). Rows 1 to 4 and 10.
3. **3.3 The kernel carry** (D4): the triple key, the `Merged` entry and the
   verification routine, with a unit test that the kernel output stays
   bit-identical with and without the plane layer, as for the texture layer.
4. **3.4 The modelling operations** (D5): the bevel insets, the extrude and
   shell sheets (Q23), the partial revolve caps. Row 9.
5. **3.5 The strut** (D7): the snap band fix (Q22), the exact end points, the
   cap planes. Rows 5 to 8.
6. **3.6 The Blender twin** (D8, Q21), including the reference half of rows 5
   to 8.
7. **3.7 The reach report:** a tool that prints, per asset, the planar faces by
   class (EXACT, MERGED, INEXACT and the reason), so that §K.4 is measured on
   the realized meshes and not estimated from the wire.

**The landing order with Part 0.2 (Q25).** Slice 3.3 makes the union faces
carry their plane values, which cures the mixed precision of rows 13 to 15, 22
and 23, and turns row 12 (`block_and_tackle`, a sealed cavity) into a Rust
false positive. So 3.3 lands in the same release as the exposure test of
§J.7.2, or after it. Slices 3.1 and 3.2 do not touch row 12: the `hook` face is
still a kernel f32 value in them.

**The dependency on the parked charted frame.** Rows 17 to 21 need the exact
frame of DEFERRED "An exact frame for `@ (u, v)` on a prim face". Part 3 does
not wait for it: those faces stay INEXACT, and the review stays mesh-level for
them, as today. The DEFERRED trigger gains this use.

### K.8 The scope findings of §J.7.3, item by item

1. **Facet planes.** Agreed, and already the design (D2, Q18): a facet plane is
   exact in `Q(ζ_N)`, `N = lcm(4, 2n)` for `n` segments (its normal is at
   azimuth `1/4 − (k + 1/2)/n` turns and its offset is `r cos(π/n)`), composed
   with the exact chain. §C.6's list ("prim facets at the segment resolution of
   a curved prim" have no generating plane) is therefore too weak; this section
   supersedes that item of the list. The segment count must then be part of the
   denotation or a normative constant: today it is a constant of each builder
   (`48` in `bm_cone`), the same in both kernels. The resolution plan
   (`2026-08-01-resolution-invariant-denotation.md`) owns where it lives.
2. **A plane value, not an id.** Agreed, and the design compares the canonical
   VALUE (D1). The kernel carries an index only to find the value again. A
   bevel flat keeps the plane of its input face (D5: the insets copy the plane
   index), so a bevel is "no generating plane" for its strips and corners only.
3. **The charted frame.** Agreed: a NEW dependency of Part 3 on a parked item,
   for the faces placed through a chart (rows 17 to 21). §K.7 records it, and
   Part 3 ships without it.
4. **Regions.** Agreed for every face that is not an exact leaf polygon: the
   region of such a face stays a mesh fact (D6.3), and row 16 is a realizer
   defect that no plane fixes. The design goes one step further for exact leaf
   polygons, whose region it decides exactly (row 10, a shared edge). Q20 asks
   for the ruling on that step.
5. **The strut frame.** The design needs neither constructive reals nor an
   exact frame for the CAPS: their plane is `d · x = d · p`, from the end points
   alone (D7). The SIDES need the exact rotation, by field operations and
   square roots with no `acos`; agreed that this is a change to the strut
   construction of `connect` in the value layer.
6. **Mixed precision and Part 0.2.** Agreed: the plane value is the cure, since
   it does not read the stored floats, and the landing order is Q25.
