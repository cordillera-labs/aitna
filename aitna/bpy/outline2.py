"""The shape of a charted mark: any flat region, as closed loops (op-sem §3.9).

A mark takes the value that an author can also `extrude`: a flat region in the plane
`z = 0`. This module reads that value and gives the ONE form that every consumer of a mark
reads:

  * `("disc", {"r"})` and `("quad", {"w", "h"})` keep their own exact forms;
  * every other region is `("region", {"loops", "coarse", "hw", "hh"})`. `loops` are closed
    polygons in the frame of the footprint. A point is in the region when a ray from it
    crosses the loops an odd number of times, so a hole is one more loop. An outer loop runs
    counter-clockwise and a hole runs clockwise.

A region is a tree of `∪`, `∩` and `∖` over contours that have an exact outline
(`loft.section`). `arrange.region_loops` cuts all contours at their crossings and keeps the
edges with the region on ONE side only. So two shapes that share an edge have no line
between them, and the distance to `loops` is the distance to the real boundary.

Rust twin: `rust/aitna-core/src/outline2.rs`. Both kernels do the same arithmetic in the
same order: the loops of a decal are on the wire.
"""
from __future__ import annotations
import math
from .. import fmath
from . import arrange as _arrange
from . import curve as _curve
from . import geo as G
from . import hull as _hull
from . import loft as _loft

TAU = 2 * math.pi
FINE = 192                  # the steps of a whole turn in the outline of a decal
COARSE = 48                 # and in a relief: the count of `realize`'s disc

NO_OUTLINE = ("E-CAP: a mark needs a flat region with an exact outline: a `disc`, `quad`, "
              "`ngon`, `polygon`, `annulus`, `sector` or `fill`, moved, turned, scaled or "
              "rounded, or a `∪`, `∩`, `∖` or a group of these (§3.9)")
OFF_PLANE = ("E-CAP: the shape of a mark lies in the plane z = 0, and `on <face>` puts that "
             "plane on the face. Turn it with `rotz`, and move it in x and y only (§3.9)")
EMPTY = "E-CAP: the shape of this mark is empty, so there is nothing to put on the face (§3.9)"


def _f64(mat):
    """The f64 matrix of `mat`. The exact chain of a matrix stays out of an outline, so both
    kernels multiply the same floats."""
    return G.Mat4(list(mat.m))


def _steps(pc, n):
    """The steps of one piece when a whole turn has `n`."""
    if isinstance(pc, G.Arc):
        return max(1, math.ceil(n * abs(pc.a1 - pc.a0) / TAU - 1e-9))
    return _curve.canonical_steps(pc) * (1 if isinstance(pc, G.Line) else n // COARSE)


def _contours(geo, mat, n, out):
    """Append the contours of `geo` to `out`. Returns the tree of the region over them:
    an index, or `(op, tree, tree, …)`."""
    if isinstance(geo, G.Xf):
        return _contours(geo.child, mat @ _f64(geo.mat), n, out)
    if isinstance(geo, G.Op):
        return (geo.op, _contours(geo.a, mat, n, out), _contours(geo.b, mat, n, out))
    if isinstance(geo, G.Group) or isinstance(geo, G.Weld) and geo.fillet == 0:
        return ("union",) + tuple(_contours(g, mat, n, out) for g in geo.items)
    if isinstance(geo, G.Prim) and geo.kind == "annulus":
        rims = [G.Prim("disc", {"r": geo.params[k]}) for k in ("outer", "inner")]
        return ("diff",) + tuple(_contours(g, mat, n, out) for g in rims)
    if isinstance(geo, G.Hull):
        pts = _hull.flat_points(geo)
        if pts is None or _hull.span(pts)[0] != 2:
            raise ValueError(NO_OUTLINE)
        _, size, up = _hull.span(pts)
        pts = [mat.xform_point(p) for p in _hull.outline(pts, up, size)]
    else:
        got = _loft.section(geo)
        if isinstance(got, str):
            raise ValueError(NO_OUTLINE)
        pieces = _curve.transform_pieces(got[0], mat @ got[1])
        pts = _curve.sample_pieces(pieces, [_steps(pc, n) for pc in pieces])
        pts = [p for i, p in enumerate(pts[:-1]) if i == 0 or p != pts[i - 1]]
    size = max(max(abs(p[0]), abs(p[1])) for p in pts)
    if any(abs(p[2]) > 1e-6 * max(size, 1e-9) for p in pts):
        raise ValueError(OFF_PLANE)
    out.append([(p[0], p[1]) for p in pts])
    return len(out) - 1


def _holds(tree, inside):
    """Is a cell in the region of `tree`? `inside` is the set of the contours that hold it."""
    if isinstance(tree, int):
        return tree in inside
    op, first, rest = tree[0], tree[1:2], tree[2:]
    if op == "union":
        return any(_holds(t, inside) for t in tree[1:])
    if op == "intersect":
        return all(_holds(t, inside) for t in tree[1:])
    return _holds(first[0], inside) and not any(_holds(t, inside) for t in rest)


def loops(geo, n):
    """The closed loops of the flat region `geo`, with `n` steps for a whole turn."""
    contours = []
    tree = _contours(geo, _f64(G.Mat4()), n, contours)
    if len(contours) == 1:
        c = contours[0]
        return [c if _arrange._shoelace(c) >= 0.0 else c[::-1]]
    if not contours:
        return []
    return _arrange.region_loops(contours, lambda inside: _holds(tree, inside))


def _rigid(m):
    """`(dx, dy, turn)` when the matrix `m` moves and turns in the plane only, else None."""
    a, b, c, d = m[0], m[1], m[4], m[5]
    flat = (m[2], m[6], m[8], m[9], m[11], m[10] - 1.0)
    if max(abs(a - d), abs(b + c), abs(a * a + c * c - 1.0)) > 1e-9 \
            or max(abs(k) for k in flat) > 1e-9:
        return None
    return (m[3], m[7], fmath.atan2(c, a) if (a, c) != (1.0, 0.0) else 0.0)


def profile(geo):
    """`(kind, params, at)` of the flat region `geo`, or None when it is no flat region.
    `at = (dx, dy, turn)` places the footprint in the frame of the mark: an outer `move` or
    `rotz` is there and not in the loops, so a picture or a pattern turns with its shape. The
    footprint of a region has its origin at the centre of its box. Raises ValueError when the
    region has no exact outline or does not lie in the plane `z = 0`."""
    if not _loft.is_region(geo):
        return None
    base, mat = geo, _f64(G.Mat4())
    while isinstance(base, G.Xf):
        mat, base = mat @ _f64(base.mat), base.child
    at = _rigid(mat.m)
    if at is None:
        base, at = geo, (0.0, 0.0, 0.0)
    if isinstance(base, G.Prim) and base.kind == "disc":
        return "disc", {"r": float(base.params["r"])}, at
    if isinstance(base, G.Prim) and base.kind == "quad":
        return "quad", {"w": float(base.params["w"]), "h": float(base.params["h"])}, at
    fine = loops(base, FINE)
    if not fine:
        raise ValueError(EMPTY)
    xs = [p[0] for c in fine for p in c]
    ys = [p[1] for c in fine for p in c]
    cx, cy = 0.5 * (min(xs) + max(xs)), 0.5 * (min(ys) + max(ys))

    def centred(ls):
        return [[(x - cx, y - cy) for x, y in c] for c in ls]
    params = {"loops": centred(fine), "coarse": centred(loops(base, COARSE)),
              "hw": 0.5 * (max(xs) - min(xs)), "hh": 0.5 * (max(ys) - min(ys))}
    cs, sn = fmath.cos(at[2]), fmath.sin(at[2])
    return "region", params, (at[0] + (cs * cx - sn * cy), at[1] + (sn * cx + cs * cy), at[2])


def distance(loops_, x, y):
    """The signed distance from `(x, y)` to the boundary of the region: positive inside."""
    best, odd = math.inf, False
    for c in loops_:
        ax, ay = c[-1]
        for bx, by in c:
            dx, dy, px, py = bx - ax, by - ay, x - ax, y - ay
            if (ay > y) != (by > y) and x < ax + (y - ay) / (by - ay) * (bx - ax):
                odd = not odd
            l2 = dx * dx + dy * dy
            t = min(1.0, max(0.0, (px * dx + py * dy) / l2)) if l2 > 0.0 else 0.0
            ex, ey = px - dx * t, py - dy * t
            best = min(best, ex * ex + ey * ey)
            ax, ay = bx, by
    return math.sqrt(best) if odd else -math.sqrt(best)
