"""`sweep(p, corner: pivot)`: at a corner of the rail the profile stops and turns in its place
(op-sem §3.6). Pure Python, no bpy. `rust/aitna-core/src/pivot_law.rs` is the twin.

The axis of the turn goes through the corner, normal to the two legs. So the solid is the union of

- a tube for each LEG, the part of the rail between two corners, with a square end at each corner;
- a WEDGE for each corner: the part of the profile outside the axis, turned from the end of one leg
  to the start of the next. The part inside the axis turns into the legs. It gets a wedge of its own
  only where the legs do not hold it (`_holds_inside`).

A leg and its wedge share points, and no two of their points are almost equal, so that the union has
no thin sheet between them. For that the outline has a point where an axis crosses it (`_cut_outline`).
"""
from __future__ import annotations

import math
from dataclasses import dataclass

from . import fmath
from . import sweep_law as _law
from .frame_law import SMOOTH_SIN, _cross, _dot, _len, _sub, _unit, rotate

STEP = math.tau / 48      # the largest turn between two sections of a wedge
_NOISE = 1e-14            # a coordinate less than this part of the largest one is 0
_TOL = 1e-9               # a point nearer to the axis than this part of the profile lies on it


@dataclass
class Piece:
    """A tube: the points, and the walls in the steps of the tube (`realize._covered`)."""
    pts: list
    walls: list    # `(ids, normals or None, the row and the outline point of each corner)`
    upto: list     # the count of walls up to the end of each step
    caps: list     # the triangles of each section, None where it is one point
    fold: tuple    # `(poses, rings)` of a leg, for `sweep_law.folds`


@dataclass
class _Corner:
    at: tuple
    before: tuple       # the direction of the rail before the corner
    after: tuple
    axis: tuple
    turn: float
    frames: tuple       # the square frame before the corner and the one after it
    row: tuple          # the row of the law at the end of the leg before the corner
    out: list = None    # the distance of each point of the outline outside the axis; 0.0 is ON it
    tris: list = None   # the triangles of the section, each one on one side of the axis
    first: list = None  # the points of the section before the turn, with the ones that cut `tris`
    last: list = None   # and after it. A point on the axis is the same one in both


def _mix(a, b, t):
    return tuple(p + (q - p) * t for p, q in zip(a, b))


def _square(pose, t):
    """The frame of a miter, slid along the leg with the direction `t` to the section square to it."""
    P, u, v = pose
    return (P, *(tuple(p - q * _dot(w, t) for p, q in zip(w, t)) for w in (u, v)))


def _split(tris, p, q, m):
    """`tris` with the point `m` on the edge between `p` and `q`."""
    out = []
    for t in tris:
        i = next((i for i in range(3) if {t[i], t[(i + 1) % 3]} == {p, q}), None)
        if i is None:
            out.append(t)
        else:
            a, b, c = t[i], t[(i + 1) % 3], t[(i + 2) % 3]
            out += [(a, m, c), (m, b, c)]
    return out


def _distances(corner, verts):
    """The distance of each point outside the axis of `corner`, and 0.0 for a point on the axis."""
    (_, u, v), row = corner.frames[0], corner.row
    inside = _cross(corner.axis, corner.before)
    x, y = _dot(u, inside), _dot(v, inside)
    at = [_law.spin(row[3], row[1] * a, row[2] * b) for a, b in verts]
    tol = _TOL * max(math.hypot(*p) for p in at)
    out = [0.0 - (a * x + b * y) for a, b in at]
    return [d if abs(d) > tol else 0.0 for d in out]


def _cut_outline(d, verts, loops, sides, tris):
    """The section with a point where the axis crosses the outline."""
    out, new_sides = [], []
    for li, (loop, wraps) in enumerate(loops):
        ids, steps = [], []
        for k, p in enumerate(loop):
            q = loop[(k + 1) % len(loop)]
            own = [sides[li][k]] if li < len(sides) else []
            ids.append(p)
            if d[p] * d[q] < 0.0:
                t, m = d[p] / (d[p] - d[q]), len(verts)
                verts = verts + [_mix(verts[p], verts[q], t)]
                tris = _split(tris, p, q, m)
                ids.append(m)
                own = [s for a, b in own for s in ((a, _mix(a, b, t)), (_mix(a, b, t), b))]
            steps += own
        out.append((ids, wraps))
        new_sides.append(steps)
    return verts, out, new_sides if sides else sides, tris


def _corner(row, pose, t0, t1):
    axis = _cross(t0, t1)
    n = _len(axis)
    if n < SMOOTH_SIN and _dot(t0, t1) < 0.0:
        where = ", ".join(f"{0.0 + round(c, 4):g}" for c in pose[0])
        raise ValueError(f"the rail of the `sweep` turns back on itself at ({where}), so `corner: pivot` has no "
                         f"plane to turn in. Move a point of the rail")
    return _Corner(pose[0], t0, t1, _unit(axis), fmath.atan2(n, _dot(t0, t1)),
                   (_square(pose, t0), _square(pose, t1)), row)


def _cut_inside(c, tris, first, last):
    """Cut the triangles of the section at the axis, and set the points of the two sections."""
    last = [a if d == 0.0 else b for d, a, b in zip(c.out, first, last)]
    n = len(c.out)
    while True:
        edge = next(((p, q) for t in tris for p, q in zip(t, t[1:] + t[:1])
                     if p < n and q < n and c.out[p] * c.out[q] < 0.0), None)
        if edge is None:
            break
        p, q = edge
        m = _mix(first[p], first[q], c.out[p] / (c.out[p] - c.out[q]))
        tris = _split(tris, p, q, len(first))
        first, last = first + [m], last + [m]
    c.out = c.out + [0.0] * (len(first) - n)
    c.tris, c.first, c.last = tris, first, last


def triangles(faces, verts):
    """The triangles of the faces of a section, by the rule of the mesh (`realize._face_corners`)."""
    out = []
    for f in faces:
        if len(f) == 4:
            a, b, c, d = (verts[i] for i in f)
            e = (c[0] - a[0], c[1] - a[1])
            if ((b[0] - a[0]) * e[1] - (b[1] - a[1]) * e[0]) * ((d[0] - a[0]) * e[1] - (d[1] - a[1]) * e[0]) > 0.0:
                f = (*f[1:], f[0])
        out += [(f[0], f[k], f[k + 1]) for k in range(1, len(f) - 1)]
    return out


def cut_triangles(tris, cuts):
    """`tris` with the points that `sweep_law.refine` puts on the outline."""
    for (p, q), own in cuts.items():
        for m in own:
            tris = _split(tris, p, q, m)
            p = m
    return tris


def pieces(rows, fr, frames, turns, sides, section, join, closed):
    """The legs and the wedges of a sweep, as two lists of `Piece`. `rows` are those of
    `sweep_law.merge` for the fractions `fr` of the rail, `frames` those of `frame_law.rail_frames`
    with the corners `turns`, and `section` is `(points, loops, sides of the outline, triangles)`.
    With no corner the one leg is the sweep."""
    verts, loops, outline, tris = section
    n, points, found = len(rows) - 1, len(frames) - 1, {}
    turns = {i: pair for i, *pair in turns}
    for r in range(1, n + 1):
        j = rows[r][4]
        if j is not None and j % points in turns:
            found[r] = _corner(rows[r], frames[j], *turns[j % points])
    for c in found.values():
        verts, loops, outline, tris = _cut_outline(_distances(c, verts), verts, loops, outline, tris)
    for r, c in found.items():
        c.out = _distances(c, verts)
        _cut_inside(c, tris, _law.ring(c.row, c.frames[0], verts), _law.ring(rows[r % n], c.frames[1], verts))
    smooth = _law.smooth_rows(rows, sides, join, closed)
    cuts = sorted({0, n, *found})
    legs = []
    for a, b in zip(cuts, cuts[1:]):
        ends = found.get(a or n) if a or closed else None, found.get(b)
        own = list(frames)
        if ends[0]:
            own[rows[a][4]] = ends[0].frames[1]
        if ends[1]:
            own[rows[b][4]] = ends[1].frames[0]
        own = _law.poses(rows[a:b + 1], fr, own)
        rings = [_law.ring(row, f, verts) for row, f in zip(rows[a:b + 1], own)]
        if closed and b == n:
            rings[-1] = _law.ring(rows[0], own[-1], verts)
        legs.append(_leg(rows[a:b + 1], a, own, rings, ends, loops, outline, tris, [True, *smooth[a + 1:b], True]))
    wedges = []
    for r, c in found.items():
        i = cuts.index(r)
        near = legs[i - 1], legs[i % len(legs)]
        wedges.append(_wedge(c, 1.0, r, loops, outline))
        if not _holds_inside(c, near, loops, verts):
            wedges.append(_wedge(c, -1.0, r, loops, outline))
    wedges = [w for w in wedges if w]
    # Rounding puts a point of a section that lies in a plane through the origin at 1e-17 from it. Then
    # the union can keep a sheet between two pieces there, so such a coordinate is 0.
    size = max(abs(x) for one in legs for p in one.pts for x in p)
    for one in legs + wedges:
        one.pts = [tuple(0.0 if abs(x) < _NOISE * size else x for x in p) for p in one.pts]
    return legs, wedges, loops


def _leg(rows, at, poses, rings, ends, loops, outline, tris, smooth):
    """The tube of the part of the rail with the sections `rings`, from the row `at` on."""
    n, count = len(rows) - 1, len(rings[0])
    if ends[0]:
        rings[0] = ends[0].last[:count]
    if ends[1]:
        rings[n] = ends[1].first[:count]
    full = [*rings]
    if ends[0]:
        full[0] = ends[0].last
    if ends[1]:
        full[n] = ends[1].first
    tip = [r[1] == 0 for r in rows]
    pts, ids = [], []
    for ring, one in zip(full, tip):
        ids.append([len(pts) + (0 if one else p) for p in range(len(ring))])
        pts += ring[:1] if one else ring
    wall = _law.Wall(rows, rings, smooth, None)

    def normal(r, end, p, t):
        x, y = _law.tangent(rows, r + end, r + 1 - end, t)
        _, u, v = poses[r + end]
        return _unit(_cross(tuple(i * x + j * y for i, j in zip(u, v)), wall.along(r, end, p)))
    walls, upto = [], []
    for r in range(n):
        for li, k, p, q in _steps(loops):
            normals = None
            if li < len(outline):
                tp, tq = outline[li][k]
                normals = [normal(r, 0, p, tp), normal(r, 0, q, tq), normal(r, 1, q, tq), normal(r, 1, p, tp)]
            walls.append(_wall(ids[r], ids[r + 1], p, q, (at + r, at + r + 1), normals, tip[r], tip[r + 1]))
        upto.append(len(walls))
    own = [ends[0].tris if ends[0] else tris, *[tris] * (n - 1), ends[1].tris if ends[1] else tris]
    caps = [None if one else [tuple(i[p] for p in t) for t in ts] for one, i, ts in zip(tip, ids, own)]
    return Piece(pts, walls, upto, caps, (poses, rings))


def _steps(loops):
    return [(li, k, loop[k], loop[(k + 1) % len(loop)])
            for li, (loop, wraps) in enumerate(loops) for k in range(len(loop) if wraps else len(loop) - 1)]


def _wall(a, b, p, q, rows, normals, at_a, at_b):
    """The quad between the sections `a` and `b` over the step from `p` to `q`, or the triangle where
    the two points of a section are one (`at_a`, `at_b`)."""
    ids, where = [a[p], a[q], b[q], b[p]], [(rows[0], p), (rows[0], q), (rows[1], q), (rows[1], p)]
    drop = (0, 1) if at_a else (2, 3) if at_b else None
    if drop:
        keep, k = drop
        del ids[k], where[k]
        if normals:
            normals[keep] = tuple(x + y for x, y in zip(normals[keep], normals[k]))
            del normals[k]
    return ids, normals, where


def _wedge(c, side, r, loops, outline):
    """The part of the profile on one side of the axis, turned from the leg before the corner to the
    leg after it. None where the profile has no such part."""
    tris = [t for t in c.tris if any(side * c.out[p] > 0.0 for p in t)]
    if not tris:
        return None
    n = max(1, math.ceil(c.turn / STEP - 1e-9))
    used = sorted({p for t in tris for p in t})
    pts, ids, at = [], [], []
    for k in range(n + 1):
        a, own = c.turn * k / n, {}
        for p in used:
            if k and c.out[p] == 0.0:
                own[p] = ids[0][p]
                continue
            x = c.first[p] if k == 0 else c.last[p] if k == n else tuple(
                i + j for i, j in zip(c.at, rotate(_sub(c.first[p], c.at), c.axis, a)))
            own[p] = len(pts)
            pts.append(x)
        ids.append(own)
        at.append(a)
    _, u, v = c.frames[0]

    def normal(k, p, other, t):
        x, y = _law.tangent([c.row], 0, 0, t)
        t = rotate(tuple(i * x + j * y for i, j in zip(u, v)), c.axis, at[k])
        arm = pts[ids[k][other if c.out[p] == 0.0 else p]]
        return _unit(_cross(t, _cross(c.axis, _sub(arm, c.at))))
    walls, upto = [], []
    for k in range(n):
        for li, step, p, q in _steps(loops):
            x, y = side * c.out[p], side * c.out[q]
            if min(x, y) < 0.0 or max(x, y) == 0.0:
                continue
            a, b = ids[k], ids[k + 1]
            face, where = [a[p], a[q], b[q], b[p]], [(r, p), (r, q), (r, q), (r, p)]
            normals = None
            if li < len(outline):
                tp, tq = outline[li][step]
                normals = [normal(k, p, q, tp), normal(k, q, p, tq), normal(k + 1, q, p, tq), normal(k + 1, p, q, tp)]
            if x == 0.0 or y == 0.0:        # one point of the step is on the axis
                i = 3 if x == 0.0 else 2
                del face[i], where[i]
                if normals:
                    j = 0 if x == 0.0 else 1
                    normals[j] = tuple(i + j for i, j in zip(normals[j], normals[i]))
                    del normals[i]
            walls.append((face, normals, where))
        upto.append(len(walls))
    caps = [[tuple(i[p] for p in t) for t in tris] for i in ids]
    return Piece(pts, walls, upto, caps, None)


def _holds_inside(c, legs, loops, verts):
    """Do the two legs hold the part of the profile inside the axis while it turns? They do where the
    legs are straight and long enough beside the corner, and each line of the section across the axis
    goes from it to the outline with no gap."""
    reach = max(0.0 - d for d in c.out)
    if reach <= 0.0:
        return True
    for leg, i, j, t in ((legs[0], -1, -2, c.before), (legs[1], 0, 1, c.after)):
        (poses, rings) = leg.fold
        step = tuple(abs(x) for x in _sub(poses[j][0], poses[i][0]))
        if _len(step) < reach or any(
                _len(_cross(_sub(b, a), t)) > _TOL * _len(step) for a, b in zip(rings[i], rings[j])):
            return False
    up = [_dot(_sub(p, c.at), c.axis) for p in c.first[:len(verts)]]
    signs = {(li, up[q] > up[p]) for li, _, p, q in _steps(loops)
             if max(c.out[p], c.out[q]) <= 0.0 and min(c.out[p], c.out[q]) < 0.0
             and abs(up[q] - up[p]) > _TOL * reach}
    return len(signs) == 1
