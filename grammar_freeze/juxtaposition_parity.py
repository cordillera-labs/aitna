#!/usr/bin/env python3
"""
juxtaposition_parity — pins TWO retired-juxtaposition-family PARSE-ERROR
MESSAGES, and those of a bad exponent, byte-identical across the reference and Rust front ends.

Nothing else gates this. `oracle.py`/`negatives_check.py` assert only that a
juxtaposed-call source REJECTS (parsed==False), never what it says.
`diag_surface.py` compares diagnostic CODES over the corpus, which is entirely
ACCEPT-only source (a parse reject has no twin there at all).
`gen_regressions.py`/`check_regressions.py` explicitly ABORT on any fixture
that fails to parse cleanly on *either* side — a parse-reject fixture is
exactly the shape that tier refuses to hold. So the message text of
`parser_postfreeze.Parser._reject_juxtaposition` (Python) and its Rust twins
(`parser.rs::juxtaposed_token` / `applied_value_bracket_token` /
`find_applied_value`) can drift apart the moment either side is edited, and no
other suite would notice. This script is that gate.

TWO DISTINCT rules, each with its own message (Alex, 2026-07-31: "give it its
own branch and its own message — do not try to merge them into one string"):
  * JUXTAPOSED — a complete operand followed by a token that would have
    STARTED an argument under the retired juxtaposition grammar: "arguments
    go in parentheses — …". Head-agnostic: keyed on the absence of a `(`.
  * APPLIED_VALUE — a GLUED `(`/`[` argument list attached to a value that
    isn't itself callable/applicable: "a value can't take an argument list —
    …". Keyed on the CALLABILITY of what precedes, not on any head.

PROBE: each fixture is parsed directly through `aitna.parser_postfreeze.parse`
(`check_text` would also work since the pre-freeze fallback's removal —
DECISIONS, "The pre-freeze fallback is removed" — but the direct call keeps
this a PARSER-message test, with no checker layer in the reading) and
through `<rust bin> check --json` on the same source. For every fixture in
either list, both sides must:
  1. reject (parsed == False), with code E-PARSE;
  2. produce the SAME pinned message, byte-for-byte (a `==` string compare —
     an em-dash/hyphen or curly-quote drift has silently passed an eyeballed
     diff before; see CONTRIBUTING/RESEARCH).
The EXCLUSIONS list is the complementary guard: sources that must NOT get
EITHER message on EITHER side (clause words, statement keywords, the boolean
word aliases, the DOF `rest:` clause, a legal chained/grouped/subscripted
call) — the thing that stops a future edit from "generalising" a trigger and
reopening a hole either implementation closed this slice (2026-07-31).

Run from the repo root:
    PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \\
        python3 -m grammar_freeze.juxtaposition_parity

Skips (exit 0) when the Rust binary is unavailable, matching the other
Python<->Rust differentials in this directory.
"""
from __future__ import annotations
import json
import os
import subprocess
import sys
import tempfile

from aitna.lexer_postfreeze import LexError
from aitna.parser_postfreeze import parse, ParseError

RUST_BIN = os.environ.get("AITNA_RUST_BIN", os.path.join("rust", "target", "debug", "aitna"))

PAREN_MSG = "arguments go in parentheses — write `head(a, b)` or `head(k: v)`."
APPLIED_MSG = ("a value can't take an argument list — arguments belong in the "
               "head's own parentheses, `head(a, b)`.")

# (name, source, expected FULL message — both front ends must produce this
# exact string). One fixture per widened trigger kind (bare IDENT, the
# `name:` KEYARG form, NUM, SORT, a spaced `(`, a spaced `[`), plus the
# CLAUDE.md table's three previously-misdiagnosed rows and the one row that
# was already correct pre-widening (now unified onto the same message).
JUXTAPOSED = [
    ("rotate juxtaposed angle+vector",
     "t = shape { part p = cube(1) |> rotate pi/2 (0,0,1) }",
     f"unexpected 'pi': {PAREN_MSG}"),
    ("material glued named args (no parens at all)",
     "m = material base_colour:(0.2,0.8,0.7) roughness:0.78",
     f"unexpected 'base_colour:': {PAREN_MSG}"),
    ("radial glued named args + of-block",
     "t = shape { part p = radial count:4 radius:0.49 of { cube(1) } }",
     f"unexpected 'count:': {PAREN_MSG}"),
    ("rotate spaced-paren juxtaposition (pre-widening: already correct)",
     "t = shape { part p = cube(1) |> rotate (pi/2) (0,0,1) }",
     f"unexpected '(': {PAREN_MSG}"),
    ("bare NUM after a complete operand",
     "t = shape { part p = cube(1) 5 }",
     f"unexpected '5': {PAREN_MSG}"),
    ("bare SORT after a complete operand",
     "t = shape { part p = cube(1) Solid }",
     f"unexpected 'Solid': {PAREN_MSG}"),
    ("spaced '[' after a complete operand",
     "t = shape { part p = cube(1) [1,2,3] }",
     f"unexpected '[': {PAREN_MSG}"),
]

# (name, source, expected FULL message) for the SECOND rule — a GLUED `(`/`[`
# attached to a non-callable value. Three of the four are glued PARENS
# (a successful-but-wrong parse in Rust, rejected post-parse by
# `find_applied_value`); the third is a glued BRACKET holding a top-level
# comma (a genuine grammar failure on both sides, like JUXTAPOSED).
APPLIED_VALUE = [
    ("grouped division applied like a call",
     "t = shape { part p = scale((0.5/2)(1,2,3)) }",
     f"unexpected '(': {APPLIED_MSG}"),
    ("bare number applied like a call",
     "t = shape { part p = cube(2(3)) }",
     f"unexpected '(': {APPLIED_MSG}"),
    ("grouped division subscripted with a multi-item bracket",
     "t = shape { part p = cube((0.5/2)[1,2]) }",
     f"unexpected '[': {APPLIED_MSG}"),
    ("a call applied like a call",
     "t = shape { part p = cube(1)(2) }",
     f"unexpected '(': {APPLIED_MSG}"),
    ("a place applied like a call",
     "t = shape { part p = (s @ center)(2) }",
     f"unexpected '(': {APPLIED_MSG}"),
    ("vector literal applied like a call",
     "t = shape { part p = cube((1,2,3)(4)) }",
     f"unexpected '(': {APPLIED_MSG}"),
]

# (name, source, expected FULL message) for a number with a bad exponent (AF-445).
def _exponent(num, message):
    return f"exponent {num}", f"t = shape {{ part p = cube({num}) }}", message


_RANGE = "an exponent goes from -300 to 300"
EXPONENT = [
    _exponent("1e", "`1e`: an exponent needs its digits, as in `1e3`"),
    _exponent("2.5E", "`2.5E`: an exponent needs its digits, as in `2.5E3`"),
    _exponent("1e-", "`1e-`: an exponent needs its digits, as in `1e-3`"),
    _exponent("1e+x", "`1e+`: an exponent needs its digits, as in `1e+3`"),
    _exponent("1e2.5", "`1e2.5`: an exponent is a whole number, as in `1e2`"),
    _exponent(".5e-2.25", "`.5e-2.25`: an exponent is a whole number, as in `.5e-2`"),
    _exponent("1e301", f"`1e301`: {_RANGE}"),
    _exponent("1e-0301", f"`1e-0301`: {_RANGE}"),
    _exponent("1e999999999", f"`1e999999999`: {_RANGE}"),
    _exponent("1e99999999999999999999", f"`1e99999999999999999999`: {_RANGE}"),
]

# The value of a DOF in the form of a default (AF-443).
def _dof(dof, value):
    return (f"dof {dof}", f"t = shape {{\n  joint j = slide b to: c -> {dof}\n}}",
            f"a DOF takes no `=`: write its value at rest as `rest: {value}`, and its range as `in lo..hi`.")


DOF = [
    _dof("t: distance = 0.4", "0.4"),
    _dof("t : distance = 0.4", "0.4"),
    _dof("t: distance in 0..1 = 0.4", "0.4"),
    _dof("t: distance in 0..1 = open / 2", "…"),
    _dof("t: distance rest: 0.2 = 0.4", "0.4"),
]

# A field and a clause on a value that takes none (AF-444).
def _clause(word, expr):
    return (f"clause {expr}", f"t = shape {{ part p = {expr} }}",
            f"`{word}` belongs to a call or a name, and it follows another value: write the "
            f"clause in the parentheses with its call")


MISPLACED = [
    ("a field of a number", "t = shape { let d = 0.y }", "a number has no field"),
    ("a field of a decimal", "t = shape { let d = (1.5.y) }", "a number has no field"),
    _clause("from", "1 from 0.6"),
    _clause("of", "cube(2 of 1)"),
    _clause("on", "cube(1) + 1 on b"),
    _clause("on", "(planar(normal: (0, 0, 1)) + 1 on b) @ center"),
    _clause("of", "place((ring(count: 3, radius: 1) |> rotz(1)) of { seg })"),
]

# Sources that must NOT get EITHER message on EITHER side — the legal-follow
# exclusion set, kept alongside the fixtures it guards so an "obviously safe"
# widening of either trigger cannot silently reopen one of these without a
# red gate. Each must still REJECT for its own, unrelated reason, or parse
# cleanly — either is fine; getting one of THESE two messages is not.
EXCLUSIONS = [
    ("DOF rest: clause (GRAMMAR_SPEC §3.4 dof_dom, the ONE place a KEYARG "
     "legally follows a bare domain expr)",
     "t = shape { joint k = hinge a -> t: angle in 0..1 rest: 0 }"),
    ("bare rest: outside any dof_param (measured gap both sides share — "
     "see TECH_DEBT.md)",
     "t = shape { part p = cube(1) rest: 5 }"),
    ("clause word `on` after a Call head",
     "t = shape { surface sh = planar(normal: (0,0,1)) on base }"),
    ("clause word `from` after a Name head",
     "t = shape { part grid = faces from peg }"),
    ("the retired infix word `union`",
     "t = shape { part p = cube(1) union sphere(1) }"),
    ("missing-newline run-on, next stmt is a shape-body keyword",
     "t = shape {\n  part p = cube(1)\n  part q = sphere(1) part r = cyl(1,1)\n}"),
    ("missing-newline run-on, next stmt is a bare `name = expr` binding "
     "(Rust-only architectural difference — see parser.rs::juxtaposed_token)",
     "t = shape { part p = cube(1) } u = shape { part q = sphere(1) }"),
    ("a name that only starts like an exponent", "t = shape { part p = cube(1) }\nu = shape { let e5x = 1\n  part p = cube(e5x) }"),
    ("legal grouped call — grouping is transparent, `(f)(x)` is just `f(x)`",
     "t = shape { part p = (cube(1)) }"),
    ("legal field-access head glued call",
     "t = shape { part p = mod.steel(1) }"),
    ("legal subscript-then-glued-call (`x[0](1)`)",
     "t = shape { let x = [1,2,3]\n  part p = x[0](1) }"),
    ("legal single-index glued subscript on a grouped/vector value",
     "t = shape { part p = (1,2,3)[0] }"),
]


def py_reject(src: str) -> tuple[bool, str | None]:
    """(rejected, message) via the reference post-freeze parser directly."""
    try:
        parse(src)
        return False, None
    except (LexError, ParseError) as e:
        return True, str(e)


def rust_check(src: str) -> tuple[bool, str | None, str | None]:
    """(rejected, code, message) via the Rust CLI's `check --json`."""
    with tempfile.NamedTemporaryFile(mode="w", suffix=".aitna", delete=False) as f:
        f.write(src + "\n")
        path = f.name
    try:
        out = subprocess.run([RUST_BIN, "check", "--json", path],
                              capture_output=True, text=True, check=False)
        obj = json.loads(out.stdout)
    finally:
        os.unlink(path)
    if obj.get("parsed", True):
        return False, None, None
    diags = obj.get("diags") or []
    if not diags:
        return True, None, None
    return True, diags[0].get("code"), diags[0].get("msg")


def main() -> int:
    if not os.path.exists(RUST_BIN):
        print(f"rust binary not found: {RUST_BIN} (build it, or set AITNA_RUST_BIN) — skipping")
        return 0

    fails = []

    def check_rule(tag: str, cases):
        for name, src, expected in cases:
            py_ok, py_msg = py_reject(src)
            rust_ok, rust_code, rust_msg = rust_check(src)
            if not py_ok or py_msg != expected:
                fails.append(f"[PY {tag}]   {name}: got {py_msg!r}, want {expected!r}")
            if not rust_ok or rust_code != "E-PARSE" or rust_msg != expected:
                fails.append(f"[RUST {tag}] {name}: got code={rust_code!r} msg={rust_msg!r}, "
                             f"want code='E-PARSE' msg={expected!r}")
            if py_ok and rust_ok and py_msg != rust_msg:
                fails.append(f"[XLANG {tag}] {name}: py={py_msg!r} != rust={rust_msg!r}")

    check_rule("JUXT", JUXTAPOSED)
    check_rule("APPLIED", APPLIED_VALUE)
    check_rule("EXPONENT", EXPONENT)
    check_rule("DOF", DOF)
    check_rule("MISPLACED", MISPLACED)

    for name, src in EXCLUSIONS:
        py_ok, py_msg = py_reject(src)
        rust_ok, rust_code, rust_msg = rust_check(src)
        for msg, label in ((PAREN_MSG, "juxtaposition"), (APPLIED_MSG, "applied-value")):
            if py_ok and msg in (py_msg or ""):
                fails.append(f"[PY excl]   {name}: wrongly got the {label} message: {py_msg!r}")
            if rust_ok and msg in (rust_msg or ""):
                fails.append(f"[RUST excl] {name}: wrongly got the {label} message: {rust_msg!r}")

    n_j, n_a, n_e = len(JUXTAPOSED), len(APPLIED_VALUE) + len(EXPONENT) + len(DOF) + len(MISPLACED), len(EXCLUSIONS)
    if fails:
        print(f"=== JUXTAPOSITION/APPLIED-VALUE PARITY: {len(fails)} failure(s) "
              f"(of {n_j} juxtaposed + {n_a} applied-value, exponent and DOF messages + "
              f"{n_e} exclusions checked) ===")
        for f in fails:
            print(f"  {f}")
        return 1

    print(f"=== JUXTAPOSITION/APPLIED-VALUE PARITY: {n_j}/{n_j} + {n_a}/{n_a} messages "
          f"byte-identical (Python parser_postfreeze == Rust parser.rs); "
          f"{n_e}/{n_e} exclusions clean ===")
    return 0


if __name__ == "__main__":
    sys.exit(main())
