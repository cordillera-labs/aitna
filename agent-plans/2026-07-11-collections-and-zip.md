# Collections & `zip` Plan — tuples, declarative pairing, and `connect` as sugar

**Date:** 2026-07-11
**Status:** DESIGN, not started.

> **STATUS: DESIGN (not started, 2026-07-11) — v3, two Opus red-teams folded.**
> A design artifact to red-team before touching the parser/checker/evaluator. The
> one principle it rests on — list-vs-product by ROLE — is settled and recorded in
> the op-sem (`spec/aitna_operational_semantics.md` §2.1). The design is sound
> and physically supported by the parser (two literals, two AST nodes); the reviews
> corrected the SPEC where it over-claimed reuse or undercounted the surface — all
> re-verified against `file:line`.
>
> **Review 1 (D5/rig/D1):** paired placement can't reuse `place`/`scatter`/`map`
> (`place` requires a `FrameSet` `evaluator.py:2393`; `_map_over` `:2888` drops rigs);
> D1 is a sort-MERGE not a subtype (`types.py:102`), Vec predicate is `∈ NUMERIC`.
> **Review 2 (the reuse over-claim + undercounts):**
> 1. The collection core is genuinely **NEW**, not a `_stamp_frames` reuse — its
>    embed detector keys on a `Frame` param annotation (`:2152`) that pattern binders
>    lack, it needs a **5-tuple→`Mat4`** pose helper (`_frame_value` has no inverse),
>    and only the rig-harvest block transfers (§3, §7.3).
> 2. The **map I-UNIFORM lint** (`checker.py:4529`) indexes `params[0][0]` → breaks on
>    a destructuring binder; must skip for patterns (§7.2).
> 3. The **VEC sort-merge undercounted** — also `:243, :1823, :3393, :3395`, an
>    `Empty(VEC)` decision, and `Type.comps` propagation through `with_facets/drop/add`;
>    the `:1823` test is `.sort`-only so thread the full `Type` (§1, §7.2).
> 4. **`strut` dispatch** is on shape-as-KEYARG vs shape-as-positional-word, NOT "first
>    positional is a Frame" (un-decidable — the `:4577` rule skips Names) (§4).
> 5. **§10 Risk 1** still carried the rejected "structural subtype"/"Scalar" wording —
>    rewritten to match §1.
> Verdict: **SETTLED-ENOUGH-TO-BUILD** with these folded (build order step 1 = the
> tuple sort-merge, standalone).

## The thread that produced this

`connect A B with strut box|cyl t` (the truss combinator, one real use:
`cargo_crane` legs) is a **hardcoded pairwise connector**: it zips two FrameSets
index-wise and, per matched pair, builds a box/cyl bar (`_strut` + `_align_z`,
`evaluator.py`). The question "could an indexed closure + `bridge` do the same
job?" surfaced that:

- `bridge` is the wrong primitive — it lofts a wall between two **solids'** nearest
  faces (`G.Bridge(solidA, solidB)`), is binary (no zip), and produces a sealed
  surface, not a bar.
- The right generalization is not a bigger `connect` but a **two-frame closure**
  fed by a **`zip`**, and — following `sum(a,b,c)=add(add(a,b),c)` — n-ary falls
  out of composed *binary* zips **if** the intermediate carries a tuple instead of
  eagerly collapsing to geometry. connect's eager collapse is exactly why it can't
  compose today.

So the deliverable is not `connectN`. It is: **tuples as first-class products, a
`zip` that pairs collections, destructuring binders, and `connect` demoted to
sugar over `map (zip A B) of { (a, b) -> … }`.**

Related: op-sem §2.1 (the role principle — the type-law this builds on), the
`of`-vs-`with` law (cheatsheet; `zip`'s body rides `of`, never `with`), the
mounting-uniformity plan (the "collapse a special-case into a closure" precedent).

**Integration note (2026-08-11, revised 2026-08-12):**
`2026-08-11-closure-context-and-derived-bindings.md` builds on this plan's tuple
type and destructuring-binder slice, and owns retained named `derive` bindings.

Its `context(...)` pattern is **WITHDRAWN** (that file, v4, §9 J; ratified by Alex
on 2026-08-12). Iteration context now arrives as ordinary collections and
destructures through THIS plan's binder patterns: `frame` is a payload position,
and `count`/`fraction` are ordinary producers (`length`, `ramp`). This plan's
illustrative mixed `{ i: index, (a,b) -> ... }` spelling therefore stands, and the
ordinal binder is the one carve-out — `mirror` and the charted-mark distribution
mint an ordinal with no collection to enumerate.

Two consequences land on this plan's scope. The ordinal binder needs ONE law
across every consumer that mints one (today three consumers disagree; that file's
§9 J lists what to settle). The embed-versus-pose detector must be redesigned, not
skipped: §7.2's "skip for patterns" note is no longer enough once a frame arrives
as a pattern position by default.

## The three combinator shapes (why this is the whole design space)

A pairing/replication combinator sits on exactly one of three shapes; conflating
them is the thing to avoid:

| Shape | verb | structure | status |
|---|---|---|---|
| **fold** — sequential, carries an accumulator | `chain` | `f(f(f(z,a),b),c)` — the `sum` shape | HAVE |
| **zip / map** — parallel, independent per copy | `place`, `connect` | one body per matched tuple | HAVE `place`; `connect` to refactor |
| **aggregate-N** — N-at-once → one indivisible thing | `hull`, `skin`, `loft` | needs all N to define one face | HAVE |

`connect` is a **zip**, not a fold — that is why folding connects is ill-typed
(`connect A B` is geometry, not a FrameSet to feed onward). n-ary "one geometry
over N frames" decomposes into binary **zip + tupling** (below); n-ary "one
indivisible surface over N sections" does **not** decompose and already has
`skin`/`loft`/`hull`. So no new arity ladder is needed — only `zip` (the missing
binary of the middle row).

---

## 1. Tuples — generalize `(…)`, do NOT infer from `[…]`

The role principle (op-sem §2.1) settles the syntax: **`(…)` is the product; `[…]`
is the list.** We do NOT overload `[…]` and infer tuple-ness from sort-variation —
that would (a) collide with the shipped `of [disc, quad]` cycle (a type-varying
**list**) and (b) make the bracket un-classifiable without the checker, which the
language forbids (agent-forward: intent decides the bracket).

Current state (verified): `(a,b,c)` → `A.VecLit` → sort `VEC` (numeric, flat, not
per-position); `[a,b,c]` → `A.ListLit` → `Group(τ)`. So the tuple bracket already
exists — it is specialized to numeric vectors.

**Design.**
- `( e₀ , e₁ , … )` (arity ≥ 2, comma-separated) constructs a **product** whose
  sort carries **per-position sorts**: `Tuple[S₀, S₁, …]`. `( e )` with no comma
  stays plain grouping (the comma is the tuple signal — as `VecLit` already works;
  1-tuples do not exist and are not needed).
- A `Tuple[…]` at arity 2 or 3 whose positions are all in **`NUMERIC`** (`Scalar`,
  `Distance`, `Angle`, `Length`, `Ratio`, … — `types.py:29`) **is** a `Vec`: it
  additionally supports vector arithmetic (`+`, `·`, `×`, rotation). The predicate
  is `∈ NUMERIC`, **not** all-`Scalar` — else `move (0, 0, h)` with `h: Distance`
  (the common case) would stop being a coordinate.
- The op-sem sort grammar (§2, line 52) gains `Tuple(S₀,…,Sₙ)` alongside
  `Group(τ)`. Subtyping is component-wise (`Tuple(a₀,…) <: Tuple(b₀,…)` iff same
  arity and each `aᵢ <: bᵢ`); no cross-arity subtyping.

**D1 is a sort-MERGE, not a subtype refinement** (review correction). "Make a
`Scalar` product a *subtype of* the old `Vec`" is **unrepresentable**: `subtype()`
returns `False` the moment `a.sort != b.sort` and has no cross-sort rule
(`types.py:102`), and `Type` carries a single `elem` (`types.py:61`) — it cannot
hold N component sorts. So the work is concretely:
1. `Type` gains a `comps: tuple[Type,…]` field (used only when `sort == TUPLE`);
   `subtype()` gains a `TUPLE` branch (equal arity + component-wise `subtype`).
2. `VEC` stops being a distinct constructed sort. Every `sort == VEC` /
   `srt in (…, VEC, …)` test becomes an `is_vec(t)` predicate = `t.sort == TUPLE
   and len(t.comps) in (2,3) and all(c.sort in NUMERIC for c in t.comps)`.
   Known sites to migrate (verified): `_POINT_LIKE` (`checker.py:107`), the numeric
   guard `checker.py:662`, material colour channel (`checker.py:3627`), rotate/axis
   (`checker.py:3994`, `:4034`), and the evaluator's `_v3`/`VecLit` handling.
3. `_inf_VecLit` today returns `T(VEC)` for **anything** in parens without
   inspecting components (`checker.py:3333-3336`) — even `(steel, 0.1)`. Per-position
   inference is therefore a genuine soundness *gain*, not just a rename.
The blast radius is bounded and mechanical, but it is a sort merge — do not
under-scope it as "a refinement."

## 2. Destructuring binders — `{ (a, b) -> … }`

Closure params today bind by **sort-role** (`_bind_stamp_params`: a `Frame` binder
gets the copy's frame, an `index` binder gets `idx`). That cannot express "the
first frame" vs "the second frame" of a pair — two `Frame`-sorted binders would
both receive the same value. Positional **tuple destructuring** fixes this and is
the enabling piece for `zip`:

```
map (zip A B) of { (a, b) -> strut a b box:0.1 }    -- (a,b) : (Frame, Frame)
map (zip (zip A B) C) of { ((a, b), c) -> … }        -- nested products destructure
```

- A binder position may be a name (`x`), a sort-annotated name (`x: Frame`), or a
  **destructuring pattern** `(p₀, p₁, …)` matching a product, nesting allowed.
- Binding is **positional** inside a pattern (unlike the order-free sort-role
  binders); a pattern's arity must match the product's arity (else a static error).
- This composes with the existing index/Frame binders: `of { i: index, (a,b) -> … }`
  stays legible (index by role, pair by pattern) if a use ever needs both.

## 3. `zip` — the composable binary pairing

```
zip A B            -- a collection of matched products, (aᵢ, bᵢ) per position
zip A B C          -- variadic sugar == zip (zip A B) C  (left-assoc; flattens the
                   --   nesting so the binder is { (a,b,c) -> }, not { ((a,b),c) -> })
```

- **Type.** `zip : Coll<X> × Coll<Y> → List<Tuple[X, Y]>` (and `FrameSet` counts as
  `Coll<Frame>`). Output is a **list of products** — the exact nesting the op-sem
  §2.1 coherence check predicts.
- **Frames carry orientation, not just position** (review gap). When an operand is
  a `FrameSet`, its positions enter the tuple as full **frame values**
  (`_frame_value` → `("frame", origin, normal, up, right)`, `evaluator.py:2114-2125`),
  NOT bare `.pos`. `connect` today reads only `fa.pos` (`evaluator.py:1454`), but a
  general `of { (a, b) -> … }` body must be able to read `a.normal`/`a.right` (an
  oriented/tapered strut, a `loft` between per-pair profiles). So `zip` preserves the
  frame; `strut`/consumers project `.origin` when they only need the point.
- **Length.** Index-matched, truncating to the shorter operand (same rule
  `connect` uses via `zip(a.frames, b.frames)`); a length mismatch is a
  **lint** (`W-ZIP-RAGGED`), not an error — deliberate truncation is common (pair a
  ring with a shorter accent list). Give both operands the same count to silence it.
- **Consumer = a genuinely NEW collection-stamp core** (review-2 correction — it is
  NOT a `_stamp_frames` reuse; three pieces of that machinery do not transfer). D5's
  claim that `place`/`scatter`/`map` already consume a zipped list is FALSE: `place`
  raises unless its arg is a `FrameSet` (`evaluator.py:2393`), `scatter` is
  surface-chart-only (`:2532`), and `map`'s `_map_over` binds a single param with NO
  destructuring and returns a bare `G.Group` with NO rig harvest (`:2888-2901`). So a
  `List<Tuple>` is consumed by a **new core that REPLACES `_map_over`**, iterating the
  list and per element:
  1. **binds the destructuring pattern** positionally;
  2. **decides embed-vs-pose at RUNTIME, not by param sort.** `_stamp_frames`'s
     detector keys on a `Frame`-*annotated* param (`fparams = {nm … if srt=="Frame"}`,
     `:2152`) — a pattern position `(a,b)` carries no such annotation, so that gate
     never fires and cannot be reused. The new core must instead see which bound
     positions hold a runtime frame value and test *those* names against
     `refgraph.refd_names(body)`: **any referenced frame position ⇒ embed** (body
     self-places from `a.origin`); a frame position **ignored ⇒ pose** by it; **no
     frame position ⇒ value-map** (e.g. a `(param, colour)` tuple);
  3. to pose, **reconstruct a `Mat4` from the 5-tuple frame value** — `_frame_value`
     emits `("frame", o, n, up, right)` (`:2114`) and there is **no inverse in the
     evaluator today**; this is a new helper (`_frame_value` → `Mat4`), NOT
     `G.Frame.mat()` (which the 5-tuple has no method for);
  4. **harvests rigs** — THIS block is the one genuine reuse of `_stamp_frames`
     (`:2196-2213`), so a rigged sub-shape body keeps its rig.
  Because it replaces `_map_over`, `map (faces s) of { f -> … }` still works (no frame
  → value-map). `zip` is NOT limited to FrameSets: `zip (ring 8) [red, …]` pairs
  frames with data, consumed by the same core (frame position referenced → embed) —
  see §5. **Multi-frame tuples** (`zip (ring) (ring)` → `(a,b)`): `connect`'s body
  references both → embed → no re-pose (correct; `_strut` already builds in world
  coords from origins, `:1454`), and the "any referenced ⇒ embed" rule (2) makes the
  partial case unambiguous.

## 4. `connect` becomes sugar

```
connect A B with strut box t   ≡   map (zip A B) of { (a, b) -> strut a b box:t }
```

- Keep `connect A B with strut box|cyl t` as **surface sugar** (it reads well for
  the common truss case and `with strut` is the applied-resource form — consistent
  with the `of`/`with` law). It desugars to the `map (zip …) of { (a,b) -> strut … }`
  core.
- **Expose `strut`** as an author-facing primitive: `strut a b box:t` /
  `strut a b cyl:t` builds one bar spanning frames `a`→`b` (the internal `_strut` +
  `_align_z`, lifted to a call). This is what makes the desugaring authorable and
  unlocks the general two-frame closure body (a tapered strut, a pipe, a rigged
  piston, a `loft` between per-pair profiles — anything).
- **`strut` is ALREADY a head with a different signature** (review flag — must
  reconcile). Today `strut box t` is the connector-SPEC read inside `with strut …`
  (checker types `h == "strut"` → `Solid{Field,Faces,Edges}`, `checker.py:4577`;
  evaluator only reads it as `w.head == "strut"` inside `_call_connect`,
  `:1448` — there is NO `_call_strut`). The new author-facing `strut a b box:t` puts
  two **Frames** in the leading positionals — a genuinely different arity/signature
  for the same head. **Dispatch on WHERE the shape lives, not "is the first
  positional a Frame"** (review-2: the latter is un-decidable — the current rule
  `checker.py:4577-4582` skips every `A.Name` positional so `box`/`cyl` aren't
  resolved as vars, and in `strut a b box:t` the frames `a`/`b` are *also* Names →
  they'd be skipped and never Frame-checked, letting undefined vars through):
  - **shape as a KEYARG** (`strut a b box:t` / `cyl:t`) ⇒ the BAR form ⇒ infer the two
    leading positionals expecting `Frame`, and `t`;
  - **shape as a leading POSITIONAL word** (`strut box t`) ⇒ the resource-SPEC the
    desugared `with strut` reads syntactically (`_call_connect`, `:1448`, unchanged).
  So rework `:4577` to branch on the `box:`/`cyl:` keyarg presence and actually
  resolve `a`/`b`/`t` in the bar branch (today it validates none of them). Add
  `_call_strut` for the bar; keep the no-op spec read for the connect path.
- n-ary trusses that genuinely touch >2 rails compose: `map (zip A B C) of {
  (a,b,c) -> strut a b + strut b c + strut c a }` (a triangular-section web). A
  *filled* N-gon panel over the tuple is `fill`/`skin`, not `strut` — the
  aggregate-N row, unchanged.

## 5. Why this earns its keep beyond `connect` — `index` recession

`index` was called out as the most out-of-place construct in the language (added
for real value: per-copy variation). `zip` + destructuring is its **declarative
replacement** for the pairing cases:

```
-- today (ordinal counter indexing into a parallel list):
place (ring 8) of { i: index -> stud |> finish [red, blue, …][i] }
-- with zip (the pairing is STATED, not reconstructed):
map (zip (ring 8) [red, blue, …]) of { (f, c) -> stud f |> finish c }
```

Note the consumer: a bare `FrameSet` (`ring 8`) is posed by **`place`**; a `zip`'s
`List<Tuple>` is iterated by **`map`** (§3's new core — a referenced frame position
embeds, so the body self-places on the ring). FrameSet → `place`, zipped collection
→ `map`, both hitting the frame-aware placement path. *(The `stud f` shorthand —
passing a frame value as a positional to a sub-shape and having it self-place — is
NOT verified machinery today; the checked embed contract is a body that constructs
its geometry from `f.origin`/`f.mat` explicitly (`|> move`/`align`/attach). Treat
`stud f` as illustrative until that sugar is validated, or spell the placement.)* The counter and the subscript both
vanish. `index` then recedes to the few cases that need genuine ordinal position
(a phase `θ = i·τ/n`, a gait offset) rather than a pairing. This is the strategic
payoff: `zip` is not a truss feature, it is the principled pairing primitive the
language was faking with `index`.

---

## 6. Decisions (with recommendations)

- **D1 — unify `Vec` into `Tuple`, or coexist?** *Recommend unify, as a sort-MERGE
  (see §1 for the corrected mechanics).* `(…)` always constructs a product; `Vec` is
  the arity-{2,3}, all-`NUMERIC` refinement carrying vector arithmetic — recognised by
  an `is_vec(t)` predicate, not a subtype edge (which the relation can't express,
  `types.py:102`). Cost: add `Type.comps` + a `TUPLE` branch to `subtype()`, and
  replace the enumerated `sort==VEC` sites (§1) with `is_vec`. Alternative (keep
  `VecLit`/`VEC` distinct, add a separate `TupleLit`) reintroduces
  sort-inference-within-parens and a second AST node for no conceptual gain.
- **D2 — variadic `zip` flattening.** *Recommend flatten:* `zip A B C` binds
  `{ (a,b,c) -> }`, not `{ ((a,b),c) -> }`. Nesting stays available by explicit
  `zip (zip A B) C` when an author wants the tree. Flattening matches the mental
  model ("pair these three streams") and keeps binders shallow.
- **D3 — tuple access beyond destructuring.** *Recommend destructure-only for v1.*
  No `t.0` / `t.x` field access yet; the pairing use never needs it. Revisit if a
  use wants to pass a tuple around and project later.
- **D4 — ragged zip = lint, not error (§3).** Confirmed: truncate + `W-ZIP-RAGGED`.
- **D5 — does `zip` return a `List` or a bespoke `ZippedFrameSet`?** *Recommend a
  plain `List<Tuple>`* (keeps `zip` general — works on any collections, §5). **But the
  original consumer claim was FALSE** (review): `place` requires a `FrameSet`
  (`evaluator.py:2393`), `scatter` is surface-only, and `_map_over` neither
  destructures nor carries rigs. The `List<Tuple>` is consumed by the NEW
  collection-stamp core (§3) that replaces `_map_over` — runtime frame-position
  detection, a 5-tuple→`Mat4` pose helper, and only the rig-harvest block reused from
  `_stamp_frames`. A tuple with no `Frame` is a value-map (legible). So the return
  stays a plain list; what changed is the consumer, not the type.
- **D6 — keep `place` and `map` distinct, or collapse them?** Once `map (zip …)`
  poses (frame-carrying tuples), the two verbs share a core and the difference
  narrows to the iterand. *Decision: keep them distinct (option C), by INPUT
  CONTRACT.* Less pure than collapsing (they share the collection-stamp core), but it
  buys **better static analysis and clearer intent**:
  - **`place <FrameSet> of { f -> … }`** = *iterate POSES and apply them.* Requires a
    `FrameSet` (errors otherwise — the guardrail that catches "you handed me a solid,
    not poses"); the body may be frame-agnostic and still land on each pose.
  - **`map <count|collection> of { x | (a,b) -> … }`** = *iterate VALUES.* The body
    owns its result; a value that IS/CONTAINS a `Frame` (a `zip` tuple) is posed via
    the shared core, but `map` fed a bare `FrameSet` still errors → "use `place`".
  So the axis stays **poses vs values**, with `zip` bridging them (a tuple is a value
  that may carry a pose). Rejected: **A** (map never poses — cleaner and would delete
  the pose-machinery, but breaks auto-placement of zipped data when the body ignores
  the frame) and **B** (collapse `place` into `map` — most uniform but discards the
  FrameSet guardrail and a good verb name).
  - **Cardinality (`place` vs `attach`):** `place` is the MANY side of the count axis
    (mounting plan §4); a **bare `Frame`** (from `surf @ (u,v)`, `p @ t`, an anchor) is
    seated by **`attach X to:<frame>`** (the single side = zero-DOF joint), NOT by a
    single-`Frame` `place`. A `FrameSet` of one (`ring count:1`) already flows through
    `place` — only a bare `Frame` routes to `attach`. Letting `place` swallow a bare
    `Frame` would blur the count axis exactly as map-posing blurred place/map.
  - **Build note:** C RETAINS the §3/§7.3 pose-machinery (runtime frame detection +
    5-tuple→`Mat4`); it does not shrink the build the way A would have.

## 7. Missing machinery (the build surface)

1. **AST/parser** — a product literal (generalize `VecLit`); a **destructuring binder
   pattern** as a new closure-param shape. Note closure params are `(name, ann)`
   string pairs today (`parser.py:916`); a pattern needs a new param node, and both
   `_inf_Closure` (`checker.py:3472`) and `_bind_stamp_params` (`evaluator.py:2132`)
   iterate `(pname, psort)` — both learn the new shape. The binder grammar is safe:
   `_scan_arrow` counts bracket depth so `->` after `(a,b)` is still found
   (`parser.py:945`), and a leading `(` in a param is currently a hard reject
   (`parser.py:917`), so no collision with a sort-annotated group.
2. **Sorts/checker** — `Type.comps` field + a `TUPLE` branch in `subtype()`
   (`types.py:99`, equal arity + component-wise), AND propagate `comps` through
   `Type.with_facets`/`drop`/`add` (`types.py:63-70`, which rebuild `Type(sort,…,elem)`
   and would silently drop it); per-position inference in `_inf_VecLit` (today returns
   bare `T(VEC)` for anything, `checker.py:3333`). The `VEC` sort-merge (§1) touches
   MORE sites than first listed — full set: `_POINT_LIKE` def (`:107`) but the real
   test is `st in _POINT_LIKE` over a bare `.sort` (`:1823`, so thread the full `Type`,
   not `.sort`, before applying `is_vec`); numeric guard (`:662`); colour channel
   (`:3627`); rotate/axis (`:3994`, `:4034`); `_inf_FieldAcc` returns `T(VEC)` for
   `.origin`/`.normal`/`.up`/`.right` (`:3393`, `:3395`); `ANN_SORT["Vec"/"Vec2"/"Vec3"]`
   (`:243` — a `x: Vec` annotation must yield the refinement type); and a decision on
   `Empty(VEC)`/`∅:Vec` (`types.py:102` Empty branch). `zip` typing rule; `W-ZIP-RAGGED`.
   **Two binder-related checker fixes:** (a) position sort-checking — `_inf_Closure` is
   context-free, unannotated params bind to `ANY` (`:651`), so verifying `{(a,b)->}`
   positions as `Frame,Frame` needs the scrutinee's element type threaded into the
   binder (arity is structural; position sorts are not without this); (b) the **map
   I-UNIFORM lint** (`:4529-4538`) indexes `blk.params[0][0]` assuming the first param
   is the index NAME — a destructuring pattern makes that malformed and a zip-map has
   no index, so it must skip the lint for pattern binders (else a false-positive
   "map closure ignores its index" on every `map (zip …)`).
3. **Evaluator** — a tuple value (a distinct runtime tag would help vs the bare
   Python-tuple overload that today only *raises* in `_v3`, not corrupts, `:615`);
   **replace `_map_over`** (`:2888`) with the new collection core (§3): destructure +
   RUNTIME frame-position detection (the `srt=="Frame"` gate at `:2152` does NOT fire
   for patterns) + a new **5-tuple→`Mat4`** pose helper (no inverse of `_frame_value`
   exists) + the rig-harvest block reused from `_stamp_frames` (`:2196`);
   `_bind_stamp_params` binds destructuring patterns positionally; `_call_zip` (emit
   full frame VALUES via `_frame_value` `:2114`, not `.pos`); `_call_strut` (two-frame
   branch, §4); `connect` desugars to the new core.
4. **Vocab/docs** — `zip` head (+ the `strut` two-frame signature); cheatsheet
   (pairing idiom, `strut`, `connect`-as-sugar); op-sem §2.1 states the principle —
   add the `Tuple` sort to §2 and the `zip` typing rule to §3.

## 8. Build order (each an independent, falsifiable step)

1. **Tuple sort merge** (D1/§1): `Type.comps` + `subtype()` `TUPLE` branch,
   per-position `_inf_VecLit`, `is_vec` replacing the `sort==VEC` sites. *Test:*
   `(steel, 0.1)` types as `Tuple[Material, Scalar]`; `(x,y,z)` AND `move (0,0,h)`
   with `h: Distance` still work everywhere a `Vec` is wanted (the `NUMERIC` predicate,
   not all-`Scalar`); a coordinate arity error still fires; a bad component like
   `move (steel, 0, 0)` now correctly rejects.
2. **Destructuring binders** (new param node; extend `_bind_stamp_params` +
   `_inf_Closure`; **skip the map I-UNIFORM lint for pattern binders**, `checker.py:4529`).
   *Test:* a pattern binds both positions; arity mismatch `{ (a,b,c) -> }` on a 2-tuple
   errors; `map (zip …) of { (a,b) -> … }` does NOT fire a false I-UNIFORM. (Position
   *sort* checking lands with step 4, which supplies the scrutinee element type, §7.2.)
3. **Replace `_map_over` with the NEW collection core** — destructure + RUNTIME
   frame-position detection (the `:2152` `srt=="Frame"` gate does not fire for
   patterns) + a new **5-tuple→`Mat4`** pose helper (no `_frame_value` inverse today) +
   the rig-harvest block reused from `_stamp_frames`. *Test:* `map (faces s) of
   { f -> thicken f }` unchanged (no frame → value-map); a rigged sub-shape body over a
   collection keeps its rig (was dropped by `_map_over`); a `{(a,b)->cube}` body that
   ignores its frame poses by it, a `{(a,b)->strut a b}` body embeds (no double-pose).
   This is the desugar target step 6 needs.
4. **`zip` (binary) → `List<Tuple>`** carrying full frame values + `W-ZIP-RAGGED`.
   *Test:* `zip (ring 4) (ring 4)` builds 4 pairs; unequal counts truncate + lint;
   `zip (ring 8) [red,…]` pairs frames with data; `a.normal` is readable in the body.
5. **`strut a b box|cyl:t` as a call** — add the two-frame branch to the existing
   `strut` head (§4), keeping the no-frame resource-spec branch. *Test:* one strut
   spans two frames (midpoint/length/align-Z match the old `connect` bar); `with strut
   box t` inside a `connect` still parses as the spec.
6. **`connect` desugars** to `map (zip A B) of { (a,b) -> strut a b box:t }` through
   the step-3 core; `cargo_crane` renders byte-identical. *Test:* crane leg truss
   unchanged pre/post.
7. **Variadic `zip` flatten** (D2) + `map (zip A B C) of { (a,b,c) -> }`. *Test:* a
   3-rail web builds; the flattened binder reads `(a,b,c)`.
8. **Blind eval round** (the `aitna-eval` skill): does a cold author reach for
   `zip … of { (a,b) -> }` for a truss and for a paired-data placement? Log naming +
   discoverability findings.

## 9. Non-goals / out of scope

- **No `connectN` verb** — n-ary is composition of `zip` (§4), not new arity.
- **No fold generalization** — that shape is `chain`; do not merge it with `zip`.
- **No aggregate-N replacement** — `hull`/`skin`/`loft` stay the "one indivisible
  surface over N sections" tools; `zip` is discrete pairing.
- **No inferred `[…]`-as-tuple** — settled against (op-sem §2.1); `(…)` is the tuple.

## 10. Risks

- **`Vec` sort-merge blast radius** (D1/§1) — many sites, and it is NOT a subtype
  edge (unrepresentable, `types.py:102`). Mitigate by landing `Type.comps` +
  `is_vec` + the full site sweep (§1) as step 1 with the existing suite green before
  anything else builds on it; the `NUMERIC` predicate (not `Scalar`) keeps
  `Distance`/`Angle` coordinates valid. Migrate the `.sort`-only point-like tests
  (`checker.py:1823`) by threading the full `Type`, not a bare sort. *(This risk
  previously mis-stated the fix as a "structural subtype of Vec" over a "Scalar
  product" — both are the v1 errors §1/§6/D1 correct; do not follow them.)*
- **Binder grammar ambiguity** — a destructuring pattern `(a, b)` in a param list
  must not collide with a sort-annotated group; keep the pattern rule syntactically
  distinct (a parenthesised name list before `->`).
- **`zip` over-scoping** — resist making `zip` a general-purpose iterator combinator
  library; it is one binary pairing op. Anything else (filter/take/etc.) is a
  separate question with its own justification.
