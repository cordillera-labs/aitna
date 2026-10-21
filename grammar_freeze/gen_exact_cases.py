"""Generate `grammar_freeze/exact_cases.json`, the parity fixture of the exact
comparison API (`aitna/exact.py` and `rust/aitna-core/src/exact.rs`).

The fixture is a CONTRACT, like the other goldens: both kernels must reproduce
each case's outcome, and the numeric step's integer `A`. Regenerate it only
for a reviewed change of the normative rules (`--update`); without the flag
this script prints the cases whose expectation would change, and exits 1 if
any would.

    PYTHONPATH=. python3 grammar_freeze/gen_exact_cases.py [--update]

Each case says WHY it is in the fixture. The groups:
  * the algebraic tier: rationals, the corpus's real angles (plan §J.2), the
    radicals of an axis norm, the worst corpus field and the ceiling itself;
  * both sides of the degree ceiling (512): the plan's 1/7, 1/9, 1/11 field
    (degree 720) goes to the constructive tier;
  * the constructive tier: bare radians (`rotz(0.785)`, `3.14`, `6.283`),
    the symbolic step (one symbol, two symbols, opaque atoms), the numeric
    step on both sides of `p = 2^-64`, `exp`, `ln`, `atan2`;
  * UNDECIDED, which an equal pair also reaches when no identity proves it;
  * the node cap (`NODE_CAP`), one tree below it and one above it;
  * a domain error.
"""
from __future__ import annotations

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))

from aitna import exact as X  # noqa: E402

OUT = os.path.join(HERE, "exact_cases.json")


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


def neg(a):
    return ["neg", a]


def cospi(q):
    return ["cospi", r(q)]


def sinpi(q):
    return ["sinpi", r(q)]


PI = ["pi"]
CASES = []


def case(name, why, a, b, defs=None):
    CASES.append({"name": name, "why": why, "a": a, "b": b, **({"defs": defs} if defs else {})})


# ------------------------------------------------------------ algebraic --
case("decal_offset", "the decal of plan §B: 0.04 + 0.01 against 0.1/2",
     add(r("1/25"), r("1/100")), mul(r("1/10"), r("1/2")))
case("point_one_plus_point_two", "the f64-exactness pin class: 0.1 + 0.2 = 0.3",
     add(r("1/10"), r("1/5")), r("3/10"))
case("rational_gap_below_p", "the algebraic tier decides APART at any gap, here 1e-30",
     add(r("1/20"), r("1/1000000000000000000000000000000")), r("1/20"))
case("seventh_turn_double_angle", "a 1/7 turn (N = 28): cos(2a) = 2 cos(a)^2 - 1",
     cospi("4/7"), add(mul(r(2), cospi("2/7"), cospi("2/7")), r(-1)))
case("seventh_roots_sum", "radial count 7: the cosines of the 7 copies sum to 0",
     add(*[cospi(f"{2 * k}/7") for k in range(7)]), r(0))
case("deg35_pythagoras", "deg(35) is a 7/72 turn (N = 72): cos^2 + sin^2 = 1",
     add(mul(cospi("7/18"), cospi("7/18")), mul(sinpi("7/18"), sinpi("7/18"))), r(1))
case("tau_065_turn", "tau*0.65 is a 13/20 turn: cos(13/10 pi) = -cos(3/10 pi)",
     cospi("13/10"), neg(cospi("3/10")))
case("ninth_eleventh", "1/9 and 1/11 turns together (N = 396, degree 120)",
     mul(cospi("2/9"), cospi("2/11")),
     mul(r("1/2"), add(cospi("40/99"), cospi("4/99"))))
case("worst_corpus_field", "the worst corpus field of §J.2 (N = 800, degree 320)",
     mul(cospi("1/400"), cospi("1/400")), mul(r("1/2"), add(r(1), cospi("1/200"))))
case("ceiling_exactly", "degree 512 (N = 1024) is inside the ceiling: algebraic",
     mul(cospi("1/512"), cospi("1/512")), mul(r("1/2"), add(r(1), cospi("1/256"))))
case("axis_norm_sqrt3", "a (1,1,1) axis: x / |a| * |a| = x with |a| = sqrt 3",
     mul(r("7/10"), ["inv", ["sqrt", r(3)]], ["sqrt", r(3)]), r("7/10"))
case("sqrt2_cyclotomic_vs_tower", "sqrt(1/2) in the tower against cos(pi/4) in N = 8",
     ["sqrt", r("1/2")], cospi("1/4"))
case("gauss_sqrt5", "sqrt 5 = 4 cos(2 pi/5) + 1, a covered prime (Gauss sum)",
     ["sqrt", r(5)], add(mul(r(4), cospi("2/5")), r(1)))
case("sqrt_negative", "sqrt(-3)^2 = -3: i is in the field (N = 4)",
     mul(["sqrt", r(-3)], ["sqrt", r(-3)]), r(-3))
case("inverse_in_tower", "1/x * x = 1 for x = sqrt 2 + sqrt 3 + cos(2 pi/7) (degree 48)",
     mul(["inv", "#x"], "#x"), r(1),
     defs={"x": add(["sqrt", r(2)], ["sqrt", r(3)], cospi("2/7"))})
case("algebraic_sign_negative", "the sign of a tiny algebraic difference: cos(pi/7) vs a 16-digit decimal",
     cospi("1/7"), r("9009688679024192/10000000000000000"))
case("algebraic_sign_positive", "the same, from below",
     cospi("1/7"), r("9009688679024191/10000000000000000"))

# ---------------------------------------------------------- the ceiling --
case("above_ceiling_equal", "the 1/7, 1/9, 1/11 field (degree 720) in two sum orders: "
     "the constructive tier proves no identity, so an equal pair is UNDECIDED",
     add(cospi("2/7"), cospi("2/9"), cospi("2/11")),
     add(cospi("2/11"), cospi("2/9"), cospi("2/7")))
case("above_ceiling_apart", "degree 720 with a 1e-10 gap: APART from the constructive tier",
     add(cospi("2/7"), cospi("2/9"), cospi("2/11")),
     add(cospi("2/11"), cospi("2/9"), cospi("2/7"), r("1/10000000000")))
case("above_ceiling_leaf", "a 1/2000 turn leaf (N = 2000, degree 800) is a constructive node",
     cospi("1/1000"), cospi("1/1001"))
case("above_ceiling_same_leaf", "the same leaf twice: one opaque atom, EQUAL by identity",
     cospi("1/1000"), cospi("1/1000"))

# ------------------------------------------------------- constructive --
case("hazard_pad_tile", "rotz 0.785 against pi/4 (plan §J.2): bare radians",
     ["cos", r("157/200")], cospi("1/4"))
case("service_bot_314", "3.14 against pi: sin(3.14) > 0",
     ["sin", r("157/50")], r(0))
case("radar_sentry_6283", "6.283 against 2 pi: cos(6.283) < 1",
     ["cos", r("6283/1000")], r(1))
case("bare_radian_pythagoras", "cos(0.3)^2 + sin(0.3)^2 = 1 by the w = e^(i/L) identity",
     add(mul(["cos", r("3/10")], ["cos", r("3/10")]), mul(["sin", r("3/10")], ["sin", r("3/10")])),
     r(1))
case("bare_radian_shift", "cos(r + pi/2) = -sin r: a radian plus a rational multiple of pi",
     ["cos", add(r("3/10"), mul(r("1/2"), PI))], neg(["sin", r("3/10")]))
case("bare_radians_two_denominators", "cos(0.3) cos(1/7) - sin(0.3) sin(1/7) = cos(0.3 + 1/7)",
     add(mul(["cos", r("3/10")], ["cos", r("1/7")]), neg(mul(["sin", r("3/10")], ["sin", r("1/7")]))),
     ["cos", r("31/70")])
case("pi_polynomial", "2 pi r against pi r + pi r, one symbol pi",
     mul(r(2), PI, r("9/20")), add(mul(PI, r("9/20")), mul(PI, r("9/20"))))
case("two_symbols_formal", "pi and w together: a formal identity still proves EQUAL",
     mul(PI, ["cos", r("3/10")]), mul(["cos", r("3/10")], PI))
case("opaque_atoms", "exp(1/3) ln 2 + ln 2 exp(1/3) = 2 exp(1/3) ln 2: opaque atoms",
     add(mul(["exp", r("1/3")], ["ln", r(2)]), mul(["ln", r(2)], ["exp", r("1/3")])),
     mul(r(2), ["exp", r("1/3")], ["ln", r(2)]))
case("cosh_catenary", "a catenary's cosh(0.5) as (e^x + e^-x)/2 against 1.1276259652",
     mul(r("1/2"), add(["exp", r("1/2")], ["exp", r("-1/2")])), r("11276259652/10000000000"))
case("ln_against_decimal", "ln 10 against 2.302585092994046",
     ["ln", r(10)], r("2302585092994046/1000000000000000"))
case("atan2_tilt", "an atan2-derived tilt against its f64 (solar_tracker style)",
     ["atan2", r("3/5"), r("4/5")], r("6435011087932844/10000000000000000"))
case("atan2_second_quadrant", "atan2(1, -1) = 3 pi/4: equal, but no identity through atan2",
     ["atan2", r(1), r(-1)], mul(r("3/4"), PI))
case("gap_three_p", "a gap of 3p: APART",
     add(["cos", r("3/10")], r("3/18446744073709551616")), ["cos", r("3/10")])
case("gap_half_p", "a gap of p/2: UNDECIDED, the interval [0, 2p]",
     add(["cos", r("3/10")], r("1/36893488147419103232")), ["cos", r("3/10")])
case("gap_negative_three_p", "a gap of -3p: APART with sign -1",
     ["cos", r("3/10")], add(["cos", r("3/10")], r("3/18446744073709551616")))
case("gap_just_above_p", "a gap of p (1 + 2^-9): the coarse read cannot decide, the read "
     "at 128 bits gives APART",
     add(["cos", r("3/10")], r("513/9444732965739290427392")), ["cos", r("3/10")])
case("gap_just_below_p", "a gap of p (1 - 2^-9): the read at 128 bits gives UNDECIDED",
     add(["cos", r("3/10")], r("511/9444732965739290427392")), ["cos", r("3/10")])
case("gap_coarse_read", "a gap of 2^-40: the coarse read at 72 bits decides",
     add(["sin", r("1/7")], r("1/1099511627776")), ["sin", r("1/7")])
case("radicand_unfactored", "an unfactorable radicand stays a sqrt node: x^2 = x^2 is "
     "a formal identity",
     mul(["sqrt", r("12345678910111213141516171819")], ["sqrt", r("12345678910111213141516171819")]),
     mul(["sqrt", r("12345678910111213141516171819")], ["sqrt", r("12345678910111213141516171819")]))
case("radicand_unfactored_square", "sqrt(x)^2 against x for that radicand: no identity, UNDECIDED",
     mul(["sqrt", r("12345678910111213141516171819")], ["sqrt", r("12345678910111213141516171819")]),
     r("12345678910111213141516171819"))
case("nonrational_argument", "sqrt(sqrt 2)^2 against sqrt 2: an irrational radicand",
     mul(["sqrt", ["sqrt", r(2)]], ["sqrt", ["sqrt", r(2)]]), ["sqrt", r(2)])
case("nested_trig", "cos nested 12 deep (hyperreal 0.13.0 does not terminate from 5 deep; plan §J.5)",
     "#c12", r(0),
     defs={**{"c0": r("3/10")}, **{f"c{i + 1}": ["cos", add(f"#c{i}", r("1/7"))] for i in range(12)}})

# ----------------------------------------------------------- node cap --
_chain = {"d0": ["cos", r("3/10")]}
for i in range(9):
    _chain[f"d{i + 1}"] = ["mul", f"#d{i}", f"#d{i}"]
case("node_cap_below", "cos(0.3)^256 as a doubling chain: 767 + 1 nodes, under NODE_CAP",
     "#d8", r(0), defs=_chain)
case("node_cap_above", "one more doubling: 1535 + 1 nodes, above NODE_CAP: INEXACT",
     "#d9", r(0), defs=_chain)
_deep = {"e0": r("3/10")}
for i in range(340):
    _deep[f"e{i + 1}"] = ["cos", ["add", f"#e{i}", r("1/7")]]
case("node_cap_deep", "a chain of 340 nested cosines, 1020 nodes after the fold: a deep tree "
     "under NODE_CAP, which both kernels must walk without exhausting a stack",
     "#e340", r(0), defs=_deep)

# --------------------------------------------------------------- error --
case("inverse_of_zero", "1 / (1/3 - 1/3) is outside the domain: an error in both kernels",
     ["inv", add(r("1/3"), r("-1/3"))], r(0))


def expect(c):
    defs = c.get("defs")
    a = X.from_json(c["a"], defs)
    b = X.from_json(c["b"], defs)
    try:
        o = X.compare(a, b)
    except X.ExactError:
        return {"error": True}
    d = o.as_dict()
    if d["approx"] is not None:
        k, A = d["approx"]
        d["approx"] = [k, str(A)]
    return d


def build():
    cases = []
    for c in CASES:
        cases.append({**c, "expect": expect(c)})
    return {
        "about": "Parity fixture of the exact comparison API. Generated by "
                 "grammar_freeze/gen_exact_cases.py; graded by aitna/test_exact.py and "
                 "rust/aitna-core/tests/exact_parity.rs. A contract: regenerate only "
                 "for a reviewed rule change.",
        "constants": {"P_BITS": X.P_BITS, "DEGREE_CEILING": X.DEGREE_CEILING,
                      "NODE_CAP": X.NODE_CAP, "EVAL_BITS": X.EVAL_BITS,
                      "PRE_BITS": X.PRE_BITS, "SYM_TERM_CAP": X.SYM_TERM_CAP},
        "cases": cases,
    }


def main(argv):
    doc = build()
    if "--update" in argv:
        with open(OUT, "w") as fh:
            json.dump(doc, fh, indent=1)
            fh.write("\n")
        print(f"wrote {len(doc['cases'])} cases to {OUT}")
        return 0
    old = {}
    if os.path.exists(OUT):
        with open(OUT) as fh:
            old = {c["name"]: c for c in json.load(fh)["cases"]}
    diff = [c["name"] for c in doc["cases"] if old.get(c["name"], {}).get("expect") != c["expect"]]
    for n in diff:
        print("would change:", n)
    return 1 if diff else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
