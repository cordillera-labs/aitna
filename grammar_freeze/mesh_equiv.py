#!/usr/bin/env python3
"""
mesh_equiv — the ε MESH differential: Blender-baked METRIC goldens vs the Rust realizer.

`ir_equiv` gates the port byte-exact up to the IR wire. This instrument gates the
tier BELOW that, where byte-exactness is physically unavailable:

  * Blender stores mesh coordinates in single precision, so no differential
    against a Blender-baked golden can claim better than ~1.2e-7 relative
    agreement, whatever kernel the port picks.
  * A different CSG kernel triangulates the SAME solid differently by design
    (`DECISIONS.md`, "Geometry backend: a MESH kernel"). Bug-for-bug Blender
    triangulation is a declared non-goal.

So the contract this file enforces is `mesh == denote(ir)` within ε, measured on
properties of the SOLID rather than of its triangulation. The metric set is
ratified (`DECISIONS.md`, "Realizer port: five Part-7 rulings ratified", Q-d):
volume, AABB, connected-component count, genus by Euler characteristic, and
sampled nearest-surface distances. **The goldens are METRIC VECTORS, never
meshes** — so CI and a contributor with no Blender can run the gate, and the
committed artifact stays reviewable.

    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py                 # the matrix
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --verbose       # + every SKIP/FAIL
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --gate          # ratchet, CI contract
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --update-baseline
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --selftest      # comparator teeth
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --timing-table  # + per-asset cost
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --timing-json FILE  # machine-readable
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --gate --incremental
        #   re-grade only assets whose inputs changed since the last recorded
        #   run (`grammar_freeze/incremental.py` — read its module docstring
        #   for the exact input list a cache key covers). `--update-baseline`
        #   ALWAYS forces a full sweep — this flag is silently dropped with it.

    # needs Blender 5.x; writes aitna/golden/mesh_equiv/
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-goldens
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-goldens --changed
    #   bake ONLY the assets whose input hash moved, then rebuild the index
    #   from the current enumeration (`grammar_freeze/bake_cache.py` — read
    #   its module docstring for the exact input list a hash covers)
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --seed-cache
    #   record the current input hashes against the EXISTING goldens without
    #   baking — a loud TRUST operation, see `bake_cache.py`
    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-check    # re-bake, diff, write nothing
    #   … --only SUBSTR          restrict to matching assets (debugging; never writes goldens)
    #   … --dump-meshes FILE     also dump the REFERENCE meshes in the `aitna realize
    #                            --json` contract, for the hook below

    # grade a candidate that is not the CLI (a wasm dump, or the reference's own
    # dump — which must come back all-PASS)
    AITNA_MESH_EQUIV_RUST_JSON=<file.ndjson> PYTHONPATH=. \
        python3 grammar_freeze/mesh_equiv.py --only <asset> --verbose


THE UNIT AND THE VERDICTS
-------------------------
The unit is a PART (one realized object of one asset's entry-point shape), named
`<repo-relpath>::<part>`. Per part the verdict is one of:

  * PASS     — every gated metric is inside its tolerance.
  * SKIP     — the Rust side produced no mesh for this part: the CLI has no
               `realize` subcommand yet, or it answered `error` for the asset or
               the part. Today the Rust realizer DOES NOT EXIST, so the committed
               baseline is all-SKIP. That is the intended starting state: the
               instrument lands BEFORE the meshing code (plan Part 6, step 1) and
               the port's progress is the SKIP count falling.
  * FAIL     — a gated metric is outside tolerance. Reported with the metric, both
               values, and the tolerance it broke.
  * ref-fail — the Blender REFERENCE could not realize the asset. Recorded by name
               in the golden index, never silently dropped (the `ir_equiv` rule).

Two asset-level counts sit beside those:

  * `partial` — the reference realized the asset with parts DROPPED at eval
    (`EVAL_SKIPS`). The model is incomplete, so its metrics describe less than the
    program denotes. Gated, so an evaluator regression cannot hide here.
  * `no-shape` — the corpus file declares no `shape` at all. Those are the
    library modules under `aitna/eval/programs/lib/` (materials, `fn` helpers).
    They denote no form, so there is nothing to realize and nothing to grade —
    which is NOT a reference failure and is not counted as one.


THE JSON CONTRACT FOR THE FUTURE `aitna realize --json`
-------------------------------------------------------
The Rust side emits the RAW MESH; this file computes the metrics from it. That is
the whole design rule: **one metric implementation**, so a divergence can never be
an artifact of two metric implementations disagreeing. A Rust-side metric vector
would put a second, unaudited copy of the volume/genus/probe code on the other
side of the gate it is supposed to grade.

    aitna realize --json <file.aitna>          → ONE JSON object on stdout
    aitna realize --json <dir>                 → NDJSON, one object per file
                                                 (the `compile --json` shape)

Success:

    {"aitna_realize": 1,
     "path": "aitna/eval/programs/access_panel.aitna",   # relative to the walked dir
     "shape": "access_panel",                            # the entry-point shape
     "parts": [
       {"name": "backing_plate",
        "positions": [x0,y0,z0, x1,y1,z1, ...],   # 3*V, f64, flat, WORLD space
        "triangles": [i0,i1,i2, ...]}             # 3*T, u32, flat, CCW seen from outside
     ]}

Asset the realizer cannot handle:

    {"aitna_realize": 1, "path": "...", "error": "unsupported: Geo::Bevel"}

One part the realizer cannot handle (the rest of the asset still grades):

    {"name": "shroud", "error": "unsupported: Geo::Weld{fillet}"}

Rules the contract fixes, each because a reader could otherwise choose wrong:

  1. **World space, rest pose.** Positions are already through the part transform
     and the rig's rest pose — the same space `render.build()` leaves in
     `matrix_world`. The instrument applies NO transform.
  2. **Outward winding.** Triangles wind counter-clockwise seen from outside the
     solid, so the divergence-theorem volume is POSITIVE. A negative-determinant
     transform must be compensated by reversing the winding, not left to the
     consumer (this file does exactly that on the Blender side).
  3. **Triangles only.** No quads, no n-gons. The realizer owns its own
     triangulation; the metrics are triangulation-invariant by construction.
  4. **f64 JSON numbers.** The Rust realizer computes in f64. Do NOT round to f32
     to "match Blender" — the f32 floor is the REFERENCE's limitation, and
     matching it would throw away precision the gate could otherwise use.
  5. **Part names match the reference's object names**, so `asset::part` is one
     key on both sides. A name the reference does not have is reported, not
     ignored.
  6. **Exit code 0 even when every asset errored.** An unported construct is a
     SKIP, not a CLI failure — same rule as `compile --json`.

`realize` being absent entirely (the CLI exits non-zero with a usage message) is
detected once, and every part becomes SKIP with that reason.


THE METRICS, AND THE TOLERANCE TABLE  (COORDINATOR REVIEW REQUIRED)
-------------------------------------------------------------------
`diag` below is the diagonal LENGTH of the reference part's AABB — the part's own
scale, so every tolerance is scale-relative and no asset needs a hand-tuned number.

  metric        gated  tolerance                     why this number
  -----------   -----  ---------------------------   --------------------------------
  volume        yes    |V_ref| * 1e-4,               A retriangulation of the same
                       floor 1e-9 * diag**3          surface changes the divergence
                                                     integral by EXACTLY zero, so a
                                                     different kernel is not a source
                                                     of volume error. The real sources
                                                     are f32 golden storage (~1.2e-7
                                                     relative) and the seam vertices a
                                                     different exact-arithmetic boolean
                                                     places at slightly different
                                                     intersections. 1e-4 is ~3 orders
                                                     above that floor. The floor term
                                                     keeps a near-zero-volume open
                                                     shell from demanding infinite
                                                     relative precision.
  aabb          yes    1e-5 * diag (absolute,        An AABB is a MAX over coordinates:
                       per component)                no accumulation, so f32 storage is
                                                     the only error term. 1e-5*diag is
                                                     ~80x that, which is slack for a
                                                     boolean placing one seam vertex a
                                                     hair outside the reference hull.
  components    yes    exact                         integer topology
  closed        yes    exact                         integer topology (every edge used
                                                     exactly twice, welded)
  genus         yes    exact, compared ONLY when      integer topology; an open shell has
                       both sides are `closed`       no genus, so comparing one would be
                                                     comparing two nulls
  probe_dist    yes    1e-4 * diag (absolute,        A nearest-surface distance is a
                       per probe)                    first-order function of surface
                                                     POSITION, which is exactly what a
                                                     shape divergence moves. 1e-4*diag
                                                     is 0.01% of the part and ~800x the
                                                     f32 floor. It is deliberately NOT
                                                     as loose as the volume tolerance:
                                                     volume absorbs seam
                                                     retriangulation, a probe distance
                                                     does not.
  ref_tris      NO     recorded only                 Triangulation is kernel-dependent
  ref_verts     NO     recorded only                 by ratified decision. Recorded for
                                                     review context (a golden whose
                                                     triangle count moved 100x is worth
                                                     a look) but NEVER gated.

Calibration reference: `test_geo.py`'s relief raycast oracle uses 2e-3
(`test_relief_fuzz`). Every tolerance here is TIGHTER, on purpose — that oracle
compares a sampled raycast against an analytic formula, while this compares two
meshes of one solid.

One class of divergence is NOT the port's: `REFERENCE_UNSTABLE` names parts whose
INTEGER topology metrics Blender itself does not reproduce run to run (measured,
not assumed — see that dict's comment). Volume, AABB and the probe distances stay
gated on them; only the integers are excused, by name, with the reason.

Expected first occupants of `KNOWN_DIVERGENCES`: the SDF trio (`weld … fillet:`,
`smoothmin`, closed-solid `offset` — 21/2/2 corpus uses). The reference runs them
as hand-rolled Geometry-Nodes SDF pipelines; the port runs its own grid +
`fast-surface-nets` (Q-c). Two different isosurface extractions of one implicit
field agree in TOPOLOGY, not to 1e-4 in volume. Those are a pinned, reviewed,
per-part waiver — not a reason to loosen the table for every asset.


THE SAMPLING RECIPE (canonical, deterministic, no RNG)
------------------------------------------------------
Metrics are computed Python-side from whatever mesh each side supplies, so the
recipe only has to be deterministic WITHIN Python. It is specified anyway, exactly
as the sampler's recipe is (`DECISIONS.md`, "the line between an EXTENT and a
SAMPLER"), so a future Rust twin can reproduce it.

  1. The probe BOX is the reference part's AABB, inflated on every side by
     `0.05 * diag`. `diag == 0` (a degenerate part) uses a unit box.
  2. The box is COMMITTED in the golden as `probe_box`. Both sides probe the SAME
     points: the candidate's metrics are computed against the GOLDEN's box, never
     against the candidate's own AABB. A candidate whose AABB moved must show that
     movement in `aabb` and in the probe distances, not silently re-site the
     probes.
  3. Probe k (k = 1 … 64) is the Halton point `(H(k,2), H(k,3), H(k,5))` mapped
     affinely into the box. Halton is deterministic, seedless, and low-discrepancy,
     so 64 points cover the box far more evenly than 64 pseudo-random ones.
  4. `probe_dist[k]` is the UNSIGNED distance from probe k to the nearest point on
     the nearest triangle (exact point-triangle distance, no surface sampling).
     Unsigned, not signed: an open shell has no inside, and a sign flip would make
     the metric discontinuous across a thin wall for no gain.
  5. Vertices are welded at `1e-6 * max(diag, 1.0)` before the topology metrics,
     by grid bucket plus a 26-neighbour search, so a boolean's coincident-but-
     unshared vertices count as one. Welding is topology-only; volume, AABB and
     the probe distances read the RAW triangles.

`recipe` in `aitna/golden/mesh_equiv/index.json` pins every constant above. A
change there is a one-line diff that invalidates every golden visibly.


THE GOLDEN LAYOUT, AND WHY IT IS ONE FILE PER ASSET
----------------------------------------------------
`aitna/golden/mesh_equiv/<slug>.json`, one per asset, plus `index.json`.

One 290-asset manifest would make every re-bake a 290-asset diff, and would put
each asset's history behind one shared blame line. Per-asset files mean a re-bake
that moves one asset produces a ONE-FILE diff, which is the review surface. The
index carries only what is genuinely global: the asset list, the ref-fails with
their reasons, the partial assets, and the recipe constants.


THE RATCHET
-----------
`grammar_freeze/mesh_equiv_baseline.json` pins the counts. `--gate` exits non-zero
on movement in EITHER direction: a wrong-way move is a regression, and a right-way
move must be RECORDED (`--update-baseline`) rather than silently absorbed. This is
`ir_equiv`'s discipline, and it is the reason the port's progress is measurable.

A `mesh_equiv_gate.rs` twin of `rust/aitna-cli/tests/ir_equiv_gate.rs` is future
work — it belongs in the commit that lands `aitna realize`.

A resolved Rust binary must be NEWER than `rust/**` (`rust_bin.assert_fresh`);
a stale one is refused with exit 2, for the reason that file documents.
"""
from __future__ import annotations

import glob
import json
import math
import os
import subprocess
import sys
import tempfile
import time

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Every asset the differential covers — the real-asset set, the same corpus
# `ir_equiv` grades.
TARGET_GLOBS = ("aitna/eval/programs/**/*.aitna", "aitna/gallery/**/*.aitna")

GOLDEN_DIR = os.path.join(REPO, "aitna", "golden", "mesh_equiv")
INDEX_PATH = os.path.join(GOLDEN_DIR, "index.json")
BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "mesh_equiv_baseline.json")

# ---------------------------------------------------------------- the recipe
N_PROBES = 64
HALTON_BASES = (2, 3, 5)
PROBE_INFLATE = 0.05          # of the AABB diagonal, per side
WELD_REL = 1.0e-6             # of max(diag, 1.0)
ROUND_SIG = 9                 # significant decimal digits stored in a golden

# ------------------------------------------------------------- the tolerances
# COORDINATOR-REVIEWED. See the module docstring's tolerance table for the
# reasoning behind each number; changing one here is a change to the contract.
TOL_VOLUME_REL = 1.0e-4
TOL_VOLUME_FLOOR_REL = 1.0e-9   # times diag**3
TOL_AABB_REL = 1.0e-5           # times diag
TOL_PROBE_REL = 1.0e-4          # times diag

# A metric divergence that is an OPEN DESIGN QUESTION rather than a port bug is
# pinned here by exact key so it cannot hide inside the FAIL count, and so a pin
# that stops firing is itself reported. (rel, part, metric) -> why.
# Expected first occupants: the SDF trio (see the docstring).
# First occupants (2026-08-03, the P4 boolean port): the CONTACT-RETENTION
# class. In `a ∪ b` where the operands share no volume and meet on a face of
# positive area, Blender's f32 EXACT solver RETAINS the interior contact face
# (two components, the wall still inside); the exact kernel dissolves it (one
# solid). The retention is a single-precision accident, not a semantic: the
# SAME source shape (`sensor_mast_array`'s `head`) bakes to 2 components in
# one pose and 1 in the other, and no port-side rule reproduces both
# (measured — a "concatenate when disjoint" law fixes one part and breaks
# four others). The kernel's answer is the mathematically sound union, so the
# pin excuses the reference's artifact, per metric: the integer topology on
# all five parts, plus `probe_dist` on the two parts where a probe point
# reads the retained interior wall itself (probe 60 of `lower_pod__pan_base`
# sits 0.0056 above the z=1.44 contact plane — the golden records the wall's
# distance to six figures). Volume and AABB stay gated on every one.
_CONTACT_RETENTION = ("a ∪ b joined on a positive-area contact face with no "
                      "shared volume — Blender's f32 EXACT solver retains the "
                      "interior face, the exact kernel dissolves it")
KNOWN_DIVERGENCES: dict[tuple[str, str, str], str] = {
    ("aitna/eval/programs/gondola_line.aitna", "gondola", "components"):
        _CONTACT_RETENTION,
    ("aitna/eval/programs/gondola_line.aitna", "gondola", "euler"):
        _CONTACT_RETENTION,
    ("aitna/eval/programs/hangar_lamp.aitna", "arms__0__arm_assembly",
     "components"): _CONTACT_RETENTION,
    ("aitna/eval/programs/hangar_lamp.aitna", "arms__0__arm_assembly",
     "euler"): _CONTACT_RETENTION,
    ("aitna/eval/programs/hangar_lamp.aitna", "arms__1__arm_assembly",
     "components"): _CONTACT_RETENTION,
    ("aitna/eval/programs/hangar_lamp.aitna", "arms__1__arm_assembly",
     "euler"): _CONTACT_RETENTION,
    ("aitna/eval/programs/sensor_mast_array.aitna", "mast",
     "components"): _CONTACT_RETENTION,
    ("aitna/eval/programs/sensor_mast_array.aitna", "mast",
     "euler"): _CONTACT_RETENTION,
    ("aitna/eval/programs/sensor_mast_array.aitna", "lower_pod__pan_base",
     "components"): _CONTACT_RETENTION,
    ("aitna/eval/programs/sensor_mast_array.aitna", "lower_pod__pan_base",
     "euler"): _CONTACT_RETENTION,
    ("aitna/eval/programs/sensor_mast_array.aitna", "lower_pod__pan_base",
     "probe_dist"):
        _CONTACT_RETENTION + " (probe 60 reads the retained wall)",
    ("aitna/eval/programs/sensor_mast_array.aitna", "upper_pod__head",
     "components"): _CONTACT_RETENTION,
    ("aitna/eval/programs/sensor_mast_array.aitna", "upper_pod__head",
     "euler"): _CONTACT_RETENTION,
    ("aitna/eval/programs/sensor_mast_array.aitna", "upper_pod__head",
     "probe_dist"):
        _CONTACT_RETENTION + " (probe 12 reads the retained wall)",
}

# Second wave (2026-08-03, the P5b bevel/merge port) — four reviewed classes,
# each with its measured evidence in the P5b report, RESEARCH and TECH_DEBT.
# R1/R2 are PORT-side method limits with recorded exits; R3/R4 are
# reference-side artifacts.
_BEV_R1 = ("round-bevel vertex patch: Blender's ADJ patch is an unpublished "
           "parameterisation; the port reproduces the SURFACE at the measured "
           "segments/2 density trade — TECH_DEBT has the exit")
_BEV_R2 = ("bevel termination at a boolean seam: the reference also stops a "
           "bevel where the FACE runs out, the port only where the adjacent "
           "edge is unbeveled (2 verts of 80 on lib/turret::body) — "
           "TECH_DEBT has the exit")
_BEV_R3 = ("Sweep{Edges} polyline split follows CPython set iteration order "
           "in the reference — not reproducible from the geometry (RESEARCH)")
_BEV_R4 = ("Bridge on a coplanar cap pair: the probe reads the flat band the "
           "reference deleted; volume and AABB exact (RESEARCH)")
# R5 (the scan_pylon_cluster dish OPEN defect) is CLOSED 2026-08-05: the
# cavity-winding fix landed on both sides (realize.py d068968 + csg.rs), the
# goldens rebaked, and the volume/components/euler pins went stale. The
# residual aabb/probe_dist divergence on the dish is the R1 round-bevel
# patch, the same as this asset's head_assembly.
_BEVEL_WAVE = {
    ('aitna/eval/programs/boundary_probe.aitna', 'nut_round', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/boundary_probe.aitna', 'nut_round', 'volume'): _BEV_R1,
    ('aitna/eval/programs/chalice.aitna', 'foot', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/chalice.aitna', 'foot', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/chalice.aitna', 'foot', 'volume'): _BEV_R1,
    ('aitna/eval/programs/debris_field.aitna', 'rocks', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/debris_field.aitna', 'rocks', 'volume'): _BEV_R1,
    ('aitna/eval/programs/dish_sensor_bowl.aitna', 'bowl', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/edges_probe.aitna', 'conduit', 'components'): _BEV_R3,
    ('aitna/eval/programs/edges_probe.aitna', 'conduit', 'euler'): _BEV_R3,
    ('aitna/eval/programs/edges_probe.aitna', 'conduit', 'genus'): _BEV_R3,
    ('aitna/eval/programs/edges_probe.aitna', 'conduit', 'probe_dist'): _BEV_R3,
    ('aitna/eval/programs/edges_probe.aitna', 'conduit', 'volume'): _BEV_R3,
    ('aitna/eval/programs/hexapod.aitna', 'body', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/hexapod.aitna', 'body', 'volume'): _BEV_R1,
    ('aitna/eval/programs/hologram_conduit_cube.aitna', 'conduit', 'components'): _BEV_R3,
    ('aitna/eval/programs/hologram_conduit_cube.aitna', 'conduit', 'euler'): _BEV_R3,
    ('aitna/eval/programs/hologram_conduit_cube.aitna', 'conduit', 'genus'): _BEV_R3,
    ('aitna/eval/programs/hologram_conduit_cube.aitna', 'conduit', 'probe_dist'): _BEV_R3,
    ('aitna/eval/programs/instrument_console.aitna', 'cabinet', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/iris_hatch.aitna', 'blade_ring', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/iris_hatch.aitna', 'blade_ring', 'components'): _BEV_R2,
    ('aitna/eval/programs/iris_hatch.aitna', 'blade_ring', 'euler'): _BEV_R2,
    ('aitna/eval/programs/iris_hatch.aitna', 'blade_ring', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/iris_hatch.aitna', 'blade_ring', 'volume'): _BEV_R2,
    ('aitna/eval/programs/iris_hatch.aitna', 'housing', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/iris_hatch.aitna', 'housing', 'volume'): _BEV_R2,
    ('aitna/eval/programs/lib/turret.aitna', 'body', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/lib/turret.aitna', 'body', 'volume'): _BEV_R2,
    ('aitna/eval/programs/maintenance_gantry.aitna', 'upper__arm__boom', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/maintenance_gantry.aitna', 'upper__arm__boom', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/maintenance_gantry.aitna', 'upper__arm__boom', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_0', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_0', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_1', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_2', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_2', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_2', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_3', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_3', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_3', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_4', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_4', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_5', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_6', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_6', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_6', 'volume'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_7', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_7', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/nautilus_ornament.aitna', 'chamber_7', 'volume'): _BEV_R1,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__0__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__0__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__1__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__1__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__2__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__2__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__3__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_a__3__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__0__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__0__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__0__limb', 'volume'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__1__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__1__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__1__limb', 'volume'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__2__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__2__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__2__limb', 'volume'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__3__limb', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__3__limb', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/octopod_strider.aitna', 'legs_b__3__limb', 'volume'): _BEV_R2,
    ('aitna/eval/programs/orbital_ring.aitna', 'pods', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/orbital_ring.aitna', 'pods', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/orbital_ring.aitna', 'pods', 'volume'): _BEV_R1,
    ('aitna/eval/programs/scan_pylon_cluster.aitna', 'dish', 'aabb'): _BEV_R1,
    ('aitna/eval/programs/scan_pylon_cluster.aitna', 'dish', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/scan_pylon_cluster.aitna', 'head_assembly', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/scan_pylon_cluster.aitna', 'head_assembly', 'volume'): _BEV_R1,
    ('aitna/eval/programs/spaceship_patrol.aitna', 'dish__pedestal', 'components'): _BEV_R2,
    ('aitna/eval/programs/spaceship_patrol.aitna', 'dish__pedestal', 'euler'): _BEV_R2,
    ('aitna/eval/programs/spaceship_patrol.aitna', 'dish__pedestal', 'volume'): _BEV_R2,
    ('aitna/eval/programs/spaceship_patrol.aitna', 'gun__body', 'probe_dist'): _BEV_R2,
    ('aitna/eval/programs/spaceship_patrol.aitna', 'gun__body', 'volume'): _BEV_R2,
    ('aitna/eval/programs/spaceship_patrol.aitna', 'hull_body', 'aabb'): _BEV_R2,
    ('aitna/eval/programs/tank_bridge.aitna', 'crossover', 'probe_dist'): _BEV_R4,
    ('aitna/eval/programs/wall_hook.aitna', 'body', 'probe_dist'): _BEV_R1,
    ('aitna/eval/programs/wall_hook.aitna', 'body', 'volume'): _BEV_R1,
}
KNOWN_DIVERGENCES.update(_BEVEL_WAVE)

# --------------------------------------------------------------------------
# The SDF wave (2026-08-05, plan Part 6): the trio (`weld … fillet:`,
# `smoothmin`, closed-solid `offset`) plus the weld `_join`-parity fallout.
# Five reviewed classes, every number below MEASURED on the graded run.
# S1 is the docstring's reserved treatment: two isosurface extractions of
# one implicit field (reference = OpenVDB voxel remesh, port = own grid +
# fast-surface-nets, ruling Q-c) agree in topology, not to 1e-4 in volume —
# the measured spread is 6e-4..1e-2 relative, with sub-voxel aabb/probe
# residuals. S5 is an OPEN reference defect kept visible in TODO, pinned so
# FAIL 0 keeps meaning "no NEW divergence", not to close it.
_SDF_S1 = ("SDF discretization (ruling Q-c): two isosurface extractions of "
           "one implicit field — reference OpenVDB remesh vs the port's grid "
           "+ fast-surface-nets. Volume 6e-4..1e-2 rel, aabb/probe sub-voxel")
_SDF_S2 = ("weld concatenation through the reference's overlap-preserving "
           "solver: the reference boolean keeps the doubled interior of a "
           "self-overlapping `_join` operand, the port's operand is the "
           "regularized union of the weld leaves (ruling A). weld_probe::cut "
           "measured Δ = the cube∩cyl overlap EXACTLY. (gear_spinner_beacon's "
           "gear was the second instance; its re-author gave every added "
           "feature a real overlap with its host, and the divergence went "
           "away — a tangential weld leaf is what fed the doubled interior.)")
_SDF_S3 = ("golden wrong by construction: exact arithmetic on the stacked "
           "slabs gives 8.20224 = the port's answer bit-for-bit; Blender's "
           "EXACT union collapsed the exactly-coincident slab stack to "
           "2.56224 — the coincident-face-contact class, 4th instance")
_SDF_S4 = ("tangent contact: the exact kernel keeps the vane/drum shells "
           "disjoint (6 components) where Blender's f32 EXACT solver fuses "
           "them (2); volume and probes agree")
_SDF_S5 = ("OPEN DEFECT (not a waiver of record): the reference realizes "
           "the cleats to NOTHING (golden volume 0, components 0) — a `∖` "
           "with a self-intersecting concatenated cutter kills the part in "
           "Blender; the port's cleat is a closed euler-2 prism at the "
           "exact profile volume 7.1087e-05 — TODO 'conveyor_curved cleats'")
_SDF_WAVE = {}
for _p in ("cleat_0", "cleat_1", "cleat_2", "cleat_3",
           "cleat_4", "cleat_5", "cleat_6", "cleat_7"):
    for _m in ("volume", "aabb", "components", "closed", "euler", "probe_dist"):
        _SDF_WAVE[('aitna/eval/programs/conveyor_curved.aitna', _p, _m)] = _SDF_S5
for _p, _ms in (
    ("blended", ("volume", "aabb", "probe_dist")),
    ("chained", ("volume", "aabb", "closed", "probe_dist")),
    ("default_k", ("volume", "aabb", "probe_dist")),
    ("piped", ("volume", "aabb", "probe_dist")),
    ("zero_k", ("volume", "aabb", "probe_dist")),
):
    for _m in _ms:
        _SDF_WAVE[('aitna/eval/programs/smoothmin_probe.aitna', _p, _m)] = _SDF_S1
for _rel, _p, _ms, _r in (
    ('aitna/eval/programs/coral_heatsink.aitna', 'coral',
     ("volume", "aabb", "closed", "probe_dist"), _SDF_S1),
    ('aitna/eval/programs/offset_probe.aitna', 'grown',
     ("volume", "probe_dist"), _SDF_S1),
    ('aitna/eval/programs/offset_probe.aitna', 'grown_piped',
     ("volume", "probe_dist"), _SDF_S1),
    ('aitna/eval/programs/offset_probe.aitna', 'nested',
     ("volume", "probe_dist"), _SDF_S1),
    ('aitna/eval/programs/offset_probe.aitna', 'shrunk',
     ("volume", "aabb", "probe_dist"), _SDF_S1),
    ('aitna/eval/programs/weld_probe.aitna', 'filleted',
     ("volume", "probe_dist"), _SDF_S1),
    ('aitna/eval/programs/weld_probe.aitna', 'piped',
     ("volume", "aabb", "probe_dist"), _SDF_S1),
    ('aitna/eval/programs/weld_probe.aitna', 'cut',
     ("volume", "components", "euler", "probe_dist"), _SDF_S2),
    ('aitna/eval/programs/tower_crane.aitna', 'base_static',
     ("volume", "aabb", "closed", "euler", "probe_dist"), _SDF_S3),
    ('aitna/eval/programs/scanner_pylon.aitna', 'head',
     ("components", "closed", "euler"), _SDF_S4),
):
    for _m in _ms:
        _SDF_WAVE[(_rel, _p, _m)] = _r
KNOWN_DIVERGENCES.update(_SDF_WAVE)

# --------------------------------------------------------------------------
# The fracture wave (2026-08-05): the voronoi/poisson refusal lifted after
# the reference's `_convex_cell` cap-per-cut fix and the golden rebake.
# 5 of 9 parts PASS outright. The residue is one cause in two shapes: the
# reference builds each cell with `bmesh.ops.bisect_plane` (f32, leaves
# construction vertices on faces), the port clips the exact polytope — two
# CORRECT constructions of the same cell with different internal
# vertex/edge sets. Volumes agree (kerf-0 tiling exact on both sides).
_FRC_F1 = ("two correct cell constructions: bisect_plane leaves extra "
           "construction vertices the exact clipper does not, so the "
           "integer counts (and one sampled distance on shattered_boulder) "
           "differ while volume and shape agree — the kerf-0 probes tile "
           "their block exactly on BOTH sides")
_FRC_F2 = ("downstream trace of the construction difference: `cracks` "
           "sweeps edges(shards), and the two constructions' shard EDGE "
           "SETS differ, so the swept tube network differs in detail "
           "(volume +5.4%, one probe) — the shards themselves PASS")
_FRACTURE_WAVE = {
    ('aitna/eval/programs/fracture_probe.aitna', 'tie_down', 'euler'): _FRC_F1,
    ('aitna/eval/programs/fracture_probe.aitna', 'tie_up', 'euler'): _FRC_F1,
    ('aitna/eval/programs/shattered_boulder.aitna', 'fragments', 'probe_dist'): _FRC_F1,
    ('aitna/gallery/riven_monolith.aitna', 'cracks', 'volume'): _FRC_F2,
    ('aitna/gallery/riven_monolith.aitna', 'cracks', 'closed'): _FRC_F2,
    ('aitna/gallery/riven_monolith.aitna', 'cracks', 'euler'): _FRC_F2,
    ('aitna/gallery/riven_monolith.aitna', 'cracks', 'probe_dist'): _FRC_F2,
}
KNOWN_DIVERGENCES.update(_FRACTURE_WAVE)

# --------------------------------------------------------------------------
# sensor_dome (2026-08-06, the corpus zero-lint pass): the W-REVOLVE-FLAT
# fix stood the sector profile up into XZ (`rotx(pi / 2)`) so `revolve(tau)`
# sweeps a true hemisphere. One edge of that profile — apex (0,0,r) to
# origin (0,0,0) — lies exactly ON the Z rotation axis, so its sweep is a
# degenerate zero-area cap. Blender's SCREW modifier (`use_merge_vertices`)
# merges each step's RING neighbours but does not collapse the N copies of
# an axis-point into one vertex, leaving a small unwelded gap at the pole
# (`closed: false`, one probe reading the gap: golden 0.0027, port 0.178).
# The port's revolve welds the pole correctly (0 boundary edges, confirmed
# by hand: every edge of the 1440-triangle mesh is shared by exactly 2
# faces) — the reference is the one with the defect here, not the port.
_REVOLVE_POLE_WELD = ("SCREW-modifier pole gap: a revolve profile edge on "
                      "the rotation axis degenerates to a zero-area cap; "
                      "Blender's SCREW leaves the N axis-point copies "
                      "unwelded there, the port's revolve merges them — "
                      "the port is the correct closed solid")
KNOWN_DIVERGENCES.update({
    ('aitna/eval/programs/sensor_dome.aitna', 'dome_body', 'probe_dist'):
        _REVOLVE_POLE_WELD + " (probe 36 reads the pole gap)",
})

# --------------------------------------------------------------------------
# The pinch-gate wave (2026-08-06): `csg::gated()` stopped welding a pinch
# away, so `yellow_super` grades for the first time — and its golden is
# wrong by construction. A re-bake does not help: Blender reproduces the
# collapse every time.
_PINCH_W1 = ("golden wrong by construction: Blender's EXACT union collapsed "
             "the exactly-coincident apex_frame face contact at z = 12 — the "
             "coincident-face-contact class, 5th instance (see base_static in "
             "this same asset). Evidence: port volume MINUS apex_frame = "
             "1.96367229 vs golden whole-part 1.96367114 (1.1e-6 apart, inside "
             "the gate); apex_frame alone = 0.263316 and the port's whole part "
             "= 1.963672 + 0.263316; golden aabb max.z = 15.6065817 is the "
             "apex STRUT tip — the apex cube's top at 15.72 is absent from "
             "the golden and present in the port")
for _m in ("volume", "aabb", "closed", "euler", "probe_dist"):
    KNOWN_DIVERGENCES[
        ('aitna/eval/programs/tower_crane.aitna', 'yellow_super', _m)
    ] = _PINCH_W1

# The integer topology metrics. Exact by nature — and therefore the ones a
# nondeterministic REFERENCE breaks first.
TOPOLOGY = ("components", "closed", "euler", "genus")

# Parts whose TOPOLOGY metrics the REFERENCE does not reproduce run to run.
# This is not a port divergence and not a tolerance question: `--bake-check`
# measured it directly — three bakes of `fuel_depot` in a row gave `tank_left`
# 1390/1392/1390 triangles and `closed` False/True/False, and `tank_right` and
# `tank_left` disagree WITHIN one bake although they are the same solid
# translated. Volume moves by 3e-5 relative across those bakes, which is inside
# the volume tolerance; `closed` and `euler` are integers, so they flip.
#
# The cause is in the source: `tank_capsule = tank_body ∪ tank_cap_pos ∪
# tank_cap_neg` unions a cylinder with two caps that are EXACTLY tangent at its
# ends — the near-degenerate boolean class RESEARCH.md already records for
# Blender's EXACT solver. Volume, AABB and the probe distances stay gated for
# these parts; only the integers are excused, by name, with this reason.
#
# A pin here is EVIDENCE, not an excuse: it is one of the concrete reasons the
# ratified kernel swap exists (`manifold` guarantees deterministic, watertight
# boolean output on exactly this input class). When the port lands, re-measure —
# a pin that the port makes unnecessary should be deleted.
REFERENCE_UNSTABLE: dict[tuple[str, str], str] = {
    ("aitna/eval/programs/fuel_depot.aitna", "tank_left"):
        "cylinder ∪ tangent caps — Blender's EXACT boolean is nondeterministic here",
    ("aitna/eval/programs/fuel_depot.aitna", "tank_right"):
        "cylinder ∪ tangent caps — Blender's EXACT boolean is nondeterministic here",
}


def excused(rel: str, part: str, metric: str) -> str | None:
    """The reason `metric` is not gated for this part, or None."""
    why = REFERENCE_UNSTABLE.get((rel, part))
    return why if (why is not None and metric in TOPOLOGY) else None


def target_files() -> list[str]:
    files: set[str] = set()
    for g in TARGET_GLOBS:
        files |= set(glob.glob(os.path.join(REPO, g), recursive=True))
    return sorted(os.path.relpath(f, REPO) for f in files)


def slug_of(rel: str) -> str:
    """`aitna/eval/programs/x.aitna` -> `eval__programs__x`. Flat, collision-free
    (the separator cannot appear in a path component), and sorts by directory."""
    r = rel[len("aitna/"):] if rel.startswith("aitna/") else rel
    if r.endswith(".aitna"):
        r = r[:-len(".aitna")]
    return r.replace("/", "__")


# =============================================================== metric core ==
# Pure Python, stdlib only. This is THE metric implementation: the Blender bake
# feeds it world-space triangles, and the Rust side feeds it the triangles
# `aitna realize --json` emitted. Neither side computes a metric of its own.

def _round_sig(x: float, sig: int = ROUND_SIG) -> float:
    """`x` to `sig` significant decimal digits, with -0.0 normalized to 0.0.
    Goldens store rounded values so the committed JSON is readable and stable;
    the rounding is ~4 orders below the tightest tolerance, so it cannot decide a
    verdict."""
    if x == 0.0 or not math.isfinite(x):
        return 0.0 if x == 0.0 else x
    d = sig - int(math.floor(math.log10(abs(x)))) - 1
    r = round(x, d)
    return 0.0 if r == 0.0 else r


def halton(i: int, base: int) -> float:
    """The i-th Halton point in `base` (i >= 1). Seedless and deterministic."""
    f, r = 1.0, 0.0
    while i > 0:
        f /= base
        r += f * (i % base)
        i //= base
    return r


def probe_points(box: list[float], n: int = N_PROBES) -> list[tuple]:
    """The `n` canonical probe points inside `box` = [lo0,lo1,lo2,hi0,hi1,hi2]."""
    lo, hi = box[:3], box[3:]
    span = [hi[a] - lo[a] for a in range(3)]
    return [tuple(lo[a] + halton(k, HALTON_BASES[a]) * span[a] for a in range(3))
            for k in range(1, n + 1)]


def probe_box_for(aabb: list[float]) -> list[float]:
    """The canonical probe box: the AABB inflated by `PROBE_INFLATE * diag` per
    side. A degenerate part (diag 0) gets a unit box around its point."""
    lo, hi = aabb[:3], aabb[3:]
    diag = math.sqrt(sum((hi[a] - lo[a]) ** 2 for a in range(3)))
    pad = PROBE_INFLATE * diag if diag > 0.0 else 0.5
    return [lo[a] - pad for a in range(3)] + [hi[a] + pad for a in range(3)]


def _closest_sq(p, a, b, c) -> float:
    """Squared distance from point `p` to triangle `abc` (Ericson's closest-point
    on a triangle, region by region — exact, no iteration)."""
    px, py, pz = p
    ax, ay, az = a
    bx, by, bz = b
    cx, cy, cz = c
    abx, aby, abz = bx - ax, by - ay, bz - az
    acx, acy, acz = cx - ax, cy - ay, cz - az
    apx, apy, apz = px - ax, py - ay, pz - az
    d1 = abx * apx + aby * apy + abz * apz
    d2 = acx * apx + acy * apy + acz * apz
    if d1 <= 0.0 and d2 <= 0.0:
        return apx * apx + apy * apy + apz * apz
    bpx, bpy, bpz = px - bx, py - by, pz - bz
    d3 = abx * bpx + aby * bpy + abz * bpz
    d4 = acx * bpx + acy * bpy + acz * bpz
    if d3 >= 0.0 and d4 <= d3:
        return bpx * bpx + bpy * bpy + bpz * bpz
    vc = d1 * d4 - d3 * d2
    if vc <= 0.0 and d1 >= 0.0 and d3 <= 0.0:
        v = d1 / (d1 - d3) if d1 != d3 else 0.0
        qx, qy, qz = apx - v * abx, apy - v * aby, apz - v * abz
        return qx * qx + qy * qy + qz * qz
    cpx, cpy, cpz = px - cx, py - cy, pz - cz
    d5 = abx * cpx + aby * cpy + abz * cpz
    d6 = acx * cpx + acy * cpy + acz * cpz
    if d6 >= 0.0 and d5 <= d6:
        return cpx * cpx + cpy * cpy + cpz * cpz
    vb = d5 * d2 - d1 * d6
    if vb <= 0.0 and d2 >= 0.0 and d6 <= 0.0:
        w = d2 / (d2 - d6) if d2 != d6 else 0.0
        qx, qy, qz = apx - w * acx, apy - w * acy, apz - w * acz
        return qx * qx + qy * qy + qz * qz
    va = d3 * d6 - d5 * d4
    dd, ee = d4 - d3, d5 - d6
    if va <= 0.0 and dd >= 0.0 and ee >= 0.0:
        w = dd / (dd + ee) if (dd + ee) != 0.0 else 0.0
        qx = bpx - w * (cx - bx)
        qy = bpy - w * (cy - by)
        qz = bpz - w * (cz - bz)
        return qx * qx + qy * qy + qz * qz
    den = va + vb + vc
    if den == 0.0:
        return apx * apx + apy * apy + apz * apz
    v, w = vb / den, vc / den
    qx = apx - (v * abx + w * acx)
    qy = apy - (v * aby + w * acy)
    qz = apz - (v * abz + w * acz)
    return qx * qx + qy * qy + qz * qz


class _TriGrid:
    """A uniform grid over triangle AABBs, for nearest-surface queries.

    Brute force is 64 probes x T triangles; the corpus has parts in the tens of
    thousands of triangles, so brute force is minutes per asset in Python. The
    grid turns each query into a handful of cells, and the ring expansion carries
    a sound lower bound, so the answer is EXACT — this is an acceleration, not an
    approximation."""

    BRUTE_MAX = 512      # below this the grid costs more than it saves
    SPREAD_MAX = 27      # a triangle spanning more cells than this goes in `big`

    def __init__(self, verts, tris):
        self.verts = verts
        self.tris = tris
        self.brute = len(tris) <= self.BRUTE_MAX
        if self.brute:
            return
        lo = [min(v[a] for v in verts) for a in range(3)]
        hi = [max(v[a] for v in verts) for a in range(3)]
        res = max(1, min(48, int((len(tris) / 2.0) ** (1.0 / 3.0)) + 1))
        span = [max(hi[a] - lo[a], 1.0e-12) for a in range(3)]
        self.lo, self.res = lo, res
        self.cell = [span[a] / res for a in range(3)]
        self.grid: dict[tuple, list[int]] = {}
        self.big: list[int] = []
        for t, (i0, i1, i2) in enumerate(tris):
            p, q, r = verts[i0], verts[i1], verts[i2]
            c0 = [self._idx(min(p[a], q[a], r[a]), a) for a in range(3)]
            c1 = [self._idx(max(p[a], q[a], r[a]), a) for a in range(3)]
            n = ((c1[0] - c0[0] + 1) * (c1[1] - c0[1] + 1) * (c1[2] - c0[2] + 1))
            if n > self.SPREAD_MAX:
                self.big.append(t)
                continue
            for ix in range(c0[0], c1[0] + 1):
                for iy in range(c0[1], c1[1] + 1):
                    for iz in range(c0[2], c1[2] + 1):
                        self.grid.setdefault((ix, iy, iz), []).append(t)

    def _idx(self, x: float, a: int) -> int:
        i = int((x - self.lo[a]) / self.cell[a])
        return 0 if i < 0 else (self.res - 1 if i >= self.res else i)

    def _tri_sq(self, p, t) -> float:
        i0, i1, i2 = self.tris[t]
        return _closest_sq(p, self.verts[i0], self.verts[i1], self.verts[i2])

    def nearest(self, p) -> float:
        """The exact distance from `p` to the nearest triangle."""
        if self.brute:
            best = min((self._tri_sq(p, t) for t in range(len(self.tris))),
                       default=float("inf"))
            return math.sqrt(best)
        best = float("inf")
        for t in self.big:
            d = self._tri_sq(p, t)
            if d < best:
                best = d
        ci = [self._idx(p[a], a) for a in range(3)]
        seen: set[int] = set()
        for r in range(0, self.res + 2):
            if r >= 1:
                # Every cell at ring >= r lies OUTSIDE the world box covering the
                # index range [ci-(r-1) .. ci+(r-1)]. The distance from `p` to
                # leaving that box is a sound lower bound on any of them.
                lb = min(max(0.0, min(p[a] - (self.lo[a] + (ci[a] - (r - 1)) * self.cell[a]),
                                      (self.lo[a] + (ci[a] + r) * self.cell[a]) - p[a]))
                         for a in range(3))
                if lb * lb > best:
                    break
            for key in self._ring(ci, r):
                for t in self.grid.get(key, ()):
                    if t in seen:
                        continue
                    seen.add(t)
                    d = self._tri_sq(p, t)
                    if d < best:
                        best = d
        return math.sqrt(best)

    @staticmethod
    def _ring(c, r: int):
        if r == 0:
            yield (c[0], c[1], c[2])
            return
        for dx in range(-r, r + 1):
            for dy in range(-r, r + 1):
                for dz in range(-r, r + 1):
                    if max(abs(dx), abs(dy), abs(dz)) == r:
                        yield (c[0] + dx, c[1] + dy, c[2] + dz)


def _weld(verts, diag: float) -> list[int]:
    """Vertex index -> welded representative index, at `WELD_REL * max(diag,1)`.

    A boolean leaves coincident-but-unshared vertices, which would split one solid
    into many "components" and destroy the Euler characteristic. Bucket by grid
    cell of side `eps`, then search the 26 neighbouring buckets, so a pair that
    straddles a bucket boundary still welds."""
    eps = WELD_REL * max(diag, 1.0)
    rep: list[int] = [0] * len(verts)
    buckets: dict[tuple, list[int]] = {}
    eps2 = eps * eps
    for i, v in enumerate(verts):
        key = (int(math.floor(v[0] / eps)), int(math.floor(v[1] / eps)),
               int(math.floor(v[2] / eps)))
        hit = -1
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    for j in buckets.get((key[0] + dx, key[1] + dy, key[2] + dz), ()):
                        w = verts[j]
                        if ((v[0] - w[0]) ** 2 + (v[1] - w[1]) ** 2
                                + (v[2] - w[2]) ** 2) <= eps2:
                            hit = j
                            break
                    if hit >= 0:
                        break
                if hit >= 0:
                    break
            if hit >= 0:
                break
        if hit >= 0:
            rep[i] = rep[hit]
        else:
            rep[i] = i
            buckets.setdefault(key, []).append(i)
    return rep


def mesh_metrics(verts, tris, probe_box: list[float] | None = None) -> dict:
    """The metric vector for one part.

    `verts` is a list of (x,y,z) in WORLD space; `tris` a list of (i,j,k) index
    triples wound CCW seen from outside. `probe_box` is the GOLDEN's box when
    grading a candidate, and None when baking (the box is then derived from this
    mesh's own AABB and committed).

    Returns the golden record. `ref_tris`/`ref_verts` are recorded, never gated."""
    if not verts or not tris:
        box = probe_box or [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
        return {"volume": 0.0, "aabb": [0.0] * 6, "components": 0, "closed": False,
                "euler": 0, "genus": None, "probe_box": [_round_sig(x) for x in box],
                "probe_dist": [None] * N_PROBES,
                "ref_tris": len(tris), "ref_verts": len(verts)}

    lo = [min(v[a] for v in verts) for a in range(3)]
    hi = [max(v[a] for v in verts) for a in range(3)]
    aabb = lo + hi
    diag = math.sqrt(sum((hi[a] - lo[a]) ** 2 for a in range(3)))

    # ---- volume: the divergence theorem over the triangles. A retriangulation
    # of the same closed surface gives the identical sum, which is exactly why
    # this is the headline metric of a kernel-agnostic differential.
    vol = 0.0
    for i0, i1, i2 in tris:
        a, b, c = verts[i0], verts[i1], verts[i2]
        vol += (a[0] * (b[1] * c[2] - b[2] * c[1])
                - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
    vol /= 6.0

    # ---- topology on the WELDED mesh
    rep = _weld(verts, diag)
    used = sorted({rep[i] for tri in tris for i in tri})
    remap = {r: n for n, r in enumerate(used)}
    parent = list(range(len(used)))

    def find(a: int) -> int:
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a

    def union(a: int, b: int) -> None:
        ra, rb = find(a), find(b)
        if ra != rb:
            parent[ra] = rb

    edges: dict[tuple, int] = {}
    faces = 0
    for i0, i1, i2 in tris:
        t = (remap[rep[i0]], remap[rep[i1]], remap[rep[i2]])
        if t[0] == t[1] or t[1] == t[2] or t[0] == t[2]:
            continue                     # a degenerate face carries no topology
        faces += 1
        for u, v in ((t[0], t[1]), (t[1], t[2]), (t[2], t[0])):
            union(u, v)
            key = (u, v) if u < v else (v, u)
            edges[key] = edges.get(key, 0) + 1
    comps = len({find(i) for i in range(len(used))}) if used else 0
    closed = bool(edges) and all(n == 2 for n in edges.values())
    euler = len(used) - len(edges) + faces
    # genus of a closed orientable surface with `comps` components:
    # chi = 2*comps - 2*g_total
    genus = (2 * comps - euler) // 2 if closed and (2 * comps - euler) % 2 == 0 else None
    if not closed:
        genus = None

    # ---- sampled nearest-surface distances
    box = probe_box if probe_box is not None else probe_box_for(aabb)
    grid = _TriGrid(verts, tris)
    dists = [grid.nearest(p) for p in probe_points(box)]

    return {"volume": _round_sig(vol),
            "aabb": [_round_sig(x) for x in aabb],
            "components": comps,
            "closed": closed,
            "euler": euler,
            "genus": genus,
            "probe_box": [_round_sig(x) for x in box],
            "probe_dist": [_round_sig(d) for d in dists],
            "ref_tris": len(tris),
            "ref_verts": len(verts)}


# ================================================================ comparator ==
def _diag_of(aabb) -> float:
    return math.sqrt(sum((aabb[a + 3] - aabb[a]) ** 2 for a in range(3)))


def compare_part(ref: dict, cand: dict) -> list[tuple[str, str]]:
    """Every gated metric of `cand` outside tolerance of `ref`, as
    (metric_key, human_message). Empty list == PASS."""
    out: list[tuple[str, str]] = []
    diag = max(_diag_of(ref["aabb"]), 1.0e-12)

    tol_v = max(abs(ref["volume"]) * TOL_VOLUME_REL, TOL_VOLUME_FLOOR_REL * diag ** 3)
    dv = abs(cand["volume"] - ref["volume"])
    if dv > tol_v:
        out.append(("volume", f"volume ref={ref['volume']:.9g} "
                              f"cand={cand['volume']:.9g}  |Δ|={dv:.3g} > {tol_v:.3g}"))

    tol_a = TOL_AABB_REL * diag
    for i, nm in enumerate(("min.x", "min.y", "min.z", "max.x", "max.y", "max.z")):
        d = abs(cand["aabb"][i] - ref["aabb"][i])
        if d > tol_a:
            out.append(("aabb", f"aabb {nm} ref={ref['aabb'][i]:.9g} "
                                f"cand={cand['aabb'][i]:.9g}  |Δ|={d:.3g} > {tol_a:.3g}"))

    for k in ("components", "closed", "euler"):
        if cand[k] != ref[k]:
            out.append((k, f"{k} ref={ref[k]!r} cand={cand[k]!r}"))
    if ref["closed"] and cand["closed"] and cand["genus"] != ref["genus"]:
        out.append(("genus", f"genus ref={ref['genus']!r} cand={cand['genus']!r}"))

    tol_p = TOL_PROBE_REL * diag
    worst, worst_k = 0.0, -1
    for k, (a, b) in enumerate(zip(ref["probe_dist"], cand["probe_dist"])):
        if a is None or b is None:
            if a is not b:
                out.append(("probe_dist", f"probe[{k}] ref={a!r} cand={b!r}"))
            continue
        d = abs(b - a)
        if d > worst:
            worst, worst_k = d, k
    if worst > tol_p:
        out.append(("probe_dist",
                    f"probe_dist worst at [{worst_k}] "
                    f"ref={ref['probe_dist'][worst_k]:.9g} "
                    f"cand={cand['probe_dist'][worst_k]:.9g}  "
                    f"|Δ|={worst:.3g} > {tol_p:.3g}"))
    return out


# --------------------------------------------------------- comparator selftest
# The comparator is the gate's sensor, so it gets its own gate. Each case
# perturbs ONE metric of a synthetic unit cube and states whether the comparator
# must see it. If someone widens a tolerance by an order of magnitude, these are
# what notice.
def _unit_cube(scale: float = 1.0, shift: float = 0.0):
    v = [(shift + scale * x, shift + scale * y, shift + scale * z)
         for x in (0.0, 1.0) for y in (0.0, 1.0) for z in (0.0, 1.0)]
    # index = 4*x + 2*y + z ; wound outward
    t = [(0, 1, 3), (0, 3, 2), (4, 6, 7), (4, 7, 5),
         (0, 4, 5), (0, 5, 1), (2, 3, 7), (2, 7, 6),
         (0, 2, 6), (0, 6, 4), (1, 5, 7), (1, 7, 3)]
    return v, t


def selftest() -> list[str]:
    """Non-empty list of failure messages if the comparator lost its teeth."""
    bad: list[str] = []
    rv, rt = _unit_cube()
    ref = mesh_metrics(rv, rt)
    box = ref["probe_box"]

    def case(name: str, verts, tris, want_fail: bool, want_metric: str | None = None):
        got = compare_part(ref, mesh_metrics(verts, tris, box))
        keys = {k for k, _ in got}
        if bool(got) is not want_fail:
            bad.append(f"{name}: expected {'FAIL' if want_fail else 'PASS'}, "
                       f"got {sorted(keys) if got else 'PASS'}")
        elif want_metric and want_metric not in keys:
            bad.append(f"{name}: expected metric {want_metric!r}, got {sorted(keys)}")

    case("identical", rv, rt, False)
    # A retriangulation of the SAME solid must PASS — that is the whole premise.
    retri = [(0, 1, 3), (0, 3, 2), (4, 6, 7), (4, 7, 5),
             (0, 4, 5), (0, 5, 1), (2, 3, 7), (2, 7, 6),
             (0, 2, 4), (2, 6, 4), (1, 5, 3), (5, 7, 3)]
    case("retriangulated", rv, retri, False)
    # 1e-3 on one coordinate: an AABB break and a probe break.
    moved = list(rv)
    moved[7] = (1.001, 1.0, 1.0)
    case("vertex moved 1e-3", moved, rt, True, "aabb")
    # 1e-9 on one coordinate: inside every tolerance.
    tiny = list(rv)
    tiny[7] = (1.0 + 1e-9, 1.0, 1.0)
    case("vertex moved 1e-9", tiny, rt, False)
    # A flipped winding inverts the signed volume.
    flipped = [(a, c, b) for a, b, c in rt]
    case("winding flipped", rv, flipped, True, "volume")
    # A hole in the surface breaks `closed`.
    holed = rt[:-1]
    case("open surface", rv, holed, True, "closed")
    # Two cubes: the component count doubles.
    v2, t2 = _unit_cube(1.0, 0.0)
    v3, t3 = _unit_cube(1.0, 10.0)
    case("two components", v2 + v3, t2 + [(a + 8, b + 8, c + 8) for a, b, c in t3],
         True, "components")
    # A pure translation the AABB would catch anyway, at 1e-4 * diag (diag of the
    # unit cube is sqrt(3) ~ 1.732, so tol_aabb = 1.73e-5): must FAIL.
    shifted = [(x + 1e-4, y, z) for x, y, z in rv]
    case("translated 1e-4", shifted, rt, True, "aabb")
    # ...and at 1e-7, below every tolerance: must PASS.
    nudged = [(x + 1e-7, y, z) for x, y, z in rv]
    case("translated 1e-7", nudged, rt, False)

    # Halton must be deterministic and in [0,1).
    hs = [halton(k, 2) for k in range(1, 9)]
    if hs != [0.5, 0.25, 0.75, 0.125, 0.625, 0.375, 0.875, 0.0625]:
        bad.append(f"halton base 2 drifted: {hs}")
    # The grid must agree with brute force EXACTLY: it is an acceleration, not an
    # approximation, so an unsound ring lower bound must be caught here rather
    # than as a mystery FAIL on one corpus asset.
    big_v, big_t = _tesselated_sphere(24)
    gb = _TriGrid(big_v, big_t)
    gr = _TriGrid(big_v, big_t)
    gr.brute = True
    pts = probe_points(probe_box_for(
        [min(v[a] for v in big_v) for a in range(3)]
        + [max(v[a] for v in big_v) for a in range(3)]), 16)
    for p in pts:
        if abs(gb.nearest(p) - gr.nearest(p)) > 1e-12:
            bad.append("the _TriGrid acceleration disagrees with brute force — "
                       "the ring lower bound is unsound")
            break

    # A STALE PIN must redden BOTH exit contracts (`verdict`, below) — a
    # regression here is exactly how mast_platform's dead genus pin sailed
    # through a bare (non-`--gate`) run (RESEARCH.md). Four corners: a stale
    # pin alone must fail either mode; a clean sweep must pass either mode.
    if verdict(gate=False, baseline_bad=False, stale_pins=[("x", "y", "z")],
               fails=[]) == 0:
        bad.append("verdict(): a stale pin did not fail report mode")
    if verdict(gate=True, baseline_bad=False, stale_pins=[("x", "y", "z")],
               fails=[]) == 0:
        bad.append("verdict(): a stale pin did not fail --gate mode")
    if verdict(gate=False, baseline_bad=False, stale_pins=[], fails=[]) != 0:
        bad.append("verdict(): a clean sweep failed report mode")
    if verdict(gate=True, baseline_bad=False, stale_pins=[], fails=[]) != 0:
        bad.append("verdict(): a clean sweep failed --gate mode")
    return bad


def verdict(gate: bool, baseline_bad: bool, stale_pins: list, fails: list) -> int:
    """The FINAL (non-`unavailable`) exit code `main()` returns, factored out so
    `selftest()` can pin its four corners directly. A STALE PIN — a
    `KNOWN_DIVERGENCES` entry that no longer fires — reddens BOTH the `--gate`
    ratchet and a bare report-mode run: it is not a "movement" question `--gate`
    alone should own, it is a `KNOWN_DIVERGENCES` row that misrepresents a real
    divergence RIGHT NOW. See RESEARCH.md, the mast_platform genus pin entry."""
    if gate:
        return 1 if (baseline_bad or stale_pins) else 0
    return 1 if (fails or stale_pins) else 0


def _tesselated_sphere(n: int):
    """A UV sphere with > `_TriGrid.BRUTE_MAX` triangles, for the grid self-test."""
    verts = [(0.0, 0.0, 1.0)]
    for i in range(1, n):
        th = math.pi * i / n
        for j in range(2 * n):
            ph = 2.0 * math.pi * j / (2 * n)
            verts.append((math.sin(th) * math.cos(ph), math.sin(th) * math.sin(ph),
                          math.cos(th)))
    verts.append((0.0, 0.0, -1.0))
    tris = []
    ring = 2 * n
    for j in range(ring):
        tris.append((0, 1 + j, 1 + (j + 1) % ring))
    for i in range(n - 2):
        a0 = 1 + i * ring
        b0 = a0 + ring
        for j in range(ring):
            j1 = (j + 1) % ring
            tris.append((a0 + j, b0 + j, b0 + j1))
            tris.append((a0 + j, b0 + j1, a0 + j1))
    last = 1 + (n - 2) * ring
    bot = len(verts) - 1
    for j in range(ring):
        tris.append((bot, last + (j + 1) % ring, last + j))
    return verts, tris


# ============================================================== golden files ==
def golden_path(rel: str) -> str:
    return os.path.join(GOLDEN_DIR, slug_of(rel) + ".json")


def load_golden(rel: str) -> dict | None:
    try:
        with open(golden_path(rel)) as fh:
            return json.load(fh)
    except FileNotFoundError:
        return None


def load_index() -> dict | None:
    try:
        with open(INDEX_PATH) as fh:
            return json.load(fh)
    except FileNotFoundError:
        return None


def recipe_block() -> dict:
    return {"n_probes": N_PROBES, "halton_bases": list(HALTON_BASES),
            "probe_inflate": PROBE_INFLATE, "weld_rel": WELD_REL,
            "round_sig": ROUND_SIG}


def _write_json(path: str, doc: dict) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as fh:
        json.dump(doc, fh, indent=2, sort_keys=True, ensure_ascii=False)
        fh.write("\n")


def write_golden(rel: str, rec: dict) -> None:
    _write_json(golden_path(rel), {
        "_": ("Blender-baked METRIC vector, NOT a mesh. Regenerate with: "
              "PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-goldens "
              "(needs Blender 5.x). A moved number is a reviewed claim about what "
              "the reference realizer denotes. `ref_tris`/`ref_verts` are recorded "
              "for context and are NEVER gated."),
        "asset": rel, "shape": rec.get("shape"),
        "eval_skips": rec.get("eval_skips", []),
        "parts": rec["parts"],
    })


# ============================================================ the Blender bake ==
# Everything below `bake_worker` runs INSIDE Blender and may use bpy freely. The
# driver above it is stdlib-only.

NO_SHAPE = "no top-level shape to realize (a library module)"


class _NoShape(Exception):
    """The file declares no `shape`, so it denotes no form."""

    def __str__(self) -> str:
        return NO_SHAPE


def bake_worker(list_path: str, out_path: str, dump_path: str | None = None) -> int:
    """INSIDE BLENDER. Realize each listed asset and append its record to
    `out_path` as NDJSON, flushed per asset so a hard crash loses only the asset
    that caused it.

    `dump_path`, when given, also writes the REFERENCE meshes to that file in the
    `aitna realize --json` contract format (see the module docstring). That dump
    is what lets the candidate side of this instrument be exercised before any
    Rust realizer exists: feed it back through `AITNA_MESH_EQUIV_RUST_JSON` and
    every part must PASS, because the reference is grading itself."""
    if REPO not in sys.path:
        sys.path.insert(0, REPO)
    import bpy                                     # noqa: F401
    from aitna.parser_postfreeze import parse
    from aitna.bpy import render as Rnd
    from aitna.bpy import evaluator as E

    with open(list_path) as fh:
        rels = json.load(fh)
    fh_out = open(out_path, "a")
    fh_dump = open(dump_path, "a") if dump_path else None
    for rel in rels:
        rec: dict = {"rel": rel}
        dump: dict | None = ({"aitna_realize": 1, "path": rel, "parts": []}
                             if fh_dump else None)
        try:
            Rnd.clear_scene()
            # The finish/decal material caches key on `id(mdef)`; CPython reuses
            # ids across assets, so a stale entry could paint asset N with asset
            # N-1's material. Geometry is unaffected, but clearing is one line.
            Rnd._FINISH_MAT_CACHE.clear()
            Rnd._DECAL_MAT_CACHE.clear()
            src = open(os.path.join(REPO, rel)).read()
            nodes = parse(src)
            Rnd.PROGRAM = nodes
            Rnd.BASE_DIR = os.path.dirname(os.path.join(REPO, rel))
            Rnd.MAIN_SHAPE = os.path.basename(rel)[:-len(".aitna")]
            if not any(n.__class__.__name__ == "ShapeDef" for n in nodes):
                # A pure library module (`aitna/eval/programs/lib/*.aitna` holds
                # materials and `fn` helpers). It denotes no form, so there is
                # nothing to realize and nothing to grade — that is NOT a
                # reference failure, and must not be counted as one.
                raise _NoShape(rel)
            sd = Rnd.main_shape(nodes)
            objs, _ = Rnd.build(nodes, {})
            parts = {}
            for ob in objs:
                if getattr(ob, "type", None) != "MESH":
                    continue
                verts, tris = _world_triangles(ob)
                parts[ob.name] = mesh_metrics(verts, tris)
                if dump is not None:
                    dump["parts"].append({
                        "name": ob.name,
                        "positions": [c for v in verts for c in v],
                        "triangles": [i for t in tris for i in t]})
            rec["blender"] = bpy.app.version_string
            rec.update(ok=True, shape=sd.name, parts=parts,
                       eval_skips=sorted({f"{s}.{p}: {e}"
                                          for s, p, e in E.EVAL_SKIPS}))
            if dump is not None:
                dump["shape"] = sd.name
        except _NoShape:
            rec.update(ok=False, error=NO_SHAPE)
            dump = None
        except BaseException as ex:                # noqa: BLE001 — any fault is ref-fail
            rec.update(ok=False,
                       error=f"{type(ex).__name__}: {str(ex)[:200]}")
            dump = None
        fh_out.write(json.dumps(rec, sort_keys=True) + "\n")
        fh_out.flush()
        os.fsync(fh_out.fileno())
        if fh_dump is not None and dump is not None:
            fh_dump.write(json.dumps(dump) + "\n")
            fh_dump.flush()
    fh_out.close()
    if fh_dump is not None:
        fh_dump.close()
    return 0


def _world_triangles(ob):
    """(verts, tris) for one bpy object, in WORLD space, wound outward.

    A negative-determinant `matrix_world` (a mirror) reverses the winding, so the
    triangles are reversed to keep the divergence-theorem volume positive — the
    same rule the Rust contract states."""
    import bpy
    dg = bpy.context.evaluated_depsgraph_get()
    oe = ob.evaluated_get(dg)
    me = oe.to_mesh()
    try:
        me.calc_loop_triangles()
        mw = ob.matrix_world
        verts = [tuple(mw @ v.co) for v in me.vertices]
        flip = mw.determinant() < 0.0
        tris = []
        for lt in me.loop_triangles:
            a, b, c = lt.vertices
            tris.append((a, c, b) if flip else (a, b, c))
        return verts, tris
    finally:
        oe.to_mesh_clear()


BLENDER = os.environ.get("BLENDER", "blender")

# The watchdog is on PROGRESS, not on the batch. A batch-wide deadline charges
# whatever asset happened to be in flight when the clock ran out — which is a
# FALSE ref-fail for a corpus whose slowest asset (210 EXACT booleans in
# `riveted_bulkhead`) legitimately takes minutes. The worker flushes one record
# per asset, so "the output file has not grown for `_ASSET_STALL`" means the
# asset in flight is genuinely stuck, and `remaining[0]` names it correctly.
_ASSET_STALL = 900.0
_POLL = 2.0
_CHUNK = 25          # assets per Blender process — see `run_bake`


def run_bake(rels: list[str], verbose: bool = False,
             dump_path: str | None = None, on_record=None) -> dict:
    """Drive headless Blender over `rels`, `_CHUNK` assets per process. Returns
    {rel: record}. `on_record(rec)`, when given, fires ONCE per asset as its
    record lands in the NDJSON stream — `--changed` writes each golden (and
    its index row) through it, so a killed run resumes from the last baked
    asset instead of from zero.

    Chunked on purpose. `render.clear_scene()` frees meshes and materials but not
    the rig empties, node groups or images a build leaves behind, so one process
    over the whole 290-asset corpus grows without bound and the LAST assets crawl
    — measured: `riveted_bulkhead` takes 16 s in a fresh process and had not
    finished after 10 minutes as asset 201 of one long-running process. A fresh
    process every `_CHUNK` assets costs ~3.5 s of launch and removes the whole
    failure class.

    Relaunches after a hard crash (a segfault inside a Blender operator is not
    catchable in Python), charging the asset that was in flight as a ref-fail so
    it is RECORDED rather than silently dropped."""
    tmp = tempfile.mkdtemp(prefix="aitna_mesh_equiv_")
    out_path = os.path.join(tmp, "out.ndjson")
    open(out_path, "w").close()
    done: dict[str, dict] = {}
    offset = 0

    def _drain() -> None:
        """Read the COMPLETE new lines of the NDJSON stream into `done`,
        firing `on_record` once per new record. The worker flushes + fsyncs
        one whole line per asset, so a torn tail line is only an in-flight
        write — it stays for the next drain."""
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
    while pending:
        chunk, rest = pending[:_CHUNK], pending[_CHUNK:]
        list_path = os.path.join(tmp, "todo.json")
        with open(list_path, "w") as fh:
            json.dump(chunk, fh)
        cmd = [BLENDER, "--background", "--factory-startup", "--python",
               os.path.abspath(__file__), "--", "--bake-worker", list_path, out_path]
        if dump_path:
            cmd.append(dump_path)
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
            elif time.monotonic() - mark > _ASSET_STALL:
                proc.kill()
                stalled = True
                break
        _o, err = proc.communicate()
        tail = ([f"no record for {_ASSET_STALL:.0f}s — killed"] if stalled
                else (err.strip().splitlines()[-1:] if proc.returncode else []))
        _drain()
        remaining = [r for r in chunk if r not in done]
        if remaining:
            # Blender died (or the stall watchdog killed it) before writing a
            # record for `remaining[0]`. The worker walks the list in order and
            # flushes per asset, so that asset — and only that asset — was in
            # flight. Charge it as a ref-fail, then carry on with the rest.
            victim = remaining[0]
            done[victim] = {"rel": victim, "ok": False,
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
    return done


def bake_goldens(write: bool, verbose: bool, only: str | None = None,
                 dump_path: str | None = None) -> int:
    rels = [r for r in target_files() if only is None or only in r]
    if not rels:
        print(f"no corpus asset matches --only {only!r}", file=sys.stderr)
        return 2
    print(f"baking {len(rels)} assets through Blender ({BLENDER}) …")
    # Hashes come BEFORE the bake: a source edited mid-bake then records a
    # hash older than the edit, so the next `--changed` re-bakes it — the
    # safe direction.
    hashes = stamp_hashes(rels) if (write and only is None) else {}
    if dump_path:
        open(dump_path, "w").close()
    recs = run_bake(rels, verbose, dump_path)
    ok = [r for r in rels if recs.get(r, {}).get("ok")]
    bad = {r: recs.get(r, {}).get("error", "no record") for r in rels
           if not recs.get(r, {}).get("ok")}
    no_shape = sorted(r for r, e in bad.items() if e == NO_SHAPE)
    ref_fail = {r: e for r, e in bad.items() if e != NO_SHAPE}
    partial = {r: recs[r]["eval_skips"] for r in ok if recs[r].get("eval_skips")}
    n_parts = sum(len(recs[r]["parts"]) for r in ok)
    print(f"  realized {len(ok)}/{len(rels)} assets, {n_parts} parts; "
          f"ref-fail {len(ref_fail)}; partial {len(partial)}; "
          f"library modules (no shape) {len(no_shape)}")

    if not write:
        drift = []
        for r in ok:
            g = load_golden(r)
            if g is None:
                drift.append(f"{r}: no committed golden")
                continue
            if g["parts"].keys() != recs[r]["parts"].keys():
                drift.append(f"{r}: part set moved "
                             f"{sorted(g['parts'])} -> {sorted(recs[r]['parts'])}")
                continue
            for p, ref in g["parts"].items():
                for k, msg in compare_part(ref, recs[r]["parts"][p]):
                    if excused(r, p, k) is None:
                        drift.append(f"{r}::{p}: {msg}")
        idx = load_index() or {}
        if only is None and sorted(idx.get("ref_fail", {})) != sorted(ref_fail):
            drift.append(f"ref-fail set moved: {sorted(idx.get('ref_fail', {}))} "
                         f"-> {sorted(ref_fail)}")
        if drift:
            print(f"\n== BAKE DRIFT ({len(drift)}) — the reference no longer "
                  f"reproduces its own goldens ==")
            for d in drift[:60]:
                print(f"  {d}")
            if len(drift) > 60:
                print(f"  [+{len(drift) - 60} more]")
            return 1
        print("  bake-check: every committed golden reproduces exactly")
        return 0

    if only is not None:
        # A partial bake must never write the goldens or the index: it would
        # prune every asset it did not visit and pin a ref-fail set that
        # describes a subset. `--only` is for targeted checking and dumping.
        print("--only is set: refusing to write goldens from a PARTIAL bake "
              "(use --bake-check or --dump-meshes with it)", file=sys.stderr)
        return 2
    for r in ok:
        write_golden(r, recs[r])
    prune_orphan_goldens(set(ok))
    _write_json(INDEX_PATH, index_doc(
        assets=ok, ref_fail=ref_fail, partial=partial, no_shape=no_shape,
        blender=sorted({recs[r].get("blender", "?") for r in ok}),
        input_hash=hashes))
    print(f"\nwrote {len(ok)} goldens + index → "
          f"{os.path.relpath(GOLDEN_DIR, REPO)}\n"
          f"  COMMIT them, then re-pin the baseline "
          f"(--update-baseline) in the same commit.")
    return 0


def prune_orphan_goldens(keep: set[str]) -> None:
    """Delete every golden file whose asset is not in `keep` (rels), and
    report each deletion — a dropped golden is a reviewed event."""
    slugs = {slug_of(r) for r in keep}
    for stale in glob.glob(os.path.join(GOLDEN_DIR, "*.json")):
        if os.path.basename(stale) == "index.json":
            continue
        if os.path.basename(stale)[:-len(".json")] not in slugs:
            os.remove(stale)
            print(f"  pruned orphan golden {os.path.basename(stale)}")


def index_doc(assets, ref_fail, partial, no_shape, blender, input_hash) -> dict:
    return {
        "_": ("Index for grammar_freeze/mesh_equiv.py. The per-asset METRIC "
              "goldens live beside this file. Regenerate the whole set with: "
              "PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --bake-goldens "
              "(needs Blender 5.x); re-bake only the moved assets with "
              "--bake-goldens --changed. `ref_fail` names every corpus asset the "
              "Blender reference could NOT realize, with the reason — an asset is "
              "never silently dropped. `partial` names assets the reference "
              "realized with parts DROPPED at eval; their metrics describe less "
              "than the program denotes. `no_shape` names the corpus files that "
              "declare no `shape` at all — library modules of materials and `fn` "
              "helpers. They denote no form, so there is nothing to realize and "
              "nothing to grade. `input_hash` keys the BAKE-SIDE cache: one "
              "sha256 per asset over its source, its transitive imports and the "
              "realize version stamp — see grammar_freeze/bake_cache.py."),
        "recipe": recipe_block(),
        # The Blender build that produced the numbers. It is a real determinant
        # of them (f32 storage, the EXACT boolean solver's seam placement), so a
        # re-bake on a different build that moves a metric is explained by this
        # line rather than blamed on the port.
        "blender": blender,
        "assets": sorted(assets),
        "ref_fail": ref_fail,
        "partial": partial,
        "no_shape": sorted(no_shape),
        "input_hash": input_hash,
    }


def stamp_hashes(rels: list[str]) -> dict[str, str]:
    """{rel: input_hash} over `rels` (bake_cache's recipe). An asset that
    does not hash is reported and left out — the plan then ALWAYS bakes it."""
    from grammar_freeze import bake_cache as BC
    ver = BC.blender_version(BLENDER)
    st = BC.stamp(BC.realize_files(__file__), ver)
    hashes, errs = BC.compute_hashes(rels, st)
    for r, e in sorted(errs.items()):
        print(f"  ! {r}: no input hash ({e[:120]}) — always baked")
    return hashes


def apply_outcome(doc: dict, rel: str, rec: dict) -> None:
    """Move `rel` into the bucket its bake record names, in place."""
    assets = set(doc.get("assets", []))
    assets.discard(rel)
    ref_fail = dict(doc.get("ref_fail", {}))
    ref_fail.pop(rel, None)
    partial = dict(doc.get("partial", {}))
    partial.pop(rel, None)
    no_shape = set(doc.get("no_shape", []))
    no_shape.discard(rel)
    if rec.get("ok"):
        assets.add(rel)
        if rec.get("eval_skips"):
            partial[rel] = rec["eval_skips"]
    elif rec.get("error") == NO_SHAPE:
        no_shape.add(rel)
    else:
        ref_fail[rel] = rec.get("error", "?")
    blender = set(doc.get("blender", []))
    if rec.get("blender"):
        blender.add(rec["blender"])
    doc.update(assets=sorted(assets), ref_fail=ref_fail, partial=partial,
               no_shape=sorted(no_shape), blender=sorted(blender))


def filtered_index(idx: dict, rels: list[str]) -> dict:
    """The index's outcome buckets, restricted to the current enumeration."""
    keep = set(rels)
    return {
        "assets": sorted(r for r in idx.get("assets", []) if r in keep),
        "ref_fail": {r: v for r, v in idx.get("ref_fail", {}).items()
                     if r in keep},
        "partial": {r: v for r, v in idx.get("partial", {}).items()
                    if r in keep},
        "no_shape": sorted(r for r in idx.get("no_shape", []) if r in keep),
        "blender": list(idx.get("blender", [])),
        "input_hash": {r: v for r, v in idx.get("input_hash", {}).items()
                       if r in keep},
    }


def bake_changed(verbose: bool, dump_path: str | None = None) -> int:
    """`--bake-goldens --changed`: bake ONLY the assets whose input hash
    moved (or which have no index entry), write each golden as it lands,
    then REBUILD the index from the current enumeration — the commit point
    for membership. A removed corpus asset loses its rows and its golden."""
    from grammar_freeze import bake_cache as BC
    rels = target_files()
    idx = load_index()
    if idx is None:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — "
              f"run the full --bake-goldens first", file=sys.stderr)
        return 2
    hashes = stamp_hashes(rels)
    old_members = (set(idx.get("assets", [])) | set(idx.get("ref_fail", {}))
                   | set(idx.get("partial", {})) | set(idx.get("no_shape", [])))
    to_bake, removed = BC.plan(rels, hashes, idx.get("input_hash", {}))
    removed = sorted(set(removed) | (old_members - set(rels)))
    print(f"--changed: {len(rels)} assets enumerated, {len(to_bake)} to bake, "
          f"{len(removed)} index entries to drop")
    for r in removed:
        print(f"  - dropped (no longer in the corpus): {r}")

    # Per-asset write-through: golden + index row per record, so a killed run
    # resumes from the last baked asset. Membership commits at the rebuild.
    doc = filtered_index(idx, rels)
    recs: dict[str, dict] = {}

    def on_record(rec: dict) -> None:
        rel = rec["rel"]
        recs[rel] = rec
        if rec.get("ok"):
            write_golden(rel, rec)
        apply_outcome(doc, rel, rec)
        if rel in hashes:
            doc["input_hash"][rel] = hashes[rel]
        BC.write_json_atomic(INDEX_PATH, index_doc(**doc))

    if to_bake:
        if dump_path:
            open(dump_path, "w").close()
        print(f"baking {len(to_bake)} assets through Blender ({BLENDER}) …")
        run_bake(to_bake, verbose, dump_path, on_record=on_record)

    # The rebuild — membership from the CURRENT enumeration only.
    final = filtered_index(idx, rels)
    for rel, rec in recs.items():
        if rel in set(rels):
            apply_outcome(final, rel, rec)
    final["input_hash"] = {r: hashes[r] for r in rels if r in hashes}
    prune_orphan_goldens(set(final["assets"]) )
    _write_json(INDEX_PATH, index_doc(**final))
    n_ok = sum(1 for r in to_bake if recs.get(r, {}).get("ok"))
    print(f"\n--changed: baked {len(to_bake)} assets ({n_ok} ok), dropped "
          f"{len(removed)} index entries; index rebuilt over {len(rels)} "
          f"assets → {os.path.relpath(INDEX_PATH, REPO)}")
    if to_bake:
        print("  COMMIT the moved goldens + index, then re-pin the baseline "
              "(--update-baseline) in the same commit.")
    return 0


def seed_cache() -> int:
    """`--seed-cache`: record the CURRENT input hashes into the index against
    the EXISTING goldens, without baking. A TRUST operation — use it only
    when the goldens on disk come from a fully green bake of exactly the
    current sources. Refuses when any enumerated asset is unaccounted for
    (no golden file and no ref_fail/no_shape row)."""
    rels = target_files()
    idx = load_index()
    if idx is None:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — "
              f"nothing to seed; run the full --bake-goldens", file=sys.stderr)
        return 2
    ref_fail = idx.get("ref_fail", {})
    no_shape = set(idx.get("no_shape", []))
    unaccounted = [r for r in rels
                   if load_golden(r) is None
                   and r not in ref_fail and r not in no_shape]
    if unaccounted:
        print(f"--seed-cache REFUSES: {len(unaccounted)} enumerated assets "
              f"have no golden file and no failure row — bake them first:",
              file=sys.stderr)
        for r in unaccounted[:20]:
            print(f"  {r}", file=sys.stderr)
        return 2
    final = filtered_index(idx, rels)
    keep = set(rels)
    final["assets"] = sorted(r for r in rels
                             if r not in ref_fail and r not in no_shape)
    dropped = sorted((set(idx.get("assets", [])) | set(ref_fail)
                      | set(idx.get("partial", {}))
                      | set(idx.get("no_shape", []))) - keep)
    final["input_hash"] = stamp_hashes(rels)
    _write_json(INDEX_PATH, index_doc(**final))
    print(f"\n== SEED-CACHE (a TRUST operation) ==\n"
          f"  Recorded {len(final['input_hash'])} input hashes against the "
          f"EXISTING goldens in {os.path.relpath(GOLDEN_DIR, REPO)} WITHOUT "
          f"baking.\n"
          f"  This asserts: the goldens on disk come from a fully green bake "
          f"of exactly the current sources.\n"
          f"  assets {len(final['assets'])}; ref_fail {len(final['ref_fail'])}; "
          f"partial {len(final['partial'])}; no_shape {len(final['no_shape'])}; "
          f"dropped stale rows: {dropped if dropped else 'none'}")
    return 0


# =============================================================== the Rust side ==
def rust_meshes_files(binary: str, rels: list[str],
                      ms_out: dict[str, float] | None = None) -> tuple[dict, dict, str | None]:
    """Like `rust_meshes`, but realizes ONLY `rels` (repo-relative paths) in
    ONE Rust invocation — `--incremental`'s escape from realizing the whole
    corpus to re-grade one changed asset.

    `cwd=REPO` so a relative `rel` resolves, and the envelope's own `"path"`
    field comes back as that SAME relative string: the CLI echoes a FILE
    argument verbatim (only a DIRECTORY argument gets `strip_prefix`-derived
    relative paths — `rust/aitna-cli/src/main.rs::cmd_realize`), so this
    matches every other `rel` key in this file without translation."""
    if not rels:
        return {}, {}, None
    try:
        out = subprocess.run([binary, "realize", "--json", *rels],
                             cwd=REPO, capture_output=True, text=True,
                             check=False, timeout=1800)
    except (OSError, subprocess.TimeoutExpired) as ex:
        return {}, {}, f"`aitna realize` did not run: {ex}"
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if out.returncode != 0 and not lines:
        why = (out.stderr.strip().splitlines() or ["no stderr"])[0][:160]
        return {}, {}, f"the Rust CLI has no usable `realize` subcommand yet ({why})"
    return parse_realize_ndjson(lines, ms_out)


def rust_meshes(binary: str, root: str,
                ms_out: dict[str, float] | None = None) -> tuple[dict, dict, str | None]:
    """({rel: {part: (verts, tris)}}, {rel: error}, unavailable_reason).

    `unavailable_reason` is non-None when the CLI has no `realize` subcommand at
    all — the state the port is in TODAY. Every part then SKIPs with that reason,
    which is the intended all-SKIP baseline, not an error.

    `ms_out`, when given, is filled with {rel: ms} — the per-file wall time the
    `aitna realize --json` envelope now carries (`--timing-json` / `--timing-table`
    reads it; every other caller passes nothing and pays no new cost)."""
    try:
        out = subprocess.run([binary, "realize", "--json", root],
                             capture_output=True, text=True, check=False,
                             timeout=1800)
    except (OSError, subprocess.TimeoutExpired) as ex:
        return {}, {}, f"`aitna realize` did not run: {ex}"
    lines = [ln for ln in out.stdout.splitlines() if ln.strip()]
    if out.returncode != 0 and not lines:
        why = (out.stderr.strip().splitlines() or ["no stderr"])[0][:160]
        return {}, {}, f"the Rust CLI has no usable `realize` subcommand yet ({why})"
    return parse_realize_ndjson(lines, ms_out)


def parse_realize_ndjson(lines,
                         ms_out: dict[str, float] | None = None) -> tuple[dict, dict, str | None]:
    """The `aitna realize --json` NDJSON contract → ({rel: {part: (verts, tris)
    | error}}, {rel: error}, unavailable_reason). Shared by the CLI path and the
    `AITNA_MESH_EQUIV_RUST_JSON` file path. See `rust_meshes` for `ms_out`."""
    meshes: dict = {}
    errs: dict = {}
    for ln in lines:
        try:
            env = json.loads(ln)
        except json.JSONDecodeError:
            continue
        rel = env.get("path")
        if rel is None:
            continue
        if ms_out is not None and isinstance(env.get("ms"), (int, float)):
            ms_out[rel] = float(env["ms"])
        if "error" in env:
            errs[rel] = str(env["error"])[:160]
            continue
        parts: dict = {}
        for p in env.get("parts", ()):
            nm = p.get("name")
            if nm is None:
                continue
            if "error" in p:
                parts[nm] = str(p["error"])[:160]
                continue
            pos, idx = p.get("positions", []), p.get("triangles", [])
            verts = [(pos[i], pos[i + 1], pos[i + 2]) for i in range(0, len(pos), 3)]
            tris = [(idx[i], idx[i + 1], idx[i + 2]) for i in range(0, len(idx), 3)]
            parts[nm] = (verts, tris)
        meshes[rel] = parts
    if not meshes and not errs:
        return {}, {}, "`aitna realize --json` emitted nothing"
    return meshes, errs, None


# ================================================================== baseline ==
_GATED = (
    ("pass", "up", "PASS"),
    ("skip", "down", "SKIP"),
    ("fail", "down", "FAIL"),
    ("ref_fail", "down", "ref-fail (assets)"),
    ("partial", "down", "partial (assets)"),
    # `no_shape` counts corpus files that declare no `shape` — library modules.
    # It is gated like everything else, so ADDING a library module moves it and
    # asks for a deliberate re-pin. That is the point of the ratchet: a corpus
    # change is a reviewed change, whichever way it points.
    ("no_shape", "down", "no-shape (lib modules)"),
    ("no_golden", "down", "no-golden (assets)"),
)


def load_baseline() -> dict | None:
    try:
        with open(BASELINE_PATH) as fh:
            return json.load(fh)
    except FileNotFoundError:
        return None


def write_baseline(counts: dict) -> None:
    _write_json(BASELINE_PATH, {
        "_": ("Committed ratchet for grammar_freeze/mesh_equiv.py --gate. "
              "Regenerate with: PYTHONPATH=. python3 "
              "grammar_freeze/mesh_equiv.py --update-baseline   — then COMMIT the "
              "diff. A moved number is a reviewable claim about Blender<->Rust "
              "mesh parity, so it belongs in the same commit as the change that "
              "moved it. The unit of PASS/SKIP/FAIL is a PART; ref-fail, partial "
              "and no-golden count ASSETS."),
        "counts": {k: counts[k] for k, _g, _l in _GATED},
        "tolerances": {"volume_rel": TOL_VOLUME_REL,
                       "volume_floor_rel": TOL_VOLUME_FLOOR_REL,
                       "aabb_rel": TOL_AABB_REL, "probe_rel": TOL_PROBE_REL},
        "recipe": recipe_block(),
    })


def check_baseline(counts: dict, base: dict) -> tuple[list[str], list[str]]:
    b = base.get("counts", {})
    regressions: list[str] = []
    improvements: list[str] = []
    for key, good, label in _GATED:
        if key not in b:
            continue
        now, was = counts[key], b[key]
        if now == was:
            continue
        worse = now < was if good == "up" else now > was
        (regressions if worse else improvements).append(f"{label}: {was} → {now}")
    # A tolerance or recipe change silently redefines every verdict, so it is a
    # reviewed baseline diff too — not a code-only edit.
    for name, live in (("tolerances", {"volume_rel": TOL_VOLUME_REL,
                                       "volume_floor_rel": TOL_VOLUME_FLOOR_REL,
                                       "aabb_rel": TOL_AABB_REL,
                                       "probe_rel": TOL_PROBE_REL}),
                       ("recipe", recipe_block())):
        pinned = base.get(name)
        if pinned is not None and pinned != live:
            regressions.append(
                f"{name} changed without re-pinning: baseline {pinned} → now {live}"
                f" — a tolerance/recipe edit redefines every verdict; re-pin it "
                f"deliberately and say why")
    return regressions, improvements


# ============================================================== incremental ==
def _grade_one_asset(rel: str, g: dict, rparts: dict | None, unavailable: str | None,
                     r_errs: dict, verbose: bool) -> dict:
    """Grade ONE asset's parts against its golden — the exact logic the
    full-sweep loop in `main()` runs inline, factored out so `--incremental`
    can call it for just the assets that changed and cache the result.

    Returns {"n_parts", "passes", "skips": [[part, msg]], "fails": [[part,
    msg]], "known_hits": [[part, metric]]}, keyed by PART — the caller
    prefixes `rel::` when it folds this into the aggregate counters, same as
    the full-sweep loop's own `key = f"{rel}::{part}"`."""
    n_parts = 0
    passes = 0
    skips: list[list[str]] = []
    fails: list[list[str]] = []
    known_hits: list[list[str]] = []
    for part, ref in sorted(g["parts"].items()):
        n_parts += 1
        if unavailable is not None:
            skips.append([part, unavailable])
            continue
        if rparts is None:
            skips.append([part, r_errs.get(rel, "no rust record for the asset")])
            continue
        cand = rparts.get(part)
        if cand is None:
            skips.append([part, "the Rust realizer produced no such part"])
            continue
        if isinstance(cand, str):
            skips.append([part, cand])
            continue
        m = mesh_metrics(cand[0], cand[1], ref["probe_box"])
        bad = []
        for metric, msg in compare_part(ref, m):
            if excused(rel, part, metric) is not None:
                continue
            why = KNOWN_DIVERGENCES.get((rel, part, metric))
            if why is not None:
                known_hits.append([part, metric])
                continue
            bad.append(msg)
        if bad:
            fails.append([part, "\n      also: ".join(bad) if verbose else
                         bad[0] + (f"  [+{len(bad) - 1} more; --verbose]"
                                   if len(bad) > 1 else "")])
        else:
            passes += 1
    return {"n_parts": n_parts, "passes": passes, "skips": skips, "fails": fails,
           "known_hits": known_hits}


def run_incremental_grading(rels: list[str], ref_fail: dict, no_shape: set,
                            binary: str, verbose: bool,
                            timing: gate_timing.Table) -> tuple[int, list, list, list, int, set]:
    """`--incremental`'s grading path: realize + grade ONLY the assets whose
    inputs changed since the last recorded run (`grammar_freeze/incremental.py`
    — read its module docstring for the exact input list a cache key covers);
    everything else is read back from
    `grammar_freeze/.incremental_cache/mesh_equiv.json`.

    Returns the SAME 7-tuple shape the full-sweep path in `main()` builds
    inline — (passes, skips, fails, no_golden, n_parts, known_hits,
    unavailable) — so the matrix printing and the baseline ratchet below are
    unaware which path produced them."""
    from grammar_freeze import gate_timing, incremental as INC, rust_bin as RB
    gk = INC.global_key(
        [__file__, gate_timing.__file__, RB.__file__, INC.__file__,
         INDEX_PATH, BASELINE_PATH], binary)
    cache = INC.Cache("mesh_equiv")
    gradable = [r for r in rels if r not in ref_fail and r not in no_shape]
    changed, reused, keys, errors = INC.partition(
        gradable, gk, lambda r: golden_path(r), cache)
    INC.print_summary("mesh_equiv", len(gradable), len(changed), len(reused))
    for r, e in sorted(errors.items()):
        print(f"  --incremental: {r}: {e} — treated as changed", file=sys.stderr)

    ms_out: dict[str, float] = {}
    r_meshes, r_errs, unavailable = rust_meshes_files(binary, changed, ms_out)
    timing.rust_ms.update(ms_out)

    passes = 0
    skips: list[tuple[str, str]] = []
    fails: list[tuple[str, str]] = []
    no_golden: list[str] = []
    n_parts = 0
    known_hits: set[tuple[str, str, str]] = set()
    new_records: dict[str, dict] = {}
    for rel in gradable:
        g = load_golden(rel)
        if g is None:
            no_golden.append(rel)
            continue
        if rel in reused:
            record = reused[rel]
        else:
            rparts = r_meshes.get(rel)
            with timing.time_compare(rel):
                record = _grade_one_asset(rel, g, rparts, unavailable, r_errs, verbose)
            if rel in keys:
                new_records[rel] = record
        passes += record["passes"]
        n_parts += record["n_parts"]
        for part, msg in record["skips"]:
            skips.append((f"{rel}::{part}", msg))
        for part, msg in record["fails"]:
            fails.append((f"{rel}::{part}", msg))
        for part, metric in record["known_hits"]:
            known_hits.add((rel, part, metric))

    # Merge onto the PRIOR cache rather than replace it outright: `gradable`
    # can be a subset (`--only` narrows `rels`, which narrows `gradable`), and
    # overwriting the whole file with just that subset would drop every OTHER
    # asset's cached verdict — forcing a needless full re-grade of the rest of
    # the corpus on the next unscoped `--incremental` run.
    merged = dict(cache.load(gk))
    merged.update({rel: {"key": keys[rel], "record": reused[rel]} for rel in reused})
    merged.update({rel: {"key": keys[rel], "record": new_records[rel]}
                   for rel in new_records if rel in keys})
    cache.save(gk, merged)
    return passes, skips, fails, no_golden, n_parts, known_hits, unavailable


# ====================================================================== main ==
def _opt(argv: list[str], name: str) -> str | None:
    """`--name VALUE` from `argv`, or None."""
    return argv[argv.index(name) + 1] if name in argv else None


def main(argv: list[str]) -> int:
    wall_start = time.monotonic()
    verbose = "--verbose" in argv or "-v" in argv
    gate = "--gate" in argv
    update = "--update-baseline" in argv
    if _opt(argv, "--only") and (gate or update):
        print("--only grades a SUBSET, so its counts are not the ratchet's. "
              "Drop --gate/--update-baseline, or drop --only.", file=sys.stderr)
        return 2

    blunt = selftest()
    if blunt:
        print("mesh_equiv COMPARATOR SELF-TEST FAILED — the metric comparator can "
              "no longer see a divergence class it is supposed to catch. Every "
              "count below would be untrustworthy:", file=sys.stderr)
        for b in blunt:
            print(f"  * {b}", file=sys.stderr)
        return 2
    if "--selftest" in argv:
        from grammar_freeze import bake_cache as BC
        blunt = BC.selftest()
        if blunt:
            print("mesh_equiv BAKE-CACHE SELF-TEST FAILED:", file=sys.stderr)
            for b in blunt:
                print(f"  * {b}", file=sys.stderr)
            return 2
        print("mesh_equiv comparator + bake-cache self-test: OK")
        return 0
    only = _opt(argv, "--only")
    if "--seed-cache" in argv:
        return seed_cache()
    if "--bake-goldens" in argv:
        if "--changed" in argv:
            if only is not None:
                print("--changed already bakes the minimal set; drop --only",
                      file=sys.stderr)
                return 2
            return bake_changed(verbose, _opt(argv, "--dump-meshes"))
        return bake_goldens(True, verbose, only, _opt(argv, "--dump-meshes"))
    if "--bake-check" in argv:
        return bake_goldens(False, verbose, only, _opt(argv, "--dump-meshes"))

    rels = [r for r in target_files() if only is None or only in r]
    index = load_index()
    if index is None:
        print(f"!! no golden index at {os.path.relpath(INDEX_PATH, REPO)} — run "
              f"--bake-goldens (needs Blender 5.x)", file=sys.stderr)
        return 2
    # Every asset-level count is restricted to the graded set, so `--only` reports
    # its subset honestly instead of mixing a subset's parts with the corpus's
    # asset counts.
    inscope = set(rels)
    ref_fail = {r: v for r, v in index.get("ref_fail", {}).items() if r in inscope}
    partial = {r: v for r, v in index.get("partial", {}).items() if r in inscope}
    no_shape = {r for r in index.get("no_shape", ()) if r in inscope}
    if index.get("recipe") != recipe_block():
        print("!! the committed goldens were baked with a DIFFERENT sampling "
              f"recipe: {index.get('recipe')} vs {recipe_block()} — re-bake",
              file=sys.stderr)
        return 2

    # ---- the Rust side (absent today; every part SKIPs with the reason)
    from grammar_freeze import rust_bin as RB
    unavailable: str | None = None
    r_meshes: dict = {}
    r_errs: dict = {}
    # A realizer that is not a CLI (the wasm bundle is the target) can still be
    # graded: dump its output in the `aitna realize --json` contract and point
    # this at the file. It is also how the FAIL path is exercised before any
    # Rust realizer exists — `--bake-goldens --dump-meshes` writes a contract
    # dump of the REFERENCE meshes, and grading those must be all-PASS.
    from grammar_freeze import gate_timing
    timing_json = _opt(argv, "--timing-json")
    timing_table = "--timing-table" in argv
    ms_out: dict[str, float] = {}
    # `--update-baseline` ALWAYS forces a full sweep (`incremental.py`'s module
    # docstring) — a baseline must never be pinned from partial (cached)
    # evidence, so an incremental run never even offers to write one.
    incremental = "--incremental" in argv and not update

    from_file = os.environ.get("AITNA_MESH_EQUIV_RUST_JSON")
    binary = None if from_file else RB.resolve(RB.DEFAULT_BIN)
    ran_incremental = False
    if from_file:
        with open(from_file) as fh:
            r_meshes, r_errs, unavailable = parse_realize_ndjson(
                [ln for ln in fh if ln.strip()], ms_out)
        print(f"candidate meshes from {from_file} "
              f"(AITNA_MESH_EQUIV_RUST_JSON), not from the Rust CLI")
        if incremental:
            print("--incremental ignored: a candidate file (AITNA_MESH_EQUIV_"
                  "RUST_JSON) is not a binary this run can re-invoke per asset",
                  file=sys.stderr)
    elif binary is None:
        unavailable = ("no Rust binary (set AITNA_RUST_BIN or build "
                       "rust/target/debug/aitna)")
        if incremental:
            print("--incremental ignored: no Rust binary to grade", file=sys.stderr)
    else:
        try:
            RB.assert_fresh(binary, "mesh_equiv", REPO)
        except RB.StaleBinary as ex:
            print(f"mesh_equiv REFUSES to run — {ex}", file=sys.stderr)
            return 2
        if incremental:
            timing = gate_timing.Table()
            (passes, skips, fails, no_golden, n_parts, known_hits,
             unavailable) = run_incremental_grading(rels, ref_fail, no_shape,
                                                     binary, verbose, timing)
            ran_incremental = True
        else:
            r_meshes, r_errs, unavailable = rust_meshes(binary, REPO, ms_out)
    if not ran_incremental:
        timing = gate_timing.Table(ms_out)

    # ---- grade
    if not ran_incremental:
        passes = 0
        skips: list[tuple[str, str]] = []
        fails: list[tuple[str, str]] = []
        no_golden: list[str] = []
        n_parts = 0
        known_hits: set[tuple[str, str, str]] = set()
        for rel in rels:
            if rel in ref_fail or rel in no_shape:
                continue
            g = load_golden(rel)
            if g is None:
                no_golden.append(rel)
                continue
            rparts = r_meshes.get(rel)
            with timing.time_compare(rel):
                for part, ref in sorted(g["parts"].items()):
                    n_parts += 1
                    key = f"{rel}::{part}"
                    if unavailable is not None:
                        skips.append((key, unavailable))
                        continue
                    if rparts is None:
                        skips.append((key, r_errs.get(rel, "no rust record for the asset")))
                        continue
                    cand = rparts.get(part)
                    if cand is None:
                        skips.append((key, "the Rust realizer produced no such part"))
                        continue
                    if isinstance(cand, str):
                        skips.append((key, cand))
                        continue
                    m = mesh_metrics(cand[0], cand[1], ref["probe_box"])
                    bad = []
                    for metric, msg in compare_part(ref, m):
                        if excused(rel, part, metric) is not None:
                            continue   # the REFERENCE is unstable here, not the port
                        why = KNOWN_DIVERGENCES.get((rel, part, metric))
                        if why is not None:
                            known_hits.add((rel, part, metric))
                            continue
                        bad.append(msg)
                    if bad:
                        fails.append((key, "\n      also: ".join(bad) if verbose else
                                      bad[0] + (f"  [+{len(bad) - 1} more; --verbose]"
                                                if len(bad) > 1 else "")))
                    else:
                        passes += 1

    if timing_table:
        timing.print_table("mesh_equiv")
    if timing_json:
        timing.write_json(timing_json, "mesh_equiv", time.monotonic() - wall_start)

    # ------------------------------------------------------------- the matrix
    print("=" * 72)
    print("ε MESH DIFFERENTIAL — Blender-baked metric goldens  vs  `aitna realize`")
    print("=" * 72)
    print(f"corpus assets:                    {len(rels)}")
    print(f"assets with goldens:              "
          f"{len(rels) - len(ref_fail) - len(no_shape) - len(no_golden)}")
    print(f"parts graded:                     {n_parts}")
    print("-" * 72)
    print(f"  PASS      (within tolerance)    {passes}")
    print(f"  SKIP      (no Rust mesh)        {len(skips)}")
    print(f"  FAIL      (outside tolerance)   {len(fails)}")
    print(f"  ref-fail  (assets)              {len(ref_fail)}")
    print(f"  partial   (assets)              {len(partial)}")
    print(f"  no-shape  (library modules)     {len(no_shape)}")
    print(f"  no-golden (assets)              {len(no_golden)}")
    print("-" * 72)
    if unavailable:
        print(f"every part SKIPped: {unavailable}")

    if skips and verbose:
        groups: dict[str, list[str]] = {}
        for k, msg in skips:
            groups.setdefault(msg, []).append(k)
        print(f"\n== SKIP breakdown ({len(skips)} parts, {len(groups)} reasons) ==")
        for reason in sorted(groups, key=lambda r: -len(groups[r])):
            print(f"  {len(groups[reason]):>4}×  {reason}")
            for k in groups[reason][:40]:
                print(f"          {k}")
    if fails:
        print(f"\n== FAIL — outside tolerance ({len(fails)}) ==")
        for k, msg in fails:
            print(f"  {k}\n      {msg}")
    else:
        print("\n== FAIL: ZERO ==")
    if no_golden:
        print(f"\n== no-golden ({len(no_golden)}) — re-run --bake-goldens ==")
        for r in no_golden[:40]:
            print(f"  {r}")
    if ref_fail and verbose:
        print(f"\n== ref-fail ({len(ref_fail)}) — the Blender reference could not "
              f"realize these ==")
        for r, why in sorted(ref_fail.items()):
            print(f"  {r}: {why}")
    if partial and verbose:
        print(f"\n== partial ({len(partial)}) — realized with parts DROPPED at eval ==")
        for r, why in sorted(partial.items()):
            print(f"  {r}: {'; '.join(why)[:160]}")

    if REFERENCE_UNSTABLE:
        print(f"\n== REFERENCE UNSTABLE — the topology metrics "
              f"({', '.join(TOPOLOGY)}) are NOT gated on these parts "
              f"({len(REFERENCE_UNSTABLE)}) ==")
        for (rel, part), why in sorted(REFERENCE_UNSTABLE.items()):
            print(f"  {rel}::{part}\n      {why}")
        print("  Volume, AABB and the probe distances stay gated on them. "
              "Re-measure when the port lands — the pin should become "
              "unnecessary.")

    stale_pins = sorted(set(KNOWN_DIVERGENCES) - known_hits)
    if KNOWN_DIVERGENCES:
        print(f"\n== KNOWN DIVERGENCE — real, pinned, UNDECIDED "
              f"({len(known_hits)}/{len(KNOWN_DIVERGENCES)} still observed) ==")
        for (rel, part, metric), why in sorted(KNOWN_DIVERGENCES.items()):
            mark = ("observed" if (rel, part, metric) in known_hits
                    else "NOT OBSERVED (stale pin)")
            print(f"  [{mark}] {rel}::{part} {metric}\n      {why}")

    counts = {"pass": passes, "skip": len(skips), "fail": len(fails),
              "ref_fail": len(ref_fail), "partial": len(partial),
              "no_shape": len(no_shape), "no_golden": len(no_golden)}
    if update:
        old = load_baseline()
        if old is not None:
            regressions, _ = check_baseline(counts, old)
            for r in regressions:
                print(f"\n!! pinning a REGRESSION: {r}")
            if regressions:
                print("   That is allowed — but say WHY in the commit message; the "
                      "baseline diff is the review surface.")
        write_baseline(counts)
        print(f"\nwrote baseline → {os.path.relpath(BASELINE_PATH, REPO)}\n"
              f"  COMMIT it with the change that moved the numbers.")
        return 0

    base = load_baseline()
    baseline_bad = False
    if base is None:
        print(f"\n!! no baseline at {os.path.relpath(BASELINE_PATH, REPO)} — run "
              f"with --update-baseline to pin one")
        baseline_bad = gate
    else:
        regressions, improvements = check_baseline(counts, base)
        print("\n" + "-" * 72)
        print("BASELINE RATCHET  (grammar_freeze/mesh_equiv_baseline.json)")
        for key, _good, label in _GATED:
            was = base.get("counts", {}).get(key)
            now = counts[key]
            print(f"  {label:<20} baseline {was!s:>5}   now {now:>5}"
                  f"{'' if was == now else '  <== MOVED'}")
        if regressions:
            print("\n  REGRESSION — mesh parity got WORSE:")
            for r in regressions:
                print(f"    * {r}")
            print("  Do NOT update the baseline to make this green. Fix the part(s) "
                  "above.")
        if improvements:
            print("\n  IMPROVEMENT — better than the pinned baseline. Ratchet it in:")
            for i in improvements:
                print(f"    * {i}")
            print("    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py "
                  "--update-baseline")
        if not regressions and not improvements:
            print("  unchanged — ratchet holds")
        baseline_bad = bool(regressions or improvements)

    if stale_pins:
        print("\n  STALE PIN — a KNOWN_DIVERGENCES entry no longer fires; delete it "
              "from grammar_freeze/mesh_equiv.py:")
        for rel, part, metric in stale_pins:
            print(f"    * {rel}::{part} {metric}")

    # Two exit contracts, the `ir_equiv` split: report mode reddens only on FAIL,
    # so an exploratory run mid-fix is not gratuitously red; `--gate` reddens on
    # any MOVEMENT, so an improvement gets recorded instead of absorbed. A STALE
    # PIN is neither kind of movement — it is a `KNOWN_DIVERGENCES` row that lies
    # about a real divergence RIGHT NOW — so it reddens BOTH contracts, not just
    # `--gate`. Before this, a bare (non-`--gate`) run printed "STALE PIN" and
    # still exited 0, so a contributor iterating locally saw green and pushed; the
    # `--gate` run in CI (the Rust release mesh gate shells out to this script
    # with `--gate`) then caught it, reading as a surprise post-push failure for a
    # divergence the local run had already shown, unread. See RESEARCH.md, the
    # mast_platform genus pin entry. `verdict()` (above) is unit-tested in
    # `selftest()`, which runs unconditionally at the top of this function.
    if gate:
        return verdict(gate, baseline_bad, stale_pins, fails)
    if unavailable is not None:
        # `--gate` already reddens this case (SKIP moves off the pinned
        # baseline, a REGRESSION). Report mode does not consult the baseline
        # at all, so with every part SKIPped, `fails` is empty and the report
        # would return 0 — "FAIL: ZERO" reading as a clean pass when in fact
        # the comparison never ran (see same_source_equiv's RUST-missing case,
        # RESEARCH.md). Make it loud and give it its own exit code: distinct
        # from 0 (clean, actually compared) and 1 (a real FAIL, actually
        # compared), same convention as same_source_equiv.
        _print_mesh_unavailable_banner(unavailable)
        return 2
    return verdict(gate, baseline_bad, stale_pins, fails)


def _print_mesh_unavailable_banner(reason: str) -> None:
    print(f'\n{"#" * 78}', file=sys.stderr)
    print('# THE MESH COMPARISON DID NOT RUN — every part SKIPped.', file=sys.stderr)
    print(f'#   reason: {reason}', file=sys.stderr)
    print('# This is NOT a passing result, no matter how "FAIL: ZERO" reads above.',
          file=sys.stderr)
    print('# Build/point at a Rust binary and re-run. Exit code 2.', file=sys.stderr)
    print(f'{"#" * 78}\n', file=sys.stderr)


def _argv_after_ddash() -> list[str]:
    """Blender passes the script's own arguments after a bare `--`."""
    return sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:]


if __name__ == "__main__":
    _args = _argv_after_ddash()
    if _args and _args[0] == "--bake-worker":
        raise SystemExit(bake_worker(_args[1], _args[2],
                                     _args[3] if len(_args) > 3 else None))
    raise SystemExit(main(_args))
