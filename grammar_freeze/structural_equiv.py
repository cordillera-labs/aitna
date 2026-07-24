#!/usr/bin/env python3
"""
structural_equiv — PEG-tree <-> AST structural-equivalence oracle.

The coverage oracle (oracle.py) proves the frozen grammar ACCEPTS the migrated
corpus, but the re-emitter and the token-PEG are both authored to the same spec
— they could share a blind spot (e.g. agree on a WRONG precedence) and the
coverage oracle would stay green. This closes that gap using the pre-freeze
`aitna.parser` AST as an INDEPENDENT third party:

    for every EXPRESSION node E in the corpus AST:
        src   = emit_postfreeze.emit(E)          # re-emit E as post-freeze source
        peg   = grammar_peg.parse_expr(src)      # parse it with the frozen grammar
        assert canon(E) == canon(peg)            # same STRUCTURE?

The `canon` normalization lives in `grammar_freeze.ast_canon` (shared with the
statement gate, `fuzz_equiv`, and `canon_completeness`); this file is only the
expression-corpus walk + diff report around it.

RETIREMENT: this GATE is subsumed by `same_source_equiv --strict` (lossless
three-way RD/PEG/Rust, strictly stronger than this canon-collapsed pairwise
check) and is slated to lose its `__main__` at the S4 flip. The canon it used to
define was extracted to `ast_canon.py` first precisely so that retirement is a
leaf deletion — see TECH_DEBT, "S3 BLOCKER … canon-extraction refactor".

Run:  python3 -m grammar_freeze.structural_equiv
      python3 -m grammar_freeze.structural_equiv -v   # list mismatches in full
"""
from __future__ import annotations
import glob
import sys

from aitna.parser import parse as pre_parse
from aitna import ast as A
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze.ast_canon import canon_ast, canon_peg, SKIP

# expression node types we test standalone. Block parses as a closure when
# emitted bare (`{…}`), so it is tested via its owning Closure, not as a root;
# ChoiceSet is a param-domain form, not a p_expr production.
EXPR_TYPES = (A.Num, A.Name, A.Str, A.VecLit, A.ListLit, A.Range, A.Call, A.Pipe,
              A.Unary, A.At, A.Subscript, A.FieldAcc, A.EmptyLit, A.Closure)


# ------------------------------------------------------------ walk & check
def _walk_exprs(n, out):
    if isinstance(n, EXPR_TYPES):
        out.append(n)
    for f in getattr(n, '__dataclass_fields__', {}):
        v = getattr(n, f)
        if isinstance(v, A.Node):
            _walk_exprs(v, out)
        elif isinstance(v, list):
            for x in v:
                if isinstance(x, A.Node):
                    _walk_exprs(x, out)
        elif isinstance(v, dict):
            for x in v.values():
                if isinstance(x, A.Node):
                    _walk_exprs(x, out)


def main():
    verbose = '-v' in sys.argv
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    files = [f for f in files if f not in SKIP]

    tested = 0
    mismatches = []          # (file, type, src, ca, cp)
    errors = []              # (file, type, src, err)
    for f in files:
        try:
            prog = pre_parse(open(f).read())
        except Exception:
            continue
        exprs = []
        for s in prog:
            _walk_exprs(s, exprs)
        for e in exprs:
            try:
                src = E.emit(e)
            except Exception as ex:
                errors.append((f, type(e).__name__, '<emit>', f'{type(ex).__name__}: {ex}')); continue
            try:
                peg = G.parse_expr(src)
            except SyntaxError as ex:
                errors.append((f, type(e).__name__, src, f'PEG: {ex}')); continue
            try:
                ca, cp = canon_ast(e), canon_peg(peg)
            except Exception as ex:
                errors.append((f, type(e).__name__, src, f'canon: {type(ex).__name__}: {ex}')); continue
            tested += 1
            if ca != cp:
                mismatches.append((f, type(e).__name__, src, ca, cp))

    print(f'=== PEG-tree <-> AST structural equivalence ===')
    print(f'  expressions tested: {tested}   mismatches: {len(mismatches)}   errors: {len(errors)}')

    # group errors/mismatches by a short signature
    def show(items, label, fmt):
        if not items:
            return
        print(f'\n  --- {label} ({len(items)}) ---')
        seen = {}
        for it in items:
            key = fmt(it)
            seen.setdefault(key, []).append(it)
        for key, group in sorted(seen.items(), key=lambda x: -len(x[1])):
            ex = group[0]
            print(f'  [{len(group):3}] {key}')
            if verbose:
                print(f'        e.g. {ex[0]}  src={ex[2]!r}')
                if len(ex) == 5:
                    print(f'        ast={ex[3]}')
                    print(f'        peg={ex[4]}')

    show(errors, 'ERRORS', lambda it: f'{it[1]}: {it[3][:80]}')
    show(mismatches, 'MISMATCHES', lambda it: f'{it[1]}: {it[2][:70]}')

    ok = not mismatches and not errors
    print(f'\n=== {"ALL EQUIVALENT" if ok else "DIVERGENCE FOUND"}: '
          f'{tested} exprs, {len(mismatches)} mismatch, {len(errors)} error ===')
    return 0 if ok else 1


if __name__ == '__main__':
    sys.exit(main())
