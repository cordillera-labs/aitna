"""The checkers and the builds read a declared sort, and they do not guess an unknown one.

    python3 -m aitna.test_declared_sorts            # the reference
    python3 -m aitna.test_declared_sorts --rust     # the binary `AITNA_RUST_BIN` too

UNITS (AF-360). A joint reads the kind of its driver. `DRIVERS` holds an expression and its kind.
The joint `-> s = the expression` has the diagnostics and the motion of `-> s = out` with
`let out: <kind> = the expression`, where the kind is written in lower case.

CASE (AF-457). A `param` and the DOF of a joint with `Ratio` or `RATIO` have the diagnostics and
the motion of `ratio`.

UNKNOWN (AF-361). A `fn` with no result sort hides the sort of its value. Each argument of the
calls of `test_slot_sorts` becomes such a `fn`, in each place of `PLACES`. The program then has
<<<<<<< e84b2b7779c92a500bc8e4d3455a886f4687fc80
no error and no warning that the visible value does not have. One rule is left out, because it
asks for a declaration: a count must be known to be whole (AF-447)."""
=======
no error and no warning that the visible value does not have."""
>>>>>>> 9ac3d7704bbe79b6031badf41bb420fbd98663ad
from __future__ import annotations

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile

from . import ast as A
from . import ir, picks
from .checker import check_text
from .parser_postfreeze import parse
from .test_slot_sorts import CALLS, DEFS, bare

KIT = """\
let half: Ratio = 0.5
fn reach(a: ratio): Length = 0.2 * a
fn full(a: ratio = 1): RATIO = a
"""
FILE = """\
import "kit" as k
let part_of: RATIO = 0.5
let plain = 0.5
fn reach(a: ratio): length = 0.2 * a
fn raw(a: ratio) = 0.2 * a
fn number(a: ratio): Scalar = a
fn full(a: ratio = 1): Ratio = a
"""
# (a line of the shape, the driver, its kind or None)
DRIVERS = [
    ("let way: Ratio = min(1, drive)", "way", "ratio"),
    ("let way: ratio = min(1, drive)", "way", "ratio"),
    ("let way: Distance = min(1, drive)", "way", "distance"),
    ("let way: LENGTH = min(1, drive)", "way", "length"),
    ("let way: Angle = min(1, drive)", "way", "angle"),
    ("let way: Scalar = drive", "way", "ratio"),
    ("let way = reach(drive)", "way", "length"),
    ("", "reach(drive)", "length"),
    ("", "drive |> reach", "length"),
    ("", "k.reach(drive)", "length"),
    ("", "drive |> k.reach", "length"),
    ("", "raw(drive)", None),
    ("", "number(drive)", None),
    ("", "full()", "ratio"),
    ("", "full", "ratio"),
    ("", "k.full()", "ratio"),
    ("", "full(drive)", "ratio"),
    ("", "drive * reach(1)", "distance"),
    ("", "reach(drive) / reach(1)", "ratio"),
    ("", "reach(drive) + 0.1", "length"),
    ("", "-reach(drive)", "length"),
    ("", "-drive", "ratio"),
    ("", "part_of * drive", "ratio"),
    ("", "k.half * drive", "ratio"),
    ("", "k.half", "ratio"),
    ("", "plain * drive", None),
    ("", "min(1, drive)", None),
    ("fn own(a: ratio): Ratio = a", "own(drive)", "ratio"),
    ("fn reach(a: ratio): ratio = a", "reach(drive)", "ratio"),
    ("let part_of = 0.4", "part_of", None),
]
JOINTS = {
    "slide": "slide peg to:(segment((0, 0, 0), (0, 0, 0.13)))",
    "travel": "travel peg to:(segment((0, 0, 0), (0, 0, 0.13)))",
    "hinge": "hinge peg to:(axis(segment((0, 0, 0), (0, 0, 0.13))))",
}
# a length on a hinge: (the driver, is it an error)
HINGES = [
    ("reach(drive)", True),
    ("k.reach(drive)", True),
    ("2 * reach(drive)", True),
    ("reach(drive) / 0.03", False),          # a rope over the radius of its drum
    ("-(reach(drive) - reach(0)) / 0.03", False),
    ("reach(drive) / reach(1)", False),
]
PLACES = [
    "{}", "({}) ∖ cube(0.2)", "({}) ∪ disc(1)", "({}) ∩ sphere(1)", "({}) |> extrude(0.1)",
    "sweep(disc(0.1)) along ({})", "({}) |> bevel(0.01)", "({}) |> thicken(0.1)",
    "fill({}) |> extrude(0.1)", "cube(1) |> move({})", "cube({})", "weld({}, cube(1))",
    "loft({}, disc(1))", "loft([{}, disc(1)]) ∖ cube(0.1)", "revolve({})", "offset({}, 0.1)",
    "cube(1) |> move(({}) @ (0.5, 0.5))", "({}) + 1", "group([{}, cube(1)])",
    "round(edges of ({}), 0.01)",
]


def rig(joint: str, line: str, driver: str) -> str:
    return (FILE + "s = shape {\n  param drive: ratio in 0..1 = 0.5\n"
            + f"  {line}\n  part peg = cube(0.1)\n  joint go = {JOINTS[joint]} -> s = {driver}\n}}\n")


def hidden() -> list:
    """`(the visible program, the hidden one, what to print)`."""
    out = []
    for line in CALLS.strip().split("\n"):
        opened, slots = [], []
        for i, c in enumerate(line):
            if c == "⟨":
                opened.append(i)
            elif c == "⟩":
                slots.append((opened.pop(), i))
        for a, b in sorted(slots):
            call = bare(line[:a]) + "hidden()" + bare(line[b + 1:])
            fn = f"fn hidden() = {bare(line[a + 1:b])}\n"
            for place in PLACES:
                def program(fns, x):
                    return f"{DEFS}{fns}s = shape {{\n  part b = {place.replace('{}', x)}\n}}\n"
                out.append((program("", bare(line)), program(fn, call), f"{fn.strip()}: {place.replace('{}', call)}"))
    return out


<<<<<<< e84b2b7779c92a500bc8e4d3455a886f4687fc80
def judged(code: str, msg: str) -> str:
    """`code`, or no code for the rule that a count is known to be whole."""
    return "" if "takes a whole number, and" in msg and "can have a fraction" in msg else code


=======
>>>>>>> 9ac3d7704bbe79b6031badf41bb420fbd98663ad
def codes(rows) -> set:
    return {c for c in rows if c.startswith(("E-", "W-"))}


def reference(text: str, root: str) -> list:
<<<<<<< e84b2b7779c92a500bc8e4d3455a886f4687fc80
    return sorted(judged(d.code, d.msg) for d in check_text(text, base_dir=root).diagnostics)
=======
    return sorted(d.code for d in check_text(text, base_dir=root).diagnostics)
>>>>>>> 9ac3d7704bbe79b6031badf41bb420fbd98663ad


def rust_checks(paths: list) -> list:
    out = []
    for i in range(0, len(paths), 500):
        said = subprocess.run([os.environ["AITNA_RUST_BIN"], "check", "--json", *paths[i:i + 500]],
                              capture_output=True, text=True).stdout.splitlines()
<<<<<<< e84b2b7779c92a500bc8e4d3455a886f4687fc80
        out += [sorted(judged(d["code"], d["msg"]) for d in json.loads(x)["diags"]) for x in said]
=======
        out += [sorted(d["code"] for d in json.loads(x)["diags"]) for x in said]
>>>>>>> 9ac3d7704bbe79b6031badf41bb420fbd98663ad
    return out


def rests(wire: dict) -> list:
    return [round(j["rest"] or 0, 9) for j in wire["joints"]]


def reference_motion(text: str, root: str) -> list:
    nodes, values = picks.prepare(parse(text), root, "s")
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    with contextlib.redirect_stdout(io.StringIO()):
        return rests(ir.asset_to_json(ir.compile_ir(sd, values, program=nodes, base_dir=root)))


def rust_motion(path: str) -> list:
    out = subprocess.run([os.environ["AITNA_RUST_BIN"], "compile", "--json", path], capture_output=True, text=True)
    return rests(json.loads(json.loads(out.stdout)["wire"]))


def units(root: str, rust: bool) -> list:
    fails, texts = [], []
    for joint in ("slide", "travel"):
        for line, driver, kind in DRIVERS:
            said = rig(joint, line, driver)
            same = rig(joint, f"{line}\n  let out: {kind} = {driver}", "out") if kind else None
            texts.append((f"{joint}: {line or '-'}: {driver}", kind, said, same))
    for driver, wrong in HINGES:
        text = rig("hinge", "", driver)
        texts.append((f"hinge: {driver}", "wrong" if wrong else "right", text, None))

    def judge(who, what, kind, rows, motion, same_motion):
        want = {"wrong": {"E-DOF"}, "right": set()}.get(
            kind, set() if kind in ("ratio", "distance", "length") else {"W-DOF-UNITS"})
        if codes(rows) != want:
            fails.append(f"{who}: `{what}`: {sorted(codes(rows))}, not {sorted(want)}")
        elif same_motion is not None and motion != same_motion:
            fails.append(f"{who}: `{what}`: the joint rests at {motion}; with the kind {kind}: {same_motion}")

    paths = []
    for i, (what, kind, said, same) in enumerate(texts):
        judge("the reference", what, kind, reference(said, root),
              *((reference_motion(said, root), reference_motion(same, root)) if same else (None, None)))
        for name, text in (("said", said), ("same", same or said)):
            paths.append(os.path.join(root, f"u{i}_{name}.aitna"))
            with open(paths[-1], "w", encoding="utf-8") as fh:
                fh.write(text)
    if rust:
        for i, ((what, kind, _said, same), rows) in enumerate(zip(texts, rust_checks(paths[::2]), strict=True)):
            judge("Rust", what, kind, rows,
                  *((rust_motion(paths[2 * i]), rust_motion(paths[2 * i + 1])) if same else (None, None)))
    print(f"the kind of a driver: {len(texts)} joints, {len(fails)} failed")
    return fails


def case(root: str, rust: bool) -> list:
    fails, n = [], 0
    path = os.path.join(root, "case.aitna")

    def answers(text):
        out = [(reference(text, root), reference_motion(text, root))]
        if rust:
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(text)
            out.append((rust_checks([path])[0], rust_motion(path)))
        return out

    for kind in ("ratio", "distance", "length", "angle", "count", "index", "scale"):
        for form in ("param x: {} in 0..1 = 1|-> s = x", "param x: ratio in 0..1 = 1|-> s: {} in 0..1 rest: 1"):
            line, dof = form.split("|")
            def text(word):
                return (f"s = shape {{\n  {line.format(word)}\n  part peg = cube(0.1)\n"
                        f"  joint go = {JOINTS['slide']} {dof.format(word)}\n}}\n")
            want = answers(text(kind))
            for word in (kind.capitalize(), kind.upper()):
                n += 1
                got = answers(text(word))
                if got != want or len({str(x) for x in got}) != 1:
                    fails.append(f"`{form.replace('|', '  ').format(word)}`: {got}; `{kind}`: {want}")
    print(f"the case of a kind: {n} programs, {len(fails)} failed")
    return fails


def unknown(root: str, rust: bool) -> list:
    from grammar_freeze.forkmap import fork_map     # no `/dev/shm`: it also runs in the sandbox of CI

    fails, cases = [], hidden()
    texts = sorted({t for a, b, _w in cases for t in (a, b)})
    got = {"the reference": dict(zip(texts, fork_map(lambda t: reference(t, root), texts), strict=True))}
    if rust:
        paths = [os.path.join(root, f"h{i}.aitna") for i in range(len(texts))]
        for path, text in zip(paths, texts):
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(text)
        got["Rust"] = dict(zip(texts, rust_checks(paths), strict=True))
    for who, rows in got.items():
        for seen, hid, what in cases:
            new = codes(rows[hid]) - codes(rows[seen])
            if new:
                fails.append(f"{who}: `{what}` has {sorted(new)}, and the visible value has not")
    print(f"a value with no declared sort: {len(cases)} programs, {len(fails)} failed")
    return fails


def main(argv=None) -> int:
    rust = "--rust" in (sys.argv[1:] if argv is None else argv)
    with tempfile.TemporaryDirectory() as root:
        with open(os.path.join(root, "kit.aitna"), "w", encoding="utf-8") as fh:
            fh.write(KIT)
        fails = units(root, rust) + case(root, rust) + unknown(root, rust)
    for f in fails[:40]:
        print("  FAIL", f)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
