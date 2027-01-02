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
number     ::= int | float                          (pi, tau, deg(x), 45° are exprs, not tokens)
keyarg     ::= ident ":"                             (named argument head, e.g. fillet:)
```

Symbols (longest-match): `|>` `..` `->` `<=` `>=` `==` `!=` `∪` `∩` `∖` `•` `∂`
`∅` `√` `°` `◌` `@` `=` `<` `>` `(` `)` `[` `]` `{` `}` `,` `:` `*` `/` `+` `-`.

`√` is sugar for `sqrt`, valid only when its operand is **glued** (no preceding
whitespace) and is a number or `(` — `√2`, `√(a+b)` parse; `√ 2`, `√x` are
`E-PARSE`. The lexer tracks per-token leading whitespace for this and for the
glued paren-call rule (`deg(45)` vs `move (x,y,z)`).

`<` and `>` are **context-typed** by the parser: immediately after `in` they open
a choice set `< … >`; inside a `where`/arithmetic expression they are comparisons.
Everywhere else a stray `<`/`>` is a delimiter error.

Keywords are the union of the §17 keyword table. A keyword is never an identifier.

---

## 2. Sorts, capabilities, subtyping

```
Sort   S  ::= Point | Path | Surface | Solid | Frame | FrameSet | Group(τ) | Empty(S)
Facet  φ  ::= Faces | Edges | Unbounded | Planar | Closed | OneSided | TwoSided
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
typechecks anywhere an `S{…}` is wanted and is the identity for `∪`. A bundle or a
`weld` of no copy is `∅`, also when it is moved or inside another bundle.

**`Shape` is the UNION of the geometric sorts, and is NOT itself a sort:**

```
Shape  ≙  { Point, Path, Surface, Solid, Frame, FrameSet, Group, Empty }
```

There is no `Shape` production in the grammar above, and there must not be one:
a `Shape` sort would need cross-sort subtyping, which this section refuses. So
`Shape` is a PREDICATE over sorts. It has one use — the annotation `let x: Shape
= e`, which asserts that `e`'s sort is a member, and which the checker refuses
when it is not (`types.is_shape` / `types::is_shape`; `E-SORT`). The annotation
binds `e`'s own precise type, so no capability is erased. `Axis` is excluded: a
rotation line is a joint handle, split from `Path` by OPERATION and not by
geometry.

### 2.1 Collections: list `[…]` vs product `(…)` — the ROLE principle

Aitna has two bracketed aggregates, and the choice between them is **not** decided
by whether the element types differ. It is decided by **role**:

> **A list `[a, b, …]` is *many things in the SAME role*, consumed uniformly
> (map / fold / cycle) — its length is incidental. A product `(a, b, …)` is a
> *fixed set of DISTINCT roles*, consumed by naming each position (destructure) —
> its arity is structural.**

- **List** `[…]` : sort `Group(τ)` — one element role, variable length, ordered,
  iterated. Every element is interchangeable-in-kind: it is fed to the *same*
  operation (`finish with:[m0,m1]` cycles a material per copy; `<layout> of
  [disc, quad]` cycles a profile per anchor; `loft [p0,p1,p2]` puts one surface
  through its sections; `group […]`). Element sorts MAY differ — the join is the element type
  — and that heterogeneity is incidental, not a signal.
- **Product** `(…)` : a fixed-arity tuple; position *i* carries a distinct sort
  and a distinct job. You cannot add, drop, or reorder a position without
  changing the meaning. Coordinates `(x,y,z)`/`(u,v)`, a size band `(lo,hi)`, a
  matched pair from a zip `(a,b)` — each is destructured, never looped. *(v1
  specializes the all-numeric case to the `Vec` value-sort with vector arithmetic;
  the general per-position-sort tuple + destructuring binders are planned — a
  `Vec` is then the arity-{2,3} refinement of a product whose components are all
  in `NUMERIC` (`Scalar`/`Distance`/`Angle`/…, so `(0, 0, h:Distance)` is a `Vec`).)*

**Type-homogeneity is a symptom, not the axis** — it neither implies product nor
is required for it. Two decisive counterexamples: `[disc, quad]` varies in kind
yet is a **list** (both play the one role "profile stamped at an anchor," cycled);
`(lo, hi)` shares the `Scalar` type yet is a **product** (min and max are distinct
roles). Operational test an author can apply from intent alone, without the
checker: *"will I do the same thing to each (→ `[…]`) or use each position for a
different thing (→ `(…)`)?"* — equivalently, *"does adding/removing an element
still make sense (list) or is every slot load-bearing (product)?"* The consequent
properties (variable vs fixed arity, iteration vs projection) all follow from the
role, which is the root. Nesting composes cleanly: a `zip` yields a **list of
products** `[(a₀,b₀), …]` — outer list (many matched pairs, looped), inner product
(position + param, named).

---

## 3. Typing judgments

Environment `Γ` maps names to `(form, τ)` where `form ∈ {let, fn, part, param,
anchor, surface, joint}`. Judgment `Γ ⊢ e : τ`. Selected rules (the full transfer
table is brief §3.3; this section states the ones the checker decides):

### 3.1 Primitives (introduce — closed rows)

```
──────────────────────────  cube/box/cyl/cone/prism : Solid{Faces,Edges}
──────────────────────────  sphere                  : Solid
──────────────────────────  halfspace                : Solid{Unbounded,Faces}
──────────────────────────  disc/quad/square/ngon/polygon/plane/annulus/sector : Surface{Planar,OneSided,Edges}
──────────────────────────  circle/rect              : Path{Closed,Planar,Framed}
──────────────────────────  polyline/catmull/arc/elbow : Path{Framed}
──────────────────────────  point : Point      frame : Frame      ring … : FrameSet
```

*The corners of a regular polygon.* `ngon(n, r)` and the two caps of `prism(n, r, h)` have the
corners `c_k = r·(sin φ_k, −cos φ_k)` with `φ_k = π(2k − 1)/n`, `k = 0 … n − 1`. The angle `φ` runs
counter-clockwise from −Y. So the edge from `c₀` to `c₁` is parallel to X on the −Y side, for each
`n`, and `r` is the distance from the centre to a corner. The corners go counter-clockwise from
the left end of that edge, as those of a `quad` do. The law holds for each use: the plain shape,
`extrude`, `round`, a section of a `loft` or a `sweep`, a mark, a chart and `∂`.
(`pathmath.polygon_corners`, `pathmath::polygon_corners`.)
`planar(normal: d) on` a `prism` or an extruded `ngon` charts the flat side that faces along
`d`: its centre is at `r·cos(π/n)`, and its width is `2r·sin(π/n)`. Where a corner points along `d`, the
chart lies at the corner.

### 3.2 Transforms (isometry vs non-uniform scale)

```
Γ ⊢ a : S{Φ}
─────────────────────────────────────  move/rotx/roty/rotz/rotate/scale
Γ ⊢ a |> move … : S{Φ}                  (row unchanged, also for a scale that is not uniform)
```

The subject is geometry, a Frame, an Axis or a FrameSet. A transform of a point, a vector or
a number is `E-SORT`: a bare vector does not say if it is a position or a direction, so the
transform has no one meaning. Move a point with arithmetic, `v + d`.

**A transform moves the whole denotation.** `⟦a |> scale(s)⟧ = S·⟦a⟧`, where `S` is the linear map of
`s`. So a scale also scales each length that `a` holds: the height of an `extrude`, the thickness of a
`thicken` or a `shell`, the distance of an `offset`, the size of a `bevel` or a `round`, the radius of
a blend, and the `gap:` of a `fracture`. `disc(1) |> extrude(1) |> scale(2)` is 4 wide and 2 high. For
a solid, `volume(a |> scale(s)) = |det S| · volume(a)`. Under a non-uniform scale such a length has one
value for each direction: `cube(1) |> bevel(0.1) |> scale((1, 1, 2))` has chamfers that are twice as
high as they are wide. To keep a length, write it after the `scale`.

Each transform requires its arguments: `rotate` takes two, each other transform takes
one, and `scale` takes one factor or one VECTOR of factors. `extrude` requires its
height. The checker refuses a missing argument, and the evaluator refuses it with the
same text (`E-ARG`). The axis of `rotate` is a VECTOR or a `Frame`. Another sort is
`E-SORT`, and so is the word `x`, `y` or `z` when no declaration has that name.

Each ARGUMENT of a built-in head has a sort, and another sort is `E-SORT`: a solid is no
vector (`move(lump)`), a vector is no number (`count: step`), and a material is no shape
(`steel |> move(v)`). `vocab.SLOT_SORTS` lists the arguments. A call of a value is `E-CALL`,
also with no arguments (`lump()`). A pipe makes no instance of a `shape` (`E-CALL`).

One number is no VECTOR: `move(1)`, `frame(normal: 1)` and `segment(1, p)` are `E-SORT`. One
number is a uniform size or step only in `scale`, in the size of a `cube` and in the `gap:` of a `grid`.

**Rotation pivot (ratified DECISIONS.md 2026-08-15).** `rotx`/`roty`/`rotz`/
`rotate` rotate about the world origin. `about: p` names a pivot POINT `p` and
denotes the composition

```
a |> rot(θ, about: p)   ≡   a |> move(−p) |> rot(θ) |> move(p)        = T(p)·R·T(−p)
```

where `T(v)` is the translation matrix (`Mat4.translate`, geo.py; `Mat4::
translate`, mat4.rs) and `R` is the rotation the bare call denotes (`Mat4.rot`
/ `Mat4.axis_angle`). The desugar IS that idiom — the evaluators apply the
same three matrices in the same order (`_rot_about`, evaluator.py; `rot_about`,
eval.rs), so the two spellings produce identical geometry trees, exactly. The
words `origin` and `center` are pivot keywords in the `about:` slot, not
bindings: `origin` = (0,0,0) (the explicit default; it silences `I-PIVOT`);
`center` = the subject's own centroid AT APPLICATION TIME — the same
AABB-centre measurement `subj @ center` makes (`_centre`, evaluator.py;
`extent::centre`, extent.rs). Any other expression evaluates as a point
(`_v3`: a Frame yields its origin).

`rotate(θ, F)` with a Frame `F` rotates about the AXIS LINE `(F.origin,
F.normal)` — the same (pivot, axis) reading a joint gives a frame:
`T(o)·R(n̂,θ)·T(−o)` with `o = F.origin`, `n̂ = F.normal`. A Frame pivot plus
`about:` states two pivots and is refused (`E-ARG`). `about:` on `move`/
`scale`/`align` is refused (`E-SORT`): only a rotation has a pivot to name.

`I-PIVOT` (advisory, syntactic): a `rot*` with no `about:` applied after a
`move` in the SAME `|>` pipeline pivots about the world origin and swings the
moved part on an arc. Any `about:` value — or a Frame pivot — silences it.

### 3.2.1 Directional quantities — three transformation laws

A transform acts on *positions* one way (the affine map) and on *directions*
three different ways, depending on what the direction MEANS. The laws coincide
on proper isometries — rotation + translation, i.e. every transform in the
language except a reflection (`mirror`, negative scale) and non-uniform
`scale` — which is exactly why plumbing that transforms all directions one way
works everywhere until one of those two shows up. For the linear part `M` of
the transform:

| law | rule | what it is | canonical instance |
|---|---|---|---|
| **true vector** | `v′ = M·v` | a displacement direction | translation, **slide axis**, velocity, path tangents |
| **pseudovector** | `v′ = det(M)·M·v` | a ROTATION axis (axial vector; any cross product of two true vectors) | **hinge/spin axis**, angular velocity |
| **covector** | `v′ = M⁻ᵀ·v` | a plane NORMAL (a gradient — it measures *across* a surface, not along one) | **frame normal**, chart normal |

Intuitions for the two divergences:
- *Reflection vs pseudovector*: the mirror image of a rotation happening in a
  plane perpendicular to the mirror is the SAME rotation (an x-mirror maps
  (x,y,z)→(−x,y,z) and never touches y/z) — a mirrored knee still hocks
  backward, a mirrored wheel still rolls forward. Plain `M·v` flips the axis
  and produces the ANTI-mirror (the knee folding forward): a real shipped bug,
  found the first time `mirror` replicated a rig.
- *Non-uniform scale vs covector*: squash a sphere and its surface normals must
  *steepen*, not squash — `M⁻ᵀ` is what keeps a normal perpendicular to every
  transformed in-plane tangent (the defining invariant).

**Where the laws live.** NOT in the surface type system, and NOT in author-
facing docs: the same `(0,0,1)` literal is legitimately a move offset, a hinge
axis, and a selector normal within one program, and the law only becomes
meaningful at the site that *consumes* the direction. Authors get the
BEHAVIORAL guarantee ("a mirrored limb moves as the true mirror image; model
one side and mirror it") — the cheatsheet must never say "pseudovector". The
laws are an IR/backend obligation:

1. Every stored direction in the Geo IR / rig payload transforms via
   `Mat4.xform_dir(v, law)` with its OWN law — never a hand-rolled
   tip-minus-origin. Current table: hinge/spin axis = pseudovector; slide
   axis = true vector; travel = its path's points transform as points and the
   follower re-derives orientation from the posed tangent, in the frame that the
   pose turned (§5, "The pose of a travel rig"); frame origin =
   point, frame normal = covector, frame up = true vector. Each frame of a
   `FrameSet` is a pose, a position and an orientation: the position transforms
   as a point, and the orientation takes the linear part `M` alone. So a layout
   that is moved lands where the move puts it, for each reader (`place`,
   `connect`, a frame binder).
2. **Re-derive over transport** wherever possible: a quantity recomputed from
   transformed geometry is immune to the law question by construction. This is
   why mesh face normals are recalculated after realize (reflected winding
   comes out outward), why a frame's RIGHT axis is re-derived (`up × normal`,
   the `_make_frame` invariant) instead of transported — a transported right
   flips the basis handedness under reflection and poisons any later
   proper-rotation assumption (quaternion conversion) — and why boolean-
   provenance and face selectors resolve against the realized mesh.
3. A bare `axis` ANCHOR transports as a true vector: its law is decided by the
   joint that eventually consumes it (hinge vs slide), and `_pose_rig` applies
   the real law once the joint kind exists.
4. FrameSet stamp poses may be IMPROPER after a reflection (`mat @ f.rot`,
   det < 0): copies stamped through them are genuinely reflected, which is the
   intended mirror semantics — but consumers must not convert such poses to
   quaternions without checking `linear_det()`.

New backend code that touches a direction must either name its law at the
`xform_dir` call site or re-derive the quantity downstream; there is no third
option that stays correct under `mirror` and non-uniform `scale`.

### 3.3 Booleans & blend

```
Γ ⊢ a : Solid{Φ_a}   Γ ⊢ b : Solid{Φ_b}
────────────────────────────────────────────────────  a ∪ b / a ∩ b / a ∖ b
Γ ⊢ a ⊕ b : Solid{Faces, Edges}

Γ ⊢ a : Surface{Planar,…}   Γ ⊢ b : Surface{Planar,…}   (coplanar†)
────────────────────────────────────────────────────  a ∪ b / a ∩ b / a ∖ b
Γ ⊢ a ⊕ b : Surface{Planar, OneSided, Edges}            (§9.5, multi-contour)
  † coplanarity is a build-time side-condition (the facet can't carry the concrete
    plane). Operand sort selects the rule: mixing Surface and Solid ⇒ E-SORT; a
    non-Planar (curved) Surface operand ⇒ E-CAP. Applies to `weld` of surfaces too;
    the realizer REJECTS a non-coplanar planar-surface fold (it would otherwise emit
    a non-planar mesh still typed Planar — unsound). This build-time check is the
    INTENDED PERMANENT design: coplanarity depends on coordinates, which are inherently
    build-time in a parametric DSL. (A static refinement carrying the plane as
    `Planar(n,d)` was considered and DEPRIORITIZED — it can't eliminate the runtime
    check anyway since param-driven orientations stay symbolic, so it's a large
    type-system cost for the all-constant subset only. Principle: capability ROW
    static, coordinate witnesses build-time.)

Γ ⊢ a : Path   Γ ⊢ b : Path
────────────────────────────  a ∩ b   (§10; only ∩ on Paths — ∪/∖ ⇒ E-SORT)
Γ ⊢ a ∩ b : Path{Framed}     (the edge two face rims share: `(∂ x) ∩ (∂ y)`)

Γ ⊢ g : Group{Uniform}(T)   Γ ⊢ x : (single, not a Group)
──────────────────────────────────────────────────────────  g ⊕ x   (broadcast/map, §3.5)
Γ ⊢ g ⊕ x : Group{Uniform}(T ⊕ x)     (the group is the SUBJECT, on the LEFT)
  · a group on the RIGHT (`x ∖ G`) is a FOLD, not a map ⇒ E-SORT (aggregate: `x ∖ weld(G)`)
  · a heterogeneous (non-Uniform) group ⇒ E-SORT

Γ ⊢ a : Solid{…}   Γ ⊢ b : Solid{…}
────────────────────────────────────────────────  smoothmin(a,b,k:_)  (any solid has a distance)
Γ ⊢ smoothmin(a,b) : Solid                         (DROP Faces, Edges; k = smoothness)
    a call with no `k:` has 0.05, and `smoothmin(a, b, k: 0)` = `a ∪ b`, exactly

  Let d_i be the signed distance to piece i, negative inside. The solid is { x : B(x) ≤ 0 }:
    B = min over w of  Σ w_i·d_i − (k/2)·(1 − Σ w_i²),   w_i ≥ 0, Σ w_i = 1
  Two pieces give min(d₁, d₂) − h²k/4, with h = max(k − |d₁ − d₂|, 0)/k.
  · nested calls with the SAME k are ONE blend of all their pieces, so the order has no effect
  · with another k the pieces blend by the reach that both calls share, and the rest of the greater
    k belongs to its own call. Let G(u) = ½(1 − Σ u_i²), v = w_a + w_b and m = min(k₁, k₂). Then
    smoothmin(smoothmin(a, b, k: k₁), c, k: k₂) has
      B = min over w of  Σ w_i·d_i − m·G(w_a, w_b, w_c) − (k₁−m)·v·G(w_a/v, w_b/v) − (k₂−m)·G(v, w_c)
    A deeper tree has one such step between each two of its sorted k. So the solid is continuous
    in each k
  · each other operand gives the distance to its solid; a union of pieces gives the least d_i

bevel : Solid{…,Edges} → Solid{Faces}              (CONSUMES Edges; error if no Edges)
        | Surface{Planar,Φ} → Surface{Planar,Φ}    (no effect: a region has no edge of a
                                                    solid; W-BEVEL-FLAT recommends `round`)

offset d : Solid{Φ} → Solid{Φ}                     (metric offset; row UNCHANGED:
         | Surface{Planar,Φ} → Surface{Planar,Φ}    a single-shape offset is
round  r : (same signature as offset)               native to B-rep, 2-D contour, and SDF)
         on a Surface{Planar}: one exact outline, or E-CAP (§3.4, "Rounded corners of a
         flat region")
  † a non-Planar (curved) Surface operand ⇒ E-CAP (use thicken/shell for normal-
    direction thickness); a Path/Group operand ⇒ E-SORT.
```

### 3.4 Build ↑ / extract ↓ (the dimension ladder)

```
extrude  : Surface{Planar} → Solid{Faces,Edges}        (needs Planar)
thicken  : Surface{…}      → Solid{Faces,Edges}
shell    : Surface{…}      → Solid{Faces,Edges}        (lift to slab; = thicken)
         | Solid{Φ}        → Solid{Φ}                        (hollow to a wall; row unchanged)
revolve  : Surface → Solid ; Path → Surface (dimension by SORT, not closedness:
           a closed loop lathes a WATERTIGHT shell{Edges} — circle → torus — with no OneSided
           flag; an open generatrix lathes an open sheet{OneSided,Edges}. Want a solid of
           revolution: revolve the filled region)
           DEGENERATE-FOLD: an untipped flat profile CENTERED on the screw axis with a
           statically-known swept set folds — a centered disc/annulus is rotation-INVARIANT
           (swept set == the profile; realizing it stacks coincident copies whose exact
           booleans can hang), and a centered sector folds to the sector GROWN by the sweep
           angle (a full wrap closes to a disc). The evaluator drops the Revolve node for
           the swept flat region and warns ("revolve dropped (flat no-op)"). Everything
           else KEEPS its Revolve: a flat profile moved OFF the axis genuinely sweeps a
           flat ring band (correct output requires revolving — the improvement lint
           I-REVOLVE-BAND suggests the equivalent one-prim `annulus`/path authoring), and
           a tipped profile is a true solid of revolution. Fold validity is decided on the
           composed transform (ẑ fixed, centre on the axis, in-plane similarity); the flat
           check transports the profile normal by the covector law (§3.2.1). Static twins:
           W-REVOLVE-FLAT (centered/unknown) · I-REVOLVE-BAND (known off-axis).
loft a b : dimension by SORT: both Surface regions → Solid (capped); both Paths →
           Surface (closed loops → a seamless tube{Edges}, open chains → a sheet{OneSided,Edges});
           topology must agree (both closed or both open)
           (ruled, uncapped); one of each → E-CAP (a loop can't rule onto an arc)
           TWO profiles by position, or ONE list; the one named argument is `ruled:`
           (`true` | `false`), and it changes nothing for two profiles. Another count,
           a list that is not written out in the call (a name for one, `map(…)`),
           another named argument → E-ARG; a profile that is no Path
           and no Surface → E-SORT
           Surface regions that all lie in one plane → E-ARG, because the solid has no volume: the
           checker says so where the text shows the plane, and the build in each other case
           which point of `b` goes with which point of `a`: the section rule below
loft [a, b] = loft a b
loft [a, b, c, …] : the same rule over ALL sections: only Surface regions → Solid{Edges};
           at least one Path and all closed → a tube; all open Paths → a sheet; an open one
           and a closed one → E-CAP
           ONE surface, smooth through the sections, or straight between them with
           `ruled: true` ("A loft through three or more sections" below)
sweep p along r : r Path{Framed} (rail needs Framed); result profile-keyed —
                  p Surface | Path{Closed} → Solid        (tube)
                  p Path (open)            → Surface{OneSided,Edges}  (ruled ribbon)
                  p Point | Vec            → Path{Framed}  (a curve beside the rail)
                  `scale:` and `twist:` change the section along the rail (below)
                  `corner:` says what a sharp corner of the rail gives ("A corner of the rail" below)
                  a TUBE that runs into itself is ONE solid, and a tube that is wider
                  than its bend is REFUSED at realize ("A tube that passes through itself" below)
bend s along: r : s Solid, r Path{Framed} → Solid     (a map of space, "The bend" below)
                  each other sort for s ⇒ E-SORT; no `along:`, or one that is no Path ⇒ E-SORT
                  `up:` as in `sweep`: the Z of the solid follows it
fill     : Path (closed, in one plane) → Surface{Planar,OneSided,Edges}
         | Surface{Closed}     → Solid{Faces,Edges}

∂ / boundary : Solid → Surface{Closed} | Surface → Path{Closed}
             | Path → Point | (Closed value) → Empty            (∂∂ = ∅)
faces  : Solid{Faces}        → Group(Surface{OneSided,Edges})   (+Planar per flat face)
edges  : Solid{Edges}|Surface{Edges} → Group(Path{Framed})
section: Solid → Surface{Planar,OneSided}
```

**The section of a `sweep` along its rail.** `scale:` is a function
`k = (k₁, k₂)` and `twist:` a function `φ` of `s`, the fraction of the length of the rail. A
closure `{ s -> … }`, an `Ease` and a constant each denote such a function; one number means
`k₁ = k₂`. With the rail `r(s)` and its transported frame `F(s) = [u(s) v(s)]` (§3.7.1, "The frames
along a rail"), a point `p` of the profile goes to

    X(s, p) = r(s) + F(s) · R(φ(s)) · diag(k₁(s), k₂(s)) · p

- `diag(k₁, k₂)` acts in the plane where the author draws the profile, so it acts before `R(φ)`.
- `k ≥ 0`, and `k = 0` only at an end of the rail, for both components. That end is a point with
  no cap. Another value is `E-ARG`, and the message gives `s`. For a point `p` each `k` is legal.
- On a closed rail the last section must be the first one, up to a symmetry of the profile. An
  open profile has no such symmetry, so a Möbius band is refused.
- The solid folds where `k·ρ·κ ≥ 1`, with `ρ` the reach of the profile to the inner side and `κ` the
  curvature of the rail. The realizer refuses it.
- `k = 1` and `φ = 0` for all `s` give the sweep with no law, bit for bit.
- The wall has no chart yet: a mount, an `attach`, a mark or one side of `tubular on` it is `E-CAP`, and the message says
  that it is not implemented yet. The build stops. A `finish` of the whole wall needs no chart, so it works. The end caps have a chart.

The IR holds the law as the table `Sweep.law = [[s, k₁, k₂, φ], …]`, sampled in one place
(`aitna/sweep_law.py::table`, `sweep_law.rs`). It has a row at each sample point of the rail. Between
two of them it halves a step until `φ` changes by at most `tau/64` and the chord of `k` errs by at
most 1/512 of the largest `k`, but not below a step of 1/4096. Where `φ` changes, the realizer also
splits each edge of the profile that is longer than 1/8 of its reach, because a wall strip between
two turned edges is a saddle.

**A corner of the rail.** A rail has a corner at a point where its exact directions `t₀` before the
point and `t₁` after it differ, `|t₀ × t₁| ≥ 10⁻³` or `t₀ · t₁ < 0`. The pieces
of the path state the directions (§3.7.1), so a step of a sampled curve is no corner. A closed rail can have a corner at its seam. Let `θ` be the angle from `t₀` to
`t₁`, and `P` the corner. `corner:` takes three forms:

| form | the solid at the corner |
|---|---|
| `miter`, the default | The two legs go on to the plane through `P` normal to `t₀ + t₁`, and they meet there. |
| `pivot` | Each leg ends square at `P`. The profile turns by `θ` about the axis through `P` along `t₀ × t₁`, and covers a region. |
| `fillet(r)` | The rail gets an arc of the radius `r` at the corner, and the sweep follows it. |

- **The miter keeps the width of the bar.** The section at the corner is that of the leg, stretched by
  `1 / cos(θ/2)` along the unit vector of `t₁ − t₀`. So a bar of 0.16 that turns by 90° is 0.16 wide up to
  the corner. Each leg must be at least as long as the miter goes back along it. The
  realizer REFUSES a shorter one, and the message names the corner and the two other forms.
- **The pivot covers a region**, as each sweep does ("A tube that passes through itself" below). The
  part of the profile outside the axis makes a wedge of a solid of revolution. The part
  inside the axis turns into the legs. It gets a wedge too, where the legs do not hold it. The result is
  ONE solid. The profile must be a region, so a `Path`, a point or a frame as the profile is
  `E-ARG`. A rail that turns back on itself, `t₁ = −t₀`, has no axis, and the realizer refuses it. On a closed
  rail the turn of the last section to the first one must be a whole turn.
- **The fillet changes the rail before the sweep reads it.** The arc touches the legs at
  `r · tan(θ/2)` from the corner. So `s` of `scale:` and `twist:` is a fraction of the NEW rail.
  `E-ARG` when `r ≤ 0`, when the arcs of a leg need more than its length, and when a curve is beside the
  corner. A closed rail with a corner at its seam starts at the end of the arc there.
- A rail with no corner gives the same solid for each form. A sweep along an edge set takes no `corner:`. Each
  trace there has the miter, with no test of the length of a leg.

The IR carries the result and not the word. `Sweep.corners = [[i, t₀, t₁], …]` gives each corner by the
number of its point in the rail, `Sweep.pivot` is true for `pivot`, and a fillet is in the rail. Implementations:
`frame_law.py::corners` and `miter`, `pivot_law.py`, `bpy/rounded.py`, and `frame_law.rs`,
`pivot_law.rs`, `rounded.rs`.

**The bend.** `bend(S, along: r)` takes a straight solid along a path. Let `L` be the arc length
of `r` (§3.7.1), `C(s)` its point at the length `s`, and `[X(s) Y(s)]` the axes that a `sweep`
along `r` has there. Then

    B(x, y, z) = C(s) + y·X(s) + z·Y(s),    s = x + L/2
    bend(S, along: r) = { B(p) : p ∈ S }

- The X of the solid goes along the path, and its `x = 0` lies at the middle. The layer
  `y = z = 0` lies on the path and keeps each length. So `cube((length(r), …))` ends where `r` ends.
- `B` does not depend on `S`: `bend(A ∪ B) = bend(A) ∪ bend(B)`, and the same for `∩` and `∖`.
- Before the start and after the end of an open path, `B` goes on straight along the tangent there.
  The review gives the two lengths (`I-BEND-LONG`). On a closed path a longer solid is `E-ARG`.
- `S` must stay on one side of the centre of the turn. A layer at `(y, z)` keeps the part
  `1 − κ·d` of its length, with `κ` the curvature and `d` the reach toward the centre. Where
  `1 − κ·d < 0.01` at a point of `S`, the solid folds ⇒ E-ARG, with the place, the radius and `d`.
- A corner of the path inside the length of `S` ⇒ E-ARG. Two parts of the result that are more
  than one step of the path apart and that cross ⇒ E-ARG. The realizer decides all three.
- The result has no `Faces` and no `Edges`: most flat faces are curved now, so a selector by
  direction would name another set for each path. The author names a face before the bend.
- The texture space of the result is that of `S`. So the grain of a solid pattern follows the path.
  A plain `|> move` does not carry it (R13), and a bend does.

The realizer cuts the triangles of `S` along the planes `x = xᵢ`. There is one for each step of the
canonical sampling of `r` (§3.7.1), and a piece that turns by more than 1/48 of a turn in one step
takes twice as many steps, again and again. The fold test reads the exact curvature, so it does not
depend on the steps. Between two planes `B` is the mix of the two sections. The axes at a step are
normal to the EXACT tangent there, also at the two ends.

**A tube that passes through itself.** A `sweep` of a region denotes the set of points that the
region covers on its way along the rail. An overlap is a part of that set, and it counts one time.
The realizer builds the skin between the sections, and then it looks for two triangles of the WALL
that cross:

- **No triangles cross.** The skin with its caps is the solid.
- **Two parts of the tube that are not neighbours on the rail cross:** a coil with a small pitch,
  or a knot. The result is the union of the parts. It is ONE solid, and its mesh is watertight. The
  review says so with `I-SWEEP-MERGE`, which is information: the author has nothing to silence.
- **Two neighbour steps cross:** the profile is wider than the turn radius of the rail. The inner
  wall goes past the centre of the turn, the skin is inside out there, and no boolean can read it.
  The realizer REFUSES the sweep, and names the profile and the tightest turn radius.

The test is the exact proper-crossing predicate of the kernel: an edge goes strictly through the
interior of the other triangle. So a tube that only touches itself is the first case. Each position
is rounded, so a touch can read as a crossing. A crossing that is not deeper than `2⁻²²` times the
largest coordinate of the wall, two steps of an f32, is therefore a touch. The operand gate of the
kernel has the same limit. The end caps are not in the test, because a cap lies in the plane of its
own ring only up to rounding.

The rule does not apply to an OPEN ribbon, which bounds no volume, or to an `Edges` rail, where the
sweep is a decorative edge TRACE and no operand. Coordinates decide the case, so it is a build-time
condition and no static refinement. Rationale: `DECISIONS.md`, "A `sweep` denotes the region that
its profile covers".

Semantic selectors (§10) — name a feature by meaning, parameter-robust (the
checker types/sorts them; whether the named feature exists is the backend's job,
as with `planar on …`):
```
planar on s normal:(v)        : Solid{Faces} → Surface{Planar,OneSided,Edges}   (flat face)
    † normal: picks the face whose outward normal aligns with v within tolerance.
      v matching NO face, or TWO (a between-faces bisector / near-tie), is a
      BUILD-TIME ambiguity error — never silent-nearest (that would be param-fragile).
      Not statically checkable (face geometry isn't in the type); realizer rejects ties.
      Of two parallel faces it is the OUTERMOST one along v, for a mount, a finish and `∂`.
      v is in the own frame of s: a turn inside s, or after a `bevel` that uses the
      selector, carries the face with it. `edges(s, direction:|normal:)` and
      `faces(s, normal:)` read v in the frame of the text that writes them, and a later
      transform carries the selection too.
    † A filter of `edges` takes an edge of the shape WHOLE or not at all: each point of the
      edge must pass. The round rim of a bore is one edge, so `direction:` does not take it,
      although the mesh holds short segments of it along v. Two pieces that meet with one
      tangent are one edge (the rim of a rounded slot). A seam between two facets of one
      smooth surface is no edge. The realizer reads the tangent from the exact normals of the
      two faces, never from an angle between facets.
    † A member of `faces(s)` is a face of the SHAPE. A curved face, such as the wall of a
      cylinder, is ONE face: its facets are samples of the mesh. The realizer reads that from
      the exact normals too. A hull of curved operands and a soft blend (`smoothmin`, a weld
      with a fillet) have no exact normals, so there each facet is a face. The band of a cut
      along one smooth rim is one face.
      The `normal:` of `faces` takes each flat face within an angle of v, and a curved face
      WHOLE when it looks along v somewhere, within that angle too. The angle is 15° where the
      faces are geometry and 33° in a `finish`. The nearest place must not be only the seam
      where the face goes on smoothly into another one, so a rounded edge is not taken with the
      flat face beside it. As geometry, a filter that takes no face is `E-ARG` at build time.
faces from X                  : X:Solid → Group(Surface{OneSided,Edges})        (provenance; curved ok)
    † X is a NAMED bound operand (slab ∖ notch → faces from notch), not an inline op.
      A face that `bevel` or `round` makes belongs to the operand whose edge it replaces.
      Between two operands it belongs to the FIRST one: `a` of `a ∪ b`, `a` of `a ∖ b`, the
      first item of a `weld`. A corner belongs to the first operand around its vertex.
faces s made:w · faces from X made:w : → Group(Surface{OneSided,Edges})   w ∈ {bevel, round}
    † only the faces that the op `w` made on the operand; it combines with `normal:`.
      Another word is `E-ARG`. A filter that matches no face is `W-FINISH-EMPTY`. The
      faces have no chart, so they take a `finish` and no mount. The seam of a
      `weld(fillet:)` has no such word: a remesh makes it, and it drops the operands.
cylindrical|conical|spherical on s axis:(v) : s:Solid → Surface{OneSided,Edges} (curved face; NON-Planar)
                                (no `on` ⇒ E-SORT; non-Solid host ⇒ E-SORT)

— predicate filters (named-arg, NOT a `where` clause — `where` is the constraint stmt kw):
edges  s direction:(v)|normal:(v) : → Group(Path{Framed})        (edge family)
faces  s normal:(v) · faces from X axis:(v) : → Group(Surface…)  (face family / narrowed provenance)

— named boundary edges of a constructed open Surface (field access; §10):
surf.{left_rail,right_rail,start_cap,end_cap}   (sweep)  : Surface → Path{Framed}
surf.{rail_a,rail_b,side_start,side_end}        (loft)   :   "      "
surf.{seam_start,seam_end,rim_0,rim_1}          (revolve):   "      "

— derived anchor (parameter-robust point/frame from a solid):
s @ center | s @ axis        : Solid → Frame    (the only allowed disambiguating point)
  Realized at eval by MEASURING the Geo IR: `@ center` = the middle of the box that `bounds(s)` gives
  (for a shape that `bounds` refuses, of limits that can be wider than the shape), `@ axis` =
  the generating axis (local +Z of a cyl/cone/prism/disc) pushed through the
  transform stack. So the pivot/axis CO-VARY with build params — a joint anchored on
  `rotor @ axis` keeps hinging through the rotor after a build param resizes/moves it,
  where a literal pivot would drift off. A revolve's `@ axis` is the screw axis (Z
  through origin) and its bounds are the profile's radial extent. (Booleans: union/smin
  = both operands' bounds, diff = the minuend.)

— sample ALONG a spine (a Framed Path, or a sweep Solid which carries `Spine`):
src @ t        : Path{Framed} | Solid{Spine} → Frame   (arc-length fraction t∈[0,1])
  `path @ t` / `tube @ t` is the oriented Frame at arc-length fraction t along the rail
  — origin = the sampled point, normal = the unit tangent there. `@ 0.5` is the midpoint
  (the honest centre of a bent tube; its bbox centre can fall off the geometry). A sweep
  Solid is sampled via its intrinsic rail; `@center` stays the bbox centroid for ALL sorts.

f(x, …) = x |> f(…)   for every head that a pipe takes: move, scale, rotx/y/z, rotate, align,
                      bevel, round, offset, shell, extrude, thicken, revolve,
                      weld, hull, loft, sweep (with its `along`), fill, bridge, section and every other head
                      with a subject. The operands of `f` stay: x |> weld(b) = weld(x, b)
an argument that the signature of f does not list ⇒ E-ARG, in the checker and in the build:
                      an unknown name, a surplus operand, an unknown clause, one value given twice.
                      `vocab.SIGNATURES` is the table; the same rule holds for a user `fn` and `shape`,
                      also for one of an import
a call that can only draw nothing, or put each copy in one place ⇒ E-ARG, in the checker and in
                      the build (`vocab.NEEDS`): `ring`, `radial`, `linear`, `map` and `chain` need
                      `count:`; `map`, `chain`, `place`, `mirror` and `scatter` need `of { … }`;
                      `scatter` needs `on`; `linear` needs `offset:`, `on` or `along`; its `gap:` needs
                      `on`; `elbow` needs `from:`, `via:` and `to:`
a radius, a height, a width, a thickness or an angle that is no number ⇒ E-SORT; a `revolve`
                      takes a Path or a Surface{Planar}, and a `sweep` a Path or a Surface
an argument of a user fn or shape that has no meaning for its param ⇒ E-SORT, in the checker.
                      The rule compares families: a number, a vector, a place, a shape, a material, a
                      texture, an easing curve, a text. So a `Group` for `s: Solid` is legal, and so is
                      a number for a `Texture` (a constant). A `Solid` for `n: Scalar` is not, and
                      one number for a `Vec`, `Vec2` or `Vec3` is not: write `(1, 1, 1)`. An argument of
                      the sort `Any` is not checked. A built-in slot that takes one number or a vector
                      (`scale`, `cube`, the `gap:` of `grid`) says so in its own rule.
                      One pair of numbers is refused, a `Count` for a distance: next rule
the body of a `fn` with a sort that does not fit its result ⇒ E-SORT, at the `fn`, also with no
                      call: `fn f(): Solid = 3`. `Solid`, `Surface`, `Path`, `Frame`, `FrameSet` and
                      `Group` are six sorts, as in a `let`. A number of one kind for a number of another
                      kind is a conversion that the author declares: `fn row(n: count): distance = n`
a word after `:` that is no sort ⇒ E-SORT, in a `let`, a `fn` and a binder. The case has no meaning:
                      `Solid` = `solid`. `vocab.SORT_NAMES` is the list
a constant for which a function has no value ⇒ E-CONSTR, in the checker: `sqrt(-1)`, `acos(2)`,
                      `asin(2)`, `x / 0`, `mod(x, 0)`. For a computed value the build of the part stops
a file with a value that is no number, or that a 32-bit float does not hold ⇒ the export stops and
                      writes no file, whatever expression made the value
a `Count` for a distance ⇒ E-SORT, in the checker. A distance is a param of the sort `distance` or
                      `length`, a size, a radius, a gap, a pitch, a depth or a place of a built-in
                      head, and a component of its vector. The column `distances` of
                      `vocab.SIGNATURES` is the list. On a face, `at:` of a layout is a fraction and
                      not a distance. The default of a param is an argument for this rule.
                      A plain number fits a distance, and it fits a `count:` too.
kind of `n op x`, n a `Count` (is the result a number of things?):
                      Count : `n + m`, `n - m`, `n * m` with a count m; `n + k`, `n - k` with a plain
                              integer k; `-n`; `min`, `max`, `mod`, `abs` of counts and plain
                              integers with a count; `floor(n)`, `ceil(n)`
                      plain : `x * n`, `n / x` with each number x, also `2 * n`; `n / m`; `n * 50%`;
                              `n * d` with a distance d; `n + 0.5`; `floor(n / 2)`
                      A plain integer is an integer literal, `+`, `-`, `*` of plain integers, `floor`
                      and `ceil` of a plain number, and a `let` with no sort that holds one: a name
                      for a value never changes its kind. `let w: distance = n` declares a conversion
bevel sel? r [segments:n] : Solid → Solid{Faces}  (chamfer; global needs Edges, OR a Path|Group sel)
                      n flat faces with sharp edges for each edge (default 1). They touch the
                      arc of `round(r)` at n + 1 points at equal angles. No setting changes n.
round/offset sel? r : Solid|Surface{Planar} → (row unchanged)  (selective via Path|Group)
                      sel ∈ Path | Group(Path) | radius-number; other sort ⇒ E-SORT
                      a Path|Group selector must carry Incident (a solid edge) ⇒ else E-CAP
                      cap:/ends: take enum literals (round/sphere/flat)
                      a Group(Path) cuts all its members in one pass. Ranges of one edge that
                      overlap or touch are one range. The solid must have each edge that sel names:
                      one that it does not have gets no cut, and the review gives `W-CUT-MISS`
                      `round` is an exact arc: `segments:` or `cuts:` on it ⇒ E-ARG
                      A width that takes a new edge of a face through a hole of that face makes no
                      correct face. The same holds for a width that takes a corner of a face through
                      another edge of that face. The kernel builds the largest width that fits, and the
                      review gives `W-CUT-NARROW`, with sel and without it.
                      A width at which an edge of a face vanishes is the limit of ALL cuts of the
                      call. The kernel builds a wider cut at that width. When this takes more than
                      2 % of the width, the review gives `W-CUT-NARROW` with the width that is
                      built and the place of that edge.
                      A face here is a face of the SHAPE: flat faces that a smooth edge joins (a turn of
                      at most 40°, and no cut on it) are one wall, and the cut moves the outline of the
                      whole wall. A step of a curve in the outline can vanish. That is no limit.
                      Without sel, the cut takes each edge that turns by more than 40°. A seam is a chain
                      of edges between the same two walls. When the cut takes a part of a seam, it takes
                      the whole of it, also where the seam is flatter than 40°. The 40° stay for every
                      other edge, and a seam that is flatter over its whole length gets no cut.
                      Where a wall has no room for the width, or the cut folds over itself, the kernel
                      builds the largest width that fits, and `W-CUT-NARROW` gives that width and the place.
                      A cut of a selection can end at an edge that stays sharp. The new outline of each
                      wall stops there on the line of that edge, and a flat face ends the cut.
                      A wall can go round the end of another face, with an angle near 360° (the top of a
                      low post beside a higher one). There a `round` with no selector fills the inside
                      edges first, with a ball of the radius, and then rounds the outside edges of that
                      result with the same ball. Where the ball of the fill leaves the face, it pivots over
                      the rim and still touches the wall. A crease that the fill runs into is filled too,
                      also where it is flatter than 40°. This holds for a flat face with each wall and each
                      crease at a right angle to it. A `bevel` has the same places: each of its bands is the
                      flat strip between the two lines where the ball would touch.
                      The same order holds at a corner of three flat faces where inside and outside edges
                      have a cut, and one face stands at a right angle to the edge between the two others:
                      the front of a step, and a tower on a plate. Each other corner where both kinds of
                      edges meet takes a smooth surface between the three arcs.
                      A `bevel` of one step has a flat face there.
                      Each other such point keeps the outline of each flat facet: a cut with a selector, a
                      face that leans. Then the message also says if a facet of a curve is the limit, and a
                      wider cut can fit. Where the plain cut folds a face there, the review gives
                      `W-CUT-WIDE`.
edge @ lo..hi : Path{Incident} → Path{Incident}   (a part of an edge of a solid, 0 ≤ lo < hi ≤ 1)
                      Fractions of the LENGTH of the path. Fraction 0 is the end that is first in
                      x, then in y, then in z. The order is taken in the frame of the text that
                      selects the edge: for `(∂ a) ∩ (∂ b)` on `s`, where `s` is, after each
                      transform inside `s`. A transform AFTER the bevel does not swap the ends.
                      `edge @ t` as a point is not built (a build error). It must use this
                      direction, so that `edge @ 0..t` starts at `edge @ 0`. A closed rim has no start: a range on it is a build error.
                      A `bevel` or a `round` of width w on it is complete from lo to hi. Past an end
                      inside the edge it has a plain stop: a facet w long goes up to the edge. When
                      the edge has less room than w past an end, w gets smaller. Between two ranges of one
                      edge, each end has half of the room. A part of a part composes: `(e @ a..b) @ c..d`
                      is `e @ (a + (b − a)·c)..(a + (b − a)·d)`.

Incident propagation (a face/edge ON a solid; the bevel/round selector requirement):
  planar/cylindrical/conical/spherical on s · faces s · faces from X  →  +Incident
  ∂(Solid) → Surface{Closed,Incident} ;  ∂(Surface{Incident}) → Path{…,Incident}
  edges(Solid | Surface{Incident}) → Group(Path{Framed,Incident})
                      The edges of the SHAPE. The line between two facets of one smooth surface is no
                      edge, so a cylinder has two edges, its rims. A solid that is smooth all round has
                      no edge ⇒ E-ARG at the build.
  (∂a ∩ ∂b) Incident iff both ;  @-subpath / subscript preserve it
  free geometry (disc/quad/catmull/circle, ∂ of a bare Surface, surface boundary roles) → NO Incident
```

The open-profile results of `sweep`/`loft`/`revolve` are `OneSided`, and that
holds — but `OneSided` requires a *chosen* front side, not just orientability, so
the choice must be deterministic (else two backends could pick opposite normals).
For a `Planar` surface the front normal is the plane + boundary winding (right-hand
rule). The non-planar ruled surfaces have no plane, so the front normal is fixed by
one rule: each is a parameterized sheet with a construction-defined ORDERED
parameter pair `(p₁, p₂)`, and `front = ∂p₁ × ∂p₂` (right-handed). Each parameter
direction is set by an already-oriented input — so the choice bottoms out, no
backend discretion:

    sweep   : p₁ = rail travel (Framed rail's direction) ; p₂ = profile param (open Path)
    loft a b: p₁ = shared profile param                  ; p₂ = ruling a→b (argument order)
    loft [a, b, c, …] : p₁ = shared profile param        ; p₂ = across the sections, in list order
    revolve : p₁ = sweep angle (right-hand about oriented axis, +Z default) ; p₂ = generatrix param

This is the same right-hand rule as the planar/winding case (one principle).

**Which points of two loft sections correspond.** `loft a b` is the ruled surface
`S(u, v) = (1 − v)·C_a(u) + v·C_b(u)`, and it depends on the shared profile parameter
`u`. One function decides that parameter, `bpy/loft.py` and its twin `loft.rs`. The
realizer and the chart both read it, so a point of the chart is a point of the surface
that the realizer samples.

*Open sections* (two open Paths). The rule reads the exact pieces of each section.

1. When the two sections have the same number of pieces, piece `j` of `a` goes with
   piece `j` of `b`, each by its own parameter. A joint goes to a joint, and a cubic
   stays a cubic. The lengths of the pieces have no influence.
2. Otherwise each section is split at the arc-length fractions of the joints of the
   other one. Two joints whose fractions differ by at most 1e-9 are one joint. The
   sections then have equal piece counts, and rule 1 applies.

The sheet has two profile edges and two side edges. It has no edge from the last point
of a section to its first point.

*Closed sections.* The two loops may differ in their start point and in their direction.
The realizer selects the alignment that gives the smallest sum of squared distances,
and it bridges loops of unequal sample counts. The chart of such a tube, or of the wall
of such a solid, exists only when sample `i` of `a` goes with sample `i` of `b`: equal
counts, and an alignment that changes nothing. In every other case the wall is
unCharted, and `on`, `@ (u, v)` and the edge roles are `E-CAP` at build.

*A section that is one point* fits an open and a closed section, and gives a fan. Two
such sections are `E-CAP`. A profile with no outline (a curved Surface, a group), and a
closed loop with fewer than 3 distinct points, are `E-CAP` at realize. A realizer never
puts another shape in the place of a loft that it cannot build.

The chart coordinate `u` of `@ (u, v)` is the arc-length fraction of the FIRST section,
measured on its samples. The matching point of the second section is the point with the
same own parameter in the same matched pieces. A quad whose corners `a₀ a₁ b₁ b₀` are
not coplanar is realized as two triangles, so there a chart point can stand off the mesh
by at most `|a₀ − a₁ + b₁ − b₀| / 4`.

**A loft through three or more sections.** Let `C_0 … C_{n−1}` be the sections of
`loft([…])`, `n ≥ 3`, and `t` the own parameter of one matched piece. Put
`x = v·(n − 1)`, `i = min(⌊x⌋, n − 2)` and `s = x − i`. Then

    S(t, v) = Σ_{k = −1..2} b_k(s) · C_{i+k}(t)        C_{−1} = C_0,  C_n = C_{n−1}

    b_{−1} = (−s + 2s² − s³)/2    b_0 = (2 − 5s² + 3s³)/2
    b_1    = (s + 4s² − 3s³)/2    b_2 = (−s² + s³)/2

These are the weights of `catmull`: at each fixed `t`, the points of the sections are
the control points of a `catmull`. The surface passes through each section, and it is
C¹ across it. With `ruled: true` it is `(1 − s)·C_i + s·C_{i+1}`: ONE surface or ONE
solid, with an edge at each section and no cap inside. The spacing in `v` is uniform,
so sections with very unequal distances can overshoot.

*Which points correspond.* Rules 1 and 2 above apply to all sections together. When all
sections have the same number of pieces, piece `j` goes with piece `j`. Otherwise the
evaluator splits every section at the arc-length fractions of the joints of all the
others. It does this ONCE, and it bakes the transform of each section into its pieces.
An `Arc` under a non-uniform scale stays exact here: its `u` and `v` are then neither
unit nor perpendicular. The IR node `LoftN` carries the matched pieces, and the
realizer, the chart and the shading normal read only them. `loft.matched` and
`loft::matched` are the one function.

*A section* is a `Path`, or a filled region with an exact outline: `disc`, `quad`,
`ngon`, `polygon`, `sector` or `fill` of a closed Path, under any transforms, with or
without `|> round(r)`. A `polygon` can be concave, have any number of vertices, and go in
either direction. The outline starts at angle 0 for a `disc`, at the left end of the bottom
edge for a `quad` and an `ngon` (§3.1), at the first point of a `polygon`. A region
with a hole and a boolean of regions are `E-CAP`.

A region with rounded corners has the outline of "Rounded corners of a flat region" below.
Here it starts at the middle of the arc at its first corner.

*Closed sections line up.* A start point and a direction are not a part of the shape of a
closed section, so the evaluator selects them. No section moves or turns in space, and no
realizer selects a start again.

1. The first section that has a corner is the anchor. It keeps its start and its
   direction. When every section is a whole circle or a whole ellipse, the first one is the
   anchor. The evaluator goes outward from the anchor and fits each section to its
   neighbour on the side of the anchor. It passes over a section that is one point.
2. A whole circle always moves (rule 5). Its start is no intent of the author, so
   `disc(r) |> rotz(a)` gives one loft for all `a`. A section with corners moves only when
   a pair is TURNED. The evaluator pairs the sections start to start, in their present
   directions, and compares two neighbours on the paired canonical samples. A pair is
   turned when another start (a joint of the matched sections, or a quarter of the loop) or
   the other direction gives a smaller sum of squared distances. So a small deliberate turn
   of a section with corners stays.
3. The *misfit* of `Q` against `P` is `∫₀¹ |P(σ) − Q(σ)|² dσ`. Here `σ` is the arc-length
   fraction of `P`, and the rules under "Which points correspond" pair the points. Each matched span takes one 5-point
   Gauss-Legendre sum.
4. A section with corners takes the start and the direction of least misfit. Its starts are
   its joints, or the middles of its corner arcs when it starts at one. Two misfits that
   differ by at most 1e-9 of their value are a tie. The present start wins a tie, then the
   author's direction, then the first start in the order of the author's points.
5. A whole circle `c + r(cos θ·u + sin θ·v)` can start at any angle, and the least misfit
   has a closed form. Let `A` and `B` be the first Fourier coefficients of `P`,
   `A = ∮ (P·u cos θ + P·v sin θ)` and `B = ∮ (P·v cos θ − P·u sin θ)`, with
   `θ = 2πσ`. The start is `δ = atan2(B, A)`. The direction with the larger `√(A² + B²)`
   wins, and the author's direction wins a tie. A start within 1e-9 of the best one stays.

So a square, a circle and a square make a duct with no twist. The misfit and `δ` read
exact curves and no sample count, and they are continuous in the parameters of the
sections. The selected start changes only at a tie, for example a square at half a step
from its neighbour, and at the limit of rule 2.

*A section that is one point* fits an open and a closed list, and gives a fan. When all
sections are points, the loft is `E-CAP`.

*The front* is `∂S/∂p₁ × ∂S/∂p₂` for a sheet and for a tube. The front of a solid is its
outside, whatever the order of the list.

*The chart.* `u` is the arc-length fraction of the first section that is not a point, on
its canonical samples. `v` is the `v` above, so section `i` is at `i / (n − 1)`. The point
and the normal are those of `S`, not of its mesh. The chart is non-metric. `@ center` of a
SOLID loft of three or more sections is its centroid.

*The canonical mesh* takes, on each matched piece, the largest canonical count of the
sections (§3.7.1), and 10 steps between two sections (1 when `ruled`). A quad starts at
the lower section and the lower sample, `[S(k, r), S(k+1, r), S(k+1, r+1), S(k, r+1)]`.
Its bounds are the bounds of the loft. A wall that passes through itself is the build
advisory `W-LOFT-CROSS`.

**Rounded corners of a flat region.** `round(r)` of a `Surface{Planar}` puts an arc of
radius `r`, tangent to both edges, at every corner between two straight edges, convex or
reflex. With the turn `φ` of the outline at the corner, the arc starts `r·tan(φ/2)` from the
corner. The outline is exact: lines and arcs. EVERY reader of the region takes this one
outline: its mesh, `extrude`, `thicken`, `sweep`, `revolve`, `loft`, `hull`, `offset`, a
boolean, the bounds, the chart, `∂` and the shading normal. `loft.section` and
`loft::section` are the one function.

- A joint with no turn gets no arc. So a `disc`, an `annulus` and a region that is already
  rounded are their own result. It takes no cut count.
- `round(0)` puts arcs of no length at the corners. The shape does not change, but a `loft`
  can pair it corner to corner with a rounded region.
- `round` of a `Group` of regions rounds each region.
- A transform before `round` moves the edges, and the arcs stay circular. A non-uniform
  `scale` after `round` makes them elliptic.
- A region less holes (`a ∖ b`, also with a `weld` or a group of holes) rounds each contour,
  when every hole is inside the outline and no contour touches another one, both before and
  after `round`. The evaluator accepts it only when a bound on the outlines proves this.
- `E-CAP`: two setbacks that need more than their edge; a corner where an arc or a curve
  meets another edge (a `sector`); any other boolean or `weld` of regions; an `offset`
  region; a face of a solid. These have no exact outline. No kernel keeps a sharp corner in
  its place. The checker reports a union, an intersection, a `sector` and a literal `quad`
  that is too small. The build reports the others.
- The chart has the axes of the region without `round`. Its box is that of the rounded
  outline, so `u = 1` of a rounded `ngon` is on an arc. A seat at a corner that is cut away is
  off the region (`W-LAYOUT`).
- The canonical mesh of the region gives an arc its part of the 48 steps of a whole circle,
  and at least 2. A loft keeps its own count (above).

**`fill` of a path.** The region that a closed path in one plane bounds. A path is CLOSED when its
last point is its first point, by 1e-9 of its size, and it is in one plane by 1e-6 of its size
(§3.6). The checker refuses a path that the text shows open: a `segment`, an `elbow`, an `arc` with
two number angles that do not make a turn, one edge of a solid, and a `polyline` or `catmull` whose first and last
points have different numbers. The build refuses every other open path, and a path that is not in
one plane. Both are `E-CAP`.

**A sheet op grows along the front.** `thicken(t)`, `extrude(t)` on a sheet, `offset(d)` of
a curved sheet and `shell(t)` of a sheet move the surface along its front normal `∂p₁ × ∂p₂`
by the signed value: a POSITIVE value grows to the front, a NEGATIVE value grows to the back.
A backend that winds a sheet against its front breaks this rule. The revolve realizers wind an
open lathe `θ̂ × ∂meridian`, whatever the sign of the sweep angle, because `p₁` is the
right-hand angle about +Z. A CLOSED surface of revolution winds OUTWARD instead (the front of a
closed solid is its outside). Ruled by Alex, 2026-10-21: inward is a negative value.

**`.front` and `.back` of a slab.** A slab is a sheet that `thicken`, `extrude` or `shell` gave
a thickness. `X.front` is the part of the boundary of `X` whose outward normal agrees with the
front normal of the SHEET at the nearest point of the sheet, and `X.back` is the part whose
normal is opposite. The limit is 60°, and the rim has no side. Every transform moves the sheet
and the slab together, so a turn or a move never changes a side, and a reflection carries each
side to its image. A `bevel`, an `offset` and a cut keep the sides of what is left. The world
axes have no part in this rule. A bare sheet is one face, and `.front` and `.back` both name it.

`OneSided` asserts orientation + this chosen side, NOT pointwise normal regularity:
the normal *vector* degenerates at isolated singular points (a `revolve` generatrix
meeting the axis, or `loft` profiles collapsing to a point) where `∂p₁ × ∂p₂ = 0`,
exactly as at a `cone` apex or `sphere` pole — the front *side* stays globally
determined and those measure-zero singularities don't break the facet. The one
construction that would be genuinely **non-orientable** is a `sweep` along a
*closed* rail whose frame twists by an odd multiple of π (a Möbius band). `twist:` can
write one, and the realizer refuses it (§3.3, the section of a `sweep`).

### 3.5 Combinators (capability-polymorphic)

`radial/grid/linear/place/connect/mirror` preserve the element row and return a
`Group{Uniform}` (for the array family) or `Group` (`mirror`). `ring` →
`FrameSet`. `place fs of {e}` → `Group(τ_e){Uniform}`. `connect ra rb with strut`
→ `Group(Solid){Uniform}`; an operand that is no `FrameSet` is `E-SORT`. Detail ops (`panelize`/`greeble`/`inset`) require a
`Surface{Planar}` host and return `Group(Solid)`; the host row is unchanged.

A list `of [a, b, …]` gives copy *i* the element `i mod len`. The elements are all shapes or
all plain geometry: a list with both is `E-SORT`, because each member of a shape is a part with a
name and a plain copy has none.

`chain count:n of {e}` (or `of {i -> e(…i…)}`) → `Group(τ_e){Uniform[,Rigged]}` —
the **sequential accumulating fold**, the cross-copy sibling of the parallel
stampers. Where `place`/`ring`/`linear` lay INDEPENDENT copies (each rides the
world), `chain` lays copy *i* tip-to-tail on copy *i−1*'s measured outlet (a
left-fold over the count, NOT a fixed offset) AND auto-wires copy *i*'s root joint
to RIDE copy *i−1*'s leaf — the cross-copy `on`-link the array family omits. The
straight stack is the bind pose; the curl is the rig (the compounded `on`-chain).
The segment's own root DOF IS the mate link (no synthesized joint), so the
coupled-DOF demand is exactly `place`'s (an uncoupled per-copy DOF is inert,
I-INERT). v1 stacks along +Z by each copy's measured extent (`gap:` adds pitch);
curved bind poses and imported segments are deferred.

**Functorial map over `Group{Uniform}`.** A per-element shape op `f` distributes
over a uniform group — every element is the same `T`, so `f` types on all of them:
```
Γ ⊢ g : Group{Uniform}(T)    f ∈ {bevel,round,offset,extrude,thicken,shell,revolve,double_sided}
──────────────────────────────────────────────────────────────────────────────────────
Γ ⊢ f(g) : Group{Uniform}(f(T))                 (re-type f on the element, re-wrap)
```
Transforms (`move/rot*/scale`) are *container* ops, not in this set — they act on
the whole assembly (`ring |> rotz θ` turns the ring, not each element in place) and
pass a `Group` through unchanged. Booleans are binary/aggregating — also excluded
(use `weld`/`hull`/explicit combine). A **heterogeneous** `Group` (element type unknown /
`Any`) does NOT auto-distribute — `f` may not type on every member ⇒ E-SORT; map
it explicitly or apply `f` before grouping.

### 3.6 Coercions (explicit representation swap)

```
mesh  : Solid          → Solid{Faces,Edges}     E-UNBUILT
hull  : Group | value… → Solid{Faces,Edges}   (one or more operands)
                       | Surface{Planar,OneSided,Edges}   (the text shows one plane, or `flat: true`)
```

**`field(s)` is retired** (`E-NAME`, 2026-12-29). It added a facet `Field`, "this solid has a distance", that
`smoothmin` and a rounded `weld` asked for. Each solid has a distance, so the facet is gone too.

**`hull`.** `hull(x)` is the convex hull of the set of all points of `x`. `hull(a, b, …)` is
`hull([a, b, …])`, `a |> hull(b)` is `hull(a, b)`, and an operand can be a list. `hull()` is
`E-ARG`.

- *The operand* is one value, a list or a `Group`, nested to any depth. An item is a `Solid`,
  a `Surface`, a `Path` or a point: a vector, `point(…)`, or a 2-vector in the plane z = 0.
  Every other value has no points: a number, a `Frame` and a `FrameSet` are `E-SORT`. A
  `halfspace` with no bound and a place on a solid (`planar(…) on s`, `faces(s)`) are `E-CAP`.
- *A curved item* gives the points of its canonical mesh, and a path its canonical samples.
  So `hull([disc(r), disc(r) |> move((0, 0, h))])` is `cyl(r, h)`, moved up by `h/2`, and a
  convex solid is its own hull.
- *The LEVEL* of an expression is a number `c`: the text shows that the value lies in the plane
  `z = c`. A flat primitive, `circle` and `rect` have the level 0. A point has the level `z`,
  and a list, a `Group`, a `weld`, a boolean, a path through points and a `hull` have the level
  that all their items share. `move((x, y, z))` adds `z`. `rotz`, `round`, `bevel`, `offset`,
  `double_sided` (of a Surface; another sort is `E-SORT`) and `fill` keep the level, and `scale` multiplies it. `radial`, `grid`, `map`,
  `mirror(axis: x | y)` and a `linear` with no z step keep the level of their body. A `let`, a
  block and a `fn` of the file are read through. Each z must be a number that the text states,
  or arithmetic on such numbers. A `param`, a DOF and a binder are not such numbers. Every
  other expression has no level.
- *The sort.* The hull of an operand with a level is a `Surface{Planar}`: the convex region,
  with the front of a `disc` at that place. Every other hull is a `Solid`. So a parameter never
  changes the sort. The checker decides this from the text.
- *`flat:`* states the sort, and the level is then not read. `hull(…, flat: true)` is a
  `Surface{Planar}` in any plane, and `hull(…, flat: false)` is a `Solid`. The value is the word
  `true` or `false`. Another value and another named argument are `E-ARG`.
- *The front* of a flat hull has a positive z in the frame of the `hull` expression. When the
  plane holds the z axis, the front has a positive y. When it holds the y axis too, the front
  has a positive x.
- *At build* the points are a line when none is farther than 1e-6 of the size of the set from
  it, and flat by the same measure. Points on one line, or fewer than three points, are an
  error. A flat set that has the sort `Solid` is an error too. No kernel makes a mesh with no
  volume in its place. With `flat: true`, points that are not in one plane are an error, and so
  are a solid and a `section`, whose points only the mesh knows.
- *The result.* A `Solid` is closed, its facets are planar and its corners are points of the
  operand. It does not depend on the order of the items. A flat hull has no exact outline, so
  its `round`, and a `loft` through three or more sections with it, are `E-CAP`.

Group aggregators (reduce a Group to one value — the fold side of §3.5):
```
weld g            : Group(Solid)          → Solid{Faces,Edges}   (∪-fold)
                  | Group(Surface{Planar}) → Surface{Planar,OneSided,Edges}            (planar ∪-fold)
weld g            : Group(Solid)          → Solid          (∪-fold; exact union of the group)
weld g fillet:r   : Group(Solid)   → Solid    (fillet:r rounds seams via a
                    rolling-ball morphological closing — a true radius; each solid has a distance, so none is refused.
                    `k:` is E-ARG here. It is the smoothness of `smoothmin`, which is not a radius.)
bounds g          : Group | shape         → Solid{Faces,Edges}   (the exact axis-aligned box, below)
g @ center        : Group → Frame         (centroid pose — an animation pivot / anchor; also Solid @ center/axis)
```

**`bounds s`** denotes the least box `[lo, hi]` with sides along the axes of the expression that holds `⟦s⟧`. With the
support function `h(s, d) = sup { d·x : x ∈ ⟦s⟧ }`, `hi_i = h(s, e_i)` and `lo_i = −h(s, −e_i)`. The value is the node `box` with these
corners, so its faces, edges and places are those of each other box. A kernel proves each of the six numbers from the exact
curves, and never reads a mesh. Where it has no proof, `bounds` is an error that names the side. It never gives an
estimate. Both kernels refuse the same shapes (`extent.rs`, `extent.py`). `bounds ∅ = ∅`. A shape with no thickness along
an axis is an error, because a box is a Solid. The shape is the value of the expression, as for `@ center`: an
instance is as its shape builds it, before a joint moves it, and an `attach` that comes later does not move the box.

### 3.7 Evaluation `@`

```
Γ ⊢ p : Path{…,Framed}        Γ ⊢ p : Surface{…}
─────────────────────         ──────────────────
p @ t : Frame                 surf @ (u,v) : Frame      (oriented source → Frame)
p @ lo..hi : Path             surf @ (a..b, c..d) : Surface   (range → same-sort sub-piece)
```
On a non-`Framed`/non-oriented source `@ coord` yields `Point`.

### 3.7.1 Exact curve arithmetic (arc length, `@ t`, extremes)

A `Path` value MEANS its exact PIECES, not a sampled polyline (DECISIONS.md,
"The language denotes the EXACT curve — sampling is a realizer act"). Every
denotation that reads a length, an arc-length fraction, or an extent of a path
reads it from the pieces by the rules below. This section is normative to the
ARITHMETIC ORDER: two front ends must agree bit-for-bit, so the order of
operations is part of the law, not an implementation choice.
Implementations: `aitna/bpy/curve.py`, `rust/aitna-core/src/curve.rs`.

**The four kinds and their parameters.** Each piece takes its own natural
parameter `t ∈ [0, 1]`.

| kind | `p(t)` | `p′(t)` |
|---|---|---|
| `Line` | `a + (b − a)·t` | `b − a` |
| `Arc` | `c + radius·(cos θ·û + sin θ·v̂)`, `θ = a0 + (a1 − a0)·t` | `radius·(a1 − a0)·(−sin θ·û + cos θ·v̂)` |
| `QuadBez` | `(1−t)²·p0 + 2(1−t)t·p1 + t²·p2` | `2·(A + B·t)`, `A = p1 − p0`, `B = p2 − 2·p1 + p0` |
| `Cubic` | `c0 + c1·t + c2·t² + c3·t³` (power basis) | `c1 + 2·c2·t + 3·c3·t²` |

Every constructor mints `û = +X`, `v̂ = +Y`. An `Arc` is a CIRCLE when `|û·û − 1|`,
`|v̂·v̂ − 1|` and `|û·v̂|` are at most `1e-8`. Any other `Arc` is an ELLIPSE, which an uneven
scale of a circle gives. The formulas of the table hold for both.
`Line`, `QuadBez` and `Cubic` PIN their endpoints: at `t = 0.0` and `t = 1.0`
they return the stored point (`a`/`b`, `p0`/`p2`, `c0`/`end`), not the rounding
of their own polynomial there. `Arc` evaluates its formula at every `t`.

**Norms.** `|v|` is `math.hypot(v₀, v₁, v₂)` — CPython's correctly-rounded
`vector_norm`, mirrored by `vecnorm::vector_norm`. The one exception is the
TANGENT normalization, which keeps `pathmath.sample_polyline`'s older spelling
`sqrt(sum(cᵢ²))` with a zero norm falling back to `1.0`; the two differ in the
last ULP and this site is already pinned.

**Arc length of one piece.** `L(pc) ≜ F(pc, 1.0)`, where `F` is the partial
length below — defined this way so the whole and the partial cannot disagree at
the upper end.

- `Line`: `F = math.dist(a, b) · t`.
- `Arc`, a circle: `F = radius · |a1 − a0| · t` (the speed is constant).
- `Arc`, an ellipse: the quadrature of `Cubic` below with `K = 48`. The worst relative error
  of a full turn is below 1e-12 up to an aspect of 4, 2.4e-10 at 10 and 1.1e-7 at 30.
- `QuadBez`: the closed form. With `a = B·B`, `b = A·B`, `S(τ) = |A + B·τ|` and
  `Δ = |A × B|²`:

  ```
  F(T) = [ (a·τ + b)·S(τ)/a + (Δ/(a·√a))·asinh((a·τ + b)/√Δ) ]  from τ = 0 to T
  ```

  evaluated as `hi − lo` with `hi` the `τ = T` bracket and `lo` the `τ = 0` one,
  and `√Δ` computed as `|A × B|` (never as `sqrt(a·c − b²)`, which cancels).
  Two degeneracies take EXACT componentwise-zero predicates, never an epsilon:

  - `B = (0,0,0)` — the controls are equally spaced on a line, the speed `2·|A|`
    is constant: `F(T) = 2·|A|·T`.
  - `A × B = (0,0,0)` with `B ≠ 0` — the controls are collinear, the curve lies
    ON a line, and `S(τ) = √a·|τ − τ*|` with `τ* = −b/a`. Writing
    `s₀ = √a·|0 − τ*|` and `s₁ = √a·|T − τ*|`: `F(T) = (s₀² + s₁²)/√a` when
    `0 < τ* < T` (a cusp inside the interval, where the two halves add), and
    `F(T) = (s₀ + s₁)·T` otherwise, which is `|s₁² − s₀²|/√a`.

- `Cubic`, and an `Arc` that is an ellipse: no closed form. COMPOSITE GAUSS-LEGENDRE, 5
  nodes per panel over `K` equal panels of `[0, T]`, with `K = 24` for a `Cubic` and `K = 48`
  for an ellipse, and a panel is split where its value is not good enough (below).
  Panel `j ∈ [0, K)` has half-width `h = T/(2·K)` and centre
  `m_j = T·(2j+1)/(2·K)`; the term at node `ξ_i` with weight `w_i` is
  `h · w_i · |p′(m_j + h·ξ_i)|`. The terms are summed in the order of the curve
  by a compensated sum (`sum()` in Python 3.12+, `aitna_measure::norm::sum` in Rust).

  The error is below `1e-12` of the length. Let `Q` be the sum of the `5·K` terms. The two
  halves of a panel have the half-width `h/2` and the centres `m − h/2` and `m + h/2`. When
  the sum of the 10 terms of the halves differs from the sum of the 5 terms of the panel by
  more than `1e-12 · Q / K`, the two halves take the place of the panel, and each one gets the
  same test. A panel is halved 40 times at most. Else the panel keeps its own 5 terms, so a
  smooth curve has the value of the plain rule bit for bit. A turn where the speed is 0 or
  almost 0 needs about 20 halvings.

  The 5-node rule on `[−1, 1]` is DERIVED, never transcribed — every constant is
  a closed form over integer literals and `sqrt`, and IEEE-754 `sqrt` is
  correctly rounded, so both front ends compute bit-identical values:

  ```
  inner  = sqrt(5 − 2·sqrt(10/7)) / 3      w_inner = (322 + 13·sqrt(70)) / 900
  outer  = sqrt(5 + 2·sqrt(10/7)) / 3      w_outer = (322 − 13·sqrt(70)) / 900
                                            w_mid   = 128 / 225
  nodes   = (−outer, −inner, 0, +inner, +outer)
  weights = (w_outer, w_inner, w_mid, w_inner, w_outer)
  ```

  The plain rule alone is not enough. Over the 107 distinct cubic pieces of the corpus of
  2026-08 its worst RELATIVE error was 3.5e-12, but it is 2.2e-6 at a turn of a `catmull` with
  almost no speed, and 1.1e-7 on an ellipse with an aspect of 30 (against `mpmath`, 30 digits).

**Arc-length inversion inside one piece.** Given `s ∈ [0, L]`, the parameter `t`
with `F(pc, t) = s`. A `Line` and a circle travel at constant speed, so `t = s/L`
exactly. An ellipse, a `QuadBez` and a `Cubic` use SAFEGUARDED NEWTON:

```
lo, hi ← 0.0, 1.0 ;  t ← s/L
repeat NEWTON_STEPS = 8 times:
    f  ← F(pc, t) − s
    if f > 0 then hi ← t else lo ← t
    d  ← |p′(t)|
    stop if d ≤ 1e-6·L and |f| ≤ 1e-15·L
    nt ← t − f/d          if d > 0, else (lo + hi)/2
    if not (lo ≤ nt ≤ hi) then nt ← (lo + hi)/2
    t  ← nt
```

The one early exit is for a point where the curve turns back. The speed is zero there, and
a step from a residual that is only rounding goes far away.

The bracket test is NON-STRICT and that is load-bearing. Once Newton converges
`f` is exactly 0, so the next candidate EQUALS the current `t`, which the bracket
update has just made an endpoint; a strict test rejects it and bisects away from
the answer, and the remaining fixed-count steps wander. Non-strict makes the
converged point a fixed point of the iteration, so running out the step count
costs nothing. A NaN candidate still fails the test and bisects. Measured over
the same 107 cubics: the residual reaches the quadrature floor by 6 steps and
does not move after it.

**`length(P)`.** The arc length of the path `P`, a `Distance`: the sum of the lengths of its
pieces in the read frame, as in "`@ t` over a whole piece list" below. It is an INEXACT number
(§7), also when the exact value is a whole number. It reads no mesh, so no quality and no
resolution changes it. A closed path gives the whole way round.

- The rim of a flat shape is a path: `length(∂ quad(2, 1)) = 6`. The rim of an `annulus` is
  two circles ⇒ E-SORT.
- An edge of a solid is a path (§10). Its length is defined where the form of the solid gives it
  with no mesh: `∂ F` and `(∂ F) ∩ (∂ G)` for two flat faces of a `cube` or a `box`, and `∂ F`
  for an end of a `cyl` or a `cone`, each one also after a transform. A part of an edge,
  `edge @ a..b`, has `|b − a|` of the whole. Each other edge ⇒ E-CAP. Two faces that do not
  meet ⇒ E-CAP.
- A part of a path is a path: `length(P @ a..b)` is `b − a` of `length(P)`, to the last bits.
- A `Group` of paths (`edges(s)`), a list, a `Surface`, a `Solid`, an `Axis` or a number ⇒ E-SORT.

Implementations: `chart.path_or_edge_length`, `edges::path_or_edge_length`, over the crate
`aitna-measure`, which knows no part and no IR.

**The carried transform.** Pieces are LOCAL to the value; the transform above
them stays an `Xf` wrapper, and the reader composes it
(`_geo_path_pieces` / `geo_path_pieces` return `(pieces, mat)`). One rule
governs the composition: **arc length is a similarity invariant up to the scale
factor.** A similarity multiplies every length by exactly `s` and leaves every
arc-length FRACTION unchanged, so `@ t` inverts in the piece's own frame and only
the resulting point and tangent go through the matrix. `s = |M·x̂|`, the same
spelling `Chart.transformed` uses, so an extent read here and an extent scaled
there compose consistently. A reflection IS a similarity — `mirror` keeps an arc
an arc.

`mat` is a similarity when its three linear COLUMNS are equal in norm and
pairwise orthogonal to a relative tolerance of `1e-9`. This is a classification
of a float matrix, so it cannot be tolerance-free; the constant is normative.

**Any other matrix** — a non-uniform scale, a shear — changes the arc-length fractions. The
reader then bakes the matrix into the pieces ("Baking a transform" below) and reads the
result with the identity and `s = 1`. So `@ t` on `circle(r) |> scale((1, k, 1))` is a point
of the ellipse.

**When the exact read is REFUSED.** One case: the value carries no pieces (today only the
`sweep … along <rim>` rail bake, `evaluator.py::_call_sweep`, which bakes world points). The
consumer then reads the sampled polyline. A refusal is never a diagnostic.

**`@ t` over a whole piece list.** Structurally `pathmath.sample_polyline` with
pieces where it had segments. Per-piece lengths in the READ frame; the total is
their sum in piece order. The path is CLOSED when the first piece's start and the
last piece's end are within `1e-9` — the same predicate `sample_polyline` uses,
and taken on the TRANSFORMED (read-frame) endpoints as it is there, because
`1e-9` is an absolute distance and a scaled path must not pick a different
branch than the sampled path it replaces. A
closed path WRAPS `t` (`t mod 1`), an open one CLAMPS it to `[0, 1]`. The walk
takes the FIRST piece whose accumulated length reaches `t·total`, inverts the
remaining local length inside it, and returns
`(mat·p(t), unit(M·p′(t)))` — the tangent by the TRUE VECTOR law (§3.2.1), since
a path tangent is a displacement direction. Where `p′(t)` is zero the curve turns back, as
`catmull([a, b, a])` does at `b`. The tangent there is `unit(M·p″(t))`, the way that the
curve leaves, and `−p″(1)` at `t = 1`, the way that it arrives. When `p″` is zero too, it is
`(0, 0, 1)`, matching `sample_polyline`.

**A part of a path.** `p @ lo..hi`, for `0 ≤ lo < hi ≤ 1`, is a Path of its own: the curve
between two arc-length fractions. It has pieces, so each reader of a path reads it exactly. With
the per-piece lengths `Lᵢ`, their sum `T` and the running sum `acc` of the whole-path read:

```
a ← lo·T ;  b ← hi·T
for each piece i, with end = acc + Lᵢ:
    skip it if min(b, end) − max(a, acc) ≤ 1e-12·T
    u₀ ← 0 if a ≤ acc, else the inversion at a − acc
    u₁ ← 1 if hi = 1 or b ≥ end, else the inversion at b − acc
    the part of the piece from u₀ to u₁, as a piece of the same kind
```

The carried matrix then goes into the pieces. `p @ 0..1` is `p`. A part of a `segment` is a
`segment`. Parts compose: `(p @ a..b) @ t = p @ (a + (b − a)·t)`. Any other range is a build
error, and so is a part of a swept tube: cut its rail. Implementations: `curve.sub_pieces` and
`curve::sub_pieces`.

**The outline of a region.** `∂ r` of a flat region with one exact outline is a closed Path: its
rim, in the frame of `r`. A region with a hole and a boolean of regions are `E-CAP`.

A wire reader that poses a `travel` joint takes this read too, on `path_pieces` with the
identity for `mat` (§5). Implementations: `curve.PathRead`, `curve::PathRead`, and
`pose.mjs::railAt`.

**Canonical sampling.** A piece list denotes a curve, not a polyline. A backend
that needs ONE agreed polyline — a diff tool, a mesh, a manifest for a reader with no
curves — takes the CANONICAL sampling defined here. It is a published
consistency target, not a resolution: a realizer tessellates at whatever
resolution it chooses, and the canonical polyline stays what every reader agrees
the curve reduces to. It is never the source of a pose (DECISIONS, "Motion follows the
exact curve"). Implementations: `curve.sample_pieces` / `curve::sample_pieces`.

The count is a pure function of the piece, so a reader with no source reproduces
it:

| kind | count `n` |
|---|---|
| `Line` | 1 |
| `Arc`, `\|a1 − a0\| = 2π` exactly | 48 — a `circle` or a `disc` rim |
| `Arc`, otherwise | 24 — an `arc` or a `sector` rim (`pathmath.ARC_STEPS`) |
| `QuadBez` | 8 — `elbow`'s fillet |
| `Cubic` | 10 — one `catmull` span |

The full-turn test is EXACT equality against `2·π`, not a tolerance: every
full-turn minting site writes that literal. `Arc` needs the test because a
`circle` and an `arc` mint the SAME kind, and the angular span is the only thing
a source-free reader can key on.

Each piece samples INCLUSIVELY at `t = i/n` for `i` in `0..n`, and every piece
after the first DROPS its first sample — the junction belongs to the piece that
ends there. The per-sample arithmetic is `sample_piece` above, and it is
normative down to the order: `Arc` forms its angle as
`a0 + (a1 − a0) * i / n`, the multiply BEFORE the divide, which is not bit-equal
to `a0 + (a1 − a0) * (i/n)` in general.

These counts are today's minting constants. MEASURED 2026-08-02 over the corpus
(434 spine reads, 25 travel rails): the canonical polyline is bit-equal to the
constructor's own `pts` in every case, and bit-equal to the polyline wire 2.2
carried in `JointNode.path`.

**The control points of a `catmull`.** The span from `P_i` to `P_{i+1}` is one `Cubic`
over the four points `P_{i−1}, P_i, P_{i+1}, P_{i+2}`. Its tangent at `P_i` is
`(P_{i+1} − P_{i−1})/2`. The list gives all four, except at its two ends:

- An OPEN list doubles the end point: `P_{−1} = P_0` and `P_{n+1} = P_n`.
- A list is CLOSED when `|P_n − P_0| ≤ 1e-9 · max |P_i − P_0|` and `n ≥ 3`. It takes the
  neighbours across the seam: `P_{−1} = P_{n−1}` and `P_{n+1} = P_1`.

So a closed `catmull` is C¹ at every point, and **the curve does not depend on the point
of the loop where the list starts**: each span reads only its own four points. An author
who wants a corner writes a `polyline`. A `[a, b, a]` list has two different points, so it
is not a loop. The sections of a `loft([…])` stay an open list, because that body has two
end caps (§3.4). Implementations: `pathmath._catmull_net`, `pathmath::catmull_ends`.

**The frame of a direction.** One function gives the X and the Y of a frame whose Z is the unit direction `t = (a, b, c)`:

| `t` | X | Y |
|---|---|---|
| steep and up, `c ≥ 0.9` | `(1 − a²/(1+c), −ab/(1+c), −a)` | `(−ab/(1+c), 1 − b²/(1+c), −b)` |
| steep and down, `c ≤ −0.9` | `(1 − a²/(1−c), −ab/(1−c), a)` | `(ab/(1−c), −(1 − b²/(1−c)), −b)` |
| flatter | `ẑ × t / |ẑ × t|`, which is level | `t × X`, which points up |

The steep form is the shortest rotation that takes the vertical to `t`. So on a steep rail a section
stands as the author drew it from above, and it tilts with the rail. On a flatter rail its Y points
up. At `t = +ẑ` the frame is the identity, so `sweep(p) along` a straight rail from the origin
straight up is `extrude(p, h)`. The limit 0.9 is 25.8° from the vertical. No frame that depends on
`t` alone is continuous on the whole sphere, so a limit must exist somewhere.

**With `up: u` the function is not read.** Then at EACH point of the rail, with its tangent `t`, `X = u × t / |u × t|` and
`Y = t × X`. So Y is the part of `u` across the rail, and nothing is carried along. This is the frame of
`frame(normal: t, up: u)`. A rail that has the direction `±u` at a point, or passes through it between two
points, has no answer there: `E-ARG`, with the place as a share of the length and a direction that
works. A sweep along an edge set takes no `up:`.

A place of the source with no `up:` that reads both parts of the table makes frames that jump. The review reports it
as `W-FRAME-JUMP` (`review/jump.rs`), for a `sweep`, a `bend`, a frame and a row of copies. It also reports a rail that comes so close to its `up:` that the section turns by
30° or more in one step.

Four consumers read this function: the first section of a `sweep`, the first frame of a path for
`path @ s`, a row `linear(…) along path` (by its ribbon, §3.8), and a `frame(normal: n)` with no `up:`. Implementations: `aitna/frame_law.py::axes`,
`frame_law.rs::axes`.

**The frames along a rail.** A rail reads the function ONE time, at its exact start direction. The points of a curved rail
do not hold that direction, so a `Sweep` on the wire carries it as `start`, and the direction at the other
end as `end`. The first and the last section are normal to these exact directions, so an end face is square to the
curve, and a guest on the `cap` lies flat on it. Each next frame
is the last one after the smallest turn that brings its tangent to the next tangent. At a corner (§3.6,
"A corner of the rail") the frame turns from the direction before it to the direction after it. So a rail that
crosses the limit after its start has no step there. On a
CLOSED rail the tangent at the seam reads both neighbours, and the turn that is left after
one round is spread along the rail by arc length. So the last frame is the first one.
**`path @ s`, a row of copies along the path, and a mount on the wall read the same frames as the wall**:
a copy at `rail @ s` stands as the section of a `sweep` along the rail stands there. Implementations:
`rail_frames` and `frame_at` of the same two modules.

**Baking a transform into the pieces.** A curve reaches the WIRE in world space
(`JointNode.path_pieces`), so the carried transform is applied to the pieces at
emission rather than at read time. Every kind is closed under every affine map: a
`Line`, `QuadBez` or `Cubic` is a polynomial and rides on its coefficients. Under a
SIMILARITY an `Arc` keeps its orthonormal `(û, v̂)`, because a similarity scales both by the
same `s`, and the scale moves into `radius`. Under any other map it is an ELLIPSE: `û` and
`v̂` take the matrix, and `radius` stays. Directions transform by the TRUE VECTOR
law taken as tip minus origin, matching the point-by-point spelling the sampled
polyline used, so a baked piece samples to the same bits.

A rail with no pieces goes to the wire as its polyline, one `Line` per span.

**Extremes of a linear functional.** Every EXTENT this reads is the range of some
`f(p) = n·p` over the curve: a revolve meridian's radius takes `n` = the
profile half-plane's radial direction, its height takes `n = ẑ`. The functional
pulls back through the carried transform by the TRANSPOSE of the linear part
(`n·(M·p + τ) = (Mᵀ·n)·p + n·τ`) — not by the covector law, which carries the
inverse and the `1/det`. In the piece's own frame `f ∘ p` is then a trigonometric
polynomial (`Arc`) or a polynomial of degree ≤ 3, so its stationary points are
closed-form roots and the range is exact:

- `Line`: the two endpoints.
- `Arc`: `f(θ) = n·c + radius·((n·û)·cos θ + (n·v̂)·sin θ)`, stationary at
  `θ = φ` and `θ = φ + π` with `φ = atan2(radius·(n·v̂), radius·(n·û))`; take
  those that map into `(0, 1)`, plus the endpoints.
- `QuadBez`: `f′` is linear, one root.
- `Cubic`: `f′` is quadratic, up to two roots, taken through the
  cancellation-stable pair `q = −½(b + sign(b)·√disc)`, roots `q/a` and `c/q`.

### 3.8 Surface placement (`@` charts, `on`-mounting, `gap`/`spread` regimes)

A `Surface` is a **2-parameter placement domain** — the codimension-1 sibling of the
`Path` (`@ t`) and the `Solid` `@`-anchors. For placement it carries a **chart**
`χ_S : [0,1]² → Frame` and an **extent** `ext_S = (E_u, E_v)` (the arc-lengths the
unit u,v axes span). `(½,½)` is the face centre; `+Z` of every chart frame is the
outward normal `n̂` (the convention `place`/`travel` already use), `(t̂_u, t̂_v)` its
in-surface tangent basis. The basis is **fixed by the construction's own local frame, not
by a world bbox** — so it has no backend discretion and co-varies with the transform stack
exactly like `@ axis`/`@ center` (a `rotz` on the host re-aims the chart predictably).

**The chart, in general (construction-derived, never a world bbox).** A `Surface` is
`Charted` — mountable — when it is a **single bounded patch** whose `(u,v)` is fixed by the
surface's own construction, so two backends agree. There are **two chart sources** (the
`n̂` of both is §3.4's single right-hand rule, already unified — line 240):

- **Ruled surfaces** (`sweep`/`loft`/`revolve` open-profile) carry §3.4's ordered pair
  `(p₁, p₂)` directly: `u` along the first generator (arc-length-fractional), `v` along the
  ruling/profile, `n̂ = ∂p₁ × ∂p₂`. Revolved shell = (angle, meridian). Reused, not re-invented.
- **One order for each body with a profile and a length** (RULED 2027-01-01): `u` goes ROUND or ACROSS the
  profile, and `v` goes ALONG the body. It holds for a cylinder, a cone, a tube, a torus, a loft and a ribbon.
  `n̂` is the outside of a tube, and on a ribbon the front of §3.4, `∂rail × ∂profile`. The wall of a tube has an
  orthogonal basis: `t̂_v` is the direction along the body less its part along `n̂`, and `t̂_u = t̂_v × n̂`. On a
  ribbon the same rule puts `t̂_u`, the X of a copy, against the direction of the profile. The place still goes with it: a
  larger `u` is farther along the profile.
- **The place on a ribbon** is `χ(u, v) = P(v) + x·X(v) + y·Y(v)`, where `(x, y)` is the point of the profile at `u` of its
  length, `P(v)` the point of the rail at `v` of its length, and `(X, Y)` the frame that the `sweep` gives the section there.
  On a smooth rail the frame between two samples is that of the exact surface. A straight run that ends at a corner goes
  from ring to ring by straight lines, and so does `χ`. So a mount is on the surface also where the profile is beside the
  rail, upright or curved. A profile that is drawn backwards has its front on the other side. The `sweep` drops the z of an
  open profile, so its length is that of its `(x, y)`. Where that is 0, the ribbon has no normal, and a seat on it is an
  `E-CAP`.
- **Planar surfaces** (flat primitives, `planar on solid`, planar CSG) take `n̂` from the
  plane + boundary winding and pin `u` from the **same winding**: `t̂_u` = the first
  boundary-edge tangent (`quad`/`ngon`/`polygon`/`fill` — the winding *is* the ordered
  pair), `t̂_v = n̂ × t̂_u`. A **boundary-less** primitive (`disc`/ellipse — rotationally
  symmetric, no first edge) falls back to the **construction-local +X** (the same local
  frame the whole language uses; a `rotz` re-aims it — never a global axis or bbox).
- **The place of `planar(normal: N) on s`** is the side `N` of the bounds of `s`, in the frame
  of `s`. A part of `s` that is turned gives the bounds of its own points: along an axis `e`,
  `max over p of (M p)·e`, with `M` the matrix of the part, and not the bounds of its turned
  box. The bounds of `a ∩ b` are what the two bounds share, and those of `a ∖ b` are those of
  `a`, so a boolean that removes the farthest point leaves an upper limit.

`Charted` is a **derived structural predicate** (the table below), not a stored facet — like
"has a `Faces` facet," it is read off the construct. `(½,½)` is the chart's **bbox-center**,
`+Z` the normal. Two further properties decide the spacing regime:

- **Metric-rectangular** (⇒ `gap:` legal) — the developed pattern is a constant-extent
  rectangle, so a uv-grid has exact arc-length pitch: the **plane / any flat face / the
  cylinder / an arc-length-rigid ribbon** (`E_u=2πr` constant on the cylinder). Else it is
  `spread`-only and `gap:` ⇒ `E-CAP`: the **cone**'s wedge (`E_u=2πr(v)` varies) — decided
  **statically** from the `conical on solid` selector — and the **non-rectangular ribbon /
  curved-meridian revolve / sphere**, which depend on *profile geometry the static checker
  cannot see*. Those are a **build-time (realizer) reject**, the same site that rejects
  non-coplanar CSG (§3.3): the realizer measures the developed extent and raises `E-CAP`
  on `gap:` when it is non-constant. So metric-`gap` is verified — statically for the cone,
  at realize for the rest — never silently mis-spaced.
  The extents are those of the finished surface: a `scale` with a different factor on each axis multiplies `E_u` and `E_v` each by the
  stretch of its own direction. Where that stretch is not the same all over the surface (a cylinder that became an ellipse), the surface is
  `spread`-only and a metric spacing is `E-CAP` at realize.
  On a ribbon a length along `v` is the arc length of the line `v ↦ χ(u, v)` at the `u` of the copies, and not of the rail.
  So a row has its written step on each line of a ribbon that bends in its own plane. The columns of a `grid` share their `v`,
  so with more than one row and more than one column the lines of the columns must have the same lengths, or the
  metric `gap:` is `E-CAP` at realize. They do on a ribbon that bends only out of its plane (an arch), and on an upright wall. A `ring` or a
  `radial` has the same rule: on lines of different lengths, its `radius:` is `E-CAP` at realize, because the circle is no circle.
- **Simply-connected** — no hole falls under the chart. A holed / multiply-connected face
  (`annulus`, `quad ∖ disc`) has its **bbox-center in the void**, so the chart would lie:
  mounting on it is **`E-CAP`** ("no single chart over a hole — use a world-space `ring`,
  `@ (u,v)` on the un-holed parent, or a **hole-free sub-range**, below"). A
  simply-connected but non-convex face (an L-shaped `polygon`, a wavy `fill`) keeps its
  chart, but its bbox-center can sit off the region — so any frame landing outside the
  region boundary is `W-LAYOUT` (the same "off the edge" lint, region-aware).

**Every surface, and how it mounts:**

| Surface | produced by | chart `(u,v)` | mount regime |
|---|---|---|---|
| flat primitive | `disc`/`quad`/`square`/`ngon`/convex `polygon` | `u`= first winding edge (disc: local +X), `v`=`n̂×t̂_u`; centre ½,½ | **metric `gap`** |
| flat face of a solid | `planar on solid` (cube/box/prism/`extrude` faces & caps) | flat-face chart on that face | **metric `gap`** |
| profile end-cap | `cap on <profile-along-axis solid> at:start\|end` (loft / open-rail sweep / sector `revolve` / `extrude` / cyl·cone·prism) | the profile posed at that END — centre, plane & extent from CONSTRUCTION order (not a user normal), so mount+finish hit the identical face on a rotated / rail-posed / tapered host; a full revolution / closed rail is end-less, a pointed cone has only `at:start`, a cube/sphere/boolean has no construction cap → `E-CAP` | **metric `gap`** |
| planar cut face | `faces from <halfspace>` (§10) — the single flat face `A ∩\|∖ halfspace` produced | plane clipped to the host AABB's 12 edges: crossing-polygon centroid + extent in the `axis_basis` tangent frame; outward `n̂` sign-corrected for `∩` (−N) vs `∖` (+N) | **metric `gap`** |
| cylinder wall | `cylindrical on solid` | angle × axis; `E_u=2πr` const | **metric `gap`** |
| ribbon (generalized cyl.) | `sweep (open profile) along rail`, `loft (open)(open)`, `loft [open, …]` | profile param (`u`) × rail arc-len (`v`); `n̂=∂rail×∂profile` | **metric `gap`** if rail arc-len + rigid profile (else `spread`; `gap`⇒`E-CAP` at realize) |
| sides of a body (tube, square tubing, torus, loft) | `tubular on <sweep \| loft \| extrude \| prism>`, `sweep (closed Path) along rail` (mount directly) | arc length of the outline from its start (`u`, **periodic**) × arc length of the rail, or the `v` of §3.4 on a loft (`v`, periodic when the rail closes); `n̂` outward and square to the facet; the section turns along the rail as the wall does, also round the seam of a closed rail; on a torus `u=0` is the INNER equator (toward the rail's centre of curvature), `u=0.5` the OUTER | **`spread` only** (doubly-curved); `gap`⇒`E-CAP`. `facing:inward` picks a HOLLOW (`annulus`) section's inner wall |
| one side of such a body | `tubular(direction: d) on <body>` | the part of the row above between two corners (below); `u` goes from corner to corner | **`spread` only** |
| `tubular` on a round primitive | `tubular on <cyl \| cone>` | the chart of `cylindrical` or `conical` | **`spread` only** |
| non-convex flat | non-convex `polygon`, `fill` of a wavy loop | bbox chart, bbox-center anchor | metric `gap` + region-aware `W-LAYOUT` |
| cone wall | `conical on solid` | angle × slant; `E_u=2πr(v)` varies | **`spread` only** (static); `gap`⇒`E-CAP` |
| surface of revolution | `revolve (open profile) θ` (barrel / ogive shell) | angle × meridian arc-len | metric iff straight meridian (else `spread`; `gap`⇒`E-CAP` at realize) |
| sphere face | `spherical on solid` | normalized spherical | **`spread` only** (non-developable); `gap`⇒`E-CAP` |
| side-handle | `X.front`/`.back` (slab or ribbon side) | underlying chart; `.back` flips one tangent so `n̂` stays outward (layout mirrors) | as its underlying surface |
| sub-range | `S @ (a..b, c..d)` | parent chart restricted + rescaled (metric `gap` uses the **rescaled** extent) | inherits parent — the **canonical region-mount**; `Charted` iff the sub-region is hole-free |
| holed / annular flat | `annulus`, `sector`, `quad ∖ disc`, `ngon ∖ …` | bbox-center in a hole | **`E-CAP`** → world-space `ring`, or a hole-free sub-range |
| closed shell | `∂ solid`, a whole `box`/`sphere` surface | none (manifold w/o boundary) | **`E-CAP`** → select one face |
| group of surfaces | `group [s₁, s₂, …]` | none (many charts) | **`E-SORT`** → map the mount over `faces` |
| field / smoothed face | a face of `smoothmin` | none (no `Faces` facet) | **`E-CAP`** (no selectable face) |

`sweep`/`loft`/`revolve` open-profile surfaces are `Charted` **by the construction rule,
not a hand-list** — the language gains a chart on any future ruled constructor for free.
The single-element analogue of `on S` is `attach to:(S @ (u,v))` (§5): `on S of {e}`
produces a `FrameSet` (a *bank* of parts), `attach to:(S@uv)` seats *one* part (3-DOF,
`roll:`) — both gated by the same `Charted` rule, the codim-1 mirror of
`place (ring…) of {e}` vs `attach to:(path @ t)`.

**The sides of a body** (RULED 2027-01-01). `tubular on s` is the surface between the two ends of a body that ONE closed
outline makes along a way: a `sweep`, a `loft`, an `extrude`, a `cyl`, a `cone` or a `prism`, also moved and turned. The
outline can be round or have corners. Another body is `E-CAP`, and the message names the selector for it.

- `u` is the fraction of the length of the FIRST outline, from its start, in the direction of the outline. So a longer
  side has a larger part of `0..1`. `v` is the fraction of the way along the body.
- `tubular(direction: d) on s` is ONE side. Let `N` be the normal of the plane of the first outline, `m` the centroid of
  its area, and `d'` the part of `d` square to `N`. The side is the one that the ray from `m` along `d'` meets first.
  `d` is in the frame of `s`, as `normal:` of `planar` is, so a `move` or a turn of `s` takes the side with it.
- A side ends where the tangent of the outline turns by a corner, and where a straight piece meets a curved one. So a
  rounded rectangle has eight sides: four flat and four round.
- The chart of a side has `u = 0` at its first corner and `u = 1` at its last one, so `@ center` is its middle.
- `E-CAP`: an outline with no corner, which has one side all round; a `d` along the body; a `d` at a corner; an outline
  that has its centroid outside it, when the ray meets no side.
- A `finish` of `tubular on s`, or of one side, paints those facets and no end cap.

Implementations: `chart.side_wall`, `chart.tubular_on_solid`, `loft.side_toward`; `chart.rs`, `loft.rs`.

**`@` denotation** (typed §3.7).  `surf @ (u,v) ⟶ χ_S(u,v) : Frame`;
`surf @ (a..b, c..d) ⟶` the sub-surface `χ_S|_{[a,b]×[c,d]}`, a `Surface` with extent
`((b−a)E_u, (d−c)E_v)` (range → same-sort sub-piece). This is the single keystone:
once a surface samples to a Frame, `move`, `attach to:(S@…)`, and a joint `to:(S@…)`
(Frame ⇒ pivot=origin, axis=`n̂`, §5) all work on faces with no new machinery.

**`on <S>` — mounting a placement combinator.** The host clause that already gates the
detail ops (`panelize/greeble/inset on face`, §3.5) extends to the array stampers. The
target must be **`Charted`** (the table above): a flat face, a cylinder/cone wall, a ribbon
or revolved shell, or a side-handle / sub-range of any of these. The non-charted cases — a
closed shell (`∂ solid`), a group of surfaces, a holed/annular face, a field-smoothed face
— reject (`E-CAP`/`E-SORT`, table) with a hint at the right tool.

```
Γ ⊢ S : Surface      Charted(S)      C ∈ {grid, linear, ring, radial}
──────────────────────────────────────────────────────────────────────
Γ ⊢ (C … on S) : FrameSet     (C's frames, laid in S's chart, posed to world by χ_S)

  Charted(S) is a derived side-condition (the table), not a stored facet — read off S's
  construct, like `Faces`. A closed shell / group / holed face / field face is ¬Charted.
```

`C … on S` **produces a `FrameSet`** — it does not stamp. C computes its frames in chart
coordinates, then every frame is pushed through `χ_S`: a layout node at chart `(u,v)`
becomes world frame `χ_S(u,v)`, `+Z` along `n̂`. The single consumer is `place` (§3.5):
`place (C … on S) of {e}`. The fused `grid/linear/ring/radial (… on S) of {e}` is the
usual **sugar** that joins producer + `place` (exactly as for world-space combinators) —
there is never a double `of` and never a double pose. **`χ_S` is measured in the host's
local frame** and rides the host's transform stack and parent joints: mount on a hinged
lid and the layout swings with it (same co-variance as `@ axis`). **Rigging rides for
free**: a `Group{rig}` element poses through the chart frame (§5 rest pose), so its joints'
pivots/axes map by `χ_S` — a button's slide-depress runs along `n̂` (depresses *into* the
deck).

**A row on a path.** A framed path is a 1-D domain, as a charted surface is a 2-D one:

```
Γ ⊢ P : Path{Framed}      Γ ⊢ e : T
─────────────────────────────────────────────
Γ ⊢ linear(count: n, …) along P of { e } : Group{Uniform} of T
```

Copy `j` has its origin at `P @ uⱼ` and the basis `(X, Y, Z)`. With no `offset:`, `uⱼ = j/(n − 1)`, and
`uⱼ = j/n` on a closed path; one copy sits at `u = ½`. With `offset: d`, `uⱼ = ½ + (j − (n − 1)/2)·d/L`,
where `L` is the arc length of `P`. A row that is longer than `L` is refused at the build.

- `X` is the unit tangent of `P` at `uⱼ`, exact from the pieces of `P` (§3.7.1).
- `Y` is the chord of the ribbon `sweep(segment((−h, 0, 0), (h, 0, 0))) along P` at `uⱼ`, with its part
  along `X` removed, and `Z = X × Y`. So a copy on the path and a copy on that ribbon at the same place differ by a
  quarter turn about `Z`: a path has one direction and gives it to `X`, and the chart of a ribbon has it in `v`, the `Y`.
- With `up: v`, `Z = v/‖v‖`, `X` is the tangent with its part along `Z` removed, and `Y = Z × X`. Where
  the path runs along `v` there is no `X`, and the build refuses the row.
- `roll: θ` turns `Y` and `Z` about `X`. `up:` and `roll:` together are `E-ARG`.

`at:`, `gap:`, `spread:`, `facing:` and an `offset:` that is a vector are `E-ARG` with `along`, and so is
`on S` beside it. `up:` and `roll:` without `along` are `E-ARG`. An edge selection as `P` is refused at
the build: it can hold several paths. The result carries the rig of `e`, as each layout does. No other
layout takes `along` (`evaluator.py::_rail_frames`, `compile.rs::rail_stamps`).

**`place` and `map` refuse `on S` (`E-ARG`).** `C` in the rule above is `{grid, linear,
ring, radial}` — the four heads that DEFINE a chart layout. `place` is the sole consumer
of the `FrameSet` `C` produces; it poses that FrameSet's own frames and reads nothing
else, so an `on S` clause on `place` is accepted by the grammar and read by no code path.
`map` binds a value per index, not a chart coordinate, so it has no chart layout to
define. Both cases are `E-ARG`, steering to `grid`/`linear`/`ring`/`radial … on S of {…}`.

**No copies (AF-459).** A count of 0 makes no copy: `linear`, `ring`, `radial` and `grid` on a face
then make no part and no mark, and a `finish` of such a mark paints nothing.

**The copy limit (AF-145).** One array makes at most 10000 copies. `grid` counts
`rows × cols`; `linear`, `ring`, `radial`, `map`, `chain` and `scatter` count `count`; and
the arrays inside a copy count too. The checker refuses a constant count over the limit
with `E-ARG`. A computed count is refused before a frame exists, with the same text.
`panel` and `fracture` have the same limit on their pieces, at evaluation only.

**The limit on nested definitions (AF-118).** An evaluation is inside at most 256 definitions
at one time. A `let`, a `param`, a `part`, the body of a `fn` and an instance each count as one.
One more is `E-CONSTR`, and the part that asks for it is lost. A kernel that has too little
memory for large expressions inside these definitions refuses with `E-CONSTR` too. It must not
end the process. The checker refuses a `fn` or a shape that needs its own value each time,
directly or through another one (`E-CONSTR`). A use under a closure or an `of` can run zero
times, so `map(count: min(n, 1)) of { i -> tree(n - 1) }` is legal and ends.

**`by:<port>` — the stamping family's seat selector (§C of the seating decisions).**
`place`, `grid`, `linear`, `ring`, `radial`, `scatter` and `map` take a named argument
`by:` that names a PORT (`anchor <port> = …`) declared on the stamped thing. Copy `i`
then seats with that port's frame on layout frame `i`, under the SAME mate law as
`attach … by:` (§5): a frame-tagged port MATES (`mate(S) = mat(S)·diag(1,−1,−1)` — the
outward normals press together), an `axis`/point port co-aligns. The copy's stamp map is
`mat(fᵢ) · mat(port)⁻¹`. Without `by:` the copy's own origin lands on the frame,
unchanged (the ratified origin-at-frame default). `by:` takes a BARE port name only —
the port resolves per copy in the stamped shape, so an inline selector (evaluated once,
in the outer scope) cannot name one; a non-name is `E-ARG` at check time. A port whose
selector is a CLOSED surface is refused at its declaration (`E-CAP`): a closed shell has
`∂F = ∅`, so a seat has no rim to press.

**`uv:chart` — the chart is also a TEXTURE parameterization** (§ appearance). `finish <region>
with:<tex> uv:chart` bakes the region's OWN chart UVs onto its realized faces, so an image /
procedural pattern rides the surface (geometry-following, seam-correct wrap on the periodic
axis of a wall) instead of the world-space `box`/`triplanar`/`generated` projections. It is
the SAME χ_S the mount/placement consumers use, applied to loop UVs: a flat face/cap maps to
the metric rectangle (§3.8's `metric=True` tier), a cylinder wall wraps `u` a full turn with
`v` scaled by circumference so tiles stay square. A target with no chart of its own (a whole
part, a tube, a set of faces that is not one plane) falls back to the box projection, never to a
silently sheared map. A pattern then takes the 2-D reading of each face (*The metre tile*,
§ appearance). So `finish box with: tiles uv: chart` puts the pattern on each side of the box.
A set of faces is one plane when `‖Σ Aᵢn̂ᵢ‖ ≥ 0.9999 · Σ Aᵢ` over its faces.

**The direction of a face selector on copies** is that of EACH COPY. Let the part `bank` hold the
copies `Tᵢ·gᵢ`, where `Tᵢ` is the pose that the array, its body and the pipes after it give to copy
`i`. `finish (planar(normal: n) on bank)` reads the direction `nᵢ = Tᵢ⁻ᵀ n` (the covector law of
§3.2.1) in copy `i`, and it paints the outermost face along `nᵢ` of EACH part of the copy.
`faces(bank, normal: n)` paints every face of copy `i` that looks along `nᵢ`. `… on bank.cap` reads the
same direction and only that part. In detail:

- A copy that is an instance has the frame of its shape. A copy that is one solid has its frame before
  the transforms on its outside, as `planar on s` reads the frame of `s`.
- An instance that is not in an array is one copy.
- In an array of arrays of instances, each instance is a copy. In an array of arrays of solids, each
  item of the outer array is a copy.
- `group([…])` and `slab |> panel(…)` make one part from pieces, and no copies: `planar` names one face.
- A seat (`attach`, `by:`) moves the direction with the copy.
- A part on the carriage of a `travel` joint reads the direction in the frame of its geometry, as a
  finish inside the shape does (§3.7).

The wire holds `nᵢ` (`aitna_asset_ir.md`, "The faces of each copy").

**A `with:` list on a face selector** follows the law of the list on an array (§3): copy `i` takes
entry `i mod len`. `finish (planar(normal: (0,0,1)) on tiles) with: [a, b]` paints the top of each
copy. On a part that is no array, a list paints its first entry.

**A list as the TARGET** is one finish for each entry, in the order of the list:
`finish [t₀ … tₙ₋₁] with: m` ≡ `finish tᵢ with: m` for each `i`, and
`finish [t₀ … tₙ₋₁] with: [m₀ … mₖ₋₁]` ≡ `finish tᵢ with: m_(i mod k)`. So six parts with three materials
take A B C A B C. The list of materials counts the ENTRIES: an entry that is an array takes ONE
material on all its copies, also when it is the only entry (`finish [bank] with: [a, b]` paints the
whole `bank` with `a`, and `finish bank with: [a, b]` cycles over its copies). An entry is a part, a
face, `bank.cap`, an instance or `all`. The name of a `let` or a `surface` that holds a list is that
list. A part that comes two times takes the LAST material, as two `finish` lines do
(`N-FINISH-OVERRIDE`). More materials than entries is `N-MATERIAL-COUNT`. Each of these is an error,
because it finishes nothing: an empty list (`E-ARG`), a list inside the list, a `let` solid that is no
part, and a selector that reads a list (`planar(…) on [a, b]`) (`E-SORT`).
(`refgraph.finish_entries`, `sem::finish_entries`.)

**Channel-valued textures** (step 4a) ride this substrate: `roughness`/`metallic` accept a
grayscale Texture (luminance drives the scalar over the chart — a worn/patchy PBR surface),
with an optional `range:(lo,hi)` remapping the pattern's [0,1] output; `normal:<tex>` is a
bump. The head `pattern(kind, scale:|pitch:)` denotes the RAW `[0,1]` value of a procedural
pattern: it evaluates to the `texture(pattern: kind, …, range: (0, 1))` leaf with no colours.
It takes one positional kind word and only `scale:` or `pitch:`; any other key is `E-ARG`.
The head `mix(a, b, mask: m)` blends two textures by a scalar field. It takes exactly
two positional values and `mask:` (`E-ARG` otherwise). Each of `a`, `b` and `m` is a
Texture, a number (a constant scalar) or a Vec3 (an unresolved constant); any other
sort is `E-SORT`. The checker carries a payload facet on the Texture sort (`TexScalar`
or `TexColour`; absent = unresolved) and `TexTree` on a composed value. A `TexColour`
mask is `E-SORT`; `a` and `b` of two different resolved payloads are `E-SORT`. A
`TexTree` value at `emission:` is `E-TEX-CHANNEL`. At `normal:` its luminance is the bump
height, as for a leaf. The evaluator returns
`TexOp("mix", [a, b, m])` and refuses a tree deeper than 16 or with more than 256 nodes.

**The ring operations and the point functions** (texture-sort plan step 2, ruling R5). A
Texture operand makes the infix `*`, `+` and `-` the lifted, point-by-point operations of
the field algebra (`Texture{·, Scalar}` is a commutative ring, `Texture{·, Colour}` a
module over it). Each operand is a Texture, a number (a constant Scalar) or a Vec3 (an
unresolved constant); any other sort is `E-SORT`. Write `P(x)` for the payload facet of
an operand (`S`, `C`, or `U` for unresolved). The checker types:

| Expression | Payload rule | Refused |
|---|---|---|
| `a * b` | `S·S = S`; `S·P = P·S = P` for `P ∈ {C, U}` | no `S` operand (`C·C`, `C·U`, `U·U`): `E-SORT` |
| `a + b`, `a - b` | `P ∘ P = P`; `C ∘ U = U ∘ C = C`; `S ∘ U = U ∘ S = U` | `S ∘ C`, `C ∘ S`: `E-SORT` |
| `smoothstep(t, lo, hi)`, `clamp(t, lo, hi)` | `S`; a `U` field reads as its luminance `L` | a `C` field: `E-SORT` |
| `remap(t, lo, hi)` | the payload of `t` | — |

`S ∘ U = U` because the grey embedding `g(s) = (s, s, s)` is linear, so the consuming slot
still resolves the sum either way. The `mix` ends follow the `+` row. `-t` is `t * -1`, and
`t / k` is `E-SORT`. In `smoothstep`, `clamp` and `remap` the field is the FIRST positional
argument and `lo`, `hi` are numbers: a Texture in either bound is `E-SORT`, and an arity
other than three positionals, or any named argument, is `E-ARG`. A Vec3 in first
position is one value, so the map of it is a constant, and the checker refuses it with
`E-SORT` (the evaluator raises the same refusal). With a Texture in a bound, only the bound error fires, so the GLSL order earns one
message. `smoothstep` with two
literal bounds that are equal is `E-ARG`, and so is a literal value with a bound that is no
literal: with three numbers no sort shows the order of a shader, `smoothstep(0, 0.1, x)`. A pipe inserts the field: `t |> smoothstep(lo,
hi)` is `smoothstep(t, lo, hi)`. Each of the three maps is one meaning on three sorts: the
sort of the first argument selects the lift. With a number first, the result is a number,
exact for exact arguments. With an Ease first, the map lifts over time
and the result is an Ease (§9.2); with a Texture first, it lifts over the surface and the
result is a Texture; an `Any` first argument types as `Any`. A Texture result carries
`TexTree`, so `E-TEX-CHANNEL` applies at `emission:`.

The evaluator returns `TexOp("mul" | "add" | "sub", [a, b])` and `TexOp("smoothstep" |
"clamp" | "remap", [t, lo, hi])`, under the same size bound as `mix`. It folds nothing: a
constant operand stays a plain number (or 3-tuple) node, so `0.5 * (0.4 * t)` is two
`mul` nodes. `smoothstep` with `lo = hi` at evaluation (a bound from a param) raises.
The denotation, per sample, with `L` the luminance of §2.9 of the plan and every operation
per component unless stated:

```
mul(a, b) = a ⊙ b                    add(a, b) = a + b        sub(a, b) = a − b
smoothstep(t, lo, hi) = g(u²(3 − 2u)),  u = clamp((L(t) − lo)/(hi − lo), 0, 1)
clamp(t, lo, hi)      = g(min(max(L(t), lo), hi))
remap(t, lo, hi)      = lo + (hi − lo)·t
```

The component product `⊙` is the module action, because the checker admits a product
only with one `S` operand and every `S` node evaluates to a grey triple. `remap` uses the
formula of a leaf's `range:`, so `remap(pattern(k, scale: s), lo, hi)` and
`texture(pattern: k, scale: s, range: (lo, hi))` denote the same field. Only
`smoothstep` and `clamp` bound a value. The decode elaboration (below) reads the field of
`smoothstep` and `clamp` as a SCALAR use; every other operand inherits the use of its
node.
The sort algebra is otherwise unchanged — a Texture is a first-class value a channel can hold, as
colour channels already do; the realizer wires it through the same `uv:` coords as base_colour.
The keys are spelled `colour` (ruling R10): `base_color:` on `material` and `colors:` on
`texture` are `E-ARG`, and the message names the new key ("`base_color` is spelled `base_colour`").

**The image leaf.** `texture(image: …)` takes two more keys, read as bare words like `pattern:`
(texture-sort plan §2.6). `decode: srgb | linear` names how the bytes are read: `srgb` applies
the sRGB curve into the working space, `linear` reads them as data. `filter: linear | nearest`
names the reconstruction between texels and defaults to `linear`. Another word is `E-ARG`. A
pattern leaf and `pattern(…)` take neither key (`E-ARG`). The checker ELABORATES an absent
`decode:` once per file (`aitna/texdecode.py`; Rust `texdecode.rs`). A USE of a texture value
is COLOUR at a `material` `base_colour:` or `emission:`, at a `finish` or relief `with:` value
and at each entry of a `with: [ … ]` list; it is SCALAR at `metallic:`, `roughness:` and
`normal:`. The walk follows a texture call, a `let` name (also an alias chain) and `alias.member`
of an imported module. It records no use for any other expression (a `fn` parameter, a `fn`
call result, an indexed list element), so the inference can miss a use and cannot invent one.
An operation passes the use of its node to its operands, except the `mask:` of `mix` and the
field of `smoothstep` and `clamp`, which are SCALAR uses.
For each image leaf: a stated decode wins; all uses COLOUR give `srgb`; all uses SCALAR give
`linear`; uses of both kinds are `E-DECODE` at the leaf; no use in the file gives `srgb`
(DEFAULTED). The inference reads one file only, so a library value never changes meaning with
its importer. A SCALAR use, in the importing file, of an imported leaf whose decode is
DEFAULTED is `E-DECODE` in the importing file. A COLOUR use of it, and any use of a stated or
inferred leaf, is clean. The evaluator puts the elaborated decode and the filter on the
`TextureDef`, and the IR 4.0 wire carries both (`aitna_asset_ir.md`, "Texture and material
values").
(Flush sub-face painted decals ride this substrate too — a `finish` on an un-raised
mark, §3.9.)

**The reading of a procedural leaf** (composed-surface-appearance plan §5, ruling S1). A
procedural leaf `texture(pattern: k, …)` denotes a field. The `uv:` mode of the finish
selects the coordinate that the leaf reads:

| Finish `uv:` | Procedural leaf | Image leaf |
|---|---|---|
| `box` (the default), `generated`, `triplanar` | SOLID: the texture-space position, through the default frame | 2-D: the projection of the mode |
| `chart` | 2-D: the chart coordinate | 2-D: the chart coordinate |
| a flush decal | with a `frame:` SOLID, at the point of the host below; else 2-D: the footprint coordinate | 2-D: the footprint coordinate |

The texture-space position is `p = M_tex·x` for a surface point `x` (R13, R18; IR
"Texture and material values", item 5). A placement carries the field with the part, and a
joint pose does not move the field across the surface. A surface that a cut makes (`a ∖ b`, `a ∩ b`) lies inside `a`, so it reads
the `M_tex` of `a`. When `a` holds several copies, each flat face of the cut reads ONE `M_tex`: the one of the faces of `a`
that share the greatest length of its rim. Between equal lengths it is the one nearest to the identity. A flat face with no face
of `a` at its rim reads the one of the cut faces beside it, by the same rule. In `a ∪ b` each face keeps its own
`M_tex`, also where two faces lie in one plane. Every operation of a tree is point
by point, so the leaves of one tree can take different readings: in a `box` finish, an
image leaf reads the box projection and a procedural leaf in the same tree reads `p`.

*The default frame.* A solid leaf reads `p` in a frame with normal `+X` and up `+Z` in
object space. The local axes are `z` = the normal, `y` = the up and `x = y × z`, so
`local(p) = (p_y, p_z, p_x)`. A directional kernel (`wave`, `gradient`) varies along local
`z`, which is object `X`.

*A stated frame.* `frame: F` on a procedural leaf (plan §5.3, ruling S4) replaces the
default frame. `F` is a `Frame` in the object space of the part, with origin `c`, normal
`n̂` and up `û`. Its local axes are `a_z = n̂`, `a_y = û` and `a_x = û × n̂`. With `pitch: d`,
`q_i = a_i·(p − c)·k`. With `scale: s`, `q_i = s·(a_i·(p − lo) − m_i) / w_i`, where
`m_i = Σ_k min(a_ik·span_k, 0)` and `w_i = Σ_k |a_ik·span_k|` give the extent along `a_i` of
the bounding box, and `q_i = s/2` where `w_i ≤ 10⁻¹²`. So `c` has no effect with `scale:`.
`stretch: h` with `h > 0` then divides the coordinate along the normal, `q_z := q_z / h`, so
the field is `h` times longer along `n̂`. It takes the default frame when no `frame:` stands.
`frame:` or `stretch:` on an image leaf is `E-ARG`. So is a finish with `uv:chart`, or of a
flush decal, whose material reaches such a leaf: each reads a 2-D coordinate. A value of another sort is `E-SORT`.
(`texbake::framed_coord`, `texfield.framed_coord`.)

*The phase of a banded leaf.* `phase: f` on a `wave` or a `rings` leaf `l` is the operation
`phase(l, f)`. At a sample `σ` it adds the scalar `φ = L(f(σ))` to the number of bands before
the kernel takes its fraction, so `φ = 1` is one whole band and gives `l` again. `f` is a scalar
field or a number, and it reads the same sample as `l`. A coloured field is `E-SORT`, and
`phase:` on another pattern or on an image is `E-ARG`.

*The units of a solid leaf.* With `pitch: d`, `q = local(p)·k` with `k = b / max(d, 10⁻⁶)`. `b` is the
length of one repeat of the pattern at scale 1: `π²/10` for `wave`, and 1 for each other kind. So each
pattern repeats every `d` metres (`texbake::pitch_scale`). With `scale: s`, `q = s·local(g)` with `s = max(s, 10⁻⁴)` and
`g_a = (p_a − lo_a) / span_a` per object axis `a`, where `lo` and `span` are the bounding box
of the part's texture-space positions; `g_a = ½` on an axis with `span_a ≤ 10⁻¹²`. So
`scale: s` is `s` repeats across the part's bounding box.

**The pattern kernels.** Aitna owns each definition below (plan §6.2). The realizers draw
these functions, not the native pattern nodes of a renderer. The 3-D kernels use only
integer hashing, `⌊·⌋`, `+ − × ÷` and `√`, each correctly rounded in IEEE double, so every
realizer gets the same value to the last bit. `aitna/texfield.py` and
`rust/aitna-core/src/texbake.rs` implement them, and `grammar_freeze/texture_equiv.py`
grades the two.

```
h3(i, j, k)  = H((i·374761393) ⊕ (j·668265263) ⊕ (k·2246822519))     u32, wrapping
H(h)         = h₂ ⊕ (h₂ ≫ 16),  h₂ = (h ⊕ (h ≫ 13))·1274126177           u32, wrapping
r(c, σ)      = h3(c_x + 7919σ, c_y − 104729σ, c_z + 15731σ) / 2³²        in [0, 1)
φ(t)         = t³(t(6t − 15) + 10)
N(q)         = trilinear blend, by φ of frac(q), of the eight corners c ∈ ⌊q⌋ + {0,1}³,
               corner value G[h3(c) mod 12] · (q − c);  G = the 12 edge directions
               (±1, ±1, 0), (±1, 0, ±1), (0, ±1, ±1) in the order of `texfield.GX/GY/GZ`
fbm(q)       = clamp(½ + 0.4 · Σₒ₌₀³ 2⁻ᵒ N(2ᵒq) / 1.875, 0, 1)
F1(q, ρ)     = min over c ∈ ⌊q⌋ + {−1, 0, 1}³ of |f_c − q|,
               f_c = c + ½ + ρ·(r(c, σ) − ½) per axis, σ = 2, 3, 4 for x, y, z
band(t)      = τ²(3 − 2τ),  τ = 1 − |2·frac(t + ¼) − 1|
```

A lattice index is `⌊q⌋` read modulo 2³². The lattice kinds read `q' = q + (½, ½, ½)`: a
face of a box lies on a lattice plane of `g` at every whole `scale:`, and the offset puts
that face in the middle of a cell, so the field on it does not depend on the last bit of a
coordinate.

*A face across the cells.* A `pitch:` can put a flat face at any height of a cell, also in the
border of two cells or in a line of a `grid`. Let `n` be the outward unit normal of the face in
texture space, along the axes of `q`. For `checker`, `grid` and `dots`, each axis `a` with
`|n_a| ≥ 1 − 10⁻⁶` reads `q'_a = ⌊q'_a − 10⁻³·sign(n_a)⌋ + ½`: the middle of the cell on the
inner side of the face. So a face has the lines, the squares and the dots of ONE layer of cells,
and the last bit of a coordinate decides nothing. No other face changes
(`texbake::on_flat_face`, `texfield.on_flat_face`, `aitnaFlat`).

| Kind | SOLID reading at `q` |
|---|---|
| `checker` | `base` where `⌊q'_x⌋ + ⌊q'_y⌋ + ⌊q'_z⌋` is even, else `accent` |
| `grid` | `accent` where `frac(q'_a) < 0.04` or `> 0.96` on one axis `a` or more, else `base` |
| `dots` | `mix(base, accent, 1 − smoothstep(0.26, 0.34, F1(q', 0.35)))` |
| `voronoi` | `mix(base, accent, clamp(F1(q', 1), 0, 1))` |
| `noise` | `fbm(q')` |
| `wave` | `mix(base, accent, band(q_z · 10 / π² + φ))` |
| `rings` | `frac(√(q_x² + q_y²) + φ)` |
| `gradient` | `clamp(q_z, 0, 1)` |

The 2-D reading at `(x, y)`, with the repeat count `s` (`scale:`, or `b / pitch` with the `b` above):

| Kind | 2-D reading |
|---|---|
| `checker` | `base` where `⌊sx⌋` and `⌊sy⌋` have the same parity, else `accent` |
| `grid` | `accent` where `frac(sx)` or `frac(sy)` is within 0.04 of 0 or 1, else `base` |
| `dots` | `mix(base, accent, 1 − smoothstep(0.26, 0.34, F1₂(s·(x, y), 0.35)))` |
| `voronoi` | `mix(base, accent, clamp(F1₂(s·(x, y), 1), 0, 1))` |
| `noise` | `clamp(½ + ½ · Σₒ₌₀³ 2⁻ᵒ N₂(2ᵒ s·(x, y)) / 1.875, 0, 1)` |
| `wave` | `mix(base, accent, ½ + ½ sin(20 s x / π + 2πφ))` |
| `rings` | `frac(s·√((x − ½)² + (y − ½)²) + φ)` |
| `gradient` | `clamp(s x, 0, 1)` |

`F1₂` and `N₂` are the 2-D forms: the nine cells around `⌊·⌋` and the hash `hash2`, and a
gradient of angle `2π·r` at each corner (`texbake::perlin`, `texbake::voronoi_f1`). A
`pitch:` leaf on a periodic 2-D mapping bakes a seamless tile (`texbake::metric_tile`).

The colour rules are the same in both readings. `noise`, `gradient` and `rings` with fewer
than two `colours:` give the grey `(f, f, f)`, and with two give `mix(base, accent, f)`. The other
five kinds take `base` and `accent` from `colours:`, and with fewer than two the grey ends
`(0.75, 0.75, 0.75)` and `(0.18, 0.18, 0.18)`. `range: (lo, hi)` remaps the field once at
the leaf output, `lo + (hi − lo)·c` per component; with no `colours:` on the five two-tone
kinds the range REPLACES the grey ends and is not applied again (R14).

**A constant factor.** A realizer folds a tree first: `0 · t` is 0, `1 · t` and `t ± 0` are `t`,
`mix(a, b, mask: 0)` is `a`, and an operation on constants is a constant. No sample changes. So an option
that is off (`aged * wear` with `aged = 0`) costs no raster, and a channel with no pattern left is a
factor of the material (`texbake::TexNode::folded`, `texfield.folded`).

**Realization.** A realizer evaluates the tree of a channel at each texel's OWN surface
sample (plan §10.1). The GLB writer and the Blender reference unwrap each material on its
parts with one method (`atlas::Atlas`, `aitna/bpy/bake.py`), bake the same field into
the atlas, and sample it through the atlas coordinate. A tree that reads only `uv` (image
leaves) keeps the image's own tile. A decal bakes its footprint rectangle. On a face with a
texture, the GLB writer bakes the face to an atlas in each `uv:` mode, and mixes the decal over
the base colour of the face at each texel.

*The chart tile.* Under `uv:chart` the 2-D reading bakes the unit cell `[0, 1)²` once and
the sampler repeats it. One chart unit is ONE metric length: the longer side of a flat
face, or the circumference of a cylinder wall. A flat face stays inside `[0, 1)²`. A wall
closes at `u = 1` and can pass `v = 1`. So the repeat must have no seam. For `noise`,
`voronoi` and `dots` the realizer takes `n = max(1, ⌊scale + ½⌋)` cells per unit, sets
`scale = n` and wraps the lattice index modulo `n`. For `wave` it takes
`c = max(1, ⌊scale·10/π² + ½⌋)` whole cycles and sets `scale = c·π²/10`.
`checker`, `grid`, `rings` and `gradient` keep the author's count: an odd `checker` count puts two
like squares side by side at the wrap. A `pitch:` leaf keeps its metric tile.
(`texbake::TexSpec::for_chart`, `texfield.for_chart`.) A wall taller than its
circumference repeats the cell every circumference, with no seam.

*The metre tile.* When `uv:chart` names a whole part, or a region that has no chart, each
procedural leaf takes the 2-D reading over the BOX projection, as an image leaf does there.
The box projection drops the axis of the largest component of the face normal `n̂`. From
outside, `u` runs to the right and `v` up on each side, so no picture is mirrored: `v` is `+Z` on
a wall, `+Y` on the top and `−Y` on the bottom, and `u` is `v × n̂`. A `pitch: p` leaf
reads it in metres from the corner of the bounding box in texture space, as an image leaf does, and its tile repeats:
8 cells for `noise`, `voronoi` and `dots`, 2 for `checker`, 1 for `grid`, one band for `wave`
(`texbake::metric_tile`). A `scale:` leaf reads it over the bounding box. The pattern has a seam
where the dropped axis changes. A `gradient` or `rings` with a `pitch:`, or a `pitch:` leaf
inside a composed texture, has no tile, so the whole material keeps the solid reading, in which that pitch is
metric (`finish::reads_tile`, `render.py::_reads_tile`).
A `pitch:` leaf alone on a flat face or a cylinder wall reads the same metres.

*The height of `normal:`.* The bump channel reads the luminance of the leaf as a height
`h`. One unit of `h` is `R = BUMP_RELIEF_M` metres of relief (`texfield.BUMP_RELIEF_M`,
`texbake::BUMP_RELIEF_M`; `R = 0.002`). So a leaf with `range: (0, 1)` stands 2 mm from
its lowest point to its highest. The slope of the surface along a direction of arc length
`s` (in metres of the placed surface) is `R·∂h/∂s`. The slope does not depend on the size
of the part, on the atlas size, or on a bake resolution; `scale:` and `pitch:` only set the
gradient of `h`. The Blender reference sets the Bump node to Strength 1 and Distance `R`.
The GLB writes the tangent-space normal `(−R·∂h/∂s_T, −R·∂h/∂s_B, 1)/‖·‖`, with `s_B`
UP the image. A primitive that reads such a map carries `TANGENT`.

*The shading normal.* (Built, not yet ratified: DECISIONS 2026-12-28.) A realizer gives
each corner of a face the unit normal of the DENOTED surface at that corner, on the piece
of the surface that the face samples, and on the side the face winds to. A face of a flat
piece has its geometric normal. The facets of `prism`, `ngon`, `polygon`, `polyline` and
`chamfer` are denoted, so they are flat pieces. The facets of `cyl`, `cone`, `sphere`,
`disc`, `circle`, `arc`, `catmull`, `revolve` and `round` are samples of a curve. Every
other reader of a face normal (a projection, a selector, a seat) reads the geometric
normal of the face. Under a transform the shading normal follows the covector law of
§3.2.1.

*The strip.* A tree whose leaves are all `wave` leaves with a `pitch:`, and no `frame:`,
`stretch:` or `phase:`, is a function of the texture-space X alone (the wave kernel above). Let `p` be the shortest pitch of which
the pitch of each leaf is a whole fraction; for one pitch, `p` is that pitch. The tree then
has one period of `t = x / p`. An
atlas holds a fixed number of texels over the whole part and cannot resolve a fine pitch
on a large part. When the texels that the tree asks for over the longest axis of a part
pass the largest atlas side (`atlas::density`, 1024 texels, or the side that `--texture-size` states, or a smaller
`--max-texture-size`), the realizer holds the channel group in a 1-D strip of 128 texels per period instead.
With `n > 1` repeats of the finest wave in `p`, the strip has the smallest power of two that
is at least `8·n` texels, from 128 to 4096, and a tree with `n > 1024` has no strip.
The GLB writes one extra `TEXCOORD_k` with `u = t` and a `v` along the face direction
perpendicular to X, and the texture names `texCoord: k` with a REPEAT sampler. Blender
reads the same coordinate through a UV map. The channel groups are `base_colour`, the pair
`roughness` and `metallic` (they share one glTF texture), `normal` and `emission`. The
strip normal is exact where the face normal is perpendicular to X; on a tilted face the GLB
slope is larger by `1/|w_∥|`. (`texbake::TexNode::strip_scale`, `realize.rs::strip_groups`,
`bake.py::_split_strips`.) Any other tree whose grain the atlas cannot resolve bakes soft,
and the export review records `density_held < 1` for the atlas.

**Spacing is the combinator's OWN parameter, reinterpreted in the chart** — `on S` does
not add a universal control. The two families differ:

*Cartesian* (`grid`/`linear`) — the free parameter is the inter-frame **pitch**, so the
metric-vs-normalized choice lives there, via TWO keywords (the **keyword fixes the unit**,
the **value-form fixes pinned-gap vs filled-extent** — the scalar-pins / range-frees
convention, §6):
```
gap:(δu,δv[,0])    δ : LENGTH      metric inter-frame pitch (arc-length in the developed chart)
spread:(σu,σv)     σ : RATIO       normalized inter-frame pitch (fraction of E_u,E_v)
gap:(a..b, …)      LENGTH range    → fill that metric extent, even-spaced (pitch derived)
spread:(a..b, …)   RATIO range     → fill that normalized band, even-spaced (pitch derived)
```
A **scalar is always the GAP**; a **range is always the EXTENT** — decided locally, never
by context (so `spread:(0.8,0.8)` is unambiguously an 0.8 gap; "fill 80%" is the range
`spread:(0.1..0.9,…)`). A length range starts at the edge: `gap: a..b` fills the coordinates `a/E` to
`b/E`. (`linear` spells its pitch `offset:` or `gap:`, taking the same length /
ratio / range forms.) A `linear` walks one axis, so its spacing is ONE scalar or ONE range, and a vector
is `E-ARG`: a build cannot tell `(a, b)` from `a..b`, so the checker decides by the sort (`Vec` or `Range`),
also through a `let` or a parameter. A `grid` takes a scalar for both axes or an item for each axis; one range
for both, or a vector for one axis, is `E-ARG`. In free space a `grid` has no face to fill, so a range is
`E-ARG`. A layout on a face has one spacing: a second one is `E-ARG`. A step by position (`linear(5, 0.2)`,
`grid(2, 5, 0.2)`) is the step by name. A ratio in a metric spacing is `E-SORT`. Bare `grid … on S` ≡ `spread:(0..1,0..1)` (auto-fill, even). The
metric forms (`gap:` and `gap` ranges) require a **metric-rectangular** surface — a flat
face, a cylinder, or an arc-length ribbon; on a cone / curved-meridian shell / sphere use
`spread` (their charts are normalized-only, table above).

*Polar* (`ring`/`radial`) — spacing is ALREADY fixed by `radius` + `count` (N frames
equally spaced on the circle), so `gap`/`spread` do **not** apply: passing them to a polar
combinator is `E-ARG` ("ring takes `radius`/`count`, not `gap`/`spread`"). The only thing
`on S` changes is that `radius:` is a chart **arc-length** mapped into `(u,v)` by `χ_S`: a
true circle on a flat face, a circle in the developed *patch* on a cylinder (curved in
3-D), carried isometrically by the chart. On a cone `radius:` is normalized (the chart is
not metric, above). `radius:` keeps its length (metric surfaces) / ratio (normalized to
`min(E_u,E_v)/2`) / range forms. A circle that exceeds the chart **overflows** — valid but
`W-LAYOUT` (below). `ring` and `radial` differ ONLY in **frame roll**: `ring` rolls each
frame by its own polar angle φ (the in-face tangent basis turns with the position, so the
local `u`-tangent points radially — a spoke pattern), while `radial` keeps every frame
**axis-aligned** with the chart (roll θ=0; only the *positions* go polar). Both centre the
block on `S @ (½,½)`.

**Wrapping is legal, but usually the wrong tool.** A chart-mounted layout normally sits on
a *region* of a face — a badge of rivets, a button bank. On a cylinder/cone the angular
axis `u` is **periodic**, so a layout *may* wrap past the seam (θ keeps going past π, no
clamping) — this is **valid**, not an error. But it is rarely what you mean: to arrange
items **around** a barrel (its intrinsic circular symmetry), a plain **world-space**
`ring`/`radial` at the surface's own radius (§3.5;
`place (ring count:n radius:r_cyl at:(0,0,h)) of {e}`) reads clearer and keeps local
reasoning. So a span that exceeds the chart on any axis is a `W-LAYOUT` **warning** (never
an error), kind-aware: on a flat face it means frames fall off the edge; on a cylinder it
means the layout wraps the barrel. Same lint, different hint.

**Anchor.** A scalar/bare Cartesian layout — and every polar layout — centres on
`S @ (½,½)`; `at:(u,v)` re-anchors the block centre (`at:(½,0.9)` pins a row near the top
edge). A Cartesian **range** axis positions absolutely within its band and is therefore
already anchored — `at:` is **ignored on a ranged axis** (it applies only to scalar/bare
axes; mixing range-u with scalar+`at:` v is fine). Lowering of `grid rows:R cols:C`: a
scalar gap gives node `(i,j)` the centre-symmetric chart pitch `δ` (`gap`'s length over
`E`, or `spread`'s ratio directly); a range `[a,b]` gives pitch `(b−a)/(C−1)` (`C=1` ⇒
centre, `C=0` ⇒ empty `Group` + `W-RANGE`). **Periodic seam-closing:** on a **periodic**
axis (a cylinder/cone/sphere angular `u`), a *full-span* fill — a bare axis, or the exact
range `[0,1]` — closes the loop with pitch `1/C` rather than `1/(C−1)`, placing `C` posts
at `0, 1/C, …, (C−1)/C`; the seam position `1≡0` is **not** re-emitted, so `C` items tile
the whole ring with **no doubled copy** at the seam. A *proper* sub-span of a periodic axis
(and every axis of a bounded chart) keeps the `(b−a)/(C−1)` end-to-end pitch. The chart
`FrameSet` maps to world by `χ_S` and stamps exactly as §3.5.

**Diagnostics.** Overflow is checked on **frame centres** — the child's realized footprint
is not statically known (chart mounting is geometry-free), so the lint reasons about where
the *frames* land, not how far each element's geometry juts. With block centre at anchor
`a` (½ by default, or the `at:` value) and half-span `h = ½·(C−1)·pitch`, a layout
overflows when `a − h < 0` or `a + h > E` on either axis — a `W-LAYOUT` **warning**:

```
W-LAYOUT   grid/linear  spread: a_u ± ½(C−1)σu ∉ [0,1]      or  a_v ± ½(R−1)σv ∉ [0,1]   (normalized; phase-A)
                        gap:    a_u·E_u ± ½(C−1)δu ∉ [0,E_u] or  a_v·E_v ± ½(R−1)δv ∉ [0,E_v]  (metric; needs ext_S, build-time)
           ring/radial  2·radius > min(E_u,E_v)                                          (the circle leaves the face)
           meaning:   flat face → frames fall off the edge;  cylinder/cone u → the layout WRAPS the barrel.
           repair:    shrink the spacing/radius, lower the count, re-`at:`, or — to "fill the face" —
                      use the Cartesian RANGE form (`spread:(a..b,…)` / `gap:(a..b,…)`);
                      to go *around* a barrel, use a world-space `ring`/`radial` (above).
```
The same check that catches an overflow also catches "you wrote a scalar where you meant
an extent." Errors (not warnings): `gap` (metric) on a **cone** ⇒ `E-CAP` *statically* (the
`conical on solid` selector names it); `gap` on a **non-rectangular ribbon / curved-meridian
revolve / sphere** ⇒ `E-CAP` at **realize** (the realizer measures the developed extent —
the same build-time site as non-coplanar CSG §3.3 — since profile geometry is invisible to
the static checker); `on` a **non-charted** `Surface` — a closed shell (`∂ solid`), a
holed/annular face, a field-smoothed face — ⇒ `E-CAP` (no single chart; charted ribbons,
lofts, and revolves do **not** fall here); `on` a **group of surfaces** ⇒ `E-SORT` (sort
`Group`, not `Surface`); `gap`/`spread` on a **polar** combinator ⇒ `E-ARG`; `on`/`gap`/
`spread` on a non-`Surface` host ⇒ `E-SORT`.

**A non-finite chart coordinate is refused, never clamped or wrapped.** Every one of
the paragraphs above — bare `surf @ (u,v)`, `attach … to:(Surface) at:(u,v)`, a
charted mark's anchor (`disc r on face @ (u,v)`), and the `at:`/`radius:`/`gap:`/
`spread:` arithmetic a `<grid/linear/ring/radial> on S` layout computes — assumes u
and v are ordinary (if possibly out-of-`[0,1]`) finite numbers: THAT is what the
bounds-clamp (a Cartesian axis) or the seam-wrap (a periodic axis) above is for. A
NaN or ±∞ coordinate is a different animal: it is unreachable through any
documented spelling, only through an upstream float **overflow** (an extreme
literal, or a product/difference of two that individually fit — `∞ − ∞` is NaN)
feeding a `(u,v)` computation. Silently letting it through is never safe — a
bounds-clamp maps NaN to one fixed end of the surface (an accident of comparison
order, not a decision) and a seam-wrap can leave it untouched entirely (NaN
propagating into the placed geometry). So every point a `(u,v)` is **minted** from
a user expression refuses it loudly instead, an **evaluator-tier error**
(`EvalError`, both front ends — checker-tier is silent here since a literal's
*magnitude* isn't part of any sort the checker tracks): the containing
part/attach/mark statement is dropped exactly like any other evaluator-raised
error (a non-strict build skips it and records the note; `--strict` re-raises),
rather than inventing a new failure mode.

### 3.9 Charted marks (`<shape> on face @ (u,v)` → `finish`/`emboss`/`engrave`)

A **charted mark** embeds a flat SHAPE in a host face's chart — the sub-element
generalization of §3.8's point placement: where `surf @ (u,v)` lands one Frame,
`disc(r) on surf @ (u,v)` lays a whole shape into the chart, and it **conforms**
(each tessellated vertex is lifted through `χ_S` and offset along the LOCAL
normal, so a quad bends around a cylinder wall — an embed is a realize-layer
conforming operation, not a rigid seat). The value carries the `Charted` facet:
it is *not* a free operand — booleans, `attach`, transforms, `extrude`, and
`part`-binding refuse it (`E-CAP`).

**A mark stands upright.** At the anchor of the mark, let `n̂` be the outward normal and `ẑ` the `+Z`
of the shape. The `y` of the profile is `ẑ` projected on the face, `(ẑ − (ẑ·n̂) n̂)` made unit, and its
`x` is `y × n̂`. So from outside, `x` runs to the right and `y` up on each wall and slope. Two marks
keep other axes:

- When `|n̂_z| > max(|n̂_x|, |n̂_y|)`, the face is nearly level and the projection of `ẑ` is short. The
  mark then keeps the axes `(t̂_u, t̂_v)` of the chart: on a flat top `y` is `+Y`, and on a flat bottom
  `−Y`. The box projection of a picture has the same limit (`texbake::box_project`).
- A layout that turns its copies (`ring`, `radial`) gives the turn from the axes of the chart. There the
  direction of a copy says where it is on the ring: an arrow on a `ring` points outward, and an upright
  arrow would point outward at one copy only.

The place of the mark, `@ (u, v)`, does not depend on the turn (`evaluator._upright`,
`relief::upright`). The consumers of a mark are:

**The shape** is the value that stands before `on`: any flat region (§9.5), in any spelling.

```aitna
annulus(0.1, 0.2) on f @ center                     # a call
(disc(0.2) ∖ quad(0.1)) on f @ (30%, 50%)           # an expression, in parentheses
(quad(0.4, 0.2) |> round(0.05) |> rotz(30°)) on f   # a pipe, in parentheses
gasket on f @ center                                # a name from `let`
ring(count: 6, radius: 0.3) on f of { badge(0.05) }    # a `fn`, in a layout
```

- *The plane.* `on` puts the plane `z = 0` of the shape on the face, with the upright axes `x` and
  `y` above. `x × y = n̂`, so the shape is not mirrored when you look at the
  face from outside. A shape that leaves that plane is `E-CAP`. The origin of the shape goes
  to the anchor: `disc(r) |> move((d, 0, 0))` lies `d` metres beside it.
- *The region* `R ⊂ ℝ²` has an exact outline (§3.4): each `disc`, `quad`, `ngon`, `polygon`,
  `annulus`, `sector` and `fill`, moved, turned, scaled, mirrored or rounded, a flat `hull`,
  and `∪`, `∩`, `∖`, `weld` and a group of these. `offset`, and `weld` with a `fillet:`, have
  none and are `E-CAP`. An empty `R` is `E-CAP`. The boundary of `R` is the set of points with
  `R` on ONE side, so two shapes that share an edge have no line between them.
- *The footprint coordinate* of a point of the face is its place in the frame of the shape:
  metres from the centre of the box of the shape, before an outer `move` and `rotz`. A picture
  or a pattern in the mark reads this coordinate, so it turns with the shape. A layout turns the
  whole shape about the anchor.
- *A name that is no shape.* A Path is `E-SORT` (it has no inside: `fill(…)`), and so is a
  Solid. `q |> rotz(a) on f` is `E-ARG`, because there the `on` belongs to `rotz(a)` alone.

Its consumers are:

- **`emboss <mark> depth:d [with:m]`** — raise: conform-lift → offset `+d` along
  `n̂` → boolean `∪` into the host part. **`engrave`** — recess, via `∖`.
  A relief is **constructive** (it edits the host part's mesh) and a **topology
  change** — `depth` reading an animated param is `E-ANIM`.
- **`finish <inst>.<part> with:m`** paints the part `<part>` of an instance, or of each copy of an array.
  If the text shows what `<inst>` builds and it has no such part, the statement is `E-NAME`, and the
  message lists the parts. `<part>` can be a path, `finish desk.lamp.lid with:m`: a part of a part. An array
  on the path stands for each of its copies. The target on the wire is `["subpart", inst, "lamp__lid"]`.
- **`finish <mark> with:m`** — dispatches on whether the mark is RAISED:
  - *raised* (some `emboss`/`engrave` targets it): paints the RELIEF's faces,
    resolved by the relief solid's **boolean provenance** (prov ids are a pure
    function of the relief statement's source span, so the material pass and the
    realize pass agree without sharing objects; seat-independent — a mark on an
    `attach`ed host paints correctly).
  - *un-raised*: a **flush painted DECAL** — the material shows on the points of the
    host face that the shape covers, *no geometry*. The mask is a function of ONE 2-D
    coordinate, the DEVELOPMENT of the face: a flat face is its own development, and
    the wall of a cylinder of radius `r` unrolls to `(r·θ, height)`. A point is in the
    mark when `d(x, y) > 0`, with `d` the signed distance from its footprint coordinate
    to the outline (`outline2.distance`). So the edge is as sharp as a pixel or a texel,
    the triangles of the face do not matter, and a mark can lie across the back of a
    wall. The decal mixes OVER
    the host face's CURRENT material (a prior finish, bare clay, or an earlier
    decal — stacked decals layer in source order). Where the mask is 1 the
    decal covers EACH channel of the base: colour, metal, roughness, light and
    bump. Where the mask is 0 the base shows through unchanged. `alpha: a` of the material
    multiplies the mask by `a`, so `alpha: 0` paints nothing. `a` can be a Texture, whose value
    is its luminance, held to 0…1. On any other target a Texture there is `E-SORT`. The host is a flat
    face, a flat cap, the wall of a cylinder, a cone or a sphere, or `tubular on` a body. Another host is
    `E-CAP`, as it is for a relief. `finish` and a relief are thus **orthogonal
    consumers of one element** — raised wins, so a decal is strictly the
    un-raised path. A mark whose box lies on no triangle of the host is `W-FINISH-EMPTY`, in
    the review and in an export. A mark of `∅`, and a layout with no copy, paint nothing with
    no message. A `finish` of a layout of SOLIDS on a face is `E-SORT`.
  - *A decal on a part of an instance or of a copy*, `disc(r) on (planar(…) on wings.panel)`, is the decal
    that the shape of the copy could write on that part, with the pose of the copy: its `@ (u, v)` and its turn
    come from the part in the frame of the copy, and the copy of a `mirror` has the mirror image. The path can
    go through more than one level, and an array on the path stands for each of its copies. On the whole of an
    instance, `… on wing`, the face is that of all its parts together, as for an `attach`. The wire holds one
    finish for each part. A relief needs a part of the shape itself: `emboss` of such a mark is `E-PORT-MISSING`.

**A mark on a cone, a sphere or the sides of a body is a sticker.** Such a face has no one plane for all marks, so each
anchor `p` has its own. Let `n̂` be the outward normal at `p`, `x̂` the tangent `t̂_u` of the chart and
`ŷ = n̂ × x̂`. A point `(x, y)` of the shape, in metres, goes to

    E(x, y) = the end of the geodesic from p in the direction x·x̂ + y·ŷ, of length √(x² + y²)

(`chart.sticker_chart`, `chart::Sticker`). So each length from the anchor is exact, and the shape is
never mirrored. On a flat face and on a cylinder wall the development is this same map.

- *A cone* unrolls to a wedge, so a mark there keeps each length and each angle. With `k = |dr| / l` the
  sine of the half angle and `ρ₀ = r / k` the way from `p` to the tip, the point at the way `ρ` from the tip and
  the angle `ψ` in the wedge is at the angle `ψ / k` about the axis.
- *A sphere* of radius `R`: the angle at the centre is `d / R`, `d = √(x² + y²)`. A length ACROSS the geodesic
  shrinks by `sin(d/R) / (d/R)`, which is 0.96 for a mark of radius `R / 2`.
- *A swept tube* (`tubular on` a `sweep`, an `extrude` or a `prism`): `t̂_u` runs round the section. With `s` metres along the rail and `y` metres round the
  section, a length on the wall is `dℓ² = f² ds² + dy²`, where `f = 1 − κ(s)·p` is the length of the wall for one metre of the
  rail, `κ` the curvature of the rail and `p` the point of the section. The geodesic at the angle `φ` to the rail obeys
  `ds/dℓ = cos φ / f`, `dy/dℓ = sin φ`, `dφ/dℓ = (∂f/∂y / f)·cos φ`, and both kernels follow it with the same steps of
  Runge and Kutta (`chart._tube_sticker`, `tube.rs`). On a straight tube `f = 1`, so the map is that of a cylinder wall.
- *A loft* (`tubular on` a `loft`): the canonical mesh of its wall, laid flat about the anchor. Each triangle
  keeps its size and turns about the edge that it has in common with the triangle before it, in the order of the
  distance from the anchor (`net.py`, `net.rs`). On flat sides the map is exact. On a curved wall it has the accuracy of the
  mesh.
- *A mark over a corner folds.* Each part of it lies on its own side, and a length across the corner is measured on the
  surface. `tubular(direction: d) on s` gives the anchor from one side, and the mark can still go over its edge. A relief goes round the
  corner too: next to the corner its floor is in the mitre, the plane between the two sides. On each side the floor is flat and has
  the depth of the mark. A relief that is too shallow to clear a sharp edge is `E-CAP`, and the message gives the
  depth that is enough.
- *A mark beside a miter keeps its shape.* On the leg of a sweep next to a sharp corner, the line of one `v` leans into the
  plane of the miter ("A corner of the rail"), and the leg unrolls to a plane all the same. So a mark there keeps its
  lengths and its angles (`_run_lean`, `tube.rs::Run`).
- *A mark that meets itself* is `E-CAP`: one that reaches `π·R` on a sphere, the ray opposite the anchor
  on a cone, or half of the way round a body. So is a mark on a tube over a corner of the rail (a turn of more than
  0.35 rad at one point, and each corner of a sweep with `corner: pivot`). The message gives the reach that fits.
- *The edge of the face.* A decal stops there. A relief that goes past it is `E-CAP`, because there is no
  surface to raise. The seam of the chart has no effect.
- *Marks that overlap* add as on a flat face, in the plane of the mark in the middle. A row whose marks overlap
  in a chain further than half the reach of that plane is `E-CAP`.
- *A layout* gives the anchors with its own rule for a face that is not metric (§3.8), so `gap:` is `E-CAP` and
  `spread:` is the word.

**Laws.**
- *Chart against the ORIGINAL host*: every mark's chart is taken on the
  analytic pre-relief host (the evaluator's binding cache keeps the original
  value; only the realized part is wrapped) — a mark's `@ (u,v)` placement
  never shifts because other marks exist.
- *DISTRIBUTION reuses the mount combinators*: a mark's `@` anchor accepts a
  layout (`linear`/`grid`/`ring`/`radial`) as well as a point — laid in the
  mark's OWN chart via the same `_chart_layout` that mounts parts on a surface,
  so no new syntax. The mark then carries N anchors; each consumer instantiates
  per anchor — `emboss`/`engrave` emit one relief per anchor (all sharing the
  statement span, so `finish <mark>` paints every copy and the REGION law
  composes them), and a flush `finish` paints one decal per anchor. Each consumer
  distributes on each host: a flat face, a cap, the wall of a cylinder, a cone or a sphere, and `tubular on` a body.
  Where two marks of one layout overlap, the later one gives the footprint
  coordinate.
- *ADDITIVE HEIGHT — the REGION law (fully declarative, order-independent)*:
  marks on a face form a HEIGHT FIELD — the surface height at a point is the
  SUM of the signed depths of every mark whose footprint contains it, for
  ARBITRARY overlap topology. Interacting marks are realized through the exact
  2-D ARRANGEMENT of their footprint outlines (every distinct overlap
  intersection is its own region): nested marks stack (a button on a pedestal
  rises by both), STRADDLING marks compose (each partial-overlap cell gets its
  own summed height with crisp step walls), and an emboss cancelling an
  engrave of equal depth leaves the overlap EXACTLY FLAT. A whole interaction
  group realizes as at most two watertight solids — the net-raised cells (one
  ∪) and the net-cut cells (one ∖) — with explicit step walls between cells,
  so no boolean ever runs between cells. At a mixed raised|cut boundary the
  two solids' walls coincide EXACTLY; the exact solver resolves overlapping
  coplanar faces (fuzz-verified — a lateral ε offset was tried and rejected:
  offsetting a concave cut region self-intersects the cutter). The ε/sagitta
  transversality rule stays where it is load-bearing: the VERTICAL base sink.
  STATEMENT ORDER IS IRRELEVANT: the arrangement is keyed on geometry alone.
  Two refusals remain: outlines that RUN TOGETHER — one stays within the
  COINCIDENCE BAND of the other along the WHOLE stretch over which the two pair
  up (degenerate step walls — inset one; identical outlines instead MERGE,
  depths summing), and overlapping marks declared through DIFFERENT selector
  spellings on a curved host (exact only on a shared chart or a flat face —
  bind one `surface` handle and put the marks on it). The relation is decided in
  CLOSED FORM, never from probe points: the pairing stretch of two edges is the
  overlap of their projections and the offset across it is affine, so its two
  ends bound it; an edge pairs with a rim, and a rim with a rim, over its whole
  length. Two outlines that CROSS transversally are not coincident at any
  crossing angle — they build into stepped regions. Two footprints in
  non-parallel planes carry no 2-D relation: clear of each other's tangent slab
  they are disjoint, and otherwise they interact, but they are never refused.
- *Face provenance of a region*: each arrangement cell's faces stamp to the
  MOST SPECIFIC contributing mark (smallest footprint area; walls stamp to the
  outline that made them) — `finish <mark>` paints the raised button, not the
  pedestal it stands on.
- *Host tier*: a host is a `metric=True` chart that is also finitely
  isometric (any flat face/cap and the cylinder wall), or a cone, a sphere or the
  sides of a body, with the map above. A charted host with no such map (a
  `revolve`) is refused at build (`E-CAP`) — no silently sheared marks.
- *Transversality (ε-sink)*: the realized host is a CHORDAL mesh lying up to a
  sagitta below the analytic surface — the relief base sinks by
  (2·sagitta + ε) and an engrave cutter protrudes the same, so every boolean
  contact is transversal, never tangent/coplanar-degenerate. ε derives from the
  SINGLE-SOURCE coincidence epsilon (`geo.COINCIDENCE_EPS_FRAC` × the mark's
  span, plus a depth-relative boolean margin). A flush seat takes no such step: a
  backend shows the two faces of an `attach` in one plane, exactly as the IR has them.
- *Seats ride the relief*: a face-chart frame sampled AFTER relief is applied —
  an `attach` seat, a joint anchor, `@ center`, a layout/scatter frame — lands
  on the RELIEVED surface: inside an embossed mark's footprint the frame rises
  by its depth, inside an engraved one it sinks, outside it is untouched. So a
  chain attached over a mark stays flush with the geometry the boolean actually
  produced (nothing buries by the relief height or floats over a recess). Frames
  sampled DURING part-expression evaluation (before the relief pass) see the
  original surface — which is also why mark charts themselves stay
  original-host. Membership is exact on flat hosts, sagitta-tolerant on curved
  ones; nested footprints SUM (the additive-height law above), so a seat on a
  stacked pedestal rides the whole stack.
- *Mirror*: `χ_S.transformed` re-derives `t̂_v = n̂ × t̂_u` under a reflecting
  transform (§3.2.1), so a mark under `mirror` re-embeds in a right-handed
  frame and never mirror-images (text/logos stay readable on both sides; author
  the mirrored variant explicitly if chirality should flip).
- *Solid hosts only*: relief booleans against an open shell are the exact-solver
  degenerate class — a Surface-sort host part is `E-CAP`.

---

## 4. Binding-form contract (decided structurally, not by type)

| Form | Legal RHS sort | Emitted | In Γ as | Extra rule |
|---|---|---|---|---|
| `let x [: T] = e` | any | no | `let` | RHS sort must match `: T` if given |
| `fn f(a:T,…): R = e` | — | no | `fn` | every param annotated, and `a: T = d` gives a default (§4.3); body : `R`. `e` is an expr OR a block `{ (let\|fn)* result e' }` — locals then `result <expr>`; shape-level stmts (`part`/`emit`/`anchor`/`surface`/`joint`/`attach`) are rejected inside (a fn denotes a value, not a node — emit stays shape-scoped). `result` is reserved only inside a block body. Closures share the same block grammar. |
| `part x = e` | a Solid, a Surface, or a `Group` of them; each other known sort is E-SORT, but a Path is W-PATH-PART and a FrameSet W-FRAMESET-PART | **yes** | `part` | identity node |
| `param x: K in D = v` | — | no | `param` | `K` a param kind; `D` a domain; `v ∈ D` |
| `param x: S in <o₁, …> = oₖ` | — | no | `param` | a pick: `S ∈ {Material, Vec3, Solid, Shape}`, each `oᵢ : S` (§4.2) |
| `where pred` | `Bool` | no | — | pred over params/lets only |
| `anchor x = e` | `Frame`/`Path`/`Surface` | no | `anchor` | value sort ∈ {Frame,Path,Surface} |
| `surface x = e` | `Surface` | no | `surface` | RHS is `planar on S …`/`X.front`/`group […]` |
| `joint x = hinge/slide …` | — | (the attached part emits) | `joint` | declares its freed DOF `param` |
| `emit […]` / `emit (e)` | — | overrides | — | names must be parts |

A **bare assignment** `x = e` (no `let`/`fn`/`part`/role keyword) is an error
(brief §16.3). `group […]` typed as `Solid` is an error (§6); `union`/`∪` typed as
`Group` is an error.

### 4.1 Modules (`import`)

A source **file is a module**. Its EXPORT surface is exactly its own top-level
bindings of an exportable form — `let`, `fn`, `shape` (the `EXPORTABLE` set);
nothing else, and nothing transitive.

```
import "P" as a            -- bind module-alias `a`
import std "M" as a        -- the same, for the module `M` of the standard library
```

- **Resolution.** `P` is a path RELATIVE to the importing file's directory; a
  missing `.aitna` suffix is implied. `load(P)` parses the target and
  recursively resolves ITS imports. The load is memoised by absolute path (a
  diamond loads once) and guarded by the active resolution chain (a cycle is
  rejected, not diverged).
- **The standard library** (S6). `M` is the NAME of a module, and not a path. The library is
  versioned with the language and ships in each kernel, so the import gives the same module
  from each file and under each import root. With no `as`, the alias is `M`. The path of the
  module in a `source_ref` is `/@std/M.aitna`. A library module imports a sibling by its name.
  A name that the library does not have is `E-IMPORT`, and the text lists the modules. An
  `E-NAME` for a name that the library exports gives the import line and the full name.
- **Member access.** `a.m` is well-typed iff `m ∈ exports(P)`; its type is the
  exported binding's type (`fn` → its arrow, `shape` → instanceable `Group`,
  `let` → its value sort). `a.m` may be CALLED both with parens (`a.m(x,y)`) and
  by juxtaposition (`a.m x y`), identically to a local `fn`. A bare `a.m` with
  no args is the member's value.
- **No re-export.** `exports(P)` is P's own top-level bindings only; an alias
  bound by P's own `import` is private to P. The module surface is therefore
  decidable from P alone.
- **Closure semantics.** An imported `fn`'s body evaluates in ITS module's
  scope (it closes over its own siblings), not the importer's — arguments are
  still evaluated at the call site. (This is the general closure rule; for a
  same-file fn the two scopes coincide.)
- **Checks.** A use of `alias.member` gets each check that the same use of a local
  name gets: the kind of the thing (`E-CALL`), the arguments (`E-ARG`), their sorts
  and the sort of the result (`E-SORT`), the domain of a param (`E-CONSTR`).
- **Errors.** Unknown member → `E-NAME` (names the export surface). Missing
  file, parse failure of the target, or an import cycle → `E-IMPORT`. An
  imported module that is itself invalid surfaces one `E-IMPORT` at the import
  site (transitive validity).

`import` resolution is a pure source→source operation (parse + path math only),
shared by the checker and the evaluator so both agree on resolution and cycles.
It makes ZERO semantic decisions about geometry — it only binds names — so it is
a candidate for the trusted-but-tested layer, not the proof core.

### 4.2 A param that picks a named thing

    param handle: Solid in <knob, lever> = knob

**Meaning.** Let `P[x := o]` be the program `P` in which each read of the pick `x` in its shape is
the option `o`. A build of `P` with the option `o` is a build of `P[x := o]`. There is no value of a
new sort, so each rule of this document applies to `P[x := o]` as it is written. The implementation is
one pass on the AST before the checker and the evaluator (`aitna/picks.py`, `picks.rs`).

- **Options.** An option is a name, a member of an import, or a call. It reads the names of the shape
  that declares the pick, its other params included. It must not read the pick itself, also not through a
  `let` (`E-CONSTR`). The name of an option is its text (grammar §3.1), and two options have two names.
- **Every option is checked.** The checker checks `P[x := o]` for each pick `x` and each option `o`, with
  the default of each other pick. An error that only some options have begins with ``with `x` = `o`: ``.
  The pairs of two picks are not checked, except for a pair that an instance in the program names.
- **Ports.** If the shape reads the port `q` of a part that is the pick, each option has the port `q`.
  Else the rule is `E-PORT-MISSING`, and its text names the option and the port.
- **Instances.** In `s(x: e)`, `e` is the NAME of an option of the pick `x` of `s`. An importer writes the
  member, `m.lever` for the option `lever` of a shape in `m`. The bare name `lever` is legal too, if it has no
  value at the call. If it has one, and it is not the value of the option, the call is `E-CONSTR`: the name
  would stand for two things. An outer pick can go on (`s(x: y)`), because the substitution of `y` comes
  first; each option of `y` must then name an option of `x`. A value that the program computes (a closure
  binder, a `fn` parameter) is not a name: `E-CONSTR`.
- **Operators.** There is no rule of its own for an operator on a pick: `x + e` is legal when `o + e` is.
  Only `animate x` is refused (`E-ANIM`), because a pick has no value between two options.
- **Local names.** An option keeps the meaning that it has in the scope of its shape. A closure binder, a
  block `let` or a `fn` parameter with the name of the option does not capture it.
- **A value from outside** (`--params`, `params_json`) is the name of an option, as a string. A number or an
  unknown name stops the build, and the message lists the names.
- **Interface.** The IR lists the names (asset IR, `params`). An instance in the IR has the name of its
  shape, and not of the chosen option.

---

### 4.3 The default value of a `fn` param

    fn walnut(trunk: Frame = along_x, r: ratio = 0.5): Material = …

**Meaning.** A call `f(…)` that leaves out the params `p, q, …` is the body of `f` with `p := d_p`,
`q := d_q`, …, where `d_p` is the default of `p`. A default is an expression in the scope of the body of
`f`: it reads each param of `f`, in any order, and each name around `f`. It does not read a name of the
caller. A `param` of a shape has the same rule. There is no value of a new sort, and the IR does not change.

- **A bare name.** The name of a `fn` where a value is wanted is the call with no arguments, if each param
  has a default. A `fn` with no params is one of these. If a param has none, the name is `E-ARG`, and the
  message shows the call. A `fn` is not a value, so a bare name is the function itself in one place only:
  at the right side of a pipe, `x |> f` is `f(x)`.
- **An import.** `m.f` and `m.f(…)` have the same rules, and a default reads the names of `m`.
- **A missing argument.** A call that leaves out a param with no default is `E-ARG`, and it names the param.
- **Where a fault is reported.** At the `fn`, also when no call uses the default: an unknown name
  (`E-NAME`), a value that has no meaning for the sort of the param (`E-SORT`: a `Solid` for a
  `distance`), and defaults that read each other in a circle (`E-CONSTR`).

The implementation is one pass on the AST after the picks and before the checker and the evaluator
(`aitna/fn_defaults.py`, `fn_defaults.rs`). It writes a variant of the `fn` beside the `fn`:
`f‹0›(a) = { let b = d_b  result … }` for a call that gives param 0 only.

### 4.4 `loadout`: a named set of values for the params

    loadout scout = [leg_length = 1.4, livery = glacier]

**Meaning.** Let `s` be a shape with the params `p₁ … pₖ` and their defaults `d₁ … dₖ`. A `loadout` names a partial map `L` from the params
to constants. Its model is the build of `s` with `pᵢ = L(pᵢ)` where `L` has a value, and with `pᵢ = dᵢ` elsewhere. So a loadout is ONE model, and
it does not depend on what a caller showed before. The statement itself changes no build: each build has the values that its caller gives.

- **An entry** is `param = value`, and the param is one of the same shape (`E-NAME`). An entry with no value, or with `over`, is `E-ARG`, and so
  is a second entry for one param.
- **A value is a constant:** it reads no param of the shape, also not through a `let` or a `fn` (`E-ARG`). It has the sort of the param
  (`E-SORT`) and lies in its domain (`E-ARG`). A `count` and an `index` take a whole number from 0 up.
- **A pick** (§4.2) takes the NAME of an option.
- **Names.** Two loadouts of a shape have two names. `default` is the build with no value, and `all` is the word of the tools for each loadout,
  so no loadout takes those names (`E-NAME`).
- **The IR** has the map in `loadouts`, in the form that a build takes from outside. An entry that a caller adds goes on top.
- **The review** takes each loadout as a model of its own, beside the model that it is asked for (`review/options.rs`). A GLB of a loadout has the name in
  `asset.extras.aitna_loadout`, when its values are exactly those of the loadout.
- No loadout takes the values of another, and an instance cannot ask for a loadout of its shape.

(`checker.py::check_loadout`, `sem.rs::check_loadout`, `evaluator.py::shape_loadouts`, `compile.rs::shape_loadouts`.)

---

## 5. DOF accounting (`attach`, `hinge`, `slide`, surface mate)

For `attach B to:a [by:B.anchor] …`, let `d = dim(typeof(a))`. The checker
requires **exactly `d` residual DOF accounted for**. The rule is over the
VALUE you attach to, not the source geometry it may have come from: `attach`
consumes a `Frame` (rigid seat) or a `Surface` (surface seat with `at:/roll:`),
while `joint` consumes a `Frame` or a raw `Path`. A raw `Path` is therefore
articulated-only; if you want a STATIC seat "on a path", first SAMPLE a
`Frame` from it (`path @ t`) and attach to THAT:

```
attach valve to:(spine @ 0.5)          -- static seat on a Frame DERIVED from a Path
joint spin = hinge valve to:(spine @ 0.5) -> a: angle in 0..tau = 0
joint run  = travel cart  to:spine -> s: ratio in 0..1 = 0.25
```

`surf @ (u,v)` is the exact surface analogue: the raw `Surface` is a 2-D seating
domain (`attach … to:surf at:(u,v) roll:θ`, with `roll:` optional only when
`at:(u,v)` is fully pinned and then defaulting to `0`; `… on surf`), while the sampled
`Frame` value `surf @ (u,v)` can be consumed directly by either `attach` or a
joint. With that in mind:

```
d = 0  (Frame anchor)   : attach B to:a                       — complete, no DOF clause
d = 1  (Axis/Path anchor): MUST be articulated with `-> name: kind in D = v` —
                          a hinge/spin over an Axis, a slide/travel over a Path
                          (a bare `attach` over either is an ERROR)
d = 3  (Surface anchor) : at:(u,v) roll:θ   — each of u,v,θ either pinned (a number)
                          or a declared `param`; if `u,v` are both pinned then
                          omitted `roll:` defaults to `0`; otherwise a missing
                          axis is an ERROR
```

### A coupled driver reads params and lets, never another joint's DOF name

A joint declares its DOF in a namespace of its own: the DOF name is not a value
binding. A coupled DOF (`-> d = <expr>`) is an expression over the shape's
`param`s and `let`s, so its driver must resolve there. A driver that names
another joint's DOF resolves to nothing at build time; the checker refuses it
with **E-DOF-DRIVER** and names the repair — bind the value under a `param` and
couple BOTH joints to that param:

```
param slew: angle in 0..tau = 0                     -- the one driver
joint turn   = hinge mast to:ax          -> mast_angle = slew
joint follow = hinge jib  on turn to:ax  -> jib_angle  = slew
```

The rule holds for each expression of the shape, not only for a driver. A part that
reads a DOF name (`part post = cyl(1, 2 + q)`) is **E-DOF-DRIVER** too, and the repair is
the same param. An argument of a `fn` that has the same name hides the DOF name.

The refusal is a CHECK-time rule. The evaluator keeps its own guard: a DOF
expression it cannot evaluate freezes the joint at rest and records an
`eval_skips` row on the IR wire. That guard is now defensive — the checker refuses the
one spelling that reached it from source.

### DOF units by sort (slide / travel)

A translational DOF's NUMERIC KIND picks its units — the same sort-keyed move as
`surf @ (u,v)` fractional coordinates vs absolute anchors:

```
ratio             → FRACTION of the anchor's extent (0 → 1 = the whole rail /
                    the whole path arc)
distance | length → ABSOLUTE units along the axis / arc
undecidable       → historic default (slide: absolute, travel: fraction) + W-DOF-UNITS
```

The kind is read from the DOF annotation (independent form), else inferred from
the coupled expression's numeric-kind arithmetic (a bare driver param carries its
kind; unitless literals coerce, so `drive + 0.02` stays ratio; ratio × distance
is a distance; distance / distance is a ratio; a count times a number is a plain
number, §3.4). An annotation of a `let` and the result kind of a `fn` are read too, in the shape, in the
file and in an import: `-> s = reach(drive)` with `fn reach(a: ratio): length`. The case of a kind has no
meaning there. Anything opaque — a `fn` with no result kind, mixed kinds — is undecidable. On a `hinge`, a
length over a plain number is undecidable too, because the number can be a radius (`-> a = rope / 0.03`);
each other `distance` or `length` there is E-DOF. The decider is SINGLE-SOURCED (`aitna.units`), consumed
by both the checker's W-DOF-UNITS and the evaluator, so the warning and the
behavior cannot disagree. Scaling happens at the joint-row source (fraction
slides multiply by |axis|; absolute travels divide by arc length), so
`dof_values`, rest poses, keyframes, export, and the instancing slide-rescale
(§3.2 — a fraction times a rescaled rail IS the rescaled distance) all inherit
it with no per-site cases.

The rest value, the DOMAIN of the joint and the range of an `animate` line that
names the joint take the SAME factor (AF-395). On the wire all three are in the unit
of the motion: metres for a `slide`, radians for a `hinge`, the arc-length fraction
for a `travel`. A `ratio` joint and the same joint written in its own unit are
therefore one joint: they have one clip, one pose slider and one reachable range in
the review. An instance with a scale stretches all three with the rail.

`spin` is PARSE-TIME SUGAR for a `hinge` whose DOF defaults to a full-turn cyclic
angle (`0..tau`) and which auto-adds `animate <dof> loop` when nothing else
animates it (a bare spin spins; the loop names the joint where `<dof>` also names
another thing, §9.3); downstream only ever sees `hinge`/`slide`.

`travel` is a fourth joint kind: a part moves **along a curve**. Its `to:` anchor
is a **Path** (`polyline`/`catmull`/`arc`/`elbow`, a `.rail`/`.spine`, any Framed
Path) — NOT a Frame/axis (E-DOF; for a straight axis use `slide`). Its DOF is an
**arc-length fraction** — a `ratio in 0..1` (0 = path start, 1 = end), the existing
[0,1] kind reused (no new vocabulary). Reparameterization-robust: resize the path
and the domain stays `0..1` (the path-DOF analogue of the derived `@`-anchors —
this is why it's a fraction, not a distance). At fraction t the part is posed onto
the point and the tangent of the EXACT curve, `path @ t` (§3.7.1), local **+Z aligned to the tangent**
(cyl/spine forward convention). An **open** path clamps t at the ends; a **closed**
path (first ≈ last point) **wraps** (t mod 1) and is reported `cyclic` — the travel
analogue of `spin`, so an instanced chain on a closed loop circulates off one
driver: `map count:n of { i -> link(t: phase + i/n) }`. The param of the link must accept
`phase + i/n`, which goes above 1: declare it with no domain, `param t: ratio = 0`, because
the closed path wraps the value and a domain refuses it (`E-CONSTR`). The realizer places a
travel follower **absolutely** on the curve (mesh parent-inverse = identity, not
the `T(-pivot)` offset-from-rest hinge/slide use), so its local origin rides the
sampled point. A `slide` whose anchor is an inherently curved path is steered to
`travel` (I-TRAVEL; a slide is one straight axis and won't trace a curve).
`cyclic`-for-travel is a GEOMETRY fact (is the path closed?), so only the
evaluator/manifest reports it — the geometry-free checker leaves it to eval.

**The pose of a travel rig.** The follower at the fraction `t` has the frame
`F(t) = T(P(t)) · R(Q) · R(track(R(Q)⁻¹ · P′(t)))`. `P(t)` and `P′(t)` are the point and
the tangent of the rail, `track` is the +Z-to-tangent rotation with its +Y toward world
+Z (`rigmath.track_z_y`), and `Q` is the rotation that the poses of the instance gave to
the rail. `Q` is the identity in the shape that declares the joint.

A pose `M` of the instance (a pipe, a stamper copy, an `attach` seat) moves the rail as
points. The things that the follower carries are in the frame `F`, so they do not take
`M`: they take the matrix `K` with `M · F(t) = F′(t) · K`. These things are the parts
that the joint owns, the child joints with their parts, the finish regions of those
parts, and the ports on them that a guest is mounted on.

- `M` is a rotation and a translation: `K` is the identity, and `Q′ = R(M) · Q`.
- `M` also has a uniform scale `s`: `K` is the scale `s`.
- `M` also has a reflection: `K = s · diag(−1, 1, 1)`, and `Q′` is the rotation that
  stays. `track` is symmetric in x, so the follower of the reflected rail is the
  reflected follower.
- `M` has a non-uniform scale: no one `K` is right on the whole rail. `Q` stays, and
  `K` is right at the rest pose. On a rail that is one straight line, that is every
  pose. On a rail that bends, the joint has `rail_uneven` on the wire and the review gives
  `W-RAIL-SCALE`.

So a posed instance shows, at each value of its DOFs, the image under `M` of the
instance with no pose. The non-uniform case holds this at the rest pose only.

A joint's `to:` anchor is dispatched by SORT (the D7 ladder — Frame → static
mate, **Axis → rotating**, **Path → translating**): a hinge/spin takes an
**Axis** (`axis (segment a b)` → pivot = midpoint, axis = b−a; a measured
`@ axis`; `frame.normal`/`.up`/`.right`), a slide takes a **Path** rail
(`segment a b` → pivot = midpoint, axis = the chord; a ratio DOF scales by its
length), and either takes a **Frame** (`frame`/`pivot`/`@center`/`path @ t`/
`surf @ (u,v)`). Crossing Axis→Path is the explicit `path(<axis>)` coercion —
never a silent subtype. A Frame
supplies **pivot = origin, axis = normal** (the default DOF axis). `frame.normal`/
`.up`/`.right` select a specific basis axis (each a 1-D directed line through the
origin). Where a VECTOR is needed, such a member gives its direction, a unit vector: `move(f.up * 0.1)`,
`f.normal.z`, `frame(normal: f.up)`. The value is the f64 lowering. So a **2-DOF construction on one part = two hinges sharing ONE frame**
(origin auto-shared, two orthogonal axes). `pivot (p) about:(v)` is sugar for
`frame origin:(p) normal:(v)`. Both build a Frame value — the renderer reads the
same `(pivot, axis)` from either anchor form.

Every freed DOF is **pinned** (literal/expr) or a **`param`**/derived expr — never
implicit (brief §3.8/§10). `hinge`/`slide` over a `Surface`/`Solid` anchor is a sort
error (only `Path`/`Frame`); a `Path` anchor without a joint is a "missing DOF param" error.

**Rest pose (brief §10) — THE ONE SEATING LAW.** A part's **seating relation seats
it**. `attach … to:<Frame>`, `joint … to:<…> by:<port>` and a bare
`joint … to:<Frame>` all mount through the **identical** Seat construction below.
The keyword says how many degrees of freedom survive, and nothing else: `attach`
is the static assembly relation, `joint` the articulated one, and converting one
into the other is a keyword change, not a placement change. A joint then frees its
DOF about pivot = the target frame's origin, axis = its normal, with the DOF zero
at the default — the SAME `(pivot, axis)` the pre-seat reading gave, so a part
authored at its own origin articulates exactly as before, after being placed.

An `inst.q` in a value reads the port `q` of the part or the `let` `inst`. If the text shows what `inst`
builds and it has no port `q`, the read is `E-PORT-MISSING`, and the message lists the ports. Plain geometry
has none, but a surface has its sides (`.front`, `.back`) and its named edges.

Four joint targets are **pivot geometry** and never seat. Each keeps the part
exactly where it was built:

| carve-out | why |
|---|---|
| a STACKED joint (`on <joint>`) | the parent joint places it; a second seat would fight it |
| an **Axis** target (`frame.normal`, `axis (segment …)`, `@ axis`) | a line has no face to press |
| a **Path** target, and every `travel` | `travel` follows a curve; it has no mount seat and no rotation sense |
| a target derived from the **subject itself** (`hinge rotor to:(rotor @ axis)`) | a part cannot seat onto its own face; the seat would be a self-edge in the parenting graph, the cyclic-ancestry refusal `attach` already makes |

The seat is a **denotational** fact (lowering), not a static check: the dispatch
reads the EVALUATED target's sort, so the checker cannot decide it and only
verifies the DOF is accounted for. A seating joint takes the same **host edge** in
the parenting graph an `attach` would, so its seat rides the host's final
placement; a part carries **exactly one seat**, and a second seating relation on
one part is refused (the `E-RESEAT` / `W-REL-OVERRIDE` class).

**Seat construction (the mating law).** The seat is ONE rigid matrix `M`,
dispatched on the RAW `by:` value (before anchor coercion — a `let`/anchor hop
does not change the classification, the value's tag does). The `no by:` row is the
row a bare `attach` AND a bare seating `joint` both take:

```
no by:                 M = mat(T)                       orient-out: B's local +Z
(attach OR joint)                                       aligns to T's outward normal
by:<Frame port S>      M = mat(T) · inv(mate(S))        MATE: the two faces press
(attach OR joint)      mate(S) = mat(S) · diag(1,−1,−1) together — normals ANTI-align,
                                                        `right` co-aligns, det(M)=+1
by:<axis | point>      the handle coerces to a frame    co-align seat (a shared line
                       (axis → normal at its pivot,     has no face to press)
                        point → +Z there)
```

**Attach subjects.** The subject is a **named part** or an **instance call**
(`attach beacon(dome_r:…) to:… by:foot`): an instance-call subject mints an
implicit part evaluated with its own args — auto-named after the shape head
(`beacon`, then `beacon_2`, … in statement order, skipping declared member
names; single-sourced in `relation_resolution.attach_subject_names` so the
checker and evaluator agree). The auto-name is an OUTPUT identity (parts,
IR, manifest), not a source binding — to address an instance from source
(`finish`, selector hosts, joint `on`), bind it: `part b = beacon(…)`. Each
anonymous attach is its own part, so repeated anonymous instances of one
shape coexist and never trip the single-seat law against each other.

**Joint-as-mount.** A hinge/spin/slide SEATS its subject through the SAME
construction an `attach` uses, on BOTH rungs — `attach ⊆ joint`, whole: a `by:`
slot takes the mate row, a bare `to:<Frame>` takes the orient-out row, and a
spinning turret is placed exactly like a static beacon either way. It then frees
the DOF about the target: pivot = its origin, axis = its outward normal. The seat
determines position and the axis LINE; the rotation SIGN is not recoverable
from two outward frames — it is a free authoring parameter: positive DOF is
the right-hand rule about the port's outward normal, and the bare `reversed`
flag picks the other sense. The sign rides the axis vector, so the §3.2.1
pseudovector law preserves a chosen sense through later mirrors/mates with no
driver negation. A `by:` mount onto a bare **Axis** target CO-aligns the line
(origins coincident — there is no face to press); the rest roll falls out of
both sides deriving their in-plane bases from the same canonical-transverse
rule, so same-direction axes seat by pure translation. A BARE joint onto an Axis
target is the other case and it does NOT seat — with no `by:` there is no second
frame to co-align, so the Axis is pivot geometry (the carve-out table above).
`travel` takes no `by:` (it follows a Path; it has no mount seat and no rotation
sense).

Both ports are authored **outward** (a foot's normal points out of the sole, a
deck's out of the deck); the mate anti-aligns them so the part sits on the
outward side of the target. `mate(S)` is a **π rotation about the port's
`right`** — two sign flips, `det = +1`. (Negating only the normal would be a
reflection: `det = −1`, a mirrored part, and every pseudovector joint axis
through it flipped.) Chart tangents make `t_u`/`right` an EVEN function of the
face normal, so exactly-opposed cardinal faces mate by **pure translation** —
"just press them together", zero silent rotation. Hand-built `frame … up:`
ports set their own in-plane basis; `up`/`right` ARE the rest-roll authoring,
and `roll:θ`/`flip` compose after the seat as a RH rotation about the
**target's** outward normal. `M` routes through the §3.2.1 law layer like any
rigid map (normals as covectors, joint axes as pseudovectors), so a mated
sub-shape's joints keep their sense with no driver negation.

**Seat inset — how deep the seated face sits.** The mate above puts the port's
frame ON the target frame. When the port names a FACE, and the consumer names
the host SURFACE, the seat also sinks into the host until the face's boundary
rests on it:

> **inset = max(0, max over `p ∈ ∂F` of `g(p)`)**

`F` is the seating face — the chart patch of the `Anchor(Surface)` region port
(`chart.surface_chart` of the port value / `chart::surface_chart`); `∂F` is its
boundary; `g(p)` is the signed distance from `p` to the host surface `H` along
`−n̂`, positive where `p` stands off the host and negative where it is inside the
material. `n̂` is the host chart's outward normal at the contact — the second
component of `Chart.sample(u, v)`. The seat matrix becomes

```
M = translate(−inset · n̂) · mat(T) · inv(mate(S))
```

An inset of exactly `0.0` returns `mat(T) · inv(mate(S))` untouched, so every
seat this law declines to deepen keeps the bytes it had before the law existed.

**Three conditions, all decided before any mesh exists.** The inset is 0 unless
all three hold:

1. **The `by:` port names a FLAT face** — `Chart.flat`, set by the planar chart
   constructors (`_flat_chart`, `_planar_on_solid`, `_planar_cut_chart`,
   `_cap_chart_from`). A port that names a frame, an axis or a point has no
   face: its `∂F` is the contact itself, where `g` is 0.
2. **The consumer names the host.** `attach` with `to:<Surface>
   at:(u,v)`, and the stamping family `<layout> … on S of { solid }`, both know
   `H`. A `to:(S @ (u,v))` target is a `Frame`, and a `Frame` carries no host,
   so it seats at zero inset; `place(<FrameSet>)` seats at zero inset for the
   same reason. A `joint` has no `at:` and refuses a Surface, so it always
   seats at zero inset.
3. **The host is a tier-1 analytic primitive** — `plane`, `cylinder`, `cone` or
   `sphere`, carried on `Chart.seat` — or a tier-2 `revolve` host that meets
   §5.4's gate. Every other host falls back to origin-at-frame, silently: an
   inset the IR cannot reproduce from the source alone is worse than no inset,
   because it breaks reproducibility rather than geometry.

**Four corners decide the maximum.** `F` is a rectangle in one plane, and on a
tier-1 host the solid that `H` bounds is convex on the side the face approaches.
The "distance down to a convex body along a fixed direction" is a convex
function of the start point, so `g` is convex over `F` and its maximum on `∂F`
sits on a corner. The law therefore evaluates `g` at exactly the four corners.

**The corner offsets.** `F`'s half-extents are `w_u = E_u / 2` and
`w_v = E_v / 2` of the port's own chart, which already carries any `@ (a..b,
c..d)` window (`_subrange` scales `E_u`/`E_v` by the window). The mate carries
`F`'s `right` onto the target's `right` and NEGATES its `up`, so for
`s_u, s_v ∈ {−1, +1}`:

```
X = s_u · w_u
Y = −(s_v · w_v)
x = X · (right · t̂_u) + Y · (up · t̂_u)
y = X · (right · t̂_v) + Y · (up · t̂_v)
```

`right` and `up` are the TARGET frame's, after `roll:`/`flip` and after a
layout's own in-plane turn, so the inset follows a rolled seat. `t̂_u` and `t̂_v`
are the host chart's tangents at the contact, unrolled — `Chart.sample(u, v)`'s
third and fourth components. The iteration order is `s_u` outer, `s_v` inner,
and the running maximum keeps the earlier value on a tie.

**`g` in closed form, per host.** `σ` is `+1.0` where the host curves AWAY from
the mounted face and `−1.0` for a bore (`facing:inward`). The arithmetic order
below is NORMATIVE: two back ends must agree bit-for-bit, so a back end that
re-associates one of these expressions diverges the wire.

```
plane                    g = 0.0

cylinder, radius R       d = R*R − x*x
                         d < 0 → no hit
                         g = σ * (R − sqrt(d))

sphere, radius R         d = R*R − (x*x + y*y)
                         d < 0 → no hit
                         g = σ * (R − sqrt(d))

cone, r0, dr = r1 − r0,  L = sqrt(h*h + dr*dr)
      height h, contact  A = (r0 + dr*v) + y*dr/L
      chart coord v      a = (h*h − dr*dr)/(h*h)
                         b = A*L/h
                         a == 0 → g = σ * (x*x/(2.0*b))   (b == 0 → no hit)
                         D = b*b − a*(x*x)
                         D < 0 → no hit
                         g = σ * ((b − sqrt(D))/a)
```

The cone form is the ray–cone intersection written in the contact frame; it
reduces to the cylinder sagitta at `dr = 0`, and `h*h − dr*dr` may be negative
(a cone flatter than 45°) without changing which root is the first hit.

**W1 and W2.** W1 refuses a port whose selector is a closed surface at
declaration (a closed surface has `∂F = ∅` and the maximum is undefined) — a
checker rule, already shipped. W2 keeps the rule usable where `F` overhangs `H`:
a corner whose ray along `−n̂` misses the host is DROPPED, and the sign of the
discriminant is the exact test — no epsilon and no search. When every corner
misses, the inset is 0 and the body seats origin-at-frame; a plate far wider
than the post it rests on therefore rests on it rather than sinking to the
silhouette.

**Scale and restriction.** `Chart.transformed` scales `E_u`/`E_v` by the single
factor `s = |mat · x̂|`; the host descriptor's lengths scale by the SAME `s`,
because `g` is homogeneous of degree 1 in the host lengths and the face offsets.
A restriction `S @ (a..b, c..d)` keeps the descriptor, except that a cone
re-parameterises onto the window (`r0 + dr·v0`, `dr·(v1−v0)`, `h·(v1−v0)`),
which leaves `g` invariant. A `.back` side handle keeps only the plane
descriptor: the far side of a curved host is inside the material and is not a
mountable analytic surface.

**Two rows named out loud.** A flat face on a CONCAVE host insets 0 — no
placement of a flat face inside a bore touches everywhere, so the rim buries and
`W-OVERLAP` reports the depth, which is the observable failure. A convex face
that CONFORMS to a concave host insets 0 as well, and the definition gives that
without a special case.

### 5.1 Relation resolution on one part

Relation resolution is defined per TARGET PART. There are two relation families:

- **static relation** — `attach`
- **articulated relation** — one or more `joint`s

`attach` and `joint` are therefore not a procedural "attach then animate" sequence;
they are ALTERNATIVE assembly relations over a part. A later declaration may replace
an earlier one only when doing so does not invalidate a live articulated structure.
A multi-DOF joint stack is a VALID composition, not an override.

| earlier | later | denotation | status |
|---|---|---|---|
| none | `attach p …` | static membership edge for `p` | valid |
| none | `joint … of p …` | articulated membership edge for `p` | valid |
| `attach p …` | `attach p …` | later static edge replaces earlier one | warning, later wins |
| `attach p …` | `joint … of p …` | articulated edge replaces earlier static one | warning, later wins |
| isolated `joint … of p …` | `attach p …` | static edge replaces the isolated articulated one | warning, later wins |
| `joint j1 of p …` | `joint j2 of p on j1 …` | articulated composition (`j2` rides `j1`) | valid |
| `joint j1 of p …` | `joint j2 of p …` sharing one frame / clearly forming a multi-DOF stack | articulated composition on one part | valid |
| live joint with dependents | later `attach p …` or replacement `joint … of p …` | would invalidate the articulated parent chain | error |

"live joint with dependents" means at least one of:

- another joint explicitly names it in `on <joint>`,
- it is already the parent of a resolved articulated subtree,
- replacing it would leave any `on`-edge dangling.

So:

- `attach p … ; joint … of p …` is AUTHOR-FORGIVING — the later joint survives and
  the earlier attach is dead code (warning),
- but a replacement that would strand articulated descendants is malformed (error).

### 5.2 Attach membership carry

`attach` is not just a one-shot seating transform. A surviving `attach` creates a
STATIC membership edge in the assembly graph:

```aitna
attach sensor to:bracket.mount
attach bracket to:wall.mount
```

Denotation:

- `sensor` is a child of `bracket`,
- `bracket` is a child of `wall`,
- the world pose of `sensor` is the composed world pose of `bracket` followed by
  `sensor`'s own seat transform.

The seat is **rigid**: the child rides the host's placement and orientation through an
ORTHONORMAL frame (the surface chart bases are normalized), so it never inherits the
host's scale or non-uniform deformation. A child attached to a host scaled `(1,1,3)`
moves to the scaled surface point but keeps its own proportions. (To stretch a whole
sub-assembly, scale it before attaching — `mod(...) |> scale (...)`; the scale bakes
into the assembly, then the pre-scaled whole is seated rigidly.)

So static attach composition is defined ACROSS DISTINCT target parts, not by
repeating `attach` on the same target part (that remains override per §5.1).

The parent named by an `attach` is the HOST PART the target is structurally
derived from, not the sampled coordinate/frame value in isolation. So:

- `surface top = planar on deck … ; attach hatch to:top at:(u,v)` makes `hatch`
  a child of `deck`
- `let seat: Frame = deck @ center ; attach hatch to:seat` makes `hatch` a child
  of `deck`
- `let mount: Frame = pivot seat.origin about:seat.normal ; attach hatch to:mount`
  keeps that same parent host when the rebuilt frame still traces back to one part
- attaching a helper-shape instance to `(shell @ center)` makes it a child of the
  caller's `shell` part

The rule is "follow the target back to its host part through one or more
surface/let/derived-frame/builtin-frame-rebuild hops." Membership is still
defined in the CALLER's assembly graph: for `attach tool to:arm.pad` the recorded
parent of `tool` is the instance `arm`, and no internal part of `arm` replaces it.

**A port carries.** An `anchor` read off an instance (`arm.pad`) is a place on ONE
part of that instance, and a member mounted there moves with that part:

- The anchor's own expression names the part, by the same walk as above
  (`anchor pad = planar(…) on tongue` names `tongue`). An anchor that forwards a
  port of a nested instance (`anchor pad = tip.pad`) is followed into that instance.
- When a joint inside the instance moves that part, the member rides that joint.
  The member may be a plain part, a rigged instance (its root joints nest under that
  joint), a bank that a distribution site lays on the port, or the subject of a
  joint of its own (that joint nests under it).
- When no joint inside the instance moves that part, or the anchor names no single
  part (a hand-built `frame(…)` of literals), the member moves with the instance as a
  whole.
- The walk goes from host to host and stops at the nearest joint, so a chain of
  mounts accumulates.

**A face carries a layout.** A part that is a layout on a face of one host part (a distribution
site, `aitna_asset_ir.md`, "Seat hosts") is a passenger of that host. The copies are laid on the
host as it is drawn. The seat of the host, from an `attach` or a seating joint, then takes them
along, and so does a joint that moves the host. A pipe after the layout is part of the drawing,
so it turns with the host. This holds for a layout on a layout, and for a host that is an
instance. An `attach` or a joint of the layout itself wins.

If a rebuilt target frame mixes evidence from MULTIPLE host parts, the attach is
malformed (`E-REL-AMBIG`): static membership needs one clear parent part.

If the target only traces back to a host through an OPAQUE user-defined function,
the relation stays non-membership and raises `W-REL-OPAQUE`: the author likely
meant structural carry, but user functions do not currently preserve attach
parentage.

This carry rule composes with articulated membership:

- a jointed host carries its attached static descendants,
- an attached host carries its own jointed descendants,
- an attached rigged subassembly rides the owning joint of its attached host (for a
  port of an instance: the joint that moves the part the port sits on). A joint whose
  subject IS the subassembly comes first: it moves the whole of it,
  with the subassembly's own root joints nested under that host joint.

The carry model is therefore one unified assembly graph with two edge kinds:

- static edge = `attach`
- articulated edge = `joint`

Only explicit `attach` / `joint` creates membership. Coordinate coincidence does
not:

- `move (other @ center)`
- literal matching coordinates
- a part expression that merely references another part's anchor/frame

may position geometry using another part, but do NOT create a carry edge.

Attach ancestry must be ACYCLIC. A surviving cycle such as:

```aitna
attach a to:(b @ center)
attach b to:(a @ center)
```

is malformed (`E-REL-CYCLE`): static membership is a parent relation, not a
constraint system.

### 5.3 Attach distributes over a stamp

When the target of an `attach` is a **stamped** part — a `Group` produced by a
stamper (`mirror`/`ring`/`radial`/`linear`/`grid`/`chain`; §3.5) whose body is a
rigged sub-shape — the seat does **not** apply once to the whole group (which
would collapse every copy onto one anchor). It **distributes**: each copy is
seated independently, its seat being the base seat *conjugated through that
copy's stamp map*.

Let `Mᵢ` be copy *i*'s stamp map (the placement transform the stamper gave it:
a reflection for `mirror`, a rotation for `ring`/`radial`, a translation for
`linear`/`grid`, a rotation+translation for `chain`) and let `S` be the base
seat (`typeof(a)`-frame ← source frame; §5). Copy *i* is seated by

```
Tᵢ = Mᵢ · S · Mᵢ⁻¹                    (conjugation through the stamp map)
```

so one statement seats the whole family — `attach legs to:(F)` on
`mirror of {leg}` puts copy 0 at `F` and copy 1 at `F` reflected across the
mirror plane (left+right from one line); a `ring` of bolts lifts **each** bolt
onto the target at its own ring angle. Conjugation **preserves determinant**, so
every `Tᵢ` is a proper isometry even when `Mᵢ` reflects — the reflection's
direction laws (pivots reflected, hinge axes pseudovector-preserved; §3.2.1)
are applied once at the stamp step and survive distribution unchanged. Stamps
also survive a later pipeline pose `A` (rebased `Mᵢ → A·Mᵢ·A⁻¹`, so the group
still distributes after `mirror of {…} |> move …`); the conjugation uses a TRUE
matrix inverse because a rebased stamp stops being orthogonal the moment `A`
carries non-uniform scale. The rebase means the stamp GEOMETRY rides the pose —
a mirror plane moved along its own normal reflects the twin about the MOVED
plane (only a pose the stamp commutes with, e.g. a move within the mirror
plane, leaves the mated result byte-identical to the unmoved group). A
FRAME-PLACED family (§7.1 — the closure consumes its `Frame` binder and places
each copy itself) has identity stamp maps, so a per-copy `by:` port seat cannot
separate its copies: that spelling is an ERROR (seat the family rigidly with a
plain `attach`, or fold the seat offset into the closure placement).

**`by:` source = the subject's own anchor.** The base seat `S` takes its
**source** frame from `by:` (§5). A bare `by:hip` resolves ONLY in the
subject's port record (never the enclosing scope — a subject without the port
errors, listing its actual ports). On a distributed subject each copy carries
its own namespaced, posed anchor (`i__hip`); the seat recovers the copy's
pre-stamp handle through `Mᵢ⁻¹` and seats THAT — so each copy's HANDLE (not
its local origin) lands on the target: `attach legs by:hip to:(body_side)`
mates every leg by its own hip. A non-`frame` anchor coerces to a seat frame
(an `axis` → frame at its pivot with the axis as normal; a point → frame there
facing `+Z`).

**Provenance.** The seat is baked per copy (it takes no whole-group seat matrix),
and each copy's **root part** — one with no internal `attach` to a sibling within
the sub-shape — records `attach_parent = the host part`. So the flat rig/IR
shows every distributed copy riding its host directly (`legs::0__shin → body`),
not merely the instance carrying the seat. This is the §5.2 carry rule applied
per copy.

### 5.4 Seat inset — tier 2 (revolve hosts)

Tier 1 (§5, "Seat inset") gives `g` a closed form on four analytic hosts. Tier 2
extends the SAME law to a `revolve` host: the same seating face `F`, the same
four corners, the same `inset = max(0, max over ∂F of g)`, the same
`M = translate(−inset·n̂) · mat(T) · inv(mate(S))`, the same W1 and W2. §5's
conditions 1 and 2, its corner offsets `(x, y)`, its `s_u`-outer/`s_v`-inner
iteration and its tie rule all hold unchanged. This section replaces only
condition 3 and the closed forms under it.

Implementations: `aitna/bpy/chart.py` (`_revolve_seat`, `seat_inset`) and
`rust/aitna-core/src/seat.rs` (`SeatHost::Revolve`, `seat_inset`). The
arithmetic order below is NORMATIVE — two front ends must agree bit-for-bit, so
a front end that re-associates one of these expressions diverges the wire.

**The axial-plane gate.** A `revolve` host reaches tier 2 only when its profile
lies in the `+x` half of the `xz` plane. The condition is EXACT and takes no
epsilon: after the profile's carried transform is baked into the pieces (§3.7.1,
"Baking a transform into the pieces"), every stored coefficient of every piece
has a `y` component of exactly `0.0`, and every piece's exact `x` range
(§3.7.1, "Extremes of a linear functional", with `n = x̂`) has a lower bound
`≥ 0.0`. The coefficients tested are `a`/`b` of a `Line`, `centre`/`û`/`v̂` of an
`Arc`, `p0`/`p1`/`p2` of a `QuadBez`, and `c0`/`c1`/`c2`/`c3`/`end` of a
`Cubic`.

The gate is what makes the meridian EXACT. `Φ(x, y, z) = (hypot(x, y), z)` maps
any 3-D profile to a meridian, but it is not kind-preserving: a `Line` off the
axial plane maps to a HYPERBOLA in `(r, z)` and a `Cubic` maps worse. Inside the
`+x` half of the `xz` plane `Φ` is the identity on `x` — `r = x` and `z = z`,
with no arithmetic at all — so the profile's own pieces ARE the meridian pieces
and every kind survives. A profile in another axial half-plane meets the same
geometry through a rotation, but no float test of that rotation is exact, so
tier 2 declines it. A host that fails the gate falls back to origin-at-frame
(§E), SILENTLY, exactly as an untiered host does.

**The descriptor.** `Chart.seat` carries `("revolve", pieces, σ, v₀, v₁)`:

- `pieces` — the baked meridian pieces, in profile order. The pair
  `(p(t)ₓ, p(t)_z)` is `(r, z)`.
- `σ` — the §5 facing sign: `+1.0` outward, `−1.0` for `facing:inward`.
- `(v₀, v₁)` — the chart's `v` axis as an arc-length FRACTION window of the whole
  meridian. A full face carries `(0.0, 1.0)`.

`seat_scaled` multiplies every stored coefficient by the uniform factor `s`
(`radius` for an `Arc`; `û` and `v̂` are unit and do not scale), and leaves `σ`,
`v₀` and `v₁` alone — `g` is homogeneous of degree 1 in the host lengths, and an
arc-length fraction is scale-invariant. A restriction `S @ (a..b, c..d)`
re-windows by EXACT parameter: `v₀' = v₀ + (v₁ − v₀)·c` and
`v₁' = v₀ + (v₁ − v₀)·d`. It never re-windows by a sampled arc length and never
splits a piece. A `.back` side handle drops the descriptor, as it does for every
curved tier-1 host.

**The contact.** `L` is the sum of the pieces' exact arc lengths (§3.7.1) in
piece order. The contact's meridian station is
`f = min(1.0, max(0.0, v₀ + v·(v₁ − v₀)))` and `s_c = f·L`. The walk is
§3.7.1's `@ t` walk with pieces: take the FIRST piece whose accumulated length
reaches `s_c`, and invert the remaining length inside it (`piece_invert`). That
gives the contact piece index `i_c` and its local parameter `t_c`. Write
`(r_c, z_c)` for `piece_point(pieces[i_c], t_c)` in `(x, z)`, and
`(t_r, t_z)` for the `(x, z)` parts of the unit meridian tangent
`norm((d_x, 0, d_z))` of `piece_deriv(pieces[i_c], t_c)` — `norm` is the chart's
`sqrt(dot)` spelling with a zero norm falling back to `1.0`, the one
`_revolve_shell` already uses for `t̂_v`.

The RAY every corner casts is `−n̂`. Placed at the contact's azimuth it is
`(d_X, 0, d_Z)` in the meridian half-plane, with

```
d_X = −σ · t_z
d_Z =  σ · t_r
```

**The window.** `W = w_u + w_v` and the window is `[s_c − W, s_c + W]` in arc
length. `W` bounds the corner's meridian offset `y` for every roll of the seat,
so no corner can leave it; `w_v` alone does not, because a rolled seat carries
`w_u` into the meridian direction. A piece whose arc-length span `[S, S + ℓ]`
meets the window is a CANDIDATE, and its bracket is the local parameter
interval `[a, b]`, where `a` and `b` invert the clamped window ends inside the
piece (`piece_invert` of `min(ℓ, max(0, s_lo − S))` and of
`min(ℓ, max(0, s_hi − S))`). A piece with `b ≤ a` is not a candidate. An empty
candidate set declines to §E.

**The gate — convex-monotone over the window, on exact derivatives.** Every
candidate is tested over its own bracket, and the test is a SIGN CLASS in
`{+1, −1, 0, indeterminate}`:

- **Monotone radius.** The sign of `r′(t)`. A `Line` takes the sign of
  `b_x − a_x`. A `QuadBez` and a `Cubic` take the polynomial test below. An
  `Arc` has `r′ ∝ radius·(a₁ − a₀)·(−sin θ·û_x + cos θ·v̂_x)`: the bracket must
  span less than `π` in `θ`, and the two ends must agree in sign — the zeros of
  that expression are `π` apart, so one sign change cannot hide inside a shorter
  span. The class is `0` when both ends are exactly `0.0` (the radius is
  constant), and indeterminate otherwise.
- **One-way turn.** The sign of `κ(t) = r′(t)·z″(t) − z′(t)·r″(t)`. A `Line` has
  `κ ≡ 0`. A `QuadBez` has the constant `4·(A_x·B_z − A_z·B_x)` with `A` and `B`
  as in §3.7.1. An `Arc` has the constant sign of
  `(a₁ − a₀)·(û_x·v̂_z − û_z·v̂_x)`. A `Cubic` writes
  `A = (c1_x, 2·c2_x, 3·c3_x)` and `B = (c1_z, 2·c2_z, 3·c3_z)` and takes the
  polynomial test on the quadratic
  `[A₀B₁ − A₁B₀, 2·(A₀B₂ − A₂B₀), A₁B₂ − A₂B₁]`.
- **Junctions.** Where two candidates are consecutive pieces and the window
  covers their junction (`b = 1.0` on the first and `a = 0.0` on the second),
  the turn across the junction is the sign of
  `T₁ₓ·T₂_z − T₁_z·T₂ₓ` on the two raw derivatives.

The gate PASSES when every class is decided, all non-zero radius signs are
equal, and all non-zero turn signs are equal. Otherwise tier 2 declines to §E
for the whole seat. Monotone alone is not enough: a kink or an inflection under
an edge of `F` can beat all four corners, and §5's four-corner rule would then
report a maximum that is not the maximum. Convex-monotone keeps `g` convex over
`F`, so the four corners stay EXACT and tier 2 adds no evaluation site.

**The polynomial sign test.** For a polynomial of degree `n ≤ 3` in the power
basis over a bracket `[a, b]`, the test is the BERNSTEIN convex-hull test, which
decides one-signedness with no root finding and no epsilon. Substitute
`t = a + (b − a)·u`, accumulating

```
d_k = Σ over j ≥ k of  c_j · C(j, k) · a^(j−k) · (b − a)^k
```

with `j` ascending outer and `k` ascending inner, `a^m` by repeated
multiplication from `1.0`. Then take the Bernstein coefficients

```
B_k = Σ over i = 0..k of  (C(k, i) / C(n, i)) · d_i
```

with `i` ascending. The class is `+1` when every `B_k ≥ 0.0` and at least one is
non-zero, `0` when every `B_k` is exactly `0.0`, `−1` when every `B_k ≤ 0.0` and
at least one is non-zero, and indeterminate otherwise. The test is CONSERVATIVE:
a one-signed polynomial can still read indeterminate, and the cost of that is a
fallback to §E, never a wrong inset.

**The candidates.** Per corner, §5 gives the offsets `(x, y)`; the corner sits at

```
P_X = r_c + y · t_r
P_Z = z_c + y · t_z
```

in the meridian half-plane, and its azimuthal offset `x` enters only as `x·x`.
Each candidate piece yields zero or more hits; `g` is the ray parameter at the
hit. Two ARMS, selected by an exact test on `d_Z`, and the arm is a property of
the CONTACT, not of the candidate:

*Arm A (`d_Z ≠ 0.0`).* The ray meets each plane `z = const` exactly once, so the
piece parameter determines the hit:

```
q(t) = (z(t) − P_Z) / d_Z
w(t) = P_X + d_X · q(t)
F(t) = r(t)·r(t) − (w(t)·w(t) + x·x)
g    = q(t*) at a root t* of F
```

*Arm B (`d_Z == 0.0`).* The ray is horizontal, `|d_X|` is exactly `1.0`, and
`1/d_X = d_X`. The root is on height alone and the ray parameter comes from the
radius:

```
F(t) = z(t) − P_Z
D    = r(t*)·r(t*) − x·x        D < 0.0 → no hit
u    = sqrt(D)
g ∈ { d_X·(u − P_X),  d_X·(−u − P_X) }
```

**A `Line` candidate takes a closed form — it never iterates.** Write
`r₀ = a_x`, `z₀ = a_z`, `dr = b_x − a_x`, `dz = b_z − a_z`.

- When the piece is the CONTACT's piece (`i = i_c`), the hit is §5's cone form
  verbatim: `g = seat_g(("cone", r₀, dr, dz, σ), t_c, x, y)`. The contact lies on
  this piece, so §5's derivation — a ray along the cone's own normal at chart
  parameter `t_c` — applies with no change, and a `revolve` of one `Line`
  therefore seats BIT-IDENTICALLY to the tier-1 `cone` of the same geometry. The
  hit's local parameter is `(P_Z + g·d_Z − z₀)/dz` when `dz ≠ 0.0`, else
  `(hypot(P_X + g·d_X, x) − r₀)/dr` when `dr ≠ 0.0`, and the candidate is
  dropped when neither holds. The span test is where the two tiers part: §5's
  `cone` is UNBOUNDED in `v`, so at a contact on the last `v` of the face it
  answers as if the cone continued, and tier 2 drops that corner instead.
- Otherwise, in arm A, `F` is a quadratic in `t`:

  ```
  q₀ = (z₀ − P_Z)/d_Z      q₁ = dz/d_Z
  w₀ = P_X + d_X·q₀        w₁ = d_X·q₁
  A₂ = dr·dr − w₁·w₁
  A₁ = 2.0·(r₀·dr − w₀·w₁)
  A₀ = r₀·r₀ − w₀·w₀ − x·x
  ```

  and its roots come from the cancellation-stable pair of §3.7.1 in the order
  `q/A₂` then `A₀/q`. Each root inside `[a, b]` gives `g = q₀ + q₁·t`.
- Otherwise, in arm B, `dz == 0.0` yields no candidate — a horizontal `Line`
  revolves to a flat annulus that CONTAINS the horizontal ray, and a segment of
  hits has no first hit. A non-zero `dz` gives `t = (P_Z − z₀)/dz`, and arm B's
  radius step gives `g` when `t` is inside `[a, b]`.

**A smooth candidate takes exact root isolation.** An `Arc`, a `QuadBez` and a
`Cubic` revolve to a surface whose ray intersection has no stable closed form,
so the roots of `F` over `[a, b]` come from BISECTION. The brackets do NOT come
from a fixed split of `[a, b]`. A positive multiple of `F` is a POLYNOMIAL, and
the polynomial's derivative chain isolates every sign-change root before any
value bisection runs.

A fixed split count cannot do this job. The ray sweeps a HYPERBOLOID about the
axis, and its two branches cross a steep meridian at nearly the same meridian
station — the closer the smooth meridian is to vertical, the closer the pair.
For every fixed count `K` there is a gate-passing seat whose pair lands inside
one sub-bracket, and the sign test then reads the pair as none. Measured on
random gate-passing Cubic seats: a `K = 16` split silently loses the WHOLE
inset on 2.8% of them (worst case 0.311 — 84% of the host radius), and
steepening the meridian defeats `K = 1024` too. The derivative chain is
complete at every steepness, and its cost is bounded by the polynomial degree
alone.

**The residual polynomial `P`.** Arm A multiplies `F` by the positive constant
`d_Z·d_Z`, which keeps every sign; arm B takes `F` as it stands:

```
arm A:  W(t) = d_X·z(t) + (d_Z·P_X − d_X·P_Z)
        P(t) = (d_Z·d_Z)·(r(t)·r(t)) − W(t)·W(t) − (d_Z·d_Z)·(x·x)
arm B:  P(t) = z(t) − P_Z
```

`r(t)` and `z(t)` are coefficient rows in the power basis. A `Cubic` gives its
rows directly: `[c0, c1, c2, c3]` per axis. A `QuadBez` converts:
`[p0, 2·(p1 − p0), p0 − 2·p1 + p2]` per axis. A polynomial product accumulates
`out[i+j] += a_i·b_j` with `i` ascending outer and `j` ascending inner; a sum
adds coefficients index-wise; evaluation is HORNER from the highest stored
coefficient. `P` has degree ≤ 6 for a `Cubic` and ≤ 4 for a `QuadBez` in arm A,
and degree ≤ 3 in arm B.

An `Arc` is not polynomial in `t`, so it substitutes `u = tan(θ/2)` and
multiplies by the positive factor `(1 + u²)²`. Write `r(θ) = A₀ + A₁·c + A₂·s`
and `z(θ) = C₀ + C₁·c + C₂·s` with `c = cos θ`, `s = sin θ`, `A₀ = centre_x`,
`A₁ = radius·û_x`, `A₂ = radius·v̂_x`, and `C·` likewise on `z`. Arm A's
residual times `d_Z·d_Z` is the quadratic form

```
B₀ = d_Z·P_X + d_X·(C₀ − P_Z)      B₁ = d_X·C₁      B₂ = d_X·C₂
q0  = d_Z·d_Z·(A₀·A₀ − x·x) − B₀·B₀
qc  = 2·(d_Z·d_Z·A₀·A₁ − B₀·B₁)     qs  = 2·(d_Z·d_Z·A₀·A₂ − B₀·B₂)
qcc = d_Z·d_Z·A₁·A₁ − B₁·B₁         qss = d_Z·d_Z·A₂·A₂ − B₂·B₂
qcs = 2·(d_Z·d_Z·A₁·A₂ − B₁·B₂)
```

and `(1 + u²)²` carries each basis term to a degree-4 row in `u`, accumulated
in the order `q0, qc, qs, qcc, qcs, qss`:

```
1 → [1,0,2,0,1]    c → [1,0,0,0,−1]     s → [0,2,0,2,0]
c² → [1,0,−2,0,1]  c·s → [0,2,0,−2,0]   s² → [0,0,4,0,0]
```

Arm B's row is `[k + C₁, 2·C₂, k − C₁]` with `k = C₀ − P_Z`. The substitution
has a pole at every odd multiple of `π`, but the isolation never brackets a
pole: after the trim, every real root of the row lies inside the CAUCHY bound
`M = 1 + max over i < n of |c_i| / |c_n|`, so the derivative chain isolates
ONCE over `[−M, M]`. Do not split the window at the poles instead — the float
`tan(θ/2)` at a pole is a large finite number, not `±∞`, and a bracket built
from it sits on the wrong side of the pole. The residual is `2π`-periodic in
`θ` and `θ = 2·atan(u)` covers one period, so each isolated root maps onto
EVERY whole turn the bracket's `θ` window reaches: for each integer `k` with
`θ_root + 2π·k` inside the window, `t = (θ_root + 2π·k − a₀)/(a₁ − a₀)`, and a
`t` outside `[a, b]` is dropped. A root exactly AT a pole shows up only as a
drop in the row's degree (the trim) and is a graze the sign test cannot order;
it is not chased.

**Isolation by the derivative chain.** `roots(P, lo, hi)`, recursive on the
degree, after trimming trailing coefficients that are exactly `0.0`:

- Degree 0: no roots. Degree 1: the single root `−c₀/c₁`, kept when it lies in
  `[lo, hi]`.
- Otherwise: the breakpoints are `lo`, then `roots(P′, lo, hi)` ascending and
  strictly inside `(lo, hi)`, then `hi` — `P′` by the coefficient rule
  `c′_(i−1) = i·c_i`. `P` is strictly monotone between consecutive roots of
  `P′`, so on each breakpoint interval ONE sign test is COMPLETE: evaluate `P`
  at both ends. An end that reads exactly `0.0` is a root (kept once). A sign
  disagreement isolates exactly one root, and that bracket takes the value
  bisection below.

**The value bisection.** Inside an isolated bracket the returned parameter
bisects the arm's own residual `F` — evaluated through `piece_point`, exactly
as a `Line`'s validity test does — and NOT `P`:

```
f_lo ← F(lo) ;  f_hi ← F(hi)
f_lo == 0.0 → root lo          f_hi == 0.0 → root hi
(f_lo < 0.0) == (f_hi < 0.0) → bisect P instead, same loop on P
repeat N = 64 times, with no early exit and no epsilon:
    mid ← (lo + hi) · 0.5
    f_m ← F(mid)
    if (f_m < 0.0) == (f_lo < 0.0) then lo, f_lo ← mid, f_m  else hi ← mid
root ← (lo + hi) · 0.5
```

`P` and `F` have the same roots in ℝ, but their float evaluations differ: near
a close root pair `P` carries the squared magnitudes and cancels worse, while
`F` is what tier 1's fixtures already pin. So `P` decides the TOPOLOGY — how
many roots, and where the brackets are — and `F` decides the VALUE. The
fallback to `P` covers the last-ulp fringe where `F`'s float signs at the
bracket ends do not disagree. For an `Arc` the loop runs in `u` and evaluates
`F` through `θ = 2·atan(u)`; the residual is `2π`-periodic, so the value is the
same on every turn and the bisection runs once per isolated bracket.

`N = 64` is a spec constant, not a tolerance. Each bracket halves 64 times, so
a returned parameter sits within `(hi − lo)·2⁻⁶⁴` of its bracket's root; the
bracket count per candidate is bounded by the degree of `P`. Every count here
is a pure function of the source — the derivative chain's depth is fixed by
the piece kind, never by the data. That is the whole of what separates this
from the numeric geodesic §A0.9 refused: an adaptive solver picks its step
count from the data and returns a function of its own tolerance; this scheme's
counts are fixed by the source and its arithmetic order is written above. A
front end that "improves" the solve diverges the wire.

**Selection.** `g` for one corner is the valid candidate with the SMALLEST ray
parameter. The scan runs candidates in piece order and, inside a piece, in the
root order above, and it keeps the earlier value on a tie — so a hit on a shared
piece boundary resolves to the lower piece index. Smallest-`g` is
order-independent, so the iteration order is not normative; the candidate set,
the arm selection, the isolation scheme with its `N = 64` and the tie rule are.
A corner with
no valid candidate is DROPPED (§5's W2). When every corner is dropped, or the
gate declines, the inset is `0` and the body seats origin-at-frame.

---

## 6. Constraints — routing by kind (§11; no solver)

- `let a = expr` — derivation. The `let`-dependency graph must be **acyclic**; a
  cycle is a compile error. `param`s are independent (a `param` may not be defined
  by `let`).
- `where pred` — a pure `Bool` predicate over `param`s and `let`s. Checked
  statically at the defaults; never back-solved. A caller must hold it too: a value
  that an instance call or an entry point gives must lie in the kind and the domain
  of its `param`, and make each `where` true. Else it is `E-CONSTR`. The checker
  asks this of a constant argument. The build asks it of each other argument, for
  each copy and for each sample of a clip. A `param` with no `in` takes each value of
  its kind. A `where` that references a non-param/non-let
  name, or whose body isn't boolean, is an error.
- geometric relations → `attach`/anchors (§5), not constraints.

---

## 7. Lowering / denotation (what a valid program *means*)

A `shape { … }` denotes a **labeled structure tree**: an ordered group of its
`part` nodes (declaration order unless `emit` overrides), each carrying identity,
its transform stack, and its resolved membership edges. Lowering first resolves
same-part relation replacement (§5.1), then builds one assembly graph:

- static edges from surviving `attach`,
- articulated edges from surviving `joint`.

World transforms are then composed through that graph. For a static attach chain,
the child's world seat is the composed seat of all surviving ancestor attaches.
For an articulated host, attached static children ride the host joint transitively.
For an attached rigged subassembly, harvested root joints are nested under the
owning joint of the attached host, while the subassembly keeps its own internal
joint/owner structure.

`anchor`/`surface`/`joint` annotate nodes; `let`/`fn`/`param`/`where` vanish at
lowering (substituted / checked away). The checker does **not** evaluate geometry;
it certifies the tree is well-formed and well-typed so any conformant backend
(Blender / Three.js / SDF) can interpret it. Joint DOF `param`s survive as
named rig handles (riggable; §10/§14).

**Rig manifest (§4.10).** `--manifest` (evaluator `build_manifest`) serializes the
value-level rig for a consuming engine: the PER-COPY expanded joint tree (instancing
is resolved, so an instanced leg ×6 yields `legs__0__hip` … `legs__5__hip`), each
joint's kind / DOF domain / `cyclic` bit / pivot / axis / parent / owned part / rest
magnitude; the build+animation params and `animate` channels (mode, domain, period,
ease label); and the driver fan-out (`{param → [joints it actuates]}`). It is pure
JSON data — the runtime drives every DOF without re-deriving the rig. (The checker's
`rigs` is the STATIC interface: declared DOF handles, no per-copy expansion.)

**Helper shape values.** A local or imported helper shape can also appear as an
ordinary value expression, not only in a stamp body:

- bare `S` = instantiate helper shape `S` with its default params
- `S(args…)` = instantiate helper shape `S` with explicit param binding

An argument is evaluated in the scope of the call. A default is evaluated in the scope of
`S`: it reads the `let`s, the params (with the values that the call gives) and the file of
`S`, and no name of the caller.

Both forms evaluate to the same kind of value-level sub-assembly (`Group{rig}` if
the helper has joints), and rigid pipes on top preserve that value-level rig:
`S |> move (...) |> rotz a`. This is VALUE-level reuse, not a membership edge by
itself; static/articulated assembly structure still comes from surviving `attach`
and `joint` relations.

**Scaling a rig.** A transform pushed through a `Group{Rigged}` poses its payload
(pivots are points, axes are directions) and keeps it a `Group{Rigged}`. A `scale`
additionally **rescales a SLIDE's travel** — its DOF is a distance along its axis, so
both the rest magnitude and the DOF domain stretch with the geometry; a **HINGE's
angle is scale-invariant** (only its pivot moves). The factor is read off the axis
(|posed axis| / |axis|), i.e. the stretch along the slide's own direction.

### 7.1 Exact values

**Status.** This section is normative: IR 6.0 released the exact value
layer (2026-10-22). The design is
`agent-plans/2026-10-19-zfight-visibility-precision.md`, Part 2; the direction
is DECISIONS, "The value layer is EXACT; a float is a lowering", and the wire
form of joints and anchors is ruling Q16.

**The number.** A numeric value is EXACT or INEXACT. An exact value is a
polynomial in `π`, `x = Σ c_k π^k`, whose coefficients are rationals or elements
of the number field `K = ℚ(ζ_N)(√p₁, …)` of `aitna/exact_field.py` (the canonical
basis is the one that module documents). An inexact value is an f64. The
kernels are `aitna/exactnum.py` and `rust/aitna-core/src/exactnum.rs`.

| Constant | Value | Meaning |
|---|---|---|
| `DEGREE_CEILING` | 512 | a coefficient whose field degree is above it is not formed: the operation is INEXACT |
| `P_BITS`, `EVAL_BITS`, `NODE_CAP`, `PRE_BITS`, `SYM_TERM_CAP`, `TRIAL_BOUND`, `LOWER_BOUND_CAP` | as `aitna/exact.py` | the comparison API (the plan's Part 1 table) |

**What is exact (the first scope).**

- A numeric literal is the exact value of its source text (`0.1` is `1/10`,
  `20%` is `1/5`).
- `pi`, `tau`, `phi`, `true` and `false` are exact. `euler`, `plastic`,
  `supergolden` and `varpi` are INEXACT.
- `+`, `-`, `*` of two exact values are exact. `/` is exact when the divisor is
  one term `c π^m` and every power of the dividend is at least `m`.
- `sqrt` of a nonnegative rational is exact (its squarefree part is factored by
  trial division below `TRIAL_BOUND`). `deg(x)` and `x°` are
  `x π / 180`. `turns(q)` and `q◌` are `2 q π`. `sin`, `cos`,
  `tan` of `r π` (`r` rational) are exact. Every other function lowers its
  argument and returns an INEXACT f64.
- A copy index, a count, an omitted parameter default (`0`) and the result of
  `floor` and `ceil` are exact integers. A `param_values` entry is exact when
  it is a rational STRING (`"1/10"`) or an integer; an f64 entry is INEXACT.
  Every API entry point takes this form: the Python API, the CLI `--params`,
  the wasm `params_json` and the IDE envelopes
  (`aitna_core::compile::params_from_json`). With the switch OFF, a rational
  string is its lowering.
- An operation with an INEXACT operand is INEXACT: it lowers the exact
  operand and computes in f64.

**Discrete operations decide on the exact value.** A comparison, `floor`,
`ceil`, `min`, `max` and `mod`
decide on the exact values of exact operands. With an INEXACT operand they decide
on the f64 of the lowered operand. A program whose f64 arithmetic decided
differently changes meaning (ruling Q7): `floor(0.3 / 0.1)` is `3`.

**A count is a whole number.** `count`, `rows`, `cols`, `nx`, `ny`, `nz`, `sides`, `segments`, `cuts` and the number of `steps(…)`
expect one, and so does each param, `let`, default and result of a `fn` with the sort `count` or `index`. An expression there that is
not known to be whole is `E-ARG` at its place: `linear(count: length / pitch, …)`, `ring(count: n / 2, …)`. The repair is `floor(…)` or
`ceil(…)`. Known to be whole are:

- a whole number in the text, and a constant that comes to one (`0.1 * 30`);
- a `count`, an `index`, a `bool`, and a param with a choice of whole numbers;
- `+`, `-`, `*`, a prefix `-`, `abs`, `min`, `max` and `mod` of whole numbers; `floor` and `ceil` of each number;
- a `let` that holds one of these, with no sort or with `Scalar`;
- `v.x`, `v.y` and `v.z` where that component is one of these: `(2, 0.5, 0).x`, also through a `let`, a pick of vectors, `+` and `-`
  of two vectors, and a whole number times a vector.

A param or a result that is declared `Scalar` is not known to be whole: declare it `count` or `index`. A constant below 0 is `E-ARG`; a
computed count below 0 makes no copies. The element of a list has no declared sort, so the checker is silent there and at its
components, and the build
refuses a count with a fraction. No count is rounded.

**A seed is a whole number too.** `seed:` of `fracture`, `panel` and `scatter` follows the same rule: `seed: r` with a `ratio` r is
`E-ARG`, and so are `seed: 0.5` and `seed: -1`. For a param the first repair is its sort, `r: index`, because `floor(r)` of a share
is one seed. The build uses a computed seed below 0 as it is.

**The number of arguments.** `min` and `max` take two or more numbers and fold over all of them
from the left: `max(a, b, c) = max(max(a, b), c)`. On a tie the first argument is the result.
`atan2` and `mod` take exactly two, `hash` one or two, `rand` three or four, and every other
scalar function one. Another count is `E-ARG`, in the checker and in the build.

**The lowering** of an exact value is its correctly rounded f64: round to
nearest, ties to even; a value that rounds above the largest finite f64 is
`±inf`; the exact zero lowers to `+0.0`. The result is unique, so two kernels
store the same float.

**Exact geometry.** A matrix built by `move`, `scale`, `rotx`/`roty`/`rotz`,
`rotate` (about an exact axis) or the reflection of `mirror` carries its exact
entries and its CHAIN of factors when every parameter is exact. An angle is
exact when it is a rational multiple of `π`, and it is stored in TURNS
(`rotz(pi/4)` is the turn `1/8`). The layouts `linear`, `ring`/`radial`, `grid`
and `map` lay exact frames. A product of two exact matrices is exact, and its
chain is the two chains in order; a product with an inexact matrix is INEXACT.
A prim's params, an extrude's height and a revolve's angle keep their exact
values.

**Exact frames (ruling Q15).** A frame value carries its exact
`(origin, normal, up, right)` beside its lowering when the IR names it
exactly:

- the `Frame` binder of a layout copy (`ring(…) of { f: Frame -> … }`) whose
  matrix is exact;
- `frame(origin:, normal:, up:)` and `pivot(p, about:)` of exact inputs. The
  frame is `n = normal / |normal|`. With `up`, `right = (up × n) / |up × n|` and
  `up = n × right`. With no `up` they are the X and the Y of "The frame of a direction"
  (§3.7.1), and the test of the limit reads the lowering. A norm that is not
  exact makes the frame INEXACT;
- `solid @ center` and `about: center`, from the exact bounds of a box, a
  quad, a cylinder, a prism, a cone, a sphere, a disc, an n-gon, an annulus, a
  sector, and of an exact transform, a group, a weld, a bevel, a boolean, a
  smooth union, a two-section loft or an extrude of them.

The consumers that read the exact frame are `move(f.origin)`, a frame's
`.origin`, a vector position and `rotate(a, F)`; every other consumer reads
the lowering.

**Exact joints and anchors (ruling Q16, recommendation taken).** An
`axis(segment(a, b))`, an `axis(v)` and a `segment(a, b)` of exact points, and
a selector (`.normal`, `.axis`, `.up`, `.right`) of an exact frame, carry
their exact pair beside their f64 values. The joint layer reads them off these
constructors and off an exact frame value; a `fn` result that is an axis or a
segment is INEXACT. A joint's EXACT pivot and axis come from its target: a
frame gives (origin, normal), an axis (pivot, direction), a segment (midpoint,
chord), and no target the exact defaults `(0, 0, 0)` and `+Z`. A target that
rides the subject's seat is posed exactly by the laws of the pose (a point, a
vector, a frame normal as a covector), and `reversed` negates the axis. A
joint's EXACT rest is the exact value of its DOF, times `|axis|` for a ratio
slide and `2π` for a ratio hinge. A rail chord, a path sample, a path length,
a port of an instance and an inexact step are INEXACT. An instance pose
carries the exact values by the same laws (a hinge axis is a pseudovector,
and a slide stretch is the exact `|M a| / |a|`). The node's `pivot`, `axis`
and `rest` are the lowering of the exact values. Every other geometric value
is INEXACT in the first scope: a chart coordinate and everything a chart
samples (`@ (u, v)` on a prim face), and a seat.

**The checker folds on the value layer.** With the switch ON, `W-WHERE-REST`
folds a `where` predicate at the rest values with the exact literals,
constants, arithmetic, comparisons and math functions above, so the lint
decides a tie as the evaluator does: `where 0.1 + 0.2 == 0.3` holds at rest.

**The wire (since IR 6.0).** An exact value is a tagged expression over the closed
node set `rat`, `turns`, `pi`, `sqrt`, `cospi`, `sinpi`, `add`, `mul`, `neg`,
`inv`. A `rat` is `["rat", "n/d"]`: two decimal integer strings, reduced, with
a positive denominator (`"n"` when the denominator is 1). A producer writes ONE
canonical form: a rational is one `rat`; otherwise the value is the left-nested
`add` of its terms, by ascending power of `π` and then by the field basis
`(mask, e)`, and a term is the left-nested `mul` of `["rat", q]`,
`["cospi", ["rat", 2e/N]]` (when `e ≠ 0`), `["sqrt", ["rat", p]]` for each prime
of the mask, ascending, and `k` times `["pi"]`. Before it writes a coefficient,
the producer REDUCES it to the smallest field of the family that holds it
(ruling Q14, `exact_field.reduce`): the candidates are the fields
`ℚ(ζ_N')(√P')` with `N'` a divisor of `N` that is 1 or a multiple of 4, and
`P'` a set of the primes of `P` and the primes `N` covers (2 when
`8 | N`), none of which `N'` covers; the producer takes
the first in the order (degree, `N'`, `P'`) whose lifted basis holds the
coefficient as a rational combination. So two equal values write the same
bytes: `sqrt(2)` and `2 cos(π/4)` are both `["sqrt", ["rat", "2"]]`. An exact angle at an angle
position (a `rot` factor, a revolve's angle, a sector's `a0`/`a1`) is
`["turns", ["rat", t]]` when it is a rational turn. An INEXACT value is a bare JSON
number (ruling Q13); a reader refuses a node outside the closed set. The exact
positions are:

- `Mat4`: `{"$": "Mat4", "x": [factor, …]}`, the chain, in place of `m`. A
  factor is `["translate", e, e, e]`, `["scale", e, e, e]`,
  `["rot", "x"|"y"|"z", ["turns", ["rat", t]]]`,
  `["axis_angle", e, e, e, ["turns", ["rat", t]]]` or `["mat", e × 12]` (rows
  0 to 2). A reader multiplies the factors exactly, in order, and lowers each
  entry once.
- `Prim.params`, `Extrude.height`, `Revolve.angle`: the exact value in place of
  the f64.
- `param_values`: the rational string of an exact rational.
- `JointNode.x`, BESIDE the lowering in `pivot` / `axis` / `rest`:
  `{"pivot": [e, e, e], "axis": [e, e, e], "rest": e}`, with the exact members
  only and absent when none is exact. `AnchorNode.x` of an `axis` or `frame`
  anchor: `{"origin", "axis"}` or `{"origin", "axis", "up", "right"}`. A
  consumer that computes in f64 (the rig math, the JavaScript pose port) reads
  the lowering.

Every other number on the wire is the lowering of its value. A reader
accepts only its own major. A 5.x wire is valid 6.0 content (every number is an INEXACT
f64, and a `Mat4` keeps `m`), so `migrate_wire` / `AssetIR::migrate` change
only its header. The parity fixture
`grammar_freeze/exact_lowering_cases.json` pins the canonical forms, the
lowering and the chains in both kernels (`aitna/test_exactnum.py`,
`rust/aitna-core/tests/exactnum_parity.rs`).

---

### 7.2 The weight of a part

A finish fills a solid and covers a face. For a part `P`, let `m` be the material of the last
finish, in the order of specificity, whose target is a solid that holds `P` whole: `all`, the part,
or a part of an instance. A finish of a side or of a region covers faces and adds no weight.

- `finish P with: a inside: b` is two finishes with the target `P`: `b` fills `P`, then `a` covers its
  faces. The second gives the look and adds no weight. `P` is a part, all parts, or a part of an
  instance; on a face, the clause is `E-ARG`.
  The cover has the specificity of `P`, so a more specific finish wins on its faces, in each order of the
  lines. With `finish (faces from door) with: red` before `finish chest with: paint inside: oak`, the door
  is red, the other faces are painted, and the chest weighs what oak weighs.
- A material can name what is under it: `material(…, inside: b)`. On a part, `finish P with: a` is then
  `finish P with: a inside: b`. On a face, `a` gives its look. A clause `inside:` replaces the key.
- `uv:` belongs to the look. A `with: […]` or an `inside: […]` on an array gives entry `i % len` to copy `i`.
- On a list of parts, `with:` and `inside:` each count the entries of the list of parts:
  `finish [t₀ … tₙ₋₁] with: a inside: [b₀ … bₖ₋₁]` ≡ `finish tᵢ with: a inside: b_(i mod k)`.
- An `inside:` under an `inside:` is `E-ARG`, because a part has one body. So is a material with both
  `inside:` and `density:`, because a cover has no weight.
- The mass of `P` is `ρ · V`. `ρ` is the `density:` of `m`, in kg/m³, and `V` is the volume that the
  realized mesh of `P` encloses. A round part has the volume of its mesh, a little less than that of
  the curve. The centre of mass and the inertia are the integrals over the same mesh.
- A `with: […]` list on an array gives each copy the density of its own entry.
- `density:` must be more than 0 (`E-ARG`). There is no default. A part whose material has no density
  has no mass, and neither has a sum that contains it: a producer says which part, and does not guess.
- An open mesh encloses nothing, so a `Surface` part has no mass.
- Two copies in one part can overlap. The mesh has both, so `V` counts the overlap twice. A producer
  says how much, or that it did not check. The mass of that part is then not known.

`aitna review --json` writes this as `mass`: `parts` by name, and `total`. The unit is kg, m, m³ and
kg·m². `inertia` is about the centre of mass, in the axes of the asset at the rest pose:
`[xx, yy, zz, xy, yz, zx]`, the entries of the tensor.

### 7.3 The pieces of a break

`break T with: fracture(…)`: `T` is a part of the shape, a list of parts, or `all`. The statement
changes no part. It says how the parts break, for a consumer that can use the pieces.

- Let `B` be the box of all parts of `T` together, in the frame of the shape before a joint moves
  them. `fracture(…)` gives its cells `C₁ … Cₙ` over `B`, as for one solid with the box `B`.
- Piece `i` is `{ P ∩ Cᵢ : P in T }` without the empty ones: one rigid body. A cell with no solid in
  it gives no piece. At `gap: 0` the pieces of `P` fill `P`, so their masses add up to the mass of `P`.
- A face of a piece that lies on `P` keeps the finish that it has on `P`. A face that the cut makes
  shows the material that fills `P` (§7.2). A face that the author cuts belongs to `P`.
- The mass, the centre and the inertia of a piece are those of its solids together. A solid whose
  material has no density gives the piece no mass.
- All parts of one `break` have the same owner in the rig. Else it is `E-ARG`: one body cannot hold
  two parts that move against each other. A part breaks one time (`E-ARG`).
- A name of an instance stands for all its parts. A `break` in a sub-shape goes with each instance.
  If the outer shape breaks the same part, the outer one replaces it.
- A `fracture` or a `panel` with no `dist:` is `voronoi` if it has `count:` or `seed:`, else `grid`. A setting
  that the `dist:` does not read is `E-ARG`. `grid` reads `nx:`, `ny:`, `nz:` (for a `panel` `rows:`, `cols:`),
  and `voronoi` and `poisson` read `count:` and `seed:`.
- `map` over the pieces of a `fracture` is `E-ARG`: they exist only in the mesh. A boolean `∖` or `∩`
  of a `fracture` is the boolean of each piece, so pieces that touch can be cut.

`aitna review --json` writes `breaks`: for each `break` its `parts` and its `pieces`, each with
`parts`, `volume`, `mass`, `centre` and `inertia`, or `why` there is no mass.

`aitna export glb` writes the pieces to a second file, `NAME.pieces.glb` beside `NAME.glb`. The scene has
one node for each piece, with its origin at the centre of mass (of the volume, with no density) and at
its place at rest. The node has the dynamic body of `OMI_physics_body`: the mass, the principal moments and
their turn, and as the shape the convex hull of the piece (`OMI_physics_shape`). `extras.mass` has the mass
too, for a reader that does not know the extension. Each mesh node below a piece is what one part gives
to it, and `extras.aitna_inside` names the material that fills it: copy `i` of an array takes entry `i mod n`
of a list. No earlier version wrote that key. The x-ray view of the editor reads it. The whole model has no body. If one file cannot be
made, no file is written.

## 8. Diagnostics contract

Every rejection is one of a closed set of **codes**, each localized (line, col)
and carrying a one-line repair hint (brief §3.5):

```
E-PARSE      malformed syntax / wrong delimiter for the role
E-DELIM      right bracket, wrong meaning (vector vs list vs choice vs range)
E-NAME       unresolved name / use-before-decl across the dep graph
E-BIND       bare assignment, or wrong binding form for the value, or a
             reserved word as the name (GRAMMAR_SPEC §1.4)
E-UNBUILT    a word of the language that no kernel builds yet. The message names
             the spelling to use now. Today: `superfrustum`
             (DEFERRED) and `mesh`.
E-SHADOW-HEAD a callable binding (fn / shape / let of a fn / parameter that
             receives a fn) named after a built-in operation head
E-SORT       sort mismatch (Surface where Solid wanted, group typed Solid, …)
E-ARG        wrong/unknown keyword for the op (e.g. `gap`/`spread` on a polar combinator);
             a wrong number of operands of a geometry head (`group(a, b)`, `bridge(a)`);
             a `loft` with neither two profiles nor one written list of two or more
E-CAP        capability missing (surface on a smoothed solid; loft on open profile;
             metric `gap` on a cone/revolved-shell/sphere; `on` an unCharted surface —
             a closed shell, a holed/annular face, a field face — §3.8)
E-DOF        attach/joint residual DOF unaccounted (or hinge on a Surface/Solid anchor), or a
             joint or an attach with no `to:`
E-PORT-MISSING `by: name` or `to: part.name`, and the part has no anchor of that name
E-DOF-DRIVER a joint's coupled driver, or any other expression, reads a joint's DOF
             NAME, or a coupled driver reads the name of a JOINT — not a value binding, so
             nothing binds it at build time (bind it under a `param`)
E-REL-OVERRIDE relation replacement would strand a live articulated chain
E-REL-CYCLE  surviving attach ancestry forms a cycle
E-REL-AMBIG  rebuilt attach target is derived from multiple host parts
W-REL-OPAQUE attach target traces to one host only through an opaque user function
E-CONSTR     where not boolean / let cycle / param defined by let /
             param value outside its kind's math domain or its declared domain
E-TARGET     library code uses a non-portable op (target-polymorphism, §3.7)
E-IMPORT     import cannot resolve: missing file, cycle, or an invalid module (§4.1)
W-RANGE      param value legal but outside its kind's natural band
             (angle beyond ±tau, ratio outside [0,1], scale ≤ 0, zero-size); also a PLAIN number
             beyond ±tau where an angle goes: a rotation, `revolve`, `sector`, `arc`, `start:` of
             a `ring` or `radial`, `sin`/`cos`/`tan`, an angle parameter of a `fn`, and `over` of
             an angle channel. Plain = numbers and + − × ÷ of numbers, also behind the name of a
             `let`. A value with `°`, `◌`, `pi` or `tau` in it is not plain, so `2 * tau` is
             silent. The text shows both repairs: `30°`, or the same turns with `◌`
W-BEVEL-FLAT a `bevel` of a flat region: it has no effect, and the region stays as it is
W-FRAME-JUMP (review) one place of the source makes frames on both sides of the limit of the
             frame law (§3.7.1), by its copies, its callers or a param — state it with `up:`.
             A place in a library module has no row
I-BEND-LONG  (review) a solid that is longer than the path of its `bend`: its ends go on straight (§3.6)
W-CONST      a `param` pinned to a single value — cannot vary; use a `let`
W-LAYOUT     a `gap:`/`spread:`/`radius:` × count whose span leaves the chart, measured at
             the block anchor (frame centres, not footprint): flat face → frames fall off
             the edge; cylinder/cone → the layout wraps the barrel (legal but rarely meant
             — a world-space `ring` is clearer). Shrink/lower/`at:`-re-anchor, or use the
             RANGE form to fill (§3.8). spread/ratio-radius = phase-A static; metric gap
             needs realized extents → build-time (realizer), like the coplanarity reject.
I-ARRAY      ≥3 parts identical modulo a transform — use radial/linear/grid/place
I-MIRROR     a mirror-symmetric pair of parts — use `mirror axis:_ of {…}`
I-LET        a non-trivial sub-expression authored 2+ times — bind a `let`
I-FN         ≥3 INDEXED parts (`seg_0..n`) sharing one body, differing only in
             constants — bind the body once as a `fn` and call it per instance.
             The structural twin of I-LET, which matches TEXTUALLY and so cannot
             see stage bodies that differ in a number.
I-COUPLE     parallel joints with separate DOF params — couple to one driver (§10)
I-CARRY      a part depends on a moving host by coordinates/references but is outside
             the resolved attach/joint membership chain — express the relation with
             `attach`/`joint` so the rig carries it
I-UNIFORM    a `map` whose closure ignores its index — use a Uniform combinator
I-DOUBLE-SIDED  a standalone one-sided flat — maybe `double_sided` (back-cull)
I-SWEEP      a chain of segments that is a `sweep` along a path   [post-realize]
I-HULL       a group only used as one blob that is a `hull`        [post-realize]
N-MATERIAL-COUNT  a `finish` material list longer than its array, or than its list of parts —
             trailing entries unused
N-FINISH-OVERRIDE two `finish` statements on the identical target — the later silently wins
N-SINGLETON-ARRAY a replication combinator with a literal `count:1` — an array of one
S-BEVEL      a hard-cornered solid with no chamfer — `|> bevel` (opt-in style)
S-NAMEDARGS  a call with ≥3 positional args — name them (opt-in style)
S-CONSTS     a literal ≈ π/τ/ℯ/φ — use the named constant (opt-in style)
S-ANNOTATE   a non-obvious `let` with no sort annotation (opt-in style)
S-NAMING     a 1–2-char param/let/part name (opt-in style)
S-MAGIC      a literal repeated 3+ times — extract a name (opt-in style)
S-SQRT       `sqrt(x)` — use the `√x` shorthand (opt-in style)
```
Style rules are opt-in individually or via a **profile**: `art` (bevel),
`house` (namedargs, consts, annotate, naming, magic), or `all`. Named math
constants: `pi`/`π`, `tau`/`τ`, `euler`/`ℯ` (bare `e` is deliberately a FREE
author name), `phi`/`φ`, `plastic`, `supergolden`, `varpi`/`ϖ` (provisional —
tracked for usage, may be cut). UNICODE POLICY: every unicode spelling has an
easy-typed twin (`π`/`pi`, `ℯ`/`euler`, `ϖ`/`varpi`, `√`/`sqrt`) — symbols are first-class
for agents (an agent-forward language), ASCII twins serve human keyboards and
autoreplace. SCOPING: constants resolve LAST, at
the root scope — a declared name (param / let / DOF) at any scope SHADOWS a
constant of the same name (Env.lookup: locals → params → cache → defs → outer →
CONSTS), so a program means what its author declared. One file, one shape and one
block declare each name ONE time (`E-BIND`); only the joints have names of their own. Creating such a shadow is
itself warned (W-NAME-CONST): a scope where `pi` isn't π taxes every later reader.
An operation head is never captured (E-SHADOW-HEAD, RATIFIED by Alex 2026-10-21):
a CALLABLE binding may not take a head's name. The callable forms are a `fn` (a
call `h(…)` would run it, `call()` → `_maybe_fn`), a file-scope `shape` (a call
would instance it, `_resolved_subshape_call`), a `let` whose value is a fn, and a
fn or closure parameter that receives a fn. Both checkers refuse each one at its
binding; both evaluators refuse the same bindings with the same message
(`evaluator.py::_refuse_callable_head`, `eval.rs::refuse_callable_head`), so no
evaluation path depends on which of the binding and the built-in a call resolves
to. A `part`/`let` of a value/param/anchor/fn argument of a value with a head's
name is not callable: a call `h(…)` in its scope is the built-in, and no
diagnostic fires (GRAMMAR_SPEC §1.4).

**Five severity tiers** (wrong > probably-wrong > a-better-op > reconcile-intent > taste):

- **error** — the `E-*` set above. Blocks; a program with zero errors is **valid**.
- **warn** (`W-*`; `E-TARGET` outside a library) — legal, but usually a mistake.
- **improve** (`I-*`) — a *suggestion*: a valid program could use an operation the
  author may not know about. Many flagged cases are perfectly fine as-is, so it is
  never a warning. Suppressible as a group (`--no-improve`).
- **notice** (`N-*`) — VALID, but two declared parts don't line up the way the author
  probably intended: *reconcile against intent*. No defect is asserted and no fix is
  prescribed (unlike `warn`/`improve`), so a tool MUST NOT auto-rewrite it — it asks
  "is this what you meant?" (a material list longer than its array, a finish silently
  overridden, an array of one). Best-effort and explicitly non-exhaustive. Suppressible
  as a group (`--no-notice`).
- **style** (`S-*`) — taste/house-style. **Off by default; opt-in per rule**
  (`--style=bevel,…` or `--style=all`). Lets the art-direction rules (DESIGN.md
  chamfers) live in the same machinery without crying wolf.

warn, improve, and notice are on by default; style is off. None of
warn/improve/notice/style affect validity. Improvement detectors are conservative — they fire only on a
strong, specific signal, carry the *exact* rewrite, and disappear once applied
(`I-COUPLE` only while joints are independent; `I-UNIFORM` only while the index is
unused; never when a deliberate asymmetry like shoulder-vs-elbow differs in domain).

### 8.1 Two-phase emission (fast static checks before heavy geometry realization)

Diagnostics are emitted in two phases so the author gets a fast feedback loop and
can abort a compile early to fix cheap problems:

- **Phase A — static** (this checker, no realized geometry): parse, type/cap, DOF,
  constraint, kind-domain, and the *cheap structural* suggestions that read only the
  source AST (`I-ARRAY`/`I-MIRROR`/`I-LET`/`I-COUPLE`/`I-UNIFORM`/`I-DOUBLE-SIDED`/
  `I-PLANAR-CSG`, `W-*`, `S-BEVEL`). Emit these **first**. (`I-PLANAR-CSG` matches
  the thin-solid ring idiom `cyl o h ∖ cyl i h` syntactically — no geometry needed.)
- **Phase B — post-realize** (tooling; realized geometry available): suggestions
  that need realized geometry — `I-SWEEP` (a chain of segments is really a sweep)
  and `I-HULL` (a group is really a convex hull). The reference checker **defines**
  these codes but does not implement Phase B (it realizes no geometry); they run
  where geometry is realized.

Improvement detectors derive from the rewrite catalog
(`aitna_equational_rewrites.md` §5.1): each is a structure-improving rewrite
tagged with a tier and a phase, so the suggestion can quote the exact replacement
code the author should write.

Param kinds (§6 of the brief) are distinct numeric types. The checker types each
`param`/kind-annotated binding at its kind sort (`Angle`, `Distance`, `Length`,
`Count`, `Index`, `Scale`, `Ratio`, `Bool`), all members of the `Numeric` family
(freely interconvertible with `Scalar` for arithmetic). The hard math domain is an
`E-CONSTR`; the natural band is a `W-RANGE` lint; the default must lie in the
declared domain (`E-CONSTR`).

---

## 9. Animation channels & the `Ease` value sort

The animation-shaping surface: a `period:`/`rate:` timebase and a first-class
`Ease` value, both optional colon args on `animate` (in any order after the
mode). IMPLEMENTED — checker (types `Ease`, validates the timebase), evaluator
(`easing.py` curves), and renderer (ease shapes the per-frame sweep; period sets
GIF fps).

### 9.1 The discipline (what keeps animation declarative)

An animation channel denotes a **pure total function of normalized time**
`f : [0,1] → value`. The existing surface already obeys this: a `param`+transform
channel is `t ↦ transform(lerp(domain, t))`; a coupled DOF is `t ↦ dof_expr(driver(t))`.
The shaping additions below stay inside that contract:

> **INVARIANT.** Everything the animation surface adds is a pure, closed-form,
> total function of `t`. A feature that would require runtime STATE, an EVENT/
> trigger, or an unbounded INTEGRATOR is out of scope — it belongs to the engine
> that consumes Aitna's output, not to Aitna. (This is why a "spring" is admissible
> only as the analytic critically-damped step *response* `Ease`, never as a stateful
> integrator; and "noise" only as a deterministic seeded *periodic* function.)

### 9.2 `Ease` — a value sort

`Ease` is a VALUE sort (peer to `Scalar`/`Vec`/`Bool`; member of neither the
geometry sorts nor `Numeric`). Its denotation is total:

```
denote : Ease → (ℝ → ℝ)        canonical on t∈[0,1], typically valued in [0,1]
```

No new evaluation machinery — an `Ease` evaluates to a Python closure over a float,
exactly as a coupled `dof_expr` already does.

**Constructors** (all denote closed-form `f(t)`):

```
linear                                  : Ease           identity
sine | quad | cubic | back | bounce
   | elastic | spring                   : Ease           named family (base = .inOut)
e.in | e.out | e.inOut                  : Ease → Ease    family view (reflection/composition of a base)
bezier(x1, y1, x2, y2)                  : 4×Scalar → Ease  cubic-Bézier easing (control x's SHOULD lie in [0,1])
steps(n)                                : Count → Ease    n discrete stages
stops([v0, …, vk])                      : ONE list, or the values one by one → Ease
                                          (a list beside another operand is E-ARG)
linear(s0, s1@p1, …, sk)                : stops → Ease    piecewise multi-stop (CSS linear()): value sk at time pk
```

**Curve algebra** (pure combinators, `Ease → Ease` — the output is again a function
of `t`, so they compose freely):

```
reverse e          : Ease → Ease         e(1−t)  (a forward-then-back curve is `then e (reverse e)`)
remap   e lo hi    : Ease → Ease         rescale the OUTPUT range to [lo,hi]
clamp   e lo hi    : Ease → Ease         min(max(e(t), lo), hi): hold the OUTPUT in [lo,hi]
smoothstep e lo hi : Ease → Ease         u²(3 − 2u), u = clamp((e(t) − lo)/(hi − lo), 0, 1)
then    e1 e2      : Ease,Ease → Ease     CONTINUOUS: e1 maps output 0→½ over
                                          progress [0,½], e2 maps ½→1 over [½,1]
                                          (meets at ½; monotone 0→1, accel-decel).
                                          NB: named `then`, not `chain` — `chain`
                                          is the geometry chain combinator.
```

`remap`, `clamp` and `smoothstep` are the texture point functions of §3.8, lifted over time
instead of over the surface. The Ease is the FIRST argument, `lo` and `hi` are numbers, and the pipe
form inserts the Ease (`back.out |> clamp(0, 1)`). Both checkers type them with the
texture rules for arity and bounds: three positionals and no named argument (else
`E-ARG`), a bound that is not a number is `E-SORT`, and `smoothstep` with two equal
literal bounds is `E-ARG`. `clamp(back.out, 0, 1)` removes the overshoot of `back.out` and
keeps every sample that is already inside `[0, 1]`. On the wire, an Ease is a label only
(`ChannelRec.ease`, the call head: `clamp`); every consumer samples the curve before the
wire, so these maps need no IR change.

`pingpong` stays an `animate` **mode** (about the timeline); `mirror` is about the
curve — the two are kept distinct to avoid overloading one concept.

### 9.3 Attachment to `animate`

`ease:` and `period:`/`rate:` are optional colon-named args on `animate` (one
uniform arg rule, §1 — a named arg is always `name:value`):

```
animate spin  loop          period: 2.8  ease: sine.inOut
animate elbow over -0.7..0.7 pingpong    ease: bezier(0.3, 0, 0.2, 1)
```

- **One line for one motion.** A second `animate` of the same joint or param is `E-ANIM`, also
  when one line has the name of the joint and the other the name of its DOF. Two clips can each
  have one (§9.3.1). An `animate` of a `spin`
  replaces the loop of the `spin`.
- **The name.** `animate NAME` drives the joint NAME; else the param NAME; else the
  one joint whose DOF has the name NAME (`anim.rs::animated_joint`). A DOF name that
  two or more joints have is `E-NAME`, and so is the name of a coupled DOF: animate the
  param that it follows. Where NAME is a joint or a param and also the DOF of another
  joint, `I-ANIM-NAME` names the joint that does not move.
- **Two params of one joint.** The DOF `-> s = f(a, b)` with `animate a` and `animate b` is ONE motion:
  at the time `τ` it is `f(a(τ), b(τ))`, with every channel of the clip at its value, and not a motion of `a` with
  `b` at rest. The export samples it at each key and looks for its jumps on this path (`anim/together.rs`).
  A line on the joint AND a line on a param of it in one clip or one sequence are two motions, `E-ANIM`. So are a `once` line and a
  line that repeats outside the clips on two params of one joint: they are two animations of the file.
- **In an instance.** The `animate` lines of a shape play in each instance of it, at each
  depth. A param that the shape animates runs on the clock of the shape in each instance
  that leaves the param out, so these instances show one motion. An instance that gives the
  param a value has no such line: `gun(flex: 0.5)` stands still, and `gun(flex: q)` follows
  `q`. A joint that a param of the outer shape drives follows that param (`anim.rs::Clock`,
  `evaluator.py::assembly_clocks`).
- `ease:` defaults to `linear`; it must infer to `Ease` (else `E-SORT`).
- An easing-family word at an **Ease position** names its curve, whatever binding
  has its name (RATIFIED by Alex 2026-10-21; GRAMMAR_SPEC §1.4). The Ease
  positions are the root of the `ease:` value and, inside it, the base of a
  `.in`/`.out`/`.inOut` view, the first argument of `reverse`/`remap`/`clamp`/
  `smoothstep`, both arguments of `then`, and the subject of a pipe into one of
  the three maps. A `let` hop is not one: `ease: tame` reads `tame`, and `tame`'s
  value scopes as usual. With a binding of the word in scope, `W-EASE-WORD`
  names that binding. The value is one operand: `ease: e |> clamp(0, 1)` is
  `E-PARSE`, and the message names the two spellings that parse,
  `ease: (e |> clamp(0, 1))` and `ease: clamp(e, 0, 1)`.
- `mode:` (`loop`/`pingpong`/`once`) defaults when omitted: an `angle`-kind
  channel loops a full turn; else a channel with a bounded domain ping-pongs;
  else it plays once. (`render.sweep_values` and `rigmath.sweep_value`,
  mirrored in the Rust `rigmath::sweep_value`.)
- `period:` (seconds per cycle, a bare number) or `rate:` (cycles per second)
  sets the timebase; absent ⇒ `rigmath.DEFAULT_PERIOD` seconds per cycle
  (`W-ANIM-PERIOD`, §9.5, for a `loop`/`pingpong` channel). They are mutually
  exclusive (`period:` = 1/`rate:`) — both is `E-ANIM`; a non-positive literal
  is `E-CONSTR`. (Aitna has no unit suffixes; seconds is a plain Scalar.)
- The channel's value at wall-clock time `τ` is `lerp(domain, ease(phase(τ)))`,
  where `phase` is the mode's timeline map (`loop`: `frac(τ/period)`; `pingpong`:
  triangle; `once`: clamp). `ease` shapes ONLY the normalized progress — it never
  sees `period`, so timebase and shape are orthogonal.
  A range can go down (`over 1..0`), and a range with no width holds its value.
- A baked clip, a tracks table and a material clip bake under the CURRENT param
  values of the build: each sampled key binds those values, then the channel at
  the key value. A build that states no value (the CLI, which has no slider)
  binds every param at its default. A slider that the build states reaches
  every key, so the clip describes the design that the build realizes. The
  channel binding wins over a build value for the same param name.

### 9.3.1 `clip`: the lines that play together

```
clip wave = {
  animate shoulder once period: 2
  animate wrist    pingpong period: 0.5
}
clip nod = { animate neck once period: 1 }
animate fan loop period: 1
```

(RULED by the user, 2026-12-31.) Let `Q` be the set of all values of the channels, and `q₀` the rest value of
each one. A clip `c` is a path `γ_c : [0, T_c] → Q`. A player runs one clip at a time.

- **At rest.** A channel that `c` does not name stays at `q₀`, for a clip that plays alone.
- **The time.** With a `once` line, the clip plays ONE time: `T_c` is the longest period of its `once` lines, a shorter
  `once` line holds its end, and a line that repeats runs until `T_c`, also in the middle of its cycle. A clip with no
  `once` line repeats, and `T_c` is the common period of its lines. All lines count, whatever they move. A line with no
  period in a clip that plays one time has `rigmath.DEFAULT_PERIOD`.
- **The lines outside** give two more motions, `loop` for those that repeat and `once` for the others. `loop` runs under each
  clip, on its own clock. `once` is a motion of its own and does not run under a clip.
- **One motion for each joint.** A joint that moves in a clip and outside the clips is `E-ANIM`: the player would give it
  two motions. That is a joint that both lines name, a param that both name, or a joint whose coupled DOF follows such a param.
  One joint can have a line in each of many clips.
- **Names.** The clips of a shape have a namespace of their own. Two clips with one name are `E-NAME`, and so are the names `loop`,
  `once`, `material` and `material_once`, which the exported file uses for the lines outside.
- **An instance brings its clips.** The clip `grab` of `part tool = gripper()` is `tool__grab` in the host, at each depth. The
  copies of one layout share the name, so they play together. A clip of the host that does not name a joint of the instance holds it at
  rest. When two clips of the assembly get one name in this way, the build refuses the shape with `E-NAME`.
- **A param of an instance in a clip.** All instances of a shape that leave a param out share its motion (§9.3), so a clip of one
  instance would move the others. When a clip of each of two instances moves one such param, the build refuses the
  shape with `E-ANIM`. The repair is to give the param in the call, `gripper(close: q)`, and to put `animate q` in a clip of the host.
  The copies of one layout are one instance here.
- **A `spin` that a clip animates** gets no automatic loop.
- **What reads them.** The export writes one animation for each clip. The review plays each clip with `loop` under it (`W-CLASH` names the clip).
  A view that plays one thing (the editor, the viewer, `render --anim`) plays the first clip with `loop`. The reader can choose another clip in the
  editor and in the viewer (`BuildSession::show_clip`). The twins are
  `anim.rs::{sets_of, shows, in_view}` and `clips.py::{clip_sets, shows, view}`.

### 9.3.2 `rangeset`: the joints that move together

```
rangeset cut  = [blade_out, lift over 45°..90°]
rangeset park = [lift, blade_out = 0]
rangeset service = [blade_out, lift = 90°]
```

(RULED by the user, 2026-12-31.) Let `Q` be the set of all values of the free axes: the joints with a free DOF, and the params that
a coupled DOF follows. A `rangeset` `M` states a box `B_M` in `Q`. Its entries take each value of their ranges in each combination, and each axis that
it does not name is at rest. It gives no motion and changes no geometry. Only the review reads it.

- **An entry** has the name of an axis, resolved as in `animate`: the joint, else the param, else the one joint whose DOF has the name. A
  joint with a coupled DOF is `E-NAME`, and the message names the param that it follows. `NAME` takes the declared range,
  `NAME over lo..hi` a part of it, and `NAME = v` holds the axis at `v`. An axis with no declared range needs one of the last two (`E-ARG`).
- **Errors.** One axis two times in one set, and a value outside the declared range, are `E-ARG`. Two sets with one name are `E-NAME`.
- **What the review promises.** For a shape with sets, `W-CLASH` at the `mechanism` tier is a clash at a pose of

  `R = ⋃ γ_c ∪ ⋃ B_M ∪ ⋃ L_i`

  where `γ_c` are the clips (§9.3.1), and `L_i` is the range of an axis `i` that NO set names, with the others at rest. An axis that a set
  names is not tested alone: with the blade out, the boom at rest can be a pose that never happens.
- **`I-REACH`** is a clash at a pose of the box of all axes and at no pose of `R`: the parts CAN meet there, and nobody promised that they
  do not. The review gives one row with the number of pairs, or one row for each pair on request.
- **With no set, `R` holds the box of all axes.** An omission makes no fault quiet.
- **An instance.** The sets of a shape count where that shape is the subject of the review. A host does not read the sets of its
  instances. A set of the host names an axis of an instance as in §9.3.4.
- **`I-COUPLE` is silent** for a joint that a set names: the author said with which joints it moves.
- **The poses are samples**: for a set, each moving axis at its two ends with the others at rest (or at the end of the range that is nearest to rest), and
  the low-discrepancy points of the box (`clash.rs::mixed`, `clash.rs::Planner::promised`, `render.py::_clash_poses`).
  The Rust review also searches each pair of parts for a contact in the same box (`clash/seek.rs`). It adds poses, and the test of a pose is the same.

### 9.3.3 `sequence`: clips one after the other

```
sequence extend = [
  { animate door once period: 1 },
  { animate leg over 90°..0 once period: 2 },
]
```

(RULED by the user, 2026-12-31.) Let `[c₁, …, cₙ]` be the list, and `T_c` the length of a clip (§9.3.1). The clip `cᵢ` starts at
`sᵢ = T_{c₁} + … + T_{cᵢ₋₁}`, and the sequence is a path `γ : [0, sₙ + T_{cₙ}] → Q` that plays one time. For an axis `j`, take the steps
that name it:

- in such a step, `j` has the value that the clip gives at `t − sᵢ`, and from its end on it holds the end value;
- before the first such step, `j` has the first value of that step (**the rule of the starting value**);
- if no step names `j`, it is at rest.

So the pose is a function of `t` and of the program, and no step reads the pose that another one leaves.

- **A step** is the name of a clip of the shape, or a block of `animate` lines, which has the meaning of a clip and exists only in its
  sequence. A clip that a step names stays an animation of its own.
- **Errors.** A step with no `once` line has no end, and a step that names a sequence, are `E-ANIM`. A step that names no clip is `E-NAME`.
  Sequences and clips share one namespace.
- **`W-ANIM-JUMP`**: a step starts a joint or a param at another value than the one that it has. The checker reads constant ranges only, and an
  `ease:` that is a named curve. It is a warning in every tier, because a jump renders. `# aitna-ignore: W-ANIM-JUMP` on the line of the
  step keeps that one jump.
- **Each reader of a clip reads a sequence as a clip**: the export, the review, a view, an instance (`gears__extend`). The lowering is
  `anim.rs::lower_sequence` and `clips.py::lower_sequence`: one `once` line for each axis, whose curve runs the steps. The review takes its
  number of samples for each step.

### 9.3.4 `left.swing`: a joint of an instance

`animate PATH …`, in a clip and in a step too, and an entry `PATH …` of a `rangeset`. `PATH` is `p₁.p₂. … .j`: `p₁` is a part of this shape, each next `pₖ`
is a part of the shape that `pₖ₋₁` instances, and `j` is a joint of the last one.

- **`j` is the name of a joint**, and not of its DOF. A param of that shape, a joint with a coupled DOF, a name that the shape does not have and a
  part that is not there are `E-NAME`. The checker says so where it can see the shape. For an array and for a shape of another file, the build does.
- **An array is each of its copies.** `J(PATH)` is the set of the joint ids that give `PATH` when the numbers of the copies are left out:
  `cranes::0__unit::swing` and `cranes::1__unit::swing` for `cranes.unit.swing` (`anim.rs::member_joints`, `evaluator.py::member_joints`). A line is one
  channel for each joint of `J`, and an entry is one axis for each.
- **The unit is that of the joint.** `over` is in the unit of its DOF, and a scale of the instance stretches it with the rail.
- **A line outside the clips replaces** the line outside the clips that the instance brings for this joint. The clips of the instance stay.
- In the IR, the row of `channels` and of `rangesets` has the id of the joint. The wire has no path, so it does not change.

### 9.4 Presets are modules, not a feature

There is no preset system: a preset is a named `Ease` value or an animation `fn`
bound in a library and IMPORTED (§4.1). An "idle/emotion library" is just `Ease`
values + `fn`s returning eased `animate` blocks:

```
-- lib/idles.aitna
let calm: Ease = sine.inOut
fn breathe(amp: distance): … = { … animate … ease: calm … }
-- asset.aitna
import "lib/idles" as fx
animate hover loop period: 3 ease: fx.calm
```

The broader `signal → ease → map → blend` algebra is already expressible: coupled
DOF is `signal → map`, additive `dof_expr` arithmetic is `blend`. The `Ease` value
is the one missing shaper; `period:`/`rate:` is the one missing timebase.

### 9.5 Diagnostics

```
E-SORT       ease: arg (or an Ease combinator operand) is not an Ease
E-ANIM       an animated value changes the triangles of a mesh: an argument of a head that
             makes a shape, by name or by position (`vocab.builds_mesh`), or a count of parts.
             A size of a head of `vocab.RESIZES` keeps the triangles and is legal. A piece that
             moves or changes its size under a boolean, a weld, a `bevel` of a solid or another
             head outside that set is E-ANIM too. A second `animate` line for one joint or param too
E-ANIM-TARGET  (export) the GLB cannot show a motion of a legal program: it is a shear, the
             triangles change, the axis of a joint moves, or the surface is more than 1e-4 of
             the size of the part from its exact place, at a key or between two keys. The
             message has the part, the reason or the distance, and the second. `--force` writes
             the file with that difference
E-ANIM       period: and rate: given together (mutually exclusive)
E-CONSTR     period:/rate: literal ≤ 0
W-EASE       Bézier control x outside [0,1] (non-monotonic time) — lint, not error
W-EASE-WORD  an easing word at an Ease position with a binding of its name in
             scope — the word names the curve, so the binding is not read there
W-ANIM-DEAD  an animated param reaches NO output (not referenced by any part /
             anchor / surface / joint coupled-DOF) — the channel is a silent
             no-op; feed it into a transform or a joint DOF
E-DECODE     an image leaf has no determined decode: it is read as a colour AND
             as a scalar with no `decode:` stated, or an importing file reads a
             library image with no stated decode at a scalar slot (§ appearance,
             "The image leaf")
E-TEX-CHANNEL  a composed texture (a `mix`, `smoothstep`, `clamp` or `remap`
             result, or a texture `*`, `+`, `-`) is at `emission:`.
             The texture sort realizes composed textures at `base_colour:`,
             `roughness:`, `metallic:` and `normal:` only.
E-TEX-METRIC  a `pitch:` texture (it repeats per metre) is under a `uv:chart`
             finish on a conical or a spherical surface, whose chart has no metric
             scale. Use `scale:` on that texture, or a metric mapping (`uv:box`).
I-ANIM-OVER  `over A..B` repeats the channel's declared domain — drop it (use
             `over` only for a SUB-range). Applies to param AND joint channels,
             since a joint's DOF domain backfills when `over` is omitted.
I-ANIM-NAME  `animate NAME` drives a joint or a param, and NAME is also the DOF
             of another joint (or, for a joint, the name of a param). The row
             names what does not move, and the line that moves it (§9.3).
W-ANIM-PERIOD  a `loop`/`pingpong` channel (declared or default-resolved, §9.3)
             with no `period:`/`rate:` gets `rigmath.DEFAULT_PERIOD` seconds
             per cycle at export — a duration the program never states.
             Declare `period:` (or `rate:`) to state the real speed and
             silence this. A `once` channel plays its domain exactly once
             regardless of period, so it never fires this.
W-PHASE-SEAM  a layout adds a step per copy to an `angle` param that `animate … loop`
             drives (`gait + i * step`), and the steps over the closed layout do not
             add to a whole number of turns at the defaults of the params. A `ring`
             and a `radial` close after `count` copies, also as the frames of a
             `place`; a `mirror` closes after 2, so its step is 0 or a half turn. A
             step that is not a number at check time is not judged. I-CYCLE is its
             companion: a body that reads the index of the copy only as `mod(i, k)`,
             with one literal `k` from 2 to 6, is the list `of [a, b, …]`.
W-ALTERNATE  a list `of [a, b, …]` goes round a closed layout, and the count is no
             multiple of its length, so two entries meet out of turn at the join. The
             layouts are `ring` and `radial`, also as the frames of a `place`, and a
             `linear` with no `offset:` along a path that the text shows as closed
             (`circle`, `rect`, or a `catmull` or `polyline` that ends at its first
             point).
W-ANIM-MATERIAL  an animated param reaches an argument of a `texture(...)`
             leaf, a `pattern(...)`, a `mix(...)`, a `smoothstep`, `clamp` or
             `remap`, or an operand of a texture `*`, `+`, `-` (a side holds a
             texture head, or names a `let` of the body that does). No realizer
             animates a texture leaf, so every export
             freezes it at the param's default. The realize review uses the
             same code for a material channel that an export does not carry.
```
A param that is an `animate` target is a displacement CHANNEL, so the
degenerate-zero `W-RANGE` (a length resting at 0) is suppressed for it — 0 is the
rest position, not a zero-size geometry.

### 9.6 Out of scope (engine layer, per the §9.1 invariant)

Triggers/events, stateful spring INTEGRATORS, true non-repeating noise, runtime
"emotion-bias" graphs, an imperative channel mixer. Each either has a pure reframe
already covered (spring → analytic response `Ease`; noise → seeded-periodic) or
stays behind the invariant line.
