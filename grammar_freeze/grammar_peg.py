#!/usr/bin/env python3
"""
grammar_peg — the frozen Aitna grammar (GRAMMAR_SPEC.md r6) as a token-PEG,
grown from token_peg_spike.py to cover the REAL statement grammar so it can be
run over the migrated corpus (the codemod->PEG oracle).

Three layers, as the spec assumes (§6 item 1 / §9):
  1. lex_raw(src)    scannerless lexer; each token carries a `glued` bit
                     (IMMEDIATE_LPAREN/LBRACK & the LABEL colon come from it).
  2. resolve_logical_lines()  the STATEFUL layer: the logical-line rule (§1.6,
                     formerly "rule A") — significant NEWLINE insertion via
                     bracket suppression, cond-2/cond-3, blank-line termination.
  3. p_program()     a pure token-PEG (ordered choice, greedy *, no backtrack-
                     to-fit) implementing §§2-3.

This is the executable form of the frozen grammar. It ports to the Rust `peg`
crate mechanically (reuse the token stream, transcribe the p_* functions).
Returns a structured tree for statements; the oracle only needs accept/reject
here, structural equivalence to the AST is a later step.

Run:  python3 grammar_peg.py            # self-tests
      python3 grammar_peg.py <file>     # parse one post-freeze .aitna file
"""
from __future__ import annotations

import re


# ================================ 1. LEXER ================================
class Tok:
    __slots__ = ('kind', 'val', 'glued', 'line')

    def __init__(self, kind, val, glued, line):
        self.kind, self.val, self.glued, self.line = kind, val, glued, line

    def __repr__(self):
        g = '·' if self.glued else ' '
        return '⏎' if self.kind == 'NEWLINE' else f'{g}{self.kind}:{self.val}'


OPS2 = ('|>', '..', '->', '<=', '>=', '==', '!=')
OPS1 = set('()[]{},:*/+-<>=@.%∂√∪∩∖∅•°◌')
UNIT_OPS = ('°', '◌')      # the postfix angle units: degrees, turns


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
        if c.isdigit() or (c == '.' and i + 1 < n and src[i + 1].isdigit()):
            j = i + 1
            while j < n and src[j].isdigit():
                j += 1
            if j < n and src[j] == '.' and not src.startswith('..', j):
                k = j + 1
                while k < n and src[k].isdigit():
                    k += 1
                if k > j + 1:
                    j = k
            m = re.compile(r'[eE][+-]?([0-9]+)(\.[0-9])?').match(src, j)
            if m and (m[2] or int(m[1]) > 300) or not m and re.compile(r'[eE]([+-]|\b)(?![0-9])').match(src, j):
                raise LexError(f'a bad exponent at line {line}')
            if m:
                j = m.end()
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
        if c in ('▷', '⧐'):                        # unicode pipe twins → canonical '|>'
            push('OP', '|>', start, i + 1, line); i += 1; continue
        two = src[i:i + 2]
        if two in OPS2:
            push('OP', two, start, i + 2, line); i += 2; continue
        if c in OPS1:
            push('OP', c, start, i + 1, line); i += 1; continue
        raise LexError(f'unexpected {c!r} at line {line}')
    return toks


# ---- the logical-line rule (stateful layer): insert significant NEWLINE tokens ----
TRAIL_OPS = {'+', '-', '*', '/', '..', '@', '<=', '>=', '==', '!=', '|>', '=',
             '->', ',', ':', '∪', '∩', '∖', '•'}
LEAD_OPS = {'|>', '->', '.', '=', '+', '-', '*', '/', '..', '@', '<=', '>=',
            '==', '!=', ',', ':', '∪', '∩', '∖', '•'}
CLAUSE_WORDS = {'on', 'of', 'along', 'from', 'over', 'in', 'as', 'reversed', 'flip', 'with'}


def _is_trail(t):    # cond 2
    return t.kind == 'LABEL' or (t.kind == 'OP' and t.val in TRAIL_OPS)


def _is_lead(t):     # cond 3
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
                suppress = True
            elif innermost in ('(', '['):
                suppress = True                        # cond 1: newline-suppressing bracket
            elif gap >= 2:
                suppress = False                       # blank line terminates
            else:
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
JOINT_KINDS = {'hinge', 'spin', 'slide', 'travel'}
ANIM_MODES = {'loop', 'pingpong', 'once'}
CMP_OPS = ('<', '>', '<=', '>=', '==', '!=')
STOP = None   # sentinel: a rule returns None on no-match (PEG failure)


def is_op(t, *vals):
    return t.kind == 'OP' and t.val in vals


def is_word(t, *vals):
    return t.kind == 'NAME' and t.val in vals


def is_label(t, *vals):
    return t.kind == 'LABEL' and (not vals or t.val in vals)


# ---- expression ladder (§3.6) ----
def p_expr(toks, i):
    return p_range(toks, i)


def _binl(toks, i, sub, op_test):
    r = sub(toks, i)
    if not r:
        return None
    node, i = r
    while True:
        t = toks[i]
        op = op_test(t)
        if op is None:
            return (node, i)
        r2 = sub(toks, i + 1)
        if not r2:
            return None
        rhs, i = r2
        node = ('bin', op, node, rhs)


def _binl_range(toks, i, sub):
    # like _binl but for '..': builds a first-class ('range', lo, hi) node (not a
    # ('bin','..',...)), matching the reference AST. Left-assoc: `a..b..c` ->
    # ('range', ('range', a, b), c) [B1 permissive; the checker rejects chains].
    r = sub(toks, i)
    if not r:
        return None
    node, i = r
    while is_op(toks[i], '..'):
        r2 = sub(toks, i + 1)
        if not r2:
            return None
        rhs, i = r2
        node = ('range', node, rhs)
    return (node, i)


def p_range(toks, i):        # Range <- Pipe ('..' Pipe)*   [B1: permissive, checker rejects chains]
    return _binl_range(toks, i, p_pipe)


def p_pipe(toks, i):         # Pipe <- Or ('|>' Or)*   [r7: loosest binary below '..' —
    r = p_or(toks, i)        #  every infix chain binds first, so `a ∪ b |> f` pipes
    if not r:                #  the whole union; a piped OPERAND needs parens]
        return None
    node, i = r
    while is_op(toks[i], '|>'):
        r2 = p_or(toks, i + 1)
        if not r2:
            return None
        rhs, i = r2
        node = ('pipe', node, rhs)
    return (node, i)


def p_or(toks, i):
    return _binl(toks, i, p_and, lambda t: t.val if is_op(t, '∪', '∖') else None)


def p_and(toks, i):
    return _binl(toks, i, p_cmp, lambda t: t.val if is_op(t, '∩') else None)


def p_cmp(toks, i):          # non-associative: at most one comparison
    r = p_add(toks, i)
    if not r:
        return None
    node, i = r
    if is_op(toks[i], *CMP_OPS):
        op = toks[i].val
        r2 = p_add(toks, i + 1)
        if not r2:
            return None
        rhs, i = r2
        return (('bin', op, node, rhs), i)
    return (node, i)


def p_add(toks, i):
    return _binl(toks, i, p_mul, lambda t: t.val if is_op(t, '+', '-') else None)


def p_mul(toks, i):
    return _binl(toks, i, p_at, lambda t: t.val if is_op(t, '*', '/') else None)


def p_at(toks, i):
    r = p_unary(toks, i)
    if not r:
        return None
    node, i = r
    while is_op(toks[i], '@'):
        r2 = p_atcoord(toks, i + 1)
        if not r2:
            return None
        coord, i = r2
        node = ('at', node, coord)
    return (node, i)


def p_atcoord(toks, i):      # AtCoord <- CoordAdd ('..' CoordAdd)*   [greedy, coord owns '..']
    return _binl_range(toks, i, p_coordadd)


def p_coordadd(toks, i):
    return _binl(toks, i, p_coordmul, lambda t: t.val if is_op(t, '+', '-') else None)


def p_coordmul(toks, i):     # operands are Operand (clause-free), no nested @
    return _binl(toks, i, p_operand, lambda t: t.val if is_op(t, '*', '/') else None)


# The canonical spelling of `-` matches the RD reference (parser_postfreeze): 'neg'.
_UNARY_OP = {'-': 'neg'}


def _prefix(toks, i, operand):    # `-` `√` `∂`, or None
    t = toks[i]
    if is_op(t, '-') and not toks[i + 1].glued:         # IMMEDIATE_OPERAND — `- x` is refused
        return None
    r = operand(toks, i + 1) if is_op(t, '-', '√', '∂') else None
    return r and (('unary', _UNARY_OP.get(t.val, t.val), r[0]), r[1])


def p_unary(toks, i):
    if is_op(toks[i], '-', '√', '∂'):
        return _prefix(toks, i, p_unary)
    return p_postfix(toks, i)


def p_operand(toks, i):      # postfix WITHOUT clauses, with prefix ops (§3.6)
    if is_op(toks[i], '-', '√', '∂'):
        return _prefix(toks, i, p_operand)
    return p_postfix(toks, i, clauses=False)


CLAUSE_WORD_SET = {'on', 'along', 'from', 'with', 'of'}


def p_postfix(toks, i, clauses=True):
    r = p_atom(toks, i)
    if not r:
        return None
    node, i = r
    while True:
        t = toks[i]
        if is_op(t, '(') and t.glued:                  # IMMEDIATE_LPAREN — call
            r2 = _call_args(toks, i)
            if not r2:
                return None
            (pos, named), i = r2
            node = ('call', node, pos, named)
            continue
        if is_op(t, '[') and t.glued:                  # IMMEDIATE_LBRACK — subscript
            r2 = p_expr(toks, i + 1)
            if not r2 or not is_op(toks[r2[1]], ']'):
                return None
            node = ('subscript', node, r2[0]); i = r2[1] + 1
            continue
        if is_op(t, '.') and toks[i + 1].kind in ('NAME', 'SORT'):
            node = ('field', node, toks[i + 1].val); i += 2
            continue
        if clauses:
            r2 = _call_clause(toks, i, node)
            if r2:
                node, i = r2
                continue
        return (node, i)


def _call_args(toks, i):     # '(' (arg (',' arg)* ','?)? ')'    i at '('
    j = i + 1
    args, named = [], {}
    if not is_op(toks[j], ')'):
        while True:
            if is_label(toks[j]):
                k = toks[j].val
                r = p_expr(toks, j + 1)
                if not r:
                    return None
                named[k] = r[0]; j = r[1]
            else:
                r = p_expr(toks, j)
                if not r:
                    return None
                args.append(r[0]); j = r[1]
            if is_op(toks[j], ','):
                j += 1
                if is_op(toks[j], ')'):                 # trailing comma
                    break
                continue
            break
    if not is_op(toks[j], ')'):
        return None
    return ((args, named), j + 1)


def _call_clause(toks, i, head):
    t = toks[i]
    if is_word(t, 'of'):
        # of closure | of list | of operand
        nxt = toks[i + 1]
        if is_op(nxt, '{'):
            r = p_closure(toks, i + 1)
        elif is_op(nxt, '['):
            r = p_atom(toks, i + 1)                     # a list literal
        else:
            r = p_operand(toks, i + 1)
        if not r:
            return None
        return (('clause', 'of', head, r[0]), r[1])
    if is_word(t, 'on', 'along', 'from', 'with'):
        r = p_operand(toks, i + 1)
        if not r:
            return None
        return (('clause', t.val, head, r[0]), r[1])
    return None


def p_atom(toks, i):
    t = toks[i]
    if t.kind == 'NUM':
        return _unit(toks, i + 1, ('num', t.val))
    if t.kind == 'STR':
        return (('str', t.val), i + 1)
    if t.kind == 'SORT':
        return (('sort', t.val), i + 1)
    if is_op(t, '∅'):
        return (('empty', None), i + 1)
    if t.kind == 'NAME':
        if t.val == 'empty':                            # EMPTY_LIT — F12: empty(Solid)
            if is_op(toks[i + 1], '(') and toks[i + 1].glued \
               and toks[i + 2].kind == 'SORT' and is_op(toks[i + 3], ')'):
                return (('empty', toks[i + 2].val), i + 4)
            return (('empty', None), i + 1)
        return (('name', t.val), i + 1)
    if is_op(t, '('):                                   # paren: grouping / vector
        return _paren(toks, i)
    if is_op(t, '['):                                   # list literal
        return _list(toks, i)
    if is_op(t, '{'):                                   # closure
        return p_closure(toks, i)
    return None


def _paren(toks, i):
    r = p_expr(toks, i + 1)
    if not r:
        return None
    items = [r[0]]; j = r[1]
    while is_op(toks[j], ','):
        r2 = p_expr(toks, j + 1)
        if not r2:
            return None
        items.append(r2[0]); j = r2[1]
    if not is_op(toks[j], ')'):
        return None
    if len(items) == 1:                                 # grouping: takes a unit
        return _unit(toks, j + 1, items[0])
    return (('vec', items), j + 1)


def _unit(toks, i, node):    # UNIT? after a NUM or a grouping (§3.6); GLUED only
    t = toks[i]
    if not (is_op(t, *UNIT_OPS) and t.glued):
        return (node, i)
    if is_op(toks[i + 1], '(') and toks[i + 1].glued:   # a value takes no arguments
        return None
    return (('unary', t.val, node), i + 1)


def _list(toks, i):
    j = i + 1
    items = []
    if not is_op(toks[j], ']'):
        while True:
            r = p_expr(toks, j)
            if not r:
                return None
            items.append(r[0]); j = r[1]
            if is_op(toks[j], ','):
                j += 1
                if is_op(toks[j], ']'):
                    break
                continue
            break
    if not is_op(toks[j], ']'):
        return None
    return (('list', items), j + 1)


# ---- closures & blocks (§3.8) ----
def p_closure(toks, i):      # '{' (params '->')? block_body '}'    i at '{'
    j = _skip_nl(toks, i + 1)
    params, saved = [], j
    # try closure_params '->'
    pr = _closure_params(toks, j)
    if pr and is_op(toks[pr[1]], '->'):
        params = pr[0]; j = pr[1] + 1
    else:
        j = saved
    rb = p_block_body(toks, j)
    if not rb:
        return None
    body, j = rb
    j = _skip_nl(toks, j)
    if not is_op(toks[j], '}'):
        return None
    return (('closure', params, body), j + 1)


def _closure_params(toks, i):
    # (name, sort_or_None) per binder. The SORT is RETAINED (not discarded): a
    # `Frame`-sorted stamp binder receives the copy's frame value (else the copy
    # index), and E-PORT-PLACED keys on it — see _binding_ann's rationale.
    params = []
    while True:
        t = toks[i]
        if is_label(t):                                 # `p: sort`
            name = t.val; i += 1
            sort = None
            if toks[i].kind in ('SORT', 'NAME'):
                sort = toks[i].val; i += 1
        elif t.kind == 'NAME':
            name = t.val; i += 1
            sort = None
            if is_op(toks[i], ':') and toks[i + 1].kind in ('SORT', 'NAME'):
                sort = toks[i + 1].val; i += 2
        else:
            return None
        params.append((name, sort))
        if is_op(toks[i], ','):
            i += 1
            if is_op(toks[i], '->'):                     # trailing comma
                break
            continue
        break
    return (params, i)


def p_block_body(toks, i):   # NEWLINE* ((local NEWLINE+)* 'result' expr | expr) NEWLINE*
    i = _skip_nl(toks, i)
    locals_ = []
    while True:
        r = _local(toks, i)
        if not r:
            break
        locals_.append(r[0])
        j = _skip_nl(toks, r[1])
        if j == r[1]:                                    # locals must be NEWLINE-separated
            i = r[1]; break
        i = j
    if is_word(toks[i], 'result'):
        r = p_expr(toks, i + 1)
        if not r:
            return None
        body = ('block', locals_, r[0]); i = r[1]
    else:
        if locals_:
            return None                                  # locals require a `result`
        r = p_expr(toks, i)
        if not r:
            return None
        body = ('block', [], r[0]); i = r[1]
    return (body, _skip_nl(toks, i))


def _local(toks, i):
    if is_word(toks[i], 'let'):
        return p_let(toks, i)
    if is_word(toks[i], 'fn'):
        return p_fn(toks, i)
    return None


# ---- helpers for annotated bindings ----
def _binding_ann(toks, i):
    """name (with optional sort annotation): LABEL sort? | NAME (':' sort)?
    Returns (name, sort_or_None, i). The sort is retained because a param/DOF
    kind (`count`, `angle`, `ratio`, …) is geometry-affecting — it drives the
    DOF unit/cyclicity decision in the evaluator (`decide_units`, hinge ratio
    →radians, slide fraction→distance) — so canon must be able to compare it."""
    t = toks[i]
    if is_label(t):
        name = t.val; i += 1
        sort = None
        if toks[i].kind in ('SORT', 'NAME'):
            sort = toks[i].val; i += 1
        return (name, sort, i)
    if t.kind == 'NAME':
        name = t.val; i += 1
        sort = None
        if is_op(toks[i], ':') and toks[i + 1].kind in ('SORT', 'NAME'):
            sort = toks[i + 1].val; i += 2
        return (name, sort, i)
    return None


# ---- statements ----
def p_let(toks, i):          # 'let' (LABEL sort | NAME) '=' expr
    r = _binding_ann(toks, i + 1)
    if not r:
        return None
    name, sort, j = r       # keep the sort annotation (checker validates it: E-SORT)
    if not is_op(toks[j], '='):
        return None
    e = p_expr(toks, j + 1)
    if not e:
        return None
    return (('let', name, sort, e[0]), e[1])


def p_fn(toks, i):           # 'fn' NAME '(' params? ')' (':' sort)? '=' body
    # a param is `name: sort ('=' expr)?`; with a default its tuple has a third item
    if toks[i + 1].kind != 'NAME':
        return None
    name = toks[i + 1].val
    j = i + 2
    if not is_op(toks[j], '('):
        return None
    j += 1
    params = []
    if not is_op(toks[j], ')'):
        while True:
            r = _binding_ann(toks, j)
            if not r:
                return None
            p = (r[0], r[1]); j = r[2]              # (name, sort) — sort retained
            if is_op(toks[j], '='):                 # ('=' expr)?
                d = p_expr(toks, j + 1)
                if not d:
                    return None
                p += (d[0],); j = d[1]
            params.append(p)
            if is_op(toks[j], ','):
                j += 1; continue
            break
    if not is_op(toks[j], ')'):
        return None
    j += 1
    ret = None                                   # optional return-sort annotation
    if is_op(toks[j], ':') and toks[j + 1].kind in ('SORT', 'NAME'):
        ret = toks[j + 1].val; j += 2
    if not is_op(toks[j], '='):
        return None
    b = p_expr(toks, j + 1)
    if not b:
        return None
    return (('fn', name, params, ret, b[0]), b[1])


def p_param(toks, i):        # 'param' labeled_name kind ('in' domain)? ('=' expr)?
    # _binding_ann consumes `p:` (labeled_name) AND the following kind token
    # (kind_name reads exactly where a sort_ann would).
    r = _binding_ann(toks, i + 1)
    if not r:
        return None
    name, kind, j = r        # kind (count/angle/ratio/…) is geometry-affecting — retain it
    domain = None
    if is_word(toks[j], 'in'):
        rd = p_domain(toks, j + 1)
        if not rd:
            return None
        domain = rd[0]; j = rd[1]
    default = None
    if is_op(toks[j], '='):
        rv = p_expr(toks, j + 1)
        if not rv:
            return None
        default = rv[0]; j = rv[1]
    return (('param', name, kind, domain, default), j)


def p_domain(toks, i):       # range | '<' add (',' add)* '>'
    if is_op(toks[i], '<'):
        r = p_add(toks, i + 1)
        if not r:
            return None
        items = [r[0]]; j = r[1]
        while is_op(toks[j], ','):
            r2 = p_add(toks, j + 1)
            if not r2:
                return None
            items.append(r2[0]); j = r2[1]
        if not is_op(toks[j], '>'):
            return None
        return (('choice', items), j + 1)
    return p_range(toks, i)


def p_where(toks, i):
    r = p_expr(toks, i + 1)
    return (('where', r[0]), r[1]) if r else None


def p_named_def(toks, i, tag):   # part/anchor/surface/value:  KW NAME '=' expr
    if toks[i + 1].kind != 'NAME' or not is_op(toks[i + 2], '='):
        return None
    r = p_expr(toks, i + 3)
    return ((tag, toks[i + 1].val, r[0]), r[1]) if r else None


def p_value_def(toks, i):        # NAME '=' expr   (toplevel binding)
    if toks[i].kind != 'NAME' or not is_op(toks[i + 1], '='):
        return None
    r = p_expr(toks, i + 2)
    return (('def', toks[i].val, r[0]), r[1]) if r else None


def p_emit(toks, i):
    r = p_expr(toks, i + 1)
    return (('emit', r[0]), r[1]) if r else None


def p_finish(toks, i):           # 'finish' operand (('with:' | 'inside:') operand | 'uv:' NAME)*
    r = p_operand(toks, i + 1)
    if not r:
        return None
    node, j = r
    material = None; uv = None; inside = None
    while True:
        t = toks[j]
        if is_label(t, 'with') or is_label(t, 'inside'):
            rr = p_operand(toks, j + 1)
            if not rr:
                return None
            j = rr[1]
            if is_label(t, 'with'):
                material = rr[0]
            else:
                inside = rr[0]
        elif is_label(t, 'uv') and toks[j + 1].kind == 'NAME':
            uv = toks[j + 1].val; j += 2
        else:
            break
    # the fifth field is there only with an `inside:`, so no other tree has it
    return (('finish', node, material, uv) + ((inside,) if inside is not None else ()), j)


def p_break(toks, i):            # 'break' operand 'with:' operand
    r = p_operand(toks, i + 1)
    if not r or not is_label(toks[r[1]], 'with'):
        return None
    w = p_operand(toks, r[1] + 1)
    return (('break', r[0], w[0]), w[1]) if w else None


def p_relief(toks, i):           # (emboss|engrave) operand ('depth:'|'with:' operand)*
    r = p_operand(toks, i + 1)
    if not r:
        return None
    node, j = r
    depth = None; material = None
    while True:
        t = toks[j]
        if is_label(t, 'depth'):
            rr = p_operand(toks, j + 1)
            if not rr:
                return None
            depth = rr[0]; j = rr[1]
        elif is_label(t, 'with'):
            rr = p_operand(toks, j + 1)
            if not rr:
                return None
            material = rr[0]; j = rr[1]
        else:
            break
    return (('relief', toks[i].val, node, depth, material), j)


def p_attach(toks, i):           # 'attach' operand (to:|by:|at:|roll: operand | flip)*
    r = p_operand(toks, i + 1)
    if not r:
        return None
    node, j = r
    slots = {'to': None, 'by': None, 'at': None, 'roll': None}
    flip = False
    while True:
        t = toks[j]
        if is_label(t, 'to', 'by', 'at', 'roll'):
            rr = p_operand(toks, j + 1)
            if not rr:
                return None
            slots[t.val] = rr[0]; j = rr[1]
        elif is_word(t, 'flip'):
            flip = True; j += 1
        else:
            break
    return (('attach', node, slots['to'], slots['by'], slots['at'], slots['roll'], flip), j)


def p_joint(toks, i):            # 'joint' NAME '=' kind operand ('on' op)? clause* dof?
    if toks[i + 1].kind != 'NAME' or not is_op(toks[i + 2], '='):
        return None
    name = toks[i + 1].val
    j = i + 3
    if not is_word(toks[j], *JOINT_KINDS):
        return None
    kind = toks[j].val; j += 1
    r = p_operand(toks, j)
    if not r:
        return None
    of = r[0]; j = r[1]                                  # subject operand
    on = None
    if is_word(toks[j], 'on'):
        rr = p_operand(toks, j + 1)
        if not rr:
            return None
        on = rr[0]; j = rr[1]
    to = by = None; reversed_ = False
    while True:
        t = toks[j]
        if is_label(t, 'to', 'by'):
            rr = p_operand(toks, j + 1)
            if not rr:
                return None
            if t.val == 'to':
                to = rr[0]
            else:
                by = rr[0]
            j = rr[1]
        elif is_word(t, 'reversed'):
            reversed_ = True; j += 1
        else:
            break
    dof = None
    if is_op(toks[j], '->'):                             # dof_clause
        rd = _dof(toks, j + 1)
        if not rd:
            return None
        dof, j = rd
    return (('joint', name, kind, of, on, to, by, reversed_, dof), j)


def _dof(toks, i):
    # derived (coupled): NAME '=' expr   ->   ('dof-expr', name, expr)
    if toks[i].kind == 'NAME' and is_op(toks[i + 1], '='):
        r = p_expr(toks, i + 2)
        if not r:
            return None
        return (('dof-expr', toks[i].val, r[0]), r[1])
    # param DOF: labeled_name kind? ('in' domain)? ('rest:' expr)?
    r = _binding_ann(toks, i)                            # name (LABEL form consumes kind)
    if not r:
        return None
    name, kind, j = r
    # NAME form carries the kind as the next bare token (no colon) — capture it;
    # dof_kind drives the evaluator's unit/cyclicity decision, so it is retained.
    if kind is None and toks[j].kind in ('NAME', 'SORT') and not is_word(toks[j], 'in'):
        kind = toks[j].val; j += 1
    domain = None
    if is_word(toks[j], 'in'):
        rd = p_domain(toks, j + 1)
        if not rd:
            return None
        domain = rd[0]; j = rd[1]
    default = None
    if is_label(toks[j], 'rest'):
        rr = p_expr(toks, j + 1)
        if not rr:
            return None
        default = rr[0]; j = rr[1]
    return (('dof', name, kind, domain, default), j)


def p_axis_name(toks, i):        # NAME ('.' NAME)*
    if toks[i].kind != 'NAME':
        return None
    name, j = toks[i].val, i + 1
    while is_op(toks[j], '.') and toks[j + 1].kind == 'NAME':
        name, j = f'{name}.{toks[j + 1].val}', j + 2
    return name, j


def p_animate(toks, i):
    r = p_axis_name(toks, i + 1)
    if not r:
        return None
    name, j = r
    domain = None
    if is_word(toks[j], 'over'):
        r = p_range(toks, j + 1)
        if not r:
            return None
        domain = r[0]; j = r[1]
    elif _starts_bare_domain(toks[j]):
        r = _bare_range(toks, j)
        if not r:
            return None
        domain = r[0]; j = r[1]                           # a first-class ('range', lo, hi)
    mode = period = rate = ease = None
    while True:
        t = toks[j]
        if is_word(t, *ANIM_MODES):
            mode = t.val; j += 1
        elif is_label(t, 'period', 'rate', 'ease'):
            r = p_operand(toks, j + 1)
            if not r:
                return None
            if t.val == 'period':
                period = r[0]
            elif t.val == 'rate':
                rate = r[0]
            else:
                ease = r[0]
            j = r[1]
        elif is_word(t, 'over'):
            r = p_range(toks, j + 1)
            if not r:
                return None
            domain = r[0]; j = r[1]
        else:
            break
    return (('animate', name, domain, mode, period, rate, ease), j)


def p_rangeset(toks, i):            # ('rangeset' | 'loadout') NAME '=' '[' axis (',' axis)* ','? ']'
    """axis: axis_name | axis_name 'over' range | axis_name '=' expr"""
    if toks[i + 1].kind != 'NAME' or not is_op(toks[i + 2], '=') or not is_op(toks[i + 3], '['):
        return None
    axes, j = [], i + 4
    while not is_op(toks[j], ']'):
        r = p_axis_name(toks, j)
        if not r:
            return None
        (name, j), over, value = r, None, None
        if is_word(toks[j], 'over'):
            r = p_range(toks, j + 1)
            if not r:
                return None
            over, j = r
        elif is_op(toks[j], '='):
            r = p_expr(toks, j + 1)
            if not r:
                return None
            value, j = r
        axes.append((name, over, value))
        if is_op(toks[j], ','):
            j += 1
        elif not is_op(toks[j], ']'):
            return None
    return ((toks[i].val, toks[i + 1].val, axes), j + 1) if axes else None


def p_clip(toks, i):             # 'clip' NAME '=' '{' animate_stmt (NEWLINE+ animate_stmt)* '}'
    """The `animate` statements of the block, each with the name of the clip at its end."""
    if toks[i + 1].kind != 'NAME' or not is_op(toks[i + 2], '='):
        return None
    return p_clip_lines(toks, i + 3, toks[i + 1].val)


def p_sequence(toks, i):         # 'sequence' NAME '=' '[' (NAME | clip_lines) (',' …)* ','? ']'
    """The lines of the steps with no name, and then the statement."""
    if toks[i + 1].kind != 'NAME' or not is_op(toks[i + 2], '=') or not is_op(toks[i + 3], '['):
        return None
    name, out, steps, j = toks[i + 1].val, [], [], i + 4
    while not is_op(toks[j], ']'):
        if toks[j].kind == 'NAME':
            step, j = toks[j].val, j + 1
        else:
            step = f'step {len(steps) + 1} of {name}'
            r = p_clip_lines(toks, j, step)
            if not r:
                return None
            out += r[0]; j = r[1]
        steps.append(step)
        if is_op(toks[j], ','):
            j += 1
        elif not is_op(toks[j], ']'):
            return None
    return (out + [('sequence', name, tuple(steps))], j + 1) if steps else None


def p_clip_lines(toks, i, name):
    if not is_op(toks[i], '{'):
        return None
    out, j = [], _skip_nl(toks, i + 1)
    while not is_op(toks[j], '}'):
        r = p_animate(toks, j) if is_word(toks[j], 'animate') else None
        if not r:
            return None
        out.append(r[0] + (name,))
        j = _skip_nl(toks, r[1])
        if j == r[1] and not is_op(toks[j], '}'):
            return None
    return (out, j + 1) if out else None


def _starts_bare_domain(t):
    return t.kind == 'NUM' or is_op(t, '√', '-')


def _bare_range(toks, i):
    r = p_add(toks, i)
    if not r:
        return None
    lo, j = r
    if is_op(toks[j], '..'):
        r2 = p_add(toks, j + 1)
        if r2:
            return (('range', lo, r2[0]), r2[1])
    return None


def p_import(toks, i):
    std = is_word(toks[i + 1], 'std')
    i += std
    if toks[i + 1].kind != 'STR' or toks[i + 1].val.startswith('std:'):
        return None
    path = 'std:' * std + toks[i + 1].val
    j = i + 2
    alias = None
    if is_word(toks[j], 'as') and toks[j + 1].kind == 'NAME':
        alias = toks[j + 1].val; j += 2
    return (('import', path, alias), j)


# ---- statement & program dispatch ----
def p_shape_stmt(toks, i):
    t = toks[i]
    if t.kind == 'NAME':
        v = t.val
        if v == 'param':  return p_param(toks, i)
        if v == 'where':  return p_where(toks, i)
        if v == 'animate':return p_animate(toks, i)
        if v == 'let':    return p_let(toks, i)
        if v == 'fn':     return p_fn(toks, i)
        if v == 'part':   return p_named_def(toks, i, 'part')
        if v == 'anchor': return p_named_def(toks, i, 'anchor')
        if v == 'surface':return p_named_def(toks, i, 'surface')
        if v == 'joint':  return p_joint(toks, i)
        if v == 'attach': return p_attach(toks, i)
        if v == 'finish': return p_finish(toks, i)
        if v == 'break':  return p_break(toks, i)
        if v in ('emboss', 'engrave'): return p_relief(toks, i)
        if v == 'emit':   return p_emit(toks, i)
    return None


def p_toplevel(toks, i):
    t = toks[i]
    if is_word(t, 'import'):
        return p_import(toks, i)
    if is_word(t, 'fn'):
        return p_fn(toks, i)
    if is_word(t, 'let'):
        return p_let(toks, i)
    # shape_def:  NAME '=' 'shape' '{' body '}'
    if t.kind == 'NAME' and is_op(toks[i + 1], '=') and is_word(toks[i + 2], 'shape') \
       and is_op(toks[i + 3], '{'):
        return p_shape_def(toks, i)
    if t.kind == 'NAME' and is_op(toks[i + 1], '='):
        return p_value_def(toks, i)
    return None


def p_shape_def(toks, i):
    name = toks[i].val
    j = i + 4                                            # past NAME '=' 'shape' '{'
    j = _skip_nl(toks, j)
    stmts = []
    while not is_op(toks[j], '}') and toks[j].kind != 'EOF':
        # no reserved words: a statement only here
        clip = p_clip if is_word(toks[j], 'clip') else p_sequence if is_word(toks[j], 'sequence') else None
        r = (clip or (p_rangeset if toks[j].val in ('rangeset', 'loadout') else p_shape_stmt))(toks, j)
        if not r:
            return None
        stmts += r[0] if clip else [r[0]]; j = r[1]
        nj = _skip_nl(toks, j)
        if nj == j and not is_op(toks[j], '}'):
            return None                                  # stmts must be NEWLINE-separated
        j = nj
    if not is_op(toks[j], '}'):
        return None
    return (('shape', name, stmts), j + 1)


def _skip_nl(toks, i):
    while toks[i].kind == 'NEWLINE':
        i += 1
    return i


SIGN_HEADS = {'union': '∪', 'difference': '∖', 'intersect': '∩', 'boundary': '∂'}


def _lower_sign_calls(node):
    """`union(a, b, …)` is the tree of `a ∪ b ∪ …`, `boundary(a)` is the tree of `∂ a`, and a
    pipe puts its left side first (GRAMMAR_SPEC §3.6). Raise on a form with a named argument
    or the wrong count of values."""
    if isinstance(node, list):
        return [_lower_sign_calls(x) for x in node]
    if isinstance(node, dict):
        return {k: _lower_sign_calls(v) for k, v in node.items()}
    if not isinstance(node, tuple):
        return node
    form, args = node, []
    if node[:1] == ('pipe',):
        form, args = node[2], [node[1]]
        if form[0] == 'name' and form[1] in SIGN_HEADS:             # `s |> boundary`
            form = ('call', form, [], {})
    if (isinstance(form, tuple) and form[:1] == ('call',)
            and form[1][0] == 'name' and form[1][1] in SIGN_HEADS):
        _, (_, word), pos, named = form
        op = SIGN_HEADS[word]
        args = [_lower_sign_calls(x) for x in args + pos]
        if named or (len(args) != 1 if op == '∂' else len(args) < 2):
            raise SyntaxError(f'{word}(…) with {len(args)} values and the names {list(named)}')
        if op == '∂':
            return ('unary', op, args[0])
        out = args[0]
        for x in args[1:]:
            out = ('bin', op, out, x)
        return out
    return tuple(_lower_sign_calls(x) for x in node)


def p_program(toks):
    i = _skip_nl(toks, 0)
    stmts = []
    while toks[i].kind != 'EOF':
        r = p_toplevel(toks, i)
        if not r:
            return ('PARSE-FAIL', i, toks[i])
        node, i = r
        stmts.append(node)
        nj = _skip_nl(toks, i)
        if nj == i and toks[i].kind != 'EOF':
            return ('UNCONSUMED', node, toks[i])
        i = nj
    return ('OK', stmts)


def parse_expr(src):
    """Parse a single post-freeze EXPRESSION, return its PEG tree (raise on
    reject or leftover). Used by the structural-equivalence oracle."""
    toks = lex(src)
    i = _skip_nl(toks, 0)
    r = p_expr(toks, i)
    if not r:
        raise SyntaxError(f'expr parse-fail at {toks[i].kind}:{toks[i].val!r}')
    node, j = r
    j = _skip_nl(toks, j)
    if toks[j].kind != 'EOF':
        raise SyntaxError(f'expr leftover at {toks[j].kind}:{toks[j].val!r}')
    return _lower_sign_calls(node)


def parse(src):
    """Parse post-freeze source; raise on reject (for the oracle)."""
    toks = lex(src)
    res = p_program(toks)
    if res[0] == 'OK':
        return _lower_sign_calls(res[1])
    if res[0] == 'UNCONSUMED':
        raise SyntaxError(f'unconsumed at {res[2].kind}:{res[2].val!r} (line {res[2].line})')
    raise SyntaxError(f'parse-fail at {res[2].kind}:{res[2].val!r} (line {res[2].line})')


if __name__ == '__main__':
    import sys
    if len(sys.argv) > 1:
        src = open(sys.argv[1]).read()
        try:
            prog = parse(src)
            print(f'OK — {len(prog)} toplevel(s)')
            for s in prog:
                print('  ', s[0], s[1] if len(s) > 1 else '')
        except SyntaxError as e:
            print('REJECT —', e)
    else:
        # smoke test: positives must parse, negatives must reject
        POS = [
            'p = cyl(0.3, 0.2)',
            'foo = shape {\n  let b: Solid = prism(8, 0.62)\n  part g = b |> bevel(edge, radius: 0.24)\n  finish g with:mat\n}',
            'd = x @ 1..2..3',               # B1: parses (checker rejects the chain)
            'e = empty(Solid)',
            'j = a @ (u, v)',
        ]
        NEG = [
            'p = cyl (0.3, 0.2)',            # spaced paren — not a call
            'p = cyl 0.3 0.2',               # juxtaposition retired
            'w = 0.1 < r < 0.5',             # chained compare
            'p = f(empty Solid)',            # F12: needs empty(Solid)
        ]
        fails = 0
        for src in POS:
            try:
                parse(src); print(f'  [ok ] {src!r}')
            except SyntaxError as ex:
                fails += 1; print(f'  [FAIL accept] {src!r} -> {ex}')
        for src in NEG:
            try:
                parse(src); fails += 1; print(f'  [FAIL reject] {src!r}')
            except SyntaxError:
                print(f'  [ok ] reject {src!r}')
        print('ALL PASS' if not fails else f'{fails} FAILURE(S)')
