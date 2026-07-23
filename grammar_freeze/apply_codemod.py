#!/usr/bin/env python3
"""
apply_codemod — materialize the post-freeze migration of the whole corpus.

The oracles (`oracle`, `structural_equiv`, `stmt_equiv`, `comment_preserve`) all
run the migration IN MEMORY (`pre_parse -> emit -> grammar_peg`). This driver
writes it to DISK, into a parallel `corpus_postfreeze/` tree that mirrors the
source layout, so:

  * the migrated post-freeze source can be eyeballed / diffed by a human;
  * the on-disk artifact is re-verified independently of the in-memory run
    (a file that round-trips in memory but is mangled on write is caught here);
  * it is the corpus the MIGRATED (post-freeze) parser will consume for the
    cross-front-end vertex oracle (build-original vs build-migrated), the one
    agreement check the same-parser oracles provably cannot give (see README).

Per corpus `.aitna` file:
    pre_parse(original)  ->  emit_program_with_comments  ->  write to disk
    re-read from disk     ->  grammar_peg MUST accept
                          ->  canon(grammar_peg tree) == canon(original AST)
                             per top-level statement  (tree-identical migration)

Run from the repo root:
    PYTHONPATH=. python3 grammar_freeze/apply_codemod.py            # write + verify
    PYTHONPATH=. python3 grammar_freeze/apply_codemod.py --check    # verify only, no write
    PYTHONPATH=. python3 grammar_freeze/apply_codemod.py --out DIR  # target dir (default corpus_postfreeze)
"""
from __future__ import annotations
import glob
import os
import sys

from aitna.parser import parse as pre_parse
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze.stmt_equiv import canon_ast_stmt, canon_peg_stmt, _first_diff

# Same corpus discovery + exclusion as oracle.py / stmt_equiv.py.
SKIP = {'designs/robot_penny.aitna'}


def corpus_files():
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    return [f for f in files if f not in SKIP]


def migrate_one(path: str):
    """(post_freeze_src, ast) for a file, or raises. Comment-preserving."""
    src = open(path).read()
    ast = pre_parse(src)          # pre-freeze AST is the ground truth
    out = E.emit_program_with_comments(ast, src)
    return out, ast


def out_of_scope(path: str) -> str | None:
    """Why `path` has no `corpus_postfreeze/` counterpart BY DESIGN, else None.

    The codemod's input is the PRE-freeze AST, so a file the pre-freeze reference
    cannot read is not migratable and this driver deliberately writes nothing for
    it — today the 28 `#`-commented probes under `aitna/eval/programs/` (plus
    `sample_probe.aitna`, which fails pre-freeze for an unrelated reason).

    THE SINGLE SOURCE OF TRUTH for that rule. Every gate that consumes
    `corpus_postfreeze/` must ask here rather than read an absent file as a stale
    snapshot: `import_check` and `migrate_check` both counted these as "missing
    counterpart (run apply_codemod.py)" and so stayed RED however recently the
    tree had been regenerated — advice that could never work, since running the
    codemod is exactly what declines to write them."""
    try:
        migrate_one(path)
    except Exception as ex:  # noqa: BLE001 — any pre-freeze failure means unmigratable
        return f'{type(ex).__name__}: {str(ex)[:70]}'
    return None


def verify_on_disk(disk_path: str, ast) -> list:
    """Re-read the migrated file from DISK and prove it is a faithful migration
    of `ast`. Returns a list of (kind, detail) problems; empty == clean."""
    problems = []
    text = open(disk_path).read()
    try:
        peg = G.parse(text)
    except SyntaxError as ex:
        return [('peg-reject', str(ex))]
    if len(peg) != len(ast):
        return [('align', f'{len(ast)} AST stmts vs {len(peg)} on-disk stmts')]
    for idx, (a, p) in enumerate(zip(ast, peg)):
        try:
            ca, cp = canon_ast_stmt(a), canon_peg_stmt(p)
        except NotImplementedError as ex:
            problems.append((f'stmt[{idx}]', f'canon: {ex}')); continue
        if ca != cp:
            problems.append((f'stmt[{idx}]', _first_diff(ca, cp) or 'canon mismatch'))
    return problems


def main():
    check_only = '--check' in sys.argv
    out_root = 'corpus_postfreeze'
    if '--out' in sys.argv:
        out_root = sys.argv[sys.argv.index('--out') + 1]

    files = corpus_files()
    written = 0
    clean = 0
    emit_errs = []     # (file, msg)
    verify_errs = []    # (file, [(kind, detail)])

    for f in files:
        try:
            out_src, ast = migrate_one(f)
        except Exception as ex:
            # A file the pre-freeze parser itself rejects is out of scope for the
            # migration (nothing to re-emit); report, don't crash.
            emit_errs.append((f, f'{type(ex).__name__}: {str(ex)[:80]}'))
            continue

        disk_path = os.path.join(out_root, f)
        if not check_only:
            os.makedirs(os.path.dirname(disk_path), exist_ok=True)
            with open(disk_path, 'w') as fh:
                fh.write(out_src)
            written += 1
        else:
            # verify against a temp render of the same bytes without writing the tree
            disk_path = None

        # verify: read back from disk (write path) or verify the emitted string (check path)
        if disk_path and os.path.exists(disk_path):
            problems = verify_on_disk(disk_path, ast)
        else:
            # --check: verify the in-memory bytes exactly as they'd be written
            tmp = os.path.join(out_root, '.__check__.aitna')
            os.makedirs(out_root, exist_ok=True)
            with open(tmp, 'w') as fh:
                fh.write(out_src)
            problems = verify_on_disk(tmp, ast)
            os.remove(tmp)

        if problems:
            verify_errs.append((f, problems))
        else:
            clean += 1

    total = len(files)
    print(f'corpus files: {total}  ({len(emit_errs)} not pre-freeze parseable, skipped)')
    if not check_only:
        print(f'written to {out_root}/: {written}')
    print(f'faithful on-disk migrations: {clean}/{written or (total - len(emit_errs))}')

    if emit_errs:
        print('\n-- pre-freeze parse/emit failures (out of migration scope) --')
        for f, m in emit_errs:
            print(f'  {f}: {m}')

    if verify_errs:
        print('\n== MIGRATION NOT FAITHFUL ==')
        for f, probs in verify_errs:
            print(f'  {f}:')
            for kind, detail in probs:
                print(f'      {kind}: {detail}')
        sys.exit(1)

    print('\n=== ALL MIGRATIONS FAITHFUL (grammar accepts + tree-identical to source AST) ===')


if __name__ == '__main__':
    main()
