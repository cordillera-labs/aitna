# The core, enumerated: what each feature denotes, and what does not fit

**Status: SURVEY (2026-12-29), UNRATIFIED.** It reads main at `853ab41c` and PR #47. It
changes nothing. §6 lists the rulings that it needs. "Tested" means that `aitna check` of
`9998b370` gave the stated result on a small program.

The rule is that of [2026-12-29-field-sort.md](2026-12-29-field-sort.md), §0: each form has a
term in the core, and no target is part of a meaning.

## 1. What the documents already settle

Most of the core exists. Do not design it again.

| Part of the core | Where | State |
|---|---|---|
| A program denotes a form, and a backend is an interpreter of it | brief §2; DECISIONS, "The Typed IR is THE contract" | ratified |
| Sorts, dimensions, capability rows, subtypes | op-sem §2, §3 | normative |
| The laws of shapes, in 8 families, each with a scope and an exactness | [spec/aitna_equational_rewrites.md](../spec/aitna_equational_rewrites.md) §2, §3 | written |
| Three transformation laws for directions | op-sem §3.2.1 | normative |
| Curves and numbers are exact; a sample is an act of the realizer | DECISIONS 2026-08-01, 2026-10-20; op-sem §3.7.1, §7.1 | ratified, built |
| Scalar textures are a ring, and colour textures are a module over it | plan of 2026-10-18, §2.3 | ratified (R2) |
| A channel is a function of the surface sample `σ(x) = (pos, uv, n, g₁, …)`, and its views join by union | plan of 2026-10-21, §4; DECISIONS, S2 | ratified |
| Fields of the shape itself: height, curvature, distance to an edge | the same plan, §7; S7 | ratified, not built |
| An animation channel is a pure total function of time, with no state | op-sem §9.1 | normative |
| `clamp`, `remap` and `smoothstep` are one set of maps, over a surface and over time | DECISIONS 2026-10-21; op-sem §9.2 | built |
| Heights of marks add, in any order | op-sem §3.9 | built |

**So the inputs that a field reads are not a new idea.** They are the views of S2, with three
more: the pose, the time and the parameters.

**A shape has two layers.** The meaning is a labelled tree of parts. The set of points is
what the tree denotes when the labels are removed. The rewrite document already has the two
scopes, `struct` and `solid`. A distance reads the `solid` layer only.

## 2. The core, as a list

**Spaces:** the world; the rest space of a part; the surface of a part; a chart; a path; the
poses; the time; the parameters.

**Objects:** a shape (a labelled set of points); a field (a function from a sample to a
value); a map (a function from space to space).

| Operation | Type | Exists as |
|---|---|---|
| set operations | shape × shape → shape | `∪`, `∩`, `∖` |
| image `φ(S)` | map × shape → shape | the transforms; the poses of a rig |
| sweep of a section | path × section → shape | `extrude`, `revolve`, `sweep`, `loft` |
| boundary and its inverse | shape → shape | `∂`, `fill` |
| growth by a ball | shape × distance → shape | `offset` |
| evaluation | map × point → point or frame | `@` |
| point-by-point operations | field ⁿ → field | `+`, `*`, `mix`, `clamp`, … |
| pullback `f ∘ φ` | field × map → field | `frame:` on a pattern, `uv:` |
| `distance` | shape → field | hidden in `smoothmin` |
| `inside` | field → shape | hidden in `smoothmin` |
| `under`, `{(u, z) : 0 ≤ z ≤ h(u)}` over a chart | field → shape | `emboss`, `engrave` |
| restriction to a surface | field × shape → appearance | `finish` |
| labels | shape → shape | `part`, `anchor`, selectors |

`bevel` and `round` of an edge have their own rulings and are not examined here.

## 3. Verdicts

- **FITS:** a core term exists, and the build agrees with it.
- **GAP:** a core term exists, and the build refuses the program or does less.
- **LEAK:** a fact about one target or one algorithm is part of the meaning.
- **NONE:** no document gives a core term.

### 3.1 Appearance

| Form | Core term | Verdict |
|---|---|---|
| `pattern(kind, pitch:)` | a kernel at `pos` in a stock frame | FITS |
| `texture(pattern:, colours:, range:)` | `mix` and `remap` of `pattern` | FITS |
| `mix`, `*`, `+`, `-` and the three maps | point by point | FITS |
| `finish` precedence by specificity | the more specific value replaces the other one on its region | FITS |
| A number as the first operand of `smoothstep` | a constant | FITS: refused by a ruling with a good reason (DECISIONS 2026-10-21) |
| `t / 2`, `-t`, `min(t, 0.5)` | point by point | GAP. Tested: `E-SORT` |
| colour × colour | the componentwise product | GAP. Waits for the `Colour` sort (R1) |
| A composed field at `normal:` or `emission:` | the same field in a different slot | GAP. Tested: `E-TEX-CHANNEL`, "not realized yet" |
| A field at `alpha:`, `emission_strength:`, `transmission:`, `flow:` | the same | GAP. Tested: "must be a number" |
| A field that reads the time, in `base_colour:` or `roughness:` | a field that reads `Time` | GAP. Tested: `W-ANIM-MATERIAL`, and each export freezes it at one value |
| `normal:` takes a height, and 1.0 means 2 mm | a field of distances | LEAK. The name is that of a GLB slot, and the unit is hidden (`BUMP_RELIEF_M`, `texbake.rs`) |
| A colourless `checker`, `grid`, `dots`, `voronoi`, `wave` has the greys 0.75 and 0.18 | `remap(p, 0.75, 0.18)` | LEAK, small. The values come from the first realizer; R14 makes them a default |
| A coloured texture at a scalar slot becomes its luminance; `smoothstep` refuses the same texture | the luminance map | GAP. Tested: one accepts and the other refuses |
| `scale:` on a solid pattern | a pullback through the bounding box of the final part | LEAK. The value at a point depends on geometry that is far away, so a cut moves the pattern |
| `noise` rounds `scale:` under `uv:chart` only | a periodic kernel on a chart | LEAK. One leaf has two frequencies in two mappings |
| `uv: box, triplanar, generated` for an image | a map from the surface to a chart; `box` and `triplanar` read `n` | FITS as a map. `triplanar` is a blend of three maps, and the GLB cannot do it |
| `flow:`, `flow_width:` | a bump function of `path coordinate − phase`, times the strength | LEAK. One effect has its own two channels and a hidden faint glow. It needs a field that reads `Path` and `Time` |
| A `finish` of a mark paints a decal, or the relief if one exists | restriction to a region | FITS, with two consumers under one word |

**The design on paper is sound.** Its two plans have a ring, a module, one mapping law and
one sample. What looks ad hoc is mostly older than those plans (`flow:`, `normal:`, `scale:`),
or a slot that does not take what the algebra gives.

### 3.2 Blends

| Form | Core term | Verdict |
|---|---|---|
| `smoothmin(a, b, k:)` | `inside(B(distance a, distance b))` | LEAK. The formula has a gate that copies a node graph of Blender (`sdf.rs`, `smin`) |
| `smoothmin` of three shapes | one blend of three distances | NONE. The rewrite document lists it as "not associative": the order changes the form |
| `smoothmin` of a stretched sphere | the distance of the stretched set | GAP. Tested: `E-CAP` as the first operand. As the second operand it is accepted, and both kernels build it (AF-239) |
| `weld(…, fillet: r)` | growth by `r`, then shrinkage by `r` | FITS |
| `offset` of a solid | growth by a ball | FITS |
| `mesh(f)`, `field(s)` | the identity on the set | LEAK, and not built: both kernels stop with `unsupported head` (AF-246). They name two representations. The brief defends them as "a geometric operation", before the decision that a sample is not semantics |
| The cell size of the grid follows `k` | none; it is resolution | LEAK. A `k` of 0.3 gives cells of 54 mm |

**DECISIONS already has the argument against the `Field` gate.** For `offset` it says: "gating
an op on one representation is a category error for a multi-backend DSL". The same sentence is
true for `smoothmin`.

**A correction.** The posed-form plan gives a change of 6 % when three blended spheres change
their order. That number is for the pointwise formula. The present kernel measures the
distance to the inner blend again, and there the change is about 1 % (0.2321 against 0.2350,
near the accuracy of its grid). The defect is the same, and its size is not.

### 3.3 Motion

| Form | Core term | Verdict |
|---|---|---|
| `hinge`, `slide`, `travel`, chains | a map of space for each pose | FITS |
| `spin` | a `hinge` with a full turn and a loop | FITS, sugar |
| `-> s = f(grip)` | a field that reads `Param` | FITS |
| `animate`, `Ease`, the modes | a map from `Time` to a parameter or a joint | FITS |
| A pulse of a whole colour from a joint value | a field that reads `Pose` | FITS. Tested: accepted |
| A dimension that reads an animated value | a shape that reads `Time` or `Pose` | LEAK. Tested: `E-ANIM` for `cube(g)`, because a GLB cannot rebuild a mesh. `cube(size: g)` and `bevel(g)` pass the checker (AF-247) |
| Two animated transforms in one shape | two maps | LEAK. Tested: `W-ANIM-MULTI`, only one moves in a render |
| No `period:` gives 1.6 s | a stated default | FITS |

### 3.4 The deformation branch (PR #47)

| Form | Core term | Verdict |
|---|---|---|
| `ramp(along:, over:)` | a field that reads `pos` | FITS. It is a `remap` and a `clamp` of a height |
| `complement(m)` | `1 − m` | FITS, but the ring already has it |
| `trajectory:` | a map from `Time` to the poses | FITS |
| `displacement(vector:, mask:)` | the image of the surface under `x ↦ x + m(x)·v` | FITS as an image. A height is the better primitive: it has a bound against folds |
| `deform … weights(…)` | the image under a weighted sum of rigid motions | LEAK. The sum is an algorithm of GPUs. It loses volume at a bend, and no author wants that |
| `correct … when:` | a vector field times a function of the pose | LEAK. It repairs the volume that `weights` lost |

**So the judgment "we imported GLB" is right for two of the six.** The fields and the
trajectory are good parts, and the core has a place for each.

## 4. Where the leaks come from

1. **A target rule is in the checker.** `E-ANIM` is right for a GLB and wrong as a rule of
   the language. The brief already has the correct place: §3.4 splits an *intrinsic* error
   from a *target* error.
2. **A slot is narrower than the algebra.** The channels take a number, a leaf or a tree, and
   each channel has its own list.
3. **A representation is a type.** `Field`, `mesh` and `field` speak of evaluators.
4. **An effect came before its field.** `flow:` and `correct` each do one job that a general
   field does.

## 5. Order of repair

1. Give the checker a target, with GLB as the default. `E-ANIM` and `W-ANIM-MULTI` become
   target errors, and nothing changes for a GLB (DECISIONS 2026-12-29).
2. Give each channel one rule: it takes each field of its value type. A target that cannot
   write it reports that.
3. Name heights as distances (`bump:` in metres), and keep `normal:` for a normal map.
4. Define the blend of `n` shapes, with no gate. Retire the `Field` gate.
5. Rewrite `flow:` as sugar for a field that reads `Path` and `Time`.
6. Then the forms of the posed-form plan.

Each step adds its laws to `spec/aitna_equational_rewrites.md` and to the generative tester.

## 6. Rulings that it needs

These ratified texts disagree with the rule that a GLB is only a target:

| Text | What it says | Proposal |
|---|---|---|
| DECISIONS, "Animation lowers to node-TRS + morph weights" | "The runtime target (GLB → three/threlte) is the definition" | RULED 2026-12-29: the pose function is the definition, and the GLB is a lowering |
| DECISIONS, "E-ANIM is the load-bearing invariant" | an animated value may feed only transforms and materials | RULED 2026-12-29: a rule of the GLB target, which is the default |
| DECISIONS, "Geometry backend" (2026-07-22) | "Aitna's geometry MEANING is mesh-boolean, fixed by the reference" | later rulings (2026-08-01, 2026-10-20) replace it; mark it |
| The brief, §14 | time and material values are outside the denotation | op-sem §9 and the `Material` sort replace it; mark it |
| Rewrites, §3 | a blend is not associative | keep, and add the symmetric blend of `n` |
