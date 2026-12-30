# Composed surface appearance — solid textures, a pattern library, geometry fields and material layers

**Date:** 2026-10-21
**Status:** RATIFIED 2026-10-21: Alex ruled S1–S11 (§13) as proposed
(DECISIONS, "Composed surface appearance: a channel reads the surface
sample"). Steps 1–5 (§14) are MERGED (2026-10-23): PR #27, with the follow-ups
#29 (§14.2) and #30. Step 6 is next. Earlier status: MEASURED and
DESIGNED. The evidence is
`tools/render_parity_REPORT.md`. Alex set the scope on 2026-10-21: plan the
whole feature, with `Frame` support for solid patterns from the start, a
standard pattern library, material `mix`, and geometry fields. This plan
reopens R7, R12 and milestone L of the texture-sort plan
(`2026-10-18-texture-sort-and-mapping-law.md`) and proposes an amendment to
R2. The rulings of §13 are now made; the spellings marked ILLUSTRATIVE are
still not proposals.

Spellings in this file are of two kinds. A spelling marked **PROPOSED** is a
recommendation that waits on a ruling. A spelling marked **ILLUSTRATIVE** only
shows the shape of a construct, and nobody implements it as written.

---

## 1. The criterion

Alex, 2026-10-21:

> The most important property is that final renders are visually
> indistinguishable at identical normal resolutions, not the exact machinery
> nor bit exactness. If visual fidelity can remain high while we retain the
> ability for blender to retain its procedural zoom that could be ideal.

The operational test is "mean ΔE00 ≤ 1 and p95 ≤ 2 per object pixel" (one
just-noticeable difference, CIE 142-2001). The scene-check ꟻLIP 0.009 of the
measurement is the noise floor.

## 2. What the measurement found

`tools/render_parity.py` renders each asset in Blender as the reference (A),
and as the Rust GLB imported into the same scene (B). Four intermediate
variants isolate one cause each.

| Cause | ꟻLIP where the asset has visible texture | Visible at normal view |
|---|---|---|
| (b) projection: Blender's 3-D `Generated` coordinate against `texbake::box_project` | 0.10–0.66 | YES: seams and mirrored patches on curved parts; a flat face against bands on ±X faces |
| (a) pattern function: Blender's native nodes against `texbake::sample` | 0.10–0.53 | YES: a different layout everywhere; different `voronoi` edges and `dots` sizes |
| (c) bake resolution: the default size against 2048 px | ≤ 0.021 | NO, also at 4× zoom |
| (d) glTF shading path: importer material, normal map against Bump | ≤ 0.055 (one 0.100) | NO, on the assets the variants isolate |

12 of the 14 textured assets fail the criterion. So:

1. Both (a) and (b) must close. Closing one leaves ꟻLIP 0.1–0.5 from the
   other.
2. On a curved part, the 2-D box projection is the defect. `box_project` maps
   the +X and −X groups of a cylinder wall onto one square, so the GLB shows
   mirrored patches and hard seams (`rusty_water_tank`).
3. The bake resolution does not limit fidelity at 4× zoom. Procedural zoom in
   Blender is a convenience, not a fidelity requirement.

## 3. The target: a weathered concrete bollard

The feature is for composed materials. The worked example is a concrete
bollard with hazard paint that has aged outdoors. Each layer reads a different
coordinate of the surface point:

| Layer | What it is | What it reads |
|---|---|---|
| raw concrete | pores and aggregate, in the bump and the colour | object-space position, through the stock frame (solid) |
| hazard stripes | paint bands up the post | position along the post's axis (solid, directional) |
| paint chips | blobs where the paint is missing | object-space position (solid) |
| scratches | thin, oriented marks | the surface chart (2-D), so a scratch wraps the wall |
| edge wear | paint worn off convex edges | distance to the convex edges of the part (geometry field) |
| grime | dirt near the ground and in recesses | height in the part frame, and cavity (geometry fields) |

The paint is one material and the concrete is another. The paint mask is the
product of the chip, scratch and wear masks, and it drives EVERY channel: base
colour, roughness and bump. So the example needs material `layer`, not one
`mix` per channel.

The example in source, with the library of §6 and the spellings of §4–§8.
**ILLUSTRATIVE** throughout:

```aitna
import std "surfaces" as sf

let stock: Frame = frame(origin:(0,0,0), normal:(0,0,1), up:(0,1,0))   # the post's axis

let concrete: Material = sf.concrete(variant: weathered, frame: stock)
let paint: Material    = sf.paint(colour: sf.hazard_stripes(pitch: 0.25, frame: stock))
let worn: Texture      = sf.wear(edges: 0.006, chips: 0.3, scratches: 0.2)
let aged: Material     = layer(concrete, paint, mask: 1 - worn)
let dirty: Material    = layer(aged, sf.grime(level: 0.35), mask: sf.grime_mask(height: 0.3))

finish post with:dirty
```

Each handle names what the author means: a variant of concrete, a pitch in
metres, a wear amount as a ratio. The library turns those into kernels and
numbers (§6).

## 4. The object: a channel is a function of a surface sample

The texture-sort plan defines a texture as `t : C → P`, with one 2-D domain
`C = UV` (R2). The bollard needs leaves over several coordinates in ONE tree.
The general form is:

```
x ∈ S                                   a surface point of the finish target
σ(x) = (pos, uv, n, g₁, g₂, …)          the SAMPLE at x: its views
appearance(x) = t(σ(x))
```

- `pos` is the point in the part's object space (R13, R18: `p_tex = M_tex·p`).
- `uv` is the 2-D coordinate of the finish's mapping (`box` or `chart`), or of
  the leaf's own mapping (§5.2).
- `n` is the surface normal in object space.
- `gᵢ` are the geometry fields of §7: height in a frame, distance to an edge
  set, curvature, cavity.

**Each leaf reads ONE view, through a pullback.** A solid leaf reads `pos`
through its frame; an image leaf reads `uv`; a geometry leaf reads its `gᵢ`.
The texture-sort plan's operations are all point by point, so each one
commutes with the pullback of every view (its §2.2 proof, per component).

**The mapping law, amended.** The finish supplies the sample `σ(x)` ONCE, at
the root of the channel's expression. No combinator computes a view, and no
view applies to a sub-expression. The 2-D-only law is the special case where
every leaf reads `uv`.

**The domain facet** becomes the SET of views a tree reads, joined by union:
`Const` is `{}`, an image leaf is `{uv}`, a solid leaf is `{pos}`, and
`mix(image, solid, mask: wear)` is `{uv, pos, edge}`. The checker carries it
like today's `D`. A realizer, or a target profile, refuses a tree that reads a
view it cannot supply, and the refusal names the view.

This amends R2 (ONE domain). An image leaf and `uv:chart` keep their meaning.
A procedural leaf under `uv:box` changes from two meanings, one per realizer,
to one (§5.1).

## 5. Leaves and their coordinates

### 5.1 The default coordinate of a leaf

A leaf takes its coordinate from the finish unless it names its own:

| Finish `uv:` | Procedural leaf | Image leaf |
|---|---|---|
| `box` (the default), `generated`, `triplanar` | SOLID: `pos` through the leaf's frame | 2-D: box projection, as today |
| `chart` | 2-D on the chart | 2-D on the chart |
| a decal (`finish tag with:…`) | 2-D on the decal | 2-D on the decal |

This keeps the cheatsheet's advice correct: `box` for a material look, `chart`
for a pattern that rides the surface. Under the default `uv:box`, a procedural
pattern becomes what the Blender reference already draws, so the corpus keeps
its eval look and the GLB changes to match it.

### 5.2 A leaf's own coordinate

A leaf names its coordinate with `uv:`, the same word and the same values as
on the finish (**PROPOSED**). One word keeps one meaning: `uv:` names the
coordinate a texture reads. A solid leaf is `uv:solid` (**PROPOSED**; the
current `generated` value is the bounding-box reading of the same thing,
§5.4).

```aitna
pattern(noise, pitch:0.05)                     # the finish's coordinate (solid under box)
pattern(scratch, pitch:0.03, uv:chart)         # always 2-D on the chart   (ILLUSTRATIVE kind)
```

`uv:chart` on a leaf under a finish whose region has no chart is the same
refusal as on the finish today.

### 5.3 The frame of a solid leaf

A solid leaf reads `pos` in a FRAME: an origin, an orientation and a scale in
the part's object space. The frame is the STOCK the part is cut from. Wood
grain needs it from the start: the trunk axis decides whether a face shows
rings or arches.

- **Spelling.** `frame:` takes a value of the existing `Frame` sort
  (**PROPOSED**): `frame(origin:…, normal:…, up:…)`, or any `Frame` the
  language already makes (`body @ center`, a path frame `p @ t`).
- **Axes.** The frame's local `z` is its `normal`, local `y` is its `up`, and
  local `x = y × z`. A directional pattern varies along local `z`: a `wave`'s
  bands are slices of constant `z`, a wood trunk runs along `z`.
- **The default frame** has normal `+X` and up `+Z` in object space. A
  directional pattern then varies along `X`, exactly as the cheatsheet says
  today ("a `wave` changes along ONE axis, the X of its texture space"). No
  existing asset changes.
- **The frame rides object space.** A placement carries it with the part
  (R13). A joint pose does not move the grain across the surface.
- **Scale in the frame.** `pitch:` is metres along the frame's axes. A frame
  carries no scale today. A non-uniform grain (wood: fine across the rings,
  long along the trunk) is a parameter of the pattern, not of the frame.

### 5.4 Units

- `pitch: d` on a solid leaf: one repeat every `d` metres in the frame. It
  needs no metric mapping, so the §2.4 refusal at a non-metric finish does not
  apply to a solid leaf.
- `scale: s` on a solid leaf: `s` repeats across the part's object-space
  bounding box, measured in the frame's axes. With the default frame this is
  Blender's `Generated` coordinate, which the reference uses today, and the
  GLB's `box_project` also normalizes by the bounding box. No existing grain
  size changes.

### 5.5 OPEN: what wood needs after `frame:` (2026-12-29)

`frame:` is built (§14.3). It puts the trunk in the part, but no pattern can draw a trunk yet.
I measured the gap with a prototype that uses only `texfield` kernels: `wave` with a frame
gives flat bands, so an end cut shows lines and a side along the bands is one flat colour.
Three things are missing. Each spelling below is an OPTION for Alex, and none is built.

**W1. Growth rings.** A field of the distance from the frame's normal, `r = √(q_x² + q_y²)`.
- (a) A new kind, `pattern(rings, pitch: 0.006, frame: trunk)`. *Recommended.* It rises from 0
  to 1 in each ring and then drops, as a year of wood does, so `smoothstep` sets where the
  dark part starts. It also serves turned metal and a target.
- (b) No new kind: wait for the pointful block (S11) and write `r` in source.
- (c) One kind `wood` with all of its parts inside. It is short to use, and no other material
  can use the parts.

**W2. A grain with two lengths**, 2 mm across and 50 mm along the trunk.
- (a) `stretch: 25`, a ratio along the frame's normal, for each kind. *Recommended.* It is one
  number, and it works with `pitch:` and with `scale:`.
- (b) `pitch: (0.002, 0.002, 0.05)`, a length for each axis of the frame. It can say more, but
  the author must know the order of the axes, and in the default frame they are Y, Z and X.

**W3. Rings that wander.** Perfect circles look like plastic.
- (a) `phase: field` on `wave` and `rings`: the field moves the bands, 1 for one whole band,
  such as `phase: 1.6 * pattern(noise, pitch: 0.09, stretch: 5)`. *Recommended.* It also makes
  marble and wind in sand.
- (b) `wobble: 0.6`, one number with a fixed noise inside.

With (a) in each place, `wood` is a short library function in Aitna source, and step 10 does not
wait for the pointful block.

## 6. Kernels and the standard library

### 6.1 Three tiers, as for curves

The resolution-invariant plan (§F.1) ruled three tiers for curve families:
a wire kind, a stdlib function over existing wire kinds, or nothing. The same
test sorts patterns. **Does a realizer need the pattern NATIVE?** It does when
the pattern is a building block that no expression of other blocks reaches at
an acceptable per-texel cost.

| Tier | What | Examples |
|---|---|---|
| **Kernel** (native, on the wire) | a small set of 3-D and 2-D primitives, each with one normative definition in the spec | `hash`, gradient `noise` and its `fbm` sum, `cellular` (F1, F2, F2−F1, cell id), `wave`, `checker`, `grid`, `dots`, `gradient`, and an oriented-stroke `scatter` for scratches |
| **Library** (Aitna source, imported) | semantic materials and masks, written over kernels with the combinators and the pointful block (§8) | `wood`, `concrete`, `brushed`, `hazard_stripes`, `scratches`, `chips`, `wear`, `grime`, `rust` |
| **Author** | an asset's own expressions | the bollard's `layer` |

The existing seven pattern kinds stay kernels, so every current spelling keeps
working. A library entry that proves too slow per texel, or that a consumer
must read exactly, graduates to a kernel. That is the same promotion rule as
for curves.

### 6.2 One function, owned by Aitna

Each kernel gets ONE normative definition in the spec as a function of
`ℝ³` (and of `ℝ²` for the 2-D reading). `texbake.rs` implements it, and
`grammar_freeze/texture_equiv.py` stays the Python twin. We write our own
definitions and do not copy Blender's noise, which is GPL against the repo's
`MIT OR Apache-2.0`. They need not match Blender's look; they must only be
the ONE function both realizers draw.

The definitions must be stable across platforms: integer hashing, no
transcendental function whose last bit depends on the libm. The criterion is
perceptual (§1), so a twin needs only a tolerance, not bit parity, but a
library look must not change between machines.

### 6.3 The standard library

**Semantic handles.** Each library entry takes parameters an agent can choose
by meaning: an enum (`variant: weathered`, `species: oak`), a ratio in
`[0, 1]` (`wear: 0.3`), a length in metres (`pitch: 0.25`), a `Frame`. A raw
range, a threshold pair or an octave count is internal to the entry. The
library is the place where "how rust looks" is decided once, so an author
states "rust, this much" and not six numbers.

**Mechanics** (each **PROPOSED**):

- An import root that the language owns: `import std "surfaces" as sf`. It
  resolves inside the toolchain, not beside the asset, and it ships in the IDE
  bundle. Today's `import "lib/materials"` is a path beside the asset; it
  stays.
- The library is versioned WITH the language. A change to a library entry
  changes the look of every asset that imports it, so its renders are a
  contract: each entry gets a sample golden (a raster of the field at fixed
  points) and a reviewed regold, like `aitna/golden/`.
- Every entry is readable source. An agent that wants a variant reads the
  entry and copies it into a local `fn`. The library is the reference
  corpus for composition.

**First entries**, chosen because the corpus or this plan needs them:
`concrete` (variants: smooth, broom, weathered, aggregate), `wood` (species;
frame; rings, rays, figure), `brushed` (direction from a frame), `paint`,
`hazard_stripes`, `scratches`, `chips`, `wear`, `grime`, `rust`, `cast`,
`hammered`.

Which entries ship first, and their parameter names, go to a blind-author eval
round on Sonnet (DECISIONS, the eval-probe policy) before they freeze. The
eval measures whether an agent finds and uses the handle without help.

## 7. Geometry fields

A geometry field is a scalar view of the sample that depends on the SHAPE, not
on a texture coordinate. Wear and grime need them.

### 7.1 Four classes, by what a value at one point depends on

| Class | Depends on | Fields | Cost |
|---|---|---|---|
| G0 pointwise | the point and its normal | height along a frame axis; `facing` = `n · d` for a direction `d` (up for dust and moss, down for drips) | one dot product |
| G1 differential | a neighbourhood of the point | mean and Gaussian curvature; convexity sign | needs the exact surface or a stated radius |
| G2 feature distance | a named set of features of the part | distance to convex edges (wear), to concave edges (grime), to an authored `Path` or `Point` (streaks below a bolt) | a distance query per texel |
| G3 visibility | the rest of the part or scene | ambient occlusion, cavity, sky exposure, contact with another part | rays per texel |

### 7.2 The considerations

1. **Resolution.** A field computed on the tessellated mesh depends on the
   tessellation. A faceted cylinder has an edge between every two facets, so
   an edge-wear mask read off the mesh's dihedral angles paints stripes down a
   smooth wall. Each G1 and G2 field must therefore come from the DENOTATION
   or carry an explicit length scale. The language already selects edges by
   meaning (`edges(s, direction:…)`, the bevel selectors), so a G2 field
   measures distance to the DENOTED edge set, which holds no facet edges. The
   resolution-invariant plan is the same principle for curves.
2. **A length scale in every field.** "Within 6 mm of a convex edge" is
   stated in metres. A field with no scale has no meaning that survives a
   change of tessellation or bake size. The library states the scale through
   its handles.
3. **Scope and placement (R13).** R13 says an instance's appearance never
   depends on where it sits in the scene. G0–G2 read only the part, so they
   keep R13. G3 reads other geometry. A G3 field computed over the SCENE
   breaks R13 and also breaks instancing: two copies of one part get two
   bakes. **Recommendation:** every geometry field is computed over the PART
   in its rest pose by default. A wider scope (the asset, the scene) is an
   explicit argument, and the bake becomes per instance.
4. **Animation.** Every field is computed at the rest pose. A pose changes no
   bake, which keeps `E-ANIM`. Contact grime between two parts that move
   relative to each other reads the rest pose too.
5. **Booleans and modelling operations.** A `difference` or a `bevel` makes
   new edges. The field reads the edges of the realized denotation (after
   the modelling operations, before placement), so a cut edge wears like any
   other.
6. **Definitions both realizers can reproduce.** Euclidean distance in object
   space is exact and cheap. Geodesic distance along the surface differs from
   it across a thin wall, and is costly. **Recommendation:** Euclidean first;
   geodesic only if an asset shows the difference. A G3 field needs a fixed
   ray set (count, distribution, maximum distance) in the spec, so both
   realizers bake the same field within tolerance.
7. **The normal.** The shading normal (smoothed) and the geometric normal
   (per face) differ on a faceted part. `facing` reads the geometric normal of
   the denotation, so it does not change with shading.
8. **Bake density.** Edge wear is a thin feature. The bake must resolve the
   smallest length scale in the tree, so the bake size follows it, as
   `auto_resolution` follows `scale:` today.
9. **Cost.** G0 is free. G2 needs an edge BVH per part. G3 needs a ray
   tracer in the realizer; the Rust core has none today. **Recommendation:**
   build G0–G2 first; G3 waits for an asset that G1 curvature cannot serve.

### 7.3 Spelling

A geometry field is a leaf like a pattern, in the library or written by the
author (**ILLUSTRATIVE**):

```aitna
let near_edges: Texture = edge_distance(convex, within: 0.006)   # 1 at the edge, 0 beyond 6 mm
let low:        Texture = height(axis:(0,0,1), from: 0, to: 0.3)  # 1 at the ground, 0 at 0.3 m
let wear:       Texture = smoothstep(near_edges * pattern(noise, pitch:0.01), 0.3, 0.5)
```

The last line is the usual composition: a geometry mask broken up by noise.
The existing combinators do it; geometry fields need no new operation.

## 8. Custom fields: the pointful block

The texture-sort plan (§5) names the closure block as the general
constructor: it abstracts an expression over a coordinate and denotes the
function. The point-free combinators and the block must denote the same values.
This plan extends the block to the whole sample:

```
f(t₁, …, tₙ)  ≡  block over σ: f(t₁(σ), …, tₙ(σ))
```

**ILLUSTRATIVE** (no spelling is proposed; the block's spelling is a separate
ruling, texture-sort plan step 3):

```aitna
let rings: Texture = { s: Sample ->
  r = length(s.pos(stock).xy)                       # distance from the trunk axis
  wave(r * 12 + 0.4 * noise(s.pos(stock) * 3))      # rings, warped
}
```

- **What the body may read.** The views of §4: `pos` in a named frame, `uv`,
  `n`, and each geometry field. A kernel may be called at ANY computed
  coordinate, which gives domain warping (noise of noise), the basis of wood,
  marble and most natural looks.
- **What it may not.** A geometry VALUE (a solid, a path) is `E-SORT` in the
  body, as the texture-sort plan §5 already rules. A G2 field over an authored
  path is a leaf that takes the path OUTSIDE the block.
- **The wire.** A block compiles to the same expression-node family as the
  combinators: a tree over free view variables. There is no callback on the
  wire and no second evaluator. Its evaluation cost per texel is bounded by
  the tree size (texture-sort plan §8.3).
- **The facet.** The checker computes the block's view set from the views its
  body reads, so a realizer can refuse a view it cannot supply.

So yes: authors get the underlying math for custom fields, in the same form as
texture equations. The library of §6 is written in exactly this form, so it is
both the stock of looks and the set of examples.

## 9. Material `mix` and `layer`

The texture-sort plan §6 already defines both laws over the `∅` channel,
which shipped with IR 4.0:

```
mix(A, B, m)ᵢ          = mix(complete(A)ᵢ, complete(B)ᵢ, m)
layer(base, patch, m)ᵢ = baseᵢ                             if patchᵢ = ∅
                       = mix(complete(base)ᵢ, patchᵢ, m)   otherwise
```

Milestone L had three entry criteria. The `∅` channel shipped (1). Steps 1 and
2 shipped (2). The bollard repeats one mask over base colour, roughness and
bump, and its grime layer does it again (3). So `layer` is due, and R7
(material `mix`) joins it.

- **Spelling.** `mix(A, B, mask: m)` on two materials dispatches on the sort,
  like `*` (R5) (**PROPOSED**). `layer(base, patch, mask: m)` is a new head
  (**PROPOSED**).
- **The R7 question: `ior` and `transmission`.** A linear mix of `ior` is
  not what a physical layer does. But a mask is 0 or 1 almost everywhere, and
  at 0 and 1 the mix is exact. The blend affects only the soft edge of a
  mask. **Recommendation:** mix every channel linearly, and say so in the
  spec. A physical layer model (a coat over a base) is a separate feature.
- **Identity.** Each call mints a `mid` at its call site (texture-sort plan
  §6), so the material partition does not change.
- **Lowering.** A layered material is ONE material with per-channel trees.
  The GLB bakes each channel as today; nothing new reaches glTF.

## 10. Lowering

### 10.1 The GLB bakes per part on a unique unwrap

A tile baked once per material (`texbake::bake` bakes one unit cell today)
cannot hold a solid field, a 2-D leaf on a non-periodic chart or a geometry
field. Each texel must take the tree at its OWN surface point, so two surface
points must never share a texel. That is the "unique UV" lowering of
DEFERRED ("A bake to unique UVs").

1. **Box groups, packed apart.** Keep the six dominant-axis groups of
   `box_project`, give each group its own slot in a per-part atlas, with a
   texel margin. For a convex part each group is a graph over its plane, so
   no two points in a group share a texel. This removes the mirrored patches.
2. **Seams.** The bake dilates each chart into its margin, so filtering and
   mipmaps read the field and not the background. The field is continuous
   across an edge, so the two sides agree to within one texel.
3. **Non-convex parts.** A group can fold over itself (a `U` profile). The
   step-1 unwrap DETECTS a fold (two triangles of one group overlap in its
   plane) and reports it. A segmenting unwrap, or the metric charts of
   `chart.rs`, follows.
4. **When the tile stays.** A tree that reads only `uv` on a periodic mapping,
   with no geometry field, may keep today's tile. It costs one raster per
   material, not per part.
5. **Memory.** A per-part raster grows with the surface area. The bake size
   follows the smallest length scale in the tree (§7.2 item 8), with a
   per-profile cap.

### 10.2 Blender bakes the same raster first

The Blender reference bakes the SAME raster on the SAME unwrap and samples it
through an Image node. Parity then holds by construction, up to the glTF
shading path, which the measurement puts below visibility. Procedural zoom is
lost, and §2 shows that loses nothing visible at 4×. A node-group port of the
kernels gives procedural zoom back later, with its own pixel gate. OSL runs
only in Cycles, and the reference renders use EEVEE.

### 10.3 The gate

`texture_equiv` grades the Rust bake against its Python twin in region space
and never sees pixels. The new gate is `tools/render_parity.py` reduced to a
corpus slice plus the bollard: A against B, with the §1 ceiling, run where
Blender is present (beside `test_geo`). The library's sample goldens (§6.3)
pin each entry's look.

## 11. What stays as it is

- Image leaves, `uv:chart`, decals and the `pitch:` refusal at a non-metric
  finish for a 2-D leaf.
- R13 and R18: the field rides object space, and a placement carries it.
- The seven pattern spellings, their default direction, and their grain size
  under the default frame.
- A box-mapped IMAGE still shows the same image on opposite faces. That is
  box mapping for an image, not a defect.

## 12. The wire

A leaf's view, its frame, the new kernels, geometry leaves, the block's
nodes and material `mix`/`layer` are all new information for a realizer. An
old realizer that reads a solid leaf as a 2-D one draws the wrong field
silently. Under R16, the change rides an IR major. IR 6.0 is reserved for
`W-ZFIGHT` Part 2, so it joins that release or takes the next major (S9).

## 13. Rulings needed

| ID | Question | Recommendation |
|---|---|---|
| **S1** | A procedural leaf takes its coordinate from the finish; under `box`, `generated` and `triplanar` it is SOLID (§5.1). | YES. It is what the reference already shows, and it keeps `uv:chart` 2-D. |
| **S2** | Amend R2: a channel is a function of the surface sample; the domain facet is the set of views read (§4). | YES. Every operation stays point by point, so the mapping law keeps its proof. |
| **S3** | A leaf may name its own coordinate with `uv:`, including `uv:solid` (§5.2). | YES. One word, one meaning. |
| **S4** | A solid leaf takes `frame:` (a `Frame`); a directional pattern varies along the frame's normal; the default frame has normal `+X` (§5.3). | YES. The default reproduces today's direction. |
| **S5** | Three tiers: kernels on the wire, a library in Aitna source, author code (§6.1); one Aitna-owned definition per kernel (§6.2). | YES. The curve ruling (§F.1) already set the pattern. |
| **S6** | A standard library under a language-owned import root, versioned with the language, with sample goldens (§6.3). | YES; parameter names after a blind-author eval round. |
| **S7** | Geometry fields G0–G2 now, computed over the part at rest pose from the denotation; G3 waits for an asset (§7). | YES. |
| **S8** | Material `mix` and `layer` ship now; every channel mixes linearly (§9). | YES. The bollard meets milestone L's criteria. |
| **S9** | The wire change: join IR 6.0 with `W-ZFIGHT` Part 2, or take the next major (§12). | Join 6.0 if Part 2 is not yet released when this is ready. |
| **S10** | The GLB bakes per part on a unique unwrap; Blender bakes the same raster; procedural zoom later (§10). | YES. |
| **S11** | The pointful block over the sample (§8): its spelling. | A separate ruling, as the texture-sort plan step 3 already says; this plan needs only that it can read every view. |

## 14. Work breakdown

0. Rulings S1–S11.
1. **The spec.** The sample and its views, the amended mapping law, the
   per-leaf coordinate, the frame, the kernel definitions. The Python twin
   (`texture_equiv.py`) first, as the reference.
2. **Kernels.** The 3-D kernels in `texbake.rs` and the twin, and a per-texel
   bake over surface points.
3. **The unwrap** of §10.1, step 1, with the fold report, and the per-part
   bake in the GLB writer.
4. **The Blender reference** bakes through the same path. The native pattern
   nodes in `render.py::_tex_color_socket` retire.
5. **The pixel gate** (§10.3). Steps 1–5 close the render-parity gap for
   every existing asset.
6. **Frames, `uv:` on a leaf, `uv:solid`.** Checker, evaluators, wire.
7. **Material `mix` and `layer`.**
8. **Geometry fields G0–G2.** The edge-distance query over the denoted edges.
9. **The pointful block** (S11 first).
10. **The standard library**: the import root, the first entries, the sample
    goldens, the eval round on parameter names.
11. **The bollard** as a corpus asset and a gate case.
12. **The wire mark** (S9), in its release commit.

Steps 1–5 need no new syntax. They can ship first, under the current wire,
only if the solid reading needs no new wire information for EXISTING leaves:
the default frame and `uv:box` already determine it. So steps 1–5 are a
realizer change under the current IR, and step 12 carries only the new
constructs.

### 14.1 Steps 1–5 progress (2026-10-21, branch `appearance/solid-parity`)

Built under the current wire (IR 5.0, no new field), as §14 says it can be.

1. **Spec and twin.** Operational semantics § appearance holds the reading
   table, the default frame, the units and one definition per kernel in ℝ³
   and ℝ². `aitna/texfield.py` is the ONE Python definition, behind an OPS
   object: Python floats for one point, Blender's numpy for an array. The
   two paths agree to the last bit, measured on 500 random points per kernel.
   `texture_equiv` grades 32 SOLID cases against the Rust twin.
2. **Kernels.** `texbake::sample3` and `solid_coord`, and a tree samples a
   `texbake::Sample` (`sample_node_at`).
3. **Unwrap and bake.** `aitna_core::atlas`; the GLB writer bakes each SOLID
   slot once, on one atlas over all its parts (`realize.rs::SolidBake`).
4. **Blender.** `aitna/bpy/bake.py` bakes the same field on the same method
   of unwrap and reads it through an Image node. The native pattern nodes no
   longer reach a render: a `uv:chart` leaf reads a baked tile, a decal leaf a
   baked footprint. The image node carries the analytic record that
   `material_equiv` used to read off the native graph (`_tex_record`).
5. **Gate.** `aitna/bpy/test_render_parity.py`, in the full matrix.

**Decisions taken in the build, each the recommended option** (OPEN until
Alex rules):

- **OPEN-A: one atlas per MATERIAL, not per part.** §10.1 says "a per-part
  atlas". A per-part raster needs one glTF material per (material, part),
  which splits the material partition (`mid`), the by-name runtime contract
  and the Blender material cache. *Recommendation, built:* one atlas per
  material over every part that carries it, each part at its own texel
  density. §8.2 of the texture-sort plan already groups an atlas by `mid`.
- **OPEN-B: a fold opens a new chart; it is not reported as a defect.** The
  separating-axis test that detects a fold is also the cure: the triangle
  that overlaps goes to a new chart, so no two surface points share a texel.
  A report under "A diagnostic code names a DEFECT CLASS" would name a defect
  the asset does not have. *Recommendation, built:* the export review's
  `texture_bake.atlases[]` records `charts` and `folds` per material, and no
  `W-` code exists. A future code would name a fold the unwrap cannot
  resolve; none exists now.
- **OPEN-C: the atlas cap and a fine `pitch:` on a large part.** The atlas
  follows the smallest length scale up to `AUTO_MAX_PX` (1024). A wave of
  1.5 mm pitch on a 0.3 m panel then gets about 5 texels per band, where
  the old metric TILE repeated one sharp band. Parity holds (both realizers
  read one raster), and the look softens. *Recommendation:* a periodic leaf
  that alone fills a channel keeps a metric tile on a second UV set, as
  before; a profile raises the cap. Not built.
- **OPEN-D: the bump gain.** The atlas normal map keeps `BUMP_GAIN` per unit
  of the bbox-normalized coordinate, so a box face keeps the slope the tile
  gave it. The per-metre gain of Blender's Bump node is still the
  TECH_DEBT `normal:` entry.

- **OPEN-A, refined (2026-10-22, branch `appearance/bake-dedup`): the GLB
  writer shares the bake between slots with identical inputs.** `finish.rs`
  mints one slot per copy of a part, so "one atlas per material" in the GLB
  writer was one atlas per SLOT. The solar concentrator (36 heliostat copies)
  baked 40 atlases and encoded each raster again for every slot. The writer
  now keys a SOLID bake on its exact inputs (the slot's texture records, the
  texture-space triangles, the image coordinates, the box of each part, the
  texture size and the area ratio of placed to texture-space triangles). Slots
  with one key share one `SolidCore`: the same atlas, the same rasters and one
  PNG per raster. Each slot keeps its own triangle index, so every copy
  writes its own `TEXCOORD_0` from the shared layout. The layout comes from
  the first copy in slot-name order, so a rotated copy reads the first
  copy's placed-frame unwrap. The texture-space geometry is identical, so the
  surface looks the same; only the texel layout is the first copy's. Copies
  that differ in texture space (the heliostat mirrors, which carry a per-copy
  aim) do not share. RESEARCH, "The SOLID bake runs once per distinct input".

### 14.2 Quality follow-ups (2026-10-22, branch `appearance/quality-followups`)

Three visual defects that steps 1–5 left. Each is built. The IR wire does not change.

**OPEN-D, closed: the bump slope is per metre.** One unit of `normal:` height is
`R = BUMP_RELIEF_M = 0.002` m of relief (`texfield.BUMP_RELIEF_M`, `texbake::BUMP_RELIEF_M`;
`texture_equiv` grades the equality). The surface slope is `R·∂h/∂s` per metre of the
placed surface, so it depends on neither the size of the part nor the atlas size.
The atlas path differences `h` over half a texel each way and divides by the metres of that
step in the placed frame. A tile path divides by the metres of one UV unit: `tile_m` for a
`pitch:` leaf, else the area-weighted mean over the slot (`realize.rs::uv_units`). The
Blender Bump node takes Strength 1 and Distance `R`.
*Evidence for the value.* Before the change the reference used Distance 1 (a slope `dh/dm`)
and the GLB used `0.0078·dh/dbbox`, so the reference slope was `128/L` times the GLB slope for a part of size `L`.
`rp_bump_large` (a 1.2 m part) failed the gate at ΔE00 2.04 mean, 6.45 p95. I rendered the
reference at `R` = 0.0005, 0.002, 0.008 and 0.03 on `rp_bump_small`, `rp_bump_large` and
`brushed_steel_panel`. At 0.0005 the grain is faint. At 0.002 a `range: (0, 1)` noise of
12 mm cells reads as a visible grain, and the corpus ranges (0.25 to 2.2) give slopes of
0.02 to 0.9. At 0.008 it is strong, and at 0.03 it saturates. The old GLB look at a 0.4 m
part is `R ≈ 0.02`; the old reference is `R = 1`. Both saturate the fine recipes. I chose
0.002. **OPEN (recommendation built):** Alex may want another `R`; it is one constant in
two files.

**Chart seams, closed.** `TexSpec::for_chart` gives `noise`, `voronoi` and `dots` a whole
number of cells and a lattice period equal to it, and `wave` a whole number of cycles
(operational semantics, "The chart tile"). The tile repeats with no seam in the closed
direction (the angle) and in the open direction past 1. The plan's wording "non-periodic
over the open coordinate" is not built: a flat face never leaves `[0, 1)²`, and a wall
taller than its circumference repeats the cell, seamless, every circumference.
**OPEN (recommendation built):** a taller tile (K whole units) would remove that repeat at the
cost of the chart extent in the writer and in the reference. `checker` and `grid` keep the
author's count. The test measures the jump across the edge against the jump inside the cell
(`texture_equiv.seam_cases`, `texbake::tests::a_chart_tile_repeats_with_no_seam`) and the
selftest proves that it fails without the period.

**OPEN-C, closed for `wave`: the 1-D strip.** The plan's recommendation was a metric tile on
a second UV set. A 2-D tile cannot hold a 3-D solid field. Only a field of one coordinate has
an exact lower-dimension form, and the solid `wave` is one (`q_z`, object X). So a channel
group whose trees are all `wave` leaves with one `pitch:` is held by a 128-texel strip with a
REPEAT sampler on its own `TEXCOORD_k`, when the texels it asks for over the longest axis of a
part pass the atlas side (`realize.rs::strip_groups`; the Blender twin is
`bake.py::_split_strips`). The texel density follows the smallest length scale of the tree
(`atlas::density`: 48 texels per band). The brushed-steel GLB shrinks from 343 KB to 39 KB.
Limits, each recorded in TECH_DEBT: a tilted face gets a strip normal that is too strong by
`1/|w_∥|`; a `scale:` wave, `noise`, `voronoi`, `dots`, `checker` and `grid` have no strip
(they are 3-D fields), so their grain bakes soft when the atlas cap bites. The export review
now records `density_held` per atlas and the list of strips. The cap stays 1024.

### 14.3 Step 6, first part: `frame:` (2026-12-29, branch `appearance/leaf-frame`)

`frame:` works on `texture(pattern: …)` and `pattern(…)`, in both checkers, both evaluators and
both realizers (operational semantics, "A stated frame"). The wire holds `frame` on a leaf only
when the author states it, so no wire golden moves. **The IR header still says 7.0.** Release
0.2.0 reads 7.0 and draws such a leaf in the default frame, so S9 asks for the next major before
this ships. That is a separate commit, because each wire golden holds the header.

Not built: `uv:` on a leaf, `uv:solid`, and the strip of a framed `wave` (TECH_DEBT). `frame:`
under `uv:chart` is an error now. It could mean `uv:solid` later, and nothing would break.

## How this file retires

Each ruling goes to `DECISIONS.md`. The texture-sort plan gains a dated
amendment for S2 and closes R7, R12 and milestone L by pointer. When steps
1–11 ship, this file moves to `agent-plans/completed/`, and the TECH_DEBT entry
"A procedural pattern under `uv:box` …" closes.
