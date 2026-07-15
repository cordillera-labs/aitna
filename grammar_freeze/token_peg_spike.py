#!/usr/bin/env python3
"""
Token-PEG spike — the architecture the frozen spec assumes (GRAMMAR_SPEC §6 item 1:
"stateful lexer -> clean token stream -> parser"), in the shape that ports to the Rust
`peg` crate (a PEG over `&[Token]`).

Three layers, cleanly split:
  1. lex_raw(src)  -> [Token]    scannerless lexer; each token carries a `glued` bit
                                 (no whitespace before it) — the adjacency flag the
                                 spec calls Tok.ws / tree-sitter's token.immediate.
  2. resolve_logical_lines(raw) -> [Token] the STATEFUL part: inserts significant
                                 NEWLINE tokens per the logical-line rule (§1.6,
                                 formerly "rule A") — bracket-depth suppression, cond-2
                                 trailing-operator / cond-3 leading-continuation, blank-
                                 line termination. After this the parser sees a clean
                                 stream and is itself STATELESS.
  3. p_program(toks)             a pure token-PEG (ordered choice, greedy *, no backtrack-
                                 to-fit). Carries: the @/range greed corner, parenthesized
                                 calls with GLUED `(` (juxtaposition gone), `empty(Solid)`
                                 (F12 fix), and the animate corner (blind-greedy over).

Run:  python3 token_peg_spike.py
"""

# ================================ 1. LEXER ================================
class Tok:
    __slots__ = ('kind', 'val', 'glued', 'line')
    def __init__(self, kind, val, glued, line):
        self.kind, self.val, self.glued, self.line = kind, val, glued, line
    def __repr__(self):
        g = '·' if self.glued else ' '
        return f'{g}{self.kind}:{self.val}' if self.kind != 'NEWLINE' else '⏎'

OPS2 = ('|>', '..', '->', '<=', '>=', '==', '!=')
OPS1 = set('()[]{},:*/+-<>=@.%∂√')

class LexError(Exception):
    pass

def lex_raw(src):
    toks = []
    i, n, line, last_end = 0, len(src), 1, -1
    def push(kind, val, start, end, ln):
        nonlocal last_end
        toks.append(Tok(kind, val, start == last_end, ln))
        last_end = end
    while i < n:
        c = src[i]
        if c in ' \t':
            i += 1; continue
        if c == '\n':
            line += 1; i += 1; continue
        if c == '#':
            while i < n and src[i] != '\n':
                i += 1
            continue
        start = i
        if c.isdigit():
            j = i + 1
            while j < n and src[j].isdigit():
                j += 1
            if j < n and src[j] == '.' and not src.startswith('..', j):
                k = j + 1
                while k < n and src[k].isdigit():
                    k += 1
                if k > j + 1:
                    j = k
            if j < n and src[j] == '%':
                j += 1
            push('NUM', src[i:j], start, j, line); i = j; continue
        if c.isalpha() or c == '_':
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] == '_'):
                j += 1
            word = src[i:j]
            if j < n and src[j] == ':' and not src.startswith('::', j):
                push('LABEL', word, start, j + 1, line); i = j + 1; continue
            push('SORT' if word[0].isupper() else 'NAME', word, start, j, line); i = j; continue
        if c in '"\'':
            j = i + 1
            while j < n and src[j] != c and src[j] != '\n':
                j += 1
            push('STR', src[i + 1:j], start, j + 1, line); i = j + 1; continue
        if c in ('▷', '⧐'):                       # unicode pipe twins → canonical '|>'
            push('OP', '|>', start, i + 1, line); i += 1; continue
        two = src[i:i + 2]
        if two in OPS2:
            push('OP', two, start, i + 2, line); i += 2; continue
        if c in OPS1:
            push('OP', c, start, i + 1, line); i += 1; continue
        raise LexError(f'unexpected {c!r} at line {line}')
    return toks

# ---- the logical-line rule (stateful layer): insert significant NEWLINE tokens ----
TRAIL_OPS = {'+', '-', '*', '/', '..', '@', '<=', '>=', '==', '!=', '|>', '=', '->', ',', ':'}
LEAD_OPS  = {'|>', '->', '.', '=', '+', '-', '*', '/', '..', '@', '<=', '>=', '==', '!=', ',', ':'}
CLAUSE_WORDS = {'on', 'of', 'along', 'from', 'over', 'in', 'as', 'reversed', 'flip', 'with'}

def _is_trail(t):   # cond 2: last token on the line continues it
    return t.kind == 'LABEL' or (t.kind == 'OP' and t.val in TRAIL_OPS)

def _is_lead(t):    # cond 3: first token of next line continues the previous
    return (t.kind == 'LABEL'
            or (t.kind == 'OP' and t.val in LEAD_OPS)
            or (t.kind == 'NAME' and t.val in CLAUSE_WORDS))

def resolve_logical_lines(raw):
    out, stack = [], []
    for idx, t in enumerate(raw):
        if idx > 0:
            prev = raw[idx - 1]
            gap = t.line - prev.line
            innermost = stack[-1] if stack else None
            if gap == 0:
                suppress = True                       # same physical line
            elif innermost in ('(', '['):
                suppress = True                       # cond 1: newline-suppressing bracket
            elif gap >= 2:
                suppress = False                      # blank/comment line terminates
            else:                                     # adjacent lines: cond 2 / cond 3
                suppress = _is_trail(prev) or _is_lead(t)
            if not suppress:
                out.append(Tok('NEWLINE', '', False, prev.line))
        if t.kind == 'OP' and t.val in '([{':
            stack.append(t.val)
        elif t.kind == 'OP' and t.val in ')]}':
            if stack:
                stack.pop()
        out.append(t)
    out.append(Tok('EOF', '', False, raw[-1].line if raw else 1))
    return out

def lex(src):
    return resolve_logical_lines(lex_raw(src))

# ================================ 3. TOKEN-PEG ================================
def is_op(t, *vals):
    return t.kind == 'OP' and t.val in vals

def _binl(toks, i, sub, ops):
    r = sub(toks, i)
    if not r:
        return None
    node, i = r
    while is_op(toks[i], *ops):
        op = toks[i].val
        r2 = sub(toks, i + 1)
        if not r2:
            return None
        rhs, i = r2
        node = ('bin', op, node, rhs)
    return (node, i)

def p_expr(toks, i):      # Expr <- Range
    return p_range(toks, i)

def p_range(toks, i):     # Range <- Pipe ('..' Pipe)?
    r = p_pipe(toks, i)
    if not r:
        return None
    lo, j = r
    if is_op(toks[j], '..'):
        r2 = p_pipe(toks, j + 1)
        if r2:
            hi, k = r2
            return (('range', lo, hi), k)
    return (lo, j)

def p_pipe(toks, i):      # Pipe <- Add ('|>' Add)*   [r7: loosest binary above '..']
    r = p_add(toks, i)
    if not r:
        return None
    node, i = r
    while is_op(toks[i], '|>'):
        r2 = p_add(toks, i + 1)
        if not r2:
            return None
        rhs, i = r2
        node = ('pipe', node, rhs)
    return (node, i)

def p_add(toks, i):
    return _binl(toks, i, p_mul, ('+', '-'))

def p_mul(toks, i):
    return _binl(toks, i, p_at, ('*', '/'))

def p_at(toks, i):        # At <- Unary ('@' AtCoord)*
    r = p_unary(toks, i)
    if not r:
        return None
    node, i = r
    while is_op(toks[i], '@'):
        r2 = p_atcoord(toks, i + 1)
        if not r2:
            return (node, i)
        coord, i = r2
        node = ('at', node, coord)
    return (node, i)

def p_atcoord(toks, i):   # AtCoord <- CoordAdd ('..' CoordAdd)?   (coord OWNS the range)
    r = p_coordadd(toks, i)
    if not r:
        return None
    lo, j = r
    if is_op(toks[j], '..'):
        r2 = p_coordadd(toks, j + 1)
        if r2:
            hi, k = r2
            return (('range', lo, hi), k)
    return (lo, j)

def p_coordadd(toks, i):
    return _binl(toks, i, p_coordmul, ('+', '-'))

def p_coordmul(toks, i):  # operands are Operand — NO nested @ (must parenthesize)
    return _binl(toks, i, p_unary, ('*', '/'))

def p_unary(toks, i):     # Unary <- '-' Unary / Postfix
    if is_op(toks[i], '-'):
        r = p_unary(toks, i + 1)
        if r:
            x, j = r
            return (('neg', x), j)
    return p_postfix(toks, i)

def p_postfix(toks, i):   # Postfix <- Atom (GLUED-'(' args / '.' NAME)*
    r = p_atom(toks, i)
    if not r:
        return None
    node, i = r
    while True:
        t = toks[i]
        if is_op(t, '(') and t.glued:          # GLUED paren = call (juxtaposition gone)
            j = i + 1
            args = []
            if not is_op(toks[j], ')'):
                r2 = p_expr(toks, j)
                if not r2:
                    return None
                a, j = r2
                args.append(a)
                while is_op(toks[j], ','):
                    r3 = p_expr(toks, j + 1)
                    if not r3:
                        return None
                    a, j = r3
                    args.append(a)
            if not is_op(toks[j], ')'):
                return None
            node = ('call', node, args); i = j + 1; continue
        if is_op(t, '.') and toks[i + 1].kind == 'NAME':
            node = ('field', node, toks[i + 1].val); i += 2; continue
        return (node, i)

def p_atom(toks, i):      # Atom <- Num / empty-lit / Name / Sort / '(' Expr ')'
    t = toks[i]
    if t.kind == 'NUM':
        return (('num', t.val), i + 1)
    if t.kind == 'SORT':
        return (('sort', t.val), i + 1)
    if t.kind == 'NAME':
        if t.val == 'empty':                    # F12 fix: empty(Solid), no spaced-SORT juxtaposition
            if is_op(toks[i + 1], '(') and toks[i + 1].glued \
               and toks[i + 2].kind == 'SORT' and is_op(toks[i + 3], ')'):
                return (('empty', toks[i + 2].val), i + 4)
            return (('empty', None), i + 1)
        return (('name', t.val), i + 1)
    if is_op(t, '('):                           # spaced/atom-position paren = grouping
        r = p_expr(toks, i + 1)
        if r:
            node, j = r
            if is_op(toks[j], ')'):
                return (node, j + 1)
    return None

# ---- statements ----
ANIM_MODES = {'loop', 'pingpong', 'once'}
ANIM_KEYS = {'period', 'rate', 'ease'}

def _starts_bare(t):      # r5: bare animate domain starts NUM/√/- only (not '(' or a name)
    return t.kind == 'NUM' or (t.kind == 'OP' and t.val in ('√', '-'))

def p_bare_range(toks, i):   # bare_range <- Add '..' Add  (mandatory '..', r4/F2)
    r = p_add(toks, i)
    if not r:
        return None
    lo, j = r
    if is_op(toks[j], '..'):
        r2 = p_add(toks, j + 1)
        if r2:
            hi, k = r2
            return (('range', lo, hi), k)
    return None

def p_animate(toks, i):
    i += 1
    if toks[i].kind != 'NAME':
        return None
    name = toks[i].val; i += 1
    domain = mode = None; period = rate = ease = None
    mode = ''
    if toks[i].kind == 'NAME' and toks[i].val == 'over':
        r = p_range(toks, i + 1)
        if not r:
            return None
        domain, i = r
    elif _starts_bare(toks[i]):
        r = p_bare_range(toks, i)
        if not r:
            return None
        domain, i = r
    while True:
        t = toks[i]
        if t.kind == 'NAME' and t.val in ANIM_MODES:
            mode = t.val; i += 1; continue
        if t.kind == 'LABEL' and t.val in ANIM_KEYS:
            r = p_unary(toks, i + 1)                 # keyarg value is a single operand
            if not r:
                return None
            val, i = r
            if t.val == 'period': period = val
            elif t.val == 'rate': rate = val
            else: ease = val
            continue
        if domain is None and t.kind == 'NAME' and t.val == 'over':
            r = p_range(toks, i + 1)
            if not r:
                return None
            domain, i = r; continue
        if domain is None and _starts_bare(t):
            r = p_bare_range(toks, i)
            if not r:
                return None
            domain, i = r; continue
        break
    return (('animate', name, domain, mode, period, rate, ease), i)

def p_let(toks, i):
    i += 1
    if toks[i].kind != 'NAME':
        return None
    name = toks[i].val; i += 1
    if not is_op(toks[i], '='):
        return None
    r = p_expr(toks, i + 1)
    if not r:
        return None
    e, i = r
    return (('let', name, e), i)

def p_valuedef(toks, i):     # value_def <- NAME '=' Expr   (top-level binding, §2)
    name = toks[i].val
    r = p_expr(toks, i + 2)
    if not r:
        return None
    e, j = r
    return (('def', name, e), j)

def p_stmt(toks, i):
    t = toks[i]
    if t.kind == 'NAME' and t.val == 'animate':
        return p_animate(toks, i)
    if t.kind == 'NAME' and t.val == 'let':
        return p_let(toks, i)
    if t.kind == 'NAME' and t.val not in ('animate', 'let') and is_op(toks[i + 1], '='):
        return p_valuedef(toks, i)
    return p_expr(toks, i)

def _skip_nl(toks, i):
    while toks[i].kind == 'NEWLINE':
        i += 1
    return i

def p_program(toks):
    i = _skip_nl(toks, 0)
    stmts = []
    while toks[i].kind != 'EOF':
        r = p_stmt(toks, i)
        if not r:
            return ('PARSE-FAIL', i, toks[i])
        node, i = r
        stmts.append(node)
        if toks[i].kind == 'NEWLINE':
            i = _skip_nl(toks, i)
        elif toks[i].kind == 'EOF':
            break
        else:
            return ('UNCONSUMED', node, toks[i])
    return ('OK', stmts)

# ---- pretty ----
def sx(n):
    if not isinstance(n, tuple):
        return str(n)
    tag = n[0]
    if tag in ('num', 'name', 'sort'):
        return n[1]
    if tag == 'empty':
        return f'empty({n[1]})' if n[1] else 'empty'
    if tag == 'neg':
        return f'(- {sx(n[1])})'
    if tag == 'bin':
        return f'({n[1]} {sx(n[2])} {sx(n[3])})'
    if tag == 'at':
        return f'(@ {sx(n[1])} {sx(n[2])})'
    if tag == 'pipe':
        return f'(|> {sx(n[1])} {sx(n[2])})'
    if tag == 'range':
        return f'(.. {sx(n[1])} {sx(n[2])})'
    if tag == 'field':
        return f'(. {sx(n[1])} {n[2]})'
    if tag == 'call':
        return f'(call {sx(n[1])} [{", ".join(sx(a) for a in n[2])}])'
    if tag == 'let':
        return f'(let {n[1]} {sx(n[2])})'
    if tag == 'def':
        return f'(def {n[1]} {sx(n[2])})'
    if tag == 'animate':
        parts = [f'dom={sx(n[2])}' if n[2] else 'dom=-',
                 f'mode={n[3] or "-"}']
        for lbl, v in (('period', n[4]), ('rate', n[5]), ('ease', n[6])):
            if v is not None:
                parts.append(f'{lbl}={sx(v)}')
        return f'(animate {n[1]} {" ".join(parts)})'
    return str(n)

def parse1(src):
    """Parse a one-statement snippet, return a status string + tree/leftover."""
    try:
        toks = lex(src)
    except LexError as e:
        return f'LEX-ERR {e}'
    res = p_program(toks)
    if res[0] == 'OK':
        return 'OK  ' + '  '.join(sx(s) for s in res[1])
    if res[0] == 'UNCONSUMED':
        return f'REJECT (leftover at {res[2].kind}:{res[2].val!r}) — parsed {sx(res[1])}'
    return f'REJECT (parse-fail at {res[2].kind}:{res[2].val!r})'


if __name__ == '__main__':
    def show(title, cases):
        print(f'\n=== {title} ===')
        for src, note in cases:
            print(f'  {src:26} {parse1(src)}')
            if note:
                print(f'  {"":26} └ {note}')

    show('@-coord / range greed (over tokens now)', [
        ('x @ 1..2',        'coord owns the range'),
        ('x @ b * c',       'arith binds into coord'),
        ('(x @ b) * c',     'outer op needs parens'),
        ('x @ b @ c',       'left-assoc chain'),
        ('1..2..3',         'bare: natural reject (leftover ..)'),
        ('x @ 1..2..3',     'B1: parses (x@(1..2))..3 — checker rejects Range..scalar'),
    ])
    show('parenthesized calls + adjacency (juxtaposition gone)', [
        ('cyl(0.3, 0.2)',   'glued ( = call'),
        ('cyl (0.3, 0.2)',  'spaced ( = REJECT (glue the paren)'),
        ('a.b.c',           'field chain'),
        ('f(g(x), y)',      'nested call'),
    ])
    show('pipe: three accepted spellings (|> / ▷ / ⧐) — all normalize', [
        ('x |> f(2)',       'ASCII'),
        ('x ▷ f(2)',        '▷ U+25B7 (canonical source form)'),
        ('x ⧐ f(2)',        '⧐ U+29D0 (reserved rare anchor — reads as |>)'),
    ])
    show('empty(Solid) — F12 fix (no spaced-SORT juxtaposition)', [
        ('empty(Solid)',    'typed empty'),
        ('empty',           'bare empty'),
        ('f(empty, Solid)', 'TWO args'),
        ('f(empty(Solid))', 'ONE typed-empty arg'),
    ])
    show('animate corner (blind-greedy over)', [
        ('animate x over 0..1 loop',      'domain + mode'),
        ('animate x loop over dom',       'any order; bound name'),
        ('animate x -0.5..0.5',           'bare range'),
        ('animate x over 0..1 - 2..3',    'blind-greedy: 0..(1-2) then residual .. REJECTS'),
        ('animate x rate: base - trim',   'r4: rate=base, then stray - trim REJECTS (parenthesize)'),
        ('animate x over 0..1 rate: base','keyarg after domain'),
    ])

    print('\n=== rule-A layer: multi-statement programs (stateful lexer) ===')
    progs = [
        ('newline INSIDE ( ) is suppressed (cond 1) — one statement',
         'a = f(1,\n  2)\nb = a', 'accept'),
        ('trailing operator continues the line (cond 2)',
         'c = 1 +\n  2', 'accept'),
        ('leading |> continues the previous line (cond 3)',
         'd = x\n  |> g(2)', 'accept'),
        ('blank line breaks continuation — dangling `+` is a loud error (intended)',
         'e = 1 +\n\n  2', 'reject'),
    ]
    for note, prog, expect in progs:
        toks = lex(prog)
        stream = ' '.join(repr(t) for t in toks)
        res = p_program(toks)
        got = 'accept' if res[0] == 'OK' else 'reject'
        mark = 'OK' if got == expect else 'MISMATCH!'
        print(f'\n  [{mark}] {note}')
        print(f'    tokens: {stream}')
        if res[0] == 'OK':
            print(f'    parse : {len(res[1])} stmt(s) — {" ; ".join(sx(s) for s in res[1])}')
        else:
            print(f'    parse : reject ({res[0]})')
