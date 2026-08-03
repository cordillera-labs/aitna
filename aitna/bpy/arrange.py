"""2-D arrangement of charted-mark footprints (§3.9 region law).

Marks on a face are an ADDITIVE HEIGHT FIELD: the surface height at a point is
the sum of the signed depths of every mark whose footprint contains it. This
module realizes that law exactly for ARBITRARY overlap (nested, disjoint, and
straddling footprints): it computes the arrangement of the footprint outlines,
labels every cell with its containment subset, and assembles two watertight
proto-meshes — RAISED (cells with net H > 0, one union) and CUT (cells with net
H < 0, one difference cutter) — with explicit step walls between cells, so no
boolean ever runs between cells of the same sign.

Input footprints are CONVEX polygons in ONE 2-D chart-metric frame (a disc is
its realized 48-gon, a quad its 4 corners — "exact" means exact against the
realized outlines). Output faces are (x, y, z) triples the evaluator lifts
through the host chart; z is the height offset along the local normal.

Method — chosen for pure-Python robustness, no deps, no face tracing:
  canonical rotation (kills vertical segments + duplicate x-events)
  → pairwise segment splitting with snap-welding
  → sweep-line TRAPEZOIDATION (multiply-connected cells need no hole matching)
  → per-cell containment labeling (H = Σ dz)
  → optional global midpoint subdivision (curved hosts)
  → assembly with per-face source spans (mixed raised|cut boundaries keep
    EXACTLY coincident walls — the exact boolean resolves them; see below).

Deterministic and SOURCE-ORDER-FREE: footprints are sorted by a geometric key,
and every vertex is a pure function of the input geometry.
"""
from __future__ import annotations
import math
from .. import fmath

# canonical frame rotation: applied before the sweep so no input edge is
# vertical and no two distinct vertices share an x-event. Retried (deterministic
# sequence) in the astronomically unlikely adversarial case.
_ROT0 = 0.2137948
_H_TOL_FRAC = 1e-7          # |H| below this fraction of the depth scale = flat


def _rot(pts, a):
    c, s = fmath.cos(a), fmath.sin(a)
    return [(c * x - s * y, c * y + s * x) for (x, y) in pts]


def _shoelace(poly):
    s = 0.0
    for i in range(len(poly)):
        x0, y0 = poly[i]
        x1, y1 = poly[(i + 1) % len(poly)]
        s += x0 * y1 - x1 * y0
    return 0.5 * s


def _inside_convex(poly, p, area_sign):
    """Point strictly-ish inside a convex polygon (boundary counts as inside —
    cell centroids are never ON a boundary, the arrangement guarantees it)."""
    px, py = p
    for i in range(len(poly)):
        x0, y0 = poly[i]
        x1, y1 = poly[(i + 1) % len(poly)]
        cr = (x1 - x0) * (py - y0) - (y1 - y0) * (px - x0)
        if cr * area_sign < 0:
            return False
    return True


def _seg_x_range(s):
    return (min(s[0][0], s[1][0]), max(s[0][0], s[1][0]))


def _y_at(s, x):
    (x0, y0), (x1, y1) = s
    if x == x0:                 # EXACT at endpoints: segments meeting at a
        return y0               # shared vertex produce IDENTICAL corner floats,
    if x == x1:                 # so coincident geometry is exact by
        return y1               # construction, never welded after the fact
    t = (x - x0) / (x1 - x0)
    return y0 + t * (y1 - y0)


def _isect(a, b, tol):
    """Interior intersection params of segments a, b — (ta, tb) in (0,1)², or
    None. Near-parallel overlaps don't occur (the coincidence band upstream
    refuses outlines that graze); endpoint touches are handled by snapping."""
    (ax0, ay0), (ax1, ay1) = a
    (bx0, by0), (bx1, by1) = b
    dax, day = ax1 - ax0, ay1 - ay0
    dbx, dby = bx1 - bx0, by1 - by0
    den = dax * dby - day * dbx
    if abs(den) < tol * tol:
        return None
    ta = ((bx0 - ax0) * dby - (by0 - ay0) * dbx) / den
    tb = ((bx0 - ax0) * day - (by0 - ay0) * dax) / den
    if -1e-12 <= ta <= 1 + 1e-12 and -1e-12 <= tb <= 1 + 1e-12:
        return (min(1.0, max(0.0, ta)), min(1.0, max(0.0, tb)))
    return None


class _Weld:
    """Snap-weld nearby 2-D points to one canonical representative."""

    def __init__(self, tol):
        self.tol = tol
        self.grid = {}

    def get(self, p):
        k = (round(p[0] / self.tol), round(p[1] / self.tol))
        for dk in ((0, 0), (1, 0), (-1, 0), (0, 1), (0, -1),
                   (1, 1), (1, -1), (-1, 1), (-1, -1)):
            q = self.grid.get((k[0] + dk[0], k[1] + dk[1]))
            if q is not None and (q[0] - p[0]) ** 2 + (q[1] - p[1]) ** 2 \
                    <= self.tol * self.tol:
                return q
        self.grid[k] = p
        return p


def _split_segments(fps, tol):
    """Footprint outlines → split, snap-welded segments (a, b, owner_ix): every
    pairwise crossing becomes a shared vertex, so the sweep sees a proper
    planar subdivision."""
    raw = []
    for ix, fp in enumerate(fps):
        poly = fp["poly"]
        for i in range(len(poly)):
            raw.append([poly[i], poly[(i + 1) % len(poly)], ix])
    cuts = [[] for _ in raw]
    for i in range(len(raw)):
        for j in range(i + 1, len(raw)):
            if raw[i][2] == raw[j][2]:
                continue                    # same convex outline: no self-crossings
            hit = _isect((raw[i][0], raw[i][1]), (raw[j][0], raw[j][1]), tol)
            if hit is not None:
                cuts[i].append(hit[0])
                cuts[j].append(hit[1])
    weld = _Weld(tol)
    segs = []
    for (a, b, ix), ts in zip(raw, cuts):
        pts = [a] + [(a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]))
                     for t in sorted(ts)] + [b]
        pts = [weld.get(p) for p in pts]
        for k in range(len(pts) - 1):
            if pts[k] != pts[k + 1]:
                segs.append((pts[k], pts[k + 1], ix))
    return segs


def arrangement(fps, scale):
    """The trapezoidation of the footprint arrangement.

    fps: [{"poly": [(x,y)…] convex, "dz": float, "spans": [span…]}, …]
    Returns (tris, walls, rot):
      tris  = [(p0, p1, p2, subset)]     CCW in the ROTATED frame
      walls = [((a, b), below, above, owner_ix)]   per-slab wall portions
      rot   = the canonical rotation applied (undo with -rot before lifting)
    subset/below/above are frozensets of footprint indices (empty = outside)."""
    tol = 1e-7 * scale
    rot = _ROT0
    for _ in range(4):
        polys = [_rot(fp["poly"], rot) for fp in fps]
        segs0 = []
        for poly in polys:
            for i in range(len(poly)):
                segs0.append((poly[i], poly[(i + 1) % len(poly)]))
        if all(abs(a[0] - b[0]) > tol for a, b in segs0):
            break
        rot += _ROT0 * 1.6180339887
    rfps = [dict(fp, poly=_rot(fp["poly"], rot)) for fp in fps]
    signs = [1.0 if _shoelace(fp["poly"]) >= 0 else -1.0 for fp in rfps]

    def subset_at(p):
        return frozenset(ix for ix, fp in enumerate(rfps)
                         if _inside_convex(fp["poly"], p, signs[ix]))

    segs = _split_segments(rfps, tol)
    events = sorted({s[0][0] for s in segs} | {s[1][0] for s in segs})

    def tri_ok(p0, p1, p2):
        ar = (p1[0] - p0[0]) * (p2[1] - p0[1]) \
            - (p1[1] - p0[1]) * (p2[0] - p0[0])
        return abs(ar) > tol * tol
    tris, walls = [], []
    for e in range(len(events) - 1):
        x0, x1 = events[e], events[e + 1]
        xm = 0.5 * (x0 + x1)
        active = [s for s in segs
                  if _seg_x_range(s)[0] <= xm <= _seg_x_range(s)[1]]
        active.sort(key=lambda s: _y_at((s[0], s[1]), xm))
        # trapezoid stack: region below active[0] and above active[-1] is
        # outside everything (outlines bound the arrangement)
        labels = []
        for k in range(len(active) - 1):
            lo, hi = active[k], active[k + 1]
            ym = 0.5 * (_y_at((lo[0], lo[1]), xm) + _y_at((hi[0], hi[1]), xm))
            labels.append(subset_at((xm, ym)))
        for k in range(len(active) - 1):
            sub = labels[k]
            if not sub:
                continue
            lo, hi = active[k], active[k + 1]
            p00 = (x0, _y_at((lo[0], lo[1]), x0))
            p10 = (x1, _y_at((lo[0], lo[1]), x1))
            p11 = (x1, _y_at((hi[0], hi[1]), x1))
            p01 = (x0, _y_at((hi[0], hi[1]), x0))
            if tri_ok(p00, p10, p11):
                tris.append((p00, p10, p11, sub))
            if tri_ok(p00, p11, p01):
                tris.append((p00, p11, p01, sub))
        for k, s in enumerate(active):
            below = labels[k - 1] if k > 0 else frozenset()
            above = labels[k] if k < len(active) - 1 else frozenset()
            if below != above:
                a = (x0, _y_at((s[0], s[1]), x0))
                b = (x1, _y_at((s[0], s[1]), x1))
                if a != b:
                    walls.append(((a, b), below, above, s[2]))
    return tris, walls, rot


def _subdivide(tris, walls, k):
    """k rounds of global midpoint 4-way triangle split (+ matching wall-edge
    bisection) — midpoints are pure functions of the edge endpoints, so shared
    edges stay shared and the lifted mesh stays watertight on curved hosts."""
    for _ in range(k):
        nt = []
        for (p0, p1, p2, sub) in tris:
            m01 = ((p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2)
            m12 = ((p1[0] + p2[0]) / 2, (p1[1] + p2[1]) / 2)
            m20 = ((p2[0] + p0[0]) / 2, (p2[1] + p0[1]) / 2)
            nt += [(p0, m01, m20, sub), (m01, p1, m12, sub),
                   (m20, m12, p2, sub), (m01, m12, m20, sub)]
        tris = nt
        nw = []
        for ((a, b), below, above, own) in walls:
            m = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
            nw += [((a, m), below, above, own), ((m, b), below, above, own)]
        walls = nw
    return tris, walls


def _conform(faces, tol):
    """Resolve T-junctions: split every face edge at the (welded) vertices that
    lie ON it, then re-fan. Two sources need this — trapezoid side edges at
    slab boundaries (the neighbouring stack subdivides the same vertical line)
    and wall side edges at outline crossings (adjacent wall pieces span
    different z-intervals). Faces here are straight-edged in (x, y, z) proto
    space, so on-edge tests are exact-with-tolerance; inserted vertices reuse
    the neighbour's exact tuples, so the lift keeps them shared."""
    verts = {}
    for pts, _span in faces:
        for p in pts:
            verts[(round(p[0] / tol), round(p[1] / tol),
                   round(p[2] / tol))] = p
    vlist = list(verts.values())
    out = []
    for pts, span in faces:
        poly = []
        n = len(pts)
        for i in range(n):
            a, b = pts[i], pts[(i + 1) % n]
            poly.append(a)
            ab = (b[0] - a[0], b[1] - a[1], b[2] - a[2])
            l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2]
            if l2 < tol * tol:
                continue
            ins = []
            for v in vlist:
                av = (v[0] - a[0], v[1] - a[1], v[2] - a[2])
                t = (av[0] * ab[0] + av[1] * ab[1] + av[2] * ab[2]) / l2
                if t <= 1e-9 or t >= 1 - 1e-9:
                    continue
                dx = av[0] - t * ab[0]
                dy = av[1] - t * ab[1]
                dz = av[2] - t * ab[2]
                if dx * dx + dy * dy + dz * dz < tol * tol:
                    ins.append((t, v))
            for _t, v in sorted(ins):
                poly.append(v)
        if len(poly) == len(pts):
            out.append((pts, span))
            continue
        # CENTROID fan: unconditionally correct for a convex polygon with
        # collinear (inserted) boundary vertices — every inserted vertex stays
        # in the output, the Steiner point is interior (private to this face,
        # so it can't create a new T-junction), and no triangle degenerates.
        # (A boundary-corner fan silently DROPS insertions on its own edges.)
        m = len(poly)
        c = (sum(p[0] for p in poly) / m, sum(p[1] for p in poly) / m,
             sum(p[2] for p in poly) / m)
        for i in range(m):
            a, b = poly[i], poly[(i + 1) % m]
            if a != b:
                out.append(([c, a, b], span))
    return out


def region_meshes(fps, scale, sink, subdiv=0):
    """The §3.9 region assembly: (raised, cut) proto-meshes, each a list of
    faces [([(x, y, z), …], span)] in the INPUT frame (rotation undone), CCW
    seen from outside. `raised` unions into the host (base at −sink); `cut`
    subtracts (top above every raised cell + sink; its boundary vertices shift
    ε into raised neighbours so the diff never sees a coincident wall).
    Face spans: the smallest-area contributing footprint (most specific mark),
    ties to the later span; wall spans: the outline's owner."""
    # canonical footprint order — geometry, not source order, keys everything
    def _fp_key(fp):
        poly = fp["poly"]
        cx = sum(p[0] for p in poly) / len(poly)
        cy = sum(p[1] for p in poly) / len(poly)
        return (round(cx, 9), round(cy, 9), round(abs(_shoelace(poly)), 12),
                round(fp["dz"], 12), len(poly))
    fps = sorted(fps, key=_fp_key)
    depth_scale = max(abs(fp["dz"]) for fp in fps) or 1.0
    htol = _H_TOL_FRAC * depth_scale

    def H(sub):
        v = sum(fps[ix]["dz"] for ix in sub)
        return 0.0 if abs(v) < htol else v

    area = [abs(_shoelace(fp["poly"])) for fp in fps]

    def face_span(sub):
        best = min(sub, key=lambda ix: (area[ix], -ix))
        return fps[best]["spans"][-1]

    tris, walls, rot = arrangement(fps, scale)
    tris, walls = _subdivide(tris, walls, subdiv)
    cut_top = max([H(t[3]) for t in tris if H(t[3]) > 0.0], default=0.0) + sink

    # NB mixed boundaries (cut on one side, raised on the other): the cutter's
    # wall COINCIDES exactly with the raised solid's wall there. Blender's
    # exact boolean resolves overlapping coplanar faces correctly (verified
    # across the seeded relief fuzz) — a lateral ε offset was tried and made
    # things WORSE (offsetting a concave cut region self-intersects the cutter
    # → the solver misclassifies its interior and subtracts everything). The
    # ε/sagitta transversality rule stays where it is load-bearing: the
    # VERTICAL base sink against the host's chordal facets (the caller's
    # `sink`).
    un = -rot
    cu, su = fmath.cos(un), fmath.sin(un)

    # assembly stays in the ROTATED frame end-to-end (the conform pass and the
    # ε shift both need the exact frame the arrangement was computed in); the
    # canonical rotation is undone as the FINAL per-vertex map
    raised, cut = [], []
    for (p0, p1, p2, sub) in tris:
        h = H(sub)
        span = face_span(sub)
        if h > 0.0:
            raised.append(([(*p0, h), (*p1, h), (*p2, h)], span))
            raised.append(([(*p2, -sink), (*p1, -sink), (*p0, -sink)], span))
        elif h < 0.0:
            cut.append(([(*p2, h), (*p1, h), (*p0, h)], span))
            cut.append(([(*p0, cut_top), (*p1, cut_top), (*p2, cut_top)],
                        span))
    for ((a, b), below, above, own) in walls:
        hb, ha = H(below), H(above)
        span = fps[own]["spans"][-1]
        # raised-solid wall: between the raised extents of the two sides
        rb = hb if hb > 0.0 else None
        ra = ha if ha > 0.0 else None
        if rb is not None or ra is not None:
            z0 = -sink if (rb is None or ra is None) else min(rb, ra)
            z1 = max(v for v in (rb, ra) if v is not None)
            if z1 > z0:
                raised.append(([(*a, z0), (*b, z0), (*b, z1), (*a, z1)], span))
        # cut-solid wall (ε-shifted onto the raised side AFTER conform)
        cb = hb if hb < 0.0 else None
        ca = ha if ha < 0.0 else None
        if cb is not None or ca is not None:
            z0 = min(v for v in (cb, ca) if v is not None)
            z1 = cut_top if (cb is None or ca is None) else max(cb, ca)
            if z1 > z0:
                cut.append(([(*a, z0), (*b, z0), (*b, z1), (*a, z1)], span))
    # conform tolerance: comfortably above float noise on exact-by-construction
    # coordinates, far below any legal feature (the coincidence band upstream
    # keeps distinct outlines ≥ ~5e-4·span apart)
    tol = 8e-7 * scale
    raised = _conform(raised, tol)
    cut = _conform(cut, tol)

    def unrot(faces):
        return [([out2(p) for p in pts], span) for pts, span in faces]

    def out2(p):
        return (cu * p[0] - su * p[1], cu * p[1] + su * p[0], p[2])
    return unrot(raised), unrot(cut)
