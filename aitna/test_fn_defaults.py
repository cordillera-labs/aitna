"""Default values for the params of a `fn` (`fn_defaults.py`): the messages, and the law.

    python3 -m aitna.test_fn_defaults             # the Python kernel
    python3 -m aitna.test_fn_defaults --update    # write the cases for the Rust kernel

`LAWS` holds the meaning: a program that leaves out arguments has the IR of the program with each
argument written by hand. `CASES` holds the programs that the checker refuses. The file
`golden/fn_defaults_cases.json` gives both tables to `rust/aitna-core/tests/fn_defaults.rs`."""
from __future__ import annotations

import json
import os
import sys

from . import ast as A
from . import ir, modules, picks
from .checker import check_text
from .parser_postfreeze import parse
from .test_picks import _strip

GOLDEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "golden", "fn_defaults_cases.json")
ROOT = "/ws"

KIT = """import "base" as base
along_x = frame(origin: (0, 0, 0), normal: (1, 0, 0), up: (0, 0, 1))
along_z = frame(origin: (0, 0, 0), normal: (0, 0, 1), up: (1, 0, 0))
wide = 0.5
fn walnut(trunk: Frame = along_x, r: ratio = 0.5): Material =
  material(base_colour: texture(pattern: noise, scale: 2, frame: trunk), roughness: r)
fn paint(x: ratio): Material = material(base_colour: (x, 0, 0))
fn block(w: distance = wide, h: distance = 2 * w): Solid = cube((w, w, h))
fn far(n: distance = 1): Solid = block(h: n) |> move((0, 0, n))
fn up(s: Solid, d: distance = base.step): Solid = s |> move((0, 0, d))
fn soft(a: ratio = 0.2): Ease = bezier(a, 0, 0.5, 1)
fn deep(s: Solid = base.pin): Solid = s |> up
"""
BASE = """step = 2
fn pin(r: distance = 0.1): Solid = sphere(r)
"""
FILES = {"kit.aitna": KIT, "base.aitna": BASE}
I = 'import "kit" as mat\n'
FAR = " |> move((3, 0, 0))"


def model(body, top="") -> str:
    return I + top + "model = shape {\n" + "".join(f"  {x}\n" for x in body.split("\n")) + "}\n"


BLOCK = "fn block(w: distance = 0.5, h: distance = 2 * w): Solid = cube((w, w, h))\n"
# name -> (the program with defaults, the same with each argument written)
LAWS = {
    "a bare name": (model("part p = block", BLOCK), model("part p = block(0.5, 1)", BLOCK)),
    "a call with no argument": (model("part p = block()", BLOCK), model("part p = block(0.5, 1)", BLOCK)),
    "by position": (model("part p = block(1)", BLOCK), model("part p = block(1, 2)", BLOCK)),
    "by name, and the default before it": (
        model("part p = block(h: 3)", BLOCK), model("part p = block(0.5, 3)", BLOCK)),
    "a fn with no params": (model("part p = pin", "fn pin(): Solid = sphere(1)\n"),
                            model("part p = sphere(1)")),
    "an import": (
        model("part p = mat.block\npart q = mat.far(2)" + FAR + "\nfinish p with: mat.walnut\n"
              "finish q with: mat.walnut(trunk: mat.along_z)"),
        model("part p = mat.block(0.5, 1)\npart q = mat.far(2)" + FAR
              + "\nfinish p with: mat.walnut(mat.along_x, 0.5)\n"
                "finish q with: mat.walnut(mat.along_z, 0.5)")),
    "the names of the fn, and not of the caller": (
        model("let wide = 9\npart p = mat.block", "wide = 7\n"), model("part p = mat.block(0.5, 1)")),
    "an import of an import": (
        model("part p = mat.deep\npart q = mat.up(sphere(1))" + FAR),
        model("part p = mat.up(sphere(0.1), 2)\npart q = mat.up(sphere(1), 2)" + FAR)),
    "a pipe": (
        model("part p = cube(1) |> mat.up\npart q = cube(1) |> mat.up(d: 1)" + FAR
              + "\npart r = cube(1) |> tip" + FAR + FAR,
              "fn tip(s: Solid, a: angle = 0.5): Solid = s |> rotx(a)\n"),
        model("part p = mat.up(cube(1), 2)\npart q = mat.up(cube(1), 1)" + FAR
              + "\npart r = cube(1) |> rotx(0.5)" + FAR + FAR)),
    "a fn of the shape reads its params": (
        model("param s: distance = 0.5\nfn b(n: distance = 2 * s): Solid = cube(n)\npart p = b\npart q = b(3)" + FAR),
        model("param s: distance = 0.5\nfn b(n: distance): Solid = cube(n)\npart p = b(2 * s)\npart q = b(3)" + FAR)),
    "a fn of a block": (
        model("part p = both",
              "fn both(): Solid = {\n  let k = 2\n  fn b(n: distance = k): Solid = cube(n)\n"
              "  result b ∪ (b(1) |> move((3, 0, 0)))\n}\n"),
        model("part p = cube(2) ∪ (cube(1) |> move((3, 0, 0)))")),
    "a default reads a later param": (
        model("part p = b\npart q = b(w: 1)" + FAR,
              "fn b(h: distance = 2 * w, w: distance = 0.5): Solid = cube((w, w, h))\n"),
        model("part p = cube((0.5, 0.5, 1))\npart q = cube((1, 1, 2))" + FAR)),
    "a binder with a name that the default reads": (
        model("part p = map(count: 3) of { side: index -> b |> move((side, 0, 0)) }",
              "side = 0.4\nfn b(n: distance = side): Solid = cube(n)\n"),
        model("part p = map(count: 3) of { i: index -> cube(0.4) |> move((i, 0, 0)) }")),
    "a binder with the name of the fn": (
        model("part p = map(count: 3) of { n: index -> cube(n + 1) |> move((9 * n, 0, 0)) }",
              "fn n(k: Scalar = 5): Scalar = k\n"),
        model("part p = map(count: 3) of { i: index -> cube(i + 1) |> move((9 * i, 0, 0)) }")),
    "a fn of the shape hides the one of the file": (
        model("fn b(n: distance = 1): Solid = sphere(n)\npart p = b",
              "fn b(n: distance = 3): Solid = cube(n)\n"),
        model("part p = sphere(1)")),
    "a body with locals": (
        model("part p = b\npart q = c" + FAR,
              "fn b(n: distance = 2): Solid = {\n  let m = n / 2\n  result cube(m)\n}\n"
              "fn c(n: distance = 2): Solid = {\n  let n = 0.5\n  result cube(n)\n}\n"),
        model("part p = cube(1)\npart q = cube(0.5)" + FAR)),
    "in an expression": (
        model("part p = cube(n + 1)\npart q = hull([dot, dot(z: 1)])" + FAR,
              "fn n(k: Scalar = 2): Scalar = k\n"
              "fn dot(z: distance = 0): Solid = sphere(0.2) |> move((0, 0, z))\n"),
        model("part p = cube(3)\npart q = hull([dot(0), dot(1)])" + FAR,
              "fn dot(z: distance): Solid = sphere(0.2) |> move((0, 0, z))\n")),
    "a let": (model("let b = block\npart p = b\npart q = b" + FAR, BLOCK),
              model("let b = block(0.5, 1)\npart p = b\npart q = b" + FAR, BLOCK)),
    "a param, a place and a joint": (
        model("param s: distance = n\npart base = cube(s)\npart arm = cube(0.2)\n"
              "joint j = hinge arm to: spot -> t: angle in 0..1 rest: 0.5",
              "fn n(k: distance = 2): distance = k\n"
              "fn spot(z: distance = 1): Frame = frame(origin: (0, 0, z), normal: (0, 0, 1), up: (1, 0, 0))\n"),
        model("param s: distance = n(2)\npart base = cube(s)\npart arm = cube(0.2)\n"
              "joint j = hinge arm to: spot(1) -> t: angle in 0..1 rest: 0.5",
              "fn n(k: distance): distance = k\n"
              "fn spot(z: distance): Frame = frame(origin: (0, 0, z), normal: (0, 0, 1), up: (1, 0, 0))\n")),
    "a seat and a region": (
        model("part base = cube(2)\npart arm = block\nattach arm to: spot\nfinish faces(base, normal: way) with: mat.walnut",
              BLOCK + "fn spot(z: distance = 1): Frame = frame(origin: (0, 0, z), normal: (0, 0, 1), up: (1, 0, 0))\n"
              "fn way(z: Scalar = 1): Vec3 = (0, 0, z)\n"),
        model("part base = cube(2)\npart arm = block(0.5, 1)\nattach arm to: spot(1)\n"
              "finish faces(base, normal: way(1)) with: mat.walnut(mat.along_x, 0.5)",
              BLOCK + "fn spot(z: distance): Frame = frame(origin: (0, 0, z), normal: (0, 0, 1), up: (1, 0, 0))\n"
              "fn way(z: Scalar): Vec3 = (0, 0, z)\n")),
    "what fills a part, and the cracks of a break": (
        model("part p = cube(1)\npart q = cube(1)" + FAR + "\nfinish [p, q] with: mat.paint(1) inside: [mat.walnut, oak]\n"
              "break p with: fracture(count: many)", "fn oak(d: Scalar = 700): Material = material(density: d)\n"
              "fn many(n: count = 6): count = n\n"),
        model("part p = cube(1)\npart q = cube(1)" + FAR + "\nfinish [p, q] with: mat.paint(1) "
              "inside: [mat.walnut(mat.along_x, 0.5), oak(700)]\nbreak p with: fracture(count: 6)",
              "fn oak(d: Scalar): Material = material(density: d)\n")),
    "an easing curve": (
        model("param q: distance in 0..1 = 0\npart p = cube(1) |> move((q, 0, 0))\n"
              "animate q loop period: 2 ease: soft", "fn soft(a: ratio = 0.2): Ease = bezier(a, 0, 0.5, 1)\n"),
        model("param q: distance in 0..1 = 0\npart p = cube(1) |> move((q, 0, 0))\n"
              "animate q loop period: 2 ease: soft(0.2)", "fn soft(a: ratio): Ease = bezier(a, 0, 0.5, 1)\n")),
    "an easing curve of an import": (
        model("param q: distance in 0..1 = 0\npart p = cube(1) |> move((q, 0, 0))\n"
              "animate q loop period: 2 ease: mat.soft"),
        model("param q: distance in 0..1 = 0\npart p = cube(1) |> move((q, 0, 0))\n"
              "animate q loop period: 2 ease: mat.soft(0.2)")),
    "an option of a pick": (
        model("param m: Material in <mat.walnut, mat.walnut(r: 0.1)> = mat.walnut\n"
              "param s: Solid in <block, block(w: 1)> = block\npart p = s\nfinish p with: m", BLOCK),
        model("part p = block(0.5, 1)\nfinish p with: mat.walnut(mat.along_x, 0.5)", BLOCK)),
    "an instance of a shape with picks": (
        model("part a = unit\npart b = unit(s: ball)" + FAR,
              BLOCK + "ball = sphere(0.3)\nunit = shape {\n  param s: Solid in <block, ball> = block\n"
              "  part body = s\n}\n"),
        model("part a = one\npart b = two" + FAR,
              "one = shape { part body = cube((0.5, 0.5, 1)) }\ntwo = shape { part body = sphere(0.3) }\n")),
    "a default of a fn reads a pick of the shape": (
        model("part a = unit\npart b = unit(s: block(w: 1), tall: 3)" + FAR,
              BLOCK + "ball = sphere(0.3)\nunit = shape {\n"
              "  param s: Solid in <block, block(w: 1), ball> = block\n"
              "  param skin: Material in <mat.walnut, mat.walnut(r: 0.1)> = mat.walnut\n"
              "  param tall: distance = 2\n"
              "  fn stack(top: Solid = s, by: distance = tall): Solid = s ∪ (top |> move((0, 0, by)))\n"
              "  part body = stack\n  finish body with: skin\n}\n"),
        model("part a = one\npart b = two" + FAR,
              "one = shape {\n  part body = cube((0.5, 0.5, 1)) ∪ (cube((0.5, 0.5, 1)) |> move((0, 0, 2)))\n"
              "  finish body with: mat.walnut(mat.along_x, 0.5)\n}\n"
              "two = shape {\n  part body = cube((1, 1, 2)) ∪ (cube((1, 1, 2)) |> move((0, 0, 3)))\n"
              "  finish body with: mat.walnut(mat.along_x, 0.5)\n}\n")),
    "a default calls another fn with a default": (
        model("part p = b", "fn a(n: distance = 2): distance = n\nfn b(w: distance = a): Solid = cube(w)\n"),
        model("part p = cube(2)")),
}
TWO = "fn b(w: distance, h: distance = 1): Solid = cube((w, w, h))\n"
ONE = "part p = cube(1)"
# name -> (program, the rows: code and a part of the text)
CASES = {
    "a missing param": (model("part p = b(h: 2)", TWO), [("E-ARG", "fn `b` needs `w`. It takes `w`, `h`.")]),
    "a bare name with a missing param": (model("part p = b", TWO), [
        ("E-ARG", "`b` is a `fn` and needs `w`, so its name alone is no value. Call it: `b(w: …)`, or give")]),
    "a bare name of an import": (model(ONE + "\nfinish p with: mat.paint"), [
        ("E-ARG", "`mat.paint` is a `fn` and needs `x`")]),
    "a default of another sort, with no call": (
        model(ONE, "fn b(w: distance = sphere(1)): Solid = cube(w)\n"),
        [("E-SORT", "fn `b` needs a number for `w: distance`, and its default is a Solid")]),
    "a default that is a count, for a distance": (
        model("part p = b(2)", "fn b(n: count, w: distance = n): Solid = cube((w, w, 1))\n"),
        [("E-SORT", "fn `b` needs a distance for `w: distance`, and its default is a count")]),
    "a default reads no name": (model(ONE, "fn b(w: distance = nope): Solid = cube(w)\n"), [("E-NAME", "nope")]),
    "a default reads itself": (model(ONE, "fn b(w: distance = w): Solid = cube(w)\n"),
                               [("E-CONSTR", "the default of `w` depends on itself (`w` → `w`)")]),
    "two defaults read each other": (
        model("part p = b(w: 1)", "fn b(w: distance = h, h: distance = w): Solid = cube((w, w, h))\n"),
        [("E-CONSTR", "the default of `w` depends on itself (`w` → `h` → `w`)")]),
    # no crash: the variants come from the `fn` that the call reads, the last one
    "two fns with one name, the last one with a default": (
        model("part p = b(1)", "fn b(): Solid = cube(1)\nfn b(w: Scalar, d: Scalar = 2): Solid = cube(w * d)\n"),
        [("E-BIND", "already has a fn with the name 'b'")]),
    "two fns with one name, the first one with a default": (
        model("part p = b(1)", "fn b(w: Scalar, d: Scalar = 2): Solid = cube(w * d)\nfn b(): Solid = cube(1)\n"),
        [("E-BIND", "already has a fn with the name 'b'"), ("E-ARG", "It takes no argument")]),
    "a default with no sort": (model(ONE, "fn b(w = 1): Solid = cube(w)\n"), [("E-BIND", "must be annotated")]),
    "an unknown argument": (model("part p = b(k: 1)", TWO), [("E-ARG", "no parameter `k`")]),
    "a value is no function": (model("let c = b\npart p = c(2)", "fn b(n: distance = 1): Solid = cube(n)\n"),
                               [("E-CALL", "'c' is a let")]),
}


def _in_files(run):
    with modules.source_overlays(ROOT, FILES), modules.import_root(ROOT):
        return run()


def rows(src: str) -> list:
    res = _in_files(lambda: check_text(src, name=ROOT + "/model.aitna", base_dir=ROOT, improvements=False))
    return sorted([d.line, d.col, d.code, d.msg] for d in res.diagnostics if d.severity == "error")


def wire(src: str) -> dict:
    def build():
        nodes = picks.program(parse(src), ROOT)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "model")
        return ir.asset_to_json(ir.compile_ir(sd, program=nodes, base_dir=ROOT, source="model.aitna"))
    return _in_files(build)


def table() -> dict:
    return {"files": FILES,
            "laws": [{"name": n, "src": a, "same": b} for n, (a, b) in LAWS.items()],
            "rows": [{"name": n, "src": s, "rows": rows(s)} for n, (s, _w) in CASES.items()]}


def main(argv=None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    npass, fails = 0, []

    def note(ok, text):
        nonlocal npass
        npass += bool(ok)
        if not ok:
            fails.append(text)

    for name, (src, same) in LAWS.items():
        a, b = wire(src), wire(same)
        note(not a["skips"] and not b["skips"] and _strip(a) == _strip(b),
             f"law `{name}`: {a['skips'] or b['skips'] or 'the IR differs'}")
        note("‹" not in json.dumps(a, ensure_ascii=False), f"law `{name}`: the mark of a variant is in the wire")
        note(not rows(src) and not rows(same), f"law `{name}`: {rows(src) or rows(same)}")
    for name, (src, want) in CASES.items():
        got = rows(src)
        note(len(got) == len(want) and all(any(r[2] == c and m in r[3] for r in got) for c, m in want),
             f"rows of `{name}`: got {got}; want {want}")
        note(not any("‹" in r[3] for r in got), f"rows of `{name}`: the mark of a variant shows: {got}")
    text = json.dumps(table(), indent=1, ensure_ascii=False) + "\n"
    if "--update" in argv:
        with open(GOLDEN, "w", encoding="utf-8") as f:
            f.write(text)
    current = open(GOLDEN, encoding="utf-8").read() if os.path.exists(GOLDEN) else ""
    note(current == text, "golden/fn_defaults_cases.json is old: run `python3 -m aitna.test_fn_defaults --update`")
    print(f"defaults of a fn: {npass} passed, {len(fails)} failed")
    for f in fails:
        print("  FAIL", f)
    return 1 if fails else 0


if __name__ == "__main__":
    raise SystemExit(main())
