#!/usr/bin/env python3
"""
oracle — the codemod->PEG grammar-coverage oracle (GRAMMAR_SPEC §9).

For every corpus `.aitna` file:
    pre-freeze parse (aitna.parser)  ->  re-emit post-freeze (emit_postfreeze)
    ->  the frozen-grammar token-PEG (grammar_peg) MUST accept.

Plus a NEGATIVES list of post-freeze strings the frozen grammar must REJECT
(the silent-error classes the freeze kills). Prints coverage + every false
reject (the worklist for growing the PEG) / false accept.

This is the CHEAP grammar-coverage oracle. It does NOT check semantics — that
is the separate vertex-hash oracle (build migrated source, diff geometry), a
follow-on that needs Blender.

Run:  python3 -m scripts.grammar_freeze.oracle
      python3 -m scripts.grammar_freeze.oracle -v      # show a re-emit sample
"""
from __future__ import annotations
import glob
import sys

from aitna.parser import parse as pre_parse
from scripts.grammar_freeze import emit_postfreeze as E
from scripts.grammar_freeze import grammar_peg as G

# pre-freeze files the corpus baseline already excludes (memory: robot_penny uses
# the retired `spin of tire` form; it does not parse pre-freeze either).
SKIP = {'designs/robot_penny.aitna'}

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
]


def check_positive(path):
    """Return (ok, detail). ok=True if pre-parse -> re-emit -> PEG-accept."""
    src = open(path).read()
    try:
        prog = pre_parse(src)
    except Exception as e:
        return (None, f'pre-parse fail: {type(e).__name__}: {e}')
    try:
        emitted = E.emit_program(prog)
    except Exception as e:
        return (False, f're-emit fail: {type(e).__name__}: {e}')
    try:
        G.parse(emitted)
        return (True, emitted)
    except SyntaxError as e:
        return (False, f'PEG reject: {e}\n    --- re-emit ---\n' +
                '\n'.join('    ' + ln for ln in emitted.splitlines()))


def main():
    verbose = '-v' in sys.argv
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    files = [f for f in files if f not in SKIP]

    accepted, rejected, skipped = [], [], []
    for f in files:
        ok, detail = check_positive(f)
        if ok is None:
            skipped.append((f, detail))
        elif ok:
            accepted.append(f)
        else:
            rejected.append((f, detail))

    print(f'=== POSITIVES (corpus must parse) ===')
    print(f'  files: {len(files)}   accepted: {len(accepted)}   '
          f'rejected: {len(rejected)}   pre-parse-skipped: {len(skipped)}')
    for f, d in rejected:
        print(f'\n  [FALSE REJECT] {f}\n    {d}')
    for f, d in skipped:
        print(f'  [skip] {f} — {d}')

    print(f'\n=== NEGATIVES (frozen grammar must reject) ===')
    neg_ok = 0
    for name, src in NEGATIVES:
        try:
            G.parse(src)
            print(f'  [FALSE ACCEPT] {name}: {src!r}')
        except SyntaxError:
            neg_ok += 1
    print(f'  {neg_ok}/{len(NEGATIVES)} correctly rejected')

    if verbose and accepted:
        print(f'\n=== re-emit sample: {accepted[0]} ===')
        print(check_positive(accepted[0])[1])

    cov = len(accepted) / max(1, len(files) - len(skipped)) * 100
    print(f'\n=== COVERAGE: {len(accepted)}/{len(files) - len(skipped)} '
          f'parseable files accept ({cov:.1f}%);  '
          f'{neg_ok}/{len(NEGATIVES)} negatives reject ===')
    return 0 if not rejected and neg_ok == len(NEGATIVES) else 1


if __name__ == '__main__':
    sys.exit(main())
