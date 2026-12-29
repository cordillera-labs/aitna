#!/usr/bin/env python3
"""
generative_field_laws — the laws of the field algebra, on the features that exist now.

A field is a function `f : D → V`. The plan `agent-plans/2026-12-29-field-sort.md` states
its laws, and three present features can already break them: the booleans, the blends and the
textures. The word `field` is not in the language, so each law reads a present program.

SOLIDS. Let `d_s` be the signed Euclidean distance to a solid `s`, negative inside. For a
sphere, a box and a cylinder, moved by a rigid motion, this module has `d_s` as a formula, so
the EXPECTED solid needs no kernel. The exported mesh is compared with it in two ways:

  zero set    each vertex `v` of the mesh has `|F(v)| ≤ tol`
  membership  a random point `x` with `|F(x)| > tol` is in the mesh if and only if `F(x) < 0`

  ORDER ∪, ∩, ∖   `F = min(d_a, d_b)`, `max(d_a, d_b)`, `max(d_a, −d_b)`
  GROWTH          `F = d − r` for `offset`, where `d` is a true distance on that side
  BLEND ≤ min     a blend contains the union, and stays within `k/4` of it
  FORMULA         the blend is `min − h²k/4 · gate`, the formula of `sdf.rs::smin`
  SYMMETRY        the order of the operands does not change the solid
  PULLBACK        moved operands give the moved blend; a scale by `s` scales `k` too
  LIMIT           `k: 0` is the union

TEXTURES. The two kernels sample random trees at random surface samples
(`aitna textures --tree`, and `aitna/texfield.py`):

  POINTWISE       `(f ∘ g)(x) = f(x) ∘ g(x)` for `*`, `+`, `-`, `mix`, and the three maps
  RING, MODULE    commutative, associative, distributive, with the units 0 and 1
  LATTICE         `clamp` keeps the order `f ≤ g`, and applies twice as it applies once
  PULLBACK        a rigid shift of the part, or a change of its unit, carries the value
  READS           a texture names its inputs, and with none it is one value
  CUT             a cut of the part does not change the value at a point that stays

`generative_laws` runs these laws, and its `KNOWN` has the reason of each law that fails.
"""
from __future__ import annotations

import concurrent.futures
import json
import math
import os
import random
import subprocess
import tempfile

from grammar_freeze.generative_laws import _mul, _pt, _shift, motion
from grammar_freeze.generative_mesh_laws import _export, _scale, difference, measure

# the facets of a unit sphere are this far inside it: a 32-gon, along and around (`SPH_SEG`)
SAG = 2 * (1 - math.cos(math.pi / 32))


# ------------------------------------------------------------------------ solids with a formula
def _inverse(m, p):
    """`m⁻¹ · p` for a rigid `m`."""
    q = [p[i] - m[i][3] for i in range(3)]
    return [sum(m[k][i] * q[k] for k in range(3)) for i in range(3)]


class Ball:
    """One operand: its text, its distance, and a bound of the sag of its facets."""

    def __init__(self, r: random.Random, near=None, kinds=("sphere", "sphere", "cube", "cyl")):
        self.kind = r.choice(kinds)
        a, b, c = (round(r.uniform(0.25, 0.4), 2) for _ in range(3))
        self.size = {"sphere": (a,), "cube": (2 * a, 2 * b, 2 * c), "cyl": (a, 2 * b)}[self.kind]
        # a turn about the centre, and then a place that overlaps `near`
        spin = round(r.uniform(-3, 3), 2)
        at = tuple(round((near.at[i] if near else 0) + r.uniform(-0.28, 0.28) * (near is not None), 2)
                   for i in range(3))
        self.at, self.pipe = at, f" |> rotx({spin}) |> move({at})"
        cos, sin = math.cos(spin), math.sin(spin)
        self.mat = _mul(_shift(at), [[1, 0, 0, 0], [0, cos, -sin, 0], [0, sin, cos, 0], [0, 0, 0, 1]])
        self.sag = SAG * a if self.kind != "cube" else 0.0

    def text(self, tail: str = "") -> str:
        size = str(self.size) if self.kind == "cube" else ", ".join(map(str, self.size))
        return f"({self.kind}({size}){self.pipe}{tail})"

    def __call__(self, p) -> float:
        x, y, z = _inverse(self.mat, p)
        if self.kind == "sphere":
            return math.hypot(x, y, z) - self.size[0]
        if self.kind == "cube":
            q = [abs(v) - s / 2 for v, s in zip((x, y, z), self.size)]
        else:
            q = [math.hypot(x, y) - self.size[0], abs(z) - self.size[1] / 2]
        return math.hypot(*(max(v, 0.0) for v in q)) + min(max(q), 0.0)


def blend(k: float):
    """`sdf.rs::smin` at one point. The last factor is the gate: it is 1 inside both operands,
    and `1 − min/k` outside, so it makes the bulge smaller by at most a fifth."""
    def f(a: float, b: float) -> float:
        low, h = min(a, b), max(k - abs(a - b), 0.0) / k
        return low - h * h * k / 4 * min(max((k - low) / k, 0.0), 1.0)
    return f


# ------------------------------------------------------------------------ membership in a mesh
class Inside:
    """Is a point in a closed mesh? The signed crossings of a ray along +z, over a table of
    the triangles by their (x, y) cell."""

    def __init__(self, tris: list, n: int = 48):
        pts = [p for t in tris for p in t]
        self.lo = [min(p[i] for p in pts) for i in (0, 1)]
        self.step = [max((max(p[i] for p in pts) - self.lo[i]) / n, 1e-9) for i in (0, 1)]
        self.cells: dict[tuple[int, int], list] = {}
        for t in tris:
            (x0, x1), (y0, y1) = (
                (self._cell(min(p[i] for p in t), i), self._cell(max(p[i] for p in t), i)) for i in (0, 1))
            for i in range(x0, x1 + 1):
                for j in range(y0, y1 + 1):
                    self.cells.setdefault((i, j), []).append(t)

    def _cell(self, v: float, i: int) -> int:
        return math.floor((v - self.lo[i]) / self.step[i])

    def __contains__(self, p) -> bool:
        x, y, z = p
        wind = 0
        for a, b, c in self.cells.get((self._cell(x, 0), self._cell(y, 1)), ()):
            u = (b[0] - x) * (c[1] - y) - (b[1] - y) * (c[0] - x)
            v = (c[0] - x) * (a[1] - y) - (c[1] - y) * (a[0] - x)
            w = (a[0] - x) * (b[1] - y) - (a[1] - y) * (b[0] - x)
            if (u > 0) == (v > 0) == (w > 0) and u + v + w:
                if (u * a[2] + v * b[2] + w * c[2]) / (u + v + w) > z:
                    wind += 1 if u > 0 else -1
        return wind != 0


def zero_set(tris: list, field, tol: float, box: tuple, r: random.Random,
             upper=None, lower=None) -> str | None:
    """Why the mesh is not the solid `{field ≤ 0}`. With `lower` and `upper`, the mesh must
    lie between `{upper ≤ 0}` and `{lower ≤ 0}` in place of an equality."""
    upper, lower = upper or field, lower or field
    if not tris:
        return "the mesh is empty"
    for v in {p for t in tris for p in t}:
        if lower(v) > tol or (upper is lower and upper(v) < -tol):
            return f"the vertex {tuple(round(c, 4) for c in v)} has the field value {lower(v):.4f}, more than {tol:.4f} from 0"
    mesh, (lo, hi) = Inside(tris), box
    for _ in range(1500):
        p = tuple(r.uniform(a, b) for a, b in zip(lo, hi))
        there = p in mesh
        if there and lower(p) > tol or not there and upper(p) < -tol:
            return (f"the point {tuple(round(c, 4) for c in p)} is {'in' if there else 'out of'} the "
                    f"mesh, and the field value is {(lower if there else upper)(p):.4f}")
    return None


# ------------------------------------------------------------------------------ the solid laws
def _shape(expr: str) -> str:
    return f"law = shape {{\n  part p = {expr}\n}}\n"


def solid_laws(seed: int) -> list[tuple[str, tuple[str, ...], object]]:
    """`(law, its programs, judge)`. The judge takes one triangle list for each program."""
    r = random.Random(f"field {seed}")
    a = Ball(r)
    b = Ball(r, a)
    u = Ball(r, a, ("sphere",))
    v = Ball(r, u, ("sphere",))
    k = round(r.uniform(0.2, 0.35), 2)
    grow = round(r.uniform(0.05, 0.1), 3)
    pipe, mat = motion(r)
    s = round(r.uniform(0.6, 2.2), 2)
    sag = a.sag + b.sag
    # the largest half diagonal is below 0.7, and the grid of a blend has the cell `0.18 k`
    cell, box = 0.18 * k, (tuple(v - 1.2 for v in a.at), tuple(v + 1.2 for v in a.at))
    ground = lambda f, tol, **kw: lambda m: zero_set(m, f, tol, box, random.Random(seed), **kw)
    union = lambda p: min(a(p), b(p))
    f = blend(k)
    A, B = a.text(), b.text()
    one = f"smoothmin({A}, {B}, k: {k})"
    back = lambda p: _inverse(mat, p)

    def same(m=None, tol=1e-4):
        return lambda x, y: difference(measure({(): y}), measure({(): x}, m), tol)

    def moved(m):
        # the grid does not turn with the operands, so the samples of the surface differ
        far = [tuple(back(p)) for t in m for p in t]
        tris = [tuple(far[i:i + 3]) for i in range(0, len(far), 3)]
        return zero_set(tris, lambda p: f(a(p), b(p)), 0.7 * cell + sag, box, random.Random(seed))

    tiny = sag + 1e-6
    out = [
        ("ORDER, ∪ is min", (f"{A} ∪ {B}",), ground(union, tiny)),
        ("ORDER, ∩ is max", (f"{A} ∩ {B}",), ground(lambda p: max(a(p), b(p)), tiny)),
        ("ORDER, ∖ is max with the complement", (f"{A} ∖ {B}",),
         ground(lambda p: max(a(p), -b(p)), tiny)),
        ("GROWTH, outward on a union", (f"({A} ∪ {B}) |> offset({grow})",),
         ground(lambda p: union(p) - grow, sag + 0.02)),
        ("GROWTH, inward on an intersection", (f"({A} ∩ {B}) |> offset({-grow / 2})",),
         ground(lambda p: max(a(p), b(p)) + grow / 2, sag + 0.02)),
        ("BLEND ≤ min, and within k/4", (one,),
         ground(None, 0.7 * cell + sag, upper=union, lower=lambda p: union(p) - k / 4)),
        # spheres only: a grid rounds a sharp edge, and the gate moves the surface by 0.05 k
        ("FORMULA of the blend", (f"smoothmin({u.text()}, {v.text()}, k: 0.5)",),
         ground(lambda p: blend(0.5)(u(p), v(p)), 0.15 * 0.18 * 0.5 + SAG * 0.4)),
        ("SYMMETRY of the blend", (one, f"smoothmin({B}, {A}, k: {k})"), same()),
        ("PULLBACK of the blend, a motion", (f"smoothmin({a.text(pipe)}, {b.text(pipe)}, k: {k})",), moved),
        ("PULLBACK of the blend, a scale",
         (one, f"smoothmin({a.text(f' |> scale({s})')}, {b.text(f' |> scale({s})')}, k: {round(k * s, 6)})"),
         same(_scale(s), 1e-3)),
        ("LIMIT, a blend with k: 0 is the union", (f"smoothmin({A}, {B}, k: 0)",), ground(union, tiny)),
        ("WELD with a fillet contains the union", (f"weld([{A}, {B}], fillet: 0.06)",),
         ground(None, 0.05 * 0.35 + sag, upper=union, lower=lambda p: union(p) - 0.06)),
    ]
    if seed == 0:       # each program takes some seconds
        nest = "smoothmin(smoothmin({}, {}, k: 0.3), {}, k: 0.3)"
        S = [f"(sphere(0.3) |> move({p}))" for p in ((0, 0, 0), (0.5, 0, 0), (0.25, 0.45, 0.1))]
        out.append(("SYMMETRY of three blended solids",
                    (nest.format(*S), nest.format(S[1], S[2], S[0])), same(None, 1e-3)))
    return out


# ---------------------------------------------------------------------------- the texture laws
_KINDS = ("checker", "grid", "dots", "voronoi", "wave", "noise", "gradient")


def _leaf(r: random.Random, colour: bool = False, pitch: bool | None = None) -> dict:
    pitch = r.random() < 0.5 if pitch is None else pitch
    size = {"pitch": round(r.uniform(0.1, 0.5), 2)} if pitch else {"scale": round(r.uniform(1.5, 7), 1)}
    colours = [[round(r.random(), 2) for _ in range(3)] for _ in range(2)] if colour else []
    return {"$": "TextureDef", "pattern": r.choice(_KINDS), "colours": colours, **size,
            **({} if colour else {"range": [0, 1]})}


def _op(op: str, *args) -> dict:
    return {"$": "TexOp", "op": op, "args": list(args)}


def _tree(r: random.Random, depth: int = 2) -> dict:
    """A random scalar tree."""
    if depth == 0 or r.random() < 0.3:
        return _leaf(r)
    op = r.choice(("mul", "add", "sub", "mix", "smoothstep", "clamp", "remap"))
    if op in ("smoothstep", "clamp", "remap"):
        lo = round(r.uniform(0, 0.4), 2)
        return _op(op, _tree(r, depth - 1), lo, round(lo + r.uniform(0.2, 0.6), 2))
    return _op(op, *(_tree(r, depth - 1) for _ in range(3 if op == "mix" else 2)))


def _resize(v, s: float):
    """`v` with the pitch of each leaf times `s`."""
    if isinstance(v, dict) and v["$"] == "TexOp":
        return {**v, "args": [_resize(a, s) for a in v["args"]]}
    return {**v, "pitch": v["pitch"] * s} if isinstance(v, dict) and "pitch" in v else v


_BOX = ([-0.5, -0.75, -1.0], [1.0, 1.5, 2.0])


class Sampled:
    """One law of textures: the trees, each with its box and its points, and the equation of
    their values. The numbers are dyadic where a map must be exact."""

    def __init__(self, name: str, trees: list, law, tol: float = 1e-12):
        self.name, self.trees, self.law, self.tol = name, trees, law, tol


def texture_laws(seed: int) -> list[Sampled]:
    r = random.Random(f"texture {seed}")
    f, g, h = _tree(r), _tree(r), _tree(r)
    c, d = _leaf(r, colour=True), _leaf(r, colour=True)
    lo, hi = round(r.uniform(0, 0.4), 2), round(r.uniform(0.5, 1), 2)
    pts = [[lo_ + r.randint(1, 1023) / 1024 * w for lo_, w in zip(*_BOX)] for _ in range(40)]
    at = lambda *trees: [(t, _BOX, pts) for t in trees]
    lum = lambda v: 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
    each = lambda fn: lambda *v: [fn(*x) for x in zip(*v)]
    step = lambda v: (lambda u: u * u * (3 - 2 * u))(min(max((v - lo) / (hi - lo), 0.0), 1.0))
    out = [
        Sampled("POINTWISE, *", at(_op("mul", f, c), f, c), each(lambda x, y: x * y)),
        Sampled("POINTWISE, +", at(_op("add", c, d), c, d), each(lambda x, y: x + y)),
        Sampled("POINTWISE, -", at(_op("sub", f, g), f, g), each(lambda x, y: x - y)),
        Sampled("POINTWISE, mix", at(_op("mix", c, d, f), c, d, f),
                lambda x, y, m: [p + lum(m) * (q - p) for p, q in zip(x, y)]),
        Sampled("POINTWISE, clamp", at(_op("clamp", f, lo, hi), f),
                lambda x: [min(max(lum(x), lo), hi)] * 3),
        Sampled("POINTWISE, smoothstep", at(_op("smoothstep", f, lo, hi), f), lambda x: [step(lum(x))] * 3),
        Sampled("POINTWISE, remap", at(_op("remap", c, lo, hi), c), each(lambda x: lo + (hi - lo) * x)),
        Sampled("RING, * commutes", at(_op("mul", f, g), _op("mul", g, f)), lambda x: x),
        Sampled("RING, + associates", at(_op("add", _op("add", f, g), h), _op("add", f, _op("add", g, h))), lambda x: x),
        Sampled("RING, * distributes", at(_op("mul", f, _op("add", g, h)),
                                          _op("add", _op("mul", f, g), _op("mul", f, h))), lambda x: x),
        Sampled("RING, the units", at(_op("add", _op("mul", 1.0, f), 0.0), f), lambda x: x),
        Sampled("MODULE, a scalar on a sum of colours",
                at(_op("mul", f, _op("add", c, d)), _op("add", _op("mul", f, c), _op("mul", f, d))), lambda x: x),
        Sampled("RING, constants fold", at(_op("mul", lo, _op("add", hi, 0.5)), lo * (hi + 0.5)), lambda x: x),
        Sampled("MIX, the ends", at(_op("mix", c, d, 0.0), c), lambda x: x),
        Sampled("MIX, one minus the mask", at(_op("mix", c, d, f), _op("mix", d, c, _op("sub", 1.0, f))), lambda x: x),
        Sampled("SUGAR, `range:` of a leaf is `remap`",
                at({**(p := _leaf(r)), "range": [lo, hi]}, _op("remap", p, lo, hi)), lambda x: x),
        Sampled("LATTICE, clamp twice is clamp once",
                at(_op("clamp", _op("clamp", f, lo, hi), lo, hi), _op("clamp", f, lo, hi)), lambda x: x),
    ]
    # the part and its box move together: `scale:` reads the box, and the shift is a dyadic
    # number of units. A `pitch:` leaf reads the position, and a placement does not change it
    # (op-sem §3.8), so this law is of the leaves with `scale:`.
    scaled = _op("mul", _leaf(r, pitch=False), _leaf(r, pitch=False))
    metric = _op("add", _leaf(r, pitch=True), _leaf(r, pitch=True))
    shift = [r.randint(-8, 8) / 4 for _ in range(3)]
    to = ([x + y for x, y in zip(_BOX[0], shift)], _BOX[1])
    out.append(Sampled("PULLBACK, a shift of the box", [
        (scaled, to, [[x + y for x, y in zip(p, shift)] for p in pts]), (scaled, _BOX, pts)], lambda x: x, 1e-9))
    for name, tree in (("`scale:`", scaled), ("`pitch:`", metric)):
        out.append(Sampled(f"PULLBACK, a change of the unit, {name}", [
            (_resize(tree, 4.0), ([4 * x for x in _BOX[0]], [4 * x for x in _BOX[1]]), [[4 * x for x in p] for p in pts]),
            (tree, _BOX, pts)], lambda x: x, 1e-9))
        # the upper half of the part is cut away, and each point below the cut stays
        low = [[p[0], p[1], p[2] / 2 - 0.5] for p in pts]
        out.append(Sampled(f"CUT, {name}", [
            (tree, (_BOX[0], [_BOX[1][0] / 2, _BOX[1][1], _BOX[1][2] / 2]), low), (tree, _BOX, low)], lambda x: x, 1e-9))
    return out


def _python_values(tree, box, pts) -> list:
    from grammar_freeze import texture_equiv as TE
    node = TE.build_tree(tree)
    return [TE.sample_tree3(node, p, *box) for p in pts]


def _rust_values(binary: str, tmp: str, cases: list) -> list[dict]:
    """The record of each case: its `values`, and the inputs that it `reads`."""
    path = os.path.join(tmp, "trees.json")
    with open(path, "w") as fh:
        json.dump({"cases": [{"name": str(i), "tree": t, "points": pts, "solid": {"lo": box[0], "span": box[1]}}
                             for i, (t, box, pts) in enumerate(cases)]}, fh)
    p = subprocess.run([binary, "textures", "--tree", path], capture_output=True, text=True, check=True)
    return json.loads(p.stdout)["cases"]


def _reads(tree, rec: dict) -> str | None:
    """The two kernels name the same inputs, and a texture that reads nothing is one value."""
    from aitna import texfield as TF
    from grammar_freeze import texture_equiv as TE
    rust, python = {k for k, v in rec["reads"].items() if v}, TF.reads(TE.build_tree(tree), True)
    if rust != python:
        return f"Rust reads {sorted(rust)}, and Python reads {sorted(python)}"
    if not rust and any(v != rec["values"][0] for v in rec["values"]):
        return "it reads nothing, and its value changes"
    return None


def _judge_texture(law: Sampled, values: list) -> str | None:
    for got, *parts in zip(*values):
        want = law.law(*parts)
        if any(abs(x - y) > law.tol * max(1.0, abs(y)) for x, y in zip(got, want)):
            return f"the value is {[round(x, 6) for x in got]}, the law says {[round(x, 6) for x in want]}"
    return None


# ----------------------------------------------------------------------------------- the run
def run(binary: str, seeds: list[int], verbose: bool = False, export=None) -> dict[tuple[str, str], str]:
    """`{(law, kernel): the first broken law}`. `export(path stem, source)` replaces the Rust
    kernel for the solids; `tools/blender` uses it."""
    bad: dict[tuple[str, str], str] = {}

    def fail(law: str, kernel: str, seed: int, why: str, src: str) -> None:
        if (law, kernel) not in bad:
            bad[law, kernel] = f"seed {seed}: {why}"
            if verbose:
                print(f"{kernel}: {law}\n  {why}\n{src}")

    with tempfile.TemporaryDirectory(prefix="aitna_field_laws_") as tmp:
        if export is None:
            laws = [(s, law) for s in range(max(seeds) + 1) for law in texture_laws(s)]
            flat = [t for _, law in laws for t in law.trees]
            rust = iter(_rust_values(binary, tmp, flat))
            for s, law in laws:
                recs = [next(rust) for _ in law.trees]
                for (tree, *_), rec in zip(law.trees, recs):
                    if why := _reads(tree, rec):
                        fail("READS, the inputs of a texture", "rust", s, why, json.dumps(tree))
                for kernel, values in (("rust", [rec["values"] for rec in recs]),
                                       ("python", [_python_values(*t) for t in law.trees])):
                    why = _judge_texture(law, values)
                    if why:
                        fail(law.name, kernel, s, why, json.dumps(law.trees[0][0]))
        kernel = "rust" if export is None else "python"
        make = export or (lambda stem, src: _export(binary, os.path.join(tmp, stem), src))
        with concurrent.futures.ThreadPoolExecutor(os.cpu_count() if export is None else 1) as pool:
            todo = [(s, law, judge, [_shape(e) for e in exprs])
                    for s in seeds[:3] for law, exprs, judge in solid_laws(s)]
            text = {src: None for *_, srcs in todo for src in srcs}
            for i, src in enumerate(text):
                text[src] = pool.submit(make, f"s{i}", src)
            for s, law, judge, srcs in todo:
                models = [text[src].result() for src in srcs]
                why = next((m for m in models if isinstance(m, str)), None) \
                    or judge(*([t for ts in m.values() for t in ts] for m in models))
                if why:
                    fail(law, kernel, s, why, "".join(srcs))
    return bad


def laws() -> int:
    return len(solid_laws(0)) + len(texture_laws(0)) + 1        # and READS
