"""Exact arithmetic on the curve PIECES a Path value denotes.

A Path value MEANS its pieces (DECISIONS.md, "The language denotes the EXACT
curve — sampling is a realizer act"); `Path.pts` is a sample of them. This
module is the denotation-side reader: arc length, the arc-length parameter
`@ t`, and the extremes of a linear functional — all from the pieces, none from
the samples. `spec/aitna_operational_semantics.md` §3.7.1 ("Exact curve
arithmetic") is NORMATIVE for everything here, down to the arithmetic order;
`rust/aitna-core/src/curve.rs` implements the same text and must agree
bit-for-bit.

Three closed forms and one quadrature, which an ellipse and a cubic share:

  Line     L = |b − a|                                (`math.dist`)
  Arc      L = radius · |a1 − a0| for a circle (u, v orthonormal). An uneven
           scale makes an ellipse of it, whose u and v are not: quadrature
  QuadBez  L = the log/sqrt closed form below, with two exact degenerate
           branches selected by componentwise-zero predicates (no epsilon)
  Cubic    no closed form — composite Gauss-Legendre, 5 nodes per panel,
           `CUBIC_PANELS` panels, and a panel splits until its error is below
           `LENGTH_REL`. The 5-node constants are
           DERIVED from integer literals and `sqrt` (never transcribed), so
           the two front ends cannot drift on a pasted digit.

Pieces are LOCAL to the value; the transform above them stays an `Xf` wrapper
(`Evaluator._geo_path_pieces` returns `(pieces, mat)`). This module composes the
matrix at read time under one rule: **arc length is a similarity invariant up to
the scale factor**. A similarity scales every length by exactly `s` and leaves
every arc-length FRACTION unchanged, so `@ t` inverts in the piece's own frame
and only the resulting point and tangent go through the matrix. Under any other
matrix (an uneven scale, a shear) the fractions change, so `exact_read` puts the
matrix INTO the pieces first: every kind is closed under an affine map."""
from __future__ import annotations
import math
from .. import fmath

from . import geo as G

# --------------------------------------------------------------------------- #
#  Normative constants                                                        #
# --------------------------------------------------------------------------- #

# The panels of the composite Gauss-Legendre rule for the arc length of a Cubic, before a split.
CUBIC_PANELS = 24

# The same for an `Arc` that is an ellipse, over its whole span.
ELLIPSE_PANELS = 48

# The error that the arc length of one piece can have, as a part of that length, and the largest
# number of times that a panel is halved for it. The estimate for a panel is its difference to its
# two halves. A turn of a curve with the speed 0 needs about 20 splits.
LENGTH_REL = 1e-12
LENGTH_SPLITS = 40

# An `Arc` is a circle when `u` and `v` are orthonormal to this tolerance. It is larger than
# `SIMILARITY_REL`, so an arc under a similarity stays a circle.
CIRCLE_REL = 1e-8

# Safeguarded-Newton steps for the arc-length inversion inside ONE piece
# (an ellipse, QuadBez, Cubic; a Line and a circle invert in closed form). A step that leaves the bracket or divides by a zero derivative becomes a
# bisection step, so the iteration is total and deterministic. MEASURED over the
# same 107 cubics: the residual reaches the QUADRATURE floor by 6 steps and does
# not move after it, so 8 carries two steps of margin.
NEWTON_STEPS = 8

# Where a curve turns back, its speed is zero, and a Newton step from a residual that is only
# rounding goes far away. So at a speed and a residual below these parts of the length, the
# parameter is the answer.
TURN_SPEED = 1e-6
TURN_REST = 1e-15

# A matrix counts as a SIMILARITY when its three linear columns are equal in
# norm and pairwise orthogonal to this RELATIVE tolerance. This is a
# classification of a float matrix, so it cannot be tolerance-free; the constant
# is normative and both front ends use it.
SIMILARITY_REL = 1e-9

# The closed-path predicate, shared verbatim with `pathmath.sample_polyline`.
CLOSED_EPS = 1e-9


def _gl5():
    """The 5-node Gauss-Legendre rule on [−1, 1], as (nodes, weights) in a FIXED
    order: −outer, −inner, 0, +inner, +outer.

    Derived, not transcribed. Every value is a closed form over integer literals
    and `sqrt`, and IEEE-754 `sqrt` is correctly rounded, so Python and Rust
    compute bit-identical constants from the same expressions. A pasted 17-digit
    table cannot make that guarantee."""
    inner = math.sqrt(5.0 - 2.0 * math.sqrt(10.0 / 7.0)) / 3.0
    outer = math.sqrt(5.0 + 2.0 * math.sqrt(10.0 / 7.0)) / 3.0
    w_inner = (322.0 + 13.0 * math.sqrt(70.0)) / 900.0
    w_outer = (322.0 - 13.0 * math.sqrt(70.0)) / 900.0
    w_mid = 128.0 / 225.0
    return ((-outer, -inner, 0.0, inner, outer),
            (w_outer, w_inner, w_mid, w_inner, w_outer))


GL5_NODES, GL5_WEIGHTS = _gl5()


# --------------------------------------------------------------------------- #
#  Small vector helpers — the byte-pinned spellings                           #
# --------------------------------------------------------------------------- #

def _sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _norm3(v):
    """`math.hypot` — CPython's correctly-rounded `vector_norm`, mirrored in
    Rust by `vecnorm::vector_norm` (RESEARCH.md)."""
    return math.hypot(v[0], v[1], v[2])


def _unit(v):
    """The tangent normalization `pathmath.sample_polyline` uses, character for
    character: a COMPENSATED `sum()` of the squares (Python 3.12+), then `sqrt`,
    with a zero norm falling back to 1.0. Not `math.hypot` — the two differ in
    the last ULP and this spelling is the pinned one."""
    n = math.sqrt(sum(c * c for c in v)) or 1.0
    return (v[0] / n, v[1] / n, v[2] / n)


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


# --------------------------------------------------------------------------- #
#  Point / derivative on ONE piece                                            #
# --------------------------------------------------------------------------- #

def piece_start(pc):
    return piece_point(pc, 0.0)


def piece_end(pc):
    return piece_point(pc, 1.0)


def piece_point(pc, t):
    """p(t) on one piece, t ∈ [0, 1]. The arithmetic is the D2 sampler's
    (`test_eval.sample_piece`), INCLUDING the endpoint pinning: a Line, QuadBez
    or Cubic returns its stored endpoint at t = 0.0 / 1.0 rather than the
    rounding of its own polynomial there, so a piece ends ON the point it
    interpolates."""
    if isinstance(pc, G.Line):
        if t == 0.0:
            return tuple(pc.a)
        if t == 1.0:
            return tuple(pc.b)
        return tuple(pc.a[k] + (pc.b[k] - pc.a[k]) * t for k in range(3))
    if isinstance(pc, G.Arc):
        th = pc.a0 + (pc.a1 - pc.a0) * t
        co, si = fmath.cos(th), fmath.sin(th)
        return tuple(pc.center[k] + (pc.radius * co) * pc.u[k]
                     + (pc.radius * si) * pc.v[k] for k in range(3))
    if isinstance(pc, G.QuadBez):
        if t == 0.0:
            return tuple(pc.p0)
        if t == 1.0:
            return tuple(pc.p2)
        return tuple((1 - t) * (1 - t) * pc.p0[k] + 2 * (1 - t) * t * pc.p1[k]
                     + t * t * pc.p2[k] for k in range(3))
    if isinstance(pc, G.Cubic):
        if t == 0.0:
            return tuple(pc.c0)
        if t == 1.0:
            return tuple(pc.end)
        t2, t3 = t * t, t * t * t
        return tuple(pc.c0[k] + pc.c1[k] * t + pc.c2[k] * t2 + pc.c3[k] * t3
                     for k in range(3))
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def piece_deriv(pc, t):
    """dp/dt on one piece — NOT normalized (its magnitude is the speed the
    quadrature and the Newton inversion both read)."""
    if isinstance(pc, G.Line):
        return _sub(pc.b, pc.a)
    if isinstance(pc, G.Arc):
        dth = pc.a1 - pc.a0
        th = pc.a0 + dth * t
        co, si = fmath.cos(th), fmath.sin(th)
        k = pc.radius * dth
        return tuple((k * -si) * pc.u[i] + (k * co) * pc.v[i] for i in range(3))
    if isinstance(pc, G.QuadBez):
        # p′(t) = 2·(A + B·t),  A = p1 − p0,  B = p2 − 2·p1 + p0
        a = _sub(pc.p1, pc.p0)
        b = tuple(pc.p2[k] - 2 * pc.p1[k] + pc.p0[k] for k in range(3))
        return tuple(2 * (a[k] + b[k] * t) for k in range(3))
    if isinstance(pc, G.Cubic):
        return tuple(pc.c1[k] + 2 * pc.c2[k] * t + 3 * pc.c3[k] * t * t
                     for k in range(3))
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def turn_direction(pc, t):
    """The direction of a piece where its speed is zero: there the curve turns back, and
    p″ points along the way that it leaves. At t = 1 it is the way that it arrives.
    Not a unit vector, and zero when p″ is."""
    if isinstance(pc, G.Arc):
        w = _sub(pc.center, piece_point(pc, t))              # p″ = (a1 − a0)²·(c − p)
    elif isinstance(pc, G.QuadBez):
        w = tuple(pc.p2[k] - 2 * pc.p1[k] + pc.p0[k] for k in range(3))
    elif isinstance(pc, G.Cubic):
        w = tuple(pc.c2[k] + 3 * pc.c3[k] * t for k in range(3))
    else:
        w = (0.0, 0.0, 0.0)
    return tuple(-c for c in w) if t == 1.0 else w


# --------------------------------------------------------------------------- #
#  CANONICAL SAMPLING — the published consistency target                      #
# --------------------------------------------------------------------------- #
# A piece list denotes a curve, not a polyline. A backend that needs ONE agreed
# polyline — a wire reader posing a `travel` joint, a runtime port, a diff tool —
# samples it by the CANONICAL law of spec §3.7.1 ("Canonical sampling"), which
# this section implements. The law is normative; the constants below are its
# numbers. It is not a resolution knob: the realizer is free to tessellate at any
# resolution it likes (phase D5), and the canonical polyline stays what every
# reader agrees the curve reduces to.
#
# The counts are TODAY's minting constants, keyed on the piece alone so a reader
# with no source can reproduce them. Measured 2026-08-02 over the corpus
# (434 spine reads, 25 travel rails): the canonical polyline is bit-equal to the
# constructor's own `pts` in every case.

# One full turn — the predicate that separates a `circle`/disc rim (48) from an
# `arc`/sector rim (`pathmath.ARC_STEPS`). Both mint an `Arc`, so the ANGULAR
# SPAN is what a reader keys on. The test is EXACT equality against `2·math.pi`,
# not a tolerance: every full-turn minting site writes that literal.
_TAU = 2 * math.pi
FULL_TURN_SEG = 48        # `circle`, `disc` rim — the closed-ring constant
ARC_SEG = 24              # `arc`, `sector` rim — `pathmath.ARC_STEPS`'s twin
QUADBEZ_SEG = 8           # `elbow`'s fillet
CUBIC_SEG = 10            # one `catmull` span


def canonical_steps(pc):
    """The canonical sample count of ONE piece — a pure function of the piece."""
    if isinstance(pc, G.Line):
        return 1
    if isinstance(pc, G.Arc):
        return FULL_TURN_SEG if abs(pc.a1 - pc.a0) == _TAU else ARC_SEG
    if isinstance(pc, G.QuadBez):
        return QUADBEZ_SEG
    if isinstance(pc, G.Cubic):
        return CUBIC_SEG
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def sample_piece(pc, n):
    """The n+1 samples of ONE piece, at t = i/n for i in 0..n.

    The ARITHMETIC is normative, not just the values. `Arc` forms its angle as
    `a0 + (a1 − a0) * i / n` — the multiply BEFORE the divide — which is not
    bit-equal to `a0 + (a1 − a0) * (i/n)` in general. `Line`, `QuadBez` and
    `Cubic` PIN their endpoints: at i = 0 and i = n they return the stored point,
    never the rounding of their own polynomial there."""
    rng = range(n + 1)
    if isinstance(pc, G.Line):
        return [tuple(pc.a) if i == 0 else tuple(pc.b) if i == n else
                tuple(pc.a[k] + (pc.b[k] - pc.a[k]) * (i / n) for k in range(3))
                for i in rng]
    if isinstance(pc, G.Arc):
        out = []
        for i in rng:
            th = pc.a0 + (pc.a1 - pc.a0) * i / n
            co, si = fmath.cos(th), fmath.sin(th)
            out.append(tuple(pc.center[k] + (pc.radius * co) * pc.u[k]
                             + (pc.radius * si) * pc.v[k] for k in range(3)))
        return out
    if isinstance(pc, G.QuadBez):
        out = []
        for i in rng:
            if i == 0 or i == n:
                out.append(tuple(pc.p0) if i == 0 else tuple(pc.p2))
                continue
            t = i / n
            out.append(tuple((1 - t) * (1 - t) * pc.p0[k] + 2 * (1 - t) * t * pc.p1[k]
                             + t * t * pc.p2[k] for k in range(3)))
        return out
    if isinstance(pc, G.Cubic):
        out = []
        for i in rng:
            if i == 0 or i == n:
                out.append(tuple(pc.c0) if i == 0 else tuple(pc.end))
                continue
            t = i / n
            t2, t3 = t * t, t * t * t
            out.append(tuple(pc.c0[k] + pc.c1[k] * t + pc.c2[k] * t2 + pc.c3[k] * t3
                             for k in range(3)))
        return out
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def sample_pieces(pieces, steps=None):
    """The polyline a piece list denotes. `steps` is an int, or one count per
    piece; `None` takes the CANONICAL count of each piece.

    Each piece samples INCLUSIVELY at t = i/n, and every piece after the first
    DROPS its first sample — the junction belongs to the piece that ends there.
    Resolution is the SAMPLER's, never the piece's."""
    if steps is None:
        ns = [canonical_steps(p) for p in pieces]
    elif isinstance(steps, (list, tuple)):
        ns = list(steps)
    else:
        ns = [steps] * len(pieces)
    out = []
    for j, (pc, n) in enumerate(zip(pieces, ns)):
        s = sample_piece(pc, n)
        out.extend(s if j == 0 else s[1:])
    return out


# --------------------------------------------------------------------------- #
#  Baking a transform INTO the pieces                                         #
# --------------------------------------------------------------------------- #

def transform_pieces(pieces, mat):
    """The piece list in the READ frame — the pieces with `mat` applied.

    Every kind is closed under an affine map: a `Line`, `QuadBez` or `Cubic` is a
    polynomial and rides on its coefficients. Under a SIMILARITY an `Arc` keeps its
    orthonormal (û, v̂), and the scale moves into `radius`. Under any other map it is
    an ELLIPSE: `u` and `v` take the matrix and are then not orthonormal. The own
    parameter `t` of a piece means the same point before and after.

    The direction transform is the TRUE VECTOR law by hand (tip minus origin),
    matching `_geo_path_pts`'s point-by-point spelling, so a baked piece samples
    to the same bits the polyline had."""
    even = similarity_scale(mat) is not None
    o = mat.xform_point((0.0, 0.0, 0.0))

    def _dir(v):
        w = mat.xform_point(v)
        return (w[0] - o[0], w[1] - o[1], w[2] - o[2])

    out = []
    for pc in pieces:
        if isinstance(pc, G.Line):
            out.append(G.Line(mat.xform_point(pc.a), mat.xform_point(pc.b)))
        elif isinstance(pc, G.QuadBez):
            out.append(G.QuadBez(mat.xform_point(pc.p0), mat.xform_point(pc.p1),
                                 mat.xform_point(pc.p2)))
        elif isinstance(pc, G.Cubic):
            out.append(G.Cubic(mat.xform_point(pc.c0), _dir(pc.c1), _dir(pc.c2),
                               _dir(pc.c3), mat.xform_point(pc.end)))
        elif isinstance(pc, G.Arc):
            du, dv = _dir(pc.u), _dir(pc.v)
            su = _norm3(du) if even else 1.0
            out.append(G.Arc(mat.xform_point(pc.center), pc.radius * su,
                             pc.a0, pc.a1,
                             tuple(c / su for c in du),
                             tuple(c / su for c in dv)))
        else:
            raise TypeError(f"unknown piece kind {type(pc).__name__}")
    return out


def baked_pieces(got, pts):
    """The WORLD-frame piece list for a `(pieces, mat)` pair — what the wire
    carries. `pts` is the value's world polyline. It is the curve of a value that
    has no pieces, one `Line` per span."""
    if got is not None and got[0]:
        return transform_pieces(*got)
    if not pts or len(pts) < 2:
        return None
    return [G.Line(tuple(a), tuple(b)) for a, b in zip(pts, pts[1:])]


# --------------------------------------------------------------------------- #
#  Arc length of ONE piece                                                    #
# --------------------------------------------------------------------------- #

def piece_length(pc):
    """The piece's whole arc length — DEFINED as `piece_partial_length(pc, 1.0)`
    so the total and the partial can never disagree at the upper end."""
    return piece_partial_length(pc, 1.0)


def piece_partial_length(pc, t):
    """Arc length from the piece's start to parameter `t` ∈ [0, 1]."""
    if isinstance(pc, G.Line):
        return math.dist(pc.a, pc.b) * t
    if isinstance(pc, G.Arc):
        if not _is_circle(pc):
            return _speed_integral(pc, t, ELLIPSE_PANELS)
        return pc.radius * abs(pc.a1 - pc.a0) * t       # the speed is constant
    if isinstance(pc, G.QuadBez):
        return _quadbez_partial(pc, t)
    if isinstance(pc, G.Cubic):
        return _speed_integral(pc, t, CUBIC_PANELS)
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def _quadbez_partial(pc, t):
    """∫₀ᵗ |p′| for a quadratic Bézier, in CLOSED form.

    With A = p1 − p0 and B = p2 − 2·p1 + p0, p′(τ) = 2·(A + B·τ), so

        S(τ) = |A + B·τ|,  a = B·B,  b = A·B,  Δ = |A × B|² = a·c − b²

        ∫ 2·S dτ = (a·τ + b)·S(τ)/a + (Δ/(a·√a))·asinh((a·τ + b)/√Δ)

    Two degeneracies get EXACT componentwise-zero predicates, not an epsilon:

      B = 0            the control points are equally spaced on a line; the
                       speed 2·|A| is constant, so L(t) = 2·|A|·t.
      A × B = 0 (B ≠ 0) the controls are collinear: the curve lies ON a line and
                       S(τ) = √a·|τ − τ*| with τ* = −b/a. Monotone outside
                       (0, 1); a cusp inside it, where the two halves add."""
    a_v = _sub(pc.p1, pc.p0)
    b_v = tuple(pc.p2[k] - 2 * pc.p1[k] + pc.p0[k] for k in range(3))
    if b_v == (0.0, 0.0, 0.0):
        return 2.0 * _norm3(a_v) * t
    a = _dot(b_v, b_v)
    b = _dot(a_v, b_v)
    x_v = _cross(a_v, b_v)
    if x_v == (0.0, 0.0, 0.0):
        ra = math.sqrt(a)
        ts = -b / a
        s0, s1 = ra * abs(0.0 - ts), ra * abs(t - ts)
        if 0.0 < ts < t:
            return (s0 * s0 + s1 * s1) / ra
        return (s0 + s1) * t              # |s0² − s1²| / √a, and |s0 − s1| = √a·t
    d = _norm3(x_v)                       # √Δ = |A × B|
    ra = math.sqrt(a)

    def _s(tau):
        return _norm3((a_v[0] + b_v[0] * tau, a_v[1] + b_v[1] * tau,
                       a_v[2] + b_v[2] * tau))

    k = (d * d) / (a * ra)
    hi = (a * t + b) * _s(t) / a + k * math.asinh((a * t + b) / d)
    lo = b * _s(0.0) / a + k * math.asinh(b / d)
    return hi - lo


def _is_circle(pc):
    """Are the `u` and `v` of an `Arc` orthonormal? Else it is an ellipse."""
    return (abs(_dot(pc.u, pc.u) - 1.0) <= CIRCLE_REL
            and abs(_dot(pc.v, pc.v) - 1.0) <= CIRCLE_REL
            and abs(_dot(pc.u, pc.v)) <= CIRCLE_REL)


def _speed_integral(pc, t, k):
    """∫₀ᵗ |p′| for a power-basis cubic or an ellipse, by COMPOSITE Gauss-Legendre: 5 nodes on
    each of `k` equal panels of [0, t]. A panel whose two halves give another value than the panel
    is split, until the difference is below `LENGTH_REL` of the integral for each of the `k`
    panels. So a sharp turn, where the speed is almost zero, costs more and stays exact, and a
    panel that is good keeps its value. The terms are summed in the order of the curve by `sum()`
    — compensated in Python 3.12+, mirrored by `aitna_measure::sum` in Rust."""
    def rule(mid, half):
        return [half * w * _norm3(piece_deriv(pc, mid + half * xi)) for xi, w in zip(GL5_NODES, GL5_WEIGHTS)]

    half = t / (2.0 * k)
    todo = [(t * (2 * j + 1) / (2.0 * k), half) for j in range(k)]
    todo = [(mid, half, rule(mid, half), 0) for mid, half in todo]
    most = LENGTH_REL * sum(x for p in todo for x in p[2]) / k
    todo.reverse()
    terms = []
    while todo:
        mid, half, own, depth = todo.pop()
        h = 0.5 * half
        a, b = rule(mid - h, h), rule(mid + h, h)
        if depth == LENGTH_SPLITS or abs(sum(a + b) - sum(own)) <= most:
            terms += own
        else:
            todo += [(mid + h, h, b, depth + 1), (mid - h, h, a, depth + 1)]
    return sum(terms)


# --------------------------------------------------------------------------- #
#  Arc-length inversion inside ONE piece                                      #
# --------------------------------------------------------------------------- #

def piece_invert(pc, s, length):
    """The parameter t with `piece_partial_length(pc, t) == s`, for
    s ∈ [0, length].

    A Line and a circle travel at constant speed, so the inversion is the exact
    division s/length. An ellipse, a QuadBez and a Cubic use SAFEGUARDED NEWTON: a bracket
    [lo, hi] that starts at [0, 1] and never widens, at most `NEWTON_STEPS`
    steps, and a bisection step whenever the Newton candidate leaves the
    bracket or the speed is exactly zero. The first guess is the constant-speed
    one, s/length.

    The bracket test is NON-STRICT (`lo <= nt <= hi`) and that is load-bearing.
    Once Newton converges, f is exactly 0, so the next candidate EQUALS the
    current t — which the bracket update has just made an endpoint. A strict
    test rejects that candidate, bisects away from the answer, and the remaining
    fixed-count steps wander: measured, it turned a 1e-16 result into 2e-2. The
    non-strict test makes the converged point a FIXED POINT of the iteration, so
    running out the full step count costs nothing.
    A NaN candidate still fails the test and falls to bisection."""
    if length <= 0.0:
        return 0.0
    if isinstance(pc, G.Line) or (isinstance(pc, G.Arc) and _is_circle(pc)):
        return s / length
    lo, hi = 0.0, 1.0
    t = s / length
    for _ in range(NEWTON_STEPS):
        f = piece_partial_length(pc, t) - s
        if f > 0.0:
            hi = t
        else:
            lo = t
        d = _norm3(piece_deriv(pc, t))
        if d <= TURN_SPEED * length and abs(f) <= TURN_REST * length:
            return t
        nt = (t - f / d) if d > 0.0 else (0.5 * (lo + hi))
        if not (lo <= nt <= hi):
            nt = 0.5 * (lo + hi)
        if nt == t:                     # each later step gives this value again
            return t
        t = nt
    return t


# --------------------------------------------------------------------------- #
#  The carried transform                                                      #
# --------------------------------------------------------------------------- #

def similarity_scale(mat):
    """The uniform scale factor `s` of a similarity, or None when `mat` is not
    one (non-uniform scale or shear).

    A similarity is exactly the class under which arc length is well behaved:
    every length scales by `s`, so every arc-length FRACTION is invariant and
    `@ t` can invert in the piece's own frame. A reflection is a similarity —
    `mirror` keeps an arc an arc. An uneven scale is not: it takes a circle to
    an ellipse, whose speed is not constant.

    `s` is `|M·x̂|`, the SAME spelling `Chart.transformed` already uses, so an
    extent read here and an extent scaled there compose consistently."""
    m = mat.m
    c0 = (m[0], m[4], m[8])
    c1 = (m[1], m[5], m[9])
    c2 = (m[2], m[6], m[10])
    n0, n1, n2 = _norm3(c0), _norm3(c1), _norm3(c2)
    smax = max(n0, n1, n2)
    if smax == 0.0:
        return None
    if max(n0, n1, n2) - min(n0, n1, n2) > SIMILARITY_REL * smax:
        return None
    lim = SIMILARITY_REL * smax * smax
    if (abs(_dot(c0, c1)) > lim or abs(_dot(c0, c2)) > lim
            or abs(_dot(c1, c2)) > lim):
        return None
    return n0


def exact_read(got):
    """`(pieces, mat, s)` for a `(pieces, mat)` pair a consumer may read
    EXACTLY, or None for a value with no pieces (today the `sweep … along <rim>` rail
    bake, `evaluator.py::_call_sweep`). Its consumer then reads the sampled polyline.

    `s` is the similarity factor of `mat`: every length scales by it. Under any other
    matrix the pieces take the matrix themselves, and `mat` is then the identity. The
    own parameter of each piece stays the same, so a caller can use it with the pieces
    that it passed."""
    if not got:
        return None
    pieces, mat = got
    if not pieces:
        return None
    s = similarity_scale(mat)
    if s is None:
        return (transform_pieces(pieces, mat), G.Mat4(), 1.0)
    return (pieces, mat, s)


# --------------------------------------------------------------------------- #
#  Whole-path reads                                                           #
# --------------------------------------------------------------------------- #

def piece_lengths(pieces, s):
    """Per-piece arc length in the READ frame, for the `(pieces, _, s)` of `exact_read`."""
    return [piece_length(p) * s for p in pieces]


def path_length(got):
    """The exact arc length of a piece list under its carried transform, or None
    if the read is refused. Summed in piece order by `sum()`."""
    rd = exact_read(got)
    if rd is None:
        return None
    return sum(piece_lengths(rd[0], rd[2]))


class PathRead:
    """One path that a caller reads at many arc-length fractions: the exact curve, and
    the lengths that each read needs. `PathRead.of(got)` is None when the read is refused."""

    def __init__(self, pieces, mat, s):
        self.pieces, self.mat, self.s = pieces, mat, s
        self.lens = piece_lengths(pieces, s)
        self.total = sum(self.lens)
        # the closed test is on the READ-frame (transformed) endpoints, exactly where
        # `sample_polyline` takes it: `CLOSED_EPS` is an ABSOLUTE distance, so a
        # scaled-down path would read as closed in its own frame and not in the
        # world, and the two front ends must pick the same branch.
        self.closed = math.dist(mat.xform_point(piece_start(pieces[0])),
                                mat.xform_point(piece_end(pieces[-1]))) < CLOSED_EPS

    @classmethod
    def of(cls, got):
        rd = exact_read(got)
        return None if rd is None else cls(*rd)

    @classmethod
    def rail(cls, pieces):
        """The rail of a `travel` joint, whose pieces are in the frame of the joint."""
        return cls.of((pieces, G.Mat4())) if pieces else None

    def at(self, t):
        """(point, unit tangent) at arc-length fraction `t`."""
        s = self.s
        t = (t % 1.0) if self.closed else max(0.0, min(1.0, t))
        target = t * self.total
        acc = 0.0
        for pc, li in zip(self.pieces, self.lens):
            if acc + li >= target:
                # invert in the piece's OWN frame: a similarity leaves every
                # arc-length fraction unchanged, so only the target scales back.
                return _posed(pc, piece_invert(pc, (target - acc) / s, li / s), self.mat)
            acc += li
        return _posed(self.pieces[-1], 1.0, self.mat)


def path_sample_at(got, t):
    """(point, unit tangent) at arc-length fraction `t` — the exact `@ t`, and the pose
    of a `travel` joint (opsem §5).

    Structurally the same walk as `pathmath.sample_polyline`, with pieces where
    it had segments: a CLOSED path wraps `t`, an open one clamps; the walk takes
    the FIRST piece whose accumulated length reaches the target. Returns None
    when the read is refused (the caller falls back to the polyline)."""
    rd = PathRead.of(got)
    return None if rd is None else rd.at(t)


# A part of a piece that is shorter than this part of the whole path is no piece: a limit at a
# corner is there only to the last bits.
SLIVER_REL = 1e-12


def sub_piece(pc, t0, t1):
    """The part of one piece from `t0` to `t1`, as a piece with its own [0, 1]."""
    if t0 == 0.0 and t1 == 1.0:
        return pc
    p, q = piece_point(pc, t0), piece_point(pc, t1)
    if isinstance(pc, G.Line):
        return G.Line(p, q)
    if isinstance(pc, G.Arc):
        d = pc.a1 - pc.a0
        return G.Arc(pc.center, pc.radius, pc.a0 + d * t0,
                     pc.a1 if t1 == 1.0 else pc.a0 + d * t1, pc.u, pc.v)
    if isinstance(pc, G.QuadBez):
        w0, w1, w2 = (1.0 - t0) * (1.0 - t1), (1.0 - t0) * t1 + t0 * (1.0 - t1), t0 * t1
        return G.QuadBez(p, tuple(w0 * pc.p0[k] + w1 * pc.p1[k] + w2 * pc.p2[k]
                                  for k in range(3)), q)
    h = t1 - t0
    d = piece_deriv(pc, t0)
    return G.Cubic(p, tuple(h * d[k] for k in range(3)),
                   tuple(h * h * (pc.c2[k] + 3.0 * pc.c3[k] * t0) for k in range(3)),
                   tuple(h * h * h * pc.c3[k] for k in range(3)), q)


def sub_pieces(got, lo, hi):
    """The pieces of `path @ lo..hi` in the READ frame, for `0 <= lo < hi <= 1`: the curve between
    two arc-length fractions. None when the read is refused."""
    rd = PathRead.of(got)
    if rd is None:
        return None
    s, out, acc = rd.s, [], 0.0
    a, b, least = lo * rd.total, hi * rd.total, SLIVER_REL * rd.total
    for pc, li in zip(rd.pieces, rd.lens):
        end = acc + li
        if min(b, end) - max(a, acc) > least:
            u0 = 0.0 if a <= acc else piece_invert(pc, (a - acc) / s, li / s)
            u1 = 1.0 if hi == 1.0 or b >= end else piece_invert(pc, (b - acc) / s, li / s)
            out.append(sub_piece(pc, u0, u1))
        acc = end
    return transform_pieces(out, rd.mat)


def _posed(pc, u, mat):
    p = mat.xform_point(piece_point(pc, u))
    d = mat.xform_dir(piece_deriv(pc, u), "vector")
    if d == (0.0, 0.0, 0.0):
        d = mat.xform_dir(turn_direction(pc, u), "vector")
        if d == (0.0, 0.0, 0.0):
            d = (0.0, 0.0, 1.0)
    return (tuple(p), _unit(d))


# --------------------------------------------------------------------------- #
#  Exact extremes of a LINEAR functional                                      #
# --------------------------------------------------------------------------- #

def pullback(mat, n):
    """(n_local, offset) with `n·(mat·p) == n_local·p + offset` for every p.

    A linear functional pulls back through an affine map by the TRANSPOSE of the
    linear part — not by the covector law, which carries the extra 1/det factor
    and the inverse. Doing the pullback once lets every piece kind read its
    extremes in its own frame, where the closed forms live."""
    m = mat.m
    n_local = tuple(sum(m[j * 4 + i] * n[j] for j in range(3)) for i in range(3))
    offset = n[0] * m[3] + n[1] * m[7] + n[2] * m[11]
    return n_local, offset


def piece_linear_range(pc, n, offset=0.0):
    """(min, max) of the linear functional f(p) = n·p + offset over ONE piece,
    with `n` already in the piece's OWN frame (see `pullback`) — exactly.

    Every extent this phase reads is of this form: a revolve meridian's radius
    is `n = the profile half-plane's radial direction`, its height is `n = ẑ`.
    The functional composed with the piece is a trigonometric polynomial (Arc)
    or an ordinary polynomial of degree ≤ 3 (the rest), so its stationary points
    are the roots of a closed form — no sampling, no scan."""
    def f(t):
        return _dot(n, piece_point(pc, t)) + offset

    vals = [f(t) for t in [0.0, 1.0] + piece_stationary(pc, n)]
    return (min(vals), max(vals))


def piece_stationary(pc, n):
    """The `t` inside `(0, 1)` where `n·p(t)` is stationary."""
    cands = []
    if isinstance(pc, G.Arc):
        # f(θ) = n·c + radius·((n·u)·cos θ + (n·v)·sin θ) = C + R·cos(θ − φ)
        cu = pc.radius * _dot(n, pc.u)
        cv = pc.radius * _dot(n, pc.v)
        if not (cu == 0.0 and cv == 0.0):
            phi = fmath.atan2(cv, cu)
            span = pc.a1 - pc.a0
            if span != 0.0:
                # each turn that the piece has. More than eight turns only repeat the points
                turn = 2.0 * math.pi
                first = math.floor((min(pc.a0, pc.a1) - phi) / turn) - 1
                last = min(math.ceil((max(pc.a0, pc.a1) - phi) / turn), first + 9)
                for kk in range(first, last + 1):
                    for base in (phi, phi + math.pi):
                        th = base + kk * 2.0 * math.pi
                        tt = (th - pc.a0) / span
                        if 0.0 < tt < 1.0:
                            cands.append(tt)
    elif isinstance(pc, G.QuadBez):
        # f(t) is quadratic: f′(t) = 2·(A·n + (B·n)·t)
        a = _dot(n, _sub(pc.p1, pc.p0))
        b = _dot(n, tuple(pc.p2[k] - 2 * pc.p1[k] + pc.p0[k] for k in range(3)))
        if b != 0.0:
            tt = -a / b
            if 0.0 < tt < 1.0:
                cands.append(tt)
    elif isinstance(pc, G.Cubic):
        # f′(t) = (n·c1) + 2·(n·c2)·t + 3·(n·c3)·t²
        c1 = _dot(n, pc.c1)
        c2 = 2.0 * _dot(n, pc.c2)
        c3 = 3.0 * _dot(n, pc.c3)
        cands.extend(_quadratic_roots_in_unit(c3, c2, c1))
    return cands


def _quadratic_roots_in_unit(a, b, c):
    """Roots of a·t² + b·t + c that lie strictly inside (0, 1), in a fixed
    order. A zero leading coefficient degrades to the linear case exactly."""
    out = []
    if a == 0.0:
        if b != 0.0:
            out.append(-c / b)
    else:
        disc = b * b - 4.0 * a * c
        if disc >= 0.0:
            sq = math.sqrt(disc)
            # the numerically stable pair (avoids cancellation on one root)
            q = -0.5 * (b + math.copysign(sq, b)) if b != 0.0 else -0.5 * sq
            if q != 0.0:
                out.append(q / a)
                out.append(c / q)
            else:
                out.append(0.0)
    return [t for t in out if 0.0 < t < 1.0]


def path_linear_range(got, n):
    """(min, max) of n·p over a whole piece list under its carried transform, or
    None if the read is refused."""
    rd = exact_read(got)
    if rd is None:
        return None
    pieces, mat, _s = rd
    n_local, offset = pullback(mat, n)
    lo = hi = None
    for pc in pieces:
        a, b = piece_linear_range(pc, n_local, offset)
        lo = a if lo is None else min(lo, a)
        hi = b if hi is None else max(hi, b)
    return None if lo is None else (lo, hi)
