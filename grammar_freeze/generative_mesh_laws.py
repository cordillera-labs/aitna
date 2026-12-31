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


def _export(binary: str, path: str, src: str) -> dict | str:
    """The triangles of the exported model, or the reason why there is none."""
    with open(path + ".aitna", "w") as fh:
        fh.write(src)
    p = subprocess.run([binary, "export", "glb", path + ".aitna", "-o", path + ".glb",
                        "--merge", "none"],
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


def run(binary: str, seeds: list[int], verbose: bool = False) -> dict[tuple[str, str], str]:
    """`{(operator: law, "rust"): the first broken law}`."""
    bad: dict[tuple[str, str], str] = {}
    with tempfile.TemporaryDirectory(prefix="aitna_mesh_laws_") as tmp, \
            concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        jobs = [(op, s, pool.submit(judge, op, s, binary, tmp, f"{i}_{s}"))
                for i, op in enumerate(OPS) for s in seeds[:op.seeds]]
        for op, s, job in jobs:
            for law, (why, src) in job.result().items():
                if bad.setdefault((f"{op.name}: {law}", "rust"), f"seed {s}: {why}").startswith(f"seed {s}:") and verbose:
                    print(f"{op.name}: {law}\n  {why}\n{src}")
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
    return sum(len(programs(op, 0)) - 1 for op in OPS) + len(SAME_PAINT) + len(SAME_FORM) + 1
