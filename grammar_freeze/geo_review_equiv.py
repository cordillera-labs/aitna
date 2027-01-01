#!/usr/bin/env python3
"""
geo_review_equiv — the GEOMETRY REVIEW differential: Blender-baked advisory
goldens vs the Rust review pass.

The build-time review is the last capability the static IDE cannot reach
without Blender (`TODO.md` item 3, `AUTHORING_ISSUES.md` AF-11). Each advisory
is a CLAIM ABOUT A SOLID — "this part built nothing", "this part touches
nothing" — so it must survive a different triangulation. That is exactly
`mesh_equiv`'s premise one tier up: `mesh_equiv` grades METRICS of the solid
rather than its triangles, and this file grades VERDICTS about the solid rather
than the geometry they were read off.

    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py            # the matrix
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --tier animation
    #   the SECOND rung: its own golden tree, its own baseline, six more codes
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --tier mechanism
    #   the THIRD rung: `W-CLASH` over the whole DOF domain box, and nothing else
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --clash-samples 7 --tier animation
    #   needs Blender: both kernels LIVE at another sample count (no golden)
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --verbose  # + every divergence
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --gate     # ratchet, CI contract
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --update-baseline
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --only SUBSTR

    # needs Blender 5.x; writes aitna/golden/geo_review/
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --bake-goldens
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --bake-goldens --changed
    #   bake ONLY the assets whose input hash moved (grammar_freeze/bake_cache.py)
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --seed-cache
    #   record the current input hashes against the EXISTING goldens — a loud
    #   TRUST operation, see bake_cache.py
    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --bake-check

    # grade a candidate that is not the CLI (a wasm dump, say)
    AITNA_REVIEW_EQUIV_RUST_JSON=<file.ndjson> PYTHONPATH=. \
        python3 grammar_freeze/geo_review_equiv.py --verbose


COMMITTED GOLDENS, NOT AN ON-DEMAND BLENDER RUN
-----------------------------------------------
This is `mesh_equiv`'s data flow, deliberately, and not `ir_equiv`'s. `ir_equiv`
runs both implementations on demand because both are pure and cheap. A review
bake is neither: it needs Blender 5.x and tens of minutes of whole-corpus build.
So the Blender side is BAKED ONCE into `aitna/golden/geo_review/<slug>.json` and
committed, and the gate then runs with no Blender at all — which is what lets CI
and a contributor without Blender grade the port. Only `--bake-goldens` needs
Blender.

The Blender side of the bake is `tools/dump_review.py`, which calls the SHIPPED
`render.geo_review`. A rule that moves in `render.py` moves in the next bake; it
cannot drift into a second copy here.


THE UNIT, AND THE VERDICTS
--------------------------
The unit is an ASSET (one corpus file's entry-point shape) reviewed at one TIER.
Per asset the verdict is one of:

  * PASS     — for every PORTED code, the Rust advisory set equals the golden's,
               code for code and PART SET for part set.
  * FAIL     — a ported code fires on one side and not the other, or fires on a
               different part set.
  * SKIP     — the comparison could not be made honestly: the Rust side errored,
               could not realize a part, or realized a DIFFERENT part set. A
               missing advisory on a part the port never built is not evidence.
  * KNOWN    — every divergence the asset shows is in `KNOWN_DIVERGENCES`,
               each with the measured reason it carries; read the table.
               The pin table is PER RUNG (`_KNOWN_AT`) — a code the current
               rung does not grade has no golden row, so a pin on it could
               never fire, and a pin that never fires is a gate failure.
               `known` counts ADVISORIES, `known_asset` counts assets.
  * ref-fail — Blender could not build the asset. Recorded by name, never
               silently dropped (the `ir_equiv` rule).
  * no-shape — the file declares no `shape` (a library module). It denotes no
               form, so there is nothing to review.

`PORTED_CODES` names what is graded. A code the port has not reached is IGNORED
on both sides rather than counted as a failure — the ladder in `TODO.md` is the
work order, and this instrument measures progress along it. Add a code to that
tuple in the same commit that ports it.

`UNGRADED_CODES` names the opposite case: a code the port DOES implement that
the CURRENT tree cannot grade, with the reason. One tree holds ONE tier, so a
code the reference runs only higher up the ladder has no golden row in the lower
tree, and an empty golden set is not evidence of agreement. Such a code stays out
of that tree's `PORTED_CODES` and is listed there instead, so the report says
what it is not measuring. `--tier animation` bakes and grades the second tree,
where those four codes ARE the added verdicts.

`E-DROP` is graded through `golden_advisories`, not through the golden's
`advisories` list. The reference emits it from `aitna/bpy/ide_worker.py` rather
than from `geo_review`, so the golden carries the EVIDENCE (`eval_skips`) and
this file derives the reference's advisory set from it the same way the IDE
does.


WHAT IS COMPARED, AND WHAT IS NOT
----------------------------------
Compared: the set of `(code, sorted part names)` per asset, for the ported codes.
That is the advisory's whole observable claim — which rule fired, about which
parts.

`W-OVERLAP` is one row for each interpenetrating PAIR on both sides, with the depth
as evidence (`pairs` in the golden, `overlap_pairs` in the Rust envelope). The DEPTH
is not graded: the reference probes area-weighted
Blender POLYGONS and the port welded TRIANGLES, so the two numbers agree in
magnitude and not to the last digit. The run reports their spread
(`overlap_depth_logged`, and the ratio band in the matrix) the way it reports the
island count.

NOT compared: the message text (prose for an author, not a verdict) and the
advisory ORDER (a set has none).

Recorded and reported in the matrix, beside the island count: the per-region
COMPONENT COUNT of `W-FINISH-AMBIGUOUS`. The reference counts disjoint faces over
Blender POLYGONS and the port counts them over WELDED TRIANGLES, so the two agree
only when the weld is right. The advisory set alone grades the `> 1` predicate;
this column grades the number itself (`component_diff`), and `component_ungraded`
counts the reference rows whose golden predates the column.

Recorded but not gated per asset, and reported in the matrix: the ISLAND COUNT
of the contact analysis. The reference splits a part into islands by mesh
topology and the port welds by position first (`review.rs` explains why), so the
counts can differ legitimately. They still matter, because passing the island CAP
(600) empties the contact graph and turns every unrelated part into a `W-FLOAT`
— so a cap disagreement is a verdict disagreement and shows up as a FAIL.


SUPPRESSION
-----------
The golden holds the RAW rule: `tools/dump_review.py` asks `geo_review` for the
review with an empty source text, so no `# aitna-ignore` directive applies, and
records each advisory's suppression verdict beside it. The Rust review sends the
rows that a directive covers in its own field, `silenced`. So the differential grades
the raw rule on both sides, and then the suppressed subset by itself.
"""
from __future__ import annotations

import argparse
import glob
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if REPO not in sys.path:
    sys.path.insert(0, REPO)
from grammar_freeze import corpus                        # noqa: E402

TARGET_GLOBS = ("aitna/eval/programs/**/*.aitna", "aitna/gallery/**/*.aitna")

# ============================================================ the two rungs ==
# One golden TREE per graded rung, and one baseline per tree. `standard` is
# `render.py`'s default and the rung an IDE build runs; `animation` adds the four
# codes the reference only runs from that rung up.
#
# WHY A SECOND TREE, not one record carrying every tier. The bake, the index, the
# input-hash cache and the baseline ratchet are all per-record already, and a
# tier is exactly a whole-corpus bake of one review. A second tree therefore
# needs no new mechanism: `--tier animation` re-points four constants and every
# path below — bake, `--changed`, `--seed-cache`, `--gate` — works unchanged, and
# the `standard` tree keeps grading the standard rung's own verdicts (`W-SEAT`
# asks only the ANIMATED hinges there, so the two rungs are different questions,
# not a subset). One merged record would instead have made every consumer read a
# tier key it does not have today.
#
# `mechanism` asks `W-CLASH` a third question: the poses of the whole DOF domain
# box, at surface tolerance. Every other code answers there as it does at
# `animation`, so this tree grades and holds `W-CLASH` and its twin for a pose that nobody promised, `I-REACH`.
TIERS = ("standard", "animation", "mechanism")
# The samples of the DOF box in BOTH kernels here. The counts are parameters of the contract, so
# the agreement at 16 is the agreement at the default of 64, and Blender reads each pose slowly.
BOX_SAMPLES = 16
# The port also SEARCHES for a contact of each pair (`clash/seek.rs`). The reference does not, so the
# comparison is on the poses that both have.
NO_SEARCH = 0
os.environ.setdefault("AITNA_CLASH_SAMPLES", f"12,{BOX_SAMPLES}")

# The codes the port implements at the standard rung. Grow it in the commit that
# ports the code — never to make a red run green.
STANDARD_CODES = ("W-EMPTY", "W-FLOAT", "W-ZFIGHT", "I-SEAT-APPROX", "W-LOFT-CROSS", "W-RAIL-SCALE", "W-SEAT",
                  "W-CUT-WIDE", "W-CUT-NARROW", "W-CUT-MISS", "I-SWEEP-MERGE", "W-GRAIN-ACROSS",
                  "E-DROP", "W-FINISH-EMPTY", "W-FINISH-AMBIGUOUS", "I-CARRY", "W-IGNORE")

# What the animation rung ADDS. The reference runs these six from `animation`
# up, so only the animation tree can grade them.
ANIMATION_CODES = ("I-LOOSE", "I-SEAM", "I-HIDDEN", "W-OVERLAP", "W-CLASH",
                   "W-DETACH", "W-LEAN")

# The port has every code of the reference. This map names a code that the port
# implements and that the tree of one rung cannot grade.
_UNGRADED_AT = {
    "standard": {c: "the reference runs it at the `animation` rung only; this "
                    "tree is baked at `standard` — grade it with `--tier "
                    "animation`"
                 for c in ANIMATION_CODES},
    "animation": {},
    "mechanism": {c: "the `animation` tree grades it; the rule asks the same "
                     "question at both rungs"
                  for c in STANDARD_CODES + ANIMATION_CODES if c != "W-CLASH"},
}
for _tier in _UNGRADED_AT.values():
    for _code in ("W-SELF-CROSS", "I-SELF-CROSS"):
        _tier[_code] = ("a fact of the Rust kernel: its own boolean output crosses "
                        "itself; the reference has no twin of the rule")
    _tier["W-FRAME-JUMP"] = ("the rule compiles the program up to some hundred times, so "
                             "only the Rust kernel has it; `review/jump.rs` holds its tests")
    _tier["I-BEND-LONG"] = "a note on the source of a `bend`: only the Rust kernel has a review of it"

# Set by `configure_tier` — the module default is the standard rung.
TIER = "standard"
GOLDEN_DIR = corpus.golden_dir(os.path.join(REPO, "aitna", "golden", "geo_review"))
INDEX_PATH = os.path.join(GOLDEN_DIR, "index.json")
BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "geo_review_baseline.json")
CLASH_PINS_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                               "clash_divergences.json")
PORTED_CODES = STANDARD_CODES


def configure_tier(tier: str) -> None:
    """Point every path and every graded code set at one rung's tree. The
    `standard` tree keeps its original names, so no committed golden moves."""
    global TIER, GOLDEN_DIR, INDEX_PATH, BASELINE_PATH, PORTED_CODES
    global UNGRADED_CODES, KNOWN_DIVERGENCES
    if tier not in TIERS:
        raise SystemExit(f"unknown tier {tier!r} — one of {', '.join(TIERS)}")
    TIER = tier
    suffix = "" if tier == "standard" else f"_{tier}"
    GOLDEN_DIR = corpus.golden_dir(os.path.join(REPO, "aitna", "golden", f"geo_review{suffix}"))
    INDEX_PATH = os.path.join(GOLDEN_DIR, "index.json")
    BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                 f"geo_review_baseline{suffix}.json")
    PORTED_CODES = {"standard": STANDARD_CODES,
                    "animation": STANDARD_CODES + ANIMATION_CODES,
                    "mechanism": ("W-CLASH", "I-REACH")}[tier]
    UNGRADED_CODES = dict(_UNGRADED_AT[tier])
    KNOWN_DIVERGENCES = {**_KNOWN_AT.get(tier, {}), **clash_pins(tier)}


def clash_pins(tier: str) -> dict:
    """The `W-CLASH` pins of one rung, from `clash_divergences.json`:
    `{tier: {rel: {reason: [[part, part], …]}}}`. They live in a data file,
    because the table changes with a re-bake and not with the instrument. The contract is that of every
    other pin: the reason is a key of `DIVERGENCE_REASONS`, and a pin that no
    longer fires fails the gate."""
    with open(CLASH_PINS_PATH) as fh:
        table = json.load(fh)["pins"].get(tier, {})
    out = {}
    for rel, by_reason in table.items():
        for reason, pairs in by_reason.items():
            if reason not in DIVERGENCE_REASONS:
                raise SystemExit(f"{CLASH_PINS_PATH}: unknown reason {reason!r}")
            for pr in pairs:
                out[(rel, "W-CLASH", tuple(sorted(pr)))] = reason
    return out

# The two finish codes, together. `finish_errors` on the Rust side excuses
# exactly these and nothing else: the port declines a construct the reference
# paints (a `tubular` selector, a relief-sugar target the wire cannot narrow),
# so it has NO answer about that finish. Every geometry
# code still grades on such an asset, because none of them reads a finish.
FINISH_CODES = ("W-FINISH-EMPTY", "W-FINISH-AMBIGUOUS")

# Codes the port implements that the CURRENT tree cannot grade, and why —
# `configure_tier` fills it per rung from `_UNGRADED_AT`.
UNGRADED_CODES = dict(_UNGRADED_AT["standard"])

NO_SHAPE = "no top-level shape (a library module)"

BLENDER = os.environ.get("BLENDER", "blender")
# The longest time without a record before the bake stops an asset. The mechanism tier builds
# the parts again at each size of the sweep: `octopod_strider` takes 47 min (AF-255). The animation
# tier of `strike_craft` is longer than 900 s too.
_ASSET_STALL = 7200.0 if corpus.daily() else 900.0
# On a hosted runner the mechanism tier of `strike_craft` takes 1 h 51 min.
_ASSET_STALL_AT = dict.fromkeys(("animation", "mechanism"), 14400.0 if corpus.daily() else 7200.0)
_POLL = 2.0
_CHUNK = 25          # assets per Blender process — `mesh_equiv.run_bake`'s reason

# ================================================== the known divergences ==
# Each entry is one advisory the two implementations DISAGREE about, with the
# measured reason. It is EVIDENCE, not an excuse: each reason states what was
# measured and on which asset, and several name a defect in the REFERENCE rule
# that the port does not reproduce. Delete an entry the day its reason is fixed
# — a pin that no longer fires is itself a gate failure (`stale_known`).
DIVERGENCE_REASONS = {
    "clash-cap-diagonal":
        "`W-CLASH`: the pair overlaps at rest and motion drives it deeper by about "
        "the threshold. The depth IN MOTION is `pen`, a lower bound that reads the "
        "midpoints of the mesh's own cap diagonals, and the two kernels triangulate "
        "a cap differently. A dense sampling of the shared volume says that every "
        "pinned row is a true clash, so the silent side misses it. Measured on "
        "the first `hexapod` (`shin` in `thigh`, threshold 0.0062; replaced on "
        "2026-12-28, so it has no pin now): the true depth goes from "
        "0.0102 to 0.0178, the reference reads 0.0166 and the port 0.0129. On "
        "`chain_tentacle` (threshold 0.0070) it goes from 0.0400 to 0.0541, the "
        "port reads 0.0494 and the reference 0.0443. The exit is the true depth in "
        "motion (TECH_DEBT, `W-CLASH` reads a lower bound in motion).",
    "tangency":
        "a ZERO-CLEARANCE contact, which the two kernels resolve differently. "
        "The parts touch exactly — no interpenetration, and no VERTEX of "
        "either within `eps` of the other's surface — so the verdict rests "
        "entirely on the exact triangle-triangle test. Blender computes it on "
        "f32 mesh coordinates and answers 'no pair'; the port computes it in "
        "f64 and answers 'they touch'. Measured on `conveyor_segment`: "
        "identical vertex counts, identical vertex-face distance to 6 "
        "decimals, 0 overlapping pairs against 6. An advisory that flips on "
        "1e-7 of geometry is a fragile RULE, not a port defect.",
    # NOTHING IS PINNED UNDER THIS REASON YET. It records a measured class the
    # animation rung's `W-OVERLAP` rows all fall into, and it waits on a
    # ruling — see RESEARCH.md, "Every surviving W-OVERLAP row is one class".
    # CLOSED 2026-08-18 and kept for the record: the exact order-free depth
    # measure retired every row of this class. No pin carries it. See
    # DECISIONS, "The `W-OVERLAP` depth is an exact order-free measure".
    "probe-resolution":
        "`W-OVERLAP`'s DEPTH is a maximum over a finite probe set, and the two "
        "kernels cannot hold the same set. Both candidate filters admit the "
        "pair — measured, they agree on EVERY surviving row — and then one "
        "side's probes land in the intersection volume and the other side's do "
        "not, so one depth is a real number and the other is EXACTLY 0. The "
        "pair then falls either side of `eps`. Measured on the 2026-08-15 "
        "animation tree, reference against port: `orbital_dock` "
        "`dock_pylon__boom`+`dock_pylon__collar` 0.086693 against 0.000000 "
        "(eps 0.000191); `gondola_line` `footing_left`+`pylon_left` 0.077725 "
        "against 0.000000 (eps 0.000381); `mining_crawler` "
        "`drill_head__boss`+`drill_head__shaft` 0.076109 against 0.000000 (eps "
        "0.000232); and the other way, `harbor_crane` `tie_back`+`tie_front` "
        "0.000000 against 0.053471 (eps 0.002077); `pile_driver` "
        "`rungs_back`+`rungs_left` 0.000000 against 0.007082 (eps 0.001554); "
        "`truss_probe` `c_unknown`+`h_ulp` 0.000000 against 0.005068 (eps "
        "0.001047). The probe sets cannot be made identical — Blender hands "
        "the reference welded POLYGONS and this realizer emits TRIANGLES — so "
        "no probe budget makes the two kernels sample one intersection volume "
        "alike. This is NOT `tangency`: the parts genuinely interpenetrate and "
        "the filters AGREE, where `tangency` is two filters disagreeing about "
        "parts that only touch. The exit is an exact intersection-volume test, "
        "not a bigger probe budget.",
    "twisted-panel":
        "a panel of a `loft` with four corners that are not in one plane is two "
        "triangles in a mesh, and the choice of the diagonal moves the surface. "
        "A skin and its core share the panel. The reference keeps it as one "
        "polygon, a boolean cuts the polygon of the skin only, and then the two "
        "parts use different diagonals, so they cross. The port splits the panel "
        "before each boolean, so both parts have the same triangles and only "
        "touch, which is what the source denotes. Measured on `strike_craft` "
        "(2026-12-30): the diagonals of a panel of `cores` are up to 0.01076 "
        "apart, and the reference reads overlaps of 0.00923, 0.00333 and 0.00243.",
    "flush-cut":
        "the reference has another solid: Blender's exact solver drops faces where a cutter ends flush with the plate "
        "(`mesh_equiv.py`, `_FLUSH_CUT`). So the pocket of the inlay is not cut everywhere, and its rest "
        "overlaps with the inlay. The port has the pocket.",
    "near-tie":
        "the two kernels place one deciding feature within a few parts in 1e9 "
        "of a threshold, and the rule is an ALL or an ANY quantifier over "
        "features, so one feature decides the verdict. Measured: "
        "`carousel_lamp`'s bulb vertex sits 8.33e-09 from the housing's "
        "surface and `I-HIDDEN` asks whether EVERY vertex is inside. Neither "
        "answer is wrong at its own precision, and no tolerance separates "
        "them.",
    "mesh-resolution":
        "two parts have a true gap that is as wide as the two meshes lose "
        "there. The contact counts what a triangle loses to its curved wall, "
        "and the kernels cut one wall into other triangles, so one says touch "
        "and the other says apart. Measured on `inlaid_table`: a gap of 0.050 "
        "mm, against 0.053 mm in the reference and 0.035 mm in the port.",
    "realizer":
        "the two REALIZERS build this part differently, so the review is "
        "reading two different solids. This is `mesh_equiv`'s question, not "
        "this instrument's; the entry records that the review divergence is "
        "downstream of a geometry divergence.",
    "partial":
        "the reference dropped parts or FROZE joint DOFs at eval "
        "(`eval_skips` is non-empty), so the two sides pose the model "
        "differently. The reference's own model is incomplete; fix the asset, "
        "then re-bake.",
    "f64-exactness":
        "coplanarity is an EXACT predicate over each kernel's own vertex "
        "stream, and exactness at two precisions does not commute. Two "
        "construction paths that denote one plane can land one f64 ULP apart; "
        "Blender's f32 mesh (24-bit mantissa) rounds both paths to the SAME "
        "bits, so the reference sees an exact match the port does not "
        "(measured on `align_probe` before the frame law: side facets agree to 1e-17 in direction, "
        "D offsets one ULP apart; ref intersects 48/50 keys, port 0/50) — or, "
        "once, f32 rounds one plane to two ADJACENT values that are exactly "
        "equal in f64, so the port fires and the reference is silent "
        "(measured on `harbor_crane`: z = 10.59999942779541 vs "
        "10.600000381469727 in the reference's own f32 store, one shared "
        "exact key in f64). The class also covers WITNESS sensitivity within one "
        "kernel: a key fitted from realized vertices depends on the witness "
        "triple, and a rotated cap reproduces its analytic plane only by "
        "coordinate coincidence (measured on `truss_probe`: box caps cancel "
        "the spurious normal component via two corners sharing local (x,z); "
        "the cyl cap and box caps at another thickness do not — RESEARCH, "
        "the witness-sensitivity entry). It also covers a STRICT comparison "
        "at an exact design tie (measured on `block_and_tackle` before 2026-12-29, I-CARRY: "
        "the `above` test asks block centre z > sheave centre z, and both "
        "denote -7/5. The port computes -1.4 against -1.4 and is silent. The "
        "reference stores the sheave z-min as f32(-1.58) = -1.5800000429153442 "
        "and the block z-max, through the f32 `shell`, as -1.2739999294281006, "
        "so it reads -1.399999976158142 > -1.4000000357627869 and fires). "
        "For the I-CARRY tie neither kernel is wrong. For the W-ZFIGHT rows, "
        "one side IS often wrong against the exact truth, and the pin does "
        "not say which: `grammar_freeze/zfight_probes.py` grades reduced "
        "probes against the denotation (plan section J.7). Neither "
        "answer is a thing to chase with a tolerance; the exit is the "
        "symbolic/analytic plane (the resolution-invariance plan, rider 7).",
    "region-boundary":
        "the coincident-region area is a continuous function of the vertex "
        "streams, and at a touch-without-overlap boundary the true area is "
        "exactly zero — which side of zero each kernel lands on rides the "
        "same sub-ULP path differences as `f64-exactness`. Measured on "
        "`iris_hatch`: both kernels agree on the plane key; the reference's "
        "f32-derived triangles close the gap to exactly zero (region None), "
        "the port's f64 leaves a 0.00012-wide sliver. The region algorithm "
        "itself is parity-clean: both implementations return the identical "
        "area to 13 significant figures on identical input.",
    "mixed-precision":
        "only KERNEL-TOUCHED parts are quantized to f32 — a part that never "
        "meets the CSG kernel keeps its f64 coordinates, so two flush "
        "co-facing faces key one plane in the reference's uniform f32 store "
        "and TWO planes in the port. Measured on `booster_tile`: `base_plate` "
        "is `cube |> bevel`, no kernel, top face at f64 z = 0.03; "
        "`border_recess` is a boolean, quantized to f32 z = "
        "0.029999999329447746. The meshes are bit-identical to the golden "
        "otherwise (24 verts, 44 tris, volume 0.056435999). The exit is "
        "UNIFORM f32 quantization of the realized mesh — a ratified-contract "
        "question with a deliberate corpus-wide regold (TECH_DEBT, the "
        "mixed-precision entry), not a review-rule change. Measured again on "
        "`draped_cable` (2026-10-19): the bracket-arm top and the clamp tops "
        "both denote z = 0.92 (0.9 + 0.02 == 0.92 in f64). The reference "
        "stores f32(0.92) = 0.9200000166893005 for both and fires; the port's "
        "`post_left` (a union, so kernel-quantized) is at 0.9200000166893005 "
        "and its `clamps` (a group, never in the kernel) at 0.92, so the port "
        "keys two planes and is silent.",
    "shared-false-negative":
        "BOTH sides are wrong in the same way against the exact truth, so the "
        "two agree and the pin is SILENT; it stays because the defect stays. "
        "Measured on `truss_probe` (plan section J.7, rows 5 to 8): the end "
        "caps of one strut span share the plane n . p = n . bot for any "
        "thickness, so every pair z-fights. The reference keys the caps apart "
        "by float32 witness noise, and the IR 6.0 port keys them apart because "
        "the strut frame has no exact form (`align_z` takes an `acos`). Both "
        "miss the pairs. The probe `grammar_freeze/zfight_probes/strut_caps` "
        "holds the defect with a strict expected failure on each side; the "
        "exit is Part 3. A pin of this class is NOT stale when it is silent; "
        "it fires (as KNOWN) the day one side alone is fixed.",
    "vertex-rounding":
        "the IR 6.0 port is wrong and the reference is right. The matrix is "
        "exact, but the realizer applies its f64 lowering to f64 local "
        "vertices, so a vertex is TWO roundings, and the review reads a plane "
        "exactly from those floats; Blender's f32 store hides the one-ulp "
        "error by accident. Measured (plan section J.7, rows 9 and 10): on "
        "`bench_grinder` the wheel face is x = 0.215 + 0.015 = "
        "0.22999999999999998 against the shaft cap x = 0.23, so the port "
        "misses a true z-fight. The probe `flush_spindle_wheel` holds it; the "
        "exit is Part 3 with an exact vertex lowering for the exact prims. (The "
        "false z-fight of `conveyor_tee`, over a sliver one rounding step wide, "
        "is gone: `coincident_region` gives no region of that width.)",
    "reference-artifact":
        "the REFERENCE is wrong and the port is right: the reference reads "
        "an artifact of its own mesh, not the solid. Measured on `tower_crane` "
        "(plan section J.7.1, row 24): Blender's union of the welded stacked "
        "slabs leaves a doubled -Z face in z = 0.28 (a seam of the stack), so "
        "the within-part rule fires; the solid has no internal face. The probe "
        "`welded_slab_stack` holds it; the exit is Part 0.2 (the within-part "
        "rule must read the solid) or a reference fix, not Part 3.",
    "mesh-not-solid":
        "the advisory reads the TRIANGLE SOUP a kernel emitted rather than the "
        "solid it denotes, so two kernels that agree on the solid can disagree "
        "here. `W-ZFIGHT` asks whether one face lies on another, which is a "
        "fact about a MESH: a boolean leaves a doubled coincident face in one "
        "kernel and not in the other. Measured on `sensor_tower`: the "
        "reference builds `sensor_low` as 124 polygons carrying ONE doubled +Z "
        "face at z = 1.95 with centroid (0, 0, 1.95) — the union of the base "
        "plate and the yoke left it — and the port builds the same solid as 780 "
        "triangles with no coincident pair at all. Measured on `tower_crane`: "
        "the reference's `base_static` is 36 polygons with one doubled −Z face "
        "at z = 0.28, the port's is 84 triangles with none. The cross-part half "
        "shows the same on `cobble_tile`: the reference's `cobbles` carries 816 "
        "polygons in the plane n̂ = (0, 0, 1) at 0.03 — the base's own top plane "
        "— and the port's carries NONE there (its nearest axial planes are −Z "
        "at z ∈ [0.007, 0.014] and +Z at z ∈ [0.046, 0.053]). The two `cobbles` "
        "meshes have the IDENTICAL AABB, so the solids agree and the meshes do "
        "not.",
}

# A pin of a class in HELD_WHEN_SILENT records a defect BOTH sides share, so the
# pin is silent while both stay wrong; it is not a stale pin.
HELD_WHEN_SILENT = {"shared-false-negative"}

_KNOWN_STANDARD: dict[tuple[str, str, tuple[str, ...]], str] = {
    # Blender leaves loose leaves of the cutter in the plate, and one of them is long with its grain across.
    ('aitna/eval/programs/together_border_round_an_edge.aitna', 'W-GRAIN-ACROSS', ('top',)):
        'flush-cut',
    # `truss_probe` is WRONG on both sides, so its rows stay, as
    # `shared-false-negative`. The 12 other `W-ZFIGHT` rows left the table on
    # 2026-12-31, when the port began to read the faces in float32, as the GLB holds
    # them (DECISIONS, "`W-ZFIGHT` reads the numbers that the file holds").
    ('aitna/eval/programs/truss_probe.aitna', 'W-ZFIGHT', ('a_default', 'b_cyl')):
        'shared-false-negative',
    ('aitna/eval/programs/truss_probe.aitna', 'W-ZFIGHT', ('a_default', 'c_unknown')):
        'shared-false-negative',
    ('aitna/eval/programs/truss_probe.aitna', 'W-ZFIGHT', ('b_cyl', 'd_bare')):
        'shared-false-negative',
    ('aitna/eval/programs/truss_probe.aitna', 'W-ZFIGHT', ('c_unknown', 'd_bare')):
        'shared-false-negative',
}

# The rows the ANIMATION rung adds. A pin table is per RUNG, because a pin that
# cannot be observed is a STALE pin and a stale pin reddens the gate: the four
# animation codes have no golden row in the `standard` tree, so an animation
# `W-OVERLAP` pin listed once for both rungs would fail the standard gate the
# day it was written. `configure_tier` therefore hands each rung its own table.
_KNOWN_ANIMATION_ONLY: dict[tuple[str, str, tuple[str, ...]], str] = {
    # 2026-10-22: the `conveyor_curved` cleat pins (`W-EMPTY` in both rungs,
    # `I-HIDDEN` here), the `tower_crane` `W-FLOAT` on `base_static` and the
    # `tower_crane` `I-HIDDEN` on `beacon_housing` left the tables. The weld
    # operand fix made the reference build the cleats and the full base stack.
    # `carousel_lamp`'s four shade bulbs are rotations of ONE solid whose
    # deciding vertex sits 8.33e-09 from the housing's surface. Re-measured
    # 2026-08-18 under the exact classification: all 482 vertices of each bulb
    # are STRICTLY inside (`in=482 on=0 out=0`), all four copies, so the port is
    # self-consistent and the reference's inexact parity is what differs.
    ('aitna/eval/programs/carousel_lamp.aitna', 'I-HIDDEN', ('head__shades__0__bulb',)):
        'near-tie',
    ('aitna/eval/programs/carousel_lamp.aitna', 'I-HIDDEN', ('head__shades__1__bulb',)):
        'near-tie',
    ('aitna/eval/programs/carousel_lamp.aitna', 'I-HIDDEN', ('head__shades__2__bulb',)):
        'near-tie',
    ('aitna/eval/programs/carousel_lamp.aitna', 'I-HIDDEN', ('head__shades__3__bulb',)):
        'near-tie',
    # `spaceship_patrol` `gun::traverse`: `_wraps_footprint`'s exact
    # `cmn.z < tmx.z` is an f32 TIE in the reference and breaks by 8.3e-09 in
    # the port. RESEARCH carries the measurement.
    ('aitna/eval/programs/spaceship_patrol.aitna', 'I-CARRY', ('gun__base',)):
        'f64-exactness',
    ('aitna/gallery/strike_craft.aitna', 'W-OVERLAP', ('cores', 'patch')):
        'twisted-panel',
    ('aitna/gallery/strike_craft.aitna', 'W-OVERLAP', ('cores', 'tiles')):
        'twisted-panel',
    ('aitna/gallery/strike_craft.aitna', 'W-OVERLAP', ('cores', 'tiles_new')):
        'twisted-panel',
}

# `inlaid_table`: the wood and the line of two apron halves. A row names a host with all its parts, so one
# pair of parts changes four rows.
for _k in range(4):
    _w0, _w1, _l0, _l1 = (f"apron__{_k}__halves__{h}__{p}" for p in ("wood", "line") for h in (0, 1))
    for _row in ((_l0, _w0), (_l0, _w0, _l1, _w1), (_l0, _w0, _l1), (_l1, _w1)):
        _KNOWN_ANIMATION_ONLY[('aitna/gallery/inlaid_table.aitna', 'I-LOOSE', _row)] = 'mesh-resolution'

# Rows of `_KNOWN_STANDARD` the animation rung does NOT observe. A rung is a
# different question, not a superset of verdicts: `W-FLOAT` reads the intensive
# relation pass from `animation` up, so a pin fitted at `standard` need not
# reproduce there.
_NOT_AT_ANIMATION: set[tuple[str, str, tuple[str, ...]]] = set()

_KNOWN_AT = {
    "standard": _KNOWN_STANDARD,
    "animation": {k: v for k, v in
                  {**_KNOWN_STANDARD, **_KNOWN_ANIMATION_ONLY}.items()
                  if k not in _NOT_AT_ANIMATION},
}

# Set by `configure_tier` — the module default is the standard rung.
KNOWN_DIVERGENCES: dict[tuple[str, str, tuple[str, ...]], str] = \
    dict(_KNOWN_AT["standard"])


def target_files() -> list[str]:
    files: set[str] = set()
    for g in TARGET_GLOBS:
        files |= set(glob.glob(os.path.join(REPO, g), recursive=True))
    return corpus.select(sorted(os.path.relpath(f, REPO) for f in files), os.path.basename(GOLDEN_DIR))


def slug_of(rel: str) -> str:
    """`aitna/eval/programs/x.aitna` -> `eval__programs__x` (`mesh_equiv`'s rule,
    so one asset has ONE slug across every golden tree)."""
    r = rel[len("aitna/"):] if rel.startswith("aitna/") else rel
    if r.endswith(".aitna"):
        r = r[:-len(".aitna")]
    return r.replace("/", "__")


# ==================================================================== bake ==

def run_bake(rels: list[str], on_record=None) -> dict:
    """Drive headless Blender over `rels` through `tools/dump_review.py`,
    `_CHUNK` assets per process. Returns {rel: record}. `on_record(rec)`,
    when given, fires once per asset as its record lands — `--changed`'s
    per-asset write-through (`mesh_equiv.run_bake` states the contract).

    Chunked and watchdogged for `mesh_equiv.run_bake`'s two measured reasons: a
    build leaks scene state, so one long process makes the last assets crawl;
    and a segfault inside a Blender operator is not catchable in Python, so the
    asset in flight must be CHARGED rather than silently dropped."""
    tmp = tempfile.mkdtemp(prefix="aitna_geo_review_")
    out_path = os.path.join(tmp, "out.ndjson")
    open(out_path, "w").close()
    done: dict[str, dict] = {}
    offset = 0

    def _drain() -> None:
        nonlocal offset
        with open(out_path) as fh:
            fh.seek(offset)
            data = fh.read()
        end = data.rfind("\n")
        if end < 0:
            return
        for line in data[:end].splitlines():
            line = line.strip()
            if not line:
                continue
            r = json.loads(line)
            if r["rel"] not in done:
                done[r["rel"]] = r
                if on_record is not None:
                    on_record(r)
        offset += end + 1

    pending = list(rels)
    total = len(pending)
    limit = _ASSET_STALL_AT.get(TIER, _ASSET_STALL)
    while pending:
        chunk, rest = pending[:_CHUNK], pending[_CHUNK:]
        cmd = [BLENDER, "--background", "--factory-startup", "--python",
               os.path.join(REPO, "tools", "dump_review.py"), "--",
               REPO, out_path, TIER, *chunk]
        proc = subprocess.Popen(cmd, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True)
        size, mark = os.path.getsize(out_path), time.monotonic()
        stalled = False
        while proc.poll() is None:
            time.sleep(_POLL)
            now = os.path.getsize(out_path)
            if now != size:
                size, mark = now, time.monotonic()
                _drain()
            elif time.monotonic() - mark > limit:
                proc.kill()
                stalled = True
                break
        _o, err = proc.communicate()
        tail = ([f"no record for {limit:.0f}s — killed"] if stalled
                else (err.strip().splitlines()[-1:] if proc.returncode else []))
        _drain()
        remaining = [r for r in chunk if r not in done]
        if remaining:
            victim = remaining[0]
            done[victim] = {"rel": victim, "ok": False, "aborted": True,
                            "error": "blender aborted: "
                                     + (tail[0][:160] if tail else "no output")}
            if on_record is not None:
                on_record(done[victim])
            print(f"  ! {victim}: blender aborted "
                  f"({tail[0][:80] if tail else 'no output'})")
            pending = remaining[1:] + rest
        else:
            pending = rest
        print(f"  … {len(done)}/{total} assets", flush=True)
    shutil.rmtree(tmp, ignore_errors=True)
    return done


def kept(rec: dict) -> bool:
    """Whether a stopped bake leaves the golden of its asset as it is. The record of a stop
    says nothing about the asset, so it must not replace a review."""
    path = os.path.join(GOLDEN_DIR, slug_of(rec["rel"]) + ".json")
    if not rec.get("aborted") or not os.path.exists(path):
        return False
    with open(path) as fh:
        return bool(json.load(fh).get("ok"))


def _report_kept(rels) -> int:
    """The exit code of a bake: 1 when it left an asset without a new golden."""
    for r in rels:
        print(f"!! {r}: Blender stopped, so the OLD golden stays. Bake this asset again.",
              file=sys.stderr)
    return 1 if rels else 0


def bake_goldens(write: bool, only: str | None = None) -> int:
    rels = [r for r in target_files() if only is None or only in r]
    if not rels:
        print(f"no corpus asset matches --only {only!r}", file=sys.stderr)
        return 2
    print(f"baking {len(rels)} assets through Blender ({BLENDER}) at tier {TIER} …")
    # Hashes come BEFORE the bake — `mesh_equiv.bake_goldens` states why.
    hashes = stamp_hashes(rels) if (write and only is None) else {}
    recs = run_bake(rels)
    if only is not None:
        write = False           # a partial sweep must never rewrite the index
        print("  (--only: reporting, writing nothing)")

    changed, new = [], []
    if write:
        os.makedirs(GOLDEN_DIR, exist_ok=True)
    stopped = [r for r in rels if r in recs and kept(recs[r])]
    for rel in rels:
        if rel in stopped:
            hashes.pop(rel, None)       # the next `--changed` bakes it
            continue
        rec = recs.get(rel, {"rel": rel, "ok": False, "error": "no record"})
        path = os.path.join(GOLDEN_DIR, slug_of(rel) + ".json")
        body = json.dumps(_golden_of(rec), indent=2, sort_keys=True) + "\n"
        old = open(path).read() if os.path.exists(path) else None
        # a file from before the rounding is the same golden, and it stays as it is
        same = old is not None and json.dumps(
            _round_depths(json.loads(old)), indent=2, sort_keys=True) + "\n" == body
        if old is None:
            new.append(rel)
        elif not same:
            changed.append(rel)
        if write and not same:
            with open(path, "w") as fh:
                fh.write(body)

    ref_fail = {r: recs[r].get("error") for r in rels
                if r not in stopped and not recs.get(r, {}).get("ok")
                and recs.get(r, {}).get("error") != NO_SHAPE}
    no_shape = [r for r in rels if recs.get(r, {}).get("error") == NO_SHAPE]
    index = index_doc(
        assets=rels,
        blender=sorted({recs[r].get("blender", "?") for r in rels
                        if recs.get(r, {}).get("ok")}),
        ref_fail=ref_fail, no_shape=no_shape, input_hash=hashes)
    if write:
        corpus.write_index(INDEX_PATH, index, baked="all")
        prune_orphan_goldens(set(rels))
    print(f"  new {len(new)}   changed {len(changed)}   "
          f"ref-fail {len(ref_fail)}   no-shape {len(no_shape)}")
    for r in changed:
        print(f"    ~ {r}")
    for r in sorted(ref_fail):
        print(f"    ! {r}: {ref_fail[r]}")
    if not write and (changed or new):
        print("bake-check: the goldens MOVED — re-bake deliberately and review the diff.")
        return 1
    return max(_report_kept(stopped), 1 if corpus.unbuilt(recs) else 0)


def index_doc(assets, blender, ref_fail, no_shape, input_hash) -> dict:
    return {
        "_": ("The geometry-review goldens. Bake with: PYTHONPATH=. python3 "
              "grammar_freeze/geo_review_equiv.py --bake-goldens (needs "
              "Blender); re-bake only the moved assets with --bake-goldens "
              "--changed. `input_hash` keys the bake-side cache — see "
              "grammar_freeze/bake_cache.py."),
        "tier": TIER,
        "assets": sorted(assets),
        "blender": sorted(blender),
        "ref_fail": ref_fail,
        "no_shape": sorted(no_shape),
        "input_hash": input_hash,
    }


def stamp_hashes(rels: list[str]) -> dict[str, str]:
    """{rel: input_hash} over `rels`. The stamp adds `tools/dump_review.py`,
    this harness's Blender-side worker."""
    from grammar_freeze import bake_cache as BC
    ver = BC.blender_version(BLENDER)
    st = BC.stamp(BC.realize_files(
        __file__, extra=("tools/dump_review.py",)), ver)
    hashes, errs = BC.compute_hashes(rels, st)
    for r, e in sorted(errs.items()):
        print(f"  ! {r}: no input hash ({e[:120]}) — always baked")
    return hashes


def prune_orphan_goldens(keep: set[str]) -> None:
    """Delete every golden file whose asset is not in `keep` (rels), and
    report each deletion — a dropped golden is a reviewed event."""
    slugs = {slug_of(r) for r in corpus.keep_goldens(keep)}
    for stale in glob.glob(os.path.join(GOLDEN_DIR, "*.json")):
        slug = os.path.basename(stale)[:-len(".json")]
        if slug != "index" and slug not in slugs:
            os.remove(stale)
            print(f"  pruned orphan golden {os.path.basename(stale)}")


def _filtered(idx: dict, rels: list[str]) -> dict:
    """The index's rows, restricted to the current enumeration. `assets` is
    the enumeration itself (this index lists EVERY asset, failed ones too)."""
    keep = set(rels)
    return {
        "assets": list(rels),
        "blender": list(idx.get("blender", [])),
        "ref_fail": {r: v for r, v in idx.get("ref_fail", {}).items()
                     if r in keep},
        "no_shape": [r for r in idx.get("no_shape", []) if r in keep],
        "input_hash": {r: v for r, v in idx.get("input_hash", {}).items()
                       if r in keep},
    }


def _apply_outcome(doc: dict, rel: str, rec: dict) -> None:
    """Move `rel` into the row its bake record names, in place."""
    ref_fail = dict(doc.get("ref_fail", {}))
    ref_fail.pop(rel, None)
    no_shape = [r for r in doc.get("no_shape", []) if r != rel]
    if not rec.get("ok"):
        if rec.get("error") == NO_SHAPE:
            no_shape.append(rel)
        else:
            ref_fail[rel] = rec.get("error", "?")
    blender = set(doc.get("blender", []))
    if rec.get("blender"):
        blender.add(rec["blender"])
    doc.update(ref_fail=ref_fail, no_shape=no_shape, blender=sorted(blender))


def bake_changed(only: str | None = None) -> int:
    """`--bake-goldens --changed` — `mesh_equiv.bake_changed`'s contract, for
    this harness's goldens: bake only the assets whose input hash moved,
    write each golden as it lands, rebuild the index from the current
    enumeration (the commit point for membership)."""
    from grammar_freeze import bake_cache as BC
    rels = target_files()
    try:
        idx = corpus.read_index(INDEX_PATH)
    except FileNotFoundError:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — "
              f"run the full --bake-goldens first", file=sys.stderr)
        return 2
    hashes = stamp_hashes(rels)
    old_members = set(idx.get("assets", []))
    to_bake, removed = BC.plan(rels, hashes, idx.get("input_hash", {}))
    if only is not None:        # one row file for each program, so the rest of the tree stays as it is
        to_bake = [r for r in to_bake if only in r]
        hashes = {**idx.get("input_hash", {}), **{r: hashes[r] for r in to_bake if r in hashes}}
    removed = sorted(set(removed) | (old_members - set(rels)))
    print(f"--changed: {len(rels)} assets enumerated, {len(to_bake)} to bake, "
          f"{len(removed)} index entries to drop")
    for r in removed:
        print(f"  - dropped (no longer in the corpus): {r}")

    doc = _filtered(idx, rels)
    recs: dict[str, dict] = {}
    stopped: list[str] = []

    def on_record(rec: dict) -> None:
        rel = rec["rel"]
        if kept(rec):
            stopped.append(rel)
            hashes.pop(rel, None)       # the next `--changed` bakes it
            doc["input_hash"].pop(rel, None)
            corpus.write_index(INDEX_PATH, index_doc(**doc))
            return
        recs[rel] = rec
        path = os.path.join(GOLDEN_DIR, slug_of(rel) + ".json")
        with open(path, "w") as fh:
            fh.write(json.dumps(_golden_of(rec), indent=2, sort_keys=True) + "\n")
        _apply_outcome(doc, rel, rec)
        if rel in hashes:
            doc["input_hash"][rel] = hashes[rel]
        corpus.write_index(INDEX_PATH, index_doc(**doc))

    if to_bake:
        os.makedirs(GOLDEN_DIR, exist_ok=True)
        print(f"baking {len(to_bake)} assets through Blender ({BLENDER}) "
              f"at tier {TIER} …")
        run_bake(to_bake, on_record=on_record)

    final = _filtered(idx, rels)
    for rel, rec in recs.items():
        if rel in set(rels):
            _apply_outcome(final, rel, rec)
    final["input_hash"] = {r: hashes[r] for r in rels if r in hashes}
    prune_orphan_goldens(set(rels))
    corpus.write_index(INDEX_PATH, index_doc(**final))
    n_ok = sum(1 for r in to_bake if recs.get(r, {}).get("ok"))
    print(f"\n--changed: baked {len(to_bake)} assets ({n_ok} ok), dropped "
          f"{len(removed)} index entries; index rebuilt over {len(rels)} "
          f"assets → {os.path.relpath(INDEX_PATH, REPO)}")
    if to_bake:
        print("  COMMIT the moved goldens + index, then re-pin the baseline "
              "(--update-baseline) in the same commit.")
    return max(_report_kept(stopped), 1 if corpus.unbuilt(recs) else 0)


def seed_cache() -> int:
    """`--seed-cache` — `mesh_equiv.seed_cache`'s TRUST contract. This index
    holds a golden file for EVERY asset (failed ones record their error), so
    the refusal is simply: every enumerated asset must have a golden file."""
    rels = target_files()
    try:
        idx = corpus.read_index(INDEX_PATH)
    except FileNotFoundError:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — "
              f"nothing to seed; run the full --bake-goldens", file=sys.stderr)
        return 2
    missing = [r for r in rels
               if not os.path.exists(os.path.join(GOLDEN_DIR,
                                                  slug_of(r) + ".json"))]
    if missing:
        print(f"--seed-cache REFUSES: {len(missing)} enumerated assets have "
              f"no golden file — bake them first:", file=sys.stderr)
        for r in missing[:20]:
            print(f"  {r}", file=sys.stderr)
        return 2
    dropped = sorted(set(idx.get("assets", [])) - set(rels))
    final = _filtered(idx, rels)
    final["input_hash"] = stamp_hashes(rels)
    corpus.write_index(INDEX_PATH, index_doc(**final), baked="none")
    print(f"\n== SEED-CACHE (a TRUST operation) ==\n"
          f"  Recorded {len(final['input_hash'])} input hashes against the "
          f"EXISTING goldens in {os.path.relpath(GOLDEN_DIR, REPO)} WITHOUT "
          f"baking.\n"
          f"  This asserts: the goldens on disk come from a fully green bake "
          f"of exactly the current sources.\n"
          f"  assets {len(final['assets'])}; ref_fail {len(final['ref_fail'])}; "
          f"no_shape {len(final['no_shape'])}; "
          f"dropped stale rows: {dropped if dropped else 'none'}")
    return 0


# An overlap depth is logged and never graded. Blender gives it in two values from run to run
# on `raw_stamp_probe` (3.5e-9 relative), so the golden holds six digits.
DEPTH_SIG = 6


def _round_depths(doc: dict) -> dict:
    """`doc` with each overlap and clash depth at `DEPTH_SIG` digits."""
    def r(x):
        return float(f"{x:.{DEPTH_SIG}g}") if isinstance(x, float) else x
    out = []
    for a in doc.get("advisories") or []:
        a = dict(a)
        if a.get("pairs") is not None:
            a["pairs"] = [[p, q, r(d)] for p, q, d in a["pairs"]]
        a.update({k: r(a[k]) for k in ("depth", "rest") if k in a})
        out.append(a)
    return dict(doc, advisories=out) if "advisories" in doc else doc


def _golden_of(rec: dict) -> dict:
    """The committed shape of one asset's record. Only what a verdict reads,
    plus the diagnosis columns — no timings, no Blender build string per asset."""
    if not rec.get("ok"):
        return {"rel": rec["rel"], "ok": False, "error": rec.get("error", "?")}
    return _round_depths({
        "rel": rec["rel"],
        "ok": True,
        "shape": rec.get("shape"),
        "tier": rec.get("tier", TIER),
        "parts": rec.get("parts", []),
        # The mechanism tree holds the codes it grades and no copy of the rest.
        "advisories": [a for a in rec.get("advisories", [])
                       if TIER != "mechanism" or a["code"] in PORTED_CODES],
        "islands": rec.get("islands"),
        "pieces": rec.get("pieces"),
        "eval_skips": rec.get("eval_skips", []),
    })


def load_goldens() -> dict:
    out = {}
    for path in glob.glob(os.path.join(GOLDEN_DIR, "*.json")):
        if os.path.basename(path) == "index.json":
            continue
        with open(path) as fh:
            g = json.load(fh)
        out[g["rel"]] = g
    return out


# =============================================================== Rust side ==

def rust_reviews(rels: list[str], extra=()) -> tuple[dict, str | None]:
    """({rel: envelope}, unavailable_reason) from `aitna review --json`.

    `cwd=REPO` and FILE arguments, so the envelope's `path` comes back as the
    same repo-relative string every other key here uses (the CLI echoes a file
    argument verbatim; only a DIRECTORY argument rewrites paths)."""
    hook = os.environ.get("AITNA_REVIEW_EQUIV_RUST_JSON")
    if hook:
        with open(hook) as fh:
            lines = [ln for ln in fh if ln.strip()]
        return _parse_review_ndjson(lines), None

    from grammar_freeze import rust_bin as RB
    binary = RB.resolve()
    if binary is None:
        return {}, "no Rust `aitna` binary (build it: cd rust && cargo build)"
    RB.assert_fresh(binary, "geo_review_equiv")
    try:
        out = subprocess.run([binary, "review", "--json", f"--tier={TIER}", *extra,
                              *rels],
                             cwd=REPO, capture_output=True, text=True,
                             check=False, timeout=1800)
    except (OSError, subprocess.TimeoutExpired) as ex:
        return {}, f"`aitna review` did not run: {ex}"
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if out.returncode != 0 and not lines:
        why = (out.stderr.strip().splitlines() or ["no stderr"])[0][:160]
        return {}, f"the Rust CLI has no usable `review` subcommand ({why})"
    return _parse_review_ndjson(lines), None


def _parse_review_ndjson(lines) -> dict:
    out = {}
    for ln in lines:
        try:
            env = json.loads(ln)
        except json.JSONDecodeError:
            continue
        if env.get("path"):
            out[env["path"]] = env
    return out


# ================================================================== grading ==

def adv_rows(advisories) -> list:
    """One row per CLAIM: `(code, sorted part names)`.

    Every code claims one thing about one part set.
    """
    return [(a["code"], tuple(sorted(a.get("parts", [])))) for a in advisories]


def adv_set(advisories, codes=None) -> set:
    """The graded projection of an advisory list, for the PORTED codes only.
    `codes` defaults to the CURRENT rung's set, read at call time — a default
    argument would bind the standard rung's tuple at import."""
    codes = PORTED_CODES if codes is None else codes
    return {row for row in adv_rows(advisories) if row[0] in codes}


def port_advisories(env: dict) -> list:
    """The PORT's advisory list in the shape `adv_set` reads. The depth of a `W-OVERLAP`
    pair rides the envelope's own `overlap_pairs` column rather than the advisory,
    so it is folded back onto the advisory here — the mirror of
    `golden_advisories`, which folds `eval_skips` into `E-DROP`."""
    out = []
    for a in env.get("advisories", []) + env.get("silenced", []):
        if a["code"] == "W-OVERLAP" and env.get("overlap_pairs") is not None:
            a = dict(a, pairs=[p for p in env["overlap_pairs"] if set(p[:2]) == set(a["parts"])])
        out.append(a)
    return out


def overlap_depths(advisories) -> dict:
    """`{(part a, part b): depth}` from a side's `W-OVERLAP` pair rows."""
    out: dict[tuple, float] = {}
    for a in advisories:
        if a["code"] != "W-OVERLAP":
            continue
        for pr in a.get("pairs") or []:
            out[tuple(sorted(pr[:2]))] = float(pr[2])
    return out


def ref_components(advisories) -> dict:
    """`{finish subject: disjoint face count}` the REFERENCE measured, from its
    `W-FINISH-AMBIGUOUS` rows.

    The count rides the advisory as `components` (`render.py::apply_finishes`
    records it; `tools/dump_review.py` carries it into the golden). A golden
    baked before that column existed carries no count, and this map is then
    empty — the run reports the rows as UNGRADED rather than as agreement.
    """
    out: dict[str, int] = {}
    for a in advisories:
        if a["code"] != "W-FINISH-AMBIGUOUS" or a.get("components") is None:
            continue
        for p in (a.get("parts") or [""]):
            out[p] = max(out.get(p, 0), int(a["components"]))
    return out


def port_components(env: dict) -> dict:
    """The same map from the port's `finish_components` column, restricted to
    the counts ABOVE ONE — those are the regions the reference records."""
    out: dict[str, int] = {}
    for row in env.get("finish_components") or []:
        subject, n = row[0], int(row[1])
        if n > 1:
            out[subject] = max(out.get(subject, 0), n)
    return out


def golden_advisories(g: dict) -> list:
    """The REFERENCE's advisory list for one asset, in the shape `adv_set`
    reads.

    `E-DROP` needs this indirection. The reference does not emit it from
    `geo_review` at all — `aitna/bpy/ide_worker.py` appends one advisory per
    `EVAL_SKIPS` row after the review returns, keyed by `(shape, part)`. The
    golden records that same evidence in its own `eval_skips` column
    (`"{shape}.{part}: {note}"`, `tools/dump_review.py`), so the reference's
    `E-DROP` set is DERIVED here from exactly the rows the IDE derives it from.
    The port reads the same evidence off `AssetIR.skips`.
    """
    out = list(g.get("advisories", []))
    seen = set()
    for row in g.get("eval_skips", []):
        head = row.split(": ", 1)[0]
        part = head.split(".", 1)[1] if "." in head else head
        if part in seen:
            continue
        seen.add(part)
        out.append({"code": "E-DROP", "parts": [part]})
    return out


def grade(only: str | None, verbose: bool) -> tuple[dict, list]:
    goldens = load_goldens()
    rels = [r for r in target_files() if only is None or only in r]
    if not goldens:
        print("no goldens baked — run --bake-goldens (needs Blender)", file=sys.stderr)
        return {"no_golden": len(rels)}, []

    envs, unavailable = rust_reviews(rels, [f"--clash-samples={os.environ['AITNA_CLASH_SAMPLES']},{NO_SEARCH}"])
    counts = {"pass": 0, "known_asset": 0, "known": 0, "fail": 0, "skip": 0,
              "ref_fail": 0, "no_shape": 0, "no_golden": 0, "island_diff": 0,
              "stale_known": 0, "finish_excused": 0, "component_diff": 0,
              "component_ungraded": 0, "overlap_depth_logged": 0}
    findings: list[str] = []
    seen_known: set = set()
    # `(ratio, asset, pair, ref depth, port depth)` per pair both sides report.
    depth_ratios: list[tuple] = []

    for rel in rels:
        g = goldens.get(rel)
        if g is None:
            counts["no_golden"] += 1
            findings.append(f"{rel}: NO GOLDEN — re-bake")
            continue
        if not g.get("ok"):
            if g.get("error") == NO_SHAPE:
                counts["no_shape"] += 1
            else:
                counts["ref_fail"] += 1
                findings.append(f"{rel}: ref-fail — {g.get('error')}")
            continue
        if unavailable:
            counts["skip"] += 1
            continue
        env = envs.get(rel)
        if env is None:
            counts["skip"] += 1
            findings.append(f"{rel}: SKIP — the Rust side emitted no envelope")
            continue
        if env.get("error"):
            counts["skip"] += 1
            findings.append(f"{rel}: SKIP — rust: {str(env['error'])[:120]}")
            continue
        if env.get("part_errors"):
            counts["skip"] += 1
            findings.append(f"{rel}: SKIP — the port cannot realize "
                            f"{sorted(env['part_errors'])[:4]}")
            continue
        gp, rp = sorted(g.get("parts", [])), sorted(env.get("parts", []))
        if gp != rp:
            counts["skip"] += 1
            findings.append(f"{rel}: SKIP — part sets differ "
                            f"(+{sorted(set(rp) - set(gp))[:4]} "
                            f"-{sorted(set(gp) - set(rp))[:4]})")
            continue
        if g.get("islands") != env.get("islands"):
            counts["island_diff"] += 1
            if verbose:
                findings.append(f"{rel}: islands {g.get('islands')} (ref) vs "
                                f"{env.get('islands')} (port) — recorded, not gated")
        codes = PORTED_CODES
        if env.get("finish_errors"):
            codes = tuple(c for c in PORTED_CODES if c not in FINISH_CODES)
            counts["finish_excused"] += 1
            if verbose:
                findings.append(
                    f"{rel}: the finish codes are EXCUSED — the port declines "
                    f"{sorted(env['finish_errors'])[:2]}")
        # The component-count column: the numeric risk the triage named. The two
        # sides count over different face units (Blender polygons against welded
        # triangles), so the COUNT is compared, not only the advisory set.
        if "W-FINISH-AMBIGUOUS" in codes:
            rc = ref_components(g.get("advisories", []))
            pc = port_components(env)
            fired = {a["parts"][0] if a.get("parts") else ""
                     for a in g.get("advisories", [])
                     if a["code"] == "W-FINISH-AMBIGUOUS"}
            if fired and not rc:
                counts["component_ungraded"] += len(fired)
            for k in sorted(set(rc) & set(pc)):
                if rc[k] != pc[k]:
                    counts["component_diff"] += 1
                    findings.append(f"{rel}: components on '{k}' "
                                    f"{rc[k]} (ref) vs {pc[k]} (port)")
        port_advs = port_advisories(env)
        # The DEPTH envelope, logged and not graded — see the module docstring.
        if "W-OVERLAP" in codes:
            rd = overlap_depths(g.get("advisories", []))
            pd = overlap_depths(port_advs)
            for pair in sorted(set(rd) & set(pd)):
                counts["overlap_depth_logged"] += 1
                depth_ratios.append((max(rd[pair], pd[pair])
                                     / max(min(rd[pair], pd[pair]), 1e-12),
                                     rel, pair, rd[pair], pd[pair]))
        want = adv_set(golden_advisories(g), codes)
        got = adv_set(port_advs, codes)
        # The verdict of `# aitna-ignore`, on each row that both sides have.
        key = lambda a: (a["code"], tuple(sorted(a["parts"])))
        ref_sup = {key(a): bool(a.get("suppressed")) for a in g.get("advisories", [])}
        port_sup = {key(a): False for a in env.get("advisories", [])}
        port_sup.update({key(a): True for a in env.get("silenced", [])})
        wrong = [k for k in sorted(set(ref_sup) & set(port_sup)) if ref_sup[k] != port_sup[k]]
        if wrong:
            counts["fail"] += 1
            findings.extend(f"{rel}: {c} on {list(p)} is {'' if ref_sup[c, p] else 'not '}"
                            f"silenced in the reference, and the port disagrees" for c, p in wrong)
            continue
        if want == got:
            counts["pass"] += 1
            continue
        unknown = []
        for code, parts in sorted(want - got):
            key = KNOWN_DIVERGENCES.get((rel, code, parts))
            if key:
                counts["known"] += 1
                seen_known.add((rel, code, parts))
                if verbose:
                    findings.append(f"{rel}: MISSING {code} on {list(parts)} "
                                    f"— KNOWN ({key})")
            else:
                unknown.append(f"{rel}: MISSING {code} on {list(parts)}")
        for code, parts in sorted(got - want):
            key = KNOWN_DIVERGENCES.get((rel, code, parts))
            if key:
                counts["known"] += 1
                seen_known.add((rel, code, parts))
                if verbose:
                    findings.append(f"{rel}: EXTRA   {code} on {list(parts)} "
                                    f"— KNOWN ({key})")
            else:
                unknown.append(f"{rel}: EXTRA   {code} on {list(parts)}")
        if unknown:
            counts["fail"] += 1
            findings.extend(unknown)
        else:
            counts["known_asset"] += 1
    if unavailable:
        findings.insert(0, f"every asset SKIPped: {unavailable}")
    elif only is None:
        # A pin that no longer fires is a gate failure, not a quiet win: the
        # reason it names has been fixed, so the entry must go.
        for key in sorted(corpus.in_scope(KNOWN_DIVERGENCES, rels) - seen_known):
            if KNOWN_DIVERGENCES[key] in HELD_WHEN_SILENT:
                continue            # both sides share the defect (see the class)
            counts["stale_known"] += 1
            findings.append(f"{key[0]}: STALE PIN {key[1]} on {list(key[2])} — "
                            f"the divergence is gone; delete the "
                            f"KNOWN_DIVERGENCES entry")
    if depth_ratios:
        depth_ratios.sort()
        band = depth_ratios[-1]
        mid = depth_ratios[len(depth_ratios) // 2]
        findings.append(
            f"W-OVERLAP depth envelope over {len(depth_ratios)} shared pairs: "
            f"ratio median {mid[0]:.3f}, worst {band[0]:.3f} on "
            f"{band[1]} {list(band[2])} ({band[3]:.5f} ref vs {band[4]:.5f} port)"
            f" — logged, not graded")
    return counts, findings


def live_clash(samples: int, only: str | None) -> int:
    """`--clash-samples N`: both kernels LIVE at another sample count, `W-CLASH`
    alone. The count is a PARAMETER of the contract, so the agreement must not
    depend on the default (TODO, the `W-CLASH` ruling). Grades nothing: it prints
    the shared rows and each side's own, with the port's rest depth, which names
    the class of the row. Needs Blender."""
    rels = [r for r in target_files() if only is None or only in r]
    os.environ["AITNA_CLASH_SAMPLES"] = f"{samples},{BOX_SAMPLES}"
    recs = run_bake(rels)
    envs, unavailable = rust_reviews(rels, [f"--clash-samples={samples},{BOX_SAMPLES},{NO_SEARCH}"])
    if unavailable:
        print(unavailable, file=sys.stderr)
        return 2
    both = 0
    for rel in rels:
        ref = {tuple(a["parts"]) for a in recs.get(rel, {}).get("advisories", [])
               if a["code"] == "W-CLASH"}
        port = {tuple(sorted(c["parts"])): c
                for c in envs.get(rel, {}).get("clashes", [])}
        both += len(ref & set(port))
        for pr in sorted(ref - set(port)):
            print(f"  {rel}: reference only {list(pr)}")
        for pr in sorted(set(port) - ref):
            c = port[pr]
            print(f"  {rel}: port only {list(pr)} depth {c['depth']:.5f}, "
                  f"rest {c['rest']:.5f}")
    print(f"W-CLASH at {samples} samples, tier {TIER}: {both} shared rows")
    return 0


def verdict(gate: bool, bad: list, stale_known: int, fail: int) -> int:
    """The exit code `main()` returns for the graded (non-`--update-baseline`,
    non-`--bake-*`) path, factored out so `selftest()` can pin its corners
    directly. A STALE PIN (`stale_known > 0` — a `KNOWN_DIVERGENCES` entry no
    longer observed) reddens BOTH the `--gate` ratchet and a bare report-mode
    run, aligned with `mesh_equiv.py` / `material_equiv.py` — see RESEARCH.md's
    mast_platform genus pin entry for the asymmetry this closes. `bad` is the
    `--gate` ratchet's own ledger (baseline regressions/right-way moves);
    `main()` already appends a stale-pin row to it before calling this, so a
    truthy `bad` covers the `--gate` side."""
    if gate:
        return 1 if bad else 0
    return 1 if (fail or stale_known) else 0


def report(counts: dict, findings: list, verbose: bool) -> None:
    print(f"geo_review_equiv — tier {TIER}, graded codes {', '.join(PORTED_CODES)}")
    for code, why in sorted(UNGRADED_CODES.items()):
        print(f"  (ungraded: {code} — {why})")
    for k in ("pass", "known_asset", "known", "fail", "skip", "ref_fail",
              "no_shape", "no_golden", "island_diff", "stale_known",
              "finish_excused", "component_diff", "component_ungraded",
              "overlap_depth_logged"):
        print(f"  {k:<11} {counts.get(k, 0)}")
    if findings and (verbose or counts.get("fail") or counts.get("no_golden")
                     or counts.get("stale_known")
                     or counts.get("component_diff")):
        print("\n".join(f"  {f}" for f in findings))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[1])
    ap.add_argument("--bake-goldens", action="store_true")
    ap.add_argument("--bake-check", action="store_true")
    ap.add_argument("--changed", action="store_true")
    ap.add_argument("--seed-cache", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--gate", action="store_true")
    ap.add_argument("--update-baseline", action="store_true")
    ap.add_argument("--only", default=None)
    ap.add_argument("--tier", default="standard", choices=list(TIERS),
                    help="which rung's golden tree to bake or grade")
    ap.add_argument("--verbose", action="store_true")
    ap.add_argument("--clash-samples", type=int, default=None,
                    help="grade nothing: run W-CLASH live on both sides at this "
                         "sample count (needs Blender)")
    a = ap.parse_args()
    configure_tier(a.tier)
    if a.clash_samples is not None:
        return live_clash(a.clash_samples, a.only)

    if a.selftest:
        from grammar_freeze import bake_cache as BC
        blunt = BC.selftest()
        # A STALE PIN must redden BOTH exit contracts (`verdict`, above) —
        # aligned with `mesh_equiv.py` / `material_equiv.py`'s selftests; see
        # RESEARCH.md's mast_platform genus pin entry for the incident this
        # guards against.
        if verdict(False, [], stale_known=1, fail=0) == 0:
            blunt.append("verdict(): a stale pin did not fail report mode")
        if verdict(True, ["stale_known 1 -> ERROR"], stale_known=1, fail=0) == 0:
            blunt.append("verdict(): a stale pin did not fail --gate mode")
        if verdict(False, [], stale_known=0, fail=0) != 0:
            blunt.append("verdict(): a clean sweep failed report mode")
        if verdict(True, [], stale_known=0, fail=0) != 0:
            blunt.append("verdict(): a clean sweep failed --gate mode")
        if blunt:
            print("geo_review_equiv BAKE-CACHE SELF-TEST FAILED:",
                  file=sys.stderr)
            for b in blunt:
                print(f"  * {b}", file=sys.stderr)
            return 2
        print("geo_review_equiv bake-cache + verdict self-test: OK")
        return 0
    if a.seed_cache:
        return seed_cache()
    if a.bake_goldens and a.changed:
        return bake_changed(a.only)
    if a.bake_goldens or a.bake_check:
        return bake_goldens(write=a.bake_goldens, only=a.only)

    counts, findings = grade(a.only, a.verbose)
    report(counts, findings, a.verbose)

    if corpus.daily():
        gaps = [tuple(f.split(": ", 1)) for f in findings if ": SKIP" in f or ": ref-fail" in f or ": NO GOLDEN" in f]
        gaps += corpus.old_reference(INDEX_PATH, stamp_hashes(target_files()))
        return corpus.daily_verdict(f"review {TIER}", counts.get("fail", 0) + counts.get("component_diff", 0), gaps,
                                    counts.get("stale_known", 0))

    if a.update_baseline:
        if a.only:
            print("--update-baseline needs the WHOLE sweep; drop --only",
                  file=sys.stderr)
            return 2
        if counts["skip"]:
            print(f"{counts['skip']} reviews did not come back from Rust; the baseline stays",
                  file=sys.stderr)
            return 1
        with open(BASELINE_PATH, "w") as fh:
            fh.write(json.dumps({
                "_": ("Committed ratchet for grammar_freeze/geo_review_equiv.py "
                      "--gate. Regenerate with: PYTHONPATH=. python3 "
                      "grammar_freeze/geo_review_equiv.py --update-baseline — then "
                      "COMMIT the diff. The unit is an ASSET at one review tier. "
                      "`island_diff` is a recorded measurement, not a verdict: it "
                      "counts assets whose contact-analysis island count differs "
                      "between the two kernels."),
                "tier": TIER,
                "codes": list(PORTED_CODES),
                # `pass` and the logged depths follow from the goldens, so they are no claim
                "counts": {k: v for k, v in counts.items() if k not in ("pass", "overlap_depth_logged")},
            }, indent=2, sort_keys=True) + "\n")
        print(f"baseline written: {BASELINE_PATH}")
        return 0

    # A STALE PIN (a `KNOWN_DIVERGENCES` entry no longer observed — `grade()`
    # already tallies it into `counts["stale_known"]` and lists each one in
    # `findings`) is an ERROR in BOTH exit contracts below, not merely a count
    # the baseline ratchet happens to notice. It is checked here explicitly,
    # not only via the ratchet's `want.items()` loop, so a baseline that omits
    # the `stale_known` key (or was written before this key existed) still
    # catches it — aligned with `mesh_equiv.py` / `material_equiv.py`; see
    # RESEARCH.md's mast_platform genus pin entry for why this asymmetry bit.
    stale_known = counts.get("stale_known", 0)
    if a.gate:
        if not os.path.exists(BASELINE_PATH):
            print("no baseline — write one with --update-baseline", file=sys.stderr)
            return 2
        with open(BASELINE_PATH) as fh:
            base = json.load(fh)
        if list(base.get("codes", [])) != list(PORTED_CODES):
            print(f"the graded code set moved ({base.get('codes')} -> "
                  f"{list(PORTED_CODES)}) — re-baseline deliberately", file=sys.stderr)
            return 1
        want = base.get("counts", {})
        bad = []
        for k, v in want.items():
            got = counts.get(k, 0)
            if k == "pass":
                if got < v:
                    bad.append(f"pass fell {v} -> {got}")
            elif got > v:
                bad.append(f"{k} rose {v} -> {got}")
            elif got != v:
                bad.append(f"{k} moved the RIGHT way {v} -> {got}; record it "
                           f"with --update-baseline")
        if stale_known and "stale_known" not in want:
            bad.append(f"stale_known {stale_known} — ERROR: a KNOWN_DIVERGENCES "
                       f"entry no longer fires (see findings above); delete it")
        if bad:
            print("GATE: " + "; ".join(bad), file=sys.stderr)
        else:
            print("GATE: on baseline")
        return verdict(True, bad, stale_known, counts.get("fail", 0))
    if stale_known:
        print(f"ERROR: {stale_known} stale KNOWN_DIVERGENCES pin(s) — see "
              f"findings above; delete the dead entry/entries", file=sys.stderr)
    return verdict(False, [], stale_known, counts.get("fail", 0))


if __name__ == "__main__":
    sys.exit(main())
