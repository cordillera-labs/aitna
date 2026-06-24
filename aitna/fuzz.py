"""Typed random Aitna program generator — a fuzzer for realizer holes.

Generates SOURCE for random, sort-correct expressions (so most pass the checker),
biased toward the constructs most likely to hide geometry bugs: booleans, planar
CSG, sweeps (every profile×rail combination), welds, extrude/revolve, and stamp
combinators. The checker is the type oracle (we keep only VALID programs); the
Blender harness (`aitna.bpy.fuzz_build`) then BUILDS the valid ones and flags
crashes / dropped parts / degenerate output — i.e. checker↔realize divergences.

Pure Python (no bpy): `generate(seed)` → (name, source). `valid_program(seed)`
retries until the checker is happy (or gives up). Run `python -m aitna.fuzz N`
for a quick validity-yield check without Blender.
"""
from __future__ import annotations
import random
from .checker import check_text


def _f(r, lo, hi, nd=2):
    return round(r.uniform(lo, hi), nd)


def _vec(r, lo=-0.4, hi=0.4):
    return f"({_f(r, lo, hi)}, {_f(r, lo, hi)}, {_f(r, lo, hi)})"


def _box_args(r):
    # min strictly below max on every axis
    a = [_f(r, -0.5, 0.0) for _ in range(3)]
    b = [_f(r, ai + 0.05, ai + 0.6) for ai in a]
    return f"({a[0]}, {a[1]}, {a[2]}) ({b[0]}, {b[1]}, {b[2]})"


# ---- generators by RESULT SORT --------------------------------------------- #
def _solid_prim(r):
    return r.choice([
        lambda: f"box {_box_args(r)}",
        lambda: f"cyl {_f(r, 0.1, 0.5)} {_f(r, 0.2, 0.8)}",
        lambda: f"cone {_f(r, 0.1, 0.4)} {_f(r, 0.0, 0.3)} {_f(r, 0.2, 0.8)}",
        lambda: f"sphere {_f(r, 0.1, 0.5)}",
        lambda: f"prism {r.randint(3, 8)} {_f(r, 0.1, 0.5)} {_f(r, 0.2, 0.7)}",
    ])()


def _planar_surface(r):
    return r.choice([
        lambda: f"disc {_f(r, 0.1, 0.5)}",
        lambda: f"quad {_f(r, 0.2, 0.8)} {_f(r, 0.2, 0.8)}",
        lambda: f"ngon {r.randint(3, 8)} {_f(r, 0.1, 0.5)}",
        lambda: f"annulus {_f(r, 0.05, 0.15)} {_f(r, 0.2, 0.45)}",
        lambda: f"sector {_f(r, 0.2, 0.5)} 0 {_f(r, 1.0, 5.0)}",
    ])()


def _closed_path(r):
    return r.choice([
        lambda: f"circle {_f(r, 0.1, 0.5)}",
        lambda: f"rect {_f(r, 0.2, 0.7)} {_f(r, 0.2, 0.7)}",
    ])()


def _open_path(r):
    n = r.randint(2, 5)
    pts = ", ".join(_vec(r, -0.6, 0.6) for _ in range(n))
    head = r.choice(["polyline", "catmull"])
    return f"{head} [{pts}]"


def _rail(r):
    return r.choice([
        _open_path,
        lambda r: f"arc (0,0,0) {_f(r, 0.2, 0.6)} 0 {_f(r, 1.0, 6.0)}",
        lambda r: f"circle {_f(r, 0.2, 0.5)}",
    ])(r)


def _xf(r, inner):
    op = r.choice([
        f"move {_vec(r)}",
        f"rotx {_f(r, 0, 6.2)}", f"roty {_f(r, 0, 6.2)}", f"rotz {_f(r, 0, 6.2)}",
        f"scale {_f(r, 0.5, 1.8)}",
    ])
    return f"({inner}) |> {op}"


def _solid(r, depth):
    if depth <= 0:
        return _solid_prim(r)
    k = r.random()
    if k < 0.30:
        return _solid_prim(r)
    if k < 0.45:
        return _xf(r, _solid(r, depth - 1))
    if k < 0.62:                                  # boolean of two solids
        op = r.choice(["∪", "∩", "∖"])
        return f"({_solid(r, depth - 1)}) {op} ({_solid(r, depth - 1)})"
    if k < 0.72:                                  # extrude a planar surface
        return f"({_planar_surface(r)}) |> extrude {_f(r, 0.1, 0.6)}"
    if k < 0.80:                                  # revolve a planar surface
        return f"({_planar_surface(r)}) |> revolve {_f(r, 1.0, 6.2)}"
    if k < 0.90:                                  # sweep: closed profile → solid tube
        prof = r.choice([_planar_surface, _closed_path])(r)
        return f"sweep ({prof}) along ({_rail(r)})"
    if k < 0.96:                                  # weld a group of solids
        n = r.randint(2, 3)
        items = ", ".join(_solid(r, 0) for _ in range(n))
        return f"weld (group [{items}])"
    return f"smin {_f(r, 0.05, 0.2)} ({_solid(r, 0)}) ({_solid(r, 0)})"


def _surface(r, depth):
    if depth > 0 and r.random() < 0.4:            # planar CSG (coplanar)
        op = r.choice(["∪", "∩", "∖"])
        return f"({_planar_surface(r)}) {op} ({_planar_surface(r)})"
    if r.random() < 0.3:                          # open-profile ribbon
        return f"sweep ({_open_path(r)}) along ({_rail(r)})"
    return _planar_surface(r)


def _stamp(r):
    body = _solid_prim(r)
    return r.choice([
        f"ring count:{r.randint(3, 8)} radius:{_f(r, 0.4, 1.2)} of {{ {body} }}",
        f"radial count:{r.randint(3, 8)} radius:{_f(r, 0.4, 1.2)} of {{ {body} }}",
        f"linear count:{r.randint(2, 6)} offset:{_vec(r, 0.2, 0.6)} of {{ {body} }}",
        f"grid rows:{r.randint(2, 4)} cols:{r.randint(2, 4)} gap:{_vec(r, 0.3, 0.6)} of {{ {body} }}",
    ])


def _part_expr(r):
    k = r.random()
    if k < 0.55:
        return _solid(r, r.randint(1, 3))
    if k < 0.80:
        return _surface(r, r.randint(0, 2))
    return _stamp(r)


def generate(seed: int):
    """A random program: a shape with a few parts of mixed sort. Returns (name, src)."""
    r = random.Random(seed)
    name = f"fuzz{seed}"
    nparts = r.randint(1, 4)
    lines = [f"{name} = shape {{"]
    for i in range(nparts):
        lines.append(f"  part p{i} = {_part_expr(r)}")
    lines.append("}")
    return name, "\n".join(lines)


def valid_program(seed: int, tries: int = 12):
    """Generate from `seed`, mutating the sub-seed until the checker says VALID (no
    E-*). Returns (name, src) or None if no valid program found in `tries`."""
    for t in range(tries):
        name, src = generate(seed * 1000 + t)
        res = check_text(src, name)
        if not any(d.severity == "error" for d in res.diagnostics):
            return name, src
    return None


def main(argv=None):
    import sys
    n = int((argv or sys.argv[1:] or [200])[0])
    ok = 0
    for s in range(n):
        if valid_program(s):
            ok += 1
    print(f"validity yield: {ok}/{n} seeds produced a checker-valid program")


if __name__ == "__main__":
    main()
