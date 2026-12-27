"""Byte-exact transcendental gate — the PYTHON side of ruling Q-e.

`aitna/fmath.py` is a pure-Python port of the Rust `libm` crate's algorithms.
This suite proves the port reproduces the crate BIT FOR BIT on every case in
`aitna/golden/fmath_golden.json`.

The golden is minted by the Rust side (`rust/aitna-core/tests/fmath_golden.rs`,
`REGOLD=1 cargo test -p aitna-core --test fmath_golden`), because the crate is
the normative algorithm. Python never regolds it. A failure here means the
Python port drifted; fix the port, never the golden.

The comparison is on the 64-bit pattern, never on floats with a tolerance. A
tolerance would hide exactly the last-bit drift this gate exists to catch.

The suite also refuses a golden whose cases fall below the committed sweep, so a
truncated file cannot pass by testing nothing.

    python3 -m aitna.test_fmath
"""
from __future__ import annotations

import json
import os
import struct
import sys

from . import fmath

HERE = os.path.dirname(os.path.abspath(__file__))
GOLDEN = os.path.join(HERE, "golden", "fmath_golden.json")
MIN_CASES = 1000

FNS = {
    "sin": fmath.sin,
    "cos": fmath.cos,
    "tan": fmath.tan,
    "asin": fmath.asin,
    "acos": fmath.acos,
    "atan": fmath.atan,
    "atan2": fmath.atan2,
    "sinpi": fmath.sinpi,
    "cospi": fmath.cospi,
}


def _bits(x: float) -> str:
    """The IEEE-754 binary64 bit pattern of `x` as 16 hex digits."""
    return "%016x" % struct.unpack("<Q", struct.pack("<d", x))[0]


def _from_hex(s: str) -> float:
    return struct.unpack("<d", struct.pack("<Q", int(s, 16)))[0]


def main(argv=None) -> int:
    doc = json.load(open(GOLDEN))
    cases = doc["cases"]
    fails = []
    if len(cases) < MIN_CASES:
        fails.append(f"golden holds {len(cases)} cases, below the committed "
                     f"sweep of {MIN_CASES} — a truncated golden tests nothing")

    for c in cases:
        fn = FNS.get(c["fn"])
        if fn is None:
            fails.append(f"golden names an unknown function `{c['fn']}`")
            continue
        args = [_from_hex(h) for h in c["args"]]
        got = fn(*args)
        want = c["want"]
        if _bits(got) == want:
            continue
        # A NaN result carries a payload no port must reproduce; only its
        # NaN-ness is the contract.
        if got != got and _from_hex(want) != _from_hex(want):
            continue
        fails.append(f"{c['fn']}({', '.join(c['args'])}) [{c.get('why', '')}] = "
                     f"{_bits(got)}, golden {want}")

    print(f"fmath: {len(cases) - len(fails)}/{len(cases)} byte-exact against "
          f"libm {doc['libm_version']}")
    for f in fails[:20]:
        print(f"  FAIL  {f}")
    if len(fails) > 20:
        print(f"  … and {len(fails) - 20} more")
    return 1 if fails else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
