# Value-returning `map` — a generic homogeneous codomain

**Date:** 2026-08-16
**Status:** DESIGN, not started. Nothing here is ratified. **RED-TEAMED
2026-08-17, verdict NOT SAFE TO BUILD FROM AS WRITTEN — a rewrite is pending.**

> **Read this before acting on any section.** A subagent red-team on 2026-08-17
> verified every file:line citation and probe here and returned 14 findings. Two
> change the conclusions:
>
> 1. **§4 steps 1 and 2 are in the wrong order.** Step 1 (an `E-SORT` on a
>    non-geometric `part`) is NOT separable. `_map_faces_edges_elem` returns an
>    element type only for a `faces`/`edges` source, so a legitimate geometry map
>    over a bound solid group (`map(g) of { x -> x |> move(…) }`) types its
>    element as `Scalar`. Shipping step 1 first would refuse a program whose
>    realizer produces geometry. Step 2 is a prerequisite and grows from "add
>    tests" to "thread the domain element type into the binder".
> 2. **§3.3's invariant is already violated.** `finish` gates on `.sort` and never
>    `.elem`, and `surface` has no gate at all; a `Finish` node whose target is a
>    list of numbers reaches the IR wire in both kernels. The bounding property
>    needs THREE gates — `part`, `surface`, and `finish`'s target — each
>    recursing into `Type.elem` and each treating `Any` as passing.
>
> Also open: §3.1's "sort JOIN" describes machinery that does not exist and
> duplicates the spec's `Group{Uniform}` law (op-sem §3.5); §2's `ramp` example
> declares `: scalar` where the value is a `Ratio` (`DECISIONS.md`, "An ORDINAL
> under arithmetic is a MEASURE"); §6 understates the `_map_over` collision with
> the collections plan; `map(count: 0)` breaks §4 step 6's dispatch; §3.2's
> consumer table omits `surface`, `emit`, the stamping `of`-bodies and the module
> export surface; `I-UNIFORM` misfires on the collection form; §1 overstates two
> of its four rows; and the `checker.py` citations have drifted ~23 lines behind
> three 2026-08-17 commits to that file. §3.4 is also filed out of order, before
> §3.3.
>
> The corrections are NOT folded in yet. Treat every section below as evidence,
> not as a build order.

> Trigger: `AUTHORING_ISSUES.md` AF-26. A port of a generative-art sketch wanted
> a computed list of points for a `catmull` rail. No expression in the language
> builds one. The survey below shows why: `map` is a one-way valve — it accepts
> values and returns only geometry — and the checker does not say so.
>
> This plan owns ONE question: what may a `map` return? It does not own tuples,
> `zip`, `enumerate`, or destructuring binders. Those are
> `agent-plans/2026-07-11-collections-and-zip.md`, and §6 states how the two meet.

---

## 1. The measured state (2026-08-16)

Four layers disagree about what a `map` denotes. Every row is a probe run on
this commit, against both kernels.

| Layer | What it says | Evidence |
|---|---|---|
| Cheatsheet | `map(coll) of { x -> f(x) }` is the value functor — "closure gets each VALUE" | `spec/aitna_cheatsheet.md`, combinator table |
| Checker comment | "`map` is the value functor; `place` poses" | `checker.py:6588` |
| Checker behaviour | ACCEPTS a value body and types the result `Group(τ)` | `checker.py:6623` returns `group_of(elem, UNIFORM)` where `elem = _block_elem(e)` |
| Python realizer | sort-agnostic, but only on one of the two paths | `_map_over` (`bpy/evaluator.py:3913`) collects `self.eval(closure.body)` at any sort; the count form never reaches it, it goes to `_stamp` |
| Rust realizer | refuses the collection form, crashes on the count form | `eval.rs:2295` ("not ported"); `eval.rs:308` "expected geometry, got Num(0.1)"; `eval.rs:1223` cannot evaluate a bare list of numbers |

Three probes, all VALID in BOTH checkers, none of which realizes:

```aitna
m6 = shape { part x = map(count: 3) of { i: index -> i * 0.1 } }
```
A `part` holding a list of numbers. `aitna realize` → `expected geometry, got Num(0.1)`.

```aitna
m3 = shape {
  let base = [0.05, 0.09]
  let big  = map(base) of { r -> r * 2 }
  part x = map(big) of { r -> cyl(r, 0.4) |> move((r*8, 0, 0)) }
}
```
`aitna realize` → `cannot evaluate List([...])`.

```aitna
m2 = shape {
  let rs = map(count: 3) of { i: index -> 0.1 + i * 0.05 }
  part x = map(rs) of { r -> cyl(r, 0.4) |> move((r*8, 0, 0)) }
}
```
`aitna realize` → `expected geometry, got Num(0.1)`.

The corpus never exercises the mode. `grep "map(\["` over `aitna/eval`,
`aitna/assets` and `aitna/gallery` finds nothing. A documented construct with no
user and no gate is how a hole this wide stays open.

**One check already works.** A boolean operator refuses the group:
`ns ∪ cube(0.2)` reports `E-SORT: '∪' needs Solid operands, got Scalar`. So the
element sort does travel; the failure is that `part` never looks at it. (That
probe read `Index` when this file was written, on 2026-08-16. It reads `Scalar`
from 2026-08-17 — see `DECISIONS.md`, "An ORDINAL under arithmetic is a
MEASURE". The finding is unchanged: the boolean gate sees the element sort.)

---

## 2. What an author cannot write, and why it matters

```aitna
let pts = map(count: 40) of { i: index -> point(r*cos(i*tau/40), r*sin(i*tau/40), i*pitch) }
part rail = sweep(disc(0.02)) along (catmull(pts))
```

A parametric helix. The cheatsheet teaches exactly this ("Points may be
COMPUTED, not just literals") and is correct about ONE point and wrong about the
list. Every constructor that reads a list of values — `catmull`, `polyline`,
`polygon` — can only read a list a person typed. `AF-25` blocks the same idiom
one step earlier, at the call site, by testing the AST node instead of the sort.

Second payoff. `2026-08-11-closure-context-and-derived-bindings.md` §9 J chose
(Alex, 2026-08-12) that `fraction` is a producer and not a binder role, and
named `ramp` as the producer. With a value codomain, `ramp` needs no builtin:

```aitna
fn ramp(n: count): scalar = map(count: n) of { i: index -> i / n }
```

A language law becomes an ordinary function an author can read and replace. That
is the strongest argument for this change: it removes a builtin from the
language surface rather than adding one.

---

## 3. The design

**The codomain of a `map` is `Group(τ)` for the homogeneous sort `τ` its closure
body yields.** Nothing else changes. `Group(τ)` is already generic in `τ`
(`types.py:109`, the `elem` field), so this plan adds no sort and no syntax.

### 3.1 Homogeneous, and only homogeneous

Every element of one `map` must share one sort. A body that yields a `Solid` at
one index and a `Distance` at another is `E-SORT`. Two reasons:

- A heterogeneous product is the tuple, and the tuple belongs to the collections
  plan. Two spellings for one idea is the thing to avoid.
- The shipped `of [disc, quad]` cycle is a LIST LITERAL consumed per copy, a
  different construct with its own rules. It is not a `map` codomain and this
  plan does not touch it.

Homogeneity is checked as a sort JOIN over the body, not per element: the
checker infers one body type already, so the check costs nothing.

### 3.2 Consumers split into two families

| Family | Demands | Members |
|---|---|---|
| Geometry | `τ <: Shape` | `part`, `finish`, `∪ ∩ ∖`, every per-element shape op, `weld`, `hull` |
| Value | its own sort | `catmull`/`polyline`/`polygon` (points), `group`, a `map` domain, `connect` |

The one new law is in the first family, and it is the AF-26 bug: **a `part`
requires a `Shape`**. Today `part x = map(count:3) of { i: index -> i*0.1 }`
passes both checkers. It must not.

### 3.4 Stating the element sort: `Group<τ>` (Alex, 2026-08-17)

The language cannot state a parameterized sort. `sort_ann ::= SORT | IDENT`
(`spec/GRAMMAR_SPEC.md:446`) admits one token, and `ann_type` maps that token
through `ANN_SORT` (`checker.py:285`). So `Group` resolves to `sort=Group,
elem=None`: an author can say a value IS a group and cannot say what it holds.
`fn ramp(n: count)` in §2 has no statable return type for that reason.

**The spelling is `Group<τ>`, and `Group<τ₁, τ₂, …>` for a heterogeneous
group.** Alex chose the angle bracket, and the heterogeneous form is what makes
the choice correct rather than borrowed.

**It does not give `<…>` a second meaning.** The delimiter law (cheatsheet,
"one bracket, one meaning") assigns `<a, b, c>` to the enumerated param domain:
`count in <3,4,6>` is a count that is ONE OF three values. `Group<Solid,
Surface>` is a group whose element is ONE OF two sorts. That is the same law at
the type level — an enumerated set of alternatives — not a new one.
`Group<Solid>` is then the one-alternative case, which is exactly what
`Group{Uniform}(Solid)` means in the op-sem (§3.5). Parentheses would have
taken a second meaning; the angle bracket takes none.

**Measured lexing (2026-08-17, `lexer_postfreeze.lex`).** `Group` and `Solid`
already lex as `SORT`, so the pieces exist:

```
x: Group<Solid> = y          SORT(Group) < SORT(Solid) > = IDENT(y)     OK
x: Group<Solid, Surface> = y SORT(Group) < SORT(Solid) , SORT(Surface) > =  OK
x: Group<Group<Solid>> = y   … > > =                                    OK (no `>>` token)
x: Group<Solid>= y           … SYM(>=) …                                HAZARD
```

**The one hazard is maximal munch, and it is not new.** A glued `>=` closes
nothing: `Group<Solid>= y` lexes `>=`. `GRAMMAR_SPEC.md:214` already documents
the identical case for choice sets (`<3,4,6>= 4`), requires the space, and
states that the parse error steers. The cost of this section is that the hazard
moves from the rare `param … in <…> = default` position to the common
`let x: Group<τ> = expr` position. The corpus writes `let r: Solid = …` with
spaces already, so no asset changes; the parse error must name the missing
space, and the cheatsheet must carry the rule next to the delimiter table.

Second interaction: `GRAMMAR_SPEC.md:334` carves out a trailing bare `<` or `>`
from line continuation. An annotation cannot be split across lines at the
bracket. Annotations are short, so this stays a documentation point.

**Open, and out of this plan's scope.** A heterogeneous `Group<τ₁, τ₂>` needs
the checker to REFUSE auto-distribution over it, which op-sem §3.5 already
rules for a `Group` with an unknown element type. Whether the enumerated form
also lets a per-element op distribute when EVERY listed alternative supports it
is a new question. This plan needs only the one-alternative form, so it builds
`Group<τ>` and leaves the arity-2-and-up form declared but unimplemented — an
`E-ARG` until somebody designs the distribution law.

**A related defect this section uncovered — now FIXED (2026-08-17).**
`ANN_SORT` mapped `"Shape"` to a string no branch read, so `ann_type("Shape")`
returned `sort=Any` and `let a: Shape = 0.5` checked clean in both kernels.
`Shape` is now the checked UNION of the geometric sorts (`DECISIONS.md`,
"`Shape` is the UNION of the geometric sorts"; `types.SHAPE_SORTS`). §3.2's law
("a `part` requires a `Shape`") is therefore statable, and §4 step 1 can be
written against it.

### 3.3 The invariant that bounds the whole change

**No value list crosses the IR boundary.** A value list is a build-time
intermediate. Some constructor consumes it before anything becomes a part, and
§3.2's `part` gate makes that a checked property, not a hope. So:

- the IR wire is unchanged, and `aitna/golden/ir_wire/*.json` needs no re-bake;
- the GLB, the rig and the materials layer see nothing new;
- the change is confined to the checker and the two evaluators.

If a later step wants a value list to survive into the IR, that is a different
plan and it must argue for itself.

---

## 4. Build order

Each step stands on its own and is separately shippable.

1. **Close the `part` hole.** `E-SORT` when a `part` body is not a `Shape`, in
   both kernels, with the corpus probe `m6` above as the pin. No new capability.
   This alone converts a silent realizer crash into a diagnostic, and it is the
   step to take even if the rest of the plan is never built.
2. **Verify the element sort the checker infers.** `_block_elem` produces
   something today (`ns ∪ cube` reports `Index`), but nothing tests it for a
   value body. Add the tests before relying on it. (The reported sort came
   through `i * 0.1` as `Index`. That was a separate kind-propagation question,
   and it is now SETTLED: an `Index` operand erases to `Scalar` under every
   arithmetic op — `DECISIONS.md`, "An ORDINAL under arithmetic is a MEASURE",
   2026-08-17. The same probe now reports `Scalar`.)
3. **AF-25 — gate the point-list arguments on the SORT, not the AST node.**
   `checker.py:5962` tests `isinstance(e.pos[0], A.ListLit)`. Until that moves,
   a computed list cannot reach a rail even after this plan lands. Prerequisite.
4. **Give the Rust evaluator a value list.** `Val` (`eval.rs:242`) has eight
   variants and none of them is a list; geometry groups ride `Geo::Group`
   instead. A `Val::List(Vec<Val>)` is the concrete port cost, plus the arms
   that consume it. This is the largest step, and `eval.rs:1223` ("cannot
   evaluate List") is its smallest first test.
5. **Port `_map_over`.** `eval.rs:2295` refuses the collection form outright.
   The reference (`bpy/evaluator.py:3913`) is already sort-agnostic, so the port
   is a transcription once step 4 exists.
6. **Dispatch the count form on the BODY, not the argument.** `_call_map`
   dispatches on its first argument: a number selects `_stamp`, which builds
   geometry. A value body must route to the collecting path instead. The
   evaluator learns the body sort from the first element it evaluates; the
   checker knows it earlier and must agree.
7. **Corpus and conformance.** One asset that uses a computed rail, registered
   the usual way, plus the three probes above as diagnostic pins in both
   kernels. Without a corpus user this construct rots again.

---

## 5. Risks

- **Step 6 is the one with a real design question.** Two dispatch sites (checker
  and evaluator) must reach the same verdict about a body they inspect
  differently. A disagreement is exactly the divergence class the same-source
  gate exists to catch, so the gate is the test.
- **Step 1 may break a corpus asset that leans on the hole.** The grep says no
  asset uses a value `map`, but nothing yet says no asset has a non-`Shape`
  `part` by another route. Measure before landing.
- **Scope creep toward laziness.** `map(count: 10000)` of values is cheap;
  `map(count: 10000)` of solids is not. This plan changes neither. Any
  streaming or lazy evaluation is out of scope.

---

## 6. Relation to the other threads

- **`2026-07-11-collections-and-zip.md`** owns tuples, `zip`, `enumerate` and
  destructuring binders. That plan needs a `Tuple` sort merge; this one needs no
  new sort. So this plan is the SMALLER and independent half, and it can land
  first. `zip` then reads two collections, which this plan lets an author build.
- **`2026-08-11-closure-context-and-derived-bindings.md`** §9 J chose the
  producer direction for `fraction`/`count`. §2 above shows the payoff: `ramp`
  becomes an ordinary `fn`. The ordinal binder is untouched — it stays on every
  head, as that file measured (27 of 28 declared ordinals are referenced, always
  by arithmetic).
- **`2026-08-01-resolution-invariant-denotation.md`** is NOT this plan. A
  computed list of points is still a sampled curve. An exact parametric curve in
  the value layer is that plan's question, and this one makes no claim on it.

## 7. How this file retires

Step 1 retires into `DECISIONS.md` as a one-line law ("a `part` requires a
`Shape`"). Steps 4 to 6, once shipped, move this file to
`agent-plans/completed/`. If the codomain change is refused, the reason goes to
`DEFERRED.md` with the trigger that would re-open it, and step 1 ships anyway.
