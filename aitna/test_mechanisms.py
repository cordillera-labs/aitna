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
from . import rigmath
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
    ("ball_socket", "ball_stud", {"turn": (0, 6.28), "lean": (-1.5, 1.5)},
     ("foot", "pad", "tip")),
    ("double_clevis", "yoke", {"swing": (-2.5, 2.5), "lift": (-1.5, 1.8)},
     ("foot", "pad")),
    ("piston_ram", "strut", {"reach": (-0.5, 1.5)}, ("foot", "pad", "pad_end", "eye_ax")),
    ("rail_slide", "guide", {"travel": (-0.5, 1.5)}, ("foot", "pad", "pad_end", "saddle")),
    ("u_joint", "cardan", {"rock": (-1.5, 1.5), "sway": (-1.5, 1.5)},
     ("foot", "pad")),
    ("two_joint_arm", "arm", {"shoulder": (-3.0, 3.0), "elbow": (-3.0, 3.0)},
     ("foot", "pad")),
    ("walker_leg", "leg", {"swing": (-3.0, 3.0), "wheel_turn": (0, 6.28)},
     ("foot", "pad")),
    ("rail_carriage", "on_rail", {"travel": (-0.5, 1.5)}, ("foot", "pad", "pad_end")),
    ("rail_carriage", "on_curve", {"travel": (-0.5, 1.5)},
     ("foot", "pad", "centre_ax")),
    ("cleat_belt", "belt", {"drive": (0, 1)}, ("foot", "pad")),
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
            k: (rng.randint(*map(int, d["domain"])) if d["kind"] == "count"
                else round(rng.uniform(*map(float, d["domain"])), 5))
            for k, d in sizes.items()}))
    for _label, sizes_of in out:
        for k, d in sizes.items():
            if d["kind"] == "count" and k in sizes_of:
                sizes_of[k] = int(sizes_of[k])
    return out


def fixture(file, shape, motion, sizes):
    """The mechanism on a bench by its `foot`, with its motion left free.

    The motion rests at 0: `B-SEAT` compares a part's POSED bounds with its
    unposed pivot, so it is wrong for a chained joint at any other rest pose
    (AUTHORING_ISSUES AF-34). A `ratio` runs past its domain by an expression,
    because a `ratio` parameter outside 0..1 is `W-RANGE`."""
    params = size_params(file, shape)
    drive, args = [], [f"{k}: {v}" for k, v in sizes.items()]
    for k, (lo, hi) in motion.items():
        if params[k]["kind"] == "ratio":
            drive.append(f"  param {k}: ratio in 0..1 = {-lo / (hi - lo)}")
            args.append(f"{k}: {k} * {hi - lo} + {lo}")
        else:
            drive.append(f"  param {k}: {params[k]['kind']} in {lo}..{hi} = 0")
            args.append(f"{k}: {k}")
    drive, args = "\n".join(drive), ", ".join(args)
    return f'''import "{os.path.join(LIB, file)}" as lib
fixture = shape {{
{drive}
  part bench = box((-4, -4, -0.05), (4, 4, 0))
  part unit = lib.{shape}({args})
  attach unit to:((planar(normal: (0, 0, 1)) on bench) @ center) by:unit.foot
}}
'''


def port_fixture(file, shape, port):
    """A cube on a face port, or a cube that turns about an axis port."""
    seat = (f"joint turn = hinge marker to:unit.{port} -> a = 0"
            if port.endswith("_ax") else f"attach marker to:unit.{port}")
    return f'''import "{os.path.join(LIB, file)}" as lib
fixture = shape {{
  part unit = lib.{shape}()
  part marker = cube(0.01)
  {seat}
}}
'''


# the chain of three, and what must ride what: (payload part, host part)
CHAIN = os.path.join(LIB, "mechanism_chain.aitna")
CHAIN_RIDES = (("arm__bracket", "guide__carriage"), ("ram_plate", "arm__tongue"),
               ("ram__sleeve", "arm__tongue"))


def chain_drift(samples=12):
    """[text] for each payload that leaves its host's moving part. The pose of
    the payload in the frame of its host must be the same at every `cycle`."""
    nodes = parse(open(CHAIN).read())
    shape = nodes[-1]
    _, joints, owner = E.eval_assembly(shape, {}, program=nodes, base_dir=LIB)
    out, moved = [], 0.0
    for payload, host in CHAIN_RIDES:
        for i in range(samples):
            dofs = E.dof_values(shape, {"cycle": 6.28 * i / samples}, nodes, LIB)
            worlds = rigmath.part_worlds(joints, owner, dofs)
            a, b = worlds[payload].rows(), worlds[host].rows()
            drift = max(abs(x - y) for p, q in zip(a, b) for x, y in zip(p, q))
            if drift > 1e-9:
                out.append(f"{payload} leaves {host} by {drift:.4f}")
                break
            moved = max(moved, *(abs(a[r][3]) for r in range(3)))
    if moved < 0.1:
        out.append("the chain did not move, so this test shows nothing")
    return out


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
    for label, found in (("chain of three", _problems(open(CHAIN).read())),
                         ("chain of three: every payload rides", chain_drift())):
        if found:
            failed.append(f"{label}: {found}")
        else:
            passed += 1
    for f in failed:
        print("  FAIL", f)
    print(f"mechanism library tests: {passed} passed, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
