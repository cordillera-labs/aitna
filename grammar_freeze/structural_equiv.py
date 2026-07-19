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

`canon` normalizes both representations to a common S-expression (operator-word
aliases -> symbols, Range == `..`-Bin, ratio numbers -> floats, call-clause
spine -> a flat CALL record) so only genuine STRUCTURAL disagreement — a
precedence/associativity/greed mismatch the two might jointly hold — shows up.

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

SKIP = {'designs/robot_penny.aitna'}

# expression node types we test standalone. Block parses as a closure when
# emitted bare (`{…}`), so it is tested via its owning Closure, not as a root;
# ChoiceSet is a param-domain form, not a p_expr production.
EXPR_TYPES = (A.Num, A.Name, A.Str, A.VecLit, A.ListLit, A.Range, A.Call, A.Pipe,
              A.Unary, A.At, A.Subscript, A.FieldAcc, A.EmptyLit, A.Closure)

_WORD_OP = {'union': '∪', 'difference': '∖', 'intersect': '∩'}


def _op(o):
    return _WORD_OP.get(o, o)


def _uop(o):
    return {'neg': '-', 'boundary': '∂'}.get(o, o)


def _numval(s):
    return float(s[:-1]) / 100 if s.endswith('%') else float(s)


# ------------------------------------------------------------ canon(AST)
def canon_ast(n):
    T = type(n).__name__
    if T == 'Num':      return ('num', round(n.val, 9))
    if T == 'Name':     return ('name', n.id)
    if T == 'Str':      return ('str', n.val)
    if T == 'VecLit':   return ('vec', tuple(canon_ast(x) for x in n.items))
    if T == 'ListLit':  return ('list', tuple(canon_ast(x) for x in n.items))
    if T == 'Range':    return ('bin', '..', canon_ast(n.lo), canon_ast(n.hi))
    if T == 'Bin':      return ('bin', _op(n.op), canon_ast(n.left), canon_ast(n.right))
    if T == 'Pipe':     return ('pipe', canon_ast(n.left), canon_ast(n.right))
    if T == 'At':       return ('at', canon_ast(n.base), canon_ast(n.coord))
    if T == 'Unary':    return ('unary', _uop(n.op), canon_ast(n.operand))
    if T == 'FieldAcc': return ('field', canon_ast(n.base), n.name)
    if T == 'Subscript':return ('sub', canon_ast(n.base), canon_ast(n.index))
    if T == 'EmptyLit': return ('empty', n.sort)
    if T == 'Closure':
        # a paramless closure IS its block body (the pre-freeze parser stores a
        # braced value with no `->` as a bare Block; the frozen grammar parses
        # every `{…}` as a closure). Collapse both to the block for comparison.
        if not n.params:
            return canon_ast(n.body)
        return ('closure', tuple(p for p, _ in n.params), canon_ast(n.body))
    if T == 'Block':
        # a zero-local block IS its result expr (the pre-freeze parser stores a
        # single-expr closure body bare; the PEG's block_body always wraps it).
        if not n.stmts:
            return canon_ast(n.result) if n.result is not None else ('block', (), None)
        return ('block', tuple(_canon_ast_local(s) for s in n.stmts),
                canon_ast(n.result) if n.result is not None else None)
    if T == 'Call':     return _canon_ast_call(n)
    raise NotImplementedError(f'canon_ast: {T}')


def _canon_ast_local(s):
    if isinstance(s, A.LetStmt):
        return ('let', s.name, canon_ast(s.expr))
    if isinstance(s, A.FnStmt):
        return ('fn', s.name, canon_ast(s.body))
    raise NotImplementedError(f'canon_ast_local: {type(s).__name__}')


def _canon_ast_call(n):
    if n.head == '@apply':
        head_c = canon_ast(n.pos[0]); poslist = n.pos[1:]
    else:
        head_c = ('name', n.head); poslist = n.pos
    named = tuple(sorted((k, canon_ast(v)) for k, v in n.named.items()))
    clauses = [(k, canon_ast(v)) for k, v in n.clause_expr.items()]
    clauses += [(k, canon_ast(v)) for k, v in n.blocks.items()]
    return ('CALL', head_c, tuple(canon_ast(p) for p in poslist), named, tuple(sorted(clauses)))


# ------------------------------------------------------------ canon(PEG)
def canon_peg(t):
    tag = t[0]
    if tag == 'num':    return ('num', round(_numval(t[1]), 9))
    if tag == 'name':   return ('name', t[1])
    if tag == 'str':    return ('str', t[1])
    if tag == 'sort':   return ('sort', t[1])
    if tag == 'vec':    return ('vec', tuple(canon_peg(x) for x in t[1]))
    if tag == 'list':   return ('list', tuple(canon_peg(x) for x in t[1]))
    if tag == 'bin':    return ('bin', _op(t[1]), canon_peg(t[2]), canon_peg(t[3]))
    # a range is a first-class ('range', lo, hi); this PRECEDENCE oracle folds it
    # to the same canonical shape canon_ast gives A.Range (the range-vs-bin
    # DISTINCTION is same_source_equiv's job, not this oracle's).
    if tag == 'range':  return ('bin', '..', canon_peg(t[1]), canon_peg(t[2]))
    if tag == 'pipe':   return ('pipe', canon_peg(t[1]), canon_peg(t[2]))
    if tag == 'at':     return ('at', canon_peg(t[1]), canon_peg(t[2]))
    if tag == 'unary':  return ('unary', _uop(t[1]), canon_peg(t[2]))
    if tag == 'field':  return ('field', canon_peg(t[1]), t[2])
    if tag == 'subscript': return ('sub', canon_peg(t[1]), canon_peg(t[2]))
    if tag == 'empty':  return ('empty', t[1])
    if tag == 'closure':
        if not t[1]:                                   # paramless closure == its block body
            return canon_peg(t[2])
        # param names only (sorts are checked by same_source_equiv, not this
        # precedence/greed oracle); t[1] is now [(name, sort), …].
        return ('closure', tuple(p for p, _ in t[1]), canon_peg(t[2]))
    if tag == 'block':
        if not t[1]:                                   # zero-local block == its result
            return canon_peg(t[2]) if t[2] is not None else ('block', (), None)
        return ('block', tuple(_canon_peg_local(x) for x in t[1]),
                canon_peg(t[2]) if t[2] is not None else None)
    if tag in ('call', 'clause'): return _canon_peg_call(t)
    raise NotImplementedError(f'canon_peg: {tag}')


def _canon_peg_local(t):
    if t[0] == 'let':   return ('let', t[1], canon_peg(t[-1]))  # expr is last (let tuple gained a sort slot)
    if t[0] == 'fn':    return ('fn', t[1], canon_peg(t[-1]))   # body is last (fn tuple gained a ret slot)
    raise NotImplementedError(f'canon_peg_local: {t[0]}')


def _canon_peg_call(t):
    clauses, node = [], t
    while node[0] == 'clause':
        _, kw, inner, operand = node
        clauses.append((kw, canon_peg(operand)))
        node = inner
    if node[0] == 'call':
        _, hn, pos, named = node
        head_c = canon_peg(hn)
        poslist = tuple(canon_peg(p) for p in pos)
        named_c = tuple(sorted((k, canon_peg(v)) for k, v in named.items()))
    else:                                    # argless head carrying clauses
        head_c = canon_peg(node); poslist = (); named_c = ()
    return ('CALL', head_c, poslist, named_c, tuple(sorted(clauses)))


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
