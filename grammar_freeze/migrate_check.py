#!/usr/bin/env python3
"""
migrate_check — the parser-migration gate.

Drives the in-place migration of `aitna.parser` / `aitna.lexer` to the
post-freeze grammar. For every corpus file it compares two REAL ASTs from two
DIFFERENT front-ends:

    parse_old = aitna.parser_prefreeze.parse( ORIGINAL pre-freeze source )
    parse_new = aitna.parser          .parse( corpus_postfreeze/<same file> )

and asserts they canonicalize equal per top-level statement (reusing
stmt_equiv's `canon_ast_stmt`, since both are `aitna.ast` trees). This is the
AST-level agreement between the pre-freeze and post-freeze front-ends — the
prerequisite for the geometry-level vertex oracle (which then only has to diff
`compile_ir(parse_old)` vs `compile_ir(parse_new)`).

While `aitna.parser` is mid-migration this starts RED (e.g. the lexer rejects
`#` comments) and turns green construct-by-construct — it IS the migration
worklist. Run corpus_postfreeze first (grammar_freeze/apply_codemod.py).

Run from the repo root:
    PYTHONPATH=. python3 grammar_freeze/migrate_check.py
    PYTHONPATH=. python3 grammar_freeze/migrate_check.py -v     # first divergence per file
    PYTHONPATH=. python3 grammar_freeze/migrate_check.py --only substr
"""
from __future__ import annotations
import glob
import os
import sys

from aitna.parser import parse as parse_old               # pre-freeze, live, untouched
from aitna.parser_postfreeze import parse as parse_new     # the migrating front-end
from grammar_freeze.apply_codemod import out_of_scope
from grammar_freeze.stmt_equiv import canon_ast_stmt, _first_diff

SKIP = {'designs/robot_penny.aitna'}
POSTFREEZE_ROOT = 'corpus_postfreeze'


def corpus_files():
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    return [f for f in files if f not in SKIP]


def main():
    verbose = '-v' in sys.argv
    only = None
    if '--only' in sys.argv:
        only = sys.argv[sys.argv.index('--only') + 1]

    files = corpus_files()
    if only:
        files = [f for f in files if only in f]

    ok = 0
    old_fail = []      # (file, msg)  — pre-freeze source unparseable (out of scope)
    new_fail = []      # (file, msg)  — post-freeze parser rejected the migrated source
    mismatch = []      # (file, idx, diff)
    missing = []       # (file)       — no corpus_postfreeze counterpart

    for f in files:
        pf = os.path.join(POSTFREEZE_ROOT, f)
        if not os.path.exists(pf):
            # An absent counterpart is only a STALE TREE if the file was
            # migratable in the first place. `apply_codemod` refuses to write one
            # for a source the pre-freeze reference cannot read, so grading that
            # as "missing" made the gate permanently red and told the reader to
            # re-run the very tool that declines to produce the file.
            why = out_of_scope(f)
            if why:
                old_fail.append((f, why))
            else:
                missing.append(f)
            continue
        try:
            old = parse_old(open(f).read())
        except Exception as ex:
            old_fail.append((f, f'{type(ex).__name__}: {str(ex)[:70]}')); continue
        try:
            new = parse_new(open(pf).read())
        except Exception as ex:
            new_fail.append((f, f'{type(ex).__name__}: {str(ex)[:70]}')); continue
        if len(old) != len(new):
            mismatch.append((f, -1, f'{len(old)} old stmts vs {len(new)} new stmts')); continue
        file_ok = True
        for idx, (a, b) in enumerate(zip(old, new)):
            if canon_ast_stmt(a) != canon_ast_stmt(b):
                mismatch.append((f, idx, _first_diff(canon_ast_stmt(a), canon_ast_stmt(b)) or 'mismatch'))
                file_ok = False
                break
        if file_ok:
            ok += 1

    total = len(files)
    in_scope = total - len(old_fail)
    print(f'corpus files: {total}   in migration scope: {in_scope}')
    print(f'AST-identical old-vs-new: {ok}/{in_scope}')
    if missing:
        print(f'\nmissing corpus_postfreeze counterpart: {len(missing)} (run apply_codemod.py)')
    if old_fail:
        print(f'\npre-freeze source unparseable (out of scope, NOT a failure): {len(old_fail)}')
        for f, m in (old_fail if verbose else old_fail[:5]):
            print(f'  {f}: {m}')
    if new_fail:
        print(f'\n== POST-FREEZE PARSER REJECTED ({len(new_fail)}) ==')
        for f, m in (new_fail if verbose else new_fail[:15]):
            print(f'  {f}: {m}')
    if mismatch:
        print(f'\n== AST MISMATCH ({len(mismatch)}) ==')
        for f, idx, d in (mismatch if verbose else mismatch[:15]):
            print(f'  {f} stmt[{idx}]: {d}')

    if new_fail or mismatch or missing:
        sys.exit(1)
    print('\n=== MIGRATION COMPLETE: every migrated file parses AST-identical to the pre-freeze source ===')


if __name__ == '__main__':
    main()
