#!/usr/bin/env python3
"""
stmt_equiv — whole-program STATEMENT-level structural-equivalence oracle.

structural_equiv.py proves every EXPRESSION re-emits into the same structure the
independent pre-freeze AST holds. This lifts that guard to the STATEMENT level:
a precedence/greed/clause-binding bug that lives at statement scope (does a
`with:` land in finish's material slot? does joint's `to:`/`by:`/`on` separate
correctly? does an animate `over` range vs. `rate:` bind right?) would not show
up expression-locally. Here we compare the WHOLE program tree:

    prog = pre_parse(file)                 # AST program (list of statements)
    src  = emit_postfreeze.emit_program(prog)
    peg  = grammar_peg.parse(src)          # list of frozen-grammar stmt trees
    for a, p in zip(prog, peg):
        assert canon_ast_stmt(a) == canon_peg_stmt(p)   # same STRUCTURE?

canon recurses into shape bodies, so a divergence anywhere in a shape surfaces.
The statement + expression `canon` (and `_first_diff`) live in
`grammar_freeze.ast_canon`, shared with the expression gate, `fuzz_equiv`, and
`canon_completeness`; this file is only the whole-program walk + report.

RETIREMENT: like structural_equiv, this GATE is subsumed by
`same_source_equiv --strict` and loses its `__main__` at the S4 flip; the canon
was extracted to `ast_canon.py` first so that stays a leaf deletion (see
TECH_DEBT, "S3 BLOCKER … canon-extraction refactor").

Run:  python3 -m grammar_freeze.stmt_equiv
      python3 -m grammar_freeze.stmt_equiv -v    # first divergence path per site
"""
from __future__ import annotations
import glob
import sys

from aitna.parser import parse as pre_parse
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze.ast_canon import canon_ast_stmt, canon_peg_stmt, _first_diff, SKIP


def main():
    verbose = '-v' in sys.argv
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    files = [f for f in files if f not in SKIP]

    tested = 0
    mismatches = []   # (file, idx, kind, diff)
    errors = []       # (file, stage, msg)
    for f in files:
        try:
            prog = pre_parse(open(f).read())
        except Exception:
            continue
        try:
            src = E.emit_program(prog)
        except Exception as ex:
            errors.append((f, 'emit', f'{type(ex).__name__}: {ex}')); continue
        try:
            peg = G.parse(src)
        except SyntaxError as ex:
            errors.append((f, 'peg', str(ex))); continue
        if len(prog) != len(peg):
            errors.append((f, 'align', f'{len(prog)} AST stmts vs {len(peg)} PEG stmts')); continue
        for idx, (a, p) in enumerate(zip(prog, peg)):
            try:
                ca = canon_ast_stmt(a)
                cp = canon_peg_stmt(p)
            except Exception as ex:
                errors.append((f, 'canon', f'{type(ex).__name__}: {ex}')); continue
            tested += 1
            if ca != cp:
                mismatches.append((f, idx, type(a).__name__, _first_diff(ca, cp)))

    print('=== PEG-tree <-> AST STATEMENT structural equivalence ===')
    print(f'  statements tested: {tested}   mismatches: {len(mismatches)}   errors: {len(errors)}')

    if errors:
        print(f'\n  --- ERRORS ({len(errors)}) ---')
        for f, stage, msg in errors[:40]:
            print(f'  [{stage}] {f}: {msg}')
    if mismatches:
        print(f'\n  --- MISMATCHES ({len(mismatches)}) ---')
        seen = {}
        for m in mismatches:
            seen.setdefault(f'{m[2]} {m[3]}', []).append(m)
        for key, group in sorted(seen.items(), key=lambda x: -len(x[1])):
            print(f'  [{len(group):3}] {key}')
            if verbose:
                print(f'        e.g. {group[0][0]} stmt#{group[0][1]}')

    ok = not mismatches and not errors
    print(f'\n=== {"ALL EQUIVALENT" if ok else "DIVERGENCE FOUND"}: '
          f'{tested} stmts, {len(mismatches)} mismatch, {len(errors)} error ===')
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
