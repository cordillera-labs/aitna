#!/usr/bin/env python3
"""Compare the IR-WIRE differential on PR head vs the same runner's main branch.

This does *not* change or re-pin the strict 418-PASS historical baseline.
It gates release packaging against NEW Python↔Rust mismatches relative to the
main branch evaluated on the identical machine and toolchain. Both runs retain
their original exit/report semantics. Fail closed on malformed output.
"""
import re
import sys
from pathlib import Path

FAIL_RE = re.compile(
    r"^  (aitna/\S+::\S+)\r?\n\s+first diff: (.+)$", re.MULTILINE
)
COUNTS = {
    "shapes": r"top-level shapes compiled:\s+(\d+)",
    "pass": r"PASS\s+\(byte-exact\)\s+(\d+)",
    "fail": r"FAIL\s+\(structural mismatch\)\s+(\d+)",
    "skip": r"SKIP\s+\(unported / parse\)\s+(\d+)",
    "ref_fail": r"ref-fail\s+\(reference couldn't\)\s+(\d+)",
    "provenance": r"PROV-ONLY\s+\(provenance only\)\s+(\d+)",
}


def read(path: str):
    data = Path(path).read_text()
    counts = {}
    for key, regex in COUNTS.items():
        match = re.search(regex, data)
        if match is None:
            raise ValueError(f"{path}: absent {key} count; refusing to infer pass")
        counts[key] = int(match.group(1))
    failures = dict(FAIL_RE.findall(data))
    if len(failures) != counts["fail"]:
        raise ValueError(
            f"{path}: FAIL count {counts['fail']} but parsed "
            f"{len(failures)} failures"
        )
    if counts["pass"] + counts["provenance"] + counts["skip"] + counts["fail"] != counts["shapes"]:
        raise ValueError(f"{path}: incomplete differential; refusing to pass")
    if counts["ref_fail"]:
        raise ValueError(f"{path}: Python reference failed {counts['ref_fail']} cases")
    return counts, failures


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: compare_ir_baselines.py <main-report.txt> <head-report.txt>")
    base, failures_before = read(sys.argv[1])
    head, failures_after = read(sys.argv[2])
    # A SHRINKING corpus can hide a mismatch (the shape that held it is gone), so
    # it needs manual review unless main has none to hide: each shape that left
    # was exact there. A GROWING corpus cannot: a new shape that is not exact
    # shows below as a NEW mismatch or as a SKIP rise, and both fail.
    if head["shapes"] < base["shapes"] and (base["fail"] or base["skip"]):
        raise ValueError(
            f"corpus shrank: main {base['shapes']}, head {head['shapes']}, and main "
            f"has {base['fail']} mismatches and {base['skip']} skips; needs manual review"
        )
    left = max(0, base["shapes"] - head["shapes"])
    grew = max(0, head["shapes"] - base["shapes"])
    if grew and head["pass"] + head["provenance"] < base["pass"] + base["provenance"] + grew:
        raise ValueError(
            f"corpus grew by {grew} shapes, but exact or provenance-only results "
            f"rose by only {head['pass'] + head['provenance'] - base['pass'] - base['provenance']}"
        )
    new = sorted(set(failures_after) - set(failures_before))
    changed = sorted(
        x for x in failures_after.keys() & failures_before.keys()
        if failures_after[x] != failures_before[x]
    )
    improved = sorted(set(failures_before) - set(failures_after))
    print(f"Main: {base['pass']}/{base['shapes']} exact, {base['fail']} mismatches")
    print(f"Head: {head['pass']}/{head['shapes']} exact, {head['fail']} mismatches")
    if grew:
        print(f"Corpus grew by {grew} shapes; every new shape is exact")
    print(f"Resolved mismatches: {len(improved)}; new: {len(new)}; changed: {len(changed)}")
    for key in new:
        print(f"NEW {key}: {failures_after[key]}")
    for key in changed:
        print(f"CHANGED {key}: main {failures_before[key]} ; head {failures_after[key]}")
    if new or changed or head["pass"] < base["pass"] - left or head["skip"] > base["skip"]:
        raise ValueError("new or changed IR discrepancies versus same-run main")
    if failures_after:
        print(
            f"WARNING: {len(failures_after)} PREEXISTING cross-language mismatches "
            "remain; see https://github.com/cordillera-labs/aitna/issues/2"
        )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError) as ex:
        sys.exit(f"ERROR: {ex}")
