"""Which `hull(…)` gives a FLAT region: the reading of the program text.

`hull` gives a `Surface{Planar}` when the text shows that all operands lie in one plane
`z = c`, and a `Solid` in every other case (op-sem §3.6). The checker reads the answer for
the sort, and the evaluator reads the same answer to refuse a flat point set that has the
sort `Solid`. So there is one reader. `parse` calls `mark` on the finished tree, and it
puts `in_plane = True` on the first operand of such a `hull`. The argument `flat:` states
the answer, and it replaces the reading.

The LEVEL of an expression is the number `c`, or None when the text does not show one. A
number is a literal, or arithmetic on literals, directly or through a `let`. A `param`, a
DOF and a binder have no number here, so a parameter never changes the sort.

The operand of a `fill` gets `open_path = True` when the text shows that the path does not
come back to its first point. The checker refuses it. The build refuses the rest.

The Rust twin is `rust/aitna-core/src/level.rs`. The two files keep the same rules in the
same order."""
from __future__ import annotations
import math
from dataclasses import fields, is_dataclass
from typing import Optional

from . import ast as A

# flat shapes and closed paths that a head builds in the plane z = 0
_FLAT = {"disc", "quad", "square", "ngon", "polygon", "annulus", "sector", "plane",
         "circle", "rect"}
# ops that keep a flat shape in its plane, whatever their settings are
_KEEP = {"rotz", "round", "bevel", "offset", "double_sided", "fill"}
# transforms: they keep the two ends of a path together or apart
_MOVES = {"move", "rotx", "roty", "rotz", "rotate", "scale"}
_BUNDLE = {"group", "weld", "fuse", "hull"}
_BUDGET = 20000         # nodes that one `hull` may read
_DEPTH = 64


class _Frame:
    """One lexical scope. A name maps to an expression in this frame, to a `(expr, frame)`
    argument, to an `A.FnStmt`, or to None when the text has no value for it."""
    __slots__ = ("names", "up")

    def __init__(self, up=None):
        self.names, self.up = {}, up

    def find(self, name):
        f = self
        while f is not None:
            if name in f.names:
                return f.names[name], f
            f = f.up
        return None, None


def _declare(frame, stmts):
    for s in stmts:
        if isinstance(s, (A.LetStmt, A.PartStmt, A.AnchorStmt, A.SurfaceStmt)):
            frame.names[s.name] = s.expr
        elif isinstance(s, A.FnStmt):
            frame.names[s.name] = s
        elif isinstance(s, (A.ParamStmt, A.ShapeDef)):
            frame.names[s.name] = None
        elif isinstance(s, A.ImportStmt):
            frame.names[s.alias] = None
        elif isinstance(s, A.JointStmt):
            frame.names[s.name] = None
            if s.dof_name:
                frame.names[s.dof_name] = None


class _Reader:
    def __init__(self):
        self.left = _BUDGET

    def _spend(self, depth):
        self.left -= 1
        return depth < _DEPTH and self.left > 0

    def follow(self, e, fr):
        """The expression behind a name, and its frame."""
        for _ in range(_DEPTH):
            if not isinstance(e, A.Name):
                break
            d, at = fr.find(e.id)
            if isinstance(d, tuple):
                e, fr = d
            elif isinstance(d, A.Node) and not isinstance(d, A.FnStmt):
                e, fr = d, at
            else:
                break
        return e, fr

    def number(self, e, fr, depth=0) -> Optional[float]:
        if not self._spend(depth):
            return None
        e, fr = self.follow(e, fr)
        if isinstance(e, A.Num):
            return None if e.ratio else float(e.val)
        if isinstance(e, A.Unary) and e.op == "neg":
            x = self.number(e.operand, fr, depth + 1)
            return None if x is None else -x
        if isinstance(e, A.Bin) and e.op in ("+", "-", "*", "/"):
            a, b = self.number(e.left, fr, depth + 1), self.number(e.right, fr, depth + 1)
            if a is None or b is None or (e.op == "/" and b == 0.0):
                return None
            return a + b if e.op == "+" else a - b if e.op == "-" \
                else a * b if e.op == "*" else a / b
        return None

    def z_of(self, e, fr, depth) -> Optional[float]:
        """The z of a 3-vector that the text writes out."""
        e, fr = self.follow(e, fr)
        if isinstance(e, A.VecLit) and len(e.items) == 3:
            return self.number(e.items[2], fr, depth + 1)
        return None

    def same(self, exprs, fr, depth) -> Optional[float]:
        out = None
        for e in exprs:
            z = self.level(e, fr, depth + 1)
            if z is None or (out is not None and z != out):
                return None
            out = z
        return out

    def level(self, e, fr, depth=0) -> Optional[float]:
        if not self._spend(depth):
            return None
        e, fr = self.follow(e, fr)
        if isinstance(e, A.VecLit):
            return 0.0 if len(e.items) == 2 else self.z_of(e, fr, depth)
        if isinstance(e, A.ListLit):
            return self.same(e.items, fr, depth)
        if isinstance(e, A.Pipe):
            r = e.right
            if isinstance(r, A.Name):
                return self.call(r.id, [e.left], {}, {}, {}, fr, depth)
            if isinstance(r, A.Call):
                return self.call(r.head, [e.left] + list(r.pos), r.named, r.blocks,
                                 r.clause_expr, fr, depth)
            return None
        if isinstance(e, A.Call):
            return self.call(e.head, e.pos, e.named, e.blocks, e.clause_expr, fr, depth)
        if isinstance(e, A.Bin) and e.op in ("∪", "∩", "∖"):
            return self.same([e.left, e.right], fr, depth)
        if isinstance(e, A.Unary) and e.op in ("∂", "boundary"):
            return self.level(e.operand, fr, depth + 1)
        if isinstance(e, A.Closure):
            inner = _Frame(fr)
            inner.names.update((n, None) for n, _ in e.params)
            return self.level(e.body, inner, depth + 1)
        if isinstance(e, A.Block):
            inner = _Frame(fr)
            _declare(inner, e.stmts)
            return self.level(e.result, inner, depth + 1)
        return None

    def call(self, h, pos, named, blocks, clauses, fr, depth) -> Optional[float]:
        d, at = fr.find(h)
        if isinstance(d, A.FnStmt):
            if blocks or clauses:
                return None
            inner = _Frame(at)
            for i, (n, _) in enumerate(d.params):
                a = named.get(n, pos[i] if i < len(pos) else None)
                inner.names[n] = None if a is None else (a, fr)
            return self.level(d.body, inner, depth + 1)
        if "of" in blocks or "of" in clauses:
            return self.stamp(h, pos, named, blocks.get("of", clauses.get("of")),
                              set(blocks) | set(clauses), fr, depth)
        if blocks or clauses:
            return None
        if h in _FLAT:
            return None if h == "plane" and set(named) - {"size"} else 0.0
        if h in _KEEP and pos:
            return self.level(pos[0], fr, depth + 1)
        if h in _BUNDLE:
            return self.same(pos, fr, depth)
        if h == "move" and len(pos) == 2 and not named:
            a, b = self.level(pos[0], fr, depth + 1), self.z_of(pos[1], fr, depth)
            return None if a is None or b is None else a + b
        if h == "scale" and len(pos) == 2 and not named:
            a = self.level(pos[0], fr, depth + 1)
            if a is None or a == 0.0:
                return a
            k, kf = self.follow(pos[1], fr)
            k = self.z_of(k, kf, depth) if isinstance(k, A.VecLit) \
                else self.number(k, kf, depth + 1)
            return None if k is None else a * k
        if h == "point":
            return self.number(pos[2], fr, depth + 1) if len(pos) == 3 \
                else self.level(pos[0], fr, depth + 1) if len(pos) == 1 else None
        if h == "segment":
            return self.same(pos, fr, depth)
        if h in ("polyline", "catmull") and len(pos) == 1:
            return self.level(pos[0], fr, depth + 1)
        if h == "arc" and (pos or "center" in named):
            return self.level(pos[0] if pos else named["center"], fr, depth + 1)
        if h == "elbow" and all(k in named for k in ("from", "via", "to")):
            return self.same([named[k] for k in ("from", "via", "to")], fr, depth)
        return None

    def stamp(self, h, pos, named, body, words, fr, depth) -> Optional[float]:
        """A stamper whose copies stay in the plane of the body."""
        if words != {"of"}:
            return None
        shift = 0.0
        if h in ("radial", "linear", "grid") and "at" in named:
            shift = self.z_of(named["at"], fr, depth)
        if h == "linear":
            off = named.get("offset", pos[1] if len(pos) > 1 else None)
            if off is not None and self.z_of(off, fr, depth) != 0.0:
                return None
        elif h == "mirror":
            ax = named.get("axis", pos[0] if pos else None)
            if "normal" in named or ax is not None \
                    and not (isinstance(ax, A.Name) and ax.id in ("x", "y")):
                return None
        elif h not in ("radial", "grid", "map"):
            return None
        z = self.level(body, fr, depth + 1)
        return None if z is None or shift is None else z + shift


    def is_open(self, e, fr, depth=0) -> bool:
        """Does the text show that the ends of a path are apart?"""
        if not self._spend(depth):
            return False
        e, fr = self.follow(e, fr)
        if isinstance(e, A.Pipe):
            h = e.right.id if isinstance(e.right, A.Name) else getattr(e.right, "head", None)
            return h in _MOVES and self.is_open(e.left, fr, depth + 1)
        if not isinstance(e, A.Call) or fr.find(e.head)[1] is not None:
            return False
        if e.head in ("segment", "elbow"):
            return True
        if e.head == "arc" and len(e.pos) == 4:
            a, b = (self.number(x, fr, depth + 1) for x in e.pos[2:])
            return a is not None and b is not None and abs(abs(b - a) - math.tau) > 1e-6
        if e.head in ("polyline", "catmull") and len(e.pos) == 1 \
                and isinstance(e.pos[0], A.ListLit) and len(e.pos[0].items) > 1:
            (p, pf), (q, qf) = (self.follow(e.pos[0].items[i], fr) for i in (0, -1))
            if isinstance(p, A.VecLit) and isinstance(q, A.VecLit):
                for x, y in zip(p.items, q.items):
                    a, b = self.number(x, pf, depth + 1), self.number(y, qf, depth + 1)
                    if a is not None and b is not None and abs(a - b) > 1e-9:
                        return True
        return False


def _set(operands, named, fr):
    """The mark is on the first operand, and it holds for all of them."""
    word = getattr(named.get("flat"), "id", None)
    operands[0].in_plane = word == "true" if word in ("true", "false") \
        else _Reader().same(operands, fr, 0) is not None


def _visit(n, fr):
    """Find every `hull` below `n`, with the scopes that are open there."""
    if isinstance(n, A.ShapeDef):
        fr = _Frame(fr)
        _declare(fr, n.body)
    elif isinstance(n, A.FnStmt):
        fr = _Frame(fr)
        fr.names.update((p, None) for p, _ in n.params)
    elif isinstance(n, A.Closure):
        fr = _Frame(fr)
        fr.names.update((p, None) for p, _ in n.params)
    elif isinstance(n, A.Block):
        fr = _Frame(fr)
        _declare(fr, n.stmts)
    elif isinstance(n, A.Pipe):
        r = n.right
        if isinstance(r, A.Name) and r.id == "hull":
            _set([n.left], {}, fr)
        elif isinstance(r, A.Call) and r.head == "hull":
            _set([n.left] + list(r.pos), r.named, fr)
        if (r.id if isinstance(r, A.Name) else getattr(r, "head", None)) == "fill":
            n.left.open_path = _Reader().is_open(n.left, fr)
    elif isinstance(n, A.Call) and n.head == "hull" and n.pos:
        _set(n.pos, n.named, fr)
    elif isinstance(n, A.Call) and n.head == "fill" and n.pos:
        n.pos[0].open_path = _Reader().is_open(n.pos[0], fr)
    for c in _children(n):
        _visit(c, fr)


def _children(n):
    out = []
    for f in fields(n):
        stack = [getattr(n, f.name)]
        while stack:
            v = stack.pop()
            if isinstance(v, A.Node):
                out.append(v)
            elif isinstance(v, (list, tuple)):
                stack.extend(v)
            elif isinstance(v, dict):
                stack.extend(v.values())
    return out


def mark(stmts):
    """Mark the operands of each `hull` and `fill` of a program. Returns `stmts`."""
    top = _Frame()
    _declare(top, stmts)
    for s in stmts:
        if is_dataclass(s):
            _visit(s, top)
    return stmts
