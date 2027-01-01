"""A solid after a bend along a path (op-sem §3.6, "The bend"). Pure Python, no bpy.

    B(x, y, z) = C(s) + y·X(s) + z·Y(s),    s = x + x0

`C` is the path by its exact length, and `X`, `Y` are the axes of `frame_law`. The mesh of the
straight solid is cut at one plane for each step of the path, and each point then moves by `B`.
Before the first step and after the last one the path goes on straight.
`rust/aitna-core/src/bend.rs` is the twin.
"""
from __future__ import annotations

import math
from bisect import bisect_left, bisect_right

from . import frame_law as _frame

FOLDS = 0.01                    # the part of its length that a layer must keep; less is a fold
SMOOTH_SIN = 1e-3               # `shade.SMOOTH_SIN`
STEP_COS = 0.9914448613738104   # cos(tau / 48), the largest turn of the path in one step
ON = 1e-6                       # a point this near to a plane lies on it, as a part of the length


def _add(a, b): return (a[0] + b[0], a[1] + b[1], a[2] + b[2])
def _sub(a, b): return (a[0] - b[0], a[1] - b[1], a[2] - b[2])
def _mul(a, k): return (a[0] * k, a[1] * k, a[2] * k)
def _dot(a, b): return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
def _len(a): return math.sqrt(_dot(a, a))


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _unit(a):
    n = _len(a)
    return (a[0] / n, a[1] / n, a[2] / n) if n > 1e-300 and n < math.inf else (0.0, 0.0, 0.0)


def _mix(a, b, f): return _add(_mul(a, 1.0 - f), _mul(b, f))


def fine(deriv, steps, most=STEP_COS):
    """`steps`, with more of them on each piece that turns by more than `most` (its cosine) in one
    step. `deriv(i, t)` is the derivative of the piece `i`. A sweep of a thin profile does not show
    such a turn, and a thick solid does."""
    def turns(i, n):
        ts = [_unit(deriv(i, k / n)) for k in range(n + 1)]
        return any(_dot(a, b) < most - 1e-9 for a, b in zip(ts, ts[1:]))
    # a turn with no speed stays a sharp one, so the count has an end
    return [next((n << k for k in range(6) if not turns(i, n << k)), n << 6) for i, n in enumerate(steps)]


class Rail:
    """The path of a bend. `s` is the length at each point of `pts`, `sides` holds the exact
    direction at the two ends of each step, and `bow` the curvature at five places of each step."""

    def __init__(self, pts, s, sides, bow, up=None):
        if len(pts) < 2 or len(s) != len(pts) or len(sides) + 1 != len(pts) or s[-1] <= 0:
            raise ValueError("E-ARG: the path of a `bend` has no length")
        # two equal points of a `catmull` make steps with no length
        pts, s, sides, bow, least = list(pts), list(s), list(sides), list(bow), 1e-3 * ON * s[-1]
        for i in range(len(s) - 1, 0, -1):
            if s[i] - s[i - 1] <= least:
                del s[i], pts[i], sides[i - 1], bow[i - 1]
        last = len(pts) - 1
        frames = _frame.rail_frames(pts, (sides[0][0], sides[-1][1]), up)
        self.s, self.at, self.corners, self.bow = s, [], [], bow
        self.closed = _frame.is_loop(pts)
        for i, p in enumerate(pts):
            a, b = sides[max(i, 1) - 1][1], sides[min(i, last - 1)][0]
            if i == 0:
                t = b
            elif i == last:
                t = a
            else:
                d = _dot(a, b)
                if not (d > 0 and _len(_cross(a, b)) < SMOOTH_SIN):
                    self.corners.append(i)
                t = _unit(_add(a, b))
            axes = _frame.axes_up(t, up) if up is not None else None
            x = axes[0] if axes else _frame.posed(frames[i][1], t)
            self.at.append((tuple(p), t, x, _cross(t, x)))

    def step(self, s):
        """The step that holds `s`: 0 is before the path, and `len(self.at)` after it."""
        return bisect_right(self.s, s)

    def map(self, k, s, y, z):
        """`B` in the step `k`, and its derivative."""
        n = len(self.at)
        if k == 0 or k == n:
            i = min(k, n - 1)
            p, t, u, v = self.at[i]
            return (_add(_add(p, _mul(t, s - self.s[i])), _add(_mul(u, y), _mul(v, z))), (t, u, v))
        (p, t, u, v), (p1, t1, u1, v1) = self.at[k - 1], self.at[k]
        d = 1.0 / (self.s[k] - self.s[k - 1])
        f = (s - self.s[k - 1]) / (self.s[k] - self.s[k - 1])
        turn = _add(_mul(_sub(u1, u), y * d), _mul(_sub(v1, v), z * d))
        place = _mix(_add(p, _add(_mul(u, y), _mul(v, z))), _add(p1, _add(_mul(u1, y), _mul(v1, z))), f)
        return place, (_add(_unit(_mix(t, t1, f)), turn), _unit(_mix(u, u1, f)), _unit(_mix(v, v1, f)))

    def kept(self, k, s, y, z):
        """The part of its length that the solid keeps at the length `s` and the place `(y, z)` of
        the step `k`, and the curvature there."""
        a, b = (_add(_mul(u, y), _mul(v, z)) for _, _, u, v in (self.at[k - 1], self.at[k]))
        f = min(1.0, max(0.0, (s - self.s[k - 1]) / (self.s[k] - self.s[k - 1])))
        q = int(min(4.0 * f, 3.0))
        bow = _mix(self.bow[k - 1][q], self.bow[k - 1][q + 1], 4.0 * f - q)
        return 1.0 - _dot(bow, _mix(a, b, f)), _len(bow)

    def bounds(self, lo, hi, x0):
        """A box around the box `lo` to `hi` after the bend, with `x = 0` at the length `x0`."""
        a, b = lo[0] + x0, hi[0] + x0
        ps = [self.map(self.step(s), s, y, z)[0]
              for s in (a, b, *(s for s in self.s if a < s < b))
              for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
        return tuple(map(min, zip(*ps))), tuple(map(max, zip(*ps)))


class Bent:
    """The mesh of a bent solid. The triangle `i` is a piece of the triangle `source[i]` of the
    straight mesh, with the corners at `weights[i]` of it, and lies in the step `step[i]`."""

    def __init__(self):
        self.pos, self.straight, self.tris = [], [], []
        self.source, self.weights, self.normals, self.step = [], [], [], []


def _show(x): return f"{float(f'{x:.3e}'):.12g}"


def bend(pos, tris, normals, rail, x0):
    """Bend the triangles `tris` with the corner normals `normals`; `x = 0` lies at `x0`."""
    at, n, total = rail.s, len(rail.s), rail.s[-1]
    s = []
    for p in pos:
        q = p[0] + x0
        k = rail.step(q)
        s.append(next((at[i] for i in (max(k, 1) - 1, min(k, n - 1)) if abs(at[i] - q) <= ON * total), q))
    used = [s[v] for t in tris for v in t]
    lo, hi = min(used), max(used)
    if rail.closed and (lo < 0 or hi > total):
        raise ValueError(
            f"E-ARG: the solid of this `bend` is {_show(hi - lo)} long and does not fit on its closed path, "
            f"which is {_show(total)} long: its two ends cross. Make the solid shorter, or the path longer")
    i = next((i for i in rail.corners if lo < at[i] < hi), None)
    if i is not None:
        raise ValueError(
            f"E-ARG: the path of this `bend` has a corner at {_show(100 * at[i] / total)} % of its length, and "
            f"a solid cannot bend over a corner. Round the path with `elbow(…, fillet: r)`, or draw it "
            f"with `arc` or `catmull`")

    out, cuts = Bent(), {}
    out.straight = [tuple(p) for p in pos]
    one = ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0))
    for i, t in enumerate(tris):
        a, b = min(s[v] for v in t), max(s[v] for v in t)
        # the steps that the triangle has an inside in; a triangle in a plane takes the one after it
        first = rail.step(a)
        last = max(first, bisect_left(at, b))
        for k in range(first, last + 1):
            begin = at[k - 1] if k > first else -math.inf
            end = at[k] if k < last else math.inf
            loop = []               # the corners between the two planes: point, normal, weights
            for c in range(3):
                d = (c + 1) % 3
                v, w = t[c], t[d]
                sv, sw = s[v], s[w]
                if begin <= sv <= end:
                    loop.append((v, normals[i][c], one[c]))
                planes = [(begin, k - 1), (end, k)]
                for x, plane in planes if sw >= sv else planes[::-1]:
                    if (sv < x) == (sw < x) or sv == x or sw == x:
                        continue
                    key = (min(v, w), max(v, w), plane)
                    q = cuts.get(key)
                    if q is None:
                        f = (x - s[key[0]]) / (s[key[1]] - s[key[0]])
                        p, r = pos[key[0]], pos[key[1]]
                        q = cuts[key] = len(out.straight)
                        out.straight.append((x - x0, p[1] + (r[1] - p[1]) * f, p[2] + (r[2] - p[2]) * f))
                        s.append(x)
                    f = (x - sv) / (sw - sv)
                    loop.append((q, _unit(_mix(normals[i][c], normals[i][d], f)), _mix(one[c], one[d], f)))
            for j in range(2, len(loop)):
                tri = (loop[0], loop[j - 1], loop[j])
                out.tris.append(tuple(c[0] for c in tri))
                out.normals.append(tuple(c[1] for c in tri))
                out.weights.append(tuple(c[2] for c in tri))
                out.source.append(i)
                out.step.append(k)

    worst = (FOLDS, 0.0, 0.0, 0.0)
    for t, k in zip(out.tris, out.step):
        if k == 0 or k == n:
            continue
        # the corners, and the triangle at each place between them that has its own curvature
        ps = [(s[v], out.straight[v][1], out.straight[v][2]) for v in t]
        look = []
        for p, q in zip(ps, ps[1:] + ps[:1]):
            look.append(p)
            for i in (1, 2, 3):
                x = at[k - 1] + (at[k] - at[k - 1]) * i / 4.0
                if (p[0] < x) != (q[0] < x):
                    f = (x - p[0]) / (q[0] - p[0])
                    look.append(tuple(a + (b - a) * f for a, b in zip(p, q)))
        for p in look:
            kept, bow = rail.kept(k, *p)
            if kept < worst[0] - 1e-9:
                worst = (kept, p[0], 1.0 / bow, (1.0 - kept) / bow)
    if worst[0] < FOLDS:
        _, place, radius, reach = worst
        raise ValueError(
            f"E-ARG: this `bend` folds the solid at {_show(min(100.0, max(0.0, 100 * place / total)))} % of the "
            f"path: the radius of the path is {_show(radius)} there, and the solid reaches {_show(reach)} from "
            f"the path toward the centre. Use a path with a larger radius, or a thinner solid")

    # a point on a plane has the same place in the step before it and in the one after it
    out.pos = [rail.map(rail.step(s[v]), s[v], p[1], p[2])[0] for v, p in enumerate(out.straight)]
    for i, t in enumerate(out.tris):
        ns = []
        for v, q in zip(t, out.normals[i]):
            _, (a, b, c) = rail.map(out.step[i], s[v], out.straight[v][1], out.straight[v][2])
            # the cofactors of the derivative
            ns.append(_unit(_add(_mul(_cross(b, c), q[0]),
                                 _add(_mul(_cross(c, a), q[1]), _mul(_cross(a, b), q[2])))))
        out.normals[i] = tuple(ns)
    return out
