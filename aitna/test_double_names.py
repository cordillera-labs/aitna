"""Two declarations with one name never stop a checker with an internal error.

    python3 -m aitna.test_double_names            # the reference
    python3 -m aitna.test_double_names --rust     # the binary `AITNA_RUST_BIN` too
    python3 -m aitna.test_double_names --full     # each declaration of each program of `aitna/`

A person who copies a declaration has two with one name for a moment, and the IDE checks the
program then. The text must have an answer: E-BIND or no error, but no exception and no panic.
Two sets of programs:

  * `EACH` holds each kind of declaration. Each one in turn gets the name of each other one.
  * The programs of the corpus, each with one declaration two times (a seeded sample)."""
from __future__ import annotations

import os
import random
import re
import subprocess
import sys
import tempfile

from . import ast as A
from .checker import check_text
from .parser_postfreeze import parse

EACH = """\
import "kit" as kit
let steel: Material = material(base_colour: (0.6, 0.6, 0.6))
let size: Scalar = 2
fn plain(): Solid = cube(1)
fn block(w: distance, h: distance = 1): Solid = cube((w, w, h))
fn three(a: Scalar = 1, b: Scalar = a, c: Scalar = b): Solid = box((0, 0, 0), (a, b, c))
wheel = shape {
  param r: distance in 0.1..2 = 1
  part disk = cyl(r, 0.1)
  anchor hub = point((0, 0, 0))
}
main = shape {
  param tall: distance in 0.5..3 = 1
  param look: Material in <steel, material(base_colour: (1, 0, 0))> = steel
  let half = tall / 2
  fn inner(x: Scalar, y: Scalar = 2): Solid = cube(x * y)
  part base = block(tall)
  part top = inner(half) |> move((0, 0, 2))
  part cog = wheel(r: 0.4) |> move((3, 0, 0))
  part made = kit.made(size)
  part cubes = three |> move((0, 3, 0))
  surface lid = planar(normal: (0, 0, 1)) on base
  anchor seat = lid @ center
  joint turn = hinge cog to: axis(segment((3, 0, 0), (3, 0, 1))) -> angle_of: angle in 0..1
  animate angle_of loop
  finish base with: look
  part bare = plain
}
"""
KIT = "fn made(a: Scalar, b: Scalar = 1): Solid = cube(a * b)\nlet part_of = cube(1)\n"
SAMPLE = 2


def declared(stmts) -> list:
    """`(first line, last line, name)` of each declaration, those of a `shape` too."""
    out = []
    for s in stmts:
        name = getattr(s, "alias", None) if isinstance(s, A.ImportStmt) else getattr(s, "name", None)
        if name and getattr(s, "end_line", None) and not isinstance(s, A.AnimateStmt):
            out.append((s.line, s.end_line, name))
        if isinstance(s, A.ShapeDef):
            out += declared(s.body)
    return out


def pairs() -> list:
    """`EACH` with the name of one declaration on another one."""
    lines, found, out = EACH.split("\n"), declared(parse(EACH)), []
    for at, _end, name in found:
        for _at, _end, other in found:
            if other != name:
                new = list(lines)
                new[at - 1] = re.sub(rf"\b{name}\b", other, new[at - 1], count=1)
                out.append((f"`{name}` has the name `{other}`", "\n".join(new)))
    return out


def doubled(path: str, most) -> list:
    """The program `path` with one declaration two times."""
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    lines = text.split("\n")
    found = declared(parse(text))
    if most is not None and len(found) > most:
        found = random.Random(path).sample(found, most)
    return [(f"{path}: `{name}` two times", "\n".join(lines[:b] + lines[a - 1:b] + lines[b:]))
            for a, b, name in found]


def faults(job) -> tuple:
    """`(how many programs, the internal errors)` for programs beside one folder."""
    programs, folder, rust = job
    out = []
    for what, text in programs:
        try:
            check_text(text, base_dir=folder)
        except Exception as ex:                                    # noqa: BLE001
            out.append(f"{what}: the reference stops with {type(ex).__name__}: {ex}")
    if rust and programs:
        # beside the program, because an import has a path from there
        with tempfile.TemporaryDirectory(prefix=".double_", dir=folder) as root:
            paths = []
            for i, (_what, text) in enumerate(programs):
                paths.append(os.path.join(root, f"{i}.aitna"))
                with open(paths[-1], "w", encoding="utf-8") as fh:
                    fh.write(re.sub(r'^(import ")', r"\1../", text, flags=re.M))
            todo = [list(range(len(paths)))]
            while todo:                                             # halves, to find the one that stops
                some = todo.pop()
                run = subprocess.run([rust, "check", "--json", *(paths[i] for i in some)],
                                     capture_output=True, text=True)
                if len(run.stdout.splitlines()) == len(some) and "panicked" not in run.stderr:
                    continue
                if len(some) == 1:
                    out.append(f"{programs[some[0]][0]}: Rust stops with {run.stderr.strip()[:200]}")
                else:
                    todo += [some[:len(some) // 2], some[len(some) // 2:]]
    return len(programs), out


def main(argv=None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    rust = os.path.abspath(os.environ["AITNA_RUST_BIN"]) if "--rust" in argv else None
    here = os.path.dirname(os.path.abspath(__file__))
    root = os.path.dirname(here)
    # a run with `--rust` beside this one has its programs in a hidden folder of the corpus, for a moment
    corpus = [os.path.join(d, f) for d, _dirs, fs in os.walk(here) for f in fs
              if f.endswith(".aitna") and not os.path.basename(d).startswith(".")]
    from grammar_freeze.corpus import tested
    corpus = [os.path.join(root, r) for r in tested([os.path.relpath(p, root) for p in corpus])]
    with tempfile.TemporaryDirectory() as folder:
        with open(os.path.join(folder, "kit.aitna"), "w", encoding="utf-8") as fh:
            fh.write(KIT)
        own = [d for d in check_text(EACH, base_dir=folder).diagnostics if d.code.startswith("E-")]
        said = [f"EACH has faults of its own: {[(d.code, d.line, d.msg[:90]) for d in own]}"] if own else []
        two = pairs()
        jobs = [(two[i::4], folder, rust) for i in range(4)]
        jobs += [(doubled(p, None if "--full" in argv else SAMPLE), os.path.dirname(p), rust)
                 for p in sorted(corpus)]
        from grammar_freeze.forkmap import fork_map
        got = fork_map(faults, jobs)
    said += [f.replace(root + os.sep, "") for _n, fs in got for f in fs]
    print(f"double names: {sum(n for n, _ in got)} programs, {len(said)} failed")
    for f in said[:40]:
        print("  FAIL", f)
    return 1 if said else 0


if __name__ == "__main__":
    raise SystemExit(main())
