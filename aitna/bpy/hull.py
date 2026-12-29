"""The value side of `hull` (op-sem §3.6): its operands, the dimension of a point set, and
the outline of a flat one. The Rust twin is `rust/aitna-core/src/hull.rs`. The solid hull
is `realize._hull`."""
from __future__ import annotations
import math

from . import curve as _curve
from . import geo as G
from . import loft as _loft
from .shade import cross as _cross, dot as _dot, sub as _sub

# A point set is FLAT when no point is farther from its best plane than this part of its
# size, and it is a LINE by the same measure. Blender stores float32 (6e-8 relative), so a
# thinner set has no thickness there.
FLAT_REL = 1e-6
# Points this close to a straight edge (a part of the size) are on the edge.
FACET_REL = 2e-7

NO_AREA = ("`hull` has no shape here: there are fewer than three points, or all "
           "points lie on one line. Add a point off the line (§3.6)")
FLAT_SOLID = ("`hull` is a solid here, but all points lie in one plane. For a "
              "solid, move one shape out of the plane. For a flat region, write "
              "`hull(…, flat: true)` (§3.6)")
NOT_FLAT = ("`hull(…, flat: true)` is a flat region, but its points do not lie in one plane. "
            "Move the shapes into one plane, or remove `flat: true` for a solid (§3.6)")
NOT_SEEN = ("`hull(…, flat: true)` takes flat primitives, paths and points, and what you make "
            "from them. It does not take a solid or a `section` (§3.6)")
OPERAND = "`hull` takes solids, flat regions, paths and points, in one list (§3.6)"

# a place on a solid and an appearance value have no points
_NO_POINTS = (G.Mat4, G.MaterialDef, G.TextureDef, G.TexOp, G.Finish, G.SurfaceSel,
              G.SubSurf, G.SideRef, G.Faces, G.Frame, G.FrameSet)


def _norm(a):
    return math.sqrt(_dot(a, a))


def _line_dist(p, a, ab, length):
    return _norm(_cross(ab, _sub(p, a))) / length


def has_points(g) -> bool:
    """Can the realizer read points from `g`?"""
    if isinstance(g, (G.Xf, G.Bevel, G.Offset)):
        return has_points(g.child)
    if isinstance(g, G.Group):
        return all(has_points(x) for x in g.items)
    return isinstance(g, G.GEO_TYPES + (G.LoftN,)) and not isinstance(g, _NO_POINTS)


def items(v, out, loose):
    """The items of a `hull` in the order of the text, and its loose points. Raises
    ValueError for a value that has no points."""
    if isinstance(v, (list, G.Group)):
        for x in (v if isinstance(v, list) else v.items):
            items(x, out, loose)
    elif isinstance(v, tuple) and len(v) == 3 and v[0] == "segment":
        # a `segment` is a bare tuple; the wire carries a geo node
        out.append(G.Path([v[1], v[2]], pieces=[G.Line(v[1], v[2])]))
    elif isinstance(v, tuple) and len(v) in (2, 3) and not isinstance(v[0], str):
        loose.append(tuple(float(c) for c in v) + (0.0,) * (3 - len(v)))
    elif has_points(v):
        out.append(v)
    else:
        raise ValueError(OPERAND)


def span(pts):
    """`(dimensions, size, unit normal)` of a point set, by FLAT_REL."""
    if not pts:
        return 0, 0.0, None
    p0 = pts[0]
    p1 = max(pts, key=lambda p: _norm(_sub(p, p0)))
    ab = _sub(p1, p0)
    size = _norm(ab)
    if size <= 1e-12 * max(abs(c) for c in p0):
        return 0, size, None
    p2 = max(pts, key=lambda p: _line_dist(p, p0, ab, size))
    if _line_dist(p2, p0, ab, size) <= FLAT_REL * size:
        return 1, size, None
    n = _cross(ab, _sub(p2, p0))
    n = tuple(c / _norm(n) for c in n)
    off = max(abs(_dot(n, _sub(p, p0))) for p in pts)
    return (2 if off <= FLAT_REL * size else 3), size, n


def flat_points(g):
    """The sampled points of a flat shape or a path, for `span`. None when the value is a
    solid, or when only the mesh knows its points. A boolean gives the points of its
    operands, which lie in the same plane."""
    def all_of(xs):
        got = [flat_points(x) for x in xs]
        return None if any(p is None for p in got) else [q for p in got for q in p]
    if isinstance(g, G.Prim) and g.kind == "polygon":
        return [tuple(p) + (0.0,) * (3 - len(p)) for p in g.params["pts"]]
    if isinstance(g, G.Prim) and g.kind == "annulus":
        g = G.Prim("disc", {"r": g.params["outer"]})
    if isinstance(g, G.Path):
        return g.pts
    if isinstance(g, G.Prim):
        rim = _loft.rim_pieces(g)
        return _curve.sample_pieces(rim) if rim else None
    if isinstance(g, G.Xf):
        pts = flat_points(g.child)
        return None if pts is None else [g.mat.xform_point(p) for p in pts]
    if isinstance(g, (G.Bevel, G.Offset, G.Fill)):
        return flat_points(g.child)
    if isinstance(g, G.Op):
        return all_of([g.a, g.b] if g.op == "union" else [g.a])
    if isinstance(g, G.Loft):
        return all_of([g.a, g.b])
    if isinstance(g, (G.Group, G.Weld, G.Hull)):
        return all_of(g.items)
    return None


def front(n, mat):
    """`n` or `-n`: the front of a flat hull in the frame `mat` (op-sem §3.6). It has a
    positive z there, as a `disc` has. A plane that holds the z axis takes the sign from
    y, and then from x."""
    o, *ax = (mat.xform_point(p) for p in ((0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)))
    x, y, z = (_sub(a, o) for a in ax)
    det = mat.linear_det()
    for a, b in ((x, y), (z, x), (y, z)):
        up = _cross(a, b)
        s = _dot(n, up) * det
        if abs(s) > FLAT_REL * _norm(up) * abs(det):
            return n if s > 0.0 else tuple(-c for c in n)
    return n


def outline(pts, n, size):
    """The corners of the hull of a flat set, counter-clockwise about `n`
    (`hull.rs::planar_hull`)."""
    tol = FACET_REL * size
    seed = (1.0, 0.0, 0.0) if abs(n[0]) < 0.9 else (0.0, 1.0, 0.0)
    u = _cross(n, seed)
    u = tuple(c / _norm(u) for c in u)
    v = _cross(n, u)
    q = sorted((_dot(_sub(p, pts[0]), u), _dot(_sub(p, pts[0]), v), i)
               for i, p in enumerate(pts))

    def bulge(o, a, b):
        x, y = b[0] - o[0], b[1] - o[1]
        length = math.sqrt(x * x + y * y)
        return 0.0 if length <= tol else ((a[0] - o[0]) * y - (a[1] - o[1]) * x) / length
    chain = []
    for row in (q, q[::-1]):
        lo = len(chain) + 2
        for p in row:
            while len(chain) >= lo and bulge(chain[-2], chain[-1], p) <= tol:
                chain.pop()
            chain.append(p)
        chain.pop()
    return [pts[c[2]] for c in chain]
