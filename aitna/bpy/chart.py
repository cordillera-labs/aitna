"""Surface charts for placement (opsem §3.8).

A `Surface` value is a 2-parameter placement domain.  `surface_chart(ev, geo)`
returns a `Chart` for it: a map χ_S : [0,1]² → Frame (origin + outward normal +
in-surface tangent basis), the extent `(E_u, E_v)`, and the two build-time
properties that decide the spacing regime — `metric` (the developed pattern is a
constant-extent rectangle ⇒ `gap:` legal) and `simply` (no hole under the chart).
`charted` is the derived structural predicate: a single bounded patch whose (u,v)
is fixed by the construction (flat winding / local axis, or the ruled (p₁,p₂)).

The chart is computed in pure Python off the Geo IR — the same "build-time"
phase that measures coplanarity — so a non-metric `gap:` or an uncharted host is
caught here (the evaluator raises the spec's E-CAP), not silently mis-placed.

`χ_S` is reused by `surf @ (u,v)` (a single seated Frame) and by `C … on S`
(a whole FrameSet laid in chart coords then pushed through χ_S).
"""
import math
from .. import fmath
from .. import pathmath as _pathmath
from . import geo as G
from . import curve as _curve
from . import loft as _loft
from . import net as _net
from . import shade as _shade
from .. import vocab
from .. import frame_law as _frame_law

TAU = 2 * math.pi

# How far off its plane a revolve profile may sit and still be read as a
# MERIDIAN (see `_meridian_exact`). Relative to the profile's own radial extent.
MERIDIAN_PLANARITY_REL = 1e-9

# --- per-axis parameter-domain topology (opsem §3.8) --------------------------
# Each chart axis is one of: a bounded interval, a periodic circle (u wraps a
# cylinder/full revolve/closed rail; v wraps a closed meridian → a torus), or an
# interval degenerate at both ends (a sphere's poles). Classification maps 1:1 to
# the single-chart surfaces (disk / cylinder / torus / sphere); it is what the
# overflow lint reads to decide "off the face" vs "re-enters at the seam".
DOMAIN_BOUNDED = "bounded"
DOMAIN_PERIODIC = "periodic"
DOMAIN_POLES = "poles"


# --- tier-1 analytic seat hosts (seating plan §D.3 / §F.9) -------------------
# `Chart.seat` names the HOST PRIMITIVE the chart lies on, when that primitive is
# one of the four tier-1 quadrics the seat-inset law has a closed form for. It is
# NOT `metric` and it is not a property of the chart: a cone is `metric=False`
# and still tier 1, because `g` casts a ray and never divides a length by `E_u`
# (§F.9). `None` means "no closed-form inset" — the consumer falls back to
# origin-at-frame (§E).
#
#   ("plane",)                     g ≡ 0
#   ("cylinder", R, sigma)         R = the wall radius
#   ("sphere", R, sigma)           R = the sphere radius
#   ("cone", r0, dr, h, sigma)     r0 = the radius at v=0, dr = r1 − r0
#
# `sigma` is +1.0 where the host curves AWAY from the mounted face (an outward
# wall) and −1.0 where it curves around it (a bore, `facing:inward`).
#
# TIER 2 (opsem §5.4) adds ONE more shape, a general `revolve` host:
#
#   ("revolve", pieces, sigma, v0, v1)
#
# `pieces` is the profile's EXACT baked piece list — the meridian, because the
# axial-plane gate makes r = x and z = z with no arithmetic — and `(v0, v1)` is
# the chart's v axis as an arc-length FRACTION window of the whole meridian.
SEAT_PLANE = ("plane",)

# Bisection steps inside ONE isolated bracket of a SMOOTH candidate piece
# (opsem §5.4). A spec constant, not a tolerance: 64 halvings with no early exit
# and no epsilon, so the root lands within `(hi − lo)·2⁻⁶⁴` of its bracket. The
# derivative chain supplies the brackets, and their count is bounded by the
# degree of the residual polynomial, so the whole read is a fixed-count, pure
# function of the source — which is what separates it from the numeric geodesic
# the seating plan refused.
SEAT_BISECT_STEPS = 64


def _closed_loop(pts, eps=1e-6):
    """A point chain whose first ≈ last point closes → that axis is periodic."""
    return len(pts) >= 3 and math.dist(pts[0], pts[-1]) < eps


# ---- tiny vec3 helpers (chart math is world-space float tuples) -------------
def _add(a, b): return (a[0] + b[0], a[1] + b[1], a[2] + b[2])
def _sub(a, b): return (a[0] - b[0], a[1] - b[1], a[2] - b[2])
def _mul(a, s): return (a[0] * s, a[1] * s, a[2] * s)
def _dot(a, b): return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])
def _len(a): return math.sqrt(_dot(a, a))
def _norm(a):
    l = _len(a) or 1.0
    return (a[0] / l, a[1] / l, a[2] / l)


def _xform_dir(mat, d):
    """A direction through a Mat4 (drop translation): xf(d) − xf(0)."""
    o = mat.xform_point((0.0, 0.0, 0.0))
    return _sub(mat.xform_point(d), o)


class Chart:
    """χ_S plus its placement metadata.  `sample(u,v)` → (origin, n̂, t̂_u, t̂_v)."""
    bends = None        # how a swept tube bends (`Bends`), or the facets of a loft (`Wall`), for a sticker
    window = None       # of a part of a tube: `(whole, u0, u1, v0, v1)`, for `sticker_chart`
    anchor = None       # `(u, v)` on the face, for the chart of a sticker (`sticker_chart`)

    def __init__(self, sample, E_u, E_v, *, charted=True, reason="",
                 metric=True, metric_reason="", simply=True, contains=None,
                 domain_u=DOMAIN_BOUNDED, domain_v=DOMAIN_BOUNDED,
                 flat=False, seat=None, seat_reason="", rail=None):
        self._sample = sample
        # `rail` — of a ribbon: (the v of each rail point, exact length / walked length)
        self.rail = rail
        self.E_u = E_u
        self.E_v = E_v
        # `flat` — the chart's image is a plane. A seating face must be flat for
        # the seat-inset law to read its extent as a rectangle in one tangent
        # plane (opsem §5, seat inset). An affine map preserves it, so
        # `transformed` carries it through unchanged.
        self.flat = flat
        # `seat` — the tier-1 analytic host descriptor, or None. See the module
        # header constants.
        self.seat = seat
        # `seat_reason` — WHY `seat` is None, when the decline is nameable at
        # mint time (a `revolve` that fails the axial-plane gate). Empty when
        # the host kind never attempts a seat descriptor at all — the W-SEAT-
        # APPROX lint (evaluator.py `_seat_inset`) falls back to a generic
        # reason there (DECISIONS.md, "§F.1 closed").
        self.seat_reason = seat_reason
        self.charted = charted
        self.reason = reason            # why ¬charted (for the E-CAP hint)
        self.metric = metric
        self.metric_reason = metric_reason
        self.simply = simply
        self._contains = contains
        # Per-axis parameter-domain topology. A PERIODIC axis wraps (θ around a
        # cylinder/cone/sphere/full revolve/closed rail; or v around a closed
        # meridian → a torus): a coord outside [0,1] there is NOT off the surface,
        # it re-enters at the seam, so the overflow lint wraps before testing.
        self.domain_u = domain_u
        self.domain_v = domain_v

    @property
    def periodic_u(self):               # back-compat read for external callers
        return self.domain_u == DOMAIN_PERIODIC

    @property
    def periodic_v(self):
        return self.domain_v == DOMAIN_PERIODIC

    def sample(self, u, v):
        # a PERIODIC axis wraps at the seam — fold the coordinate into [0,1) before
        # sampling so a layout that runs symmetrically about its anchor (u∈[-x,+x], as
        # a centered `linear` does) or past the end re-enters the ring instead of
        # piling up at u=0. (The overflow lint already wraps periodic coords to test
        # containment; placement must wrap the SAME way.)
        if self.domain_u == DOMAIN_PERIODIC:
            u = u - math.floor(u)
        if self.domain_v == DOMAIN_PERIODIC:
            v = v - math.floor(v)
        return self._sample(u, v)

    def _stretch(self, mat, s):
        """`(su, sv, even)`: how much `mat`, which is no similarity, lengthens the steps along u
        and along v (AF-503). Not `even`: the factor is not the same all over the surface, so a
        length has no one step there. A ribbon measures its own lines, so its v is exempt."""
        if not self.metric:
            return s, s, True
        at = [self._sample((i + 0.5) / 13, (j + 0.5) / 5) for i in range(13) for j in range(5)]
        us, vs = [[_len(_xform_dir(mat, f[k])) for f in at] for k in (2, 3)]
        even = all(max(fs) - min(fs) <= 1e-9 * max(fs)
                   for fs in ([us] if self.rail is not None else [us, vs]))
        return us[0] or 1.0, vs[0] or 1.0, even

    def line_at(self, u):
        """The line `v -> sample(u, v)` of a ribbon, where its lengths are not those of `E_v`:
        a ribbon that bends in its own plane is longer on the outside of the bend. Else None."""
        if self.rail is None:
            return None
        knots, exact = self.rail
        pts = [self._sample(u, v)[0] for v in knots]
        acc = [0.0]
        for a, b in zip(pts, pts[1:]):
            acc.append(acc[-1] + math.dist(a, b) * exact)
        if all(abs(s - v * self.E_v) <= 1e-9 * self.E_v for v, s in zip(knots, acc)):
            return None
        return Line(knots, acc)

    def contains(self, u, v):
        if self._contains is not None:
            return self._contains(u, v)
        return -1e-9 <= u <= 1 + 1e-9 and -1e-9 <= v <= 1 + 1e-9

    def transformed(self, mat):
        """Push the whole chart through a Mat4 (an `Xf` wrapper on the surface).
        Each frame component by its transformation law (opsem §3.2.1): the
        NORMAL is a covector (plain transport tilts it off the surface under
        non-uniform scale — a squashed sphere's normals must steepen), the
        u-tangent lies IN the surface (true vector), and t_v is RE-DERIVED
        (n × t_u, the construction invariant a few lines below) so the basis
        stays right-handed and orthogonal even when `mat` reflects — a
        transported t_v would hand mounting a left-handed frame."""
        s = _len(_xform_dir(mat, (1.0, 0.0, 0.0))) or 1.0
        inner = self._sample
        su, sv, even = (s, s, True) if _is_similarity(mat) else self._stretch(mat, s)

        def smp(u, v):
            o, n, tu, tv = inner(u, v)
            n2 = _norm(mat.xform_dir(n, "covector"))
            tu2 = _norm(mat.xform_dir(tu, "vector"))
            return (mat.xform_point(o), n2, tu2, _norm(_cross(n2, tu2)))
        out = Chart(smp, self.E_u * su, self.E_v * sv, charted=self.charted,
                     reason=self.reason, metric=self.metric and even,
                     metric_reason=self.metric_reason if even else STRETCHED, simply=self.simply,
                     contains=self._contains,
                     domain_u=self.domain_u, domain_v=self.domain_v,
                     flat=self.flat, seat=seat_scaled(self.seat, su),
                     seat_reason=self.seat_reason, rail=self.rail)
        out.bends = self.bends and self.bends.transformed(mat, s)
        out.window = self.window and (self.window[0].transformed(mat), *self.window[1:])
        return out


def seat_scaled(seat, s):
    """The tier-1 host descriptor under a uniform scale `s` — the SAME factor
    `Chart.transformed` applies to `E_u`/`E_v`. `g` is homogeneous of degree 1
    in the host lengths and the face offsets, so scaling the lengths scales the
    inset (opsem §5, seat inset)."""
    if seat is None or seat[0] == "plane":
        return seat
    if seat[0] == "cylinder" or seat[0] == "sphere":
        return (seat[0], seat[1] * s, seat[2])
    if seat[0] == "cone":
        return ("cone", seat[1] * s, seat[2] * s, seat[3] * s, seat[4])
    if seat[0] == "revolve":
        # every stored coefficient scales; `û`/`v̂` are unit and do not, and an
        # arc-length FRACTION is scale-invariant (opsem §5.4).
        return ("revolve", [_piece_scaled(p, s) for p in seat[1]],
                seat[2], seat[3], seat[4])
    return None


def _piece_scaled(pc, s):
    """One meridian piece under a uniform scale `s`."""
    if isinstance(pc, G.Line):
        return G.Line(_mul(pc.a, s), _mul(pc.b, s))
    if isinstance(pc, G.Arc):
        return G.Arc(_mul(pc.center, s), pc.radius * s, pc.a0, pc.a1, pc.u, pc.v)
    if isinstance(pc, G.QuadBez):
        return G.QuadBez(_mul(pc.p0, s), _mul(pc.p1, s), _mul(pc.p2, s))
    if isinstance(pc, G.Cubic):
        return G.Cubic(_mul(pc.c0, s), _mul(pc.c1, s), _mul(pc.c2, s),
                       _mul(pc.c3, s), _mul(pc.end, s))
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def seat_g(seat, v, x, y):
    """§D.1's `g` at ONE boundary point of the seating face, in closed form.

    `(x, y)` is the boundary point's offset from the contact point, in the host
    chart's own tangent basis `(t̂_u, t̂_v)` at the contact; `v` is the contact's
    chart v (the cone's radius varies along it). The return is the signed
    distance from that point to the host along `−n̂`: positive where the point
    stands off the host, negative where it is inside the material.

    `None` means the ray along `−n̂` does not meet the host — W2's overhang. The
    test is the sign of the discriminant, so it is exact and takes no epsilon.
    """
    kind = seat[0]
    if kind == "plane":
        return 0.0
    if kind == "cylinder":
        R, sg = seat[1], seat[2]
        d = R * R - x * x
        if d < 0.0:
            return None
        return sg * (R - math.sqrt(d))
    if kind == "sphere":
        R, sg = seat[1], seat[2]
        d = R * R - (x * x + y * y)
        if d < 0.0:
            return None
        return sg * (R - math.sqrt(d))
    if kind == "cone":
        r0, dr, h, sg = seat[1], seat[2], seat[3], seat[4]
        if h == 0.0:
            return None
        L = math.sqrt(h * h + dr * dr)
        A = (r0 + dr * v) + y * dr / L
        a = (h * h - dr * dr) / (h * h)
        b = A * L / h
        if a == 0.0:
            if b == 0.0:
                return None
            return sg * (x * x / (2.0 * b))
        D = b * b - a * (x * x)
        if D < 0.0:
            return None
        return sg * ((b - math.sqrt(D)) / a)
    return None


def seat_inset(seat, v, w_u, w_v, e_uu, e_vu, e_uv, e_vv, report=None):
    """§D.1's `inset = max(0, max over p ∈ ∂F of g(p))`, evaluated at the four
    corners of the seating rectangle `F` (opsem §5, seat inset — `g` is convex
    on a tier-1 host, so a rectangle's max sits on a corner).

    `(w_u, w_v)` are `F`'s half-extents in its own tangent basis. The four
    `(e_··)` are the components of the target frame's `right`/`up` in the host
    chart's `(t̂_u, t̂_v)`; they carry `roll:`/`flip` and a layout's own in-plane
    turn. A corner whose ray misses the host is dropped (W2); when every corner
    misses, the inset is 0 and the body seats origin-at-frame (§E).

    A TIER-2 `revolve` host (opsem §5.4) solves the contact, the window and the
    convex-monotone gate ONCE, then reads the same four corners through the same
    loop — so tier 1 keeps its bytes and the corner rule is single-sourced.

    `report` — an optional list. When a DECLINE drops the inset to 0 (tier 2's
    window/gate, or W2), this appends one sentence naming why (I-SEAT-APPROX,
    DECISIONS.md "§F.1 closed"). A legitimate zero inset (a `plane` host, or a
    rectangle that sits flush) never appends — `report` names only a DECLINE,
    never a computed value. Passing `report` never changes the returned float."""
    ctx = None
    if seat[0] == "revolve":
        ctx = _revolve_ctx(seat, v, w_u + w_v, report=report)
        if ctx is None:
            return 0.0
    best = None
    for su in (-1.0, 1.0):
        for sv in (-1.0, 1.0):
            X = su * w_u
            Y = -(sv * w_v)                 # the mate negates the port's `up`
            x = X * e_uu + Y * e_vu
            y = X * e_uv + Y * e_vv
            g = _revolve_g(ctx, x, y) if ctx is not None else seat_g(seat, v, x, y)
            if g is None:
                continue
            if best is None or g > best:
                best = g
    if best is None:
        if report is not None:
            report.append("every corner of the seating face overhangs the "
                          "host (W2)")
        return 0.0
    if not (best > 0.0):
        return 0.0
    return best


# --------------------------------------------------------------------------- #
#  Tier 2 — a general `revolve` host (opsem §5.4)                              #
# --------------------------------------------------------------------------- #
# The meridian is the profile's EXACT pieces, never `_meridian_pts`' samples: a
# seat that bound to the sampled polyline would move under a render-quality knob
# (D5). The axial-plane gate is what makes the piece list a meridian — inside
# the +x half of the xz plane the map to (r, z) is the identity on x, so every
# piece KIND survives it. Off that plane a Line maps to a hyperbola and no kind
# holds one.

def _revolve_ctx(seat, v, W, report=None):
    """The per-seat tier-2 context: the contact, the ray, and the gated
    candidate list — or None when the seat declines to §E.

    `W = w_u + w_v` bounds the corner's meridian offset for EVERY roll of the
    seat, so the window it cuts cannot lose a corner's hit.

    `report` — see `seat_inset`: an optional list a decline appends its reason
    to (I-SEAT-APPROX)."""
    pieces, sigma, v0, v1 = seat[1], seat[2], seat[3], seat[4]
    lens = [_curve.piece_length(p) for p in pieces]
    L = sum(lens)
    if not (L > 0.0):
        if report is not None:
            report.append("the seat window is empty")
        return None
    f = v0 + v * (v1 - v0)
    f = 0.0 if f < 0.0 else (1.0 if f > 1.0 else f)
    sc = f * L
    # the contact walk — spec §3.7.1's `@ t` walk, with pieces
    i_c, t_c, acc = len(pieces) - 1, 1.0, 0.0
    for i, li in enumerate(lens):
        if acc + li >= sc:
            i_c, t_c = i, _curve.piece_invert(pieces[i], sc - acc, li)
            break
        acc += li
    P = _curve.piece_point(pieces[i_c], t_c)
    D = _curve.piece_deriv(pieces[i_c], t_c)
    T = _norm((D[0], 0.0, D[2]))
    t_r, t_z = T[0], T[2]
    dX = -sigma * t_z
    dZ = sigma * t_r
    s_lo, s_hi = sc - W, sc + W
    cands = []
    base = 0.0
    for i, li in enumerate(lens):
        if li > 0.0 and base + li >= s_lo and base <= s_hi:
            a = _curve.piece_invert(pieces[i], min(li, max(0.0, s_lo - base)), li)
            b = _curve.piece_invert(pieces[i], min(li, max(0.0, s_hi - base)), li)
            if b > a:
                cands.append((i, pieces[i], a, b))
        base += li
    if not cands:
        if report is not None:
            report.append("the seat window is empty")
        return None
    if not _revolve_gate(cands):
        if report is not None:
            report.append("the seat window fails the convex-monotone gate — "
                          "a kink or inflection sits under the seating face")
        return None
    return (sigma, i_c, t_c, P[0], P[2], t_r, t_z, dX, dZ, cands)


def _revolve_gate(cands):
    """The convex-monotone window test (opsem §5.4), on exact derivatives.

    Monotone alone does NOT keep `g` convex over `F` — a kink or an inflection
    under an edge can beat all four corners — so the gate also demands that
    every piece, and every junction the window covers, turns ONE way. The test
    is conservative: an undecided sign declines to §E, never a wrong inset."""
    rs = 0
    ts = 0
    for _i, pc, a, b in cands:
        sr = _mono_sign(pc, a, b)
        st = _turn_sign(pc, a, b)
        if sr is None or st is None:
            return False
        if sr != 0:
            if rs != 0 and rs != sr:
                return False
            rs = sr
        if st != 0:
            if ts != 0 and ts != st:
                return False
            ts = st
    for k in range(len(cands) - 1):
        i1, p1, _a1, b1 = cands[k]
        i2, p2, a2, _b2 = cands[k + 1]
        if i2 != i1 + 1 or b1 != 1.0 or a2 != 0.0:
            continue
        d1 = _curve.piece_deriv(p1, 1.0)
        d2 = _curve.piece_deriv(p2, 0.0)
        cr = d1[0] * d2[2] - d1[2] * d2[0]
        st = 1 if cr > 0.0 else (-1 if cr < 0.0 else 0)
        if st != 0:
            if ts != 0 and ts != st:
                return False
            ts = st
    return True


def _mono_sign(pc, a, b):
    """The sign class of `r′(t)` over `[a, b]`: +1, −1, 0 (constant radius), or
    None when the test cannot decide."""
    if isinstance(pc, G.Line):
        d = pc.b[0] - pc.a[0]
        return 1 if d > 0.0 else (-1 if d < 0.0 else 0)
    if isinstance(pc, G.Arc):
        # r′ ∝ radius·(a1 − a0)·(−sin θ·u_x + cos θ·v_x). Its zeros are π apart,
        # so a bracket shorter than π holds at most one — two ends of one sign
        # then prove no zero inside.
        span = pc.a1 - pc.a0
        if abs(span * (b - a)) >= math.pi:
            return None
        e = []
        for t in (a, b):
            th = pc.a0 + span * t
            e.append(-fmath.sin(th) * pc.u[0] + fmath.cos(th) * pc.v[0])
        k = span * pc.radius
        s0 = 1 if e[0] * k > 0.0 else (-1 if e[0] * k < 0.0 else 0)
        s1 = 1 if e[1] * k > 0.0 else (-1 if e[1] * k < 0.0 else 0)
        if s0 == 0 and s1 == 0:
            return 0
        return s0 if s0 == s1 else None
    if isinstance(pc, G.QuadBez):
        # r′(t) = 2·(A_x + B_x·t)
        ax = pc.p1[0] - pc.p0[0]
        bx = pc.p2[0] - 2 * pc.p1[0] + pc.p0[0]
        return _poly_sign((2.0 * ax, 2.0 * bx), a, b)
    if isinstance(pc, G.Cubic):
        return _poly_sign((pc.c1[0], 2.0 * pc.c2[0], 3.0 * pc.c3[0]), a, b)
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def _turn_sign(pc, a, b):
    """The sign class of `κ(t) = r′·z″ − z′·r″` over `[a, b]` — which way the
    meridian turns. A straight piece returns 0 and is compatible with any."""
    if isinstance(pc, G.Line):
        return 0
    if isinstance(pc, G.Arc):
        cr = pc.u[0] * pc.v[2] - pc.u[2] * pc.v[0]
        k = (pc.a1 - pc.a0) * cr
        return 1 if k > 0.0 else (-1 if k < 0.0 else 0)
    if isinstance(pc, G.QuadBez):
        ax = pc.p1[0] - pc.p0[0]
        az = pc.p1[2] - pc.p0[2]
        bx = pc.p2[0] - 2 * pc.p1[0] + pc.p0[0]
        bz = pc.p2[2] - 2 * pc.p1[2] + pc.p0[2]
        k = 4.0 * (ax * bz - az * bx)
        return 1 if k > 0.0 else (-1 if k < 0.0 else 0)
    if isinstance(pc, G.Cubic):
        a0, a1, a2 = pc.c1[0], 2.0 * pc.c2[0], 3.0 * pc.c3[0]
        b0, b1, b2 = pc.c1[2], 2.0 * pc.c2[2], 3.0 * pc.c3[2]
        return _poly_sign((a0 * b1 - a1 * b0, 2.0 * (a0 * b2 - a2 * b0),
                           a1 * b2 - a2 * b1), a, b)
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


def _binom(n, k):
    c = 1.0
    for i in range(k):
        c = c * (n - i) / (i + 1)
    return c


def _ipow(x, m):
    r = 1.0
    for _ in range(m):
        r = r * x
    return r


def _poly_sign(coeffs, a, b):
    """The sign class of a power-basis polynomial of degree ≤ 3 over `[a, b]`,
    by the BERNSTEIN convex-hull test (opsem §5.4).

    Substitute `t = a + (b − a)·u`, convert to the Bernstein basis, and read the
    coefficients: all ≥ 0 means the polynomial is ≥ 0 on the whole bracket,
    because a Bézier curve lies in the convex hull of its control values. No
    root finding, no epsilon. The test is CONSERVATIVE — a one-signed
    polynomial can read undecided, and that costs a fallback to §E."""
    n = len(coeffs) - 1
    h = b - a
    d = [0.0] * (n + 1)
    for j, cj in enumerate(coeffs):
        for k in range(j + 1):
            d[k] = d[k] + cj * _binom(j, k) * _ipow(a, j - k) * _ipow(h, k)
    bern = []
    for k in range(n + 1):
        s = 0.0
        for i in range(k + 1):
            s = s + (_binom(k, i) / _binom(n, i)) * d[i]
        bern.append(s)
    if all(c >= 0.0 for c in bern):
        return 0 if all(c == 0.0 for c in bern) else 1
    if all(c <= 0.0 for c in bern):
        return -1
    return None


def _quad_roots(a, b, c):
    """Roots of `a·t² + b·t + c`, through the cancellation-stable pair (spec
    §3.7.1), in the fixed order `q/a` then `c/q`."""
    if a == 0.0:
        return [] if b == 0.0 else [-c / b]
    disc = b * b - 4.0 * a * c
    if disc < 0.0:
        return []
    sq = math.sqrt(disc)
    q = -0.5 * (b + math.copysign(sq, b)) if b != 0.0 else -0.5 * sq
    if q == 0.0:
        return [0.0]
    return [q / a, c / q]


def _revolve_g(ctx, x, y):
    """`g` at ONE boundary point of the seating face on a tier-2 revolve host —
    the valid candidate with the SMALLEST ray parameter, or None (W2's
    overhang) when no candidate is valid."""
    _sigma, _i_c, _t_c, r_c, z_c, t_r, t_z, _dX, _dZ, cands = ctx
    PX = r_c + y * t_r
    PZ = z_c + y * t_z
    best = None
    for i, pc, a, b in cands:
        for g in _revolve_hits(ctx, i, pc, a, b, x, y, PX, PZ):
            if best is None or g < best:
                best = g
    return best


def _revolve_hits(ctx, i, pc, a, b, x, y, PX, PZ):
    """Every hit the ray takes on ONE candidate piece, in the normative order."""
    sigma, i_c, t_c, _r_c, _z_c, _t_r, _t_z, dX, dZ, _cands = ctx
    out = []
    if isinstance(pc, G.Line):
        r0, z0 = pc.a[0], pc.a[2]
        dr, dz = pc.b[0] - pc.a[0], pc.b[2] - pc.a[2]
        if i == i_c:
            # the contact lies on this piece, so §5's cone form applies with no
            # change — and a revolve of ONE Line seats bit-identically to the
            # tier-1 cone of the same geometry.
            g = seat_g(("cone", r0, dr, dz, sigma), t_c, x, y)
            if g is None:
                return out
            if dz != 0.0:
                tt = (PZ + g * dZ - z0) / dz
            elif dr != 0.0:
                tt = (math.hypot(PX + g * dX, x) - r0) / dr
            else:
                return out
            if a <= tt <= b:
                out.append(g)
            return out
        if dZ != 0.0:
            q0 = (z0 - PZ) / dZ
            q1 = dz / dZ
            w0 = PX + dX * q0
            w1 = dX * q1
            A2 = dr * dr - w1 * w1
            A1 = 2.0 * (r0 * dr - w0 * w1)
            A0 = r0 * r0 - w0 * w0 - x * x
            for t in _quad_roots(A2, A1, A0):
                if a <= t <= b:
                    out.append(q0 + q1 * t)
            return out
        if dz == 0.0:
            # a horizontal Line revolves to a flat annulus, and the horizontal
            # ray lies IN it: a segment of hits has no first hit.
            return out
        t = (PZ - z0) / dz
        if a <= t <= b:
            _armb(out, r0 + dr * t, x, PX, dX)
        return out
    # a SMOOTH piece — exact root isolation, then the bisection per bracket
    for t in _roots(pc, a, b, x, PX, PZ, dX, dZ):
        p = _curve.piece_point(pc, t)
        if dZ != 0.0:
            out.append((p[2] - PZ) / dZ)
        else:
            _armb(out, p[0], x, PX, dX)
    return out


def _armb(out, r, x, PX, dX):
    """Arm B's radius step: the ray is horizontal, so the meridian radius at the
    root fixes the ray parameter. `|dX|` is exactly 1, so `1/dX = dX`."""
    D = r * r - x * x
    if D < 0.0:
        return
    u = math.sqrt(D)
    out.append(dX * (u - PX))
    out.append(dX * (-u - PX))


def _residual(pc, t, x, PX, PZ, dX, dZ):
    """The arm's residual at piece parameter `t` (opsem §5.4)."""
    p = _curve.piece_point(pc, t)
    if dZ == 0.0:
        return p[2] - PZ
    q = (p[2] - PZ) / dZ
    w = PX + dX * q
    return p[0] * p[0] - (w * w + x * x)


# ---- power-basis polynomial helpers (low degree, float; opsem §5.4) ---------
def _p_eval(c, t):
    """HORNER, from the highest stored coefficient."""
    r = 0.0
    for a in reversed(c):
        r = r * t + a
    return r


def _p_mul(a, b):
    """`out[i+j] += a_i·b_j`, `i` ascending outer and `j` ascending inner."""
    out = [0.0] * (len(a) + len(b) - 1)
    for i, ai in enumerate(a):
        for j, bj in enumerate(b):
            out[i + j] += ai * bj
    return out


def _p_add(a, b):
    n = max(len(a), len(b))
    return [(a[i] if i < len(a) else 0.0) + (b[i] if i < len(b) else 0.0)
            for i in range(n)]


def _p_scale(a, s):
    return [ai * s for ai in a]


def _p_deriv(c):
    """`c′_(i−1) = i·c_i`."""
    return [i * c[i] for i in range(1, len(c))]


def _p_trim(c):
    """Drop trailing coefficients that are EXACTLY `0.0` — the degree the sign
    tests read must be the degree the data carries."""
    while len(c) > 1 and c[-1] == 0.0:
        c = c[:-1]
    return c


def _bisect(f, lo, hi, flo):
    """`SEAT_BISECT_STEPS` halvings of `f` over one isolated bracket, with no
    early exit and no epsilon."""
    for _ in range(SEAT_BISECT_STEPS):
        mid = (lo + hi) * 0.5
        fm = f(mid)
        if (fm < 0.0) == (flo < 0.0):
            lo, flo = mid, fm
        else:
            hi = mid
    return (lo + hi) * 0.5


def _bisect_value(f, c, lo, hi):
    """The value bisection (opsem §5.4). `c` — the residual polynomial `P` —
    already isolated this bracket, so `P` decides the TOPOLOGY; the returned
    parameter bisects the arm's own residual `f`, which is what the tier-1
    fixtures pin. `P` and `f` share their real roots, but near a close root pair
    `P` carries the squared magnitudes and cancels worse. The fallback covers
    the last-ulp fringe where `f`'s float signs at the bracket ends agree."""
    flo, fhi = f(lo), f(hi)
    if flo == 0.0:
        return lo
    if fhi == 0.0:
        return hi
    if (flo < 0.0) == (fhi < 0.0):
        return _bisect(lambda t: _p_eval(c, t), lo, hi, _p_eval(c, lo))
    return _bisect(f, lo, hi, flo)


def _poly_roots(c, lo, hi, f=None):
    """Every sign-change root of the polynomial `c` over `[lo, hi]`, ascending,
    by ISOLATION on the derivative chain (opsem §5.4).

    `P` is strictly monotone between consecutive roots of `P′`, so one sign test
    per breakpoint interval is COMPLETE — no count `K`, no epsilon, and a cost
    bounded by the degree alone. A fixed split cannot do this job: the ray
    sweeps a HYPERBOLOID about the axis, and its two branches cross a steep
    meridian at nearly the same station, so for every `K` there is a
    gate-passing seat whose pair hides inside one sub-bracket.

    `f` — the raw residual, for the value bisection. `None` bisects `c`."""
    c = _p_trim(c)
    n = len(c) - 1
    if n == 0:
        return []
    if n == 1:
        t = -c[0] / c[1]
        return [t] if lo <= t <= hi else []
    pts = [lo] + [t for t in _poly_roots(_p_deriv(c), lo, hi)
                  if lo < t < hi] + [hi]
    fv = [_p_eval(c, t) for t in pts]
    out = []
    for i in range(len(pts) - 1):
        t0, t1 = pts[i], pts[i + 1]
        f0, f1 = fv[i], fv[i + 1]
        if f0 == 0.0:
            if not out or out[-1] != t0:        # an end root is kept ONCE
                out.append(t0)
            continue
        if f1 == 0.0:
            continue                            # the next interval's `t0`
        if (f0 < 0.0) != (f1 < 0.0):
            if f is None:
                out.append(_bisect(lambda t: _p_eval(c, t), t0, t1, f0))
            else:
                out.append(_bisect_value(f, c, t0, t1))
    if fv[-1] == 0.0 and (not out or out[-1] != hi):
        out.append(hi)
    return out


def _piece_rows(pc):
    """The `(r, z)` power-basis coefficient rows of a smooth non-`Arc` piece.
    A `Cubic` gives its rows directly; a `QuadBez` converts."""
    if isinstance(pc, G.Cubic):
        return ([pc.c0[0], pc.c1[0], pc.c2[0], pc.c3[0]],
                [pc.c0[2], pc.c1[2], pc.c2[2], pc.c3[2]])
    if isinstance(pc, G.QuadBez):
        return ([pc.p0[0], 2.0 * (pc.p1[0] - pc.p0[0]),
                 pc.p0[0] - 2.0 * pc.p1[0] + pc.p2[0]],
                [pc.p0[2], 2.0 * (pc.p1[2] - pc.p0[2]),
                 pc.p0[2] - 2.0 * pc.p1[2] + pc.p2[2]])
    raise TypeError(f"not a polynomial piece: {type(pc).__name__}")


def _residual_poly(pr, pz, x, PX, PZ, dX, dZ):
    """The residual polynomial `P` (opsem §5.4). Arm A multiplies the residual
    by the positive constant `d_Z·d_Z`, which keeps every sign; arm B takes the
    residual as it stands."""
    if dZ == 0.0:
        return _p_add(pz, [-PZ])
    W = _p_add(_p_scale(pz, dX), [dZ * PX - dX * PZ])
    r = _p_add(_p_scale(_p_mul(pr, pr), dZ * dZ), _p_scale(_p_mul(W, W), -1.0))
    return _p_add(r, [-(dZ * dZ) * (x * x)])


def _arc_poly(pc, x, PX, PZ, dX, dZ):
    """The `Arc` residual under `u = tan(θ/2)`, times the positive factor
    `(1 + u²)²` — a degree-4 row in `u` (degree 2 in arm B)."""
    A0, A1, A2 = pc.center[0], pc.radius * pc.u[0], pc.radius * pc.v[0]
    C0, C1, C2 = pc.center[2], pc.radius * pc.u[2], pc.radius * pc.v[2]
    if dZ == 0.0:
        k = C0 - PZ
        return [k + C1, 2.0 * C2, k - C1]
    B0 = dZ * PX + dX * (C0 - PZ)
    B1, B2 = dX * C1, dX * C2
    q0 = dZ * dZ * (A0 * A0 - x * x) - B0 * B0
    qc = 2.0 * (dZ * dZ * A0 * A1 - B0 * B1)
    qs = 2.0 * (dZ * dZ * A0 * A2 - B0 * B2)
    qcc = dZ * dZ * A1 * A1 - B1 * B1
    qcs = 2.0 * (dZ * dZ * A1 * A2 - B1 * B2)
    qss = dZ * dZ * A2 * A2 - B2 * B2
    out = [0.0] * 5
    for coef, basis in ((q0, (1, 0, 2, 0, 1)), (qc, (1, 0, 0, 0, -1)),
                        (qs, (0, 2, 0, 2, 0)), (qcc, (1, 0, -2, 0, 1)),
                        (qcs, (0, 2, 0, -2, 0)), (qss, (0, 0, 4, 0, 0))):
        for i, bi in enumerate(basis):
            out[i] += coef * bi
    return out


def _arc_roots(pc, a, b, x, PX, PZ, dX, dZ):
    """`Arc` roots in `t` over `[a, b]`, isolated ONCE over the row's CAUCHY
    root bound (opsem §5.4).

    `u = tan(θ/2)` has a pole at every odd multiple of `π`, and the isolation
    never brackets one. A window split at the poles fails in float: `math.tan`
    at a pole returns ≈1.6e16, not `±∞`, so the branch end lands on the WRONG
    side of the pole. Every real root of the trimmed row lies inside `[−M, M]`,
    which no pole can inflate. The residual is `2π`-periodic in `θ` and
    `θ = 2·atan(u)` covers one period, so each root maps onto EVERY whole turn
    the window reaches. A root exactly AT a pole shows up only as a drop in the
    row's degree — it is a graze the sign test cannot order, and it is not
    chased."""
    span = pc.a1 - pc.a0
    th_a, th_b = pc.a0 + span * a, pc.a0 + span * b
    lo_t, hi_t = min(th_a, th_b), max(th_a, th_b)
    c = _p_trim(_arc_poly(pc, x, PX, PZ, dX, dZ))
    n = len(c) - 1
    if n == 0:
        return []
    M = 1.0 + max(abs(ci) for ci in c[:n]) / abs(c[n])

    def _raw(u):
        return _residual(pc, (2.0 * fmath.atan(u) - pc.a0) / span,
                         x, PX, PZ, dX, dZ)

    out = []
    for u in _poly_roots(c, -M, M, _raw):
        th0 = 2.0 * fmath.atan(u)
        k = math.floor((lo_t - th0) / (2.0 * math.pi))
        while True:
            th = th0 + 2.0 * math.pi * k
            if th > hi_t:
                break
            if th >= lo_t:
                t = (th - pc.a0) / span
                if a <= t <= b:
                    out.append(t)
            k += 1
    return sorted(out)


def _roots(pc, a, b, x, PX, PZ, dX, dZ):
    """Every sign-change root of the residual over `[a, b]` (opsem §5.4).

    A positive multiple of the residual is a POLYNOMIAL — degree ≤ 6 for a
    `Cubic`, ≤ 4 for a `QuadBez`, ≤ 4 in `u` for an `Arc` — so the derivative
    chain isolates every root before any value bisection runs."""
    if isinstance(pc, G.Arc):
        return _arc_roots(pc, a, b, x, PX, PZ, dX, dZ)
    pr, pz = _piece_rows(pc)

    def _raw(t):
        return _residual(pc, t, x, PX, PZ, dX, dZ)

    return _poly_roots(_residual_poly(pr, pz, x, PX, PZ, dX, dZ), a, b, _raw)


STRETCHED = ("this surface is scaled by a different factor on each axis, and its lengths are uneven — "
             "give the shape its real sizes, or use `spread`")


def _is_similarity(mat):
    """Does `mat` scale each direction by one factor?"""
    a, b, c = (_xform_dir(mat, e) for e in ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)))
    aa = _dot(a, a)
    return all(abs(x) <= 1e-9 * aa for x in (_dot(b, b) - aa, _dot(c, c) - aa,
                                              _dot(a, b), _dot(b, c), _dot(a, c)))


class Line:
    """A line of a ribbon: the length from `v = 0` to each knot."""
    def __init__(self, knots, acc):
        self.knots, self.acc, self.length = knots, acc, acc[-1]

    @staticmethod
    def _read(xs, ys, x):
        """The value at `x` of the chain `xs -> ys`. Past an end it goes on by whole spans."""
        turns = math.floor(x / xs[-1])
        if x == xs[-1]:
            turns = 0
        x -= turns * xs[-1]
        for i in range(1, len(xs)):
            if x <= xs[i] or i == len(xs) - 1:
                d = xs[i] - xs[i - 1]
                f = (x - xs[i - 1]) / d if d > 1e-12 else 0.0
                return turns * ys[-1] + ys[i - 1] + (ys[i] - ys[i - 1]) * f

    def length_at(self, v):
        return self._read(self.knots, self.acc, v)

    def v_at(self, length):
        return self._read(self.acc, self.knots, length)

    def same(self, other):
        return all(abs(a - b) <= 1e-9 * self.length for a, b in zip(self.acc, other.acc))


def _uncharted(reason):
    return Chart(lambda u, v: ((0, 0, 0), (0, 0, 1), (1, 0, 0), (0, 1, 0)),
                 0.0, 0.0, charted=False, reason=reason)


# --------------------------------------------------------------------------- #
#  Sub-range and side-handle wrappers (geo.py value markers)                  #
# --------------------------------------------------------------------------- #
def _peel_xf(geo):
    """Strip Xf transforms AND cosmetic Bevel wrappers, accumulating the transform
    (outer→inner). A `bevel`/`round` is an edge treatment on the SAME solid — it
    leaves the mount host (a cylinder wall, a planar face) intact — so charting must
    see through it. Else the natural `cyl |> bevel` (or a beveled cube face) silently
    loses its wall at eval (E-CAP-drops the mounted part) even though the checker
    passed. The evaluator already peels Bevel for its AABB/centroid, so this matches."""
    mat = G.Mat4()
    while True:
        if isinstance(geo, G.Xf):
            mat = mat @ geo.mat
            geo = geo.child
        elif isinstance(geo, G.Bevel):
            geo = geo.child
        else:
            break
    return geo, mat


# NB: a boolean-difference host (`A ∖ B`) is deliberately NOT peeled to its minuend for
# charting. It is tempting ("subtracting B only carves the inside, so A's outer wall
# survives") but UNSOUND: if B reaches A's outer radius (e.g. B is a shell of the same
# outer diameter), the subtraction removes the wall entirely — the true outer surface is
# then B's INNER radius, not A's. The pure-Python chart can't prove the wall survives
# without realizing the mesh, so a boolean host stays uncharted (a loud build-time E-CAP,
# never a silently-wrong mount on a wall that isn't there). A genuinely hollow band whose
# outer wall IS real material is authored soundly as `annulus … |> extrude` (charted below).


# --------------------------------------------------------------------------- #
#  Per-kind charts                                                            #
# --------------------------------------------------------------------------- #
def _flat_chart(ev, prim):
    """A flat primitive: bbox-tangent chart in its local XY plane.  u = the first
    winding edge (polygon) else local +X; v = n̂ × t̂_u; n̂ = +Z."""
    k = prim.kind
    if not vocab.is_chartable_flat_kind(k):        # annulus (holed) / sector (centre in void)
        return _uncharted(f"a {k} is multiply-connected / non-convex — its "
                          "bbox-center is in the void; use a standalone `radial "
                          "count:N radius:r of {…}` (no `on`), `@ (u,v)` on the un-holed "
                          "parent, or a hole-free sub-range")
    bb = ev._prim_aabb(prim)
    if bb is None:
        return _uncharted(f"{k} has no measurable chart")
    (x0, y0, _), (x1, y1, _) = bb
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    E_u, E_v = (x1 - x0), (y1 - y0)
    n = (0.0, 0.0, 1.0)
    t_u = (1.0, 0.0, 0.0)
    if k == "polygon" and prim.params.get("pts"):
        pts = prim.params["pts"]
        e0 = _sub(pts[1], pts[0]) if len(pts) > 1 else (1.0, 0.0, 0.0)
        if _len(e0) > 1e-9:
            t_u = _norm((e0[0], e0[1], 0.0))
        # extents along the winding basis (not the world bbox)
        t_v0 = _cross(n, t_u)
        us = [_dot(_sub(p, (cx, cy, 0.0)), t_u) for p in pts]
        vs = [_dot(_sub(p, (cx, cy, 0.0)), t_v0) for p in pts]
        E_u, E_v = (max(us) - min(us)), (max(vs) - min(vs))
        cx, cy, _z = _add((cx, cy, 0.0),
                          _add(_mul(t_u, (max(us) + min(us)) / 2),
                               _mul(t_v0, (max(vs) + min(vs)) / 2)))
    t_v = _cross(n, t_u)
    c = (cx, cy, 0.0)

    def smp(u, v):
        o = _add(c, _add(_mul(t_u, (u - 0.5) * E_u), _mul(t_v, (v - 0.5) * E_v)))
        return (o, n, t_u, t_v)
    # disc: round face → corners of the [0,1]² square fall outside the rim
    contains = None
    if k == "disc":
        r = prim.params.get("r", 0.5)
        contains = lambda u, v: ((u - 0.5) * E_u) ** 2 + ((v - 0.5) * E_v) ** 2 <= r * r + 1e-9
    elif k == "ngon":
        rr = prim.params.get("r", 0.5)
        contains = lambda u, v: ((u - 0.5) * E_u) ** 2 + ((v - 0.5) * E_v) ** 2 <= rr * rr + 1e-9
    return Chart(smp, E_u, E_v, metric=True, simply=True, contains=contains,
                 flat=True, seat=SEAT_PLANE)


def _axis_basis(N):
    """Two in-plane unit axes (t_u, t_v) for a face whose outward normal is N,
    right-handed so N = t_u × t_v.

    Opsem §3.8 law: a boundary-less face's basis is CONSTRUCTION-LOCAL, never a
    global axis or bbox. Since `_planar_on_solid` charts in the host's peeled
    (local) frame, the host's own axes are the cardinal (X, Y, Z) here. We take
    t_u = the FIRST local axis (X, then Y, then Z) not parallel to N, projected
    into the face plane; t_v = N × t_u closes a right-handed frame. This yields
    the intuitive layout — top face (N=+Z) → u=+X, v=+Y; side face (N=+X) →
    u=+Y, v=+Z — so `attach … at:(u,v)` with roll:0 seats a part's +Y along +Y,
    with no silent yaw.

    (The old rule derived t_u from a cardinal `ref` chosen by |N_z|, which for
    the top face gave t_u=−Y, t_v=+X — a −90° yaw on the commonest mount, and a
    discontinuous flip as a face tilted past |N_z|=0.9.)"""
    N = _norm(N)
    for a in ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)):
        if abs(_dot(a, N)) < 1.0 - 1e-9:            # first axis not (anti)parallel to N
            t_u = _norm(_sub(a, _mul(N, _dot(a, N))))  # project it into the face plane
            t_v = _norm(_cross(N, t_u))
            return t_u, t_v
    # N is not a unit vector / degenerate — unreachable for a real face normal.
    raise ValueError(f"_axis_basis: no local axis transverse to normal {N}")


# A "profile-along-an-axis" solid (loft / sweep / sector-revolve / extrude) has END
# caps that ARE its profile posed at the two ends of the axis. `cap on X at:start|end`
# charts one exactly from that profile — its centre, plane, and extent — beating the
# bbox face, which mis-centres a drooped / tapered / rail-posed / rotated cap and can't
# take the rail tangent (or a sector's radial plane) as the normal. Because the SAME
# chart drives mount AND finish, `at:` (construction order) fixes the face WITHOUT a
# user-supplied normal — so there is no local/world frame ambiguity to disagree on.
# All four operators share the tiny builder below.
def _cap_chart_from(o, n_out, E_u, E_v, t_u, t_v):
    """A planar Chart for one end cap: origin o, outward unit normal n_out, in-plane
    tangents t_u/t_v, and the profile's extents E_u/E_v."""
    def smp(u, v, o=o, n=n_out, t_u=t_u, t_v=t_v, E_u=E_u, E_v=E_v):
        oo = _add(o, _add(_mul(t_u, (u - 0.5) * E_u), _mul(t_v, (v - 0.5) * E_v)))
        return (oo, n, t_u, t_v)
    return Chart(smp, E_u, E_v, metric=True, simply=True,
                 flat=True, seat=SEAT_PLANE)


def _profile_extent(ev, prof):
    """(E_u, E_v) of a cap profile — from its flat chart when it has one, else its bbox
    spans. A hollow `annulus` / `sector` section has NO simply-connected flat chart (its
    centre is in the void), but its cap face is still a real, paintable ring — so measure
    it by bbox rather than dropping the cap. Returns None only if it has no extent."""
    pch = surface_chart(ev, prof)
    if pch.charted and (pch.E_u or pch.E_v):
        return pch.E_u, pch.E_v
    bb = ev._place_box(prof)
    if bb is None:
        return None
    (x0, y0, z0), (x1, y1, z1) = bb
    spans = sorted([x1 - x0, y1 - y0, z1 - z0], reverse=True)
    return spans[0], spans[1]           # the two broad axes (the profile is ~flat in the 3rd)


def _cap_on_solid(ev, host, which):
    """`cap on <profile-along-axis solid> at:start|end` — chart the START (first
    profile / rail t=0 / sector θ₀ / extrude base) or END (second profile / rail t=1 /
    sector θ₁ / extrude top) cap, from the profile posed at that end. A host with no
    such cap (a closed-rail sweep / full revolution, or a non-profile solid) is
    uncharted → the evaluator raises a clean E-CAP."""
    base, mat = _peel_xf(host)
    if isinstance(base, G.Group):
        return _uncharted(
            "`cap` cannot reach inside a sub-shape INSTANCE — an instance is "
            "mounted/measured by its PORTS: declare `anchor top = …` in the "
            "shape and use `to:<part>.top` (selectors chart raw solids only)")
    ch = _cap_chart(ev, base, which)
    if ch is None:
        return _uncharted(
            "`cap` needs a profile-along-an-axis solid with an end cap — a loft, an "
            "open-rail sweep, a partial `revolve` (a sector), an extrude, or a "
            "cyl/cone/prism. A full revolution / closed-rail sweep is end-less; a "
            "pointed cone's apex is a point (only `at:start` has a cap); a cube / "
            "sphere / boolean has no construction cap (select its face with "
            "`planar` / `cylindrical`).")
    return ch.transformed(mat) if not mat_is_identity(mat) else ch


def _cap_chart(ev, base, which):
    """The local (un-transformed) Chart of base's start|end cap, or None if base has
    no such cap. Dispatch over the profile-along-an-axis family."""
    if isinstance(base, G.Loft):
        return _loft_end_cap(ev, base.a, base.b, which)
    if isinstance(base, G.LoftN):
        ends = base.sections[:2] if which == "start" else base.sections[-2:]
        return _loft_end_cap(ev, *ends, which)
    if isinstance(base, G.Sweep):
        return _sweep_end_cap(ev, base, which)
    if isinstance(base, G.Revolve):
        return _revolve_end_cap(ev, base, which)
    if isinstance(base, G.Extrude):
        return _extrude_end_cap(ev, base, which)
    if isinstance(base, G.Prim) and base.kind in ("cyl", "cone", "prism"):
        return _prim_end_cap(base, which)
    return None


def _prim_end_cap(prim, which):
    """A `cyl`/`cone`/`prism` IS a profile-along-+Z solid (realized centred on the
    origin, caps at z = ±h/2): start = the bottom face (facing −Z), end = the top
    (facing +Z). A pointed cone (r_top = 0) has no end cap — its apex is a point →
    None. In-plane tangents follow the boundary-less-profile convention
    (construction-local +X), swapped on the bottom to stay right-handed."""
    q = prim.params
    r = (q["r0"] if which == "start" else q["r1"]) if prim.kind == "cone" else q["r"]
    if r <= 1e-9:
        return None
    h, E = q["h"], 2.0 * r
    if which == "start":
        return _cap_chart_from((0.0, 0.0, -h / 2), (0.0, 0.0, -1.0), E, E,
                               (0.0, 1.0, 0.0), (1.0, 0.0, 0.0))   # swap → RH
    return _cap_chart_from((0.0, 0.0, h / 2), (0.0, 0.0, 1.0), E, E,
                           (1.0, 0.0, 0.0), (0.0, 1.0, 0.0))


def _loft_end_cap(ev, a, b, which):
    """A loft's two caps ARE its end profiles: start = a (first), end = b (last), each
    beside its neighbour section, oriented OUTWARD (away from the other profile). A charted profile gives the exact
    plane; a hollow (annulus) profile falls back to its centroid + the profile-to-
    profile axis as the normal (a straight loft's caps are perpendicular to that)."""
    prof, other = (a, b) if which == "start" else (b, a)
    other_c = ev._geo_centroid(other)
    pch = surface_chart(ev, prof)
    if pch.charted:
        o, pn, t_u, t_v = pch.sample(0.5, 0.5)
        if _dot(pn, pn) >= 1e-12:
            pn = _norm(pn)
            if _dot(pn, _sub(o, other_c)) < 0:            # face away from the other cap
                pn = _mul(pn, -1.0); t_u, t_v = t_v, t_u   # swap tangents → right-handed
            return _cap_chart_from(o, pn, pch.E_u, pch.E_v, t_u, t_v)
    ext = _profile_extent(ev, prof)                       # annulus / sector: no flat chart
    if ext is None:
        return None
    o_c = ev._geo_centroid(prof)
    n_out = _sub(o_c, other_c)
    if _dot(n_out, n_out) < 1e-12:
        return None
    n_out = _norm(n_out)
    t_u, t_v = _axis_basis(n_out)
    return _cap_chart_from(o_c, n_out, ext[0], ext[1], t_u, t_v)


def _sweep_end_cap(ev, sweep, which):
    """A sweep's end faces are its profile posed at the rail ends: start = rail t=0
    (faces −tangent), end = rail t=1 (faces +tangent). A CLOSED rail (a loop → an
    end-less tube/torus) has no caps → None. The origin + normal come from the RAIL
    (independent of the section), so a hollow (annulus) pipe caps fine. The in-plane
    roll uses an axis basis, so `@ center` is exact; `at:(u,v)` is stable but not
    roll-matched to the section transport."""
    pts = ev._geo_path_pts(sweep.rail)
    if not pts or len(pts) < 2:
        return None
    if _dot(_sub(pts[0], pts[-1]), _sub(pts[0], pts[-1])) < 1e-9:   # closed loop → no caps
        return None
    ext = _profile_extent(ev, sweep.profile)
    if ext is None:
        return None
    t, sgn = (0.0, -1.0) if which == "start" else (1.0, 1.0)
    if sweep.law:                              # the end section has the scale of that end
        _, kx, ky, _ = sweep.law[0 if which == "start" else -1]
        if kx == 0:
            return None
        ext = (ext[0] * kx, ext[1] * ky)
    o, tan = ev._path_at(sweep.rail, pts, t)   # exact end frame (spec §3.7.1)
    if _dot(tan, tan) < 1e-12:
        return None
    n_out = _norm(_mul(tan, sgn))
    t_u, t_v = _axis_basis(n_out)
    return _cap_chart_from(o, n_out, ext[0], ext[1], t_u, t_v)


def _revolve_end_cap(ev, rev, which):
    """A PARTIAL revolve (a sector, angle < τ) has two flat caps: the SCREW modifier
    lathes θ from 0 (the profile's own position) to `angle`, so start = θ=0, end =
    θ=angle. A full revolution is closed → None. The cap is the meridian profile in its
    radial/Z plane; the normal is the θ-tangent (radial × Z = −θ̂), facing off the wedge
    (start toward −θ, end toward +θ)."""
    ang = getattr(rev, "angle", TAU) or TAU
    if ang >= TAU - 1e-6:
        return None
    # (r, z) meridian samples, or the corners of the bounds of a region with no one outline
    mer = _meridian_outline(ev, rev.profile) or _meridian_box(ev, rev.profile)
    if len(mer) < 2:
        return None
    rs = [m[0] for m in mer]; zs = [m[1] for m in mer]
    r0, r1, z0, z1 = min(rs), max(rs), min(zs), max(zs)
    got_mer = _meridian_exact(ev, rev.profile, mer)
    if got_mer is not None:
        # the cap IS the meridian in its radial/Z plane, so its extents are the
        # EXACT extremes of the two linear functionals (spec §3.7.1) — a sampled
        # curve's extremes sit inside the true ones by the sagitta.
        (r0, r1), (z0, z1) = got_mer[1], got_mer[2]
    r_c = (r0 + r1) / 2; z_c = (z0 + z1) / 2
    E_u, E_v = (r1 - r0), (z1 - z0)
    th = 0.0 if which == "start" else ang         # SCREW lathes θ: 0 → angle
    cs, sn = fmath.cos(th), fmath.sin(th)
    radial, zc = (cs, sn, 0.0), (0.0, 0.0, 1.0)
    o = (r_c * cs, r_c * sn, z_c)
    if which == "start":
        return _cap_chart_from(o, (sn, -cs, 0.0), E_u, E_v, radial, zc)   # −θ̂(0) = radial × Z
    # +θ̂(angle) = Z × radial: u runs along Z here, so the two extents change places too
    return _cap_chart_from(o, (-sn, cs, 0.0), E_v, E_u, zc, radial)


def _extrude_end_cap(ev, ext, which):
    """An extrude's caps are its profile at the base (start, facing −axis) and at the
    top (end, +axis·height). Extrusion is along the profile's plane normal (+Z). A
    hollow (annulus) profile has no flat chart → fall back to its centroid + local ±Z
    and bbox extent (a ring collar's rims paint fine)."""
    h = getattr(ext, "height", 0.1)
    pch = surface_chart(ev, ext.profile)
    if pch.charted:
        o, pn, t_u, t_v = pch.sample(0.5, 0.5)
        if _dot(pn, pn) >= 1e-12:
            pn = _norm(pn)                            # profile plane normal = extrude axis
            if which == "start":
                return _cap_chart_from(o, _mul(pn, -1.0), pch.E_u, pch.E_v, t_v, t_u)  # swap → RH
            return _cap_chart_from(_add(o, _mul(pn, h)), pn, pch.E_u, pch.E_v, t_u, t_v)
    e = _profile_extent(ev, ext.profile)
    if e is None:
        return None
    c = ev._geo_centroid(ext.profile)
    if which == "start":
        return _cap_chart_from(c, (0.0, 0.0, -1.0), e[0], e[1], (0.0, 1.0, 0.0), (1.0, 0.0, 0.0))
    return _cap_chart_from(_add(c, (0.0, 0.0, h)), (0.0, 0.0, 1.0), e[0], e[1],
                           (1.0, 0.0, 0.0), (0.0, 1.0, 0.0))


def _polygon_side(base, N):
    """The flat side of a `prism` or an extruded `ngon` that faces along the cardinal `N`:
    `(distance from the axis, width)`. The bounds of a polygon hold its circle, and a side is
    inside that. None when a corner points along `N`."""
    if isinstance(base, G.Extrude) and isinstance(base.profile, G.Prim) \
            and base.profile.kind == "ngon":
        q = base.profile.params
    elif isinstance(base, G.Prim) and base.kind == "prism":
        q = base.params
    else:
        return None
    if abs(N[2]) > 0.5:
        return None
    r = q["r"]
    c = _pathmath.polygon_corners(max(3, int(q["sides"])), r)
    for i, a in enumerate(c):
        b = c[(i + 1) % len(c)]
        far = [p[0] * N[0] + p[1] * N[1] for p in (a, b)]
        if abs(far[0] - far[1]) <= 1e-9 * r and far[0] > 0:
            return far[0], math.hypot(a[0] - b[0], a[1] - b[1])
    return None


def _planar_on_solid(ev, host, N):
    # Chart the face in the host's OWN (local) frame, then push the whole chart through the
    # host's transform — so `normal:` names a LOCAL face (`(0,0,1)` = the solid's top) and a
    # rotated host carries its face along (a tilted panel charts its tilted face, n̂ and all).
    # Peeling first also keeps the box tight to the geometry, not the inflated world AABB of a
    # rotated solid. Axis-aligned / moved hosts are unchanged (identity/translation).
    base, mat = _peel_xf(host)
    # NB: a profile-along-an-axis solid's END cap is selected precisely by the dedicated
    # `cap on X at:start|end` front door (a chart from the profile — see `_cap_on_solid`).
    # Here `planar` uses the bbox face — fine for an axis-aligned host; for a rail-posed /
    # tapered / rotated end where the bbox mis-centres it, use `cap`.
    bb = ev._place_box(base)
    if bb is None:
        return _uncharted("planar host has no measurable extent")
    (x0, y0, z0), (x1, y1, z1) = bb
    c = ((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2)
    half = ((x1 - x0) / 2, (y1 - y0) / 2, (z1 - z0) / 2)
    N = _norm(N)
    # `planar on <solid>` charts an axis-aligned BBOX FACE: the normal must name a
    # CARDINAL ±X/±Y/±Z face of the host's own (peeled) frame. An oblique normal has
    # no bbox face — the slide `c + N·half` lands OFF the geometry, silently FLOATING
    # the mounted parts (a boolean-cut wedge top, a lofted/tapered end). Reject it
    # loudly (a genuinely oblique face is uncharted here).
    if sum(1 for k in N if abs(k) > 1e-6) != 1:
        return _uncharted(
            "planar on a solid charts an axis-aligned face — normal: must be a cardinal "
            "±X/±Y/±Z of the host's own frame. An OBLIQUE face (a boolean-cut wedge, a "
            "lofted/tapered end) has no bounding-box face to chart, so the mount would "
            "float; model the slanted surface as its own flat prim and mount on that, or "
            "select an end cap with `cap on <profile-solid> at:start|end`")
    side = _polygon_side(base, N)
    if side is not None:
        far, wide = side
        half = (far, wide / 2, half[2]) if abs(N[0]) >= 0.5 else (wide / 2, far, half[2])
    # slide the centre to the face along N, set extents to the two in-plane spans
    face_c = tuple(c[i] + N[i] * half[i] for i in range(3))
    t_u, t_v = _axis_basis(N)
    E_u = 2 * abs(_dot(t_u, half))
    E_v = 2 * abs(_dot(t_v, half))

    def smp(u, v):
        o = _add(face_c, _add(_mul(t_u, (u - 0.5) * E_u), _mul(t_v, (v - 0.5) * E_v)))
        return (o, N, t_u, t_v)
    ch = Chart(smp, E_u, E_v, metric=True, simply=True, flat=True, seat=SEAT_PLANE)
    return ch.transformed(mat) if not mat_is_identity(mat) else ch


def _planar_cut_chart(bmin, bmax, N_out, P):
    """Chart the PLANAR face a plane cut into an axis-aligned box — the analytic
    mount face of a `A ∩ halfspace` / `A ∖ halfspace` wedge (§10). `N_out` is the
    cut face's OUTWARD unit normal (caller sign-corrects for ∩ vs ∖); `P` is any
    point on the plane; `(bmin, bmax)` is the host solid's AABB. The face is the
    plane clipped to the box: intersect the box's 12 edges with the plane, then
    take the intersection polygon's centroid + its extent in the `_axis_basis`
    tangent frame. `_uncharted` if the plane misses the box (< 3 crossings)."""
    N_out = _norm(N_out)
    d = _dot(N_out, P)                                   # plane: N·x = d
    xs, ys, zs = (bmin[0], bmax[0]), (bmin[1], bmax[1]), (bmin[2], bmax[2])
    corners = [(x, y, z) for x in xs for y in ys for z in zs]
    pts = []
    for i, a in enumerate(corners):
        for b in corners[i + 1:]:
            if sum(1 for k in range(3) if abs(a[k] - b[k]) > 1e-12) != 1:
                continue                                 # not a box edge (differ in >1 axis)
            da, db = _dot(N_out, a) - d, _dot(N_out, b) - d
            if (da > 0) != (db > 0) and abs(da - db) > 1e-12:
                t = da / (da - db)
                pts.append(tuple(a[k] + t * (b[k] - a[k]) for k in range(3)))
    if len(pts) < 3:
        return _uncharted("the cut plane does not cross the host solid — no cut face "
                          "to mount on")
    o0 = tuple(sum(p[k] for p in pts) / len(pts) for k in range(3))
    t_u, t_v = _axis_basis(N_out)
    us = [_dot(_sub(p, o0), t_u) for p in pts]
    vs = [_dot(_sub(p, o0), t_v) for p in pts]
    E_u, E_v = max(us) - min(us), max(vs) - min(vs)
    # recentre the origin on the extent box (the chart's (0.5,0.5) = face centre)
    face_c = _add(o0, _add(_mul(t_u, (max(us) + min(us)) / 2),
                           _mul(t_v, (max(vs) + min(vs)) / 2)))

    def smp(u, v):
        o = _add(face_c, _add(_mul(t_u, (u - 0.5) * E_u), _mul(t_v, (v - 0.5) * E_v)))
        return (o, N_out, t_u, t_v)
    return Chart(smp, E_u, E_v, metric=True, simply=True,
                 flat=True, seat=SEAT_PLANE)


def _cylindrical_on_solid(ev, host, facing="outward"):
    base, mat = _peel_xf(host)
    # `cyl |> shell t` hollows the solid to a wall (Solidify, offset inward): the OUTER wall
    # stays at r, a real INNER wall appears at r − t. Peel the Shell to its solid, remember t.
    shell_t = None
    if isinstance(base, G.Shell):
        shell_t = base.thickness
        base, m2 = _peel_xf(base.child)
        mat = mat @ m2
    inner = None
    if isinstance(base, G.Prim) and base.kind in ("cyl", "prism"):
        r = base.params.get("r", 0.5)
        h = base.params.get("h", 1.0)
    elif isinstance(base, G.Extrude) and isinstance(base.profile, G.Prim) \
            and base.profile.kind in ("disc", "annulus"):
        # a disc/annulus extruded into a band IS a cylinder wall (the natural hollow
        # ring collar / solid puck): its OUTER radius is the wall, its extrude depth the
        # height. The wall is metric-rectangular exactly like a `cyl`, so the same chart
        # serves it — closes the `cylindrical on (annulus |> extrude)` build divergence.
        pr = base.profile
        r = pr.params.get("outer", pr.params.get("r", 0.5))
        h = base.height
        inner = pr.params.get("inner")     # a real bore only on an annulus band
    else:
        return _uncharted("cylindrical needs a cylinder/prism host (a `cyl`/`prism`, a "
                          "`disc`/`annulus` extruded into a band, or any of those `|> shell`ed); "
                          "a boolean-hollowed or otherwise-derived solid has no recognized wall")
    if shell_t is not None:
        inner = r - shell_t                # the `shell`ed wall's inner face is a real bore
    if facing == "inward":
        # the INNER bore wall of a hollow host: radius = the bore (annulus inner or r − shell t),
        # and the surface faces the axis (normal flipped inward). A solid host → uncharted.
        if inner is None:
            return _uncharted("`facing:inward` needs a HOLLOW host with a bore — this is a "
                              "solid cylinder (only an outer wall); hollow it with `|> shell t` "
                              "or build it as `annulus … |> extrude` so the inner wall is real")
        r = inner
    flip = -1.0 if facing == "inward" else 1.0
    c = ev._geo_centroid(base)              # LOCAL centroid; `mat` applies the move once
    z0 = c[2] - h / 2

    def smp(u, v):
        th = TAU * (u - 0.5)
        cs, sn = fmath.cos(th), fmath.sin(th)
        o = (c[0] + r * cs, c[1] + r * sn, z0 + v * h)
        n = (flip * cs, flip * sn, 0.0)                 # inner wall faces the axis
        t_u = (flip * -sn, flip * cs, 0.0)              # flip a tangent too → frame stays right-handed
        t_v = (0.0, 0.0, 1.0)
        return (o, n, t_u, t_v)
    ch = Chart(smp, TAU * r, h, metric=True, simply=True, domain_u=DOMAIN_PERIODIC,
               seat=("cylinder", r, flip))
    return ch.transformed(mat) if not mat_is_identity(mat) else ch


def _conical_on_solid(ev, host, facing="outward"):
    base, mat = _peel_xf(host)
    if not (isinstance(base, G.Prim) and base.kind == "cone"):
        return _uncharted("conical needs a cone host")
    if facing == "inward":
        return _uncharted("`facing:inward` has no chartable inner wall on a cone — a hollow "
                          "cone is a boolean (not charted). Mount on the outer wall (default)")
    r0 = base.params.get("r0", 0.5)
    r1 = base.params.get("r1", 0.0)
    h = base.params.get("h", 1.0)
    c = ev._geo_centroid(base)              # LOCAL centroid; `mat` applies the move once
    z0 = c[2] - h / 2
    dr = r1 - r0

    def smp(u, v):
        th = TAU * (u - 0.5)
        cs, sn = fmath.cos(th), fmath.sin(th)
        r = r0 + dr * v
        o = (c[0] + r * cs, c[1] + r * sn, z0 + v * h)
        n = _norm((h * cs, h * sn, -dr))
        t_u = (-sn, cs, 0.0)
        t_v = _norm((dr * cs, dr * sn, h))
        return (o, n, t_u, t_v)
    ch = Chart(smp, TAU * (r0 + r1) / 2, math.hypot(h, dr),
               metric=False, domain_u=DOMAIN_PERIODIC,
               seat=("cone", r0, dr, h, 1.0),
               metric_reason="a cone develops to a wedge — circumference varies "
                             "with height; use `spread`")
    return ch.transformed(mat) if not mat_is_identity(mat) else ch


def _spherical_on_solid(ev, host, facing="outward"):
    base, mat = _peel_xf(host)
    if not (isinstance(base, G.Prim) and base.kind == "sphere"):
        return _uncharted("spherical needs a sphere host")
    if facing == "inward":
        return _uncharted("`facing:inward` has no chartable inner wall on a sphere — a hollow "
                          "sphere is a boolean (not charted). Mount on the outer face (default)")
    r = base.params.get("r", 0.5)
    c = ev._geo_centroid(base)              # LOCAL centroid; `mat` applies the move once

    def smp(u, v):
        phi = TAU * (u - 0.5)
        psi = math.pi * v
        sp, cp = fmath.sin(psi), fmath.cos(psi)
        cs, sn = fmath.cos(phi), fmath.sin(phi)
        dir_ = (sp * cs, sp * sn, cp)
        o = _add(c, _mul(dir_, r))
        t_u = (-sn, cs, 0.0)
        t_v = (cp * cs, cp * sn, -sp)
        return (o, dir_, t_u, t_v)
    ch = Chart(smp, TAU * r, math.pi * r, metric=False,
               domain_u=DOMAIN_PERIODIC, domain_v=DOMAIN_POLES,
               seat=("sphere", r, 1.0),
               metric_reason="a sphere is doubly-curved — no metric chart; use `spread`")
    return ch.transformed(mat) if not mat_is_identity(mat) else ch


def mat_is_identity(mat):
    ident = G.Mat4().m
    return all(abs(a - b) < 1e-12 for a, b in zip(mat.m, ident))


# ---- ribbons / shells (ruled surfaces) ------------------------------------ #
def exact_or_sampled_length(ev, geo, pts):
    """The EXTENT of a path-like value: its exact arc length from the pieces
    (spec §3.7.1), or the sampled polyline's length when the exact read is
    refused.

    The extent is the DENOTATION — what a metric coordinate divides by, what
    `_axis_positions` spaces seats along, what `contains` bounds. The chart's
    interior samplers keep walking the polyline for now: they must land on the
    realized mesh, and the realizer still tessellates at the D2 constants. So the
    extent becomes resolution-free here and the surface EVALUATION follows in D5,
    when the realizer takes its resolution as a parameter. The residual between
    them is the chord defect of today's constants (0.0714 % on a 48-segment
    circle) and it shrinks to zero as that parameter rises — which is exactly the
    property this phase exists to buy."""
    L = _curve.path_length(ev._geo_path_pieces(geo))
    if L is not None:
        return L
    return sum(math.dist(a, b) for a, b in zip(pts, pts[1:])) if pts else 0.0


def path_or_edge_length(ev, geo):
    """`length(geo)`: the arc length of a path, or of an edge of a solid whose form is known
    exactly (`edges.rs::path_or_edge_length`)."""
    if isinstance(geo, G.Edges):
        return _edge_length(ev, geo)
    base, mat = _peel_xf(geo)
    if isinstance(base, G.Prim) and base.kind == "annulus":
        raise _length_error(vocab.LENGTH_RING)
    if isinstance(base, G.Prim) and base.kind == "polygon":
        pts = [mat.xform_point((*p[:2], 0.0)) for p in base.params["pts"]]
        return sum(math.dist(a, b) for a, b in zip(pts, pts[1:] + pts[:1]))
    L = _curve.path_length(ev._geo_path_pieces(geo))
    if L is None:
        raise _length_error(vocab.LENGTH_UNKNOWN)
    return L


def _length_error(msg):
    from .evaluator import EvalError
    return EvalError(msg)


def _edge_length(ev, e):
    if e.by not in ("boundary", "shared") or e.index is not None:
        n = 1 if e.index is not None else ev._edges_count(e)
        raise _length_error(vocab.LENGTH_UNKNOWN if n == 1 else vocab.length_many(n))
    rims = [_rim(ev, x) for x in ([e] if e.by == "boundary" else [e.child, e.other])]
    if any(r is None for r in rims):
        raise _length_error(vocab.LENGTH_UNKNOWN)
    if e.by == "boundary":
        (kind, r), = rims
        L = _curve.path_length(r) if kind == "circle" else \
            sum(math.dist(a, b) for a, b in zip(r, r[1:] + r[:1]))
    else:
        (ka, a), (kb, b) = rims
        if ka == "circle" or kb == "circle":
            raise _length_error(vocab.LENGTH_UNKNOWN)
        near = 1e-9 * max(abs(c) for p in a + b for c in p)
        both = [p for p in a if any(math.dist(p, q) <= near for q in b)]
        if len(both) != 2:
            raise _length_error(vocab.LENGTH_NO_EDGE if len(both) < 2 else vocab.LENGTH_UNKNOWN)
        L = math.dist(*both)
    return L if e.span is None else L * abs(float(e.span[1]) - float(e.span[0]))


def _rim(ev, e):
    """The rim of a flat face of a box, as ("corners", its 4 corners), or of a `cyl` or a `cone`, as
    ("circle", its pieces and their matrix). None for each other face."""
    sel = getattr(e, "child", None)
    if e.by != "boundary" or e.index is not None or e.span is not None \
            or not isinstance(sel, G.SurfaceSel) or sel.kind != "planar":
        return None
    base, mat = sel.host, G.Mat4()
    while isinstance(base, G.Xf):
        base, mat = base.child, mat @ base.mat
    if not isinstance(base, G.Prim) or base.kind not in ("box", "cyl", "cone"):
        return None
    if base.kind == "box":
        ch = surface_chart(ev, sel)
        if not ch.charted:
            return None
        return "corners", [ch.sample(u, v)[0] for u, v in ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))]
    n = _norm(tuple(float(c) for c in sel.params.get("normal") or (0.0, 0.0, 1.0)))
    if abs(n[0]) > 1e-6 or abs(n[1]) > 1e-6:
        return None
    q = base.params
    r = q["r"] if base.kind == "cyl" else q["r1" if n[2] > 0 else "r0"]
    z = 0.5 * q["h"] * (1.0 if n[2] > 0 else -1.0)
    return "circle", ([G.Arc((0.0, 0.0, z), float(r), 0.0, 2.0 * math.pi, (1.0, 0.0, 0.0), (0.0, 1.0, 0.0))], mat)


def _meridian_exact(ev, prof, mer):
    """The exact meridian read of a revolve profile: `(length, (rmin, rmax),
    (zmin, zmax))`, or None when the profile is not a meridian this phase can
    read exactly.

    A revolve profile is a MERIDIAN when it lies in a half-plane bounded by the
    Z axis. There the map Φ(x, y, z) = (hypot(x, y), z) is an ISOMETRY on the
    curve, so the meridian's arc length IS the profile's own 3-D arc length, and
    the radius `r` is the LINEAR functional `n̂·p` for the half-plane's radial
    direction n̂ — which `curve.path_linear_range` ranges exactly over every
    piece kind. Measured 2026-08-02: all 14 corpus meridian reads satisfy this.

    n̂ comes from the piece ENDPOINTS (exact curve points, not samples): the one
    furthest from the axis, over the list of every piece's START in piece order
    followed by every piece's END in piece order, with the FIRST maximum winning
    a tie. The order is normative — a tie must break the same way in both front
    ends. The half-plane claim is then VERIFIED, not assumed: the perpendicular
    functional's range must vanish and the radial range must stay
    non-negative."""
    got = _meridian_pieces(ev, prof)
    rd = _curve.exact_read(got)
    if rd is None:
        return None
    pieces, mat, _s = rd
    ends = [mat.xform_point(_curve.piece_start(p)) for p in pieces]
    ends += [mat.xform_point(_curve.piece_end(p)) for p in pieces]
    far = max(ends, key=lambda p: math.hypot(p[0], p[1]))
    rad = math.hypot(far[0], far[1])
    if rad == 0.0:
        return None                       # the whole profile sits ON the axis
    n = (far[0] / rad, far[1] / rad, 0.0)
    perp = (-n[1], n[0], 0.0)
    off = _curve.path_linear_range(got, perp)
    rng = _curve.path_linear_range(got, n)
    zr = _curve.path_linear_range(got, (0.0, 0.0, 1.0))
    if off is None or rng is None or zr is None:
        return None
    if max(abs(off[0]), abs(off[1])) > MERIDIAN_PLANARITY_REL * rad:
        return None                       # not planar with the axis
    if rng[0] < 0.0:
        return None                       # the profile crosses the axis — Φ folds
    return (_curve.path_length(got), rng, zr)


def _seat_piece_coeffs(pc):
    """The stored coefficients of one piece — what the axial-plane gate tests."""
    if isinstance(pc, G.Line):
        return (pc.a, pc.b)
    if isinstance(pc, G.Arc):
        return (pc.center, pc.u, pc.v)
    if isinstance(pc, G.QuadBez):
        return (pc.p0, pc.p1, pc.p2)
    if isinstance(pc, G.Cubic):
        return (pc.c0, pc.c1, pc.c2, pc.c3, pc.end)
    raise TypeError(f"unknown piece kind {type(pc).__name__}")


_REVOLVE_SEAT_DECLINE = ("the profile is off the +x axial half-plane, or "
                          "crosses the axis")


def _revolve_seat(ev, prof, sigma):
    """The tier-2 host descriptor of a `revolve` profile (opsem §5.4): a pair
    `(seat, reason)` — `seat` is None and `reason` names the decline
    (I-SEAT-APPROX, DECISIONS.md "§F.1 closed") when this profile does not
    mint one.

    THE AXIAL-PLANE GATE. `Φ(x, y, z) = (hypot(x, y), z)` maps any profile to a
    meridian, but it is not kind-preserving: a Line off the axial plane maps to
    a HYPERBOLA in (r, z) and a Cubic maps worse. Inside the +x half of the xz
    plane `Φ` is the identity on x — `r = x`, `z = z`, no arithmetic — so the
    baked pieces ARE the meridian pieces and every kind survives.

    The test is EXACT: every stored coefficient carries a `y` of exactly 0.0,
    and every piece's exact x range stays ≥ 0. A profile in another axial
    half-plane meets the same geometry through a rotation, but no float test of
    that rotation is exact, so tier 2 declines it — silently, to §E."""
    rd = _curve.exact_read(ev._geo_path_pieces(prof))
    if rd is None:
        return None, _REVOLVE_SEAT_DECLINE
    pieces = _curve.transform_pieces(rd[0], rd[1])
    if not pieces:
        return None, _REVOLVE_SEAT_DECLINE
    for pc in pieces:
        for c in _seat_piece_coeffs(pc):
            if c[1] != 0.0:
                return None, _REVOLVE_SEAT_DECLINE
        if _curve.piece_linear_range(pc, (1.0, 0.0, 0.0))[0] < 0.0:
            return None, _REVOLVE_SEAT_DECLINE
    return ("revolve", pieces, sigma, 0.0, 1.0), ""


NO_WIDTH = ("the profile of this ribbon has no width across the rail — a sweep reads the x and the y "
            "of a profile, so draw it there: `segment((-0.5, 0, 0), (0.5, 0, 0))`")


def _open_section(ev, prof):
    """The open profile of a ribbon in the frame of the section: its points `(x, y)`, its exact
    length, and `at(v)` with its exact tangent, or None. With no profile: the unit chord round
    the rail, for `rail_chart`. The sweep drops the z of a profile, so the length does too, and
    it is 0 for a profile that runs along the rail."""
    pts = (ev._geo_path_pts(prof) if prof is not None else None) or []
    if len(pts) < 2:
        return [(-0.5, 0.0), (0.5, 0.0)], 1.0, None
    sec = [(p[0], p[1]) for p in pts]
    if any(p[2] for p in pts):
        return sec, sum(math.dist(a, b) for a, b in zip(sec, sec[1:])), None
    read = _curve.PathRead.of(ev._geo_path_pieces(prof))
    return sec, exact_or_sampled_length(ev, prof, pts), None if read is None else read.at


def rail_chart(ev, rail):
    """The chart of a path: `sample(u, 0.5)` is `(point, up, along, left)`, at `u` of its arc
    length."""
    pts = getattr(rail, "pts", None) or []
    if len(pts) < 2:
        return _uncharted("sweep ribbon has a degenerate rail")
    at, length, width, _, _ = _ribbon(ev, rail, pts, None, None)
    return Chart(at, length, width, metric=True, simply=True,
                 domain_u=DOMAIN_PERIODIC if _closed_loop(pts) else DOMAIN_BOUNDED)


def _sweep_ribbon(ev, sweep, facing="outward"):
    pts = getattr(sweep.rail, "pts", None) or []
    if len(pts) < 2:
        return _uncharted("sweep ribbon has a degenerate rail")
    # A CLOSED section (a circle, a rect) sweeps to a TUBE: a `circle`-swept shell Surface has the
    # chart of `tubular on` a solid tube. An OPEN profile sweeps to the flat ribbon below, with the
    # same order: `u` across the profile, `v` along the rail.
    tube = _sweep_tube(ev, sweep, facing)
    if isinstance(tube, str):
        return _uncharted(tube)
    if tube is not None:
        return tube.chart()
    got = _ribbon(ev, sweep.rail, pts, sweep.up, sweep.profile, sweep.pivot)
    if isinstance(got, str):
        return _uncharted(got)
    at, length, W, knots, exact = got

    def smp(u, v):
        o, n, t, _across = at(v, u)
        return (o, n, _norm(_cross(t, n)), t)       # the front keeps its side, so `t̂_u` turns
    return Chart(smp, W, length, metric=True, simply=True, rail=(knots, exact),
                 domain_v=DOMAIN_PERIODIC if _closed_loop(pts) else DOMAIN_BOUNDED)


def _ribbon(ev, rail, pts, up, profile, pivot=False):
    """The strip that the open `profile` makes along `rail`: its sample `at(s, w)` at `s` of the rail
    and `w` of the profile, both by length, `(point, normal, along, across)`; the two lengths; and
    `Chart.rail`. A sentence says why there is none."""
    # parallel-transport section frames at each rail point (matches the realizer's
    # frame law): profile +X = ref×t, profile +Y = t×u.
    frames = _rail_frames(ev, rail, pts, up)
    seglen = [math.dist(a, b) for a, b in zip(pts, pts[1:])]
    total = sum(seglen) or 1.0            # the WALK total (`rail_at` steps this)
    # the DENOTATION — the rail's exact arc length (`exact_or_sampled_length`)
    length = exact_or_sampled_length(ev, rail, pts) or total
    sec, W, exact = _open_section(ev, profile)
    if W < 1e-9:
        return NO_WIDTH
    per = [math.dist(a, b) for a, b in zip(sec, sec[1:])]
    perim = sum(per) or 1.0               # the WALK total of the profile

    def sec_at(w):
        """The point (x, y) of the profile at `w` of its length, and its direction there. The
        point is on the samples, as the wall is. The direction is the exact one."""
        target = max(0.0, min(1.0, w)) * perim
        acc = 0.0
        for i, d in enumerate(per):
            if acc + d >= target or i == len(per) - 1:
                f = (target - acc) / d if d > 1e-12 else 0.0
                a, b = sec[i], sec[i + 1]
                d = _sub((*b, 0.0), (*a, 0.0)) if exact is None else exact(max(0.0, min(1.0, w)))[1]
                return ((a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f),
                        _norm((d[0], d[1], 0.0)))
            acc += d

    def at(s, w):
        P, (pu, pv, eu, ev_), t = _rail_at(pts, frames, seglen, total, pivot, s)
        (x, y), (dx, dy, _) = sec_at(w)
        o = _add(P, _add(_mul(pu, x), _mul(pv, y)))
        across = _add(_mul(eu, dx), _mul(ev_, dy))
        return (o, _norm(_cross(t, across)), t, across)     # normal = rail × profile
    knots = [0.0]
    for d in seglen:
        knots.append(knots[-1] + d / total)
    knots[-1] = 1.0
    return at, length, W, knots, length / total


def _rail_at(rail, frames, seglen, total, pivot, s):
    """`(point, axes, tangent)` at `s` of the walk of a rail, with the axes of `frame_law.between`."""
    # Bounds-clamp only — the evaluator's `_require_finite_uv` mint-point guard (evaluator.py)
    # refuses a non-finite coordinate before `Chart.sample` calls this (RESEARCH.md).
    target = max(0.0, min(1.0, s)) * total
    acc = 0.0
    for i, d in enumerate(seglen):
        if acc + d >= target or i == len(seglen) - 1:
            f = (target - acc) / d if d > 1e-12 else 0.0
            t = _norm(_sub(rail[i + 1], rail[i]))
            return _lerp_dir(rail[i], rail[i + 1], f), _frame_law.between(frames[i], frames[i + 1], f, t, pivot), t
        acc += d


def _lerp_dir(a, b, f):
    return (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f)


class Tube:
    """One side wall of a body that a closed outline makes along a rail: a sweep, an `extrude`, a
    `prism`. `walls[0]` is the outline that the wall follows, and the others are the rest of the
    outlines of the section (the bore of square tubing, or its outer wall)."""

    def __init__(self, walls, flip, frames, rail, length, pivot=False):
        self.walls, self.flip = walls, flip         # lists of pieces; −1.0 for the wall of a bore
        self.frames, self.rail = frames, rail       # `(P, e_u, e_v)` at each point of the rail
        self.length = length                        # the exact length of the rail
        self.pivot = pivot                          # `corner: pivot`

    def outline(self):
        """The outline of the first section, in the frame of the body, and its sample counts."""
        P, eu, ev_ = self.frames[0]
        t = _cross(eu, ev_)
        mat = G.Mat4([eu[0], ev_[0], t[0], P[0], eu[1], ev_[1], t[1], P[1],
                      eu[2], ev_[2], t[2], P[2], 0.0, 0.0, 0.0, 1.0])
        flat = G.Mat4([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0])
        return (_curve.transform_pieces(_curve.transform_pieces(self.walls[0], flat), mat),
                [_curve.canonical_steps(pc) for pc in self.walls[0]])

    def grid(self, k):
        """The facets of the wall `k`: `{"cols": n, "at": [...]}`, as `_loft_grid`."""
        sec = _curve.sample_pieces(self.walls[k])
        return {"cols": len(sec) - 1,
                "at": [_add(P, _add(_mul(eu, p[0]), _mul(ev_, p[1])))
                       for P, eu, ev_ in self.frames for p in sec]}

    def chart(self):
        """`u` ROUND the outline (periodic, by arc length from its start), `v` ALONG the rail
        (periodic when the rail closes: a torus), and the normal away from the material. The
        section rides the frames of the realizer, so the chart is on the realized mesh.

        The seam of a torus with a circle rail: `u = 0` is the INNER equator, on the side of the
        centre of the rail, `u = 0.25` the top, `u = 0.5` the OUTER equator, `u = 0.75` the bottom."""
        row, frames, rail, flip = self.walls[0], self.frames, self.rail, self.flip
        steps = [_curve.canonical_steps(pc) for pc in row]
        sec2d = [(p[0], p[1]) for p in _curve.sample_pieces(row)[:-1]]
        n = len(sec2d)
        where = [(pc, m, c) for pc, c in zip(row, steps) for m in range(c)]
        area = sum(sec2d[i - 1][0] * sec2d[i][1] - sec2d[i][0] * sec2d[i - 1][1] for i in range(n))
        out = flip if area >= 0.0 else -flip            # the outside of the outline
        seglen = [math.dist(a, b) for a, b in zip(rail, rail[1:])]
        total = sum(seglen) or 1.0                      # the WALK totals, of the samples
        per = [math.dist(sec2d[i], sec2d[(i + 1) % n]) for i in range(n)]
        perim = sum(per) or 1.0
        # the EXTENTS are the exact curve's (spec §3.7.1)
        E_u = _curve.path_length((row, G.Mat4())) or perim
        E_v = self.length or total

        def sec_at(u):
            """The point of the outline at `u`, and the exact direction of its piece there."""
            target = max(0.0, min(1.0, u)) * perim
            acc = 0.0
            for i in range(n):
                d = per[i]
                if acc + d >= target or i == n - 1:
                    f = (target - acc) / d if d > 1e-12 else 0.0
                    a, b = sec2d[i], sec2d[(i + 1) % n]
                    pc, m, c = where[i]
                    way = _curve.piece_deriv(pc, (m + f) / c)
                    return ((a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f),
                            _norm((way[0], way[1], 0.0)))
                acc += d

        def smp(u, v):
            P, (pu, pv, eu, ev_), t = _rail_at(rail, frames, seglen, total, self.pivot, v)
            (x, y), (dx, dy, _) = sec_at(u)
            o = _add(P, _add(_mul(pu, x), _mul(pv, y)))
            nrm = _norm(_add(_mul(eu, dy * out), _mul(ev_, -dx * out)))
            # `t` is a chord of the samples of the rail. It leans by up to half a step, and a frame
            # that leans shears the part on it.
            t_v = _norm(_sub(t, _mul(nrm, _dot(t, nrm))))
            return (o, nrm, _norm(_cross(t_v, nrm)), t_v)
        closed = _closed_loop(rail)
        ch = Chart(smp, E_u, E_v, metric=False, domain_u=DOMAIN_PERIODIC,
                   domain_v=DOMAIN_PERIODIC if closed else DOMAIN_BOUNDED,
                   metric_reason="a swept tube is doubly-curved — use `spread`")
        ch.bends = Bends(frames, seglen, sec2d, per, E_v, E_u, closed, self.pivot)
        return ch


def _walls(region, facing, what):
    """The outlines of the section `region`, with the one that `facing:` asks for in front, and the
    side of the material. A sentence says why there is none."""
    got = _loft.outlines(region)
    if isinstance(got, str):
        return f"the section of this {what} {got}, so its sides have no coordinates"
    outer, holes = got
    if facing != "inward":
        return [outer] + holes, 1.0
    if not holes:
        return (f"`facing: inward` needs a HOLLOW section, and the section of this {what} has no hole: "
                "it has only an outer wall")
    if len(holes) > 1:
        return f"the section of this {what} has {len(holes)} holes, so `facing: inward` names no one wall"
    return [holes[0], outer], -1.0


def _sweep_tube(ev, sweep, facing="outward"):
    """The `Tube` of a sweep with a CLOSED section. None for an OPEN profile, which sweeps to a
    ribbon; a sentence where the wall has no coordinates."""
    rail = list(getattr(sweep.rail, "pts", None) or [])
    base = _peel_xf(sweep.profile)[0]
    if len(rail) < 2 or isinstance(base, tuple) or \
            isinstance(base, G.Path) and not _closed_loop(ev._geo_path_pts(sweep.profile) or []):
        return None
    got = _walls(sweep.profile, facing, "sweep")
    if isinstance(got, str):
        return got
    return Tube(got[0], got[1], _rail_frames(ev, sweep.rail, rail, sweep.up), rail,
                exact_or_sampled_length(ev, sweep.rail, rail), sweep.pivot)


def _straight_tube(ev, base, facing):
    """The `Tube` of an `extrude` or a `prism`: its section along a straight rail."""
    if isinstance(base, G.Prim):
        region, h = G.Prim("ngon", {"sides": base.params["sides"], "r": base.params["r"]}), base.params["h"]
        P, n = (0.0, 0.0, ev._geo_centroid(base)[2] - h / 2), (0.0, 0.0, 1.0)
        what = "prism"
    else:
        region, h, what = base.profile, base.height, "extrude"
        end = _extrude_end_cap(ev, base, "end")
        if end is None:
            return "the section of this extrude has no measured extent, so its sides have no coordinates"
        n = end.sample(0.5, 0.5)[1]
        P = None
    got = _walls(region, facing, what)
    if isinstance(got, str):
        return got
    walls, flip = got
    x = (1.0, 0.0, 0.0) if abs(n[0]) < 0.9 else (0.0, 1.0, 0.0)
    eu = _norm(_sub(x, _mul(n, _dot(x, n))))
    ev_ = _cross(n, eu)
    if P is None:
        P = _mul(n, _dot(n, _curve.sample_pieces(walls[0])[0]))
        into = G.Mat4([*eu, 0.0, *ev_, 0.0, *n, 0.0, 0.0, 0.0, 0.0, 1.0])
        walls = [_curve.transform_pieces(w, into) for w in walls]
    rail = [P, _add(P, _mul(n, h))]
    return Tube(walls, flip, [(p, eu, ev_) for p in rail], rail, h)


class Bends:
    """How a tube bends: `f(s, w)` is the length on the wall for one metre of the rail, at `s`
    metres of the rail and `w` metres round the section, and `E_s` and `E_w` are the whole lengths. `f = 1 − κ(s)·p(w)`: `κ` is the
    curvature of the rail in the frame of the section, and `p` the point of the section."""

    def __init__(self, frames, seglen, sec, per, E_s, E_w, closed, pivot=False):
        ku, kv = E_s / (sum(seglen) or 1.0), E_w / (sum(per) or 1.0)
        self.E_s, self.E_w, self.closed = E_s, E_w, closed
        self.sec, self.ws, acc = sec, [0.0], 0.0
        self.ss = [0.0]
        for d in per:
            acc += d
            self.ws.append(acc * kv)
        # the turn of the rail at each of its points, spread over half a step on each side. A
        # rail that turns by more than 0.35 at one point has a corner there. With `corner: pivot` each
        # corner of the rail is one: the wall fans out on one side of it and folds on the other
        m = len(seglen)
        dirs = [_norm(_sub(b[0], a[0])) for a, b in zip(frames, frames[1:])]
        self.bends, self.corners, self.leans, at = [], [], [], 0.0
        for i in range(m + 1):
            before, after = i - 1, i
            if closed and i in (0, m):
                before, after = m - 1, 0
            if 0 <= before and after < m:
                turn = _sub(dirs[after], dirs[before])
                half = 0.5 * min(seglen[before], seglen[after]) * ku
                _p, e1, e2 = frames[i]
                k = (_dot(turn, e1) / (2.0 * half), _dot(turn, e2) / (2.0 * half))
                if _dot(turn, turn) > 0.1225 or pivot and _frame_law.is_mitered(frames[i]):
                    self.corners.append(at)
                    self.leans.append(None if pivot else (
                        seglen[before] * ku, [_dot(e, dirs[before]) for e in (e1, e2)],
                        seglen[after] * ku, [_dot(e, dirs[after]) for e in (e1, e2)]))
                elif k != (0.0, 0.0):
                    self.bends.append((at - half, at + half, k))
            if i < m:
                at += seglen[i] * ku
                self.ss.append(at)

    def transformed(self, _mat, k):
        """The same tube at `k` times the size."""
        out = object.__new__(Bends)
        out.E_s, out.E_w, out.closed = self.E_s * k, self.E_w * k, self.closed
        out.sec = [(x * k, y * k) for x, y in self.sec]
        out.ws, out.ss = [w * k for w in self.ws], [s * k for s in self.ss]
        out.corners = [c * k for c in self.corners]
        out.leans = [at and (at[0] * k, at[1], at[2] * k, at[3]) for at in self.leans]
        out.bends = [(lo * k, hi * k, (a / k, b / k)) for lo, hi, (a, b) in self.bends]
        return out

    def legs(self, s0):
        """The miters at the two ends of the run of the rail that holds `s0`: `(c, len, a)` at the
        corner before it and `(c, len, b)` at the one after it, or None (see `run_lean`)."""
        turns = (-1, 0, 1) if self.closed else (0,)
        at = [(c + k * self.E_s, n) for c, n in zip(self.corners, self.leans) for k in turns]
        lo = max((x for x in at if x[0] <= s0), key=lambda x: x[0], default=None)
        hi = min((x for x in at if x[0] > s0), key=lambda x: x[0], default=None)
        return (lo and lo[1] and (lo[0], *lo[1][2:]), hi and hi[1] and (hi[0], *hi[1][:2]))

    def section(self, w):
        """The point of the section at `w`, and its direction there."""
        w = w - self.E_w * math.floor(w / self.E_w)
        lo, hi = 0, len(self.sec)
        while hi - lo > 1:
            mid = (lo + hi) // 2
            if self.ws[mid] <= w:
                lo = mid
            else:
                hi = mid
        a, b = self.sec[lo], self.sec[(lo + 1) % len(self.sec)]
        d = self.ws[lo + 1] - self.ws[lo]
        t = (w - self.ws[lo]) / d if d > 0.0 else 0.0
        dx, dy = b[0] - a[0], b[1] - a[1]
        k = 1.0 / d if d > 0.0 else 0.0
        return a[0] + dx * t, a[1] + dy * t, dx * k, dy * k

    def curve(self, s):
        """`κ` at `s` metres of the rail."""
        if self.closed:
            s = s - self.E_s * math.floor(s / self.E_s)
        x = y = 0.0
        for lo, hi, (a, b) in self.bends:
            if lo <= s < hi or self.closed and (lo <= s - self.E_s or s + self.E_s < hi):
                x, y = a, b
                break
        return x, y

    def f(self, s, w):
        """`(f, ∂f/∂w)`."""
        a, b = self.curve(s)
        if a == 0.0 and b == 0.0:
            return 1.0, 0.0
        x, y, dx, dy = self.section(w)
        return 1.0 - a * x - b * y, -a * dx - b * dy


LAW_NO_CHART = ("a mark, one side or a place on the sides of a sweep with `scale:` or `twist:` is not implemented "
                "yet. A `finish` of all the sides works. Put a part on an end cap, or on a frame of the rail (`rail @ s`)")


_OTHER_SIDE = {"sphere": "`spherical on` it", "box": "`planar(normal: …) on` it, which names one flat side"}
_ONE_SIDE = ("this body has no corner round it, so it has ONE side all round. Leave out `direction:`")


def side_wall(ev, host, facing="outward", way=None):
    """`tubular on s`: the sides of a body that an outline makes along a way, with no end cap. It is
    `(mat, kind, what)`: `kind` is `"tube"` with its `Tube`, `"loft"` with its base, or `"chart"`
    with the chart of a round primitive. A sentence says why there is none (op-sem §3.8)."""
    base, mat = _peel_xf(host)
    if isinstance(base, G.Sweep) and base.rail:
        if base.law:
            return LAW_NO_CHART
        tube = _sweep_tube(ev, base, facing)
        if tube is None:
            return ("`tubular` needs a CLOSED section. An OPEN section sweeps to a ribbon: mount on "
                    "that ribbon directly")
        return tube if isinstance(tube, str) else (mat, "tube", tube)
    if isinstance(base, (G.Loft, G.LoftN)):
        sections = base.sections if isinstance(base, G.LoftN) else [base.a, base.b]
        if not _loft.capped(sections):
            return ("this `loft` joins outlines, so it is a surface already: mount on the loft "
                    "itself, without `tubular`")
        if facing == "inward":
            return "`facing: inward` needs a HOLLOW section, and a loft has only an outer wall"
        return mat, "loft", base
    round_ = _round_wall(ev, host, base, facing)
    if round_ is not None:
        if not round_[1].charted:
            return round_[1].reason
        return _ONE_SIDE if way is not None else (G.Mat4(), "chart", round_)
    if isinstance(base, G.Extrude) and _loft.is_region(base.profile) \
            or isinstance(base, G.Prim) and base.kind == "prism":
        tube = _straight_tube(ev, base, facing)
        return tube if isinstance(tube, str) else (mat, "tube", tube)
    say = _OTHER_SIDE.get(base.kind) if isinstance(base, G.Prim) else None
    return ("`tubular` needs a body that ONE outline makes along a way: a `sweep`, a `loft`, an "
            "`extrude`, a `cyl`, a `cone` or a `prism`" + (f"; for this body write {say}" if say else ""))


def _round_wall(ev, host, base, facing):
    """`(shape, chart)` of the wall of a `cyl` or a `cone`, also as the `extrude` of a round
    section or under a `shell`, or None."""
    under = _peel_xf(base.child)[0] if isinstance(base, G.Shell) else base
    if isinstance(under, G.Prim) and under.kind == "cone":
        return "conical", _conical_on_solid(ev, host, facing)
    if isinstance(under, G.Prim) and under.kind == "cyl" \
            or isinstance(under, G.Extrude) and isinstance(under.profile, G.Prim) \
            and under.profile.kind in ("disc", "annulus"):
        return "cylindrical", _cylindrical_on_solid(ev, host, facing)
    return None


def tubular_on_solid(ev, host, facing="outward", way=None):
    """The chart of `tubular on s`. With `direction:`, of the one side that a ray from the middle of
    the first section meets; `u` and `v` then run over that side alone."""
    got = side_wall(ev, host, facing, way)
    if isinstance(got, str):
        return _uncharted(got)
    mat, kind, what = got
    if kind == "chart":
        return what[1]
    ch = what.chart() if kind == "tube" else surface_chart(ev, what)
    if ch.charted and kind == "loft":
        ch.bends = _net.Lazy(lambda e_u=ch.E_u: _loft_wall(ev, what, e_u))
    if ch.charted and way is not None:
        side = _loft.side_toward(*(what.outline() if kind == "tube" else _loft_outline(what)), way)
        if isinstance(side, str):
            return _uncharted(side)
        ch = _subrange(ch, G.SubSurf(None, side[0], side[1], 0.0, 1.0))
    return ch.transformed(mat) if ch.charted and not mat_is_identity(mat) else ch


def tubular_region(ev, host, facing="outward", way=None):
    """What a finish of `tubular on s` reads beside the planes of the end caps: `{"walls": […]}`, the
    facets of each wall with the named one first, and `"side": [k0, k1]`, the columns of the side
    toward `way`. Empty where the named wall is all of the body between its caps."""
    _mat, kind, what = side_wall(ev, host, facing, way)
    if kind == "chart":
        return {}
    grids = [what.grid(k) for k in range(len(what.walls))] if kind == "tube" else [_loft_grid(ev, what)]
    if way is None and len(grids) == 1:
        return {}
    out = {"walls": [{"cols": g["cols"], "at": [_mat.xform_point(p) for p in g["at"]]} for g in grids]}
    if way is not None:
        row = what.outline() if kind == "tube" else _loft_outline(what)
        out["side"] = list(_loft.side_toward(*row, way)[2:])
    return out


def rail_ends(ev, rail, pts):
    """The exact directions of `rail` at its two ends, where its points `pts` do not hold them."""
    return _frame_law.curve_ends(pts, *(ev._path_at(rail, pts, s)[1] for s in (0.0, 1.0)))


def _rail_frames(ev, rail, pts, up=None):
    """The frames of a sweep along `rail`, at each point of `pts`: those of the realizer."""
    return _frame_law.rail_frames(pts, rail_ends(ev, rail, pts), up, rail_corners(ev, rail, pts))


def rail_corners(ev, rail, pts):
    """The corners of `rail` (`frame_law.corners`), which has the points `pts`."""
    got = ev._geo_path_pieces(rail)
    return _frame_law.corners(pts, _shade.path_sides(_curve.transform_pieces(*got) if got else [], pts))


def _revolve_shell(ev, rev, facing="outward"):
    """A surface of revolution about Z from an open meridian profile."""
    mer = _meridian_pts(ev, rev.profile)
    if len(mer) < 2:
        return _uncharted("revolve shell has a degenerate profile")
    ang = getattr(rev, "angle", TAU) or TAU
    rs = [m[0] for m in mer]
    rmin, rmax = min(rs), max(rs)
    # meridian arc-length param table — the WALK (`mer_at` steps this)
    seg = [math.dist(mer[i], mer[i + 1]) for i in range(len(mer) - 1)]
    total = sum(seg) or 1.0
    # the EXTENTS are the exact meridian's: E_v its arc length, E_u the mean
    # radius swept through `ang` (spec §3.7.1, `_meridian_exact`).
    E_v = total
    got_mer = _meridian_exact(ev, rev.profile, mer)
    if got_mer is not None:
        E_v = got_mer[0] or total
        rmin, rmax = got_mer[1]

    def mer_at(v):
        # bounds-clamp only — non-finite v is refused upstream (`_require_finite_uv`,
        # evaluator.py), so this no longer needs to be NaN-safe.
        target = max(0.0, min(1.0, v)) * total
        acc = 0.0
        for i, d in enumerate(seg):
            if acc + d >= target or i == len(seg) - 1:
                f = (target - acc) / d if d > 1e-12 else 0.0
                r = mer[i][0] + (mer[i + 1][0] - mer[i][0]) * f
                z = mer[i][1] + (mer[i + 1][1] - mer[i][1]) * f
                dr = mer[i + 1][0] - mer[i][0]
                dz = mer[i + 1][1] - mer[i][1]
                return r, z, (dr, dz)
            acc += d
        return mer[-1][0], mer[-1][1], (0.0, 1.0)

    flip = -1.0 if facing == "inward" else 1.0     # inward = the concave (interior) side
    def smp(u, v):
        # θ runs 0 → angle, matching the realizer's SCREW (it lathes from the profile's
        # own position, not centered) AND the sector caps (`_revolve_end_cap`). For a full
        # revolution this is the same ring as any offset; for a SECTOR it puts the wall
        # chart on the actual material span, so u=0 is the start cap and u=1 the end cap.
        th = ang * u
        cs, sn = fmath.cos(th), fmath.sin(th)
        r, z, (dr, dz) = mer_at(v)
        o = (r * cs, r * sn, z)
        t_u = (flip * -sn, flip * cs, 0.0)         # flip a tangent too → frame stays right-handed
        # meridian tangent in 3-D, normal = t_u × t_meridian (outward, or flipped inward)
        t_v = _norm((dr * cs, dr * sn, dz))
        n = _mul(_norm(_cross((-sn, cs, 0.0), t_v)), flip)
        return (o, n, t_u, t_v)
    straight = (rmax - rmin) < 1e-6      # vertical meridian ⇒ cylinder ⇒ metric
    # u wraps a full (τ) revolution; v wraps a CLOSED meridian (circle offset from
    # the axis) → a torus, doubly periodic.
    du = DOMAIN_PERIODIC if abs(ang - TAU) < 1e-6 else DOMAIN_BOUNDED
    dv = DOMAIN_PERIODIC if _closed_loop(mer) else DOMAIN_BOUNDED
    seat, seat_reason = _revolve_seat(ev, rev.profile, flip)
    return Chart(smp, ang * (rmin + rmax) / 2, E_v,
                 metric=straight, domain_u=du, domain_v=dv,
                 metric_reason="a curved/slanted meridian develops non-rectangularly "
                               "— use `spread`",
                 seat=seat, seat_reason=seat_reason)


def _meridian_pieces(ev, prof):
    """The exact curve of a revolve profile. A filled path and a `polygon` have no spine
    (`_geo_path_pieces`), so their curve is the outline that `loft` reads."""
    got = ev._geo_path_pieces(prof)
    if got is None:
        got = _loft.section(prof)
    return None if isinstance(got, str) else got


def _meridian_outline(ev, prof):
    """(r, z) samples of the outline of a revolve profile, `[]` where it has not one outline."""
    pts = ev._geo_path_pts(prof)
    if not pts:
        got = _meridian_pieces(ev, prof)
        pts = [got[1].xform_point(p) for p in _curve.sample_pieces(got[0])] if got else []
    return [(math.hypot(p[0], p[1]), p[2]) for p in pts]


def _meridian_box(ev, prof):
    """Two opposite corners (r, z) of the bounds of a revolve profile that has not one
    outline, such as a region with a hole. The profile lies in a half-plane of the Z axis,
    so the least and the largest |x| and |y| belong to the least and the largest radius."""
    bb = ev._place_box(prof)
    if not bb:
        return []
    (x0, y0, z0), (x1, y1, z1) = bb
    near = [0.0 if a <= 0.0 <= b else min(abs(a), abs(b)) for a, b in ((x0, x1), (y0, y1))]
    far = [max(abs(a), abs(b)) for a, b in ((x0, x1), (y0, y1))]
    return [(math.hypot(*near), z0), (math.hypot(*far), z1)]


def _meridian_pts(ev, prof):
    """(r, z) meridian samples of a revolve profile (distance from Z axis, height)."""
    pts = _meridian_outline(ev, prof)
    if pts:
        return pts
    bb = ev._place_box(prof)
    if bb:
        (x0, _, z0), (x1, _, z1) = bb
        return [(max(abs(x0), abs(x1)), z0), (max(abs(x0), abs(x1)), z1)]
    return []


def _loft_rim(ev, geo):
    """The samples of one `loft(a, b)` profile, with its rounded corners."""
    got = _loft.rounded(geo)
    if got is None:
        return ev._geo_path_pts(geo)
    return [got[1].xform_point(p) for p in _curve.sample_pieces(got[0])]


def _loft_ribbon(ev, loft):
    a, b = _loft_rim(ev, loft.a), _loft_rim(ev, loft.b)
    if not a or not b:
        return _uncharted("loft ribbon needs two open profiles")

    # The two sections are read through the ONE correspondence the realizer reads
    # (`loft.py`), on the canonical samples: a point of the chart lies on the segment
    # between two paired samples of each section, so it lies on the realized quad.
    try:
        closed = _loft.topology(a, b) == "closed"
    except ValueError as exc:
        return _uncharted(str(exc).removeprefix("E-CAP: "))
    if closed:
        pairs = _loft.ring_pairs(a, b)
        if pairs is None:
            return _uncharted(
                "the wall of this loft does not pair its two closed profiles point by "
                "point (they differ in outline, start or direction), so a (u, v) names "
                "no one place on it — give both profiles the same outline, start and "
                "direction")
    else:
        pairs = _loft.sheet_pairs(ev._geo_path_pieces(loft.a) or (_loft.lines(a), G.Mat4()),
                                  ev._geo_path_pieces(loft.b) or (_loft.lines(b), G.Mat4()))
    walk = _loft.Walk(pairs)

    def smp(u, v):
        pa, pb = walk.at(u)
        o = _lerp_dir(pa, pb, v)
        # the tangent along the profile AT `v`, not the first profile's tangent
        a1, b1 = walk.at(min(1.0, u + 1e-3))
        a0, b0 = walk.at(max(0.0, u - 1e-3))
        past, back = _lerp_dir(a1, b1, v), _lerp_dir(a0, b0, v)
        e = _sub(past, _lerp_dir(*walk.at(u + 1e-3 - 1e-7), v))
        f = _sub(_lerp_dir(*walk.at(u - 1e-3 + 1e-7), v), back)
        if 1e-3 <= u <= 1.0 - 1e-3 and _dot(e, f) < 0.98 * math.sqrt(_dot(e, e) * _dot(f, f)):
            # near a corner of the profile: the tangent is the one of its own side
            past = _lerp_dir(*walk.at(u + 1e-7), v)
            back = _lerp_dir(*walk.at(u - 1e-7), v)
        t_u = _norm(_sub(past, back))
        t_v = _norm(_sub(pb, pa))
        n = _norm(_cross(t_u, t_v))
        return (o, n, t_u, t_v)
    # E_u is the first profile's EXACT arc length (spec §3.7.1)
    la = exact_or_sampled_length(ev, loft.a, a)
    # a closed profile (both rings closed) makes u wrap around the band
    du = DOMAIN_PERIODIC if (_closed_loop(a) and _closed_loop(b)) else DOMAIN_BOUNDED
    return Chart(smp, la, 1.0, metric=False, domain_u=du,
                 metric_reason="a loft is generally warped — use `spread`")


def _loft_grid(ev, loft):
    """The facets of the wall of a solid loft: `{"cols": n, "at": [...]}`. Node `i * (n + 1) + k` is
    sample `k` of row `i`."""
    ch, us = surface_chart(ev, loft), _loft_columns(loft)
    n = len(us) - 1
    rows = 1 if isinstance(loft, G.Loft) else \
        (len(loft.curves) - 1) * (1 if loft.ruled else _loft.STEPS)
    return {"cols": n,
            "at": [ch.sample(u if k < n else 0.0, i / rows)[0]
                   for i in range(rows + 1) for k, u in enumerate(us)]}


def _loft_columns(loft):
    """The `u` of each column of these facets."""
    pts = _curve.sample_pieces(*_loft_outline(loft))
    lens = [math.dist(p, q) for p, q in zip(pts, pts[1:])]
    total, us, acc = sum(lens), [0.0], 0.0
    for d in lens:
        acc += d
        us.append(acc / total)
    return us


def _loft_wall(ev, loft, e_u):
    """The same facets with their measures, for a mark on them (`net.Wall`)."""
    grid = _loft_grid(ev, loft)
    n, at = grid["cols"], grid["at"]
    lens = [math.dist(p, q) for p, q in zip(at[:n], at[1:])]
    us = _loft_columns(loft)
    return _net.Wall(n, at, us, e_u or sum(lens), 1 if isinstance(loft, G.LoftN) else -1)


def _loft_outline(loft):
    """The pieces of the first section of `loft` that is not a point, and the sample count of each."""
    if isinstance(loft, G.LoftN):
        rows = _loft.section_samples(loft.curves)
        row = next(c for c, r in zip(loft.curves, rows) if _loft.kind(r) != "point")
        return row, _loft._span_steps(loft.curves, _curve.canonical_steps)
    for s in (loft.a, loft.b):
        got = _loft.rounded(s) or _loft.section(s)
        row = _curve.transform_pieces(*got)
        if _loft.kind(_curve.sample_pieces(row)) != "point":
            break
    return row, [_curve.canonical_steps(pc) for pc in row]


def is_solid_loft(geo):
    """A loft of three or more FILLED sections: a solid, so `@ center` is its centroid."""
    base = _peel_xf(geo)[0]
    return isinstance(base, G.LoftN) and _loft.capped(base.sections)


def _loft_through(ev, loft):
    """The wall of `loft([a, b, c, …])`, read on the exact surface (`loft.Through`). Its
    front is profile × ruling; the front of a solid is its outside."""
    walk = _loft.Through(loft.curves, loft.ruled)
    flip = _loft.capped(loft.sections) and _loft.skin(loft.curves, loft.ruled, True)[3]

    def smp(u, v):
        o, a, b = walk.at(u, v)
        t_u, t_v = _norm(a), _norm(b)
        n = _norm(_cross(t_u, t_v))
        if flip:                                   # one tangent turns with the normal
            t_u, n = _mul(t_u, -1.0), _mul(n, -1.0)
        return (o, n, t_u, t_v)
    # E_u is the first profile's EXACT arc length (spec §3.7.1)
    la = exact_or_sampled_length(ev, loft.sections[0],
                                 _loft.section_samples(loft.curves)[0])
    return Chart(smp, la, 1.0, metric=False,
                 domain_u=DOMAIN_PERIODIC if walk.closed else DOMAIN_BOUNDED,
                 metric_reason="a loft is generally warped — use `spread`")


# --------------------------------------------------------------------------- #
#  Dispatch                                                                   #
# --------------------------------------------------------------------------- #
def _rounded_chart(ch, pieces):
    """The chart of a rounded region, from the chart `ch` of the sharp one: the same axes,
    and the box of the rounded outline `pieces`. The chart of a region is affine."""
    if not ch.charted:
        return ch

    def corner(c):
        o, a, b = (c.sample(u, v)[0] for u, v in ((0.0, 0.0), (1.0, 0.0), (0.0, 1.0)))
        return o, _sub(a, o), _sub(b, o)
    o, du, dv = corner(ch)
    n = _cross(du, dv)
    box = []
    for w in (_cross(dv, n), _cross(n, du)):           # the dual axes: u and v of a point
        w = _mul(w, 1.0 / _dot(n, n))
        ends = [_curve.piece_linear_range(pc, w, -_dot(o, w)) for pc in pieces]
        box += [min(e[0] for e in ends), max(e[1] for e in ends)]
    if any(abs(x - y) > 1e-12 for x, y in zip(box, (0.0, 1.0, 0.0, 1.0))):
        ch = _subrange(ch, G.SubSurf(None, *box))
        o, du, dv = corner(ch)
    ring = _curve.sample_pieces(pieces)
    ch._contains = lambda u, v: _loft.in_region(
        ring, _add(o, _add(_mul(du, u), _mul(dv, v))))
    return ch


def surface_chart(ev, geo, facing="outward"):
    """Resolve a surface value to its Chart (opsem §3.8).  `ev` is the evaluator
    (for its analytic geometry measurers). `facing` is the inner/outer side asked for
    when the surface is mounted DIRECTLY (a `revolve` shell / `sweep` tube), carried from
    the mount combinator's `facing:` arg; a SELECTOR host carries its own `facing:` in
    `params` (which wins)."""
    # sub-range wrapper: restrict + rescale the parent chart
    if isinstance(geo, G.SubSurf):
        parent = surface_chart(ev, geo.base, facing)
        return _subrange(parent, geo)
    if isinstance(geo, G.SideRef):
        parent = surface_chart(ev, geo.base, facing)
        return _side(parent, geo.side)
    if _loft.is_rounded(geo):
        return _rounded_chart(surface_chart(ev, geo.child, facing), _loft.rounded(geo)[0])
    if isinstance(geo, (G.Xf, G.Bevel)):
        if _loft.rounded(geo) is not None:
            ch = surface_chart(ev, geo.child, facing)
            return ch.transformed(geo.mat) if ch.charted else ch
        # peel transforms AND a cosmetic bevel/round off a surface VALUE (`quad |> bevel`,
        # `face |> move`), same as the solid-host resolvers do — else a beveled surface
        # silently drops its mounted parts (the bevel is an edge treatment, not a new chart).
        base, mat = _peel_xf(geo)
        ch = surface_chart(ev, base, facing)
        return ch.transformed(mat) if ch.charted else ch
    if isinstance(geo, G.SurfaceSel):
        if geo.kind == "planar":
            return _planar_on_solid(ev, geo.host, geo.params.get("normal", (0, 0, 1)))
        if geo.kind == "cap":
            return _cap_on_solid(ev, geo.host, geo.params.get("end", "end"))
        if geo.kind == "caps":
            return _uncharted("`caps` names BOTH end caps — mount a single seat with "
                              "`cap on X at:start|end`; `caps` is for finishing both ends "
                              "at once")
        fc = geo.params.get("facing", facing)          # selector `facing:` wins, else combinator's
        if geo.kind == "cylindrical":
            return _cylindrical_on_solid(ev, geo.host, fc)
        if geo.kind == "conical":
            return _conical_on_solid(ev, geo.host, fc)
        if geo.kind == "spherical":
            return _spherical_on_solid(ev, geo.host, fc)
        if geo.kind == "tubular":
            return tubular_on_solid(ev, geo.host, fc, geo.params.get("direction"))
        return _uncharted(f"unknown surface selector {geo.kind}")
    if isinstance(geo, G.Prim):
        if geo.kind in vocab.SURFACE_PRIM_KINDS:
            return _flat_chart(ev, geo)
        return _uncharted(f"a {geo.kind} is a solid, not a mountable surface")
    if isinstance(geo, G.Sweep):
        return _uncharted(LAW_NO_CHART) if geo.law else _sweep_ribbon(ev, geo, facing)
    if isinstance(geo, G.Revolve):
        return _revolve_shell(ev, geo, facing)
    if isinstance(geo, G.Loft):
        return _loft_ribbon(ev, geo)
    if isinstance(geo, G.LoftN):
        return _loft_through(ev, geo)
    if isinstance(geo, G.Faces):
        # `faces from <halfspace>` — the single PLANAR cut face charts analytically
        # (plane clipped to the host bbox). A general cutter has no single planar face.
        if isinstance(geo.cut, str):            # a halfspace that couldn't resolve (inline / no cut)
            return _uncharted(geo.cut)
        if geo.cut is not None:
            (N_out, P, aabb) = geo.cut
            return _planar_cut_chart(aabb[0], aabb[1], N_out, P)
        return _uncharted(
            "mounting on `faces from X` needs X to be a HALFSPACE (a plane) — its one "
            "planar cut face charts analytically. A general cutter (a cyl/box/…) makes "
            "non-planar or several faces with no single chart: cut with a `halfspace` "
            "to mount on the cut face, or mount on the cutter's own primitive face")
    if isinstance(geo, G.Op) and geo.op == "diff":
        return _uncharted("a holed / boolean face has no single chart — mount a "
                          "world-space `ring`, or a hole-free sub-range")
    if isinstance(geo, G.Group):
        return _uncharted("a group of surfaces has many charts — map the mount "
                          "over the faces instead")
    return _uncharted("not a charted surface")


def _subrange(parent, sub):
    if not parent.charted:
        return parent
    u0, u1, v0, v1 = sub.u0, sub.u1, sub.v0, sub.v1

    def smp(u, v):
        return parent.sample(u0 + (u1 - u0) * u, v0 + (v1 - v0) * v)
    # simply-connected if the restricted window avoids the parent's hole; a
    # sub-range of a holed parent IS chartable when it is hole-free (§3.8).
    charted = True
    reason = ""
    if not parent.charted:
        charted, reason = False, parent.reason
    # a PROPER sub-window of a periodic axis no longer wraps (the seam is cut out);
    # only a full-span [0,1] restriction preserves periodicity.
    def _restrict(dom, lo, hi):
        full = abs(lo) < 1e-9 and abs(hi - 1) < 1e-9
        return dom if full else DOMAIN_BOUNDED
    # `flat` and `seat` survive a restriction: the window cuts the DOMAIN, and
    # the host primitive under it does not change. A CONE reads the contact's
    # `v`, so its descriptor is re-parameterised onto the window — the radius at
    # local v=0 becomes `r0 + dr·v0`, and both `dr` and `h` shrink by the span.
    # `g` is invariant under that map (the slope `dr/L` and `L/h` are), so a
    # sub-window seats to the same depth as the full face.
    # A tier-2 REVOLVE re-windows by EXACT parameter (opsem §5.4): the window is
    # an arc-length FRACTION of the whole meridian, never a sampled arc length,
    # and no piece is ever split.
    seat = parent.seat
    if seat is not None and seat[0] == "cone":
        seat = ("cone", seat[1] + seat[2] * v0, seat[2] * (v1 - v0),
                seat[3] * (v1 - v0), seat[4])
    elif seat is not None and seat[0] == "revolve":
        s0, s1 = seat[3], seat[4]
        seat = ("revolve", seat[1], seat[2],
                s0 + (s1 - s0) * v0, s0 + (s1 - s0) * v1)
    out = Chart(smp, parent.E_u * (u1 - u0), parent.E_v * (v1 - v0),
                charted=charted, reason=reason,
                metric=parent.metric, metric_reason=parent.metric_reason,
                simply=True,
                domain_u=_restrict(parent.domain_u, u0, u1),
                domain_v=_restrict(parent.domain_v, v0, v1),
                flat=parent.flat, seat=seat, seat_reason=parent.seat_reason,
                rail=_map_rail(parent.rail, v0, v1))
    if parent.bends is not None:
        out.window = (parent, u0, u1, v0, v1)
    elif parent.window is not None:
        whole, a0, a1, b0, b1 = parent.window
        out.window = (whole, a0 + (a1 - a0) * u0, a0 + (a1 - a0) * u1,
                      b0 + (b1 - b0) * v0, b0 + (b1 - b0) * v1)
    return out


def _map_rail(rail, v0, v1):
    """`Chart.rail` on the window `v0..v1` of the rail."""
    if rail is None or v0 == v1:
        return None
    inside = sorted((k - v0) / (v1 - v0) for k in rail[0])
    return [0.0, *(k for k in inside if 1e-12 < k < 1.0 - 1e-12), 1.0], rail[1]


def _side(parent, side):
    if not parent.charted:
        return parent
    if side == "front":
        return parent
    # `.back` is the far side of a sheet. A PLANE seats the same from either
    # side (`g ≡ 0`); on a curved host the far side is inside the material and
    # is not a mountable analytic surface, so the seat descriptor drops and the
    # consumer falls back to origin-at-frame (§E).
    back_seat = parent.seat if (parent.seat is not None
                                and parent.seat[0] == "plane") else None
    back_seat_reason = parent.seat_reason if back_seat is None else ""
    # .back: flip one tangent so n̂ stays outward (the layout mirrors in u)

    def smp(u, v):
        o, n, tu, tv = parent.sample(1.0 - u, v)
        return (o, _mul(n, -1.0), _mul(tu, -1.0), tv)
    return Chart(smp, parent.E_u, parent.E_v, metric=parent.metric,
                 metric_reason=parent.metric_reason, simply=parent.simply,
                 domain_u=parent.domain_u, domain_v=parent.domain_v,
                 flat=parent.flat, seat=back_seat, seat_reason=back_seat_reason,
                 rail=parent.rail)


# --- stickers: a mark on a face with no flat development (op-sem §3.9) ----------------

def sticker_chart(ch, u, v):
    """The chart of a mark on the curved face `ch` with its anchor at `(u, v)`: the geodesic
    map. `sample(x, y)` is the point at the end of the geodesic that leaves the anchor in the
    direction `x·x̂ + y·ŷ` with the length `√(x² + y²)`, all in metres. `x̂` is `t̂_u` of the
    face and `ŷ = n̂ × x̂`, so a shape is never mirrored. The chart is metric, so a relief and
    a decal take it as they take a wall. `reach` is the radius of the largest disc about the
    anchor that does not meet itself, and `holds(x, y)` says if a point is on the face.
    None for a face that has no such map yet.

    A part of a tube, as one side of square tubing, takes the map of the whole tube, so a mark goes
    on past the edge of that part."""
    if ch.window is not None:
        whole, u0, u1, v0, v1 = ch.window
        return sticker_chart(whole, u0 + (u1 - u0) * u, v0 + (v1 - v0) * v)
    if isinstance(ch.bends, _net.Lazy):
        return _net_sticker(ch, u, v)
    if ch.bends is not None:
        return _tube_sticker(ch, u, v)
    if ch.seat is None or ch.seat[0] not in ("cone", "sphere"):
        return None
    o, n, x_, _tv = ch.sample(u, v)
    y_ = _cross(n, x_)
    if ch.seat[0] == "sphere":
        R = ch.seat[1]
        c = _sub(o, _mul(n, R))

        def smp(x, y):
            d = math.sqrt(x * x + y * y)
            if d < 1e-15:
                return (o, n, x_, y_)
            t = _add(_mul(x_, x / d), _mul(y_, y / d))
            cs, sn = fmath.cos(d / R), fmath.sin(d / R)
            n2 = _add(_mul(n, cs), _mul(t, sn))
            t2 = _sub(_mul(t, cs), _mul(n, sn))
            s2 = _cross(n2, t2)                       # square to the geodesic
            tu = _sub(_mul(t2, x / d), _mul(s2, y / d))
            return (_add(c, _mul(n2, R)), n2, tu, _cross(n2, tu))

        def locate(p):
            q = _norm(_sub(p, c))
            a, b, h = _dot(q, x_), _dot(q, y_), _dot(q, n)
            s = math.sqrt(a * a + b * b)
            if s <= 1e-15:                            # the anchor, or the far point
                return (0.0 if h > 0.0 else math.pi * R, 0.0)
            k = R * fmath.atan2(s, h) / s
            return (a * k, b * k)
        reach, holds = math.pi * R, None
        face = {"sphere": R}
    else:
        _, r0, dr, h, _flip = ch.seat
        l = math.hypot(h, dr)
        k = abs(dr) / l
        r = r0 + dr * v
        if k < 1e-9 or r < 1e-9:
            return None
        s = 1.0 if dr < 0.0 else -1.0                  # the apex is on the side `s·ŷ`
        rho0 = r / k
        a_ = _norm(_sub(_mul(y_, h), _mul(n, dr)))     # the axis, and the radius at the anchor
        e_ = _norm(_add(_mul(y_, dr), _mul(n, h)))
        apex = _add(o, _mul(y_, s * rho0))

        def smp(x, y):
            down = rho0 - s * y
            rho, th = math.sqrt(x * x + down * down), fmath.atan2(x, down) / k
            cs, sn = fmath.cos(th), fmath.sin(th)
            e2 = _add(_mul(e_, cs), _mul(x_, sn))
            g = _mul(_add(_mul(e2, dr), _mul(a_, h)), 1.0 / l)      # along the wall, to v = 1
            n2 = _mul(_sub(_mul(e2, h), _mul(a_, dr)), 1.0 / l)
            t = _sub(_mul(x_, cs), _mul(e_, sn))
            # the line to the apex turned by `ψ = atan2(x, down)` in the development
            c1, s1 = (down / rho, x / rho) if rho > 1e-15 else (1.0, 0.0)
            tu = _add(_mul(t, c1), _mul(g, -s * s1))
            return (_add(apex, _mul(g, -s * rho)), n2, tu, _cross(n2, tu))

        def locate(p):
            w = _sub(p, apex)
            z = _dot(w, a_)
            q = _sub(w, _mul(a_, z))
            th = fmath.atan2(_dot(q, x_), _dot(q, e_))
            rho = math.sqrt(_dot(w, w))
            return (rho * fmath.sin(th * k), s * (rho0 - rho * fmath.cos(th * k)))
        face = {"cone": [r, dr, h]}
        reach = rho0 * fmath.sin(min(math.pi * k, math.pi / 2))

        def holds(x, y):
            down = rho0 - s * y
            t = (math.sqrt(x * x + down * down) * k - r0) / dr
            return -1e-9 <= t <= 1.0 + 1e-9
    out = Chart(smp, 1.0, 1.0, metric=True, contains=lambda _x, _y: True)
    out.anchor, out.face = (u, v), ch.seat[0]
    out.place, out.find = (lambda x, y: smp(x, y)[0]), locate
    out.fits = lambda x, y, part=0.999: math.sqrt(x * x + y * y) <= part * reach
    out.wire = {"o": o, "n": n, "x": x_, "y": y_, **face}
    out.reach, out.holds = reach, holds or (lambda _x, _y: True)
    return out


def _run_lean(B, s0):
    """`(lay, lift)` of the run of the rail between two corners that holds `s0`. At a miter the line of
    one `s` lies in the plane of the miter, and it turns until it is square to the rail at the far end
    of the leg. So the point `(s, w)` is `z = s + (a·p(w))·(1 − t/len)` metres along the leg, `t` metres
    from the corner, with `a` the lean of the axes of the section there. In `(z, w)` the leg unrolls
    to a plane. `lay(s, w)` is `z`, and `lift(z, w)` is `s`."""
    lo, hi = B.legs(s0)
    if not lo and not hi:
        return (lambda s, _w: s), (lambda z, _w: z)

    def lean(end, w):
        x, y, _dx, _dy = B.section(w)
        return end[2][0] * x + end[2][1] * y if end else 0.0

    def lay(s, w):
        a = lean(lo, w) * max(0.0, 1.0 - (s - lo[0]) / lo[1]) if lo else 0.0
        b = lean(hi, w) * max(0.0, 1.0 - (hi[0] - s) / hi[1]) if hi else 0.0
        return s + a + b

    def lift(z, w):
        a, b = lean(lo, w), lean(hi, w)
        if lo and hi and hi[0] - lo[0] < 1.000001 * lo[1]:        # one leg between two miters
            return lo[0] + (z - lo[0] - a) / (1.0 + (b - a) / lo[1])
        if lo and z < lo[0] + lo[1]:
            return lo[0] + (z - lo[0] - a) / (1.0 - a / lo[1])
        if hi and z > hi[0] - hi[1]:
            return hi[0] - (hi[0] - z + b) / (1.0 + b / hi[1])
        return z
    return lay, lift


def _tube_sticker(ch, u, v):
    """`sticker_chart` of a tube. On the wall, `w` metres round the section and `s` metres along the
    rail are square to each other, and a length is `dℓ² = dw² + f² ds²` with `f` of `Bends`. `x` of
    the sticker runs round and `y` along. A geodesic with the angle `φ` to the section then obeys

        dw/dℓ = cos φ      ds/dℓ = sin φ / f      dφ/dℓ = −(∂f/∂w / f)·sin φ

    and four steps of Runge and Kutta for each radius of the tube follow it."""
    B = ch.bends
    if ch.domain_u == DOMAIN_PERIODIC:
        u = u - math.floor(u)
    if ch.domain_v == DOMAIN_PERIODIC:
        v = v - math.floor(v)
    _o, n, x_, _tv = ch.sample(u, v)
    y_ = _cross(n, x_)
    # does `x` run with `w`, and `y` with `s`, or against it? The frame of a bore or of a mirrored
    # body turns, so the points say it
    way = _sub(ch.sample(u + 1e-3, v)[0], ch.sample(u - 1e-3, v)[0])
    sx = 1.0 if _dot(x_, way) >= 0.0 else -1.0
    way = _sub(ch.sample(u, v + 1e-3)[0], ch.sample(u, v - 1e-3)[0])
    sy = 1.0 if _dot(y_, way) >= 0.0 else -1.0
    s0, w0 = v * B.E_s, u * B.E_w
    hop = B.E_w / (8.0 * math.pi)

    lay, lift = _run_lean(B, s0)
    z0 = lay(s0, w0)

    def rate(s, w, phi):
        f, fw = B.f(s, w)
        c = fmath.sin(phi)
        return sy * c / f, sx * fmath.cos(phi), -sx * fw / f * c

    def unrolled(x, y):
        """`(z, w, turn)` at the end of the geodesic, with `z` of `_run_lean`."""
        d = math.sqrt(x * x + y * y)
        if d < 1e-15:
            return z0, w0, 0.0
        phi0 = fmath.atan2(y, x)
        s, w, phi = z0, w0, phi0
        m = min(256, max(4, math.ceil(d / hop)))
        h = d / m
        for _ in range(m):
            a1, b1, c1 = rate(s, w, phi)
            a2, b2, c2 = rate(s + 0.5 * h * a1, w + 0.5 * h * b1, phi + 0.5 * h * c1)
            a3, b3, c3 = rate(s + 0.5 * h * a2, w + 0.5 * h * b2, phi + 0.5 * h * c2)
            a4, b4, c4 = rate(s + h * a3, w + h * b3, phi + h * c3)
            s += h / 6.0 * (a1 + 2.0 * a2 + 2.0 * a3 + a4)
            w += h / 6.0 * (b1 + 2.0 * b2 + 2.0 * b3 + b4)
            phi += h / 6.0 * (c1 + 2.0 * c2 + 2.0 * c3 + c4)
        return s, w, phi - phi0

    def walk(x, y):
        """`(s, w, turn)` at the end of the geodesic: the place, not folded at a seam, and how
        far the direction turned from the section."""
        z, w, turn = unrolled(x, y)
        return lift(z, w), w, turn

    def smp(x, y):
        s, w, turn = walk(x, y)
        p, n2, t, _tv = ch.sample(w / B.E_w, s / B.E_s)
        t = _norm(_sub(t, _mul(n2, _dot(t, n2))))
        q = _cross(n2, t)
        cs, sn = fmath.cos(turn), fmath.sin(turn)
        tu = _add(_mul(t, cs), _mul(q, sn))
        return (p, n2, tu, _cross(n2, tu))

    def find(place, fold=True):
        """The `(x, y)` of the place `(s, w)`, the near way round a closed axis."""
        s, w = place
        if fold and ch.domain_v == DOMAIN_PERIODIC:
            s -= B.E_s * math.floor((s - s0) / B.E_s + 0.5)
        if fold:
            w -= B.E_w * math.floor((w - w0) / B.E_w + 0.5)
        z = lay(s, w)
        x, y = sx * (w - w0), sy * (z - z0) * B.f(z0, w0)[0]
        for _ in range(30):
            a, b, turn = unrolled(x, y)
            dx, dy = sx * (w - b), sy * (z - a) * B.f(a, b)[0]
            cs, sn = fmath.cos(turn), fmath.sin(turn)
            i, j = dx * cs + dy * sn, dy * cs - dx * sn
            x, y = x + i, y + j
            if i * i + j * j < (1e-12 * B.E_w) ** 2:
                break
        return (x, y)
    out = Chart(smp, 1.0, 1.0, metric=True, contains=lambda _x, _y: True)
    out.anchor, out.face, out.wire = (u, v), "tube", None
    out.place, out.find = (lambda x, y: walk(x, y)[:2]), find
    out.reach = 0.5 * B.E_w

    def fits(x, y, _part=1.0):
        """Is the end of the line within half a turn of each closed axis, with no corner of the
        rail on the way?"""
        s, w, _turn = walk(x, y)
        lo, hi = min(s, s0), max(s, s0)

        def corner(c):
            # an anchor ON the corner has the corner below each of its lines
            return lo < c < hi or lo < hi and abs(c - s0) < 1e-9 * B.E_s
        return (abs(w - w0) < 0.499 * B.E_w
                and (ch.domain_v != DOMAIN_PERIODIC or hi - lo < 0.499 * B.E_s)
                and not any(corner(c + k * B.E_s) for c in B.corners for k in (-1, 0, 1)))
    out.fits = fits
    out.holds = lambda x, y: (lambda s: ch.domain_v == DOMAIN_PERIODIC
                              or -1e-9 <= s <= B.E_s + 1e-9)(walk(x, y)[0])

    def off_chord(pts, length):
        """How far the section stands off a chord of `length`, along the line from its centre, at
        a corner of the section below `pts`. The cells of a relief are such chords."""
        ws = [walk(x, y)[1] for x, y in pts]
        lo, hi = min(ws) - length, max(ws) + length
        cx, cy = sum(p[0] for p in B.sec) / len(B.sec), sum(p[1] for p in B.sec) / len(B.sec)
        far = 0.0
        for w, c in zip(B.ws, B.sec):
            if w + B.E_w * math.floor((hi - w) / B.E_w) < lo:
                continue
            qx, qy = c[0] - cx, c[1] - cy
            for j in range(1, 8):
                back = length * j / 8.0
                p, q = B.section(w - back), B.section(w - back + length)
                px, py, dx, dy = p[0] - cx, p[1] - cy, q[0] - p[0], q[1] - p[1]
                across = qx * dy - qy * dx
                if across != 0.0:
                    part = (px * dy - py * dx) / across
                    far = max(far, abs(1.0 - part) * math.sqrt(qx * qx + qy * qy))
        return far
    out.off_chord, out.size = off_chord, (B.E_s, B.E_w)

    def cells(hw, hh, x0, y0, th):
        """The part of the mesh below a footprint: the lines `s` and `w`, and for each node (`w`
        first) its point and its `(x, y)` in the plane of the sticker. `box` is the footprint
        itself, `s` and then `w`."""
        ss, ws = _footprint_places(walk, hw, hh, x0, y0, th)
        ring = B.E_s if ch.domain_v == DOMAIN_PERIODIC else 0.0
        ls, lw = _lines(B.ss, ring, min(ss), max(ss)), _lines(B.ws, B.E_w, min(ws), max(ws))
        return {"s": ls, "w": lw,
                "at": [ch.sample(w / B.E_w, s / B.E_s)[0] for s in ls for w in lw],
                "xy": [find((s, w), False) for s in ls for w in lw],
                "turn": [ring, B.E_w], "box": [min(ss), max(ss), min(ws), max(ws)]}
    out.cells = cells
    return out


def _lines(knots, turn, lo, hi):
    """The lines of the mesh across `lo..hi`, with one more on each side. A closed axis goes
    on past its seam."""
    n = len(knots) - 1
    ks = range(-n, 2 * n + 1) if turn else range(n + 1)
    at = [knots[k % n] + turn * (k // n) if turn else knots[k] for k in ks]
    first = max([k for k, x in enumerate(at) if x <= lo] or [0])
    last = min([k for k, x in enumerate(at) if x >= hi] or [len(at) - 1])
    return at[max(0, first - 1):last + 2]


def _footprint_places(walk, hw, hh, x0, y0, th):
    """The `s` and the `w` of points on the edge of the box of a footprint."""
    cs, sn = fmath.cos(th), fmath.sin(th)
    ss, ws = [], []
    for i in range(64):
        k = (i % 16) / 8.0 - 1.0
        x, y = ((k, -1.0), (1.0, k), (-k, 1.0), (-1.0, -k))[i // 16]
        x, y = x * hw, y * hh
        s, w, _turn = walk(x0 + x * cs - y * sn, y0 + x * sn + y * cs)
        ss.append(s)
        ws.append(w)
    return ss, ws


def _net_sticker(ch, u, v):
    """`sticker_chart` of the wall of a loft: its facets laid flat about the anchor (`net.Net`)."""
    W = ch.bends.wall()
    u = u - math.floor(u)
    o, n, way, _tv = ch.sample(u, v)
    s0, w0 = W.place(u, v, o)
    N = _net.Net(W, s0, w0, way, n)
    if not N.flat:
        return None

    def smp(x, y):
        s, w, way = N.walk(x, y)
        p, n2, _tu, _tv = ch.sample(w / W.e_w, s / W.e_s)
        tu = _norm(_sub(way, _mul(n2, _dot(way, n2))))
        return (N.point(x, y), n2, tu, _cross(n2, tu))

    def find(place):
        s, w = place
        return N.find(s, w - W.e_w * math.floor((w - w0) / W.e_w + 0.5))
    out = Chart(smp, 1.0, 1.0, metric=True, contains=lambda _x, _y: True)
    out.anchor, out.face, out.wire = (u, v), "tube", None
    out.place, out.find = (lambda x, y: N.walk(x, y)[:2]), find
    out.reach = 0.5 * W.round(s0)
    out.fits = lambda x, y, _part=1.0: N.fits(x, y)
    out.holds = lambda x, y: -1e-9 * W.e_s <= N.walk(x, y)[0] <= W.e_s * (1.0 + 1e-9)
    out.off_chord, out.size = N.off_chord, (W.e_s, W.e_w)

    def cells(hw, hh, x0, y0, th):
        ss, ws = _footprint_places(N.walk, hw, hh, x0, y0, th)
        ls, lw = _lines(W.ss, 0.0, min(ss), max(ss)), N.columns(min(ws), max(ws))
        return {"s": ls, "w": [W.w(k) for k in lw],
                "at": [W.node(W.ss.index(s), k) for s in ls for k in lw],
                "xy": [N.xy.get((W.ss.index(s), k), N.FAR) for s in ls for k in lw],
                "turn": [0.0, W.e_w], "box": [min(ss), max(ss), min(ws), max(ws)],
                "diagonal": W.diagonal}
    out.cells = cells
    return out
