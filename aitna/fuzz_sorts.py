"""A random program generator that is directed by SORTS, in the current spelling.

`fuzz.py` holds templates from before the grammar freeze. This generator has one function
for each sort (`region`, `path`, `solid`, `frame`, …). Each returns SOURCE for a value of
that sort, and each consumer takes any value of the sort that it reads. So a combination
that no template holds still occurs: a fillet on a hull, a layout on a patch of a loft wall.

Two rules keep it honest:

  * It writes what the reference documents, and does not avoid a construct because a
    kernel fails on it. The lane (`grammar_freeze/generative.py`) pins such a gap.
  * `@` with a point and with a range occurs on each value that has a length or a chart.

`fuzz.generate` gives the odd seeds to this module. A statement that needs more than one value
of a sort is a row of the table in `fuzz_forms`. `fuzz_coverage` finds a word that no program has.
"""
from __future__ import annotations

import os
import random
import tempfile

# The module that a generated program can import. `library_dir` writes it beside them.
LIBRARY_NAME = "fuzz_parts"
LIBRARY = """\
fn plate(w: distance, t: distance): Solid = box((-w / 2, -w / 2, 0), (w / 2, w / 2, t))
thin = 0.05
fn rod(r: distance = thin, h: distance = 6 * r): Solid = cyl(r, h)

bolt = shape {
  param radius: distance in 0.02..0.2 = 0.05
  param height: distance in 0.05..0.5 = 0.2
  part shank = cyl(radius, height) |> move((0, 0, height / 2))
  part head = prism(6, radius * 1.8, 0.04) |> move((0, 0, height))
  anchor foot = pivot((0, 0, 0), about: (0, 0, 1))
}
"""


def write_library(directory: str) -> None:
    with open(os.path.join(directory, LIBRARY_NAME + ".aitna"), "w") as fh:
        fh.write(LIBRARY)


_LIBRARY_DIR = None


def library_dir() -> str:
    """A folder that holds the library, for a checker that reads imports from a disk."""
    global _LIBRARY_DIR
    if _LIBRARY_DIR is None:
        _LIBRARY_DIR = tempfile.TemporaryDirectory(prefix="aitna_fuzz_lib_")
        write_library(_LIBRARY_DIR.name)
    return _LIBRARY_DIR.name


# ------------------------------------------------------------------------------- numbers
# Expressions whose value is 1. A number `v` is sometimes written `v * <one of them>`, so
# each function and constant occurs and the size of the shape stays in its range.
_ONES = (
    "cos(0)", "2 * sin(pi / 6)", "tan(π / 4)", "2 * asin(1) / pi", "acos(-1) / pi",
    "4 * atan(1) / pi", "4 * atan2(1, 1) / π", "sqrt(1)", "abs(-1)", "deg(180) / pi",
    "turns(1) / tau", "floor(1.7)", "ceil(0.3)", "max(1, 0.5)", "min(1, 2)", "mod(3, 2)",
    "phi / φ", "euler / ℯ", "plastic / plastic", "supergolden / supergolden",
    "varpi / ϖ", "tau / τ",
)


def lit(r, lo, hi):
    return round(r.uniform(lo, hi), 2)


def own(text) -> random.Random:
    """A generator that reads `text` and not the draws of the program. So a program with no `bend`
    and no `length` in it has the bytes that it had before the two words came."""
    return random.Random(f"own {text}")


def measured(x: float) -> str:
    """The number `x` as the length of a path."""
    q = own(x)
    a = round(q.uniform(0.5, 3), 1)
    return "length({})".format(q.choice([
        f"segment((0, 0, 0), (0, {x}, 0))",
        f"polyline([(0, 0, 0), ({x / 4:g}, 0, 0), ({x / 4:g}, {x * 3 / 4:g}, 0)])",
        f"arc((0, 0, 0), {x} / {a}, 0, {a}) |> rotx(1) |> move((1, 2, 3))",
        f"catmull([(0, 0, 0), ({x / 3:.3g}, {x / 9:.2g}, 0), ({x * 2 / 3:.3g}, 0, {x / 9:.2g}), ({x:.3g}, 0, 0)])",
        f"circle({x} / 4) |> scale((1 / {q.randint(1, 3)}, 0.5, 1))",
        f"(∂ (planar(normal: (0, 0, 1)) on cube({x}))) ∩ (∂ (planar(normal: (1, 0, 0)) on cube({x})))"]))


def num(r, lo, hi) -> str:
    k = r.random()
    if k < 0.70:
        x = lit(r, lo, hi)
        return measured(x) if x > 0 and own(f"{lo} {hi} {x}").random() < 0.05 else str(x)
    if k < 0.94:
        return f"{lit(r, lo, hi)} * ({r.choice(_ONES)})"
    if k < 0.97:
        return f"rand({lo}, {hi}, {r.randint(0, 99)})"
    return f"({lo} + {round(hi - lo, 3)} * hash({r.randint(0, 99)}))"


def angle(r, lo=10, hi=350) -> str:
    """An angle of `lo` to `hi` degrees, in one of the ways to write it."""
    d = r.randint(lo, hi)
    return r.choice([f"{d}°", f"{round(d / 360, 3)}◌", f"deg({d})", f"({d} / 360) * tau",
                     str(round(d * 0.0174533, 3))])


def vec(r, m=0.4) -> str:
    return f"({lit(r, -m, m)}, {lit(r, -m, m)}, {lit(r, -m, m)})"


def band(r) -> tuple[float, float]:
    return lit(r, 0.05, 0.35), lit(r, 0.6, 0.95)


def pose(r) -> str:
    """One transform, with its pipe, or none."""
    return r.choice(["", "", f" |> move({vec(r)})", f" |> rotx({angle(r)})",
                     f" |> rotz({angle(r)})", f" |> rotate({angle(r)}, (1, 1, 0))",
                     f" |> rot{r.choice('xyz')}({angle(r)}, about: {r.choice(['center', 'origin', '(0.1, 0.2, 0)'])})",
                     f" |> rotate({angle(r)}, (0, 1, 1), about: center)"])


# --------------------------------------------------------------------------------- paths
def open_path(r) -> str:
    return r.choice([
        lambda: f"segment((0, 0, 0), ({num(r, 0.3, 0.9)}, 0, {lit(r, 0.1, 0.6)}))",
        lambda: f"polyline([(0, 0, 0), ({lit(r, 0.3, 0.6)}, 0, 0.1), ({lit(r, 0.7, 1.2)}, {lit(r, 0.2, 0.6)}, 0.3)])",
        lambda: f"catmull([(0, 0, 0), ({lit(r, 0.3, 0.6)}, 0.1, 0.2), ({lit(r, 0.8, 1.2)}, 0, {lit(r, 0.2, 0.6)})])",
        lambda: f"arc((0, 0, 0), {num(r, 0.4, 0.8)}, 0, {angle(r, 40, 250)})",
        lambda: f"elbow(from: (0, 0, 0), via: ({lit(r, 0.3, 0.6)}, 0, 0.1), to: ({lit(r, 0.7, 1)}, {lit(r, 0.3, 0.6)}, 0.3)"
                f"{r.choice(['', f', fillet: {lit(r, 0.05, 0.15)}'])})",
    ])()


def closed_path(r) -> str:
    return r.choice([lambda: f"circle({num(r, 0.3, 0.6)})",
                     lambda: f"rect({num(r, 0.4, 0.9)}, {num(r, 0.4, 0.9)})",
                     lambda: f"boundary({simple_region(r)})"])()


def solid_edge(r, host: str) -> str:
    """An edge set of the solid `host`."""
    n, m = r.sample(["(0, 0, 1)", "(1, 0, 0)", "(0, 1, 0)"], 2)
    face = f"(planar(normal: {n}) on {host})"
    return r.choice([f"edges({host}, normal: {n})", f"(edges(normal: {n}) from {host})", f"edges({host}, direction: {n})",
                     f"∂ {face}", f"boundary({face})", f"((∂ {face}) ∩ (∂ (planar(normal: {m}) on {host})))"])


def path(r) -> str:
    p = r.choice([open_path, open_path, closed_path])(r)
    if r.random() < 0.3:
        a, b = band(r)
        p = f"({p} @ {a}..{b})"
    return f"({p}{r.choice(['', '', f' |> move({vec(r)})'])})"


# ------------------------------------------------------------------------------- regions
def region(r, d=1) -> str:
    """A flat filled region in z = 0, centred near the origin."""
    base = r.choice([
        lambda: f"quad({num(r, 0.4, 1)}, {num(r, 0.4, 1)})",
        lambda: f"disc({num(r, 0.2, 0.5)})",
        lambda: f"ngon({r.randint(3, 8)}, {num(r, 0.25, 0.5)})",
        lambda: f"{r.choice(['square', 'plane'])}({r.choice(['', 'size: '])}{num(r, 0.4, 0.9)})",
        lambda: f"fill({closed_path(r)})",
        lambda: f"annulus({lit(r, 0.1, 0.2)}, {lit(r, 0.3, 0.5)})",
        lambda: f"sector({num(r, 0.3, 0.5)}, 0°, {angle(r, 60, 270)})",
        lambda: f"polygon([(-0.4, -0.3, 0), (0.4, -0.3, 0), ({lit(r, -0.2, 0.3)}, {lit(r, 0.2, 0.5)}, 0)])",
    ])()
    k = r.random()
    if d and k < 0.12:
        return f"hull([{region(r, 0)}, {region(r, 0)} |> move(({lit(r, 0.3, 0.8)}, 0, 0))], flat: true)"
    if d and k < 0.24:
        return boolean(region(r, 0), r.choice(["∪", "∖", "union", "difference"]), region(r, 0))
    if k < 0.36 and base.startswith(("quad", "square", "plane", "polygon")):
        return f"({base} |> round({lit(r, 0.03, 0.08)}))"
    return base


def simple_region(r) -> str:
    """A region with one outline and no hole: a section of a `loft`."""
    return r.choice([f"quad({lit(r, 0.4, 0.9)}, {lit(r, 0.4, 0.9)})", f"disc({lit(r, 0.2, 0.5)})",
                     f"(quad({lit(r, 0.5, 0.9)}, {lit(r, 0.5, 0.9)}) |> round(0.1))",
                     f"ngon({r.randint(3, 8)}, {lit(r, 0.3, 0.5)})"])


# -------------------------------------------------------------------------------- solids
def prim(r) -> str:
    return r.choice([
        lambda: f"cube(({num(r, 0.4, 0.9)}, {num(r, 0.4, 0.9)}, {num(r, 0.4, 0.9)}))",
        lambda: f"cyl({num(r, 0.2, 0.5)}, {num(r, 0.4, 1)})",
        lambda: f"cone({num(r, 0.3, 0.5)}, {num(r, 0.4, 0.9)}, {lit(r, 0.05, 0.2)})",
        lambda: f"prism({r.randint(3, 8)}, {num(r, 0.3, 0.5)}, {num(r, 0.3, 0.8)})",
        lambda: f"sphere({num(r, 0.2, 0.5)})",
    ])()


def edged(r) -> str:
    return r.choice([f"cube(({lit(r, 0.5, 0.9)}, {lit(r, 0.5, 0.9)}, {lit(r, 0.5, 0.9)}))",
                     f"prism({r.randint(4, 8)}, {lit(r, 0.3, 0.5)}, {lit(r, 0.4, 0.8)})"])


def loft_n(r) -> str:
    rungs = [f"{simple_region(r)} |> move((0, 0, {round(0.4 * i, 2)}))" for i in range(r.randint(3, 4))]
    return f"loft([{', '.join(rungs)}]{r.choice(['', ', ruled: true'])})"


def eased(r) -> str:
    """A bevel or a round, on every edge or on a selection of them."""
    host = edged(r)
    op, w = r.choice(["bevel", "round"]), lit(r, 0.02, 0.06)
    k = r.random()
    if k < 0.3:
        return f"({host} |> {op}({w}))"
    if k < 0.4:
        return f"({host} |> bevel({w}, {r.choice(['segments', 'cuts'])}: {r.randint(1, 4)}))"
    edge = solid_edge(r, host)
    if k < 0.6:
        a, b = band(r)
        edge = f"({edge} @ {a}..{b})"
    return f"({host} |> {op}({edge}, {r.choice(['radius', 'radius', 'fillet'])}: {w}))"


def boolean(a: str, op: str, b: str) -> str:
    """One boolean, with its sign or in its call form."""
    return f"{op}({a}, {b})" if op.isascii() else f"({a} {op} {b})"


def bend_path(q) -> str:
    """A path for a bend: mostly one that a solid of this module fits, and each other one."""
    big = round(q.uniform(0.9, 3), 2)
    side = lambda: round(q.uniform(-0.4, 0.4), 2)
    return q.choice([
        lambda: f"arc((0, 0, 0), {big}, 0, {angle(q, 20, 300)})",
        lambda: f"(arc((0, 0, 0), {big}, 0, {angle(q, 20, 300)}) |> rotx({angle(q)}))",
        lambda: f"circle({big})",
        lambda: f"catmull([(0, 0, 0), (1, {side()}, {side()}), (2, {side()}, 0), (3, 0, {side()})])",
        lambda: f"(catmull([(0, 0, 0), (1, 0, {side()}), (2, {side()}, 0)]) |> scale((1, 2, 1)))",
        lambda: f"segment((0, 0, 0), {vec(q, 1)})",
        lambda: path(q),
    ])()


def bent(expr: str, p=0.12) -> str:
    """`expr`, a solid, now and then after one bend or two."""
    q = own(expr)
    while q.random() < p:
        up = q.choice(["", "", ", up: (0, 0, 1)", ", up: (0.2, 1, 0.3)"])
        expr, p = f"({expr} |> bend(along: {bend_path(q)}{up}))", 0.25
    return expr


def solid(r, d=2) -> str:
    return bent(straight_solid(r, d))


def straight_solid(r, d) -> str:
    if d <= 0:
        return prim(r)
    return r.choice([
        lambda: prim(r),
        lambda: boolean(solid(r, d - 1), r.choice(["∪", "∖", "∩", "union", "difference", "intersect"]),
                        solid(r, d - 1)),
        lambda: f"{r.choice(['weld', 'fuse'])}([{solid(r, 0)}, {solid(r, 0)} |> move({vec(r)})]"
                f"{r.choice(['', f', fillet: {lit(r, 0.08, 0.15)}'])})",
        lambda: f"hull([{solid(r, 0)}, {solid(r, 0)}{pose(r)}, ({lit(r, 0.5, 1)}, 0, 0.5)])",
        lambda: loft_n(r),
        lambda: eased(r),
        lambda: eased(r),
        lambda: f"({region(r)} |> extrude({num(r, 0.1, 0.6)}))",
        lambda: f"({region(r)} |> thicken({num(r, 0.03, 0.1)}))",
        lambda: f"(sweep(disc({lit(r, 0.02, 0.06)})) along {path(r)})",
        lambda: f"(sweep(disc(0.02)) along {solid_edge(r, edged(r))})",
        lambda: f"(quad({lit(r, 0.1, 0.3)}, {lit(r, 0.2, 0.6)}) |> rotx(90°) |> move(({lit(r, 0.4, 0.7)}, 0, 0)) |> revolve({angle(r, 60, 360)}))",
        lambda: f"({solid(r, d - 1)} ∩ halfspace({r.choice(['plane(normal: {}, at: {})', 'normal: {}, at: {}']).format(vec(r, 1), vec(r, 0.1))}))",
        lambda: f"(map(faces({edged(r)}, normal: (0, 0, 1))) of {{ f -> f |> thicken({lit(r, 0.02, 0.08)}) }})",
        lambda: f"({solid(r, 0)}{pose(r)})",
        lambda: f"({prim(r)} ∪ ∅)",
    ])()


# --------------------------------------------------- charted surfaces, and frames on them
def face(r) -> str:
    """A Surface with a chart, as a mount host."""
    return r.choice([
        lambda: f"quad({lit(r, 0.8, 1.4)}, {lit(r, 0.8, 1.4)})",
        lambda: f"(planar(normal: {r.choice(['(0, 0, 1)', '(1, 0, 0)'])}) on cube({lit(r, 0.8, 1.2)}))",
        lambda: f"(cylindrical on cyl({lit(r, 0.4, 0.6)}, {lit(r, 0.8, 1.2)}))",
        lambda: f"(conical on cone(0.5, 1, {lit(r, 0.2, 0.4)}))",
        lambda: f"(spherical on sphere({lit(r, 0.5, 0.8)}))",
        lambda: f"(tubular on (sweep(disc(0.1)) along circle({lit(r, 0.5, 0.8)})))",
        lambda: f"(cap(at: {r.choice(['start', 'end'])}) on (disc(0.5) |> extrude({lit(r, 0.3, 0.8)})))",
        lambda: f"loft(circle({lit(r, 0.4, 0.7)}), circle({lit(r, 0.3, 0.6)}) |> move((0, 0, 0.8)))",
        lambda: "(sweep(segment((0, -0.4, 0), (0, 0.4, 0))) along arc((0, 0, 0), 0.8, 0, 2))",
    ])()


def patch(r) -> str:
    s = face(r)
    if r.random() < 0.45:
        (a, b), (c, e) = band(r), band(r)
        s = f"({s} @ ({a}..{b}, {c}..{e}))"
    return s


def frame(r) -> str:
    """A Frame, from each value that gives one."""
    return r.choice([
        lambda: f"pivot({vec(r)}, {r.choice(['about', 'normal'])}: (0, 1, 1))",
        lambda: f"frame(origin: {r.choice([vec(r), 'point(0.1, 0.2, 0.3)'])}, normal: {vec(r, 1)}{r.choice(['', ', up: (0.2, 0.3, 1)'])})",
        lambda: f"({patch(r)} @ ({lit(r, 0.2, 0.8)}, {lit(r, 0.2, 0.8)}))",
        lambda: f"({patch(r)} @ center)",
        lambda: f"({path(r)} @ {lit(r, 0.1, 0.9)})",
        lambda: f"({solid(r, 1)} @ center)",
        lambda: f"((cyl(0.3, 0.8){pose(r)}) @ axis)",
    ])() + r.choice(["", "", "", f" |> move({vec(r)})", f" |> rotz({angle(r)})"])


def layout(r) -> str:
    return r.choice([f"ring(count: n, radius: {lit(r, 0.4, 0.9)}, start: {angle(r, 1, 90)})",
                     f"linear(count: n, offset: ({lit(r, 0.3, 0.5)}, 0, 0.1))",
                     f"grid(rows: 2, cols: n, gap: ({lit(r, 0.3, 0.5)}, {lit(r, 0.3, 0.5)}))"])


def seat_layout(r) -> str:
    a, b = band(r)
    return r.choice([f"grid(rows: 2, cols: n, spread: ({a}..{b}, {a}..{b}))",
                     f"linear(count: n, spread: ({a}..{b}))",
                     f"ring(count: n, radius: {lit(r, 0.06, 0.14)})"])


def part(r) -> str:
    seat = f"{r.choice(['cube(0.08)', 'cyl(0.04, 0.1)', 'sphere(0.05)'])}"
    return r.choice([
        lambda: solid(r) + pose(r),
        lambda: solid(r) + pose(r),
        lambda: f"{solid(r, 1)} |> align({frame(r)})",
        lambda: f"{solid(r, 0)} |> move({frame(r)})",
        lambda: f"{solid(r, 0)} |> rotate({angle(r)}, {frame(r)})",
        lambda: f"{seat_layout(r)} on {patch(r)} of {{ {seat} }}",
        lambda: f"{layout(r)} of {{ {solid(r, 1)} }}",
        lambda: f"{layout(r)} of {{ i: index -> cube(0.1 + 0.02 * i) |> rotz(i * {angle(r)}) }}",
        lambda: f"place({layout(r)}{pose(r).replace(', about: center', '')}) of {{ f: Frame -> {seat} |> align(f) }}",
        lambda: f"place({seat_layout(r)} on {patch(r)}) of [{seat}, cube(0.05)]",
        lambda: f"chain(count: n, gap: {lit(r, 0, 0.1)}) of {{ i -> {solid(r, 0)} }}{pose(r)}",
        lambda: f"mirror(axis: {r.choice('xyz')}) of {{ {solid(r, 1)} |> move(({lit(r, 0.6, 1)}, 0, 0)) }}",
        lambda: region(r) + pose(r),
        lambda: f"section({solid(r, 1)}, plane(normal: {vec(r, 1)}, at: {vec(r, 0.05)}))",
        lambda: f"{edged(r)} |> inset(size: (0.3, 0.3), border: 0.04) on (planar(normal: (0, 0, 1)))",
    ])()


LINK = """\
link = shape {
  param bend: angle in -1..1 = 0
  part bar = cube((0.1, 0.08, 0.3)) |> move((0, 0, 0.15))
  anchor pin = axis(segment((0, 0, 0), (1, 0, 0)))
  joint flex = hinge bar to:pin -> b = bend
  finish bar with: material(base_colour: (0.7, 0.2, 0.1))
}"""


def linked(r, depth: int) -> str:
    """A layout of `link`, or of a layout, with or without a pipe on the whole. An instance
    as one item of a LIST is absent: Rust refuses it (AF-230)."""
    if depth == 0:
        body = r.choice(["link()", f"link(bend: {lit(r, -0.5, 0.5)}) |> move((0.3, 0, 0))"])
    else:
        body = linked(r, depth - 1)
    shape = r.choice([
        f"chain(count: 2, gap: {lit(r, 0, 0.1)})", "chain(count: n)", f"mirror(axis: {r.choice('xyz')})",
        layout(r).replace(": n", ": 2") if depth else layout(r), "map(2)"])
    if shape.startswith(("chain", "map")) and depth == 0:
        body = body.replace("link()", "link(bend: i * 0.2)")
        text = f"{shape} of {{ i: index -> {body} }}"
    else:
        text = f"{shape} of {{ {body} }}"
    pipes = pose(r).replace(", about: center", "")
    return f"({text}){pipes}" if pipes else f"({text})" if depth else text


# ---------------------------------------------------------------------------- appearance
def field(r) -> str:
    """A scalar texture."""
    leaf = f"pattern({r.choice(['checker', 'grid', 'noise', 'dots', 'wave', 'voronoi', 'gradient'])}, scale: {r.randint(3, 9)})"
    return r.choice([leaf, f"smoothstep({leaf}, 0.3, 0.7)", f"clamp({leaf}, 0.2, 0.8)",
                     f"remap({leaf}, 1, 0)", f"0.5 * {leaf}"])


def paint(r) -> str:
    rgb = lambda: f"({lit(r, 0, 1)}, {lit(r, 0, 1)}, {lit(r, 0, 1)})"
    return r.choice([
        f"material(base_colour: {rgb()}, roughness: {field(r)})",
        f"material(base_colour: mix({rgb()}, {rgb()}, mask: {field(r)}), metallic: {lit(r, 0, 1)})",
        f"mix({rgb()}, {rgb()}, mask: {field(r)})",
    ])


# --------------------------------------------------------------------- a named choice
PICKED = """\
pin = cyl(0.05, 0.4)
bar = cube((0.4, 0.06, 0.06))
matt = material(base_colour: (0.2, 0.3, 0.5))
gold = material(base_colour: (0.7, 0.5, 0.2), metallic: 1)
picked = shape {
  param grip: Solid in <pin, bar> = pin
  param skin: Material in <matt, gold> = matt
  part body = cube((0.2, 0.2, 0.1))
  part top = grip |> move((0, 0, 0.6))
  finish top with: skin
}"""


def finish_lists(seed: int, out: list) -> None:
    """A `finish` on a list of parts and faces, with one material or a list of them (AF-396). A
    stream of its own gives the numbers, as in `picks`."""
    r = random.Random(f"finish lists {seed}")
    if r.random() >= 0.3:
        return
    parts = [line.split()[1] for line in out if line.startswith("part ")]
    some = r.sample(parts, r.randint(1, min(len(parts), 5)))
    some = [f"(faces({p}))" if r.random() < 0.2 else p for p in some]
    paints = [paint(r) for _ in range(r.randint(1, 3))]
    with_ = paints[0] if len(paints) == 1 and r.random() < 0.7 else f"[{', '.join(paints)}]"
    if r.random() < 0.3:
        out.append(f"let some_parts = [{', '.join(some)}]")
        some = None
    out.append(f"finish {'some_parts' if some is None else '[' + ', '.join(some) + ']'} with: {with_}")


def picks(seed: int, head: list, out: list) -> None:
    """Params that pick a named thing: a solid, a colour and a shape, and the argument of an
    instance that names an option. A stream of its own gives the numbers, so a seed without
    this form is the program that it was before the form existed."""
    r = random.Random(f"picks {seed}")
    if r.random() >= 0.15:
        return
    head.append(PICKED)
    hues = [f"({lit(r, 0, 1)}, {lit(r, 0, 1)}, {lit(r, 0, 1)})" for _ in range(2)]
    out += [f"let grip_a: Solid = {solid(r, 1)}", f"let grip_b: Solid = {solid(r, 0)}",
            f"let hue_a: Vec3 = {hues[0]}", f"let hue_b: Vec3 = {hues[1]}",
            f"param grip: Solid in <grip_a, grip_b> = {r.choice(['grip_a', 'grip_b'])}",
            f"param hue: Vec3 in <hue_a, hue_b> = {r.choice(['hue_a', 'hue_b'])}",
            "param unit: Shape in <picked, picked(grip: bar), grip_a> = "
            + r.choice(["picked", "picked(grip: bar)", "grip_a"]),
            "part pick_a = grip |> move((3, 0, 0))",
            "finish pick_a with: material(base_colour: hue)",
            r.choice(["part pick_b = unit |> move((3, 2, 0))",
                      f"part pick_b = {layout(r)} of {{ unit }}",
                      "part pick_b = picked(grip: bar, skin: gold) |> move((3, 2, 0))",
                      "part pick_b = map(count: 2) of { i: index -> unit |> move((3, 2 + i, 0)) }"])]


# ------------------------------------------------------------------- defaults of a fn
def defaults(seed: int, head: list, out: list) -> None:
    """A `fn` whose params have default values, by its bare name and with some arguments. Like
    [`picks`], it has a stream of its own."""
    r = random.Random(f"defaults {seed}")
    if r.random() >= 0.15:
        return
    wide, tall = lit(r, 0.2, 0.6), r.choice(["2 * w", "wide_d + w", lit(r, 0.2, 0.8)])
    head.append(f"wide_d = {wide}\n"
                f"fn slab(w: distance = wide_d, h: distance = {tall}): Solid = cube((w, w, h))\n"
                f"fn lift(s: Solid = slab, by: distance = {lit(r, 0.5, 2)}): Solid = s |> move((0, 0, by))\n"
                f"fn dye(c: Vec3 = ({lit(r, 0, 1)}, 0.4, 0.2), m: ratio = {lit(r, 0, 1)}): Material =\n"
                f"  material(base_colour: c, metallic: m)")
    calls = ["slab", "slab()", "slab(h: 0.3)", "slab(0.3)", "lift", "lift(by: 0.4)", "slab |> lift",
             "sphere(0.2) |> lift(by: 0.3)", "(slab ∪ lift)"]
    out += [f"let wide_d: distance = {lit(r, 1, 2)}",
            f"part dflt_a = {r.choice(calls)} |> move((-3, 0, 0))",
            r.choice(["part dflt_b = map(count: 2) of { i: index -> " + r.choice(calls)
                      + " |> move((-3, 2 + 2 * i, 0)) }",
                      "part dflt_b = linear(count: 2, offset: (0, 2, 0)) of { " + r.choice(calls) + " }",
                      f"let one: Solid = {r.choice(calls)}\npart dflt_b = one |> move((-3, 3, 0))"]),
            f"finish dflt_a with: {r.choice(['dye', 'dye()', 'dye(m: 0.2)'])}",
            "finish dflt_b with: dye"]
    if r.random() < 0.05:       # no block after `of`: both checkers refuse it
        out.append(f"part dflt_d = {layout(r)} of {r.choice(['slab', 'slab()', 'cube(0.1)'])}")
    if r.random() < 0.3:
        if not any(h.startswith("import ") for h in head):
            head.insert(0, f'import "{LIBRARY_NAME}" as lib')
        out.append("part dflt_c = " + r.choice(["lib.rod", "lib.rod(h: 0.4)", "lib.rod |> lift"])
                   + " |> move((-3, -2, 0))")


# ------------------------------------------------------------------------------ a program
def generate(seed: int) -> tuple[str, str]:
    r = random.Random(f"sorts {seed}")
    name = f"fuzz{seed}"
    head, out = [], []
    out.append(r.choice([f"param n: count in 2..5 = {r.randint(2, 5)}",
                         f"param n: count in <2, 3, 5> = {r.choice([2, 3, 5])}"]))
    if r.random() < 0.3:
        out += ["param w: distance in 0.2..0.8 = 0.4", "where w < 2 * n",
                "part sized = cube((w, w * phi, w / 2)) |> move((0, 0, 2))"]
    for i in range(r.randint(1, 3)):
        out.append(f"part p{i} = {part(r)}")

    if r.random() < 0.35:                                   # a shape with a port, instanced
        head.append("peg = shape {\n  param h: distance in 0.1..0.5 = 0.2\n"
                    "  part body = cyl(0.04, h) |> move((0, 0, h / 2))\n"
                    "  anchor foot = pivot((0, 0, 0), about: (0, 0, 1))\n}")
        out.append(r.choice([
            f"attach peg(h: {lit(r, 0.1, 0.4)}) to:({frame(r)}) by:foot",
            f"part pegs = place({layout(r)}, by: foot) of {{ peg() }}",
            f"part pegs = {seat_layout(r)} on {patch(r)} of {{ peg(h: 0.1) }}",
            f"part peg_a = peg(h: {lit(r, 0.1, 0.4)})\nattach p0 to:(peg_a.foot)",
        ]))
    if r.random() < 0.25:                                   # layouts of a jointed shape
        head.append(LINK)
        out.append(f"part links = {linked(r, r.randint(0, 2))}")
    if r.random() < 0.25:                                   # an import
        head.insert(0, f'import "{LIBRARY_NAME}" as lib')
        out.append(r.choice([
            f"part bolt = lib.bolt(height: {lit(r, 0.1, 0.4)}) |> move((0, 1.5, 0))",
            f"part base = lib.plate({num(r, 0.5, 1)}, 0.1)",
            f"part bolts = place({layout(r)}) of {{ lib.bolt() }}",
        ]))
    if r.random() < 0.4:                                    # a joint and its motion
        kind = r.choice(["hinge", "spin", "slide", "travel"])
        out.append(f"part arm = {solid(r, 1)}")
        dof = "turn: angle in -1..1 rest: 0"
        if kind in ("hinge", "spin"):
            to = r.choice([f"axis(segment({vec(r)}, (1, 0, 1)))", frame(r)]) if kind == "hinge" else frame(r)
        else:
            to, dof = path(r), "slip: ratio in 0..1 rest: 0"
        word = "turn" if kind in ("hinge", "spin") else "slip"
        out.append(f"joint j = {kind} arm to:({to}) -> {dof}")
        if kind != "spin":
            from .fuzz_forms import ease
            how = r.choice(["", f" ease: {ease(r)}"])
            out.append(f"animate {word} {r.choice(['loop', 'pingpong', 'once'])} period: {lit(r, 1, 4)}{how}")
    if r.random() < 0.4:                                    # finishes, on a part or a face
        out.append(f"finish p0 with: {paint(r)}")
        if r.random() < 0.5:
            out += ["let cutter: Solid = halfspace(plane(normal: (0, 1, 1), at: (0, 0, 0.2)))",
                    "part cut = cube(1) ∖ cutter",
                    f"finish (faces from cutter) with: {paint(r)}"]
        if r.random() < 0.5:
            out += ["part rod = disc(0.2) |> extrude(1)",
                    f"finish (caps on rod) with: {paint(r)}"]
    finish_lists(seed, out)
    picks(seed, head, out)
    defaults(seed, head, out)
    from .fuzz_forms import forms
    forms(seed, head, out)
    head.sort(key=lambda h: not h.startswith("import "))        # the imports come first
    body = "\n".join(out).replace("\n", "\n  ")
    return name, "\n\n".join([*head, f"{name} = shape {{\n  {body}\n}}"]) + "\n"
