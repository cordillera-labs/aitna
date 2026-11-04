# same_source_equiv — three-way parser divergence reporter

`same_source_equiv.py` feeds **one source string** to all three parsers and
reports every place their ASTs disagree, with **near-zero normalization**. It
exists because `structural_equiv` (the older PEG↔RD oracle) compares through a
canonicaliser (`canon_ast`) that was tuned — rule by rule — to *erase* exactly
the fields the parsers disagree on. Those erased fields (closure-param sort,
Range-vs-Bin, √-sugar and `Num.ratio` — all since reconciled or audited out) are
each READ by a real consumer (the
evaluator or the checker), so "structural_equiv green" does **not** imply "the
production parser realises the same program". This tool inverts that: it keeps
everything and lets the disagreements surface.

## The three parsers

| label | module | role |
|---|---|---|
| **RD**   | `aitna.parser_postfreeze` | hand-rolled reference — the AST the evaluator/checker actually consume (RENDER TRUTH) |
| **PEG**  | `grammar_freeze.grammar_peg` | the structured grammar prototype |
| **RUST** | `aitna parse --json` (rust/aitna-cli) | the production parser, generated from the PEG |

`parser_postfreeze` is used as the RD representative (not the pre-freeze
`aitna.parser`) so all three share the post-freeze surface — the comparison
stays on the common language. Corpus source is obtained by
`pre_parse → emit_postfreeze` once, upstream of all three, so every parser sees
the identical string (the emit is source-acquisition, not part of the compare).

## How it works

Each parser's native output (RD dataclasses / PEG tuple-tree / RUST JSON) is
encoded into ONE lossless schema that drops nothing but source line/col. The
schema is the UNION of all fields, so where a parser structurally lacks a field
(PEG has no closure sort) the encoder fills `None` — and the absence itself
surfaces as a divergence. A structural differ then walks the three encodings and
groups every disagreement by a STRUCTURAL signature (node kind + field, never a
variable name).

The ONLY normalizations applied are ones justified by "no consumer distinguishes
this" (verified against the evaluator/checker field-read audit):

- paramless closure ≡ its body; zero-local block ≡ its result (benign wrappers);
- `@apply` instance-call head unwrapped to the callee (RD's wrapper form);
- named args / clauses keyed by name (keywords are unique, order not load-bearing);
- emit treated as an unordered set of emitted exprs.

A closure/fn param SORT is NOT normalized away — it is load-bearing, so it
surfaces.

## Catalogued divergences (ALLOW)

Run over the full corpus (256 assets) + 11 curated probes, this is the **sole**
class that exists today (`--strict` = 267 sources, 610 total, 0 novel, 1 class).
`--strict` tolerates it and fails only on a NEW class, and is wired as a
`cargo test` gate (`rust/aitna-cli/tests/same_source_gate.rs`, ~3s).

| class | count | kind | note |
|---|---|---|---|
| `joint/spin-desugar` | ~0.6k | intentional phase — **PERMANENT** | PEG is a pure grammar (no desugar); RD+RUST desugar spin→hinge + implicit animate |

This one remaining class is **permanent by design** and will **never** be
reconciled: it is NOT a Rust-vs-reference gap — RD (`parser.py`/`parser_postfreeze.py`
`_desugar_spins`) and Rust (`parser.rs` `desugar_spins`) AGREE. The divergence is
against the PEG prototype, which is a pure grammar with no rewrite stage, so it
cannot run a desugar phase. It is load-bearing for nothing (the checker only ever
sees `hinge`/`slide`/`travel`), so there is no field to reconcile. Every OTHER
class has been RECONCILED (below): a load-bearing class is one where a field a
consumer READS is spelled differently by the three parsers; reconciling one is a
freeze amendment (carry/agree the field in the PEG + Rust parser), after which its
ALLOW entry is deleted and it becomes a hard gate.

**RECONCILED** — no longer in ALLOW, so `--strict` fails if any of them returns:

- `closure/param-sort`, `fn/param-sort`, `fn/ret-sort` (the "keep the param
  sorts" amendment): the frozen grammar used to discard closure/fn param sort
  annotations and fn return sorts. Now the PEG (`_closure_params`, `p_fn`) and
  the Rust parser (`Expr::Closure`/`Stmt::Fn` carry `(name, Option<sort>)` + `ret`)
  retain them. This unblocks E-PORT-PLACED in the Rust checker (was structurally
  unreachable) and §10-Decision-2 sort-driven stamp binding in a future Rust
  evaluator.
- `range/repr` (the "first-class range" amendment): a range `a..b` was three
  different shapes — RD's `A.Range{lo,hi}` node, PEG's `('bin','..',lo,hi)`, and
  Rust's `Bin("..")` (wrapped `Range{Bin}` in domain position). Now the PEG emits
  `('range', lo, hi)` and Rust has a first-class `Expr::Range(lo, hi)`, both
  matching RD. The CSG tracer (`traces_to_csg`) no longer special-cases
  `Bin("..")` — a range is simply a distinct node that never traces to CSG. The
  Rust `Domain::Range` container (which RD/PEG lack as a node) is unwrapped by the
  oracle encoders, exactly as `ast_parity`'s `cx` already does.
- `let/ann-inference` (the "keep the let annotation" amendment): a
  `let name: Sort = …` annotation was parsed then DROPPED by the PEG (`p_let`
  discarded `_sort`) and Rust (`Stmt::Let` had no `ann` field). Now the PEG emits
  a 4-wide `('let', name, sort, expr)` and Rust's `Stmt::Let` carries
  `ann: Option<String>`, both matching RD. The Rust checker wires `check_let_ann`
  (the `ANN_SORT` map + E-SORT when the declared sort contradicts the RHS), so the
  production checker can now emit the same diagnostic the reference does — the same
  front-end gap class as E-PORT-PLACED. (The name is a misnomer: the sort is
  emit-injected as an explicit annotation, not inferred at parse time; RD merely
  retained it while the frozen grammar dropped it.)
- `num/ratio` — the ratio (`%`) flag. RD carries `A.Num.ratio`; the PEG and Rust
  keep the `%` in the raw literal and the oracle encoders infer the flag from it.
  Unlike the others this needed **no amendment**: all three already agreed. It sat
  in ALLOW as un-audited representation residue, which meant a parser that dropped
  the flag was EXCUSED — measured: forcing `ratio=False` in
  `parser_postfreeze.py:998` diverges at 126 sites and, with the ALLOW entry
  present, `--strict` still reports CLEAN and exits **0**. Removing the entry turns
  that into 1 novel class and exit 1. The flag is load-bearing: the checker's
  `_inf_Num` returns RATIO vs SCALAR off it. The `ratio_percent` probe pins the
  three spellings the corpus uses (call arg, `param … = 20%` default, RHS of a
  binary op) and the corpus half sweeps the rest (`control_pedestal`, `cargo_drum`,
  `progress_sign`, `decal_placard`, `hazard_rail`, …).
- `unary/op-spelling` (the "reconcile to neg" amendment): unary negation `-` and
  the `boundary` keyword produced parser-specific spellings — RD's canonical
  `Unary.op` names are `neg` and `∂`, but the PEG and Rust parser passed the raw
  glyph/keyword (`-`, `boundary`) straight through. Now the PEG (`_UNARY_OP` in
  `p_unary`/`p_operand`) and the Rust parser (`prefix_op`) emit `neg` and `∂`,
  matching RD. Every consumer already dispatches on those names
  (`evaluator.py:302` `n.op == "neg"`, `checker.py` `n.op == "∂"`; the Rust
  consumers were defensively tolerant of both).
- `unary/sqrt-sugar` (the "reconcile √ to a unary op" amendment): RD used to model
  `√x` as a sugared `sqrt` Call carrying a `Call.sugar` provenance flag, while
  PEG+RUST modeled `√` as a `Unary("√")` op. Now RD (`parser.py`/`parser_postfreeze.py`)
  also emits `Unary("√")`, the `sugar` field is gone, and `sqrt(x)` stays a real
  Call in all three. The S-SQRT lint fires on every `sqrt` Call (the glyph form is
  inherently exempt — it is no longer a Call); `√`'s type/fold/render all fall
  through to the same coarse `ANY`/`None`/`…` the Rust checker uses, so the
  reconciliation adds no diagnostic. `sqrt(x)` (the call form) is a distinct,
  intentional shape and is NOT reconciled away.

## Run

```bash
PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv            # report (corpus + probes)
PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv -v         # + one example per class
PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv --probes-only
PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv --strict   # exit 1 on any NEW (un-catalogued) class
```

Needs the Rust CLI built: `cargo build -p aitna-cli` (else the RUST axis reports
a parse-error per source and only RD↔PEG is compared).

### It is a `cargo test` gate over the WHOLE corpus

`rust/aitna-cli/tests/same_source_gate.rs` runs `--strict` with **no**
`--probes-only`, so every corpus asset is swept on every `cargo test`. Runtime is
~3s for 267 sources (11 probes + 256 assets).

`--probes-only` survives as a fast local loop, but do not wire a gate to it: the
11 probes cover the divergence-prone *expression* nodes only. `ReliefStmt.kind`
(emboss/engrave) needs surface-mounting scaffolding and has no standalone probe,
so under probes-only a Rust parser that mapped `engrave` → `"emboss"` passed
clean; the full sweep catches it in 22 corpus assets.

Sweep coverage caveat: the corpus half parses each file with the **pre-freeze**
reference parser and re-emits it post-freeze, so post-freeze-AUTHORED assets in
`aitna/eval/programs/` are silently skipped (the same invisibility
`CONTRIBUTING.md` step 1 warns about). **262 of 285 `.aitna` files are swept as
of 2026-07-23** (272 sources counting the 10 standalone probes), up from 257
after five `#`-only probes were converted to `--`. The remaining 23 need a real
source rewrite, not a marker swap: they use `f(args) on X` / `of { … }` /
`along rail`, a parenthesized call + clause the pre-freeze parser has no rule
for.

## Relationship to the other oracles

- `structural_equiv` — PEG↔RD, EXPRESSION nodes only, THROUGH the lossy canon.
  This tool supersedes it for divergence-finding (whole program, all three, no
  lossy canon) but structural_equiv's emit-roundtrip precedence checks remain
  useful.
- `align_audit` — accept/reject + which diagnostic fires (not AST structure).
- `fuzz_sem` / `check_regressions` — diagnostic-level differential (not AST).
