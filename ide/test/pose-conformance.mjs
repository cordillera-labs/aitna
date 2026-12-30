/**
 * Pose-engine conformance: shared/pose.mjs must reproduce the golden vectors
 * emitted by aitna/test_rigmath.py (aitna/golden/rigmath_golden.json).
 * If this fails, the JS port drifted from rigmath — fix pose.mjs, never the
 * golden file (that is regenerated only via REGOLD=1 on the Python side).
 *
 *     node ide/test/pose-conformance.mjs
 */
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { jointWorlds, partWorlds, quatToMat4, samplePolyline, trackZY, travelTurn }
  from "../shared/pose.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const GOLDEN = JSON.parse(readFileSync(
  join(HERE, "..", "..", "aitna", "golden", "rigmath_golden.json"), "utf8"));

const TOL = 1e-6;
let fails = 0;
const check = (name, cond, detail = "") => {
  if (cond) console.log(`  ok    ${name}`);
  else { fails++; console.log(`  FAIL  ${name}  ${detail}`); }
};
const matErr = (a, b) => {
  let w = 0;
  for (let i = 0; i < 16; i++) w = Math.max(w, Math.abs(a[i] - b[i]));
  return w;
};

// track_z_y quats: compare as ROTATIONS (matrix), sign-insensitive
{
  let worst = 0;
  for (const { v, q } of GOLDEN.track_z_y)
    worst = Math.max(worst, matErr(quatToMat4(trackZY(v)), quatToMat4(q)));
  check(`track_z_y (${GOLDEN.track_z_y.length} dirs, worst ${worst.toExponential(1)})`,
        worst < TOL);
}

// the turned travel frame (`rail_turn`)
{
  let worst = 0;
  for (const { turn, v, q } of GOLDEN.travel_turn)
    worst = Math.max(worst, matErr(quatToMat4(travelTurn(turn, v)), quatToMat4(q)));
  check(`travel_turn (${GOLDEN.travel_turn.length} dirs, worst ${worst.toExponential(1)})`,
        GOLDEN.travel_turn.length > 0 && worst < TOL);
}

// sample_polyline probes
{
  let worst = 0;
  for (const p of GOLDEN.sample_polyline) {
    const s = samplePolyline(p.pts, p.t);
    for (let k = 0; k < 3; k++) {
      worst = Math.max(worst, Math.abs(s.point[k] - p.point[k]),
                       Math.abs(s.tangent[k] - p.tangent[k]));
    }
  }
  check(`sample_polyline (${GOLDEN.sample_polyline.length} probes, worst ${worst.toExponential(1)})`,
        worst < TOL);
}

// full asset pose bindings
for (const asset of GOLDEN.assets) {
  // joints as JointNode-ish records straight from the golden dof keys is not
  // enough — the golden stores only matrices, so joint METADATA (kind, pivot,
  // axis, parent, path) must come from the IR. The Python side derived them
  // via compile_ir; to keep this test hermetic (no compiler in node), the
  // golden's per-binding matrices are validated through jointWorlds run on
  // joint records reconstructed from the sibling IR dump if present, else the
  // asset entry is skipped with a note. The service serves the same IR the
  // conformance harness uses in-browser.
  const irPath = join(HERE, "fixtures", `${asset.asset}.ir.json`);
  let joints, owner;
  try {
    const ir = JSON.parse(readFileSync(irPath, "utf8"));
    joints = ir.joints;
    owner = Object.fromEntries(ir.parts.filter((p) => p.owner)
                                        .map((p) => [p.id, p.owner]));
  } catch {
    check(`${asset.asset}: fixtures/${asset.asset}.ir.json missing`, false,
          "regenerate with: python -m aitna.cli <file> --ir > fixture");
    continue;
  }
  let worstJ = 0, worstP = 0;
  for (const b of asset.bindings) {
    const jw = jointWorlds(joints, b.dofs);
    const pw = partWorlds(joints, owner, b.dofs);
    for (const [n, m] of Object.entries(b.joints))
      worstJ = Math.max(worstJ, matErr(jw.get(n), m));
    for (const [n, m] of Object.entries(b.parts))
      worstP = Math.max(worstP, matErr(pw.get(n), m));
  }
  check(`${asset.asset} poses (${asset.bindings.length} bindings, ` +
        `worst joint ${worstJ.toExponential(1)} part ${worstP.toExponential(1)})`,
        worstJ < TOL && worstP < TOL);
}

console.log(fails ? `pose conformance: ${fails} FAILED` : "pose conformance: ALL PASSED");
process.exit(fails ? 1 : 0);
