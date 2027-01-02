"""The path of a `Bend` node, for the evaluator and for the realizer (`realize.rs::bend_rail`).
Pure Python, no bpy."""
from __future__ import annotations

import math

from .. import bend as _bend
from .. import fmath
from . import curve as _curve
from . import geo as G
from . import shade as _shade
from .shade import dot, muls, sub


def curvature(pc, t):
    """The curvature vector of a piece: `κ` times the direction to the centre of the turn
    (`bend.rs::curvature`)."""
    if isinstance(pc, G.Line):
        return (0.0, 0.0, 0.0)
    if isinstance(pc, G.Arc):
        p2 = muls(sub(pc.center, _curve.piece_point(pc, t)), (pc.a1 - pc.a0) * (pc.a1 - pc.a0))
    elif isinstance(pc, G.QuadBez):
        p2 = tuple(2.0 * (pc.p2[k] - 2.0 * pc.p1[k] + pc.p0[k]) for k in range(3))
    else:
        p2 = tuple(2.0 * pc.c2[k] + 6.0 * pc.c3[k] * t for k in range(3))
    p1 = _curve.piece_deriv(pc, t)
    v2 = dot(p1, p1)
    if v2 <= 0.0:
        return (0.0, 0.0, 0.0)
    return muls(sub(p2, muls(p1, dot(p1, p2) / v2)), 1.0 / v2)


def rail(node, scaled=lambda n: n):
    """`scaled` gives a count at the quality of a render."""
    path = node.path
    steps = [n if isinstance(p, G.Line) else scaled(n)
             for p, n in ((p, _curve.canonical_steps(p)) for p in path)]
    ring = scaled(48)
    most = _bend.STEP_COS if ring == 48 else fmath.cos(2 * math.pi / ring)
    steps = _bend.fine(lambda i, t: _curve.piece_deriv(path[i], t), steps, most)
    pts = _curve.sample_pieces(path, steps=steps)
    s = [0.0]
    for pc, n in zip(path, steps):
        at = s[-1]
        s += [at + _curve.piece_partial_length(pc, k / n) for k in range(1, n + 1)]
    bow = [[curvature(pc, (k + q / 4.0) / n) for q in range(5)] for pc, n in zip(path, steps) for k in range(n)]
    return _bend.Rail(pts, s, _shade.path_sides(path, pts, steps), bow, node.up)
