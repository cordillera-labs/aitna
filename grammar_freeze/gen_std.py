"""Copy the standard library (`aitna/std/*.aitna`) into the Rust crate, and write the cases
of `import std` that both kernels must hold.

The crate must hold its own files, so it takes a verbatim copy of each module and a table
(`std_library.rs`). The cases (`tests/std_cases.json`) read a small library of their own,
because an entry of the real one changes with its look. `test_import_guard` runs `stale()`, so an edited module cannot be left
behind.

    python3 grammar_freeze/gen_std.py
"""
from __future__ import annotations

import json
import os
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, REPO)

from aitna import ir as IR, modules, picks  # noqa: E402
from aitna.checker import check_text  # noqa: E402
from aitna.modules import std_library  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402

SRC = os.path.join(REPO, "rust", "aitna-core", "src")
TESTS = os.path.join(REPO, "rust", "aitna-core", "tests")

_ROD = "rod = shape {{\n  part body = {}\n}}\n"
CASES = [
    'import std "threads" as t\nrod = shape {\n  part body = t.coil(0.1)\n  part nut = t.nut(width: 0.4)\n'
    '  finish body with: t.steel()\n}\n',
    'import std "threads"\n' + _ROD.format("cyl(0.1, threads.shank)"),       # the alias is the name
    'import std "wood" as w\n' + _ROD.format("cube(1)"),                     # no such module
    'import std "../threads" as w\n' + _ROD.format("cube(1)"),               # a name, not a path
    'import std "threads" as t\n' + _ROD.format("t.bolt(1)"),                # no such export
    'import std "threads" as t\n' + _ROD.format("coil(1)"),                  # a member of an import
    'import "threads" as t\n' + _ROD.format("cube(1)"),                      # a file beside the asset
    'import "std:threads" as t\n' + _ROD.format("cube(1)"),                  # the inner form
    _ROD.format("coil(1)"), _ROD.format("cyl(shank, 1)"), _ROD.format("cube(dark)"),
    _ROD.format("coyl(1)"),                                                  # a slip gives no library
]


def cases() -> list:
    """`{src, errors, wire}` of each case, from the reference."""
    real, modules.STD_DIR = modules.STD_DIR, os.path.join(TESTS, "std_library")
    out = []
    try:
        with modules.import_root("/ws"):
            for src in CASES:
                errors = [[d.code, d.msg] for d in check_text(src, "rod", base_dir="/ws").errors]
                wire = None
                if not errors:
                    nodes = picks.program(parse(src))
                    wire = IR.asset_to_json(IR.compile_ir(
                        nodes[-1], {}, program=nodes, source="rod.aitna", base_dir="/ws"))
                out.append({"src": src, "errors": errors, "wire": wire})
    finally:
        modules.STD_DIR = real
    return out


def files() -> dict:
    """`{path: text}` of each file that this script owns."""
    lib = std_library()
    rows = "".join(f'    ("{m}", include_str!("std/{m}.aitna")),\n' for m in lib)
    table = ("//! The sources of the standard library. `grammar_freeze/gen_std.py` writes this file.\n\n"
             "#[rustfmt::skip]\npub(crate) static MODULES: &[(&str, &str)] = &[\n" + rows + "];\n")
    rows = ",\n".join(json.dumps(c, ensure_ascii=False) for c in cases())
    return {os.path.join(SRC, "std_library.rs"): table,
            os.path.join(TESTS, "std_cases.json"): f"[\n{rows}\n]\n",
            **{os.path.join(SRC, "std", f"{m}.aitna"): src for m, src in lib.items()}}


def stale() -> list:
    """The files that do not hold the text of today, and the copies of no module."""
    want, out = files(), []
    for path, text in want.items():
        if not os.path.isfile(path) or open(path, encoding="utf-8").read() != text:
            out.append(path)
    std = os.path.join(SRC, "std")
    for f in os.listdir(std) if os.path.isdir(std) else ():
        if os.path.join(std, f) not in want:
            out.append(os.path.join(std, f))
    return out


if __name__ == "__main__":
    os.makedirs(os.path.join(SRC, "std"), exist_ok=True)
    want = files()
    for path in stale():
        if path in want:
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(want[path])
        else:
            os.remove(path)
        print(("wrote " if path in want else "removed ") + os.path.relpath(path, REPO))
