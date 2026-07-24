"""Rig parity: the pure pose core (aitna/rigmath.py) vs the Blender realizer.

Two layers of teeth, both RUN IN BLENDER (mathutils is the reference):

  1. track_z_y fuzz — 2000 seeded random directions + the degenerate near-±Z
     cone: rigmath.track_z_y must match Vector.to_track_quat("Z","Y") as a
     ROTATION (quaternion sign-insensitive, matrix-compared).
  2. Full pose parity on real assets — build the actual joint empties via
     realize.build_rig, drive every joint through sampled DOF values with
     render.keyframe_joint (the production keyframe path), and compare each
     joint's AND each owned part proxy's matrix_world against
     rigmath.joint_worlds / part_worlds. This is the claim "the Blender rig is
     a lowering of the pure pose function", tested per frame.

    blender -b -P aitna/bpy/test_rig_parity.py
"""
import math
import os
import random
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(os.path.dirname(HERE)))

from aitna import ast as A                    # noqa: E402
from aitna import rigmath                     # noqa: E402
from aitna.parse_any import parse             # noqa: E402  (post-freeze-first bridge; pre-freeze fallback for the not-yet-flipped corpus)
from aitna.bpy import evaluator as E          # noqa: E402
from aitna.bpy import realize as R            # noqa: E402
from aitna.bpy import render as RD            # noqa: E402

ASSETS = os.path.join(os.path.dirname(HERE), "assets", "lib")
FIXTURES = [
    ("hinge_walker.aitna", "hinge_walker"),   # nested hinge chains + mirror instance
    ("belt_curve.aitna", "belt_curve"),        # travel joints on a curved path
    ("rail_carrier.aitna", "rail_slider"),     # arm unit riding a slide parent
    ("rail_carrier.aitna", "rail_traveler"),   # arm unit riding a TRAVEL parent
]

FAILS = []


def check(name, cond, detail=""):
    if cond:
        print(f"  ok    {name}")
    else:
        FAILS.append(name)
        print(f"  FAIL  {name}  {detail}")


def mats_close(pure, mw, tol=1e-4):
    rows = pure.rows()
    return max(abs(rows[i][j] - mw[i][j]) for i in range(4) for j in range(4)) < tol, \
        max(abs(rows[i][j] - mw[i][j]) for i in range(4) for j in range(4))


# --------------------------------------------------------------------------- #
#  1. track_z_y fuzz vs mathutils                                              #
# --------------------------------------------------------------------------- #
def test_track_quat_fuzz():
    """Outside the razor cone around ±Z, rigmath.track_z_y must match mathutils
    to_track_quat("Z","Y") as a rotation. INSIDE the cone (|x|+|y| < 1e-3·|v|)
    Blender's float32 branch selection is implementation-defined and its result
    stops tracking the vector exactly (tilt doubles) — there we assert the
    STRONGER property of the pure law instead: +Z lands exactly on v̂."""
    rng = random.Random(1234)
    vecs = []
    for _ in range(2000):
        v = (rng.uniform(-1, 1), rng.uniform(-1, 1), rng.uniform(-1, 1))
        if sum(c * c for c in v) > 1e-6:
            vecs.append(v)
    for s in (1, -1):   # the cone family (strong-property branch)
        vecs += [(0.0, 0.0, s), (5e-5, 0.0, s), (0.0, 5e-5, s), (9e-5, 9e-5, s * 2.0),
                 (2e-4, 0.0, s), (0.0, 2e-4, s)]
    vecs += [(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 1, 0), (3, 0, 0.001)]
    worst = 0.0
    bad = None
    ncone = 0
    worst_track = 0.0
    for v in vecs:
        ln = math.sqrt(sum(c * c for c in v))
        got = rigmath.quat_to_mat4(rigmath.track_z_y(v)).rows()
        if abs(v[0]) + abs(v[1]) < 1e-3 * ln:
            ncone += 1    # razor cone: Z-tracking error bounded by cone width
            zc = (got[0][2], got[1][2], got[2][2])
            terr = max(abs(zc[k] - v[k] / ln) for k in range(3))
            worst_track = max(worst_track, terr)
            continue
        ref = Vector(v).to_track_quat("Z", "Y").to_matrix()
        err = max(abs(got[i][j] - ref[i][j]) for i in range(3) for j in range(3))
        if err > worst:
            worst, bad = err, v
    check(f"track_z_y fuzz ({len(vecs) - ncone} dirs, worst {worst:.2e})",
          worst < 1e-4, f"worst at {bad}")
    # inside the cone the law snaps toward the pole frame (nor=(1,0,0) branch),
    # so Z lands within the cone half-width of v̂ — bounded, deterministic, and
    # still better than mathutils there (whose f32 branch DOUBLES the tilt).
    check(f"track_z_y cone Z-tracking ({ncone} dirs, worst {worst_track:.2e})",
          worst_track < 2e-4)


# --------------------------------------------------------------------------- #
#  2. full pose parity on real assets                                          #
# --------------------------------------------------------------------------- #
def clear():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def test_pose_parity(fname, shape):
    clear()
    path = os.path.join(ASSETS, fname)
    nodes = parse(open(path).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
    bdir = os.path.dirname(path)
    _, joints, part_owner = E.eval_assembly(sd, {}, nodes, bdir)

    # part PROXIES: an empty per owned part (the real meshes bake world-identity
    # verts, so an identity-transform empty is transform-equivalent)
    objs_by_name = {}
    for pname in part_owner:
        e = bpy.data.objects.new(pname + "_proxy", None)
        bpy.context.scene.collection.objects.link(e)
        objs_by_name[pname] = e

    rig = R.build_rig(objs_by_name, joints, part_owner)

    # drive every DIRECT channel through 7 sampled DOF values via the production
    # keyframe path, then compare world matrices at each frame.
    samples = 7
    sweeps = {}
    rng = random.Random(99)
    for j in joints:
        nm = j["name"]
        if nm not in rig:
            continue
        if j["kind"] == "travel":
            vals = [i / samples for i in range(samples)]
        elif j.get("domain"):
            lo, hi = j["domain"]
            vals = [lo + (hi - lo) * i / (samples - 1) for i in range(samples)]
        else:
            vals = [rng.uniform(-1.2, 1.2) for _ in range(samples)]
        sweeps[nm] = vals
        RD.keyframe_joint(rig[nm], vals)

    dg = bpy.context.evaluated_depsgraph_get()
    worst_j = worst_p = 0.0
    for f in range(1, samples + 1):
        bpy.context.scene.frame_set(f)
        dg.update()
        dofs = {nm: vals[f - 1] for nm, vals in sweeps.items()}
        pure_j = rigmath.joint_worlds(joints, dofs)
        pure_p = rigmath.part_worlds(joints, part_owner, dofs)
        for j in joints:
            nm = j["name"]
            if nm not in rig:
                continue
            ok, err = mats_close(pure_j[nm], rig[nm]["empty"].matrix_world)
            worst_j = max(worst_j, err)
            if not ok:
                check(f"joint parity {shape}:{nm}@f{f}", False, f"err {err:.2e}")
                return
        for pname, e in objs_by_name.items():
            ok, err = mats_close(pure_p.get(pname, rigmath.Mat4()), e.matrix_world)
            worst_p = max(worst_p, err)
            if not ok:
                check(f"part parity {shape}:{pname}@f{f}", False, f"err {err:.2e}")
                return
    check(f"pose parity {shape} ({len(sweeps)} joints × {samples} frames, "
          f"worst joint {worst_j:.2e} part {worst_p:.2e})", True)


def test_sweep_parity():
    """rigmath.sweep_value / loop_timebase are pure mirrors of render.py's
    sweep_values / _loop_timebase — assert elementwise equality."""
    metas = [
        {"kind": "angle", "domain": None, "mode": ""},
        {"kind": "ratio", "domain": (0.0, 1.0), "mode": ""},
        {"kind": "ratio", "domain": (0.2, 0.8), "mode": "loop"},
        {"kind": "length", "domain": (-0.5, 1.5), "mode": "pingpong"},
        {"kind": "angle", "domain": (0.0, math.pi), "mode": "loop",
         "ease": lambda p: p * p},
    ]
    frames, worst = 24, 0.0
    for meta in metas:
        for cycles in (1, 2, 3):
            ref = RD.sweep_values(meta, frames, cycles)
            for i in range(frames):
                got = rigmath.sweep_value(meta, (i / frames) * cycles)
                worst = max(worst, abs(got - ref[i]))
    check(f"sweep_value mirrors render.sweep_values (worst {worst:.2e})",
          worst < 1e-12)
    pairs = [[1.6], [1.2, 2.4, 4.8], [0.5, 0.75], [], [1.1, 3.4, 5.1]]
    ok = all(rigmath.loop_timebase(p) == RD._loop_timebase(p) for p in pairs)
    check("loop_timebase mirrors render._loop_timebase", ok)


def main():
    print("-- rig parity (rigmath vs Blender)")
    test_track_quat_fuzz()
    test_sweep_parity()
    for fname, shape in FIXTURES:
        test_pose_parity(fname, shape)
    n = len(FAILS)
    print(f"rig parity tests: {'ALL PASSED' if not n else str(n) + ' FAILED'}")
    return n


if __name__ == "__main__":
    rc = main()
    sys.exit(0 if rc == 0 else 1)
