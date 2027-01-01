"""The section correspondence of `loft` — pure Python, no Blender import.

The first part is `loft(a, b)`. The last part, "Three or more sections", is
`loft([a, b, c, …])`: the matched exact curves, the surface and its mesh.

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
from dataclasses import replace

from .. import fmath
from .. import pathmath as _pathmath
from . import geo as G
from . import curve as _curve
from . import shade as _shade
from ..vocab import ordinal

# Two joints whose arc-length fractions differ by less than this are ONE joint.
# A classification of rounded fractions, so it cannot be tolerance-free.
JOINT_EPS = 1e-9
CLOSED_EPS = 1e-6         # `chart._closed_loop`'s own threshold
ROUND_SEGMENTS = 4        # `segments` of a `round` node; a region does not read it
_FLAT_KINDS = ("disc", "quad", "ngon", "polygon", "annulus", "sector")

TOPOLOGY_MSG = ("E-CAP: loft profiles must agree topologically: all open Paths or "
                "all closed loops — can't loft a closed loop to an open curve (§9.4)")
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
    parameter at a fraction."""

    def __init__(self, got):
        self.pieces = got[0]          # `split` cuts these, with the parameters of `read`
        self.read, _, self.k = _curve.exact_read(got) or ([], None, 1.0)
        self.lens = _curve.piece_lengths(self.read, self.k)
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
        return _curve.piece_invert(self.read[j], s / self.k, d / self.k)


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


# --------------------------------------------------------------------------- #
#  The sides of a wall                                                        #
# --------------------------------------------------------------------------- #
_SAME_WAY = 1.0 - 1e-9         # the cosine between two pieces that run on with no corner


def _sides(row, steps):
    """The breaks between the sides of the closed outline `row`, as indices of its samples. A side
    is a straight part, or a run of curved pieces that go on with no corner."""
    at, ends, long = 0, [], []
    for pc, n in zip(row, steps):
        at += n
        if _curve.piece_length(pc) > JOINT_EPS:
            long.append(pc)
            ends.append(at)
    out = []
    for i, pc in enumerate(long):
        last = i == len(long) - 1
        nxt = long[0 if last else i + 1]
        a = _shade.unit(_curve.piece_deriv(pc, 1.0))
        b = _shade.unit(_curve.piece_deriv(nxt, 0.0))
        on = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] > _SAME_WAY
        if not (on and isinstance(pc, G.Line) == isinstance(nxt, G.Line)):
            out.append(0 if last else ends[i])
    return sorted(out)


def side_toward(row, steps, way):
    """The side of the closed outline `row` that the ray from its middle along `way` meets, as
    `(u0, u1, k0, k1)`: a range of the arc length and the samples at its two ends. A sentence says
    why there is none. The middle is the
    centroid of the area, and the ray lies in the plane of the outline. `u1` can be over 1, past the
    start of the outline."""
    pts = _curve.sample_pieces(row, steps)
    n = len(pts) - 1
    o = pts[0]
    sub = lambda p, q: (p[0] - q[0], p[1] - q[1], p[2] - q[2])                     # noqa: E731
    dot = lambda p, q: p[0] * q[0] + p[1] * q[1] + p[2] * q[2]                     # noqa: E731
    cross = lambda p, q: (p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2],    # noqa: E731
                          p[0] * q[1] - p[1] * q[0])
    nx = ny = nz = 0.0
    for k in range(n):
        c = cross(sub(pts[k], o), sub(pts[k + 1], o))
        nx, ny, nz = nx + c[0], ny + c[1], nz + c[2]
    N = _shade.unit((nx, ny, nz))
    area, mid = 0.0, (0.0, 0.0, 0.0)
    for k in range(n):
        p, q = sub(pts[k], o), sub(pts[k + 1], o)
        w = dot(cross(p, q), N)
        area += w
        mid = (mid[0] + w * (p[0] + q[0]), mid[1] + w * (p[1] + q[1]), mid[2] + w * (p[2] + q[2]))
    mid = (o[0] + mid[0] / (3.0 * area), o[1] + mid[1] / (3.0 * area), o[2] + mid[2] / (3.0 * area))
    way = _shade.unit(way)
    up = dot(way, N)
    way = (way[0] - up * N[0], way[1] - up * N[1], way[2] - up * N[2])
    if dot(way, way) < 1e-12:
        return ("`direction:` runs along this body, and its sides stand round it. Give a direction "
                "that points out to one side; `cap(at: end) on` the body is its end")
    way = _shade.unit(way)
    left = cross(N, way)
    lens = [math.dist(pts[k], pts[k + 1]) for k in range(n)]
    total = sum(lens)
    best, hit, acc = None, 0.0, 0.0
    for k in range(n):
        p, q = sub(pts[k], mid), sub(pts[k + 1], mid)
        a, b = dot(p, left), dot(q, left)
        if a <= 0.0 < b:                               # the outline runs round N, so this is a way out
            f = a / (a - b)
            far = dot(p, way) + (dot(q, way) - dot(p, way)) * f
            if far > 0.0 and (best is None or far < best):
                best, hit = far, (acc + lens[k] * f) / total
        acc += lens[k]
    if best is None:
        return ("the middle of this section lies outside its outline, and no side lies along "
                "`direction:`. Use a place on all of the sides, `tubular on s @ (u, v)`")
    breaks = _sides(row, steps)
    if not breaks:
        return ("this body has no corner round it, so it has ONE side all round. Leave out "
                "`direction:`")
    at, acc = [0.0], 0.0
    for d in lens:
        acc += d
        at.append(acc / total)
    us = [at[k] for k in breaks]
    if any(abs(hit - u) < 1e-6 or abs(hit - u) > 1.0 - 1e-6 for u in us):
        return "`direction:` points at the corner between two sides. Turn it to one of them"
    j = sum(1 for u in us if u < hit)
    k0, u0 = (breaks[j - 1], us[j - 1]) if j else (breaks[-1] - n, us[-1] - 1.0)
    k1, u1 = (breaks[j], us[j]) if j < len(us) else (breaks[0] + n, us[0] + 1.0)
    return u0, u1, k0, k1


# --------------------------------------------------------------------------- #
#  The outline of one section                                                 #
# --------------------------------------------------------------------------- #

def rim_pieces(p):
    """The EXACT rim of a planar Prim — the pieces
    `Evaluator._prim_rim` samples, in the prim's LOCAL frame. `None` where `Evaluator._prim_rim` is `None`.

    Same rim convention: a disc starts at angle 0, an ngon at the left end of its
    bottom edge, a sector at `a0`, and it closes through the centre."""
    k, q = p.kind, p.params
    if k == "disc":
        return [G.Arc((0.0, 0.0, 0.0), q["r"], 0.0, 2 * math.pi)]
    if k == "quad":
        w, h = q["w"] / 2.0, q["h"] / 2.0
        return lines([(-w, -h, 0.0), (w, -h, 0.0), (w, h, 0.0),
                             (-w, h, 0.0), (-w, -h, 0.0)])
    if k == "ngon":
        # a regular polygon is EXACTLY its own edges — the vertices sit on the
        # circumcircle, so the rim is a line piece per side, not an arc.
        r, seg = q["r"], max(3, int(q["sides"]))
        ring = [(x, y, 0.0) for x, y in _pathmath.polygon_corners(seg, r)]
        return lines(ring + ring[:1])
    if k == "sector":
        r, a0, a1 = q["r"], q["a0"], q["a1"]
        o = (0.0, 0.0, 0.0)
        rim = lambda a: (r * fmath.cos(a), r * fmath.sin(a), 0.0)   # noqa: E731
        return [G.Arc(o, r, a0, a1), G.Line(rim(a1), o), G.Line(o, rim(a0))]
    return None


HOLE = "is a region with a hole, so it has two outlines and not one"
NO_OUTLINE = ("has no exact outline — a loft through three or more sections takes a Path, "
              "or a `disc`, `quad`, `ngon`, `polygon` or `sector`, moved, turned, scaled or "
              "with rounded corners. A boolean of regions is not supported")

# why `∂` of a flat region is refused
NO_RIM = ("E-CAP: `∂` of this region has no exact outline. It takes a `disc`, `quad`, `ngon`, "
          "`polygon`, `sector` or `fill` of a closed Path, moved, turned, scaled or with rounded corners")
TWO_RIMS = "E-CAP: `∂` of a region with a hole has two outlines and not one"

# why `round(r)` of a flat region is refused: it has no exact outline
OVERLAP = ("E-CAP: `round` does not fit this region: two corners need more than the whole "
           "length of the edge between them. Use a smaller radius (§3.4)")
MIXED = ("E-CAP: `round` of this region has no exact outline: an arc or a curve meets "
         "another edge at a corner. Only a corner between two straight edges has an exact "
         "fillet (§3.4)")
BOOLEAN = ("E-CAP: `round` of this boolean of regions has no exact outline. Only a region "
           "less holes that touch no other contour has one. Round each region before the "
           "boolean (§3.4)")
NO_ROUND = ("E-CAP: `round` of this region has no exact outline. It takes a `quad`, `ngon`, "
            "`polygon` or `fill` of a closed Path, moved, turned or scaled (§3.4)")


def _corners(pieces, r, whole=False):
    """The closed outline `pieces` with an arc of radius `r` at every corner between two
    lines, tangent to both. The outline starts at the middle of its first arc, where the
    corner was. `r = 0` gives arcs of no length, so a sharp section can pair corner to
    corner with a rounded one. Raises ValueError when a corner has no exact arc."""
    pieces = [pc for pc in pieces if not (isinstance(pc, G.Line) and pc.a == pc.b)]
    n = len(pieces)
    cuts, back, ahead = [], [0.0] * n, [0.0] * n      # what each piece loses at its ends
    for j, pc in enumerate(pieces):
        prev = pieces[j - 1]
        a = _shade.unit(_curve.piece_deriv(prev, 1.0))
        b = _shade.unit(_curve.piece_deriv(pc, 0.0))
        cos = _shade.dot(a, b)
        sin = _shade.length(_shade.cross(a, b))
        if sin <= 1e-9 and cos > 0.0:                  # no corner here
            cuts.append(None)
            continue
        if not (isinstance(prev, G.Line) and isinstance(pc, G.Line)) or 1.0 + cos <= 1e-9:
            raise ValueError(MIXED)
        t = r * (sin / (1.0 + cos))  # r · tan(turn / 2)
        ahead[j - 1], back[j] = t, t
        q = _shade.sub(pc.a, _shade.muls(a, t))
        m = _shade.unit(_shade.sub(b, _shade.muls(a, cos)))
        cuts.append(G.Arc(_shade.add(q, _shade.muls(m, r)), r, 0.0,
                          fmath.atan2(sin, cos), _shade.muls(m, -1.0), a))
    out = []
    for j, pc in enumerate(pieces):
        if cuts[j] is not None:
            out.append(cuts[j])
        if back[j] == 0.0 and ahead[j] == 0.0:
            out.append(pc)
            continue
        size = math.dist(pc.a, pc.b)
        if back[j] + ahead[j] > size * (1.0 + 1e-9):
            raise ValueError(OVERLAP)
        e = _shade.unit(_shade.sub(pc.b, pc.a))
        out.append(G.Line(_shade.add(pc.a, _shade.muls(e, back[j])),
                          _shade.sub(pc.b, _shade.muls(e, ahead[j]))))
    if whole or cuts[0] is None:
        return out
    return [_curve.sub_piece(out[0], 0.5, 1.0)] + out[1:] + [_curve.sub_piece(out[0], 0.0, 0.5)]


def section(geo):
    """`(pieces, mat)`: the exact outline of one `loft` section under any transforms, or
    a sentence that says why it has none."""
    mat = G.Mat4()
    while isinstance(geo, G.Xf):
        mat = mat @ geo.mat
        geo = geo.child
    if isinstance(geo, G.Fill):
        got = section(geo.child)
        return got if isinstance(got, str) else (got[0], mat @ got[1])
    if isinstance(geo, G.Bevel):
        return (_corners(_sharp(geo), geo.width), mat) if is_rounded(geo) else NO_OUTLINE
    pieces = None
    if isinstance(geo, G.Path) and geo.pts:
        pieces = geo.pieces or lines(geo.pts)
    elif isinstance(geo, G.Prim) and geo.kind == "polygon":
        pts = [tuple(p) for p in geo.params["pts"]]
        pieces = lines(pts + [pts[0]] if pts[0] != pts[-1] else pts)
    elif isinstance(geo, G.Prim) and geo.kind == "annulus":
        return HOLE
    elif isinstance(geo, G.Prim):
        pieces = rim_pieces(geo)
    return (pieces, mat) if pieces else NO_OUTLINE


def is_region(geo):
    """Is `geo` a flat filled region? A solid is not one, and neither is a `Path`."""
    while isinstance(geo, (G.Xf, G.Bevel)):
        geo = geo.child
    if isinstance(geo, G.Prim):
        return geo.kind in _FLAT_KINDS
    if isinstance(geo, G.Op):
        return is_region(geo.a) and (geo.op == "diff" or is_region(geo.b))
    if isinstance(geo, (G.Group, G.Weld)):
        # ∅ adds nothing to a union, so it does not change the sort of the rest
        return any(is_region(g) for g in geo.items) \
            and all(is_region(g) or is_empty(g) for g in geo.items)
    if isinstance(geo, G.Hull):
        from . import hull
        pts = hull.flat_points(geo)
        return pts is not None and hull.span(pts)[0] == 2
    return isinstance(geo, G.Fill) or isinstance(geo, G.Offset) and is_region(geo.child)


def is_empty(geo):
    """Is `geo` ∅, the shape with no point: a bundle or a `weld` of no copy, also moved or
    inside another bundle?"""
    if isinstance(geo, G.Weld) or isinstance(geo, G.Group) and geo.rig is None:
        return all(is_empty(g) for g in geo.items)
    return isinstance(geo, G.Xf) and is_empty(geo.child)


def is_rounded(geo):
    """Is `geo` the node of `round(r)` on a flat region? The `round` of a solid has the same
    node, and `bevel` has one cut."""
    return isinstance(geo, G.Bevel) and geo.segments > 1 and geo.sel is None \
        and is_region(geo.child)


def _sharp(geo):
    """The outline that the `round` node `geo` rounds, in the frame of that node."""
    got = section(geo.child)
    if isinstance(got, str):
        raise ValueError(NO_ROUND)
    return [pc for pc in _curve.transform_pieces(*got) if _curve.piece_length(pc) > JOINT_EPS]


def round_region(geo, r):
    """`round(r)` of the flat region `geo`. A region with no corner is its own result.
    Raises ValueError when the result has no exact outline."""
    base = geo
    while isinstance(base, G.Xf):
        base = base.child
    if isinstance(base, G.Prim) and base.kind in ("disc", "annulus"):
        return geo
    if isinstance(base, (G.Op, G.Weld)):
        out, outer, holes = _round_parts(geo, r, lambda g: g)
        if len(outer) != 1 or not _apart(outer[0], holes):
            raise ValueError(BOOLEAN)
        return out
    if isinstance(geo, G.Group):
        return replace(geo, items=[round_region(g, r) for g in geo.items])
    out = G.Bevel(r, geo, segments=ROUND_SEGMENTS)
    if len(_corners(_sharp(out), r)) == len(_sharp(out)):
        return geo
    return out


def _round_parts(geo, r, wrap):
    """`round(r)` of a region less its holes, contour by contour: `(region, outer contours,
    hole contours)`. A contour is `(its ring before, its ring after)`. `wrap` puts the
    transforms above `geo` on each part, so that `round` comes after them."""
    if isinstance(geo, G.Xf):
        return _round_parts(geo.child, r, lambda g: wrap(replace(geo, child=g)))
    if isinstance(geo, G.Op) and geo.op == "diff":
        a, outer, holes = _round_parts(geo.a, r, wrap)
        b, more, inner = _round_parts(geo.b, r, wrap)
        if inner:
            raise ValueError(BOOLEAN)
        return replace(geo, a=a, b=b), outer, holes + more
    if isinstance(geo, G.Group) or isinstance(geo, G.Weld) and geo.fillet == 0:
        got = [_round_parts(g, r, wrap) for g in geo.items]
        if any(g[2] for g in got):
            raise ValueError(BOOLEAN)
        return replace(geo, items=[g[0] for g in got]), [c for g in got for c in g[1]], []
    if isinstance(geo, (G.Op, G.Weld)):
        raise ValueError(BOOLEAN)
    out = round_region(wrap(geo), r)
    return out, [(_ring(wrap(geo)), _ring(out))], []


def outlines(geo):
    """`(outer, holes)`: the exact outline of a flat region, and the outline of each of its holes,
    each a list of pieces. A sentence says why there is none."""
    try:
        outer, holes = _contours(geo, lambda g: g)
    except ValueError as exc:
        return str(exc)
    if len(outer) != 1:
        return "is not one outline with holes in it"
    if holes:
        # `_apart` reads a ring before and after a `round`, and here the two are one
        twice = []
        for c in outer + holes:
            r = _pieces_ring(c)
            if r is None:
                return "has a hole beside a curve that is no arc"
            twice.append((r, r))
        if not _apart(twice[0], twice[1:]):
            return "has a hole that touches its outline or another hole"
    return outer[0], holes


def _contours(geo, wrap):
    """The outer outlines and the holes of a region, as `_round_parts` walks it."""
    if isinstance(geo, G.Xf):
        return _contours(geo.child, lambda g: wrap(replace(geo, child=g)))
    if isinstance(geo, G.Op) and geo.op == "diff":
        outer, holes = _contours(geo.a, wrap)
        more, inner = _contours(geo.b, wrap)
        if inner:
            raise ValueError("is not one outline with holes in it")
        return outer, holes + more
    union = isinstance(geo, G.Op) and geo.op == "union"
    if union or isinstance(geo, G.Group) or isinstance(geo, G.Weld) and geo.fillet == 0:
        got = [_contours(g, wrap) for g in ((geo.a, geo.b) if union else geo.items)]
        if len(got) != 1 and any(g[1] for g in got):
            raise ValueError("is not one outline with holes in it")
        return [c for g in got for c in g[0]], [c for g in got for c in g[1]]
    if isinstance(geo, G.Prim) and geo.kind == "annulus":
        ro = geo.params.get("outer", 0.5)
        outer, _ = _contours(G.Prim("disc", {"r": ro}), wrap)
        inner, _ = _contours(G.Prim("disc", {"r": geo.params.get("inner", ro * 0.5)}), wrap)
        return outer, inner
    got = rounded(wrap(geo)) or section(wrap(geo))
    if isinstance(got, str):
        raise ValueError("has no exact outline")
    return [[pc for pc in _curve.transform_pieces(*got) if _curve.piece_length(pc) > JOINT_EPS]], []


def _ring(geo):
    """`(points, how far the outline can be from them)` of a region of lines and arcs."""
    got = section(geo)
    out = None if isinstance(got, str) else _pieces_ring(_curve.transform_pieces(*got))
    if out is None:
        raise ValueError(BOOLEAN)
    return out


def _pieces_ring(pieces):
    """`_ring` of an outline, or None where a piece is no line and no arc."""
    off = 0.0
    for pc in pieces:
        if isinstance(pc, G.Arc):
            half = 0.5 * abs(pc.a1 - pc.a0) / _curve.canonical_steps(pc)
            off = max(off, pc.radius * (1.0 - fmath.cos(half))
                      * (_shade.length(pc.u) + _shade.length(pc.v)))
        elif not isinstance(pc, G.Line):
            return None
    return _curve.sample_pieces(pieces), off


def _apart(outer, holes):
    """Are all `holes` inside `outer`, and does no contour touch another one, both before
    and after `round`? True only when the bounds prove it."""
    for k in (0, 1):
        rings = [c[k] for c in [outer] + holes]
        for i, (p, dp) in enumerate(rings):
            for q, dq in rings[i + 1:]:
                if _gap(p, q) <= dp + dq + JOINT_EPS or in_region(p, q[0]) != (i == 0) \
                        or in_region(q, p[0]):
                    return False
    return True


def _gap(p, q):
    """The distance between two polygons in one plane, 0 when they cross."""
    n = _newell(p)
    best = math.inf
    for a, b in zip(p, p[1:]):
        for c, d in zip(q, q[1:]):
            side = lambda x, y, z: _shade.dot(                                      # noqa: E731
                _shade.cross(_shade.sub(y, x), _shade.sub(z, x)), n)
            if side(a, b, c) * side(a, b, d) <= 0.0 and side(c, d, a) * side(c, d, b) <= 0.0 \
                    and (side(a, b, c) != 0.0 or side(a, b, d) != 0.0):
                return 0.0
            best = min(best, _to_segment(a, c, d), _to_segment(b, c, d),
                       _to_segment(c, a, b), _to_segment(d, a, b))
    return best


def _to_segment(p, a, b):
    d, e = _shade.sub(b, a), _shade.sub(p, a)
    l2 = _shade.dot(d, d)
    t = min(1.0, max(0.0, _shade.dot(e, d) / l2)) if l2 > 0.0 else 0.0
    return _shade.length(_shade.sub(e, _shade.muls(d, t)))


def rounded(geo, whole=False):
    """`section(geo)` for a region with rounded corners, without its pieces of no length,
    else None. With `whole`, the outline starts at the start of its first arc and not at the
    middle, so each corner is one piece."""
    base, mat = geo, G.Mat4()
    while isinstance(base, G.Xf):
        mat, base = mat @ base.mat, base.child
    if not is_rounded(base):
        return None
    pieces = _corners(_sharp(base), base.width, whole)
    return [pc for pc in pieces if _curve.piece_length(pc) > JOINT_EPS], mat


def region_bounds(geo):
    """The exact box of the rounded region `geo` (a `round` node)."""
    pieces, _ = rounded(geo)
    ax = ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0))
    ends = [[_curve.piece_linear_range(pc, n) for pc in pieces] for n in ax]
    return (tuple(min(e[0] for e in k) for k in ends),
            tuple(max(e[1] for e in k) for k in ends))


def region_steps(seg):
    """The step count of one piece in the mesh of a region: an arc takes its part of the
    `seg` steps of a whole circle, as a `sector` does."""
    def steps(pc):
        if isinstance(pc, G.Arc):
            return max(2, math.ceil(seg * abs(pc.a1 - pc.a0) / (2 * math.pi) - 1e-9))
        return _curve.canonical_steps(pc)
    return steps


def _newell(ring):
    """Twice the area vector of a closed polygon."""
    n = (0.0, 0.0, 0.0)
    for a, b in zip(ring, ring[1:]):
        n = _shade.add(n, _shade.cross(_shade.sub(a, ring[0]), _shade.sub(b, ring[0])))
    return n


def in_region(ring, p):
    """Is the point `p` inside the closed polygon `ring`? Both lie in one plane."""
    n = _newell(ring)
    k = max(range(3), key=lambda i: abs(n[i]))
    x, y = (k + 1) % 3, (k + 2) % 3
    odd = False
    for a, b in zip(ring, ring[1:]):
        if (a[y] > p[y]) != (b[y] > p[y]) \
                and p[x] < a[x] + (p[y] - a[y]) / (b[y] - a[y]) * (b[x] - a[x]):
            odd = not odd
    return odd


# --------------------------------------------------------------------------- #
#  Three or more sections (op-sem §3.4, "A loft through three or more sections") #
# --------------------------------------------------------------------------- #
# `matched` runs ONCE, in the evaluator. It gives one list of exact pieces for each
# section, in the frame of the loft, and every list has the same length: piece `j` of
# one section goes with piece `j` of the next one, each by its own parameter. The IR
# node `LoftN` carries these lists, so the realizer, the chart, the shading normal and
# a reader of the wire need no arc length.

STEPS = 10                # mesh steps between two sections: `catmull`'s own count
_SINGULAR = 1e-18         # sin² of the angle below which two tangents give no normal
_NUDGE = 1e-3             # how far, toward the middle of its cell, a normal then reads


NO_SURFACE_MSG = ("E-CAP: every `loft` profile collapses to a point, so there is no "
                  "surface between them")


def _split(secs):
    """The pieces of each section after each one is split at the arc-length fractions
    of the joints of all the others. Equal piece counts are not split."""
    n = [len(s[0]) for s in secs]
    if all(k == n[0] for k in n):
        return [list(s[0]) for s in secs]
    ms = [_Measure(s) for s in secs]
    at = [(0, 0.0)] * len(secs)                    # (piece, own parameter) of each walk
    out = [[] for _ in secs]
    while all(j < k for (j, _), k in zip(at, n)):
        e = min(m.end[j] for m, (j, _) in zip(ms, at))
        for i, (m, (j, t)) in enumerate(zip(ms, at)):
            if m.end[j] - e <= JOINT_EPS:
                out[i].append(_curve.sub_piece(m.pieces[j], t, 1.0))
                at[i] = (j + 1, 0.0)
            else:
                t1 = max(t, m.param(j, e))
                out[i].append(_curve.sub_piece(m.pieces[j], t, t1))
                at[i] = (j, t1)
    return out


def _span_steps(curves, steps):
    return [max(steps(c[j]) for c in curves) for j in range(len(curves[0]))]


def section_samples(curves, steps=_curve.canonical_steps):
    """The samples of every section, with ONE count for each matched span: sample `k`
    of one section goes with sample `k` of the next one."""
    return [_curve.sample_pieces(c, _span_steps(curves, steps)) for c in curves]


def _turned(p, q, joints):
    """Do two closed rings of samples fit better from another start point, or in the
    other direction? A start is a joint of the sections or a quarter of the ring."""
    n = len(p) - 1                                 # drop the repeated closing point

    def cost(off, rev):
        acc = 0.0
        for k in range(n):
            a, b = p[k], q[((n - k if rev else k) + off) % n]
            acc += ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])
                    + (a[2] - b[2]) * (a[2] - b[2]))
        return acc
    lim = cost(0, False) * (1.0 - 1e-9)
    offs = joints + [n * i // 4 for i in range(4)]
    return any(cost(o, rev) < lim for rev in (False, True) for o in offs)


# --------------------------------------------------------------------------- #
#  Where a closed section starts (op-sem §3.4, "Closed sections line up")      #
# --------------------------------------------------------------------------- #

_TIE = 1e-9               # two fits that differ by less than this, relatively, are equal
_PANELS = 8               # Gauss-Legendre panels of `_phase` on one piece


def _backward(pc):
    """The same piece, drawn from its end to its start."""
    if isinstance(pc, G.Line):
        return G.Line(pc.b, pc.a)
    if isinstance(pc, G.Arc):
        return G.Arc(pc.center, pc.radius, pc.a1, pc.a0, pc.u, pc.v)
    if isinstance(pc, G.QuadBez):
        return G.QuadBez(pc.p2, pc.p1, pc.p0)
    r3 = range(3)
    return G.Cubic(pc.end, tuple(-(pc.c1[k] + 2.0 * pc.c2[k] + 3.0 * pc.c3[k]) for k in r3),
                   tuple(pc.c2[k] + 3.0 * pc.c3[k] for k in r3),
                   tuple(-pc.c3[k] for k in r3), pc.c0)


def _is_circle(pieces):
    """One whole turn of a circle or an ellipse: a section with no corner."""
    return (len(pieces) == 1 and isinstance(pieces[0], G.Arc)
            and abs(pieces[0].a1 - pieces[0].a0) == 2 * math.pi)


def _starts(pieces):
    """The outline from each place where it can start, the present one first: its joints,
    or, when it starts at the middle of a rounded corner, the middle of each rounded corner. So
    every start gives the same number of pieces."""
    a, z = pieces[0], pieces[-1]
    if len(pieces) > 1 and isinstance(a, G.Arc) and isinstance(z, G.Arc) and z.a1 == a.a0 \
            and (a.center, a.radius, a.u, a.v) == (z.center, z.radius, z.u, z.v):
        yield pieces
        ring = [G.Arc(a.center, a.radius, z.a0, a.a1, a.u, a.v)] + pieces[1:-1]
        for j in range(1, len(ring)):
            if isinstance(ring[j], G.Arc):
                yield ([_curve.sub_piece(ring[j], 0.5, 1.0)] + ring[j + 1:] + ring[:j]
                       + [_curve.sub_piece(ring[j], 0.0, 0.5)])
        return
    for j in range(len(pieces)):
        yield pieces[j:] + pieces[:j]


def _misfit(p, q, limit):
    """∫ |P − Q|² over the arc-length fraction of `p`: the mean squared length of the
    straight lines that join two matched sections. Stops when it passes `limit`."""
    a, b = (_curve.transform_pieces(x, s[1]) for x, s in zip(_split([p, q]), (p, q)))
    lens = [_curve.piece_length(x) for x in a]
    total = sum(lens)
    acc = 0.0
    for x, y, d in zip(a, b, lens):
        if d <= 0.0:
            continue
        w = 0.0
        for xi, g in zip(_curve.GL5_NODES, _curve.GL5_WEIGHTS):
            t = 0.5 + 0.5 * xi
            e = _shade.sub(_curve.piece_point(x, t), _curve.piece_point(y, t))
            w = w + g * _shade.dot(e, e)
        acc = acc + 0.5 * w * (d / total)
        if acc > limit:
            break
    return acc


def _phase(p, q):
    """The circle `q`, turned in its own outline to the start and the direction that fit
    `p` best. For a circle `c + r(cos θ·u + sin θ·v)` the misfit is a constant less
    `2r(A cos δ + B sin δ)`, where `A` and `B` are the first Fourier coefficients of `p`
    along `u` and `v`. So the best start is `δ = atan2(B, A)`, with no search."""
    pieces = _curve.transform_pieces(*p)
    lens = [_curve.piece_length(x) for x in pieces]
    total = sum(lens)
    arc = _curve.transform_pieces(*q)[0]
    cu = su = cv = sv = 0.0                          # ∫ P·u cos θ, P·u sin θ, …
    size, at = 0.0, 0.0
    for x, d in zip(pieces, lens):
        for k in range(_PANELS):
            for xi, g in zip(_curve.GL5_NODES, _curve.GL5_WEIGHTS):
                t = (k + 0.5 + 0.5 * xi) / _PANELS
                th = 2 * math.pi * ((at + d * t) / total)
                w = g * d / total
                e = _shade.sub(_curve.piece_point(x, t), arc.center)
                a, b = _shade.dot(e, arc.u), _shade.dot(e, arc.v)
                co, si = fmath.cos(th), fmath.sin(th)
                cu, su = cu + w * a * co, su + w * a * si
                cv, sv = cv + w * b * co, sv + w * b * si
                size = size + w * (abs(a) + abs(b))
        at = at + d
    here = q[0][0]
    sg = 1.0 if here.a1 > here.a0 else -1.0
    # in the present direction, and in the other one
    fits = [(cu + sg * sv, cv - sg * su), (cu - sg * sv, cv + sg * su)]
    r = [math.sqrt(a * a + b * b) for a, b in fits]
    turn = r[1] > r[0] * (1.0 + _TIE)
    if r[turn] <= _TIE * size:
        return q                                     # no start is better than another
    a, b = fits[turn]
    # the angle, from `u` toward `v`, where the outline starts
    de = fmath.atan2(b, a)
    if not turn and abs(de) <= _TIE:
        return q                                     # the present start is the best one
    co, si = fmath.cos(de), fmath.sin(de)
    if turn:
        sg = -sg
    u = tuple(co * here.u[k] + si * here.v[k] for k in range(3))
    v = tuple(-si * here.u[k] + co * here.v[k] for k in range(3))
    return [G.Arc(here.center, here.radius, 0.0, sg * (2 * math.pi), u, v)], q[1]


def _line_up(secs, kinds, corners):
    """The closed sections with their starts and directions moved so that they fit. The
    first section with a corner stays; each other one, outward from it, moves to fit its
    neighbour. When all are circles the first one stays. Without `corners`, only the
    circles move."""
    out = list(secs)
    solid = [i for i, k in enumerate(kinds) if k != "point"]
    first = next((i for i in solid if not _is_circle(secs[i][0])), solid[0])
    k = solid.index(first)
    for run in (solid[k:], solid[k::-1]):
        for i, j in zip(run, run[1:]):
            p, q = out[i], out[j]
            if _is_circle(q[0]):
                out[j] = _phase(p, q)
                continue
            if not corners:
                continue
            best, cost = q, _misfit(p, q, math.inf)
            for pieces in (q[0], [_backward(x) for x in q[0][::-1]]):
                for start in _starts(pieces):
                    lim = cost * (1.0 - _TIE)
                    c = _misfit(p, (start, q[1]), lim)
                    if c < lim:
                        best, cost = (start, q[1]), c
            out[j] = best
    return out


def matched(secs):
    """The matched pieces of three or more sections, in the frame of the loft. `secs`
    holds one `section(…)` for each. Raises ValueError when no surface joins them."""
    for i, s in enumerate(secs):
        if isinstance(s, str):
            raise ValueError(f"E-CAP: the {ordinal(i)} `loft` profile {s}")
    curves = [_curve.transform_pieces(p, s[1]) for p, s in zip(_split(secs), secs)]
    rows = section_samples(curves)
    kinds = [kind(r) for r in rows]
    if all(k == "point" for k in kinds):
        raise ValueError(NO_SURFACE_MSG)
    if "open" in kinds and "closed" in kinds:
        raise ValueError(TOPOLOGY_MSG)
    if "closed" in kinds:
        for i, r in enumerate(rows):
            if kinds[i] == "closed" and len(set(r[:-1])) < 3:
                raise ValueError(short_ring_msg(ordinal(i)))
        # a start on a whole circle is no intent of the author, so circles always line up
        round_ = _line_up(secs, kinds, False)
        if any(a is not b for a, b in zip(round_, secs)):
            curves = [_curve.transform_pieces(p, s[1]) for p, s in zip(_split(round_), round_)]
            rows = section_samples(curves)
        joints, at = [], 0
        for m in _span_steps(curves, _curve.canonical_steps):
            joints.append(at)
            at += m
        if any("point" not in kinds[i:i + 2] and _turned(rows[i], rows[i + 1], joints)
               for i in range(len(rows) - 1)):
            secs = _line_up(secs, kinds, True)
            curves = [_curve.transform_pieces(p, s[1]) for p, s in zip(_split(secs), secs)]
    return curves


def _mix(a, terms):
    return tuple(a[k] + sum3([w * (p[k] - a[k]) for w, p in terms]) for k in range(3))


def sum3(v):
    """Left to right, with no compensation, so that both kernels round alike."""
    acc = v[0]
    for x in v[1:]:
        acc = acc + x
    return acc


def blend(ps, i, s, ruled):
    """The point at parameter `s` between sections `i` and `i + 1`. `ps` holds the
    points of all sections at one section parameter. They are the control points of a
    `catmull` with doubled ends, or of a polyline when `ruled`."""
    a, b = ps[i], ps[i + 1]
    if s == 0.0:
        return tuple(a)
    if s == 1.0:
        return tuple(b)
    if ruled:
        return _mix(a, [(s, b)])
    s2, s3 = s * s, s * s * s
    return _mix(a, [(0.5 * (-s + 2.0 * s2 - s3), ps[max(i - 1, 0)]),
                    (0.5 * (s + 4.0 * s2 - 3.0 * s3), b),
                    (0.5 * (-s2 + s3), ps[min(i + 2, len(ps) - 1)])])


def blend_deriv(ps, i, s, ruled):
    """The derivative of `blend` by `s`."""
    a, b = ps[i], ps[i + 1]
    if ruled:
        return _shade.sub(b, a)
    s2 = s * s
    ws = ((0.5 * (-1.0 + 4.0 * s - 3.0 * s2), ps[max(i - 1, 0)]),
          (0.5 * (1.0 + 8.0 * s - 9.0 * s2), b),
          (0.5 * (-2.0 * s + 3.0 * s2), ps[min(i + 2, len(ps) - 1)]))
    return tuple(sum3([w * (p[k] - a[k]) for w, p in ws]) for k in range(3))


def _node(curves, j, t):
    """The point and the derivative of every section at own parameter `t` of span `j`."""
    return ([_curve.piece_point(c[j], t) for c in curves],
            [_curve.piece_deriv(c[j], t) for c in curves])


def surface_tangents(curves, ruled, j, t, i, s, node=None):
    """`(∂S/∂section, ∂S/∂ruling)` at own parameter `t` of span `j`, between sections
    `i` and `i + 1`. Where they give no normal (a section that is one point, two
    sections that meet), they are read a little toward the middle of the cell. `node`
    is `_node(curves, j, t)`, when the caller has it."""
    def read(node, s):
        return blend(node[1], i, s, ruled), blend_deriv(node[0], i, s, ruled)
    a, b = read(node or _node(curves, j, t), s)
    n = _shade.cross(a, b)
    if _shade.dot(n, n) > _SINGULAR * (_shade.dot(a, a) * _shade.dot(b, b)):
        return a, b
    return read(_node(curves, j, t + (0.5 - t) * _NUDGE), s + (0.5 - s) * _NUDGE)


def _cells(curves, steps):
    """The steps along a section: `(span, its parameter at each end)`."""
    return [(j, k / m, (k + 1) / m) for j, m in enumerate(_span_steps(curves, steps))
            for k in range(m)]


def _grid(curves, ruled, steps, na):
    """`(verts, ids)`: the points of the surface, `na` steps between two sections, and
    the vertex of each one by row and column. Two neighbours at one place share one
    vertex, and a closed section shares its first and last."""
    rows = section_samples(curves, steps)
    shut = all(math.dist(r[0], r[-1]) < CLOSED_EPS for r in rows)
    verts, ids = [], []
    for r in range((len(curves) - 1) * na + 1):
        i, q = divmod(r, na)
        row = []
        for k in range(len(rows[0])):
            if shut and k == len(rows[0]) - 1:
                row.append(row[0])
                continue
            ps = [x[k] for x in rows]
            p = tuple(ps[i]) if q == 0 else blend(ps, i, q / na, ruled)
            if row and verts[row[-1]] == p:                       # a point section
                row.append(row[-1])
            elif ids and verts[ids[-1][k]] == p:                  # sections that meet
                row.append(ids[-1][k])
            else:
                row.append(len(verts))
                verts.append(p)
        ids.append(row)
    return verts, ids


def skin(curves, ruled, capped, steps=_curve.canonical_steps, across=STEPS):
    """The mesh of a loft: `(verts, faces, normals, flipped)`. `normals` holds the
    surface normal at each corner of a wall face, and None for a cap. A wall face is
    wound to the front, profile × ruling. A capped loft is a solid, and its faces are
    turned outward: `flipped` says that this moved the front to the back."""
    na = 1 if ruled else across
    verts, ids = _grid(curves, ruled, steps, na)
    cells = _cells(curves, steps)
    nodes = [(_node(curves, j, t0), _node(curves, j, t1)) for j, t0, t1 in cells]
    faces, normals = [], []
    for r in range(len(ids) - 1):
        i, q = divmod(r, na)
        s0, s1 = q / na, (q + 1) / na
        for k, (j, t0, t1) in enumerate(cells):
            loop, ns = [], []
            for v, e, s in ((ids[r][k], 0, s0), (ids[r][k + 1], 1, s0),
                            (ids[r + 1][k + 1], 1, s1), (ids[r + 1][k], 0, s1)):
                n = _shade.unit(_shade.cross(*surface_tangents(
                    curves, ruled, j, t1 if e else t0, i, s, nodes[k][e])))
                if v in loop:                      # a corner that rests takes the mean
                    x = loop.index(v)
                    ns[x] = _shade.add(ns[x], n)
                else:
                    loop.append(v)
                    ns.append(n)
            if len(loop) >= 3:
                faces.append(loop)
                normals.append(ns)
    if not capped:
        return verts, faces, normals, False
    for ring in (ids[0][::-1], ids[-1]):
        ring = list(dict.fromkeys(ring))
        if len(ring) >= 3:
            faces.append(ring)
            normals.append(None)
    vol = 0.0
    for f in faces:
        a = verts[f[0]]
        for x, y in zip(f[1:], f[2:]):
            vol += _shade.dot(a, _shade.cross(verts[x], verts[y]))
    if vol >= 0.0:
        return verts, faces, normals, False
    # keep the first corner, so that a quad keeps its diagonal
    return (verts, [f[:1] + f[:0:-1] for f in faces],
            [n and n[:1] + n[:0:-1] for n in normals], True)


def capped(sections):
    """A loft is a solid when EVERY section is a filled region, not an outline."""
    def base(g):
        while isinstance(g, G.Xf):
            g = g.child
        return g
    return not any(isinstance(base(g), G.Path) for g in sections)


def bounds(curves, ruled):
    """The box of the canonical mesh, as a `Path` is measured by its samples."""
    verts, _ = _grid(curves, ruled, _curve.canonical_steps, 1 if ruled else STEPS)
    return (tuple(min(p[k] for p in verts) for k in range(3)),
            tuple(max(p[k] for p in verts) for k in range(3)))


class Through:
    """The chart's read of `loft([a, b, c, …])`. `u` is the arc-length fraction of the
    first section that is not a point, on its canonical samples; `v` runs over the
    sections, with section `i` of `n` at `i / (n - 1)`. The point and the tangents are
    those of the exact surface."""

    def __init__(self, curves, ruled):
        self.curves, self.ruled = curves, ruled
        rows = section_samples(curves)
        pts = next(r for r in rows if kind(r) != "point")
        self.cells = _cells(curves, _curve.canonical_steps)
        self.lens = [math.dist(p, q) for p, q in zip(pts, pts[1:])]
        self.total = sum(self.lens)
        self.closed = math.dist(pts[0], pts[-1]) < CLOSED_EPS

    def _span(self, u):
        u = (u % 1.0) if self.closed else max(0.0, min(1.0, u))
        target, acc = u * self.total, 0.0
        for (j, t0, t1), d in zip(self.cells, self.lens):
            if acc + d >= target:
                return j, t0 + (t1 - t0) * ((target - acc) / d if d > 1e-12 else 0.0)
            acc += d
        return self.cells[-1][0], 1.0

    def at(self, u, v):
        """`(point, ∂S/∂section, ∂S/∂ruling)`, with tangents of any length."""
        j, t = self._span(u)
        n = len(self.curves)
        x = max(0.0, min(1.0, v)) * (n - 1)
        i = min(int(x), n - 2)
        node = _node(self.curves, j, t)
        return (blend(node[0], i, x - i, self.ruled),
                *surface_tangents(self.curves, self.ruled, j, t, i, x - i, node))
