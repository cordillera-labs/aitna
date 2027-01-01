"""The SHADING NORMAL of a realized mesh: the normal of the surface that the program
describes, sampled at each face corner.  RUNS INSIDE BLENDER.

The twin of `rust/aitna-core/src/shade.rs`, which states the model, the reason for it
and the fallback. The two files hold the same functions; this one works on POLYGONS,
because a Blender mesh keeps them. A polygon splits into the triangles of the shared
rule (`realize.rs::triangulate`), so both sides record and read the same facets.

A point, a tangent and a normal are plain f64 triples here. mathutils stores float32.
"""
import math

from .. import fmath
from . import curve as _curve

CREASE_DEG = 28.0       # `shade.rs::CREASE_DEG`: the cutoff of the fallback
SMOOTH_SIN = 1.0e-3     # `shade.rs::SMOOTH_SIN`
FACE_AGREE = 0.05       # `shade.rs::FACE_AGREE`
MATCH_REL = 4.0e-6      # `shade.rs::MATCH_REL`
BAND_TANGENT = 0.6      # `shade.rs::BAND_TANGENT`
_FLAT = 1.0 - 1e-14
_ZERO = (0.0, 0.0, 0.0)


def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def muls(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def length(a):
    return math.sqrt(dot(a, a))


def unit(a):
    n = length(a)
    return muls(a, 1.0 / n) if 1e-300 < n < math.inf else _ZERO


def face_normal(p):
    """The unit geometric normal of a polygon (Newell), or zero for no area."""
    if len(p) == 3:
        return unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))
    s = _ZERO
    for i in range(1, len(p) - 1):
        s = add(s, cross(sub(p[i], p[0]), sub(p[i + 1], p[0])))
    return unit(s)


def _on_side(n, f):
    n = unit(n)
    d = dot(n, f)
    return n if d >= FACE_AGREE else muls(n, -1.0) if d <= -FACE_AGREE else f


def split(p, folds=None):
    """The corner triples of the triangles of polygon `p`, by the shared rule."""
    if len(p) == 4:
        if folds is None:
            d = sub(p[2], p[0])
            folds = dot(cross(sub(p[1], p[0]), d), cross(sub(p[3], p[0]), d)) > 0.0
        if folds:
            return [(0, 1, 3), (1, 2, 3)]
    return [(0, k, k + 1) for k in range(1, len(p) - 1)]


class NormalField:
    """`patches` is a list of `(p, n, piece)` triangles, `rims` of `(a, b, ta, tb)` segments.
    `piece` says what the triangle samples (`shade.rs::Piece`): one of `PIECES`, or "guess",
    which `crease` makes and where the surface can be flat."""

    def __init__(self):
        self.patches = []
        self.rims = []

    def extend(self, o):
        self.patches.extend(o.patches)
        self.rims.extend(o.rims)

    def transform(self, mat):
        """Carry the field through the affine `mat` (`shade.rs::transform`)."""
        xp, o = mat.xform_point, mat.xform_point(_ZERO)
        cols = [sub(xp(e), o) for e in ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0))]
        lin = lambda v: add(add(muls(cols[0], v[0]), muls(cols[1], v[1])), muls(cols[2], v[2]))
        self.rims = [(xp(a), xp(b), unit(lin(s)), unit(lin(t))) for a, b, s, t in self.rims]
        old, self.patches = self.patches, []
        if abs(mat.linear_det()) < 1e-300:
            return
        # the cofactor matrix: its columns are the cross products of the columns
        c = (cross(cols[1], cols[2]), cross(cols[2], cols[0]), cross(cols[0], cols[1]))
        nrm = lambda n: add(add(muls(c[0], n[0]), muls(c[1], n[1])), muls(c[2], n[2]))
        for p, n, piece in old:
            self.push([xp(q) for q in p], [nrm(q) for q in n], piece)

    def push(self, p, n, piece="wall"):
        """Record one triangle; a flat one records nothing."""
        f = face_normal(p)
        if f == _ZERO:
            return
        n = [_on_side(q, f) for q in n]
        if any(dot(q, f) <= _FLAT for q in n):
            self.patches.append((tuple(tuple(q) for q in p), tuple(n), piece))

    def push_known(self, p, n):
        """Record one face whose normals are known, with their side (`shade.rs::record_known`). A
        facet with almost no height keeps them, because its own normal is a rounding."""
        for t in split(p):
            q = [p[i] for i in t]
            if face_normal(q) != _ZERO:
                self.patches.append((tuple(tuple(x) for x in q), tuple(unit(n[i]) for i in t), "fill"))

    def push_poly(self, p, n, piece="wall"):
        """Record one polygon, as the triangles of the shared split."""
        for i, j, k in split(p):
            self.push((p[i], p[j], p[k]), (n[i], n[j], n[k]), piece)

    def push_rim(self, a, b, t):
        c = unit(sub(b, a))
        if c != _ZERO and (dot(t[0], c) <= _FLAT or dot(t[1], c) <= _FLAT):
            self.rims.append((tuple(a), tuple(b), t[0], t[1]))

    def side(self, a, b):
        """The outline tangents at the ends of the edge `a` to `b`."""
        c = unit(sub(b, a))
        tol = 1e-6 + MATCH_REL * max(max(map(abs, a)), max(map(abs, b)))
        best = None
        for ra, rb, ta, tb in self.rims:
            d = sub(rb, ra)
            l2 = dot(d, d)
            got = []
            for p in (a, b):
                t = min(1.0, max(0.0, dot(sub(p, ra), d) / l2))
                got.append((t, length(sub(p, add(ra, muls(d, t))))))
            e = max(got[0][1], got[1][1])
            if e > tol or (best is not None and best[0] <= e):
                continue
            sg = -1.0 if dot(d, c) < 0.0 else 1.0
            best = (e, tuple(unit(muls(add(muls(ta, 1.0 - t), muls(tb, t)), sg))
                             for t, _ in got))
        return best[1] if best else (c, c)


def smooth_join(t0, t1):
    return dot(t0, t1) > 0.0 and length(cross(t0, t1)) < SMOOTH_SIN


def path_sides(pieces, pts, steps=None):
    """The tangents at the two ends of each step of the polyline `pts` that samples
    `pieces`, `steps[i]` steps for piece `i` (the canonical count by default)."""
    out = [(c, c) for c in (unit(sub(b, a)) for a, b in zip(pts, pts[1:]))]
    if steps is None:
        steps = [_curve.canonical_steps(pc) for pc in pieces]
    if sum(steps) != len(out):
        return out
    k = 0
    for pc, n in zip(pieces, steps):
        for i in range(n):
            c = out[k][0]
            ends = []
            for t in (i / n, (i + 1) / n):
                d = unit(_curve.piece_deriv(pc, t))
                ends.append(d if dot(d, c) > 0.0 else c)
            out[k] = tuple(ends)
            k += 1
    return out


def edge_sides(pts):
    """The step tangents of an EDGE rail, by the fallback cutoff
    (`realize.rs::edge_sides`)."""
    out = [list(s) for s in path_sides([], pts)]
    n, lim = len(out), fmath.cos(math.radians(CREASE_DEG))
    chord = [s[0] for s in out]
    closed = len(pts) > 2 and length(sub(pts[0], pts[-1])) < 1e-6
    for j in range(0 if closed else 1, n):
        i = (j - 1) % n
        if dot(chord[i], chord[j]) > lim:
            t = unit(add(muls(chord[i], length(sub(pts[i + 1], pts[i]))),
                         muls(chord[j], length(sub(pts[j + 1], pts[j])))))
            out[i][1] = out[j][0] = t
    return [tuple(s) for s in out]


def xform_sides(sides, mat):
    o = mat.xform_point(_ZERO)
    f = lambda t: unit(sub(mat.xform_point(t), o))
    return [(f(a), f(b)) for a, b in sides]


# --------------------------------------------------------------------------- #
#  reading the field                                                           #
# --------------------------------------------------------------------------- #

def _nearest(p, x):
    """The distance from `x` to the triangle `p`, and the barycentric weights of the
    nearest point."""
    u, v, w = sub(p[1], p[0]), sub(p[2], p[0]), sub(x, p[0])
    uu, uv, vv = dot(u, u), dot(u, v), dot(v, v)
    wu, wv = dot(w, u), dot(w, v)
    den = uu * vv - uv * uv
    if den > 0.0:
        b1, b2 = (vv * wu - uv * wv) / den, (uu * wv - uv * wu) / den
        if b1 >= 0.0 and b2 >= 0.0 and b1 + b2 <= 1.0:
            return length(sub(w, add(muls(u, b1), muls(v, b2)))), (1.0 - b1 - b2, b1, b2)
    best = (math.inf, (1.0, 0.0, 0.0))
    for i in range(3):
        j = (i + 1) % 3
        e = sub(p[j], p[i])
        l2 = dot(e, e)
        t = min(1.0, max(0.0, dot(sub(x, p[i]), e) / l2)) if l2 > 0.0 else 0.0
        d = length(sub(x, add(p[i], muls(e, t))))
        if d < best[0]:
            b = [0.0, 0.0, 0.0]
            b[i], b[j] = 1.0 - t, t
            best = (d, tuple(b))
    return best


def scale_of(pts):
    return max((abs(c) for p in pts for c in p), default=0.0)


def _tree(patches):
    """A tree of boxes over the triangles `patches`: `(lo, hi, None, left, right)`, or
    `(lo, hi, indexes)` at a leaf (`shade.rs::Tree`). `mathutils.bvhtree` cannot do this
    work: it measures in float32, and on a thin triangle its nearest point is wrong by
    more than any useful tolerance."""
    import numpy as np
    if not patches:
        return None
    pts = np.array([p for p, _, _ in patches], "f8")
    lo, hi, mid = pts.min(axis=1), pts.max(axis=1), pts.sum(axis=1)

    def build(ids):
        a, b = lo[ids].min(axis=0), hi[ids].max(axis=0)
        box = tuple(a.tolist()), tuple(b.tolist())
        if len(ids) <= 8:
            return (*box, [(j, lo[j].tolist(), hi[j].tolist()) for j in ids.tolist()])
        ids = ids[np.argsort(mid[ids, int(np.argmax(b - a))], kind="stable")]
        h = len(ids) // 2
        return (*box, None, build(ids[:h]), build(ids[h:]))

    return build(np.arange(len(patches)))


def _near(tree, x, eps):
    """The indexes of the patches whose box is within `eps` of the point `x`."""
    out, stack = [], [tree] if tree else []
    (x0, y0, z0), (x1, y1, z1) = [c - eps for c in x], [c + eps for c in x]
    while stack:
        t = stack.pop()
        a, b = t[0], t[1]
        if x1 < a[0] or x0 > b[0] or y1 < a[1] or y0 > b[1] or z1 < a[2] or z0 > b[2]:
            continue
        if t[2] is None:
            stack += (t[4], t[3])
            continue
        for j, a, b in t[2]:
            if not (x1 < a[0] or x0 > b[0] or y1 < a[1] or y0 > b[1]
                    or z1 < a[2] or z0 > b[2]):
                out.append(j)
    return out


class Reader:
    """Reads a list of `(p, n, piece)` triangles at a face (`shade.rs::Reader`)."""

    def __init__(self, patches, scale):
        self.patches = patches
        self.facets = [face_normal(p) for p, _, _ in patches]
        self.eps = 1e-9 + MATCH_REL * scale
        self.tree = _tree(patches)

    def find(self, x, f, poly, turn=1e-3, eps=None):
        """The index of the patch that holds the point `x` of a face with normal `f` and
        corners `poly`, and the weights of `x` in it; or None. `1 − cos` of the angle between the
        two normals is at most `turn`, and the patch is at most `eps` away."""
        best, eps = None, eps or self.eps
        for j in _near(self.tree, x, eps):
            p, g = self.patches[j][0], self.facets[j]
            off = 0.0 if f == _ZERO else 1.0 - abs(dot(f, g))
            if off > turn:
                continue
            fit = max(abs(dot(sub(q, p[0]), g)) for q in poly)
            if fit > eps:
                continue
            d, b = _nearest(p, x)
            if d > eps:
                continue
            key = (max(d, fit) / eps + 1e3 * off, j)
            if best is None or key < best[0]:
                best = (key, b)
        return (best[0][1], best[1]) if best else None

    def one_wall(self, ends, f, g):
        """Do two flat faces, each `(normal, outline)`, lie on one smooth surface along their
        common line `ends`? (`shade.rs::Reader::one_wall`)"""
        def on_face(x, n, poly):
            # a boolean can leave a face so thin that its own normal is some degrees off
            return self.find(x, n, [x]) or self.find(x, n, poly, 0.034, 30.0 * self.eps)

        def normal(x, n, poly):
            got = on_face(x, n, poly)
            return self._eval(*got, n) if got else n

        def agree(a, b):
            return dot(a, b) > 0.0 and length(cross(a, b)) < SMOOTH_SIN
        if all(agree(normal(x, *f), normal(x, *g)) for x in ends):
            return True
        mid = muls(add(*ends), 0.5)
        j, k = on_face(mid, *f), on_face(mid, *g)
        if j is None or k is None:
            return False
        p, q = self.patches[j[0]], self.patches[k[0]]
        shared = [(a, b) for a in range(3) for b in range(3)
                  if length(sub(p[0][a], q[0][b])) <= self.eps]
        return len(shared) >= 2 and any(
            agree(_on_side(p[1][a], f[0]), _on_side(q[1][b], g[0])) for a, b in shared)

    def _eval(self, j, b, f):
        n = self.patches[j][1]
        v = add(add(muls(n[0], b[0]), muls(n[1], b[1])), muls(n[2], b[2]))
        return _on_side(v, self.facets[j] if f == _ZERO else f)

    def _planar(self, poly):
        f = face_normal(poly)
        c = muls((sum(p[0] for p in poly), sum(p[1] for p in poly), sum(p[2] for p in poly)),
                 1.0 / len(poly))
        got = self.find(c, f, poly)
        if got is None and len(poly) > 3:
            # the centroid of a concave polygon can lie outside it
            for i, j, k in split(poly):
                m = muls(add(add(poly[i], poly[j]), poly[k]), 1.0 / 3.0)
                got = got or self.find(m, f, poly)
        if got is None:
            return None
        out = []
        for x in poly:
            d, b = _nearest(self.patches[got[0]][0], x)
            alt = self.find(x, f, poly) if d > self.eps else None
            out.append(self._eval(*(alt or (got[0], b)), f))
        return out

    def at_points(self, pts):
        """The normals at the points of a face with no width, by position alone."""
        got = [self.find(x, _ZERO, [x]) for x in pts]
        return None if None in got else [self._eval(*g, _ZERO) for g in got]

    def face(self, poly):
        """The shading normal at each corner of `poly`, or None when it is flat."""
        if len(poly) != 4:
            return self._planar(poly)
        # a quad can bend: read its two triangles. A transform or a rounding can turn the
        # split of a nearly flat quad over, so the other diagonal is the second try.
        for tris in (split(poly), split(poly, folds=split(poly)[0] == (0, 1, 2))):
            got, out = [self._planar([poly[i] for i in t]) for t in tris], [None] * 4
            for t, n in zip(tris, got):
                for i, k in enumerate(t):
                    if n is not None and out[k] is None:
                        out[k] = n[i]
            if any(n is not None for n in got):
                f = face_normal(poly)
                return [_on_side(n or f, f) for n in out]
        return None


def smooth_faces(polys, field):
    """The corner normals of each polygon (a list of point lists); None for a flat one."""
    if not field.patches:
        return [None] * len(polys)
    rd = Reader(field.patches, scale_of(q for p in polys for q in p))
    return [rd.face(p) for p in polys]


PIECES = ("wall", "strip", "fill")


def pieces(polys, patches):
    """The piece of CURVED surface that each polygon samples; None for a flat one, and for one
    that only a guess of `crease` calls curved (`shade.rs::pieces`)."""
    out = [None] * len(polys)
    for piece in PIECES:
        known = NormalField()
        known.patches = [q for q in patches if q[2] == piece]
        for i, n in enumerate(smooth_faces(polys, known)):
            if n is not None and out[i] is None:
                out[i] = piece
    return out


# --------------------------------------------------------------------------- #
#  the ops that make new surface                                               #
# --------------------------------------------------------------------------- #

def _corner_angle(p, k):
    a, b = sub(p[(k + 1) % len(p)], p[k]), sub(p[k - 1], p[k])
    return fmath.atan2(length(cross(a, b)), dot(a, b))


def crease(polys, field):
    """THE FALLBACK (`shade.rs::crease`): blend `polys` by the angle between them."""
    lim = fmath.cos(math.radians(CREASE_DEG))
    geo = [face_normal(p) for p in polys]
    fans = {}
    for i, p in enumerate(polys):
        for k, q in enumerate(p):
            fans.setdefault(tuple(q), []).append((i, _corner_angle(p, k)))
    for i, p in enumerate(polys):
        ns = []
        for q in p:
            s = _ZERO
            for j, a in fans[tuple(q)]:
                if dot(geo[j], geo[i]) > lim:
                    s = add(s, muls(geo[j], a))
            ns.append(s)
        field.push_poly(p, ns, "guess")


def mesh_polys(me):
    """The polygons of a bpy mesh as point lists, and their vertex index lists."""
    co = [tuple(v.co) for v in me.vertices]
    idx = [tuple(p.vertices) for p in me.polygons]
    return [[co[i] for i in p] for p in idx], idx


def boundary_edges(idx):
    """The edges that one face uses, each in the direction of its face."""
    seen, back = {}, {}
    for p in idx:
        for a, b in zip(p, p[1:] + p[:1]):
            k = (min(a, b), max(a, b))
            seen[k] = seen.get(k, 0) + 1
            back[k] = (a, b)
    return [back[k] for k, n in seen.items() if n == 1]


def solidify_field(field, src, out_co):
    """The field that `solidify` adds (`shade.rs::solidify_field`). `src` is
    `(co, idx)` of the source, and `out_co` the vertices of the result: one half holds
    the displaced copies and the other the originals. Blender puts the half on the side
    of the normal first, so a negative thickness puts the originals first."""
    out = NormalField()
    out.patches = list(field.patches)
    co, idx = src
    k = len(co)
    if len(out_co) != 2 * k or not (field.patches or field.rims):
        return out
    drift = lambda half: sum(length(sub(p, q)) for p, q in zip(half, co))
    top, low = out_co[:k], out_co[k:]
    moved = top if drift(top) > drift(low) else low
    for p, n in zip(idx, smooth_faces([[co[i] for i in p] for p in idx], field)):
        if n is not None:
            out.push_poly([moved[i] for i in p], n)
    if field.rims:
        for a, b in boundary_edges(idx):
            s = field.side(co[a], co[b])
            q = [top[b], top[a], low[a], low[b]]
            na, nb = cross(s[0], sub(q[1], q[2])), cross(s[1], sub(q[0], q[3]))
            out.push_poly(q, [nb, na, na, nb])
    return out


def offset_field(field, src, out_co):
    """The field of `_surface_offset`, which keeps the vertex indexes."""
    out = NormalField()
    co, idx = src
    for p, n in zip(idx, smooth_faces([[co[i] for i in p] for p in idx], field)):
        if n is not None:
            out.push_poly([out_co[i] for i in p], n)
    if field.rims:
        for a, b in boundary_edges(idx):
            out.push_rim(out_co[a], out_co[b], field.side(co[a], co[b]))
    return out


def bevel_field(field, src, dst, segs, flat=False, cut=None):
    """The field of a bevel (`shade.rs::bevel_field` states the rules). Blender's bevel
    does not say which faces it made, so a face of the result that lies in a face of the
    source is a source face, pulled in, and each other face is new. `src` and `dst` are
    `(co, idx)`. `cut` is the `sheet.Cut` that made `dst`, when it is not from Blender: it
    knows its faces, and in `known` the normals of the faces of a ball that runs over a rim."""
    out = NormalField()
    out.patches = list(field.patches)
    flat = flat or segs == 1
    known = cut.known if cut is not None else {}
    for fi in sorted(known):
        out.push_known([dst[0][i] for i in dst[1][fi]], known[fi])
    if flat and not field.patches:
        return out
    (sco, sidx), (dco, didx) = src, dst
    source = Reader([((sco[p[i]], sco[p[j]], sco[p[k]]), None, "wall")
                     for p in sidx for i, j, k in split([sco[v] for v in p])],
                    scale_of(sco))
    polys = [[dco[i] for i in p] for p in didx]
    geo = [face_normal(p) for p in polys]
    is_old = []
    for p, f in zip(polys, geo) if cut is None else ():
        i, j, k = split(p)[0]
        t = [p[i], p[j], p[k]]
        c = muls(add(add(t[0], t[1]), t[2]), 1.0 / 3.0)
        is_old.append(source.find(c, face_normal(t), t) is not None)
    if cut is not None:
        is_old = [kind == "face" for kind, _ in cut.made]
    smooth = smooth_faces([p for p, o in zip(polys, is_old) if o], field)
    thin, pulled = 1e-6 * scale_of(dco), Reader(field.patches, scale_of(dco))
    corner, it = {}, iter(smooth)            # (face, vertex) -> source normal
    old_at, side_of = {}, {}
    for fi, p in enumerate(didx):
        if not is_old[fi]:
            continue
        n = next(it)
        # two bands can meet and leave a source face between them with no width. Its
        # normal is then a rounding: the position alone finds the source piece, and both
        # of its sides count.
        q = polys[fi]
        flat_out = _no_width(q, thin)
        if flat_out:
            n = pulled.at_points(q)
            if n is None and None not in (got := [source.find(x, _ZERO, [x]) for x in q]):
                n = [source.facets[j] for j, _ in got]
        for k, v in enumerate(p):
            corner[fi, v] = n[k] if n is not None else geo[fi]
            old_at.setdefault(v, []).append(corner[fi, v])
            if flat_out:
                old_at[v].append(muls(corner[fi, v], -1.0))
            w = p[(k + 1) % len(p)]
            side_of[min(v, w), max(v, w)] = fi
    # The strip over one source edge is a chain of `segs` quads from one source face to
    # another. `strips` holds each chain as `(faces, its outline, the two source faces)`.
    by_edge = {}
    for fi, p in enumerate(didx):
        if not is_old[fi]:
            for k, v in enumerate(p):
                w = p[(k + 1) % len(p)]
                by_edge.setdefault((min(v, w), max(v, w)), []).append(fi)
    key = lambda a, b: (min(a, b), max(a, b))
    strips, taken = [], set()
    for (v, w), g0 in side_of.items() if cut is None else ():
        chain, a, b, rows = [], v, w, [(v, w)]
        while True:
            nxt = [f for f in by_edge.get(key(a, b), ())
                   if f not in chain and f not in taken and len(didx[f]) == 4]
            if not nxt or len(chain) == segs:
                break
            p = didx[nxt[0]]
            k = next(i for i in range(4) if key(p[i], p[(i + 1) % 4]) == key(a, b))
            chain.append(nxt[0])
            # the opposite side, in the order that follows `a` and `b`
            c, d = p[(k + 2) % 4], p[(k + 3) % 4]
            a, b = (d, c) if p[k] == a else (c, d)
            rows.append((a, b))
        g1 = side_of.get(key(a, b))
        if len(chain) == segs and g1 is not None:
            taken.update(chain)
            strips.append((chain, (v, w, b, a), g0, g1, rows))
    if flat:
        for chain, (v, w, b, a), g0, g1, rows in strips:
            for k, fi in enumerate(chain):
                at, t = {}, (k + 0.5) / len(chain)
                for x, y, e in ((v, a, 0), (w, b, 1)):
                    at[rows[k][e]] = at[rows[k + 1][e]] = _between(
                        corner[g0, x], corner[g1, y], t)
                out.push_poly(polys[fi], [at[x] for x in didx[fi]], "strip")
        for rows, (ra, rb), n0, n1 in cut.bands if cut is not None else ():
            def best(v, f):
                return max(old_at.get(v, (f,)), key=lambda q: dot(q, f))
            for k, row in enumerate(rows):
                t = (k + 0.5) / len(rows)
                na, nb = (unit(_between(best(r[0], n0), best(r[-1], n1), t)) for r in (ra, rb))
                for fi, at in row:               # `at` goes from `rb` to `ra`
                    at = at or [float(v in (ra[k], ra[k + 1])) for v in didx[fi]]
                    out.push_poly(polys[fi], [add(muls(nb, 1.0 - x), muls(na, x)) for x in at], "strip")
        return out                           # the corner faces of a chamfer are flat
    way = {}
    for rows, (ra, rb), _, _ in cut.bands if cut is not None else ():
        way.update({fi: unit(sub(dco[rb[0]], dco[ra[0]])) for row in rows for fi, _ in row})
    for chain, (v, w, _, _), _, _, _ in strips:
        way.update(dict.fromkeys(chain, unit(sub(dco[w], dco[v]))))
    fan = {}
    for fi, p in enumerate(didx):
        if not is_old[fi] and fi not in known and not _no_width(polys[fi], thin):    # else it is a rounding
            for k, v in enumerate(p):
                fan.setdefault(v, []).append(
                    (way.get(fi), muls(geo[fi], _corner_angle(polys[fi], k))))

    def at(v, f, own):
        n = max(old_at.get(v, ()), key=lambda q: dot(q, f), default=None)
        return n if n is not None and dot(n, f) > BAND_TANGENT else _band_mean(fan.get(v, ()), own)

    # the corner fills: faces that no strip made, joined by their vertices
    patch = {}

    def root(v):
        while patch.setdefault(v, v) != v:
            v = patch[v]
        return v

    for fi, p in enumerate(didx):
        if not is_old[fi] and fi not in way and fi not in known:
            r = [root(v) for v in p]
            patch.update(dict.fromkeys(r, min(r)))
    # the rim of each fill: the vertices that a strip also has, with their normals
    rim = {}
    for v in sorted(patch):
        if any(d is not None for d, _ in fan.get(v, ())):
            n = unit(at(v, unit(_band_mean(fan[v], None)), None))
            rim.setdefault(root(v), []).append((dco[v], n))
    balls = {r: _corner_ball(pn) for r, pn in rim.items()}
    for fi, p in enumerate(didx):
        if is_old[fi] or fi in known:
            continue
        ball = None if fi in way else balls.get(root(p[0]))
        if ball:
            c, r = ball
            ns = [muls(sub(dco[v], c), math.copysign(1.0, r)) for v in p]
        else:
            ns = [at(v, geo[fi], way.get(fi)) for v in p]
        out.push_poly(polys[fi], ns, "strip" if fi in way else "fill")
    return out


def _between(n0, n1, t):
    """`shade.rs::between`."""
    angle = fmath.acos(max(-1.0, min(1.0, dot(n0, n1))))
    if t == 0.5 or angle < 1e-9:
        return add(n0, n1)
    return add(muls(n0, fmath.sin((1.0 - t) * angle)), muls(n1, fmath.sin(t * angle)))


def _no_width(p, thin):
    """Is the polygon `p` thinner than `thin`?"""
    area2 = max(length(cross(sub(p[j], p[0]), sub(p[j + 1], p[0]))) for j in range(1, len(p) - 1))
    return area2 <= thin * max(length(sub(p[j], p[j - 1])) for j in range(len(p)))


def _corner_ball(rim):
    """`shade.rs::corner_ball`."""
    k = 1.0 / len(rim)
    p0 = n0 = _ZERO
    for p, n in rim:
        p0, n0 = add(p0, muls(p, k)), add(n0, muls(n, k))
    den = sum(dot(sub(n, n0), sub(n, n0)) for _, n in rim)
    if len(rim) < 4 or den < 1e-6:
        return None
    r = sum(dot(sub(p, p0), sub(n, n0)) for p, n in rim) / den
    c = sub(p0, muls(n0, r))
    if all(length(sub(sub(p, c), muls(n, r))) < 0.02 * abs(r) for p, n in rim):
        return c, r
    return None


def _band_mean(fan, own):
    """`shade.rs::band_mean`."""
    lim, on_strip = fmath.cos(math.radians(CREASE_DEG)), any(d is not None for d, _ in fan)
    s = _ZERO
    for d, w in fan:
        if (d is not None) == on_strip if own is None else d and abs(dot(d, own)) > lim:
            s = add(s, w)
    return s


# --------------------------------------------------------------------------- #
#  the primitives and the ruled bands                                          #
# --------------------------------------------------------------------------- #

def prim_field(kind, params, co, idx):
    """The field of one primitive in its own frame; `co` and `idx` are its mesh."""
    out = NormalField()
    if kind == "sphere":
        for p in idx:
            pts = [co[i] for i in p]
            out.push_poly(pts, pts)          # the normal of a ball is the position
    elif kind in ("cyl", "cone"):
        r0, r1 = (params["r"],) * 2 if kind == "cyl" else (params["r0"], params["r1"])
        h = params["h"]
        for p in idx:
            pts = [co[i] for i in p]
            if max(q[2] for q in pts) - min(q[2] for q in pts) < 0.5 * abs(h):
                continue                     # a cap
            # the wall's normal over a rim point; an apex takes the facet's middle
            ns = []
            for q in pts:
                r = math.hypot(q[0], q[1])
                ns.append((h * q[0] / r, h * q[1] / r, r0 - r1) if r > 1e-9 * abs(h) else None)
            mid = _ZERO
            for n in ns:
                mid = add(mid, n or _ZERO)
            out.push_poly(pts, [n or mid for n in ns])
    elif kind in ("disc", "annulus", "sector"):
        for a, b in boundary_edges(idx):
            pa, pb = co[a], co[b]
            if min(math.hypot(*pa[:2]), math.hypot(*pb[:2])) == 0.0:
                continue                     # the straight side of a sector
            s = -1.0 if pa[0] * pb[1] - pa[1] * pb[0] < 0.0 else 1.0
            t = lambda p: unit((-s * p[1], s * p[0], 0.0))
            out.push_rim(pa, pb, (t(pa), t(pb)))
    return out


def band_field(polys, ring):
    """The field of ruled bands between rings (`realize.rs::bridge_rings`). `ring` maps a
    point to `(ring id, index, sides)`, where `sides` holds the ring's step tangents.
    The normal at a corner is normal to the outline tangent and to the ruling, the edge
    that leads to the other ring."""
    out = NormalField()
    for p in polys:
        at = [ring[q] for q in p]
        ns = []
        for k, (rid, i, sides) in enumerate(at):
            n = len(sides)
            nxt, prv = at[(k + 1) % len(p)], at[k - 1]
            rule, t = _ZERO, None
            for o, q in ((nxt, p[(k + 1) % len(p)]), (prv, p[k - 1])):
                if o[0] != rid:
                    rule = add(rule, sub(q, p[k]))
                elif o[1] == (i + 1) % n:
                    t = sides[i][0]
                else:
                    t = sides[o[1]][1]
            ns.append(cross(t if t is not None else sides[i][0], rule))
        out.push_poly(p, ns)
    return out


def sheet_facet(p0, p1, side):
    """One step of an open loft sheet as `(corners, normals)`. `p0` and `p1` are the
    paired samples at its ends and `side` their section tangents
    (`loft.sheet_sides`). The normal is profile × ruling. A section that is one point
    has no tangent, so it reads the other one, and its corner takes the mean of the
    step (`realize.rs::sheet_facet`)."""
    at = []
    for q, t in ((p0, 0), (p1, 1)):
        ta, tb = side[0][t], side[1][t]
        rule = sub(q[1], q[0])
        at.append((unit(cross(ta if ta != _ZERO else tb, rule)),
                   unit(cross(tb if tb != _ZERO else ta, rule))))
    out = {}
    for q, n in ((p0[0], at[0][0]), (p1[0], at[1][0]), (p1[1], at[1][1]), (p0[1], at[0][1])):
        out[tuple(q)] = add(out.get(tuple(q), _ZERO), n)
    return list(out), list(out.values())


def lathe_field(polys, chain, sides, closed):
    """The field of a lathe about +Z in the profile's frame. `chain` is the meridian and
    `sides` its step tangents (`realize.rs::bm_revolve`)."""
    out, n = NormalField(), len(chain)
    flat = [(math.hypot(q[0], q[1]), q[2]) for q in chain]
    near = {}

    def index(q):
        key = (round(math.hypot(q[0], q[1]), 6), round(q[2], 6))
        if key not in near:
            r, z = math.hypot(q[0], q[1]), q[2]
            d = [(r - a) ** 2 + (z - b) ** 2 for a, b in flat]
            m = min(d)
            near[key] = [k for k in range(n) if d[k] <= m + 1e-14]
        return near[key]

    for p in polys:
        at = [index(q) for q in p]
        step = next(((k, (k + 1) % n) for k in range(n if closed else n - 1)
                     if all(k in a or (k + 1) % n in a for a in at)
                     and any(k in a for a in at) and any((k + 1) % n in a for a in at)), None)
        if step is None:
            continue
        k, k1 = step
        turn = []                            # the sweep angle's cosine and sine
        for q, a in zip(p, at):
            j = k if k in a else k1
            c = chain[j]
            r2 = c[0] * c[0] + c[1] * c[1]
            turn.append((j, None) if flat[j][0] < 1e-9 else
                        (j, ((q[0] * c[0] + q[1] * c[1]) / r2, (q[1] * c[0] - q[0] * c[1]) / r2)))
        known = [t for _, t in turn if t is not None]
        if not known:
            continue
        mid = unit((sum(t[0] for t in known), sum(t[1] for t in known), 0.0))
        ns = []
        for j, t in turn:
            c, s = t if t is not None else mid[:2]
            v = chain[j] if t is not None else chain[k1 if j == k else k]
            rot = lambda w: (w[0] * c - w[1] * s, w[0] * s + w[1] * c, w[2])
            q = rot(v)
            ns.append(cross((-q[1], q[0], 0.0), rot(sides[k][0 if j == k else 1])))
        out.push_poly(p, ns)
    return out


NORMAL_ATTR = "custom_normal"
PIECE_ATTR = "aitna_piece"      # face int: 0, or 1 + the index in `PIECES`


def apply(obj, field):
    """Give `obj` the shading normals of `field`, as Blender's FREE custom normals: a
    float vector for each face corner, which Blender does not compress. An object with
    no smooth face keeps flat shading and gets no attribute. No vertex moves. The
    attribute wins over the flat flag of a face (`use_smooth`; measured, Blender 5.2)."""
    me = obj.data
    polys, _ = mesh_polys(me)
    got = smooth_faces(polys, field)
    if all(n is None for n in got):
        return
    flat = []
    for p, n in zip(polys, got):
        for q in n if n is not None else [face_normal(p)] * len(p):
            flat.extend(q if q != _ZERO else (0.0, 0.0, 1.0))
    if (old := me.attributes.get(NORMAL_ATTR)) is not None:
        me.attributes.remove(old)
    me.attributes.new(NORMAL_ATTR, "FLOAT_VECTOR", "CORNER").data.foreach_set("vector", flat)
    of = [0 if p is None else 1 + PIECES.index(p) for p in pieces(polys, field.patches)]
    if (old := me.attributes.get(PIECE_ATTR)) is not None:
        me.attributes.remove(old)
    me.attributes.new(PIECE_ATTR, "INT", "FACE").data.foreach_set("value", of)
    me.update()
