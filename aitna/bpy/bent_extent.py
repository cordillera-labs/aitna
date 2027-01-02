"""The points of a bent solid that reach the farthest in a direction (op-sem §3.6, "The bend").

    B(x, y, z) = C(s) + y·X(s) + z·Y(s),    s = x + x0

On a path in ONE plane the axes `X` and `Y` turn about the normal `n` of the plane, so each of them
is a fixed sum of `n` and `n × T`, and no step of a mesh is in them. Then `∂B/∂s = λ·T`, and `λ > 0`
because the kernel refuses a solid that folds. So `d·B` is stationary in `s` only where the path is
square to `d`, at the same `s` for each `(y, z)`. `rust/aitna-core/src/bent_extent.rs` is the twin.
"""
from .. import frame_law as _frame
from . import curve as _curve
from . import geo as G
from . import loft as _loft
from .outlines import _add, _axis, _box, _cross, _dot, _len, _mul, _sub, facing


class No(Exception):
    """There is no proof. `why` is `bend`, `cut` or `bevel`."""

    def __init__(self, why):
        super().__init__(why)
        self.why = why


def _unit(a):
    n = _len(a)
    if n <= 1e-300:
        raise No("bend")
    return _mul(a, 1.0 / n)


def _spans(pc):
    """The directions that hold a piece: it lies in the plane that they span."""
    if isinstance(pc, G.Line):
        return [_sub(pc.b, pc.a)]
    if isinstance(pc, G.Arc):
        return [pc.u, pc.v]
    if isinstance(pc, G.QuadBez):
        return [_sub(pc.p1, pc.p0), _sub(pc.p2, pc.p1)]
    return [pc.c1, pc.c2, pc.c3]


class _Way:
    """The path of a bend: a point, and the direction there, at each length."""

    def __init__(self, g):
        self.pieces = g.path
        if not g.path:
            raise No("bend")
        self.start, total = [], 0.0
        for pc in g.path:
            self.start.append(total)
            total = total + _curve.piece_length(pc)
        self.total = total
        for a, b in zip(g.path, g.path[1:]):
            a, b = _curve.piece_deriv(a, 1.0), _curve.piece_deriv(b, 0.0)
            if _len(_cross(a, b)) > 1e-6 * _len(a) * _len(b) or _dot(a, b) <= 0.0:
                raise No("bend")
        self.t0 = _unit(_curve.piece_deriv(g.path[0], 0.0))
        self.t1 = _unit(_curve.piece_deriv(g.path[-1], 1.0))
        up = None if g.up is None else tuple(map(float, g.up))
        axes = _frame.axes(self.t0) if up is None else _frame.axes_up(self.t0, up)
        if axes is None:
            raise No("bend")
        spans = [v for pc in g.path for v in _spans(pc)]
        most, n = 0.0, None
        for v in spans:
            w = _cross(self.t0, v)
            if _len(w) > most:
                most, n = _len(w), w
        if n is None or most <= 1e-9 * max(map(_len, spans)):
            n = axes[0]     # a straight path: each normal is one
        else:
            n = _unit(n)
            if any(abs(_dot(v, n)) > 1e-9 * _len(v) for v in spans):
                raise No("bend")
            # the axes keep their angle to the plane
            lean = None if up is None else _unit(up)
            closed = _len(_sub(_curve.piece_start(g.path[0]), _curve.piece_end(g.path[-1]))) < 1e-6
            if lean is None and closed:
                lean = (0.0, 0.0, 1.0)      # the seam reads the points of the mesh, and a level ring does not show it
            if lean is not None and abs(_dot(lean, n)) > 1e-9 and _len(_cross(lean, n)) > 1e-9:
                raise No("bend")
        self.n, side = n, _cross(n, self.t0)
        self.x, self.y = [(_dot(a, n), _dot(a, side)) for a in axes]

    def at(self, s):
        """The point and the direction at the length `s`. The path goes on straight at its ends."""
        if s <= 0.0:
            return _add(_curve.piece_start(self.pieces[0]), _mul(self.t0, s)), self.t0
        if s >= self.total:
            return _add(_curve.piece_end(self.pieces[-1]), _mul(self.t1, s - self.total)), self.t1
        i = len(self.pieces) - 1
        while i > 0 and self.start[i] > s:
            i -= 1
        pc = self.pieces[i]
        t = _curve.piece_invert(pc, s - self.start[i], _curve.piece_length(pc))
        return _curve.piece_point(pc, t), _unit(_curve.piece_deriv(pc, t))

    def axes(self, t):
        side = _cross(self.n, t)
        return [_add(_mul(self.n, a), _mul(side, b)) for a, b in (self.x, self.y)]

    def stations(self, a, b, d):
        """`(s, point, direction)` at the two ends, at each joint of the path, where the path is square to
        `d`, and between them."""
        at = [(a, *self.at(a)), (b, *self.at(b))]
        at += [(s, *self.at(s)) for s in [*self.start, self.total] if a < s < b]
        for from_, pc in zip(self.start, self.pieces):
            for t in _curve.piece_stationary(pc, d):
                s = from_ + _curve.piece_partial_length(pc, t)
                if a < s < b:
                    at.append((s, _curve.piece_point(pc, t), _unit(_curve.piece_deriv(pc, t))))
        at.sort(key=lambda q: q[0])
        mid = [(u[0] + v[0]) / 2.0 for u, v in zip(at, at[1:])]
        return at + [(s, *self.at(s)) for s in mid]


def _top(items, d):
    """The items that reach the farthest. An item is `(straight place, bent place, clear)`."""
    h = max(_dot(p, d) for _, p, _ in items)
    size = abs(h)
    for _, p, _ in items:
        size = max(size, _len(p) * _len(d))
    return [i for i in items if _dot(i[1], d) >= h - 1e-10 * size]


def _brick(g):
    """A box as its centre and three half sides."""
    if isinstance(g, G.Prim) and g.kind == "box":
        lo, hi = _box(g.params)
        return _mul(_add(lo, hi), 0.5), [_mul(_axis(i), (hi[i] - lo[i]) / 2.0) for i in range(3)]
    if not isinstance(g, G.Extrude):
        return None
    m, p = None, g.profile
    while isinstance(p, G.Xf):
        m, p = p.mat if m is None else m @ p.mat, p.child
    if not (isinstance(p, G.Prim) and p.kind == "quad"):
        return None
    sides = [_mul(_axis(0), p.params["w"] / 2.0), _mul(_axis(1), p.params["h"] / 2.0)]
    rise, c = _mul(facing(g.profile), float(g.height) / 2.0), (0.0, 0.0, 0.0)
    if m is not None:
        sides, c = [m.xform_dir(v) for v in sides], m.xform_point(c)
    return _add(c, rise), [*sides, rise]


def _level(v):
    """The one axis that `v` lies along, or None."""
    big = [i for i in range(3) if abs(v[i]) > 1e-12 * _len(v)]
    return big[0] if len(big) == 1 else None


def _items(way, x0, g, m, d, side, least):
    def go(g, m):
        if isinstance(g, G.Xf):
            return go(g.child, m @ g.mat)
        if isinstance(g, G.Group) or (isinstance(g, G.Weld) and g.fillet == 0.0):
            return [t for i in g.items for t in go(i, m)]
        if isinstance(g, G.Op) and g.op == "union":
            return go(g.a, m) + go(g.b, m)
        if isinstance(g, G.Op) and g.op == "diff":
            got = go(g.a, m)
            if not got:
                return got
            if abs(float(m.linear_det())) < 1e-15:
                raise No("bend")
            back, s, kept = m.inverse(), least(m), []
            for q, p, c in _top(got, d):
                free = side(g.b, back.xform_point(q))[0] * s
                if free > 1e-9 * max(_len(q), _len(p)):
                    kept.append((q, p, min(c, free)))
            if not kept:
                raise No("cut")
            return kept
        if isinstance(g, G.Bevel) and not _loft.is_rounded(g):
            # one box or one cylinder has no inside edge to fill
            one = g.child
            while isinstance(one, G.Xf):
                one = one.child
            if not isinstance(one, (G.Prim, G.Extrude)):
                raise No("bend")
            cut = abs(g.width) * max(_len(m.xform_dir(_axis(i))) for i in range(3))
            got = go(g.child, m)
            kept = [(q, p, c - cut) for q, p, c in _top(got, d) if c >= cut * (1.0 - 1e-9)]
            if not kept:
                raise No("bevel")
            return kept
        if isinstance(g, G.Prim) and g.kind == "cyl":
            return _rod(g, m)
        brick = _brick(g)
        if brick is None:
            raise No("bend")
        c, sides = m.xform_point(brick[0]), [m.xform_dir(v) for v in brick[1]]
        if sorted(-1 if _level(v) is None else _level(v) for v in sides) != [0, 1, 2]:
            raise No("bend")
        half = [abs(sides[0][i]) + abs(sides[1][i]) + abs(sides[2][i]) for i in range(3)]
        out = []
        for s, p, t in way.stations(c[0] - half[0] + x0, c[0] + half[0] + x0, d):
            x, y = way.axes(t)
            for j in (-1.0, 0.0, 1.0):
                for k in (-1.0, 0.0, 1.0):
                    q = (s - x0, c[1] + j * half[1], c[2] + k * half[2])
                    # the second smallest distance to a side: the nearest edge of the face
                    off = sorted(half[i] - abs(q[i] - c[i]) for i in range(3))
                    out.append((q, _add(p, _add(_mul(x, q[1]), _mul(y, q[2]))), max(off[1], 0.0)))
        return out

    def _rod(g, m):
        u, v, w = (m.xform_dir(_axis(i)) for i in range(3))
        r, half = g.params.get("r", 0.5) * _len(u), g.params.get("h", 1.0) / 2.0 * _len(w)
        if _level(w) != 0 or abs(_len(u) - _len(v)) > 1e-9 * _len(u) or abs(_dot(u, v)) > 1e-9 * _len(u) * _len(v) \
                or max(abs(u[0]), abs(v[0])) > 1e-9 * _len(u):
            raise No("bend")
        c, out = m.xform_point((0.0, 0.0, 0.0)), []
        for s, p, t in way.stations(c[0] - half + x0, c[0] + half + x0, d):
            x, y = way.axes(t)
            a, b = _dot(d, x), _dot(d, y)
            flat = _len((a, b, 0.0))
            # an end that is square to `d` reaches it with the whole disc
            a, b, clear = (0.0, 0.0, r) if flat <= 1e-12 * _len(d) else (
                r * a / flat, r * b / flat, max(half - abs(s - x0 - c[0]), 0.0))
            q = (s - x0, c[1] + a, c[2] + b)
            out.append((q, _add(p, _add(_mul(x, q[1]), _mul(y, q[2]))), clear))
        return out

    return go(g, m)


def farthest(g, d, side, least):
    """`(h, points)` of the `G.Bend` `g` along `d`, or None for no solid. `side` and `least` are
    `extent.side` and `extent._least_scale`."""
    items = _items(_Way(g), float(g.at), g.child, G.Mat4(), d, side, least)
    if not items:
        return None
    return max(_dot(p, d) for _, p, _ in items), [p for _, p, _ in _top(items, d)]
