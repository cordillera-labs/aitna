# Plan: Seating, and what consumes a Frame

**Date:** 2026-07-31
**Status:** BUILD ORDER COMPLETE (2026-08-02). Parts A, B, C, D and E are
RATIFIED and filed in `DECISIONS.md` (2026-08-01), as are §A0.1–§A0.5 and
§A0.8–§A0.12. **Every §G step, 0 through 8, is now implemented in both front
ends** — step 8 (the depth law's tier 2) was the LAST build-order item and
landed 2026-08-02. §F.1 is CLOSED (ratified 2026-08-02): the law declines WITH
an `I-SEAT-APPROX` advisory naming the cause — see DECISIONS, "§F.1 closed",
and the TODO entry on shrinking its fire set with new analytic inset branches.
Nothing in this plan remains LIVE except the step-8 rider on the swept-tube
descriptor, now tracked in that TODO entry. Step 8's constants question is
CLOSED (2026-08-02,
same day): the pre-ratification probe broke `K = 16` — no fixed sub-bracket
count survives a steep meridian — and exact derivative-chain root isolation
replaced it (DECISIONS.md, "Tier-2 smooth-piece roots"; RESEARCH.md, "NO fixed
sub-bracket count survives a steep meridian"). `N = 64` stays, now formally
part of the ratified isolation scheme. The ratified Parts stay in this file
because they carry the measured evidence the `DECISIONS.md` entries cite.
**Scope:** State one law for how a rigid body meets a frame, and one boundary
between the things that consume frames and the things that need a surface. Both
laws are missing today, which is why three silent-geometry defects share a root.

**How this file retires:** each Part moves to `DECISIONS.md` when ratified, or to
`DEFERRED.md` when parked. Delete the file when it is empty.

---

## 0. What is broken, measured

Three defects found on 2026-07-31 by auditing `agent-plans/completed/`. All three
are the same missing law seen from different angles.

1. **`place(…) on S of { disc(0.03) }` types clean and ignores its host.** The five
   discs land at `z = 0.000` while the plate's top face is at `z = +0.025`. The
   `on S` clause is accepted and never read. `_distributed_mark_type`
   (`aitna/checker.py:521`) classifies a 2-D body as a mark for `grid`, `linear`,
   `ring` and `radial`, and `place`'s arm (`:6014`) calls neither it nor
   `_check_mount`.
2. **A single-frame consumer does not lift over a set.** `attach stud to:seats`
   with `seats: FrameSet` checks clean, then raises at eval — "attach `to:` must
   evaluate to a Frame or Surface" — and the statement is dropped. `map(seats)`
   refuses outright and steers to `place`.
3. **No consumer states where a body meets its frame.** `place(seats) of {
   cube(0.04) }` puts the cube's centre on the frame, measured `z = 0.025`, so a
   40 mm cube is half-buried in the plate it sits on.

---

## A0. First principles — which values carry extent

Every defect in §0, and every loss catalogued in this plan, is one thing: a value
with extent is projected onto a value without extent, and a consumer downstream
needs what was dropped. This Part states the rule that decides where extent may
live. It governs §A, §B and §D, and it decides question 0 on principle rather than
by choosing the cheapest of three mechanisms.

### A0.1 The rule is already in the source

`aitna/types.py:33`:

```python
DIM = {POINT: 0, FRAME: 0, PATH: 1, AXIS: 1, SURFACE: 2, SOLID: 3}
```

> **A value carries extent if and only if its dimension is ≥ 1.**

Not a new invention. `DIM` is a total function on the geometric sorts, and
`checker.py:3481`'s `anchor_dim` already evaluates it statically for an anchor's
expression — used for joint DOF accounting at `:4094`, then discarded. The static
and analytic machinery exists; nothing carries its answer forward.

A `Frame` is dimension 0. Its basis is **orientation, not extent** — three
directions at a point, with no measure along any of them. That is why every
projection onto a frame loses extent, and why the loss only shows on curved
geometry: at dimension 0 a first-order sample is exact, and curvature is the
second-order term it drops.

### A0.2 Extent is baked into the sort. Facets qualify it.

The answer to "facet or baked" is **baked**, and the existing facet vocabulary
shows why. Facets are capabilities that describe the *shape* of an extent that
already exists:

| facet | what it says about `∂` or the extent |
|---|---|
| `Closed` | the boundary is empty — a loop, a watertight shell |
| `Planar` | the extent lies in a plane |
| `Charted` | the extent carries a coordinate system |
| `OneSided` / `TwoSided` | which sides of the extent are real |
| `Incident` | the extent is attached to a host's boundary |

None of them says whether extent *exists*. Dimension does. So extent is not a
facet, and a facet that tried to add extent to a dimension-0 value would be naming
a loss rather than undoing it — the argument in §B, restated from the hierarchy.

### A0.3 The enumeration

| sort | dim | extent | `∂` is | who needs the extent |
|---|---|---|---|---|
| `Point` | 0 | none | — | — |
| `Frame` | 0 | none (basis is orientation) | — | — |
| `Path` | 1 | arc length | two endpoints, or empty when `Closed` | `sweep` rails, `extrude`, edge selectors |
| `Axis` | 1 | nominal — see A0.4 | — | joint DOF, `revolve` |
| `Surface` | 2 | a chart domain | a boundary loop, or empty when `Closed` | marks, seating depth (§D), `loft`, region ports |
| `Solid` | 3 | a volume | its boundary surfaces (`Faces`) | booleans, `shell`, mass properties |
| `FrameSet` | — | none: an aggregate of dimension-0 values | — | — |
| `Group(elem)` | dim of `elem` | inherits from `elem` | inherits | inherits |
| `Empty` | — | none | — | — |
| `Anchor` | **undefined** | **undefined** | — | **the defect — see A0.5** |
| `Scalar`, `Vec`, `Angle`, `Distance`, `Length`, `Count`, `Index`, `Scale`, `Ratio`, `Bool`, `String`, `Range`, `Ease`, `Material`, `Texture` | — | non-geometric | — | — |

`FrameSet`'s row is §B's conclusion derived rather than argued: it is an aggregate
of dimension-0 values, so it has no extent to carry, and no facet can give it one.

### A0.4 `Axis` is a line, and its stored extent is a redundancy

An axis that carries bounded extent is a segment, and `Path` already covers that
(Alex, 2026-07-31). So `Axis` is a **line**: dimension 1, `∂ = ∅`. Empty boundary
for a different reason than a `Closed` path — unbounded rather than looped — and
the rule needs no exception, because a consumer that requires `∂` is correctly
excluded either way. A hinge needs the direction, not a measure.

`axis(segment(a, b))` therefore reads as a **constructor argument**: the segment
supplies origin and direction. The axis is not the segment.

The implementation does not say that. Measured:

```
anchor hinge_ax = axis(segment((-0.06, 0, 0.08), (0.06, 0, 0.08)))
→ AnchorNode(kind='axis', origin=(0, 0, 0.08), axis=(0.12, 0, 0))
```

`axis` is **unnormalized** — its magnitude is the segment's length. The extent is
smuggled into a field named for a direction, so a consumer that normalizes
discards it and one that does not uses it. One field, two readings, and no
diagnostic either way.

**RATIFIED (Alex, 2026-07-31): normalize the axis in the wire.** Store a unit
direction. Anything wanting a bounded 1-D value writes a `Path`. This is a
wire-format change (`AnchorNode.axis` rides the IR), so it needs a golden review,
and it wants a corpus measurement first: 110 of the corpus's 273 anchors are axes.
No decision is outstanding — this is work.

### A0.5 `Anchor` is a container, and its payload is the richest thing named

`ANCHORV` is a sort (`types.py:16`) and is absent from `DIM`. That is not an
oversight in one function: it means the type system has a geometric sort whose
dimension is unspecified, which a primarily-static geometric type system cannot
have.

The container was designed (Alex, recalled 2026-07-31) to hold a **frame** as a
mount point, a **bounded region of a surface** as a port, or both — the region half
motivated by consumers such as lofting a pipe out of a named region.

**"Both" is derivable, not stored.** A region yields a frame; a frame cannot yield
a region; and `@ coord` is the projection operator, which already exists. The
corpus shows it in use: of 273 anchor declarations, **44 already end in an `@`
projection**, plus 41 more in the parenthesised `(planar … on X) @ …` form. Those
are sites where the region existed in the source and was collapsed at the
declaration, because the container cannot hold it. Held un-projected, `@ center`
moves to the consumer or becomes its default, and one declaration serves both uses.

No case needing both stored was constructible: `@ (u, v)` reaches any point of the
region, and roll is a consumer-side clause on `attach`, not a property of the port.
What would falsify that: a mount frame genuinely off the region it belongs to.

So parameterise the container by what it names, the way `Group(elem)` already is
via `Type.elem`:

> `dim(Anchor(T)) = dim(T)`, and a port serves a consumer needing extent **iff**
> `dim ≥ 1`, a seating-depth consumer (§D) **iff** `dim ≥ 2`.

That answers question 0 from the hierarchy. `AnchorNode(kind='frame')` becomes the
correct representation only for `Anchor(Point)` and `Anchor(Frame)`; W1's
closed-face refusal (§D.1) stops being its own rule and becomes `Closed` on the
named `Surface`. It also predicts the measured evidence in question 0 without being
fitted to it: a Surface-valued anchor emits nothing today precisely because the
representation has no room for a dimension-2 payload.

### A0.6 `@` is two operators, and the region value already exists

`@` is discriminated by its coordinate, not by its base. `_inf_At`
(`aitna/checker.py:4390`) and `_ev_At` (`aitna/bpy/evaluator.py:520`) agree:

| form | static type | runtime value | dim | extent |
|---|---|---|---|---|
| `S @ (u, v)` | `T(FRAME)` | `("frame", o, n, up, right)` | 2 → 0 | **lost** — a PROJECTION |
| `S @ (a..b, c..d)` | `base` — the parent's Type | `G.SubSurf(surf, u0, u1, v0, v1)` | 2 → 2 | **preserved** — a RESTRICTION |
| `S @ (a..b, v)` | `E-ARG` | `E-ARG` | — | a mix of a band and a point is refused, both front ends |

```python
# checker.py, _inf_At
if is_range:
    return base if base.sort in (PATH, SURFACE) else ANY
...
if base.sort == SURFACE:
    return T(FRAME)
```

So the language already has the projection/restriction pair this Part predicts,
and **`G.SubSurf` is the extent-bearing region value** — it carries the parent
surface and a sub-domain of its chart. Question 0 does not need a region value
invented; it needs the existing one to reach an anchor and the IR.

`Path @ a..b` is the same restriction one dimension down, and it types the same way.

**A propagation bug, filed in `TODO.md` (2026-07-31).** Restriction returns `base`
verbatim, so `Closed` survives it. A proper sub-rect of a closed shell HAS a
boundary and is exactly the patch an author wants to mount on, so mounting on one
is refused today:

```
surface shell = ∂ ball                          -- Surface + Closed
surface patch = shell @ (0.2..0.8, 0.2..0.8)    -- keeps Closed — WRONG
ring(count: 4, radius: 0.05) on patch of { disc(0.01) }
→ E-CAP: a closed shell (`∂ solid`) has no single chart
```

Restriction must drop `Closed` and preserve the rest — `Charted` (a sub-domain of
a chart is still charted), `Planar`, the sidedness facets, `Incident`. Drop it
unconditionally, including for `@ (0..1, 0..1)`: the range may be computed, and
claiming `Closed` when it may not hold is the unsound direction.

**This blocks W1.** §D.1's closed-face refusal decides "is `∂F` empty?" through
`Closed`, so until the propagation is fixed W1 would refuse a legitimate sub-rect
port and read as a seating bug.

### A0.7 There are TWO region forms, and they differ only in coordinate system

A 2-D primitive placed in a chart is already a region selector, not just something
projectable for texturing. `(disc(0.12) on top) @ (0.5, 0.5)` types as
`T(SURFACE, ONESIDED, CHARTED)` and already composes — measured 2026-07-31, all
clean: `ring(…) on spot of {…}`, `∂ spot`, `emboss spot depth:`, `attach post
to:spot at:(…)`.

So the language has two region forms:

| form | extent expressed in | runtime value |
|---|---|---|
| `top @ (0.2..0.8, 0.2..0.8)` | **chart coordinates** — a `Ratio` | `G.SubSurf(surf, u0, u1, v0, v1)` |
| `(quad(0.2, 0.1) on top) @ (0.5, 0.5)` | **world units** — a `Distance` | `ChartedMark(kind, params, host, u, v)` |

Both denote a rectangular region of `top`. Nothing in either spelling says which
coordinate system its numbers are in. That is the same axis as the charted
`radius:`/`at:` finding — a `Distance` and a `Ratio` in one call, unmarked — and
it is `agent-plans/2026-07-29-numeric-sorts.md` Part 4's question arriving here.

**Settle the coordinate system before widening the vocabulary**, because widening
commits more primitives to the world-units spelling. **SETTLED by §A0.12 (Alex,
2026-08-01): world units, and the `Ratio` form is refused** — so the widening in
§A0.11 is unblocked.

**The vocabulary is the real gap, and it is not a mechanism gap.** `ChartedMark.kind`
is annotated `"disc" | "quad"`, and everything else is refused:

| primitive as a chart region | result |
|---|---|
| `disc(0.12)`, `quad(0.2, 0.1)` | clean |
| `ngon(6, 0.12)`, `annulus(0.06, 0.12)`, `sector(0.12, 0, 1.2)`, `polygon([…])` | `E-CAP` — "charted marks take a `disc` or `quad` profile" |

All four refusals name prims that already produce a `Surface` elsewhere. So this
needs no new syntax and no new mechanism — it is per-consumer work: relief extrudes
the footprint, a decal needs its UV footprint, and mounting on the mark needs a
chart over a non-rectangular domain. That last one is the only genuinely new
question.

**§A0.11 splits that per-consumer work, and one consumer is ready now.** A surface
ANCHOR needs only the boundary curve, which §A0.8 says each refused primitive
already implies — so the gate at `checker.py:494` refuses a port for reasons that
belong to relief and decal. The last sentence above is also retired: §A0.8
dissolved the non-rectangular-chart question.

**`@` is overloaded three ways, not two** (§A0.6 covers the first two):

1. `base` is `Surface`, point coord → PROJECTION to `Frame`
2. `base` is `Surface`, range coord → RESTRICTION to `SubSurf`
3. `base` is `Charted` (a mark) → ANCHORING in the host chart; returns `base`, and a
   range is refused: "a charted mark anchors at a POINT … not a range (§3.9)"

Reading 3 is why a mark cannot be sub-restricted. Whether that refusal is right
once marks are full regions is an open question — a sub-rect of a disc-shaped
region is well defined.

### A0.8 Non-rectangular chart regions — a region is its boundary

**Ratified (Alex, 2026-07-31): support non-rectangular chart regions.** Every
chart in the language has a rectangular `(u, v)` domain today, which is why
`ChartedMark.kind` stops at `disc | quad` (§A0.7), why a mark cannot be
sub-restricted (§F.6), and why `territory` is blocked (§F.8).

The sphere is the case that looks hard. It is two separate problems, and they have
different answers.

#### A0.8.1 Metric distortion — tier by the chart's first fundamental form

Chart-space distance is surface distance only when the chart is isometric. Each
chart's first fundamental form is closed-form:

| chart | `ds²` | consequence |
|---|---|---|
| `planar` | `du² + dv²` | Euclidean — chart geometry IS surface geometry |
| `cylindrical` (R) | `R² du² + dv²` | developable; unrolls isometrically |
| `conical` | linear in the axial parameter | developable |
| sweep / ribbon | arc-length tables (`aitna/bpy/chart.py`) | near-Euclidean by construction |
| `spherical` (R) | `R² cos²v · du² + R² dv²` | NOT developable — `du` shrinks toward the poles |
| general `revolve`, profile `(r(t), z(t))` | `r(t)² dθ² + (r'² + z'²) dt²` | not developable; geodesics need an ODE |

Three tiers follow from the geometry rather than from a choice:

1. **Developable** (plane, cylinder, cone, ribbon) — chart-space Euclidean IS
   surface distance after unrolling. Exact, no new mathematics.
2. **Sphere** — not developable, but geodesics are GREAT CIRCLES, so geodesic
   distance is closed-form,
   `d = R·arccos(sin v₁ sin v₂ + cos v₁ cos v₂ cos Δu)`,
   and a spherical Voronoi diagram is an exact construction whose cells are
   bounded by great-circle arcs. Still byte-exact; it needs spherical routines
   rather than planar ones.
3. **General surface of revolution** — Clairaut's relation gives a conserved
   quantity along a geodesic (`r·sin θ = const`), but the path itself is a
   generally non-elementary integral. This is where closed form stops and §D.4's
   determinism constraint bites: a numerically solved geodesic makes the result a
   function of solver tolerance rather than of the source.

**So the sphere is not the hard case.** The general revolve is.

**Correction (2026-08-01): this Part and §D.4 do NOT share one rule.** An earlier
draft said they did. They draw their boundary at a similar place for a different
reason, and they read different mathematics:

| need | mathematics | closed-form where |
|---|---|---|
| seating depth (§D) — `g(p)`, distance from `p ∈ ∂F` to the host along `−n̂` | a **ray cast**, one fixed direction | plane, cylinder, cone, sphere exactly; a general profile is a 1-D root find |
| `territory` (§F.8) — nearest seed | **geodesic distance** | developables and the sphere; a general revolve needs an ODE |
| region boundary shape | a *definition* of "straight" | not a computation at all — a design choice |

Only the middle row needs geodesics. So this question is narrower than "can regions
exist on curved surfaces", and §D.4 stands on its own argument, not on this one.

#### A0.8.2 The coordinate singularity, and the representation it forces

A spherical chart's `u` wraps, and at `v = ±90°` it is undefined: a `Δu` there has
zero length. **Any region described as a `(u, v)` predicate inherits that**, so a
cell containing a pole, or straddling the seam, has a degenerate description even
when the region itself is perfectly well behaved.

> **A non-rectangular chart region is defined by its closed boundary `Path` on the
> host surface, not by a `(u, v)` predicate.**

Three things fall out:

1. **The singularity stops mattering.** A boundary is intrinsic — a closed curve on
   the surface — and a pole is an ordinary point on it.
2. **`∂F` comes for free.** That is exactly what §D's seating law reads and what
   question 0 has been chasing. `let rim: Path = ∂ spot` already type-checks.
3. **The vocabulary unifies.** `disc`, `quad`, `ngon`, `polygon` and a Voronoi cell
   stop being five kinds and become one thing — a region bounded by a closed `Path`
   on the surface — differing only in which curve their constructor produces.

It also sits correctly in this Part: a region is dimension 2, its boundary is the
dimension-1 value §A0.3 already assigns it, and the boundary is where every
consumer needing extent actually reads.

#### A0.8.3 What this closes

- **§F.7** (what `(u, v)` means over a non-rectangular domain) — answered: nothing
  has to. The region is its boundary; `(u, v)` remains the chart's own coordinates.
- **§F.6** (may a mark be sub-restricted) — yes, once a mark is a boundary-defined
  region: intersecting two regions is an operation on boundaries.
- **§F.8** (`territory`) — unblocked. A Voronoi cell is a region bounded by a closed
  curve, exact on developable charts and on the sphere.
- **§A0.7's vocabulary gap** — `ngon`/`annulus`/`sector`/`polygon` as marks need no
  new mechanism, only the boundary curve each already implies.

The remaining question — are numerically solved geodesics acceptable on a general
doubly-curved revolve — is answered in §A0.9.

#### A0.9 The metric tier — exact where closed-form, chart-space elsewhere with a lint

**Ratified (Alex, 2026-08-01).** A region construction uses geodesic distance
where geodesic distance is closed-form, and falls back to chart-space distance
elsewhere. The fallback emits a lint. The language does NOT solve geodesics
numerically.

| tier | charts | region construction | diagnostic |
|---|---|---|---|
| **developable** | `planar`, `cylindrical`, `conical`, sweep / ribbon | unroll, then Euclidean — exact | none |
| **spherical** | `spherical` | great-circle distance; Voronoi cells bounded by great-circle arcs — exact | none |
| **general** | general `revolve`, `loft`, swept tube | chart-space distance — metrically approximate | `I-REGION-APPROX` |

##### Why not refuse the general tier, and why not solve it

**A general revolve is a real host but a rare one for this construction.** Refusing
the region there costs an author a whole class of shape for a partition that is
approximate rather than wrong. Degrading with an announcement costs one lint. So
the third tier degrades.

**A numeric geodesic is refused for determinism, not for cost.** `ROADMAP.md:33-56`
puts the verification boundary in a specific place: placement baking stays floats
and transforms and stays byte-exact portable, and mesh baking is where
ε-equivalence begins. A region boundary and a seat inset are **placement-tier** —
they ride the IR wire as coordinates and transforms. An ODE solver there makes the
wire a function of solver tolerance rather than of the source. It would be the
first break of byte-exactness on the placement side, and it breaks it invisibly:
identical source, two backends, two different wires. That is the same failure
§D.4 rules out for a mesh-sampled inset, reached by a different road.

The roadmap already flags `atan2` / `hypot` / `math.dist` as bit-exactness
UNPROVEN at the curved tier. An iterative solve is far past what that note
tolerates.

##### What the author is told, and why the tier is honest

The cost of this choice is that one source seats and partitions differently by
host type — the same discomfort as §F.1, and it is the same answer: the
alternative is a non-reproducible wire, so the restriction is forced rather than
chosen. What makes it acceptable is that **the tier is a static property of the
chart, so the checker states it before anything runs.** The author is never
silently approximate.

`I-REGION-APPROX` (Info tier — the result is usable, and on a shallow profile it
is very close): *"a region on `<host>` uses chart-space distance, not surface
distance — a general surface of revolution has no closed-form geodesic. The
partition is approximate where the profile curves sharply."*

##### LANDMINE — this tier is NOT `Chart.metric`

`Chart.metric` (`aitna/bpy/chart.py:71`) exists and looks like the right flag. It
is not, and reading it would put two charts in the wrong tier.

`metric` answers **"is chart-space spacing uniform?"**, which a layout needs. This
tier answers **"is geodesic distance closed-form?"**, which is developability. They
disagree in both directions:

- **`conical` is `metric=False`** — "a cone develops to a wedge — circumference
  varies" (`chart.py:596`). That is a statement about uniform spacing. A cone
  unrolls to a planar wedge **isometrically**, so it is tier 1 and exact.
- **`spherical` is `metric=False`** — "a sphere is doubly-curved — no metric chart"
  (`chart.py:623`). True, and irrelevant here: a sphere's geodesics are great
  circles, so it is tier 2 and exact.

So the implementation must not overload the boolean. **§A0.10 supersedes the first
draft of this line**, which proposed a second three-valued field beside `metric`.
The better shape is to name the primitive properties and DERIVE `metric` from
them, because `metric` is already a conjunction of two of them.

#### A0.10 The chart property vocabulary — three primitives, one derived

**Measured 2026-08-01.** `Chart.metric` (`aitna/bpy/chart.py:71`) is not a
primitive property. Every consumer that reads it does the same thing: it divides a
real length by a scalar and uses the result as a chart-space step.

| site | what it divides |
|---|---|
| `evaluator.py:3075` | `gap:` / `offset:` layout spacing |
| `evaluator.py:3276` | distributing marks over a chart |
| `evaluator.py:4036` | a single mark — `relief` / `emboss` |
| `evaluator.py:5219` | the IR footprint export |
| `_relief_footprint` | `ru = _curv_radius(ch, …, (0.5 * w / E_u, 0.0))` — the division, in the open |

That division is correct exactly when `E_u` and `E_v` are **constants**. So
`metric` is the derived predicate *"`E_u`/`E_v` may be scalars"*.

##### The three primitives

Each is a condition on the chart's first fundamental form,
`ds² = E du² + 2F du dv + G dv²`:

| facet | condition | what fails without it |
|---|---|---|
| **`Orthogonal`** | `F ≡ 0` | `E_u` and `E_v` are not separable at all — a step in `u` also moves you in `v` |
| **`ConstScale`** | `E`, `G` constant over the domain | separable, but not scalars — one number cannot stand for the whole domain |
| **`Developable`** | `K ≡ 0` | the patch does not unroll to a plane, so chart-space distance is not surface distance |

> **`metric ≡ Orthogonal ∧ ConstScale`.**

Checked against every constructor in `chart.py`, this reproduces the existing flag
exactly, `revolve`'s `metric=straight` included. **`Developable` is absent from the
conjunction**, which is the whole of §A0.9's landmine: the cone is developable but
not `ConstScale`, so the boolean answers `False` to a question it was never asked.

| chart | `Orthogonal` | `ConstScale` | `Developable` | derived `metric` |
|---|---|---|---|---|
| `_flat_chart`, `_cap_chart_from`, `_planar_*` | ✓ | ✓ | ✓ | ✓ |
| `_cylindrical_on_solid` | ✓ | ✓ | ✓ | ✓ |
| `_conical_on_solid` | ✓ | ✗ (`E = r(t)²` varies) | **✓** | ✗ |
| `_sweep_ribbon` | ✓ | ✓ | ✓ | ✓ |
| `_spherical_on_solid` | ✓ | ✗ | ✗ | ✗ |
| `_sweep_tube_chart` | RMF — MEASURE | ✗ | ✗ | ✗ |
| `_revolve_shell` | ✓ | vertical meridian only | straight meridian only | `straight` |
| `_loft_ribbon` | ✗ inferred — MEASURE | ✗ | ✗ | ✗ |

Two cells are inferred rather than measured, and both are marked. The tube is
framed by a rotation-minimizing frame, which makes `F` small but not provably
zero. The loft's own `metric_reason` says "generally warped", and warped means
sheared, which means `F ≠ 0` — but the reason line is prose, not a proof. Measure
both before either cell is load-bearing.

`_subrange` and `_side` (`chart.py:1034`, `:1050`) already inherit `metric` from
the parent. The three primitives inherit the same way, and correctly: a sub-range
of a cone is still developable and still not `ConstScale`.

##### The §A0.9 tier needs no field of its own

With `Developable` carried, the tier is a two-line function rather than stored
state: tier 1 is `Developable`; tier 2 is the `spherical` constructor, which is a
named primitive the checker can see; tier 3 is everything else.

##### Naming — two collisions to avoid

- **`UNIFORM` is taken.** `types.py:50` defines it as *a Group whose elements are
  all one type* — `"weld needs a UNIFORM group"` (`checker.py:5856`). Reusing it
  for constant scale factors would break this repo's own one-word-one-meaning
  rule. Hence `ConstScale`.
- **`PLANAR` is taken** (`types.py:49`), so `Developable` cannot be shortened to
  anything that reads as flat.

##### Why this is the static-analysis fix, not a rename

None of this is static today. `metric` is a runtime field on the Blender
evaluator's `Chart`, and all four gates raise `EvalError("E-CAP: …")` during
evaluation. The checker never sees it — although `CHARTED` is already a `SURFACE`
facet (`checker.py:518`), so a chart property riding the type has precedent.

Split this way, **`Orthogonal` and `Developable` are pure functions of the
constructor.** `cylinder`, `cone` and `sphere` are syntactically visible, so both
are decidable at check time with no evaluation, as is `ConstScale` for every named
primitive.

One family is left: `revolve` and `loft`, where the answer depends on the profile.
That is also where the current code is weakest:

```python
straight = (rmax - rmin) < 1e-6      # chart.py:892
```

An ε test on SAMPLED geometry decides a categorical property. Two profiles either
side of the threshold get different chart semantics. The exact predicate is
available and static whenever the profile is literal: a revolve is `ConstScale`
iff its meridian is a vertical segment, and `Developable` iff its meridian is a
straight segment of any slope. Both read the profile, not its samples.

**So the split is not a rename.** It converts four eval-time refusals into
check-time ones, and it removes an ε from a categorical decision. Only the
computed-profile case stays at eval time, where the checker must answer
conservatively.

##### Work

Independent of §G's steps, and each is falsifiable on its own.

1. Measure the two inferred cells — `_sweep_tube_chart` and `_loft_ribbon` `F`.
2. Add the three primitives to `Chart`, derive `metric`, and assert the derivation
   equals the stored flag on every corpus chart. That is a pure refactor with a
   test that proves it, and nothing else may move.
3. Read the profile AST for `revolve`/`loft` instead of `rmin`/`rmax`. Removes the
   ε. Corpus measurement — it can reclassify a chart, so it moves geometry.
4. Lift the facets to the `SURFACE` type and move the four `E-CAP` gates to the
   checker, leaving an eval-time fallback for a computed profile.

#### A0.11 The 2-D primitive vocabulary IS the surface-anchor constructor

**Raised by Alex, 2026-08-01: the way a primitive is declared in chart space is
also how a non-rectangular surface anchor is spelled.** A circular port is
`disc(r) on S`. This must work, and §A0.8 already says why it can: each of these
primitives implies a closed boundary curve, and a region IS its boundary.

##### Measured 2026-08-01 — half of it already works

Every row is `anchor port = <prim> on top`, with `top` a planar face:

| spelling | checker |
|---|---|
| `disc(0.02) on top` | **VALID** |
| `quad(0.03, 0.02) on top` | **VALID** |
| `ngon(6, 0.02) on top` | `E-CAP` |
| `annulus(0.01, 0.02) on top` | `E-CAP` |
| `sector(0.02, 0, 1.2) on top` | `E-CAP` |
| `polygon([…]) on top` | `E-CAP` |

So a Surface-valued anchor built from a 2-D primitive already type-checks for two
of the six, and §A0.5's `Anchor(T)` needs no new syntax to hold it — `disc(0.02)
on top` types as `T(SURFACE, ONESIDED, CHARTED)` and the anchor wraps what it
names.

##### The gate is on the producer, and it is scoped to the wrong consumer

`checker.py:494`, in `_inf_charted_embed`. That function types the EXPRESSION
`<prim> on <face>`, so its vocabulary restriction fires whatever consumes the
result — including an `anchor` declaration, where the error text reads:

> `` `ngon … on <face>` — charted marks take a `disc` or `quad` profile for now ``

The author wrote an anchor. The restriction is justified by the relief and decal
consumers — §A0.7 states it as per-consumer work: "relief extrudes the footprint,
a decal needs its UV footprint". **A port needs neither.** It needs the boundary
curve and nothing else, which §A0.8.3 already says each refused primitive implies.

So the port consumer unblocks BEFORE relief and decal do, and it unblocks by
moving the gate rather than by doing their work. The gate belongs on the consumer.

##### The docstring's consumer list is stale — measured

`_inf_charted_embed`'s docstring says the value "is NOT a free operand
(booleans/attach/transforms refuse it)". Two counter-examples, both measured
2026-08-01 and both VALID with no diagnostic:

```
anchor port = disc(0.02) on top            -- an anchor consumes it
attach post to:spot at:(0.5, 0.5)          -- `attach` consumes it
```

§A0.7 recorded the second already. The first is new. The claim was true of an
earlier consumer set and no longer describes the checker, so fix the docstring
with the gate — a stale scope comment is what let the mark restriction reach a
port unnoticed.

##### What it buys §D directly

§D.1's W1 works through the rivet case: mounting a small sphere on a large one is
well behaved only once the author "names a cap on the small sphere" so `∂F` is its
rim. A `disc` port says that in one term, on the seating side, in the vocabulary
the author already uses for marks. `∂ port` is a circle, and §D.1 maximises `g`
over it with no special case.

##### GATED on the coordinate-system question, and this is the widening §A0.7 warns about

§A0.7 says: "**Settle the coordinate system before widening the vocabulary**,
because widening commits more primitives to the world-units spelling." This Part
is exactly that widening. `disc(0.02) on top` is a `Distance`; `top @ (0.2..0.8,
…)` is a `Ratio`; nothing in either spelling says which. Committing four more
primitives to the world-units form before that is settled multiplies the surface
the answer has to cover.

So `agent-plans/2026-07-29-numeric-sorts.md` Part 4 gates this Part. It does NOT
gate moving the gate to the consumer, which changes no spelling.

##### Work

1. **Move the vocabulary gate from `_inf_charted_embed` to the mark consumers**,
   and correct the docstring's consumer list. No spelling changes, and the two
   currently-legal primitives keep their behaviour — so the corpus cannot move,
   and that is the measurement.
2. **Then** widen to `ngon` / `annulus` / `sector` / `polygon` for the port
   consumer, once the coordinate system is settled.
3. Relief and decal widen separately, on their own evidence — each needs the work
   §A0.7 names, not this Part's.

#### A0.12 A chart-space primitive is in WORLD UNITS, and the ratio form is refused

**Ratified (Alex, 2026-08-01).** This answers §A0.7's "settle the coordinate
system before widening the vocabulary" for the primitive form, and so unblocks
§A0.11's step 2.

> `disc(0.02) on top` is in world units, because the language already has an
> explicit marker for a ratio and this is not it.

##### The marker exists and is normative

`spec/GRAMMAR_SPEC.md:135` fixes it:

```
NUM       ([0-9]+ ('.' [0-9]+)? | '.' [0-9]+) '%'?  — the '%' is the GLUED
          ratio suffix (20% = 0.2).
```

`%` glues to the final digit, a stray one is a lexical error (`:201`), and the
suffix sorts the literal as `Ratio`. So "unmarked means world units" reads a
distinction the grammar already draws. It is not a convention this Part invents,
which is what makes it safe to rely on: an author who means a fraction has a way
to say so, and did not use it.

##### Why the ratio form is refused rather than defined

`disc(20%) on top` requires the radius to be computed FROM `top`. The referent
does not exist:

- `top` is any mountable or chartable surface, so it has an arbitrary shape.
- The closest generalised referent is something like the arc length of the longest
  chord inside the chart domain — a generalised diameter.
- That is non-intuitive, and on curved geometry it gives results an author cannot
  predict from the source. §A0.9's tiers say why: on a general revolve, chart-space
  chord length is not even surface length.

And the intent has an existing exact spelling. An author who wants a radius
relative to the host binds it:

```
let pad_r: Distance = body_r * 0.2
anchor port = disc(pad_r) on top
```

That is visible in the source, exact, composes with everything, and needs no
generalised diameter. **Refusing the ratio form costs an author one `let` and buys
a referent that never surprises.** A defined-but-unpredictable `%` would cost more,
because its failure is silent geometry.

##### The measured defect this closes

`disc(20%) on top` is **VALID today with no diagnostic** (measured 2026-08-01).
`20%` lexes to `0.2`, prim size args do not enforce a numeric kind, so the disc
takes radius **0.2 world units**. On the 0.10-radius face probed, that is a region
wider than the host it sits on, from a spelling whose author plainly meant a fifth
of the face.

The kind is minted and not enforced anywhere on the path — also measured, `let x:
Distance = 20%` is VALID (numeric-sorts Part 4 records cross-kind binding
conformance as deliberately unchecked). So nothing catches this today at any tier.

##### What stays a `Ratio`, and why the two forms differ

§A0.7's other region form is unaffected: `top @ (0.2..0.8, 0.2..0.8)` stays chart
coordinates and stays `Ratio`. The asymmetry is principled rather than
conventional — **a chart's domain is normalized by construction, so a fraction of
it has an exact referent; a primitive's size has no host-relative referent until
one is invented.** So the two region forms are told apart by their operator AND by
the `%` marker, and neither relies on the reader knowing a convention.

##### Scope

This settles the chart-region spelling. It does **not** settle numeric-sorts Part 4
generally — prim size args elsewhere (`cyl(0.10, 0.04)`) keep taking a bare `num`,
and that stays open on its own evidence.

##### Work

1. **Refuse a `Ratio`-kinded size argument to a chart-region primitive**, steering
   to the computed-`let` form. Per numeric-sorts rule 1, gating a slot needs a spec
   citation that fixes its kind — **this decision is that citation**, so it must
   land in the spec before the gate.
2. Corpus measured 2026-08-01 — **zero bare-`Ratio` size arguments, so the gate is
   E-tier.** See below; the three `%` hits that exist are the endorsed idiom.

##### `%` stays useful INSIDE the size expression, and the corpus already proves it

Searching every `.aitna` for a `%` literal in a chart-region primitive returns
three, all in `aitna/eval/programs/control_pedestal.aitna`:

```
surface pressed_ring = (disc(column_radius * 78%) on column_top) @ center
surface raised_boss  = (disc(column_radius * 40%) on column_top) @ center
surface label_panel  = (quad(column_radius * 120%, column_height * 55%) on column_wall) @ (50%, 50%)
```

**The gate accepts all three, and it must.** `kind_join('*', Distance, Ratio)` is
`Distance` (verified against `aitna/units.py`), so each argument's kind is
`Distance` by the time it reaches the call. What the rule refuses is a size
argument whose kind is `Ratio` — a bare `disc(20%)` — not a `%` appearing anywhere
in the expression.

That is the decision working as intended rather than a lucky escape. `%` used as a
SCALE FACTOR against a host dimension is the computed-relative spelling this Part
recommends, written inline. The author names the referent — `column_radius` — so
there is nothing for the language to guess. `label_panel`'s trailing `@ (50%, 50%)`
is the chart-coordinate form and stays `Ratio`, correctly.

So the corpus contains zero instances of the refused spelling and three of the
endorsed one, in the same file.

---

---

## A. Marks consume a Surface. They are not frame consumers.

**RATIFIED — filed in `DECISIONS.md` (2026-08-01).** The evidence stays here.

**Settled (Alex, 2026-07-31): a mark needs its source surface, especially a curved
one.**

A frame is a **first-order point sample of a surface**: an origin and a tangent
basis at one point. That is sufficient for a rigid body, whose geometry does not
depend on the host. A mark has **extent on the host**, so on a curved surface its
geometry depends on the surface across the whole footprint. A decal on a cylinder
wraps. No frame carries that, because a frame discarded everything except one
point and the tangent plane there.

On a flat host the first-order sample is exact, which is why the flat case appears
to work and hides the distinction.

The implementation already splits correctly, and only the syntax hides it:

| function | returns | for |
|---|---|---|
| `_chart_frames` (`evaluator.py:2810`) | `G.FrameSet` — **chart discarded** | rigid bodies |
| `_chart_layout` | `(u, v, θ)` in chart space → `ChartedMark(host, host_ast, u, v)` | marks |

Both spellings read as `<layout> on S of { … }`, and the discriminator is the
dimensionality of the closure body.

**Consequences.** `place` can never produce a mark, because its input is a
`FrameSet` and the chart is already gone. This is not a limitation to fix; it is
what a frame is. The `on S` clause on `place` is therefore meaningless and should
be refused (`E-ARG`), with the steer pointing at `ring/grid/radial … on S of { … }`.
The precedent is the ratified refusal of bare `grid`'s `spread:` — a clause listed
as legal that no code path consumes.

---

## B. A `FrameSet` is a set of frames. Nothing more.

**RATIFIED — filed in `DECISIONS.md` (2026-08-01).** The evidence stays here.

**Settled (Alex, 2026-07-31).** A consumer uses a `FrameSet` without knowing how it
was generated. Correctness lives in generating the frames correctly and in each
consumer's mounting idiom.

Two designs were considered and rejected:

- **Chart provenance on a `Frame`.** It gives `Frame` a second law — how history
  transports — that every operation would have to define, and none has today. A
  transformed frame's `(u, v)` goes stale silently, because a stale coordinate is
  still a plausible pair of numbers that samples to a real point. A set assembled
  from two charts would make one closure body mean "mark" for some elements and
  "posed disc" for others, decided per element at runtime.
- **A `Charted` facet on `FrameSet`.** Cheaper, and it buys nothing. The real
  discriminator is the dimensionality of the placed thing, which is already static.
  A facet would smuggle the host back into a value that cannot carry it.

**Corollary, and a live gap:** anything that consumes a single `Frame` should lift
over a `FrameSet`. Today `attach` accepts one and dies at eval; `map` refuses one.
Under this Part that lifting is the rule, not a feature.

---

## C. The seat is declared on the mounted object

**RATIFIED — filed in `DECISIONS.md` (2026-08-01).** The evidence stays here.

`by:` is **statement grammar** (`spec/GRAMMAR_SPEC.md:898`), parsed only by
`parse_attach` and `parse_joint`. Combinators are expressions, so they cannot carry
it, and every one of them silently uses the body's own origin.

The seat cannot live on the frame or on the layout, because Part B says consumers
do not know where frames came from. It is a property of **the thing being mounted**,
so it is declared once on that thing and read by every consumer:

```
stud = shape {
  part body = cyl(0.02, 0.05)
  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center
}
```

That is the shipped anchor-port spelling — `sentry_head`'s `foot` in
`aitna/eval/programs/pan_tilt_sentry.aitna`, read by `hinge head to:mast.top by:foot`.
This Part adds no grammar. It makes `place`, `grid`, `linear`, `ring`, `radial`,
`scatter` and `map` read the port that `attach` and `joint` already read.

**Site override**, for mounting one part two ways, as a named argument on the
combinator call rather than a statement clause — so `by:`'s grammatical category
stays intact, the distinction that got `of`-on-joints retired:

```
part studs = place(seats, by: rim) of { stud() }
```

---

## D. How deep the seat sits — RATIFIED (Alex, 2026-08-01)

Part C says *which* face seats. This Part says *how deep* it sits against this
particular host.

**Ratified (Alex, 2026-08-01): adopt the depth law.** Enough of its blockers are
settled for it to be viable — §A0.5 gives the port a type that can hold a face,
§A0.6 gives the region value, §A0.8 gives `∂F`, and §A0.9 sets what "closed-form"
means. Two sub-questions stay open and neither reopens the law: §F.9 (which hosts
it applies to) and §F.1 (whether declining to compute an inset emits a lint).

### D.1 One definition

Let `F` be the seating face named by the port, `∂F` its boundary, `H` the host
surface, and `n̂` the frame normal. For a boundary point `p ∈ ∂F`, let `g(p)` be
the signed distance from `p` to `H` along `−n̂`: positive when `p` stands off the
host, negative when it is inside the material.

> **inset = max(0, max over `p ∈ ∂F` of `g(p)`)**

Push in until no boundary point stands off the host, and never pull out.

The boundary is enough on its own only where the host does not bulge through the
interior of `F`. That holds for every metric chart in §D.3; a host that can bulge
through the middle is out of scope by §D.4.

**Two well-formedness conditions. Both were found by probing the rule rather than
by writing it, and without them it is silent rather than wrong.**

**W1 — the seating face must be a bounded patch.** A closed surface has `∂F = ∅`,
and `max` over an empty set is undefined. Mounting a small sphere on a large one
hits this: read `∂F` loosely as "the face" and the rule buries the small sphere
entirely inside the host.

The language already refuses the mirror image of this on the host side —
`aitna/checker.py:452`, "a closed shell (`∂ solid`) has no single chart — select
one face to mount on (§3.8)". The same fact holds for the mounted side, and the
`Closed` facet already carries it. So a port whose selector is a closed surface is
refused at declaration, with that message shape.

With a well-formed port the case is well behaved: name a cap on the small sphere,
`∂F` is its rim, and the rule buries the pole by the sum of both sagittas so the
rim sits flush — a rivet seated in a curved hull. With no port at all, §E applies
and the sphere's centre lands on the frame.

**W2 — an overhanging face keeps the boundary points that hit.** If `F` overhangs
`H`, the ray from some `p ∈ ∂F` along `−n̂` misses the host and `g(p)` is
undefined — a 1 m plate on a 50 mm sphere. Do not refuse: an overhanging plate on
a post is legitimate. Take the max over boundary points whose ray hits `H`, and if
none hit, fall back to origin-at-frame per §E.

### D.2 The curvature matrix falls out of D.1

Enumerated to confirm intent, not because each row is its own rule. Curvature is
signed **relative to the other body**: positive where a surface curves away from
it. `κ_F` is the seating face's, `κ_H` the host's, and both may differ per
principal direction — a cylinder is flat along its axis and curved across it. The
`max` over `∂F` handles anisotropy and saddles without a special case.

| `κ_F` | `κ_H` | `g` on `∂F` | inset | contact |
|---|---|---|---|---|
| flat | flat | 0 everywhere | 0 | full face |
| flat | convex | positive, peaks at the rim | max sagitta | rim, interior buried |
| flat | concave | negative | 0 | centre line, rim buried |
| convex | flat | 0 (a planar rim rests flat) | 0 | rim |
| convex | convex | positive | max sagitta | rim |
| convex | concave | sign varies with the ratio of radii | per D.1 | conforming when radii match |
| concave | flat | 0 | 0 | rim |
| concave | convex | conforming when radii match, else per D.1 | per D.1 | rim or full |
| curved | curved, non-conforming | no natural read | **0** — fall back to origin at frame | — |

Two rows deserve their names said out loud. **Flat on concave is inset 0**: no
placement of a flat face inside a bore touches everywhere, so the rim buries and
`W-OVERLAP` reports the depth, which is the observable failure (§E). **Convex on
concave with matching radii is conforming**: `g ≡ 0`, and the definition gives 0
without knowing it is a special case.

### D.3 Where it is closed-form

The language already charts these analytically, and `Chart` carries a `metric`
flag: `planar`, `cap`, `cylindrical`, `conical`, `spherical`, `tubular`, `annulus`,
`quad`. For them `g` is arithmetic on the chart parameters and the face extent:

- **planar** → `g ≡ 0`
- **cylindrical**, half-width `w` across the axis → `R − √(R² − w²)`
- **spherical**, face radius `r` → `R − √(R² − r²)`
- **conical / tubular** → the same form, evaluated per boundary point along the
  varying radius

So on a metric host this is not an optimization. It is a max of a closed-form
expression, and it can run in the evaluator where the chart already lives.

### D.4 Why it stops at metric hosts — the constraint that sets the scope

The inset becomes part of the mounted part's transform, and that transform **rides
the IR wire**. `aitna/golden/ir_wire/*.json` are contracts, and `spec/aitna_asset_ir.md`
calls the IR the supported boundary between the compiler and every backend.

An inset sampled from a mesh is a function of tessellation, not of the source. Two
backends at different resolutions would emit different wires from identical source,
and the goldens would move whenever tessellation changed. That is a worse failure
than the gap this law exists to remove, because it is invisible in the source and
it breaks reproducibility rather than geometry.

An analytic inset is a pure function of the source. **So the law applies exactly
where the inset is analytic, and falls back to origin-at-frame everywhere else** —
the same line `W-DECAL-DIST-CYL` already draws for distributed decals.

**Corrected 2026-08-01: this line said "where the chart is metric", which
contradicted §D.3 above it.** §D.3 gives closed-form `g` for `conical`,
`spherical` and `tubular`, and all three are `metric=False` in `chart.py`
(`:596`, `:623`, `:787`). The old wording therefore excluded the exact three cases
§D.3 had just given formulas for. See §F.9 — the property this law needs is a
fourth one, and it does not live on the chart at all.

---

## E. The default stays origin-at-frame

**RATIFIED — filed in `DECISIONS.md` (2026-08-01).** The evidence stays here.

**Settled (Alex, 2026-07-31).** Where D.1 does not apply, a body's own origin lands
on the frame. Three reasons, and the third is the general one:

1. Overlap into a curved host is frequently what the author wants. A cylindrical
   stud on a curved wall should sink in.
2. An authored part that should seat by its base can put its origin there, which is
   what a port already does.
3. **Prefer the default whose failure mode is observable.** Origin-at-frame fails
   toward overlap. `W-OVERLAP` already detects it and already grades it by depth —
   its own comment says "a hair's overshoot on a recess reads nothing like a part
   buried in another, and the remedy differs", and flush contact is exempt.

Base-seating fails toward a hairline gap on a curved host, and the lint that would
catch it is `I-SEAM` — which **skips already-attached pairs by design**, because
attachment is supposed to guarantee contact. Making base-seating the default would
break that guarantee and then require `I-SEAM` to make a tolerance judgment on
exactly the pairs it currently trusts. Overlap needs no such judgment: volumes
either interpenetrate or they do not, and the depth is a number.

---

## F. Open questions

0. **RESOLVED IN DESIGN (Alex, 2026-08-01) — the defect stands, the answer is
   settled, the residue is implementation.** The text below states the defect and
   still reads as open. It predates §A0.4–§A0.8, which answer it. Read the
   resolution at the END of this entry; the diagnosis is kept because it is the
   measured evidence the design rests on.

   **The defect — a port cannot supply `∂F`.** Part C declares the seat as an
   anchor port. Part D needs the seating face's boundary. An anchor evaluates to a
   frame and the face is discarded:

   ```
   anchor foot = (planar(normal: (0, 0, -1)) on yoke) @ center
   → AnchorNode(id='foot', kind='frame', origin=(0,0,0), axis=(0,0,-1), up=…, right=…)
   ```

   That is the same lossy projection as `_chart_frames` (§A), one level down: a
   port is a first-order sample of the seating face, as a chart frame is of the
   host. So §D is not implementable on top of §C as written, and §C's "adds no
   grammar" claim holds only for the §E default.

   Three ways out, one already disqualified:
   - **The port carries the face** — a new `AnchorNode` kind with extent. It rides
     the IR wire, so it is a wire-format change and a golden review.
   - **The depth law reads the anchor's selector AST rather than its value** —
     cheap in the evaluator, and **ruled out by §D.4's own argument**: the IR must
     carry everything a backend needs, and a law reading source the IR does not
     carry breaks the same reproducibility contract that ruled out sampled insets.
   - **A separate seating-face declaration**, distinct from an anchor.

   The WORK below gates build step 5. Steps 1–4 and 6 do not depend on it.

   **The region VALUE already exists — see §A0.6.** `S @ (a..b, c..d)` is a
   restriction, typed as the parent `Surface` and evaluating to
   `G.SubSurf(surf, u0, u1, v0, v1)`, which carries the parent surface and a
   sub-domain of its chart. So this question is not "design a region value". It is
   "let the existing one reach an anchor and the IR". Fix §A0.6's `Closed`
   propagation first, since W1 depends on it.

   **Measured 2026-07-31: the first option is already half-declared.** Alex recalls
   designing a port that carries both a frame and a region extent, for consumers
   such as lofting a pipe out of a named region on a surface. The frame half
   shipped. The region half is accepted by the checker and implemented nowhere:

   | spelling | checker | evaluator | IR |
   |---|---|---|---|
   | `anchor foot = (planar … on body) @ center` | accepts | works | `AnchorNode(kind='frame')` |
   | `anchor pad = planar(normal:(0,0,1)) on body` — Surface-valued | accepts | — | **no anchor emitted** |
   | `surface pad = …` then `attach post to:w.pad` | accepts | **raises** `cannot evaluate member access '.pad'`, statement dropped | — |
   | `AssetIR` | | | no `surfaces` / `regions` field exists |

   Dotted access across an instance works for anchors — `to:mast.top` is
   corpus-green in `pan_tilt_sentry.aitna` — and not for surfaces. So the work is
   not a new mechanism but three named gaps behind a checker that already says
   yes: an evaluator arm for surface member access across an instance, a
   Surface-valued anchor that emits something, and an IR field to carry a region.
   Only the third is a wire-format change.

   The consumers already exist: `spec/aitna_operational_semantics.md:270` has
   `loft a b` over Surface REGIONS, and `spec/aitna_cheatsheet.md:295` has
   `ribbon.left_rail`, a named boundary edge of a swept surface. Lofting from a
   named region is not a new operator — it is that operator reached through a port
   that cannot hold its operand.

   **Subsumption:** a region yields a frame (centre and outward normal); a frame
   cannot yield a region. So one port kind serves the mating consumer and the
   seating consumer both, and `kind='frame'` stays only for anchors with no face —
   `point(…)` and `axis(…)`.

   ---

   #### The resolution — three Parts already answer this, and they compose

   The first option above is the one taken, and it is no longer "a new `AnchorNode`
   kind" invented for §D. Each half of it is a Part that stands on its own:

   | need | answered by | what it gives |
   |---|---|---|
   | a type that can HOLD a face | **§A0.5** — `Anchor(T)`, parameterised the way `Group(elem)` already is | `dim(Anchor(T)) = dim(T)`; a port serves an extent consumer iff `dim ≥ 1`, and §D iff `dim ≥ 2` |
   | a VALUE with extent to put in it | **§A0.6** — `S @ (a..b, c..d)` already mints `G.SubSurf` | the region value exists and ships; it needs no invention |
   | `∂F` itself | **§A0.8** — a region IS its closed boundary `Path` | §A0.8.2 point 2: "`∂F` comes for free … exactly what §D's seating law reads and what question 0 has been chasing" |
   | a NON-rectangular face | **§F.8** — `territory` generalises `SubSurf` from a rectangle to a Voronoi cell | one concept, differing only in which curve the constructor produces |

   So the chain closes: `Anchor(Surface)` holds a `SubSurf` (or a `territory`
   cell), and `∂` of that is the boundary §D.1 maximises `g` over. §D becomes
   implementable on top of §C, and §C's "adds no grammar" claim is restored for
   the §E default.

   **It is opt-in and explicit, by the same argument §F.8 uses.** A port holds its
   region only where the author declares a Surface-valued anchor. Nothing acquires
   extent implicitly: an anchor that ends in `@ center` is `Anchor(Frame)` and
   keeps today's behaviour and today's wire exactly. §F.8 rejects implicit
   territories because a silent dependency on a whole seed set changes existing
   geometry from a distance; the identical argument applies here, one level down.
   §A0.5's corpus measurement says the cost is bounded — 44 of 273 anchors already
   end in an `@` projection, and those are the sites where the region existed in
   the source and was collapsed at the declaration.

   **Progress 2026-08-01 (review session): item 3 is DONE, pending the
   review-commit; item 4 is RESOLVED.** Alex ratified shape (a) below — see
   DECISIONS.md "A region port is `AnchorNode.kind='region'` …" for the WHY —
   and the `Anchor(T)` parameter is INFERRED from the selector, never written
   (item 4, same DECISIONS entry). Wire 2.2 ships it in both front ends:
   `ir.py` + `ir.rs`/`compile.rs` emit `kind="region"` with
   `region_form/region_host/region_u0..region_v1` and the centre-frame
   subsumption row; `spec/aitna_asset_ir.md` is updated; the golden fixture is
   `aitna/eval/programs/region_port_probe.aitna` (both golden sets regenerated,
   Rust gate byte-exact).

   **Progress 2026-08-01 (later the same day): the residue is CLOSED.** The Rust
   `PortRec` was frame-shaped, so a surface port across an instance
   (`attach post to:w.pad at:(u,v)`) had no Rust counterpart. It now carries the
   LIVE value — `AnchorGeom::Region(Box<Geo>)` — a pose wraps one `Geo::Xf`
   (`_pose_anchor_value`'s own arm), and every consumer re-charts. Three things
   fall out: the `to:` target arm works; the three `#[serde(skip)]` extent fields
   on `AnchorNode` are deleted; and a REAL transport-law bug goes with them. The
   old arm posed a region by the FRAME law, which disagrees with
   `Chart.transformed` under a REFLECTION (see RESEARCH.md, "A region port poses
   as a SURFACE, not as a frame"). The numeric differential is
   `rust/aitna-core/tests/region_port_transport.rs` +
   `test_region_port_transport_across_instance`, over a translated, a rotated, a
   MIRRORED and a stacked pose; the corpus fixture is
   `aitna/eval/programs/region_seat_probe.aitna`.

   **One earlier residue note was WRONG, and this corrects it.** This entry and
   the region-slice records reported `placement_anchor_kind` as a Rust
   divergence. It is not, and it never was: `compile.rs:1263` post-passes the
   field from the compiled anchors' own `.kind` generically, so `"region"` flows
   through with no arm of its own (measured 2026-08-01 against `5245706`).

   **Progress 2026-08-01 (overnight):** items 1 and 2 below are DONE —
   `_pose_anchor_value` poses a surface handle (`Xf(mat, v)`), and
   `eval_anchors` exports named surfaces as mount handles, so
   `attach post to:w.pad at:(u,v)` and `to:w.lid` both work across a MOVED
   instance (test_eval `test_surface_port_across_instance`). Item 3 (the IR
   region field) was measured overnight and held for review, deliberately:

   > **Measured:** the wire serializes EVERY `AnchorNode` field, nulls
   > included (`anchor_probe.ir.json` carries `"axis_end_x_source_ref": null`
   > rows). So there is no additive path — ANY new field reprints every
   > golden, and a new top-level `regions` key touches every golden too.
   > That is exactly the "golden review, not a regold" case, so it waits for
   > review rather than landing overnight.

   Three shapes for the review to pick from:
   - **(a) `AnchorNode.kind = "region"` + nullable payload fields**
     (`region_form: "subsurf" | "disc" | "quad"`, `region_host`, and the
     form's params — `u0,u1,v0,v1` in chart coords, or size params + `(u,v)`).
     Fits §A0.5's `Anchor(T)` directly: the region IS an anchor payload, and
     `origin/axis/up/right` stay the region's centre frame so every existing
     frame consumer works unchanged (the subsumption row). Golden diff: every
     anchor row gains null fields — mechanical, large, reviewable.
   - **(b) a new top-level `regions` list** beside `anchors`. Golden diff:
     one new key per file. Splits one concept across two tables — the §A0.5
     argument says the container is ONE thing parameterised by its payload.
   - **(c) a side table keyed by anchor id.** Smallest diff, worst shape:
     a reader must join two tables to know what an anchor is.

   Recommendation: **(a)** — it is the ratified type structure made concrete,
   and the diff is mechanical. Whichever lands must also update
   `spec/aitna_asset_ir.md` (normative) and add a golden fixture with a
   region-carrying port.

   **What is genuinely left**, none of it a design question:

   1. **Fix §A0.6's `Closed` propagation.** Restriction returns `base` verbatim,
      so a sub-rect of a shell keeps `Closed` and is refused as a mount host. This
      is first — W1 depends on it, and it is filed in `TODO.md` already.
   2. **Three named implementation gaps behind a checker that already says yes:**
      an evaluator arm for surface member access across an instance, a
      Surface-valued anchor that emits something, and an IR field to carry a
      region. Measured in the table above.
   3. **One wire-format change** — gap 3 only. It needs a golden review, not a
      regold. DONE 2026-08-01 (wire 2.2, shape (a)) — see the progress note at
      the top of this entry.
   4. **The `Anchor(T)` spelling.** RESOLVED 2026-08-01: the parameter is
      INFERRED from the selector, never written (DECISIONS.md, same entry as
      shape (a)).

   Build step 5 is therefore gated on the WORK above, not on a decision.

   **Does the subsumption row extend to a joint's `to:` target? RATIFIED (Alex,
   2026-08-01): no — filed in DECISIONS.md, "A joint `to:` target must be
   frame-like; a region port is refused, never defaulted".** The row serves a
   consumer asking "where is the face?" (mate/seat); a joint asks "where is the
   motion axis?", which a region does not answer without an author-chosen
   default (§F.8's implicit-territory argument, one level down). A region
   `to:` target is now refused, both front ends, with a steer to project it
   explicitly (`to:(<port> @ center)`).

1. **Is the analytic-only restriction acceptable?** It means the same source seats
   differently on a `revolve` host than on a mesh-equivalent one. The alternative
   is a non-reproducible IR wire (§D.4), so the restriction looks forced, but it
   should be stated in the spec rather than discovered.

   **§A0.9 sets the precedent, and it narrows this question to one point.** There,
   the same choice was ratified as degrade-with-a-lint rather than refuse. §D
   currently degrades SILENTLY — it falls back to origin-at-frame and leaves
   `W-OVERLAP` to report the consequence. So the question is no longer "is the
   restriction acceptable" but **"does §D owe the author an `I-SEAT-APPROX` at the
   moment it declines to compute the inset?"** `W-OVERLAP` fires on the symptom,
   not on the cause, and it cannot say "this host has no analytic inset".
2. **The site-override spelling — ANSWERED (Alex, 2026-08-01): use `by:`.**
   `place(seats, by: rim)`, as a named argument on the combinator call.

   **The category objection is weaker than this question assumed, and the
   measurement settles it.** Checking `vocab.COMBINATOR_PARAMS`/`PIPE_OP_PARAMS`
   against the statement clause words, **`at` and `facing` are ALREADY
   dual-category** — `attach post to:spot at:(0.5, 0.5)` and `grid(… at:(u,v))`
   both ship. So `by:` in both categories is the third instance of an existing
   pattern, not a new kind of thing.

   The alternative — a second word such as `seat:` — was refused: an author would
   declare `anchor foot`, then write `by:foot` in a statement and `seat:foot` in a
   combinator. One meaning, two words, which is the failure this repo's writing
   standard names, and a worse cost than the dual category. Position disambiguates
   visually: inside the parentheses it is an argument, after the statement it is a
   clause.
3. **A bare-word seat** — `by: base`, meaning the extreme face against the frame
   normal, computed rather than declared. It would make the common case one word.
   It is a new built-in selector with its own naming question, so it needs a cold
   blind-author probe per `DECISIONS.md`.
4. **Does the concave case want its own Info lint?** §D.2 row 3 deliberately buries
   the rim. `W-OVERLAP` will report it, and an author who meant it has no way to
   say so.
5. **Lifting a single-frame consumer over a `FrameSet` — ANSWERED (Alex,
   2026-08-01): no lifting. `place` registers the relation instead.**

   **The explicit distribution syntax already exists and it is `place`.** Measured
   2026-08-01: `place(seats) of { cyl(0.005, 0.02) }` is VALID today with no
   diagnostic, and `_call_place` → `_stamp(frames, closure)` poses one copy per
   frame. `map` is deliberately NOT that — `_map_over`'s docstring says it binds
   "the VALUE (not an index or a frame — the distinction from `_stamp`)". `map`
   is a value functor, `place` is a poser, and `agent-plans/2026-07-11-collections-and-zip.md`
   D6 already keeps them distinct by input contract.

   **So `map(seats)` refusing is CORRECT, and §0's defect 2 was half mis-framed.**
   What IS a defect is the stage it refuses at: `map(seats) of { f: Frame -> … }`
   type-checks clean and dies at eval with a good steer two stages too late, and
   `attach stud to:seats` does the same. Closing both AT CHECK TIME is plain
   correctness and needed no decision.

   **The real gap is the relation edge, not the lifting.** `place` poses N copies
   and registers no `attach_parent` edge, so `I-LOOSE` fires on them. That is
   `AUTHORING_ISSUES.md` AF-2, measured on a real asset: an author rewrote a bolt
   bank from `grid … on` to a hand-centred bank plus an explicit `attach` purely
   to satisfy the linter, and "the exported geometry is byte-identical".

   **Ratified: the stamping family registers the relation.** No grammar changes.
   `attach X to:<FrameSet>` stays refused, now at check time. This cannot touch
   the DOF surface, because `place` mints no joints — which is what made the
   automatic-lifting option unsafe: `joint` shares the `to:` grammar, so lifting
   it would make the DOF count a function of a set's cardinality, against the
   language's guarantee that DOF come only from explicit `param`s (§3.8, §12).
   AF-2 notes the resolution machinery exists —
   `relation_resolution._attach_hidden_host_parts:149`.

---

6. **May a mark be sub-restricted? — ANSWERED by §A0.8: yes.** `@` on a `Charted`
   base means "anchor this mark in its host chart" and refuses a range: "a charted
   mark anchors at a POINT … not a range (§3.9)". That was right when a mark was a
   decal. Once a mark is a boundary-defined region, a sub-rect of a disc-shaped
   region is well defined, and intersecting two regions is an operation on
   boundaries. The refusal does not survive.

7. **What does `(u, v)` mean over a non-rectangular domain? — DISSOLVED by §A0.8.**
   Nothing has to answer it. A region is defined by its closed boundary `Path` on
   the host surface, not by a `(u, v)` predicate, so `(u, v)` stays the chart's own
   coordinates and the region never needs its own.

8. **`territory` — a named Voronoi partition of a chart (PROPOSED, Alex 2026-07-31).**
   Partition a host surface into one cell per seed and let a consumer map over the
   cells:

   ```
   surface cells = territory(rivets) on top
   part facets = map(cells) of { c: Surface -> ... }
   ```

   **It is a restriction, so it fits §A0**: dimension 2 in, dimension 2 out,
   yielding a `Group(Surface)` of cells rather than one rectangle — `SubSurf`
   generalised from a rectangle to an arbitrary cell.

   **The machinery exists.** `_voronoi_cells(seeds, rect2d)`
   (`aitna/bpy/evaluator.py:1886`) already computes Voronoi cells of seeds in a 2-D
   rectangle, built for `fracture`. Charts are arc-length parameterised
   (`chart.py`'s meridian and rail tables), so chart-space distance tracks surface
   distance closely on developable charts and exactly on an unrolled plane or
   cylinder. A doubly-curved host (sphere) is where chart-space nearest genuinely
   diverges from surface nearest, and needs its own answer.

   **It MUST be explicit and named, not implicit on every mount.** The first form
   of this idea gave every mount on a surface a cell automatically. Then `n` is a
   property of the whole shape body, and adding one unrelated mount resizes every
   other mount's territory — silently changing existing geometry for any consumer
   that reads a cell. That is the same non-locality §B rejects for chart provenance,
   one level up. Naming the seed set makes the dependency visible in the source.

   **Why it earns its place** — three consumers with no current answer:
   - a spacing lint: does the element at a mount overflow its territory?
   - relief and decal footprint clipping to a bounded region;
   - fill-my-cell sizing, so `of { fill }` sizes each element to its territory
     instead of the author hand-computing a radius from a count.

   **It lands on the EXACT side of the verification boundary.**
   `agent-plans/2026-07-26-path-layout-and-frieze.md` Part F holds that a
   piecewise-constant region arrangement stays byte-exact and watertight with
   explicit step walls, while a CONTINUOUS heightmap needs a displaced tessellation
   with a resolution knob and lands on the ε-equivalence side. A territory
   partition is piecewise-constant by construction, so a per-cell height closure is
   the exact kind — faceted armour, crystal facets, scales — not the tessellated
   kind. That makes it cheap in the dimension this repo guards hardest.

   **UNBLOCKED (2026-08-01).** Two things blocked it, and both are answered. §A0.8
   removes the `(u, v)` question — a cell is its closed boundary `Path`, so it
   needs no coordinates of its own. §A0.9 sets the distance it partitions by:
   great-circle on a sphere and unrolled-Euclidean on a developable, both exact;
   chart-space with `I-REGION-APPROX` on a general revolve.

   One implementation note follows from that. `_voronoi_cells(seeds, rect2d)`
   (`aitna/bpy/evaluator.py:1886`) serves tier 1 directly, since an unrolled
   developable chart IS a plane. It does NOT serve tier 2 — a spherical Voronoi
   diagram is a distinct construction, not the planar one run on `(u, v)`, and
   running the planar one on a wrapping periodic domain is wrong at the seam as
   well as at the poles.

9. **§D needs a FOURTH property, and it is not on the chart (OPEN, found
   2026-08-01).** §D.4 said the depth law "applies exactly where the chart is
   metric". §D.3 gives closed-form `g` for `conical`, `spherical` and `tubular`,
   and `chart.py` marks all three `metric=False`. The two statements cannot both
   hold. §D.4 is corrected above; the property it should name is still open.

   §A0.10 says why the confusion was structural rather than careless. `metric` is
   `Orthogonal ∧ ConstScale`, and **the seating law needs neither**. `g(p)` is a
   ray cast from one boundary point along one fixed direction. It does not divide
   a length by `E_u`, so a varying scale factor costs it nothing — which is
   exactly why a cone is fine for §D and refused by the flag §D.4 cited.

   What it does need is that the **host's surface is an analytic quadric**, so the
   ray-surface intersection has a closed form. Note where that property lives:
   §A0.10's three are properties of a CHART, and this one is a property of the
   HOST PRIMITIVE. A sphere is a quadric whatever chart is laid on it.

   **ANSWERED (Alex, 2026-08-01): quadrics AND the 1-D monotone revolve.**

   **Tier 1 — quadrics, exact.** `plane` (a `cube`/`box`/`prism` face), `cylinder`,
   `cone`, `sphere`. The ray-surface intersection is a closed-form quadratic root,
   the host constructor is syntactically visible, and this is exactly the list §D.3
   already writes formulas for — so §D.3 and §D.4 become consistent.

   **Tier 2 — a general `revolve` with a MONOTONE profile, by a 1-D root find.**
   §A0.9 answered NO to an ODE for geodesics, and that answer does NOT transfer,
   for a reason worth stating precisely:

   > §A0.9 refused a numeric geodesic because the result becomes a function of
   > SOLVER TOLERANCE rather than of the source. A bisection with a spec-fixed
   > iteration count and a spec-fixed arithmetic order has no tolerance parameter.
   > It is a pure deterministic function of the source — approximate, but
   > reproducibly so, with a statable error bound.

   That distinction is the whole of the difference. An adaptive ODE integrator
   chooses its own step count from the data; a fixed-iteration bisection does not.

   **The condition this puts on the implementation is therefore NORMATIVE, not an
   optimization.** Two backends must agree bit-for-bit, so the spec fixes the
   bracket, the iteration count and the arithmetic order, and the reference
   implementation is the definition. A backend that "improves" the solve diverges
   the wire. Monotonicity of the profile is what guarantees the bracket contains
   exactly one root; a non-monotone profile falls back to origin-at-frame.

   **The torus was NOT taken.** A `revolve` of a closed meridian is a quartic, and
   its closed form suffers catastrophic cancellation near tangency — which is
   precisely the grazing case a seating inset hits. "Closed form" would stop
   implying "stable", which is §A0.9's failure arriving by a different road. A
   torus is reached instead through tier 2 when its profile is monotone over the
   span, and falls back otherwise.

   Build step 5 is unblocked. Tier 1 ships first and stands alone; tier 2 needs its
   scheme in the spec before it ships.

10. **Is attach-mounts / joint-pivots an oversight? — RETIRED 2026-08-01.**
    Answered (c): the symmetry IS a design principle. A part's seating relation
    seats it, and `attach`, `joint … by:` and a bare `joint … to:<Frame>` now
    mount through the identical construction. See the DECISIONS.md entry "A
    part's seating relation seats it" for Alex's two arguments (the keyword
    ladder; parts-library click-together) and for why the old behavior had no
    argument behind it — it was spec text describing an implementation.

    The corpus objection this item raised turned out to be a MIGRATION, not a
    blocker: `f32ae7a` moved 15 bare Frame-target joints to `.normal` Axis
    targets (identical `(pivot, axis)` by D7, future-proof under both laws), the
    flip found 2 more, and the law then landed with ZERO geometry movement across
    all 400 corpus shapes. The proposed pivot-proximity advisory (option b) is
    not needed and is not built: the failure it would have warned about is now
    simply not a failure.

## G. Build order

**Progress (2026-08-01, follow-up session): the step-5 residues are CLOSED.**
The stamping family's `by:` seat and its inset now ship in `compile.rs` too, and
the Rust port record carries the live `Surface` instead of three
`#[serde(skip)]` extent fields — which deletes a REAL transport-law divergence
under a reflection (RESEARCH.md). Both `TECH_DEBT.md` entries are retired, plus
the third (a region port as a `to:` target across an instance). Corpus fixture
`aitna/eval/programs/region_seat_probe.aitna`; numeric differential
`rust/aitna-core/tests/region_port_transport.rs` +
`test_region_port_transport_across_instance`. ir_equiv PASS 357 → 360, FAIL 0.

**Progress (2026-08-02, overnight): STEP 8 IS DONE, and it was the LAST item —
the §G build order is complete.** The depth law's tier 2 (a general `revolve`
host, exact meridian pieces + a fixed-count bisection) is normative in
`spec/aitna_operational_semantics.md` §5.4 and implemented in both front ends.
See the step for the measurement and for the three departures from the draft.

**Progress (2026-08-01, review session): STEP 5 IS DONE** — the seat inset,
tier-1 hosts, in both front ends, with the law normative in
`spec/aitna_operational_semantics.md` §5. See the step for the measurement. Only
step 8 (tier 2, the monotone-revolve root find) remains.

**Progress (2026-08-01, overnight):** steps 0, 1, 2, 3+4 and 6 are DONE, both
front ends, all suites green (commits `d74cf4a`, `4d09ba9`, `0d07f48`+`a92e129`,
`32887b2`). **Step 7 is DONE** — the stamping family (`grid`/`linear`/`ring`/
`radial`/`scatter … on S`) and `let`-hosted attach targets now register a "rides
on" edge for the `I-LOOSE`/`W-FLOAT` lint (closes `AF-2`). Blender-backend lint
only, so the "both front ends" rule does not apply. An intensive-tier scan of the
287-file corpus (0 errored) measured the effect: `I-LOOSE` fires dropped from 1025
across 165 files to 977 across 146 files; `W-FLOAT` is unchanged at 326 fires
across 91 files. No geometry changed. §F.0's items 1–2 are DONE (`442f081`); item 3
(the IR region field, wire 2.2) is DONE pending the review-commit and item 4 is
RESOLVED (inferred parameter) — see the §F.0 progress note and DECISIONS.md.
Step 5's prerequisites are therefore ALL met. Steps 5 and 8 remain: 8 needs 5
plus its normative bisection scheme in the spec.

Each step is independently falsifiable and none needs the next, EXCEPT step 3,
which needs step 0; step 5, which needs §F.0's three work items (restated on the
step); and step 8, which needs step 5. **No step is gated on an open question any
more** — §F.2, §F.5 and §F.9 were ratified 2026-08-01, and steps 2 and 3+4 were
corrected and re-ratified 2026-08-01 after a pre-implementation review.

**Every step lands in BOTH front ends.** A diagnostic added to
`aitna/checker.py` needs its counterpart in `rust/aitna-core/src/sem.rs` (or
`compile.rs`), with a byte-identical message — the precedent is `E-POLYGON-FLAT`
(`_lint_polygon_flat` / `lint_polygon_flat`, 2026-07-31) and the arg-shape slice
in `TODO.md`. `same_source_equiv --strict` does NOT catch a gap here: it compares
PARSERS, not checkers. So every line estimate below is the Python half only;
budget the port and a negative corpus case with each step.

0. **Fix the `Closed` propagation on a restriction** — filed as
   `TODO.md:1171`, "a surface sub-rect keeps `Closed`, so mounting on it is
   wrongly refused". `@ (a..b, c..d)` returns `base` verbatim, so `Closed`
   survives a restriction; it must not, because a proper sub-rect of a closed
   shell HAS a boundary and is exactly the patch an author mounts on. Drop
   `Closed` unconditionally, preserve the rest.

   **This gates step 3.** §D.1's W1 decides "is `∂F` empty?" through `Closed`, so
   until this lands W1 refuses a legitimate sub-rect port and reads as a seating
   bug. Do not confuse it with `TODO.md:145` (`map (faces s)` inheriting `Closed`
   from the parent shell), which is a different bug and is already DONE.

1. **Refuse `place … on S`** (`E-ARG`), steering to the mark form. Two lines, and
   it closes defect 1's silent half. Precedent is ratified.

   **Measured 2026-08-01 — the corpus cannot move.** An AST walk over all 290
   corpus files (zero parse failures) finds **zero** `place` calls and **zero**
   `map` calls carrying an `on` clause. Both this step and step 2 close a hole in
   a form nobody writes, so a corpus diff of zero is the pass condition, not a
   hoped-for outcome.
2. **Refuse `map … on S`** (`E-ARG`), steering to `grid/linear/ring/radial` —
   the same gate shape as step 1. **RATIFIED (Alex, 2026-08-01), replacing this
   step's first draft**, which said "extend `_distributed_mark_type` to `map`".
   That draft was wrong on the mechanism: adding `map` to the head tuple makes
   `map(4) on S of {disc}` TYPE as a distributed mark, but the evaluator can
   never honor it — `_stamp_or_frames` (`evaluator.py:3208`) gates the mark path
   on the four layout heads, `_frames_for` (`:2709`) routes only those four
   through `_chart_frames`, and `map`'s own arm mints N identity frames at the
   origin and never reads `on`. `map` has no chart layout to define: it is the
   per-instance VALUE tier (§F.5, collections D6), and `place` over a `FrameSet`
   is the idiomatic array author. So `map … on S` is refused for solid bodies
   and profiles alike — both are silently host-ignored today, and the corpus
   measurement above (zero `map … on`) proves the gate is neutral.

   **Rust parity debt folds in here.** `sem.rs` has NO counterpart of
   `_distributed_mark_type`'s diagnostics — the "distributed charted mark takes
   `disc`/`quad` profiles" and "already has its own `on <face>`" `E-CAP`s exist
   only in Python; only the single-mark gate (`sem.rs:8272`) is ported. The gap
   is invisible to `sem_parity.rs` because the corpus is clean of the negative
   forms. Port them with this step, with a `sem_cases/` fixture each, and
   replace `sem.rs:7733`'s `check_mount_host` on `map` (it validates a host the
   evaluator never reads) with the refusal.
3. **Read the port in the stamping family (§C), and the `by:` argument that
   selects it (§F.2)** — after step 0. **Steps 3 and 4 are ONE slice (Alex,
   2026-08-01)**, because there is no port to read without `by:`: `seat.rs`'s
   contract states the shipped model — the source frame is "its `by:` port, or
   its own default frame when there is no `by:`" — and §E ratifies
   origin-at-frame as that default. No mechanism designates a shape's default
   seat, and this step must NOT invent one: an implicit sole-anchor default is
   the tempting misreading of §C's "site override" phrasing. Precedent for the
   dual-category word is measured: `at` and `facing` already ship in both.
   Default (no `by:`) unchanged, so the corpus cannot move; measure that it
   does not.

   Fold in **W1** (§D.1) with this step: a port whose selector is a closed surface
   is refused at declaration. It is a checker-tier rule on the `Closed` facet, it
   needs none of the depth law, and it is what stops the small-sphere-on-large-
   sphere case from being silent.
4. *(merged into step 3 — kept so later step numbers stay stable.)*
5. **The depth law (§D)**, tier-1 analytic hosts only — `plane`, `cylinder`,
   `cone`, `sphere` (§F.9). Behind a corpus measurement; it moves geometry, so it
   needs a golden review, not a regold.

   **DONE 2026-08-01, both front ends.** The law is normative in
   `spec/aitna_operational_semantics.md` §5 ("Seat inset") — the three
   applicability conditions, the four-corner rule and its convexity argument, the
   corner-offset construction, and the four closed forms with their arithmetic
   ORDER. `Chart` gains `flat` and `seat` (the tier-1 host descriptor) in both
   `chart.py` and `chart.rs`; `chart.seat_g`/`seat_inset` and `seat::seat_g`/
   `seat_inset` are the law; the reference applies it in `_attach_mat` and in the
   stamping path, and Rust in `seat::attach_mat`.

   **Measured: NOTHING existing moved.** Every corpus shape (429) compiles to a
   byte-identical IR against `77a4483`; no `ir_wire`, `ir_wire_postfreeze` or
   `rigmath` golden changed. The law cannot touch the corpus, because a nonzero
   inset needs a Surface-valued `by:`, which raised an `EvalError` before this
   step, and because the flat-on-flat arm is `g ≡ 0`.

   Both residues are now CLOSED (2026-08-01, later the same day), and their
   `TECH_DEBT.md` entries are retired. The stamping family's `by:` seat and its
   inset ship in `compile.rs` (`harvest_comb_level` reads the `by:` argument,
   `harvest_copy` mates the copy's port onto its layout frame and pushes the
   inset; `chart_stamps` publishes the per-copy host contact the inset reads).
   The Rust port record carries the live `Surface` rather than three
   `#[serde(skip)]` fields — see the §F.0 progress note. §F.1 stays OPEN — the
   law still declines SILENTLY, and no `I-SEAT-APPROX` was invented.

   **Prerequisites — §F.0's three work items, restated here so this list is
   self-contained:** a Surface-valued anchor that emits something, an evaluator
   arm for surface member access across an instance, and an IR field to carry a
   region. The IR field is a wire-format change and takes the golden review.

   **Applicability — the inset needs the host surface `H`, and only some
   consumers know it.** Part B ratifies that a `FrameSet` carries no
   provenance, so `place(seats, by: rim)` has no `H` and always seats at zero
   inset — the port picks WHICH frame of the body lands on the target, and
   nothing more. The inset applies exactly where the consumer names the host:
   the direct `<layout> on S of { solid }` forms, and `attach`/`joint` whose
   target carries a face (`Anchor(Surface)` or a `Surface`). This is a
   consequence of the ratified Parts, stated so it is designed rather than
   discovered.
6. **Close the two check-clean/eval-die holes** (§F.5): `map(<FrameSet>)` and
   `attach X to:<FrameSet>` both type-check today and raise at eval with a good
   steer. Move both refusals to the checker. No design content — the steers exist
   and their text is already written.
7. **The stamping family registers its relation edge** (§F.5, and it closes
   `AUTHORING_ISSUES.md` AF-2). `place`/`grid`/`ring`/`radial`/`linear` … `of {…}`
   pose copies onto a named host and emit no `attach_parent` edge, so `I-LOOSE`
   fires on geometry that is correctly seated. AF-2 notes the resolution machinery
   exists (`relation_resolution._attach_hidden_host_parts:149`). Measure that the
   corpus's `I-LOOSE` fires DROP and that no geometry moves — this changes lint
   output, not shape.
8. **The depth law's tier 2** (§F.9) — a general `revolve` host. **The scheme is
   NORMATIVE and lands in the spec before the code.** Two backends must agree
   bit-for-bit. Ships after step 5 and stands alone.

   **IMPLEMENTED per the revised draft (2026-08-02, overnight mandate); the
   normative constants (N = 64, K = 16, the axial-plane gate) await formal
   ratification.** The whole scheme is normative in
   `spec/aitna_operational_semantics.md` §5.4 ("Seat inset — tier 2 (revolve
   hosts)"), and both front ends implement THAT text: `chart._revolve_seat` /
   `chart::revolve_seat` mint the descriptor, `chart.seat_inset` /
   `seat::seat_inset` route a `("revolve", …)` host through the shared contact,
   window and gate. Fixture `aitna/eval/programs/revolve_seat_probe.aitna`
   (registered in both `ir_wire` sets); unit tests
   `test_eval.test_seat_inset_tier2` and `seat.rs::tier2_*`, which pin the SAME
   numbers by bits.

   **Three departures from the draft, each with its measurement:**

   - **The axial-plane gate is `+x` of the `xz` plane, not "any axial
     half-plane".** Any other orientation needs a float rotation, and no test of
     one is exact. MEASURED over 292 corpus files: all 4 `revolve` shell charts
     pass the gate (every piece coefficient carries `y == 0.0` exactly and every
     exact `x` range stays `≥ 0`), because the cheatsheet already teaches the
     `(radius, 0, height)` idiom. The cost is real for an `arc` profile, which
     the language can only put in the `xz` plane through `rotx(pi/2)` — and
     `cos(pi/2)` is `6.1e-17`, not `0`. That profile declines to §E.
   - **The window is `w_u + w_v`, not the draft's `w_v`.** A rolled seat carries
     `w_u` into the meridian direction, so `w_v` alone can lose a corner's hit.
   - **A smooth bracket SPLITS into `K = 16` sub-brackets before the
     bisection.** The ray sweeps a hyperboloid, and a hyperbola crosses a convex
     meridian TWICE — one sign test over the whole bracket read a pair of roots
     as NONE and dropped two of the vase fixture's four corners, losing 1.5e-4
     of inset. Measured, not reasoned about after the fact.

   **Measured: NOTHING existing moved.** No corpus asset seats a flat face on a
   `revolve` host (0 of the 8 face-seats in 292 files; 4 are `cylinder`, 2
   `sphere`, 2 `plane`), so tier 2 cannot touch the corpus. Zero `ir_wire`,
   `ir_wire_postfreeze` or `rigmath` golden changed; both new goldens are
   additive. `ir_equiv` PASS 372 → 374 (the fixture's two shapes), FAIL 0.

   **The numbers, independently checked.** A one-`Line` meridian seats
   BIT-IDENTICALLY to the tier-1 `cone` (asserted in both suites). An `Arc`
   meridian centred on the axis meets the tier-1 `sphere` closed form to
   `2.2e-16` absolute (`1.9e-14` relative) — the float floor, far inside the
   `2⁻⁶⁴ × window` bound. The fixture's `Cubic` vase reads `0.007405236322069438`
   against `0.007405236322069613` from a brute-force 3-D ray march on the
   revolved surface (`|Δ| = 1.8e-13`), and does not move when the constants are
   raised to `N = 200` / `K = 256`.

   **DRAFT scheme (2026-08-01, REVISED same day, for ratification) — exact
   pieces, fixed-count bisection on smooth pieces.** The first draft (the
   "meridian frustum walk") seated against the chart's sampled polyline, on the
   measured fact that `_revolve_shell` builds from `_meridian_pts` with fixed
   sampling. **Alex redirected (2026-08-01): tessellation resolution is to
   become a CONFIGURABLE render parameter** (previews vs final, per-backend
   styles), so the denotation must not read sample counts — a seat that binds
   to the polyline would move under a render-quality knob. The scheme therefore
   binds to the EXACT profile, piece by piece:

   - A profile is a sequence of exact PIECES as authored: line segments
     (polyline, rect edges), circle arcs, catmull cubics. NOT the sampled
     polyline.
   - A LINEAR piece revolves to a cone frustum — §5's exact closed form,
     verbatim. No iteration.
   - A SMOOTH piece (cubic, arc) revolves to a surface whose ray intersection
     has no stable closed form (the §F.9 torus argument). It takes the
     originally sketched **fixed-count bisection**, now precisely scoped: the
     bracket is the piece's parameter window (monotone by the gate below, so
     it contains exactly one root); the iterate is
     `v_mid = (v_lo + v_hi) * 0.5`, **N = 64 iterations exactly**, no early
     exit, no epsilon; the residual is evaluated in a spec-fixed arithmetic
     order (to be written with the piece formulas in the spec section). Error
     bound: the window width × 2⁻⁶⁴ — statable, resolution-independent, and a
     pure function of the source (§F.9's ratified distinction).
   - Piece dispatch, the window, candidate validity, smallest-`t` selection and
     the tie rule are shared across piece kinds (below).

   Note the DEPENDENCY this creates: `Chart.seat`'s tier-2 descriptor must
   carry the exact pieces, not `_meridian_pts` samples — and the resolution
   survey (see the "resolution-invariant denotation" thread this redirect
   spawned) decides how much of the surrounding chart machinery (`E_v`, `@ t`,
   spacing) moves to exact curves with it. Step 8's spec should land on that
   foundation, or at minimum bind only to pieces and stay silent on extents.

   The law, per boundary corner `p` of the seating rectangle `F` (the §5
   corner-offset construction, reused verbatim):

   - **Descriptor.** `Chart.seat` gains `("revolve", pieces, σ)` where `pieces`
     is the profile's EXACT piece list in the host's axis frame — per piece its
     kind (line / arc / cubic) and exact coefficients — and `σ` is the §5
     facing sign. `seat_scaled` scales coefficients by the same `s`. A
     restriction re-windows the piece list by exact parameter, never by sampled
     arc length.
   - **The window.** `F`'s meridian span at the contact ± `w_v`, in the exact
     piece parameterisation. The pieces whose spans intersect the window are
     the candidate set.
   - **The gate — convex-monotone window, checked on exact derivatives.**
     Radius monotone: `dr` one-signed per linear piece; a cubic's `r'(v)` is a
     quadratic — sign-constancy over the window is closed-form checkable; an
     arc by quadrant. Convex: successive piece directions turn one way, and
     each smooth piece turns one way internally (`r''` sign, closed form).
     Monotone alone does not keep `g` convex over `F` (a kink or inflection
     under an edge can beat all four corners); convex-monotone does, so the §5
     four-corner rule stays EXACT with no new evaluation sites. A window that
     fails the gate falls back to §E, silently (§F.1 stays open and this step
     still does not answer it). A torus meridian windowed to a quarter-arc is
     convex-monotone, so the §F.9 torus route survives.
   - **The candidates.** A LINEAR piece is §5's cone (`r0`, `dr`, `h`; its
     `dr = 0` and `a == 0` arms included; a radial `h = 0` piece is a flat
     annulus — the plane arm plus a radial containment test). A SMOOTH piece is
     the fixed-count bisection above. A candidate is VALID when its hit lies in
     the piece's span. **The read is the valid candidate with the smallest ray
     `t`; a tie (a hit on a shared piece boundary) resolves to the lower piece
     index.** Smallest-`t` is order-independent, so iteration order is not
     normative — only the candidate set, the validity test, the bisection
     constants, and the tie rule are.
   - Corners, `max(0, max g)`, W2 (a corner whose every candidate misses is
     dropped; all four miss → §E) — all §5, unchanged.

   Open riders for the same ratification: (a) §F.1 — tier 2 shrinks the
   declined set; decide the lint with it. (b) The swept-tube chart
   (`_sweep_tube_chart`) can mint the same descriptor from its section
   polyline later; this step scopes to `revolve` shells.
