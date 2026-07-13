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
