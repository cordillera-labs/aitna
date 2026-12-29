# Posed form: one exact function of space, pose and time

**Status: PRINCIPLE STATED BY THE USER (2026-12-29); THE DESIGN IS UNRATIFIED.** No
syntax, no IR change and no build is approved here.

The user's requirement, in their words: "we also want this to be a pure denotation. It
can be a function of time and space, but it needs to be an exact denotation. GLB is just
a target, and we eventually want to be able to do things like compile directly to shader
rendering".

It replaces the source model of PR #47 (`weights(…)`, authored morphs) as the direction
for soft form. It continues
[2026-08-14-soft-tissue-envelopes.md](2026-08-14-soft-tissue-envelopes.md), and it obeys
DECISIONS, "The value layer is EXACT; a float is a lowering".

## 1. The error in the first design

The branch asks the author for skin weights and morph offsets. Those are the parts of a
GLB. They describe an approximation of a soft body, and a shader target has no use for
them. So no spelling of them can be a denotation of the form.

## 2. The denotation

A program denotes a family of solids. A solid is a set of points. A field is a means to
define the set.

- `t` is the time. `q(t)` is the vector of the joint values. Each `animate` line gives one
  entry of `q`, and it is a pure function of `t`.
- `T_i(q)` is the rigid motion of piece `i`. The rig already defines it
  (`aitna/rigmath.py`, `rust/aitna-core/src/rigmath.rs`).
- `d_i` is the signed Euclidean distance to piece `i` in its rest frame. It is negative
  inside.
- `B` is the blend.

```text
F(x, q) = B( d_1(T_1(q)⁻¹ x), …, d_n(T_n(q)⁻¹ x) )
S(q)    = { x : F(x, q) ≤ 0 }
```

**The one new rule is the order: the joints move the pieces first, and the blend comes
second.** Today a blend is one rigid part, so the blend comes first.

What the features of the branch become:

| On the branch | Here |
|---|---|
| `deform … weights(…)` | nothing to write; a lowering computes weights |
| `displace` | a field on the surface of one piece (§3); a large form is one more piece |
| `correct … when: activate(…)` | a dimension that is an expression of a joint value |
| `trajectory:` | unchanged: `q` is already a function of `t` |

## 3. One field, over mapped spaces

The user's direction (2026-12-29): the single field over mapped coordinate spaces is the
base of displacement and form here. The field model is that of
[2026-11-04-unified-surface-fields-and-pose-responses.md](2026-11-04-unified-surface-fields-and-pose-responses.md)
and its architecture note. This section connects it to §2.

**A field is a function `f : D → V`** from a space `D` to a typed value `V`: a distance, a
colour, a number from 0 to 1. **A map `φ : E → D`** goes between two spaces. A use of `f` in
the space `E` is `f ∘ φ`. That is the one operation; each feature is a choice of `D`, `φ`
and the consumer of `V`.

The spaces and the maps already exist, or §2 defines them:

| From | To | The map |
|---|---|---|
| time | pose | `q(t)`, from `animate` |
| the world at pose `q` | the rest space of piece `i` | `T_i(q)⁻¹`, from the rig |
| the rest space of a piece | a stock frame | the `frame:` of a solid pattern |
| the rest space of a piece | its surface | `π_i`, the nearest point |
| the surface of a piece | a chart `(u, v)` | `chart.rs`, `aitna/bpy/chart.py` |

So one field value has many consumers. Let `m` be a mask with spots on the skin:

- **Colour:** the mix of two colours by `m`.
- **Roughness:** a number plus a multiple of `m`.
- **Height:** `h = 2 mm · m`. The spots stand out from the skin, at the place of the paint,
  because both read `m` at the same address.
- **The width of a blend:** `k` can be a field too, so a join can be soft on one side.
- **A pose response** is a field on the space of poses, for example `0.02 · jaw`. The
  product with `m` is a field on both spaces.

**Displacement is exact in the distance form.** With a height `h` on the surface of piece
`i`, the piece becomes

```text
d'_i(y) = d_i(y) − h(π_i(y))
```

The plan of 2026-11-04 moves each surface point along its normal, `X(u) + h(u) N(u)`. **The
two define the same surface** while `|h|` is smaller than the distance from the surface to
its medial axis: the point `X(u) + h(u) N(u)` then has `X(u)` as its nearest point, at the
signed distance `h(u)`. Past that limit `π_i` is not unique and the normals cross, so the
checker must refuse the height or report it. One limit serves both forms.

**Appearance on a blend.** Each piece reads its colour at its own rest coordinates. The
colour at `x` is the mix of the pieces, with the mix factors of the blend. A pattern thus
rides on the flesh, and no map from the posed surface back to a rest surface is necessary.

**A form cannot read itself.** A field that defines the form can read the rest space, the
chart, the pose and the time. It cannot read the curvature or the normal of the final
form. A colour can, because it comes after the form.

**Large and small forms.** A cheek is a piece. A wrinkle is a field on a piece. The author
chooses; both are terms of the same `F`.

**One evaluator.** `Texture` is the first sort of this kind, with one mapping law
(DECISIONS; the plan of 2026-10-18). Its kernels, the masks of PR #47 and the footprints of
relief all have their own scalar algebra now. The new work must extend the one that
`Texture` has. `emboss` and `engrave` stay booleans with side walls, not heights.

## 4. What "exact" demands

1. **`d_i` is the true distance, for each primitive.** An operator then gives a new field
   by an exact formula (§3, §2). The result is exact as a definition, and it is no longer
   the distance to the new surface. The blend reads the distance off
   the surface too. If two targets use different fields for the same ellipsoid, they blend
   it to different forms. A cheap false distance is a defect, not an approximation.
   An ellipsoid has a true distance with no short formula; a solver finds it to the
   precision of the target.
2. **One blend of `n` pieces, not a chain of pairs.** The present formula, `min(a, b) −
   h²k/4`, depends on the order. For three equal spheres (radius 0.3, 0.35 from the
   centre, `k` 0.3) the height of the surface changes with the order; see §7.
   The author of a set of pieces means no order. `B` must be symmetric.
3. **The nested blend needs a ruling.** The kernels extract a mesh from the inner blend
   and measure distances to that mesh again. A direct evaluation gives the inner value to
   the outer blend. These are two different solids. Only the second one is a formula, and
   it is the cheap one for a shader.
4. **No state.** `S(q(t))` for one `t` needs no earlier frame. A simulation of cloth or
   of a cable is outside this denotation.
5. **No resolution in the meaning.** The gate of the present `smoothmin` near the surface
   (`rust/aitna-core/src/sdf.rs`, `smin`) copies a node graph of Blender. Keep it only if
   it has a reason in the definition.

## 5. The targets are lowerings, and each one has a measured error

| Target | What it computes | Error |
|---|---|---|
| A shader that marches rays | `F` directly; the joint motions are uniforms | float precision, step limit |
| A mesh for one pose | an extraction of `F(·, q)` | the ε of the export |
| GLB, moving | a rest mesh, skin weights, morph targets | measured against `F` at many poses |
| Blender, review | the mesh for one pose | the ε |

**GLB.** The compiler derives the weights from the mix factors of the blend. Then it
compares the skin with `F` at sampled poses. It adds a morph target where the error is
too large, and it reports the error that stays, with the joint and the angle. A number
from sampled poses is evidence, not a proof; say so in the report. A form that changes
its topology with the pose has no GLB of this kind, and the export must refuse it.

**A shader needs a bound on the slope of `F`.** A ray may step by `F / L`, where `L` is an
upper bound of `|∇F|`. A height with a steep slope raises `L`. The field algebra must
carry this bound for each leaf and each operation, or the shader steps through the form.

**Not every solid has a formula for its distance.** A boolean of pieces, a `hull`, a
`loft` and a sweep along a curve need a solver or a grid. The denotation is exact for
them too; the lowering is not. A first version can accept only pieces with an exact
evaluator, and refuse the rest with a reason.

**`weld(…, fillet:)`** has an exact definition by sets (grow by `r`, then shrink by `r`),
but no pointwise formula. It is a poor base for a shader. `smoothmin` is the base here.

## 6. Laws to test, without a second kernel

- One rigid motion of all the pieces moves the solid by the same motion.
- The order of the pieces does not change the solid.
- For `k → 0` the solid is the plain union.
- The solid at time `t` is the same from a direct evaluation and from playback.
- Two lowerings of one program agree within the sum of their errors.
- A field read through a map is the field of the mapped point, for each consumer: the
  painted spot and the raised spot have the same edge.
- Pullback agrees with the operations: `(f + g) ∘ φ = f ∘ φ + g ∘ φ`.

## 7. The first experiment (nothing in the language changes)

Write `F` by hand, in a test tool, for: the raptor tail, a stalk of an anglerfish with
four joints and a bulb, and one elbow.

Give the tail one mask of spots, used for the colour and for a height.

1. Extract the exact form at 25 poses.
2. Derive the weights, export one GLB with a skin, and measure the error at each pose.
   Then add morph targets and measure again.
3. Compile the same `F` to a shader in a browser page, and compare its depth with the
   extraction.

**Go on if** the tail and the stalk stay inside the export ε with a few morph targets.
The elbow has no pass mark: its number tells us what the review must say.

Measured already, for §4.2 (height of the surface, three orders of the same three
spheres):

| Point | order 1, 2, 3 | order 2, 3, 1 | order 1, 3, 2 |
|---|---|---|---|
| above the centre | 0.22704 | 0.22704 | 0.22704 |
| 40 % of the way to sphere 1 | 0.24436 | 0.25900 | 0.24436 |
| 40 % of the way to sphere 3 | 0.25900 | 0.24436 | 0.24436 |

So the order changes the height by 6 % away from the centre. The table has the pointwise
formula, with the inner value given to the outer blend, and without the gate of `smin`. The
present kernel measures the distance again, and there the change is about 1 %.

## 8. Open questions

- The symmetric blend: which function? A sum of exponentials is symmetric, but each piece
  then acts at any distance. A function with limited reach is better for a local edit.
- Which pieces blend? The proposal of 2026-08-14 is: only pieces with a joint between
  them, and all others meet as a plain union. The words for an exception are open.
- A height near a join: each piece has its own surface, and the blend mixes the two
  displaced pieces. A wrinkle that crosses a join needs one address on both pieces. A
  mask in a shared rest space gives one; a mask in a chart does not.
- The general sort, its name and its laws: [2026-12-29-field-sort.md](2026-12-29-field-sort.md).
- The change to the present meaning of nested `smoothmin` moves goldens.
- The words. They come after the experiment, from a blind eval.
