"""A cut that moves the outline of each face of the SHAPE: a curved wall is one sheet (AF-310,
AF-312). The twin of `rust/aitna-core/src/bevel/sheet.rs` and of the parts of `bevel.rs` that
build the cut from the new outlines. The two files say why each rule is as it is.

Blender's bevel moves the outline of each facet, so a cut beside a corner of a curved wall folds
the wall or comes out narrow. `realize.py` calls [`cut`] in that case only.

A mesh is `(co, idx)`: the points, and the points of each polygon."""
import math

from . import shade as _s
from .shade import add, cross, dot, length, muls, sub, unit

ANGLE_LIMIT = math.radians(40)
STRAIGHT = 1e-3
# The cosine of the turn at a tip where the new corner is 10 widths away from the old one. The outline
# goes round a sharper tip with a spike, and the spike goes far over the walls.
TIP = -0.98
UNEVEN = 1.5                                     # the ratio of the tangents of an arc that is no circle
DOUBLE = -0.9995                                 # the cosine of 178.2 deg: two faces that lie double
AXIS_COS = 1.0 - 1.0e-12


class NoFit(Exception):
    """The new outline does not fit: the caller keeps the old cut."""


class Narrow(Exception):
    """`(w, a, b)`: the largest width, and the ends of the edge that vanishes there."""


class Through(Exception):
    """The new outline goes through the old one at this point: the wall has no room."""


def _cross2(a, b):
    return a[0] * b[1] - a[1] * b[0]


def _dot2(a, b):
    return a[0] * b[0] + a[1] * b[1]


def _sub2(a, b):
    return a[0] - b[0], a[1] - b[1]


def _along(a, d, t):
    return a[0] + d[0] * t, a[1] + d[1] * t


class Turn:
    """A rigid motion of the plane: it carries the frame of one facet into the frame of another."""

    def __init__(self, c=1.0, s=0.0, at=(0.0, 0.0)):
        self.c, self.s, self.at = c, s, at

    def way(self, p):
        return self.c * p[0] - self.s * p[1], self.s * p[0] + self.c * p[1]

    def point(self, p):
        d = self.way(p)
        return d[0] + self.at[0], d[1] + self.at[1]

    def then(self, o):
        return Turn(self.c * o.c - self.s * o.s, self.s * o.c + self.c * o.s, self.point(o.at))

    def back(self):
        r = Turn(self.c, -self.s)
        x, y = r.way(self.at)
        return Turn(self.c, -self.s, (-x, -y))


def _newell(ps):
    n = (0.0, 0.0, 0.0)
    for p, q in zip(ps[1:], ps[2:]):
        n = add(n, cross(sub(p, ps[0]), sub(q, ps[0])))
    return n


def _axes(n):
    """Two axes of the plane of the normal `n` (`bevel.rs::plane_basis`), right-handed with it."""
    k = min(range(3), key=lambda i: abs(n[i]))
    u = unit(cross(n, tuple(float(i == k) for i in range(3))))
    return u, cross(n, u)


def _root(of, i):
    while of[i] != i:
        of[i] = of[of[i]]
        i = of[i]
    return i


class Facet:
    """A flat region of the mesh, in its own frame."""

    def __init__(self, n, co, polys, idx):
        self.n, self.polys = n, polys
        (self.u, self.v), p = _axes(n), co[idx[polys[0]][0]]
        self.d = dot(n, p)
        self.axis = next(((i, p[i]) for i in range(3) if abs(n[i]) >= AXIS_COS), None)
        self.next, self.inner = {}, []

    def flat(self, p):
        return dot(p, self.u), dot(p, self.v)

    def solid(self, p):
        q = add(add(muls(self.u, p[0]), muls(self.v, p[1])), muls(self.n, self.d))
        if self.axis is not None:
            q = tuple(self.axis[1] if i == self.axis[0] else x for i, x in enumerate(q))
        return q


def _key(a, b):
    return (a, b) if a < b else (b, a)


def flip_needles(co, idx):
    """`idx` without its needles (`bevel.rs::flip_needles`). A needle is a triangle whose third
    point lies on its longest edge, to the rounding of the kernel. Its normal is noise, so each of
    its edges can look sharp. The neighbour over the longest edge takes the point. An index that is
    empty now was a needle."""
    size = math.sqrt(sum((max(c) - min(c)) ** 2 for c in zip(*co)))
    idx = [tuple(p) for p in idx]

    def needle(p):
        if len(p) != 3:
            return None
        k = max(range(3), key=lambda k: length(sub(co[p[k - 1]], co[p[k - 2]])))
        a, b, c = p[k - 2], p[k - 1], p[k]
        d, way = sub(co[b], co[a]), sub(co[c], co[a])
        long = length(d)
        if long == 0.0 or length(cross(d, way)) > 1e-6 * size * long or not 0.0 < dot(way, d) < long * long:
            return None
        return a, b, c
    for _ in range(64):
        side = {e: i for i, p in enumerate(idx) for e in zip(p, p[1:] + p[:1])}
        busy, more = set(), False
        for i, p in enumerate(idx):
            got = None if i in busy else needle(p)
            j = side.get((got[1], got[0])) if got else None
            if j is None or j in busy or needle(idx[j]) or got[2] in idx[j]:
                continue
            a, b, c = got
            k = idx[j].index(b)                  # `b → a` of the neighbour becomes `b → c → a`
            idx[j], idx[i] = idx[j][:k + 1] + (c,) + idx[j][k + 1:], ()
            busy |= {i, j}
            more = True
        if not more:
            return idx
    return idx


def sharp(co, idx):
    """The edges that a cut with no selector takes by their angle, as pairs of points."""
    n = [unit(_newell([co[v] for v in p])) if p else None for p in idx]
    side = {e: n[i] for i, p in enumerate(idx) for e in zip(p, p[1:] + p[:1])}
    return {(a, b) for (a, b), f in side.items() if a < b and (b, a) in side
            and math.acos(max(-1.0, min(1.0, dot(f, side[b, a])))) > ANGLE_LIMIT}


def _seams(co, idx, patches):
    """`(edges, chain of each)`: the edges that are no line inside one wall, as pairs of points. A
    chain goes between the same two walls. A wall is a flat face, or the facets that one smooth
    surface goes over."""
    exact = _s.Reader(patches, _s.scale_of(co))
    face = [(unit(_newell([co[v] for v in p])), [co[v] for v in p]) if p else None for p in idx]
    side = {e: i for i, p in enumerate(idx) for e in zip(p, p[1:] + p[:1])}
    wall, seams = list(range(len(idx))), []
    for (a, b), i in sorted(side.items()):
        j = side.get((b, a))
        if a > b or j is None:
            continue
        turn = math.acos(max(-1.0, min(1.0, dot(face[i][0], face[j][0]))))
        if turn <= ANGLE_LIMIT and exact.one_wall([co[a], co[b]], face[i], face[j]):
            x, y = _root(wall, i), _root(wall, j)
            wall[max(x, y)] = min(x, y)
        else:
            seams.append((a, b))
    chain, at = list(range(len(seams))), {}
    for k, (a, b) in enumerate(seams):
        pair = frozenset((_root(wall, side[a, b]), _root(wall, side[b, a])))
        for v in (a, b):
            x, y = _root(chain, k), _root(chain, at.setdefault((v, pair), k))
            chain[max(x, y)] = min(x, y)
    return seams, [_root(chain, k) for k in range(len(seams))]


def whole_seams(co, idx, cut, patches):
    """`cut` with the rest of each seam that has an edge in it (AF-482, `bevel/seam.rs`).

    The seam of two curved bodies can go through 40° on its way, and a cut would then end in the
    middle of a wall."""
    ends = {}
    for v in (v for e in cut for v in e):
        ends[v] = ends.get(v, 0) + 1
    if not patches or 1 not in ends.values():
        return cut
    seams, chain = _seams(co, idx, patches)
    taken = {c for c, e in zip(chain, seams) if e in cut}
    return cut | {e for c, e in zip(chain, seams) if c in taken}


def creases(co, idx, cut, patches):
    """The seams that a fill runs into (AF-482, `bevel/seam.rs`): each is a flat inside edge between
    two walls that the cut does not take. At its ends the cut has an inside and an outside edge, or
    two outside edges at a flat base, and at one end at least the first."""
    if not patches:
        return set()
    n = [unit(_newell([co[v] for v in p])) if p else None for p in idx]
    side = {e: n[i] for i, p in enumerate(idx) for e in zip(p, p[1:] + p[:1])}

    def turn(a, b):
        f, g = side[a, b], side[b, a]
        return math.copysign(math.acos(max(-1.0, min(1.0, dot(f, g)))),
                             dot(cross(f, g), sub(co[b], co[a])))
    seams, chain = _seams(co, idx, patches)
    at, rows = {}, {}
    for e, c in zip(seams, chain):
        rows.setdefault(c, []).append(e)
        for v in e:
            at.setdefault(v, []).append(e)
    out = set()
    for row in rows.values():
        if any(e in cut or turn(*e) > -1e-3 for e in row):
            continue
        ends, kinds = {}, []
        for v in (v for e in row for v in e):
            ends[v] = ends.get(v, 0) + 1
        for v in (v for v, k in ends.items() if k == 1):
            rest = [e for e in at[v] if e not in row]
            kinds.append(sorted(turn(*e) > 0.0 for e in rest)
                         if len(rest) == 2 and all(e in cut for e in rest) else None)
        if len(kinds) == 2 and None not in kinds and [False, True] in kinds \
                and [False, False] not in kinds:
            out |= set(row)
    return out


def mixed(co, idx, chosen):
    """Has the cut a point where inside and outside edges meet, three in all, and the faces beside two of
    them stand at a right angle? `find_corners` decides if the ball has a form there."""
    n = [unit(_newell([co[v] for v in p])) for p in idx]
    side, at = {e: n[i] for i, p in enumerate(idx) for e in zip(p, p[1:] + p[:1])}, {}
    for a, b in chosen:
        if (a, b) not in side or (b, a) not in side:
            return False
        f, g = side[a, b], side[b, a]
        out = dot(cross(f, g), sub(co[b], co[a])) > 0.0
        for v in (a, b):
            at.setdefault(v, []).append((out, abs(dot(f, g)) < 1e-4))
    return any(len(es) == 3 and len({out for out, _ in es}) == 2 and sum(r for _, r in es) > 1
               for es in at.values())


class Sheets:
    """The faces of the shape: which facets are one sheet (`sheet.rs::join`).

    `chosen` holds the edges to cut. With `facets`, each facet of a curve is a face of its own."""

    def __init__(self, co, idx, chosen, facets=False):
        self.by_facet, self.curved = facets, set()
        self.co = co
        self.size = max(max(c) - min(c) for c in zip(*co))
        near = 1e-6 * self.size
        newell = [_newell([co[v] for v in p]) if p else (0.0, 0.0, 0.0) for p in idx]
        area, normal = [length(n) for n in newell], [unit(n) for n in newell]
        side = {}
        for i, p in enumerate(idx):
            for a, b in zip(p, p[1:] + p[:1]):
                if (a, b) in side:
                    raise NoFit
                side[a, b] = i
        # the flat regions: two faces are one when the smaller lies in the plane of the larger
        of = list(range(len(idx)))
        for (a, b), i in side.items():
            j = side.get((b, a))
            if j is None:
                raise NoFit
            if a > b or (a, b) in chosen:
                continue
            f, g = (i, j) if area[i] >= area[j] else (j, i)
            if dot(normal[f], normal[g]) > 0.0 and all(
                    abs(dot(sub(co[v], co[idx[f][0]]), normal[f])) <= near for v in idx[g]):
                x, y = _root(of, i), _root(of, j)
                of[max(x, y)] = min(x, y)
        of = [_root(of, i) for i in range(len(idx))]
        polys = {}
        for i, r in enumerate(of):
            if idx[i]:
                polys.setdefault(r, []).append(i)
        self.facets = {}
        for r, ps in polys.items():
            n = (0.0, 0.0, 0.0)
            for i in ps:
                n = add(n, newell[i])
            if length(n) == 0.0:
                raise NoFit
            self.facets[r] = Facet(unit(n), co, ps, idx)
        self.side = {e: of[i] for e, i in side.items() if of[i] != of[side[e[1], e[0]]]}
        after = {(a, b): (b, c) for p in idx
                 for a, b, c in zip(p, p[1:] + p[:1], p[2:] + p[:2])}
        self.cuts, smooth = set(), set()
        for (a, b), f in self.side.items():
            g = self.side[b, a]
            turn = math.acos(max(-1.0, min(1.0, dot(self.facets[f].n, self.facets[g].n))))
            if _key(a, b) in chosen:
                self.cuts.add(_key(a, b))
            elif turn <= ANGLE_LIMIT:
                self.curved.add(f)
                if not facets:
                    smooth.add(_key(a, b))
            step = after[a, b]
            while step not in self.side:         # over the edges inside the flat region
                step = after[step[1], step[0]]
            self.facets[f].next[a, b] = step
        sheet = {f: f for f in self.facets}
        for a, b in smooth:
            x, y = _root(sheet, self.side[a, b]), _root(sheet, self.side[b, a])
            sheet[max(x, y)] = min(x, y)
        self.of = {f: _root(sheet, f) for f in sheet}
        for (a, b), f in sorted(self.side.items()):
            if _key(a, b) in smooth:
                self.facets[f].inner.append((a, b))
        self.smooth, self.loops, seen, rim = smooth, {}, set(), {}
        starts = sorted(e for e in self.side if _key(*e) not in smooth)
        for first in starts:
            if first in seen:
                continue
            s, loop, e = self.of[self.side[first]], [], first
            while True:
                if e in seen:
                    raise NoFit
                seen.add(e)
                loop.append(e[0])
                e = self.round(e)[-1][1]
                if e == first:
                    break
            self.loops.setdefault(s, []).append(loop)
        for e in starts:
            for v in e:
                rim.setdefault(v, set()).add(_key(*e) in self.cuts)
        self.ends = {v for v, c in rim.items() if len(c) == 2}  # a cut ends at edges that stay sharp
        self.uncut = any(False in c for c in rim.values())
        self.tips = sorted({v for e in self.side for v in e if v not in rim})
        self.pivots, self.feet, self.towers, self.soft = {}, {}, {}, set()

    def round(self, e):
        """The facets round the end of the outline edge `e`, each with the edge that leaves the
        point in it."""
        f, out = self.side[e], []
        while True:
            leave = self.facets[f].next[e]
            out.append((f, leave))
            e = leave[1], leave[0]
            g = self.side[e]
            if _key(*e) not in self.smooth:      # one sheet can lie on both sides of a cut
                return out
            f = g
            if len(out) > 4096:
                raise NoFit

    def over(self, f, g, e):
        """The motion from the frame of `g` into the frame of `f`, over their edge `e`."""
        f, g, a, b = self.facets[f], self.facets[g], self.co[e[0]], self.co[e[1]]
        p, q = f.flat(a), g.flat(a)
        x, y = _sub2(f.flat(b), p), _sub2(g.flat(b), q)
        c, s = _dot2(y, x), _cross2(y, x)
        h = math.hypot(c, s)
        t = Turn(c / h, s / h)
        w = t.way(q)
        return Turn(t.c, t.s, _sub2(p, w))

    def leave(self, f, frame, start, d, done, came, eps):
        """Where the way from `start` along `d` leaves the facet `f`, past `done`."""
        best = None
        for e in sorted(self.facets[f].next):
            if came == _key(*e):
                continue
            a, b = (frame.point(self.facets[f].flat(self.co[v])) for v in e)
            v = _sub2(b, a)
            sin, l = _cross2(d, v), math.hypot(*v)
            if sin <= 1e-9 * l:
                continue
            t, u = _cross2(_sub2(a, start), v) / sin, _cross2(_sub2(a, start), d) / sin
            if t > done + eps and -eps / l < u < 1.0 + eps / l and (best is None or t < best[0]):
                best = t, e
        return best

    def reach(self, before, at, to, eps):
        """The facet, its frame and the line that hold `to`, on a straight way from the old point
        at the end of `before`. The frame is that of the edge AFTER that point."""
        fan, way = self.round(before), _sub2(to, at)
        long = math.hypot(*way)
        d, frame, best = (way[0] / long, way[1] / long), Turn(), None
        for k in range(len(fan) - 1, -1, -1):
            f, out = fan[k]
            g, v = self.facets[f], self.co[before[1]]

            def ray(q):
                x = frame.way(_sub2(g.flat(self.co[q]), g.flat(v)))
                h = math.hypot(*x)
                return x[0] / h, x[1] / h
            x, y = ray(out[1]), ray(before[0] if k == 0 else fan[k - 1][1][1])
            p, q = _cross2(x, d), _cross2(d, y)
            convex = _cross2(x, y) >= 0.0 and _dot2(x, y) > -1.0 + 1e-12
            inside = min(p, q) if convex else max(p, q)
            if best is None or inside > best[0] + 1e-9:
                best = inside, f, frame
            if k > 0:
                h, e = fan[k - 1]
                frame = frame.then(self.over(f, h, e))
        # the end of a pivot lies on the rim, to the rounding of a crease beside a sliver
        if best[0] < -1e-6 and not (self.soft and -best[0] * long < 1e-4 * self.size):
            raise NoFit
        _, f, frame = best
        done, came = 0.0, None
        while (hit := self.leave(f, frame, at, d, done, came, eps)) and hit[0] < long - eps:
            done, e = hit
            f, frame = self.pass_over(f, frame, e)
            came = _key(*e)
        g = self.facets[f]
        p, on = frame.back().point(to), None
        for e in g.inner:
            a, b = (g.flat(self.co[v]) for v in e)
            v = _sub2(b, a)
            l = math.hypot(*v)
            if abs(_cross2(v, _sub2(p, a)) / l) < eps and -eps < _dot2(_sub2(p, a), v) / l < l + eps:
                on = e
        return f, frame, on

    def pass_over(self, f, frame, e):
        g = self.side[e[1], e[0]]
        if _key(*e) not in self.smooth:
            raise NoFit
        return g, frame.then(self.over(f, g, e))


    def nearest(self, e, x):
        """The point of the line `e` that is nearest to `x`, and how far it is."""
        a, d = self.co[e[0]], sub(self.co[e[1]], self.co[e[0]])
        p = add(a, muls(d, max(0.0, min(1.0, dot(sub(x, a), d) / dot(d, d)))))
        return p, length(sub(x, p))

    def between(self, f, g, x, far):
        """The lines from the facet `f` to the facet `g` of the same sheet, each at most `far` from
        the point `x`: the way with the fewest lines."""
        came, now = {f: None}, [f]
        while g not in came:
            after = []
            for h in now:
                for e in sorted(self.facets[h].inner):
                    k = self.side[e[1], e[0]]
                    if k not in came and self.nearest(e, x)[1] <= far:
                        came[k] = e
                        after.append(k)
            if not after:
                raise NoFit
            now = after
        out, h = [], g
        while came[h] is not None:
            out.append(came[h])
            h = self.side[came[h]]
        return out[::-1]

    def tips_left(self, stay, lines, gone):
        """The points inside a sheet that the cut does not take away. A line between two points
        goes over the new outline an odd number of times when it goes from what is left to what is
        away. Each point of an outline is away, but for those of `stay`, which names the sheet too:
        one point can lie on the outlines of two. A line of `gone` is away from its point of `stay`
        on."""
        near = {}
        for g, f in self.facets.items():
            for a, b in f.inner:
                e = _key(a, b)
                odd = (len(lines.get(e, ())) % 2 == 1) != (e in gone)
                near.setdefault((a, self.of[g]), []).append((b, odd))
        tips = set(self.tips)
        left = {v: v in stay for v in near if v[0] not in tips}
        now = sorted(left)
        while now:
            v = now.pop()
            for q, odd in near.get(v, ()):
                q = q, v[1]
                if q not in left:
                    left[q] = left[v] ^ odd
                    now.append(q)
                elif left[q] != left[v] ^ odd:
                    raise NoFit
        away = {v for (v, _), l in left.items() if not l}
        return [v for v in self.tips if v not in away]


def _steps(s, corner, q):
    """The steps of an outline from its `corner` outward over the edge to `q`: both ends, and the facet
    beyond."""
    v, out, first = corner[1], [], None
    loop = next(p for ps in s.loops.values() for p in ps for k in range(len(p))
                if (p[k - 1], p[k], p[(k + 1) % len(p)]) == corner)
    k, step = loop.index(v), 1 if corner[2] == q else -1
    while len(out) < len(loop):
        a, b = loop[k % len(loop)], loop[(k + step) % len(loop)]
        f = s.side[(b, a) if step > 0 else (a, b)]
        n = s.facets[f].n
        if first is not None and dot(n, first) < math.cos(ANGLE_LIMIT):
            break
        out.append((s.co[a], s.co[b], f))
        first, k = n, k + step
        if any(b in e for e in s.soft):          # the next crease
            break
    return out


class Bed:
    """Where a ball lies in the crease between two walls, in the plane of the flat face at its end.
    `one` and `two` are the edges of the crease from the corner `v` on, each with its wall on the left,
    and `n` is the normal of the face.

    After `get`: `centre`, and for each wall the step that the ball touches, the point there, and the
    way to it along the wall."""

    def __init__(self, s, v, one, two, n):
        self.s, self.v, self.n = s, v, n
        self.walls = [self._section(e) for e in (one, two)]

    def _section(self, e):
        """The way along the wall beside the edge `e`, away from the crease, in the plane of the face:
        the ends of each step, and its facet."""
        s, f, at, out, came = self.s, self.s.side[e], self.s.co[self.v], [], None
        into = cross(s.facets[f].n, sub(s.co[e[1]], s.co[e[0]]))
        while len(out) < 64:
            g = s.facets[f]
            d = unit(cross(self.n, g.n))
            into = d if dot(d, into) > 0.0 else muls(d, -1.0)
            got = s.leave(f, Turn(), g.flat(at), (dot(into, g.u), dot(into, g.v)), 0.0, came, 1e-7 * s.size)
            if got is None:                      # a sliver can end in the corner: the next facet is on
                on = [q for q in g.inner if self.v in q and _key(*q) != came]
                if out or not on:
                    break
                came, f = _key(*on[0]), s.side[on[0][1], on[0][0]]
                continue
            to = add(at, muls(into, got[0]))
            out.append((at, to, f))
            if _key(*got[1]) not in s.smooth:
                break
            at, came, f = to, _key(*got[1]), s.side[got[1][1], got[1][0]]
        return out

    def get(self, w):
        s, best = self.s, None
        for i, (a, b, f) in enumerate(self.walls[0]):
            f = s.facets[f].n
            for j, (p, q, g) in enumerate(self.walls[1]):
                g = s.facets[g].n
                k = cross(f, g)
                if length(k) < 1e-6:
                    continue
                # both planes, a ball further out, and the plane of the face
                c = _solve([f, g, self.n], [dot(f, a) + w, dot(g, p) + w, dot(self.n, s.co[self.v])], 1e-12)
                if c is None:
                    continue
                out, points = 0.0, []
                for (x, y), m in (((a, b), f), ((p, q), g)):
                    foot, d = sub(c, muls(m, w)), sub(y, x)
                    t = dot(sub(foot, x), d) / dot(d, d)
                    out = max(out, max(-t, t - 1.0) * length(d))
                    points.append(add(x, muls(d, max(0.0, min(1.0, t)))))
                # the walls can have a second crease, so the one at `v` is the nearest
                far = length(sub(c, s.co[self.v])) + 1e3 * max(0.0, out - 1e-6 * s.size)
                if best is None or far < best[4] - 1e-12:
                    best = out, c, (i, j), points, far
        if best is None or best[0] > 0.1 * w:
            return None
        _, self.centre, self.steps, self.points, _ = best
        self.ways = [sum(length(sub(y, x)) for x, y, _ in wall[:k]) + length(sub(p, wall[k][0]))
                     for wall, k, p in zip(self.walls, self.steps, self.points)]
        return self


def _bed(s, v, q, corners, n):
    return Bed(s, v, *((q, v) if a == q else (v, q) for a, _, _ in corners), n)


class Pivot:
    """A corner where the ball that fills an inside edge comes to the end of its floor and pivots over
    the rim: a sharp inside edge, an outside edge and a flat inside edge, the crease, meet there.

    The ball `c` fills: it rolls along the wall and the floor, and then along the wall and the rim,
    until it touches the side. For each place of it, the ball `m` of the rim lies inside the solid:
    it touches the side, and `c` from outside. So the surface is one arc round `c` from the wall to
    the point between both, and one arc round `m` from there to the side."""

    def __init__(self, s, v, wall, floor, side):
        self.s, self.v = s, v
        self.wall, self.floor, self.side = wall, floor, side
        self.up = next(q for q in wall if q in floor and q != v)      # the ends of the three edges
        self.rim = next(q for q in side if q in floor and q != v)
        self.crease = next(q for q in side if q in wall and q != v)
        self.n = s.facets[s.side[floor[0], v]].n
        self.lines = _steps(s, floor, self.up)
        self.edges = _steps(s, floor, self.rim)
        self.bed = _bed(s, v, self.crease, (wall, side), self.n)

    def _over_floor(self, w, facet, sign):
        """The line in the plane of the floor below the ball of radius `w` that touches the floor and
        the facet: a point and a way. `sign` is 1 for a ball outside the solid, and -1 for one
        inside."""
        g, n = self.s.facets[facet], self.n
        d = unit(cross(n, g.n))
        across = cross(d, n)                     # in the plane, and out of the solid over the rim
        p = self.s.co[self.v]
        x = (g.d + sign * w - dot(g.n, add(p, muls(n, sign * w)))) / dot(g.n, across)
        return add(p, muls(across, x)), d

    def _polyline(self, w, steps, sign):
        """The points of the moved lines of `steps`, from the corner outward: `(from, to)` for each,
        and the first from far beyond the corner."""
        ways = [self._over_floor(w, f, sign) for _, _, f in steps]
        pts = [None]
        for (p, d), (q, e) in zip(ways, ways[1:]):
            k = cross(d, e)
            if length(k) < 1e-6:
                pts.append(None)
                continue
            pts.append(add(p, muls(d, dot(cross(sub(q, p), e), k) / dot(k, k))))
        out = []
        for k, ((p, d), (a, b, _)) in enumerate(zip(ways, steps)):
            way = unit(sub(b, a))
            d = d if dot(d, way) > 0.0 else muls(d, -1.0)
            foot = lambda q: add(p, muls(d, dot(sub(q, p), d)))  # noqa: E731
            x = pts[k] or (foot(a) if k else sub(foot(a), muls(d, 1e3 * w)))
            y = pts[k + 1] if k + 1 < len(pts) and pts[k + 1] else foot(b)
            out.append((x, y))
        return out

    def _meet(self, one, two):
        """Where the way `one` first meets `two`: `(step of one, step of two, point)`."""
        for i, (a, b) in enumerate(one):
            best = None
            for j, (p, q) in enumerate(two):
                d, e = sub(b, a), sub(q, p)
                k = cross(d, e)
                kk = dot(k, k)
                if kk < 1e-18 * dot(d, d) * dot(e, e):
                    continue
                x, y = dot(cross(sub(p, a), e), k) / kk, dot(cross(sub(p, a), d), k) / kk
                if -1e-9 <= x <= 1.0 + 1e-9 and -1e-9 <= y <= 1.0 + 1e-9 and (best is None or x < best[0]):
                    best = x, i, j, add(a, muls(d, x))
            if best:
                return best[1:]
        raise NoFit

    def widths(self, w):
        """The widths of the crease on the wall and on the side."""
        return _widths(self.s, self.v, self.crease, (self.wall, self.side), self.bed.get(w).ways)

    def places(self, w, segs):
        """For each place of the ball `((point, normal, facet) on the wall, the same on the side, c, m,
        the point between both)`, from the floor to the crease."""
        s, n = self.s, self.n
        line = self._polyline(w, self.lines, 1.0)
        i1, r1, on_rim = self._meet(line, [(a, b) for a, b, _ in self.edges])
        i0, r0, first = self._meet(line, self._polyline(w, self.edges, -1.0))
        if i0 < i1:
            raise NoFit
        # the end: the ball touches the wall and the side beside the crease
        bed = self.bed.get(w)
        if bed is None:
            raise NoFit
        foot, g = bed.points[1], bed.walls[1][bed.steps[1]][2]
        last = next((k for k, e in enumerate(self.edges) if e[2] == g), len(self.edges))
        if last > r1:
            raise NoFit
        a, b, _ = self.edges[last]
        end = dot(sub(foot, a), sub(b, a)) / dot(sub(b, a), sub(b, a))
        # the way: points of the floor, and then points of the rim
        legs = [first] + [line[k][0] for k in range(i0, i1, -1)] + [on_rim]
        legs = [("floor", None, p, q) for p, q in zip(legs, legs[1:])]
        short = 1e-4 * w
        t = on_rim
        for k in range(r1, last - 1, -1):
            a = self.edges[k][0] if k > last else foot
            if length(sub(a, t)) > short:
                legs.append(("rim", k, t, a))
                t = a
        # beside the crease the ball touches the walls past the corner too
        walls, rims = (sorted({f for _, _, f in e + b}) for e, b in
                       zip((self.lines, self.edges), self.bed.walls))

        # The normal of the side along the rim. In the middle of a step it is that of the facet, and
        # at a point between two steps the mean of both. At the end it is that of the ball.
        long = [length(sub(b, a)) for a, b, _ in self.edges]
        past = [sum(long[:k]) for k in range(len(long))]
        knots = [(past[last] + end * long[last], unit(sub(bed.centre, foot)))]
        for k in range(last, min(r1 + 2, len(long))):
            m = s.facets[self.edges[k][2]].n
            knots.append((past[k] + 0.5 * long[k], m))
            if k + 1 < len(long):
                knots.append((past[k] + long[k], unit(add(m, s.facets[self.edges[k + 1][2]].n))))
        knots = knots[:1] + [q for q in knots[1:] if q[0] > knots[0][0] + 0.2 * w]

        def beside(k, p):
            x = past[k] + length(sub(p, self.edges[k][0]))
            for (x0, m0), (x1, m1) in zip(knots, knots[1:]):
                if x <= x1:
                    t = max(0.0, (x - x0) / (x1 - x0))
                    return unit(add(muls(m0, 1.0 - t), muls(m1, t)))
            return knots[-1][1]

        def touch(facets, c, sign):
            """The facet that the ball `c` touches, its point there, and how far that lies out."""
            best = None
            for f in facets:
                g = s.facets[f]
                if abs(dot(g.n, c) - g.d - sign * w) > 1e-6 * s.size:
                    continue
                p = sub(c, muls(g.n, sign * w))
                off = self._outside(f, p)
                if best is None or off < best[0] - 1e-12:
                    best = off, p, f
            return best

        near = 1e-6 * s.size

        def to_line(x, f):
            """The point of the lines of the facet `f` that is nearest to `x`: a ball in the wedge past
            the end of a facet touches the wall there."""
            g = s.facets[f]
            e = min(g.inner, key=lambda e: s.nearest(e, x)[1])
            return 0.0, s.nearest(e, x)[0], f, unit(add(g.n, s.facets[s.side[e[1], e[0]]].n))

        def place(leg, t):
            kind, k, p, q = legs[leg]
            p, best = add(muls(p, 1.0 - t), muls(q, t)), None
            if kind == "floor":
                c = add(p, muls(n, w))
                wall, foot, bent, share = touch(walls, c, 1.0), muls(n, -1.0), None, 0.0
            else:
                m = beside(k, p)
                turn = math.acos(max(-1.0, min(1.0, dot(n, m))))
                for f in walls:                  # the ball over the rim that touches the wall
                    g = s.facets[f]
                    a, b = dot(g.n, n), dot(g.n, m)
                    x = _angles(a * math.sin(turn), b - a * math.cos(turn),
                                (g.d + w - dot(g.n, p)) / w * math.sin(turn))
                    for u in x:
                        if -1e-6 <= u <= turn + 1e-6:
                            c = add(p, muls(add(muls(n, math.sin(turn - u)), muls(m, math.sin(u))),
                                            w / math.sin(turn)))
                            got = touch([f], c, 1.0)
                            if got and (best is None or got[0] < best[0][0] - 1e-12):
                                best = got, c, u
                if best is None:
                    raise NoFit
                (wall, c, u), foot = best, unit(sub(p, best[1]))
                # The ball inside is in the plane of the circle where the surface of the way of `c`
                # touches `c`. Up to the crease it goes over into the cross section of the rim: there
                # the way of `c` turns so fast that no ball touches it in the first plane.
                bent, share = sub(muls(n, math.cos(turn - u)), muls(m, math.cos(u))), min(1.0, 1.4 * u / turn)
            if wall is None:
                raise NoFit
            # the ball inside, in the plane of the two points that `c` touches
            to = muls(self._soft_normal(wall[2], wall[1]), -1.0)
            up = sub(to, muls(foot, dot(to, foot)))
            if length(up) < 1e-9:
                raise NoFit
            up, most, best = unit(up), math.acos(max(-1.0, min(1.0, dot(to, foot)))), None
            if share > 0.0:
                up = unit(add(muls(up, 1.0 - share), muls(unit(bent), share)))
            for f in rims:
                g = s.facets[f]
                for u in _angles(dot(g.n, foot), dot(g.n, up), (g.d - w - dot(g.n, c)) / (2.0 * w)):
                    if -1e-6 <= u <= most + 1e-6:
                        way = add(muls(foot, math.cos(u)), muls(up, math.sin(u)))
                        m = add(c, muls(way, 2.0 * w))
                        got = touch([f], m, -1.0)
                        # the first one from the foot on, on its own facet
                        if got and (best is None or (max(got[0], near), u) < best[3]):
                            best = got, m, add(c, muls(way, w)), (max(got[0], near), u)
            if best is None:
                raise NoFit
            return wall, best[0], c, best[1], best[2]
        step, at, out = w * 0.5 * math.pi / max(segs, 6), [], []
        for k, (_, _, p, q) in enumerate(legs):
            m = max(1, math.ceil(length(sub(q, p)) / step - 1e-9))
            ts = [x / m for x in range(0 if k == 0 else 1, m + 1)]
            if k + 1 == len(legs):               # the ball turns fastest at the end
                m = max(m, 4)
                ts = [1.0 - (1.0 - x / m) ** 2 for x in range(0 if k == 0 else 1, m + 1)]
            at += [(k, t) for t in ts]
        got = [(k, t, place(k, t)) for k, t in at[:-1]] + [(*at[-1], None)]
        # the two ends are exact: there an angle comes from the cosine of nearly zero
        c, m = add(first, muls(n, w)), sub(first, muls(n, w))
        f, g = self.lines[i0][2], self.edges[r0][2]
        ends = [(x, h) for x, h in ((sub(c, muls(s.facets[f].n, w)), f), (add(m, muls(s.facets[g].n, w)), g))]
        got[0] = *got[0][:2], (*(to_line(x, h) if self._outside(h, x) > near else (0.0, x, h)
                                 for x, h in ends), c, m, first)
        ends = [(0.0, q, e[k][2]) for q, e, k in zip(bed.points, bed.walls, bed.steps)]
        got[-1] = *at[-1], (*ends, bed.centre, sub(muls(foot, 2.0), bed.centre), foot)
        for x, (k, t, p) in enumerate(got):
            if x:
                k0, t0, q = got[x - 1]
                extra = []
                for hand in (0, 1):              # a ball goes over a line between two facets
                    # the last place can touch the line itself, and no ball goes over it then
                    end = x + 1 == len(got) and self._outside(q[hand][2], p[hand][1]) < near
                    if q[hand][2] != p[hand][2] and not end:
                        lo, hi = t0 if k0 == k else 0.0, t
                        for _ in range(50):
                            mid = 0.5 * (lo + hi)
                            lo, hi = (mid, hi) if place(k, mid)[hand][2] == q[hand][2] else (lo, mid)
                        extra.append((lo, hand, list(place(k, lo))))
                for _, hand, c in sorted(extra, key=lambda c: c[0]):
                    for h in (0, 1):
                        if h == hand or c[h][0] > near:
                            c[h] = to_line(*c[h][1:])
                    out.append(c)
            # a ball in the wedge past the end of a facet touches the line there
            if x in (0, len(got) - 1) or max(p[0][0], p[1][0]) < near:
                out.append(p)

        def way(p, q):
            return [sub(b, a) for a, b in ((p[0][1], q[0][1]), (p[1][1], q[1][1]), (p[4], q[4]))]

        def on_line(p):
            return any(len(q) > 3 for q in p[:2])
        # Two places beside a line can come out the wrong way round, or too near to each other. The
        # one where the way turns back goes, and else the one on the line stays.
        x = 1
        while x < len(out):
            d = way(out[x - 1], out[x])
            back = x > 1 and any(min(length(p), length(q)) > near and dot(p, q) < 0.5 * length(p) * length(q)
                                 for p, q in zip(way(out[x - 2], out[x - 1]), d))
            if max(length(q) for q in d) < 0.3 * step and x + 1 < len(out) or back:
                keep = back or x + 1 == len(out) or on_line(out[x]) and not on_line(out[x - 1])
                if x == 1 and x + 1 == len(out):
                    raise NoFit
                del out[x - 1 if keep and x > 1 else x]
                x = max(1, x - 2)
                continue
            x += 1

        def named(p):
            return p[1], p[3] if len(p) > 3 else s.facets[p[2]].n, p[2]
        return [(named(p[0]), named(p[1]), *p[2:]) for p in out]

    def _soft_normal(self, f, p):
        """The normal of the curved wall at the point `p` of the facet `f`: that of the facet in its
        middle, and at a line to the next facet the mean of both."""
        s, g = self.s, self.s.facets[f]
        n = g.n
        for e in g.inner:
            a, b = s.co[e[0]], s.co[e[1]]
            across = cross(g.n, unit(sub(b, a)))         # from the line into the facet
            wide = max(dot(sub(s.co[v], a), across) for v in (q for e in g.next for q in e))
            off = max(0.0, dot(sub(p, a), across))
            if off < 0.5 * wide:
                n = add(n, muls(sub(s.facets[s.side[e[1], e[0]]].n, g.n), 0.5 - off / wide))
        return unit(n)

    def _outside(self, f, p):
        """How far `p` lies out of the facet `f`, over its lines to the next facets."""
        s, g = self.s, self.s.facets[f]
        q, worst = g.flat(p), 0.0
        for e in g.inner:
            a, b = (g.flat(s.co[v]) for v in e)
            d = _sub2(b, a)
            worst = max(worst, -_cross2(d, _sub2(q, a)) / math.hypot(*d))
        return worst


class Foot:
    """A corner where the crease between two walls ends at a flat base with two outside edges. The ball
    `c` that fills the crease goes on along it. The ball `m` of the round lies inside, on the base,
    and goes round `c` from the one wall to the other. With `flat`, the walls are flat and the crease
    has a cut of its own, as wide as the others."""

    def __init__(self, s, v, base, crease, corners, flat):
        self.s, self.v, self.base, self.crease, self.corners = s, v, base, crease, corners
        self.n = s.facets[s.side[base[0], v]].n
        # the wall beside the edge that comes to the corner, and the one beside the next edge
        walls = [next(c for c in corners if q in c) for q in (base[0], base[2])]
        self.walls = [s.facets[s.side[c[0], v]].n for c in walls]
        self.bed = None if flat else _bed(s, v, crease, walls, self.n)

    def widths(self, w):
        s, v = self.s, self.v
        if self.bed is None:
            return {}
        walls = [next(c for c in self.corners if q in c) for q in (self.base[0], self.base[2])]
        return _widths(s, v, self.crease, walls, self.bed.get(w).ways)

    def places(self, w, segs):
        """For each step round `c`: the point on the base, `m` and the point on the fill."""
        n, r = self.n, w
        if self.bed is None:
            f, g = self.walls
            r = w * math.sqrt((1.0 + dot(f, g)) / (1.0 - dot(f, g)))       # of a fill that is `w` wide
            c = add(self.s.co[self.v], muls(add(f, g), r / (1.0 + dot(f, g))))
        else:
            bed = self.bed.get(w)
            if bed is None:
                raise NoFit
            c = bed.centre
            f, g = (self.s.facets[wall[k][2]].n for wall, k in zip(bed.walls, bed.steps))
        out = []
        for k in range(segs + 1):
            to = muls(_slerp(f, g, k / segs), -1.0)
            on = add(c, muls(to, r + w))
            out.append((on, sub(on, muls(n, w)), sub(add(c, muls(to, r)), muls(n, w))))
        return out


class Tower:
    """A corner where an outside edge stands upright on a flat face, as the edge of a tower on a plate.
    The ball `c` of the fill goes round the edge, so the fill is a part of a torus there. The ball `m`
    of the round comes down between the two fills until its centre is on the edge, and there it
    touches the whole torus."""

    def __init__(self, s, v, base, walls):
        self.s, self.v, self.base = s, v, base
        self.n = s.facets[s.side[base[0], v]].n
        # the normals of the walls beside the edge that comes to the corner, and beside the next one
        self.walls = [s.facets[s.side[c[0], v]].n
                      for c in (next(c for c in walls if q in c) for q in (base[0], base[2]))]

    def places(self, w, segs):
        """For each step of the fill from the walls down to the base: the points from the one wall to
        the other, and the normals there."""
        (f, g), n, v = self.walls, self.n, self.s.co[self.v]
        half = 0.5 * math.acos(max(-1.0, min(1.0, dot(f, g))))
        r = w / math.tan(half)                   # of the round: its strip is `w` wide
        rows = []
        for k in range(segs + 1):
            down = 0.5 * math.pi * k / segs
            sin, cos = math.sin(down), math.cos(down)
            deep = (w + r) * cos - w             # of `m` under both walls
            if deep > 0.0:
                flat = muls(add(f, g), -0.5 * deep / math.cos(half) ** 2)
                m = add(add(v, flat), muls(n, w - (w + r) * sin))
                way = [add(muls(x, cos), muls(n, sin)) for x in (f, g)]
                row = [_slerp(*way, x / segs) for x in range(segs + 1)]
                rows.append([(add(m, muls(x, r)), x) for x in row])
            else:
                row = [_slerp(f, g, x / segs) for x in range(segs + 1)]
                rows.append([(add(add(v, muls(x, w - w * cos)), muls(n, w - w * sin)),
                              add(muls(x, cos), muls(n, sin))) for x in row])
        return rows


def _widths(s, v, q, corners, ways):
    """The width of each edge of the crease that starts at `v` with the edge to `q`, on both walls."""
    out = {}
    for (a, _, b), way in zip(corners, ways):
        e = (a, v) if a == q else (v, b)
        while _key(*e) in s.soft:
            out[e] = way
            if e[1] == v or e[0] != v and a == q:
                e = next(x for x in s.side if x[1] == e[0] and _key(*x) not in s.smooth
                         and s.round(x)[-1][1] == e)
            else:
                e = s.round(e)[-1][1]
    return out


def find_corners(s, soft, plain=False):
    """Give the sheets `s` the corners of the creases `soft`. The faces beside each cut edge there must
    stand at a right angle, because each wall takes the width of the cut. With `plain`, the plain cut
    has its whole width, so each crease with a cut of its own keeps that."""
    at, s.soft, made, late = {}, set(soft), [], []
    for loops in s.loops.values():
        for loop in loops:
            for k, v in enumerate(loop):
                at.setdefault(v, []).append((loop[k - 1], v, loop[(k + 1) % len(loop)]))

    def turn(q, v):
        f, g = s.facets[s.side[q, v]].n, s.facets[s.side[v, q]].n
        return math.copysign(math.acos(max(-1.0, min(1.0, dot(f, g)))),
                             dot(cross(f, g), sub(s.co[v], s.co[q])))
    for v, corners in sorted(at.items()):
        ends = {q for a, _, b in corners for q in (a, b)}
        mine = any(_key(q, v) in soft for q in ends)
        if mine and len(ends) == 2:
            continue                             # a step inside a crease
        if len(ends) != 3 or len(corners) != 3 or any(_key(q, v) not in s.cuts for q in ends):
            if mine:
                raise NoFit
            continue
        flat = not any(s.side[c[0], v] in s.curved for c in corners)
        # the crease is the flattest inside edge
        inner = sorted((q for q in ends if turn(q, v) < 0.0), key=lambda q: abs(turn(q, v)))
        rims = [q for q in ends if q not in inner]
        if len(inner) not in (1, 2):
            continue
        crease, up = inner[0], inner[1:]
        right = {q: abs(abs(turn(q, v)) - 0.5 * math.pi) < 1e-4 for q in ends}
        if up and flat and right[crease] and right[up[0]] and not mine:
            base = next(c for c in corners if rims[0] not in c)
            made.append((v, "tower", base, [c for c in corners if c is not base]))
            continue
        foot = flat and not up and not mine      # a ball that keeps the width of the crease
        if not all(right[q] for q in up + rims) or not foot and (
                right[crease] or s.by_facet or plain and not mine):
            if mine:
                raise NoFit
            continue                             # the old rule holds there
        base = next(c for c in corners if crease not in c)
        edge, n = _whole_edge(s, crease, v), s.facets[s.side[base[0], v]].n
        if any(abs(dot(unit(sub(s.co[b], s.co[a])), n)) < 1.0 - 1e-6 for a, b in edge):
            if mine:
                raise NoFit
            continue                             # the crease leans, and the old rule holds there
        if not up and not foot and not mine:     # only with a pivot on the same crease, which makes it narrow
            late.append((edge, (v, "foot", base, crease, [c for c in corners if c is not base], False)))
            continue
        if not foot:
            s.soft |= edge
        if up:
            wall, side = (next(c for c in corners if q not in c) for q in (rims[0], up[0]))
            made.append((v, "pivot", wall, base, side))
        else:
            made.append((v, "foot", base, crease, [c for c in corners if c is not base], foot))
    made += [row for edge, row in late if edge & s.soft]
    for v, kind, *rest in made:
        if kind == "pivot":
            s.pivots[v] = Pivot(s, v, *rest)
        elif kind == "tower":
            s.towers[v] = Tower(s, v, *rest)
        else:
            s.feet[v] = Foot(s, v, *rest)


def _whole_edge(s, q, v):
    """The steps of the edge that starts at `v` with the one to `q`, up to the next corner."""
    out = {_key(q, v)}
    while True:
        after = [e for e in s.cuts if q in e and e not in out]
        if len(after) != 1:
            return out
        out.add(after[0])
        q = next(x for x in after[0] if x != q)


def _angles(a, b, c):
    """The angles `u` with `a cos u + b sin u = c`."""
    h = math.hypot(a, b)
    if h < 1e-12 or abs(c) > h * (1.0 + 1e-9):
        return ()
    mid, half = math.atan2(b, a), math.acos(max(-1.0, min(1.0, c / h)))
    return tuple((x + math.pi) % (2.0 * math.pi) - math.pi for x in (mid - half, mid + half))


class _Side:
    """One edge of an outline: it moves inward by `w`."""

    def __init__(self, e, facet, a, d, w, onward):
        self.e, self.facet, self.a, self.d, self.w, self.next = e, facet, a, d, w, onward
        self.smooth = [False, False]
        self.chord = None                        # the old corner, for a chord at the end of a cut
        self.long = 0.0                          # of the edge
        self.away = False                        # the end of a cut takes the whole side away
        self.split = None                        # the first part of a side, up to where a cut stops:
        #                                          the old edge that ends where that cut ends, and
        #                                          whether the stop comes before that point

    def old(self):
        """The side is an edge of the old outline."""
        return self.chord is None and self.split is None

    def still(self):
        """The side lies on an old edge that is not cut."""
        return self.w == 0.0 and self.chord is None


class Offset:
    """The new outlines of the sheets `s` for a cut of width `w` (`sheet.rs::offset`).

    `nodes` holds `[point, normal]`, `at` the node at the end of each edge of the old outlines. Where
    a cut ends, a new outline can have two corners at one old point: then `at` holds the first one,
    and `chord` the nodes from there to the second one, with it. `over` holds the
    nodes where the new outline goes over a line between two facets, and `faces` the pieces
    of each facet that are left, as `(facet, [outline, holes…])`."""

    def __init__(self, s, w, segs=4):
        self.s, self.w = s, w
        self.stops, self.lim = {}, None
        self.pivots = {v: p.places(w, segs) for v, p in s.pivots.items()}
        self.feet = {v: p.places(w, segs) for v, p in s.feet.items()}
        self.towers = {v: p.places(w, segs) for v, p in s.towers.items()}
        self.width = {}                          # of the creases, on each wall
        for p in [*s.pivots.values(), *s.feet.values()]:
            self.width.update(p.widths(w))
        if s.ends:                               # a face at the end of a cut needs the places where
            self._outlines(True)                 # the walls beside it stop
        self._outlines(False)
        self._facets()

    def _outlines(self, find):
        s = self.s
        self.nodes, self.at, self.chord, self.over, self.faces = [], {}, {}, {}, []
        self.pieces, self.lines = {}, {}
        # the old points that stay, each in its sheet, the lines that end at one, and those there
        # that the cut takes away
        self.stay, self.corner_lines, self.gone = set(), [], set()
        for sheet in sorted(s.loops):
            for loop in s.loops[sheet]:
                self._outline(loop, find)
        if self.lim is not None:
            raise Narrow(*self.lim)

    def _stops(self, sides, live, ahead, meet):
        """Where the cuts of an outline stop on the edges that stay sharp. The key is the first edge
        on the way from the end of the cut, and the old point where the cut ends. The value is the
        edge that holds the stop, and the stop. It is None at an inside corner, where the stop lies
        on the wall beyond the end of that edge."""
        l = len(sides)
        for i, j in zip(live, live[1:] + live[:1]):
            before = sides[i].w == 0.0
            if before == (sides[j].w == 0.0):
                continue
            k = i
            while (sides[k].w == 0.0) == (sides[(k + 1) % l].w == 0.0):
                k = (k + 1) % l
            first, held = (k, i) if before else ((k + 1) % l, j)
            p = meet(i, j, 1.0)
            if not before:
                p = ahead(i, j).back().point(p)
            f, e = self.s.facets[sides[held].facet], sides[held].e
            old = f.flat(self.s.co[e[1] if before else e[0]])
            way = _dot2(_sub2(p, old), sides[held].d) * (-1.0 if before else 1.0)
            stop = (e, f.solid(p)) if first != held or way > 0.0 else None
            e = sides[first].e
            self.stops[e, e[1] if before else e[0]] = stop

    def _with_chords(self, sides, eps):
        """`sides` with a chord at each corner of a face that a cut ends at (`sheet.rs`,
        `with_chords`). The walls beside the corner stop on its two edges, and the chord goes from
        the one stop to the other. At an inside corner of a wall with the cut, the chord goes from
        the stop to the old corner."""
        s, l, chords, splits, chains = self.s, len(sides), {}, {}, {}

        def chord(j, a, d, old):
            c = _Side((None, sides[j].e[0]), sides[j].facet, a, d, 0.0, Turn())
            c.chord, chords[j] = old, c
        for j in range(l):
            i, v = (j - 1) % l, sides[j].e[0]
            if v in self.pivots:
                here = sides[i].e[0], v, sides[j].e[1]
                for corner, k in ((s.pivots[v].wall, 0), (s.pivots[v].side, 1)):
                    if here == corner:
                        rows = [p[k] for p in self.pivots[v]]
                        # from the end of the side `i` to the start of `j`
                        first = s.pivots[v].up if k == 0 else s.pivots[v].rim
                        chains[j] = self._chain(sides, i, j, rows if first == here[0] else rows[::-1])
            if v in self.feet and (sides[i].e[0], v, sides[j].e[1]) == s.feet[v].base:
                f = sides[j].facet
                chains[j] = self._chain(sides, i, j, [(p[0], None, f) for p in self.feet[v]])
            if v in self.towers and (sides[i].e[0], v, sides[j].e[1]) == s.towers[v].base:
                f = sides[j].facet
                chains[j] = self._chain(sides, i, j, [(p, None, f) for p, _ in self.towers[v][-1]])
            if v not in s.ends:
                continue
            # where the wall beside this one, which walks the edges the other way, stops
            p, q = (self.stops.get((sides[k].e[::-1], v)) for k in (i, j))

            def place(stop, before):
                """Where a stop lies on the way from the old corner."""
                e, x = stop
                for n in range(l):
                    k = (i - n if before else j + n) % l
                    if _key(*sides[k].e) == _key(*e):
                        x = s.facets[sides[k].facet].flat(x)
                        t = _dot2(_sub2(x, sides[k].a), sides[k].d)
                        return k, n, x, t, -t if before else t
                raise NoFit

            def split(stop, before):
                k, _, x, t, _ = place(stop, before)
                splits.setdefault(k, []).append((t, x, (sides[i].e, before)))
            before = sides[i].w == 0.0
            if before != (sides[j].w == 0.0):    # the cut ends here
                k = i if before else j
                if (sides[k].e, v) not in self.stops:
                    raise NoFit
                own = self.stops[sides[k].e, v]
                if own is None:                  # the outline goes back to the old corner
                    d = sides[i].next.back().way(sides[i].d) if before else sides[j].d
                    chord(j, sides[j].a, d, sides[j].a)
                # the wall beside this one can stop farther along that edge
                other = p if before else q
                if other is None:
                    continue
                _, n, _, _, far = place(other, before)
                own = own and place(own, before)
                if own is None or (own[1], own[4] + eps) < (n, far):
                    split(other, before)
                continue
            if not before or p is None and q is None:
                continue
            # The old corner stays where only one wall stops on an edge of this face, and where the
            # corner is an inside one. Each edge with a stop gets a point.
            if p is None or q is None or _cross2(sides[i].d, sides[i].next.way(sides[j].d)) < 0.0:
                for stop, before in ((p, True), (q, False)):
                    if stop is not None:
                        split(stop, before)
                continue
            k, t = i, sides[i].next              # both points in the frame of `j`
            while _key(*sides[k].e) != _key(*p[0]):
                sides[k].away = True
                k = (k - 1) % l
                t = sides[k].next.then(t)
                if k == j:
                    raise NoFit
            a = t.back().point(s.facets[sides[k].facet].flat(p[1]))
            k, t = j, Turn()
            while _key(*sides[k].e) != _key(*q[0]):
                sides[k].away = True
                t = t.then(sides[k].next)
                k = (k + 1) % l
                if k == i:
                    raise NoFit
            b = t.point(s.facets[sides[k].facet].flat(q[1]))
            d = _sub2(b, a)
            long = math.hypot(*d)
            if long < eps:
                raise NoFit
            chord(j, a, (d[0] / long, d[1] / long), sides[j].a)
        out = []
        for j, side in enumerate(sides):
            out += chains.get(j, [])
            if j in chords:
                out.append(chords[j])
            for _, x, what in sorted(splits.get(j, ()), key=lambda c: c[0]):
                part = _Side(side.e, side.facet, side.a, side.d, side.w, Turn())
                part.away, part.split, side.a = side.away, what, x
                out.append(part)
            out.append(side)
        return out

    def _chain(self, sides, i, j, points):
        """The sides through `points`, each with its facet, between the sides `i` and `j`."""
        s, l, found, corner = self.s, len(sides), [], sides[j].a
        for x, _, f in points:
            got, k, t = None, i, sides[i].next
            while got is None:                   # back over the steps before the corner
                if sides[k].facet == f:
                    got = t.back().point(s.facets[f].flat(x))
                if not sides[k].smooth[0]:
                    break
                k = (k - 1) % l
                t = sides[k].next.then(t)
            k, t = j, Turn()
            while got is None:                   # and on over those after it
                if sides[k].facet == f:
                    got = t.point(s.facets[f].flat(x))
                elif not sides[k].smooth[1]:
                    break
                t = t.then(sides[k].next)
                k = (k + 1) % l
            for k, t in ((i, sides[i].next.back()), (j, Turn())):
                if got is None:                  # a facet that has no side of the outline there
                    try:
                        way, h = s.between(sides[k].facet, f, x, self.w), sides[k].facet
                    except NoFit:
                        continue
                    for e in way:
                        t = t.then(s.over(h, s.side[e[::-1]], e))
                        h = s.side[e[::-1]]
                    got = t.point(s.facets[f].flat(x))
            if got is None:
                raise NoFit
            if not found or math.hypot(*_sub2(got, found[-1])) > 1e-6 * s.size:
                found.append(got)
        # the steps of the outline up to the first point, and from the last one
        k, t = i, sides[i].next
        while _dot2(_sub2(t.point(found[0]), sides[k].a), sides[k].d) < 0.0:
            sides[k].away = True
            if not sides[k].smooth[0]:
                raise NoFit
            k = (k - 1) % l
            t = sides[k].next.then(t)
        k, t = j, Turn()
        while _dot2(_sub2(t.back().point(found[-1]), sides[k].a), sides[k].d) > sides[k].long:
            sides[k].away = True
            if not sides[k].smooth[1]:
                raise NoFit
            t = t.then(sides[k].next)
            k = (k + 1) % l
        # that step starts beside the last point: the way there can lie on its own line
        x = _dot2(_sub2(t.back().point(found[-1]), sides[k].a), sides[k].d)
        sides[k].a, sides[k].long = _along(sides[k].a, sides[k].d, x), sides[k].long - x
        out = []
        for a, b in zip(found, found[1:]):
            d = _sub2(b, a)
            long = math.hypot(*d)
            c = _Side((None, sides[j].e[0]), sides[j].facet, a, (d[0] / long, d[1] / long), 0.0, Turn())
            c.chord = corner
            out.append(c)
        return out

    def _outline(self, loop, find):
        s, w, eps, l = self.s, self.w, 1e-7 * self.s.size, len(loop)
        sides = []
        for k in range(l):
            e = loop[k], loop[(k + 1) % l]
            f = s.side[e]
            a, b = (s.facets[f].flat(s.co[v]) for v in e)
            v = _sub2(b, a)
            long = math.hypot(*v)
            if long < 1e-12 * s.size:
                raise NoFit
            fan, onward = s.round(e), Turn()
            for (g, out), (h, _) in zip(fan, fan[1:]):
                onward = onward.then(s.over(g, h, out))
            sides.append(_Side(e, f, a, (v[0] / long, v[1] / long),
                               self.width.get(e, w) if _key(*e) in s.cuts else 0.0, onward))
            sides[-1].long = long
        for k in range(l):
            p, q = sides[k], sides[(k + 1) % l]
            if _dot2(p.d, p.next.way(q.d)) > math.cos(ANGLE_LIMIT):
                p.smooth[1] = q.smooth[0] = True
        if not find:
            sides = self._with_chords(sides, eps)
        l = len(sides)

        def ahead(i, j):
            t = sides[i].next
            while (i := (i + 1) % l) != j:
                t = t.then(sides[i].next)
            return t

        def meet(i, j, part):
            """Where the moved sides `i` and `j` meet, in the frame of `i`."""
            t, p, q = ahead(i, j), sides[i], sides[j]
            d, e = p.d, t.way(q.d)
            a = _along(p.a, (-d[1], d[0]), p.w * part)
            b = _along(t.point(q.a), (-e[1], e[0]), q.w * part)
            sin = _cross2(d, e)
            if abs(sin) < STRAIGHT:
                if _dot2(d, e) < 0.0:
                    raise NoFit
                return _along(a, d, _dot2(_sub2(b, a), d))
            return _along(a, d, _cross2(_sub2(b, a), e) / sin)

        def long(h, i, j, part):
            start = ahead(h, i).back().point(meet(h, i, part))
            return _dot2(_sub2(meet(i, j, part), start), sides[i].d)
        live = [i for i in range(l) if not sides[i].away]
        while True:
            # the side that vanishes first, and the part of the width where it does
            m, first = len(live), None
            for x in range(m):
                hij = live[x - 1], live[x], live[(x + 1) % m]
                if all(sides[k].still() for k in hij):
                    continue                     # an old edge between old points
                whole = long(*hij, 1.0)
                # the frames round a point of a ball do not agree exactly, so there a very short
                # step of a curve can come out the wrong way round: it goes away
                step = sides[live[x]].smooth != [False, False] and s.tips and m > 3
                if whole > (0.02 * w if step else eps):
                    continue
                half = long(*hij, 0.5)
                part = 1.0 - whole / (whole - half) * 0.5 if whole < half else 0.0
                if first is None or part < first[0] - 1e-9:
                    first = part, x
            if first is None:
                break
            x = first[1]
            side = sides[live[x]]
            # the last side of a cut stays
            last = side.w > 0.0 and sides[live[x - 1]].w == sides[live[(x + 1) % m]].w == 0.0
            if last or side.smooth == [False, False] or m <= 3:
                if self.lim is None or w * first[0] < self.lim[0]:
                    self.lim = w * first[0], s.co[side.e[side.chord is not None]], s.co[side.e[1]]
                break
            del live[x]
        if self.lim is not None:
            return
        if find:
            self._stops(sides, live, ahead, meet)
            return

        def into(i):
            """The old edge that comes to the start of a side."""
            return next(sides[(i - n) % l].e for n in range(1, l) if sides[(i - n) % l].old())

        def same(p, q):
            return math.hypot(*_sub2(p, q)) < eps
        m, corner, kept = len(live), [], [None] * len(live)
        for x in range(m):                       # the new corner at the END of `live[x]`
            i, j, k = live[x], live[(x + 1) % m], live[x]
            if sides[i].w > 0.0 and sides[j].w > 0.0:
                d, e = sides[i].d, ahead(i, j).way(sides[j].d)
                if _cross2(d, e) < 0.0 and _dot2(d, e) < TIP:
                    raise NoFit
            node = len(self.nodes)
            while True:
                if sides[k].old():
                    self.at[sides[k].e] = node
                elif sides[k].chord is not None:
                    self.chord.setdefault(into(k), []).append(node)
                k = (k + 1) % l
                if k == j:
                    break
            corner.append(node)
            self.nodes.append(None)
            stays = sides[i].w == 0.0 and sides[j].w == 0.0 and sides[i].split is None
            if sides[i].chord is not None:
                stays = stays and same(meet(i, j, 1.0), sides[i].chord)
            elif sides[j].chord is not None:
                stays = stays and same(ahead(i, j).back().point(meet(i, j, 1.0)), sides[j].chord)
            if stays:
                v, n, kept[x] = sides[i].e[1], (0.0, 0.0, 0.0), into((i + 1) % l)
                for f, _ in s.round(kept[x]):
                    n = add(n, s.facets[f].n)
                self.nodes[node] = s.co[v], unit(n)
                self.stay.add((v, s.of[sides[i].facet]))
        for x in range(m):                       # along its edge to the point where the other wall stops
            if sides[live[x]].split is None:
                continue
            (e, before), k, way = sides[live[x]].split, live[x], []
            while not way or way[-1] != e:       # the old edges between the point and the end of the cut
                k = (k + (1 if before else -1)) % l
                if sides[k].old():
                    way.append(sides[k].e)
            ids, more = [self.at[q] for q in way], self.chord.get(e, [])
            if before:
                self.at[e], ids = corner[x], ids + more
            else:
                ids = more + ids[-2::-1] + [corner[x]]
            self.chord[e] = ids
        starts, ends, overs = [], [], []         # the facet of the first and the last step of a side
        for x in range(m):
            h, i, j = live[x - 1], live[x], live[(x + 1) % m]
            side, at = sides[i], corner[x - 1]
            start, end = ahead(h, i).back().point(meet(h, i, 1.0)), meet(i, j, 1.0)
            f, frame, on = side.facet, Turn(), None
            if not side.still():
                old = side.a if side.chord is None else side.chord
                if same(start, old):             # from the old corner on
                    d = _sub2(end, start)
                    far = math.hypot(*d)
                    to = _along(start, (d[0] / far, d[1] / far), min(far, 1e-5 * s.size))
                    f, frame, _ = s.reach(into(i), old, to, eps)
                elif sides[h].still():           # the start lies on the edge that stays sharp
                    f, frame = sides[h].facet, ahead(h, i).back()
                else:
                    f, frame, on = s.reach(into(i), old, start, eps)
            if self.nodes[at] is None:
                n = s.facets[f].n
                if on is not None:
                    n = unit(add(n, s.facets[s.side[on[1], on[0]]].n))
                p = s.facets[f].solid(frame.back().point(start))
                # the walls on both sides of a sharp edge have the same point on it
                p = next((q[1] for _, q in sorted(self.stops.items(), key=lambda c: c[0])
                          if q is not None and length(sub(q[1], p)) < eps), p)
                self.nodes[at] = p, n
            way = _sub2(end, start)
            far = math.hypot(*way)
            d, came = (way[0] / far, way[1] / far), None
            if on is not None:                   # the facet that the side goes into
                came = _key(*on)
                a, b = (s.facets[f].flat(s.co[v]) for v in on)
                run = frame.way(_sub2(b, a))
                inward = _cross2(run, d) / math.hypot(*run)
                if inward < -1e-9 or abs(inward) <= 1e-9 and _dot2(run, d) < 0.0:
                    f, frame = s.pass_over(f, frame, on)
            starts.append((f, on))
            v_chain = any(sides[k].chord is not None for k in (h, i, j)) and s.soft
            done, over = 0.0, []
            # an old edge stays in its facet
            while not side.still() and \
                    (hit := s.leave(f, frame, start, d, done, came, eps)) and hit[0] < far - eps:
                done, e = hit
                p = s.facets[f].solid(frame.back().point(_along(start, d, done)))
                if _key(*e) not in s.smooth:
                    if v_chain and far - done < 1e-4 * s.size:
                        break                    # it ends on the old outline
                    if v_chain and done < 1e-4 * s.size:
                        continue                 # it starts there
                    raise Through(p)
                g, onward = s.pass_over(f, frame, e)
                node = len(self.nodes)
                self.nodes.append((p, unit(add(s.facets[f].n, s.facets[g].n))))
                self.pieces.setdefault(f, []).append((at, node))
                came = _key(*e)
                self.lines.setdefault(came, []).append(node)
                over.append(node)
                f, frame, at = g, onward, node
                if len(over) > 4096:
                    raise NoFit
            ends.append((f, at))
            overs.append(over)
        # The way of a side ends in the facet where the next one starts, or beside it: the frames
        # round a point of a ball do not agree exactly. Then the way goes over the lines between the
        # two facets, beside the corner.
        for x, over in enumerate(overs):
            to, (f, at), (g, on) = corner[x], ends[x], starts[(x + 1) % m]
            if kept[x] is not None:              # the lines at a point that stays, from `f` to `g`
                fan = s.round(kept[x])
                a = next((k for k, q in enumerate(fan) if q[0] == f), len(fan))
                b = next((k for k in reversed(range(len(fan))) if fan[k][0] == g), -1)
                if b < a:
                    raise NoFit
                for k, (_, e) in enumerate(fan[:-1]):
                    if a <= k < b:
                        self.corner_lines.append((_key(*e), to))
                    else:
                        self.gone ^= {_key(*e)}  # not when it is away at both its ends
            elif on is not None and f != g and f in (s.side[on], s.side[on[1], on[0]]):
                self.lines.setdefault(_key(*on), []).append(to)
            else:
                lines = s.between(f, g, self.nodes[to][0], 0.1 * w)
                # the last line that the side went over, back again: it did not go over it
                while lines and over and over[-1] in self.lines.get(_key(*lines[0]), ()):
                    e, node = lines.pop(0), over.pop()
                    f = s.side[e[1], e[0]]
                    k = next(k for k, p in enumerate(self.pieces[f]) if p[1] == node)
                    at = self.pieces[f].pop(k)[0]
                    self.lines[_key(*e)].remove(node)
                for e in lines:
                    h, node = s.side[e[1], e[0]], len(self.nodes)
                    self.nodes.append((s.nearest(e, self.nodes[to][0])[0],
                                       unit(add(s.facets[f].n, s.facets[h].n))))
                    self.pieces.setdefault(f, []).append((at, node))
                    self.lines.setdefault(_key(*e), []).append(node)
                    over.append(node)
                    f, at = h, node
            self.pieces.setdefault(f, []).append((at, to))
            if sides[live[x]].chord is not None:
                ids = self.chord[into(live[x])]
                k = ids.index(to)
                ids[k:k] = over
            elif over:
                self.over[sides[live[x]].e] = over

    def _facets(self):
        """Cut the new outlines at the lines between the facets."""
        s = self.s
        for v in s.tips_left(self.stay, self.lines, self.gone):
            self.corner_lines += [(_key(*e), len(self.nodes)) for f in s.facets.values()
                                  for e in f.inner if e[0] == v]
            self.nodes.append((s.co[v], (0.0, 0.0, 0.0)))
        for e, node in self.corner_lines:
            self.lines.setdefault(e, []).append(node)
        steps = {f: list(p) for f, p in self.pieces.items()}
        for (a, b), line in self.lines.items():
            d = sub(s.co[b], s.co[a])
            line.sort(key=lambda i: dot(sub(self.nodes[i][0], s.co[a]), d))
            if len(line) % 2:
                raise NoFit
            for p, q in zip(line[::2], line[1::2]):
                steps.setdefault(s.side[a, b], []).append((p, q))
                steps.setdefault(s.side[b, a], []).append((q, p))
        for f in sorted(steps):
            onward, loops = dict(steps[f]), []
            if len(onward) != len(steps[f]):
                raise NoFit
            while onward:
                first = at = min(onward)
                loop = []
                while at in onward:
                    loop.append(at)
                    at = onward.pop(at)
                if at != first:
                    raise NoFit
                if (spike := _spike([self.nodes[i][0] for i in loop], 1e-7 * s.size)) is not None:
                    self.faces.append((f, [[loop[spike - 1], loop[spike], loop[(spike + 1) % len(loop)]]]))
                    del loop[spike]
                if len(loop) > 2:                # there and back is not a hole: the facet falls apart
                    loops.append(loop)
            facet = s.facets[f]
            flat = [[facet.flat(self.nodes[i][0]) for i in loop] for loop in loops]
            area = [sum(_cross2(a, b) for a, b in zip(p, p[1:] + p[:1])) for p in flat]
            if sum(area) <= 0.0 or not _simple(flat):
                raise NoFit
            # a facet can fall into pieces, and a hole belongs to the smallest one round it
            outer = sorted((a, i) for i, a in enumerate(area) if a > 0.0)
            pieces = {i: [loops[i]] for _, i in outer}
            for i, a in enumerate(area):
                if a <= 0.0:
                    home = next((k for _, k in outer if _inside(flat[k], flat[i][0])), None)
                    if home is None:
                        raise NoFit
                    pieces[home].append(loops[i])
            self.faces.extend((f, pieces[i]) for i in sorted(pieces))


def _inside(loop, p):
    """Is `p` in the polygon `loop`?"""
    odd = False
    for a, b in zip(loop, loop[1:] + loop[:1]):
        if (a[1] > p[1]) != (b[1] > p[1]):
            odd ^= p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    return odd


def _spike(loop, near):
    """The corner from which the outline goes back on its own line, nearer than `near`, or None. A
    ball that ends on a line between two facets makes one there. Its two edges cross or not by a
    rounding, so it is a face of its own (`bevel/sheet.rs::spike`)."""
    for k, v in enumerate(loop if len(loop) > 3 else ()):
        a, b = sub(loop[k - 1], v), sub(loop[(k + 1) % len(loop)], v)
        if dot(a, b) > 0.0 and length(cross(a, b)) < near * max(length(a), length(b)):
            return k
    return None


def _simple(loops):
    segs = [(a, b) for p in loops for a, b in zip(p, p[1:] + p[:1])]

    def side(a, b, p):
        return (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    return not any(side(a, b, c) * side(a, b, d) < 0.0 and side(c, d, a) * side(c, d, b) < 0.0
                   for i, (a, b) in enumerate(segs) for c, d in segs[i + 1:])


# --------------------------------------------------------------------------- #
#  the profile and the corners of a round (`bevel.rs`)                         #
# --------------------------------------------------------------------------- #

def _turned(v, axis, angle):
    s, c, k = math.sin(angle), math.cos(angle), unit(axis)
    return add(add(muls(v, c), muls(cross(k, v), s)), muls(k, dot(k, v) * (1.0 - c)))


def arc_point(p0, p1, n0, n1, t):
    """A point on the arc from `p0` to `p1` that touches two surfaces (`bevel.rs::arc_point`)."""
    axis, dn = cross(n0, n1), sub(n1, n0)
    la, den = length(axis), dot(dn, dn)
    line = add(muls(p0, 1.0 - t), muls(p1, t))
    if la < 1e-14 or den < 1e-12:
        return line
    ax = muls(axis, 1.0 / la)
    slide = dot(sub(p1, p0), ax)
    q1 = sub(p1, muls(ax, slide))
    # where the two tangents differ much no circle touches both ends: a conic with the same tangents
    a, b = dot(sub(q1, p0), n1) / la, -dot(sub(q1, p0), n0) / la
    if a * b > 0.0 and max(abs(a), abs(b)) > UNEVEN * min(abs(a), abs(b)):
        q, turn = sub(q1, p0), math.atan2(la, dot(n0, n1))
        s, e = math.sin(0.5 * turn * t), math.sin(0.5 * turn * (1.0 - t))
        at, end = 2.0 * s * e * math.cos(0.5 * turn), s * s
        p = muls(add(muls(cross(ax, n0), a * at), muls(q, end)), 1.0 / (e * e + at + end))
        return add(add(p0, p), muls(ax, slide * dot(p, q) / dot(q, q)))
    rho = dot(sub(q1, p0), dn) / den
    c = muls(add(sub(p0, muls(n0, rho)), sub(q1, muls(n1, rho))), 0.5)
    chord = sub(q1, p0)
    if length(chord) > 1e-15:
        u = unit(chord)
        c = sub(c, muls(u, dot(sub(c, muls(add(p0, q1), 0.5)), u)))
    a0, a1 = sub(p0, c), sub(q1, c)
    r0, r1, turn = length(a0), length(a1), cross(a0, a1)
    if r0 < 1e-15 or r1 < 1e-15 or length(turn) < 1e-16:
        return line
    angle = math.acos(max(-1.0, min(1.0, dot(a0, a1) / (r0 * r1))))
    d = _turned(muls(a0, 1.0 / r0), turn, angle * t)
    way = 0.5 * (1.0 + math.sin(angle * (t - 0.5)) / math.sin(0.5 * angle))
    return add(add(c, muls(d, r0 + (r1 - r0) * t)), muls(ax, slide * way))


def _mitre_point(p0, p1, v, edges, t):
    """`bevel.rs::mitre_point`, or None."""
    plane = cross(sub(p1, p0), sub(v, p0))
    area = length(plane)
    if area <= 1e-9 * length(sub(p1, p0)) * length(sub(v, p0)):
        return None
    plane, total = muls(plane, 1.0 / area), (0.0, 0.0, 0.0)
    for d, n0, n1 in edges:
        slope = dot(d, plane)
        if abs(slope) < 1e-3:
            return None
        p = arc_point(p0, p1, n0, n1, t)
        total = add(total, sub(p, muls(d, dot(sub(p, p0), plane) / slope)))
    return muls(total, 0.5)


def _mean(ps):
    return muls((sum(p[0] for p in ps), sum(p[1] for p in ps), sum(p[2] for p in ps)), 1.0 / len(ps))


def _solve(a, b, floor):
    """Gaussian elimination with partial pivoting, or None."""
    n, a = len(b), [list(r) + [x] for r, x in zip(a, b)]
    for k in range(n):
        p = max(range(k, n), key=lambda i: abs(a[i][k]))
        if abs(a[p][k]) < floor:
            return None
        a[k], a[p] = a[p], a[k]
        for i in range(k + 1, n):
            f = a[i][k] / a[k][k]
            a[i] = [x - f * y for x, y in zip(a[i], a[k])]
    x = [0.0] * n
    for i in reversed(range(n)):
        x[i] = (a[i][n] - sum(a[i][j] * x[j] for j in range(i + 1, n))) / a[i][i]
    return tuple(x)


def _incentre(planes, w):
    a = [[sum(n[i] * n[j] for n, _ in planes) for j in range(3)] for i in range(3)]
    if abs(dot(a[0], cross(a[1], a[2]))) < 1e-18:
        return None
    return _solve(a, [sum(n[i] * (d - w) for n, d in planes) for i in range(3)], 1e-300)


def _sphere_fit(pts):
    rows = [(2.0 * p[0], 2.0 * p[1], 2.0 * p[2], 1.0) for p in pts]
    a = [[sum(r[i] * r[j] for r in rows) for j in range(4)] for i in range(4)]
    x = _solve(a, [sum(r[i] * dot(p, p) for r, p in zip(rows, pts)) for i in range(4)], 1e-12)
    return x and x[:3]


def _slerp(a, b, t):
    angle = math.acos(max(-1.0, min(1.0, dot(a, b))))
    if angle < 1e-9:
        return a
    s = 1.0 / math.sin(angle)
    return add(muls(a, math.sin((1.0 - t) * angle) * s), muls(b, math.sin(t * angle) * s))


def _ball_patch(dirs, apex, segs):
    """`bevel.rs::ball_patch`."""
    n = len(dirs) // segs
    tip = dirs[::segs]
    mid = [_slerp(tip[i], tip[(i + 1) % n], 0.5) for i in range(n)]

    def pull(s):
        return s * (1.0 + 0.48 * (1.0 - s))

    def at(i, u, v):
        p, q, out = mid[i], mid[i - 1], (0.0, 0.0, 0.0)
        for x, f in ((_slerp(tip[i], p, u), 1.0 - v), (_slerp(q, apex, pull(u)), v),
                     (_slerp(tip[i], q, v), 1.0 - u), (_slerp(p, apex, pull(v)), u),
                     (tip[i], -(1.0 - u) * (1.0 - v)), (p, -u * (1.0 - v)),
                     (q, -(1.0 - u) * v), (apex, -u * v)):
            out = add(out, muls(x, f))
        return unit(out)
    return at


class _Patch:
    """`bevel.rs::Patch`: a smooth surface through a ring of arcs, for a corner that is no ball."""

    FULL = (0.559, 0.637, 0.551, 0.6)

    def __init__(self, tips, corner, segs):
        self.tips, self.n, self.half = tips, len(tips), 1
        mean = _mean([p for p, _ in tips])
        apex = add(mean, muls(sub(corner, mean), self.FULL[min(max(segs, 2), 5) - 2]))
        self.grid = {(i, j, k): apex for i in range(self.n) for j in (0, 1) for k in (0, 1)}
        self.end_on()
        while 2 * self.half < max(segs, 3):
            self.refine()

    def arc(self, i, t):
        (p, a), (q, b) = self.tips[i % self.n], self.tips[(i + 1) % self.n]
        return p if t == 0.0 else arc_point(p, q, a, b, t)

    def place(self, i, j, k):
        h = self.half
        if j > h:
            i, j, k = i - 1, k, 2 * h - j
        elif k > h:
            i, j, k = i + 1, 2 * h - k, j
        return i % self.n, j, k

    def get(self, i, j, k):
        return self.grid[self.place(i, j, k)]

    def at(self, i, u, v):
        h = self.half
        j, k = min(int(v * h), h - 1), min(int(u * h), h - 1)
        g, f = v * h - j, u * h - k

        def row(j):
            return add(muls(self.get(i, j, k), 1.0 - f), muls(self.get(i, j, k + 1), f))
        return add(muls(row(j), 1.0 - g), muls(row(j + 1), g))

    def end_on(self):
        steps = 2.0 * self.half
        for i in range(self.n):
            for k in range(self.half + 1):
                self.grid[self.place(i, 0, k)] = self.arc(i, k / steps)
                if k > 0:
                    self.grid[self.place(i, k, 0)] = self.arc(i - 1, 1.0 - k / steps)

    def refine(self):
        n, h, get = self.n, self.half, self.get

        def bent(i, k):
            a, b, c = (self.arc(i, x / (2.0 * h)) for x in (k - 1, k, k + 1))
            return sub(muls(b, 4.0 / 3.0), muls(add(a, c), 1.0 / 6.0))
        for i in range(n):
            for k in range(1, h + 1):
                self.grid[self.place(i, 0, k)] = bent(i, k)
                self.grid[self.place(i, k, 0)] = bent(i - 1, 2 * h - k)

        def face(i, j, k):
            if j >= h:
                i, j, k = i - 1, k, 2 * h - 1 - j
            elif k >= h:
                i, j, k = i + 1, 2 * h - 1 - k, j
            return _mean([get(i, j, k), get(i, j, k + 1), get(i, j + 1, k), get(i, j + 1, k + 1)])

        def on_k(i, j, k):
            return _mean([get(i, j, k), get(i, j, k + 1), face(i, j - 1, k), face(i, j, k)])

        def on_j(i, j, k):
            return _mean([get(i, j, k), get(i, j + 1, k), face(i, j, k - 1), face(i, j, k)])
        grid = {}
        for i in range(n):
            for j in range(1, 2 * h + 1):
                for k in range(1, 2 * h + 1):
                    a, b = j // 2, k // 2
                    if j % 2 and k % 2:
                        p = face(i, a, b)
                    elif k % 2:
                        p = on_k(i, a, b)
                    elif j % 2:
                        p = on_j(i, a, b)
                    elif a == h and b == h:
                        e = _mean([on_k(x, h, h - 1) for x in range(n)])
                        f = _mean([face(x, h - 1, h - 1) for x in range(n)])
                        p = add(e, muls(sub(get(0, h, h), f), _middle_weight(n)))
                    else:
                        right = on_k(i, a, b) if b < h else on_j(i + 1, h - 1, a)
                        below = on_j(i, a, b) if a < h else on_k(i - 1, b, h - 1)
                        e = _mean([on_k(i, a, b - 1), right, on_j(i, a - 1, b), below])
                        f = _mean([face(i, x, y) for x in (a - 1, a) for y in (b - 1, b)])
                        p = add(e, muls(sub(get(i, a, b), f), 0.25))
                    grid[i, j, k] = p
        self.grid, self.half = grid, 2 * h
        self.end_on()


def _middle_weight(n):
    k, x = math.cos(math.pi / n), 1.0
    c = 4.0 * k * k - 3.0
    for _ in range(60):
        x -= (x * x * x + c * x - 2.0 * k) / (3.0 * x * x + c)
    return (k * x + 2.0 * k * k - 1.0) / (x * x * (k * x + 1.0))


# --------------------------------------------------------------------------- #
#  the cut                                                                     #
# --------------------------------------------------------------------------- #

class Cut:
    """The result. `made[i]` says what the face `i` is: `("face", polygon)`, `("edge", edge)` or
    `("corner", old point)`. `bands` holds the strips for `shade.bevel_field`, and `known` the
    normals of the faces of a ball."""

    def __init__(self, s, off, segs):
        self.s, self.off, self.segs = s, off, segs
        # the walls on both sides of an edge that stays have the same point on it, under two names
        first = {}
        self.same = [first.setdefault(p, i) if s.uncut else i for i, (p, _) in enumerate(off.nodes)]
        self.co, self.idx = [p for p, _ in off.nodes], []
        self.made, self.bands, self.known = [], [], {}

    def name(self, i):
        return self.same[i] if i < len(self.same) else i

    def face(self, loop, what):
        loop = [self.name(v) for v in loop]
        loop = [v for v, before in zip(loop, loop[-1:] + loop[:-1]) if v != before]
        if len(loop) > 2:
            self.idx.append(tuple(loop))
            self.made.append(what)
            return len(self.idx) - 1

    def point(self, p):
        self.co.append(p)
        return len(self.co) - 1

    def drop_unused(self):
        """Take away the points that no face has: the second names of `same`."""
        used = {v for p in self.idx for v in p}
        if len(used) == len(self.co):
            return
        to = {v: k for k, v in enumerate(sorted(used))}
        self.co = [p for v, p in enumerate(self.co) if v in used]
        self.idx = [tuple(to[v] for v in p) for p in self.idx]
        self.bands = [(rows, tuple([to.get(self.name(v), 0) for v in ring] for ring in rings), n0, n1)
                      for rows, rings, n0, n1 in self.bands]


def _band(cut, near, far, what):
    """`bevel.rs::emit_band`: `(face, the part of the way of each of its points)`."""
    def parts(c):
        at = [0.0]
        for a, b in zip(c, c[1:]):
            at.append(at[-1] + length(sub(cut.co[b], cut.co[a])))
        return [x / max(at[-1], 1e-300) for x in at]
    p, q, i, j, out = parts(near), parts(far), 0, 0, []
    while i + 1 < len(near) or j + 1 < len(far):
        step = j + 1 == len(far) or i + 1 < len(near) and p[i + 1] <= q[j + 1]
        t = (near[i], near[i + 1], far[j]) if step else (near[i], far[j + 1], far[j])
        at = (p[i], p[i + 1], q[j]) if step else (p[i], q[j + 1], q[j])
        if len(set(t)) == 3:
            cut.idx.append(t)
            cut.made.append(what)
            out.append((len(cut.idx) - 1, at))
        i, j = (i + 1, j) if step else (i, j + 1)
    return out


def widest(s, w, segs=4):
    """`(offset, limit)` of the sheets `s` at the width `w`, or at the largest width below it that
    fits (`sheet.rs::widest`). The limit is None at the whole width, else `(width, the ends of the
    edge that vanishes, or the one point of a wall that has no room)`."""
    low, wide = None, w
    for _ in range(2):
        try:
            return Offset(s, wide, segs), low
        except Narrow as e:
            lim, a, b = e.args
            if lim <= 0.0:                       # an edge is too short for where two cuts end
                break
            low, wide = (lim, (a, b)), lim * (1.0 - 1e-4)
        except (NoFit, Through):
            break
    # steps down to 0.1 % of the width, and then half steps back up
    lo, hi, best, at = wide, wide, None, None
    for k in range(48):
        if best is None:
            x = 0.8 * hi
            if x < 1e-3 * w:
                raise NoFit
        elif k > 40 or hi - lo < 1e-4 * hi:
            break
        else:
            x = 0.5 * (lo + hi)
        try:
            best, lo = Offset(s, x, segs), x
        except NoFit:
            hi = x
        except Through as e:
            hi, at = x, (e.args[0], e.args[0])
        except Narrow as e:
            hi, at = x, e.args[1:]
    if best is None:
        raise NoFit
    return best, (lo, at)


def cut(co, idx, chosen, width, segs, tessellate, patches=(), plain=False):
    """The mesh `(co, idx)` with a cut of `width` on the edges `chosen` (pairs of points). When
    `chosen` is None, the cut takes each edge that turns by more than 40°, and the rest of its seam
    in the normal field `patches`. Return the `Cut`, and None or `(built width, place, edge length)`
    where the solid has no room for the whole width. Raise `NoFit` when the new outline does not
    fit. `tessellate` fills a face with holes, and `plain` says that the plain cut has no trouble."""
    idx, soft = flip_needles(co, idx), set()
    if chosen is None:
        chosen = whole_seams(co, idx, sharp(co, idx), patches)
        if segs > 1:                             # a `bevel` has no ball, and its form is not ruled yet
            soft = creases(co, idx, chosen, patches)
    # First with the full radius over each rim (AF-482). Where a curved wall has no outline that fits,
    # the corners of flat faces can still have their balls. The widest cut counts.
    best = None
    for facets in (False, True) if segs > 1 else ():
        try:
            s = Sheets(co, idx, chosen if facets else chosen | soft, facets)
            find_corners(s, set() if facets else soft, plain)
            if not s.pivots and not s.feet and not s.towers:
                raise NoFit
            out = _build(s, width, segs, tessellate)
            if _folded(out[0], -0.1) is not None:
                continue
            if out[1] is None:
                return out
            if best is None or out[1][0] > best[1][0]:
                best = out
        except NoFit:
            pass
    try:
        s = Sheets(co, idx, chosen)
        out, low = _build(s, width, segs, tessellate)
        if (at := _faulty(out)) is not None:
            out, low = _widest_flat(s, width, low[0] if low else width, at, segs, tessellate)
    except NoFit:
        if best is None:
            raise
        return best
    return best if best is not None and low is not None and best[1][0] >= low[0] else (out, low)


def _faulty(out):
    """The place where the cut folds over itself, or a point of it outside the box of the solid, or
    None. A cut takes the corners of a solid away or fills them, so it never leaves that box
    (`ball.rs::outside`)."""
    lo, hi, near = [min(c) for c in zip(*out.s.co)], [max(c) for c in zip(*out.s.co)], 1e-6 * out.s.size
    return _folded(out, DOUBLE) or next(
        (p for p in out.co if any(x < a - near or x > b + near for x, a, b in zip(p, lo, hi))), None)


def _widest_flat(s, asked, wide, at, segs, tessellate):
    """The widest cut below `wide` with no fault, and its limit. `at` is the place of the
    fold at the width `wide`, and `asked` is the width of the source (`bevel.rs::widest_flat`)."""
    lo, hi, best = wide, wide, None
    for _ in range(44):
        if best is None:
            x = 0.8 * hi
            if x < 1e-3 * asked:
                raise NoFit
        elif hi - lo < 2e-2 * hi:
            break
        else:
            x = 0.5 * (lo + hi)
        try:
            out, low = _build(s, x, segs, tessellate)
            fold = _faulty(out)
        except NoFit:
            hi = x
            continue
        if fold is None:
            lo, best = low[0] if low else x, out
        else:
            hi, at = x, fold
    if best is None:
        raise NoFit
    return best, (lo, at, 0.0)


def _folded(out, limit):
    """The place where a face of a corner or a strip lies back on the next one, or None: the cosine
    between the two normals is below `limit`. All edges beside a ball have a cut. Each other cut can
    end at a sharp edge of the solid, and that edge is no fold."""
    def normal(p):
        n, ps = _newell([out.co[v] for v in p]), [out.co[v] for v in p]
        long = max(length(sub(a, b)) for a, b in zip(ps, ps[1:] + ps[:1]))
        # a face with no height has a normal of noise, and it gets none
        return unit(n) if length(n) > 1e-6 * out.s.size * long else None
    faces = []                                   # a bent quad is two triangles (`Mesh::face`)
    for p, (kind, _) in zip(out.idx, out.made):
        if kind == "face" or len(p) != 4:
            faces.append((list(p), kind == "face"))
            continue
        a, b, c, d = (out.co[v] for v in p)
        m = sub(c, a)
        k = dot(cross(sub(b, a), m), cross(sub(d, a), m)) > 0.0
        p = [*p[k:], *p[:k]]
        faces += [(p[:3], False), ([p[0], p[2], p[3]], False)]
    n = [normal(p) for p, _ in faces]
    side = {e: i for i, (p, _) in enumerate(faces) for e in zip(p, p[1:] + p[:1])}
    for (a, b), i in side.items():
        j = side.get((b, a))
        if j is None or i > j or faces[i][1] and faces[j][1]:
            continue
        if n[i] and n[j] and dot(n[i], n[j]) < limit:
            return out.co[a]
    return None


def _build(s, w, segs, tessellate):
    narrow = None
    if not s.cuts:
        raise NoFit
    off, low = widest(s, w, segs)
    if low is not None:
        w, at = low
        a, b = at or (None, None)
        narrow = w, at and muls(add(a, b), 0.5), at and length(sub(b, a))
    out = Cut(s, off, segs)
    for f, loops in off.faces:
        what = "face", s.facets[f].polys[0]
        if len(loops) == 1:
            out.face(loops[0], what)
        else:
            flat = [v for loop in loops for v in loop]
            n = s.facets[f].n
            for t in tessellate([[out.co[v] for v in loop] for loop in loops]):
                t = [flat[i] for i in t]
                if dot(_newell([out.co[v] for v in t]), n) < 0.0:
                    t.reverse()
                out.face(t, what)
    _dress(out, w)
    out.drop_unused()
    return out, narrow


def _dress(out, w):
    """The strip of each cut edge and the fill of each corner (`bevel.rs::cut`, the rings)."""
    s, off, segs = out.s, out.off, out.segs
    ring, round_v, at_cut = {}, {}, {v for e in s.cuts for v in e}
    for loops in s.loops.values():
        for loop in loops:
            for k, v in enumerate(loop):
                a, b = loop[k - 1], loop[(k + 1) % len(loop)]
                if v in at_cut:                  # its new corner between `a` and `b`
                    round_v.setdefault(v, {})[a] = [off.at[a, v]] + off.chord.get((a, v), []), b

    cycles = {}
    for v in sorted(round_v):
        steps = round_v[v]
        first = at = min(steps)
        cyc = []
        while True:
            nodes, at = steps[at]
            cyc.append((nodes, at))              # a new corner, and the edge that leaves `v` from it
            if at == first:
                break
            if len(cyc) > len(steps):
                raise NoFit
        if len(cyc) != len(steps):
            raise NoFit                          # two corners of the solid at one point
        cycles[v] = cyc
    # where steps of a curve vanish, some points share a ring: else a piece lies double there
    fills, pairs, used, points = [], {}, {}, {}
    for v, cyc in cycles.items():
        for nodes, _ in cyc:
            for i in nodes:
                used.setdefault(i, set()).add(v)
        for (nodes, q), (after, _) in zip(cyc, cyc[1:] + cyc[:1]):
            pair = frozenset((nodes[-1], after[0]))
            pairs[pair] = pairs.get(pair, 0) + 1
            if _key(v, q) in s.cuts:
                points.setdefault(pair, set()).add(v)

    def shared(i, j):
        """The one ring between the nodes `i` and `j`, for all the points of the solid that have it."""
        got = pairs[frozenset((i, j))]
        if isinstance(got, int):
            (p0, n0), (p1, n1) = off.nodes[i], off.nodes[j]
            got = pairs[frozenset((i, j))] = [i] + [
                out.point(arc_point(p0, p1, n0, n1, x / segs)) for x in range(1, segs)] + [j]
        return got if got[0] == i else got[::-1]
    for v, cyc in cycles.items():
        m = len(cyc)
        gaps = [k for k, (_, q) in enumerate(cyc) if _key(v, q) in s.cuts]

        def node(k):
            return cyc[k % m][0][0]
        two = len(gaps) == 2 and all(len(c) == 1 for c, _ in cyc)
        if two:
            g, h = gaps
            i, j = node(g), node(g + 1)
            two = out.name(i) == out.name(node(h + 1)) and out.name(j) == out.name(node(h))
        if not two:
            fills.append(v)
            for k in gaps:
                q, i, j = cyc[k][1], cyc[k][0][-1], node(k + 1)
                if i == j:                       # every line of the strip ends in one point
                    ring[v, q] = [i] * (segs + 1)
                    continue
                if v in s.towers and q in s.towers[v].base:
                    x = 0 if q == s.towers[v].base[0] else -1
                    ids = [row[x][0] for row in off.towers[v]]
                    if length(sub(off.nodes[i][0], ids[0])) > length(sub(off.nodes[i][0], ids[-1])):
                        ids.reverse()
                    ring[v, q] = [i] + [out.point(p) for p in ids[1:-1]] + [j]
                    continue
                ring[v, q] = shared(i, j)
            continue
        q0, q1 = cyc[g][1], cyc[h][1]
        if len(points[frozenset((i, j))]) > 1 or s.soft and max(len(used[i]), len(used[j])) > 1:
            ring[v, q0] = shared(i, j)
            ring[v, q1] = ring[v, q0][::-1]
            continue
        (p0, n0), (p1, n1) = off.nodes[i], off.nodes[j]
        if m > 2:                                # the mean of the faces on each side of the cut
            n0, n1 = (unit(tuple(sum(off.nodes[node(k)][1][x] for k in run) for x in range(3)))
                      for run in (range(h + 1 - m, g + 1), range(g + 1, h + 1)))
        sides = [(unit(sub(s.co[q0], s.co[v])), s.facets[s.side[v, q0]].n, s.facets[s.side[q0, v]].n),
                 (unit(sub(s.co[q1], s.co[v])), s.facets[s.side[q1, v]].n, s.facets[s.side[v, q1]].n)]
        ids = [i]
        for x in range(1, segs):
            p = _mitre_point(p0, p1, s.co[v], sides, x / segs)
            ids.append(out.point(p or arc_point(p0, p1, n0, n1, x / segs)))
        ids.append(j)
        ring[v, q0], ring[v, q1] = ids, ids[::-1]
    for a, b in sorted(s.cuts):
        # both rings from the sheet that walks `a` to `b` to the other one
        ra, rb = ring[a, b], ring[b, a][::-1]
        low = off.over.get((a, b), [])
        high = off.over.get((b, a), [])
        rows = []
        ra, rb, low, high = ([out.name(v) for v in c] for c in (ra, rb, low, high))
        for k in range(segs):
            near = [rb[k]] + (low[::-1] if k == 0 else []) + [ra[k]]
            far = [rb[k + 1]] + (high if k == segs - 1 else []) + [ra[k + 1]]
            if len(near) + len(far) == 4:
                f = out.face([ra[k + 1], rb[k + 1], rb[k], ra[k]], ("edge", (a, b)))
                rows.append([] if f is None else [(f, None)])
            else:
                rows.append(_band(out, near, far, ("edge", (a, b))))
        n0, n1 = s.facets[s.side[a, b]].n, s.facets[s.side[b, a]].n
        out.bands.append((rows, (ra, rb), n0, n1))
    for v in fills:
        cyc = cycles[v]
        if v in s.pivots:
            _pivot(out, v, ring, cyc)
            continue
        if v in s.feet:
            _foot(out, v, ring, cyc)
            continue
        if v in s.towers:
            _tower(out, v, ring, cyc)
            continue
        loop = []
        for nodes, q in cyc:
            loop += nodes[:-1] + (ring[v, q][:-1] if (v, q) in ring else nodes[-1:])
        loop = [out.name(i) for i in loop]
        whole = len(cyc) > 1 and all((v, q) in ring for _, q in cyc)
        if not whole:
            loop = [i for i, before in zip(loop, loop[-1:] + loop[:-1]) if i != before]
        loop.reverse()
        if len(loop) < 3:
            continue
        if any(len(nodes) > 1 for nodes, _ in cyc):  # the flat end of the cut
            n = unit(_newell([out.co[i] for i in loop]))
            x, y = _axes(n)
            if _simple([[(dot(out.co[i], x), dot(out.co[i], y)) for i in loop]]):
                out.face(loop, ("corner", v))
                continue
        tips = [(out.co[out.name(nodes[0])], off.nodes[nodes[0]][1]) for nodes, _ in cyc]
        if whole:
            _corner(out, v, loop, tips, w)
        else:
            _cap(out, v, loop, tips, w)


def _normals(out, start, arcs, side):
    """Put down the normals of the faces from `start` on, which lie between two arcs with their centres.
    `side` is 1 where the ball is in the solid and -1 where it is outside. A `bevel` has the chord of
    the arc, and the way out is the same along it (`ball.rs::normals`)."""
    arcs = [([out.name(i) for i in arc], o) for arc, o in arcs]

    def way(arc, x, o):
        p = out.co[x] if out.segs > 1 else muls(add(out.co[arc[0]], out.co[arc[1]]), 0.5)
        return muls(unit(sub(p, o)), side)

    def at(v):
        on = next((a for a in arcs if v in a[0]), None)
        if on is not None:
            return way(on[0], v, on[1])
        # a point of the outline between the two arcs takes the mean
        return unit(add(*(way(arc, v if out.segs > 1 else arc[0], o) for arc, o in arcs)))
    for i in range(start, len(out.idx)):
        out.known[i] = [at(v) for v in out.idx[i]]


def _tower(out, v, ring, cyc):
    """The surface of a `Tower`: a grid between its two creases, its edge and the arc on its base."""
    off, segs, (a, _, b) = out.off, out.segs, out.s.towers[v].base
    rows = off.towers[v]

    def ring_from(q, x):
        got = ring[v, q]
        far = [length(sub(out.co[got[k]], x)) for k in (0, -1)]
        return got if far[0] < far[1] else got[::-1]
    base = next(c for c, _ in cyc if c[0] == off.at[a, v])
    if len(base) != segs + 1:
        raise NoFit
    edge = next(q for _, q in cyc if q not in (a, b))
    one, two = ring_from(a, rows[0][0][0]), ring_from(b, rows[0][-1][0])
    grid = [ring_from(edge, rows[0][0][0])]
    for k in range(1, segs):
        grid.append([one[k]] + [out.point(p) for p, _ in rows[k][1:-1]] + [two[k]])
    grid.append(base)
    for k in range(segs):
        for x in range(segs):
            at = ((k, x), (k, x + 1), (k + 1, x + 1), (k + 1, x))
            loop = [grid[i][j] for i, j in at]
            way = {out.name(grid[i][j]): rows[i][j][1] for i, j in at}
            f = out.face(loop, ("corner", v))
            if f is not None:
                out.known[f] = [way[i] for i in out.idx[f]]


def _foot(out, v, ring, cyc):
    """The surface of a `Foot`: an arc from the base to the fill for each step of the ring of the
    crease."""
    s, off, segs, foot = out.s, out.off, out.segs, out.s.feet[v]
    base = next(c for c, _ in cyc if c[0] == off.at[foot.base[0], v])
    got = ring[v, foot.crease]                   # from the wall beside the first edge of the base
    if length(sub(out.co[got[0]], off.feet[v][0][2])) > length(sub(out.co[got[-1]], off.feet[v][0][2])):
        got = got[::-1]
    if len(base) != segs + 1:
        raise NoFit
    last = None
    for k, (_, m, z) in enumerate(off.feet[v]):
        if k in (0, segs):
            now = ring[v, foot.base[0] if k == 0 else foot.base[2]]
            now = now if out.name(now[0]) == out.name(base[k]) else now[::-1]
        else:
            p, q = out.co[base[k]], out.co[got[k]]
            now = [base[k]] + [out.point(arc_point(p, q, foot.n, unit(sub(z, m)), x / segs))
                               for x in range(1, segs)] + [got[k]]
        if last is not None:
            start, (old, o) = len(out.idx), last
            for x in range(segs):
                out.face([old[x], old[x + 1], now[x + 1], now[x]], ("corner", v))
            _normals(out, start, ((old, o), (now, m)), 1.0)
        last = now, m


def _pivot(out, v, ring, cyc):
    """The surface of a `Pivot`: for each place of the ball an arc of the fill and an arc of the
    round, and a strip between each two."""
    s, off, segs, what, pivot = out.s, out.off, out.segs, ("corner", v), out.s.pivots[v]

    def nodes(corner, first):
        got = next(c for c, _ in cyc if c[0] == off.at[corner[0], v])
        return got if corner[0] == first else got[::-1]

    def line(q, node):
        """The ring of the edge from `v` to `q`, from the node `node` on."""
        got = ring[v, q]
        if out.name(got[0]) != out.name(node):
            got = got[::-1]
        if out.name(got[0]) != out.name(node):
            raise NoFit
        return got
    up, rim = nodes(pivot.wall, pivot.up), nodes(pivot.side, pivot.rim)
    places, rows = off.pivots[v], []

    def near(ids, x, low):
        return min(range(low, len(ids)), key=lambda k: length(sub(off.nodes[ids[k]][0], x)))
    a = b = 0
    for k, ((x, n, _), (y, m, _), c, d, mid) in enumerate(places):
        if k == 0:
            floor = off.at[pivot.floor[0], v]
            fill = line(pivot.up, up[0])
            if out.name(fill[-1]) != out.name(floor):
                raise NoFit
            round_ = line(pivot.rim, floor)
        elif k + 1 == len(places):
            a, b = len(up) - 1, len(rim) - 1
            fill = line(pivot.crease, up[-1])
            round_ = [fill[-1]] * (segs + 1)
        else:
            a, b = near(up, x, a), near(rim, y, b)
            to = unit(sub(c, mid))
            p, q, z = off.nodes[up[a]][0], off.nodes[rim[b]][0], out.point(mid)
            fill = [up[a]] + [out.point(arc_point(p, mid, n, to, t / segs)) for t in range(1, segs)] + [z]
            round_ = [z] + [out.point(arc_point(mid, q, to, m, t / segs)) for t in range(1, segs)] + [rim[b]]
        rows.append((a, b, fill, round_, c, d))
    # `v` is on the left of the way of the wall from the sharp edge to the crease, or on its right
    turned = pivot.wall[0] != pivot.up

    def strip(p, q, on, toward):
        """The faces between two arcs. `on` holds the points of the outline between their ends."""
        p, q = [out.name(i) for i in p], [out.name(i) for i in q]
        for x in range(segs):
            one, two = [p[x]] + on.get(x, []) + [q[x]], [p[x + 1]] + on.get(~x, []) + [q[x + 1]]
            if len(one) + len(two) > 4:
                for f, _ in _band(out, one[::-1], two[::-1], what) if not turned else \
                        _band(out, one, two, what):
                    pass
                continue
            quad = [one[0], two[0], two[1], one[1]] if not turned else [one[0], one[1], two[1], two[0]]
            at = toward((x + 0.5) / segs)

            def looks(halves):
                got = 1.0
                for t in halves:
                    ps = [out.co[i] for i in t]
                    n = _newell(ps)
                    if length(n) > 1e-12 * s.size ** 2:
                        got = min(got, dot(unit(n), at(_mean(ps))))
                return got
            i, j, k, l = quad
            for t in max(((i, j, k), (i, k, l)), ((i, j, l), (j, k, l)), key=looks):
                out.face(t, what)
    for (a, b, f, g, c, d), (a1, b1, f1, g1, c1, d1) in zip(rows, rows[1:]):
        ends = c, d
        c, d, start = muls(add(c, c1), 0.5), muls(add(d, d1), 0.5), len(out.idx)
        strip(f, f1, {0: [out.name(i) for i in up[a + 1:a1]]}, lambda t: lambda x: unit(sub(c, x)))
        _normals(out, start, ((f, ends[0]), (f1, c1)), -1.0)
        start = len(out.idx)
        strip(g, g1, {~(segs - 1): [out.name(i) for i in rim[b + 1:b1]]},
              lambda t: lambda x: unit(sub(x, d)))
        _normals(out, start, ((g, ends[1]), (g1, d1)), 1.0)


def _ball(out, pts, tips, w):
    """The centre of the ball that all `pts` lie on, or None (`bevel.rs::emit_round_corner`)."""
    def fits(c):
        return c is not None and all(abs(length(sub(p, c)) - w) <= 0.02 * w for p in pts)
    c = _incentre([(m, dot(m, p)) for p, m in tips], w)
    if not fits(c):
        c = _sphere_fit(pts)
    if not fits(c):
        return None
    dirs, apex = [unit(sub(p, c)) for p in pts], (0.0, 0.0, 0.0)
    for d in dirs:
        apex = add(apex, d)
    apex = unit(apex)
    return (c, dirs, apex) if all(dot(d, apex) > 0.1 for d in dirs) else None


def _cap(out, v, loop, tips, w):
    """The fill of a corner where some edges stay sharp: rings of a ball, or a fan from the middle
    point of `loop`."""
    what, pts = ("corner", v), [out.co[i] for i in loop]
    if out.segs == 1:
        out.face(loop, what)
        return
    got, last = _ball(out, pts, tips, w), loop
    if got is not None:
        c, dirs, apex = got
        rings = (out.segs + 1) // 2
        for x in range(1, rings):
            t = x / rings
            now = [out.point(add(c, muls(unit(add(muls(d, 1.0 - t), muls(apex, t))), w)))
                   for d in dirs]
            for a, b, p, q in zip(last, last[1:] + last[:1], now[1:] + now[:1], now):
                out.face([a, b, p, q], what)
            last = now
        tip = out.point(add(c, muls(apex, w)))
    else:
        tip = out.point(_mean(pts))
    for a, b in zip(last, last[1:] + last[:1]):
        out.face([tip, a, b], what)


def _corner(out, v, loop, tips, w):
    """`bevel.rs::emit_round_corner`. `tips` goes round the corner the other way than `loop`."""
    segs, what = out.segs, ("corner", v)
    if segs == 1:
        out.face(loop, what)
        return
    # the arc after each corner point: `loop` starts one step past the last arc
    n = len(tips)
    loop = loop[-1:] + loop[:-1]
    tips = tips[:1] + tips[:0:-1]
    pts = [out.co[i] for i in loop]
    got, ball = _ball(out, pts, tips, w), None
    if got is not None:
        c, dirs, apex = got
        ball = _ball_patch(dirs, apex, segs)
    if ball is None:
        at = _Patch(tips, out.s.co[v], segs).at
    else:
        def at(i, x, y):
            return add(c, muls(ball(i, x, y), w))
    m, half, even, ids, apex_at = segs // 2, segs / 2.0, segs % 2 == 0, {}, None
    for i in range(n):
        for j in range(m + 1):
            for k in range(m + 1):
                if j == 0:
                    x = loop[i * segs + k]
                elif k == 0:
                    x = loop[i * segs - j]
                elif apex_at is not None and j == m and k == m:
                    x = apex_at
                elif even and j == m and i > 0:
                    x = ids[i - 1, k, m]
                elif even and k == m and i == n - 1:
                    x = ids[0, m, j]
                else:
                    x = out.point(at(i, k / half, j / half))
                if even and j == m and k == m:
                    apex_at = x
                ids[i, j, k] = x

    def quad(a, b, c, d):
        def long(p, q):
            return length(sub(out.co[p], out.co[q]))
        if long(b, d) < long(a, c) * (1.0 - 1e-9):
            a, b, c, d = b, c, d, a
        out.face([a, b, c], what)
        out.face([a, c, d], what)
    for i in range(n):
        for j in range(m):
            for k in range(m):
                quad(ids[i, j, k], ids[i, j, k + 1], ids[i, j + 1, k + 1], ids[i, j + 1, k])
            if not even:
                h = (i + 1) % n
                quad(ids[i, j, m], ids[h, m, j], ids[h, m, j + 1], ids[i, j + 1, m])
    if not even:
        out.face([ids[i, m, m] for i in range(n)], what)
