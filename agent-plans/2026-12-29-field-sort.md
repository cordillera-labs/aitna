# `Field` as a sort, beside the algebra of shapes

**Status: DESIGN DRAFT / UNRATIFIED (2026-12-29).** The user proposed the direction:
revisit the ordered algebra of 3-D shapes, make the mathematics of fields principled, and
turn textures, colours and displacement into a field sort. No spelling here is approved.

It is the base for
[2026-12-29-posed-form-denotation.md](2026-12-29-posed-form-denotation.md). It takes its
consumers from
[2026-11-04-domain-field-algebra-and-specialized-consumers.md](2026-11-04-domain-field-algebra-and-specialized-consumers.md).

## 1. What exists

- **Shapes have an algebra.** `∪`, `∩` and `∖` on `Solid` are the operations on sets, and
  the sets have the order `⊆`. A row of capabilities (`Field`, `Faces`, `Edges`, …) says
  what a value can do (op-sem §2, §3).
- **`Texture` is already a sort of fields** (DECISIONS, R2): scalar fields form a ring, and
  colour fields form a module over it. It is limited to appearance.
- **Three other places have a scalar algebra of their own:** the weights and masks of
  PR #47, the footprints of relief, and the grids of `sdf.rs`.
- **The word `Field` has a second meaning.** It is a capability of `Solid`: `smoothmin`
  needs it, and a scale that is not uniform drops it. Mathematically each solid has a
  distance, also a stretched one. So the capability speaks of an evaluator, not of the
  solid. That is why `smoothmin` refuses a stretched sphere.

## 2. Two algebras and two bridges

**A shape is a set of points. A field is a function `f : D → V`.** They are different
sorts, and an explicit operation goes from one to the other:

```text
distance : Solid → Field{Space, Distance}       the signed Euclidean distance, exact
inside   : Field{Space, Distance} → Solid       { x : f(x) ≤ 0 }
```

`inside(distance(s)) = s`. The other direction does not hold: `distance(inside(f))` is
usually not `f`, because the set forgets the field.

**The order connects them.** Let `f ≤ g` mean `f(x) ≤ g(x)` at each point. Then `f ≤ g`
gives `inside(f) ⊇ inside(g)`, and:

```text
inside(min(f, g)) = inside(f) ∪ inside(g)
inside(max(f, g)) = inside(f) ∩ inside(g)
```

So the ordered part of the field algebra carries the boolean algebra of the solids. A
blend is a function `B(f₁, …, fₙ) ≤ min(f₁, …, fₙ)`: it contains the union and fills the
joins. This is one law to test for each blend, old or new.

**It settles the nested blend.** Inside the field algebra, a blend of a blend uses the
values, and a shader can compute it. A blend of two *solids* takes `distance` of each one
first. Today `smoothmin(smoothmin(a, b), c)` hides that step, and the author cannot say
which one is meant.

## 3. The sort

`Field{D, V}` has a domain and a value type.

| | Members |
|---|---|
| Domains `D` | the space of a part, the surface of a part, a chart, a path, the poses of a joint, time |
| Values `V` | number, ratio, distance, angle, colour, direction |

The values bring the operations, and nothing more is allowed:

- A number field scales each field. A distance field adds to a distance field. A colour
  field mixes with a colour field. A distance plus a colour is `E-SORT`.
- `min`, `max` and a blend need an ordered `V`. Colour has no order, so it has none.
- **A plain value is a constant field.** `0.02` and a field of distances fit the same slot.
- **Pullback** `f ∘ φ` reads a field through a map `φ : E → D`. It keeps each operation:
  `(f + g) ∘ φ = f ∘ φ + g ∘ φ`. The maps are those of the posed-form plan, §3.
- Two fields combine only on one domain. The compiler may insert a map where only one is
  possible, for example from a part's space to its stock frame. In each other case it asks.

**A field has a row of capabilities too**, computed from its parts:

| Capability | Who needs it |
|---|---|
| `Bounded{lo, hi}` | a mask (0 to 1), a height (the limit of §3 of the posed-form plan) |
| `Slope{L}`, an upper bound of the gradient | a shader that marches rays |
| `Distance`, the field is a true distance | an exact `offset`, `thicken`, `shell` |
| `Smooth` | a normal from the gradient, a shading normal |

`offset(s, d)` is then `inside(distance(s) − d)`. It is exact on a true distance, and only
approximate on a blend. Today no check tells the two apart.

## 4. What becomes one thing

| Today | As fields |
|---|---|
| `Texture` | `Field{Surface, Colour}` or `Field{Surface, ratio}` |
| a material channel | a slot for a field of its type |
| `bump:`, `normal:` with a height | `Field{Surface, distance}`, for the shading only |
| `displace` | the same height, for the form |
| the radius of a sweep along its path | `Field{Path, distance}` |
| `Ease`, `trajectory:` | `Field{Time, V}` |
| a correction from a joint | `Field{Pose, V}` |
| the volumetric textures and the wood grain | `Field{Space, V}` |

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

1. **On paper:** write the laws of §2 and §3 as judgments beside op-sem §2 and §3. List
   each use of the capability `Field` and give it a new name, for example `Distance`.
2. **Laws in the generative tester:** the two order laws, the blend law, and pullback.
3. **One evaluator** for the present `Texture`, with no change of output (goldens hold).
4. **The solid side:** `distance`, `inside` and the symmetric blend, for the experiment of
   the posed-form plan.
5. **Heights**, then paths and poses. A blind eval decides each spelling.

## 7. Rulings that it needs

- Is `Field` the name of the sort? A reader knows it from physics and graphics. An author
  may never need to write it, as few authors write `Texture`.
- Are `distance` and `inside` words of the language, or only of the spec?
- `smoothmin(a, b)` of solids: keep it as sugar for the exact form with `distance`, or make
  it an error that names the blend of `n` pieces?
