#!/usr/bin/env python3
"""
zfight_probes — the `B-ZFIGHT` verdicts of five reduced probes, graded against
the EXACT TRUTH of each probe instead of against the other kernel.

WHY THIS EXISTS. `geo_review_equiv` grades the Rust review against the Blender
goldens. When the two disagree, that gate cannot say which side is wrong. With
the IR 6.0 switch ON the exact value layer exposed ten such disagreements, and
the measurement in the plan (`agent-plans/2026-10-19-zfight-visibility-
precision.md`, section J.7) shows the reference is wrong in some and the port is
wrong in others. This instrument records what is TRUE for each probe, from the
denotation, and then grades three sides against it:

  ref   the Blender reference, baked into `zfight_probes/reference.json`
  off   the Rust review with `AITNA_IR6` unset (the 5.x path)
  on    the Rust review with `AITNA_IR6=1` (the exact value layer)

THE TRUTH of a probe is the set of part pairs whose faces lie in one exact plane,
face the same way, overlap with positive area, and are visible from outside both
parts. Each probe's `.aitna` header states the exact coordinates that decide it,
as rationals. A coordinate that is exactly equal in the denotation is a fact; the
float stream a kernel emits is not.

STRICT EXPECTED FAILURE. A side that disagrees with the truth carries an entry in
`EXPECT` with the verdict it gives today. The check passes while the side still
gives that wrong verdict. The check FAILS the day the verdict changes, in either
direction: a fixed defect must delete its entry, and a changed wrong verdict must
be understood before it is re-recorded. A correct side carries no entry and must
equal the truth.

    PYTHONPATH=. python3 grammar_freeze/zfight_probes.py --check
    PYTHONPATH=. python3 grammar_freeze/zfight_probes.py --bake-reference  # Blender

`--check` needs a Rust `aitna` binary (`AITNA_RUST_BIN`, else the debug build)
and no Blender. `--bake-reference` rewrites `zfight_probes/reference.json`.
"""
from __future__ import annotations

import argparse
import glob
import json
import os
import subprocess
import sys
import tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROBE_DIR = os.path.join(REPO, "grammar_freeze", "zfight_probes")
REFERENCE_PATH = os.path.join(PROBE_DIR, "reference.json")
BLENDER = os.environ.get("AITNA_BLENDER", "blender")

# The class names are the pin classes of `geo_review_equiv.DIVERGENCE_REASONS`
# where one fits. The `exit` field names the Part of the plan that retires the
# entry. `FN` is a false negative (the review is silent on a real z-fight); `FP`
# is a false positive (the review fires on faces that do not overlap).
VERTEX_ROUNDING = (
    "the realizer applies the lowered matrix to f64 local vertices, so a vertex "
    "is TWO roundings (f64(0.1525) + f64(-0.0125)), not the one rounding of the "
    "exact sum. The review reads a plane exactly from those floats and sees the "
    "last-place noise as geometry."
)
PART3 = ("Part 3 (plane provenance) with the exact vertex lowering of section "
         "J.7; the review then compares the generating plane, not the float "
         "stream")

# probe -> {"truth": pairs, "ref"/"off"/"on": None | {class, observed, cause, exit}}
EXPECT: dict[str, dict] = {
    "flush_spindle_wheel": {
        "truth": [["spindle", "wheel"]],
        "ref": None,
        "off": {
            "class": "FN", "observed": [],
            "cause": "f64 path noise: `roty(pi / 2)` leaves cos(pi/2) = 6e-17 in "
                     "the matrix, so the wheel face holds two x values one ulp "
                     "apart. The 5.x path; it retires with the 6.0 release.",
            "exit": "the IR 6.0 release (the switch is deleted)",
        },
        "on": {
            "class": "FN", "observed": [],
            "cause": VERTEX_ROUNDING + " The wheel face is x = 0.215 + 0.015 = "
                     "0.22999999999999998 in f64; the shaft cap is x = 0.23.",
            "exit": PART3,
        },
    },
    "shared_edge_rails": {
        "truth": [],
        "ref": None,
        "off": {
            "class": "FP", "observed": [["block", "rail"]],
            "cause": VERTEX_ROUNDING + " The rail face is y = 0.13999999999999999 "
                     "and the block face is y = 0.14, so a sliver of area "
                     "1.4e-17 times the rail length overlaps.",
            "exit": PART3,
        },
        "on": {
            "class": "FP", "observed": [["block", "rail"]],
            "cause": VERTEX_ROUNDING + " The rail face is y = 0.13999999999999999 "
                     "and the block face is y = 0.14.",
            "exit": PART3,
        },
    },
    "cleat_flush_rail": {
        "truth": [["cleat", "rail"]],
        "ref": None,
        "off": {
            "class": "FN", "observed": [],
            "cause": "f64 path noise: the rail face is y = 0.10999999999999999 "
                     "and the turned bar face is y = 0.11000000000000001. The "
                     "5.x path; it retires with the 6.0 release.",
            "exit": "the IR 6.0 release (the switch is deleted)",
        },
        "on": None,
    },
    "twin_cylinders": {
        "truth": [["far", "near"]],
        "ref": None,
        "off": {
            "class": "FN", "observed": [],
            "cause": "f64 path noise: the quarter turn leaves cos(pi/2) = 6e-17 "
                     "in the matrix, so the two side-face planes differ in the "
                     "last place. The 5.x path; it retires with the 6.0 release.",
            "exit": "the IR 6.0 release (the switch is deleted)",
        },
        "on": None,
    },
    "strut_caps": {
        "truth": [["thick", "thin"]],
        "ref": {
            "class": "FN", "observed": [],
            "cause": "witness sensitivity in float32: the box caps hold the "
                     "rotated plane only by coordinate coincidence, and the two "
                     "thicknesses key apart by 3e-7 (RESEARCH, the witness-"
                     "sensitivity entry). The strut frame has no exact form: "
                     "`align_z` takes an `acos`.",
            "exit": PART3,
        },
        "off": None,
        "on": {
            "class": "FN", "observed": [],
            "cause": "the strut frame is INEXACT (`align_z`), so the vertex "
                     "stream carries the f64 noise of the rotation, and the two "
                     "thicknesses fit planes that differ in the last place. The "
                     "5.x path fires on the same pair by chance of that noise.",
            "exit": PART3,
        },
    },
}


def probes() -> list[str]:
    return sorted(os.path.basename(f)[:-len(".aitna")]
                  for f in glob.glob(os.path.join(PROBE_DIR, "*.aitna")))


def rel(name: str) -> str:
    return os.path.join("grammar_freeze", "zfight_probes", name + ".aitna")


def zfight_pairs(advisories) -> list[list[str]]:
    return sorted(sorted(a["parts"]) for a in advisories if a["code"] == "B-ZFIGHT")


def rust_verdict(binary: str, name: str, ir6: bool) -> list[list[str]]:
    env = dict(os.environ)
    env.pop("AITNA_IR6", None)
    if ir6:
        env["AITNA_IR6"] = "1"
    out = subprocess.run([binary, "review", "--json", "--tier=standard", rel(name)],
                         cwd=REPO, capture_output=True, text=True, env=env,
                         check=False, timeout=600)
    pairs: list[list[str]] = []
    for line in out.stdout.splitlines():
        if line.strip():
            pairs += zfight_pairs(json.loads(line).get("advisories", []))
    if out.returncode != 0 and not out.stdout.strip():
        raise SystemExit(f"`aitna review` failed on {name}: {out.stderr[:200]}")
    return sorted(pairs)


def bake_reference() -> int:
    files = [rel(n) for n in probes()]
    with tempfile.TemporaryDirectory(prefix="aitna_zfight_probes_") as tmp:
        out_path = os.path.join(tmp, "out.ndjson")
        open(out_path, "w").close()
        cmd = [BLENDER, "--background", "--factory-startup", "--python",
               os.path.join(REPO, "tools", "dump_review.py"), "--",
               REPO, out_path, "standard", *files]
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False,
                              timeout=1800)
        recs = {}
        with open(out_path) as fh:
            for line in fh:
                if line.strip():
                    r = json.loads(line)
                    recs[r["rel"]] = r
    doc = {}
    for n in probes():
        r = recs.get(rel(n))
        if not r or not r.get("ok"):
            print(f"! no reference record for {n}: "
                  f"{(r or {}).get('error') or proc.stderr[-200:]}", file=sys.stderr)
            return 1
        doc[n] = zfight_pairs(r.get("advisories", []))
    with open(REFERENCE_PATH, "w") as fh:
        fh.write(json.dumps({
            "_": "Blender reference B-ZFIGHT verdicts of the probes. Bake with: "
                 "PYTHONPATH=. python3 grammar_freeze/zfight_probes.py "
                 "--bake-reference (needs Blender).",
            "blender": sorted({recs[rel(n)].get("blender", "?") for n in probes()}),
            "verdicts": doc,
        }, indent=2, sort_keys=True) + "\n")
    print(f"wrote {REFERENCE_PATH}")
    return 0


def grade(side: str, name: str, observed, bad: list[str]) -> None:
    exp = EXPECT[name]
    truth = exp["truth"]
    entry = exp[side]
    if entry is None:
        if observed != truth:
            bad.append(f"{name} [{side}]: gives {observed}, the exact truth is "
                       f"{truth} - a regression")
    else:
        if observed == truth:
            bad.append(f"{name} [{side}]: now gives the TRUE verdict {truth} - the "
                       f"defect is fixed; delete its EXPECT entry")
        elif observed != entry["observed"]:
            bad.append(f"{name} [{side}]: gives {observed}, the recorded wrong "
                       f"verdict is {entry['observed']} (truth {truth}) - "
                       f"understand the change, then re-record")


def check() -> int:
    from grammar_freeze import rust_bin as RB
    binary = RB.resolve()
    if binary is None:
        print("no Rust `aitna` binary (build it: cd rust && cargo build)", file=sys.stderr)
        return 2
    RB.assert_fresh(binary, "zfight_probes")
    with open(REFERENCE_PATH) as fh:
        ref = json.load(fh)["verdicts"]
    bad: list[str] = []
    names = probes()
    if set(names) != set(EXPECT):
        bad.append(f"probe files {names} and EXPECT {sorted(EXPECT)} differ")
    for n in names:
        if n not in EXPECT:
            continue
        grade("ref", n, ref.get(n), bad)
        grade("off", n, rust_verdict(binary, n, False), bad)
        grade("on", n, rust_verdict(binary, n, True), bad)
    for n in names:
        row = EXPECT.get(n)
        if row:
            sides = " ".join(f"{s}={'ok' if row[s] is None else row[s]['class']}"
                             for s in ("ref", "off", "on"))
            print(f"  {n:22s} truth {row['truth']}  {sides}")
    if bad:
        print("zfight_probes FAILED:", file=sys.stderr)
        for b in bad:
            print("  * " + b, file=sys.stderr)
        return 1
    print("zfight_probes: every side holds its recorded verdict")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[1])
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--bake-reference", action="store_true")
    a = ap.parse_args()
    if a.bake_reference:
        return bake_reference()
    return check()


if __name__ == "__main__":
    sys.exit(main())
