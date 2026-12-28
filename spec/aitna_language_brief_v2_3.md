# Aitna Language Brief v2.3

Aitna (Greek **Αἴτνα**, the original name of Mount Etna, under which Hephaestus'
forge was said to lie — hence the volcanic-forge identity) is a domain-specific
language for **authored, composable, typed 3D form**. A program *denotes a
geometric form*; it does **not** describe an implementation. Backends —
Blender `bpy`, Three.js scene graphs, and SDF/raymarch fields — are
*interpreters* of that denotation, so the same program can be realized as a mesh,
a scene graph, or a distance field depending on the transpilation/rendering
target.

The language is a small algebra of shapes and transforms with first-class
**typed parameters, named parts, frames, anchors, and surfaces**, so authored
structure survives lowering instead of being flattened to anonymous geometry too
early.

---

## Changelog

### Post-v2.3 (spec clarifications — closing the subagent-eval design questions)

- **Rest pose** (§10) — `attach` (0-DOF, Frame) *seats* a part (origin→anchor); a
  joint (1-DOF, Path) *pivots in place* (part authored at rest, anchor = pivot, DOF
  zero at default). You do not `attach` before jointing. (Denotational; no checker
  change.) Resolves the walker-bot agent's ambiguity.
- **Placement semantics** (§9.2a) — formalized: an element is built in its own local
  frame, then the placement pose is applied on top (an inner `move` is carried by
  the placement; `radial`/`linear`/`grid` are not auto-centred; `connect` pairs by
  index; `world` is the only escape). Already-determined intent, now written down.

### Post-v2.3 (implemented in the reference checker)

- **Four-tier diagnostics + more suggestions** (op-sem §8; rewrites §5.1) — added a
  **style** tier (`S-*`, off by default, **opt-in per rule** `--style=bevel,…`)
  below improve, for art-direction + house-style nudges, bundled into **profiles**
  (`art` = bevel/smooth; `house` = namedargs/consts/annotate/naming/magic; `all`):
  `S-BEVEL` (chamfer hard corners), `S-SMOOTH` (flag field blends vs flat-shaded),
  `S-NAMEDARGS` (≥3 positional args → name them), `S-CONSTS` (literal ≈ π/τ/e/φ →
  named constant; constants now `pi`, `tau`, `e`, `phi`, `plastic`, `supergolden`,
  and provisional `varpi`/`ϖ` lemniscate), `S-ANNOTATE`, `S-NAMING`,
  `S-MAGIC`, `S-SQRT` (`sqrt(x)` → `√x`). Also added **`√`** as glued sugar for
  `sqrt` (`√2`, `√(a+b)`; `√ 2`/`√x` are `E-PARSE`). New static improvements
  `I-ARRAY` (repeated parts → a
  combinator), `I-MIRROR` (a reflected pair → `mirror`), `I-LET` (duplicated
  sub-expression → bind a `let`), `I-DOUBLE-SIDED` (standalone one-sided flat). New
  warning `W-CONST` (a single-value `param` → use a `let`). Suggestions derive from
  the rewrite catalog (each carries the exact replacement code) and emit in two
  phases: cheap **static** checks first (so the author can fix-and-bail before
  geometry is realized), heavier **post-realize** ones (`I-SWEEP`, `I-HULL`) after.
  Implemented + tested (`aitna/`); the post-realize ones are defined but not run in
  the static checker (no realized geometry there). `I-PLANAR-CSG` is a **static** idiom detector
  (`cyl o h ∖ cyl i h` → `extrude (annulus i o) h`) and ships in the checker.

- **Joints in a group — three tiers** (§10) — instancing a jointed sub-shape:
  Uniform `place`/`radial`/`ring` ⇒ **one shared DOF** (automatic, instanced);
  `map count:n of { i -> sub(dof: f(driver, i)) }` ⇒ **per-instance derived DOF**
  off one driver (a phased octopod gait); explicit parts ⇒ **independent** DOF.
  Cross-shape references now resolve; a sub-shape's drivable params/DOF can be bound
  by name at the instancing site (unknown name = error). New `I-UNIFORM` improvement
  nudges a `map` that ignores its index toward a Uniform combinator. Implemented +
  tested (`aitna/`).

- **Improvement diagnostics — a third severity tier** (`I-*`) below error and
  lint: a *suggestion* that a valid program could use an operation the author may
  not know about. Never a warning (many flagged cases are perfectly fine),
  suppressible (`--no-improve`), never affects validity. First detector
  **`I-COUPLE`**: ≥ 2 same-kind joints driving structurally-parallel geometry
  (same construction modulo numbers — a mirrored pair) with separate independent
  DOF params of equal kind + domain → suggests coupling them to one driver (§10).
  Fires only while independent; silent once coupled or when domains differ.
  Implemented + tested (`aitna/`).

- **Param kinds are distinct types** (§6) — `angle`/`distance`/`length`/`count`/
  `index`/`scale`/`ratio`/`bool` are distinct numeric types (kind explicit at the
  binding = local reasoning), interconvertible with raw numbers for arithmetic.
  Each has a **wide hard math domain** (default = everything mathematically valid)
  and a **soft natural band** that only *lints* (`W-RANGE`): e.g. `angle` ranges
  over all reals but warns beyond `±tau`; `ratio` warns outside `[0,1]`; `length`
  hard-requires `≥ 0`; `count`/`index` hard-require non-negative integers; the
  default must lie in the declared domain. Implemented + tested (`aitna/`).

- **Side-names survive `thicken` / `extrude`** (§9.5, §3.3) — `thicken`/`extrude`
  of a `Surface{TwoSided}` lifts its `front`/`back` side-names onto the two offset
  faces of the resulting solid, as named material-bindable faces (so a thickened
  double-sided sign keeps its two sponsor materials). A `OneSided` surface raised
  yields a plain solid with no auto-named faces. Implemented + tested (`aitna/`).

- **Coupled DOF** (§10, §11) — a joint's freed DOF may be **derived** rather than
  independent: `-> name = expr` (a `let`-derivation of driver `param`s), alongside
  the existing independent `-> name: kind in domain = default`. No new machinery —
  it is the §11 param-vs-`let` rule applied to joints. Lets one driver knob move
  many joints (grippers, mirrored legs, scissor lifts, geared pairs), guarantees
  linked parts move together, and *reduces* independent DOF. Structural coupling
  only (open chains / algebraic relations), never a kinematic-loop solve (no
  solver, per §11). Implemented + tested (`aitna/`).

### Post-v2.3

- **Planar surface CSG** (§9.5, §3.3) — `∪`/`∩`/`∖` overloaded on **coplanar
  `Surface{Planar}`** operands → `Surface{Planar, OneSided, Edges}`, a 2-D CSG
  yielding multi-contour (holed) planar regions. This makes holed/multi-contour
  *profiles* first-class for `extrude`/`revolve`/`loft`/`sweep` (perforated panels,
  gears, hollow turned parts, annular tubes) and for standalone flats (decals,
  logos). `annulus inner outer` is sugar for `disc outer ∖ disc inner`.
  **Implemented + tested** (`aitna/`); surfaced by the subagent-authoring eval
  (agents repeatedly reached for `disc ∖ disc`). Ships with the static
  `I-PLANAR-CSG` improvement (thin-solid ring idiom → profile form).

  Still future: curved/non-planar **surface trimming** (`surface ∩ halfspace`,
  trim-by-curve) is explicitly a *separate* op (3-D cutter, open trimmed sheet),
  not part of this coplanar-2-D overload.

## Changelog from Etna v2.2

- **Renamed** Etna → Aitna (no name collision).
- **Typed geometry** is now the spine of the language (new §3). Geometry values
  carry an *order-sorted capability type*; the compiler surfaces an error for any
  operation invalid on a value or unrealizable on the chosen target.
- Semantics recast as **denotational with per-target interpreters** (§2). The
  canonical denotation is a *labeled structure tree*; SDF is one interpreter, not
  the core.
- `smoothmin` **demoted** from precedence-privilege to a capability-gated
  (`Field`) operator (§5).
- Fixes: **radians everywhere** (+ `deg()` sugar); `radial` spacing **derived
  from count**; `cube (x, y, z)` vector form lowering to *applied* geometry;
  **faceting/`sides` removed** from the language (it is tessellation — use the
  `prism` primitive when you mean a faceted solid).
- `emit` defaults to a **group of parts** (identity preserved); boolean-`emit` is
  a special case (§4, §9).
- **Combinators extended** with first-class `Frame`s and `ring` / `place` /
  `connect` / `strut`, plus `mirror`, `sweep`, and detail generators; `loft`
  restated denotationally (§9).
- **Dimensional sorts** — added `Path` (1D) and `Surface` (2D) alongside `Solid`
  (3D), with surface-only primitives (`disc`, `quad`, `ngon`, `polygon`, `plane`)
  for game flats / loft profiles / attachment handles, the `Planar` and
  `OneSided`/`TwoSided` facets, and the dimension-ladder ops (`extrude`,
  `revolve`, extraction). Capabilities reframed as **extractability of
  lower-dimensional structure** (§3.1, §7, §9.5).
- **`cone`** gains an optional top radius (a frustum is a truncated cone); added
  the **`superfrustum`** primitive (SuperFit, `Solid{Field}`, additive — does not
  replace the canonical primitives) (§7).
- **Anchors gain a dimension** — `Frame` (0-D) / `Path` (1-D) / `Surface` (2-D);
  the dimension sets which DOF a mate leaves free. 1-D anchors add **joints**
  (`hinge` / `slide`) whose freed DOF is a typed `param` — riggable and animatable
  (conveyors, articulated robots), and exposed as part of the asset's interface (§10).
- **General-modeling completeness pass** — added the `Closed` facet (`Path` /
  `Surface`), `Planar` extended to `Path`, the `Uniform` (instanceable) `Group`
  facet, the polymorphic **`empty` / `∅`**, the **`halfspace`** cutting primitive,
  `∂` / **`boundary`** as the uniform dimension-lowering op (with `∂∂ = ∅`),
  **`fill`** (its partial inverse), and **`thicken` / `shell`**; `loft` / `extrude`
  / `fill` now gate on `Closed` (§3.1, §5, §7, §9.5).
- **Evaluation operator `@` / `at`** — locate a spot on a parametric value
  (`path @ t`, `surf @ (u, v)`), returning a `Frame` on oriented inputs; a *range*
  yields a same-sort sub-piece (`path @ 0.2..0.6`). Non-unique lowering is
  resolved by a typed param (`index`/`choice` for discrete, `ratio`/coord for
  continuous) (§9.5).
- **Provenance & references** (§3.8) — three provenances: *authored* (own params),
  *constructed* (combinators expose their own typed params — e.g. `radial`'s
  `{n, r}` — with structure fixed by construction, **not** zero-DOF), and
  *referenced* (extraction / selection / `@` are views that track their source and
  add no DOF beyond a selector coord). Anti-drift = sharing, not duplication;
  "derive, don't re-author." No `freeze` (materialisation is automatic at export);
  evaluated after no real modeling use case was found.
- Added **coercions**, **target-polymorphism / portability**, and **backend
  conformance invariants** (§3.6, §3.7, §13).
- **Equational laws are explicitly out of the language** — they are a compiler /
  canonicalization layer, specified separately in
  `aitna_equational_rewrites.md`.
- **Agent-authoring pass (local-reasoning goal, §1/§16)** — three binding forms
  `let` / `fn` / `part` with a stated contract; **parts emit by default** (`emit`
  is an optional override, not bookkeeping); one **coordinate-space rule** (local
  unless `world`, §4); **named-argument** convention for multi-arg ops;
  explicit **purity / lexical-capture / order-independence** model (§12);
  self-evident-names rule; `Frame` fields (`origin`/`normal`/`up`/`right`).
- **Modules** (§4) — `import "lib" as p` → `p.name`; no `export` (scope is the
  public/private line: top-level importable, nested private); imports always
  namespaced. **`group` vs `union`** signature note (§6). `param`/`where` stated as
  **compile-time** checks (§11). §16 is now an **Agent cheatsheet** (compact algebra
  + sorts/facets + operator/combinator map + bindings) before the conventions.
- **Constraint semantics decided** (§11) — no solver, by design. Equalities are
  `let` derivations (params stay independent free variables; the `let` graph is
  acyclic — cycles error); `where` is a pure compile-time **validity predicate**
  (checked, never back-solved); geometric relations go to `attach`/anchors.
  Making search efficient under tight `where`s (domain narrowing) is a
  denotation-preserving **search-layer** job, not a language guarantee. Cheatsheet
  shows the route-by-kind usage.
- **Capability grading made complete** (§3.3) — the preserve / drop / add table,
  one rule per op (primitives, transforms, booleans, build/extract, coercions),
  under five governing patterns (isometries preserve; non-uniform scale degrades
  `Field`; curvature-introducing ops yield `{Field}`; coercions swap; extraction
  caps depend on the source). Turns "the compiler checks caps" from one `smooth`
  example into a checkable table; cross-linked from the cheatsheet.
- **Cheatsheet is now example-driven** (§16) — every non-obvious construct carries
  a minimal inline example (sorts↔producing primitives, each capability's gating
  op, every operator / build / extract / combinator, `attach` per anchor dimension,
  and role bindings as real syntax) so an agent can learn the language from the
  cheatsheet alone rather than from prose + comments.
- **`attach` — the assembly op** (§10) — aligns a shape's anchor frame onto a
  target anchor (rigid, `by:` default = the shape's `origin`). **Residual DOF =
  the anchor's dimension, and every freed DOF must be pinned or a declared `param`
  — an unaccounted DOF is a compile error** (no implicit params, §3.8). `hinge` /
  `slide` are `attach` over a `Path` anchor whose one DOF param is *required*;
  Frame anchor → rigid; Surface anchor → pin `at:(u,v) roll:θ` or declare params
  (with omitted `roll:` meaning `0` only when `at:(u,v)` is fully pinned).
- **Role bindings + `surface` sharpened** (§4, §10) — `anchor` / `surface` / `joint`
  folded into the binding taxonomy as *role bindings* (not a third declaration
  system); stated the **Capital = sort / lowercase = keyword** convention. `surface`
  reframed as the **named region-selector** of a solid (face / projection / group),
  *not needed* for a standalone `Surface` part — dropped the redundant
  `surface screen = readout` from the rig example.
- **Delimiters de-overloaded** — one bracket, one meaning: **`(a,b,c)`** vector,
  **`[a,b,c]`** list (+ subscript), **`<a,b,c>`** choice set, **`a..b`** range,
  **`{…}`** block/closure. Vec literals moved `[0 0 1]` → `(0, 0, 1)`; choice
  domains `[3,4,6]` → `<3,4,6>`; `emit` now takes a `[…]` list; `@` ranges use
  `..`; the `choice<T>` generic is dropped (element type inferred from the set).

---

## 1. Design goals

Six constraints carry over from v2.2: one symbol, one meaning; agent-friendly
surface syntax; human-readable and token-efficient notation; explicit closure
syntax; composability preserved rather than flattened to mesh too early; and a
clean split between the **program** (typed parameters, geometry, structure) and
**how those parameters get their values** (set when a reusable asset is imported,
or swept by an animation timeline — all outside the language).

v2.3 adds a seventh: **define geometry, not implementation.** No construct names
how it is realized; each names the *form* it denotes. Where a form is only
meaningful in some representations (a smooth blend is a field operation; a named
face is a boundary one), the **type system** makes that explicit and the compiler
enforces it, rather than the language pretending every operation is universal.

And an eighth, the one that governs the surface syntax: **an agent must be able
to write correct Aitna with purely local reasoning.** The checkable form of this:
*you can determine the kind, the coordinate frame, and the effect of any line
without reading the rest of the file.* It is what generates the conventions in
§16 — types visible at the binding, one coordinate-space rule, named arguments,
and a pure evaluation model — and it is the bar a feature must clear: if a
competent reader has to guess a value's sort, frame, or whether it's emitted, the
syntax has failed even when the semantics are sound.

---

## 2. Semantic model

A program **denotes a form**. A backend is an **interpreter** (a Σ-algebra): it
supplies a carrier (meshes / scene nodes / distance fields) and an
interpretation of every operation. Compilation is the homomorphism from the
program's term tree into the target.

The **canonical denotation is a labeled structure tree** — a CSG/transform tree
whose nodes keep their identity (parts, frames, anchors, surfaces, instancing).
This is what lowers faithfully to Blender objects and Three `Object3D`
hierarchies. A backend *may* additionally evaluate nodes as signed-distance
fields (the SDF interpreter), but the field view is one interpretation, not the
core; the structure layer is primary so authored identity is never lost.

Two authoring forms (unchanged): compact **expression form** for shape algebra,
and **object form** (`shape { … }`) for structured reusable assets.

---

## 3. Typed geometry

This is the spine of v2.3. It is **an order-sorted algebraic type system** (a
many-sorted signature with subtyping) — *not* algebraic data types. It exists so
that maximum expressiveness (keep `smooth` **and** named `surface`s) stays
coherent: the compiler rejects the incoherent combinations instead of the
language banning the operators.

### 3.1 Sorts and capability rows

Every geometry value has a **sort** (its dimension) plus a **capability row** —
the lower-dimensional structure you can extract from it.

**Sorts = dimension:**

| Sort | Dim | Meaning |
|---|---|---|
| `Point` | 0 | a position (the geometry behind `Frame`/anchors) |
| `Path` | 1 | a curve — sweep profiles, loft rails, edges |
| `Surface` | 2 | a filled 2-D region (2-manifold) — flats, loft profiles, faces |
| `Solid` | 3 | a region of space (volumetric form) |
| `Frame` / `FrameSet` | — | geometry-free pose(s) |
| `Group a` | — | a collection of `a` (heterogeneous assembly, or `Uniform` instance set) |

Every sort has an **empty** value `∅` (the lattice bottom `⊥` — identity for `∪`,
result of `a ∖ a`); see §6. The dual (an unbounded "universe") is deliberately
*not* constructible — for the bounded-useful case use a `halfspace` (§7).

**Capabilities = extractability of lower-dimensional structure (+ field):**

| Facet | On | Meaning |
|---|---|---|
| `Field` | `Solid` | evaluable as a signed-distance field |
| `Faces` | `Solid` | boundary surfaces extractable as `Surface`s (`faces`, `surface`, `loft`) |
| `Edges` | `Solid`, `Surface` | edges extractable as `Path`s (selective `bevel`, `∂`) |
| `Planar` | `Surface`, `Path` | lies in a single plane (gates 2D fusion / `extrude` / `inset` / planar `fill`) |
| `Closed` | `Path`, `Surface` | no free boundary — a loop / a watertight shell (gates `fill`, `loft`/`extrude` profiles) |
| `OneSided` / `TwoSided` | `Surface` | orientation: one front normal, or two named sides (§9.5) |
| `Framed` | `Path` | carries a frame-field (a consistent normal/up at each station) — needed for `sweep`, curve distribution, and 1-D anchors (§10) |
| `Incident` | `Surface`, `Path` | a face/edge that lies on a `Solid`'s boundary (a true B-rep feature), not a free `Surface`/`Path`. Produced by `planar`/`cylindrical`/… `on s`, `faces`, `edges`, `∂ solid`; propagates through `∂`/`∩`/`@`. **Required of `bevel`/`round` edge selectors** (§10) |
| `Uniform` | `Group` | every element is the *same* form (instanceable → `InstancedMesh` / linked dup) |

Orientation is one concept applied per dimension: `Frame` is an oriented `Point`,
`Path{Framed}` an oriented curve, `Surface{OneSided}` an oriented sheet.

A primitive `cube` is `Solid{Field, Faces, Edges}` — you can pull off its 6
face-`Surface`s and 12 edge-`Path`s. Composition *transforms* the row (see
grading): `smoothmin(a, b)` is `Solid{Field}` — it **drops** `Faces` and `Edges`
(a blended blob has no extractable nameable face), and `superfrustum` is likewise
`Solid{Field}` (its boundary structure is parameter-dependent, §7). Subtyping is
subset, so `Solid{Field,Faces,Edges} <: Solid{Faces}` and
`Surface{Planar,OneSided} <: Surface`.

### 3.2 Subtyping

Subtyping is **subset of the capability lattice**: `Solid{Field,Faces,Edges} <:
Solid{Faces}`. An operation requiring `Solid{Faces}` accepts any value whose row
includes `Faces`.

### 3.3 Capability grading (preserve / drop / add rules)

Every operation is typed by **how it transforms the capability row** — which
facets carry through, which it drops, which it adds. This is not one global rule
but a small transfer table, one entry per op; together with §3.4 it is what makes
the type checkable (read the input rows, apply the op's rule, type the output).
Five patterns govern the table:

1. **Isometries preserve everything** — `move` / `rotate` / *uniform* `scale`
   return the input row unchanged.
2. **Non-uniform `scale` keeps boundary caps, degrades `Field`** — `Faces` /
   `Edges` / `Planar` / `Closed` survive (affine maps keep planarity & topology);
   the signed-distance metric does not, so `Field` drops.
3. **Curvature-introducing ops yield `{Field}` only** — `smoothmin`, `sweep`, `loft`,
   `revolve`, `superfrustum` make a curved boundary with no nameable flat face, so
   they **drop** `Faces` / `Edges`.
4. **Coercions swap representation caps explicitly** (their whole purpose).
5. **Extraction's output caps depend on the source** — a face off a `cube` is
   `Planar`; one off a curved solid is not.

The per-op rules:

```
Primitives (introduce)
  cube · box · prism · cyl · cone   -> Solid{Field, Faces, Edges}
  sphere · superfrustum             -> Solid{Field}
  halfspace                         -> Solid{Field, Faces}
  disc · quad · ngon · polygon
    · annulus · sector              -> Surface{Planar, OneSided, Edges}   (open rim, NOT Closed)
  circle · rect                     -> Path{Closed, Planar, Framed}
  catmull · polyline · arc · elbow  -> Path{Framed}

Transforms
  move · rotate · uniform scale     -> row unchanged
  non-uniform scale                 -> keep Faces/Edges/Planar/Closed ; DROP Field
  bevel        Solid{Edges}         -> Solid{Faces}              (CONSUMES Edges)

Booleans
  a ∪ b · a ∩ b · a ∖ b            -> Solid{ Field iff both inputs Field, Faces, Edges }
       (overloaded: coplanar Surface{Planar}² -> Surface{Planar,OneSided,Edges}; §9.5)
  smoothmin(a,b,k) Solid{Field}²    -> Solid{Field}              (DROP Faces, Edges)

Metric offset (NOT field-gated — single-shape offset is native to every target)
  offset d · round r   Solid        -> Solid                     (row unchanged)
                       Surface{Planar} -> Surface{Planar}        (2-D contour inset/outset)
  shell t   Surface                 -> Solid{Field, Faces, Edges}   (lift to slab; = thicken)
            Solid                   -> Solid                        (hollow to a wall; row unchanged)

Build ↑
  extrude   Surface{Planar}         -> Solid{Field, Faces, Edges}
  thicken   Surface                 -> Solid{Field, Faces, Edges}
       (if the input is TwoSided, its front/back side-names are LIFTED onto the two offset faces; §9.5)
  revolve p         Surface|Closed p -> Solid{Field}             (solid of revolution)
                    open Path p      -> Surface{OneSided, Edges}  (surface of revolution / shell)
  loft a b          both cappable    -> Solid{Field}              (capped; cappable = Surface | closed Path)
                    both open Path   -> Surface{OneSided, Edges}  (ruled, uncapped)
                    one of each       -> E-CAP                      (a loop can't rule onto an open arc)
  sweep p along r   Closed p         -> Solid{Field}              (tube)
                    open Path p      -> Surface{OneSided, Edges}  (ruled ribbon strip)
  fill      Path{Closed,Planar}     -> Surface{Planar, OneSided, Edges}
            Surface{Closed}         -> Solid{Field, …}

Extract ↓
  ∂   Solid -> Surface{Closed} ; Surface -> Path{Closed} ; Path -> Point…   (∂∂ = ∅)
  faces   Solid{Faces}   -> [Surface{OneSided, Edges, +Planar iff the face is flat}]
  edges   Solid|Surface{Edges} -> [Path{Framed}]
  section Solid          -> Surface{Planar, OneSided}

Coercions (representation swap)
  mesh(f)   Solid{Field} -> Solid{Faces, Edges}     (DROP Field, ADD Faces/Edges; approximate)
  field(s)  Solid        -> Solid{Field}            (ADD Field, DROP Faces/Edges)
  hull(g)   Group | value -> Solid{Field, Faces, Edges}, or Surface{Planar} in one plane

Role / detail ops
  surface   Solid{Faces} -> Surface   (names a selected face; §10)
  panelize · greeble · inset   on Surface{Planar} -> parts; host row unchanged
```

### 3.4 Two judgments (both surfaced as compile errors)

1. **Intrinsic** — is the operation well-typed on its operands' rows?
   (`surface` on a smoothed solid → error: no `Faces`.)
2. **Target** — can the chosen backend realize what the program needs (field
   eval? boolean? remesh?)? An expression can be intrinsically fine but
   unrealizable on a target (e.g. `smooth` to a mesh backend with no remesh).

### 3.5 Inference

Types are **inferred**, never annotated. Leaves carry known rows; operators
propagate them bidirectionally. The surface syntax stays exactly as terse as
v2.2 — authors write geometry and read errors. Because agents repair compile
errors well, diagnostics are part of the spec: every type error must be
**localized and carry a repair hint** ("`loft` needs both sides to expose a face;
`blob` from `smooth` at line 12 has none — `hull` it, or loft profiles instead").

### 3.6 Coercions

Representation crossings are **explicit, typed operations** — never implicit:

```
mesh  field_expr            -- Field -> Solid{Faces, Edges}   (sample to boundary)
field solid_expr            -- Solid -> Solid{Field}          (distance field of)
hull  group_expr            -- Group -> Solid{Faces}          (convex hull of all points)
```

Sampling a field to a boundary *is* a geometric operation, so coercions don't
violate "define geometry, not implementation"; implicit coercion would.

### 3.7 Target capabilities & portability

A target declares the capabilities it can realize. **Target-polymorphic** code
uses only the *total/neutral core* (primitives, affine transforms, booleans,
instancing, mirror, sweep) and is therefore realizable on **every** backend —
this is a derivable judgment. Require **library / combinator code to typecheck as
target-polymorphic**; one-off assets may bind to a single backend and use its
full capability set. Without this, "works with any target" silently degrades into
"worked on the one I tried."

### 3.8 Provenance, references & DOF

A value's **provenance** determines where its degrees of freedom come from. The
one invariant: **DOF only ever come from explicit `param`s — a value has no hidden
state.** Beyond that, three provenances behave differently:

- **Authored** — a primitive (`cube`, `disc`) or a `part` with `param`s — *owns*
  its parameters; these are search DOF.
- **Constructed** — a combinator/operator over inputs (`radial`, `ring`,
  `connect`, `sweep`, `loft`, transforms, booleans) — *builds new* geometry and
  exposes **its own typed params** as DOF. `radial count:n radius:r` adds `{n, r}`;
  combinators are *not* zero-DOF. What they guarantee instead is **structure by
  construction**: the internal multiplicity can't drift — `radial`'s `n` copies
  share `{n, r}` so they stay a symmetric set; `connect`'s struts are derived from
  the two rings. Few, structured DOF — not none.
- **Referenced (a view)** — extraction (`∂`, `faces`, `edges`), selection
  (`planar on X`, `(edges X)[k]`), evaluation (`@` / `at`) — picks out a
  sub-structure of a *source*. The geometry is a pure function of the source, so a
  reference **adds no geometry DOF of its own** (only its explicit selector
  coordinate, `k`/`t`, if you leave that a `param`) and **tracks its source** —
  when the source's params move, the reference re-derives to match.

The anti-drift guarantee is therefore about **sharing, not duplication**: a
reference re-derives from its source instead of copying it, and a combinator fixes
its relationships by construction. Nothing acquires *independent* DOF that could
diverge from what it was derived from.

**Using it correctly:**

- A handle that must stay *glued* to a parent — an anchor on an edge, a mating
  face, a profile taken from a rim — must be a **reference**: `(edges bracket)[k]`,
  `planar on plate`, `surf @ t`. It tracks the parent and adds no DOF beyond its
  selector coordinate.
- If you want something that merely *resembles* a feature of `X` but varies
  **independently**, **author it with its own `param`s** — now it's a separate
  object with its own DOF that moves independently (and can diverge from `X`). A
  deliberate choice, never the default.
- The failure mode to avoid: re-authoring a copy of a sub-feature as an
  independent parameterised object when you meant a glued reference — it will
  drift. **Derive, don't re-author.** (Parameterising a *combinator* is fine —
  that's its job; the drift risk is only from duplicating a thing's own params.)

There is intentionally no `freeze`/snapshot operator: materialisation to concrete
geometry happens once, automatically, at export (lowering). A reference is the
right tool while authoring; an `import` of external static geometry — if ever
needed — would be its own primitive, not a frozen view.

---

## 4. Core forms

### Expression form

```aitna
sphere 2 |> move (0, 0, 1)
sphere 2 ∪ cube 1
outer ∖ inner
```

### Object form

```aitna
chair = shape {
  let  cutout = box (0.2, 0.2, 0) (1.8, 1.8, 0.2)   -- local value (template / operand), not emitted
  part seat   = box (0, 0, 0) (2, 2, 0.2) ∖ cutout  -- graph node (identity, emitted)
  part back   = box (0, 1.8, 0.2) (2, 2, 2.2)
  anchor seat_center = point (1, 1, 0.2)
  surface cushion    = planar on seat normal:(0, 0, 1)
}
```

#### Binding forms (this is the contract a reader must never have to guess)

**Value bindings** name geometry:

| Form | Is | Emitted? | In the asset graph? | Use for |
|---|---|---|---|---|
| `let x = …` | a local **value / template** | no | no (it's pure substitution) | the element of a `place`, a boolean operand, a shared sub-expression |
| `fn f(a: T, …): R = …` | a reusable **typed function** | no | no | logic reused across parts/assets (§16) |
| `part x = …` | a **graph node** | **yes, by default** | yes — identity, caching, lowering | anything that is a piece of the output, or a reuse handle |

**Role bindings** name a *derived* handle, tagged by its role — they are not a
separate declaration system, just `let`-like names whose value is a specific sort:

| Form | Names | Value sort | For |
|---|---|---|---|
| `anchor x = …` | an attachment handle | `Frame` / `Path` / `Surface` | assembly / sockets / mating (§10) |
| `surface x = …` | a **selected region** of a solid (or a projection / group) | `Surface` | giving a material-bindable name to a region that has none (§10) |
| `joint x = …` | a constraint over a 1-D anchor | (exposes a DOF `param`) | hinges / slides (§10) |

A naming convention removes the apparent `surface`/`Surface` collision and its
siblings: **Capitalized = a sort/type (`Surface`, `Frame`, `Group`); lowercase =
a keyword/constructor (`surface`, `frame`, `group`).** So `surface x = …`
(lowercase keyword) binds a value of sort `Surface` (capital).

**Parts emit by default.** You do *not* list them — every `part` is in the output.
`emit` is an **optional override** only when you need to regroup, reorder, or
exclude: `emit [back, seat]` (reorder) or `emit (seat ∖ back)` (collapse to one
fused solid instead of a group). Omit `emit` and you get the group of all parts,
in declaration order. (Scaffolding never needs excluding — it's a `let`, so it was
never a node.)

#### Coordinate space — one rule

**Every coordinate is local to the enclosing `shape`.** A nested shape/part is
positioned by its own transforms in the parent's frame; combinators (`ring`,
`mirror`, `place`) act in that same local frame. To escape it, go to world space
explicitly: `x |> world` (place into the asset root frame) or `at world:[…]` /
`mirror axis:x world`.
References carry their *source's* frame (a `(edges bracket)[k]` is in `bracket`'s
space, §3.8). So the frame of any line is decidable locally: it's this shape's,
unless the line says `world`.

#### Modules & imports

Reuse across files needs no `export` ceremony — geometry code has no security
boundary, and the public/private line is already **scope**: **top-level bindings
are importable; nested bindings are private** (a `fn` inside a `shape{}` is
unreachable from outside regardless). To keep a top-level helper private, nest it.
(Same principle as `emit`: implicit by default, no listing to maintain.)

Imports are **always namespaced** — there is no unqualified `import *`, so every
name is traceable on sight (local reasoning):

```aitna
import "lib/parts" as p
…
part bank = place ring_t of { p.tank }    -- `p.tank` says exactly where it came from
```

`as` may be omitted, defaulting the namespace to the file's stem (`import
"lib/parts"` → `parts.tank`).

---

## 5. Operators

| Symbol | Meaning | Notes |
|---|---|---|
| `=` | bind a name | definitions / local bindings |
| `\|>` | pipe into transform/combinator | shape-flow |
| `∪` | boolean union | `union(a,b)`; neutral core |
| `∩` | boolean intersection | `intersect(a,b)`; neutral core |
| `∖` | boolean difference | `difference(a,b)`; neutral core |
| `∂` | boundary (unary, dim −1) | `boundary(x)`; §9.5 |
| `∅` | empty (nullary literal) | `empty`; the lattice bottom `⊥` |
| `@` | evaluate at a coord (a spot, or a sub-piece for a range) | `at`; §9.5 |
| `->` | closure arrow | inside closures only |

Booleans are the neutral core (realizable on every target). The smooth-minimum
blend is the prefix **`smoothmin(a, b, k:…)`** (no infix symbol — `•` is reserved,
e.g. for a future dot product) — a *field* operation that typechecks only where
`Field` is available (or via an explicit `mesh(…)` coercion on a remesh-capable
target). Its parameter **`k:`** is a smoothness amount, **not** a geometric radius:
`smoothmin` blends two fields so the join *bulges* (organic merge). This is
DISTINCT from `weld … fillet:r`, where `fillet:` is a true rolling-ball radius that
rounds the union's concave seams (morphological closing). (`weld` keeps `k:` as a
deprecated alias for its `fillet:`, via `I-FILLET`; `smoothmin` uses `k:` natively.)

**`offset` / `round` are NOT field-gated.** Unlike `smooth` — a binary blend of
two distance fields, which is genuinely implicit-only — offsetting a *single*
shape by a signed distance is native to every representation: a B-rep
Minkowski-with-a-ball, a 2-D contour inset/outset, or an SDF `f(x) − d`. They are
therefore **sort-polymorphic, not capability-gated** (gating on `Field` would
reject portable programs): `Solid → Solid` and `Surface{Planar} → Surface{Planar}`
(in-plane contour offset), preserving the operand's row. `round r` is the global
fillet-all counterpart to selective `bevel` (which needs `Edges`); `offset d`
grows/shrinks (negative = inset/erode). A non-`Planar` surface operand is `E-CAP`
(to give a curved sheet thickness, use `thicken`/`shell`); a `Path`/`Group` is
`E-SORT`.

A symbol is assigned only when there is a single universally-recognized glyph for
a common operation (booleans, the pipe, `∂` boundary, `∅` empty, `√` sqrt); every
symbol has a keyword twin (`∂x == boundary x`, `∅ == empty`, `√x == sqrt(x)`).
Everything else stays keyword-only (`fill`, `thicken`, `halfspace`, …) — no
inventing notation.

**`√` (square-root sugar).** `√` is shorthand for the `sqrt` scalar function, valid
**only directly against a number or `(`** (a glued operand, like `deg(45)`): `√2`
and `√(a + b)` are valid; `√ 2`, `√ (a + b)`, and `√x` are not (write `sqrt(x)`).

**Named math constants:** `pi`, `tau`, `e`, `phi` (golden ratio, 2-D proportion),
`plastic` (the plastic number, x³=x+1 — the 3-D analog of φ), `supergolden`
(x³=x²+1), and `varpi` (the lemniscate constant ϖ, "π of the lemniscate"; the glyph
`ϖ` is an alias). The opt-in `S-CONSTS` (literals ≈ these) and `S-SQRT`
(`sqrt(x)` → `√x`) style rules nudge toward them.

> **Provisional — on probation.** `varpi`/`ϖ` (lemniscate) is kept *for now* but
> tracked: if agents never use it usefully (vs. a literal or `plastic`/`supergolden`/
> `phi`), it gets cut. The proportion constants `phi`/`plastic`/`supergolden` and
> the trig/circle constants `pi`/`tau`/`e` are settled; the lemniscate is the
> watch-item. Usage is checkable by grepping kept programs for `varpi`/`ϖ`.

### Precedence

1. `|>`  2. `∩`  3. `∪`, `∖`, `•`  4. `=`

(`•` groups with the union-like combiners; intersection binds tighter.)

---

## 6. Value & parameter types

Value types: `Shape` (capability-typed per §3 — sorts `Solid` / `Surface` /
`Path` / `Point`), `Vec3`, `Float`, `Int`, `Bool`, `Frame`, `FrameSet`, `Anchor`,
`Surface`, `Group`. (`Surface` is a single sort whether authored standalone with a
2D primitive or extracted/selected from a solid — see §9.5 / §10.)

Every sort has an **`empty`** value (`∅`) — the polymorphic bottom: identity for
`∪`, the result of `a ∖ a`, and the base case for folds / conditional geometry
(`empty Solid`, `empty Group`, …). A **`Group`** is heterogeneous by default (a
mixed-sort assembly, e.g. the parts of a `shape`); a `Group{Uniform}` — what
`place` / `radial` / `connect` produce — holds one repeated form and is the only
kind that lowers to instancing.

**`group` vs `union` (don't confuse them):**

```
group : [Shape…] -> Group         -- an identity-preserving bundle; NEVER a Solid
union : Solid -> Solid -> Solid    -- (a ∪ b) welds into one fused Solid; parts gone
```

`group [a, b]` bundles values you move / mirror / emit *together* without merging
geometry; `a ∪ b` welds them into a single solid. So `let x: Solid = group [...]`
is a **type error** — write `let x: Group = group [a, b]` for a bundle, or
`let x: Solid = a ∪ b` for one welded solid.

Parameter types (typed unknowns that define the asset's interface): `count`,
`index`, `angle`, `distance`, `length`, `scale`, `ratio`, `bool`, `choice`. These
define the asset's authored interface and its valid ranges; they are program
definition, not settings for any external tool.

**Param kinds are DISTINCT types, not scalar sugar** — the kind is written at the
binding, so a reader knows a value's meaning, units, and domain *locally* without
inferring it from use (the §1 local-reasoning bar). They interconvert freely with
raw numbers for arithmetic (`arm_length * cos(theta)` is fine; the result is a
plain number), but each carries a **domain discipline** with two severities:

| kind | hard math domain (error outside) | natural band (lint outside) |
|---|---|---|
| `count` | integer ≥ 0 | `0` is degenerate (empty) |
| `index` | integer ≥ 0 | — |
| `angle` | all reals (rotation is periodic) | `[−tau, tau]` — beyond one turn is redundant |
| `distance` | all reals (a signed offset / coordinate) | — |
| `length` | ≥ 0 (an extent) | `0` is degenerate (zero-size) |
| `scale` | all reals | `> 0` — `0` collapses, negative reflects |
| `ratio` | all reals | `[0, 1]` — the normalized range |
| `bool` | `{true, false}` | — |
| `choice` | a member of its `<…>` set | — |

The principle (Alex's call): the **default valid domain is maximally wide — every
mathematically valid value** (so an omitted `in …` means the full math domain),
and the checker only **lints** values that are legal but usually signal confusion
(an `angle` of `9.0` is valid but probably degrees-mistaken-for-radians). A
declared `in …` domain and the `=` default are checked against the math domain
(hard) and the natural band (lint); the default must also lie inside the declared
domain (hard). Lints never make a program invalid — they are warnings, the
`W-RANGE` diagnostic.

---

## 7. Primitives

### Solid (3D) primitives

```aitna
sphere radius
cube size                 -- scalar => uniform cube
cube (x, y, z)              -- vector => non-uniform, lowered to APPLIED geometry (no live scale)
cyl radius height
cone r_base height            -- apex cone
cone r_base height r_top       -- truncated cone == a frustum (r_top optional & trailing, default 0)
box min_vec max_vec
prism sides radius height     -- a real faceted solid (use this; do NOT facet a cyl)
superfrustum a b eps1 eps2 r_top height [taper]   -- SuperFit superquadric frustum
halfspace plane               -- the unbounded solid on the back side of a plane (cutting tool)
```

`halfspace` is the one *unbounded* solid — everything behind an oriented plane —
provided as the bounded-useful form of complement (the dual of `∅`, since a true
universe `⊤` is left non-constructible). It is `Solid{Field, Faces}` (one planar
face) and is the clean way to cut: `part |> difference halfspace`.

`superfrustum` is the smooth, low-DOF superquadric primitive the fitter searches
(it morphs from box-ish to round to pinched via the `eps*` exponents). It is
**`Solid{Field}`**: its boundary structure is parameter-dependent, so it carries
**no `Faces`/`Edges`** — you cannot `surface` / `bevel` / `loft` it. It is
**additive** — it does *not* replace the canonical primitives; when you want a
box with real faces you reach for `cube`, not a degenerate `superfrustum`. Its
two truncation caps are reachable via built-in **anchors** `top` / `bottom`
(frames), not as faces.

There is **no `sides`/segment count on round primitives** — faceting is
tessellation, a target concern. If you mean a hexagonal column, that is a
*different form*: `prism 6 …`.

### Surface (2D) primitives

Standalone 2D geometry — popular in game models (flats, billboards, decals,
fan-shapes) and the natural **loft profiles** and **attachment handles**:

```aitna
disc radius                   -- filled circle
quad w h                      -- rectangle   (square s == quad s s)
ngon sides radius             -- regular polygon
polygon [p0, p1, p2, …]          -- arbitrary planar polygon (give normal: if non-coplanar)
plane w h                     -- semantic alias of quad (ground / billboard)
```

All produce `Surface{Planar, OneSided}` with the front normal derived from the
plane / winding. Orientation and one-vs-two-sidedness are covered in §9.5. Note
`disc` (filled `Surface`) is distinct from `circle` (a 1D `Path` profile, below).

### Path (1D) primitives / profiles

Curves used as sweep profiles and loft rails:

```aitna
circle radius:-- closed ring (sweep profile)
rect w h
polyline [p0, p1, …]
catmull [p0, p1, …]   arc center radius a0 a1   elbow a c b fillet:r
```

---

## 8. Transforms

```aitna
move (x, y, z)
scale (x, y, z)
rotx angle      roty angle      rotz angle      rotate angle (x, y, z)
```

All angles are **radians**; `deg(45)` converts. `scale` denotes a real affine
transform of a solid (a geometric fact, total on every target) — see §13 for the
one conformance rule a mesh backend must honor to realize it faithfully.

```aitna
sphere 2 |> move (0, 3, 0) |> rotz (pi/4) |> scale (1, 1, 2)
```

---

## 9. Combinators

Combinators are **capability-polymorphic**: they place/relate sub-forms and
preserve whatever row the element carries, so they live in the target-neutral
core. Only the leaf-touching ones (`loft`, detail generators) carry constraints.

**A per-element shape op maps over a `Group{Uniform}`.** Because every element of a
uniform array is the same form, `bevel`/`round`/`offset`/`extrude`/`thicken`/
`shell`/`revolve`/`double_sided` distribute element-wise and yield a
`Group{Uniform}` of the result — `radial count:6 of { cube 1 } |> bevel 0.02`
bevels each cube. Transforms (`move`/`rot*`/`scale`) are *container* ops instead —
they move/turn the whole assembly, not each element in place. A **heterogeneous**
`group [a, b]` does *not* auto-distribute (the element type is unknown, so the op
may not apply to every member): map it explicitly, or apply the op before grouping.

**Booleans broadcast over a group — but only as the subject (left).** A `Group` is a
functor, so a boolean *maps* over it, never silently folds:
```aitna
bolts ∖ cutter            -- map: each bolt cut by the object → a Group{Uniform}
plate ∖ weld(holes)       -- FOLD: aggregate the pattern, then subtract → one Solid
```
`G ∖ x` (group on the left) is the map; `x ∖ G` (group on the right) is a *fold*,
which the language makes explicit via **`weld`** rather than guessing — `x ∖ G`
directly is an error pointing you at `weld`. **`weld`** is the `∪`-fold (merge a
`Group(Solid)` into one solid — the non-convex counterpart to `hull`); add
**`fillet:`** for a rounded (smooth-union) merge: `weld blobs fillet:0.2` (needs
`Field` elements). Two more group aggregators double as **animation anchors**:
`bounds g` is the axis-aligned bounding box (a `Solid` to fit/select against), and
`g @ center` is the group's centroid `Frame` (a pivot), parameter-robust like
`solid @ center`.

### 9.1 Arrays

```aitna
radial count:12 radius:2 of { sphere 0.5 }          -- spacing DERIVED from count
radial count:6 radius:2 start:(pi/6) of { … }        -- `start` = phase offset (optional)
grid x:4 y:3 step:(2, 2, 0) of { cube 0.5 }
linear count:8 offset:(1, 0, 0) of { cyl 0.2 1 }
map count:8 of { i -> sphere (0.2 + i*0.05) |> move (i, 0, 0) }
```

### 9.2 Pose algebra (frames first-class)

A `Frame` is a geometry-free pose; it unifies with anchors (§10). `ring` emits
poses; `place` instances an element at each; `connect` bridges two pose sets.

```
ring    count radius (opts: at, normal, start, face_out) -> FrameSet   -- args positional or colon-named
place   : FrameSet -> (Frame -> a) -> Group a
connect : FrameSet -> FrameSet -> (Frame -> Frame -> a) -> Group a
strut   : profile -> (Frame -> Frame -> Solid)        -- aimed bar element
```

`radial` is exactly `place (ring …)` — the single-ring special case. `connect`
is the **discrete cousin of `loft`** (individual members between two rings vs. a
continuous skin); a half-step index offset on one ring makes it lattice bracing.

```aitna
-- splayed gantry legs: a frustum truss between two rings
part legs = connect (ring count:4 radius:1.25 at:(0, 0, 0.35) start:(pi/4))
                    (ring count:4 radius:1.70 at:(0, 0, -1.0) start:(pi/4))
                    with strut box 0.16

-- bolts around a wheel's X axle: an off-axis ring, no manual reorientation
part bolts = place (ring count:5 radius:0.1 at:(0.16, 0, 0.34) normal:(1, 0, 0))
                   of { cyl 0.03 0.06 }
```

### 9.2a Placement semantics (how an element composes with its placement)

A placement combinator builds its element in the **element's own local frame**
(origin at `(0,0,0)`), then applies the placement **on top**. This is forced by the
coordinate-locality rule (§4), `Frame`-as-pose (§9.2), and transform stacking (§12)
— it is not a separate choice, but it must be read locally, so:

- **`place fs of { e }`** stamps `e` at each `Frame` of `fs`. A `Frame` is a full
  **pose** (origin + orientation), so the *whole* element — including any inner
  `move`/`rot` — is carried by that pose: an inner `move (dx, …)` is in the
  element's local frame and is therefore **rotated/translated by the placement**
  (e.g. a ring frame turns it to face out). Model the element around its own origin
  and let `at:`/`radius`/`normal` do the placing; don't pre-`move` it into world
  position.
- **`radial`/`linear`/`grid`** start at the closure origin and extend by
  `offset`/`step` (they are **not** auto-centred); an inner `move` positions
  *within* the element and the per-instance `offset·i`/`step` is added on top —
  `linear count:8 offset:(1,0,0) of { rung |> move (0,0,h) }` is `rung` lifted by
  `h` and then strung along x. Centre with a final `|> move`.
- **`connect ringA ringB`** pairs frames **index-matched** (`i`↔`i`); give both
  rings the same `count`/`start`.

To place in world space instead of the element-local frame, use the explicit
`world` escape (§4) — that is the *only* way out of element-local composition.

### 9.3 Reflective symmetry

```aitna
mirror axis:x at 0 of { ram, rod, hose }     -- returns the reflected copies
```

### 9.4 Routed & skinned

```aitna
sweep profile:(circle 0.06) along (catmull [p0, p1, p2])      -- neutral core
sweep profile:(circle 0.055) along (elbow a c b fillet:0.1) -- hard bend, no pinch
loft profileA profileB                                       -- skin two profiles
```

`sweep` (transport one `Path` profile along a `Path`) is target-neutral. `loft`
**denotes the ruled/morphed surface between two cross-sections** — its operands
are the profiles themselves (`Surface`/`Path`), so its meaning no longer leans on
"auto-pick the nearest faces"; that selection is purely a backend realization
detail. `loft` of two closed profiles caps to a `Solid`; of two open ones yields
a `Surface`.

### 9.5 Dimensions, surfaces & orientation

Sorts are dimensions (§3.1); these ops move between them. **Raising:**

```aitna
extrude profile height        -- Surface{Planar,OneSided} -> Solid   (polygon -> prism)
thicken surface t   (shell)   -- Surface -> Solid   (symmetric offset along the normal)
revolve profile angle         -- Surface | Path{Closed} -> Solid ; OPEN Path generatrix -> Surface (lathed shell)
loft  a b                     -- both cappable (Surface|closed Path) -> Solid ; both open Paths -> Surface ; one of each -> E-CAP
sweep profile along path      -- Closed profile -> Solid (tube) ; OPEN Path profile -> Surface (ribbon)
fill x                        -- Path{Closed,Planar} -> Surface ;  Surface{Closed} -> Solid
```

`fill` is the partial inverse of `∂`: it caps a closed boundary back into the
thing it bounds. `extrude` profiles and `fill` require **`Closed`** — an open arc
has no interior to raise. (`loft`/`sweep`/`revolve` instead *accept* open profiles,
producing a `Surface` rather than a `Solid` — see below.) `thicken` gives a sheet a thickness
(distinct from the directional `extrude`). `shell` is overloaded: a `Surface`
operand lifts to a slab (like `thicken`), a `Solid` operand is **hollowed to a
wall** of the given thickness (`cube 1 |> shell 0.04` → an open box) —
`Solid → Solid`, preserving its row.

All three curved raisers — **`sweep`, `loft`, `revolve`** — are **profile-keyed by
the same `Closed` distinction**: a closed cross-section (a `Surface`, or a closed
`Path` like `circle`) makes a `Solid`, but an **open `Path` profile makes a
`Surface`** (uncapped). So `sweep` of an open segment is a ruled strip — a *ribbon*
(banked track, belt, cable tray); `loft` of two open rails is the ruled surface
between them; `revolve` of an open generatrix is a surface of revolution (a lathed
shell — cone, vase). `thicken`/`shell` any of them for thickness. (There is no
separate `ribbon` op: it is exactly an open-profile sweep.) `loft`'s two profiles
must **agree** on this: both cappable (a `Surface` region or a closed `Path`) or
both open `Path`s — lofting a closed loop to an open arc is ill-posed (the loop has
no endpoints to rule onto the arc) and is an `E-CAP`.

**Lowering — `∂` (boundary) is the uniform dimension-lowering op:**

```aitna
∂ solid     (boundary solid)  -- Solid    -> Surface{Closed}   (the shell)
∂ surface                     -- Surface  -> Path{Closed}      (the rim loop)
∂ path                        -- Path     -> Point…            (its endpoints)
∂ closed_x                    -- a Closed value -> ∅           (∂∂ = ∅)
faces solid                   -- Solid{Faces} -> [Surface]     (named planar faces)
edges x                       -- Solid{Edges} | Surface -> [Path]
section solid plane           -- Solid -> Surface              (a planar slice)
```

`∂` drops dimension by one and always yields a `Closed` result; the boundary of
anything already `Closed` is `∅` (the **`∂∂ = ∅`** identity — see the rewrites
companion). `faces`/`edges` are the *named-substructure* extractors (gated by
`Faces`/`Edges`), where `∂` is the whole undifferentiated boundary.

#### Evaluation — `@` / `at` (a point or slice *on* a value)

`∂` and `faces`/`edges` are about the *boundary*; `@` is about **locating a spot
on** a value at a coordinate. It is not boundary and not a computation — it picks
a position, so its keyword twin is **`at`** (the same word as the `on X at …`
selector), not `evaluate`:

```aitna
circle 0.5 @ 0.25          -- a Frame a quarter of the way round   (Path@ratio -> Frame)
helix @ t                  -- t a ratio: bind to fix, or `param t` to let it be searched
surf @ (0.5, 0.5)           -- the centre of a surface              (Surface@(u, v) -> Frame)
(edges plate)[2] @ 0.5     -- mid-frame of the plate's 3rd edge    (an extracted Path, then @)
```

On a `Framed`/oriented value `@` returns a full **`Frame`** (point + orientation
there), so an evaluated spot is directly usable as an anchor; otherwise a `Point`.

A **single coordinate yields a spot; a range yields a same-sort sub-piece** — `@`
is one operator covering both:

```aitna
path @ 0.2..0.6              -- a sub-Path (the curve between t=0.2 and t=0.6)
surf @ (0..1, 0..0.5)        -- a sub-Surface (the u∈[0,1], v∈[0,0.5] patch)
```

#### Choosing when the lowering isn't unique

`∂` is total, but most "get a lower thing out" cases have a choice, resolved by a
**typed parameter** (exposed in the asset's interface, or fixed to a constant):

| Non-uniqueness | Resolved by | Param type | Syntax |
|---|---|---|---|
| *which* of a discrete set (which edge / loop / endpoint) | discrete choice | `index` / `choice` | `(edges s)[k]`, `(∂ p)[k]` |
| *where* on a continuous family (any point / slice) | continuous coordinate | `ratio` / coord | `path @ t`, `surf @ (u, v)` |

So "a point anywhere on a path" is `path @ t` with `t: ratio`, **not** `∂` (which
gives the two endpoints). A handle built this way — e.g. `(edges bracket)[k] @ t`
bound to an `anchor` — is a **reference**: it tracks its parent and adds no DOF
beyond its `k`/`t` selector coordinates, so it can't drift (see §3.8).

#### Orientation & sidedness

Every `Surface` is oriented. A surface is either **`OneSided`** (one front normal)
or **`TwoSided`** (two named, addressable faces). A single-sided surface **must
carry a normal** — derived from the plane/winding when unambiguous, **required
explicitly** (`normal:[…]`) when not. Double-sidedness is the explicit opt-in and
exposes `.front` / `.back`:

```aitna
disc 0.5                              -- Surface{Planar, OneSided}, normal from its plane
polygon [a, b, c, d] normal:(0, 0, 1)      -- explicit normal required if a..d aren't coplanar
sign = quad 1.4 0.8 |> double_sided front:facing back:reverse   -- two named sides
```

**Which side is front (the orientation convention).** For a *planar* surface the
front normal is the plane + boundary winding (right-hand rule), as above. The
**non-planar** `OneSided` surfaces — `sweep`/`loft`/`revolve` of an *open* profile
— have no single plane, so the front side is fixed by one uniform rule: each is a
parameterized sheet with a construction-defined **ordered parameter pair**, and the
front normal is the **right-handed cross product of the two parameter tangents in
that order**. Each parameter direction comes from an already-oriented input, so the
choice is deterministic (backend-independent), not merely existent:

| Op | first param (oriented by) | second param (oriented by) | front normal |
|---|---|---|---|
| `sweep` | rail travel (the `Framed` rail's direction) | profile param (the open `Path`) | `T_rail × T_profile` |
| `loft a b` | shared profile param (both `Path`s) | ruling, **a → b** (argument order) | `T_profile × (b−a)` |
| `revolve` | sweep angle (right-hand about the oriented axis, +Z default) | generatrix param (the open `Path`) | `T_circumferential × T_generatrix` |

This is the same right-hand rule the planar/winding case uses, so the two are one
principle. At the isolated singular points (a `revolve` generatrix on the axis, a
`loft` collapsing to a point) the cross product vanishes so the normal *vector* is
undefined there, but the front *side* stays globally determined by the rest of the
surface — exactly as at a `cone` apex.

`double_sided` names two sides; the two normals are necessarily opposite
(`back = −front`), so you name them rather than typing two free vectors. Lowering:
`OneSided` → backface-cull on its normal; `TwoSided` → render both, **per-side
materials**.

**The side-names survive `thicken` / `extrude`.** Giving a `double_sided` flat a
thickness must not throw away its material handles — that is the whole point of
naming the sides. So `thicken` / `extrude` of a `Surface{TwoSided}` **lifts the
`front` / `back` side-names onto the two offset faces** of the resulting solid
(`front` → the +normal face, `back` → the −normal face), each a named,
material-bindable face (the §10 named-face mechanism). The names are in scope and
addressable as `.front` / `.back` on the solid — a flat double-sided sign and a
thickened slab sign bind their two faces the same way:

```aitna
sign = quad 1.2 0.5 |> double_sided front:obverse back:reverse |> thicken 0.04
-- `obverse` and `reverse` now name the two large faces of the slab; bind by name.
```

(A `OneSided` surface thickened/extruded just yields a plain `Solid` — no
auto-named faces; use `surface`/`faces` to name one, §9.5/§10.)

#### Operation gating (where `Planar` / orientation earn their keep)

| Op | Requires | Why |
|---|---|---|
| `fuse` / planar boolean (geometry fusion) | `Surface{Planar, OneSided}` + coplanar* | shared plane + consistent winding |
| `extrude` (prism) | `Surface{Planar, OneSided}` | needs a plane and an "out" direction |
| `inset`, `panelize` | `Surface{Planar}` | grid / offset in the plane |
| texture / material target | `Surface` (any) | a curved patch holds a texture fine |
| `loft` / `sweep` profile | `Surface` / `Path` (any) | profiles needn't be planar |
| surface-to-surface mate (anchor) | `Surface{OneSided}` on both | normals align the join |

`*` coplanarity is a **checked side-condition** (two `Planar` surfaces can lie in
different planes — the facet can't express that), reported at build with its own
diagnostic, same pattern as the bounds disjointness check.

#### Planar surface CSG — `∪` / `∩` / `∖` on coplanar surfaces

The boolean operators are overloaded on a **second** sort. Besides the Solid
case (§3.3), `∪` / `∩` / `∖` also act on **coplanar `Surface{Planar}`** operands,
yielding a `Surface{Planar}` — a 2-D CSG in the shared plane:

```aitna
plate  = quad 1.0 1.0 ∖ disc 0.2              -- a square flat with a round hole
ann    = disc 0.5 ∖ disc 0.3                   -- an annulus (flat ring)
gear2d = ngon 24 0.5 ∖ disc 0.15              -- a holed profile to extrude into a gear
```

Typing rule (the surface twin of the §3.3 boolean rule):

```
a ∪ b · a ∩ b · a ∖ b   on Surface{Planar}²   -> Surface{Planar, OneSided, Edges}
                                                  (coplanarity is a checked side-condition)
```

The output is a possibly **multi-contour** planar region (a `∖` introduces inner
loops). This is what makes holed/multi-contour **profiles** first-class: the
result feeds the dimension-raisers directly — `extrude` (perforated panels,
bracket plates, gears, frames), `revolve` (hollow turned parts — bottles, hubs),
`loft` / `sweep` (annular tubes, holed transition ducts) — and stands alone as a
flat (decals, signage logos with letter counters). The motivating recurrence:
authors kept reaching for `disc ∖ disc` and being forced to model a *thin solid*
instead, which cannot then be extruded/lofted to a different profile.

`annulus inner outer` is provided as **sugar** for `disc outer ∖ disc inner` (the
single most common case), not as the general mechanism.

Scope: this is **coplanar 2-D CSG only**. Trimming a *non-planar* surface, or
cutting a surface by a 3-D tool (`surface ∩ halfspace`, trim-by-curve) is a
genuinely different operation (the cutter is 3-D, the result an open trimmed
sheet) and is **deliberately out of scope here** — logged as a separate future
op, not folded into the boolean overload.

> **Implementation status:** implemented + tested in the reference checker
> (`aitna/`). `∪`/`∩`/`∖` dispatch on operand sort: two Solids → Solid (§3.3), two
> `Surface{Planar}` → `Surface{Planar,OneSided,Edges}` (here); mixing a Surface and
> a Solid is an `E-SORT`, and a non-`Planar` (curved) surface operand is an `E-CAP`.
> Coplanarity itself is a build-time side-condition (the facet can't carry the
> concrete plane), checked where geometry is realized. `annulus` is a
> primitive (sugar). Curved surface trimming remains out of scope (see below).
>
> Ships with the **`I-PLANAR-CSG`** improvement (rewrites companion §5.1): the
> thin-solid ring idiom `cyl o h ∖ cyl i h` (a flat ring modelled as a solid, which
> can't be re-profiled) suggests the profile form `extrude (annulus i o) h`. It is a
> **static** idiom detector (reads the source AST), not the post-realize geometric
> form, so it runs in the static checker.

Orientation-dependent ops require a `OneSided` operand, so on a `TwoSided` surface
you must project a side first (`extrude sign.front 0.05`) — the type **forces** the
disambiguation, which is exactly the naming benefit, made non-optional.

#### Surface detail

```aitna
panelize on deck rows:3 cols:3 gap:0.08 depth:0.04
greeble on tower_face count:11 seed:3 size:0.05..0.14
inset on panel size:(0.7, 0.4) depth:0.08 sunk:true
```

These target a `Surface{Planar}` (a face or a standalone planar surface) and lay
their detail in its plane.

---

## 10. Anchors, surfaces & joints

An **anchor** is a named attachment target, of any geometric dimension —
`Frame` (0-D), `Path` (1-D), or `Surface` (2-D). The anchor's dimension is the
dimension of the *contact*, which determines **how many degrees of freedom the
mate leaves free**:

| Anchor | Contact | Mate leaves free |
|---|---|---|
| `Frame` (0-D) | a point + pose | nothing (fully pinned) |
| `Path` (1-D) | a curve | slide *along* and/or rotate *about* the curve |
| `Surface` (2-D) | a face | in-plane slide + spin (until bounded) |

```aitna
anchor mount = point (0, 0, 0)                         -- Frame: pose snap
anchor grip  = frame origin:(0, 0, 1) normal:(0, 0, 1) up:(0, 1, 0)
anchor dock  = mate face:lid.front                   -- Surface{OneSided}: face mate
anchor pivot = axis (segment (0, 0, 0) (1, 0, 0))        -- Path{Framed}: a 1-D handle
```

A `Frame`'s fields are named the same as its constructor (accessor ↔ constructor
symmetry): **`f.origin`** (`Vec3`, the position), **`f.normal`** / **`f.up`** /
**`f.right`** (the basis axes). Components come off the vector — `f.origin.x`,
`f.origin.z`. (There is no bare `f.x`; that was ambiguous between position and
axis — always go through `f.origin` or a named axis.)

A **`Surface`** anchor enables **surface-to-surface mating** (snap a part's face
to a handle face, normals aligned), richer than point/frame snapping.

The `surface` **statement** (lowercase) is *not* "mark this as a texture target."
It exists for one job: to give a **material-bindable name to a region that does
not already have one** — a face selected from a `Solid`, a projected side, or a
group of regions:

```aitna
surface top  = planar on plate normal:(0, 0, 1)   -- a chosen face of a Solid (normal disambiguates which)
surface obverse = flag.front                       -- a projected side of a TwoSided surface
surface trim = group [rim, lip]                    -- a named group of regions
```

You do **not** need `surface` for a standalone `Surface` part: a `part readout =
quad …` is already a named, material-bindable handle — bind its material by the
part name directly. (The `surface screen = readout` you might be tempted to write
is pure aliasing — and tellingly carries no `normal:`, because there's only one
face to mean.) The `normal:` matters only when selecting *which* face of a
multi-faced solid.

So `surface` is the **named, planarity-checked face-selector** — the `faces` /
`edges` extractors (§9.5) given a stable name for tooling — not a third
declaration system. Material *assignment* (which palette key) stays in tooling;
the language only supplies the names (part names and these surface names map to
MAT_DEFS keys; a `TwoSided` surface lowers to two per-side material slots).

### Selecting faces and edges (semantic, not positional)

Edge treatments (`bevel`/`round`) and per-feature materials need to name a
*specific* face or edge. The rule throughout: **selectors are by meaning and must
survive parameterization** — never a positional index into an unordered list, and
never a literal world coordinate (both move when a dimension becomes a search
`param`). Three layers, in order of preference:

**Faces.**
| Want | Form | Notes |
|---|---|---|
| a flat face | `planar on s normal:(nx,ny,nz)` | by outward normal (robust to resize) |
| a curved face that a boolean operand made | `faces from X` | **provenance** — keys on the named operand `X`, so it disambiguates even two identical-shape cut faces, and is parameter-free. Yields a `Group(Surface)` (the faces `X` contributed); may be non-`Planar`. |
| a native curved face of a primitive | `cylindrical \| conical \| spherical on s axis:(…)` | the curved analog of `planar on …`, by generating shape + axis (a direction, not a coord). `spherical` needs no axis; pass `center:(p)` only to disambiguate, and only as a *derived* point. Result is a single non-`Planar` `Surface`. |

Prefer **provenance** for anything a boolean built (it alone separates two equal
cuts); use the **shape selectors** for primitive-native curved faces, where there
is no operand to key on. A literal-point selector is deliberately *not* offered —
a point on an axis is inside the solid, and a point on the wall needs the radius
you're trying to stay independent of.

`faces from X` keys on a **named** solid operand (a `let`/`part`-bound solid used
in a boolean: `slab ∖ notch` → `faces from notch`), **not** an inline op — there is
no `faces from round`. A corollary limitation: the *new* faces an edge-treatment
creates (a `round`/`bevel` fillet surface, a `weld` seam) are **not yet separately
selectable** — `faces from r` would give *all* faces of the rounded solid, not just
the rolled ones. Naming op-created faces is a future selector; for now treat a
distinct fillet material as out of reach.

**`normal:` resolution (the realizer's contract).** `planar on s normal:(v)`
selects the face whose outward normal aligns with `v` *within a tolerance*. If `v`
matches **no** face, or matches **two** — a normal pointed *between* faces (a
bisector, e.g. `(1,1,0)` on a box) or a near-tie at a face boundary — that is a
**build-time ambiguity error**, never a silent "nearest face." Silent-nearest
would be parameter-fragile: a searched normal drifting 44°→46° would flip the
selected face with no warning; failing loudly keeps selection deterministic.
(A normal between two faces is *not* how you name the edge between them — that's
`(∂ a) ∩ (∂ b)` below.) The static checker can't see this — face geometry isn't in
the type — so it's a build-time side-condition like coplanarity; the realizer must
reject ties rather than pick arbitrarily.

**Edges** — an edge *is* the intersection of its two bordering faces, so name it
that way:
```aitna
let leading: Path = (∂ top) ∩ (∂ front)   -- the one edge top & front share (Path ∩ Path → Path)
let rim:     Path = ∂ top                   -- a whole face's boundary loop
let mid:     Path = leading @ 0.3..0.7      -- a sub-edge (the @ sub-path operator)
```
`(∂ a) ∩ (∂ b)` pins an edge by its two faces — the most stable identity an edge
has. `∂ face` is the full rim. `@` carves a partial edge. (`∪`/`∖` are *not*
defined on `Path`s — only `∩`.)

**Applying.** `bevel` (chamfer) and `round` (fillet) take either a radius (all
edges, the global form) or an **edge selector** (a `Path` or `Group(Path)`) plus a
`radius:`, and an optional corner policy:
```aitna
part rail = body |> bevel leading radius:0.06              -- one edge, chamfered
part nut  = blank |> round (∂ top_face) radius:0.04        -- the whole top rim, filleted
part box  = body |> bevel 0.02                             -- global (all edges)
part post = body |> bevel verticals radius:0.03 corner:mitre taper:0.1  -- corner/end policy
```
`corner:` (`mitre`/`round`/`sphere`/`flat`) and `taper:` are policy enums for how
coincident bevels meet and how a partial bevel feathers its ends.

The selector must be a **solid edge** — a `Path` carrying `Incident` (it lies on
the solid's boundary). Edges from `edges`/`∂`/`∩` of a solid or its faces qualify;
a free `Path` (a bare `catmull`) or a standalone `Surface`'s rim (`∂ (disc …)`)
does **not** — there is no edge of the solid there to round, so it's an `E-CAP`.
(The checker confirms it's *a* solid edge; that it's an edge of *this* solid is a
build-time side-condition, like coplanarity for planar CSG — identity isn't tracked
statically.)

**Edge families — a predicate filter.** Select all edges/faces matching a geometric
predicate via named-arg predicates on `edges`/`faces` (the result is the filtered
`Group`):
```aitna
let verticals = edges s direction:(0,0,1)          -- all edges running along Z
let touching  = edges s normal:(0,0,1)             -- edges that touch the +Z face
let caps      = faces s normal:(0,0,1)             -- a face family
let cut_walls = faces from notch axis:(0,0,1)      -- a provenance set, narrowed
```
(Spelled with named-arg predicates, **not** a `where` clause — `where` is the
constraint-statement keyword, so reusing it as a postfix filter would be
ambiguous.) A directional filter can't tell two *parallel* edges apart (the two
rails of a ribbon); for that, constructed open `Surface`s expose **named boundary
edges** via field access:
```aitna
let strip: Surface = sweep (segment …) along rail
let lhs: Path = strip.left_rail     -- also: right_rail · start_cap · end_cap
                                    --  (loft: rail_a/rail_b/side_start/side_end ·
                                    --   revolve: seam_start/seam_end/rim_0/rim_1)
```

**Derived anchors.** `solid @ center` (also `@ axis`) yields a parameter-robust
`Frame` from a solid — a point that tracks the geometry, the *only* allowed way to
feed a disambiguating point to a selector: `spherical on s center:(ball @ center)`.

### Attaching to anchors

`attach` is the consume side: it aligns one shape's anchor frame onto a target
anchor and includes the shape positioned there.

```aitna
attach upper to:shoulder                    -- B's own `origin` frame → the target anchor
attach bolt  to:panel.hole by:bolt.tip      -- a chosen anchor of B → target
attach lid   to:box.rim    by:lid.seam roll:(pi/2)
```

Semantics (**rigid, no scale**): map B's contact frame (`by:` — default = B's
implicit `origin` frame) onto the target frame — origins coincide, contact normals
go antiparallel (the faces meet), `up` aligns for roll (override with `roll:` /
`flip`). B becomes a **part** of the assembly, so it inherits the parent's frame
automatically — parenting falls out of membership.

The key distinction is over the VALUE you relate through, not the source geometry
it came from:

- `attach` consumes a `Frame` (rigid seat) or a `Surface` (surface seat with
  `at:(u,v) roll:θ`).
- `joint` consumes a `Frame` or a raw `Path`.
- So a raw `Path` is articulated-only, but a `Frame` DERIVED from a path
  (`path @ t`) may be used either way:

```aitna
attach valve to:(spine @ 0.5)                     -- static seat on a Frame from a Path
joint spin = hinge valve to:(spine @ 0.5) -> a: angle in 0..tau = 0
joint run  = travel cart  to:spine -> s: ratio in 0..1 = 0.25
```

`surf @ (u,v)` is the surface analogue: the raw `Surface` is the 2-D seating
domain, while the sampled `Frame` can be consumed directly by either `attach`
or a joint.

**Residual DOF = the target anchor's dimension, and every freed DOF must be
accounted for — the language has no implicit params (§3.8).** The compiler
requires exactly `dim(anchor)` axes to be accounted for; an unaccounted DOF is a
**compile error**. Each axis is accounted for in one of three ways: **pinned** to
a value, declared as an independent **`param`**, or **derived** as a coupled
expression of other params (`-> name = expr`, §11):

| target anchor | residual DOF | `attach` must… |
|---|---|---|
| `Frame` (0-D) | 0 | nothing — `attach B to:a` is complete (rigid weld) |
| `Path` (1-D) | 1 | name it: use `hinge`/`slide`/`travel` with a **required** DOF (a `param` or a derived expr) |
| `Surface` (2-D) | 3 (2 slide + 1 spin) | pin them — `at:(u, v) roll:θ` — or declare each as a `param`/derived |

`hinge` / `slide` are simply `attach` over a `Path` anchor that **must account for
the one freed DOF** (a bare `Path` attach is an error). The DOF is either an
independent `param` or a derived (coupled) expression:

```aitna
joint elbow = hinge fore  to:elbow_axis  -> angle: angle in 0.0..2.4 = 0.6   -- independent param
joint slot  = slide box   to:belt.track  -> s:     ratio in 0.0..1.0 = 0     -- independent param
```

An independent DOF is an ordinary `param`, so it is **riggable** (an animation
channel sweeps `angle`/`s` over its range) **and part of the asset's interface**
(its rest value and range are what an importer sets). Sweeping a param over its
range to move or reshape geometry is exactly what animation is.
A surface mate that should keep an in-plane DOF free declares it the same way
(`at:(param u: …, …)`); one that's fully placed pins all three (`at:(u, v) roll:θ`).

This is what lets us define animated props cleanly — a **conveyor** is a
`slide` along a belt `Path`, an **articulated robot** is a chain of `hinge` joints,
each contributing one named `angle` the rig animates.

**Rest pose — `attach` *seats*, a joint *pivots in place*.** These are the two ends
of the DOF ladder and they treat the part's pose differently. The conceptual split
is relation KIND, not just surface syntax: `attach` is the static assembly relation,
`joint` is the articulated assembly relation, and both may consume a `Frame` value.

- **`attach` (0-DOF, `Frame` anchor) seats** the part: it maps the part's contact
  frame onto the anchor (origins coincide), *moving* the part there. This is the
  rigid placement op — sockets, mating, assembly.
- **A joint (1-DOF, `Path` anchor) does *not* re-seat the part.** You author the
  part where it belongs *and* the anchor where the pivot is, both in the shape's
  local frame; the joint's DOF then applies a rotation-about / slide-along the
  anchor, **zero at the default**, so at rest the part sits exactly as authored. The
  anchor is the pivot geometry, not a destination.

So for a pure articulated mount, author the part in place and declare the joint.
If you need a static seat at a sampled location first, sample a `Frame` and attach
to that (`path @ t`, `surf @ (u,v)`) rather than thinking of a raw `Path` or
`Surface` as directly interchangeable with a `Frame`. (A `Surface` mate, 3-DOF,
seats like `attach` then frees its in-plane axes.) This keeps articulated
assemblies intuitive: limbs are modeled in their rest configuration and the rig
only drives the named DOF.

#### Relation Resolution — replacement vs composition

Assembly meaning is resolved per TARGET PART, not per statement kind in isolation.
There are two relation families:

- **static relation** — `attach`
- **articulated relation** — one or more `joint`s

`attach` and `joint` are therefore not a procedural "attach then animate" pair;
they are ALTERNATIVE relation kinds over a part. A later declaration may REPLACE
an earlier one only when doing so does not invalidate live articulated structure.
A multi-DOF joint stack is a VALID composition, not an override.

| earlier | later | meaning | status |
|---|---|---|---|
| none | `attach p …` | establish static membership for `p` | valid |
| none | `joint … of p …` | establish articulated membership for `p` | valid |
| `attach p …` | `attach p …` | later static relation supersedes earlier one | **warning** — later wins |
| `attach p …` | `joint … of p …` | articulated relation supersedes earlier static one | **warning** — later wins |
| isolated `joint … of p …` | `attach p …` | static relation supersedes the isolated articulated one | **warning** — later wins |
| `joint j1 of p …` | `joint j2 of p on j1 …` | explicit articulated composition | valid |
| `joint j1 of p …` | `joint j2 of p …` sharing a Frame / clearly forming multi-DOF articulation | articulated stack on one part | valid |
| live joint with dependents | later `attach p …` or replacement `joint … of p …` | would invalidate the articulated parent chain | **error** |

The "live joint with dependents" case includes:

- another joint explicitly riding it via `on <joint>`,
- a resolved articulated subtree that depends on it as parent,
- any replacement that would leave an `on`-reference dangling.

Two practical consequences follow:

- **`attach p … ; joint … of p …` is author-forgiving.** The later joint defines
  the surviving relation, and the earlier attach is dead code (warn).
- **Multi-joint-on-one-part remains first-class.** A 2-DOF hip / ball-joint-like
  construction authored as two hinges on one part is COMPOSITION, not replacement,
  when the joints are explicitly threaded (`on`) or otherwise clearly form one
  articulated stack.

#### Attach Parent Semantics

An `attach` names as parent the HOST PART its target is structurally derived from,
not the sampled coordinate/frame by itself.

So:

- `surface top = planar on deck … ; attach hatch to:top at:(u,v)` means `hatch`
  becomes a child of `deck`
- `let seat: Frame = deck @ center ; attach hatch to:seat` means `hatch` becomes
  a child of `deck`
- rebuilding that frame with builtin constructors like
  `pivot seat.origin about:seat.normal` keeps the same parent host when the
  rebuilt frame still traces back to one part
- attaching a helper-shape instance to `(shell @ center)` makes it a child of the
  caller's `shell` part

This is what keeps local reasoning coherent: `attach` follows the target back to
its host part through surface bindings, derived-frame hops, ordinary local
bindings, and builtin frame reconstruction, then creates membership there. It
does not infer membership from coordinate coincidence alone.

If a rebuilt target frame mixes host evidence from multiple parts, that attach is
a hard error (`E-REL-AMBIG`): static membership needs one clear parent part.

If host evidence only survives through an opaque user-defined function wrapper,
the attach stays non-membership and raises `W-REL-OPAQUE` so authors do not
silently lose carry.

#### Coupled DOF — one driver, many joints (essential for game mechanisms)

A joint's freed DOF may be **derived** instead of independent: `-> name = expr`,
where `expr` is a function of `param`s / `let`s. This is the §11 rule applied to
joints — **independent DOF are `param`s; coupled DOF are `let`-derivations** — and
it needs no new machinery. A *driver* `param` is the single knob (rig + search);
the coupled joints follow it by construction:

```aitna
gripper = shape {
  param grip: distance in 0.0..0.4 = 0.1               -- ONE driver knob

  part finger_l = box (-0.04,-0.03,0) (0.04,0.03,0.3) |> move (-0.12, 0, 0.15)
  part finger_r = box (-0.04,-0.03,0) (0.04,0.03,0.3) |> move ( 0.12, 0, 0.15)
  anchor rail_l = axis (segment (-0.18, 0, 0.2) (0, 0, 0.2))
  anchor rail_r = axis (segment ( 0.18, 0, 0.2) (0, 0, 0.2))

  joint slide_l = slide finger_l to:rail_l -> s = grip   -- both fingers,
  joint slide_r = slide finger_r to:rail_r -> s = grip   -- one DOF
}
```

Coupling is *structural*, not solved: it expresses open-chain / algebraic
relationships (`-> angle = -shoulder` for a mirror, `-> angle = base * 0.5` for a
reduction, `-> s = deploy` for a shared deploy) — never a kinematic-loop solve
(consistent with §11's *no solver*; for a four-bar, give the closed form). Two
payoffs: the rig drives **one** value and the linked parts move together
guaranteed; and there are **fewer** independent DOF — coupling *reduces* the free
parameters, the same way `radial`'s shared `{n, r}` does (§3.8). Mechanisms
this covers: grippers, mirrored/paired legs, scissor lifts, folding gear, geared
pairs, retractable masts.

#### Joints in a group — three tiers (instancing a jointed sub-assembly)

When you instance a jointed sub-`shape` (a leg with its own hinge `param`) with a
combinator, **DOF-sharing follows uniformity** — a direct consequence of the
`Group{Uniform}` rule (§6) and provenance-by-construction (§3.8). There are three
tiers, picked by which construct you use:

1. **Uniform → one shared DOF (automatic).** `place` / `radial` / `ring` produce a
   `Group{Uniform}` — *the same form* at each frame — so all instances **share the
   sub-shape's one DOF param**. One rig knob, one DOF, instanced
   (`InstancedMesh`). For a radially-symmetric octopod that clamps/breathes in
   sync:
   ```aitna
   part legs = place (ring count:8 radius:0.7 at:(0, 0, 0.15)) of { leg }  -- 8 legs, ONE lift
   ```

2. **`map` + index → per-instance derived DOF (one driver).** To make instances
   move *differently* you leave Uniform: `map count:n of { i -> … }` and **drive
   the instance's DOF from a driver `param` and the index `i`** (coupled DOF,
   indexed). Still one search/rig knob; the per-instance spread is a *derivation*,
   not n free variables — a phased walking gait:
   ```aitna
   param gait_phase: angle in 0.0..tau = 0
   part legs = map count:8 of { i -> leg(lift: gait_phase + i * (tau / 8)) }
   ```
   (Instancing a sub-shape may **bind its drivable params/DOF by name** —
   `leg(lift: …)` — the per-instance form. Binding a name that isn't one of the
   sub-shape's params/DOF is an error.)

3. **Explicit → fully independent (n DOF).** Author the parts/joints separately,
   each with its own `param`. A deliberate choice (§3.8 "author it with its own
   params") when legs really must be unrelated — full DOF count, no sharing.

The tooling steers you: a `map` whose closure ignores `i` produces identical
copies and earns an **`I-UNIFORM`** improvement (use a Uniform combinator instead);
parallel independent joints earn **`I-COUPLE`** (consider tier 1/2).

The **distribution** analog of `ring` runs over a curve — sample frames along a
`Path{Framed}` and stamp an element at each (rivets along a seam, balusters along a
rail):

```aitna
place (along weld_seam count:12) of { rivet }
```

Boundary: the joint and its DOF `param` are **in the language** (structure +
typed unknown); the *time-driving* of that param — animation curves, playback — is
runtime/tooling (§14), outside the language's denotation.

---

## 11. Parameters & constraints

```aitna
param arm_count: count in <2,3,4,5> = 3
param arm_angle: angle in 0.0..1.57 = 0.52
param arm_length: distance in 0.3..1.5 = 0.8
let   reach = arm_length * cos(arm_angle)        -- a DERIVED value (equality), not a param
where arm_length > 0.4                            -- a validity PREDICATE
where panel_count * gap <= width
```

Typed parameters define the asset's interface; `where` predicates limit admissible
combinations. Program definition, not settings for any external tool.

**The three kinds of "constraint" go to three different places** — keep them
straight:

- **Equality that determines a value** (`reach = arm_length·cos θ`) → a **`let`
  derivation**, *not* a `where`. You search the free param and *compute* the
  dependent value. `let` is pure and local, so `reach` is readable where it's
  bound (§3.8). The deliberate consequence: **`param`s are independent free
  variables; dependent quantities are `let`s.** The `let` graph must be
  **acyclic** — a cycle is a compile error (this is the circularity story). This
  same split governs **joint DOF** (§10): an independent DOF is a `param`, a
  **coupled** DOF is a `let`-derivation (`-> name = expr`) off a driver `param`.
- **Validity predicate** (an inequality / relation that must hold) → **`where`**:
  a pure boolean over params and `let`s, **checked at compile / instantiation
  time**. A violating candidate is simply *not a member* of the family and never
  reaches geometry. There is no runtime check and no solver — validity is a static
  property of the program.
- **Geometric relation** (mate, alignment) → **`attach` / anchors** (§10), not a
  constraint at all. It's discharged structurally by frame alignment, with
  residual DOF made explicit — so there is no geometric constraint solver to run.

**No solver, by design.** `where` is checked, not *solved*: the language never
back-solves params to satisfy a constraint (that would make a param's value
non-local — against §1/§3.8). How valid param values are chosen — set on import,
keyframed on an animation timeline, or found by external tooling — is
denotation-preserving and lives outside the language; it is not a language guarantee.

---

## 12. Closures & the evaluation model

```aitna
{ expr }      { i -> expr }      { f -> expr }      { a b -> expr }
```

Used inside combinators and higher-order constructs; explicit braces + arrow keep
scope boundaries stable for humans and agents. Annotate the parameter when its
kind isn't obvious from the combinator — `{ f: Frame -> … }` (§16).

**Evaluation is pure and declarative**, and you may rely on it:

- **Pure** — no mutation, no side effects; a closure is a mathematical function of
  its arguments. `with` / `of` are *pure maps* over a `FrameSet` (or index).
- **Lexical capture** — a closure sees the enclosing scope's bindings
  (`manifold_z`, `ring_t`, …); that is reference, not mutation.
- **Order-independent** — bindings form a dependency graph, not a sequence; there
  is no "before/after." The compiler may evaluate, cache, or reorder freely.

This is what lets an agent reason about any line in isolation: a value depends only
on what it names, never on statement order or hidden state.

---

## 13. Backend implications & conformance invariants

Compilation must **preserve the denotation** in each target; preserve object
identity, explicit transforms, named surfaces, and instance groups; and not
flatten authored structure too early.

Two conformance rules are worth stating because they are *bugs-in-waiting* if
left implicit (both are transpiler concerns, **not** language semantics):

1. **Scale realization (mesh/Blender).** Blender modifiers (`bevel`, `boolean`)
   operate in local, pre-scale (space., The, mesh) backend **must apply object scale
   before any modifier-based op**, or a non-uniform `scale` followed by `bevel` /
   `boolean` / `mirror` silently corrupts the result. The denotation says
   "scaled, then beveled"; the backend must realize exactly that.
2. **Capability realization.** A target must reject (at compile time) any program
   needing a capability it cannot realize, with a target-error (§3.4.2), rather
   than silently dropping it.

---

## 14. What is **not** in the language

- **How param values are chosen**: whatever configures an imported asset's knobs,
  or drives them on an animation timeline — all tooling, outside the language.
- **Equational laws / rewrites**: a compiler & canonicalization layer, specified in
  `aitna_equational_rewrites.md`. A conformant implementation may apply none of
  them and still be correct.
- **Tessellation / resolution**: a target setting (faceting, raymarch step,
  remesh density), not form.
- **Material values**: the palette/material table is tooling; the language only
  names *surfaces*.
- **Animation / time**: a joint's freed DOF is a typed `param` *in* the language
  (§10), but *driving* that param over time — animation curves, playback — is
  runtime/tooling, outside the language's denotation.

---

## 15. Canonical examples

### Compact expression style

```aitna
solid = sphere 2 ∪ cube 1
shell = outer ∖ inner
joint = smoothmin(sphere 0.6, cyl 0.2 1.5 |> move (0, 0, 0.4), k:0.2)   -- Field-gated
```

### Structured authored object (radians, frames, group emit)

```aitna
lamp = shape {
  param arm_count: count in <2,3,4,5> = 3
  param arm_angle: angle in 0.0..1.57 = 0.52
  param arm_length: distance in 0.3..1.5 = 0.8
  where arm_length > 0.4

  part base  = cyl 0.3 0.1
  let  arm   = cyl 0.04 arm_length |> rotx arm_angle   -- template for radial; not itself emitted
  part arms  = radial count:arm_count radius:0.2 of { arm }
  part shade = cone 0.25 0.4

  anchor bulb  = point (0, 0, arm_length)
  surface metal = group [base, arms]
  surface exterior = skin shade
  -- no emit: base, arms, shade are parts, so they're the output
}
```

### Frustum truss (pose algebra)

```aitna
rig_legs = shape {
  param feet_radius: distance in 1.4..2.0 = 1.7
  part legs = connect (ring count:4 radius:1.25 at:(0, 0, 0.35) start:(pi/4))
                      (ring count:4 radius:feet_radius at:(0, 0, -1.0) start:(pi/4))
                      with strut box 0.16
}
```

### Surface primitives, extrude & a double-sided flat

```aitna
sign_post = shape {
  part post  = cyl 0.04 1.6
  -- a 2D polygon extruded to a solid plate (dimension-raise)
  part plate = polygon [(-0.5, 0), (0.5, 0), (0.5, 0.3), (-0.5, 0.3)] |> extrude 0.04
                       |> move (0, 0, 1.5)
  -- a double-sided banner: two named sides take different materials
  part flag  = quad 0.6 0.4 |> double_sided front:obverse back:reverse |> move (0.4, 0, 1.2)

  surface obverse = flag.front
  surface reverse = flag.back
  anchor  base    = point (0, 0, 0)
}
```

### Articulated joint (1-D anchor → riggable DOF)

```aitna
robot_arm = shape {
  part base    = cyl 0.3 0.2
  part upper   = box (-0.05, -0.05, 0) (0.05, 0.05, 0.8) |> move (0, 0, 0.2)
  part fore    = box (-0.04, -0.04, 0) (0.04, 0.04, 0.6)

  anchor shoulder = axis (segment (0, 0, 0.2) (0.2, 0, 0.2))   -- Path{Framed}
  anchor elbow    = axis (segment (0, 0, 1.0) (0.2, 0, 1.0))

  -- each hinge MUST name its one freed DOF as a param (no implicit DOF)
  joint s = hinge upper to:shoulder -> angle: angle in -1.2..1.2 = 0
  joint e = hinge fore  to:elbow    -> angle: angle in  0.0..2.4 = 0.6

  -- no emit: base/upper/fore are parts, so they're output in declaration order
}
```

### Drilling rig (the tightened conventions, end-to-end)

```aitna
asteroid_rig = shape {
  param tanks:       count    in <3,4,6>  = 4
  param feet_radius: distance in 1.4..2.0 = 1.7
  param manifold_z:  distance in 1.5..2.4 = 1.72

  -- reusable typed helper: one tank's hard-elbow feed into the manifold
  fn ore_pipe(f: Frame, manifold_z: Distance): Path =
    elbow from:f.origin via:(f.origin.x, f.origin.y, manifold_z) to:(0, 0.42, manifold_z) fillet:0.1

  let tank:   Solid    = cyl 0.32 0.95 |> bevel 0.04
  let ring_t: FrameSet = ring count:tanks radius:1.05 at:(0, 0, 1.13)

  part deck = cube (3, 3, 0.32) |> bevel 0.05 |> move (0, 0, 0.5)
  part legs = connect (ring count:4 radius:1.25  at:(0, 0, 0.35))
                      (ring count:4 radius:feet_radius at:(0, 0, -1.0)) with strut box 0.16
  part tank_bank = place ring_t of { tank }
  part pipes     = place ring_t of { f: Frame ->
                     sweep (circle 0.055) along ore_pipe(f, manifold_z) }

  part tower    = cube (0.9, 0.9, 1.8) |> bevel 0.05 |> move (0, 0.7, 1.6)
  part readout  = quad 0.52 0.34 |> move (0, 0.24, 2.0)   -- a Surface part; material binds by name

  let wing: Group = group [ cyl 0.05 0.7 |> roty (pi/2) |> move (0.85, 0.6, 1.78),
                            quad 0.62 0.46 |> rotx 0.3   |> move (1.4, 0.6, 1.8) ]
  part wings = mirror axis:x of { wing }
  -- no emit: every `part` is output
}
```

Everything a reader needs is local: `fn`/`let`/`part` say what each binding *is*,
`elbow` and the rest use named args, the non-obvious `let`s and the closure param
are annotated, all coordinates are this shape's, and there's no `emit` bookkeeping.

---

## 16. Agent cheatsheet

The minimal but COMPLETE language surface you need to write Aitna well — complete,
so an author never has to guess a spelling; minimal, so it stops at what an author
acts on, and does not restate the operational semantics or implementation detail.
Full detail is in the cited sections. `spec/aitna_cheatsheet.md` is this section
standalone.

### The algebra in one paragraph

A program **denotes a form**; backends interpret the same program as mesh / SDF /
scene graph (§2). Every value is a `Shape` of one **sort** (its dimension)
carrying a **capability row** (what lower-dim structure it exposes). Operators and
combinators are **typed maps** over these; well-typed composition is closed — an
order-sorted algebra (§3). DOF come only from explicit `param`s; nothing has
hidden state (§3.8, §12).

### Delimiters (one bracket, one meaning)

```
(a, b, c)   vector / tuple — fixed-arity coords (Vec3/Vec2):  move (0,0,1), at:(0,0,0.35)
[a, b, c]   list — variable ordered collection:  group [a,b], polygon [p0,p1], emit [x,y]
            …and postfix subscript: (edges x)[k]
<a, b, c>   choice set — enumerated param domain:  count in <3,4,6>
a .. b      range — continuous interval:  distance in 1.4..2.0,  path @ 0.2..0.6
{ … }       block / closure — shape bodies, of/with lambdas:  { f: Frame -> … }
( … )       also grouping (one expr) and calls (name(args)) — disambiguated by content
```

### Sorts — and what produces each (`Shape` = any of these; subtyping = capability-subset)

```
Solid(3)      cube (1,1,1) · cyl 0.3 1 · sphere 0.5 · superfrustum … · halfspace plane
Surface(2)    disc 0.5 · quad 2 1 · ngon 6 0.4 · polygon [a,b,c] · annulus 0.3 0.5
              · sector 0.5 0.0 (tau/6)                                  (filled 2-D)
Path(1)       circle 0.5 · rect 2 1 · catmull [p,q,r] · elbow from:a via:c to:b
              · arc (0,0,0) 0.5 0.0 (tau/3)
Point/Frame   point (0,0,0) · frame origin:(0,0,1) normal:(0,0,1) up:(0,1,0)
FrameSet      ring count:6 radius:2          Group   group [a,b]      ∅   empty Solid
```

### Capabilities — what gates each (the op that needs/adds/drops it)

(How each op transforms the whole row — the preserve/drop/add table — is §3.3.)

| facet | example — needs / adds / drops |
|---|---|
| `Field` | `smoothmin(a,b,k:0.2)` needs it · `field(s)` adds it · `mesh(f)` drops it |
| `Faces` | `surface`/`loft`/`faces s` need it · `smoothmin`, `superfrustum` have none |
| `Edges` | `edges s` → `[Path]` · selective `bevel` needs it |
| `Planar` | `extrude`/`fuse`/`inset` need it (a flat region) |
| `Closed` | `extrude` profiles & `fill` need it; `loft`/`sweep`/`revolve` switch on it (Closed→Solid, open→Surface) · `∂ closed = ∅` |
| `OneSided`/`TwoSided` | `disc` is OneSided · `quad … \|> double_sided front:.. back:..` |
| `Framed` | `sweep … along p` / `place (along p …)` need it |
| `Uniform` | `place`/`radial` output → `InstancedMesh` |

### Operators (each with a minimal example)

```
∪ ∩ ∖   slab ∖ cyl 0.2 1                booleans — Solid² → Solid, or coplanar Surface{Planar}² → Surface
|>      disc 0.5 |> extrude 0.2          pure value→value pipe
∅       empty Solid                      bottom / identity for ∪
∂       ∂ box → Surface{Closed} (shell)  ·  ∂ surf → Path · ∂ path → endpoints · ∂∂x = ∅
@       circle 1 @ 0.25 → Frame          ·  path @ 0.2..0.6 → sub-Path
```

### Build ↑ (raise dim) / extract ↓ (lower dim)

```
extrude   disc 0.5 |> extrude 0.3              Surface{Planar}→Solid (prism)
thicken   panel |> thicken 0.02               Surface→Solid (slab)
revolve   profile |> revolve tau              Surface|Closed Path→Solid; open Path→Surface (shell)
loft      loft profA profB                     both cappable→Solid (capped); both open Paths→Surface (ruled); mismatch→E-CAP
sweep     sweep (circle 0.05) along railPath   Closed profile→Solid (tube); open Path→Surface (ribbon)
fill      fill (∂ shell)                       Closed→ the thing it bounds (∂⁻¹)
offset    gear2d |> offset -0.02               Solid→Solid / Planar Surface→Surface (NOT field-gated)
round     cube 1 |> round 0.05                 fillet-all (global counterpart of selective bevel)
shell     cube 1 |> shell 0.04                 hollow a Solid to a wall (or lift a Surface, =thicken)
faces     faces plate → [Surface]    edges plate → [Path]    section solid plane → Surface
```

### Combinators

```
radial    radial count:6 radius:2 of { bolt }
grid      grid x:4 y:3 step:(2,2,0) of { tile }
linear    linear count:8 offset:(1,0,0) of { rung }
ring      ring count:6 radius:2 at:(0,0,1)              → FrameSet
place     place fs of { pod }       ·  place fs of { f: Frame -> stud f }
connect   connect ringTop ringBot with strut box 0.16  (one strut per pair; a frustum truss)
mirror    mirror axis:x of { wing }                    (reflected copies)
detail    panelize on face rows:3 cols:3 gap:0.08  ·  greeble on face count:9  ·  inset on face size:(.7,.4)
coerce    mesh(fieldExpr)  ·  field(solidExpr)  ·  hull(group)
group [a,b] : Group (bundle, kept separate)   vs   a ∪ b : Solid (welded into one)
```

### Assembly (attach) — every residual DOF is pinned or a declared param (never implicit)

```
attach B to:a [by:B.anchor]            align B's frame onto anchor a; residual DOF = dim(a)
  Frame   attach panel to:wall.mount                              0 DOF — rigid
  Path    hinge door to:hinge_axis -> angle: angle in 0..tau = 0   1 DOF — independent param
          slide car  to:rail       -> s:     ratio in 0..1   = 0
          slide claw_r to:rail_r   -> s = grip            COUPLED DOF — derived off a driver param
  Surface attach tile to:deck.top at:(u, v) roll:θ               3 DOF — pin or make params
```

### Bindings, roles & scope (with examples)

```
let     let r: Distance = 0.3                     local value/template (private; `: T` optional)
fn      fn cap(r: Distance): Surface = disc r     reusable typed function (returns a VALUE)
        fn arm(p: Frame): Solid = { let a = …  let b = …  result a ∪ b }   block body =
        `let`/`fn` locals then `result <expr>` (multiline; no `;`). A fn/closure denotes a
        value, never an output node, so `part`/`emit`/`anchor`/`surface`/`joint` are not
        allowed inside — emit stays shape-scoped. Closures take blocks too:
        `of { f: Frame -> let s = stud(f)  result s }`. Single-expression form needs no braces.
        (`result` is reserved only inside a `{}` body — a free identifier everywhere else.)
part    part body = cube (1,1,1)                  output node (identity; emitted by default)
param   param n: count in <3,4,6> = 4             interface param (animatable unknown)
constraints — route by kind:  a = expr  → `let a = expr` (derived, acyclic; NOT a param)
                              a < b / relation must hold → `where a < b`  (pure check, compile-time)
                              mate / alignment → `attach`/anchors (§10), not a constraint
                              (no solver: `where` is checked not solved; narrowing is a search-layer job)
anchor  anchor grip = frame origin:(0,0,1) normal:(0,0,1) up:(0,1,0)   (Frame|Path|Surface handle)
surface surface top = planar on plate normal:(0,0,1)   region-selector of a SOLID (not needed for a Surface part)
joint   joint e = hinge fore to:elbow -> angle: angle in 0..2.4 = 0.6   (independent DOF param)
        joint r = slide fb to:rail_r  -> s = grip                       (COUPLED: derive off a driver param)
emit    emit [back, seat]            OPTIONAL — reorder/exclude/collapse; else all parts emit
scope   at:(0,0,1) is local · at world:(0,0,1) global · mirror axis:x of {…} local
import  import "lib/parts" as p      →     place fs of { p.tank }
naming  Capital = sort (Surface, Frame) · lowercase = keyword (surface, frame)
```

### Conventions — agent-generated code follows all of these

The parser is permissive (infers types, accepts positional args); agent-generated
Aitna is not — these keep every line readable in isolation (§1, local reasoning):

1. **Annotate where the kind isn't obvious.** Required on every `fn` signature and
   closure parameter, and on any `let` whose sort isn't clear from the RHS head:
   `let drill: Path = catmull […]`, `{ f: Frame -> … }`. `sphere 2.5` needs none;
   `a @ t`, `hull g`, `∂ x` do.
2. **Name arguments past the obvious two.** Positional only for 1–2 unambiguous
   args (`sphere 2`, `move (x, y, z)`); named for the rest —
   `elbow from:a via:c to:b fillet:0.1`, never `elbow a c b 0.1`. Argument-order
   slips are the most common generation bug; named args delete the category.
3. **`let` / `fn` / `part`, never a bare assignment** (§4) — the binding form must
   state whether a thing is a local value, reusable logic, or an output node.
4. **One coordinate frame per shape** (§4): local unless `world`.
5. **Lean on purity** (§12): no statement order, no hidden state.
6. **Self-evident names.** Identifiers must read in isolation — no single-letter
   or insider abbreviations (`manifold_z` not `mz`, `feet_radius` not `feet_r`,
   `f.origin` not `f.co`). Worked examples are reference material agents pattern-
   match against, so their names are house style, not throwaway.

The test for any line: *can its kind, frame, and effect be read without looking
elsewhere?* If not, annotate or restructure.

---

## 17. Keywords

| Category | Keywords |
|---|---|
| Object structure | `shape`, `part`, `anchor`, `surface`, `joint`, `emit` |
| Bindings | `let`, `fn` |
| Modules | `import`, `as` |
| Scoping | `world`, `local` |
| Parameters / constraints | `param`, `where` |
| Solid primitives | `sphere`, `cube`, `cyl`, `cone`, `box`, `prism`, `superfrustum`, `halfspace` |
| Surface primitives | `disc`, `quad`, `square`, `ngon`, `polygon`, `plane`, `annulus` |
| Path primitives | `circle`, `rect`, `polyline`, `catmull`, `arc`, `elbow` |
| Empty | `empty` (`∅`) |
| Scalar functions | `sqrt` (`√`, glued), `deg`, `cos`, `sin`, `tan`, `abs`, `min`, `max` |
| Math constants | `pi`, `tau`, `e`, `phi`, `plastic`, `supergolden`, `varpi` (`ϖ`, provisional) |
| Transforms | `move`, `scale`, `rotx`, `roty`, `rotz`, `rotate`, `deg` |
| Array combinators | `radial`, `grid`, `linear`, `map` |
| Pose algebra | `ring`, `place`, `connect`, `strut`, `frame` |
| Reflective / routed | `mirror`, `sweep`, `loft` |
| Dimension ladder | `extrude`, `thicken`, `shell`, `revolve`, `fill`, `boundary` (`∂`), `faces`, `edges`, `section` |
| Metric offset | `offset`, `round` (not field-gated) |
| Evaluation | `at` (`@`) |
| Surface orientation | `double_sided`, `front`, `back` |
| Detail | `panelize`, `greeble`, `inset` |
| Coercions | `mesh`, `field`, `hull` |
| Group aggregators | `weld` (∪-fold, `fillet:` for rounded), `bounds` (AABB), `g @ center` (centroid) |
| Closure helpers | `of`, `with`, `along`, `from` |
| Edge treatments | `bevel` (chamfer), `round` (fillet) |
| Boolean (infix or word) / blend | `∪`/`union`, `∩`/`intersect`, `∖`/`difference`, `weld`, `smoothmin` |
| Anchor / surface constructors | `point`, `on`, `planar`, `group`, `skin`, `mate`, `axis`, `segment` |
| Curved-face selectors | `cylindrical`, `conical`, `spherical` (`on s axis:…`), `faces from X` |

| Assembly / joints | `attach`, `by`, `to`, `roll`, `flip`, `hinge`, `slide` |

---

## 18. Summary

Aitna is a compact, **typed**, authored-object 3D DSL: a small order-sorted
geometry algebra whose programs *denote forms* and whose backends are
interpreters (Blender / Three.js / SDF). Sorts are dimensions (`Point` / `Path` /
`Surface` / `Solid`) and capabilities track which lower-dimensional structure a
value exposes plus field-ness, so the language can be maximally expressive —
keeping field primitives (`superfrustum`, `smoothmin`) **and** boundary structure
(faces, edges, planar surfaces) both — while the compiler rejects incoherent or
unrealizable combinations and reports portability. Structure (parts, frames,
anchors, surfaces, instancing) survives lowering. Parameter-value selection and
equational canonicalization live outside the language, the latter in
`aitna_equational_rewrites.md`.
