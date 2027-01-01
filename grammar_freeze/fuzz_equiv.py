#!/usr/bin/env python3
"""
fuzz_equiv — randomized PEG<->AST agreement fuzzer.

The retired corpus oracles (structural_equiv / stmt_equiv) proved agreement on
the real corpus files; `same_source_equiv --strict` now owns the corpus lane
(lossless, three-way). This gate covers RANDOMLY GENERATED programs — the
constructs and precedence nestings the corpus never exercises:

    prog = gen_program(Random(seed))         # a random, structurally-valid AST
    src  = emit_postfreeze.emit_program(prog) # print it as post-freeze source
    peg  = grammar_peg.parse(src)             # parse with the frozen grammar
    assert canon_ast_stmt == canon_peg_stmt   # per statement (recurses exprs)

The GENERATED AST is the independent ground truth (no parser produced it), so a
disagreement is a real emitter or grammar bug — a precedence/associativity/greed
mismatch on some construct the corpus happened not to contain. Each iteration is
seeded, so any failure prints a replayable seed.

The generator only builds structurally post-freeze-valid trees (identifiers from
non-reserved pools, vectors arity >= 2, clause values operand-level, etc.); if a
generated form legitimately can't round-trip it's either a generator constraint
to add or — the payoff — a real bug to fix.

Run:  python3 -m grammar_freeze.fuzz_equiv           # 5000 iters
      python3 -m grammar_freeze.fuzz_equiv 20000     # N iters
      python3 -m grammar_freeze.fuzz_equiv --seed 123 # replay one seed (verbose)
"""
from __future__ import annotations
import sys
import random

from aitna import ast as A
from aitna.vocab import kind_name     # a parser gives the kind of a `param` in lower case
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze.ast_canon import canon_ast_stmt, canon_peg_stmt, _first_diff

# ---- non-reserved token pools (synthetic prefixes never collide with keywords) ----
NAMES = ['v0', 'v1', 'v2', 'v3', 'v4', 'aa', 'bb', 'cc', 'hull', 'ring']
HEADS = ['h0', 'h1', 'h2', 'h3', 'mk', 'gen']
FIELDS = ['m0', 'm1', 'top', 'side']
LABELS = ['k0', 'k1', 'k2']
SORTS = ['Solid', 'Surface', 'Path', 'Ratio', 'Angle']
STRS = ['tex', 'lib/parts', 'albedo']
NUMS = [0, 1, 2, 3, 8, 12, 0.5, 0.25, 1.5, 0.1, 100]
BIN = ['+', '-', '*', '/', '∪', '∩', '∖']
UNARY = ['neg', '∂', '°', '◌']
CMP = ['<', '>', '<=', '>=', '==', '!=']
CLAUSE = ['on', 'along', 'from', 'with']
JKIND = ['hinge', 'slide', 'spin', 'travel']
MODE = ['loop', 'pingpong', 'once']
UVS = ['box', 'triplanar', 'generated']


def pick(rng, xs):
    return xs[rng.randrange(len(xs))]


# ------------------------------------------------------------ expression gen
def gen_leaf(rng):
    k = rng.randrange(4)
    if k == 0:
        v = pick(rng, NUMS)
        ratio = rng.random() < 0.15 and 0 < v < 1
        return A.Num(val=v, ratio=ratio)
    if k == 1:
        return A.Name(id=pick(rng, NAMES))
    if k == 2:
        return A.Str(val=pick(rng, STRS))
    sort = pick(rng, SORTS) if rng.random() < 0.7 else None
    return A.EmptyLit(sort=sort)


def gen_postfixable(rng, depth):
    """something a subscript/field/call can hang off (Name or a nested postfix)."""
    if depth <= 0 or rng.random() < 0.5:
        return A.Name(id=pick(rng, NAMES))
    return gen_expr(rng, depth - 1)


def gen_call(rng, depth, allow_clause=True):
    head = pick(rng, HEADS)
    npos = rng.randrange(0, 3)
    pos = [gen_expr(rng, depth - 1) for _ in range(npos)]
    named = {}
    for _ in range(rng.randrange(0, 2)):
        named[pick(rng, LABELS)] = gen_expr(rng, depth - 1)
    clause_expr, blocks = {}, {}
    if allow_clause and depth > 0 and rng.random() < 0.35:
        if rng.random() < 0.5:
            clause_expr[pick(rng, CLAUSE)] = gen_operand(rng, depth - 1)
        else:
            blocks['of'] = A.Closure(params=[], body=gen_expr(rng, depth - 1))
    return A.Call(head=head, pos=pos, named=named, clause_expr=clause_expr, blocks=blocks)


def gen_operand(rng, depth):
    """clause-free operand-ish expr (leaf / unary / postfix without clauses)."""
    if depth <= 0:
        return gen_leaf(rng)
    k = rng.randrange(4)
    if k == 0:
        return gen_leaf(rng)
    if k == 1:
        return A.Unary(op=pick(rng, UNARY), operand=gen_operand(rng, depth - 1))
    if k == 2:
        return gen_call(rng, depth, allow_clause=False)
    return A.Name(id=pick(rng, NAMES))


def gen_expr(rng, depth):
    if depth <= 0:
        return gen_leaf(rng)
    k = rng.randrange(14)
    if k in (0, 1):
        return gen_leaf(rng)
    if k == 2:
        return A.Bin(op=pick(rng, BIN), left=gen_expr(rng, depth - 1), right=gen_expr(rng, depth - 1))
    if k == 3:
        return A.Bin(op=pick(rng, CMP), left=gen_expr(rng, depth - 1), right=gen_expr(rng, depth - 1))
    if k == 4:
        return A.Range(lo=gen_expr(rng, depth - 1), hi=gen_expr(rng, depth - 1))
    if k == 5:
        return A.Unary(op=pick(rng, UNARY), operand=gen_expr(rng, depth - 1))
    if k == 6:
        return A.Pipe(left=gen_expr(rng, depth - 1),
                      right=gen_call(rng, depth - 1, allow_clause=False)
                      if rng.random() < 0.6 else A.Name(id=pick(rng, HEADS)))
    if k == 7:
        return A.At(base=gen_expr(rng, depth - 1), coord=gen_coord(rng, depth - 1))
    if k == 8:
        return gen_call(rng, depth)
    if k == 9:
        return A.Subscript(base=gen_postfixable(rng, depth - 1), index=gen_expr(rng, depth - 1))
    if k == 10:
        return A.FieldAcc(base=gen_postfixable(rng, depth - 1), name=pick(rng, FIELDS))
    if k == 11:
        n = rng.randrange(2, 4)                       # VecLit arity >= 2 (a 1-tuple = grouping)
        return A.VecLit(items=[gen_expr(rng, depth - 1) for _ in range(n)])
    if k == 12:
        n = rng.randrange(0, 3)
        return A.ListLit(items=[gen_expr(rng, depth - 1) for _ in range(n)])
    return gen_closure(rng, depth)


def gen_coord(rng, depth):
    r = rng.random()
    if r < 0.4:
        return A.Num(val=pick(rng, NUMS))
    if r < 0.7:
        n = rng.randrange(2, 4)
        return A.VecLit(items=[gen_expr(rng, depth - 1) for _ in range(n)])
    return gen_expr(rng, depth - 1)


def gen_closure(rng, depth):
    np_ = rng.randrange(0, 3)
    params = [(pick(rng, NAMES), pick(rng, SORTS) if rng.random() < 0.4 else None)
              for _ in range(np_)]
    # dedupe param names (order-preserving) so a closure's binder list is well-formed
    seen, uniq = set(), []
    for nm, srt in params:
        if nm not in seen:
            seen.add(nm); uniq.append((nm, srt))
    if rng.random() < 0.5:
        body = A.Block(stmts=[], result=gen_expr(rng, depth - 1))
    else:
        body = gen_block(rng, depth - 1)
    return A.Closure(params=uniq, body=body)


def gen_block(rng, depth):
    nloc = rng.randrange(0, 3)
    stmts, used = [], set()
    for _ in range(nloc):
        nm = pick(rng, NAMES)
        if nm in used:
            continue
        used.add(nm)
        stmts.append(A.LetStmt(name=nm, ann=None, expr=gen_expr(rng, depth - 1)))
    return A.Block(stmts=stmts, result=gen_expr(rng, depth - 1))


# ------------------------------------------------------------ statement gen
def gen_domain(rng, depth):
    if rng.random() < 0.5:
        return A.Range(lo=A.Num(val=pick(rng, NUMS)), hi=A.Num(val=pick(rng, NUMS)))
    n = rng.randrange(2, 4)
    return A.ChoiceSet(items=[A.Num(val=pick(rng, NUMS)) for _ in range(n)])


def gen_shape_stmt(rng, depth, names):
    def nm():
        return pick(rng, names)
    k = rng.randrange(12)
    if k == 0:
        return A.PartStmt(name=nm(), expr=gen_expr(rng, depth))
    if k == 1:
        return A.AnchorStmt(name=nm(), expr=gen_expr(rng, depth))
    if k == 2:
        return A.SurfaceStmt(name=nm(), expr=gen_expr(rng, depth))
    if k == 3:
        return A.LetStmt(name=nm(), ann=None, expr=gen_expr(rng, depth))
    if k == 4:
        return A.WhereStmt(expr=gen_expr(rng, depth))
    if k == 5:
        dom = gen_domain(rng, depth) if rng.random() < 0.7 else None
        dflt = gen_expr(rng, depth) if rng.random() < 0.5 else None
        return A.ParamStmt(name=nm(), kind=kind_name(pick(rng, SORTS)), domain=dom, default=dflt)
    if k == 6:
        dom = A.Range(lo=A.Num(val=0), hi=A.Num(val=pick(rng, NUMS))) if rng.random() < 0.7 else None
        mode = pick(rng, MODE) if rng.random() < 0.6 else ''
        period = gen_operand(rng, depth) if rng.random() < 0.3 else None
        rate = gen_operand(rng, depth) if (period is None and rng.random() < 0.3) else None
        ease = gen_operand(rng, depth) if rng.random() < 0.3 else None
        return A.AnimateStmt(name=nm(), domain=dom, mode=mode, period=period, rate=rate, ease=ease)
    if k == 7:
        j = A.JointStmt(name=nm(), jkind=pick(rng, JKIND), of=gen_operand(rng, depth))
        if rng.random() < 0.4:
            j.on = gen_operand(rng, depth)
        if rng.random() < 0.4:
            j.to = gen_operand(rng, depth)
        if rng.random() < 0.4:
            j.by = gen_operand(rng, depth)
        j.reversed = rng.random() < 0.3
        rr = rng.random()
        if rr < 0.3:                                  # derived DOF
            j.dof_name = pick(rng, NAMES); j.dof_expr = gen_expr(rng, depth)
        elif rr < 0.6:                                # param DOF
            j.dof_name = pick(rng, NAMES); j.dof_kind = kind_name(pick(rng, SORTS))
            if rng.random() < 0.6:
                j.dof_domain = gen_domain(rng, depth)
            if rng.random() < 0.5:
                j.dof_default = gen_expr(rng, depth)
        return j
    if k == 8:
        a = A.AttachStmt(shape=gen_operand(rng, depth))
        if rng.random() < 0.5:
            a.to = gen_operand(rng, depth)
        if rng.random() < 0.4:
            a.by = gen_operand(rng, depth)
        if rng.random() < 0.3:
            a.at = gen_operand(rng, depth)
        if rng.random() < 0.3:
            a.roll = gen_operand(rng, depth)
        a.flip = rng.random() < 0.3
        return a
    if k == 9:
        uv = pick(rng, UVS) if rng.random() < 0.3 else ''
        inside = gen_operand(rng, depth) if rng.random() < 0.3 else None
        return A.FinishStmt(target=gen_operand(rng, depth), material=gen_operand(rng, depth), uv=uv,
                            inside=inside)
    if k == 10:
        return A.BreakStmt(target=gen_operand(rng, depth), fracture=gen_operand(rng, depth))
    return A.ReliefStmt(kind=pick(rng, ['emboss', 'engrave']), target=gen_operand(rng, depth),
                        depth=gen_operand(rng, depth),
                        material=gen_operand(rng, depth) if rng.random() < 0.4 else None)


def gen_program(rng):
    depth = rng.randrange(2, 5)
    stmts = []
    # a few top-level lets/fns
    for _ in range(rng.randrange(0, 3)):
        if rng.random() < 0.5:
            stmts.append(A.LetStmt(name=pick(rng, NAMES), ann=None, expr=gen_expr(rng, depth)))
        else:
            np_ = rng.randrange(0, 3)
            params, seen = [], set()
            for _ in range(np_):
                p = pick(rng, NAMES)
                if p not in seen:
                    seen.add(p); params.append((p, pick(rng, SORTS) if rng.random() < 0.3 else None))
            body = gen_block(rng, depth) if rng.random() < 0.5 else gen_expr(rng, depth)
            defaults = {p: gen_expr(rng, 1) for p, _ in params if rng.random() < 0.3}
            stmts.append(A.FnStmt(name=pick(rng, HEADS), params=params, ret=None, body=body,
                                  defaults=defaults))
    # one shape def with random body
    body_names = list(NAMES)
    nbody = rng.randrange(1, 6)
    body = [gen_shape_stmt(rng, depth, body_names) for _ in range(nbody)]
    clip = None                          # a run of `animate` lines can stand in a `clip`
    for i, s in enumerate(body, 1):
        if isinstance(s, A.AnimateStmt) and rng.random() < 0.6:
            if clip is None or rng.random() < 0.3:
                clip = (pick(rng, NAMES), (i, 0))
            s.clip, s.clip_at = clip
        else:
            clip = None
    if rng.random() < 0.3:
        seq = A.SequenceStmt(name=pick(rng, NAMES))
        for k in range(1, rng.randrange(2, 5)):
            step = pick(rng, NAMES)
            if rng.random() < 0.5:                       # a step with no name
                step = f"step {k} of {seq.name}"
                for _ in range(rng.randrange(1, 3)):
                    body.append(A.AnimateStmt(name=pick(rng, NAMES), mode="once", clip=step, clip_at=(100 + len(body), 0)
                                              if body[-1:] == [] or getattr(body[-1], "clip", "") != step
                                              else body[-1].clip_at))
            seq.steps.append(step)
            seq.steps_at.append((0, 0))
        body.append(seq)
    if rng.random() < 0.3:
        loadout = rng.random() < 0.5
        def axis():
            end = rng.randrange(3)
            return (A.LoadoutEntry if loadout else A.RangesetAxis)(name=pick(rng, NAMES), over=A.Range(lo=gen_operand(rng, depth), hi=gen_operand(rng, depth))
                              if end == 1 else None, value=gen_operand(rng, depth) if end == 2 else None)
        rows = [axis() for _ in range(rng.randrange(1, 4))]
        body.append(A.LoadoutStmt(name=pick(rng, NAMES), entries=rows) if loadout else A.RangesetStmt(name=pick(rng, NAMES), axes=rows))
    stmts.append(A.ShapeDef(name=pick(rng, HEADS), body=body))
    return stmts


# ------------------------------------------------------------ driver
def run_one(seed):
    """Return None on agreement, else a (stage, detail) failure tuple."""
    rng = random.Random(seed)
    prog = gen_program(rng)
    try:
        src = E.emit_program(prog)
    except Exception as ex:
        return ('emit', f'{type(ex).__name__}: {ex}', None)
    try:
        peg = G.parse(src)
    except SyntaxError as ex:
        return ('peg-reject', str(ex), src)
    if len(prog) != len(peg):
        return ('align', f'{len(prog)} AST vs {len(peg)} PEG stmts', src)
    for a, p in zip(prog, peg):
        try:
            ca, cp = canon_ast_stmt(a), canon_peg_stmt(p)
        except Exception as ex:
            return ('canon', f'{type(ex).__name__}: {ex}', src)
        if ca != cp:
            return ('mismatch', _first_diff(ca, cp), src)
    return None


# hand-built ASTs pinning bugs the fuzzer found, so they stay covered even if the
# generator's RNG stream changes. Each must round-trip emit->parse->canon.
def _regressions():
    N = A.Name; Nu = A.Num
    return [
        # @-coord absorption: `(a @ 0) .. c` must NOT emit as `a @ 0..c`
        ('at-left-of-range', A.Range(lo=A.At(base=N(id='a'), coord=Nu(val=0)), hi=N(id='c'))),
        # right-spine absorption: `(a + b@c) .. d`
        ('spine-at-left-of-range',
         A.Range(lo=A.Bin(op='+', left=N(id='a'), right=A.At(base=N(id='b'), coord=N(id='c'))),
                 hi=N(id='d'))),
        # @-left-of-add: `(a @ 0) + c`
        ('at-left-of-add',
         A.Bin(op='+', left=A.At(base=N(id='a'), coord=Nu(val=0)), right=N(id='c'))),
    ]


def run_regressions():
    bad = []
    for name, expr in _regressions():
        stmt = A.LetStmt(name='v', ann=None, expr=expr)
        src = E.emit_program([stmt])
        try:
            peg = G.parse(src)
        except SyntaxError as ex:
            bad.append((name, f'peg-reject: {ex} | src={src!r}')); continue
        ca, cp = canon_ast_stmt(stmt), canon_peg_stmt(peg[0])
        if ca != cp:
            bad.append((name, f'{_first_diff(ca, cp)} | src={src!r}'))
    return bad


def main(argv=None):
    args = sys.argv[1:] if argv is None else argv
    reg = run_regressions()
    for name, detail in reg:
        print(f'  [REGRESSION FAIL] {name}: {detail}')
    if '--seed' in args:
        seed = int(args[args.index('--seed') + 1])
        rng = random.Random(seed)
        prog = gen_program(rng)
        src = E.emit_program(prog)
        print(f'--- seed {seed} — emitted source ---\n{src}\n--- result ---')
        r = run_one(seed)
        print('AGREE' if r is None else f'{r[0]}: {r[1]}')
        return 0 if r is None else 1

    n = int(args[0]) if args and args[0].isdigit() else 5000
    base = 0x5EED
    fails = []
    for i in range(n):
        seed = base + i
        try:
            r = run_one(seed)
        except Exception as ex:
            r = ('crash', f'{type(ex).__name__}: {ex}', None)
        if r is not None:
            fails.append((seed, r))
            if len(fails) <= 20:
                print(f'  [seed {seed}] {r[0]}: {r[1]}')

    print(f'\n=== FUZZ: {n} programs, {len(fails)} disagreement(s); '
          f'{len(reg)} regression fail(s) ===')
    if fails:
        by = {}
        for _, r in fails:
            by[r[0]] = by.get(r[0], 0) + 1
        print('  by stage:', dict(sorted(by.items(), key=lambda x: -x[1])))
        print(f'  replay:  python3 -m grammar_freeze.fuzz_equiv --seed {fails[0][0]}')
    return 0 if not fails and not reg else 1


if __name__ == '__main__':
    sys.exit(main())
