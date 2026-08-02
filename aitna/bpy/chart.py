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
from . import geo as G
from . import curve as _curve
from .. import vocab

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
SEAT_PLANE = ("plane",)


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
    def __init__(self, sample, E_u, E_v, *, charted=True, reason="",
                 metric=True, metric_reason="", simply=True, contains=None,
                 domain_u=DOMAIN_BOUNDED, domain_v=DOMAIN_BOUNDED,
                 flat=False, seat=None):
        self._sample = sample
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
        s = _len(_xform_dir(mat, (1.0, 0.0, 0.0))) or 1.0   # ~uniform scale factor
        inner = self._sample

        def smp(u, v):
            o, n, tu, tv = inner(u, v)
            n2 = _norm(mat.xform_dir(n, "covector"))
            tu2 = _norm(mat.xform_dir(tu, "vector"))
            return (mat.xform_point(o), n2, tu2, _norm(_cross(n2, tu2)))
        return Chart(smp, self.E_u * s, self.E_v * s, charted=self.charted,
                     reason=self.reason, metric=self.metric,
                     metric_reason=self.metric_reason, simply=self.simply,
                     contains=self._contains,
                     domain_u=self.domain_u, domain_v=self.domain_v,
                     flat=self.flat, seat=seat_scaled(self.seat, s))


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
    return None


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


def seat_inset(seat, v, w_u, w_v, e_uu, e_vu, e_uv, e_vv):
    """§D.1's `inset = max(0, max over p ∈ ∂F of g(p))`, evaluated at the four
    corners of the seating rectangle `F` (opsem §5, seat inset — `g` is convex
    on a tier-1 host, so a rectangle's max sits on a corner).

    `(w_u, w_v)` are `F`'s half-extents in its own tangent basis. The four
    `(e_··)` are the components of the target frame's `right`/`up` in the host
    chart's `(t̂_u, t̂_v)`; they carry `roll:`/`flip` and a layout's own in-plane
    turn. A corner whose ray misses the host is dropped (W2); when every corner
    misses, the inset is 0 and the body seats origin-at-frame (§E)."""
    best = None
    for su in (-1.0, 1.0):
        for sv in (-1.0, 1.0):
            X = su * w_u
            Y = -(sv * w_v)                 # the mate negates the port's `up`
            x = X * e_uu + Y * e_vu
            y = X * e_uv + Y * e_vv
            g = seat_g(seat, v, x, y)
            if g is None:
                continue
            if best is None or g > best:
                best = g
    if best is None or not (best > 0.0):
        return 0.0
    return best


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
    bb = ev._geo_aabb(prof)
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
        return _loft_end_cap(ev, base, which)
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


def _loft_end_cap(ev, loft, which):
    """A loft's two caps ARE its two profiles: start = a (first), end = b (second),
    oriented OUTWARD (away from the other profile). A charted profile gives the exact
    plane; a hollow (annulus) profile falls back to its centroid + the profile-to-
    profile axis as the normal (a straight loft's caps are perpendicular to that)."""
    prof, other = (loft.a, loft.b) if which == "start" else (loft.b, loft.a)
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
    mer = _meridian_pts(ev, rev.profile)          # (r, z) meridian samples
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
    cs, sn = math.cos(th), math.sin(th)
    radial, zc = (cs, sn, 0.0), (0.0, 0.0, 1.0)
    o = (r_c * cs, r_c * sn, z_c)
    if which == "start":
        n_out, t_u, t_v = (sn, -cs, 0.0), radial, zc      # −θ̂(0) = radial × Z
    else:
        n_out, t_u, t_v = (-sn, cs, 0.0), zc, radial      # +θ̂(angle) = Z × radial
    return _cap_chart_from(o, n_out, E_u, E_v, t_u, t_v)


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
    bb = ev._geo_aabb(base)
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
        cs, sn = math.cos(th), math.sin(th)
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
        cs, sn = math.cos(th), math.sin(th)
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
        sp, cp = math.sin(psi), math.cos(psi)
        cs, sn = math.cos(phi), math.sin(phi)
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
    got = ev._geo_path_pieces(prof)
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


def _profile_width(prof):
    if isinstance(prof, tuple) and prof and prof[0] == "segment":
        return _len(_sub(prof[2], prof[1]))
    if isinstance(prof, G.Path) and len(prof.pts) >= 2:
        return _len(_sub(prof.pts[-1], prof.pts[0]))
    if isinstance(prof, G.Prim) and prof.kind == "quad":
        return prof.params.get("w", 1.0)
    return 1.0


def _sweep_ribbon(ev, sweep, facing="outward"):
    pts = sweep.rail.pts if sweep.rail else []
    if len(pts) < 2:
        return _uncharted("sweep ribbon has a degenerate rail")
    # a CLOSED section (circle/rect) sweeps to a TUBE — chart v around the section loop
    # (radial normal, periodic v), so a `circle`-swept shell Surface is mountable
    # directly and identically to `tubular on` a solid tube. An OPEN profile falls
    # through to the flat ruled-ribbon chart below.
    tube = _sweep_tube_chart(ev, sweep, facing)
    if tube is not None:
        return tube
    # parallel-transport section frames at each rail point (matches the realizer's
    # _section_frames: profile +X = ref×t, profile +Y = t×u). chord = +X.
    frames = _section_frames(pts)
    seglen = [math.dist(a, b) for a, b in zip(pts, pts[1:])]
    total = sum(seglen) or 1.0            # the WALK total (`at_u` steps this)
    # E_u is the DENOTATION — the rail's exact arc length (`exact_or_sampled_length`)
    E_u = exact_or_sampled_length(ev, sweep.rail, pts) or total
    W = _profile_width(sweep.profile)

    def at_u(u):
        # arc-length position + its parallel-transported chord/up frame. Bounds-
        # clamp only — the evaluator's `_require_finite_uv` mint-point guard
        # (evaluator.py) refuses a non-finite u before `Chart.sample` ever calls
        # this closure, so this clamp no longer needs to be NaN-safe (RESEARCH.md).
        target = max(0.0, min(1.0, u)) * total
        acc = 0.0
        for i, d in enumerate(seglen):
            if acc + d >= target or i == len(seglen) - 1:
                f = (target - acc) / d if d > 1e-12 else 0.0
                P = tuple(pts[i][k] + (pts[i + 1][k] - pts[i][k]) * f for k in range(3))
                chord = _norm(_lerp_dir(frames[i][1], frames[i + 1][1], f))
                t = _norm(_sub(pts[i + 1], pts[i]))
                return P, chord, t
            acc += d
        return pts[-1], frames[-1][1], _norm(_sub(pts[-1], pts[-2]))

    def smp(u, v):
        P, chord, t = at_u(u)
        o = _add(P, _mul(chord, (v - 0.5) * W))
        n = _norm(_cross(t, chord))     # ribbon normal = tangent × chord
        return (o, n, t, chord)
    # a closed rail (first≈last) makes u periodic — a row wrapping the seam
    # re-enters. (v stays bounded: charting a closed *section* as a tube v-loop
    # is structural composition, a separate tier — see the charting ADR.)
    du = DOMAIN_PERIODIC if _closed_loop(pts) else DOMAIN_BOUNDED
    return Chart(smp, E_u, W, metric=True, simply=True, domain_u=du)


def _lerp_dir(a, b, f):
    return (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f)


def _sweep_tube_chart(ev, sweep, facing="outward"):
    """Chart the WALL of a CLOSED-section sweep (a tube / shell): u along the rail
    (periodic if the rail closes → a torus), v AROUND the section loop (periodic),
    radial-outward normal. The section rides the same parallel-transport frames the
    realizer uses (`P + e_u·x + e_v·y`), so the chart sits on the realized mesh.
    Returns None when the section is NOT a closed loop — an OPEN profile sweeps to a
    flat ribbon, so the caller uses `_sweep_ribbon`'s ribbon chart instead. `facing:inward`
    charts a HOLLOW (annulus) section's INNER wall (returns None for a solid disc section).

    v-SEAM CONVENTION (a torus, circle rail): v=0 (the seam) is the INNER equator — the side
    facing the rail's centre of curvature (ring axis) — and v increases inner→top→outer→
    bottom, so v=0.5 is the OUTER equator, v=0.25 the top, v=0.75 the bottom. To band the
    inward-facing side of a SOLID torus, sub-range `v` around 0 (`@ (0..1, 0.9..1.0)` or a
    row `at:(_, 0)`); the outward side is around v=0.5. (`facing:` picks a distinct WALL of a
    HOLLOW section; this v-seam is how you reach a region of one skin.)"""
    rail = list(sweep.rail.pts) if sweep.rail else []
    if len(rail) < 2:
        return None
    prof_base, prof_mat = _peel_xf(sweep.profile)
    is_annulus = isinstance(prof_base, G.Prim) and prof_base.kind == "annulus"
    facing_flip = 1.0
    if facing == "inward" and not is_annulus:
        return None                                     # no inner wall on a solid (disc) tube
    if is_annulus:
        # A hollow (annulus) section sweeps to a hollow pipe / torus with a real OUTER and a
        # real INNER wall. Chart the one asked for — a disc of that radius (`_prim_rim` has no
        # annulus loop), with the inner wall's normal flipped to face the section's hole. The
        # swept sibling of `annulus |> extrude`'s inner/outer wall selection. Keep the profile's
        # own transform so a moved/scaled section still lands on the mesh.
        ro = prof_base.params.get("outer", 0.5)
        ri = prof_base.params.get("inner", ro * 0.5)
        radius = ri if facing == "inward" else ro
        facing_flip = -1.0 if facing == "inward" else 1.0
        sec_geo = G.Prim("disc", {"r": radius})
        local = ev._geo_path_pts(sec_geo) or []
        sec = ([prof_mat.xform_point(p) for p in local]
               if not mat_is_identity(prof_mat) else local)
        if not mat_is_identity(prof_mat):
            sec_geo = G.Xf(prof_mat, sec_geo)
    else:
        sec_geo = sweep.profile
        sec = ev._geo_path_pts(sweep.profile) or []
    if not _closed_loop(sec):
        return None
    sec2d = [(p[0], p[1]) for p in sec[:-1]]        # drop the repeated closing point
    n = len(sec2d)
    cx = sum(x for x, _ in sec2d) / n               # section centroid (for the normal)
    cy = sum(y for _, y in sec2d) / n

    frames = _section_frames(rail)                  # (P, e_u, e_v) per rail point
    seglen = [math.dist(a, b) for a, b in zip(rail, rail[1:])]
    total = sum(seglen) or 1.0                      # the WALK totals — `rail_at`
    per = [math.dist(sec2d[i], sec2d[(i + 1) % n]) for i in range(n)]
    perim = sum(per) or 1.0                         # and `sec_at` step these
    # …while the EXTENTS are the exact curve's (spec §3.7.1). E_v on a circular
    # section was the inscribed 48-gon's perimeter, 0.0714 % short of 2πr; every
    # mounted seat's v divided by it.
    E_u = exact_or_sampled_length(ev, sweep.rail, rail) or total
    E_v = exact_or_sampled_length(ev, sec_geo, sec) or perim

    def rail_at(u):
        # bounds-clamp only — non-finite u is refused upstream (`_require_finite_uv`,
        # evaluator.py), so this no longer needs to be NaN-safe.
        target = max(0.0, min(1.0, u)) * total
        acc = 0.0
        for i, d in enumerate(seglen):
            if acc + d >= target or i == len(seglen) - 1:
                f = (target - acc) / d if d > 1e-12 else 0.0
                P = _lerp_dir(rail[i], rail[i + 1], f)
                eu = _norm(_lerp_dir(frames[i][1], frames[i + 1][1], f))
                ev_ = _norm(_lerp_dir(frames[i][2], frames[i + 1][2], f))
                t = _norm(_sub(rail[i + 1], rail[i]))
                return P, eu, ev_, t
            acc += d
        return rail[-1], frames[-1][1], frames[-1][2], _norm(_sub(rail[-1], rail[-2]))

    def sec_at(v):
        """(x, y) around the section loop + the loop tangent (dx, dy) at param v."""
        # bounds-clamp only — non-finite v is refused upstream (`_require_finite_uv`,
        # evaluator.py), so this no longer needs to be NaN-safe.
        target = max(0.0, min(1.0, v)) * perim
        acc = 0.0
        for i in range(n):
            d = per[i]
            if acc + d >= target or i == n - 1:
                f = (target - acc) / d if d > 1e-12 else 0.0
                a, b = sec2d[i], sec2d[(i + 1) % n]
                p = (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f)
                tang = _norm((b[0] - a[0], b[1] - a[1], 0.0))
                return p, tang
            acc += d
        return sec2d[0], (1.0, 0.0, 0.0)

    def smp(u, v):
        P, eu, ev_, t = rail_at(u)
        (x, y), (dx, dy, _) = sec_at(v)
        o = _add(P, _add(_mul(eu, x), _mul(ev_, y)))
        rx, ry = (x - cx) * facing_flip, (y - cy) * facing_flip   # inner wall faces the hole
        nrm = _norm(_add(_mul(eu, rx), _mul(ev_, ry)))
        t_v = _norm(_add(_mul(eu, dx), _mul(ev_, dy)))  # around the tube
        return (o, nrm, t, t_v)
    du = DOMAIN_PERIODIC if _closed_loop(rail) else DOMAIN_BOUNDED
    return Chart(smp, E_u, E_v, metric=False,
                 domain_u=du, domain_v=DOMAIN_PERIODIC,
                 metric_reason="a swept tube is doubly-curved — use `spread`")


def _tubular_on_sweep(ev, host, facing="outward"):
    """`tubular on <sweep>` — the WALL of a swept tube. Thin wrapper over the shared
    tube chart (the same chart a closed-section sweep Surface gets when mounted on
    directly); an OPEN section has no tube wall → E-CAP. `facing:inward` charts the INNER
    wall of a HOLLOW (annulus-section) pipe; a solid (disc-section) tube has no inner wall."""
    base, mat = _peel_xf(host)
    if not (isinstance(base, G.Sweep) and base.rail):
        return _uncharted("`tubular` needs a swept tube (a closed section swept "
                          "along a rail)")
    ch = _sweep_tube_chart(ev, base, facing)
    if ch is None:
        extra = (" `facing:inward` additionally needs a HOLLOW (annulus) section — a solid "
                 "(disc) tube has no inner wall." if facing == "inward" else "")
        return _uncharted("`tubular` needs a CLOSED section (a tube); an OPEN section "
                          "sweeps to a ribbon — mount on that ribbon directly." + extra)
    return ch.transformed(mat) if not mat_is_identity(mat) else ch


def _section_frames(pts):
    """Parallel-transport section frames (origin, chord +X, up +Y) — a pure-Python
    twin of realize._section_frames so a ribbon chart sits on the realized mesh."""
    def tangents(ps):
        out = []
        n = len(ps)
        for i in range(n):
            if i == 0:
                d = _sub(ps[1], ps[0])
            elif i == n - 1:
                d = _sub(ps[-1], ps[-2])
            else:
                d = _sub(ps[i + 1], ps[i - 1])
            out.append(_norm(d))
        return out
    tg = tangents(pts)
    t0 = tg[0]
    ref = (0.0, 0.0, 1.0) if abs(t0[2]) < 0.9 else (1.0, 0.0, 0.0)
    u = _norm(_cross(ref, t0))
    v = _norm(_cross(t0, u))
    out = [(pts[0], u, v)]
    for i in range(1, len(pts)):
        tp, tc = tg[i - 1], tg[i]
        axis = _cross(tp, tc)
        if _len(axis) > 1e-9:
            ang = math.atan2(_len(axis), _dot(tp, tc))
            u = _rotate(u, _norm(axis), ang)
            v = _rotate(v, _norm(axis), ang)
        out.append((pts[i], u, v))
    return out


def _rotate(vec, axis, ang):
    """Rodrigues rotation of vec about unit axis by ang."""
    c, s = math.cos(ang), math.sin(ang)
    return _add(_add(_mul(vec, c), _mul(_cross(axis, vec), s)),
                _mul(axis, _dot(axis, vec) * (1 - c)))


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
        cs, sn = math.cos(th), math.sin(th)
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
    return Chart(smp, ang * (rmin + rmax) / 2, E_v,
                 metric=straight, domain_u=du, domain_v=dv,
                 metric_reason="a curved/slanted meridian develops non-rectangularly "
                               "— use `spread`")


def _meridian_pts(ev, prof):
    """(r, z) meridian samples of a revolve profile (distance from Z axis, height)."""
    pts = ev._geo_path_pts(prof)
    if pts:
        return [(math.hypot(p[0], p[1]), p[2]) for p in pts]
    bb = ev._geo_aabb(prof)
    if bb:
        (x0, _, z0), (x1, _, z1) = bb
        return [(max(abs(x0), abs(x1)), z0), (max(abs(x0), abs(x1)), z1)]
    return []


def _loft_ribbon(ev, loft):
    a = ev._geo_path_pts(loft.a)
    b = ev._geo_path_pts(loft.b)
    if not a or not b:
        return _uncharted("loft ribbon needs two open profiles")

    def samp(pts, u):
        # the ribbon's INTERIOR evaluation stays on the sampled profiles: it has
        # to land on the realized mesh, which the realizer still builds from
        # those same samples. Only the EXTENT `la` moves to the exact curve
        # (`exact_or_sampled_length`, and the note there on D5).
        s = ev._path_sample_at(pts, u)
        return s[0] if s else pts[0]

    def smp(u, v):
        pa = samp(a, u)
        pb = samp(b, u)
        o = _lerp_dir(pa, pb, v)
        t_u = _norm(_sub(samp(a, min(1.0, u + 1e-3)), samp(a, max(0.0, u - 1e-3))))
        t_v = _norm(_sub(pb, pa))
        n = _norm(_cross(t_u, t_v))
        return (o, n, t_u, t_v)
    # E_u is the first profile's EXACT arc length (spec §3.7.1)
    la = exact_or_sampled_length(ev, loft.a, a)
    # a closed profile (both rings closed) makes u wrap around the band
    du = DOMAIN_PERIODIC if (_closed_loop(a) and _closed_loop(b)) else DOMAIN_BOUNDED
    return Chart(smp, la, 1.0, metric=False, domain_u=du,
                 metric_reason="a loft is generally warped — use `spread`")


# --------------------------------------------------------------------------- #
#  Dispatch                                                                   #
# --------------------------------------------------------------------------- #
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
    if isinstance(geo, (G.Xf, G.Bevel)):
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
            return _tubular_on_sweep(ev, geo.host, fc)
        return _uncharted(f"unknown surface selector {geo.kind}")
    if isinstance(geo, G.Prim):
        if geo.kind in vocab.SURFACE_PRIM_KINDS:
            return _flat_chart(ev, geo)
        return _uncharted(f"a {geo.kind} is a solid, not a mountable surface")
    if isinstance(geo, G.Sweep):
        return _sweep_ribbon(ev, geo, facing)
    if isinstance(geo, G.Revolve):
        return _revolve_shell(ev, geo, facing)
    if isinstance(geo, G.Loft):
        return _loft_ribbon(ev, geo)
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
    seat = parent.seat
    if seat is not None and seat[0] == "cone":
        seat = ("cone", seat[1] + seat[2] * v0, seat[2] * (v1 - v0),
                seat[3] * (v1 - v0), seat[4])
    return Chart(smp, parent.E_u * (u1 - u0), parent.E_v * (v1 - v0),
                 charted=charted, reason=reason,
                 metric=parent.metric, metric_reason=parent.metric_reason,
                 simply=True,
                 domain_u=_restrict(parent.domain_u, u0, u1),
                 domain_v=_restrict(parent.domain_v, v0, v1),
                 flat=parent.flat, seat=seat)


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
    # .back: flip one tangent so n̂ stays outward (the layout mirrors in u)

    def smp(u, v):
        o, n, tu, tv = parent.sample(1.0 - u, v)
        return (o, _mul(n, -1.0), _mul(tu, -1.0), tv)
    return Chart(smp, parent.E_u, parent.E_v, metric=parent.metric,
                 metric_reason=parent.metric_reason, simply=parent.simply,
                 domain_u=parent.domain_u, domain_v=parent.domain_v,
                 flat=parent.flat, seat=back_seat)
