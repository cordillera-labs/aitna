"""The exact extent of a shape: how far it reaches in a direction, with a proof or not at all.

`h(s, d) = max over s of d·x`. The box of a shape is six calls (`bounds`). No mesh is read: a
number of the value layer does not depend on the tessellation. This is the twin of
`rust/aitna-core/src/extent.rs`, which has the reasons; both must give the same bits, so the
order of the arithmetic is the same.
"""
import math

from .. import fmath
from . import curve as _curve
from . import geo as G
from . import loft as _loft
from . import columns as _columns
from .outlines import (IDENT, TAU, _across, _add, _axis, _box, _cross, _dot, _len, _mul, _ngon, _sub, facing,
                       is_flat, outline)

INF = math.inf
AROUND = 16
# what a node above asks for beside `h`: nothing, points for a boolean, their distance to the
# edges too for a bevel
HEIGHT, POINTS, EDGES = 0, 1, 2


class No(Exception):
    """There is no proof. `why` is `cut`, `intersect`, `bevel`, or the word of an operation whose
    exact extent has no formula here."""

    def __init__(self, why):
        super().__init__(why)
        self.why = why


def _hypot(x, y):
    return math.sqrt(x * x + y * y)


def _zero(x, d):
    return abs(x) <= 1e-12 * _len(d)


def _pull(m, d):
    """`Mᵀd` and `d·t`."""
    o = m.xform_point((0.0, 0.0, 0.0))
    return tuple(_dot(d, m.xform_dir(_axis(i))) for i in range(3)), _dot(d, o)


def _least_scale(m):
    """The least factor by which `m` can shrink a length: a lower bound, exact for a similarity."""
    c = [m.xform_dir(_axis(i)) for i in range(3)]
    n = [_len(v) for v in c]
    square = abs(_dot(c[0], c[1])) + abs(_dot(c[0], c[2])) + abs(_dot(c[1], c[2]))
    most = max(n)
    if square <= 1e-9 * most * most:
        return min(n)
    return abs(float(m.linear_det())) / (3.0 * most * most)


# A touch is `(p, clear)`: a farthest point, and a lower bound of the distance on the surface
# from it to the nearest edge. A reach is `(h, touches)`, and None is an empty shape.
def _reach(h, d, all_):
    size = abs(h)
    for p, _ in all_:
        size = max(size, _len(p) * _len(d))
    return h, [t for t in all_ if _dot(t[0], d) >= h - 1e-10 * size]


def _best(all_, d):
    return _reach(max(_dot(p, d) for p, _ in all_), d, all_) if all_ else None


def _most(items, d):
    return _reach(max(h for h, _ in items), d, [t for _, at in items for t in at]) if items else None


def _cone(r, z, d):
    """The points of a cone between two circles: a cylinder has `r[0] == r[1]`."""
    flat = _hypot(d[0], d[1])
    side = _hypot(z[1] - z[0], r[1] - r[0])
    out = []
    if _zero(flat, d):
        for i in range(2):
            out.append(((0.0, 0.0, z[i]), r[i]))
            for f in (0.5, 0.8, 1.0):
                for k in range(AROUND):
                    a = TAU * k / AROUND
                    c, s = fmath.cos(a), fmath.sin(a)
                    out.append(((f * r[i] * c, f * r[i] * s, z[i]), (1.0 - f) * r[i]))
        return out
    c, s = d[0] / flat, d[1] / flat
    for t in (0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0):
        q, h = r[0] + (r[1] - r[0]) * t, z[0] + (z[1] - z[0]) * t
        out.append(((q * c, q * s, h), side * min(t, 1.0 - t)))
    return out


def _column(ring, z, d):
    """The corners of the solid `ring × [z0, z1]`, and points of the faces that they span."""
    n, out = len(ring), []
    mid = (0.0, 0.0, 0.0)
    for p in ring:
        mid = _add(mid, p)
    mid = _mul(mid, 1.0 / n)
    depth = INF
    for i in range(n):
        a, e = ring[i], _sub(ring[(i + 1) % n], ring[i])
        m = _sub(mid, a)
        depth = min(depth, abs((m[0] * e[1] - m[1] * e[0]) / _len(e)))
    for i, h in enumerate(z):
        def at(p, h=h):
            return (p[0], p[1], h)
        if _zero(d[0], d) and _zero(d[1], d):
            out.append((at(mid), depth))
        for k, a in enumerate(ring):
            out.append((at(a), 0.0))
            for f in (0.5, 0.9):
                out.append((at(_add(mid, _mul(_sub(a, mid), f))), (1.0 - f) * depth))
            b, tall = ring[(k + 1) % n], z[1] - z[0]
            for f in (0.25, 0.5, 0.75):
                q = _add(a, _mul(_sub(b, a), f))
                out.append((at(q), 0.0))
                if i == 0:
                    for g in (0.25, 0.5, 0.75):
                        clear = min(_len(_sub(b, a)) * min(f, 1.0 - f), tall * min(g, 1.0 - g))
                        out.append(((q[0], q[1], z[0] + tall * g), clear))
    return out


def _prim(kind, q, d):
    h, r = float(q.get("h", 1.0)) / 2.0, float(q.get("r", 0.5))
    if kind == "box":
        lo, hi = _box(q)
        ring = [(lo[0], lo[1], 0.0), (hi[0], lo[1], 0.0), (hi[0], hi[1], 0.0), (lo[0], hi[1], 0.0)]
        return _best(_column(ring, (lo[2], hi[2]), d), d)
    if kind == "cyl":
        return _best(_cone((r, r), (-h, h), d), d)
    if kind == "cone":
        return _best(_cone((float(q.get("r0", 0.5)), float(q.get("r1", 0.0))), (-h, h), d), d)
    if kind == "sphere":
        return _best([(_mul(d, r / _len(d)), INF)], d)
    if kind == "prism":
        return _best(_column(_ngon(r, q.get("sides", 3)), (-h, h), d), d)
    raise No("shape")


def _path_range(pieces, m, n):
    n, o = _pull(m, n)
    got = [_curve.piece_linear_range(pc, n, o) for pc in pieces]
    return min(a for a, _ in got), max(b for _, b in got)


def _along(pieces, m, d):
    """Points of the pieces that are farthest along `d`."""
    n, _ = _pull(m, d)
    return [(m.xform_point(_curve.piece_point(pc, t)), 0.0) for pc in pieces
            for t in _curve.piece_stationary(pc, n) + [0.0, 0.25, 0.5, 0.75, 1.0]]


def _inner(g):
    """Points inside a flat region, with their distance to its outline."""
    n = facing(g)
    if n is None:
        return []
    u = _cross(n, _across(n))
    u = _mul(u, 1.0 / _len(u))
    v = _cross(n, u)
    far = [_hull_reach(g, w) for w in (u, _mul(u, -1.0), v, _mul(v, -1.0), n)]
    if None in far:
        return []
    u1, u0, v1, v0, w = far
    out, steps = [], 12
    for i in range(steps + 1):
        for k in range(steps + 1):
            s, t = i / steps, k / steps
            p = _add(_add(_mul(u, -u0 + (u1 + u0) * s), _mul(v, -v0 + (v1 + v0) * t)), _mul(n, w))
            hi = side(g, p)[1]
            if hi < 0.0:
                out.append((p, -hi))
    return out


def _hull_reach(g, d):
    """An upper bound of the extent that needs no proof: the body before each cut. None is unknown."""
    if isinstance(g, G.Xf):
        e, o = _pull(g.mat, d)
        h = _hull_reach(g.child, e)
        return None if h is None else h + o
    if isinstance(g, G.Op):
        x, y = _hull_reach(g.a, d), _hull_reach(g.b, d)
        if g.op == "diff":
            return x
        if g.op == "intersect":
            return min(x, y) if x is not None and y is not None else x if x is not None else y
        return None if x is None or y is None else max(x, y)
    if isinstance(g, G.Bevel):
        return _hull_reach(g.child, d)
    if isinstance(g, G.Offset):
        h = _hull_reach(g.child, d)
        return None if h is None else h + max(g.distance, 0.0) * _len(d)
    if isinstance(g, G.Extrude):
        up = facing(g.profile) if is_flat(g.profile) else (0.0, 0.0, 1.0)
        h = None if up is None else _hull_reach(g.profile, d)
        return None if h is None else h + max(0.0, g.height * _dot(up, d))
    if isinstance(g, (G.Group, G.Weld)):
        all_ = [_hull_reach(i, d) for i in g.items]
        return None if not all_ or None in all_ else max(all_)
    if is_flat(g):
        # `farthest` asks `_inner` for points of a flat region, and `_inner` asks here
        got = outline(g)
        return None if got is None else _best(_along(*got, d), d)[0]
    try:
        r = farthest(g, d)
    except No:
        return None
    return None if r is None else r[0]


def farthest(g, d):
    """How far `g` reaches along `d`: `(h, touches)`, None for an empty shape, or `No`."""
    return _far(g, d, HEIGHT)


def _far(g, d, want):
    try:
        return _reach_of(g, d, want)
    except No as no:
        if no.why not in ("cut", "intersect"):
            raise
        # a boolean that takes each known point can still be a boolean of columns
        got = _columns.farthest(g, d)
        if got is None:
            raise
        found = got[0]
        return None if found is None else (found[0], [(p, 0.0) for p in found[1]])


def _reach_of(g, d, want):
    if isinstance(g, G.Xf):
        e, o = _pull(g.mat, d)
        if _len(e) <= 1e-300:
            raise No("scale")
        s = _least_scale(g.mat)
        r = _far(g.child, e, want)
        return r and (r[0] + o, [(g.mat.xform_point(p), c * s) for p, c in r[1]])
    if isinstance(g, G.Bevel) and not _loft.is_rounded(g):
        r = _far(g.child, d, EDGES)
        if r is None:
            return None
        # the kernel moves the border of each face in by `width`, at every angle of an edge
        cut = abs(g.width)
        at = [(p, c - cut) for p, c in r[1] if c >= cut * (1.0 - 1e-9)]
        if not at:
            raise No("bevel")
        return r[0], at
    if isinstance(g, (G.Group, G.Hull, G.Weld)):
        # the fillet of a `weld` fills a corner, inside the hull of the items
        return _union(g.items, d, want)
    if isinstance(g, G.Op):
        if g.op == "diff":
            r = _far(g.a, d, max(want, POINTS))
            return r and _keep(r, lambda p: side(g.b, p)[0], "cut")
        if g.op != "intersect":
            return _union([g.a, g.b], d, want)
        fail = None
        for x, y in ((g.a, g.b), (g.b, g.a)):
            try:
                r = _far(x, d, max(want, POINTS))
                return r and _keep(r, lambda p, y=y: -side(y, p)[1], "intersect")
            except No as no:
                fail = fail or no
        raise fail
    if isinstance(g, G.Smin):
        x, y = _far(g.a, d, want), _far(g.b, d, want)
        # a piece whose distance is greater by `k` has no part in the blend
        if x is None or y is None or g.k > 0.0 and abs(x[0] - y[0]) < g.k * _len(d):
            raise No("smoothmin")
        return _most([x, y], d)
    if isinstance(g, G.Extrude):
        return _extrude(g.profile, float(g.height), d, want)
    if isinstance(g, G.Revolve):
        return _revolve(g.profile, float(g.angle), d)
    if isinstance(g, G.Sweep):
        return _sweep(g.profile, g.rail, d)
    if isinstance(g, G.Loft):
        a, b = _loft.section(g.a), _loft.section(g.b)
        if isinstance(a, str) or isinstance(b, str):
            raise No("loft")
        return _best(_along(*a, d) + _along(*b, d), d)   # straight between the outlines
    if isinstance(g, G.LoftN):
        if not g.ruled:
            raise No("loft")
        return _best([t for c in g.curves for t in _along(c, IDENT, d)], d)
    if isinstance(g, G.Shell):
        # the wall of a shell stands outside its shape
        grown = _grow(g.child, abs(g.thickness))
        if grown is None:
            raise No("shell")
        return _far(grown, d, want)
    if isinstance(g, G.Offset) and g.distance >= 0.0 and not is_flat(g.child):
        out = _mul(d, g.distance / _len(d))
        r = _far(g.child, d, want)
        return r and (r[0] + g.distance * _len(d), [(_add(p, out), c) for p, c in r[1]])
    if isinstance(g, G.MeshData):
        return _best([(tuple(map(float, p)), 0.0) for p in g.verts], d)
    if isinstance(g, G.Path):
        if g.pieces:
            return _best(_along(g.pieces, IDENT, d), d)
        return _best([(tuple(p) + (0.0,) * (3 - len(p)), 0.0) for p in g.pts], d)
    for kind, word in ((G.Offset, "offset"), (G.Fracture, "fracture"), (G.Bridge, "bridge"),
                       (G.Section, "section")):
        if isinstance(g, kind):
            raise No(word)
    if is_flat(g):
        got = outline(g)
        if got is None:
            raise No("fill")
        at = _along(*got, d)
        if want != HEIGHT:
            n = facing(g)
            if n is not None and _zero(_len(_cross(n, d)), d):
                at += _inner(g)
        return _best(at, d)
    if isinstance(g, G.Prim):
        return _prim(g.kind, g.params, d)
    raise No("shape")


def _grow(g, t):
    """A solid of the kernel with each face moved out by `t`, or None."""
    if isinstance(g, G.Xf):
        s = _curve.similarity_scale(g.mat)
        c = None if s is None else _grow(g.child, t / s)
        return None if c is None else G.Xf(g.mat, c, g.place)
    if not isinstance(g, G.Prim):
        return None
    q = dict(g.params)
    if g.kind == "box":
        lo, hi = _box(q)
        q["min"], q["max"] = tuple(a - t for a in lo), tuple(b + t for b in hi)
    elif g.kind == "cyl":
        q["r"], q["h"] = q.get("r", 0.5) + t, q.get("h", 1.0) + 2.0 * t
    elif g.kind == "sphere":
        q["r"] = q.get("r", 0.5) + t
    else:
        return None
    return G.Prim(g.kind, q)


def _union(items, d, want):
    first = [(g, r) for g in items for r in [_far(g, d, HEIGHT)] if r is not None]
    if want == HEIGHT:
        return _most([r for _, r in first], d)
    # only the items that reach the farthest have points to give
    h = max((r[0] for _, r in first), default=-INF)
    all_ = []
    for g, low in first:
        if low[0] < h - 1e-9 * max(abs(h), abs(low[0])):
            continue
        r = _far(g, d, want)
        if r is None:
            continue
        if want == EDGES:
            # another item can meet the surface near the point, and make an edge there
            at = []
            for p, c in r[1]:
                for o in items:
                    if o is not g and c > 0.0:
                        c = min(c, max(side(o, p)[0], 0.0))
                at.append((p, c))
            r = (r[0], at)
        all_.append(r)
    return _most(all_, d)


def _keep(r, room, why):
    tiny = abs(r[0])
    for p, _ in r[1]:
        tiny = max(tiny, _len(p))
    tiny = 1e-9 * tiny
    at = [(p, min(c, free)) for p, c in r[1] for free in [room(p)] if free > tiny]
    if not at:
        raise No(why)
    return r[0], at


def _is_path(g):
    if isinstance(g, G.Xf):
        return _is_path(g.child)
    if isinstance(g, G.Group):
        return all(_is_path(i) for i in g.items)
    return isinstance(g, G.Path)


def _extrude(p, height, d, want):
    region = is_flat(p)
    if not region and not _is_path(p):
        raise No("thicken")     # `thicken` of a curved sheet goes along its normals
    up = facing(p) if region else (0.0, 0.0, 1.0)
    if up is None:
        raise No("extrude")
    r = _far(p, d, want)
    if r is None:
        return None
    rise = height * _dot(up, d)
    at = []
    for q, c in r[1]:
        for f in (0.0, 0.25, 0.5, 0.75, 1.0):
            if f not in (0.0, 1.0):
                # a point of the wall is as far from an edge as its outline point is from a corner
                end = abs(height) * min(f, 1.0 - f)
                clear = min(end, _corner_room(p, q)) if want == EDGES else 0.0
            else:
                clear = c
            at.append((_add(q, _mul(up, height * f)), clear))
    return _reach(r[0] + max(rise, 0.0), d, at)


def _corner_room(p, q):
    """The distance from `q` on the outline of `p` to the nearest end of one of its pieces."""
    got = outline(p)
    if got is None:
        return 0.0
    pieces, m = got
    if len(pieces) == 1 and isinstance(pieces[0], G.Arc):
        return INF
    ends = [f(pc) for pc in pieces for f in (_curve.piece_start, _curve.piece_end)]
    return min((_len(_sub(m.xform_point(e), q)) for e in ends), default=INF)


def _revolve(p, angle, d):
    got = outline(p)
    if got is None:
        raise No("revolve")
    pieces, m = got
    # the half-plane of the meridian: each point is `(x·c, x·s, z)`
    pts = [m.xform_point(q) for q in _curve.sample_pieces(pieces)]
    if not pts:
        return None
    w = pts[0]
    for q in pts:
        if _hypot(q[0], q[1]) >= _hypot(w[0], w[1]):
            w = q
    r = _hypot(w[0], w[1])
    if r == 0.0:
        raise No("revolve")
    c, s = w[0] / r, w[1] / r
    if any(abs(q[1] * c - q[0] * s) > 1e-9 * r for q in pts):
        raise No("revolve")
    base, to = fmath.atan2(s, c), fmath.atan2(d[1], d[0])
    full = abs(angle) >= TAU - 1e-9
    turns = [0.0, angle]
    for k in range(-3, 4):
        for t in (to - base + TAU * k, to - base + math.pi + TAU * k):
            if 0.0 <= t < TAU if full else min(angle, 0.0) < t < max(angle, 0.0):
                turns.append(t)
    if _zero(_hypot(d[0], d[1]), d):
        turns += [angle * k / AROUND for k in range(AROUND)]
    at = []
    for t in turns:
        ct, st = fmath.cos(t), fmath.sin(t)
        back = (d[0] * ct + d[1] * st, d[1] * ct - d[0] * st, d[2])
        at += [((q[0] * ct - q[1] * st, q[0] * st + q[1] * ct, q[2]), 0.0)
               for q, _ in _along(pieces, m, back)]
    return _best(at, d)


def _unit(v):
    n = math.hypot(*v)
    return (v[0] / n, v[1] / n, v[2] / n) if n > 0.0 else v


def _rotate_about(v, axis, angle):
    k = _unit(axis)
    c, s = fmath.cos(angle), fmath.sin(angle)
    kv, kd = _cross(k, v), _dot(k, v)
    return tuple(v[i] * c + kv[i] * s + k[i] * kd * (1.0 - c) for i in range(3))


def section_frames(pts, closed):
    """The frames `(origin, u, v)` that a sweep carries along its rail
    (`realize.rs::section_frames`), in f64: the mesh code computes them in Blender's f32."""
    n = len(pts)

    def minus(a, b):
        return (a[0] - b[0], a[1] - b[1], a[2] - b[2])

    def tangent(i):
        t = (minus(pts[(i + 1) % n], pts[(i + n - 1) % n]) if closed else
             minus(pts[min(i + 1, n - 1)], pts[max(i - 1, 0)]))
        return _unit(t) if math.hypot(*t) > 1e-9 else (0.0, 0.0, 1.0)

    def between(a, b):
        return fmath.atan2(math.hypot(*_cross(a, b)), _dot(a, b))
    tan = [tangent(i) for i in range(n)]
    t0 = tan[0]
    u = _unit(_cross((0.0, 0.0, 1.0) if abs(t0[2]) < 0.9 else (1.0, 0.0, 0.0), t0))
    v = _unit(_cross(t0, u))
    out = [(pts[0], u, v)]
    for i in range(1, n):
        axis = _cross(tan[i - 1], tan[i])
        if math.hypot(*axis) > 1e-9:
            a = between(tan[i - 1], tan[i])
            u, v = _unit(_rotate_about(u, axis, a)), _unit(_rotate_about(v, axis, a))
        out.append((pts[i], u, v))
    if not closed:
        return out
    end, axis = out[-1][1], _cross(tan[-1], tan[0])
    if math.hypot(*axis) > 1e-9:
        end = _unit(_rotate_about(end, axis, between(tan[-1], tan[0])))
    drift = fmath.atan2(_dot(_cross(end, out[0][1]), t0), _dot(end, out[0][1]))
    if abs(drift) < 1e-9:
        return out
    seg = [math.dist(pts[(i + 1) % n], pts[i]) for i in range(n)]
    total = 0.0
    for x in seg:
        total += x
    acc, fixed = 0.0, []
    for i, (p, a, b) in enumerate(out):
        roll = drift * (acc / (total or 1.0))
        fixed.append((p, _unit(_rotate_about(a, tan[i], roll)), _unit(_rotate_about(b, tan[i], roll))))
        acc += seg[i]
    return fixed


def _sweep(p, rail, d):
    got = None if isinstance(rail, G.Edges) else outline(rail)
    if got is None or _curve.similarity_scale(got[1]) is None:
        raise No("sweep")
    pieces, m = got
    at = []
    if all(isinstance(pc, G.Line) for pc in pieces):
        # the rings of the mesh ARE the shape: it is straight between two of them
        pts = [m.xform_point(q) for q in _curve.sample_pieces(pieces)]
        closed = len(pts) > 2 and _len(_sub(pts[0], pts[-1])) < 1e-9
        if closed:
            pts.pop()
        for o, u, v in section_frames(pts, closed):
            try:
                r = farthest(p, (_dot(u, d), _dot(v, d), 0.0))
            except No:
                if not _zero(_len(_cross(_cross(u, v), d)), d):
                    raise
                r = None
            if r is None:
                at.append((o, 0.0))
                continue
            at += [(_add(o, _add(_mul(u, q[0]), _mul(v, q[1]))), 0.0) for q, _ in r[1]]
        return _best(at, d)
    # A round tube about a smooth rail: the ends, and the points where the rail is square to `d`.
    r = _tube(p)
    if r is None:
        raise No("sweep")
    for a, b in zip(pieces, pieces[1:]):
        a, b = _curve.piece_deriv(a, 1.0), _curve.piece_deriv(b, 0.0)
        if _len(_cross(a, b)) > 1e-6 * _len(a) * _len(b) or _dot(a, b) <= 0.0:
            raise No("sweep")
    n, _ = _pull(m, d)
    for pc in pieces:
        for t in _curve.piece_stationary(pc, n) + [0.0, 1.0]:
            c = m.xform_point(_curve.piece_point(pc, t))
            tan = m.xform_dir(_curve.piece_deriv(pc, t))
            tan = _mul(tan, 1.0 / _len(tan))
            w = _sub(d, _mul(tan, _dot(d, tan)))
            w = (0.0, 0.0, 0.0) if _zero(_len(w), d) else _mul(w, r / _len(w))
            at.append((_add(c, w), 0.0))
    return _best(at, d)


def _tube(p):
    """The radius of a round profile about the rail, or None."""
    got = outline(p)
    s = None if got is None else _curve.similarity_scale(got[1])
    if s is None or not isinstance(got[0][0], G.Arc):
        return None
    pc, m = got[0][0], got[1]
    round_ = abs(pc.a1 - pc.a0) >= TAU - 1e-9 and _len(m.xform_point(pc.center)) <= 1e-12 * pc.radius
    level = facing(G.Xf(m, G.Prim("disc", {})))
    return pc.radius * s if round_ and abs(level[2]) > 1.0 - 1e-12 else None


# ------------------------------------------------------------------ on which side is a point

UNKNOWN = (-INF, INF)


def side(g, p):
    """`(lo, hi)` for the point `p`. When `lo > 0`, `p` is outside `g` and at least `lo` from it.
    When `hi < 0`, `p` is inside and at least `-hi` from the surface. A flat region stands for the
    endless column on it."""
    if isinstance(g, G.Xf):
        if abs(float(g.mat.linear_det())) < 1e-15:
            return UNKNOWN
        lo, hi = side(g.child, g.mat.inverse().xform_point(p))
        s = _least_scale(g.mat)
        return lo * s, hi * s
    if isinstance(g, G.Group):
        return _either([side(i, p) for i in g.items])
    if isinstance(g, G.Weld):
        lo, hi = _either([side(i, p) for i in g.items])
        return _apart(g, p) if g.fillet > 0.0 else lo, hi
    if isinstance(g, G.Op):
        (a0, a1), (b0, b1) = side(g.a, p), side(g.b, p)
        if g.op == "diff":
            return max(a0, -b1), max(a1, -b0)
        if g.op == "intersect":
            return max(a0, b0), max(a1, b1)
        return min(a0, b0), min(a1, b1)
    if isinstance(g, G.Smin):
        lo, hi = _either([side(g.a, p), side(g.b, p)])
        return lo - g.k / 4.0, hi
    if isinstance(g, G.Prim):
        return _side_of_prim(g, p)
    if isinstance(g, G.Extrude) and is_flat(g.profile):
        up = facing(g.profile)
        w = None if up is None else _hull_reach(g.profile, up)
        if w is None:
            return UNKNOWN
        z = _dot(p, up) - w
        slab = max(min(g.height, 0.0) - z, z - max(g.height, 0.0))
        lo, hi = side(g.profile, p)
        return max(lo, slab), max(hi, slab)
    if isinstance(g, G.Bevel) and not _loft.is_rounded(g):
        # an inside edge gets a fill. It is inside the hull, and no point of it is farther from the
        # walls than the width.
        lo, w = side(g.child, p)[0], abs(g.width)
        return lo if _no_fill(g.child, p, w) else max(lo - w, _apart(g.child, p)), INF
    if isinstance(g, G.Shell):
        grown = _grow(g.child, abs(g.thickness))
        return UNKNOWN if grown is None else (side(grown, p)[0], INF)
    if isinstance(g, G.Offset):
        lo, hi = side(g.child, p)
        return lo - g.distance, hi - g.distance
    if isinstance(g, G.Revolve) and abs(g.angle) >= TAU - 1e-9:
        got = outline(g.profile)
        if got is not None:
            # the meridian must lie in y = 0 with x ≥ 0
            y0, y1 = _path_range(*got, (0.0, 1.0, 0.0))
            x0, x1 = _path_range(*got, (1.0, 0.0, 0.0))
            tiny = 1e-9 * abs(x1)
            if max(abs(y0), abs(y1)) <= tiny and x0 >= -tiny:
                q = (_hypot(p[0], p[1]), 0.0, p[2])
                return _side_of_outline(*got, q, (0.0, 1.0, 0.0))
        return _apart(g, p), INF
    if is_flat(g):
        got, n = outline(g), facing(g)
        return UNKNOWN if got is None or n is None else _side_of_outline(*got, p, n)
    return _apart(g, p), INF


def _no_fill(g, p, w):
    """Does no fill of the width `w` come near `p`? A fill has two walls, and each one is at most
    `2w` from its points."""
    if isinstance(g, G.Xf):
        if abs(g.mat.linear_det()) < 1e-15:
            return False
        return _no_fill(g.child, g.mat.inverse().xform_point(p), w / _least_scale(g.mat))
    if isinstance(g, G.Group) or (isinstance(g, G.Weld) and g.fillet == 0.0):
        items = g.items
    elif isinstance(g, G.Op) and g.op == "union":
        items = [g.a, g.b]
    elif isinstance(g, G.Extrude):
        return _no_fill(g.profile, p, w)
    else:
        # a convex shape has no inside edge
        return isinstance(g, G.Hull) or (isinstance(g, G.Prim) and g.kind in (
            "box", "cyl", "cone", "sphere", "prism", "disc", "quad", "ngon"))
    near = [i for i in items if side(i, p)[0] < 2.0 * w]
    return len(near) < 2 and all(_no_fill(i, p, w) for i in near)


def _apart(g, p):
    """The greatest distance from `p` to a plane that has all of `g` behind it."""
    lo = -INF
    for i in range(3):
        for s in (1.0, -1.0):
            d = _axis(i, s)
            h = _hull_reach(g, d)
            if h is not None:
                lo = max(lo, _dot(p, d) - h)
    return lo


def _either(all_):
    return min((a for a, _ in all_), default=INF), min((b for _, b in all_), default=INF)


def _side_of_prim(g, p):
    kind, q = g.kind, g.params
    h, r = float(q.get("h", 1.0)) / 2.0, float(q.get("r", 0.5))
    if kind == "box":
        lo, hi = _box(q)
        s = max(max(lo[i] - p[i], p[i] - hi[i]) for i in range(3))
    elif kind == "cyl":
        s = max(_hypot(p[0], p[1]) - r, abs(p[2]) - h)
    elif kind == "sphere":
        s = _len(p) - r
    elif kind == "cone":
        r0, r1 = float(q.get("r0", 0.5)), float(q.get("r1", 0.0))
        n, m = 2.0 * h, r0 - r1
        wall = ((_hypot(p[0], p[1]) - r0) * n + (p[2] + h) * m) / _hypot(n, m)
        s = max(wall, abs(p[2]) - h)
    elif kind == "prism":
        ring, flat = _ngon(r, q.get("sides", 3)), -INF
        for i, a in enumerate(ring):
            e = _sub(ring[(i + 1) % len(ring)], a)
            flat = max(flat, ((p[0] - a[0]) * e[1] - (p[1] - a[1]) * e[0]) / _len(e))
        s = max(flat, abs(p[2]) - h)
    else:
        got = outline(g)
        return UNKNOWN if got is None else _side_of_outline(*got, p, (0.0, 0.0, 1.0))
    return s, s


def _side_of_outline(pieces, m, p, n):
    """The side of `p` for the column over a closed outline with the normal `n`. Each piece becomes
    chords, and the interval grows by the greatest distance of a chord from its curve."""
    u = _cross(n, _across(n))
    u = _mul(u, 1.0 / _len(u))
    v = _cross(n, u)

    def flat(q):
        return _dot(q, u), _dot(q, v)
    q = flat(p)
    near, odd, slack = INF, False, 0.0
    for pc in pieces:
        steps = 1 if isinstance(pc, G.Line) else 64
        last = flat(m.xform_point(_curve.piece_start(pc)))
        for i in range(1, steps + 1):
            t = i / steps
            nxt = flat(m.xform_point(_curve.piece_point(pc, t)))
            if steps > 1:
                mid = flat(m.xform_point(_curve.piece_point(pc, t - 0.5 / steps)))
                c = ((last[0] + nxt[0]) / 2.0, (last[1] + nxt[1]) / 2.0)
                slack = max(slack, 2.0 * _hypot(mid[0] - c[0], mid[1] - c[1]))
            e = (nxt[0] - last[0], nxt[1] - last[1])
            w = (q[0] - last[0], q[1] - last[1])
            l2 = e[0] * e[0] + e[1] * e[1]
            f = min(max((w[0] * e[0] + w[1] * e[1]) / l2, 0.0), 1.0) if l2 > 0.0 else 0.0
            near = min(near, _hypot(w[0] - f * e[0], w[1] - f * e[1]))
            if (last[1] > q[1]) != (nxt[1] > q[1]) \
                    and q[0] < last[0] + e[0] * (q[1] - last[1]) / e[1]:
                odd = not odd
            last = nxt
    s = -near if odd else near
    return s - slack, s + slack


# ------------------------------------------------------------------ the box


def bounds(g):
    """The exact box `(lo, hi)` of `g`, or None for an empty shape. A `No` gets `side`, the axis and
    the sign of the first side with no proof."""
    lo, hi = [0.0] * 3, [0.0] * 3
    for i in range(3):
        for s in (1.0, -1.0):
            try:
                r = farthest(g, _axis(i, s))
                if r is not None and not math.isfinite(r[0]):
                    raise No("shape")
            except No as no:
                no.side = (i, s)
                raise
            if r is None:
                return None
            (hi if s > 0.0 else lo)[i] = r[0] * s
    return tuple(lo), tuple(hi)


def refusal(what, no, before=None):
    """The error of `bounds(what)` for a side with no proof. `before` is the text of the shape before
    the cut or the bevel, where the program has one."""
    i, s = no.side
    side_ = ("+" if s > 0.0 else "-") + "xyz"[i]
    shape = f": `bounds({before})`" if before else ""
    if no.why == "cut":
        cause = "a cut takes the outermost place of the shape there"
        repair = f"Take the box of the shape before the cut{shape}"
    elif no.why == "intersect":
        cause = "an intersection takes the outermost place of both of its shapes there"
        repair = "Take the box of one of the two shapes, or write the size as a `let` that both use"
    elif no.why == "bevel":
        cause = "a `bevel` or a `round` takes the outermost edge there"
        repair = f"Take the box of the shape before the `bevel`{shape}"
    else:
        cause = f"a `{no.why}` has no exact size there"
        repair = "Take the box of the shapes that it is made from, or write the size as a `let` that both use"
    return (f"`bounds({what})` has no exact answer on the {side_} side: {cause}. {repair}. "
            "`aitna measure` prints the size of the mesh")


def flat(what, axis):
    """The error of `bounds(what)` for a shape with no thickness along `axis`."""
    return (f"`bounds({what})` has no thickness along {'xyz'[axis]}, and a box is a solid. Give the "
            f"shape a thickness first: `bounds({what} |> extrude(0.01))`")
