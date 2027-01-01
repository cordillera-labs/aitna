"""The exact extent of a boolean of columns: solids that all stand on one axis.

The twin of `rust/aitna-core/src/columns.rs`, which has the reasons. Both must give the same bits,
so the order of the arithmetic is the same.
"""
import math

from .. import fmath
from . import curve as _curve
from . import geo as G
from .outlines import IDENT, _across, _cross, _dot, _len, columns_of, facing, is_flat, outline

SAME = 1e-9         # two directions are one when the sine between them is smaller
NARROW = 1e-4       # the least angle of a sector that a probe can hit
PROBE = 1e-6        # the distance of a probe from its point, as a part of the size
PAIRS = 200_000     # the most pairs of pieces that one flat problem compares


class _Give(Exception):
    """This is no boolean of columns, or there is no proof."""


class _Axes:
    def __init__(self, a):
        n = _len(a)
        self.a = a = tuple(x / n for x in a)
        u = _cross(a, _across(a))
        n = _len(u)
        self.u = u = tuple(x / n for x in u)
        self.v = _cross(a, u)

    def flat(self, p):
        return _dot(p, self.u), _dot(p, self.v)


class _Flat:
    """A piece of an outline, in the plane across the axis."""

    def __init__(self, pc, x):
        self.pc = pc
        u, v = _curve.piece_linear_range(pc, x.u), _curve.piece_linear_range(pc, x.v)
        self.lo, self.hi = (u[0], v[0]), (u[1], v[1])


def _norm(a):
    return math.sqrt(a[0] * a[0] + a[1] * a[1])


def _det(a, b):
    return a[0] * b[1] - a[1] * b[0]


def _axes(g, m, out):
    """The axes that the columns of `g` can stand on. A box has three."""
    if isinstance(g, G.Xf):
        return _axes(g.child, m @ g.mat, out)
    if isinstance(g, G.Op):
        _axes(g.a, m, out)
        return _axes(g.b, m, out)
    if isinstance(g, (G.Group, G.Weld)):
        for i in g.items:
            _axes(i, m, out)
        return
    if isinstance(g, G.Extrude) and is_flat(g.profile):
        n = facing(g.profile)
        rises = [] if n is None else [n]
    else:
        rises = [rise for _, rise in columns_of(g)]
    for rise in rises:
        o, e = m.xform_point((0.0, 0.0, 0.0)), m.xform_point(rise)
        a = (e[0] - o[0], e[1] - o[1], e[2] - o[2])
        n = _len(a)
        if n > 0.0 and all(_len(_cross(b, a)) > SAME * n * _len(b) for b in out):
            out.append(a)


# A tree is ("leaf", pieces, lo, hi), ("union", trees), ("diff", a, b) or ("meet", a, b).
def _tree(g, m, x):
    if isinstance(g, G.Xf):
        return _tree(g.child, m @ g.mat, x)
    if isinstance(g, G.Op):
        return _op(g.op, _tree(g.a, m, x), _tree(g.b, m, x))
    if isinstance(g, G.Group) or isinstance(g, G.Weld) and g.fillet <= 0.0:
        return ("union", [_tree(i, m, x) for i in g.items])
    if isinstance(g, G.Extrude) and is_flat(g.profile):
        n = facing(g.profile)
        rise = None if n is None else _up(tuple(c * g.height for c in n), m, x)
        if rise is None:
            raise _Give
        return _region(g.profile, m, rise, x)
    for pieces, rise in columns_of(g):
        rise = _up(rise, m, x)
        if rise is not None:
            return _leaf(_curve.transform_pieces(pieces, m), rise, x)
    raise _Give


def _op(op, a, b):
    return ("diff", a, b) if op == "diff" else ("meet", a, b) if op == "intersect" else ("union", [a, b])


def _up(rise, m, x):
    """The height of `rise` along the axis, when it is parallel to it."""
    r = m.xform_dir(rise)
    return _dot(r, x.a) if _len(_cross(r, x.a)) <= SAME * _len(r) else None


def _region(g, m, rise, x):
    """The columns on a flat region."""
    if isinstance(g, G.Xf):
        return _region(g.child, m @ g.mat, rise, x)
    if isinstance(g, G.Op):
        return _op(g.op, _region(g.a, m, rise, x), _region(g.b, m, rise, x))
    if isinstance(g, G.Group) or isinstance(g, G.Weld) and g.fillet <= 0.0:
        return ("union", [_region(i, m, rise, x) for i in g.items])
    got = outline(g)
    if got is None:
        raise _Give
    return _leaf(_curve.transform_pieces(got[0], m @ got[1]), rise, x)


def _leaf(pieces, rise, x):
    # the caps lie across the axis
    z0 = _dot(_curve.piece_start(pieces[0]), x.a)
    flats = [_Flat(pc, x) for pc in pieces]
    size = abs(rise)
    for p in flats:
        size = max(size, p.hi[0] - p.lo[0], p.hi[1] - p.lo[1])
    for p in flats:
        lo, hi = _curve.piece_linear_range(p.pc, x.a, -z0)
        if max(abs(lo), abs(hi)) > SAME * size:
            raise _Give
    return ("leaf", flats, min(z0, z0 + rise), max(z0, z0 + rise))


def _leaves(t):
    if t[0] == "leaf":
        return [t]
    return [c for k in (t[1] if t[0] == "union" else t[1:]) for c in _leaves(k)]


def _holds(t, q, z, x):
    """Is the point at `q`, in the height `z`, inside?"""
    if t[0] == "leaf":
        return t[2] < z < t[3] and _inside(t[1], q, x)
    if t[0] == "union":
        return any(_holds(k, q, z, x) for k in t[1])
    return _holds(t[1], q, z, x) and _holds(t[2], q, z, x) != (t[0] == "diff")


def _inside(pieces, q, x):
    """Even-odd over a ray to `+u`, with the exact crossing of each piece."""
    odd = False
    for p in pieces:
        if p.hi[0] < q[0] or p.lo[1] > q[1] or p.hi[1] < q[1]:
            continue
        ts = sorted(_curve.piece_stationary(p.pc, x.v) + [0.0, 1.0])

        def above(t, pc=p.pc):
            return _dot(_curve.piece_point(pc, t), x.v) > q[1]
        for a, b in zip(ts, ts[1:]):
            up = above(a)
            if up == above(b):
                continue
            for _ in range(60):
                m = 0.5 * (a + b)
                if above(m) == up:
                    a = m
                else:
                    b = m
            if _dot(_curve.piece_point(p.pc, 0.5 * (a + b)), x.u) > q[0]:
                odd = not odd
    return odd


def _same_curve(p, q, size):
    """The same curve, in one direction or the other. Its ends are in the list already."""
    def near(a, b):
        return _len((a[0] - b[0], a[1] - b[1], a[2] - b[2])) <= SAME * size

    def minus(a, b):
        return (a[0] - b[0], a[1] - b[1], a[2] - b[2])
    if isinstance(p, G.Line) and isinstance(q, G.Line):
        e, f, g = minus(p.b, p.a), minus(q.b, q.a), minus(q.a, p.a)
        return _len(_cross(e, f)) <= SAME * _len(e) * _len(f) and _len(_cross(e, g)) <= SAME * size * _len(e)
    if isinstance(p, G.Arc) and isinstance(q, G.Arc):
        def round_(pc):
            return abs(_dot(pc.u, pc.v)) <= SAME and abs(_len(pc.u) - _len(pc.v)) <= SAME
        return (near(p.center, q.center)
                and abs(p.radius * _len(p.u) - q.radius * _len(q.u)) <= SAME * size
                and round_(p) and round_(q))
    ts, at = (0.0, 0.3, 0.7, 1.0), _curve.piece_point
    return all(near(at(p, t), at(q, t)) for t in ts) or all(near(at(p, t), at(q, 1.0 - t)) for t in ts)


def _part(f, s, e, x):
    """The chord of a part of a piece, and how far the curve can be from it."""
    def at(t):
        return x.flat(_curve.piece_point(f.pc, t))
    i, j, bend = at(s), at(e), 0.0
    if not isinstance(f.pc, G.Line):
        for k in range(1, 4):
            t = k / 4.0
            q = at(s + (e - s) * t)
            bend = max(bend, _norm((q[0] - i[0] - (j[0] - i[0]) * t, q[1] - i[1] - (j[1] - i[1]) * t)))
        bend *= 2.0
    return i, j, bend


def _meets(p, q, x, size):
    """The parameters of `p` where `p` and `q` cross."""
    tiny = SAME * size
    if any(p.lo[k] > q.hi[k] + tiny or q.lo[k] > p.hi[k] + tiny for k in (0, 1)) \
            or _same_curve(p.pc, q.pc, size):
        return []
    p_line, q_line = isinstance(p.pc, G.Line), isinstance(q.pc, G.Line)
    out, work, steps = [], [((0.0, 1.0), (0.0, 1.0))], 0
    while work:
        (a, b), (c, d) = work.pop()
        steps += 1
        if steps > 4000:
            raise _Give
        p0, p1, pb = _part(p, a, b, x)
        q0, q1, qb = _part(q, c, d, x)
        r = pb + qb + tiny
        if any(min(p0[k], p1[k]) > max(q0[k], q1[k]) + r or min(q0[k], q1[k]) > max(p0[k], p1[k]) + r
               for k in (0, 1)):
            continue
        e, f = (p1[0] - p0[0], p1[1] - p0[1]), (q1[0] - q0[0], q1[1] - q0[1])
        w = (q0[0] - p0[0], q0[1] - p0[1])
        den, ne, nf = _det(e, f), _norm(e), _norm(f)

        def off(o, n, ln, g, h):
            # each corner of one chord on one side of the other
            if not ln > 0.0:
                return False
            s, t = (_det(n, (z[0] - o[0], z[1] - o[1])) / ln for z in (g, h))
            return min(s, t) > r or max(s, t) < -r
        if off(p0, e, ne, q0, q1) or off(q0, f, nf, p0, p1):
            continue
        flat = pb <= 1e-3 * ne and qb <= 1e-3 * nf
        if flat and (abs(den) > 0.05 * ne * nf or pb == 0.0 and qb == 0.0):
            if abs(den) <= SAME * ne * nf:
                continue        # parallel lines
            t, s = a + (b - a) * _det(w, f) / den, c + (d - c) * _det(w, e) / den
            for _ in range(12):
                i, j = x.flat(_curve.piece_point(p.pc, t)), x.flat(_curve.piece_point(q.pc, s))
                g, h = x.flat(_curve.piece_deriv(p.pc, t)), x.flat(_curve.piece_deriv(q.pc, s))
                w, k = (j[0] - i[0], j[1] - i[1]), _det(g, h)
                if k == 0.0:
                    break
                dt, ds = _det(w, h) / k, _det(w, g) / k
                t += dt
                s += ds
                if abs(dt) + abs(ds) < 1e-16:
                    break

            def far(t, a, b):
                return t < a - 0.01 * (b - a) or t > b + 0.01 * (b - a)
            if not far(t, a, b) and not far(s, c, d):
                t = min(max(t, 0.0), 1.0)
                if all(abs(o - t) > 1e-12 for o in out):
                    out.append(t)
            continue
        if b - a < 1e-7 and d - c < 1e-7:
            out.append(0.5 * (a + b))
            continue
        m, n = 0.5 * (a + b), 0.5 * (c + d)
        if p_line and d - c > 1e-7:
            work += [((a, b), (c, n)), ((a, b), (n, d))]
        elif q_line and b - a > 1e-7:
            work += [((a, m), (c, d)), ((m, b), (c, d))]
        else:
            work += [((a, m), (c, n)), ((a, m), (n, d)), ((m, b), (c, n)), ((m, b), (n, d))]
    return out


def _touches(t, all_, p, z, size, x):
    """Has the region at the height `z` a point next to `p`? None is no proof."""
    near, dirs = 1e-8 * size, []
    for k, f in enumerate(all_):
        if any(p[i] < f.lo[i] - near or p[i] > f.hi[i] + near for i in (0, 1)):
            continue
        s = _nearest(f, p, near, x)
        if s is None:
            continue
        g = x.flat(_curve.piece_deriv(f.pc, s))
        step = near / max(_norm(g), 2.2250738585072014e-308)
        # a whole circle starts and ends at `p`, so it leaves `p` two times there
        ends = [x.flat(_curve.piece_point(f.pc, t)) for t in (0.0, 1.0)]
        seam = all(_norm((q[0] - p[0], q[1] - p[1])) <= near for q in ends)
        if seam or s < 1.0 - step:
            g0 = x.flat(_curve.piece_deriv(f.pc, 0.0)) if seam else g
            dirs.append((fmath.atan2(g0[1], g0[0]), k))
        if seam or s > step:
            g1 = x.flat(_curve.piece_deriv(f.pc, 1.0)) if seam else g
            dirs.append((fmath.atan2(-g1[1], -g1[0]), k))
    dirs.sort(key=lambda a: a[0])

    def hit(a):
        r = PROBE * size
        return _holds(t, (p[0] + r * fmath.cos(a), p[1] + r * fmath.sin(a)), z, x)
    if not dirs:
        return hit(0.0)
    narrow = False
    for (a, k), (b, m) in zip(dirs, dirs[1:] + [(dirs[0][0] + 2.0 * math.pi, dirs[0][1])]):
        if b - a > NARROW:
            if hit(0.5 * (a + b)):
                return True
        elif k != m and not _same_curve(all_[k].pc, all_[m].pc, size):
            narrow = True
    return None if narrow else False


def _nearest(f, p, near, x):
    """The parameter of the point of `f` at `p`, when it is closer than `near`."""
    def d(t):
        q = x.flat(_curve.piece_point(f.pc, t))
        return _norm((q[0] - p[0], q[1] - p[1]))
    n = 1 if isinstance(f.pc, G.Line) else 32
    t = min((k / n for k in range(n + 1)), key=d)
    for _ in range(12):
        q, g = x.flat(_curve.piece_point(f.pc, t)), x.flat(_curve.piece_deriv(f.pc, t))
        k = g[0] * g[0] + g[1] * g[1]
        if k == 0.0:
            break
        nxt = min(max(t + ((p[0] - q[0]) * g[0] + (p[1] - q[1]) * g[1]) / k, 0.0), 1.0)
        if abs(nxt - t) < 1e-15:
            break
        t = nxt
    return t if d(t) <= near else None


def farthest(g, d):
    """The points of `g` that are farthest along `d`: None is no proof, `(None,)` an empty shape, else
    `((h, points),)`."""
    found = []
    _axes(g, IDENT, found)
    for a in found[:6]:
        try:
            return (_along(g, d, _Axes(a)),)
        except _Give:
            pass
    return None


def _along(g, d, x):
    t = _tree(g, IDENT, x)
    leaves = _leaves(t)
    zs = sorted(z for c in leaves for z in c[2:4])
    flats = [p for c in leaves for p in c[1]]
    if not flats:
        raise _Give

    def span(k):
        return max(p.hi[k] for p in flats) - min(p.lo[k] for p in flats)
    size = max(span(0), span(1), zs[-1] - zs[0])
    e, rise = x.flat(d), _dot(d, x.a)
    n = tuple(e[0] * x.u[i] + e[1] * x.v[i] for i in range(3))
    best, doubt, level = None, -math.inf, 1e-10 * size * _len(d)
    # the slab that reaches the farthest first
    slabs = [(a, b) for a, b in zip(zs, zs[1:]) if b - a > SAME * size]
    slabs.sort(key=lambda s: -max(s[1] * rise, s[0] * rise))
    for lo, hi in slabs:
        z, up = 0.5 * (lo + hi), max(hi * rise, lo * rise)
        here = [p for c in leaves if c[2] < z < c[3] for p in c[1]]
        spots = []

        def put(pc, t, up=up, spots=spots):
            q = x.flat(_curve.piece_point(pc, t))
            spots.append((q[0] * e[0] + q[1] * e[1] + up, q))
        for f in here:
            for s in [0.0, 1.0] + _curve.piece_stationary(f.pc, n):
                put(f.pc, s)
        if len(here) * len(here) // 2 > PAIRS:
            raise _Give
        for i, f in enumerate(here):
            for o in here[i + 1:]:
                for s in _meets(f, o, x, size):
                    put(f.pc, s)
        spots.sort(key=lambda s: -s[0])
        for h, q in spots:
            if best is not None and h < best[0] - level:
                break
            got = _touches(t, here, q, z, size, x)
            if got is None:
                doubt = max(doubt, h)
            elif got:
                end = hi if hi * rise >= lo * rise else lo
                p = tuple(q[0] * x.u[i] + q[1] * x.v[i] + end * x.a[i] for i in range(3))
                best = (max(best[0], h), best[1] + [p]) if best else (h, [p])
    if doubt > (best[0] + level if best else -math.inf):
        raise _Give
    return best
