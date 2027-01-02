"""`bounds(s)` against `rust/aitna-core/tests/bounds.json`, the cases that `tests/bounds.rs` reads too."""
import contextlib
import io
import json
import os
import sys

from . import ir
from .checker import check_text
from .parser_postfreeze import parse

CASES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                     "rust", "aitna-core", "tests", "bounds.json")


def problem(case):
    src = (f"t = shape {{\n  let nut = prism(6, 0.5, 1)\n  let s = {case['shape']}\n"
           f"  part p = bounds({case['shape']})\n  part q = bounds(s)\n}}\n")
    src = case.get("source", src)
    errors = check_text(src).errors
    if "check" in case:
        good = {d.code for d in errors} == {"E-SORT"} and all(case["check"] in d.msg for d in errors)
        return None if good else f"the checker says {[str(d) for d in errors]}"
    if errors:
        return f"the checker refuses it: {errors}"
    # the evaluator leaves out a part that it refuses, and says why on stdout
    said = io.StringIO()
    with contextlib.redirect_stdout(said):
        asset = ir.compile_ir(parse(src)[-1], {}, program=parse(src))
    said = said.getvalue()
    if "says" in case:
        lines = [x for x in said.splitlines() if "skipped" in x]
        missing = [w for w in case["says"] if len(lines) != 2 or any(w not in x for x in lines)]
        return f"{said} does not say {missing}" if missing else None
    if said:
        return said
    for part in (x for x in asset.parts if x.id in ("p", "q")):
        q = part.geo.params
        got, want = [*q["min"], *q["max"]], case["min"] + case["max"]
        if any(abs(a - b) > 1e-12 for a, b in zip(got, want)):
            return f"{got} is not {want}"
    return None


def main():
    cases = json.load(open(CASES, encoding="utf-8"))
    bad = [f"{c['shape']}: {why}" for c in cases if (why := problem(c))]
    print("\n".join(["  FAIL " + b for b in bad] + [f"bounds: {len(cases) - len(bad)} pass, {len(bad)} fail"]))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
