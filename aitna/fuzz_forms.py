"""The table of forms: statements and arguments that need more than one value of a sort.

`fuzz_sorts` makes a value of each sort. A form is a group of statements around such values: a
clip with its joints, a decal with its picture, a unit that stands on its own port.

TO ADD ONE, write a function with `@form`. It takes the random stream and returns
`(declarations of the file, statements of the shape)`. Each odd seed takes the next form of the
table, so 2 * len(FORMS) seeds use each form one time, and a second form at random. In a form,
`turn(r, options)` takes the next option each time the form comes, so no option is rare. No name
of a form may occur in another one. `fuzz_coverage` says which words no program has yet.
"""
from __future__ import annotations

import base64
import random
import struct
import zlib

from . import easing
from . import fuzz_sorts as S

FORMS = []


def form(f):
    FORMS.append(f)
    return f


def forms(seed: int, head: list, out: list) -> None:
    """The form of the turn of `seed`, and sometimes a second one."""
    r = random.Random(f"forms {seed}")
    r.lap, now = divmod(seed // 2, len(FORMS))
    chosen = {now, r.randrange(len(FORMS))} if r.random() < 0.4 else {now}
    for i in sorted(chosen):
        decls, stmts = FORMS[i](r)
        head += decls
        out += stmts


def turn(r, options):
    """The option of this lap through the table."""
    return options[r.lap % len(options)]


def _far(r) -> str:
    """A place beside the other parts, so that a form does not cut them."""
    return f"move(({S.lit(r, 4, 6)}, {S.lit(r, -2, 2)}, {S.lit(r, 0, 1)}))"


def _png() -> str:
    """A picture of 2 x 2 pixels, as a data URI."""
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    rows = b"\0\xff\x20\x10\x20\xff\x10" + b"\0\x20\x10\xff\xff\xff\x20"
    data = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
    return "data:image/png;base64," + base64.b64encode(data).decode()


PICTURE = _png()


def ease(r, d=2) -> str:
    """An `Ease`: a curve by name, a constructor, or a curve made from others."""
    if d <= 0 or r.random() < 0.4:
        family = r.choice(sorted(easing.FAMILIES))
        return family + r.choice(["", ".in", ".out", ".inOut"])
    return r.choice([
        lambda: f"bezier({S.lit(r, 0, 1)}, {S.lit(r, -0.3, 1)}, {S.lit(r, 0, 1)}, {S.lit(r, 0, 1.3)})",
        lambda: f"steps({r.randint(1, 6)})",
        lambda: r.choice(["stops([0, {}, {}, 1])", "stops(0, {}, {})"]).format(S.lit(r, 0, 1), S.lit(r, 0, 1)),
        lambda: f"reverse({ease(r, d - 1)})",
        lambda: f"then({ease(r, d - 1)}, {ease(r, d - 1)})",
        lambda: f"remap({ease(r, d - 1)}, {S.lit(r, 0, 0.3)}, {S.lit(r, 0.6, 1)})",
        lambda: f"clamp({ease(r, d - 1)}, 0, 1)",
        lambda: f"smoothstep({ease(r, d - 1)}, 0.1, 0.9)",
        lambda: f"({ease(r, d - 1)} |> clamp(0, 1))",
    ])()


def _time(r) -> str:
    return r.choice([f"period: {S.lit(r, 0.5, 4)}", f"rate: {S.lit(r, 0.2, 2)}"]) + \
        r.choice(["", f" ease: {ease(r)}"])


# ------------------------------------------------------------------------------- motion
ARM = """\
crane_arm = shape {
  part mast = cyl(0.05, 0.6) |> move((0, 0, 0.3))
  part jib = cube((0.5, 0.06, 0.06)) |> move((0.25, 0, 0.6))
  part claw = cube((0.08, 0.08, 0.12)) |> move((0.45, 0, 0.5))
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, -1, 0))
  anchor lift_axis = axis(segment((0, -0.1, 0.6), (0, 0.1, 0.6)))
  joint lift = hinge jib to:lift_axis -> up_by: angle in -0.6..0.6 rest: 0
  joint grab = slide claw on lift to:(segment((0, 0, 0), (0, 0, -0.2))) -> drop: ratio in 0..1 rest: 0
}"""


@form
def clips(r):
    """Two clips of one mechanism, a line that runs under both, two sets of its
    joints, and a sequence."""
    fan = r.choice(["joint clp_fan = spin clp_c to:(axis((0, 0, 1)))",
                    "joint clp_fan = spin clp_c to:(axis((0, 0, 1))) -> clp_turn: angle in 0..tau rest: 0\n"
                    f"animate clp_fan loop {_time(r)}"])
    # an instance and an array of a shape with a joint, moved from the outside
    arm = ("clp_arm = shape {\n  part post = cube(0.2)\n  part beam = cube((0.1, 0.5, 0.1)) |> move((0, 0, 0.3))\n"
           "  joint swing = hinge beam to:(axis(segment((0, 0, 0.3), (0, 0, 0.4)))) -> a: angle in -1..1 rest: 0\n}")
    far = turn(r, ["clp_one.swing", "clp_row.swing"])
    return [arm], [
        "part clp_one = clp_arm() |> move((-4, 0, 0))",
        "part clp_row = map(count: 2) of { i: index -> clp_arm() |> move((-5, 2 * i, 0)) }",
        f"clip clp_far = {{ animate {far} once period: 1 }}", f"rangeset clp_arms = [{far} over 0..1]",
        f"part clp_a = {S.solid(r, 1)} |> {_far(r)}", f"part clp_b = {S.prim(r)} |> {_far(r)}",
        f"part clp_c = {S.prim(r)}",
        "joint clp_j = hinge clp_a to:(axis(segment((0, 0, 0), (0, 1, 0)))) -> clp_q: angle in -1..1 rest: 0",
        f"joint clp_k = slide clp_b {r.choice(['', 'on clp_j '])}to:(segment((0, 0, 0), (0, 0, 0.5)))"
        " -> clp_s: ratio in 0..1 rest: 0", fan,
        f"clip clp_open = {{\n  animate clp_j once {_time(r)}\n  animate clp_k pingpong {_time(r)}\n}}",
        f"clip clp_shut = {{ animate clp_j over 1..-1 once {_time(r)} }}",
        f"rangeset clp_work = [clp_j{turn(r, ['', ' over 0..1', ' = 0.5'])}, clp_k]", "rangeset clp_park = [clp_k = 0]",
        "param clp_size: distance in 0.1..0.5 = 0.2", "param clp_sides: count in <3, 4> = 3",
        "part clp_bar = prism(clp_sides, clp_size, 0.3) |> move((-7, 0, 0))",
        f"loadout clp_big = [clp_size = {turn(r, ['0.4', '0.1 + 0.3', '0.5'])}]", "loadout clp_square = [clp_sides = 4, clp_size = 0.1]",
        f"sequence clp_all = [clp_open, clp_shut, {{ animate clp_k over 1..0 once period: {turn(r, [1, 2])} }}]"]


@form
def eased(r):
    """One param that drives a pose or a size, over a part of its range."""
    kind, dom = turn(r, [("ratio", "0..1"), ("scale", "0.5..2"), ("length", "0..0.4")])
    lo, hi = dom.split("..")
    body = r.choice([f"{S.solid(r, 1)} |> move((0, 0, ese_t))", "disc(0.3) |> extrude(0.2 + 0.3 * ese_t)",
                     f"{S.prim(r)} |> scale((1, 1, 1 + ese_t))"])
    mode = r.choice(["loop", "pingpong", "once"])
    over = f" over {lo}..{round((float(lo) + float(hi)) / 2, 2)}" if r.random() < 0.6 else ""
    return [], [f"param ese_t: {kind} in {dom} = {lo}", f"part ese_p = {body} |> {_far(r)}",
                f"let ese_curve: Ease = {ease(r, 3)}",
                f"animate ese_t{over} {mode} period: {S.lit(r, 1, 3)} ease: ese_curve"]


@form
def stacked(r):
    """A mechanism on its own port, with a second joint on the first."""
    flag = r.choice(["", " reversed"])
    return [ARM], [
        "part stk_base = cube((0.8, 0.8, 0.2)) |> move((-4, 0, 0))",
        f"joint stk_pan = spin crane_arm() to:(planar(normal: (0, 0, 1)) on stk_base @ center) by:foot{flag}"
        " -> stk_az: angle in 0..tau rest: 0" if r.random() < 0.3 else
        "part stk_arm = crane_arm()\n"
        f"joint stk_pan = spin stk_arm to:(planar(normal: (0, 0, 1)) on stk_base @ center) by:foot{flag}"
        " -> stk_az: angle in 0..tau rest: 0\n"
        f"joint stk_tip = hinge stk_arm on stk_pan to:(stk_arm.foot.up){flag} -> stk_el: angle in -0.4..0.4 rest: 0"]


@form
def seats(r):
    """`attach` with each of its words."""
    face = f"planar(normal: {r.choice(['(0, 0, 1)', '(1, 0, 0)', '(0, -1, 0)'])}) on set_host"
    place = f"({S.lit(r, 0.2, 0.8)}, {S.lit(r, 0.2, 0.8)})"
    return ["set_peg = shape {\n  part pin = cyl(0.04, 0.2) |> move((0, 0, 0.1))\n"
            "  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1))\n}"], [
        f"part set_host = {S.edged(r)} |> move((0, -4, 0))", f"part set_lid = {S.prim(r)}",
        f"attach set_lid to:({face}) at:{place}" + r.choice(["", f" roll:({S.angle(r)})", " flip"]),
        r.choice([f"attach set_peg() to:({face} @ {place}) by:foot flip",
                  f"part set_foot = cube((0.1, 0.1, 0.04))\nattach set_foot to:({face}) at:{place}"
                  " by:(planar(normal: (0, 0, -1)) on set_foot)"])]


@form
def by_ports(r):
    """A layout of a unit that stands on its own port."""
    n = r.randint(2, 4)
    scatter = f"scatter(count: {r.randint(3, 6)}, seed: {r.randint(0, 9)}, by: foot) on (planar(normal: (0, 0, 1)) on cube(1.5))"
    layout = turn(r, [
        f"ring(count: {n}, radius: {S.lit(r, 0.4, 0.8)}, by: foot)", f"radial(count: {n}, radius: 0.5, by: foot)",
        f"linear(count: {n}, offset: (0.4, 0, 0), by: foot)", f"grid(rows: 2, cols: {n}, gap: (0.4, 0.4), by: foot)",
        f"map(count: {n}, by: foot)", scatter])
    unit = f"nub(h: {S.lit(r, 0.1, 0.3)})"
    return ["nub = shape {\n  param h: length in 0.05..0.5 = 0.2\n"
            "  part stem = cyl(0.03, h) |> move((0.1, 0, h / 2))\n"
            "  anchor foot = frame(origin: (0.1, 0, 0), normal: (0, 0, 1))\n}"], [
        f"part byp_a = {layout} of {{ {unit} }}"]


# ------------------------------------------------------------------- blocks, params, output
@form
def blocks(r):
    """A `fn` and a closure with a block body, and params of each kind."""
    return [f"fn blk_arm(at: Frame, w: distance = 0.1): Solid = {{\n  let bar = cube((0.5, w, w))\n"
            f"  let tip = {S.prim(r)} |> scale(0.3) |> move((0.3, 0, 0))\n  result (bar ∪ tip) |> align(at)\n}}"], [
        f"param blk_size: choice in <0.2, 0.4> = {r.choice([0.2, 0.4])}",
        f"param blk_i: index in 1..3 = {r.randint(1, 3)}", f"param blk_k: scale in 0.5..2 = {S.lit(r, 0.5, 2)}",
        f"param blk_on: bool = true",
        f"part blk_a = place(ring(count: 3, radius: 1)) of {{ f: Frame ->\n  let s = blk_arm(f, w: blk_size)\n"
        f"  result s |> scale(blk_k) }} |> move((0, 5, 0.1 * blk_i))",
        "where blk_on", "part blk_b = group([map(count: blk_i) of { k: index -> cube(0.2) |> move((0.3 * k, 5, 2)) }])",
        "part blk_c = loft([disc(0.2), disc(0.3) |> move((0, 0, 0.3)), disc(0.1) |> move((0, 0, 0.6))], ruled: false) |> move((0, 7, 0))"]


@form
def emitted(r):
    """`emit` gives the order of the output, and leaves a part out."""
    some = r.choice(["[emt_b, emt_a]", "[emt_a]", "emt_b", "[p0, emt_b]"])
    return [], [f"part emt_a = {S.prim(r)} |> {_far(r)}", f"part emt_b = {S.solid(r, 1)} |> {_far(r)}", f"emit {some}"]


@form
def ready_made(r):
    """The library of the language."""
    wood = r.choice(["oak", "walnut", "cherry", "maple"])
    return ['import std "materials" as mat'], [
        f"part std_a = {S.solid(r, 1)} |> {_far(r)}", f"part std_b = {S.edged(r)} |> {_far(r)}",
        f"finish std_a with: mat.{wood}" + r.choice(["", "(mat.along_z)", "(trunk: mat.along_y)"]),
        "finish std_b with: mat.brass"]


# -------------------------------------------------------------------------------- shapes
@form
def on_rows(r):
    """A row on a path, with its turns, and a row on a wall by a metric step."""
    rail = r.choice([S.open_path, S.closed_path])(r)
    turn = r.choice([", up: (0, 0, 1)", ", up: (0, 1, 1)", f", roll: {S.angle(r)}", ""])
    step = r.choice(["", f", offset: {S.lit(r, 0.05, 0.12)}"])
    return [], [
        f"part row_a = linear(count: {r.randint(2, 6)}{step}{turn}) along {rail} of "
        + r.choice(["{ cube((0.05, 0.03, 0.08)) }", "[cube(0.05), cube((0.05, 0.02, 0.1)) |> scale((1, -1, 1))]"]),
        f"part row_b = linear(count: 3, gap: {S.lit(r, 0.1, 0.2)}) on (cylindrical on cyl(0.5, 1)) of {{ sphere(0.05) }}"
        f" |> {_far(r)}"]


@form
def walls(r):
    """Both walls of a hollow host, for a layout and for a finish."""
    side = r.choice(["inward", "outward"])
    lay = r.choice([f"linear(count: 4, facing: {side}, spread: (0.1..0.8))", f"ring(count: 4, radius: 0.08, facing: {side})",
                    f"radial(count: 4, radius: 0.08, facing: {side})", f"grid(rows: 2, cols: 3, facing: {side})"])
    host, wall = turn(r, [
        ("annulus(0.4, 0.5) |> extrude(0.8)", "cylindrical"), ("cyl(0.5, 0.8) |> shell(0.06)", "cylindrical"),
        ("sweep(annulus(0.06, 0.1)) along circle(0.6)", "tubular"),
        ("cone(0.5, 0.8, 0.2) |> shell(0.05)", "conical"), ("sphere(0.5) |> shell(0.05)", "spherical")])
    # the mount of the bore of a cone or a sphere is a refusal, and a finish of it is legal
    # each wall comes with an axis in one lap of the five, and with none in the next
    pole = "axis: (0, 0, 1), " if r.lap // 5 % 2 and wall != "tubular" else ""
    out = [f"part wll_h = ({host}) |> move((0, 0, 4))",
           f"finish ({wall}({pole}facing: {side}) on wll_h) with: {S.paint(r)}",
           f"part wll_v = {lay} on (revolve(polyline([(0.5, 0, 0), (0.7, 0, 0.4), (0.6, 0, 0.8)]), tau))"
           f" of {{ sphere(0.05) }} |> {_far(r)}"]
    if wall in ("cylindrical", "tubular"):
        out.append(f"part wll_m = grid(rows: 2, cols: 4) on ({wall}(facing: {side}) on wll_h) of {{ sphere(0.03) }}")
    return [], out


@form
def sides(r):
    """All the sides of a body that an outline makes along a way, and the one toward `direction:`."""
    w, h = S.lit(r, 0.3, 0.5), S.lit(r, 0.15, 0.25)
    rail = r.choice(["segment((0, 0, 0), (0, 0, 1))", "arc((0, 0, 0), 0.8, 0°, 60°)"])
    host = turn(r, [
        f"sweep(quad({w}, {h})) along {rail}", f"quad({w}, {h}) |> round(0.03) |> extrude(0.8)",
        f"loft(quad({w}, {h}), quad({h}, {h}) |> move((0, 0, 0.8)))", "prism(6, 0.3, 0.8)",
        f"(quad({w}, {h}) ∖ quad(0.2, 0.08)) |> extrude(0.8)",
        f"loft([quad({w}, {h}), ngon(4, 0.2) |> rotz(45°) |> move((0, 0, 0.4)), quad({h}, {h}) |> move((0, 0, 0.8))])"])
    way = r.choice(["(1, 0.1, 0)", "(-1, 0.1, 0)", "(0.1, 1, 0.1)", "(0.1, -1, 0)"])
    return [], [f"part sid_h = ({host}) |> move((0, 0, 5))",
                f"finish (tubular(direction: {way}) on sid_h) with: {S.paint(r)}",
                f"part sid_m = grid(rows: 3, cols: 2) on (tubular(direction: {way}) on sid_h) of {{ sphere(0.02) }}",
                "part sid_w = linear(count: 5) on (tubular on sid_h) of { sphere(0.02) }"]


@form
def reflected(r):
    """`mirror` about a plane that is not through the origin, or turned."""
    plane = r.choice([f"normal: ({S.lit(r, 0.2, 1)}, {S.lit(r, -1, 1)}, 0)", f"axis: {r.choice('xyz')}"])
    at = r.choice(["", f", at: {S.vec(r)}"])
    body = r.choice([f"{{ {S.solid(r, 1)} |> move((0.9, 0.2, 0.9)) }}", "[cube(0.2) |> move((0.5, 0.5, 0.5)), sphere(0.2)]"])
    return [], [f"part rfl_a = mirror({plane}{at}) of {body} |> {_far(r)}"]


@form
def cut_edges(r):
    """The faces that a cut made, by the operation and by their direction."""
    op = r.choice(["bevel", "round"])
    pick = turn(r, [f"faces(cte_a, made: {op})", f"faces(cte_a, made: {op}, normal: (1, 0, 1))",
                     f"faces from cte_raw(made: {op})", "faces from cte_raw", "faces(cte_a, axis: (0, 0, 1))"])
    size = r.choice([f"{S.lit(r, 0.02, 0.05)}", f"fillet: {S.lit(r, 0.02, 0.05)}"])
    cuts = r.choice([f", cuts: {r.randint(1, 4)}", ""]) if op == "bevel" else ""
    return [], [f"let cte_raw: Solid = {S.edged(r)} |> {op}({size}{cuts})",
                f"part cte_a = (cte_raw {r.choice(['∪', '∖'])} (cyl(0.1, 2))) |> {_far(r)}", f"finish ({pick}) with: {S.paint(r)}",
                # the reference needs Blender for a map over edges, so its wire is then not compared
                *turn(r, [["part cte_b = map(edges from cte_raw) of { e -> sweep(disc(0.01)) along e }"], [], [], [], []])]


@form
def frames_of(r):
    """The words that make a frame, a point and a line from other values."""
    origin = r.choice(["point(0.2, 0, 1)", "point((0.2, 0.1, 1))", S.vec(r)])
    return [], [f"let frm_f: Frame = frame(origin: {origin}, normal: {r.choice(['(0, 0, 1)', '(1, 0, 0)', '(0, 1, 1)'])},"
                f" up: (0, 1, {S.lit(r, -0.3, 0)}))",
                f"part frm_a = {S.solid(r, 1)} |> align(frm_f) |> {_far(r)}",
                "part frm_c = cube(0.2) |> move((6, 6, 0))",
                "let frm_l: Path = path(axis(segment((0, 0, 0), (0, 0, 0.4))))",
                "joint frm_j = slide frm_c to:frm_l -> frm_s: ratio in 0..1 rest: 0"]


@form
def panels(r):
    """A plate with cells, and a frame with a depth."""
    top = "(planar(normal: (0, 0, 1)))"
    return [], [f"part pnl_a = {S.edged(r)} |> panel(dist: {r.choice(['grid, rows: 2, cols: 3', 'voronoi, count: 9, seed: 2'])},"
                f" gap: 0.03, depth: {S.lit(r, 0.02, 0.06)}) on {top} |> {_far(r)}",
                f"part pnl_b = {S.edged(r)} |> inset(size: (0.3, 0.2), border: 0.03, depth: {S.lit(r, 0.02, 0.05)}) on {top} |> {_far(r)}"]


@form
def measured(r):
    """A bar that is as long as a path, an edge of a box, or a part of the edge."""
    line = turn(r, [S.open_path(r), S.closed_path(r), "((∂ msr_top) ∩ (∂ msr_side)) @ 0.2..0.7", "(∂ msr_top) ∩ (∂ msr_side)",
                    f"{S.open_path(r)} |> scale((1, {S.lit(r, 0.5, 2)}, 1))"])
    return [], ["let msr_h: Solid = box((0, 0, 0), (0.5, 0.7, 0.2))",
                "surface msr_top = planar(normal: (0, 0, 1)) on msr_h", "surface msr_side = planar(normal: (0, 1, 0)) on msr_h",
                f"part msr_a = cube(({r.choice(['', '0.5 * '])}length({line}), 0.05, 0.05)) |> {_far(r)}"]


@form
def swept(r):
    """A section that grows, turns or keeps a direction along its rail, and the sweep of a point."""
    k, a = S.lit(r, 0.2, 0.7), S.angle(r, 20, 300)
    law = turn(r, ["up: (0.2, 0.1, 1)", f"twist: {{ s -> {a} * s }}", f"scale: {{ s -> 1 - {k} * s }}",
                   f"scale: {{ s -> (1 - {k} * s, 1 + s) }}, twist: {a}", "scale: stops([1, 0.4, 1])",
                   f"up: (0.2, 1, 0.1), scale: {{ s -> 1 - {k} * s }}, twist: {{ s -> {a} * s }}"])
    flat = r.choice(["quad(0.1, 0.06)", "ngon(5, 0.06)", "disc(0.05)", "(quad(0.1, 0.06) |> round(0.02))",
                     "annulus(0.03, 0.05)", "polyline([(-0.1, 0, 0), (0.1, 0, 0)])"])
    rail = r.choice([f"segment((0, 0, 0), (0.1, {S.lit(r, -0.3, 0.3)}, 1))", "arc((0, 0, 0), 0.6, 0, 1.5)", "circle(0.6)",
                     "catmull([(0, 0, 0), (0.5, 0.1, 0.1), (1, -0.1, 0), (1.5, 0.1, 0.1)])"])
    if rail.startswith("circle"):      # a closed rail: the last section must be the first
        flat, law = "quad(0.12, 0.12)", r.choice(["twist: { s -> tau / 4 * s }", "scale: stops([1, 0.4, 1])"])
    coil = f"sweep(point({S.lit(r, 0.1, 0.3)}, 0, 0), twist: {{ s -> {r.randint(1, 2)} * tau * s }}) along segment((0, 0, 0), (0, 0, 1))"
    return [], [f"part swp_a = sweep({flat}, {law}) along {rail} |> {_far(r)}", f"let swp_c: Path = {coil}",
                f"part swp_b = sweep(disc(0.02)) along swp_c |> {_far(r)}"]


@form
def turned_corner(r):
    """A bar around the sharp corners of a rail, open or closed, with each `corner:`."""
    a, b = S.lit(r, 0.4, 0.8), S.lit(r, 0.3, 0.7)
    points = [(0, 0, 0), (a, 0, 0), (a, b, 0), *r.choice([[(0, b, 0), (0, 0, 0)], [(a, b, 0.5)], [(0, b, 0.2)]])]
    bar = r.choice(["quad(0.1, 0.06)", "disc(0.04)", "annulus(0.03, 0.05)", "(quad(0.05, 0.05) |> move((0.03, 0, 0)))"])
    corner = r.choice(["miter", "pivot", f"fillet({S.lit(r, 0.08, 0.14)})"])
    law = r.choice(["", ", scale: stops([1, 0.5, 1])"])
    line = ", ".join(f"({x}, {y}, {z})" for x, y, z in points)
    return [], [f"part crn_a = sweep({bar}, corner: {corner}{law}) along (polyline([{line}])) |> {_far(r)}"]


@form
def bent_wood(r):
    """A board that is worked straight and then bent: by itself, in two layers, in copies, and with a cut after it."""
    line = S.bend_path(r)
    board = turn(r, ["cube((length(bwd_r), 0.05, 0.03))", "cube((0.6, 0.05, 0.03)) |> round(0.008)",
                     "cube((0.6, 0.05, 0.03)) |> bevel(edges(cube((0.6, 0.05, 0.03)), direction: (1, 0, 0)), radius: 0.006)",
                     "cube((0.7, 0.06, 0.03)) ∖ (cyl(0.01, 1) |> move((0.2, 0, 0)))",
                     "cone(0.03, 0.6, 0.015) |> roty(90°)", "cyl(0.02, 0.8) |> roty(90°)"])
    up = r.choice(["", ", up: (0, 0, 1)", ", up: (0.2, 1, 0.3)"])
    bend = f"bend(along: bwd_r{up})"
    copies = r.choice([f"({board}) |> {bend}",
                       f"linear(count: 3, offset: (0, 0, 0.2)) of {{ ({board}) |> {bend} }}",
                       f"mirror(axis: x, at: 2) of {{ ({board}) |> {bend} }}",
                       f"(({board}) |> move((0, 0.03, 0)) |> {bend}) ∪ (({board}) |> move((0, -0.02, 0)) |> {bend})",
                       f"(({board}) |> {bend}) ∖ (cyl(0.01, 9) |> move((bwd_r @ 0.5).origin))",
                       f"({board}) |> {bend} |> bend(along: arc((0, 0, 0), 9, 0, 0.3))"])
    return [], [f"let bwd_r: Path = {line}", f"part bwd_a = {copies} |> {_far(r)}",
                "finish bwd_a with: material(base_colour: mix((0.5, 0.3, 0.1), (0.8, 0.6, 0.4), "
                "mask: pattern(wave, pitch: 0.02)))"]


@form
def pieces(r):
    """A solid in pieces, as geometry and as a `break`."""
    cells = turn(r, [f"dist: grid, nx: {r.randint(1, 3)}, ny: 2, nz: {r.randint(1, 2)}", f"nx: 2, ny: {r.randint(1, 3)}",
                      f"dist: voronoi, count: {r.randint(4, 9)}, seed: {r.randint(0, 9)}", f"dist: poisson, count: {r.randint(4, 9)}"])
    whole = r.choice(["pcs_b", "[pcs_b, pcs_c]"])
    return [], [f"part pcs_a = {S.edged(r)} |> fracture({cells}, gap: {S.lit(r, 0, 0.03)}) |> {_far(r)}",
                f"part pcs_b = {S.solid(r, 1)} |> {_far(r)}", f"part pcs_c = {S.edged(r)} |> {_far(r)}",
                f"break {whole} with: fracture({cells})"]


# ---------------------------------------------------------------------------- appearance
@form
def marks(r):
    """A mark of each outline: raised, cut, or painted with a picture."""
    flat = turn(r, [f"square({S.lit(r, 0.1, 0.2)})", f"ngon({r.randint(3, 8)}, 0.1)", "annulus(0.05, 0.1)",
                     f"sector(0.12, 0°, {S.angle(r, 60, 270)})", "polygon([(-0.1, -0.1), (0.1, -0.1), (0, 0.1)])",
                     "(quad(0.2, 0.1) |> round(0.03) |> rotz(30°))", "disc(0.1)"])
    use = r.choice(["emboss mrk_m depth: 0.02", f"engrave mrk_m depth: 0.02 with: {S.paint(r)}",
                    f'finish mrk_m with: texture(image: "{PICTURE}")',
                    "finish mrk_m with: material(base_colour: (0.9, 0.8, 0.1), alpha: 1 - mrk_wear)"])
    host, face = r.choice([("cube((0.9, 0.9, 0.3))", "planar(normal: (0, 0, 1))"), ("cyl(0.5, 0.9)", "cylindrical")])
    return [], [f"part mrk_h = {host} |> {_far(r)}", f"surface mrk_f = {face} on mrk_h",
                "let mrk_grain: Frame = frame(origin: (0, 0, 0), normal: (0, 0, 1))",
                "let mrk_wear: Texture = smoothstep(pattern(noise, pitch: 0.09, frame: mrk_grain), 0.5, 0.56)",
                f"surface mrk_m = {flat} on mrk_f @ {r.choice(['center', '(40%, 60%)'])}", use]


@form
def pictures(r):
    """An image, by its name, with each way to read it."""
    keys = r.choice(["", ", decode: srgb", ", decode: linear"]) + r.choice(["", ", filter: linear", ", filter: nearest"])
    size = r.choice(["", ", scale: 2", ", pitch: 0.3"])
    slot = r.choice(["base_colour", "roughness" if "srgb" not in keys else "base_colour"])
    uv = turn(r, ["box", "triplanar", "generated", "chart"])
    return [], [f'let pic_s: String = "{PICTURE}"', f"let pic_t: Texture = texture(image: pic_s{size}{keys})",
                f"part pic_a = {S.solid(r, 1)} |> {_far(r)}", f"finish pic_a with: material({slot}: pic_t) uv: {uv}"]


@form
def leaves(r):
    """Each pattern, with a unit, a frame, a stretch, a phase, colours and a range."""
    kind, head = turn(r, [(k, h) for h in ("pattern(", "texture(pattern: ")
                          for k in ("checker", "grid", "noise", "gradient", "dots", "voronoi", "wave", "rings")])
    size = r.choice([f"scale: {r.randint(2, 9)}", f"pitch: {S.lit(r, 0.05, 0.3)}"])
    grain = r.choice(["", ", frame: lvs_f", f", frame: lvs_f, stretch: {r.randint(2, 20)}"])
    phase = r.choice(["", f", phase: {S.lit(r, 0, 1)}", ", phase: 0.4 * pattern(noise, pitch: 0.2)"]) if kind in ("wave", "rings") else ""
    if head == "pattern(":
        leaf = f"pattern({kind}, {size}{grain}{phase})"
    else:
        ends = r.choice(["", ", range: (0.2, 0.7)", ", colours: [(0.8, 0.2, 0.1), (0.1, 0.1, 0.2)]"])
        leaf = f"texture(pattern: {kind}, {size}{grain}{phase}{ends})"
    slot = "base_colour" if "colours" in leaf else r.choice(["base_colour", "roughness", "metallic", "normal"])
    return [], [f"let lvs_f: Frame = frame(origin: {S.vec(r)}, normal: {S.vec(r, 1)})", f"part lvs_a = {S.solid(r, 1)} |> {_far(r)}",
                f"finish lvs_a with: material({slot}: {leaf})"]


@form
def substances(r):
    """The channels of a material that a pattern does not fill, and its weight."""
    glass = f"transmission: {S.lit(r, 0.5, 1)}, ior: {S.lit(r, 1.1, 2)}"
    lamp = f"emission: ({S.lit(r, 0, 1)}, 0.4, 0.1), emission_strength: {S.lit(r, 1, 9)}"
    more = turn(r, [glass, f"alpha: {S.lit(r, 0.2, 1)}", lamp, f"normal: {S.field(r)}", 'name: "Steel A"'])
    kind, core = r.choice([(f"{more}, inside: sbs_core", ""), (more, " inside: sbs_core")])
    return [], [f"let sbs_core: Material = material(base_colour: (0.5, 0.3, 0.2), density: {r.randint(400, 8000)})",
                f"part sbs_a = {S.solid(r, 1)} |> {_far(r)}",
                f"finish sbs_a with: material(base_colour: (0.3, 0.5, 0.7), {kind}){core}"]


@form
def fitted(r):
    """The box of a shape, as geometry, as a host, and with one of its edges. The shapes have an exact box."""
    whole = turn(r, [S.prim(r), f"({S.edged(r)} ∪ {S.prim(r)})", f"group([{S.prim(r)}, {S.edged(r)}])",
                     f"linear({r.randint(2, 4)}, (0.6, 0, 0)) of {{ {S.prim(r)} }}", "(cube(1) ∖ cyl(0.2, 2))"])
    return [], [f"let fit_a = {whole} |> {_far(r)}", "let fit_box: Solid = bounds(fit_a)",
                "let fit_top: Surface = planar(normal: (0, 0, 1)) on fit_box",
                "let fit_side: Surface = planar(normal: (1, 0, 0)) on fit_box",
                "part fit_b = fit_box", "part fit_c = cyl(0.05, 0.2)", "attach fit_c to:(fit_top @ center)",
                "part fit_d = sweep(disc(0.01)) along ((∂ fit_top) ∩ (∂ fit_side))"]


@form
def running_light(r):
    """A band of light that goes along a wire, with a colour that a param drives."""
    return [], ["param lgt_t: ratio in 0..1 = 0", f"part lgt_a = sweep(disc(0.02)) along {S.path(r)} |> {_far(r)}",
                f"finish lgt_a with: material(emission: (0, 1, 1), emission_strength: 9, flow: lgt_t, flow_width: {S.lit(r, 0.05, 0.3)})",
                f"animate lgt_t loop {_time(r)}"]
