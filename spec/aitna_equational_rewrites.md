# Aitna — Equational Rewrites (Compiler / Optimizer Layer)

Companion to `aitna_language_brief_v2_3.md`.

> **Scope note — this is NOT language semantics.** An Aitna program *denotes* a
> geometric form; that denotation is the language. Everything in this document is
> a set of **denotation-preserving rewrites** the compiler and the synthesis
> search *may* apply to go faster or emit cleaner code. A conformant Aitna
> implementation can ignore every law here and still be correct — it will just be
> slower and its search space larger. Laws change *how we compile and search*,
> never *what a program means*. This mirrors the brief's own separation of the
> program from the search procedure.

---

## 1. The model the rewriter operates on (recap)

Rewrites are sound only against a shared algebraic model:

- **Order-sorted signature.** Sorts `Solid`, `Field`, `Frame` / `FrameSet`,
  `Group`; capability facets `Faces`, `Edges` as subsorts; subtyping = subset of
  the capability lattice.
- **Capability grading.** Operations transform the capability row, they don't
  just respect it: e.g. `smooth` returns a `Solid` but *subtracts* `{Faces,
  Edges}` (a blended blob has no nameable face). Any rewrite must respect the
  resulting row (you cannot rewrite into a term that then asks for `Faces` on a
  smoothed result).
- **Interpreters = Σ-algebras per target** (SDF/raymarch, B-rep/mesh, Three
  scene graph). A rewrite is *sound* iff it preserves the denotation in the
  initial algebra — then it holds in every interpreter by homomorphism.

### Two soundness scopes (tag every law)

| Scope | Preserves | Use |
|---|---|---|
| `solid` | the denoted point-set only (part identity / named surfaces may be lost) | search, equivalence, dedup, fitness caching |
| `struct` | parts, surfaces, anchors, instancing identity | rewriting code we will actually **emit** |

### Two exactness tiers (tag every law)

| Tier | Meaning |
|---|---|
| `exact` | denotation identical |
| `approx` | identical within a tolerance (coercion round-trips, k-relaxations); the optimizer may treat as equal but must not emit as exact |

The search-space wins come almost entirely from the `solid` + `exact` set.
Emit-time rewriting is restricted to the `struct` subset.

---

## 2. The law kit

### Family 1 — Boolean lattice (`∪ ∩ ∖`)
`solid`, `exact`. Set algebra: assoc, comm, idempotence, absorption,
`a∖a=∅`, `a∪∅=a`, `a∩∅=∅`, unit/zero.
- **Order-invariance of assemblies** — a union/group of N parts has N!
  semantically identical orderings; A/C collapse them to one. (Primary discrete
  win: our assets are big additive unions of ~25 parts; never explore orderings.)
- **Dead-geometry elimination** — `a∖a`, `a∩∅`, `a∪∅` prune no-op subtrees.
- Hold **distributivity** in reserve — exponential DNF blowup; e-graph-gated only.

### Family 2 — Transform group (affine / SE(3))
`solid`+`struct`, `exact`. Composition assoc + identity + inverse;
`rotz a |> rotz b = rotz(a+b)`; translations commute; `mirror² = id`.
- **Transform fusion** → one affine per subtree. Removes the
  move-then-move vs single-move decomposition redundancy; canonical placement.

### Family 3 — Equivariance / naturality
`solid`, `exact` (with side condition). Transforms distribute over ops:
`T(a∪b)=Ta∪Tb`, `T(place(F,f))=place(T·F,f)`, `mirror(union)=union(mirror·)`.
- **Instance detection** — hoist transforms outward; identical sub-forms under
  different placement become *one template + N transforms* → `InstancedMesh` /
  linked-dup, and **shared DOF in search** (fit the template once, not per copy).
- **Side condition:** holds for isometry / uniform scale. Non-uniform scale
  distorts `smooth` radius and several others — do **not** apply across one.

### Family 4 — Symmetry-as-equation
`solid`, `exact`. `radial_n` invariant under rotation by `2π/n`; two mirrors =
a rotation (dihedral group).
- **The continuous-DOF win (dimensionality reduction, not just dedup):** the
  symmetry forces per-instance parameters *equal* (N copies × params → 1 template
  + `{count, radius}`) and restricts global phase to the fundamental domain
  `[0, 2π/n)`. This is "symmetry by construction" expressed as a law the
  optimizer exploits rather than a convention it hopes holds.

### Family 5 — Combinator fusion / definitional
`solid`+`struct`, `exact`. `radial = place(ring)`;
`place(concat A B, f) = group(place A f, place B f)`; `place(∅,f)=∅`;
`grid∘grid = grid` (aligned).
- **Sugar ↔ core freedom** (author in whichever form; compiler unifies, no
  semantic cost) and **nesting-depth reduction** → fewer distinct spellings of
  the same structure → smaller space.

### Family 6 — No-op + relaxation / bridge
`solid`, mixed. `scale 1 = id`, `offset 0 = id`, `round 0 = id`, `bevel 0 = id` (`exact`);
**`smooth(a,b,0) = union(a,b)`** (`exact` bridge); `mesh(field(x)) ≈ x`,
`field(mesh(x)) ≈ x` (`approx`, resolution-bounded).
- No-op elimination; the **smooth↔union bridge** unifies the field-leaning op
  with the neutral core (one fewer distinct primitive to search) and gives a
  **continuous relaxation** from hard to soft — an expressiveness gain (slide `k`
  instead of choosing a discrete operator).

### Family 7 — Bounds-conditional (sound approximations)
`solid`, `exact` *given the side condition*.
`AABB(a) ⊥ AABB(b) ⇒ a∩b=∅, a∖b=a, a∪b=group`; containment ⇒ absorption.
- **Cheap, sound pruning** of dominated / no-op subtrees *before the expensive
  render-fitness eval*. Disjointness-by-bounds is one-directional-sound and
  trivial. Containment needs an oracle — defer.

### Family 8 — Topology identities (`∂` / `fill`)
`solid`, `exact`. The boundary operator obeys the standard manifold laws:
**`∂∂ x = ∅`** (boundary of a boundary is empty), `∂ ∅ = ∅`, and `∂ (a ∪ b) =
∂a △ ∂b` (symmetric difference of boundaries, when interiors are disjoint).
`fill (∂ s) = s` for watertight `s` (`fill` is the partial inverse of `∂`).
- **Dead-geometry elimination at the dimension boundary** — `∂∂`, `∂∅`, and a
  `fill∘∂` round-trip collapse to no-ops, pruning whole extract→re-raise chains
  the proposer may emit. Cheap, and they shrink the canonical form.

---

## 3. Non-laws (must NOT be applied)

Encoding these is as important as the laws — they look plausible and are unsound:

- `∖` is **not** associative or commutative.
- `smooth` is **not** associative — blend order changes the effective `k`.
- Equivariance **fails across non-uniform scale** (distorts radii, blend k, bevel
  width).
- Mesh booleans are **not numerically associative** — for the mesh target even
  A/C is semantic-only, so reproducible output must fix a canonical eval order.
- Coercion round-trips are `approx`, never `exact` — do not cancel `mesh∘field`
  when emitting.

---

## 4. What the laws unlock (search-space reduction)

| Mechanism | Driven by | Payoff |
|---|---|---|
| Quotient by equivalence (canonical form, or e-graph + equality saturation) | 1–5 | search equivalence *classes*, not raw programs |
| Continuous-DOF collapse | 4 | fewer real parameters to optimize |
| Pre-eval pruning | 1, 6, 7 | fewer fitness evaluations |
| **Canonical hash → fitness memoization** | 1–6 | **reuse expensive Blender renders across cosmetically-different candidates** |
| Proposer dedup | 1–6 | don't re-score LLM variants equal-up-to-laws |

For our pipeline the memoization row dominates: fitness is a Blender render, so
collapsing "same form, different spelling" to one cache key is a direct
multiplier on optimizer throughput.

Expressiveness (vs optimization) gains are narrower: the `smooth↔union` bridge
(continuous hard→soft family) and the sugar↔core equalities (author freely).

---

## 5. Diagnostics / linting (the laws wearing a different hat)

The rewrite system is also a **linter** — for free, on the same canonicalizer.
A rewrite firing on optimizer-generated intermediates is *optimization*; the
**same rewrite firing on source the author wrote directly** is a *diagnostic*.
Three severity tiers fall out:

| Tier | Condition | Action |
|---|---|---|
| **error** | ill-typed (intrinsic) or unrealizable on target | must fix (compiler) |
| **lint / warn** | well-typed *and* well-defined, but a nontrivial source expression collapses (under the `exact` laws) to `∅`, an identity, or one of its own subterms | warn; suppressible |
| **silent** | the same collapse on an optimizer-internal term | canonicalize quietly |

**Lint catalog** (read straight off the law families):

- **Vacuous → `∅`** — `∂(closed)`, `a ∖ a`, `a ∩ (provably-disjoint b)`, `x ∖ ⊤`.
  "This produces nothing." (`∂` of a closed surface/shell is the canonical case —
  mathematically fine, almost always an intent slip, e.g. `∂ ball` written for the
  sphere *surface*.)
- **No-op / self-cancel** — `scale 1`, `bevel 0`, `∂∂ x`, `mirror(mirror x)`,
  `fill(∂ x)`. "This step does nothing."
- **Redundant / dominated** — `a ∪ (a ∩ b) → a`; `a ∪ b` with `a ⊆ b → b`.
  "Part of this is dead."

**Why warn, not error.** `∅` is a *legitimate* value — the fold base case and the
natural result of conditional/optional geometry (`count = 0`, a radius-0 fillet, a
part present only for some params); that is exactly why `empty`/`∅` is first-class.
So the discriminator is **intent-signalling**: warn only when a *nontrivial*
expression degenerates; stay silent when the author wrote the trivial form
directly. **Writing `∅`/`empty` is the suppression** ("I meant nothing here").

**Unconditional vs conditional** (mirrors the `exact` vs side-conditioned law
tags): hard-lint when the collapse holds for *all* parameter values (e.g. `x` is
provably `Closed` regardless of params → `∂x` is always `∅`); soft-or-none when it
only holds over part of the parameter space.

**ROI in the forge loop.** The proposer is precisely the author who writes `∂ ball`
meaning "the sphere surface" and gets `∅`. A static lint catches that intent bug
for free, **before** a wasted Blender render — the expensive step. Diagnostics are
tooling (this side of the program/search line), not language semantics.

### 5.1 Improvement & style suggestions (structure-improving rewrites)

The catalog above flags *degeneracies* (warn). A second, softer use of the same
machinery flags *missed structure* — a valid expression that an equivalent,
more-structured form would express better. These are the **improve** and **style**
tiers (full severity model in `aitna_operational_semantics.md` §8: error > warn >
improve > style). Each is a structure-improving rewrite tagged with a **tier** and
a **phase** (static = reads the source AST; post-opt = needs optimizer geometry),
and crucially it carries the **exact replacement code**, so the suggestion tells
the agent what to write:

| code | author wrote (LHS) | suggest (RHS) | tier | phase |
|---|---|---|---|---|
| `W-CONST` | `param x: T in v..v` (single value) | `let x = v` | warn | static |
| `I-ARRAY` | ≥3 parts = element ∘ distinct transforms | `radial`/`linear`/`grid`/`place … of {element}` | improve | static |
| `I-MIRROR` | two parts related by one-axis reflection | `mirror axis:_ of {element}` | improve | static |
| `I-LET` | a sub-expression authored 2+ times verbatim | `let s = …` then reuse `s` | improve | static |
| `I-COUPLE` | parallel joints, separate independent DOF | one driver `param`; `-> dof = driver` | improve | static |
| `I-UNIFORM` | `map count:n with {i -> e}`, `e` ignores `i` | `radial`/`place … of {e}` (Uniform) | improve | static |
| `I-DOUBLE-SIDED` | standalone `Surface{OneSided}` part | `… |> double_sided front:_ back:_` | improve | static |
| `I-PLANAR-CSG` | `cyl o h ∖ cyl i h` (a flat ring as a thin solid) | `extrude (annulus i o) h` | improve | static |
| `I-SWEEP` | a chain of segments/cyls forming a path | `sweep (circle r) along (path)` | improve | post-opt |
| `I-HULL` | a group only ever used as one outer blob | `hull (group […])` | improve | post-opt |
| `S-BEVEL` | a hard-cornered `cube`/`box`/`prism` part | `… |> bevel <r>` (DESIGN.md chamfer) | style | static |
| `S-SMOOTH` | `smooth`/`•`/`blend` (field blend) | a hard boolean / low-DOF primitive (flat-shaded look) | style | static |
| `S-NAMEDARGS` | a call with ≥3 positional args | name them (`from:`/`via:`/…) — §16.2, the #1 gen bug | style | static |
| `S-CONSTS` | a literal ≈ π, τ, π/2, e, φ … | the named constant (`pi`/`tau`/`e`/`phi`/`pi/4`…) | style | static |
| `S-ANNOTATE` | a `let` with a non-obvious RHS, no `: T` | add the sort annotation (§16.1, local reasoning) | style | static |
| `S-NAMING` | a 1–2-char `param`/`let`/`part` name | a self-evident name (`feet_radius` not `feet_r`, §16.6) | style | static |
| `S-MAGIC` | a non-trivial literal repeated 3+ times | extract a named `let`/`param` | style | static |
| `S-SQRT` | `sqrt(x)` (keyword form) | `√x` / `√(…)` shorthand (glued operand) | style | static |

**Style profiles** bundle the opt-in rules: **`art`** = `bevel`,`smooth` (DESIGN.md
art direction); **`house`** = `namedargs`,`consts`,`annotate`,`naming`,`magic`
(§16 authoring conventions); plus `all`. A forge run generating training data might
keep `house` always-on (or promote it to `W-*`); a human sketching leaves style off.

The discriminators that keep these suggestions (not warnings): they fire only on a
**strong, specific** structural signal, each **disappears once applied** (an
applied rewrite no longer matches its own LHS), and **style is opt-in per rule**
(`--style=bevel`). Many flagged forms are legitimately intentional — separate
named parts, an asymmetric pair, a deliberately hard edge — which is exactly why
they sit below *warn*. `I-PLANAR-CSG` is a **static** idiom detector (it matches the
thin-solid ring `cyl o h ∖ cyl i h` directly in the source AST) and ships in the
checker now that planar surface CSG is implemented. `I-SWEEP`/`I-HULL` are
**post-opt**: they need realized geometry, so they emit after the optimizer, while
everything else emits in the fast static phase first (so the agent can fix-and-bail early).

---

## 6. Engineering the rewriter

- **Confluence / termination.** A/C is not orientable as a rewrite. v1: canonical
  ordering of commutative operands (sort by a total key). Later: AC-matching in an
  **e-graph**, which also resolves the **directionality** problem — fuse-transforms
  vs hoist-for-instancing pull opposite ways, so keep both and extract per cost
  model via equality saturation.
- **Bounds oracle.** AABB (and optionally convex-hull) per node enables Family 7
  cheaply and soundly (disjointness only; containment is harder, deferred).
- **Sound-by-construction.** Every rewrite carries its `scope` and `exactness`
  tags; the search path may use the full `solid` set, the emit path only `struct`.

---

## 7. v1 plan (minimal, ROI-ordered)

Do **not** build full equality saturation first. Commit to **signature + a small
`solid`/`exact` search-only kit**: boolean A/C/units/dead-elim (1), transform
fusion (2), equivariance-hoist (3), symmetry fundamental-domain (4), no-op
elimination (6), disjointness-by-bounds (7).

Wire it to exactly three uses, in this order:

1. **Canonical hashing → fitness cache** (biggest multiplier; render reuse).
2. **Symmetry-driven parameter collapse** (continuous-DOF reduction).
3. **Bounds pruning** (drop no-op subtrees before render).
4. **Linting** (§5) — free off the same canonicalizer: warn when author source
   collapses to `∅`/identity. Pure win, no extra machinery.

Defer: distributivity, containment oracle, the e-graph. Keep emit-time rewriting
on the `struct` subset only.

---

## Appendix — quick reference

| # | Family | Scope | Exact | Primary unlock |
|---|---|---|---|---|
| 1 | Boolean lattice | solid | ✓ | order-invariance; dead-elim |
| 2 | Transform group | solid+struct | ✓ | transform fusion |
| 3 | Equivariance | solid | ✓* | instance DOF-sharing |
| 4 | Symmetry-as-equation | solid | ✓ | continuous-DOF collapse |
| 5 | Combinator fusion | solid+struct | ✓ | sugar↔core; depth reduction |
| 6 | No-op / bridge | solid | ✓ / approx | smooth↔union; relaxation |
| 7 | Bounds-conditional | solid | ✓* | cheap sound pruning |
| 8 | Topology (`∂`/`fill`) | solid | ✓ | `∂∂=∅`; collapse extract→re-raise chains |

`*` carries a side condition (no non-uniform scale across an equivariance;
disjoint bounds for Family 7).
