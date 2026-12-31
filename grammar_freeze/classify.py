#!/usr/bin/env python3
"""
classify — the authoritative RULE-CLASSIFICATION TABLE (GRAMMAR_SPEC §, the
target distinction for aligning the Python + Rust parsers).

Every rejectable rule lives in exactly one PASS:

  * GRAMMAR layer — rejected at PARSE by BOTH front-ends (the RD reference and
    the generated PEG / tree-sitter twin). Admissible ONLY when the rule is
    locally decidable, NON-error-forcing (there is no competing valid parse a
    generator would prefer), and safe to reject mid-edit. `grammar_peg` and
    `parser_postfreeze` must both reject; the program never reaches the checker.

  * CHECKER layer — the grammar parses PERMISSIVELY and the SHARED checker
    rejects with a named code. Required when the rule is (a) error-forcing — a
    generated parser prefers the complete parse, so pushing the error into the
    grammar breaks RD≡GLR; (b) semantic — undecidable at parse (needs name
    resolution / types / evaluated coordinates); or (c) recovery-sensitive — the
    editor should keep a live node mid-edit even though the grammar *could*
    express the rejection.

This is the single contract the Python cutover and the Rust checker build
against. `grammar_freeze/align_audit.py` enforces it across grammar_peg (the
authority the Rust parser is generated from), the Python `parser_postfreeze`,
and the shared checker.

Each row: (name, program, rationale). CHECKER rows also carry the expected code.
"""
from __future__ import annotations

# GRAMMAR layer: both parsers PARSE-REJECT. (These are exactly the oracle's
# NEGATIVES; kept here with the classification rationale.)
GRAMMAR = [
    ("juxtaposed-call",   "p = cyl 0.3 0.2",
     "local, non-error-forcing (no valid alternative parse); juxtaposition retired"),
    ("spaced-call-paren", "p = cyl (0.3, 0.2)",
     "local; a spaced `(` after an operand has no valid reading but a call arg-list"),
    ("chained-compare",   "w = 0.1 < r < 0.5",
     "non-associative by grammar; the second `<` has no valid nesting → both parsers fail cleanly"),
    ("empty-spaced-sort", "p = f(empty Solid)",
     "typed empty is `empty(Solid)` (glued); a spaced SORT is a retired juxtaposition"),
    ("dof-default-eq",    "joint k = hinge a -> t: angle in 0..1 = 0.2",
     "the DOF default is `rest:`; a post-domain `=` has exactly one (coupling) meaning elsewhere"),
    ("animate-greedy-domain", "d = animate j over 0..1 - 2..3",
     "the bare-domain start-set is a grammar rule (first token NUM/-/√); the residual `..` cannot attach"),
    ("run-on-line",       "shape s {\n part p = cube(1) part q = cube(2)\n}",
     "significant NEWLINE (logical-line rule): one statement per line; a second on the same line is a leftover"),
    ("spaced-unit",       "d = 0.25 ◌",
     "local; a postfix unit glues to its operand, and no other construct starts with `°` or `◌`"),
    ("spaced-minus",      "d = 2 * - x",
     "local; a prefix `-` glues to its operand, and with no left operand it has no other reading"),
    ("unit-on-name",      "d = frac◌",
     "local; a unit takes a NUM or a grouping, and `frac◌` has no competing parse"),
    ("unit-on-vector",    "d = (1, 2)°",
     "local; a comma in the parentheses makes a vector, which is not a grouping"),
    ("double-unit",       "d = 45°°",
     "local; the result of a unit is not a NUM or a grouping"),
]

# CHECKER layer: PERMISSIVE PARSE (both parsers accept) + shared-checker reject.
# (These are the oracle's BOUNDARY cases; each carries its named code.)
CHECKER = [
    ("range-chain",     "d = 1..2..3", "E-RANGE-CHAIN",
     "ERROR-FORCING: `range ::= or ('..' or)*` parses `(1..2)..3`; a generator prefers this complete "
     "parse over an error, so RD≡GLR requires permissive-parse + checker reject"),
    ("unit-in-divisor", "d = 1/7◌", "E-UNIT-DIV",
     "ERROR-FORCING: the operator binds tighter than `/`, so `1/(7◌)` is a complete parse; the "
     "grammar cannot refuse it without a second copy of the operand rules"),
    ("reserved-word-bind", "foo = shape {\n  let on = 5\n  part g = cyl(1)\n}", "E-BIND",
     "a cond-3 continuation word as a binding name is layout-dependent; parse it, reject in the checker"),
    ("unbuilt-word-bind", "foo = shape {\n  let superfrustum = 5\n  part g = cyl(1)\n}", "E-BIND",
     "a word of the language that no kernel builds stays reserved, so that a program does not take it"),
    ("finish-no-with",  "foo = shape {\n  part g = cyl(1)\n  finish g\n}", "E-FINISH-NOWITH",
     "RECOVERY-SENSITIVE: grammar-expressible, but keep the FinishStmt (material=None) so an editor "
     "mid-edit still has the node + can complete `with:`"),
    ("emboss-no-depth", "foo = shape {\n  part g = cyl(1)\n  surface m = disc(0.1) on g @ (50%, 50%)\n  emboss m\n}",
     "E-RELIEF-NODEPTH",
     "RECOVERY-SENSITIVE: same rationale as finish; ReliefStmt keeps depth=None for the checker"),
    ("callable-head-name", "fn cube(r: Distance): Solid = sphere(r)", "E-SHADOW-HEAD",
     "SEMANTIC: a head name is unreserved (§1.4) — a part/let of a value may take it — so the "
     "grammar cannot refuse the NAME; only the binding FORM decides, and for a `let` or a "
     "parameter that form is the sort of its value (a fn), known after name resolution"),
]

# SEMANTIC (checker layer, undecidable at parse — documented, not parser-audited;
# no parser could express these, so there is no grammar-vs-checker choice). Listed
# for completeness of the contract; each is owned by an existing/typed-IR checker rule.
SEMANTIC = [
    ("planar-weld-coplanarity",
     "a `∪`/`weld` of planar surfaces in different planes — needs symbolic coordinate evaluation"),
    ("dof-unit-consistency",
     "a param's kind vs its joint's dof_kind (hinge→radians, slide→distance) — needs binding resolution"),
    ("name-resolution",
     "an unbound / wrong-sort reference — needs the symbol table, absent during parse"),
    ("dimension-by-sort",
     "extrude/sweep/revolve raising dimension by operand SORT — needs inferred sorts"),
]
