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
Statement canon reuses the expression canon (canon_ast/canon_peg from
structural_equiv) for every expression slot, and normalizes each statement to a
common tuple: keyword clauses -> named fields, domains (`<a,b>` choice vs range)
-> a tagged form, DOF (`-> n = expr` derived vs `-> n: k in d rest: v` param) ->
a tagged form. Only genuine STRUCTURAL disagreement shows up.

Run:  python3 -m grammar_freeze.stmt_equiv
      python3 -m grammar_freeze.stmt_equiv -v    # first divergence path per site
"""
from __future__ import annotations
import glob
import sys

from aitna.parser import parse as pre_parse
from aitna import ast as A
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze.structural_equiv import canon_ast, canon_peg, SKIP


# ------------------------------------------------------------ canon(AST stmt)
def _opt_a(x):
    return canon_ast(x) if x is not None else None


def _dom_a(d):
    if d is None:
        return None
    if isinstance(d, A.ChoiceSet):
        return ('choice', tuple(canon_ast(x) for x in d.items))
    return canon_ast(d)


def _dof_a(s):
    if s.dof_expr is not None:
        return ('dof-expr', s.dof_name, canon_ast(s.dof_expr))
    if s.dof_name:
        return ('dof', s.dof_name, s.dof_kind or None,
                _dom_a(s.dof_domain), _opt_a(s.dof_default))
    return None


def canon_ast_stmt(s):
    T = type(s).__name__
    if T == 'ImportStmt': return ('import', s.path, s.alias or None)
    if T == 'LetStmt':    return ('let', s.name, canon_ast(s.expr))
    if T == 'FnStmt':     return ('fn', s.name, tuple(p for p, _ in s.params), canon_ast(s.body))
    if T == 'ParamStmt':  return ('param', s.name, s.kind or None, _dom_a(s.domain), _opt_a(s.default))
    if T == 'WhereStmt':  return ('where', canon_ast(s.expr))
    if T == 'AnimateStmt':
        return ('animate', s.name, _dom_a(s.domain), s.mode or None,
                _opt_a(s.period), _opt_a(s.rate), _opt_a(s.ease))
    if T == 'PartStmt':   return ('part', s.name, canon_ast(s.expr))
    if T == 'AnchorStmt': return ('anchor', s.name, canon_ast(s.expr))
    if T == 'SurfaceStmt':return ('surface', s.name, canon_ast(s.expr))
    if T == 'JointStmt':
        return ('joint', s.name, s.jkind, canon_ast(s.of), _opt_a(s.on),
                _opt_a(s.to), _opt_a(s.by), bool(s.reversed), _dof_a(s))
    if T == 'AttachStmt':
        return ('attach', canon_ast(s.shape), _opt_a(s.to), _opt_a(s.by),
                _opt_a(s.at), _opt_a(s.roll), bool(s.flip))
    if T == 'FinishStmt': return ('finish', canon_ast(s.target), _opt_a(s.material), s.uv or None)
    if T == 'ReliefStmt':
        return ('relief', s.kind, canon_ast(s.target), _opt_a(s.depth), _opt_a(s.material))
    if T == 'EmitStmt':
        if s.expr is not None:
            return ('emit', canon_ast(s.expr))
        return ('emit', ('list', tuple(canon_ast(x) for x in s.items)))
    if T == 'ShapeDef':   return ('shape', s.name, tuple(canon_ast_stmt(x) for x in s.body))
    if T == 'ExprStmt':   return ('expr', canon_ast(s.expr))
    raise NotImplementedError(f'canon_ast_stmt: {T}')


# ------------------------------------------------------------ canon(PEG stmt)
def _opt_p(x):
    return canon_peg(x) if x is not None else None


def _dom_p(d):
    if d is None:
        return None
    if d[0] == 'choice':
        return ('choice', tuple(canon_peg(x) for x in d[1]))
    return canon_peg(d)


def _dof_p(d):
    if d is None:
        return None
    if d[0] == 'dof-expr':
        return ('dof-expr', d[1], canon_peg(d[2]))
    return ('dof', d[1], d[2] or None, _dom_p(d[3]), _opt_p(d[4]))


def canon_peg_stmt(t):
    tag = t[0]
    if tag == 'import': return ('import', t[1], t[2])
    # let is now 4-wide ('let', name, sort, expr); def stays ('def', name, expr).
    # This PRECEDENCE oracle drops the let sort symmetrically (canon_ast_stmt does
    # too) — the annotation is same_source_equiv's job. Expr is the LAST element.
    if tag in ('let', 'def'): return ('let', t[1], canon_peg(t[-1]))  # top-level name=expr == let
    if tag == 'fn':     return ('fn', t[1], tuple(p for p, _ in t[2]), canon_peg(t[-1]))
    if tag == 'param':  return ('param', t[1], t[2] or None, _dom_p(t[3]), _opt_p(t[4]))
    if tag == 'where':  return ('where', canon_peg(t[1]))
    if tag == 'animate':
        return ('animate', t[1], _dom_p(t[2]), t[3], _opt_p(t[4]), _opt_p(t[5]), _opt_p(t[6]))
    if tag == 'part':   return ('part', t[1], canon_peg(t[2]))
    if tag == 'anchor': return ('anchor', t[1], canon_peg(t[2]))
    if tag == 'surface':return ('surface', t[1], canon_peg(t[2]))
    if tag == 'joint':
        return ('joint', t[1], t[2], canon_peg(t[3]), _opt_p(t[4]),
                _opt_p(t[5]), _opt_p(t[6]), bool(t[7]), _dof_p(t[8]))
    if tag == 'attach':
        return ('attach', canon_peg(t[1]), _opt_p(t[2]), _opt_p(t[3]),
                _opt_p(t[4]), _opt_p(t[5]), bool(t[6]))
    if tag == 'finish': return ('finish', canon_peg(t[1]), _opt_p(t[2]), t[3])
    if tag == 'relief': return ('relief', t[1], canon_peg(t[2]), _opt_p(t[3]), _opt_p(t[4]))
    if tag == 'emit':   return ('emit', canon_peg(t[1]))
    if tag == 'shape':  return ('shape', t[1], tuple(canon_peg_stmt(x) for x in t[2]))
    raise NotImplementedError(f'canon_peg_stmt: {tag}')


# ------------------------------------------------------------ diff for reports
def _first_diff(a, b, path=''):
    """Return a short path string to the first structural divergence, or None."""
    if a == b:
        return None
    if isinstance(a, tuple) and isinstance(b, tuple):
        if a and b and isinstance(a[0], str) and isinstance(b[0], str) and a[0] != b[0]:
            return f'{path}: {a[0]!r} vs {b[0]!r}'
        for k in range(max(len(a), len(b))):
            if k >= len(a) or k >= len(b):
                return f'{path}[{k}]: arity {len(a)} vs {len(b)}'
            d = _first_diff(a[k], b[k], f'{path}[{k}]')
            if d:
                return d
    return f'{path}: {a!r} vs {b!r}'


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
