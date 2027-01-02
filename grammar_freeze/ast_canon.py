#!/usr/bin/env python3
"""
ast_canon — the shared equivalence CANON (pre-freeze AST <-> frozen-grammar PEG).

`canon` normalizes both the pre-freeze `aitna.parser` AST and a `grammar_peg`
parse tree to a common S-expression, so only genuine STRUCTURAL disagreement —
a precedence/associativity/greed/clause-binding mismatch the emitter and the PEG
might jointly hold — survives comparison. Operator-word aliases fold to symbols,
`Range` folds to a `..`-Bin, ratio numbers to floats, a call-clause spine to a
flat CALL record.

This module is the PERMANENT home of that machinery. It used to live in
`structural_equiv.py` / `stmt_equiv.py` — subsumed GATES (their PEG<->AST check
was strictly weaker than `same_source_equiv --strict`), retired at the S4 flip
— while the canon itself is imported by a KEEPER (`fuzz_equiv`, 5000 random
programs, 0 disagreement) and by `canon_completeness` (which audits that this
canon drops no geometry-affecting field). Extracting it here first is what let
those gates retire as leaf deletions with the canon untouched.

Nothing here walks the corpus or reports — it is pure normalization.
`fuzz_equiv` and `canon_completeness` import only the functions below.
"""
from __future__ import annotations

from fractions import Fraction

from aitna import ast as A
from aitna.vocab import kind_name

_WORD_OP = {'union': '∪', 'difference': '∖', 'intersect': '∩'}


def _op(o):
    return _WORD_OP.get(o, o)


def _uop(o):
    return {'neg': '-', 'boundary': '∂'}.get(o, o)


# ------------------------------------------------------------ canon(AST expr)
def _decimal(text):
    """The number that the author wrote, exact: the evaluator reads the text of a literal and
    not its f64 (`exactnum.lit`), so a digit after the ninth is geometry too."""
    return Fraction(text[:-1]) / 100 if text.endswith('%') else Fraction(text)


def canon_ast(n):
    T = type(n).__name__
    if T == 'Num':      return ('num', _decimal(n.text if n.text is not None else repr(n.val)))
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
        return ('fn', s.name, canon_ast(s.body), *(canon_ast(e) for e in s.defaults.values()))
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


# ------------------------------------------------------------ canon(PEG expr)
def canon_peg(t):
    tag = t[0]
    if tag == 'num':    return ('num', _decimal(str(t[1])))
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
    if t[0] == 'fn':    # body is last (fn tuple gained a ret slot)
        return ('fn', t[1], canon_peg(t[-1]), *(canon_peg(p[2]) for p in t[2] if len(p) > 2))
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
    if T == 'FnStmt':     return ('fn', s.name, tuple(
        (p, canon_ast(s.defaults[p])) if p in s.defaults else p for p, _ in s.params), canon_ast(s.body))
    if T == 'ParamStmt':  return ('param', s.name, s.kind or None, _dom_a(s.domain), _opt_a(s.default))
    if T == 'WhereStmt':  return ('where', canon_ast(s.expr))
    if T == 'AnimateStmt':
        return ('animate', s.name, _dom_a(s.domain), s.mode or None,
                _opt_a(s.period), _opt_a(s.rate), _opt_a(s.ease), s.clip or None)
    if T == 'SequenceStmt': return ('sequence', s.name, tuple(s.steps))
    if T == 'RangesetStmt':  return ('rangeset', s.name, tuple((a.name, _opt_a(a.over), _opt_a(a.value)) for a in s.axes))
    if T == 'LoadoutStmt':  return ('loadout', s.name, tuple((e.name, _opt_a(e.over), _opt_a(e.value)) for e in s.entries))
    if T == 'PartStmt':   return ('part', s.name, canon_ast(s.expr))
    if T == 'AnchorStmt': return ('anchor', s.name, canon_ast(s.expr))
    if T == 'SurfaceStmt':return ('surface', s.name, canon_ast(s.expr))
    if T == 'JointStmt':
        return ('joint', s.name, s.jkind, canon_ast(s.of), _opt_a(s.on),
                _opt_a(s.to), _opt_a(s.by), bool(s.reversed), _dof_a(s))
    if T == 'AttachStmt':
        return ('attach', canon_ast(s.shape), _opt_a(s.to), _opt_a(s.by),
                _opt_a(s.at), _opt_a(s.roll), bool(s.flip))
    if T == 'FinishStmt': return ('finish', canon_ast(s.target), _opt_a(s.material), s.uv or None,
                                    *([canon_ast(s.inside)] if s.inside is not None else []))
    if T == 'BreakStmt': return ('break', canon_ast(s.target), canon_ast(s.fracture))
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
    return ('dof', d[1], d[2] and kind_name(d[2]) or None, _dom_p(d[3]), _opt_p(d[4]))


def canon_peg_stmt(t):
    tag = t[0]
    if tag == 'import': return ('import', t[1], t[2])
    # let is now 4-wide ('let', name, sort, expr); def stays ('def', name, expr).
    # This PRECEDENCE oracle drops the let sort symmetrically (canon_ast_stmt does
    # too) — the annotation is same_source_equiv's job. Expr is the LAST element.
    if tag in ('let', 'def'): return ('let', t[1], canon_peg(t[-1]))  # top-level name=expr == let
    if tag == 'fn':     return ('fn', t[1], tuple(
        (p[0], canon_peg(p[2])) if len(p) > 2 else p[0] for p in t[2]), canon_peg(t[-1]))
    if tag == 'param':  return ('param', t[1], t[2] and kind_name(t[2]) or None, _dom_p(t[3]), _opt_p(t[4]))
    if tag == 'where':  return ('where', canon_peg(t[1]))
    if tag == 'sequence':
        return t
    if tag in ('rangeset', 'loadout'):
        return (tag, t[1], tuple((n, _opt_p(o), _opt_p(v)) for n, o, v in t[2]))
    if tag == 'animate':
        return ('animate', t[1], _dom_p(t[2]), t[3], _opt_p(t[4]), _opt_p(t[5]),
                _opt_p(t[6]), t[7] if len(t) > 7 else None)
    if tag == 'part':   return ('part', t[1], canon_peg(t[2]))
    if tag == 'anchor': return ('anchor', t[1], canon_peg(t[2]))
    if tag == 'surface':return ('surface', t[1], canon_peg(t[2]))
    if tag == 'joint':
        return ('joint', t[1], t[2], canon_peg(t[3]), _opt_p(t[4]),
                _opt_p(t[5]), _opt_p(t[6]), bool(t[7]), _dof_p(t[8]))
    if tag == 'attach':
        return ('attach', canon_peg(t[1]), _opt_p(t[2]), _opt_p(t[3]),
                _opt_p(t[4]), _opt_p(t[5]), bool(t[6]))
    if tag == 'finish': return ('finish', canon_peg(t[1]), _opt_p(t[2]), t[3],
                               *map(canon_peg, t[4:]))
    if tag == 'break': return ('break', canon_peg(t[1]), canon_peg(t[2]))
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


# ------------------------------------------------------------ spin desugar fold
# `grammar_peg.py` is a pure grammar: a `spin` joint stays tagged 'spin', with no
# synthesized DOF default and no auto-`animate` (CATALOGUED, INTENTIONAL — class
# 'joint/spin-desugar' in `same_source_equiv.py`). The reference parser
# (`aitna/parser_postfreeze.py`) and the Rust parser both run a parse-time
# desugar instead: `parse_joint`'s spin block (~line 542) fills the DOF, and
# `_desugar_spins` (~line 205) renames the joint kind and appends the auto-loop.
# `gen_ast.py` serializes the RAW PEG tuple tree as the AST golden, so without
# this fold every corpus fixture with a `spin` joint is structurally red against
# the Rust/RD tree (`ast_parity`). This fold reproduces that desugar over the
# raw PEG tuple vocabulary — the PEG module itself is untouched.
SPIN_KIND = 'spin'
SPIN_SUGAR_TARGET = 'hinge'   # aitna.vocab.JOINT_KIND_SUGAR['spin']


def _fold_spin_joint(t):
    """Fold one raw PEG ('joint', name, kind, of, on, to, by, reversed, dof)
    tuple. Mirrors `parse_joint`'s spin block: a wholly-omitted DOF (`dof is
    None`, i.e. no `->` clause at all) defaults its name to the joint's own
    name; an UNCOUPLED dof ('dof', …) defaults its kind to 'angle' and its
    domain to 0..tau, whichever of the two is still unset. A COUPLED dof
    ('dof-expr', …, driver expr) is untouched beyond the kind rename — the
    driver controls it. Returns `(folded_tuple, autoloop_dof_name | None)`;
    the second value is the DOF name of the spin that `_desugar_spins` would loop (None
    for a non-spin joint or a coupled spin, which is never auto-looped)."""
    _, name, kind, of, on, to, by, reversed_, dof = t
    if kind != SPIN_KIND:
        return t, None
    if dof is None:                          # bare `spin` — DOF named after the joint
        dof = ('dof', name, None, None, None)
    if dof[0] == 'dof-expr':                  # coupled — rename only, no auto-loop
        return ('joint', name, SPIN_SUGAR_TARGET, of, on, to, by, reversed_, dof), None
    _, dname, dkind, ddomain, ddefault = dof
    dkind = dkind or 'angle'
    if ddomain is None:
        ddomain = ('range', ('num', '0'), ('name', 'tau'))
    dof = ('dof', dname, dkind, ddomain, ddefault)
    return ('joint', name, SPIN_SUGAR_TARGET, of, on, to, by, reversed_, dof), dname


def fold_spin_desugar(body):
    """Fold every `spin` joint in one shape body (a list of raw PEG shape-stmt
    tuples) to match the reference/Rust parse-time desugar: rename 'spin' to
    'hinge', fill its DOF defaults, and append a trailing
    ('animate', name, None, 'loop', None, None, None) for a bare/uncoupled
    spin that nothing else already animates. Mirrors `_desugar_spins`
    (parser_postfreeze.py ~line 205) exactly, including its "and" gate: the
    auto-loop fires only when NEITHER the dof name NOR the joint's own name is
    already the target of an author `animate` statement elsewhere in the body.
    Non-joint statements, and joints that are not `spin`, pass through as-is."""
    animated = {s[1] for s in body if s[0] == 'animate'}
    folded, extra = [], []
    for s in body:
        if s[0] == 'joint':
            folded_stmt, autoloop_name = _fold_spin_joint(s)
            folded.append(folded_stmt)
            if autoloop_name and autoloop_name not in animated and s[1] not in animated:
                # `parser.own_loop_name`: the joint, where another thing has the DOF name
                taken = any(b[0] in ('param', 'joint') and b[1] == autoloop_name
                            or b[0] == 'joint' and b[1] != s[1] and b[-1] is not None
                            and b[-1][1] == autoloop_name for b in body)
                extra.append(('animate', s[1] if taken else autoloop_name,
                              None, 'loop', None, None, None))
        else:
            folded.append(s)
    return folded + extra


def fold_spin_desugar_program(tree):
    """Apply `fold_spin_desugar` to every shape body in a raw PEG program tree
    (the list of toplevel stmt tuples `grammar_peg.parse` returns). Shapes are
    a toplevel-only form (`p_shape_def` matches only there), so this does not
    recurse into `let`/`fn` bodies — a spin joint cannot occur inside one."""
    out = []
    for t in tree:
        if t[0] == 'shape':
            out.append(('shape', t[1], fold_spin_desugar(t[2])))
        else:
            out.append(t)
    return out


# ------------------------------------------------------------ self-check
def _spin_fold_cases():
    """(label, body, expected_folded_body) — raw PEG shape-stmt tuple lists."""
    OF = ('name', 'p')
    TAU_RANGE = ('range', ('num', '0'), ('name', 'tau'))
    cases = []

    # 1. bare spin: no `->` at all — DOF named after the joint, kind/domain
    #    default, and the joint gets the auto-loop (nothing else animates it).
    cases.append((
        'bare spin',
        [('joint', 'turn', 'spin', OF, None, None, None, False, None)],
        [('joint', 'turn', 'hinge', OF, None, None, None, False,
          ('dof', 'turn', 'angle', TAU_RANGE, None)),
         ('animate', 'turn', None, 'loop', None, None, None)],
    ))

    # 2. explicit independent DOF (`-> name: kind in domain rest: default`) —
    #    an author-given kind/domain/default is left untouched; the DOF's own
    #    name (not the joint's name) gets the auto-loop.
    explicit_dof = ('dof', 'ang', 'angle', ('range', ('num', '0'), ('num', '90')), ('num', '10'))
    cases.append((
        'explicit independent dof',
        [('joint', 'j', 'spin', OF, None, None, None, False, explicit_dof)],
        [('joint', 'j', 'hinge', OF, None, None, None, False, explicit_dof),
         ('animate', 'ang', None, 'loop', None, None, None)],
    ))

    # 3. coupled spin (`-> name = expr`) — rename only, no DOF defaulting and
    #    no auto-loop (the driver controls it).
    coupled_dof = ('dof-expr', 'drv', ('name', 'other_joint'))
    cases.append((
        'coupled spin',
        [('joint', 'j2', 'spin', OF, None, None, None, False, coupled_dof)],
        [('joint', 'j2', 'hinge', OF, None, None, None, False, coupled_dof)],
    ))

    # 4a. the joint's own name already carries an author `animate` (defaulted
    #     dof_name == joint name) — the auto-loop must NOT fire.
    cases.append((
        'dof name already animated (defaulted dof == joint name)',
        [('joint', 'turn', 'spin', OF, None, None, None, False, None),
         ('animate', 'turn', None, 'once', None, None, None)],
        [('joint', 'turn', 'hinge', OF, None, None, None, False,
          ('dof', 'turn', 'angle', TAU_RANGE, None)),
         ('animate', 'turn', None, 'once', None, None, None)],
    ))

    # 4b. the JOINT's name is animated even though its DOF has a DIFFERENT
    #     name that is itself unanimated — `_desugar_spins` ANDs both checks,
    #     so the auto-loop still must NOT fire.
    cases.append((
        'joint name already animated (dof name differs, unanimated)',
        [('joint', 'j3', 'spin', OF, None, None, None, False,
          ('dof', 'ang', None, None, None)),
         ('animate', 'j3', None, 'once', None, None, None)],
        [('joint', 'j3', 'hinge', OF, None, None, None, False,
          ('dof', 'ang', 'angle', TAU_RANGE, None)),
         ('animate', 'j3', None, 'once', None, None, None)],
    ))

    return cases


def _self_check():
    errs = []
    for label, body, want in _spin_fold_cases():
        got = fold_spin_desugar(body)
        if got != want:
            errs.append(f'{label}:\n  got  {got!r}\n  want {want!r}')
    # non-spin joints and non-joint statements pass through untouched.
    passthrough = [('joint', 'h', 'hinge', ('name', 'p'), None, None, None, False, None),
                   ('let', 'x', ('num', '1'))]
    if fold_spin_desugar(passthrough) != passthrough:
        errs.append('passthrough: a non-spin body must be returned unchanged')
    return errs


if __name__ == '__main__':
    import sys as _sys
    _errs = _self_check()
    if _errs:
        print(f'FAILED: {len(_errs)} spin-desugar-fold case(s)')
        for e in _errs:
            print(f'  {e}')
        _sys.exit(1)
    print(f'OK: {len(_spin_fold_cases())} spin-desugar-fold case(s) + passthrough')
