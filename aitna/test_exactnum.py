"""The exact value layer (`B-ZFIGHT` Part 2) — Python side of its parity fixture.

`aitna/exactnum.py` and `rust/aitna-core/src/exactnum.rs` must give
IDENTICAL answers on `grammar_freeze/exact_lowering_cases.json`: the canonical
wire form of each value, its correctly rounded f64, its sign, floor and round,
the result of each operation, the trigonometry of each exact angle, and the
16 f64 of each lowered `Mat4` chain. `rust/aitna-core/tests/exactnum_parity.rs`
grades the Rust kernel on the same file.

This suite also checks the development switch (`aitna/ir6.py`): OFF by
default, so the evaluator computes in f64 and the producers emit IR 5.x; ON,
the evaluator computes with exact values, a discrete operation decides on the
exact value, and the producers emit IR 6.0, which reads back to the same
exact values.

Run:  python3 -m aitna.test_exactnum
"""
from __future__ import annotations

import json
import os
import sys

from . import exactnum as N
from . import ir6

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


def _compile(on: bool, params=None):
    from .parser_postfreeze import parse
    from . import ir as IR
    from . import ast as A
    from .bpy import evaluator as E
    nodes = parse(SRC)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    with ir6.forced(on):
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

    if os.environ.get("AITNA_IR6") == "1":
        print("  skip  the default of the switch (AITNA_IR6=1 is set)")
    else:
        check(not ir6.enabled(), "the IR 6.0 switch is OFF by default (AITNA_IR6 unset)")
    off_vals, _off, off_wire = _compile(False)
    on_vals, on_asset, on_wire = _compile(True)
    check(off_wire["aitna_ir"] == IR.IR_MAJOR, "OFF emits the 5.x header")
    check(on_wire["aitna_ir"] == 6 and on_wire["aitna_ir_minor"] == 0, "ON emits 6.0")
    check(type(off_vals["n"]) is not N.Exact and off_vals["n"] == 2,
          "OFF: floor(0.3 / 0.1) is 2 (the f64 quotient is 2.9999999999999996)")
    check(type(on_vals["n"]) is N.Exact and on_vals["n"] == 3,
          "ON: floor(0.3 / 0.1) is 3, the exact design value")
    check(off_vals["same"] == 0 and on_vals["same"] == 1,
          "a comparison decides on the exact value: 0.1 + 0.2 == 0.3 holds ON only")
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
    with ir6.forced(True):
        back = IR.asset_from_json(json.loads(json.dumps(on_wire)))
        again = IR.asset_to_json(back)
    check(json.dumps(again, sort_keys=True) == json.dumps(on_wire, sort_keys=True),
          "a 6.0 wire reads back and writes the same bytes")
    bparts = {p.id: p for p in back.parts}
    check(bparts["a"].geo.child.mat.m == rot.m,
          "a 6.0 reader lowers a chain to the same f64 as the producer")
    # each reader refuses the other major
    with ir6.forced(False):
        try:
            IR.asset_from_json(on_wire)
            check(False, "a 5.x reader refuses a 6.0 wire")
        except ValueError:
            check(True, "a 5.x reader refuses a 6.0 wire")
    with ir6.forced(True):
        try:
            IR.asset_from_json(off_wire)
            check(False, "a 6.0 reader refuses a 5.x wire")
        except ValueError:
            check(True, "a 6.0 reader refuses a 5.x wire")
    # a parameter value crosses the API as a rational string (ruling Q9)
    s_vals, _s, s_wire = _compile(True, {"w": "1/2"})
    check(s_vals["n"] == 5 and s_wire["param_values"] == {"w": "1/2"},
          "ON: param_values take a rational string, and the wire writes it back")
    f_vals, _f, f_wire = _compile(True, {"w": 0.5})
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
    with ir6.forced(True):
        back = IR.asset_from_json(json.loads(json.dumps(on_wire)))
    bp = {p.id: p for p in back.parts}
    check(bp["d"].geo.items[1].child.mat.ops == d.child.mat.ops,
          "an exact frame's chain reads back exactly from the 6.0 wire")
    # the checker's `where` fold decides a tie as the evaluator does
    from .checker import check_text

    def where_rest(on):
        with ir6.forced(on):
            r = check_text(WHERE_SRC)
        return [d.code for d in r.diagnostics if d.code == "W-WHERE-REST"]

    check(len(where_rest(False)) == 2 and where_rest(True) == [],
          "W-WHERE-REST folds exactly ON: 0.1 + 0.2 == 0.3 and sqrt(2)^2 == 2 hold")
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


def main() -> int:
    print("== exact value layer: the parity fixture ==")
    fails = _fixture()
    print("== the IR 6.0 development switch ==")
    fails += _switch()
    print(f"\n{'ALL PASS' if not fails else f'{fails} FAILURE(S)'}")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
