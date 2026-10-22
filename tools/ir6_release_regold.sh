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
#   4. the `review.rs` test wires and the `rotation_pivot` expectations
#      rewritten (the plan's §J.6 lists why);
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
