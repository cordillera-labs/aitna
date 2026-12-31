"""The exact range of a joint DOF that a formula gives (AF-433), or None.

A formula is walked once. Each node holds the least and the greatest value over the box of
the declared ranges of the params, and the direction in which the node moves with each param.
Two nodes combine exactly in two cases:

- They share no param. Then each value of one goes with each value of the other.
- Each param that they share moves both, and so the result, in one direction. Then one corner
  of the box holds the least value of both, and the opposite corner the greatest.

Each function here is continuous on the box, so the range is an interval and both ends are
reached. All else is None: a function that jumps (`floor`, `ceil`, `mod`, a comparison), a
function that leaves its domain, a param with no declared range, a param that takes whole
numbers or choices, and a param that a `where` reads. A bound that is wider than the range
would be wrong on the wire, so there is no bound.

The Rust twin is `rust/aitna-core/src/dof_range.rs`: the same operations in the same order.
"""
from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Dict, Optional, Tuple

from . import ast as A
from . import fmath, refgraph

STEP_KINDS = ("count", "index", "bool")
MAX_DEPTH = 64
# A turn of a wave may miss an end of the range by this much: `0..pi / 2` ends at the top.
SLACK = 1e-9


@dataclass
class Node:
    lo: float
    hi: float
    # param -> 1 (the node does not fall as the param grows), -1, or 0 (not known)
    ways: Dict[str, int] = field(default_factory=dict)


def _join(a: Node, b: Node, wa: int, wb: int) -> Optional[Dict[str, int]]:
    """The directions of a result that moves `wa` with `a` and `wb` with `b`, or None when a
    shared param does not move it in one direction."""
    out = {p: w * wa for p, w in a.ways.items()}
    for p, w in b.ways.items():
        way = w * wb
        if p in out and (way == 0 or way != out[p]):
            return None
        out[p] = way
    return out


def _sign(n: Node) -> int:
    return 1 if n.lo >= 0 else -1 if n.hi <= 0 else 0


def _of(values, ways) -> Optional[Node]:
    return None if ways is None else Node(min(values), max(values), ways)


def _neg(a: Node) -> Node:
    return Node(-a.hi, -a.lo, {p: -w for p, w in a.ways.items()})


def _bin(op: str, a: Node, b: Node) -> Optional[Node]:
    if op == "+":
        return _of((a.lo + b.lo, a.hi + b.hi), _join(a, b, 1, 1))
    if op == "-":
        return _of((a.lo - b.hi, a.hi - b.lo), _join(a, b, 1, -1))
    if op == "*":
        return _of((a.lo * b.lo, a.lo * b.hi, a.hi * b.lo, a.hi * b.hi),
                   _join(a, b, _sign(b), _sign(a)))
    if op == "/" and (b.lo > 0 or b.hi < 0):
        return _of((a.lo / b.lo, a.lo / b.hi, a.hi / b.lo, a.hi / b.hi),
                   _join(a, b, _sign(b), -_sign(a)))
    return None


def _wave(a: Node, f, top: float) -> Node:
    """`sin` or `cos`: 1 at `top`, and -1 half a turn from it."""
    half = math.floor((a.lo - (top - math.pi)) / math.pi + SLACK)
    if a.hi <= top + half * math.pi + SLACK:            # one rise, or one fall
        way = 1 if half % 2 == 0 else -1
        ends = (f(a.lo), f(a.hi))
        return Node(min(ends), max(ends), {p: w * way for p, w in a.ways.items()})

    def meets(at):
        return at + math.ceil((a.lo - at) / math.tau) * math.tau <= a.hi

    ends = (f(a.lo), f(a.hi))
    return Node(-1.0 if meets(top + math.pi) else min(ends),
                1.0 if meets(top) else max(ends), {p: 0 for p in a.ways})


def _call1(head: str, a: Node) -> Optional[Node]:
    if head == "sin":
        return _wave(a, fmath.sin, math.pi / 2)
    if head == "cos":
        return _wave(a, fmath.cos, 0.0)
    if head == "abs":
        s = _sign(a)
        ends = (abs(a.lo), abs(a.hi))
        return Node(min(ends) if s else 0.0, max(ends), {p: w * s for p, w in a.ways.items()})
    if head == "acos":
        return _neg(Node(-fmath.acos(a.lo), -fmath.acos(a.hi), a.ways)) \
            if a.lo >= -1 and a.hi <= 1 else None
    if head == "tan":
        n = math.floor((a.lo + math.pi / 2) / math.pi)
        inside = (a.lo > n * math.pi - math.pi / 2 + SLACK
                  and a.hi < n * math.pi + math.pi / 2 - SLACK)
        rise = fmath.tan if inside else None
    else:
        rise = {
            "sqrt": math.sqrt if a.lo >= 0 else None,
            "asin": fmath.asin if a.lo >= -1 and a.hi <= 1 else None,
            "atan": fmath.atan,
            "deg": math.radians,
            "turns": lambda q: q * math.tau,
        }.get(head)
    return Node(rise(a.lo), rise(a.hi), a.ways) if rise is not None else None


_GLYPH = {"√": "sqrt", "°": "deg", "◌": "turns"}


class Names:
    """Which names and expressions of a shape read a param: `refgraph.ref_closure` meets a param.
    Each answer is kept, because a walk asks it at each node, and each joint of a shape reads the
    same names. One object serves all the joints of a shape."""

    def __init__(self, sd, fns):
        self.fns = fns
        self.params = {s.name: s for s in sd.body if isinstance(s, A.ParamStmt)}
        self.lets = refgraph.letmap(sd)
        self.dm = refgraph.defmap(sd)
        self.kept, self.exprs = {}, {}
        # the names that each `where` reads
        self.held = [refgraph.ref_closure(sd, s.expr, self.dm, fns) for s in sd.body
                     if isinstance(s, A.WhereStmt)]

    def _next(self, key) -> list:
        """The names, `(name, False)`, and the `fn`s, `(name, True)`, that `key` reads."""
        name, is_fn = key
        st = self.fns.get(name) if is_fn else None
        body = st.body if st is not None else None if is_fn else self.dm.get(name)
        if body is None:
            return []
        formals = {p[0] for p in st.params} if st is not None else ()
        return [(n, False) for n in refgraph.refd_names(body) if n not in formals] \
            + [(f, True) for f in refgraph.called_names(body) if f in self.fns]

    def _moves(self, key) -> bool:
        if key not in self.kept:
            seen, todo = {key}, [key]
            while todo:
                k = todo.pop()
                if self.kept.get(k) or not k[1] and k[0] in self.params:
                    self.kept[key] = True
                    return True
                if k not in self.kept:
                    new = [n for n in self._next(k) if n not in seen]
                    seen.update(new)
                    todo += new
            self.kept.update(dict.fromkeys(seen, False))
        return self.kept[key]

    def reads_param(self, e) -> bool:
        """`e` is an expression of the shape: this object keeps its answer by its identity."""
        got = self.exprs.get(id(e))
        if got is None:
            if isinstance(e, A.Name):
                got = self._moves((e.id, False))
            else:
                got = isinstance(e, A.Call) and e.head in self.fns and self._moves((e.head, True)) \
                    or any(self.reads_param(c) for c in refgraph.child_nodes(e))
            self.exprs[id(e)] = got
        return got


class _Walk:
    def __init__(self, names, env, domain_range):
        self.env, self.domain_range = env, domain_range
        self.params, self.lets, self.reads_param = names.params, names.lets, names.reads_param
        self.depth = 0

    def constant(self, expr, env) -> Optional[Node]:
        try:
            v = env.eval(expr)
            if isinstance(v, (str, tuple, list)):
                return None
            v = float(v)
        except Exception:  # noqa: BLE001 - a formula with no value has no range
            return None
        return Node(v, v)

    def param(self, st) -> Optional[Node]:
        if (st.kind or "").lower() in STEP_KINDS or st.domain is None \
                or self.reads_param(st.domain):
            return None
        pair = self.domain_range(self.env, st.domain)
        if pair is None or not float(pair[0]) <= float(pair[1]):
            return None
        return Node(float(pair[0]), float(pair[1]), {st.name: 1})

    def walk(self, e, bound, env) -> Optional[Node]:
        """The range of `e`. `bound` has the arguments and the `let`s of the `fn` bodies
        around it, or is None in the shape itself. `env` is the scope of its other names."""
        self.depth += 1
        try:
            return self._walk(e, bound, env) if self.depth <= MAX_DEPTH else None
        finally:
            self.depth -= 1

    def _walk(self, e, bound, env) -> Optional[Node]:
        if bound is None and not self.reads_param(e):
            return self.constant(e, env)
        if isinstance(e, A.Num):
            return self.constant(e, env)
        if isinstance(e, A.Name):
            if bound is not None and e.id in bound:
                return bound[e.id]
            if env is self.env:
                if e.id in self.params:
                    return self.param(self.params[e.id])
                if e.id in self.lets:
                    return self.walk(self.lets[e.id], None, env)
            return self.constant(e, env)
        if isinstance(e, A.Unary):
            if isinstance(e.operand, A.Num) and e.op in ("°", "◌"):
                return self.constant(e, env)
            a = self.walk(e.operand, bound, env)
            if a is None:
                return None
            return _neg(a) if e.op == "neg" else _call1(_GLYPH.get(e.op, ""), a)
        if isinstance(e, A.Bin):
            a = self.walk(e.left, bound, env)
            b = self.walk(e.right, bound, env) if a is not None else None
            return _bin(e.op, a, b) if b is not None else None
        if isinstance(e, A.Block):
            if not all(isinstance(s, A.LetStmt) for s in e.stmts):
                return None
            inner = dict(bound or {})
            for s in e.stmts:
                inner[s.name] = self.walk(s.expr, inner, env)
            return self.walk(e.result, inner, env)
        if isinstance(e, A.Call) and not e.blocks and not e.clause_expr:
            return self.call(e, bound, env)
        return None

    def call(self, e, bound, env) -> Optional[Node]:
        fn = env._maybe_fn(e.head) if "." not in e.head else None
        if fn is not None:
            inner = {}
            for i, (name, _sort) in enumerate(fn.stmt.params):
                arg = e.named.get(name, e.pos[i] if i < len(e.pos) else None)
                if arg is None:
                    return None
                inner[name] = self.walk(arg, bound, env)
            return self.walk(fn.stmt.body, inner, fn.env)
        if e.named:
            return None
        args = []
        for p in e.pos:
            a = self.walk(p, bound, env)
            if a is None:
                return None
            args.append(a)
        if e.head in ("min", "max") and len(args) >= 2:
            pick, out = min if e.head == "min" else max, args[0]
            for b in args[1:]:
                out = _of((pick(out.lo, b.lo), pick(out.hi, b.hi)), _join(out, b, 1, 1))
                if out is None:
                    return None
            return out
        return _call1(e.head, args[0]) if len(args) == 1 else None


def dof_range(names, env, expr, domain_range) -> Optional[Tuple[float, float]]:
    """`(lo, hi)` of the formula `expr` of a joint of the shape of `names`, or None. A formula
    that reads no param has one value and no range."""
    w = _Walk(names, env, domain_range)
    if not w.reads_param(expr):
        return None
    n = w.walk(expr, None, env)
    if n is None or not n.ways or not (math.isfinite(n.lo) and math.isfinite(n.hi)):
        return None
    if any(not n.ways.keys().isdisjoint(read) for read in names.held):
        return None
    return n.lo + 0.0, n.hi + 0.0
