"""The section correspondence of `loft(a, b)` — pure Python, no Blender import.

A loft is the ruled surface S(u, v) = (1 − v)·C_a(u) + v·C_b(u). It depends on
which point of section `b` goes with which point of section `a`. This module is
the ONE place that decides that, and both readers use it: the realizer
(`realize._bm_loft`) builds one quad between two consecutive pairs, and the chart
(`chart._loft_ribbon`) interpolates inside the same two pairs. So a mark on a
loft cannot leave the mesh. `rust/aitna-core/src/loft.rs` is the twin, and the
two must agree bit for bit (op-sem §3.4, "Which points of two loft sections
correspond").

A section is `(pieces, mat)`: exact curve pieces and the transform above them,
the pair `Evaluator._geo_path_pieces` returns.
"""
import math

from . import geo as G
from . import curve as _curve
from . import shade as _shade

# Two joints whose arc-length fractions differ by less than this are ONE joint.
# A classification of rounded fractions, so it cannot be tolerance-free.
JOINT_EPS = 1e-9
CLOSED_EPS = 1e-6         # `chart._closed_loop`'s own threshold

TOPOLOGY_MSG = ("E-CAP: loft profiles must agree topologically: both open Paths or "
                "both closed loops — can't loft a closed loop to an open curve (§9.4)")
POINTS_MSG = ("E-CAP: both `loft` profiles collapse to a point, so there is no "
              "surface between them")


def no_outline_msg(which):
    return (f"E-CAP: the {which} `loft` profile has no outline to loft — a profile is "
            "a Path (`polyline`, `arc`, `circle`, …) or a flat region (`disc`, `quad`, …)")


def short_ring_msg(which):
    return (f"E-CAP: the {which} `loft` profile is a closed loop with fewer than 3 "
            "distinct points, so it bounds no wall")


def path_section(geo):
    """`(pts, (pieces, mat))` of a Path or a `segment` under any transforms — the
    canonical samples and the exact curve — or None for any other value."""
    mat = G.Mat4()
    while isinstance(geo, G.Xf):
        mat = mat @ geo.mat
        geo = geo.child
    if isinstance(geo, tuple) and len(geo) == 3 and geo[0] == "segment":
        pts, pieces = [geo[1], geo[2]], [G.Line(geo[1], geo[2])]
    elif isinstance(geo, G.Path) and geo.pts:
        pts, pieces = geo.pts, geo.pieces or lines(geo.pts)
    else:
        return None
    return [mat.xform_point(p) for p in pts], (pieces, mat)


def lines(pts):
    """A sampled polyline as pieces: one `Line` for each span."""
    return [G.Line(tuple(a), tuple(b)) for a, b in zip(pts, pts[1:])]


def kind(pts):
    """`"open"`, `"closed"` or `"point"` for one sampled section."""
    if all(math.dist(pts[0], p) < CLOSED_EPS for p in pts):
        return "point"
    return ("closed" if len(pts) >= 3 and math.dist(pts[0], pts[-1]) < CLOSED_EPS
            else "open")


def topology(a, b):
    """`"open"` or `"closed"` for two sampled sections. A section that collapses to
    a point fits either one. Raises ValueError when the sections do not agree."""
    ka, kb = kind(a), kind(b)
    if ka == "point":
        if kb == "point":
            raise ValueError(POINTS_MSG)
        return kb
    if kb not in (ka, "point"):
        raise ValueError(TOPOLOGY_MSG)
    return ka


# --------------------------------------------------------------------------- #
#  Open sections                                                              #
# --------------------------------------------------------------------------- #

class _Measure:
    """The arc-length read of one section: the joint fractions, and the piece
    parameter at a fraction. When the exact read is refused (a curved piece under
    a non-uniform scale, §3.7.1) it measures the canonical samples instead."""

    def __init__(self, got):
        self.pieces, self.mat = got
        self.exact = _curve.exact_read(got)
        if self.exact is not None:
            self.lens = _curve.piece_lengths(*self.exact)
        else:
            self.runs = []
            for pc in self.pieces:
                s = [self.mat.xform_point(p) for p in
                     _curve.sample_piece(pc, _curve.canonical_steps(pc))]
                self.runs.append([math.dist(p, q) for p, q in zip(s, s[1:])])
            self.lens = [sum(r) for r in self.runs]
        self.total = sum(self.lens)
        n = len(self.lens)
        self.start, acc = [], 0.0
        for d in self.lens:
            self.start.append(acc)
            acc += d
        # the fraction where piece j ENDS; the last one is 1 by definition
        self.end = [((self.start[j] + self.lens[j]) / self.total if self.total > 0.0
                     else (j + 1) / n) for j in range(n - 1)] + [1.0]

    def param(self, j, frac):
        """The own parameter of piece `j` at arc-length fraction `frac`."""
        d = self.lens[j]
        if d <= 0.0:
            return 0.0
        s = max(0.0, min(d, frac * self.total - self.start[j]))
        if self.exact is not None:
            k = self.exact[2]
            if k is None or k == 0.0:
                return _curve.piece_invert(self.pieces[j], s, d)
            return _curve.piece_invert(self.pieces[j], s / k, d / k)
        run, acc = self.runs[j], 0.0
        for i, e in enumerate(run):
            if acc + e >= s:
                return (i + ((s - acc) / e if e > 0.0 else 0.0)) / len(run)
            acc += e
        return 1.0


def _spans(a, b):
    """The matched spans `(ja, ta0, ta1, jb, tb0, tb1)`: on each one, piece `ja` of
    `a` and piece `jb` of `b` run together, each by its own parameter."""
    na, nb = len(a[0]), len(b[0])
    if na == nb:
        return [(j, 0.0, 1.0, j, 0.0, 1.0) for j in range(na)]
    ma, mb = _Measure(a), _Measure(b)
    out, ja, jb, ta, tb = [], 0, 0, 0.0, 0.0
    while ja < na and jb < nb:
        ea, eb = ma.end[ja], mb.end[jb]
        if abs(ea - eb) <= JOINT_EPS:
            out.append((ja, ta, 1.0, jb, tb, 1.0))
            ja, jb, ta, tb = ja + 1, jb + 1, 0.0, 0.0
        elif ea < eb:
            t = max(tb, mb.param(jb, ea))
            out.append((ja, ta, 1.0, jb, tb, t))
            ja, ta, tb = ja + 1, 0.0, t
        else:
            t = max(ta, ma.param(ja, eb))
            out.append((ja, ta, t, jb, tb, 1.0))
            jb, tb, ta = jb + 1, 0.0, t
    return out


def _sub_steps(n, t0, t1):
    return max(1, math.ceil(n * (t1 - t0) - 1e-9))


def _sample(got, j, t0, t1, n):
    pc, mat = got[0][j], got[1]
    if t0 == 0.0 and t1 == 1.0:
        pts = _curve.sample_piece(pc, n)
    else:
        pts = [_curve.piece_point(pc, t1 if i == n else t0 + (t1 - t0) * (i / n))
               for i in range(n + 1)]
    return [mat.xform_point(p) for p in pts]


def _runs(a, b, steps):
    """Each matched span of two OPEN sections as `(run of a, run of b, sample count)`.
    A span takes the larger count of its two pieces, so neither curve loses a sample."""
    for ja, ta0, ta1, jb, tb0, tb1 in _spans(a, b):
        yield ((ja, ta0, ta1), (jb, tb0, tb1),
               max(_sub_steps(steps(a[0][ja]), ta0, ta1),
                   _sub_steps(steps(b[0][jb]), tb0, tb1)))


def sheet_pairs(a, b, steps=_curve.canonical_steps):
    """The paired samples `[(p_a, p_b), …]` of two OPEN sections, in section order.
    `steps` gives the sample count of one whole piece."""
    out = []
    for ra, rb, n in _runs(a, b, steps):
        row = list(zip(_sample(a, *ra, n), _sample(b, *rb, n)))
        out.extend(row if not out else row[1:])
    return out


def _tangents(got, j, t0, t1, n):
    """The section tangents at the two ends of each step of `_sample`. A zero
    derivative takes the chord."""
    o, pts = got[1].xform_point((0.0, 0.0, 0.0)), _sample(got, j, t0, t1, n)
    out = []
    for i in range(n):
        c = _shade.unit(_shade.sub(pts[i + 1], pts[i]))
        ends = []
        for k in (i, i + 1):
            t = t1 if k == n else t0 + (t1 - t0) * (k / n)
            d = got[1].xform_point(_curve.piece_deriv(got[0][j], t))
            d = _shade.unit(_shade.sub(d, o))
            ends.append(d if _shade.dot(d, c) > 0.0 else c)
        out.append(tuple(ends))
    return out


def sheet_sides(a, b, steps=_curve.canonical_steps):
    """For each step of `sheet_pairs`, the tangents of `a` and of `b` at its two ends:
    `((a0, a1), (b0, b1))`. The shading normal reads them."""
    out = []
    for ra, rb, n in _runs(a, b, steps):
        out.extend(zip(_tangents(a, *ra, n), _tangents(b, *rb, n)))
    return out


# --------------------------------------------------------------------------- #
#  Closed sections                                                            #
# --------------------------------------------------------------------------- #

def ring_pairs(a, b):
    """The paired samples of two CLOSED sections, or None when sample `i` of `a`
    does not go with sample `i` of `b`.

    The realizer aligns two rings before it joins them: it takes the start point
    and the direction of `b` that give the smallest sum of squared distances. The
    chart has no realized mesh, so it accepts only the case where that alignment
    changes nothing."""
    if len(a) != len(b):
        return None
    ra, rb = a[:-1], b[:-1]           # drop the repeated closing point
    n = len(ra)

    def cost(off, rev):
        acc = 0.0
        for k in range(n):
            p, q = ra[k], rb[((n - k if rev else k) + off) % n]
            acc += ((p[0] - q[0]) * (p[0] - q[0]) + (p[1] - q[1]) * (p[1] - q[1])
                    + (p[2] - q[2]) * (p[2] - q[2]))
        return acc
    lim = cost(0, False) * (1.0 - 1e-9)
    if any(cost(off, rev) < lim for rev in (False, True) for off in range(n)):
        return None
    return list(zip(a, b))


# --------------------------------------------------------------------------- #
#  The chart's walk                                                           #
# --------------------------------------------------------------------------- #

class Walk:
    """`u` → the pair of section points, on the pairs above. `u` is the arc-length
    fraction of the FIRST section (of the second one when the first is a point).
    Same walk as `pathmath.sample_polyline`: a closed section wraps `u`, an open
    one clamps it."""

    def __init__(self, pairs):
        self.pairs = pairs
        side = 0
        for side in (0, 1):
            pts = [p[side] for p in pairs]
            self.lens = [math.dist(p, q) for p, q in zip(pts, pts[1:])]
            self.total = sum(self.lens)
            if self.total > 0.0:
                break
        self.closed = math.dist(pts[0], pts[-1]) < 1e-9

    def at(self, u):
        u = (u % 1.0) if self.closed else max(0.0, min(1.0, u))
        target, acc = u * self.total, 0.0
        for i, d in enumerate(self.lens):
            if acc + d >= target:
                f = (target - acc) / d if d > 1e-12 else 0.0
                (a0, b0), (a1, b1) = self.pairs[i], self.pairs[i + 1]
                return (tuple(a0[k] + (a1[k] - a0[k]) * f for k in range(3)),
                        tuple(b0[k] + (b1[k] - b0[k]) * f for k in range(3)))
            acc += d
        a, b = self.pairs[-1]
        return tuple(a), tuple(b)
