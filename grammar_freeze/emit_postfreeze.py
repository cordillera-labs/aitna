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
  - `∂`/`boundary` canonicalize to `∂`.

Comments: `emit_program`/`emit`/`emit_stmt` DROP them (the AST doesn't carry
them) — that path is byte-stable, which the grammar-coverage and equivalence
oracles depend on. `emit_program_with_comments(stmts, src)` is the SOURCE-
FAITHFUL entry point: it re-scans the original source for `--` comments, converts
them to the frozen `#` syntax, and weaves them back onto the re-emitted tree by
line (header/leading standalone → above their statement; trailing → after it;
dangling → before the closing brace). Comments live in exactly three statement
sequences — program top-level, shape bodies, and block bodies (fn/closure locals,
measured: 0 comments inside expression-level constructs) — so a module-global
weaver, active only for this entry point, threads them through those three
contexts and leaves the default path untouched.

Precedence-aware: emits MINIMAL parentheses (matching §4), so the token-PEG's
precedence handling is actually exercised rather than bypassed by full paren.

This is a spike/oracle tool, not the shipped Rust migration — but it is the
same AST-level transform ("first act of the Rust port", memory aitna-rust-core-plan).
"""
from __future__ import annotations
from collections import namedtuple
from itertools import groupby
from aitna import ast as A
from aitna import vocab

# precedence, loose -> tight (mirrors GRAMMAR_SPEC §4; r7 moved |> below ∪ —
# the loosest binary above `..`, so every infix chain binds before the pipe)
P_RANGE, P_PIPE, P_UNION, P_INTER, P_CMP, P_ADD, P_MUL, P_AT, P_UNARY, P_POSTFIX, P_ATOM = range(1, 12)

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


# ----------------------------------------------------- comment preservation
# A source comment, its physical line, and whether the line is comment-only.
_Cmt = namedtuple('_Cmt', 'line standalone text')

# The active weaver (None on the default, comment-dropping path — keeps
# emit_program byte-stable for the oracles). Set only inside
# emit_program_with_comments.
_WEAVER = None


def _scan_comments(src: str):
    """Every `--` comment (string-aware so `--` inside a "…" literal is not a
    comment), converted to the frozen `#` syntax. At most one per physical line
    (a comment runs to EOL), so line order is a total order."""
    out = []
    for ln, raw in enumerate(src.splitlines(), 1):
        instr = None
        i, n = 0, len(raw)
        while i < n:
            c = raw[i]
            if instr:
                if c == instr:
                    instr = None
                i += 1
            elif c in '"\'':
                instr = c; i += 1
            elif c == '-' and i + 1 < n and raw[i + 1] == '-':
                standalone = raw[:i].strip() == ''
                # `-- foo` -> `# foo`; keep whatever followed the first `--` verbatim
                out.append(_Cmt(ln, standalone, '#' + raw[i + 2:].rstrip()))
                break
            else:
                i += 1
    return out


class _Weaver:
    """Dispenses scanned comments in line order as the emitter walks statements.
    `before`/`dangling` yield leading/dangling comment lines; `within` yields the
    comments a statement OWNS (anything on its own line span — a same-line trailing
    comment, plus any comment on a continuation line of a multi-line statement the
    emitter reflows to one line)."""
    def __init__(self, comments):
        self.c = comments          # sorted by line (scan order already is)
        self.i = 0

    def _peek(self):
        return self.c[self.i] if self.i < len(self.c) else None

    def before(self, line):
        """standalone comments strictly above `line` (leading / file header)."""
        out = []
        p = self._peek()
        while p is not None and p.standalone and p.line < line:
            out.append(p); self.i += 1; p = self._peek()
        return out

    def within(self, start, end):
        """every remaining comment on lines [start, end] — a statement's own
        trailing/interior comments. Claiming the WHOLE span (not just one) keeps a
        multi-line statement's interior comments from smearing onto later
        statements and starving the standalone comments behind them."""
        out = []
        p = self._peek()
        while p is not None and start <= p.line <= end:
            out.append(p); self.i += 1; p = self._peek()
        return out

    def dangling(self, upto_line):
        """standalone comments up to and including `upto_line` (before a `}` or
        the end of the program)."""
        out = []
        p = self._peek()
        while p is not None and p.standalone and p.line <= upto_line:
            out.append(p); self.i += 1; p = self._peek()
        return out


def _emit_one(start, end, body, ind):
    """Weave one item's comments around its emitted `body` string. Leading
    comments (consumed by the caller BEFORE emit, so a container's recursion does
    not slurp them) are the caller's job; here we attach the item's OWN comments:
    a same-line trailing comment rides `body`'s last line inline; anything else on
    the item's span (interior comments of a reflowed multi-line statement) follows
    on its own lines — preserved, if relocated to just after the statement."""
    own = _WEAVER.within(start, end)
    inline = None
    rest = []
    for c in own:
        if inline is None and not c.standalone and c.line == end:
            inline = c.text
        else:
            rest.append(c.text)
    if inline is not None:
        body = body + '  ' + inline
    out = [ind + body]
    out.extend(ind + t for t in rest)
    return out


def _weave(stmts, result, ind, container_end):
    """Emit a statement SEQUENCE (program / shape body / block body) with the
    active weaver's comments interleaved. `result` is an optional block result
    expr emitted last; `ind` prefixes every produced line; `container_end` is the
    last line owned by this sequence (its `}` line, or a sentinel for the program).
    Returns the list of produced lines (each already `ind`-prefixed)."""
    w = _WEAVER
    lines = []
    for s in stmts:
        for c in w.before(s.line):                # leading — BEFORE emit_stmt recurses
            lines.append(ind + c.text)
        body = emit_stmt(s)                        # recurses; nested blocks weave via _WEAVER
        lines.extend(_emit_one(s.line, s.end_line, body, ind))
    if result is not None:
        for c in w.before(result.line):
            lines.append(ind + c.text)
        lines.extend(_emit_one(result.line, result.end_line,
                               'result ' + emit(result), ind))
    for c in w.dangling(container_end):
        lines.append(ind + c.text)
    return lines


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
        return P_ATOM if n.op in vocab.UNIT_OPS else P_UNARY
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
        return n.op not in vocab.UNIT_OPS and _ends_open_at(n.operand)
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
        # Guard the left operand against a trailing open @-coord. Under the frozen
        # PEG (and Rust) only add/mul/range are coord-absorbing, so `@` binds
        # tighter than a following set/cmp/pipe op. But the PRE-FREEZE reference
        # parser's `@`-coord is maximally greedy — it swallows EVERY following
        # operator (∩/∪/∖, cmp, |>, …) into the coordinate — so to keep an emitted
        # program in the COMMON SUBSET both front ends parse identically, a left
        # operand whose right spine ends in an open @-coord must be parenthesized
        # regardless of the operator (else e.g. `a @ x ∩ b` reparses pre-freeze as
        # `a @ (x ∩ b)`, a false checker divergence). See RESEARCH.md.
        left = _emit_coord_left(n.left, lp)
        return f'{left} {op} {emit(n.right, rp)}'
    if isinstance(n, A.Pipe):
        return f'{_emit_coord_left(n.left, P_PIPE)} |> {emit(n.right, P_PIPE + 1)}'
    if isinstance(n, A.At):
        return f'{emit(n.base, P_AT)} @ {_emit_coord(n.coord)}'
    if isinstance(n, A.Unary):
        if n.op in vocab.UNIT_OPS:
            # a postfix unit glues to a NUM or to a parenthesized expression
            x = _emit(n.operand)
            bare = isinstance(n.operand, A.Num) and n.operand.val >= 0
            return f'{x}{n.op}' if bare else f'({x}){n.op}'
        if n.op == '√':
            # √ is a whitespace-insensitive prefix op glued to its operand.
            return f'√{emit(n.operand, P_UNARY)}'
        sym = '∂' if n.op in ('∂', 'boundary') else '-'
        sep = '' if sym == '-' else ' '
        return f'{sym}{sep}{emit(n.operand, P_UNARY)}'
    if isinstance(n, A.FieldAcc):
        # A NUMERIC base must be parenthesized: `1.m0` lexes under the frozen
        # grammar as the field access `Field(1, m0)`, but the PRE-FREEZE reference
        # LEXER greedily eats `1.` as a float `1.0` and mis-parses the rest — a
        # false checker divergence (Python invents an unresolved `m0`). `(1).m0`
        # parses identically under both. See RESEARCH.md.
        base = f'({emit(n.base)})' if isinstance(n.base, A.Num) else emit(n.base, P_POSTFIX)
        return f'{base}.{n.name}'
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
        if body.stmts:                                   # multi-line
            if _WEAVER is not None:
                indented = '\n'.join(_weave(body.stmts, body.result, '  ', body.end_line))
            else:
                lines = [emit_stmt(s) for s in body.stmts]
                if body.result is not None:
                    lines.append(f'result {emit(body.result)}')
                indented = '\n'.join('  ' + ln for ln in lines)
            return '{ ' + head + '\n' + indented + '\n}'
        lines = []                                       # zero-local: `{ result expr }`
        if body.result is not None:
            lines.append(f'result {emit(body.result)}')
        return '{ ' + head + '; '.join(lines) + ' }'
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
        ps = ', '.join((p if st is None else f'{p}: {st}')
                       + (f' = {emit(s.defaults[p])}' if p in s.defaults else '')
                       for p, st in s.params)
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
        inside = f' inside:{emit(s.inside, P_POSTFIX)}' if s.inside is not None else ''
        return f'finish {emit(s.target, P_POSTFIX)} with:{emit(s.material, P_POSTFIX)}{inside}{uv}'
    if isinstance(s, A.BreakStmt):
        return f'break {emit(s.target, P_POSTFIX)} with:{emit(s.fracture, P_POSTFIX)}'
    if isinstance(s, A.ReliefStmt):
        mat = f' with:{emit(s.material, P_POSTFIX)}' if s.material is not None else ''
        return f'{s.kind} {emit(s.target, P_POSTFIX)} depth:{emit(s.depth, P_POSTFIX)}{mat}'
    if isinstance(s, A.EmitStmt):
        if s.expr is not None:
            return f'emit {emit(s.expr)}'
        return 'emit [' + ', '.join(emit(x) for x in s.items) + ']'
    if isinstance(s, A.ShapeDef):
        lines, blocks = [], {}
        for (clip, at), run in groupby(s.body, lambda x: (getattr(x, 'clip', ''), getattr(x, 'clip_at', None))):
            run, ind = list(run), '    ' if clip else '  '
            if ' ' in clip:                              # a step with no name, of the next sequence
                blocks[clip] = [emit_stmt(x) for x in run]
                continue
            for x in run:
                if isinstance(x, A.SequenceStmt):
                    x.blocks = blocks
            if clip:                                     # the lines of one `clip NAME = { … }`
                if _WEAVER is not None:
                    lines += ['  ' + c.text for c in _WEAVER.before(at[0])]
                lines.append(f'  clip {clip} = {{')
            lines += (_weave(run, None, ind, run[-1].end_line) if _WEAVER is not None else
                      [ind + emit_stmt(x) for x in run])
            if clip:
                lines.append('  }')
        if _WEAVER is not None:
            lines += ['  ' + c.text for c in _WEAVER.dangling(s.end_line)]
        body = '\n'.join(lines)
        return f'{s.name} = shape {{\n{body}\n}}'
    if isinstance(s, A.SequenceStmt):
        return _emit_sequence(s)
    if isinstance(s, (A.RangesetStmt, A.LoadoutStmt)):
        axis = lambda a: (f'{a.name} over {emit(a.over)}' if a.over is not None else      # noqa: E731
                          f'{a.name} = {emit(a.value)}' if a.value is not None else a.name)
        word, rows = ('rangeset', s.axes) if isinstance(s, A.RangesetStmt) else ('loadout', s.entries)
        return f'{word} {s.name} = [{", ".join(map(axis, rows))}]'
    if isinstance(s, A.ExprStmt):
        return emit(s.expr)      # retired at top level post-freeze; kept for completeness
    raise NotImplementedError(f'emit_stmt: {type(s).__name__}')


def _emit_sequence(s: A.SequenceStmt) -> str:
    blocks = getattr(s, 'blocks', {})
    def step(name):
        return name if name not in blocks else '{\n' + ''.join(f'      {x}\n' for x in blocks[name]) + '    }'
    return f'sequence {s.name} = [\n' + ''.join(f'    {step(x)},\n' for x in s.steps) + '  ]'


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


def emit_program_with_comments(stmts, src: str) -> str:
    """Source-faithful re-emit: same tree as emit_program, with the original
    source's `--` comments preserved (converted to `#`) and re-attached by line.
    Comments are whitespace to the grammar, so the frozen PEG parses this to the
    same statement tree emit_program produces."""
    global _WEAVER
    _WEAVER = _Weaver(_scan_comments(src))
    try:
        units = []
        for s in stmts:
            lines = [c.text for c in _WEAVER.before(s.line)]   # header / leading comments
            body = emit_stmt(s)
            lines.extend(_emit_one(s.line, s.end_line, body, ''))
            units.append('\n'.join(lines))
        tail = _WEAVER.dangling(10 ** 9)                       # footer comments after the last stmt
        if tail:
            units.append('\n'.join(c.text for c in tail))
        return '\n\n'.join(units)
    finally:
        _WEAVER = None


if __name__ == '__main__':
    import sys
    from aitna.parser import parse
    args = [a for a in sys.argv[1:] if not a.startswith('-')]
    src = open(args[0]).read()
    prog = parse(src)
    if '--no-comments' in sys.argv:
        print(emit_program(prog))
    else:
        print(emit_program_with_comments(prog, src))
