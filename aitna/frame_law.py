"""The frame of a direction, and the frames along a rail (op-sem §3.7.1). Pure Python, no bpy.

One law for the section of a `sweep`, for `rail @ s`, and for a `frame(normal: …)` with no `up:`.
`axes(t)` gives the X and the Y of the frame whose Z is the unit direction `t`. A rail reads it ONE
time, at its start; `rail_frames` then carries the frame along by the smallest turns.
`rust/aitna-core/src/frame_law.rs` is the twin.
"""
from __future__ import annotations

import math

from . import fmath

PARALLEL = 1e-6  # the sine of the smallest angle between `up:` and the rail
SMOOTH_SIN = 1e-3   # `shade.SMOOTH_SIN`: a rail that turns by more at one point has a corner there
STEEP = 0.9     # from this |t.z| on, a direction is steep: 25.8° from vertical, between 22.5° and 30°


def _sub(a, b): return (a[0] - b[0], a[1] - b[1], a[2] - b[2])
def _dot(a, b): return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _len(a): return math.sqrt(_dot(a, a))


def _unit(a):
    n = _len(a)
    return (a[0] / n, a[1] / n, a[2] / n) if n > 1e-12 else (0.0, 0.0, 1.0)


def axes(t):
    """On a steep direction the frame is the shortest rotation from vertical, so it keeps the plan
    as the author drew it. On a flatter one X is level and Y points up."""
    a, b, c = t
    if abs(c) >= STEEP:
        s = -1.0 if c < 0 else 1.0
        k = 1.0 + abs(c)
        ab = a * b / k
        # `0.0 - q` and not `-q`: a zero has the sign +
        return ((1.0 - a * a / k, 0.0 - ab, 0.0 - s * a),
                (0.0 - s * ab, s * (1.0 - b * b / k), 0.0 - b))
    n = math.sqrt(a * a + b * b) or 1.0         # a normal of length 0 has no frame
    x, y = -b / n, a / n
    return (x, y, 0.0), (-c * y, c * x, a * y - b * x)


def axes_up(t, up):
    """The frame of `t` whose Y follows `up`. None when `up` points along `t`."""
    x = _cross(_unit(up), t)
    if _len(up) <= 1e-12 or _len(x) < PARALLEL:
        return None
    x = _unit(x)
    return x, _cross(t, x)


PLAIN = ((0, 1, 0), (1, 0, 0), (0, 0, 1), (1, 1, 0), (1, -1, 0), (0, 1, 1), (1, 0, 1), (0, -1, 1), (-1, 0, 1))


def across(ts):
    """A plain direction across each of `ts`: the first with 25° to spare, else the widest."""
    margin = {c: min(_len(_cross(_unit(c), t)) for t in ts) for c in PLAIN}
    return next((c for c in PLAIN if margin[c] > 0.42), max(PLAIN, key=margin.get))


def parallel_up(pts, up, head="sweep", ends=(None, None), turns=()):
    """The message for an `up:` with no answer somewhere on the rail `pts`, or None. The rail has the
    direction of `up` at a point, or passes through it between two points."""
    closed = is_loop(pts)
    tg = rail_tangents(pts, ends, turns)
    u = _unit(up)
    seg = [math.dist(a, b) for a, b in zip(pts, pts[1:])]
    total, walked, at = sum(seg) or 1.0, 0.0, None
    for i, t in enumerate(tg):
        if _len(up) <= 1e-12 or _len(_cross(u, t)) < PARALLEL:
            at = walked / total
            break
        if i + 1 < len(tg) or closed:
            n = tg[(i + 1) % len(tg)]
            # opposite sides of `u`, in one plane with it: the turn from t to n passes through ±u
            a, b = _cross(u, t), _cross(u, n)
            if _dot(a, b) < 0 and _len(_cross(_unit(a), _unit(b))) < PARALLEL:
                at = (walked + 0.5 * seg[i]) / total
                break
        walked += seg[i] if i < len(seg) else 0.0
    if at is None:
        return None
    fix = across(tg)
    where = "at its start" if at == 0 else f"at {100 * at:.0f} % of its length"
    return (f"E-ARG: the rail of this `{head}` runs along `up: ({', '.join(f'{c:g}' for c in up)})` {where}, "
            f"so `up:` gives the {'solid' if head == 'bend' else 'profile'} no direction there. Write a direction across the rail, "
            f"for example `up: ({', '.join(map(str, fix))})`")


def rotate(vec, axis, ang):
    """`vec` turned about the unit `axis` (Rodrigues)."""
    c, s = fmath.cos(ang), fmath.sin(ang)
    k, d = _cross(axis, vec), _dot(axis, vec) * (1 - c)
    return tuple(vec[i] * c + k[i] * s + axis[i] * d for i in range(3))


def turn(vecs, t0, t1):
    """`vecs` after the smallest turn that takes the direction `t0` to `t1`."""
    axis = _cross(t0, t1)
    n = _len(axis)
    if n <= 1e-9:
        return vecs
    axis, ang = _unit(axis), fmath.atan2(n, _dot(t0, t1))
    return tuple(rotate(v, axis, ang) for v in vecs)


def is_loop(pts):
    return len(pts) > 2 and math.dist(pts[0], pts[-1]) < 1e-6


def tangents(pts, closed):
    """The direction at each point by the central difference. A closed rail, given without its
    repeated point, wraps."""
    n = len(pts)

    def one(i):
        if closed:
            return _sub(pts[(i + 1) % n], pts[(i - 1) % n])
        return _sub(pts[min(i + 1, n - 1)], pts[max(i - 1, 0)])
    return [_unit(one(i)) for i in range(n)]


def curve_ends(pts, start, end):
    """The exact directions `start` and `end` of a rail at its two ends, each one only when the
    polyline `pts` cannot tell it: an OPEN rail whose step there has another direction. Else None."""
    if is_loop(pts):
        return None, None

    def one(t, a, b):
        chord = _unit(_sub(b, a))
        return tuple(t) if _len(_cross(t, chord)) > 1e-9 and _dot(t, chord) > 0 else None
    return one(start, *pts[:2]), one(end, *pts[-2:])


def corners(pts, sides):
    """The corners of a rail, `[(i, t0, t1)]`: the number of the point, and the directions of the rail
    before and after it. `sides` holds the exact directions of the rail at the start and the end of
    each step (`shade.path_sides`). A closed rail has its seam at the point 0."""
    n = len(sides)
    at = [(i, sides[i - 1][1], sides[i][0]) for i in range(0 if is_loop(pts) else 1, n)]
    return [(i, t0, t1) for i, t0, t1 in at if _dot(t0, t1) <= 0 or _len(_cross(t0, t1)) >= SMOOTH_SIN]


def _between(t0, t1):
    """The normal of the plane of a miter. Where the rail turns back on itself no such plane exists,
    and the answer is a direction across the rail."""
    s = tuple(p + q for p, q in zip(t0, t1))
    return _unit(s) if _len(s) > MITER_COS else axes(t0)[0]


MITER_COS = 1e-6   # the smallest `2·cos(θ/2)` of a miter: a rail that turns more turns back on itself


def miter(vec, corner):
    """`vec` of the section in the plane of the miter at `corner`: longer by `1 / cos(θ/2)` in the
    direction of the turn, with `θ` the angle of the turn. Each leg then has the full profile."""
    t0, t1 = corner
    d = _unit(_sub(t1, t0))
    k = 2.0 / max(_len(tuple(p + q for p, q in zip(t0, t1))), MITER_COS) - 1.0
    k *= _dot(vec, d)
    return tuple(p + k * q for p, q in zip(vec, d))


def rail_tangents(pts, ends=(None, None), turns=()):
    """The direction at each point of a rail with the exact `ends` (`curve_ends`); a closed one is
    without its repeated point. At a corner of `turns` (`corners`) it is the normal of the miter."""
    if is_loop(pts):
        tg = tangents(pts[:-1], True)
    else:
        tg = tangents(pts, False)
        tg[0], tg[-1] = ends[0] or tg[0], ends[1] or tg[-1]
    for i, *c in turns:
        tg[i] = _between(*c)
    return tg


def rail_frames(pts, ends=(None, None), up=None, turns=()):
    """The frame `(P, X, Y)` at each point of the polyline `pts`. `ends` are the exact directions of
    an OPEN rail at its two ends (`curve_ends`). On a CLOSED rail (the last point
    repeats the first) the turn that is left after one round is spread by arc length, and the last
    frame is the first one. With `up` each frame is `axes_up` of its tangent, and nothing is carried.
    At a corner of `turns` (`corners`) X and Y are those of the `miter`: they are longer than 1
    and lie in its plane."""
    closed, tg = is_loop(pts), rail_tangents(pts, ends, turns)
    turns = {i: c for i, *c in turns}
    if closed:
        pts = pts[:-1]

    def mitered(frames):
        out = [(P, miter(x, turns[i]), miter(y, turns[i])) if i in turns else (P, x, y)
               for i, (P, x, y) in enumerate(frames)]
        return out + out[:1] if closed else out
    if up is not None:
        return mitered([(p, *(axes_up(t, up) or axes(t))) for p, t in zip(pts, tg)])

    def carry(f, i, j):
        """`f` from the point `i` to the next point `j`. A leg at a corner keeps its own direction."""
        way = [tg[i], *([turns[i][1]] if i in turns else ()), *([turns[j][0]] if j in turns else ()), tg[j]]
        for a, b in zip(way, way[1:]):
            f = turn(f, a, b)
        return f
    u, v = axes(tg[0])
    out = [(pts[0], u, v)]
    for i in range(1, len(pts)):
        u, v = carry((u, v), i - 1, i)
        out.append((pts[i], u, v))
    if not closed:
        return mitered(out)
    n, u0 = len(pts), out[0][1]
    (end,) = carry((u,), n - 1, 0)
    drift = fmath.atan2(_dot(_cross(end, u0), tg[0]), _dot(end, u0))
    if abs(drift) >= 1e-9:
        seg = [math.dist(pts[(i + 1) % n], pts[i]) for i in range(n)]
        total, acc = sum(seg) or 1.0, 0.0
        for i, (P, ui, vi) in enumerate(out):
            roll = drift * (acc / total)
            out[i] = (P, rotate(ui, tg[i], roll), rotate(vi, tg[i], roll))
            acc += seg[i]
    return mitered(out)


def is_mitered(frame):
    """Does `frame` of `rail_frames` lie in the plane of a miter?"""
    _, x, y = frame
    return _dot(x, x) + _dot(y, y) - 2.0 > 1e-9


def between(a, b, f, t, square=False):
    """`(X, Y, X₁, Y₁)` at the share `f` of the step from the frame `a` to the frame `b`, along the
    direction `t`: the axes that place a point of the section, and the unit axes across the step.
    With `square` the section is normal to the step at a corner too (`corner: pivot`)."""
    def mix(k):
        return tuple(p + (q - p) * f for p, q in zip(a[k], b[k]))
    x, y = mix(1), mix(2)
    if is_mitered(a) or is_mitered(b):
        unit = posed(x, t), posed(y, t)
        return unit * 2 if square else (x, y, *unit)
    x, y = _unit(x), _unit(y)
    return x, y, x, y


def frame_at(pts, frames, s, t):
    """The `(X, Y)` that `frames` carries to the fraction `s` of the length of `pts`, where the
    rail has the direction `t`."""
    seg = [math.dist(a, b) for a, b in zip(pts, pts[1:])]
    left, i = s * sum(seg), 0
    while i < len(seg) - 1 and left > seg[i]:
        left, i = left - seg[i], i + 1
    f = min(1.0, max(0.0, left / seg[i])) if seg[i] > 1e-12 else 0.0
    x = tuple(p + (q - p) * f for p, q in zip(frames[i][1], frames[i + 1][1]))
    x = posed(x, t)
    return x, _cross(t, x)


def posed(x, t):
    """The unit part of `x` normal to the direction `t`."""
    d = _dot(x, t)
    return _unit(tuple(p - q * d for p, q in zip(x, t)))
