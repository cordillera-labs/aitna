"""Copy the standard library (`aitna/std/*.aitna`) into the Rust crate, and write the cases
of `import std` that both kernels must hold.

The crate must hold its own files, so it takes a verbatim copy of each module and a table
(`std_library.rs`). The cases (`tests/std_cases.json`) read a small library of their own,
because an entry of the real one changes with its look. `test_import_guard` runs `stale()`, so an edited module cannot be left
behind.

    python3 grammar_freeze/gen_std.py
    python3 grammar_freeze/gen_std.py --update-samples      # a reviewed change of a look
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


SAMPLES = os.path.join(REPO, "aitna", "golden", "std_samples.json")
_POINTS = [[0.0, 0.0, 0.0], [0.0131, -0.0272, 0.0443], [-0.0719, 0.0318, 0.0061],
           [0.1003, 0.1501, -0.2017], [-0.24999, 0.07, 0.33], [0.5017, -0.4, 0.125]]


def samples() -> dict:
    """The LOOK of the library: each channel of each material that a module exports, at
    fixed points in metres. A diff is a new look of each asset that uses the entry
    (S6), so `aitna.test_import_guard` compares it, and only `--update-samples` writes it."""
    from grammar_freeze.texture_equiv import build_tree, sample_tree3
    out = {}
    for m, src in std_library().items():
        for st in parse(src):
            whole = type(st).__name__ == "LetStmt" and st.ann == "Material" \
                or type(st).__name__ == "FnStmt" and st.ret == "Material" and len(st.defaults) == len(st.params)
            if not whole:       # a `fn` that needs an argument has no look of its own
                continue
            prog = picks.program(parse(f'import std "{m}"\nx = shape {{\n  part p = cube(1)\n'
                                       f'  finish p with: {m}.{st.name}\n}}\n'), "/ws")
            wire = IR.asset_to_json(IR.compile_ir(prog[-1], {}, program=prog, base_dir="/ws",
                                                  source="x.aitna", source_root=None))
            mat = wire["finishes"][-1]["material"]      # the look comes after the filling
            out[f"{m}.{st.name}"] = {
                k: [[round(c, 9) for c in sample_tree3(build_tree(v), p, [0.0] * 3, [1.0] * 3)]
                    for p in _POINTS]
                for k, v in mat.items() if k in ("base_colour", "roughness", "metallic", "normal")
                and v is not None}
    return {"points": _POINTS, "materials": out}


def look_moved() -> list:
    """The entries whose samples differ from the golden by more than 1e-6."""
    with open(SAMPLES, encoding="utf-8") as fh:
        old, new = json.load(fh)["materials"], samples()["materials"]

    def flat(e):
        return [(k, c) for k in sorted(e) for row in e[k] for c in row]
    return [n for n in sorted({*old, *new}) if n not in old or n not in new
            or len(flat(old[n])) != len(flat(new[n]))
            or any(a[0] != b[0] or abs(a[1] - b[1]) > 1e-6 for a, b in zip(flat(old[n]), flat(new[n])))]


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
    if "--update-samples" in sys.argv:
        with open(SAMPLES, "w", encoding="utf-8") as fh:
            json.dump(samples(), fh, indent=1)
            fh.write("\n")
    os.makedirs(os.path.join(SRC, "std"), exist_ok=True)
    want = files()
    for path in stale():
        if path in want:
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(want[path])
        else:
            os.remove(path)
        print(("wrote " if path in want else "removed ") + os.path.relpath(path, REPO))
