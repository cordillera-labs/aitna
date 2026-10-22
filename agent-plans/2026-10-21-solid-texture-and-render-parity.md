# Solid textures and render parity — one pattern function, one projection, in both realizers

**Date:** 2026-10-21
**Status:** MEASURED, unratified. The evidence is
`tools/render_parity_REPORT.md`. This plan reopens R12 of the texture-sort plan
(`2026-10-18-texture-sort-and-mapping-law.md`, §2.4 and §11) and the
`DEFERRED.md` entry "Solid textures". It proposes an amendment to R2, the
ratified one-domain rule. Nothing here is ratified. Do not build from it before
§6 has rulings.

---

## 1. The criterion

Alex stated it on 2026-10-21:

> The most important property is that final renders are visually
> indistinguishable at identical normal resolutions, not the exact machinery
> nor bit exactness. If visual fidelity can remain high while we retain the
> ability for blender to retain its procedural zoom that could be ideal.

So the target is a perceptual one. Bit parity between the Blender reference and
the GLB is not a goal. The measurement uses "mean ΔE00 ≤ 1 and p95 ≤ 2 per
object pixel" as the operational test (one just-noticeable difference, CIE
142-2001), and the scene-check ꟻLIP 0.009 as the noise floor.

## 2. What the measurement found

`tools/render_parity.py` renders each asset in Blender as the reference (A),
and as the Rust GLB imported into the same scene (B). Four intermediate
variants isolate one cause each. The full table is in the report.

| Cause | ꟻLIP where the asset has visible texture | Visible at normal view |
|---|---|---|
| (b) projection: Blender's 3-D `Generated` coordinate against `texbake::box_project` | 0.10–0.66 | YES: seams and mirrored patches on curved parts; a flat face against bands on ±X faces |
| (a) pattern function: Blender's native nodes against `texbake::sample` | 0.10–0.53 | YES: a different layout everywhere; different `voronoi` edges and `dots` sizes |
| (c) bake resolution: the default size against 2048 px | ≤ 0.021 | NO, also at 4× zoom |
| (d) glTF shading path: importer material, normal map against Bump | ≤ 0.055 (one 0.100) | NO, on the assets the variants isolate |

12 of the 14 textured assets fail the criterion. Two pass, and both have little
texture contrast.

Three conclusions follow, and the plan rests on them:

1. **Both (a) and (b) must close.** Closing one leaves ꟻLIP 0.1–0.5 from the
   other.
2. **The 2-D box projection is the defect on curved parts, not Blender.** A
   cylinder wall falls into four dominant-axis groups. `box_project` maps the
   +X group and the −X group onto the same `(y, z)` square, so the GLB shows a
   mirrored copy of each patch (the `rusty_water_tank` plate). Where the
   dominant axis changes, it shows a hard seam.
3. **Bake resolution does not limit fidelity.** A raster at the default size is
   below the noise floor of the set-up at 4× zoom. Procedural zoom in Blender
   is therefore a convenience, not a fidelity requirement.

## 3. The proposal

### 3.1 Procedural patterns are solid textures

A procedural pattern leaf (`texture(pattern: …)`, `pattern(…)`) denotes a
function of object-space position, `t : ℝ³ → P`. An image leaf stays a function
of the 2-D surface coordinate, `t : UV → P`.

This is what Blender already does today, and what every author of the corpus
saw in the eval renders. It is also the reading that DEFERRED records for wood,
stone and marble. A field over space has no seams on a curved part, it agrees
across an edge, and it shows the interior of the same field on a face that a
`difference` cuts.

The mapping for a solid leaf is the embedding `ι : S → ℝ³` of the surface in
the part's object space (R13, R18: `p_tex = M_tex · p`). It is a pure pullback,
so §2.2 of the texture-sort plan holds for it without change.

### 3.2 The domain facet becomes a product

The domain facet gains a value, `Space`. A tree that holds a solid leaf and a
UV leaf denotes a function of BOTH coordinates of one surface point:

```
Const ⊔ Space = Space      Const ⊔ UV = UV      Space ⊔ UV = Space × UV
appearance(x) = t(ι(x), μ(x))
```

Each leaf reads its own component. Every operation in the texture-sort plan is
point by point, so it commutes with the pair of pullbacks exactly as it commutes
with one (§2.2 there). The mapping law becomes: the finish supplies the pair
`(ι(x), μ(x))` ONCE, at the root of the channel's expression.

This amends R2, which ratified ONE domain. The amendment does not change the
meaning of an image leaf or of `uv:`. It changes the meaning of a procedural
leaf under `uv:box`, which today has two meanings, one per realizer (TECH_DEBT,
"A procedural pattern under `uv:box` …").

### 3.3 Units on a solid leaf

- `pitch: d` means one repeat every `d` metres of object space. It needs no
  metric mapping, so the §2.4 refusal at a non-metric finish does not apply to
  a solid leaf.
- `scale: s` means `s` repeats across the part's object-space bounding box, per
  axis. This is Blender's `Generated` coordinate, which the reference uses
  today. The GLB's `box_project` also normalizes by the bounding box, so the
  grain size does not change for an existing asset.

### 3.4 One pattern function, owned by Aitna

Each pattern kind gets ONE normative definition in the spec, as a function of
`ℝ³`: the hash, the gradient noise and its fBm sum, Voronoi F1 and its
normalization, `dots`, `wave` with its direction, `checker` and `grid`.
`texbake.rs` implements it, and `grammar_freeze/texture_equiv.py` stays the
Python twin.

We write our own definitions. We do not copy Blender's noise code: it is GPL,
and the repo is `MIT OR Apache-2.0`. The definitions need not match Blender's
look. They need only be the ONE function that both realizers draw.

The current 2-D functions are periodic (`perlin(x, y, period)`), so the GLB can
tile one raster over a region. A solid field is not periodic on a surface, so
the GLB cannot tile it (§3.5).

### 3.5 Lowering: the GLB bakes the solid field on a unique unwrap

Each texel of a part's raster takes the field at its own surface point. Two
surface points must therefore never share a texel. That is the "unique UV"
lowering that DEFERRED already describes ("A bake to unique UVs"). This plan
is its trigger.

A staged unwrap keeps the first step small:

1. **Box charts, packed apart.** Keep the six dominant-axis groups of
   `box_project`, but give each group its own slot in an atlas, with a texel
   margin. For a convex part, each group is a graph over its projection plane,
   so no two points in one group share a texel. This removes the mirrored
   copies at once.
2. **Seams.** A chart border is still a texel border. The bake dilates each
   chart into its margin, so bilinear filtering and mipmaps read the field and
   not the background. The field is continuous across the edge, so the two
   sides agree up to one texel.
3. **Non-convex parts.** A group of a non-convex part can fold over itself (a
   `U` profile). These parts need a segmenting unwrap, or the metric charts of
   `chart.rs` where they apply. The step-1 unwrap DETECTS a fold (two triangles
   of one group overlap in its plane) and reports it, rather than baking a
   mirror silently.

The texture memory grows from one tile per material to one raster per part.
The measurement says the default bake size is enough at 4× zoom. The bake size
then follows the part's surface area, not the tile.

### 3.6 Blender: bake the same function first, procedural zoom later

- **First:** the Blender reference bakes the SAME raster on the SAME unwrap,
  and samples it through an Image node. Parity then holds by construction, up
  to the glTF shading path (d), which the measurement puts below visibility.
  The cost is procedural zoom, and §2 shows that loses nothing visible at 4×.
- **Later, optional:** a node-group port of each §3.4 function, built from
  Blender math nodes. That gives procedural zoom back. It is a second
  implementation of the same function, so it needs its own pixel gate against
  the bake. OSL would be shorter, but it runs only in Cycles, and the reference
  renders use EEVEE.

### 3.7 The gate

`texture_equiv` grades the Rust bake against its Python twin in region space.
It never sees pixels, so it did not see this gap. The new gate is
`tools/render_parity.py` reduced to a corpus slice: A against B, with a fixed
ꟻLIP or ΔE00 ceiling per asset, run where Blender is present (beside
`test_geo`). Its ceiling comes from §1, not from today's numbers.

## 4. What stays as it is

- Image leaves, `uv:chart`, decals and the `pitch:` refusal at a non-metric
  finish for an image leaf.
- R13 and R18: the field rides object space, and a placement carries the
  grain.
- The mapping law in its "apply once, at the root" form.
- A box-mapped IMAGE still shows the same image on opposite faces. That is the
  definition of box mapping for an image, not a defect.

## 5. The wire

A leaf's domain is new information for a realizer. A 4.x or 5.x realizer that
reads a solid leaf as a 2-D one draws the wrong field silently. Under the R16
rule, the change rides an IR major. IR 6.0 is reserved for `B-ZFIGHT` Part 2.
So the change either joins that release, or takes the next major. §6 asks.

## 6. Rulings needed

| ID | Question | Recommendation |
|---|---|---|
| **S1** | A procedural pattern leaf denotes a solid texture over object space (§3.1). | YES. It is what the reference already shows, and it removes the seams and the mirrored patches on curved parts. |
| **S2** | Amend R2: the domain facet is `Const`, `UV`, `Space` or `Space × UV` (§3.2). | YES. Every operation stays point by point, so the mapping law keeps its proof. |
| **S3** | One normative, Aitna-owned definition per pattern kind (§3.4); no attempt to match Blender's look. | YES. Blender's noise is GPL, and only one function can be the denotation. |
| **S4** | The Blender reference bakes the same raster first; a node-group port for procedural zoom is optional and later (§3.6). | YES. §2 shows that the bake costs nothing visible at 4×. |
| **S5** | The first unwrap is the six box groups packed apart, with a fold report (§3.5). | YES. It fixes every convex part, and the corpus textured parts are mostly convex. |
| **S6** | The wire change: join IR 6.0 with `B-ZFIGHT` Part 2, or take the next major (§5). | Join 6.0 if Part 2 is not yet released when this is ready; otherwise the next major. |
| **S7** | A pixel gate beside `test_geo` (§3.7). | YES, with the ceiling from §1. |

## 7. Work breakdown

0. Rulings S1–S7.
1. The spec: the solid-leaf denotation, the domain product, and the §3.4
   pattern definitions. `texture_equiv.py` first, as the reference.
2. `texbake.rs`: the 3-D functions and a per-texel bake over surface
   positions.
3. The unwrap of §3.5, step 1, with the fold report. The GLB writer emits it
   for a part whose tree holds a solid leaf.
4. The Blender reference: bake through the same path; retire the native
   pattern nodes in `render.py::_tex_color_socket`.
5. The pixel gate (S7).
6. The wire mark (S6), in its release commit.

## How this file retires

Each ruling goes to `DECISIONS.md`, and the texture-sort plan gains a dated
amendment for S2. When steps 1 to 5 ship, this file moves to
`agent-plans/completed/`, and the TECH_DEBT entry "A procedural pattern under
`uv:box` …" closes.
