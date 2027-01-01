"""A rail with an arc at each corner: `sweep(…, corner: fillet(r))` (op-sem §3.6).
`rust/aitna-core/src/curve.rs::rounded` is the twin."""
from __future__ import annotations

import math

from .. import fmath
from .. import frame_law as _frame_law
from . import curve as _curve
from . import geo as G
from . import shade as _shade


def _place(p):
    return ", ".join(f"{0.0 + round(c, 4):g}" for c in p)


def rounded(pieces, r):
    """The path `pieces` with an arc of the radius `r` at each corner (`sweep(…, corner: fillet(r))`).
    The arc touches the two legs at `r·tan(θ/2)` from the corner, where `θ` is the turn there. A closed
    path with a corner at its seam starts at the end of that arc. A ValueError names a corner where
    the arc does not fit."""
    if not (math.isfinite(r) and r > 0.0):
        raise ValueError(f"the radius of `corner: fillet(r)` must be more than 0, not {r:g}")
    n, at, starts = len(pieces), 0, {}
    for i, pc in enumerate(pieces):
        starts[at] = i
        at += _curve.canonical_steps(pc)
    pts = _curve.sample_pieces(pieces)
    legs = [[_curve.piece_start(pc), _curve.piece_end(pc)] for pc in pieces]
    arcs = {}
    for k, t0, t1 in _frame_law.corners(pts, _shade.path_sides(pieces, pts)):
        at, i = pts[k], starts.get(k)
        if i is None or not (isinstance(pieces[i - 1], G.Line) and isinstance(pieces[i], G.Line)):
            raise ValueError(f"`corner: fillet(r)` rounds a corner between two straight legs, and the corner at "
                             f"({_place(at)}) has a curve beside it. Draw the arc in the path itself")
        turn = fmath.atan2(_shade.length(_shade.cross(t0, t1)), _shade.dot(t0, t1))
        trim = r * fmath.sin(turn / 2) / max(fmath.cos(turn / 2), 1e-12)
        arcs[i] = at, t0, t1, turn, trim
    for i, pc in enumerate(pieces):
        cut = [arcs[j % n] for j in (i, i + 1) if j % n in arcs]
        long = _curve.piece_length(pc) if cut else 0.0
        if sum(c[4] for c in cut) > long * (1 + 1e-9):
            need = _place([sum(c[4] for c in cut)])
            raise ValueError(f"`corner: fillet({r:g})` does not fit at the corner ({_place(cut[0][0])}) of the "
                             f"rail: the arcs need {need} of the leg beside it, which is {_place([long])} long. "
                             f"Make the radius smaller, or the leg longer")
    round_at = {}
    for i, (at, t0, t1, turn, trim) in arcs.items():
        a = tuple(p - trim * q for p, q in zip(at, t0))
        b = tuple(p + trim * q for p, q in zip(at, t1))
        legs[i - 1][1], legs[i][0] = a, b
        side = _shade.unit(tuple(q - p * _shade.dot(t0, t1) for p, q in zip(t0, t1)))
        centre = tuple(p + r * q for p, q in zip(a, side))
        round_at[i] = G.Arc(centre, r, 0.0, turn, tuple(-c for c in side), t0)
    out = []
    for i, (pc, (a, b)) in enumerate(zip(pieces, legs)):
        if i and i in round_at:
            out.append(round_at[i])
        if not isinstance(pc, G.Line):
            out.append(pc)
        elif math.dist(a, b) > 1e-9 * _curve.piece_length(pc):
            out.append(G.Line(a, b))
    return out + ([round_at[0]] if 0 in round_at else [])
