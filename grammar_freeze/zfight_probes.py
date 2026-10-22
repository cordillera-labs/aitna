#!/usr/bin/env python3
"""
zfight_probes — the `B-ZFIGHT` verdicts of twelve reduced probes, graded against
the EXACT TRUTH of each probe instead of against the other kernel.

WHY THIS EXISTS. `geo_review_equiv` grades the Rust review against the Blender
goldens. When the two disagree, that gate cannot say which side is wrong. With
the IR 6.0 switch ON the exact value layer exposed ten such disagreements, and
the measurement in the plan (`agent-plans/2026-10-19-zfight-visibility-
precision.md`, section J.7) shows the reference is wrong in some and the port is
wrong in others. This instrument records what is TRUE for each probe, from the
denotation, and then grades three sides against it (two after the 6.0 release, see RELEASED):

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

# THE ONE PLACE THE 6.0 RELEASE COMMIT EDITS. While the IR 6.0 switch exists the
# Rust review runs twice: `off` (the 5.x path, `AITNA_IR6` unset) and `on`
# (`AITNA_IR6=1`). The release commit deletes the switch, so the Rust review has
# ONE path, which is the `on` path. Set RELEASED = True in that commit. The `off`
# column then disappears: it is not run, its entries are not read, and the rows
# whose only wrong side was `off` (`twin_cylinders`, `cleat_flush_rail`) pass
# with no other edit. The release commit must also delete every `off` entry
# below, and `check()` refuses a RELEASED run that still carries one.
RELEASED = False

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
MIXED_PRECISION = (
    "a part that meets the boolean kernel is stored in float32 and a plain part in "
    "float64, so one exact plane (z = 3/100) holds the two float values 0.03 and "
    "0.029999999329447746. The Rust review keys two planes. The reference stores "
    "every part in float32 and keys one."
)
PART3_BOOL = ("Part 3: a boolean result face inherits the plane of its input face, "
              "and the review compares exact plane VALUES, not stored floats")
PART3_FACET = ("Part 3 with a widened scope (section J.7): the facet of a "
               "tessellated curved prim needs an exact plane in the cyclotomic "
               "field of its segment count, and a turn composes with it")
CHART_NOISE = (
    "the layout frames of `grid ... on surface` come from a chart, which the exact "
    "value layer lowers to floats (Q12). The four studs of a pole are one solid "
    "four times, but their frames differ in the last place, and the -z pole keeps "
    "only 1 of its 6 coincident pairs."
)
PART3_CHART = ("an exact charted frame (DEFERRED, \"An exact frame for `@ (u, v)` "
               "on a prim face\"), then Part 3; Part 3 alone does not reach it")
THIRD_PART = (
    "the two bottoms lie on a slab, a THIRD part, which covers them. The "
    "exposure test reads the two parts only, so the point below the faces counts "
    "as air."
)
PART02 = "Part 0.2 / Q11: the exposure test (plan section J.7, input 2)"
FRAGILE = (
    "Rust is silent here by the vertex rounding of section J.7 row 9: the pin cap "
    "is z = -0.10999999999999999 and the floor z = -0.11. An exact vertex lowering "
    "would make Rust fire as well, and then its entry belongs in the false "
    "positive list."
)
BEVEL_GROUP = (
    "the Rust realizer leaves the bottom flat of one leaf of the ring group out "
    "to r = 0.46, where a bevelled flat reaches 0.4545 (24 vertices on z = 0 at "
    "r = 0.46 for one of the six leaves). The faces then overlap the rim over a "
    "sliver of 0.00012. This is a geometry difference between the realizers, not "
    "a plane question."
)
BEVEL_EXIT = ("a mesh_equiv fix of the realizer, not a Part: the bevelled flat of "
              "a leaf in a ring group must stay inside r = 0.4545")


def _pairs(*groups):
    return sorted(sorted([f"grid_studs__{a}__stud", f"grid_studs__{b}__stud"])
                  for g in groups for i, a in enumerate(g) for b in g[i + 1:])


POLE_PAIRS = _pairs((0, 1, 2, 3), (8, 9, 10, 11))
POLE_RUST = sorted(_pairs((0, 1, 2, 3)) + _pairs((9, 11)))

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
    "mixed_precision_tops": {
        "truth": [["plate", "ring"]],
        "ref": None,
        "off": {"class": "FN", "observed": [], "cause": MIXED_PRECISION,
                "exit": PART3_BOOL},
        "on": {"class": "FN", "observed": [], "cause": MIXED_PRECISION,
               "exit": PART3_BOOL},
    },
    "quarter_turn_studs": {
        "truth": [["turned", "upright"]],
        "ref": None,
        "off": None,
        "on": {
            "class": "FN", "observed": [],
            "cause": "the facet vertices of a 32-gon are float `cos` and `sin`; a "
                     "quarter turn maps vertex k to vertex k - 8 only up to the "
                     "last place, so the facet planes of the two cylinders differ "
                     "by 7e-18. The 5.x path fires on this probe by chance.",
            "exit": PART3_FACET,
        },
    },
    "pole_studs": {
        "truth": POLE_PAIRS,
        "ref": None,
        "off": {"class": "FN", "observed": POLE_RUST, "cause": CHART_NOISE,
                "exit": PART3_CHART},
        "on": {"class": "FN", "observed": POLE_RUST, "cause": CHART_NOISE,
               "exit": PART3_CHART},
    },
    "covered_bottoms": {
        "truth": [],
        "ref": {"class": "FP", "observed": [["low", "tall"]], "cause": THIRD_PART,
                "exit": PART02},
        "off": {"class": "FP", "observed": [["low", "tall"]], "cause": THIRD_PART,
                "exit": PART02},
        "on": {"class": "FP", "observed": [["low", "tall"]], "cause": THIRD_PART,
               "exit": PART02},
    },
    "sealed_cavity": {
        "truth": [],
        "ref": {
            "class": "FP", "observed": [["box_shell", "pin"]],
            "cause": "the cap lies on the floor of a SEALED cavity, which no "
                     "viewer sees. The exposure test treats the cavity air as air "
                     "for the two parts, so the reference fires. " + FRAGILE,
            "exit": PART02,
        },
        "off": None,
        "on": None,
    },
    "bevel_leaf_ring": {
        "truth": [],
        "ref": None,
        "off": {"class": "FP", "observed": [["blade_ring", "rim"]],
                "cause": BEVEL_GROUP, "exit": BEVEL_EXIT},
        "on": {"class": "FP", "observed": [["blade_ring", "rim"]],
               "cause": BEVEL_GROUP, "exit": BEVEL_EXIT},
    },
    "welded_slab_stack": {
        "truth": [],
        "ref": {
            "class": "FP", "observed": [["base_static"]],
            "cause": "Blender's union of the welded stack leaves a doubled -Z face "
                     "in z = 0.28 (a seam of the stack). The solid has no such "
                     "face; the within-part rule reads the mesh, not the solid "
                     "(RESEARCH, the `mesh-not-solid` entry).",
            "exit": "the within-part rule of Part 0.2 (it must read the solid, or "
                    "the reference must heal the seam); not Part 3",
        },
        "off": None,
        "on": None,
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
    if not RELEASED:                 # after the release the switch does not exist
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
    sides_run = ("ref", "on") if RELEASED else ("ref", "off", "on")
    for n in names:
        if n not in EXPECT:
            continue
        if RELEASED and EXPECT[n].get("off") is not None:
            bad.append(f"{n} [off]: RELEASED is True, so the `off` column is gone; "
                       f"delete this EXPECT entry")
        grade("ref", n, ref.get(n), bad)
        if not RELEASED:
            grade("off", n, rust_verdict(binary, n, False), bad)
        grade("on", n, rust_verdict(binary, n, True), bad)
    for n in names:
        row = EXPECT.get(n)
        if row:
            sides = " ".join(f"{s}={'ok' if row[s] is None else row[s]['class']}"
                             for s in sides_run)
            print(f"  {n:22s} truth {len(row['truth'])} pair(s)  {sides}")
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
