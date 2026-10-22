#!/bin/bash
# The prepared REGOLD of the IR 6.0 release commit (`B-ZFIGHT` Part 2).
#
# The release commit is NOT made on the Part 2 branch: ruling S9 lets other
# 6.0 constructs join it. This script is the regold half of that commit. Run it
# from the repository root AFTER the code half of the release:
#
#   1. `aitna/ir.py` IR_MAJOR = 6, IR_MINOR = 0, and `rust/aitna-core/src/ir.rs`
#      the same;
#   2. `aitna/ir6.py` and `aitna_core::ir6` deleted, every `enabled()` read as
#      true (the ON behaviour is the only behaviour);
#   3. `ir.migrate_wire` / `AssetIR::migrate` read a 5.x wire (only the header
#      changes: a 5.x number is an INEXACT f64, a `Mat4` keeps `m`);
#   4. the `review.rs` test wires rewritten as 6.0 (the plan's §J.6 lists
#      why; `rotation_pivot` passes ON since ruling Q15, 2026-10-22);
#   5. the wasm export `ir6_set`, the IDE's `?ir6=1` flag and
#      `rust/aitna-wasm/tests/ir6.rs` deleted with the switch;
#   6. the `weld_probe` digest of `rust/aitna-wasm/tests/realize_glb.rs`
#      re-pinned (the GLB moves with the 9 values the lowering re-rounds);
#   7. the f64 expectations of `aitna/test_ir_wire_postfreeze.py` rewritten:
#      "piece emission: a rotated circle rail bakes into its plane basis"
#      wants the exact `v = (0, 0, 1)` (not `6.1e-17`), and the path-migration
#      check meets 53 samples (`circle_rail_probe` 48, `rect_rail_probe` 5)
#      that the lowering moves off the pre-D4 wire; re-pin them as lowering
#      deltas or compare the lowered samples;
#   8. `aitna/test_ir_wire.py`'s version rule (a reader accepts the "next"
#      major) and its 5 migration checks read 6.0;
#   9. the `geo_review_equiv` known divergences re-pinned: with the switch ON
#      the Rust review's f64 vertex stream is the exact lowering, so the
#      `f64-exactness` class moves. Measured 2026-10-22: 8 pins go STALE
#      (`conveyor_straight` 1, `conveyor_tee` 3, `truss_probe` 4) and 2 new
#      ones appear (`bench_grinder` spindle/wheel MISSING, `conveyor_tee`
#      junction_cap/out_rail_a and _b EXTRA). The Blender reference does not
#      move (a `--bake-goldens --only` ON run of the 4 assets changes 0
#      verdicts), so the goldens stay; the KNOWN_DIVERGENCES table and the two
#      baselines (`--update-baseline`, both tiers) change.
#
# The 6.0 regold below rewrites 13 + 92 IR goldens and the 4 IDE fixtures.
# The IDE fixtures then carry the exact joint records (`x`); the JS pose port
# reads the lowering beside them, and `node ide/test/pose-conformance.mjs`,
# `test_rigmath` and `test_rig_parity` pass on the regolded files (measured
# 2026-10-22). `aitna/golden/rigmath_golden.json` keeps its bytes.
#
# or BEFORE it, with the switch forced ON, to preview the diff (the default
# below sets AITNA_IR6=1 for that). Every golden is a contract: review the
# diff of each file, and list in the release commit each tie that changes an
# output (ruling Q7; the plan's §J.6 lists the ties the corpus has).
#
# usage: tools/ir6_release_regold.sh [--blender]
set -euo pipefail
export AITNA_IR6=${AITNA_IR6:-1}
export PYTHONPATH=.

# The IR wire goldens (aitna/golden/ir_wire/, the post-freeze set).
python3 -m aitna.test_ir_wire --update
python3 -m aitna.test_ir_wire_postfreeze --update

# The rig golden and the JS port's IR fixtures (ide/test/fixtures/), which
# test_rigmath rewrites from the compiled IR.
REGOLD=1 python3 -m aitna.test_rigmath

# The Rust conformance corpus copies are verbatim sources (no change); the
# cross-kernel ratchets keep their counts (432 / 432 byte-exact with the
# switch ON), so their baselines need no update. Re-check them:
python3 -m grammar_freeze.ir_equiv --gate

# The Blender-side goldens (geometry review, mesh, material, texture,
# animation) read the realized meshes. The lowering moves a vertex by at most
# the rounding of one entry, so the eps-graded gates keep passing; regenerate
# only what the gates report:
if [ "${1:-}" = "--blender" ]; then
  python3 grammar_freeze/mesh_equiv.py --gate || python3 grammar_freeze/mesh_equiv.py --update-baseline
  python3 grammar_freeze/geo_review_equiv.py || python3 grammar_freeze/geo_review_equiv.py --update-baseline
fi

git status --short
