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
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna.bpy import evaluator as E          # noqa: E402
from aitna.bpy import realize as R            # noqa: E402
from aitna.bpy import render as RD            # noqa: E402

ASSETS = os.path.join(os.path.dirname(HERE), "assets", "lib")
CORPUS = os.path.join(os.path.dirname(HERE), "eval", "programs")
FIXTURES = [
    ("hinge_walker.aitna", "hinge_walker"),   # nested hinge chains + mirror instance
    ("belt_curve.aitna", "belt_curve"),        # travel joints on a curved path
    ("rail_carrier.aitna", "rail_slider"),     # arm unit riding a slide parent
    ("rail_carrier.aitna", "rail_traveler"),   # arm unit riding a TRAVEL parent
    # NESTED-INSTANCE channels (a sub-shape's OWN `animate`/joint riding an
    # instanced copy, `::`-namespaced through the assembly) — added after the
    # render-path investigation that traced a "the GIF never animates" report
    # to camera framing, not the rig: this locks the JOINT math parity in for
    # the two shapes of nesting the corpus actually has, so a future regression
    # in the value↔Blender rig lowering (not the camera) fails HERE, loudly,
    # instead of looking like an unrelated framing issue again.
    (os.path.join(CORPUS, "station_clock.aitna"), "station_clock"),
    #   1 level: `clock_face` instanced as `clock_head`, `animate hand_spin`
    #   declared INSIDE the sub-shape (RESEARCH.md, "nested joint animate").
    (os.path.join(CORPUS, "maintenance_gantry.aitna"), "maintenance_gantry"),
    #   3 levels: maintenance_gantry → upper_assembly → arm_module →
    #   service_cage, each with its own joint (`slew`, `lift`, `flap_pivot`).
    # a member that rides a joint INSIDE another instance (opsem section 5, "A port
    # carries"): its joint parent can come later in the joint list
    ("port_carry_probe.aitna", "port_carry_probe"),
    ("mechanism_chain.aitna", "mechanism_chain"),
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
    path = fname if os.path.isabs(fname) else os.path.join(ASSETS, fname)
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


def test_solar_quaternion_continuity():
    """The solar field's atan2-derived yaw crosses +pi/-pi on several mirrors.
    Both values denote neighboring orientations, so every backend must choose
    compatible quaternion representatives instead of feeding opposite signs
    into an interpolator. This is the Blender half of the cross-backend fixture;
    `aitna-wasm/tests/realize_glb.rs` reads the same canonical source."""
    clear()
    path = os.path.join(CORPUS, "solar_concentrator.aitna")
    nodes = parse(open(path).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef)
              and n.name == "solar_concentrator")
    bdir = os.path.dirname(path)
    _, joints, part_owner = E.eval_assembly(sd, {}, nodes, bdir)
    proxies = {}
    for pname in part_owner:
        obj = bpy.data.objects.new(pname + "_continuity_proxy", None)
        bpy.context.scene.collection.objects.link(obj)
        proxies[pname] = obj
    rig = R.build_rig(proxies, joints, part_owner)
    joint_keyed, coupled, material, geom = RD.resolve_channels(
        sd, rig, "drive", nodes, bdir)
    # the clock also sets the glow of the receiver, so it is a material channel too
    if joint_keyed or [n for n, _ in material] != ["drive"] or geom or len(coupled) != 1:
        check("solar quaternion continuity fixture resolves", False,
              f"joint={joint_keyed} coupled={coupled} material={material} geom={geom}")
        return
    targets = coupled[0][2]      # 36 heliostats of two hinges, and three rams
    rest = {name: rig[name]["empty"].rotation_quaternion.copy()
            for name in targets}
    RD.drive_rig(sd, rig, joint_keyed, coupled, 24, nodes, bdir)
    dg = bpy.context.evaluated_depsgraph_get()
    worst = 1.0
    for name in targets:
        previous = rest[name]
        for frame in range(1, 25):
            bpy.context.scene.frame_set(frame)
            dg.update()
            q = rig[name]["empty"].rotation_quaternion.copy()
            worst = min(worst, previous.dot(q))
            previous = q
    check(f"solar quaternion keys stay in one hemisphere ({len(targets)} joints, "
          f"min dot {worst:.6f})", len(targets) == 75 and worst >= -1e-7)


# --------------------------------------------------------------------------- #
#  3. resolve_channels — nested-instance channel discovery                    #
# --------------------------------------------------------------------------- #
# A render.py investigation (a "the GIF never animates the hand" report) found
# the JOINT-channel path was always sound (§2 above already pins that); the
# real gaps were in `--anim NAME` name resolution and in discovering a
# material-only channel declared entirely inside a nested sub-shape. Both used
# to fail SILENTLY — a bad/ambiguous name fell into a fabricated no-op "geom"
# channel, and a nested-only material animate never entered the candidate list
# at all. Both now either resolve or print an explicit note; this pins the
# CONTRACT (not the note text, which is prose) so neither regresses quietly.
NESTED_MAT_ONLY = """
glow_pod = shape {
  param blink: ratio in 0..1 = 0
  let lamp: Material = material(base_colour: (blink, 0.1, 0.1), metallic: 0, roughness: 0.6)
  part dome = sphere(0.2)
  finish dome with:lamp
  animate blink loop period: 1.2
}

nested_mat_probe = shape {
  part stalk = cyl(0.05, 0.4)
  part head = glow_pod |> move((0, 0, 0.4))
}
"""


def test_channel_resolution():
    # (a) `--anim hand_spin` — the bare leaf of the nested channel
    # `clock_head::hand_spin` (station_clock: `clock_face` instanced as
    # `clock_head`, `animate hand_spin` declared INSIDE clock_face) — must
    # resolve to that one channel, not fall into the empty-meta "geom" no-op
    # `pick_anim_param` used to hand back for an unrecognized name.
    clear()
    path = os.path.join(CORPUS, "station_clock.aitna")
    nodes = parse(open(path).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "station_clock")
    bdir = os.path.dirname(path)
    objs, rig = RD.build(nodes, {})
    RD.PROGRAM, RD.BASE_DIR = nodes, bdir
    joint_keyed, coupled, material, geom = RD.resolve_channels(
        sd, rig, "hand_spin", nodes, bdir)
    check("--anim bare leaf resolves the nested joint channel",
          [n for n, _ in joint_keyed] == ["clock_head::hand_spin"]
          and not coupled and not material and not geom,
          f"got joint_keyed={joint_keyed} coupled={coupled} material={material} geom={geom}")

    # (b) a material-only `animate` declared entirely inside a nested sub-shape
    # (no joint DOF, so `assembly_animations`'s joint-stamp walk can't see it):
    # must not silently land as a no-op `geom` channel — `resolve_channels`
    # must return every bucket EMPTY (main() then reports "no animatable
    # channel found" instead of a false "animating param …").
    clear()
    nodes2 = parse(NESTED_MAT_ONLY)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "nested_mat_probe")
    objs2, rig2 = RD.build(nodes2, {})
    RD.PROGRAM, RD.BASE_DIR = nodes2, None
    jk2, cp2, mt2, gm2 = RD.resolve_channels(sd2, rig2, None, nodes2, None)
    check("nested material-only animate never falls into a silent geom no-op",
          not jk2 and not cp2 and not mt2 and not gm2,
          f"got joint_keyed={jk2} coupled={cp2} material={mt2} geom={gm2}")
    found = E.assembly_material_animations(sd2, nodes2, None)
    check("assembly_material_animations names the dropped channel",
          [a["name"] for a in found] == ["head::blink"], f"got {found}")


def main():
    print("-- rig parity (rigmath vs Blender)")
    test_track_quat_fuzz()
    test_sweep_parity()
    test_solar_quaternion_continuity()
    for fname, shape in FIXTURES:
        test_pose_parity(fname, shape)
    test_channel_resolution()
    n = len(FAILS)
    print(f"rig parity tests: {'ALL PASSED' if not n else str(n) + ' FAILED'}")
    return n


if __name__ == "__main__":
    rc = main()
    sys.exit(0 if rc == 0 else 1)
