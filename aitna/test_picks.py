"""A param that picks a named thing (`picks.py`): the messages, and the law of substitution.

    python3 -m aitna.test_picks             # the Python kernel
    python3 -m aitna.test_picks --update    # write the cases for the Rust kernel

`CASES` holds programs and their rows. `LAWS` holds the meaning: a build with the option `v`
has the IR of the program in which the param is `v`, written by hand. The file
`golden/picks_cases.json` gives both tables to `rust/aitna-core/tests/picks.rs`, so the two
kernels answer the same programs with the same text."""
from __future__ import annotations

import contextlib
import io
import json
import os
import sys

from . import ast as A
from . import ir, modules, picks
from .checker import check_text
from .parser_postfreeze import parse

GOLDEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "golden", "picks_cases.json")
ROOT = "/ws"

RADAR = """red = material(base_colour: (0.8, 0.1, 0.1))
lever = cube((0.3, 0.05, 0.05))
knob = sphere(0.1)
pole = shape {
  param height: distance in 0.2..1 = 0.5
  part rod = cyl(0.02, height)
  anchor foot = cap(at: start) on rod
  anchor tip = cap(at: end) on rod
}
drawer = shape {
  param handle: Solid in <knob, lever> = knob
  param width: distance in 0.5..1 = 0.8
  part front = cube((width, 0.05, 0.3))
  part grip = handle |> move((0, 0.1, 0))
}
"""
CAB = """import "radar" as r
wide = r.drawer(handle: lever, width: 0.9)
"""
FILES = {"radar.aitna": RADAR, "cab.aitna": CAB}

HEAD = """import "radar" as radar
import "cab" as cab
steel = material(base_colour: (0.5, 0.5, 0.5), metallic: 1)
fresh = material(base_colour: (0.9, 0.8, 0.5))
navy = (0.1, 0.1, 0.4)
sand = (0.8, 0.7, 0.5)
let small: index = 0
let large: index = 1
let half: ratio = 1 / 2
knob = sphere(0.1)
lever = cube((0.3, 0.05, 0.05))
fn rod(len: distance): Solid = cyl(0.03, len)
fn when_is(option: Scalar, k: Scalar): Scalar = max(0, 1 - abs(option - k))
pod = shape {
  part base = cube(0.2)
  anchor foot = planar(normal: (0, 0, -1)) on base
}
twin = shape {
  param len: distance in 0.2..1 = 0.5
  part base = cube((0.2, 0.2, 0.1))
  part gun = cyl(0.03, len) |> move((0, 0, 0.3))
  anchor foot = planar(normal: (0, 0, -1)) on base
  anchor tip = cap(at: end) on gun
  joint pan = hinge gun to: (axis((0, 0, 1))) -> aim: angle in 0..1 rest: 0.2
  animate aim loop period: 2
  finish gun with: steel
}
unit = shape {
  param handle: Solid in <knob, lever> = knob
  param size: count in 1..4 = 2
  part grips = map(count: size) of { i: index -> handle |> move((i, 0, 0)) }
}
"""


def shape(body: str) -> str:
    return HEAD + "model = shape {\n" + "\n".join("  " + s for s in body.split("\n")) + "\n}\n"


# name -> (the body of the shape, the rows: `(code, a part of the message)`)
CASES = {
    "solid": ("param p: Solid in <knob, lever, rod(0.4)> = knob\npart a = p", []),
    "kind in lower case": ("param p: solid in <knob, lever> = knob\npart a = p", []),
    "assembly": (
        "param p: Shape in <twin, twin(len: 0.9), radar.pole(height: 0.7)> = twin\n"
        "part hull = cube(1)\npart gun = p\npart ball = sphere(0.02)\n"
        "attach gun to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot\n"
        "attach ball to: (gun.tip @ center)", []),
    "no choice set": ("param p: Solid = knob\npart a = p", [("E-DELIM", "`param p: Solid in <a, b> = a`")]),
    "a range": ("param p: Vec3 in 0..1 = navy\npart a = knob\nfinish a with: material(base_colour: p)",
                [("E-DELIM", "needs a choice set of names")]),
    "no default": ("param p: Solid in <knob, lever>\npart a = p", [("E-CONSTR", "`= knob`")]),
    "default is no option": ("param p: Solid in <knob, lever> = pod\npart a = p",
                             [("E-CONSTR", "the default `pod` is not one of its options: `knob`, `lever`")]),
    "one name twice": ("param p: Solid in <knob, lever, knob> = knob\npart a = p",
                       [("E-CONSTR", "two options with the name `knob`")]),
    "a literal has no name": (
        "param p: Vec3 in <navy, (1, 0, 0)> = navy\npart a = knob\n"
        "finish a with: material(base_colour: p)", [("E-CONSTR", "option 2 has no name")]),
    "a pipe has no name": ("param p: Solid in <knob, (lever |> rotz(1))> = knob\npart a = p",
                           [("E-CONSTR", "option 2 has no name")]),
    "an option reads the pick": (
        "let q = p |> move((1, 0, 0))\nparam p: Solid in <knob, q> = knob\npart a = p",
        [("E-CONSTR", "the option `q` reads 'p'")]),
    "animate": ("param p: Solid in <knob, lever> = knob\npart a = p\nanimate p loop",
                [("E-ANIM", "animate 'p': a pick has no value between two options")]),
    "arithmetic on a colour": ("param p: Vec3 in <navy, sand> = navy\npart a = knob\n"
                               "finish a with: material(base_colour: p * 0.5)", []),
    "arithmetic on a material": ("param p: Material in <steel, fresh> = steel\npart a = knob\nfinish a with: (p * 0.5)",
                                 [("E-SORT", "'*' isn't defined on a Material")]),
    "the sort of an option": (
        "param p: Material in <steel, knob> = steel\npart a = knob\nfinish a with: p",
        [("E-SORT", "with `p` = `knob`: param 'p': the option `knob` is a Solid, and the kind is Material")]),
    "a Solid pick of an assembly": (
        "param p: Solid in <knob, pod> = knob\npart a = p",
        [("E-SORT", "the option `pod` is a Group, and the kind is Solid. Write `Shape`")]),
    "a fn with no call": ("param p: Solid in <knob, rod> = knob\npart a = p",
                          [("E-SORT", "the option `rod` is a `fn`, and a pick takes a thing")]),
    "an option that is not there": ("param p: Solid in <knob, levr> = knob\npart a = p",
                                    [("E-NAME", "with `p` = `levr`: unresolved name 'levr'")]),
    "a sort with no pick": ("param p: Texture in <knob, lever> = knob\npart a = knob\npart b = p",
                            [("E-SORT", "unknown kind 'Texture'")]),
    "choice of things": (
        "param p: choice in <fresh, steel> = fresh\npart a = knob\nfinish a with: p",
        [("E-SORT", "write its sort as the kind: `param p: Material in <fresh, steel> = fresh`"),
         ("E-SORT", "finish `with:` must be a Material")]),
    "choice of numbers": ("let small = 1\nlet big = 2\nparam p: choice in <small, big> = small\npart a = cube(p)", []),
    "a missing port": (
        "param p: Shape in <twin, pod> = twin\npart hull = cube(1)\npart gun = p\n"
        "part ball = sphere(0.02)\nattach gun to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot\n"
        "attach ball to: (gun.tip @ center)",
        [("E-PORT-MISSING", "param 'p': the option `pod` has no port `tip`, and `gun.tip` reads it")]),
    "a missing port of the subject": (
        "param p: Shape in <pod, rod(0.4)> = pod\npart hull = cube(1)\npart gun = p\n"
        "attach gun to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot",
        [("E-PORT-MISSING", "the option `rod(0.4)` has no port `foot`, and `by: foot` reads it")]),
    "a pick for a number": (
        "param p: Solid in <knob, lever> = knob\npart a = cube(1 + when_is(p, 1))",
        [("E-SORT", "fn `when_is` needs a number for `option: Scalar`, and this argument is a Solid")]),
    "a port of an import": (
        "part a = radar.drawer()\npart b = cube(0.1)\nattach b to: a.nope",
        [("E-PORT-MISSING", "`a.nope`: 'a' has no port")]),
    "an argument of an imported shape": (
        "part a = radar.drawer(width: sphere(1))",
        [("E-SORT", "shape `radar.drawer` needs a number for `width: distance`, and this argument is a Solid")]),
    "one number for a vector": (
        "part a = spin(1)\nfn spin(v: Vec): Solid = cube(1) |> move(v)",
        [("E-SORT", "fn `spin` needs a vector for `v: Vec`, and this argument is one number: write `(1, 1, 1)`")]),
    "a count for a distance": (
        "param n: count in 1..4 = 2\npart a = radar.drawer(width: n + 1)",
        [("E-SORT", "shape `radar.drawer` needs a distance for `width: distance`, and this argument is a count")]),
    "a count that becomes a distance": (
        "param n: count in 1..4 = 2\nlet step: distance = 0.1\nlet wide: distance = n\n"
        "fn row(m: count): distance = 0.1 * m\npart a = radar.drawer(width: n * step)\n"
        "part b = radar.drawer(width: wide) |> move((0, 2, 0))\n"
        "part c = radar.drawer(width: row(n)) |> move((0, 4, 0))\n"
        "part d = radar.drawer(width: 0.1 * n) |> move((0, 6, 0))", []),
    "one option": ("param p: Solid in <knob> = knob\npart a = p", [("W-CONST", "one-element choice set")]),
    "an argument by name": (
        "part a = unit(handle: lever)\npart b = unit(lever, 3) |> move((0, 1, 0))\n"
        "part c = radar.drawer(handle: radar.knob) |> move((0, 2, 0))\n"
        "part d = radar.drawer(handle: radar.lever) |> move((0, 3, 0))\npart e = cab.wide |> move((0, 4, 0))", []),
    "a pick goes on": ("param handle: Solid in <knob, lever> = lever\npart a = unit(handle: handle)", []),
    "an argument by number": ("part a = unit(handle: 1)",
                              [("E-CONSTR", "`1` is not an option of 'handle'")]),
    "an argument that is another thing": ("part a = unit(handle: pod)",
                                          [("E-CONSTR", "`pod` is not an option of 'handle'")]),
    "an argument two times": ("part a = unit(lever, handle: knob)", [("E-ARG", "gets 'handle' two times")]),
    "an argument that the program computes": (
        "part a = map([knob, lever]) of { h: Solid -> unit(handle: h) }",
        [("E-CONSTR", "`h` is not an option of 'handle'")]),
    "a local name of an option that is called": (
        "param p: Shape in <pod, twin> = pod\npart a = map(count: 2) of { pod: index -> p() }",
        [("E-BIND", "`p(…)` calls the option `pod`")]),
    "a name of the caller": (
        "part a = radar.drawer(handle: lever)",
        [("E-CONSTR", "`lever` names another thing here. Write `radar.lever` for the option")]),
    "a name of the caller in the same file": (
        "let lever = cube(2)\npart a = unit(handle: lever)",
        [("E-CONSTR", "`lever` names another thing here. Give one of the two another name")]),
    "one option of an outer pick does not fit": (
        "param handle: Solid in <knob, rod(0.4)> = knob\npart a = unit(handle: handle)",
        [("E-CONSTR", "`rod(0.4)` is not an option of 'handle'")]),
    "a pick through the argument of a fn": (
        "param handle: Solid in <knob, lever> = knob\nfn two(h: Solid): Shape = unit(handle: h)\npart a = two(handle)",
        [("E-CONSTR", "`h` is not an option of 'handle'")]),
    "arguments two times": ("param p: Shape in <pod, twin(len: 0.3)> = pod\npart a = p()",
                            [("E-CALL", "the option `twin(len: 0.3)` already has its arguments")]),
}

# name -> (body, values, the body of the program in which the param is that value)
LAWS = {
    "the name of a number": (
        "param size: index in <small, large> = small\nparam much: ratio in <0.25, half> = 0.25\n"
        "part a = cube((1 + size, 1 + much, 1))", {"size": "large", "much": "half"},
        "part a = cube((1 + large, 1 + half, 1))"),
    "a rational number": ("param wide: distance in 0..9 = 1\npart a = cube(wide)", {"wide": "1/3"}, "part a = cube(1 / 3)"),
    "a solid": ("param p: Solid in <knob, lever> = knob\npart a = p |> move((1, 0, 0))\npart b = knob ∪ p",
                {"p": "lever"}, "part a = lever |> move((1, 0, 0))\npart b = knob ∪ lever"),
    "the default": ("param p: Solid in <knob, lever> = lever\npart a = p", {}, "part a = lever"),
    "a colour and a material": (
        "param tint: Vec3 in <navy, sand> = navy\nparam skin: Material in <steel, fresh, radar.red> = steel\n"
        "part a = cube(1)\npart b = knob |> move((0, 0, 1))\nfinish a with: skin\n"
        "finish b with: material(base_colour: tint)", {"tint": "sand", "skin": "radar.red"},
        "part a = cube(1)\npart b = knob |> move((0, 0, 1))\nfinish a with: radar.red\n"
        "finish b with: material(base_colour: sand)"),
    "the material inside": (
        "param tint: Vec3 in <navy, sand> = navy\nparam core: Material in <steel, fresh> = steel\n"
        "part a = cube(1)\nfinish a with: material(base_colour: tint) inside: core",
        {"tint": "sand", "core": "fresh"},
        "part a = cube(1)\nfinish a with: material(base_colour: sand) inside: fresh"),
    "a part that breaks": (
        "param p: Solid in <knob, lever> = knob\npart a = p\nbreak a with: fracture(count: 5)", {"p": "lever"},
        "part a = lever\nbreak a with: fracture(count: 5)"),
    "an assembly": (
        "param p: Shape in <pod, twin(len: 0.9)> = pod\npart hull = cube(1)\npart gun = p\n"
        "attach gun to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot", {"p": "twin(len: 0.9)"},
        "part hull = cube(1)\npart gun = twin(len: 0.9)\n"
        "attach gun to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot"),
    "the subject of an attach": (
        "param p: Shape in <pod, twin(len: 0.9)> = pod\npart hull = cube(1)\n"
        "attach p to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot", {"p": "twin(len: 0.9)"},
        "part hull = cube(1)\nattach twin(len: 0.9) to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot"),
    "layouts": (
        "param p: Shape in <pod, twin> = pod\npart a = map(count: 3) of { i: index -> p |> move((i, 0, 0)) }\n"
        "part b = place(ring(count: 3, radius: 2)) of { p }\npart c = mirror(axis: x) of { p |> move((4, 0, 0)) }",
        {"p": "twin"},
        "part a = map(count: 3) of { i: index -> twin |> move((i, 0, 0)) }\n"
        "part b = place(ring(count: 3, radius: 2)) of { twin }\npart c = mirror(axis: x) of { twin |> move((4, 0, 0)) }"),
    "through a let, a fn and an argument": (
        "param p: Solid in <knob, lever> = knob\nparam len: distance in 0.1..1 = 0.3\n"
        "param q: Solid in <rod(len), p> = rod(len)\nlet two = p ∪ (p |> move((0, 1, 0)))\n"
        "fn lift(s: Solid): Solid = s ∪ (p |> move((0, 0, 1)))\npart a = two\npart b = lift(q)",
        {"p": "lever", "q": "p"},
        "param len: distance in 0.1..1 = 0.3\nlet two = lever ∪ (lever |> move((0, 1, 0)))\n"
        "fn lift(s: Solid): Solid = s ∪ (lever |> move((0, 0, 1)))\npart a = two\npart b = lift(lever)"),
    "a binder with the name of the option": (
        "param p: Solid in <knob, lever> = knob\n"
        "part a = map(count: 2) of { lever: index -> p |> move((lever, 0, 0)) }\n"
        "part b = map(count: 2) of { i: index -> let lever = i\nresult p |> move((lever, 2, 0)) }\n"
        "fn put(lever: distance): Solid = p |> move((0, 0, lever))\npart c = put(3)", {"p": "lever"},
        "part a = map(count: 2) of { i: index -> lever |> move((i, 0, 0)) }\n"
        "part b = map(count: 2) of { i: index -> lever |> move((i, 2, 0)) }\n"
        "fn put(up: distance): Solid = lever |> move((0, 0, up))\npart c = put(3)"),
    "a shape under a binder with its name": (
        "param p: Shape in <pod, twin> = pod\n"
        "part a = map(count: 2) of { twin: index -> p |> move((twin, 0, 0)) }", {"p": "twin"},
        "part a = map(count: 2) of { i: index -> twin |> move((i, 0, 0)) }"),
    "operators of the sort": (
        "param p: Solid in <knob, lever> = knob\nparam tint: Vec3 in <navy, sand> = navy\n"
        "part a = p ∪ rod(0.4)\npart b = cube(1) ∖ p\nfinish a with: material(base_colour: tint * 0.5 + navy)",
        {"p": "lever", "tint": "sand"},
        "part a = lever ∪ rod(0.4)\npart b = cube(1) ∖ lever\n"
        "finish a with: material(base_colour: sand * 0.5 + navy)"),
    "a flat hull": (
        "let low = (0, 0, 0)\nlet high = (0, 1, 0)\nparam p: Vec3 in <low, high> = low\n"
        "part a = hull([p, (1, 0, 0), (1, 1, 0)]) |> extrude(0.1)", {"p": "high"},
        "let low = (0, 0, 0)\nlet high = (0, 1, 0)\npart a = hull([high, (1, 0, 0), (1, 1, 0)]) |> extrude(0.1)"),
}

# The names in the IR of a program that mounts, stamps and mirrors a shape with a pick, and
# whose shape has a part that does not build: ids, edges and skip rows have the plain name.
NAMES = shape("""part hull = cube(1)
attach unit(handle: lever) to: ((planar(normal: (0, 0, 1)) on hull) @ center) by: foot
attach unit(size: 1) to: ((planar(normal: (1, 0, 0)) on hull) @ center) by: foot
spin unit to: ((planar(normal: (0, 1, 0)) on hull) @ center) by: foot
part other = place(ring(count: 2, radius: 3), by: foot) of { unit(handle: lever, size: 3) }
part two = mirror(axis: x) of [unit, unit(lever)]
part three = map(count: 2) of { i: index -> unit(handle: lever, size: 1) |> move((i, 4, 0)) }""").replace(
    "  part grips =", "  anchor foot = pivot((0, 0, 0), about: (0, 0, 1))\n  part broken = cube(1 / 0)\n  part grips =", 1
).replace("spin unit to:", "attach unit() to:")

# a value that a caller sets, and the refusal
NUMBERS = ("param size: index in <small, large> = small\nparam much: ratio in <0.25, half> = 0.25\n"
           "param wide: distance in 0..9 = 1\npart a = cube((1 + size, 1 + much, wide))")
VALUES = [({"p": "pod"}, "param 'p' picks a Solid, and `pod` is not one of its options. Set it to a name: `knob`, `lever`"),
          ({"p": 2}, "param 'p' picks a Solid, and `2` is not one of its options. Set it to a name: `knob`, `lever`"),
          # a param of numbers takes the name of an option too (AF-475)
          ({"size": "largo"}, "param 'size' has no option `largo`. Set it to a name: `small`, `large`"),
          ({"much": "0.5 m"}, "param 'much' has no option `0.5 m`. Set it to a name: `half`"),
          ({"wide": "large"}, "param 'wide' takes a number, and `large` is none")]
VALUE_BODY = "param p: Solid in <knob, lever> = knob\npart a = p"


def value_body(values: dict) -> str:
    return VALUE_BODY if "p" in values else NUMBERS


@contextlib.contextmanager
def _files():
    with modules.source_overlays(ROOT, FILES), modules.import_root(ROOT):
        yield


def rows(src: str) -> list:
    with _files():
        res = check_text(src, name=ROOT + "/model.aitna", base_dir=ROOT, improvements=False)
    return sorted([d.line, d.col, d.code, d.msg] for d in res.diagnostics if d.code[0] in "EW")


PROVENANCE = {"params", "param_values", "source"}


def _strip(v):
    if isinstance(v, dict):
        return {k: _strip(x) for k, x in v.items() if k not in PROVENANCE and "source_ref" not in k}
    return [_strip(x) for x in v] if isinstance(v, list) else v


def wire(src: str, values: dict) -> dict:
    with _files(), contextlib.redirect_stdout(io.StringIO()):
        nodes, numbers = picks.prepare(parse(src), ROOT, "model", values)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "model")
        return ir.asset_to_json(ir.compile_ir(sd, numbers, program=nodes, base_dir=ROOT, source="model.aitna"))


def names() -> dict:
    w = wire(NAMES, {})
    return {"src": NAMES, "parts": [p["id"] for p in w["parts"]], "skips": sorted(set(w["skips"])),
            "edges": [[e["kind"], e.get("child"), e.get("parent")] for e in w["edges"]]}


def table() -> dict:
    return {
        "files": FILES,
        "rows": [{"name": n, "src": shape(b), "rows": rows(shape(b))} for n, (b, _w) in CASES.items()],
        "laws": [{"name": n, "src": shape(a), "values": v, "same": shape(b)} for n, (a, v, b) in LAWS.items()],
        "names": names(),
        "values": [{"src": shape(value_body(v)), "values": v, "error": e} for v, e in VALUES],
    }


def main(argv=None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    npass, fails = 0, []

    def note(ok, text):
        nonlocal npass
        npass += bool(ok)
        if not ok:
            fails.append(text)

    for name, (body, want) in CASES.items():
        got = rows(shape(body))
        note(len(got) == len(want) and all(any(r[2] == c and m in r[3] for r in got) for c, m in want),
             f"rows of `{name}`: got {got}; want {want}")
        note(not any("‹" in r[3] for r in got), f"rows of `{name}`: the mark of a variant shows: {got}")
    for name, (body, values, same) in LAWS.items():
        a, b = wire(shape(body), values), wire(shape(same), {})
        note(not a["skips"] and _strip(a) == _strip(b), f"law `{name}`: {a['skips'] or 'the IR differs'}")
        note("‹" not in json.dumps(a, ensure_ascii=False), f"law `{name}`: the mark of a variant is in the wire")
        note(not rows(shape(body)), f"law `{name}`: {rows(shape(body))}")
    for values, want in VALUES:
        try:
            wire(shape(value_body(values)), values)
            got = "a build"
        except picks.PickError as e:
            got = str(e)
        note(got == want, f"values {values}: got {got}; want {want}")
    said = names()
    note("‹" not in json.dumps(said, ensure_ascii=False) and "unit::grips" in said["parts"]
         and "unit_2::grips" in said["parts"], f"names in the IR: {said}")
    meta = wire(shape(CASES["solid"][0]), {})["params"]["p"]
    note(meta == {"kind": "Solid", "domain": None, "default": "knob",
                  "options": ["knob", "lever", "rod(0.4)"]}, f"the interface record: {meta}")
    text = json.dumps(table(), indent=1, ensure_ascii=False) + "\n"
    if "--update" in argv:
        with open(GOLDEN, "w", encoding="utf-8") as f:
            f.write(text)
    current = open(GOLDEN, encoding="utf-8").read() if os.path.exists(GOLDEN) else ""
    note(current == text, "golden/picks_cases.json is old: run `python3 -m aitna.test_picks --update`")
    print(f"named choices: {npass} passed, {len(fails)} failed")
    for f in fails:
        print("  FAIL", f)
    return 1 if fails else 0


if __name__ == "__main__":
    raise SystemExit(main())
