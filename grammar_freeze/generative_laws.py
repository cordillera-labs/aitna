#!/usr/bin/env python3
"""
generative_laws — laws that each kernel must hold BY ITSELF.

`generative.py` compares the two kernels, so it cannot find a defect that both have.
AF-61 was one: `place` of a moved ring moved it twice, in each kernel. A law needs no
second kernel. It compares two programs of ONE kernel:

  MOTION. For a value `X`, a consumer `C` and a rigid motion `M`,
      C(X |> M)  =  M · C(X)
  "A move by d moves the result by d, and a turn turns it." The right side is computed
  HERE, with the matrix code of this file, and not with a pipe of the language: a defect
  of the pipe cannot cancel.

  PIECES. For a value `X` with a length or a chart,
      C(X @ 0..1) = C(X)                      the full range changes nothing
      (X @ a..b) @ t = X @ (a + (b − a)·t)    pieces compose
      C(X) builds  ⇒  C(X @ a..b) builds      a piece is the same kind of thing

  SPELLING. The call form of an operator is its sign, on each sort that the sign accepts:
      union(X, Y, Z)  =  X ∪ Y ∪ Z            the wires are equal, source locations aside

  TWO WAYS. `C(one form) = C(the other)` for an option that another word can say too: the
      `roll:` of a row on a path is a turn of each copy about its own X (`TWO_WAYS`)

  FUNCTION. A value that a `fn` returns is the value, with a result sort and with none:
      C(op(f()))  =  C(op(X))                 where `fn f(): Sort = X`; the wires are equal

`CASES` has one entry for each sort that a transform accepts, in the consumers that read
that sort. The numbers and the motions come from a seed. Each program must also be
ACCEPTED and BUILT, so a case that a kernel skips is red.

`generative_mesh_laws` holds the laws that need the built model: a dropped cut, a paint that
stays behind. They run here too, for the Rust kernel.

The comparison reads the compiled IR: each leaf of the geometry in world coordinates,
and the pivot and the axis of each joint.

  export AITNA_RUST_BIN=rust/target/release/aitna
  PYTHONPATH=. python3 -m grammar_freeze.generative_laws               # ~10 s
  PYTHONPATH=. python3 -m grammar_freeze.generative_laws --seed 7 --verbose
"""
from __future__ import annotations

import argparse
import contextlib
import dataclasses
import io
import json
import math
import os
import random
import subprocess
import sys
import tempfile

from grammar_freeze import ir_equiv as IE
from grammar_freeze import rust_bin as RB

EPS = 1e-7

# case -> why one kernel does not hold the law yet. An entry that holds again is red, so
# the list may only shrink. `python` / `rust` / `check` (both checkers refuse).
_PATCH_GEOMETRY = "AF-228, a patch is a place to mount on, and no kernel builds it as a region"
KNOWN: dict[tuple[str, str], str] = {}          # filled below `PIECES`


# ------------------------------------------------------------- motions, and their matrices
def _mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def _shift(d):
    return [[1, 0, 0, d[0]], [0, 1, 0, d[1]], [0, 0, 1, d[2]], [0, 0, 0, 1]]


def _turn(v, a):
    """Rodrigues, about the unit vector of `v`."""
    n = math.sqrt(sum(c * c for c in v))
    x, y, z = (c / n for c in v)
    c, s, t = math.cos(a), math.sin(a), 1 - math.cos(a)
    return [[t * x * x + c, t * x * y - s * z, t * x * z + s * y, 0],
            [t * x * y + s * z, t * y * y + c, t * y * z - s * x, 0],
            [t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0],
            [0, 0, 0, 1]]


def motion(r: random.Random) -> tuple[str, list]:
    """`(pipe text, matrix)` of one to three rigid steps, applied left to right."""
    text, mat = "", _shift((0, 0, 0))
    for _ in range(r.randint(1, 3)):
        d = tuple(round(r.uniform(-1, 1), 2) for _ in range(3))
        a = round(r.uniform(-3, 3), 2)
        axes = {"rotx": (1, 0, 0), "roty": (0, 1, 0), "rotz": (0, 0, 1)}
        kind = r.choice(["move", "move", *axes, "rotate", "about"])
        if kind == "move":
            # `-v` is `v * -1`: some motions write the vector with a prefix minus
            minus = f"-{tuple(-c for c in d)}" if d[0] < 0 else d
            step, m = f"move({minus})", _shift(d)
        elif kind == "rotate":
            v = r.choice([(1, 1, 0), (0, 1, 2), (1, -1, 1)])
            step, m = f"rotate({a}, {v})", _turn(v, a)
        elif kind == "about":
            step = f"rotz({a}, about: {d})"
            m = _mul(_shift(d), _mul(_turn((0, 0, 1), a), _shift([-c for c in d])))
        else:
            step, m = f"{kind}({a})", _turn(axes[kind], a)
        text, mat = f"{text} |> {step}", _mul(m, mat)
    return text, mat


# -------------------------------------------------------------------- what a program denotes
def _pt(m, p):
    return tuple(sum(m[i][k] * p[k] for k in range(3)) + m[i][3] for i in range(3))


def _dir(m, v):
    return tuple(sum(m[i][k] * v[k] for k in range(3)) for i in range(3))


_ROUND = ("cyl", "cone", "sphere", "disc", "annulus")     # no direction across the axis


def _short(v):
    """A parameter to nine digits: a length that `connect` measures has a last bit."""
    if isinstance(v, (list, tuple)):
        return [_short(c) for c in v]
    return f"{v + 0.0:.9g}" if isinstance(v, (int, float)) else repr(v)


def leaves(geo, m, out: list) -> list:
    """Each leaf below `geo` as `(tag, points, directions)` in world coordinates."""
    from aitna.bpy import geo as G
    if isinstance(geo, G.Xf):
        a = geo.mat.m
        return leaves(geo.child, _mul(m, [a[0:4], a[4:8], a[8:12], a[12:16]]), out)
    if isinstance(geo, G.Prim):
        dirs = [] if geo.kind == "sphere" else [_dir(m, (0, 0, 1))]
        if geo.kind not in _ROUND:
            dirs.append(_dir(m, (1, 0, 0)))
        out.append((geo.kind + str(sorted((k, _short(v)) for k, v in geo.params.items())), [_pt(m, (0, 0, 0))], dirs))
    elif isinstance(geo, G.Path):
        out.append(("path", [_pt(m, p) for p in geo.pts], []))
    elif isinstance(geo, G.MeshData):
        out.append(("mesh", [_pt(m, p) for p in geo.verts], []))
    elif isinstance(geo, G.Sweep):
        out.append(("Sweep", [], []))
        # The rail places the profile, so a pose does not reach its leaves. The law
        # holds for the ROUND profile of `CASES`: the roll of another one follows the
        # world axes, by the rule of the sweep frame.
        out += [("local " + t, p, d)
                for t, p, d in leaves(geo.profile, _shift((0, 0, 0)), [])]
        leaves(geo.rail, m, out)
    elif isinstance(geo, (list, tuple)):
        for g in geo:
            leaves(g, m, out)
    elif dataclasses.is_dataclass(geo):
        out.append((type(geo).__name__, [], []))
        for f in dataclasses.fields(geo):
            leaves(getattr(geo, f.name), m, out)
    return out


def denoted(wire: dict) -> list:
    from aitna import ir as IR
    asset = IR.asset_from_json(wire)
    unit, out = _shift((0, 0, 0)), []
    for p in asset.parts:
        leaves(p.geo, unit, out)
    for j in asset.joints:
        out.append(("joint " + j.kind, [tuple(j.pivot)], [tuple(j.axis)]))
    return out


def posed(m, what: list, parts: bool, turns: bool) -> list:
    """`m · what`. `parts` false: only the joints ride. `turns` false: the consumer reads
    a position only, so the points ride and the directions stay."""
    out = []
    for tag, pts, dirs in what:
        if tag.startswith("local ") or not parts and not tag.startswith("joint"):
            out.append((tag, pts, dirs))
        else:
            out.append((tag, [_pt(m, p) for p in pts],
                        [_dir(m, d) for d in dirs] if turns else dirs))
    return out


def difference(a: list, b: list) -> str | None:
    if [(x[0], len(x[1])) for x in a] != [(x[0], len(x[1])) for x in b]:
        return f"other leaves: {[x[0] for x in a][:6]} and {[x[0] for x in b][:6]}"
    for (tag, p, d), (_, q, e) in zip(a, b):
        for u, v in [*zip(p, q), *zip(d, e)]:
            if max(abs(s - t) for s, t in zip(u, v)) > EPS:
                f = lambda w: tuple(round(c, 4) for c in w)
                return f"{tag.split('(')[0]}: got {f(v)}, the law says {f(u)}"
    return None


# -------------------------------------------------------------------------------- the cases
@dataclasses.dataclass
class Case:
    """`body` holds `{M}` after each value that moves. `{a}` … are seeded numbers."""
    name: str
    body: str
    parts: bool = True       # false: a joint alone rides, its part does not seat on it
    turns: bool = True       # false: the consumer reads a position (`move(<frame>)`)


_LAYOUTS = {
    "ring": "ring(count: {n}, radius: {a})",
    "radial": "radial(count: {n}, radius: {a})",
    "ring at": "ring(count: {n}, radius: {a}, at: (0.1, {b}, 0.2), start: 0.4)",
    "linear": "linear(count: {n}, offset: ({a}, 0.1, {b}))",
    "grid": "grid(rows: 2, cols: {n}, gap: ({a}, {b}))",
}
_FRAMES = {
    "pivot": "pivot(({a}, 0, {b}))",
    "pivot about": "pivot(({a}, 0, {b}), about: (0, 1, 1))",
    "chart point": "(quad(1, 1) @ (0.7, {b}))",
    "face centre": "((planar(normal: (1, 0, 0)) on cube({a})) @ center)",
    "solid centre": "(cube({a}) @ center)",
    "path point": "(segment((0, 0, 0), ({a}, {b}, 0)) @ 0.4)",
}
_PATHS = {
    "segment": "segment((0, 0, {b}), ({a}, 0, 0))",
    "polyline": "polyline([(0, 0, 0), ({a}, 0, {b}), (1, 1, 0)])",
    "arc": "arc((0, 0, 0), {a}, 0, 1.5)",
    "circle": "circle({a})",
    "catmull": "catmull([(0, 0, 0), ({a}, 0, {b}), (1, 1, 0)])",
    "elbow": "elbow(from: (0, 0, 0), via: ({a}, 0, 0.1), to: (1, {b}, 0.4), fillet: 0.1)",
    "ellipse": "(circle({a}) |> scale((1, 2, 1)))",
}
_FACES = {
    "quad": "quad({a}, {b})",
    "ngon": "ngon(5, {a})",
    "disc": "disc({a})",
}

CASES = (
    [Case(f"FrameSet {k}: place", f"part p = place({x}{{M}}) of {{{{ box((0, 0, 0), (0.1, 0.2, 0.3)) }}}}")
     for k, x in _LAYOUTS.items()]
    + [Case(f"FrameSet {k}: place, align to the frame",
            f"part p = place({x}{{M}}) of {{{{ f: Frame -> cube(0.1) |> align(f) }}}}")
       for k, x in _LAYOUTS.items()]
    + [Case(f"FrameSet {k}: connect",
            f"part p = connect({x}{{M}}, {x} |> move((0, 0, 0.8)){{M}}) with strut(cyl, 0.04)")
       for k, x in _LAYOUTS.items()]
    + [Case("FrameSet: through a name",
            "let r: FrameSet = ring(count: {n}, radius: {a}){M}\n"
            "part p = place(r) of {{ box((0, 0, 0), (0.1, 0.2, 0.3)) }}")]
    + [Case(f"Frame {k}: align", f"part p = cube(0.1) |> align({x}{{M}})")
       for k, x in _FRAMES.items()]
    + [Case(f"Frame {k}: attach", f"part p = cube(0.1)\nattach p to:({x}{{M}})")
       for k, x in _FRAMES.items()]
    + [Case(f"Frame {k}: hinge",
            f"part p = cube(0.1)\njoint j = hinge p to:({x}{{M}}) -> t: angle in -1..1 rest: 0")
       for k, x in _FRAMES.items()]
    + [Case("Frame: move reads its position", "part p = cube(0.1) |> move(pivot(({a}, 0, {b})){M})",
            turns=False),
       Case("Frame: rotate about its axis",
            "part p = box((0, 0, 0), (0.1, 0.2, 0.3)){M} |> rotate({b}, pivot(({a}, 0, {b}), about: (0, 1, 1)){M})"),
       Case("Frame: through a name", "let f: Frame = pivot(({a}, 0, {b})){M}\npart p = cube(0.1) |> align(f)"),
       Case("Frame: through an anchor", "anchor f = pivot(({a}, 0, {b})){M}\npart p = cube(0.1) |> align(f)"),
       Case("Axis: hinge, inline",
            "part p = cube(0.1)\njoint j = hinge p to:(axis(segment((0, 0, {b}), ({a}, 0, 0))){M})"
            " -> t: angle in -1..1 rest: 0", parts=False),
       Case("Axis: hinge, through an anchor",
            "part p = cube(0.1)\nanchor x = axis(segment((0, 0, {b}), ({a}, 0, 0))){M}\n"
            "joint j = hinge p to:x -> t: angle in -1..1 rest: 0", parts=False),
       Case("Path: slide on a segment",
            "part p = cube(0.1)\nanchor x = segment((0, 0, {b}), ({a}, 0, 0)){M}\n"
            "joint j = slide p to:x -> t: ratio in 0..1 rest: 0", parts=False),
       Case("Path: travel", "part p = cube(0.1)\nlet x: Path = arc((0, 0, 0), {a}, 0, 1.5){M}\n"
            "joint j = travel p to:x -> t: ratio in 0..1 rest: 0", parts=False)]
    + [Case(f"Path {k}: sweep rail", f"part p = sweep(disc(0.02)) along ({x}{{M}})")
       for k, x in _PATHS.items()]
    + [Case(f"Path {k}: a point on it", f"part p = sphere(0.1) |> move(({x}{{M}}) @ 0.4)", turns=False)
       for k, x in _PATHS.items()]
    + [Case(f"Surface {k}: extrude", f"part p = {x}{{M}} |> extrude(0.1)")
       for k, x in _FACES.items()]
    + [Case(f"Surface {k}: a point on it", f"part p = cube(0.1) |> align(({x}{{M}}) @ (0.5, 0.4))")
       for k, x in _FACES.items()]
    + [Case("Surface: a layout on it",
            "part p = grid(rows: 2, cols: 2, gap: (0.1, 0.2)) on (quad(1, 1){M}) of {{ cube(0.1) }}"),
       Case("Surface: a layout on a patch",
            "part p = grid(rows: 2, cols: 2, spread: (0.5, 0.5)) on ((quad(1, 1){M}) @ (0.1..0.6, 0.2..0.9)) of {{ cube(0.1) }}"),
       Case("Selector: its centre",
            "part p = cube(0.1) |> align(((planar(normal: (1, 0, 0)) on cube({a})){M}) @ center)"),
       Case("Solid: its centre", "part p = sphere(0.1) |> move((box((0, 0, 0), ({a}, {b}, 1)) |> move((0.1, 0, 0))) @ center){M}"),
       Case("Solid: the operand of a boolean",
            "part p = (cube({a}){M}) ∖ (cyl(0.1, {b}){M})"),
       Case("Solid: a copy of a layout",
            "part p = ring(count: {n}, radius: {a}) of {{ box((0, 0, 0), (0.1, 0.2, 0.3)) }}{M}"),
       Case("Group: its items", "part p = group([cube({a}), sphere({b})]){M}"),
       Case("Part: a seat on it",
            "part q = box((0, 0, 0), ({a}, {b}, 1)){M}\npart p = cube(0.1)\n"
            "attach p to:((planar(normal: (0, 0, 1)) on q) @ (0.3, 0.6))")]
)


@dataclasses.dataclass
class Pieces:
    """Two bodies that denote the same thing. `built` true: the second one must only be
    accepted and built whenever the first one is. `exact` true: the wires must be equal."""
    name: str
    left: str
    right: str
    built: bool = False
    exact: bool = False


# a consumer of each sort that has a length or a chart; `{X}` is the value
_READ_PATH = {
    "sweep rail": "part p = sweep(disc(0.02)) along {X}",
    "travel": "part p = cube(0.1)\njoint j = travel p to:({X}) -> t: ratio in 0..1 rest: 0",
    "slide": "part p = cube(0.1)\njoint j = slide p to:({X}) -> t: ratio in 0..1 rest: 0",
}
_READ_SURFACE = {
    "a layout on it": "part p = grid(rows: 2, cols: 2, spread: (0.5, 0.5)) on ({X}) of {{ cube(0.05) }}",
    "its centre": "part p = cube(0.1) |> align(({X}) @ center)",
}
_READ_REGION = {"extrude": "part p = ({X}) |> extrude(0.1)", "offset": "part p = ({X}) |> offset(0.05)"}
_CHARTS = {
    "quad": "quad({a}, {b})",
    "planar face": "(planar(normal: (1, 0, 0)) on cube({a}))",
    "cylinder wall": "(cylindrical on cyl({a}, {b}))",
    "cone wall": "(conical on cone(0.5, {a}, 0.2))",
    "tube wall": "(tubular on (sweep(disc(0.1)) along circle({a})))",
}
_EDGES = {"edges": "edges(cube({a}), direction: (0, 0, 1))",
          "rim": "∂ (planar(normal: (0, 0, 1)) on cube({a}))"}


def _pieces():
    paths = {**_PATHS, **{f"edge set {k}": v for k, v in _EDGES.items()}}
    for k, x in paths.items():
        edge = k.startswith("edge set")
        for c, body in _READ_PATH.items():
            if edge and c != "sweep rail":
                continue
            yield Pieces(f"{k} @ 0..1: {c}", body.replace("{X}", x), body.replace("{X}", f"({x} @ 0..1)"))
            yield Pieces(f"{k} @ a..b: {c}", body.replace("{X}", x),
                         body.replace("{X}", f"({x} @ 0.2..0.7)"), built=True)
        if not edge:
            seat = "part p = sphere(0.1) |> move({X})"
            yield Pieces(f"({k} @ a..b) @ t", seat.replace("{X}", f"({x} @ 0.45)"),
                         seat.replace("{X}", f"(({x} @ 0.2..0.7) @ 0.5)"))
        yield Pieces(f"({k} @ a..b) @ c..d", _READ_PATH["sweep rail"].replace("{X}", f"({x} @ 0.3..0.4)"),
                     _READ_PATH["sweep rail"].replace("{X}", f"(({x} @ 0.2..0.7) @ 0.2..0.4)"))
    for k, x in _EDGES.items():
        ease = "part p = cube({a}) |> bevel({X}, radius: 0.02)"
        yield Pieces(f"edge set {k} @ a..b: bevel", ease.replace("{X}", x),
                     ease.replace("{X}", f"({x} @ 0.2..0.7)"), built=True)
    # `@` is left-associative, so the parentheses change nothing (GRAMMAR_SPEC §3.6)
    seat = "part p = cube(0.1) |> align({X})"
    chained = "quad({a}, {b}) @ (0.2..0.7, 0.4..0.9) @ (0.2, 0.5)"
    yield Pieces("S @ (patch) @ (point), with no parentheses", seat.replace("{X}", chained),
                 seat.replace("{X}", f"({chained[:-len(' @ (0.2, 0.5)')]}) @ (0.2, 0.5)"))
    for k, x in _CHARTS.items():
        for c, body in {**_READ_SURFACE, **(_READ_REGION if k == "quad" else {})}.items():
            yield Pieces(f"{k} @ (0..1, 0..1): {c}", body.replace("{X}", x),
                         body.replace("{X}", f"{x} @ (0..1, 0..1)"))
            yield Pieces(f"{k} @ (a..b, c..d): {c}", body.replace("{X}", x),
                         body.replace("{X}", f"{x} @ (0.2..0.7, 0.4..0.9)"), built=True)
        seat = "part p = cube(0.1) |> align({X})"
        yield Pieces(f"({k} @ (a..b, c..d)) @ (u, v)", seat.replace("{X}", f"({x} @ (0.3, 0.65))"),
                     seat.replace("{X}", f"(({x} @ (0.2..0.7, 0.4..0.9)) @ (0.2, 0.5))"))


_SPELL = {"union": "∪", "difference": "∖", "intersect": "∩"}
_OPERANDS = {
    "Solid": ("part p = {X}", ("cube({a})", "sphere({a})", "cyl(0.2, {b})")),
    "Surface": ("part p = ({X}) |> extrude(0.1)",
                ("quad({a}, {b})", "disc(0.3)", "(quad(0.2, 0.2) |> move((0.1, 0, 0)))")),
    "Path, a selector": (
        "let s: Solid = box((0, 0, 0), ({a}, {b}, 1))\npart p = s |> bevel({X}, radius: 0.02)",
        ("∂ (planar(normal: (0, 0, 1)) on s)", "∂ (planar(normal: (1, 0, 0)) on s)")),
}


def _spellings():
    for sort, (body, xs) in _OPERANDS.items():
        for word, sign in _SPELL.items():
            if sort.startswith("Path") and word != "intersect":
                continue
            for n in range(2, len(xs) + 1):
                want = body.replace("{X}", f" {sign} ".join(xs[:n]))
                forms = {"call": f"{word}({', '.join(xs[:n])})",
                         "pipe": f"({xs[0]} |> {word}({', '.join(xs[1:n])}))"}
                for k, x in forms.items():
                    yield Pieces(f"{sort}: {word} of {n}, the {k} form", want,
                                 body.replace("{X}", x), exact=True)


    body, (x, _) = _OPERANDS["Path, a selector"]
    for k, form in (("call", "boundary({})"), ("pipe", "(({}) |> boundary())")):
        yield Pieces(f"Surface: boundary, the {k} form", body.replace("{X}", x),
                     body.replace("{X}", form.replace("{}", x.removeprefix("∂ "))), exact=True)


# a sort that has arithmetic: its annotation, a value, and the body that reads the result `v`
_VALUES = {
    "Texture": ("pattern(wave, pitch: {a})",
                "part p = cube(1)\nfinish p with: material(roughness: smoothstep(v, 0.3, 0.7))"),
    "Vec": ("({a}, {b}, 0.1)", "part p = cube(0.1) |> move(v)"),
    "Distance": ("{a}", "part p = cyl(v, 1)"),
}


def _functions():
    for sort, (x, read) in _VALUES.items():
        for op in ("0.5 * X", "X * 0.5", "X + X", "X - 0.25 * X", "2 * (X + X)"):
            want = f"let v = {op.replace('X', x)}\n{read}"
            for ret in ("", f": {sort}"):
                yield Pieces(f"{sort}: {op}, X from a fn{ret and ' with a result sort'}", want,
                             f"fn f(){ret} = {x}\nlet v = {op.replace('X', 'f()')}\n{read}", exact=True)
    x, read = _VALUES["Texture"]
    for ret in ("", ": Texture"):         # a product of two scalar fields
        yield Pieces(f"Texture: X * X, X from a fn{ret and ' with a result sort'}", f"let v = {x} * {x}\n{read}",
                     f"fn f(){ret} = {x}\nlet v = f() * f()\n{read}", exact=True)


# Two ways to say one thing: `name -> (one, the other)`. A new option belongs here when a word
# that the language had already can say the same. The geometry and the joints are compared.
_EL = "cube((0.3, {b}, 0.1)) |> move((0.05, 0.02, 0.1))"          # no symmetry hides a turn
_RAIL = "catmull([(0, 0, 0), ({a}, 0.2, 0.1), (1.2, 0, 0.5)])"
_AT = "(0.1, {b}, 0.3)"
_JOINT = f"part p = {_EL}\njoint j = hinge p to:(axis(segment(ENDS)))FLAG -> t: angle in -1..1 rest: 0"
TWO_WAYS = {
    "mirror, `normal:` and `axis:`": (f"part p = mirror(normal: (1, 0, 0), at: {_AT}) of {{{{ {_EL} }}}}",
                                      f"part p = mirror(axis: x, at: {_AT}) of {{{{ {_EL} }}}}"),
    "a frame and a pivot": (f"part p = {_EL} |> align(frame(origin: {_AT}, normal: (0, 1, {{a}})))",
                            f"part p = {_EL} |> align(pivot({_AT}, about: (0, 1, {{a}})))"),
    "a pivot, `normal:` and `about:`": (f"part p = {_EL} |> align(pivot({_AT}, normal: (0, 1, {{a}})))",
                                        f"part p = {_EL} |> align(pivot({_AT}, about: (0, 1, {{a}})))"),
    "a point of three numbers": (f"part p = {_EL} |> move(point(0.1, {{b}}, 0.3))", f"part p = {_EL} |> move({_AT})"),
    "a halfspace, with a plane and without": (
        f"part p = cube(1) ∩ halfspace(normal: (1, 0, 1), at: {_AT})",
        f"part p = cube(1) ∩ halfspace(plane(normal: (1, 0, 1), at: {_AT}))"),
    "fuse and weld": ("part p = fuse([cube({a}), sphere(0.4)], fillet: 0.1)", "part p = weld([cube({a}), sphere(0.4)], fillet: 0.1)"),
    "bevel, `cuts:` and `segments:`": ("part p = cube({a}) |> bevel(0.04, cuts: {n})", "part p = cube({a}) |> bevel(0.04, segments: {n})"),
    "round, `fillet:` and `radius:`": ("part p = cube({a}) |> round(fillet: 0.04)", "part p = cube({a}) |> round(radius: 0.04)"),
    "one factor of a scale": (f"part p = {_EL} |> scale({{a}})", f"part p = {_EL} |> scale(({{a}}, {{a}}, {{a}}))"),
    "a `roll:` turns each copy about the path": (
        f"part p = linear(count: {{n}}, roll: {{a}}) along {_RAIL} of {{{{ {_EL} }}}}",
        f"part p = linear(count: {{n}}) along {_RAIL} of {{{{ {_EL} |> rotx({{a}}) }}}}"),
    "a row, and a map over the index": (
        f"part p = linear(count: {{n}}, offset: {_AT}) of {{{{ {_EL} }}}}",
        f"part p = map(count: {{n}}) of {{{{ i: index -> {_EL} |> move(i * {_AT}) }}}}"),
    "the `start:` of a ring turns the ring": (
        f"part p = ring(count: {{n}}, radius: 1, start: {{a}}) of {{{{ {_EL} }}}}",
        f"part p = place(ring(count: {{n}}, radius: 1) |> rotz({{a}})) of {{{{ {_EL} }}}}"),
    "a list of one is a block": (f"part p = ring(count: {{n}}, radius: 1) of [{_EL}]",
                                 f"part p = ring(count: {{n}}, radius: 1) of {{{{ {_EL} }}}}"),
    "a joint `reversed` turns about the opposite line": (
        _JOINT.replace("ENDS", "(0, 0, 0), (0, 1, {a})").replace("FLAG", " reversed"),
        _JOINT.replace("ENDS", "(0, 1, {a}), (0, 0, 0)").replace("FLAG", "")),
    "a closure with a block body": (
        "part p = map(count: {n}) of {{ i: index ->\n  let d = 0.4 * i\n  result cube(0.2) |> move((d, 0, {a}))\n}}",
        "part p = map(count: {n}) of {{ i: index -> cube(0.2) |> move((0.4 * i, 0, {a})) }}"),
    "a `fn` with a block body": (
        f"fn f(k: scale): Solid = {{{{\n  let c = {_EL}\n  result c |> scale(k)\n}}}}\npart p = f({{a}})",
        f"part p = {_EL} |> scale({{a}})"),
    "a move and a turn keep the length of a path": (
        f"part p = cyl(0.1, length({_RAIL}))", f"part p = cyl(0.1, length({_RAIL} |> rotate({{b}}, (1, 1, 0)) |> move({_AT})))"),
    "the length of an arc": ("part p = cyl(0.1, length(arc((0, 0, 0), {a}, 0, 2)))", "part p = cyl(0.1, 2 * {a})"),
    "the length of the edge of a box": (
        "let s: Solid = box((0, 0, 0), ({a}, {b}, 1))\npart p = cyl(0.1, length((∂ (planar(normal: (0, 0, 1)) on s)) ∩ (∂ (planar(normal: (1, 0, 0)) on s))))",
        "part p = cyl(0.1, {b})"),
    "the lengths of two parts of an edge": (
        "let s: Solid = box((0, 0, 0), ({a}, {b}, 1))\npart p = cyl(0.1, length(((∂ (planar(normal: (0, 0, 1)) on s)) ∩ (∂ (planar(normal: (1, 0, 0)) on s))) @ 0..0.3) + length(((∂ (planar(normal: (0, 0, 1)) on s)) ∩ (∂ (planar(normal: (1, 0, 0)) on s))) @ 0.3..1))",
        "part p = cyl(0.1, {b})"),
    **{f"the lengths of two parts of a path, {k}": (
        f"part p = cyl(0.1, length({x} @ 0..0.3) + length({x} @ 0.3..1))", f"part p = cyl(0.1, length({x}))")
       for k, x in _PATHS.items()},
    "`emit` of each part": ("part p = cube({a})\npart q = sphere({b}) |> move((2, 0, 0))\nemit [p, q]",
                            "part p = cube({a})\npart q = sphere({b}) |> move((2, 0, 0))"),
}

PIECES = [*_pieces(), *_spellings(), *_functions(), *(Pieces(f"TWO WAYS, {k}", a, b) for k, (a, b) in TWO_WAYS.items())]
for _p in PIECES:
    if _p.exact or _p.name.startswith("TWO WAYS"):
        continue
    if "@ (" in _p.name:
        if _p.name in ("quad @ (0..1, 0..1): extrude", "quad @ (0..1, 0..1): offset"):
            KNOWN[_p.name, "python"] = KNOWN[_p.name, "rust"] = _PATCH_GEOMETRY

# `generative_mesh_laws`, "operator: law"
KNOWN["CUT, `scale:`", "python"] = KNOWN["CUT, `scale:`", "rust"] = \
    "op-sem §3.8 reads `scale:` through the bounding box of the final part (AF-245)"
KNOWN["sweep along the edges: POSE, a scale", "rust"] = \
    "a scale does not scale the profile that runs along an edge set"


def _shape(body: str, nums: dict, m: str = "") -> str:
    lines = body.format(M=m, **nums).split("\n")
    return "law = shape {\n" + "".join(f"  {ln}\n" for ln in lines) + "}\n"


def programs(case, seed: int) -> tuple[str, str, list]:
    """The two programs of a law and the motion between their results: `C(X)` and
    `C(X |> M)`, or the two bodies of a `Pieces` with no motion."""
    r = random.Random(f"{case.name} {seed}")
    nums = {"n": r.randint(2, 5), "a": round(r.uniform(0.3, 0.9), 2),
            "b": round(r.uniform(0.2, 0.8), 2)}
    if isinstance(case, Pieces):
        return _shape(case.left, nums), _shape(case.right, nums), _shift((0, 0, 0))
    pipe, mat = motion(r)
    if "normal: (0, 0, 1)) on q" in case.body:
        # the selector names a WORLD direction, so only a move keeps the same face
        d = tuple(round(r.uniform(-1, 1), 2) for _ in range(3))
        pipe, mat = f" |> move({d})", _shift(d)

    return _shape(case.body, nums), _shape(case.body, nums, pipe), mat


# ------------------------------------------------------------------------------ the kernels
def python_wire(src: str, path: str) -> dict | str:
    """The wire, or the first error or skip as text."""
    from aitna import ir as IR, picks
    from aitna.checker import check_text
    from aitna.parser_postfreeze import parse
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        bad = [d for d in check_text(src, "law").diagnostics if d.severity == "error"]
        if bad:
            return f"the checker refuses it: {bad[0].code} {bad[0].msg}"
        nodes = picks.program(parse(src), os.path.dirname(path))
        try:
            asset = IR.compile_ir(nodes[-1], {}, program=nodes, base_dir=os.path.dirname(path),
                                  source="law", source_root=None)
        except Exception as ex:  # noqa: BLE001 — the message is the finding
            return f"{type(ex).__name__}: {ex}"
    wire = json.loads(IE.wire_str(IR.asset_to_json(asset)))
    return wire["skips"][0] if wire["skips"] else wire


def rust_wire(env: dict | None) -> dict | str:
    if env is None or "error" in env:
        return "no shape" if env is None else env["error"]
    wire = json.loads(env["wire"])
    return wire["skips"][0] if wire["skips"] else wire


def _no_refs(v):
    """A wire without its source locations and the name of its file."""
    if isinstance(v, dict):
        return {k: _no_refs(x) for k, x in v.items() if k != "source" and not k.endswith("source_ref")}
    return [_no_refs(x) for x in v] if isinstance(v, list) else v


def judge(case, base, moved, mat) -> str | None:
    for w in (base, moved):
        if isinstance(w, str):
            return w
    if isinstance(case, Pieces) and case.exact:
        return None if _no_refs(base) == _no_refs(moved) else "the two wires differ"
    if isinstance(case, Pieces):
        return None if case.built else difference(denoted(base), denoted(moved))
    return difference(posed(mat, denoted(base), case.parts, case.turns), denoted(moved))


def run(binary: str, seeds: list[int], verbose: bool) -> dict[tuple[str, str], str]:
    """`{(case, kernel): the first broken law}`."""
    bad: dict[tuple[str, str], str] = {}
    with tempfile.TemporaryDirectory(prefix="aitna_laws_") as tmp:
        jobs = []
        for c, case in enumerate([*CASES, *PIECES]):
            for s in seeds:
                a, b, mat = programs(case, s)
                rels = (f"{c:03d}_{s}_a.aitna", f"{c:03d}_{s}_b.aitna")
                for rel, src in zip(rels, (a, b)):
                    with open(os.path.join(tmp, rel), "w") as fh:
                        fh.write(src)
                jobs.append((case, s, a, b, mat, rels))
        wires, parse_errs = IE.rust_wires(binary, tmp)
        checks = subprocess.run(
            [binary, "check", "--json", *(os.path.join(tmp, f) for j in jobs for f in j[5])],
            capture_output=True, text=True, check=True).stdout.splitlines()
        refused = {}
        for rel, ln in zip((f for j in jobs for f in j[5]), checks, strict=True):
            errs = [d for d in json.loads(ln)["diags"] if d["code"].startswith("E-")]
            if errs:
                refused[rel] = f"the checker refuses it: {errs[0]['code']} {errs[0]['msg']}"
        for case, s, a, b, mat, rels in jobs:
            path = os.path.join(tmp, rels[0])
            for kernel in ("python", "rust"):
                if kernel == "python":
                    pair = (python_wire(a, path), python_wire(b, path))
                else:
                    pair = tuple(refused.get(f) or rust_wire(wires.get(f, {}).get("law"))
                                 for f in rels)
                why = judge(case, *pair, mat)
                if why and (case.name, kernel) not in bad:
                    bad[case.name, kernel] = f"seed {s}: {why}"
                    if verbose:
                        print(f"{kernel}: {case.name}\n  {why}\n{b}")
    return bad


# --------------------------------------------------------------------- the laws of a verdict
_OPERANDS = ("sphere(1)", "cube(1)", "(sphere(1) |> scale((1, 1, 2)))", "(cube(1) |> bevel(0.1))",
             "quad(1, 1)", "circle(1)", "(sphere(1) ∪ cube(1))")


def verdict_pairs() -> dict[str, tuple[str, str]]:
    """law -> two programs that each checker must refuse with the same codes, or accept.

      SWAP  a rounded weld, a union and a blend have no first operand
      NAME  `cube(g)` and `cube(size: g)` are one call, also when `g` is animated"""
    from aitna import vocab
    from grammar_freeze.gen_signatures import HEADS, _split, _with_g
    shape = lambda e, pre="": f"law = shape {{\n{pre}  part p = {e}\n}}\n"
    out = {}
    for i, a in enumerate(_OPERANDS):
        for b in _OPERANDS[i + 1:]:
            for form in ("weld([{}, {}], fillet: 0.1)", "{} ∪ {}", "smoothmin({}, {}, k: 0.1)"):
                out[f"SWAP, {form.format(a, b)}"] = shape(form.format(a, b)), shape(form.format(b, a))
    anim = "  param g: scale in 0.1..0.9 = 0.2\n  animate g loop\n"
    for head, sig in vocab.SIGNATURES.items():
        pre, pos, named, clause, wrap, _ = HEADS[head]
        args, last = _split(pos), len(_split(pos)) - 1
        name = sig.operands[last].rstrip("?") if 0 <= last < len(sig.operands) else ""
        if name in ("", "*") or not _with_g(args[last]) or "}\n" in pre:
            continue
        for what, value in (("a number", args[last]), ("an animated value", _with_g(args[last]))):
            calls = []
            for arg in (value, f"{name}: {value}"):
                call = f"{head}({', '.join(args[:last] + [arg] + _split(named))}) {clause}"
                calls.append(f"law = shape {{\n{anim}  {pre}{wrap.replace('{e}', call)}\n}}\n")
            out[f"NAME, `{name}:` of `{head}`, {what}"] = tuple(calls)
    return out


def verdicts(binary: str, verbose: bool) -> dict[tuple[str, str], str]:
    from aitna.checker import check_text
    pairs = verdict_pairs()
    with tempfile.TemporaryDirectory(prefix="aitna_verdicts_") as tmp:
        files = []
        for i, src in enumerate(s for pair in pairs.values() for s in pair):
            files.append(os.path.join(tmp, f"{i:04d}.aitna"))
            with open(files[-1], "w") as fh:
                fh.write(src)
        lines = subprocess.run([binary, "check", "--json", *files], capture_output=True, text=True,
                               check=True).stdout.splitlines()
    rust = iter([sorted({d["code"] for d in json.loads(ln)["diags"] if d["code"].startswith("E-")})
                 for ln in lines])
    bad = {}
    for law, pair in pairs.items():
        python = [sorted({d.code for d in check_text(s, "law").errors}) for s in pair]
        for kernel, (a, b) in (("rust", (next(rust), next(rust))), ("python", python)):
            if a != b:
                bad[law, kernel] = f"one form gives {a or 'no error'}, and the other {b or 'no error'}"
                if verbose:
                    print(f"{kernel}: {law}\n  {bad[law, kernel]}\n{pair[1]}")
    return bad


def main() -> int:
    ap = argparse.ArgumentParser(prog="python3 -m grammar_freeze.generative_laws")
    ap.add_argument("--seed", type=int, help="one seed (default: 0 to 7)")
    ap.add_argument("--verbose", action="store_true")
    a = ap.parse_args()
    binary = IE.rust_bin()
    if binary is None:
        print("generative_laws DID NOT RUN: set AITNA_RUST_BIN", file=sys.stderr)
        return 2
    try:
        RB.assert_fresh(binary, "generative_laws", IE.REPO)
    except RB.StaleBinary as ex:
        print(f"generative_laws REFUSES to run — {ex}", file=sys.stderr)
        return 2
    seeds = [a.seed] if a.seed is not None else list(range(8))
    from grammar_freeze import generative_mesh_laws as MESH
    bad = run(os.path.abspath(binary), seeds, a.verbose)
    bad.update(MESH.run(os.path.abspath(binary), seeds[:3], a.verbose))
    from grammar_freeze import generative_field_laws as FIELD
    bad.update(FIELD.run(os.path.abspath(binary), seeds[:3], a.verbose))
    bad.update(verdicts(os.path.abspath(binary), a.verbose))
    red = 0
    for key, why in bad.items():
        if key not in KNOWN:
            red += 1
            print(f"RED {key[1]:6} {key[0]}\n    {why[:220]}")
    for key in KNOWN:
        if key not in bad:
            red += 1
            print(f"HOLDS NOW, delete it from KNOWN: {key[1]} {key[0]}")
    print(f"{len(CASES) + len(PIECES) + MESH.laws() + FIELD.laws() + len(verdict_pairs())} laws, {len(seeds)} seed(s), two kernels: "
          f"{red} red, {len(bad.keys() & KNOWN.keys())} known")
    return 1 if red else 0


if __name__ == "__main__":
    sys.exit(main())
