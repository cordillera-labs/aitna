# Aitna reference checker

A static validity checker for the Aitna geometry DSL. It implements
`../references/aitna_operational_semantics.md` (the checkable contract) against
the design in `../references/aitna_language_brief_v2_3.md`.

```bash
# check one or more files
python -m aitna.cli FILE.aitna [MORE.aitna …] [--library] [--json]

# run the conformance suite (canonical §15 examples + negative cases)
python -m aitna.run_tests
```

A program is **valid** iff it produces zero hard-error diagnostics. Codes:
`E-PARSE E-DELIM E-NAME E-BIND E-SORT E-CAP E-DOF E-CONSTR` (hard) and
`E-TARGET` (lint). Each is localized and carries a repair hint.

Pipeline: `lexer.py` → `parser.py` (→ `ast.py`) → `checker.py` (→ `types.py`).
The parser is signature-aware (`APP_HEADS`/`LABELS`/clauses) so juxtaposition,
piped transforms, paren-calls with named args, and `of`/`with`/`along`/`on`
clauses all resolve to one `Call` shape the checker types.

Scope (v1): sorts + capability rows, the §3.3 transfer table, binding-form
discipline, name resolution, `attach`/joint DOF accounting, constraint routing
(`let` acyclic, `where` boolean), and delimiter discipline. It does **not**
evaluate geometry or run a solver — validity is static (brief §11).
