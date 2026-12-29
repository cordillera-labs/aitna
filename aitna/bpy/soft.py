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
        for (ax, ay), (bx, by) in zip(pts, pts[1:]):
            ex, ey = bx - ax, by - ay
            ee = ex * ex + ey * ey
            t = np.clip(((rho - ax) * ex + (z - ay) * ey) / ee, 0.0, 1.0) if ee > 0 else 0.0
            qx, qy = ax + ex * t, ay + ey * t
            d = (rho - qx) ** 2 + (z - qy) ** 2
            m = d < best
            best, fr, fz = np.where(m, d, best), np.where(m, qx, fr), np.where(m, qy, fz)
        inside = (np.abs(z) < h) & (rho * 2.0 * h < r0 * (h - z) + r1 * (h + z))
        s, d = np.where(inside, -1.0, 1.0), np.sqrt(best)
        on = d <= 1e-14
        dd, wall = np.where(on, 1.0, d), math.sqrt(4.0 * h * h + (r0 - r1) ** 2)
        gr = np.where(on, 2.0 * h / wall, s * (rho - fr) / dd)
        gz = np.where(on, (r0 - r1) / wall, s * (z - fz) / dd)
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
        on = d <= 1e-14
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
        self.bounds = Bounds.join(c.bounds for c in self.c).grow(
            0.5 * k * (1.0 - 1.0 / max(1, len(self.c))))
        self.detail = min([0.18 * k] + [c.detail for c in self.c])

    def eval(self, p):
        d = np.full((len(self.c), len(p)), np.inf)
        g = np.zeros((len(self.c), len(p), 3))
        least = np.full(len(p), np.inf)
        for j, c in enumerate(self.c):
            cut, out = least + self.k, c.bounds.dist_sq(p)
            i = np.flatnonzero((out <= 0.0) | ((cut > 0.0) & (out < cut * cut)))
            if len(i):
                d[j, i], g[j, i] = c.eval(p[i])
                least[i] = np.minimum(least[i], d[j, i])
        return blend(d, g, self.k)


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
    return Close(f, Tris(*extract(g, h, r)), r)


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


def extract(f, h, iso=0.0):
    """The surface `f = iso` by dual contouring, on a lattice with the step `h`. The steps
    are those of `sdf.rs::extract_at`."""
    if f.bounds.empty() or not h > 0.0:
        return _NONE
    b = f.bounds.grow(max(iso, 0.0))
    i0 = np.floor(b.lo / h).astype(int) - 2
    n = np.ceil(b.hi / h).astype(int) + 3 - i0

    def at(i):
        return (i0 + i) * h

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
    return _contour(f, h, iso, todo, v, n, at, ix)


def _contour(f, h, iso, todo, v, n, at, ix):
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
    p = at(i).astype(float)
    p[np.arange(len(p)), k] += h * a / (a - c)
    d, g = _eval(f, p)
    gg = _dot(g, g)
    p = np.where((gg > 1e-12)[:, None], p - g * ((d - iso) / np.maximum(gg, 1e-12))[:, None], p)
    nn = g / np.sqrt(np.maximum(gg, 1e-24))[:, None]
    k1, k2 = unit[(k + 1) % 3], unit[(k + 2) % 3]
    cells = np.stack([i - o1 * k1 - o2 * k2 for o1, o2 in ((1, 1), (0, 1), (0, 0), (1, 0))], 1)
    key, first, inv = np.unique(ix(cells).ravel(), return_index=True, return_inverse=True)
    # the order of the first use, as in the Rust kernel
    order = np.argsort(first)
    rank = np.empty(len(order), int)
    rank[order] = np.arange(len(order))
    q = rank[inv].reshape(-1, 4)
    lo = at(cells.reshape(-1, 3)[first[order]])

    # 3. one vertex for each cell, nearest to its tangent planes
    nc = len(lo)
    who = q.ravel()
    P, N = np.repeat(p, 4, 0), np.repeat(nn, 4, 0)

    def total(x):
        return np.stack([np.bincount(who, x[:, j], nc) for j in range(x.shape[1])], 1)
    num = np.bincount(who, minlength=nc).astype(float)
    mean = total(P) / num[:, None]
    e = _dot(N, P - mean[who])
    A = total((N[:, :, None] * N[:, None, :]).reshape(-1, 9)).reshape(-1, 3, 3)
    A[:, (0, 1, 2), (0, 1, 2)] += 0.01 * num[:, None]
    x = np.linalg.solve(A, total(N * e[:, None])[:, :, None])[:, :, 0]
    out = np.clip(mean + x, lo, lo + h)
    live = np.arange(nc)
    for _ in range(3):
        d, g = _eval(f, out[live])
        d = d - iso
        gg = _dot(g, g)
        go = ~((np.abs(d) < 1e-7 * h) | (gg < 1e-6))
        live, d, g, gg = live[go], d[go], g[go], gg[go]
        if not len(live):
            break
        # stay in the cell, or two sheets of a thin part can cross
        out[live] = np.clip(out[live] - g * (d / gg)[:, None], lo[live], lo[live] + h)

    # 4. a quad around each cut edge, split along the shorter diagonal
    q = np.where((a < 0)[:, None], q, q[:, ::-1])

    def diag(s, t):
        w = out[q[:, s]] - out[q[:, t]]
        return _dot(w, w)
    even = (diag(0, 2) <= diag(1, 3))[:, None]
    t1 = np.where(even, q[:, (0, 1, 2)], q[:, (1, 2, 3)])
    t2 = np.where(even, q[:, (0, 2, 3)], q[:, (1, 3, 0)])
    return out, np.stack([t1, t2], 1).reshape(-1, 3)
