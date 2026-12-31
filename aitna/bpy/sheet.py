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


def whole_seams(co, idx, cut, patches):
    """`cut` with the rest of each seam that has an edge in it (AF-482, `bevel/seam.rs`).

    A seam is a chain of edges between the same two walls. A wall is a flat face, or the facets
    that one smooth surface goes over. The seam of two curved bodies can go through 40° on its
    way, and a cut would then end in the middle of a wall."""
    ends = {}
    for v in (v for e in cut for v in e):
        ends[v] = ends.get(v, 0) + 1
    if not patches or 1 not in ends.values():
        return cut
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
    taken = {_root(chain, k) for k, e in enumerate(seams) if e in cut}
    return cut | {e for k, e in enumerate(seams) if _root(chain, k) in taken}


class Sheets:
    """The faces of the shape: which facets are one sheet (`sheet.rs::join`).

    `chosen` holds the edges to cut."""

    def __init__(self, co, idx, chosen):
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
        if any(len(c) == 2 for c in rim.values()):
            raise NoFit                          # where a cut ends, the old rule holds
        self.tips = sorted({v for e in self.side for v in e if v not in rim})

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
        if best[0] < -1e-6:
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

    def tips_left(self, stay, lines):
        """The points inside a sheet that the cut does not take away. A line between two points
        goes over the new outline an odd number of times when it goes from what is left to what is
        away. Each point of an outline is away, but for those of `stay`."""
        near = {}
        for f in self.facets.values():
            for a, b in f.inner:
                near.setdefault(a, []).append((b, len(lines.get(_key(a, b), ())) % 2 == 1))
        tips = set(self.tips)
        left = {v: v in stay for v in near if v not in tips}
        now = sorted(left)
        while now:
            v = now.pop()
            for q, odd in near.get(v, ()):
                if q not in left:
                    left[q] = left[v] ^ odd
                    now.append(q)
                elif left[q] != left[v] ^ odd:
                    raise NoFit
        return [v for v in self.tips if left.get(v, True)]


class _Side:
    """One edge of an outline: it moves inward by `w`."""

    def __init__(self, e, facet, a, d, w, onward):
        self.e, self.facet, self.a, self.d, self.w, self.next = e, facet, a, d, w, onward
        self.smooth = [False, False]


class Offset:
    """The new outlines of the sheets `s` for a cut of width `w` (`sheet.rs::offset`).

    `nodes` holds `[point, normal]`, `at` the node at the end of each edge of the old outlines, `over` the
    nodes where the new outline goes over a line between two facets, and `faces` the pieces
    of each facet that are left, as `(facet, [outline, holes…])`."""

    def __init__(self, s, w):
        self.s, self.w = s, w
        self.nodes, self.at, self.over, self.faces = [], {}, {}, []
        self.pieces, self.lines, self.stay = {}, {}, []
        self.lim = None
        for sheet in sorted(s.loops):
            for loop in s.loops[sheet]:
                self._outline(sheet, loop)
        if self.lim is not None:
            raise Narrow(*self.lim)
        self._facets()

    def _outline(self, sheet, loop):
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
                               w if _key(*e) in s.cuts else 0.0, onward))
        for k in range(l):
            p, q = sides[k], sides[(k + 1) % l]
            if _dot2(p.d, p.next.way(q.d)) > math.cos(ANGLE_LIMIT):
                p.smooth[1] = q.smooth[0] = True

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
        live = list(range(l))
        while True:
            # the side that vanishes first, and the part of the width where it does
            m, first = len(live), None
            for x in range(m):
                hij = live[x - 1], live[x], live[(x + 1) % m]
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
            side = sides[live[first[1]]]
            if side.smooth == [False, False] or m <= 3:
                if self.lim is None or w * first[0] < self.lim[0]:
                    self.lim = w * first[0], s.co[side.e[0]], s.co[side.e[1]]
                break
            del live[first[1]]
        if self.lim is not None:
            return
        m, corner = len(live), []
        for x in range(m):                       # the new corner at the END of `live[x]`
            i, j, k = live[x], live[(x + 1) % m], live[x]
            node = len(self.nodes)
            while True:
                self.at[sides[k].e] = node
                k = (k + 1) % l
                if k == j:
                    break
            corner.append(node)
            self.nodes.append(None)
            if sides[i].w == 0.0 and sides[j].w == 0.0:
                v, n = sides[i].e[1], (0.0, 0.0, 0.0)
                for f, _ in s.round(sides[i].e):
                    n = add(n, s.facets[f].n)
                self.nodes[node] = s.co[v], unit(n)
                self.stay.append((v, node))
        starts, ends, overs = [], [], []         # the facet of the first and the last step of a side
        for x in range(m):
            h, i, j = live[x - 1], live[x], live[(x + 1) % m]
            side, at = sides[i], corner[x - 1]
            start, end = ahead(h, i).back().point(meet(h, i, 1.0)), meet(i, j, 1.0)
            f, frame, on = side.facet, Turn(), None
            if side.w != 0.0:
                f, frame, on = s.reach(sides[i - 1].e, side.a, start, eps)
            if self.nodes[at] is None:
                n = s.facets[f].n
                if on is not None:
                    n = unit(add(n, s.facets[s.side[on[1], on[0]]].n))
                self.nodes[at] = s.facets[f].solid(frame.back().point(start)), n
            way = _sub2(end, start)
            far = math.hypot(*way)
            d, came = (way[0] / far, way[1] / far), None
            if on is not None:                   # the facet that the side goes into
                came = _key(*on)
                a, b = (s.facets[f].flat(s.co[v]) for v in on)
                run = frame.way(_sub2(b, a))
                into = _cross2(run, d) / math.hypot(*run)
                if into < -1e-9 or abs(into) <= 1e-9 and _dot2(run, d) < 0.0:
                    f, frame = s.pass_over(f, frame, on)
            starts.append((f, on))
            done, over = 0.0, []
            while (hit := s.leave(f, frame, start, d, done, came, eps)) and hit[0] < far - eps:
                done, e = hit
                p = s.facets[f].solid(frame.back().point(_along(start, d, done)))
                if _key(*e) not in s.smooth:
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
            if on is not None and f != g and f in (s.side[on], s.side[on[1], on[0]]):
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
            if over:
                self.over[sides[live[x]].e] = over

    def _facets(self):
        """Cut the new outlines at the lines between the facets."""
        s = self.s
        for v in s.tips_left({v for v, _ in self.stay}, self.lines):
            self.stay.append((v, len(self.nodes)))
            self.nodes.append((s.co[v], (0.0, 0.0, 0.0)))
        stay = dict(self.stay)
        for f in s.facets.values():
            for e in f.inner:
                line = self.lines.setdefault(_key(*e), []) if e[0] in stay else ()
                if e[0] in stay and stay[e[0]] not in line:
                    line.append(stay[e[0]])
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
    `("corner", old point)`. `bands` holds the strips for `shade.bevel_field`."""

    def __init__(self, s, off, segs):
        self.s, self.off, self.segs = s, off, segs
        self.co, self.idx = [p for p, _ in off.nodes], []
        self.made, self.bands = [], []

    def face(self, loop, what):
        loop = [v for v, before in zip(loop, loop[-1:] + loop[:-1]) if v != before]
        if len(loop) > 2:
            self.idx.append(tuple(loop))
            self.made.append(what)
            return len(self.idx) - 1

    def point(self, p):
        self.co.append(p)
        return len(self.co) - 1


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


def widest(s, w, search):
    """`(offset, limit)` of the sheets `s` at the width `w`, or at the largest width below it that
    fits (`sheet.rs::widest`). The limit is None at the whole width, else `(width, the ends of the
    edge that vanishes, or the one point of a wall that has no room)`. `search` says to look for a
    smaller width when no edge gives it."""
    low, wide = None, w
    for _ in range(2):
        try:
            return Offset(s, wide), low
        except Narrow as e:
            lim, a, b = e.args
            low, wide = (lim, (a, b)), lim * (1.0 - 1e-4)
        except (NoFit, Through):
            break
    if not search:
        raise NoFit
    # steps down to 1 % of the width, and then half steps back up
    lo, hi, best, at = wide, wide, None, None
    for k in range(40):
        if best is None:
            x = 0.8 * hi
            if x < 0.01 * w:
                raise NoFit
        elif k > 30 or hi - lo < 1e-3 * hi:
            break
        else:
            x = 0.5 * (lo + hi)
        try:
            best, lo = Offset(s, x), x
        except NoFit:
            hi = x
        except Through as e:
            hi, at = x, (e.args[0], e.args[0])
        except Narrow as e:
            hi, at = x, e.args[1:]
    if best is None:
        raise NoFit
    return best, (lo, at)


def cut(co, idx, chosen, width, segs, tessellate, patches=(), search=False):
    """The mesh `(co, idx)` with a cut of `width` on the edges `chosen` (pairs of points). When
    `chosen` is None, the cut takes each edge that turns by more than 40°, and the rest of its seam
    in the normal field `patches`. Return the `Cut`, and None or `(built width, place, edge length)`
    where the solid has no room for the whole width. Raise `NoFit` when the new outline does not
    fit. `tessellate` fills a face with holes."""
    idx = flip_needles(co, idx)
    if chosen is None:
        chosen = whole_seams(co, idx, sharp(co, idx), patches)
    s, narrow, w = Sheets(co, idx, chosen), None, width
    if not s.cuts:
        raise NoFit
    off, low = widest(s, w, search)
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
    return out, narrow


def _dress(out, w):
    """The strip of each cut edge and the fill of each corner (`bevel.rs::cut`, the rings)."""
    s, off, segs = out.s, out.off, out.segs
    ring, round_v = {}, {}
    for loops in s.loops.values():
        for loop in loops:
            for k, v in enumerate(loop):
                a, b = loop[k - 1], loop[(k + 1) % len(loop)]
                if _key(v, b) in s.cuts:
                    round_v.setdefault(v, {})[a] = off.at[a, v], b  # its new corner between `a` and `b`

    cycles = {}
    for v in sorted(round_v):
        steps = round_v[v]
        first = at = min(steps)
        cyc = []
        while True:
            node, at = steps[at]
            cyc.append((node, at))               # a new corner, and the edge that leaves `v` from it
            if at == first:
                break
            if len(cyc) > len(steps):
                raise NoFit
        if len(cyc) != len(steps):
            raise NoFit                          # two corners of the solid at one point
        cycles[v] = cyc
    fills = []
    for v, cyc in cycles.items():
        if len(cyc) != 2:
            fills.append(v)
            for k, (i, q) in enumerate(cyc):
                j = cyc[(k + 1) % len(cyc)][0]
                (p0, n0), (p1, n1) = off.nodes[i], off.nodes[j]
                ring[v, q] = [i] + [out.point(arc_point(p0, p1, n0, n1, x / segs))
                                    for x in range(1, segs)] + [j]
            continue
        (i, q0), (j, q1) = cyc
        (p0, n0), (p1, n1) = off.nodes[i], off.nodes[j]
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
        loop = []
        for _, q in cyc:
            loop += ring[v, q][:-1]
        loop.reverse()
        tips = [(out.co[i], off.nodes[i][1]) for i, _ in cyc]
        _corner(out, v, loop, tips, w)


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
    planes = [(m, dot(m, p)) for p, m in tips]

    def fits(c):
        return c is not None and all(abs(length(sub(p, c)) - w) <= 0.02 * w for p in pts)
    c = _incentre(planes, w)
    if not fits(c):
        c = _sphere_fit(pts)
    ball = None
    if fits(c):
        dirs = [unit(sub(p, c)) for p in pts]
        apex = (0.0, 0.0, 0.0)
        for d in dirs:
            apex = add(apex, d)
        apex = unit(apex)
        if all(dot(d, apex) > 0.1 for d in dirs):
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
