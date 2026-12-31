"""A call that the checker accepts has no argument of a wrong sort for the build (AF-441).

    AITNA_RUST_BIN=… python3 -m aitna.test_slot_sorts

Each line of `CALLS` is one legal call of a built-in head. The marks `⟨ ⟩` show its arguments. Each
argument in turn becomes a value of each sort of `VALUES`. Then:

  * the two checkers give the same diagnostics, at the same places;
  * when they give no error, `export glb` does not refuse the program for the sort of a value.

`vocab.SLOT_SORTS` has the sort of each argument. A new head needs a row there and a line here."""
from __future__ import annotations

import json
import multiprocessing
import os
import re
import subprocess
import sys
import tempfile

from .checker import check_text

DEFS = """\
let two = 2
let step = (1, 0, 0)
let lump: Solid = cube(1)
let sheet: Surface = disc(1)
let line: Path = polyline([(0, 0, 0), (0, 0, 1)])
let spot: Frame = point((0, 0, 1))
let steel: Material = material(base_colour: (0.6, 0.6, 0.6))
let grain: Texture = pattern(noise, pitch: 0.1)
"""
VALUES = ("two", "step", "lump", "sheet", "line", "spot", "steel", "grain")
# the texts of an export that refuses a value for its sort
WRONG_SORT = re.compile(r"expected (geometry|a number|a vector)|, got |and this is |needs a plane|builds no mesh")
# facts of the geometry and of the type `Any`, that a sort does not tell
KNOWN = {
    ("group([⟨cube(1)⟩, ⟨cube(0.5)⟩])", "a `group` of points is an operand of `hull`"),
    ("cube(1) |> move((sweep(circle(0.1)) along line) @ ⟨0.5⟩)", "a vector of three numbers has the sort of a pair"),
    ("map([⟨1⟩, 2]) of { r -> cube(r) }", "the elements of a list have no slot"),
    ("cube(1) |> move(⟨planar(normal: (0, 0, 1)) on lump⟩ @ ⟨(0.5, 0.5)⟩)", "a Solid can have a wall chart"),
    ("section(⟨cube(1)⟩, ⟨plane(normal: ⟨(0, 0, 1)⟩, at: ⟨(0, 0, 0)⟩)⟩) |> extrude(0.1)",
     "`plane(…)` is a Surface, and a point is a Frame with no normal"),
    ("cube(1) |> move(⟨line⟩ @ ⟨0.5⟩)", "a Solid can have a wall chart"),
}
CALLS = """\
⟨cube(1)⟩
cube(⟨1⟩)
sphere(⟨1⟩)
box(⟨(0, 0, 0)⟩, ⟨(1, 1, 1)⟩)
cyl(⟨0.5⟩, ⟨1⟩)
cone(⟨0.5⟩, ⟨0.2⟩, ⟨1⟩)
prism(⟨6⟩, ⟨0.5⟩, ⟨1⟩)
cube(1) |> move(⟨(1, 0, 0)⟩)
cube(1) |> rotx(⟨1⟩)
cube(1) |> scale(⟨2⟩)
⟨cube(1)⟩ |> move((1, 0, 0))
⟨cube(1)⟩ |> rotz(1)
⟨cube(1)⟩ |> scale(2)
⟨cube(1)⟩ ∪ ⟨cube(0.5)⟩
⟨cube(1)⟩ ∖ ⟨cube(0.5)⟩
⟨cube(1)⟩ ∩ ⟨cube(0.5)⟩
weld(⟨cube(1)⟩, ⟨cube(0.5)⟩)
weld(cube(1), cube(0.5), fillet: ⟨0.1⟩)
group([⟨cube(1)⟩, ⟨cube(0.5)⟩])
smoothmin(⟨cube(1)⟩, ⟨sphere(0.6)⟩, k: ⟨0.1⟩)
hull(⟨cube(1)⟩, ⟨sphere(0.3)⟩)
offset(⟨cube(1)⟩, ⟨0.1⟩)
shell(⟨cube(1)⟩, ⟨0.1⟩)
extrude(⟨disc(1)⟩, ⟨1⟩)
revolve(⟨quad(0.2, 0.2) |> rotx(1.5708) |> move((1, 0, 0))⟩, ⟨1⟩)
sweep(⟨disc(0.1)⟩) along ⟨polyline([(0, 0, 0), (0, 0, 1)])⟩
loft(⟨disc(1)⟩, ⟨disc(0.5) |> move((0, 0, 1))⟩)
loft([⟨disc(1)⟩, ⟨disc(0.5) |> move((0, 0, 1))⟩, ⟨disc(0.7) |> move((0, 0, 2))⟩])
fill(⟨polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 0, 0)])⟩) |> extrude(0.1)
thicken(⟨disc(1)⟩, ⟨0.1⟩)
disc(⟨1⟩) |> extrude(1)
quad(⟨1⟩, ⟨1⟩) |> extrude(1)
ngon(⟨5⟩, ⟨1⟩) |> extrude(1)
annulus(⟨0.5⟩, ⟨1⟩) |> extrude(1)
sector(⟨1⟩, ⟨0⟩, ⟨1⟩) |> extrude(1)
polygon([⟨(0, 0)⟩, ⟨(1, 0)⟩, ⟨(0, 1)⟩]) |> extrude(1)
sweep(disc(0.1)) along polyline([⟨(0, 0, 0)⟩, ⟨(0, 0, 1)⟩])
sweep(disc(0.1)) along catmull([⟨(0, 0, 0)⟩, ⟨(0, 0, 1)⟩, ⟨(1, 0, 1)⟩])
sweep(disc(0.1)) along arc(⟨(0, 0, 0)⟩, ⟨1⟩, ⟨0⟩, ⟨2⟩)
sweep(disc(0.1)) along segment(⟨(0, 0, 0)⟩, ⟨(0, 0, 1)⟩)
sweep(disc(0.1)) along circle(⟨1⟩)
sweep(disc(0.1)) along rect(⟨1⟩, ⟨1⟩)
⟨cube(1)⟩ |> bevel(⟨0.1⟩)
⟨cube(1)⟩ |> round(⟨0.1⟩)
linear(count: ⟨2⟩, offset: ⟨(2, 0, 0)⟩) of { ⟨cube(1)⟩ }
ring(count: ⟨3⟩, radius: ⟨3⟩) of { ⟨cube(1)⟩ }
radial(count: ⟨3⟩, radius: ⟨3⟩) of { cube(1) }
grid(rows: ⟨2⟩, cols: ⟨2⟩, gap: ⟨2⟩) of { ⟨cube(1)⟩ }
map(count: ⟨2⟩) of { i: index -> cube(1) |> move((2 * i, 0, 0)) }
map([⟨1⟩, 2]) of { r -> cube(r) }
mirror(axis: x) of { ⟨cube(1)⟩ }
mirror(normal: ⟨(1, 0, 0)⟩, at: ⟨(1, 0, 0)⟩) of { cube(1) }
cube(1) |> move(⟨planar(normal: (0, 0, 1)) on lump⟩ @ ⟨(0.5, 0.5)⟩)
cube(1) |> move((planar(normal: ⟨(0, 0, 1)⟩) on ⟨lump⟩) @ center)
cube(1) |> move((cap(at: end) on ⟨cyl(1, 1)⟩) @ center)
cube(1) |> move((cylindrical(axis: ⟨(0, 0, 1)⟩) on ⟨cyl(1, 1)⟩) @ (0.1, 0.2))
cube(1) |> move(⟨line⟩ @ ⟨0.5⟩)
cube(1) |> move(point(⟨(0, 0, 1)⟩))
cube(1) |> move(pivot(⟨(0, 0, 0)⟩, about: ⟨(0, 0, 1)⟩))
cube(1) |> move(frame(⟨(0, 0, 0)⟩, normal: ⟨(0, 0, 1)⟩, up: ⟨(1, 0, 0)⟩))
grid(rows: 2, cols: 2) on ⟨disc(2)⟩ of { cube(0.1) }
linear(count: 2) along ⟨line⟩ of { cube(0.1) }
scatter(count: ⟨3⟩, seed: ⟨1⟩) on ⟨disc(2)⟩ of { cube(0.1) }
cube(⟨floor(1.5)⟩)
cube(sqrt(⟨2⟩))
cube(max(⟨1⟩, ⟨2⟩))
cube(⟨1⟩ * ⟨2⟩)
cube(⟨1⟩ + ⟨2⟩)
cube(⟨1⟩ - ⟨2⟩)
cube(⟨1⟩ / ⟨2⟩)
cube(-⟨-1⟩)
cube(1) |> rotate(⟨1⟩, ⟨(0, 0, 1)⟩)
sweep(disc(0.1)) along elbow(from: ⟨(0, 0, 0)⟩, via: ⟨(1, 0, 0)⟩, to: ⟨(1, 1, 0)⟩, fillet: ⟨0.2⟩)
⟨cube(1)⟩ |> fracture(count: ⟨4⟩, seed: ⟨1⟩)
cube(1) |> move((sweep(circle(0.1)) along line) @ ⟨0.5⟩)
hull(⟨cube(1)⟩, group([(0, 0, 3), ⟨(1, 0, 3)⟩]))
section(⟨cube(1)⟩, ⟨plane(normal: ⟨(0, 0, 1)⟩, at: ⟨(0, 0, 0)⟩)⟩) |> extrude(0.1)
⟨cube(1)⟩ ∩ halfspace(normal: ⟨(0, 0, 1)⟩, at: ⟨(0, 0, 0)⟩)
place(ring(count: ⟨3⟩, radius: ⟨2⟩)) of { ⟨cube(1)⟩ }
chain(count: ⟨3⟩, gap: ⟨0.1⟩) of { ⟨cube(1)⟩ }
cube(1) |> align(⟨frame(normal: (0, 1, 0))⟩)
"""


def bare(text: str) -> str:
    return text.replace("⟨", "").replace("⟩", "")


def programs() -> list:
    """`(the line, the value or None, the program)`."""
    out = []
    for line in CALLS.strip().split("\n"):
        out.append((line, None, bare(line)))
        opened, slots = [], []
        for i, c in enumerate(line):
            if c == "⟨":
                opened.append(i)
            elif c == "⟩":
                slots.append((opened.pop(), i))
        out += [(line, v, bare(line[:a]) + v + bare(line[b + 1:])) for a, b in sorted(slots) for v in VALUES]
    return [(line, v, call, f"{DEFS}s = shape {{\n  part b = {call}\n}}\n") for line, v, call in out]


def reference(text: str) -> list:
    return sorted((d.code, d.line, d.col) for d in check_text(text).diagnostics)


def export(path: str) -> str:
    """The first line of a refusal, or an empty text."""
    run = subprocess.run([os.environ["AITNA_RUST_BIN"], "export", "glb", path, "-o", path + ".glb"],
                         capture_output=True, text=True)
    return "" if run.returncode == 0 else (run.stdout + run.stderr).strip().split("\n")[0].replace(path, "")


def main() -> int:
    known = {line for line, _why in KNOWN}
    found, fails = programs(), []
    with tempfile.TemporaryDirectory() as root, multiprocessing.Pool() as pool:
        paths = [os.path.join(root, f"{i}.aitna") for i in range(len(found))]
        for path, (*_rest, text) in zip(paths, found):
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(text)
        said = pool.map(reference, [text for *_rest, text in found], chunksize=16)
        out = subprocess.run([os.environ["AITNA_RUST_BIN"], "check", "--json", *paths],
                             capture_output=True, text=True).stdout.splitlines()
        rust = [sorted((d["code"], d["span"]["line"], d["span"]["col"]) for d in json.loads(x)["diags"]) for x in out]
        clean = [i for i, rows in enumerate(said) if not any(code.startswith("E-") for code, *_ in rows)]
        built = dict(zip(clean, pool.map(export, [paths[i] for i in clean], chunksize=8)))
    for i, (line, value, call, _text) in enumerate(found):
        if said[i] != rust[i]:
            fails.append(f"`{call}`: the reference has {said[i]}, Rust has {rust[i]}")
        if value is None and built.get(i, "refused"):
            fails.append(f"`{call}` is not legal: {built.get(i) or said[i]}")
        if value is not None and WRONG_SORT.search(built.get(i, "")) and line not in known:
            fails.append(f"`{call}` passes the checker, and the export says: {built[i]}")
    print(f"the sorts of the arguments: {len(found)} programs, {len(clean)} accepted, {len(fails)} failed")
    for f in fails[:40]:
        print("  FAIL", f)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
