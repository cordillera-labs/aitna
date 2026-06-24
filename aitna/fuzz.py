"""Typed random Aitna program generator — a fuzzer for realizer holes.

Generates SOURCE for random, sort-correct expressions (so most pass the checker)
across the FULL op surface: the SHELL-family pipe unaries (bevel/round/offset/
shell/thicken/double_sided), booleans, planar CSG, sweeps (every profile×rail),
extrude/revolve, loft, hull, section, weld, smoothmin, and stamp combinators incl.
mirror. The checker is the type oracle (we keep only VALID programs); the Blender
harness (`aitna.bpy.fuzz_build`) then BUILDS the valid ones and flags crashes /
dropped parts / degenerate output — i.e. checker↔realize divergences.

A fuzzer only finds holes in the constructs it EMITS, so a coverage audit guards
against the generator silently drifting from the language surface (this is exactly
how the `shell` realizer hole stayed invisible — the old generator never emitted
it). `coverage(n)` asserts every op in COVERAGE_OPS — anchored to the checker's own
`DISTRIBUTIVE_UNARY` — appears in ≥1 checker-VALID program; `--coverage` fails loudly
on any gap. (The audit also caught a latent fuzzer bug: the field-blend head is
`smoothmin`, not `smin`, so the old `smin` branch produced only checker-INVALID code
and never reached the realizer at all.)

Pure Python (no bpy): `generate(seed)` → (name, source). `valid_program(seed)`
retries until the checker is happy (or gives up). Run `python -m aitna.fuzz N` for a
validity-yield check, `python -m aitna.fuzz --coverage N` for the op-coverage audit.
"""
from __future__ import annotations
import random
import re
from .checker import check_text, DISTRIBUTIVE_UNARY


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


# Solid→Solid pipe unaries (sort-preserving): the SHELL-family ops the old fuzzer
# never emitted. `bevel`/`round`/`offset`/`shell` all take one number on a solid.
def _solid_unary(r, inner):
    op = r.choice([
        f"bevel {_f(r, 0.01, 0.06)}",
        f"round {_f(r, 0.01, 0.06)}",
        f"offset {_f(r, -0.04, 0.08)}",
        f"shell {_f(r, 0.02, 0.08)}",
    ])
    return f"({inner}) |> {op}"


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
    if k < 0.24:
        return _solid_prim(r)
    if k < 0.36:
        return _xf(r, _solid(r, depth - 1))
    if k < 0.46:                                  # SHELL-family unary on a solid
        return _solid_unary(r, _solid(r, depth - 1))
    if k < 0.58:                                  # boolean of two solids
        op = r.choice(["∪", "∩", "∖"])
        return f"({_solid(r, depth - 1)}) {op} ({_solid(r, depth - 1)})"
    if k < 0.66:                                  # extrude a planar surface
        return f"({_planar_surface(r)}) |> extrude {_f(r, 0.1, 0.6)}"
    if k < 0.72:                                  # thicken a planar surface → slab
        return f"({_planar_surface(r)}) |> thicken {_f(r, 0.02, 0.12)}"
    if k < 0.78:                                  # revolve a planar surface
        return f"({_planar_surface(r)}) |> revolve {_f(r, 1.0, 6.2)}"
    if k < 0.86:                                  # sweep: closed profile → solid tube
        prof = r.choice([_planar_surface, _closed_path])(r)
        return f"sweep ({prof}) along ({_rail(r)})"
    if k < 0.89:                                  # loft two closed profiles → solid
        return f"loft ({_closed_path(r)}) ({_closed_path(r)})"
    if k < 0.93:                                  # hull a group of prims → convex solid
        n = r.randint(2, 3)
        return f"hull (group [{', '.join(_solid_prim(r) for _ in range(n))}])"
    if k < 0.96:                                  # weld a group of solids
        n = r.randint(2, 3)
        items = ", ".join(_solid(r, 0) for _ in range(n))
        return f"weld (group [{items}])"
    # field blend — the head is `smoothmin(a, b, k:)`, NOT `smin` (the old fuzzer used
    # `smin`, which the checker rejects E-NAME, so it never reached a valid program —
    # a fuzzer bug the coverage audit caught). Needs Field solids; prims qualify.
    return f"smoothmin(({_solid_prim(r)}), ({_solid_prim(r)}), k:{_f(r, 0.05, 0.2)})"


def _surface(r, depth):
    k = r.random()
    if depth > 0 and k < 0.34:                    # planar CSG (coplanar)
        op = r.choice(["∪", "∩", "∖"])
        return f"({_planar_surface(r)}) {op} ({_planar_surface(r)})"
    if k < 0.50:                                  # open-profile ribbon
        return f"sweep ({_open_path(r)}) along ({_rail(r)})"
    if k < 0.62:                                  # double_sided (Surface→Surface, RIG-preserving)
        tag = r.randint(0, 999999)
        return f"({_planar_surface(r)}) |> double_sided front:fa{tag} back:fb{tag}"
    if k < 0.72:                                  # offset a planar surface (2-D contour)
        return f"({_planar_surface(r)}) |> offset {_f(r, -0.03, 0.06)}"
    if k < 0.80:                                  # section a solid by a plane → Surface
        return f"section ({_solid_prim(r)}) (plane normal:{_vec(r, -1, 1)})"
    return _planar_surface(r)


def _stamp(r):
    body = _solid_prim(r)
    return r.choice([
        f"ring count:{r.randint(3, 8)} radius:{_f(r, 0.4, 1.2)} of {{ {body} }}",
        f"radial count:{r.randint(3, 8)} radius:{_f(r, 0.4, 1.2)} of {{ {body} }}",
        f"linear count:{r.randint(2, 6)} offset:{_vec(r, 0.2, 0.6)} of {{ {body} }}",
        f"grid rows:{r.randint(2, 4)} cols:{r.randint(2, 4)} gap:{_vec(r, 0.3, 0.6)} of {{ {body} }}",
        f"mirror axis:{r.choice(['x', 'y', 'z'])} of {{ {body} |> move {_vec(r, 0.2, 0.5)} }}",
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


# The ops the generator must exercise — so a checker-accepted construct can never be
# absent from the fuzz (the gap that hid the `shell` realizer hole). The pipe-unary
# family is anchored to the CHECKER's own DISTRIBUTIVE_UNARY, so adding a unary there
# without teaching the fuzzer fails the coverage audit loudly. The rest are the build/
# combinator heads the generator emits.
COVERAGE_OPS = (set(DISTRIBUTIVE_UNARY) | {
    "move", "rotx", "roty", "rotz", "scale",
    "∪", "∩", "∖", "sweep", "weld", "smoothmin", "loft", "hull", "section",
    "ring", "radial", "linear", "grid", "mirror",
})
# Known NOT-yet-generated (documented gaps, not silent ones): fill, connect,
# panelize, greeble, inset, faces, edges, place, map, chain, elbow.


def coverage(n: int = 400):
    """Which COVERAGE_OPS appear in at least one checker-VALID generated program over
    `n` seeds. Returns (seen, missing). Coverage is measured on VALID programs only —
    an op that only ever lands in checker-rejected programs is not actually fuzzed at
    the realize stage (which is exactly how `shell` stayed invisible)."""
    seen = set()
    for s in range(n):
        vp = valid_program(s)
        if vp is None:
            continue
        src = vp[1]
        for op in COVERAGE_OPS:
            if op in seen:
                continue
            pat = re.escape(op) if not op.isalpha() else rf"\b{op}\b"
            if re.search(pat, src):
                seen.add(op)
    return seen, COVERAGE_OPS - seen


def main(argv=None):
    import sys
    args = argv or sys.argv[1:]
    if args and args[0] == "--coverage":
        n = int(args[1]) if len(args) > 1 else 400
        seen, missing = coverage(n)
        print(f"op coverage over {n} seeds: {len(seen)}/{len(COVERAGE_OPS)} ops emitted")
        if missing:
            print(f"  MISSING (checker-known but never generated): {sorted(missing)}")
            return 1
        print("  all covered — no checker↔generator drift")
        return 0
    n = int((args or [200])[0])
    ok = 0
    for s in range(n):
        if valid_program(s):
            ok += 1
    print(f"validity yield: {ok}/{n} seeds produced a checker-valid program")
    return 0


if __name__ == "__main__":
    import sys
    sys.exit(main())
