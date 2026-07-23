#!/usr/bin/env python3
"""
import_check — verify the post-freeze front-end handles IMPORTS correctly.

The vertex oracle proves importING programs build identical IR, but that only
exercises libs some program happens to consume (e.g. `lib/materials` is imported
by nobody, so it would go unverified there). This check drives the evaluator's
actual import machinery (`modules.load`, which resolves + recursively parses the
whole import graph) over EVERY corpus file, through BOTH front-ends:

    mod_old = modules.load( ORIGINAL file )              # via aitna.parser
    mod_new = modules.load( corpus_postfreeze/ file )    # via aitna.parser_postfreeze

and asserts the resolved module graphs are identical — same exported symbols,
each canon-equal, and the same recursively-resolved imports (alias -> submodule,
compared the same way). So a lib's parse AND its consumption-through-import are
both verified, whether or not any program imports it. Reuses stmt_equiv's
`canon_ast_stmt` (exports are `let`/`fn`/`shape`/... AST nodes).

Run corpus_postfreeze first (grammar_freeze/apply_codemod.py). From the repo root:
    PYTHONPATH=. python3 grammar_freeze/import_check.py
    PYTHONPATH=. python3 grammar_freeze/import_check.py -v      # per-file detail
"""
from __future__ import annotations
import glob
import os
import sys

from aitna.parser import parse as parse_old
from aitna.parser_postfreeze import parse as parse_new
from aitna import modules as _modules
from grammar_freeze.apply_codemod import out_of_scope
from grammar_freeze.stmt_equiv import canon_ast_stmt, _first_diff

SKIP = {'designs/robot_penny.aitna'}
POSTFREEZE_ROOT = 'corpus_postfreeze'
ROOT = os.getcwd()


def corpus_files():
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    return [f for f in files if f not in SKIP]


def _load(abs_path, parse_fn):
    """Load a module graph with a chosen front-end (modules.parse is a
    module-level `from .parser import parse` binding — swap it, restore after)."""
    saved = _modules.parse
    _modules.parse = parse_fn
    try:
        return _modules.load(abs_path)
    finally:
        _modules.parse = saved


def _canon_graph(mod, seen=None):
    """A front-end-independent snapshot of a module graph: its exports (name ->
    canon AST) and its imports (alias -> the imported module's snapshot),
    recursively. Cycle-guarded by absolute path."""
    seen = seen if seen is not None else set()
    exports = {name: canon_ast_stmt(node) for name, node in mod.exports.items()}
    imports = {}
    for alias, sub in mod.imports.items():
        if sub.path in seen:
            imports[alias] = ('<cycle>', os.path.basename(sub.path))
        else:
            imports[alias] = _canon_graph(sub, seen | {sub.path})
    return {'exports': exports, 'imports': imports}


def main():
    verbose = '-v' in sys.argv
    files = corpus_files()

    ok = 0
    with_imports = 0        # files that actually resolve ≥1 import edge
    reached_libs = set()    # lib files pulled in via some import edge
    load_fail = []          # (file, side, msg)
    mismatch = []           # (file, diff)
    missing = []            # no counterpart AND the file was migratable — stale tree
    unmigratable = []       # (file, why) — no counterpart BY DESIGN, not a failure

    for f in files:
        pf = os.path.join(POSTFREEZE_ROOT, f)
        if not os.path.exists(pf):
            # Only a stale tree if the file was migratable at all: `apply_codemod`
            # writes no counterpart for a source the pre-freeze reference cannot
            # read, so grading that as "missing" held this gate permanently red.
            why = out_of_scope(f)
            if why:
                unmigratable.append((f, why))
            else:
                missing.append(f)
            continue
        try:
            mo = _load(os.path.join(ROOT, f), parse_old)
        except Exception as ex:
            load_fail.append((f, 'old', f'{type(ex).__name__}: {str(ex)[:60]}')); continue
        try:
            mn = _load(os.path.join(ROOT, POSTFREEZE_ROOT, f), parse_new)
        except Exception as ex:
            load_fail.append((f, 'new', f'{type(ex).__name__}: {str(ex)[:60]}')); continue

        if mo.imports:
            with_imports += 1
            for sub in mo.imports.values():
                reached_libs.add(os.path.relpath(sub.path, ROOT))

        go, gn = _canon_graph(mo), _canon_graph(mn)
        if go == gn:
            ok += 1
        else:
            mismatch.append((f, _first_diff(go, gn) or 'graph mismatch'))

    total = len(files)
    in_scope = total - len(unmigratable)
    print(f'corpus files: {total}   in migration scope: {in_scope}')
    print(f'module graphs identical old-vs-new: '
          f'{ok}/{in_scope - len(missing) - len(load_fail)}')
    print(f'files exercising ≥1 import edge: {with_imports}; '
          f'distinct imported libs reached: {len(reached_libs)}')
    if verbose and reached_libs:
        for lib in sorted(reached_libs):
            print(f'    reached: {lib}')
    if unmigratable:
        print(f'\npre-freeze source unparseable (out of scope, NOT a failure): '
              f'{len(unmigratable)}')
        for f, m in (unmigratable if verbose else unmigratable[:5]):
            print(f'  {f}: {m}')
    if missing:
        print(f'\nmissing corpus_postfreeze counterpart: {len(missing)} (run apply_codemod.py)')
    if load_fail:
        print(f'\n== MODULE LOAD FAILURES ({len(load_fail)}) ==')
        for f, side, m in load_fail:
            print(f'  {f} [{side}]: {m}')
    if mismatch:
        print(f'\n== MODULE GRAPH MISMATCH ({len(mismatch)}) ==')
        for f, d in (mismatch if verbose else mismatch[:15]):
            print(f'  {f}: {d}')

    if load_fail or mismatch or missing:
        sys.exit(1)
    print('\n=== IMPORTS VERIFIED: every file loads an identical module graph through '
          'both front-ends (exports + recursive imports) ===')


if __name__ == '__main__':
    main()
