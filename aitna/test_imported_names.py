"""An imported name gets each check of a local name (AF-436).

    python3 -m aitna.test_imported_names            # the reference
    python3 -m aitna.test_imported_names --rust     # the binary `AITNA_RUST_BIN` too

`CASES` holds one use of a declared name for each kind of name and each kind of fault. A name
in braces is written two times: as a name of the same file, and as the member of an import,
`{block}(1)` and `k.block(1)`. The two programs must have the same diagnostics, on the same
lines, in both checkers. The declarations of the names have notes of their own, which are not
compared."""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile

from .checker import check_text

DEFS = """\
let steel: Material = material(base_colour: (0.6, 0.6, 0.6), metallic: 1)
let paint = material(base_colour: (1, 0, 0))
let size: Scalar = 2
let step = (1, 0, 0)
let where_to: Frame = point((0, 0, 1))
let noise: Texture = pattern(noise, pitch: 0.1)
let lump: Solid = cube(1)
let line: Path = polyline([(0, 0, 0), (0, 0, 1)])
fn painted(colour: Vec, roughness: Ratio): Material = material(base_colour: colour, roughness: roughness)
fn block(w: distance, h: distance = 1): Solid = cube((w, w, h))
fn disk(r: distance): Surface = disc(r)
fn many(n: count): Group = linear(count: n, offset: (2, 0, 0)) of { cube(0.5) }
fn turn(s: Solid, a: angle): Solid = s |> rotz(a)
fn half(x: Scalar): Scalar = x / 2
fn twice(n: count): count = 2 * n
fn loose(x: Scalar) = cube(x)
fn moved(s: Solid, by: Vec): Solid = s |> move(by)
unit = shape {
  param w: distance in 0.1..2 = 1
  param n: count in 1..5 = 2
  part body = cube(w)
  anchor top = point((0, 0, 1))
}
"""
USE = "s = shape {\n  part other = cube(1)\n  part b = cube(1)\n}\n"

CASES = [
    # a count is whole (AF-447)
    "part b = map(count: {half}(4)) of { cube(1) }",
    "part b = map(count: 1 + {half}(4)) of { cube(1) }",
    "part b = map(count: {size}) of { cube(1) }",
    "part b = map(count: {twice}(4)) of { cube(1) }",
    "part b = {many}({size} / 2)",
    "part b = {many}({size} / 4)",
    "part b = map(count: {size} / 4) of { cube(1) }",
    "part b = {many}({half}(4))",
    "part b = {twice}(2.5) |> {many}",
    "part b = {unit}(n: {half}(4))",
    "part b = {steel}(0.3)",
    "part b = {steel}",
    "part b = cube({steel})",
    "part b = {steel}()",
    "part b = cube(1) |> {steel}",
    "part b = {paint}(0.3)",
    "part b = {paint}",
    "part b = cube({paint})",
    "part b = {paint}()",
    "part b = cube(1) |> {paint}",
    "part b = {size}(0.3)",
    "part b = {size}",
    "part b = cube({size})",
    "part b = {size}()",
    "part b = cube(1) |> {size}",
    "part b = {step}(0.3)",
    "part b = {step}",
    "part b = cube({step})",
    "part b = {step}()",
    "part b = cube(1) |> {step}",
    "part b = {where_to}(0.3)",
    "part b = {where_to}",
    "part b = cube({where_to})",
    "part b = {where_to}()",
    "part b = cube(1) |> {where_to}",
    "part b = {noise}(0.3)",
    "part b = {noise}",
    "part b = cube({noise})",
    "part b = {noise}()",
    "part b = cube(1) |> {noise}",
    "part b = {lump}(0.3)",
    "part b = {lump}",
    "part b = cube({lump})",
    "part b = {lump}()",
    "part b = cube(1) |> {lump}",
    "part b = {line}(0.3)",
    "part b = {line}",
    "part b = cube({line})",
    "part b = {line}()",
    "part b = cube(1) |> {line}",
    "part b = cube(1)\n  finish b with: {steel}",
    "part b = cube(1)\n  finish b with: {painted}",
    "part b = cube(1)\n  finish b with: {painted}((1, 0, 0))",
    "part b = cube(1)\n  finish b with: {painted}((1, 0, 0), 0.3)",
    "part b = cube(1)\n  finish b with: {painted}(1, 0.3)",
    "part b = cube(1)\n  finish b with: {painted}((1, 0, 0), 0.3, 4)",
    "part b = cube(1)\n  finish b with: {painted}((1, 0, 0), rough: 1)",
    "part b = cube(1)\n  finish b with: {painted}((1, 0, 0), 0.2, colour: (1, 0, 0))",
    "part b = cube(1)\n  finish b with: {steel}(0.3)",
    "part b = cube(1)\n  finish b with: {lump}",
    "part b = cube(1)\n  finish b with: {block}(1)",
    "part b = cube(1)\n  finish b with: {size}",
    "part b = cube(1)\n  finish b with: {noise}",
    "part b = {block}",
    "part b = {block}()",
    "part b = {block}(1)",
    "part b = {block}(1, 2)",
    "part b = {block}(1, 2, 3)",
    "part b = {block}(h: 1)",
    "part b = {block}(w: 1, h: 2)",
    "part b = {block}((1, 0, 0))",
    "part b = {block}({size})",
    "part b = {block}(cube(1))",
    "part b = {block}(count_)",
    "part b = {disk}(1)",
    "part b = {disk}(1) |> extrude(1)",
    "part b = {many}(3)",
    "part b = {many}(2.5)",
    "part b = {many}(cube(1))",
    "part b = {turn}(cube(1), 0.5)",
    "part b = {turn}(1, 0.5)",
    "part b = {turn}({lump}, 0.5)",
    "part b = {turn}({disk}(1), 0.5)",
    "part b = {half}(2)",
    "part b = {loose}(1)",
    "part b = {loose}",
    "part b = {moved}(cube(1), (1, 0, 0))",
    "part b = {moved}(cube(1), 1)",
    "part b = {moved}(cube(1), {step})",
    "part b = {unit}",
    "part b = {unit}()",
    "part b = {unit}(w: 2)",
    "part b = {unit}(w: 2, k: 3)",
    "part b = {unit}(2)",
    "part b = {unit}(w: cube(1))",
    "part b = {unit}(n: 2.5)",
    "part b = {nothing}",
    "part b = {nothing}(1)",
    "part b = {unit}(1, 2, 3)",
    "part b = {unit}(1)",
    "part b = {unit}(1, w: 2)",
    "part b = {unit} |> move((1, 0, 0))",
    "part b = {many}(n: 2)",
    "part b = {turn}(cube(1), 45)",
    "part b = {disk}(-1)",
    "part b = {unit}() |> rotz(1)",
    "part b = cube({half}(2))",
    "part b = cube({disk}(2))",
    "part b = sphere({block}(1))",
    "part b = cube(1) ∪ {block}(1)",
    "part b = cube(1) ∪ {disk}(1)",
    "part b = cube(1) ∪ {lump}",
    "part b = cube(1) ∪ {half}(2)",
    "part b = cube(1) |> move({half}(2))",
    "part b = cube(1) |> move({step})",
    "part b = cube(1) |> move({where_to})",
    "part b = cube(1) |> move({lump})",
    "part b = cube(1) |> {turn}(0.5)",
    "part b = cube(1) |> {turn}",
    "part b = cube(1) |> {turn}(1, 2)",
    "part b = cube(1) |> {turn}(cube(1))",
    "part b = disc(1) |> {turn}(0.5)",
    "part b = 1 |> {block}",
    "part b = sweep(disc(0.1)) along {line}",
    "part b = sweep(disc(0.1)) along {lump}",
    "part b = revolve({lump}, 1)",
    "part b = extrude({disk}(1), 1)",
    "part b = extrude({block}(1), 1)",
    "part b = linear(count: 2, offset: (1, 0, 0)) of { {lump} }",
    "part b = linear(count: {size}, offset: (1, 0, 0)) of { cube(1) }",
    "part b = linear(count: {half}(4), offset: (1, 0, 0)) of { cube(1) }",
    "let q: Surface = {block}(1)\n  part b = cube(1)",
    "let q: Solid = {block}(1)\n  part b = q",
    "let q: Solid = {disk}(1)\n  part b = q",
    "let q: Solid = {steel}\n  part b = q",
    "let q: Scalar = {lump}\n  part b = cube(q)",
    "part b = cube(1)\n  finish b with: material(base_colour: {steel})",
    "part b = cube(1)\n  finish b with: material(roughness: {half}(1))",
    "part b = cube(1)\n  finish b with: material(roughness: {noise})",
    "part b = {unit}()\n  part c = cube(1)\n  attach c to: b.top",
    "part b = {unit}()\n  part c = cube(1)\n  attach c to: b.nothing",
    "part b = {lump} * 2",
    "part b = cube({size} * 2)",
    "part b = cube({step} * 2)",
    "part b = weld({block}(1), {disk}(1))",
    "part b = thicken({lump}, 0.1)",
    "part b = cube({unit}())",
    "part b = {unit}() ∪ cube(1)",
    "part b = extrude({unit}(), 1)",
    "part b = 1 |> {unit}",
    "part b = cube(1) |> {unit}",
    "part b = 0.5 |> {disk}",
    "part b = 0.5 |> {painted}(1)",
    "part b = cube(1) |> {nothing}",
    "part b = cube(1) |> {nothing}(2)",
    "part b = {size}(-1)",
    "part b = {half}({steel})",
    "part b = {turn}(a: 1, s: {lump})",
    "part b = cube(1) |> {moved}({step})",
    "part b = thicken({disk}(1), 0.1)",
]


def programs(line: str) -> dict:
    """`{"local": (text, the first line of the use), "imported": (…)}`."""
    def use(prefix):
        said = re.sub(r"\{(\w+)\}", lambda m: prefix + m[1], line)
        return "s = shape {\n  part other = cube(1)\n  " + said + "\n}\n"
    return {"local": (DEFS + use(""), DEFS.count("\n")),
            "imported": ('import "kit" as k\n' + use("k."), 1)}


def rows(found, first) -> list:
    return sorted((code, line - first) for code, line in found if line > first)


def main(argv=None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    fails = []
    clean = [d for d in check_text(DEFS + USE).diagnostics if d.code.startswith(("E-", "W-"))]
    if clean:
        fails.append(f"DEFS has faults of its own: {[(d.code, d.line, d.msg[:80]) for d in clean]}")
    with tempfile.TemporaryDirectory() as root:
        with open(os.path.join(root, "kit.aitna"), "w", encoding="utf-8") as fh:
            fh.write(DEFS)
        got, paths = {}, []
        for i, line in enumerate(CASES):
            for how, (text, first) in programs(line).items():
                res = check_text(text, base_dir=root)
                if not res.parsed:
                    fails.append(f"`{line}` does not parse")
                got[line, how, "python"] = rows([(d.code, d.line) for d in res.diagnostics], first)
                paths.append((os.path.join(root, f"{i}_{how}.aitna"), line, how, first))
                with open(paths[-1][0], "w", encoding="utf-8") as fh:
                    fh.write(text)
        if "--rust" in argv:
            cmd = [os.environ["AITNA_RUST_BIN"], "check", "--json", *(p[0] for p in paths)]
            out = subprocess.run(cmd, capture_output=True, text=True).stdout
            for said, (_path, line, how, first) in zip(out.splitlines(), paths, strict=True):
                got[line, how, "rust"] = rows(
                    [(d["code"], d["span"]["line"]) for d in json.loads(said)["diags"]], first)
    for line in CASES:
        want = got[line, "local", "python"]
        for (at, how, who), found in got.items():
            if at == line and found != want:
                fails.append(f"`{line!r}`: {who}, {how}: {found}; the reference, local: {want}")
    print(f"imported names: {len(CASES)} cases, {len(fails)} failed")
    for f in fails[:60]:
        print("  FAIL", f)
    return 1 if fails else 0


if __name__ == "__main__":
    raise SystemExit(main())
