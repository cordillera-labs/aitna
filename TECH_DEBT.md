# Aitna — Technical Debt

Known shortcuts, coverage gaps, and things that work today but should be cleaned
up. Distinct from `TODO.md` (planned features), `DEFERRED.md` (decisions NOT to do
something), and `RESEARCH.md` (surprising-but-correct behaviour). An entry here is
debt we are carrying on purpose, with the reason and the eventual exit.

---

## The pre/post-freeze parser split (Python reference vs Rust core)

The Python reference parser is **pre-freeze** (`--` line comments, the richer
hand-rolled RD grammar); the Rust core is **post-freeze** (`#` comments, the frozen
grammar). The two cannot parse each other's corpus, so the whole conformance
apparatus is built around the split: `gen_sem.py` writes per-asset verdicts from the
Python side that Rust's `sem_parity.rs` reproduces over the post-freeze twins, and
boundary fixtures must be common-subset. This is a deliberate transitional state,
not the end state.

**The remaining prerequisite to closing it is a Python-reference migration codemod**
— porting the reference (and its corpus) onto the post-freeze grammar so a single
parser is authoritative. Until that runs, expect: two comment syntaxes, twin
corpora, and parser-disjoint forms (E-CALL, W-REL-STAMP, E-INSTANCE, E-PORT
variants, glued-vs-spaced `place(X) of {…}`) unit-tested against reference twins
rather than exercised by the shared corpus.

## `structural_equiv` is being retired in favour of `same_source_equiv`

The old parser-equivalence oracle `structural_equiv` compares through `canon_ast`
(which erased the very fields the parsers disagreed on) and is EXPRESSION-ONLY
(statement-level fields like `ReliefStmt.kind` / `AttachStmt.flip` are never
compared there). `same_source_equiv` (lossless whole-statement schema) is the
replacement and is wired as a `--strict --probes-only` gate in
`rust/aitna-cli/tests/same_source_gate.rs`. `structural_equiv` / `stmt_equiv`
survive only as the PRECEDENCE oracles; the debt is the two-oracle overlap until the
precedence checks are folded in or clearly scoped.

## `Num.ratio` representation residue in the same-source ALLOW list

All five load-bearing parser-divergence classes (param sorts, first-class range, let
annotation, unary op-spelling, √/sqrt sugar) are reconciled and removed from ALLOW,
so `--strict` fails on any revert. `Num.ratio` (`num`/`ratio` spelling of a numeric
literal) is the one remaining representation-class residue still in ALLOW — tiny and
benign, but it is un-gated divergence that should eventually be reconciled or
audit-justified like the others.

## No Python↔Rust IMPORT differential in the gate battery

`import_check.py` is py-vs-py (`parser` vs `parser_postfreeze`) only; Rust import
parity rests on unit tests + inspection. The import layer is fully ported, but the
gate coverage has a hole here. (Adding the gate is tracked in `TODO.md`.)

## `harbor_crane` — a known-broken corpus rig

The `harbor_crane` asset has an unbound `slew` driver; it is a pre-existing broken
rig, now LOUD rather than silent. Left in the corpus as-is; either bind the driver or
retire the asset.

## `"rust-more-exhaustive"` — RATIFIED, no longer tech debt (see DECISIONS.md)

The Rust checker descends into unknown-call subtrees that the Python reference's
error recovery stops at, so Rust can emit MORE diagnostics on malformed input.
This is now a RATIFIED permanent divergence (DECISIONS.md → "Differential parity"):
the `fuzz_sem` gate enforces a strict SUPERSET (`python_codes ⊆ rust_codes`), so
extra Rust codes are allowed by design and there is nothing to reconcile. Kept
here only as a pointer; the entry is no longer debt.
