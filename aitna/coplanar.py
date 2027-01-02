"""Exact coplanarity and the exact coincident region — the shared kernel of `W-ZFIGHT`.

This module holds the two EXACT predicates DECISIONS ratified for `W-ZFIGHT`
("W-ZFIGHT coplanarity is an exact predicate; the rounded key is a filter" and
"W-ZFIGHT exposure reads the exact coincident region, not one probe per face").
It is stdlib-only and imports no `bpy`, so the Blender review
(`aitna/bpy/realize.py`) and a plain differential test can both call it, and so
the Rust mirror (`rust/aitna-core/src/exact2d.rs` + `review.rs`) has ONE
description to port.

# 1. The exact plane of a face

A float coordinate IS a rational, so `fractions.Fraction` evaluates a
determinant over float coordinates with zero error. [`face_plane`] takes a
face's world vertices in winding order and returns the CANONICAL exact plane

    key = (A, B, C, D)      integers, gcd(A, B, C, D) = 1,
                            (A, B, C) a POSITIVE multiple of the winding normal,
                            the plane being { x : A·x₀ + B·x₁ + C·x₂ = D }.

Two faces are coplanar AND co-facing exactly when their keys are equal. The
proof is one line: the key is the reduced form of the plane equation built from
three non-collinear vertices, so equal keys mean the same equation, and a face
is planar exactly when every one of its vertices satisfies its own equation.
That makes the ratified predicate — "every vertex of one satisfies orient3d = 0
against three non-collinear vertices of the other" — a HASH rather than a
pairwise walk:

    coplanar(A, B)  ⟺  planar(A) ∧ planar(B) ∧ key(A) = key(B)

(⇐ is immediate. ⇒: if every vertex of A lies on B's plane then A is planar and
its own reduced equation is B's, since a reduced plane equation is unique up to
the sign fixed by the winding normal.)

The rounded key `(round(n̂, 2), round(n̂·c, 3))` therefore drops out of the
VERDICT entirely. DECISIONS keeps it as a candidate filter that "must probe its
neighbor buckets so a tie cannot hide a pair"; grouping on the exact key is the
limit of that requirement — a filter that cannot hide any pair at all — so this
module groups on the exact key and the rounded key survives only in the
`W-ZFIGHT` message, which still names the plane.

# 2. The exact coincident region, read by its vertical cross-section

Per part, the union of its faces in the shared plane is the solid's boundary
restricted to that plane, and the coincident region is

    R = A ∩ B,     A = ⋃ tₐ  over part A's triangles,  B = ⋃ t_b likewise.

`R` is never BUILT. Everything the rule asks of it is answered by its VERTICAL
CROSS-SECTION at one abscissa, which [`_section`] computes exactly: each
triangle cuts one interval on the line, each part's intervals are UNIONED into
maximal intervals, and the two parts' lists are met. Taking the union per part
first is what erases the triangulation — an interior edge of either mesh
disappears into its own part's union — so the cross-section is a function of
the two SOLIDS.

This is what replaces a general polygon boolean, and it is cheap: one pass over
the triangles per abscissa, in rational arithmetic on coordinates the
projection copied verbatim (the plane's dominant axis is dropped, so a 2-D
coordinate is a float coordinate, not a computed one). An empty cross-section
everywhere ends the question, which retires the in-plane bounding-box test.

# 3. The canonical decomposition

The probe points must be a function of `R` alone — not of either kernel's
triangulation, which is the whole `probe-per-face` defect. This module uses the
CANONICAL VERTICAL SLAB DECOMPOSITION, built in two steps.

CANDIDATES. Every corner of `R` lies on `∂A ∪ ∂B`, so it is a corner of `∂A`, a
corner of `∂B`, or a crossing of the two. Its abscissa is therefore the `x` of a
triangle vertex of either part, or of a proper crossing between a BOUNDARY edge
of A and one of B ([`_boundary_edges`] drops an edge only when two triangles of
the part share it on opposite sides, which proves it interior to that part's own
union). That set is still a SUPERSET of the region's own vertex abscissae: it
carries every interior vertex of both triangulations.

THE CUT DOWN TO THE REGION. Over a gap between two consecutive candidates with
no region vertex in it, `R` is a stack of trapezoids, so every interval end of
the cross-section is a LINEAR function of the abscissa. [`_is_breakpoint`] tests
exactly that: a candidate `x` is a region vertex when the interval COUNT changes
across it, or when an interval end at `x` leaves the line through the two
neighbouring gap mid-abscissae. A candidate that came from an interior edge of
either mesh passes the linear test and is dropped. What survives is a function
of the REGION.

The probe of a slab is the MIDPOINT of each maximal interval of the
cross-section at the slab's mid-abscissa. A slab is a trapezoid and its two
triangles carry the same interior, so the midpoint is the trapezoid's own
canonical interior point. Every maximal interval lies in exactly one connected
component of `R`, so probing every interval probes every component, which is
what DECISIONS asks for. A region of zero area yields fewer than two
breakpoints, or only degenerate intervals, so it gives no probe and no advisory
— a shared EDGE is not a z-fight.

The cross-section is a section of the CLOSED meet, so it also sees the
lower-dimensional part of `A ∩ B`. A shared edge that is VERTICAL in the frame
gives a positive-length interval at its own abscissa, with empty sections on
both sides. That abscissa is therefore a breakpoint too (`_is_breakpoint`).
Without it, a slab whose mid-abscissa lands on the edge reads the edge as a
trapezoid: `tower_crane` reported a region of area 0.0162 where the true area
is zero (RESEARCH, "a vertical shared edge at a slab mid-abscissa").

The same construction gives the area exactly, because the interval ends are
linear across a slab: the mid-abscissa length IS the slab's average length. The
advisory names it.

Two filters keep this affordable, and both are PROOFS rather than
approximations. The projection copies a float coordinate, so a triangle's own
coordinates are EXACT floats: `_tri_span` therefore decides which side of the
vertical line a vertex falls on in floating point against a TWO-ULP bracket
around the abscissa, and pays rational arithmetic only for a vertex inside the
bracket. `_boundary_edges` is the second. Without them the rule took 64 s on
`align_probe`, against 33 ms before the change.

# 4. What stays sampled

Burial stays a sampled 3-D ray-parity question, on purpose (DECISIONS). The
samples are now anchored to a canonical decomposition, so both kernels probe
the same points.
"""
from __future__ import annotations

import math
from fractions import Fraction

__all__ = [
    "face_plane", "plane_normal", "plane_frame", "project", "unproject",
    "coincident_region", "PROBE_CAP",
]

# The exposure test walks the canonical probes in ascending slab order and
# stops after this many. The cap is a VERDICT, not an optimization, so it is
# normative and both kernels apply it to the SAME canonical sequence: a capped
# run is capped identically on both sides. No corpus region comes near it.
PROBE_CAP = 4096


# ---------------------------------------------------------------- exact plane --

def _gcd4(a, b, c, d):
    return math.gcd(math.gcd(abs(a), abs(b)), math.gcd(abs(c), abs(d)))


def face_plane(verts):
    """The canonical exact plane of one face, or `None` if the face is degenerate.

    `verts` — the face's world vertices in winding order, as float triples (at
    least 3). Returns `(key, planar)`:

      key    — `(A, B, C, D)` integers with gcd 1, `(A, B, C)` a positive
               multiple of the winding normal (so the key is CO-FACING: a face
               and its reverse key to negated tuples);
      planar — True when EVERY vertex satisfies the equation exactly. A face
               that is not exactly planar has no plane, so it is coplanar with
               nothing; it still carries a key, which is what the doubled-face
               test needs to tell a face from its own reverse.

    A face whose vertices are all collinear (or carry a non-finite coordinate)
    has no plane at all and returns `None` — the same drop the Rust port makes
    for a zero-area triangle.
    """
    if len(verts) < 3:
        return None
    for v in verts:
        for c in v:
            if not math.isfinite(c):
                return None
    # SCALE TO INTEGERS FIRST. A float is a dyadic rational, so one common
    # denominator `K` — a power of two — turns every coordinate of the face into
    # an exact integer, and the whole predicate runs in integer arithmetic. The
    # obvious route (a `Fraction` per coordinate) is 20x slower and reduces a
    # gcd at every step for nothing.
    ratios = [[c.as_integer_ratio() for c in v] for v in verts]
    K = 1
    for r in ratios:
        for _num, den in r:
            if den > K:
                K = den
    vs = [tuple(num * (K // den) for num, den in r) for r in ratios]
    n = len(vs)
    nrm = None
    # The first non-collinear triple in index order — a canonical witness.
    for i in range(n - 2):
        for j in range(i + 1, n - 1):
            for k in range(j + 1, n):
                p, q, r = vs[i], vs[j], vs[k]
                e1 = (q[0] - p[0], q[1] - p[1], q[2] - p[2])
                e2 = (r[0] - p[0], r[1] - p[1], r[2] - p[2])
                cr = (e1[1] * e2[2] - e1[2] * e2[1],
                      e1[2] * e2[0] - e1[0] * e2[2],
                      e1[0] * e2[1] - e1[1] * e2[0])
                if cr[0] or cr[1] or cr[2]:
                    nrm = (cr, p)
                    break
            if nrm:
                break
        if nrm:
            break
    if nrm is None:
        return None
    (A, B, C), base = nrm
    # THE WITNESS GIVES THE LINE OF THE NORMAL, THE WHOLE LOOP GIVES ITS SENSE.
    # The first triple of a non-convex face can stand at a reflex corner, and its
    # cross product then points INTO the solid. The area vector of the loop
    # (Newell) follows the winding of the face for each shape.
    if n > 3:
        area = [0, 0, 0]
        for i in range(n):
            p = [vs[i][k] - base[k] for k in range(3)]
            q = [vs[(i + 1) % n][k] - base[k] for k in range(3)]
            area[0] += p[1] * q[2] - p[2] * q[1]
            area[1] += p[2] * q[0] - p[0] * q[2]
            area[2] += p[0] * q[1] - p[1] * q[0]
        if A * area[0] + B * area[1] + C * area[2] < 0:
            A, B, C = -A, -B, -C
    D = A * base[0] + B * base[1] + C * base[2]
    planar = all(A * w[0] + B * w[1] + C * w[2] == D for w in vs)
    # UNDO THE SCALE. The coordinates were multiplied by `K`, so the plane
    # `A' x' + B' y' + C' z' = D'` on them is `A/K² x + B/K² y + C/K² z = D/K³`
    # on the originals. Multiplying the whole tuple by `K³` — a positive power
    # of two, so the facing sign survives — gives `(A·K, B·K, C·K, D)`.
    ints = (A * K, B * K, C * K, D)
    g = _gcd4(*ints) or 1
    return tuple(i // g for i in ints), planar


def plane_normal(key):
    """The unit outward normal of a plane key, as floats.

    `(A, B, C)` is an exact integer triple of unbounded size, so it is shifted
    down to at most 53 significant bits BEFORE the float conversion. The shift
    is exact and the conversion is then exact, so every kernel that applies
    this rule gets the identical bits — the probe direction is not a place for
    two ports to differ.
    """
    A, B, C, _ = key
    m = max(abs(A), abs(B), abs(C))
    sh = max(0, m.bit_length() - 53)
    a, b, c = ((-((-A) >> sh) if A < 0 else A >> sh),
               (-((-B) >> sh) if B < 0 else B >> sh),
               (-((-C) >> sh) if C < 0 else C >> sh))
    x, y, z = float(a), float(b), float(c)
    ln = math.sqrt(x * x + y * y + z * z)
    return (x / ln, y / ln, z / ln)


def plane_frame(key):
    """`(axis, i, j, swap)` — the plane's 2-D frame.

    `axis` is the dominant component of the normal (ties to the LOWEST index),
    dropped by the projection. `(i, j)` are the two surviving axes in cyclic
    order, and `swap` says to exchange them so the projection keeps the plane's
    orientation when the dominant component is negative. Projecting therefore
    COPIES two float coordinates and computes nothing.
    """
    A, B, C, _ = key
    a = (abs(A), abs(B), abs(C))
    axis = 0 if a[0] >= a[1] and a[0] >= a[2] else (1 if a[1] >= a[2] else 2)
    i, j = ((1, 2), (2, 0), (0, 1))[axis]
    return axis, i, j, key[axis] < 0


def project(frame, p):
    """A world point to its exact 2-D coordinates in the plane frame."""
    _axis, i, j, swap = frame
    u, v = p[i], p[j]
    return (Fraction(v), Fraction(u)) if swap else (Fraction(u), Fraction(v))


def unproject(key, frame, x, y):
    """A 2-D point of the plane frame back to a world point, as floats."""
    A, B, C, D = key
    axis, i, j, swap = frame
    u, v = (y, x) if swap else (x, y)
    out = [0, 0, 0]
    out[i], out[j] = u, v
    co = (A, B, C)[axis]
    other = [k for k in (0, 1, 2) if k != axis]
    acc = Fraction(D)
    for k in other:
        acc -= (A, B, C)[k] * out[k]
    out[axis] = acc / co
    return (float(out[0]), float(out[1]), float(out[2]))


# ------------------------------------------------------------- 2-D primitives --

def _cross(o, a, b):
    return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])


def _seg_cross_x(p, q, r, s):
    """The abscissa of the PROPER crossing of segments `pq` and `rs`, or `None`.
    A touching or collinear overlap contributes no new abscissa: its witness
    point is already a triangle vertex."""
    d1 = _cross(p, q, r)
    d2 = _cross(p, q, s)
    if d1 == 0 or d2 == 0 or (d1 > 0) == (d2 > 0):
        return None
    d3 = _cross(r, s, p)
    d4 = _cross(r, s, q)
    if d3 == 0 or d4 == 0 or (d3 > 0) == (d4 > 0):
        return None
    t = d3 / (d3 - d4)
    return p[0] + (q[0] - p[0]) * t


class _Grid:
    """A uniform broad phase over 2-D bounding boxes. A pure FILTER: it changes
    which pairs are tested, never which pairs pass, so it needs no counterpart
    in the port."""

    def __init__(self, boxes, cells=64):
        self.items = {}
        self.ok = bool(boxes)
        if not self.ok:
            return
        x0 = min(b[0] for b in boxes)
        x1 = max(b[1] for b in boxes)
        y0 = min(b[2] for b in boxes)
        y1 = max(b[3] for b in boxes)
        self.x0, self.y0 = float(x0), float(y0)
        w, h = float(x1) - self.x0, float(y1) - self.y0
        self.n = max(1, min(cells, int(math.isqrt(max(1, len(boxes))) + 1)))
        self.sx = (w / self.n) if w > 0 else 1.0
        self.sy = (h / self.n) if h > 0 else 1.0
        for idx, b in enumerate(boxes):
            for c in self._cells(b):
                self.items.setdefault(c, []).append(idx)

    def _cells(self, b, pad=0):
        def ix(v, o, s):
            return max(0, min(self.n - 1, int((float(v) - o) / s)))
        cx0 = max(0, ix(b[0], self.x0, self.sx) - pad)
        cx1 = min(self.n - 1, ix(b[1], self.x0, self.sx) + pad)
        cy0 = max(0, ix(b[2], self.y0, self.sy) - pad)
        cy1 = min(self.n - 1, ix(b[3], self.y0, self.sy) + pad)
        for cx in range(cx0, cx1 + 1):
            for cy in range(cy0, cy1 + 1):
                yield cx, cy

    def near(self, b):
        """The candidates near `b`. The cell range is PADDED by one: the cell
        index runs through `float()`, and a query whose exact coordinate sits on
        a cell boundary could otherwise round to the wrong side and miss a
        candidate. Widening a filter can never change a verdict."""
        if not self.ok:
            return ()
        out = set()
        for c in self._cells(b, pad=1):
            out.update(self.items.get(c, ()))
        return out


# ---------------------------------------------------------- vertical sections --

def _tri_span(tri, tf, x, xf):
    """The interval a triangle cuts on the vertical line at abscissa `x`, or
    `None` when the line misses it. A line through ONE vertex gives a DEGENERATE
    interval, which is kept — the breakpoint test below counts intervals, and a
    component that begins at `x` must be visible there.

    `tf` is the triangle's own coordinates as floats, which are EXACT (the
    projection copies a float coordinate), and `xf` is a two-ulp bracket around
    `x`. A vertex outside the bracket therefore has its side of the line decided
    in floating point, with a proof; only a vertex inside the bracket costs a
    rational comparison. That shortcut is why the section pass is cheap enough
    to run at every candidate abscissa.
    """
    sg = []
    for i in range(3):
        fx = tf[i][0]
        if fx < xf[0]:
            sg.append(-1)
        elif fx > xf[1]:
            sg.append(1)
        else:
            d = tri[i][0] - x
            sg.append(0 if d == 0 else (1 if d > 0 else -1))
    if sg[0] > 0 and sg[1] > 0 and sg[2] > 0:
        return None
    if sg[0] < 0 and sg[1] < 0 and sg[2] < 0:
        return None
    ys = []
    for i in range(3):
        k = (i + 1) % 3
        if sg[i] == 0:
            ys.append(tri[i][1])
        elif sg[k] != 0 and (sg[i] > 0) != (sg[k] > 0):
            p, q = tri[i], tri[k]
            dp = p[0] - x
            t = dp / (dp - (q[0] - x))
            ys.append(p[1] + (q[1] - p[1]) * t)
    if not ys:
        return None
    return (min(ys), max(ys))


def _union(spans):
    """Maximal intervals of a list of closed intervals. Two that TOUCH merge:
    the region is a closed set, so `[0,1] ∪ [1,2]` is `[0,2]`."""
    if not spans:
        return []
    spans = sorted(spans)
    out = [list(spans[0])]
    for lo, hi in spans[1:]:
        if lo <= out[-1][1]:
            if hi > out[-1][1]:
                out[-1][1] = hi
        else:
            out.append([lo, hi])
    return [tuple(s) for s in out]


def _meet(a, b):
    """The intersection of two maximal-interval lists, both sorted."""
    out = []
    i = k = 0
    while i < len(a) and k < len(b):
        lo = a[i][0] if a[i][0] > b[k][0] else b[k][0]
        hi = a[i][1] if a[i][1] < b[k][1] else b[k][1]
        if lo <= hi:
            out.append((lo, hi))
        if a[i][1] < b[k][1]:
            i += 1
        else:
            k += 1
    return out


def _section(tris_a, tris_b, boxes_a, boxes_b, x, xf):
    """The vertical cross-section of the coincident REGION at abscissa `x`: the
    maximal intervals of part A's boundary-in-plane, met with part B's.

    Taking the UNION per part first is what makes this triangulation-invariant —
    an interior edge of either triangulation vanishes into the union.

    `xf` is a two-ulp bracket `(lo, hi)` around `x`. A triangle's own x-range is
    an EXACT float (the projection copies a float coordinate), so a triangle
    whose range clears the bracket is rejected without any rational arithmetic.
    The bracket makes that a proof, not an approximation.
    """
    def spans(tris, boxes):
        out = []
        for t, bx in zip(tris, boxes):
            if bx[5] < xf[0] or bx[4] > xf[1]:
                continue                       # proven off the line
            s = _tri_span(t, bx[6], x, xf)
            if s is not None:
                out.append(s)
        return out
    sa = spans(tris_a, boxes_a)
    if not sa:
        return []
    sb = spans(tris_b, boxes_b)
    if not sb:
        return []
    return _meet(_union(sa), _union(sb))


def _bracket(x):
    """A two-ulp float bracket `(lo, hi)` with `lo <= x <= hi`."""
    f = float(x)
    lo = math.nextafter(math.nextafter(f, -math.inf), -math.inf)
    hi = math.nextafter(math.nextafter(f, math.inf), math.inf)
    return lo, hi


def _boundary_edges(tris):
    """The triangle edges that may lie on the PART's boundary in this plane.

    An edge shared by exactly two triangles that sit on OPPOSITE sides of it is
    interior to their union, so no corner of the region can be on it. Every
    other edge is kept, which covers a doubled face (four incident triangles)
    and any self-overlap. Dropping a proven-interior edge only shrinks the
    CANDIDATE set, never the region's own vertices — and it is what keeps the
    candidate pass near-linear instead of quadratic in the triangle count.
    """
    inc = {}
    for t in tris:
        for i in range(3):
            p, q = t[i], t[(i + 1) % 3]
            key = (p, q) if p < q else (q, p)
            inc.setdefault(key, []).append((p, q, t[(i + 2) % 3]))
    out = []
    for key, rows in inc.items():
        if len(rows) == 2:
            (p, q, r0), (_p1, _q1, r1) = rows
            s0 = _cross(p, q, r0)
            s1 = _cross(p, q, r1)
            if (s0 > 0) != (s1 > 0) and s0 != 0 and s1 != 0:
                continue                       # interior to the part's union
        out.append(key)
    return out


def _is_breakpoint(sx, left, right, x, lm, rm):
    """Does the region have a VERTEX at abscissa `x`?

    `left` / `right` are the region's cross-sections at the mid-abscissae `lm` /
    `rm` of the two neighbouring gaps, and `sx` is its cross-section at `x`
    itself. Over a gap with no region vertex in it, every interval end is a
    LINEAR function of the abscissa — the gap is a stack of trapezoids — so `x`
    is a vertex exactly when the count changes or an end leaves that line.

    This is the whole canonicality argument: a candidate abscissa that comes
    from an interior edge of either kernel's triangulation passes the linear
    test and is dropped, so the surviving abscissae are a function of the
    REGION and not of the mesh.

    With both neighbours empty, `x` is a breakpoint exactly when `sx` is NOT
    empty: the closed meet has a lower-dimensional piece at `x` (a vertical
    shared edge, or a touching point). The piece has no area, but a slab whose
    mid-abscissa is `x` would read its interval as a trapezoid. Marking `x`
    splits only an EMPTY slab — a slab with area has a non-empty gap beside
    every candidate in it — so no probe and no area of a real region moves.
    """
    if not left and not right:
        return bool(sx)                  # a zero-area piece of the meet at x
    if len(left) != len(right) or len(sx) != len(left):
        return True
    if lm is None or rm is None:
        return True
    w = (x - lm) / (rm - lm)
    for k in range(len(left)):
        for e in (0, 1):
            if sx[k][e] != left[k][e] + (right[k][e] - left[k][e]) * w:
                return True
    return False


# ---------------------------------------------------------------- the region --

def _side(a, b, c):
    """The side of the line `ab` that `c` is on: 1, -1, or 0 on the line. Exact: the
    float answer counts only where it clears its own rounding bound."""
    l, r = (b[0] - a[0]) * (c[1] - a[1]), (b[1] - a[1]) * (c[0] - a[0])
    d = l - r
    if abs(d) <= 4e-16 * (abs(l) + abs(r)):
        d = _cross(*[tuple(map(Fraction, p)) for p in (a, b, c)])
    return (d > 0) - (d < 0)


def _meeting(s, t):
    """How two triangles meet, by their edge lines: 0 apart, 1 they touch but share no
    area, 2 they share area. A zero-area triangle is apart from all."""
    out = 2
    for p, q in ((s, t), (t, s)):
        turn = _side(*p)
        if turn == 0:
            return 0
        for i in range(3):
            # the vertex of `q` that is farthest to the inside of this edge
            out = min(out, 1 + max(turn * _side(p[i], p[(i + 1) % 3], v) for v in q))
            if out == 0:
                return 0
    return out


def _touching(frame, tris_a, tris_b):
    """The triangles of each part that touch the other part, or `None` when no two
    triangles share area, so there is no region.

    THIS CHANGES NO RESULT. A triangle that touches nothing of the other part adds
    nothing to the closed meet, and the probes and the area are functions of that meet
    alone. It is a matter of time: two veneers that only meet along an edge are the
    usual case, and the exact sections read each whole face at each vertex of both.
    """
    _axis, i, j, _swap = frame
    def flat(tris):
        return [[(float(v[i]), float(v[j])) for v in t] for t in tris]
    def span(t):
        xs, ys = [p[0] for p in t], [p[1] for p in t]
        return min(xs), max(xs), min(ys), max(ys)
    fa, fb = flat(tris_a), flat(tris_b)
    boxes = [span(t) for t in fb]
    grid = _Grid(boxes)
    ka, kb, area = set(), set(), False
    for n, t in enumerate(fa):
        f = span(t)
        for k in grid.near(f):
            g = boxes[k]
            if f[0] > g[1] or g[0] > f[1] or f[2] > g[3] or g[2] > f[3]:
                continue
            m = _meeting(t, fb[k])
            if m:
                ka.add(n)
                kb.add(k)
                area = area or m == 2
    if not area:
        return None
    return ([t for n, t in enumerate(tris_a) if n in ka],
            [t for n, t in enumerate(tris_b) if n in kb])


def coincident_region(key, tris_a, tris_b):
    """The exact coincident region of two parts in one plane.

    `key` — the shared exact plane key. `tris_a` / `tris_b` — the parts' world
    triangles that lie in that plane, as float triples.

    Returns `None` when the regions do not overlap in area, otherwise
    `(probes, area)`:

      probes — the canonical probe points as world float triples, in the
               canonical order (ascending slab, then ascending interval),
               truncated to [`PROBE_CAP`];
      area   — the region's area in world units.
    """
    frame = plane_frame(key)
    kept = _touching(frame, tris_a, tris_b)
    if kept is None:
        return None
    pa = [t for t in ([project(frame, v) for v in tri] for tri in kept[0])
          if _cross(t[0], t[1], t[2]) != 0]
    pb = [t for t in ([project(frame, v) for v in tri] for tri in kept[1])
          if _cross(t[0], t[1], t[2]) != 0]
    if not pa or not pb:
        return None

    def boxes(tris):
        out = []
        for t in tris:
            x0 = min(p[0] for p in t)
            x1 = max(p[0] for p in t)
            out.append((x0, x1,
                        min(p[1] for p in t), max(p[1] for p in t),
                        float(x0), float(x1),
                        tuple((float(p[0]), float(p[1])) for p in t)))
        return out
    ba, bb = boxes(pa), boxes(pb)
    if (min(b[0] for b in ba) > max(b[1] for b in bb)
            or min(b[0] for b in bb) > max(b[1] for b in ba)
            or min(b[2] for b in ba) > max(b[3] for b in bb)
            or min(b[2] for b in bb) > max(b[3] for b in ba)):
        return None

    # CANDIDATE ABSCISSAE. Every corner of the region is a corner of part A's
    # boundary, a corner of part B's, or a crossing of the two — so every
    # region-vertex abscissa is the `x` of a triangle vertex or of a proper
    # crossing between a boundary edge of A and one of B. That is a SUPERSET;
    # `_is_breakpoint` cuts it down to the region's own vertices.
    xs = set()
    for t in pa:
        xs.update(p[0] for p in t)
    for t in pb:
        xs.update(p[0] for p in t)
    ea = _boundary_edges(pa)
    eb = _boundary_edges(pb)
    ebox = [(min(a[0], b[0]), max(a[0], b[0]), min(a[1], b[1]), max(a[1], b[1]))
            for a, b in eb]
    grid = _Grid(ebox)
    for p, q in ea:
        box = (min(p[0], q[0]), max(p[0], q[0]), min(p[1], q[1]), max(p[1], q[1]))
        for k in grid.near(box):
            bk = ebox[k]
            if box[0] > bk[1] or bk[0] > box[1] or box[2] > bk[3] or bk[2] > box[3]:
                continue
            cx = _seg_cross_x(p, q, eb[k][0], eb[k][1])
            if cx is not None:
                xs.add(cx)
    xs = sorted(xs)
    if len(xs) < 2:
        return None

    mids = [(xs[i] + xs[i + 1]) / 2 for i in range(len(xs) - 1)]
    secs = [_section(pa, pb, ba, bb, m, _bracket(m)) for m in mids]
    breaks = []
    for i, x in enumerate(xs):
        left = secs[i - 1] if i > 0 else []
        right = secs[i] if i < len(secs) else []
        lm = mids[i - 1] if i > 0 else None
        rm = mids[i] if i < len(mids) else None
        sx = _section(pa, pb, ba, bb, x, _bracket(x))
        if _is_breakpoint(sx, left, right, x, lm, rm):
            breaks.append(x)
    if len(breaks) < 2:
        return None

    area = Fraction(0)
    probes = []
    width = 0.0
    for i in range(len(breaks) - 1):
        x0, x1 = breaks[i], breaks[i + 1]
        xm = (x0 + x1) / 2
        for lo, hi in _section(pa, pb, ba, bb, xm, _bracket(xm)):
            if hi <= lo:
                continue
            area += (x1 - x0) * (hi - lo)
            width = max(width, min(float(x1 - x0), float(hi - lo)))
            if len(probes) < PROBE_CAP:
                probes.append(unproject(key, frame, xm, (lo + hi) / 2))
    # An overlap that is not wider than one f32 step is the rounding of two edges that
    # meet. A mesh file holds f32 positions, so no render shows it.
    far = max(abs(x) for tris in (tris_a, tris_b) for t in tris for v in t for x in v)
    if width <= far * 2.0 ** -23:
        return None
    # The projection drops the dominant axis, so the projected area is the true
    # area scaled by |n̂[axis]| — undo that to name the area in world units.
    nz = abs(plane_normal(key)[frame[0]]) or 1.0
    return probes, float(area) / nz
