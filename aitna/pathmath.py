"""Pure path sampling + rigid-follower math, shared by the checker and the
bpy evaluator (single-source, like units.py: the checker must reason about
the SAME curve the realizer builds, or its lints drift from behavior).

No bpy, no numpy — plain tuples."""
from __future__ import annotations
import math
from . import fmath


def _catmull_net(P):
    """`P` with one more control point at each end, the neighbour that the first
    and the last span need. An OPEN list doubles its end points. A CLOSED list
    (its last point is its first point, and it has three or more different points)
    takes the neighbours across the seam: each span then reads its own four points
    only, so the curve does not depend on the point where the list starts."""
    closed = (len(P) > 3 and math.dist(P[0], P[-1])
              <= 1e-9 * max(math.dist(P[0], p) for p in P))
    return [P[-2] if closed else P[0]] + list(P) + [P[1] if closed else P[-1]]


def catmull_rom(P, spp: int = 10):
    """Uniform Catmull-Rom through P (`_catmull_net` gives the ends) — the canonical
    sampling for `catmull [...]` (moved verbatim from bpy/evaluator; the
    evaluator delegates here)."""
    if len(P) < 2:
        return list(P)
    ext = _catmull_net(P)
    out = []
    for i in range(1, len(ext) - 2):
        p0, p1, p2, p3 = ext[i - 1], ext[i], ext[i + 1], ext[i + 2]
        for s in range(spp):
            t = s / spp
            t2, t3 = t * t, t * t * t
            out.append(tuple(
                0.5 * ((2 * p1[k]) + (-p0[k] + p2[k]) * t
                       + (2 * p0[k] - 5 * p1[k] + 4 * p2[k] - p3[k]) * t2
                       + (-p0[k] + 3 * p1[k] - 3 * p2[k] + p3[k]) * t3)
                for k in range(3)))
    out.append(tuple(P[-1]))
    return out


def catmull_pieces(P):
    """The EXACT cubic pieces of `catmull_rom(P)` — one per span, in POWER basis
    `c0 + c1·t + c2·t² + c3·t³` over t ∈ [0, 1], plus the span's exact endpoint.

    Same ends as `catmull_rom` (`_catmull_net`), and the coefficient
    expressions are that function's own terms with its `0.5` factor folded in
    (multiplication by a power of two is exact, so the two agree bit-for-bit —
    `test_eval.py::path_pieces` pins it). Returns [] for fewer than 2 points.

    The evaluator wraps each tuple in a `geo.Cubic`; this module stays free of
    the geo layer so the checker can import it."""
    if len(P) < 2:
        return []
    ext = _catmull_net(P)
    out = []
    for i in range(1, len(ext) - 2):
        p0, p1, p2, p3 = ext[i - 1], ext[i], ext[i + 1], ext[i + 2]
        c0 = tuple(0.5 * (2 * p1[k]) for k in range(3))
        c1 = tuple(0.5 * (-p0[k] + p2[k]) for k in range(3))
        c2 = tuple(0.5 * (2 * p0[k] - 5 * p1[k] + 4 * p2[k] - p3[k]) for k in range(3))
        c3 = tuple(0.5 * (-p0[k] + 3 * p1[k] - 3 * p2[k] + p3[k]) for k in range(3))
        out.append((c0, c1, c2, c3, tuple(p2)))
    return out


def sample_polyline(pts, t):
    """(point, unit tangent) at arc-length fraction t∈[0,1] along a polyline.  The
    ONE parameterization shared by `@ t` spine sampling (evaluator), the `travel`
    joint's per-frame pose (realizer AND rigmath), and any runtime port — so a
    `travel` rides exactly the curve `@ t` samples.  Clamps t for an OPEN path; a
    closed path's wrap is the caller's (the realizer feeds t mod 1 for a cyclic
    travel).  Moved verbatim from bpy/evaluator (which delegates here)."""
    if not pts:
        return None
    if len(pts) == 1:
        return (tuple(pts[0]), (0.0, 0.0, 1.0))

    def _unit(v):
        n = math.sqrt(sum(c * c for c in v)) or 1.0
        return tuple(c / n for c in v)
    # a CLOSED path (first≈last) WRAPS the fraction (a loop — a travel circulates
    # past 1, and per-instance offsets push t>1); an open path CLAMPS at the ends.
    closed = math.dist(pts[0], pts[-1]) < 1e-9
    t = (t % 1.0) if closed else max(0.0, min(1.0, t))
    seglen = [math.dist(a, b) for a, b in zip(pts, pts[1:])]
    total = sum(seglen)
    target = t * total
    acc = 0.0
    for (a, b), d in zip(zip(pts, pts[1:]), seglen):
        if acc + d >= target:
            f = (target - acc) / d if d > 1e-12 else 0.0
            p = tuple(a[k] + (b[k] - a[k]) * f for k in range(3))
            tang = (_unit(tuple(b[k] - a[k] for k in range(3)))
                    if d > 1e-12 else (0.0, 0.0, 1.0))
            return (p, tang)
        acc += d
    return (tuple(pts[-1]), _unit(tuple(pts[-1][k] - pts[-2][k] for k in range(3))))


# The `arc` VALUE constructor's own resolution (`evaluator.py::_call_arc`, Rust
# twins `eval.rs`/`compile.rs`) — the definition of "the curve" for `arc`. The
# I-TRAVEL-SEG lint (`checker.py::check_travel_seg`) must sample the SAME curve
# the value builds, not an independent resolution — this module's own contract
# above. Single-sourced here so neither side can drift from the other again.
ARC_STEPS = 24


def arc_points(center, radius: float, a0: float, a1: float, n: int = ARC_STEPS):
    """Sample an `arc` (circle segment in the XY plane at center[2])."""
    cx, cy, cz = center
    return [(cx + radius * fmath.cos(a0 + (a1 - a0) * i / n),
             cy + radius * fmath.sin(a0 + (a1 - a0) * i / n), cz)
            for i in range(n + 1)]


def _sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _norm(v):
    return math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])


def _turn(u, v):
    nu, nv = _norm(u), _norm(v)
    if nu < 1e-12 or nv < 1e-12:
        return 0.0
    d = (u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (nu * nv)
    return fmath.acos(max(-1.0, min(1.0, d)))


def sustained_turn_fraction(samples, closed: bool, window: float,
                            angle_thresh: float, sharp_thresh: float,
                            probes: int = 400):
    """How much of the path a rigid follower of along-extent `window` cannot
    follow: the fraction of arc length where the path's tangent turns by more
    than `angle_thresh` (radians) WITHIN the follower's footprint.

    Vertex turns >= `sharp_thresh` are excluded from the window sums: a sharp
    corner is a wrap point (a conveyor end roller, a belt kink) where a rigid
    piece legitimately pivots — the belt itself kinks there. What a rigid
    piece can't do is follow DISTRIBUTED curvature (a smooth arc), and that is
    exactly the summed small-turn signal this measures.

    Returns (fraction, max_window_turn, path_length)."""
    pts = list(samples)
    if len(pts) < 3:
        return 0.0, 0.0, 0.0
    if closed and _norm(_sub(pts[0], pts[-1])) < 1e-9:
        pts = pts[:-1]
    n = len(pts)
    if n < 3:
        return 0.0, 0.0, 0.0
    seg_rng = range(n) if closed else range(n - 1)
    pos = [0.0] * n
    L = 0.0
    for i in seg_rng:
        pos[i] = L
        L += _norm(_sub(pts[(i + 1) % n], pts[i]))
    if not closed:
        pos[n - 1] = L
    if L < 1e-9:
        return 0.0, 0.0, 0.0
    vturns = []                       # (arc_pos, smooth turn) per vertex
    v_rng = range(n) if closed else range(1, n - 1)
    for i in v_rng:
        u = _sub(pts[i], pts[(i - 1) % n])
        v = _sub(pts[(i + 1) % n], pts[i])
        t = _turn(u, v)
        if t < sharp_thresh:
            vturns.append((pos[i], t))
    w = min(window, L)
    over = 0
    max_turn = 0.0
    for j in range(probes):
        c = L * j / probes
        s = 0.0
        for p, t in vturns:
            d = abs(p - c)
            if closed:
                d = min(d, L - d)
            if d <= w / 2:
                s += t
        max_turn = max(max_turn, s)
        if s > angle_thresh:
            over += 1
    return over / probes, max_turn, L


def polygon_corners(n: int, r: float):
    """The corners `(x, y)` of a regular polygon with `n` sides, the centre at the origin
    and the distance `r` from the centre to each corner. ONE law for each use of `ngon` and
    `prism` (DECISIONS, "A regular polygon stands on a flat edge").

    An edge is parallel to X on the -Y side. The first corner is the left end of that edge,
    as the first corner of a `quad`, and the order is counter-clockwise. The angle of a corner is
    measured from -Y, so the two halves are mirrors of each other to the last bit, and each
    edge that is parallel to X has ONE y."""
    out = []
    for k in range(n):
        m = 2 * k - 1                       # the angle from -Y, in half sides
        if m > n:
            m -= 2 * n
        if m == n:                          # the top corner of an odd polygon
            out.append((0.0, r))
            continue
        a = math.pi * m / n
        out.append((r * fmath.sin(a), -(r * fmath.cos(a))))
    return out
