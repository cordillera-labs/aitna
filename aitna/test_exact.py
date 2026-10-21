"""The exact comparison API — Python side of the parity fixture.

`aitna/exact.py` (with `aitna/exact_field.py` and `aitna/exact_real.py`) and
`rust/aitna-core/src/exact.rs` (with `exact_field.rs` and `exact_real.rs`) must
answer IDENTICALLY on identical inputs: the same state, sign, tier, reason,
proof, field degree and node count, and the same integer `A` from the numeric
step. `grammar_freeze/exact_cases.json` is the contract;
`rust/aitna-core/tests/exact_parity.rs` grades the Rust kernel on it.

This suite also checks the engine's own contract, `|approx(k) - x 2^k| < 1`,
by self-consistency against a read 96 bits finer, on a spread of values.

Run:  python3 -m aitna.test_exact
"""
from __future__ import annotations

import json
import os
import sys
from fractions import Fraction

from . import exact as X
from . import exact_field as KF
from . import exact_real as R

CASES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                     "grammar_freeze", "exact_cases.json")


def _got(c):
    defs = c.get("defs")
    try:
        o = X.compare(X.from_json(c["a"], defs), X.from_json(c["b"], defs))
    except X.ExactError:
        return {"error": True}
    d = o.as_dict()
    if d["approx"] is not None:
        k, A = d["approx"]
        d["approx"] = [k, str(A)]
    return d


def _engine_values():
    """(name, factory): each factory builds a FRESH tree, so a read is not
    served from the cache of an earlier, finer read."""
    q = lambda s: R.Rat(Fraction(s))   # noqa: E731
    yield "pi", lambda: R.PI
    yield "ln2", lambda: R.LN2
    for s in ("3/10", "-5/2", "10", "1/1000000000", "123456789/1000"):
        yield f"cos {s}", lambda s=s: R.Cos(q(s))
        yield f"sin {s}", lambda s=s: R.Sin(q(s))
    for s in ("3/10", "-5/2", "10", "-30"):
        yield f"exp {s}", lambda s=s: R.Exp(q(s))
    for s in ("3/10", "5/2", "1/1000000", "1000000"):
        yield f"ln {s}", lambda s=s: R.Ln(q(s))
    for y, x in (("1", "1"), ("1", "-1"), ("-1", "-1"), ("3", "1/2"), ("0", "-1")):
        yield f"atan2 {y} {x}", lambda y=y, x=x: R.Atan2(q(y), q(x))
    yield "sqrt 2", lambda: R.Sqrt(q(2))
    yield "inv 3", lambda: R.Inv(q(3))
    yield "k leaf", lambda: KF.cospi_sinpi(Fraction(1, 7), False).to_cr()
    yield "nested", lambda: R.Mul(R.Exp(R.Sin(q("1/3"))), R.Inv(R.Add(q(2), R.Cos(q(5)))))


def _depth():
    d, f = 0, sys._getframe()
    while f is not None:
        d, f = d + 1, f.f_back
    return d


class _low_limit:
    """Allow only 60 frames of recursion below the caller."""

    def __enter__(self):
        self.old = sys.getrecursionlimit()
        sys.setrecursionlimit(_depth() + 60)

    def __exit__(self, *exc):
        sys.setrecursionlimit(self.old)
        return False


def _small_stack():
    """The deepest tree under the cap (`cos(3/10)` under 1021 `neg`s, 1024
    nodes) must pass with only 60 frames of recursion left: no walk recurses
    once per tree level (the Rust twin runs it on a 64 KB thread). The
    fixture's cases, `node_cap_deep` among them, run under the same limit in
    `main`."""
    defs = {"e0": ["cos", ["rat", "3/10"]]}
    for i in range(1021):
        defs[f"e{i + 1}"] = ["neg", f"#e{i}"]
    try:
        with _low_limit():
            o = X.compare(X.from_json("#e1021", defs), X.rat(0))
    except RecursionError:
        print("  FAIL  a walk recursed once per tree level")
        return 1
    if (o.nodes, o.state, o.sign) != (X.NODE_CAP, X.APART, -1):
        print(f"  FAIL  small stack: {o}")
        return 1
    print("  ok    the deepest trees under the cap need no recursion")
    return 0


def main(argv=None):
    fails = 0
    with open(CASES) as fh:
        doc = json.load(fh)
    want_consts = {"P_BITS": X.P_BITS, "DEGREE_CEILING": X.DEGREE_CEILING,
                   "NODE_CAP": X.NODE_CAP, "EVAL_BITS": X.EVAL_BITS,
                   "PRE_BITS": X.PRE_BITS, "SYM_TERM_CAP": X.SYM_TERM_CAP}
    if doc["constants"] != want_consts:
        print(f"  FAIL  constants {doc['constants']} != {want_consts}")
        fails += 1
    for c in doc["cases"]:
        try:
            with _low_limit():
                got = _got(c)
        except RecursionError:
            got = "RecursionError: a walk recursed once per tree level"
        if got != c["expect"]:
            fails += 1
            print(f"  FAIL  {c['name']}: {got} != {c['expect']}")
        else:
            print(f"  ok    {c['name']}")
    # the engine's contract, by self-consistency: A_k and A_(k+96) / 2^96
    for name, make in _engine_values():
        for k in (0, 64, 128, 200):
            # the coarse read is within 1 of x 2^k, the shifted fine read
            # within 1/2 + 2^-96: they differ by at most 1
            coarse = R.shr_round(make().approx(k + 96), 96)
            a = make().approx(k)
            if abs(a - coarse) > 1:
                fails += 1
                print(f"  FAIL  engine {name} at k={k}: {a} vs {coarse}")
    print(f"  ok    engine contract on {sum(1 for _ in _engine_values())} values")
    fails += _small_stack()
    print("PASS" if not fails else f"FAIL ({fails})")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
