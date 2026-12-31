"""The exact outlines of flat regions, and of the solids that stand on one.

The twin of `rust/aitna-core/src/outlines.rs`: the same arithmetic in the same order.
"""
import math

from .. import fmath
from . import curve as _curve
from . import geo as G
from . import hull as _hull
from . import loft as _loft

TAU = 2.0 * math.pi
SOLIDS = ("box", "cyl", "cone", "sphere", "prism")
IDENT = G.Mat4()


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def _mul(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def _sub(a, b):
    return _add(a, _mul(b, -1.0))


def _len(a):
    return math.sqrt(_dot(a, a))


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _axis(i, s=1.0):
    d = [0.0, 0.0, 0.0]
    d[i] = s
    return tuple(d)


def _ngon(r, sides):
    n = max(int(sides), 3)
    # the ring of the mesh starts at +Y
    at = [math.pi / 2.0 + TAU * k / n for k in range(n)]
    return [(r * fmath.cos(a), r * fmath.sin(a), 0.0) for a in at]


def _circle(radius):
    return [G.Arc((0.0, 0.0, 0.0), radius, 0.0, TAU, (1.0, 0.0, 0.0), (0.0, 1.0, 0.0))]


def _box(q):
    a, b = tuple(map(float, q["min"])), tuple(map(float, q["max"]))
    return tuple(map(min, a, b)), tuple(map(max, a, b))


def columns_of(g):
    """The solids of the kernel that are columns: an outline, and the way from it to the other cap.
    A box is one in three ways."""
    if not isinstance(g, G.Prim):
        return []
    q = g.params
    r, h = float(q.get("r", 0.5)), float(q.get("h", 1.0))

    def at(z, pcs):
        return _curve.transform_pieces(pcs, G.Mat4.translate((0.0, 0.0, z)))
    if g.kind == "cyl":
        return [(at(-h / 2.0, _circle(r)), (0.0, 0.0, h))]
    if g.kind == "prism":
        ring = _ngon(r, q.get("sides", 3))
        return [(at(-h / 2.0, _loft.lines(ring + ring[:1])), (0.0, 0.0, h))]
    if g.kind != "box":
        return []
    a, b = tuple(map(float, q["min"])), tuple(map(float, q["max"]))
    out = []
    for k in (2, 0, 1):
        i, j = (k + 1) % 3, (k + 2) % 3
        ring = []
        for s, t in ((0, 0), (1, 0), (1, 1), (0, 1), (0, 0)):
            c = list(a)
            c[i] = b[i] if s else a[i]
            c[j] = b[j] if t else a[j]
            ring.append(tuple(c))
        out.append((_loft.lines(ring), _axis(k, b[k] - a[k])))
    return out


def outline(g):
    """The exact outline of a flat region or a path: `(pieces, the transform above them)`, or None."""
    mat, base = IDENT, g
    while isinstance(base, G.Xf):
        mat = mat @ base.mat
        base = base.child
    if isinstance(base, G.Prim):
        q = base.params
        if base.kind == "ngon":
            ring = _ngon(float(q.get("r", 0.5)), q.get("sides", 3))
            return _loft.lines(ring + ring[:1]), mat
        if base.kind == "annulus":
            return _circle(float(q.get("outer", 0.5))) + _circle(float(q.get("inner", 0.0))), mat
        if base.kind in SOLIDS:
            return None
    try:
        got = _loft.section(g)
    except ValueError:
        return None
    return None if isinstance(got, str) else got


def _across(n):
    return (1.0, 0.0, 0.0) if abs(n[0]) < 0.9 else (0.0, 1.0, 0.0)


def facing(g):
    """The unit normal of a flat region, on the side that it faces, or None."""
    if isinstance(g, G.Xf):
        n = facing(g.child)
        if n is None:
            return None
        u = _cross(n, _across(n))
        w = _cross(g.mat.xform_dir(u), g.mat.xform_dir(_cross(n, u)))
        return _mul(w, 1.0 / _len(w))
    if isinstance(g, G.Prim):
        return (0.0, 0.0, 1.0)
    if isinstance(g, (G.Bevel, G.Offset)):
        return facing(g.child)
    if isinstance(g, G.Op):
        return facing(g.a)
    if isinstance(g, G.Fill):
        got = outline(g)
        if got is None:
            return None
        pts = [got[1].xform_point(p) for p in _curve.sample_pieces(got[0])]
        w = (0.0, 0.0, 0.0)
        for a, b in zip(pts, pts[1:]):
            w = _add(w, _cross(_sub(a, pts[0]), _sub(b, pts[0])))
        return _mul(w, 1.0 / _len(w)) if _len(w) > 0.0 else None
    if isinstance(g, G.Hull):
        pts = _hull.flat_points(g)
        return None if pts is None else _hull.front(_hull.span(pts)[2], IDENT)
    if isinstance(g, (G.Group, G.Weld)) and g.items:
        all_ = [facing(i) for i in g.items]
        if None in all_ or any(_len(_sub(m, all_[0])) >= 1e-9 for m in all_):
            return None
        return all_[0]
    return None


def is_flat(g):
    if isinstance(g, (G.Xf, G.Bevel, G.Offset)):
        return is_flat(g.child)
    if isinstance(g, G.Prim):
        return g.kind not in SOLIDS
    if isinstance(g, (G.Fill, G.Section)):
        return True
    if isinstance(g, G.Op):
        return is_flat(g.a) and is_flat(g.b)
    if isinstance(g, (G.Weld, G.Group)):
        return bool(g.items) and all(is_flat(i) for i in g.items)
    return isinstance(g, G.Hull) and _loft.is_region(g)
