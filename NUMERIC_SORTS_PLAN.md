# Plan — numeric-sort consumption survey (distance/angle/ratio/scale/length/count/index)

**Thesis.** Aitna's checker has a real type system for GEOMETRY sorts
(Solid/Surface/Path/…) — annotations bind them, ops require them, mismatches are
loud. Numeric sorts (`Distance`/`Angle`/`Ratio`/`Scale`/`Length`/`Count`/`Index`)
look like siblings in the same table (`NUMERIC`), but they are not held to the
same standard: minting is scattered across at least three independent
mechanisms that don't agree with each other or with the spec's own examples,
and only ONE consuming gate in the entire checker (the 2026-07-29 charted
`at:`/`spread:` coordinate-space gate) ever reads a numeric kind for anything
beyond "is this any number at all." This file inventories what exists today —
who mints a kind, who reads one, who conspicuously doesn't — with file:line
evidence and probe results, so the next design conversation about "should
numeric sorts be enforced, and where" starts from measurements instead of
impressions.

**Status:** SURVEY ONLY — enforcement design unratified, nothing here is a
decision. The binding half of the motivating TODO entry ("`let` annotations are
sort-transparent") is DONE (both front ends, both spellings — see TODO.md); this
file is the survey the TODO entry promised for the half that's still open.

**How this file retires:** if a design is ratified from the option space in
Part 4, it moves to `DECISIONS.md` (or `DEFERRED.md` if parked with a trigger)
and this file is deleted or narrowed to what's left open. Until then, treat
every table below as evidence, not a proposal.

**Provenance.** Written 2026-07-29 alongside the `let`-annotation numeric-sort
BINDING fix (TODO.md, `checker.py::_mint_let_sort` / `sem.rs::mint_let_sort`).
Fixing the binding gap raised the obvious next question — now that a `let`'s
declared kind actually reaches inference, what in the language would even
notice? — and answering it precisely required walking every numeric-kind
consumer, not just the one gate the TODO entry was filed against. All findings
below are either a direct source read (file:line cited) or a live probe against
`aitna.checker.check_text` / the Rust `aitna check --json` CLI (both front
ends were run; a Rust-only inference could not be probed live is noted where it
applies — the CLI doesn't expose internal `Type`s, only diagnostics).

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

The pattern across every unchecked row: the checker treats "numeric" as a
single undifferentiated bucket almost everywhere. The 2026-07-29 gate (Part 1
row 1) is a narrow, deliberate exception, not the start of a trend that already
exists elsewhere.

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
| ordinary binary arithmetic (`+ - * /`) on two numeric operands | **ALWAYS ERASES to `Scalar`**, regardless of operand kinds or their agreement — measured for every pairing (`distance*scalar`, `distance+angle`, `ratio/distance`, `distance*distance`) | `checker.py:4545`; live probe, Part 2 table |

### 3.2 The `%`-literal Rust gap, why it matters beyond the one gate it was scoped to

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

## Part 4 — the open question: should any of Part 2 gain a check, and how

**Nothing below is a decision.** The option space, enumerated neutrally, with
what evidence each option would need before it could be ratified:

- **Hard E-SORT per slot** (matching the Part 1 row 1 gate's own severity). Needs:
  a survey of how many corpus/real-world assets would newly fail per slot
  (Part 2's rows are corpus-UNPROBED for verdict impact — only the checked/
  unchecked FACT was probed, not "how many assets currently rely on the
  unchecked behavior"); a decision on whether `%` literals need the Rust
  minting gap (3.2) closed FIRST, since a global fix there would itself move
  verdicts anywhere a `%` literal's sort is read.
- **W-tier (warn, don't refuse).** Needs: the same corpus-impact survey, plus a
  message-quality pass per slot (a warning nobody can act on is worse than
  silence) — arithmetic erasure (`distance * scalar → Scalar`) in particular
  has no obvious "fix" an author could apply without a result-kind design
  question of its own (should `distance * scalar` MINT `Distance`? `ratio *
  ratio`? — this is a design call, not a bug, and isn't answered here).
- **I-tier nudge, opt-in.** The established precedent is **I-RATIO**
  (DECISIONS.md 2026-07-29, `checker.py`'s `_all_literal_scalar_leaves` /
  `sem.rs`'s `all_scalar_literal_leaves`): fires ONLY on an all-literal,
  currently-non-ratio spelling, suggesting the self-documenting rewrite,
  `--no-improve`-silenceable, and measured before shipping (11 real corpus
  assets, ~110-130 fires per 6000 fuzz draws — "give the lever teeth", per
  CONTRIBUTING.md). Any nudge-tier proposal for Part 2's slots should hold
  itself to the same bar: measured fire count, not a guess.
- **Do nothing per-slot** (status quo, documented). Cheapest option; the cost
  is exactly what this survey exists to make legible — an author currently
  gets ZERO signal that `rotx d` (a Distance) or `gap: r` (a Ratio) might be a
  mistake, and arithmetic silently launders every kind mismatch to `Scalar`.

Also explicitly unanswered here (per the task that produced this file):
whether `fn` param/return annotations should gain the lowercase-spelling mint
`let` just got; whether the three independent kind-lookup tables (3.3) should
ever be unified; whether the Rust `%`-literal gap (3.2) should be closed
globally; whether cross-numeric-kind `let` CONFORMANCE (e.g. `let d: Distance =
<a Ratio>`) should ever be checked, matching value-sort conformance's existing
(if narrow) `check_let_ann` coverage.

---

## Cross-links

- `TODO.md` — "`let` annotations are sort-transparent": binding half DONE,
  points enforcement design here. A fresh, separate bug entry ("Rust's
  DOF-units decider ignores a `let`'s annotation entirely") was filed
  alongside it — found while surveying, not part of the design question.
- `CLAUDE.md` — plan-file row updated to list this file.
- `RESEARCH.md` — "A numeric kind has TWO spellings, resolved by TWO
  INDEPENDENT tables that don't agree with each other" holds the casing-split
  landmine in the durable-gotcha register; this file holds the full survey.
- `SORTS_AND_RECOVERY_PLAN.md` — a DIFFERENT topic (path sorts / `segment` as a
  facet + diagnostic recovery modes). Despite the name overlap with "sorts",
  nothing in this file belongs there and nothing there belongs here.
- I-RATIO (DECISIONS.md 2026-07-29) — cited in Part 4 as the working
  precedent for what a measured, teeth-having nudge-tier lint looks like in
  this codebase, if that tier is ever chosen for any Part 2 slot.
