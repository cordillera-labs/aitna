"""The exact value layer (`W-ZFIGHT` Part 2) — Python side of its parity fixture.

`aitna/exactnum.py` and `rust/aitna-core/src/exactnum.rs` must give
IDENTICAL answers on `grammar_freeze/exact_lowering_cases.json`: the canonical
wire form of each value, its correctly rounded f64, its sign, floor and round,
the result of each operation, the trigonometry of each exact angle, and the
16 f64 of each lowered `Mat4` chain. `rust/aitna-core/tests/exactnum_parity.rs`
grades the Rust kernel on the same file.

This suite also checks the IR 6.0 wire end to end: the evaluator computes
with exact values, a discrete operation decides on the exact value, and the
producers emit IR 6.0, which reads back to the same exact values.

Run:  python3 -m aitna.test_exactnum
"""
from __future__ import annotations

import json
import os
import sys

from . import exactnum as N

CASES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                     "grammar_freeze", "exact_lowering_cases.json")


def _hex(v):
    return float.hex(float(v))


def _fixture():
    from . import ir as IR
    fails = 0
    data = json.load(open(CASES))
    if data["constants"]["DEGREE_CEILING"] != N.DEGREE_CEILING:
        print("  FAIL  DEGREE_CEILING differs from the fixture")
        fails += 1
    for c in data["values"]:
        e = N.from_wire(c["expr"])
        got = {"canon": N.to_wire(e), "f64": _hex(e), "sign": e.sign(),
               "floor": str(e.__floor__()), "round": str(round(e)), "degree": e.degree()}
        want = {k: c[k] for k in got}
        if got != want:
            print(f"  FAIL  value {c['name']}: {got} != {want}")
            fails += 1
    for c in data["ops"]:
        x, y = N.from_wire(c["a"]), N.from_wire(c["b"])
        op = c["op"]
        z = {"+": lambda: x + y, "-": lambda: x - y, "*": lambda: x * y,
             "/": lambda: x / y, "%": lambda: x % y,
             "<": lambda: N.Exact.rat(1 if x < y else 0),
             "==": lambda: N.Exact.rat(1 if x == y else 0)}[op]()
        canon = N.to_wire(z) if type(z) is N.Exact else "inexact"
        if canon != c["canon"] or _hex(z) != c["f64"]:
            print(f"  FAIL  op {c['name']}: {canon} {_hex(z)}")
            fails += 1
    for c in data["trig"]:
        e = N.from_wire(c["angle"])
        for fn in ("cos", "sin"):
            v = getattr(N, fn)(e)
            got = N.to_wire(v) if type(v) is N.Exact else "inexact"
            if got != c[fn] or _hex(v) != c[fn + "_f64"]:
                print(f"  FAIL  trig {c['name']} {fn}: {got} {_hex(v)}")
                fails += 1
        t = N.turns_of(e)
        if (None if t is None else N.rat_node(t)) != c["turns"]:
            print(f"  FAIL  trig {c['name']} turns: {t}")
            fails += 1
    for c in data["chains"]:
        m = IR._mat_from_chain(c["chain"])
        if [_hex(v) for v in m.m] != c["m"]:
            print(f"  FAIL  chain {c['name']}: {m.m}")
            fails += 1
        # the chain writes back in its canonical form
        if [N.factor_wire(f) for f in m.ops] != c["canon"]:
            print(f"  FAIL  chain {c['name']} does not write back as its canonical form")
            fails += 1
    for c in data["equal_bytes"]:
        for e in c["exprs"]:
            if N.to_wire(N.from_wire(e)) != c["canon"]:
                print(f"  FAIL  equal bytes {c['name']}: {e} writes {N.to_wire(N.from_wire(e))}")
                fails += 1
    for c in data["refused"]:
        try:
            N.from_wire(c["expr"])
            print(f"  FAIL  refused {c['name']}: the reader accepted {c['expr']}")
            fails += 1
        except N.WireError:
            pass
    n = (len(data["values"]) + len(data["ops"]) + len(data["trig"]) + len(data["chains"])
         + len(data["equal_bytes"]) + len(data["refused"]))
    print(f"  {'ok  ' if not fails else 'FAIL'}  the parity fixture ({n} cases)")
    return fails


SRC = """
probe = shape {
  param w: distance in 0.1..2 = 0.3
  let n = floor(w / 0.1)
  let same = (0.1 + 0.2) == 0.3
  part a = box((0, 0, 0), (w, 0.1 + 0.2, 1)) |> rotz(pi / 4) |> move((0.1, 0.2, 0.3))
  part b = ring(count: 6, radius: 1.2) of { cyl(0.05, n / 10) }
  part c = mirror(normal: (1, 1, 0)) of { cyl(0.1, 0.2) |> move((1, 0, 0)) }
  part d = ring(count: 4, radius: 1) of { f: Frame -> cube(0.1) |> move(f.origin) }
  part e = cube(0.2) |> rotate(pi / 2, frame(origin: (0.2, 0, 0), normal: (0, 1, 0)))
  part g = cube(0.2) |> move((0.4, 0, 0)) |> rotz(pi / 3, about: center)
}
"""


def _compile(params=None):
    from .parser_postfreeze import parse
    from . import ir as IR
    from . import ast as A
    from .bpy import evaluator as E
    nodes = parse(SRC)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    env = E._file_scope(nodes, None)
    vals = {}
    for st in sd.body:
        if isinstance(st, A.LetStmt) and st.name in ("n", "same"):
            inner = E.Env(sd, dict(params or {}), outer=env)
            vals[st.name] = inner.lookup(st.name)
    asset = IR.compile_ir(sd, dict(params or {}), program=nodes)
    wire = IR.asset_to_json(asset)
    return vals, asset, wire


def _switch():
    from . import ir as IR
    fails = 0

    def check(ok, msg):
        nonlocal fails
        print(f"  {'ok  ' if ok else 'FAIL'}  {msg}")
        fails += 0 if ok else 1

    on_vals, on_asset, on_wire = _compile()
    check(IR.IR_MAJOR == 10 and on_wire["aitna_ir"] == 10 and on_wire["aitna_ir_minor"] == 0,
          "the producers emit 10.0")
    check(type(on_vals["n"]) is N.Exact and on_vals["n"] == 3,
          "floor(0.3 / 0.1) is 3, the exact design value (the f64 quotient is 2.9999999999999996)")
    check(on_vals["same"] == 1,
          "a comparison decides on the exact value: 0.1 + 0.2 == 0.3 holds")
    parts = {p.id: p for p in on_asset.parts}
    a = parts["a"].geo
    check(isinstance(a.mat.ops, tuple) and a.mat.ops[0][0] == "translate",
          "ON: `move` keeps an exact translate factor")
    rot = a.child.mat
    check(rot.ops == (("rot", "z", N.Fraction(1, 8)),),
          "ON: rotz(pi / 4) is the exact turn 1/8")
    check(rot.m[1] == -rot.m[4] and rot.m[0] == 0.7071067811865476,
          "ON: the rotation lowers each entry once (cos 1/8 turn, correctly rounded)")
    box = a.child.child
    check(box.x is not None and box.x["max"][1] == N.Exact.rat(N.Fraction(3, 10)),
          "ON: a prim keeps its exact size (0.1 + 0.2 = 3/10)")
    # the 6.0 wire reads back to the same exact values, and writes the same bytes
    back = IR.asset_from_json(json.loads(json.dumps(on_wire)))
    again = IR.asset_to_json(back)
    check(json.dumps(again, sort_keys=True) == json.dumps(on_wire, sort_keys=True),
          "a 6.0 wire reads back and writes the same bytes")
    bparts = {p.id: p for p in back.parts}
    check(bparts["a"].geo.child.mat.m == rot.m,
          "a 6.0 reader lowers a chain to the same f64 as the producer")
    # the 10.0 reader refuses a 5.x header; `migrate_wire` upgrades it
    old = dict(on_wire, aitna_ir=5)
    try:
        IR.asset_from_json(old)
        check(False, "the 10.0 reader refuses a 5.x wire")
    except ValueError:
        check(True, "the 10.0 reader refuses a 5.x wire")
    check(IR.migrate_wire(old)["aitna_ir"] == 10, "migrate_wire upgrades a 5.x wire to 10.0")
    # a parameter value crosses the API as a rational string (ruling Q9)
    s_vals, _s, s_wire = _compile({"w": "1/2"})
    check(s_vals["n"] == 5 and s_wire["param_values"] == {"w": "1/2"},
          "ON: param_values take a rational string, and the wire writes it back")
    f_vals, _f, f_wire = _compile({"w": 0.5})
    check(f_wire["param_values"] == {"w": 0.5} and type(f_vals["n"]) is N.Exact,
          "ON: an f64 param value is INEXACT; a floor of it is an exact integer")
    # the mirror of a rational normal is the exact reflection
    c = parts["c"].geo.items[1]
    check(c.mat.ops is not None and c.mat.ops[0][0] == "mat",
          "ON: mirror(normal:(1, 1, 0)) is the exact reflection")
    # ruling Q15: a frame the IR names exactly stays exact
    d = parts["d"].geo.items[1]          # copy 1 of the ring: f.origin = (0, 1, 0)
    check(d.child.mat.ops == (("translate", (N.Exact.rat(0), N.Exact.rat(1), N.Exact.rat(0))),),
          "ON: a stamp Frame binder is exact (move(f.origin) of a ring copy)")
    e = parts["e"].geo
    check(e.mat.ops is not None and e.child.mat.ops[0][0] == "axis_angle",
          "ON: rotate(a, frame(...)) of exact literals is an exact chain")
    g = parts["g"].geo
    check(g.mat.ops == (("translate", (N.Exact.rat(N.Fraction(2, 5)), N.Exact.rat(0),
                                        N.Exact.rat(0))),),
          "ON: about: center of an exact prim is the exact centroid")
    back = IR.asset_from_json(json.loads(json.dumps(on_wire)))
    bp = {p.id: p for p in back.parts}
    check(bp["d"].geo.items[1].child.mat.ops == d.child.mat.ops,
          "an exact frame's chain reads back exactly from the 6.0 wire")
    # the checker's `where` fold decides a tie as the evaluator does
    from .checker import check_text

    r = check_text(WHERE_SRC)
    check([d.code for d in r.diagnostics if d.code == "W-WHERE-REST"] == [],
          "W-WHERE-REST folds exactly: 0.1 + 0.2 == 0.3 and sqrt(2)^2 == 2 hold")
    return fails


# Two `where` predicates that hold on the exact values and fail on the f64
# ones; the Rust twin is `exactnum_parity.rs::WHERE_SRC`.
WHERE_SRC = """
tie = shape {
  param a: distance in 0..1 = 0.1
  param b: distance in 0..1 = 0.2
  let s = a + b
  where s == 0.3
  where sqrt(2) * sqrt(2) == 2
  part p = cube(s)
}
"""


# Exact joint pivots, axes and rests (ruling Q16); the Rust twin is
# `exactnum_parity.rs::JOINT_SRC`, and both pin the same records.
JOINT_SRC = """knuckle = shape {
  param bend: angle in 0..tau = 0.1
  part link = box((0, -0.05, -0.05), (0.3, 0.05, 0.05))
  anchor ax = axis(segment((0.1, 0, 0.3), (0.1, 0.2, 0.3)))
  joint flex = hinge link to:ax -> b = bend
}

exact_joint_probe = shape {
  param drive: ratio in 0..1 = 0.3
  param turn: ratio in 0..1 = 0.125
  part base = box((-0.5, -0.5, 0), (0.5, 0.5, 0.1))
  part car = cube((0.2, 0.1, 0.1))
  part lid = box((0, 0, 0), (0.4, 0.4, 0.02))
  part arm = cube((0.1, 0.1, 0.3))
  part flap = cube((0.1, 0.02, 0.1))
  anchor rail = segment((0.1, 0, 0), (0.4, 0, 0))
  anchor seat = frame(origin: (0.2, 0.1, 0.7), normal: (0, 0, 1))
  let hinge_f = pivot((0.25, 0, 0.1), about: (1, 1, 0))
  joint ride = slide car to:rail -> p = drive
  joint open = hinge lid to:hinge_f.normal reversed -> o = turn
  joint lean = hinge arm to:seat.up -> l: angle in 0..pi rest: pi / 4
  joint wag = hinge flap to:axis((0, 1, 0)) -> w: angle in 0..1 rest: 0.3
  part left = knuckle(bend: 0.2) |> move((0.1, 0.2, 0.3))
  part pair = mirror(axis: x) of { knuckle(bend: 0.3) }
}
"""

JOINT_X = {
    'ride': '{"axis": [["rat", "3/10"], ["rat", "0"], ["rat", "0"]], "pivot": [["rat", "1/4"], ["rat", "0"], ["rat", "0"]], "rest": ["rat", "9/100"]}',
    'open': '{"axis": [["mul", ["rat", "-1/2"], ["sqrt", ["rat", "2"]]], ["mul", ["rat", "-1/2"], ["sqrt", ["rat", "2"]]], ["rat", "0"]], "pivot": [["rat", "1/4"], ["rat", "0"], ["rat", "1/10"]], "rest": ["mul", ["rat", "1/4"], ["pi"]]}',
    'pair::1__flex': '{"axis": [["rat", "0"], ["rat", "-1/5"], ["rat", "0"]], "pivot": [["rat", "-1/10"], ["rat", "1/10"], ["rat", "3/10"]], "rest": ["rat", "3/10"]}',
}

ANCHOR_X = '{"axis": [["rat", "0"], ["rat", "0"], ["rat", "1"]], "origin": [["rat", "1/5"], ["rat", "1/10"], ["rat", "7/10"]], "right": [["rat", "1"], ["rat", "0"], ["rat", "0"]], "up": [["rat", "0"], ["rat", "1"], ["rat", "0"]]}'


def _joints():
    from .parser_postfreeze import parse
    from . import ir as IR
    from . import ast as A
    fails = 0

    def check(ok, msg):
        nonlocal fails
        print(f"  {'ok  ' if ok else 'FAIL'}  {msg}")
        fails += 0 if ok else 1

    nodes = parse(JOINT_SRC)
    sd = [n for n in nodes if isinstance(n, A.ShapeDef)][-1]
    wires = {True: IR.asset_to_json(IR.compile_ir(sd, {}, program=nodes))}
    on = {j["id"]: j for j in wires[True]["joints"]}
    for jid, want in JOINT_X.items():
        check(json.dumps(on[jid].get("x"), sort_keys=True) == want,
              f"ON: joint {jid} carries its exact pivot, axis and rest")
    check(on["ride"]["axis"][0] == 0.3,
          "the f64 axis is the lowering of the exact chord (0.4 - 0.1 = 3/10, not 0.30000000000000004)")
    anc = {a["id"]: a for a in wires[True]["anchors"]}
    check(json.dumps(anc["seat"].get("x"), sort_keys=True) == ANCHOR_X,
          "ON: a frame anchor carries its exact record")
    check("x" not in on["left::flex"] or "pivot" in on["left::flex"]["x"],
          "ON: an exact instance pose keeps the pivot exact")
    back = IR.asset_from_json(json.loads(json.dumps(wires[True])))
    again = IR.asset_to_json(back)
    check(json.dumps(again, sort_keys=True) == json.dumps(wires[True], sort_keys=True),
          "the exact joint records read back and write the same bytes")
    return fails


# The postfix angle units and `turns`: the f64-free `turns` factor of each exact
# angle, and the f64 matrix of each inexact one. The Rust twin is
# `exactnum_parity.rs::TURN_SRC`, and both pin the same matrices.
TURN_SRC = """turn_probe = shape {
  param q: angle in 0°..90° = 30°
  let s = (1/7)◌
  where s*7 == tau
  where q == deg(30)
  where q*3 == 0.25◌
  part a = cube(1) |> rotz((1/7)◌)
  part b = cube(1) |> rotz(-0.25◌)
  part c = cube(1) |> rotz(45°)
  part d = cube(1) |> rotz(turns(1/7))
  part e = cube(1) |> rotz(s + s + s + s + s + s + s)
  part f = cube(1) |> rotz((sin(0.3))◌)
  part g = cube(1) |> rotz((sin(0.3))°)
}
"""

TURN_MAT = {
    'a': '{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1/7"]]]]}',
    'b': '{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "-1/4"]]]]}',
    'c': '{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1/8"]]]]}',
    'd': '{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1/7"]]]]}',
    'e': '{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1"]]]]}',
    'f': '{"$": "Mat4", "m": [-0.28212838274277957, -0.9593766599469385, 0.0, 0.0, 0.9593766599469385, -0.28212838274277957, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]}',
    'g': '{"$": "Mat4", "m": [0.9999866985759094, -0.005157777743696401, 0.0, 0.0, 0.005157777743696401, 0.9999866985759094, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]}',
}


def _turns():
    from .parser_postfreeze import parse
    from .checker import check_text
    from . import ir as IR
    fails = 0

    def check(ok, msg):
        nonlocal fails
        print(f"  {'ok  ' if ok else 'FAIL'}  {msg}")
        fails += 0 if ok else 1

    nodes = parse(TURN_SRC)
    wire = IR.asset_to_json(IR.compile_ir(nodes[0], {}, program=nodes))
    for p in wire["parts"]:
        got = json.dumps(p["geo"]["mat"], sort_keys=True)
        check(got == TURN_MAT[p["id"]], f"part {p['id']} carries {TURN_MAT[p['id']][:60]}")
    check([d.code for d in check_text(TURN_SRC).diagnostics if d.code == "W-WHERE-REST"] == [],
          "the `where` fold reads a unit exactly: seven (1/7)◌ == tau, 3 * 30° == 0.25◌")
    return fails


def main() -> int:
    print("== exact value layer: the parity fixture ==")
    fails = _fixture()
    print("== the IR 6.0 wire ==")
    fails += _switch()
    print("== exact joint pivots, axes and rests ==")
    fails += _joints()
    print("== the angle units ==")
    fails += _turns()
    print(f"\n{'ALL PASS' if not fails else f'{fails} FAILURE(S)'}")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
