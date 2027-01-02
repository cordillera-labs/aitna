#!/usr/bin/env python3
"""
oracle — the corpus->PEG grammar-coverage oracle (GRAMMAR_SPEC §9).

For every corpus `.aitna` file: the frozen-grammar token-PEG (grammar_peg) MUST
accept the source directly. (Since the S4 corpus flip the corpus IS post-freeze;
the old route — pre-freeze parse -> `emit_postfreeze` re-emit -> PEG — retired
with the flip, so the oracle now grades the exact bytes every other front end
reads.)

Plus a NEGATIVES list of post-freeze strings the frozen grammar must REJECT
(the silent-error classes the freeze kills) and the BOUNDARY tier-2 cases the
grammar must permissive-parse while the shared checker rejects them. Prints
coverage + every false reject (the worklist for growing the PEG) / false accept.

This is the CHEAP grammar-coverage oracle. It does NOT check semantics — the
cross-language differentials (`ir_equiv`, `diag_surface`, `same_source_equiv`)
own that.

Run:  python3 -m grammar_freeze.oracle
      python3 -m grammar_freeze.oracle -v      # show a parsed sample
"""
from __future__ import annotations
import glob
import sys

from aitna.checker import check_text
from grammar_freeze import grammar_peg as G
from grammar_freeze.corpus import tested

# post-freeze strings the frozen grammar must REJECT (the freeze's silent-error
# classes + a few structural negatives). Each is a full toplevel program.
NEGATIVES = [
    ('spaced call paren',      'p = cyl (0.3, 0.2)'),          # f (x) not a call; two primaries
    ('chained compare',        'w = 0.1 < r < 0.5'),           # non-associative cmp
    ('bare 1..2..3 residual',  'd = animate j over 0..1 - 2..3'),  # blind-greedy leftover ..
    ('rate spaced reparse',    'a = 1\nanimate j rate: base - trim'),  # rate=base, stray - trim
    ('empty spaced sort',      'p = f(empty Solid)'),          # F12: must be empty(Solid)
    ('juxtaposed call',        'p = cyl 0.3 0.2'),             # juxtaposition retired
    ('dof default =',          'joint k = hinge a -> t: angle in 0..1 = 0.2'),  # rest: not =
    ('cross-line absorb',      'part p = cyl(0.05)\nstub = 2'),  # must be 2 stmts, not absorbed
    # A bare top-level expression: the frozen grammar has NO top-level ExprStmt
    # (p_toplevel accepts only import/fn/let/shape_def/`NAME = expr`), so a naked
    # expression is a parse REJECT. The PRE-FREEZE Python reference parser still
    # ACCEPTS it as an ExprStmt and infers it — a deliberate outlier the freeze
    # dropped. Do NOT "restore" a bare-expr toplevel in the Rust/PEG front end to
    # chase the reference; this negative pins the frozen contract.
    ('bare top-level expr',    'cube(1)'),
    # §1.6 policy: a blank line between two physical lines defeats cond-3
    # continuation, even when the next line starts with a leading operator —
    # there are no retroactive joins across a gap. Uses a set operator (∖) so
    # the carve-out is pinned for the SAME operator family whose line-initial
    # continuation cond-3 itself covers (see 'lead_continuation_setops' in
    # grammar_freeze/same_source_equiv.py) — the fix that makes cond-3 accept
    # a leading ∖ must not also make a blank line stop terminating the
    # statement first.
    ('blank line defeats cond-3', 's = shape {\n  let a: Solid = cube(1)\n\n    ∖ sphere(0.4)\n  part p = a\n}'),
    # §3.6: a postfix angle unit glues to a NUM or to a grouping, and to nothing else
    ('spaced unit on a number',   'd = 0.25 ◌'),
    ('spaced unit on a grouping', 'd = (1/7) ◌'),
    ('unit on a name',            'd = frac◌'),
    ('unit on a call',            'd = cos(1)°'),
    ('unit on a vector',          'd = (1, 2)°'),
    ('two units',                 'd = 45°°'),
    ('unit with no operand',      'd = ◌0.25'),
    ('arguments after a unit',    'd = 45°(3)'),
    ('the inner form of a library import', 'import "std:threads" as t'),
    ('a library import with no name',      'import std as t'),
    ('a boolean call of one value',    'p = union(cube(1))'),
    ('a boolean call of a list',       'p = union([cube(1), sphere(1)])'),
    ('a boolean call with a name',     'p = union(cube(1), sphere(1), k: 0.1)'),
    ('a sign after a piped boolean',   'p = cube(1) |> difference(sphere(1)) ∪ cube(2)'),
    ('a boolean call with a space',    'p = union (cube(1), sphere(1))'),
    ('an infix word',                  'p = cube(1) union sphere(1)'),
    ('an infix word and a grouping',   'p = cube(1) difference (sphere(1))'),
    ('an infix word at a line end',    'p = cube(1) intersect\n  sphere(1)'),
    ('an infix word at a line start',  'p = cube(1)\n  union sphere(1)'),
    ('a prefix word',                  'd = boundary quad(1)'),
    ('a prefix word and a grouping',   'd = boundary (quad(1))'),
    ('a boundary of two values',       'd = boundary(quad(1), quad(2))'),
    # §3.6: a prefix minus glues to its operand
    ('spaced prefix minus',            'd = - 0.25'),
    ('spaced minus after an operator', 'd = 2 * - (1 + 2)'),
    ('spaced second minus',            'd = a - - b'),
    ('spaced minus after `result`',    'p = map(count: 2) of { i -> result - x }'),
    ('clip with no =',         's = shape {\n  clip w { animate j once }\n}'),
    ('empty clip',             's = shape {\n  clip w = {\n  }\n}'),
    ('clip with a let',        's = shape {\n  clip w = {\n    animate j once\n    let a = 1\n  }\n}'),
    ('sequence with no list',  's = shape {\n  clip w = { animate j once }\n  sequence q = w\n}'),
    ('empty sequence',         's = shape {\n  sequence q = []\n}'),
    ('sequence of an animate', 's = shape {\n  sequence q = [animate j once]\n}'),
    ('rangeset with no list',     's = shape {\n  rangeset q = j\n}'),
    ('another word for it',    's = shape {\n  motion q = [j]\n}'),
    ('empty rangeset',            's = shape {\n  rangeset q = []\n}'),
    ('a dot with no name',     's = shape {\n  rangeset q = [a.]\n}'),
    ('rangeset of a number',      's = shape {\n  rangeset q = [1]\n}'),
    ('loadout with no list',      's = shape {\n  loadout q = j\n}'),
    ('another word for a loadout', 's = shape {\n  preset q = [j = 1]\n}'),
    ('clip outside a shape',   'clip w = { animate j once }'),
]

# TIER-2 BOUNDARY cases: the frozen grammar must ACCEPT (permissive parse) AND
# the reference checker must REJECT. This locks the permissive-parse contract —
# were the grammar ever tightened to reject one of these, the RD and GLR twins
# would diverge (a generator can't "prefer the error"). `code` = the expected
# HARD checker code (`None` would be a PENDING case whose semantic reject the
# reference doesn't yet implement — none remain: B1 E-RANGE-CHAIN and F17
# cond-3-word E-BIND are now wired).
BOUNDARY = [
    ('finish needs with:',   'foo = shape {\n  part g = cyl(1)\n  finish g\n}', 'E-FINISH-NOWITH'),
    ('emboss needs depth:',  'foo = shape {\n  part g = cyl(1)\n  emboss g\n}', 'E-RELIEF-NODEPTH'),
    ('B1 bare range chain',  'd = 1..2..3', 'E-RANGE-CHAIN'),
    ('F17 clause-word bind', 'foo = shape {\n  let on = 5\n  part g = cyl(1)\n}', 'E-BIND'),
    ('callable head name',   'fn cube(r: Distance): Solid = sphere(r)', 'E-SHADOW-HEAD'),
    ('unit in a divisor',    'd = 1/7◌', 'E-UNIT-DIV'),
]


def check_boundary():
    """(name, ok, detail) per boundary case: grammar must accept; a coded case
    must also be checker-rejected with that code; a PENDING case asserts only the
    grammar-accept contract and reports the reference's current disposition."""
    out = []
    for name, src, code in BOUNDARY:
        try:
            G.parse(src)
        except SyntaxError as e:
            out.append((name, False, f'grammar REJECTED (permissive-parse contract violated): {e}'))
            continue
        r = check_text(src)
        rej = sorted({d.code for d in r.errors})
        if code is None:
            note = f'checker rejects {rej}' if not r.valid else 'checker ACCEPTS — gap'
            out.append((name, True, f'grammar accepts; checker-reject PENDING ({note})'))
        elif not r.valid and code in rej:
            out.append((name, True, f'grammar accepts + checker {code}'))
        else:
            out.append((name, False, f'expected checker {code}, got valid={r.valid} codes={rej}'))
    return out


def check_positive(path):
    """Return (ok, detail). ok=True if the frozen grammar accepts the source."""
    src = open(path).read()
    try:
        G.parse(src)
        return (True, src)
    except SyntaxError as e:
        return (False, f'PEG reject: {e}')


def main():
    verbose = '-v' in sys.argv
    files = tested(sorted(glob.glob('aitna/**/*.aitna', recursive=True)))

    accepted, rejected = [], []
    for f in files:
        ok, detail = check_positive(f)
        if ok:
            accepted.append(f)
        else:
            rejected.append((f, detail))

    print(f'=== POSITIVES (corpus must parse) ===')
    print(f'  files: {len(files)}   accepted: {len(accepted)}   '
          f'rejected: {len(rejected)}')
    for f, d in rejected:
        print(f'\n  [FALSE REJECT] {f}\n    {d}')

    print(f'\n=== NEGATIVES (frozen grammar must reject) ===')
    neg_ok = 0
    for name, src in NEGATIVES:
        try:
            G.parse(src)
            print(f'  [FALSE ACCEPT] {name}: {src!r}')
        except SyntaxError:
            neg_ok += 1
    print(f'  {neg_ok}/{len(NEGATIVES)} correctly rejected')

    print(f'\n=== BOUNDARY (grammar accepts + checker rejects — permissive-parse contract) ===')
    bnd = check_boundary()
    bnd_ok = 0
    for name, ok, detail in bnd:
        bnd_ok += ok
        print(f'  [{"ok " if ok else "FAIL"}] {name}: {detail}')

    if verbose and accepted:
        print(f'\n=== parsed sample: {accepted[0]} ===')
        print(check_positive(accepted[0])[1])

    cov = len(accepted) / max(1, len(files)) * 100
    print(f'\n=== COVERAGE: {len(accepted)}/{len(files)} '
          f'corpus files accept ({cov:.1f}%);  '
          f'{neg_ok}/{len(NEGATIVES)} negatives reject;  '
          f'{bnd_ok}/{len(bnd)} boundary ===')
    return 0 if not rejected and neg_ok == len(NEGATIVES) and bnd_ok == len(bnd) else 1


if __name__ == '__main__':
    sys.exit(main())
