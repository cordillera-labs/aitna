#!/usr/bin/env python3
"""
emit_postfreeze — the migration codemod's RE-EMIT half.

Takes the pre-freeze AST (produced by the shipping `aitna.parser`, which already
destructures juxtaposed calls into `Call(head, pos, named, blocks, clause_expr)`)
and prints POST-FREEZE source:

  - calls are parenthesized:      `cyl 0.05 0.2`  ->  `cyl(0.05, 0.2)`
    (free — the parser already split the args; we just print them in parens)
  - named args go INSIDE the parens, clauses stay bare AFTER them (§3.7):
                                   `planar normal:(0,0,1) on base`
                                ->  `planar(normal: (0,0,1)) on base`
  - argless heads stay bare:      `faces from peg`   (no parens)
  - `∂`/`boundary` canonicalize to `∂`; comments are dropped (the AST doesn't
    carry them — fine for the GRAMMAR-COVERAGE oracle, which only checks that
    the frozen grammar accepts the structure; a faithful source-preserving
    codemod is a separate concern for the semantic/vertex-hash oracle).

Precedence-aware: emits MINIMAL parentheses (matching §4), so the token-PEG's
precedence handling is actually exercised rather than bypassed by full paren.

This is a spike/oracle tool, not the shipped Rust migration — but it is the
same AST-level transform ("first act of the Rust port", memory aitna-rust-core-plan).
"""
from __future__ import annotations
from aitna import ast as A

# precedence, loose -> tight (mirrors GRAMMAR_SPEC §4)
P_RANGE, P_UNION, P_INTER, P_CMP, P_ADD, P_MUL, P_PIPE, P_AT, P_UNARY, P_POSTFIX, P_ATOM = range(1, 12)

_BIN_PREC = {
    '..': P_RANGE,
    '∪': P_UNION, 'union': P_UNION, '∖': P_UNION, 'difference': P_UNION,
    '∩': P_INTER, 'intersect': P_INTER,
    '<': P_CMP, '>': P_CMP, '<=': P_CMP, '>=': P_CMP, '==': P_CMP, '!=': P_CMP,
    '+': P_ADD, '-': P_ADD,
    '*': P_MUL, '/': P_MUL,
}
_LEFT_ASSOC = {P_UNION, P_INTER, P_ADD, P_MUL}   # range & compare are non-associative
_COORD_ABSORB = {'+', '-', '*', '/'}             # add/mul live in the @-coord ladder


def _num(n: A.Num) -> str:
    if n.ratio:
        v = n.val * 100
        return (f'{v:g}%')
    return f'{n.val:g}'


def _prec(n: A.Node) -> int:
    if isinstance(n, A.Range):
        return P_RANGE
    if isinstance(n, A.Bin):
        return _BIN_PREC.get(n.op, P_ADD)
    if isinstance(n, A.Pipe):
        return P_PIPE
    if isinstance(n, A.At):
        return P_AT
    if isinstance(n, A.Unary):
        return P_UNARY
    if isinstance(n, A.Call):
        # a clause-bearing call is clause-free-operand-illegal when nested — force
        # parens by giving it the loosest precedence (§3.6 operand rule).
        if n.blocks or n.clause_expr:
            return 0
        return P_POSTFIX
    return P_ATOM   # Name/Num/Str/VecLit/ListLit/ChoiceSet/EmptyLit/FieldAcc/Subscript/Closure/Block


def emit(n: A.Node, min_prec: int = 0) -> str:
    s = _emit(n)
    return f'({s})' if _prec(n) < min_prec else s


# The `@`-coordinate ladder (§3.6) greedily absorbs a trailing '+ - * / ..' into
# the coordinate: `a @ b + c` parses as `a @ (b + c)`, not `(a @ b) + c`. So an
# expression whose RIGHT SPINE ends in an open @-coord, sitting to the LEFT of a
# coord-absorbing operator, would have that operator swallowed — it must be
# parenthesized. (Absorbing ops = Range's '..' and the add/mul Bins; cmp / set /
# pipe / |> are looser than @ and never absorbed.)
def _ends_open_at(n: A.Node) -> bool:
    if isinstance(n, A.At):
        return True
    if isinstance(n, A.Range):
        return _ends_open_at(n.hi)
    if isinstance(n, A.Bin):
        return _ends_open_at(n.right)
    if isinstance(n, A.Unary):
        return _ends_open_at(n.operand)
    if isinstance(n, A.Pipe):
        return _ends_open_at(n.right)
    return False   # Call / Subscript / FieldAcc / Vec / List / Closure / atoms self-close


def _emit_coord_left(n: A.Node, min_prec: int) -> str:
    """emit an operand sitting to the LEFT of a coord-absorbing operator; add
    parens if its right spine ends in an @-coord that would swallow the op."""
    s = _emit(n)
    return f'({s})' if (_prec(n) < min_prec or _ends_open_at(n)) else s


def _emit(n: A.Node) -> str:
    if isinstance(n, A.Num):
        return _num(n)
    if isinstance(n, A.Name):
        return n.id
    if isinstance(n, A.Str):
        return f'"{n.val}"'
    if isinstance(n, A.VecLit):
        return '(' + ', '.join(emit(x) for x in n.items) + ')'
    if isinstance(n, A.ListLit):
        return '[' + ', '.join(emit(x) for x in n.items) + ']'
    if isinstance(n, A.ChoiceSet):
        return '<' + ', '.join(emit(x) for x in n.items) + '>'
    if isinstance(n, A.Range):
        # non-associative: both endpoints tighter than range; lo also guarded
        # against @-coord absorption of the '..'
        return f'{_emit_coord_left(n.lo, P_RANGE + 1)}..{emit(n.hi, P_RANGE + 1)}'
    if isinstance(n, A.Bin):
        p = _BIN_PREC.get(n.op, P_ADD)
        op = n.op if n.op not in ('union', 'difference', 'intersect') else n.op
        rp = p + 1 if p in _LEFT_ASSOC else p + 1
        lp = p if p in _LEFT_ASSOC else p + 1
        # add/mul are coord-absorbing; guard their left operand against a
        # trailing open @-coord (the op would otherwise fold into the coord).
        left = _emit_coord_left(n.left, lp) if n.op in _COORD_ABSORB else emit(n.left, lp)
        return f'{left} {op} {emit(n.right, rp)}'
    if isinstance(n, A.Pipe):
        return f'{emit(n.left, P_PIPE)} |> {emit(n.right, P_PIPE + 1)}'
    if isinstance(n, A.At):
        return f'{emit(n.base, P_AT)} @ {_emit_coord(n.coord)}'
    if isinstance(n, A.Unary):
        sym = '∂' if n.op in ('∂', 'boundary') else '-'
        sep = '' if sym == '-' else ' '
        return f'{sym}{sep}{emit(n.operand, P_UNARY)}'
    if isinstance(n, A.FieldAcc):
        return f'{emit(n.base, P_POSTFIX)}.{n.name}'
    if isinstance(n, A.Subscript):
        return f'{emit(n.base, P_POSTFIX)}[{emit(n.index)}]'
    if isinstance(n, A.EmptyLit):
        return f'empty({n.sort})' if n.sort else 'empty'
    if isinstance(n, A.Call):
        return _emit_call(n)
    if isinstance(n, A.Closure):
        return _emit_closure(n)
    if isinstance(n, A.Block):
        return _emit_braced('', n)
    raise NotImplementedError(f'emit: {type(n).__name__}')


def _emit_coord(coord: A.Node) -> str:
    # @-coord: a VecLit self-delimits; anything else is wrapped so the restricted
    # at_coord grammar always accepts it (safe; @ is rare).
    if isinstance(coord, A.VecLit):
        return _emit(coord)
    if isinstance(coord, (A.Num, A.Name, A.FieldAcc)):
        return emit(coord, P_AT)
    return f'({emit(coord)})'


def _emit_args(pos, named, start=0) -> str:
    parts = [emit(x) for x in pos[start:]]
    parts += [f'{k}: {emit(v)}' for k, v in named.items()]
    return '(' + ', '.join(parts) + ')'


def _emit_clauses(n: A.Call) -> str:
    out = []
    # `on` first (host), then along/from/with expr clauses, then `of` block/list
    ce = dict(n.clause_expr)
    if 'on' in ce:
        out.append(f' on {emit(ce.pop("on"), P_POSTFIX)}')
    for kw in ('along', 'from', 'with'):
        if kw in ce:
            out.append(f' {kw} {emit(ce.pop(kw), P_POSTFIX)}')
    for kw, v in ce.items():                    # e.g. `of <operand/list>`
        out.append(f' {kw} {emit(v, P_POSTFIX)}')
    for kw, blk in n.blocks.items():            # `of { … }`
        out.append(f' {kw} {_emit_closure(blk)}')
    return ''.join(out)


def _emit_call(n: A.Call) -> str:
    if n.head == '@apply':                      # qualified-member call: pos[0] is the member
        member = emit(n.pos[0], P_POSTFIX)
        args = _emit_args(n.pos, n.named, start=1)
        return f'{member}{args}{_emit_clauses(n)}'
    if n.pos or n.named:
        args = _emit_args(n.pos, n.named)
    elif n.clause_expr or n.blocks:
        args = ''                               # argless selector head (`faces from peg`)
    else:
        args = '()'                             # zero-arg INVOCATION — parenthesize so it
                                                # stays a call, not a bare Name reference
    return f'{n.head}{args}{_emit_clauses(n)}'


def _emit_closure(n: A.Closure) -> str:
    if n.params:
        ps = ', '.join(p if s is None else f'{p}: {s}' for p, s in n.params)
        head = f'{ps} -> '
    else:
        head = ''
    return _emit_braced(head, n.body)


def _emit_braced(head: str, body: A.Node) -> str:
    """`{ head <body> }`. A block WITH locals spreads over lines (post-freeze
    separates locals/result by NEWLINE, not `;`); a zero-local block / plain expr
    stays inline. `result` is always emitted for a block value (block-initial
    `result` = the marker arm, unambiguous — §3.8)."""
    if isinstance(body, A.Block):
        lines = [emit_stmt(s) for s in body.stmts]
        if body.result is not None:
            lines.append(f'result {emit(body.result)}')
        if body.stmts:                                   # multi-line
            indented = '\n'.join('  ' + ln for ln in lines)
            return '{ ' + head + '\n' + indented + '\n}'
        return '{ ' + head + '; '.join(lines) + ' }'     # zero-local: `{ result expr }`
    return '{ ' + head + emit(body) + ' }'


# ---------------------------------------------------------------- statements
def emit_stmt(s: A.Node) -> str:
    if isinstance(s, A.ImportStmt):
        tail = f' as {s.alias}' if s.alias else ''
        return f'import "{s.path}"{tail}'
    if isinstance(s, A.LetStmt):
        ann = f': {s.ann}' if s.ann else ''
        return f'let {s.name}{ann} = {emit(s.expr)}'
    if isinstance(s, A.FnStmt):
        ps = ', '.join(p if st is None else f'{p}: {st}' for p, st in s.params)
        ret = f': {s.ret}' if s.ret else ''
        body = _emit_braced('', s.body) if isinstance(s.body, A.Block) else emit(s.body)
        return f'fn {s.name}({ps}){ret} = {body}'
    if isinstance(s, A.ParamStmt):
        dom = f' in {_emit_domain(s.domain)}' if s.domain is not None else ''
        dflt = f' = {emit(s.default)}' if s.default is not None else ''
        return f'param {s.name}: {s.kind}{dom}{dflt}'
    if isinstance(s, A.WhereStmt):
        return f'where {emit(s.expr)}'
    if isinstance(s, A.AnimateStmt):
        out = [f'animate {s.name}']
        if s.domain is not None:
            out.append(f'over {emit(s.domain)}')
        if s.mode:
            out.append(s.mode)
        if s.period is not None:
            out.append(f'period: {emit(s.period, P_POSTFIX)}')
        if s.rate is not None:
            out.append(f'rate: {emit(s.rate, P_POSTFIX)}')
        if s.ease is not None:
            out.append(f'ease: {emit(s.ease, P_POSTFIX)}')
        return ' '.join(out)
    if isinstance(s, A.PartStmt):
        return f'part {s.name} = {emit(s.expr)}'
    if isinstance(s, A.AnchorStmt):
        return f'anchor {s.name} = {emit(s.expr)}'
    if isinstance(s, A.SurfaceStmt):
        return f'surface {s.name} = {emit(s.expr)}'
    if isinstance(s, A.JointStmt):
        return _emit_joint(s)
    if isinstance(s, A.AttachStmt):
        return _emit_attach(s)
    if isinstance(s, A.FinishStmt):
        uv = f' uv:{s.uv}' if s.uv else ''
        return f'finish {emit(s.target, P_POSTFIX)} with:{emit(s.material, P_POSTFIX)}{uv}'
    if isinstance(s, A.ReliefStmt):
        mat = f' with:{emit(s.material, P_POSTFIX)}' if s.material is not None else ''
        return f'{s.kind} {emit(s.target, P_POSTFIX)} depth:{emit(s.depth, P_POSTFIX)}{mat}'
    if isinstance(s, A.EmitStmt):
        if s.expr is not None:
            return f'emit {emit(s.expr)}'
        return 'emit [' + ', '.join(emit(x) for x in s.items) + ']'
    if isinstance(s, A.ShapeDef):
        body = '\n'.join('  ' + emit_stmt(x) for x in s.body)
        return f'{s.name} = shape {{\n{body}\n}}'
    if isinstance(s, A.ExprStmt):
        return emit(s.expr)      # retired at top level post-freeze; kept for completeness
    raise NotImplementedError(f'emit_stmt: {type(s).__name__}')


def _emit_domain(d: A.Node) -> str:
    if isinstance(d, A.ChoiceSet):
        return '<' + ', '.join(emit(x) for x in d.items) + '>'
    return emit(d)


def _emit_joint(s: A.JointStmt) -> str:
    out = [f'joint {s.name} = {s.jkind} {emit(s.of, P_POSTFIX)}']
    if s.on is not None:
        out.append(f'on {emit(s.on, P_POSTFIX)}')
    if s.to is not None:
        out.append(f'to:{emit(s.to, P_POSTFIX)}')
    if s.by is not None:
        out.append(f'by:{emit(s.by, P_POSTFIX)}')
    if s.reversed:
        out.append('reversed')
    if s.dof_expr is not None:
        out.append(f'-> {s.dof_name} = {emit(s.dof_expr)}')
    elif s.dof_name:
        dom = f' in {_emit_domain(s.dof_domain)}' if s.dof_domain is not None else ''
        rest = f' rest: {emit(s.dof_default)}' if s.dof_default is not None else ''
        out.append(f'-> {s.dof_name}: {s.dof_kind}{dom}{rest}')
    return ' '.join(out)


def _emit_attach(s: A.AttachStmt) -> str:
    out = [f'attach {emit(s.shape, P_POSTFIX)}']
    if s.to is not None:
        out.append(f'to:{emit(s.to, P_POSTFIX)}')
    if s.by is not None:
        out.append(f'by:{emit(s.by, P_POSTFIX)}')
    if s.at is not None:
        out.append(f'at:{emit(s.at, P_POSTFIX)}')
    if s.roll is not None:
        out.append(f'roll:{emit(s.roll, P_POSTFIX)}')
    if s.flip:
        out.append('flip')
    return ' '.join(out)


def emit_program(stmts) -> str:
    return '\n\n'.join(emit_stmt(s) for s in stmts)


if __name__ == '__main__':
    import sys
    from aitna.parser import parse
    src = open(sys.argv[1]).read()
    prog = parse(src)
    print(emit_program(prog))
