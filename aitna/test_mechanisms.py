"""The mechanism library (`aitna/assets/lib`), checked at many sizes — stdlib only.

    python3 -m aitna.test_mechanisms

Each mechanism declares its sizes as `param`s with a domain, and derives the
rest. The claim of the library is that EVERY combination inside those domains is
a valid mechanism. This suite asks the checker and the evaluator at the default,
at both corners of the size box and at a few seeded settings, and it checks the
port names. `aitna/bpy/test_mechanisms.py` takes the same settings to Blender,
where the geometry is measured.

`MECHANISMS` is the one table both suites read. A new mechanism is one row.
"""
from __future__ import annotations

import os
import random
import sys

from . import ast as A
from .bpy import evaluator as E
from .checker import check_text
from .parser_postfreeze import parse

LIB = os.path.join(os.path.dirname(os.path.abspath(__file__)), "assets", "lib")

# (file, shape, {motion param: the range the test drives}, ports)
# The motion ranges are WIDER than the declared domain where the shape holds
# the motion inside its clear range, because no kernel holds a caller to a
# domain (AUTHORING_ISSUES AF-31): the shape itself must be safe out there.
MECHANISMS = (
    ("clevis_hinge", "clevis", {"bend": (-3.0, 3.0)}, ("foot", "pad")),
)

SEEDS = (1, 2)


def size_params(file, shape):
    """{param: {kind, domain, default}} for the shape, off its own source."""
    nodes = parse(open(os.path.join(LIB, file + ".aitna")).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
    return E.shape_params(sd, nodes, LIB)


def settings(file, shape, motion):
    """[(label, {size: value})]: the default, both corners, the seeded ones."""
    sizes = {k: d for k, d in size_params(file, shape).items() if k not in motion}
    out = [("default", {}),
           ("smallest", {k: float(d["domain"][0]) for k, d in sizes.items()}),
           ("largest", {k: float(d["domain"][1]) for k, d in sizes.items()})]
    for seed in SEEDS:
        rng = random.Random(f"{shape}:{seed}")
        out.append((f"seed {seed}", {
            k: round(rng.uniform(*map(float, d["domain"])), 5)
            for k, d in sizes.items()}))
    return out


def fixture(file, shape, motion, sizes):
    """The mechanism on a bench by its `foot`, with its motion left free."""
    params = size_params(file, shape)
    drive = "\n".join(
        f"  param {k}: {params[k]['kind']} in {lo}..{hi} = {params[k]['default']}"
        for k, (lo, hi) in motion.items())
    args = ", ".join([f"{k}: {v}" for k, v in sizes.items()]
                     + [f"{k}: {k}" for k in motion])
    return f'''import "{os.path.join(LIB, file)}" as lib
fixture = shape {{
{drive}
  part bench = box((-4, -4, -0.05), (4, 4, 0))
  part unit = lib.{shape}({args})
  attach unit to:((planar(normal: (0, 0, 1)) on bench) @ center) by:unit.foot
}}
'''


def port_fixture(file, shape, port):
    return f'''import "{os.path.join(LIB, file)}" as lib
fixture = shape {{
  part unit = lib.{shape}()
  part marker = cube(0.01)
  attach marker to:unit.{port}
}}
'''


def _problems(src):
    """Every diagnostic, plus any part the evaluator drops."""
    found = [f"{d.code} {d.msg[:120]}"
             for d in check_text(src, base_dir=LIB).diagnostics]
    if found:
        return found
    nodes = parse(src)
    try:
        E.eval_assembly(nodes[-1], {}, program=nodes, base_dir=LIB, strict=True)
    except Exception as exc:
        found.append(f"raised {type(exc).__name__}: {exc}")
    return found


def main():
    passed, failed = 0, []
    for file, shape, motion, ports in MECHANISMS:
        cases = [(label, fixture(file, shape, motion, sizes))
                 for label, sizes in settings(file, shape, motion)]
        cases += [(f"port {p}", port_fixture(file, shape, p)) for p in ports]
        for label, src in cases:
            found = _problems(src)
            if found:
                failed.append(f"{shape} [{label}]: {found}")
            else:
                passed += 1
    for f in failed:
        print("  FAIL", f)
    print(f"mechanism library tests: {passed} passed, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
