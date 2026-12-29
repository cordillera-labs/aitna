"""Soft forms: the twin of `rust/aitna-core/src/sdf.rs`.

A tree of `smoothmin`, `weld(…, fillet:)` and solid `offset` evaluates as ONE function of
space, negative inside, and `surface` extracts its surface once. The Rust module holds the
laws of the blend and the reasons; this file holds the same steps in the same order, over
arrays of points.

`eval` takes an array `(n, 3)` and returns the values `(n,)` and the gradients `(n, 3)`.
The module needs numpy and `mathutils`, so it runs only in Blender.
"""
import math

import numpy as np

CHUNK = 1 << 16                 # points in one evaluation
_ON = 1e-9                      # a point nearer than this part of the size is on the surface


def _dot(a, b):
    return np.einsum("...i,...i->...", a, b)


class Bounds:
    def __init__(self, lo, hi):
        self.lo, self.hi = np.asarray(lo, float), np.asarray(hi, float)

    @staticmethod
    def join(bs):
        bs = list(bs)
        if not bs:
            return Bounds([math.inf] * 3, [-math.inf] * 3)
        return Bounds(np.min([b.lo for b in bs], 0), np.max([b.hi for b in bs], 0))

    def grow(self, r):
        return Bounds(self.lo - r, self.hi + r)

    def empty(self):
        return self.lo[0] > self.hi[0]

    def diag(self):
        return 0.0 if self.empty() else float(np.linalg.norm(self.hi - self.lo))

    def dist_sq(self, p):
        e = np.maximum(np.maximum(self.lo - p, p - self.hi), 0.0)
        return _dot(e, e)


# ------------------------------------------------------------------ leaves --

class Shape:
    """A shape with an exact distance. `axes[i]` is the local axis `i`.

    `kind` and `size`: `box` (three half sizes), `cone` (the radius at `−h`, the radius at
    `+h`, `h`), `sphere` (r,), `ellipsoid` (three semi-axes)."""
    exact = exact_outside = True

    def __init__(self, origin, axes, kind, size):
        self.origin, self.axes = np.asarray(origin, float), np.asarray(axes, float)
        self.kind, self.size = kind, tuple(float(x) for x in size)
        s = self.size
        self.half = np.array({"box": s, "ellipsoid": s, "sphere": s * 3,
                              "cone": (max(s[:2]), max(s[:2]), s[-1])}[kind])
        e = np.abs(self.axes * self.half[:, None]).sum(0)
        self.bounds = Bounds(self.origin - e, self.origin + e)
        self.detail = 0.35 * float(self.half.min())

    def eval(self, p):
        d, g = getattr(self, "_" + self.kind)((p - self.origin) @ self.axes.T)
        return d, g @ self.axes

    def _sphere(self, p):
        n = np.sqrt(_dot(p, p))
        g = np.where((n > 0)[:, None], p / np.where(n > 0, n, 1.0)[:, None], (0.0, 0.0, 1.0))
        return n - self.size[0], g

    def _box(self, p):
        q = np.abs(p) - self.half
        out = np.maximum(q, 0.0)
        n = np.sqrt(_dot(out, out))
        far = n > 0
        k = np.argmax(q, 1)
        face = np.zeros_like(p)
        face[np.arange(len(p)), k] = 1.0
        g = np.where(far[:, None], out / np.where(far, n, 1.0)[:, None], face)
        return np.where(far, n, q.max(1)), np.copysign(g, p)

    def _cone(self, p):
        r0, r1, h = self.size
        rho, z = np.sqrt(p[:, 0] ** 2 + p[:, 1] ** 2), p[:, 2]
        pts = [(0.0, -h), (r0, -h), (r1, h), (0.0, h)]
        best, fr, fz = np.full(len(p), np.inf), np.zeros(len(p)), np.zeros(len(p))
        seg = np.zeros(len(p), int)
        for x, ((ax, ay), (bx, by)) in enumerate(zip(pts, pts[1:])):
            ex, ey = bx - ax, by - ay
            ee = ex * ex + ey * ey
            t = np.clip(((rho - ax) * ex + (z - ay) * ey) / ee, 0.0, 1.0) if ee > 0 else 0.0
            qx, qy = ax + ex * t, ay + ey * t
            d = (rho - qx) ** 2 + (z - qy) ** 2
            m = d < best
            best, fr, fz = np.where(m, d, best), np.where(m, qx, fr), np.where(m, qy, fz)
            seg[m] = x
        inside = (np.abs(z) < h) & (rho * 2.0 * h < r0 * (h - z) + r1 * (h + z))
        s, d = np.where(inside, -1.0, 1.0), np.sqrt(best)
        on = d <= _ON * (max(r0, r1) + h)
        dd, wall = np.where(on, 1.0, d), math.sqrt(4.0 * h * h + (r0 - r1) ** 2)
        # on the surface: the normal of the segment
        nr, nz = np.array([[0.0, -1.0], [2.0 * h / wall, (r0 - r1) / wall], [0.0, 1.0]])[seg].T
        gr, gz = np.where(on, nr, s * (rho - fr) / dd), np.where(on, nz, s * (z - fz) / dd)
        rr = np.where(rho > 0, rho, 1.0)
        cx, cy = np.where(rho > 0, p[:, 0] / rr, 1.0), np.where(rho > 0, p[:, 1] / rr, 0.0)
        return s * d, np.stack([gr * cx, gr * cy, gz], 1)

    def _ellipsoid(self, p):
        """Newton from the left on the convex branch; see `sdf.rs::ellipsoid`."""
        e = self.half
        y = np.maximum(np.abs(p), e.min() * 1e-9)
        t = (e * y - e * e).max(1)
        for _ in range(64):
            s = t[:, None] + e * e
            r = (e * y / s) ** 2
            step = (r.sum(1) - 1.0) / (2.0 * (r / s).sum(1))
            t = t + step
            if (step <= 1e-15 * (np.abs(t) + e[0] * e[0])).all():
                break
        q = e * e * y / (t[:, None] + e * e)
        n = np.copysign(q / (e * e), p)
        d = np.sqrt(_dot(y - q, y - q))
        return np.copysign(d, t), n / np.sqrt(_dot(n, n))[:, None]


def _nearest(p, a, b, c):
    """The point of each triangle `abc` that is nearest to each `p`."""
    ab, ac, ap, bp, cp = b - a, c - a, p - a, p - b, p - c
    d1, d2, d3, d4 = _dot(ab, ap), _dot(ac, ap), _dot(ab, bp), _dot(ac, bp)
    d5, d6 = _dot(ab, cp), _dot(ac, cp)
    vc, vb, va = d1 * d4 - d3 * d2, d5 * d2 - d1 * d6, d3 * d6 - d5 * d4

    def div(x, y):
        return (x / np.where(y != 0, y, 1.0))[:, None]
    den = va + vb + vc
    cases = [
        ((d1 <= 0) & (d2 <= 0), a),
        ((d3 >= 0) & (d4 <= d3), b),
        ((vc <= 0) & (d1 >= 0) & (d3 <= 0), a + ab * div(d1, d1 - d3)),
        ((d6 >= 0) & (d5 <= d6), c),
        ((vb <= 0) & (d2 >= 0) & (d6 <= 0), a + ac * div(d2, d2 - d6)),
        ((va <= 0) & (d4 >= d3) & (d5 >= d6),
         b + (c - b) * div(d4 - d3, (d4 - d3) + (d5 - d6))),
    ]
    return np.select([m[:, None] for m, _ in cases], [q for _, q in cases],
                     a + ab * div(vb, den) + ac * div(vc, den))


_JITTER = ((0.0, 0.0), (1.7e-9, 3.1e-9), (-2.9e-8, 1.3e-8), (2.3e-7, -1.9e-7),
           (-1.1e-6, -2.7e-6))


class Tris:
    """A closed triangle mesh. The tree of `mathutils` finds the nearest triangle; the
    distance to it is measured here, because that tree holds 32-bit floats."""
    exact = exact_outside = True
    detail = math.inf

    def __init__(self, co, tri):
        from mathutils.bvhtree import BVHTree
        co, tri = np.asarray(co, float).reshape(-1, 3), np.asarray(tri, int).reshape(-1, 3)
        self.t = co[tri]
        self.bounds = Bounds.join([]) if not len(tri) else \
            Bounds(self.t.min((0, 1)), self.t.max((0, 1)))
        self.tree = BVHTree.FromPolygons(co.tolist(), tri.tolist()) if len(tri) else None
        if len(tri):
            self._columns()

    def _columns(self):
        """Put each triangle in the cells of the xy-plane that its shadow touches."""
        lo, hi = self.bounds.lo[:2], self.bounds.hi[:2]
        n = max(1, min(512, int(math.sqrt(len(self.t)))))
        self.n, self.cell = n, np.maximum((hi - lo) / n, 1e-300)
        pad = 4e-6 * self.bounds.diag()
        xy = self.t[:, :, :2]
        i0 = np.clip((xy.min(1) - pad - lo) // self.cell, 0, n - 1).astype(int)
        i1 = np.clip((xy.max(1) + pad - lo) // self.cell, 0, n - 1).astype(int)
        w = i1 - i0 + 1
        cnt = w[:, 0] * w[:, 1]
        who = np.repeat(np.arange(len(cnt)), cnt)
        j = np.arange(cnt.sum()) - np.repeat(np.cumsum(cnt) - cnt, cnt)
        key = (i0[who, 1] + j // w[who, 0]) * n + i0[who, 0] + j % w[who, 0]
        o = np.argsort(key, kind="stable")
        self.who = who[o]
        self.start = np.searchsorted(key[o], np.arange(n * n + 1))

    def _inside(self, p):
        """The windings of the triangles above each point have a positive sum."""
        out = np.zeros(len(p), bool)
        ask = np.flatnonzero(self.bounds.dist_sq(p) <= 0.0)
        size = self.bounds.diag()
        for k, (jx, jy) in enumerate(_JITTER):
            if not len(ask):
                break
            x, y, z = p[ask, 0] + jx * size, p[ask, 1] + jy * size, p[ask, 2]
            i = np.clip((np.stack([x, y], 1) - self.bounds.lo[:2]) // self.cell,
                        0, self.n - 1).astype(int)
            key = i[:, 1] * self.n + i[:, 0]
            s, cnt = self.start[key], self.start[key + 1] - self.start[key]
            me = np.repeat(np.arange(len(ask)), cnt)
            t = self.t[self.who[np.arange(cnt.sum())
                                + np.repeat(s - (np.cumsum(cnt) - cnt), cnt)]]
            X, Y, Z = x[me], y[me], z[me]

            def edge(a, b):
                return (b[:, 0] - a[:, 0]) * (Y - a[:, 1]) - (b[:, 1] - a[:, 1]) * (X - a[:, 0])
            e = np.stack([edge(t[:, 0], t[:, 1]), edge(t[:, 1], t[:, 2]),
                          edge(t[:, 2], t[:, 0])], 1)
            pos, neg = (e > 0).sum(1), (e < 0).sum(1)
            hit = (pos == 3) | (neg == 3)
            bad = ~hit & ~((pos > 0) & (neg > 0)) & (pos + neg < 3)
            h = np.flatnonzero(hit)
            a = t[h, 0]
            nn = np.cross(t[h, 1] - a, t[h, 2] - a)
            zz = a[:, 2] + ((a[:, 0] - X[h]) * nn[:, 0] + (a[:, 1] - Y[h]) * nn[:, 1]) / nn[:, 2]
            w = np.bincount(me[h], np.where(zz > Z[h], np.sign(nn[:, 2]), 0.0), len(ask))
            again = np.bincount(me[bad], minlength=len(ask)) > 0
            if k == len(_JITTER) - 1:
                again[:] = False
            out[ask[~again]] = w[~again] > 0
            ask = ask[again]
        return out

    def eval(self, p):
        if self.tree is None:
            return np.full(len(p), np.inf), np.zeros_like(p)
        near = self.tree.find_nearest
        t = self.t[[near(q)[2] for q in p.tolist()]]
        v = p - _nearest(p, t[:, 0], t[:, 1], t[:, 2])
        d = np.sqrt(_dot(v, v))
        s = np.where(self._inside(p), -1.0, 1.0)
        n = np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0])
        n /= np.maximum(np.sqrt(_dot(n, n)), 1e-300)[:, None]
        on = d <= _ON * self.bounds.diag()
        return s * d, np.where(on[:, None], n, v * (s / np.where(on, 1.0, d))[:, None])


# -------------------------------------------------------------------- tree --

def blend(d, g, k):
    """The symmetric blend `B_k` of `m` pieces: `d` is `(m, n)` and `g` is `(m, n, 3)`. A
    piece out of reach has the value `inf`."""
    o = np.argsort(d, 0, kind="stable")
    d = np.take_along_axis(d, o, 0)
    least = d[0]
    u = d - np.where(np.isfinite(least), least, 0.0)
    tau = (k + np.cumsum(u, 0)) / np.arange(1, len(d) + 1)[:, None]
    on = np.logical_and.accumulate(np.isfinite(u) & (tau > u), 0)
    s = np.maximum(on.sum(0), 1)
    tau = np.take_along_axis(tau, s[None] - 1, 0)[0]
    w = np.where(on, (tau - np.where(on, u, 0.0)) / k, 0.0)
    val = (w * np.where(on, u, 0.0)).sum(0) - 0.5 * k * (1.0 - (w * w).sum(0))
    one = s == 1
    w[0, one] = 1.0
    grad = np.einsum("mn,mni->ni", w, np.take_along_axis(g, o[:, :, None], 0))
    return np.where(one, least, least + val), grad


def _keep(t, at):
    """The tree `t` (a piece index, or `(k, members)`) with only the pieces in the dict `at`,
    under their new index. A node with one member is that member."""
    if not isinstance(t, tuple):
        return at.get(t)
    c = [x for x in (_keep(c, at) for c in t[1]) if x is not None]
    return (t[0], c) if len(c) > 1 else c[0] if c else None


def _reaches(t):
    return {t[0]}.union(*map(_reaches, t[1])) if isinstance(t, tuple) else set()


def _pieces(t):
    return [i for c in t[1] for i in _pieces(c)] if isinstance(t, tuple) else [t]


def _groups(t, level, out):
    """The groups at a level, each as the pieces of its members (`sdf.rs::Tree::groups`)."""
    def members(t, own):
        if isinstance(t, tuple) and t[0] >= level:
            for c in t[1]:
                members(c, own)
        else:
            own.append(_pieces(t))
            _groups(t, level, out)
    if isinstance(t, tuple):
        if t[0] >= level:
            own = []
            for c in t[1]:
                members(c, own)
            out.append(own)
        else:
            for c in t[1]:
                _groups(c, level, out)


def blend_tree(t, d, g):
    """The blend of a tree of pieces: `sdf.rs::blend_tree` over `n` points. `d` is `(m, n)`."""
    least = d.min(0)
    near = d < least + max(_reaches(t))
    val, grad = least.copy(), np.zeros(g.shape[1:])
    pts = np.flatnonzero(np.isfinite(least))
    # the points with the same pieces in reach have the same tree
    sets, inv = np.unique(near[:, pts], axis=1, return_inverse=True)
    for j in range(sets.shape[1]):
        p, ids = pts[inv.ravel() == j], np.flatnonzero(sets[:, j])
        s = _keep(t, {int(i): x for x, i in enumerate(ids)})
        ks = sorted(_reaches(s))
        dd, gg = d[np.ix_(ids, p)], g[np.ix_(ids, p)]
        if not ks:
            val[p], grad[p] = dd[0], gg[0]
        elif len(ks) == 1:
            val[p], grad[p] = blend(dd, gg, ks[0])
        else:
            top, w = max(_reaches(t)), None
            terms = []
            for k, last in zip(ks, [0.0] + ks):
                own = []
                _groups(s, k, own)
                for o in own:
                    m = np.zeros((len(o), len(ids)))
                    for x, q in enumerate(o):
                        m[x, q] = 1.0
                    terms.append(((k - last) / top, m))
            f, w = _least(terms, ((dd - least[p]) / top).T)
            val[p] = least[p] + np.minimum(f * top, 0.0)
            grad[p] = np.einsum("nm,mni->ni", w, gg)
    return val, grad


def _least(terms, d):
    """Newton with a falling barrier, for the points `d` `(n, m)`: the least value and its
    weights."""
    n, m = d.shape

    def total(w, d):
        f, g = (w * d).sum(1), d.copy()
        h = np.zeros((len(w), m, m))
        for step, a in terms:
            s = w @ a.T
            on = a.any(0)
            vol, sq = s.sum(1), (s * s).sum(1)
            f = f + 0.5 * step * (sq / vol - vol)
            x = s @ a                                       # the weight of the member of each piece
            g += step * on * (x / vol[:, None] - (0.5 * sq / vol ** 2 + 0.5)[:, None])
            h += step * (np.outer(on, on) * (-(x[:, :, None] + x[:, None, :])
                                             / (vol ** 2)[:, None, None]
                                             + (sq / vol ** 3)[:, None, None])
                         + (a.T @ a) / vol[:, None, None])
        return f, g, h
    w, mu = np.full((n, m), 1.0 / m), 0.1
    diag = np.arange(m)
    while mu > 1e-8:
        live = np.arange(n)
        for _ in range(30):
            _, g, h = total(w[live], d[live])
            g -= mu / w[live]
            h[:, diag, diag] += mu / w[live] ** 2
            x = np.linalg.solve(h, np.stack([-g, np.ones_like(g)], 2))
            p = x[:, :, 0] - x[:, :, 1] * (x[:, :, 0].sum(1) / x[:, :, 1].sum(1))[:, None]
            # stay inside: no weight reaches 0
            a = np.where(p < 0, -0.95 * w[live] / np.where(p < 0, p, -1.0), 1.0)
            a = np.minimum(a.min(1), 1.0)
            w[live] += a[:, None] * p
            live = live[~((a == 1.0) & (-(p * g).sum(1) < 0.05 * mu))]
            if not len(live):
                break
        mu *= 0.05
    return total(w, d)[0], w


class Union:
    """The least of the pieces: the plain union."""
    exact = False

    def __init__(self, items):
        self.c = list(items)
        self.bounds = Bounds.join(c.bounds for c in self.c)
        self.exact_outside = all(c.exact_outside for c in self.c)
        self.detail = min([c.detail for c in self.c] or [math.inf])

    def eval(self, p):
        d, g = np.full(len(p), np.inf), np.zeros_like(p)
        for c in self.c:
            i = np.flatnonzero((d < 0.0) | (c.bounds.dist_sq(p) < d * d))
            if len(i):
                e, h = c.eval(p[i])
                m = e < d[i]
                d[i[m]], g[i[m]] = e[m], h[m]
        return d, g


class Blend:
    """`blend` of the pieces, with the reach `k > 0`."""
    exact = exact_outside = False

    def __init__(self, items, k):
        self.c, self.k = list(items), k
        self.detail = min([0.18 * k] + [c.detail for c in self.c])
        nested = [c for c in self.c if isinstance(c, Blend)]
        self.reach = max([k] + [c.reach for c in nested])
        self.parts = []                      # the pieces of the whole tree of blends
        self.tree = self._tree(self.parts)
        # the box sets the step of the lattice, so it must not jump where two `k` meet
        self.bounds = Bounds.join(c.bounds for c in self.parts).grow(
            0.5 * self.reach * (1.0 - 1.0 / max(1, len(self.parts))))
        if not nested:
            self.tree = None

    def _tree(self, out):
        c = []
        for x in self.c:
            if isinstance(x, Blend):
                c.append(x._tree(out))
            else:
                out.append(x)
                c.append(len(out) - 1)
        return (self.k, c)

    def eval(self, p):
        if self.tree is not None:
            return blend_tree(self.tree, *self._values(self.parts, self.reach, p))
        return blend(*self._values(self.c, self.k, p), self.k)

    @staticmethod
    def _values(parts, reach, p):
        d = np.full((len(parts), len(p)), np.inf)
        g = np.zeros((len(parts), len(p), 3))
        least = np.full(len(p), np.inf)
        for j, c in enumerate(parts):
            cut, out = least + reach, c.bounds.dist_sq(p)
            i = np.flatnonzero((out <= 0.0) | ((cut > 0.0) & (out < cut * cut)))
            if len(i):
                d[j, i], g[j, i] = c.eval(p[i])
                least[i] = np.minimum(least[i], d[j, i])
        return d, g


class Offset:
    """The solid grown by `d`; a negative `d` shrinks it."""

    def __init__(self, f, d):
        self.f, self.d = f, d
        self.bounds = f.bounds.grow(max(d, 0.0))
        self.exact_outside = d >= 0.0 and f.exact_outside
        self.exact = d >= 0.0 and isinstance(f, Shape)
        self.detail = min(f.detail, 0.3 * abs(d))

    def eval(self, p):
        v, g = self.f.eval(p)
        return v - self.d, g


class Close:
    """`weld(…, fillet: r)`: `f` grown by `r` and then shrunk by `r`. `t` is the surface of
    the grown solid."""
    exact = exact_outside = False

    def __init__(self, f, t, r):
        self.f, self.t, self.r = f, t, r
        self.bounds, self.detail = f.bounds, min(f.detail, 0.35 * r)

    def eval(self, p):
        (a, ga), (b, gb) = self.f.eval(p), self.t.eval(p)
        b = b + self.r
        m = a <= b
        return np.where(m, a, b), np.where(m[:, None], ga, gb)


def distance(f):
    """The solid of `f` with a true distance: the distance to its surface."""
    return f if f.exact else Tris(*extract(f, voxel(f)))


def _piece(f):
    if isinstance(f, Blend):
        return f
    return Union(_piece(c) for c in f.c) if isinstance(f, Union) else distance(f)


def smooth(items, k):
    """`smoothmin` of the items, for `k > 0`."""
    out = []
    for f in items:
        if isinstance(f, Blend) and abs(f.k - k) <= 1e-9 * k:
            out += f.c
        else:
            out.append(_piece(f))
    return Blend(out, k)


def union(items):
    out = []
    for f in items:
        out += f.c if isinstance(f, Union) else [f]
    return out[0] if len(out) == 1 else Union(out)


def offset(f, d):
    """`offset(f, d)`."""
    if isinstance(f, Shape):
        new = None
        if f.kind == "sphere" or d < 0.0 and (
                f.kind == "box" or f.kind == "cone" and f.size[0] == f.size[1]):
            new = [x + d for x in f.size]
        if new is not None:
            return Shape(f.origin, f.axes, f.kind, new) if min(new) > 0.0 else Union([])
    ok = f.exact_outside if d > 0.0 else f.exact
    return Offset(f if ok else distance(f), d)


def close(f, r):
    """`weld(…, fillet: r)` of the union `f`."""
    h = max(0.2 * r, f.bounds.diag() / 200.0)
    g = f if f.exact_outside else Tris(*extract(f, min(h, voxel(f))))
    return Close(f, Tris(*extract(g, h, r, safe=False)), r)


def voxel(f):
    """The step of the lattice that samples `f`."""
    size = f.bounds.diag()
    return min(max(f.detail, size / 200.0), size / 60.0)


# -------------------------------------------------------------- extraction --

def surface(f):
    """The surface of `f`: the one extraction of a tree. `(vertices, triangles)`."""
    return extract(f, voxel(f))


def _eval(f, p):
    if len(p) <= CHUNK:
        return f.eval(p) if len(p) else (np.zeros(0), np.zeros((0, 3)))
    out = [f.eval(p[i:i + CHUNK]) for i in range(0, len(p), CHUNK)]
    return np.concatenate([o[0] for o in out]), np.concatenate([o[1] for o in out])


_NONE = np.zeros((0, 3)), np.zeros((0, 3), int)
_SHIFT = np.array([0.0041, 0.0087, 0.0126])        # `sdf.rs::SHIFT`


def extract(f, h, iso=0.0, safe=True):
    """The surface `f = iso` by dual contouring, on a lattice with the step `h`. The steps
    are those of `sdf.rs::extract_at`. With `safe` false the surface may cross itself: it only
    gives distances."""
    if f.bounds.empty() or not h > 0.0:
        return _NONE
    b = f.bounds.grow(max(iso, 0.0))
    i0 = np.floor(b.lo / h - _SHIFT).astype(int) - 2
    n = np.ceil(b.hi / h - _SHIFT).astype(int) + 3 - i0

    def at(i):
        return (i0 + i + _SHIFT) * h

    def grid(to, step):
        z, y, x = np.meshgrid(*(np.arange(0, to[k], step) for k in (2, 1, 0)), indexing="ij")
        return np.stack([x.ravel(), y.ravel(), z.ravel()], 1)

    # 1. the signs. `|∇f| ≤ 1`, so the value at its centre can decide a whole block
    v = np.full(int(n.prod()), np.inf)

    def ix(i):
        return (i[..., 2] * n[1] + i[..., 1]) * n[0] + i[..., 0]
    todo = grid(n, 8)
    for s, step in ((8, 2), (2, 1)):
        half = (s - 1) * 0.5
        lim = (half * math.sqrt(3.0) + 1.0) * h * (1.0 + 1e-9)
        d = _eval(f, at(todo) + half * h)[0] - iso
        def spread(own, sub):
            q = (todo[own][:, None] + grid([s] * 3, sub)[None]).reshape(-1, 3)
            return q[(q < n).all(1)]
        v[ix(spread(d < -lim, 1))] = -np.inf
        todo = spread(np.abs(d) <= lim, step)
    todo = todo[np.argsort(ix(todo), kind="stable")]
    v[ix(todo)] = _eval(f, at(todo))[0] - iso
    return _contour(f, h, iso, todo, v, n, at, ix, safe)


_AROUND = ((1, 1), (0, 1), (0, 0), (1, 0))      # the four cells around an edge, in turn
_NO = 12                                        # the sheet of an edge with no cut
# each face of a cell: its axis and side, its corners in turn, and the edge after each corner
_FACES = [(k, side,
           [(side << k) + (a << (k + 1) % 3) + (b << (k + 2) % 3)
            for a, b in ((0, 0), (1, 0), (1, 1), (0, 1))],
           [4 * ((k + 1) % 3) + 2 * side, 4 * ((k + 2) % 3) + side + 2,
            4 * ((k + 1) % 3) + 1 + 2 * side, 4 * ((k + 2) % 3) + side])
          for k in range(3) for side in (0, 1)]


def _sheets(inside, centre):
    """The sheet of each edge of each cell: the least edge that the surface joins to it
    (`sdf.rs::cell_sheets`). `inside` is `(m, 8)`, and `centre(cells, o)` tells if the place
    `o` of the cells is inside."""
    m = len(inside)
    s = np.full((m, 12), _NO)
    joins = []
    for k, side, c, e in _FACES:
        w = inside[:, c]
        cut = w != np.roll(w, -1, 1)
        for i in range(4):
            s[cut[:, i], e[i]] = e[i]
        n = cut.sum(1)
        two = np.flatnonzero(n == 2)
        if len(two):
            at = np.argsort(~cut[two], 1, kind="stable")[:, :2]
            joins.append((two, np.array(e)[at[:, 0]], np.array(e)[at[:, 1]]))
        four = np.flatnonzero(n == 4)
        if len(four):
            o = np.full(3, 0.5)
            o[k] = side
            # the corners of the other sign than the centre stand alone
            alone = w[four, 0] != centre(four, o)
            for own, pairs in ((alone, ((3, 0), (1, 2))), (~alone, ((0, 1), (2, 3)))):
                for x, y in pairs:
                    f = four[own]
                    joins.append((f, np.full(len(f), e[x]), np.full(len(f), e[y])))
    for _ in range(12):
        for f, x, y in joins:
            z = np.minimum(s[f, x], s[f, y])
            s[f, x] = s[f, y] = z
    return s


_FIT = 0.95                     # a triangle fits if it turns less than 18° from the surface


def _split(out, q, fit):
    """The two triangles of each quad, split along the shorter diagonal, or along the other
    one if only that keeps to the surface (`sdf.rs::extract_at`, step 4)."""
    def diag(s, t):
        w = out[q[:, s]] - out[q[:, t]]
        return _dot(w, w)
    even = diag(0, 2) <= diag(1, 3)
    two = [np.stack([q[:, a], q[:, b]], 1) for a, b in
           (((0, 1, 2), (0, 2, 3)), ((1, 2, 3), (1, 3, 0)))]
    t = np.where(even[:, None, None], two[0], two[1])
    a = fit(out, t.reshape(-1, 3)).reshape(-1, 2).min(1)
    ask = np.flatnonzero(a < _FIT)
    other = np.where(even[ask, None, None], two[1][ask], two[0][ask])
    better = fit(out, other.reshape(-1, 3)).reshape(-1, 2).min(1) > a[ask]
    t[ask[better]] = other[better]
    return t


def _cuts(f, h, iso, p, k, a, c):
    """The cut of each lattice edge from `p` along the axis `k`, by the root search of
    `sdf.rs::extract_at`; `a` and `c` are the values at its two ends."""
    n = len(p)
    row, start = np.arange(n), p[np.arange(n), k]
    t0, v0, t1, v1 = np.zeros(n), a.copy(), np.ones(n), c.copy()
    d, g, last, live = np.zeros(n), np.zeros((n, 3)), np.zeros(n, int), row
    for _ in range(12):
        t = t0[live] + (t1[live] - t0[live]) * v0[live] / (v0[live] - v1[live])
        p[live, k[live]] = start[live] + h * t
        d[live], g[live] = _eval(f, p[live])
        v = d[live] - iso
        go = np.abs(v) >= 1e-7 * h
        live, t, v = live[go], t[go], v[go]
        if not len(live):
            break
        # regula falsi, and the end that stays twice counts half (Illinois)
        same = (v < 0) == (a[live] < 0)
        x, y = live[same], live[~same]
        t0[x], v0[x], t1[y], v1[y] = t[same], v[same], t[~same], v[~same]
        v1[x] *= np.where(last[x] == 1, 0.5, 1.0)
        v0[y] *= np.where(last[y] == 2, 0.5, 1.0)
        last[x], last[y] = 1, 2
    return p, d, g


def _contour(f, h, iso, todo, v, n, at, ix, safe):
    """Steps 2 to 4 of `extract`: the cut edges, the vertices, the quads."""
    unit = np.eye(3, dtype=int)
    m = len(todo)
    i, k = np.repeat(todo, 3, 0), np.tile(np.arange(3), m)
    j = i + unit[k]
    ok = (j < n).all(1)
    i, j, k = i[ok], j[ok], k[ok]
    a, c = v[ix(i)], v[ix(j)]
    cut = (a < 0) != (c < 0)
    i, k, a, c = i[cut], k[cut], a[cut], c[cut]
    if not len(i):
        return _NONE
    edge, d, g = _cuts(f, h, iso, at(i).astype(float), k, a, c)
    gg = _dot(g, g)
    p = np.where((gg > 1e-12)[:, None],
                 edge - g * ((d - iso) / np.maximum(gg, 1e-12))[:, None], edge)
    nn = g / np.sqrt(np.maximum(gg, 1e-24))[:, None]
    inside = a < 0

    # 3. one vertex for each sheet of each cell, in the order of the first use
    k1, k2 = unit[(k + 1) % 3], unit[(k + 2) % 3]
    cells = np.stack([i - o1 * k1 - o2 * k2 for o1, o2 in _AROUND], 1).reshape(-1, 3)
    _, first, cell = np.unique(ix(cells), return_index=True, return_inverse=True)
    cell = cell.ravel()
    own = cells[first]
    corners = np.array([(b & 1, b >> 1 & 1, b >> 2) for b in range(8)])
    s = _sheets(v[ix(own[:, None] + corners[None])] < 0.0,
                lambda q, o: _eval(f, at(own[q]) + o * h)[0] < iso)
    slot = np.array([o1 + 2 * o2 for o1, o2 in _AROUND])
    sheet = s[cell, (4 * k[:, None] + slot).ravel()]
    _, first, inv = np.unique(cell * 13 + sheet, return_index=True, return_inverse=True)
    order = np.argsort(first)
    rank = np.empty(len(order), int)
    rank[order] = np.arange(len(order))
    who = rank[inv.ravel()]
    q = who.reshape(-1, 4)
    mine = first[order]
    lo = at(cells[mine])
    t = s[cell[mine]]
    many = ((t != _NO) & (t != sheet[mine][:, None])).any(1)

    nc = len(lo)
    P, N = np.repeat(p, 4, 0), np.repeat(nn, 4, 0)

    def total(x):
        return np.stack([np.bincount(who, x[:, j], nc) for j in range(x.shape[1])], 1)
    num = np.bincount(who, minlength=nc).astype(float)
    plain = total(np.repeat(edge, 4, 0)) / num[:, None]
    mean = total(P) / num[:, None]
    e = _dot(N, P - mean[who])
    A = total((N[:, :, None] * N[:, None, :]).reshape(-1, 9)).reshape(-1, 3, 3)
    A[:, (0, 1, 2), (0, 1, 2)] += 0.01 * num[:, None]
    x = np.linalg.solve(A, total(N * e[:, None])[:, :, None])[:, :, 0]
    # two sheets in one cell stay apart at the means of their own cuts
    # a surface that only gives distances may cross itself, so a vertex can follow a sharp
    # edge a little out of its cell
    slack = 0.0 if safe else 0.5 * h
    out = np.where(many[:, None], plain, np.clip(mean + x, lo - slack, lo + h + slack))
    live = np.flatnonzero(~many)
    for _ in range(3):
        d, g = _eval(f, out[live])
        d = d - iso
        gg = _dot(g, g)
        go = ~((np.abs(d) < 1e-7 * h) | (gg < 1e-6))
        live, d, g, gg = live[go], d[go], g[go], gg[go]
        if not len(live):
            break
        # stay in the cell, or two sheets of a thin part can cross
        out[live] = np.clip(out[live] - g * (d / gg)[:, None], lo[live] - slack, lo[live] + h + slack)

    # 4. a quad around each cut edge. A triangle that does not fit is a fold, or cuts a
    # corner: its vertices go back to the means of their cuts
    turned = np.where(inside[:, None], q, q[:, ::-1])
    by = np.argsort(who, kind="stable")
    start = np.searchsorted(who[by], np.arange(nc + 1))

    def fit(pos, t):
        """The cosine of the angle of each triangle to the best normal of its three cells."""
        u = np.cross(pos[t[:, 1]] - pos[t[:, 0]], pos[t[:, 2]] - pos[t[:, 0]])
        size = np.sqrt(_dot(u, u))
        best = np.full(len(t), -np.inf)
        for c in range(3):
            cnt = start[t[:, c] + 1] - start[t[:, c]]
            me = np.repeat(np.arange(len(t)), cnt)
            at_ = np.cumsum(cnt) - cnt
            j = by[np.arange(cnt.sum()) + np.repeat(start[t[:, c]] - at_, cnt)]
            if len(t):
                best = np.maximum(best, np.maximum.reduceat(_dot(u[me], N[j]), at_))
        return np.where(size > 0, best / np.where(size > 0, size, 1.0), 1.0)
    back = np.zeros(nc, bool)
    for _ in range(3 if safe else 0):
        t = _split(out, turned, fit).reshape(-1, 3)
        back[t[fit(out, t) < _FIT]] = True
        out[back] = plain[back]
    tri = _split(out, turned, fit)
    return _places(f, h, iso, at, i, k, inside, edge, q, out, tri)


def _places(f, h, iso, at, i, k, inside, edge, q, out, tri):
    """Two cells can meet in two places of one face, and then four quads have the same side.
    Each place gets a vertex of its own between its two cuts, on the side of the corner that
    the surface cuts off there."""
    a, b = q.ravel(), np.roll(q, -1, 1).ravel()
    key = np.minimum(a, b) * len(out) + np.maximum(a, b)
    _, inv, cnt = np.unique(key, return_inverse=True, return_counts=True)
    inv = inv.ravel()
    sides = {}
    for x in np.flatnonzero(cnt[inv] > 2):
        sides.setdefault(int(inv[x]), []).append((int(x) // 4, int(x) % 4))
    if not sides:
        return out, tri.reshape(-1, 3)
    extra = {}
    unit = np.eye(3, dtype=int)
    for e in sides.values():
        c = np.array([x for x, _ in e])
        ctr = f.eval((at(i[c]) + 0.5 * h * unit[k[c]]).mean(0)[None])[0][0] < iso
        corner = i[c] + unit[k[c]] * (inside[c] == ctr)[:, None]
        for x, (o, s) in enumerate(e):
            two = (corner == corner[x]).all(1)
            extra.setdefault(o, {})[s] = edge[c[two]].mean(0)
    pos, made, new, at_cut = list(out), {}, [], []

    def vert(p):
        pos.append(p)
        return len(pos) - 1
    for o in sorted(extra):
        ring = []
        for s in range(4):
            ring.append(int(q[o, s]))
            if s in extra[o]:
                p = extra[o][s]
                w = tuple(p.tolist())
                if w not in made:
                    made[w] = vert(p)
                ring.append(made[w])
        if not inside[o]:
            ring.reverse()
        hub = vert(edge[o])
        for x, y in zip(ring, ring[1:] + ring[:1]):
            new.append((hub, x, y))
            at_cut.append(o)
    keep = np.ones(len(q), bool)
    keep[list(extra)] = False
    tris = np.concatenate([tri[keep].reshape(-1, 3), np.array(new)])
    o = np.argsort(np.concatenate([np.repeat(np.flatnonzero(keep), 2), at_cut]), kind="stable")
    return np.array(pos), tris[o]
