#!/usr/bin/env python3
"""
generative_mesh_laws — the laws of `generative_laws`, read from the BUILT model.

The compiled IR cannot show a cut that the realizer drops: `post |> bevel(e, radius: r) |>
rotz(a)` lost its bevel (AF-217), and the wire held the bevel in both kernels. So these
laws read the GLB that `aitna export glb` writes, for each operator `F` that has a selector,
a direction or a side:

  POSE.   F(X) |> M  =  M · F(X)         for a rigid motion, a mirror and a uniform scale
  INSIDE. the same motion, written in the part: `(F(X)) |> M`
  MOVED.  F(X |> D)  =  D · F(X)         for a move `D` of each operand; the words of a
                                         selector are world directions, so a turn of the operand
                                         is another program
  BOX.    bounds(X) = the box of X       for a random solid `X`, up to the chords of the mesh, or
                                         an error that says why there is no exact box
  WORKS.  F(X) ≠ X                       a dropped operator agrees with itself in the two
                                         laws above, so the result must differ from the operand

A model is compared by material: the area and the centroid of its triangles, the signed
volume, and the support `max p·d` in 13 directions `d`. `M` is applied HERE to the vertices
of `F(X)`, and not by the language. The material makes the laws read a `finish` too: "the
face that is red" must ride the motion, and the front must stay the front.

Two laws read random cuts of two bodies (`cut_program`), from `aitna realize --json`, because a
GLB rounds the points to f32:

  ONCE.   a cut with no W-CUT-WIDE and no W-CUT-NARROW leaves no face that lies back on the next one
  BOX.    a cut with no W-CUT-WIDE never leaves the box of its solid

This is the Rust kernel only, because the mesh of the other kernel needs Blender.
`generative_laws` runs these laws and holds the list of the known gaps.
"""
from __future__ import annotations

import concurrent.futures
import dataclasses
import json
import math
import os
import random
import struct
import subprocess
import tempfile

from grammar_freeze.generative_laws import _mul, _pt, _shift, motion

TOL = 2e-5          # the GLB holds f32 positions


@dataclasses.dataclass
class Op:
    """`base` is the operand `s`, and `op` the value of the part `p`. `finish` goes after the
    part. An operand with a place of its own reads `{dx}`, `{dy}`, `{dz}`, the move of the
    MOVED law. `inside` false: a finish names a world direction, so the INSIDE law is another
    program. `tol`: for a result that is
    sampled, so a turn moves its samples."""
    name: str
    op: str
    base: str = "box((-0.3, -0.4, -0.5), ({a}, 0.4, 0.5))"
    finish: str = ""
    moved: bool = True
    works: bool = True
    inside: bool = True
    tol: float = TOL
    seeds: int = 99          # how many of the seeds to use


_TOP = "planar(normal: (0, 0, 1)) on s"
_RED = "material(base_colour: (1, 0, 0))"
OPS = [
    Op("bevel, one direction of edges", "s |> bevel(edges(s, direction: (0, 0, 1)), radius: {r})"),
    Op("round, one direction of edges", "s |> round(edges(s, direction: (0, 0, 1)), radius: {r})"),
    Op("bevel, the edges around a normal", "s |> bevel(edges(s, normal: (0, 0, 1)), radius: {r})"),
    Op("bevel, the rim of a face", f"s |> bevel(∂ ({_TOP}), radius: {{r}})"),
    Op("bevel, all edges", "s |> bevel({r}, segments: 3)"),
    Op("round, all edges", "s |> round({r})"),
    # the inside edges are filled first: the ball goes round the edge of the tower, and the round of
    # the front of the step goes round the axis of the fill
    Op("round, a tower on a plate", "s |> round({r} * 0.5)",
       base="(box((-0.3, -0.4, -0.5), ({a}, 0.4, 0)) ∪ box((-0.3, -0.4, -0.1), ({a} * 0.3, 0.1, 0.5)))"),
    Op("round, a step at a front face", "s |> round({r} * 0.5)",
       base="(box((-0.3, -0.4, -0.5), ({a}, 0.4, 0)) ∪ box((-0.3, -0.4, -0.1), ({a} * 0.3, 0.4, 0.5)))"),
    # the top of a low post meets the wall of a higher one: the band goes over the rim of that top
    Op("bevel, posts of two heights", "s |> bevel({r} * 0.5)",
       base="(cyl(0.5, 1.6) ∪ (cyl(0.5, 1) |> move(({a} * 0.3, 0, -0.3))))"),
    Op("round, posts of two heights", "s |> round({r} * 0.5)",
       base="(cyl(0.5, 1.6) ∪ (cyl(0.5, 1) |> move(({a} * 0.3, 0, -0.3))))"),
    Op("inset on a face", f"s |> inset(size: (0.5, 0.6)) on ({_TOP})"),
    Op("panel on a face", f"s |> panel(rows: 2, cols: 2, gap: 0.05) on ({_TOP})"),
    Op("one face, thickened",
       "map(faces(s, normal: (0, 0, 1))) of {{ f: Surface -> f |> thicken({r}) }}"),
    Op("map over faces", "map(faces(s)) of {{ f: Surface -> f |> thicken({r}) }}"),
    Op("section", "section(s, plane(normal: (0, 1, 0), at: ({dx}, {dy} + 0.05, {dz}))) |> thicken({r})"),
    Op("half space cut", "s ∖ halfspace(plane(normal: (0, 1, 1), at: ({dx}, {dy}, {dz} + {r})))"),
    Op("half space keep", "s ∩ halfspace(normal: (1, 0, 1), at: ({dx}, {dy} + {r}, {dz}))"),
    Op("bore", "s ∖ (cyl({r}, 9) |> move(({dx}, {dy}, {dz})))"),
    Op("bore, then a bevel", "(s ∖ (cyl({r}, 9) |> move(({dx}, {dy}, {dz})))) |> bevel(edges(s, direction: (0, 0, 1)), radius: 0.03)"),
    Op("shell", "s |> shell(0.04)"),
    Op("offset", "s |> offset({r})", tol=2e-3, seeds=1),
    Op("a nested blend",
       "smoothmin(smoothmin(s, sphere(0.35) |> move(({dx}, {dy}, {dz} + 0.6)), k: 0.25), "
       "sphere(0.3) |> scale((1, 2, 1)) |> move(({dx} + {a}, {dy}, {dz})), k: 0.1)",
       tol=1e-2, seeds=1),     # a move of the operands moves the form on its lattice
    Op("weld with a fillet", "weld(s, cyl({r}, 2) |> move(({dx}, {dy}, {dz})), fillet: 0.08)",
       tol=1e-2, seeds=1),
    Op("sweep along the edges", "sweep(disc(0.03)) along edges(s, normal: (0, 0, 1))",
       tol=2e-3),     # the polygon of the profile starts at another angle after a turn
    Op("hull with a point", "hull([s, sphere(0.1) |> move(({dx}, {dy}, {dz} + {a} + 0.5))])"),
    Op("a layout on a face", f"s ∪ weld(grid(rows: 2, cols: 2, spread: (0.5, 0.5)) on ({_TOP}) of {{{{ cyl(0.05, {{r}}) }}}})"),
    # a move of the operand is a slide along the path, and no move of the result
    Op("bend", "s |> bend(along: arc((0, 0, 0), 2, 0, {a} + 1))", moved=False),
    Op("bend with `up:`, out of the plane",
       "s |> bend(along: catmull([(0, 0, 0), (2, {r}, 0.3), (4, 0, {a}), (6, 0.4, 0)]), up: (0.1, 0.2, 1))", moved=False),
    Op("bend of a bent solid with a bore",
       "(s ∖ cyl({r}, 9)) |> bend(along: arc((0, 0, 0), 2, 0, 1)) |> bend(along: segment((-3, 0, 0), (3, 1, {r})))",
       moved=False),
    Op("bend, then a cut", "(s |> bend(along: arc((0, 0, 0), 2, 0, 1))) ∖ (cyl({r}, 9) |> move((1.75, 0.96, 0)))",
       moved=False),
    Op("bevel of a turned solid", "(s |> rotz(0.4)) |> bevel({r})", moved=False),
    Op("finish, a flat face", "s", finish=f"finish (planar(normal: (0, 0, 1)) on p) with: {_RED}", works=False, inside=False),
    Op("finish, a side face", "s", finish=f"finish (planar(normal: (1, 0, 0)) on p) with: {_RED}", works=False, inside=False),
    Op("finish, a cylinder wall", "s", base="cyl({a}, 1)",
       finish=f"finish (cylindrical(axis: (0, 0, 1)) on p) with: {_RED}", works=False, inside=False),
    Op("finish, the faces from a cutter", "s ∖ c",
       finish=f"finish (faces from c) with: {_RED}", inside=False),
    Op("front and back of a slab", "quad(1, {a}) |> double_sided(front: ink, back: paper) |> thicken(0.1)",
       finish=f"finish p.front with: {_RED}\nfinish p.back with: material(base_colour: (0, 0, 1))",
       moved=False, works=False),
    Op("emboss", "s", finish=f"surface m = disc(0.1) on ({_TOP.replace(' on s', ' on p')}) @ (0.6, 0.4)\n"
       f"emboss m depth: 0.05 with: {_RED}", inside=False),
    Op("engrave", "s", finish=f"surface m = quad(0.2, 0.1) on ({_TOP.replace(' on s', ' on p')}) @ (0.6, 0.4)\n"
       f"engrave m depth: 0.05 with: {_RED}", inside=False),
]


# Two programs that paint the same faces: a region in the sub-shape, and a region on that part
# of each copy (AF-108). `name -> (left, right)`; `{B}` is the body of the unit.
_UNIT = """unit = shape {{
  part body = cube(0.4)
  part cap = cyl(0.1, 0.2) |> move((0, 0, 0.4))
  {0}
}}
law = shape {{
  part bank = linear(count: 3, offset: (1, 0.2, 0)) of {{ unit() }}
  {1}
}}
"""
_TOP_OF = "finish (planar(normal: (0, 0, 1)) on {}) with: " + _RED
SAME_PAINT = {
    "finish, a face of a part of an array": (
        _UNIT.format(_TOP_OF.format("body"), ""), _UNIT.format("", _TOP_OF.format("bank.body"))),
    "finish, the same through a surface name": (
        _UNIT.format(_TOP_OF.format("cap"), ""),
        _UNIT.format("", "surface top = planar(normal: (0, 0, 1)) on bank.cap\n  finish top with: " + _RED)),
    "finish, a wall of a part of an array": (
        _UNIT.format(f"finish (cylindrical(axis: (0, 0, 1)) on cap) with: {_RED}", ""),
        _UNIT.format("", f"finish (cylindrical(axis: (0, 0, 1)) on bank.cap) with: {_RED}")),
}


# Two programs of one form: `name -> (left, right, tolerance)`. The order of the pieces of a
# blend does not count, and the form does not jump where the two `k` become equal.
_THREE = ["sphere(0.3) |> move((0.35, 0, 0))", "cube(0.4) |> move((-0.17, 0.3, 0))",
          "cyl(0.2, 0.6) |> move((-0.17, -0.3, 0))"]
# The pieces of a law on `k` are round. At a sharp corner the extraction can choose another
# triangle for a very small change, and the law is about the form.
_ROUND = ["sphere(0.3) |> move((0.35, 0, 0))", "sphere(0.25) |> move((-0.17, 0.3, 0))",
          "sphere(0.2) |> move((-0.17, -0.3, 0))"]


# Flat pieces: the union has the exact faces, and the blend samples the same ones.
_FLAT = ["cube(1)", "(cube(0.7) |> rotz(0.4) |> move((0.5, 0.2, 0.3)))"]
_TWO = "law = shape {{\n  part p = {}\n}}\n"


def _blend(order, inner: float, outer: float = 0.3, of=_THREE) -> str:
    a, b, c = (of[i] for i in order)
    return f"law = shape {{\n  part p = smoothmin(smoothmin({a}, {b}, k: {inner}), {c}, k: {outer})\n}}\n"


SAME_FORM = {
    "a blend of three pieces in two orders": (_blend((0, 1, 2), 0.3), _blend((2, 0, 1), 0.3), 1e-4),
    "a nested blend, just below equal k": (
        _blend((0, 1, 2), 0.3, of=_ROUND), _blend((0, 1, 2), 0.29999, of=_ROUND), 1e-4),
    "a nested blend, just above equal k": (
        _blend((0, 1, 2), 0.3, of=_ROUND), _blend((0, 1, 2), 0.30001, of=_ROUND), 1e-4),
    "a blend with k: 0 is the union": (
        _TWO.format("smoothmin({}, {}, k: 0)".format(*_FLAT)), _TWO.format("{} ∪ {}".format(*_FLAT)), TOL),
    "a blend goes to the union with k": (      # the lattice of the blend rounds an edge
        _TWO.format("smoothmin({}, {}, k: 0)".format(*_FLAT)),
        _TWO.format("smoothmin({}, {}, k: 0.000001)".format(*_FLAT)), 1e-3),
}

# A section on a straight rail is an extrusion, and `rail @ s` is the
# frame that carries the section there (op-sem, "The frame of a direction").
_L = "quad(0.3, 0.1) |> move((0.2, 0.05, 0))"        # no symmetry, so a turn shows
_RAILS = {"up": (0, 0, 1.2), "steep": (0.2, -0.3, 1.2), "sloped": (0.7, 0.4, 0.6),
          "level": (-0.8, 0.5, 0), "steep, down": (0.3, 0.1, -1.1), "down": (0, 0, -1.2)}
_ARCH = "arc((0, 0, 0), 0.5, 0, pi) |> rotx(pi / 2)"
_STANDS = {
    "sweep up a straight rail is an extrude": (
        f"a = shape {{ part p = sweep({_L}) along segment((0, 0, 0), (0, 0, 1.2)) }}\n",
        f"a = shape {{ part p = {_L} |> extrude(1.2) }}\n"),
    **{f"a section stands in `rail @ s`, {name}": (
        f"a = shape {{ part p = sweep({_L}) along segment((0, 0, 0), {to}) }}\n",
        f"a = shape {{\n  let r: Path = segment((0, 0, 0), {to})\n  part p = {_L} "
        f"|> extrude({math.hypot(*to)!r}) |> align(r @ 0)\n}}\n") for name, to in _RAILS.items()},
    "`frame(normal:)` is `rail @ s` of a straight rail": (
        f"a = shape {{\n  let r: Path = segment((0, 0, 0), (0.7, 0.4, 0.6))\n"
        f"  part p = {_L} |> extrude(0.2) |> align(r @ 0)\n}}\n",
        f"a = shape {{\n  part p = {_L} |> extrude(0.2) "
        f"|> align(frame(origin: (0, 0, 0), normal: (0.7, 0.4, 0.6)))\n}}\n"),
    **{f"a section with `up:` stands in the frame with the same `up:`, {name}": (
        f"a = shape {{ part p = sweep({_L}, up: (0.3, 1, 0.2)) along segment((0, 0, 0), {to}) }}\n",
        f"a = shape {{\n  part p = {_L} |> extrude({math.hypot(*to)!r}) "
        f"|> align(frame(origin: (0, 0, 0), normal: {to}, up: (0.3, 1, 0.2)))\n}}\n") for name, to in _RAILS.items()},
    "the copies on an arch turn with it": (
        f"a = shape {{\n  let r: Path = {_ARCH}\n  part p = map(count: 13) of {{ i: index -> "
        f"{_L} |> extrude(0.01) |> align(r @ (i / 12)) }}\n}}\n",
        f"a = shape {{\n  part p = map(count: 13) of {{ i: index -> {_L} |> extrude(0.01) "
        f"|> move((0.5, 0, 0)) |> roty(-pi * i / 12) }}\n}}\n"),
}
SAME_FORM |= {name: (*pair, TOL) for name, pair in _STANDS.items()}


# `bend` is a map of space (op-sem §3.6, "The bend"). Two kernels that agree can both be wrong,
# and each of these laws has an answer that comes from another construct.
_BAR = "(cube((1.4, 0.2, 0.1)) ∖ (cyl(0.05, 1) |> move((0.3, 0, 0))))"
_ARC = "arc((0, 0, 0), 1.2, 0, 1.4)"
_WAVE = "catmull([(0, 0, 0), (0.6, 0.2, 0), (1.2, -0.1, 0), (1.8, 0.3, 0)])"
_part = "a = shape {{\n  let r: Path = {}\n  part p = {}\n}}\n".format
SAME_FORM |= {
    "a bend along the X axis changes nothing": (
        _part("segment((-1, 0, 0), (1, 0, 0))", _BAR),
        _part("segment((-1, 0, 0), (1, 0, 0))", f"{_BAR} |> bend(along: r)"), TOL),
    "a bend along a line is a motion": (
        _part("segment((0, 0, 0), (0, 2, 0))", f"{_BAR} |> rotz(90°) |> move((0, 1, 0))"),
        _part("segment((0, 0, 0), (0, 2, 0))", f"{_BAR} |> bend(along: r)"), TOL),
    "a bend of a cut is the cut of two bends": (
        _part(_ARC, "(cube((1.4, 0.2, 0.1)) ∖ (cube((0.2, 0.1, 1)) |> move((0.3, 0, 0)))) |> bend(along: r)"),
        _part(_ARC, "(cube((1.4, 0.2, 0.1)) |> bend(along: r)) ∖ (cube((0.2, 0.1, 1)) |> move((0.3, 0, 0)) |> bend(along: r))"),
        1e-3),
    "a bend of a union is the union of two bends": (
        _part(_ARC, "(cube((1.4, 0.2, 0.1)) ∪ (cube((0.2, 0.4, 0.3)) |> move((0.3, 0, 0)))) |> bend(along: r)"),
        _part(_ARC, "(cube((1.4, 0.2, 0.1)) |> bend(along: r)) ∪ (cube((0.2, 0.4, 0.3)) |> move((0.3, 0, 0)) |> bend(along: r))"),
        1e-3),
    "a cut after a bend changes nothing far from it": (
        _part(_ARC, f"({_BAR} |> bend(along: r)) ∩ halfspace(normal: (0, 1, 0), at: (0, 0.4, 0))"),
        _part(_ARC, f"(({_BAR} |> bend(along: r)) ∖ (cyl(0.03, 1) |> move((1.19, 0.15, 0)))) "
                    "∩ halfspace(normal: (0, 1, 0), at: (0, 0.4, 0))"), TOL),
    **{f"a bar of `length(r)` bent along r is the sweep of its section, {name}": (
        _part(path, "sweep(quad(0.1, 0.06)) along r"),
        _part(path, "cube((length(r), 0.1, 0.06)) |> bend(along: r)"), 2e-3) for name, path in
       {"an arc": _ARC, "a wave": _WAVE, "a wave in space": _WAVE.replace("-0.1, 0)", "-0.1, 0.4)")}.items()},
}
# A solid whose section has its centre on the path keeps its volume (Pappus), and stays closed. The
# chords of the path are shorter than the path, so the law reads the finest mesh.
SAME_VOLUME = {
    f"{solid}, {name}": (_part(path, solid), _part(path, f"({solid}) |> bend(along: r)"))
    for solid in (_BAR, "sphere(0.12)", "cyl(0.1, 1.2) |> roty(90°)", "cone(0.12, 1, 0.05) |> roty(90°)",
                  "cube((3, 0.2, 0.1)) |> round(0.03)", "hull([sphere(0.12), sphere(0.06) |> move((0.8, 0, 0))])")
    for name, path in {"an arc": _ARC, "a wave": _WAVE, "a circle": "circle(1)",
                       "a wave in space": _WAVE.replace("-0.1, 0)", "-0.1, 0.4)")}.items()}


def _open_edges(model: dict) -> int:
    """The edges that do not have a partner in the other direction. The GLB splits a point at a
    crease, so points at one place are one point."""
    n: dict = {}
    for tris in model.values():
        for t in tris:
            q = [tuple(round(c, 6) for c in p) for p in t]
            for a, b in zip(q, q[1:] + q[:1]):
                if a != b:
                    n[a, b] = n.get((a, b), 0) + 1
    return sum(1 for (a, b), k in n.items() if n.get((b, a), 0) != k)


def _same_volume(a: dict, b: dict) -> str | None:
    va, vb = (sum(m["volume"][0] for m in measure(x).values()) for x in (a, b))
    if abs(va - vb) > 1.5e-3 * va:
        return f"the volume is {vb:.6f}, and {va:.6f} before the bend"
    lost = _open_edges(b)
    return f"{lost} edges are open" if lost else None


# `∅` that a boolean leaves, and not the one of the text (AF-506). `_FAR` keeps the model from being
# empty, because an export of nothing is an error.
_NONE = "(cube(1) ∩ (cube(1) |> move((5, 0, 0))))"
_FAR = "(cube(0.2) |> move((3, 0, 0)))"
_X = "(cyl(0.3, 0.8) |> rotx(0.4))"
SAME_FORM |= {
    f"EMPTY. {name}": (_TWO.format(f"{_FAR} ∪ ({got})"), _TWO.format(f"{_FAR} ∪ {want}" if want else _FAR), TOL)
    for name, got, want in (
        ("∅ ∩ x = ∅", f"{_NONE} ∩ {_X}", None), ("x ∩ ∅ = ∅", f"{_X} ∩ {_NONE}", None),
        ("∅ ∖ x = ∅", f"{_NONE} ∖ {_X}", None), ("x ∖ ∅ = x", f"{_X} ∖ {_NONE}", _X),
        ("∅ ∪ x = x", f"{_NONE} ∪ {_X}", _X))
}


def _scale(k):
    return [[k, 0, 0, 0], [0, k, 0, 0], [0, 0, k, 0], [0, 0, 0, 1]]


_FLIP = [[-1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]]


def programs(op: Op, seed: int) -> dict[str, tuple[str, list | None]]:
    """law -> (program, the matrix that takes the first program to it)."""
    r = random.Random(f"{op.name} {seed}")
    still = {"dx": 0, "dy": 0, "dz": 0}
    nums = {"a": round(r.uniform(0.35, 0.8), 2), "r": round(r.uniform(0.06, 0.12), 3)}
    pipe, mat = motion(r)
    d = tuple(round(r.uniform(-1, 1), 2) for _ in range(3))
    k = round(r.uniform(0.6, 2.2), 2)

    def unit(form: str, finish: str, move: str = "", at: dict = still) -> str:
        cutter = "  let c: Solid = cyl({r}, 9) |> move(({dx}, {dy}, {dz}))\n" if "c)" in finish else ""
        rest = "".join(f"  {ln}\n" for ln in finish.split("\n") if ln)
        text = f"unit = shape {{{{\n  let s: Solid = {op.base}{move}\n{cutter}  part p = {form}\n{rest}}}}}\n"
        return text.format(**nums, **at)

    whole = unit(op.op, op.finish)
    law = lambda tail: f"{whole}law = shape {{\n  part q = {tail}\n}}\n"
    out = {"base": (law("unit()"), None),
           "POSE, a motion": (law(f"unit(){pipe}"), mat),
           "POSE, a scale": (law(f"unit() |> scale({k})"), _mul(_scale(k), _shift((0, 0, 0)))),
           "POSE, a mirror": (law("mirror(axis: x) of { unit() |> move((2, 0, 0)) }"), None)}
    if op.inside:
        out["INSIDE, a motion"] = (unit(f"({op.op}){pipe}", op.finish)
                                   + "law = shape {\n  part q = unit()\n}\n", mat)
    if op.moved:
        out["MOVED"] = (unit(op.op, op.finish, f" |> move({d})", dict(zip(still, d))) + "law = shape {\n  part q = unit()\n}\n",
                        _shift(d))
    if op.works:
        out["WORKS"] = (unit("s", "") + "law = shape {\n  part q = unit()\n}\n", None)
    return out


# ------------------------------------------------------------------------------- the model
def triangles(glb: bytes) -> dict[tuple, list]:
    """material colour -> its triangles, in the axes of the language (the GLB is Y-up)."""
    n = struct.unpack_from("<I", glb, 12)[0]
    doc, blob = json.loads(glb[20:20 + n]), glb[20 + n + 8:]

    def read(i):
        a = doc["accessors"][i]
        v = doc["bufferViews"][a["bufferView"]]
        at = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        kind = {5126: "f", 5125: "I", 5123: "H", 5121: "B"}[a["componentType"]]
        width = {"SCALAR": 1, "VEC3": 3}[a["type"]]
        size = struct.calcsize(kind) * width
        step = v.get("byteStride") or size
        return [struct.unpack_from(f"<{width}{kind}", blob, at + j * step) for j in range(a["count"])]

    def matrix(node):
        if "matrix" in node:
            m = node["matrix"]
            return [[m[c * 4 + r] for c in range(4)] for r in range(4)]
        (x, y, z, w), t = node.get("rotation", (0, 0, 0, 1)), node.get("translation", (0, 0, 0))
        s = node.get("scale", (1, 1, 1))
        rot = [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
               [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
               [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
        return [[rot[i][j] * s[j] for j in range(3)] + [t[i]] for i in range(3)] + [[0, 0, 0, 1]]

    out: dict[tuple, list] = {}

    def walk(i, m):
        node = doc["nodes"][i]
        m = _mul(m, matrix(node))
        if "mesh" in node:
            for prim in doc["meshes"][node["mesh"]]["primitives"]:
                pts = [_pt(m, p) for p in read(prim["attributes"]["POSITION"])]
                pts = [(x, -z, y) for x, y, z in pts]
                mat = doc["materials"][prim["material"]] if "material" in prim else {}
                key = tuple(mat.get("pbrMetallicRoughness", {}).get("baseColorFactor", ()))
                idx = [i[0] for i in read(prim["indices"])]
                out.setdefault(key, []).extend(
                    (pts[idx[j]], pts[idx[j + 1]], pts[idx[j + 2]]) for j in range(0, len(idx), 3))
        for c in node.get("children", ()):
            walk(c, m)

    for root in doc["scenes"][doc.get("scene", 0)]["nodes"]:
        walk(root, _shift((0, 0, 0)))
    return out


_DIRS = [(x, y, z) for x in (-1, 0, 1) for y in (-1, 0, 1) for z in (-1, 0, 1)
         if (x, y, z) > (0, 0, 0)]


def measure(model: dict, m=None, flip: bool = False) -> dict:
    """What the laws compare. `m` moves the vertices first. `flip` turns each triangle over,
    for a matrix that reflects."""
    out = {}
    for key, tris in model.items():
        if m is not None:
            tris = [tuple(_pt(m, p) for p in t) for t in tris]
        area, vol, mid = 0.0, 0.0, [0.0, 0.0, 0.0]
        for a, b, c in tris:
            if flip:
                b, c = c, b
            u, v = [b[i] - a[i] for i in range(3)], [c[i] - a[i] for i in range(3)]
            n = (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
            s = math.hypot(*n) / 2
            area += s
            vol += sum(a[i] * n[i] for i in range(3)) / 6
            for i in range(3):
                mid[i] += s * (a[i] + b[i] + c[i]) / 3
        pts = [p for t in tris for p in t]
        hull = [f(sum(p[i] * d[i] for i in range(3)) for p in pts) for d in _DIRS for f in (min, max)]
        out[key] = {"area": [area], "volume": [vol],
                    "centroid": [x / area for x in mid] if area else mid, "extent": hull}
    return out


def _join(a: dict, b: dict) -> dict:
    return {k: [*a.get(k, ()), *b.get(k, ())] for k in {**a, **b}}


def difference(got: dict, law: dict, tol: float = TOL) -> str | None:
    if got.keys() != law.keys():
        return f"the materials are {sorted(got)}, the law says {sorted(law)}"
    for key in law:
        for what, want in law[key].items():
            for g, w in zip(got[key][what], want):
                if abs(g - w) > tol * max(1.0, abs(w)) * (10 if what == "centroid" else 3):
                    f = lambda v: tuple(round(x, 4) for x in v[:3])
                    return f"material {tuple(round(c, 2) for c in key[:3])}: the {what} is {f(got[key][what])}, the law says {f(want)}"
    return None


def _export(binary: str, path: str, src: str, *more: str) -> dict | str:
    """The triangles of the exported model, or the reason why there is none."""
    with open(path + ".aitna", "w") as fh:
        fh.write(src)
    p = subprocess.run([binary, "export", "glb", path + ".aitna", "-o", path + ".glb",
                        "--merge", "none", *more],
                       capture_output=True, text=True)
    if p.returncode:
        return f"it does not build: {p.stderr.strip()[-200:]}"
    with open(path + ".glb", "rb") as fh:
        return triangles(fh.read())


def judge(op: Op, seed: int, binary: str, tmp: str, stem: str) -> dict[str, tuple[str, str]]:
    """law -> (why it does not hold, the program)."""
    progs, models = programs(op, seed), {}
    bad: dict[str, tuple[str, str]] = {}
    for i, (law, (src, _)) in enumerate(progs.items()):
        model = _export(binary, os.path.join(tmp, f"{stem}_{i}"), src)
        if isinstance(model, str):
            bad[law] = (model, src)
        else:
            models[law] = model
    base = models.pop("base", None)
    if base is None:
        return bad
    if op.finish and len(base) < 2:
        bad["base"] = ("the finish paints nothing, so the laws say nothing", progs["base"][0])
    for law, model in models.items():
        src, mat = progs[law]
        if law == "WORKS":
            if difference(measure(model), measure(base)) is None:
                bad[law] = ("the operator changed nothing", src)
            continue
        if law == "POSE, a mirror":
            there = _shift((2, 0, 0))
            one = {k: [tuple(_pt(there, p) for p in t) for t in ts] for k, ts in base.items()}
            two = {k: [tuple(_pt(_FLIP, p) for p in (a, c, b)) for a, b, c in ts] for k, ts in one.items()}
            want = measure(_join(one, two))
        else:
            want = measure(base, mat)
        why = difference(measure(model), want, op.tol)
        if why:
            bad[law] = (why, src)
    return bad


# ------------------------------------------------------------------------------- a cut
CUTS = 120               # the programs of one seed
ONCE, BOX = "a cut leaves no face that lies double", "a cut stays in the box of its solid"


def cut_program(seed: int, i: int) -> tuple[str, str]:
    """Two bodies, and a bevel or a round of them in which `s` is the solid."""
    r = random.Random(f"cut {seed} {i}")
    u = r.uniform

    def body() -> str:
        rad, h = u(0.06, 0.12), u(0.12, 0.35)
        shape = r.choice((f"cyl({rad:.4f}, {h:.4f})", f"sphere({rad:.4f})", f"cone({rad:.4f}, {h:.4f})",
                          f"cube(({2 * rad:.4f}, {u(0.1, 0.25):.4f}, {h:.4f}))"))
        lean = r.choice((0.0, u(-0.6, 0.6)))
        return (f"({shape} |> rotx({r.choice((0, 1.5707963))}) |> roty({lean:.4f})"
                f" |> move(({u(-0.08, 0.08):.4f}, {u(-0.08, 0.08):.4f}, {u(-0.05, 0.05):.4f})))")

    op, width = r.choice(("bevel", "round")), u(0.001, 0.015)
    edges = r.choice((None, None, None, "direction: (0, 0, 1)", "normal: (0, 0, 1)", "normal: (1, 0, 0)"))
    cut = f"{op}({width:.4f})" if edges is None else f"{op}(edges(s, {edges}), radius: {width:.4f})"
    return f"{body()} {r.choice('∪∪∖')} {body()}", cut


def _realized(binary: str, path: str) -> list | None:
    """The triangles of the first part in f64, or `None`: no material, or a refusal."""
    p = subprocess.run([binary, "realize", "--json", path], capture_output=True, text=True)
    lines = p.stdout.splitlines()
    parts = json.loads(lines[0]).get("parts") if lines else None
    if not parts or not parts[0].get("triangles"):
        return None
    threes = lambda xs: xs if isinstance(xs[0], list) else [xs[i:i + 3] for i in range(0, len(xs), 3)]  # noqa: E731
    pos = [tuple(p) for p in threes(parts[0]["positions"])]
    return [tuple(pos[i] for i in t) for t in threes(parts[0]["triangles"])]


def _box(tris: list) -> list[float]:
    """The greatest `x`, `-x`, `y`, `-y`, `z`, `-z`."""
    return [max(s * p[k] for t in tris for p in t) for k in range(3) for s in (1.0, -1.0)]


def doubled(tris: list) -> int:
    """The pairs of triangles that share an edge and look opposite ways. A triangle with a height
    below 1e-5 of the solid does not count: its normal is the rounding of its points."""
    b = _box(tris)
    size = math.hypot(b[0] + b[1], b[2] + b[3], b[4] + b[5])
    normals, side = [], {}
    for i, (a, q, e) in enumerate(tris):
        u, w = [q[k] - a[k] for k in range(3)], [e[k] - a[k] for k in range(3)]
        n = (u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0])
        long, twice = max(math.hypot(*u), math.hypot(*w), math.dist(q, e)), math.hypot(*n)
        normals.append([x / twice for x in n] if twice > 1e-5 * size * long else None)
        for edge in ((a, q), (q, e), (e, a)):       # by place: one point can have two names
            side[edge] = i
    pairs = ((normals[i], normals[side[b, a]]) for (a, b), i in side.items() if i < side.get((b, a), -1))
    return sum(1 for m, n in pairs if m and n and sum(x * y for x, y in zip(m, n)) < -0.9999)


def cut_faults(binary: str, tmp: str, seed: int, i: int) -> dict[str, tuple[str, str]] | None:
    """law -> (why it does not hold, the program). `None`: the cut has no mesh to read."""
    solid, cut = cut_program(seed, i)
    src, tris = {}, {}
    for name, part in (("plain", "s"), ("cut", f"s |> {cut}")):
        src[name] = f"t = shape {{\n  let s = {solid}\n  part p = {part}\n}}\n"
        path = os.path.join(tmp, f"c{seed}_{i}_{name}.aitna")
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(src[name])
        tris[name] = _realized(binary, path)
        if tris[name] is None:
            return None
    said = subprocess.run([binary, "review", "--json", path], capture_output=True, text=True).stdout
    json.loads(said)                                 # a review that fails is no silent "no message"
    bad = {}
    if "W-CUT-WIDE" not in said:
        if "W-CUT-NARROW" not in said and (n := doubled(tris["cut"])):
            bad[ONCE] = (f"{n} doubled faces, and no message", src["cut"])
        out = max(a - b for a, b in zip(_box(tris["cut"]), _box(tris["plain"])))
        if out > 5e-5:
            bad[BOX] = (f"the cut leaves the box of the solid by {out:.2g}", src["cut"])
    return bad


def run(binary: str, seeds: list[int], verbose: bool = False) -> dict[tuple[str, str], str]:
    """`{(operator: law, "rust"): the first broken law}`."""
    bad: dict[tuple[str, str], str] = {}
    with tempfile.TemporaryDirectory(prefix="aitna_mesh_laws_") as tmp, \
            concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        cuts = [(s, i, pool.submit(cut_faults, binary, tmp, s, i)) for s in seeds for i in range(CUTS)]
        jobs = [(op, s, pool.submit(judge, op, s, binary, tmp, f"{i}_{s}"))
                for i, op in enumerate(OPS) for s in seeds[:op.seeds]]
        for op, s, job in jobs:
            for law, (why, src) in job.result().items():
                if bad.setdefault((f"{op.name}: {law}", "rust"), f"seed {s}: {why}").startswith(f"seed {s}:") and verbose:
                    print(f"{op.name}: {law}\n  {why}\n{src}")
        read = 0
        for s, i, job in cuts:
            faults = job.result()
            read += faults is not None
            for law, (why, src) in (faults or {}).items():
                bad.setdefault((law, "rust"), f"seed {s}, program {i}: {why}")
                if verbose:
                    print(f"{law}\n  seed {s}, program {i}: {why}\n{src}")
        if 2 * read < len(cuts):
            bad[ONCE, "rust"] = f"only {read} of {len(cuts)} cuts have a mesh, so the law says too little"
        for i, (name, pair) in enumerate(SAME_PAINT.items()):
            a, b = (_export(binary, os.path.join(tmp, f"p{i}_{k}"), src) for k, src in enumerate(pair))
            why = next((m for m in (a, b) if isinstance(m, str)), None) \
                or ("the finish paints nothing" if len(a) < 2 else difference(measure(b), measure(a)))
            if why:
                bad[name, "rust"] = why
                if verbose:
                    print(f"{name}\n  {why}\n{pair[1]}")
        for i, (name, (a, b, tol)) in enumerate(SAME_FORM.items()):
            a, b = (_export(binary, os.path.join(tmp, f"f{i}_{k}"), src) for k, src in enumerate((a, b)))
            why = next((m for m in (a, b) if isinstance(m, str)), None) or difference(measure(b), measure(a), tol)
            if why:
                bad[name, "rust"] = why
                if verbose:
                    print(f"{name}\n  {why}")
        for i, (name, pair) in enumerate(SAME_VOLUME.items()):
            a, b = (_export(binary, os.path.join(tmp, f"v{i}_{k}"), src, "--geometry-detail", "high") for k, src in enumerate(pair))
            why = next((m for m in (a, b) if isinstance(m, str)), None) or _same_volume(a, b)
            if why:
                bad[f"bend keeps the volume: {name}", "rust"] = why
                if verbose:
                    print(f"bend keeps the volume: {name}\n  {why}")
        said = list(pool.map(lambda s: box_law(binary, tmp, s), range(BOXES)))
        wrong = next((w for w in said if w), None)
        if wrong is None and said.count("") * 2 > BOXES:
            wrong = f"{said.count('')} of {BOXES} random solids have no exact box"
        if wrong:
            bad["BOX. bounds(X)", "rust"] = wrong
    return bad


def box_law(binary: str, tmp: str, seed: int) -> str | None:
    """Why `bounds(X)` is not the box of the model of `X`. The empty text is a refusal."""
    from aitna import fuzz_sorts
    x = fuzz_sorts.solid(random.Random(f"box {seed}"))
    model, box = (_export(binary, os.path.join(tmp, f"box{seed}_{k}"), _TWO.format(e))
                  for k, e in enumerate((x, f"bounds({x})")))
    if isinstance(box, str):
        return "" if "prints the size of the mesh" in box or isinstance(model, str) else f"{box}\n{x}"
    if isinstance(model, str):
        return ""       # a shape that the realizer refuses, for a reason of its own

    def ends(m):
        pts = [p for tris in m.values() for t in tris for p in t]
        return [f(p[i] for p in pts) for i in range(3) for f in (min, max)]
    a, b = ends(model), ends(box)
    size = max(b[i + 1] - b[i] for i in (0, 2, 4))
    # A chord of a round part, and a cut that is oblique to it. The mesh of a blend comes from a lattice,
    # which rounds off a sharp rim.
    near = 0.06 if any(w in x for w in ("fillet", "smoothmin", "offset")) else 0.01
    return None if all(abs(u - v) < near * size for u, v in zip(a, b)) else f"{a} is not {b}\n{x}"


BOXES = 48


def laws() -> int:
    cuts = 3  # ONCE, BOX of a cut, and BOX of `bounds`
    return sum(len(programs(op, 0)) - 1 for op in OPS) + len(SAME_PAINT) + len(SAME_FORM) + len(SAME_VOLUME) + cuts
