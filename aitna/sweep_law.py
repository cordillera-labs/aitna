"""The scale and the twist of a `sweep` along its rail (op-sem §3.6). Pure Python, no bpy.

    X(s, p) = r(s) + F(s) · R(φ(s)) · diag(k₁(s), k₂(s)) · p,    s in 0..1

`r` is the rail and `F = [u v]` its transported frame (`chart._section_frames`). `table` samples
`(k₁, k₂, φ)` at the stations that the rail and the law need. The IR holds that table, `Sweep.law`,
and each realizer makes one ring for each row. `rust/aitna-core/src/sweep_law.rs` is the twin.
"""
from __future__ import annotations

import math

from . import fmath

TURN = 2 * math.pi / 64      # the largest turn between two rings, up to rounding
FLAT = 1 / 512               # the error of a chord of `k`, as a part of the largest `k`
FINEST = 1 / 4096            # no two stations are closer than this, except on the rail
GRID = 64
EDGE = 1 / 8                 # the longest edge of a section that turns, as a part of its reach
_SAME = 1e-9                 # two stations this close are one


def fractions(pts):
    """The fraction of the length of the polyline `pts` at each of its points."""
    acc = [0.0]
    for a, b in zip(pts, pts[1:]):
        acc.append(acc[-1] + math.dist(a, b))
    total = acc[-1] or 1.0
    return [a / total for a in acc[:-1]] + [1.0]


def table(f, fr, turn=TURN, point=False):
    """`[(s, k₁, k₂, φ)]` for the law `f(s) = (k₁, k₂, φ)`, with a row at each fraction of `fr`
    and rows between them where the law needs them. A ValueError names a bad value and its `s`.
    For a `point` each scale is legal: a point has no area that can fold."""
    seen = {}

    def at(s):
        if s not in seen:
            y = seen[s] = f(s)
            k = y[:2]
            if not all(map(math.isfinite, y)):
                raise ValueError(f"the `scale:` or `twist:` of a `sweep` is no finite number at s = {s:g}")
            if point:
                return y
            if min(k) < 0:
                raise ValueError(f"the `scale:` of a `sweep` is negative at s = {s:g}")
            if min(k) == 0 and (0 < s < 1 or max(k) > 0):
                raise ValueError(f"the `scale:` of a `sweep` is 0 at s = {s:g}: it can be 0 only at an "
                                 f"end of the rail, and for X and Y together")
        return seen[s]

    peak = max(max(map(abs, at(j / GRID)[:2])) for j in range(GRID + 1))
    lim = (FLAT * peak, FLAT * peak, turn / 16)

    def straight(a, b):
        ya, yb = at(a), at(b)
        if abs(yb[2] - ya[2]) > turn * (1 + 1e-9):
            return False
        probes = [a + (b - a) * t for t in (0.25, 0.5, 0.75)]
        probes += [j / GRID for j in range(int(a * GRID) + 1, GRID) if j / GRID < b]
        for s in probes:
            t = (s - a) / (b - a)
            for p, q, y, e in zip(ya, yb, at(s), lim):
                if abs(p + (q - p) * t - y) > e:
                    return False
        return True

    rows = [(0.0, *at(0.0))]

    def split(a, b):
        if b - a > FINEST and not straight(a, b):
            m = (a + b) / 2
            split(a, m)
            split(m, b)
        else:
            rows.append((b, *at(b)))

    for a, b in zip(fr, fr[1:]):
        if b > a:
            split(a, b)
    return rows


def is_plain(rows):
    return all(r[1:] == (1.0, 1.0, 0.0) for r in rows)


def merge(law, fr):
    """The rows of `law` and a row at each point of the rail: `[(s, k₁, k₂, φ, j)]`, with `j` the
    rail point or None."""
    out, j = [], 0
    for i, row in enumerate(law):
        while j < len(fr) and fr[j] < row[0] - _SAME:
            a, b = law[i - 1], row
            t = (fr[j] - a[0]) / (b[0] - a[0])
            out.append((fr[j], *(p + (q - p) * t for p, q in zip(a[1:], b[1:])), j))
            j += 1
        own = None
        while j < len(fr) and abs(fr[j] - row[0]) <= _SAME:
            own, j = j if own is None else own, j + 1
        out.append((*row, own))
    return out


def spin(phi, x, y):
    c, s = fmath.cos(phi), fmath.sin(phi)
    return (c * x - s * y, s * x + c * y)


def refine(rows, verts2d, loops, sides):
    """Split the long edges of the outline where the section turns. A strip of the wall between
    two turned edges is a saddle, and its two triangles lie beside it by `length · Δφ / 4`. Gives
    `(verts2d, loops, sides, cuts)`; `cuts[p, q]` are the new points on the edge from `p` to `q`."""
    if all(r[3] == rows[0][3] for r in rows):
        return verts2d, loops, sides, {}
    verts, out, new_sides, cuts = list(verts2d), [], [], {}
    piece = EDGE * max(math.hypot(*p) for p in verts2d)
    for li, (loop, wraps) in enumerate(loops):
        ids, steps = [], []
        for k in range(len(loop) if wraps else len(loop) - 1):
            p, q = loop[k], loop[(k + 1) % len(loop)]
            a, b = verts2d[p], verts2d[q]
            n = max(1, math.ceil(math.dist(a, b) / piece - _SAME))
            own = range(len(verts), len(verts) + n - 1)
            verts += [tuple(x + (y - x) * (i / n) for x, y in zip(a, b)) for i in range(1, n)]
            if n > 1:
                cuts[p, q] = list(own)
            ids += [p, *own]
            if li < len(sides):
                tp, tq = sides[li][k]
                at = [tuple(x + (y - x) * (i / n) for x, y in zip(tp, tq)) for i in range(n + 1)]
                steps += zip(at, at[1:])
        out.append((ids if wraps else ids + [loop[-1]], wraps))
        new_sides.append(steps)
    return verts, out, new_sides if sides else sides, cuts


def poses(rows, fr, frames):
    """The frame `(P, u, v)` of each row: that of its rail point, else the point between two
    neighbours, so the wall is the wall of the sweep with no law."""
    out, i = [], 0
    for s, *_, j in rows:
        if j is not None:
            out.append(frames[j])
            continue
        while fr[i + 1] < s:
            i += 1
        t = (s - fr[i]) / (fr[i + 1] - fr[i])
        out.append(tuple(tuple(p + (q - p) * t for p, q in zip(a, b))
                         for a, b in zip(frames[i], frames[i + 1])))
    return out


def ring(row, pose, verts2d):
    """The points of one section."""
    (P, u, v), (_, kx, ky, phi, _) = pose, row
    out = []
    for x, y in verts2d:
        a, b = spin(phi, kx * x, ky * y)
        out.append(tuple(P[i] + u[i] * a + v[i] * b for i in range(3)))
    return out


def closing(rows, verts2d, loops):
    """On a closed rail: the point of the first section that each point of the last one meets."""
    (_, ax, ay, a, _), (_, bx, by, b, _) = rows[0], rows[-1]
    first = [spin(a, ax * x, ay * y) for x, y in verts2d]
    last = [spin(b, bx * x, by * y) for x, y in verts2d]
    tol = 1e-6 * max(math.hypot(*p) for p in first)
    to = list(range(len(verts2d)))
    for loop, closed in loops:
        for p in loop:
            q = min(loop, key=lambda q: math.dist(last[p], first[q]))
            if ax == 0 or math.dist(last[p], first[q]) > tol or not closed and q != p:
                raise ValueError("on a closed rail the section of a `sweep` at the end must be the "
                                 "section at the start: give `scale:` one value at 0 and at 1, and let "
                                 "`twist:` make whole turns, or turns that the profile repeats at")
            to[p] = q
    return to


def folds(poses, rings, loops):
    """Does a point of the outline go back along the rail between two sections? There the scaled
    profile is wider than the bend (`k·ρ·κ ≥ 1`) and the solid is inside out. Its wall need not
    cross itself, because the sections have different sizes."""
    return any(_goes_back(*step, loops) for step in _steps(poses, rings))


def _steps(poses, rings):
    return zip(poses, poses[1:], rings, rings[1:])


def _goes_back(f, g, a, b, loops):
    t = [q - p for p, q in zip(f[0], g[0])]
    return any(sum((b[p][i] - a[p][i]) * t[i] for i in range(3)) <= 0 for loop, _ in loops for p in loop)


def short_leg(poses, rings, loops, turns):
    """The message for a miter that does not fit: a step beside a corner of the rail is shorter than
    the miter reaches along it, so a point of the outline goes back there. None where each one fits.
    `turns` are the numbers of the sections at a corner."""
    for i, (f, g, a, b) in enumerate(_steps(poses, rings)):
        at = f if i in turns else g if i + 1 in turns else None
        if at and _goes_back(f, g, a, b, loops):
            where = ", ".join(f"{0.0 + round(c, 4):g}" for c in at[0])
            long = 0.0 + round(math.dist(f[0], g[0]), 4)
            return (f"the `sweep` has no room for the miter at the corner ({where}) of its rail: the leg beside "
                    f"it is {long:g} long, and the profile needs more. Make the leg longer, or round "
                    f"the corner with `corner: fillet(r)`, or turn the profile there with `corner: pivot`")
    return None


def runs(crossed, steps):
    """The steps of a rail in the longest runs in which no two steps cross, as `(start, end)`.
    `crossed` holds the pairs `(i, j)` of steps that cross, with `i < j`."""
    out, start = [], 0
    for j in range(1, steps):
        if any(b == j and a >= start for a, b in crossed):
            out.append((start, j))
            start = j
    return out + [(start, steps)]


def holes(verts, loops):
    """For each loop of a section, is it the rim of a hole? A hole lies inside an odd number of the
    other loops. The test takes the middle of the first edge, because two loops can share a point."""
    def inside(x, y, loop):
        odd = False
        for p, q in zip(loop, loop[1:] + loop[:1]):
            (ax, ay), (bx, by) = verts[p], verts[q]
            odd ^= (ay > y) != (by > y) and x < ax + (bx - ax) * (y - ay) / (by - ay)
        return odd

    out = []
    for i, (loop, _) in enumerate(loops):
        (ax, ay), (bx, by) = verts[loop[0]], verts[loop[1]]
        mid = (ax + bx) / 2, (ay + by) / 2
        out.append(sum(inside(*mid, o) for j, (o, _) in enumerate(loops) if j != i) % 2 == 1)
    return out


def slope(x0, x1, x2):
    """The derivative at `x0 = (s, point)` of the parabola through three points."""
    (a, p), (b, q), (c, r) = x0, x1, x2
    wa = ((a - b) + (a - c)) / ((a - b) * (a - c))
    wb = (a - c) / ((b - a) * (b - c))
    wc = (a - b) / ((c - a) * (c - b))
    return tuple(wa * i + wb * j + wc * k for i, j, k in zip(p, q, r))


class Wall:
    """The rings of a swept wall, and the direction ALONG the wall at each point."""

    def __init__(self, rows, rings, smooth, to):
        self.rows, self.rings, self.smooth, self.to = rows, rings, smooth, to
        self.back = None if to is None else {q: p for p, q in enumerate(to)}

    def at(self, r, p):
        """`(s, point)` of the point `p` of ring `r`, or None past an open end."""
        n = len(self.rows) - 1
        if 0 <= r <= n:
            return self.rows[r][0], self.rings[r][p]
        if self.to is None:
            return None
        r, p, turn = (r + n, self.back[p], -1.0) if r < 0 else (r - n, self.to[p], 1.0)
        return self.rows[r][0] + turn, self.rings[r][p]

    def along(self, r, end, p):
        """At the start (or the end) of the quad between the rings `r` and `r + 1`."""
        q, d = (r + 1, -1) if end else (r, 1)
        here, there = self.at(q, p), self.at(q + d, p)
        other = self.at(q - d, p) if self.smooth[q] else None
        if other is None and 0 < q + d < len(self.rows) - 1 and self.smooth[q + d]:
            other = self.at(q + 2 * d, p)
        if other is not None:
            return slope(here, there, other)
        return tuple(d * (b - a) for a, b in zip(here[1], there[1]))


def smooth_rows(rows, sides, join, closed):
    """Is the rail smooth at each row? `sides` are the tangents of the steps of the rail."""
    n = len(sides)

    def one(j):
        if j is None or not closed and j in (0, n):
            return True
        return join(sides[(j - 1) % n][1], sides[j % n][0])
    return [one(r[4]) for r in rows]


def tangent(rows, r, near, t):
    """The outline tangent `t` of the profile in the section `r`, in the frame of the rail. A
    section that is a point takes the scale of the section `near`."""
    kx, ky = rows[r][1:3] if rows[r][1] else rows[near][1:3]
    return spin(rows[r][3], kx * t[0], ky * t[1])
