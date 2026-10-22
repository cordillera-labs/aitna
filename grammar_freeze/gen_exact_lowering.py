"""Generate `grammar_freeze/exact_lowering_cases.json`, the parity fixture of the
exact value layer (`B-ZFIGHT` Part 2): `aitna/exactnum.py` and
`rust/aitna-core/src/exactnum.rs`.

The fixture is a CONTRACT, like the other goldens. Both kernels must, on each
case:

  * `values`: read the exact wire expression, write it back in the ONE
    canonical form (`canon`), lower it to the correctly rounded f64 (`f64`,
    as `float.hex`), and give its sign, floor and half-even round;
  * `ops`: compute `a OP b` and write the canonical result, or `"inexact"`
    when the result leaves the first scope (then `f64` is the f64 of the
    lowered operands);
  * `trig`: compute cos, sin and the turns of an exact angle in radians;
  * `equal_bytes`: write equal values computed in different fields in ONE
    canonical form, the coefficient reduced to its smallest field (Q14);
  * `refused`: refuse a node outside the closed set, `inexact` included (Q13);
  * `chains`: read a 6.0 `Mat4` chain, lower it to 16 f64 (`m`): the
    lowering that each consumer of the 6.0 wire performs (plan Part 2,
    change 5); and write it back in its canonical form (`canon`).

Regenerate only for a reviewed change of the normative rules (`--update`);
without the flag this script prints the cases whose expectation would change,
and exits 1 if any would.

    PYTHONPATH=. python3 grammar_freeze/gen_exact_lowering.py [--update]
"""
from __future__ import annotations

import json
import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))

from aitna import exactnum as N  # noqa: E402
from aitna import ir6  # noqa: E402

OUT = os.path.join(HERE, "exact_lowering_cases.json")


def r(s):
    return ["rat", str(s)]


def add(*xs):
    out = xs[0]
    for x in xs[1:]:
        out = ["add", out, x]
    return out


def mul(*xs):
    out = xs[0]
    for x in xs[1:]:
        out = ["mul", out, x]
    return out


PI = ["pi"]


def cospi(s):
    return ["cospi", r(s)]


def sinpi(s):
    return ["sinpi", r(s)]


def sqrt(s):
    return ["sqrt", r(s)]


# (name, why, expression)
VALUES = [
    ("zero", "the rational zero lowers to +0.0, never -0.0", r("0")),
    ("tenth", "a decimal literal: the f64 of 1/10", r("1/10")),
    ("third", "a non-dyadic rational, correctly rounded", r("-1/3")),
    ("sum_tenths", "0.1 + 0.2 is exactly 3/10 (the f64-exactness pin class)",
     add(r("1/10"), r("2/10"))),
    ("tie_even_down", "1 + 2^-53 is a rounding tie: ties to even gives 1.0",
     r("9007199254740993/9007199254740992")),
    ("tie_even_up", "1 + 3 * 2^-53 is a tie: ties to even rounds up",
     r("9007199254740995/9007199254740992")),
    ("subnormal", "the smallest positive subnormal, 2^-1074",
     ["inv", r(str(2 ** 1074))]),
    ("below_half_subnormal", "2^-1076 rounds to +0.0", ["inv", r(str(2 ** 1076))]),
    ("huge", "a rational above the f64 range lowers to +inf", r(str(2 ** 1100))),
    ("big_integer", "an integer above 2^53 rounds to the nearest even f64",
     r(str(2 ** 53 + 1))),
    ("pi", "pi itself", PI),
    ("quarter_pi", "pi/4: the angle 45 deg in radians", mul(r("1/4"), PI)),
    ("deg_45", "45 * pi / 180, as `deg(45)` builds it",
     ["mul", ["mul", r("45"), PI], ["inv", r("180")]]),
    ("tau_r", "2 pi r, an exact length", mul(r("2"), PI, r("3/10"))),
    ("pi_squared", "a degree-2 polynomial in pi", mul(PI, PI)),
    ("pi_poly", "a constant plus a pi term", add(r("1/2"), mul(r("-3"), PI))),
    ("sqrt2", "an axis norm", sqrt("2")),
    ("sqrt_8", "sqrt 8 = 2 sqrt 2 (the squarefree split)", sqrt("8")),
    ("sqrt_9_4", "sqrt(9/4) = 3/2 is rational", sqrt("9/4")),
    ("sqrt2_plus_sqrt3", "a two-radical tower", add(sqrt("2"), sqrt("3"))),
    ("phi", "the golden ratio (1 + sqrt 5) / 2", mul(add(r("1"), sqrt("5")), r("1/2"))),
    ("cos_quarter", "cos(pi/4) = sqrt(2)/2 in Q(zeta_8)", cospi("1/4")),
    ("sin_third", "sin(pi/3) = sqrt(3)/2", sinpi("1/3")),
    ("cos_sixth", "Niven: cos(pi/3) = 1/2 is rational", cospi("1/3")),
    ("cos_seventh", "cos(2 pi / 7): degree 12 in Q(zeta_28)", cospi("2/7")),
    ("sin_ninth", "sin(2 pi / 9)", sinpi("2/9")),
    ("cos_hundredth", "cos(pi / 100): a ring of 200 copies", cospi("1/100")),
    ("ring_point", "r cos(2 pi k / n): a ring position", mul(r("6/5"), cospi("10/12"))),
    ("cos_sq_plus_sin_sq", "an identity in K that is rational: 1",
     add(mul(cospi("2/7"), cospi("2/7")), mul(sinpi("2/7"), sinpi("2/7")))),
    ("pi_times_k", "a pi term with an irrational coefficient", mul(sqrt("2"), PI)),
    ("neg_near_zero", "a small negative value: the sign", add(cospi("1/4"), r("-7072/10000"))),
]

OPS = [
    ("add_rat", "+", r("1/10"), r("2/10")),
    ("sub_k", "-", cospi("1/4"), sqrt("1/2")),
    ("mul_k", "*", sqrt("2"), sqrt("3")),
    ("div_rat", "/", r("3"), r("7")),
    ("div_k", "/", r("1"), add(sqrt("2"), sqrt("3"))),
    ("div_pi_monomial", "/", mul(r("3"), PI), mul(r("2"), PI)),
    ("div_pi_poly_inexact", "/", r("1"), add(r("1"), PI)),
    ("div_pi_below_inexact", "/", r("1"), PI),
    ("mod_rat", "%", r("-7/2"), r("3")),
    ("mod_pi", "%", mul(r("7"), PI), mul(r("2"), PI)),
    ("lt_k", "<", cospi("2/7"), r("5/8")),
    ("eq_identity", "==", add(sqrt("2"), sqrt("3")), ["inv", add(sqrt("3"), ["neg", sqrt("2")])]),
    ("degree_over_ceiling", "*", mul(cospi("2/7"), cospi("2/9")), cospi("2/11")),
]

TRIG = [
    ("zero", r("0")),
    ("eighth_turn", mul(r("1/4"), PI)),
    ("seventh_turn", mul(r("2/7"), PI)),
    ("ring_12", mul(r("2"), PI, r("5/12"))),
    ("deg_30", ["mul", ["mul", r("30"), PI], ["inv", r("180")]]),
    ("negative", mul(r("-3/4"), PI)),
    ("rational_radians", r("3/10")),
    ("pi_poly", add(r("1"), PI)),
]


def rat_chain(name, why, chain):
    return (name, why, chain)


CHAINS = [
    ("translate", "a translation by exact decimals",
     [["translate", r("1/10"), r("-2/5"), r("0")]]),
    ("rot_z_eighth", "rotz(pi/4): the rotation of an exact turn",
     [["rot", "z", ["turns", r("1/8")]]]),
    ("rot_x_seventh", "rotx of a 1/7 turn",
     [["rot", "x", ["turns", r("1/7")]]]),
    ("rot_y_quarter", "roty(pi/2): cos 0 and sin 1 exactly, no 6e-17",
     [["rot", "y", ["turns", r("1/4")]]]),
    ("scale", "a non-uniform scale", [["scale", r("2"), r("1/3"), r("-1")]]),
    ("axis_angle", "rotate 1/6 turn about (1, 1, 0): the axis norm sqrt 2",
     [["axis_angle", r("1"), r("1"), r("0"), ["turns", r("1/6")]]]),
    ("ring_frame", "a ring copy: translate(r cos, r sin, 0) then rotz",
     [["translate", mul(r("6/5"), cospi("10/12")), mul(r("6/5"), sinpi("10/12")), r("0")],
      ["rot", "z", ["turns", r("5/12")]]]),
    ("reflect", "a mirror H = I - 2nn^T/(n.n) for n = (1, 1, 0), as `mat`",
     [["mat", r("0"), r("-1"), r("0"), r("0"), r("-1"), r("0"), r("0"), r("0"),
       r("0"), r("0"), r("1"), r("0")]]),
    ("pivot", "rotate about a pivot: T(p) R T(-p)",
     [["translate", r("1/2"), r("0"), r("0")], ["rot", "z", ["turns", r("1/3")]],
      ["translate", r("-1/2"), r("0"), r("0")]]),
    ("deep", "a chain of four factors, the product lowered once",
     [["rot", "z", ["turns", r("1/7")]], ["rot", "x", ["turns", r("1/9")]],
      ["translate", r("1/10"), r("1/5"), r("3/10")], ["scale", r("3/2"), r("3/2"), r("3/2")]]),
]


# Ruling Q14: equal values computed in different fields write ONE canonical
# form. Each group lists expressions of one value.
EQUAL_BYTES = [
    ("sqrt2", "sqrt 2 from a radicand and from cos(pi/4) in Q(zeta_8)",
     [sqrt("2"), mul(r("2"), cospi("1/4")), add(cospi("1/4"), sinpi("1/4"))]),
    ("sqrt5", "sqrt 5 from a radicand and from cos(2 pi / 5) in Q(zeta_20)",
     [sqrt("5"), add(mul(r("4"), cospi("2/5")), r("1"))]),
    ("half_sqrt3", "sqrt(3)/2 as a radicand, as sin(pi/3) and as cos(pi/6)",
     [mul(r("1/2"), sqrt("3")), sinpi("1/3"), cospi("1/6")]),
    ("sqrt6", "sqrt 6 as one radicand, as sqrt 2 sqrt 3, and from two cyclotomic fields",
     [sqrt("6"), mul(sqrt("2"), sqrt("3")), mul(mul(r("2"), cospi("1/4")), mul(r("2"), cospi("1/6")))]),
    ("phi", "the golden ratio from sqrt 5 and as 2 cos(pi/5)",
     [mul(add(r("1"), sqrt("5")), r("1/2")), mul(r("2"), cospi("1/5"))]),
    ("pi_sqrt2", "a pi term whose coefficient is reduced",
     [mul(sqrt("2"), PI), mul(mul(r("2"), cospi("1/4")), PI)]),
]

# Ruling Q13: a node outside the closed set is refused (an INEXACT value is a
# bare JSON number, never a node).
REFUSED = [
    ("inexact_node", "the `inexact` node left the set (Q13)", ["inexact", 0.5]),
    ("unknown_node", "an unknown node", ["exp", r("1")]),
]


def _hex(f):
    return float.hex(float(f))


def _value_case(name, why, expr):
    e = N.from_wire(expr)
    return {"name": name, "why": why, "expr": expr, "canon": N.to_wire(e),
            "f64": _hex(e), "sign": e.sign(), "floor": str(e.__floor__()),
            "round": str(round(e)), "degree": e.degree()}


def _op_case(name, op, a, b):
    x, y = N.from_wire(a), N.from_wire(b)
    if op == "+":
        z = x + y
    elif op == "-":
        z = x - y
    elif op == "*":
        z = x * y
    elif op == "/":
        z = x / y
    elif op == "%":
        z = x % y
    elif op == "<":
        z = N.Exact.rat(1 if x < y else 0)
    elif op == "==":
        z = N.Exact.rat(1 if x == y else 0)
    else:
        raise ValueError(op)
    out = {"name": name, "op": op, "a": a, "b": b}
    if type(z) is N.Exact:
        out["canon"] = N.to_wire(z)
    else:
        out["canon"] = "inexact"
    out["f64"] = _hex(z)
    return out


def _trig_case(name, expr):
    e = N.from_wire(expr)
    out = {"name": name, "angle": expr}
    for fn in ("cos", "sin"):
        v = getattr(N, fn)(e)
        out[fn] = N.to_wire(v) if type(v) is N.Exact else "inexact"
        out[fn + "_f64"] = _hex(v)
    t = N.turns_of(e)
    out["turns"] = None if t is None else N.rat_node(t)
    return out


def _chain_case(name, why, chain):
    from aitna import ir as IR
    m = IR._mat_from_chain(chain)
    return {"name": name, "why": why, "chain": chain, "m": [_hex(v) for v in m.m],
            "canon": [N.factor_wire(f) for f in m.ops]}


def _equal_case(name, why, exprs):
    canons = [N.to_wire(N.from_wire(e)) for e in exprs]
    assert all(c == canons[0] for c in canons), (name, canons)
    return {"name": name, "why": why, "exprs": exprs, "canon": canons[0]}


def build():
    with ir6.forced(True):
        return {
            "_": "Parity fixture of the exact value layer (B-ZFIGHT Part 2). "
                 "Generated by grammar_freeze/gen_exact_lowering.py; graded by "
                 "aitna/test_exactnum.py and rust/aitna-core/tests/exactnum_parity.rs.",
            "constants": {"DEGREE_CEILING": N.DEGREE_CEILING},
            "values": [_value_case(*v) for v in VALUES],
            "ops": [_op_case(*o) for o in OPS],
            "trig": [_trig_case(*t) for t in TRIG],
            "chains": [_chain_case(*c) for c in CHAINS],
            "equal_bytes": [_equal_case(*c) for c in EQUAL_BYTES],
            "refused": [{"name": n, "why": w, "expr": e} for n, w, e in REFUSED],
        }


def main():
    data = build()
    text = json.dumps(data, indent=1, sort_keys=True) + "\n"
    old = open(OUT).read() if os.path.exists(OUT) else None
    if "--update" in sys.argv:
        open(OUT, "w").write(text)
        print(f"wrote {OUT}")
        return 0
    if old == text:
        print("exact_lowering_cases.json is current")
        return 0
    print("exact_lowering_cases.json would change (run with --update)")
    return 1


if __name__ == "__main__":
    sys.exit(main())
