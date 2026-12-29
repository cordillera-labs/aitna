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
| `displace` | one more piece in the blend, on the joint that carries it |
| `correct … when: activate(…)` | a dimension that is an expression of a joint value |
| `trajectory:` | unchanged: `q` is already a function of `t` |

**Appearance obeys the same rule.** Each piece has its own rest coordinates `T_i(q)⁻¹ x`.
The colour at `x` is the mix of the colours of the pieces, each read at its own rest
coordinates, with the mix factors of the blend. So a pattern rides on the flesh, and no
map from the posed surface to a rest surface is part of the meaning.

## 3. What "exact" demands

1. **`d_i` is the true distance, for each primitive.** The blend reads the distance off
   the surface too. If two targets use different fields for the same ellipsoid, they blend
   it to different forms. A cheap false distance is a defect, not an approximation.
   An ellipsoid has a true distance with no short formula; a solver finds it to the
   precision of the target.
2. **One blend of `n` pieces, not a chain of pairs.** The present formula, `min(a, b) −
   h²k/4`, depends on the order. For three equal spheres (radius 0.3, 0.35 from the
   centre, `k` 0.3) the height of the surface changes with the order; see §6.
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

## 4. The targets are lowerings, and each one has a measured error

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

**Not every solid has a formula for its distance.** A boolean of pieces, a `hull`, a
`loft` and a sweep along a curve need a solver or a grid. The denotation is exact for
them too; the lowering is not. A first version can accept only pieces with an exact
evaluator, and refuse the rest with a reason.

**`weld(…, fillet:)`** has an exact definition by sets (grow by `r`, then shrink by `r`),
but no pointwise formula. It is a poor base for a shader. `smoothmin` is the base here.

## 5. Laws to test, without a second kernel

- One rigid motion of all the pieces moves the solid by the same motion.
- The order of the pieces does not change the solid.
- For `k → 0` the solid is the plain union.
- The solid at time `t` is the same from a direct evaluation and from playback.
- Two lowerings of one program agree within the sum of their errors.

## 6. The first experiment (nothing in the language changes)

Write `F` by hand, in a test tool, for: the raptor tail, a stalk of an anglerfish with
four joints and a bulb, and one elbow.

1. Extract the exact form at 25 poses.
2. Derive the weights, export one GLB with a skin, and measure the error at each pose.
   Then add morph targets and measure again.
3. Compile the same `F` to a shader in a browser page, and compare its depth with the
   extraction.

**Go on if** the tail and the stalk stay inside the export ε with a few morph targets.
The elbow has no pass mark: its number tells us what the review must say.

Measured already, for §3.2 (height of the surface, three orders of the same three
spheres):

| Point | order 1, 2, 3 | order 2, 3, 1 | order 1, 3, 2 |
|---|---|---|---|
| above the centre | 0.22704 | 0.22704 | 0.22704 |
| 40 % of the way to sphere 1 | 0.24436 | 0.25900 | 0.24436 |
| 40 % of the way to sphere 3 | 0.25900 | 0.24436 | 0.24436 |

So the order changes the height by 6 % away from the centre. The table has the pointwise
formula, with the inner value given to the outer blend, and without the gate of `smin`.

## 7. Open questions

- The symmetric blend: which function? A sum of exponentials is symmetric, but each piece
  then acts at any distance. A function with limited reach is better for a local edit.
- Which pieces blend? The proposal of 2026-08-14 is: only pieces with a joint between
  them, and all others meet as a plain union. The words for an exception are open.
- Fine detail, such as wrinkles, is a poor fit for pieces. A field on the surface of one
  piece may be the answer; the two field plans of 2026-11-04 apply.
- The change to the present meaning of nested `smoothmin` moves goldens.
- The words. They come after the experiment, from a blind eval.
