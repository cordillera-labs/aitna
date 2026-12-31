# Value-returning `map` — a uniform codomain

**Date:** 2026-08-16
**Status:** DESIGN, not started. Nothing here is ratified, except the `part` gate of §3.3, which is RULED
and BUILT (2026-12-31; `DECISIONS.md`, "A `part` is geometry").
**Revision:** rewritten 2026-08-17 across two plan red-teams and a grammar
red-team on §3.4. Re-scoped 2026-08-18 so §4 step 1 defers to `TECH_DEBT.md`
instead of restating it, then corrected against a THIRD plan review whose
question was "could an implementer build step 1 from this without rediscovering
anything the hard way". All findings are folded in. Two DECISIONS are marked
OPEN RULING in §4 step 1 and are Alex's to make before the build starts. §3.4
remains UNRATIFIED because it changes a frozen grammar; the rest of the file is
design ready for a build decision.

> **Citations here name SYMBOLS, not line numbers** (policy set 2026-08-18).
> The third review found every `checker.py:NNNN` in this file 50 to 90 lines
> stale, with several landing on plausible unrelated code — this session alone
> moved that file three times. `TECH_DEBT.md`'s closure-binding entry and
> `DECISIONS.md`'s `Shape` entry carry the same drift; re-pin them by symbol when
> you next touch either.

> **What the second red-team changed**, so a future reader knows which claims
> were tested and which were merely written. §3.3 asserted three OUTPUT gates and
> claimed they bounded the change. They do not: `attach` and `joint` are gates 4
> and 5 (and `joint` reaches the RIG), and any head that types geometrically over
> a `Group` without reading its element launders a value list past every output
> gate. §3.3 also mis-stated `is_shape`, which refuses a top-level `Any` — five
> corpus parts would have broken. §4 step 1 was silent on the Rust half, which
> does not exist. And AF-25 was ordered BEFORE the evaluator could consume a
> value list, which would have turned a clean `E-ARG` into a second silent
> realize crash.

> **What this plan owns.** One question: what may a `map` return? It proposes
> that a `map` returns `Group{Uniform}(τ)` for whatever τ its closure body
> yields, not geometry alone.
>
> **What it does not own.** Tuples, `zip`, `enumerate` and destructuring binders
> belong to `agent-plans/2026-07-11-collections-and-zip.md`. §6 states where the
> two meet, and it is closer than the first draft claimed.
>
> **What the red-team changed.** The first draft put the `part` gate first and
> called it separable; it is neither, and §4 now leads with the prerequisite it
> missed. The first draft claimed one gate bounded the change; §3.3 now names
> three, because `finish` and `surface` reach the IR without passing a `part`.
> The first draft invented a "homogeneous / sort JOIN" rule for a law the spec
> already states as `Group{Uniform}`; §3.1 now cites the spec. Trigger:
> `AUTHORING_ISSUES.md` AF-26.

---

## 1. The measured state (probes re-run 2026-08-17)

An author can feed values INTO a `map`. Nothing lets a `map` return them. The
construct type-checks anyway, in both kernels, and dies in the realizer.

Three probes, all VALID in BOTH checkers, none of which realizes:

```aitna
m6 = shape { part x = map(count: 3) of { i: index -> i * 0.1 } }
```
A `part` holding a list of numbers. `aitna realize` → `expected geometry, got
Num(0.0)`.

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
`aitna realize` → `expected geometry, got Num(0.0)`.

### 1.1 Where each layer stands

| Layer | Behaviour | Evidence |
|---|---|---|
| Checker, both kernels | ACCEPTS a value body; types the result `Group(τ)` | `checker.py::infer`'s `map` arm returns `group_of(elem, UNIFORM)`, `elem` from `_block_elem` |
| Python realizer | `_map_over` is sort-agnostic — it collects `self.eval(closure.body)` at any sort — but only the COLLECTION form reaches it; the count form goes to `_stamp`, which builds geometry | `bpy/evaluator.py:3913` |
| Rust realizer | refuses the collection form; crashes on the count form | `eval.rs:2300` ("not ported"), `eval.rs:308`, `eval.rs:1225` |
| Corpus | never exercises the mode | 9 `map(` uses across 310 sources, all `count:`; no `map([` anywhere |

The first draft also claimed the cheatsheet and a checker comment PROMISED a
value codomain. They do not, and the plan does not need them to. The cheatsheet's
"closure gets each VALUE" describes the DOMAIN, and its worked example is
`map(group([…])) of { s -> … }` — geometry. The comment "`map` is the value
functor; `place` poses" (`checker.py`, the `map`-takes-a-FrameSet arm) sits inside the `E-SORT` arm that
fires on a `FrameSet` argument, and contrasts what each head TAKES. The case
rests on the checker's behaviour alone: it mints a type for a value body and no
layer refuses it.

---

## 2. What an author cannot write, and why it matters

```aitna
let pts = map(count: 40) of { i: index -> point(r*cos(i*tau/40), r*sin(i*tau/40), i*pitch) }
part rail = sweep(disc(0.02)) along (catmull(pts))
```

A parametric helix. The cheatsheet teaches the point ("Points may be COMPUTED,
not just literals") and the list is unreachable. Every constructor that reads a
list of values — `catmull`, `polyline`, `polygon` — can only read a list a person
typed. `AF-25` blocks the same idiom one step earlier, at the call site, by
testing the AST node instead of the sort.

Second payoff, and it removes a builtin rather than adding one.
`2026-08-11-closure-context-and-derived-bindings.md` §9 J chose (Alex,
2026-08-12) that `fraction` is a producer, not a binder role, and named `ramp` as
the producer. With a value codomain `ramp` needs no builtin:

```aitna
fn ramp(n: count): Group<ratio> = map(count: n) of { i: index -> i / n }
```

Two corrections the red-team forced on that signature, both worth stating because
they are the kind of error a plan hands to an implementer. The element kind is
`ratio`, not `scalar` — `Index / Count = Ratio` was ratified on 2026-08-17
(`DECISIONS.md`, "An ORDINAL under arithmetic is a MEASURE"), and a probe
confirms `E-SORT: '∪' needs Solid operands, got Ratio`. And the return is a
GROUP, which the language could not spell at all until §3.4. A language law
becomes an ordinary function an author can read and replace — but only once both
of those hold.

---

## 3. The design

**A `map` returns `Group{Uniform}(τ)` for the sort τ its closure body yields.**
Nothing else changes. `Group(τ)` is already generic in τ — `Type.elem`
(`aitna/types.py`, `rust/aitna-core/src/types.rs`) — so this plan adds no sort.

### 3.1 Uniform, and only uniform — the spec already owns this law

Do not invent a word. op-sem §2 and §3.5 already define `Group{Uniform}(T)` as
the group where "every element is the same `T`", and already rule that a group
with an unknown element type does not auto-distribute a per-element shape op. A
`map` produces exactly that group: one closure, one body expression, one inferred
type. There is no conditional expression in the language, so a body cannot yield
two sorts and there is nothing to join.

Heterogeneity enters through the DOMAIN, not the body, and the first draft missed
it. `checker.py::_inf_ListLit` takes the FIRST element's type and never
refuses the rest:

```python
ts = [self.infer(it) for it in e.items]
elem = ts[0] if ts else ANY
return group_of(elem)
```

So `let g = [cube(0.1), 0.5]` types `Group(Solid)` and both kernels accept it
silently. That is a defect this plan inherits rather than creates. Fixing it is
step 2's business, because a wrong element type is worse than none once a gate
reads it.

### 3.2 Who demands geometry, and who does not — MEASURED

The first draft's table was aspirational. This one is a measurement: each row is
`let ns = map(count: 3) of { i: index -> i * 0.1 }` fed to that consumer, checked
in both kernels on 2026-08-17.

| Consumer | Today | Should |
|---|---|---|
| `∪` `∖`, `weld`, `extrude`, `anchor`, `let: <a geometric sort>` | `E-SORT` | unchanged |
| `mirror … of` | `E-CONSTR` | unchanged (a different rule catches it) |
| `part` | **accepts** | refuse |
| `surface` | **accepts** | refuse |
| `finish` | **accepts** | refuse |
| `hull`, `group` | **accepts** | refuse |
| a piped shape op (`bevel`), a transform (`move`) | **accepts** | refuse |
| `sweep … along` | **accepts** | refuse |
| the `of`-body of `place` / `ring` / `chain` | **accepts** | refuse |
| `map`'s DOMAIN | accepts | KEEP — this is the feature |
| `emit` | `E-BIND` in Python, **silent in Rust** | fix the port (`TECH_DEBT.md`) |

Two readings of that table matter. First, the geometry family is much larger than
"`part`", and the plan cannot enumerate it one consumer at a time — the gate has
to live where a value list is CONSUMED as geometry, which is §3.3. Second, the
`emit` row is a kernel divergence unrelated to this plan; it is filed against the
E-tier parity filter that hides it.

### 3.3 What actually keeps a value list off the wire

**No value list crosses the IR boundary.** That is the bound, and two earlier
drafts of this section got the mechanism wrong. The first named one gate. The
second named three OUTPUT gates and claimed they were sufficient. They are not,
for a structural reason: a gate on a statement tests that statement's RESULT
type, and an operator can turn a value list into a geometry-typed result before
any statement sees it.

**The laundering, measured.** `bevel` types geometrically over a `Group` without
reading its element:

```aitna
let ns = map(count: 3) of { i: index -> i * 0.1 }
part c = ns |> bevel(0.01)
```

VALID in both kernels. `ns |> bevel(0.01)` infers `Group(Solid{Faces}){Uniform}`,
so `is_shape` is true and any output gate waves it through. `hull(ns)` infers
`Solid{Edges,Faces,Field}` and does the same. By contrast `weld(ns)` is refused
today (`E-SORT: weld ∪-folds solids or coplanar planar surfaces, not Scalar`) and
`group(ns)` is safe because it types `Group(Group(Scalar))`, which the recursion
catches. So argument-side gates exist for SOME heads already, and the hole is
confined to the heads that discard their argument's element type: `hull`, the
functorial-map rule of op-sem §3.5, and `sweep … along`.

So the bound needs TWO gate sets, and the second is the one that does the work.

**Set A — the output gates (five, not three).**

| Gate | State today | Reaches |
|---|---|---|
| `part` | FIXED 2026-12-31 (`vocab.part_error`, ruled by the user) | the IR wire |
| `surface` | accepts | `finish`/`emboss` |
| `finish`'s target | accepts (tests `.sort`, never `.elem`) | the wire, the materials layer |
| `attach`'s subject | FIXED 2026-08-17 (AF-29) | the wire, an `attach` edge |
| `joint`'s actuated part | FIXED 2026-08-17 (AF-29) | the wire AND THE RIG |

`joint` is the one that must not be skipped. Measured — this is VALID in both
kernels and compiles to a fully formed joint with **zero skips**:

```aitna
let ns = map(count: 3) of { i: index -> i * 0.1 }
part b = cube(0.3)
anchor piv = b @ center
joint sw = hinge ns to:(piv) -> a: angle in -1..1 rest: 0
```
```
joints: [{"id":"sw","kind":"hinge","dof":"a","mount":"piv", …}]
edges : [{"child":"sw","kind":"joint-parent","part":"ns"}, …]
skips : []
```

`attach` and `joint` were pre-existing holes for ANY non-geometric name, not just
a value list. They are CLOSED as of 2026-08-17 (AF-29), in their own slice — and
note their law is STRICTER than the other three gates: a seat subject must name a
PART, not merely be a `Shape`. Gates 1 to 3 remain this plan's work.

**Set B — the argument gates.** Every head that types geometrically over a
`Group` without reading its element must read it: `hull`, `sweep … along`, and
the per-element shape ops that op-sem §3.5 distributes. Set B is what actually
keeps a value list off the wire; set A catches what set B lets past.

**The predicate, and the carve-out the earlier draft got wrong.**
`types.is_shape` (`DECISIONS.md`, "`Shape` is the UNION of the geometric sorts")
recurses into a `Group`'s element and passes an UNKNOWN ELEMENT. It does NOT
pass a top-level `Any` — measured, `is_shape(Type("Any"))` is `False`, because
`Any ∉ SHAPE_SORTS`. The ratified entry describes the recursion, not the top
level, so the carve-out is this plan's to add:

```
if ty.sort != "Any" and not is_shape(ty): E-SORT
```

(`Empty` needs no exclusion — it is a member of `SHAPE_SORTS`, so `is_shape`
already passes it. Only the top-level `Any` is a hole.)

Without it, five corpus parts break — `mounted_bracket.aitna:13`,
`sensor_tower.aitna:37` and `:38`, `spaceship_patrol.aitna:24` and `:29`, all
typing bare `Any`. (`check_let_ann` already early-returns on `Any`, which is why
the shipped `Shape` ANNOTATION has no such false positive. A new gate has no
such early return and must state one.)

**Corpus census for the new gates.** `surface`: 152 type `Surface`, 2 type
`Group(Surface)`, nothing else — corpus-clean. `part`: 1064 `Solid`, 263
`Group` (of which 103 carry an unknown element, plus 4 `Group(Group(Group(Any)))`
and 1 `Group(Group(None))`), 33 `Surface`, 5 bare `Any`. Every one must keep
passing.

**One boundary beyond the statements.** `aitna module-info --json` serializes an
export's TYPE, and the cross-language `import_equiv` gate compares that surface.
Measured: a module exporting `ns` reports `"ns":"Group(Scalar){Uniform}"`, and an
importer consuming it through `surface` checks clean in both kernels and compiles
with no skip. Step 5 carries that path.

With both gate sets and the module path closed, no value list reaches the IR, the
rig, the materials layer or the GLB, and `aitna/golden/ir_wire/*.json` needs no
re-bake.

### 3.4 Stating the element sort: `Group<τ>` (Alex, 2026-08-17)

Reviewed 2026-08-17 by a grammar red-team. Verdict: parseable in all three front
ends with no ambiguity, and the right spelling — but the first draft's
justification was wrong and its motivating example was the weaker one. Rewritten
here against that review. Still UNRATIFIED: it changes a frozen grammar.

**The problem.** `sort_ann ::= SORT | IDENT` (`GRAMMAR_SPEC.md:446`) admits one
token, so `Group` resolves with `elem=None`. An author cannot say what a
collection holds.

**The motivating case is a `fn`, not `ramp`.** `checker.py::check_fn`
binds each parameter from `ann_type` and infers the body AT THE DECLARATION SITE,
and `E-BIND` requires every `fn` parameter to be annotated. So a function over a
group of solids must write `Group`, and its body cannot type:

```aitna
fn f(g: Group): Solid = g |> bevel(0.01)
part p = f(radial(count:3) of { cube(0.1) })
```
```
E-SORT 'bevel' over a heterogeneous Group isn't automatic — only a
       Group{Uniform} maps element-wise
```

Both kernels, measured. Every call site passes a `Group{Uniform}(Solid)` and the
declaration cannot say so. This is why inference alone cannot solve the problem:
inference already mints `group_of(elem, UNIFORM)`, but it cannot reach across the
annotation boundary the checker itself erects.

**The spelling is `Group<τ>`, and the argument is author familiarity.** The first
draft argued that `<…>` keeps one meaning because `count in <3,4,6>` is "one of
these values" and `Group<Solid, Surface>` is "one of these sorts". That is a
re-description nobody reads off the syntax — arity 1 does not read as "one of
one" — and it is what made the heterogeneous form look free. The honest argument
is familiarity: `<τ>` is the generic-parameter spelling (TypeScript, Rust,
C++, Java, C#) and an agent author reaches for it unprompted. This repo is
agent-forward, so that is the deciding axis. The two positions are disjoint —
an annotation slot versus an `in`-domain — so no author confuses them.

**The rule that makes it work, and that must be normative.** A stated single
element sort IMPLIES the `Uniform` facet. Without that line the syntax lands and
the probe above still fails, because `elem` and the `Uniform` facet are
independent axes today and the blocker is the facet. It belongs in op-sem §3.5,
not in this plan.

**Parseability — measured, all three front ends.** The follow set of `sort_ann`
at its four sites (`GRAMMAR_SPEC.md:435, 436, 438, 805`) is `{ '=', ',', ')',
'->' }` and never `<`. Annotations never occupy expression position, so a
comparison cannot appear there:

```
let a = Solid < 2         RD OK   PEG OK   RUST OK   (a comparison; SORT is an expr primary)
let x: Group<Solid> = y   RD/PEG/RUST all REJECT today — the position is unused
where n < 3               RD OK   PEG OK   RUST OK
```

**The production must live in `sort_ann` ONLY.** `SORT` is a legal expression
primary, so hanging it on the SORT primary would make `Solid < 2` ambiguous. And
the PEG and Rust share one `binding_ann` rule with `kind_name` while the RD
parser does not — grow the shared rule and `param n: count<3,4,6>` silently
becomes a parameterized kind in two front ends and stays a parse error in the
third. `same_source_equiv` would NOT catch it, because no corpus asset writes it.
The negative case is mandatory, and it goes in before the positive one.

**Lexical hazards — four, not one.** All measured through
`aitna.lexer_postfreeze.lex`:

```
let x: Group<Solid>= y          SYM(>=)     the hazard GRAMMAR_SPEC.md:213 already owns
let x: Group<=Solid> = y        SYM(<=)     the OPENER fuses too
let x: Group<Group<Solid>>= y   SYM(>) SYM(>=)   one `>` closes, the LAST one fuses
let x: Group<> = y              lexes       the grammar must reject the empty list
```

Clean: `>` before `->`, `!=`, `==`, a comma list, a unicode IDENT argument, and
`<-`. The `>=` law is already written for choice sets, so no new rule enters the
grammar's budget — but the error text must name WHICH `>` fused in the nested
case. `emit_postfreeze.py:386` always emits a spaced `=`, so the round-trip is
safe; `edit.py:222` and `bpy/synth.py:372` inject annotation strings and need
review if `ann` ever carries `<…>`.

**Line continuation.** The `GRAMMAR_SPEC.md:334` carve-out must stay — without
it a trailing `>` on a `where n > 3` line would swallow the next line. It leaves
an asymmetry worth documenting properly rather than in passing: an author may
break the line after the COMMA but not after the opening bracket.
`Group<Solid,\n Surface>` is legal; `Group<\n Solid, Surface>` is not.

**Freeze cost — moderate, and one decision dominates it.** `ann` is a bare `str`
in all three parsers, and **262 of 314 `corpus_ast` goldens carry at least one
annotation across 2224 sites**. If the golden's tuple slot changes shape, all 262
re-bake — an unreviewable diff in a file class `CONTRIBUTING.md:163` calls a
contract. So the encoding must be ADDITIVE: keep slot 2 as the head string and
append an args slot only when non-empty. The rest of the obligation list is
ordinary: the spec production and its two lexical notes, three parsers,
`same_source_equiv`'s `_ann` and three encoders, `canon_completeness`'s IGNORED
reason for `LetStmt.ann`, corpus positives through `gen_conformance`/`gen_ast`,
`oracle.py` negatives, and a fuzzer arm — `fuzz.py` and `fuzz_sem.py` both mint
annotations and neither would ever generate the new form.

**The heterogeneous form stays declared and refused.** Accept the comma list in
the grammar, refuse arity 2 and up in the checker with `E-ARG`. That split is the
house rule (`GRAMMAR_SPEC.md:1195`, a permissive grammar with a shared checker),
and it commits nothing type-theoretically: `Type.elem` is a single
`Optional[Type]` with nowhere to store a set, so the enumerated form must lower
to `Any` anyway. Two conditions. The AST encoding carries a LIST from day one, or
arity 2 becomes a breaking wire change later. And the cheatsheet does NOT
document the heterogeneous spelling — an agent author who reads it will write it
and get an `E-ARG`. It is reserved in `GRAMMAR_SPEC.md` and `DEFERRED.md` only.

**Correction to an earlier claim.** The first draft said op-sem §3.5 "already
rules" that a heterogeneous group does not auto-distribute. §3.5 keys on `Any` —
UNKNOWN — and a `Group<Solid, Surface>` is a third state it does not cover: a
known plural element. That sentence needs rewriting when anyone stores the
alternatives.

**Alternatives, given a fair hearing.** `Group[τ]` is mechanically better —
`]=` never fuses, and a bracket continues lines for free — but it looks exactly
like the subscript the language refuses with a paragraph of teaching (`x[k]` →
`E-ARG`, "an ordinal names whatever happens to be third"). Pedagogically
self-defeating. A bare `[τ]` loses the head and invites list/Group conflation,
which §3.1 exists to prevent. `Group of τ` touches no bracket and parses, but
gives `of` a second meaning in a language where it is the combinator body clause
at 300+ corpus sites — the house rule refuses that. Doing nothing is not viable,
for the `check_fn` reason above.

**Before it ships**, run the `aitna-eval` blind-author probe on the cheatsheet
edit. The claim is that an agent author reaches for `<τ>` unprompted; that is a
measurable claim and the repo has the skill that measures it.

---

## 4. Build order

The first draft led with the `part` gate and called it separable. It is not, and
that is the first red-team's central finding: the checker does not type a `map`'s
element from its DOMAIN, so gating before threading refuses programs whose
realizer produces geometry. The element type comes FIRST.

**A correction to how that was evidenced (2026-08-18).** Two earlier drafts
argued it with this probe:

```aitna
let g = [cube(0.1), cube(0.2)]
part p = map(g) of { x -> x |> move((0.3, 0, 0)) }   → elem = Scalar
```

The `Scalar` is real and the probe is worthless. `_inf_Name` returns `Scalar` for
any name spelled `x`, `y` or `z` BEFORE it consults the scope, so the binder was
never reachable (`RESEARCH.md`, "A binding named `x`, `y` or `z` type-checks as
`Scalar`"). Rename the binder and the artifact goes:

| body over `let g = [cube(0.1), cube(0.2)]` | element type TODAY |
|---|---|
| `{ s -> s \|> move((0.3,0,0)) }` | `Any` |
| `{ s -> s \|> bevel(0.01) }` | `Solid{Faces}` |
| `{ s -> s ∪ cube(0.05) }` | `Solid{Edges,Faces}` |
| `{ s -> hull(s) }` | `Solid{Edges,Faces,Field}` |

So the ordering does NOT rest on "step 2 would refuse a working program" — with a
realistic body the element type is already geometric or `Any`, and `Any` passes
§3.3's carve-out. **Step 1 still goes first, on two other grounds**: the
annotation law and the `CLOSED` question (§4 step 1's open rulings) both belong to
the binder, and both change what step 2's gates see. Do not re-argue the order
from the old probe.

1. **The `TECH_DEBT.md` closure-binding change, in full.** This step does not
   define its own scope. `TECH_DEBT.md`, "The port binds `Any` to every closure
   parameter, so an ANNOTATED closure param loses its sort" (2026-08-07), is the
   SINGLE SOURCE OF TRUTH for what this change is, and its stated exit is:

   > port `ann_type` for closure parameters, `_closure_elem_override` and
   > `_map_faces_edges_elem` as ONE change, with `mapfaces_p2` promoted from a
   > probe to a corpus asset at the same time.

   Read that entry before writing any code. Three things in it are not obvious
   from this plan and would each be rediscovered the hard way:

   - **Porting the annotation binding ALONE makes things worse.** `ann_type`
     mints an OPTIMISTIC full capability row, and that row includes `Closed`.
     `Closed` gates the OTHER way — its presence is the refusal — so `… on f`
     inside `map(faces s) of { f: Surface -> … }` raises a false `E-CAP` ("a
     closed shell has no single chart"). `_closure_elem_override` exists to
     replace parameter 0 with the true single-face type, which is never `Closed`.
     That is why the three pieces are one change.
   - **Porting the override alone is INERT.** The port cannot raise that false
     `E-CAP` today, because `ANY` carries no `Closed`. Probe `mapfaces_p3`
     confirms it.
   - **`mapfaces_p2` cannot enter the corpus before the fix.**
     `corpus_matches_sem_expect` grades the port against the REFERENCE verdict,
     so the asset would fail the suite on the day it landed.

   Two corrections to that entry's own text, measured 2026-08-18. Rust ALREADY
   HAS `ann_type` (`sem.rs::ann_type`) and uses it in the ordinal-mismatch
   message; the work is to CALL it from `infer_closure`'s `else` branch, which
   binds `ANY` today. And `mapfaces_p3` — which the entry cites as confirming the
   override would be inert in Rust — **has no source in the repo**. It exists as
   a nine-word description. Write it and commit it beside `mapfaces_p2` before
   relying on it.

   **What this plan adds to that entry** — the generalization it needs, which the
   entry does not cover because it predates this thread. In
   `checker.py::_map_faces_edges_elem`, replace the test on the RESOLVED SOURCE —
   `hcall.head not in ("faces", "edges")` — and the `refgraph.defmap` hop that
   reaches it, with a TYPE test: when the domain infers `Group`, bind its `elem`.
   Both of the entry's stated exclusions then become no-ops.

   **The other head test in that function STAYS.** `if e.head != "map"` is
   load-bearing: `_block_elem` is the shared chokepoint for `scatter`, `radial`,
   `grid`, `linear`, `ring`, `place`, `chain`, `connect` and `mirror`, and for
   those heads `_supplies_ordinal` returns `True` unconditionally while the
   element override is consulted FIRST. Drop the guard and
   `aitna/gallery/spectrum_ring.aitna:19` retypes: `place(radial(count:18,
   radius:2)) of { i: index -> … }` passes a `Group(Any)` positional — `radial`
   types `Group`, not `FrameSet` — so `i` would bind `Any` instead of `Index`,
   turning `i / 18` from the ratified `Index / Count → Ratio` into a `Scalar`.

   **`_closure_elem_override` SURVIVES; only `_map_faces_edges_elem`'s body is
   replaced.** The override dict, its set/clear in `_block_elem`, and the
   `i == 0 and ov is not None` branch in `_inf_Closure` are the mechanism, now
   fed from the domain type instead of a syntactic head match. Rust needs the
   mirror: a `closure_elem` map beside the existing `closure_ordinal`, set in
   `block_elem`, read in `infer_closure` — with the element branch tested BEFORE
   the ordinal one, matching the reference.

   Where the element type is genuinely UNKNOWABLE the binder binds `ANY`, which
   is what `ann_type(None)` returns today, so those cases are a no-op and the
   change is monotone. Four such cases, all measured:
   - an empty list literal (`let mt = []`) → `Group(Any)`;
   - `map(∅)` → sort `Empty` with `elem` of `None` and no element slot at all,
     which `_supplies_ordinal` still routes to the collection form;
   - an annotated `Group` PARAMETER or RETURN (`fn f(g: Group)`, `fn mk(): Group`)
     → `elem` of `None`;
   - any `Group(Any)` from an inferred join.

   NOT in that list, though an earlier draft put it there: `let gk: Group = …`.
   `_mint_let_sort` mints only for NUMERIC annotations, so a `Group`-annotated
   `let` keeps the RHS's inferred type and its element stays KNOWN. The direction
   is benign — a better type, not a worse one — but it is not a no-op.

   ### OPEN RULING 1 — what a binder ANNOTATION means on the element path

   Today the override wins over an annotation unconditionally (`_inf_Closure`,
   the `i == 0 and ov is not None` branch). Generalized, `map(ls) of { r:
   distance -> … }` over a `Group(Scalar)` silently discards the annotation.

   An earlier draft ruled that the element path takes the ordinal path's law,
   whose diagnostic reads:

   > `i` is this provider's copy INDEX, not a Distance — a closure binder's sort
   > comes from the provider, and an annotation only checks it. Write `i: index`,
   > or drop the annotation

   **That ruling is WITHDRAWN pending a decision (2026-08-18).** Applied to the
   element path it refuses this, which is VALID in both kernels today:

   ```aitna
   let base = [0.05, 0.09]
   let big = map(base) of { r: distance -> r * 2 }
   ```

   An untagged literal list infers `Group(Scalar)`, so annotating the binder is
   the ONLY way to give a literal list a numeric kind — and kinded element lists
   are this plan's own §2 payoff (`ramp` returning `Group<ratio>`). The strict law
   also contradicts the sibling precedent in the same file: `_mint_let_sort`
   documents "Declared wins, unconditionally" for `let`.

   The narrower law to weigh: the annotation ERRORS only when it names a
   different VALUE SORT (a `Solid` binder over a `Group(Surface)`), and REFINES
   when it names a numeric kind over a `Scalar` element. Whichever is chosen,
   three things must be settled with it — the comparison is SORT-ONLY (a domain
   element carries a capability row, an annotation does not); `ann_type("Shape")`
   returns `Any`, so `{ s: Shape -> }` over a `Group(Solid)` needs an `Any`
   carve-out; and the new diagnostic needs TEXT, byte-identical in both kernels,
   because the ordinal message is index-specific and cannot be reused.

   ### OPEN RULING 2 — `CLOSED` on a closure parameter with no element

   The entry's first bullet frames the optimistic-row `E-CAP` as a `map(faces …)`
   problem that `_closure_elem_override` solves. It is not bounded that way.
   Measured 2026-08-18, it fires today in Python on a domain the override never
   touches, because `gs: Group` carries `elem = None` and there is nothing to
   override with:

   ```aitna
   fn g(gs: Group): Group = map(gs) of { f: Surface -> ring(count: 3, radius: 0.2) on f of { cyl(0.02, 0.05) } }
   ```
   ```
   py: E-CAP  a closed shell (`∂ solid`) has no single chart — select one face to mount on
   rs: OK — no diagnostics
   ```

   `ann_type("Surface")` returns a row carrying `CLOSED`, and `CLOSED` gates the
   OTHER way — its presence is the refusal. So the generalization subsumes
   `_map_faces_edges_elem` but NOT this trap, and wiring `ann_type` into Rust's
   `infer_closure` would introduce that false `E-CAP` to Rust for the FIRST time
   — a new false positive shipped by the fix.

   Decide: strip `CLOSED` from the optimistic row for a closure parameter, or
   ship the false positive and file it. Either is defensible. Silence is not.

   **Why it must be ONE change across BOTH kernels — and NO GATE ENFORCES THAT.**
   Python has the override machinery to generalize; `sem.rs::infer_closure` binds
   `ANY` and drops the annotation, so threading Python alone makes the two
   checkers infer different body types.

   An earlier draft said that reddens `same_source_equiv --strict`. **It does
   not.** That tool is a three-way PARSER differ — it runs `aitna parse --json`
   and never calls either checker, so it cannot see a closure-binder type change.
   The gates that do compare diagnostics — `corpus_matches_sem_expect` and
   `diag_surface.py` — are CORPUS-scoped, and this step is unreachable from the
   corpus: 9 `map(` occurrences across 310 sources, all `count:`, and zero
   `map([`, `map(faces` or `map(edges`.

   So **step 1 has no automatic gate.** Its only protection is hand probes pinned
   as assertions in `aitna/run_tests.py` AND as a `#[test]` in `sem.rs`, in the
   same commit, with byte-identical messages — plus `mapfaces_p2` promoted to the
   corpus, which is what makes `corpus_matches_sem_expect` able to grade it at
   all. Write the probes first.

   One corpus population IS reached, and the "unreachable" claim above was
   measured on `map(` alone: the six annotated non-`index` closure params
   (`f: Frame` in `raw_stamp_probe`, `dish_sensor_bowl`, `chain_tentacle`). Rust
   binds them `ANY` today; porting `ann_type` moves them to `Frame`. They are
   safe only because no body reads the binder. Re-measure rather than assume.

   The direction of risk is otherwise one-way: the binder moves from `ANY`
   (permissive) to a concrete row, so this step can only ADD diagnostics.

   **The landing sequence for step 1** (no gate red between commits):

   - **Commit 1 — both kernels, one commit, probes included.** `checker.py`
     (`_map_faces_edges_elem` → the type test, the `_inf_Closure` annotation law,
     the `CLOSED` decision) and `sem.rs` (`ann_type` in `infer_closure`, the
     `closure_elem` map, the same law). Every hand probe becomes an assertion in
     `run_tests.py` and a `#[test]` in `sem.rs` in this same commit — they are the
     only protection (above). Splitting this commit by kernel reddens NOTHING,
     which is exactly why it must not be split.
   - **Commit 2 — the corpus asset.** `mapfaces_p2` into
     `aitna/eval/programs/`, RENAMED first: as written in the entry it carries
     two `W-SHADOW-HEAD` (`shell`, `skin`) and one `I-LABEL-NAME` (`sides`), and
     `CONTRIBUTING.md` says to prefer renaming a local over freezing an avoidable
     diagnostic. Then `gen_conformance.py --update`, `gen_ast.py --update`,
     `gen_sem.py`, and re-pin `grammar_freeze/ir_equiv_baseline.json` — the new
     asset moves its counts.

   Note the `ir_wire` half of `CONTRIBUTING.md`'s asset-promotion checklist is
   BLOCKED until this plan's step 4: Rust cannot realize `mapfaces_p2` today
   (`aitna compile` reports `EvalError: unsupported head 'faces'`, and `realize`
   returns no parts).

2. **Close the gates** (§3.3): five output gates, the argument gates for the
   laundering heads, and the `Any`/`Empty` carve-out. All on `types.is_shape`.
   This converts today's silent realizer crash into a diagnostic and is the last
   step that adds no capability. `attach` and `joint` are corrected here for any
   non-geometric name, not only for a value list.

3. **Give the Rust evaluator a value list.** `Val` (`eval.rs:242`) has eight
   variants and none is a list; geometry groups ride `Geo::Group`. A
   `Val::List(Vec<Val>)` plus its consuming arms is the concrete port cost, and
   `eval.rs:1225` ("cannot evaluate") is its smallest first test.

4. **Port `_map_over`, and carry the module boundary.** `eval.rs:2300` refuses
   the collection form outright. The reference (`bpy/evaluator.py:3913`) is
   already sort-agnostic, so the port is a transcription once step 3 exists. Add
   the cross-module path (§3.3) and its `import_equiv` case with it.

5. **Dispatch the count form on the BODY, not the argument.** `_call_map`
   dispatches on its first argument: a number selects `_stamp`, which builds
   geometry. A value body must route to the collecting path instead. One
   sub-problem to settle first: **`map(count: 0)` has no first element** to learn
   the body sort from, and `aitna realize` does not run the checker, so the
   evaluator cannot borrow the checker's verdict. Decide what an empty `map`
   denotes before building this.

6. **AF-25 — gate the point-list arguments on the SORT, not the AST node.**
   `checker.py`'s `polyline`/`catmull` arm tests `isinstance(e.pos[0], A.ListLit)`. **This lands here,
   after the evaluator can build and consume a value list — not before.** The
   AST test is today the only thing stopping a checked-clean-dies-at-realize
   hole, and the sibling head proves it: `polygon` already lost its literal-only
   gate, so

   ```aitna
   let pts = [(r,0,0), (0,r,0.2), (-r,0,0.4)]
   part face = polygon(pts) |> extrude(0.02)
   ```

   checks clean in both kernels and dies at `aitna realize` with `polygon needs a
   point list`. Moving `catmull`/`polyline` to the sort before their evaluators
   can consume one would turn a clean `E-ARG` into a second silent crash. This
   step therefore lands TOGETHER with the reverse fix on `polygon`/`group`, which
   carry the same hole in the other direction.

7. **`I-UNIFORM`.** The lint tells a collection-form `map` that "the copies are
   identical" — there is no index and there are no copies. Either fix the text
   for the collection form or hand it to the collections plan, which flags the
   same lint.

8. **Corpus and conformance.** One asset that uses a computed rail, registered
   the usual way, plus the three §1 probes as diagnostic pins in both kernels.
   Without a corpus user this construct is unexercised a second time.

### What an implementer would most likely get wrong (third review, 2026-08-18)

The review's most useful deliverable. Three of its items are now defused in the
text above (the wrong gate, the `map` head guard, line-number citations). These
stay LIVE:

1. **Build against a stale `rust/target/debug/aitna`.** It was stale in the
   working tree during the review and reported the OPPOSITE verdict on
   `mapfaces_p2` — zero `E-SORT`s instead of two. `cargo build` first, and set
   `AITNA_RUST_BIN` explicitly for `diag_surface.py`.
2. **Name a probe binder `x`, `y` or `z`.** It types `Scalar` regardless of what
   it binds, in both kernels, with no lint (`RESEARCH.md`). A measured `Scalar`
   where a real type was expected is this rule, not a defect in your change.
3. **Reintroduce the false `E-CAP` in Rust** by wiring `ann_type` into
   `infer_closure` without settling OPEN RULING 2.
4. **Implement the annotation law as strict sort equality** and break every
   kinded literal list, plus `{ s: Shape -> }` — see OPEN RULING 1.
5. **Get the precedence backwards in Rust.** The element override must be tested
   BEFORE the ordinal branch, matching the reference. Rust has no override map
   today, so appending the new branch after the ordinal one is the easy mistake.
6. **Try to run `mapfaces_p3`.** It does not exist. Write it.
7. **Promote `mapfaces_p2` verbatim** and freeze two `W-SHADOW-HEAD` and one
   `I-LABEL-NAME` into the manifests; or follow `CONTRIBUTING.md`'s asset
   checklist to its `ir_wire` step, which is blocked until step 4; or forget the
   `ir_equiv_baseline.json` re-pin the new asset forces.
8. **Assume the annotated `f: Frame` closure params are untouched.** They are the
   only annotated non-`index` closure params in the corpus (6 sites), Rust binds
   them `ANY` today, and porting `ann_type` moves them to `Frame`. They are safe
   only because no body reads the binder.
9. **Read only the first test target's verdict.** `cargo test -p aitna-core`
   has 23 targets. `cargo test -p aitna-core 2>&1 | grep -E "^test result|FAILED"`
   prints all 23 on 23 lines. This session shipped a commit claiming green gates
   on a `head -2` of that output, twice.

**Spec obligations, gathered.** Two op-sem edits fall out and belong in the
build, not in a follow-up. §3.5's producer enumeration lists
`radial`/`grid`/`linear`/`place`/`chain`/`connect` and NOT `map`, and the live
diagnostic says so in words — "only a `Group{Uniform}` (from
radial/grid/linear/place) maps element-wise". Both the list and that message need
`map` added. §3.4 adds a second: a stated single element sort implies `Uniform`.

## 5. Risks

- **Step 1 is a type-inference change with no corpus signal.** No asset writes a
  value `map`, and none writes `map(faces …)`/`map(edges …)` either — so the
  EXISTING override has no corpus user, and neither will its replacement. The
  test is hand-written probes and the same-source gate, not the sweep.
- **Step 2's reach is narrower than the gate list suggests.** It can only refuse
  a value whose sort or element sort is KNOWN and non-geometric. Anything typing
  `Any` passes by the carve-out §3.3 states, and the laundering heads pass unless
  their argument gates land with it.
- **`part` already carries three partial laws at three severities** — `E-CAP` on
  `CHARTED`, `W-FRAMESET-PART` and `W-PATH-PART` (all in `checker.py::check_part`). Seven corpus parts type `Group(Path{Framed})`. A new `part`
  law must say how it composes with those, or it will duplicate or contradict
  them.
- **Step 5 is the one with a genuine design question** — what an empty `map`
  denotes. Do not start it before that is answered.
- **Corpus figures quoted here are measurements and will drift.** As of
  2026-08-17, over 310 sources: 1064 `Solid` parts, 263 `Group`, 33 `Surface`, 5
  bare `Any`; 152 `Surface` surfaces and 2 `Group(Surface)`; 9 `map(`
  occurrences, all `count:`. Re-measure before relying on any of them.

---

## 6. Relation to the other threads

- **`TECH_DEBT.md`, the closure-binding entry — it OWNS step 1's scope.** This
  plan does not restate it; §4 step 1 quotes its exit and adds only the
  generalization. If the two ever disagree, the entry wins.
- **`2026-07-11-collections-and-zip.md` — NOT orderable in either direction, and
  this plan must go first.** Its §7 item 2(a) names this plan's step 1
  ("verifying `{(a,b) -> }` positions needs the scrutinee's element type threaded
  into the binder"), so step 1 is the shared FOUNDATION. But it is only half the
  threading: that plan extends it to TUPLE positions after its own step 1, which
  needs the `Type.comps` sort merge. And the two collide on one function — this
  plan's step 4 PORTS `_map_over` to Rust while that plan's §8 step 3 REPLACES
  it in Python. Whichever ships second invalidates the other's work. **This plan
  lands before that plan's step 3, or step 4 is written against the new
  collection core instead of the old function.**
- **`2026-08-11-closure-context-and-derived-bindings.md`** — §9 J chose the
  producer direction for `fraction`/`count`. §2 shows the payoff: `ramp` becomes
  an ordinary `fn`. The ordinal binder is untouched.
- **`2026-08-01-resolution-invariant-denotation.md`** — NOT this plan. A computed
  list of points is a sampled curve. An exact parametric curve in the value layer
  is that plan's question and this one makes no claim on it.

---

## 7. How this file retires

Step 2 retires into `DECISIONS.md` as one law over the gate set of §3.3 ("a
`part`, a `surface` and a `finish` target must be a `Shape`" — the `attach` and
`joint` halves shipped separately as AF-29, under the stricter "must name a
part"), now statable because `Shape` means something
(`DECISIONS.md`, 2026-08-17). Steps 3 to 5, once shipped, move this file to
`agent-plans/completed/`. If the codomain change is refused, the reason goes to
`DEFERRED.md` with its trigger, and steps 1, 2 and 6 ship anyway — each is a
correctness fix that stands without the feature.
