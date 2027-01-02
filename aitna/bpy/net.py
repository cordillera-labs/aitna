"""The wall of a loft laid flat about one point, for a mark on it (op-sem §3.9).

The wall is a grid of facets. Each facet keeps its size and turns about the edge that it has in
common with the facet before it, in the order of the distance from the anchor. On flat sides this is
exact, also across the edge between two sides: a mark folds there. On a curved wall it is the map of a
sticker to the accuracy of the mesh.

`rust/aitna-core/src/net.rs` is the twin.
"""
from __future__ import annotations

import heapq
import math

from . import shade as _shade

_add, _sub, _dot, _cross, _unit = _shade.add, _shade.sub, _shade.dot, _shade.cross, _shade.unit

# The two triangles of the cell between the rows `i`, `i + 1` and the columns `k`, `k + 1`, as `(di, dk)`
# of their corners, for each of the two diagonals. Opposite each corner lies the next triangle:
# `(di, dk, which)`.
_TRIS = {1: (((0, 0), (1, 0), (1, 1)), ((0, 0), (1, 1), (0, 1))),
         -1: (((0, 0), (1, 0), (0, 1)), ((1, 0), (1, 1), (0, 1)))}
_NEXT = {1: (((1, 0, 1), (0, 0, 1), (0, -1, 1)), ((0, 1, 0), (-1, 0, 0), (0, 0, 0))),
         -1: (((0, 0, 1), (-1, 0, 1), (0, -1, 1)), ((0, 1, 0), (0, 0, 0), (1, 0, 0)))}


def _mul(a, k):
    return (a[0] * k, a[1] * k, a[2] * k)


class Wall:
    """The facets of a closed wall: node `i * (cols + 1) + k` of `at` is sample `k` of row `i`, and the
    last of a row is its first. `w` metres round the first section and `s` metres along name a place.
    `diagonal` says how the realizer divides a cell: 1 from node `(i, k)` to `(i + 1, k + 1)`, −1 the
    other one."""

    def __init__(self, cols, at, us, e_w, diagonal):
        self.cols, self.at, self.us, self.diagonal = cols, at, us, diagonal
        self.rows = len(at) // (cols + 1) - 1
        self.e_w = e_w
        self.e_s = sum(math.dist(at[i * (cols + 1)], at[(i + 1) * (cols + 1)]) for i in range(self.rows))
        self.ws = [u * e_w for u in us]
        self.ss = [i / self.rows * self.e_s for i in range(self.rows + 1)]

    def round(self, s):
        """The way round at the row nearest to `s`."""
        i = min(range(self.rows + 1), key=lambda i: abs(self.ss[i] - s))
        return sum(math.dist(self.node(i, k), self.node(i, k + 1)) for k in range(self.cols))

    def transformed(self, mat, s):
        return Wall(self.cols, [mat.xform_point(p) for p in self.at], self.us, self.e_w * s, self.diagonal)

    def node(self, i, k):
        """The point of row `i` and column `k`, which goes on past the seam."""
        return self.at[i * (self.cols + 1) + k % self.cols]

    def cell(self, s, w):
        """The row and the column of the cell that holds a place."""
        return (max(i for i in range(self.rows) if i == 0 or self.ss[i] <= s),
                max(k for k in range(self.cols) if k == 0 or self.ws[k] <= w))

    def place(self, u, v, p):
        """The place of the point `p` of the chart at `(u, v)`. A place goes in step with the two flat
        triangles of a cell, and `(u, v)` does not where a side gets narrower."""
        i, k = self.cell(v * self.e_s, u * self.e_w)
        best = None
        for tri in _TRIS[self.diagonal]:
            tri = [(i + a, k + b) for a, b in tri]
            a, b, c = (self.node(*t) for t in tri)
            e, f, d = _sub(b, a), _sub(c, a), _sub(p, a)
            ee, ef, ff, de, df = _dot(e, e), _dot(e, f), _dot(f, f), _dot(d, e), _dot(d, f)
            size = ee * ff - ef * ef
            if size > 0.0:
                x, y = (ff * de - ef * df) / size, (ee * df - ef * de) / size
                got = (1.0 - x - y, x, y)
                if best is None or min(got) > min(best[0]):
                    best = got, tri
        if best is None:
            return v * self.e_s, u * self.e_w
        part = [max(0.0, c) for c in best[0]]
        return (sum(c * self.ss[i] for c, (i, _k) in zip(part, best[1])) / sum(part),
                sum(c * self.w(k) for c, (_i, k) in zip(part, best[1])) / sum(part))

    def w(self, k):
        return self.ws[k % self.cols] + self.e_w * (k // self.cols)


class Lazy:
    """The `Wall` of a chart. Most charts hold no mark, so `make` runs on the first read."""

    def __init__(self, make):
        self.make, self.got = make, None

    def wall(self):
        self.got = self.got or self.make()
        return self.got

    def transformed(self, mat, s):
        return Lazy(lambda: self.wall().transformed(mat, s))


class Net:
    """The wall laid flat about the place `(s0, w0)`, where `x` of the plane runs along `way`, and
    `out` is the side of the wall that the mark is on."""

    FAR = (1e9, 1e9)

    def __init__(self, wall, s0, w0, way, out):
        self.wall, self.s0, self.w0 = wall, s0, w0
        n = wall.cols
        i0, k0 = wall.cell(s0, w0)
        self.lo, self.hi = k0 - n // 2 - 1, k0 + n // 2 + 2       # the columns of the net
        self.xy = {}
        self.start = (i0, k0, self._half(i0, k0, s0, w0))
        tri = self._corners(*self.start)
        pts = [wall.node(i, k) for i, k in tri]
        bary = self._place_in(tri, s0, w0)
        o = tuple(sum(b * p[q] for b, p in zip(bary, pts)) for q in range(3))
        nrm = _unit(_cross(_sub(pts[1], pts[0]), _sub(pts[2], pts[0])))
        self.flat = nrm != (0.0, 0.0, 0.0)            # no: the anchor is on the tip of a loft
        if not self.flat:
            return
        if _dot(nrm, out) < 0.0:
            nrm = _mul(nrm, -1.0)
        x_ = _unit(_sub(way, _mul(nrm, _dot(way, nrm))))
        y_ = _cross(nrm, x_)
        heap = [(x * x + y * y, i, k, x, y) for (i, k), p in zip(tri, pts)
                for x, y in ((_dot(_sub(p, o), x_), _dot(_sub(p, o), y_)),)]
        first = {(i, k): (x, y) for _d, i, k, x, y in heap}
        (ax, ay), (bx, by), (cx, cy) = (first[t] for t in tri)
        self.turn = 1.0 if (bx - ax) * (cy - ay) - (cx - ax) * (by - ay) >= 0.0 else -1.0
        heapq.heapify(heap)
        while heap:
            _d, i, k, x, y = heapq.heappop(heap)
            if (i, k) in self.xy:
                continue
            if (i, k) not in first:
                # each triangle that has its other two corners gives a place. The one that the
                # line from the anchor goes through gives the best one
                at = [self._lay(tri, m) for tri, m in self._ready(i, k, (i, k))]
                at = [a for a in at if a is not None]
                all_ = sum(a[2] for a in at)
                x, y = sum(a[2] * a[0] for a in at) / all_, sum(a[2] * a[1] for a in at) / all_
            self.xy[i, k] = (x, y)
            for tri, m in self._ready(i, k, None):
                at = self._lay(tri, m)
                if at is not None:
                    heapq.heappush(heap, (at[0] * at[0] + at[1] * at[1], *tri[m], at[0], at[1]))

    def _corners(self, i, k, half):
        return [(i + a, k + b) for a, b in _TRIS[self.wall.diagonal][half]]

    def _half(self, i, k, s, w):
        """Which triangle of the cell `(i, k)` holds the place."""
        W = self.wall
        a = (s - W.ss[i]) / (W.ss[i + 1] - W.ss[i])
        b = (w - W.w(k)) / (W.w(k + 1) - W.w(k))
        return (0 if a >= b else 1) if W.diagonal == 1 else (0 if a + b <= 1.0 else 1)

    def _place_in(self, tri, s, w):
        """The weights of the corners of `tri` at a place."""
        W = self.wall
        return _weights([(W.w(k), W.ss[i]) for i, k in tri], w, s)

    def _ready(self, i, k, node):
        """The triangles about the node `(i, k)` with one corner that is not in the plane yet, and
        which corner: `node`, or any."""
        out = []
        for di in (-1, 0):
            for dk in (-1, 0):
                if not (0 <= i + di < self.wall.rows and self.lo <= k + dk < self.hi):
                    continue
                for half in (0, 1):
                    tri = self._corners(i + di, k + dk, half)
                    todo = [m for m in range(3) if tri[m] not in self.xy]
                    if (i, k) in tri and len(todo) == 1 and node in (None, tri[todo[0]]):
                        out.append((tri, todo[0]))
        return out

    def _lay(self, tri, m):
        """`(x, y, weight)` of the corner `m` of a triangle that has its two others in the plane."""
        W = self.wall
        r, p, q = tri[m], tri[(m + 1) % 3], tri[(m + 2) % 3]
        at, (px, py), (qx, qy) = W.node(*p), self.xy[p], self.xy[q]
        e, f = _sub(W.node(*q), at), _sub(W.node(*r), at)
        ee = _dot(e, e)
        dx, dy = qx - px, qy - py
        flat = math.sqrt(dx * dx + dy * dy)
        if ee <= 0.0 or flat <= 0.0:
            return None
        t = _dot(f, e) / ee
        g = _sub(f, _mul(e, t))
        h = self.turn * math.sqrt(_dot(g, g))
        x = px + dx * t - dy / flat * h
        y = py + dy * t + dx / flat * h
        # where the line from the anchor to the corner meets the edge, 0 to 1 on it
        d = dy * x - dx * y
        c = (px * y - py * x) / d if d != 0.0 else 9.0
        return x, y, 1.0 / (1e-3 + max(0.0, -c, c - 1.0))

    def _flat(self, tri):
        """The corners of a triangle in the plane. None where the net does not hold it or folds."""
        got = [self.xy.get(t) for t in tri]
        if None in got:
            return None
        (ax, ay), (bx, by), (cx, cy) = got
        d = ((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)) * self.turn
        return got if d > 1e-12 * self.wall.e_w ** 2 else None

    def find_triangle(self, x, y):
        """`(corners, weights)` of the triangle below `(x, y)`: a walk from the anchor toward the
        point. Past the end of the wall it is the last triangle, and a weight is negative."""
        i, k, half = self.start
        tri = self._corners(i, k, half)
        b = _weights(self._flat(tri) or [self.xy[t] for t in tri], x, y)
        for _ in range(4 * (self.wall.rows + self.wall.cols)):
            for v, m in sorted((v, m) for m, v in enumerate(b)):
                if v >= -1e-12:
                    return tri, b
                di, dk, other = _NEXT[self.wall.diagonal][half][m]
                if not (0 <= i + di < self.wall.rows and self.lo <= k + dk < self.hi):
                    continue
                to = self._corners(i + di, k + dk, other)
                flat = self._flat(to)
                if flat is not None:
                    i, k, half, tri, b = i + di, k + dk, other, to, _weights(flat, x, y)
                    break
            else:
                break
        return tri, b

    def walk(self, x, y):
        """The place `(s, w)` of a point of the plane, and the direction of `x` there."""
        W = self.wall
        tri, b = self.find_triangle(x, y)
        s = sum(c * W.ss[i] for c, (i, _k) in zip(b, tri))
        w = sum(c * W.w(k) for c, (_i, k) in zip(b, tri))
        (ax, ay), (bx, by), (cx, cy) = (self.xy[t] for t in tri)
        pa, pb, pc = (W.node(*t) for t in tri)
        d = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay)
        way = _sub(_mul(_sub(pb, pa), (cy - ay) / d), _mul(_sub(pc, pa), (by - ay) / d))
        return s, w, way

    def find(self, s, w):
        """The `(x, y)` of a place. The inverse of `walk`."""
        W = self.wall
        k = min(max((k for k in range(self.lo, self.hi) if W.w(k) <= w), default=self.lo), self.hi - 1)
        i = max(i for i in range(W.rows) if i == 0 or W.ss[i] <= s)
        tri = self._corners(i, k, self._half(i, k, s, w))
        b = self._place_in(tri, s, w)
        got = [self.xy.get(t, self.FAR) for t in tri]
        return sum(c * p[0] for c, p in zip(b, got)), sum(c * p[1] for c, p in zip(b, got))

    def point(self, x, y):
        """The point of the facets at a point of the plane."""
        tri, b = self.find_triangle(x, y)
        pa, pb, pc = (self.wall.node(*t) for t in tri)
        return tuple(b[0] * pa[q] + b[1] * pb[q] + b[2] * pc[q] for q in range(3))

    def fits(self, x, y):
        """Is the line to `(x, y)` in the net, less than half a turn round?"""
        _tri, b = self.find_triangle(x, y)
        s, w, _way = self.walk(x, y)
        past = not 0.0 < s < self.wall.e_s
        return (min(b) >= -1e-9 or past) and abs(w - self.w0) < 0.499 * self.wall.e_w

    def columns(self, lo, hi):
        """The columns of the net across `lo..hi`, with one more on each side."""
        ks = range(self.lo, self.hi + 1)
        first = max([k for k in ks if self.wall.w(k) <= lo] or [self.lo])
        last = min([k for k in ks if self.wall.w(k) >= hi] or [self.hi])
        return list(range(max(self.lo, first - 1), min(self.hi, last + 1) + 1))

    def off_chord(self, pts, length):
        """How far the facets below `pts` stand off a chord of `length`. The cells of a relief are
        such chords."""
        lo = [min(p[q] for p in pts) - length for q in (0, 1)]
        hi = [max(p[q] for p in pts) + length for q in (0, 1)]
        d = 0.25 * length
        nx, ny = (math.ceil((hi[q] - lo[q]) / d) for q in (0, 1))
        at = [[self.point(lo[0] + d * i, lo[1] + d * j) for j in range(ny + 1)] for i in range(nx + 1)]
        far = 0.0
        for i in range(nx + 1):
            for j in range(ny + 1):
                for a, b in ((1, 0), (0, 1)):
                    if i + 4 * a > nx or j + 4 * b > ny:
                        continue
                    p, q = at[i][j], at[i + 4 * a][j + 4 * b]
                    for m in (1, 2, 3):
                        t, c = 0.25 * m, at[i + m * a][j + m * b]
                        g = [p[z] + (q[z] - p[z]) * t - c[z] for z in range(3)]
                        far = max(far, math.sqrt(_dot(g, g)))
        return far


def _weights(tri, x, y):
    """The weights of the three corners `tri` of a triangle at `(x, y)`."""
    (ax, ay), (bx, by), (cx, cy) = tri
    d = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay)
    u = ((x - ax) * (cy - ay) - (cx - ax) * (y - ay)) / d
    v = ((bx - ax) * (y - ay) - (x - ax) * (by - ay)) / d
    return 1.0 - u - v, u, v
