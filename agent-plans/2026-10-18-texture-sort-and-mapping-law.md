# `Texture` as a sort — the field algebra and the mapping law

**Date:** 2026-10-18
**Status:** Steps 0, 1 and 2 are MERGED: steps 0 and 1 with the IR 4.0 release
in PR #10 (2026-10-20, §12.2), and step 2 with IR 5.0 in PR #20 (2026-10-21,
§12.3). The sort is RATIFIED (R2, §0), with the
rulings listed in §0. Revised 2026-10-18 after the PR #9 design review (§14).
Step 0 is DONE in code (2026-10-19, §12). The step 1 survey is DONE (§12.1).
R18 and the step 1 spellings are RATIFIED (2026-10-19, §0).
**2026-10-21:** the render-parity measurement reopens R12, R7 and milestone L.
The plan `2026-10-21-composed-surface-appearance.md` proposes solid textures
with a stock frame, geometry fields, a pattern library, material `mix` and
`layer`, and an amendment to R2 (a channel is a function of the surface
sample). Alex RATIFIED it the same day (its rulings S1–S11, DECISIONS "Composed
surface appearance: a channel reads the surface sample"). Where that plan and
§2.4 or §6 below differ, that plan wins.

---

## 0. Rulings received

| Date | Ruling | By |
|---|---|---|
| 2026-10-18 | A texture expression on the IR wire is a NEW node tag under an IR **major** bump (3.x → 4.0). The additive-field route is rejected: an old reader ignores an unknown field on a known tag, so it would render the first leaf and drop the composition silently. | Alex |
| 2026-10-18 | Direction: one consistent **texture mapping law**, and `Texture` as a full sort if it can be defined as a coherent mathematical object. §2 and §3 are the attempt. | Alex |
| 2026-10-18 | R1: `Colour` is an ordinary sort, minted by context. `UV` enters scope only in the closure block. The sort name is spelled `Colour` (R10 asks about the source keys). | Alex |
| 2026-10-18 | R5: the lifted ring product is spelled `*`. Operators that dispatch on sort are a purpose of a sorted algebra. | Alex |
| 2026-10-18 | R10: the source keys take the `colour` spelling too: `base_color:` becomes `base_colour:`, and `colors:` becomes `colours:`. The language is still experimental, so a hard rename is acceptable. §2.8 holds the rename law. Until step R10 ships, this file writes the CURRENT key spellings when it quotes existing source. | Alex |
| 2026-10-18 | R3: a colour on a scalar slot reduces by LUMINANCE. The law must stay open to other colour spaces, HDR among them (§2.9). | Alex |
| 2026-10-18 | R8, direction: material absence is the existing bottom value `∅`, not a new sort (§6). | Alex |
| 2026-10-18 | The domain is ONE 2-D surface coordinate. `pitch:` is a unit on a leaf's frequency (repeats per metre), not a second domain. The first draft's `Chart`/`Metric` join is withdrawn (§2.4). | Alex |
| 2026-10-18 | R2: the sort is RATIFIED as §2.0 states it — the denotation, the mapping law, the one domain with frequency units, and the payload and slot law. | Alex |
| 2026-10-18 | R6: an image leaf's reconstruction filter is part of the denotation, a per-leaf property with default `linear` (and `nearest` for discrete data). Minification filtering and bake resolution are export settings (§2.6). | Alex |
| 2026-10-18 | R13: a texture follows the part's OBJECT SPACE. A placement transform (an instance, a stamper copy, a joint pose) carries the grain with the geometry, so a copy at twice the scale has twice the grain. A modelling operation inside the part's definition (`|> scale`, a boolean) changes the geometry and not the grain (§2.4). | Alex |
| 2026-10-18 | R14: `range:` means what the cheatsheet says — it remaps the pattern's `[0,1]` value. For a pattern with no colours, the old grey defaults become a DEFAULT RANGE, so a leaf with no `range:` keeps its look exactly (§2.7). | Alex |
| 2026-10-18 | R15: an image leaf owns its decode (`srgb` or `linear`). When the author does not state it, the checker infers it from the leaf's uses in its own file; mixed uses are an error that names the setting; an image with no use in its file defaults to `srgb`; a scalar use of such a defaulted leaf in an importing file is an error (amended 2026-10-19 after the second review round) (§2.6). | Alex |
| 2026-10-19 | R16: ALL incompatible wire changes ship together as the FIRST 4.0 emission; nothing emits 4.0 before that commit (§8; from the second PR #9 review round, §15). | Alex |
| 2026-10-19 | R18: RATIFIED as proposed in §12.1. The evaluators mark each placement `Xf` (instance pose, attach seat, stamp copy) with `"place": true`; a realizer computes `p_tex = M_tex·p`, where `M_tex` skips the marked transforms, and every mapping reads `p_tex`. | Alex |
| 2026-10-19 | Step 1 spellings: the image decode is `decode: srgb \| linear`; the reconstruction filter is `filter: linear \| nearest` (default `linear`); the raw pattern field is `pattern(<kind>, scale: …)` (or `pitch: …`); a `pitch:` leaf under a finish whose mapping is not metric gets a code chosen by the DECISIONS defect-class rule. Each spelling may change in review. | Alex |
| 2026-10-19 | R8 sub-question: an author OMITS a channel to get `∅`; there is no source spelling for `∅` until a consumer needs one. | Alex |
| 2026-10-19 | 4.0 build order: the five 4.0 wire changes (R10 rename, `TexOp`, `decode`/`filter`, nullable channels, the `place` mark) land behind a development switch that is off by default; the release commit that turns it on and re-golds the wire goldens is a separate, named commit for review. A new design question found during the build goes into §11 as OPEN with a recommendation, and the build continues on work that does not depend on it. | Alex |
| 2026-10-18 | R11: the slot law converts in both directions — colour to scalar by luminance, scalar to colour by the grey embedding. `E-SORT` is only for a value with no conversion (§2.5). Accepted with the §2.4 revision. | Alex |

---

## 1. The problem in one paragraph

Today a `Texture` is a leaf record (`TextureDef`: `image` XOR `pattern`,
`scale` XOR `pitch`, `colors`, `range`). A material channel takes one leaf. The
PR #8 plan needs a value that combines leaves — one wear mask that drives several
channels. A set of named combinators (`mix`, `mul`, `smoothstep`) can do that.
But without a definition of what a texture IS, each combinator raises its own
questions: which coordinate it samples, what payload it carries, how the slot
reads it, and whether it is legal outside the closure block that `DEFERRED.md`
plans. The review found seven such holes (B1–B7 in the PR #8 review). This file
defines the object first. The combinators then follow from the definition, and
most of the holes close as consequences instead of as separate rules.

### 1.1 The motivating case

The PR #8 plan opens with one surface: painted metal worn through to bare
metal, with corrosion along the scratches, and every channel driven by the
same mask. Here it is in the ratified algebra. It uses the post-rename key
`base_colour:` (R10), and it needs steps 1 and 2: `mix` is step 1; `*`, `+`
and `smoothstep` are step 2; a composed tree on `normal:` waits for the normal
realizer (step 1 refuses it until then).

~~~aitna
let paint: Texture = texture(image: "textures/paint.png")
let metal: Texture = texture(image: "textures/exposed_titanium.png")
let rust: Texture = texture(image: "textures/rust.png")
let scratches: Texture = texture(image: "textures/scratches.png")
let blotch: Texture = texture(pattern: noise, pitch: 0.08)

let wear: Texture = smoothstep(scratches * blotch, 0.35, 0.7)
let corrosion: Texture = wear * texture(image: "textures/corrosion_mask.png")

let worn_steel: Material = material(
  base_colour: mix(mix(paint, metal, mask: wear), rust, mask: corrosion),
  metallic: mix(mix(0.05, 0.95, mask: wear), 0.1, mask: corrosion),
  roughness: mix(mix(0.55, 0.25, mask: wear), 0.85, mask: corrosion),
  normal: texture(image: "textures/paint_bump.png") + 0.2 * texture(image: "textures/scratch_bump.png"))

asset = shape {
  part body = cube((1.2, 0.7, 0.3))
  finish body with:worn_steel uv:box
}
~~~

How the rules of §2 read it:

- `scratches` is used only under `smoothstep`, which demands `Scalar`, so the
  checker infers its decode as `linear` (R15). `smoothstep` reduces the
  product by `L`, and `wear` is a `Scalar` texture. The corrosion mask image is
  inferred `linear` the same way.
- `blotch` repeats every 8 cm (`pitch:`) and the images repeat once per region
  (no `scale:`). One tree holds both units; `uv:box` is metric, so the finish
  converts them (§2.4).
- `paint`, `metal` and `rust` are used only at the colour slot
  `base_colour:`, so the checker infers `srgb` for each (R15). The masks stay
  `Scalar`.
- In `metallic:` and `roughness:`, the numbers lift to constant textures,
  because they are arguments of `mix`.
- `normal:` is a sum of two heights; `0.2 *` sets the second one's amplitude,
  the same job `range:` does on one leaf today.
- Parse check, 2026-10-18: the example parses under the post-freeze grammar.
  Today's checker reports only the expected gaps: `mix` and `smoothstep` are
  unknown heads, `base_colour` is not yet a key, and `Texture + Texture` on
  `normal:` types as `Scalar` (the hole step 0 closes).
- `wear` is one value used in five places. The finish maps each channel's root
  once (§2.2), so every channel samples `wear` at the same coordinate, and the
  transitions line up.

---

## 2. The object

### 2.0 The sort at a glance

This table is the whole sort. The sections after it give the reasons.

| Part | Definition |
|---|---|
| Sort | `Texture{D, P}`. `D` and `P` are internal facets, like `Surface{Planar}`; the only source annotation is `Texture` |
| Denotation | a function `t : D → P` (§2.1) |
| Domain `D` | `UV`: the 2-D surface coordinate that the finish's mapping supplies. `Const`: no coordinate. Join: `Const ⊔ UV = UV` (§2.4) |
| Payload `P` | `Scalar` or `Colour`. A node may also be UNRESOLVED: an image leaf, a bare tuple, or an operation over unresolved arguments. An unresolved node holds a triple whose READING is open: a colour, or a scalar by `L`. An image leaf's DECODE is never open (R15), so resolving it applies only the linear `L` to already-decoded values. The consuming slot resolves it (§2.5) |
| Constructors | `texture(image: …)` and `texture(pattern: …)`, with `scale:` (repeats per region) or `pitch:` (repeats per metre), `colors:`, `range:`; an image leaf also takes its reconstruction filter (R6, default linear) and its decode (R15, inferred). The raw pattern field `p : UV → [0,1]` has its own constructor (§2.7; spelling open). In an operation argument, a number lifts to `Texture{Const, Scalar}` and a tuple to an unresolved `Texture{Const, ·}` |
| Operations | the table below |
| Consumers | the material slots that take a texture today: `base_color:` and `emission:` read `Colour`; `metallic:`, `roughness:` and `normal:` read `Scalar` (`_call_material`). Also `finish p with:<Texture>`, which is sugar for a material with that texture on `base_color:` (`_as_material`) |
| Slot law | an unresolved payload takes the slot's payload. A resolved payload converts: `Colour → Scalar` by luminance `L`, `Scalar → Colour` by the grey embedding `g`. Both are linear. Decoding is NOT a slot conversion: it belongs to the leaf (§2.5, §2.6) |
| Mapping law | the finish's mapping applies once, to the root of each channel's expression (§2.2) |
| Units | a `pitch:` leaf needs a METRIC mapping. The checker refuses a `pitch:` leaf at a finish whose mapping is not metric (§2.4) |

**Operations.** The names come from the PR #8 plan and are provisional
spellings. The signatures are the content of this plan.

| Operation | Signature | Step |
|---|---|---|
| `mix(a, b, mask: m)` | `Texture{D₁, P} × Texture{D₂, P} × Texture{D₃, Scalar} → Texture{D₁ ⊔ D₂ ⊔ D₃, P}` | 1 |
| `a * b` | `Scalar × Scalar → Scalar`; `Scalar × Colour → Colour` (the module action); `Colour × Colour → Colour` only after §4 | 2 |
| `a + b`, `a - b` | `P × P → P` | 2 |
| `remap(t, lo, hi)` | `Texture{D, P} × ℝ × ℝ → Texture{D, P}`, `lo + (hi − lo)·t` | 2 |
| `smoothstep(t, lo, hi)` | `Texture{D, Scalar} × ℝ × ℝ → Texture{D, Scalar}` (field first, DECISIONS 2026-10-21) | 2 |
| `clamp(t, lo, hi)` | `Texture{D, Scalar} × ℝ × ℝ → Texture{D, Scalar}` | 2 |

Each binary operation lifts point by point, and its result domain is the join
of its argument domains.

### 2.1 Definition

A texture is a function from a coordinate space to a payload:

```
t : C → P
```

- `C` is the texture's **domain**: the space its coordinate lives in. It is
  the 2-D surface coordinate (`UV`, the value the planned `UV` sort names), or
  nothing for a constant (`Const`). §2.4 gives the reasons.
- `P` is the texture's **payload**: the value at each coordinate. §2.5 lists the
  payload kinds.

The checker carries `C` and `P` as two facets on the `Texture` sort. We write
the sort as `Texture{C, P}`, in the same notation the checker already uses for
`Surface{Planar}` and `Group{Uniform}` (`aitna/types.py`). The facets are
internal. They need no source spelling, so the annotation grammar
(`sort_ann ::= SORT | IDENT`, GRAMMAR_SPEC) does not change, and
`let t: Texture = …` stays the only annotation.

The definition is the one `texbake.rs` already implements. Its module
documentation states the pattern contract: "Every function below is a pure map
from a coordinate `(x, y)` in the texture's own space to a linear RGB triple."
This file makes that contract the denotation of the sort, and extends it from
leaves to expressions.

### 2.2 The mapping law

A finish binds a **mapping**. A mapping takes a surface point `x` (with its
normal `n`) to a coordinate in `C`:

```
μ : S → C
```

`S` is the set of surface points of the finish target. The `uv:` mode on the
`finish` statement selects `μ` (`box`, `chart`, and the two that are realized as
`box` today, `triplanar` and `generated`). The appearance of a channel at `x` is:

```
appearance(x) = t(μ(x))        that is, the pullback μ*t = t ∘ μ
```

**The law:** a channel's whole texture expression is composed in `C`, and the
finish applies its mapping ONCE, to the root of that expression. No combinator
applies a mapping, and no mapping applies to a sub-expression.

**Why once, and at the root.** For a pure pullback (`chart`, and `box` with one
face per point), the mapping commutes with every point-by-point operation:

```
μ*(f(t₁, t₂)) = f(μ*t₁, μ*t₂)        for any payload function f
```

So for these mappings the order does not matter, and composing before or after
the mapping gives the same result. A **blended** mapping does not have this
property. Triplanar projection is a sum of three pullbacks weighted by the
normal, `Σᵢ wᵢ(n)·t(πᵢ(x))`. That sum is linear in `t`, so it commutes only
with operations that are affine with CONSTANT coefficients. `smoothstep` of a
blend is not the blend of `smoothstep`. `mix` with a texture mask is not either:
the blend of a product is not the product of the blends.
If combinators were allowed to see mapped values, the meaning of
`smoothstep(mask)` would depend on the `uv:` mode. The law removes that
dependency by giving the mapping one place in the pipeline.

The law also fixes the realizer contract. A baker evaluates the whole
expression at each coordinate sample, then maps. For a future real triplanar
mapping, it evaluates the whole expression once per projection, then blends.

### 2.3 Algebraic structure

The point-by-point operations give the texture sort an algebraic structure.
This is what makes the combinators lawful, and it says which ones are legal
where.

- `Texture{C, Scalar}` is a **commutative ring** under point-by-point `+` and
  `·`. The constant textures form a copy of ℝ inside it.
- `Texture{C, Colour}` is a **module** over that ring: a scalar field scales a
  colour field point by point.
- Once the `Colour` sort exists (§4), `Colour` is the algebra ℝ×ℝ×ℝ with the
  componentwise (Hadamard) product. `Texture{C, Colour}` then has the
  point-by-point Hadamard product too.

The interpreter realizes this structure directly. Each operation is one line in
a per-sample evaluator (`texbake.rs` in Rust, `grammar_freeze/texture_equiv.py`
as the Python reference). No operation needs a second evaluator.

**Consequence 1 — `mix` is legal on every payload.**

```
mix(a, b, m) = a + m·(b − a)
```

This uses only the module structure (scalar `m`, payload `a`, `b`). It is an
affine combination. Linear maps preserve it: `R·mix(a, b, m) = mix(Ra, Rb, m)`.
So it does not depend on a basis, and it does not touch the Hadamard refusal in
DECISIONS ("Vector arithmetic: the documented table is the language"). That
refusal is about `Vec × Vec`.

**Consequence 2 — a colour-by-colour product needs the `Colour` sort.** A
colour tint (`Colour × Colour`) is exactly the Hadamard product. It is legal on a
channel vector and refused on a spatial `Vec`. So it waits for §4, and nothing
in phase 1 offers it.

**Consequence 3 — the constant lift is the ring unit.** A number `c` in a
texture position denotes the constant function `p ↦ c`. This is the inclusion
ℝ → `Texture{C, Scalar}`. It is a ring homomorphism, so
`mix(0.05, 0.95, m)` means the same thing whether we read `0.05` as a number or
as a constant field. The lift is therefore safe to make implicit.

### 2.4 One domain, and frequency units

**Revised 2026-10-18.** The first draft had two domain kinds, `Chart` and
`Metric`, and a join that refused to mix them. Alex's review pointed out that
`pitch:` is a 2-D mapping definition. That is correct. The first draft
confused the UNIT of a coordinate with the SPACE the coordinate lives in.

**One domain.** Every non-constant texture is a function of the 2-D surface
coordinate `u` that the finish's mapping supplies. The domain facet is `UV` or
`Const`, and the join is trivial: `Const ⊔ UV = UV`. This agrees with the
planned `UV` sort and the closure block (§5), which abstract over exactly this
coordinate.

**A unit on each leaf.** A leaf states its repeat frequency in one of two
units. `texbake.rs` already computes it so: one coordinate `(x, y)` and one
frequency `s`, where `s = scale` or `s = 1 / pitch`.

```
texture(pattern: P, scale: s)  ↦  u ↦ p_P(s · u_region)      repeats per region
texture(pattern: P, pitch: d)  ↦  u ↦ p_P(u_metre / d)       one repeat every d metres
```

`u_region` runs one unit across the region. `u_metre` is the same coordinate
in metres. An image leaf takes the same two units: `texture(image: …, pitch: d)`
is the image repeated every `d` metres. That closes a case the first draft left
undefined.

**The mapping supplies the conversion.** A mapping is METRIC when it gives a
constant factor per region from region units to metres:

```
u_metre = E ⊙ u_region       E = the region's extent along each coordinate axis, in metres
```

`⊙` is the per-axis product on a `UV` pair, the channel-vector product that
the DEFERRED entry ("Channel-vector sorts") calls legitimate. Because `E` is
known at the finish, one tree may hold `scale:` leaves and `pitch:` leaves.
Both sample one coordinate, in two units. The case the review called blocker
B7 (`mix` of a `pitch:` noise with an image) is well-defined.

- `uv:box` is metric. Both units come from the same projection, so the
  conversion is exact. On a face that is not axis-aligned, the projection
  foreshortens, and it foreshortens every leaf in the same way.
- `uv:chart` is metric when the chart is metric: a constant per-axis factor
  from chart units to arc length, as for an unrolled cylinder. The completed
  charted-markings plan distinguishes metric charts from non-metric ones. A
  non-metric chart (for example latitude–longitude on a sphere) has no
  constant factor.

**The one refusal is at the finish.** A `pitch:` leaf under a finish whose
mapping is not metric has no meaning, so the checker refuses it. The refusal
depends on the mapping, not on the expression, so the checker raises it at the
`finish` statement and names the `pitch:` leaf. Its code follows the decision
"A diagnostic code names a DEFECT CLASS"; step 1 chooses it.

**What RESEARCH says about `pitch:`.** RESEARCH records that "`pitch:`
overrides `uv:` modes". That describes the Blender realizer, which feeds Object
coordinates to the pattern node. It is not the meaning. Under this section, a
`pitch:` leaf uses the finish's mapping like every other leaf.

**Realizer debt, not denotation.** Two realizers deviate from the metric
meaning, in different ways. TECH_DEBT records both.
- The Rust bake normalizes the box unwrap by the bounding box, so its grain is
  right per bounding box and not per metre.
- The Blender reference samples a 3-D Object-space field. On a flat face this
  equals the 2-D metric reading, up to which slice of the field it shows. On a
  curved face it is a different object: a solid texture.

**Object space and placement (R13, ratified).** "Metres" and the mapping are
measured in the part's OBJECT SPACE: the frame the part is defined in.

- A PLACEMENT transform moves that frame: an instance at a composition site, a
  stamper copy (`linear`, `radial`, `mirror`, …), a joint pose. It carries the
  grain with the geometry. A copy at twice the scale shows twice the grain,
  like a scale model. A `mirror` copy shows mirrored grain.
- A MODELLING operation inside the part's definition (`|> scale`, a boolean,
  `bevel`) makes new geometry in the same frame. It does not move the grain.
  A part defined as a block scaled to twice its length shows the same grain
  size along a longer face, as a longer cut from the same stock would.
- So an animated joint never makes its part's texture move across the
  surface, and an instance's appearance never depends on where it sits in the
  scene. Both follow from computing the mapping before placement. This also
  keeps E-ANIM: a pose changes no bake.

Whether each realizer computes the box projection before placement is a
conformance question for step 1: the test table in §13 has the cases.

**Solid textures are a separate domain, parked.** A solid texture is a
function `t : ℝ³ → P` of object-space position. Its mapping is the embedding of
the surface in space, a pure pullback, so the mapping law holds for it
unchanged. It has no seams and no stretch on a curved surface. Its sampled leaf
is a VOXEL GRID with a fixed 3-D reconstruction filter, in exactly the way an
image is the sampled leaf of `UV`. A procedural 3-D pattern, such as Blender's
noise, is the exact function and not a voxel grid. glTF has no 3-D textures, so
a realizer bakes a solid texture to a 2-D raster per surface. `DEFERRED.md`
holds the entry and its trigger.

### 2.5 Payload kinds and payload inference

| Payload | Values | Arithmetic |
|---|---|---|
| `Scalar` | ℝ, with the numeric kinds of DECISIONS "Numeric sorts are LOAD-BEARING" (`Ratio` for a mask) | the ring operations |
| `Colour` | a colour in the WORKING SPACE (§2.9): linear, unbounded, three channels, ℝ³ | module operations now; Hadamard after §4 |

A node can also be **unresolved**: its payload is not decided yet. This is a
state of the checker's inference, not a third payload. Three things start
unresolved:

- an image leaf: its decode is fixed (R15), but whether its decoded triple
  reads as a colour or reduces by `L` waits for the slot or for a demanding
  operation;
- a bare `(r, g, b)` tuple in an operation argument;
- an operation whose arguments are all unresolved.

Payload inference follows the ratified numeric-sorts precedent, not a new rule.
That decision says: "an untagged `Scalar` is interpreted by the SLOT … a TAGGED
kind that contradicts the slot is `E-SORT`". For textures:

1. A node fixes its payload only when its operation demands one. `smoothstep`
   demands `Scalar`. A `mask:` argument demands `Scalar`. A procedural pattern
   without `colors:` is a grey field, so it reads as `Scalar` (§2.7). An
   unresolved argument takes the demanded payload; for `Scalar` that reading is
   `L` of the triple. A RESOLVED argument with the other payload is `E-SORT`:
   an operation argument never converts a resolved value.
2. Every other node passes an unresolved payload up to its parent.
3. The consuming slot resolves what is still unresolved. `base_color:` and
   `emission:` read `Colour`. `roughness:`, `metallic:` and `normal:` read
   `Scalar`.
4. **The slot law (R11).** A resolved payload converts at the slot. `Colour`
   at a `Scalar` slot reduces by luminance `L` (§2.9). `Scalar` at a `Colour`
   slot embeds as grey, `g(c) = (c, c, c)`. A slot never refuses a texture
   because of its payload. Both conversions occur in the corpus today: a
   two-tone `colors:` pattern on `roughness:` (which `texbake.rs::bake_mr`
   exists to serve), and a grey `noise` pattern on `base_color:`
   (`galvanized_pipe`).

`E-SORT` stays for values with no conversion: a geometry value in a texture
position, a texture in a geometry position, and a bare number at a colour slot.
A bare number is refused there today ("must be a colour (r,g,b) or a Texture,
got Scalar"), and that does not change. The number lift happens at operation
arguments, not at slots, so `base_color: 0.5` is still a missing tuple and not
a grey texture.

`L ∘ g` is the identity, because the luminance weights sum to 1. So a scalar
that goes to a colour slot and back is unchanged.

**Why late resolution is safe here.** The PR #8 plan asks that the first
consuming socket must not choose the interpretation differently per backend
(its T1). Late resolution is safe for two reasons. First, every leaf already
denotes ONE function before any operation applies: an image leaf has a fixed
decode (R15, §2.6), so no slot reinterprets its bytes. Second, the only
implicit conversion left, `Colour → Scalar`, is a LINEAR map `L`.

*Revised after the PR #9 review.* The first draft let the slot choose the
decode. Decoding is not linear, so one named image then denoted two functions
(byte 128 reads ≈ 0.216 through sRGB and ≈ 0.502 as data), and the argument
below failed across that difference. Moving the decode into the leaf repairs
it: the argument now applies only to decoded values, where it holds. A linear map commutes with every
module operation:

```
L(mix(a, b, m)) = mix(L a, L b, m)
```

So it does not matter whether a backend reduces before or after mixing. The
result is the same. The grey embedding `g` is linear too, so the same argument
covers the other direction. A non-linear operation (`smoothstep`) fixes `Scalar` at its
own node (rule 1), so no non-linear operation ever sits above an unresolved
payload. That is the condition that makes late resolution well-defined, and the
checker enforces it by rule 1.

### 2.6 The image leaf

An image file is a grid of samples, not a function. To be a texture it needs a
**reconstruction**: a fixed rule that gives a value between the samples. The
rule must be part of the denotation. Otherwise "the exact function the realizer
samples" (the resolution-invariant plan) is not defined for an image leaf.

- **Reconstruction (R6, ratified):** a property of the image leaf, with a
  default. The default is bilinear with repeat wrap, which the glTF sampler and
  Blender's default image node both use. The first other value is nearest, for
  discrete data (a label map, an ID mask, pixel art), where bilinear invents
  values the data does not hold. Cubic may follow. The spelling (a provisional
  `filter:` key on `texture(image: …)`) waits for step 1's cheatsheet review.
  Both frontends implement each filter identically.
- **Minification is not reconstruction.** Mipmaps, trilinear and anisotropic
  filtering, and the bake resolution decide how well a realizer approximates
  the function when many texels fall in one screen pixel. They do not change
  the function, so they are export settings with the target profiles. glTF
  offers only `NEAREST` and `LINEAR` magnification, so a profile lowers a
  `cubic` leaf by a higher-resolution bake and reports it.
- **Decoding (R15, ratified):** a property of the leaf, never of the slot.
  `srgb` decodes the bytes through the sRGB curve into the working space
  (§2.9); `linear` reads them as data. Either way the leaf denotes one function
  `UV → ℝ³`, and the slot then reads that triple as a colour or reduces it by
  `L`. The spelling of the setting is open.
  - **Elaboration when the setting is absent.** The checker looks at every use
    of the leaf's value IN ITS OWN FILE. All uses at colour slots → `srgb`. All
    uses at scalar slots or in scalar-demanding operations → `linear`. Uses of
    both kinds → an error at the leaf that names the setting to add. No use in
    its own file (a value a library exports) → `srgb` by DEFAULT.
  - **The defaulted decode is guarded (amended 2026-10-19).** A use of an
    imported image leaf whose decode was DEFAULTED — neither stated nor
    inferred — at a scalar slot, or in a scalar-demanding operation, is an
    ERROR in the importing file, not a warning. The error names the setting to
    add at the library. Reason (the second PR #9 review): moving a working
    `linear` roughness image out of an asset and into a library would
    otherwise change its pixels with only a `W-`. With the guard, that
    refactor fails loudly until the library states `linear`, and then the
    pixels are the same as before the move. A colour use of a defaulted leaf
    is not guarded, because `srgb` is what it reads.
  - The inference is per file so that a library's value never changes meaning
    with its importer.
  - A named image reused across sockets therefore has one meaning or an
    explicit setting. §13 has the fixture.
- **Reduction to a scalar:** ONE linear law, `L`, the luminance of the
  working space (R3, ratified; §2.9 defines `L`). Today three implementations
  disagree:

  | Where | Law |
  |---|---|
  | op-sem (around line 861) | luminance |
  | `render.py::_tex_scalar_socket` | `RGBToBW` (luminance) of sRGB-DECODED bytes — no image sets a colorspace |
  | `texbake.rs::bake_mr` | mean of RGB |
  | PR #7 (unmerged) | mean of raw bytes, no decode |

  For a mid-grey byte (128), the Blender reference reads ≈ 0.216 and PR #7
  reads ≈ 0.502. This disagreement exists today, before any composition. A
  mask is a scalar read of an image, so masks cannot ship until R3 is ruled.

  **Diagnosis: one defect and one convention choice.** The table mixes two
  separate questions.

  1. *Decode — a defect in the reference.* An 8-bit image file stores colour
     sRGB-encoded, and stores data (roughness, height, a mask) as plain linear
     values. Blender decodes every image as sRGB unless its colorspace is set
     to Non-Color, and `render.py` never sets it (it calls
     `bpy.data.images.load` and nothing else). So the reference reads a data
     image as if it were colour: byte 128 is 0.502 as data and
     `((0.502 + 0.055) / 1.055)^2.4 ≈ 0.216` after the sRGB curve. The glTF
     specification, Blender's own documentation and every PBR tool agree that
     data maps are linear. This is not a convention dispute. The reference is
     wrong, and it is wrong for every image on `roughness:`, `metallic:` and
     `normal:` today. The four corpus assets with `image:` textures do not use
     one on a scalar channel, which is why no gate saw it.
  2. *Reduction — a real choice between conventions.* Once the bytes are
     linear, a colour image on a scalar slot still needs one number per
     texel. Luminance (`0.2126 R + 0.7152 G + 0.0722 B`), the mean, and a
     single named channel (glTF's own choice: G for roughness, B for metallic)
     are all in use. They agree on a grey image and differ on a coloured one.
     The op-sem chose luminance. `texbake.rs::bake_mr` chose the mean, and its
     comment says Blender takes the mean. That describes an implicit
     colour-to-float socket conversion, which this code path does not use:
     `render.py` wires an explicit `RGBToBW` node, which is luminance.

- **Alpha** is a fourth channel of the image. It is not the mask of a layer and
  not material `alpha`. Phase 1 does not read it (§11 R4).

### 2.7 The existing surface is already this algebra

The present `texture(...)` arguments are instances of the operations above.
The `texbake.rs` pattern table states each pattern as "base → accent by" a
scalar function, and states `range:` as "the `[lo, hi]` remap the reference
applies ONCE at the texture output". So:

```
texture(pattern: P, scale: s, colors: [a, b], range: (lo, hi))  = remap(mix(a, b, p_P,s), lo, hi)
texture(pattern: P, scale: s,                 range: (lo, hi))  = remap(p_P,s, lo, hi)
remap(t, lo, hi)                                                = lo + (hi − lo)·t
```

`p_P,s : UV → [0,1]` is the pattern's scalar field: the `f` in each arm of
`texbake.rs::sample`, which ends in `mix3(spec.base, spec.accent, f)`.

**Defaults (R14, ratified).** With colours and no `range:`, the range is
`(0, 1)`, which is the identity. With no colours and no `range:`, the range is
the pattern's DEFAULT RANGE: `(0, 1)` for `noise` and `gradient`, and
`(0.75, 0.18)` for `checker`, `grid`, `dots`, `voronoi` and `wave`. Today's
grey defaults in `spec_from_def` are exactly `mix(0.75, 0.18, p) =
remap(p, 0.75, 0.18)`, so every leaf with no `range:` keeps its look.

**The defect R14 fixes.** The cheatsheet says `range:(lo,hi)` "remaps the
pattern's [0,1] output". All three implementations (`render.py`,
`texbake.rs::sample`, `texture_equiv.py`) instead apply `range:` AFTER the grey
defaults for the five patterns above. So `roughness: texture(pattern: wave,
pitch: 0.006, range: (0.22, 0.4))`, the cheatsheet's own "brushed" recipe,
spans about 0.25 to 0.36, inverted, and not 0.22 to 0.4. A scan of the
compiled corpus wire (2026-10-19) found six such leaves in three files,
mostly on `roughness:` and `normal:` (the first draft estimated ten). Step 0
fixes the code to the cheatsheet and re-baselines those assets as a reviewed
change. RESEARCH records the defect and the fix.

**The raw field needs a constructor.** A mask wants `p` itself, and no
`texture(...)` spelling gives it for the five patterns: their default range is
not `(0, 1)`. The PR #9 review found that the first draft's §13 equivalence
used such a leaf as a mask, and was false. So the sort has a constructor whose
denotation is `p_P,s` (for example a `pattern(wave, scale: 8)` head; the
spelling waits for step 1's cheatsheet review). With it the equivalence holds:

```
texture(pattern: wave, scale: 8, colors: [a, b])  =  mix(a, b, mask: <the raw wave field at scale 8>)
```

`texture(pattern: wave, scale: 8, range: (0, 1))` is the same raw field after
R14, so the constructor is a convenience, not a new power. It is the spelling
an author reaches for when the intent is "a mask".

`remap` here is the same function as the Ease `remap` in `aitna/easing.py`
(`Ease(lambda t: lo + (hi - lo) * e(t))`). It is the same meaning on another
sort, so one name is correct by the "one word, one meaning" rule. The review's
worry about a collision with the Ease `remap` disappears: it is a sort
overload of one meaning, not a pun. Compare `add`, which today is only a
did-you-mean hint for `union` (`Checker._ALIASES`) and which a texture `add`
would give a second meaning.

This is the coherence test the sort must pass. The sort adds no new idea to the
existing texture vocabulary. It names the structure the vocabulary already has,
and it lets an author reach that structure with values instead of with keyword
arguments. The leaf record stays the canonical form of a leaf, so every
existing asset keeps its wire bytes except the version header (§8) and the
key rename (§2.8).

### 2.8 The `colour` key rename (R10)

The rename is one word with one spelling across the whole language: the sort
`Colour`, the material key `base_colour:`, and the texture key `colours:`.

- **Hard switch, no alias.** Accepting both spellings would make two words for
  one meaning. The old keys become unknown keys.
- **The refusal names its fix.** The checker already has did-you-mean
  machinery (`Checker._ALIASES`, `_BUILTIN_HEADS`). An old key gets `E-ARG`
  with the exact replacement: "`base_color` is spelled `base_colour`". This
  matters more than for a typical rename. An authoring agent's prior favours
  the American spelling, so it will write the old key often, and the message
  must turn that into a one-edit repair. The authoring eval
  (`aitna-eval` skill) measures how often it happens after the rename.
- **The wire renames too.** `MaterialDef.base_color` and `TextureDef.colors`
  are wire field names. The IR 4.0 bump (§0) covers the rename, so the source
  word and the wire word stay the same word.
- **Prose follows.** The spec, the cheatsheet and the diagnostics already write
  "colour" in prose. Identifiers in code (`two_tone`, `base`, `accent`) do not
  name the key and need no change. Code identifiers that DO name the key
  (`base_color` fields in `geo.py`, `geo.rs`) follow the wire.
- **Blast radius, measured 2026-10-18:** 329 `.aitna` files hold
  `base_color` or `colors:` (155 of them are the verbatim corpus copies that
  `gen_conformance.py` regenerates), 28 Python/Rust/JS/TS source files, and 21
  post-freeze wire goldens. The rename is mechanical, so one scripted commit
  does it, and the goldens re-gold in the same commit as the 4.0 header.

### 2.9 Colour spaces, luminance, and HDR

R3 chose luminance, and asked that the law stay open to other colour spaces,
HDR among them. The way to do that is to separate three things that today's
code merges.

1. **The working space** is the one space where all `Colour` arithmetic
   happens. It is a spec constant: scene-linear, with stated primaries and
   white point, and UNBOUNDED. Today it is linear Rec. 709 primaries with a
   D65 white, which is the space `texbake.rs` computes in and the space Blender
   calls scene-linear by default.
2. **An input transform** at each leaf takes the leaf's own colour space into
   the working space. An 8-bit image is sRGB today. A literal tuple is already
   in the working space.
3. **An output transform** in each realizer takes the working space to what
   the target stores: sRGB 8-bit for a glTF `baseColorTexture` (`texbake.rs`,
   `srgb`), floats for an HDR target.

**Luminance is defined by the working space, not by three constants.** For a
working space with primaries matrix `M` (linear RGB → CIE XYZ), luminance is
`Y`, the second row of `M`:

```
L(c) = M₂ · c          for Rec. 709 / D65:  L(r, g, b) = 0.2126 r + 0.7152 g + 0.0722 b
```

The spec states `L` as "the `Y` of the working space", and the three weights
as the value of that rule for today's working space. A change of working space
(for example to ACEScg or Rec. 2020 primaries) changes the weights, and the
source meaning — luminance — stays the same. This is also what Blender's
`RGBToBW` does: it reads the luminance coefficients from the scene-linear
space of its colour configuration. `L` stays linear under any working space,
so the linearity condition of §2.5 still holds.

**HDR needs no change to the algebra.** The `Colour` payload is unbounded, and
none of the operations in §2.3 clamps. Only an output transform to a bounded
encoding clamps, and it is the realizer's step (`texbake.rs::srgb` clamps to
[0, 1] today). A value above 1 already exists in source: `emission` with
`emission_strength`. An HDR target keeps it.

**What is deferred.** Two extension points are named here and not built:

- an input colour-space key on an image leaf, for linear EXR, HDR or wide-gamut
  images (spelling open; `DEFERRED.md` holds the trigger);
- a change of the working space itself.

A grey value reads the same under every working space with a D65 white,
because the luminance weights of any such space sum to 1. Most masks are grey,
so neither extension changes them.

---

## 3. What the sort refuses, and why each refusal follows from §2

| Program | Outcome | Reason |
|---|---|---|
| `0.5 * t` with `t: Texture` | today: types as `Scalar` with no diagnostic (`_inf_Bin` fall-through; `sem.rs` around line 6894) | a pre-existing hole; under the sort it is the ring product, or `E-SORT` until phase 1 ships it (§11 R5) |
| `let w: Texture = 3` | today: accepted (`check_let_ann` does not check `Texture`) | under the sort, `3` lifts to `Texture{Const, Scalar}`, which IS a texture. The annotation check must still run, and refuse `let w: Texture = cube(1)` |
| a `pitch:` leaf and a `scale:` or image leaf in one tree | accepted | one coordinate in two units (§2.4) |
| a `pitch:` leaf under a finish whose mapping is not metric | refused at the `finish` | no constant factor to metres (§2.4) |
| `base_color: 0.5` | `E-SORT`, as today | the number lift happens at operation arguments, not at slots (§2.5) |
| a `Colour` texture on `roughness:` | accepted, reduced by `L` | the slot law (§2.5) |
| `smoothstep` over a `Colour` payload | `E-SORT` | `smoothstep` demands `Scalar` (§2.5 rule 1) |
| `Colour × Colour` before the `Colour` sort | `E-SORT` | §2.3 consequence 2 |
| a `Texture` in a spatial slot (`move by:`, a primitive size) | `E-SORT` | a texture is a function of a surface coordinate; a geometry argument is a value |
| an animated param inside a texture leaf | today: checks clean and is dropped by every realizer (probe: `param k: scale`, `texture(pattern: noise, scale: k)`, `animate k …`) | §7 classifies it |

---

## 4. The channel sorts, and an amendment to the DEFERRED direction

`DEFERRED.md` ("Channel-vector sorts") records Alex's 2026-08-02 direction:
procedural texture generation is "the same language plus the dedicated sorts,
bound inside a specific closure block … the block is merely the BINDING SITE —
the only place a `UV`-sorted sample point or `Color`-sorted value enters scope".

The same entry also says: "The ops ride the SORTS … so the block needs no
operator scoping of its own." These two sentences pull in different
directions once `Texture` is a sort:

- **`UV` belongs only inside the block, by necessity.** A coordinate variable
  exists only where something abstracts over the coordinate. Outside the block
  there is no point to sample at. This half of the direction holds unchanged.
- **`Colour` does not need the block.** The reason to keep `Colour` in the block
  was to keep the Hadamard product away from spatial `Vec`. A `Colour` sort does
  that by itself: a `Colour` is not a `Vec`, so `Colour × Colour` cannot reach a
  position. And `Colour` values already exist outside any block, in every
  `base_color:` slot, as untagged tuples the slot reads.

**Amendment (§11 R1, RATIFIED 2026-10-18):** `UV` enters scope only in the closure block.
`Colour` is an ordinary sort, minted by context the way the numeric kinds are:
an untagged triple becomes `Colour` at a colour slot (`base_color:`,
`emission:`, `colors:`) or under a `Colour`-demanding operation. The
spatial-`Vec` refusal stays exactly as DECISIONS records it ("Do not re-open the
spatial-`Vec` refusal when this lands").

`mix` on two spatial `Vec`s with a scalar `m` is also sound by §2.3 (an affine
combination is basis-free). This plan does not propose it. It records that the
sort design does not forbid it, so a later request does not have to re-derive
the argument.

---

## 5. The closure block is the general constructor

The point-by-point combinators are the **point-free** fragment of the algebra.
The closure block is the **pointful** form: it abstracts an expression over a
`UV`-sorted coordinate and denotes the function. The two forms must denote the
same values. The law that ties them:

```
f(t₁, …, tₙ)  ≡  block over uv: f(sample(t₁, uv), …, sample(tₙ, uv))
```

for every lifted operation `f`. `sample` is a placeholder for whatever spelling
the block uses to evaluate a texture at the bound coordinate. **No spelling is
proposed here** (CLAUDE.md: "A spelling you invent in a plan becomes a spelling
somebody implements"). The block, its spelling, and `sample` are a later
ratification.

What this plan fixes now:

1. The block produces a `Texture{UV, P}`. Its body is ordinary language
   restricted to the payload sorts. A geometry value in the body is `E-SORT`.
2. The combinators and the block compile to the SAME wire node family (§8). A
   block body is an expression tree over one free coordinate. There is no
   callback on the wire and no second evaluator.
3. Each combinator name means the same function inside the block (on payload
   values) and outside it (lifted to textures). One name, one meaning, two
   sorts.

The marks-as-heightmaps consumer (path-layout-and-frieze plan, Part F, open
question F-g) reads a `Texture{UV, Scalar}`. This plan gives it that sort
without the block.

---

## 6. `Material` under the sort

A `Material` is a record of channels. Under §2 each channel is a texture (a
constant is a `Const` texture), so a material is an element of a **product**
of one texture sort per channel. The exact form, with `∅` for an unstated
channel, is below under "Absence is a value".

**Full material `mix`.** A product of modules is a module, componentwise. So
`mix(A, B, m)` on two materials is `mix` on each channel with the same `m`.
This is the only definition the structure allows, which settles the PR #8 plan's
M2 in principle. What the structure does NOT settle is whether a linear mix of
`ior` or `transmission` is the physical behaviour an author expects. That is a
look question (§11 R7). Phase 1 does not offer material `mix`.

**Identity.** A material `mix` builds a new `Material`, so it mints a new `mid`
at its call site, under the existing per-span ordinal rule
(`mint_material_id` in both frontends). A texture combinator returns a
`Texture`, never a `Material`, so it mints nothing and cannot disturb the
`mid` partition. This is why phase 1 is texture-only.

**Absence is a value: `∅` in a channel (amended 2026-10-18).** The first draft
of this section said sparse layering needs a new sort. Alex's review pointed
out that the language already has the value: `∅`, the bottom of the sort order
(op-sem §2; `aitna/types.py`, `EMPTY`). This is correct, and it is simpler.

Today both frontends fill defaults at evaluation (`_call_material`, the
`eval.rs` `"material"` arm), so `material(metallic: 0)` and `material()` are
the same value. Only `emission`, `normal` and `flow` keep `None`. The change is
to stop filling defaults there. Each channel then holds `Pᵢ ⊎ {∅}`, and an
omitted channel holds `∅`:

```
Material ≅ Π (Texture{·, Pᵢ} ⊎ {∅})
```

`material(metallic: 0)` and `material()` become two different values. That is
correct: one says "metallic is 0" and the other says "metallic is not stated".
Absence is part of the value, not a trace of the syntax, so referential
transparency holds. The two values still realize the same, because the
realizer completes each `∅` with the channel default.

**Does `∅` act as null or as identity?** Both, and that is not a conflict.
`∅` already behaves differently under different operations: it is the identity
for `∪` and it absorbs under `∩`. Each operation's own law states what it does
with `∅`. For materials, `∅` always means "not stated", and each operation
names the value that stands in for it:

```
complete(M)ᵢ           = Mᵢ if Mᵢ ≠ ∅, else defaultᵢ             (realization)
mix(A, B, m)ᵢ          = mix(complete(A)ᵢ, complete(B)ᵢ, m)       (full mix)
layer(base, patch, m)ᵢ = baseᵢ                     if patchᵢ = ∅
                       = mix(complete(base)ᵢ, patchᵢ, m)  otherwise
```

So `layer` is `mix` after one substitution: an unstated patch channel takes the
BASE channel, and `mix(b, b, m) = b` for every `m`. Full `mix` and realization
substitute the DEFAULT instead. `∅` is the identity of `layer` on its patch
side (`layer(base, ∅-everywhere, m) = base`), which is the law the PR #8 plan
asks for ("unspecified channels are inherited without blending with
defaults").

**Where `∅` may appear.** Today `∅` inhabits the geometric sorts only
(`SHAPE_SORTS`), as their bottom. This change does NOT make `∅` a member of
`Texture` or of any payload sort. A channel's type is an option type,
`Texture{·, Pᵢ} + {∅}`: a disjoint sum, with `∅` as the marker of the second
summand. So no subtyping and no arithmetic on `∅` follow. The marker stands
only as a whole material channel, and
nowhere inside a texture expression. `∅ + 1`, or a `∅` argument to `mix`, is
`E-SORT`. Without that limit `∅` would need arithmetic laws on every payload
sort, and no consumer needs them. An author omits a channel to get `∅`.
Whether an author may also WRITE `∅` in a channel position
(`material(normal: ∅)`) is §11 R8.

**Wire.** A `MaterialDef` writes every field today. Under the change an
unstated channel writes `null`. The defaults move from the evaluators to the
spec, and each backend applies `complete`. This wire change is part of the
ONE 4.0 release (§8, R16), even though `layer` ships later: nullable channels
cost little to realize, and leaving them out would force a second major. The `mid` rules do not change: `layer`
and material `mix` mint a `mid` at their call site.

`layer` is still not in phase 1. It needs the `∅` channel change and a
motivating asset that a per-channel `mix` with one shared mask does not cover.

---

## 7. Time

A texture expression with an animated param denotes a family `t_τ` over time.
E-ANIM allows this ("Animated params may feed ONLY rigid transforms / material
channels"). The question is how each realizer lowers it.

glTF writes a material channel as `factor ⊙ texture`. So a time-varying texture
lowers exactly when it has the form

```
t_τ = c(τ) · s        (c a time-varying constant, s a static texture)
```

Call this **factorable**. The checker can decide it by inspection of the tree:
every animated param reaches the root only through a `Const` multiplier. A
factorable channel lowers to an animated factor through the existing
material-animation path, on a profile that reads `KHR_animation_pointer`,
after two checks per channel:

- **Capability.** The profile must animate THAT channel's factor. Today GLB
  animates only `emissiveFactor`, the emissive strength and the flow offset
  (`anim.rs`); a factorable `roughness` on such a profile is a snapshot.
- **Range.** glTF clamps `metallicFactor` and `roughnessFactor` to [0, 1],
  and `baseColorFactor` to [0, 1] per channel. When `c(τ)` leaves the range
  over the animation, the lowering reports the clamp; it never clamps
  silently. Every
other time-varying texture lowers to a rest-pose snapshot plus its record in
`extras`. That is the `flow:` precedent ("`flow:` becomes a SNAPSHOT plus its
extras") and the "GLB export lowers per TARGET CONSUMER PROFILE" decision.

**The hole this closes.** Today an animated param inside a texture leaf checks
clean, and no realizer animates it. Blender does not keyframe textures, and GLB
animates only emission, strength and the flow offset. Under §7 the checker
reports a non-factorable animated texture. `W-ANIM-MATERIAL` exists today only
in the realize review (TECH_DEBT, the material-animation entry), not in the
checker. The checker lint reuses that code, so one name covers one fact. The
lint names its silence: make the animation factorable, or declare the snapshot
(the declaration's spelling is part of step 4).

---

## 8. The wire (IR 4.0)

Ruled in §0: a new node tag under a major bump.

- `TextureDef` stays the leaf, with its fields unchanged.
- One new tag carries an operation. Proposed shape:

  ```json
  {"$": "TexOp", "op": "mix", "args": [<a>, <b>], "mask": <m>}
  ```

  An argument is a `TextureDef`, a `TexOp`, a number, or a 3-element array.
- The wire is a TREE. A `let`-bound mask that two channels use appears twice.
  The canonical form is then a function of the value alone, with no node table
  and no allocation order. Bakers hash-cons by the canonical JSON of a subtree,
  so a shared mask bakes once. The bake cache key is that hash. It is never the
  `mid` (the material-identity decision: "a property of the SLOT, not of the
  material").
- No domain field. Under §2.4 there is one domain, and the only unit question
  — whether a tree holds a `pitch:` leaf — is a fact the IR already holds in its
  leaves. The finish record carries the mapping (`uv`), as it does today.
- `IR_MAJOR` becomes 4 in `aitna/ir.py` and `rust/aitna-core/src/ir.rs`. A 3.x
  reader refuses the file at the header, which is the loud refusal the PR #8
  plan asks for.
- **One release boundary (R16, RATIFIED 2026-10-19).** `spec/aitna_asset_ir.md`
  says a reader "accepts any minor" of its own major. So once a 4.0 reader
  exists, every later incompatible change needs a NEW major. The first draft
  of this file let the R10 rename emit 4.0 first, and then added `TexOp`, the
  image decode and filter fields, and nullable channels under the same major.
  An early 4.0 reader would refuse `TexOp`, silently ignore a decode field, and
  misread a `null` channel: the failure §0 rejected. The fix: every
  incompatible wire change ships in ONE commit, the first 4.0 emission:
  1. the R10 key rename (`base_colour`, `colours`);
  2. the `TexOp` node;
  3. the image leaf's `decode` and `filter` fields (R15, R6);
  4. nullable material channels (§6).

  Until that commit, both producers emit 3.x. Work on the four parts may land
  earlier behind a development switch that is off by default, and no golden
  records a 4.0 file before the release commit. The wire goldens re-gold ONCE,
  in the release commit, as a reviewed change (CLAUDE.md: "Golden files are
  contracts").
- **After 4.0.** A later incompatible addition (for example a new `TexOp`
  operation for the `Colour` sort) takes a new major, under the same contract.
  A "must-understand" feature list in the header would let such additions ride
  a minor; it is not part of this plan (§11 R17).
- The structured wire hash keeps the material sub-tree separate, so a texture
  edit still invalidates only the appearance bake.
- Each `TexOp` carries its `source_ref`, as other IR nodes do, so a tool can
  map a node back to its source span (§8.4).
- **Two hashes.** The SEMANTIC hash of a subtree is the hash of its canonical
  JSON with every `source_ref` removed: two equal expressions written on
  different lines hash the same. The wire still carries the `source_ref`. The
  bake cache key (§8.3) starts from the semantic hash and adds what the
  expression does not hold.

### 8.1 GLB lowering

A realizer evaluates each channel's tree after the mapping (§2.2) and writes
the glTF slots as follows. This is the lowering for the `generic` profile;
other profiles may keep more (the target-profile decision).

| Channel | glTF slot | Encoding |
|---|---|---|
| `base_colour` | `baseColorTexture` × `baseColorFactor` | sRGB 8-bit (the output transform of §2.9) |
| `metallic`, `roughness` | ONE `metallicRoughnessTexture`: G = roughness, B = metallic | linear 8-bit. Both channels bake on one texel grid of one mapping, so a shared mask lines up in G and B |
| `normal` | `normalTexture` | the composed `Scalar` height tree, baked, then converted to a tangent-space normal by finite differences. Heights add before the conversion; two normal maps never add |
| `emission`, `emission_strength` | `emissiveTexture`, `KHR_materials_emissive_strength` | sRGB 8-bit, strength as the extension's factor |

- A channel whose tree is `Const` writes a factor and no texture. A factorable
  tree (`c · s`, §7) writes the static `s` as the texture and `c` as the
  factor.
- **The normal conversion must not depend on the bake resolution.** A finite
  difference divided by the texel size in the mapping's units gives the same
  slope at 256 px and at 2048 px. PR #7 shipped with that defect, and it is
  fixed in PR #7 before merge: both bakes now compute `BUMP_GAIN · dh/du` per
  UV unit (`texbake::normal_rgb`). The gain is per UV unit, not per metre; the
  metric version waits for `E` (TECH_DEBT, the `normal:` entry).
- **Leaves at different resolutions.** The baker samples every leaf through
  its reconstruction filter (R6) at the bake grid's coordinates. It never pairs
  pixels by index. A 1024 px PNG mixed with a procedural baked at 2048 px is
  therefore well-defined.
- **The semantic record always ships.** Each channel's tree goes into
  `extras.aitna_texture.<channel>`, which extends today's record of a
  procedural leaf there (TECH_DEBT, "The GLB writes SCALAR PBR only"). The
  record is a DESCRIPTION of the recipe and its provenance, not a
  self-contained rebuild (revised 2026-10-19). The GLB embeds the baked
  composite maps, not the leaf images, so a path leaf appears in the record as
  its path plus the content digest of the bytes the bake read (§8.3). A
  consumer can rebuild the expression only when it can fetch leaves that match
  those digests. An inline `data:` leaf is already inside the record.
- Image alpha is not read in phase 1 (R4), so the writer does not derive
  `alphaMode` from a texture.

### 8.2 Scene budget and atlases

The static-merge and scene-budget plan
(`agent-plans/2026-08-18-static-merge-and-scene-budget-export.md`) packs many
parts into one material and one atlas. The texture expression fixes where its
bake falls in that pipeline:

1. resolve each part's mapping (its UVs);
2. bake each channel's tree to a raster per material slot, keyed as in §8.3;
3. pack the atlas and choose the mip levels under the budget;
4. merge the meshes.

The atlas groups by material identity (`mid`) and render flags, never by
equal pixels, so two authored materials stay two even when their bakes match.
No step bakes per triangle. A merge keeps each member's material identity in
its record.

### 8.3 Bounds, performance and security

Every bound below is a refusal with a source location, or an export report. A
bound is never a worker out of memory or a silent downgrade.

- **Expression size.** The checker refuses a tree deeper than a spec constant
  or with more nodes than a spec constant. Step 1 sets both from the corpus
  maximum with a margin. A recursive tree cannot occur: `let` bindings do not
  recurse.
- **Image decode.** A leaf image has a pixel-count cap and a byte cap (PR #7
  caps the size at 4K). An inline `data:` URI counts toward the byte cap. A
  decode failure is the existing loud magenta marker plus a diagnostic, never a
  flat colour.
- **Image paths.** A path resolves relative to the source file, the rule
  library imports already use ("Resolution is relative to the importing
  file", cheatsheet). PR #7 adds the same rule to the native exporter.
- **Bake cost.** One bake costs about (texels) × (nodes after sharing). Bakers
  hash-cons subtrees, so a shared mask costs once per slot.
- **The bake cache key** (revised after the PR #9 review) holds every input
  that changes the output pixels:
  - the semantic hash of the channel's tree (§8, no `source_ref`);
  - the CONTENT digest of every path image the tree reads, because the bytes
    of a file can change while the path does not (an inline `data:` URI is
    already inside the semantic hash);
  - the elaborated decode of each image leaf (R15) and its reconstruction
    filter (R6);
  - the param binding the tree was evaluated at;
  - the working colour space (§2.9);
  - the mapping: the `uv` mode AND the identity of the region's actual UVs,
    with the region extent `E` when a `pitch:` leaf is present;
  - the channel's slot, which decides `L` or `g` and the output encoding;
  - the output encoding, the target profile and the resolution.

  It never includes the `mid`. A test in §13 changes each input once and
  checks that the key changes.
- **Budget.** An export has a total bake budget in texels. When the budget
  forces a lower resolution, the export report says which slots and by how
  much. No bake escalates without bound.
- **WebAssembly.** The browser build bakes in the same single-threaded wasm
  module as the rest of the realizer. The caps above are what keep it inside
  the module's memory, so the caps are the same in the browser and the native
  CLI.

### 8.4 Editor integration

The IDE edits source, not a shader. The face-paint and material tools write
ordinary Aitna.

- A structured edit that builds a `mix` writes the expression in source. When
  the same mask is used twice, the edit binds it with `let` and references it
  by name, so the source states the sharing that §1.1 depends on.
- An edit keeps every `let` the expression references, and it never serializes
  a texture tree into an opaque string.
- The IDE maps a selected node back to source through its `source_ref`
  (§8). No identity depends on a Python object or a Rust allocation.
- Checker-gated structured edits (the static IDE plan) gate a texture edit by
  the same payload and slot rules as typed source.

---

## 9. Compatibility with existing and planned features

| Feature | Status | Effect |
|---|---|---|
| `texture(...)` leaf, `colors:`, `range:` | EXISTING | unchanged; §2.7 shows each is an instance of the algebra |
| `finish` targets, specificity, `finish … with:[…]` cycling | EXISTING | unchanged; a texture is a channel value, and the mapping law acts inside one finish |
| Flush decals | EXISTING | defined by the law: a decal finish has its own mapping, so a mask composed for the host samples in the decal's frame. Host-aligned wear on a decal needs a mapping option, which is §11 R9. Decal order does not change |
| Material identity (`mid`) | RATIFIED | untouched by texture combinators; a material `mix` mints at its call site (§6) |
| E-ANIM | RATIFIED | holds; §7 adds the factorable classification |
| Target consumer profiles | RATIFIED | §7 is a per-profile lowering; the semantic record always ships |
| Resolution-invariant denotation | RATIFIED (north star) | holds: the wire carries the function; §2.6 adds the reconstruction rule an image leaf needs |
| Numeric sorts | RATIFIED, Part 4 open | the payload law reuses its slot-reading rule; a mask is `Ratio`. `Ratio` is not range-checked as a value, so the mask range is a documented clamp-free fact: `mix` extrapolates outside [0, 1] |
| `Colour` / `UV` channel sorts | DEFERRED | §4 designs them, with one amendment to the direction (R1) |
| Closure block | DEFERRED | §5 fixes its denotation and its equivalence with the combinators; its spelling stays open |
| Value-returning `map` | PLANNED, unratified | no special case. A `map` that returns a `Texture` becomes legal when that plan ships its codomain law |
| Named `derive` | reference SHIPPED, port pending | that plan excludes `Texture` "until each has a portable value law". §2 is that law; admitting `Texture` to `derive` is a later step in that plan |
| Library imports, `fn` | EXISTING | a texture is an ordinary value. Add each new head to `_OPERATOR_HEADS`, so a library `fn mix` earns `W-SHADOW-HEAD` |
| PR #7 (texture bake, PBR export) | MERGED 2026-10-19 | it reduces by luminance (R3); its bump-to-normal bake is the realizer for a `Scalar` tree on `normal:` |
| Instances, stamper copies, joint poses | EXISTING; only joint poses meet R13 today | the texture rides the part's object space (R13, §2.4); a placement moves and scales the grain with the geometry; a pose changes no bake. Both realizers bake instances, seats and stamp copies before the mapping (§12.1); R18 proposes the fix |
| Static merge and scene budget | PLANNED | bakes fall after UV resolution and before the atlas (§8.2) |
| `normal:` as bump height | EXISTING | a `Scalar` texture at a `Scalar` slot; no `Height` payload and no `add_height` head are needed. A sum of heights is the ring `+` |

---

## 10. Answers to the PR #8 plan's open questions

| Question | Answer here |
|---|---|
| T1 payload inference | §2.5: slot reading, with the linearity condition enforced by rule 1 |
| T2 grayscale | §2.6 and R3 |
| T3 `range:` | leaf-local, as today; whole-tree `remap` is the Ease `remap` meaning (§2.7) |
| T4 physical mixing law | §6; a look question, R7 |
| T5 colour space | §2.6: decode at the leaf by slot; all arithmetic in linear RGB; encode at realizer output only |
| T6 opacity | not in phase 1 (R4) |
| T7 bounds | §3; the payload rules and the metric check at the finish give each failure a source location |
| U1 coordinate information | §2.2 and §2.4: a texture is a function of one 2-D coordinate, which the finish's mapping supplies. A `pitch:` leaf asks for that coordinate in metres, so it needs a metric mapping. For the U1 example: a shared mask under `uv:box` and under a metric cylinder `uv:chart` is well-defined in both; under a non-metric chart, a `pitch:` leaf is refused at the finish |
| I1 presence | answered NO on both frontends; §6 makes absence the value `∅` per channel |
| I2 DAG names | §8: canonical subtree hash; no pointers, no allocation order |
| W1 wire | ruled (§0) |
| M1 `layer` | §6: `∅` channels; `layer` is `mix` with the base substituted for an unstated patch channel. Not in phase 1 |
| M2 material `mix` | §6: defined by the product structure; not in phase 1 |

---

## 11. Rulings needed

| ID | Question | Recommendation |
|---|---|---|
| **R1** | Amend the DEFERRED direction: `UV` only in the block; `Colour` an ordinary contextually minted sort | RATIFIED 2026-10-18 (§0) |
| **R2** | Ratify the sort as §2.0 states it: the denotation (§2.1), the mapping law (§2.2), the one domain with frequency units (§2.4), and the payload and slot law (§2.5) | RATIFIED 2026-10-18 |
| **R3** | The reduction law for a colour image on a scalar slot | RATIFIED 2026-10-18: luminance of the working space (§2.9). The DECODE half was never a choice (§2.6) |
| **R4** | Image alpha in texture expressions | not in phase 1; a later explicit channel selector |
| **R5** | Spell the ring product as `*` (lifted) or as a named head | RATIFIED 2026-10-18: `*`. Until step 2 ships it, `*` on a `Texture` is `E-SORT`, which closes the present hole |
| **R6** | The reconstruction filter for an image leaf, and whether it is an export setting | RATIFIED 2026-10-18: reconstruction is per leaf, default `linear`, `nearest` next, `cubic` later; minification and bake resolution are export settings (§2.6) |
| **R7** | Whether material `mix` ships, given `ior`/`transmission` | not until an asset needs it; REOPENED 2026-10-21 — `2026-10-21-composed-surface-appearance.md` §9, ruling S8 |
| **R8** | Material absence | RATIFIED: `∅` per channel (§6, 2026-10-18); an author omits the channel, with no source spelling for `∅` (2026-10-19) |
| **R9** | A decal mapping that samples in the host's frame | DEFERRED; trigger: the first asset that wants wear across a decal |
| **R11** | The slot law: convert or refuse | RATIFIED 2026-10-18: convert both ways (`L`, `g`); `E-SORT` only where no conversion exists (§2.5) |
| **R12** | Solid textures (`ℝ³ → P`), procedural or voxel-sampled | DEFERRED (§2.4); REOPENED 2026-10-21 by the render-parity measurement — see `2026-10-21-composed-surface-appearance.md`, rulings S1–S4 |
| **R13** | Scaled instances under `pitch:`: object space or scene space | RATIFIED 2026-10-18: object space; placement carries the grain, modelling operations do not (§2.4) |
| **R16** | The 4.0 release boundary | RATIFIED 2026-10-19: all incompatible wire changes in ONE first 4.0 emission; 3.x until then (§8) |
| **R17** | A must-understand feature list in the IR header, so later incompatible additions can ride a minor | OPEN; not needed for 4.0. Until it exists, a later incompatible addition takes a new major |
| **R18** | How a realizer tells placement from modelling (R13 needs it; §12.1 found neither frontend can) | RATIFIED 2026-10-19: a `"place": true` mark on `Xf` and a texture-space position per vertex, shipped in the 4.0 release commit (§12.1) |
| **R10** | The sort is `Colour`, but the source keys are `base_color:` and `colors:` | RATIFIED 2026-10-18: rename the keys to `base_colour:` and `colours:`, hard switch, with a did-you-mean refusal (§2.8) |

---

## 12. Work breakdown

**Step 0 — close the holes that exist today (no new syntax).**
- `range:` on a colourless pattern remaps the raw field (R14). Fix
  `render.py`, `texbake.rs::sample` and `texture_equiv.py` together, and
  re-baseline the affected corpus assets as one reviewed change.
- `*`, `+`, `-`, `/` with a `Texture` operand → `E-SORT` in `_inf_Bin` and in
  `sem.rs`.
- `check_let_ann` (both frontends) checks `Texture` and `Material` annotations.
- An animated param that reaches a texture leaf → `W-ANIM-MATERIAL`.
- R3 luminance on the Rust side LANDED with PR #7 (`texbake::luminance`, used
  by every scalar read and both normal bakes). `render.py` already reduces by
  luminance; only its decode remains (the item below).
- Rust reads a bound `colors:` list (today it reads only a literal `[…]`).
- `render.py` decodes data images as linear (§2.6, the decode defect).
  Setting Non-Color on the loaded image is NOT enough (the second PR #9
  review): `render.py::_load_image` calls `bpy.data.images.load(path,
  check_existing=True)`, so every leaf that names one file shares ONE image
  datablock, and `colorspace_settings` belongs to that datablock. Setting it
  for a scalar use would change a colour use of the same file, in an order
  that depends on traversal. The fix: cache image datablocks by
  `(resolved content, decode)`, so one file used both ways loads as two
  datablocks, each with its own colorspace. In step 0 the decode still comes
  from the slot; step 1 replaces that with the leaf's own decode (R15) and
  keeps the same cache.

**Step R10 — the `colour` rename (§2.8).** The source codemod, the checker's
did-you-mean refusal and the spec text may be prepared at any time, but the
rename SHIPS in the 4.0 release commit (§8, R16), because the wire field names
change with it. The op-sem, the asset IR spec and the cheatsheet change in
that commit.

**Step 1 — the sort, with `mix` only.**

*Prerequisite: an implementation survey of both frontends* (the PR #9 review,
clarification c). It must answer, from the Python and the Rust code:
- in which space each realizer computes the box projection — the part's object
  space or the placed asset space (R13 needs object space);
- whether the IR tells placement transforms (instances, stamper copies, joint
  poses) apart from modelling operations, which R13 also needs;
- where each frontend would compute the region extent `E` for a metric
  mapping.

The survey's findings go into this file before the build starts. If either
frontend lacks a needed distinction, that work is part of step 1.

- The `Texture{D, P}` facets, the payload rules, the slot law, and the
  metric-mapping check at the finish, in both checkers.
- `mix(a, b, mask: m)` in both evaluators. The slots are `base_color`,
  `roughness` and `metallic`.
- `normal:` and `emission:` refuse a composed tree until their realizers exist:
  Blender ignores a textured `emission`, and GLB writes no `normal` on main.
- The IR 4.0 `TexOp` node, a Python and Rust round trip, and the header re-gold.
- `texture_equiv.py` evaluates trees and image leaves, with the `linear` and
  `nearest` reconstruction filters.
- The raw pattern-field constructor (§2.7) and the image decode elaboration
  (R15).
- The cheatsheet section "Materials & textures" gains `mix`, the slot law and
  the `pitch:` rule.

**Step 2 — the ring operations.** Lifted `*` and `+` (R5), `smoothstep`,
`remap`, `clamp`. Each one is a line in the per-sample evaluator and a row in
the payload table.

**Step 3 — `Colour` sort and the closure block,** after R1. A separate
ratification for the spelling.

**Step 4 — time.** The factorable classification and its lowering (§7).

**Milestone L — sparse material `layer` (DEFERRED, tracked).** The PR #8
request includes masked material layering as an ergonomic goal, so it stays a
tracked milestone, not an unscheduled idea (the PR #9 review's scope note).
It compiles to per-channel `mix` with one mask (§6). Entry criteria, all three:
1. the `∅` channel change of §6 has shipped in both frontends, with IR 4.0;
2. step 1 and step 2 have shipped;
3. a real asset in the corpus or an eval round shows per-channel `mix` to be
   measurably worse to author — for example, the same mask repeated across
   four or more channels of one material, or an author-feedback report.

Acceptance: the sparse-presence test in §13 passes in both frontends.
`DEFERRED.md` holds the same entry. Full material `mix` (R7) is not part of
this milestone.

**Roadmap, after step 4 — solid textures (R12, DEFERRED).** This is the
strongest composition case the sort enables, so it stays on the roadmap and
not only in `DEFERRED.md`. An author declares the STOCK once: one block of
wood, with an origin, an orientation and a scale. The geometry is then carved
from it by any operations. Every face — flat, curved, or exposed by a
`difference` — shows the grain the block holds at that point, with no
per-face authoring. That is the denotative claim at full strength: the source
states what the part is made of, and the appearance of every face follows from
it. The domain is defined in §2.4, and the entry in `DEFERRED.md` holds the
design notes and the trigger.

### 12.1 Step 1 survey findings (2026-10-19)

The survey read both frontends against the three questions above. Both give
the same answer to each, so the gaps are shared, not a divergence.

**Q1. Where the box projection is computed: in the PLACED asset space, not in
object space.** Both realizers bake every transform into the vertices before
the mapping reads them.

| Realizer | What it does | Where |
|---|---|---|
| Python (Blender) | `realize` recurses `Xf` as `realize(child, mat @ g.mat)` and bakes; each part becomes one object with an identity matrix. Box mode reads Blender's `Generated` coordinate, the bbox of that baked mesh; `pitch:` reads `Object`, which equals asset space | `realize.py` (`realize`, `realize_parts`), `render.py::_tex_color_socket` |
| Rust (GLB) | `realize_value(&p.geo)` meshes the part with its placement `Xf` layers inside; `texbake::box_uv` normalizes each axis by the bbox of that placed mesh and drops the dominant normal axis | `aitna-wasm/src/realize.rs` (`TEXCOORD_0`), `texbake::box_uv` |

Consequences, each verified in code:
- A joint pose is the ONE placement that stays out of the vertices. Blender
  parents the mesh under a joint Empty; the GLB writes the rest pose on the
  node tree. So a pose already carries the grain, as R13 says.
- An instance, an attach seat and a stamper copy are baked. A plain stamp
  (`ring … of {…}`, `place`) is ONE mesh with ONE bbox in both frontends
  (`G.Group(items)`, `Geo::Group`), so the grain stretches across the whole
  array and each copy shows a different window of it.
- `pitch:` is metric in Blender (an `Object` coordinate) and NOT metric in
  the GLB: the bake rasterizes one tile over the normalized box span, so
  `pitch: p` gives `1/p` repeats across the region (TECH_DEBT, "`pitch:` on a
  box projection"). FIXED 2026-10-19: a `pitch:` leaf bakes a seamless metric
  tile, and the GLB adds a metric UV set per tile length. The metres are still
  measured in the placed mesh, which R18 changes to `p_tex`.
- `uv:triplanar` and `uv:generated` have no realizer. The checker accepts them
  (`UV_MODES`); both realizers branch only on `chart` and treat every other
  mode as box. A whole-part finish is always box. FIXED 2026-10-19 for image
  leaves (the only leaves the modes change): `generated` samples FLAT,
  `triplanar` a blended BOX; the GLB writes triplanar as box and reports
  `W-UV-TRIPLANAR`.
- Chart UVs (both frontends) are fitted to the placed mesh and normalized by
  one span: `max(u-range, v-range)` on a flat face, `2π·r_mean` on a
  cylinder wall. They are square and not metric.

**Q2. Placement versus modelling in the IR: not distinguishable.** A
`|> move`/`|> scale`/`|> rotate`, a stamper copy and an attach seat all lower
to the same `Xf { mat, child }`; a boolean is `Op`. The partial signals:
- `JointNode` (pivot, axis, rest) keeps the joint pose fully separate.
- `Group.stamps` holds the per-copy maps, but only for a RIGGED stamp; a plain
  stamp records none.
- `PartNode.instance`, `attach_parent` and the instance and attach `EdgeRec`
  kinds say THAT a part was placed, not by which matrix. The attach seat
  matrices (`graph.world_attach_mats`) never reach the wire.
- `InstanceRecord` holds the copy pose, but it is opt-in and "never reaches
  the default wire" (`aitna_asset_ir.md`).
- Naming trap: `PartNode.placement_*` and `scale_kind` describe the part's last
  authored `|> move`/`|> scale` literal, for IDE rewrites. Under R13 those are
  MODELLING operations, although the field is called "placement".

**Q3. The region extent `E`: computed nowhere on the finish path, but the
function exists.** `surface_chart` returns a `Chart` with `E_u`, `E_v` and a
`metric` flag in both frontends (`aitna/bpy/chart.py`, `aitna-core/src/
chart.rs`): metric for a flat face, a cap and a cylinder wall (`E_u = 2πr`,
`E_v = h`), not metric for a cone or a sphere. `Chart.transformed` scales `E`
by the `Xf`, so today a `|> scale` changes `E`, as R13 wants, and so does a
placement, which R13 does not want. Neither `render.py` nor `finish.rs` calls
`surface_chart`; both re-derive a span from the baked mesh.

**R18 (RATIFIED 2026-10-19): a placement tag on `Xf`, and a texture-space position
per vertex.**
- The evaluators mark each `Xf` they make for a placement: the instance pose
  (`pose_geo`), the attach seat, and the stamper copy map (`_apply_mat(val, m)`
  in the stamp loop). A modelling pipe stays unmarked. On the wire the mark is
  `"place": true` on the `Xf`, written only when true.
- A realizer walks the geo with TWO matrices: `M`, the full transform, as
  today, and `M_tex`, which skips every placement `Xf`. Each vertex gets its
  position `M·p` and a texture-space position `p_tex = M_tex·p`, the part's
  object space after its modelling operations. A merged plain stamp then gives
  every copy the same `p_tex`, so the copies show identical grain.
- Every mapping reads `p_tex`: the box projection (metric, no bbox
  normalization under `pitch:`), the chart fit, and `E`. `E` is the bbox of
  `p_tex` per axis for box, and `Chart.E_u`/`E_v` evaluated on the unplaced
  geo for chart.
- A placement scale then reaches the grain through the vertex positions only:
  a scale-2 copy has the same `p_tex` on a mesh twice the size, so it shows
  twice the grain (§13).
- Wire: the mark is ignorable, and a reader that ignores it renders as today,
  so it could ride a 3.x minor. R16 puts it in the 4.0 release commit anyway,
  because it re-golds every IR file with an instance or a stamp, and one
  re-gold is cheaper to review than two.
- The metric UV sets of 2026-10-19 (`MetricSets` in `aitna-wasm`) read the
  box-projected metres of the placed mesh. Under R18 they read `p_tex`
  instead; the tile and the UV-set machinery stay as they are.

### 12.2 Step 1 progress (2026-10-19, overnight build)

Each item below is on branch `ccr-b066933e-ni95f4` (PR #10). The wire items
were built behind a development switch (`aitna/ir4.py`, `aitna_core::ir4`)
and then RELEASED together as IR 4.0, which deleted the switch (R16).

| Item | State |
|---|---|
| The development switch; the 3.x lowering at the wire writers (`ir4::wire_value`, `geo_to_json`) | DONE |
| `pattern(<kind>, scale:/pitch:)`, the raw field (§2.7) | DONE, both frontends; no wire change |
| R18: `Xf.place` at the instance pose, the attach seat and the stamper copy | DONE, both evaluators; Python and Rust mark the same nodes (ir_equiv 418 with the switch on and off) |
| R18: `p_tex` in the realizers | DONE in Rust (a per-triangle map layer carried through every mesh op and the kernel boolean; the GLB UV sources read it). Blender: a point attribute `aitna_tex`, UNRUN. The chart fit and decals still read placed positions (TECH_DEBT) |
| `∅` material channels and `complete` (§6) | DONE, both frontends |
| `decode:`/`filter:` and the R15 elaboration, with the cross-file guard | DONE, both checkers and evaluators (`texdecode.py`, `texdecode.rs`). The Rust evaluator cannot evaluate an imported texture value yet, so the cross-file guard is checker-only there |
| `mix` with the payload facets (`TexScalar`, `TexColour`, `TexTree`), the slot law, the `normal:`/`emission:` refusal | DONE, both checkers and evaluators |
| The expression size bound | DONE in both evaluators (depth 16, 256 nodes); the static bound is TECH_DEBT |
| The metric refusal at the finish | DONE, both checkers: `uv:chart` on a `conical` or `spherical` surface |
| The per-sample tree sampler, image leaves with both filters and both decodes, a PNG decoder | DONE (`texbake::TexNode`, `png::decode_rgb8`, the `texture_equiv` tree cases). JPEG inside a tree: TECH_DEBT |
| `mix` in the GLB writer and in Blender | DONE in the GLB (one packed G/B grid for a shared mask; the `extras` record with content digests; `W-TEX-UNITS`, `W-TEX-TREE`). Blender node graph UNRUN |
| The 4.0 release: the R10 rename, the switch flip, the re-gold, the 3.x→4.0 migration | DONE in three commits (bd50564 source rename, 5272b69 release, 8260968 docs). Every changed wire golden satisfies `migrate_wire(old) == new` minus the `place` marks and the nulls |

**Codes chosen under the defect-class rule** (DECISIONS, "A diagnostic code
names a DEFECT CLASS"): `E-DECODE` (the decode of an image is not determined
for its uses), `E-TEX-CHANNEL` (a composed texture at a channel that cannot
realize one yet), `E-TEX-METRIC` (a metric frequency under a mapping with no
metric scale); export advisories `W-TEX-DECODE`, `W-TEX-UNITS`, `W-TEX-TREE`.
Each may be renamed in review.

**Judgement calls a reviewer should check:**
- The tree depth counts the leaf as one level: 15 nested `mix` calls over a
  leaf is the deepest accepted chain.
- An attach seat, an instance pose (including a pipe on an instance:
  `foot() |> move(…)`) and every stamper copy are placements. A port anchor
  that is posed is not marked, because nothing textures it.
- A triangle that a mesh op builds itself (a solidify rim, a bevel chamfer)
  takes the texture map of a neighbouring source triangle.
- A packed metallic-roughness texture takes a NEAREST sampler if either image
  leaf in it states `filter: nearest`.

### 12.3 Step 2 progress (2026-10-20)

Each item is on branch `worktree-agent-a20ead0651b3841ff`. The evidence for the
step's priority is round r49 (`aitna/eval/FINDINGS.md`): three of six assets
were valid but wrong because a `noise` mask averages to its middle value.

| Item | State |
|---|---|
| Lifted `*`, `+`, `-` on `Texture` (R5): the payload rules in `_appearance_arith` / `sem.rs::appearance_arith` | DONE, both checkers. `/` and a unary `-` stay `E-SORT` with a hint |
| `smoothstep(t, lo, hi)`, `clamp(t, lo, hi)`, `remap(t, lo, hi)` | DONE, both checkers (`_inf_tex_fn`, `infer_tex_fn`) and both evaluators (`_tex_fn`, `tex_head`); the pipe form `t \|> smoothstep(lo, hi)` in both evaluators |
| The `remap` head on two sorts: an Ease first argument is the Ease rescale, any other is the texture remap | DONE, both checkers; the Python evaluator dispatches on the value |
| `TexOp` `mul`, `add`, `sub`, `smoothstep`, `clamp`, `remap` on the wire; IR 5.0 | DONE. `aitna_asset_ir.md` says a new operation takes a new major, so the wire is 5.0; a 4.0 wire migrates by its header (`migrate_wire`, `AssetIR::migrate`; two frozen 4.0 fixtures) |
| No constant fold | DONE: every number of a texture expression is its own value node in both evaluators; `0.5 * (0.4 * t)` is two `mul` nodes (tests in `test_ring_ops`, `texture_decode.rs`) |
| The per-sample sampler (`texbake::TexNode`, `texture_equiv.py`) | DONE: one variant per operation; 21 new tree cases and two `remap` laws in `texture_equiv` |
| The GLB writer | DONE through `texbake::sample_node`; `tree_const` and `tree_px` read `TexNode::children` |
| The Blender graph (`render.py::_tex_op_socket`) | DONE and RUN: Vector Math for `*`, `+`, `-`, `remap`; Map Range (SMOOTHSTEP) and Clamp (MINMAX) on `RGBToBW`; every node labelled `aitna_tex_<op>`; `test_geo.py::test_ring_tree_nodes`; an EEVEE render shows hard-edged patches |
| The decode elaboration (R15) through the new operations | DONE, both `texdecode` twins: an operand inherits the use of its node, the field of `smoothstep`/`clamp` is a SCALAR use |
| `E-TEX-METRIC`, `W-ANIM-MATERIAL` through the new operations | DONE, both checkers (`k * t` with an animated `k` warns) |
| The cheatsheet: the operations, a hard-mask recipe, scene-linear colour tuples, the `wave` direction, the shared phase of two leaves | DONE |
| The corpus probe `tex_ring_probe` and its goldens | DONE |

**Spellings (each may change in review).** `a * b`, `a + b`, `a - b`;
`smoothstep(t, lo, hi)`, `clamp(t, lo, hi)`, `remap(t, lo, hi)`. The wire
`op` names are `mul`, `add`, `sub`, `smoothstep`, `clamp`, `remap`.

**Judgement calls a reviewer should check:**
- **The field comes first in all three functions.** §2.0 wrote
  `smoothstep(lo, hi, t)` (the GLSL order) beside `remap(t, lo, hi)` and
  `clamp(t, lo, hi)`. One order for the three, the field first, matches the
  Ease `remap(e, lo, hi)` and the pipe (`t |> smoothstep(lo, hi)`). The GLSL
  order is `E-SORT` with a message that names the right order, because a
  texture in a bound position is detectable.
- **`*` needs one RESOLVED Scalar factor.** An unresolved factor (an image, a
  tuple) times a Colour, and two unresolved factors, are `E-SORT`. §2.5 rule 1
  would let the Colour partner demand Scalar of the other factor, but the
  sampler then needs a per-node luminance it cannot see on the wire, and the
  decode walk would need the payload of the partner. `mix((0, 0, 0), c,
  mask: image)` covers the use.
- **`S ∘ U = U` for `+`, `-` and the `mix` ends** (step 1 typed `mix(U, S)` as
  `S`). Because `g` is linear, a Scalar beside an unresolved operand does not
  fix the payload; the slot does. With this rule every node typed `S` samples
  a grey triple, so the component product of the sampler IS the module action.
- **`-` ships with `+`** (§2.0 lists it in step 2; §12 named only `*` and `+`).
- **`smoothstep` with `lo = hi` is refused** (`E-ARG` for two literals, an
  evaluation error otherwise); `lo > hi` inverts. `clamp` is
  `min(max(t, lo), hi)`, Blender's MINMAX, so `lo > hi` gives `hi`.
- **`clamp` is not in `_OPERATOR_HEADS`**, so a binding named `clamp` (an
  `anchor clamp` in two corpus mechanisms) does not earn `W-SHADOW-HEAD`. It
  still shadows the head (declared-wins). `smoothstep` and `remap` are in the
  list.
- **`remap` with an `Any` first argument types as `Any`** (a `fn` parameter),
  not as `Ease`.
- **IR 5.0 rather than 4.1**, by the spec's rule; no other field changed.

**Gates at the end of step 2** (before → after; each move is the new probe or
the new cases): Python gate all suites PASS (run_tests 785, test_eval 1044);
`ir_equiv` 426 → 427, FAIL 0; `mesh_equiv` 1750 → 1752; `material_equiv`
1738 → 1740; `geo_review` 287 → 288 and the animation tier 284 → 285;
`texture_equiv` 251 → 277; `anim_equiv` 698, unchanged; `diag_surface` 317
assets, 0 divergent; `same_source_equiv --strict` clean; `cargo test -p
aitna-core` 1035 + new; `test_geo.py` all pass except the known
degenerate-instancing fixture of the `B-ZFIGHT` plan.

**Found during the build (filed):** a procedural pattern under `uv:box` is a
3-D field in Blender and a per-face 2-D field in the GLB, so a `wave` on a face
that faces ±X differs (TECH_DEBT). `test_mix_head` in `test_eval.py` never ran
(RESEARCH).

---

## 13. Tests

| Test | Expected |
|---|---|
| Each step's unchanged-intent fixtures | per step, the assets that step does not touch keep their wire and pixels; the step's own changes are listed and reviewed |
| The `colour` rename codemod | every corpus asset rewrites mechanically; the rewritten source checks clean; a 3.x wire file migrates to 4.0 through a versioned migration test |
| The deliberate re-baselines | the image-scalar decode fix, the R14 `range:` fix and the `pitch:` metric fix each re-gold their pixel baselines in a commit that names the change |
| `texture(pattern: wave, scale: 8, colors: [a, b])` vs `mix(a, b, mask:` the raw wave field at scale 8`)` | identical bake (§2.7, the coherence test) |
| `texture(pattern: wave, scale: 8)` used as a mask | NOT the raw field: it is `remap(p, 0.75, 0.18)`; the test documents the difference (the PR #9 counterexample) |
| `texture(pattern: wave, pitch: 0.006, range: (0.22, 0.4))` after R14 | spans 0.22 to 0.4 |
| Every colourless pattern with no `range:` | identical pixels before and after R14 |
| One named image used at `base_colour:` and at `roughness:` with no decode setting | an error at the leaf that names the setting (R15) |
| The same image with the decode setting stated | one function; the roughness value is `L` of the decoded triple |
| A library image with no stated decode, used only at a scalar slot in the importing file | an error in the importing file that names `linear` at the library (R15 amendment) |
| A 3.x reader given the 4.0 release file | refusal at the header |
| A 4.0 reader given a file with an unknown `TexOp` operation | a loud refusal naming the operation, never a fallback render |
| Before the release commit: every producer, every corpus asset | emits 3.x; no golden holds a 4.0 file |
| Two leaves naming ONE file, one `srgb` and one `linear`, in one material | two image datablocks in Blender; the colour leaf reads the sRGB curve and the data leaf reads linear bytes, in Python, Blender and Rust alike, in either traversal order |
| A `linear`-inferred roughness image, then the same `let` moved into a library with no decode stated | before the move: inferred `linear`; after the move: an error in the importing file naming `linear` at the library; after the library states it: the same pixels as before the move |
| The GLB `extras` record for a tree with a path leaf | holds the path and the content digest of the bytes the bake read |
| The bake cache key | changing each input of §8.3 once (an image file's bytes, a decode, a param, the UVs, the profile) changes the key; moving the source to new lines does not |
| `layer(base, material(roughness: 0.3), mask: m)` (milestone L) | base colour, alpha, normal and ior are unchanged; only roughness blends |
| `range:` on a leaf vs `remap` of that leaf | identical bake (`texture_equiv` `remap_law`, `texbake` `remap_of_the_raw_field_is_the_range_leaf`) |
| One mask on `base_color`, `roughness`, `metallic` | aligned transitions; correct G/B packing |
| A `pitch:` leaf mixed with an image leaf under `uv:box` | accepted; each leaf repeats in its own unit |
| A `pitch:` leaf under a non-metric `uv:chart` | refused at the `finish`, naming the leaf |
| `texture(image: …, pitch: 0.5)` on a 1 m and a 2 m part | the image repeats every 0.5 m on both |
| A two-tone `colors:` pattern on `roughness:`; a grey `noise` on `base_color:` | accepted; reduced by `L`, embedded by `g` |
| `base_color: 0.5` | `E-SORT`, as today |
| `smoothstep` over a colour payload | `E-SORT` |
| `0.5 * t` before step 2 | `E-SORT`; after step 2, `TexOp("mul", [0.5, t])` (`test_ring_ops`) |
| `let w: Texture = cube(1)` | `E-SORT` |
| Grey and saturated image masks | the same scalar in Python, Rust and Blender under R3 |
| `L(mix(a, b, m))` vs `mix(L a, L b, m)` over the corpus images | equal within one code value (the linearity condition) |
| A 3.x reader given a 4.0 file | refusal at the header |
| A library `fn mix` | `W-SHADOW-HEAD` |
| An animated param inside a mask | `W-ANIM-MATERIAL`; snapshot plus `extras` in the GLB |
| `c(τ) · s` with a static `s` | an animated factor on a pointer-reading profile |
| A mask shared by a host finish and a flush decal | the decal samples in its own frame; decal order unchanged |
| A very deep or very large tree, an oversized image, a missing image | a source-located refusal, not a worker out of memory (§8.3) |
| The §1.1 worn-steel asset | aligned wear transitions in base colour, G (roughness) and B (metallic) |
| A 1024 px PNG mixed with a procedural baked at 2048 px | sampled at bake coordinates through the reconstruction filter; no index pairing (§8.1) |
| The normal of one height tree baked at 256 px and at 1024 px | the same slope within the SSIM/MAE gate (§8.1) |
| Raw GLB bytes for an sRGB base colour and a linear roughness | the sRGB curve on the base colour only; roughness bytes equal the value × 255 |
| A sub-shape instanced at scale 1 and at scale 2 | the scale-2 copy shows twice the grain (R13) |
| A part defined as `cube(1) |> scale((2, 1, 1))` with a `pitch:` grain | the grain keeps its size along the longer face (R13) |
| A `mirror` copy of a part with a directional grain | the copy's grain is mirrored |
| A jointed part with an animated pose | the texture stays fixed to the part across the pose range; no bake per frame |
| An image path in a library file, imported from another directory | resolved relative to the library file |
| One asset exported to `generic` and to a pointer-reading profile | the same source intent; each export reports what it lost |
| A nested sub-shape whose material channel is animated | reported as not driven (TECH_DEBT: "DISCOVERED but not DRIVEN"); never a silent drop |

Image comparisons follow the DECISIONS rule (SSIM with an MAE guard), with
per-channel value assertions beside them, so similarity cannot hide a dropped
roughness or metallic value.

---

## 14. Revision after the PR #9 design review (2026-10-18)

The review's verdict was REVISE, with the direction kept. Each point and where
it lands:

| Point | Fix |
|---|---|
| P0: an image denotes two functions | R15: the leaf owns its decode (§2.5, §2.6) |
| P0: the §13 wave equivalence is false | a raw pattern-field constructor; R14 for `range:`, which also fixes a shipping defect (§2.7) |
| P1: the bake cache key is incomplete | two hashes; the complete key (§8, §8.3) |
| P1: "identical wire except the header" cannot hold | per-step fixtures, the codemod and migration test, named re-baselines (§13) |
| (a) `∅` is not a member of non-geometric sorts | the channel is an option type; `∅` is its marker (§6) |
| (b) factorable animation needs checks | per-channel capability and range checks (§7) |
| (c) step 1 depends on both frontends | the survey prerequisite (§12) |
| Scope: `layer` must not disappear | milestone L with entry criteria and its test (§12, `DEFERRED.md`) |

## 15. Second review round on PR #9 (2026-10-19)

Verdict: REVISE, on narrow compatibility points; the reviewer supports the
direction and the first round's fixes.

| Point | Fix |
|---|---|
| P0: staged 4.0 emissions break the same-major contract | R16: one 4.0 release commit holds all incompatible wire changes; 3.x until then; version tests (§8, §12, §13) |
| P1: Blender image datablocks are shared by file name | datablock cache by `(resolved content, decode)`; the mixed-role same-file fixture (§12 step 0, §13) |
| R15 refactor hazard across files | a defaulted decode at a scalar use in an importing file is an error, not a `W-`; the extract-into-library fixture (§2.6, §13) |
| `extras` cannot rebuild the expression alone | the record is a description with content digests for path leaves (§8.1) |

## How this file retires

The PR #8 plan is already retired to `agent-plans/superseded/`.
This file holds everything from it that is still live.

Each ruling in §11 goes to `DECISIONS.md` when made, or to `DEFERRED.md` when
parked, and this file gains a dated amendment. R1 also rewrites the
"Channel-vector sorts" entry in `DEFERRED.md`. The normative text (op-sem, the
asset IR spec, the cheatsheet) changes with each step, not before it. When
steps 0 to 2 ship in both frontends, this file moves to `agent-plans/completed/`,
and steps 3 and 4 move to their own threads if they are still open.
