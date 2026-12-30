# `Field` as a sort, beside the algebra of shapes

**Status: DESIGN DRAFT / UNRATIFIED (2026-12-29).** The user proposed the direction:
revisit the ordered algebra of 3-D shapes, make the mathematics of fields principled, and
turn textures, colours and displacement into a field sort. No spelling here is approved.

It is the base for
[2026-12-29-posed-form-denotation.md](2026-12-29-posed-form-denotation.md). It takes its
consumers from
[2026-11-04-domain-field-algebra-and-specialized-consumers.md](2026-11-04-domain-field-algebra-and-specialized-consumers.md).

## 0. The rule: a small core, and sugar on top

The user's direction (2026-12-29): the language can have much sugar for textures and
colours, but the ordered algebra must state the geometric and mathematical properties of
the fields, because the language is built on it. Composition comes from the denotation.
Lintable animation is the evidence: no plan asked for it. It followed because a joint
denotes a motion, and a pose is a value that the checker can evaluate.

Three conditions follow:

1. **Each sugar has a core term.** The spec writes that term. The two spellings give the
   same value at each point, and the generative tester checks the pair. Some pairs also give the
   same IR, as `rot(θ, about: p)` and its three matrices do now (op-sem §3.2). The textures do not:
   `range:` is a field of a leaf, and `remap` is a node.
2. **A form with no core term is not sugar.** It is a new primitive, and it needs a
   denotation, its laws and a ruling. "The GLB writer can do it" is not a denotation.
3. **An error speaks in the words of the author.** A person who writes `texture(…)` reads an
   error about the texture. The core term is available on request, not by default.

The core that this plan proposes: the shapes with their set operations; the fields with
their pointwise operations; the maps between spaces; and `distance` and `inside` between
the first two. Test each present feature against it. A feature that does not fit shows an
error in the core or in the feature, and both are worth knowing before a build.

## 1. What exists

The full list, with a verdict for each feature, is
[2026-12-29-core-enumeration.md](2026-12-29-core-enumeration.md). In short:

- **Shapes have an algebra.** `∪`, `∩` and `∖` on `Solid` are the operations on sets, and
  the sets have the order `⊆`. A row of capabilities (`Faces`, `Edges`, …) says
  what a value can do (op-sem §2, §3).
- **`Texture` is already a sort of fields** (DECISIONS, R2): scalar fields form a ring, and
  colour fields form a module over it. It is limited to appearance. A channel already
  reads a surface SAMPLE, and its views join by union (S2).
- **Three other places have a scalar algebra of their own:** the weights and masks of
  PR #47, the footprints of relief, and the grids of `sdf.rs`.
- **The word `Field` had a second meaning**, a capability of `Solid`, until 2026-12-29. Each solid has a
  distance, also a stretched one, so the capability said nothing and it is gone.

## 2. Two algebras and two bridges

**A shape is a set of points. A field is a function `f : D → V`.** They are different
sorts, and an explicit operation goes from one to the other:

```text
distance : Solid → Field{Space, Distance}       the signed Euclidean distance, exact
inside   : Field{Space, Distance} → Solid       { x : f(x) ≤ 0 }
```

`inside(distance(s)) = s` as a set of points. The labels of the parts do not pass through
the field, so this law has the scope `solid` and not `struct`. The other direction does not hold: `distance(inside(f))` is
usually not `f`, because the set forgets the field.

**The order connects them.** Let `f ≤ g` mean `f(x) ≤ g(x)` at each point. Then `f ≤ g`
gives `inside(f) ⊇ inside(g)`, and:

```text
inside(min(f, g)) = inside(f) ∪ inside(g)
inside(max(f, g)) = inside(f) ∩ inside(g)          up to a set with no volume
```

Two cubes that touch share a square, and a square is not a solid. The draft judgments
([2026-12-29-field-sort-judgments.md](2026-12-29-field-sort-judgments.md), §2.3) write the exact law.

So the ordered part of the field algebra carries the boolean algebra of the solids. A
blend is a function `B(f₁, …, fₙ) ≤ min(f₁, …, fₙ)`: it contains the union and fills the
joins. This is one law to test for each blend, old or new. Four more are necessary: a lower
bound, symmetry, the order in each argument, and `k = 0` (the draft judgments, §2.4).

**It settles the nested blend.** Inside the field algebra, a blend of a blend uses the
values, and a shader can compute it. A blend of two *solids* takes `distance` of each one
first. Today `smoothmin(smoothmin(a, b), c)` hides that step, and the author cannot say
which one is meant.

## 3. The sort

A field has a value type and **two rows of facets: what it READS, and what it GIVES.** The
user proposed the first row (2026-12-29): a field is a function of position, and also of
time and of named parameters, and each input is a facet.

### 3.1 What a field reads

| Facet | The input | Example |
|---|---|---|
| `Space` | a position in the rest space of a part | wood grain, a distance |
| `Chart` | a surface coordinate `(u, v)` | a decal, a label |
| `Normal`, and the shape fields of S7 | the direction of the surface, an edge distance | moss on top, worn edges |
| `Path` | the parameter along a path | the radius of a sweep |
| `Pose{jaw}` | the value of a named joint | a correction at an elbow |
| `Param{size}` | a named parameter of the program | a slider |
| `Time` | the time | a pulse of light |
| `Extent` | the bounding box of the final part | each solid pattern with `scale:` |

- **A plain value reads nothing**, so `0.02` fits each slot for a distance. The ruling that
  refuses a constant as the first operand of `smoothstep` stays (DECISIONS 2026-10-21).
- **A combination reads the union.** `0.02 · jaw · spots` reads `Pose{jaw}` and what `spots`
  reads. This is the union of views of S2, with the pose, the time and the parameters added.
- **A consumer supplies inputs.** A field fits a slot if the slot supplies all that the
  field reads. The surface of a part supplies `Space` and `Chart` together, so a field may
  read both.
- **A map replaces an input.** `f ∘ φ` reads what `φ` reads. The animation is the map from
  `Time` to `Pose`.

**The subtype order of this row is the reverse of the order for shapes.** For a shape,
more facets mean more abilities: `S{Φ} <: S{Φ'}` for `Φ ⊇ Φ'`. A field that reads more
fits fewer slots, so for `Reads` the condition is `⊆`. One row for both would accept wrong
programs. This is why there are two rows.

| Consumer | Supplies |
|---|---|
| a material channel | `Space`, `Chart`, `Pose`, `Param`, `Time` |
| the form of a part | `Space`, `Pose`, `Param`, `Time`; `Chart` only for a height on one piece |
| the profile along a sweep | `Path`, `Pose`, `Param`, `Time` |
| an `animate` line | `Time`, `Param` |
| a count, such as the copies of `radial` | `Param` only |

The last row keeps the topology fixed: the number of parts cannot change with the time.

**A correction reads `Pose`, not `Time`.** The same bent elbow then has the same form in each
animation, and when a user moves the joint by hand. A correction that reads the time is
legal, but it breaks this property, so the review reports it.

**`Param` needs no new meaning.** Today the compiler puts in the value first. A field that
keeps the parameter as an input has the same denotation, and a shader can take it as a
uniform: a slider then moves the form with no new build.

### 3.2 A field in 3-D space

**The appearance half exists.** Solid patterns read a position through a `Frame`
(DECISIONS, S4), and a cut shows the inside of the pattern. In the table above, that is a
field that reads `Space`.

**The form half has a simple meaning and a cost.** `inside(f)` is defined for each `f` that
reads `Space`. A free `f` gives no promise about the result: it can be empty, have no end,
or have loose pieces. The compiler also needs a box that holds the solid and a bound on
the slope, or it can miss a thin part. A field from `distance`, a blend or a limited height
brings both. A first version accepts those and refuses the rest.

### 3.3 Values and operations

The value types are: number, ratio, distance, angle, colour and direction. They bring the
operations, and nothing more is allowed.

- A number field scales each field. A distance field adds to a distance field. A colour
  field mixes with a colour field. A distance plus a colour is `E-SORT`.
- `min`, `max` and a blend need an ordered value. Colour has no order, so it has none.
- **Pullback** keeps each operation: `(f + g) ∘ φ = f ∘ φ + g ∘ φ`. The maps are those of the
  posed-form plan, §3.

### 3.4 What a field gives

The compiler computes this row from the parts of the field:

| Capability | Who needs it |
|---|---|
| `Bounded{lo, hi}` | a mask (0 to 1), a height (the limit of §3 of the posed-form plan) |
| `Slope{L}`, an upper bound of the gradient | a shader that marches rays |
| `Outside`, `Inside`: a true distance on that side | an exact `offset`, outward or inward. `min` keeps the first one only, and `max` the second one only |
| `Smooth` | a normal from the gradient, a shading normal |

`offset(s, d)` is then `inside(distance(s) − d)`. It is exact on a true distance, and only
approximate on a blend. Today no check tells the two apart.

## 4. What becomes one thing

| Today | Value | Reads |
|---|---|---|
| `Texture`, a decal | colour or ratio | `Chart` |
| a solid pattern, wood grain | colour or ratio | `Space` |
| a height for `bump:` or `displace` | distance | `Chart` or `Space` |
| the radius of a sweep along its path | distance | `Path` |
| a correction from a joint | any | `Pose` |
| `Ease`, `trajectory:`, a light that pulses | any | `Time` |

**A target can supply less than the language.** Core glTF has no material that changes with
the time; `KHR_animation_pointer` adds one, and not each engine reads it (the profile plan
of 2026-08-06). The export bakes such a field, or reports it. It must not drop it.

The consumer keeps its own rules. A material still owns its channels, and relief still owns
its side walls. A shared sort does not make them one operator.

**`Texture` can stay as a word** for a field that a material reads. Ratified laws stay: the
one mapping at the finish, the decode of an image, and `*` that lifts.

## 5. What this does not do

- It does not turn each solid into a formula. `distance` of a loft is exact as a meaning,
  and a solver or a grid computes it.
- It does not give a field `Faces`. `inside(f)` has no faces to select. A solid from
  booleans of primitives keeps them, so the shapes need their own algebra.
- It does not touch `rust/aitna-core/src/exact_field.rs`. That is a number field, a third
  meaning of the word in this repository.

## 6. Work, in order

1. **On paper:** write the core term of each present texture, material, blend and motion form
   (§0), and list those that have none. Then write the laws of §2 and §3 as judgments beside op-sem §2 and §3. List
   each use of the capability `Field`. DONE as a draft:
   [2026-12-29-field-sort-judgments.md](2026-12-29-field-sort-judgments.md). It proposes to remove
   the capability and not to rename it, because each solid has a distance.
2. **Laws in the generative tester:** the two order laws, the blend law, and pullback. DONE:
   `grammar_freeze/generative_field_laws.py`.
3. **One evaluator** for the present `Texture`, with no change of output (goldens hold). DONE:
   `texbake::sample_node_at`, with `TexNode::reads`.
4. **The solid side:** `distance`, `inside` and the symmetric blend, for the experiment of
   the posed-form plan.
5. **Heights**, then paths and poses. A blind eval decides each spelling.

## 7. Rulings that it needs

**RULED by Alex, 2026-12-29 (DECISIONS):** the two rows show only in a message; `Field` is the name;
`distance` and `inside` are words of the spec only; `smoothmin(a, b, k: 0)` is the plain union. The
questions stay here for the record.

- The two rows, `Reads` and `Gives`: does an author ever see them, or only in an error
  such as "this field reads the time, and a count has no time"?
- Is `Field` the name of the sort? A reader knows it from physics and graphics. An author
  may never need to write it, as few authors write `Texture`.
- Are `distance` and `inside` words of the language, or only of the spec?
- `smoothmin` of a `smoothmin`: RULED 2026-12-29, rule C (DECISIONS, "Nested blends share one reach").

## Open question: carved ornament is a solid in a space around a surface (2026-12-29, UNRATIFIED)

A scalar field `h(u, v)` on a chart gives ONE height for each point of the surface. A scroll
that curls over itself, or a leaf with a hollow below its tip, has two or more heights over one
point. Alex raised this for the carved furniture leg. No algebra on `h` can state such a form,
and a vector displacement `d(u, v)` can state an overhang but no new hole or handle.

The candidate is the pullback of this plan with a domain of three coordinates. The map
`Φ(u, v, w) = S(u, v) + w · n(u, v)` takes a point of the chart and a height `w` along the unit
normal `n` to a point of space. An ornament is a SOLID, a field `f(u, v, w)`, so it can overhang.
Its form on the leg is `f ∘ Φ⁻¹`, and a smooth union joins it to the leg. The same solid can sit
flat on a panel or follow a scroll.

Limits to state in the checker or the realizer:
- `Φ` has an inverse only while `w` is less than the smallest radius of curvature on that side,
  and while the surface does not come near itself. Over that height the ornament folds.
- `f ∘ Φ⁻¹` is not a true distance where `S` curves, so the blend radius changes there.
- The export needs an iso-surface, and its triangle count follows the finest detail.

No code has this map.

**A study with the present language (2026-12-29).** Alex proposed a simpler reading: a base with a
height field, and sweeps with parallel transport for the ornament. A leg of about 50 lines tests
the sweep half. Each scroll and each lobe of an acanthus is a smooth `loft([...])` of sections
that shrink along a rail of its own. The lobes roll over themselves, so the overhang needs no new
construct. One parameter sets the roll. Three gaps stay:
- **A sweep has one constant profile.** The study writes 10 to 15 `loft` sections by hand, and
  computes each pose. A profile that is a function of the rail position removes that. This is the
  smallest change with the largest gain.
- **The leaf does not follow the leg.** It is a stiff plate in front of a round knee. The map `Φ`
  above, or a rail that lies on the surface, is the answer.
- **The joins are hard.** A lobe goes into the stem with a crease, and not with a blend.

So the order is: the varying profile, then rails on a surface, then the blend. `Φ` for a whole
solid waits until a form needs more than rails can give.

## The scale of a sweep is a field on its path (2026-12-29, direction from Alex)

Alex: "scale is a function of position across the sweep". This is the row "the radius of a sweep
along its path" of the table above, made general: a scale applies to any profile and not only to a
disc. It is the first field that this plan adds with `Path` as its domain. The spelling is open.

**The denotation.** The rail is `r(s)`, with `s` the fraction of its length, as in `path @ s`. The
sweep already carries a frame `(N(s), B(s))` along it. A profile point is `p = (p₁, p₂)`. Then

    X(s, p) = r(s) + k(s) · (p₁ N(s) + p₂ B(s))

where `k : [0, 1] → number` is the scale. Today `k = 1`. The centre of the scale is the rail, so a
profile that stands off the rail comes nearer to it as `k` becomes smaller.

**What follows from the formula:**
- **The fold test stays, with `k` in it.** A sweep folds where `k(s) · ρ · κ(s) ≥ 1`, with `ρ` the
  reach of the profile toward the centre of curvature and `κ` the curvature of the rail. So a
  thin tip can take a turn that the thick root cannot. The realizer refuses the rest, as today.
- **The shading normal needs `k′`.** The wall leans where `k` changes. The normal is
  `∂X/∂s × ∂X/∂p`, and the first factor contains `k′(s)`.
- **`k = 0` at an end gives a point**, with no cap there. `k = 0` inside the rail, or `k < 0`, is an
  error that names the position.
- **On a closed rail, `k(0) = k(1)`**, or the seam has a step: an error.
- **The chart loses the metric `gap`.** The rule in op-sem §5 needs a rigid profile, so a
  scaled ribbon takes `spread`. A texture on it keeps its pitch by the mapping law.
- **The section count follows `k` as well as the rail**, with the one length of error of the export.

**The language has the functions already.** The Ease algebra is a set of functions of `[0, 1]`:
`stops([…])`, `smoothstep`, `remap`, `reverse`, `bezier`. A closure `{ s -> 1 - 0.8 * s }` is the
other candidate. Both denote the same `k`. If a field on a path and an Ease are one thing, then the
sort of this plan must say so.

**Ruled by Alex on 2026-12-29:** the scale can be a pair in the reference plane of the profile, and
`twist` is the same kind of thing, a function of the position on the rail. The full form is

    X(s, p) = r(s) + F(s) · R(φ(s)) · diag(k₁(s), k₂(s)) · p

- `F(s) = [N(s) B(s)]` is the frame that the sweep carries today (`realize.rs::section_frames`):
  it turns as little as possible along the rail.
- `diag(k₁, k₂)` scales in the **reference plane** of the profile: the XY plane in which the
  author draws it, with the rail through the origin. `k₁` is along X and `k₂` along Y. One number
  means `k₁ = k₂`. Do not call these axes `u` and `v`: on a swept surface, `u` runs along the rail.
- `R(φ)` turns by the angle `φ(s)` about the tangent. Today `φ = 0`.

**The order is not free.** `R · diag ≠ diag · R` when `k₁ ≠ k₂`. The scale is in the reference
plane, so it acts first, and the twist turns the scaled profile. An author can write the two
arguments in any order.

**One function settles four old questions** of the path plan
([2026-07-26-path-layout-and-frieze.md](2026-07-26-path-layout-and-frieze.md), Part G):

| Question there | Answer |
|---|---|
| `roll:θ`, the turn at the start of a rail | `φ` constant |
| a `screw`/`twist` operator, for an auger or a twisted column | `φ(s) = n · tau · s` on a straight rail |
| twist by N turns, as in CAD | the same |
| G-b, a closed rail that does not close | the sweep spreads the defect already; `φ` adds to that |

**A helix is the sweep of a point.** Alex agreed on 2026-12-29 (DECISIONS). With a point `p` as the
profile, `X(s) = r(s) + F(s)·R(φ(s))·k(s)·p` is a curve, so the sort rule is `sweep(Point) along Path`
→ `Path`. The point `(R, 0)` on a straight rail with `φ(s) = n · tau · s` gives the helix. A spring is
then `sweep(disc(r)) along helix`. A scale that falls gives a conical spring, and several points on
a bent rail give the strands of a rope. For a point, `k` may be zero or negative, because the fold
test applies to a profile with area. Today `aitna check` accepts `sweep(point(…))` and the export fails.

A disc that stands off the axis, with a twist, is not a spring. Its sections stay normal to the
axis, so a flat coil loses almost all its thickness. The review must report that.

**A closed rail with a twist** closes when `φ(1) − φ(0)` is a symmetry of the scaled profile: a whole turn
for any profile, and a multiple of `tau / n` for one with `n`-fold symmetry. So a square section
with a quarter turn closes, and the wall joins corner `j` to corner `j + 1` at the seam. Any other
value is an error. An open ribbon with a half turn is a Möbius band. It has one side, and op-sem
§3.4 has no sort for it, so it stays an error.

**A straight rail needs sections too.** Today a segment has two rings. With a twist or a scale the
sampler must split it: a point at the reach `ρ` departs from the chord by `ρ (1 − cos(Δφ / 2))`.

**Ruled by Alex on 2026-12-29, after the blind round r56** (DECISIONS, "The section of a sweep is a function of the
position on the rail"): the spelling is a closure of `s`, with an `Ease` or a constant legal in the same place; `s` runs from
0 to 1 only; the maps `clamp`, `remap` and `smoothstep` take plain numbers; the start frame changes to
one law. BUILT in both kernels on `feat/sweep-scale-twist`. The start frame is ruled too, with `up:` and a warning
(DECISIONS, "The first direction of a swept profile"). The optional fields `Sweep.law` and `Sweep.up` and the new frame
change the format, so they go into IR 8.0. Not built: a chart for a wall whose section changes, the library function `helix`, and the carved leg.

**The questions before the round were:**
1. The spelling: arguments `scale:` and `twist:` of `sweep`, and a closure, an Ease, or both.
2. Does `s` run from 0 to 1 only, or may an author also read the distance in metres? A thread has
   a pitch in metres, and `path @ s` uses the fraction.
3. May an author state a width in metres in place of a ratio?

**The test.** Rewrite the carved leg: each scroll and each lobe becomes one sweep, and the
hand-written sections go away. A ram's horn, an auger and
a twisted column are the other three. The result must equal the sweep of today for `k = 1` and `φ = 0`,
bit for bit.
