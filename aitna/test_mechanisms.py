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
import re
import sys
import tempfile

from . import ast as A
from . import rigmath
from .bpy import evaluator as E
from .checker import check_text
from .parser_postfreeze import parse

LIB = os.path.join(os.path.dirname(os.path.abspath(__file__)), "assets", "lib")

# (file, shape, {motion param: the range the test drives}, ports)
# The motion ranges are WIDER than the declared domain where the shape holds
# the motion inside its clear range: the shape itself must be safe out there.
# A caller cannot go there (E-CONSTR), so the fixtures read `free_library`.
MECHANISMS = (
    ("clevis_hinge", "clevis", {"bend": (-3.0, 3.0)}, ("foot", "pad")),
    ("ball_socket", "ball_stud", {"turn": (0, 6.28), "lean": (-1.5, 1.5)},
     ("foot", "pad", "tip")),
    ("double_clevis", "yoke", {"swing": (-2.5, 2.5), "lift": (-1.5, 1.8)},
     ("foot", "pad")),
    ("piston_ram", "strut", {"reach": (-0.5, 1.5)}, ("foot", "pad", "eye_ax")),
    ("rail_slide", "guide", {"travel": (-0.5, 1.5)}, ("foot", "pad", "saddle")),
    ("u_joint", "cardan", {"rock": (-1.5, 1.5), "sway": (-1.5, 1.5)},
     ("foot", "pad")),
    ("two_joint_arm", "arm", {"shoulder": (-3.0, 3.0), "elbow": (-3.0, 3.0)},
     ("foot", "pad")),
    ("walker_leg", "leg", {"swing": (-3.0, 3.0), "wheel_turn": (0, 6.28)},
     ("foot", "pad")),
    ("rail_carriage", "on_rail", {"travel": (-0.5, 1.5)}, ("foot", "pad")),
    ("rail_carriage", "on_curve", {"travel": (-0.5, 1.5)},
     ("foot", "pad", "centre_ax")),
    ("cleat_belt", "belt", {"drive": (0, 1)}, ("foot", "pad")),
)

SEEDS = (1, 2)


_FREE = []


def free_library():
    """A copy of the library in which no motion param declares a domain, so that a
    fixture can drive each one past it."""
    if not _FREE:
        folder = tempfile.TemporaryDirectory(prefix="aitna_free_library_")
        motions = {}
        for file, _shape, motion, _ports in MECHANISMS:
            motions.setdefault(file, set()).update(motion)
        for name in sorted(os.listdir(LIB)):
            if not name.endswith(".aitna"):
                continue
            with open(os.path.join(LIB, name), encoding="utf-8") as f:
                src = f.read()
            for k in sorted(motions.get(name[:-len(".aitna")], ())):
                src, n = re.subn(rf"(?m)^(  param {k}: \w+) in \S+ =", r"\1 =", src)
                assert n, f"{name} declares no domain for {k}"
            with open(os.path.join(folder.name, name), "w", encoding="utf-8") as f:
                f.write(src)
        _FREE.append(folder)
    return _FREE[0].name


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

    The motion rests at 0: `W-SEAT` compares a part's POSED bounds with its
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
    return f'''import "{os.path.join(free_library(), file)}" as lib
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


# (file, shape, drivers, ((payload part, host part), …)): each payload must keep its
# place on its host at every pose (opsem section 5, "A port carries")
PROBE = os.path.join(LIB, "port_carry_probe.aitna")
CHAIN = os.path.join(LIB, "mechanism_chain.aitna")
RIDES = (
    (CHAIN, (("arm__bracket", "guide__carriage"), ("ram__sleeve", "arm__tongue"))),
    (PROBE, (("second__base", "first__arm"), ("third__base", "second__arm"),
             ("plate", "third__arm"), ("button", "plate"), ("studs", "first__arm"),
             ("lamp", "head__arm"), ("link__base", "first__arm"),
             ("sign", "third__base"))),
)

# a port that a nested instance forwards, and a hand-built port that names no part
NESTED = f'''import "{os.path.join(LIB, "clevis_hinge")}" as ch
double = shape {{
  param first: angle in 0..1.5 = 0
  part lower = ch.clevis(bend: first)
  part upper = ch.clevis(bend: 1 - first / 2)
  attach upper to:lower.pad by:upper.foot
  anchor pad = upper.pad
  anchor loose = frame(origin: (0, 0, 1), normal: (0, 0, 1))
}}
fixture = shape {{
  param cycle: angle in 0..1.5 = 0
  part unit = double(first: cycle) |> move((0.5, 0, 0))
  part tip = cube(0.02)
  attach tip to:unit.pad
  part stays = cube(0.02)
  attach stays to:unit.loose
}}
'''


# a joint on a whole assembly: at `bend: 0` the tongue keeps its place on the bracket
ASSEMBLY = f'''import "{os.path.join(LIB, "clevis_hinge")}" as ch
fixture = shape {{
  param cycle: ratio in 0..1 = 0
  part unit = ch.clevis(bend: 0)
  joint ride = slide unit to:segment((0, 0, 0), (1, 0, 0)) -> s = cycle
}}
'''


def drift(src, rides, samples=12):
    """[text] for each payload that leaves its host. The pose of the payload in the
    frame of its host must be the same at every value of the drivers."""
    nodes = parse(src)
    shape = nodes[-1]
    _, joints, owner = E.eval_assembly(shape, {}, program=nodes, base_dir=LIB)
    drivers = E.shape_params(shape, nodes, LIB)
    out = []
    for payload, host in rides:
        moved = 0.0
        for i in range(samples):
            at = {k: d["domain"][0] + (d["domain"][1] - d["domain"][0])
                  * ((i + 1) * (n + 1) * 0.6180339887 % 1)
                  for n, (k, d) in enumerate(drivers.items())}
            worlds = rigmath.part_worlds(
                joints, owner, E.dof_values(shape, at, nodes, LIB))
            if payload not in worlds or host not in worlds:
                out.append(f"{payload} or {host} has no joint")
                break
            a, b = worlds[payload].rows(), worlds[host].rows()
            moved = max(moved, *(abs(a[r][3]) for r in range(3)))
            if max(abs(x - y) for p, q in zip(a, b) for x, y in zip(p, q)) > 1e-9:
                out.append(f"{payload} leaves {host}")
                break
        else:
            if moved < 0.01:
                out.append(f"{payload} did not move, so this shows nothing")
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
    rows = [("chain of three", _problems(open(CHAIN).read()))]
    rows += [(f"rides: {os.path.basename(path)}", drift(open(path).read(), rides))
             for path, rides in RIDES]
    rows.append(("rides: a forwarded port",
                 drift(NESTED, (("tip", "unit__upper__tongue"),))))
    rows.append(("rides: the joints inside a jointed assembly",
                 drift(ASSEMBLY, (("unit__tongue", "unit__bracket"),))))
    rows.append(("a hand-built port stays with its instance",
                 [] if drift(NESTED, (("stays", "unit__upper__tongue"),)) ==
                 ["stays or unit__upper__tongue has no joint"] else ["it moved"]))
    for label, found in rows:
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
