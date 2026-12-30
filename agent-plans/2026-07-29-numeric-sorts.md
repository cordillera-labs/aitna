# Plan — numeric-sort consumption survey (distance/angle/ratio/scale/length/count/index)

**Date:** 2026-07-29
**Status:** RATIFIED-AND-IMPLEMENTED, PARTIALLY — narrowed to Part 4 (residual open questions).

**Thesis.** Aitna's checker has a real type system for GEOMETRY sorts
(Solid/Surface/Path/…) — annotations bind them, ops require them, mismatches are
loud. Numeric sorts (`Distance`/`Angle`/`Ratio`/`Scale`/`Length`/`Count`/`Index`)
look like siblings in the same table (`NUMERIC`), but they were not (before the
2026-07-29 enforcement slice) held to the same standard. This file inventories
what existed at survey time — who mints a kind, who reads one, who
conspicuously doesn't — with file:line evidence and probe results.

**Status:** RATIFIED-AND-IMPLEMENTED, PARTIALLY. The enforcement design
surveyed here was ratified in `DECISIONS.md` ("Numeric-sort enforcement — kind
arithmetic single-sourced, two new §3.8 slot gates, fn-param lowercase mint",
2026-07-29) and implemented in four phases (see `TODO.md`'s now-closed
`let`-sort-transparency entry for the phase list). Parts 1–3 below are now
HISTORICAL — they describe the pre-slice state; where a finding was closed,
it's marked inline. **This file is NARROWED to Part 4, the residual open
questions the ratified decision explicitly declined to settle** — those are
still live design questions, not measurements. Parts 1–3 are kept as the
evidence trail (file:line + probe results a future design conversation about
the residual questions would otherwise have to re-derive), not as an open
survey.

**Provenance.** Written 2026-07-29 alongside the `let`-annotation numeric-sort
BINDING fix (TODO.md, `checker.py::_mint_let_sort` / `sem.rs::mint_let_sort`).
Fixing the binding gap raised the obvious next question — now that a `let`'s
declared kind actually reaches inference, what in the language would even
notice? — and answering it precisely required walking every numeric-kind
consumer, not just the one gate the TODO entry was filed against. All findings
below are either a direct source read (file:line cited) or a live probe against
`aitna.checker.check_text` / the Rust `aitna check --json` CLI (both front
ends were run; a Rust-only inference could not be probed live is noted where it
applies — the CLI doesn't expose internal `Type`s, only diagnostics). Ratified
and implemented the same date (see Status above) — the measurements below
predate the slice that acted on them by hours, not the usual longer gap.

---

## Part 1 — where a numeric kind is CONSUMED today (reads DISTANCE/ANGLE/RATIO/… to change behavior or emit a diagnostic)

Four mechanisms, both front ends. This is the complete list — nothing else in
`checker.py`/`sem.rs` reads `.sort` against a specific numeric-kind constant
(`DISTANCE`, `RATIO`, etc.) rather than the blanket `NUMERIC` set membership.

| # | mechanism | what it checks | severity | evidence |
|---|---|---|---|---|
| 1a | Charted `at:`/`spread:` coordinate-space gate — FORWARD confusion | a Distance-sorted leaf (declared `param x: distance` / now also a numeric `let`) inside a charted `at:`/`spread:` → reads as a metric length, consumed as a [0,1] fraction | E-SORT | `checker.py:5166` (`_bad = any(_lt.sort == DISTANCE …)`); `sem.rs:6753` (`numeric_leaf_sorts(vnode).iter().any(\|s\| s == DISTANCE)`) |
| 1b | Charted `at:`/`spread:` gate — REVERSE confusion | a Ratio-sorted leaf inside a BARE (worldspace) `at:` → reads as a chart fraction, consumed as a real coordinate | E-SORT | `checker.py:5086` (`if _lt.sort == RATIO`); `sem.rs:6651` |
| 2a | DOF units-by-sort decider (slide/travel) | a joint DOF's resolved kind decides FRACTION-of-rail (`ratio`) vs ABSOLUTE-units (`distance`/`length`); undecidable keeps a historic default and nudges | W-DOF-UNITS | `aitna/units.py` (`RATIO_KINDS`/`ABS_KINDS`, `decide_units`); `checker.py:1219` `check_dof_units`; Rust `units.rs` + `sem.rs:3391` |
| 2b | DOF units-by-sort decider — hinge conflict | a `hinge`'s DOF proven to be an absolute-translation kind (`distance`/`length`) is a rotation/translation category error | E-DOF | `checker.py:1231-1247` (reads `_units.ABS_KINDS`); Rust mirror in `sem.rs` |
| 3 | Param/DOF declared-domain bound validation | a `param`'s (not `let`'s — see Part 3) OWN domain/default literal bounds, judged against its DECLARED `kind` keyword: angle beyond ±τ, ratio outside [0,1], scale ≤0, count/length degenerate-zero, count/index non-integer | W-RANGE / E-CONSTR | `checker.py:3300` `_kind_hard`, `:3315` `_kind_lint`, called only from `check_param` (`:3235`) — joint DOF domains are NOT run through this (§ Part 2) |
| 4 | Range arithmetic kind-compat | `R ± R` (two Range VALUES) requires the same tagged element kind, or either side untagged Scalar; disagreeing non-scalar tags → loud. This is the ONE place ordinary (non-charted-gate) arithmetic checks a kind at all | E-SORT | `checker.py:4621` `_kind_compat`, `:4262` `_num_kind_join`; `sem.rs` mirror (`num_kind_join`, referenced at `infer_range` `:5994`) |

Row 1 (both directions) is the **only** gate in the entire checker that reads a
kind to police a SCALAR slot (as opposed to a Range's endpoint-wise kind
match, row 4, or a param's own declared-domain sanity check, row 3). It shipped
2026-07-29 and, per its own commit message, fires on zero existing corpus
assets — the gates exist, but nothing built before them ever exercised the
distinction they draw.

---

## Part 2 — prominent slots that do NOT sort-check (probed)

Every row below was verified live against BOTH front ends (`check_text` and
`aitna check --json`) unless noted; both agreed in every case (no Python/Rust
divergence found in what's UNCHECKED — the divergences that do exist are in
Part 3's minting, not here).

| slot | probe | python | rust | result |
|---|---|---|---|---|
| `rotx`/`roty`/`rotz`/`rotate` angle arg | `param d: distance …  part p = cube(1) \|> rotx(d)` | VALID, 0 diags | VALID, 0 diags | takes ANY numeric kind; `for p in e.pos[1:]: self.infer(p)` (`checker.py:5398`) infers for name-resolution only, never checks sort |
| bare `gap:`/`offset:` | `grid(rows:2, cols:2, gap:50%)` | VALID | VALID | a Ratio literal metric-pitches happily; only arg-SHAPE (arity) is checked here, never arg-SORT |
| charted `linear`'s `offset:` | `linear(count:3, offset:(50%,0,0))` | VALID | VALID | same — offset is never in the coordinate-space gate's key list (only `at:`/`spread:` are) |
| trig/math fns (`sin`/`cos`/`tan`/`sqrt`/…) | `cube(sin(d))` with `d: distance` | VALID | VALID | `checker.py:5443`: `if pt.sort not in (SCALAR, "Any", EMPTY, *NUMERIC)` — accepts EVERY numeric kind interchangeably; ALWAYS returns bare `T(SCALAR)` (`:5446`), so even if the arg were kind-checked the RESULT couldn't carry a kind through |
| comparisons (`<`,`>`,`<=`,`>=`,`==`,`!=`) | `where d < a` with `d: distance, a: angle` | VALID | VALID | `checker.py:4539`: unconditional `return T(BOOL)` — no operand sort is even inspected |
| `move`'s vector components | `move((a, 0, 0))` with `a: angle` | VALID | VALID | positional vec args are inferred for name resolution only (`:5398`), never sort-checked component-wise |
| prim args (radius/height/size — `cyl`/`box`/`sphere`/…) | code read (no live probe needed — the category logic is unconditional) | — | — | `_check_prim_arg_sorts` (`checker.py:2091`) checks only `st in NUMERIC` ("num" category) or `st in _POINT_LIKE` ("vec") — a Ratio radius and a Distance radius are equally "num", indistinguishable |
| `animate period:`/`rate:` timebase | code read | — | — | `_check_timebase` (`checker.py:2321`): `if ty.sort != "Any" and ty.sort not in NUMERIC` — same blanket-NUMERIC pattern, no kind requested (there is no "time" kind in the language at all) |
| ordinary arithmetic (`+ - * /`) on two numeric operands | `d * 2.0`, `d + a`, `r / d`, `d1 * d2` (all combinations of Distance/Angle/Ratio) | all → `Scalar`, 0 diags | (same code path; not independently re-probed per-combination, see Part 3) | `checker.py:4545`: *"arithmetic over numerics (any kind interconverts) -> Scalar"* — no combination is refused, and the KIND IS ALWAYS DISCARDED regardless of combination (Part 3 covers why this matters for minting) |
| fn param / return numeric-kind annotation, LOWERCASE spelling | `fn mk(rr: distance): Solid = { let d: Distance = 0.3 … }` referencing `rr` where a kind is read | rr binds `Any` (not Distance) | (same `ann_type`, not independently re-probed) | `ann_type` (`checker.py:731`) only resolves `ANN_SORT`'s CAPITALIZED table — `distance` (lowercase, the corpus's own convention for `param`, and used inconsistently for `fn` params in the spec itself, see RESEARCH.md) resolves to nothing and the param binds `Any` |

The pattern across every unchecked row (AT SURVEY TIME): the checker treats
"numeric" as a single undifferentiated bucket almost everywhere. The
2026-07-29 gate (Part 1 row 1) is a narrow, deliberate exception, not the
start of a trend that already exists elsewhere — that has now changed
PARTIALLY (Phase C below closed 2 of the ~9 unchecked rows this table lists;
Phase B closed the arithmetic-erasure row; Phase D closed the fn-param row).
Per-row disposition after the 2026-07-29 enforcement slice:

| slot | disposition |
|---|---|
| `rotx`/`roty`/`rotz`/`rotate` angle arg | **CLOSED** — E-SORT on Distance/Length/Ratio (Phase C2, DECISIONS.md) |
| bare `gap:`/`offset:` | `gap:` **CLOSED** (E-SORT on Ratio, Phase C1); `offset:` still open — see Part 4 |
| charted `linear`'s `offset:` | still open — see Part 4 (spec: polymorphic, no single kind) |
| trig/math fns | still open — see Part 4 |
| comparisons | still open — see Part 4 |
| `move`'s vector components | still open — see Part 4 |
| prim args | still open — see Part 4 |
| `animate period:`/`rate:` timebase | still open — see Part 4 |
| ordinary arithmetic (`+ - * /`) | **CLOSED** — propagates a kind via `aitna.units.kind_join` instead of always erasing (Phase B, DECISIONS.md); the erasure itself still raises nothing (rule 3) |
| fn param/return numeric-kind annotation, lowercase spelling | **CLOSED** — `ann_type` now tries `PARAM_KIND_SORT` after `ANN_SORT` (Phase D, DECISIONS.md) |

---

## Part 3 — where a numeric kind is MINTED (and where it is silently ERASED)

### 3.1 Minting rules, measured

| source | mints | evidence |
|---|---|---|
| a `%`-suffixed literal (`50%`) | `Ratio` — **globally, in Python; LOCALLY ONLY in Rust** (see 3.2) | `checker.py:4205` `_inf_Num`: `T(RATIO) if e.ratio else T(SCALAR)` — this IS the general `infer()` dispatch for every `Num` node. Rust's general dispatch (`sem.rs:5833`, `ExprKind::Num(_) => Type::new(SCALAR)`) does NOT check the `%` suffix at all; only the two `leaf_sort`/`numeric_leaf_sorts` helpers LOCAL to the Part-1-row-1 gate special-case it (`sem.rs:6436`, comment explicitly flags this as scoped-on-purpose, "report-worthy on its own") |
| a `param x: <kind>` / joint `-> name: <kind>` declaration | the declared kind, unconditionally (ignores any default/derived value's own inferred type) | `checker.py:271` `PARAM_KIND_SORT`, bound at `:938`, `:3249`, `:3687`; `sem.rs:8954` `param_kind_sort`, bind sites at `sem.rs:3621`/`:4113`/`:4544` (+ one more) — this side was the Rust port gap `3fe8921` fixed |
| `let x: <Sort>` (value-level: Surface/Solid/Path/Frame/FrameSet/Group) | the RHS's own inferred sort — ALREADY worked before this slice, because the constructing head (`sweep`, `disc`, …) already infers the right sort; the annotation was never actually consulted for these, just conformance-checked against | `checker.py:679`/`2250`/`4463` (the three real `let` binding sites) — `ty = self.infer(st.expr)` is what gets bound; `_mint_let_sort` (new) only overrides when `st.ann` is a NUMERIC kind |
| `let x: <numeric-kind>` (Distance/Angle/Ratio/Scale/Length/Count/Index) | the DECLARED kind, unconditionally — **as of this slice** (both spellings — `ANN_SORT` capitalized OR `PARAM_KIND_SORT` lowercase) | `checker.py:780` `_mint_let_sort`; `sem.rs:3833` `mint_let_sort` |
| `fn f(x: <Sort>)` / `fn f(): <Sort>` referenced as a value | `ann_type(ann)` — but ONLY resolves `ANN_SORT`'s capitalized spelling, same gap `let` had before this slice, still open for `fn` | `checker.py:731` `ann_type`; RESEARCH.md "fn REFERENCED AS A VALUE…" |
| a `Range` literal (`lo..hi`) | the tagged endpoint's kind if exactly one side is tagged; disagreeing tags collapse to `Scalar` SILENTLY (no error at construction — only `R±R` arithmetic checks compatibility, Part 1 row 4) | `checker.py:4262` `_num_kind_join` |
| unary negation (`-x`) | PRESERVES the operand's kind exactly | `checker.py:4279` `_inf_Unary`: `if e.op == "neg": return self.infer(e.operand)` |
| ordinary binary arithmetic (`+ - * /`) on two numeric operands | **PRESERVES the kind through `kind_join`** — CORRECTED 2026-07-31, see 3.3. (Was: "ALWAYS ERASES to `Scalar`", true before this plan's own Phase B slice landed and left stale here.) | `checker.py:4621` calls `_units.kind_join(e.op, lt.sort, rt.sort)`; ported at `rust/aitna-core/src/units.rs:43` |

### 3.3 Arithmetic PRESERVES the kind — the Part 3 table's correction (2026-07-31)

The row above read "ALWAYS ERASES to `Scalar`" until 2026-07-31. That was true
when this plan was surveyed and false by the time its own Phase B slice landed;
the row was never updated, and it was quoted as current in a later design session
before being caught.

`_inf_Bin` calls `_units.kind_join(e.op, lt.sort, rt.sort)` (`checker.py:4621`),
ported at `rust/aitna-core/src/units.rs:43`. `kind_join` (`aitna/units.py:19`)
makes `Scalar` the IDENTITY element:

```
+ , -   same kind → that kind;  Scalar with X → X;  mixed → Scalar
*       Scalar × X → X;  Ratio × X → X;  mixed → Scalar
/       X / Scalar → X;  X / X → Ratio;  else Scalar
Count   (2026-12-30) stays only under + and - with a count or an integer, and under * with a count
```

That identity is what lets an untagged literal stay context-polymorphic while a
tagged value carries its meaning through an expression. Measured 2026-07-31 on
charted `at:`, which already enforces the slot's kind:

| `at:` component | result |
|---|---|
| `0.5` — bare Scalar | `I-RATIO` — a nudge, not an error |
| `w` where `w: distance` | `E-SORT` |
| `w * 0.5` | `E-SORT` — the tag survives `*` |
| `w + w` | `E-SORT` — survives `+` |
| `w / w` | clean — `Distance / Distance → Ratio`, the slot's own kind |

**Consequence for Part 4.** Load-bearing sorts have NO arithmetic prerequisite.
Ratified 2026-07-31 (`DECISIONS.md`, "Numeric sorts are LOAD-BEARING"), so Part 4's
residual questions are now consumer work, not type-system work.

### 3.2 The `%`-literal Rust gap, why it matters beyond the one gate it was scoped to — CLOSED (2026-07-29, Phase A2)

**Closed.** Rust's general `infer()` (`ExprKind::Num`) now checks the `%`
suffix directly and mints `Ratio` globally, matching `checker.py::_inf_Num`;
the two gate-local special cases (`leaf_sort`/`numeric_leaf_sorts`) were
simplified to plain `self.infer(e).sort` — one source of truth. See
DECISIONS.md "Numeric-sort enforcement…", Phase A2. The measurement below is
kept as the evidence trail for why this mattered beyond the one gate.

Because Rust's GLOBAL `infer()` never tags a `%` literal as `Ratio` (only the
two `at:`/`spread:`-local helpers do), any OTHER Rust consumer that reads a
`%`-literal's general-purpose inferred sort sees `Scalar`, not `Ratio` — even
though the identical Python source sees `Ratio` via the equally-general
`_inf_Num`. Traced one concrete instance: `infer_range` (`sem.rs:5979`) calls
the GENERAL `self.infer(lo)`/`self.infer(hi)`, so a Rust range literal like
`50%..80%` tags its element `Scalar` where the Python reference tags it
`Ratio` (confirmed live on the Python side — `elem.sort == "Ratio"`; the Rust
side could not be independently dumped, since the CLI's `--json` output
surfaces diagnostics, not internal `Type`s, but the code path is unambiguous —
`infer_range` has no `%`-aware branch anywhere and calls the same `infer()`
function `ExprKind::Num(_) => Type::new(SCALAR)` unconditionally serves). This
divergence predates this slice, was deliberately scoped out of `3fe8921`
(comment: *"widening what a bare `%` literal infers to for EVERY consumer is a
much bigger blast radius… report-worthy on its own"*), and remains open. It
did not move as a result of the `let`-binding fix (nothing in that fix touches
literal inference), and is out of THIS survey's fix scope — noted here because
it is squarely a "where is a numeric kind minted" finding the survey was asked
to measure.

### 3.3 The two-table, two-casing minting split (full detail in RESEARCH.md)

`param x: distance` (lowercase — the ONLY spelling the grammar accepts there,
enforced by the lexer) and `let x: Distance` / `fn f(x: Distance)` (capitalized
— `ANN_SORT`) are TWO DIFFERENT LOOKUP TABLES with opposite casing
conventions, plus a THIRD, entirely independent lowercase table
(`units.py::dof_expr_kind`'s local literal match, `units.py:40`) used only by
the DOF-units decider (Part 1 row 2a) that reads a `let`'s annotation directly
and — on the Rust side — doesn't read it AT ALL (`sem.rs:3471`, filed as a
fresh bug in TODO.md). This slice's `let`-mint fix tries BOTH `ANN_SORT` and
`PARAM_KIND_SORT` (in that order) precisely because the corpus measurement
below showed the lowercase spelling dominates real usage; `fn` params were left
untouched (out of this slice's scope — the TODO entry names `let`, not `fn`)
and so remain capitalized-only, an asymmetry now visible in Part 2's last row.

### 3.4 Corpus measurement — which spelling authors actually use

| spelling | `let` lines | files |
|---|---|---|
| lowercase (`let x: distance`, mirrors `param`) | 784 | 111 |
| capitalized (`let x: Distance`, `ANN_SORT`) | 78 | 10 |
| **total distinct files using either** | — | **120** (1 file uses both) |

Measured via `grep -rlE` over `aitna/eval/programs`, `aitna/assets/lib`,
`aitna/gallery` for all seven numeric kinds, both castings, 2026-07-29. The
lowercase spelling is not a minor variant — it is what ~90% of real numeric
`let` usage looks like, which is why the binding fix had to resolve BOTH
tables to actually close the TODO entry's own repro.

---

## Part 4 — residual open questions (NOT settled by the 2026-07-29 enforcement slice)

**The option space below is what's LEFT after ratification**, not the original
neutral enumeration (superseded — see DECISIONS.md "Numeric-sort enforcement…",
2026-07-29, for what WAS decided: hard E-SORT where the spec fixes a slot's
kind, exactly two new slots gated — `gap:` and the rotation angle arg —
ordinary arithmetic propagates a kind instead of erasing, unitless Scalar
always coerces, undecidable kinds never raise their own diagnostic). Nothing
below is a decision; each still needs the evidence a future design
conversation would want before ratifying it:

- **The three independent kind-lookup tables (3.3) remain UNIFIED-IN-USE but
  NOT unified-in-STRUCTURE.** Phase A1 fixed `sem.rs`'s DOF-units decider to
  route through `crate::units` instead of duplicating it (closing the
  cross-language divergence), but `units.py::dof_expr_kind`'s own local
  literal match (`m.ann if m.ann in ("ratio", "distance", "length", "angle")`)
  is still a THIRD table, distinct in shape from `PARAM_KIND_SORT` (lowercase,
  `param`/`let`/now `fn`) and `ANN_SORT` (capitalized, `let`/`fn` value+numeric
  sorts) — it doesn't share a lookup function with either, just happens to
  agree on the strings it recognizes. Whether these should ever collapse into
  ONE table (and what that would mean for `dof_expr_kind`'s deliberately
  DIFFERENT `+`/`-` opaque-handling, see `DECISIONS.md` rule 4's rationale for
  why `kind_join` was NOT merged into it) is still open.
- **Cross-numeric-kind `let`/`fn` CONFORMANCE** (`let d: Distance = <a
  Ratio-kind param>`, or the `fn`-param equivalent) remains deliberately
  UNCHECKED — the mint binds the DECLARED kind unconditionally, regardless of
  what the RHS's own inferred kind is; nothing flags the mismatch AT THE
  BINDING SITE (only a downstream kind-aware gate might, incidentally). This
  mirrors value-sort conformance's own narrow `check_let_ann` coverage, but
  hasn't been extended to numeric kinds. Needs: a decision on severity
  (E-SORT, matching value-sort conformance? W-tier, since a numeric kind
  "interconverts" more freely per the DOF-units algebra's own coercion rule?)
  and a corpus-impact survey — unmeasured.
- **Every slot Part 2 measured as unchecked, MINUS the two Phase C closed**
  (`gap:`, rotation angle), stays unchecked, by explicit ratified choice
  (rule 1: "the spec doesn't fix their kinds; leave them"), not oversight:
  `offset:` (linear's pitch is spec-documented as polymorphic — length AND
  ratio forms, no single kind), trig/math fns (`sin`/`cos`/…, always return
  bare Scalar so even a kind-checked arg couldn't carry one through),
  comparisons (`<`/`>`/…, unconditional Bool), `move`'s vector components,
  prim args (radius/height/size — a Ratio radius and a Distance radius are
  equally "num" today), `animate period:`/`rate:` (no "time" kind exists in
  the language at all). Any future proposal to gate one of these needs its own
  spec citation (a slot the spec text FIXES a kind for, per rule 1's
  threshold) or a fresh design ratification for a slot the spec leaves
  polymorphic/unconstrained — not an extension of this slice's rules by
  analogy.
- **W-tier / I-tier nudges for any of the above.** The established precedent
  is **I-RATIO** (DECISIONS.md 2026-07-29, `checker.py`'s
  `_all_literal_scalar_leaves` / `sem.rs`'s `all_scalar_literal_leaves`):
  fires ONLY on an all-literal, currently-non-ratio spelling, `--no-improve`-
  silenceable, and measured before shipping (11 real corpus assets, ~110-130
  fires per 6000 fuzz draws). Rule 2 (DECISIONS.md) closes this door for THIS
  slice ("no new I-tier lints beyond the existing I-RATIO") — any future nudge
  for a Part 2 slot needs its own measured-fire-count justification, held to
  the same bar, and is a fresh proposal, not something this slice pre-approved.

---

## Cross-links

- `DECISIONS.md` — "Numeric-sort enforcement — kind arithmetic single-sourced,
  two new §3.8 slot gates, fn-param lowercase mint" (2026-07-29): the
  ratification this file's survey fed. Read that first for WHAT was decided;
  this file now holds only the evidence trail (Parts 1–3) and the residual
  open questions (Part 4) the decision didn't settle.
- `TODO.md` — "`let` annotations are sort-transparent": both the binding half
  and the enforcement half are DONE (2026-07-29). "Rust's DOF-units decider
  ignores a `let`'s annotation entirely" (found while surveying, filed
  alongside the binding fix) is also DONE — closed in Phase A1 of the
  enforcement slice, not a separate follow-up.
- `CLAUDE.md` — plan-file row updated to list this file.
- `RESEARCH.md` — "A numeric kind has TWO spellings, resolved by TWO
  INDEPENDENT tables that don't agree with each other" — Phase D extended the
  `fn`-param table-try to match `let`'s; the landmine entry itself may need a
  scope update if `fn`'s asymmetry was its whole point (check before editing).
- `agent-plans/2026-07-23-sorts-and-recovery.md` — a DIFFERENT topic (path sorts / `segment` as a
  facet + diagnostic recovery modes). Despite the name overlap with "sorts",
  nothing in this file belongs there and nothing there belongs here.
- I-RATIO (DECISIONS.md 2026-07-29) — cited in Part 4 as the working
  precedent for what a measured, teeth-having nudge-tier lint looks like in
  this codebase, if that tier is ever chosen for any residual Part 4 slot.
