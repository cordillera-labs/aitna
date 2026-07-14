# Grammar-freeze analysis harness

Rule-A (GRAMMAR_SPEC.md §1.6) corpus simulator, recovered from red-team
round 2 (2026-07-13). `harness.py` tokenizes every corpus .aitna file and
models the bracket-kind stack + statement units against the current parser;
`task1_ruleA.py` reports where rule A's decision differs from today's
statement boundaries (absorb/split/gap classes); `task1b_detail.py` drills
into individual sites. Baseline result recorded in GRAMMAR_SPEC_REDTEAM.md
round 2 ("Empirics"): residue = 16 benign closure-internal joins + 55
juxtaposed-args splits (re-serialized by the §7 codemod) + 0 gap sites.

Re-run before/after the migration codemod (run from this directory):

    python3 task1_ruleA.py

## PEG formalization spike (r6, 2026-07-13)

`peg_spike.py` — a zero-dependency packrat PEG over the `@`-coordinate / `..`-range
corner (GRAMMAR_SPEC §3.6, the B1/F5 case), spiked to test whether a mechanically
**generatable** grammar can carry the spec's disambiguation instead of prose. It can:
PEG's greedy `?`/`*` + ordered choice reproduce the coordinate-greediness law with
zero extra machinery (`a @ 1..2` = `a @ (1..2)`, `a @ b*c` = `a @ (b*c)`, `(a@b)*c`
needs parens), and the subtle bare-`1..2..3`-rejects / `a@1..2..3`-parses distinction
falls out for free (PEG never re-segments to fit). The B1 residual-`..` disposition
is shown both ways: **permissive** (parse `(a@(1..2))..3`, then a one-line tree
predicate `b1_nonsense()` rejects it in the shared checker) vs **error-forcing**
(`p_range_strict` — the *same* predicate relocated into the parser, which stops the
grammar being a clean CFG). Conclusion feeding the Category-C decision: formalize as a
permissive PEG + push semantic rejection into the shared checker.

    python3 peg_spike.py
