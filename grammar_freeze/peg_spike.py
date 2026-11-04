#!/usr/bin/env python3
"""
PEG spike — the `@`-coordinate / `..`-range thorny corner (GRAMMAR_SPEC §3.6, B1/F5).

Goal: show that a mechanically-generatable PEG (ordered choice + greedy ?/*, no
backtrack-to-fit) reproduces the spec's coordinate-greediness law FOR FREE, and that
the B1 residual-`..` disposition falls out cleanly as either a natural parse (permissive)
plus a one-line checker predicate, OR an awkward in-grammar rejection (error-forcing).

This is scannerless PEG over characters. Whitespace is skipped between tokens; the
glued-`(`/`[` adjacency corner (F5/F8) is deliberately out of scope here — this spike
targets the @/range greed. Packrat memo omitted for clarity (it changes speed, not the
language: PEG == recursive descent with ordered choice + greedy repetition).

Precedence ladder (loose->tight), the real spec subset:
    Range -> Or -> Add -> Mul -> At -> Unary -> Postfix -> Atom
with the coordinate sub-ladder AtCoord -> CoordAdd -> CoordMul -> Operand that does
NOT re-enter `@` (a nested @ inside a coord must be parenthesized — matches the spec).
"""

# ---------- primitive matchers (return new index, or None) ----------
def ws(s, i):
    while i < len(s) and s[i] in ' \t':
        i += 1
    return i

def lit(s, i, tok):
    i = ws(s, i)
    return i + len(tok) if s.startswith(tok, i) else None

def p_num(s, i):
    i = ws(s, i); j = i
    while j < len(s) and s[j].isdigit():
        j += 1
    if j == i:
        return None
    # a decimal point, but NOT the range operator `..`
    if j < len(s) and s[j] == '.' and not s.startswith('..', j):
        k = j + 1
        while k < len(s) and s[k].isdigit():
            k += 1
        if k > j + 1:
            j = k
    return (('num', s[i:j]), j)

def p_name(s, i):
    i = ws(s, i); j = i
    if j < len(s) and (s[j].isalpha() or s[j] == '_'):
        j += 1
        while j < len(s) and (s[j].isalnum() or s[j] == '_'):
            j += 1
        return (('name', s[i:j]), j)
    return None

# ---------- the ladder ----------
def p_expr(s, i):  # Expr <- Range
    return p_range(s, i)

def p_range(s, i):  # Range <- Or ('..' Or)?      -- non-associative (single optional ..)
    r = p_or(s, i)
    if not r:
        return None
    lo, j = r
    k = lit(s, j, '..')
    if k is not None:
        r2 = p_or(s, k)
        if r2:
            hi, m = r2
            return (('range', lo, hi), m)
    return (lo, j)

def p_or(s, i):   # (set ops elided for this corner)
    return p_add(s, i)

def _binl(s, i, sub, ops):
    r = sub(s, i)
    if not r:
        return None
    node, j = r
    while True:
        for op in ops:
            k = lit(s, j, op)
            if k is not None:
                r2 = sub(s, k)
                if r2:
                    rhs, m = r2
                    node, j = ('bin', op, node, rhs), m
                    break
        else:
            return (node, j)

def p_add(s, i):  # Add <- Mul (('+'/'-') Mul)*
    return _binl(s, i, p_mul, ['+', '-'])

def p_mul(s, i):  # Mul <- At (('*'/'/') At)*
    return _binl(s, i, p_at, ['*', '/'])

def p_at(s, i):   # At <- Unary ('@' AtCoord)*
    r = p_unary(s, i)
    if not r:
        return None
    node, j = r
    while True:
        k = lit(s, j, '@')
        if k is None:
            return (node, j)
        r2 = p_atcoord(s, k)
        if not r2:
            return (node, j)   # a bare `@` with no coord — leave it (will fail to consume)
        coord, m = r2
        node, j = ('at', node, coord), m

def p_atcoord(s, i):  # AtCoord <- CoordAdd ('..' CoordAdd)?   -- the coord OWNS the range
    r = p_coordadd(s, i)
    if not r:
        return None
    lo, j = r
    k = lit(s, j, '..')
    if k is not None:
        r2 = p_coordadd(s, k)
        if r2:
            hi, m = r2
            return (('range', lo, hi), m)
    return (lo, j)

def p_coordadd(s, i):
    return _binl(s, i, p_coordmul, ['+', '-'])

def p_coordmul(s, i):  # operands are Operand (NO nested @ — must parenthesize)
    return _binl(s, i, p_operand, ['*', '/'])

def p_unary(s, i):   # Unary <- '-' Unary / Postfix
    k = lit(s, i, '-')
    if k is not None:
        r = p_unary(s, k)
        if r:
            x, j = r
            return (('neg', x), j)
    return p_postfix(s, i)

def p_operand(s, i):  # same shape as Unary for this corner
    return p_unary(s, i)

def p_postfix(s, i):  # Postfix <- Atom ('.' Name)*   (calls elided; not this corner)
    r = p_atom(s, i)
    if not r:
        return None
    node, j = r
    while True:
        k = lit(s, j, '.')
        if k is not None and not s.startswith('..', ws(s, j)):
            r2 = p_name(s, k)
            if r2:
                fld, m = r2
                node, j = ('field', node, fld[1]), m
                continue
        return (node, j)

def p_atom(s, i):  # Atom <- Num / Name / '(' Expr ')'
    for f in (p_num, p_name):
        r = f(s, i)
        if r:
            return r
    k = lit(s, i, '(')
    if k is not None:
        r = p_expr(s, k)
        if r:
            node, j = r
            m = lit(s, j, ')')
            if m is not None:
                return (node, m)   # grouping returns the inner node
    return None

# ---------- top-level: parse & require full consumption ----------
def parse(s):
    r = p_expr(s, 0)
    if not r:
        return ('PARSE-FAIL', None)
    node, j = r
    j = ws(s, j)
    if j != len(s):
        return ('UNCONSUMED', (node, s[j:]))   # PEG never re-segments to fit -> leftover = reject
    return ('OK', node)

# ---------- the B1 checker predicate (accept + checker-reject path) ----------
def b1_nonsense(node):
    """`Range .. scalar` is nonsense (Alex): flag a top range whose LEFT endpoint is
    itself an @-coord that consumed a range. One line on the parse tree."""
    return (isinstance(node, tuple) and node[0] == 'range'
            and isinstance(node[1], tuple) and node[1][0] == 'at'
            and isinstance(node[1][2], tuple) and node[1][2][0] == 'range')

# ---------- pretty ----------
def sx(n):
    if not isinstance(n, tuple):
        return str(n)
    tag = n[0]
    if tag == 'num':  return n[1]
    if tag == 'name': return n[1]
    if tag == 'neg':  return f'(- {sx(n[1])})'
    if tag == 'bin':  return f'({n[1]} {sx(n[2])} {sx(n[3])})'
    if tag == 'at':   return f'(@ {sx(n[1])} {sx(n[2])})'
    if tag == 'range':return f'(.. {sx(n[1])} {sx(n[2])})'
    if tag == 'field':return f'(. {sx(n[1])} {n[2]})'
    return str(n)

CASES = [
    ('a @ 1..2',        'coord greedily owns the range'),
    ('edge @ 0.3..0.7', 'sub-path range'),
    ('a @ b * c',       'arithmetic binds INTO the coord'),
    ('(a @ b) * c',     'outer op needs parens'),
    ('a @ 1 + 2',       'coord greedy arithmetic'),
    ('a @ b @ c',       'left-assoc @ chain'),
    ('1..2..3',         'bare: natural reject (range non-assoc, leftover ..)'),
    ('a @ 1..2..3',     'B1: permissive parse -> (a@(1..2))..3'),
]

print(f'{"input":16} {"result":10} tree / note')
print('-' * 78)
for src, note in CASES:
    status, payload = parse(src)
    if status == 'OK':
        tree = sx(payload)
        flag = '   [B1-CHECKER: Range..scalar nonsense -> REJECT]' if b1_nonsense(payload) else ''
        print(f'{src:16} {"parse-OK":10} {tree}{flag}')
    elif status == 'UNCONSUMED':
        node, rest = payload
        print(f'{src:16} {"REJECT":10} parsed {sx(node)!r}, leftover {rest!r} (PEG: no re-segment)')
    else:
        print(f'{src:16} {"REJECT":10} parse failed')
    print(f'{"":16} {"":10} note: {note}')

# ---------- error-forcing variant: reject a@1..2..3 IN THE GRAMMAR ----------
# The ONLY way PEG can reject the residual `..` at parse time is to inspect what the
# left operand already parsed to (a ranged @-coord) and then refuse the outer `..`.
# That predicate is *identical* to b1_nonsense() above — it just moves the rejection
# from the shared checker into the parser. The grammar stops being a clean CFG.
def p_range_strict(s, i):
    r = p_or(s, i)
    if not r:
        return None
    lo, j = r
    k = lit(s, j, '..')
    if k is not None:
        # error-forcing guard: a ranged @-coord on the left forbids an outer `..`
        if isinstance(lo, tuple) and lo[0] == 'at' and isinstance(lo[2], tuple) and lo[2][0] == 'range':
            return None   # <- PARSE FAILURE, by tree inspection (same predicate as the checker)
        r2 = p_or(s, k)
        if r2:
            hi, m = r2
            return (('range', lo, hi), m)
    return (lo, j)

def parse_strict(s):
    r = p_range_strict(s, 0)
    if not r:
        return 'PARSE-FAIL'
    node, j = r
    return 'OK' if ws(s, j) == len(s) else 'UNCONSUMED'

print()
print('error-forcing variant (reject in grammar): a @ 1..2..3  ->', parse_strict('a @ 1..2..3'))
print('  (achieved only by inspecting the parsed subtree — the SAME predicate as the')
print('   checker, relocated into the parser; the grammar is no longer a clean CFG.)')
