# Aitna Operational Reference Semantics v1

Companion to `aitna_language_brief_v2_3.md`. The brief is the *design rationale*;
this is the **checkable contract**: a concrete grammar, the typing judgments, the
capability transfer function, the DOF-accounting rule for `attach`, the
constraint-routing rules, and the lowering (denotation) model — enough that a tool
can decide whether a program is **valid** and the worked examples can be machine
checked.

It is implemented by the reference checker in `aitna/` (`python -m aitna.cli
FILE`). Where this doc and the brief disagree, the brief wins on *intent*; this
doc wins on *what the checker enforces* (and any divergence is a bug to file).

A program is **valid** iff it (1) parses, (2) every name resolves, (3) every
binding obeys its form's contract, (4) every operation is well-typed on its
operands' sorts + capability rows, (5) every `attach`/joint accounts for exactly
`dim(anchor)` residual DOF, (6) constraints are routed by kind (`let` acyclic,
`where` boolean), and (7) delimiter discipline holds. Validity is *static* — no
evaluation, no solver (§11 of the brief).

---

## 1. Lexical grammar

```
comment    ::= "--" … <eol>                         (discarded)
ident      ::= [A-Za-z_][A-Za-z0-9_]*               (lowercase head by convention)
Sortname   ::= [A-Z][A-Za-z0-9_]*                   (Capital = sort: Solid, Surface, Frame…)
number     ::= int | float                          (pi, tau, deg(x) are exprs, not tokens)
keyarg     ::= ident ":"                             (named argument head, e.g. fillet:)
```

Symbols (longest-match): `|>` `..` `->` `<=` `>=` `==` `!=` `∪` `∩` `∖` `•` `∂`
`∅` `@` `=` `<` `>` `(` `)` `[` `]` `{` `}` `,` `:` `*` `/` `+` `-`.

`<` and `>` are **context-typed** by the parser: immediately after `in` they open
a choice set `< … >`; inside a `where`/arithmetic expression they are comparisons.
Everywhere else a stray `<`/`>` is a delimiter error.

Keywords are the union of the §17 keyword table. A keyword is never an identifier.

---

## 2. Sorts, capabilities, subtyping

```
Sort   S  ::= Point | Path | Surface | Solid | Frame | FrameSet | Group(τ) | Empty(S)
Facet  φ  ::= Field | Faces | Edges | Planar | Closed | OneSided | TwoSided
            | Framed | Uniform
Type   τ  ::= S{φ…}                                  (a sort + a capability set)
```

`dim(Point)=0, dim(Path)=1, dim(Surface)=2, dim(Solid)=3`. `Frame` is an oriented
`Point` (dim 0); `FrameSet` is a set of `Frame`s; `Group(τ)` is a collection.

**Subtyping** is *capability-superset at equal sort*:
`S{Φ} <: S{Φ'}  iff  Φ ⊇ Φ'`. An op requiring `S{φ}` accepts any `S{Φ}` with
`φ ∈ Φ`. `Group(a) <: Group(b)` iff `a <: b`. There is no cross-sort subtyping
(a `Surface` is not a `Solid`); crossing sorts is always an explicit op
(`extrude`, `∂`, `fill`, coercions).

`Empty(S)` (`∅`/`empty S`) inhabits every type at sort `S` (it is `⊥`): it
typechecks anywhere an `S{…}` is wanted and is the identity for `∪`.

---

## 3. Typing judgments

Environment `Γ` maps names to `(form, τ)` where `form ∈ {let, fn, part, param,
anchor, surface, joint}`. Judgment `Γ ⊢ e : τ`. Selected rules (the full transfer
table is brief §3.3; this section states the ones the checker decides):

### 3.1 Primitives (introduce — closed rows)

```
──────────────────────────  cube/box/cyl/cone/prism : Solid{Field,Faces,Edges}
──────────────────────────  sphere/superfrustum     : Solid{Field}
──────────────────────────  halfspace                : Solid{Field,Faces}
──────────────────────────  disc/quad/square/ngon/polygon/plane : Surface{Planar,OneSided,Edges}
──────────────────────────  circle/rect              : Path{Closed,Planar,Framed}
──────────────────────────  polyline/catmull/arc/elbow : Path{Framed}
──────────────────────────  point : Point      frame : Frame      ring … : FrameSet
```

### 3.2 Transforms (isometry vs non-uniform scale)

```
Γ ⊢ a : S{Φ}
─────────────────────────────────────  move/rotx/roty/rotz/rotate/uniform-scale
Γ ⊢ a |> move … : S{Φ}                  (row unchanged)

Γ ⊢ a : S{Φ}        scale is non-uniform
──────────────────────────────────────  scale (x,y,z), x,y,z not all equal
Γ ⊢ a |> scale … : S{Φ \ {Field}}       (keep Faces/Edges/Planar/Closed; DROP Field)
```

### 3.3 Booleans & blend

```
Γ ⊢ a : Solid{Φ_a}   Γ ⊢ b : Solid{Φ_b}
────────────────────────────────────────────────────  a ∪ b / a ∩ b / a ∖ b
Γ ⊢ a ⊕ b : Solid{Faces, Edges, Field iff Field∈Φ_a∩Φ_b}

Γ ⊢ a : Solid{…,Field}   Γ ⊢ b : Solid{…,Field}
────────────────────────────────────────────────  smooth(a,b,k:_)  (Field-gated)
Γ ⊢ smooth(a,b) : Solid{Field}                     (DROP Faces, Edges)

bevel : Solid{…,Edges} → Solid{Faces}              (CONSUMES Edges; error if no Edges)
```

### 3.4 Build ↑ / extract ↓ (the dimension ladder)

```
extrude  : Surface{Planar} → Solid{Field,Faces,Edges}        (needs Planar)
thicken  : Surface{…}      → Solid{Field,Faces,Edges}
revolve  : Surface | Path{Closed} → Solid{Field}
loft a b : a,b each Surface|Path{Closed} → Solid{Field}      (both must be Closed)
sweep p along r : p Surface|Path, r Path{Framed} → Solid{Field}   (rail needs Framed)
fill     : Path{Closed,Planar} → Surface{Planar,OneSided,Edges}
         | Surface{Closed}     → Solid{Field,Faces,Edges}

∂ / boundary : Solid → Surface{Closed} | Surface → Path{Closed}
             | Path → Point | (Closed value) → Empty            (∂∂ = ∅)
faces  : Solid{Faces}        → Group(Surface{OneSided,Edges})   (+Planar per flat face)
edges  : Solid{Edges}|Surface{Edges} → Group(Path{Framed})
section: Solid → Surface{Planar,OneSided}
```

### 3.5 Combinators (capability-polymorphic)

`radial/grid/linear/place/connect/mirror` preserve the element row and return a
`Group{Uniform}` (for the array family) or `Group` (`mirror`). `ring` →
`FrameSet`. `place fs of {e}` → `Group(τ_e){Uniform}`. `connect ra rb with strut`
→ `Group(Solid){Uniform}`. Detail ops (`panelize`/`greeble`/`inset`) require a
`Surface{Planar}` host and return `Group(Solid)`; the host row is unchanged.

### 3.6 Coercions (explicit representation swap)

```
mesh  : Solid{…,Field} → Solid{Faces,Edges}     (DROP Field)
field : Solid          → Solid{Field}           (DROP Faces,Edges)
hull  : Group          → Solid{Field,Faces,Edges}
```

### 3.7 Evaluation `@`

```
Γ ⊢ p : Path{…,Framed}        Γ ⊢ p : Surface{…}
─────────────────────         ──────────────────
p @ t : Frame                 surf @ (u,v) : Frame      (oriented source → Frame)
p @ lo..hi : Path             surf @ (a..b, c..d) : Surface   (range → same-sort sub-piece)
```
On a non-`Framed`/non-oriented source `@ coord` yields `Point`.

---

## 4. Binding-form contract (decided structurally, not by type)

| Form | Legal RHS sort | Emitted | In Γ as | Extra rule |
|---|---|---|---|---|
| `let x [: T] = e` | any | no | `let` | RHS sort must match `: T` if given |
| `fn f(a:T,…): R = e` | — | no | `fn` | every param annotated; body : `R` |
| `part x = e` | any geometry sort or `Group` | **yes** | `part` | identity node |
| `param x: K in D = v` | — | no | `param` | `K` a param kind; `D` a domain; `v ∈ D` |
| `where pred` | `Bool` | no | — | pred over params/lets only |
| `anchor x = e` | `Frame`/`Path`/`Surface` | no | `anchor` | value sort ∈ {Frame,Path,Surface} |
| `surface x = e` | `Surface` | no | `surface` | RHS is `planar on S …`/`X.front`/`group […]` |
| `joint x = hinge/slide …` | — | (the attached part emits) | `joint` | declares its freed DOF `param` |
| `emit […]` / `emit (e)` | — | overrides | — | names must be parts |

A **bare assignment** `x = e` (no `let`/`fn`/`part`/role keyword) is an error
(brief §16.3). `group […]` typed as `Solid` is an error (§6); `union`/`∪` typed as
`Group` is an error.

---

## 5. DOF accounting (`attach`, `hinge`, `slide`, surface mate)

For `attach B to:a [by:B.anchor] …`, let `d = dim(typeof(a))`. The checker
requires **exactly `d` residual DOF accounted for**:

```
d = 0  (Frame anchor)   : attach B to:a                       — complete, no DOF clause
d = 1  (Path anchor)    : MUST be a hinge/slide with `-> name: kind in D = v`
                          (a bare `attach` over a Path anchor is an ERROR)
d = 3  (Surface anchor) : at:(u,v) roll:θ   — each of u,v,θ either pinned (a number)
                          or a declared `param`; a missing axis is an ERROR
```

Every freed DOF is **pinned** (literal/expr) or a **`param`** — never implicit
(brief §3.8/§10). `hinge`/`slide` over a non-`Path` anchor is a sort error; a
`Path` anchor without a joint is a "missing DOF param" error.

---

## 6. Constraints — routing by kind (§11; no solver)

- `let a = expr` — derivation. The `let`-dependency graph must be **acyclic**; a
  cycle is a compile error. `param`s are independent (a `param` may not be defined
  by `let`).
- `where pred` — a pure `Bool` predicate over `param`s and `let`s. Checked
  statically; never back-solved. A `where` that references a non-param/non-let
  name, or whose body isn't boolean, is an error.
- geometric relations → `attach`/anchors (§5), not constraints.

---

## 7. Lowering / denotation (what a valid program *means*)

A `shape { … }` denotes a **labeled structure tree**: an ordered group of its
`part` nodes (declaration order unless `emit` overrides), each carrying identity,
its transform stack, and any attached children (membership = parenting, §10).
`anchor`/`surface`/`joint` annotate nodes; `let`/`fn`/`param`/`where` vanish at
lowering (substituted / checked away). The checker does **not** evaluate geometry;
it certifies the tree is well-formed and well-typed so any conformant backend
(Blender / Three.js / SDF) can interpret it. Joint DOF `param`s survive as
named rig handles (riggable; §10/§14).

---

## 8. Diagnostics contract

Every rejection is one of a closed set of **codes**, each localized (line, col)
and carrying a one-line repair hint (brief §3.5):

```
E-PARSE      malformed syntax / wrong delimiter for the role
E-DELIM      right bracket, wrong meaning (vector vs list vs choice vs range)
E-NAME       unresolved name / use-before-decl across the dep graph
E-BIND       bare assignment, or wrong binding form for the value
E-SORT       sort mismatch (Surface where Solid wanted, group typed Solid, …)
E-CAP        capability missing (surface on a smoothed solid; loft on open profile)
E-DOF        attach/joint residual DOF unaccounted (or hinge on non-Path)
E-CONSTR     where not boolean / let cycle / param defined by let /
             param value outside its kind's math domain or its declared domain
E-TARGET     library code uses a non-portable op (target-polymorphism, §3.7)
W-RANGE      param value legal but outside its kind's natural band
             (angle beyond ±tau, ratio outside [0,1], scale ≤ 0, zero-size)
I-COUPLE     several joints drive structurally-parallel geometry with separate DOF
             params — they MIGHT want coupling to one driver (§10); suggestion only
```

**Three severity tiers** (wrong > probably-wrong > an-op-you-may-not-know):

- **error** — the `E-*` set above. Blocks; a program with zero errors is **valid**.
- **lint** (`W-RANGE`; `E-TARGET` outside a library) — probably wrong, but legal.
- **improve** (`I-*`) — a *suggestion*: a valid program could use an operation the
  author may not have known about. Many flagged cases are perfectly fine as-is, so
  this is never a warning. Improvements are **suppressible** (`--no-improve` /
  `improvements=False`) and never affect validity.

Improvement detectors are intentionally conservative (suggest only on a strong,
specific signal). The first: **`I-COUPLE`** — a shape with ≥ 2 joints of the same
kind whose driven parts share a structural signature (same construction modulo
numbers/vectors — e.g. a mirrored pair) and whose **independent** DOF params have
the same kind + domain. It fires only while they are independent (it disappears
once coupled) and never when domains differ (a deliberate asymmetry like
shoulder-vs-elbow is left alone).

Param kinds (§6 of the brief) are distinct numeric types. The checker types each
`param`/kind-annotated binding at its kind sort (`Angle`, `Distance`, `Length`,
`Count`, `Index`, `Scale`, `Ratio`, `Bool`), all members of the `Numeric` family
(freely interconvertible with `Scalar` for arithmetic). The hard math domain is an
`E-CONSTR`; the natural band is a `W-RANGE` lint; the default must lie in the
declared domain (`E-CONSTR`).
