# Smooth loft through N sections, and regions of a surface as parts

**Status:** RATIFIED 2026-12-28 (Alex): the direction, the spelling
`loft([a, b, c])`, L1 to L7 as recommended in §9, and P1 (§7.1). L6 is a procedure (measure,
then choose), so its outcome was open; it is now ruled (DECISIONS, "The front of a
`loft` sheet is profile × ruling"). Step 1 is built (#66). Step 3, `loft([…])`, is BUILT
(#74), and its sections and alignment on `feat/loft-sections`; §11 records what they found. Steps 2, 4, 6 and 7 are open.
**Spawned by:** the NIGHT RUNNER showcase (PR #54). Its body panels are rows of
flat strips, because no construct denotes a surface that curves in two
directions.
**Depends on:** the shared split rule for non-planar quads (in progress), then
the smooth-normals PR and the resolution-settings PR (both approved, not built).

## 1. The gap

| Construct | What it denotes | Why it cannot denote a hood |
|---|---|---|
| `extrude` | one profile, translated | it curves in one direction only |
| `sweep` | one profile along a rail | the profile does not change |
| `loft(a, b)` | the ruled surface between two profiles | two sections, and a straight line between them |

An author chains lofts instead: `map(count: n) of { i -> loft(ring(i), ring(i + 1)) }`.
Each loft is ruled, so the result IS a row of flat strips. The author wrote the
count `n`, and an authored count is denotation (the resolution-invariant plan,
the rider on §A.1). No resolution setting may refine it, and a normal from the
denotation is correctly faceted.

## 2. What exists today (surveyed 2026-12-28)

| Piece | State |
|---|---|
| `skin([p0, p1, …])` | The operational semantics says that it "lofts a section per rung" and nothing more. The checker returns a bare `Surface`. `realize.py::_bm_skin` joins consecutive sections with straight walls. The Rust realizer emits NO part and no error. `smooth: true` passes the check and has no effect. No corpus file uses the head, and the cheatsheet does not name it. |
| `S @ (a..b, c..d)` | Typed as a restriction of `S` (`G.SubSurf`), and charts read it. As geometry it fails: `win \|> thicken(0.02)` is `unsupported: Geo::SubSurf` in Rust, and the reference builds zero parts with no message. Tested on a cylinder wall, a sweep ribbon and a loft sheet. |
| Exact curves | `Line`, `Arc`, `QuadBez` and `Cubic` pieces are in the value layer and on the wire. `catmull` lowers to one exact `Cubic` per span (`pathmath.catmull_pieces`). |
| NURBS | Ruled out on purpose (resolution-invariant plan, §F). This design adds no knots and no weights. |
| Collections | `loft`, `skin` and `hull` are the "aggregate-N" family (collections plan). No new arity mechanism is necessary. |
| Surface fields | The 2026-11-04 plans (`displace`, `correct`, UNRATIFIED) evaluate fields over a stable chart `(u, v)`. A smooth loft supplies one. |

I found no plan for a surface through N sections, for a curve on a surface, or
for continuity between two surfaces.

### 2.1 Defects that this survey found

These are defects against the present spec. They do not wait for a ruling here.

- **D-a. A loft of two open paths closes them.** Spec: "open chains → a sheet".
  Both realizers join the last point to the first (`bm_loft`, `_bm_loft`). PR #54
  files it as AF-32.
- **D-b. A loft of two 2-point paths becomes a small box.** `bm_loft` returns
  `bm_box([-0.025, …])` when a profile has fewer than 3 points. There is no error.
- **D-c. The front of a loft disagrees with the spec.** The spec sets
  `front = ruling × profile`. The chart (`_loft_ribbon`) returns
  `profile × ruling`, the opposite side. Measured: with the profile along `+X` and
  the ruling along `+Y`, the spec front is `−Z`, and a cone mounted on the sheet
  points to `+Z`.
- **D-d. The mesh and the chart pair the profiles by different rules.** The
  mesh joins vertices by index. The chart joins points by fraction of arc length.
  A mark on a loft with unequal profiles can therefore leave the surface. Read
  from the source, not measured.
- **D-e. A third section is dropped with no message.** `loft(a, b, c)` passes the
  check and builds the loft of `a` and `b` only. `loft([a, b, c])` passes the check
  and fails in the realizer. `smooth: true` and `ruled: true` pass and do nothing.

## 3. The denotation

Let `C_0 … C_{n−1}` be the sections, with `n ≥ 2`. Each `C_i : [0, 1] → ℝ³` is
the exact `Path` of section `i`, or the outline of a filled `Surface`. Let `v` be
the shared section parameter (§3.2), and let `u ∈ [0, 1]` run across the
sections in list order.

**For n = 2** the surface is the present ruled loft:
`S(u, v) = (1 − u)·C_0(v) + u·C_1(v)`. So `loft([a, b])` equals `loft(a, b)`.

**For n ≥ 3** put `x = u·(n − 1)`, `i = min(⌊x⌋, n − 2)` and `t = x − i`. Then

    S(u, v) = Σ_{k = −1..2} b_k(t) · C_{i+k}(v)

`b_k` are the four uniform Catmull-Rom weights of `pathmath.catmull_rom`, with
the same doubled end sections (`C_{−1} = C_0`, `C_n = C_{n−1}`). In words: at
each fixed `v`, the points of the sections are the control points of a
`catmull`. An author who knows `catmull` knows this surface.

Properties that follow:

1. **It passes through every section.** `S(i/(n−1), v) = C_i(v)`.
2. **It is C¹ in `u`** for `n ≥ 3`. The sections decide the smoothness in `v`.
3. **It is a finite closed form,** after the split of §3.2. If the sections are cubic, each span is a
   bicubic patch. If a section holds an `Arc`, the span is still a finite sum of
   the exact piece formulas. No sample count enters.
4. **It is affine-invariant for matched sections,** because `Σ b_k = 1`. A transform
   of the surface equals the loft of the transformed sections. For unmatched
   sections this holds for rigid motions and uniform scale only, because a
   non-uniform scale changes the arc-length fractions of the split.
5. **The normal is exact:** the partial derivatives are closed forms.

The case `n = 2` is separate on purpose. A Catmull-Rom curve through two points
with doubled ends covers the same straight line, but at a different speed. The
one formula would move every mark on every present loft.

### 3.1 Sort and caps

The rule of `loft(a, b)` extends to all sections:

- all sections are filled `Surface` regions → a capped `Solid`;
- at least one section is a `Path`, and all are closed → a tube `Surface`;
- all sections are open `Path`s → a `Surface` sheet;
- open and closed sections in one list → `E-CAP`.

A list with fewer than 2 sections is `E-ARG`.

### 3.2 Which points correspond

The surface depends on how `v` on one section matches `v` on the next.

- **Matched sections** have the same number of pieces. Piece `j` maps to piece
  `j`, each by its own parameter. This keeps corners on corners, and it keeps a
  cubic section a cubic.
- **Unmatched sections** become matched ones (P1). The compiler splits each section
  at the arc-length fractions of the other sections' joints. All sections then
  have equal piece counts, and the rule above applies.

The mesh, the chart and the normal must read ONE function for this. That closes
D-d.

### 3.3 The chart

`u` and `v` of §3 are the chart coordinates, in an order that keeps `@ (u, v)` on
present two-section lofts. The loft stays non-metric (`spread:` is legal, `gap:`
is `E-CAP`), because the surface is warped in general. The front side follows the
ruling on D-c.

### 3.4 The default, and the name of the other choice

Smooth is the convention in the code-CAD libraries. Checked in their sources on
2026-12-28:

| Library | Default for 3 or more sections | Straight joins |
|---|---|---|
| Open CASCADE `BRepOffsetAPI_ThruSections` | smoothed, `ruled = false` | `ruled = true` |
| CadQuery `Workplane.loft` | smoothed, `ruled=False` | `ruled=True` |
| build123d `loft` | smoothed, `ruled=False` | `ruled=True` |
| BOSL2 (OpenSCAD) `skin` | STRAIGHT | the only choice between the given profiles |

So `loft([a, b, c], ruled: true)` joins consecutive sections with ruled surfaces.
It is ONE surface or ONE solid. A chain of separate lofts of filled sections has a
pair of coincident caps inside the body at each shared section, so the chain is not an equal substitute.
`ruled:` on two sections is legal and changes nothing.

An unknown named argument (`smooth: true`) and a third positional section
(`loft(a, b, c)`) must be `E-ARG`, and the message must show the list form.

## 4. Regions as parts

`S @ (a..b, c..d)` already denotes the restriction of `S`. Two changes make it
useful for panels:

1. **Both realizers build it.** They sample the parent surface on the window. The
   region has a boundary of its own, so it is an open sheet.
2. **`thicken` accepts it.** The wall grows along the exact normal of the parent.

Two panels cut from one surface then agree in position and in normal along their
shared line, because both read the same `S`. This gives the smooth join between
panels without a continuity constraint.

A region that no realizer can build must be a refusal with a message. A silent
empty part is a defect.

## 5. Worked example: a hood

`loft([…])` and a region as a solid part are not built yet. The other constructs exist.

```aitna
hood_demo = shape {
  param crown: distance in 0..0.12 = 0.06

  fn rib(x: Scalar, half: Scalar, z: Scalar, rise: Scalar): Path =
    catmull([(x, -half, z), (x, -half * 0.5, z + rise * 0.8), (x, 0, z + rise), (x, half * 0.5, z + rise * 0.8), (x, half, z)])

  surface body = loft([
    rib(0,   0.62, 0.52, crown * 0.3),
    rib(0.3, 0.74, 0.66, crown),
    rib(0.8, 0.80, 0.74, crown),
    rib(1.3, 0.78, 0.82, crown * 0.6)])

  part hood    = body @ (0.05..0.95, 0.20..0.80) |> thicken(0.012)
  part wing_l  = body @ (0.05..0.95, 0.00..0.19) |> thicken(0.012)
  part wing_r  = body @ (0.05..0.95, 0.81..1.00) |> thicken(0.012)
}
```

The gap between `0.19` and `0.20` is the shut line. The author writes no strip
count.

## 6. How many sections does a real body need?

Measured on the car of PR #54. Its upper body is one function, `top_pt(u, s)`,
4.38 m long. I sampled it on a 97 × 49 grid, took `k` equally spaced sections
as the input, and measured the distance from the rebuilt surface to the original.
The hood is the front third of that length.

| sections | hood, smooth | hood, straight | whole, smooth | whole, straight |
|---|---|---|---|---|
| 5 | 5.88 mm | 13.33 mm | 84.70 mm | 99.58 mm |
| 9 | 1.51 mm | 3.33 mm | 15.21 mm | 27.82 mm |
| 17 | 0.37 mm | 0.85 mm | 3.32 mm | 7.36 mm |

Each value is the maximum distance along the local normal. Two conclusions:

- **Nine sections hold the hood within 1.5 mm,** and the surface between them is
  smooth at any resolution.
- **On the hood the smooth loft is about 2.2 times closer than the straight one,** no more.
  The larger gain is the continuous normal and a mesh that can refine.

An author designs with sections, and does not fit them to a formula. The table
says how far a small number of sections can go, not what an author must write.

## 7. What this plan does not do

- **A surface from a formula,** `surface { u, v -> point }`. The car's helper
  functions are this. It is more general, but its derivatives, extent and
  validity need their own design. The section loft comes first.
- **A curve on a surface** (a shut line, a trim rail). It needs a spelling and a
  chart-space `Path`. Regions with straight chart edges cover the first panels.
- **A region with a curved outline,** for the same reason.
- **Continuity between two different surfaces** (tangent or curvature match).
- **Guide rails, and tangents given at the end sections.**
- **A crease at one section only.** `ruled: true` creases every section. Two lofts
  that share a section give one crease today.

### 7.1 The shader targets

The architectural north star (`agent-plans/aitna-architectural-north-star.md`, on
the unmerged branch of PR #47) wants geometry that a GPU program evaluates, beside
standard export. No such backend exists, and this plan does not build one. This is
the check that the denotation does not block it.

| Part of the design | On a GPU |
|---|---|
| Matched sections | Direct. A span is a weighted sum of four curve pieces. The control points can be buffer data, so a change of a parameter needs no new shader. |
| Normal | Direct: the cross product of two closed-form derivatives. |
| Region | Direct: a smaller `(u, v)` window. |
| `thicken` of a region | Direct for the two faces: `S + t·n̂`. The rim is a strip along the window edge. |
| `ruled: true` | Direct: the linear blend of two sections. |
| Unmatched sections | Direct after the split of §3.2. The program never inverts an arc length. |
| Boolean, `bevel` or `weld` on a loft solid | NOT direct. A bicubic patch has no simple exact distance function. These use a mesh, or an approximate field with a stated error. |

The natural route is a vertex or compute shader that evaluates a `(u, v)` grid,
with a density chosen for the view. WebGL 2 and WebGPU have no tessellation stage,
so the program supplies the grid. A ray march is a poor fit for this surface.

**Ruling P1 (Alex, 2026-12-28): the compiler splits unmatched sections.** Pairing
every point by arc length would need a numeric table in every backend, because the
inverse of arc length has no closed form for a cubic. The split keeps L4 at the
joints, and pieces then pair by their own parameter. Points between joints move a
little against pure arc-length pairing. The split points are numbers that the
evaluator computes once, so the two evaluators must share one algorithm.

## 8. Work breakdown

Each step has its own test, and each ships in both realizers.

1. **The defects D-a to D-e,** with goldens reviewed. They need no new syntax,
   except that D-c needs ruling L6.
2. **Regions as geometry** (§4), on the surfaces that exist. No new syntax.
3. **`loft([…])`**: grammar and checker, both evaluators, both realizers, the
   chart, the wire. An old reader cannot draw the node, so by the present
   versioning rule this is a MAJOR version of the IR.
4. **Retire `skin`** (L2).
5. **Normals and resolution.** The smooth-normals work reads the exact normal of
   §3. The resolution settings choose the mesh steps in `u` and `v` from the
   maximum deviation. If step 3 lands first, it uses the canonical count of
   `catmull`, 10 steps per span.
6. **Docs and an eval round:** cold authors write a boat hull, a helmet, a chair
   shell and a hood from the cheatsheet alone. The round records whether they expect
   the curve, and whether they find `ruled:`.
7. **Rebuild the car's body** on one or a few lofts, and compare its renders, its
   size and its evaluation time with the strips. BUILT on `feat/night-runner-smooth`; AF-80 to AF-82
   hold what it found.

**Acceptance for step 3.** `loft([a, b])` gives the mesh of `loft(a, b)`. The
surface passes through each section. The two realizers agree within the
`mesh_equiv` tolerances. Two resolutions denote one IR hash. A lathe-like stack
of circles converges to its exact surface as the mesh refines.

## 9. Rulings (all taken 2026-12-28, as recommended)

| # | Question | Ruling |
|---|---|---|
| **L1** | Is `loft([a, b, c])` smooth by default, with `ruled: true` for straight joins? | YES to both (§3.4). It is the CAD convention, and `ruled` is the name that the CAD libraries use. |
| **L2** | Retire `skin`? | YES, with an error that names `loft([…])`. No corpus file uses it, and glTF uses "skin" for bone deformation. |
| **L3** | Spacing in `u`: uniform, or by the distance between the sections? | UNIFORM, as `catmull` does. Sections with very unequal spacing can overshoot. The docs say to space them evenly. |
| **L4** | Correspondence: the rule of §3.2? | YES. Equal piece counts pair piece by piece. Other sections are split first, at arc-length fractions (P1). |
| **L5** | May the list be computed, not only literal? | YES. A procedural body needs `loft(map(…))`. The value-returning `map` plan (2026-08-16) owns the mechanism. Step 3 accepts a literal list and does not wait for it. |
| **L6** | D-c: which side is the front of a loft? | Measure first which corpus files each choice moves. Then keep the spec if nothing visible moves, else amend the spec to the built side. |
| **L7** | A surface that crosses itself? | Report it as a build advisory in step 3. `sweep` refuses the same case, so a refusal is the target once a reliable test exists. |

## 10. How this file retires

Each ruling goes to `DECISIONS.md`, and the denotation of §3 and §4 goes to the
operational semantics. The parts of §7 that stay parked go to `DEFERRED.md` with
their trigger. The file moves to `completed/` when step 7 ships.

## 11. What step 3 found

- **Closed sections with different starts. RULED 2026-12-28 (Alex):** they line up
  automatically, if that does not change the model too much. BUILT: a whole circle always
  takes the closed form `atan2(B, A)` of its first Fourier coefficients. Sections with
  corners that already agree stay. Otherwise they take the joint and the direction of least
  misfit `∫|P − Q|²` (op-sem §3.4, "Closed sections line
  up"; DECISIONS). The question was: §3.2 pairs piece `j` with
  piece `j`, and the two-section rule of op-sem §3.4 lets the realizer turn the second
  ring. They disagree for `loft([quad(…), disc(…), quad(…)])`: the start points are 135°
  apart. Step 3 refuses such a pair (`E-CAP`), and the message tells the author to turn
  one profile. Options: keep the refusal; or let the evaluator turn a section, by a rule
  that does not depend on a sample count and does not jump when a parameter moves.
- **More regions as sections. RULED 2026-12-28 (Alex):** rounded rectangles and arbitrary
  polygons are sections. BUILT: `round(r)` of a region has an exact outline of lines and
  arcs, and a `polygon` can be concave and go in either direction. A region with a hole
  and a boolean of regions stay `E-CAP`. The question was: an `annulus`, a boolean of regions and a
  `quad(…) |> round(r)` have no exact outline in the evaluator. A rounded rectangle is a
  likely section of a body. It needs a 2-D fillet of an outline as exact pieces.
- **No grammar change.** A list and a named argument parse today.
- **The wire** is IR 7.0, with a new node `LoftN` that carries the matched curves.
- **The chart point is on the exact surface**, so it can stand off the canonical mesh by
  the chord error, as on a cylinder. The two-section chart stays on the mesh.
