"""When do two parts touch? The contact graph that `W-FLOAT` and `I-LOOSE` read, the
piece count, and the neighbour of a part that touches nothing.

THE CONTRACT is the module note of `rust/aitna-core/src/review/contact.rs`. Two parts touch
when a triangle of each is within what the two MESHES lose there: the chord errors of the
two triangles, plus the rounding. The tolerance is no share of a size.
"""
import math

from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
from mathutils.geometry import closest_point_on_tri

from aitna import rigmath as _rigmath
from aitna.bpy import realize as R


def _chord_error(p, n):
    """The most that the denoted surface leaves the flat triangle `p` with the corner
    normals `n` (`contact.rs::chord_error`)."""
    def edge(i, j):
        half = math.sqrt(max(0.0, 0.5 * (1.0 + n[i].dot(n[j]))))
        return abs((p[j] - p[i]).dot(n[j] - n[i])) / (4.0 * (1.0 + half))
    x, y, z = edge(1, 2), edge(2, 0), edge(0, 1)
    top = max(x, y, z)
    if x < y + z and y < z + x and z < x + y:
        den = 2.0 * (x * y + y * z + z * x) - x * x - y * y - z * z
        if den > 0.0:
            return max(top, 4.0 * x * y * z / den)
    return top


class Body:
    """One island: its triangles, and what each of them loses."""

    def __init__(self, owner, tris, sag):
        self.owner, self.tris, self.sag = owner, tris, sag
        pts = [v for t in tris for v in t]
        self.lo = [min(v[d] for v in pts) for d in range(3)]
        self.hi = [max(v[d] for v in pts) for d in range(3)]
        self.far = max(map(abs, self.lo + self.hi))
        self.most = max(sag)
        self.mid = [(t[0] + t[1] + t[2]) / 3.0 for t in tris]
        self.rad = [max((v - m).length for v in t) for t, m in zip(tris, self.mid)]
        self._tree = None

    @property
    def tree(self):
        if self._tree is None:
            self._tree = BVHTree.FromPolygons(
                [v for t in self.tris for v in t],
                [(3 * i, 3 * i + 1, 3 * i + 2) for i in range(len(self.tris))])
        return self._tree


def _bodies(o):
    me, mw = o.data, o.matrix_world
    R._calc_tris(me)
    if not len(me.loop_triangles):
        return []
    n3 = mw.to_3x3()
    pos = [mw @ v.co for v in me.vertices]
    nor = [(n3 @ c.vector).normalized() for c in me.corner_normals]
    par = list(range(len(pos)))

    def find(a):
        while par[a] != a:
            par[a] = par[par[a]]
            a = par[a]
        return a
    weld = 1e-6 * (Vector(o.dimensions)).length
    seen = {}
    for i, p in enumerate(pos):
        k = tuple(round(x / weld) for x in p) if weld > 0 else tuple(p)
        par[find(i)] = find(seen.setdefault(k, i))
    for t in me.loop_triangles:
        a, b, c = t.vertices
        par[find(a)] = find(b)
        par[find(b)] = find(c)
    out = {}
    for t in me.loop_triangles:
        p = [pos[v] for v in t.vertices]
        s = _chord_error(p, [nor[x] for x in t.loops])
        out.setdefault(find(t.vertices[0]), ([], []))
        out[find(t.vertices[0])][0].append(p)
        out[find(t.vertices[0])][1].append(s)
    return [Body(o.name, t, s) for t, s in out.values()]


def _seg_seg(p1, q1, p2, q2):
    d1, d2, r = q1 - p1, q2 - p2, p1 - p2
    a, e, f = d1.dot(d1), d2.dot(d2), d2.dot(r)

    def clamp(x):
        return min(1.0, max(0.0, x))
    if a <= 0.0 and e <= 0.0:
        return r.length
    if a <= 0.0:
        s, t = 0.0, clamp(f / e)
    else:
        c = d1.dot(r)
        if e <= 0.0:
            s, t = clamp(-c / a), 0.0
        else:
            b = d1.dot(d2)
            den = a * e - b * b
            s = clamp((b * f - c * e) / den) if den > 1e-7 * a * e else 0.0
            t = (b * s + f) / e
            if t < 0.0:
                s, t = clamp(-c / a), 0.0
            elif t > 1.0:
                s, t = clamp((b - c) / a), 1.0
    return ((p1 + d1 * s) - (p2 + d2 * t)).length


def _tri_dist(a, b):
    if R.tris_meet([tuple(v) for v in a], [tuple(v) for v in b]):
        return 0.0
    d = min(min((closest_point_on_tri(v, *b) - v).length for v in a),
            min((closest_point_on_tri(v, *a) - v).length for v in b))
    return min(d, min(_seg_seg(a[k], a[(k + 1) % 3], b[m], b[(m + 1) % 3])
                      for k in range(3) for m in range(3)))


def _boxes(a, b, eps):
    return all(a.lo[d] - eps <= b.hi[d] and b.lo[d] - eps <= a.hi[d] for d in range(3))


def _rounding(a, b):
    return 8 * 2.0 ** -23 * max(a.far, b.far)


def _islands_touch(a, b):
    r = _rounding(a, b)
    if len(a.tris) > len(b.tris):
        a, b = b, a
    most = a.most + b.most + r
    for i, t in enumerate(a.tris):
        m, rad = a.mid[i], a.rad[i]
        if any(m[d] + rad + most < b.lo[d] or m[d] - rad - most > b.hi[d] for d in range(3)):
            continue
        for _c, _n, j, _d in b.tree.find_nearest_range(m, rad + most):
            if _tri_dist(t, b.tris[j]) <= a.sag[i] + b.sag[j] + r:
                return True
    return False


def measure(objs):
    """`{pieces, islands, part_touch}` of the realized parts, in world space."""
    bodies = [b for o in objs if getattr(o, "data", None) is not None
              and hasattr(o.data, "vertices") for b in _bodies(o)]
    touch = {}
    par = list(range(len(bodies)))

    def find(a):
        while par[a] != a:
            par[a] = par[par[a]]
            a = par[a]
        return a
    order = sorted(range(len(bodies)), key=lambda i: bodies[i].lo[0])
    most = max((b.most for b in bodies), default=0.0)
    far = max((b.far for b in bodies), default=0.0)
    for at, i in enumerate(order):
        a = bodies[i]
        widest = a.most + most + 8 * 2.0 ** -23 * far
        for j in order[at + 1:]:
            b = bodies[j]
            if b.lo[0] > a.hi[0] + widest:
                break
            if find(i) == find(j) and (a.owner == b.owner or b.owner in touch.get(a.owner, ())):
                continue                        # it changes neither count nor graph
            if _boxes(a, b, a.most + b.most + _rounding(a, b)) and _islands_touch(a, b):
                par[find(i)] = find(j)
                if a.owner != b.owner:
                    touch.setdefault(a.owner, set()).add(b.owner)
                    touch.setdefault(b.owner, set()).add(a.owner)
    return {"pieces": len({find(i) for i in range(len(bodies))}), "islands": len(bodies),
            "part_touch": touch}


GAP_REL = 0.05                          # `review.rs`: the gap of a neighbour (`I-GAP`)
TIE = 1e-4                              # `contact.rs`: two distances that count as equal


def _gap(a, b, most):
    """The distance of the surfaces of two parts (lists of islands), when it is below `most`."""
    best = most
    for x in a:
        for y in b:
            if math.dist((0, 0, 0), [max(0.0, x.lo[d] - y.hi[d], y.lo[d] - x.hi[d])
                                     for d in range(3)]) >= best:
                continue
            x1, y1 = (x, y) if len(x.tris) <= len(y.tris) else (y, x)
            for v in {tuple(v) for t in x1.tris for v in t}:       # a first bound, so the search is short
                hit = y1.tree.find_nearest(Vector(v))
                if hit[0] is not None:
                    best = min(best, hit[3] * (1.0 + 1e-6) + 1e-12)
            for i, t in enumerate(x1.tris):
                for _c, _n, j, _d in y1.tree.find_nearest_range(x1.mid[i], x1.rad[i] + best):
                    best = min(best, _tri_dist(t, y1.tris[j]))
    return best if best < most else None


def near(objs, name, bodies, beside):
    """`(part, distance)` of the nearest other part (`contact.rs::first_near`), or None. With `beside`,
    only a part counts whose gap is at most `GAP_REL` of the longest side of the smaller of the two."""
    def of(n):
        if n not in bodies:
            bodies[n] = _bodies(next(o for o in objs if o.name == n))
        return bodies[n]

    def box(n):
        return ([min(b.lo[d] for b in of(n)) for d in range(3)], [max(b.hi[d] for b in of(n)) for d in range(3)])

    def side(b):
        return max(h - l for l, h in zip(*b))
    if not of(name):
        return None
    lo, hi = box(name)
    ask = []
    for k, o in enumerate(objs):
        if o.name == name or not of(o.name):
            continue
        l, h = box(o.name)
        most = GAP_REL * min(side((lo, hi)), side((l, h))) if beside else math.inf
        least = math.dist((0, 0, 0), [max(0.0, lo[d] - h[d], l[d] - hi[d]) for d in range(3)])
        if least <= most:
            ask.append((least, k, o.name, most))
    found, best = [], math.inf
    for least, k, n, most in sorted(ask):
        limit = best * (1.0 + TIE)
        if least > limit:
            break
        d = _gap(of(name), of(n), min(limit, most) * (1.0 + 1e-6))
        if d is not None:
            best = min(best, d)
            found.append((k, n, d))
    return next(((n, d) for k, n, d in sorted(found) if d <= best * (1.0 + TIE)), None)


ROUND, ALONG = 8, 64                    # `contact.rs`: directions, and points on the axis


def held(joints, owner, objs, ask):
    """The parts of `ask` that a joint holds with play (`contact.rs::held`)."""
    turning = [j for j in joints if j["kind"] in ("hinge", "spin", "slide")]
    if not ask or not turning:
        return set()
    up = {j["name"]: j.get("parent") for j in joints}

    def load(n):
        out, j = [], owner.get(n)
        while j in up and j not in out:
            out.append(j)
            j = up[j]
        return out
    carried = {o.name: load(o.name) for o in objs}
    dofs = {j["name"]: float(j.get("dof_value", 0.0)) for j in joints}
    worlds = _rigmath.joint_worlds(joints, dofs)
    soups = {o.name: R.tri_soup(o) for o in objs
             if getattr(o, "data", None) is not None and hasattr(o.data, "vertices")}
    trees = {n: s[2] for n, s in soups.items() if s[2] is not None}

    def first(n, c, d, start):
        """The first hit of the ray on the part at or after the distance `start`."""
        at = max(0.0, start - 1e-6 * max(1e-6, start))
        hit = trees[n].ray_cast(c + d * at, d)
        return at + hit[3] if hit[0] is not None else math.inf

    def rounds(pin, hub, c, dirs):
        if not R.bvh_parity_inside(trees[pin], c):
            return False
        for d in dirs:
            edge = first(pin, c, d, 0.0)
            to = first(hub, c, d, edge)
            if not math.isfinite(to) or any(
                    first(n, c, d, edge) < to for n in trees if n not in (pin, hub)):
                return False
        return True
    out = set()
    for p in ask:
        if p not in trees:
            continue
        for j in turning:
            if j["name"] not in carried[p] or p in out:
                continue
            w = Matrix(worlds[j["name"]].rows())
            o = w @ Vector((0, 0, 0))
            a = w @ Vector(tuple(map(float, j["axis"]))) - o
            if a.length < 1e-12:
                continue
            a.normalize()
            at = sorted((Vector(v) - o).dot(a) for v in soups[p][0])
            least = 1e-6 * (at[-1] - at[0])
            mids = [0.5 * (x + y) for x, y in zip(at, at[1:]) if y - x > least]
            if len(mids) > ALONG:
                mids = [mids[k * len(mids) // ALONG] for k in range(ALONG)]
            k = min(range(3), key=lambda d: abs(a[d]))
            u = a.cross(Vector([1.0 if d == k else 0.0 for d in range(3)])).normalized()
            v = a.cross(u)
            dirs = [u * math.cos(math.tau * i / ROUND) + v * math.sin(math.tau * i / ROUND)
                    for i in range(ROUND)]
            others = [n for n in trees if j["name"] not in carried[n]]
            if any(rounds(q, p, o + a * t, dirs) or rounds(p, q, o + a * t, dirs)
                   for t in mids for q in others):
                out.add(p)
    return out
