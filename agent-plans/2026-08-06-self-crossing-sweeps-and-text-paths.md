# Plan: Self-crossing sweeps, and what text paths need instead

**Date:** 2026-08-06
**Status:** SURVEYED; §10 (the covered-region architecture) is the DIRECTION
shaped with Alex 2026-08-06 evening and supersedes §7. Its row "global
overlap" (§10.4) is BUILT (2027-01-01, `DECISIONS.md` "A `sweep` denotes the
region that its profile covers"), without a lint. Spellings and lint
codes are unratified. Nothing else here is a decision. The survey answers
one question — does the sweep refusal (`DECISIONS.md`, "A `sweep` that folds
through itself is REFUSED, not healed", 2026-08-06) block the text feature the
repo already designed — and it measures the answer instead of assuming it.

**Scope:** Text paths are coming: glyph outlines composed into TEXTURE and into
GEOMETRY. A glyph outline turns tightly everywhere. If the refusal fires on every
ampersand, it is not shippable. This file measures which text routes touch the
refusal, states what each alternative denotation costs, and recommends one.

**How this file retires:** §7's chosen option moves to `DECISIONS.md` when
ratified. The options it does not choose move to `DEFERRED.md` with their
triggers. §2's two measured laws move to `RESEARCH.md` — they are true today and
a debugger will meet them whether or not text ever lands. Delete the file when it
is empty.

**Reads:** `DECISIONS.md` (the refusal), `DEFERRED.md` ("The swept VOLUME … parked
behind a robust convex hull"; "Path offset — deferred"; "`text` surface markings —
BLOCKED on a font backend"), `agent-plans/completed/2026-07-09-charted-elements-and-markings.md`
(the design of record for text), `agent-plans/2026-07-26-path-layout-and-frieze.md`
§F (marks as heightmaps), `agent-plans/2026-08-01-resolution-invariant-denotation.md`
(§C ratified — resolution is a realizer knob).

---

## 1. The refusal, and what it actually tests

`rust/aitna-core/src/realize.rs:1005` (`check_walls`) calls
`rust/aitna-core/src/csg.rs:337` (`self_crosses`). The Blender twin is
`aitna/bpy/realize.py:588` (`_check_walls`) over `_tri_crosses` at `:527`. The
predicate is exact and carries no tolerance.

Two gates decide whether the test runs at all
(`rust/aitna-core/src/realize.rs:1070`):

```rust
if check && !caps.is_empty() {
    check_walls(&m, &pts)?;
}
```

* `caps` is non-empty only when the PROFILE is a filled region
  (`profile_section`, `realize.rs:864`). A `Path` profile mints no caps, so an
  open ribbon is never tested.
* `check` is false for an `Edges` rail (`realize.rs:1813`) and true for a `Path`
  rail (`realize.rs:1828`).

So the refusal reaches exactly one construct: **a filled profile swept along a
`Path` rail**. `extrude`, `revolve`, `loft`, `bridge`, `shell` and `offset` have
no self-crossing test at any point — `check_walls` and `self_crosses` have two
call sites in the whole crate, both in `bm_sweep`.

That last fact decides most of this survey, so it is worth stating plainly: **the
planned geometry route for text does not go through `sweep`.**

---

## 2. Two measured laws

Both come from a stdlib-Python port of `rail_tangents`, `section_frames`,
`bm_sweep`'s wall construction and `csg.rs::self_intersects` (including the
`share_vertex` skip), driven against a 48-gon disc profile — `CYL_SEG`, the
count `bm_prim`'s `disc` arm uses. The probe scripts are kept out of the repo;
the numbers below are what they print.

### 2.1 On a SMOOTH rail the refusal is the true law, and it is resolution-invariant

A quarter arc of radius R, swept with a disc of radius r. Largest r that still
builds, by sample count:

| samples | 6 | 12 | 24 | 48 | 96 |
|---|---|---|---|---|---|
| r/R | 0.9999 | 0.9999 | 0.9999 | 0.9999 | 0.9999 |

The discrete predicate reproduces the continuum law `r < R` to four figures and
does not move with sampling. On a smooth rail the refusal is correct, sharp, and
invariant. Nothing in this survey argues against it.

### 2.2 On a CORNER the refusal is a SAMPLING ARTEFACT

A rail of two straight segments of length L meeting at an included angle θ. The
largest disc radius that still builds:

| θ | 170° | 150° | 120° | 90° | 60° | 45° | 30° | 20° | 10° |
|---|---|---|---|---|---|---|---|---|---|
| largest r (L = 1) | 1.000 | 1.000 | 1.000 | 1.000 | 0.577 | 0.414 | 0.268 | 0.176 | 0.087 |

For θ ≤ 60° the measured bound is `r = L·tan(θ/2)` to four figures — the miter
length. Above it, the bound is the segment length itself. Subdividing the same
45° corner confirms the L in that formula is the SAMPLING STEP, not a property of
the shape:

| subdivision k | 1 | 2 | 4 | 8 | 16 |
|---|---|---|---|---|---|
| segment length | 1.000 | 0.500 | 0.250 | 0.125 | 0.0625 |
| largest r | 0.4142 | 0.2071 | 0.1035 | 0.0518 | 0.0259 |

`r_max` halves every time the step halves. The continuum limit is `r_max = 0`:
**at a G¹ discontinuity a swept tube of ANY positive radius folds through
itself.** The corner has zero turn radius, and `r < R` with `R = 0` admits
nothing. Today's permissiveness at a corner is the sampling step standing in for
a turn radius that is not there.

Two consequences.

* **The refusal is not resolution-invariant on a corner.** §C of the
  resolution-invariant plan is RATIFIED: resolution is a realizer knob. A knob
  must not change ACCEPTANCE. Today a polyline corner is a `Line` piece and
  `Line` stays at its canonical 1 step (`curve.rs::canonical_steps`), so
  `--tess-scale` cannot reach it and the hazard is latent, not live. It becomes
  live the moment any construct subdivides a rail — an adaptive sampler, a
  corner-rounding pass, or a `Cubic` rail whose samples straddle a near-cusp.
* **A fold at a corner is real, not an artefact of the mesher.** There is no
  self-intersection-free lofted skin to find. Any answer that keeps the tube
  denotation must therefore change the DENOTATION, not the tolerance. This is
  the fact that rules out a tolerance-based heal (§7c) on principle rather than
  on taste.

### 2.3 Real glyph outlines, measured

The probe reads TrueType `glyf` contours directly, converts them to the piece
list a text feature would mint (`Line` for a straight run, `QuadBez` for a
quadratic segment), samples them by the CANONICAL law of spec §3.7.1
(`QUADBEZ_SEG = 8`, `Line = 1`), scales to em = 1.0, and sweeps a disc along
each contour. Font: `Lato-Regular` (upem 2000). "REFUSE" means `self_crosses`
returns true for at least one contour of the glyph.

| glyph | contours | rail pts | min turn radius / em | w=0.02 | w=0.04 | w=0.06 | w=0.08 | w=0.10 |
|---|---|---|---|---|---|---|---|---|
| O | 2 | 258 | 0.2142 | ok | ok | ok | ok | ok |
| o | 2 | 210 | 0.1143 | ok | ok | ok | ok | ok |
| A | 2 | 69 | 0.0065 | REFUSE | REFUSE | REFUSE | REFUSE | REFUSE |
| a | 2 | 328 | 0.0173 | REFUSE | REFUSE | REFUSE | REFUSE | REFUSE |
| e | 2 | 269 | 0.0128 | REFUSE | REFUSE | REFUSE | REFUSE | REFUSE |
| S | 1 | 403 | 0.0181 | ok | REFUSE | REFUSE | REFUSE | REFUSE |
| s | 1 | 379 | 0.0182 | ok | REFUSE | REFUSE | REFUSE | REFUSE |
| 8 | 3 | 451 | 0.0086 | REFUSE | REFUSE | REFUSE | REFUSE | REFUSE |
| & | 2 | 401 | 0.0070 | REFUSE | REFUSE | REFUSE | REFUSE | REFUSE |
| B | 3 | 220 | 0.0127 | REFUSE | REFUSE | REFUSE | REFUSE | REFUSE |
| R | 2 | 157 | 0.0055 | REFUSE | REFUSE | REFUSE | REFUSE | REFUSE |
| l | 1 | 5 | 0.3709 | ok | ok | ok | ok | REFUSE |
| i | 2 | 134 | 0.0550 | ok | ok | ok | ok | REFUSE |

A stroke weight of 0.02 em is a hairline — thinner than any text face's own
stems. It already refuses on A, a, e, 8, &, B and R. The prediction in the brief
holds and is now measured: **sweeping a tube along a glyph outline is refused for
most of the alphabet at every usable width.** The cause is §2.2, not curvature:
`O` and `o` have no corners and survive every width tested, while `A` and `R`
refuse at a hairline because a serif junction and an apex are true corners.

`l` is the clean illustration of the miter bound. It is a plain rectangle. It
builds at w = 0.08 and refuses at w = 0.10, because the stem is narrower than the
tube and the miter overshoots the opposite side.

---

## 3. What the text feature actually is, and which route each use takes

The design of record is `agent-plans/completed/2026-07-09-charted-elements-and-markings.md`
§5, whose §0.4 correction is explicit: **`text` has ONE fixed output sort,
`Texture`; geometry is the explicit sort-raiser `outline(text …)`.** Four routes
come out of it. Only one touches `sweep`.

**Route T — text as appearance (the 90% case).** `finish nameplate with:(text
"REACTOR-7" font:stencil size:0.4)`. The font self-renders to a (u,v)→colour
sampler; the mark's footprint alpha-masks it onto the host chart. No path, no
sweep, no boolean. **Untouched by the refusal.**

**Route F — filled glyph geometry.** `emboss (outline (text "12")) on cap
depth:0.02`. `outline` auto-fills for an outline font, so the glyph becomes a
filled planar region, then `extrude`/`emboss` raises it. `extrude` dispatches to
`solidify::solidify` (`realize.rs:1905`) and has NO self-crossing test.
**Untouched by the refusal.** It has its own two problems, neither of which this
plan's options fix, and both of which must be named so they are not mistaken for
this one:

* *Multi-contour fill with holes.* `realize.rs::triangulate` (`:333`) takes ONE
  loop, has no hole support and no multi-loop support; `ear_clip` (`:363`) falls
  through to a fan when it cannot clip. An `O` cannot be filled by it. The
  kernel's own `polygon::triangulate` (already reached through
  `csg.rs::planar_boolean_in`) does take multiple loops, and the Blender
  reference has `tessellate_polygon`. The two disagree on rule: the markings plan
  §3 records that Blender is EVEN-ODD/containment while TrueType and CFF both
  need NONZERO WINDING, and that the two "diverge exactly on overlapping /
  self-overlapping contours".
* *Overlapping contours.* A script or CFF face whose contours overlap extrudes to
  a solid that self-intersects, and `csg.rs::check_operand` refuses it as a
  boolean operand. The fix is a nonzero-winding 2-D union of the contours BEFORE
  the extrude — the same 2-D machinery §5 needs.

**Route S — stroked glyph geometry.** `engrave (outline (text "N") stroke:0.008)
on plate depth:0.004`, for a stroke/CNC font, and the general `stroke width:w`
op the markings plan §3 proposes to make "first-class and symmetric with `fill`".
That plan says it "desugars to a sweep under the hood". **This is the ONE route
the refusal blocks, and §2.3 measures that it blocks it comprehensively.**

**Route B — a bead or wire following a letter's outline.** Neon lettering, a
raised rim around a sign's characters, a wire-formed word. This is literally the
probe in §2.3, and it is refused for most of the alphabet.

The collision is therefore narrow and exact: **`sweep` is the wrong lowering for
`stroke`, and Routes S and B are the only text uses that reach it.** The 90%
appearance case and the filled-glyph geometry case never touch the refusal.

---

## 4. The swept VOLUME (the parked option), analysed honestly

`DEFERRED.md`, "The swept VOLUME of a self-crossing sweep", proposes the union
of the per-segment slabs, each slab being the convex hull of two consecutive
section rings, and parks it behind a robust convex hull.

### 4.1 The slabs are NOT the lofted solid, and the hull is not free of meaning

The Minkowski sum of a straight segment with a convex body is exactly the convex
hull of the body's two end translates. So where the section is convex and does
NOT rotate between two rail samples, hull = true swept volume, exactly.

Where the frame DOES rotate between samples — which is everywhere on a bend, and
a bend is the only place this construction is needed — the hull is a strict
OVER-approximation. The true swept volume of a rotating section is not a hull of
its endpoints. And where the profile is non-convex (an L-section, the `guard_rail`
W-beam, an `annulus`), the hull is wrong by the profile's own concavity, which is
not small.

So `Geo::Hull` of two rings is not "the slab"; it is one particular
over-approximation of it.

### 4.2 The construction is NOT resolution-invariant

The union of per-segment hulls shrinks monotonically as the rail is refined, and
converges to the true swept volume from above. Its volume is therefore a function
of the sample count. §C of `agent-plans/2026-08-01-resolution-invariant-denotation.md`
is RATIFIED: a Path value carries exact pieces and resolution is a realizer knob.
A denotation whose VOLUME moves with `--tess-scale` contradicts that directly.
This objection did not exist when the DEFERRED entry was written on the same day;
it is the strongest argument against option (b) and it is not about cost.

### 4.3 The cost, corrected

The DEFERRED entry says "neither backend has a robust hull the kernel can
consume". That is true of the PORT but overstates the arithmetic problem:
`manifold-rust` already ships `Manifold::hull` / `convex_hull` / `hull_manifolds`
over its own `quickhull`, and `csg.rs` already imports from that crate. A Rust
`Geo::Hull` is an enum variant, a `geo_kind` arm, `select.rs` arms and a short
dispatch arm that collects `m.pos` from the realized children. The Blender
reference already has `Geo.Hull` (`aitna/bpy/geo.py:400`) backed by
`bmesh.ops.convex_hull` (`aitna/bpy/realize.py:991`).

The real cost is PARITY, and the DEFERRED entry names it correctly: two different
hull implementations must agree to the ε mesh-gate's 1e-4 relative volume on
degenerate input — coplanar ring vertices, near-duplicate points after
quantization — and Blender's boolean must fold the identical slabs. That is the
same class of problem that killed the voxel heal.

### 4.4 Is the outer envelope the RIGHT denotation for a text stroke?

No. Font rendering does not stroke by taking an outer envelope of a tube. It
takes the nonzero-winding fill of the offset region: the pen's disc swept along
the centreline, unioned, with a declared join rule (miter with a limit, round, or
bevel) and a declared cap rule. The result is a 2-D REGION, and the region's
boundary is what gets filled or extruded. The outer envelope of a 3-D tube agrees
with that region only where the path is planar and the join happens to be round —
which is to say, the swept volume is a strictly worse-specified version of a
thing 2-D already specifies exactly.

---

## 5. The 2-D route

Text lives in a plane. `DEFERRED.md`, "Path offset — deferred", already states
the general obstruction and its exact shape: "a 3-D space curve has no canonical
offset normal." A PLANAR path does have one. The plane supplies it.

### 5.1 The denotation

For a planar `Path` p with normal n̂ and a width w:

> `stroke(p, w)` denotes the Minkowski sum `p ⊕ D(w/2)` — the set of points
> within distance w/2 of the curve, in p's plane — taken as a nonzero-winding
> filled region. `fill(p)` denotes the nonzero-winding fill of p itself.

Bind the symbols: `p` is the exact piece list a `Geo::Path` carries after phase
D2 of the resolution-invariant plan (`geo.rs::Piece`, kinds `Line`/`Arc`/
`QuadBez`/`Cubic`); `D(r)` is the closed disc of radius r in the plane whose
normal is the one `section_frames` would seed from; the fill rule is nonzero
because TrueType and CFF/Type1 both are (markings plan §3).

This is exact, it is resolution-invariant by construction — the set does not
mention a sample count — and it is what a font means by a stroke. It has a
declared join and cap vocabulary because the Minkowski definition FORCES round
joins and round caps, and `join:`/`cap:` become explicit deviations from the
definition rather than mesher choices.

### 5.2 Why the pieces make this nearly closed-form

The offset of a `Line` at distance d is a `Line`. The offset of an `Arc` is an
`Arc` — same centre, radius r ± d. A round join is an `Arc`. So for the piece
kinds a glyph's straight runs and any circular construction mint, the offset
contour is EXACTLY a piece list of the same kinds. Only `QuadBez` and `Cubic`
break it: the offset of a polynomial curve is not polynomial. Those need either
an approximation with a stated bound, or a sampled fallback.

### 5.3 The machinery already exists, in both languages, dependency-free

This is the finding that changes the cost estimate. `aitna/bpy/arrange.py` (387
lines, stdlib only) and its byte-exact Rust twin — the `region_meshes` block at
the bottom of `rust/aitna-core/src/relief.rs` — already implement a
deterministic 2-D ARRANGEMENT of polygon footprints:

> "canonical rotation (kills vertical segments + duplicate x-events) → pairwise
> segment splitting with snap-welding → sweep-line TRAPEZOIDATION
> (multiply-connected cells need no hole matching) → per-cell containment
> labeling (H = Σ dz)" — `aitna/bpy/arrange.py:18-24`

That is a 2-D boolean engine in everything but name, ported both sides, with no
dependency, and already load-bearing for the additive height field of overlapping
marks. Per-cell containment labelling is one arithmetic change away from per-cell
WINDING labelling.

Two deltas separate it from what §5.1 needs:

* Its input is documented as CONVEX polygons ("Input footprints are CONVEX
  polygons in ONE 2-D chart-metric frame", `arrange.py:12`). Glyph contours are
  not convex. The trapezoidation itself does not appear to need convexity — it
  splits and sweeps — but the claim must be tested, not assumed.
* Cells are labelled by containment SUBSET. Nonzero winding needs a signed
  crossing count. For simple nested contours the two agree; they diverge exactly
  on overlapping contours, which is the case nonzero is invoked for.

And the offset itself needs NO hull machinery beyond two dimensions. The
Minkowski of a segment with a disc is a stadium: convex, and expressible as the
convex hull of the disc's two end translates. A 2-D convex hull of two 48-gons is
Andrew's monotone chain — about twenty lines, exact on strict-sign cross
products, in the arithmetic style `csg.rs::tris_cross` already uses. **The
construction that needs a robust 3-D hull in §4 needs only a trivial 2-D hull
here, and every piece it unions is convex, which is exactly what the existing
arrangement accepts.**

### 5.4 "Planar sweep = 2-D offset + extrude" as a DEFINED case, not a special case

State it as a rule on the value, not a branch in the realizer:

> When a `sweep`'s rail is planar AND its profile is a disc, the sweep denotes
> the `stroke` region of the rail, extruded through the profile's diameter along
> the plane normal.

The condition is a property of the VALUE — a piece list is planar or it is not,
and that is decidable exactly on the pieces, not on samples. Both backends read
the same condition off the same Path value, so there is no divergence to gate.
The general 3-D sweep keeps its current lowering and keeps the refusal, which
§2.1 shows is correct there.

The honest cost of the whole 2-D route is the port: a nonzero-winding fill and
an offset must be BYTE-EXACT twins in stdlib Python and in Rust, spec'd
normatively with goldens, exactly as `curve.py` / `curve.rs` were. The Rust side
could shortcut through the kernel's `CrossSection::offset` (clipper2, already
linked), but then Python has nothing to reproduce and the ε gate has nothing to
compare — the same trap as the voxel heal. **The shared front-end implementation
is the load-bearing choice, not the kernel call.**

---

## 6. The texture route, and what it leaves behind

`agent-plans/2026-07-26-path-layout-and-frieze.md` §F proposes replacing a mark's
binary indicator with a continuous `h: footprint → [0,1]`, so
`height(p) = Σᵢ depthᵢ · hᵢ(p)`. Its §F names `cast_nameplate` as "the case that
currently needs `text` (blocked on a font backend, per DEFERRED) and that a
heightmap mark routes around".

That route serves Route T outright and Route F approximately:

* **A painted label, sign face, placard, stencil, warning text, instrument
  legend.** Rasterize the glyph fill into the mark's chart. No path, no sweep, no
  boolean. This is most of the text an asset library wants.
* **Shallow raised or recessed lettering read as SHADING** — a cast nameplate, a
  moulded part number. An image-luminance heightmap gives it without any glyph
  geometry at all.

What it does not serve, and what keeps a 3-D geometry text need alive:

* **A cut-through letter.** A stencil sign, a pierced number plate, a letter
  milled through a panel. A heightmap displaces a surface; it cannot open a hole
  through a solid. This needs Route F and a real boolean.
* **A letter with a silhouette.** Standing letters on a facade, a raised sign
  read edge-on, any lettering whose profile is part of the form. A displaced
  tessellation has no crisp side wall.
* **A letter whose faces are separately finished.** Route F's glyph solid has a
  top face a `finish` can select. A heightmap's displacement does not.
* **A letter that must survive export as geometry.** `RESEARCH.md` already
  records that Blender's glTF exporter drops procedural textures and most of a
  decal stack, and that `decal_placard` builds six material slots and exports
  two. A raster answer inherits that whole failure class.

So Route F is not optional, and its dependency is nonzero-winding multi-contour
fill (§3) — the SAME 2-D machinery §5 needs, minus the offset. That is the
strongest reason to build the 2-D layer regardless of what happens to `stroke`:
it is on the critical path for filled glyph geometry whether or not stroking is
ever supported.

---

## 7. Options

Each option is graded on: exactness, resolution-invariance, spec impact,
implementation cost, port/parity risk, and which of Routes T/F/S/B it serves.

### (a) Keep the refusal; add a planar 2-D offset as a defined lowering

Build §5. `stroke` and `fill` become value-layer Path→Surface operations over a
shared, spec'd, byte-exact 2-D arrangement. A planar disc-profile sweep lowers
through the same path. The general 3-D sweep keeps the refusal.

* Exactness: exact — a Minkowski set, not an approximation. Offset of `Line` and
  `Arc` is closed-form; `QuadBez`/`Cubic` need a bounded approximation.
* Resolution-invariance: yes, by construction.
* Spec impact: large but of a kind the repo has done before — a new normative
  section for the fill rule and the offset, plus goldens. §5.4's planarity rule
  changes what a `sweep` DENOTES in one decidable case, so a shape changes and
  goldens re-bake.
* Cost: the 2-D arrangement extension (non-convex input, winding labels) plus the
  offset builder, twice, in bit-mirrored twins. `arrange.py` is 387 lines and is
  the precedent for the size and the style; budget the same order again, plus the
  Route F fill work that is needed anyway.
* Parity risk: LOW, and this is the point — both sides run the same algorithm on
  the same value, and no kernel or Blender operator decides anything.
* Serves: T (already), F (delivers the nonzero fill it is blocked on), S, B.
* Against it: it is the largest single piece of new normative arithmetic in the
  list, and it does not help a non-planar tight sweep at all.

### (b) Swept volume via a convex hull

Build `Geo::Hull`, define a self-crossing sweep as the union of per-segment
hulls.

* Exactness: an over-approximation wherever the frame rotates or the profile is
  non-convex (§4.1) — that is, wherever it is needed.
* Resolution-invariance: NO (§4.2). It contradicts a ratified north star.
* Spec impact: every self-crossing sweep changes shape; the refusal becomes dead
  code; every metric golden covering one re-bakes.
* Cost: low in the Rust core (the kernel ships `Manifold::hull`), low in Blender
  (`bmesh.ops.convex_hull` is already wired), HIGH in agreement.
* Parity risk: HIGH — two independent hulls must agree to 1e-4 relative volume on
  degenerate input, and Blender's boolean must fold identical slabs.
* Serves: S and B, badly — it gives a stroke the wrong join semantics (§4.4). It
  does nothing for T or F.
* For it: it is continuous in the parameters where the refusal is a cliff, and it
  is the only option that helps a NON-planar tight sweep.

### (c) Heal-lite: clamp the radius locally, with a loud advisory

Shrink the profile where the rail turns tighter than it, and report it.

* Exactness: none. The shape depends on a clamp rule the author cannot read off
  the program. It is the voxel heal's failure with a different mechanism — one
  `shape`, a form the author cannot predict.
* Resolution-invariance: no. §2.2 shows the trigger at a corner IS the sampling
  step, so a clamp keyed on it moves with the mesher.
* Spec impact: it must be specified exactly to be portable at all, at which point
  it is as much spec as (a) for a worse denotation.
* Cost: low to write, high to keep two backends agreeing on.
* Serves: S and B, visibly wrong — a clamped stroke pinches at every corner,
  which is the one place lettering is judged.
* Verdict: §2.2 rules this out on principle. At a corner the true turn radius is
  zero, so a clamp there produces zero width. Any clamp that does not is picking
  a number out of the sampler.

### (d) Refuse, and ship an authoring-side glyph library that pre-offsets

Keep the refusal; provide glyphs as already-filled outlines (Route F) and provide
stroked glyphs as pre-computed filled outlines produced by a build-time tool.

* Exactness: exact in the language — the offset never happens in Aitna.
* Resolution-invariance: yes, trivially.
* Spec impact: none.
* Cost: lowest of the four in the core; a real cost in tooling and in the asset
  library, and it needs Route F's nonzero fill anyway.
* Parity risk: none.
* Serves: T, F, and S only for the glyphs somebody pre-baked, at the weights
  somebody pre-baked. It does not serve B at all, and it does not serve
  `stroke width:` as a general op.
* Against it: it moves a language question into a data question. `AUTHORING_ISSUES.md`
  exists because that trade has a history of coming back.

### Recommendation

**(a), with (d) as its first shipping increment.** The reasoning, not the list:

1. §3 shows the refusal blocks only Routes S and B. The 90% appearance case and
   the filled-glyph geometry case are untouched, so nothing about text is
   URGENT here — which is exactly why the answer should be the correct one
   rather than the fast one.
2. §6 shows Route F needs a nonzero-winding multi-contour fill regardless. That
   is most of (a)'s 2-D layer. Building it for `fill` and then declining to add
   the offset would be leaving the cheap half of (a) on the table.
3. §4.2 disqualifies (b) against a ratified decision, and §2.2 disqualifies (c)
   on principle. Neither needs a cost argument.
4. (a) is the only option whose denotation is the one font rendering actually
   uses, which is the whole point of a text path.

(b) should not be deleted. It remains the only answer for a tight NON-planar
sweep — a hose looping back on itself, a cable bundle — and §4.3 corrects its
cost downward. It stays parked, with its trigger unchanged and §4.2 added to it
as the objection to answer first.

---

## 8. Work breakdown, if (a) is ratified

Ordered so each step ships something and none of them depends on text.

0. **File §2.1 and §2.2 in `RESEARCH.md`.** Two laws, one invariant and one an
   artefact. True today, independent of every option below.
1. **Non-convex input to the 2-D arrangement.** Test whether
   `arrange.py`'s trapezoidation already survives a non-convex footprint. If it
   does, this is a documentation change and a test. If it does not, it is the
   first real work item and everything else waits on it.
2. **Nonzero-winding cell labels.** Add a signed crossing count beside the
   containment subset. Both twins. Goldens on a nested pair, an overlapping pair
   and a self-overlapping contour — the three cases where even-odd and nonzero
   disagree.
3. **`fill` over multiple contours with holes**, using 1 and 2. This unblocks
   Route F and the markings plan's build step 5, and it does not mention text.
4. **Spec the offset** (§5.1) — the Minkowski definition, the closed forms for
   `Line` and `Arc`, the round join and cap as `Arc`s, and the stated
   approximation bound for `QuadBez`/`Cubic`.
5. **Build `stroke width:w [join: cap:]`** as a Path→Surface op over 2, 3 and 4.
   Both twins, goldens, ε gate.
6. **The planarity rule** (§5.4) — decide it on the pieces, lower a planar
   disc-profile sweep through `stroke`, re-bake the goldens it moves.
7. **Only then, text.** `text` as a Texture (Route T) and `outline(text)` over
   step 3 (Route F). Both still need the font backend `DEFERRED.md` parks them
   behind; that decision is untouched by anything in this plan.

Steps 0 through 3 are worth doing whatever happens to steps 4 through 7.

---

## 9. LIVE open questions

1. **Does `arrange.py`'s trapezoidation actually need convex input?** The
   docstring asserts it; the method described does not obviously require it.
   Step 1 above is a measurement, and the whole cost estimate for (a) turns on
   its answer.
2. **What is the offset of a `QuadBez` / `Cubic`, normatively?** Approximate by
   subdivision with a stated Hausdorff bound, or sample to `Line` pieces at a
   spec'd count? The first keeps a piece list; the second is simpler and
   resolution-invariant only if the count is normative rather than a knob. This
   is the one place (a)'s exactness claim is not free.
3. **Does `join:` default to round, or to miter with a limit?** The Minkowski
   definition forces round. Type designers expect miter. A default that is not
   the definition needs its own justification in the spec.
4. **Is planarity the right trigger for §5.4, or should `stroke` simply refuse a
   non-planar path?** `DEFERRED.md` already says a 3-D space curve has no
   canonical offset normal. Refusing is honest and cheap; lowering a planar
   sweep silently through a different construction is a shape change the author
   did not ask for. These may want to be two separate decisions.
5. **§2.2 in an adaptive future.** If any construct ever subdivides a rail, the
   corner artefact becomes a live resolution-dependence bug. Should the refusal
   be restated NOW as a condition on the PIECES (a G¹ discontinuity in a capped
   sweep is refused outright; a smooth piece is refused when `r ≥ R_min`), so it
   is invariant by construction rather than by the accident that `Line` does not
   rescale? This is separable from every option above and may be the single
   cheapest correctness win in the file.
6. **Which font backend, and where does it run?** Untouched by this plan and
   still the gate on all four routes (`DEFERRED.md`, "`text` surface markings —
   BLOCKED on a font backend"). §2.3 shows a glyph outline is reachable with a
   ~150-line stdlib `glyf` reader for TrueType simple glyphs; composite glyphs,
   CFF, hinting, kerning and shaping are the real scope, and none of it is
   surveyed here.

## 10. Revised architecture — the covered-region denotation (2026-08-06 evening)

**Status 2027-01-01:** the global overlap (row 3 of §10.4), the corner modes (§10.2, §10.3) and the refusal of a miter that
does not fit are RATIFIED and BUILT, with the spelling `corner: miter | pivot | fillet(r)` and the information line
`I-SWEEP-MERGE` in place of `W-SWEEP-MERGE` (DECISIONS, "A `sweep` denotes the region that its profile covers" and "A sharp corner
of a `sweep` is a miter"). The capsule row, the planar row and the other codes of §10.5 are not ratified.

**Status of this section: direction shaped with Alex in conversation,
2026-08-06 evening. It SUPERSEDES §7's flat options matrix. The spellings
(`corner:`, the lint codes) are NOT ratified — cheatsheet work comes first.**

### 10.1 The principle

One sentence derives every case below:

> A sweep denotes the REGION the moving profile covers. Coverage unions.

The classical loft is the fast path that agrees with this denotation whenever
the motion is injective (the wall never passes over itself). Where the motion
is not injective, the covered region is still well defined — the loft is not.
Three consequences, each exact and resolution-invariant:

- **Global overlap** (helix turns, knots): split the rail where distant
  segments collide; union the clean pieces. Plain kernel booleans.
- **Disc profile on an over-tight smooth rail** (pipework): the covered
  region is the Minkowski sum of the rail with a ball. The value layer owns
  the exact envelope; the realizer's capsule chain over the sampled rail
  converges to it from inside (the resolution-invariant plan's shape:
  exact denotation, sampled realization).
- **`pivot` past the axis** (§10.3): union-of-annuli — the same principle
  restricted to a rotation.

### 10.2 Corners are an authoring surface, not fold recovery

The crown-molding case (a profile swept around a window frame) needs corner
CHOICE even when nothing self-intersects. The sweep takes a corner mode:

| mode | construction | defined when |
|---|---|---|
| `miter` (default) | section extended to the bisector plane — today's behavior, named | profile fits the corner: r <= L·tan(θ/2) per §2's corner law, on AUTHORED polyline lengths |
| `pivot` | the profile REVOLVES about the corner's rotation axis through the turn angle; a partial solid of revolution joins the segment prisms | always (§10.3 for the past-axis case) |
| `fillet(r)` | the RAIL corner becomes an arc of radius r; then a plain sweep | reduces to the smooth-rail rules |

The capsule/ball case is `pivot` specialized to a disc profile — one join
concept, not two mechanisms. `pivot` is also where profile orientation
through a corner gets defined; the frieze plan's path-framing section needs
the same answer and must not diverge from it.

### 10.3 `pivot` past the axis: union-of-annuli, exactly

On a tight INSIDE corner the profile can reach past the rotation axis. The
classical solid of revolution is undefined there. The covered region is not:
a profile point at signed distance d from the axis traces a circle of radius
|d|, so each height-slice of the revolved solid is the union of the annuli
[min|d|, max|d|] over that slice's intervals; an interval that crosses the
axis degenerates to a full disc. Equivalently: fold the profile through the
axis by |·|, then revolve the folded profile classically. Closed form, no
tolerance.

Two consequences the author must hear about (the lint, §10.5): the corner
cross-section is the FOLDED profile, not the authored one (the corner
bulges), and a groove or undercut that passes over the axis fills (material
folds onto it from the other side). Both are the correct physical statement:
material jammed past the pivot merges.

### 10.4 The tier table of record

| case | detection | handling |
|---|---|---|
| clean sweep | no crossing pairs | loft; `corner:` chooses the join |
| miter too tight | r > L·tan(θ/2) at an authored corner | E-refusal naming the two fixes: `corner: pivot` or `fillet(r)` |
| global overlap | crossing pairs between DISTANT rail segments only | split → union (+ lint, §10.5) |
| smooth-rail fold, disc profile | r > ρ on a span; section is a disc | ball-Minkowski (capsule realization) |
| smooth-rail fold, planar/charted path | r > ρ; a 2-D domain exists | the §5 offset route (stroke machinery) |
| smooth-rail fold, non-circular profile, free space | r > ρ; none of the above | E-refusal — the irreducible core; real molding kinks here too |

The refusal shrinks from "any self-crossing sweep" to the last row, which
has a genuine material argument. Every recovery is exact: mitre planes,
revolves, unions, Minkowski envelopes — no ε anywhere. The detection
predicates already exist (`csg::self_crosses`; the r-vs-ρ span check is
closed form on the rail).

### 10.5 Lints (codes unratified; tiered under the zero-lint rule)

A build that CHANGES topology or form under the covered-region rule must say
so. A build that cannot proceed must name its fix. Tiering follows the
zero-lint decision (DECISIONS 2026-08-06): a `W-` must name the edit or
declaration that silences it; a finding with no silence path is `I-` tier.
Candidates:

- **W-SWEEP-MERGE** — the global-overlap union fired: "the sweep passes over
  itself near <t-range>; the pieces merged (genus changed)". SILENCE: an
  explicit overlap declaration on the sweep (spelling open — the author
  states the fuse is intended) or fixing the pitch. A tight-helix author
  whose pitch is off discovers it here, not in a viewer; an author who
  WANTS the fused coil declares it and builds clean.
- **W-SWEEP-CAPSULE** — the disc-profile Minkowski tier engaged on a smooth
  rail: "tube radius <r> exceeds the rail's turn radius <ρ> near <t>; the
  bend is the swept envelope (locally spherical), not a loft". SILENCE: a
  declared envelope opt-in (spelling open, same pattern as MERGE) or a
  geometry fix (thinner tube, wider bend, fillet). Deliberate tight
  pipework declares once and stays at zero.
- **W-SWEEP-FILLET-TIGHT** — `fillet(r)` chosen with r smaller than the
  profile demands, re-entering the smooth-rail rows. SILENCE: raise r (the
  declared radius is the fix — this one is almost always a mistake). Says
  which row it landed in rather than letting the fillet silently become a
  capsule.
- **I-SWEEP-PIVOT-FOLD** — `pivot` folded past the axis: "the profile
  reaches <d> past the pivot at this corner; the corner merges — the
  cross-section is the folded profile, and a groove that crosses the axis
  fills". `I-` tier, not `W-`: the author explicitly chose `corner: pivot`,
  and the fold is pivot doing what §10.3 specifies — there is no further
  declaration to ask for. Fires only when the fold actually triggers
  (exact test: does any profile interval reach the axis).
- **I-STROKE-DISTORT** (the §5/§6 route, curved surfaces) — a chart-space
  stroke on a NON-developable chart: "stroke width varies <x>% over this
  footprint". `I-` tier: text on a sphere is legitimate as authored and has
  no silence edit short of not doing it; the message is a measured report,
  not a suspicion. The developable case (cylinder/cone) is exact and emits
  nothing.
- **E-SWEEP-MITER** (refusal, not lint) — miter too tight: message carries
  r, the corner's L·tan(θ/2) bound, and the two spelled fixes. Replaces
  today's blanket refusal message at authored corners.

House rules these follow: an advisory names the construction that DID run
and the quantity that triggered it; a refusal names its fixes; no finding
fires on the silent-correct path (a clean miter, a developable chart); and
every `W-` above has a stated silence, so a correct asset reaches zero
warnings without contorting.

### 10.6 Retirement of §7

Option (a) survives as the machinery of one row (planar/charted folds).
Option (b) dies: the union tiers cover every case the hull was parked for,
without its resolution-variance. Option (c) stays ruled out (§2's corner
law). Option (d) remains the shipping increment for text regardless.
