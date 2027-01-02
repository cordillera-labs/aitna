# Aitna — Non-Obvious Findings

Living reference for language/implementation details that are surprising, easy to
get wrong, or that bit us once and will again. Each entry is a self-contained
gotcha with the *why* and how to stay faithful to it — especially across the
Python reference (`aitna/`) ↔ Rust core (`rust/aitna-core/`) port, where the two
must agree bug-for-bug.

---

## Two polygons with one chord read as an open mesh (2027-01-01)

`sticker_marks::globe` was open in some bakes of one source and closed in others. The mesh of Blender was closed each time.
Blender triangulates each polygon alone. Two polygons that meet along a nearly straight row of vertices `a m b` can both
take the chord `a b`, and four triangles then hold it. The corners of a polygon decide if it takes the chord, and the EXACT
solver changes their order from run to run.

So `mesh_equiv.mesh_metrics` reads the topology of the reference from its POLYGONS, not from their triangles. Of 32 fresh bakes
each is then closed, and the pins of `globe`, `pipe` and the `coat` of `strike_craft` are gone. A mesh that is "open" here with four triangles on an edge, and with
no edge of the polygon mesh that has one face or three, has this cause.

The rows of near vertices come from `arrange.py`: it divides the WHOLE mark at the x of each vertex, so two vertices that
almost agree in x give strips of 1 micrometre in each cell. A trial that ends a cell only at its own corners gave 237 points
in place of 509 for the raised solid of `globe` (TECH_DEBT). It did not cure the count by itself.

## A rule that samples the params must not compile the whole model each time (2026-12-30)

`W-FRAME-JUMP` asks one model at 18 to 144 values, and a compile of the `speedway` takes 10 s. In `night_runner` 3 of
32 parts hold a frame, and they take 8 % of the compile. `review/slice.rs` compiles only those.

- **A part that HOLDS a frame is not a part whose frame MOVES.** Each leg of `hexapod` holds two rails, and 11 params reach the
  leg. One of them, `femur_length`, reaches a rail. So the slice follows an argument into the shape that receives it.
- **The slice reads names and resolves no scope**, so it can be wrong. It is compiled at rest first, and its reads must be reads
  of the full model. That check sees a lost statement and not a param that the walk missed. For that, compare the slice
  with the full model at each sampled value over the corpus: 553 values in 501 programs, no read missing (2026-12-30).
- **A slice can build where the model does not.** A part with no frame can refuse a value. A row must not
  name a value that the author can never see, so the full model builds once before a new row counts. A failure in
  the slice is a failure of the model too.

---

## A program with picks must go through `picks::open` (2026-12-30)

`param handle: Solid in <knob, lever>` has no meaning for the evaluator. `picks.py` / `picks.rs` replace each
read of a pick before the checker and the compiler, and an instance of a shape with picks then names a
VARIANT, `drawer‹1›`. Three things follow.

- **A new caller that parses and compiles must use the entry.** `picks::open` (Rust) and `picks.prepare`
  (Python) give the program, the resolver and the numbers. The imported modules in that resolver hold
  the variants, so the resolver belongs to the program. Rust refuses an instance whose pick has no option.
- **A place that makes an id or a message from the name of a shape must call `plain`.** The mark reached
  the part ids of `attach unit(…)`, the skip rows and the instance records before a test looked for it.
- **Two rows of one text can be two rows.** A variant and its shape have the same source lines. The dedup of
  `Checker.err` compares the shape too, or the row of the variant hides the row of the author's shape.

## Steps that are multiples of one number do not fill a box (2026-12-31)

The `mechanism` tier reads poses inside the box of all joint ranges. Axis `k` of sample `i` had the fraction of
`(i + 1)·(k + 1)·φ⁻¹`. That is `k + 1` times the value of the first axis, so ALL points lie on one curve, for each number of
samples. Each axis alone looks well spread, and a test of one axis passes. Two arms that cross in 13 % of
the combinations of their two swings had no `W-CLASH` at 1000 samples.

- **The steps of two axes must have no whole-number relation.** `rigmath.spread` / `rigmath::spread` take `√p_k`, with
  `p_k` prime number `k`. The square root is exact to the last bit in IEEE arithmetic, so both kernels have the same poses.
- **Test the pairs of axes, not the axes.** The unit test asks that the points of each two axes meet each cell of a 5 × 5 grid.
- **The number of samples is a limit too, and it has no knee.** Measured on 300 random machines of 1 to 4 arms with 1 to 4 joints
  each. The truth is the union with 4096 samples: 1486 pairs of parts that can meet, and 1032 of them at no end of one joint alone.

  | mixed samples | pairs found | with the end rows | with 4 poses for each two joints | time of one review, with the end rows |
  |---|---|---|---|---|
  | 0 | 31 % | 39 % | 43 % | 11 ms |
  | 16 | 53 % | 58 % | 61 % | 14 ms |
  | 32 | 60 % | 64 % | 67 % | 16 ms |
  | 64 | 67 % | 70 % | 72 % | 20 ms |
  | 128 | 75 % | 78 % | 79 % | 28 ms |
  | 256 | 82 % | 84 % | 85 % | 45 ms |

  The old steps found 53 % at 16 and 74 % at 256. The default is now 64 and the end rows. A clash that fills the share `s` of the box
  needs about `1 / s` samples. A driver param costs a compile for each pose, so a large model pays about 0.1 s for each sample.
- **`rigmath.end_rows` gives each two joints their four combinations of ends in `2 + 2·⌈log₂ n⌉` poses**, 14 for 40 joints. Four poses for
  each two joints would be 3120. The other joints are at an end too, and not at rest.
- **A review with no `W-CLASH` says that no pose that it READ has one.** The CLI prints the number of mixed poses, and the JSON has it as
  `mixed_poses`.

## A search down the distance of two parts finds what 4096 samples miss (2027-01-01)

`clash/seek.rs` starts at the 16 sampled poses where a pair is nearest, and moves one joint at a time to a smaller distance. On the 300 random
machines of the entry above, the union of all runs has 1589 pairs that can meet.

| poses | pairs found | time of one review |
|---|---|---|
| 64 samples and the end rows | 66 % | 13 ms |
| 4096 samples | 94 % | 0.6 to 2.3 s on two of them |
| 64 samples and the search | 99 % | 24 ms |

- **The distance tells where to go, and a sample does not.** Two cubes that meet in 4 poses of 10000 have no row at 64 samples, and the search finds them.
- **The distance of the BOXES comes first.** It costs nothing beside a mesh, and most pairs of a large model never leave it. A pair whose
  nearest boxes stay farther than half of what the samples changed is not searched. That took `octopod_strider` from 188 s to 4 s.
- **A pair that always touches gives no direction:** its distance is 0 at each pose. So each pair has a limit of work, and not of steps.
- **The search needs a trace of its own.** `Dofs` gives the joints as functions of the drivers from one traced compile. A trace that starts at other
  SIZES can lose how a joint follows a size, and its guards can fail at each pose that could show it. Then a test of it against the compiled poses
  says nothing. `iris_hatch` had a false clash of a ram with its pin in two of 64 random settings. The trace now starts at the sizes of the
  model, and it is tested at the rest and at the end of each driver.
- **The rest of a param is its default.** `AssetIR::param_values` holds the BOUND values only. The first version read 0 for the rest of a param, and
  found three clashes in `octopod_strider` at a stature that the model does not have. The `rangeset` poses had the same mistake.

## `AssetIR::param_values` has the BOUND values, and no default (2027-01-01)

A `param` that no caller sets is not in `param_values`. The `rangeset` poses read 0 for it, so an axis went to its ends with the others
at 0 and not at their defaults. No golden had a param in a set with a default other than 0. **Read `param_values`, and then `params[name]["default"]`.**

## A ray that counts crossings is wrong inside solids that overlap, and a search pays for it (2027-01-01)

`inside` counts the crossings of one ray. A `group` of solids that overlap has the shell of one solid inside the other, so the count is even in
the shared part, and it can be odd beside it. `rest_depth` climbs from each such start, and the winding number refuses the end of the climb. So
`best` never moves, and the next box climbs again: 128 s for the cradle of a cannon on its table in `strike_craft`, where the two parts only touch.

- **Ask the exact test at the START of a climb too.** One test costs a walk over the triangles, and a climb costs up to 1500 points.
- **Measure before you blame the samples.** The same review got slower when it read more poses, and the poses were not the cost.

## A place on a body reads its exact box, so a size typed by hand in `@ (u, v)` goes wrong (2027-01-01)

The box that `@ center`, `@ (u, v)` and a face read is the proven box of the shape (`extent::place_box`). Before, a prism
of 16 sides gave the box of its circle. `hexapod.aitna` had the radius of that circle typed in the seat of a ram,
`(fold_y + 0.036) / (femur_length + 0.072)`, so the ram left its pin by 0.5 mm. No lint saw it. Only
`hexapod::the_default_walks` did, and that test runs in the daily run alone.

- **A seat must not repeat a size of its host.** Draw the host as a `let`, and attach `by:` the same place on that drawing:
  the offsets cancel. `hexapod.aitna` shows it (`top_of`).
- **The normal of the `by:` frame points INTO the host.** `frame(origin: PLACE, normal: (0, 0, -1), up: (0, -1, 0))` keeps a piece
  where it is drawn on a top face. With `PLACE` alone the piece stands on its head, and no diagnostic says so.
- **A mount on a `let` piece does not ride the part that holds the piece.** Make the piece a part of its own.

## Values & Types

### BOOL_IS_A_FLOAT: `true`/`false` are numeric values (1.0/0.0), but a `Bool` *type* — two layers that must not be conflated

Aitna has **no distinct boolean value at runtime**. The language denotes geometry,
transforms, and numbers; there is no `if`/branching that needs a real boolean. So
the literals `true`/`false` are just numeric constants:

```python
# aitna/vocab.py
# boolean literals → 1.0 / 0.0 (the checker also accepts them as names).
BOOLS = {"true": 1.0, "false": 0.0}
```

This is a deliberate choice (like C, GLSL, early Lua), **not** a bug. But the
reference keeps a two-layer split, and conflating the layers is the trap:

- **Type layer** — `_inf_Name` (checker.py ~4016) infers `true`/`false` to sort
  **`Bool`** (`T(BOOL)`), so arg-sort checking knows they're the boolean-flavored
  constants (e.g. a `flip:` channel wants a `Bool`, not an arbitrary number).
- **Value layer** — the constant folders `_scalar_folder` (checker.py 2374) and
  `_const` (checker.py 3205) resolve `true`/`false` to the **floats** `1.0`/`0.0`,
  because that *is* the runtime representation.

**Consequence in the folder (this is the subtle part).** Inside `_scalar_folder`,
the **only** thing that produces a genuine Python `bool` is a **comparison
operator** (`<`, `>`, `==`, …). A name (`true`, a const, a param) folds to a
number; arithmetic folds to a number; a comparison folds to a `bool`. This is
exactly what makes W-WHERE-REST precise:

```
where x            # x folds to a NUMBER (e.g. 0.8) → never fires
where a < b        # folds to a real bool → fires only if it's False
```

The fire condition is Python `v is False` (identity). A float `0.0` is **not**
`False` (`0.0 is False` → `False`), so a bare numeric predicate can never trip the
lint. If `true`/`false` folded to Python `True`/`False` instead, `where false`
would spuriously fire W-WHERE-REST — flagging a literal the author wrote, which is
a different and weirder situation the reference intentionally does *not* flag.

**The genuinely quirky corner (documented, ported faithfully, do NOT "fix").**
Because literal-bools are numbers but comparison-bools are real bools, the folder's
type-mixing guard —

```python
if a is None or b is None or isinstance(a, bool) != isinstance(b, bool):
    return None
```

— treats `true` (the number `1.0`) and `(x < y)` (a real bool) as **different
types** and refuses to combine them. So `true == (x < y)` folds to `None`
(skipped), even though both are semantically "booleans." This is inconsequential
in practice: real `where` predicates are comparisons, and `None` just means "can't
statically decide, skip," which is always safe for a lint. It only *looks* wrong if
you assume `true`/`false` and comparison results are the same kind of value — they
are not, at the value layer.

**Rust port (must mirror both layers):**

- Value layer: `const_name_val` returns `true → 1.0` / `false → 0.0` (merged with
  the numeric `CONSTS`, which is fine — the sets are disjoint), and the folder's
  `FoldVal::Bool` is produced **only** by comparison ops. `sem::check_where_rest`
  fires only on `Some(FoldVal::Bool(false))`. See `rust/aitna-core/src/sem.rs`
  (`scalar_fold`).
- Type layer: `true`/`false` infer to sort `BOOL` (`"Bool"`) in `infer_name`.

**How this could bite us later:**

- Adding real boolean *values* (a runtime `Bool`, an `if`/`select`, logical
  `and`/`or`) would break the "the only bool is a comparison result" invariant that
  W-WHERE-REST (and any future fold-based lint) leans on. If you do that, revisit
  every `is False` / `FoldVal::Bool` check and the type-mixing guard together.
- Any new lint built on `_scalar_folder` / `scalar_fold` inherits this: do not
  assume a folded `true` is distinguishable from the number `1.0`, and do not
  assume a folded predicate that "is falsy" (`0.0`) is the same as one that folded
  to `False`. Only a real comparison-`False` should drive a "constraint violated"
  conclusion.
- The type-mixing guard means mixed bool/number sub-expressions fold to `None`
  (skipped), never to a wrong answer — keep that property when extending the
  folder's op table.

---

## Parser & Grammar

### Codegen-fatal parser bugs are invisible to the type checker — the class, not just the two instances

Two arg-gather bugs slipped past the checker and only surfaced at realize time
(they produced a *different valid parse*, not a reject):

1. `a - b` mis-parsed as the call `a(-b)` — `-` was missing from the arg-gather
   **stop set**. A `-` spaced on BOTH sides is binary subtraction; a glued `-x`
   is a negative argument. The stop set must distinguish them.
2. `-deg(20)` parsed as `(-deg)(20)` — unary minus bound tighter than a glued
   call. Fixed by having the `neg` operand parse `parse_postfix()`.

The durable warning is the **class**: a juxtaposition/precedence bug yields a
well-typed wrong tree, so the checker is green and only the geometry is wrong.
The differential fuzzer + realize-vs-check divergence checks are what catch this
family — a type-only test never will.

### A long literal overflows to `inf` with no message

The value layer is exact, and its lowering is a float. A literal of 400 digits lowers to `inf`, and no pass of the checker looks at the
size of a literal, only at its SORT. `inf − inf` gives NaN in the same silent way. An exponent cannot do it: it ends at 300 (GRAMMAR_SPEC
§1.3). For a probe that needs a value that is not finite, write a long digit string, and not `1e999`, which is a lexical error.

### E-CALL: `height-wall` is a juxtaposed call `height(-wall)`, not subtraction

Same family as above, promoted to a HARD error. Positional args applied to a
**non-callable** binding are now `E-CALL` (the checker previously typed the
binding silently and eval dropped the part). Named-only application stays legal
for the selector-clause idiom. Spacing is load-bearing: write `height - wall`.

### Rust `..` is an `Expr::Bin`, but the Python model has a distinct `A.Range` node

Cross-port representation split that matters for CSG detection: in the Python
reference `..` is a dedicated `A.Range` node; in the Rust AST a range is an
`Expr::Bin`. Any code that pattern-matches on node kind (e.g. CSG-operand
detection) must account for the difference — a Rust range WILL match a `Bin`
arm.

### Rust CLI `--json` encoding landmines (the schema is not the obvious one)

When reading `aitna parse --json` / `check --json` output (e.g. from an oracle or
the same-source equivalence tool):
- the diagnostics key is **`diags`**, not `diagnostics`.
- Rust `Let` uses **`value`**, not `expr`.
- `Where`'s value IS the predicate expression.
- `Emit` is `{List:[…]}`; `Finish`/`Relief` use **`subject`**, not `target`;
  the enum is `Choice`, not `ChoiceSet`; the PEG `fn` tuple is 4-wide (no return
  slot).
- **`Expr::Range` and `Domain::Range` share the serde tag `"Range"`** — the only
  discriminator is shape: a 2-element array = `Expr`; a single payload = the
  `Domain` container (unwrapped).
- `parse --json` reads source from `/dev/stdin` via `input=`.
- **`check --json` carries NO `path` key** — the envelope is `{"diags": [...],
  "parsed": true}` and multiple files produce one line EACH, in argument order. So a
  multi-file invocation must be correlated POSITIONALLY (zip the sorted arg list with
  the output lines); keying on a filename silently collapses every result onto one
  bogus entry, which looks like "the checker found nothing" rather than an error.
- Comparing a diagnostic across the two front ends needs a SOURCE conversion, not just
  two invocations: the Python reference reads pre-freeze syntax (`--` comments), the
  Rust CLI reads post-freeze (`#` comments). Run the file through
  `grammar_freeze.emit_postfreeze.emit_program_with_comments` first or the Rust side
  fails to lex and looks like a divergence. (`grammar_freeze/regressions/` avoids this
  entirely by requiring comment-free common-subset fixtures.)

### `module-info --json` is a LOAD-BEARING envelope (like `check --json`)

`aitna module-info --json <file|dir>` dumps a module's importer-facing surface:
`{"parsed": true, "exports": {member: "<Type>"}, "sigs": {shape: [key,…]},
"diags": […]}` (a dir → NDJSON, one line per `*.aitna`, each with a `"path"` key).
The cross-language `grammar_freeze/import_equiv.py` gate subprocesses it and keys
on this exact shape, so — exactly like the `check --json` envelope the fuzzer
consumes — **changing the field names / nesting silently breaks the gate**. Pinned
by `rust/aitna-cli/tests/module_info_cmd.rs`. Contract points that bite:
- `exports`/`sigs` keys are emitted SORTED and each `sigs` list is SORTED (the
  surface is a `BTreeMap`/`BTreeSet`) — the harness relies on determinism; do not
  swap the emit to a `HashMap`.
- `base_dir` is the file's own parent (so `import "lib/x"` resolves like the
  reference's `modules.load`), including in batch mode where each file keeps its
  own parent — NOT the walked-dir root.
- `exports` is the INFERRED type per member (not the annotation), captured only
  because `sem::module_surface` runs in module mode (`mod_ctx = Some`), the same
  `export_types` gate the reference uses.

### `compile_static`'s `attach`/`finish` passes are NOT `ref_eval_skip`-gated — any error there is shape-FATAL, not part-skippable

Found proving the chart-coordinate refusal's skip behavior (2026-07-31), on the
ALREADY-ACCEPTING corpus asset `relay_mast_kit.aitna` (pre-dates this fix, not
caused by it): `compile_static`'s per-`part` loop catches an eval error and
records a skip row, gated through `ref_eval_skip`'s allowlist — but `Attach` and
`Finish` statements are explicit no-ops in that SAME loop (`StmtKind::Attach {..}
=> {}`) because they're resolved in a SEPARATE later pass
(`statement_attach_mat`/`world_attach_mat` for attach; the `reliefs` block for
emboss/engrave). That pass's errors propagate with a bare `?` — UNGATED — so ANY
error there (this fix's message, but pre-existing ones too: `relay_mast_kit`
already hits "a stamped/instanced subject distributes its seat — not ported
(C4b)" this way) aborts the WHOLE shape's `compile_static` call
(`aitna compile --json` emits a top-level `{"error": …}` line for that shape),
where the Python reference always grants a graceful per-STATEMENT skip
(`EVAL_SKIPS.append(...)`, the part/attach/mark list keeps building). Confirmed
this predates the chart-coordinate fix by testing an unrelated attach failure on
the same file. Not something the chart-coordinate slice should or does fix — a
`compile_static` attach/finish recovery-granularity question of its own.

### In the `peg` grammar, a semantic check AFTER a token moves the failure past that token

`peg` reports the furthest position that a rule reached. A rule that consumes a
token and then refuses it (`o:unit_op() {? if ok {…} else {Err(…)} }`) puts the
failure on the NEXT token, so an error detector that reads `toks[e.location]`
does not see the token at fault. Put the check in a zero-width rule BEFORE the
token (`parser.rs`, `when(ok)`, used by `group_unit`). `(1, 2)◌` was the case: its
error lost the angle-unit message and pointed one column to the right.

### Adding a field to a Rust struct variant breaks every positional destructure

E.g. adding `Stmt::Let.ann` broke ~15 positional destructures across 5 Rust files
plus 3 Python oracle tuple-readers (`t[2]` → `t[-1]`). Struct-variant fields are
positional at every match site; budget for the fan-out or use named-field
patterns.

### Located parse errors: the peg failure `location` is a TOKEN index, not a byte offset

The Rust parser now emits an `E-PARSE` located diagnostic (code + message +
byte span) for editor squiggles / incremental reparse. Key mechanism: the peg
grammar runs over a `[Tok]` slice, so its failure `location` is a **token
index**. `from_peg` resolves it to a byte span via the lexer's parallel
`spans` slice (in scope only inside `parse()`), falling back to a zero-width
point at the last token's end for EOF. Message humanization wraps leaf
terminals in `quiet!{…}` / `expected!("…")` — these touch ONLY the expected-set,
never accept/reject or the AST, so no goldens change.

### `E-DELIM` is a dead branch; parse rejects only ever emit `E-PARSE`

The reference's only *reachable* reject code is `E-PARSE`. `E-DELIM` is dead (no
lexer/parser message contains "delimiter" — only comments do), and
`E-FINISH-NOWITH` / `E-RELIEF-NODEPTH` are caught at CHECK time (the parser is
permissive → `parsed:true`), not on the reject path.

---

### A bare top-level expression is a frozen-grammar REJECT — the Python reference parser is a pre-freeze outlier; do NOT "fix" Rust toward it

The **frozen grammar** (`grammar_freeze/grammar_peg.py`'s `p_toplevel`) accepts
only five top-level forms — `import`, `fn`, `let`, a `shape_def`, and a value def
`NAME = expr`. A **naked top-level expression** (`cube(1)`, `foo`, `1 + 2`) matches
none of them, so it is a parse **REJECT** → a located `E-PARSE`. The Rust parser
(`parser.rs` `toplevel` rule) implements exactly this contract.

The **pre-freeze Python reference parser** (`aitna/parser.py` `parse_toplevel`,
~line 132) still has a fallback that wraps a bare top-level expression as an
`ExprStmt` and lets `run` infer it (so `check_bare` + `infer(st.expr)`, checker.py
~667, fire). This is the OUTLIER: the freeze deliberately dropped the bare-expr
toplevel. So `cube(1)` alone is *accepted* by the reference but *rejected* by the
frozen grammar and Rust — a real verdict split, but the frozen side is the contract.

Landmine: an audit of `run`'s dispatch will show `check_bare` + top-level `infer`
as "un-ported." **Do not port them, and do not add a bare-expr production to the
Rust/PEG toplevel to chase the reference** — that would re-introduce the pre-freeze
permissiveness the freeze exists to remove. (`check_bare`'s only real action, the
`bare=` E-BIND, is a *shape-body* parser construct, `parser.py` ~210, never
produced at top level anyway.) Pinned by the oracle NEGATIVE `bare top-level expr`
(`grammar_freeze/oracle.py`).

---

### fn REFERENCED AS A VALUE carries its annotated return sort (`ann_type(ret)`), not `Any` — at three bind sites

A `fn` used by NAME without calling it (`let s: Path = mk`, where `fn mk(): Solid
= …`) types as its declared return sort, so a mismatched receiving annotation is
`E-SORT`. The reference does this by binding the fn name to `ann_type(st.ret)` — an
OPTIMISTIC full capability row (`Solid → Solid{Field,Faces,Edges}`, etc.; checker.py
`ann_type`, ~716) so an annotated value never trips a *false* capability error. A
`ret`-less fn (or a non-geometry/non-numeric ret like `Material`) stays `Any`.

In the Rust port this binding happens at **three** sites that must stay in sync —
miss one and a fn-as-value silently loses its sort: the top-level `run` pre-bind
(`sem.rs`), the shape-body `prebind_member`, AND the shape-body `walk_member` fn arm
(which RE-binds the fn after prebind — `check_fn` itself never rebinds the name, so
whatever `walk_member` binds is what a later `let` sees). All three now call the
ported `ann_type`. This is corpus-invisible (real assets always *call* fns), so it
has no gate coverage beyond the dedicated `sem_cases/fn_value_ret_sort_*` fixtures —
if you touch fn binding, keep those green.

---

### A numeric kind has TWO spellings, resolved by TWO INDEPENDENT tables that don't agree with each other

`distance`/`angle`/`ratio`/`scale`/`length`/`count`/`index` name the same seven
numeric kinds everywhere in the language, but which SPELLING resolves depends on
which of at least three unrelated lookup mechanisms reads it, and they disagree:

- **`param x: distance` / `dof … kind: distance`** — lowercase is the ONLY
  spelling (`PARAM_KIND_SORT`, checker.py ~271); the parser's own lexer forces
  it (`kind = "SORT" if word[0].isupper() else "IDENT"`, lexer.py:100), so
  `param x: Distance` is a SYNTAX error, not merely inert.
- **`let x: Distance` / `fn f(x: Distance)`** — resolves via `ANN_SORT`
  (checker.py ~261), keyed CAPITALIZED. Since 2026-07-29 both accept either
  spelling for a NUMERIC kind (`ANN_SORT` first, then `PARAM_KIND_SORT`
  filtered to numeric). Value-sort resolution (Solid/Surface/Path/…) stays
  exclusively capitalized — `ANN_SORT` has no lowercase counterpart there.
- **`units.py::dof_expr_kind`** (the slide/travel DOF-units decider,
  `units.py:40`) reads a `let`'s annotation directly against its OWN lowercase
  table (`m.ann in ("ratio", "distance", "length", "angle")`) — the OPPOSITE
  casing convention from `ANN_SORT`, and a THIRD independent lookup table.

The spec documents BOTH spellings for `let`/`fn` inconsistently in different
sections (compare `aitna_cheatsheet.md:974` `fn cap(r: Distance): Surface` vs
`:1169` `fn bolt(head_r: distance, …): Solid` — the SAME file), and the
"Capital = sort · lowercase = keyword" convention it states once
(`aitna_cheatsheet.md:1156`) doesn't by itself resolve which one a numeric kind
in `let`/`fn` position should use. Measured: the corpus overwhelmingly uses
lowercase for `let` (784 of 862 numeric-kind-annotated `let` lines) — matching
`param`'s spelling, not `ANN_SORT`'s. See `agent-plans/2026-07-29-numeric-sorts.md` for the full
survey (consuming sites, minting rules, unchecked slots) and DECISIONS.md
"Numeric-sort enforcement…" (2026-07-29) for what was ratified. The BINDING
casing gap is closed for `let` and `fn` (above); `units.py::dof_expr_kind`'s
OWN separate lowercase table (third bullet above) is UNCHANGED — it still
doesn't share a lookup function with `PARAM_KIND_SORT`/`ANN_SORT`, just agrees
on the strings it recognizes. Whether all three should ever structurally
unify remains an open question — `agent-plans/2026-07-29-numeric-sorts.md` Part 4.

### `peg`'s failure-aggregation is fixed-label, not per-alternative — a landmine for any parser.rs message you want to make dynamic

Every `expected!("…")`/`quiet!{…} / expected!("…")` terminal rule in
`parser.rs`'s `peg::parser!` block reports the SAME fixed `&'static str` label
regardless of which specific alternative was tried — `kw("union")`,
`kw("of")`, and `kw("part")` all report `"a keyword"`; `op(Op::Star)` and
`gop(Op::LParen)` both report `"an operator or delimiter"`. `peg` then unions
whichever LABELS were tried (not which literal strings) at the furthest
failure position into `ParseError::expected` (a `BTreeSet<&'static str>`,
`peg-runtime`'s `error.rs`). Two consequences that will bite again:

1. **You can reverse-engineer "where in the grammar we are" from the
   aggregated label SET**, not from any specific token — e.g. the
   application-boundary decision point (a complete operand, nothing above it
   in the ladder can consume the next token) always fails with EXACTLY
   `{"a keyword", "an operator or delimiter"}` and nothing else, because
   every alternative tried there is a `kw()`/`op()` call. This is how
   `parser.rs::juxtaposed_token`/`applied_value_bracket_token` detect their
   trigger post-hoc without a dedicated grammar rule — but the signature is
   only as unique as the SET of rule-kinds tried at that position; verify by
   building and probing (`aitna check --json`), don't assume from reading the
   grammar, since a refactor that adds a new `kw()`/`op()` alternative
   anywhere reachable at the same failure position changes nothing (still the
   same 2 labels), but a NEW terminal KIND (a fresh `expected!("...")` string)
   at that exact position would silently widen the set and break the match.
2. **A `peg::error::ParseError`'s custom message via `{? Err("...") }` is
   ALWAYS a `&'static str`** (`peg-runtime` requires it — no `String`, no
   per-token dynamic text). There is no `&{ rust_bool_expr }` semantic
   predicate either (`primary()` in `peg-macros`'s own meta-grammar has no
   bare-action alternative to wrap in a lookahead `&`/`!`). So a message that
   needs to embed the OFFENDING TOKEN's actual text (matching the reference's
   `disp!r`-style messages) cannot be produced from inside the grammar at
   all — it has to be assembled post-hoc in Rust code, either from the
   `ParseError`'s `location` token index (works when the grammar itself
   fails) or, if the grammar WRONGLY accepts the input in the first place
   (see next entry), from a post-parse AST walk.

### A grouped atom's span doesn't include its own parens — `head.span.end` is NOT where a glued `(`/`[` after it begins

`parser.rs::paren()`'s single-item case (`(expr)`, no comma) returns `first`
— the INNER expr — completely UNCHANGED, keeping ITS OWN span (just the text
`expr` covers), not a new span stretched to include the enclosing `(`/`)`
bytes. This is deliberate (grouping is semantically transparent: `(f)(x)` and
`f(x)` build the identical `Call` node, only reachable because `(f)`'s
returned `Expr` really is `ExprKind::Name("f")` with `f`'s own span). But it
means: given a `Call{head, ..}` whose `head` came from a parenthesised
expression, `head.span.end` sits BEFORE the closing `)` character(s), not
after — there can be one or more bytes of `)` (and even whitespace, from
formatting inside the group) between `head.span.end` and wherever the ACTUAL
next token begins. Found while landing `find_applied_value` (the post-parse
"value can't take an argument list" check, 2026-07-31): the first attempt
computed the disallowed glued bracket's position as `head.span.end`, which
pointed at the CLOSING `)` of `(0.5/2)`, not at the following `(` of
`(1,2,3)` — one byte short, and worse for multiply-nested groups. Fixed by
scanning forward from `head.span.end` in the SOURCE TEXT for the first literal
`(`/`[` byte (safe: nothing but stripped-group `)`s and whitespace can
legally occupy that gap, or `head` would have consumed it instead). If you
ever need a grouped node's "true" outer span, you have to track it yourself —
`paren()` will not hand it to you.

---

## Checker & Semantics

### DECLARED-WINS is ONE rule, not a per-head guard — resolve user `fn`s before every builtin head

`GRAMMAR_SPEC` §3.6: "a user binding shadows any unreserved word within its scope
(declared-wins…)". The **evaluator** implements this structurally — `call()` tries
`_maybe_fn(h)` *before* math, easing, and the `_call_<head>` primitives, so a user
`fn` beats every builtin. The **checker** did not: `_inf_Call` ran its per-head
dispatch first and only reached the symbol table at the bottom, with a single ad-hoc
`self.lookup(h) is None` guard on `cap`/`caps` (added because `cap` is a common
name). Every other head resolved to the builtin.

That is a front-end DISAGREEMENT ABOUT MEANING, and it fails loudly at the worst
moment. `fn segment(outer_radius, length)` beside `anchor rail = segment (a) (b)`:
the checker typed the anchor as the builtin's Path and said **VALID**, while the
evaluator called the author's fn with two point tuples and died in `_call_annulus`
with a raw `TypeError: float() argument must be…` — no diagnostic, just a
traceback. Fixed by hoisting the rule to the top of `_inf_Call` (and the same in
`sem.rs::infer_call`, where the `cap`-only guard was mirrored).

**Type dispatch was only the first site.** Nine more rules key off a head name
without consulting the symbol table — `check_instances` / `_part_subshape_refs`
(`_STAMP_HEADS`), `_first_geom_use` and the `_subject_*` port scans
(`_GEOM_PRIM_HEADS`) — and they were wrong in the same way, but harder: `fn cube(a)
= cyl 0.1 0.1 |> move (0,0,a)` with `animate lift` raised **`E-ANIM`, a HARD error,
on a valid program** ("it feeds geometry (`cube`)" — `cube` being the author's fn,
which only moves). Now all of them route through one predicate per language:
`_head_shadowed` / `_is_stamp_head` / `_is_geom_prim_head` in `checker.py`, and
`head_shadowed` / `is_stamp_head` / `is_geom_prim_head` (+ the free
`head_shadowed_in` for the body-only scans) in `sem.rs`. Each predicate consults the
scope first and falls back to an AST scan of the shape body, so it does not depend on
whether that shape's scope happens to be pushed.

The lesson generalises: when a resolution rule is stated in the spec, each front end
needs exactly ONE definition of it that every rule consults — the two ports can't
share code, so parity is a test obligation, not a structural one. A per-head
exception list looks cheap and silently means the rule holds only for whichever
names someone hit first (here: `cap`, and nothing else, for years).
`W-SHADOW-HEAD` was also never firing for `segment`/`annulus` — `_OPERATOR_HEADS`
covers the profile constructors (`disc`, `arc`, `polyline`, `catmull`) and missed
the anchor ones beside them. Still missing on purpose: `frame`, `axis`, `point` —
`part frame = …` exists in shipped `assets/lib/double_clevis.aitna`, and `frame` is
also the lowercase keyword against the `Frame` sort, so adding it is a separate call.

### `res.errors` DROPS warnings — use `res.diagnostics` for any lint scan

`res.errors` filters to `severity=="error"`. Warnings carry severity `"lint"`, so
any W-/I-/N-/S- scan that reads `res.errors` silently sees nothing. Use
`res.diagnostics`.

### The I-row conformance blind spot — grepping the oracle MISSES advisory rows

`gen_sem.py` freezes only W-/`SEM_CODES` rows into `W_EXPECT`/`SEM_EXPECT`, so
I-/N- rows never appear there. Grepping the oracle for "is this code exercised by
the corpus?" therefore MISSES them and can conclude an advisory lint is
corpus-absent when it fires hundreds of times. To find an I-row's true footprint,
RUN the reference over `aitna/**/*.aitna` (`gen_sem.check_text`); if present
(I-MOUNT was 260 fires over 10 assets), freeze a per-slug COUNT oracle, not a bare
cleanliness guard. This bit repeatedly.

### Clause representation mismatch: Python folds clauses INTO the Call; Rust wraps them OUTSIDE

The Python model folds a call's trailing clauses + `of {…}` blocks into the Call
itself (`Call.clause_expr` / `.blocks` / `.head`), and a Call HEAD is a **string**
(never a referenced name). The Rust AST instead keeps clauses as OUTER
`Expr::Clause` wrappers over the base Call. The navigators
`peel_clauses`/`base_call`/`clause_arg`/`of_blocks` recover the reference view —
a recurring trap across the relation / animate / instance ports.

### The flattened Rust `tests/corpus` twin CANNOT resolve imports — use a real-dir tree

`rust/aitna-core/tests/corpus/` stores every corpus file FLATTENED with `__`
separators (`assets__lib__u_joint.aitna`, `eval__programs__lib__radar.aitna`) — no
`lib/` subdirectories. So `import "lib/sensor"` **cannot resolve there**: the path
`lib/sensor` has no counterpart in the flat layout. Every existing corpus gate
sidesteps this by running `sem::check` (static, `base_dir = None`), where imports
degrade to `Any` and are never resolved — so NO corpus gate exercises the real
import graph cross-language (that is the gap `import_equiv` fills). Anything that
must actually RESOLVE imports (like the import differential) needs a REAL directory
tree: either the original `aitna/**` (pre-freeze, for the reference) or a
materialized post-freeze twin with subdirs preserved (what `import_equiv.py`
builds on the fly). Do not point an import-resolving check at the flat twin.

### Parse-time desugars are corpus-invisible — only authored probes or the fuzzer catch a missing one

Every corpus twin is stored PRE-desugared (spin→hinge+implicit-animate,
travel DOF-default, etc.). So a Rust port that OMITS a desugar shows ZERO oracle
drift over the corpus while being live-wrong. Two such bugs were found only via
authored probes / the differential fuzzer. Never trust "corpus clean" alone for a
desugar path.

### The "canon hides divergence" trap in parser-equivalence testing

The old `structural_equiv` oracle compared the PEG and RD parsers *through*
`canon_ast`, whose normalization set had been tuned rule-by-rule to erase exactly
the fields the parsers disagreed on. Every erased field is READ by a real
consumer, so "structural_equiv green" did NOT imply the parsers emit the same
tree — the canon spoke every dialect. The fix (`grammar_freeze/same_source_equiv.py`)
feeds one source to all three parsers, encodes each into ONE lossless schema
(union of all fields; a parser lacking a field fills `None` so the ABSENCE
surfaces), and only keeps normalizations that are audit-justified "no consumer
distinguishes this." Also note: `structural_equiv` is EXPRESSION-ONLY, so
statement-level fields (`ReliefStmt.kind`, `AttachStmt.flip`) are never compared
there — `same_source_equiv` is whole-statement and is the one that catches them.

### `ref_call_head` is Call-only — a bare `Name` head (`faces from X`) reads as None

`sem::ref_call_head` returns the head word of a `Call`/`Clause`, but its base case
is `ExprKind::Call { head: Name(h) }` — a **bare `Name`** expr returns `None`. In the
Rust AST a headword with NO parens and only a trailing clause parses as
`Clause { word, head: Name("faces"), arg }` — the head is a `Name`, not a `Call`. So
`ref_call_head("faces from X")` is `None`, and any head-keyed check (e.g. the
`faces from` provenance exemption in `_check_mount`) silently misfires. Use
`peeled_head` (which returns `Some(n)` for a `Name` and unwraps `Clause`/`Call`
otherwise) when the head may be paren-less. Bit the mount-host E-SORT port (§ below).

### The mount-host E-SORT (`_check_mount`) was wholly unported to `sem::check`

`grid`/`ring`/`radial`/`linear`/`map`/`scatter … on <host>` requires the host to
chart to a Surface; a non-Surface host is E-SORT (`_check_mount`, checker.py 442).
The Rust common-subset checker never ported this gate — a `grid … on cube(…)` (no
`let`, no annotation) was silent while the reference flagged it. It surfaced only
via `sweep_tube_probe`'s doubled E-SORT (an annotated-let mismatch THEN a downstream
`on tube` mount), which mis-led the earlier diagnosis toward an "annotation cascade"
bug — but `walk_member` already binds the actual inferred RHS sort, same as the
reference. The real fix was porting the missing check (`Sem::check_mount_host`),
gated on EXACTLY the reference's head set {scatter, radial, grid, linear, map, ring}
— `place`/`chain`/`connect` deliberately do NOT gate. Lesson: a "cascade only emits
half" symptom can be an entirely absent downstream rule, not a truncated one — check
the simplest isolated case (`grid on cube`) before theorizing about interactions.

### New E-codes must be registered in `checker.HARD` or they are silently suppressible

A hard error code that isn't in `checker.HARD` is treated as a suppressible lint
(an `-- aitna-ignore` can turn it off, and it may not block validity). Register
every new `E-*` there when you add it.

### Binding-shadow lints run at EVERY binding site and stop at the import boundary

`_flag_binding_shadows(name, node, kind)` (W-NAME-CONST / W-SHADOW-HEAD /
W-RESULT-NAME / I-LABEL-NAME) runs recursively at top-level statements (including
the IMPORT ALIAS), fn & closure PARAMS, and block-local let/fn (recursion rides
`_inf_Block`/`_inf_Closure`). It is gated on `self.library` so it **does not warn
on imported code you didn't write**.

**This sentence was FALSE until 2026-08-17** (AUTHORING_ISSUES AF-30): no
file-scope binder ran the battery — `run` called the hard `_reserved_bind` alone
and the import alias called nothing — so `let cube = 0.2` was silent at file
scope while the same name warned inside a shape body. The port reproduced the
drift and pinned it in a test called `toplevel_binding_is_exempt_from_shadow`,
whose own comment gave the reason as "matching the reference". Both kernels now
route every file-scope binder through the one helper. The lesson generalizes: a
stated invariant with no probe behind it is a claim, not a law — this one was
written in two documents and held in neither. Maintenance coupling: a new operator/combinator/selector
head must ALSO be added to `_OPERATOR_HEADS`, or W-SHADOW-HEAD won't recognize it.

### Imported-port sort resolution: use `module_defs`, not `self.modules`

`anchor_type` must resolve declared PORT SORTS through instance reads (it was a
name-heuristic once — which is exactly how a divergence hid). Imported ports
resolve via `module_defs`, NOT `self.modules` (the type map). Wrong map = wrong
sort = a silently-misrouted mate.

### An arg-arity silent-truncation bug hides in TWO places, not one — and in the test suite, not just the corpus

Fixing the bare-`grid` 3-tuple `gap:` drop (TODO, `_frames_grid` slicing `[:2]`)
surfaced two more instances of the exact same failure mode nearby, worth naming
so decision 2 (the general arg-shape sweep) knows where to look first:

1. **The CHARTED mode has the identical defect, untouched by this fix.**
   `grid … on S gap:(gx, gy, gz)` (a mounted/charted grid) reaches
   `_chart_layout`'s `self._split2(spec)` (`evaluator.py`), which reads
   `g[0], g[1]` and silently ignores a third component — same silent-truncation
   shape as the bare-mode bug, same head, different code path (`_chart_layout`
   vs `_frames_for`/`_frames_grid`), and NOT gated by this fix (verified: a
   `grid … on <flat face> gap:(0.5, 0.5, 0.9)` still builds with no error).
   Deliberately out of scope for the bare-grid slice — narrower fix, not a
   half-fix — but it means "fix `grid`'s `gap:` arity" is not actually done
   until this sibling site is too.

2. **The bug had already reached the repo's OWN test fixtures, not just
   hypothetical author code.** `aitna/run_tests.py`'s
   `POS["uniform_group_distributes"]` used a bare `grid rows:3 cols:3
   gap:(1,1,0)` (incidental — the test is about Uniform-group distribution, not
   gap shape) and `aitna/fuzz.py`'s `gen_degenerate_instancing` emitted `grid …
   gap:(0,0,0)` for its W-ZFIGHT adversarial probe. Both are 3-tuple grid gaps
   that were silently accepted and truncated before this fix, and both had to
   be rewritten to 2-tuples once the refusal landed. Neither is a `*.aitna`
   corpus asset, so the original "not one corpus asset passes a 3-tuple gap"
   claim (TODO) still holds narrowly — but it means a corpus grep alone
   under-counts an arg-shape hole's actual reach; the Python test/fuzz sources
   need the same grep.

The surveyed cells are fixed (2026-07-28; TODO's decision-2 status block has
the list and the two escalated cells). Three findings from the sweep stay live:

**A `Range` and a flat 2-tuple are the SAME runtime value — the language has no
way to tell them apart once evaluated.** `_ev_Range` (`evaluator.py:353`) is
`return (self.eval(n.lo), self.eval(n.hi))` — a plain Python tuple, byte-identical
to what a literal `(lo, hi)` `VecLit` evaluates to. The CHECKER can still tell them
apart (`A.Range` vs `A.VecLit` are distinct AST node types), but any RUNTIME
backstop for a computed/`let`-bound value cannot — `let g: Vec2 = (0.1, 0.9)` and
`let g = 0.1..0.9` are indistinguishable once bound. This turned out to be the
right foundation to build on, not a bug to fix: `linear`'s charted spacing now
treats ANY flat 2-tuple as "the range" uniformly (matching `_axis_positions`'s
existing range-fill contract), which is simultaneously the correct interpretation
for an author who wrote a genuine range AND the correct interpretation for an
author who mistakenly thought a 2-vector meant something else (there is no
"something else" a flat 2-tuple could mean for a single-axis pitch). Keep this in
mind for any FUTURE arg that wants to distinguish "a fixed-arity vector" from "a
range" at runtime — it structurally cannot, today.

**The conclusion above was wrong, and AF-499 reverses it (2026-12-31).** There WAS something else that a
flat pair could mean: `gap: (1, 0)` is the step along u and the step along v, as in a `grid`. All seven rows
in the repo with a pair meant that, and each one was built as the band from 1 to 0, with no message. The
fact holds, and the place to decide is the checker, where the sort is `Vec` or `Range`.

**`_chart_layout`'s linear branch reused the 2-AXIS `_split2` helper for a
1-AXIS combinator, and that mismatch — not just missing arity checking — was the
real bug.** `_split2(o)[0]` (evaluator.py, pre-fix) was written as if `linear`'s
spacing arg were the SAME "(u_component, v_component)" shape grid's is, then
took index 0 to "extract the u part". For a genuine flat range `(lo, hi)` this
silently discarded `hi` (decision 2's headline finding); but the SAME code
coincidentally made `grid`-style nested-range spelling `spread:(0..1, v..v)`
*look* like it worked for `linear` too — three real corpus files
(`vent_collar_v3.aitna` ×2, `inner_track_ring.aitna`) adopted exactly that
spelling to try to pin `linear`'s row at a specific `v`, and it silently
discarded the whole `v_spec`, landing every row at the default `v=0.5` instead.
Two of those three rows differ from their own file's comments as a result
(`vent_collar_v3`'s bolt/fin rings) — a live, shipped, silent bug that the
arg-shape sweep surfaced as a side effect of fixing the arity hole, not
something anyone had noticed by inspection. Fixed at the source (rewritten to
`at:(u, v)`, the documented off-centre-anchor mechanism) in the same slice; see
TODO decision 2.

**`inset`'s evaluator (geometry build) is unported to Rust entirely** — `eval.rs`
has `"panel"` and `"fracture"` pipe-op arms but no `"inset"` arm at all. The
checker (`sem.rs`) DOES validate `inset`'s named-arg set and now its `size:`
shape, but a Rust-compiled program using `|> inset …` has no way to reach
build-time yet. Pre-existing, unrelated to this slice; noted here because the
decision-2 Rust port for `inset` is checker-only as a direct consequence (no
runtime backstop site exists to port to).

### `ann_type`'s "optimistic full row" is optimistic for ENABLING checks, but backwards for `Closed` — and Rust sidesteps it a different way

Fixing TODO's `map (faces s)`/`map (edges s)` closure-element bug (checker.py
`_inf_Closure` bound an annotated param, e.g. `f: Surface`, straight from
`ann_type` — see the `fn REFERENCED AS A VALUE` entry above for `ann_type`'s
other bind site) surfaced why "optimistic" is the wrong word for half of
`ann_type`'s row:

- For a capability an operation *needs present* (`Faces` for `faces`, `Edges` for
  `edges`, …), handing out the full row is genuinely optimistic — an annotated
  value can't false-positive a "missing capability" error it doesn't actually
  have information about.
- For `Closed`, the polarity is inverted: nothing REQUIRES `Closed`'s presence
  the way `faces` requires `Faces` (`fill` is the one exception — see below).
  Every consumer that reads `Closed` (`_check_mount`, `_inf_charted_embed`)
  treats its *presence* as the refusal. So minting `Closed` "optimistically" on
  every `: Surface` annotation is pessimistic in practice — the opposite of the
  row's stated intent — and the one real bug this produced (the map/faces
  closure) is exactly a false refusal, not a missed one.

**The fix does not touch `ann_type` itself** — `Closed` is still correct there
for the general case (an arbitrary `: Surface`-annotated value genuinely might
be closed; the checker has no way to know without an actual source, and erring
toward "assume closed, may over-refuse a mark" is defensible as the DEFAULT).
The fix is narrower: `checker.py` gained `_map_faces_edges_elem`, which
overrides *only* a `map` closure's param-0 type, and *only* when the source is
statically a bare `faces X`/`edges X` call (one let-hop, same convention as
`_check_mount`) — a case where the checker has better information than the
generic annotation gives it, so it uses that instead. Widening the drop to
`ann_type` itself was considered and rejected: it would leak past this fix's
scope to every `: Surface`/`: Path` annotation in the language (any `fn` param,
any OTHER combinator's closure), a real blast-radius the TODO explicitly fenced
against.

**The one place `Closed`'s presence is genuinely required, not just gated
against, is `fill` of a Path** (`fill of a Path needs Closed+Planar`,
checker.py ~5432) — and this is where the same optimistic-row bug bit in the
OTHER direction, silently: before this fix, `map (edges s) of { e: Path -> fill
e }` — `fill`ing a single, genuinely-open edge segment — validated with ZERO
diagnostics, because `e: Path`'s `ann_type` row optimistically included
`Closed` (and `Planar`). After the fix (edge elements no longer inherit
`Closed`), the same program correctly E-CAPs. No corpus asset or repo test used
this construct (confirmed by grep before touching anything), so nothing's
verdict changed in practice — but it is a second, independent instance of the
same root cause, found by asking "where else does this row's `Closed` matter?"
rather than by a report.

**Rust's `sem.rs` never had either bug, but not because someone fixed it — its
`infer_closure` (the `Expr::Closure` handler) has always bound every closure
param to bare `Any`, full stop, ignoring the parameter's sort annotation
entirely.** `Any` fails neither the "needs Closed" (`fill`) nor the "refuses if
Closed" (`_check_mount`/`_inf_charted_embed` equivalents) gate, so both
directions of this bug are structurally absent on the Rust side — confirmed by
running the pre-fix binary against both repros directly (`aitna check --json`):
identical diagnostics to the now-fixed Python reference on both the valid-mark
and still-refused-closed-shell cases, with zero Rust changes. This means, before
the Python fix landed, `diag_surface` had a LIVE (if corpus-unreached)
divergence on this exact construct — Python E-CAP, Rust clean — that the
Python-only fix closes by making Python agree with Rust's (accidentally)
correct answer, not the usual direction. It also means Rust's closure-param
typing is a strictly coarser divergence from the Python reference than this one
bug — annotation-driven arg-sort mismatches inside a combinator closure body
that Python's `ann_type` would catch are invisible to Rust today — pre-existing,
unrelated to this fix, and out of scope here; worth a TODO of its own if an
annotation-mistyped closure param is ever found live.

---

## Geometry & Realize

### A curve piece must reproduce its constructor's ARITHMETIC, not just its curve — which is why `elbow`'s fillet stays quadratic

Found building the curve pieces of phase D2 (2026-08-01). `Path.pieces` is the
exact curve and `Path.pts` is a sample of it, and the phase pins the two BIT-equal
at today's constants. Two rewrites that are exact in ℝ behave differently in
floats, and the difference decided the kind set:

- **Folding a power-of-two factor into a coefficient is bit-exact.**
  `catmull_rom` evaluates `0.5 * ((2·p1) + B·t + C·t² + D·t³)`; the `Cubic` piece
  stores `c0 = 0.5·(2·p1)`, `c1 = 0.5·B`, … and evaluates `c0 + c1·t + c2·t² +
  c3·t³`. Scaling by 2^k is exact and commutes with rounding, so every partial
  sum matches. The sum ORDER still has to match term for term — that part is
  ordinary float discipline (`pathmath.rs::catmull_rom`'s own contract).
- **Degree elevation is NOT.** A quadratic Bézier elevates to a cubic exactly in
  ℝ, but the elevated controls `(p0+2p1)/3` are not representable, so the cubic
  evaluation differs from the Bernstein form in the last ULP. `elbow`'s fillet
  therefore keeps a `QuadBez` kind of its own rather than collapsing into
  `Cubic`. One extra kind is cheaper than a rounding-sized hole in the invariant.

The same reasoning fixes two sampler conventions that look arbitrary and are not.
`Line`/`QuadBez`/`Cubic` PIN their endpoints (a piece ends ON the point it
interpolates, not on its polynomial's rounding at t = 1) — without the pin, a
`catmull` knot lands an ULP away from the control point the constructor emits.
An `Arc` does NOT pin: its endpoint is `θ = a0 + (a1 − a0)·n/n`, which is what
the constructor computes and is not always `a1`. So a sector's closing line
stores the IDEAL rim point at `a1`, and the concatenation rule (a following piece
drops its first sample) is what keeps the two consistent.

### `box` takes two CORNER vectors — `box a b c` is a silent degenerate empty

`box (xmin,ymin,zmin) (xmax,ymax,zmax)` — two corner points, not three scalar
dimensions. `box a b c` parses as `min=a, max=b` (the third arg is dropped),
giving a degenerate zero-volume solid that realizes to an empty part.
**For a sized box use `cube((x, y, z))`.** This once produced a false "boxes render
empty on SwiftShader" finding — there is no such bug, it was this misuse. Now
caught at the type level (`_check_prim_arg_sorts` / `_PRIM_ARG_SORT`:
scalar-in-corner or vec-in-radius is E-SORT).

### `_hash01`/`hash01` disagree on a non-finite seed: Python raises, Rust saturates

Found while proving the value-first `_clamp01`/`clamp01` scatter-coordinate NaN
guard is (today) unreachable, 2026-07-31: `_hash01` (`aitna/vocab.py`) does
`int(round(float(a) * 1000.0))`, and CPython's `round()`/`int()` RAISE on
NaN/inf (`ValueError`/`OverflowError`) — so a non-finite scatter `seed:`/`count:`/
`density:` never reaches a downstream clamp, it aborts inside the hash with an
unrelated, uglier message first. `vocab::hash01` (`rust/aitna-core/src/vocab.rs`)
does the "same" thing as `(a * 1000.0).round_ties_even() as i64 as u32` — but
Rust's `as` float→int cast never panics, it SATURATES (NaN → 0, +inf → i64::MAX,
etc., per Rust's defined `as`-cast semantics) — so the Rust side silently
computes a wrong-but-finite hash instead of erroring at all. Net effect: today, a
NaN/inf seed makes Python raise `"ValueError: cannot convert float NaN to
integer"` while Rust silently builds a (deterministic, just not meaningful)
scatter pattern — a real, pre-existing Python/Rust divergence for EVERY
`hash()`/`rand()`-adjacent float→int conversion in the language, not just chart
coordinates. Out of scope for the chart-coordinate fix (DECISIONS.md
2026-07-31) that found it; an `agent-plans/2026-07-29-numeric-sorts.md`-adjacent question if it ever
needs closing — fixing it means auditing every Rust `as f64->int` cast the port
uses for a count/index, not just this one site.

### Primitive conventions that bit twice: centring and generating axis

- `cyl`/`cone`/`prism` are CENTRED on origin (±h/2 via `create_cone` depth) — to
  place by base, use `centre = base_z + h/2`. `box` takes explicit corners.
- Their generating axis is **+Z**. Use `roty` to lay one along +X. `rotz` does
  NOT lay a cylinder down — it spins it about its own axis (a silent geometry
  bug). `@axis` faithfully returns +Z regardless.
- Cone signature is `cone r_base height [r_top]` (r_top optional & TRAILING,
  default 0 = pointed). The old `cone r_base r_top height` had an optional MIDDLE
  positional that shifted `height` between slots.

### World transform must be BAKED INTO VERTS so exact booleans compose

`realize.py` bakes each part's world transform into its vertices before boolean
modifiers run, so EXACT-solver booleans compose correctly. A transform left on
the object (not the verts) desyncs the boolean.

### The stale-matrix landmine: run analyses AFTER `view_layer.update()`, not straight after `build()`

`geo_review` / `connected_pieces` / `seat_advisories` read `matrix_world`.
Without a `bpy.context.view_layer.update()` those are STALE (identity = the
authored, UNDEFORMED positions). Symptom: travel followers analyzed as piled at
the origin, spurious W-ZFIGHT/W-OVERLAP, wrong piece counts. FIX: one
`view_layer.update()` at the END of `render.build()` so every caller (still/anim,
ide_worker, fuzz_build) gets the posed world. NOTE: renders were ALWAYS correctly
posed (rendering forces a depsgraph eval) — an earlier "still renders the
rest pose" report was a DIAGNOSTIC ARTIFACT of a diag reading the same stale
identity matrices, not a renderer defect. Regression: `test_rest_pose_analysis`.

### `∪`-chain `|> move` binds the LAST OPERAND only — parenthesize

`a ∪ b ∪ c |> move (…)` moves only `c`. Parenthesize the union to move the whole
thing. (Caught by W-CLASH.)

### Blender exact-boolean HANG on over-manifold (axis-straddling revolve) operands

A `revolve θ` of an axis-STRADDLING profile (annulus/sector centred on the
revolve axis) silently realizes an over-manifold self-intersecting solid (a
tau-revolved annulus gives every edge >2 link faces). A later EXACT boolean
against that soup can hang Blender 10+ minutes with heavy allocation, swap-storming
an 11 GB box. The degenerate detector (non-finite / collapsed axes) does NOT catch
over-manifold topology — it reports these "ok". Guards shipped: the evaluator folds
the true soup class (centred disc/annulus → themselves, centred sector → grown
swept sector) with a far-side-vertex discriminator so real off-axis band sweeps
keep their Revolve; `fuzz_build` classifies edges-with->2-faces as DEGENERATE; and
random fuzz never lands the exact-coincident configs (measure-zero under random
floats), so manufactured adversarial generators (`gen_boolean_coplanar`,
`gen_revolve_straddle`) lock the fixes. **Operational rule:** always run Blender
fuzz sweeps via the isolating driver `fuzz_drive` (one Blender per seed, wall-clock
killpg + `systemd-run … MemoryMax=3G MemorySwapMax=0` so it OOM-kills instead of
swap-storming), not in-process — a stuck C call can't be interrupted from Python.

### Charted markings / relief: exactness-by-construction beats post-hoc welding

- **ε-sink transversality law:** a relief base must sink `2×sagitta + ε` past the
  host's CHORDAL facets (realize meshes are chords; the analytic lift is not on
  them), and an engrave cutter protrudes the same. No tangent boolean contact.
- The REGION law realizes arbitrary mark overlap as an additive signed-depth
  height field through the EXACT 2-D arrangement of footprint outlines
  (order-independent). `_y_at` returns endpoint floats EXACTLY — corner welds
  caused 1e-7 off-line hangers/hangs.
- A boundary-corner fan DROPS collinear insertions → use an unconditional
  **centroid** fan.
- The lateral ε-shift of a CONCAVE cutter self-intersects (the exact solver then
  subtracts everything) → removed; coincident mixed walls are fine.
- Coincidence detection needs a positive-LENGTH collinear RUN (≥2 samples), not a
  single `side==0` — a lone transversal crossing puts a point on both outlines by
  definition and must fall through to `straddle`.
- **Charts read the ORIGINAL analytic host** (pre-relief, from `env.cache`) so
  multi-mark order is irrelevant; **seats RIDE the relief** (sampled after the
  relief pass, offset onto the relieved surface). Single-source epsilon
  `geo.COINCIDENCE_EPS_FRAC` feeds the relief sink floor.

### Charts are HOST-LOCAL — never pre-rotate a charted host

Chart a moved/rotated host in its LOCAL frame off the base centroid, then apply
`.transformed(mat)` ONCE. Charting a world-space posed host double-translates
(the original cylinder bug) or charts a rotated host as a world-AABB face —
`planar on <tilted panel>` then returns a world-+Z frame instead of the tilted
face. In examples, NEVER pre-rotate a charted host.

### `planar on <solid>` charts a BBOX face — lands on a real face only for a CARDINAL normal

The planar chart returns a bounding-box face; it coincides with a REAL face only
when the normal is cardinal (exactly one nonzero component). A non-cardinal /
oblique normal slides OFF the geometry → a loud E-CAP (model the slant as its own
flat prim, or use `cap on X at:end`).

### `geo_aabb` coverage: a missing arm is an `E-CAP` skip, not a refusal

`planar on <solid>` charts the bounding-box face of the host, so the
chart needs `geom::geo_aabb` to measure the host. A Geo variant with no arm
returns `None`. `planar_on_solid` (`chart.rs`) then returns an uncharted
chart ("planar host has no measurable extent"), and the attach pass turns
that into an `E-CAP` row in the wire `skips`. The part stays at the origin,
and the build continues. Rust had no `Revolve` arm and no `Loft` arm, so
the r49 `rusted_oil_drum` bungs on `planar(normal:(0,0,1)) on body` (a
revolve) dropped in Rust and seated in Python.

Two facts make this class hard to see. `aitna realize --json` does not carry
the skips (TECH_DEBT), so only `ir_equiv` names the cause. And the reference
`Revolve` arm (`evaluator.py:1687`) reads neither `angle` nor `axis`: it
always gives the full-turn box about Z. Port the arm as written; a partial
revolve gets the full-turn box in both implementations. When you add a Geo
variant, add its `_geo_aabb` arm in the same change.

### A `round` and a `bevel` add material, and a proof that they only remove is wrong (2027-01-01)

`side(g, p)` of `extent.rs` took a point outside the sharp body as outside the rounded one. That is true at an outside edge. At an inside
edge the operation makes a fill, so a small solid near the corner was inside the fill, and `bounds` kept its uncut box with no error. The
fill is inside the hull of the body, and no point of it is farther from the walls than the width. `side` now takes the width off, except
where `no_fill` shows that one convex solid alone is near. The extent of the rounded body itself was correct, because of the hull.

### A whole circle leaves its seam two times (2027-01-01)

`columns.rs` asks for the directions in which the borders leave a point, and probes the sectors between them. A circle is ONE piece, and it
starts and ends at its seam. The search for the nearest parameter gave one of the two ends, so the seam had one direction and one sector, and
the probe was on the tangent, outside. For a cut along Z each candidate is a seam, so the whole slab was lost, and `bounds` called a shape
with a true inside empty. Random solids on PARALLEL axes did not find it, because their circles cross and a crossing is no seam. Solids on
ONE axis do. When a test draws random places, give it the special places too.

### The farthest point of an arc: each turn between its two angles counts (2027-01-01)

`piece_stationary` looked for the farthest points of an arc in the five turns around the angle 0. The angles of an author have no limit:
`sector(1, 20, 24)` has all its points in the turns after those. The function found none, so `bounds`, a `loft` and a chart took the two
ends for the extent, with no error. It now takes the turns from the angles of the piece.

### The SCREW on-axis merge: a meridian edge on the axis has NO face

The reference `Revolve` arm sets `use_merge_vertices = True` and leaves
`merge_threshold` at its default, 0.01. Measured on Blender 5.2.2, the merge
is RADIAL: a meridian point with r < 0.01 becomes one vertex at exactly
`(0, 0, z)`, and every ring shares it. A point at r = 0.0101 does not merge.
A small ring whose chord is under 0.01 does not merge, so this is not a
merge by distance. A quad with one merged end becomes a triangle. A quad
with two merged ends makes no face; Blender keeps a wire edge.

The port lathed every point into each ring. For a closed meridian that runs
down the axis (r49 `rusted_oil_drum`, `(0,0,0.86)→(0,0,0)`), that edge made
a line of zero-area triangles INSIDE the solid. Volume, `closed` and genus
did not see them. The unsigned `probe_dist` did: a probe 0.0675 from the
axis read 0.0675 in Rust and 0.2228 in Blender. `realize::bm_revolve` now
ports the merge, and its unit test records the measurement. The same
mechanism was the `sensor_dome::dome_body` `probe_dist` pin in
`mesh_equiv.py`. That pin blamed a reference pole gap; the fix retired it. Re-measure with
a small `steps` count if the Blender version changes.

### Periodic full-span layout is ENDPOINT-EXCLUSIVE (or you get a silent doubled copy)

On a periodic axis (cyl wall / full-revolve θ / closed rail) coord 0 ≡ 1, so an
endpoint-INCLUSIVE step `1/(n-1)` lands item n on top of item 0 — a silent doubled
copy. Full `0..1` on a periodic axis must step `1/n`. A bounded axis or a proper
sub-arc keeps posts at both ends (`1/(n-1)`).

### A chart is right-handed, so a decal needs no flip

`t_u × t_v = n̂` holds on each host, so a shape with x along `t_u` and y along `t_v` reads the
right way round from outside. An older note here asked for a flip on a flat face. The flip was the
defect: it mirrored each picture on a flat face in both kernels (AF-333). No test saw it, because
the corpus pictures are symmetric. Test a picture with the letter F.

A finish or a decal on a rotated part paints the face of the part's OWN frame, so it turns with the
part. An asset can look unpainted from one camera and be correct.

### A decal is a function of the face, not of its triangles

A flat face can be two triangles, and a wall facet can be wider than a mark. So a mask or a UV that
a corner decides is wrong as soon as a face holds more than one mark, or a mark smaller than a
triangle: the layouts of AF-330 smeared, and a lone wall mark drew a stripe on the far side
(AF-332). The UV of a corner is its place in the DEVELOPMENT of the host, and the mask is a
function of that place for each pixel (`decal.rs`, `render.py::_decal_pixel`). Three traps came with it:

- **A mip level tints the face around a decal.** Each level averages the mark with its border, and
  the clamped border then paints the rest of the face. The composite uses a sampler with no mips.
- **Blender divides the colour of an image by its alpha.** An outline image with the distance in the
  colour and alpha 0 outside read as 1 everywhere. Give a data image alpha 1.
- **`bpy` image names outlive a scene clear, the datablocks do not.** A cache must hold the name and
  look it up again.

### A relief across a wall needs strips of its own

A flat triangle between two points of an outline cuts through a wall. The group path cuts the
regions on strips of constant angle (`R·τ/96`), then lifts them. Strips that start at a round angle
run through the corners of common shapes, and the arrangement then holds slivers of zero width: 1.6 %
of random programs failed. A start at the irrational-looking phase 0.381966 of a strip, with events
that merge within `6.4e-6` of the size, builds 1,000 of 1,000.

### A fuzzer only finds holes in what it EMITS

`shell`/`loft` bugs stayed invisible until the generator emitted them.
`aitna.fuzz --coverage` asserts that each word, option, clause and named choice of the language
is in at least one valid program. The list must come from the CODE that reads the language. The
hand list of 2026-12 said that all was covered, and 137 of 430 items had no program: no `clip`, no
`emit`, no block body, no image. The part that `vocab.py` gave was exact. What was wrong was an
exclusion with a soft reason ("only the signature cases have it"), and statements, which had no table.
`fuzz_coverage.parser_words` reads the statements from the text constants of the parser. `fuzz_build → 0 "unsupported" drops` is the
standing regression gate.

### `fuzz_sem` is a STRICT-SUPERSET gate, not a multiset-equality one

`python3 -m grammar_freeze.fuzz_sem` asserts `python_codes ⊆ rust_codes` per-code
presence, styles OFF and ON, and is GREEN (0 violations, 0 regressions). The old
multiset-equality framing reported ~170 "divergences" that were almost all the
DECIDED `rust-more-exhaustive` divergence (Rust emits MORE of the E-NAME/E-SORT
family on malformed input) plus PARSER-precedence artifacts (below). Under the
superset lens those are not failures — extra Rust codes are allowed by decision
(DECISIONS.md). A `missing` (a Python-only code) is the only hard failure; the
audit that drove this to zero fixed **genuine** port gaps (relief charted-mark
E-SORT, joint `on`-clause E-NAME, fn-param annotated-sort binding, joint-name /
DOF-name binding order) and left NOTHING to filter — the `UNPORTED_CODES` ledger
is GONE.

### `emit_postfreeze` must parenthesize against the PRE-FREEZE `@`-coord greed

The reference (pre-freeze) parser's `@`-coordinate is MAXIMALLY greedy: `a @ x OP
y` binds as `a @ (x OP y)` for EVERY following operator (`∩/∪/∖`, cmp, `|>`, add,
mul, `..`), where the frozen PEG (and Rust) bind `@` tighter than set/cmp/pipe. If
the emitter prints minimal parens (correct for post-freeze), the two front ends
produce DIFFERENT ASTs for the same source → the reference checks a different
program and emits phantom codes (a false superset `missing`). Fix lives in
`emit_postfreeze` (harness, NOT the checker — do not chase this in `sem.rs`): the
Bin/Pipe left operand always routes through `_emit_coord_left` (parenthesize when
its right spine `_ends_open_at`), regardless of operator. Separately, a NUMERIC
`FieldAcc` base is parenthesized (`(1).m0`, not `1.m0`) because the pre-freeze
LEXER eats `1.` as the float `1.0`. These two emitter fixes collapsed the CSG /
where-boolean / surface-region / S-ANNOTATE "divergence" clusters AND drove
generator-gaps to zero — they were all one parser-precedence family.

### A per-branch generator probability does NOT predict a sanitizer rule's relaxed residue — recursion compounds it

The S6 recon (2026-07-31, `grammar_freeze/fuzz_sem.py` common-subset sanitizer,
N=8000×2) measured each surviving rule's relax-and-remeasure residue and found the
magnitude has almost no relationship to the generating branch's local probability:

- Rule 2 (closures as values, `A.Closure` → `A.Name`): `gen_expr`'s closure branch
  is 1-of-14 (~7%) per call, yet relaxing the rule produced **generator-gap on
  4094/8000 (51.2%)** of programs, both style modes. A single generated *program*
  makes MANY `gen_expr` calls across a whole tree, and `_sanitize` walks the ENTIRE
  AST — so "does ≥1 closure appear ANYWHERE in this program" saturates fast even
  though any one call site draws it rarely. Never eyeball a rule's likely residue
  from its branch weight; measure the whole-program hit rate instead.
- Rule 3 (`param name: Sort`, capitalized-Sort param-kind): 1986/8000 (24.8%).
- Rule 6 (`-> d: Sort` joint DOF-kind form): 639/8000 (8.0%) — closest to its
  branch's local probability (`JointStmt`'s param-DOF arm is drawn ~30% of the
  time `k==7` fires, itself a fraction of 11 statement kinds), because a joint
  statement's DOF form is a single per-statement draw, not a recursively
  re-drawable expression subtree like rules 2/3.
- Rule 5 (nested clauses/of-blocks) is qualitatively different: relaxing it alone
  (rule 2 still active) doesn't just leak generator-gap, it CRASHES the emitter —
  1045/8000 (13.1%), always `AttributeError: 'Name' object has no attribute
  'params'`. Cause: rule 2 rewrites every `Closure` to a bare `Name` REGARDLESS of
  where it sits; an `of { … }` block's body is a `Closure`, so once rule 5 stops
  stripping `Call.blocks` before rule 2 runs, `_emit_closure` receives the
  substituted `Name` and reaches for `.params`. The two rules interact — relaxing
  one exposes the other's rewrite reaching into a slot it was never designed to
  see. All four (2/3/5/6) still earn their keep; see `grammar_freeze/fuzz_sem.py`'s
  sanitizer comment block for the retained numbering and current evidence.

### A joint does NOT bind its name (or its DOF name) into the value scope early

`prebind_member` binds a joint's NAME (order-independent, like `_joint_names`) but
NOT its DOF name; the joint's WALK (`walk_dof`) binds the DOF name, and the walk no
longer re-binds the joint name. Faithful to the reference, which keeps joints in a
SEPARATE namespace from the value table and binds a DOF only while checking that
joint (after `infer(of)`). Two consequences a naive port gets wrong: (1) a joint's
own `of`/`on` referencing its DOF name (`slide (-v0) … -> v0 = …`) is E-NAME, not a
resolved ref — the DOF isn't in scope yet; (2) a value binding that SHADOWS a joint
name (`surface cc` over `joint cc`) must survive, so `… ∪ cc` re-resolves to the
surface (and earns its E-CAP/E-SORT) rather than the joint's `Any`.

Since 2026-08-13 a joint's DOF name is also unreadable from ANOTHER joint's
coupled driver: `E-DOF-DRIVER` refuses it (DECISIONS.md, "The checker refuses an
unbound DOF-name driver"). The DOF name stays bound in the value table while the
rest of the shape is checked — the binding is what makes the name RESOLVE — so
the refusal reads a separate table (`_dof_only` / `shape_dof_only`): the joint DOF
names that no value binding also carries.

### `coincident_region`: a vertical shared edge at a slab mid-abscissa read as area

Found 2026-10-19 while a within-part `W-ZFIGHT` variant was measured on the
corpus. On `tower_crane::yellow_super`, plane key `(0, 4, 0, -1)`, a 47-gon
face met the union of its two neighbours with a reported area of 0.0162. Each
neighbour alone gave `None`. An exact Sutherland–Hodgman clip of every triangle
pair in `fractions.Fraction` gave a true area of zero. The input was valid:
every triangle keys to the plane, all wind the same way, and no part
double-covers.

The cause is in `_is_breakpoint` (`aitna/coplanar.py`) and its port
`is_breakpoint` (`rust/aitna-core/src/exact2d.rs`). `_section` cuts the CLOSED
meet `A ∩ B`, so it also sees the zero-area part of the meet. The faces touch
along a vertical edge at frame abscissa `x = 12`, with `y ∈ [0.385, 0.565]`,
and along two short slanted edges at `x ∈ [11.95, 11.955]` and
`x ∈ [12.045, 12.05]`. The slanted contacts give point sections, so their ends
are breakpoints. The candidate `x = 12` had empty sections on both sides, and
the old test returned `False` for that case without a look at `sx`. The slab
`[11.955, 12.045]` then had its mid-abscissa EXACTLY on the vertical edge (the
two float32 ends are symmetric about 12). The section there is the edge itself,
length 0.18, so the area loop added `0.09 × 0.18 = 0.0162` and put a probe on
the edge.

The fix: with both neighbours empty, `x` is a breakpoint exactly when `sx` is
not empty, and `sx` is now computed at every candidate. The new break splits
only an empty slab: a slab with area has a non-empty gap beside each of its
candidates, because a candidate with one empty and one non-empty gap is already
a break. So no probe or area of a real region moves. After the fix, the section
at a slab mid-abscissa always equals the linear interpolation of the slab, and
a positive-length vertical piece can exist only at a candidate abscissa (a
vertical boundary edge has a triangle-vertex abscissa). The parity case
`vertical_touch_mid_slab` in `grammar_freeze/coplanar_cases.json` is the
minimal form: true area 0, and the old kernels on both sides reported 2.0.

The trap for a reader: an upper bound such as "overlap with a union is at most
the sum of the pairwise overlaps" is a good audit of this kernel. It caught a
defect that needs three contacts in a symmetric layout. The shipped cross-part
rule can hit the same defect, but only as an INVENTED region (a false
`W-ZFIGHT` if the edge probe reads as exposed), never as a missed one.


---

## Rig & Animation

### The rig rides the VALUE and is keyed by part NAME — a fold structurally destroys it

`eval_shape → [(name, geo)]`; `build_rig` keys empties / `part_owner` /
`joints[].part`/`.parent` all by NAME, and the rig rides the value as a `Group`
carrying a rig payload (joints + part_owner + namespaced geo), NOT flat
JointStmts. So a fold (`weld`/boolean/`smin`/`hull`) yields a non-Group and the
rig is structurally gone — that IS the real "drop," enforced at eval, not by a
lint. `eval_rig` HARVESTS the rig by walking the final per-part values, never by
re-scanning statements; nested instancing = fixpoint by recursion.

### Rest-pose DOF baking: a constant/default DOF must be POSED into its empty at build

A constant or default DOF (`el = 0.35`, or a mount `radar.scanner(el:0.4)`) must be
posed into its empty in `build_rig` (hinge → rotation about axis, slide →
translation along it — same mapping as `keyframe_joint`). Otherwise `build_rig`
leaves empties at identity, the DOF reaches them only via keyframes (ANIMATED
channels only), a STILL renders the zero-DOF pose, and the DOF param is inert as a
static/optimizer target. Animation keyframes still override per frame.

### Derived anchors co-vary; a LITERAL pivot silently desyncs from its geometry

`@center` (bbox centroid), `@axis` (generating axis pushed through the transform
stack), and `path/tube @ t` (oriented Frame at arc-length fraction t) all move WITH
the geometry when a build param changes. A hard-coded literal pivot does not — the
optimizer moves build params and the joint silently desyncs from the part it hinges.
This is the prerequisite for forging rigs from a static reference: always hinge
about a derived anchor.

### Channel periods MUST be commensurate or the baked loop explodes

A rig's animation clip loops over the LCM of its channel periods. Commensurate
periods (1.2 / 2.4 / 4.8) give a short loop; incommensurate ones (1.1 / 3.4 / 5.1)
give a 112 s clip = garbage temporal resolution. W-ANIM-LCM warns and suggests a
divisor chain.

### Reflected bakes ship geometry inside-out — the winding bug class

All three `.transform` sites once shipped mirrored solids inside-out (fixed in
`_bake`/`_xform_mesh`). Reflected poses stay `det<0` BY DESIGN (they are reflected
stamps), guarded by a sentinel test against future quaternion use. Chart normals
under a reflecting transform must transport as covectors (`M⁻ᵀ·v`), not plain
vectors, or mount frames tilt off squashed hosts. These were found by FALSIFIED
edge-case tests (each verified to FAIL with its fix reverted — two first drafts
were tautological until then).

### Red-team the FOLD, not just the design — transcription errors are a real class

The composition mate law `mate(S) = mat(S)·diag(1,−1,−1)`,
`M = mat(tgt)·inv(mate(src))` has ONE flip inside `_mate_frame`. A prior version
of the *fold* doubled the mate flip (det +1, undetectable by a determinant check).
Tests assert the seat MATRIX itself (subject symmetry can otherwise mask a wrong
pin). When you re-derive a formula into an accumulating fold, re-verify the fold.

### Whole-instance joint subjects must OWN their harvested meshes

Otherwise a spin renders FROZEN — the joint animates an empty whose mesh is shared
and never re-parented under the moving frame.

---

## Materials & Appearance

### Inline base64 images must be UNWRAPPED to one line (lexer strings can't span newlines)

`image:"data:image/png;base64,…"` lets a whole asset live in ONE shareable
`.aitna` file, but the data URI must be a single unwrapped line — the lexer's
strings cannot span newlines. The checker validates the data URI + MAGIC BYTES at
check time so a truncated paste fails early. `String` is first-class and
order-independent (hoist into `let x: String = …`). Raster only.

### A failed image import renders MAGENTA/black missing-texture, not a silent flat colour

EEVEE-only (Workbench flat still shows the base colour). Intentional — a broken
texture path is loud. `aitna export glb` stops at such an image, and `--force` writes the
marker (DECISIONS, "An export stops at an image that does not load").
`bpy.data.images.load` does NOT refuse a file that is not an image: it returns a
datablock of size (0, 0), so `_load_image` reads the size.

Two decoders read an image in the Rust export. The `image` crate judges a plain image, and
`png.rs` reads the texels for a composed texture. `png.rs` refused a depth under 8, an
interlaced file and a side over 4096. The marker that stands for a refused image is a
PATTERN, so the slot became a SOLID bake (`solid_trees`), and that path dropped the message
(AF-222). `png.rs` now reads each form of PNG, and a channel with a message never takes the
solid path. Test a new image form against both decoders (`tests/png_forms.rs`).

### `scale:` vs `pitch:` and the noise-scale silent no-op

- `noise` pattern Scale was never being set — Blender's default 5.0 was silently in
  charge, so `scale:` was a no-op for noise. It is now applied ONCE (was
  mapping×node = s²).
- `pitch:` = METRIC grain (repeat length in METERS, object/world coords + node scale
  `1/pitch`) → the SAME physical grain on every part sharing a material, any bbox.
  XOR with `scale:`; `pitch:` overrides `uv:` modes.
- Bump amplitude is `range:(lo,hi)` on `normal:`. LAW: smooth patterns
  (wave/voronoi/noise) need a much larger swing than stepped ones
  (dots/grid/checker) — bump is a gradient, and steps get steep gradients for free.

### An image on a scalar channel: Blender decodes it as sRGB, and the reduction differs per realizer

Two separate facts hide in one symptom. The symptom: a mid-grey image byte (128)
on `roughness:` reads ≈ 0.216 in the Blender reference and ≈ 0.502 in the Rust
bake of PR #7.

- DECODE (a defect). Blender decodes every image as sRGB unless its colorspace
  is set to Non-Color. `render.py` loads an image with `bpy.data.images.load`
  and never sets the colorspace, so a roughness, metallic, height or mask image
  goes through the sRGB curve: `((0.502 + 0.055) / 1.055)^2.4 ≈ 0.216`. Data
  maps are linear in glTF and in every PBR tool. No gate caught it, because
  none of the four corpus assets with `image:` puts one on a scalar channel.
- REDUCTION (a convention). A colour image on a scalar slot needs one number
  per texel. The op-sem says luminance, and `render.py` wires an explicit
  `RGBToBW` node, which is luminance. `texbake.rs::bake_mr` took the mean, and
  its comment said Blender takes the mean. That is true of Blender's IMPLICIT
  colour-to-float socket conversion, which this code path does not use. Grey
  images agree under both; coloured images do not. PR #7 moved every Rust
  scalar read (`bake_mr`, `bake_metallic_roughness`, both normal bakes) to
  `texbake::luminance`, so the Rust side now matches R3; the Blender decode
  defect above remains for step 0.

The texture-sort plan (`agent-plans/2026-10-18-texture-sort-and-mapping-law.md`,
§2.6, ruling R3) owns the fix.

**Fixed in code 2026-10-19 (step 0), not yet verified in Blender.**
`render.py::_load_image` takes a `decode` (`srgb` or `linear`) and sets the
colorspace (`sRGB` or `Non-Color`). A scalar slot and `normal:` read `linear`;
a colour slot and a decal read `srgb`. Setting the colorspace alone was not
enough: `check_existing=True` keyed the datablock by path, and a datablock owns
its colorspace, so one file used at both slot kinds shared one datablock. The
loader now names each datablock `aitna:<decode>:<content sha1>` and looks it up
by that name. `test_geo.py::test_one_image_two_decodes` checks both traversal
orders; it needs Blender 5.x, which the cloud container does not have.

### `range:` on a colourless pattern is applied AFTER the grey defaults (all three implementations)

The cheatsheet says `range:(lo,hi)` remaps the pattern's [0,1] output. For
`checker`, `grid`, `dots`, `voronoi` and `wave` with no `colors:`, every
implementation first maps the pattern value `f` to the grey defaults
(0.75 → 0.18), then applies the range: `render.py` (`_tex_color_socket`, the
default pair at the two-tone branch, then `_apply_tex_range`),
`texbake.rs::sample` (`mix3(spec.base, spec.accent, f)`, then the range), and
`grammar_freeze/texture_equiv.py`. So `range: (0.22, 0.4)` on `roughness:`
spans about 0.25 to 0.36, and runs the wrong way. The cheatsheet's own
"brushed" and "cast" recipes are in this case. The three implementations agree
with each other, so no equivalence gate could see it.

Ruling R14 (DECISIONS) keeps the cheatsheet's meaning. The texture-sort plan's
step 0 owns the fix.

**Fixed 2026-10-19 (step 0).** With no `colors:`, a stated `range:` replaces
the five patterns' grey ends, and the output remap does not run again:
`remap(p, lo, hi) = mix(lo, hi, p)`. All three implementations take the same
branch (`texbake::spec_from_def`, `texture_equiv.py::spec_of`,
`render.py::_tex_color_socket`). A corpus scan of the compiled wire found six
such leaves in three files: `pattern_coupons` (four, on `roughness:` and
`normal:`), `tex_grain_probe` (a `grid` on `base_color:`) and `u_joint` (a
`voronoi` on `normal:`). Their bakes change in the one commit that names R14.

**A fourth copy, found by the first Blender re-bake (2026-10-20).** Rust's
`aitna materials --json` record (`finish.rs::tex_info`) is NOT a bake: it
describes the node graph that `render.py` builds, field for field, so that
`material_equiv` can grade it against the Blender-baked record. Step 0 changed
the graph (the stated range becomes the two tones, with no `MULTIPLY_ADD`) and
left `tex_info` on the old shape (the grey tones plus a `range`). The Rust bake
was correct and `texture_equiv` passed; the gap showed only when Blender
re-baked the `material_equiv` goldens (`tex_grain_probe::p_pitch`,
`pattern_coupons::c_brushed`). **The rule:** a change to the node graph of
`render.py::_tex_color_socket` or `_apply_tex_range` changes `tex_info` in
the same commit, and re-bakes the `material_equiv` goldens on a machine with
Blender.

### Studio-render gotchas: EEVEE Next ignores legacy world.color; a featureless dome hides bump

EEVEE Next reads the node Background, NOT the legacy `world.color`, and a
featureless dome makes metal bump/roughness INVISIBLE — the studio rig uses a
gradient dome + a tracked area panel. Camera distance floors at 0.3 m (small assets
are rendered half-size). Patterns are honest two-tone via `colors:[base,accent]`;
grid/dots no longer alias to checker.

### `panel`/`inset` are ADDITIVE — give the base a different material via PROVENANCE

`panel`/`inset` build `base ∪ raised cells` as ONE Group part. To finish the base
differently from the raised cells, use provenance: `finish (faces from plate)
with:…`, which flows through the additive union. Do NOT reach for `planar on deck
normal:(0,0,1)` (it grabs cell tops AND the seam floor — same +Z normal), and don't
split the deck into two parts (re-includes a copy → z-fights). Narrow with `faces
from plate(normal:(0,0,1))` — the `normal:` argument goes INSIDE the operand's
parentheses. (An earlier version of this entry recommended the bare spelling
`faces from plate normal:(0,0,1)`; that is juxtaposition, which the post-freeze
grammar rejects — it only ever parsed through the now-removed pre-freeze
fallback. See "The 'cross-statement parse corruption' was the pre-freeze
fallback" below.)

---

## IR & Web IDE

### The glTF exporter bakes +Y-up INTO VERTEX DATA

The IDE rotates each loaded geometry back by `Rx(+90)` at load; the pose engine and
`aitna` are Z-up. Anything consuming the exported GLB verts directly must undo the
baked-in Y-up.

### `dof_values`/`eval_assembly` speak FLAT `__` names; the IR speaks canonical `::`

Bridge with `ir.flat_name`. A `channel_tracks` bug sampled instanced joints at 0
because it crossed the two naming worlds without the bridge.

### `to_track_quat` is implementation-defined near ±Z — `rigmath`'s f64 law is the definition

`mathutils.to_track_quat` takes an f32 branch and stops tracking in a ~1e-4 cone
around ±Z. `aitna/rigmath.py` (verbatim-ported, f64) is the canonical frame law
now; parity is asserted OUTSIDE the cone, and travel tangents near vertical are
already advised against.

### `geo_hash` was material-blind — appearance edits didn't rebuild the GLB

Material/finish edits looked frozen until a geometry edit because `AssetIR.finishes`
holds only instanced sub-shape finishes — top-level `finish` statements apply to
meshes in the realizer and never enter the IR. Fixed via `_appearance_key`:
span-sliced substrings of every material/texture `let` + `finish` statement folded
into `_geo_hash`. Substrings are CONTENT not line numbers, so editing above a
`finish` doesn't churn the hash.

### The worker protocol: `select()`+readline on a buffered pipe STARVES

Use a reader thread + queue with `@@RESULT`-framed lines. A direct
`select()`+readline on the buffered pipe starves.

### `PUT /api/file` saves — it does NOT accept POST

The frontend once POSTed → silent 404, edits never hit disk. Load is
`GET /api/file?path=`; save is `PUT /api/file`.

### `ast.py` Node span fields must be `kw_only` dataclass fields

`end_line`/`end_col` must be `kw_only`, or every 3rd-positional-arg constructor
silently shifts its arguments.

### Direct-modelling rewrites are SPAN-EXACT — no regex/pattern-matching layer

`aitna/rewrite.py`: parse → locate the statement by `SourceRef` → AST-walk to the
literal → splice by node span; a non-literal target is a clean refusal. The old
codex regex rewrite layer is DELETED — never reintroduce pattern-matching rewrites.
`edit.py` is the source-mutation seam (`insert_statement`/`extract_to_let`/
`delete_statement`) behind a diff-based checker gate, so comments/formatting survive
a tool edit.

### three.js r169 UI gotchas

- `TransformControls` is NOT an `Object3D` — `scene.add(transform)` throws. Add
  `transform.getHelper()` and drive `helper.visible` yourself. Never
  `transform.setMode("select")` (three throws per-frame).
- The `Raycaster` Line/Points pick threshold defaults to **1 WORLD UNIT** — clicks
  anywhere selected an axis handle until it was set to ~0.02. Pick by NEAREST hit
  across handle/mesh sets, never by categorical priority.

### Provenance IDs are structural (source-span-derived), and remesh DROPS them

Each geo node carries `_prov` = its AST expression's source span (innermost-wins);
`geo.prov_id` is a nonzero 31-bit id that is a pure function of POSITION, so it is
reparameterization-stable. The stamp writes an `aitna_prov` FACE INT attr
(bottom-up, only-unset). EXACT boolean/join/bevel/solidify CARRY it; **remesh DROPS
it** → a logged proximity fallback (`render.PROV_FALLBACKS`, never a silent cap).
`export.py` sets `export_attributes=False` so the game GLB never carries it (avoids
the meshopt position-quantization worry) — it is editor-realize only.

---

## Build & Environment

### `grammar_freeze` is NOT a package (no `__init__.py`)

Run its scripts as files with the repo root on the path:
`PYTHONPATH=. python3 grammar_freeze/oracle.py` from the repo root.

### `gen_conformance.py` CLEARS the whole corpus dir — running it alone deletes the `*_EXPECT` files

`gen_conformance.main()` does `for f in glob(OUT_DIR/*): os.remove(f)` before writing,
and it only writes the `.aitna` fixtures + `MANIFEST`. The four expectation files that
live in the same directory — `SEM_EXPECT`, `W_EXPECT`, `I_EXPECT`, produced by
`gen_sem.py` / `gen_check.py` — are collateral. So
`gen_conformance.py` is **not** a standalone command: run the other generators after
it, or you hand the Rust suite a corpus with its expectations missing.

Second trap in the same place: the committed corpus copies drift from
`aitna/eval/programs/`, so a regen sweeps in every unrelated file that moved since the
last one (65 files at 2026-07-22, including content changes like `airlock_keypad`'s
extra key materials, plus one added and several removed fixtures). That is a real
staleness worth fixing on purpose — but it is not something to bundle into an
unrelated change. To refresh ONE fixture, mirror the two generators by hand:
`emit_postfreeze.emit_program_with_comments(pre_parse(src), src)` → the corpus slug,
and `gen_ast.canon(grammar_peg.parse(emitted))` → `corpus_ast/<slug>.json`.

### `bpy` is not importable from a system `python3` — use Blender's bundled interpreter

Blender runs the geometry (bpy) suites via `--python-expr`; the pure checker/parser
and IR-compile suites (`python3 -m aitna.run_tests`, `python3 -m aitna.test_ir`) are
bpy-free and run under system `python3`. Render one asset:
`blender -b -P aitna/bpy/render.py -- <in>.aitna <out>.png --res 480`.

### ≤1 concurrent headless Blender — this box OOMs above 2

On an ~11 GB / 4-core box, >2 concurrent headless Blenders OOM-killed the whole
session. Serialize Blender work, `nice -n 10`, and use Workbench (not
`AITNA_SHADED`) for iteration renders. Write Blender output to a FILE, not a pipe
(SIGTERM loses pipe buffers → looks like "no output"). A silently grinding box =
check `ps` + `free` (full swap is the signature), not "too many instances."
`ulimit -v` does NOT work (Blender fails to start under it) — cap memory with
`systemd-run … MemoryMax`.

### Rust crate gotchas

- `serde_json`'s default float parser is off by up to 1 ULP — enable
  `float_roundtrip` for a byte-exact IR wire.
- Any reference `sum()` over many floats needs a NEUMAIER compensated-summation
  port — CPython 3.12's built-in `sum()` uses Neumaier, so a naive running total
  drifts ~1 ULP and breaks the byte-exact IR wire. `neumaier_sum` backs
  `compile.rs::poly_len` (drives the wire `rest`) and `pathmath.rs::sample_polyline`
  (drives the pivot); watch for it in EVERY future float-summing port. (Found via
  `travel_probe`: the arc `cos/sin` reproduced bit-exactly — the divergence was the
  SUM, not the trig.)
- **`f64::hypot` / `math.dist` are NOT bit-identical to CPython; `atan2` IS.**
  Measured on this platform over 724 mixed inputs (scratch harness, `f64::to_bits`
  vs CPython `struct.pack`): `atan2` matched 0-ULP on every case, but `f64::hypot`
  diverged on 5/724 by 1 ULP — Rust's libm `hypot` isn't correctly-rounded, CPython
  3.12's IS (scaled Borwein algorithm + correction). Consequence for the curved
  chart tier (ROADMAP Phase 2 Slices 4-5, which use `hypot`/`math.dist` for
  cone/meridian extents + arc-length segments): to stay byte-exact, PORT CPython's
  `math_hypot` algorithm (Modules/mathmodule.c) rather than calling `f64::hypot`.
  The FLAT tier (Slices 1-3) uses neither, so it stays byte-exact via plain `sqrt`.
  **RESOLVED — the port IS bit-exact.** A faithful port of CPython 3.12's
  `vector_norm` (Modules/mathmodule.c) reproduces `math.hypot`/`math.dist` to 0 ULP
  over 15000 geometry-range inputs AND 724 pathological inputs. The load-bearing
  details a naive attempt gets wrong: the scale is a POWER OF TWO from `frexp(max)`
  (lossless), NOT `max`; `dl_mul` is an fma error-free product (`f64::mul_add`); there
  are TWO separate lossy `frac` accumulators; the result is `h / scale`; and there's
  a final differential-correction Newton step. Naive `sqrt(Σx²)` diverges on ~19% of
  3-arg dists (1 ULP) and `f64::hypot` on ~0.6% — both fail the byte-exact gate. So
  the analytic tier does NOT hit the byte-exact limit; the ε-regime pivot is at MESH
  baking (Phase 3 CSG/tessellation), not the sweep/revolve arc-length. `atan2` needs
  no port (already 0-ULP). Proven reference impl kept in the session scratchpad
  (`vector_norm_proven.rs`); reproduce it in the Slice-5 port gated by a dist/hypot
  micro-probe.

### The Rust corpus and the Python reference use DIFFERENT comment syntax

The Python reference is pre-freeze (`--` comments); the Rust core is post-freeze
(`#`). Python cannot parse the Rust corpus, so conformance is pinned by
`gen_sem.py` writing per-asset verdicts the Rust `sem_parity.rs` reproduces over the
post-freeze twins. Boundary fixtures must be COMMON-SUBSET (parse on both sides);
parser-disjoint forms are unit-tested against reference twins instead. See
TECH_DEBT.md for the split itself.

### The Rust AST and the reference AST differ in TWO places every span port must fold

Both trees describe the same source, and `ast_parity` proves it, but two shapes
are represented differently. A port that reads the reference module line by line
gets both wrong and the differential gate then reports a puzzling miss. The
`outline` port (`rust/aitna-core/src/outline.rs`) folds both; read it before you
write `probe`, `rewrite` or `edit`.

1. **A clause is a NODE here and a FIELD there.** The reference parser folds a
   trailing clause into the call it trails: `Call.blocks` holds the one block
   clause (`of { … }`) and `Call.clause_expr` holds the rest (`of <expr>`,
   `along`, `from`, `with`, `on`), both in source order. This crate keeps each
   clause as its own `ExprKind::Clause { word, head, arg }` wrapper, so
   `cube of {…} on face` is a CHAIN whose innermost head is the call. Two
   consequences. A left-spine descent (`_leftmost_head`) must step THROUGH a
   `Clause` to reach the call. And a source-order walk must unfold the chain and
   then visit the block clause BEFORE the expression clauses, because the
   reference walks dataclass fields in declaration order and `blocks` precedes
   `clause_expr` — the two orders differ whenever an author writes
   `head on face of { … }`.
2. **`Call.head` is a STRING there and an `Expr` here.** The reference spells a
   non-name head as the literal head `"@apply"` with the real head pushed onto
   `pos[0]`. So `head_str` must answer `"@apply"` for a non-name head, the
   `@apply` branch must read the head EXPRESSION where the reference reads
   `pos[0]`, and a walk must NOT visit a name head as a node (the reference has
   no node there to visit).

There is a third shape with no node at all on this side: the reference promotes
a bare `Name` or `FieldAcc` that carries a clause into a `Call`. So
`x.y along rail` is one `Call("@apply", pos=[FieldAcc])` in the reference and a
`Clause` over a bare `Field` here. `outline`'s scan mints the reference's call
for that case explicitly; a walk that only matches `ExprKind::Call` misses it.

## `sweep` and `travel` frame the same rail DIFFERENTLY (two path-framing laws)

Aitna has **two** unrelated path-framing conventions, and they disagree on the
same curve:

- **`sweep`** — `bpy/realize.py:168-200` (`_section_frames`): a parallel-transport
  / rotation-minimizing frame, seeded from a world-up reference, each frame the
  previous one rotated by the minimal rotation aligning successive tangents, plus a
  holonomy-closing pass on closed rails (the residual drift is unwound linearly by
  arc-length so the section lands back on the seed at the seam).
- **`travel`** — `rigmath.py:84-118` (`track_z_y`): a per-sample track quaternion
  (`+Z` on the tangent, `+Y`-up-ish roll), a verbatim port of Blender's *object
  constraint* utility `to_track_quat("Z","Y")`. No continuity guarantee; its own
  docstring says "this roll is heuristic, not parallel transport — keep travel-path
  tangents away from ±Z".

So a part SWEPT along a rail and a part TRAVELLING along the same rail get
different orientations. The trap is that `_section_frames` already records the bug
the RMF fixed — "the old per-point world-up reference flipped (z→x) the instant the
tangent passed ~63° off horizontal, snapping the section ~90°" — i.e. the *same*
failure class `travel` still carries, fixed on one side only.

Architectural inversion worth knowing: the BETTER law lives in the non-portable,
non-golden-pinned Blender backend; the WORSE one is the pinned cross-language
contract (`golden/rigmath_golden.json`, re-implemented in `ide/shared/pose.mjs`). So
"port the framing" and "fix the framing" point in opposite directions until they
are unified.

Also note a residual discontinuity in the RMF's SEED (not its transport):
`ref = (0,0,1) if |t0.z| < 0.9 else (1,0,0)` (`realize.py:187`) is a hard branch —
two nearly-identical rails either side of the threshold get frames ~90° apart.

Unification is planned in `agent-plans/2026-07-26-path-layout-and-frieze.md` Part G.1 (adopt the RMF
everywhere, retire `track_z_y`, re-mint). Until it lands, do not assume a rail's
frame is consistent across consumers.

## `Chart.metric` answers "is spacing uniform?", NOT "is the chart developable?"

`Chart.metric` (`aitna/bpy/chart.py:71`, with `metric_reason` beside it) reads like
a general "is chart space the same as surface space" flag. It is narrower than
that. It answers **"is chart-space spacing uniform, so a layout can space elements
in `(u, v)`?"** — which is what `spread` and the decal-distribution lints need.

Two charts sit in the counter-intuitive place, and both are correct for that
question and wrong for any other:

- **`conical` is `metric=False`** — "a cone develops to a wedge — circumference
  varies" (`chart.py:596`). A cone is nevertheless **developable**: it unrolls to a
  planar wedge isometrically, so geodesic distance on a cone is exact, closed-form
  and Euclidean after unrolling.
- **`spherical` is `metric=False`** — "a sphere is doubly-curved — no metric chart"
  (`chart.py:623`). True, and it still has closed-form geodesics: great circles.

The reason is that `metric` is a DERIVED predicate, not a primitive one. On the
first fundamental form `ds² = E du² + 2F du dv + G dv²`, it is
`Orthogonal (F ≡ 0) ∧ ConstScale (E, G constant)` — which is exactly the condition
for `E_u`/`E_v` to be scalars, which is exactly what all four of its consumers
need. Developability (`K ≡ 0`) is not in that conjunction.

So any future distance-based construction on a chart — a Voronoi partition, a
geodesic offset, a region boundary — must NOT branch on `metric`.
`agent-plans/2026-07-31-seating-and-frame-consumers.md` §A0.10 carries the full
measurement, the per-constructor table, and the naming collision that stops
`ConstScale` being called `Uniform`: `UNIFORM` (`aitna/types.py:50`) already means
a Group whose elements are all one type.

## A `--` comment routes `check_text` to the PRE-freeze parser — a post-freeze fixture with `--` comments E-PARSEs on post-freeze forms

Found 2026-08-01, writing a `run_tests` POS fixture for the stamping family's
`by:`. The fixture used post-freeze forms (`(planar(normal: (0, 0, -1)) on
body) @ center`) and a `--` comment line. It failed with `E-PARSE: expected
')', got 'on'` — and the SAME source with the comment removed, or with a `#`
comment, checks clean.

The comment marker acts as a dialect signal on the `check_text`/`parse_any`
path: with a `--` line the source lands in the legacy pre-freeze parser, and
the pre-freeze grammar refuses the parenthesised post-freeze clause form.
The corpus never hits this because post-freeze assets use `#` comments; the
`gen_sem.py` boundary fixtures avoid BOTH markers for the same reason (its
own header says so).

Rule: in a post-freeze inline fixture, use `#` comments (or none). A stray
`--` in an otherwise post-freeze source does not "just comment" — it can
change which grammar judges the file.

**Superseded 2026-08-02: the fallback is removed** (DECISIONS, "The pre-freeze
fallback is removed"), so exactly ONE grammar judges every file and a `--`
line is a plain lex/parse error. The entry stays as the record of one more
symptom the union-language shim produced.

## A NEW handle kind in `rig.anchors` must be taught to `_pose_anchor_value`, or instances chart bind-pose geometry silently

Found 2026-08-01 (seating plan §F.0). `_pose_anchor_value`
(`aitna/bpy/evaluator.py`) transports frame/axis/segment tuples and bare
points, and passed everything else through UNTOUCHED. A Surface-valued
anchor therefore reached consumers un-posed: on `widget() |> move((0,0,0.2))`,
`attach post to:w.pad at:(0.5,0.5)` seated the post against the BIND-pose
face (z=0.05, not 0.25) — silent wrong geometry, the exact class the seating
plan hunts. Fixed by wrapping a surface handle in `Xf(mat, v)`
(`chart.surface_chart` unwraps and accumulates).

The general rule: `rig.anchors` is an open union — any new value kind added
to it (a region, a path handle, …) needs an explicit transport law in
`_pose_anchor_value`, and the pass-through tail is where the next such bug
will hide. The probe that catches it is always the same: pose the instance,
read the consumer's output, compare against the un-posed number.

## Rust `Closure.body` is ALWAYS a `Block { locals, result }` — Python collapses a local-less closure to the bare result expression

Found 2026-08-01 porting `_distributed_mark_type`'s diagnostics to `sem.rs`.
The Python AST gives a closure with no local `let`/`fn` its result expression
directly as `body`, so reference code like `isinstance(blk.body, A.Call)`
implicitly EXCLUDES a closure that declares locals. The Rust AST always
wraps the body in `Block`, so the naive port (`body` as the expression)
silently INCLUDES closures-with-locals — a classification the reference
defers on. Gate on `body.locals.is_empty()` when porting any `of { … }`
body inspection.

## A global captured off `EVAL_FINISHES` encodes the manifest's SHAPE — a contract change there breaks by-ordinal consumers silently

Found 2026-08-01 triaging four `test_geo` failures that survived ten days.
When `6ef0dfc` (materials-into-IR v2) made `EVAL_FINISHES` carry the FULL
manifest (harvested ++ own), two dependents in `aitna/bpy/render.py` kept
the old contract: `build()` still captured the whole list into
`_ANIM_SUB_FIN` ("sub-shape prefix only"), and `drive_materials` still
rebuilt the per-frame manifest as `_ANIM_SUB_FIN + eval_materials(...)`.
Every own finish then appeared twice — a frozen rest-value copy at the
ordinal `_ANIM_MAT_PLAN` indexes, and the animated one past it, never read.
Result: every material-channel keyframe carried the rest value. Three tests
(`material-channel anim`, `material cycle anim`, `edge wireframe anim`)
failed through this one defect.

Two lessons. First, the failure was silent twice over: the keyframes
inserted "successfully" (wrong values are not an error), and the
`try/except: pass` around `keyframe_insert` would have swallowed a loud
version. Second, the drift went unseen because the Blender suite did not
run at `6ef0dfc` — the geometry backend is optional, so a manifest-contract
change verified only by `run_tests`/goldens can still break `aitna/bpy`.
When a change re-shapes a module-level list another module consumes BY
ORDINAL, grep for every consumer of that global before landing it.

## A binding named `x`, `y` or `z` type-checks as `Scalar` — the axis specifier wins before the scope lookup

Found 2026-08-18, by a plan review that used `x` as a closure binder in a probe
and measured a type nobody could explain.

`_inf_Name` (`checker.py`) opens with the axis rule, BEFORE it consults the
scope:

```python
def _inf_Name(self, e: A.Name) -> Type:
    if e.id in ("x", "y", "z"):
        return T(SCALAR)   # axis specifier (mirror axis:x) — not a variable
    b = self.lookup(e.id)
```

`sem.rs::infer_name` is identical, so this is PARITY, not a divergence.

The consequence is narrow and sharp: a binding named `x`, `y` or `z` EVALUATES
correctly and TYPES as `Scalar`. Measured:

```
xy = shape {
  let x: distance = 0.5
  part p = cyl(x, 0.2)
}
```
Both checkers: no diagnostics. `aitna realize`: `parts=p` — the evaluator
resolves `x` to 0.5 and builds the cylinder. But the checker never saw the
`distance` kind, because the name never reached `lookup`.

It bites hardest in a closure binder, where the author does not choose the name
from a table of constants and `x` is the obvious placeholder:

```
map(g) of { x -> x |> move((0.3,0,0)) }   element type Scalar
map(g) of { s -> s |> move((0.3,0,0)) }   element type Any
```

Same program, same geometry, different inferred element type. Any kind-aware or
sort-aware rule downstream reads the wrong answer, and NO lint fires — the shadow
battery does not cover the three axis words, because they are not bindings in
`_OPERATOR_HEADS` or `_CONST_NAMES`.

**When probing type inference, never name a binder `x`, `y` or `z`.** A measured
`Scalar` where you expected a real type is this rule, not a checker defect.

Whether the axis words should be lexed as an axis TOKEN in the `axis:` slot
rather than shadowing three identifiers everywhere is an open language question,
not recorded anywhere as a decision. The current behaviour is a one-line rule
with no entry arguing for it.

## Do NOT hand-roll a corpus diagnostic sweep — the guard exists, and a hand-rolled one fails silently

Found 2026-08-17, over a session that shipped seven behaviour changes. Each one
asked the same question — "did any corpus diagnostic move?" — and each answer was
produced by an ad-hoc script that was BROKEN for the whole session.

**The trap.** `aitna.checker.check_text` returns a `CheckResult`, not a list of
diagnostics. A sweep that writes `for d in check_text(src, name)` raises
`TypeError` per file, and a `try/except` around it — which any careful sweep has,
because some corpus files legitimately raise — records an exception row instead.
Two runs then produce two identical lists of exception rows, and the diff is
empty. **An empty diff between two broken runs is indistinguishable from an empty
diff between two clean ones.** The tell is the diagnostic COUNT: print it, and a
sweep reporting 0 diagnostics over 634 files is obviously wrong.

The correct spelling is `check_text(src, name).diagnostics`.

**But the deeper finding is that the sweep should not have been written at all.**
The repo already answers the movement question, in two places that are already in
the standard gates:

- `rust/aitna-core/tests/corpus/{SEM_EXPECT,W_EXPECT,I_EXPECT}` — per-asset
  diagnostic manifests compared by `tests/sem_parity.rs`
  (`corpus_matches_sem_expect` / `_w_` / `_i_`), inside `cargo test -p
  aitna-core`. The W and I tiers are UNFILTERED both ways; that file's own
  comment explains why (an `IMPLEMENTED_W` projection once hid both a Rust
  over-emission and a stale-but-correct manifest row).
- `grammar_freeze/diag_surface.py` — every diagnostic code, counted, across BOTH
  kernels over 310 assets.

Measured proof that the guard works: at commit `b4cdfa2` (the AF-30 shadow
battery, before the corpus rename that resolved its one hit),
`corpus_matches_w_expect` FAILS — the new `W-SHADOW-HEAD` on `chain_tentacle` is
not in `W_EXPECT`. The repo caught the movement without any hand-rolled sweep.

**Why it was missed, which is the more useful half.** The guard DID fire during
that session, in the same `cargo test` output that was being read. The reader
grepped the summary lines for `failed;`, saw the lib target's one unit-test
failure, fixed that, and never looked at the integration target. The tooling was
correct and the reading of it was not. When a gate is green-or-red per TARGET,
read every target's verdict, not the first mismatch.

**The one real gap** is the E tier: `SEM_EXPECT` compares only four codes
(`E-SORT`/`E-DOF`/`E-CAP`/`E-ARG`), so an over-emission of any other `E-` code is
invisible to it. `TECH_DEBT.md` ("Corpus diagnostic parity still FILTERS the E
tier") owns that and proposes the widening. That is a manifest change, not a new
script.

## The corpus-fallout sweep for a spelling change must include TEST FIXTURES, not just `.aitna` files

Found 2026-08-01, same triage. `b7fd150` (decision 2) changed what a plain
2-tuple means for charted `linear`'s `spread:` — from `_split2` truncation
to a RANGE "fill u from lo to hi". The commit fixed the corpus fallout
(`gauges.aitna` and siblings) but missed `test_geo.py`'s inline
`periodic mount wraps` fixture, still spelled `spread:(0.0833,0)`. Under
the new semantics that fills 8% of the torus instead of pitching 12 pods
around it — the test failed with a message that pointed at the WRAP
machinery, which was innocent. A semantics change to an accepted spelling
needs a grep over `test_*.py` inline sources and probe strings, not only
`**/*.aitna`.

## A parenless selector is a `Clause` over a `Name` in the Rust AST, and a `Call` in the reference — relation resolution saw no host

Found 2026-08-01, building the seat inset (seating plan §D). A new fixture
seated a plate on `cylindrical on barrel`, and `ir_equiv` reported the geometry
byte-exact but three `attach_parent` edges missing on the Rust side.

The cause is one AST shape. The reference parser folds a clause onto the call it
follows, so `cylindrical on barrel` is a `Call(head='cylindrical')` carrying
`clause_expr={'on': barrel}`. The Rust parser keeps the clause as its own node,
so the same source is `Clause{word:"on", head: Name("cylindrical"), arg:
Name("barrel")}` — a clause over a bare NAME, with no `Call` under it.
`relations.rs::attach_host_parts` opened with `if base_call(node).is_none() {
return HashSet::new() }`, and `base_call` peels clauses down to a `Call` only.
So every parenless selector returned NO host and the part was left unparented.

`planar(normal: (0,0,1)) on deck` hides the defect, because the parentheses put a
real `Call` under the clause. The corpus attaches almost always spell the normal,
so the whole class went unmeasured until a cylinder host — which takes no
argument — appeared in an `attach`.

Two lessons. A predicate written as "is there a `Call` here?" is a statement
about ONE front end's AST, and the two front ends do not agree on where a call
ends. And a differential that passes is only evidence for the spellings the
corpus contains: this edge was wrong for as long as `attach … to:(<parenless
selector> on <part>)` was absent from it.

## A region port poses as a SURFACE, not as a frame — the two laws part company under a reflection

Found 2026-08-01, closing the Rust half of seating plan §F.0. A REGION port
(`Anchor(Surface)`, wire 2.2) carries a face. Rust used to measure that face at
the instance boundary — a centre frame plus scalar half-extents, read off the
compiled `AnchorNode` — and then transport the MEASUREMENT under each pose by the
FRAME law: `n̂` as a covector, `up` as a vector, `right = up × n̂`, with the
extents scaled by `s = |M·x̂|`. The reference transports the VALUE instead:
`_pose_anchor_value` wraps the live `Surface` in one more `G.Xf`, and the consumer
charts the whole stack once, so the face rides the SURFACE law
(`Chart.transformed`, `chart.py`): `n̂` normalized as a covector, `t̂_u` normalized
as a vector, and `t̂_v` RE-DERIVED as `n̂ × t̂_u`.

The two agree for a conformal, non-reflecting pose, which is why no test caught
it. They disagree under a REFLECTION. On `drumstock() |> scale((-1, 1, 1))` the
frame law transports `up = (0,0,1)` to `(0,0,1)` and the surface law re-derives
`t̂_v = n̂ × t̂_u = (−1,0,0) × (0,1,0) = (0,0,−1)`. The surface law is the correct
one: re-deriving is what keeps the seated basis right-handed when `det M < 0`, and
`mirror` is a real construct, so the divergence was reachable from ordinary source.

Two things made it invisible. No corpus asset crossed a region port over a
mirrored or scaled instance. And the arm that carried the wrong law was reachable
only through `by:` — the `to:` side SKIPPED a region entry outright, so half the
divergence could not even be spelled.

The fix is not to repair the law: it is to stop having a second one. The port
record now holds `AnchorGeom::Region(Box<Geo>)` — the live value — a pose wraps a
`Geo::Xf`, and every consumer re-charts. The bespoke transport arm is deleted, and
the three `#[serde(skip)]` extent fields on `AnchorNode` with it.

This is the same failure class as "A NEW handle kind in `rig.anchors` must be
taught to `_pose_anchor_value`" above, one level down. There the pass-through tail
was the hazard; here it is a SECOND transport law written for a value that already
had one. When a port carries a value the consumer can re-derive from, carry the
value — a derived quantity plus its own transport rule is a law that has to be
kept in step by hand, and it will not be.

The differential that catches it is `rust/aitna-core/tests/region_port_transport.rs`
paired with `test_region_port_transport_across_instance`
(`aitna/bpy/test_eval.py`): the same reference-minted vectors on both sides, over a
translated, a rotated, a MIRRORED and a stacked pose.

## `JointNode.mount`/`mount_kind` is a SYNTACTIC pattern match on `st.to`, not a
## semantic read of its SORT — wrapping the target in `.normal` nulls it out

Found 2026-08-01, migrating the corpus off bare Frame-target joint pivots (the
pre-flip for the one-seating-law, §F.10). `ir.py`'s `mount`/`mount_kind` fields
exist to give tooling (the IDE) a human-readable label for a joint's `to:`
target — "anchor", "pivot", "frame", "derived-axis", "derived-center",
"surface-sample", "path-sample" — read by INSPECTING THE AST SHAPE of `st.to`
(`isinstance(st.to, A.Name)`, `isinstance(st.to, A.Call)` with head `pivot`/
`frame`, `isinstance(st.to, A.At)` with coord `axis`/`center`, and the same
through one `let`/anchor hop). It is a classifier over source SYNTAX, not over
the evaluated value's tag.

Appending a selector — `to:pin` → `to:pin.normal`, `to:(drum @ axis)` →
`to:(drum @ axis).normal` — wraps `st.to` in an `A.Attr` node the classifier
does not unwrap. `mount`/`mount_kind`/`mount_value`/`mount_basis_u`/
`mount_basis_v`/`mount_*_source_ref` all go to `null`, even though the
target's SORT (Axis, via `frame.normal`/`.up`/`.right` → `("axis", o, n)`,
evaluator.py:290) is exactly what the migration wants, and the joint's actual
`pivot`/`axis` numbers on the wire are byte-identical — confirmed by compiling
every touched corpus asset to IR before and after, modulo `source_ref`s.

The classifier is partial by construction: any `to:` target syntax outside its
pattern list — a raw `let` alias to something other than an anchor/pivot/frame/
At, a computed expression — reads `mount: null` today, silently, across the
corpus.

Basis selectors are handled since the one-seating-law commit: both
classifiers peel `normal`/`axis`/`up`/`right` to the base before they
dispatch (`_mount_base_expr` / `mount_base_expr`).

Closed 2026-08-02: a raw `axis(segment(...))` call — direct (`to:(axis(segment(a,
b)))`) or through one `let` hop (`let ax = axis(segment(a, b)); to:ax`) — now
classifies `mount_kind: "axis"`, matching the `pivot`/`frame` call forms already
handled (`ir.py:1161`/`:1187`, `compile.rs:4000`/`:4045`). `axis` has no dedicated
origin/direction ref fields on the wire (unlike `pivot`'s `mount_origin_*`/
`mount_axis_*` or `frame`'s `mount_origin_*`/`mount_normal_*`/`mount_up_*`) — only
`mount_kind` and `mount_source_ref` populate; the joint's own `pivot`/`axis` fields
already carry the resolved numbers. Measured over the corpus (`aitna/eval/`,
`aitna/assets/lib/`, `aitna/gallery/`, 302 files, every `ShapeDef` at its declared
param defaults): **zero** joints use a raw `axis(...)` call as their `to:` target
today — every corpus `axis(segment(...))` is behind a named `anchor` (already
`mount_kind: "anchor"`). The closure is defensive symmetry with `pivot`/`frame`,
not a corpus fix; `aitna/test_ir.py::test_mount_source_refs` and
`compile.rs::axis_call_joint_mount_classifies` cover it directly since the corpus
does not exercise it.

The census's REAL `mount_kind: null` residue at the time the `axis` case
closed: a `FieldAcc` on a name that is not a basis selector (`.top`, `.track`,
`.tilt_ax`, `.pan_axis`, `.bore`, `.tip`, …) — a face-named PORT read off an
instance or a part, the same mechanism `442f081` taught the EVALUATOR to
resolve but the mount classifier still did not peel; a raw `Name` that
resolves to a whole `Path` (a `travel` joint riding the full rail, not a `@ t`
sample — a different mount shape, not a hop the anchor/pivot/frame/`@`
pattern list was ever meant to cover); and one genuinely computed call
(`Call(head=arc)` in `belt_curve.aitna`, a curve builder, not a mount target
at all).

Closed 2026-08-02 for the FieldAcc-port case: `to:gauge.back` / `to:turret.pan_axis`
— direct or through one `let` hop — now classifies `mount_kind: "port"`, with
`mount` the dotted `"<part>.<field>"` spelling (`ir.py:1191`/`:1163`,
`compile.rs:4067`/`:4019`, both after the basis-selector peel). Measured over
the corpus (`aitna/eval/`, `aitna/assets/lib/`, `aitna/gallery/`, 302 files):
13 joints matched, all direct (no corpus `let`-hop to a port; the `let`-hop
arm is defensive symmetry, covered by a dedicated test on each front end, same
posture as the `axis`-call closure above). `mount_source_ref` is deliberately
the JOINT's own `to:` ref in both arms, not the port's declaration inside the
sub-shape's own file — chasing a cross-file/cross-shape declaration ref would
put a second, harder-to-verify resolution path on the `ir_equiv` byte-identity
gate for a metadata-only fix; `mirror_scan_rig` and 4 other files this
affected carry no `ir_wire_postfreeze` golden, so the only golden this moved
is `parts_drawer.ir.json` (`mount`/`mount_kind`/`mount_source_ref` only, zero
geometry/pose movement — `rigmath_golden.json` untouched). The remaining
`Path`-mount and computed-call residue above is still the boundary as
DESIGNED, not as debt — see the next paragraph.

The boundary as DESIGNED, not as debt: a computed target — an arithmetic
sample coordinate (`rail @ (0.1 + 0.1)`), an expression that is not a name, a
call, or an `@`-sample — has no source-level mount name. `mount_kind: null`
is the correct answer for it, not a gap to close.

## `aitna/test_ir.py`'s `_INLINE_MOUNT` (and siblings) is PRE-freeze source fed to
## the POST-freeze parser — a silent, standing parse error, not a passing test

Found 2026-08-02, adding a port-mount case to `test_mount_source_refs`. That
function's fixture, `_INLINE_MOUNT`, uses bare-juxtaposition calls
(`cube 1`, `cyl 0.2 0.1`, `axis (segment (0, 0, 0) (0, 0, 1))`) — the
PRE-freeze dialect — but `test_ir.py` imports `parse` from
`aitna.parser_postfreeze` (TECH_DEBT.md's S1/S3 migration moved it off the
pre-freeze `aitna.parser` at some point after the fixture was authored). Fed
through the post-freeze parser, `parse(_INLINE_MOUNT)` raises `ParseError:
unexpected '1': arguments go in parentheses` on the FIRST bare call — on `HEAD`,
with no other changes in the tree.

This has been silent because `main()`'s test list runs `test_stable_ids` THREE
entries before `test_mount_source_refs`, and `test_stable_ids` has its OWN,
unrelated pre-freeze fixture that throws the same way — so `python3 -m
aitna.test_ir` has been dying before it ever reaches `test_mount_source_refs`,
and every assertion in that function (11 mount-kind cases: pivot/frame/path-
sample/surface-sample/derived-axis/anchor/axis, direct and `let`-aliased) has
been DEAD CODE, not a passing gate. `_INLINE_PART_PLACEMENT` and the other
`_INLINE_PART_*` fixtures a few hundred lines below use the same pre-freeze
juxtaposition style and are suspect for the same reason — not individually
confirmed here, out of scope for a mount-classifier change.

Not fixed here: migrating `_INLINE_MOUNT` (and `test_stable_ids`'s fixture,
and any sibling `_INLINE_PART_*` fixture) to post-freeze syntax is a
same-shape mechanical fix but touches a test function this task has no reason
to be inside. The new port-mount case instead landed in a dedicated,
POST-freeze-valid fixture (`_INLINE_PORT_MOUNT` / `test_face_named_port_mount`,
registered in `main()`), so it is actually exercised. Whoever migrates
`_INLINE_MOUNT` should fold `test_face_named_port_mount`'s cases back in and
delete the standalone fixture.

## A STRICT bracket test in a safeguarded Newton DESTROYS the converged iterate

Found 2026-08-02, building the exact arc-length inversion for phase D3
(`aitna/bpy/curve.py::piece_invert`, spec §3.7.1). The iteration is a textbook
safeguarded Newton: keep a bracket `[lo, hi]`, take the Newton step, and fall
back to a bisection step when the candidate leaves the bracket. It ran a FIXED
count of steps with no early exit — the style this repo uses for a normative
numerical law, so the result is a pure function of the source.

The first version wrote the guard as `if not (lo < nt < hi): nt = (lo+hi)/2`.
That is wrong, and it is wrong in the most misleading way: the iteration
CONVERGES and then walks away from the answer.

The mechanism. Once Newton reaches the root, `f` is exactly `0.0`, so the next
candidate `nt = t - f/d` EQUALS `t`. But the bracket update ran first and set
`lo = t` (or `hi = t`) on that same step. A strict test therefore rejects the
converged candidate, bisection throws the iterate to the middle of a bracket
that is still wide on one side, and the remaining fixed-count steps wander
around the root without ever re-converging. Measured over the 107 cubic pieces
the corpus evaluates: the worst relative residual was **2e-2** — from a routine
that reached **1e-16** at step 4 and then lost it. The convergence profile is
the tell: the residual halved per step (bisection) instead of squaring
(Newton), which reads as "Newton is not engaging" and sends you hunting in the
derivative, the quadrature and the bracket direction — everywhere except the
comparison operator.

The fix is one character class: `if not (lo <= nt <= hi)`. Non-strict still
guarantees the candidate stays inside the bracket, which is the safeguard's
only job, and it makes the converged point a FIXED POINT of the iteration — so
running out the remaining steps costs nothing and no early exit is needed. A
NaN candidate still fails the test in both spellings and falls to bisection.

The general rule: when a fixed-count iteration has no early exit, its fixed
point must be STABLE under the update. A guard that treats "did not move" as
"failed to move" turns convergence into divergence, and it only shows up on
the inputs that converge FAST — the easy cases, which is why a smoke test on
one curve passes.

## "A positive-length run in a band" is not a resolution-invariant coincidence test

Found 2026-08-02, rewriting the §3.9 footprint relation on closed form (plan
D6). The sampled classifier walked each mark outline at 24 points, scored each
point against the other footprint (+1 inside, −1 outside, 0 within the
coincidence band `m`), and called the pair COINCIDENT on a run of ≥2 adjacent
zeros. Its docstring said the run measures "a positive-length stretch of one
outline running within the band of the other".

It does not, and the exact reading is worse than the sampled one. The band has
positive WIDTH, so an outline that crosses the other TRANSVERSALLY at angle φ
also spends a positive length inside it — `2m/sin φ`. Take the sample count to
infinity and every straddle becomes coincident. What the 24-point walk really
tested was "the stretch is long compared to the perimeter over 24", which is
the sample count wearing a geometric disguise — and it misfires both ways
(FINDINGS r34: a crossing that landed on a perimeter sample was refused as
coincident).

A length threshold does not rescue it. A crossing at angle φ runs `2m/sin φ`
inside the band, so "longer than `c·m`" IS "shallower than `arcsin(2/c)`" — the
threshold is an angle constant with no geometric origin. The constant-free
limit of that family is the criterion we took: the two outlines run together
when one stays within the band of the other along the WHOLE stretch over which
the two pair up. For two edges the pairing stretch is the overlap of their
projections, and the offset across it is affine, so the two ends of the stretch
bound it — exact, and it admits the near-parallel pair (offset within `m` but
not algebraically parallel) that an exact-parallelism test would miss.

The second landmine sits in the reduction that makes any of this 2-D. Two
footprints on one flat face have BIT-EQUAL normals — the chart hands back the
same floats — so `n_a == n_b` componentwise is a sound exact test with no
epsilon. The plane OFFSET is not: `(o_a − o_b)·n` is a dot product of three
rounded products and lands on ~1e-17, not on 0. Testing the offset for exact
zero rejected every manufactured frame in `fuzz.relief_relation_audit` (473 of
800 configs misclassified) while passing all 730 corpus pairs, whose origins
happen to come off one plane exactly. Gate on the normals alone; carry the
offset as the constant plane height it is, and compare it against `ztol` — the
slack the footprint already publishes for exactly this question.

## `circle` and `arc` mint the SAME piece kind at DIFFERENT sample counts

Found 2026-08-02 designing D4's canonical sampler (the wire carries pieces, so a
reader with no source must reproduce the polyline from the pieces alone). The
count per piece looked kind-keyed — 1 for a `Line`, 8 for a `QuadBez`, 10 for a
`Cubic` — until the `Arc` case. `circle` and the `disc` rim sample at 48;
`arc` and the `sector` rim sample at `pathmath.ARC_STEPS = 24`. All four mint a
`geo.Arc`, so KIND does not decide the count.

The discriminator that works is the ANGULAR SPAN: a full turn is 48, anything
else 24. It is exact — `|a1 − a0| == 2·math.pi` with no tolerance — because
every full-turn minting site writes that literal (`TAU` in `_call_circle`,
`2 * math.pi` in `_prim_rim_pieces`). Measured over the corpus (434 spine reads,
25 travel rails): the law reproduces the constructor's own `pts` bit-for-bit in
every case.

The hole it leaves is real and worth knowing: `arc(c, r, 0, 2*pi)` mints a
full-turn `Arc` that the VALUE samples at 24 and the canonical law would sample
at 48. No corpus program writes it, and a full turn spelled as an `arc` is a
`circle` said the long way, so nothing is wrong today. The moment the counts
become a resolution knob (D5) the ambiguity disappears with them. Until then, do
not "simplify" the canonical count to a kind lookup — it silently re-tessellates
every circle rail, and the coherence suite is what catches you.

## Sampling then transforming is not transforming then sampling — measure it

Found 2026-08-02, D4. The wire is WORLD space, so the travel rail's pieces are
baked at emission: the accumulated matrix goes INTO the pieces, and the reader
samples them directly. The pre-D4 wire did the opposite — `_geo_path_pts`
sampled the LOCAL pieces and pushed each point through the matrix, one `Xf`
level at a time. In floats those two orders are not the same operation, and D4's
whole claim is that the realized geometry does not move by one bit.

They do agree here, and it was measured before it was assumed: 434 spine reads
and 25 travel rails across 294 corpus files, bit-equal under both orders. Two
things make it work. The bake writes an `Arc`'s new basis as `M·û / s` with
`s = |M·û|`, so a rotation leaves `radius` untouched instead of round-tripping it
through a scale. And directions transform as tip minus origin, the same spelling
the point-by-point path used, rather than through a linear-part shortcut.

Do not take the agreement as a theorem. It is a measurement over the transforms
the corpus actually applies to a rail — identity and similarity, never a shear.
The check that guards it is `check_path_migration` in
`test_ir_wire_postfreeze.py`, which holds every pre-D4 polyline and compares the
canonical sampling of the new pieces to it, bit for bit.

## `eval_shape`/`eval_rig` must NOT go through `eval_assembly` — it stamps a process-global

Found 2026-08-02 (eval r45 find 1, `gauge_pod.aitna`). `eval_assembly` is the ONE
function that writes the process-global `EVAL_FINISHES` sink
(`EVAL_FINISHES[:] = graph.assembly_finishes`, `evaluator.py`); `render.py`'s
`build()` reads that global right after calling it at the TOP level. `eval_shape`
and `eval_rig` used to be one-line wrappers around `eval_assembly` that discarded
the finishes it returned — looking harmless, since neither claims to touch
appearance.

Both are also called for an INNER, geometry-only re-evaluation: `_eval_subshape_
value` (the instanced sub-shape harvester) calls `eval_shape(sub, …)` and
`eval_rig(sub, …)` to get a sub-shape's OWN parts/rig, and this runs INSIDE
`eval_materials`' own seat-matrix recompute (`_full_assembly_graph(seed_own_
finishes=False).world_attach_mats`, gated on the outer shape having an `attach`).
Going through `eval_assembly` there re-stamped the global with the INNER
sub-shape's un-namespaced finishes (`housing_body`, not `gauge__housing_body`),
clobbering the OUTER, already-correct manifest `build()` had just set. Every
finish on an instanced, jointed-or-plain part inside an ATTACHED sub-shape then
missed its real (namespaced) object at apply time — `! finish: 'housing_body' is
not a part`, printed as if the target were a typo, though the manifest built at
the top level was already right.

The fix: `eval_shape`/`eval_rig` call `_full_assembly_graph` directly and read
the ONE field each needs (`assembly_parts` / `assembly_joints`+`assembly_part_
owner`) — `EVAL_FINISHES` is `eval_assembly`'s to write, once, at the top of
`build()`, never from a nested re-evaluation. Grep before adding a NEW top-level
`eval_assembly` call site: if it can be reached while `build()` is still holding
an outer manifest it hasn't read yet, it needs the same bypass.

## A `planar`/`cap` finish PROPAGATED from an instanced sub-shape needs the INSTANCE's seat composed too

Found 2026-08-02, same bug. `eval_materials`' own seat composition
(`_seat_plane`) only fires for a `finish` statement written directly in the
SEATING shape's own body — it walks `sd.body`, and a sub-shape's `finish dial_
face with:…` is not in `gauge_pod`'s body, it is PROPAGATED up through `_propagated_
finishes`/`_ns_finish` at harvest time. A `planar on P`/`cap on P` selector
freezes P's (point, outward-normal) at EVAL time, in the sub-shape's OWN pre-seat
frame — `dial_housing` has no idea its `gauge` instance will later be `attach`ed
to `boiler_wall`. The harvest bakes that instance's WORLD seat into its
GEOMETRY (`_apply_mat`, next to `world_attach_mats`), but nothing moved the
finish's already-frozen plane with it, so the region matched zero realized faces
(W-FINISH-EMPTY) once the naming bug above was fixed and the finish could finally
reach its target object.

Fixed by `_seat_finish_region` (`evaluator.py`, next to `_seat_plane`): at the
SAME harvest point that namespaces a propagated finish (`_ns_finish`), also
compose `graph.world_attach_mats.get(st_name)` — the identical matrix `_apply_
mat` already baked into the instance's geometry — into any `planarplane`/
`capplanes` region's point/normal. A `side`/`lateral`/`tubular`/`normal`/
`provenance`/`whole` region needs no such fix: those resolve against the
REALIZED (already-seated) mesh at APPLY time in `render.py`, not against a
frozen analytic plane.

## A bare `on`/`from` clause after a PAREN call corrupts a LATER bare clause elsewhere in the file

Found 2026-08-02 while writing the regression test for the two entries above —
NOT fixed here (parser.py/parser_postfreeze.py are outside this slice's file
fence). `finish (faces from X normal:N) with:m` (the bare bare-clause narrowing
spelling `RESEARCH.md`'s panel/inset entry recommends) fails to parse with
`unexpected 'normal:': arguments go in parentheses` whenever the SAME file ALSO
has a `surface`/`anchor` statement of the shape `<selector>(…) on <part>` (a
PARENTHESIZED selector call followed by a bare `on` clause) ANYWHERE — same
shape or a different one, before or after. Order does not matter; only
co-occurrence does. Minimal repro: two shapes, each with exactly one `on` clause
of that shape, is enough (`aitna/bpy/test_geo.py`'s new `test_subshape_finish_
names_and_seat` hit this while drafting and worked around it by keeping every
selector's operand un-parenthesized before the trailing clause, e.g. `faces from
housing_body(normal:(0,0,1))` instead of `faces from housing_body normal:
(0,0,1))` — same AST (`clause_expr["from"]` is a `Call` with `named["normal"]`
either way), parses clean). Also: `part p = cyl 0.05 0.02` (bare positional
args, the retired pre-freeze juxtaposition spelling) silently routes the WHOLE
file through the pre-freeze parser fallback in `parse_any`, which has its own,
different version of this same cross-statement corruption — write every prim
call parenthesized (`cyl(radius:…, height:…)`) to stay on the post-freeze
parser and sidestep both. Worth a dedicated parser bisection; not attempted
here.

**Superseded 2026-08-02 (same day) — the bisection ran, and there was no
parser bug. See the next entry.**

## The "cross-statement parse corruption" was the pre-freeze fallback — no parser was ever non-local

Diagnosed 2026-08-02, closing the entry above. The bisection took three
measurements and the mystery collapsed:

1. `finish (faces from body normal:(0,0,1)) with:m` fails the POST-freeze
   parser even ALONE — bare `normal:` after a complete operand is
   juxtaposition, rejected by the freeze BY DESIGN. It was never post-freeze
   grammar.
2. `surface top = planar(…) on body` fails the PRE-freeze parser even alone —
   pre-freeze has no paren-call-then-bare-`on` shape.
3. A file with both is in NEITHER dialect. Both parsers reject it, and
   `parse_any` (the migration shim) surfaced whichever diagnosis got further.

So the "corruption" was an illusion of the SHIM: it accepted the UNION of the
two dialects, decided per file. A file that secretly parsed as pre-freeze
flipped to an error when one post-freeze-only statement joined it — non-local
behavior, but the non-locality lived in the router, not in any parser. Every
post-freeze parser (RD, PEG, Rust) is local and correct, and the equivalence
harness proved exactly that. The harness never caught the union language
because it never runs the shim: `oracle.py` and `same_source_equiv` compare
PARSERS, and no comparison can prove a router equivalent to a parser whose
language it widens.

Three lessons. First: when a parse error moves under a distant edit, suspect
the DISPATCH layer before the parser — a correct parser cannot act at a
distance through a fresh `Parser(lex(src))`. Second: a compatibility shim that
accepts a union language re-creates the ambiguity a grammar freeze exists to
end, and it sits outside every conformance perimeter unless it is put inside
one. Third: a doc that recommends a spelling is part of the language surface —
this trap was armed by a RESEARCH entry recommending a spelling only the shim
could parse (fixed in the panel/inset entry above). The shim is deleted
(DECISIONS, "The pre-freeze fallback is removed"); the legacy spelling now
fails everywhere with the juxtaposition steer, which names the fix.

## A seat ray on a surface of revolution crosses a CONVEX meridian twice

Found 2026-08-02 building the seat inset's tier 2 (opsem §5.4). The scheme casts
a ray from a corner of the seating face along `−n̂` and finds where it meets the
host, by bisection on the meridian piece's own parameter. The gate ahead of it
makes the window convex-monotone, which reads like a guarantee of ONE root — and
that reasoning is wrong. The ray is a 3-D line, not a line in the meridian
half-plane: revolved about the axis it sweeps a HYPERBOLOID, and a hyperbola
meets a convex meridian TWICE. A single sign test over the whole bracket then
sees the same sign at both ends and reports NO HIT, so the corner drops as if it
overhung the host.

The failure is silent and it is not small. On `revolve_seat_probe`'s vase two of
the four corners dropped, and the inset came out 1.5e-4 low — a wrong seat that
no test would have called wrong, because both numbers look plausible. What
caught it was an independent brute-force ray march on the revolved surface, not
a review of the derivation.

The fix is in the spec, not only in the code: the bracket SPLITS into `K = 16`
equal sub-brackets before any bisection, and every sub-bracket with a sign
change yields a root. `K` is normative for the same reason `N = 64` is — two
front ends must pick the same roots.

**Superseded 2026-08-02 (same day): the fixed `K` fell to the same attack one
level up — see the next entry. The spec now isolates roots exactly.**

## NO fixed sub-bracket count survives a steep meridian — the root pair collapses without bound

Found 2026-08-02, probing `K = 16` before its planned ratification. The entry
above separates the hyperbola's root pair with a fixed split, and the fixture
suite pinned it as converged ("the value does not move at 256 splits"). Both
statements hold ONLY on the fixtures. The pair's separation in the piece
parameter shrinks as the smooth meridian steepens: the ray's two hyperboloid
branches cross a near-vertical meridian at nearly the same height. The
separation goes to zero continuously, so for EVERY fixed `K` a legal,
gate-passing seat exists whose pair sits inside one sub-bracket — and the sign
test reads the pair as none.

Measured on 20,000 random gate-passing Cubic seats (probe scripts, session
scratchpad): 2.8% of seats with a non-zero true inset disagreed at `K = 16`;
the worst lost the WHOLE inset, 0.311 on a host of radius 0.37, still wrong at
`K = 64`. Scaling that meridian's `z` coefficients by 16 defeats `K = 1024`.
The vulnerable region is ordinary geometry: a near-cylindrical smooth profile
(a vase wall) with a wide or rolled seat. The fixtures never entered it — they
all seat with `e = identity` and small windows, and the corpus holds zero
tier-2 seats.

Three lessons. First: "converged on the fixtures" is not "converged" — the
adversarial sweep took minutes and found what the fixture suite structurally
could not. Second: a constant whose correctness depends on a separation the
input controls is not ratifiable; the constant must be replaced, not enlarged.
Third: the replacement was already latent — the residual times `d_Z²` is a
polynomial (degree ≤ 6), and derivative-chain isolation makes the sign test
COMPLETE at a cost bounded by the degree. The hybrid in opsem §5.4 (polynomial
for topology, raw residual for value) reproduced every pinned float bit-for-bit
while fixing every miss, at parity cost (5.9 vs 5.7 ms/inset).

## `tan(θ/2)` at a pole is a big float, not `±∞` — never bracket a tan-half branch at the pole

Found 2026-08-02 by the implementation agent's randomized Arc cross-check,
before the isolation scheme landed. The `Arc` residual isolates in
`u = tan(θ/2)`. The first design split the `θ` window at each odd multiple of
`π` and bracketed each branch between the images of its ends. That fails in
float: `math.tan` at the pole returns `≈1.6e16`, not `±∞`, so the "open" end of
the branch gets a huge FINITE bound on the WRONG side of the pole, and the
roots unwrap onto the wrong turn. Measured: 55 of 99 pole-crossing arc windows
wrong, worst losing the whole inset — WORSE there than the fixed `K = 16` it
replaced (0 of 99). Windows away from a pole: 0 of 861 wrong, which is why the
Cubic/QuadBez sweeps never saw it.

The fix is to never bracket a pole at all: isolate the degree-4 row once over
its Cauchy root bound `[−M, M]` and map each root onto every whole turn the
window reaches (the residual is `2π`-periodic in `θ`). Normative in opsem §5.4.
Measured on the same adversarial set: 0 of 441 wrong. The lesson generalizes:
a change of variable with a pole must not let the pole's FLOAT image become an
interval end — bound the variable by the polynomial's own root bound, which no
pole can inflate.

Same slice. Tier 2 needs the profile's pieces to BE the meridian, which holds
only where the profile lies in one axial half-plane: `Φ(x, y, z) =
(hypot(x, y), z)` takes a `Line` off that plane to a HYPERBOLA in `(r, z)`, and
no piece kind holds one. The gate has to be exact (no epsilon), so it accepts
only the `+x` half of the `xz` plane, where `r = x` with no arithmetic at all.

That is not the narrow case it looks like. The cheatsheet already teaches a
revolve profile as "a path of `(radius, 0, height)` points in the XZ plane", and
all 4 `revolve` shell charts in the 292-file corpus pass the gate exactly. The
spelling it DOES cost is `arc((cx,cy,cz), radius, a0, a1) |> rotx(pi/2)`: a Path
prim is born in the XY plane, and `cos(pi/2)` is `6.1e-17`, not `0`, so the
rotated coefficients miss the gate and the host declines to §E. A profile that
"is obviously planar" is not exactly planar, and an exact gate is allowed to say
so.

## `cargo build -p aitna-core` without `--features serde` does not compile

Measured 2026-08-02 at commit `287341c`, and it PREDATES that commit — nothing
in the seating work touched it. `rigmath.rs` gained `Joint::path_pieces:
Option<Vec<crate::geo::Piece>>` and a `crate::curve::sample_pieces` call with
wire 3.0 (`4b5cff9`), but `geo` and `curve` are `#[cfg(feature = "serde")]`
while `rigmath` is not. The lean build therefore fails on two `E0433`s. Nothing
catches it: `cargo test` unifies the feature in through the self dev-dependency,
so every suite is green. The Cargo.toml comment still claims the default build
"proves the front end stands alone" — it does not, today. Fixing it means
gating the field and its readers, which is a change to a public struct; left
alone here deliberately, and recorded so the next reader does not re-measure it.

**Superseded 2026-08-02: the tier is deleted, not fixed** — serde is a
required dependency and every gate is stripped, including the test-file
`#![cfg]`s that would otherwise have silently skipped whole suites
(DECISIONS, "The lean build tier is retired").

## `-0.0 or 0.0` is `0.0` — a Python truthiness quirk that normalizes negative zero on the wire

`ir.py:1122` reads a joint's actuated DOF as `float(j.get("dof_value", 0.0) or
0.0)`. The `or` looks like a `None` guard. It is also a SIGN filter: Python
reads `-0.0` as falsy, so a negative-zero DOF value reaches the wire as `+0.0`.

`spaceship_patrol` proves it. `part gun = turret.cannon(yaw: -scan, …)` at the
default `scan = 0` binds `yaw = -0.0`, and the reference emits
`joints[2].rest = 0.0`. A port that assigns the value straight through emits
`-0.0`, and `ir_equiv` reports a structural FAIL on one float.

The rule for any port: a falsy-value `or` in the reference is a semantic
predicate, never a null coalesce. Read what Python calls falsy — `0`, `0.0`,
`-0.0`, `""`, `[]`, `{}` — before you transcribe it as `unwrap_or`.
`rust/aitna-core/src/compile.rs::emit_joint` carries the explicit zero test.

## A selector on an INSTANCE part needs the instance bound as a value, not just harvested

`cap on <instance part>` must reach the reference's own E-CAP steer ("`cap`
cannot reach inside a sub-shape INSTANCE — … use `to:<part>.top`",
`chart.py:993`). The reference gets there for free: `_eval_assembly_graph`
binds EVERY part's value into `env.cache`, an instance included, so the
selector charts a `G.Group` and the chart refuses it by kind.

The Rust port carries a harvested instance STRUCTURALLY — its members live
under `::` ids and no value is bound — so `cap on pedestal` failed one layer
earlier, on "unsupported head 'pedestal_base'", and `relay_mast_kit` reported
a skip the reference never emits. The fix binds an empty `Geo::Group` for the
boundary (`compile.rs`, the part loop) and adds the `Group` arm to
`chart::cap_on_solid`. Read the lesson generally: when this port replaces a
VALUE with structure, every diagnostic that dispatches on that value's KIND
has to be re-supplied, or an honest error degrades into a wrong one.

## `hypot` is the ONE transcendental that must NOT go through `libm` — CPython's is correctly rounded and libm's is not

Ruling Q-e routes every transcendental in both front ends through the `libm`
crate's algorithms (`aitna/fmath.py`, `libm::sin` and its siblings), because
CPython's `math` delegates to the platform libm and therefore cannot be
normative. `hypot` and `dist` are the exception, and the exception is not a
matter of taste.

CPython computes `math.hypot` / `math.dist` with `vector_norm`
(`Modules/mathmodule.c`): a double-length accumulator, a power-of-two scale from
`frexp`, and a final Newton correction. The result is CORRECTLY ROUNDED. The
`libm` crate's `hypot` is the msun algorithm, which is not. Routing `hypot`
through `libm` would therefore make the answer WORSE and would move a value the
repo already pins — `rust/aitna-core/src/vecnorm.rs` ports CPython's
`vector_norm` for exactly this reason and gates it on 51 hardcoded CPython bit
patterns.

So the rule has two halves, and both are load-bearing:

- Python keeps `math.hypot` / `math.dist`. `aitna/fmath.py` does not define
  them, on purpose; its module docstring says why.
- Rust must call `vecnorm::hypot2` / `dist2`, NEVER `f64::hypot`.

The second half is not yet complete. `f64::hypot` still stands at
`relief.rs:470/471/482/489/553/556/617/659`, `sem.rs:5016`, `seat.rs:680` and
`chart.rs:579`, each mirroring a `math.hypot` call in the reference. Those sites
are a latent Python/Rust divergence of up to one ULP on about 0.6% of inputs;
`ir_equiv` is green today because no corpus input has landed on a differing
pair. Close them by pointing each at `vecnorm`, not by adding a tolerance.

## A one-ULP change to a libm polynomial's TAIL coefficient cannot be detected by any output probe — measure a gate's sensitivity, do not assume it

`aitna/golden/fmath_golden.json` gates `aitna/fmath.py` against the `libm`
crate bit for bit. The obvious sabotage test — move one constant by one ULP and
watch the probe redden — passes for some constants and CANNOT pass for others,
and the difference is arithmetic, not a gap in the case list.

`k_sin`'s `S6` multiplies `x^13`. Its term already sits about 40 binary places
below the leading term, so a last-bit change to `S6` perturbs `sin(x)` by
roughly `2^-92` relative: far under the rounding of the returned double. The
same holds for `S3..S6`, `C3..C6`, `AT[3..10]`, `T[4..12]`, the `pi/2` tail
terms and the inexact-flag epsilons — 54 of the 87 constants and table entries
in the port. No input exists that separates them.

The remaining 35 ARE detectable, and the golden now carries a searched WITNESS
input for each one (`why: "witness for <name>"`): perturb that constant by one
ULP and that exact case fails. Two of them only appear at the argument-reduction
rounding boundary — `_INV_PIO2` and `_TO_INT` need an argument near
`(k + 1/2)·π/2`, which a uniform random sweep does not find. They were found by
searching that boundary on purpose.

The lesson generalizes past this file: a golden's case count says nothing about
its teeth. Perturb what the golden is supposed to protect, one item at a time,
and record what the probe does NOT see. For the 54 undetectable constants the
correctness argument rests on transcription — every constant in `fmath.py` is
spelled with `float.fromhex` and checked against the crate's own bit pattern —
not on the probe.

## Blender's EXACT boolean is NONDETERMINISTIC on a tangent union — the mesh differential's integer metrics see it, the float ones do not

**Corrected 2027-01-01.** The solver gives other last digits in each run, and that is all. The change of `closed` and
`euler` came from our own cleanup after the union: `remove_doubles` tore the mesh in some runs. With `_weld_near`
30 tanks of 30 are closed, with 1392 triangles and euler 2. The rule below stays true for the last digits.

Found while baking the first `mesh_equiv` golden set (`grammar_freeze/mesh_equiv.py`,
2026-08-03). Three bakes of `aitna/eval/programs/fuel_depot.aitna` in a row, same
process, same source, same Blender 5.2.0 LTS, gave part `tank_left` **1390, then
1392, then 1390 triangles**, and `closed` **False, True, False**. Worse, `tank_left`
and `tank_right` disagreed WITHIN one bake, although the source builds both from one
`let` and only translates them.

The source is `tank_capsule = tank_body ∪ tank_cap_pos ∪ tank_cap_neg` — a cylinder
unioned with two caps that are EXACTLY tangent at its ends. That is the
near-degenerate boolean class this file already records for Blender's EXACT solver.

Three things to take from it:

* **The float metrics are stable; the integers are not.** Volume moved by 3e-5
  RELATIVE across those bakes, which is inside `mesh_equiv`'s 1e-4 volume
  tolerance, and AABB and the sampled probe distances did not move at all. Only
  `closed` and `euler` flipped, because an integer has no tolerance to absorb a
  changed vertex identification. Any differential that gates exact topology on a
  Blender-baked golden must expect this, and must name the parts rather than
  loosen a tolerance that is doing its job.
* **Do not "fix" it with a wider weld epsilon.** The triangle COUNT changes, so
  the solver really did produce a different mesh. No welding tolerance recovers a
  triangle that is not there.
* **It is evidence for the ratified kernel swap, not against the gate.**
  `DECISIONS.md` "Geometry backend: a MESH kernel" chose `manifold` partly for
  deterministic, manifold-guaranteed output on exactly these inputs. This is a
  measured instance of the reference failing where the replacement promises not
  to. `mesh_equiv`'s `REFERENCE_UNSTABLE` pins the two parts with this reason and
  excuses ONLY their integer metrics; when the port lands, re-measure and delete
  the pin if it is no longer needed.

## `create_cone` and `create_uvsphere` step CLOCKWISE around a ring; `create_circle` steps COUNTER-clockwise

Measured on Blender 5.2.0 LTS while porting `realize.py::_bm_prim` to
`rust/aitna-core/src/realize.rs` (2026-08-03). All three operators start their
ring at **+Y** (angle π/2), and then they disagree:

* `bmesh.ops.create_cone` — vertex k at `π/2 − 2πk/n`. Segment 6 gives
  `(0, 1)`, `(0.866, 0.5)`, `(0.866, −0.5)`, … — clockwise seen from +Z.
* `bmesh.ops.create_uvsphere` — the same clockwise law around each latitude
  ring.
* `bmesh.ops.create_circle` — vertex k at `π/2 + 2πk/n`. Segment 5 gives
  `(0, 1)`, `(−0.951, 0.309)`, … — counter-clockwise.

`cyl`, `cone`, `prism` and `sphere` therefore carry the OPPOSITE ring phase from
`disc` and `ngon`, although the reference builds them a few lines apart. The
phase is observable: it fixes where each facet seam lands, so it moves the AABB
and the sampled surface distances the ε mesh differential gates. A port that
picks one direction for all of them fails `mesh_equiv` on every `disc`, or on
every `cyl`, depending on which way it guessed.

`ngon` and `prism` take only the topology from the operators since 2026-12-31. Their corners come
from `polygon_corners` (`_polygon_locals` in `realize.py`).

Do not derive this from the source; it is operator behavior. Re-measure by
dumping `bm.verts` for a small segment count if Blender's version changes.

## A revolved solid winds OUTWARD, like every other arm — the lathe orients a closed result by signed volume (2026-10-21)

This entry replaces an older one that ruled the opposite. The older entry said
the `Revolve` arm of `realize.py` keeps the winding of the Blender `SCREW`
modifier, that this winding is INWARD for a meridian traced bottom-outward-up,
and that the goldens must record the negative volume. Alex overturned that rule
on 2026-10-21. A closed solid winds outward in every arm, as the spec requires
(`spec/aitna_operational_semantics.md`, `OneSided` and the right-hand rule).

**Why the old rule existed.** The mesh differential grades the port against the
goldens. The reference lathe never recalculated normals, so the port copied the
inward winding to match. Copying a defect to keep a gate green is the wrong
direction. The consumers that read winding then inherited the defect. The GLB
writer copies the winding and marks no material `doubleSided`, so a glTF viewer
culled the outer surface of `rusted_oil_drum::body` (volume −0.2304).

**The rule now.** Both realizers orient a CLOSED lathe by the sign of its
divergence-theorem volume: `realize.py::_orient_lathe` and
`realize::bm_revolve` (through `is_closed_surface` and `Mesh::orient_outward`)
flip every face when the volume is negative. The test does not depend on the
meridian direction or the rotation sense, so it holds for `+tau`, `-tau`, a
meridian traced downward, a filled profile and a capped sector. It is a global
flip, not `recalc_face_normals`, so a cavity island keeps its relative sign
(see the island entry below). "Closed" means every edge that carries a face
carries exactly two. A wire edge (a meridian edge ON the axis) does not count.

**An OPEN lathe winds to the spec FRONT.** A sheet that stays open has the front
`∂p₁ × ∂p₂` (op-sem §3.4): `p₁` is the sweep angle, right-hand about +Z, and `p₂`
is the meridian parameter, so the front is `θ̂ × ∂meridian` whatever the sign of
`angle`. An upward meridian faces outward. A downward meridian faces inward and
up, which is the interior of a bowl traced rim to floor. Measured on Blender 5.2:
`SCREW` winds a NEGATIVE angle that way and a POSITIVE angle the other way, so
`_orient_lathe` flips an open lathe when `angle > 0`. `bm_revolve` flips the same
case. Alex ruled this on 2026-10-21 (DECISIONS, "A sheet winds to its FRONT").

**A sheet op grows along the front.** `thicken(t)` is `SOLIDIFY` with `offset = 1`,
so the slab grows along the face normal, and `offset` of a curved sheet rides the
vertex normal. After this change the normal is the front. A thickened open lathe
that grew to the old side grows to the other side now. An author who wants the old
side writes a negative value. Four corpus calls did that (TECH_DEBT).

**What depended on the old winding.** Nothing that reads the denotation.
`planar(normal:(0,0,1)) on body` charts the bounding-box face of the host
(`chart.rs::planar_on_solid`), so the bungs of `rusted_oil_drum` do not move.
`facing:inward | outward` on a lathe reads the construction. The goldens that
moved are the metric vectors of the lathed parts: the volume changed sign, and
nothing else changed. The consumers of the OPEN side were the four `thicken`
calls named above.

**How the gate guards it.** `rust/aitna-core/tests/winding_gate.rs` realizes
every corpus part that holds a `Revolve` and fails on a closed part with negative volume. It also
fails if it sees fewer than five closed lathes. `test_closed_solids_wound_outward`
in `aitna/bpy/test_geo.py` builds synthetic lathes in every direction and
sense (closed and open), checks that every facet of an open lathe faces the
spec front, builds every corpus asset that revolves, and scans the Blender
goldens. The Rust unit test `a_lathe_winds_by_the_spec_front_in_every_direction_and_sense`
checks the same in `bm_revolve`. Each check was run with its orientation removed
and failed: the closed checks on the five corpus lathes (`chalice::cup`,
`inner_rib_pipe::pipe_body`, `rusted_oil_drum::body`, `sensor_dome::dome_body`,
`turbine_intake::lip`), the open checks on every positive-angle case.

A second trap sits beside it: `_open_profile_obj` drops a repeated closing point
AND links the wrap edge, so a meridian whose first point equals its last lathes a
CLOSED solid, not a shell. Dropping the point without adding the wrap quad leaves
the body open, which the `closed` metric catches immediately.

## A `travel` joint's REST pose differs between the Blender realizer and `rigmath` — exact sample vs canonical polyline

Two code paths pose a `travel` joint at rest, and they do not agree:

* `render.build_rig` seats the joint's empty at the IR's `pivot` with
  `track_z_y(axis)`. `evaluator.eval_joints` filled that pivot/axis by sampling
  the rail's EXACT curve at the rest fraction.
* `rigmath.joint_local` samples the CANONICAL POLYLINE of spec §3.7.1
  (`curve.sample_pieces` then `pathmath.sample_polyline`) — the chord
  approximation, which is what the runtime animation contract owes.

Measured on `aitna/eval/programs/circle_rail_probe.aitna`, a `circle(0.4)` rail
at t = 0.3: the exact sample is `(−0.1236, 0.3804, 0)`, the polyline sample is
`(−0.1233, 0.3796, 0)`. The gap is 8e-4 — three orders above `mesh_equiv`'s
probe tolerance, so it is the difference between PASS and FAIL on every part a
travel joint carries.

This is not a bug in either function: a chord polyline of a 48-segment circle IS
inscribed, and the runtime contract deliberately pins one sampling law every port
can reproduce. But a REST BAKE graded against the Blender goldens must use the
exact pivot/axis, so `realize::rest_part_worlds` exists beside
`rigmath::part_worlds` and differs from it in exactly this one law. Do not
collapse the two without re-baking, and do not "fix" `rigmath` — its golden
vectors are the published animation contract.

## Sweep-along-`edges` and `bridge` cannot be closed by a triangle-soup port — they read the reference's exact mesh TOPOLOGY

Both were in scope for the pure-math realizer bucket and both are blocked, for
the same structural reason rather than by effort:

* `Sweep` whose rail is an `Edges` value goes through `_raw_segments`, which
  realizes the host solid and reads `bm.edges` — the edge list of Blender's own
  faces. A cylinder's cap is ONE n-gon there and 46 triangles here, so the two
  edge sets are different sets, and the swept tubes cannot agree. The assembly
  that follows (`_assemble_polylines`) then picks `cands[0]` out of a Python
  `set` and iterates `for ek in edges` over another one, so even the reference's
  own traversal order is CPython-iteration-order dependent.
* `Bridge` picks the nearest "usable flat face" PAIR, deletes those two faces and
  bridges the boundary loops. On a triangulated mesh the nearest usable face is a
  triangle, so the hole it opens — and therefore the whole bridged solid — is a
  different body.

`DECISIONS.md` already declares bug-for-bug Blender triangulation a non-goal, and
these two constructs read exactly that. Closing them needs coplanar-region merge
(recover the n-gon faces from the triangle soup) — the same prerequisite the
realizer plan's Part 5a sizes for bevel, and it belongs there, not in the
pure-math bucket. 12 corpus parts wait on it: 10 `Sweep{Edges}`, 2 `Bridge`.

**Closed 2026-08-03 by `region.rs`, with one residual.** The merge recovers the
reference's face set, and `edges.rs` walks it, so 10 of the 12 parts now grade.
The residual is the SPLIT, not the segment set: `_assemble_polylines` picks
`cands[0]` out of a Python `set`, so which maximal polyline a segment lands in
is CPython-iteration-order dependent and a port cannot reproduce it. The port
walks the same adjacency in SORTED order. `edges_probe::conduit` and
`hologram_conduit_cube::conduit` come back with the same swept tubes in a
different number of components, so their integer topology and their end caps
differ.

## Blender's EXACT boolean does not dissolve a COINCIDENT-FACE contact — and whether it does is a floating-point accident

Found while landing the kernel port's boolean leg (Part 6 step 4, 2026-08-03).
This is the sibling of the `fuel_depot` entry above, and it is worse: the
reference is DETERMINISTIC per input here — three independent Blender 5.2 bakes
of `sensor_mast_array`, `gondola_line` and `hangar_lamp` reproduce every
committed golden exactly — but the answer it commits to is an artifact.

Take `a ∪ b` where `a` and `b` share NO volume and meet on a face of positive
area. Manifold dissolves the contact and returns ONE closed solid, which is the
set-theoretic union. Blender's EXACT solver keeps BOTH operand faces and returns
TWO components with the contact face still inside the body. Five corpus parts
show it, each as `components ref=2 cand=1` and `euler ref=4 cand=2`.

The interior wall is measurable, not inferred. `sensor_mast_array::
lower_pod__pan_base` unions a `cyl(0.07, 0.05)` whose top cap sits at local
z = 0.09 with a `cube((0.12, 0.18, 0.05))` whose bottom sits at the same z. Its
golden `probe_dist[60]` is 0.00558710412, and probe 60 lies at world
z = 1.44558716 — 0.00558716 above the contact plane at world z = 1.44. The
golden's probe reads the retained wall, to six figures.

**The decisive evidence that no port-side rule recovers this.** The same source
shape `head` is instantiated twice in `sensor_mast_array`. `upper_pod__head`
bakes to 2 components; `lower_pod__head` bakes to 1. One shape, one boolean
expression, two poses, two different topologies. Whether the solver dissolves the
contact depends on where the operands land in single precision, so no rule stated
in terms of the SOURCE can predict it.

Three consequences:

* A port cannot match this class by construction. The port therefore ships the
  kernel's answer, and `mesh_equiv` reports the five parts (`gondola_line::
  gondola`, `hangar_lamp::arms__{0,1}__arm_assembly`, `sensor_mast_array::
  lower_pod__pan_base`, `sensor_mast_array::upper_pod__head`).
* The divergence is NOT confined to the integer metrics. Two of the five also
  move `probe_dist`, by 0.012 and 0.022, because a probe lands beside the
  retained wall. The `REFERENCE_UNSTABLE` pin as written excuses topology only,
  so it does not cover them as it stands.
* Do not try to reproduce Blender by concatenating the operands when they share
  no volume. That was measured: it fixes `upper_pod__head` and breaks
  `archive_drawers::drawer_{top,middle,bottom}` and `lower_pod__head`, which
  touch in exactly the same way and which Blender DID dissolve.

## `_convex_cell` caps its sections once, after every cut — so every `dist:voronoi` / `dist:poisson` fracture bakes OPEN

`aitna/bpy/realize.py::_convex_cell` bisects the cell box once per Voronoi
bisector with `clear_outer=True`, and then caps the boundary loops ONCE, after
the last cut. From the second plane on, the open sections left by different
planes share cut edges, so `_boundary_loops` returns ONE loop that runs through
several planes and is not planar. The single n-gon it caps that loop with is not
the section of any plane, and the cell is not the convex polytope the function
intends.

The goldens record the consequence. Every `dist:voronoi` and `dist:poisson` part
bakes with `closed = False`, and the volume is far below the truth:
`fracture_probe::tie_down` has kerf 0, so its fragments must tile its
0.6 × 0.4 × 0.3 block exactly — 0.072 — and the golden holds 0.0322. A
first-principles port that clips the polytope's face loops and caps EACH section
as it cuts it gives 0.0720000128, the f32 grid's value for 0.072. The `dist:grid`
parts, which need no clipping, agree with the reference and PASS.

**RESOLVED 2026-08-05.** `_convex_cell` now caps each section inside the
cut loop, and the four fracture goldens are rebaked from the corrected
cells (`tie_down` bakes 0.0720000097 — the exact tiling). The Rust
refusal is deleted; 5 of the 9 parts PASS outright and the residue (two
euler counts, two probe reads, the `cracks` edge-trace) is pinned in
`mesh_equiv.py`'s `_FRACTURE_WAVE` with the measured cause: bisect_plane
leaves construction vertices the exact clipper does not — two correct
constructions of the same cell. The seed generator stays pinned by
`realize.rs::fracture_seeds_match_the_reference`.

## `Mesh::recalc_normals` on an unwelded face soup flips triangles one at a time

`realize.rs::recalc_normals` walks shared EDGES by vertex INDEX. A mesh whose
faces were appended with their own copies of each corner shares no index with its
neighbour, so every triangle is its own connected component — and the pass then
gives each single triangle the outward sign of its own tetrahedron about the
origin, flipping about half of them. The mesh comes out with a consistent-looking
winding per face and no consistent winding at all.

It bit the convex-cell builder: the cells reached the kernel gate as "a directed
edge is used twice" on all seven fracture parts. The rule: build a mesh with
SHARED vertex indices, or weld it, BEFORE calling `recalc_normals` — and where
the winding is already correct by construction, do not call it at all.

## The CSG kernel needs an index-shared mesh, and the port must weld it itself

`manifold-rust`'s `from_mesh_gl` reads adjacency from the triangle INDICES alone
(the `merge_from_vert` / `merge_to_vert` vectors are the only other channel). A
triangle soup whose vertices coincide in POSITION but not in index is
`NotManifold` to it, however watertight it looks. `csg.rs::weld` therefore
interns every vertex at the QUANTIZED f32 position before the import — which is
the right grid, because the crate downcasts to f32 on import regardless. The same
weld is what fuses two f64 values that differ only in their last bits, which is
how a cut point computed along an edge from two different faces reaches the
kernel as one vertex.

## Blender's SOLIDIFY grows a shell OUTWARD at `offset = 1.0` — the reference's own comment says the opposite

`realize.py::_shell` sets `mod.offset = 1.0` and comments "wall goes INWARD from
the original surface". Measured on Blender 5.2, it does not. A cube of side 2
with `thickness = 0.2` comes back with vertices at `±1.0` and `±1.2`: the
original surface becomes the INNER wall and the new wall stands OUTSIDE it. A
flat quad in the XY plane with normal `+Z` and `thickness = 0.5` comes back as
the slab `0 ≤ z ≤ 0.5`, on the `+n̂` side.

So `shell(t)` GROWS a solid by `t` and hollows it to a wall of that thickness; it
does not eat `t` out of the original volume. The goldens record the grown body,
`solidify.rs` reproduces it, and the comment is the only thing that is wrong.
Read the coordinates, not the comment, before you port a modifier.

## Blender's even-thickness SOLIDIFY weights each face by the TURN angle `|π − θ|`, not by the corner angle

`_shell` sets `use_even_offset = True`, which scales each vertex's displacement
so the wall keeps its thickness where faces meet at an angle. The scale is a
WEIGHTED MEAN over the faces `c` at that vertex:

    s = Σ_c w_c · 1/|n̂·f̂_c|  ÷  Σ_c w_c ,   w_c = |π − θ_c|

with `θ_c` the corner's interior angle and `n̂` the corner-angle-weighted vertex
normal. The weight is the TURN angle, not `θ_c`. Every obvious alternative was
measured and is wrong: interior-angle weighting, area weighting, uniform
weighting and inverse-angle weighting miss by 1e-3 to 6e-2 on an irregular
pyramid and on two triangles at a shared edge, where the turn-angle weighting
reproduces all seven measured vertices to six decimal places. A symmetric vertex
(a box corner, a lathe ring) cannot tell the rules apart — every `1/|n̂·f̂_c|` is
equal there and the weights cancel. Fit the rule on an ASYMMETRIC case or you
will pin the wrong one.

Ruling Q-b forbids reading Blender's source, so this rule comes from a probe that
applies the modifier and reads the coordinates back
(`solidify.rs::even_scales`, and the module docstring's measurement list).

## A triangulated cap breaks the even-thickness weight — merge the corners at a vertex BY PLANE

`|π − θ|` is not additive, so a face split into triangles does not carry the face's
weight: an n-gon cap of 48 triangles contributes 48 weights of `π − θᵢ` where the
reference contributes one weight of `π − Σθᵢ`. The port's `Mesh` holds triangles
only, so this is not a corner case — it is every prim cap.

It is a FIRST-order error, not a rounding one, because the cap is the face whose
normal is furthest from the vertex normal. Measured on `cyl(0.12, 0.3) |>
shell(0.01)` at 48 segments: the reference gives `max|x| = 0.130037084`, the
n-gon rule reproduces `0.130037096`, and the same rule over the fan-triangulated
cap gives `0.130220938` — 1.8e-4 out, which the ε gate reports as four FAILing
parts.

`solidify.rs::even_scales` therefore merges the corners at a vertex by PLANE
before it weights them. The merge needs no adjacency walk: two corners at ONE
vertex with the same face normal lie in the same plane, because a plane through a
point with a given normal is unique. The merge reconstructs the reference's face
wherever that face is a maximal planar region — every prim cap, every box side,
every extrusion wall, and every boolean result, since the reference's
`_clean_coincident` runs `dissolve_limit` after each boolean and merges its
coplanar faces itself. It over-merges only where the reference SPLITS a plane
into faces of its own; the `sector` prim's triangle fan is the corpus's one
example.

## The reference's PLANAR boolean gave its flat profile an orientation-dependent winding — the same tile extruded up or down by where it stood (FIXED)

`realize.py::_planar_boolean` rebuilds its result with
`mathutils.geometry.tessellate_polygon` and then calls only `nb.normal_update()`.
That updates the cached normals; it does not make the winding CONSISTENT, and it
does not choose a side. The winding the tessellator returns depends on the
contour's orientation in the world frame — and `realize` bakes the accumulated
transform into the operands BEFORE the boolean, so a rotated copy of one value
can come back wound the other way.

`Extrude` then reads that winding as its direction, because SOLIDIFY sweeps along
the vertex normal. Measured on Blender 5.2, one `sector ∖ disc` profile extruded
by 0.42 and rotated about Z:

    0° → z ∈ [0, 0.42]     45°..180° → z ∈ [−0.42, 0]     225°..315° → z ∈ [0, 0.42]

`cooling_towers`'s `hazard_collar` is 16 rotated copies of one `tile_solid`, and
the reference bakes 8 of them upward and 8 downward — its collar is 0.84 tall
where the program denotes 0.42. The golden records that faithfully, so the two
`hazard_collar` parts FAILED the ε gate against a port whose planar boolean
returns ONE consistently wound region (`csg.rs::planar_boolean`, the ratified
clipper2 route).

**The fix** (2026-08-03, `realize.py::_planar_boolean`) states the law the
tessellator does not: the rebuilt profile is wound to the OPERAND SURFACE'S OWN
normal `n` — the plane normal `_mesh_plane(a)` reads off operand `a` BEFORE the
solidify-and-cut, transform already baked. A rigid transform carries that normal
with the value, so `a ∖ b` faces the way `a` faced, and SOLIDIFY sweeps the same
LOCAL direction at every rotation. The code reverses each rebuilt face whose
normal has a negative dot product with `n`; `normal_update` alone only refreshes
a cache and chooses no side. The probe above now reads `z ∈ [0, 0.42]` at all
eight angles.

Three corpus assets carried the defect, not one. `cooling_towers`'s two
`hazard_collar` parts fell from a 0.84-tall band to the denoted 0.42.
`nautilus_ornament` built chambers 0/1/4/5 below the plane and 2/3/6/7 above it —
the whorl was a broken staircase, and it is now flat. `iris_hatch`'s `blade_ring`
spanned 0.10 for a 0.05 blade. In every case the VOLUME is unchanged and only the
AABB and the sampled distances move, because a flipped slab has the same measure.
That is the signature to look for: a part whose z-extent is 2× its thickness, or
sits on the wrong side of its own base plane, while its volume is right.

## Blender's bevel corner is a MITRE, and the cutter-CSG route's premise is false

The realizer plan's Part 5a recommends bevel by cutter-CSG, "in which corner
miters and termination fall out of the exact boolean". A black-box measurement
of Blender 5.2 refutes that premise, so the port does not take that route.

MEASURED — a size-2 cube, `BEVEL` modifier, width 0.2, segments 1, angle limit
40°: 24 vertices, 26 faces, volume 7.562666716258. The face set is 6 shrunk
squares, 12 chamfer quads and **8 corner TRIANGLES**. The triangle at the corner
`(1,1,1)` is `(0.8,0.8,1) (0.8,1,0.8) (1,0.8,0.8)` — three points, one per
adjacent face, each inset by the width along both of that face's edges.

Now take the cutter that route proposes: per beveled edge, the half-space wedge
between the two face planes, cut off by the chamfer plane. At that corner the
three chamfer planes are `x+y = 2−w`, `y+z = 2−w` and `x+z = 2−w`. Subtracting
their union leaves a solid whose corner is the single POINT where all three
meet, `((2−w)/2, (2−w)/2, (2−w)/2)`. Blender's mitre plane there is
`x+y+z = 3−2w`, and it cuts that point off. The two answers differ by `0.87·w`
along the body diagonal at EVERY corner — three orders over `mesh_equiv`'s
`probe_dist` tolerance of `1e-4 · diag`.

Clipping each wedge at its end vertex does not help: the clipping planes lie
outside the solid, so the result is unchanged. The corner mitre is EXTRA
material removal that no per-edge cutter performs. A cutter route therefore
needs a per-VERTEX cutter as well, and that cutter's geometry IS the corner
polygon — which is the whole of the constructive route. The boolean then adds
kernel risk and buys nothing.

So `bevel.rs` offsets the faces and fills, the way the measurement describes:
each face's boundary vertex moves to the point at perpendicular distance `w`
inside both of its beveled boundary lines, each beveled edge gets a strip, and
each beveled vertex gets the polygon through the corner points around it. The
formula is `X = V + (w/S)(â + b̂)` with `S = n·(â × b̂)`, the SIGNED sine of the
corner's interior angle — signed, so a reflex corner needs no special case.

## A terminating bevel is closed by the STOP POINT on the unbeveled edge

The sibling measurement, and the one that keeps a selective bevel watertight.

MEASURED — the same cube, `bmesh.ops.bevel` on the four edges parallel to Z,
offset 0.2, `offset_type="OFFSET"`, `profile=0.5`, `clamp_overlap=True`: 16
vertices, 10 faces — 8 quads and TWO OCTAGONS. The top face is the octagon
`(±0.8, ±1)`, `(±1, ±0.8)`; there is NO corner face at all.

The reading: at a vertex where a beveled edge terminates, the faces that carry
no beveled edge do not keep the vertex. Each of the two adjacent regions stops
somewhere along their shared unbeveled edge, and the hole runs to the FARTHER of
the two stops; the nearer region extends to it. On the top face both of its own
edges are unbeveled, so its corner becomes the CHORD between the two stop
points, and the corner polygon collapses to two points and emits nothing.

Get this wrong in the obvious way — keep the vertex and emit the corner polygon
anyway — and the corner polygon lands INSIDE the coplanar face it belongs to.
The mesh then carries a doubled sheet: it is not edge-manifold, and the doubled
triangle adds its own `∫z dA` to the divergence volume. The symptom is a bevel
whose volume is right on a cube and wrong on anything selective.

## A bevel's face substitution breaks over a HOLE, and a signed area cannot see it

Root-caused 2026-08-06, on the last non-Fracture leaf defect of the mesh gate
(`mounted_bracket::column`, TODO).

`bevel.rs` re-emits each region's OWN triangles with the corner points
substituted for the boundary vertices. That is sound while the region has ONE
boundary loop. With a hole it is not: the outer boundary moves IN by the width
and the hole boundary moves OUT by it, so a triangle that spanned the gap
between the two can end up over the enlarged hole.

MEASURED — `hw.bolt(0.1, 0.05)`, the hex head unioned with the shank. The
union's underside is a hexagon of circumradius 0.1 with the shank's 48-gon rim
at radius 0.045 as a hole. The kernel triangulates that annulus with an EAR
across three consecutive hexagon corners, and the ear's chord passes 0.05 from
the axis — it clears the rim by 0.005. At `bevel(0.004)` the hexagon corners
move to radius 0.09538 and the chord to 0.04769, while the rim moves out to
0.049. The ear now covers a 1.9e-5 segment of the hole, its chord crosses the
hole's own chamfer strip, and the kernel's input gate refuses the operand:
`boolean operand b self-intersects`.

Do NOT reach for the clamp. The reference does not clamp here: the committed
golden's `column` AABB is `y = ±0.098`, which is `0.1 − w·sin30°` at the FULL
`w = 0.004`. A clamp that avoids the overlap needs `w ≤ 0.00317` and moves that
AABB by 4.2e-4 — seven times the gate's own `1e-4 · diag` tolerance. The clamp
would turn a SKIP into a FAIL.

**A signed area cannot detect this.** The first attempt compared the substituted
triangles' area against the area their offset boundary encloses. The two agree
to the last bit, always: a signed area is a functional of the boundary alone,
because every interior edge appears twice with opposite direction and cancels.
Moving the vertices of a FIXED triangulation therefore never changes the sum,
and the overlap above balances an equal gap exactly. The test that works is a
CROSSING test — a triangle edge that properly crosses a boundary edge.

The same identity is what makes the repair free. A planar face contributes
`d/3` times its signed area to the divergence volume, so re-triangulating one
region from its offset boundary loops keeps the volume bit-for-bit. Measured on
the bolt probe: `0.0018327160791598808` before, `...805` after — one part in
6e15, pure summation order, with the same 228 vertices and 452 triangles.

**Repair only where a face still exists.** The offset can also drive one loop
straight THROUGH another, and then there is no polygon to rebuild.
`maintenance_gantry::upper__arm__boom` is the corpus case: three boxes unioned,
`round(0.03)`, and the end box's face carries the boom's cross-section as a
hole with a 0.03-wide wall between the two boundaries. At the 0.02 offset each
boundary moves 0.02 towards the other, so the hole ends up 0.01 OUTSIDE the
outer boundary and the annulus is inside out. That part PASSES the ε gate on
the stale triangulation — the reference does the same thing — and a first cut
of this repair rebuilt it from the inverted boundary, which cost it 6 triangles
and left the solid open (`components 1 → 2`, `closed → false`). So the repair
first asks whether the offset loops still bound: no two boundary edges may
cross. A stale triangulation is a defect; a hole in the solid is worse.

## A `bridge` band's direction is fixed by ORIENTATION, not by distance

`realize.py::_bridge` deletes the nearest usable flat face of each solid and
bridges the two boundary loops. Each loop comes back wound with the DELETED
cap's interior on its left, so the band must traverse one loop forward and the
other BACKWARD for both solids to keep the winding their side walls carry.

Choosing the direction by minimum vertex distance instead — the obvious
heuristic — flips one solid. The mesh stays edge-manifold and passes every
watertightness check, and its divergence volume comes out at 1.3e-17: the two
drums cancel exactly. Measured on `tank_bridge`, whose golden volume is
0.613995188 — EXACTLY its two 48-gon drums, because that asset's nearest usable
cap pair is COPLANAR and the band between the two rims is flat and encloses
nothing. Only the rotational OFFSET is free, and distance picks that.

## A UV-sphere quad is planar, so coplanar-region merge recovers it

A surprise while writing `region.rs`'s tests. A UV-sphere quad spans two
latitudes and two longitudes; its two latitude chords are PARALLEL (both
perpendicular to the bisecting meridian), so the four points are coplanar. The
merge therefore returns a 32×16 sphere as 512 regions — one per Blender face —
not as 960 triangles. The reference's face set comes back exactly.

The load-bearing property is still that the merge cannot CHAIN across a curved
surface: membership is decided against the seed triangle's plane, never against
the last accepted neighbour's. Pairwise growth would swallow a whole sphere at
any tolerance, because each neighbour is nearly coplanar with the last one.

## A `loft` of two open Paths was a closed tube, and every gate was green

`_bm_loft` and `bm_loft` joined the last point of each profile to its first point, for
an open profile too. Op-sem §3.4 states a sheet. A two-point profile has no ring at all,
and both realizers returned a 5 cm box for it. Three things hid the defect:

- The only corpus asset that lofts Paths, `loft_probe`, lofts two segments and keeps the
  loft in a `let`. It puts marks on the chart and never realizes the loft itself.
- Both realizers had the same defect, so the differential gates compared equal shapes.
- A Rust unit test asserted the closed band, with a name that says "uncapped". It pinned
  the defect.

`loft_sheet_probe` realizes four open sheets and mounts a mark on each one.

**The mesh and the chart had different correspondences.** The realizer paired sample `i`
with sample `i`. The chart paired equal arc-length fractions. The two agree only for
sections with proportional edge lengths, so a translated or uniformly scaled copy hid it.
`loft.py` / `loft.rs` now hold the one correspondence (op-sem §3.4).

**A straight pairing of two CLOSED sections is wrong.** `rect` starts at a corner and
`circle` starts at angle 0. A pairing by the own parameter turns the wall of
`loft(circle(…), rect(…))` by 135°, and a disc that faces the other way gives a bow tie.
The realizers avoid both: they select the start and the direction of the second ring.
So the closed case keeps that alignment, and the chart refuses a `(u, v)` when the
alignment is not the identity. A chart for the other cases needs a rule for the seam and
the direction of closed sections first.

**The two realizers wind a closed tube by different rules.** Blender recalculates the
normals, so a tube faces outward. Rust keeps profile × ruling, which is the side of the
chart. The two agree for a counter-clockwise profile that is lofted along its normal.
`loft(circle(0.5), circle(0.4) |> move((0, 0, -1)))` faces outward in Blender and inward
in Rust. No gate reads the winding of an open mesh (`quad_split.rs` takes the absolute
volume), and no corpus asset has such a tube. This difference stays: the front rule of
op-sem §3.4 is for open profiles, and a closed tube needs its own rule first. An open
sheet and a capped solid have no such difference.

**A chart point on a twisted quad does not lie on the triangles.** The chart is the
bilinear patch, and the realizer splits the quad on one diagonal. The gap is at most
`|a₀ − a₁ + b₁ − b₀| / 4`. It is a sampling error: more samples make it smaller. Do not
read it as a wrong correspondence. `test_geo.py::test_loft_sheet_and_chart` compares the
pairing on the two profile edges, where the split has no effect.

## A `loft` between two COPLANAR profiles is a zero-volume plate, not a wedge

Found while bisecting the bevel port's residual (2026-08-03).
`instrument_console`'s `cabinet` reads as a wedge-shaped console — a tall rear
profile lofted to a short front one. It is not. `quad(w, h)` lies in the XY
plane, and both profiles are moved along Y only, so the loft joins two
rectangles that are COPLANAR at `z = 0`. The committed golden says so exactly:
`volume 0.0`, `closed true`, AABB `z` from 0 to 0, 20 vertices, 36 triangles.

The part is therefore a self-overlapping FLAT PLATE, and its "edges" are
180° knife edges between two coincident faces. Blender's bevel on that input
insets only the two `y`-end knife edges and leaves `x` at ±0.5 untouched. No
rule explains the asymmetry; it is what the modifier does on a degenerate,
doubly-covered surface. Do not read this part as evidence about how a bevel
treats a loft's end caps — there are no end caps.

The lesson for the corpus, not for the port: an author who writes
`loft(quad(...) |> move((0, -d/2, 0)), quad(...) |> move((0, d/2, 0)))` and
expects a wedge gets a flat sheet, and every downstream metric agrees with the
sheet. `AUTHORING_ISSUES.md` is the right home if anyone wants the language to
warn.

## mesh_equiv's bake runs WITHOUT the checker — a checker-invalid asset shows as PARTIAL, not as an error

`grammar_freeze/mesh_equiv.py::bake_worker` parses and evaluates with
`parser_postfreeze.parse` + `Rnd.build` directly. It does not run the checker.
An asset the checker refuses statically can still reach eval and hit eval's
weaker fallback. `parts_drawer.aitna` is the standing example: line 17 has
`height(-wall)` — an unspaced subtraction that parses as a juxtaposed call.
The checker catches this as the HARD `E-CALL` diagnostic. The bake instead
records `EvalError: unsupported head 'height'` and marks the asset PARTIAL.

This is not a defect to fix in the asset: `parts_drawer.aitna` is the
deliberate pre-fix twin of `parts_drawer_v2.aitna` (the r40 fix-loop record in
`aitna/eval/FINDINGS.md` owns the pair). Expect its PARTIAL in every bake.
Read a NEW PARTIAL as a signal; read this one as the fixture it is.

## `recalc_face_normals` turns cavity islands inside out — the boolean path must preserve island signs

`bmesh.ops.recalc_face_normals` re-orients every disjoint face island
outward. An island that denotes a cavity is inward-wound on purpose —
`shell()` on a closed solid builds one — and plain recalc silently turns
that void into phantom solid material. Worse, the corruption is
fold-order-unstable: on `scan_pylon_cluster::dish` a 2-operand union kept
the flipped island (3 components, volume +0.0090 too big) and the
3-operand union dissolved it (2 components). Measured 2026-08-05.

The fix: `_recalc_preserve_cavities` in `aitna/bpy/realize.py` records
each island's winding sign, recalcs, then re-flips any signed island the
recalc flipped. Islands with NO well-defined sign (open, non-manifold,
inconsistent) take recalc's repair. The same invariant governs the Rust
port around the manifold-rust kernel call — the kernel flips disjoint
inward-wound islands the same way.

Related: `_sdf_smin`'s GridToMesh re-bake emitted the WHOLE blend
inward-wound (the committed smin goldens carried negative volumes with
`closed: true`). `_orient_outward` global-flips the result — a global
flip, not recalc, so an inner void keeps its relative orientation.

Also observed while sweeping: `fuel_depot`'s sphere-tangent-to-cylinder
EXACT boolean is nondeterministic run-to-run in the `closed` flag as well
as topology (both directions, with and without the fix). The golden's
`closed` value for `tank_left`/`tank_right` can flap on any rebake —
`REFERENCE_UNSTABLE` already excuses the topology metrics there.

## A `weld` under a boolean needs `use_self` in Blender, and a `weld` alone is a fold of unions

A plain `weld` was a concatenation of meshes in both kernels until 2026-12-30. Overlapped items kept both
shells, the volume counted the overlap twice, and two faces in one place rendered black (the handle of
`woodland_camo_jerrycan`). Now it is the union (DECISIONS, "`weld` makes one solid").

- **Rust:** `realize_in` sends a `weld` to `realize_boolean_operand`, the route that a boolean already used.
  It folds a nested `weld` first, and extrusions over one slab in 2-D.
- **Blender:** a `weld` alone folds its items with `_union`. A `weld` that is the operand of a boolean still
  goes to the EXACT solver as ONE joined mesh with `use_self`, which resolves the overlap in that one call.
- **A `Group` is no `weld`.** It keeps its items apart, and its mesh is still the concatenation.
- **Blender can put a triangle outside its face.** The three blades of `desk_fan` have their flat tops in one
  plane. In the turned frame of the asset the tops leave that plane in the last bit, the EXACT solver cuts them
  into pieces, and `calc_loop_triangles` folded one triangle of a face with 73 corners over its edge: the face
  has 7,344 mm², its triangles 7,681 mm². The volume does not show it, because the fold cancels; a probe distance
  does. So the reference builds a plain `weld` in its own frame and then places it, as the Rust kernel does.
- **A weld of near vertices can open a closed mesh.** The copies keep their own grain, so the flat tops stay
  three faces, and the next cut leaves slivers with two corners less than 1e-6 m apart. `remove_doubles` made
  the corners one, dropped the slivers, and left 17 edges without two faces. `realize.py::_weld_near` tries the
  weld first. When that opens the surface, `dissolve_degenerate` collapses the short edges one by one.

## `GeometryNodeSDFGridBoolean` UNION ignores `inputs[0]` — a silent one-operand union

The node's socket 0 is the DIFFERENCE base; UNION and INTERSECT read only
the multi-input socket 1. A link into socket 0 under UNION is silently
dropped: `_sdf_smin` linked `ga → inputs[0]`, `gb → inputs[1]`, and the
"union" grid was operand b alone — the smin goldens sat 33% BELOW the
single-operand containment bound and nobody noticed until the Rust port
disagreed. Link every UNION operand into `inputs[1]`. The fix and the
second (interior-fill) defect are in `_sdf_smin`, commit 3992801.

## binaryen v108's wasm-opt corrupts a wasm-bindgen 0.2.126 module

`wasm-opt` from binaryen v108 (Ubuntu's 2022 package) drops the growable
externref table the bindgen glue expects. The optimized module then dies
at init with `WebAssembly.Table.grow(): failed to grow table`, under
every flag combination including `--all-features`.
`rust/aitna-wasm/build-wasm.sh` version-gates: it runs wasm-opt only
from binaryen ≥ 116 and otherwise skips with a printed note. The
unoptimized module is correct and inside the Q-f budget (775,920 B
brotli of 1 MB); a current binaryen buys back roughly 15%.

## A position weld destroys a PINCH — do not merge coincident vertices in an already-closed mesh

`tower_crane::yellow_super` refused its own fold-union operand with "a
directed edge is used twice". The 2026-08-05 reading called this "f32
quantization at magnitude". **That reading was wrong.** The 2026-08-06
measurement replaces it.

The kernel boundary used to merge every operand by QUANTIZED POSITION
(`csg::weld`) before it applied the closed-surface gate. The merge is
correct for a `_join` CONCATENATION, whose parts carry no shared vertex
indices — without it the kernel sees a boundary edge where the surface
has none. It is WRONG for a mesh that is already index-shared and
closed, because two distinct vertices can legitimately hold ONE
position: a PINCH, where two sheets of the surface touch at a point and
the surface does NOT join there. The merge fuses four faces onto one
directed edge, and a closed surface becomes non-manifold.

Measured on the 4-strut `braces_one` fold-union: the mesh the kernel
returns has 28 vertices and 52 triangles, ZERO boundary edges and ZERO
doubled directed edges. Vertices 19 and 20 hold the SAME f64 position —
the apex where two rotated struts touch. The weld merged them and made
four doubled directed edges. The two positions are BIT-IDENTICAL in
f64, so no quantization frame and no ε can separate them.

The magnitude story does not survive its own experiment either. The
same `braces_one` operand refuses at z = 0.001 and z = 1, and passes at
z = 0, 0.5, 2.75, 12 and 100. Failure does not grow with magnitude; it
tracks whether the kernel happens to emit a pinch for that translation.

The exit (`csg::gated`): try the QUANTIZED mesh with its own indices
first, and weld only when the mesh's own topology does not already
clear `closed_and_oriented`. The Blender reference never hit this — it
welds too (`_clean_coincident`'s `remove_doubles` at 1e-6) but it runs
no input gate, so a pinched operand goes to the solver unremarked.

Related root-causing gotcha: `fold_union` reuses the "operand a"/
"operand b" labels at every fold step, so the same refusal text can
originate anywhere in the tree. Bisect with isolated fixtures; do not
trust the label.

## A voxel "heal" hides a resolution-dependent DENOTATION — six identical parts, six topologies

`realize.py::_heal_sweep` used to rebuild a self-intersecting swept tube
with a voxel remesh sized at `min(bbox dimension) / 14`. It read as a
tessellation repair. It was not: the voxel lattice decided the SHAPE.

The measurement that settles it is `buoy_cleats` (2026-08-06). Its six
cleats are one `shape` instanced six times, identical up to a rigid
rotation about the float's axis. The committed metric goldens recorded
Euler characteristics 8, 11, 11, 5, 10 and 11 for them, `closed = False`
on all six, and 13 588 to 13 712 triangles each. The pose of a part
changed its topology, because the pose moved the geometry against a fixed
lattice. No consumer could rely on the genus, and no port could reproduce
the volume to the ε gate's 1e-4.

Two lessons that generalize past this one function.

First, ANY realizer step whose parameter is read off the geometry's own
bounding box is a denotation, not a sampler. A sampler refines toward one
limit shape as its count rises; `_heal_sweep` had no limit — change the
part's pose and the answer moved. The test to apply: does this step's
output converge as its resolution rises, and is it invariant under a rigid
motion? A voxel grid fails the second one.

Second, the defect was invisible from the gate that was supposed to see
it. The mesh differential PASSED all six parts for as long as the goldens
were baked from the same heal — a golden baked from a wrong answer grades
the wrong answer green. What exposed it was the PORT: the Rust realizer had
no voxel remesh, emitted the raw self-crossing skin, and the kernel refused
it as a boolean operand. The 6 SKIPs were the symptom of a REFERENCE defect,
not of a missing port feature. When a port stalls on one construct, check
whether the reference's answer is defensible before porting it.

The exit is `DECISIONS.md`, "A `sweep` that folds through itself is
REFUSED, not healed": both sides now refuse, on the kernel's exact
proper-crossing predicate.

## The mesh gate cannot tell "unported" from "correctly refused"

`mesh_equiv.py` maps every Rust-side part error to SKIP — the verdict that
means "the port has no code for this yet". A part the Rust realizer
DELIBERATELY refuses therefore reads as an unported construct, and the
ratchet counts a new, correct refusal as a wrong-way move. It bit the sweep
refusal above: the six `buoy_cleats` parts were SKIP both before the fix
(no heal ported) and would be SKIP after it (refused on purpose), with
nothing in the count to distinguish them. Read the `--verbose` SKIP
breakdown, never the count alone, when a change adds a refusal.

## An EXACT predicate on APPROXIMATELY coplanar inputs is not exact — the sweep cap case

The sweep refusal (`DECISIONS.md`) decides on a proper-crossing test with no
tolerance in it. That does not make its ANSWER tolerance-free, because the
inputs carry rounding the predicate cannot see past.

A sweep's end cap lies in the plane of its own boundary ring. The ring is
built as `origin + u·x + v·y` with `u`, `v` transported perpendicular to the
tangent, so the ring is planar to about 1e-17, not exactly. The crossing test
asks whether an edge's two endpoints sit on strictly opposite sides of the
other triangle's plane. A wall edge that ENDS on the ring gives one signed
distance of about ±1e-17 — and a strict sign change on a rounding artifact is
still a strict sign change. `guard_rail::beam` (2026-08-06) reported exactly
that: wall against wall clean, wall against end cap "crossing".

The Blender reference did not report it, and the reason is worth keeping. The
reference's mesh goes through Blender's f32 vertex storage, where the same
coordinates round flat and the sign change disappears. So the two backends
disagreed on a predicate both implement identically, purely because one of
them quantizes first. An f32 round is not a fix — it is the same tolerance,
chosen by a storage format instead of by the author of the test.

The fix is to keep the degenerate pair out of the question: test the WALL
faces only, before the caps join them. A fold that matters shows up
wall-against-wall (`buoy_cleats`: 86 such pairs), so nothing real is lost.

The general rule: before trusting an exact geometric predicate, ask which of
its inputs are coplanar, collinear or coincident BY CONSTRUCTION. Exact
arithmetic decides those cases on the last bit of a construction error.

## `MeshGL.face_id` is not an inert tag — a per-TRIANGLE id changes what the kernel collapses

`manifold-rust` carries a caller-supplied `MeshGL.face_id` through a boolean, so
it looks like free per-triangle provenance. It is not free. `TriRef::same_face`
compares `face_id` (`types.rs:940`), and `edge_op::collapse_edge` refuses to
collapse an edge whose two triangles are not the same face (`edge_op.rs:200-205`)
and restricts a collapse to colinear edges when two ids differ (`edge_op.rs:208`).
An id that varies WITHIN one coplanar face therefore makes the kernel keep
degenerate geometry it would otherwise remove.

MEASURED (2026-08-06, `rust/aitna-core/src/csg.rs`): importing
`assets/lib/u_joint.aitna::cardan__upper_fork`'s operands with one id per
TRIANGLE moved the realized part from 1656 vertices / 3324 triangles to 1680 /
3372. Every other one of the 315 corpus assets was unchanged, so a per-triangle
id is a rare-but-real geometry change, not a systematic one — the kind a metric
gate can pass while the output has silently moved.

The rule that makes the field safe: **the id must be constant across each of the
KERNEL's coplanar faces.** Two triangles of one face then agree on `face_id`, and
two triangles of different faces already differ in `coplanar_id`, so `same_face`
returns exactly what it returned with no ids at all. The whole corpus is then
bit-identical to the untagged realize, which is the test that matters — the ε metric
gate is too coarse to see this class of change.

**Since 2026-12-30 the port gives no id at all in the usual case.** `csg::kernel_faces`
imports the operand once and reads each triangle's `coplanar_id` back through
`get_mesh_gl`. A triangle of a result keeps the `coplanar_id` of the operand triangle that
it was cut from, so that number leads back to the face, and the face to a triangle of the
mesh. Two cases still need an id for each face, and a second import (`csg::Side::new`):

* **A union of two solids whose boxes are apart.** The kernel joins them
  (`boolean3.rs::compose_meshes`) and calls `set_normals_and_coplanar` on the result, which
  numbers the faces again. The numbers look valid, and they name other faces. The export of
  12 files had paint on the wrong triangles before the port knew this, and the geometry was
  equal to the bit. Compare the layers too, and not the mesh alone.
* **An operand with a dropped sliver** and more than one id. The sliver keeps its own id.

Two more traps in the same field, both avoided rather than survived:

* The kernel EXPORTS `face_id` as the caller's id when there is one and as its
  own `coplanar_id` — a triangle index — when there is not
  (`manifold_meshgl.rs:296`). The two are indistinguishable unless the port's ids
  live in a band no triangle index reaches (`select::PROV_BAND`, 2³⁰ and above).
* The kernel's property interpolation reads `face_id` AS a triangle index
  (`boolean_result_assemble.rs:72,142`). It is unreachable here only because that
  code returns at once for `num_prop == 0`, and this port imports positions only.
  A port that ever adds vertex properties (UVs, normals) must revisit this.

`run_original_id` is the other native provenance field, at OPERAND granularity.
The kernel SORTS the output triangles by it (`manifold_meshgl.rs:268-273`), and without
one it takes the number of the import. So the order of two IMPORTS decides the order of the
triangles. `csg::import` writes the number, and `csg::from_kernel` puts the triangles of
operand `a` first: a kept operand can be older than the other one.

## The preparation of a boolean can cost four times the cut (2026-12-30)

One step of the `bulge` slider of `bombe_chest` took 4.3 s: 222 booleans, and most cut a small
piece with one curved body of 12,296 triangles. The cuts took 0.5 s. The gates and the imports
of the operands took 2.7 s, and 1.9 s of it prepared a mesh that was prepared before. Now the
step takes 1.3 s (5.1 s and 1.4 s in Chromium), with the same bytes.

- **Look for equal SHAPES and not equal nodes.** The provenance ids of two equal bodies
  differ, so a key with them finds nothing. `csg_store` keys on positions and triangles alone,
  and `csg::boolean` puts the layers on after the cut.
- **A `HashMap` with the standard hasher is the slow part of a mesh gate.** Buckets by vertex
  (`csg::Sides`) made the test for a closed surface 12 times cheaper in instructions. For the
  crossing test a sorted grid needed MORE instructions than the hash grid, and a walk of the box tree
  against itself (`shade::Tree::touching_pairs`) needs the fewest of the four that were tried.
- **A cut copied the shading patches of its whole operand,** and a chain of cuts had 60,000 of
  them for 4,300 triangles. `csg::both_fields` keeps those near the result.
- **A store that is a little too small is as slow as none.** The chest needs 55 MB for a step.
  At 48 MB with the results of cuts kept as operands too, each drawer pushed out the bodies
  that the next drawer needs, and the step took 1.9 s and not 1.3 s.

## Surface AREA is a much sharper kernel differential than volume — 45 of the material gate's 113 FAILs are single-slot parts

`material_equiv` grades a slot's world-space triangle-area sum at a relative
tolerance of 1e-3 of the part total, and its docstring justifies the metric as
"triangulation-invariant by construction (same argument as `mesh_equiv`'s
volume)". The invariance argument is exact for a PLANAR face: the sum of a
planar polygon's triangle areas is the polygon's area for any triangulation.

It does NOT transfer to a curved surface. Two kernels that agree on volume to
1e-4 can disagree on AREA by a percent, because area is a first-order functional
of the surface itself while volume is a bulk integral that averages the same
wobble away. A marching-cubes iso-surface (`weld … fillet:`, `smoothmin`, closed
`offset`) and a Blender remesh of the same field are different surfaces at ε
scale with almost the same enclosed volume.

Measured, 2026-08-06, first Rust candidate: **45 of the 113 failing parts carry
exactly ONE material slot.** Their finish assignment is trivially correct — every
triangle is on slot 0 — and the only thing outside tolerance is the mesh's own
area. The affected assets are the SDF/remesh and boolean-heavy ones
(`smoothmin_probe`, `offset_probe`, `weld_probe`, `coral_heatsink`,
`iris_hatch`, `sensor_mast_array`, `octopod_strider`, `nautilus_ornament`, …),
plus the eight `conveyor_curved` cleats `mesh_equiv` already pins as a KNOWN
divergence (the reference collapses them to zero volume).

Read a single-slot `area` failure as a MESH report, not a material one. The
material claim on such a part — one slot, this name, this PBR vector — is either
right or wrong on its own terms, and the area column cannot tell you which.

## The un-finished default exports Blender's FACTORY grey, not the warm bronze it previews

`make_material` (`aitna/bpy/render.py:95`) writes only the flat WORKBENCH fields
on `aitna_clay` — `diffuse_color = (0.72, 0.45, 0.22)`, `roughness = 0.55`,
`metallic = 0.3`. It never writes the Principled BSDF node graph. A glTF
exporter reads the node graph, so an un-finished part exports Blender's factory
defaults: base colour 0.8 grey, roughness 0.5, metallic 0, IOR 1.5, no emission.

The warm industrial bronze is a VIEWPORT convenience and has never reached a GLB.
861 of the corpus's 1527 parts are un-finished, so this is the single most common
material an export carries. `finish::clay_pbr` in the Rust port reproduces the
factory values deliberately, and the Blender-baked goldens record the same. Do
not "fix" either side to the bronze without deciding what an un-finished part
SHOULD export — that is a product question, not a bug.

## The IR and the value-level rig both spell a joint id `::` (A8/R7, unified 2026-08-06)

Until A8, `aitna/ir.py` minted a nested joint's id as `legs::0__knee` while the
evaluator's own assembly (`evaluator.py::eval_assembly`, which `build_manifest`,
`render.py`'s channel resolution and the Blender empties all read) called the
SAME joint `legs__0__knee` — a total, one-directional map
(`id.replace("::", "__")`) applied in exactly the places this entry used to
list. That is gone: `evaluator.py::_export_joint_name` is now the identity for
a joint's `name`/`parent`/`dof` (and the joint-side of `part_owner` and the C5
edges), `rust/aitna-core/src/anim.rs::AnimBake::into_export_names` is deleted,
and `rust/aitna-core/src/compile.rs`'s nested-harvest `ns_joint` mirrors the
split. A PART id still flattens (`_export_graph_name` / `ns` / `flat_name`) —
that half of R4 (glTF/manifest export names) is unchanged. If you port
anything that joins the IR to the value-level rig by joint name, no conversion
is needed any more; a PART name still needs one.

**The `__` spelling was not just cosmetic — it silently ate mount metadata on
a doubly-(or more)-nested joint.** `ir.py::_inst_joint_meta` recovers a
harvested joint's ORIGIN by splitting its id on `::` and looking the tail up
in the instanced sub-shape's OWN compiled asset (`asset.joint(local_id)`).
Before A8, a joint two levels deep arrived here as `arm::service__flap_pivot`
(only the outermost boundary survived as `::`; the evaluator had already
flattened the inner one), so the lookup asked the `arm` sub-asset for
`service__flap_pivot` while that asset keyed the joint `service::flap_pivot`
— a MISS, silently falling back to a null `mount`/`mount_kind`/
`mount_source_ref` and a `source_ref` pointing at the outer instancing PART
statement instead of the joint's own declaration. `rust/aitna-core/src/
compile.rs::harvest_copy` carried an explicit `if sj.id.contains("::") {
mount = None; … }` branch DOCUMENTING this as "the reference's behaviour, not
an approximation" — it was reproducing a bug, faithfully. A8's `::`-per-level
joint id makes the split/lookup succeed, so the branch was deleted along with
it; `aitna/golden/ir_wire_postfreeze/maintenance_gantry.ir.json` is the one
committed fixture with real (not corpus-only) nesting depth 2, and its
regenerated golden now carries the joint's own `mount_kind`/`source_ref`
instead of null/the instancing part's. If you ever see a nested joint's mount
provenance come out null or pointing at the wrong statement, check whether
something re-introduced a `::`→`__` flatten between the id being minted and
this lookup — it is exactly this bug's shape.

This cost a full gate run to find, twice: once (pre-A8) as 160 `anim_equiv`
FAILs whose numbers were identical and whose NAMES differed, reading as a pose
bug until you compared the strings; once (during A8) as `ir_equiv`/`anim_equiv`
regressing on exactly the 2–3 corpus assets with 2+ levels of same-file nested
instancing (`cooling_towers`, `maintenance_gantry`) after the Python-side joint
id stopped losing information — the Rust side needed the matching fix before
the two sides agreed again.

## `anim_equiv`'s golden feeds a coupled driver the ROUNDED value

`grammar_freeze/anim_equiv.py` rounds a channel's sampled curve to 9 decimals
(`_r`) and then feeds THAT number into `E.dof_values` to re-assemble a coupled
joint. So the golden's joint curves are the pose at the PUBLISHED driver value,
not at the full-precision one.

A port that skips the rounding lands about `5e-10` off the driver, which the
joint's own arithmetic multiplies: `conveyor_straight`'s `spin_angle =
belt_speed * tau` turned `4.1e-10` into `2.6e-9` and failed the tier's `1e-9`
pin. 25 checks failed this way, all on coupled or travel joints, all with
matching leading digits — the shape of a quantization gap, not of a wrong law.

`anim::round9` reproduces it deliberately, and the doc says why it is a
property worth having rather than a gate artifact: a reader who replays the
dump's own `channel_curve` then gets the pose the dump's own `joint_curves`
reports. The glTF writer does NOT round — it publishes no driver value to stay
consistent with.

## A travel joint has TWO rest laws, and the glTF writer needs both

`realize::rest_joint_local` seats a travel joint at the IR's `pivot`/`axis`,
which the evaluator filled by sampling the rail's EXACT curve. `rigmath::
joint_local` samples the CANONICAL POLYLINE (spec §3.7.1) instead, and on a
`circle(0.4)` rail the two differ by 8e-4 (RESEARCH already carries that
entry).

The glTF writer must use BOTH, and which one goes where is forced. The static
node transform takes the exact-curve law, because the mesh bytes were baked
against it and the composed rest pose has to reproduce `rest_part_worlds`. The
animation tracks take the polyline law, because that is the runtime contract
`rigmath_golden.json` pins and every port reproduces.

The seam is real: at the phase whose DOF equals the joint's rest, the animated
value and the static node transform differ by that 8e-4. It shows as a small
jump when playback starts on a travel joint at rest. Closing it means picking
one law for both, which moves either the rest bake (and the ε mesh gate) or the
pose golden. Neither is free, so the seam is carried and stated.

## Blender's glTF exporter drops a procedural texture, and MOST of a decal stack

Measured 2026-08-06 on Blender 5.2 LTS, by exporting the reference GLB for
three textured corpus assets and reading the JSON back (`P-tex-report.md` §1).
Nobody had looked, and the result changes what "parity" can mean for textures:

* `eval/programs/tex_patterns_probe.aitna` — seven patterns, seven materials.
  The exported GLB has NO `images`, NO `textures`, NO `samplers`, and each
  material carries `metallicFactor` + `roughnessFactor` and **no
  `baseColorFactor` at all**. A viewer reads a missing `baseColorFactor` as its
  glTF default, `[1, 1, 1, 1]` — flat WHITE. Not the pattern's base tone, not a
  mean: white.
* `gallery/decal_placard.aitna` — five flush decals plus the host steel. The
  build reports six material slots; the GLB carries **two**. Every decal
  composites onto the SAME polygons, so only the last one keeps the polygon's
  `material_index` and the exporter writes only the slots polygons name.
* `eval/programs/tex_flow_probe.aitna` — the travelling emissive trace exports
  as a plain `emissiveFactor` + `KHR_materials_emissive_strength`, with nothing
  recording that a band travels.

The consequence for a port: the Blender GLB is NOT the reference for texture
appearance, because it carries less of the author's intent than a baked raster
does. Grading a Rust GLB against it would pin the port to a defect. The
instrument that grades the rasterizer (`grammar_freeze/texture_equiv.py`)
therefore bakes its reference from the `TextureDef` on the IR wire, in pure
Python, and says so in its own header.

This does NOT make Blender's export wrong for the material VECTOR —
`material_equiv` still grades slot names, order, area and the PBR scalars
against it, and those the exporter reports faithfully. One backend can be the
reference for one question and not for another.

## A per-VERTEX UV cannot hold a box unwrap, and the smoke test pins the layout

`uv:box` is Aitna's default projection and reads Blender's GENERATED
coordinates through a BOX-mode image node — a per-FACE choice of which plane to
project on. A cube's corner vertex belongs to three faces that project on three
different planes, so no single UV per vertex is right for all three. The same
holds for `_bake_chart_uv`, which the reference writes per face LOOP, not per
vertex.

So `build_glb` UN-INDEXES a part that carries a texture: `3 · tris` positions,
one UV each, indices `0, 1, 2, …`. A part with no texture keeps the shared
indexed array untouched, which is every corpus part that names no `texture(…)`.

The constraint that forces the split is `ide/test/wasm-smoke.mjs`: it reads
`primitives[0].attributes.POSITION` and compares its COUNT and ORDER against
`aitna realize --json`. That check holds for an indexed part and cannot hold
for an un-indexed one. None of its five assets carries a texture today, so the
check is untouched — but adding a textured asset to that list means first
changing the comparison to dereference through `indices`, which grades the
triangle CORNERS and is a strictly stronger assertion.

## A stacked decal's composite image must frame the UNION of every layer, not the last one

(The names below are of the first build. `decal::Stack::new` frames the union now, and
`Stack::corner_uv` gives the UV. The lesson holds.)

Measured 2026-08-06 fixing the "keeps only the top layer's raster" gap (was
`TECH_DEBT.md`, now closed). `finish::Slot::decal` becoming a `Vec<Decal>` and
`texbake::bake_decal_stack` compositing bottom-up looked like the whole fix —
but `gallery/decal_placard` alone shows it is not. A flush decal is
zero-geometry, so `finish::resolve` has no finer mesh region to select than the
named surface itself: `band`, `hot`, `ring_o`, `ring_i` and `plate` ALL resolve
to the SAME triangles (the whole front face), and every one of the five stacks
onto ONE surviving composite slot (confirmed empirically: exactly one
decal-textured GLB material, not five — an empty slot registers none).

The first version of this fix framed the composite image to the LAST layer's
own margin alone (`layers.last()`), same as the single-decal code always did.
That is wrong the moment two layers sit at DIFFERENT anchors: `band` centres at
`z ≈ -0.45`, `plate` at `x ≈ 0.56`, roughly a metre apart, while `plate`'s own
margin spans about ±0.21. Every pixel of an image framed that small maps to a
model point within ~0.21 of `plate.o` — `band`'s own disc, a metre away, can
never appear in it, however correct the bottom-up compositing math is. The
symptom is not a wrong colour; it is a feature that silently never renders,
because its real geometry sits outside the raster the mesh's UV was even
computed against.

The fix (`texbake::decal_stack_frame`) frames the image to the UNION of every
layer's own footprint, and `finish::Decal::footprint_uv` had to change with
it: it used to normalize a corner's offset to `[0, 1]` immediately, sized to
THAT one decal's own margin — which is exactly the crop this bug needed
undone. It now returns the RAW model-unit offset, and normalization happens
once, at GLB-write time (`aitna-wasm::realize::gltf_material`'s TEXCOORD_0
pass), after every layer's frame is known. The two call sites must agree on
`margin` and on which axis (`tu`/`tv`) is "shared" — this port assumes every
layer on one face shares the SAME tangent basis (true for marks stamped by one
selector on one planar face; recorded, not proven, for a hypothetical decal
stack spanning two differently-oriented faces).

The general lesson: a fix proven correct by a UNIT test that hand-picks
coincident or nearby frames can still be wrong end-to-end, because the
FRAMING/UV-normalization choice is a separate degree of freedom from the
compositing math, and the corpus is what exposes a framing bug a synthetic
test will not — the synthetic test that caught this
(`texbake::tests::a_multi_anchor_stack_frames_every_layer_not_just_the_last`)
was written ONLY after reading `gallery/decal_placard.aitna`'s actual anchor
positions off a debug print of the real `Slot::decal` stack.
## An identity token cannot be a mint COUNTER — two evaluators never count alike

Wire 3.1 gives a `MaterialDef` a `mid` — the token that says which finishes share
one backend material and therefore one GLB slot name. The obvious mint is a
counter: one number per MaterialDef the evaluator constructs, in construction
order. Two things break that, and both cost a rebuild to find.

**The counter does not survive a port.** The Python reference and the Rust port
re-enter a sub-shape a DIFFERENT number of times. `eval_materials` runs an extra
`_full_assembly_graph` to recover the seat matrices; `harvest_copy` compiles each
copy's sub-shape afresh. Neither is a bug — each is the shortest route to the
same answer — but the mint sequences diverge, so no counter agrees across the two.
Measured on `nested_finish_probe`: the reference minted `#2` where the port minted
`#1` for the same material.

**The counter also mints too many tokens.** A binder-free `mirror(axis: y) of {
bracket(…) }` evaluates its body ONCE and gives BOTH sides the one MaterialDef
(`_call_mirror`, `evaluator.py`); every other stamper — and a `mirror` WITH a
binder — evaluates per copy through `_stamp_frames` and mints one each. A port
that re-enters the sub-shape per copy counts two where the reference counted one,
which SPLITS a material the reference shares. The split is invisible in the wire's
values: the two copies' harvested finishes and part Geo trees are byte-identical
modulo `Xf`.

The fix has two parts, and both are needed:

* the port's mint table is keyed by a COPY SCOPE and rewinds when a scope is
  re-entered (`eval::MidScope::enter_copy`), so the shared case re-mints the
  token the first copy minted;
* the IR renumbers every token to `m0`, `m1`, … in first-appearance order over
  `finishes` (`ir.py::canonical_material_ids` / `compile.rs`), so the WIRE
  spelling is a function of the PARTITION alone and never of either evaluator's
  private counting.

The lesson generalizes to any identity the wire must carry: derive the published
spelling from the RELATION the token stands for, not from the order a producer
happened to discover it. `ir_equiv` then stays byte-exact — it did, 388/388 —
instead of needing a comparator excuse.

## Blender's exporter DROPS the rest-hold a `--clip` bake writes, and a repeated clip name loses a channel

`aitna/bpy/export.py::bake_clips` rest-keys every joint a clip does not drive,
so a cross-fade to `idle` returns the legs to rest. The exported GLB does not
carry those keys. `export()` passes `export_optimize_animation_size=True`, and
that option drops a constant channel — which is exactly what a rest-hold is.
Measured on `radar_sentry` with `--clip scan=yaw --clip nod_only=tilt`: the
`scan` animation carries ONE channel (`yaw_joint` rotation), not three. The
docstring states a contract the file does not keep.

`anim::bake_named_clips` keeps the rest-hold, on both properties, one key at
`t = 0`. That is R2's always-emit rule, and it is the reason a three.js
cross-fade off an Aitna-written GLB returns the joints to rest and the same
cross-fade off a Blender-written GLB freezes them. Do not "fix" the Rust writer
to match Blender here; the divergence is the point.

Two more findings from the same GLB-against-GLB comparison, both worth knowing
before anybody writes the curve-level differential:

* **A repeated `--clip NAME` is not a union in Blender.** `--clip swing=a
  --clip swing=b` builds two NLA tracks named `swing` on every joint empty. The
  exporter merges same-named tracks into one animation by taking the FIRST
  track per object, so joint `b` ends up carrying clip 1's rest-hold — and the
  optimizer then drops it. On `welder_arm` the merged `swing` animation
  animates the shoulder alone. `bake_named_clips` merges the CHANNEL LISTS
  instead, which is what an author who repeats a name means.
* **The joint node names differ between the two writers.**
  `realize.py::build_rig` names the empty `<joint>_joint`; `build_glb` names
  the node `<joint>` (R4: raw ids, the rig manifest's by-name contract). Both
  files animate the same joints. A consumer that binds by node name — not by
  animation name — reads two different name sets.

## A `flow:` curve must be UNWRAPPED before it becomes a UV offset

`anim::sample_channel_closed` returns `n + 1` values whose LAST value equals the
first for a `loop` channel: the pose at the seam is the pose at the start, which
is what a rotation track needs. A `flow:` position is a point on a circle, so
its closed curve reads `0, 1/24, …, 23/24, 0`.

Fed straight into a `KHR_texture_transform` offset, that last step runs the band
BACKWARD across the whole texture in one key interval — a visible snap once per
loop, on the only key a reviewer is least likely to look at.

`aitna-wasm::realize::unwrapped_offsets` folds each step into `(−½, ½]` and
accumulates, so the emitted offsets run `0 … −1` monotonically. Under the REPEAT
sampler the flow raster takes, `o` and `o ± 1` sample identically, so the
unwrapped representative is the same picture and a continuous curve. The fold
aliases only if the band advances more than half the texture between two keys,
which needs more than 12 cycles per loop at 24 keys — the Nyquist
limit every other sampled curve already has.

The same asset shows the second half of the rule: the flow raster ships on the
CLAMP_TO_EDGE sampler for every profile EXCEPT one that animates the offset. A
static snapshot must not restart mid-part; a travelling band must wrap. One
raster, two sampler choices, decided by the target profile.

## A `KHR_animation_pointer` channel addresses a property the FILE must contain

A JSON pointer resolves against the document, not against a spec default a
reader might supply. Two cases bit this writer:

* A material whose static emissive strength is 1.0 carries no
  `KHR_materials_emissive_strength` block, so
  `/materials/{i}/extensions/KHR_materials_emissive_strength/emissiveStrength`
  points at nothing. The writer now WRITES the block at its rest value before a
  channel drives it.
* A texture reference with no `KHR_texture_transform` block has no `offset` to
  animate. The writer emits the IDENTITY transform (`offset: [0, 0]`) on a flow
  raster for a `pointer_uv` target, for the same reason.

The lint that catches the class is `assert_profile_conformant` in
`rust/aitna-wasm/tests/realize_glb.rs`: an extension used and not declared, or
declared and not used, fails the test.

## "The GIF never animates" had THREE different causes behind one symptom, and only one was in the render path

A report of `station_clock`'s hand looking frozen under `--anim` led straight to
`resolve_channels`/`drive_rig` as the suspect (a nested joint channel dropped by a
`rig` membership mismatch). That hypothesis was WRONG for this asset: `joint_keyed`
correctly resolves `clock_head::hand_spin`, and `drive_rig` correctly keyframes it
— `rig["clock_head::hand_spin"]["empty"].matrix_world` differs frame to frame,
proven by driving it in isolation and diffing renders. The actual freeze was
`station_clock.aitna` authoring the dial to face away from the render camera (a
plain sign bug, `rotx(pi/2)` vs the intended `rotx(-pi/2)` — AUTHORING_ISSUES.md
AF-7's second instance): the hand rotates every frame, entirely out of the shot.

Chasing the symptom anyway (rather than stopping once the hypothesis was
disproved) surfaced two REAL, narrower gaps in the same neighbourhood:

* **`--anim NAME` only ever matched the fully-`::`-qualified channel name.** A
  nested channel's bare leaf (`--anim hand_spin` for the joint
  `clock_head::hand_spin`) missed `chans` entirely and fell through to
  `pick_anim_param`, which returned `(requested, {})` — an EMPTY meta — for an
  unrecognized name. That meta silently became a `geom` channel (`sweep_values`
  degrades gracefully on an empty meta instead of raising), so the render printed
  "animating param 'hand_spin' over N frames" and produced a fully static GIF: a
  confident, wrong success message. `resolve_channels` (`aitna/bpy/render.py`) now
  tries a bare-leaf match first (accepted only if it names exactly one channel;
  an ambiguous or absent match prints a note and refuses, rather than guessing).

* **An `animate` of a param inside a unit was invisible to channel discovery.** A joint of a
  copy carries its line on the joint, and a param has no joint to carry it. The first repair
  named such a channel in a note, for a material only, and the Rust kernel said nothing at
  all (AF-448, 2026-12-30). See the next entry.

## A param that a unit animates is ONE channel of the assembly, and a compile takes it by a name with a dot

`gun = shape { param flex … animate flex … }`, and a design with ten copies of `gun`. The line belongs to the shape, so
all copies that leave `flex` out show one motion: the clock `gun.flex` (`anim.rs::Clock`, `evaluator.assembly_clocks`).
A compile with `gun.flex` in its param values gives the value to each such copy, at each depth. So the clips, the tables,
the morph targets and the review need no path of their own for a copy.

* The name has the file for a shape of a module, `arms.gun.flex`: two files can have a shape of one name. Two modules with
  one file name in different folders, one shape name and one param name share a clock.
* The call owns a param that it gives. `gun(flex: 0.5)` stands still.
* The clocks are not on the wire. `drivers` and `channels` of the IR hold the params and the lines of the outermost shape,
  as before.
* No static read of the outermost body shows what a clock moves, so `dof_reach` refuses it and each value costs a full
  compile.
* The live view of the editor reads the `channels` of the IR, so no copy moves there, by a joint or by a clock. The GLB
  has the motion.

## Build a gear as a flat PROFILE and raise it once — a `weld` of extruded leaves leaves the Blender reference NON-WATERTIGHT

`gear_spinner_beacon`'s first draft extruded the gear blank, extruded 16 teeth,
and unioned the two. That denotes the correct solid, and the port realizes it
correctly. The Blender reference does not: the mesh differential read
`closed ref=False cand=True` and `euler ref=2 cand=0` on `drive_gear`, where the
port's `euler=0` is the right answer for a genus-1 bored disc. A 16-leaf `weld`
of separate solids reaches Blender's boolean solver as a concatenation it does
not regularize, so the seam between two teeth stays unwelded.

The planar-CSG form the cheatsheet already gives for gears realizes watertight in
BOTH backends — one flat region, one `extrude`:

```
let gear_blank:   Surface = annulus(bore_radius, gear_radius)
let single_tooth: Surface = quad(tooth_width, tooth_depth) |> move((0, gear_radius + …, 0))
let tooth_ring:   Group   = place(ring(count: tooth_count, radius: 0)) of { single_tooth }
let gear_profile: Surface = gear_blank ∪ weld(tooth_ring)
part drive_gear = gear_profile |> extrude(gear_thickness)
```

A second rule applies with it, and `fuel_depot`'s tangent caps teach the same
one: **a flat face that meets a round rim on one tangent line is a degenerate
union.** Each tooth now sinks into the rim by `tooth_bite` (0.012), and every
other added feature — the index lug, the timing groove, the column into the deck
— overlaps its host the same way. That overlap retired a real pin:
`grammar_freeze/mesh_equiv.py` carried `gear_body` under `_SDF_S2`
(volume/components/euler, "−2.2%") since the wave that named it. After the
re-author the gate reported all three as STALE, and the change deletes them.
A tangential weld leaf is what fed the doubled interior `_SDF_S2` describes.

## The port typed EVERY stamped Group as `Group(Any)`, so `weld` of planar surfaces folded to a Solid

The spec is explicit (`aitna_operational_semantics.md` §3.6):
`weld g : Group(Surface{Planar}) → Surface{Planar,OneSided,Edges}`. The
reference implements it — `checker.py::_block_elem` (6599) infers the `of` body
and `_weld_operands` (6557) reads the resulting Group's `elem`. The Rust port
implemented the `weld` half (`sem.rs`, the `"weld"` arm already branches on a
SURFACE element) but never the other half: `place`, `ring`, `radial`, `grid`,
`linear`, `map`, `chain`, `connect` and `mirror` all returned
`group_of(Type::new(ANY), …)`. `weld_operand_types` filters `Any` out of its
sort set, the set came out empty, and the empty case falls through to the Solid
default.

Nothing caught it, because every corpus `weld` until now folded a Group of
SOLIDS — for which the wrong answer and the right answer are the same string.
`gear_spinner_beacon` is the first asset to fold a Group of Surfaces, and it
reported three E-SORTs the reference does not:

```
weldsurf_probe = shape {
  let tooth:  Surface = quad(0.05, 0.055) |> move((0, 0.3, 0))
  let folded: Surface = weld(place(ring(count: 8, radius: 0)) of { tooth })
  part blank = (disc(0.3) ∪ folded) |> extrude(0.07)
}
```
→ reference VALID; port `E-SORT` ×3 ("annotated Surface but RHS is Solid",
"'∪' mixes a Surface and a Solid", "extrude needs a Surface or a Path, got Solid").

The fix is `sem.rs::block_elem`, a port of `_block_elem`: a `of { … }` Closure
contributes its body type, a `of [a, b]` cycle contributes the entries' type,
any other `of` argument is inferred directly. The `of` clause is inferred a
SECOND time there, after `infer_call_args` already walked it; that is safe
because `emit` deduplicates on `(code, span.start, msg)` for exactly this case.
Two neighbouring gaps stay open, and both are in `TECH_DEBT.md`. The port does
not carry the `Rigged` facet the reference adds through `_stamp_is_rigged`. And
`infer_closure` binds `Any` to every closure PARAMETER, where the reference binds
the parameter's own annotation — so a body whose result type depends on its
parameter's sort still infers differently. That second gap is older than this fix
and byte-identical before and after it; `block_elem` propagates the body's type,
it does not decide it.

## The Workbench preview does not shade a MATERIAL channel — only EEVEE does

`render.py`'s default preview is Workbench flat base colour (`SHADED` is off
unless `AITNA_SHADED=1`). Workbench reads `diffuse_color`, so a channel that
drives `emission_strength` — the whole point of a beacon's `beam` — produces a
GIF whose frames are byte-identical. Measured both ways on the same asset and the
same channel, `gear_spinner_beacon --anim beam --frames 12 --res 256`:
Workbench gives 12 frames and 1 unique frame; `AITNA_SHADED=1` (EEVEE) gives 12
frames and 7 unique. This is a property of the preview engine, not a defect in
the asset. If a material GIF is static, examine the engine before you conclude
the channel is dead.

Verify a material channel in EEVEE, and budget for it: this machine has no GPU,
so EEVEE costs about 60 s per frame at 256 px and scales with area. The stronger
proof is the `anim_equiv` golden, which pins the channel's classification and
its 17-phase curve without rendering anything.

## `mesh_equiv`'s cost is the PYTHON comparator, not the Rust realizer — measure before you optimise a gate

Built while adding `--timing-table` (`grammar_freeze/gate_timing.py`, the
harness-perf slice, 2026-08-07). The obvious guess is that a slow gate is slow
because realizing 300 corpus assets through Blender-boolean-heavy geometry is
slow. For `mesh_equiv` that guess is WRONG for the majority of the gate's cost:
measured on the whole corpus, the Rust side (`aitna realize`) sums to ~206s,
the PYTHON metric comparator (`mesh_metrics` + `compare_part` — sampled
nearest-surface distance against the candidate mesh) sums to ~481s, of a ~694s
grading-loop total. `riveted_bulkhead` alone costs 193.6s — 28% of the WHOLE
gate — and 192.3s of that is the comparator, against 1.3s of realize; four more
assets (`cobble_tile`, `sensor_freckles`, `scatter_dist_probe`, `gauges`,
`raw_stamp_probe`) show the same shape: near-zero realize, dominant comparator.

`material_equiv` and `anim_equiv`, grading the SAME assets, show the OPPOSITE
profile — `riveted_bulkhead` costs 1.3s total in `material_equiv` (its
comparator checks a per-slot area + PBR vector, not a sampled distance field).
The lesson generalises: a gate's cost is a property of ITS OWN comparator, not
of the corpus, and NOT transferable between gates that happen to share a
corpus. Measure per gate, per asset, before assuming realize is the bottleneck
— a shared-realize-dump fix (`grammar_freeze/shared_dump.py`) helps a
realize-dominated gate and does NOTHING for a comparator-dominated one.

A second, unrelated finding from the same measurement: the corpus's two most
expensive assets (`coral_heatsink`, `smoothmin_probe`) each showed up TWICE in
the timing table — once under `aitna/eval/programs/`, once under
`rust/aitna-core/tests/corpus/…`, the committed flat copies `CLAUDE.md`
documents as verbatim mirrors (`gen_conformance.py` keeps them in sync). Every
gate's `rust_meshes`/`rust_materials`/`rust_anim` realizes the WHOLE repo
(`REPO`, not the gate's own `target_files()` glob), so the flat-copy pass gets
realized and thrown away, every sweep, for every corpus asset — filed as a
`TECH_DEBT.md` entry (a default-path fix, out of scope for the slice that found
it).

## `same_source_equiv` reports a skipped RUST side, it does not hide it — FIXED

Filed from the harness-perf slice (2026-08-07, `fb40589`'s commit message) and
fixed in the skip-audit slice (2026-08-08). `same_source_equiv.py` shells out to
a prebuilt `rust/target/debug/aitna` binary for the RUST leg of its three-way
RD/PEG/RUST comparison. Before the fix, a missing binary made every source's
RUST parse fail with `('ERR', 'rust binary missing …')`; the tool then compared
RD against PEG only (TWO of the three parsers), still printed a summary line
ending "0 novel class(es)", and — in report mode (no `--strict`) — always
returned exit 0. A reader who checks the exit code, or who skims the "0 novel
classes" phrase without reading the parse-errors block above it, reads a
two-way comparison as a clean three-way pass.

`--strict` mode already failed (exit 1) in this case, because a missing binary
populates `perrs`, and `ok = not novel and not perrs and …`. That was closer to
correct, but it was not deliberate: the tool never distinguished "a real
divergence, found by a run that actually compared all three" (exit 1) from
"the RUST side never ran" (previously also exit 1, or exit 0 in report mode)
in the exit code, so a caller could not tell the two apart WITHOUT reading the
text — and an incidental correctness (an unplanned side effect of `perrs`
being non-empty) is not the same as a designed guarantee. It also gave no
loud banner naming the missing binary or the fix.

The fix: a missing (or stale — this already existed via `rust_bin.assert_fresh`)
RUST binary now makes `same_source_equiv` return exit 2 in EVERY mode
(`--strict` or report), never 0 and never conflated with the exit-1
"genuine divergence" case. It prints a banner on stderr — at both the start
and the end of the run, because the start banner scrolls off in a full
312-source corpus sweep — naming the missing path and the rebuild command, and
the stdout report's own summary line reads "INCOMPLETE — RUST SIDE DID NOT
RUN" instead of "CLEAN" or "DIVERGENCE". See the module docstring's "Exit
codes" table for the three-way split (0 CLEAN / 1 DIVERGENCE / 2 INCOMPLETE).

Generalize the shape: any comparator that shells out to an optional external
tool (a binary, Blender, a golden bake) must treat "the tool was not there" as
a THIRD outcome, distinct in both its exit code and its printed banner from
both "ran clean" and "ran and found a real problem" — never let the absent
leg's silence collapse into either of the other two. `CONTRIBUTING.md`'s
"Three rules worth knowing before you send a patch" states this as a rule; the
four `_equiv` gates' counted SKIP verdicts (material baseline 11, texture
baseline 5) are the pre-existing model this fix now matches.

The same audit found the same shape live in five more places, fixed the same
way (exit 2, a stderr banner, RULE ZERO held — no PASS/FAIL/SKIP count moved):
`ir_equiv.py` returned exit 0 on a missing Rust binary or an unimportable
Python reference with zero shapes compiled; `shared_dump.py` never checked the
Rust CLI's own exit code, so a crash mid-sweep fed a truncated NDJSON dump
into all four gates, which then reported a false-looking regression instead of
"the sweep did not finish"; and `mesh_equiv.py`, `material_equiv.py`, and
`anim_equiv.py` each had a report-mode return (`return 1 if fails else 0`)
that never consulted the `unavailable` flag their OWN `--gate` path already
checks — a missing Rust binary SKIPped every asset, left `fails` empty, and
exited 0. `material_equiv`'s fix caught a REAL failure, not just a synthetic
repro: a full-corpus run on this machine hit a genuine 1800 s subprocess
timeout on `aitna materials`, which pre-fix exited 0 reading "FAIL: ZERO".

A sixth instance was at the ORCHESTRATION layer, not a comparator:
`aitna/tests.py` trusted Blender's process exit code for its two embedded
`--python` suites (`test_geo.py`, `test_rig_parity.py`). Blender exits 0 even
when the embedded script crashes on an uncaught exception (verified
empirically) — so a suite whose own pass/fail marker line never appeared in
Blender's stdout was still graded PASS off `returncode == 0` alone. The fix
checks for the marker line itself, not just the exit code: a missing marker
now reports "DID NOT RUN TO COMPLETION" with the last 20 lines of Blender's
output, and folds into a nonzero aggregate exit. `--no-geo` also now states
in the final summary line, not just a mid-stream note, that the Blender
suites were skipped and excluded from the verdict.

Audited and found ALREADY CORRECT, for contrast: `oracle.py` (every file
lands in `accepted` or `rejected`, denominator never shrinks);
`incremental.py` (an unreadable input hashes to a value nothing matches,
forcing a re-grade rather than serving a stale cache entry as clean);
`gate_lock.py` (a lock timeout or a corrupt `.meta` sidecar never substitutes
for the wrapped command's real exit code); `texture_equiv.py` (every
exception lands in a counted `error`/`FAIL`, and report mode already reddens
on any count movement, `--gate` or not); and `aitna/bpy/test_geo.py` /
`test_rig_parity.py` themselves (sound internal aggregation — the exposure
was one layer up, at the orchestrator that trusted Blender's exit code).

## `I-CARRY`'s contact tolerance scaled with HALF the rotor's z-extent — an 11 m jib called a 5 cm gap "touching" (FIXED)

**FIXED 2026-08-08.** `realize.py::_carry_contact` replaces `eps` with the exact
test `cmn.z ≤ tmx.z`, and `carry_advisories` reads a rotor on a chain of hinges
at ZERO DOF (`_zero_dof_bbox`). `realize.py::_wraps_footprint` silences a pair
whose candidate surrounds the rotor in the plane. Together the three take the
advisory from 21 firings to 12 at the animation tier and from 6 to 4 at the
standard tier, keep all 5 true positives, and add no firing. See `DECISIONS.md`
"I-CARRY reads contact exactly, at zero DOF". The description below is the
defect as it stood, and it explains the numbers in the two entries after it.

`realize.py::carry_advisories` computed `eps = max(0.02, (tmx.z - tmn.z) * 0.5)`
from the ROTOR's z-extent, then used that one number for both the "rises above
the top" test and the "touches the top" test. The intent was a scale-relative
contact tolerance. The consequence at asset scale was not: `tower_crane`'s
`yellow_super` is 14.65 m tall, so `eps` was 7.3 m, and the advisory read a part
7 m clear of the apex as resting on it. Two of the four false positives AF-12
reports on that asset are parts with a real GAP — `beacon_lens` sits 4.8 cm ABOVE
`yellow_super` with air between them, and fired anyway.

The AF-12 fix did not touch `eps`: the bearing test silences all four hits for a
different and stronger reason. The lesson to keep is the shape of the mistake. A
CONTACT tolerance must not scale with one participant's overall size, and a bare
`0.02` names a length in a language with no unit. The repair carries no constant
at all, which is the only form that reads a 0..1 model and an 11 m jib alike.

## An axisymmetry test on a MESH must measure distance to the SURFACE, not to a vertex

`realize.py::_axisymmetric` asks whether a part is a body of revolution about a
joint axis. The obvious test — rotate the vertex set and check it maps onto
itself — fails on every real mesh. A lathed solid is only n-fold symmetric at its
facet count, so a rotation by a generic angle maps no vertex onto any vertex, and
a boolean or a bevel destroys even that symmetry. The working test rotates a
sample of the part's own vertices and measures the distance from each rotated
point to the part's SURFACE (`_bvh_world` + `find_nearest`). A surface of
revolution keeps them on the surface up to the chord sag `R(1 − cos(π/n))`; a
square post throws its corners 29% of its radius clear. The measured separation
is 0.00214 (a 48-facet cylinder) against 0.28925 (a square post) — see
`DECISIONS.md` "I-CARRY and the bearing" for the threshold and the margins.

## A scale-relative contact ratio does not separate `I-CARRY`'s populations

A measurement pass (2026-08-08) enumerated all 661 (joint, candidate) pairs
across the 293 corpus files and classified each of the 28 firings from its
source. Three results, all of which contradict the obvious repairs:

1. A dimensionless ratio `gap / min(candidate diagonal, rotor diagonal)` does
   NOT separate the true positives from the false ones. The true-positive band
   [−0.337, +0.122] lies INSIDE the false-positive band [−0.760, +0.164], and
   the two interleave at seven points. The only usable window is
   0.1222 ≤ k < 0.1367, a factor of 1.12, which removes 2 of 23 false
   positives. The length is not wrong by a factor. The populations do not
   separate on that axis.
2. Mesh interpenetration (`BVHTree.overlap`) removes 10 of 23 false positives
   but loses a true positive, because a joint's authored `rest:` can OPEN the
   gap the defect creates (`loader_arm`'s `gripper_palm` at `rest: 0.4`).
   Measure contact at the joint's ZERO DOF, not at its rest pose. The overlap
   test is also undefined at exact flushness — three zero-gap probes gave 4, 4
   and 0 triangle pairs, because a coplanar pair is decided by triangulation,
   and flush is what `attach` produces.
3. The dominant defect is ORIENTATION, not tolerance. 15 of the 23 false
   positives are the advisory reading the HOST as the rider: a `carcass` on its
   own drawer, an `upper_block` on the sheave in its throat, a `beam_stub` on
   the chain hanging from it. The printed remedy would break those assets. The
   test "the rotor's XY footprint lies inside the candidate's" silences 7 of
   them and costs no true positive.

The advisory therefore reports 5 true positives against 23 false ones at the
animation tier. The bearing exemption above and the contact tolerance are
NEARLY DISJOINT fixes — they share 3 pairs of 30 — so each must be graded on
its own evidence, not credited with the other's hits.

Results 2 and 3 shipped on 2026-08-08, with one correction result 2 did not
predict: see the next entry. Result 1 stands as a refusal — no `k` ships.

## A `slide` rest DOF is a PLACEMENT, so "measure at zero DOF" applies to hinges only

`I-CARRY` reads its rotor at zero DOF, because a hinge's rest rotation can open
the very gap the advisory measures (`loader_arm`'s `gripper_palm` is authored
flush on the forearm's top, and `rest: 0.4` swings the forearm out from under
it). The obvious generalization — read EVERY rotor at zero DOF — is wrong, and
the corpus says so on the first try. `stamp_press` models its ram with the local
zero on the ram's own top face and lets `joint ram_slide … rest: 1` carry it up
the rail; its source says so in a comment. At zero DOF that ram sits at the
world origin, 1.34 m below where the asset shows it, and two new false positives
appear (`columns` and `lower_tie` "seated on" the ram). A `travel` empty is the
same shape of problem: it seats its follower ABSOLUTELY on the curve frame, so
removing it gives a pose the author never wrote.

`realize.py::_hinge_chain` therefore applies the zero-DOF reading only when
every joint from the rotor's joint up to the root is a hinge. Measured over the
661 corpus pairs: hinge-only removes 9 of 16 false positives at the animation
tier and adds no firing; zero DOF on every kind removes the same 9 and adds the
two `stamp_press` false positives.


## A STALE `ide/src/wasm/` bundle drops arguments SILENTLY — a rebuild is not optional

Found while surveying the static-IDE port (2026-08-08). `ide/src/wasm/` is
generated by `rust/aitna-wasm/build-wasm.sh` and is GITIGNORED, so a checkout
has no copy until somebody builds one — and an OLD copy is worse than none.

wasm-bindgen's ES-module glue writes one JavaScript function per export, with
exactly the parameters the `.wasm` it was generated from declares. JavaScript
discards extra arguments at a call site without a word. So when the Rust export
grew from four parameters to six (`realize_glb_with_overlays` gained
`clips_json` and `profile`), a page running the older bundle kept accepting six
arguments and kept using four. The `#target-select` dropdown was INERT: every
browser-built GLB came out `generic` whatever the user picked, and nothing —
not a throw, not a console warning, not a diagnostic — said so.

The failure mode is general, not specific to that parameter: ANY parameter added
on the Rust side silently does nothing until the bundle is rebuilt. Two guards
now exist, and both are cheap:

- `ide/test/wasm-smoke.mjs` asserts `version()` and
  `realize_glb_with_overlays.length === 6` BEFORE any other check, because every
  later check is meaningless against a stale binary.
- `ide/src/main.js::loadCore` reads the same two values from the worker at
  start-up and writes `stale wasm bundle` into the build pill on a mismatch.

**`npm run build` in `ide/` now builds the core first** (2027-01-01). Before, it was
`vite build` alone, and it put the old core in the page. The two guards did not help:
they compare a version and one arity, and a core of an older commit can have both. On
2027-01-01 that cost a run of the browser tests: 14 tests failed on a merged branch, because
the core was from before the merge. Cargo decides if the core is fresh, so no list of source
files can go stale. `vite build` alone, `test:unit` and `test:browser` still use the core
that is there.

## The Rust compile has no `source_root`, so an IMPORTED node's `source_ref.path` is ABSOLUTE

`ir.compile_ir` takes a `source_root` and relativizes every provenance path
against it, which is why `/api/ir` hands the IDE `lib/arm.aitna` and not
`/home/…/designs/lib/arm.aitna`. `compile::compile_static_in_with_resolver` has
no such parameter: it stamps whatever path the resolver resolved.

In the browser the resolver is confined to a VIRTUAL root, `/ws`, so an imported
node comes back as `path: "/ws/interactive_smoke_imported.aitna"`. The IDE
matches `source_ref.path` against the path of the buffer it has open. A `/ws/`
prefix matches nothing, so selecting an imported part stopped opening the file
that declares it — and it failed by doing NOTHING, which is the hard kind to
see. The `ide/test/interactive-smoke.mjs` cross-file rewrite case caught it.

`aitna-wasm` strips the prefix at the boundary (`relativize_paths`, walking the
envelope for `"path"` keys). That is a boundary patch, not a fix: the core still
cannot express "relativize against this root". `TECH_DEBT.md` carries the exit.

## `ir.compile_ir` prints its SKIP notes to STDOUT — a JSON harness must redirect

`grammar_freeze/ide_envelope_ref.py` emits one JSON document on stdout. Over a
ten-file subset it worked; over the whole corpus the document came back
unparseable, starting with `  ! part 'g' skipped: EvalError: …`.

`ir.compile_ir` reports a dropped part with a plain `print`. Those lines
interleave with the payload of any harness that writes to stdout. The fix is one
line — swap `sys.stdout` for `sys.stderr` around the work and restore it for the
final `json.dump`. Any new Python harness that emits a document on stdout needs
the same guard.

## A worker-abstraction refactor left two `__ideTest` hooks calling globals that no longer exist

Found while landing static-IDE Parts 6–8 (2026-08-08). Part 5 replaced the
IDE's single `wasmWorker`/`wasmGen`/`respawnWasmWorker` globals with the
`compileClient`/`buildClient` pair (`main.js::makeWorkerClient`). The refactor
updated every CALL SITE on the interactive path — but two `window.__ideTest`
hooks, `getWasmWorkerState` and `respawnWasmWorkerTest`, still read the old
names. JavaScript does not evaluate an arrow function's body until it is
CALLED, so `getWasmWorkerState: () => ({ hasWorker: !!wasmWorker, … })`
type-checked, committed, and sat silent — a `ReferenceError` waiting for the
first test that actually called it. None did; no smoke exercises either hook.

Same shape of bug, same day, elsewhere in the file: `Mod-s` was bound to
`saveFile()`, a function that was renamed to `exportSource` in an earlier pass
and never existed under the old name in this file. `Ctrl-S` had been broken
since that rename — it throws on the keystroke, caught nowhere, so a user
would see nothing happen and no console error unless DevTools was open to a
tab that kept it.

**The general shape:** a rename or a refactor that greps the FILE for call
sites will miss a reference that lives only inside a function body never
called by anything under test — a keymap binding evaluated lazily, or a test
hook nothing exercises yet. Grepping the whole file for the OLD name (not just
"call sites the refactor touched") is the check that would have caught both;
neither bug produced a build error, a lint warning, or a failing test until
this session added the first coverage for either path.

## The browser's `CompressionStream('deflate-raw')` is a few percent worse than Python's `zlib` level 9

The static-IDE plan's §6.2 share-link character counts were measured with
`zlib.deflateRawSync` at level 9 (Python, on the server side of the original
survey). `ide/src/share.js` compresses with the BROWSER's
`CompressionStream('deflate-raw')`, which carries no level knob — the spec
leaves the compression level to the implementation. Measured over the same
four assets the plan names (`ide/test/share-roundtrip.mjs`): 23 to 49 encoded
characters MORE than the plan's figures, a delta that grows slowly with source
size and stays under 1% of the 8,000-character cap even at the corpus maximum
(harbor_crane: 5,872 planned vs 5,921 measured). Not a bug — every browser
tested (V8, the engine behind Chromium) produces a valid, standard-compliant
`deflate-raw` stream; it is simply not tuned to zlib's level 9. A porter
comparing a browser-measured share-link length against a Python-measured
baseline should expect this gap, not chase it.

## Editing a CORPUS FIXTURE'S COMMENT moves the provenance goldens — a doc-only edit is a mesh-gate change

`aitna/eval/programs/*.aitna` (and its flat twin under `rust/aitna-core/tests/corpus/`)
back the byte-exact provenance goldens. Those goldens pin line and column, so ANY
edit that changes a line COUNT shifts every span below it — including a comment.

Bit us on 2026-08-13: correcting a four-line comment in `edges_probe.aitna` to five
lines shifted the shape below it by one line and broke
`edges_probe_provenance_matches_postfreeze_golden_byte_exact`. The commit shipped
red, because the Rust suite had been run BEFORE the fixture edit and the edit read
like documentation. Fixed by restoring the original line count, not by regolding —
a golden is a contract, and the semantics had not changed.

The rule: a comment edit inside the corpus is a GATE-AFFECTING change. Either keep
the line count identical, or re-run `cargo test -p aitna-core` after it and regold
deliberately. "It is only a comment" is exactly the thought that skips the re-run.

## `_inf_Pipe` synthesizes a call with the piped subject at `pos[0]` — a rule about positional arguments fires on piped code

`a |> f(b)` is inferred as `f(a, b)`: `_inf_Pipe` (`checker.py`) builds a synthetic
`A.Call` with the left operand PREPENDED to `pos`, and `infer_pipe` (`sem.rs`) does
the same. So any checker rule that reasons about `e.pos` sees a positional argument
the author never typed.

Found on 2026-08-13 while gating "the body rides `of`": the rule refused a body in a
replicator's positional slot, and it correctly caught `cube(1) |> mirror(x)` — but
its MESSAGE described a positional slot that appears nowhere in the source. The fix
is not to exempt piped calls (the piped spelling is genuinely broken — it reaches the
realizer as "unsupported transform 'mirror'"); it is to know which form you are
looking at. Both front ends now carry a `_piped` tag / `piped_call_depth` counter set
by the pipe inference, so a refusal can name the pipe instead of a slot.

If you add a rule that reads `pos`, decide what it should say when the argument
arrived through `|>`. It will fire there.

## One shape body is evaluated SEVERAL times per build — anything you collect during evaluation must be keyed, not appended

Found on 2026-08-13 while building the AF-14 instance-context records
(`aitna/instance_records.py`). A collector that appends one record per stamped
copy does not give one record per copy. The solar concentrator's 36 mirrors are
stamped several times over during one compile.

The cause is not a bug. Harvesting an instanced sub-shape re-enters its body
once per FACET: `_eval_subshape_value` (`evaluator.py:3028`) calls `eval_shape`,
`eval_rig`, `eval_materials` and `eval_anchors`, and then builds a nested
`_assembly_graph_with_instances` for the grandchild finishes. Each of those
walks the same distributions again. The `Env` memo (`env.cache`) prevents the
repeat WITHIN one evaluation, not across five of them.

So a side-channel collected during evaluation must be idempotent by
construction. The records are keyed by the copy's path and the first sighting
wins, which is de-duplication rather than a choice: two sightings of one path
describe the same copy. If you add another such channel — a trace, a profile, a
provenance overlay — key it the same way and do NOT count evaluations.

The second half of the same landmine: a `part` statement is evaluated from TWO
sites. The parts phase (`_eval_assembly_graph`) evaluates every `PartStmt`
directly, and `_resolve_def` evaluates one on demand when another part
references it by name. A path built by pushing a scope in both places files
`a`'s copies under `b` for `part b = … a …`. `instance_records.part_scope`
therefore truncates back to the innermost open copy before it pushes, so a part
statement is always the root of its own path inside the shape instance that
declares it.

## An infix node's end span is the PARSER POSITION, not the merge of its operands

Found on 2026-08-13 while porting the AF-14 instance records to `aitna-core`.
The record's `call_args[].source_ref` is the first thing on the wire that reports
an arbitrary EXPRESSION span, and two of 408 corpus shapes disagreed by exactly
one column: `drive + leg_index * (tau / 6)` ended at column 142 in Rust and 143
in the reference.

The cause is a difference of law. `Parser._finish`
(`aitna/parser_postfreeze.py`) stamps `end_line`/`end_col` from the last token
CONSUMED when the node is built. A parenthesized group is not a node — both
parsers return `items[0]` un-re-spanned — so the `)` belongs to the ENCLOSING
node. `parser.rs` used to build an infix node's span by merging its two operands'
spans, which drops that `)`.

`parser.rs` now takes the reference's law: `infix_span` starts at the left
operand's start and ends at the parser position `position!()` reports once the
right operand is read (`fold_bin_ops` / `fold_range` / `fold_pipe`, and the
non-associative `cmp` rule). `ir_equiv` held at 408/408 across the change, which
says no wire `source_ref` had been reading a span that ended in a closing
parenthesis. The next one would have.

If you add a span-reporting field, do not derive it by merging children. Report
the parser position.

## An imported `fn` runs in ITS module's file — and a span collected inside it is measured against THAT text

The same port, the same day. `mounted_bracket.aitna` imports `hw.flange`, whose
body holds a `place (ring …)`. The reference records that copy's provenance
against `lib/fasteners.aitna` — the module's own text and the module's path —
because it evaluates an imported `fn` in a per-module `Env(..., source_path=
mod.path)`. The Rust port held ONE `Env` and lent it the module's scope
(`call_module_fn`), so it mapped the module's byte offsets into the IMPORTER's
text and produced a span pointing at nothing.

`ModScope` now carries its module's source text and path, and `call_module_fn`
opens `instance_records::push_file` for the duration of the call. The same
latent fault sits in `eval::MidScope`, which names the text a `material(…)`
`mid` is minted against: a `material` inside an imported `fn` mints against the
importer's text today. It is invisible only because `canonical_material_ids`
rewrites every minted token to `m0`, `m1`, … before the wire. If you make a
`mid` observable, fix that too.

## The geometry review's contact analysis reads a mesh the renderer does not — and a joint list the build does not


**Status 2026-08-13: classes 1 and 2 are FIXED** — `_logical_relations` reads
`assembly_joints`, and `_mesh_islands` reads `loop_triangles`. The pins retire
at the next `aitna/golden/geo_review/` bake (TECH_DEBT owns the entry). Class 3
(`tangency`) is still a RULE question.

The port of `W-FLOAT` to Rust (`rust/aitna-core/src/review.rs`, 2026-08-13)
graded 291 corpus assets against the Blender review. It found 54 advisories the
two sides disagree about, and in three separate classes the REFERENCE is wrong.
All three come from the same root: `render.py`'s review reads its own private
view of the model instead of the one the renderer builds. Read this before you
trust a `B-*` verdict, and before you "fix" a port that disagrees with it.

**1. The articulation exemption is blind to an instanced sub-rig.**
`_logical_relations` builds its `artic` set from `E.eval_joints(sd, …)` on the
TOP-LEVEL shape. When a shape's parts come from an instanced sub-shape, that
call returns an EMPTY list. Measured on `instance_probe`: `build()` emits
`deck`, `rotor__hub`, `rotor__vane`, and `eval_joints` returns `[]` — so the
hinge-driven `rotor__vane` is not exempt and reads as floating. The asset IR
carries every joint of every copy (`ir.joints[].part`), which is why the Rust
port is silent on the same part. 42 of the 63 pinned divergences are this.

**2. A non-convex face is fan-triangulated, so a bore fills in.**
`_mesh_islands` triangulates each face with a naive fan
(`tris.append((fv[0], fv[k], fv[k+1]))`). A fan of a NON-CONVEX polygon covers
area the surface does not have — including the hole of a bored cap. A part
passing through that bore then reads as interpenetrating the part it clears.
Measured on `hydraulic_ram`: 240 overlapping triangle pairs between
`body__body` and the rod that passes through its bore with 0.043 of clearance.
The realizer's own `bm_polygon` ear-clips and has a test for exactly this
(`non_convex_polygon_ear_clips_to_its_own_area`); the review's private
triangulation does not.

**3. A zero-clearance contact is not decidable across the two kernels.**
When two parts touch EXACTLY — no interpenetration, and no vertex of either
within `eps` of the other's surface — the verdict rests entirely on the exact
triangle-triangle test. Blender runs it on f32 mesh coordinates, the port runs
it in f64, and they answer differently. Measured on `conveyor_segment`:
identical vertex counts, identical vertex-to-face distance to six decimals, 0
overlapping pairs against 6. An advisory that flips on 1e-7 of geometry is a
fragile RULE. Do not chase it with a tolerance; a rule that needs one is the
finding.

A fourth trap for anyone porting the rest of the ladder: `_contact_analysis`
bails to an EMPTY contact graph above 600 islands, which turns every unrelated
part into a `W-FLOAT`. That cap is a VERDICT, not an optimization, so a port
must reproduce it — and must therefore agree on the island count.

`grammar_freeze/geo_review_equiv.py::KNOWN_DIVERGENCES` enumerates every case
with its measurement; `TECH_DEBT.md` owns the fixes.

## The exact `W-ZFIGHT` kernel: five things that look wrong and are not

`aitna/coplanar.py` and `rust/aitna-core/src/exact2d.rs` are one algorithm in
two languages (DECISIONS, the two ratified `W-ZFIGHT` entries). Five points cost
a session each; read them before you change either file.

**1. Grouping on the exact plane key REPLACES the neighbor-bucket filter, and
that is not a shortcut.** The ruling says the rounded key stays as a candidate
filter that must probe its neighbors so a tie cannot hide a pair. The canonical
exact tuple `(A, B, C, D)` groups coplanar co-facing faces with no bucket at
all, which is the limit of that requirement. Do not re-add the rounded key to
the verdict; it survives only in the advisory message.

**2. A Blender POLYGON can fail the exact planarity test, and then it has no
plane of its own.** `face_plane` builds the equation from the first
non-collinear vertex triple and then checks EVERY vertex against it. A polygon
whose vertices are not exactly coplanar cannot group with anything as a whole,
so the cross-part rule files its TRIANGLES separately, each under its own exact
plane — which is exactly what the port does, because the port only ever sees
triangles. The polygon keeps its key even so: the doubled-face test reads it to
tell a face from its own reverse.

**3. The breakpoint test is what makes the probes canonical, and the cheap
route destroys that.** The candidate abscissae are a SUPERSET of the region's
own vertex abscissae — they carry every interior vertex of both
triangulations. It is tempting to slab on all of them. That puts the probes
back on the input TRIANGULATION and re-creates the `probe-per-face` defect the
ruling exists to remove. `_is_breakpoint` cuts the superset down by the linear
test (an interval end is a linear function of the abscissa across a gap with no
region vertex in it), and only what survives is a function of the region.

**4. Two filters in the region kernel are PROOFS, not approximations, and the
proof rests on the projection.** The projection drops the plane's dominant axis,
so a 2-D coordinate is an f64 coordinate copied verbatim — exact. `_tri_span`
therefore decides which side of the vertical line a vertex lies on in floating
point, against a TWO-ULP bracket around the abscissa, and only pays rational
arithmetic for a vertex inside the bracket. `_boundary_edges` drops an edge only
when exactly two triangles share it on OPPOSITE sides, which proves it interior
to that part's own union. Both were measured, not guessed: without them
`align_probe` took 64 s and `carousel_lamp` 109 s in the debug `aitna review`,
against 33 ms and 184 ms before the rule changed.

**5. `Rat::to_f64` must divide BEFORE it truncates.** Scaling the numerator and
the denominator down to 53 bits independently and then dividing in `f64` looks
right and is not: it throws away the numerator's low bits. `0.1` came back as
`0.09999999999999987`, 14 ulp out. The port takes the quotient as a ~60-bit
INTEGER first (`divmod_mag`) and then applies the binary exponent with
`ldexp`. The reference has no such trap — CPython's `int / int` is correctly
rounded — so a port that copies the reference's shape rather than its result
gets this wrong.

## `W-ZFIGHT` reads a MESH where it claims to read a solid


**Status 2026-08-13: measurements 2 and 3 are FIXED** — the plane key and the
exposure test now read exact predicates (DECISIONS, the two ratified `W-ZFIGHT`
entries). The numbers below stay as the evidence that produced the ruling;
measurement 1 (`mesh-not-solid`) is still live.

The port of `W-ZFIGHT` (`rust/aitna-core/src/review.rs`, 2026-08-13) reproduced
211 advisories over the corpus and disagreed on 9. None of the nine is a
coincidence the two kernels see differently. Each is the rule reading something
that is not a property of the solid. Read this before you trust a `W-ZFIGHT`
verdict, and before you widen a tolerance to make one agree.

**What IS solid-invariant, and is safe to port.** `_world_faces` buckets a face
by `(round(n̂, 2), round(n̂ · c, 3))` on the SIGNED normal. Both halves survive a
re-triangulation: `n̂` is the face's plane normal, and `n̂ · c` is the plane's
signed OFFSET, because the centroid `c` lies in the plane. A triangle of a
polygon therefore lands in the polygon's own bucket. That is what lets a
triangle-soup realizer reproduce a rule written against Blender polygons at all.
The SIGN is the whole rule: two coincident faces that point the same way
z-fight, and two that point opposite ways are a stacked interface.

**1. A doubled coincident face is a fact about the MESH, not the solid.** The
within-part half asks whether one face lies exactly on another. A boolean leaves
such a pair in one kernel and not in another, on identical solids. Measured on
the former `sensor_tower` (replaced 2026-12-28): Blender builds `sensor_low` as 124 polygons carrying ONE doubled
`+Z` face at `z = 1.95`, centroid `(0, 0, 1.95)` — the union of the base plate
and the yoke left it — and the port builds the same solid as 780 triangles with
no coincident pair at all. Measured on `tower_crane`: the reference's
`base_static` is 36 polygons with one doubled `−Z` face at `z = 0.28`, the
port's is 84 triangles with none. The cross-part half shows the same on
`cobble_tile`: the reference's `cobbles` carries 816 polygons in the plane
`n̂ = (0, 0, 1)` at `0.03` — the base's own top plane — and the port's carries
NONE there, its nearest axial planes being `−Z` at `z ∈ [0.007, 0.014]` and `+Z`
at `z ∈ [0.046, 0.053]`. The two `cobbles` meshes have the IDENTICAL AABB: the
solids agree, the meshes do not.

**2. The plane key is a decimal grid, and real geometry sits on its edges.**
`round(n̂ · c, 3)` puts two faces `5e-4` apart in one bucket or two, and a design
value that lands exactly on a bucket edge is decided by the last bit of a float.
Measured on `conveyor_tee`: the two out-lane cleats share the plane
`n̂ = (0.71, 0.71, 0)` whose exact offset is `−0.1775`, a tie at the third
decimal. The port computes `−0.17750000000000007` for one face and
`−0.17749999999999977` for the other, which round to `−0.178` and `−0.177` and
land one bucket apart; the reference's f32-derived centroids put both at
`−0.177`, so the pair z-fights there and not here. Measured on `orbital_dock`:
the lens's bottom plane is at `2.5605`, another tie; the port's normalized
normal gives `2.5604999999999998 → 2.560` and the reference gives
`2.5605 → 2.561`, so the port buckets the lens with the drum and the reference
does not. The advisory flips on `2e-16` of geometry.

**3. The exposure test samples ONE point per face.** A coincident region that is
partly buried reads as buried on a coarse mesh and as exposed on a fine one,
because the probe is the face's own centroid lifted `1e-3` along its normal.
Measured on `tower_crane`: `dark_super` and `yellow_super` share the plane
`n̂ = (0, 0, 1)` at `12.0` in BOTH kernels; the reference holds 1 polygon there
against 4, probes those 4 points and finds every one buried, while the port
holds 46 triangles against 80, probes more of the same region and finds an
exposed pair.

**4. The "same spot" test is a `1e-4` centroid grid — and that one WAS a port
defect.** `_doubled_face_advisories` calls two faces stacked when their
centroids round to the same `1e-4` cell. On a Blender polygon that is a safe
proxy for exactness; on a triangle it is not. The first port graded five parts
as doubled that carry no doubled face at all — `console`'s `indicator_row` has
two DISTINCT slivers of area `8.1e-6` whose centroids differ by `1.4e-5`, and
`hanging_chain`'s `chain_body` two of area `1.2e-7` differing by `4.3e-5`. The
advisory CLAIMS the faces are stacked exactly, so the port now tests exactly:
same three vertices, same facing, with the grid kept only as the bucket. That
removed 10 false advisories and cost none.

The lesson for the rest of the ladder: before porting a `B-*` predicate, ask
what it reads. `W-EMPTY` reads a solid. `W-FLOAT` reads a solid. `W-ZFIGHT`
reads a mesh in three places, and each one is a place the two kernels can
disagree while denoting the same form.

**5. The reference's transform does float32 ARITHMETIC (2026-10-19).** On
`test_geo.py`'s `ZF_DECAL`, the floor top (`0.1/2`) and the decal top
(`0.04 + 0.01`) are one design value, and they key to two exact planes,
`(0, 0, 268435456, 13421773)` and `(0, 0, 67108864, 3355443)`. The reference
is silent where Blender z-fights; the f64 Rust port fires. The cause is NOT
that Blender stores vertices in float32: `f32(0.04 + 0.01) == f32(0.1/2)`.
The decal's key is exactly `f32(f32(0.01) + f32(0.04))`. `realize.py::_bake`
and `_xform_mesh` convert the composed f64 `G.Mat4` to a float32
`mathutils.Matrix` (`_m4`) and Blender applies it to float32 vertices, so every
transform adds a float32 rounding. The residue is about `4e-9`, not the
`3e-16` the ratified rule measured in f64. Two consequences. First, applying
the f64 matrix in Python and writing each vertex once removes the residue
without a tolerance (the plan's Part 0.1). Second, quantizing Rust's FINAL f64
mesh to float32 would NOT make Rust miss the decal, because it rounds `0.05`
once; an earlier note said it would. The design is
`agent-plans/2026-10-19-zfight-visibility-precision.md`.

## `I-SEAT-APPROX` is not a geometry rule — it is a side channel from the compile

`I-SEAT-APPROX` reports that the depth law DECLINED to compute a seat's inset
(`DECISIONS.md`, "§F.1 closed"). Nothing in the finished geometry says that
happened: the seat falls back to origin-at-frame, which is a legal placement.
The reference collects the rows while the seat pass runs, on
`graph.seat_declines`, and publishes them on `E.EVAL_SEAT_DECLINES`; the port
does the same on `crate::seat_declines`, which the CLI opens around the compile
and hands to `review()`.

Three rules of the reference decide which rows exist, and all three are
reproduced. Only a SEATING STATEMENT reports — `_attach_mat` takes the report
list from the `attach` loop and the joint-as-mount loop, so a stamping `by:`
seat and a distributed attach decline silently. Only the TOP-LEVEL shape
reports — an instanced sub-shape is evaluated through `eval_shape`, which never
touches the process-global sink, so the port records only at compile depth 1.
And a seat that named NO face port and NO charted host never asked the law for
depth, so it declines with no row at all; the order of the three tests in
`_seat_inset` is therefore observable, and the port follows it.

## `gen_sem.py` WRITES by default — a bare invocation pruned 21 committed cases

Found 2026-08-13, during the corpus re-author. `grammar_freeze/gen_sem.py`
does not follow its siblings' contract: `gen_conformance.py` and `gen_ast.py`
verify by default and write only under `--update`, but a BARE `gen_sem.py`
run writes, and it PRUNED 21 files out of `rust/aitna-core/tests/sem_cases/`
(restored with `git checkout`; no harm landed).

The mechanism (read 2026-08-13, `main()` step 3): `sem_cases/` is a fully
GENERATED directory — the in-script `BOUNDARY` list is its single source of
truth, and the committed tree confirms that (122 fixtures = 122 MANIFEST
rows, every one in `BOUNDARY`; no hand-added drift). The defect is the write
order: the script WIPES the whole directory first, then verifies and writes
each case one at a time, and `return 1` on the first case the reference
fails to verify. A mid-edit checker therefore leaves the directory
part-written — that is where the 21 missing files came from. Two exits, both
small: build and verify every fixture in memory BEFORE touching the
directory, and give the script the siblings' verify-by-default / `--update`
contract. Until then: never run it against a tree whose checker is mid-edit,
and inspect `git status` after any invocation.

## The boolean kernels guarantee topological validity, NOT crossing-freedom

Measured 2026-08-13 by a differential against locally-built upstream C++
Manifold v3.5.2 on the identical f32 input (the `desk_fan` rotor blades —
three thin same-slab extrusions on one coincident pivot). Upstream's
`Boolean(Add)` succeeds with `NoError` and the correct volume (agrees with
`manifold-rust` to 6 significant figures), and its raw output STILL carries
noise-floor proper-crossings under `csg.rs::self_intersects`' exact-strict
predicate: 9 pairs on `b0∪b1` (min magnitude 1.0e-18), 44 on the full
union. Upstream's symbolic perturbation resolves the boolean's own
classification ties; it never promises the output soup is crossing-free —
its own `Perturb3` gear test asserts only Status, Genus, Volume and
SurfaceArea. A plane through three f32 points is not f32-representable, so
a fourth f32 point sits 1e-14 off it BY CONSTRUCTION at a degenerate seam.

The consequence: `check_operand`'s self-intersection refusal is correct for
meshes arriving from OUTSIDE the kernel, and STRICTER than the contract for
the kernel's own read-backs. Do not read a `boolean operand a
self-intersects` on an accumulator as kernel breakage, and do not chase it
with a tolerance. `manifold-rust` carries one real, acknowledged gap in the
same input class — its port of the gear test is `#[ignore]` pending
BatchBoolean precision (`src/manifold_tests/complex.rs:283`), and the crate's
3-way fold output went non-manifold where upstream's stayed valid — so the
gate stayed as the guard against that. **Since 2026-12-28, with `manifold-rust`
0.10.0, the kernel's own output skips the crossing test, and `csg::boolean` proves
that each result is closed** (DECISIONS, "The kernel's own output skips the crossing
test, and a review rule reports it"). The structural fix for the input class
is upstream of the kernel entirely, and it SHIPPED the same day: a weld/union
group of same-slab extrusions composes as an exact 2-D union and extrudes once
(DECISIONS, "A same-slab extrusion group composes in 2-D, not in the 3-D
kernel"; `realize::compose_same_slab_group`).

**The frame of a boolean decides how often the seam occurs (2026-12-28).**
`realize_in` pushes an `Xf` down to the leaves, so a union below a rotation
meets the kernel with rotated leaves. Rounding to f32 takes the vertices of one
flat cap off their common plane, and the kernel then keeps the cap as many
faces. A round boss on a round cap keeps a vertex wherever a cap triangle's edge
meets the boss wall. That vertex lies about 4e-9 past the wall, and the next
boolean refuses the operand. MEASURED on 60 random rotations for each of four
nestings: the boss on the cap was refused for 32 of 60, the other three for
none. The former `sensor_tower` head is this shape, and 6 of its 8 `W-DETACH`
builds failed. The exit is the one the same-slab route uses: compute the boolean
in the frame that the author wrote and place the result once
(`realize::authored_frame`, AF-57). Two sessions found this defect on the same
day. The tests for the head are
`realize::tests::a_turned_union_is_a_clean_operand_of_the_next_boolean` and its
weld twin. One case stays open: an operand that is degenerate in its own frame.

## `manifold-rust` before 0.10.0 folds a face that has two or more holes

Found 2026-12-28, on the perforated deck of the new `sensor_tower`. A face with
holes is filled in two steps: a bridge joins each hole to the outline, and an ear
clipper fills the result. The C++ kernel joins the holes in order of their
rightmost point, from right to left, so no bridge crosses an earlier one.
Version 0.9.2 of the port joined them in contour order. A bridge then crossed
another hole, and the fill folded over itself and covered holes.

**No volume gate can see it.** The signed areas of a folded pair cancel, so the
volume of the solid is correct. This is the identity of "A bevel's face
substitution breaks over a HOLE" again. The test that works compares the sum of
the ABSOLUTE areas of a face with its signed area.

MEASURED with 0.9.2: a plate cut by a 6 by 6 grid of drills had one face with 3.03
times its own area. A flat disc with a ring of holes was wrong for 115 of 120
random rings, and its extrusion could have twice its volume, because a folded
triangle also turns a vertex normal over. With 0.10.0 all 120 are correct, and
the ε mesh gate moved no other part of the corpus. The 2-D route now refuses a
folded fill by name (`csg::fill_contours`). The tests are
`a_drilled_plate_has_no_folded_face` and `a_perforated_region_has_no_folded_fill`.

**A second trap of the same import.** The kernel drops degenerate slivers when it
imports an operand. `csg::per_face_ids` (now `kernel_faces`) paired the triangles of the
two sides and gave up when the counts differed, so ONE dropped sliver discarded the provenance
of the whole operand. Each `finish (faces from …)` on it then painted nothing,
with a `W-FINISH-EMPTY`. Now only a triangle without a partner falls back.

## Two calls of one `fn` shared one face identity

Found 2026-12-28, by the material differential. `Env.eval` stamps a node with the
source span that made it. A node of a `fn` body has the span inside the body, so
each call gave the same identity, and `finish (faces from a)` with `a = tube(1)`
also painted `b = tube(2)`. On `sensor_tower` the reference painted the whole shaft
with the colour of the marking band, and each camera barrel with the light of the
status lamp. The identity now includes the call site (`evaluator._CALL_SITE`). The
new vector agreed with the Rust vector to six digits, and Rust had never seen the
fix. A name of the enclosing scope is evaluated outside the chain of calls, or its
identity would depend on who reads it first.

## Equal nodes of two operands shared one face identity

Found 2026-12-28 on the hexapod (AF-110), fixed 2026-12-29. The IR wire has no source spans, so the
Rust identity of a face is a hash of the STRUCTURE of its node. A `finish … region` target is matched
by structure too, but the set of its ids holds each node BELOW it. Two bevelled slabs of different
thickness hold the same `quad`, so `faces from` one slab also took the flat faces of the other.
`select.rs::part_ids` now names the parent as well, for a node that occurs more than one time in the
part. `realize_part` holds these ids for the time of one realization, by the address of the node, and
`target_ids` reads the same ids back. Two rules follow:

- Realize a part through `realize_part`, or its ids and those of `target_ids` can differ.
- A copy of a node that the realizer makes has another address, so it gets the structural id.
  `target_ids` holds that id too.

The defect needed two operands with a shared leaf, and no GLB of the 349 programs of the corpus
changed with the fix.

## A `segment` is a tuple as a value and a `Path` as a field

The reference holds a `segment` as `("segment", a, b)`, so an axis can read its ends. `geo_to_json`
wrote that tuple as a bare array for a section or a profile, and the Rust reader has no such node
(AF-282). `evaluator.py::_seg_path` now makes the `Path` where the segment becomes a field. In the
other direction, Rust put an `Xf` round a moved segment, and the reference moves the two ends
(AF-193, `eval.rs::apply_mat_place`). `segment_fields_probe` holds each field in both kernels.

## The first corner of a non-convex face can point the wrong way

Found 2026-12-28. `coplanar.face_plane` took the normal of a polygon from its
first three vertices that are not on one line. On a non-convex face that triple
can stand at a reflex corner, and the key then faces INTO the solid. The underside
of the perforated deck of `sensor_tower` keyed as a face that looks up, and
`W-ZFIGHT` reported the hidden joint below it. The witness now gives the line of
the normal, and the area vector of the whole loop gives its sense. The Rust twin
reads triangles only, so it never had the defect, and only the differential could
see it. The test is `_reflex_face_fails` in `aitna/test_coplanar.py`.

## Blender's exact solver drops faces on some placements, and says nothing

Measured on the new `sensor_tower`, 2026-12-28. The mesh differential found ten
parts where the two kernels disagreed. Rust was right on each one. Blender lost a
barrel of the camera at ONE position and had it again 2 mm to the side. The
causes were edges that almost coincide: a barrel that ends on the start of a
rounded corner, a beam that ends 3 mm inside a rim, a hole that a patch fills and
a cut opens again. Compare the volume and the open edges of each part in the two
kernels before you trust a render of a new asset.

## A strut cap's exact plane key is WITNESS-SENSITIVE, not shape-dependent

Corrected 2026-08-14; the first reading (2026-08-13, "the strut miter cut is
shape-dependent, `_align_z`'s branches") is FALSIFIED by direct measurement:
`_align_z`/`_strut` produce the bit-identical transform for every member
shape and thickness — `d`, `L` and `mat` never read `shape` or `t`.

The real mechanism: `face_plane` derives the exact key from a witness triple
of REALIZED vertices, and IEEE-754 cannot guarantee bit-exact coplanarity
for a rotated, non-axis-aligned point set. On `truss_probe`'s node, the true
analytic cap normal has Y-component exactly 0; a box cap reproduces that
exactly only because its witness triple contains two corners sharing local
(x, z), which cancels the cross-product's Y-term as `a·b − a·b`. The cyl
cap's 32-gon has no such coincidence (spurious B up to 1.6e-4, varying per
triangle of Blender's own triangulation), and even box caps at DIFFERENT
thickness key apart by 3.2e-7. The Rust port's caps happen to key
bit-identically across members, so the port fires four W-ZFIGHTs the
reference cannot see — pinned as `f64-exactness` (the fitted-plane face of
that class). No quick fix exists: a mirror-pair vertex construction zeroes
the spurious component but still misses the analytic plane by ~1e-15 and
does nothing across thicknesses. The exit is the ANALYTIC plane — the cap
carries the plane the construction meant, which is rider 7 of the
resolution-invariance plan, with strut caps as a named consumer.
## `revolve` of a FILLED Surface sweeps the fan's internal diagonals

Found 2026-08-13 by the sensor_dome exposure divergence; measured on Blender
5.2.0, FIXED 2026-08-14 (dissolve the fan to its boundary n-gon before the
SCREW, strip the zero-area on-axis wire after). `_bm_sector` alone realizes
a filled `Surface` as a triangle FAN — `disc` builds a single n-gon
(`create_circle(cap_ends=True)`) and was never affected, so turbine_intake
was clean all along. The `Revolve` arm (`realize.py:2005`) handed the fan
mesh to the SCREW modifier — which sweeps EVERY edge, the internal
`center→rim` diagonals included. When the fan pivot sits ON the revolve axis
(`sector |> rotx(pi/2) |> revolve(tau)`, the idiomatic hemisphere), the
swept diagonal copies collapse at the axis into 576 winding-flipped internal
web faces: 0 boundary edges (so `closed` stays true-looking), 577
non-manifold edges, and a ray-parity `inside` test miscounts near them —
that is the sensor_dome `mesh-not-solid` pin's whole mechanism. Control test: the identical
profile as one n-gon sweeps CLEAN through the same SCREW call. The fix is
in the realizer, not the asset: dissolve the profile's coplanar fan into its
boundary face before SCREW; the one residual at the collapsed pole was a
face-less wire edge, now stripped. Corpus blast radius: sensor_dome alone
(11 revolve call sites swept, 10 byte-identical).

## The bevel must not move a boundary vertex ALONG its own face's normal — an exact predicate dies at 1e-18

Found 2026-08-14 while closing the `bevel-no-flat` pins. `bevel.rs` builds a
corner point as `X = V + (w/S)·(â + b̂)`. In exact arithmetic that offset lies
in the region's own plane, because `â` and `b̂` are directions of the region's
boundary edges. In f64 it does not: each unit direction carries a rounding
residue along the normal, and the scale `w/S` multiplies it up to about 1e-18
on a corpus-sized part. That is invisible as geometry — under the ε mesh
gate by twelve orders — and fatal to `exact2d::face_plane`, because
`V[m] + 1e-18` rounds back to `V[m]` for some vertices of one face and up one
ULP for others. One flat face then carries one plane key PER TRIANGLE, and
every rule that reads the exact plane (`W-ZFIGHT` first) goes silent on it.
MEASURED on `bench_grinder`: the wheel's beveled cap at `x = 0.23` held 46
facets on 46 distinct keys, none of them the spindle's.

The fix is not a tolerance and not a projection. Where the region's normal is
an AXIS, the port writes the vertex's OWN coordinate back along that axis
(`AXIS_COS`, `corner_points`). That is exact: the corner point's normal
coordinate is the bits the input mesh held, so the beveled face keys exactly
as the UNBEVELED face did. The rule generalizes to any operator that moves a
vertex INSIDE a face — an inset, an offset, a solidify rim — so read this
before writing one.

Two things the same measurement RULED OUT, both of which the first diagnosis
asserted. There is no SDF anywhere in the bevel path: `Geo::Bevel` goes to
`bevel.rs`, and the SDF trio never sees it. And `booster_tile`'s beveled
`base_plate` is BIT-IDENTICAL to the reference's (24 verts, 44 tris, volume
0.056435999) — both consume the side wall at the 0.03 clamp, so the port's
wall is not "rounder than the reference's". That pin's real cause is the f32
quantization asymmetry; TECH_DEBT carries it as its own entry.

## The Blender bake drifts TOPOLOGY on a re-realized shared Solid (fuel_depot)

**Corrected 2027-01-01: the cause was ours.** `_clean_coincident` ran `remove_doubles` on a closed union with vertices
very near to each other, and it tore the mesh in two of the three outcomes. The entry before this one has the numbers.

**Found 2026-08-14, during the stamp_press golden rebake; cause settled
the same day by experiment.** Two bakes of UNCHANGED source do not agree
on `fuel_depot`'s twin tanks, and the drift is topology, not float
jitter: the tanks flap between three discrete outcomes — {1388 tris,
euler -2, open}, {1390, euler 0, open}, {1392, euler +2, closed}.

The cause is NOT aitna state. The first hypothesis — in-place mutation
of a cached realized mesh for the shared `let tank_capsule` — was
FALSIFIED: two independently constructed node graphs for the same shape,
realized in a loop in one Blender process, and single realizes in
fresh factory-startup processes, all show the same flapping. There is no
cache to mutate: `_bm_prim` builds a fresh bmesh per call and `_boolean`
applies a fresh modifier to a fresh object copy. The apparent
"stepping" pattern across bakes was coincidence over three discrete
outcomes.

The real mechanism is already on record: `tank_capsule` unions
`sphere(0.18)` caps EXACTLY tangent onto a `cyl(0.18, …)` end circle — a
zero-margin input on which Blender's EXACT boolean solver is
nondeterministic run-to-run (`RESEARCH.md`, the earlier fuel_depot
tangency entry; `grammar_freeze/mesh_equiv.py` excuses the parts via
`REFERENCE_UNSTABLE`, and the recorded exit is the deterministic
manifold-kernel swap). There is NO true fixed-point golden for these
parts. Do not ratify a fuel_depot golden diff that flips `closed` — it
records the flap, not a change. The 2026-08-14 rebake reverted exactly
that diff.

## A bare-Path slide ADDS s·(b−a) to the built pose — the rail's position never places the part

**Measured 2026-08-14 (eval round r47), after TWO wrong fixes shipped on the
same wrong model.** The rule: a bare-Path `slide` displaces the part by
`s·(b−a)` FROM ITS BUILT POSE. The segment's absolute endpoints are ignored;
only the vector matters. The part must be BUILT at its `s = 0` pose.
Measured with `aitna realize --json` over `rest:` sweeps: crane_trolley's
hoist (built at −travel_half) travels −1.5 → +1.5 exactly; stamp_press's
ram (built with its top at z=0, rail at 0.31..1.65) never reached the rail
— it posed at z·[0.46, 0.90] at rest and dove underground at s=0.

Three people held the wrong model — the belief that the rail's endpoints
carry the part to them: the stamp_press corpus author ("the slide anchor
naturally drives its Z position" — false), the 2026-08-14 "over-plunge"
fix (`8119a28`, which resized the stroke but kept the wrong model), and
the fix's render review, which passed a mid-frame that only LOOKED like
contact. Two r47 cold authors guessed the rule correctly; one avoided it.

Two lessons, both operational:

- **Render review of an ANIMATION must check the extreme poses by
  measurement, not by frame-watching.** `realize --json` over a `rest:`
  sweep gives exact posed AABBs in seconds. A mid-frame that looks like
  contact proves nothing.
- The cheatsheet now states the rule at both Path passages (the ⚠
  "endpoint positions are ignored" block). Before 2026-08-14 the two
  halves of the rule sat 300 lines apart and neither stated the
  consequence.

The stamp_press repair that follows from the correct model: build the ram
at the contact pose (`ram_contact_z`), rest 1 lifts it by the full rail
vector to 0.01 under the crosshead. Verified by measurement at both
stroke ends.

## An OPEN-path sweep realizes uncapped in the reference — and a realize change regolds EVERYTHING

**Found 2026-08-14 by the r47 corpus asset mast_platform.** Its `platform`
unions two `sweep(disc(r)) along (polyline …)` guardrails whose paths are
OPEN (four points, not closed). The reference realizes each as an
uncapped tube, so the union carries boundary: golden `closed=False,
euler=4`. The port caps the sweep ends and produces a closed solid. The
spec DECIDES this: opsem §sweep sorts a Surface profile along a rail as
`Solid{Field}`, and its self-crossing clause names the END CAPS as part
of the tube — the reference violates the normative table. (An author who
wants an open shell sweeps an open PATH profile, which the same table
sorts as a ribbon `Surface{OneSided,Edges}`, uncapped — a halfpipe as a
swept C-REGION correctly ends in flat C-shaped faces.)
The mesh differential pins the three topology fields with the reason
(`_OPEN_SWEEP_CAPS`); the exit is reference-side end caps + a regold.

**Corrected 2026-08-15: this was a misdiagnosis.** `_bm_sweep`
(`aitna/bpy/realize.py`) already caps an open-rail, closed-section sweep —
checked in isolation (a standalone `sweep(disc(0.02)) along
(polyline([(0,0,0),(0,1,0),(1,1,0),(1,0,0)]))`, no other geometry, on the
UNCHANGED sweep code — builds `closed=True euler=2 components=1`,
matching opsem §sweep and the Rust port) and this was true before the
2026-08-14 finding too (the capping code is `5ddcaf16`, 2026-07-02). The
`platform` part's `closed=False euler=4` comes from a step LATER:
`platform = floor ∪ posts_solid ∪ top_rail ∪ mid_rail` booleans the
(correctly capped) rail tube against a post it genuinely intersects — the
guardrail path runs close enough to a post centre (~0.011 apart, radii
sum ~0.03) that the tube and the post overlap by design, not by a hair.
Blender's EXACT solver's own boundary loop for that intersection comes
out SLIGHTLY split — near-duplicate vertices a few `1e-5` apart, not
exactly coincident. The surface is geometrically sound either way
(`volume` matches the Rust port to 6 figures throughout); only the
topology bookkeeping (`closed`, `euler`) reads wrong.

**The split is invisible to Blender's own manifold check.** Measured
directly on `platform`'s bmesh, before and after `_clean_coincident`'s
existing `1e-6` pass: 0 boundary edges, 0 edges with a face-count outside
{1,2}. The two overlapping patches are each individually a clean local
2-manifold — they just occupy nearly the same footprint without sharing
a vertex. `e.is_boundary` (or any `link_faces`-based non-manifold check)
cannot see this; a widened `remove_doubles` at a raw global distance CAN
close it, but a single fixed distance is a tolerance-tuning fragility
this repo refuses (a first attempt bisected to `3e-5` — one step below
`5e-5`, a distance the relief-fuzz seed-3 corpus case then proved
UNSAFE applied unconditionally elsewhere).

**The fix ships as a predicate-gated repair, not a wider global
tolerance.** `_valence_anomalies(bm, dist)` (`aitna/bpy/realize.py`) is a
READ-ONLY diagnostic: it re-welds a triangulated COPY of the mesh at a
coarser `dist` (a grid-hash weld, the same shape as this file's own
`_weld`) and counts edges whose welded vertex-pair multiplicity isn't
exactly 2. `_clean_coincident` runs its coarse `remove_doubles +
dissolve_limit + recalc` repair ONLY when this diagnostic is nonzero, and
keeps the result only if it strictly reduces the anomaly count. A sound
mesh — `floor_posts`, a plain cube, a cyl, every part of `gondola_line` /
`hangar_lamp` / `sensor_mast_array` (the `_CONTACT_RETENTION` corpus,
re-checked unchanged) — reads zero anomalies and never enters the trial,
at ANY `dist`: the gate is structural, not a value picked one step under
a measured breaking point. `mast_platform`'s `platform` goes from
`closed:false euler:4` to `closed:true euler:-10`, matching the Rust
port; `blender --background --python aitna/bpy/test_geo.py` reproduces
the exact pre-change 183-passed/2-failed set (the 2 are pre-existing,
unrelated). The `_OPEN_SWEEP_CAPS` pin is retired; a corpus regold picks
up mast_platform's stale mesh golden.

The lesson: a golden mismatch plus a plausible-sounding spec citation is
not a diagnosis. The isolated construct that the spec text names
(`sweep(disc) along polyline`) must be tested ALONE before blaming it —
here it was already correct, and the real defect was one combinator
downstream. And once the real defect IS a tolerance question, gate the
repair on a predicate that detects the defect's own signature, not on a
single global distance verified only by how far it sits from the nearest
value known to break something else.

**The second lesson costs more.** The Revolve fan-dissolve fix
(`ae36108`) changed Blender's realized face structure for EVERY revolved
part, but the commit regolded only sensor_dome and the float-jitter
riders. The next FULL bake moved five unrelated assets' material
area_fractions (cargo_drum, control_pedestal, gauge_pod, stamp_seal,
tread_plate — `cand=0` slot areas). The rule stands: **a realize-code
change invalidates every golden; regold the corpus, not the assets you
were looking at.** The incremental-bake machinery now enforces exactly
this — the realize version stamp flips every input hash on any
realize-code edit.

**Corrected 2026-08-15: the five fails are NOT the fan-dissolve's.**
The material baseline carried `fail: 5` from `9e2d5bc`, which names the
residue itself ("the relief span-target class") — days before the
fan-dissolve rebake. That rebake moved the five reference goldens in the
8th significant figure only. The lesson repeats the one above: a golden
FAIL that appears in the same session as a realize change is not
thereby caused by it. Read the baseline's own history before you name a
cause. The real mechanisms are in the next entry.

## A `finish` on a raised mark carries no identity on the IR wire — and `faces from X normal:N` lost its narrow in the port

Found 2026-08-15, diagnosing the five material `cand=0` fails above. They
are two unrelated defects, and only one of them is port-side.

**Defect 1 — the port dropped the provenance `normal:` narrow. Port-side,
fixed.** `faces from X normal:N` (opsem §10, "narrowed provenance")
compiles to `{"kind": "provenance", "geo": X, "normal": [nx, ny, nz]}`.
The reference reads both keys — `_polys_from_geo(...) &
_polys_by_normal(...)` in `render.py::_select_polys`. The port's
`finish.rs::resolve` matched on `kind` and never looked at `normal`, so
the region claimed EVERY face the operand contributed.
gauge_pod's `finish (faces from housing_body(normal:(0,0,1)))` therefore
painted 97.4% of the housing instead of its 3.75% dial face, and the
base coat under it read 0. `resolve` now applies the narrow last — after
the relief branch and after the unclaimed-face refusal, where the
reference applies it.

**Defect 2 — a relief-sugar finish target is an EMPTY `MeshData` on the
wire. Not port-side: the wire cannot express the law the opsem states.**
The opsem is explicit (§3.9, `finish <mark>`): a raised mark's faces
resolve "by the relief solid's boolean provenance (prov ids are a pure
function of the relief statement's source span)". The reference obeys it
by stamping the span on a stub — `evaluator.py::_mark_relief_region`
sets `stub._prov = (line, col, end_line, end_col)`. `_prov` is a plain
attribute, never a dataclass field, so `geo_to_json` does not write it.
What reaches a wire consumer is `{"$": "MeshData", "verts": [],
"faces": [], "spans": []}` — the same nine bytes of identity for every
mark on every part.

The port therefore cannot narrow. `finish.rs::relief_span_ids` answers
with the union of ALL the part's relief faces, so on a part with two or
more reliefs the LAST relief-sugar finish applied takes every relief
face and the earlier ones read zero. Measured, and the arithmetic closes
exactly: tread_plate::plate — reference `bright` 0.00926 + `dark`
0.02694; port `bright` 0, `dark` 0.03620 = the sum. stamp_seal::puck —
0.12038 + 0.04876 → 0 and 0.16902. cargo_drum::drum_body — the badge and
slot regions plus the un-finished lid boss all land on the slot's
material. control_pedestal::column — `finish raised_boss with:column_steel`
is applied last, so it repaints the pressed ring and the label panel back
to the base coat and the part reads 100% one slot.

Note which half of the identity DOES ride: `MeshData.spans` is a real
wire field and the interaction-group relief path fills it per face
(`evaluator.py::_apply_relief_group`), so control_pedestal's relief mesh
carries 252 spans on the wire. The solitary-mark path
(`_apply_single_relief`) writes `spans: []` and relies on `_prov`. So the
missing piece is the TARGET's span, and — for a solitary mark — the
relief mesh's own per-face spans.

**CLOSED 2026-08-15** — see DECISIONS.md, "The relief identity rides the wire in
`spans`". Both kernels landed together: a solitary relief's `MeshData` carries
per-face `spans`, a relief-sugar finish target's stub carries the relief
statement's span in the same field, and `finish.rs::relief_target_ids` resolves
the target against its OWN spans. Wire 3.1 → 3.2, the law in
`spec/aitna_asset_ir.md` § "Relief identity". The four assets close.

The exit is a wire change, on both kernels together, not a port repair:
give the stub `spans: [<the relief statement's span>]`, fill the
solitary relief mesh's per-face `spans` the same way the group path
does, and resolve the target against its own spans instead of the
part-wide union. The reference's realized output does not move — it
already stamps the identical id by either route — but the `ir_wire`
goldens do, so it is a reviewed contract change with a
`spec/aitna_asset_ir.md` edit beside it. `ir_equiv` will not accept a
one-sided experiment: `_canon_spans` folds a span list to
first-appearance indices, so a Rust-only `spans: [0]` diverges from a
Python `[]` by LENGTH and reaches FAIL.

The landmine: a Python attribute that is not a dataclass field is
invisible to `geo_to_json`, and the reference keeps working, so nothing
in the Python matrix ever reddens. The gap only appears at a port, and
it appears as a plausible-looking geometry divergence. When a spec law
names an identity, check that the identity is a SERIALIZED field.

## A stale `KNOWN_DIVERGENCES` pin failed `--gate` but not a bare run — the three mesh/material/geo-review differentials now agree

Named in the mast_platform genus pin commit (`31daaad`, 2026-08-15): the
Rust release mesh gate (`rust/aitna-cli/tests/mesh_equiv_gate.rs`) shells out
to `mesh_equiv.py --gate`, which already failed on a stale pin (a
`KNOWN_DIVERGENCES` entry no longer observed — a compare that structurally
skips a field, such as `genus` on an open mesh, never registers a "known
hit", so the entry never fires and is stale by construction). A BARE run —
`python3 grammar_freeze/mesh_equiv.py`, no `--gate` — printed the same
"STALE PIN" line but still exited 0: report mode's exit formula
(`1 if fails else 0`) never consulted `stale_pins`. A contributor iterating
locally without `--gate` saw green, pushed, and only found out from CI. The
same asymmetry existed in `material_equiv.py` (identical structure) and
`geo_review_equiv.py` (`stale_known`, gated only through the baseline
ratchet's `want.items()` loop — a baseline missing the key hid it in
`--gate` too, and report mode ignored it entirely).

**CLOSED 2026-08-15.** All three now redden BOTH exit contracts on a stale
pin: `mesh_equiv.py` and `material_equiv.py` gained a shared `verdict()`
helper (`1 if (fails or stale_pins) else 0` in report mode, alongside the
existing `--gate` formula) that `selftest()` — which already runs
unconditionally at the top of every `main()` call — pins at four corners.
`geo_review_equiv.py` gained the equivalent `verdict()` and an explicit
`stale_known` check in `--gate` that no longer depends on the baseline
carrying the key; its `--selftest` flag checks the same four corners.

## `gen_regressions` grades whatever `rust/target/debug/aitna` binary is on disk — a stale one writes a py≠rust golden without complaint

Found while landing the rotation-pivot package (I-PIVOT, 2026-08-15).
`python3 -m grammar_freeze.gen_regressions` reads the Rust verdict from
`rust/target/debug/aitna`. Unlike `same_source_equiv`, it does NOT refuse a
binary older than the Rust sources, and it does not fail when the two columns
disagree — it writes the row as-is. Sequence that bit: add a new lint to both
kernels, run `gen_regressions` before `cargo build -p aitna-cli`, and the tool
writes `i_let | py=I-LET,I-PIVOT,I-PIVOT | rust=I-LET` into
`REGRESSIONS_EXPECT` silently. The Rust `regressions_match_golden` test then
fails (correctly) once the binary is rebuilt, so the drift cannot LAND — but
the failure points at the golden, not at the stale binary that produced it,
which reads as "my Rust port is wrong" when the port is fine.

The rule: **rebuild `aitna-cli` before any `gen_regressions` run**, and treat
a py≠rust row in its output as a red flag, never something to commit.

**CLOSED 2026-08-15.** `gen_regressions.py` now imports `grammar_freeze.rust_bin`
and calls `RB.assert_fresh` on the resolved binary before driving it — the same
refusal `same_source_equiv.py` and `mesh_equiv.py` carry, with the same escape
hatches (`AITNA_RUST_BIN`, `AITNA_ALLOW_STALE_BIN=1`). A stale binary now aborts
`gen_regressions` outright instead of writing a silent py≠rust row for
`regressions_match_golden` to discover later. It still does not fail on a
py≠rust row from a FRESH binary — that disagreement is the Rust test's job to
catch, unchanged.

## An INLINE `by:(axis(...))` reached a different evaluator than a NAMED `anchor a = axis(...)` — one ported the builtin, the other did not

Measured 2026-08-15 (`agent-plans/2026-08-14-joint-seat-and-travel.md`,
"Measured 2026-08-15"). A `slide` joint whose `by:` slot carries an inline
`axis(segment(...))` selector checks clean in both kernels and realizes
correctly in the Python reference. The Rust realizer refused it:
`aitna realize --json` returned `{"error":"unsupported head 'axis'"}`, even
though `aitna check` passed the same source clean.

Root cause: the Rust port has TWO separate AST walkers for an anchor-shaped
expression. `compile::eval_anchor` walks a NAMED `anchor NAME = axis(...)`
statement and already had an `"axis"` arm. `Env::eval` (`eval.rs`) is the
GENERAL expression evaluator — it runs for every inline expression, including
an inline `by:(...)` slot — and had no `"axis"` arm at all, so it fell through
to the generic `"unsupported head '{other}'"` error before
`compile::source_handle` (the function that classifies a `by:` value into a
`seat::SourceHandle`) ever saw a value to classify. The reference has no such
split: `_call_axis` (evaluator.py:1129) is one builtin, dispatched everywhere
`axis(...)` appears.

The mate math itself was never missing. `seat::SourceHandle::Axis` already
existed and already carried the co-align mate (opsem §5: origins coincident,
no face to press) — `anchor_source_handle` (compile.rs) had used it for the
NAMED-anchor path since that path was ported. The fix widens `Env::eval` with
a general `"axis"` builtin (mirrors `_call_axis`: a `segment` argument gives
the chord's midpoint and direction, any other argument gives a bare direction
through the world origin) producing a new `Val::Axis { origin, dir }`, and
gives `compile::source_handle` a `Val::Axis` arm that maps straight onto the
existing `SourceHandle::Axis` — no new mate math, just a value reaching the
existing one.

The general lesson: when the reference has ONE builtin dispatch table and the
port has grown TWO parallel walkers for the same syntax (one for a `let`/
`anchor` DECLARATION, one for a general expression), check that every builtin
the declaration walker understands is ALSO a general `Env::eval` head — a
construct can look "ported" from the declaration form alone and still be
unreachable from every other position the reference allows it.

Fixed in `rust/aitna-core/src/eval.rs` (the `"axis"` head) and
`rust/aitna-core/src/compile.rs` (`source_handle`'s `Val::Axis` arm). Verified
by differential AABB measurement (Rust `aitna realize --json` vs. a headless
Blender build of the Python reference, `aitna.bpy.render.build`) across
`rest: {0, 0.25, 0.5, 1}`, plus a variant with the car and its `by:`-line built
off-seat and moved identically — both kernels agree to float precision. The
witness is a Rust regression test,
`rust/aitna-core/tests/joint_seat_inline_axis_by.rs`, pinning the posed AABB.

## `_world_bbox` is NOT the tight world AABB — three B-* codes read the box of a ROTATED local box

Found while porting `W-SEAT`, `I-SEAM` and `I-HIDDEN` to
`rust/aitna-core/src/review.rs` (2026-08-15).

The reference's `aitna/bpy/realize.py::_world_bbox` reads
`o.matrix_world @ Vector(c) for c in o.bound_box`. `o.bound_box` is Blender's
LOCAL bounding box — eight corners already axis-aligned in the part's own
frame — so the function transforms a BOX and boxes the result. On a part with a
rotation in its rest world matrix that answer is strictly LARGER than the tight
AABB of the surface, and it is not the same number.

Three codes decide their verdict on it: `W-SEAT` (pivot distance against half
the box diagonal), `I-SEAM` (per-axis gaps, extents and overlap fractions) and
`I-HIDDEN` (the containment pre-filter). A port that took the tight world AABB
of the realized triangles would agree on every unrotated part in the corpus and
diverge silently on a rotated one, which is the worst failure mode: it reads as
correct until an asset rotates a hinge subject at rest.

The port therefore reproduces the construction rather than the intent:
`realize_parts` takes the LOCAL AABB of each realized mesh, transforms its eight
corners by the same rest world matrix, and boxes those. Both answers are
triangulation-invariant, so the recipe still holds.

The general lesson: when a reference reads a quantity off a mesh library's
convenience accessor, port the ACCESSOR's definition, not the name it was given.
`bound_box` says "bounding box" and means "local bounding box", and the
difference is a verdict.

---

## A ZERO-AREA polygon has a UNIT normal in Blender — `W-FINISH-AMBIGUOUS` counted it as a face (FIXED)

Found while porting `W-FINISH-EMPTY` and `W-FINISH-AMBIGUOUS` to
`rust/aitna-core/src/review.rs` (2026-08-15). **Ruled and fixed the same day**:
`render.py::_polys_on_plane` now guards on `_has_normal`, and DECISIONS carries
the predicate ("A zero-area polygon is invisible to plane selection"). The text
below is the measurement that decided it; it describes the behavior BEFORE the
guard.

The reference selects a `planar` region with `render.py::_polys_on_plane`, which
keeps a polygon when `p.normal.normalized().dot(n) >= cos 33°` and the centre
lies within `max(1e-3, 0.02 · max(obj.dimensions))` of the plane. Both terms read
`p.normal`. Blender computes that attribute for a DEGENERATE polygon too, and
returns the default `(0, 0, 1)` with length 1 rather than a zero vector. A
zero-area face therefore passes a `+Z` normal test that no real face at its
position passes.

`solar_concentrator`'s reflector is `cube |> bevel(0.018)` on a plate 0.035
thick. The reference's bevel leaves 8 zero-area quads with duplicated vertices at
the plate's MID plane, `z = 0.62` (measured: `polygons[16] = [2, 13, 12, 0]`,
area 0.0, normal `(0, 0, 1)`, both vertex pairs coincident). The real top face
sits at `z = 0.6375`, and `0.0175 < dtol = 0.0184`, so the selector takes the
ring of ghosts AND the top face. They share no vertex, so `_face_components`
answers 2, and `W-FINISH-AMBIGUOUS` fires on all 36 reflector copies of the
asset — the whole of that code's corpus evidence.

The port's `select::on_plane` refuses a triangle whose cross product has length
below 1e-9, so it selects the top face alone and answers 1. The two realizers
agree on the SOLID here: both build 44 triangles, and the 16 the port drops are
the same 8 degenerate quads.

Two lessons. First, a normal read off a mesh library is not the geometric
normal; `_polys_on_plane` needed an AREA test to state what it means, and the
port could not reproduce a verdict that rests on library garbage without
emitting garbage of its own. Second, the mismatch is invisible in an
advisory-set comparison alone — the count column
(`grammar_freeze/geo_review_equiv.py`, `component_diff` /
`component_ungraded`) is what made it measurable, which is why the count now
rides the advisory as evidence.

The general rule this leaves: **a normalized accessor has thrown its magnitude
away, and a degenerate input is where that costs a verdict.** When a predicate
needs "does this thing exist", read the quantity that still carries the
magnitude — `p.area` here — not the normalized direction that always has
length 1.

## `W-OVERLAP`'s verdict rides a 220-point SUBSAMPLE — the reference misses pairs its own rule fires on (FIXED)

Measured 2026-08-15 while porting `W-OVERLAP` to `rust/aitna-core/src/review.rs`.
**FIXED the same day**: neither kernel decimates the vertex list any more —
`render.py::_surface_probes` and `review.rs::surface_probes` keep EVERY vertex
and top up to the budget only when the vertices do not reach it. See
DECISIONS.md, "The W-OVERLAP probe set is a function of the surface, not of the
vertex order". The measurement below is what ruled the decimation out.

`render.py::overlap_pairs` confirms each candidate pair with `_probe_depth` over
`_surface_probes(o, sub=220)`. When a mesh already carries 220 or more vertices,
that function does not sample the surface — it DECIMATES the vertex list,
`pts[::step]` with `step = len(pts) // 220`. The kept points therefore depend on
the mesh's VERTEX ORDER, which no two kernels share.

The depth is a MAXIMUM over the probes, so a subsample can only lose depth. On
`carousel_lamp` the reference reports 8 pairs at `sub=220` and 12 at
`sub=20000`: the four housing-to-housing pairs (depth 0.061 to 0.062) are
invisible to the smaller probe set, and the port reports all four at 0.060. The
`post`-to-housing depths grow with the budget as well (1.0129 at 220, 1.0177 at
20000), which is the same effect on a pair that fires either way.

So the PAIR SET, not only the depth, is a function of the probe budget and the
vertex order. Two consequences. First, the port cannot reproduce the reference's
pair set exactly by construction, whatever probe set it builds — the difference
is not a port defect. Second, the rule is fragile in the reference too: an asset
edit that renumbers vertices can move the advisory with no change to the solid.

Where the two kernels probe the SAME pair, the depth agrees closely: measured
0.053573650627425355 (port) against 0.05357367359101772 (reference) on
`carousel_lamp`'s bulb-in-housing, and a median ratio of 1.000 over the 748
pairs both sides report corpus-wide.

## `_probe_depth` read a PHANTOM depth at a rim — the normal component of a long offset (FIXED)

Measured 2026-08-15 on `hazard_pad_tile`, through the animation rung's first
`W-OVERLAP` grading. **Fixed the same day** in `render.py::_probe_depth` and
`review.rs::probe_depth` (DECISIONS.md, "A probe measures penetration only from
INSIDE the other solid").

`_probe_depth` measured `pen = n̂ · (loc − p)`, with `loc` the nearest point of
the other part's surface and `n̂` the winding normal of the triangle that
carries it. That number is a penetration depth only when `loc` is the
PERPENDICULAR FOOT of `p`. For a point outside the solid and past a rim, the
nearest surface point is an edge or a corner a long way off, and the normal
component of a long offset is an arbitrary positive number.

The worst probe on `hazard_pad_tile`, in full:

```
p    = (0.44, -0.44, 0.0)          the plate's own bottom corner
loc  = (0.43986, -0.08201, 0.104)  its nearest point on stripe_east
dist = 0.3728                      how far away that point is
n̂    = (0, 0, 1)                   the winding normal there
pen  = n̂ · (loc − p) = 0.104       the PLATE's own thickness
```

The plate spans `z ∈ [0, 0.1]` and each stripe spans `z ∈ [0.1, 0.108]`, so the
two solids touch and do not overlap. The reference reported four pairs at 0.104
and 0.064; with the inside gate the asset reports NONE. Same shape:
`gondola_line` (0.0777 against 0), `conveyor_straight`'s two rollers,
`pile_driver`.

The trap to keep in mind: `pen ≤ dist` always, because `n̂` is a unit vector, so
"the depth is smaller than the distance" proves nothing. What separates a true
interior probe is that `pen == dist` — the nearest point IS the foot. The exit
is not a tolerance on that gap but the question the rule already asks: is the
probe inside? Both kernels compute a ray parity walk already, so "inside" costs
one cast and no new constant.

## `geo_review` sees DIRECT joints only — an instanced sub-shape's hinge is invisible to `W-SEAT`, `I-SEAM` and `I-CARRY` (FIXED)

Measured 2026-08-15 when the animation-rung differential first graded `W-SEAT`
over every hinge. **FIXED the same day**: `render.py::geo_review` reads
`E._full_assembly_graph(sd, …).assembly_joints`, the list `aitna/ir.py` writes
to `AssetIR.joints` and the list the port reads. See DECISIONS.md, "The review
grades the FULL joint set, at every nesting depth".

`render.py::geo_review` builds its joint list with
`E.eval_joints(sd, {}, PROGRAM, BASE_DIR)`, and that function says so in its own
docstring: "Instanced sub-shape joints are NOT here — they ride the Group{rig}
value and are harvested in eval_assembly." The rig BUILDS from the full set (the
parts pose correctly), and the REVIEW reads the direct set.

The port reads `AssetIR.joints`, which carries every joint at any nesting depth.
The two sets differ on any asset whose rig lives in an instanced shape, and the
difference moves two shipped codes in opposite directions:

* `W-SEAT` — the port asks a question the reference never asks. On
  `chain_probe` the reference emits no advisory at all (its joint list is
  empty); the port reads `spine::N__flex`, whose pivot is the anchor segment's
  midpoint `(0.5, 0, 0)`, and fires on all three bars. Same class:
  `chain_tentacle`, `mirror_scan_rig`, `frigate`, `mining_crawler`.
* `I-SEAM` — the port EXEMPTS parts the reference grades, because an
  articulated part is excluded on both sides and the port's articulated set is
  the larger one. On `hexapod` the `thigh` hinge lives in the instanced `leg`
  shape, so the reference grades `body` against `legs__N__thigh` and fires; the
  port stays silent.

`I-CARRY` reads the same list and is not ported yet, so it inherits the question
before it is written.

## What SURVIVES on the animation rung after the four fixes — three classes, and only one of them is `tangency` (SUPERSEDED 2026-08-15 — read the next entry)

**Class 2 below (the containment gap) is FIXED**: the candidate filter now has a
containment clause on both kernels (DECISIONS, "The `W-OVERLAP` candidate filter
has two clauses"). **The other two class calls are WRONG, and the measurement
that corrects them is the entry immediately below** — the port's own filter and
depth were not measured when this table was written, and the `— ` column stood
for "the port is silent", not for "the port refuses the pair". With both sides
instrumented, every surviving `W-OVERLAP` row is ONE class and `tangency` covers
none of them.

Measured 2026-08-15, on the re-baked `animation` golden tree (298 assets) against
the port at the same commit. The four ruled fixes closed `W-SEAT` (9 rows) and
`I-SEAM` (8 rows) completely and cut `W-OVERLAP` from 74 divergent rows to 54;
the asset verdict moved from 31 FAIL to 20 FAIL. `I-HIDDEN` (8 rows) and
`I-LOOSE` (1 row) did not move.

The 54 surviving `W-OVERLAP` rows are NOT one class. Measured per pair with the
reference's own filter and depth reported separately (`filter` is
`BVHTree.overlap`, `depth` is the gated `_probe_depth`, `eps` is the rule's
threshold):

| asset | pair | side | ref filter | ref depth | ref eps | port depth |
|---|---|---|---|---|---|---|
| `orbital_dock` | `dock_pylon__boom`+`collar` | MISSING | true | 0.086693 | 0.000191 | — |
| `carousel_lamp` | `shades__0__bulb`+`housing` | MISSING | true | 0.053574 | 0.000052 | — |
| `softened_console` | `cabinet`+`console` | EXTRA | **false** | 0.027836 | 0.000791 | 0.022918 |
| `nested_finish_probe` | `arm__rib`+`wings__1__rib` | EXTRA | **false** | 0.019737 | 0.000070 | 0.019970 |
| `pile_driver` | `rungs_back`+`rungs_left` | EXTRA | true | **0.000000** | 0.001554 | 0.007082 |
| `harbor_crane` | `tie_back`+`tie_front` | EXTRA | true | **0.000000** | 0.002077 | 0.053471 |
| `truss_probe` | `c_unknown`+`h_ulp` | EXTRA | true | **0.000000** | 0.001047 | 0.005068 |

Three mechanisms, and they need different rulings:

* **The candidate filter disagrees at zero clearance** (the MISSING rows). Both
  kernels measure the same depth; the port's exact `tri_tri_intersect` answers
  "no crossing" for a pair that touches within f64 resolution, and Blender's
  f32 `BVHTree.overlap` answers "crossing". This IS the existing `tangency`
  class, and it is the only survivor that class covers.
* **The candidate filter MISSES FULL CONTAINMENT** (`filter = false` with a real
  depth). A part wholly inside another has NO surface crossing, so the filter
  refuses a pair whose interpenetration the reference itself measures at 0.0278.
  The rule's step 1 is "the two world surfaces intersect", and that is not what
  "the volumes interpenetrate" means. Whichever kernel's tessellation happens to
  poke one triangle through decides the verdict. This is a defect in the RULE,
  in the reference, and it is not a port question at all.
* **A shallow crossing is invisible to a probe** (`filter = true` with depth
  EXACTLY 0). Two bars that clip at a corner cross surfaces without either
  solid's probe set placing a point inside the other. The depth is then 0 on the
  side whose probes miss and a few millimetres on the side whose probes land.
  The probe sets cannot be made identical across kernels (Blender welded
  polygons against this realizer's triangles), so this is a RESOLUTION limit of
  the probe measure, not a tolerance and not a port defect.

**No animation baseline was written for this state.** Joining these rows to the
`tangency` pin would record two different open questions under a reason that
does not describe them. The `standard` tree stays green on its own baseline
(281 pass, 0 fail, `GATE: on baseline`).

## Every surviving `W-OVERLAP` row is ONE class, and it is the PROBE SET — the two candidate filters agree on all 43

Measured 2026-08-15, on the animation golden tree re-baked after the containment
clause landed (DECISIONS, "The `W-OVERLAP` candidate filter has two clauses").
This entry exists because the entry above it guessed. It read only the
REFERENCE's filter and depth, and inferred the port's reason from the port's
SILENCE. Both sides are now instrumented — the port's `overlap_pairs` was run
with a temporary per-pair trace of `crossing`, `contained`, `depth` and `eps` —
and the inference was wrong.

**The finding.** On EVERY one of the 43 surviving `W-OVERLAP` rows both kernels'
candidate filters return the SAME answer. The disagreement is entirely in the
DEPTH: one side's probe set lands in the intersection volume and the other's does
not, so one depth is a real number and the other is EXACTLY 0.

| asset | pair | ref filter | port filter | ref depth | port depth | eps |
|---|---|---|---|---|---|---|
| `orbital_dock` | `dock_pylon__boom`+`dock_pylon__collar` | cross | cross | 0.086693 | **0.000000** | 0.000191 |
| `gondola_line` | `footing_left`+`pylon_left` | cross | cross | 0.077725 | **0.000000** | 0.000381 |
| `mining_crawler` | `drill_head__boss`+`drill_head__shaft` | cross | cross | 0.076109 | **0.000000** | 0.000232 |
| `orbital_dock` | `spoke_y`+`wings__0__sail` | cross | cross | 0.046793 | **0.000000** | 0.000808 |
| `pan_tilt_sentry` | `mast__base`+`mast__pole` | cross | cross | 0.022864 | **0.000000** | 0.000228 |
| `nested_finish_probe` | `arm__stud__dome`+`wings__1__stud__dome` | cross | cross | 0.011459 | **0.000000** | 0.000072 |
| `block_and_tackle` | `hook`+`lower_block` | cross | cross | 0.003592 | **0.000000** | 0.000192 |
| `harbor_crane` | `tie_back`+`tie_front` | cross | cross | **0.000000** | 0.053471 | 0.002077 |
| `orbital_dock` | `spoke_y`+`wings__1__sail` | cross | cross | **0.000000** | 0.032443 | 0.000808 |
| `pile_driver` | `rungs_back`+`rungs_left` | cross | cross | **0.000000** | 0.007082 | 0.001554 |
| `truss_probe` | `c_unknown`+`h_ulp` | cross | cross | **0.000000** | 0.005068 | 0.001047 |
| `nested_finish_probe` | `arm__stud__shaft`+`deck` | cross | cross | **0.000000** | 0.005000 | 0.000085 |

The class runs in BOTH directions and it is not confined to a shallow corner. A
boom through a collar's bore (0.0867), a pylon buried in its footing (0.0777) and
a drill boss on its shaft (0.0761) are deep, ordinary interpenetrations that the
port's probe set misses completely, and the rung's own probe cap is not the
reason: the missed volume carries no VERTEX of either part, so it is reachable
only through a face-interior top-up point, and the reference tops up over
Blender's welded POLYGONS while the port tops up over TRIANGLES. Two different
partitions of one surface place their low-discrepancy points in different places,
and the deep cases are exactly the ones where the intersection region is a thin
slab between two faces rather than a corner.

**What this changes.** The `tangency` class covers ZERO of the surviving
`W-OVERLAP` rows. `orbital_dock`'s boom-and-collar and `carousel_lamp`'s
bulb-in-housing were both read as tangency by the entry above; the port's filter
says `cross=true` for both, so neither is a filter disagreement.

**The remaining 15 rows, each measured.**

| rows | asset(s) | mechanism | class |
|---|---|---|---|
| 3 `W-OVERLAP`, 3 `I-HIDDEN` | `conveyor_curved` | the reference builds `cleat_0…7` EMPTY and the port builds them (the asset's own `W-EMPTY` pins already say so) | `realizer` |
| 2 `W-OVERLAP`, 1 `I-HIDDEN` | `tower_crane` | `yellow_super` is a PINNED mesh divergence in `mesh_equiv` — the golden stops at z = 15.6066 and the port carries the apex cube's top at 15.72, so only the port's solid reaches `beacon_housing` / `beacon_lens` | `realizer` |
| 2 `I-HIDDEN` | `carousel_lamp` | ONE vertex of the bulb sits **8.33e-09** from the housing's surface, and the two parity walks disagree about it. The reference calls it outside on shades 1 and 2; the port calls it outside on shades 0 and 3. `_all_inside` is an ALL quantifier, so one vertex decides the advisory | `tangency` (zero clearance) |
| 1 `I-LOOSE` | `cargo_crane` | the reference's `part_touch` does not join `boom` and `trolley` at all; the port's contact graph does | `tangency` (zero clearance) |
| 1 `I-CARRY` | `spaceship_patrol` | `gun::traverse` — `_wraps_footprint`'s exact `cmn.z < tmx.z` is an f32 TIE in the reference and breaks by 8.3e-9 in the port (its own entry below) | `f64-exactness` |
| 2 `I-HIDDEN` | `cooling_towers` | **a fourth mechanism — FIXED 2026-08-16, see the entry below.** The lens sits 0.0495 inside the housing at EVERY vertex — the reference calls all 482 inside — and the port called 2 of them outside. Both are at `y = -1.2989e-17`, on the UV sphere's SEAM plane. Möller–Trumbore's barycentric division refused the crossing on BOTH triangles that share the housing's seam edge | `parity-tie-break` (closed) |

**THE NAMED EXIT IS MEASURED, AND IT IS NOT THE ANSWER (2026-08-18).** This
entry ends "the exit is an exact intersection-volume test, not a bigger probe
budget". An exact interior PREDICATE was built on both kernels and graded: it
takes the rung from 19 FAIL to 34 FAIL and trades this class for a worse one.
Read "An EXACT interior predicate cannot converge across two kernels" below
before you build from this paragraph. The exit is an exact and order-free
MEASURE with a scale, not a predicate without one.

**CLOSED 2026-08-18. The class is retired and NO row of it survives.** The exact
order-free measure landed on both kernels and `W-OVERLAP` kept `depth > eps`.
Every row of this entry left the animation tree, and so did every other
`W-OVERLAP` divergence in the corpus. DECISIONS, "The `W-OVERLAP` depth is an
EXACT, ORDER-FREE measure". The rung is at **0 FAIL** and carries its first
BASELINE. The rows below stay as the record of what the probe set cost.

**No animation baseline is written for this state.** The fourth mechanism is now
fixed and named, but the fix opened a fifth question of its own — the contract
for a ray origin that lies EXACTLY on the host's surface (`boom_crane`). Read the
next entry before you write a baseline. The `standard` tree stays green on its
own baseline (281 pass, 0 fail, `GATE: on baseline`).

**SUPERSEDED 2026-08-18: the animation baseline IS written** (278 pass, 16 known
assets, 41 known advisories, 0 fail, 0 stale, `GATE: on baseline`). The ten rows
it pins are the named class joins — `realizer` (`conveyor_curved` ×3,
`tower_crane` ×1), `near-tie` (`carousel_lamp` ×4, `cargo_crane` ×1) and
`f64-exactness` (`spaceship_patrol` ×1) — each with the measurement above.

## An axis-aligned parity ray needs an EXACT tie-break, or a seam-plane vertex miscounts (FIXED — and it moved the boundary contract)

**PORTER LANDMINE.** A `+Z` parity ray cast from a MESH VERTEX is degenerate by
construction: it runs through the vertices and along the edges of the very
surface it measures. An inexact ray-triangle test then answers such an incidence
twice or not at all, and the parity — an ODD/EVEN count — flips. No tolerance
repairs this. A shared edge is a shared edge at every scale.

**What the old kernel did.** `review.rs::inside` cast Möller–Trumbore along `+Z`
and accepted a hit on `0 ≤ u`, `0 ≤ v`, `u + v ≤ 1`. The barycentric coordinates
come out of a DIVISION by the determinant, and near a shared edge that division
cancels catastrophically. Measured on `cooling_towers`, the lens vertex
`(-3.106066017177982, -1.2989340843532398e-17, 8.866066017177982)`:

| housing triangle | `det` | `u` | `u + v` | verdict |
|---|---|---|---|---|
| 723 | -0.00075 | **-1.09e-30** | 0.854 | refused, `u < 0` |
| 694 | -0.00052 | 0.146 | **1.0000000000000002** | refused, `u + v > 1` |

The two triangles SHARE the edge the ray meets. Both refused it, the count came
out even, and a vertex 0.0495 deep inside the housing read as air. The point is
not even ON that edge: the exact orientation determinant is `8.09e-34`, so the
correct answer was decided and the floating-point test lost it.

**The rule, and it is the porter-facing law.** The `review.rs` section note above
`z_cross` states it in full. In short, before it is cast the ray is displaced in
`xy` by the fixed infinitesimal `u = (−η, −η²)` with `0 < η² ≪ η ≪ every real
length` — a symbolic perturbation (simulation of simplicity), never a computed
number. Three consequences: a triangle whose `xy` projection has zero signed
area contributes NO crossing; a crossing on a shared edge or at a shared vertex
is counted by EXACTLY ONE of the triangles that meet there (the rasterizer's
top-left fill rule, which the perturbation derives rather than assumes); and a
SILHOUETTE fold is counted twice or not at all, which leaves the parity alone.

The rule is only as good as the sign it is built on, so `orient2d` is
Shewchuk's: the plain determinant when it exceeds its own error bound, and an
exact expansion over the RAW coordinates otherwise. Expanding over raw
coordinates is not optional — a difference such as `aₓ − cₓ` is itself rounded,
so no care in the products alone recovers the sign.

**The two `cooling_towers` rows closed.** `standard` did not move by one
character (281 pass, 0 fail, `GATE: on baseline`).

**THE FIFTH MECHANISM, and it is the price of the fix: a ray origin exactly ON
the host's surface now has a DEFINITE answer, and it is "outside" on one side of
the solid.** `boom_crane` regressed from PASS to FAIL the same run. Its
`boom_section_b` and `boom_section_c` are telescoping boxes nested inside
`boom_section_a`, and all three start at `x = 0.0` exactly, so four vertices of
each inner section lie exactly ON `boom_section_a`'s minimum-`x` face:

```
boom_section_a  x 0.0 … 1.6      boom_section_b  x 0.0 … 1.2
```

That face is vertical, so it carries the ray and contributes nothing (rule 1).
The top face's `x = 0` edge is then a SILHOUETTE edge (rule 3), so the whole
column crosses ZERO times and the vertex reads outside. The OLD kernel read it
inside, because its closed `0 ≤ u ≤ 1` test counted the top face's boundary edge.

The old contract was never uniform, and that is the trap: a point on a box's TOP
face read inside, and one on the BOTTOM face read outside, because the walk
counted the sheet it stood on. There is no fixed perturbation direction that
reproduces it — a shared face is a minimum face for one asset and a maximum face
for the next.

**The ruling this needs** is what `inside` means for a point exactly on the
surface. The closed reading — on the surface counts as inside — is what
`I-HIDDEN` and ruling A's containment scan both mean when two parts share a
face, and it restores `boom_crane`. It costs an exact `orient3d` (a point-on-
triangle test over raw coordinates) and its blast radius across ruling A's
candidate filter is unmeasured: `softened_console` has five coincident faces.
Until that ruling lands, `boom_crane`'s two `I-HIDDEN` rows are open.

**THE CLOSED READING IS MEASURED, AND THE CORPUS REFUSES IT (2026-08-18).** Read
this before you implement it. The paragraph above proposes the closed reading on
`boom_crane` alone. Built and graded, it closes `boom_crane`'s two rows and
opens **28 new ones across 14 assets** — the animation rung goes 19 FAIL to 31
FAIL. The mechanism is one class, and the numbers are the per-part vertex
classification (`IN` / `ON` / `OUT` against the host):

| asset | part | in | on | reference |
|---|---|---|---|---|
| `boom_crane` | `boom_section_b` | 4 | 4 | `I-HIDDEN` |
| `tilted_mount` | `face` | 4 | 4 | NO `I-HIDDEN` |
| `gauges` | `switch_panel` | 4 | 4 | NO `I-HIDDEN` |
| `gauges` | `bezel_left` | 96 | 96 | NO `I-HIDDEN` |
| `solar_tracker` | `front_frame` | 96 | 448 | NO `I-HIDDEN` |
| `map_probe` | `stack__0__bar` | 0 | 8 | NO `I-HIDDEN` |
| `softened_console` | `console` | 0 | 10 | NO `I-HIDDEN` |

`boom_crane`'s section and `tilted_mount`'s face are THE SAME SHAPE — a box
sunk into a bigger box, flush on one face, four vertices on that face and four
strictly inside. No count separates them, so no per-vertex rule can give them
different verdicts. The reference gives them different verdicts.

**What separates them in the reference is the RAY DIRECTION, which is not a
contract.** `_all_inside` casts the object's local `+Z`. `boom_crane`'s shared
face is VERTICAL, parallel to that ray, so the ray does not cross the sheet it
starts on and the count comes out odd — inside. `tilted_mount`'s shared face is
HORIZONTAL, so the ray crosses it at distance zero, the count comes out even,
and the same geometry reads outside. The reference's boundary answer is a
by-product of the face's orientation.

**The reference contradicts itself on `boom_crane`, and its own `W-ZFIGHT` is
the witness.** Measured through `tools/dump_review.py` at the `animation` tier:

```
boom_crane    I-HIDDEN [boom_section_b]  I-HIDDEN [boom_section_c]
              W-ZFIGHT [boom_section_a, boom_section_b]   (+2 more)
tilted_mount  W-ZFIGHT [base, face]
map_probe     W-ZFIGHT [stack__0__bar, stack__1__bar]
```

`W-ZFIGHT` fires only when the shared region's outward side is AIR — it tests
exposure explicitly. So the reference says of the same pair that the part is
invisible (`I-HIDDEN`) and that it is visible enough to shimmer (`W-ZFIGHT`).
Both cannot hold. `tilted_mount` and `map_probe` show what the consistent answer
looks like: `W-ZFIGHT` alone.

**The reading this leaves.** A part flush against an EXPOSED face of its host is
not hidden — it is coincident, and `W-ZFIGHT` is the code that describes it. The
open reading the port ships today agrees with the reference on every one of
these cases except `boom_crane`, so `boom_crane`'s two rows are a REFERENCE
defect and not a port gap. The ruling this now needs is which of the two the
reference gives up. The measurement patch (the three-valued `IN`/`ON`/`OUT`
classification on an exact `orient3d`, with `I-HIDDEN` reading the closed side)
is not committed: it is a measurement, and it measured a refusal.

`carousel_lamp` moved too, and in the port's favour. Its four shade bulbs are
rotations of ONE solid whose deciding vertex sits `8.33e-09` from the housing,
and the old kernel called two of them enclosed and two not. The exact predicate
calls all four the same way. The port is now self-consistent across the four
copies and further from the reference, which calls none of them enclosed. That
is a near-tie at `8e-09`, not a rule disagreement.

**Re-measured 2026-08-18 under the exact three-valued classification: no vertex
of any of the four bulbs is ON the housing.** All 482 vertices of each bulb are
STRICTLY inside (`in=482 on=0 out=0`, all four copies). So the boundary ruling
does not reach these rows at all, whichever way it goes. The divergence is the
reference's inexact parity at a clearance of `8.33e-09`, and the row belongs to
the near-tie class, not to the boundary class.

**Net on the animation rung: 19 FAIL before, 19 FAIL after** — `cooling_towers`
closed, `boom_crane` opened.

**CLOSED 2026-08-18: the OPEN reading is the law, on both kernels.** DECISIONS,
"`I-HIDDEN` reads the OPEN interior — every vertex STRICTLY in". The boundary is
no longer read off a parity at all: `classify` decides `On` first and exactly,
and `I-HIDDEN` admits `In` alone. The reference's `_all_inside` was the side
that changed, and `boom_crane`'s two rows left its goldens at the re-bake, which
is what its own `W-ZFIGHT` on the same pairs already said.

## An EXACT interior predicate cannot converge across two kernels — the corpus refuses the revised ruling B (MEASURED 2026-08-18)

**PORTER LANDMINE, and it generalizes past `W-OVERLAP`.** A review verdict that
turns on a knife-edge geometric predicate cannot be reproduced by a second
kernel, however exact both kernels are. Exactness is a property of a predicate
over ONE set of coordinates. Two kernels that hold DIFFERENT coordinates for
"the same" solid give two exact and different answers, and no care in the
arithmetic closes the gap.

**What was built.** The revised ruling B, in full, on both kernels:

* `W-OVERLAP`'s verdict became `unrelated(a, b) ∧ (a ⋔ b ∨ a ⋐ b ∨ b ⋐ a)`.
  `a ⋔ b` is a PROPER crossing — an edge of one part's surface through the
  interior of a triangle of the other's, decided by four `orient3d` signs, so
  coplanar contact, an edge on a face and a vertex on a face are all excluded
  exactly. `a ⋐ b` is a vertex STRICTLY inside, through the three-valued
  `IN`/`ON`/`OUT` classification.
* `unrelated` is `I-LOOSE`'s own exemption set: neither part articulated, and no
  shared attach component.
* The sampled probe depth was demoted to evidence — reported, never read back.

Both kernels got the same predicate: Shewchuk's filtered `orient3d` with an
exact expansion fallback in Rust, the same filter with an exact `Fraction`
fallback in the reference. Both were unit-tested against every degenerate
incidence (a vertex on a face, an edge on a face, one ULP off a plane).

**The measurement.** The animation goldens were re-baked with the reference's
half of the change (298 assets) and graded against the port at the same commit.

| | before | after |
|---|---|---|
| asset verdict | 19 FAIL | **34 FAIL** |
| unpinned divergent rows | 43 `W-OVERLAP` | **62** (42 MISSING, 20 EXTRA) |
| reference `W-OVERLAP` pairs corpus-wide | — | 497 |
| port `W-OVERLAP` pairs corpus-wide | — | 476 |

**The mechanism, and every divergent row is one class. `61 of the 62 divergent
rows measure a penetration depth of ZERO on the side that fires.`** The parts
only TOUCH. A flush seat that has been rotated onto a curved host lands one f32
ULP through the host in the reference and exactly flush in the port, or the
other way round, and an exact predicate reports the ULP as a crossing.

`banked_racetrack` is the cleanest witness. `marker_light`'s `post` spans
`z ∈ [0, 0.14]` and its `end_cap` spans `z ∈ [0.14, 0.18]` — flush by
construction — and the pair is stamped along a banked ribbon, so a rotation
carries both. The reference reports 14 such pairs at depth
**1.1921050198739937e-07**, which is `2⁻²³`: the f32 mantissa's own step. The
port, whose realizer works in f64, reports none of them.

The same class runs the other way: `beacon_tower` `collar_low_ring`+`mast_posts`,
`capstan_bollard` `collar`+`post`, `turnstile` `base_plate`+`post` and 16 more
fire in the PORT at depth exactly `0.0` and are silent in the reference. Only
ONE of the 62 rows is a real interpenetration — `align_probe`
`stud_centred`+`stud_flat` at 0.009423, and `align_probe` is already the named
witness of the `f64-exactness` class.

**The rule now contradicts its own docstring.** "Flush contact is depth 0 and
does NOT count: an attach seat and a sliding running fit are correct authored
relations." Under the interior predicate the reference reports **99 pairs of
497** (47 at depth exactly 0, 52 more under 1e-5) and the port **75 of 476**.
One fifth of every `W-OVERLAP` row corpus-wide is contact reported as
interpenetration. The relation exemption removes the ones an author declared;
it cannot remove a stamped bank's own internal seats, which no `attach` names.

**Why no amount of exactness fixes it.** The two realizers do not build the same
solid — `mesh_equiv` grades them against an ε envelope and has its own baseline
— and the reference then rounds its world coordinates to f32 through
`mathutils`. So the port asks an exact question of one solid and the reference
asks the same exact question of a DIFFERENT solid a few ULP away. Where the
answer is continuous in the coordinates (a depth, a distance, an area) the two
answers stay close and a threshold absorbs the difference. Where the answer is a
knife edge (does this edge cross this triangle?) the two answers differ
outright. `depth > eps` was not a tolerance covering for a weak predicate — it
was the term that made the verdict CONTINUOUS in the geometry, and that is what
made it portable.

**What this leaves.** The probe-resolution class (RESEARCH, "Every surviving
`W-OVERLAP` row is ONE class") is real and unfixed: a MAXIMUM over a finite
probe set is a function of the probe placement. The exit it names — "an exact
intersection-volume test" — is now measured, and a bare exact PREDICATE is not
it. What the rule needs is an exact and order-free MEASURE with a scale: a
penetration number that is a function of the two surfaces alone, not of a
sampled point set, compared against `eps` as today. Two candidates, neither
surveyed:

1. **A vertex-set depth.** `max` over the vertices of one part STRICTLY inside
   the other of the distance to that other's surface, both directions. Every
   vertex is read, so there is no placement to disagree about, and both kernels
   already have the classification. It reports 0 for a bar through a plate with
   no vertex inside — the case the face-interior probes exist for — so the
   crossing clause would have to admit such a pair some other way.
2. **The intersection polyhedron's deepest vertex.** Exactly computable from the
   vertex classifications plus the edge-face crossing points, and a true
   function of the two surfaces. It is the right answer and it is the expensive
   one; `W-CLASH` would inherit the cost per swept sample.

**Nothing of the `W-OVERLAP` half is committed.** The patch is measured and kept
out of the tree, as ruling C's was. `review.rs::overlap_pairs`,
`render.py::overlap_pairs` and `islands_inside` are at their ruling-A behavior.

**CLOSED 2026-08-18, and candidate 2 above is what shipped in a cheaper form.**
The verdict keeps `depth > eps` and the DEPTH became exact and order-free:
`max` over the vertices of one part strictly inside the other, UNION the
midpoints of each edge's interior sub-segments, of the distance to the other's
surface. The midpoint term is what closes candidate 1's blind spot (a bar through
a plate) without paying candidate 2's intersection-polyhedron cost. `W-OVERLAP`
also gained the relation exemption, so it asks UNRELATED pairs only. Every row of
this entry's class left the tree and the animation rung reached **0 FAIL** with
its first baseline. DECISIONS carries both rulings with their measurements. The
predicate patch stays in `agent-plans/attachments/` — its exact machinery
(`orient3d`, `tri_carries`, `seg_crosses_tri`) is what the measure is built on;
only its VERDICT was refused.

**One trap the measure found that the predicate had hidden.** An interior test
must be guarded by the target's own BOX. Neither kernel's parity walk is
trustworthy for a point far outside the solid: the reference's Blender `ray_cast`
walk called a point 1.62 below `sensor_tower`'s `mid_ring` inside it, because
`shaft`'s vertical edges run exactly along the `annulus(0.28, 0.55)` inner wall,
and this port's own EXACT walk lost the same way on `beam_scanner`. The box is a
theorem — the interior of a solid lies inside its box — so the guard costs
nothing and it is part of the predicate, not an optimization.

## An attach on a GROUP leaves only per-part rows in the IR — the component map needs the group's own edge back (FIXED)

Measured 2026-08-15 on `stacked_silo_kit` and `orbital_dock`, through the
animation rung's first `I-LOOSE` grading. **Fixed the same day** in
`review.rs::logical_relations` + `group_attaches`.

`attach middle to:base.top by:bottom` attaches two GROUPS. The IR records it
only on the parts underneath: `parts["middle::body"].attach_parent = "base"`,
and no part carries the name `base`. The reference's assembly graph carries BOTH
granularities — measured through `render.py::_logical_relations` on
`stacked_silo_kit`, its edges give
`comp = {base, middle, middle__body, roof, roof__body} → base`, so the GROUP
nodes `base` and `middle` are what connect the three drums. The port unioned the
per-part rows only, so `middle__body` and `roof__body` landed in different
components and `I-LOOSE` fired on a pair the reference calls related.

The naive repair is wrong twice over, and the corpus said so:

* **Expanding a group host to the parts under it** (the `name__` prefix walk)
  puts the HOST's own part into `related`, and `W-FLOAT` reads that set. The
  standard rung immediately lost two true advisories (`hydraulic_ram`'s
  `body__body`, `parts_drawer_v2`'s `chest__carcass`). The reference's own
  `related` on `stacked_silo_kit` proves the point: it holds `base` and NOT
  `base__body`.
* **Adding the group edge only when the host names no part** fixes
  `stacked_silo_kit` and misses `orbital_dock`, whose group `mast_pylon`
  attaches to the PART `spine`, and whose group `radar_head` attaches to
  `mast_pylon`. The reference has both rows.

What the flattening actually leaves is a signature: EVERY part under one
namespace prefix carries the SAME host exactly when that host was named on the
group. `attach_parent` gives a graph node ONE host, so two parts of a group
attached to two different hosts cannot have been attached as a group. That test
is the fix, and it relates the GROUP name, never the host's parts.

`W-FLOAT` hid the whole class through rounds 1 and 2, because both endpoints of
the per-part row enter `related` whatever the host names. Only the COMPONENT map
needs the group node.

One `I-LOOSE` divergence does NOT belong to this class and stays open:
`cargo_crane`'s `boom`+`trolley`. The reference's `_logical_relations` returns
EMPTY `related`, `artic` and `comp` for that asset, and its `part_touch` simply
does not join the two parts (`boom -> [leg_columns, leg_truss]`). That is the
contact-graph tangency class, not the relation map.

---

## `_in_hull`'s 1e-4 re-launch reads the whole COLUMN under a thin part as inside — the halfspace port disagrees, and I-CARRY flips (FIXED)

**FIXED 2026-08-15**: `realize.py::_hull_planes` + `_in_hull` answer a halfspace
test over the hull's face planes, at the port's own `eps` and with the port's
degeneracy rule. The three probes now read 0.0000 on both sides. See
DECISIONS.md, "The hull answers a halfspace test, not a parity ray". The
measurement below is the evidence that ruled the ray out; the names
`_hull_bvh`/`_pose_bvh` in it are the pre-fix ones.

Measured 2026-08-15 by an adversarial differential between
`realize.py::_hull_bvh` + `_in_hull` (a +Z parity ray) and
`hull.rs::Hull::contains` (a halfspace intersection), on the SAME world points,
through the real pipeline on both sides.

The reference answers point-in-hull with a parity ray along +Z. After each hit
it re-launches the ray at `loc + d * 1e-4`. The re-launch is what makes the walk
terminate on a coincident face, but it also SKIPS every surface within `1e-4`
of the previous hit. A convex body gives at most two crossings, so the skip
turns an even count into an odd one:

```
thickness of the hull along the ray at the query point = t
t <  1e-4   →   the exit face is skipped   →   1 hit  →  ODD  →  "inside"
t >= 1e-4   →   both faces are counted     →   2 hits →  EVEN →  "outside"
```

So the reference calls EVERY point in the +Z column below a part thinner than
`1e-4` a point inside that part. The column is unbounded, so the error is not a
tolerance-scale error at all — it is a wrong answer at any distance. The port is
correct here: `Hull::contains` reads the face halfspaces and answers `false`.

`hull.rs`'s header says the two "differ only within `eps` of the surface". That
claim holds for a part thicker than `1e-4` and fails for a thinner one.

**The measured flip, end to end.** A `0.05 mm` shim seated on a turntable
(`p1_shim`: `box((-0.2,-0.2,0.05), (0.2,0.2,0.05005))` on `cyl(0.3, 0.1)` under a
hinge) is checker-VALID. `_lies_inside` reads `0.6410` of the rotor's solid
inside the shim's hull, which is above `CARRY_INSIDE_FRAC = 0.1`, so the
reference SILENCES `I-CARRY`. The port reads `0.0000` and FIRES it. A thickness
sweep puts the flip exactly on the nudge: `t <= 9e-5` gives `0.6410`, `t = 1e-4`
gives `0.5009` (float32 puts half the columns each side of the knife edge), and
`t >= 1.1e-4` gives `0.0000` and agrees.

**A TAPERED part reaches the same flip at ordinary dimensions.** The rule is
per-column, so a part only needs a thin SKIRT, not a thin body. A conical cover
that rises `0.5 mm` over a `0.28 m` radius (`p4_taper`) puts `25.64%` of the
rotor's solid under a sub-`1e-4` column. The reference silences `I-CARRY`; the
port fires it. A dished lid at that ratio is ordinary authored geometry, so this
is not a pathological-input finding.

**An exactly FLAT part is a third route to it.** `hull.rs` states that a
degenerate hull answers `false` everywhere, and reads that off `_hull_bvh`
returning `None`. `_hull_bvh` returns `None` only when `bmesh.ops.convex_hull`
emits NO face. A coplanar cloud still emits a two-triangle SHEET, so the tree
exists and the parity ray counts one hit for the whole half-space below it. A
`quad(0.4, 0.4)` part on the same turntable (`p6_flat`) reads `0.6410` in the
reference and `0.0000` in the port, which calls the cloud `HullKind::Planar`.

**What is NOT exposed.** Three neighbouring classes were measured and closed:

* The exact-boundary bands are `~1e-8` wide, not `1e-12` (the port's `eps`) and
  not `1e-4`. Blender's BVH is float32, so it reads a point up to `1e-8` above a
  bottom face as outside, and a point up to `1e-8` outside a vertical side face
  as inside. At meter scale that is 10 nm; neither side's answer is meaningful
  there.
* A +Z ray that grazes a VERTICAL hull face, or the column under a hull EDGE or
  VERTEX, flips only on the candidate's BOTTOM-face plane. A rotor grid holds
  `n` z-levels, so one coincident plane can move at most `1/n` of the sample —
  `7.1%` at `_CARRY_GRID = 14`, below the `0.1` threshold on its own.
* The `64`-hit cap is unreachable. The re-launch moves strictly forward along
  +Z, and a convex body meets a line in ONE interval, so the walk takes at most
  2 hits. The measured maximum over every probe is 2.

**The fix, as landed.** Alex ruled the REFERENCE moves, so no pin was written.
`_hull_bvh` became `_hull_planes`, which returns the hull's face planes turned
outward by the hull's own vertex centroid, and `_in_hull` tests every halfspace
at `eps = 1e-12 · max(scale, 1)`. `_cloud_is_flat` reproduces the port's
dimension walk, so a coplanar cloud answers `None` instead of a two-triangle
sheet the ray could read a column under. `_solid_points` keeps the parity walk,
because it samples the part's OWN mesh and that is not convex.

---

## `I-CARRY`'s host exemption turns on an f32 TIE the two realizers do not share

Measured 2026-08-15 while the port landed (`review.rs::carry_advisories`).

`realize.py::_wraps_footprint` asks whether the candidate SURROUNDS the rotor,
and its third condition is exact and strict: `cmn.z < tmx.z`, the candidate's
underside strictly below the rotor's top. At an exactly flush seat the two are
EQUAL, the condition is false, and the advisory fires — which the docstring
states is the intended side.

`spaceship_patrol`'s `gun::traverse` pair sits on that knife edge, and the two
kernels do not answer it the same way:

| side | candidate `gun__base` z-min | rotor `gun__body` z-max | `cmn.z < tmx.z` |
|---|---|---|---|
| reference | `-0.28999999165534973` | `-0.28999999165534973` | false → FIRES |
| port | `-0.29000000000000004` | `-0.28999999165534973` | true → SILENT |

Both numbers name the same authored length. Blender stores every mesh vertex as
FLOAT32, so the reference quantizes BOTH boxes to `f32(-0.29)` and the flush
seat is an exact tie. The port keeps f64, and only ONE of the two boxes carries
the f32 value — `gun__body` is `dome ∪ cheek |> bevel(0.008)`, and the port
reproduces the reference's f32 bevel output to stay inside the ε mesh gate,
while `gun__base` reaches its z-min by f64 arithmetic alone. The tie breaks by
`8.3e-9`, and one exact predicate reads the break as a whole different verdict.

This is the `f64-exactness` divergence class the differential already knows from
`W-ZFIGHT`, reached through a new door: an EXACT comparison between two lengths
that were computed by different routes. It is not an `I-CARRY` rule defect and
the port is not wrong — a tolerance here would be a constant in a unitless
language, which is exactly what `DECISIONS.md` "I-CARRY reads contact exactly,
at zero DOF" refused. It stays a measured divergence on the ungated `animation`
rung.

The landmine for the next porter: when a reference predicate compares two
lengths for equality, agreement depends on both sides quantizing the two lengths
the SAME way, not on either side being accurate. Grade such a predicate on an
asset whose seat is flush, or the agreement is untested.

## A runner header printed to a pipe lands AFTER an isolated child's output

Found 2026-08-18, building the ordering-independence harness. The gate
runner prints a header (isolation mode, suite order, the shuffle seed)
and then spawns each suite. The parent's stdout is a PIPE when an agent
or CI captures it, so the header sits in a block buffer; an isolated
child writes straight to the inherited fd. The log then shows the seed
AFTER the output it seeds — exactly the record that must replay itself.
The fix is `flush=True` on every header print (`aitna/tests.py`). The
law: a reproduction token is worthless unless it is FLUSHED before the
work it reproduces.

## The kernel's `face_id` can carry a second triangle layer, because only its equality inside one coplanar face matters

Found 2026-10-19, carrying the texture-space layer (R18) through the kernel
boolean. `manifold-rust` gives the port ONE per-triangle channel, `face_id`,
and the provenance id already rides it. The texture-space map rides it too, as
a PAIR: each distinct `(provenance id, texture map)` pair has one id, and the output
ids lead back to both layers. (Since 2026-12-30 only `csg::Side::new` gives ids, in the two
cases of "`MeshGL.face_id` is not an inert tag". Else the faces lead back to both layers.)

Why the geometry cannot change: the kernel reads `face_id` only in
`TriRef::same_face`, which also requires equal `mesh_id` and `coplanar_id`.
The id is constant across each kernel coplanar face (the first triangle decides), so
a pair id refines nothing that `coplanar_id` does not already separate. The unit
test `a_kernel_union_carries_each_operands_texture_map` checks that the
positions, triangles and provenance of a union are bit-identical with and
without the placement mark.

The landmine: a per-TRIANGLE id that is NOT constant across a face does change
the geometry (`kernel_faces` documents the 1680-vs-1656 vertex measurement).
Any future layer that rides `face_id` must go through the same per-face rule.

## After the R10 rename, `base_color` and `colors` still occur in two records — and they are correct there

Found 2026-10-19, in the IR 4.0 release commit. Ruling R10 renamed the SOURCE
keys and the WIRE fields: `MaterialDef.base_colour`, `TextureDef.colours`. Two
other records still spell `base_color` and `colors`, on purpose:

- The `material_equiv` PBR record (`finish.rs::material_pbr`, `tex_info`, and
  the reference extractor in `grammar_freeze/material_equiv.py`). Its keys name
  the glTF and Blender Principled slots (`base_color`, `emission_color`), not
  Aitna keys, and its 295 goldens under `aitna/golden/material_equiv/` are
  Blender-baked. A rename there needs a Blender re-bake and is a separate,
  reviewed change.
- The GLB `extras.aitna_texture` record. Its channel keys come from the PBR
  record (`realize.rs::texture_of`), so they stay `base_color`. A composed
  texture tree inside it IS the wire value, so its leaves spell `colours`.

The landmine: a text-level rename (`sed s/base_color/base_colour/`) over
`finish.rs`, `realize.rs` or `material_equiv.py` breaks the material gate
against goldens that this container cannot regenerate. Rename a key only where
it reads a `MaterialDef` or `TextureDef` value: `m.get("base_colour")` reads the
wire; `pbr.get("base_color")` reads the PBR record.

## One float32 rounding per vertex needs f64 from the PRIMITIVE, not only from the transform (2026-10-19)

The contract: a leaf vertex stores `f32(M · p)`, where `p` is its f64 local
position and `M · p` is computed in f64. That is the value the f64 Rust kernel
rounds, so both kernels store the same float32 vertex.

**What broke it, in two layers.**

1. `realize.py::_bake` and `_xform_mesh` applied the composed f64 `G.Mat4` as a
   float32 `mathutils.Matrix` to float32 vertices (`bm.transform`,
   `mesh.transform`). On `test_geo.py`'s `ZF_DECAL`, `f32(f32(0.01) + f32(0.04))`
   is not `f32(0.05)`, so two faces at the one design plane `z = 0.05` keyed
   two exact planes and `W-ZFIGHT` went silent.
2. Applying `M` in f64 to the STORED vertex is still two roundings, because the
   bmesh builders had already stored the local positions in float32:
   `f32(−f32(0.04) + 0.04) = 8.9e-10`, not `0`. That silenced `W-ZFIGHT` on
   `pile_driver`, `gondola_line`, `lib/radar`, `pan_tilt_sentry` and
   `stamp_press`, where the old reference and Rust both fire.

**The fix.** The builders emit f64 locals (`_loc`), and `_bake` / `_xform_mesh`
transform those and write each vertex once. `create_cone` and `create_circle`
keep the operator's topology and take closed-form positions, which agree with
the operator to about one ULP. `create_uvsphere` stays on the operator: its
rings sit about 15 ULPs off the closed form, so a closed-form position would
MOVE the vertex, not only round it. Sweep, loft, skin, fill and revolve still
round twice, because their vertices come from float32 mathutils types or the
SCREW modifier.

**Measured effect.** 18 pins went stale: 14 `_CONTACT_RETENTION` and 3 `_BEV_R2`
mesh pins, and the `harbor_crane` `W-ZFIGHT` pin. Three rows now disagree with
Rust, and in each one the single-rounding reference EXPOSES an older weakness:

- `draped_cable` `W-ZFIGHT`: the port's `mixed-precision` split. The union part
  meets the kernel and stores `0.9200000166893005`; the group part never does
  and stays `0.92`. The reference is now the consistent side.
- `block_and_tackle` `I-CARRY`: the strict `above` test at an exact tie of the
  box centres (`−7/5` against `−7/5`). The sheave's z-min is now exactly
  `f32(−1.58)`, but the block's top comes through Blender's float32 `shell`, so
  the tie breaks. The old reference kept it by rounding accident.
- `align_probe` `W-OVERLAP`: `_overlap_depth` finds no interior candidate when
  two cylinder walls coincide to `~7e-18` (TECH_DEBT, "`_overlap_depth` reads
  zero on coincident walls").

The lesson: an exact STRICT predicate on float32 data breaks design-value ties,
and a measure built from proper crossings cannot see surfaces that coincide.
Fixing a rounding can therefore move a verdict away from the denotation. Grade
such a fix against the exact design values, not against the old output.

## The contact band must hold the triangles that TOUCH — `BVHTree.overlap` dropped a coaxial stud's cap (FIXED 2026-10-19)

**The symptom.** On `align_probe`, `stud_flat` and `stud_centred` are coaxial
`cyl(0.04, 0.12)` studs with z ranges `[−0.01, 0.11]` and `[−0.06, 0.06]`. The
port reported a `W-OVERLAP` depth of `0.0399`. The reference reported `3.4e-4`,
and after the single-rounding change it reported no pair.

**The mechanism.** The two walls coincide, so no vertex of either stud is
strictly inside the other, and no edge properly crosses a triangle of the other.
The only candidates that reach the shared interior are the midpoints of the CAP
diagonals. Each cap triangle has all three vertices on the other stud's wall:
it TOUCHES that wall and crosses nothing. `render.py::overlap_pairs` built the
contact band from `BVHTree.overlap`, and Blender's float32 triangle test drops
such a touching contact arbitrarily. Measured with the instrumented `bands`:

| tree | `BVHTree.overlap` pairs | cap triangles in the band | depth |
|---|---|---|---|
| before single rounding | 16 | 8 rim "ears" | `3.4147e-4` |
| after single rounding | 12 | none | 0 (no pair) |
| `tris_meet` band | 142 of 188 triangles of `stud_flat` | all | `0.019957` |

Every band edge of the second row lies on the other wall, and `on_surface`
rejects each of its midpoints, which is correct. The `3.4e-4` of the first row
is the 48-gon's sagitta: an ear's chord skips one rim vertex, and its midpoint
sits `r · cos 3.75° · (1 − cos 7.5°) = 3.41e-4` inside the facets.

**The measure was right; its band was not.** DECISIONS defines the band as the
triangles that MEET the other part. `review.rs::overlap_bands` computes that
with `tri_tri_intersect` (Möller), which answers True for a touching pair, so
the port saw the caps. The reference now calls `realize.py::tris_meet`, a
step-for-step port of that test, behind a conservative BVH range query.

**The defect broke the CONTINUOUS property.** With the old band, two coaxial
`cyl` parts (one moved by 0.05) measured `0.019957` at a radius difference of
`±1e-7` and 0 at a difference of exactly 0. A near-coincident wall crosses the
other stud's cap, so a proper crossing put the cap in the band; the exact
coincidence was the one configuration the band lost. The `tris_meet` band
measures `0.019957` in all three cases.

**Why the two kernels still report different numbers.** The midpoint term reads
each kernel's own cap triangulation. The port fans the cap, so one diagonal runs
through the axis, and its midpoint sits at the apothem, `0.03991`. Blender's
`loop_triangles` has no chord near the axis, and its deepest chord midpoint
is `0.02` from the axis, which gives `0.0399 − 0.02 = 0.019957`. DECISIONS
accepts this difference ("What still cannot agree to the last digit"): the
pair is graded, the depth is logged.

**Cost.** The band is now a Python loop over the triangles of one part inside
the other's box. `overlap_pairs` on `solar_concentrator` went from 3.5 s to
5.3 s, and on `carousel_lamp` from 0.8 s to 1.8 s.

**The lesson.** A band, a candidate filter or any other cost gate in front of
an exact measure must keep the DEGENERATE incidences: touching is meeting.
Blender's own triangle test is not that predicate, and coincident geometry is
exactly where it fails. `test_geo.py`'s `check_coaxial_depth` pins the case.

## The exact value layer's constructive engine: five things that bit Part 1 (2026-10-20)

Found while building Part 1 of `agent-plans/2026-10-19-zfight-visibility-precision.md`
(`aitna/exact_real.py`, `rust/aitna-core/src/exact_real.rs`; §J.5 has the numbers).

1. **`hyperreal` 0.13.0 does not terminate on nested trigonometry, and the
   hang is at CONSTRUCTION, not at evaluation.** `sin` nested 4 deep runs for
   more than 100 s inside `Computable::sin` itself, and `cos` nested 5 deep
   for more than 20 s; each constructor runs eager structural analysis of its
   argument. Its `atan2` also decides the quadrant with `Computable::sign`,
   which refines only to `2^-2000` and then reports zero. This is why Part 1
   uses neither candidate crate.
2. **A magnitude read at precision 0 makes a deep tree cost the SQUARE of its
   depth.** `msd()` read `approx(0)`, which asks the children for digits; the
   later, finer read computes them again. Each level starts one more pass, so
   340 nested `cos` cost 44 s in Python. A STRUCTURAL bound (`|cos| <= 1`,
   `|a + b| < 2^(max + 1)`, `|ab| < 2^(ma + mb)`, `_bound()`) answers without
   digits: 2.6 s. `Inv` and `Ln` still read digits, because only digits give a
   LOWER bound.
3. **The digits depend on the ORDER of the requests.** A node's cache serves
   a coarser request by rounding its finer approximation, and that rounding
   can differ by 1 from a direct computation. So two kernels compute the same
   integer `A` only if each node asks its children in the same order. The
   Python and Rust engines are line-for-line ports for that reason, and a
   shared node whose value must not depend on an earlier comparison (`Rat`,
   `π`, `ln 2`) is never served from a finer cache.
4. **A deep expression must use `defs` on JSON.** `serde_json` refuses a
   literal nested more than 128 levels ("recursion limit exceeded"). The
   fixture writes a deep tree as a chain of `"#name"` references, and both
   `from_json` readers resolve them in dependency order without recursion.
5. **A recursive engine needs a stack in proportion to the tree's depth,
   and so does a recursive DROP.** The first engine recursed once per level
   and needed 1 MB of release stack (8 MB debug) at the first cap of 1024
   nodes (the cap is 256 since Alex's ruling of 2026-10-20). It is now driven
   by an explicit stack of requests (plan §J.5), and the deepest trees measured
   at the cap pass on a 16 KB thread (release). Two traps on the way: a Rust `Rc` tree drops
   recursively by default (`Cr`, `Node` and `Folded` now unlink their
   children into a work list in `Drop`), and the request ORDER must stay the
   recursive order, or the digits change (item 3); the fixture's pinned
   integers `A` caught that at once. The measurement script
   `tools/measure_exact.py` still recurses in its own helpers and raises the
   recursion limit for them; the API does not.

## A `test_eval.py` case that is not in `CASES` never runs, and can be red for months (2026-10-20)

`aitna/bpy/test_eval.py` runs the functions named in its `CASES` tuple, not
every `test_*` function in the module. `test_mix_head` (texture-sort step 1)
was written but not added to `CASES`, so it never ran. When step 2 added it, it
failed at once: it called `eval_shape` without `strict=True`, and an evaluation
error became a skipped part (an empty list), not the `EvalError` the case
expected. The fix is in the step-2 commit (both `test_mix_head` and
`test_ring_ops` pass `strict=True` and are in `CASES`). **The rule:** a new
case goes into `CASES` in the same edit, and a case that expects an
`EvalError` evaluates with `strict=True`.

## The `material_equiv` extractor reads a texture-tree node BEFORE the leaf arms (2026-10-20)

`grammar_freeze/material_equiv.py::_texture_info` walks the Blender graph
back from a BSDF socket and names a leaf by its node type: a Vector Math
`MULTIPLY_ADD` is a leaf's `range:`, a Map Range is the `dots` threshold.
Step 2 of the texture sort draws `remap` as a `MULTIPLY_ADD` and `smoothstep`
as a Map Range (`render.py::_tex_op_socket`), so those arms would misread a
composed texture as a leaf. Every tree node now carries a label with the
prefix `aitna_tex_` (`render.py::TEX_TREE_PREFIX`), and the extractor tests
the prefix FIRST and returns the kind `tree`, the record
`finish.rs::channel` writes for every `TexOp`. `finish.rs::tex_info` (the
fourth copy of the record, above) does not change: it never sees a tree.

## A `part cap` made every `cap … on X` in its shape `E-SORT` (FIXED 2026-10-21)

Both checkers resolved a call to `cap`/`caps` as the user binding whenever ANY
binding named `cap` was in scope (`self.lookup(h) is None` in `checker.py`, and
the matching `matches!(h, "cap" | "caps") && self.lookup(h).is_some()` in
`sem.rs`). Every other head yields only to a `fn`. So `part cap = cyl(…)` made
`finish (cap(at: end) on post)` an `E-SORT` ("got Solid"), even with a different
host. The evaluator never agreed: `_finish_target` reads `cap … on X` by its
syntax, so it would realize the selector the checker refused. Three of ten
r49/r50 assets named a part `cap`; the `W-SHADOW-HEAD` lint made each author
rename it, which hid the defect.

The guard exists for one real case: `faces from cap(normal: …)` on a `let cap`
is the BINDING, with no host. Both checkers now follow the evaluator rule: with
a host (`on X`, or a positional for `caps`) the call is the selector; without
one, a bound `cap` is the binding. The sem boundary cases
`cap_selector_beside_part_named_cap`, `cap_selector_on_part_named_cap` and
`cap_binding_without_host` each pinned `W-SHADOW-HEAD` as the ONLY code, and
`finish.rs::a_part_named_cap_does_not_capture_the_cap_selector` pins the
realized areas. **The lesson:** a lint that fires on a name can hide a
resolution defect behind the rename it asks for.

**Superseded the same day** by the capture survey below. The `faces from`
operand rule is not special to `cap`: it holds for every head word. With that
rule in the `faces` branch, the `cap` guard went away, and a host-less
`cap(…)` outside that operand is the selector (refused for its missing host,
as both evaluators refuse it). The three boundary cases are now `CLEAN`.

## Which binding captures a head: the survey, and four checker/evaluator splits (2026-10-21)

`W-SHADOW-HEAD` fired on every binding named after a head, and its message
said the name "reads as a call to that head". A probe matrix over both checkers
and both evaluators (head form × binding form; the evaluator verdict read off
the compiled IR) showed that only two forms capture a call `h(…)`: a `fn`, at
any scope, and a file-scope `shape`. A `part`, `let`, param, anchor, surface,
joint, joint DOF, fn argument, closure argument or import alias captures no
call. The lint now fires on those two forms only (DECISIONS.md).

The survey found two checker defects of the `cap` kind. Both are FIXED, with
sem boundary cases:

- **A shape named after a head.** Both evaluators instance `cube(k: 0.25)`
  when a file-scope `cube = shape {…}` exists (`call()` tries
  `_resolved_subshape_call` first; the Rust twin resolves it in
  `compile.rs::part_instance`). Both checkers typed the builtin `cube` and
  refused `k:` with `E-ARG`. A `ring = shape` made `ring(count: 2, …)` a
  `W-FRAMESET-PART`. The checkers now route the call to the shape-instance
  rule (`_inf_shape_call`; the `shape_call` test in `infer_call`). A pipe
  `x |> h` never instances a shape in the evaluator (`apply_transform` has no
  shape branch), so a piped call keeps the head (`call._piped`, `piped_head`).
- **The `faces from X(normal: …)` operand.** `_finish_target` peels the call
  to `A.Name(X)` for every `X`. So a `let cube` or `part scale` is the
  operand, but both checkers dispatched the builtin first: `cube` gave `E-ARG`
  on `normal:`, `scale` and `planar` gave `E-SORT`. Case `cap` was the one
  head with a special guard.

**RESOLVED the same day** by the rule "A callable binding may not take a head's
name" (DECISIONS.md, RATIFIED by Alex 2026-10-21): each of the four splits below
needs a callable named after a head, and that binding is now `E-SHADOW-HEAD` in
both checkers and refused in both evaluators. They stay here as the evidence for
the rule.

Four splits were LEFT, because the intended rule was not clear. Each is a split
inside the evaluators, or between the evaluators and GRAMMAR_SPEC §1.4:

1. **A pipe to a transform head.** With a `fn move` (or `scale`, `rotate`,
   `bevel`, `offset`, `shell`, `align`, `panel`, `fracture`), `x |> move(v)`
   runs the BUILTIN in both evaluators: `apply_transform` tries `_xf_*` before
   `_maybe_fn`, and the Rust pipe match has an arm for each. The checkers type
   the fn. The two evaluators also split: Python has `_xf_inset` and Rust has
   no `inset` arm, and Python runs a `fn` before the piped build ops while the
   Rust match runs the builtin `extrude`/`weld`/`thicken`/`loft`/`revolve`/
   `smoothmin`.
2. **Syntactic finish and edge targets.** With a `fn cap`/`planar`/`faces`/
   `caps`, `finish (cap(at: end) on b)` realizes the SELECTOR
   (`_finish_target` reads syntax), but a mount through `call()` runs the fn.
   The checkers type the fn everywhere. `bevel(…, on: edges(…))` beside a
   `fn edges` reads the selector the same way.
3. **A fn passed as a value.** `let cube = big` or a fn argument that receives
   a fn: the Python evaluator calls it at `cube(1)` (`_maybe_fn` reads
   `FnVal` in locals and the cache). The Rust evaluator has no `Val::Fn` and
   runs the builtin; both checkers type the builtin and accept `big` as a
   value with no sort error.
4. **Rust evaluator gaps.** A shape-body `fn ring`/`fn map` with `of { … }`
   runs the builtin combinator in Rust (the stamp path in `compile.rs`) and the
   fn in Python. A shape instance inside an expression (`cube(1) ∪ sphere(1)`
   beside `cube = shape`) instances in Python and runs the builtin in Rust;
   both checkers now refuse it (`E-SORT`, a Group in a boolean).

One capture of a VALUE is not covered by any lint: a binding named after an
easing family (`let linear`, `let quad`; also `sine`, `cubic`, …) replaces the
bare easing word, so `ease: linear` reads the binding (`_inf_Name` and
`_ev_Name` both try the scope before `_easing.FAMILIES`). It is an `E-SORT`
unless the binding is itself an Ease. **RESOLVED:** an easing word at an Ease
position is now its curve (DECISIONS.md, the easing-word sub-entry), and
`W-EASE-WORD` names the binding it does not read. The survey missed one more
split here: the Rust evaluator (`anim::eval_ease`) already read the family first,
and through every `let` hop, so `ease: tame` over `let tame: Ease = quad` beside
`let quad: Ease = bezier(…)` gave the `quad` family in Rust and the Bézier in the
reference. A probe over the anim output, not the checker, is what shows it.

## The two kernels' `back` family is one ulp apart, so an Ease parity pin is 1e-15, not bit for bit (2026-10-21)

The reference writes the `back` family as `_C3 * t ** 3 - _C1 * t * t`
(`easing.py`), and the Rust twin writes `C3 * t * t * t - C1 * t * t`
(`easing.rs`). `t ** 3` is one `pow` call with one rounding; `t * t * t` is
two products with two roundings. At `t = 0.3`, `back.out` is
`0.9071322600000001` in Python and `0.9071322600000002` in Rust. The
animation gates do not see it: the dump rounds every driver value to 9
decimals (`anim::round9`). A unit test that compares an eased sample across
the kernels bit for bit fails on this, even when the combinator under test
(`clamp`, `smoothstep`) adds no rounding of its own. So
`anim.rs::clamp_and_smoothstep_of_an_ease_match_the_reference` holds its pins
to 1e-15. The family itself is not changed here: a change moves Rust samples
and needs the anim ratchet re-baked.

A second surprise from the same work: an `ease:` argument on an `animate`
line takes no BARE pipe. `ease: back.out |> clamp(0, 1)` is `E-PARSE`, because
a clause value is one operand and the statement ends before the `|>`. A `let`
is not needed: the parenthesized pipe `ease: (back.out |> clamp(0, 1))` and the
call `ease: clamp(back.out, 0, 1)` both parse and check clean. (This entry first
said "bind the curve with a `let`", which works but is not the only way.) Since
2026-10-21 both parsers name the two spellings in the `E-PARSE` message
(`parser_postfreeze.pipe_after_clause_msg`, `parser.rs::PipeAfterClause`), and
the cheatsheet's Ease block shows them.

## A per-node mark in `sem.rs` must survive the pipe clone and the second inference (2026-10-21)

The easing-word rule marks the `Name` nodes at an Ease position, and the
inference of a marked node types it `Ease`. The reference keys the mark by
`id(node)`, and the Rust port first keyed it by `expr_id` (the node's address).
Two Rust paths defeated that, and the reference has neither:

- `infer_pipe` infers a CLONE of the piped subject (`p2.push(left.clone())`), so
  `ease: (quad |> clamp(0, 0.4))` read `quad` through the scope. A clone keeps
  its span, so `Sem::ease_words` keys by `(span.start, span.end)`.
- `walk_member` inferred an `animate` statement's `ease:` value once, unmarked,
  before `check_animate` inferred it again with the mark. The first pass
  emitted the `E-SORT`. The `ease:` value is now inferred only in
  `check_animate` (and in `walk_member` only when no shape body is open).

**The lesson:** an `expr_id` key is safe only for a node the checker infers in
place. Before a new per-node mark, grep for `.clone()` of the marked subtree and
for a second `infer` of the same statement field.

## The exact value layer: four things that bit the Part 2 build (2026-10-21)

The `W-ZFIGHT` Part 2 build (`aitna/exactnum.py`, `rust/aitna-core/src/exactnum.rs`,
the IR 6.0 switch) met four traps. Each one cost a kernel divergence that
`grammar_freeze/ir_equiv` with `AITNA_IR6=1` found.

- **An exact value in a duck-typed kernel goes further than in a typed one.**
  The Python `Exact` supports `+ - * /` and comparisons, so it flows into code
  that the Rust port reads through `as_f64()`: the chart layout's
  `_axis_positions` computed `lo + (hi - lo) * j / div` exactly in Python and in
  f64 in Rust, and `connect` read exact frame positions. The two kernels then
  round differently. The fix is an explicit lowering point in Python
  (`exactnum.lower`) at the boundary of the first scope, never a wider Rust
  scope by accident. **The rule:** the exact scope is a closed list
  (`spec/aitna_operational_semantics.md` §7.1); a site outside it lowers on
  entry in BOTH kernels. `ir_equiv` with the switch ON is the check.
- **The negation of an exact zero lowers to `+0.0`.** `-0` in source is the
  exact `0`, whose lowering is `+0.0`; the f64 path gives `-0.0`. The Rust
  `Num::neg` first negated the cached f64 and wrote `-0.0` (`align_probe`'s
  `frame(origin: (-0, -0, 0.4))`). The lowering of `-x` is `-(lowering of x)`
  except at zero.
- **A tagged tuple looks like an exact expression.** On the 6.0 wire an exact
  value is a list headed by a node name, and a finish `target` is a list
  headed by a string too (`["region", part, {...}]`). The first `wire6::emit`
  skipped every list headed by a string, so a prim inside a finish target kept
  its `$x` record on the wire. Walk every list; decode an exact expression
  only at the positions that hold one.
- **`Mat4()` is the exact identity when the switch is ON.** The reference
  composes a stamp as `translate(pos) @ Mat4()` and a mirror's first copy as
  `Mat4()`; the Rust port used the f64 constant `Mat4::IDENT` there, and an
  exact product with it is inexact. `Mat4::ident()` is the value-layer identity;
  `Mat4::IDENT` stays for the realizer and the review, which compute in f64.

## The exact value layer: three things that bit the Q13–Q15 round (2026-10-22)

The rulings Q13, Q14 and Q15 and the pre-release items of `W-ZFIGHT` Part 2
met three traps. Each one was a kernel divergence or a lost diagnostic.

- **An exact helper must not replace a shared f64 helper.** Ruling Q15 needs
  the exact centroid of `about: center`. `Env._geo_centroid` also feeds
  `chart.py`, which the Rust port computes in f64; an exact `_geo_centroid`
  made the Python chart exact and the kernels diverged. The exact bounds are a
  SEPARATE function (`_geo_aabb_x`, `_centre`; `geom::geo_aabb_x`),
  called only from the consumers of the first scope.
- **A post-walk check in `sem.rs` must point at its statement.** The Rust
  `check_where_rest` called `self.err`, which takes the current span. That
  span is the same for every `where` of a shape, and `emit` deduplicates on
  `(code, span.start, msg)`, so two false predicates gave ONE `W-WHERE-REST`
  where the reference (`err(..., st)`) gives two. No corpus case had two. The
  check now calls `err_at(st.span, …)`.
- **`true` and `false` fold as FLOATS in the checker.** `vocab.BOOLS` maps
  them to `1.0` and `0.0`, and `_scalar_folder` reads `BOOLS` after
  `CONSTS`, so the exact `where` fold keeps them INEXACT, although the
  evaluator's `exactnum.const` makes them exact. A Rust twin that reuses the
  evaluator's constant table (`eval.rs::const_num`) makes them exact and can
  decide a tie the other way. The fold's table is the checker's, not the
  evaluator's (`sem.rs::const_name_x`).

## Exact joint pivots: three things that bit the build (2026-10-22)

`grammar_freeze/ir_equiv` with `AITNA_IR6=1` found each of these as a
kernel divergence (7 shapes on the first run).

- **A Python f64 `Mat4` can transform an exact direction exactly.**
  `G.Mat4.translate((0.0, 0.0, z))` keeps the integers `1` and `0` in its
  linear part, so `xform_dir` of an exact vector returns `Exact` values
  although the matrix is INEXACT (`m.x is None`). The Rust `Mat4` holds f64
  only, so its exact transform needs `x`. An exactness test must ask the
  matrix (`mat.x is not None`), not the types of the result
  (`_xpose_point`, `_xpose_dir`).
- **The Rust port record reads the ANCHOR NODE.** A `to:inst.port` target
  reads `compile::PortRec`, which the Rust port builds from the sub-shape's
  `AnchorNode` fields. Those fields are the lowering of an exact anchor, so the
  Python port record must hold the same lowering, not the f64 value the
  evaluator computed (`evaluator.plain_anchor`). `hydraulic_ram` moved by one
  ulp until it did.
- **The Rust joint layer is syntax-driven; the Python one is value-driven.**
  The Rust `eval_joint_target` resolves `let` and anchor names to the
  constructor and matches its head; a `fn` that returns a `segment` evaluates
  to a geo path there. Python sees the same `("segment", a, b)` value either
  way. So an exact axis or segment is exact only when the resolved target IS
  the constructor (`evaluator.exact_target_expr`); `telescoping_mast` reads
  its rails from a `fn`.

## The exact value layer does not make the vertices exact (2026-10-22)

Measured on `zfight/review-divergences`, with `grammar_freeze/zfight_probes.py`
and plan section J.7. With `AITNA_IR6=1` the matrix of a node is the exact
rounding of its chain. A vertex is still TWO roundings: the realizer multiplies
the f64 matrix by an f64 local vertex. The review reads a plane exactly from
those floats, so it reads the last-place noise as geometry.

- **A shared edge fires.** `conveyor_tee`'s `junction_cap` face is y = 7/50. The
  `out_rail_a` face is y = 61/400 − 1/80 = 7/50. The realizer stores
  0.1525 + (−0.0125) = 0.13999999999999999. The rail then overlaps the cap by a
  sliver, and the review fires on faces that share one line (a false positive).
- **A flush end is missed.** `bench_grinder`'s shaft cap is x = 23/100. The wheel
  face is x = 43/200 + 3/200 = 23/100. The realizer stores
  0.215 + 0.015 = 0.22999999999999998. The two faces are no longer one plane, and
  the review is silent on a real z-fight (a false negative). The bevel is not the
  cause: its input vertex already holds that value.
- **The switch ON is not "more correct" than OFF.** On `truss_probe` the OFF path
  fires on 5 of the 6 strut pairs by chance of the noise, and the ON path fires on
  1. The exact truth is 6: every strut of one span has the same end-cap plane
  whatever its thickness. The strut frame (`align_z`, an `acos`) has no exact
  form, so no switch can reach it.
- **The Blender reference is not the truth either.** Its f32 store hides the
  1-ulp sliver (`shared_edge_rails`), and it is blind to the strut caps because
  float32 witness noise keys the thick and the thin cap apart.

Do not read a `geo_review_equiv` difference as "the port is wrong" or "the
reference is wrong". Compute the exact coordinates from the wire's `x` records
(`rat` strings) first. The exit is Part 3 (the face carries its generating plane)
or an exact vertex lowering for the exact prims; a tolerance breaks the
parity in the other direction (plan section D, item 3).

## Seven more ways a review divergence is not "float noise" (2026-10-22)

Measured with `grammar_freeze/zfight_probes.py` (twelve probes) and plan section
J.7.1. The 14 `W-ZFIGHT` pins that stay with `AITNA_IR6=1` are not one class.

- **The exposure test reads two parts.** A bottom face on a slab, or a pin cap on
  the floor of a sealed shell, counts as exposed. `block_and_tackle`'s pin cap
  and `conveyor_tee`'s block bottoms are the two cases. Rust is silent on the
  cavity only by vertex rounding: an exact vertex lowering would make it fire.
  Cure the mixed precision and the exposure test together.
- **Mixed precision hides real coincidences.** A union result is float32 and a
  plain part is float64, so `booster_tile`, `draped_cable`, `strider_mech` and
  `block_and_tackle` hold one exact plane as two floats in Rust. The reference
  stores everything as float32 and finds them. `strider_mech`'s `shin` contains
  its `shin_bone`, so the coincidence is also a real modelling redundancy.
- **A quarter turn does not map a float 32-gon onto itself.** `align_probe`'s
  coaxial studs have equal smooth surfaces and equal facet planes in exact
  arithmetic. The float `cos` and `sin` of the vertices differ by 7e-18, so the
  facet planes key apart.
- **A grid on a sphere stacks four studs at each pole.** `sphere_grid_probe`
  places 12 studs on 2 points. The chart frames are floats, so Rust finds 7 of
  the 12 coincident pairs.
- **`iris_hatch` is a geometry difference.** The old pin `region-boundary` is the
  wrong reason: the Rust bottom flat of one leaf reaches r = 0.46, where a
  bevelled flat reaches 0.4545. Do not look for a tolerance.
- **`tower_crane` is a reference artefact.** Blender's union of stacked slabs
  leaves a doubled -Z face in z = 0.28. The solid has none.
- **The strut caps are six pairs, not two.** All the struts of one span share the
  end-cap plane. The reference and the port report 1 of 6 (ON), the 5.x path 5 of 6.

## A noise edge in a 2-D boolean clamps the bevel of the whole part (2026-10-22)

Found with the `W-ZFIGHT` probe `bevel_leaf_ring` (plan section J.7.1, row 16).
`sector(0.46, 0°, 70°) ∖ disc(0.126)`, extruded and bevelled, then turned 240°,
came out of the Rust realizer with no bevel on its arcs. The five other turns
bevelled to r = 0.4545.

The cause is one edge in the 2-D contour, not the bevel. A disc vertex at 240°
lies on the turned sector edge. `csg::planar_boolean_in` quantizes the two
contours to f32, and the clipper put the crossing 9.5e-7 away from the vertex
(extent 0.65). The contour then held an edge of length 9.5e-7. The reference
`use_clamp_overlap` is GLOBAL (see `bevel.rs`, "The clamp"): the width becomes
the smallest `length / rate` over all boundary edges. That edge set the width to
3e-7, so the whole leaf kept its sharp rim at r = 0.46.

The fix is in `csg::drop_noise_vertices`. The 2-D boolean drops a contour point
that lies within `NOISE_EDGE` (1e-5 of the contour extent) of the previous kept
point. The bevel is unchanged. Do not widen a tolerance in `bevel.rs`: the
sliver also folds the beveled corner, so the clamp is the least of its effects.

The mesh gate did not see it. `iris_hatch` carried no `mesh_equiv` pin and passed
with the defect in place, so the ε tolerance on volume, AABB and probe distance is
wider than a missing 0.0055 chamfer on one leaf of six. Only the review, which
compares exact planes and regions, saw the sharp rim. After the fix the mesh gate
still passes (1773 of 1773).
Regression test: `rust/aitna-core/tests/planar_noise_edge.rs`.

## A `weld` that is a boolean operand needs `use_self` on the EXACT solver (2026-10-22)

Found with the `W-ZFIGHT` probe `welded_slab_stack` (plan section J.7.1, row 24).
`weld(linear(count: 4, offset: (0, 0, 0.22)) of { slab }) ∪ pad` came out of the
Blender reference with TWO slabs (top z = 0.5, not 0.94) and a doubled −Z face in
z = 0.28. The doubled face was a symptom. The solid was wrong.

The reference `weld` is `_join`, a concatenation (see "`weld` is a `_join`
CONCATENATION" above). The four slabs touch on three seams, so the concatenation
holds each seam face twice, facing opposite ways. The EXACT solver assumes an
operand that does not intersect itself. With that mesh as operand it kept the
first two slabs and dropped the other two. `mesh_equiv` had pinned the result as
"the coincident-face-contact class" (`tower_crane` `base_static`, volume 2.56
against 8.20 for the port) and never asked why.

The fix is in `aitna/bpy/realize.py`. `realize(g, mat, operand)` takes an
`operand` flag. The `Op` arm sets it for both children. `Xf` and `Weld` pass it
on. A `Weld` with operand set and no fillet still returns the `_join`, and tags
the object with the custom property `aitna_self_overlap`. `_boolean` sets
`use_self` on the Boolean modifier when either operand carries the tag, and
removes the tag from the result. A bare weld stays a join.

Do not fold the items with `∪` instead. The port does that (`realize_boolean_operand`),
and it looks the same. It failed on `desk_fan`: three blades in a tilted frame have
top faces that are only nearly coplanar after the f32 rounding, and the second
`∪` of the fold returned 27 vertices where 171 went in. `use_self` unions the whole
concatenation by winding number in one pass and kept the `desk_fan` rotor volume
(5.1350e-5, the same as the port).

Regression test: `test_weld_operand_unions` in `aitna/bpy/test_geo.py`.

## The IR 6.0 release: a test that compares the serde form is not a wire test (2026-10-22)

The Rust IR holds an exact value as a `$x` side record next to its lowering,
and only `wire6::emit` writes the 6.0 wire form, where the exact value stands
in the field's place and a `Mat4` is its chain. While the switch existed,
the goldens were 5.x, so a test that compared `serde_json::to_value(&ir)`
with a golden compared the wire by accident. At the release three such sites
went red against the regolded goldens: `eval_geo` (171 tests), the geo round
trip of `tests/ir_wire.rs`, and `ide::ir_envelope` with its `geo_hash`
(against the service fixture of `ide_envelope_equiv`). Each now writes or
reads through `wire6::emit` / `wire6::read`. **The rule:** a consumer that
compares or hashes the wire takes the wire form, never the serde form. The
IDE envelope matters beyond the test: the wasm `ir_wire` hands the asset to
the JavaScript, which must see what the service sends.

## A Blender render of an asset is not a picture of its GLB — three traps when you compare them (2026-10-21)

The eval renders come from the Blender reference (`render.py`). A user of
`aitna export glb` gets the Rust GLB. The two draw procedural textures with
different functions and projections (TECH_DEBT, "A procedural pattern under
`uv:box` …"), so an eval verdict on a texture is a verdict on the reference
only. `tools/render_parity.py` puts both in one scene. Three things bit the
measurement that built it:

- **The GLB samples the texture at `(x, 1 − y)`.** The writer stores glTF
  `v = 1 − y` over a raster whose first row is `y = 0`. A comparison image of
  Aitna's own function, baked without that mirror, read ꟻLIP 0.105 against the
  GLB; with the mirror it read 0.015. A random field shows no mirror to the
  eye, so a comparison must apply it on purpose. **Fixed 2026-10-21:** a
  SOLID atlas stores glTF `v` as it is (`aitna_core::atlas`, no `1 − v`), and
  a TILE bakes a procedural leaf with `v` up (`texbake::bake_tile`), so the
  GLB shows `f(u, v)`. An image leaf keeps its row order.
- **At 0 EV the Standard view transform clips a light material to white.**
  Every lit face of a pale finish clips, and the clip hides the texture on it.
  The measurement renders at −1 EV. At 0 EV the `grid` pattern also showed no
  lines in the Blender render while the GLB showed them; at −1 EV both show
  them. That case is not root-caused.
- **The release CLI can lack `export`.** `rust/target/release/aitna` is built
  on demand, so an old build answers `unknown command "export"`. Build it
  (`cargo build --release -p aitna-cli`) before an export comparison.

## A numpy bake of the 3-D kernels is bit-exact only in the twin's operation order (2026-10-21)

`aitna/texfield.py` runs the 3-D kernels on Python floats and on Blender's numpy
arrays, and both must give the Rust value to the last bit, because the hash is
the pattern's layout. They do (500 random points per kernel, |Δ| = 0), under two
conditions the code keeps on purpose:

- **The hash stays in integers.** The array path widens each lattice index to
  `uint64` (`_NumpyOps.u32`) and masks to 32 bits after each product, which is
  `u32::wrapping_mul` in `texbake::hash3`. A float detour (an index kept as
  `float64` and multiplied) loses bits past 2⁵³.
- **The float operations keep their order.** The gradient dot is
  `(gx·dx + gy·dy) + gz·dz` in all three implementations. A `np.dot` or an
  `einsum` re-associates the sum and rounds differently, and the tie cases of
  `floor` and of the checker parity then move.

The array path computes each axis's hash product once per lattice index
(`_perlin3_np`, the `voronoi_f1_3` fast path). That re-orders integer work only,
which is exact. `grammar_freeze/texture_equiv.py` grades Rust against the scalar
path.

## An EEVEE render here takes about 95 s at 1024 px and 64 samples (2026-10-21)

This machine has no GPU, so EEVEE renders through software GL. The render-parity
measurement size (1024 × 839, 64 TAA samples) took 90–105 s per image; one
asset in two views and two variants takes about 7 minutes. The gate
(`aitna/bpy/test_render_parity.py`) renders at 768 px and 16 samples, where an
asset takes 1–3 minutes including its bakes. A and B take the same samples, so
the sample noise is common to both and does not move ΔE00 by itself
(`rp_plain`: mean 0.09, p95 0.48 at both sizes).

## The EXACT boolean scrambles the texture-space attribute (2026-10-21)

`realize.py::_boolean` applies Blender's EXACT boolean modifier. The result does
NOT carry the `aitna_tex` POINT attribute (R18) of the operand `b` onto the
vertices that came from `b`: each takes the value of some other vertex, or zero.
A two-box repro (`box ∖ box`, both with `aitna_tex = co`) gives 8 wrong vertices
of 16, and the remove-doubles pass after it does not change the count. The
shader read that attribute before 2026-10-21 too, so the reference drew every
boolean-made part with a broken texture space; nobody saw it, because a random
field with a wrong coordinate still looks like a random field.
`worn_tool_chest` (`box ∖ pockets`) showed it once both realizers drew one field:
long streaks in Blender, a smooth field in the GLB (ΔE00 p95 6.3).

**Since 2026-12-31 (AF-487)** the attribute is a CORNER attribute, and `_boolean` gives each face the number of its texture map before the
modifier. The solver carries a FACE attribute right. It interpolates a CORNER attribute right too, to 5e-7, but not where two faces lie
flush: there it copies the value of another corner. So the values are made again from the numbers. The text below is the repair of October.

**A rule that goes from triangle to triangle reads the triangulation (2027-01-01).** The first build of AF-487 gave each triangle of a cut wall
the map of its neighbour. In a block with turned pins the long triangles beside a pin then took the grain of the pin far into the block. All tests of
the two kernels passed, because their solids hold one map at each wall. The pixel test of the x-ray found it. A wall now takes one map for
each flat face (`csg.rs::wall_sources`, `realize.py::_wall_maps`).

**The repair:** `_boolean` reads both operands before the modifier: one affine
map `aitna_tex = T·(co, 1)` per operand (`_tex_affine`) and a snapshot of the
positions and values (`_tex_snapshot`). When the two maps agree, the result takes
`T` again on every vertex (`_set_tex_affine`). When they differ, `_restore_tex`
sets each result vertex from the operand vertex at the same position (operand `a`
first). A vertex made by the cut takes the map of `a`, else of `b`. The Rust
realizer has no such bug: it keeps a texture map per triangle
(`Mesh::texture_space`).

**The tolerance (2026-10-22, `tread_plate`).** The first repair fitted the maps to
1e-7 and kept the solver's values when the fits differed. A position and a value
are float32 in Blender, so two fits of ONE identity map differ by 3.5e-7. The
plate (four embossed pips, one engraved slot) met this on its first cut. It then
had no single map, and each later cut scrambled it again: 43 of 67 vertices
carried a value up to 0.85 m from their position. The reference drew a flat
region with chevron banding (ΔE00 close view 2.54 mean, 7.57 p95). The check is
`_TEX_TOL` = 1e-5, and the per-vertex route removes the dependence on the
operands agreeing. `test_geo.py::test_boolean_texture_space` pins both.

## Perlin noise is zero at its lattice points, so a raw `noise` tile hides half its seam (2026-10-22)

The 2-D gradient noise is 0 at every integer lattice point. A `noise` leaf at a whole
`scale:` therefore has equal VALUES at `u = 0` and `u = s`, and only its slope jumps. The
seam test of `uv:chart` must compare against the jump inside the cell, not against zero.
`voronoi` and `dots` have no such zero: they show the seam at any scale. A checker has
an edge at every cell, so a jump measure cannot grade it (use the parity of the cells).

## A bump slope needs three numbers, and two of them hid in the gain (2026-10-22)

The old normal map read `0.0078·dh/d(bbox unit)`. Blender's Bump node (Strength 1,
Distance 1) reads `dh/d(metre)`. The GLB slope over the reference slope is `0.0078/L` for a part of size `L`, so the two
realizers agreed only on a part of 8 mm. The render-parity gate missed it because its slice
held one bump asset with a grain near one pixel. Set the three numbers together: the
height unit (`BUMP_RELIEF_M`), the length unit (metres), and the Bump `Distance`.

## A strip needs a V coordinate, or the tangent frame is undefined (2026-10-22)

A glTF viewer derives the tangent from the UV derivatives. A strip with `v` constant has no
`dp/dv`, so the normal map is read in an arbitrary frame. The strip writes `v` along the
in-face direction perpendicular to X (`texbake::strip_dir`), at the same scale as `u`.
The rows of the strip are equal, so `v` changes no value.

## The export bakes once per slot, not once per texture (FIXED 2026-10-22)

`aitna export glb aitna/eval/programs/solar_concentrator.aitna` took 167 s on a
release build (152 parts, 19 168 triangles). It took 6 s before the texture
export of PR #7. The IDE worker limit is 30 s, so the IDE timed out on it. The
time was all in `build_glb`: compile, realize and finishes took 0.06 s, and the
animation bake took 0.8 s.

**Cause.** The heliostat shape appears 36 times. Each copy owns three slots
(`pad_concrete`, `galvanized` and `mirror_skin`) with the same records as the
other copies but distinct slot names, so `finish.rs` mints 114 slots.
`gltf_material` bakes every procedural channel of every slot. The 72 textured
copy slots cost about 2.3 s each, and that sum is the 167 s. A slot bakes a
1024 by 1024 normal map, a packed roughness and metallic map or a base colour
raster, each with a noise or grid field. `TexBank` already deduped the finished
PNGs on their bytes, so the GLB carries 8 images. The dedup ran AFTER the bake
and so saved size, not time.

**Bisect** (release CLI, same asset, one machine):

| commit | what it adds | export time |
|---|---|---|
| `e928435` (before PR #7) | no procedural bake of a scalar channel | 7.8 s |
| `3e28de8` | auto bake resolution | 5.8 s |
| `024d0c6` | procedural normal bake, not yet wired to the slot | 5.9 s |
| `f060627` | packed roughness and metallic bake at the auto size | 34.5 s |
| `01d5616` | same code, plus formatting and CI | 37.2 s |
| `8008099` | `finish.rs` passes `normal:` into the slot, so the normal map bakes | 166.3 s |
| `03f3dd3` (PR #7 merge) | | 192.3 s |
| `7c9bb4b` (main, 2026-10-21) | | 166.3 s |

Two steps made it slow. `f060627` bakes the packed map per slot (6 s to 34 s).
`8008099` bakes the normal map per slot (37 s to 166 s). The GLB grew from
1.45 MB to 7.9 MB at the same two steps, because each distinct raster is
embedded. The head of the appearance stack (`55e28c5`, PRs 27, 29 and 30)
takes 111 s and writes 12.4 MB. The stack does not fix this.

**Fix.** `TexBank::baked` memoises the PNG of a bake on the exact input
(`{spec:?}`, size, colour flag) for the base colour raster, the normal map and
the packed map. The second slot with the same texture reads the first slot's
PNG. The export takes 7.5 s and the GLB is byte identical (7 880 424 bytes).
Of the 7.5 s that remain, 6.4 s are the distinct bakes. The complexity guard is
`copies_of_one_textured_material_bake_once` in `aitna-wasm/src/realize.rs`. It
counts memo misses, so it does not depend on machine speed.

**Not covered.** The decal, flow and composed-tree (`TexOp`) bakes still run per
slot. No corpus asset repeats one of them across many slots. When one does, key
the memo on the tree and decal records the same way.

**The lesson:** a dedup after a bake saves bytes, not time. A procedural bake is
a pure function of its record, so key the work, not the result. A new per-slot
raster path needs the same memo, and a corpus asset with many instances of one
textured part is the test.

## One raster of a footprint cannot hold the texture of the face (FIXED 2026-12-30)

A decal on a face with a pattern made the whole face white in the GLB (AF-391). The writer
baked the decal to one raster over the footprint, on the plain colour of the host. The sampler
clamps to the border of that raster outside the footprint. A textured host has no plain
colour, so the border took the default.

**Fix.** A slot with a decal and a texture takes the atlas (`solid_trees`), in each `uv:` mode.
The raster of the decals is affine in the colour of the host, `c = paint + keep · host`, so
one bake over black and one over white give a sheet (`decal::Sheet`). The atlas mixes
the sheet over the tree of the host at each texel, for each channel: colour, metallic,
roughness and light. A height does not mix, because its slope at the edge of the mark is a
cliff, so `decal::mix_normals` mixes the slopes. A face with a plain colour keeps the small
raster. **Guard:** `rp_decal_on_pattern` in the render-parity gate, which compares with
Blender. No earlier probe had a decal on a texture, so no gate saw the defect.

**The empty texels of that atlas do not take the mean.** The mean holds the colour of the label, and a small
mip mixes it into the edge of each chart: a faint yellow frame stood round a letter on a tube, at a distance only.
An atlas with decals fills its empty texels from the nearest charts (`atlas::spread`). An atlas
with no decal keeps the mean, so its bytes do not change.

## The SOLID bake runs once per distinct input (FIXED 2026-10-22)

`aitna export glb aitna/eval/programs/solar_concentrator.aitna` took 111 to 144 s
on the head of the appearance stack (`55e28c5`, PRs 27, 29 and 30) and wrote
12.4 MB. The memo of PR 34 does not reach it: the stack replaced the tile bake
with a per-texel atlas bake (`atlas.rs`).

**Cause.** `finish.rs` mints one slot per copy of a part. The heliostat shape
appears 36 times, so the asset has 114 slots. `solid_bakes` made one atlas per
slot name: 40 atlases of 1024 by 1024 texels. `gltf_material` then encoded the
PNG of every raster again for every slot. The writer compared PNG bytes only
after the encode. The non-solid slots (tile bakes) also ran unmemoised in the
stack, because the memo of PR 34 had not reached the new tile paths.

| stage (release CLI, same machine) | before | after |
|---|---|---|
| `solid_bakes` (layout and per-texel bake) | 20 s | 14 s |
| PNG encode and tile bakes in `gltf_material` | about 97 s | under 10 s |
| whole export | 117 s | 24 s |
| GLB size | 12.44 MB | 9.32 MB |

**Fix.** Two memos, both on exact input.

1. `solid_bakes` keys a SOLID bake on: the slot's `tex` records; the UV mode;
   the texture size; for each part, its ordinal and its texture-space box; for
   each triangle, its texture-space corners and image coordinates; and the
   rounded log of the area ratio (placed to texture space). Slots with one
   key share one `SolidCore` (`Arc`): the layout and the rasters. Each slot
   keeps its own `(part, triangle)` index, so each copy writes its own UVs.
2. `TexBank::solid_png` encodes each raster of a `SolidCore` once, keyed on
   the address of the core. The tile paths that the stack added (the composed
   base tree, the composed packed map and the tile normal map) use the memo
   of PR 34 with a key made from the channel records.

**The key is on a grid.** The texture-space map of a copy is the inverse of its
placement, so two copies of one part differ in the last bits of an f64 (about
1e-16), and a coordinate that is 0 in one copy is 1e-17 in the next. A key on
raw bits never matched. The key takes each coordinate on a grid of 2^-24 (about
6e-8 m): finer than the float32 step of the GLB above 0.5 and far below a
texel. A pair that straddles a grid line only fails to share. It never shares
two inputs that differ by more than the grid. The unit of the tile normal map
is a square root of area sums, so its key takes the float32 value.

**The grid is gone (2026-12-30).** "Only fails to share" was the usual case for a part with
many coordinates. A mirrored copy was realized in place, so its coordinates were f32 numbers
of the scene, and one of some thousands was always on the other side of a grid line: 15 equal
cells of an inlaid border had 15 atlases. The key now holds the inputs that have no rounding,
and `same_inputs` compares the coordinates with those of the first slot of the group, within
8 f32 steps.

**What does not share.** Copies whose texture-space triangles differ do not
share. In the solar concentrator the reflector carries a per-copy aim (a
joint pose in the rest mesh), so its texture-space frame is rotated per copy.
The asset keeps 27 distinct bakes of 40 slots, and the 27 images of 33. That
rotation is a modelling difference: a position-based field lands differently on
the rotated mesh, so the bakes must differ.

**What changes in the GLB.** A copy that shares reads the first copy's
atlas layout. The first copy in slot-name order sets the layout. A rotated copy
had its own placed-frame unwrap before, and now reads the first copy's. The
texture-space geometry is identical, so each surface point reads the same
field value. Only the texel placement changes. The other six slow assets
(`chipped_fire_extinguisher`, `tex_ring_probe`, `scuffed_deck_plate`,
`tread_plate`, `pattern_coupons`, `grimy_workbench`) have no repeated part and
export byte for byte as before.

**Guards.** `copies_of_one_solid_part_bake_one_atlas` counts SOLID bakes and
PNG encodes for six copies (one bake, one PNG per image).
`different_solid_parts_do_not_share_a_bake` checks the other side of the key.
`copies_of_one_textured_material_bake_once` covers the tile path. None reads a
clock.

**The Blender reference** lays out one atlas per node tree over every polygon
that reads it (`bake.bake_pending`), so it already bakes a repeated part once.
It does not repeat the work of the GLB writer.

**The lesson:** a dedup on bytes after the work saves size, not time. Key the
work on its exact inputs, and when the input is a float derived through an
inverse, put the key on a grid finer than the output and coarser than the
rounding noise.

## The exact chain stops at the Rust realizer; the kernel keeps a per-triangle reference (2026-10-22)

Found by the `W-ZFIGHT` Part 3 survey (plan §K.1, §K.2). Two facts that a
reader of the code gets wrong in the same direction.

- **The Rust realizer reads no exact record.** With `AITNA_IR6=1` the IR holds
  exact `Mat4.x`, `Prim.x`, `Extrude.x` and `Revolve.x`, but each `Xf` arm of
  `realize.rs` rebuilds the matrix with `Mat4::of(a)` (`x: None`), and the root
  accumulator is the inexact `Mat4::IDENT`. So the switch makes the WIRE exact,
  not the mesh: a realized vertex is still four roundings (the parameter, the
  f64 local vertex, the matrix entries, `xform_point`). Keeping `x` is not
  enough alone: start the accumulator at `Mat4::ident()` too, or
  `Mat4::matmul` falls back to f64 at the root.
- **`manifold-rust` keeps the input reference of each output triangle.**
  `update_reference` copies the whole `TriRef` of the source triangle, and
  `get_mesh_gl` writes `face_id` per triangle. The id is constant across a
  kernel coplanar face only because `csg::per_face_ids` makes it so, to keep
  `TriRef::same_face` (and so the kernel output) unchanged. Do not read the
  first-wins rule as a limit of the kernel; read it as the rule that keeps the
  output bit-identical. One exception: `edge_op::recursive_edge_swap` gives a
  degenerate triangle the reference of its neighbour.

## The pipeline timings: four facts that the step 0 measurement showed (2026-10-24)

The live-edit plan's step 0 (`agent-plans/2026-10-22-live-edit-pipeline.md`
§2.1, §3.2) put a stage recorder in the core (`aitna_core::timings`). Four
things it found are easy to get wrong.

- **One IDE edit compiles the asset at least three times.** `recompile` in
  `ide/src/main.js` calls the wasm `ir_wire`, `channel_tracks` and
  `realize_glb_with_overlays`, and each of them runs
  `compile_static_with_params`. The animation sampler (`anim::bake_clip`)
  then compiles the shape once per key inside the realize. A native export
  of `harbor_crane` or `mining_crawler` runs `evaluate` 101 times. Read the
  `calls` field of the record before you read `evaluate` as "the compile".
- **The first frame after a model swap costs time of its own.** In headless
  Chromium (SwiftShader) the `renderer.render` call that first draws a new
  model takes about 60–300 ms: three.js compiles the shaders of the new
  materials on that call. The IDE record marks `render_start` so the report
  can show it apart from the build.
- **A build killed at a time limit writes no record.** The corpus report
  kills a native build at its limit, so `aitna export glb --timings=PATH`
  also writes `PATH.reached`: each stage when it first starts. The report
  reads it to put `coral_heatsink` and `smoothmin_probe` in the `sdf` class.
  A browser build that the IDE's 30 s worker timeout stops has no record at
  all; the report takes its classes from a native report (`--classes-from`).
- **`std::time::Instant` panics on `wasm32-unknown-unknown`.** The core does
  not choose a clock: `timings::collect` takes one. The CLI passes
  `timings::native_clock`; `aitna-wasm` passes `performance.now()` through a
  `wasm_bindgen` import (`lib.rs::clock`), which a worker and Node both have.

Also: the 167 s `solar_concentrator` export of plan §2 is gone. The native
export now takes 12.4 s, and 10.7 s of it is the bake.

## The live-edit step 2: five facts that the cheap wins showed (2026-10-24)

Step 2 of the live-edit plan (`agent-plans/2026-10-22-live-edit-pipeline.md`
§2.2, §4) added the build session (`aitna_wasm::BuildSession`), the cancel of
a stale build and the progressive render. Five things bit the work.

- **The timing report can time another checkout.** `pipeline-timings.mjs
  browser` starts `python3 -m http.server` on port 55190. When a server that
  another worktree left running holds the port, our server exits at once, and
  the old one answers: the run then times THAT checkout's `ide/dist`. The
  first two runs of this work did so (the call counts did not move after the
  change, which gave it away). The report now compares the served
  `index.html` with the one on disk and refuses a mismatch; choose a free
  port with `AITNA_TIMINGS_PORT`. The browser regression harness
  (`ide/test/browser/harness.mjs`, port 55180) makes the same check; its
  port variable is `AITNA_REGRESSION_PORT`.
- **A short browser run does not compare with a corpus run.** V8 runs a wasm
  function on its baseline compiler (Liftoff) first and recompiles it with
  TurboFan when it is hot. In a fresh page the first programs compile 3–10×
  slower: the `hexapod` IR compile took 8 ms deep in a corpus run and 40–85
  ms as the first program of a page. Compare two runs only over the same
  programs in the same order.
- **A coupled channel's key compiles cannot reuse the edit's compile.** Each
  key binds the driver channel to a DIFFERENT value, so each key's IR is
  another IR (`anim::bake_from_ctx`, `anim::channel_tracks_of`). The session
  removes the three compiles of one source state, not these. A compile is
  pure, so `anim::PhaseMemo` answers a REPEATED value from a memo keyed by the
  f64 bit pattern: the closing key of a seamless loop, and the second half of
  a ping-pong curve. (Since 2026-12-28 one compile serves every key of a channel
  that moves the DOFs of direct joints alone: see "One compile for all the keys
  of a coupled channel".) Removing the rest needs the driver left symbolic in one
  compile (plan step 6) or the stage caches of step 3. (An earlier
  version of this entry said the key compiles bind the channel ALONE. That was
  a defect, fixed in the entry "The animation keys ignored the sliders".)
- **A background rebuild takes a build generation too.** A geometry channel
  rebuilds at 8 Hz with `recompile({ background: true })`.
  `flushGeometryChannel` waited for `building`, but `building` is set only in
  `rebuildMeshes`. So a channel rebuild could start while an edit's build was
  still in `check`, `ir` or `tracks`, take a newer generation, and cancel it
  (`console_deck`, `iris_vent`, `mining_crawler` in the part-1 report). The
  channel rebuild now also waits for `foregroundBuilds`.
- **The IR of an edit now waits for the build worker.** One wasm instance
  cannot share its memory with the other worker, so a compile that serves the
  IR, the tracks and the realize must run where the realize runs. A build
  stops at its next stage boundary, so the IR of a new edit waits for at most
  ONE stage of an older build. The full bake of `solar_concentrator` was one
  stage of about 15 s. It is now one stage for each material (TECH_DEBT, "A
  full bake stage cannot be interrupted").

## The staged full bake: five facts that the split showed (2026-10-24)

The full bake of `BuildSession` is now three calls: `bake_begin`,
`bake_step(i)` for each material, and `bake_finish` (plan
`agent-plans/2026-10-22-live-edit-pipeline.md`, §2.3).

- **The writer interleaves the bake with the document, so a stage cannot
  return a part of the document.** `build_glb` bakes a material when it first
  meets the slot, between the geometry views that claim the buffer offsets.
  A stage therefore does not write anything. It runs `gltf_material` on a
  scratch document and keeps only the memo of `TexBank` and the SOLID bakes
  (`BakeWarm`). The finish runs the real writer, which finds the rasters in
  the memo. This is why the bytes are the same: a memo hit returns the value
  that a miss computes (`TexBank::baked`).
- **The memo key of a SOLID raster is the address of an `Arc`.**
  `TexBank::solid_png` keys the PNG by the pointer of the shared
  `SolidCore`. The memo from the stages is valid only with the SAME cores, so
  `BakeWarm` hands the cores (`SolidPlan::out`) and the memo to the finish
  together. Do not rebuild the plan between the stages and the finish.
- **A SOLID bake depends on WHICH slot of a key pays for it.** Slots with
  identical keys share one core, built from the first slot that the loop
  meets. The key rounds each coordinate to a grid of 2^-24, so two slots of
  one key can differ in the last bits, and the core is the bake of the payer.
  The one-call loop meets the slots in name order. A stage order of its own
  (the material order, or reverse in the test) changed the payer and the bytes
  of `solar_concentrator` (188 KB larger). The release corpus sweep found it;
  the debug cases did not. `SolidPlan` now names the payer of each key (the
  first in name order) and `SolidPlan::bake` bakes the payer first. The
  sweep runs the stages in reverse to hold this.
- **The finish repeats the work that no memo holds.** The memo covers the
  tile, the SOLID, the metallic-roughness and the normal bakes. A decal stack,
  a flow trace and the decode of an author image are not in it, so the stage
  and the finish both run them (TECH_DEBT, "The staged full bake repeats
  unmemoised work").
- **The edit waits for one stage, not for none.** A wasm call cannot stop. The
  worst stage of `solar_concentrator` is a tile bake of 2.6 s native (about
  8 s in the browser).

  ONE stage of an older build. The full bake of `solar_concentrator` is one
  stage of about 15 s (TECH_DEBT, "The full bake is one stage").

## The animation keys ignored the sliders (2026-10-24)

PR #41 found the defect. It existed before #41.

- **Symptom.** A design with a slider at a non-default value showed one
  design and animated another. The tracks table, the GLB clip of an IDE
  export and the material clip all described the design with every slider at
  its default.
- **Cause.** Each animation key re-enters the compile with the driver channel
  bound to the key value. The binding held the channel ALONE:
  `anim::PhaseMemo::rests`, `anim::channel_tracks_of`,
  `anim::bake_material_clip`. The compile of the edit bound the sliders, so
  the base IR and the key IRs came from two different bindings. A coupled
  DOF that reads a slider (`-> az = swivel * k`) makes the difference
  visible. The rig record does not show it, so the `rig_key` stayed equal.
- **Why no test saw it.** Every golden and every corpus equivalence test ran
  with an empty binding. The `a_slider_binding_matches` case of
  `build_session.rs` compared the session with the one-call entry, and both
  ignored the slider in the same way.
- **Fix.** Each key binds the session params, then the channel
  (`anim::bound`). The channel wins over a slider of the same name. The
  public functions `channel_tracks`, `channel_tracks_of`, `bake_clip`,
  `bake_named_clips` and `bake_material_clip` take a `params` argument. The
  wasm `channel_tracks` takes a `params_json` argument after `path`. The
  `PhaseMemo` key is still `(channel, value bits)`. A memo lives in one
  `ClipCtx`, and a `ClipCtx` holds one binding, so the memo never serves two
  bindings. Do not share a memo across bakes.
- **The CLI does not change.** `aitna export glb` and `aitna anim` have no
  slider and pass an empty binding. Their output is the same bit for bit, and
  no golden moved.
- **Test pattern.** A slider value and the same value written as the param
  default in the source describe ONE design. Every output must be equal, bit
  for bit (`rust/aitna-wasm/tests/anim_params.rs`). Use this pattern for any
  new stage that reads the slider binding: it needs no expected value.
- **Python reference.** `service.channel_tracks` had the same defect and now
  takes `params`. Its `TRACK_CACHE` compares `params` beside the rig key,
  because a slider can change a coupled table and leave the rig record as it
  was. The `rig_key` formula does not change, so the Rust key stays equal.

## Move the scope with the expression (2026-12-30)

`Env` holds the scopes as a stack, and a `Scope` says where an expression is written. Two
mistakes gave a value from another scope (AF-320), and only one of them can panic.

- **One `in_scope` around two expressions.** A layout `row |> move(d)` has two of them: `row`
  is written where its `let` is, and the pipe where the reader is. `harvest_comb_level` now
  gets the environment of the READER, and it enters `comb.at` for the layout alone.
- **An expression without its scope.** `Env::defs` holds the names of the body and, below
  them, those of the file. `resolve_def` gave both the scope of the body. Use `Env::follow`,
  which returns the expression AND its scope, and not `bound_def_expr`, when you evaluate
  what you found.
- **A test with one name for one value cannot see it.** Give the file, the shape and the
  binder the SAME name with three values. No program of the corpus does that, so all gates
  were green. `HOLDS` in `aitna/test_naming_law.py` has twelve such pairs.
- **A walk of the source tree has the same duty.** The browser's edits follow a name to its
  literal with no `Env`. They did not move the scope, and a `param` or a closure parameter did
  not hide the `let` of the file (AF-321). `find_let` returns the value AND its scopes. In
  Python, a closure records no end span: `bound_inside` asks the nodes in it.

## Where the time of a review goes (2026-12-30)

One `standard` review of `strike_craft` took 21 s: 6 s of realize and 15 s of rules, and 12 s of
the rules was one of them, `W-ZFIGHT`. It works on exact fractions, and each operation reduces
its result.

- **A coordinate is a float, so most denominators are a power of two.** Then the reduction is a
  shift. The formula decides how many odd denominators appear: `(p − x) / (p − q)` with the
  corners `p`, `q` has one, and `d / (d − e)` with `d = p − x`, `e = q − x` has three.
- **A triangle of one part outside the box of the other part cannot touch the shared region.**
  The box test came before, and it dropped the pair or nothing. `W-ZFIGHT` groups by the plane,
  and a hull has many plates in one plane.
- **`Mesh` cannot go to another thread,** because its texture maps hold `Rc`. The rules of the
  review read positions, triangles and provenance only, so `review::shapes` shares those.
- **A recorder of the stage times sees one thread.** So a review with `--timings` runs on one
  core, and its times are not the time that a user waits.
- **An option of a pick changes a few parts, and most of its review was the review of the
  others.** The depth of each pair took 31 % of it, and the search trees most of the rest.
  `review::solids` gives an equal mesh one tree, and keeps the depth of two of them. The key is
  the bits of the meshes and the tolerance, and not the names. In Chromium one option of
  `strike_craft` takes 6.5 s after a base review of 20 s.
- **A worker call has a time limit.** The editor asked for all options in one call, and that call
  took longer than the limit of 30 s, so a large design never got a row. Now one call reviews one
  option, and the worker keeps the shapes between two calls.

## The derived reading of a tagged tree costs its depth times its size (2026-12-30)

`Geo` has an internal tag (`"$"`), so the derived `Deserialize` copies the whole subtree into a
buffer at EACH node before it knows the kind of the node. A part under ten poses is copied ten
times. The compiler keeps the geo of a part as JSON and reads it back at each seat, and the
finish loop read each part for each finish. On `octopod_strider` this was most of the finish.

- `geo::decode` reads `Xf`, `Op`, `Group`, `Weld`, `Hull`, `Offset` and `Shell` one node at a
  time, with the value and the error of the derive. Use it, and not `from_value::<Geo>`.
- `json!({"child": child})` COPIES `child`, because the macro serializes a reference. Insert a
  large value into the object after the macro.
- `select::Nodes` hashes a part one time. The hash of a node holds the hashes below it, and a
  hash for each node on its own repeats the subtree at each level.

One step of `stature` takes 0.35 s and not 0.63 s (native, one core): finish 0.06 s and not
0.28 s.

## A shared sort for cold call sites saves little of the wasm download (2026-12-29)

Each `sort_by` with its own closure is a full copy of the standard sort. The module holds 554
such functions, 674 kB before compression (tree `bdf80aa2`, after `wasm-opt -O1`). They
compress well: with ALL their bodies cut out, the brotli size falls by 7.1 %, and by 5.1 %
for the sorts that are not in a dependency.

One helper sorts an index list through a `dyn Fn` and then moves the elements. A trial on 12
cold sites saved 7,469 bytes, 0.46 %, which is 91 % of what a cut of these bodies saves. The
ten largest groups can save 1.4 % at most. An estimate for ALL cold sites is 3.6 %, for about
100 edits, so the trial was dropped. To measure such an idea before any code: cut the
function bodies from the finished module and compress it again.

## The JSON form of `geo` costs little, except in a model with much evaluation (2026-12-29)

`PartNode::geo` is a `serde_json::Value`, and `realize_part_in` decodes it to a `Geo`. This
looks like a large cost. A count of instructions (callgrind, native, tree `13899520`) says
that it is not, for two of three models. "JSON" is the own cost of the functions of serde
and of `Value`; the memory that they allocate counts under "memory".

| Model | Command | JSON | Memory | Mesh kernel | Exact numbers |
|---|---|---|---|---|---|
| `hexapod` | `review` | 1 % | 34 % | 42 % | 0 % |
| `night_runner` | `review` | 1 % | 39 % | 35 % | 2 % |
| `speedway`, an early draft | `export glb` | 13 % | 39 % | 2 % | 19 % |

- **A decode that borrows the `Value` gave no gain that we could measure.**
  `Geo::deserialize(v)` in place of `from_value(v.clone())` gave the same bytes and the same
  time on the speedway of `9b19ff72`, so the change was dropped.
- **The clip bake is the larger cost there.** `anim::bake_clip_shared` takes 40 % of the
  instructions of that speedway export, because it evaluates the shapes again. A compile of
  the joints without the shapes removes that work and a part of the JSON cost with it.

## `wasm-opt -Oz` makes the first frame slower (2026-12-29)

`build-wasm.sh` ran `wasm-opt -Oz`. The module without `wasm-opt` is faster, and `-O1` is
as fast as that one and smaller than both.

Chromium (Playwright, headless, a 4-core container), a new browser and worker for each run,
random order, median of 7 runs. The first frame is `BuildSession` plus `realize_rest`, in
milliseconds. A second copy of the `-Oz` and the `-O1` build is the control: two copies
differ by at most 3.5 %. Tree `6dbadc68`, rustc 1.98.0, binaryen 134.

| Model | `-Oz` | `-O1` | no `wasm-opt` |
|---|---|---|---|
| `planetary_gearbox` | 1017 | 743 | 739 |
| `hexapod` | 1422 | 1171 | 1202 |
| `solar_concentrator` | 815 | 619 | 586 |
| `sensor_tower` | 2071 | 1831 | 1771 |
| `faceted_gem` | 76 | 49 | 47 |
| brotli, bytes | 1,577,873 | 1,538,766 | 1,606,106 |

- **One pass is the cause: `inlining-optimizing`.** `-Oz --skip-pass=inlining-optimizing`
  has the times of `-O1`, and its brotli size is 1.7 % below `-Oz` (binaryen 133, tree
  `9336a486`). `-O2` runs the pass too, and it is as slow as `-Oz`.
- **Only the cold run is slower.** A later edit on the same worker takes the same time in
  each build. The likely cause is that V8 needs longer to optimize the larger functions.
  This is NOT VERIFIED: nobody profiled the tiers of V8.
- **The output does not change.** The GLB and the review of the first frame and of the full
  build are equal byte for byte in both builds, on the 14 IDE examples.
- **Firefox and Safari are not measured.**
- **CI and the deployment did not run `wasm-opt` before this entry.** `ide-ci.yml` did not
  install binaryen, and `deploy-ide.yml` installed the Ubuntu 24.04 package, version 108,
  which the script refuses. So the deployed IDE had the module without `wasm-opt`: it had
  the fast first frame, and 67 KB more to download than `-O1`. The slow `-Oz` module was on
  local machines only. Both workflows now install binaryen 134, and with `CI=true` the
  script and the size check fail when they cannot run.
- **Without `coalesce-locals`, `wasm-opt -Oz` did not end in 60 seconds** on this module.

## The `opt-level` of the wasm profile (2026-10-24)

Three results of the wasm profile benchmark (live-edit plan §2.4) are not
what a reader expects.

- **The raw size does not predict the final size.** Before `wasm-opt`, the
  `release` module is 6.53 MB, the `opt-level = "s"` module is 6.27 MB and the
  `"z"` module is 6.53 MB. After `wasm-opt -Oz` they are 4.97, 3.78 and 3.12
  MB. The `"s"` and `"z"` code leaves more for binaryen to remove. Compare
  variants only after the whole `build-wasm.sh` pipeline, never at the cargo
  output.
- **Fat LTO at `opt-level` 3 saves 5 % of the brotli size and costs no
  measured speed.** The cost is build time (157 s against 92 s cold). The
  cargo output shrinks 17 % (6.53 to 5.45 MB), but `wasm-opt -Oz` removes
  most of what LTO removes, so the final gain is small.
- **`opt-level = "z"` slows the compute by about 75 %, and `"s"` by 10 to 20
  %.** The effect is larger than the size gain suggests. The likely cause is
  less inlining in the hot loops of the evaluator, the SDF mesher and the
  bake. This is a hypothesis: nobody profiled it.
- **The benchmark machine drifts.** The same bundle (variant A) took 29.8 s
  of `evaluate` plus `realize` in the first round and 40.9 s in the fourth,
  over about 80 minutes with nothing else running. Never compare two reports
  taken at different times. Interleave the variants and compare inside a
  round, as plan §2.4 does.
- **The timing tool takes its bundle from its own checkout.** To time a
  bundle that is not in `ide/dist`, build a root directory that holds a copy
  of `ide/` (with that bundle in `dist`), a symlink `aitna` to the corpus,
  and a symlink `ide/node_modules`. Run the copy of `pipeline-timings.mjs`
  from that root. The tool then serves that root's `dist` on its own
  `AITNA_TIMINGS_PORT`.

## Blender runs in a container that cannot download Blender (2026-12-27)

The cloud sandbox refuses `download.blender.org`, and it has no GPU. Blender
still runs there. The `bpy` wheel on PyPI is Blender as a Python module, and
`tools/blender/install.sh` puts a `blender` command over it.

- **The wheel bakes the committed goldens.** On `bpy` 5.2.2,
  `mesh_equiv.py --bake-check` baked 310 assets (8.6 minutes) and every
  committed mesh golden reproduced exactly. `test_geo.py` gives 212 passed and
  1 failed, the known radial seeds. `test_rig_parity.py` passes. The material
  and geo-review goldens are not checked there.
- **Keep the `bpy` version at the version of the goldens.** The wheel of each
  Blender version needs one Python version; 5.2.2 needs Python 3.13.
- **EEVEE and Workbench need a GL driver, and Cycles does not.** Without
  `libEGL.so.1` the process aborts (exit 134) at the first render. Mesa's
  software driver supplies it. Each run then prints `EGL_BAD_MATCH` lines; the
  image is correct.
- **EEVEE is slow on a CPU.** A Workbench render of `tower_crane` takes 14 s.
  One asset of `test_render_parity.py` takes about 80 to 110 s, with three
  assets at the same time on 4 cores.

## The IDE compiles a preview that a `where` rule refuses (2026-12-28)

No build stage evaluates a `where` rule. `compile.rs` skips the statement, and the
checker folds each rule at the param DEFAULTS only (`W-WHERE-REST`, a lint, so it
does not block). `check_module` takes no params. A preview value from a slider can
therefore break a rule, and the model still builds with no message.

To test a set of values, write them into a copy of the source with the
`rewrite_param_defaults` endpoint and check that copy. The variation sheet does this
for each cell (`ide/src/sheet/engine.js`, `judge`). The two calls take about 6 ms on
a small asset. A rule of an imported shape at the values that its instance receives
is not covered: the checker folds that shape at its own defaults.

## An idle callback with no timeout can keep the compiler from loading (2026-12-28)

The IDE loads the wasm bundle from `requestIdleCallback`. A machine that draws the
viewport in software has no idle period, so the callback never ran and the page
stayed at "loading compiler…". The browser suite saw it as `openExample` timeouts on
a loaded machine. The call now has a 1 s timeout.

## Blender splits a quad at the first corner of its loop (2026-12-28)

"The metrics are triangulation-invariant" is true for planar faces only. The two
diagonals of a non-planar quad bound a tetrahedron between them, and its volume is
the difference between the two results. A twisted `loft` in
`aitna/golden/quad_split.json` had a volume of 0.365 in Rust and 0.572 in Blender,
with the same vertices and the same triangle count.

- **The choice of Blender.** `mesh_tessellate.cc` splits on corners 0 and 2, and
  flips to 1 and 3 when `is_quad_flip_v3_first_third_fast` finds a fold. A test of
  20 000 random twisted quads agreed each time. It does not look at the lengths.
  `mesh_intersect.cc` (the EXACT boolean) has the same rule in double precision.
- **`reverse_faces` keeps the first corner.** The loop `0 1 2 3` becomes
  `0 3 2 1`, so the diagonal stays.
- **The walk of `bridge_loops` depends on the geometry.** Its loops run with their
  normals from the second ring to the first. A loft that goes DOWN thus starts its
  quads one corner away from the same loft that goes UP. When both rings have a cap
  face, the winding of the caps decides (`bmo_bridge.cc`, the "winding votes").
- **The order of a `disc` boundary is against its winding.** `create_circle` makes
  its edges so that `_boundary_loops` walks the indexes down; the loop of a `quad`
  or a `polygon` walks up. A `polygon` that the author wrote clockwise has a
  flipped face, but its loop still walks up. The Rust port followed the winding,
  so it swept each `disc` with the other diagonal.

## The EXACT boolean dissolves the diagonal of a cut non-planar quad (2026-12-28)

The solver cuts the correct two triangles. Then it joins the pieces that came from
one input face, and it can dissolve each edge that is not an edge of the input
mesh (`mesh_boolean.cc`, `init_face_merge_state`). The diagonal is such an edge. A
cut twisted quad comes back as one non-planar polygon of 7 or 11 corners, and the
tessellator then fills that polygon with some other surface. On the `loft_cut` part
of `aitna/golden/quad_split.json` the volume was wrong by 0.9 %. A quad that the
cut does not touch keeps its loop.

**The repair:** `realize.py::_split_twisted` splits each non-planar quad in the
reach of the other operand before the cut. The diagonal is then an input edge and
survives. `mast_platform` moved from 1.8e-5 to 1.1e-6 of the Rust volume. The
repair skips a quad that bends less than 0.001 rad, because `_clean_coincident`
fuses its halves after the cut.

## Cycles chooses the axis of a `BOX` image projection from the SHADING normal (2026-12-28)

A smooth-shaded part and its flat-shaded twin sample a `BOX` image differently. The
normal turns inside a face, so the seam between two projection axes leaves the face
edges. On a turned `sphere(0.5)` at 200 px, 1208 pixels changed. The GLB writer unwraps
by face, so the two realizers would disagree. `render.py::_project_by_face` repeats the
rule of Blender with the `True Normal` of the Geometry node, and 0 pixels change
(`test_geo.py::test_smooth_normals_do_not_move_a_box_texture`).

Two facts of Blender 5.2 that the repair needs:

- The axis is the largest component of the object-space normal, X on a tie. The
  projection turns one coordinate, `1 − y` on `−X`, `1 − x` on `+Y`, `1 − y` on `+Z`.
- A `custom_normal` attribute (`FLOAT_VECTOR`, `CORNER`) is a FREE normal: Blender
  stores it without compression. It wins over `use_smooth = False`. To get the flat
  picture back, remove the attribute.

## A sweep past its bend radius has walls that face both ways (2026-12-28)

The inner wall of a tight bend folds back. One wall quad then holds two triangles that
face nearly opposite sides. The GLB gives each triangle a normal on its own side. A
Blender polygon has one normal per corner, so it takes the side of the polygon. The two
realizers therefore differ in SIGN there, and only there. The surface has no correct
side at such a point. `_covered` refuses the worse case, a wall that crosses itself.

## Where an exact number costs time (2026-12-28)

Measured on a 740-line car whose body is about 60 `fn`s, one compile, callgrind
and CPU time.

- **A literal in a `fn` body is parsed at each call.** The car made 1.47 million
  parses of 286 texts.
- **`Ratio`'s `Ord` allocates.** It divides with remainder in a loop, so each
  `min` and `max` of two fractions cost several bigint divisions.
- **An exact `sqrt` ran up to 6,542 bigint divisions.** `squarefree_split` tries
  each prime below 2^16. A call with a large radicand costs more than a hundred
  additions, so 4,563 calls were 9 % of the instructions.
- **Compare the PARTS of two rationals in a test, not the values.** The wire
  writes the numerator and the denominator, and `new_raw` does not reduce them.

## A memo of `fn` calls: what an arguments-only key gets wrong (2026-12-28)

Each point has a program in the tests of `aitna-core/src/fn_memo.rs`, and the
arguments-only key gives a wrong result for each.

- **`Num`'s `==` compares the f64 alone.** `1/10` and the INEXACT `0.1` are equal,
  and `f(x) = 3 * x` gives `3/10` for one and an f64 for the other. `0.0` and
  `-0.0` are equal too, and `atan2` tells them apart.
- **Scope is dynamic in the Rust evaluator.** A free name of a shape-level `fn`
  reads a caller's local before the shape's `let`. A block-local `fn` also
  replaces the callee of a shape-level `fn` that the block calls.
- **A kept call must still note its reads.** Without the note, a `let` that took a
  kept result does not depend on the part it measures, and it stays at the old
  place after the seat bake.
- **The first read of a defaulted `param` notes nothing and the second read notes
  the name.** `lookup` finds the memo entry on the second read. A replay must do
  what the SECOND evaluation does.
- **The committed corpus repeats 23 pure calls in 430 shapes.** It shows that the
  memo changes no asset, and it does not test the memo. The random programs do.
- **`error` text can hold a `Debug` dump whose order is random.**
  `sem_cases/frameset_part_ring.aitna` prints a `HashMap` of a field's reduction
  table, so two runs of ONE binary differ. Compare such a pair as a multiset.

## The corpus spells `axis(…)` in ONE way, so no gate saw a NAMED line fail (2026-12-28)

`let ln: Path = segment(a, b)` then `hinge p to:(axis(ln))` checked clean in both
kernels. Rust compiled the joint about +Z through the origin, with no diagnostic.
`compile::eval_anchor_both` matched a LITERAL `segment(…)` argument only, and
`eval_direct_joints` drops a target error. Python read the segment.

Both kernels also shared a fault: `axis(<solid>)`, `axis(<curve>)` and
`axis(<number>)` gave a default or a meaningless direction. A differential gate
cannot see a fault that both sides have.

**Why the harness was green:** each `axis(…)` in the corpus holds an inline
`segment(…)`. A differential gate covers the spellings of its inputs, not the
language.

**The gate that covers it:** `rust/aitna-core/tests/axis_named_line.rs` moves each
line of the corpus into a `let` and requires the same joints and anchors. To give
an expression a name does not change its value. This law needs no second kernel, so
it also finds a fault that both kernels have.

**The rule now:** `axis(…)` takes a straight line or a direction. The checker gives
`E-SORT` for a solid, a surface, a number or a known curve. A value that only
evaluation can see gives a skip row that names the joint.

## A depth measured on a mesh moves when the solid does not (2026-12-28)

`overlap_depth` takes the maximum over vertices and chord midpoints. Its value is
exact and order-free for ONE pose, and it is a lower bound of the depth of the two
solids. Compare it between two poses and the bound itself moves:

- **A turning wheel.** `mining_crawler`'s wheel turns on its own axle inside the
  bogie beam. The overlap of the solids is constant, and the measure goes from
  0.020 to 0.047, because the chords of the wheel's caps turn.
- **A tilting fork.** `solar_concentrator`'s forks are 0.040 deep in the
  reflectors in every pose. The measure reads 0.023 at rest.

A dense sampling of the intersection volume, on Blender's own meshes, found both.
The two kernels agreed with each other, because they share the measure. **When two
kernels share a definition, their agreement does not test the definition.**

## The parity walk calls a point in the air inside when the ray clips a corner (2026-12-28)

`review.rs::inside` and `realize.py::bvh_parity_inside` step `1e-4` past each
crossing, so that a doubled face counts once. A ray that enters and leaves a corner
within `1e-4` then counts one crossing where the solid has two, and the point reads
as inside. Measured on `turbine_intake`: a point of the lip read 0.101 deep in the
rotor, and the lip is 0.09 thick. `W-OVERLAP` asks few points and meets such a ray
rarely. `W-CLASH` asks thousands, so it confirms its witness with the winding
number (`review/clash.rs::winds`). `W-OVERLAP` still has the walk alone (TECH_DEBT).

## A channel that runs `c` cycles in the shared loop is sampled at `n / gcd(n, c)` phases (2026-12-28)

`harbor_crane` runs `spreader_extend` 12 times in its loop. 12 samples of `W-CLASH`
read it at ONE phase, so the spreader held still in the sweep. 7 corpus assets had a
channel that 12 samples read at fewer than 6 phases. This is the mechanism of the
note on `W-ANIM-DEAD` in `anim.rs`. `fair_count` (`rigmath`, both kernels) takes the
next count that shares no factor with any cycle count.

## Two costs that made the exact measure slow, and neither moved a verdict (2026-12-28)

A flush contact puts most candidates ON the other surface. `expansion_add`
allocated a vector for each of the 48 terms of an exact `orient3d`, and the
nearest-point query measured each candidate to the end, although a candidate at a
depth under the best one cannot count. An in-place expansion and a query with a
limit (`Bvh::depth_beyond`) took the `mechanism` sweep of the corpus from 18.8 s to
10.3 s.
`f64::mul_add` is a software routine in wasm and on baseline x86-64, so
`two_product` uses Dekker's splitting inside the safe exponent range.

## Byte-exact IR parity needs Python 3.12 or later (2026-12-28)

`math.hypot` and `math.dist` of CPython 3.10 and 3.11 differ from 3.12 in the last bit
for some inputs. The Rust twin `vecnorm` ports the later algorithm. A chart position, a
polyline length and each frame that reads one carry the difference. The effect is not
always small: issue #2 reports a large one in `orbital_ring`, which is exact on 3.12.

Measured on one Rust binary, over the whole corpus with `grammar_freeze.ir_equiv`:

| Python | exact | mismatched |
|---|---|---|
| 3.10 | 415 | 18 |
| 3.11 | 415 | 18 |
| 3.12, 3.13 | 433 | 0 |

This is the cause of the standing mismatches in the native CLI job (issue #2): the job
ran the Python 3.10 of Ubuntu 22.04. The job now installs 3.12. A new corpus asset with
a mark on a curve failed that job before, although both kernels agreed.

## A site that reads syntax needs the SCOPE of the expression, not only the expression (2026-12-28)

AF-40 to AF-55 were one defect: a kernel read the syntax of an argument and did not
follow a name. To follow the name is half of the fix. The expression behind it was
written in another scope, and its own names must resolve there:

```
param d: angle in 0..1 = 0.3
let v = leg(t: d)
part p = map(count: 2) of { d: index -> v |> move((d, 0, 0)) }
```

`v` reads the param `d`. Python evaluated the definition of `v` on the first read,
with the locals of the reader still open, so `leg` got the copy index. Rust did the
same for each lazy `let`. Neither checker refuses the shadow, and no corpus asset has
one, so the two kernels agreed on a wrong result.

So `Env::follow` (`eval.rs`) and `Scope.follow` (`evaluator.py`) return the expression
AND its scope, and a site evaluates each piece in that scope (`eval_in`, `Scope.eval`).
`resolve_def` / `_resolve_def` evaluate a definition with no local frame.

A Rust block-local `let` keeps a clone of its expression for this walk
(`fn_memo.rs::Locals::bind_let`). It keeps a call or a name alone, because a block
runs for each copy. A parameter has a value and no expression, so a site that needs
syntax refuses it.

**The gate that covers it:** the `HOLDS` pairs of `aitna/test_naming_law.py`, in both
kernels.

## A turn breaks the coincident faces of a boolean (2026-12-28)

Two operands often share a plane: the bases of an outer and an inner cone, the caps of
a tube. In the frame the author wrote, that plane is axis-aligned, and the float32
operands of the kernel agree on it exactly. After a rotation each vertex rounds on its
own. The two planes then differ by about 1e-9, and the exact kernel cuts every pair of
their triangles.

Measured on `cone ∖ cone` with a shared base (AF-57), at seven angles: 958 to 1328
triangles for 380, 423 to 1174 crossing pairs, and a genus from -13 to 16. The
volume stays right to 9 digits, the status is `NoError`, and the surface is closed, so
no other check sees it. The next boolean refuses the mesh as an operand.

The corpus held one case, under a wrong name. `octopod_strider` turns four of its eight
equal legs, and their volume was 1.6e-3 from the Blender golden, against 7.3e-5 for the
legs with no turn. Four pins of `mesh_equiv.py` gave the bevel as the cause. In the authored
frame all eight legs agree, and the pins are gone.

A larger tolerance is not the fix. `manifold-rust` 0.9.2 imports an f32 mesh with the
f64 epsilon (`from_mesh_gl` passes `use_single = false`). With the float32 tolerance set by hand, the crossings and the genus stay the same.

The fix is the frame: `realize.rs::authored_frame` runs the boolean without the turn and
poses the result. The uniform scale stays inside, so that the pose is a rigid motion.

## One compile for all the keys of a coupled channel: where a param hides (2026-12-28)

A bake reads the joint rests at each key of a coupled channel. When the param
reaches the shape only through the DOF expressions of its joints, one compile
serves all the keys (`compile::joint_rests`). The param can also go into an
instance as an argument (`leg(phase: drive)`). The question then moves to the param
`phase` of `leg`, at any depth. `dof_reach::dof_only` answers for one shape from the
syntax, and `compile::argument_lanes` asks it again where the harvest reaches the
instance. `JointNode::lanes` carries the rest at each further value through every
pose. `aitna-core/tests/joint_rests.rs` holds a program for each point below, and it
compares the rests with one compile per value over the corpus.

- **`sem::ref_closure` is not a dependency test for a VALUE.** It follows `let`,
  `part`, `anchor` and `surface`. It does not follow the default of another
  `param` (`param r = p * 2`) or the body of a shape-level `fn`. In both cases a
  test with `ref_closure` accepts the shape and the rest is wrong.
- **A file-level `let` can read a shape's `param`.** `Env::add_file_lets` puts the
  binding in the shape's own table, and the name resolves there.
- **`sem::expr_children` skips the head of a call** and the statements of a block
  that bind no value. The walk in `dof_reach.rs` names every node kind instead.
- **A joint rest can depend on geometry.** A `slide` with a `ratio` DOF multiplies
  by the length of its segment, and a `travel` with a distance divides by the
  length of its path. The mount of a joint therefore counts as a read.
- **A DOF that fails freezes at 0, and the compile succeeds.** A sample must keep
  the 0 for that value and must evaluate the next value again.
- **A refusal costs nothing.** The compile that finds it is the compile of the
  first value. So the static read can accept a form in general, and the harvest can
  refuse a case (`LaneAsk::refused`).
- **The default of a sub-shape's param evaluates in the scope of the PARENT**
  (`harvest_copy`). `param x = p` in the sub-shape reads the `p` of the shape that
  holds the instance. Such an argument refuses the lanes.
- **A block `let` of a stamp is a VALUE in a local frame**, and no memo holds it. A
  lane evaluates it again in its own frame and puts the old value back.
- **A later value must not read a name first.** A name that only a later lane reads
  goes into the memo in an early phase. The seat pass then moves a part, and the
  memo keeps the old frame. `Env::kept_entries` refuses the lanes in that case.
- **A slide in a scaled instance has two laws for its rest:** the f64 product, or
  the lowering of the exact product where the value has one. A lane carries both
  numbers (`RestLane`).
- **A `finish` cannot move a joint, and it can still fail.** The finish pass runs
  after the joint layer, so a clock that also feeds a material (`emission_strength: 3 +
  glow(drive)`) shares the compile. A compile at a value that the material refuses
  gives an error, so `compile::materials_hold` evaluates each such material at each
  lane, and a failure refuses the lanes.
- **Each clock of the corpus shares one compile** (2026-12-28), and the test pins
  that. The `joint_rests` field of the stage record counts the values that shared a
  compile (`shared`) and the compiles (`alone`).

## A new IR major must not switch off the exact wire (2026-12-28)

`AssetIR::try_to_wire` ran `wire6::emit` when `aitna_ir == 6`. The bump to 7 stopped it,
and the Rust wire then held the in-memory `$x` side records and no matrix chain. The
wire tests of Python were green, because the Python writer has no such test. The byte
comparison of the two kernels showed it at once. The test is now `>= 6`. At the next
major, search for a comparison with the present one before you change the constant.

## A non-planar quad has its own normal, and `thicken` reads it (2026-12-28)

The port solidifies a triangle mesh. For a planar face the corner-angle-weighted vertex
normal is the same on the polygon and on its triangles. For a non-planar quad it is not:
Blender takes ONE face normal, the cross product of the diagonals, and four corner
angles of the quad. A `thicken(0.02)` of a sheet through four ribs stood 1.9e-4 off at a
corner, which is ten times the tolerance of the mesh gate. `Mesh::quads` now records the
quads that `smooth_face` makes, and `solidify::for_each_corner` reads them. It helps the
warped quads of a `sweep` ribbon and of a two-section `loft` as well.

## The evaluator does not know the sort that the checker gave (2026-12-28)

`hull` is a flat region or a solid by the TEXT of its operand, and the build must refuse a
flat set that has the sort `Solid`. The evaluator has values and no types, and it can run
without the checker. A value cannot answer the question: two discs at the height 0 have the
same values when the author wrote `0` and when a param is 0. So the parser marks the operand
(`level.py`, `level.rs`), and both read the mark. In Rust the mark is `Expr::in_plane`, a
`Cell` that the AST JSON leaves out. Code that builds an `Expr` or an `A.Call` from parts
must keep the operand node itself, and not a copy of its fields.

## A hull of kernel output has faces that are almost coplanar (2026-12-28)

The boolean kernels round to float32, so the corners of one face of a turned
`cube ∖ cyl` lie 6e-8 off one plane. The exact hull of these points has slivers on every
face. `hull::facets` joins the triangles that lie within 2e-7 of the size from one plane,
starts each facet at its largest triangle, and drops a vertex on a straight edge. The first
face has the best plane: a sliver as the start gives a plane that is wrong by far more than
its points are.

## Blender's convex hull drops a corner that hardly stands out (2026-12-28)

`bmesh.ops.convex_hull` leaves out a point that is only a little outside a face. In 48
random hulls of 2 to 4 curved shapes, 46 volumes agreed with the Rust kernel to 1e-5, and two
were too small by 1.1e-5 and 5.6e-5. The Rust hull holds every point of its operands
(`tests/hull_op.rs`). The mesh gate allows 1e-4, so both pass. If a hull part fails the gate
on its volume, compare the vertex counts before you look for a defect in `hull.rs`.

## A ray that restarts after each hit misses the second face of a thin wall (2026-12-28)

`inside` casts a ray and restarts it `1e-4` after each hit, in both kernels. A ray through
a wall thinner than that counts one hit of two, so a point in the AIR behind the wall reads
as inside. A ray that clips the corner of a thin tube does the same at any wall thickness.
`W-CLASH`, `W-OVERLAP` and `I-HIDDEN` therefore confirm a witness with the winding number
before they report. A new rule that asks "is this point inside" must do so too.

## A golden can be old and green, and one bake cannot prove that it is old (2026-12-28)

**A tolerance hides an old golden.** A realizer change moved 43 mesh and material goldens on
`main`, and nobody baked again. `--bake-check` graded them with the gate tolerance and said
"reproduces exactly". It now says "within tolerance", and it names each golden that is not equal
to the fresh bake, with the largest move.

**Blender is not deterministic on more assets than `fuel_depot`.** Two full bakes of one commit
on one machine gave different values for `sensor_tower` (area, 9e-5 relative), `water_tower_kit`
(1e-6), and `hangar_lamp`, `indicator_console` and `smoothmin_probe` (1e-8). `fuel_depot` also
changed the genus of `tank_left`. So bake twice before you commit a moved golden. When the two
bakes differ from each other as much as from the golden, the golden is not old: keep it.

**No state leaks from one asset to the next.** Each tested asset gives its moved value as the
first asset of a fresh process, and again after other assets. Rust agrees with the new areas:
34.2272 and not 46.9472 for `tower_crane::base_static`. Blender gives two values for one overlap
depth of `raw_stamp_probe` at the `animation` tier, in the ninth decimal. The review goldens
therefore hold a depth at six digits.

**A bake after each wave of changes to the Blender backend finds old goldens.** On 2026-12-29 two
bakes agreed on 116 mesh and material goldens that differed from the committed ones, by 1e-9 to
1e-2. The code of the day before gave the committed values on the same machine, so the changes in
`aitna/bpy/` moved them. No gate was red, because each move is inside the tolerance.

## Iris blades with edges of one radius cannot meet (2026-12-28)

All blades of an iris turn by one angle θ, each about its own pin. Blade k + 1 seen from
blade k does not turn then. Each of its points moves along a circle of radius
`D = 2 · Rp · sin(π / N)`, the distance between two pins (`Rp` is the radius of the pin
circle, `N` the count). `iris_hatch.aitna` uses this law three times:

- **An edge that is an arc of radius `D` through the centre never closes its gap.** The
  tip of the next blade runs along that arc. Measured on the meshes at nine apertures and
  four sizes: the distance between two blades stays at the `clearance` within 0.02 mm. The
  arc is necessary for the angle θ_open only. Beyond it the edge goes straight, or the
  blades of a large `N` curl away from their pins and the arms cross.
- **A cover for the gap must reach under the NEXT blade against the opening sense.** The
  mirror image of that lip runs into its neighbour as soon as the iris moves.
- **Flat blades that overlap in a cycle cannot cover the centre.** At the point where all
  the tips meet, each blade would lie above the next. One blade must carry a cap.

## A wasm instance has a 1 MB stack, and a deep walk that passes natively ends it (2026-12-28)

`wasm-ld` gives a module 1 MB of stack. A native main thread has 8 MB. A program at the
depth limits of GRAMMAR_SPEC §1.7 passed each pass in the native CLI, and in the wasm
module `ir_wire` failed with "memory access out of bounds". After that trap every later
call on the instance failed too, so the IDE lost its kernel. The limits alone do not
protect the IDE: they are safe only for a known stack.

`rust/.cargo/config.toml` now links the wasm module with an 8 MB stack, and
`ide/test/browser/limits.test.mjs` runs a program at the limits through each endpoint. The
engine has a stack of its own as well: only V8 was measured. After a change to a recursive
pass, run that test on a module you just built.

Python needs about 6 frames per level, so `parser_postfreeze.parse` raises the recursion
limit of the process to 10000 for the passes that follow it.

## The glTF exporter of Blender multiplies by `fps_base` (2026-12-28)

Blender plays a scene at `fps / fps_base` frames per second. Its glTF exporter reads the time
of a key as `frame / (fps * fps_base)` (`io_scene_gltf2`, Blender 5.2). The two agree only at
`fps_base = 1`. `export.py` set the base for Blender's own law, so a clip whose rate is not a
whole number had the wrong length: 30 keys over 8 s became 7.03 s. `_set_rate` sets it for the
exporter, because that scene is only exported.

## A cutter whose mesh lines run along those of the skin leaves an open edge in Blender (2026-12-28)

The lamp pocket of `night_runner` cuts a thick smooth loft with another thick loft that
samples the SAME surface function. Both meshes stepped in multiples of 0.01 of one
station, so the edges of the cutter ran on the edges of the skin, or crossed them at a
very small angle. Rust gave a closed solid. The EXACT boolean of Blender gave vertices so
close together that the weld of `mesh_metrics` merged them, and `mesh_equiv` reported
`closed ref=False cand=True`. Volume, box and probes agreed.

The cure is in the asset: move the cutter off the lattice. The pocket is 0.0073 of a
station longer than the lens at each end, and its long edges lie between two mesh lines
of the skin. Do not read such a report as a defect of the Rust kernel.

## The first frame of the IDE does not wait for the motion (2026-12-28)

`recompileTimed` (`ide/src/main.js`) draws the model at its rest pose and then asks for
the table that poses the coupled joints (`tracks`). Four things follow.

- **"No table" has two meanings.** `isGeometryChannel` reads a channel with no table as
  one that rebuilds the mesh. While the table is on its way, that starts a rebuild at
  8 Hz, and each rebuild cancels the build that makes the table. `awaitsMotion` tells
  the two apart.
- **A clock that starts at phase 0 jumps.** The rest pose is the pose at the DEFAULT of
  the param, and phase 0 is the start of its domain. `solar_concentrator` rests at -0.82
  of -1.05 to 1.05. A new channel starts at `phaseOfValue(rest)`.
- **An edit that keeps the rig keeps the old table** until the new one arrives, so a
  slider drag does not stop the motion. For that time the pose is the pose of the old
  params. `rigShape` names what the two assets must share.
- **A build that stops also stops the motion of the build before it**, because the worker
  drops the older generation. `recompile` clears the badge in its `finally`.

## Three ways that a comparison of the kernels stays green over a defect (2026-12-29)

Each of these hid a real defect until `grammar_freeze/generative*.py` looked for it.

- **Both kernels have it.** `place` of a moved ring moved it twice in both (AF-61). A law
  finds it: `C(X |> M) = M · C(X)`, with `M` computed outside the language. A pipe on the
  right side can have the same defect, and then the two sides agree.
- **The value falls through.** Rust's `apply_mat` returned a sort that it did not know
  (`other => other`), so a moved Frame stayed where it was (AF-220). Python's `_ev_At` ended
  in `return base`, so a part of a path was the whole path (AF-225). A last arm that
  returns its input is a silent no-op: make it an error.
- **The coverage list is written by hand.** It said 76 of 76, and 45 words of the
  vocabulary had no program. Two of them (`superfrustum`, `∅`) had no realizer in either
  kernel, and one (`square`) had none in Rust.

**A pinned count hides one repair and one new defect that cancel.** The generative baseline
pins SEEDS. A program can hold two defects and show the first one only, so the repair of
the first MOVES the seed to another key; that is not a new failure.

## `match parg(…) { Ok(v) => …, Err(_) => default }` hides an error in the argument (2026-12-28)

`Env::parg` in `eval.rs` returns `Err` for an argument that is missing AND for one that does not
evaluate. So the optional tip of `cone(0.5, 1, 1 / 0)` became 0, and the height of `quad(1, 1 / 0)`
became its width, without a word. `Env::opt_arg` tells the two apart. Use it for every optional
operand.

## A word that a checker accepts and no kernel reads looks correct in every test (2026-12-28)

`bevel(…, corner: mitre)` was in the spec, the cheatsheet, the checker and two assets, and nothing
read it. The two kernels agreed, the goldens agreed, and the review was clean, because all of them
compare one build with another build of the SAME source. Only a pair of sources that differ in
one argument can show it. `gen_signatures.py` makes that pair for each listed name.

## Two worktrees that share one cargo target directory can give the wrong binary (2026-12-28)

A build of worktree B with the `CARGO_TARGET_DIR` of worktree A finished at once and gave
the wasm of A. Cargo compares the dates of the sources with the date of the last build,
and the sources of B were older than the build of A. `clippy` passed for the same reason:
it did not read B. The sign was a byte-equal bundle size. Give each worktree a target
directory of its own.

## `SOLIDIFY` leans when the mesh is far from the origin (2026-12-28)

The modifier moves each vertex along a direction that it computes itself, not along
`vertex.normal`. The error of that direction grows with the distance from the origin over the
size of a face. A flat ring of 0.0049 to 0.0054 with the thickness 1, in a bare Blender 5.2:

| z of the ring | error of a radius, of the wall |
|---|---|
| 0 | 4e-7 |
| 0.03 | 0.5 % |
| 0.3 | 9 % |
| 3 | 23 % |

`_solidify_mod` keeps the topology of the modifier and places the new skin itself: `p + n·t`
for a flat profile, else the displacement that the vertex gets around the origin. Two traps:

- **The thickness must be float32, as the coordinates are.** A slab from -0.08 with the
  height 0.08 ended at 1.8e-9 with an f64 thickness. A pocket that ends at 0 was then a
  closed void in it, not an opening (`vent_tile`).
- **`_planar_boolean` needs nothing.** It cuts its slab at the middle plane, where the errors
  of the two sides cancel. Measured at z = 3: 4e-7 of the wall.

## A kept result hides which branch an evaluation took (2026-12-28)

`branch.rs` finds a jump of a DOF from the branch that each `mod` or `floor` took. A memo
that answers a call makes no notes, so the same expression at two keys had two different
records. `Env::memo_key` therefore gives no key while `branch::recording()` is true. A new
cache on the path of a DOF expression must do the same.

The first value of `joint_rests_begin` goes through the whole compile, with the notes of the
geometry in it. `PhaseMemo::step` passes that value a second time, so that its record comes
from a lane like the others.

## One fixed pair of clip planes cannot serve a screw and a racetrack (2026-12-29)

The IDE camera had `near` 0.01 and `far` 100, and it stands 1.6 diagonals from a new model.
So the full model was behind the far plane when its diagonal was more than about 65 m. The
IDE said "model ready" and drew an empty view, with no error. The staged preview scaled
`far` but not `near`, and the depth buffer then drew jagged edges at 1.3 km. The planes now
follow the camera on each frame (`followClipPlanes` in `ide/src/main.js`).

## A length in a node belongs to the frame of that node (2026-12-28)

Both realizers push the matrix `M` of a transform down to the leaves. The arm of `extrude`,
`thicken`, `shell`, `offset`, `bevel`, `round`, `smoothmin`, `weld(fillet:)` or `fracture` then
applies its length to vertices that `M` already moved. That is right only when `M` keeps every
length. Under a scale, `disc(1) |> extrude(1) |> scale(2)` gave a solid 4 wide and 1 high, while its
ports, its charts and its box in the value layer were 2 high.

No differential gate saw it, because both kernels had the defect. A METAMORPHIC test sees it: the
volume of `x |> scale(s)` is `|det S|` times the volume of `x`. Such a law needs no reference.

The fix is at the top of `realize_dispatch`: under a scale, a node that holds a length is built in
its own frame, and `M` moves the result. A new node that holds a length must go into `holds_length`
(Rust) and `_holds_length` (Blender). `compose_same_slab_group` has the same test, because it makes
its extrusion outside the dispatcher.

Do not test for `MᵀM = I`. A frame of a swept tube has unit axes that lean by up to `π/48` (AF-252).
Such a frame is no scale, and four corpus assets have one.

## Blender clamps a bevel by the inner edges of a flat face (2026-12-28)

`plan |> extrude(0.16) |> bevel(0.004)` had almost no bevel in the reference when `plan` was a 2-D
boolean (AF-133). The width was 2e-4 for each width that the source asked for, from 0.001 to 0.008.
Rust cut the correct one.

A 2-D boolean returns its region as triangles, so the caps of the solid are triangles too. Blender's
`use_clamp_overlap` limits ALL the bevels of an object by the edges near each vertex, and it reads the
inner edges of the thin triangles. An outline of two crossing circles gives very thin ones.

To join the triangles before the bevel is not enough. A face with a hole cannot be one polygon, so one
inner edge stays, and `disc ∖ disc` then came out worse than before.

The reference now has the rule of the port. `realize.py::_bevel_limit` finds the width at which an
edge of an OUTLINE vanishes, and Blender's clamp is off. The two kernels agree above the limit too:
`bevel(0.008)` of that part has the volume 0.126139 in both.

The clamp of Blender was also behind differences that `mesh_equiv` had pinned as "vertex patch" and
"boolean seam": the volume of `iris_hatch`, `nautilus_ornament` and `wall_hook` was 5 to 90 times
nearer to Rust after the change. It hid a defect of the port too. A solid boolean can put two points
1e-9 apart, and the clamp of `bevel.rs` then took the bevel of the whole solid away. All eight legs of
`octopod_strider` had no bevel, and Blender's leg had almost none, so they agreed.
`bevel.rs::drop_noise_edges` joins such points before the bevel. It is the 3-D twin of
`csg::drop_noise_vertices` (see "A noise edge in a 2-D boolean clamps the bevel of the whole part").

## SPARSE_SIGNS_NEED_A_MARGIN: a block of samples may be skipped only one cell further out than its corners

`sdf.rs::extract_at` and `aitna/bpy/soft.py::extract` skip a block of lattice points if `|f|` at its centre is
greater than the half diagonal of the block, because `|∇f| ≤ 1`. That proves the sign of each point, but it is not
enough. A skipped point holds `±∞`, and the cut of an edge is a division by the difference of its two values. So the
bound is the half diagonal PLUS one step: then no neighbour of a skipped point has the other sign.

The bound holds only while each operator keeps `|∇f| ≤ 1`. A blend does, because its gradient is a mean. A height
that is subtracted from a distance (the plan of the posed form, §3) does not, and it must bring its own bound.

## ONE_VERTEX_PER_SHEET: a surface from a lattice is not a legal boolean operand by itself

The first form of `sdf.rs::extract_at` put one vertex in each cell, as `fast-surface-nets` does. Where two sheets of a
thin form pass through one cell, they shared the vertex, and an edge got four triangles. The export of the blend was
fine, and a later cut of it failed: "a directed edge is used twice". An eval round found it (a hand with thin fingers,
`smoothmin(…) ∩ halfspace(…)`). Four steps make the surface legal, and `a_surface_is_a_legal_operand` holds them:

1. Each sheet in a cell has its own vertex (`cell_sheets`). On a face with four cuts, the sign at the CENTRE of the
   face decides the pairs. Both cells at the face read the same fact.
2. Two cells can still meet in two places of one face. Each place gets a vertex of its own.
3. Find the cut of a lattice edge by a ROOT SEARCH, and not on a straight line between its two values. Beside a sharp
   edge the straight line gives a point next to the solid. Its nearest point is then the edge itself, with a normal
   between the two faces. That normal is no tangent plane. It made chips on each rim, and ripples on a fillet.
4. The vertex that keeps a sharp edge can fold a triangle. A quad first takes the diagonal that keeps to the surface.
   A triangle that still turns 18° from EACH normal of its three cells sends its vertices back to the means of their
   cuts. Do not test against the normal of one cut: at a sharp edge that normal can be the one of the other face.

With these steps none of 400 random blends of parts as thin as half a cell crosses itself. With a limit of 60° in step 4, 39 of them do.

## A root search ends on the surface, and the sign there is rounding (2026-12-29)

A change of 1e-9 in one size of `coral_heatsink` moved its top by 1e-4, and the two kernels differed by as much.
Two defects had this one symptom, and each hid the other:

- **The normal turned around.** The gradient of a triangle mesh is `±(p − q)/|p − q|`, with `q` the nearest point and
  the sign from the inside test. The root search gives a `p` with `|p − q|` near 1e-13, where the inside test is only
  rounding. The face normal then replaced the quotient only below 1e-14. Some cuts had a normal that points INTO the
  solid, and step 4 above flattened the tip around them. The limit is now `sdf.rs::ON`, 1e-9 of the size, for a mesh
  and for a cone. The root search stops nearer than that.
- **The lattice was as symmetric as the form.** Lattice points at whole multiples of the step lie in the planes
  `x = ±y` of a form around `z`, and on flat faces at round numbers. In such a plane two equal pieces are equally
  near, and rounding chooses the normal. `sdf.rs::SHIFT` moves the lattice by about 0.01 of a step. Keep it small: a
  shift of 0.1 to 0.4 of a step also breaks the ties, but it cut 0.8 of a step off the 56° rim of a cone, and it
  made a fillet 1 % too full. A round form on a round lattice gets those two right only because they are aligned.

With both, `coral` moves by 1e-7 at the top for a change of 1e-7. A mesh that is measured from another extracted mesh (a
`weld(…, fillet:)`, an operand of a blend) amplifies each such choice, so look at its FIRST stage.

## The stack of the evaluator (2026-12-29)

`Env::eval` recurses through each `let`, `fn` and expression, and a stack overflow ends the
process. Two things stop it (AF-118):

- `eval::nested` counts the definitions, as the reference does (`vocab.MAX_NESTED`, 256). The
  deepest corpus program (`iris_hatch`) has 40 open calls of `eval` in all.
- `eval::stack_level` refuses when the stack is near its end. The count alone is not enough: one
  definition can hold 64 brackets, and one call of `eval` takes up to 13 KB in a release build.
  A new walk that goes through the bodies of the `fn`s must call it too. The facts of the `fn`
  memo did not, and a chain of 5000 `fn`s ended the browser there.

**A wasm module has TWO stacks.** The module owns one (`-zstack-size`, 16 MiB), and its addresses
show how much is left. The engine owns the other, about 1 MB in a worker, and nothing shows it.
A chain of small calls ends the second one first, so `stack_level` also counts the open calls in
wasm: 600 at most. Measure this limit in a real browser. Node held 1000 calls, and Chromium
stopped at 750. A `RangeError` there leaves the module in a state that no later call can trust,
so the IDE then starts a new worker (`core-worker.js`, `dead`).

The CLI runs its command on a thread with 256 MiB, because a main thread has 8.

## A pattern in a shader has no mipmap (2026-12-29)

A baked raster has mipmaps, so a pattern that is finer than a pixel shows its mean. A shader takes
one sample for each pixel, and a fine pattern then sparkles when the camera moves. `patterns.glsl`
gives each kernel the width of the pixel in cells, and the kernel drops what the pixel cannot hold.
Four points are easy to miss:

- `smoothstep(t, lo, hi)` and `clamp` are not linear, so the value at the mean of `t` is not the mean
  of the values. A mask with 30 % rust becomes 0 % from far. `patterns.rs` gives each such node its own mean.
- The mean of each mask is not enough. The livery of `night_runner` cuts one field at two values, and
  a cyan lies between them on almost no area. A blur of each mask gives both one half at the edge of a
  dot, so each dot got a cyan rim that the design does not have. The kernel gate was green, because it
  tests a point and not a pixel. The shader now takes the mean of the whole tree over eight taps, and
  "a pixel shows the mean of the pattern inside it" tests that.
- A normal is not linear either. The shader takes the mean of four normals in the pixel. With one
  normal, the ridges of `pattern_coupons` were black with white points.
- The GLB viewport is not the truth here. A render at 4× the pixels shows that the bright bands on
  those ridges are an alias of the mipmaps. Compare both viewports with such a render, not with each other.

## A comparison of two viewports can compare the panels (2026-12-29)

The first run of `viewport-compare.mjs` gave a mean difference of 0.09 of 255 for each asset. The
camera of an imported design was still far away, and the panels of the IDE lay over the canvas, so
the model filled a few pixels. The tool now fits the camera, hides the panels and counts the pixels that the
model covers. The browser test asks for a minimum of those pixels, and for a large difference with an empty view.

Three more faults of that tool gave numbers that proved nothing, and it now holds each of them:

- The near camera moved towards the centre of the model. It ended INSIDE `hazard_bollard` and beside
  `maintenance_gantry`: both pictures were the background, so their difference was 0. It now stands before
  the point of the surface that is nearest to the centre of the far picture.
- A picture came 600 ms after the camera moved. A slow frame, or a pose that a frame had not applied, gave
  another view. The pose, the camera, the render and the reading of the pixels are now one task, and the second viewport takes
  the camera of the first.
- The pixels of the model were those that differ from an empty view, so a light or a dark material
  changed them. They now come from a flat white render of the model alone.

A view with fewer than 1000 pixels of the model is an error, and `silhouette` counts the pixels that only one
viewport covers.

## A point inside a straight edge has a corner of rounding noise, and a mitre divides by it (2026-12-29)

A plane that cuts a curved solid crosses facets, and it leaves a point in the middle of a straight edge of a
facet. The two directions at that point are opposite, up to the rounding of the kernel.
`bevel.rs::corner_points` moves a corner by `(â + b̂)·w / s`: both the sum and the sine `s` are then
rounding, and their ratio has any size and any direction. `bevel(sphere(1) ∩ box((-0.2, -2, 0.3), (0.2, 0,
0.9)), radius: 0.01)` got a spike of 34 mm, and a lofted block one of 0.6 m. No review code saw it. A corner
whose sine is below `STRAIGHT` (1e-3) takes the straight inset. `bevel_cuts.rs` holds the law: a cut at the
edges of a convex solid stays inside the solid.

## A wave bump that is finer than the camera sees makes a highlight that stretches (2026-12-29)

A brushed metal stretches its highlight across the grain. The usual way to draw this is an
anisotropic lobe, which core glTF does not have. `normal: texture(pattern: wave, pitch: 0.0006,
range: (0, 0.02))` gives the same look: the bump tilts the normals along X only, by a slope of about
0.2, so one pixel holds a fan of normals across the grain. In Cycles the highlight of a plate changes
from a round spot to a band. It is seen in a path tracer only. A renderer that reads a mip level of
the normal map gets the mean normal and loses the fan at a distance.

Two facts about the raster go with it:

- A raster with square texels cannot hold a grain. A plate of 0.4 m with lines of 0.2 mm asks for
  12 texels per line, and 4096² holds 3 % of that. The grain varies along X only, so fine texels on X
  and coarse ones across hold it in 4096 × 1024 (`atlas::layout_texel`).
- Waves whose pitches are in a simple ratio repeat on a part. A growth of 1.37 from one pitch to the
  next does not.
- One raster covers every part that uses a material. The steel parts of `planetary_gearbox` ask for
  0.2 mm with `--texel-size`, and they hold 0.76 mm at 4096 px. The export prints a warning. A raster
  for each part would hold more, and it is not built.

## The depth at rest does not find a vehicle that leans the wrong way, and the angle that fits does (2026-12-29)

The pace car of the speedway had the wrong sign on its lean joint, and no rule fired (AF-240).
`W-CLASH` subtracts the depth at rest, and `W-OVERLAP` asks unrelated parts only. The first idea was
a rule for the depth at rest of a jointed part against a part that is not in its joint chain.

**Measured at the `animation` tier over 354 programs:** 69 of them hold such a jointed pair, 271
pairs in total. Nearly all are joins that the author made: a pin in a bore, a wheel on its axle, a
carriage round its tube. Neither the depth, the joint kind nor the place in the joint tree separates them from the car.

**What separates them is the correction.** Turn the load of the rail about its direction of motion,
and note the angles at which it fits. A join fits at no angle. A part that strikes something with one
side is free over a wide range. A load that must stand flat fits in ONE narrow interval. `W-LEAN`
asks for that interval, and its middle is the angle to write in the message: -10° on the straight and
-44° in the turn, two times the bank of 5° and of 22°.

Three traps, each measured on the speedway:

- **One wheel is not a car.** A single part comes free at any turn that lifts it. The rule turns the
  whole load of the joint.
- **One strip is not a road.** The road has a part for each lane. Against one lane the car rolls away
  on the other side, so all the parts together must close the interval.
- **A cleat that crosses the end of a side rail has a narrow interval too** (`conveyor_tee`). There
  the motion makes the depth, and `W-CLASH` has the pair, so the rule leaves it.

`thicken(-0.2)` in the small form of AF-240 grows UP from the road and buries the car at each lean.
The fixtures use `thicken(0.2)`.

## A GLB has more vertices than the mesh, and a check that pairs them gives NaN (2026-12-29)

`build_glb` writes a vertex once for each different shading normal at it. A sharp cube has 24 vertices in the
GLB and 8 in the mesh. `ide/test/wasm-smoke.mjs` compared vertex `i` with vertex `i`, read past the end of the
shorter list, and reported `worst NaN` on each asset. The GLB was correct. Nobody saw it, because no CI job ran
the script. It now compares each TRIANGLE, corner by corner, and `ide-ci.yml` runs it.

## A domain refused by the build finds wrong programs, and a full turn is not a free pass (2026-12-29)

AF-31 makes a value outside a param's domain `E-CONSTR` at an instance call. The strict rule refused 11 of
440 programs. In most of them a clip drives a `phase` past the one turn or the one lap that its domain gives.

The tempting rule is "a domain of a full turn admits any angle". It is false. I built each of 74 such params at
`a` and at `a + tau`: 67 give the same form and 7 do not (gear ratios, a distance on a track, a path that is
open). A number of turns is what a clip wants, and the language can say it: a param with no `in` takes any value.

- **`mod(…, tau)` at the call is wrong for a clip.** The joint value goes from `tau` to 0 between two keys, and
  the interpolation turns the part back.
- **The refusal found `block_and_tackle`.** Its chain path was open: a `catmull` is closed only if it repeats
  its first point. All 28 links stood on the end of the path at the last key. The closed chain then ran through
  the shank of the hook, and the review said so.
- **It found a corner of `cleat_belt`** where the smallest rail gives a bore below the domain of the cleat.
- **A range test needs a slack.** A JSON number is an f64, so `0.3` is below the exact `3/10`. The last key of a
  clip is computed. The slack is 1e-9 (`param_fault.rs::SLACK`).
- **The reference drops a refused instance, and a dropped instance has no joint.** `dof_values` read each missing
  joint as 0, so a clip would hold a pose in silence. It now raises the error.

## A mesh node holds one rest frame, so all clips must share it (2026-12-29)

A scale track needs a mesh node whose axes are the axes of the scale and whose origin is the point that does
not move. That frame is in the NODE, and a file has one node for each part. Two clips that each chose a frame
of their own gave a correct first clip and a wrong second one. `anim.rs::part_plan` finds the frame from all
channels together, before it makes a clip. A part that two clips move along different axes is reported.

A second trap is in the comparison. A boolean gives another order of vertices when the part has another scale,
so vertex `i` of the clip is not vertex `i` of the still export. Compare by position.

## Three values of a channel do not show what it moves (2026-12-29)

The first form of the part motion looked at a channel at 0, 0.38 and 1. A lid with `max(0, 1 - abs(q - 0.7) / 0.2)` is
at rest at all three, so the clip left it still and no message said so. `q * w` is still for each channel alone. The
search now uses the keys that the clip has anyway, and most rigs pay nothing: `dof_reach::part_reach` proves that a
channel moves joints only. Without that proof the harbour crane took 49 s and not 5 s.

A whole number of turns between two keys looks like no motion. The look between two keys is therefore at another
share of each span (`anim.rs::rough_spans`).

The static read had a hole of its own. A call names its `fn` at the head, and `expr_mentions` skips the head, because
a builtin can have the name of a param. So `move(at(0.4))` with `fn at(x: length): Vec3 = (x, 0, q)` seemed not to
read `q`, and the part stood still with no message. `dof_reach::reads` looks at the head too. A proof that skips work
needs a test that does the work: `each_way_from_the_param_to_a_part_is_in_the_clip` builds random programs and compares
each clip with full builds.

## Two atlases of different sizes fail the render parity (2026-12-29)

#122 gave the GLB a raster of 2048 × 1024 for `rusty_water_tank`. The bake of the Blender reference
(`aitna/bpy/bake.py`) still stopped at 1024, so a hard edge had one blur in A and another in B: p95 ΔE00
2.05 and 2.27, with a limit of 2.0. The GLB was the better picture. `test_render_parity` needs Blender, and
no CI job ran it then, so #122 was green. `blender.yml` runs it now.

The exporter chooses the size (`raster_budget.rs`), and the gate gives it to the bake (`bake.SIZES`).
`atlas::Atlas::grown` and `bake.auto_layout` are the one layout in two languages, and the gate fails when
the sizes differ, whatever ΔE00 says. After a change to the size of a raster, run
`blender -b -P aitna/bpy/test_render_parity.py`.

## A number that a param follows is inexact, so two compiles differ in their last bits (2026-12-29)

`link.rs` compiles an asset with a mark on each param, and it compares the result with the ordinary compile. The
first form compared every number for equality, at the values of the build, and it refused almost every
asset with "the parts differ". A marked `Num` has no exact form, so a sum that was exact becomes a float sum, and
the last bit of a vertex moves. The comparison is now run only after the params that reach such a number are
gone, and the numbers with a program are compared at 1e-9.

## An f64 can carry its own name through JSON (2026-12-29)

A material leaves the evaluator as JSON, and a `Value` has no place for a mark. `link::out` gives each node a
value of its OWN bits: it moves the number by about 1e-11 until no other node has these bits. The lowering finds the
node again with `link::node_of(x)`. Two sliders with the same default of 0.5 stay two sliders. Do not
round a number between `link::out` and `link::node_of`, and do not compute with it in plain f64:
the node is lost, and the second witness refuses the slider.

## A followed param can refuse the sliders beside it (2026-12-31)

A mark on one more param looked harmless: a read that is not known loses only the params below it. But the witness of
`aitna-wasm/src/realize/link.rs` refuses a MATERIAL, with each slider that reaches it. `paint_style` of
`night_runner` selects a finish with `max(0, 1 - abs(paint_style - k))`. The tape follows that, and at another option
the shader has another form, so `paint_hue` and `accent_hue` lost their link too. The search now runs again
without the pick that did it. After a change to what `Linker` follows, compare the list of the instant
sliders of each example (`every_example_gives_the_numbers_of_the_full_build` prints the count).

## A resource with a content key must lose the key when its content changes (2026-12-29)

`DirectScene` keeps a material under the digest of its record. An instant slider writes new numbers into that
material. If the key stays, a later build of the FIRST values finds the key, reuses the material and shows the
last value of the drag. `DirectScene.adjust` gives each such material a key that no snapshot can name.

## The table of a channel holds the rests, so a slider moves the table too (2026-12-29)

`BuildSession::channel_tracks` samples the DOF of each coupled joint over one channel. The samples include every
other param. If a slider writes only the `rest` of a joint, a model with a motion keeps its old pose, because the
table wins over the rest. `SliderLink.at` thus evaluates the program again for each sample of each channel. The IDE
also compared the old rig with the new one by text, and a rest from a program differs in its last
bits. The table was then dropped after each drag, and the motion started again: a visible jump. `sameRig` in
`main.js` compares the rests with a tolerance.

## A table of a motion is exact at its samples only (2026-12-30)

24 samples with straight lines between them looked right in each test, because each test compared the samples.
The crane was 6 cm away between two of them. A test of a motion must look at a phase that no table
holds, and compare it with a new build at that value of the clock (`aitna-wasm/tests/exact_motion.rs`).

`link::trace` drops a param as soon as some code reads it as a plain number, so ONE clock that also shaped a solid
lost the functions of all its joints. `link::trace_all` keeps the param. Its programs can be wrong, so the caller must
compare them with compiles that have no trace.

## A clock that stands still asked for a build eight times in a second (2026-12-30)

`queueGeometryChannel` runs in each frame for each channel that needs a build, and it did not look at the value.
A paused channel thus built the same model again without end, and each of these builds took a new
generation: it stopped the search for the instant sliders and every other idle step. The function now compares the
value with `paramVals`, which holds the value of the last request. A mark on the state of the channel does not
work, because `buildControls` makes new states in each foreground build.

## A `blur` listener on `window` in the capture phase also hears each element (2026-12-30)

`window.addEventListener("blur", fn, true)` runs when ANY element of the page loses the focus, not only
when the page does. The press on a slider takes the focus from another element, so `pointerdown` and
that `blur` came together. The IDE read the `blur` as "the hand let go", and a slider drag with a pause
made a version in the middle. Compare `event.target` with `window` first (`ide/src/main.js`,
`ide/shared/slide.js`).

## A stand-in of a request does not stop the connection of the browser (2026-12-30)

`context.route` of Playwright answers a request, and the browser still opened a connection to `openrouter.ai`. A
navigation makes the browser connect to the host before the stand-in gets the request: one connection for each
of the three sign-in tests of `page-policy.test.mjs`. The browser also calls services of its maker. MEASURED with
a proxy that writes each `CONNECT` in a log. The harness therefore starts the browser with
`--no-proxy-server` and `--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1`, so no name has an address.

## The coincident region depends on the middle of a strip when a part crosses itself (2026-12-30)

`exact2d::region` cuts at each corner and at each crossing of an edge of A with an edge of B. It takes no
crossing of A with A. Two faces of ONE part in one plane can cross, and then their union has a corner
that is no candidate. The section of that strip is not linear, so its answer depends on the place of the cut.

A first version of the float filter took a float near the middle in place of the exact middle. It gave
other probes for 2 of 2,963 random pairs, by some 1e-16. Both kernels must cut at the exact middle:
`Abscissa::middle`, and `near_129` and `near_605` of `coplanar_cases.json`.

## A `fracture` lost its part for 1 seed in 11, because a cut point was calculated two times (2026-12-30)

`csg::convex_cell` cuts the faces of a cell one by one. Two faces share each edge and run along it in opposite
directions, so they calculated the cut point two times, and the two results differ in the last bits. The kernel reads f32.
When the two results are on the two sides of a rounding limit, the cell has an open edge, and the part is lost. A sweep of
3,000 settings lost 282, some with 2 pieces.

- The point is now calculated in one direction, whichever face asks. That left 7 of 3,000.
- The rest came from planes that pass very near to a corner: the edge there is too short for f32. Rules with a tolerance
  each moved the fault to another cell. The cell is convex, so a cell that fails the gate of the kernel becomes the hull of
  its corners. 0 of 7,500 fail (`tests/fracture_sweep.rs`), and the volumes of the pieces add up to the solid.
  15 cells of the sweep take the hull. The most that a corner is off its hull is 7e-9 m, the rounding to f32.
- A test of one seed would not have seen this. A generator with a `seed:` needs a sweep.

## A rule of the geometry must not read the exact curve in memory (2026-12-30)

`Geo::Path.pieces` and `PartNode::curves` hold the exact curve of a rail, and the wire holds only its points. The export
realizes a part with `realize_part(geo, curves)`. The review, `aitna realize`, the clash sweep and each foreign reader
use `realize_value(geo)`, which has no curve. A smooth normal can differ between the two. A POSITION must not.

The first form of the frame law read the start direction of a curved rail from the pieces. The first section then stood 3.7°
apart in the two paths, for the same part. The review measured a solid that nobody exports. `mesh_equiv` found it, because
the Blender kernel always has the pieces. The direction is on the wire now (`Sweep.start`), and
`shading_normals.rs::a_reader_of_the_wire_sweeps_the_same_solid` compares the two readers.

The same gate found that the Blender kernel ignored `up:` on a sweep with no `scale:` and no `twist:`. It has two builders of a
swept solid (`_bm_sweep`, `_bm_law_sweep`). A new field of `Sweep` goes into both.

## Parts as drawn are square to the axes, so a ray along +Z often runs along an edge (2026-12-30)

The rest pose of `W-CLASH` (AF-423) measures the parts as drawn. The float ray of Python then read four corners of `strider_mech`
as outside, so a bone that lies in its shin had the depth 0 as drawn, and two false rows came. The confirmed measure
asks a skew ray too, and the winding number must agree (`_overlap_depth`). The exact walk of Rust was right there.

`geo_review_equiv.py --update-baseline` wrote 352 skips and no error when the Rust review did not come back (AF-435 made
it hang), and a run that was stopped in the middle wrote 158. It refuses now. Read the counts of a new baseline before you commit it.

## A ray along an edge misreads "inside", so a search on the distance needs a box and a limit (2026-12-30)

AF-435. `rest_depth` climbs to the deepest point that two parts share. It asked `inside`, whose ray goes along +Z. The ray
can run exactly along an edge, and then its count is wrong. On `hangar_lamp` with `param tilt = 0`, the wrong answer took the climb
out of the solids. The distance to the surface grows without end there, so each step was better than the last, and
the review of the Rust core never ended (z = -139,000 m after 20 s). The float ray of Python answers right there. The climb now stays in the box that the two parts share, and takes at most
256 steps. The corpus needs at most 34. A climb that stops early gives a lower bound, as each other climb does.

## The pieces of one cut touch, and together they are no operand (2026-12-30)

At `gap: 0` two pieces of a `fracture` share a face. The kernel rounds each corner to f32, so the two copies of the
face cross by the last bit, and the input gate says "boolean operand a self-intersects".

- **A cut of pieces is the cut of each piece.** `realize.rs::cut_each_piece` reads the record `Mesh::copies`, which
  `fracture` writes, and `holds_pieces` says from the `Geo` that the record is one of pieces.
- **A copy of a mesh loses the exemption of a kernel output.** `Mesh::mark_kernel_output` is a fingerprint of `pos`
  and `tris`. `pieces.rs` takes one copy out of an array, so it must mark that copy again. Without it, an inlaid table
  of 100 parts did not break, because one part is itself the result of a boolean.
- **The cells come from the box of all the parts, before a joint moves them.** The parts of one `break` have one owner in
  the rig, so their `geo` values are in one frame, and the cracks do not depend on the pose.

## An audit that no job runs is red after a few weeks (2026-12-30)

`grammar_freeze/` held four audits that no CI job ran: `diag_surface`, `fuzz_sem`, `canon_completeness` and
`align_audit`. Two were red, and nobody knew it. `cargo test -p aitna-cli --test diag_surface_gate` runs all four now.
What they found, each repaired:

- **About 40 Rust messages pointed at the statement**, and the reference pointed at the argument. `self.err` takes the
  span of the statement in hand. A check of an argument uses `self.err_at(node.span, …)`. `diag_surface` compared the
  line and not the column, so it did not see them. It now compares the code, the line and the column of each program.
- **A `lo..hi` node of the Python parser stood at its `..`**, and each other node stands at its first operand.
- **`travel cc reversed` had no E-DOF in Rust** when `cc` is no part, because an earlier error returned first.
- **`weld(annulus(0.5, 1), arc(1, 0, 1))` had a second, false error in Python.** An operand with an error of its own has
  the sort `Any`, and the test "is it PLANAR" read that as a curved surface. A test of a facet needs a test of the sort.
- **A DOF name was "unresolved"** above its joint, or with a joint that has an error. It is `E-DOF-DRIVER` in each place.
- **Two `fn`s with one name stopped the checker** with a crash and not with `E-BIND`: `fn_defaults` made the variant of
  a call from each `fn` of that name, with the numbers of the params of the other one.

The corpus sees none of the last four, because a corpus holds programs that a person made correct. Random programs do.

## The cap of a sector: a test at the middle cannot see two exchanged extents (2026-12-30)

`cap(at: end)` of a partial `revolve` has its `u` along Z and its `v` along the radius, and the start cap has them the
other way round. The code gave both caps the same order of extents. `cap_probe` read each cap at `(0.5, 0.5)` alone,
where the extents have no effect. A test of a chart needs a corner.

The profile was read as a path, so a `fill(…)` had no cap (`E-CAP`), and a `polygon` or an `annulus` got a line at its
largest |x|. The reader now takes the outline that `loft` reads (`loft.section`). A region with two outlines has the
bounds of the outer one.

## A test that is not in the table of its suite never runs, and nothing said so (2026-12-31)

`aitna/bpy/test_eval.py` and `aitna/test_ir.py` run the tests that a table names. Seven functions `test_…` were in no table. Three of
them had the text of an older law, and one had a name that does not exist, so they failed at their first run. The others passed. The
commit messages said that these laws had a test. `main` of `test_eval` now fails when a function `test_…` is not in `CASES`. **After you add
a test to a suite with a table, look for its text in the output of the suite.**

## A loft has fewer rings when its sections lie on one line (2026-12-29)

The mesh of a loft follows the curve of its path, so a body that is exactly straight has fewer triangles than the
same body with a small bend. A clip that passes through the straight pose then changes its triangles, and the
export refuses it. Start the bend at a small angle (0.02), or keep the straight pose out of the range. A loft
from a `quad` to a `disc` whose radius moves has the same effect.

## Four morph targets hold a size and not a bend (2026-12-29)

A morph target moves a vertex on a straight line. A growing radius is one target with no error. A loft whose rings
also move along its length needs two or three. A bend of 3.8 radians over 0.4 m is 0.56 mm off with four targets
and inside its limit of 0.05 mm with five. More keys do not help there, but they help a size that is not a straight
function of the param: a player mixes two keys on a straight line. `shape_motion::fit` separates the two causes. It
adds keys only when the targets hold each pose and the way between two keys is wrong.

## A gate that walks the repo builds four times the programs that it grades (2026-12-30)

`mesh_equiv`, `material_equiv` and `anim_equiv` gave the repo root to the Rust CLI. The repo holds 1,456 programs: the
copies of the Rust tests, the examples of the IDE, the rounds of the evals. The gates grade 362 of them.
`mesh_equiv.graded_root` makes a root with only the graded directories, as links. It also links `aitna/assets/lib`:
the resolver of the imports collapses `..` in the text of the path and does not follow the link, so a program finds
its library only under the same root.

The rest of the time was Python on one core of four. `forkmap.fork_map` gives each core an item, and `weight` starts
the heaviest item first. Grade a PART and not an asset where one asset is large: the speedway kept one core busy for
two minutes after the others stopped. On four cores: mesh 525 s → 116 s, texture 638 s → 119 s.

## Two worktrees that share one cargo target folder can test the wrong code (2026-12-30)

Cargo compares the times of the source files with the time of the last build. It does not see that the files are in
another worktree: a build in worktree B, after a build in A, ended in 0.04 s with the module of A, because each file of
B was older. The size check then gave the size of A for B, and it was green. Give each worktree its own
`CARGO_TARGET_DIR`, or `touch` the `lib.rs` of the workspace crates first. A log with no line `Compiling aitna-core
(…path…)` is no evidence.

## A sandboxed gate reuses a result only when its inputs are small and complete (2026-12-31)

The Python gate runs as a GIWRI ritual (`tools/ci/python-gate.toml`). A step runs again when a byte of its inputs
changed. Three things decide what that saves.

- **The inputs must be small.** With the whole repository as the input, each change runs everything. So the step
  `kernel` copies the Python kernel and the corpus, and the slow suites see that copy alone. A change in Rust, in a golden or
  in a text gives the same copy, and their results stand. On one machine with four cores: 503 s with an empty store, 3 s
  with no change, 53 s after a change of a Rust file.
- **The inputs must be complete, and a green run does not show it.** A suite that searches a folder grades fewer
  files when the folder is absent. `tools/ci/check_inputs.py` runs the slow suites outside the sandbox, records each file
  that they open, and fails when the copy lacks one. `build-cache.yml` runs it one time a day.
- **A red step does not print its log.** GIWRI names the step and keeps the log in `.giwri`. `tools/ci/python_gate.py` runs the
  gate and prints the log of each step that failed. It takes the id of the run from the output of `giwri invoke`: CI
  restores an older store, so `giwri show --latest` can give the log of an older run.
- **The sandbox has no `/dev/shm`.** `multiprocessing.Pool` makes a semaphore there and stops with
  `FileNotFoundError`. `forkmap.fork_map` uses `os.fork` and pipes. A suite of the gate must use it and not a `Pool`.

## The instance records do not name each copy of a layout (2026-12-31)

`instance_records` has no record for a `mirror` with no binder. So a tool that takes the name of a copy from the records and the text of
its id gets `border/0/ground` in place of `border/ground` with index 0. The text alone cannot help: `arm__2` is a valid name of a part.
Read `PartNode::names`, which the compiler fills where it makes the id.

A second trap in the same code: `doc["animations"].as_array_mut()` on a `serde_json::Value` WRITES `null` under a key that is not there.
The merged file then had an empty list, which glTF forbids, and no reader of ours said so. The glTF validator did. Use `get_mut`.

## The harvest follows a `let` into the file that holds it (2026-12-31)

An instance is read from the SYNTAX of a part: which shape, which arguments, which pipes. The walk from a name to its
expression can leave the shape body, then the file (`Scope::File`), and since AF-451 it can enter an imported file
(`Scope::Module`). Each argument and each pipe keeps the scope that it is written in, and `Env::in_scope` opens that
scope. A walk that returns only the expression is wrong: `let g = gun(len: size)` in a module would read the `size` of
the reader, with no error when the reader has that name too.

A module has no name of its own, because two files can give it two aliases. `Module::id` is the address of its
statements, and `eval::module_path` finds the aliases that lead to it.

## A patch of the normal field can be a guess (2026-12-31)

A facet with a recorded patch looks like proof that the surface is curved there. It is no proof after `shade::crease`. A hull of two
round posts has a flat side that touches the round ends, and `crease` blends its corner normals with theirs. So the flat side has a
patch too, and a filter that skips "curved" facets loses the one face that the author wants. `Patch::guess` marks what `crease` made,
and `shade::curved` reads only the exact patches (AF-311).

## The length of the buffer was the length before the clips (2026-12-31)

`build_glb` wrote `buffers[0].byteLength` with the document, and `write_animation` then added the keys to the binary chunk. So each GLB with
a clip that the merge pass did not write again declared a buffer that was too short, in 0.3.0 too. three.js reads the chunk and
shows no fault. The glTF validator reports `BUFFER_VIEW_TOO_LONG`. A step that adds bytes to the chunk must set the length after it.

## Each GLB export runs under a recorder of the stage times (2026-12-31)

`aitna_wasm` opens a recorder (`timings::collect`) in each export, also with no `--timings`. `shapes::on_all_cores` stays on one thread under
a recorder, because a recorder sees one thread. So work that it spreads in a review ran on one core in an export, and nothing said so. The sign was a CPU
time equal to the wall time. Work with ONE span round it can use `shapes::map_in_one_span`: the span gets the time of all threads.

## A wall of facets lies flat without a map of the whole wall (2026-12-31)

The offset of an outline on a curved wall sounds like a job for an unrolled chart: one plane, periodic for a closed cylinder, with a cut
line somewhere. `bevel/sheet.rs` has no chart. Each edge of the outline has the frame of the facet beside it, and a rigid motion carries a
point over the line to the next facet. Two facets that share a line always lie flat together, so each step is exact, and a cylinder needs
no special case. Two traps:

- **A point that lies ON a line between two facets is the normal case,** and not a rare one: each line of a cylinder starts at a point of
  its rim. A walk must know which line it came in over, or it goes back over the same line.
- **A facet can fall into two pieces.** Blender's `tessellate_polygon` takes each outline after the first for a hole, so the second piece
  must be a face of its own.

A measure trap: "the first point of the section whose radius is that of the hub" takes the first point of a rounded arc for the wall. Test
if the point lies on a FACET of the wall.

## A needle triangle has a random normal, and its edges look sharp (2026-12-31)

A boolean can leave a triangle whose third point lies on its longest edge, to the rounding. Its normal is noise, so each of its edges can
turn by 100° to 170° in the middle of a smooth wall. `bevel` took them as sharp edges, and the cut came out 1e-9 wide. `region::merge`
does not help, because the normal does not agree with either neighbour. `bevel.rs::flip_needles` gives the third point to the neighbour over the
longest edge. A test that reads angles from a boolean result needs the same care: `whole_seams.rs` skips thin regions.

## The frames round a point of a ball do not agree (2026-12-31)

`bevel/sheet.rs` carries the frame of a facet over a line into the next facet. On a cylinder each way gives the same frame. Round a mesh
point of a ball or at the tip of a cone the facets do not lie flat, so two ways round the point give two frames that differ by the
missing angle. The end of one side of an outline then lies in one facet, and the next side starts in the facet beside it. Three repairs
hold the outline closed. The way goes over the lines between the two facets, beside the corner. A line that it went over and back does not
count. A step of a curve shorter than 2 % of the width goes away, because it can come out the wrong way round.

## A pull request waits for machines and not for its tests (2026-12-31)

GitHub ran at most 20 jobs of this repository at one time. A pull request started 27 jobs of 132 machine-minutes in all. Alone it
took 13 minutes, and with several open up to 48: a job waited for a machine for 6 minutes at the median and 36 at the most.

- **More jobs do not make four pull requests faster.** Their time is at least the machine-minutes of all of them over 20. So count
  the machine-minutes of a change to a workflow, and not only its longest job.
- **A short gate must share a machine.** Each release build of the CLI takes 80 to 100 s, and a gate of 20 s had a machine and a
  build of its own. `gates.yml` runs the short gates on one build.
- **A cache of the CLI keyed on `rust/` costs more than it gives.** Of 177 merges that reach the gates, 30 changed no Rust. They
  would save about 210 machine-minutes, and the runs that fill the cache on `main` take about 330.
- **Look at the longest path first.** The browser tests waited for a build that compressed its result two times, for a size check
  that no browser test needs. That took 34 s from each of them.
- **Prove by name that no test is lost.** Compare the names of the tests in the logs of the old and the new jobs. A job that seems
  to be the only one with its tests can be a copy: all 81 tests of the texture exporter ran in two other jobs.
- **Measure on a quiet machine.** A test run beside a timing gave a loss of 20 % that did not exist.
- **A gain on one machine is no gain in CI.** Two lanes for the tests of the demo pages took 115 s in place of 150 s here, green in
  10 of 10 runs. In CI they took 292 s in place of about 240 s, and one test went over its limit: the page draws in software, on each
  core. Read the first run of each change in CI.

## The mesh of the review had no texture space (2026-12-31)

`review/shapes.rs::Bare` is what a review keeps of a realized mesh. It left out `Mesh::tex` and `Mesh::tex_maps`, because a `Mat4` can hold an exact form in
an `Rc`, which cannot go to another thread, and no rule read them. `Mesh::texture_space` of such a mesh gives no error: it says "no map", which means "the
texture space is the position". So the first `W-GRAIN-ACROSS` was right for each plain part and wrong for each turned copy, and its table of boxes was green.
`Bare` now keeps the numbers of the maps. Test a rule about a pattern on a `ring` and on an instance too.

## Two worktrees with one `CARGO_TARGET_DIR` can give the wasm of the other tree (2026-12-31)

`build-wasm.sh` copies `$CARGO_TARGET_DIR/wasm32-unknown-unknown/<profile>/aitna_wasm.wasm`. Two worktrees with one folder write the same file there. When cargo
finds a tree unchanged, it can leave the file of the other tree in that place, with no message. Two bundles with one size to the byte, from two different sources, were the
sign. Give each worktree a folder of its own, or compare `md5sum` of the two bundles before you compare their times.

## wasm has no fused multiply-add (2026-12-31)

`f64::mul_add` is one instruction on a desktop and a slow function in wasm. `vecnorm::vector_norm` needs the error of a product, and it is in the arc length of each curve. So the
animation of `speedway` took 10.3 s in wasm and 2.8 s in the command. `vecnorm::product_error` gives the same bits with Dekker's product.

## A test that a debug build ignores can run in no job at all (2026-12-31)

30 tests of ten showcase models and the sweep over the exported normals had `cfg_attr(debug_assertions, ignore)`. The jobs of CI build
with the profile `ci`, which is optimized and keeps the assertions, so they skipped each one, and the summary said only "40 skipped". Only the racetrack had a nightly job. Eight
more tests had `#[ignore]` and a comment that asks a person to run them. All were green when they ran again, by luck.

- **`debug_assertions` does not mean "a slow build".** A profile can be optimized and have them.
- **Read the number of skipped tests of a job.** nextest prints it, and nothing fails on it.
- `conformance-daily.yml` runs these tests now, and `rust/aitna-cli/tests/model_files.rs` fails when a new one has no release job.

## The cleanup after a union opened the hull of `spaceship_patrol`, and not the bevel of Blender (2026-12-31, corrected 2027-01-01)

The hull is `prism(6, 0.28, 1.6) ∪ cone(0.28, …) ∪ cone(0.28, …) |> bevel(0.00842)`. Each corner of the hexagon is a point of the circle of the
cone. With a flat edge at the bottom (AF-442) the reference was open, its volume was 0.3692, and two corners stuck out by 0.015. The first
reading was a fault of the bevel, and the gates held seven rows as known.

The mesh was wrong before the bevel. The EXACT solver gives a closed union with pairs of vertices less than 5e-5 m apart, and
`remove_doubles` tore it. Since `_weld_near` collapses the short edges there, the reference has volume 0.36751, as the port. The rows
are gone. The one row of the box that stood before the turn is back (`_BEV_R2`): the two bevels differ by 0.04 mm there. Look at the input of an operation before you blame it: count the edges without two faces after each step.

## A moved outline needs a limit at a sharp tip (2026-12-31, AF-482)

The new corner of an outline is where the two moved sides meet. At a tip with an angle of 2°, that point is 50 widths away. On a round wall
the spike goes round the wall, so each test of one facet passed: it was simple, its area was positive, and the mesh was closed. The solid left its
own box, and no message said so.

- **A cut never leaves the box of its solid.** This law is cheap, and it found the fault in 15 of 1,200 random solids. Seven were left, and
  they were cuts that folded (AF-501).
- **A limit of the kernel belongs in one place.** `TIP` in `sheet.rs` and `sheet.py` refuses the corner, and the older cut gives its message.

## The normal of a thin triangle is noise, and a test of folds must not read it (2026-12-31)

`ball.rs::folded` refuses a corner where a face lies back on the next one. It compared the area of a triangle with the size of the solid. A flat face
with points nearly in one line has a triangle that is long and has no height. Its area passed, its normal pointed anywhere, and three good corners
were refused. The HEIGHT of the triangle decides now: twice the area over the longest edge. The Python twin has one normal for the whole flat
face, so it did not see the fault, and the two kernels gave two widths.

## A closed mesh with the right volume can still lie double (2027-01-01, AF-501)

A flat face with a piece too much, and a piece in the same plane that looks the other way, is closed and has the exact volume. So no test of the cut
saw it. The sign is an edge between two triangles with a cosine of −1.

- **Skip the triangles with no height** (twice the area over the longest edge, below 1e-5 of the solid). Their normal is noise.
- **A limit that is less strict is wrong for a cut of a selection.** With a cosine of −0.1, the sharp edges that the author keeps count as folds.
- **Split a quad in both kernels alike before the test.** A bent quad hides a fold between its two triangles when one normal stands for it.
- **Two points of a curve can go to one new corner.** Ask for that with the two ids of the new corners, and not with the places.

## A mean of facet normals shades a fan of thin triangles with spikes (2027-01-01, AF-482)

Where a ball runs over a rim, each strip has thin triangles, because the points of the wall and the places of the ball do not pair up. The mean
of the facets round a point was up to 1.1 mm wrong at the ball centre, and a `bevel` there had one flat normal for each thin triangle. The kernel
knows the centre of the ball for each arc, so `bevel/ball.rs::normals` and `sheet.py::_normals` give the exact normals to `bevel_field`.

- **A known normal keeps its side** (`record_known`). The other facets turn their normal to the side of the triangle, and the side of a thin
  triangle is a rounding.
- **The test is the ball itself.** From each corner, 12 mm along its normal is a centre, and each centre is 12 mm from a wall.

## A comparison that walks the golden does not see a part that the golden lacks (2026-12-31)

`mesh_equiv` and `material_equiv` read each part of the golden and look for it on the Rust side. In Blender, `realize_parts` prints
the error of a part and goes on. So when `_bent` raised for 8 of the 9 parts of `bend_probe`, the bake wrote a golden with one part,
and both gates were green. Only the review gate compares the SETS of the parts, and it was red.

Now each part that Rust builds must be in the golden (`corpus.not_in_reference`), and a bake with a part that did not build ends with
an error that names it. `grammar_freeze/reference_gaps.json` lists the known ones with their cause. It is empty.

## The turns of a coil have coplanar sections, and a union of them makes fins (2027-01-01)

A rail with the same samples in each turn puts the sections of two turns into one plane. Two effects tear a union of the turns:

- **Fins.** The kernel returns two triangles at one place that face opposite ways. They bound nothing, but each of their edges then has four
  faces. `csg.rs::without_fins` drops them.
- **Edges that are shorter than an f32 step.** A fold of booleans that rounds to f32 after each step makes them flat, and the next step reads
  a mesh with a tear. 22 of 60 coils failed. `csg.rs::union_in_kernel` keeps the sum in f64 and rounds one time.

- **Scraps.** Two sections of different turns lie in one plane only up to rounding. The union leaves closed sheets there, inside the solid and
  less than 1e-8 thick. `csg.rs::without_scraps` and `realize.py::_drop_scraps` remove each closed surface that is thinner than a touch.

In Blender the EXACT solver leaves edges with one face in the same place, and it turned the hole of a knotted pipe inside out. The MANIFOLD
solver takes a whole collection in one step (`operand_type = "COLLECTION"`) and has no such edge. It splits a bent quad on a diagonal of its
own, so `realize.py::_covered` gives it triangles.

**A scrap can also hide as an edge that occurs two times.** In 8 of 60 coils two corners seemed to touch along an edge. Each was a scrap that
lay against the solid, and without the scraps no edge occurs two times.

**Two pieces that share a plane need coordinates with no noise near 0** (`corner: pivot`). The leg and the wedge at a corner have the same points
in the plane `y = 0`, and a rotation puts some of them at `y = 1e-17`. An f32 keeps that number, so the plane is not flat, and the union left
sheets in it. A plane at `y = 0.2` has no such defect, because the f32 rounds the noise away. `pivot_law.py::pieces` writes 0 there.

## A rail on the wire does not say where its corners are (2027-01-01)

`Path.pieces` is not on the wire, so a reader has the points of the rail of a `Sweep` and no directions. Two places took each step of a sampled
curve for a sharp corner: the pieces of a `break` (`pieces.rs`), and each reader of the JSON. With the miter, `breakable_crate` was then
refused. The evaluator knows the pieces, so it writes `Sweep.corners`.

Do not find a corner from a frame either. The stretch of a miter of 3° is 0.03 %, and after the rounding to f32 a plain frame can have that
much. `short_leg` takes the numbers of the corners, and not the shape of their frames.

## A mesh of one wall for each loop has no outside (2027-01-01)

`recalc_normals` turns each connected surface out. A hollow pipe around a closed rail is two surfaces, and nothing in the mesh says that one
of them is a hole. The pipe was full, and closed, in both kernels, so no gate saw it. Only the volume shows it: `π(R² + r²)·L` and not
`π(R² − r²)·L`.

## A boolean gives edges that are shorter than an f32 step (2026-12-30)

The boolean kernel takes f32 positions, and it gives a mesh that closes by its INDICES. When two ends of an edge
round to one position, `csg::quantized` drops the two triangles on that edge, and their other edges then form a slit. The
old fallback, a weld by position, closes the slit and also joins each other pair of vertices at one place, so a pinch
becomes an edge with four faces. The next boolean then says "a directed edge is used twice". `csg::contracted` joins
only the ends of the short edge. The last form keeps the triangles that lost their area, because their indices
still close. Each form is tried only when the one before it does not close, so no mesh that passed before changes.

Three more facts came from 600 random reliefs on cones and spheres, which all build now:

- **A raised wall and a cut wall on one line must have ONE triangulation.** The lift onto a curved face twists a wall. Two
  triangulations of a twisted quad cross, and the boolean leaves slivers (`region_meshes`, `twin`).
- **The lines that divide the cells cross each other.** `_split_segments` skips a pair with one owner, and all lines had the
  owner −1. That was correct for the strips of a wall, which are parallel.
- **The far point of a sphere is not the anchor.** At both, the part of the direction in the tangent plane is 0, so a test
  of its length alone puts a mark on the other side of the ball at the distance 0.

## Two meshes with equal corners are not equal after an import (2026-12-31)

A decal as a mesh of its own can take the exact corners of its host, and three.js then shows it with no fault. Godot 4.4.1 rounds the
positions of each mesh to 16 bits in the box of THAT mesh, so equal corners move by different amounts, and the host hid 9 % to 59 % of the
mark. A mesh in front of another one needs a distance that also covers `size / 65535` (`marks::clearance`).

A second trap: a small mark in the `layers` file looks paler from far away than in the baked file. The marks have mipmaps, and the baked
atlas has none, so it drops texels in place of a mean. Close to the camera the two are equal.

## A worker has the policy of its own file, and a texture of a GLB is a request (2027-01-01)

A worker takes its `Content-Security-Policy` from the response of its SCRIPT, not from the page. So a strict page policy
says nothing about a worker, and a file with no header gives a worker with no policy. Cloudflare Pages joins the values
of two `_headers` rules with a comma, and a comma means two policies that both apply (`ide/tools/headers.mjs` does the same).

`connect-src 'none'` in the picture worker broke only one thing: three.js reads each texture of a GLB with a `fetch` of
a `blob:` address, and a failure is a line on the console and a model with no texture. The direct snapshot has no such
texture, so a test with the default renderer passed. Test the sheet with the GLB renderer too.

`new Worker(url)` is a Trusted Types sink. Vite finds a worker only by the exact text `new Worker(new URL(…))`, and a
policy call inside breaks that. An import with `?worker&url` gives the address. Node cannot load such an import, so a module
that a unit test reads must not import it (`sheet/verdict.js`, `sheet/request.js`).
