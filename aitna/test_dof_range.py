"""The exact range of a joint DOF that a formula gives (`aitna.dof_range`, AF-433).

1. The table `golden/dof_range_cases.json`: a formula and its range. The Rust test
   `rust/aitna-core/tests/dof_range.rs` reads the same file and wants the same bits.
2. Each range is true: over a dense grid of the params no value is outside, and both ends
   are reached.
3. The same on random formulas, from one seed.
4. One range for all builds: `domain` is the same with each option of each pick and at the ends
   of each param, also in an instance, and it holds `rest`. The rows of the table with a `shape`
   are these programs, so the Rust test proves the same law on the same programs.
5. The cost: each name of a shape is read one time for all its joints, and not again at each
   node of a formula. An evaluation of `hexapod` took 1.6 times as long before this rule.

Run:  python3 -m aitna.test_dof_range [--update]
"""
from __future__ import annotations

import itertools
import json
import os
import random
import sys

from . import ast as A, dof_range, picks
from .bpy import evaluator as E
from .parser_postfreeze import parse

TABLE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "golden", "dof_range_cases.json")

FILE = """let gain: Scalar = 0.5
fn doubled(x: Scalar): Scalar = 2 * x * gain
"""
HEAD = """  param a: ratio in 0..1 = 0.25
  param b: ratio in -2..3 = 1
  param p: angle in 0..tau = 0
  param q: angle in 0..pi / 2 = 0
"""

# (formula, further lines of the shape)
CASES = [
    # each param occurs one time
    ("a * 1", ""), ("2 * a - 0.5", ""), ("-a", ""), ("a * b", ""), ("a - b", ""),
    ("sin(p) * 0.5", ""), ("0.35 + sin(p + pi / 2) * 0.2", ""), ("cos(p / 4)", ""),
    ("cos(3 * p)", ""), ("abs(b)", ""), ("abs(b) * a", ""), ("1 / (a + 1)", ""),
    ("b / (a + 1)", ""), ("sqrt(a)", ""), ("√a", ""), ("asin(a)", ""), ("acos(a)", ""),
    ("atan(b)", ""), ("tan(a)", ""), ("min(a, b)", ""), ("max(a, b, 0.25)", ""),
    ("deg(90 * a)", ""), ("turns(a)", ""),
    # each param moves the formula in one direction
    ("a + a", ""), ("a * a", ""), ("a + sin(q)", ""), ("q + sin(q)", ""), ("a * (a + b + 2)", ""),
    ("cos(q) - q", ""), ("a / (2 - a)", ""), ("max(a, 2 * a)", ""),
    # names between the param and the formula
    ("m", "  let m: Scalar = 2 * a\n"), ("m - a", "  let m: Scalar = 0 - a\n"),
    ("lean(p)", "  fn lean(x: angle): Scalar = 0.35 + sin(x) * 0.2\n"),
    ("lean(x: a)", "  fn lean(x: Scalar): Scalar = {\n    let y: Scalar = 3 * x\n    result y + b\n  }\n"),
    ("doubled(a)", "  let gain: Scalar = 4\n"), ("doubled(a) * gain", "  let gain: Scalar = 4\n"),
    # no range
    ("a - a", ""), ("sin(p) + p", ""), ("b * b", ""), ("sin(p) * cos(p)", ""), ("a * (1 - a)", ""),
    ("floor(3 * a)", ""), ("ceil(a)", ""), ("mod(p, 1)", ""), ("(a > 0.5) * 1", ""),
    ("1 / b", ""), ("1 / a", ""), ("sqrt(b)", ""), ("asin(b)", ""), ("tan(p)", ""),
    ("atan2(a, b)", ""), ("0.5 * 1", ""), ("gain", ""),
    ("free * 2", "  param free: angle = 0\n"), ("n * 0.5", "  param n: count in 1..4 = 2\n"),
    ("pick * 1", "  param pick: ratio in <1, 2> = 1\n"),
    ("far * 1", "  param far: ratio in 0..a + 1 = 0\n"),
    ("a * 1", "  where a + b < 3\n"), ("a * 1", "  where b < 4\n"),
    # the unit of the joint: a share of a rail of length 2
    ("@slide r * 0.5", "  param r: ratio in 0..1 = 0\n"),
]


def program(formula, lines):
    kind, to = "hinge", "(axis(segment((0, 0, 0), (0, 0, 2))))"
    if formula.startswith("@slide "):
        kind, to, formula = "slide", "(segment((0, 0, 0), (0, 0, 2)))", formula[7:]
    return (f"{FILE}t = shape {{\n{HEAD}{lines}  part base = cube(1)\n  part arm = cube(0.2)\n"
            f"  joint j = {kind} arm to:{to} -> x = {formula}\n}}\n")


def joint(src):
    nodes = parse(src)
    sd = nodes[-1]
    _, joints, _ = E.eval_assembly(sd, {}, program=nodes, strict=True)
    return nodes, sd, joints[0]


def false_range(src, dom, params, steps, slack):
    """Why `dom` is not the range of the joint of `src`, or None."""
    nodes = parse(src)
    sd = nodes[-1]
    axes = []
    for st in sd.body:
        if getattr(st, "name", None) in params and hasattr(st, "domain"):
            lo, hi = RANGES[st.name]
            axes.append([(st.name, lo + (hi - lo) * i / steps) for i in range(steps + 1)])
    lo, hi = min(dom), max(dom)
    seen = [E.dof_values(sd, dict(at), nodes)["j"] for at in itertools.product(*axes)]
    width = max(hi - lo, 1e-9)
    if min(seen) < lo - 1e-9 or max(seen) > hi + 1e-9:
        return f"values {min(seen)}..{max(seen)} leave {lo}..{hi}"
    if min(seen) > lo + slack * width or max(seen) < hi - slack * width:
        return f"values {min(seen)}..{max(seen)} do not reach {lo}..{hi}"
    return None


RANGES = {"r": (0.0, 1.0), "a": (0.0, 1.0), "b": (-2.0, 3.0), "p": (0.0, 6.283185307179586), "q": (0.0, 1.5707963267948966)}


def reads(formula, lines):
    words = set("".join(c if c.isalnum() or c == "_" else " " for c in formula + " " + lines).split())
    return sorted(words & RANGES.keys())


def formula(rng, depth):
    if depth == 0 or rng.random() < 0.2:
        return rng.choice(["a", "b", "q", "p", str(rng.choice([0.5, 1, 2, -1.5]))])
    k = rng.randrange(10)
    x = formula(rng, depth - 1)
    if k < 6:
        return f"({x} {rng.choice('+-*/')} {formula(rng, depth - 1)})"
    if k < 9:
        return f"{rng.choice(['sin', 'cos', 'abs', 'sqrt', 'atan', 'acos', 'floor'])}({x})"
    return f"{rng.choice(['min', 'max'])}({x}, {formula(rng, depth - 1)})"


PICKS = """let navy: Vec3 = (0.05, 0.1, 0.35)
let sand: Vec3 = (0.8, 0.68, 0.35)
t = shape {
  param a: ratio in 0..1 = 0.6
  param b: ratio in -2..3 = 1
  param tint: Vec3 in <navy, sand> = sand
  param trim: Vec3 in <sand, navy> = sand
  param r: ratio in 0..trim.x + 1 = 0
  let k: Scalar = tint.x * 2
  let m: Scalar = a + 1
  fn lean(x: Scalar): Scalar = x * tint.y
  fn plain(x: Scalar): Scalar = x * 0.5
  part base = cube((0.1, 0.1, 0.1))
  part arm = cube((0.1, 0.1, 0.5)) |> move((0, 0, 1))
  anchor rail = segment((0, 0, 0), (0, 0, 2))
  joint j = slide arm to:rail -> x = %s
}
pair = shape {
  part one = t()
  part two = t(tint: navy, a: 0.25) |> move((3, 0, 0))
}
"""
PICKED = ["0.2 * tint.y + 0.5 * a", "tint.y * a", "k * a", "lean(a)", "r * 0.5", "a * 0.5 + trim.z", "tint.y",
          "plain(a)", "m * b", "a * 0.5"]
BUILDS = [{"tint": t, "trim": u, "a": a, "b": b}
          for t in ("navy", "sand") for u in ("navy", "sand") for a in (0, 1) for b in (-2, 3)]


def picked_formula(rng, depth):
    if depth == 0 or rng.random() < 0.2:
        return rng.choice(["a", "a", "b", "b", "m", "r", "k", "tint.y", "trim.z", "lean(a)", "plain(b)", "0.5"])
    x, y = picked_formula(rng, depth - 1), picked_formula(rng, depth - 1)
    return f"({x} {rng.choice('+-*')} {y})" if rng.random() < 0.8 else f"max({x}, {y})"


def picked_joints(src, shape, values):
    """The joints of a build with options."""
    nodes, numbers = picks.prepare(parse(src), shape=shape, values=values)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
    return E.eval_assembly(sd, numbers, program=nodes, strict=True)[1]


def picked_row(formula):
    """The row of the table, and the fault of the law or None."""
    src = PICKS % formula
    dom = picked_joints(src, "t", {})[0]["domain"]
    fault = None
    for at in BUILDS:
        j = picked_joints(src, "t", at)[0]
        if j["domain"] != dom:
            fault = f"{at} gives {j['domain']} and the defaults {dom}"
        elif dom and not min(dom) - 1e-9 <= j["dof_value"] <= max(dom) + 1e-9:
            fault = f"{at}: {j['dof_value']} is outside {dom}"
    if any(j["domain"] != dom for j in picked_joints(src, "pair", {})):
        fault = f"an instance does not have {dom}"
    return {"program": src, "shape": "t", "domain": dom}, fault


def names_read(lets, joints):
    """How many definitions the ranges of `joints` formulas read, over a chain of `lets`."""
    chain = "".join(f"  let m{i + 1}: Scalar = m{i} + a * 0.1\n" for i in range(lets))
    parts = "".join(f"  part p{i} = cube(0.1)\n  joint k{i} = hinge p{i} to:(axis(segment((0, 0, 0), (0, 0, 2))))"
                    f" -> x{i} = m{lets} * 0.5 + m{lets // 2}\n" for i in range(joints))
    src = f"t = shape {{\n{HEAD}  let m0: Scalar = a\n{chain}  part base = cube(1)\n{parts}}}\n"
    count, real = [0], dof_range.Names._next

    def counted(self, key):
        count[0] += 1
        return real(self, key)
    dof_range.Names._next = counted
    try:
        nodes = parse(src)
        rows = E.eval_assembly(nodes[-1], {}, program=nodes, strict=True)[1]
    finally:
        dof_range.Names._next = real
    assert all(j["domain"] for j in rows) and len(rows) == joints
    return count[0]


def main(argv):
    rows = [{"program": program(f, more), "domain": joint(program(f, more))[2]["domain"]}
            for f, more in CASES]
    rng = random.Random(253)
    # `r` alone is no formula: the joint then has the declared range of `r` in that build
    formulas = PICKED + [f for f in (picked_formula(rng, 2) for _ in range(60)) if f != "r"]
    picked = [picked_row(f) for f in formulas]
    rows += [row for row, _ in picked]
    if "--update" in argv:
        with open(TABLE, "w") as fh:
            json.dump(rows, fh, indent=1, ensure_ascii=False)
            fh.write("\n")
    with open(TABLE) as fh:
        want = json.load(fh)
    bad = 0
    for f, (row, why) in zip(formulas, picked):
        if why:
            print(f"  FAIL  {f}: {why}"); bad += 1
    with_range = sum(row["domain"] is not None for row, _ in picked)
    if not 8 <= with_range <= len(picked) - 8:
        print(f"  FAIL  {with_range} of {len(picked)} programs with picks have a range"); bad += 1
    if json.loads(json.dumps(rows)) != want:
        print("  FAIL  the table golden/dof_range_cases.json differs"); bad += 1
    one, twelve = names_read(20, 1), names_read(20, 12)
    if not one or twelve != one:
        print(f"  FAIL  one joint reads {one} definitions, and 12 joints read {twelve}"); bad += 1
    ranged = 0
    for (f, more), row in zip(CASES, rows):
        if row["domain"] is None:
            continue
        names = reads(f, more)
        ranged += 1
        why = false_range(row["program"], row["domain"], names, 100 if len(names) == 1 else 16, 0.01)
        if why:
            print(f"  FAIL  {f}: {why}"); bad += 1
    rng, found, asked = random.Random(433), 0, 0
    while found < 60 and asked < 1500:
        asked += 1
        f = formula(rng, 3)
        names = reads(f, "")
        if not names or len(names) > 2:
            continue
        src = program(f, "")
        try:
            dom = joint(src)[2]["domain"]
        except (E.EvalError, ArithmeticError, ValueError):
            continue                # the formula has no value at the defaults
        if dom is None:
            continue
        found += 1
        why = false_range(src, dom, names, 60 if len(names) == 1 else 12, 0.1)
        if why:
            print(f"  FAIL  {f}: {why}"); bad += 1
    if found < 60:
        print(f"  FAIL  only {found} random formulas have a range"); bad += 1
    print(f"dof range: {len(rows)} cases, {ranged} with a range, {found} random formulas, {len(picked)} programs with picks, "
          f"{with_range} with a range, {bad} failed")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
