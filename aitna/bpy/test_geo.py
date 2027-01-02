"""Blender-side tests for the build-tier geometry review. RUNS INSIDE
BLENDER:

    blender -b -P aitna/bpy/test_geo.py

Builds tiny synthetic Aitna programs, realizes them, runs geo_review, and asserts
which advisories fire — locking in the tricky predicates (z-fight signed
normal + exterior test, carry seating, hidden enclosure), the tier scoping, and
suppression. Exit code 1 on any failure.
"""
import io
import math
import os
import sys
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(os.path.dirname(HERE))
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

from aitna.parser_postfreeze import parse  # noqa: E402
from grammar_freeze.corpus import tested                 # noqa: E402
from aitna.bpy import render as Rnd                  # noqa: E402
from aitna.bpy import realize as Rz                   # noqa: E402
from mathutils import Vector                          # noqa: E402

PASS, FAIL = [], []


def codes_for(src, mode, anim_target=None):
    Rnd.clear_scene()
    nodes = parse(src)
    Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."   # attach/joint graph needs these (main sets them)
    sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
    objs, _ = Rnd.build(nodes, {})
    advs = Rnd.geo_review(sd, src, objs, mode, anim_target=anim_target)
    return {a["code"] for a in advs}


def check_carry_ablation(name, src, mode, patch, want_fire, tests_nothing):
    """Assert what I-CARRY did BEFORE one named fix, with that fix ablated.

    A fixture that already held before a fix proves nothing about the fix. Each
    I-CARRY fix therefore pins its claim twice: once as the shipped verdict, and
    once here — `patch` restores the pre-fix behaviour, and `want_fire` states
    the verdict the OLD code gave. `patch` maps (module, attribute) to the
    pre-fix value; every attribute is restored in the `finally`.
    `tests_nothing` is the message the failure prints, because a failure here
    means the fixture does not exercise the fix."""
    old = {k: getattr(k[0], k[1]) for k in patch}
    for (mod, attr), value in patch.items():
        setattr(mod, attr, value)
    try:
        codes = codes_for(src, mode)
    except Exception as exc:
        FAIL.append(f"{name}: raised {type(exc).__name__}: {exc}")
        return
    finally:
        for (mod, attr), value in old.items():
            setattr(mod, attr, value)
    if ("I-CARRY" in codes) is not want_fire:
        FAIL.append(f"{name}: {tests_nothing} (got={sorted(codes)})")
    else:
        PASS.append(name)


def check_carry_pre_af12(name, src, mode="standard"):
    """Assert the PRE-AF-12 predicate raised I-CARRY on `src`.

    The two AF-12 fixtures (CARRY_BEARING, CARRY_MOUNTED) claim the fix silences
    a false positive. This pins the other half of the claim: it neutralizes both
    AF-12 exemptions (the bearing test in realize, the explicit-mount map in
    render) and requires I-CARRY to fire."""
    check_carry_ablation(
        name, src, mode,
        {(Rz, "_axisymmetric"): (lambda *a, **k: False),
         (Rnd, "_explicit_hosts"): (lambda sd: {})},
        True, "the old predicate was already silent — the fixture tests nothing")


def check_carry_pre_eps(name, src, mode="standard"):
    """Assert the predicate with `eps` RESTORED raised I-CARRY on `src`.

    `eps = max(0.02, (tmx.z − tmn.z) · 0.5)` scaled the contact tolerance by
    half the ROTOR's height, so a tall rotor called a real gap "touching". The
    exact `_carry_contact` replaces it. This pins that the fixture really is a
    pair `eps` swallowed."""
    def eps_contact(cand, rotor):
        (cmn, cmx), (tmn, tmx) = cand, rotor
        eps = max(0.02, (tmx.z - tmn.z) * 0.5)
        return cmx.z > tmx.z - eps and cmn.z <= tmx.z + eps

    check_carry_ablation(
        name, src, mode, {(Rz, "_carry_contact"): eps_contact}, True,
        "the eps predicate was already silent — the fixture tests nothing")


def check_carry_pre_zero_dof(name, src, mode="standard"):
    """Assert the predicate that reads the REST pose stayed silent on `src`.

    `carry_advisories` reads the rotor at zero DOF, because a rest DOF can open
    the gap the advisory measures. This restores the rest-pose reading and
    requires I-CARRY to be silent, which is the true positive the fix wins
    back."""
    check_carry_ablation(
        name, src, mode, {(Rz, "_zero_dof_bbox"): Rz._world_bbox}, False,
        "the rest-pose predicate already fired — the fixture tests nothing")


def check_carry_pre_wrap_top(name, src, mode="standard"):
    """Assert a guard WITHOUT its below-the-top condition silenced `src`.

    `_wraps_footprint` silences a pair only when the rotor is NESTED in the
    candidate. A wide part resting on a small rotor's top face contains that
    rotor's footprint too, and it is the pair I-CARRY exists for. This drops
    the below-the-top condition and requires the guard to swallow the pair."""
    def contain_only(cand, rotor):
        (cmn, cmx), (tmn, tmx) = cand, rotor
        return (all(cmn[i] <= tmn[i] and cmx[i] >= tmx[i] for i in (0, 1))
                and any(cmn[i] < tmn[i] or cmx[i] > tmx[i] for i in (0, 1)))

    check_carry_ablation(
        name, src, mode, {(Rz, "_wraps_footprint"): contain_only}, False,
        "the containment-only guard already fired — the fixture tests nothing")


def check_carry_pre_wrap(name, src, mode="standard"):
    """Assert the predicate without the HOST guards raised I-CARRY.

    `_wraps_footprint` silences a pair whose candidate surrounds the rotor in
    the plane — the candidate is the host. This removes the guard and requires
    I-CARRY to fire, which is the false positive the fix removes.

    It removes `_lies_inside` with it. The two guards read the SAME relation on
    two different measures, so a candidate that surrounds its rotor in the plane
    also holds the rotor's solid. Ablating one alone proves nothing about it:
    the other still silences the pair."""
    check_carry_ablation(
        name, src, mode,
        {(Rz, "_wraps_footprint"): (lambda cand, rotor: False),
         (Rz, "_lies_inside"): (lambda solid, hull, **k: False)},
        True, "the unguarded predicate was already silent — the fixture tests nothing")


def check_carry_pre_solid(name, src, mode="standard"):
    """Assert the predicate WITHOUT the solid exemption raised I-CARRY.

    `_lies_inside` silences a pair whose rotor turns INSIDE the candidate, on
    the rotor's own solid rather than on its box. A box cannot see that
    relation when either part stands proud on one axis. This removes the
    exemption and requires I-CARRY to fire, which is the false positive the fix
    removes. See DECISIONS.md "I-CARRY reads the rotor's solid, not its box"."""
    check_carry_ablation(
        name, src, mode, {(Rz, "_lies_inside"): (lambda solid, hull, **k: False)},
        True, "the box-only predicate was already silent — the fixture tests nothing")


def _world_verts(objs):
    """All realized vertices in world space (flattens the meshed mount)."""
    pts = []
    for ob in objs:
        if getattr(ob, "data", None) is None or not hasattr(ob.data, "vertices"):
            continue
        mw = ob.matrix_world
        pts.extend(tuple(mw @ v.co) for v in ob.data.vertices)
    return pts


def check_mount(name, src, assertion):
    """Build a surface-mount program, realize it to a MESH, and assert a geometric
    fact about the world-space vertices (the backend really produced the seating)."""
    try:
        Rnd.clear_scene()
        nodes = parse(src)
        objs, _ = Rnd.build(nodes, {})
        ok, detail = assertion(_world_verts(objs))
        (PASS if ok else FAIL).append(name if ok else f"{name}: {detail}")
    except Exception as exc:
        FAIL.append(f"{name}: raised {type(exc).__name__}: {exc}")


def pieces_for(src):
    Rnd.clear_scene()
    nodes = parse(src)
    Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
    objs, _ = Rnd.build(nodes, {})
    pieces, _isl = Rnd.connected_pieces(objs)
    return pieces


def check_pieces(name, src, expected):
    try:
        got = pieces_for(src)
    except Exception as exc:
        FAIL.append(f"{name}: raised {type(exc).__name__}: {exc}")
        return
    if got != expected:
        FAIL.append(f"{name}: expected {expected} pieces, got {got}")
    else:
        PASS.append(name)


def check_finish_rows(name, src, want, code="W-FINISH-EMPTY", tier="standard"):
    """The parts of each row of `code` of the LAST shape of `src`."""
    keep, Rnd.MAIN_SHAPE = Rnd.MAIN_SHAPE, "t"
    try:
        Rnd.clear_scene()
        nodes = parse(src)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        objs, _ = Rnd.build(nodes, {})
        advs = Rnd.geo_review(nodes[-1], src, objs, tier)
    finally:
        Rnd.MAIN_SHAPE = keep
    got = [a["parts"] for a in advs if a["code"] == code]
    (PASS if got == want else FAIL).append(name if got == want else f"{name}: {got}")


def check(name, src, mode, present=(), absent=(), anim_target=None):
    try:
        codes = codes_for(src, mode, anim_target)
    except Exception as exc:
        FAIL.append(f"{name}: raised {type(exc).__name__}: {exc}")
        return
    miss = [c for c in present if c not in codes]
    extra = [c for c in absent if c in codes]
    if miss or extra:
        FAIL.append(f"{name} [{mode}]: missing={miss} unexpected={extra} got={sorted(codes)}")
    else:
        PASS.append(name)


# --- z-fight: flush co-facing exposed coincidence fires; buried interface doesn't
ZF_DECAL = """
t = shape {
  part floor = cube((1, 1, 0.1))
  part decal = cube((0.4, 0.4, 0.02)) |> move((0, 0, 0.04))
}
"""
ZF_STACK = """
t = shape {
  part floor = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2)) |> move((0, 0, 0.15))
}
"""

# --- carry: seated-not-carried fires (animated); gimbal gap doesn't
CARRY_SEATED = """
t = shape {
  part base = cyl(0.3, 0.1)
  part flag = cube((0.1, 0.1, 0.3)) |> move((0, 0, 0.2))
  anchor ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  joint spin = hinge base to:ax -> angle: angle in 0..tau rest: 0
  animate spin loop
}
"""
CARRY_STATIC = CARRY_SEATED.replace("  animate spin loop\n", "")
CARRY_GIMBAL = """
t = shape {
  part base = cyl(0.3, 0.1)
  part dish = cube((0.4, 0.4, 0.05)) |> move((0, 0, 0.6))
  anchor ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  joint spin = hinge base to:ax -> angle: angle in 0..tau rest: 0
  animate spin loop
}
"""
# --- carry: a BEARING is silent (AF-12). The mast stands still INSIDE the rotor's
# bore, on the rotor's own spin axis. All four bbox halves hold — the mast is
# coaxial, so its centroid is in the rotor's footprint, it rises above the rotor
# and it touches — so the pre-AF-12 predicate FIRED here. The mast is a body of
# revolution about that axis, so the rotor's motion moves no point of it a viewer
# can see, and the advisory now says nothing.
CARRY_BEARING = """
t = shape {
  part mast = cyl(0.06, 1.2) |> move((0, 0, 0.6))
  let hub: Solid = annulus(0.08, 0.3) |> extrude(0.16) |> move((0, 0, 0.5))
  let vane: Solid = box((0.28, -0.03, 0.5), (0.6, 0.03, 0.66))
  part rotor = hub ∪ vane
  anchor ax = axis(segment((0, 0, 0.4), (0, 0, 0.8)))
  joint spin = spin rotor to:ax
  animate spin loop period: 1.6
}
"""
# --- carry: an EXPLICIT MOUNT is silent (AF-12). The flag overhangs the spinning
# base's footprint but the author attached it to the static plinth, so the "who
# carries this part?" question already has an answer. The flag does NOT straddle
# the spin axis, so only the mount silences it — this fixture isolates the mount
# half of the fix from the bearing half.
CARRY_MOUNTED = """
t = shape {
  part base = cyl(0.3, 0.1)
  part plinth = box((0.25, -0.2, -0.06), (1, 0.2, 0.04))
  part flag = box((-0.05, -0.05, 0), (0.05, 0.05, 0.3))
  attach flag to:(planar(normal: (0, 0, 1)) on plinth @ (0.05, 0.5))
  anchor ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  joint spin = hinge base to:ax -> angle: angle in 0..tau rest: 0
  animate spin loop
}
"""

# --- carry: a real GAP over a TALL rotor is silent. The lamp floats 0.3 above
# the mast's top. The deleted `eps = max(0.02, (tmx.z − tmn.z) · 0.5)` was 1.0
# here — half the mast's height — so the old predicate called that gap
# "touching" and fired. `_carry_contact` compares the two faces exactly.
CARRY_TALL_GAP = """
t = shape {
  part mast = box((-0.2, -0.2, 0), (0.2, 0.2, 2))
  part lamp = box((-0.1, -0.1, 2.3), (0.1, 0.1, 2.5))
  anchor ax = axis(segment((0, 0, 0), (0, 0, 2)))
  joint slew = hinge mast to:ax -> angle: angle in 0..tau rest: 0
  animate slew loop
}
"""
# --- carry: a rest DOF must not hide a broken chain. The palm is authored FLUSH
# on the forearm's top, and never chains onto `elbow_joint`. The elbow's
# `rest: 0.4` swings the forearm out from under the palm, so the rest pose shows
# a gap and the authored pose shows contact. `_zero_dof_bbox` reads the authored
# pose, so I-CARRY fires. This is `loader_arm`'s defect, in miniature.
CARRY_REST_GAP = """
t = shape {
  part forearm = box((-0.05, -0.05, 0.95), (0.05, 0.05, 1.5))
  part palm = box((-0.08, -0.04, 1.5), (0.08, 0.04, 1.58))
  anchor elbow = axis(segment((-0.1, 0, 0.95), (0.1, 0, 0.95)))
  joint elbow_joint = hinge forearm to:elbow -> bend: angle in 0..1 rest: 0.4
  animate elbow_joint loop
}
"""
# --- carry: the HOST is not the rider. The cabinet surrounds the vane in the
# plane and the vane turns inside it, so the pair reads the wrong way round:
# the remedy `attach cabinet to:(… on vane …)` would hang the cabinet off the
# part it holds. `_wraps_footprint` silences it.
CARRY_WRAP = """
t = shape {
  part cabinet = box((-0.3, -0.3, 0), (0.3, 0.3, 0.4))
  part vane = box((-0.2, -0.2, 0.05), (0.2, 0.2, 0.15))
  anchor ax = axis(segment((0, 0, 0.05), (0, 0, 0.15)))
  joint lean = hinge vane to:ax -> angle: angle in 0..tau rest: 0
  animate lean loop
}
"""

# --- carry: a host whose rotor STANDS PROUD of it is silent. The vane turns
# inside the cabinet, but its nose reaches past the cabinet in +y, so the
# cabinet does NOT contain the vane's footprint and `_wraps_footprint` cannot
# see the relation. 77% of the vane's SOLID lies in the cabinet's convex hull,
# so `_lies_inside` does. This is `drawer_cabinet`'s drawer front, in miniature.
CARRY_PROUD = """
t = shape {
  part cabinet = box((-0.3, -0.3, 0), (0.3, 0.3, 0.4))
  part vane = box((-0.2, -0.2, 0.05), (0.2, 0.45, 0.15))
  anchor ax = axis(segment((0, 0, 0.05), (0, 0, 0.15)))
  joint lean = hinge vane to:ax -> angle: angle in 0..tau rest: 0
  animate lean loop
}
"""

# --- carry: a WIDE part on a SMALL rotor still fires. The table top contains
# the turntable's footprint, but it rests ON the turntable's top face — the
# rotor is not nested inside it. The orientation guard must not read an overhang
# as a host.
CARRY_WIDE_TOP = """
t = shape {
  part turntable = cyl(0.15, 0.1)
  part table_top = box((-0.5, -0.5, 0.05), (0.5, 0.5, 0.09))
  anchor ax = axis(segment((0, 0, -0.05), (0, 0, 0.05)))
  joint spin = hinge turntable to:ax -> angle: angle in 0..tau rest: 0
  animate spin loop
}
"""

# --- hidden: a part fully inside another solid
# AF-429: each vertex of the rod is in one of the two beams, and its middle is in the air.
HIDDEN_ROD = """
t = shape {
  part beams = weld(box((0.05, 0, 0), (0.07, 0.1, 1)), box((-0.07, 0, 0), (-0.05, 0.1, 1)))
  part rod = box((-0.06, 0.04, 0.4), (0.06, 0.06, 0.42))
}
"""

HIDDEN = """
t = shape {
  part shell = cube(1)
  part core = sphere(0.2)
}
"""
HIDDEN_HELD = HIDDEN.replace("sphere(0.2)\n", "sphere(0.2)\n  joint turn = hinge core to:(axis(segment((0, 0, -1), (0, 0, 0)))) "
                             "-> a: angle in 0..1\n")

# --- empty: a boolean that removes everything (B fully contains A) → 0-vertex part.
# The good part builds; the annihilated one must be flagged, not silently vanish.
EMPTY_ANNIH = """
t = shape {
  part solid = cube(1)
  part gone = cone(0.23, 0.07, 0.41) ∖ (prism(7, 0.38, 0.4) |> scale(1.6))
}
"""
EMPTY_OK = """
t = shape {
  part solid = cube(1)
  part real = cone(0.4, 0.1, 0.6) ∖ cyl(0.12, 1.2)
}
"""

# --- W-FINISH-EMPTY: a region finish that resolves to zero faces paints nothing
FINISH_OFFAXIS = """
t = shape {
  let m: Material = material(base_colour: (0.8, 0.2, 0.2))
  part box = cube(1)
  finish (planar(normal: (1, 1, 0)) on box) with:m
}
"""
FINISH_MATCHES = """
t = shape {
  let m: Material = material(base_colour: (0.8, 0.2, 0.2))
  part box = cube(1)
  finish (planar(normal: (0, 0, 1)) on box) with:m
}
"""
# one authored finish is one region for each copy
FINISH_COPIES_SOME = """
unit = shape {
  part body = cube(0.4)
  part cap = cyl(0.1, 0.2) |> move((0, 0, 0.4))
}
t = shape {
  part bank = map(count: 3) of { i: index -> unit() |> rotz(i * 0.35) |> move((i, 0, 0)) }
  finish (planar(normal: (1, 0, 0)) on bank.body) with: material(base_colour: (0, 1, 0))
}
"""
FINISH_COPIES_NONE = FINISH_COPIES_SOME.replace("normal: (1, 0, 0)", "normal: (1, 0, 1)")
FINISH_COPIES_ALL = FINISH_COPIES_NONE.replace("on bank.body", "on bank")
FINISH_PROV_CARVED = """
t = shape {
  let m: Material = material(base_colour: (0.2, 0.3, 0.9))
  let peg: Solid = cyl(0.1, 2)
  part plate = cube((1, 1, 0.2))
  finish (faces from peg(normal: (0, 0, 1))) with:m
}
"""
# --- W-FINISH-AMBIGUOUS: `planar` (names ONE face) catching two disjoint coplanar
# faces — two side-by-side tabs share the +Z normal + top plane, so the selector paints
# both. The cardinality rule flags it (narrow with provenance / a specific selector).
FINISH_AMBIG = """
t = shape {
  let m: Material = material(base_colour: (0.8, 0.2, 0.2))
  part twins = (cube(0.3) |> move((-0.5, 0, 0))) ∪ (cube(0.3) |> move((0.5, 0, 0)))
  finish (planar(normal: (0, 0, 1)) on twins) with:m
}
"""
# --- attach-seated finish: a face-region finish on an ATTACHED part must land on the
# SEATED faces. `plug`'s top cap is charted in plug's OWN (un-seated) frame, so the
# attach seat must be composed into the finish plane or the plane-membership match
# misses (regression: `finish (planar on <attached part> …)` painted nothing).
FINISH_ATTACHED = """
t = shape {
  let m: Material = material(base_colour: (0.2, 0.9, 0.3))
  part base = disc(0.5) |> extrude(0.2)
  part plug = disc(0.15) |> extrude(0.4)
  surface base_top = planar(normal: (0, 0, 1)) on base
  attach plug to:(base_top @ center)
  finish (planar(normal: (0, 0, 1)) on plug) with:m
}
"""

# --- connected_pieces: geometric contiguity across realized parts (attach/move/mirror)
PIECE_FLOAT = """
t = shape {
  part plate = cube((1, 1, 0.1))
  part block = cube(0.3) |> move((0, 0, 0.6))
}
"""                                          # block hovers with a gap → 2 pieces
PIECE_GROUND = """
t = shape {
  part left = cube(1) |> move((0, 0, -5))
  part right = cube(1) |> move((4, 0, -4.99))
}
"""                                          # both stand on the ground, which is not z = 0
PIECE_TOUCH = """
t = shape {
  part plate = cube((1, 1, 0.1))
  part block = cube(0.3) |> move((0, 0, 0.2))
}
"""                                          # block rests on the plate → 1 piece
LOOSE_COPIES = """
cell = shape {
  part plate = cube((1, 1, 0.1))
  part block = cube(0.3) |> move((0, 0, 0.2))
}
t = shape { part row = map(count: 3) of { i: index -> cell() |> move((i * 3, 0, 0)) } }
"""
PIECE_SEATED = """
t = shape {
  part plate = cube((1, 1, 0.1))
  part post = disc(0.15) |> extrude(0.5)
  attach post to:((planar(normal: (0, 0, 1)) on plate) @ center)
}
"""                                          # post's rim rests on the plate's FACE interior → 1 piece
PIECE_MIRROR = """
t = shape {
  part legs = mirror(axis: x) of { cyl(0.05, 0.6) |> move((0.4, 0, 0)) }
}
"""                                          # ONE part, two non-touching copies → 2 pieces

# --- AF-2: the stamping family registers its relation edge (grid … on S bound as a
# part touches its host and must NOT read as I-LOOSE/W-FLOAT).
LOOSE_STAMPED_BANK = """
t = shape {
  part frame = cube((1, 1, 0.1))
  part bolts = grid(rows: 1, cols: 2, gap: 0.3) on (planar(normal: (0, 0, 1)) on frame) of { cyl(0.05, 0.1) }
}
"""                                          # bolts mount on frame's top face → touching, host resolved

# --- AF-2: a `let`-hosted attach — the target traces through an opaque wrapper
# (here `hull`, which `_attach_host_parts` does not walk) to the part the geometry
# lives in. `_attach_hidden_host_parts` resolves it; the lint must now count it.
LOOSE_LET_HOSTED_ATTACH = """
t = shape {
  part frame = cube((1, 1, 0.1))
  let deck = hull(frame)
  part cap = cyl(0.15, 0.05)
  attach cap to:((planar(normal: (0, 0, 1)) on deck) @ center)
}
"""                                          # cap seats on deck's (= frame's) top face → touching

# --- suppression: ignore the z-fight on one of its parts' lines
ZF_SUPPRESSED = """
t = shape {
  part floor = cube((1, 1, 0.1))
  part decal = cube((0.4, 0.4, 0.02)) |> move((0, 0, 0.04))  # aitna-ignore: W-ZFIGHT
}
"""

# --- seam (I-SEAM, intensive): a small block hand-moved to hover a tiny gap above a
# plate's top face, no attach — the "should have attached" footgun. Plate top at
# z=0.05; block half-height 0.1, centre 0.16 → bottom 0.06 → a 0.01 gap.
# I-SEAT-APPROX (DECISIONS.md "§F.1 closed"): a `by:`-seated pad on a swept
# ribbon — an UNTIERED host (chart.py mints no `seat=` at all), so the depth
# law declines and names the generic reason.
SEAT_APPROX_UNTIERED = """t = shape {
  part pad = box((-0.02,-0.02,-0.005),(0.02,0.02,0.005))
  let ribbon: Surface = sweep(segment((-0.1,0,0),(0.1,0,0))) along (arc((0,0,0), radius:0.6, a0:0, a1:3.0))
  attach pad to:ribbon at:(0.5, 0.3) by:(planar(normal:(0,0,-1)) on pad)
}"""
SEAM_GAP = """
t = shape {
  part plate = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2)) |> move((0, 0, 0.16))
}
"""
# properly ATTACHED (related pair excluded) → no seam
SEAM_ATTACHED = """
t = shape {
  part plate = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2))
  attach block to:((planar(normal: (0, 0, 1)) on plate) @ (0.5, 0.5))
}
"""
# a deliberately floating prop (wide gap) → not a missed seat
SEAM_FLOATING = SEAM_GAP.replace("(0, 0, 0.16)", "(0, 0, 0.6)")
# two comparable side-by-side runs a hair apart → coincidental adjacency, not a seat
SEAM_PARALLEL = """
t = shape {
  part rail_a = box((-0.5, -0.02, 0), (0.5, 0.02, 0.04))
  part rail_b = box((-0.5, 0.03, 0), (0.5, 0.07, 0.04))
}
"""
# suppression on the seated part's line
SEAM_SUPPRESSED = """
t = shape {
  part plate = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2)) |> move((0, 0, 0.16))  # aitna-ignore: I-SEAM
}
"""
# SCALE INVARIANCE: SEAM_GAP at a ×1000 grid — same PROPORTIONS (gap = 1% of the
# face). The band is relative to face size at BOTH ends, so it must fire exactly
# like the fractional-grid version (a large unitless coordinate grid reads the same).
SEAM_LARGE_GRID = """
t = shape {
  part plate = cube((1000, 1000, 100))
  part block = cube((300, 300, 200)) |> move((0, 0, 160))
}
"""
# a flush pair on the SAME large grid: a 0.05 gap is 0.017% of the 300-unit face —
# effectively touching, below the relative floor → NOT a seam (the absolute-floor
# bug would have false-fired here).
SEAM_LARGE_TOUCH = """
t = shape {
  part plate = cube((1000, 1000, 100))
  part block = cube((300, 300, 200)) |> move((0, 0, 150.05))
}
"""
# a wider (but still hand-slop) gap: 0.018 = 6% of the 0.3 face — inside the 6.5%
# band, so it fires. Pins the band raised from 5% → 6.5% (corpus-calibrated to
# recover structural seats like a base ring on a plinth / a dish on a bus).
SEAM_WIDER = """
t = shape {
  part plate = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2)) |> move((0, 0, 0.168))
}
"""


# --- chain composition: a child joint rides its parent (the whole reason for
# `on`/nesting). shoulder→upper, elbow→fore mounted `on shoulder`.
CHAIN = """
t = shape {
  part base = cyl(0.3, 0.1)
  part upper = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6)) |> move((0, 0, 0.1))
  part fore = box((-0.04, -0.04, 0), (0.04, 0.04, 0.5)) |> move((0, 0, 0.7))
  anchor sax = axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))
  anchor eax = axis(segment((0, -0.06, 0.7), (0, 0.06, 0.7)))
  joint shoulder = hinge upper to:sax -> a: angle in -1.6..1.6 rest: 0
  joint elbow = hinge fore on shoulder to:eax -> b: angle in -1.6..1.6 rest: 0
  animate shoulder pingpong
  animate elbow pingpong
}
"""


def _world_center(name):
    import bpy
    from mathutils import Vector
    dg = bpy.context.evaluated_depsgraph_get()
    o = bpy.data.objects[name].evaluated_get(dg)
    me = o.to_mesh()
    cs = [o.matrix_world @ v.co for v in me.vertices]
    c = sum(cs, Vector()) / len(cs)
    o.to_mesh_clear()
    return c


# Render-test output: a visual record of each rig test's built+posed asset, written
# to aitna/bpy/renders/tests/ (gitignored) so a reviewer can eyeball what the rig
# tests actually produced.  Best-effort — a render failure never fails the test.
RENDER_DIR = os.path.join(HERE, "renders", "tests")


def _save_render(name, res=420):
    import bpy
    try:
        os.makedirs(RENDER_DIR, exist_ok=True)
        meshes = [o for o in bpy.data.objects if o.type == "MESH"]
        if not meshes:
            return
        Rnd.setup_render(res)
        c, r = Rnd.bounds(meshes)
        Rnd.setup_camera_lights(c, r)
        Rnd.render_to(os.path.join(RENDER_DIR, name + ".png"))
    except Exception as exc:                      # never let a render break a test
        print(f"  (render-test image '{name}' skipped: {type(exc).__name__}: {exc})")


def _best_frame(part, nframes):
    """After the rig is driven over [1..nframes], find the frame where `part` is
    farthest from its frame-1 (rest) pose.  Returns (rest_center, max_disp, frame)
    — robust to the channel's sweep mode/range, so a test asserts on a genuinely
    deflected frame without hard-coding a value."""
    import bpy
    bpy.context.scene.frame_set(1)
    rest = _world_center(part)
    best, bf = 0.0, 1
    for f in range(2, nframes + 1):
        bpy.context.scene.frame_set(f)
        d = (_world_center(part) - rest).length
        if d > best:
            best, bf = d, f
    return rest, best, bf


def test_chain_composition():
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        nodes = _parse(CHAIN)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        objs, rig = Rnd.build(nodes, {})
        # the rig is a TREE: elbow empty nests under shoulder empty; fore mesh
        # parents under the elbow empty.
        if rig["elbow"]["empty"].parent is not rig["shoulder"]["empty"]:
            FAIL.append("chain: elbow empty not parented under shoulder empty")
            return
        if bpy.data.objects["fore"].parent is not rig["elbow"]["empty"]:
            FAIL.append("chain: fore mesh not parented under elbow empty")
            return
        # drive ONLY the shoulder through the REAL pipeline (resolve_channels +
        # drive_rig); the forearm must ride the parent joint.
        Rnd.pose_rig(sd, rig, nodes, None, requested="shoulder", nframes=8)
        _, d, bf = _best_frame("fore", 8)
        if d < 0.2:
            FAIL.append(f"chain: forearm did not ride the shoulder (moved {d:.3f})")
        else:
            PASS.append("chain: forearm rides the parent shoulder joint")
        bpy.context.scene.frame_set(bf)
        _save_render("chain_arm")
    except Exception as exc:
        FAIL.append(f"chain composition: raised {type(exc).__name__}: {exc}")


# --- coupled DOF: ONE driver param feeds two joints; both move in lockstep.
GRIPPER = """
t = shape {
  param grip: length in 0..0.12 = 0
  part claw_l = box((-0.03, -0.03, 0), (0.03, 0.03, 0.22)) |> move((-0.12, 0, 0.08))
  part claw_r = box((-0.03, -0.03, 0), (0.03, 0.03, 0.22)) |> move((0.12, 0, 0.08))
  anchor rl = axis(segment((-0.12, 0, 0.12), (0.12, 0, 0.12)))
  anchor rr = axis(segment((0.12, 0, 0.12), (-0.12, 0, 0.12)))
  joint slide_l = slide claw_l to:rl -> s = grip
  joint slide_r = slide claw_r to:rr -> s = grip
  animate grip over 0..0.1 pingpong
}
"""


def test_coupled_composition():
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        nodes = _parse(GRIPPER)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        objs, rig = Rnd.build(nodes, {})
        # drive the coupled `grip` channel through the REAL pipeline; both claws
        # ride the one driver.  Find the most-deflected frame off the left claw.
        Rnd.pose_rig(sd, rig, nodes, None, requested="grip", nframes=8)
        rest_l, _, bf = _best_frame("claw_l", 8)
        bpy.context.scene.frame_set(1)
        rest_r = _world_center("claw_r")
        bpy.context.scene.frame_set(bf)
        ml, mr = _world_center("claw_l"), _world_center("claw_r")
        # both fingers travelled, and toward the centreline (x→0) symmetrically.
        dl, dr = (ml - rest_l).length, (mr - rest_r).length
        toward = ml.x > rest_l.x and mr.x < rest_r.x
        if dl > 0.05 and dr > 0.05 and toward:
            PASS.append("coupled: one driver closes both gripper claws in lockstep")
        else:
            FAIL.append(f"coupled: claws didn't track the driver (dl={dl:.3f} "
                        f"dr={dr:.3f} toward={toward})")
        _save_render("gripper")
    except Exception as exc:
        FAIL.append(f"coupled composition: raised {type(exc).__name__}: {exc}")


def test_subshape_value_build():
    try:
        Rnd.clear_scene()
        nodes = parse("""
pod = shape {
  param tilt: angle in -1..1 = 0.2
  part body = cube(0.2)
  part dish = box((-0.04, -0.02, 0), (0.04, 0.02, 0.1))
  anchor ax = axis(segment((-0.05, 0, 0), (0.05, 0, 0)))
  joint bend = hinge dish to:ax -> a = tilt
}

tower = shape {
  param scan: angle in -1..1 = 0.35
  part mast = cube(0.4)
  part lower = pod |> move((0.3, 0, 0.2))
  part upper = pod(tilt: scan) |> move((0.3, 0, 0.7))
}
""")
        Rnd.MAIN_SHAPE = "tower"
        Rnd.PROGRAM = nodes
        Rnd.BASE_DIR = None
        objs, rig = Rnd.build(nodes, {"scan": 0.35})
        names = {o.name for o in objs}
        if not {"lower__body", "lower__dish", "upper__body", "upper__dish"} <= names:
            FAIL.append(f"subshape value build: missing harvested helper parts ({sorted(names)})")
            return
        if "lower::bend" not in rig or "upper::bend" not in rig:
            FAIL.append(f"subshape value build: helper joints not harvested ({sorted(rig)[:8]})")
            return
        PASS.append("subshape value build: bare ref and call forms build through Blender path")
        _save_render("subshape_value_build")
    except Exception as exc:
        FAIL.append(f"subshape value build: raised {type(exc).__name__}: {exc}")


def test_geo_review_keeps_subshape_scope():
    try:
        Rnd.clear_scene()
        src = """
pod = shape {
  param tilt: angle in -1..1 = 0.2
  part body = cube(0.2)
  part dish = box((-0.04, -0.02, 0), (0.04, 0.02, 0.1))
  anchor ax = axis(segment((-0.05, 0, 0), (0.05, 0, 0)))
  joint bend = hinge dish to:ax -> a = tilt
}

tower = shape {
  param scan: angle in -1..1 = 0.35
  part mast = cube(0.4)
  part lower = pod |> move((0.3, 0, 0.2))
  part upper = pod(tilt: scan) |> move((0.3, 0, 0.7))
}
"""
        nodes = parse(src)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef" and n.name == "tower")
        Rnd.MAIN_SHAPE = "tower"
        Rnd.PROGRAM = nodes
        Rnd.BASE_DIR = None
        objs, _ = Rnd.build(nodes, {"scan": 0.35})
        buf = io.StringIO()
        with redirect_stdout(buf):
            Rnd.geo_review(sd, src, objs, "standard")
        out = buf.getvalue()
        if "skipped" in out or "unsupported head" in out or "unbound name" in out:
            FAIL.append(f"geo review subshape scope: emitted spurious drift output ({out.strip()})")
            return
        PASS.append("geo review subshape scope: helper-shape refs survive review pass")
    except Exception as exc:
        FAIL.append(f"geo review subshape scope: raised {type(exc).__name__}: {exc}")


def test_polygon_realizes():
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        # an L-shaped (non-convex, 6-point) polygon extruded to a solid
        src = ('t = shape {\n  part p = polygon([(0, 0), (0.6, 0), (0.6, 0.2), (0.2, 0.2), (0.2, 0.6), (0, 0.6)]) |> extrude(0.1)\n}')
        objs, _ = Rnd.build(_parse(src), {})
        o = next((x for x in objs if x.name == "p"), None)
        if o is None or len(o.data.polygons) == 0 or len(o.data.vertices) < 12:
            FAIL.append(f"polygon: did not realize a solid "
                        f"(verts={len(o.data.vertices) if o else 0})")
        else:
            PASS.append("polygon: explicit point list → extruded solid")
    except Exception as exc:
        FAIL.append(f"polygon realize: raised {type(exc).__name__}: {exc}")


def test_non_planar_quad_split():
    """Blender splits each non-planar quad as `aitna/golden/quad_split.json` says. The
    Rust realizer reads the same file (`rust/aitna-core/tests/quad_split.rs`)."""
    import json
    import bpy
    with open(os.path.join(SKILL, "aitna", "golden", "quad_split.json")) as fh:
        g = json.load(fh)
    for q in g["quads"]:
        me = bpy.data.meshes.new("quad")
        me.from_pydata(q["loop"], [], [(0, 1, 2, 3)])
        tris = [set(t.vertices) for t in me.loop_triangles]
        got = sorted(tris[0] & tris[1])
        (PASS if got == q["diagonal"] else FAIL).append(
            f"quad split: {q['name']} (diagonal {got}, want {q['diagonal']})")
        bpy.data.meshes.remove(me)
    try:
        Rnd.clear_scene()
        nodes = parse("\n".join(g["source"]) + "\n")
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        objs, _ = Rnd.build(nodes, {})
        seen = set()
        for o in objs:
            want = g["parts"].get(o.name)
            if want is None:
                continue
            seen.add(o.name)
            mw, me = o.matrix_world, o.data
            vol = area = 0.0
            for t in me.loop_triangles:
                a, b, c = (mw @ me.vertices[i].co for i in t.vertices)
                n = (b - a).cross(c - a)
                vol, area = vol + a.dot(n) / 6, area + n.length / 2
            ok = (abs(abs(vol) - want["volume"]) <= 1e-5 * want["volume"]
                  and abs(area - want["area"]) <= 1e-5 * want["area"])
            (PASS if ok else FAIL).append(
                f"quad split: {o.name} (volume {vol:.7f}, area {area:.7f}, want {want})")
        if seen != set(g["parts"]):
            FAIL.append(f"quad split: parts not realized: {set(g['parts']) - seen}")
    except Exception as exc:
        FAIL.append(f"quad split: raised {type(exc).__name__}: {exc}")


def _tri_corners(o):
    """`(position, triangle normal, shading normal)` of each triangle corner of `o`, in
    the world frame, by the split that both realizers share, and Blender's own split of
    a polygon with more corners, which can be concave. It skips a triangle with no width: the rounding of a float32 coordinate decides which side that one shows."""
    from aitna.bpy import shade as SH
    import numpy as np
    me = o.data
    cn = np.empty(3 * len(me.loops), "f4")
    me.corner_normals.foreach_get("vector", cn)
    cn = cn.reshape(-1, 3)
    mw = o.matrix_world
    rot = mw.to_3x3().inverted().transposed()
    out, thin = [], 1e-6 * SH.scale_of(v.co for v in me.vertices)
    me.calc_loop_triangles()
    many = {}
    for t in me.loop_triangles:
        p = me.polygons[t.polygon_index]
        if len(p.vertices) > 4:
            many.setdefault(p.index, []).append([i - p.loop_start for i in t.loops])
    for p in me.polygons:
        q = [tuple(mw @ me.vertices[i].co) for i in p.vertices]
        ns = [tuple((rot @ Vector(cn[i])).normalized()) for i in p.loop_indices]
        for t in many.get(p.index) or SH.split(q):
            f = SH.face_normal([q[i] for i in t])
            if f != (0.0, 0.0, 0.0) and not SH._no_width([q[i] for i in t], thin):
                out.extend((q[i], f, ns[i]) for i in t)
    return out


def test_a_regular_polygon_stands_on_an_edge():
    """Each use of `ngon` and `prism` has the corners of `pathmath.polygon_corners`
    (op-sem §3.1, AF-442). `rust/aitna-core/tests/polygon_corners.rs` is the twin."""
    import math
    from aitna.pathmath import polygon_corners

    def points(body):
        Rnd.clear_scene()
        nodes = parse("t = shape {\n" + body + "\n}\n")
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        return [tuple(o.matrix_world @ v.co) for o in Rnd.build(nodes, {})[0]
                for v in o.data.vertices]

    up = "|> move((0, 0, 1))"
    for what, body in (
            ("plain", "part a = ngon(N, 1)"),
            ("extrude", "part a = ngon(N, 1) |> extrude(1)"),
            ("prism", "part a = prism(N, 1, 1)"),
            ("two sections", f"part a = loft(ngon(N, 1), ngon(N, 1) {up})"),
            ("three sections",
             f"part a = loft([ngon(N, 1), ngon(N, 1) {up}, ngon(N, 1) {up} {up}])"),
            ("the edge", "part a = sweep(disc(0.000001)) along (∂ (ngon(N, 1)))"),
            ("a hull", f"part a = hull([ngon(N, 1), ngon(N, 1) {up}])")):
        bad = []
        for n in (3, 4, 5, 6, 7, 8, 12):
            try:
                got = points("  " + body.replace("N", str(n)))
                want = polygon_corners(n, 1.0)
                lost = [c for c in want if not any(math.dist(c, p[:2]) < 1e-5 for p in got)]
                if lost or max(math.hypot(*p[:2]) for p in got) > 1 + 1e-5:
                    bad.append((n, lost[:1]))
            except Exception as exc:
                bad.append((n, f"{type(exc).__name__}: {exc}"))
        (FAIL if bad else PASS).append(f"regular polygon: {what} stands on an edge {bad or ''}")
    for n in (3, 4, 5, 6, 8, 12):
        got = points(f"  part a = ngon({n}, 1) |> round(0.05) |> extrude(1)")
        low = min(p[1] for p in got)
        on = [p[0] for p in got if p[1] < low + 1e-6]
        good = abs(low + math.cos(math.pi / n)) < 1e-6 and abs(min(on) + max(on)) < 1e-6
        (PASS if good and max(on) > 0.1 else FAIL).append(
            f"regular polygon: `round` of {n} sides keeps the flat edge")
    got = points("  part p = prism(6, 1, 1)\n  part c = cube(0.2) |> move((0, 0, 0.1))\n"
                 "  attach c to:(planar(normal: (0, -1, 0)) on p) at: (0.5, 0.5)")
    far = -min(p[1] for p in got)
    (PASS if abs(far - math.cos(math.pi / 6) - 0.2) < 1e-6 else FAIL).append(
        f"regular polygon: a part on a flat side touches it ({far:.4f})")


def test_shading_normals():
    """The shading normal is the normal of the denoted surface (DECISIONS): the corners
    of `aitna/golden/shading_normals.json`, which the Rust realizer wrote, and the closed
    forms that need no golden."""
    import json
    import math
    from aitna.bpy import shade as SH
    dist = lambda a, b: math.dist(a, b)

    def build(src):
        Rnd.clear_scene()
        nodes = parse(src)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        return Rnd.build(nodes, {})[0]

    with open(os.path.join(SKILL, "aitna", "golden", "shading_normals.json")) as fh:
        g = json.load(fh)
    try:
        got = {o.name: _tri_corners(o) for o in build("\n".join(g["source"]) + "\n")}
        for name, want in g["corners"].items():
            cell = {}
            for r in got.get(name, ()):
                cell.setdefault(tuple(round(c * 1e3) for c in r[0]), []).append(r)
            worst, lost = 0.0, 0
            for p, f, n in want:
                k = [round(c * 1e3) for c in p]
                near = [r for dx in (-1, 0, 1) for dy in (-1, 0, 1) for dz in (-1, 0, 1)
                        for r in cell.get((k[0] + dx, k[1] + dy, k[2] + dz), ())
                        if dist(r[0], p) < 3e-5 and dist(r[1], f) < 1e-2]
                if near:
                    worst = max(worst, min(dist(r[2], n) for r in near))
                else:
                    lost += 1
            (PASS if want and not lost and worst < 1e-3 else FAIL).append(
                f"shading normals: {name} agrees with Rust "
                f"({len(want)} corners, worst {worst:.1e}, {lost} not found)")
        if set(got) != set(g["corners"]):
            FAIL.append(f"shading normals: parts {sorted(got)} != golden")
    except Exception as exc:
        FAIL.append(f"shading normals: raised {type(exc).__name__}: {exc}")

    unit = lambda a: SH.unit(a)
    clamp = lambda p: tuple(min(0.4, max(-0.4, c)) for c in p)
    for name, expr, tol, want in (
            ("sphere", "sphere(0.7)", 1e-5, lambda p, f: p),
            ("scaled sphere", "sphere(1) |> scale((1, 2, 0.5))", 1e-5,
             lambda p, f: (p[0], p[1] / 4, p[2] * 4)),
            ("cylinder", "cyl(0.3, 1)", 1e-5,
             lambda p, f: (p[0], p[1], 0) if abs(f[2]) < 0.9 else f),
            ("box", "box((0, 0, 0), (1, 2, 3))", 1e-6, lambda p, f: f),
            ("prism", "prism(32, 0.3, 1)", 1e-5, lambda p, f: f),
            ("chamfered box", "cube(1) |> bevel(0.1)", 1e-5, lambda p, f: f),
            ("pill", "box((0, 0, 0), (1, 1, 0.2)) |> round(0.1)", 2e-3, lambda p, f:
             SH.sub(p, (min(0.9, max(0.1, p[0])), min(0.9, max(0.1, p[1])), 0.1))),
            ("inward shell", "polyline([(0.3, 0, 0), (0.3, 0, 1)]) |> revolve(tau) |> thicken(-0.02)",
             1e-5, lambda p, f: f if abs(f[2]) > 0.9 else
             SH.muls((p[0], p[1], 0), 1 if p[0] * f[0] + p[1] * f[1] > 0 else -1)),
            # an extruded rounded region: a smooth wall, tangent to the flat ones
            ("rounded plate", "quad(1, 0.6) |> round(0.1) |> extrude(0.2)", 1e-5, lambda p, f:
             f if abs(f[2]) > 0.9 else (p[0] - min(0.4, max(-0.4, p[0])),
                                        p[1] - min(0.2, max(-0.2, p[1])), 0)),
            ("rounded box", "cube(1) |> round(0.1)", 1e-4,
             lambda p, f: SH.sub(p, clamp(p)))):
        try:
            rows = _tri_corners(build(f"t = shape {{\n  part a = {expr}\n}}\n")[0])
            worst = max(dist(n, unit(want(p, f))) for p, f, n in rows)
            away = sum(SH.dot(n, f) <= 0.0 for _, f, n in rows)
            (PASS if worst < tol and not away else FAIL).append(
                f"shading normals: {name} (worst {worst:.1e}, {away} point away)")
        except Exception as exc:
            FAIL.append(f"shading normals: {name}: raised {type(exc).__name__}: {exc}")

    # the balls of a fill that runs over a rim (`shading_normals.rs` states the law)
    rows = _tri_corners(build("t = shape {\n  part a = (cyl(0.1, 0.3) ∪ (cyl(0.1, 0.18) |> "
                              "move((0.05, 0, -0.06)))) |> round(0.012)\n}\n")[0])
    near = [(p, n) for p, f, n in rows if dist(p, (0.025, -0.0968, 0.03)) < 0.03 and abs(f[2]) < 0.9999]
    worst = max(min(abs(math.hypot(p[0] + 0.012 * n[0], p[1] + 0.012 * n[1]) - 0.112),
                    abs(math.hypot(p[0] - 0.012 * n[0] - 0.05, p[1] - 0.012 * n[1]) - 0.088))
                for p, n in near)
    (PASS if len(near) > 500 and worst < 3e-4 else FAIL).append(
        f"shading normals: the corner of two posts ({len(near)} corners, worst {worst:.1e})")


def test_smooth_normals_do_not_move_a_box_texture():
    """`_project_by_face` renders a smooth-shaded part with the picture that the flat-shaded
    part has. The material is an emission, so no shading reaches the pixels. The first
    render omits the repair and must differ, or the test proves nothing."""
    import bpy
    import numpy as np
    from aitna.bpy import shade as SH
    try:
        Rnd.clear_scene()
        src = "t = shape {\n  part a = sphere(0.5) |> rotate(0.4, (1, 0.3, 0.2))\n}\n"
        nodes = parse(src)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        o = Rnd.build(nodes, {})[0][0]
        img = bpy.data.images.new("grid", 64, 64)
        yy, xx = np.mgrid[0:64, 0:64] / 63.0
        img.pixels[:] = np.dstack([xx, yy, (xx * 8 % 1 > 0.5) * 1.0, np.ones_like(xx)]).ravel()
        mat = bpy.data.materials.new("m")
        mat.use_nodes = True
        nt = mat.node_tree
        nt.nodes.clear()
        tc, tex = nt.nodes.new("ShaderNodeTexCoord"), nt.nodes.new("ShaderNodeTexImage")
        em, out = nt.nodes.new("ShaderNodeEmission"), nt.nodes.new("ShaderNodeOutputMaterial")
        tex.image, tex.projection, tex.interpolation = img, "BOX", "Closest"
        nt.links.new(tc.outputs["Object"], tex.inputs["Vector"])
        nt.links.new(tex.outputs["Color"], em.inputs["Color"])
        nt.links.new(em.outputs[0], out.inputs["Surface"])
        o.data.materials.clear()
        o.data.materials.append(mat)
        sc = bpy.context.scene
        cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
        cam.data.type, cam.data.ortho_scale = "ORTHO", 1.1
        cam.location, cam.rotation_euler = (2, -2, 2), (0.9553, 0, 0.7854)
        sc.collection.objects.link(cam)
        sc.camera = cam
        sc.render.engine, sc.cycles.samples = "CYCLES", 1
        sc.cycles.use_denoising = False
        sc.render.resolution_x = sc.render.resolution_y = 200
        sc.render.resolution_percentage = 100
        sc.view_settings.view_transform = "Standard"
        import tempfile

        def shot():
            path = os.path.join(tempfile.mkdtemp(), "s.png")
            sc.render.filepath, sc.render.image_settings.file_format = path, "PNG"
            bpy.ops.render.render(write_still=True)
            im = bpy.data.images.load(path)
            return np.array(im.pixels[:]).reshape(-1, 4)[:, :3]

        smooth = shot()                                  # BOX by the smooth normal
        twin, sm = o.data.copy(), o.data
        twin.attributes.remove(twin.attributes[SH.NORMAL_ATTR])
        twin.polygons.foreach_set("use_smooth", [False] * len(twin.polygons))
        o.data = twin
        Rnd._project_by_face([o])
        flat = shot()                                    # by the flat normal
        o.data = sm
        fixed = shot()
        moved = lambda a: int((np.abs(a - flat).max(axis=1) > 0.02).sum())
        ok = SH.NORMAL_ATTR in o.data.attributes and moved(fixed) == 0 and moved(smooth) > 20
        (PASS if ok else FAIL).append(
            f"box texture under smooth normals: {moved(fixed)} pixels moved "
            f"({moved(smooth)} without the repair)")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"box texture under smooth normals: raised {type(exc).__name__}: {exc}")


def _neck(o):
    # the slab holds a row of vertices of the coarsest lattice that these tests make
    import bpy
    zs = [(o.matrix_world @ v.co).z for v in o.data.vertices
          if abs((o.matrix_world @ v.co).x) < 0.05]
    return (max(zs) - min(zs)) if zs else 0.0

def test_smoothmin_bulges():
    from aitna.parser_postfreeze import parse as _parse
    SPH = "sphere(0.5) |> move(({0}0.35,0,0))"
    try:
        Rnd.clear_scene()
        u = Rnd.build(_parse(f"t = shape {{ part p = ({SPH.format('-')}) ∪ ({SPH.format('')}) }}"), {})[0][0]
        un, nu = _neck(u), len(u.data.vertices)
        Rnd.clear_scene()
        s = Rnd.build(_parse(f"t = shape {{ part p = smoothmin({SPH.format('-')}, {SPH.format('')}, k:0.25) }}"), {})[0][0]
        sn = _neck(s)
        # real smin bulges the join: neck wider than the hard union, mesh clean
        if len(s.data.vertices) > 100 and sn > un + 0.05:
            PASS.append(f"smoothmin: organic bulge (neck {sn:.2f} > union {un:.2f})")
        else:
            FAIL.append(f"smoothmin: no bulge (smin neck {sn:.2f} vs union {un:.2f}, verts {len(s.data.vertices)})")
        # `k: 0` is the plain union, and not the default 0.05
        Rnd.clear_scene()
        z = Rnd.build(_parse(f"t = shape {{ part p = smoothmin({SPH.format('-')}, {SPH.format('')}, k: 0) }}"), {})[0][0]
        zn = _neck(z)
        if abs(zn - un) < 1e-6 and len(z.data.vertices) == nu:
            PASS.append("smoothmin: k: 0 is the union")
        else:
            FAIL.append(f"smoothmin: k: 0 is not the union (neck {zn:.4f} vs {un:.4f}, verts {len(z.data.vertices)} vs {nu})")
    except Exception as exc:
        FAIL.append(f"smoothmin: raised {type(exc).__name__}: {exc}")


def test_weld_coplanarity():
    # coplanar planar surfaces weld fine; non-coplanar ones are rejected at build
    # (the type says Planar but can't verify it — realize must enforce).
    from aitna.parser_postfreeze import parse as _parse
    COP = 't = shape {\n  part p = weld([quad(1, 1), disc(0.3) |> move((0.2, 0, 0))])\n}'
    NON = 't = shape {\n  part p = weld([quad(1, 1), disc(0.3) |> rotx(0.8) |> move((0, 0, 0.3))])\n}'
    try:
        Rnd.clear_scene()
        co = Rnd.build(_parse(COP), {})[0]
        ok_co = len(co) >= 1 and len(co[0].data.vertices) > 0
        Rnd.clear_scene()
        nb = Rnd.build(_parse(NON), {})[0]
        # non-coplanar weld must be rejected → the part is skipped (no object emitted)
        rejected = not any(o.name == "p" for o in nb)
        if ok_co and rejected:
            PASS.append("weld: coplanar surfaces ok; non-coplanar rejected at build")
        else:
            FAIL.append(f"weld coplanarity: coplanar_ok={ok_co} noncoplanar_rejected={rejected}")
    except Exception as exc:
        FAIL.append(f"weld coplanarity: raised {type(exc).__name__}: {exc}")


def test_weld_operand_unions():
    # A `weld` that is the operand of a boolean folds its items with `∪`. The
    # concatenation `_join` builds overlaps itself at every seam of a stack, and the
    # EXACT solver collapsed it: the stack below came back as two slabs with a doubled
    # -Z face in z = 0.28 (RESEARCH, "weld-operand"). A `weld` alone is the same union.
    from aitna.parser_postfreeze import parse as _parse
    STACK = ("t = shape {\n  let slab: Solid = box((-1.5, -1.5, 0), (1.5, 1.5, 0.22))\n"
             "  let stack: Solid = weld(linear(count: 4, offset: (0, 0, 0.22)) of { slab })"
             " |> move((0, 0, 0.06))\n"
             "  let pad: Solid = box((-0.45, -0.28, 0), (0.45, 0.28, 0.14))\n"
             "  part u = stack ∪ (pad |> move((0, 2.1, 0)))\n  part j = stack\n}")
    try:
        Rnd.clear_scene()
        objs = {o.name: o for o in Rnd.build(_parse(STACK), {})[0]}
        u, j = objs["u"], objs["j"]
        zs = sorted({round(v.co.z, 4) for v in u.data.vertices})
        # the union keeps all four slabs: the top is 0.06 + 4 * 0.22 = 0.94
        top = zs[-1]
        # no polygon pair lies on one plane facing the same way, or opposite ways,
        # across a stack seam: the union has no polygon between z = 0.06 and 0.94
        # that is flat in z and over the stack (the pad's own top lies at z = 0.14)
        seams = [p for p in u.data.polygons
                 if abs(p.normal.z) > 0.99 and 0.07 < p.center.z < 0.93
                 and abs(p.center.y) < 1.0]
        # a weld alone is a union too: the three seams have no faces
        j_seams = [p for p in j.data.polygons
                   if abs(p.normal.z) > 0.99 and 0.07 < p.center.z < 0.93
                   and abs(p.center.y) < 1.0]
        if abs(top - 0.94) < 1e-4 and not seams and not j_seams:
            PASS.append("weld: the stack has no seam faces, as an operand and alone")
        else:
            FAIL.append(f"weld operand: top={top} union_seam_faces={len(seams)} "
                        f"alone_seam_faces={len(j_seams)} (want 0.94, 0, 0)")
    except Exception as exc:
        FAIL.append(f"weld operand: raised {type(exc).__name__}: {exc}")


def test_a_turned_weld_has_no_triangle_outside_its_faces():
    # The flat tops of the blades of `desk_fan` are in one plane. In a turned frame the EXACT
    # solver cut them into pieces, and one triangle folded over the edge of its face (RESEARCH,
    # "Blender can put a triangle outside its face").
    from aitna.parser_postfreeze import parse as _parse
    src = open(os.path.join(SKILL, "aitna/eval/programs/desk_fan.aitna")).read()
    try:
        Rnd.clear_scene()
        obj = next(o for o in Rnd.build(_parse(src), {})[0] if o.name.endswith("blades"))
        me = obj.data
        me.calc_loop_triangles()
        area = sum(t.area for t in me.loop_triangles)
        want = sum(p.area for p in me.polygons)
        sides = [n for p in me.polygons for n in p.edge_keys]
        if len(sides) != 2 * len(me.edges) or len(set(sides)) != len(me.edges):
            FAIL.append("turned weld: an edge without two faces, so the cleanup opened the surface")
        elif abs(area - want) < 1e-6 * want:
            PASS.append("weld: a turned weld is closed, and its triangles cover its faces")
        else:
            FAIL.append(f"turned weld: triangles {area:.6g} m², faces {want:.6g} m²")
    except Exception as exc:
        FAIL.append(f"turned weld: raised {type(exc).__name__}: {exc}")


# --- sweep: a non-angle animated channel must honour its declared domain
SWEEP_DIST = """
t = shape {
  param h: distance in 0..0.5 = 0
  animate h loop
  part body = box((-0.1, -0.1, 0), (0.1, 0.1, 0.1)) |> move((0, 0, h))
}
"""


def test_sweep_respects_distance_domain():
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import evaluator as _E
    try:
        sd = next(n for n in _parse(SWEEP_DIST) if n.__class__.__name__ == "ShapeDef")
        a = next(x for x in _E.shape_animations(sd) if x["name"] == "h")
        meta = {**_E.shape_params(sd)["h"], **a}      # as render.py builds it
        vals = Rnd.sweep_values(meta, 8)
        hi = max(vals) if vals else None
        if hi is not None and hi <= 0.5 + 1e-9:
            PASS.append("sweep: distance channel stays within its declared domain")
        else:
            FAIL.append(f"sweep: distance channel overshot its 0..0.5 domain "
                        f"(max={hi}, expected <=0.5 — clobbered to 0..2π?)")
    except Exception as exc:
        FAIL.append(f"sweep domain: raised {type(exc).__name__}: {exc}")


# --- instanced rig: a jointed sub-shape replicated by `place (ring …)` animates
# through the NATIVE rig (each copy's hip rides the shared driver), not a rebuild.
INSTANCED = """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.04, -0.04, 0), (0.04, 0.04, 0.5)) |> move((0, 0.1, 0))
  anchor lift_ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  anchor swing_ax = axis(segment((0, 0, -0.06), (0, 0, 0.06)))
  joint hip_lift = hinge limb to:lift_ax -> e = 0.6 * max(0, sin(phase))
  joint hip_swing = hinge limb on hip_lift to:swing_ax -> s = 0.4 * cos(phase)
}

strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part hub = cyl(0.3, 0.12)
  part legs = place(ring(count: 4, radius: 0.4)) of { leg(phase: phase) }
}
"""


def test_instanced_rig_animates():
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import evaluator as _E
    try:
        Rnd.clear_scene()
        nodes = _parse(INSTANCED)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef"
                  and n.name == "strider")
        # build the (expanded) strider directly so the sub-shape rig is realized
        Rnd.MAIN_SHAPE = "strider"
        objs, rig = Rnd.build(nodes, {})
        legs = [o.name for o in objs if "limb" in o.name]
        if len(legs) != 4:
            FAIL.append(f"instanced: expected 4 leg meshes, got {legs}")
            return
        # one driver `phase` must reach every copy's coupled hip DOFs (8 joints),
        # discovered off the value-level rig (assembly_drivers)
        drv = _E.assembly_drivers(sd, {}, program=nodes)["phase"]
        if len(drv) != 8:
            FAIL.append(f"instanced: phase should drive 8 DOFs, got {len(drv)}")
            return
        # drive `phase` through the REAL pipeline; a replicated leg must ride it.
        Rnd.pose_rig(sd, rig, nodes, None, requested="phase", nframes=8)
        _, moved, bf = _best_frame(legs[0], 8)
        if moved > 0.05:
            PASS.append("instanced: a replicated leg rides the shared rig driver")
        else:
            FAIL.append(f"instanced: leg did not ride the rig (moved {moved:.3f})")
        bpy.context.scene.frame_set(bf)
        _save_render("instanced_strider")
    except Exception as exc:
        FAIL.append(f"instanced rig: raised {type(exc).__name__}: {exc}")


def test_imported_rig_renders():
    # The IMPORTED radar + turret in spaceship_patrol.aitna must REALIZE (meshes +
    # rig empties) and the host's `scan` must drive them through the build — the
    # render-tier guard for the import→mount→animate path (eval-tier coverage is
    # test_eval.test_imported_rig; this proves it survives realize + keyframe).
    import bpy
    try:
        Rnd.clear_scene()
        path = os.path.join(SKILL, "aitna", "eval", "programs",
                            "spaceship_patrol.aitna")
        nodes = parse(open(path).read())
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef"
                  and n.name == "spaceship_patrol")
        Rnd.BASE_DIR = os.path.dirname(path)        # so `import "lib/…"` resolves
        Rnd.MAIN_SHAPE = "spaceship_patrol"
        objs, rig = Rnd.build(nodes, {})
        names = {o.name for o in objs}
        if not ({"dish__head", "gun__guns"} <= names):
            FAIL.append(f"imported: radar/turret meshes missing — {sorted(names)}")
            return
        if "dish::azimuth" not in rig or "gun::traverse" not in rig:
            FAIL.append("imported: mounted sub-shape joints not in the built rig")
            return
        # drive the host `scan` through the REAL pipeline (channel discovery must
        # find BOTH imported subsystems across the import boundary); the mounted
        # radar dish must ride its azimuth.
        jk, coupled, _ = Rnd.pose_rig(sd, rig, nodes, Rnd.BASE_DIR,
                                      requested="scan", nframes=8)
        driven = {jn for _, _, ts in coupled for jn in ts}
        if not ({"dish::azimuth", "gun::traverse"} <= driven):
            FAIL.append(f"imported: `scan` didn't resolve both subsystems — {driven}")
            return
        _, moved, bf = _best_frame("dish__dish", 8)
        if moved > 0.05:
            PASS.append("imported: a mounted radar rides the host `scan` clock")
        else:
            FAIL.append(f"imported: radar did not ride scan (moved {moved:.3f})")
        bpy.context.scene.frame_set(bf)
        _save_render("spaceship_patrol")
    except Exception as exc:
        FAIL.append(f"imported rig render: raised {type(exc).__name__}: {exc}")


def test_rest_pose_dof_baked():
    # A constant/default DOF must pose the REST (static) build — no animation. The
    # radar's `elevate` (el default 0.35) rest-rotates its empty, so a still shows
    # the dish tilted (parity with how a geometry param's value shapes the mesh).
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        path = os.path.join(SKILL, "aitna", "eval", "programs", "lib", "radar.aitna")
        Rnd.BASE_DIR = os.path.dirname(path)
        Rnd.MAIN_SHAPE = "scanner"
        nodes = _parse(open(path).read())
        objs, rig = Rnd.build(nodes, {})          # build ONLY — never driven
        bpy.context.scene.frame_set(1)
        q = rig["elevate"]["empty"].rotation_quaternion
        if abs(q.angle - 0.35) > 1e-3:
            FAIL.append(f"rest-pose: elevate not baked to el default 0.35 "
                        f"(empty angle {q.angle:.3f})")
        else:
            PASS.append("rest-pose: a constant DOF poses the rig at rest (no anim)")
    except Exception as exc:
        FAIL.append(f"rest-pose dof: raised {type(exc).__name__}: {exc}")


# --- rest-pose analysis: geo_review must read the POSED world (build() syncs the
# depsgraph so parenting + rest DOFs land in matrix_world), not the authored
# positions. Two identical crates travel-phased half a path apart share no
# world-space geometry at rest — a z-fight between them would report geometry
# the render never shows. The unphased control (same rest fraction) really IS
# coincident at rest and must still fire.
TRAVEL_PHASED = """t = shape {{
  param drive: ratio in 0..1 = 0
  let rail: Path = arc((0, 0, 0.09), 0.4, pi, pi/2)
  part bed = sweep(disc(0.03)) along (arc((0, 0, 0.05), 0.4, pi, pi/2))
  part crate_a = cube((0.06, 0.06, 0.06)) |> move((0, 0, 0.09))
  part crate_b = cube((0.06, 0.06, 0.06)) |> move((0, 0, 0.09))
  joint ride_a = travel crate_a to:rail -> t = drive
  joint ride_b = travel crate_b to:rail -> t = drive + {phase}
}}"""


def test_rest_pose_analysis():
    check("rest-pose analysis: phased travel crates don't z-fight",
          TRAVEL_PHASED.format(phase=0.5), "intensive", absent=("W-ZFIGHT",))
    check("rest-pose analysis: coincident travel crates still z-fight",
          TRAVEL_PHASED.format(phase=0.0), "intensive", present=("W-ZFIGHT",))


# --- W-CLASH: motion-swept pass-through across the DECLARED animation range.
# An arm swinging about +Z from rest (+X, clear of the post at +Y) sweeps
# through the post mid-range when the domain reaches it — mechanically
# implausible even though the rest pose is clean. Bounding the domain to the
# clear range is exactly the advisory's steer, so the bounded variant of the
# SAME geometry must stay silent. A carriage sliding flush along its rail
# (continuous depth≈0 contact) must also stay silent.
CLASH_SWING = """t = shape {{
  param swing: angle in 0..{hi} = 0
  let hip: Frame = pivot((0, 0, 0.3), about:(0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm  = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a = swing
  animate swing loop
}}"""
# two arms that meet only when both are out (`clash.rs::two_clips_never_play_together`)
CLASH_ARMS = """
t = shape {
  part left = box((-0.12, 0, 0), (-0.06, 0.05, 0.05))
  part right = box((0.06, 0, 0), (0.12, 0.05, 0.05))
  joint l = slide left to: (segment((0, 0, 0), (0.1, 0, 0))) -> a: ratio in 0..1 rest: 0
  joint r = slide right to: (segment((0, 0, 0), (-0.1, 0, 0))) -> b: ratio in 0..1 rest: 0
  LINES
}
"""
CLASH_SWINGS = """
t = shape {
  part left = box((-0.27, -0.02, 0), (-0.23, 0.45, 0.03))
  part right = box((0.23, -0.02, 0), (0.27, 0.45, 0.03))
  joint l = hinge left to: (axis(segment((-0.25, 0, 0.03), (-0.25, 0, 0)))) -> a: angle in -90°..90° rest: 0
  joint r = hinge right to: (axis(segment((0.25, 0, 0.03), (0.25, 0, 0)))) -> b: angle in -90°..90° rest: 0
}
"""
CLASH_NEST = """
t = shape {
  param out: distance in 0..2 = REST
  part tube = TUBE
  part inside = box((-0.3, -0.3, 0.1), (0.3, 0.3, 0.9))
  joint j = slide inside to: (segment((0, 0, 0), (0, 0, 1))) -> s = out
}
"""
CLASH_SLIDER = """
t = shape {
  param run: ratio in 0..1 = 0
  part rail = cube((1.2, 0.14, 0.1)) |> move((0, 0, 0.05))
  part car = cube((0.16, 0.14, 0.08)) |> move((-0.5, 0, 0.14))
  joint ride = slide car to:segment((-0.5, 0, 0.14), (0.5, 0, 0.14)) -> s = run
  animate run loop
}
"""
# a pin that LIVES inside its knuckle and spins there: rest interpenetration is
# by design (the static overlap metric's concern) — motion that merely keeps it
# must not fire
CLASH_PIN = """
t = shape {
  param turn: angle in 0..tau = 0
  let axle: Frame = pivot((0, 0, 0.1), about: (0, 0, 1))
  part knuckle = cube((0.2, 0.2, 0.2)) |> move((0, 0, 0.1))
  part pin = cyl(0.05, 0.3) |> move((0, 0, 0.05))
  joint spin = hinge pin to:axle.normal -> a = turn
  animate turn loop
}
"""


# --- the parity walk restarts its ray 1e-4 after a hit, so a ray through a roof
# thinner than that counts one hit of two, and the crate in the AIR reads as inside
THIN_ROOF = """
t = shape {
  part canopy = weld(box((0, 0, 0), (0.1, 1, 1)), box((0, 0, 1), (1, 1, 1.00005)))
  part crate = cube(0.3) |> move((%s, 0.5, 0.4))
}
"""

# --- `finish instance.part` on a plain instance, not an array
FINISH_SUBPART = """
let brass: Material = material(name: "BR", base_colour: (0.9, 0.6, 0.1), metallic: 1)
unit = shape {
  part body = cube(0.1)
  part cap = cube(0.05) |> move((0, 0, 0.2))
  finish body with: material(name: "INNER", base_colour: (0, 0, 1))
}
top = shape {
  part u = unit()
  part rams = linear(count: 2, offset: (0.5, 0, 0)) of { unit() |> move((0, 3, 0)) }
  finish u.body with: brass
  finish rams.body with: brass
}
"""


def test_thin_wall_far_from_the_origin():
    """SOLIDIFY moves the new skin in a direction whose error grows with the distance
    from the origin, so a thin extrusion leaned (AF-71). The bound is float32 storage."""
    from aitna.parser_postfreeze import parse as _parse
    turn = (math.cos(0.7), math.sin(0.7))
    for pose, at, (c, s) in (
            ("move((0.1, 1.5, 0.3))", (0.1, 1.5, 0.3), (1.0, 0.0)),
            ("move((0, 0, 3))", (0.0, 0.0, 3.0), (1.0, 0.0)),
            ("rotx(0.7, about: origin) |> move((0.1, 1.5, 0.3))", (0.1, 1.5, 0.3), turn)):
        for h in (1.0, -0.5):
            src = (f"t = shape {{\n  part a = annulus(0.0049, 0.0054) |> extrude({h}) "
                   f"|> {pose}\n}}\n")
            worst = 1.0
            try:
                Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
                nodes = _parse(src)
                Rnd.PROGRAM = nodes
                objs, _rig = Rnd.build(nodes, {})
                worst = 0.0
                for v in objs[0].data.vertices:
                    x, y, z = (v.co[d] - at[d] for d in range(3))
                    y, z = c * y + s * z, c * z - s * y
                    r = math.hypot(x, y)
                    worst = max(worst, min(abs(r - 0.0049), abs(r - 0.0054)),
                                min(abs(z), abs(z - h)))
            except Exception as exc:
                FAIL.append(f"thin wall: raised {type(exc).__name__}: {exc}")
            (PASS if worst < 5e-7 else FAIL).append(
                f"thin wall: extrude({h}) |> {pose} keeps its radii ({worst:.1e})")


def test_flush_extrusions_stay_flush():
    """A slab from -0.08 with the height 0.08 ends at 0, as a pocket from -0.022 with
    the height 0.022 does. The pocket is then open, one body with one hollow."""
    from aitna.parser_postfreeze import parse as _parse
    src = """
t = shape {
  let slab: Solid = quad(1, 1) |> extrude(0.08) |> move((0, 0, -0.08))
  part a = slab ∖ (quad(0.6, 0.4) |> extrude(0.022) |> move((0, 0, -0.022)))
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        nodes = _parse(src)
        Rnd.PROGRAM = nodes
        objs, _rig = Rnd.build(nodes, {})
        me = objs[0].data
        top = max(v.co.z for v in me.vertices)
        area = sum(p.area for p in me.polygons if p.normal.z > 0.5 and p.center.z > -0.01)
        (PASS if abs(area - 0.76) < 1e-6 and top == 0.0 else FAIL).append(
            f"flush extrusions: the pocket is open (rim {area}, top {top})")
    except Exception as exc:
        FAIL.append(f"flush extrusions: raised {type(exc).__name__}: {exc}")


def test_finish_subpart():
    """`finish u.body` paints that part of a PLAIN instance, as `finish rams.body`
    paints it in each copy of an array (AF-63)."""
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "top"
        objs, _rig = Rnd.build(_parse(FINISH_SUBPART), {})
        got = {o.name: o.data.materials[0].name.split(".")[0] for o in objs}
        want = {n: "BR" if n.endswith("body") else "aitna_clay" for n in got}
        (PASS if got == want and len(got) == 6 else FAIL).append(
            f"finish instance.part paints a plain instance {'' if got == want else got}")
    except Exception as exc:
        FAIL.append(f"finish instance.part: raised {type(exc).__name__}: {exc}")


def test_coupled_material_channel():
    """One clock turns an arm AND blinks a lamp: the channel is `coupled` and
    `material` (AF-66)."""
    from aitna.parser_postfreeze import parse as _parse
    src = """
d = shape {
  param cycle: angle in 0..tau = 0
  part lamp = cube(0.1)
  part arm = cube(0.1) |> move((1, 0, 0))
  joint turn_arm = hinge arm to:(axis(segment((1, 0, 0), (1, 0, 1)))) -> a = cycle
  finish lamp with: material(emission: (1, 0, 0), emission_strength: 1 + sin(cycle))
  animate cycle loop period: 4
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "d"
        nodes = _parse(src)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        _objs, rig = Rnd.build(nodes, {})
        got = [[c[0] for c in b] for b in Rnd.resolve_channels(sd, rig, None, nodes, None)]
        (PASS if got == [[], ["cycle"], ["cycle"], []] else FAIL).append(
            f"a coupled channel also animates a material {got}")
    except Exception as exc:
        FAIL.append(f"coupled material channel: raised {type(exc).__name__}: {exc}")


# --- W-OVERLAP means PENETRATION, never contact: a flush stack (the attach-seat
# geometry) must stay silent; a block half-buried in the floor must be named.
OV_FLUSH = """
t = shape {
  part floor = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2)) |> move((0, 0, 0.15))
}
"""
OV_BURIED = """
t = shape {
  part floor = cube((1, 1, 0.1))
  part block = cube((0.3, 0.3, 0.2)) |> move((0, 0, 0.05))
}
"""


# --- Two COAXIAL studs of one radius, overlapping over z in [-0.01, 0.06]: the
# walls coincide, so no vertex of either is strictly inside the other and no
# edge properly crosses. Only the CAP diagonals reach the shared interior, and
# their triangles TOUCH the other wall at the rim. `align_probe`'s own pair: the
# two poses differ by 7.3e-18 on 4 of the 48 rim coordinates.
OV_COAXIAL = """
t = shape {
  let stud: Solid = cyl(0.04, 0.12)
  part slab = cube((1, 0.8, 0.1))
  anchor flat_seat = frame(origin: (0, 0, 0.05), normal: (0, 0, 1), up: (0, 1, 0))
  part stud_flat = stud |> align(flat_seat)
  part stud_centred = stud |> align(slab @ center)
}
"""


def check_coaxial_depth(name):
    """The contact band holds the triangles that TOUCH the other part, so the
    studs' cap diagonals enter the midpoint term and the depth is a real
    fraction of the 0.04 radius. Before the fix the band came from
    `BVHTree.overlap`, which dropped every cap, and the pair read 0."""
    Rnd.clear_scene()
    nodes = parse(OV_COAXIAL)
    Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
    objs, _ = Rnd.build(nodes, {})
    studs = [o for o in objs if o.name in ("stud_flat", "stud_centred")]
    pairs = Rnd.overlap_pairs(studs)
    if len(pairs) == 1 and pairs[0][2] > 0.01:
        PASS.append(name)
    else:
        FAIL.append(f"{name}: expected one pair deeper than 0.01, got {pairs}")


def test_overlap_semantics():
    check("overlap: flush stacked contact is not penetration",
          OV_FLUSH, "intensive", absent=("W-OVERLAP",))
    check("overlap: a half-buried block is penetration",
          OV_BURIED, "intensive", present=("W-OVERLAP",))
    check("overlap and hidden silent for a part in the air under a thin roof",
          THIN_ROOF % "0.6", "intensive", absent=("W-OVERLAP", "I-HIDDEN"))
    check("overlap fires for a part that cuts the wall under the thin roof",
          THIN_ROOF % "0.2", "intensive", present=("W-OVERLAP",))
    check_coaxial_depth("overlap: coaxial studs with coincident walls overlap")


def test_motion_clash():
    check("motion clash: arm sweeps through the post mid-range",
          CLASH_SWING.format(hi="pi"), "intensive", present=("W-CLASH",))
    check("motion clash: domain bounded to the clear range is silent",
          CLASH_SWING.format(hi="0.7"), "intensive", absent=("W-CLASH",))
    check("motion clash: flush slider on its rail is silent",
          CLASH_SLIDER, "intensive", absent=("W-CLASH",))
    check("motion clash: pin spinning inside its knuckle is silent",
          CLASH_PIN, "intensive", absent=("W-CLASH",))


# --- W-LEAN: a car that leans the wrong way on a banked road (AF-240). The Rust twins
# are in `rust/aitna-core/src/review/lean.rs`.
LEAN = """
track = shape {{
  param pace: ratio in 0..1 = 0
  let bank: angle = 22°
  let foot: Path = polyline([(-20, 0, 0), (20, 0, 0)])
  let middle: Path = polyline([(-20, -5, 5 * tan(bank)), (20, -5, 5 * tan(bank))])
  let top: Path = polyline([(-20, -10, 10 * tan(bank)), (20, -10, 10 * tan(bank))])
{road}
  let line: Path = polyline([(-15, -5, 5 * tan(bank) + 0.02), (15, -5, 5 * tan(bank) + 0.02)])
  part car = box((-2, -0.9, {sole}), (2, 0.9, 1.2)) |> rotz(-pi / 2) |> rotx(-pi / 2)
  joint run = travel car to:line -> t = pace
  joint lean = hinge car on run to:(axis(segment((0, 0, -1), (0, 0, 1)))) -> roll = {roll}
  animate pace loop period: 6
}}
"""
LEAN_ROAD = "  part road = loft(foot, top) |> thicken(0.2)"
LEAN_STRIPS = ("  part low = loft(foot, middle) |> thicken(0.2)\n"
               "  part high = loft(middle, top) |> thicken(0.2)")


LEAN_TRAY = """
ramp = shape {{
  param run: ratio in 0..1 = 0.2
  part deck = cube((3, 1.2, 0.1)) |> move((0, 0, -0.05)) |> rotx(18°)
  part tray = cube((0.5, 0.8, 0.12)) |> move((-1, 0, 0.065)) |> rotx({tilt})
  joint ride = slide tray to:segment((-1, 0, 0), (1, 0, 0)) -> s = run
  animate run pingpong
}}
"""


def test_lean():
    check("lean: a tray that slides on a tilted deck fires",
          LEAN_TRAY.format(tilt="-18°"), "animation", present=("W-LEAN",))
    check("lean: a tray that lies on the tilted deck is silent",
          LEAN_TRAY.format(tilt="18°"), "animation", absent=("W-LEAN",))
    for name, road, sole, roll, fires in (
            ("the wrong sign fires", LEAN_ROAD, 0, "bank", True),
            ("the correct sign is silent", LEAN_ROAD, 0, "-bank", False),
            ("a road of two strips is one surface", LEAN_STRIPS, 0, "bank", True),
            ("the correct sign on two strips is silent", LEAN_STRIPS, 0, "-bank", False),
            ("a sunk car does not lean", LEAN_ROAD, -0.15, "-bank", False)):
        check(f"lean: {name}", LEAN.format(road=road, sole=sole, roll=roll), "animation",
              **{"present" if fires else "absent": ("W-LEAN",)})


MANY_PIECES = """
t = shape {
  part ground = cube((14, 1, 0.1))
  part rail = cube((14, 0.1, 0.1)) |> move((0, 0, 2))
  part studs = map(count: 700) of { i: index -> cube(0.01) |> move((i * 0.019 - 6.6, 0, 2.055)) }
  part lone = cube(0.1) |> move((0, 0, 4))
}
"""
LOFT_RING = """
a = shape {
  fn r(o: distance, z: distance): Path = catmull([(o, 0, z), (0, o, z), (-o, 0, z), (0, -o, z), (o, 0, z)])
  part cable = loft([r(5, 1.02), r(4.98, 1), r(5.02, 1), r(5, 1.02)], ruled: true)
}
"""


def test_many_pieces():
    """The contact analysis has no limit on the number of pieces. The Rust twins are in
    `review.rs`."""
    Rnd.clear_scene()
    nodes = parse(MANY_PIECES)
    Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
    objs, _ = Rnd.build(nodes, {})
    got = [(a["code"], sorted(a["parts"]))
           for a in Rnd.relation_advisories(Rnd.main_shape(nodes), objs, True)]
    ok = got == [("W-FLOAT", ["lone"]), ("I-LOOSE", ["rail", "studs"])]
    (PASS if ok else FAIL).append(f"many pieces: only the lone part floats: {got}")
    check("loft: a ring that closes on its first section does not cross", LOFT_RING,
          "standard", absent=("W-LOFT-CROSS",))


def _relations(src):
    """`(code, parts)` of the relation rules at the `animation` tier."""
    Rnd.clear_scene()
    nodes = parse(src)
    Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
    objs, _ = Rnd.build(nodes, {})
    return [(a["code"], a["parts"])
            for a in Rnd.relation_advisories(Rnd.main_shape(nodes), objs, True)]


CONTACT = """
t = shape {{
  part ground = cube((9, 9, 0.1)) |> move((0, 0, -4)) |> scale({k})
  part a = {a} |> scale({k})
  part x = {x} |> scale({k})
}}
"""
HELD = """
wheel = shape {{
  part hub = cyl(0.1, 0.1) ∖ cyl(0.055, 1)
  part rim = cyl(0.35, 0.1) ∖ cyl(0.3, 1)
}}
t = shape {{
  part base = cube((1, 1, 0.1)) |> move((0, 0, -2))
  part post = cyl(0.05, 2) |> move((0, 0, -1))
  part w = wheel() |> move((0, 0, -0.3))
{joint}}}
"""


PANEL = "cube((0.3, 0.2, 0.02))"
# AF-479: two parts that touch in a line are in contact. A gap that the meshes cannot show is no gap.
LINE_CONTACT = (
    ("a line, at the end of a panel", PANEL, "cyl(0.04, 0.1) |> move((0.19, 0, 0))", True),
    ("a line, on the other side", PANEL, "cyl(0.04, 0.1) |> move((-0.19, 0, 0))", True),
    ("a line, on the long side", PANEL, "cyl(0.04, 0.1) |> move((0, 0.14, 0))", True),
    ("a line, far from the origin", "cube((0.3, 0.2, 0.02)) |> move((3, 0, 0))", "cyl(0.04, 0.1) |> move((3.19, 0, 0))", True),
    ("a line, in numbers that are exact", "cube((0.5, 0.25, 0.0625))", "cyl(0.125, 0.25) |> move((0.375, 0, 0))", True),
    ("a cylinder that lies on a plate", "cube((1, 1, 0.1))", "cyl(0.1, 2) |> rotx(90°) |> move((0, 0, 0.15))", True),
    ("a line with its ends on the face", "cube((0.3, 0.2, 0.2))", "cyl(0.04, 0.1) |> move((0.19, 0, 0))", True),
    ("an edge on a face", "cube((1, 1, 1))", "cube((0.5, 0.5, 2)) |> rotz(45°) |> move((0.85355339059, 0, 0))", True),
    ("an overlap of 1e-8", PANEL, "cyl(0.04, 0.1) |> move((0.18999999, 0, 0))", True),
    ("an overlap of 1e-6", PANEL, "cyl(0.04, 0.1) |> move((0.189999, 0, 0))", True),
    ("an overlap of 1e-4", PANEL, "cyl(0.04, 0.1) |> move((0.1899, 0, 0))", True),
    ("a gap of 1e-8", PANEL, "cyl(0.04, 0.1) |> move((0.19000001, 0, 0))", True),
    ("a gap of 1e-6", PANEL, "cyl(0.04, 0.1) |> move((0.190001, 0, 0))", True),
    ("a gap of 1e-4", PANEL, "cyl(0.04, 0.1) |> move((0.1901, 0, 0))", False),
    ("a gap of 5e-4", PANEL, "cyl(0.04, 0.1) |> move((0.1905, 0, 0))", False),
)


FREE = ("W-FLOAT", "I-GAP")             # the part touches nothing
# The neighbour of a part that touches nothing (`review.rs::float_advisories`).
NEIGHBOUR = (
    ("a gap of 49 mm", "part frame = cube((5, 1, 1))\n  part x = cube(1) |> move((0, 1.049, 0))",
     "I-GAP", "stands 49.0 mm from 'frame'"),
    ("a gap of 51 mm", "part frame = cube((5, 1, 1))\n  part x = cube(1) |> move((0, 1.051, 0))",
     "W-FLOAT", "the nearest part is 'frame', 51.0 mm away"),
    ("the first of two that are as near", "part a = cube(1)\n  part x = cube(1) |> move((1.02, 0, 0))\n"
     "  part b = cube(1) |> move((2.04, 0, 0))", "I-GAP", "stands 20.0 mm from 'a'"),
    ("a part inside a solid", "part frame = cube(1)\n  part x = cube(0.2)", "W-BURIED", "is inside 'frame'"),
    ("a part inside clear glass", "part frame = cube(1)\n  part x = cube(0.2)\n"
     "  finish frame with: material(base_colour: (0.5, 0.5, 0.5), transmission: 0.9)", None, ""),
    ("a part inside a clear shell", "part frame = cube(1)\n  part x = cube(0.2)\n"
     "  finish frame with: material(base_colour: (0.5, 0.5, 0.5), alpha: 0.4)", None, ""),
)


def test_neighbour():
    """A part that touches nothing gives its gap, or the fact that it is in the air or buried."""
    for name, body, code, says in NEIGHBOUR:
        Rnd.clear_scene()
        nodes = parse(f"t = shape {{\n  part ground = cube(1) |> move((0, 0, -9))\n  {body}\n}}\n")
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        objs, _ = Rnd.build(nodes, {})
        got = [(a["code"], a["msg"]) for a in Rnd.relation_advisories(Rnd.main_shape(nodes), objs, False)
               if a["parts"] == ["x"]]
        ok = len(got) == 1 and got[0][0] == code and says in got[0][1] if code else not got
        (PASS if ok else FAIL).append(f"neighbour: {name}: {got}")


def test_contact():
    """Contact is touch or overlap at each size of the model, and a gap is a gap. The Rust
    twins are in `review.rs`."""
    block, bar = "cube((1, 1, 0.2)) |> move((0, 0, -0.1))", "cyl(0.02, 1) |> roty(pi / 2)"
    for name, a, x, floats in (
            ("a box on a block", block, "cube(0.1) |> move((0, 0, 0.05))", False),
            ("a box 1 mm over it", block, "cube(0.1) |> move((0, 0, 0.051))", True),
            ("a sphere on it", block, "sphere(0.2) |> rotx(0.3) |> move((0, 0, 0.2))", False),
            ("a sphere 3 mm over it", block,
             "sphere(0.2) |> rotx(0.3) |> move((0, 0, 0.203))", True),
            ("two bars that cross", bar,
             "cyl(0.02, 1) |> rotx(pi / 2) |> move((0, 0, 0.04))", False),
            ("two bars 2 mm apart", bar,
             "cyl(0.02, 1) |> rotx(pi / 2) |> move((0, 0, 0.042))", True),
            ("a sheet 0.5 mm over it", block, "disc(0.1) |> move((0, 0, 0.0005))", True)):
        for k in (1.0, 0.01, 100.0):
            got = _relations(CONTACT.format(a=a, x=x, k=k))
            (PASS if any(c in FREE and p == ["x"] for c, p in got) == floats else FAIL).append(
                f"contact: {name} at {k}: {got}")
    for name, a, x, touch in LINE_CONTACT:
        got = _relations(f"t = shape {{\n  part a = {a}\n  part x = {x}\n}}\n")
        want = ("I-LOOSE",) if touch else FREE
        (PASS if len(got) == 1 and got[0][0] in want else FAIL).append(f"contact: {name}: {got}")
    # the mesh of the rail is inside the arc between two of its points
    for at in (45.0, 45.5, 45.94, 46.4, 46.9, 47.3, 47.8):
        got = _relations("t = shape {\n  part rail = sweep(quad(0.02, 0.02)) along arc((0, 0, 0), 1, 0°, 90°)\n"
                         f"  part pin = cyl(0.02, 0.1) |> move((1.03 * cos({at}°), 1.03 * sin({at}°), 0))\n}}\n")
        (PASS if [c for c, _ in got] == ["I-LOOSE"] else FAIL).append(f"contact: a pin on a curved rail at {at}: {got}")
    hinge = ("  joint turn = hinge w to:(axis(segment((0, 0, -1), (0, 0, 0)))) "
             "-> a: angle in 0..1\n")
    for name, joint, want in (("holds the hub, and not the rim", hinge, ["w__rim"]),
                              ("is absent", "", ["w__hub", "w__rim"])):
        got = [p[0] for c, p in _relations(HELD.format(joint=joint)) if c in FREE]
        (PASS if got == want else FAIL).append(f"contact: a hinge with play {name}: {got}")
    # a joint lifts trays of loose tiles: one row for the copies of each part
    tray = ("tray = shape {\n  part tiles = linear(count: 3, offset: (0.2, 0, 0)) of { cube(0.1) }\n"
            "  part knob = sphere(0.05) |> move((0, 0.5, 0))\n}\nt = shape {\n"
            "  part base = cube((1, 1, 0.1)) |> move((0, 0, -2))\n"
            "  part high = map(count: 3) of { i: index -> tray() |> move((0, i * 1.0, 1)) }\n%s}\n")
    slide = "  joint raise = slide high to: segment((0, 0, 0), (0, 0, 1)) -> z: distance in 0..1\n"
    for name, joint, want in (("lifts", slide, [3, 3]), ("does not lift", "", [1] * 6)):
        got = [len(p) for c, p in _relations(tray % joint) if c == "W-FLOAT"]
        (PASS if got == want else FAIL).append(f"contact: copies that one joint {name}: {got}")
    pairs = [{"code": "I-LOOSE", "parts": ["grass", f"s{i}"], "msg": ""}
             for i in range(Rnd._LOOSE_ROWS + 1)]
    one = Rnd._loose_by_host(pairs)
    ok = len(one) == 1 and one[0]["parts"][0] == "grass" and Rnd._loose_by_host(pairs[1:]) == pairs[1:]
    (PASS if ok else FAIL).append("contact: the loose parts of a landscape are one row")


def test_overlap_not_asked():
    """The `standard` tier names the pairs that meet, and does not measure them."""
    for name, src, want in (("a buried block", OV_BURIED, [["floor", "block"]]),
                            ("a flush block", OV_FLUSH, [])):
        Rnd.NOT_RUN.clear()
        codes_for(src, "standard")
        got = [n["pairs"] for n in Rnd.NOT_RUN if n["reason"] == "tier"]
        (PASS.append if got == ([want] if want else []) else FAIL.append)(
            f"overlap at standard: {name}: {got}")
    Rnd.NOT_RUN.clear()


def test_clash_not_asked():
    """Below `mechanism`, the review names each range that it does not sweep (AF-432)."""
    src = """
t = shape {
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to: (axis(segment((0, 0, 0), (0, 0, 1)))) -> a: angle in 0..1 rest: 0
%s}
"""
    for name, more, tier, want in (
            ("still, standard", "", "standard", ["tier"]),
            ("still, animation", "", "animation", ["tier"]),
            ("still, mechanism", "", "mechanism", []),
            ("moved, standard", "  animate sweep loop\n", "standard", ["tier"]),
            ("moved, animation", "  animate sweep loop\n", "animation", [])):
        Rnd.NOT_RUN.clear()
        codes_for(src % more, tier)
        got = [n["reason"] for n in Rnd.NOT_RUN if n["code"] == "W-CLASH"]
        (PASS if got == want else FAIL).append(f"clash not asked: {name}: {got}")
    Rnd.NOT_RUN.clear()


# The Rust twins of the next fixtures are in `rust/aitna-core/src/review/clash.rs`
# and `detach.rs`.
CLASH_SEATED = """
t = shape {{
  param run: ratio in 0..1 = 0
  let bar: Solid = cube((1.4, 0.14, 0.1)) |> move((0, 0, 0.05))
  let end: Solid = cube((0.4, 0.14, {h})) |> move((0.6, 0, {z}))
  part rail = bar ∪ end
  part car = cube((0.16, 0.14, 0.08)) |> move((-0.5, 0, 0.13))
  joint ride = slide car to:segment((-0.5, 0, 0.14), (0.5, 0, 0.14)) -> s = run
  animate run loop
}}
"""
CLASH_WHEEL = """
t = shape {
  param roll: angle in 0..tau = 0
  part beam = cube((0.9, 0.08, 0.1))
  part wheel = cyl(0.1, 0.06) |> rotx(pi / 2) |> move((0.3, 0.05, -0.04))
  joint turn = hinge wheel to:segment((0.3, 0, -0.04), (0.3, 1, -0.04)) -> a = roll
  animate roll loop
}
"""
CLASH_FAST = """
t = shape {
  param swing: angle in 0..pi = 0
  param slow: angle in 0..tau = 0
  let hip: Frame = pivot((0, 0, 0.3), about:(0, 0, 1))
  let far: Frame = pivot((3, 0, 0), about:(0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm  = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  part dial = cube((0.1, 0.1, 0.1)) |> move((3, 0, 0))
  joint sweep = hinge arm to:hip.normal -> a = swing
  joint turn = hinge dial to:far.normal -> b = slow
  animate swing loop period: 1
  animate slow loop period: 12
}
"""


# A param that is a size AND drives a joint (AF-64).
CLASH_SIZE = """
t = shape {
  param reach: distance in 0.5..2 = 1
  param turn: ratio in 0..1 = 0
  part wall = box((reach + 0.1, -0.5, -0.5), (reach + 0.2, 0.5, 0.5))
  part car = cube(0.1)
  joint go = slide car to:(segment((0, 0, 0), (1, 0, 0))) -> s = turn * %s
}
"""
CLASH_RAM = """
t = shape {
  param ext: ratio in 0..1 = 0
  part wall = box((0.6, -0.5, -0.5), (0.7, 0.5, 0.5))
  part hose = box((0, -0.02, 0.2), (0.1 + ext, 0.02, 0.24))
  part ram = cube(0.1)
  joint go = slide ram to:(segment((0, 0, 0), (1, 0, 0))) -> s = ext
  animate ext pingpong
}
"""
CLASH_SUNK = """
t = shape {
  param reach: distance in 0.5..2 = 1
  param turn: ratio in 0..1 = 0
  part rail = box((-1, -0.5, -1), (4, 0.5, 0))
  part car = cube(0.4 * reach) |> move((0, 0, 0.1 * reach))
  joint go = slide car to:(segment((0, 0, 0), (1, 0, 0))) -> s = turn * reach
}
"""
CLASH_WAVE = """
t = shape {
  param size: angle in 0..tau = 0
  param turn: ratio in 0..1 = 0
  let reach: distance = 1.2 - 0.7 * cos(size)
  part wall = box((reach + 0.1, -0.5, -0.5), (reach + 0.2, 0.5, 0.5))
  part car = cube(0.1)
  joint go = slide car to:(segment((0, 0, 0), (1, 0, 0))) -> s = (turn * 0.5 + 0.5) * reach
}
"""


def test_clash_baseline():
    check("motion clash: a seated carriage that travels is silent",
          CLASH_SEATED.format(h=0.1, z=0.05), "mechanism", absent=("W-CLASH",))
    check("motion clash: a seated carriage that hits a stop fires",
          CLASH_SEATED.format(h=0.16, z=0.08), "animation", present=("W-CLASH",))
    check("motion clash: a round wheel that turns in its beam is silent",
          CLASH_WHEEL, "mechanism", absent=("W-CLASH",))
    for name, lines, tier, hits in (
            ("two lines outside the clips play together",
             "animate l once period: 2\n  animate r once period: 2", "animation", True),
            ("two clips never play together",
             "clip a = { animate l once period: 2 }\n  clip b = { animate r once period: 2 }", "animation", False),
            ("each axis is free at the mechanism tier",
             "clip a = { animate l once period: 2 }\n  clip b = { animate r once period: 2 }", "mechanism", True),
            ("a loop outside runs under a clip, also while the clip holds its end",
             "clip a = { animate l once period: 0.1 }\n  animate r loop period: 4", "animation", True),
            ("a `once` line outside does not run under a clip",
             "clip a = { animate l once period: 2 }\n  animate r once period: 2", "animation", False)):
        check(f"motion clash: {name}", CLASH_ARMS.replace("LINES", lines), tier,
              **{"present" if hits else "absent": ("W-CLASH",)})
    for name, lines, clash in (
            ("two sets state that the arms never work together", "rangeset a = [l, r = 0]\n  rangeset b = [r]", False),
            ("a set of both arms is a promise", "rangeset both = [l, r]", True),
            ("a held value is a promise", "rangeset a = [l, r = 1]", True),
            ("a smaller range is all that the set promises", "rangeset both = [l over 0..0.1, r over 0..0.1]", False),
            ("an arm in no set is tested alone", "rangeset a = [l]", False)):
        src = CLASH_ARMS.replace("LINES", lines)
        check(f"rangeset: {name}", src, "mechanism", present=("W-CLASH" if clash else "I-REACH",),
              absent=("I-REACH" if clash else "W-CLASH",))
        check(f"rangeset: {name} (the `animation` tier plays clips)", src, "animation", absent=("I-REACH", "W-CLASH"))
    # AF-498: the default value does not decide
    solid = "box((-0.5, -0.5, 0), (0.5, 0.5, 1))"
    bored = solid + " ∖ box((-0.31, -0.31, 0.05), (0.31, 0.31, 1.1))"
    for at, tube, hit in (("0", solid, True), ("2", solid, True), ("0", bored, False)):
        check(f"motion clash: a part that comes out of a tube from {at} ({'solid' if hit else 'bored'})",
              CLASH_NEST.replace("REST", at).replace("TUBE", tube), "mechanism",
              **{"present" if hit else "absent": ("W-CLASH",)})
    # both arms turn inward: 13 % of the box, and no end of one joint shows it
    check("motion clash: the samples reach the combinations of two joints",
          CLASH_SWINGS, "mechanism", present=("W-CLASH",))
    check("motion clash: a channel of 12 cycles is not held still",
          CLASH_FAST, "animation", present=("W-CLASH",))
    check("motion clash: a size moves the meshes with the joint",
          CLASH_SIZE % "reach", "mechanism", absent=("W-CLASH",))
    for travel in ("(reach + 0.1)", "1.4"):
        check(f"motion clash: a travel of {travel} reaches the wall",
              CLASH_SIZE % travel, "mechanism", present=("W-CLASH",))
    for tier in ("animation", "mechanism"):
        check(f"motion clash: a stroke that rebuilds a part still clashes ({tier})",
              CLASH_RAM, tier, present=("W-CLASH",))
    check("motion clash: a seat that grows with the size is silent",
          CLASH_SUNK, "mechanism", absent=("W-CLASH",))
    check("motion clash: a periodic size is a size",
          CLASH_WAVE, "mechanism", absent=("W-CLASH",))


# --- W-DETACH: a GEOMETRY channel that drives a limb off its body.
DETACH_LIMB = """
t = shape {{
  param gait: ratio in 0..1 = 0
  part body = cube((0.4, 0.4, 0.4))
  part limb = cube((0.5, 0.1, 0.1)) |> move((0.4, 0, 0)) |> {pose}
  animate gait pingpong
}}
"""
DETACH_LIFT = """
t = shape {
  param up: ratio in 0..1 = 0
  part floor = cube((1, 1, 0.1))
  part lift = cube((0.2, 0.2, 0.2)) |> move((0, 0, 0.15 + up))
  animate up pingpong
}
"""
DETACH_PAIR = """
t = shape {
  param gait: ratio in 0..1 = 0
  part left = cube((0.2, 0.2, 0.2)) |> move((gait, 0, 0))
  part right = cube((0.2, 0.2, 0.2)) |> move((0.1 - gait, 0, 0))
  animate gait pingpong
}
"""


def test_detach():
    for name, src, want in (
            ("a limb that slides off its body fires",
             DETACH_LIMB.format(pose="move((gait * 0.3, 0, 0))"), [["body", "limb"]]),
            ("a limb that pivots on its body is silent",
             DETACH_LIMB.format(pose="rotz(gait * 0.6)"), []),
            ("a lift that leaves the floor is silent", DETACH_LIFT, []),
            ("two parts that both move are not a mount", DETACH_PAIR, [])):
        nodes = parse(src)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        got = [a["parts"] for a in Rnd.detach_advisories(sd, nodes)]
        (PASS.append(name) if got == want
         else FAIL.append(f"detach: {name}: got {got}, want {want}"))


# --- the tier ladder's distinguishing case: the DOMAIN reaches the post but
# the DECLARED animation only sweeps a safe subrange. A game asset is judged
# by what it ships (animation tier: silent); a physical object is judged by
# every pose a hand can reach (mechanism tier: fires).
CLASH_LADDER = """
t = shape {
  let hip: Frame = pivot((0, 0, 0.3), about: (0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a: angle in 0..pi rest: 0
  animate a over 0..0.6 pingpong
}
"""


def test_mechanism_tier():
    check("mechanism ladder: declared subrange is clear — animation tier silent",
          CLASH_LADDER, "animation", absent=("W-CLASH",))
    check("mechanism ladder: the DOMAIN reaches the post — mechanism tier fires",
          CLASH_LADDER, "mechanism", present=("W-CLASH",))


# --- AF-422: a turn about a line does not change with the points that the author writes.
SEAT_LINE = """t = shape {{
  part hub = cyl(0.02, 0.1) |> move((0, 0, -0.1))
  part wheel = cyl(0.05, 0.02) |> move(({x}, 0, 0))
  joint j = hinge wheel to:({to}) -> a: angle in 0..tau rest: 0
}}"""


def test_seat_line():
    for a, b in (("0", "0.05"), ("0", "1"), ("5", "6"), ("-3", "-3.01")):
        line = f"axis(segment((0, 0, {a}), (0, 0, {b})))"
        check(f"seat: a wheel on its line {a}..{b} is silent",
              SEAT_LINE.format(x=0, to=line), "animation", absent=("W-SEAT",))
        check(f"seat: a wheel far from its line {a}..{b} fires",
              SEAT_LINE.format(x=0.5, to=line), "animation", present=("W-SEAT",))
    check("seat: the normal of a frame names a place",
          SEAT_LINE.format(x=0, to="pivot((0, 0, 0.5), about: (0, 0, 1)).normal"),
          "animation", present=("W-SEAT",))


# --- AF-423: a `rest:` that puts one part into another is a defect of the still model.
REST_CLASH = """t = shape {{
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:(axis(segment((0, 0, 0.3), (0, 0, 1)))) -> b: angle in 0..pi rest: {rest}
}}"""


WHEEL_IN_ROAD = """t = shape {{
  part road = cube((2, 1, 0.1)) |> move((0, 0, -0.05))
  part wheel = cyl(0.3, 0.1) |> rotx(pi / 2) |> move((0, 0, 0.35))
  joint drop = slide wheel to:(axis(segment((0, 0, 0.35), (0, 0, 0)))) -> d: length in 0..0.09 rest: 0.09
  joint turn = {turn} wheel on drop to:(axis(segment((0, -0.1, 0.35), (0, 0.1, 0.35)))) -> a: angle in 0..tau rest: 1
  {moves}
}}"""


def test_rest_clash():
    slides = "animate drop over 0..0.09 pingpong"
    check("rest pose: a wheel that turns in the road keeps its overlap",
          WHEEL_IN_ROAD.format(turn="spin", moves=""), "animation", absent=("W-CLASH",))
    check("rest pose: a still wheel in the road", WHEEL_IN_ROAD.format(turn="hinge", moves=""),
          "animation", present=("W-CLASH",))
    check("rest pose: the slide changes the overlap of the wheel",
          WHEEL_IN_ROAD.format(turn="spin", moves=slides), "animation", present=("W-CLASH",))
    check("rest pose: the slide can move at the mechanism tier",
          WHEEL_IN_ROAD.format(turn="spin", moves=""), "mechanism", present=("W-CLASH",))
    check("rest pose: the arm rests in the post", REST_CLASH.format(rest=1.57),
          "animation", present=("W-CLASH",))
    check("rest pose: the arm rests clear of the post", REST_CLASH.format(rest=0.5),
          "animation", absent=("W-CLASH",))
    check("rest pose: an overlap as drawn belongs to the seat",
          REST_CLASH.format(rest=0).replace("(0, 0.4, 0.3)", "(0.4, 0, 0.3)"),
          "animation", absent=("W-CLASH",))
    # The bone is an operand of the shin and a part too, so it lies in the shin as drawn.
    # +Z from its corners runs along the edge where bone and pad meet.
    check("rest pose: the depth as drawn is right where +Z runs along an edge", """t = shape {
  part bone = box((0.229, -0.051, 0.04), (0.331, 0.051, 0.4))
  part shin = bone ∪ box((0.196, -0.12, 0.01), (0.364, 0.12, 0.06))
  joint knee = hinge shin to:(axis(segment((0.2, 0, 0.4), (0.36, 0, 0.4)))) -> bend: angle in 0..1.2 rest: 0.55
}""", "animation", absent=("W-CLASH",))


# --- AF-486: two bars share a base, so the diagonal of the end face crosses the other face at an edge.
ELBOW = """t = shape {{
  part low = cube((0.1, 0.1, 0.3)) |> move(({side}, 0, -0.15))
  part high = cube((0.1, 0.1, 0.3)) |> move((0, 0, 0.15))
  joint flex = hinge high to:(axis(segment((0, 0, 0), (1, 0, 0)))) -> b: angle in 0..1 rest: {bend}
}}"""


def test_elbow_at_rest():
    # the corner goes 0.0084 deep at 0.2 and 0.0036 at 0.08, and the allowance is 0.0066
    for side in (0, 0.013):
        check(f"rest pose: an elbow of 0.2, {side} to the side", ELBOW.format(side=side, bend=0.2),
              "animation", present=("W-CLASH",))
        check(f"rest pose: an elbow of 0.08, {side} to the side", ELBOW.format(side=side, bend=0.08),
              "animation", absent=("W-CLASH",))


# --- AF-419: `animate b` drives the param `b`, and not the joint whose DOF has that name.
NAME_MIX = """t = shape {{
  param {param}: angle in 0..tau = 0
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  part tip = cube(0.02) |> rotz({param}) |> move((0, 0, 0.9))
  joint sweep = hinge arm to:(axis(segment(({x}, 0, 0.3), ({x}, 0, 1)))) -> b: angle in 0..pi rest: 0
  animate b loop period: 2
}}"""


def test_param_with_the_name_of_a_dof():
    check("a param with the name of a DOF does not move the joint",
          NAME_MIX.format(param="b", x=0), "animation", absent=("W-CLASH",))
    check("with no such param, the line moves the joint",
          NAME_MIX.format(param="c", x=0), "animation", present=("W-CLASH",))
    check("a still hinge is no subject of the standard tier",
          NAME_MIX.format(param="b", x=3), "standard", absent=("W-SEAT",))
    check("a hinge that its DOF name animates is one",
          NAME_MIX.format(param="c", x=3), "standard", present=("W-SEAT",))


# --- W-SEAT reads the part and its pivot in ONE frame. The forearm turns about a
# pivot it touches, and the upper arm it hangs on rests far from 0. The posed bounds
# of the forearm are a long way from the unposed pivot, and that is no defect.
SEAT_POSED = """m = shape {
  part upper = box((-0.05, 0, -0.05), (0.05, 3, 0.05))
  part fore = box((-0.04, 3, -0.04), (0.04, 3.4, 0.04))
  joint lift = hinge upper to:axis(segment((-0.1, 0, 0), (0.1, 0, 0))) -> a: angle in 0..2 rest: 1.4
  joint bend = hinge fore on lift to:axis(segment((-0.1, 3, 0), (0.1, 3, 0))) -> b: angle in 0..1 rest: 0
}"""
SEAT_FAR = SEAT_POSED.replace("(-0.1, 3, 0), (0.1, 3, 0)", "(-0.1, 1, 0), (0.1, 1, 0)")


def test_seat_zero_dof():
    check("seat: a pivot the part touches is silent under a posed parent",
          SEAT_POSED, "animation", absent=("W-SEAT",))
    check("seat: a pivot far from the part as drawn still fires",
          SEAT_FAR, "animation", present=("W-SEAT",))


# --- instanced idle: a sub-shape's OWN animate channel (here a bare spin's
# desugared auto-loop) must surface per copy when the PARENT is the build
# target — an instanced clock hand keeps sweeping. (r42: station_clock fell
# back to animating a geometry param because the stamp didn't exist.)
IDLE_INST = """
rotor_head = shape {
  part face_plate = disc(0.1) |> thicken(0.01) |> move((0, 0, 0.2))
  part needle = box((0, -0.005, 0.19), (0.08, 0.005, 0.21))
  anchor spin_ax = axis(segment((0, 0, 0.15), (0, 0, 0.25)))
  joint whirl = hinge needle to:spin_ax -> whirl: angle in 0..tau
  animate whirl loop
}

gauge_post = shape {
  part post = cyl(0.02, 0.3) |> move((0, 0, 0.15))
  part head = rotor_head() |> move((0, 0, 0.2))
}
"""


def test_instanced_idle_channel():
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        nodes = _parse(IDLE_INST)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef"
                  and n.name == "gauge_post")
        objs, rig = Rnd.build(nodes, {})
        jk, cp, _mt, gm = Rnd.resolve_channels(sd, rig, None, nodes, ".")
        names = [n for n, _ in jk]
        if names != ["head::whirl"]:
            FAIL.append(f"instanced idle: expected joint channel ['head::whirl'], "
                        f"got keyed={names} geom={[g[0] for g in gm]}")
            return
        Rnd.drive_rig(sd, rig, jk, cp, 8, nodes, ".")
        needle = next(o for o in objs if o.name == "head__needle")
        mats = []
        for f in (1, 3):
            bpy.context.scene.frame_set(f)
            bpy.context.view_layer.update()
            mats.append(needle.matrix_world.copy())
        moved = max(abs(mats[0][i][j] - mats[1][i][j])
                    for i in range(4) for j in range(4)) > 1e-3
        (PASS if moved else FAIL).append(
            "instanced idle: sub-shape spin channel surfaces + drives per copy"
            if moved else "instanced idle: channel resolved but the needle never moved")
    except Exception as exc:
        FAIL.append(f"instanced idle: raised {type(exc).__name__}: {exc}")


ONCE_CLIPS = """
two_slides = shape {
  part a = cube(0.2)
  part b = cube(0.2) |> move((1, 0, 0))
  joint j = slide a to:segment((0, 0, 0), (0, 0, 1)) -> t: distance in 0..1 rest: 0
  joint k = slide b to:segment((0, 0, 0), (0, 0, 1)) -> u: distance in 0..1 rest: 0
  animate j once period: 2
  animate k pingpong period: 5
}
"""


def test_export_once_clip():
    """`export.py` puts a `once` channel in its own clip, with the mark that a player
    reads and with the end pose as its last key (AF-174)."""
    import bpy
    import json
    import struct
    import subprocess
    import tempfile
    here = os.path.dirname(os.path.abspath(__file__))
    with tempfile.TemporaryDirectory() as d:
        src, out = os.path.join(d, "two_slides.aitna"), os.path.join(d, "o.glb")
        with open(src, "w") as f:
            f.write(ONCE_CLIPS)
        run = subprocess.run([bpy.app.binary_path or "blender", "-b", "-P",
                              os.path.join(here, "export.py"), "--", src, out, "--anim"],
                             capture_output=True, text=True)
        if not os.path.exists(out):
            FAIL.append(f"export once: no GLB — {run.stdout[-300:]} {run.stderr[-300:]}")
            return
        with open(out, "rb") as f:
            glb = f.read()
    size = struct.unpack_from("<I", glb, 12)[0]
    doc, data = json.loads(glb[20:20 + size]), glb[28 + size:]
    marks = {a["name"]: a.get("extras") for a in doc["animations"]}
    end = None
    for a in doc["animations"]:
        if a["name"] == "once":
            acc = doc["accessors"][a["samplers"][a["channels"][0]["sampler"]]["output"]]
            view = doc["bufferViews"][acc["bufferView"]]
            at = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
            keys = struct.unpack_from(f"<{3 * acc['count']}f", data, at)
            end = max(abs(p - q) for p, q in zip(keys[:3], keys[-3:]))
    good = (marks == {"once": {"aitna_playback": "once"}, "loop": None}
            and end is not None and abs(end - 1.0) < 1e-5
            and struct.unpack_from("<I", glb, 8)[0] == len(glb))
    (PASS if good else FAIL).append(f"export once: its own clip, marked, to the end pose "
                                    f"({marks}, travel {end})")


# --- chain: the sequential accumulating fold. Segments stack tip-to-tail (the
# bind pose) and each rides the previous via an auto-wired `on`-link, so a single
# `phase` curls the whole tentacle and the deflection COMPOUNDS toward the tip.
TENTACLE = """
vertebra = shape {
  param bend: angle in -1..1 = 0
  let pf: Frame = pivot((0, 0, 0), about: (1, 0, 0))
  part link = cyl(0.08, 0.5) |> move((0, 0, 0.25))
  joint flex = hinge link to:pf.normal -> a = bend
}

tentacle = shape {
  param phase: angle in 0..tau = 0
  fn gait(p: angle): angle = sin(p) * 0.5
  animate phase loop
  part arm = chain(count: 5) of { i: index -> vertebra(bend: gait(phase - i * 0.6)) }
}
"""


def test_chain_tentacle_curls():
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import evaluator as _E
    try:
        Rnd.clear_scene()
        nodes = _parse(TENTACLE)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef"
                  and n.name == "tentacle")
        Rnd.MAIN_SHAPE = "tentacle"
        Rnd.BASE_DIR = None
        objs, rig = Rnd.build(nodes, {})
        links = [o.name for o in objs if "link" in o.name]
        if len(links) != 5:
            FAIL.append(f"chain: expected 5 segment meshes, got {links}")
            return
        # cross-copy `on`-link: copy i's flex empty nests under copy i−1's.
        nested = all(rig[f"arm::{i}__flex"]["empty"].parent
                     is rig[f"arm::{i-1}__flex"]["empty"] for i in range(1, 5))
        if not nested:
            FAIL.append("chain: segment empties not nested copy-on-copy (no `on`-link)")
            return
        # one `phase` drives all 5 segment DOFs (discovered off the value rig).
        drv = _E.assembly_drivers(sd, {}, program=nodes)["phase"]
        if len(drv) != 5:
            FAIL.append(f"chain: phase should drive 5 DOFs, got {len(drv)}")
            return
        # drive `phase` through the REAL pipeline; deflection must COMPOUND — the
        # tip segment rides every parent, so it travels farther than the base.
        Rnd.pose_rig(sd, rig, nodes, None, requested="phase", nframes=12)
        _, tip_disp, bf = _best_frame("arm__4__link", 12)
        _, base_disp, _ = _best_frame("arm__0__link", 12)
        if tip_disp > base_disp + 0.1 and tip_disp > 0.2:
            PASS.append("chain: one phase curls the tentacle, tip deflects most")
        else:
            FAIL.append(f"chain: deflection didn't compound toward the tip "
                        f"(tip={tip_disp:.3f} base={base_disp:.3f})")
        bpy.context.scene.frame_set(bf)
        _save_render("tentacle")
    except Exception as exc:
        FAIL.append(f"chain tentacle: raised {type(exc).__name__}: {exc}")


# --- travel: a part follows a PATH (the DOF an arc-length fraction), orienting to
# the tangent. The cart must trace the L-corner, not cut the chord.
LTRACK = """
rig = shape {
  param u: ratio in 0..1 = 0
  let track: Path = polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)])
  part cart = box((-0.08, -0.08, 0), (0.08, 0.08, 0.08))
  joint run = travel cart to:track -> t = u
  animate u loop
}
"""


def test_travel_follows_curve():
    import bpy
    from mathutils import Vector
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        nodes = _parse(LTRACK)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        Rnd.MAIN_SHAPE = "rig"
        Rnd.BASE_DIR = None
        objs, rig = Rnd.build(nodes, {})
        if rig["run"]["kind"] != "travel":
            FAIL.append(f"travel: joint kind not travel ({rig['run']['kind']})")
            return
        Rnd.pose_rig(sd, rig, nodes, None, requested="u", nframes=12)
        centers = []
        for f in range(1, 13):
            bpy.context.scene.frame_set(f)
            centers.append(_world_center("cart"))
        mid = centers[len(centers) // 2]
        # the L-corner is (1,0,0); the straight chord's midpoint would be (.5,.5,0).
        # tracing the path puts the mid-trajectory point NEAR the corner, far from
        # the chord — the discriminating test between travel and a straight slide.
        d_corner = (mid - Vector((1, 0, 0))).length
        d_chord = (mid - Vector((0.5, 0.5, 0))).length
        moved = (centers[-1] - centers[0]).length
        if d_corner < d_chord and moved > 0.5:
            PASS.append("travel: the cart traces the L-corner (not the chord)")
        else:
            FAIL.append(f"travel: didn't corner (mid={tuple(round(c,2) for c in mid)} "
                        f"d_corner={d_corner:.2f} d_chord={d_chord:.2f} moved={moved:.2f})")
        bpy.context.scene.frame_set(7)
        _save_render("travel_ltrack")
    except Exception as exc:
        FAIL.append(f"travel follows curve: raised {type(exc).__name__}: {exc}")


# --- travel × instancing: a chain of links on a CLOSED loop circulates off ONE
# `phase` (each link cyclic, offset i/n around the loop).
PULLEY = """
link = shape {
  param u: ratio = 0
  let loop: Path = polyline([(0, 0, 0.6), (0.5, 0, 0.6), (0.5, 0, -0.6), (0, 0, -0.6), (0, 0, 0.6)])
  part body = box((-0.05, -0.05, -0.05), (0.05, 0.05, 0.05))
  joint ride = travel body to:loop -> t = u
}

chain_loop = shape {
  param phase: ratio in 0..1 = 0
  part links = map(count: 8) of { i: index -> link(u: phase + i / 8) }
  animate phase loop
}
"""


def test_chain_circulates():
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import evaluator as _E
    try:
        Rnd.clear_scene()
        nodes = _parse(PULLEY)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef"
                  and n.name == "chain_loop")
        Rnd.MAIN_SHAPE = "chain_loop"
        Rnd.BASE_DIR = None
        objs, rig = Rnd.build(nodes, {})
        bodies = [o.name for o in objs if "body" in o.name]
        if len(bodies) != 8:
            FAIL.append(f"travel chain: expected 8 links, got {bodies}")
            return
        # at rest the 8 links sit at 8 DISTINCT points around the loop.
        bpy.context.scene.frame_set(1)
        centers = [_world_center(b) for b in bodies]
        spread = max((a - b).length for a in centers for b in centers)
        drv = _E.assembly_drivers(sd, {}, program=nodes).get("phase", [])
        # one `phase` drives all 8; driving it circulates each link around the loop.
        Rnd.pose_rig(sd, rig, nodes, None, requested="phase", nframes=10)
        _, moved, _ = _best_frame(bodies[0], 10)
        if len(drv) == 8 and spread > 0.5 and moved > 0.2:
            PASS.append("travel chain: 8 links spread around the loop, one phase circulates them")
        else:
            FAIL.append(f"travel chain: drv={len(drv)} spread={spread:.2f} moved={moved:.2f}")
        _save_render("travel_pulley")
    except Exception as exc:
        FAIL.append(f"travel chain circulates: raised {type(exc).__name__}: {exc}")


def test_sweep_arbitrary_profile():
    # `sweep` lofts ANY planar profile (was square-only): a disc → a round tube, a
    # polygon → that polygon's section, an annulus → a hollow pipe (the hole rides
    # through). The profile's vert count drives the section, so a disc tube has many
    # more cross-section verts than a quad bar, and an annulus has TWO boundary loops.
    from aitna.parser_postfreeze import parse as _parse
    RAIL = "polyline([(0,0,0),(0.5,0,0),(1,0,0.3)])"
    try:
        def sweep_counts(prof):
            Rnd.clear_scene()
            o = Rnd.build(_parse(f"t = shape {{ part h = sweep({prof}) along ({RAIL}) }}"), {})[0][0]
            return len(o.data.vertices), len(o.data.polygons)   # read NOW (next clear frees it)
        quad_v, _ = sweep_counts("quad(0.1, 0.1)")
        disc_v, disc_f = sweep_counts("disc(0.1)")
        _, ann_f = sweep_counts("annulus(0.05, 0.1)")
        round_ok = disc_v > quad_v * 3                  # round section, not a square
        hollow_ok = ann_f > disc_f                      # annulus pipe is hollow (2 walls)
        if round_ok and hollow_ok:
            PASS.append("sweep: arbitrary profile (round disc tube; hollow annulus pipe)")
        else:
            FAIL.append(f"sweep profile: round={round_ok} ({disc_v}v vs {quad_v}v) "
                        f"hollow={hollow_ok} ({ann_f}f vs {disc_f}f)")
    except Exception as exc:
        FAIL.append(f"sweep arbitrary profile: raised {type(exc).__name__}: {exc}")


def test_sweep_open_profile_ribbon():
    # A Path profile sweeps per its closedness (matching the checker): an OPEN
    # polyline (an angled line → a cambered band) lofts to a one-sided ruled RIBBON
    # — an open strip with boundary all round and NO end caps; a CLOSED path (circle)
    # lofts to a watertight TUBE (no boundary). Before this, realize(Path)→None sent
    # every Path profile to the square fallback, ignoring the profile entirely.
    import bmesh
    from aitna.parser_postfreeze import parse as _parse

    def boundary_edges(o):
        bm = bmesh.new(); bm.from_mesh(o.data)
        n = len([e for e in bm.edges if len(e.link_faces) == 1])
        nf = len(o.data.polygons)
        span = (max(v.co.x for v in bm.verts) - min(v.co.x for v in bm.verts),
                max(v.co.y for v in bm.verts) - min(v.co.y for v in bm.verts))
        bm.free()
        return n, nf, span
    try:
        Rnd.clear_scene()
        rib = Rnd.build(_parse(
            't = shape {\n  part b = sweep(polyline([(-0.5, 0, 0), (0.5, 0.2, 0)])) along polyline([(0, 0, 0), (0, 0, 1)])\n}'), {})[0][0]
        rb, rf, rspan = boundary_edges(rib)
        Rnd.clear_scene()
        # a CLOSED-outline Path profile (circle) sweeps to a tube SHELL — open (no caps),
        # by SORT not closedness.
        shell = Rnd.build(_parse(
            't = shape {\n  part t = sweep(circle(0.1)) along polyline([(0, 0, 0), (0, 0, 0.5)])\n}'
        ), {})[0][0]
        sb, sf, _ = boundary_edges(shell)
        Rnd.clear_scene()
        # the FILLED sibling (disc) sweeps to a watertight Solid tube (capped).
        solid = Rnd.build(_parse(
            't = shape {\n  part t = sweep(disc(0.1)) along polyline([(0, 0, 0), (0, 0, 0.5)])\n}'
        ), {})[0][0]
        db, df, _ = boundary_edges(solid)
        # ribbon: an open strip (every edge a boundary on a single quad row), the
        # profile's 0.5×0.5→ section preserved (NOT the 0.05 square fallback).
        ribbon_ok = rb > 0 and rf > 0 and max(rspan) > 0.4
        shell_ok = sb > 0 and sf > 8                       # closed OUTLINE → open shell
        solid_ok = db == 0 and df > 8                      # filled disc → watertight solid
        if ribbon_ok and shell_ok and solid_ok:
            PASS.append("sweep by SORT: open path→ribbon; circle→tube shell (open); disc→solid tube")
        else:
            FAIL.append(f"sweep Path profile: ribbon(bedges={rb} f={rf} span={tuple(round(s,2) for s in rspan)}) "
                        f"shell(bedges={sb} f={sf}) solid(bedges={db} f={df})")
    except Exception as exc:
        FAIL.append(f"sweep open profile ribbon: raised {type(exc).__name__}: {exc}")


def test_a_ribbon_chart_is_on_the_ribbon():
    """Each `ribbon @ (u, v)` is on the mesh of the sweep, wherever the profile is drawn (AF-500)."""
    from mathutils import Vector
    from mathutils.bvhtree import BVHTree
    from aitna.bpy import chart as C, evaluator as E
    from aitna.parser_postfreeze import parse as _parse
    worst = {}
    bend, corner = "arc((0, 0, 0), 3, 0°, 90°)", "polyline([(0, 0, 0), (4, 0, 0), (4, 4, 0)])"
    for name, profile, rail in [("beside the rail", "segment((0.5, 0, 0), (1.5, 0.4, 0))", bend),
                                ("beside a corner", "segment((0.5, 0, 0), (1.5, 0, 0))", corner),
                                ("upright", "segment((0, -0.3, 0), (0, 0.3, 0))", bend),
                                ("curved", "catmull([(-1, 0, 0), (0, 0.6, 0), (1, 0, 0)])", bend),
                                ("folded", "polyline([(1, 0, 0), (1, 0.5, 0), (-1, 0.5, 0)])", bend),
                                # the wall of a tube (AF-505)
                                ("tube beside a corner", "disc(0.5)", corner),
                                ("square tube beside a corner", "quad(1, 1)", corner),
                                ("tube on a bend", "disc(0.5)", bend)]:
        prog = _parse(f"t = shape {{\n  part b = sweep({profile}) along {rail}\n}}")
        Rnd.clear_scene()
        ob = Rnd.build(prog, {})[0][0]
        me = ob.data
        tree = BVHTree.FromPolygons([ob.matrix_world @ v.co for v in me.vertices], [p.vertices for p in me.polygons])
        env = E.Env(prog[0], {})
        swept = env.eval(prog[0].body[0].expr)
        ch = C.tubular_on_solid(env, swept) if "tube" in name else C.surface_chart(env, swept)
        at = [ch.sample(u / 7, v / 9)[0] for u in range(8) for v in range(10)]
        worst[name] = max(tree.find_nearest(Vector(p))[3] for p in at)
    bad = {k: round(d, 5) for k, d in worst.items() if d > 2e-3}
    if bad:
        FAIL.append(f"ribbon chart: off the mesh of the sweep: {bad}")
    else:
        PASS.append(f"ribbon chart: on the mesh of the sweep (worst {max(worst.values()):.1e})")


def test_extrude_linear_sweep():
    # extrude is a LINEAR sweep and raises dimension by SORT, not closedness: a Path
    # (outline) → a Surface WALL — a closed outline (circle) is a tube SHELL (open, no
    # caps); a Surface (disc) → a Solid. Want a solid cylinder? extrude the filled disc.
    import bmesh
    from aitna.parser_postfreeze import parse as _parse

    def topo(src):
        Rnd.clear_scene()
        o = Rnd.build(_parse(src), {})[0][0]
        bm = bmesh.new(); bm.from_mesh(o.data)
        open_e = sum(1 for e in bm.edges if len(e.link_faces) == 1)
        bm.free()
        return len(o.data.vertices), len(o.data.polygons), open_e
    try:
        cv, cf, co = topo('t = shape {\n  part p = circle(0.4) |> extrude(1)\n}')
        dv, df, do = topo('t = shape {\n  part p = disc(0.4) |> extrude(1)\n}')
        # circle → an OPEN tube shell (boundary edges at both rims, no caps);
        # disc → a watertight SOLID (no boundary edges).
        if co > 0 and do == 0 and cf > 0:
            PASS.append("extrude: circle→tube shell (open), disc→solid — sort, not closedness")
        else:
            FAIL.append(f"extrude circle-shell vs disc-solid: circle={cv,cf,co} disc={dv,df,do}")
        wv, wf, wo = topo('t = shape {\n  part p = polyline([(0, 0, 0), (0.5, 0, 0), (0.5, 0.5, 0)]) |> extrude(0.6)\n}')
        # 3 points → 2 quad rows of wall, every edge on a single face (open shell)
        if wf == 2 and wo > 0:
            PASS.append("extrude: open path → ruled wall surface (open, no caps)")
        else:
            FAIL.append(f"extrude open path wall: verts={wv} faces={wf} open_edges={wo}")
    except Exception as exc:
        FAIL.append(f"extrude linear sweep: raised {type(exc).__name__}: {exc}")


def test_sweep_along_segment():
    # A `segment a b` is the simplest Path — a straight 2-point spine. `sweep … along
    # (segment …)` must build a straight tube (the checker types segment as a Path; eval
    # used to reject it as a rail — a checker↔eval drift). Also `@ t` samples the segment.
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "segsweep"
        objs, _ = Rnd.build(_parse("""
segsweep = shape {
  part tube = sweep(disc(0.08)) along segment((0, 0, 0), (0, 0, 1))
}
"""), {})
        tube = next(o for o in objs if o.name == "tube")
        zs = [v.co.z for v in tube.data.vertices]
        rr = [_m.hypot(v.co.x, v.co.y) for v in tube.data.vertices]
        # spans the rail (z 0→1) and stays at the profile radius (a straight tube, no flare)
        ok = bool(zs) and max(zs) > 0.95 and min(zs) < 0.05 and max(rr) < 0.11
        if ok:
            PASS.append("sweep along a `segment` rail builds a straight tube (segment = the "
                        "simplest Path; checker↔eval agree)")
        else:
            FAIL.append(f"sweep along segment: z {min(zs):.2f}..{max(zs):.2f} rmax {max(rr):.3f}")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"sweep along segment: raised {type(exc).__name__}: {exc}")


def test_sweep_frame_no_twist():
    # The section frame must rotate SMOOTHLY along a curving rail (parallel transport).
    # The old world-up reference flipped (z→x) the instant the tangent passed ~63° off
    # horizontal (|t.z|>0.9), snapping the section ~90° — a visible twist. We feed a
    # quarter-arc rail (+X heading rotating to +Z) and assert no big jump between
    # consecutive frames' section axes.
    import math
    from mathutils import Vector
    from aitna.bpy.realize import _section_frames
    try:
        # quarter arc climbing from a 45°-tilted horizontal heading up to vertical, so
        # the tangent has X AND Y components when it crosses the |t.z|>0.9 threshold —
        # exactly where the world-up reference flip diverges the section axis.
        h = 0.70710678
        pts = [Vector((math.cos(a) * h, math.cos(a) * h, math.sin(a))) * 0.3
               for a in [math.radians(d) for d in range(0, 91, 5)]]
        us = [u for (_, u, _) in _section_frames(pts)]
        max_jump = max(us[i].angle(us[i + 1]) for i in range(len(us) - 1))
        if max_jump < math.radians(20):
            PASS.append("sweep frame: parallel-transport, no twist on a climbing rail")
        else:
            FAIL.append(f"sweep frame twist: section axis jumps {math.degrees(max_jump):.0f}° "
                        f"between consecutive frames (world-up flip)")
    except Exception as exc:
        FAIL.append(f"sweep frame no twist: raised {type(exc).__name__}: {exc}")


def test_sweep_up_turns_the_profile():
    # `up: (1, 0, 0)` on a rail straight up puts the Y of the profile on world X, with and without
    # a taper. The two forms have two builders, and one of them did not read `up`.
    import aitna.bpy.render as Rnd
    for name, extra in (("plain", ""), ("tapered", ", scale: { s -> 1 - 0.1 * s }")):
        try:
            o = Rnd.build(parse("t = shape { part b = sweep(quad(0.4, 0.1), up: (1, 0, 0)" + extra
                                 + ") along segment((0, 0, 0), (0, 0, 1)) }"), {})[0][0]
            d = [max(c) - min(c) for c in zip(*(v.co for v in o.data.vertices))]
            ok = abs(d[0] - 0.1) < 1e-5 and abs(d[1] - 0.4) < 1e-5
            (PASS if ok else FAIL).append(f"sweep `up:`, {name}: the profile follows it {d if not ok else ''}")
        except Exception as exc:
            FAIL.append(f"sweep `up:`, {name}: raised {type(exc).__name__}: {exc}")


def test_closed_loop_no_seam_twist():
    # A CLOSED non-planar rail carries holonomy: the parallel-transport section frame
    # comes back rotated after one loop (the Möbius drift), which naive closure dumps as
    # one big twist at the seam quad. The closure correction unwinds that drift LINEARLY
    # by arc length, so the per-quad twist is UNIFORM around the loop — the seam quad is
    # no different from any interior quad. Assert the seam is not a concentrated kink.
    import math
    from mathutils import Vector, Quaternion
    from aitna.bpy.realize import _section_frames
    from aitna.frame_law import tangents
    try:
        def per_quad_twist(base):
            pts = [Vector(p) for p in base]; n = len(pts)
            fr = _section_frames(pts, closed=True)
            tn = [Vector(t) for t in tangents([tuple(p) for p in pts], True)]
            out = []
            for i in range(n):
                j = (i + 1) % n
                u = fr[i][1].copy(); tp, tc = tn[i], tn[j]; ax = tp.cross(tc)
                if ax.length > 1e-9:
                    u = (Quaternion(ax.normalized(), tp.angle(tc)) @ u).normalized()
                out.append(math.degrees(math.atan2(u.cross(fr[j][1]).dot(tc),
                                                    u.dot(fr[j][1]))))
            return out
        # irregular non-planar closed pentagon (genuine, non-zero holonomy)
        pent = [(1, 0, 0), (0.3, 1, 0.6), (-0.8, 0.5, -0.4),
                (-0.7, -0.7, 0.5), (0.4, -0.9, -0.3)]
        tw = per_quad_twist(pent)
        spread = max(tw) - min(tw)
        seam_dev = abs(tw[-1] - (sum(tw[:-1]) / (len(tw) - 1)))   # seam vs interior mean
        # uniform: every quad within a couple degrees of the others, and the seam quad
        # sits with the interior ones (a naive closure would leave the seam ~2.5° off).
        uniform = spread < 1.0 and seam_dev < 0.5 and abs(tw[-1]) < 1.0
        # planar loop is a strict no-op: zero twist everywhere (correction must not
        # perturb the zero-holonomy case that face rims / circles rely on).
        flat = per_quad_twist([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0)])
        planar_zero = max(abs(t) for t in flat) < 1e-3
        if uniform and planar_zero:
            PASS.append("closed-loop sweep: holonomy unwound — per-quad twist uniform "
                        f"(spread {spread:.2f}°, seam {tw[-1]:+.2f}°), planar loop a no-op")
        else:
            FAIL.append(f"closed-loop seam twist: spread={spread:.2f} seam={tw[-1]:.2f} "
                        f"seam_dev={seam_dev:.2f} planar_max={max(abs(t) for t in flat):.4f}")
    except Exception as exc:
        FAIL.append(f"closed-loop no seam twist: raised {type(exc).__name__}: {exc}")


def test_sharp_closed_rail_is_no_fold():
    """The walls at a sharp corner of a closed rail touch, and a touch is no fold (AF-513)."""
    import bmesh
    for pts in ("(0,0,0), (1,0,0), (0,1,0), (0,0,0)", "(1,0,0), (0,1,0), (0,0,0), (1,0,0)"):
        nodes = parse(f"t = shape {{ part h = sweep(disc(0.01)) along (polyline([{pts}])) }}")
        Rnd.clear_scene()
        objs = Rnd.build(nodes, {})[0]
        bm = bmesh.new()
        if objs:
            bm.from_mesh(objs[0].data)
        ok = bool(bm.faces) and all(e.is_contiguous for e in bm.edges)
        bm.free()
        (PASS if ok else FAIL).append(f"sweep: a thin tube around a closed rail is watertight ({pts})")


def test_sweep_covers_its_region():
    """A coil that runs into itself is one watertight solid, with the overlap counted one time, and a
    hollow pipe around a closed rail keeps its hole (`_covered`, `_turn_holes`)."""
    import bmesh
    from aitna import sweep_law
    coil = "sweep(point(0.3, 0, 0), twist: { s -> 3 * tau * s }) along segment((0, 0, 0), (0, 0, %s))"
    ring = math.pi * 0.0016 * math.tau * 0.3
    for name, src, low, high, walls in (
            ("a tight coil", f"sweep(disc(0.05)) along ({coil % 0.21})", 0.030, 0.0443, 1),
            ("a wide coil", f"sweep(disc(0.05)) along ({coil % 0.6})", 0.0440, 0.0452, 1),
            ("a closed pipe", "sweep(annulus(0.03, 0.05)) along circle(0.3)", 0.99 * ring, ring, 2)):
        Rnd.clear_scene()
        objs = Rnd.build(parse(f"t = shape {{ part h = {src} }}"), {})[0]
        bm = bmesh.new()
        if objs:
            bm.from_mesh(objs[0].data)
        ok = bool(bm.faces) and all(len(e.link_faces) == 2 and e.is_contiguous for e in bm.edges)
        ok = ok and len(Rz._face_islands(bm)) == walls
        volume = bm.calc_volume(signed=True)
        bm.free()
        (PASS if ok and low < volume < high else FAIL).append(
            f"sweep: {name} is the region that its profile covers (closed {ok}, volume {volume:.5f})")
    runs = sweep_law.runs({(i, i + 4) for i in range(6)}, 10), sweep_law.runs({(2, 7)}, 10)
    (PASS if runs == ([(0, 4), (4, 8), (8, 10)], [(0, 7), (7, 10)]) else FAIL).append(f"sweep: the runs of a rail ({runs})")


def test_the_corners_of_a_sweep():
    """A bar keeps its width around a sharp corner, and each `corner:` gives one watertight solid
    (`frame_law.miter`, `pivot_law.py`, `rounded.py`)."""
    import bmesh
    knee = "(polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0)]))"
    cross = "(polyline([(0, 0, 0), (0.6, 0, 0), (0.3, 0.3, 0), (0.3, -0.3, 0)]))"
    bar, legs = "quad(0.16, 0.16)", 1.2 * 0.16 ** 2
    quarter = 12 * 0.5 * 0.08 ** 2 * math.sin(math.tau / 48) * 0.16
    for name, src, want, merged in (
            ("miter", f"sweep({bar}) along {knee}", legs, False),
            ("pivot", f"sweep({bar}, corner: pivot) along {knee}", legs - 0.16 * 0.08 ** 2 + quarter, False),
            ("fillet", f"sweep({bar}, corner: fillet(0.2)) along {knee}", (0.8 + 0.2 * math.pi / 2) * 0.16 ** 2, False),
            ("pivot across itself", f"sweep(disc(0.05), corner: pivot) along {cross}", 0.0116453, True)):
        Rnd.clear_scene()
        objs = Rnd.build(parse(f"t = shape {{ part h = {src} }}"), {})[0]
        bm = bmesh.new()
        if objs:
            bm.from_mesh(objs[0].data)
        ok = bool(bm.faces) and all(len(e.link_faces) == 2 and e.is_contiguous for e in bm.edges)
        ok = ok and len(Rz._face_islands(bm)) == 1 and ([a["code"] for a in Rz.sweep_merge_advisories()] == ["I-SWEEP-MERGE"]) == merged
        volume = sum(a.cross(b).dot(c) for f in bm.faces for a, b, c in Rz._face_triangles(f)) / 6
        bm.free()
        (PASS if ok and abs(volume - want) < 2e-3 * want else FAIL).append(
            f"sweep: a sharp corner, {name} (closed {ok}, volume {volume:.6f}, not {want:.6f})")
    Rnd.clear_scene()
    short = "sweep(quad(0.3, 0.3)) along (polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.1, 0)]))"
    built, text = Rnd.build(parse(f"t = shape {{ part h = {short} }}"), {})[0], str(Rz.UNBUILT)
    (PASS if not built and "no room for the miter" in text else FAIL).append(
        f"sweep: a leg that is too short for its miter is refused ({text})")


def test_sweep_no_self_intersection():
    # A tube swept around a bend tighter than the profile radius must NOT fold
    # through itself: with naive straight section placement the inner wall crosses
    # the centreline and the mesh self-intersects (non-manifold / inverted faces).
    # We sweep a disc 0.1 around a 90° corner of radius ~0.12 (≈ the profile radius)
    # and assert the result has NO self-intersecting face pairs.
    import bmesh, mathutils
    from aitna.parser_postfreeze import parse as _parse

    def self_intersections(o):
        bm = bmesh.new(); bm.from_mesh(o.data)
        bm.faces.ensure_lookup_table()
        tree = mathutils.bvhtree.BVHTree.FromBMesh(bm, epsilon=1e-6)
        overlap = tree.overlap(tree)
        # overlap pairs include adjacent faces sharing an edge; keep only pairs that
        # share NO vertex (a genuine crossing, not a shared seam).
        fv = [set(f.verts) for f in bm.faces]
        crossings = sum(1 for (i, j) in overlap
                        if i < j and not (fv[i] & fv[j]))
        bm.free()
        return crossings
    try:
        # tight bend: rail radius (0.05) SMALLER than the disc profile radius (0.1),
        # so the inner wall sweeps past the centre — the case naive section placement
        # used to fold through itself (69 crossings before the old heal). Since
        # DECISIONS.md "A `sweep` that folds through itself is REFUSED, not healed"
        # (2026-08-06) the kernel now REFUSES this part outright instead of
        # producing self-intersecting geometry — the modern pass criterion is
        # "no part with self-intersecting geometry got built", not a post-heal
        # zero-crossing count.
        import math as _m
        cx = ["(%.3f,%.3f,0)" % (0.05 * _m.cos(a), 0.05 * _m.sin(a))
              for a in [_m.radians(d) for d in range(-90, 1, 15)]]
        rail = "polyline([" + ",".join(cx) + "])"
        Rnd.clear_scene()
        objs = Rnd.build(_parse(f"t = shape {{ part h = sweep(disc(0.1)) along ({rail}) }}"), {})[0]
        if not objs:
            PASS.append("sweep: tight bend is REFUSED, not silently self-intersecting")
            return
        xings = self_intersections(objs[0])
        if xings == 0:
            PASS.append("sweep: tight bend does not self-intersect")
        else:
            FAIL.append(f"sweep tight bend: {xings} self-intersecting face pair(s)")
    except Exception as exc:
        FAIL.append(f"sweep no self-intersection: raised {type(exc).__name__}: {exc}")


def test_planar_csg_dispatch():
    # `disc ∖ disc` is two COPLANAR flat surfaces — the type system types it
    # Surface{Planar}, so the realizer routes it through the robust 2-D path (a
    # clean annular ring: flat, with a hole) instead of the degenerate coplanar 3-D
    # boolean. `cyl ∖ cyl` is a real solid → it stays on the 3-D boolean path.
    import bmesh
    from aitna.parser_postfreeze import parse as _parse

    def loops_and_flat(o):
        bm = bmesh.new(); bm.from_mesh(o.data)
        nb = len({e.index for e in bm.edges if len(e.link_faces) == 1})
        # count boundary loops by walking
        from collections import defaultdict
        be = [e for e in bm.edges if len(e.link_faces) == 1]
        adj = defaultdict(list)
        for e in be:
            adj[e.verts[0]].append(e); adj[e.verts[1]].append(e)
        seen, nloops = set(), 0
        for e0 in be:
            if e0 in seen: continue
            nloops += 1; e, v = e0, e0.verts[0]
            while e is not None and e not in seen:
                seen.add(e); v = e.other_vert(v)
                e = next((x for x in adj[v] if x not in seen and x is not e), None)
        flat = max(abs(v.co.z) for v in bm.verts) < 1e-3
        bm.free()
        return nloops, flat
    try:
        Rnd.clear_scene()
        ring = Rnd.build(_parse('t = shape {\n  part p = disc(0.3) ∖ disc(0.15)\n}'), {})[0][0]
        nloops, flat = loops_and_flat(ring)
        Rnd.clear_scene()
        cut = Rnd.build(_parse('t = shape {\n  part p = quad(0.6, 0.6) ∖ disc(0.15)\n}'), {})[0][0]
        nl2, flat2 = loops_and_flat(cut)
        Rnd.clear_scene()
        solid = Rnd.build(_parse('t = shape {\n  part p = cyl(0.3, 0.5) ∖ cyl(0.15, 0.5)\n}'), {})[0][0]
        sbm = bmesh.new(); sbm.from_mesh(solid.data)
        solid_3d = (max(v.co.z for v in sbm.verts) - min(v.co.z for v in sbm.verts)) > 0.2
        sbm.free()
        if nloops == 2 and flat and nl2 == 2 and flat2 and solid_3d:
            PASS.append("planar CSG: coplanar diff → flat holed ring (2-D path); solid diff stays 3-D")
        else:
            FAIL.append(f"planar CSG: ring(loops={nloops} flat={flat}) cut(loops={nl2} "
                        f"flat={flat2}) solid3d={solid_3d}")
    except Exception as exc:
        FAIL.append(f"planar csg dispatch: raised {type(exc).__name__}: {exc}")


def test_planar_csg_pieces():
    # AF-497: each separate piece of a flat boolean is filled by itself, with its own holes. `tessellate_polygon` took
    # the corners of one piece for another when the pieces have different numbers of points.
    from aitna.parser_postfreeze import parse as _parse
    plate, dot = "quad(0.04, 0.01)", "(disc(0.004) |> move((0.06, 0, 0)))"
    ring = "(disc(0.02) ∖ disc(0.01))"
    polygon = lambda r: 24 * r * r * math.sin(math.tau / 48)          # noqa: E731  (a disc has 48 sides)
    ringed = polygon(0.02) - polygon(0.01)
    for name, text, want in (
            ("a quad and a disc", f"{plate} ∪ {dot}", 0.0004 + polygon(0.004)),
            ("a disc and a quad", f"{dot} ∪ {plate}", 0.0004 + polygon(0.004)),
            ("a ring and a disc", f"{ring} ∪ {dot}", ringed + polygon(0.004)),
            ("a disc in the hole of a ring", f"{ring} ∪ disc(0.004)", ringed + polygon(0.004))):
        Rnd.clear_scene()
        obj = Rnd.build(_parse(f"t = shape {{\n  part p = {text}\n}}"), {})[0][0]
        got = sum(f.area for f in obj.data.polygons)
        (PASS if abs(got - want) < 1e-3 * want else FAIL).append(f"planar CSG, {name}: area {got:.6g}, want {want:.6g}")


def test_loft_sheet_and_chart():
    # A loft of two OPEN Paths is an open sheet, a profile that cannot be lofted is a
    # refusal, and a mark on a loft sits ON the realized mesh (op-sem §3.4).
    from aitna.parser_postfreeze import parse as _parse
    from mathutils import Vector
    from mathutils.geometry import closest_point_on_tri

    def build(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        return {o.name: o for o in Rnd.build(_parse(src), {})[0]}

    def facts(o):
        me = o.data
        rims = [0] * len(me.edges)
        for p in me.polygons:
            for k in p.edge_keys:
                rims[me.edge_keys.index(k)] += 1
        return len(me.vertices), len(me.polygons), sum(1 for n in rims if n == 1)

    row = "catmull([(-0.5, 0, {z}), (0, 0.3, {z}), (0.5, 0, {z})])"
    for nm, a, b, want in (
            ("two catmulls", row.format(z=0), row.format(z=1), (42, 20, 42)),
            ("two segments", "segment((0, 0, 0), (1, 0, 0))",
             "segment((0, 0, 1), (1, 0, 1))", (4, 1, 4)),
            ("two 2-point polylines", "polyline([(0, 0, 0), (1, 0, 0)])",
             "polyline([(0, 0, 1), (1, 0, 1)])", (4, 1, 4))):
        try:
            got = facts(build(f"t = shape {{\n  part p = loft({a}, {b})\n}}")["p"])
        except Exception as exc:
            got = f"{type(exc).__name__}: {exc}"
        (PASS if got == want else FAIL).append(
            f"loft of {nm}: one open sheet" + ("" if got == want else f" — {got}, want {want}"))

    # closed loops stay a tube, and filled regions stay a capped solid
    for nm, a, b, want in (("circles", "circle(0.5)", "circle(0.3)", (96, 48, 96)),
                           ("discs", "disc(0.5)", "disc(0.3)", (96, 50, 0))):
        got = facts(build(f"t = shape {{\n  part p = loft({a}, {b} |> move((0, 0, 1)))\n}}")["p"])
        (PASS if got == want else FAIL).append(f"loft of two {nm}: {got}, want {want}")

    # three sections: ONE sheet, tube or solid, with no cap inside it; a list of two is
    # the pair; `ruled: true` has one band for each pair of sections
    d = lambda k: f"{k}(0.5), {k}(0.3) |> move((0, 0, 1)), {k}(0.4) |> move((0, 0, 2))"    # noqa: E731
    for nm, e, want in (
            ("three catmulls", "loft([%s, %s, %s])" % tuple(row.format(z=z) for z in (0, 1, 2)),
             (21 * 21, 20 * 20, 80)),
            ("three circles", f"loft([{d('circle')}])", (48 * 21, 48 * 20, 96)),
            ("three discs", f"loft([{d('disc')}])", (48 * 21, 48 * 20 + 2, 0)),
            ("three discs, ruled", f"loft([{d('disc')}], ruled: true)", (48 * 3, 48 * 2 + 2, 0)),
            ("a list of two discs", "loft([disc(0.5), disc(0.3) |> move((0, 0, 1))])", (96, 50, 0)),
            ("a square, a disc and a square",
             "loft([quad(1), disc(0.5) |> move((0, 0, 1)), quad(1) |> move((0, 0, 2))])",
             (96 * 21, 96 * 20 + 2, 0)),
            ("two squares that `round` makes circles",
             "loft(quad(1) |> round(0.5), quad(0.6) |> round(0.3) |> move((0, 0, 1)))", (240, 122, 0)),
            ("two squares with `round(0)`",
             "loft(quad(1) |> round(0), quad(0.6) |> round(0) |> move((0, 0, 1)))", (8, 6, 0)),
            ("a tube that ends in a point",
             "loft([circle(0.5), circle(0.3) |> move((0, 0, 1)), circle(0) |> move((0, 0, 2))])",
             (48 * 20 + 1, 48 * 20, 48))):
        o = build(f"t = shape {{\n  part p = {e}\n}}")["p"]
        got = facts(o)
        (PASS if got == want else FAIL).append(f"loft through {nm}: {got}, want {want}")
        if "discs" in nm:
            me = o.data
            me.calc_loop_triangles()
            vol = sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
                me.vertices[t.vertices[2]].co)) for t in me.loop_triangles)
            (PASS if vol > 0 else FAIL).append(f"loft through {nm}: faces outward")

    # `round(r)` of a flat region reaches every mesh (AF-90). 12 steps on a quarter arc:
    # the outline loses `r² (4 − 24 sin 7.5°)` of the area of the sharp one.
    cut = lambda r: r * r * (4 - 24 * math.sin(math.pi / 24))                       # noqa: E731
    face = "quad(1, 0.6) |> round(0.1)"
    for nm, e, want in (
            ("extrude", f"{face} |> extrude(0.2)", 0.2 * (0.6 - cut(0.1))),
            ("thicken", f"{face} |> thicken(0.2)", 0.2 * (0.6 - cut(0.1))),
            ("sweep", f"sweep({face}) along segment((0, 0, 0), (0, 0, 2))", 2 * (0.6 - cut(0.1))),
            ("hull", f"hull([{face}, {face} |> move((0, 0, 1))])", 0.6 - cut(0.1)),
            ("a boolean of regions", f"(({face}) ∖ quad(0.2)) |> extrude(1)", 0.56 - cut(0.1)),
            ("a mirrored turn", f"{face} |> scale((-2, 1, 1)) |> rotx(0.4) |> extrude(1)", None),
            ("a reflex corner", "polygon([(0, 0), (2, 0), (2, 1), (1, 1), (1, 2), (0, 2)]) "
             "|> round(0.2) |> extrude(1)", 3 - cut(0.2))):
        o = build(f"t = shape {{\n  part p = {e}\n}}")["p"]
        me = o.data
        me.calc_loop_triangles()
        vol = sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
            me.vertices[t.vertices[2]].co)) for t in me.loop_triangles) / 6
        want = 2 * (0.6 - cut(0.1)) if want is None else want
        (PASS if abs(vol - want) < 1e-5 and facts(o)[2] == 0 else FAIL).append(
            f"region round: {nm}" + f" — {vol}, want {want}")
    # `hull` (op-sem §3.6). A 48-gon has the area `24 r² sin 7.5°`.
    ring = lambda r: 24 * r * r * math.sin(math.pi / 24)                            # noqa: E731
    for nm, e, want in (
            ("two discs", "hull([disc(0.5), disc(0.5) |> move((0, 0, 1))])", ring(0.5)),
            ("two circles", "hull([circle(0.5), circle(0.5) |> move((0, 0, 1))])", ring(0.5)),
            ("a turn", "hull([disc(0.5), disc(0.5) |> move((0, 0, 1))]) |> rotate(0.7, (1, 2, 3))",
             ring(0.5)),
            ("points", "hull([(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1), (0.1, 0.1, 0.1)])", 1 / 6),
            ("a tent", "hull([quad(1), segment((0, 0, 1), (0, 0, 0.5))])", 1 / 3),
            ("a cut cube", "hull(cube(1) ∖ cyl(0.2, 3))", 1),
            ("edges", "hull(edges(cube(1)))", 1),
            ("a thin one", "hull([quad(1), quad(1) |> move((0, 0, 0.001))])", 1e-3),
            ("a slot", "hull([disc(0.3), disc(0.3) |> move((1, 0, 0))]) |> extrude(0.2)",
             0.2 * (ring(0.3) + 0.6)),
            ("a mirrored slot", "hull([disc(0.3), disc(0.3) |> move((1, 0, 0))]) "
             "|> scale((-1, 1, 1)) |> rotx(0.4) |> extrude(0.2)", 0.2 * (ring(0.3) + 0.6)),
            ("a slot in a vertical plane", "hull(disc(0.3) |> rotx(pi / 2), disc(0.3) "
             "|> rotx(pi / 2) |> move((1, 0, 0)), flat: true) |> extrude(0.2)",
             0.2 * (ring(0.3) + 0.6))):
        o = build(f"t = shape {{\n  part p = {e}\n}}")["p"]
        me = o.data
        me.calc_loop_triangles()
        vol = sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
            me.vertices[t.vertices[2]].co)) for t in me.loop_triangles) / 6
        (PASS if abs(vol - want) < 1e-5 and facts(o)[2] == 0 else FAIL).append(
            f"hull: {nm}" + f" — {vol}, want {want}")
    o = build("t = shape {\n  part p = hull([disc(0.3), disc(0.3) |> move((1, 0, 0))])\n}")["p"]
    (PASS if len(o.data.polygons) == 1 and o.data.polygons[0].normal.z > 0.999 else FAIL).append(
        "hull: a flat hull is one face, and its front is up")
    for pts, want in (("(0, 0, 0), (1, 0, 0), (0, 0, 1)", (0, 1, 0)),
                      ("(0, 0, 1), (1, 0, 0), (0, 0, 0)", (0, 1, 0)),
                      ("(0, 0, 0), (0, 1, 0), (0, 0, 1)", (1, 0, 0))):
        o = build(f"t = shape {{\n  part p = hull({pts}, flat: true)\n}}")["p"]
        n = tuple(o.data.polygons[0].normal)
        (PASS if max(abs(a - b) for a, b in zip(n, want)) < 1e-6 else FAIL).append(
            f"hull: the front of a vertical flat hull is {want} — {n}")
    # `.front` and `.back` belong to the sheet of a slab, and turn with it (op-sem §3.4).
    # The same table is in `tests/slab_sides.rs`.
    slab = "quad(1, 0.6) |> double_sided(front: a, back: b) |> thicken(0.05)"
    for nm, e, want in (
            ("flat", slab, (0, 0, 1)), ("rotx(pi/2)", slab + " |> rotx(pi/2)", (0, -1, 0)),
            ("rotx(-pi/2)", slab + " |> rotx(-pi/2)", (0, 1, 0)),
            ("rotx(3)", slab + " |> rotx(3)", (0, -math.sin(3), math.cos(3))),
            ("a negative thickness", slab.replace("0.05", "-0.05"), (0, 0, 1)),
            ("a reflection", slab + " |> scale((1, 1, -1))", (0, 0, -1)),
            ("a cut", f"(({slab}) ∖ cyl(0.1, 1)) |> rotx(pi)", (0, 0, -1))):
        for side, sign in (("front", 1), ("back", -1)):
            o = build(f"t = shape {{\n  part p = {e}\n  finish p.{side} with: "
                      f"material(base_colour: (1, 0, 0))\n}}")["p"]
            got = [p for p in o.data.polygons
                   if o.data.materials[p.material_index].name.startswith("p_finish")]
            (PASS if got and all(p.normal.dot(want) * sign > 0.999 for p in got)
             and sum(p.area for p in got) > 0.55 else FAIL).append(
                f"slab side: .{side}, {nm} — {[tuple(p.normal) for p in got][:2]}")
    # AF-93: collinear points in the outline of a 2-D boolean gave a triangle with no normal,
    # and `extrude` then moved a corner the wrong way. The volume is the area times the depth.
    for nm, e in (("a union", "disc(0.5) ∪ quad(1.3, 0.3)"),
                  ("a turned union", "(disc(0.5) ∪ quad(1.3, 0.3)) |> rotx(1) |> rotz(0.7)"),
                  ("a cross", "disc(0.5) ∪ quad(1.3, 0.3) ∪ quad(0.3, 1.3)"),
                  ("a union less a hole", "(disc(0.5) ∪ quad(1.3, 0.3)) ∖ disc(0.1)")):
        objs = build(f"t = shape {{\n  part f = {e}\n  part p = ({e}) |> extrude(0.1)\n}}")
        area = sum(p.area for p in objs["f"].data.polygons)
        me = objs["p"].data
        me.calc_loop_triangles()
        vol = sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
            me.vertices[t.vertices[2]].co)) for t in me.loop_triangles) / 6
        (PASS if abs(vol - 0.1 * area) < 1e-6 else FAIL).append(
            f"extrude of {nm} of regions: {vol}, want {0.1 * area}")

    # a face of a solid has no exact outline, so its `round` is no silent sharp face
    from aitna.bpy import geo as G
    try:
        Rz.realize(G.Bevel(0.1, G.Faces(G.Prim("box", {"min": (0, 0, 0), "max": (1, 1, 1)}),
                                       normal=(0, 0, 1)), segments=4))
        FAIL.append("region round: a face of a solid is refused")
    except ValueError as exc:
        (PASS if "E-CAP" in str(exc) else FAIL).append(
            f"region round: a face of a solid is refused — {exc}")

    # W-LOFT-CROSS: the wall of a list whose last section goes back through the others
    for nm, r, z, want in (("crosses itself", 0.5, 0.5, True), ("is clean", 0.3, 2, False)):
        src = ("t = shape {\n  part p = loft([disc(0.4), disc(0.4) |> move((0, 0, 1)), "
               f"disc(0.2) |> move((0, 0, 1.02)), disc({r}) |> move((0, 0, {z}))])\n}}")
        objs = build(src)
        Rnd.PROGRAM = _parse(src)
        got = "W-LOFT-CROSS" in {a["code"] for a in Rnd.geo_review(
            Rnd.main_shape(Rnd.PROGRAM), src, list(objs.values()), "standard")}
        (PASS if got == want else FAIL).append(f"loft: the review says that the wall {nm}")

    # a profile with nothing to loft: no part, and never a stand-in box
    from aitna.bpy import geo as G
    for nm, a, b, msg in (
            ("a Solid", G.Prim("box", {"min": (0, 0, 0), "max": (1, 1, 1)}),
             G.Prim("disc", {"r": 0.3}), "no outline"),
            ("a 2-point loop", G.Path([(0, 0, 0), (1, 0, 0), (0, 0, 0)]),
             G.Prim("disc", {"r": 0.3}), "fewer than 3 distinct points"),
            ("an open Path and a region", G.Path([(0, 0, 0), (1, 0, 0)]),
             G.Prim("disc", {"r": 0.3}), "topologically")):
        try:
            Rz.realize(G.Loft(a, b), G.Mat4())
            FAIL.append(f"loft of {nm}: built a shape instead of a refusal")
        except ValueError as exc:
            (PASS if msg in str(exc) else FAIL).append(f"loft of {nm} is refused: {msg}"
                                                       + ("" if msg in str(exc) else f" — {exc}"))

    # a mark cannot leave the mesh. Between the joints a twisted quad is realized as
    # two triangles, so the chart's bilinear point may stand off by |w|/4 at most,
    # where w = a0 − a1 + b1 − b0 is the twist of the quad.
    sheets = {
        "equal counts, unequal lengths": (
            "polyline([(0, 0, 0), (0.1, 0.3, 0), (1, 0, 0)])",
            "polyline([(0, 0, 1), (0.9, 0.3, 1), (1, 0, 1)])"),
        "2 pieces against 3": (
            "polyline([(0, 0, 0), (0.2, 0.4, 0), (1, 0.5, 0)])",
            "polyline([(0, 0, 1), (0.3, 0.5, 1), (0.6, 0.1, 1), (1, 0.5, 1)])"),
        "a line against an arc": ("segment((1, 0, 0), (-1, 0, 0))", "arc((0, 0, 1), 1, 0, 3)"),
    }
    for nm, (a, b) in sheets.items():
        marks = [(u, v) for u in (0.1, 0.25, 0.4, 0.6, 0.85) for v in (0.0, 0.5, 1.0)]
        src = f"t = shape {{\n  let r = loft({a}, {b})\n  part s = r\n" + "".join(
            f"  part m{i} = cube(0.01) |> move(r @ ({u}, {v}))\n"
            for i, (u, v) in enumerate(marks)) + "}"
        objs = build(src)
        me = objs["s"].data
        quads = [[me.vertices[i].co for i in p.vertices] for p in me.polygons
                 if len(p.vertices) == 4]
        me.calc_loop_triangles()
        tris = [[me.vertices[i].co for i in t.vertices] for t in me.loop_triangles]
        cen = {}
        for i, uv in enumerate(marks):
            vs = objs[f"m{i}"].data.vertices
            cen[uv] = sum((q.co for q in vs), Vector()) / len(vs)

        def pairing_error(c0, c1):
            # c0 on the edge a0→a1 of a quad at fraction f: c1 must sit at the SAME
            # fraction of the opposite edge b0→b1. Quads wind (a0, a1, b1, b0).
            best = float("inf")
            for a0, a1, b1, b0 in quads:
                e = a1 - a0
                f = min(1.0, max(0.0, (c0 - a0).dot(e) / e.dot(e)))
                best = min(best, max((c0 - a0 - f * e).length,
                                     (c1 - b0 - f * (b1 - b0)).length))
            return best
        pair = max(pairing_error(cen[u, 0.0], cen[u, 1.0]) for u, v in marks if v == 0.0)
        off = max(min((c - closest_point_on_tri(c, *t)).length for t in tris)
                  for c in cen.values())
        twist = max(((a0 - a1 + b1 - b0).length for a0, a1, b1, b0 in quads), default=0.0)
        good = pair < 1e-6 and off <= twist / 4 + 1e-6
        (PASS if good else FAIL).append(
            f"loft chart on the mesh, {nm}: pairing error {pair:.6f}, off the two-triangle "
            f"split of a twisted quad {off:.4f} (twist/4 = {twist / 4:.4f})")


def test_annulus_subsumed_by_csg():
    # The `annulus i o` primitive is redundant with `disc o ∖ disc i` under the
    # planar-CSG dispatch (DEFERRED: kept deliberately as the ergonomic, checker-
    # recommended profile form, NOT deleted). This pins the claim that the dispatch
    # SUBSUMES it: an extruded annulus and an extruded disc-minus-disc are the same
    # washer (equal volume, both have a through-hole). If this ever diverges, the
    # "annulus is just sugar" rationale is broken and the deferral must be revisited.
    import bmesh
    from aitna.parser_postfreeze import parse as _parse
    i, o, h = 0.15, 0.30, 0.20

    def washer(src):
        Rnd.clear_scene()
        obj = Rnd.build(_parse(f"t = shape {{ part p = {src} }}"), {})[0][0]
        bm = bmesh.new(); bm.from_mesh(obj.data)
        vol = bm.calc_volume(signed=False)
        nb_loops = sum(1 for e in bm.edges if len(e.link_faces) == 1)   # >0 ⇒ open? no:
        # a closed solid washer is watertight (0 boundary edges); the hole shows as
        # genus, not a boundary. Detect the hole via Euler characteristic V−E+F=2−2g.
        V, E, F = len(bm.verts), len(bm.edges), len(bm.faces)
        genus = (2 - (V - E + F)) // 2
        bm.free()
        return vol, genus
    try:
        v_prim, g_prim = washer(f"annulus({i}, {o}) |> extrude({h})")
        v_csg,  g_csg  = washer(f"(disc({o}) ∖ disc({i})) |> extrude({h})")
        import math as _m
        v_ideal = _m.pi * (o * o - i * i) * h
        vol_match = abs(v_prim - v_csg) / v_ideal < 0.02      # same washer to <2%
        ideal_ok = abs(v_prim - v_ideal) / v_ideal < 0.05     # both ≈ analytic washer
        holed = g_prim == 1 and g_csg == 1                    # genus-1 (a through-hole)
        if vol_match and ideal_ok and holed:
            PASS.append("annulus ≡ disc∖disc: dispatch subsumes the primitive (equal washer)")
        else:
            FAIL.append(f"annulus subsumption: v_prim={v_prim:.4f} v_csg={v_csg:.4f} "
                        f"ideal={v_ideal:.4f} genus=({g_prim},{g_csg})")
    except Exception as exc:
        FAIL.append(f"annulus subsumed by csg: raised {type(exc).__name__}: {exc}")


def test_realizer_ops():
    # The five ops the broadened fuzzer found had no realizer (checker-accepted, dropped
    # at build): shell / offset / hull / loft / section. Each must now BUILD non-empty
    # geometry with the right character.
    from aitna.parser_postfreeze import parse as _parse

    def build1(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse("t = shape { part p = " + src + " }"), {})
        return objs[0] if objs else None

    cases = {
        # shell hollows a closed solid → an inner skin, so MORE faces than the solid
        "shell":   ("cube(0.6) |> shell(0.06)", lambda o: len(o.data.polygons) > 6),
        # offset grows a solid → still a closed solid with volume
        "offset":  ("cube(0.5) |> offset(0.06)", lambda o: len(o.data.vertices) > 8),
        "offsetn": ("box((-0.3,-0.3,-0.3), (0.3,0.3,0.3)) |> offset(-0.05)",
                    lambda o: len(o.data.vertices) > 8),
        # hull of two separated spheres → one convex blob spanning both
        "hull":    ("hull(group([sphere(0.3), sphere(0.2) |> move((0.7,0,0))]))",
                    lambda o: o.dimensions.x > 0.9),
        # loft two rings at different Z → a skinned solid taller than either profile
        "loft":    ("loft(circle(0.35), circle(0.18) |> move((0,0,0.6)))",
                    lambda o: len(o.data.polygons) > 4 and o.dimensions.z > 0.4),
        # section of a sphere by z=0 → a flat (z≈const) disc surface
        "section": ("section(sphere(0.5), plane(normal:(0,0,1)))",
                    lambda o: len(o.data.polygons) >= 1
                    and (max(v.co.z for v in o.data.vertices)
                         - min(v.co.z for v in o.data.vertices)) < 1e-3),
    }
    fails = []
    for nm, (src, ok) in cases.items():
        try:
            o = build1(src)
            if o is None or len(o.data.vertices) == 0:
                fails.append(f"{nm}=EMPTY")
            elif not ok(o):
                fails.append(f"{nm}=badshape({len(o.data.vertices)}v/{len(o.data.polygons)}f)")
        except Exception as exc:
            fails.append(f"{nm}=raised {type(exc).__name__}")
    if fails:
        FAIL.append("realizer ops: " + ", ".join(fails))
    else:
        PASS.append("realizer ops: shell/offset/hull/loft/section all build")

    # a hull of two flat-faced prims must be a clean MANIFOLD — feeding the input faces
    # to convex_hull left them coincident with the hull faces (100+ over-manifold edges,
    # multiplied by any combinator around it). Built from verts only, it's watertight.
    import bmesh as _bm
    ho = build1("hull(group([cyl(0.47, 0.33), prism(5, 0.17, 0.5)]))")
    bmh = _bm.new(); bmh.from_mesh(ho.data)
    om = sum(1 for e in bmh.edges if len(e.link_faces) > 2)
    bd = sum(1 for e in bmh.edges if len(e.link_faces) < 2)
    bmh.free()
    (PASS if om == 0 and bd == 0 else FAIL).append(
        "hull is a clean manifold (no coincident-face soup)" if om == 0 and bd == 0
        else f"hull manifold: {om} over-manifold + {bd} boundary edges")

    # `@ center` of a FLAT/degenerate solid (a flat-folded `revolve`) must yield a valid
    # ORTHONORMAL frame, not a singular one — a zero-normal seat COLLAPSES anything
    # attached to it (the box below squashed to a line).
    Rnd.clear_scene()
    fn = parse('t = shape {\n  part p0 = quad(0.36, 0.73) |> revolve(5.79)\n  part p1 = box((-0.08, -0.08, -0.27), (0.1, 0.25, -0.11))\n  attach p1 to:(p0 @ center)\n}')
    fo = {o.name: o for o in Rnd.build(fn, {})[0]}.get("p1")
    fd = fo.dimensions if fo else None
    okc = fd is not None and min(fd.x, fd.y, fd.z) > 1e-3
    (PASS if okc else FAIL).append(
        "attach to @center of a flat solid keeps volume (no singular-frame collapse)"
        if okc else f"flat @center collapse: p1 dims={tuple(round(c,3) for c in fd) if fd else None}")

    # a near-coplanar NESTED boolean must be a clean manifold — the EXACT solver leaves
    # coplanar coincident faces (over-manifold junctions) on operand faces that share a
    # plane; _clean_coincident merges them (surface unchanged) so a benign build doesn't
    # read as coincident-face soup.
    bo = build1("((box((-0.27,-0.49,-0.06), (0.06,-0.13,0.35))) ∖ (prism(4, 0.49, 0.49))) ∖ "
                "((box((-0.19,-0.4,-0.26), (0.18,-0.09,0.01))) ∩ (cyl(0.47, 0.61)))")
    bmb = _bm.new(); bmb.from_mesh(bo.data)
    bom = sum(1 for e in bmb.edges if len(e.link_faces) > 2)
    bmb.free()
    (PASS if bom == 0 else FAIL).append(
        "near-coplanar boolean is a clean manifold (coincident faces merged)"
        if bom == 0 else f"boolean coincident-face soup: {bom} over-manifold edges")


def test_materials_finish():
    # End-to-end appearance: `finish <part> with:<material>` binds a backend material
    # onto each part by name (geometry IR untouched). Assert each part carries its own
    # material with the right flat colour + metallic, and that an emissive material
    # actually sets emission on the Principled node (the EEVEE/PBR path).
    from aitna.parser_postfreeze import parse as _parse
    src = """
matpart = shape {
  part hull = cube(1)
  part lamp = sphere(0.3) |> move((0, 0, 0.9))
  let steel: Material = material(base_colour: (0.55, 0.58, 0.62), metallic: 1, roughness: 0.3)
  let glow: Material = material(base_colour: (0.9, 0.4, 0.1), emission: (1, 0.4, 0.1), emission_strength: 5)
  finish hull with:steel
  finish lamp with:glow
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "matpart"
        objs, _ = Rnd.build(_parse(src), {})
        by = {o.name: o for o in objs}
        ok = True
        detail = []
        # hull = steel: grey-ish, metallic 1, NOT the default clay
        hm = by["hull"].data.materials[0]
        steel_ok = (hm.name != "aitna_clay" and hm.metallic > 0.9
                    and abs(hm.diffuse_color[0] - 0.55) < 0.05)
        # lamp = glow: distinct material, emission set on the Principled node
        lm = by["lamp"].data.materials[0]
        bsdf = next((n for n in lm.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
        em = bsdf.inputs.get("Emission Color") or bsdf.inputs.get("Emission") if bsdf else None
        emit_ok = bool(em) and em.default_value[0] > 0.5
        distinct = hm.name != lm.name
        ok = steel_ok and emit_ok and distinct
        if ok:
            PASS.append("materials: finish binds per-part material (flat colour + PBR emission)")
        else:
            FAIL.append(f"materials finish: steel={steel_ok} emit={emit_ok} distinct={distinct}")
    except Exception as exc:
        FAIL.append(f"materials finish: raised {type(exc).__name__}: {exc}")


def test_uv_chart():
    # `uv:chart` bakes the region's OWN surface parameterization onto its faces
    # (Phase 4 / plan step 3): a flat cap maps to the metric [0,1]² rectangle; a
    # cylinder wall wraps u a full turn with v scaled by circumference (square tiles,
    # seam-correct). Assert the `aitna_chart` UV layer exists on both painted parts
    # with the right coordinate ranges, and that a uv:box control does NOT bake it.
    from aitna.parser_postfreeze import parse as _parse
    src = """
uvpart = shape {
  part plate = box((-1, -1, -0.1), (1, 1, 0.1))
  part post = cyl(0.5, 2) |> move((3, 0, 1))
  part boxed = cyl(0.5, 2) |> move((6, 0, 1))
  let grid: Texture = texture(pattern: checker, scale: 6)
  finish (planar(normal: (0, 0, 1)) on plate) with:grid uv:chart
  finish (cylindrical(axis: (0, 0, 1)) on post) with:grid uv:chart
  finish (cylindrical(axis: (0, 0, 1)) on boxed) with:grid uv:box
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "uvpart"
        objs, _ = Rnd.build(_parse(src), {})
        by = {o.name: o for o in objs}

        def painted_uv_range(ob):
            uvl = ob.data.uv_layers.get("aitna_chart")
            if uvl is None:
                return None
            us, vs = [], []
            for p in ob.data.polygons:
                if p.material_index > 0:
                    for li in p.loop_indices:
                        u, v = uvl.data[li].uv
                        us.append(u); vs.append(v)
            return (min(us), max(us), min(vs), max(vs)) if us else None

        flat = painted_uv_range(by["plate"])
        wall = painted_uv_range(by["post"])
        # flat cap fills [0,1]² (whole face, one metric)
        flat_ok = flat is not None and flat[0] < 0.02 and flat[1] > 0.98 \
            and flat[2] < 0.02 and flat[3] > 0.98
        # cyl wall: u wraps ~[0,1]; v = height/circ = 2/(2π·0.5) = 0.637 (square tiles)
        import math as _m
        vmax_expect = 2.0 / (2.0 * _m.pi * 0.5)
        wall_ok = wall is not None and wall[0] < 0.05 and wall[1] > 0.95 \
            and abs(wall[3] - vmax_expect) < 0.03
        # uv:box control never bakes the chart layer
        box_ok = by["boxed"].data.uv_layers.get("aitna_chart") is None
        if flat_ok and wall_ok and box_ok:
            PASS.append("uv:chart bakes region chart UVs (flat [0,1]², wall wraps+square; "
                        "box control unbaked)")
        else:
            FAIL.append(f"uv:chart: flat_ok={flat_ok}({flat}) wall_ok={wall_ok}"
                        f"({wall}, v≈{vmax_expect:.3f}) box_ok={box_ok}")
    except Exception as exc:
        FAIL.append(f"uv:chart: raised {type(exc).__name__}: {exc}")


def test_faces_of_each_copy():
    # AF-235: the direction of a face selector on copies is that of each copy, and `planar`
    # names the outermost face of each part of each copy. Each side of the 1 × 2 × 3 block has
    # its own area, so an area names the side. The Rust twin is
    # `finish.rs::a_face_of_an_array_is_the_face_of_each_copy`.
    from aitna.parser_postfreeze import parse as _parse
    src = """
unit = shape {
  part body = cube((1, 2, 3))
  part cap = cube(0.5) |> move((0, 0, 2))
}
own = shape {
  part ring3 = radial(count: 3, radius: 5) of { unit() }
  finish (planar(normal: (1, 0, 0)) on ring3.body) with: material(base_colour: (1, 0, 0))
}
slider = shape {
  let route: Path = polyline([(0, 0, 0), (3, 0, 0), (3, 3, 0)])
  part cart = cube((1, 2, 3))
  joint go = travel cart to: route -> k = 0.3
}
copies = shape {
  let r = material(base_colour: (1, 0, 0))
  part rails = radial(count: 4, radius: 9) of { slider() }
  part turned = radial(count: 5, radius: 9) of { cube((1, 2, 3)) } |> rotz(20°)
  part stair = linear(count: 4, offset: (4, 0, 1)) of { cube((1, 2, 3)) }
  part bank = radial(count: 5, radius: 9) of { unit() }
  part one = unit() |> rotz(40°)
  part family = radial(count: 5, radius: 9) of { unit() }
  part inner = own() |> rotz(15°)
  part glued = group([cube(1), cube(1) |> move((3, 0, 1))])
  finish (planar(normal: (1, 0, 0)) on turned) with: r
  finish (planar(normal: (0, 0, 1)) on stair) with: r
  finish (planar(normal: (1, 0, 0)) on bank) with: r
  finish (planar(normal: (0, 1, 0)) on one.body) with: r
  finish (faces(family.body, normal: (0, 1, 0))) with: r
  finish (planar(normal: (0, 0, 1)) on glued) with: r
  finish (planar(normal: (1, 0, 0)) on rails.cart) with: r
  part halves = radial(count: 5, radius: 9) of { difference(cyl(1, 2), cube(4) |> move((-2, 0, 0))) }
  finish (faces(halves, normal: (1, 0, 0))) with: r
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "copies"
        by = {o.name: o for o in Rnd.build(_parse(src), {})[0]}

        def painted(name):
            me = by[name].data
            return round(sum(p.area for p in me.polygons
                             if me.materials[p.material_index].name != "aitna_clay"), 4)
        want = {"turned": 30.0, "stair": 8.0, "one__body": 3.0, "one__cap": 0.0, "glued": 1.0,
                **{f"bank__{i}__body": 6.0 for i in range(5)},
                **{f"bank__{i}__cap": 0.25 for i in range(5)},
                **{f"family__{i}__body": 3.0 for i in range(5)},
                **{f"rails__{i}__cart": 6.0 for i in range(4)},
                **{f"inner__ring3__{i}__body": 6.0 for i in range(3)}}
        bad = {k: painted(k) for k, v in want.items() if painted(k) != v}
        if abs(painted("halves") / (10 * math.pi) - 1) > 0.01:
            bad["halves"] = painted("halves")       # the whole curved wall of each copy (AF-311)
        if not bad:
            PASS.append("a face of an array is the face of each copy, in its own direction (AF-235)")
        else:
            FAIL.append(f"faces of each copy: {bad} of {want}")
    except Exception as exc:
        FAIL.append(f"faces of each copy: raised {type(exc).__name__}: {exc}")


def test_finish_lists_and_whole_charts():
    # AF-384: a list on a FACE of an array gives each copy its entry, on a plain array (one
    # mesh, stacked along the normal) and on a rigged one. AF-383: `uv:chart` on a whole box
    # takes the 2-D reading. AF-382: a face of a mirrored copy knows its outward side. The
    # Rust twin is `finish.rs::a_list_on_a_face_of_an_array_paints_each_copy`.
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import bake as BK
    src = """
unit = shape {
  part body = cube(1)
  part cap = cube(0.5) |> move((0, 0, 2))
}
lists = shape {
  let r = material(base_colour: (1, 0, 0))
  let g = material(base_colour: (0, 1, 0))
  let tiles: Texture = texture(pattern: checker, pitch: 0.1)
  part plain = linear(count: 5, offset: (0, 0, 2)) of { cube(1) }
  part bank = linear(count: 3, offset: (4, 0, 0)) of { unit() }
  part whole = cube(1) |> move((0, 4, 0))
  part twins = mirror(axis: x) of { cube(1) |> move((2, 8, 0)) }
  finish (planar(normal: (0, 0, 1)) on plain) with:[r, g]
  finish (planar(normal: (0, 0, 1)) on bank) with:[r, g]
  finish (planar(normal: (1, 0, 0)) on bank.body) with:[g, r]
  finish whole with:tiles uv:chart
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "lists"
        by = {o.name: o for o in Rnd.build(_parse(src), {})[0]}

        def areas(name):
            ob, out = by[name], {}
            for p in ob.data.polygons:
                m = ob.data.materials[p.material_index].name
                out[m] = out.get(m, 0.0) + p.area
            return {k: round(v, 5) for k, v in out.items()}
        clay, r, g = "aitna_clay", "r", "g"
        want = {"plain": {clay: 25.0, r: 3.0, g: 2.0},
                "bank__0__body": {clay: 4.0, r: 1.0, g: 1.0},
                "bank__1__body": {clay: 4.0, g: 1.0, r: 1.0},
                "bank__1__cap": {clay: 1.25, g: 0.25},
                "bank__2__cap": {clay: 1.25, r: 0.25}}
        bad = {k: areas(k) for k, v in want.items() if areas(k) != v}
        nodes = by["whole"].data.materials[0].node_tree.nodes
        tiled = [n for n in nodes if n.type == "TEX_IMAGE" and n.extension == "REPEAT"]
        me = by["twins"].data
        (co, tex), turned, inward = BK._positions(me), BK._turned(me), 0
        for p in me.polygons:
            vs = list(p.loop_indices)
            n = BK._face_normal(tex[vs[:3]], turned[p.index])
            # each copy is a cube, so the outward normal points away from its own centre
            own = [v for v in range(len(co)) if (co[v][0] > 0) == (co[vs[0]][0] > 0)]
            inward += float(n @ (tex[vs].mean(axis=0) - tex[own].mean(axis=0))) <= 0.0
        if not bad and tiled and not inward:
            PASS.append("a list on a face cycles per copy, and uv:chart reaches a whole box")
        else:
            FAIL.append(f"finish lists: {bad}, tiled {len(tiled)}, inward normals {inward}")
    except Exception as exc:
        FAIL.append(f"finish lists: raised {type(exc).__name__}: {exc}")


def test_finish_lists():
    # AF-396: `finish [a, b, …] with:` finishes each entry, and a list of materials cycles over
    # the entries. The program and the colours are those of the GLB test,
    # `realize_glb.rs::a_finish_list_paints_each_entry`.
    from aitna.parser_postfreeze import parse as _parse
    rust = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "rust",
                        "aitna-wasm", "tests", "realize_glb.rs")
    src = open(rust, encoding="utf-8").read().split('const FINISH_LISTS: &str = r#"')[1].split('"#')[0]
    want = {**dict(zip(("p0", "p1", "p2", "p3", "p4", "p5"), "abcabc")), "bank": "b", "one": "a",
            "solo": "b", "f0": "ac", "f1": "bc", "ka__cap": "a", "ka__body": "c", "kb__cap": "a",
            "kb__body": "c", "keys__0__cap": "a", "keys__1__cap": "a", "keys__2__cap": "a"}
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "m"
        by = {o.name: o for o in Rnd.build(_parse(src), {})[0]}

        def letters(ob):
            out = set()
            for i in {p.material_index for p in ob.data.polygons}:
                nodes = ob.data.materials[i].node_tree.nodes
                c = next(n for n in nodes if n.type == "BSDF_PRINCIPLED").inputs["Base Color"]
                c = list(c.default_value)[:3]
                out.add("-" if c[0] == c[1] else "abc"[c.index(max(c))])
            return "".join(sorted(out))
        bad = {k: letters(by[k]) for k, v in want.items() if letters(by[k]) != v}
        if bad:
            FAIL.append(f"a finish list paints each entry: {bad}")
        else:
            PASS.append("a finish list paints each entry, and materials cycle over the entries")
    except Exception as exc:
        FAIL.append(f"a finish list paints each entry: raised {type(exc).__name__}: {exc}")


def test_channel_texture():
    # Channel-valued textures (plan step 4a): a grayscale Texture drives roughness /
    # metallic over the chart, an optional range:(lo,hi) remaps its [0,1] output, and a
    # normal:texture wires a bump. Assert the Principled Roughness input is LINKED to a
    # MapRange (the remap), Metallic stays a scalar const, the Normal input is linked
    # (bump), and the driving textures read the aitna_chart UV (uv:chart composes).
    from aitna.parser_postfreeze import parse as _parse
    src = """
chanpart = shape {
  part plate = box((-1, -1, -0.1), (1, 1, 0.1))
  let worn: Material = material(base_colour: (0.55, 0.58, 0.62), metallic: 1, roughness: texture(pattern: noise, scale: 9, range: (0.3, 0.65)), normal: texture(pattern: noise, scale: 22))
  finish (planar(normal: (0, 0, 1)) on plate) with:worn uv:chart
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "chanpart"
        objs, _ = Rnd.build(_parse(src), {})
        # the worn material is the non-clay one on the plate
        mat = next((m for m in objs[0].data.materials
                    if m.use_nodes and m.name != "aitna_clay"), None)
        ok = False
        detail = "no worn material"
        if mat is not None:
            bsdf = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
            rough = bsdf.inputs.get("Roughness")
            metal = bsdf.inputs.get("Metallic")
            norm = bsdf.inputs.get("Normal")
            # roughness is a grayscale texture (RGB→BW) of the BAKED image of
            # Aitna's own field (`bake.py`); the image node records the recipe,
            # range:(lo,hi) included (`render.py::_tex_record`).
            import json as _json
            rough_tex = rough.is_linked and rough.links[0].from_node.type == "RGBTOBW"
            has_range = any(n.type == "TEX_IMAGE" and n.label == "aitna_bake"
                            and _json.loads(n.get("aitna_texture", "{}")).get("range")
                            == [0.3, 0.65]
                            for n in mat.node_tree.nodes)
            metal_scalar = not metal.is_linked and abs(metal.default_value - 1.0) < 1e-3
            normal_bump = norm.is_linked and norm.links[0].from_node.type == "BUMP"
            uv_chart = any(n.type == "UVMAP" and n.uv_map == "aitna_chart"
                           for n in mat.node_tree.nodes)
            ok = rough_tex and has_range and metal_scalar and normal_bump and uv_chart
            detail = (f"rough_tex={rough_tex} has_range={has_range} metal_scalar="
                      f"{metal_scalar} normal_bump={normal_bump} uv_chart={uv_chart}")
        if ok:
            PASS.append("channel textures: roughness←baked noise (range recorded), "
                        "metallic scalar, normal←bump, all on aitna_chart UVs")
        else:
            FAIL.append(f"channel textures: {detail}")
    except Exception as exc:
        FAIL.append(f"channel textures: raised {type(exc).__name__}: {exc}")


def test_pattern_nodes():
    # A procedural leaf is BAKED (composed-surface-appearance plan §10.2): each
    # pattern word reaches the BSDF as ONE image node, labelled `aitna_bake`, over
    # the `aitna_bake` UV map (the SOLID atlas, `uv:box`), with no native pattern
    # node. The node records the recipe in `material_equiv`'s schema
    # (`render.py::_tex_record`): its own kind, and `scale:` once (wave s/π).
    import json
    import math
    from aitna.parser_postfreeze import parse as _parse
    src = """
pats = shape {
  part p_checker = box((0, 0, 0), (1, 1, 0.1))
  part p_grid = box((2, 0, 0), (3, 1, 0.1))
  part p_dots = box((4, 0, 0), (5, 1, 0.1))
  part p_voro = box((6, 0, 0), (7, 1, 0.1))
  part p_wave = box((8, 0, 0), (9, 1, 0.1))
  finish p_checker with:texture(pattern: checker, scale: 8)
  finish p_grid with:texture(pattern: grid, scale: 8)
  finish p_dots with:texture(pattern: dots, scale: 8)
  finish p_voro with:texture(pattern: voronoi, scale: 8)
  finish p_wave with:texture(pattern: wave, scale: 8)
}
"""
    want = {"p_checker": "checker", "p_grid": "grid", "p_dots": "dots",
            "p_voro": "voronoi", "p_wave": "wave"}
    native = {"TEX_CHECKER", "TEX_BRICK", "TEX_VORONOI", "TEX_WAVE", "TEX_NOISE",
              "TEX_GRADIENT"}
    fails = []

    def baked(mat):
        return [n for n in mat.node_tree.nodes
                if n.type == "TEX_IMAGE" and n.label == "aitna_bake"]

    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "pats"
        objs, _ = Rnd.build(_parse(src), {})
        by_name = {o.name: o for o in objs}
        for pname, kind in want.items():
            mat = next((m for m in by_name[pname].data.materials
                        if m.use_nodes and m.name != "aitna_clay"), None)
            if mat is None:
                fails.append(f"{pname}: no material")
                continue
            nodes = mat.node_tree.nodes
            left = sorted({n.type for n in nodes} & native)
            if left:
                fails.append(f"{pname}: native pattern node(s) {left}")
            imgs = baked(mat)
            if len(imgs) != 1:
                fails.append(f"{pname}: {len(imgs)} baked image nodes (want 1)")
                continue
            rec = json.loads(imgs[0]["aitna_texture"])
            if rec.get("kind") != kind:
                fails.append(f"{pname}: record kind {rec.get('kind')} (want {kind})")
            expect = 8.0 / math.pi if kind == "wave" else 8.0
            if abs((rec.get("scale") or 0.0) - expect) > 1e-6:
                fails.append(f"{pname}: record scale {rec.get('scale')} (want {expect})")
            uv = imgs[0].inputs["Vector"].links[0].from_node
            if uv.type != "UVMAP" or uv.uv_map != "aitna_bake":
                fails.append(f"{pname}: the image does not read the aitna_bake UV map")

        # pitch: = METRIC grain — one shared material on two very differently
        # sized parts records 1/pitch, and both parts read ONE atlas of it.
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "grain"
        src2 = """
grain = shape {
  let mach: Material = material(base_colour: (0.6, 0.6, 0.62), metallic: 1, roughness: texture(pattern: noise, pitch: 0.01, range: (0.3, 0.5)))
  part big = box((0, 0, 0), (2, 2, 0.2))
  part small = box((3, 0, 0), (3.2, 0.2, 0.2))
  finish big with:mach
  finish small with:mach
}
"""
        objs2, _ = Rnd.build(_parse(src2), {})
        mats = {m.name: m for o in objs2 for m in o.data.materials
                if m.use_nodes and m.name != "aitna_clay"}
        if len(mats) != 1:
            fails.append(f"pitch: {len(mats)} materials (want one shared)")
        for m in mats.values():
            imgs = baked(m)
            rec = json.loads(imgs[0]["aitna_texture"]) if imgs else {}
            if rec.get("kind") != "noise" or abs((rec.get("scale") or 0) - 100.0) > 1e-6:
                fails.append(f"pitch: {m.name} record {rec} (want noise, scale 1/0.01=100)")
    except Exception as exc:
        fails.append(f"raised {type(exc).__name__}: {exc}")
    if fails:
        FAIL.append("pattern nodes: " + "; ".join(fails))
    else:
        PASS.append("pattern nodes: each pattern word is one baked image node that "
                    "records its kind and scale (wave s/π); no native pattern node")


def test_flush_decal():
    # A `finish` on an UN-raised charted mark = a flush painted decal (§3.9, plan
    # step 4b/A): the mark's analytic footprint alpha-masked onto the host face over
    # a per-mark `aitna_decal_*` UV, MixShader-ed over the host's base — zero geometry.
    # Assert: (1) the host face carries a MixShader material reading an aitna_decal UV;
    # (2) that UV is CENTRED on the mark (footprint verts straddle 0 in both axes);
    # (3) an emboss+finish on the SAME mark is orthogonal — it paints RELIEF faces, no
    # decal layer (the two consumers don't collide).
    from aitna.parser_postfreeze import parse as _parse
    src = """
decpart = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface flat_mark = (disc(0.3) on top) @ (50%, 50%)
  part post = cyl(0.4, 1) |> move((4, 0, 0.5))
  surface top2 = planar(normal: (0, 0, 1)) on post
  surface raised = (disc(0.15) on top2) @ (50%, 50%)
  finish flat_mark with:material(base_colour: (0.9, 0.2, 0.1))
  emboss raised depth:0.03
  finish raised with:material(base_colour: (0.1, 0.6, 0.9))
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "decpart"
        objs, _ = Rnd.build(_parse(src), {})
        by = {o.name: o for o in objs}
        slab = by["slab"]
        # (1)+(2) the slab's top face carries a decal material — a MixShader + a UVMap
        # onto an aitna_decal layer — and that layer is centred on the mark.
        dlayer = next((l.name for l in slab.data.uv_layers
                       if l.name.startswith("aitna_decal")), None)
        mats = [slab.data.materials[p.material_index] for p in slab.data.polygons
                if p.material_index < len(slab.data.materials)]
        has_mix = any(m and any(n.type == "MIX_SHADER" for n in m.node_tree.nodes)
                      and any(n.type == "UVMAP" and n.uv_map.startswith("aitna_decal")
                              for n in m.node_tree.nodes) for m in mats)
        centred = False
        if dlayer:
            us, vs = [], []
            for p in slab.data.polygons:
                for li in p.loop_indices:
                    u, v = slab.data.uv_layers[dlayer].data[li].uv
                    if abs(u) < 100 and abs(v) < 100:      # skip banished loops
                        us.append(u); vs.append(v)
            centred = us and min(us) < -0.1 < 0.1 < max(us) \
                and min(vs) < -0.1 < 0.1 < max(vs)
        # (3) emboss+finish on `raised` paints relief faces, NOT a decal (no decal layer)
        post = by["post"]
        no_decal_on_raised = not any(l.name.startswith("aitna_decal")
                                     for l in post.data.uv_layers)
        if has_mix and dlayer and centred and no_decal_on_raised:
            PASS.append("flush decal: un-raised mark → centred aitna_decal MixShader over "
                        "base; emboss+finish stays relief (orthogonal)")
        else:
            FAIL.append(f"flush decal: has_mix={has_mix} layer={dlayer} centred={centred} "
                        f"emboss_no_decal={no_decal_on_raised}")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"flush decal: raised {type(exc).__name__}: {exc}")


def test_inline_image_decal():
    # An `image:` texture can be an INLINE base64 data URI (a self-contained .aitna) as
    # well as an external path — `_load_image` decodes the data URI to a temp file and
    # loads it. Assert an inline-image decal builds a material carrying a TEX_IMAGE node
    # (the picture actually decoded + wired), not a dropped/None texture.
    from aitna.parser_postfreeze import parse as _parse
    px = ("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0k"
          "AAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC")   # 2×2 PNG
    src = ("""imgpart = shape {
      part slab = box((-1,-1,-0.1), (1,1,0.1))
      surface top = planar(normal:(0,0,1)) on slab
      surface badge = disc(0.4) on top @ center
      finish slab with:(material(base_colour:(0.2,0.4,0.5)))
      finish badge with:(texture(image:\"""" + px + "\"))\n    }")
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "imgpart"
        objs, _ = Rnd.build(_parse(src), {})
        slab = next(o for o in objs if o.name == "slab")
        has_img = any(m and any(n.type == "TEX_IMAGE" for n in m.node_tree.nodes)
                      for m in slab.data.materials if m)
        if has_img:
            PASS.append("inline base64 image decal: data URI decoded → TEX_IMAGE node built")
        else:
            FAIL.append("inline base64 image decal: no TEX_IMAGE node (data URI not decoded)")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"inline image decal: raised {type(exc).__name__}: {exc}")


def test_one_image_two_decodes():
    # One image file used at a COLOUR slot (base_colour, sRGB decode) and at a SCALAR
    # slot (roughness, linear decode) in one material must load as TWO datablocks,
    # each with its own colorspace. A datablock owns `colorspace_settings`, so the
    # old path-keyed `check_existing=True` load gave both leaves ONE datablock, and
    # the colorspace depended on which slot the traversal reached last (the
    # texture-sort plan, step 0; RESEARCH, the image-on-scalar decode defect).
    from aitna.parser_postfreeze import parse as _parse
    px = ("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0k"
          "AAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC")   # 2×2 PNG
    for order in (("base_colour", "roughness"), ("roughness", "base_colour")):
        chans = ", ".join(f"{k}: texture(image: grain)" for k in order)
        src = ("let grain = \"" + px + "\"\n"
               "twodecode = shape {\n"
               "  part slab = box((-1, -1, -0.1), (1, 1, 0.1))\n"
               f"  finish slab with:material({chans})\n"
               "}\n")
        try:
            Rnd.clear_scene()
            Rnd.BASE_DIR = None
            Rnd.MAIN_SHAPE = "twodecode"
            objs, _ = Rnd.build(_parse(src), {})
            slab = next(o for o in objs if o.name == "slab")
            spaces = sorted({n.image.colorspace_settings.name
                             for m in slab.data.materials if m
                             for n in m.node_tree.nodes
                             if n.type == "TEX_IMAGE" and n.image is not None})
            if spaces == ["Non-Color", "sRGB"]:
                PASS.append(f"one image, two decodes ({' then '.join(order)}): "
                            f"sRGB and Non-Color datablocks")
            else:
                FAIL.append(f"one image, two decodes ({' then '.join(order)}): "
                            f"colorspaces {spaces}, want ['Non-Color', 'sRGB']")
        except Exception as exc:
            import traceback; traceback.print_exc()
            FAIL.append(f"one image, two decodes: raised {type(exc).__name__}: {exc}")


def test_mix_tree_nodes():
    # A composed texture (`mix`, texture-sort plan step 1) builds one Mix node per
    # `mix`: data type RGBA, blend MIX, no clamp, labelled `aitna_tex_mix`, with
    # its Factor driven by RGBToBW of the mask (the luminance L, R3). Base colour
    # reads the Mix colour directly; roughness reads RGBToBW of the root (the slot
    # law). A constant argument is an RGB node. The mask is an IMAGE: a tree
    # that holds a procedural leaf is baked whole (`bake.py`), and only an
    # image-only tree keeps the node graph this test reads.
    from aitna.parser_postfreeze import parse as _parse
    src = """
mixpart = shape {
  let wear: Texture = texture(image: \"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC\")
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  finish slab with:material(base_colour: mix((0.55, 0.57, 0.6), (0.45, 0.2, 0.1), mask: wear), roughness: mix(0.2, 0.8, mask: wear))
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "mixpart"
        objs, _ = Rnd.build(_parse(src), {})
        slab = next(o for o in objs if o.name == "slab")
        mat = next((m for m in slab.data.materials
                    if m and m.use_nodes and m.name != "aitna_clay"), None)
        if mat is None:
            FAIL.append("mix tree nodes: no material on the slab")
            return
        nodes = mat.node_tree.nodes
        mixes = [n for n in nodes if n.bl_idname == "ShaderNodeMix"
                 and n.label == "aitna_tex_mix"]
        shape_ok = len(mixes) == 2 and all(
            n.data_type == "RGBA" and n.blend_type == "MIX"
            and not n.clamp_factor and not n.clamp_result for n in mixes)
        factor_ok = all(n.inputs["Factor"].is_linked
                        and n.inputs["Factor"].links[0].from_node.type == "RGBTOBW"
                        for n in mixes)
        bsdf = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
        bc = bsdf.inputs["Base Color"]
        base_ok = (bc.is_linked and bc.links[0].from_node.bl_idname == "ShaderNodeMix"
                   and bc.links[0].from_node.label == "aitna_tex_mix")
        rough = bsdf.inputs["Roughness"]
        rough_ok = (rough.is_linked and rough.links[0].from_node.type == "RGBTOBW"
                    and rough.links[0].from_node.inputs["Color"].links[0].from_node
                    .label == "aitna_tex_mix")
        const_ok = sum(1 for n in nodes if n.type == "RGB") == 4
        if shape_ok and factor_ok and base_ok and rough_ok and const_ok:
            PASS.append("mix tree nodes: Mix(RGBA, MIX, no clamp) with Factor ← RGBToBW, "
                        "base colour ← Mix, roughness ← RGBToBW(Mix)")
        else:
            FAIL.append(f"mix tree nodes: shape={shape_ok} factor={factor_ok} "
                        f"base={base_ok} rough={rough_ok} const={const_ok} "
                        f"({len(mixes)} labelled Mix nodes)")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"mix tree nodes: raised {type(exc).__name__}: {exc}")


def test_ring_tree_nodes():
    # The step-2 operations (texture-sort plan §2.0): each builds one node,
    # labelled `aitna_tex_<op>` (`render.py::_tex_op_socket`). `smoothstep` is a
    # Map Range in SMOOTHSTEP mode over [lo, hi] fed by RGBToBW; `clamp` is a
    # Clamp node in MINMAX mode fed by RGBToBW; `*`, `+` are Vector Math
    # MULTIPLY and ADD; `remap` is Vector Math MULTIPLY_ADD with (hi − lo, lo).
    # The field is an IMAGE: a tree with a procedural leaf is baked whole.
    from aitna.parser_postfreeze import parse as _parse
    src = """
ringpart = shape {
  let n: Texture = texture(image: \"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC\")
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  finish slab with:material(base_colour: mix((0.75, 0.05, 0.04), (0.5, 0.52, 0.55), mask: smoothstep(n, 0.45, 0.55)), roughness: 0.2 + 0.5 * n, metallic: clamp(remap(n, -0.5, 1.5), 0, 1))
}
"""
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "ringpart"
        objs, _ = Rnd.build(_parse(src), {})
        slab = next(o for o in objs if o.name == "slab")
        mat = next((m for m in slab.data.materials
                    if m and m.use_nodes and m.name != "aitna_clay"), None)
        if mat is None:
            FAIL.append("ring tree nodes: no material on the slab")
            return
        nodes = mat.node_tree.nodes
        by = {n.label: n for n in nodes if n.label.startswith("aitna_tex_")}
        ss, cl, rm = by.get("aitna_tex_smoothstep"), by.get("aitna_tex_clamp"), by.get("aitna_tex_remap")
        mul, add = by.get("aitna_tex_mul"), by.get("aitna_tex_add")
        ss_ok = (ss is not None and ss.bl_idname == "ShaderNodeMapRange"
                 and ss.interpolation_type == "SMOOTHSTEP"
                 and abs(ss.inputs["From Min"].default_value - 0.45) < 1e-6
                 and abs(ss.inputs["From Max"].default_value - 0.55) < 1e-6
                 and ss.inputs["Value"].links[0].from_node.type == "RGBTOBW")
        cl_ok = (cl is not None and cl.bl_idname == "ShaderNodeClamp"
                 and cl.clamp_type == "MINMAX"
                 and cl.inputs["Value"].links[0].from_node.type == "RGBTOBW")
        rm_ok = (rm is not None and rm.operation == "MULTIPLY_ADD"
                 and abs(rm.inputs[1].default_value[0] - 2.0) < 1e-6
                 and abs(rm.inputs[2].default_value[0] + 0.5) < 1e-6)
        ring_ok = (mul is not None and mul.operation == "MULTIPLY"
                   and add is not None and add.operation == "ADD")
        mix = by.get("aitna_tex_mix")
        mask_ok = (mix is not None and mix.inputs["Factor"].links[0].from_node
                   .inputs["Color"].links[0].from_node.name == ss.name)
        if ss_ok and cl_ok and rm_ok and ring_ok and mask_ok:
            PASS.append("ring tree nodes: smoothstep = MapRange(SMOOTHSTEP) ← RGBToBW, "
                        "clamp = Clamp(MINMAX), remap = MULTIPLY_ADD, * and + = Vector Math")
        else:
            FAIL.append(f"ring tree nodes: smoothstep={ss_ok} clamp={cl_ok} remap={rm_ok} "
                        f"ring={ring_ok} mask={mask_ok} (labels {sorted(by)})")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"ring tree nodes: raised {type(exc).__name__}: {exc}")


def test_uv_projection_modes():
    # `uv:generated` and `uv:triplanar` on an IMAGE material: generated samples the
    # image FLAT, triplanar samples BOX with a blend, box samples FLAT through the
    # coordinate of the side that the face is on (`_project_by_face`). A
    # procedural material keeps one `box` material in every mode (it samples one 3-D
    # field), which `_projection_mode` encodes and `finish.rs::projection_mode` mirrors.
    from aitna.parser_postfreeze import parse as _parse
    px = ("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0k"
          "AAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC")   # 2×2 PNG
    src = ("uvm = shape {\n"
           "  let paint: Material = material(base_colour: texture(image: \"" + px + "\"))\n"
           "  part a = box((0, 0, 0), (0.1, 0.1, 0.1))\n"
           "  part b = box((0.2, 0, 0), (0.3, 0.1, 0.1))\n"
           "  part c = box((0.4, 0, 0), (0.5, 0.1, 0.1))\n"
           "  finish a with:paint uv:box\n"
           "  finish b with:paint uv:generated\n"
           "  finish c with:paint uv:triplanar\n"
           "}\n")
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "uvm"
        objs, _ = Rnd.build(_parse(src), {})
        got = {}
        for o in objs:
            for m in o.data.materials:
                for n in (m.node_tree.nodes if m else []):
                    if n.type == "TEX_IMAGE":
                        by_face = n.inputs["Vector"].links[0].from_node.type == "COMBXYZ"
                        got[o.name] = (n.projection, round(n.projection_blend, 3), by_face)
        want = {"a": ("FLAT", 0.0, True), "b": ("FLAT", 0.0, False),
                "c": ("BOX", round(Rnd.TRIPLANAR_BLEND, 3), False)}
        if all(got.get(k) == v for k, v in want.items()):
            PASS.append("uv projection modes: box by face, generated FLAT, triplanar blended BOX")
        else:
            FAIL.append(f"uv projection modes: got {got}, want {want}")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"uv projection modes: raised {type(exc).__name__}: {exc}")


def test_missing_texture_marker():
    # A texture whose image FAILS to load (missing file / unreadable bytes) must render the
    # loud magenta 'missing texture' checker — NOT a silent flat colour someone could mistake
    # for the intended look. Assert the material carries a TEX_CHECKER whose Color1 is magenta.
    # A file that Blender opens but cannot decode (this source file) counts too (AF-142).
    for spec in ("nope/does_not_exist.png", os.path.abspath(__file__)):
        _check_missing_texture_marker(spec)


def _check_missing_texture_marker(spec):
    from aitna.parser_postfreeze import parse as _parse
    src = """
misstex = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  finish (planar(normal: (0, 0, 1)) on slab) with:texture(image: "%s")
}
""" % spec
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "misstex"
        objs, _ = Rnd.build(_parse(src), {})
        slab = next(o for o in objs if o.name == "slab")

        def is_magenta(n):
            try:
                c = n.inputs["Color1"].default_value
                return c[0] > 0.9 and c[1] < 0.1 and c[2] > 0.9
            except Exception:
                return False
        loud = any(m and any(n.type == "TEX_CHECKER" and is_magenta(n)
                             for n in m.node_tree.nodes)
                   for m in slab.data.materials if m)
        if loud:
            PASS.append(f"missing texture ({os.path.basename(spec)}) → loud magenta checker marker")
        else:
            FAIL.append(f"missing texture ({os.path.basename(spec)}): no magenta checker marker built")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"missing texture marker: raised {type(exc).__name__}: {exc}")


def test_distributed_marks():
    # LAYOUT-first distribution (§4): a `grid/linear/ring/radial … on <face> of/of { profile }`
    # combinator hosts a `disc`/`quad` profile → N charted marks — the SAME machinery that
    # mounts parts on a surface — placing the mark at N chart positions: `emboss` → N reliefs,
    # `finish` → N flush decals (§3.9). `of { i -> … }` varies size per index; a ring orients.
    from aitna.parser_postfreeze import parse as _parse
    try:
        # distributed EMBOSS: a grid of studs — the raised region must SPAN the grid, not sit
        # as one centred bump (proves the anchors distributed, via real relief geometry).
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "dm_e"
        objs, _ = Rnd.build(_parse("""
dm_e = shape {
  part slab = box((-1, -1, -0.12), (1, 1, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface studs = grid(rows: 2, cols: 3, gap: 0.55) on top of { disc(0.1) }
  emboss studs depth:0.05
}
"""), {})
        slab = next(o for o in objs if o.name == "slab")
        raised = [v.co for v in slab.data.vertices if v.co.z > 0.12 + 0.02]
        xs = [c.x for c in raised]
        emboss_ok = bool(raised) and (max(xs) - min(xs)) > 0.6   # 3 cols spread, not 1 disc

        # distributed DECAL: flat host → per-pixel object-space path (a TEX_COORD node feeds
        # the mask); it must build without a UV layer and without smearing.
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "dm_d"
        objs, _ = Rnd.build(_parse("""
dm_d = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface row = linear(count: 4, gap: 0.4) on top of { disc(0.12) }
  finish slab with:material(base_colour: (0.2, 0.4, 0.5))
  finish row with:material(base_colour: (0.9, 0.2, 0.1))
}
"""), {})
        slab = next(o for o in objs if o.name == "slab")
        decal_ok = any(m and any(n.type == "TEX_COORD" for n in m.node_tree.nodes)
                       for m in slab.data.materials if m)

        # per-index SIZE (§9 step 2): `of { i -> disc (r0 + k*i) }` — the emboss caps must
        # span a RANGE of radii, not one uniform size (proves variants flow to the footprints).
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "dm_v"
        objs, _ = Rnd.build(_parse("""
dm_v = shape {
  part slab = box((-1.4, -0.4, -0.12), (1.4, 0.4, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface pips = linear(count: 4, gap: 0.6) on top of { i: index -> disc(0.06 + 0.05 * i) }
  emboss pips depth:0.05
}
"""), {})
        slab = next(o for o in objs if o.name == "slab")
        raised = [v.co for v in slab.data.vertices if v.co.z > 0.12 + 0.02]
        # group raised verts into per-cap columns by x-band and measure each cap's y-extent
        import math as _m
        caps = {}
        for c in raised:
            caps.setdefault(round(c.x / 0.6), []).append(c.y)
        widths = sorted((max(ys) - min(ys)) for ys in caps.values() if len(ys) > 2)
        vary_ok = len(widths) >= 3 and (widths[-1] - widths[0]) > 0.06   # radii genuinely differ

        # ring θ ORIENTATION (§9 step 3): a `quad` distributed on a `ring` turns to face
        # outward — the embossed quad at φ≈0 is wider in y than a chart-axis-aligned one.
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "dm_r"
        objs, _ = Rnd.build(_parse("""
dm_r = shape {
  part disc0 = cyl(1.2, 0.16)
  surface top = planar(normal: (0, 0, 1)) on disc0
  surface tabs = ring(count: 8, radius: 0.7) on top of { quad(0.34, 0.1) }
  emboss tabs depth:0.05
}
"""), {})
        disc0 = next(o for o in objs if o.name == "disc0")
        raised = [v.co for v in disc0.data.vertices if v.co.z > 0.08 + 0.02]
        # the tab near +x (φ≈0): rotated so its LONG axis (0.34) points radially (+x), its
        # y-spread there is the SHORT side (~0.10). Axis-aligned it would be the long 0.34.
        near_x = [c for c in raised if c.x > 0.4 and abs(c.y) < 0.25]
        yspread = (max(c.y for c in near_x) - min(c.y for c in near_x)) if near_x else 0.0
        theta_ok = bool(near_x) and yspread < 0.22    # short side faced tangentially, not 0.34

        # CYLINDER-WALL host (§4): a distributed mark CONFORMS to a curved wall — the emboss
        # must lift each stud along the LOCAL radial normal (push the wall radius OUT past the
        # base), not along a single world axis. (The plan claims relief distributes on cyl
        # walls; the flat cases above never exercise the conforming lift.)
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "dm_c"
        objs, _ = Rnd.build(_parse("""
dm_c = shape {
  part drum = cyl(0.6, 1.4)
  surface wall = cylindrical(axis: (0, 0, 1)) on drum
  surface studs = grid(rows: 2, cols: 8, spread: (0.2, 0.4)) on wall of { quad(0.12, 0.12) }
  emboss studs depth:0.04
}
"""), {})
        drum = next(o for o in objs if o.name == "drum")
        rr = [_m.hypot(v.co.x, v.co.y) for v in drum.data.vertices]
        # bare wall sits at r≈0.6; embossed studs push OUT to ≈0.64, and around the WHOLE
        # circumference (both +x and −x studs raised → conformed, not one flat slab)
        proud = [c for c in drum.data.vertices if _m.hypot(c.co.x, c.co.y) > 0.61]
        cyl_ok = bool(proud) and max(rr) > 0.62 and any(c.co.x < -0.3 for c in proud) \
            and any(c.co.x > 0.3 for c in proud)

        if emboss_ok and decal_ok and vary_ok and theta_ok and cyl_ok:
            PASS.append("distributed marks (§4): grid emboss spans the field + linear decal "
                        "paints per-pixel + per-index size varies + ring θ orients + a cyl-wall "
                        "field conforms (radial lift around the whole circumference)")
        else:
            FAIL.append(f"distributed marks: emboss_ok={emboss_ok} decal_ok={decal_ok} "
                        f"vary_ok={vary_ok} theta_ok={theta_ok} cyl_ok={cyl_ok}")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"distributed marks: raised {type(exc).__name__}: {exc}")


def test_distribution_of_list_cycle():
    # `<layout> … of [a, b, …]` cycles the entries over the frames (the SAME law as
    # material cycles / scatter kits): the mounted thing's KIND varies per copy, so a
    # distribution can alternate mark profiles OR seat sub-shapes. list<N repeats.
    from aitna.parser_postfreeze import parse as _parse
    import math as _m
    try:
        # (a) MARK cycle: `of [disc, quad]` embossed — BOTH footprints must appear (a
        # round cap AND a square cap), proving the kind alternated, not one kind reused.
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "cyc_m"
        objs, _ = Rnd.build(_parse("""
cyc_m = shape {
  part slab = box((-1.6, -0.5, -0.12), (1.6, 0.5, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface marks = linear(count: 4, gap: 0.7) on top of [disc(0.14), quad(0.24, 0.24)]
  emboss marks depth:0.05
}
"""), {})
        slab = next(o for o in objs if o.name == "slab")
        raised = [v.co for v in slab.data.vertices if v.co.z > 0.12 + 0.02]
        # split raised caps into columns by x, then classify each by its aspect: a disc
        # cap is round (x-extent ≈ y-extent), a quad cap is a wider square (0.24 side).
        caps = {}
        for c in raised:
            caps.setdefault(round(c.x / 0.7), []).append(c)
        yspans = sorted((max(p.y for p in ps) - min(p.y for p in ps))
                        for ps in caps.values() if len(ps) > 2)
        # disc r=0.14 → y-span ≈ 0.28; quad side 0.24 → y-span ≈ 0.24; but the two kinds
        # must produce DISTINCT footprints AND both be present (≥4 caps over the field).
        mark_ok = len(caps) >= 4 and len(yspans) >= 4

        # (b) SEAT cycle: `of [bolt, nut]` — 6 frames → 6 parts, alternating radius; the
        # part names carry the source sub-shape, and radii cycle bolt(0.05)/nut(0.12).
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "cyc_s"
        objs, _ = Rnd.build(_parse("""
bolt = shape {
  part b = cyl(0.05, 0.2)
}

nut = shape {
  part n = cyl(0.12, 0.05)
}

cyc_s = shape {
  part board = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on board
  part studs = grid(rows: 2, cols: 3, gap: 0.5) on top of [bolt, nut]
}
"""), {})
        studs = [o for o in objs if o.name.startswith("studs")]
        radii = sorted(round((max(v.co.x for v in o.data.vertices)
                              - min(v.co.x for v in o.data.vertices)) / 2, 3)
                       for o in studs if len(o.data.vertices))
        # 6 stud parts, three of each radius (bolt idx 0,2,4 · nut idx 1,3,5)
        seat_ok = len(studs) == 6 and radii.count(0.05) == 3 and radii.count(0.12) == 3

        # (c) list SHORTER than the frame count REPEATS (3 frames, 2 entries → a,b,a)
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "cyc_r"
        objs, _ = Rnd.build(_parse("""
bolt = shape {
  part b = cyl(0.05, 0.2)
}

nut = shape {
  part n = cyl(0.12, 0.05)
}

cyc_r = shape {
  part board = box((-1, -0.4, -0.1), (1, 0.4, 0.1))
  surface top = planar(normal: (0, 0, 1)) on board
  part studs = linear(count: 3, gap: 0.5) on top of [bolt, nut]
}
"""), {})
        studs = [o for o in objs if o.name.startswith("studs")]
        rad3 = [round((max(v.co.x for v in o.data.vertices)
                       - min(v.co.x for v in o.data.vertices)) / 2, 3)
                for o in sorted(studs, key=lambda o: o.name) if len(o.data.vertices)]
        repeat_ok = len(rad3) == 3 and rad3[0] == rad3[2] == 0.05 and rad3[1] == 0.12

        # (d) RIGGED cycle: `of [flap, spin]` of two DIFFERENT jointed sub-shapes — the
        # rig carries per copy (namespaced), so 4 frames → 4 joints alternating the two
        # kinds. Proves rigged instancing rides the cycle for free (via `_stamp_frames`).
        from aitna.bpy.evaluator import eval_rig
        prog = _parse("""
flap = shape {
  part panel = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  joint swing = hinge panel to:(0, 0, 0) -> a: angle in 0..1.2
}

spin = shape {
  part rotor = cyl(0.08, 0.04)
  joint whirl = hinge rotor to:(0, 0, 0) -> s: angle in 0..6.28
  animate s loop
}

rack = shape {
  part board = box((-1, -0.3, -0.05), (1, 0.3, 0.05))
  surface top = planar(normal: (0, 0, 1)) on board
  part units = linear(count: 4, gap: 0.5) on top of [flap, spin]
}
""")
        rack = next(n for n in prog if getattr(n, "name", None) == "rack")
        joints, _ = eval_rig(rack, {}, program=prog, base_dir=".")
        # each copy namespaces its source joint: flap→swing, spin→whirl. The names must
        # alternate over 4 frames (the two sub-shapes cycled). (`spin` stores internally
        # as a cyclic `hinge`, so the joint KIND is a poor discriminator — use the name.)
        jsrc = [j["name"].split("__")[-1] for j in joints]
        rig_ok = len(joints) == 4 and jsrc == ["swing", "whirl", "swing", "whirl"]

        # (e) FLUSH DECAL on an UN-raised of-list mark: `finish marks with:tex` must route
        # through the distributed-mark decal path (per-anchor footprint + TEX_COORD mask),
        # NOT paint the whole face. Regression guard: `_mark_expr` (evaluator) must see the
        # `of [list]` form like the checker's `_charted_binding` does — else the finish
        # falls back to a whole-face material with no decal record.
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "cyc_d"
        objs, _ = Rnd.build(_parse("""
cyc_d = shape {
  part slab = box((-1.6, -0.5, -0.1), (1.6, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface marks = linear(count: 4, gap: 0.7) on top of [disc(0.14), quad(0.24, 0.24)]
  finish slab with:material(base_colour: (0.2, 0.4, 0.5))
  finish marks with:material(base_colour: (0.9, 0.2, 0.1))
}
"""), {})
        slab = next(o for o in objs if o.name == "slab")
        decal_ok = any(m and any(nd.type == "TEX_COORD" for nd in m.node_tree.nodes)
                       for m in slab.data.materials if m)

        # (f) `place (frames) of [a, b]` — the generic FrameSet stamper cycles too (same
        # `_stamp` family). Regression guard: `place … of [list]` used to type-check but
        # the evaluator DROPPED the part ("needs an `of {...}` block"); it must now build
        # 4 alternating-radius copies like the layout combinators.
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "cyc_p"
        objs, _ = Rnd.build(_parse("""
bolt = shape {
  part b = cyl(0.05, 0.2)
}

nut = shape {
  part n = cyl(0.12, 0.05)
}

cyc_p = shape {
  part studs = place(ring(count: 4, radius: 0.5)) of [bolt, nut]
}
"""), {})
        studs = [o for o in objs if o.name.startswith("studs")]
        pr = sorted(round((max(v.co.x for v in o.data.vertices)
                           - min(v.co.x for v in o.data.vertices)) / 2, 3)
                    for o in studs if len(o.data.vertices))
        place_ok = len(studs) == 4 and pr.count(0.05) == 2 and pr.count(0.12) == 2

        if mark_ok and seat_ok and repeat_ok and rig_ok and decal_ok and place_ok:
            PASS.append("distribution `of [list]` cycle (§4): mixed-kind marks alternate "
                        "disc/quad footprints + seat sub-shapes cycle bolt/nut + a short "
                        "list repeats over a longer frame count (a,b,a) + rigged sub-shapes "
                        "cycle (joints carried & namespaced per copy) + a flush `finish` "
                        "decals the of-list mark per-anchor (not the whole face) + `place "
                        "(frames) of [a,b]` cycles the stamped body")
        else:
            FAIL.append(f"of-list cycle: mark_ok={mark_ok} seat_ok={seat_ok} "
                        f"repeat_ok={repeat_ok} rig_ok={rig_ok} decal_ok={decal_ok} "
                        f"place_ok={place_ok} jsrc={jsrc}")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"of-list cycle: raised {type(exc).__name__}: {exc}")


def test_surface_offset():
    # offset of an OPEN surface keeps it a SHEET (the solid SDF path would slab it):
    # a flat region grows its outline in-plane (2-D contour), a curved ribbon shifts
    # along its normals (parallel surface). Regression — a planar/curved surface used
    # to inflate into a slab via the solid SDF offset.
    import bmesh
    from aitna.parser_postfreeze import parse as _parse

    def stats(o):
        bm = bmesh.new(); bm.from_mesh(o.data)
        bnd = sum(1 for e in bm.edges if len(e.link_faces) == 1)
        bm.free()
        vs = o.data.vertices
        n = len(vs) or 1
        c = tuple(sum(v.co[k] for v in vs) / n for k in range(3))
        return bnd, len(o.data.polygons), tuple(o.dimensions), c

    def build1(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse("t = shape { part p = " + src + " }"), {})
        return objs[0] if objs else None

    fails = []
    # 1) flat disc → CONTOUR offset: outline grows ~2d wider, stays an OPEN flat sheet
    try:
        _, _, bdim, _ = stats(build1("disc(0.5)"))
        gb, _, gdim, _ = stats(build1("disc(0.5) |> offset(0.12)"))
        if not (gb > 0 and gdim[0] > bdim[0] + 0.15 and gdim[2] < 1e-3):
            fails.append(f"flat-contour: open={gb>0} dx {bdim[0]:.2f}->{gdim[0]:.2f} z={gdim[2]:.3f}")
    except Exception as exc:
        fails.append(f"flat-contour raised {type(exc).__name__}: {exc}")

    # 2) curved ribbon → PARALLEL surface: the sheet shifts along its normals, stays
    #    OPEN with ~the same face count (a slab would close it and ~double the faces).
    try:
        rail = "along (catmull([(0,0,0),(0,0.3,0.5),(0,0,1.0)]))"
        prof = "sweep(polyline([(-0.4,0,0),(0.4,0,0)])) "
        rb, rf, _, rc = stats(build1(prof + rail))
        ob, of, _, oc = stats(build1("(" + prof + rail + ") |> offset(0.12)"))
        shift = sum((oc[k] - rc[k]) ** 2 for k in range(3)) ** 0.5
        if not (rb > 0 and ob > 0 and abs(of - rf) <= max(2, rf * 0.2) and shift > 0.04):
            fails.append(f"ribbon-parallel: open={ob>0} f {rf}->{of} shift={shift:.3f}")
    except Exception as exc:
        fails.append(f"ribbon-parallel raised {type(exc).__name__}: {exc}")

    # 3) a `segment` profile must sweep to an OPEN ribbon (like polyline [a,b]) — not a
    #    closed 2-vert strip that slabs under offset (the checker accepts it, so realize
    #    must agree). Guard the drift fix.
    try:
        rail = "along (catmull([(0,0,0),(0,0.3,0.5),(0,0,1.0)]))"
        sb, sf, _, _ = stats(build1("sweep(segment((-0.4,0,0), (0.4,0,0))) " + rail))
        ob, of, _, _ = stats(build1("(sweep(segment((-0.4,0,0), (0.4,0,0))) " + rail
                                    + ") |> offset(0.1)"))
        if not (sb > 0 and ob > 0 and abs(of - sf) <= max(2, sf * 0.2)):
            fails.append(f"segment-ribbon: open={sb>0} offset-open={ob>0} f {sf}->{of}")
    except Exception as exc:
        fails.append(f"segment-ribbon raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("surface offset: " + "; ".join(fails))
    else:
        PASS.append("surface offset: flat→contour grow, curved/segment ribbon→parallel shift (stay open sheets)")


def test_precise_face_finish():
    # Precise per-face/per-region finishing (the materials fast-follow): a side/region
    # finish must paint ONLY its faces (its own material slot), not the whole part —
    # exercised on the hard shapes (cube face, cylinder wall, cone slope, sphere,
    # boolean provenance, double_sided side).
    from aitna.parser_postfreeze import parse as _parse

    def slots_used(o):                       # distinct material indices actually on faces
        return {p.material_index for p in o.data.polygons}

    def mat_of(o, idx):
        return o.data.materials[idx]

    def build(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return {o.name: o for o in objs}

    fails = []

    # 1) cube TOP face only — exactly one extra slot, painted on a minority of faces
    #    (the +Z faces), the rest staying clay.
    try:
        b = build("""
t = shape {
  part box = cube(1)
  let red: Material = material(base_colour: (0.8, 0.1, 0.1))
  finish (planar(normal: (0, 0, 1)) on box) with:red
}
""")
        o = b["box"]
        nz = sum(1 for p in o.data.polygons if p.normal.z > 0.5)
        painted = sum(1 for p in o.data.polygons
                      if mat_of(o, p.material_index).name != "aitna_clay")
        if not (len(slots_used(o)) == 2 and painted == nz and 0 < painted < len(o.data.polygons)):
            fails.append(f"cube-top: slots={len(slots_used(o))} painted={painted}/{len(o.data.polygons)} topfaces={nz}")
    except Exception as exc:
        fails.append(f"cube-top raised {type(exc).__name__}: {exc}")

    # 2) cylinder WALL (cylindrical) — paints the round lateral faces, leaves the two
    #    flat caps clay.
    try:
        b = build("""
t = shape {
  part can = cyl(0.4, 1.2)
  let steel: Material = material(base_colour: (0.6, 0.6, 0.65), metallic: 1)
  finish (cylindrical(axis: (0, 0, 1)) on can) with:steel
}
""")
        o = b["can"]
        caps = [p for p in o.data.polygons if abs(p.normal.normalized().z) > 0.8]
        wall = [p for p in o.data.polygons if abs(p.normal.normalized().z) <= 0.8]
        cap_clay = all(mat_of(o, p.material_index).name == "aitna_clay" for p in caps)
        wall_steel = wall and all(mat_of(o, p.material_index).name != "aitna_clay" for p in wall)
        if not (cap_clay and wall_steel):
            fails.append(f"cyl-wall: cap_clay={cap_clay} wall_steel={bool(wall_steel)}")
    except Exception as exc:
        fails.append(f"cyl-wall raised {type(exc).__name__}: {exc}")

    # 3) cone SLOPE (conical) vs its base cap — slope painted, base clay.
    try:
        b = build("""
t = shape {
  part horn = cone(0.5, 1)
  let gold: Material = material(base_colour: (0.9, 0.7, 0.2), metallic: 1)
  finish (conical(axis: (0, 0, 1)) on horn) with:gold
}
""")
        o = b["horn"]
        base = [p for p in o.data.polygons if p.normal.normalized().z < -0.8]
        slope = [p for p in o.data.polygons if p.normal.normalized().z >= -0.8]
        base_clay = all(mat_of(o, p.material_index).name == "aitna_clay" for p in base)
        slope_gold = slope and any(mat_of(o, p.material_index).name != "aitna_clay" for p in slope)
        if not (base_clay and slope_gold):
            fails.append(f"cone-slope: base_clay={base_clay} slope_gold={bool(slope_gold)}")
    except Exception as exc:
        fails.append(f"cone-slope raised {type(exc).__name__}: {exc}")

    # 4) boolean PROVENANCE — `faces from peg` paints the faces the union shares with
    #    the operand `peg`, in whichever part absorbed it.
    try:
        b = build("""
t = shape {
  let peg: Solid = cyl(0.18, 1.4)
  part body = cube(1) ∪ peg
  let neon: Material = material(base_colour: (0.1, 0.9, 0.9), emission: (0.1, 0.9, 0.9))
  finish (faces from peg) with:neon
}
""")
        o = b["body"]
        painted = sum(1 for p in o.data.polygons
                      if mat_of(o, p.material_index).name != "aitna_clay")
        if not (len(slots_used(o)) == 2 and 0 < painted < len(o.data.polygons)):
            fails.append(f"provenance: slots={len(slots_used(o))} painted={painted}/{len(o.data.polygons)}")
    except Exception as exc:
        fails.append(f"provenance raised {type(exc).__name__}: {exc}")

    # 4b) swept-tube WALL (tubular) — a finite PIPE (open rail) has two flat end caps:
    #     the curved wall is painted, the caps stay clay (the finish selector honoured,
    #     not a whole-part fallback).
    try:
        b = build("""
t = shape {
  part pipe = sweep(disc(0.2)) along polyline([(0, 0, 0), (0, 0, 0.5), (0, 0, 1)])
  let brass: Material = material(base_colour: (0.8, 0.6, 0.2), metallic: 1)
  finish (tubular on pipe) with:brass
}
""")
        o = b["pipe"]
        caps = [p for p in o.data.polygons if abs(p.normal.normalized().z) > 0.8]
        wall = [p for p in o.data.polygons if abs(p.normal.normalized().z) <= 0.8]
        cap_clay = all(mat_of(o, p.material_index).name == "aitna_clay" for p in caps)
        wall_brass = bool(wall) and all(
            mat_of(o, p.material_index).name != "aitna_clay" for p in wall)
        if not (caps and cap_clay and wall_brass):
            fails.append(f"tube-wall: caps={len(caps)} cap_clay={cap_clay} "
                         f"wall_brass={wall_brass}")
    except Exception as exc:
        fails.append(f"tube-wall raised {type(exc).__name__}: {exc}")

    # 5) specificity — `finish part` then `finish region` → region wins on its faces,
    #    the rest keep the part material (neither is clay).
    try:
        b = build("""
t = shape {
  part slab = cube(1)
  let grey: Material = material(base_colour: (0.5, 0.5, 0.5))
  let red: Material = material(base_colour: (0.8, 0.1, 0.1))
  finish slab with:grey
  finish (planar(normal: (0, 0, 1)) on slab) with:red
}
""")
        o = b["slab"]
        names = {mat_of(o, p.material_index).name for p in o.data.polygons}
        top_red = [p for p in o.data.polygons if p.normal.z > 0.5]
        red_on_top = all(mat_of(o, p.material_index).diffuse_color[0] > 0.7 for p in top_red)
        no_clay = "aitna_clay" not in names
        if not (red_on_top and no_clay and len(names) == 2):
            fails.append(f"specificity: red_on_top={red_on_top} no_clay={no_clay} names={len(names)}")
    except Exception as exc:
        fails.append(f"specificity raised {type(exc).__name__}: {exc}")

    # 6) provenance NARROWED by normal — `faces from plate normal:(0,0,1)` paints ONLY
    #    the base plate's TOP face (an additive panel's seam floor), NOT its sides. The
    #    un-narrowed `faces from plate` would paint the sides too, so every painted face
    #    must face +Z. (The `normal:` binds to the operand in the grammar; the resolver
    #    peels it and the realizer intersects provenance ∩ +Z.)
    try:
        b = build("""
t = shape {
  let plate: Solid = cube((0.5, 0.56, 0.06))
  part deck = plate |> panel(depth: 0.045, rows: 4, cols: 6, gap: 0.045)
  let glass: Material = material(base_colour: (0.05, 0.08, 0.3))
  let steel: Material = material(base_colour: (0.9, 0.92, 0.95), metallic: 0.1)
  finish deck with:glass
  finish (faces from plate(normal: (0, 0, 1))) with:steel
}
""")
        o = b["deck"]
        steel_polys = [p for p in o.data.polygons
                       if abs(mat_of(o, p.material_index).diffuse_color[0] - 0.9) < 0.05]
        all_up = steel_polys and all(p.normal.normalized().z > 0.9 for p in steel_polys)
        if not all_up:
            zs = sorted({round(p.normal.normalized().z, 1) for p in steel_polys})
            fails.append(f"prov-narrow: steel_faces={len(steel_polys)} normals_z={zs} (want all ≈ +1)")
    except Exception as exc:
        fails.append(f"prov-narrow raised {type(exc).__name__}: {exc}")

    # 7) FRAME-CORRECT planar on a ROTATED host — `planar on box normal:(0,0,1)` names
    #    the host's LOCAL top face; on a cube tilted 90° about X that face now faces world
    #    ±Y, and a world-face at +Z is a DIFFERENT (side) face. The finish must follow the
    #    host frame (paint the tilted ex-top, chart-derived — the SAME plane a `planar`
    #    MOUNT seats on), NOT grab the world-+Z side face. This is the mount/finish frame
    #    fix: before it, finish matched the authored normal against world normals directly
    #    and painted the wrong face on any rotated/scaled host.
    try:
        b = build("""
t = shape {
  part box = cube(1) |> rotx(pi / 2)
  let red: Material = material(base_colour: (0.8, 0.1, 0.1))
  finish (planar(normal: (0, 0, 1)) on box) with:red
}
""")
        o = b["box"]
        painted = [p for p in o.data.polygons
                   if mat_of(o, p.material_index).name != "aitna_clay"]
        # painted at all, a minority, and every painted face is HORIZONTAL-normal (the
        # tilted ex-top) — never the world-vertical (+Z) side face the old bug would hit.
        n_painted = len(painted)
        horiz = painted and all(abs(p.normal.normalized().z) < 0.3 for p in painted)
        no_worldtop = not any(p.normal.normalized().z > 0.7 and
                              mat_of(o, p.material_index).name != "aitna_clay"
                              for p in o.data.polygons)
        if not (0 < n_painted < len(o.data.polygons) and horiz and no_worldtop):
            zs = sorted({round(p.normal.normalized().z, 1) for p in painted})
            fails.append(f"rotated-planar: painted={n_painted}/{len(o.data.polygons)} "
                         f"horiz={bool(horiz)} no_worldtop={no_worldtop} painted_z={zs} "
                         f"(want a horizontal-normal face, none at +Z)")
    except Exception as exc:
        fails.append(f"rotated-planar raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("precise face finish: " + "; ".join(fails))
    else:
        PASS.append("precise face finish: planar/cylindrical/conical/tubular/provenance/prov-narrow/specificity/rotated-planar all paint exact faces")


def test_selector_synth():
    # Phase 1 keystone (agent-plans/completed/2026-07-07-face-selection-and-paint.md): the selector SYNTHESIZER +
    # minimal add_finish template + the reparameterization-STABILITY property that the
    # whole "by meaning" design exists for. Generate-and-test: a world hit point on a
    # provenance face → a `faces from <op>` selector; author it; rebuild and assert it
    # paints; PERTURB a param, rebuild, assert the SAME selector text still paints.
    import aitna.bpy.synth as SY
    from aitna.parser_postfreeze import parse as _parse
    import mathutils

    SRC = """synthbox = shape {
      param h: distance in 1.0..1.8 = 1.4
      let peg: Solid = cyl(0.18, h)
      part body = cube(1) ∪ peg
      let neon: Material = material(base_colour: (0.1, 0.9, 0.9), emission: (0.1, 0.9, 0.9))
    }"""
    # a point on the PEG wall where it protrudes above the cube (cube top = +0.5; the
    # cyl of radius 0.18, height h≥1.0 pokes out past ±0.5) — a genuine provenance face.
    HIT = (0.18, 0.0, 0.62)

    def build(src, params):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "synthbox"
        objs, _ = Rnd.build(_parse(src), params)
        return {o.name: o for o in objs}

    def painted_at(o, point):
        # material name of the polygon nearest `point` on `o` ('aitna_clay' = unpainted)
        ok, _l, _n, fi = o.closest_point_on_mesh(mathutils.Vector(point))
        if not ok or fi < 0:
            return None
        return o.data.materials[o.data.polygons[fi].material_index].name

    fails = []
    try:
        sd = next(n for n in _parse(SRC) if n.__class__.__name__ == "ShapeDef")
        cands = SY.synthesize(sd, {}, "body", HIT, program=_parse(SRC))
        prov = [c for c in cands if c["kind"] == "provenance"]
        # a provenance selector reading `peg` must be offered, and every candidate must
        # actually cover the hit (generate-and-test guarantees it) — narrowest first.
        if not prov:
            fails.append(f"no provenance candidate synthesized (got {[c['text'] for c in cands]})")
        elif "peg" not in prov[0]["text"]:
            fails.append(f"top candidate not peg-provenance: {cands[0]['text']}")
        elif cands != sorted(cands, key=lambda c: (c["faces"], c["family"])):
            fails.append(f"candidates not ranked narrowest-first: {[(c['text'],c['faces']) for c in cands]}")
        else:
            sel = prov[0]["text"]
            # author it, then verify it paints the hit at the ORIGINAL param…
            src2 = SY.add_finish(SRC, sel, "neon")
            m0 = painted_at(build(src2, {})["body"], HIT)
            # …and STILL paints it after perturbing h (geometry changes, selector holds).
            m1 = painted_at(build(src2, {"h": 1.7})["body"], HIT)
            if m0 is None or m0 == "aitna_clay":
                fails.append(f"selector '{sel}' did not paint the hit at h=1.4 (mat={m0})")
            elif m1 is None or m1 == "aitna_clay":
                fails.append(f"selector '{sel}' NOT stable — unpainted after h→1.7 (mat={m1})")
    except Exception as exc:
        import traceback; traceback.print_exc()
        fails.append(f"raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("selector synth: " + "; ".join(fails))
    else:
        PASS.append("selector synth: provenance selector synthesized, ranked, authored, "
                    "and reparameterization-stable (same text paints across a param change)")


def test_synth_tris():
    # The face-paint FRONTEND highlight (Phase 2) needs the face SET geometry, not just a
    # count: each candidate carries `tris` = world-space (dof-0) triangle verts of the faces
    # it would paint. The realized part is identity-transform, so these are in the same baked
    # space the IDE's GLB geometry uses — the overlay lands on the picked faces with NO
    # face-index mapping across the export's triangulation. Assert every candidate's tris are
    # well-formed (multiple of 9 floats, non-empty) and consistent with its `faces` count.
    import aitna.bpy.synth as SY
    from aitna.parser_postfreeze import parse as _parse

    SRC = """
synthbox = shape {
  param h: distance in 1..1.8 = 1.4
  let peg: Solid = cyl(0.18, h)
  part body = cube(1) ∪ peg
}
"""
    HIT = (0.18, 0.0, 0.62)   # the protruding peg wall (a provenance face)

    fails = []
    try:
        sd = next(n for n in _parse(SRC) if n.__class__.__name__ == "ShapeDef")
        cands = SY.synthesize(sd, {}, "body", HIT, program=_parse(SRC))
        if not cands:
            fails.append("no candidates synthesized")
        for c in cands:
            tris = c.get("tris")
            if not isinstance(tris, list) or not tris:
                fails.append(f"{c['kind']} candidate carries no tris")
                continue
            if len(tris) % 9 != 0:
                fails.append(f"{c['kind']} tris len {len(tris)} not a multiple of 9 (xyz*3)")
            ntri = len(tris) // 9
            # a fan-triangulated face set of F faces yields >= F triangles; and the
            # advertised `faces` count must be > 0 wherever tris exist
            if c["faces"] <= 0:
                fails.append(f"{c['kind']} has tris but faces={c['faces']}")
            if ntri < c["faces"]:
                fails.append(f"{c['kind']} {ntri} tris < {c['faces']} faces (under-triangulated)")
        # the isolable/unnamed peg case must also carry tris (built from _hit_prov idxs)
        iso = [c for c in cands if c["kind"] == "isolable"]
        for c in iso:
            if not c.get("tris"):
                fails.append("isolable candidate carries no tris")
    except Exception as exc:
        import traceback; traceback.print_exc()
        fails.append(f"raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("synth tris: " + "; ".join(fails))
    else:
        PASS.append("synth tris: every candidate carries well-formed world-space face "
                    "geometry (multiple-of-9, ≥ faces triangles) for the highlight overlay")


def test_selector_synth_tiers():
    # The synthesizer's candidate TIERS + the cardinality rule: a curved wall gets the
    # native `cylindrical`/`conical`/`spherical` selector (never `planar`, which names a
    # FLAT face); a flat prim face gets `planar` (exactly one face); a click where the
    # normal names TWO disjoint coplanar faces gets NO `planar` (ambiguous) — only a family.
    import aitna.bpy.synth as SY
    from aitna.parser_postfreeze import parse as _parse

    def synth(src, part, pt):
        prog = _parse(src)
        sd = next(n for n in prog if n.__class__.__name__ == "ShapeDef")
        return SY.synthesize(sd, {}, part, pt, program=prog)

    def kinds(cs):
        return {c["kind"] for c in cs}

    fails = []
    try:
        # cylinder WALL → cylindrical present, planar absent (facet-cone ≠ flat face)
        cw = synth('c = shape {\n  part can = cyl(0.4, 1.2)\n}', "can", (0.4, 0.0, 0.2))
        if "cylindrical" not in kinds(cw) or "planar" in kinds(cw):
            fails.append(f"cyl wall: {[(c['kind'], c['text']) for c in cw]}")
        # cone SLOPE → conical present, planar absent
        cs = synth('c = shape {\n  part horn = cone(0.5, 1)\n}', "horn", (0.32, 0.0, 0.1))
        if "conical" not in kinds(cs) or "planar" in kinds(cs):
            fails.append(f"cone slope: {[(c['kind'], c['text']) for c in cs]}")
        # flat cube face → planar present, exactly one face
        cf = synth('c = shape {\n  part b = cube(1)\n}', "b", (0.5, 0.0, 0.0))
        planar = [c for c in cf if c["kind"] == "planar"]
        if not planar or planar[0]["faces"] != 1:
            fails.append(f"cube face: {[(c['kind'], c['faces'], c['text']) for c in cf]}")
        # thin slab → a `side` (.front/.back) candidate is offered
        sl = synth('s = shape {\n  part panel = box((-0.5, -0.4, -0.02), (0.5, 0.4, 0.02))\n}',
                   "panel", (0.0, 0.0, 0.02))
        if "side" not in kinds(sl):
            fails.append(f"slab side: {[(c['kind'], c['text']) for c in sl]}")
        # two disjoint coplanar tabs → planar dropped (cardinality); a family remains
        tw = synth('s = shape {\n  part twins = (cube(0.3) |> move((-0.5, 0, 0))) ∪ (cube(0.3) |> move((0.5, 0, 0)))\n}', "twins", (-0.5, 0.0, 0.15))
        if "planar" in kinds(tw) or not any(c["family"] for c in tw):
            fails.append(f"ambiguous tabs: {[(c['kind'], c['family'], c['text']) for c in tw]}")
    except Exception as exc:
        import traceback; traceback.print_exc()
        fails.append(f"raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("selector synth tiers: " + "; ".join(fails))
    else:
        PASS.append("selector synth tiers: curved-wall/flat/slab-side candidates + the "
                    "cardinality rule (planar = one flat face, never a facet-cone or a "
                    "disjoint pair)")


def test_naming_path():
    # The isolable-if-named NAMING PATH end-to-end (edit.py insertion seam): an UNNAMED
    # inline operand offers no `faces from …`, so the synthesizer can't name that face.
    # `name_operand` hoists the operand to a `let` (extract_to_let: span splice + checker
    # gate), and re-synthesizing the SAME hit now yields a provenance selector — which
    # add_finish authors, and which paints stably across a param change. Proves the seam
    # turns an un-nameable face into a named, reparameterization-stable finish.
    import aitna.bpy.synth as SY
    from aitna.parser_postfreeze import parse as _parse
    from aitna import ast as A
    import mathutils

    SRC = """namingbox = shape {
      param h: distance in 1.0..1.8 = 1.4
      part body = cube(1) ∪ (cyl(0.18, h))
      let neon: Material = material(base_colour: (0.1, 0.9, 0.9), emission: (0.1, 0.9, 0.9))
    }"""
    HIT = (0.18, 0.0, 0.62)   # the inline cyl wall where it protrudes past the cube top

    def build(src, params):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "namingbox"
        objs, _ = Rnd.build(_parse(src), params)
        return {o.name: o for o in objs}

    def painted_at(o, point):
        ok, _l, _n, fi = o.closest_point_on_mesh(mathutils.Vector(point))
        if not ok or fi < 0:
            return None
        return o.data.materials[o.data.polygons[fi].material_index].name

    fails = []
    try:
        prog = _parse(SRC)
        sd = next(n for n in prog if isinstance(n, A.ShapeDef))
        # BEFORE naming: the cyl is inline/unnamed → NO `faces from …` provenance exists,
        # but the REVERSE PROVENANCE-ID lookup identifies the exact operand and offers an
        # ISOLABLE-IF-NAMED candidate carrying its source span (no AST hand-parsing here —
        # the synthesizer read it off the hit face's stamped id).
        c0 = SY.synthesize(sd, {}, "body", HIT, program=prog)
        if any(c["kind"] == "provenance" for c in c0):
            fails.append(f"unexpected provenance before naming: {[c['text'] for c in c0]}")
        iso = [c for c in c0 if c["kind"] == "isolable"]
        if not iso:
            fails.append(f"no isolable-if-named candidate for the unnamed cyl: {c0}")
            span = None
        else:
            span = iso[0]["span"]

        # NAME IT via the span the reverse lookup handed us: hoist to `let peg = cyl 0.18 h`.
        src2 = SY.name_operand(SRC, span, "peg")
        if "let peg" not in src2 or "∪ (peg)" not in src2:
            fails.append(f"name_operand did not hoist cleanly:\n{src2}")

        # AFTER naming: re-synthesize the same hit → provenance `faces from peg` is offered.
        prog2 = _parse(src2)
        sd2 = next(n for n in prog2 if isinstance(n, A.ShapeDef))
        c1 = SY.synthesize(sd2, {}, "body", HIT, program=prog2)
        prov = [c for c in c1 if c["kind"] == "provenance" and "peg" in c["text"]]
        if not prov:
            fails.append(f"no `faces from peg` after naming: {[c['text'] for c in c1]}")
        else:
            src3 = SY.add_finish(src2, prov[0]["text"], "neon")
            m0 = painted_at(build(src3, {})["body"], HIT)
            m1 = painted_at(build(src3, {"h": 1.7})["body"], HIT)   # stability across h
            if m0 is None or m0 == "aitna_clay":
                fails.append(f"named selector '{prov[0]['text']}' did not paint (mat={m0})")
            elif m1 is None or m1 == "aitna_clay":
                fails.append(f"named selector not stable — unpainted after h→1.7 (mat={m1})")
    except Exception as exc:
        import traceback; traceback.print_exc()
        fails.append(f"raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("naming path: " + "; ".join(fails))
    else:
        PASS.append("naming path: unnamed operand hoisted via edit.py → `faces from peg` "
                    "synthesized, authored, and reparameterization-stable")


def test_provenance_substrate():
    # The per-face PROVENANCE-ID substrate (realize stamps `aitna_prov`): (a) a boolean
    # cut's wall faces carry the CUTTER's source id, cube faces the host's — ground truth,
    # not proximity; (b) forward `faces from X` resolves by id; (c) reverse `_hit_prov`
    # maps a hit on a NAMED operand back to its name (no isolable offered).
    import aitna.bpy.synth as SY
    from aitna.parser_postfreeze import parse as _parse
    from aitna import ast as A
    from aitna.bpy import evaluator as E, geo as G, realize as R

    SRC = """
provbox = shape {
  let bore: Solid = cyl(0.2, 3) |> move((0.3, 0, 0))
  part body = cube(1) ∖ bore
}
"""
    fails = []
    try:
        prog = _parse(SRC)
        sd = next(n for n in prog if isinstance(n, A.ShapeDef))
        parts, _j, _o = E.eval_assembly(sd, {}, prog, None)
        body = dict(parts)["body"]
        tbl = G.prov_table(body)

        Rnd.clear_scene(); Rnd.BASE_DIR = None
        obj = R.realize(body, G.Mat4())
        a = obj.data.attributes.get(R.PROV_ATTR)
        if a is None or a.domain != "FACE":
            fails.append("no aitna_prov FACE layer after realize")
        else:
            # (a) the curved bore wall (radius ~0.2 about the moved axis, ⟂ Z) is the cutter
            import math
            def span_txt(sp):
                l, c, el, ec = sp
                return SRC.splitlines()[l - 1][c - 1:ec] if l == el else "(multi)"
            wall = [p.index for p in obj.data.polygons
                    if 0.14 < math.hypot(p.center.x - 0.3, p.center.y) < 0.26
                    and abs(p.normal.normalized().z) < 0.4]
            wall_ids = {a.data[i].value for i in wall}
            wall_spans = {span_txt(tbl[i]) for i in wall_ids if i in tbl}
            if not (wall and all("cyl" in s for s in wall_spans)):
                fails.append(f"cut wall not tagged to the cyl: {wall_spans}")
            # the cube's outer faces (far from the bore) carry the host id (cube 1)
            host = [p.index for p in obj.data.polygons
                    if p.center.x < -0.4 and abs(p.normal.normalized().x) > 0.9]
            host_spans = {span_txt(tbl[a.data[i].value]) for i in host
                          if a.data[i].value in tbl}
            if not (host and all("cube" in s for s in host_spans)):
                fails.append(f"cube face not tagged to the cube: {host_spans}")

        # (c) reverse lookup on a bore-wall hit resolves to the NAMED operand `bore`
        hit = (0.1, 0.0, 0.0)   # on the bore wall (cyl at x=0.3, r=0.2 → inner wall at x≈0.1)
        cands = SY.synthesize(sd, {}, "body", hit, program=prog)
        prov = [c for c in cands if c["kind"] == "provenance" and "bore" in (c["text"] or "")]
        iso = [c for c in cands if c["kind"] == "isolable"]
        if not prov:
            fails.append(f"named reverse lookup missed `faces from bore`: "
                         f"{[(c['kind'], c['text']) for c in cands]}")
        if iso:
            fails.append("isolable offered for an ALREADY-NAMED operand (should not be)")
    except Exception as exc:
        import traceback; traceback.print_exc()
        fails.append(f"raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("provenance substrate: " + "; ".join(fails))
    else:
        PASS.append("provenance substrate: boolean faces carry the operand's source id "
                    "(cutter vs host), forward `faces from` resolves by id, reverse "
                    "`_hit_prov` names the operand — no proximity walk")


def test_material_cycle():
    # `finish array with:[m0, m1, …]` cycles materials over the array's COPIES. A plain
    # array merges to one mesh, so the cycle is applied per-item BEFORE the join — the
    # merged mesh ends with one slot per distinct material and faces split evenly.
    from collections import Counter
    from aitna.parser_postfreeze import parse as _parse

    def build(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return {o.name: o for o in objs}

    src = """
t = shape {
  let red: Material = material(base_colour: (0.85, 0.1, 0.1))
  let blue: Material = material(base_colour: (0.1, 0.2, 0.85))
  part buttons = linear(count: 6, offset: (0.25, 0, 0)) of { cube(0.18) }
  finish buttons with:[red, blue]
}
"""
    fails = []
    try:
        o = build(src)["buttons"]
        cols = [tuple(round(c, 2) for c in m.diffuse_color[:3]) for m in o.data.materials]
        cnt = Counter(p.material_index for p in o.data.polygons)
        # two distinct non-clay slots, faces split 50/50 (3 cubes each), red+blue present
        two_slots = len(o.data.materials) == 2 and "aitna_clay" not in {m.name for m in o.data.materials}
        even = len(set(cnt.values())) == 1 and len(cnt) == 2
        has_both = (0.85, 0.1, 0.1) in cols and (0.1, 0.2, 0.85) in cols
        if not (two_slots and even and has_both):
            fails.append(f"2-cycle: slots={len(o.data.materials)} faces={dict(cnt)} cols={cols}")
    except Exception as exc:
        fails.append(f"raised {type(exc).__name__}: {exc}")
    if fails:
        FAIL.append("material cycle: " + "; ".join(fails))
    else:
        PASS.append("material cycle: per-element list cycles over array copies (even split, distinct slots)")


def test_subshape_finish_inherit_override():
    # A library sub-shape's finishes PROPAGATE to each instanced copy (its default
    # look), and a composition-site finish OVERRIDES them — incl. a per-copy cycle on
    # a sub-part. The button bank: base inherits gunmetal, cap default red is overridden
    # per-button by a cycling list.
    from aitna.parser_postfreeze import parse as _parse

    def build(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "bank"
        objs, _ = Rnd.build(_parse(src), {})
        return {o.name: o for o in objs}

    def col(o):
        return tuple(round(c, 2) for c in o.data.materials[0].diffuse_color[:3])

    GUN, RED = (0.2, 0.22, 0.26), (0.7, 0.12, 0.1)
    A, B = (0.9, 0.6, 0.1), (0.1, 0.3, 0.85)
    lib = """
button = shape {
  param press: length in 0..0.06 = 0
  let gun: Material = material(base_colour: (0.2, 0.22, 0.26), metallic: 0.8)
  let red: Material = material(base_colour: (0.7, 0.12, 0.1))
  part base = cyl(0.16, 0.08)
  part cap = cyl(0.12, 0.06) |> move((0, 0, 0.08))
  anchor rail = axis(segment((0, 0, 0.08), (0, 0, 0.02)))
  joint depress = slide cap to:rail -> s = press
  finish base with:gun
  finish cap with:red
}

bank = shape {
  param drive: length in 0..0.05 = 0
  let amber: Material = material(base_colour: (0.9, 0.6, 0.1))
  let blue: Material = material(base_colour: (0.1, 0.3, 0.85))
  part bank = place(ring(count: 4, radius: 1.2)) of { i: index -> button(press: drive) }
  __OVERRIDE__
}
"""
    fails = []
    try:
        # 1) propagation only — every base gun, every cap the library red
        b = build(lib.replace("__OVERRIDE__", ""))
        if not all(col(b[f"bank__{i}__base"]) == GUN for i in range(4)):
            fails.append("propagate: base not gunmetal")
        if not all(col(b[f"bank__{i}__cap"]) == RED for i in range(4)):
            fails.append("propagate: cap not library red")
        # 2) override the cap per-copy with a cycle — base still inherits gun
        b = build(lib.replace("__OVERRIDE__", "finish bank.cap with:[amber, blue]"))
        base_ok = all(col(b[f"bank__{i}__base"]) == GUN for i in range(4))
        caps = [col(b[f"bank__{i}__cap"]) for i in range(4)]
        if not base_ok:
            fails.append("override: base lost its inherited gunmetal")
        if caps != [A, B, A, B]:
            fails.append(f"override: caps {caps} != cycle [amber,blue,…]")
    except Exception as exc:
        fails.append(f"raised {type(exc).__name__}: {exc}")
    if fails:
        FAIL.append("subshape finish inherit/override: " + "; ".join(fails))
    else:
        PASS.append("subshape finish inherit/override: library defaults propagate; composition overrides (cap cycle, base inherited)")


def test_subshape_finish_names_and_seat():
    # Regression (eval r45 find 1, `gauge_pod.aitna`): an instanced sub-shape with
    # BOTH a jointed part and a plain part, whose WHOLE instance is `attach`ed onto
    # a curved host by a face port, dropped every one of its own finishes two ways:
    #
    #  1) `eval_shape`/`eval_rig` — called for the sub-shape's OWN geometry/rig
    #     during the outer shape's `eval_materials` (seat-matrix recompute) — went
    #     through `eval_assembly`, whose `EVAL_FINISHES[:] = …` global write
    #     clobbered the OUTER, already-namespaced manifest with the INNER
    #     sub-shape's un-namespaced one. `finish body`/`finish needle` then missed
    #     every real (namespaced) object and printed "is not a part"/"no part …".
    #  2) even once named right, a `planar on <seated part>` finish PROPAGATED from
    #     the sub-shape still carried its plane frozen in the sub-shape's OWN
    #     pre-seat frame — the instance's world attach seat (baked into the
    #     GEOMETRY) was never composed into that frozen plane, so the region
    #     matched no realized face (W-FINISH-EMPTY).
    from aitna.parser_postfreeze import parse as _parse
    src = """probe = shape {
      let m1: Material = material(base_colour:(0.8,0.1,0.1))
      let m2: Material = material(base_colour:(0.1,0.8,0.1))
      let m3: Material = material(base_colour:(0.1,0.1,0.8))
      part body = cyl(radius:0.05, height:0.02)
      anchor back = planar(normal:(0,0,-1)) on body
      surface top = planar(normal:(0,0,1)) on body
      part needle = box(min:(-0.002,0,0.01), max:(0.002,0.03,0.012))
      anchor pivot = axis(segment((0,0,0.01),(0,0,0.015)))
      joint swing = hinge needle to:pivot -> angle = 0.2
      finish body with:m1
      finish top with:m2
      finish needle with:m3
    }
    host = shape {
      part drum = cyl(radius:0.3, height:0.6)
      surface wall = cylindrical(axis:(0,0,1)) on drum
      part gauge = probe()
      attach gauge to:wall at:(0.25, 0.5) by:back
    }"""
    try:
        Rnd.clear_scene(); Rnd.MAIN_SHAPE = "host"
        nodes = _parse(src)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        buf = io.StringIO()
        with redirect_stdout(buf):
            objs, _ = Rnd.build(nodes, {})
        out = buf.getvalue()
        by = {o.name: o for o in objs}
        fails = []
        if "is not a part" in out or "no part" in out:
            fails.append(f"stray finish warning: {out.strip()!r}")
        body = by.get("gauge__body")
        needle = by.get("gauge__needle")
        if body is None or needle is None:
            fails.append(f"expected 'gauge__body'/'gauge__needle', got {sorted(by)}")
        else:
            def cols(o):
                return {tuple(round(c, 2) for c in m.diffuse_color[:3])
                        for m in o.data.materials}
            RED, GREEN, BLUE = (0.8, 0.1, 0.1), (0.1, 0.8, 0.1), (0.1, 0.1, 0.8)
            if RED not in cols(body):
                fails.append(f"'gauge__body' missing its own m1 (red): {cols(body)}")
            if GREEN not in cols(body):
                fails.append(f"'gauge__body' missing the seated 'top' region m2 "
                             f"(green) — the seat wasn't composed into the frozen "
                             f"plane: {cols(body)}")
            if BLUE not in cols(needle):
                fails.append(f"'gauge__needle' missing its own m3 (blue): {cols(needle)}")
        if fails:
            FAIL.append("subshape finish names+seat: " + "; ".join(fails))
        else:
            PASS.append("subshape finish names+seat: an instanced jointed+plain "
                        "part pair, attached by a face port, keeps its own names "
                        "and its seated planar region paints real faces")
    except Exception as exc:
        FAIL.append(f"subshape finish names+seat: raised {type(exc).__name__}: {exc}")


def test_material_channel_anim():
    # Material-channel animation: a `param` fed into a `finish` material's
    # emission_strength, driven by `animate`, keyframes the Principled node input
    # per frame WITHOUT rebuilding the mesh (it composes natively with the rig).
    # Assert (1) resolve_channels classes it as a `material` channel (not geom/dead),
    # (2) drive_materials keyframes the Emission Strength socket, and (3) the socket
    # sweeps its declared range (0.5 → 8.5) across the frame loop.
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    src = """
beacon = shape {
  param pulse: ratio in 0..1 = 0
  part dome = sphere(0.4)
  let lamp: Material = material(base_colour: (1, 0.15, 0.1), emission: (1, 0.15, 0.1), emission_strength: 0.5 + 8 * pulse)
  finish dome with:lamp
  animate pulse loop period: 1.2
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "beacon"
        nodes = _parse(src)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        objs, rig = Rnd.build(nodes, {})
        jk, coupled, material, geom = Rnd.resolve_channels(sd, rig, None, nodes, None)
        fails = []
        if [n for n, _ in material] != ["pulse"]:
            fails.append(f"not classed material (jk={jk} coupled={coupled} "
                         f"material={material} geom={geom})")
        nframes = 12
        Rnd.drive_materials(sd, material, nframes, nodes, None)
        mat = {o.name: o for o in objs}["dome"].data.materials[0]
        bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
        sock = bsdf.inputs.get("Emission Strength")
        if sock is None:
            fails.append("no Emission Strength socket")
        else:
            vals = []
            for f in range(1, nframes + 1):
                bpy.context.scene.frame_set(f)
                vals.append(sock.default_value)
            lo, hi = min(vals), max(vals)
            # keyframed emission sweeps its declared 0.5..8.5 range: `loop` mode
            # samples [0,1) so the top frame lands just below 8.5 (seamless-loop
            # semantics, as joints do) — assert it starts at rest (0.5) and climbs
            # near the top. A static bake would pin every frame at 0.5.
            if not (abs(lo - 0.5) < 0.3 and hi > 7.0):
                fails.append(f"emission did not sweep toward 8.5 (got {lo:.2f}..{hi:.2f})")
            if hi - lo < 4.0:
                fails.append(f"emission barely varied ({hi - lo:.2f}) — not animated")
        if fails:
            FAIL.append("material-channel anim: " + "; ".join(fails))
        else:
            PASS.append("material-channel anim: pulse keyframes emission_strength 0.5→8.5 "
                        "(native, no mesh rebuild)")
    except Exception as exc:
        FAIL.append(f"material-channel anim: raised {type(exc).__name__}: {exc}")


def test_material_cycle_anim():
    # A finish CYCLE animates: `finish panel with:[m0, m1]` on a plain array keyframes
    # ONE material per list entry (a button instrument panel — each lamp on its own
    # phase). Assert the two cycle materials keyframe in ANTI-PHASE (when entry 0 is
    # bright, entry 1 is dim, and vice versa), proving the per-element wave is live.
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    src = """
board = shape {
  param wave: ratio in 0..1 = 0
  let tile = cube(0.2)
  part bank = radial(count: 4, radius: 0.6) of { tile }
  finish bank with:[material(emission: (0, 1, 0.3), emission_strength: 0.3 + 6 * wave), material(emission: (0, 1, 0.3), emission_strength: 0.3 + 6 * (1 - wave))]
  animate wave loop period: 1
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "board"
        nodes = _parse(src)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        objs, rig = Rnd.build(nodes, {})
        _, _, material, _ = Rnd.resolve_channels(sd, rig, None, nodes, None)
        fails = []
        if [n for n, _ in material] != ["wave"]:
            fails.append(f"cycle not classed material (material={material})")
        nframes = 12
        Rnd.drive_materials(sd, material, nframes, nodes, None)
        # the merged `bank` mesh carries the two cycle materials as separate slots.
        bank = {o.name: o for o in objs}["bank"]
        slots = [m for m in bank.data.materials if m and m.name != "aitna_clay"]
        if len(slots) < 2:
            fails.append(f"expected 2 cycle materials on bank, got {len(slots)}")
        else:
            def es(mat, f):
                bpy.context.scene.frame_set(f)
                bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
                return bsdf.inputs["Emission Strength"].default_value
            m0, m1 = slots[0], slots[1]
            # find a frame where m0 is near its peak; m1 must be near its trough there
            peaks = [(es(m0, f), es(m1, f), f) for f in range(1, nframes + 1)]
            hi0 = max(peaks, key=lambda t: t[0])
            lo0 = min(peaks, key=lambda t: t[0])
            # both materials must sweep a wide range (animated), and be anti-phase:
            # at m0's peak frame, m1 is low; at m0's trough, m1 is high.
            m0_range = hi0[0] - lo0[0]
            antiphase = (hi0[1] < hi0[0] - 2.0) and (lo0[1] > lo0[0] + 2.0)
            if m0_range < 4.0:
                fails.append(f"cycle entry 0 barely varied ({m0_range:.2f})")
            if not antiphase:
                fails.append(f"cycle not anti-phase (m0 peak {hi0[0]:.1f}/m1 {hi0[1]:.1f}; "
                             f"m0 trough {lo0[0]:.1f}/m1 {lo0[1]:.1f})")
        if fails:
            FAIL.append("material cycle anim: " + "; ".join(fails))
        else:
            PASS.append("material cycle anim: finish cycle keyframes per-entry, anti-phase "
                        "wave across the panel (button instrumentation)")
    except Exception as exc:
        FAIL.append(f"material cycle anim: raised {type(exc).__name__}: {exc}")


def test_cycle_survives_transform():
    # A per-element finish CYCLE on a plain array REPOSITIONED onto its host
    # (`linear … of {…} |> move`) must still cycle — the Group is inside an Xf, so a
    # bare-Group check would collapse the whole merged bank to the first material.
    # Regression for the indicator-console eval finding (unwrap_group).
    from aitna.parser_postfreeze import parse as _parse
    src = """
board = shape {
  let tile = cube(0.1)
  part bank = (linear(count: 4, offset: (0.3, 0, 0)) of { tile }) |> move((0, 0, 0.5))
  finish bank with:[material(base_colour: (0.9, 0.1, 0.1)), material(base_colour: (0.1, 0.9, 0.1)), material(base_colour: (0.1, 0.1, 0.9))]
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "board"
        objs, _ = Rnd.build(_parse(src), {})
        bank = {o.name: o for o in objs}["bank"]
        slots = {m.name for m in bank.data.materials if m and m.name != "aitna_clay"}
        # 3 distinct cycle materials must reach the merged mesh (not 1); and the bank
        # must actually sit at z≈0.55 (the transform survived — cube half-height 0.05).
        zmax = max((bank.matrix_world @ v.co).z for v in bank.data.vertices)
        if len(slots) < 3:
            FAIL.append(f"cycle survives transform: got {len(slots)} materials, want 3 "
                        f"(the move-wrapped cycle collapsed)")
        elif zmax < 0.4:
            FAIL.append(f"cycle survives transform: bank not moved (zmax {zmax:.2f})")
        else:
            PASS.append("cycle survives transform: a move-wrapped linear cycle keeps its "
                        "3 per-element materials AND lands at the moved position")
    except Exception as exc:
        FAIL.append(f"cycle survives transform: raised {type(exc).__name__}: {exc}")


def test_periodic_mount_wraps():
    # A `linear` array centered on its anchor runs u∈[-x,+x]; on a PERIODIC tube chart
    # (a torus wall) the negative-u frames must WRAP around the seam, not pile up at
    # u=0. Regression for the orbital_ring eval — pods clustered on one arc because the
    # placement clamped negative u instead of wrapping.
    # `spread:(100%/12)` is a SCALAR normalized pitch (Ratio/Scalar = Ratio):
    # 12 pods × 1/12 of the extent wrap the whole periodic u axis. The old
    # spelling `spread:(0.0833,0)` became a RANGE "fill u from 0.0833 to 0"
    # when charted `linear` went single-axis (decision 2, b7fd150) — this
    # fixture was the one corpus-fallout site that commit missed.
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    src = """
hoop = shape {
  let torus = sweep(disc(0.08)) along circle(1.2)
  part ringbody = torus
  part pods = grid(rows: 12, cols: 1, spread: (0, 100% / 12), at: (0.5, 0)) on (tubular on torus) of { box((-0.04, -0.04, 0), (0.04, 0.04, 0.14)) }
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "hoop"
        objs, _ = Rnd.build(_parse(src), {})
        pods = next((o for o in objs if o.name == "pods"), None)
        if pods is None:
            FAIL.append("periodic mount wraps: no pods part"); return
        # bin pod vertices by angle around Z into 12 sectors
        bins = [0] * 12
        for v in pods.data.vertices:
            w = pods.matrix_world @ v.co
            bins[int((_m.degrees(_m.atan2(w.y, w.x)) % 360) // 30)] += 1
        occupied = sum(1 for b in bins if b > 0)
        mx, nonzero = max(bins), [b for b in bins if b > 0]
        med = sorted(nonzero)[len(nonzero) // 2] if nonzero else 0
        # 12 pods evenly around → most sectors occupied, and NO sector with a pile-up
        # (before the fix ~half the pods clamped into one sector → mx >> med).
        if occupied < 9:
            FAIL.append(f"periodic mount wraps: pods only in {occupied}/12 sectors "
                        f"(clustered — placement didn't wrap the seam)")
        elif med and mx > 3 * med:
            FAIL.append(f"periodic mount wraps: a sector piled up (max {mx} vs median "
                        f"{med}) — negative-u frames clamped instead of wrapping")
        else:
            PASS.append("periodic mount wraps: a centered linear array distributes "
                        "evenly around a torus wall (no seam pile-up)")
    except Exception as exc:
        FAIL.append(f"periodic mount wraps: raised {type(exc).__name__}: {exc}")


def test_surf_at_mount():
    # `surf @ (u,v)` seats a part at a CHART point (not the origin); `surf @ (a..b,c..d)`
    # restricts+rescales the surface to a sub-patch a layout rides. And the divergence the
    # surf-mount fuzz FOUND: a metric pitch (`gap`/`offset`) on a curved surface — or its
    # `@`-sub-patch, which inherits the curvature — must E-CAP at CHECK, not drop at build.
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    src = """
t = shape {
  part base = quad(1.4, 1.4)
  part seat = sphere(0.06) |> move(quad(1.4, 1.4) @ (0.3, 0.7))
  part bank = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on (quad(1.4, 1.4) @ (0.2..0.8, 0.2..0.8)) of { sphere(0.05) }
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        seat = next((o for o in objs if o.name == "seat"), None)
        bank = next((o for o in objs if o.name == "bank"), None)
        if seat is None or bank is None:
            FAIL.append("surf @ mount: missing seat/bank part"); return
        # quad 1.4 chart: (u,v) → world ((u-.5)·1.4, (v-.5)·1.4). (0.3,0.7) → (-0.28,+0.28)
        sv = [seat.matrix_world @ v.co for v in seat.data.vertices]
        cx = sum(p.x for p in sv) / len(sv); cy = sum(p.y for p in sv) / len(sv)
        if _m.hypot(cx + 0.28, cy - 0.28) > 0.05:
            FAIL.append(f"surf @ mount: seat centroid ({cx:.2f},{cy:.2f}) not at chart "
                        f"point (-0.28,0.28) — `@` didn't sample the chart"); return
        bv = [bank.matrix_world @ v.co for v in bank.data.vertices]
        if not bv or max(abs(p.x) for p in bv) > 0.7 or max(abs(p.y) for p in bv) > 0.7:
            FAIL.append("surf @ mount: sub-patch bank empty or spilled off the face"); return
        # a named SIDE flips n̂: a box banked on `.front` extrudes +Z, on `.back` extrudes -Z
        zc = {}
        for side in ("front", "back"):
            ssrc = (f"s = shape {{ part b = grid(rows:2, cols:2, gap:(0.2,0.2)) on "
                    f"((quad(1.4, 1.4)).{side}) of {{ box((-0.04,-0.04,0), (0.04,0.04,0.25)) }} }}")
            Rnd.clear_scene(); Rnd.MAIN_SHAPE = "s"
            sobjs, _ = Rnd.build(_parse(ssrc), {})
            sv = [o2.matrix_world @ v.co for o2 in sobjs for v in o2.data.vertices]
            zc[side] = sum(p.z for p in sv) / len(sv)
        if not (zc["front"] > 0.05 and zc["back"] < -0.05):
            FAIL.append(f"surf @ mount: `.back` didn't flip n̂ (front z {zc['front']:.2f}, "
                        f"back z {zc['back']:.2f}) — sides mount the same way"); return
        # radial/ring lay a ring on the face (radius-spaced, no metric issue on any chart)
        Rnd.clear_scene(); Rnd.MAIN_SHAPE = "r"
        robjs, _ = Rnd.build(_parse('r = shape {\n  part ring = radial(count: 6, radius: 0.25) on (spherical on sphere(0.7)) of { sphere(0.04) }\n}'), {})
        if sum(len(o2.data.vertices) for o2 in robjs) == 0:
            FAIL.append("surf @ mount: radial-on-surface built nothing"); return
        Rnd.MAIN_SHAPE = "t"
        from aitna.checker import check_text
        bad = ('t2 = shape {\n  part p = grid(rows: 2, cols: 2, gap: (0.1, 0.1)) on ((conical on cone(0.5, 0.2, 1)) @ (0.2..0.8, 0.2..0.8)) of { sphere(0.04) }\n}')
        codes = [d.code for d in check_text(bad, "t2").diagnostics if d.severity == "error"]
        if "E-CAP" not in codes:
            FAIL.append(f"surf @ mount: metric `gap` on a curved sub-patch not caught at "
                        f"check (got {codes}) — checker↔realize divergence"); return
        PASS.append("surf @ mount: seat lands at the chart point, a sub-patch bank stays on "
                    "the face, `.back` flips n̂, radial-on-surface builds, and a metric pitch "
                    "on a curved sub-patch E-CAPs at check")
    except Exception as exc:
        FAIL.append(f"surf @ mount: raised {type(exc).__name__}: {exc}")


def test_mount_on_extruded_band():
    # r21 eval: a disc/annulus extruded into a band is the NATURAL hollow-collar form; it
    # must chart as a cylinder wall so a ring of fittings mounts flush + outward-facing at a
    # chosen height (was a checker-pass / build-E-CAP divergence — only a bare `cyl` charted).
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    src = """
t = shape {
  let band = annulus(0.44, 0.5) |> extrude(0.24)
  part ring = band
  part bolts = linear(count: 12) on ((cylindrical on band) @ (0..1, 0.3..0.3)) of { prism(6, 0.03, 0.03) }
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        bolts = next((o for o in objs if o.name == "bolts"), None)
        if bolts is None or len(bolts.data.vertices) == 0:
            FAIL.append("mount on extruded band: bolts missing/empty (chart didn't take)"); return
        wv = [bolts.matrix_world @ v.co for v in bolts.data.vertices]
        # on the wall (radius ≈ 0.5, protruding a little) and at v=0.3 height
        # (band z∈[0,0.24] → z ≈ 0.072), evenly around all 12 angular sectors
        rmax = max(_m.hypot(p.x, p.y) for p in wv)
        zc = sum(p.z for p in wv) / len(wv)
        bins = len(set(int((_m.degrees(_m.atan2(p.y, p.x)) % 360) // 30) for p in wv))
        if rmax < 0.49:
            FAIL.append(f"mount on extruded band: bolts not on the wall (rmax {rmax:.2f} < 0.49)"); return
        if not (0.02 < zc < 0.13):
            FAIL.append(f"mount on extruded band: bolts at wrong height (z {zc:.2f}, want ~0.07)"); return
        if bins < 10:
            FAIL.append(f"mount on extruded band: bolts not spread around ({bins}/12 sectors)"); return
        PASS.append("mount on extruded band: a ring of fittings seats flush + outward on an "
                    "extruded-annulus wall at the chosen height (12 evenly around)")
    except Exception as exc:
        FAIL.append(f"mount on extruded band: raised {type(exc).__name__}: {exc}")


def test_planar_chart_tracks_rotation():
    # `planar on X normal:n` charts X's face in ITS OWN frame, so a ROTATED host carries its
    # face along (n̂ tilts) instead of snapping to the world-AABB face. This is what makes the
    # "seat a button on a tilted panel + slide-depress along the panel normal" composition
    # work with no hand-trig: `attach key to:(panel @ (u,v))` + `joint slide of key to:(panel @
    # (u,v))` both read the tilted frame. Axis-aligned hosts are unchanged (world-Z).
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import evaluator as _E

    def seat_axis(host):                               # world long-axis of a marker seated on the face
        src = (f"t = shape {{ part panel = {host}\n"
               f"  part m = box((-0.02,-0.02,0), (0.02,0.02,0.4))\n"
               f"  attach m to:((planar(normal:(0,0,1)) on panel) @ (0.5,0.5)) }}")
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        m = next(o for o in objs if o.name == "m")
        wv = [m.matrix_world @ v.co for v in m.data.vertices]
        ce = [sum(p[i] for p in wv) / len(wv) for i in range(3)]
        tip = max(wv, key=lambda p: sum((p[i] - ce[i]) ** 2 for i in range(3)))
        d = [tip[i] - ce[i] for i in range(3)]
        L = _m.sqrt(sum(x * x for x in d)) or 1
        return [x / L for x in d]

    def joint_axis(src, main):
        nodes = _parse(src); Rnd.clear_scene(); Rnd.MAIN_SHAPE = main; Rnd.BASE_DIR = None
        _E.PROGRAM = nodes
        js = _E.eval_joints(Rnd.main_shape(nodes), {}, nodes, None)
        ax = js[0]["axis"]; L = _m.sqrt(sum(c * c for c in ax)) or 1
        return [c / L for c in ax]

    try:
        # axis-aligned host: n̂ stays world-Z (regression guard)
        flat = seat_axis("cube(0.6)")
        if abs(abs(flat[2]) - 1.0) > 0.1:
            FAIL.append(f"planar rotation: axis-aligned face no longer world-Z ({[round(x,2) for x in flat]})"); return
        # rotated host: n̂ follows the tilt (0, sin.6, cos.6) ≈ (0, 0.56, 0.83)
        rot = seat_axis("cube(0.6) |> rotx(-0.6)")
        want = (0.0, _m.sin(0.6), _m.cos(0.6))
        if abs(abs(sum(rot[i] * want[i] for i in range(3))) - 1.0) > 0.06:
            FAIL.append(f"planar rotation: seated n̂ {[round(x,2) for x in rot]} doesn't track the "
                        f"rotx tilt {[round(x,2) for x in want]} — chart ignored host rotation"); return
        # the depress composition: a slide joint to the tilted panel frame runs along the tilt
        jax = joint_axis(
            'console = shape {\n  part panel = cube((0.6, 0.4, 0.05)) |> rotx(-0.5)\n  part key = cube((0.08, 0.08, 0.03))\n  attach key to:((planar(normal: (0, 0, 1)) on panel) @ (0.5, 0.5))\n  joint depress = slide key to:((planar(normal: (0, 0, 1)) on panel) @ (0.5, 0.5)) -> press: ratio in -0.3..0 rest: 0\n}', "console")
        wantj = (0.0, _m.sin(0.5), _m.cos(0.5))
        if abs(abs(sum(jax[i] * wantj[i] for i in range(3))) - 1.0) > 0.05:
            FAIL.append(f"planar rotation: depress slide axis {[round(x,2) for x in jax]} isn't the "
                        f"panel normal {[round(x,2) for x in wantj]} — the seat+slide composition broke"); return
        PASS.append("planar rotation: a rotated panel charts its tilted face (seated n̂ tracks the "
                    "rotation) so `attach` + `slide to:(panel @ uv)` depresses along the panel normal, "
                    "no hand-trig; axis-aligned faces stay world-Z")
    except Exception as exc:
        FAIL.append(f"planar rotation: raised {type(exc).__name__}: {exc}")


def test_facing_inner_outer_wall():
    # `facing:inward|outward` (default outward) picks the inner-bore vs outer wall of a HOLLOW
    # host — the SAME selector drives both the mount chart AND the material target. Mount
    # inward → fittings seat on the inner radius facing the axis; finish inward → only the bore
    # faces paint. A solid host has no bore → `facing:inward` E-CAPs.
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import evaluator as _E

    def mount_radial(facing):
        host = "(annulus(0.4, 0.6)) |> extrude(1.0)"
        fc = f"facing:{facing}" if facing else ""
        cyl = f"cylindrical({fc}) on ({host})" if fc else f"cylindrical on ({host})"
        src = (f"t = shape {{ part body = {host}\n"
               f"  part m = grid(rows:2, cols:6, spread:(0.3,0.3)) on ({cyl}) "
               f"of {{ sphere(0.03) }} }}")
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        m = next((o for o in objs if o.name == "m"), None)
        if m is None or not m.data.vertices:
            return None
        rs = [_m.hypot(v.co[0], v.co[1]) for v in m.data.vertices]
        return sum(rs) / len(rs)
    try:
        out, inn = mount_radial("outward"), mount_radial("inward")
        if out is None or inn is None:
            FAIL.append("facing: a wall mount dropped"); return
        if not (out > 0.55 and inn < 0.45):
            FAIL.append(f"facing: mount didn't split walls (outward r≈{out:.2f} want>0.55, "
                        f"inward r≈{inn:.2f} want<0.45)"); return
        # solid host + facing:inward → no bore → the mount must E-CAP (drop), not silently place
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"; _E.EVAL_SKIPS.clear()
        nodes = _parse('t = shape {\n  part body = cyl(0.6, 1)\n  part m = grid(rows: 2, cols: 4, spread: (0.3, 0.3)) on (cylindrical(facing: inward) on cyl(0.6, 1)) of { sphere(0.03) }\n}')
        _E.eval_assembly(Rnd.main_shape(nodes), {}, program=nodes)
        if not any("facing:inward" in e[2] or "HOLLOW" in e[2] for e in _E.EVAL_SKIPS):
            FAIL.append("facing: `facing:inward` on a solid cylinder didn't E-CAP (no bore)"); return
        # finish inward paints ONLY the bore faces (normals toward the axis), not outer/caps
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        fsrc = ('t = shape {\n  part bushing = annulus(0.14, 0.32) |> extrude(0.22)\n  let a: Material = material(base_colour: (0.5, 0.5, 0.5))\n  let b: Material = material(base_colour: (0.1, 0.8, 1), emission: (0.1, 0.8, 1), emission_strength: 6)\n  finish bushing with:a\n  finish (cylindrical(facing: inward) on bushing) with:b\n}')
        objs, _ = Rnd.build(_parse(fsrc), {})
        o = objs[0]; me = o.data
        ctr = [(min(v.co[i] for v in me.vertices) + max(v.co[i] for v in me.vertices)) / 2 for i in range(3)]
        bad = 0
        for p in me.polygons:
            if p.material_index != 1:
                continue
            n = p.normal.normalized()
            rc = (p.center[0] - ctr[0], p.center[1] - ctr[1])
            if abs(n.z) > 0.7 or (n.x * rc[0] + n.y * rc[1]) > 0:   # a cap or an OUTWARD face
                bad += 1
        if bad:
            FAIL.append(f"facing: the inward finish painted {bad} non-bore faces (outer/cap)"); return
        PASS.append("facing: `facing:inward|outward` splits a hollow host's bore vs outer wall for "
                    "BOTH mount (inner fittings at r<0.45) and finish (only bore faces); a solid "
                    "host E-CAPs facing:inward")
    except Exception as exc:
        FAIL.append(f"facing: raised {type(exc).__name__}: {exc}")


def test_align_poses_without_parenting():
    # `align (<frame>)` is the GEOMETRIC half of `attach`: orient (local +Z → the frame
    # normal) AND translate onto the frame origin, as a pure pipe transform — but it creates
    # NO parent/child edge (unlike `attach`), so the part stays independent (a resting pose,
    # not tree membership). A robot arm can rest on a stand without the stand carrying it.
    from aitna.parser_postfreeze import parse as _parse
    from aitna import relation_resolution as _RR
    F = "(planar(normal:(1,0,0)) on (cube(1))) @ (0.5,0.5)"

    def long_axis(expr):
        src = f"t = shape {{ part body = cube(1)\n  part c = {expr} }}"
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        c = next((o for o in objs if o.name == "c"), None)
        if c is None or not c.data.vertices:
            return None
        wv = [c.matrix_world @ v.co for v in c.data.vertices]
        ext = [max(p[i] for p in wv) - min(p[i] for p in wv) for i in range(3)]
        ce = [sum(p[i] for p in wv) / len(wv) for i in range(3)]
        return "XYZ"[ext.index(max(ext))], ce
    try:
        # a cone (local +Z long axis) on the +X face: align orients it to +X and seats it;
        # move only translates (stays +Z).
        a = long_axis(f"cone(0.06, 0.3) |> align(({F}))")
        m = long_axis(f"cone(0.06, 0.3) |> move(({F}))")
        if a is None or m is None:
            FAIL.append("align: a part dropped"); return
        if a[0] != "X":
            FAIL.append(f"align: didn't orient to the +X face normal (long axis {a[0]})"); return
        if a[1][0] < 0.25:                      # translated well toward the +X face (from x=0)
            FAIL.append(f"align: didn't translate onto the face (centre x {a[1][0]:.2f})"); return
        if m[0] != "Z":
            FAIL.append(f"align: `move` unexpectedly reoriented (long axis {m[0]})"); return
        # the key contract: align creates NO attach_parent edge; attach does.
        al = """
asm = shape {
  part stand = cube((0.4, 0.4, 0.6))
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.5)) |> align((planar(normal: (0, 0, 1)) on cube((0.4, 0.4, 0.6))) @ (0.5, 0.5))
}
"""
        at = """
asm = shape {
  part stand = cube((0.4, 0.4, 0.6))
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.5))
  attach arm to:((planar(normal: (0, 0, 1)) on stand) @ (0.5, 0.5))
}
"""
        sd_al = next(n for n in _parse(al) if type(n).__name__ == "ShapeDef")
        sd_at = next(n for n in _parse(at) if type(n).__name__ == "ShapeDef")
        if dict(_RR.analyze_shape_relations(sd_al).attach_parent):
            FAIL.append("align: created a parent edge — must be relation-free (a pose, not a child)"); return
        if _RR.analyze_shape_relations(sd_at).attach_parent.get("arm") != "stand":
            FAIL.append("align test: control `attach` didn't parent (test invalid)"); return
        PASS.append("align: poses a part at a frame (orient +Z→n̂ + translate) with NO parent "
                    "edge — a resting pose independent of the reference; `attach` parents, `move` "
                    "only translates")
    except Exception as exc:
        FAIL.append(f"align: raised {type(exc).__name__}: {exc}")


def test_tubular_finish_facing():
    # `finish (tubular on <hollow pipe> facing:inward|outward)` paints the BORE vs OUTER wall
    # of an annulus-swept tube. The two walls aren't distinguishable by normal (both point
    # outward), but each wall face's distance to the nearest rail point IS its section radius
    # (bore = inner, outer = outer) — a clean bimodal split. A SOLID (disc) tube: outward =
    # whole skin, inward = nothing.
    import math as _m
    from aitna.parser_postfreeze import parse as _parse

    def glow_radii(target, facing):
        fc = f"facing:{facing}" if facing else ""
        tgt = target.format(fc=fc)
        src = ("t = shape {\n  part pipe = sweep(annulus(0.15, 0.3)) along (circle(1.0))\n"
               "  let base: Material = material(base_colour:(0.5,0.5,0.5))\n"
               "  let glow: Material = material(base_colour:(0.1,0.9,1.0), "
               "emission:(0.1,0.9,1.0), emission_strength:6)\n"
               "  finish pipe with:base\n"
               f"  finish ({tgt}) with:glow\n}}")
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        me = objs[0].data
        gl = [p for p in me.polygons if p.material_index == 1]
        return [_m.hypot(_m.hypot(p.center[0], p.center[1]) - 1.0, p.center[2]) for p in gl]
    try:
        inn = glow_radii("tubular({fc}) on pipe", "inward")
        out = glow_radii("tubular({fc}) on pipe", "outward")
        if not inn or not out:
            FAIL.append("tubular finish facing: a wall painted nothing"); return
        if max(inn) > 0.22:
            FAIL.append(f"tubular finish inward: painted past the bore (max r {max(inn):.2f})"); return
        if min(out) < 0.24:
            FAIL.append(f"tubular finish outward: painted the bore (min r {min(out):.2f})"); return
        # the `_first_name` fix: an INLINE sweep + facing must not grab the enum as a part name
        inl = glow_radii("tubular({fc}) on (sweep(annulus(0.15, 0.3)) along (circle(1.0)))", "inward")
        if not inl or max(inl) > 0.22:
            FAIL.append("tubular finish facing: inline-sweep target + facing misfired "
                        "(_first_name grabbed the enum?)"); return
        PASS.append("tubular finish facing: `facing:inward` paints only the bore wall, "
                    "`facing:outward` only the outer wall of a hollow swept pipe (bimodal "
                    "rail-distance split); works on a named or inline target")
    except Exception as exc:
        FAIL.append(f"tubular finish facing: raised {type(exc).__name__}: {exc}")


def test_facing_shell_and_revolve():
    # `facing:` extends past the annulus forms: a `|> shell`ed solid has a real inner wall
    # (outer − thickness) — `cylindrical on (cyl |> shell t) facing:inward` mounts on it; and a
    # `revolve` shell (a vase/lathe) is a direct surface whose concave INNER side is reached by
    # `facing:inward` on the MOUNT combinator (`grid … on (revolve …) facing:inward`).
    import math as _m
    from aitna.parser_postfreeze import parse as _parse

    def shell_radial(facing):
        SH = "cyl(0.5, 1.0) |> shell(0.06)"          # outer 0.50, bore 0.44
        fc = f"facing:{facing}" if facing else ""
        cyl = f"cylindrical({fc}) on ({SH})" if fc else f"cylindrical on ({SH})"
        src = (f"t = shape {{ part body = {SH}\n"
               f"  part m = grid(rows:2, cols:6, spread:(0.3,0.3)) on ({cyl}) "
               f"of {{ box((-0.02,-0.02,0), (0.02,0.02,0.08)) }} }}")
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        m = next((o for o in objs if o.name == "m"), None)
        if m is None or not m.data.vertices:
            return None
        return [_m.hypot(v.co[0], v.co[1]) for v in m.data.vertices]

    def revolve_span(facing):
        P = "polyline([(0.5,0,0),(0.65,0,0.4),(0.45,0,0.8),(0.55,0,1.1)])"
        fc = f"facing:{facing}, " if facing else ""
        src = (f"t = shape {{ part vase = revolve({P}, tau)\n"
               f"  part m = grid({fc}rows:2, cols:8, spread:(0.3,0.3)) on (revolve({P}, tau)) "
               f"of {{ box((-0.02,-0.02,0), (0.02,0.02,0.08)) }} }}")
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        m = next((o for o in objs if o.name == "m"), None)
        if m is None or not m.data.vertices:
            return None
        return [_m.hypot(v.co[0], v.co[1]) for v in m.data.vertices]
    try:
        so, si = shell_radial("outward"), shell_radial("inward")
        if so is None or si is None:
            FAIL.append("facing shell: a shelled-wall mount dropped"); return
        if not (min(so) > 0.48 and max(si) < 0.45):
            FAIL.append(f"facing shell: didn't split walls (outer min {min(so):.2f} want>0.48, "
                        f"inner max {max(si):.2f} want<0.45)"); return
        ro, ri = revolve_span("outward"), revolve_span("inward")
        if ro is None or ri is None:
            FAIL.append("facing revolve: a revolve-shell mount dropped"); return
        # outward studs poke BEYOND the wall (bigger max rho); inward poke INSIDE (smaller min rho)
        if not (max(ro) > max(ri) + 0.03 and min(ri) < min(ro) - 0.03):
            FAIL.append(f"facing revolve: concave/convex not distinguished (outward "
                        f"[{min(ro):.2f},{max(ro):.2f}] vs inward [{min(ri):.2f},{max(ri):.2f}])"); return
        PASS.append("facing shell+revolve: `cyl |> shell` mounts its inner wall (r−t) and a "
                    "`revolve` vase mounts its concave interior via `facing:inward` on the combinator")
    except Exception as exc:
        FAIL.append(f"facing shell+revolve: raised {type(exc).__name__}: {exc}")


def test_annulus_sweep_mounts_outer_wall():
    # An annulus swept along a rail is a hollow pipe / torus; `tubular on` it charts the
    # OUTER wall (a real analytic surface — the annulus outer radius swept), the swept
    # sibling of `annulus |> extrude`. Fittings must sit on the OUTER wall, not the inner.
    # (Was uncharted: `_prim_rim` has no annulus loop → the section wasn't a closed loop.)
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    host = "sweep(annulus(0.15, 0.3)) along (circle(1.0))"
    src = (f"t = shape {{ part body = {host}\n"
           f"  part m = grid(rows:2, cols:8, spread:(0.3,0.3)) on (tubular on ({host})) "
           f"of {{ cube(0.04) }} }}")
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        m = next((o for o in objs if o.name == "m"), None)
        if m is None or len(m.data.vertices) == 0:
            FAIL.append("annulus sweep mount: fittings missing (hollow-pipe wall not charted)"); return
        # distance of each fitting vertex from the ring CENTERLINE (the R=1 circle in z=0):
        # the OUTER wall is at ~0.3, the inner at ~0.15 — fittings must hug the outer.
        ds = []
        for v in m.data.vertices:
            w = m.matrix_world @ v.co
            ds.append(_m.hypot(_m.hypot(w.x, w.y) - 1.0, w.z))
        lo, hi = min(ds), max(ds)
        if lo < 0.22:
            FAIL.append(f"annulus sweep mount: fittings reach the INNER wall (dist {lo:.2f} < 0.22 "
                        f"→ charted radius 0.15 not the outer 0.3)"); return
        if hi > 0.4:
            FAIL.append(f"annulus sweep mount: fittings off the wall (dist {hi:.2f})"); return
        PASS.append("annulus sweep mount: a hollow-pipe (`sweep (annulus) along rail`) mounts on "
                    "its OUTER wall via `tubular on` (fittings hug r≈outer, not the inner hole)")
    except Exception as exc:
        FAIL.append(f"annulus sweep mount: raised {type(exc).__name__}: {exc}")


def test_boolean_wall_not_charted():
    # SOUNDNESS: a boolean-difference host (`A ∖ B`) is NOT charted as a cylindrical wall.
    # It's tempting ("A's outer wall survives a subtraction") but false — if B is a shell of
    # the SAME outer radius, `A ∖ B` removes the wall entirely (the real surface is then B's
    # INNER radius). The analytic chart can't prove the wall survives, so it must E-CAP loudly,
    # never silently mount onto a wall that isn't there. The sound hollow-band form
    # (`annulus |> extrude`, whose outer wall IS real material) still charts — that's the fix.
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import evaluator as _E
    def mount_drops(host):
        src = (f"t = shape {{ part body = {host}\n"
               f"  part m = linear(count:8) on ((cylindrical on ({host})) @ (0..1,0.5..0.5)) "
               f"of {{ cube(0.03) }} }}")
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"; _E.EVAL_SKIPS.clear()
        nodes = _parse(src); sd = Rnd.main_shape(nodes)
        _E.eval_assembly(sd, {}, program=nodes)
        return any("cannot mount" in e[2] or "cylindrical wall" in e[2] for e in _E.EVAL_SKIPS)
    try:
        if not mount_drops("(cyl(0.6, 1.0)) ∖ (cyl(0.5, 1.2))"):
            FAIL.append("boolean wall: `cyl ∖ cyl` was charted — an unsound mount onto a wall "
                        "the subtraction may have removed (must E-CAP, not silently place)"); return
        # the SOUND alternative still charts: an extruded annulus's outer wall is real material
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"; _E.EVAL_SKIPS.clear()
        objs, _ = Rnd.build(_parse(
            't = shape {\n  part body = annulus(0.5, 0.6) |> extrude(1)\n  part m = linear(count: 8) on ((cylindrical on (annulus(0.5, 0.6) |> extrude(1))) @ (0..1, 0.5..0.5)) of { cube(0.03) }\n}'), {})
        m = next((o for o in objs if o.name == "m"), None)
        if m is None or len(m.data.vertices) == 0 or _E.EVAL_SKIPS:
            FAIL.append("boolean wall: the SOUND `annulus |> extrude` band no longer charts"); return
        PASS.append("boolean wall: `A ∖ B` is not charted (E-CAP — the outer wall may be gone), "
                    "while the sound `annulus |> extrude` band still mounts")
    except Exception as exc:
        FAIL.append(f"boolean wall: raised {type(exc).__name__}: {exc}")


def test_seat_attach_orients_move_translates():
    # `attach e to:(surf @ (u,v))` seats e ORIENTED (e's +Z → the face normal); a plain
    # `e |> move (surf @ (u,v))` only translates (e keeps world orientation). A cone (long
    # axis +Z) on a +X side face: attach → long axis X (points out); move → long axis Z.
    from aitna.parser_postfreeze import parse as _parse
    def long_axis(part_src):
        src = ("t = shape {\n  part body = cube(1)\n  " + part_src + "\n}")
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        o = next((x for x in objs if x.name == "c"), None)
        if o is None or not o.data.vertices:
            return None
        wv = [o.matrix_world @ v.co for v in o.data.vertices]
        ext = [max(p[i] for p in wv) - min(p[i] for p in wv) for i in range(3)]
        return "XYZ"[ext.index(max(ext))]
    F = "planar(normal:(1,0,0)) on (cube(1))"
    try:
        a = long_axis(f"part c = cone(0.08, 0.3)\n  attach c to:(({F}) @ (0.5,0.5))")
        m = long_axis(f"part c = cone(0.08, 0.3) |> move((({F}) @ (0.5,0.5)))")
        if a != "X":
            FAIL.append(f"seat orient: attach-to-@ didn't orient the cone to the +X normal (long axis {a})")
        elif m != "Z":
            FAIL.append(f"seat orient: move-@ unexpectedly reoriented the cone (long axis {m}, want Z)")
        else:
            PASS.append("seat orient: `attach to:(surf @)` orients +Z→n̂ (cone points out), "
                        "`move (surf @)` only translates (cone keeps world +Z)")
    except Exception as exc:
        FAIL.append(f"seat orient: raised {type(exc).__name__}: {exc}")


def test_charted_marks():
    # Charted marks (§3.9): `disc r on <face> @ (u%,v%)` + emboss/engrave. The
    # profile CONFORMS to the host chart (a quad bends around a cylinder wall),
    # the relief base sinks past the host's chordal facets so the boolean is
    # transversal (never tangent), the result stays ONE manifold piece, and
    # `finish <mark>` paints exactly the relief's faces via boolean provenance —
    # including on an ATTACHED (seated) host, the class the seat-aware finish
    # work exists for.
    from aitna.parser_postfreeze import parse as _parse
    import bmesh as _bmesh

    def build(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return {o.name: o for o in objs}

    def nonmanifold(o):
        bm = _bmesh.new(); bm.from_mesh(o.data)
        n = sum(1 for e in bm.edges if not e.is_manifold)
        bm.free()
        return n

    def painted(o):
        return [p for p in o.data.polygons
                if o.data.materials[p.material_index].name != "aitna_clay"]

    fails = []

    # 1) flat cap: emboss + finish — fused to ONE piece, top at +depth, manifold,
    #    only the relief's faces painted (a strict upgrade on a separate medallion
    #    part, which reads as 2 pieces).
    try:
        b = build("""
t = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface medal = (disc(0.1) on top) @ (50%, 50%)
  emboss medal depth:0.03
  finish medal with:material(base_colour: (0.9, 0.2, 0.1))
}
""")
        o = b["post"]
        zmax = max(v.co.z for v in o.data.vertices)
        pieces, _isl = Rnd.connected_pieces(list(b.values()))
        pn = len(painted(o))
        if not (abs(zmax - 0.63) < 1e-3 and pieces == 1 and nonmanifold(o) == 0
                and 0 < pn < len(o.data.polygons)):
            fails.append(f"flat-emboss: zmax={zmax:.4f} pieces={pieces} "
                         f"nonman={nonmanifold(o)} painted={pn}/{len(o.data.polygons)}")
    except Exception as exc:
        fails.append(f"flat-emboss raised {type(exc).__name__}: {exc}")

    # 2) cylinder WALL: the quad CONFORMS (bends) around the wall — outer radius
    #    grows by exactly the depth, still one manifold piece.
    try:
        b = build("""
t = shape {
  part drum = cyl(0.4, 0.8)
  surface wall = cylindrical on drum
  surface badge = (quad(0.25, 0.18) on wall) @ (25%, 50%)
  emboss badge depth:0.02
}
""")
        o = b["drum"]
        rmax = max((v.co.x ** 2 + v.co.y ** 2) ** 0.5 for v in o.data.vertices)
        pieces, _isl = Rnd.connected_pieces(list(b.values()))
        if not (abs(rmax - 0.42) < 2e-3 and pieces == 1 and nonmanifold(o) == 0):
            fails.append(f"wall-conform: rmax={rmax:.4f} pieces={pieces} "
                         f"nonman={nonmanifold(o)}")
    except Exception as exc:
        fails.append(f"wall-conform raised {type(exc).__name__}: {exc}")

    # 3) engrave: a recess, floor at (top − depth), cutter faces finishable.
    try:
        b = build("""
t = shape {
  part plate = cube((0.6, 0.6, 0.1))
  surface top = planar(normal: (0, 0, 1)) on plate
  surface slot = (quad(0.3, 0.1) on top) @ center
  engrave slot depth:0.04 with:material(base_colour: (0.1, 0.1, 0.6))
}
""")
        o = b["plate"]
        floor = min(v.co.z for v in o.data.vertices
                    if abs(v.co.x) < 0.16 and abs(v.co.y) < 0.06)
        pn = len(painted(o))
        if not (abs(floor - 0.01) < 1e-3 and nonmanifold(o) == 0 and pn > 0):
            fails.append(f"engrave: floor={floor:.4f} nonman={nonmanifold(o)} "
                         f"painted={pn}")
    except Exception as exc:
        fails.append(f"engrave raised {type(exc).__name__}: {exc}")

    # 4) SEATED host (mandatory §12 case): mark on an attached plate's top face.
    #    The relief builds part-local pre-seat, rides the seat, and its finish
    #    resolves by provenance (seat-independent) — painted faces land at the
    #    SEATED height, not the part-local one.
    try:
        b = build("""
t = shape {
  part base = cube((0.6, 0.6, 0.4))
  part plate = cube((0.4, 0.4, 0.1))
  surface ptop = planar(normal: (0, 0, 1)) on plate
  surface mark = (disc(0.08) on ptop) @ (50%, 50%)
  attach plate to:((planar(normal: (0, 0, 1)) on base) @ (0.5, 0.5))
  emboss mark depth:0.03
  finish mark with:material(base_colour: (0.1, 0.8, 0.2))
}
""")
        o = b["plate"]
        pf = painted(o)
        wz = [(o.matrix_world @ o.data.vertices[vi].co).z
              for p in pf for vi in p.vertices]
        # attach translates the plate's ORIGIN to the base top (z=0.2): the mark's
        # local top (plate top 0.05 + depth 0.03) rides the seat → world 0.28
        if not (pf and abs(max(wz) - 0.28) < 2e-3 and min(wz) > 0.24):
            fails.append(f"seated: painted={len(pf)} wz={min(wz):.3f}..{max(wz):.3f} "
                         f"(want ≈0.25..0.28)" if pf else "seated: nothing painted")
    except Exception as exc:
        fails.append(f"seated raised {type(exc).__name__}: {exc}")

    # 5) a BALL holds a relief: the mark lies on it as a sticker does. The largest radius
    #    grows by the depth, and the part stays one closed piece.
    try:
        b = build("""
t = shape {
  part ball = sphere(0.5)
  surface skin = spherical on ball
  surface mark = (disc(0.1) on skin) @ (50%, 50%)
  emboss mark depth:0.02
}
""")
        o = b["ball"]
        rmax = max(v.co.length for v in o.data.vertices)
        pieces, _isl = Rnd.connected_pieces(list(b.values()))
        if not (abs(rmax - 0.52) < 2e-3 and pieces == 1 and nonmanifold(o) == 0):
            fails.append(f"ball-relief: rmax={rmax:.4f} pieces={pieces} "
                         f"nonman={nonmanifold(o)}")
    except Exception as exc:
        fails.append(f"ball-relief raised {type(exc).__name__}: {exc}")

    # 5b) a mark that would meet itself on the ball: the relief SKIPS with the E-CAP (a build
    #     drop → E-DROP in the IDE), the part itself still builds.
    try:
        from aitna.bpy import evaluator as EV
        b = build("""
t = shape {
  part ball = sphere(0.5)
  surface skin = spherical on ball
  surface mark = (disc(3.4) on skin) @ (50%, 50%)
  emboss mark depth:0.02
}
""")
        o = b.get("ball")
        skip = next((s for s in EV.EVAL_SKIPS if s[1].startswith("emboss")), None)
        if not (o is not None and skip is not None and "would meet itself" in skip[2]):
            fails.append(f"ball-too-far: ball={o is not None} skip={skip}")
    except Exception as exc:
        fails.append(f"ball-too-far raised {type(exc).__name__}: {exc}")

    # 6) `cap on <prim>`: cyl/cone/prism join the profile-along-an-axis family —
    #    a cyl's top cap hosts a mark; a frustum has a top cap; a POINTED cone's
    #    apex is a point (at:end drops cleanly, at:start = the base works).
    try:
        from aitna.bpy import evaluator as EV
        b = build("""
t = shape {
  part post = cyl(0.3, 1.2)
  surface top = cap(at: end) on post
  surface medal = (disc(0.1) on top) @ center
  emboss medal depth:0.03
}
""")
        o = b["post"]
        zmax = max(v.co.z for v in o.data.vertices)
        b2 = build("""
t = shape {
  part nose = cone(0.4, 0.8, 0.25)
  surface tc = cap(at: end) on nose
  surface m = (disc(0.1) on tc) @ center
  emboss m depth:0.03
}
""")
        z2 = max(v.co.z for v in b2["nose"].data.vertices)
        build("""
t = shape {
  part spike = cone(0.4, 0.8)
  surface tip = cap(at: end) on spike
  surface m = (disc(0.05) on tip) @ center
  emboss m depth:0.02
}
""")
        apex_skip = next((s for s in EV.EVAL_SKIPS if "emboss" in s[1]), None)
        if not (abs(zmax - 0.63) < 1e-3 and abs(z2 - 0.43) < 1e-3
                and apex_skip is not None and "apex" in apex_skip[2]):
            fails.append(f"prim-cap: cyl zmax={zmax:.4f} frustum z={z2:.4f} "
                         f"apex_skip={apex_skip}")
    except Exception as exc:
        fails.append(f"prim-cap raised {type(exc).__name__}: {exc}")

    # 7) seats RIDE the relief: a frame sampled on a marked face after relief
    #    lands on the relieved surface — attach ON an embossed medallion seats on
    #    its raised top (not buried by depth), attach over an engraved pocket
    #    drops to the recess floor, and a seat OUTSIDE the footprint is
    #    untouched. Keeps attach/joint chains flush with the boolean's output.
    try:
        b = build("""
t = shape {
  part post = cyl(0.3, 1.2)
  surface top = cap(at: end) on post
  surface medal = (disc(0.1) on top) @ center
  emboss medal depth:0.03
  part flag = cyl(0.02, 0.1)
  attach flag to:(top @ (0.5, 0.5))
}
""")
        f = b["flag"]
        z_on = min((f.matrix_world @ v.co).z for v in f.data.vertices)
        b2 = build("""
t = shape {
  part plate = cube((0.6, 0.6, 0.2))
  surface top = planar(normal: (0, 0, 1)) on plate
  surface pocket = (quad(0.3, 0.3) on top) @ center
  engrave pocket depth:0.06
  part peg = cyl(0.03, 0.08)
  attach peg to:(top @ (0.5, 0.5))
}
""")
        z_in = min((b2["peg"].matrix_world @ v.co).z
                   for v in b2["peg"].data.vertices)
        b3 = build("""
t = shape {
  part plate = cube((0.8, 0.8, 0.2))
  surface top = planar(normal: (0, 0, 1)) on plate
  surface pocket = (quad(0.2, 0.2) on top) @ center
  engrave pocket depth:0.06
  part peg = cyl(0.03, 0.08)
  attach peg to:(top @ (0.9, 0.9))
}
""")
        z_out = min((b3["peg"].matrix_world @ v.co).z
                    for v in b3["peg"].data.vertices)
        # emboss: origin on the raised top 0.63, cyl half-h 0.05 → 0.58
        # engrave: origin on the recess floor 0.04, half-h 0.04 → 0.00
        # outside: origin on the plain top 0.10, half-h 0.04 → 0.06
        if not (abs(z_on - 0.58) < 2e-3 and abs(z_in - 0.0) < 2e-3
                and abs(z_out - 0.06) < 2e-3):
            fails.append(f"relieved-seat: on={z_on:.4f} (want .58) in={z_in:.4f} "
                         f"(want .00) out={z_out:.4f} (want .06)")
    except Exception as exc:
        fails.append(f"relieved-seat raised {type(exc).__name__}: {exc}")

    # 8) STACKED marks (§3.9 additive-height REGION law): the surface height at
    #    a point is the SUM of every containing mark, for ANY overlap shape —
    #    nested stacks, STRADDLING pairs (each distinct intersection is its own
    #    region), and emboss/engrave CANCELLATION (equal depths overlap → the
    #    overlap stays exactly FLAT). Order-independent; seats ride the sum.
    try:
        from mathutils.bvhtree import BVHTree
        from mathutils import Vector as _V
        import bmesh as _bm2

        def surf_probe(o, pts):
            bm = _bm2.new(); bm.from_mesh(o.data)
            tree = BVHTree.FromBMesh(bm)
            out = []
            for (x, y) in pts:
                hit = tree.ray_cast(_V((x, y, 9.0)), _V((0, 0, -1)))
                out.append(round(hit[0].z, 4) if hit[0] else None)
            nonman = sum(1 for e in bm.edges if not e.is_manifold)
            bm.free()
            return out, nonman
        tpl = """t = shape {
          part post = cyl(0.3, 1.2)
          surface top = cap(at:end) on post
          surface pedestal = disc(0.16) on top @ center
          surface button   = disc(0.07) on top @ center
          %s
          part flag = cyl(0.02, 0.1)
          attach flag to:(top @ (0.5,0.5))
        }"""

        def run(order):
            b = build(tpl % order)
            o = b["post"]
            zmax = round(max(v.co.z for v in o.data.vertices), 6)
            seat = round(min((b["flag"].matrix_world @ v.co).z
                             for v in b["flag"].data.vertices), 6)
            return zmax, len(o.data.vertices), seat
        a = run("emboss pedestal depth:0.03\n          emboss button depth:0.02")
        c = run("emboss button depth:0.02\n          emboss pedestal depth:0.03")
        g = build("""
t = shape {
  part post = cyl(0.3, 1.2)
  surface top = cap(at: end) on post
  surface pedestal = (disc(0.16) on top) @ center
  surface groove = (disc(0.05) on top) @ center
  emboss pedestal depth:0.03
  engrave groove depth:0.01
}
""")["post"]
        (gf,), _n = surf_probe(g, [(0.0, 0.0)])
        # STRADDLE builds: overlap of +0.03 and +0.02 discs sums to 0.05
        s = build("""
t = shape {
  part plate = cube((0.8, 0.8, 0.2))
  surface top = planar(normal: (0, 0, 1)) on plate
  surface a = (disc(0.15) on top) @ (40%, 50%)
  surface b = (disc(0.15) on top) @ (60%, 50%)
  emboss a depth:0.03
  emboss b depth:0.02
}
""")["plate"]
        (s_a, s_ab, s_b), s_nm = surf_probe(
            s, [(-0.16, 0.0), (0.0, 0.0), (0.16, 0.0)])
        # CANCELLATION: emboss 0.03 ∩ engrave 0.03 → the overlap stays FLAT
        cc = build("""
t = shape {
  part plate = cube((0.8, 0.8, 0.2))
  surface top = planar(normal: (0, 0, 1)) on plate
  surface a = (disc(0.15) on top) @ (40%, 50%)
  surface c = (disc(0.15) on top) @ (60%, 50%)
  emboss a depth:0.03
  engrave c depth:0.03
}
""")["plate"]
        (c_a, c_ac, c_c), c_nm = surf_probe(
            cc, [(-0.16, 0.0), (0.0, 0.0), (0.16, 0.0)])
        if not (a == c and abs(a[0] - 0.65) < 1e-3 and abs(a[2] - 0.60) < 2e-3
                and abs(gf - 0.62) < 1e-3
                and (s_a, s_ab, s_b) == (0.13, 0.15, 0.12) and s_nm == 0
                and (c_a, c_ac, c_c) == (0.13, 0.10, 0.07) and c_nm == 0):
            fails.append(f"region: big-first={a} small-first={c} (want equal, "
                         f"zmax .65, seat .60) groove={gf} (.62) "
                         f"straddle={(s_a, s_ab, s_b)}/{s_nm} (want .13/.15/.12) "
                         f"cancel={(c_a, c_ac, c_c)}/{c_nm} (want .13/.10/.07)")
    except Exception as exc:
        fails.append(f"stacked raised {type(exc).__name__}: {exc}")

    if fails:
        FAIL.append("charted marks: " + "; ".join(fails))
    else:
        PASS.append("charted marks: flat emboss fuses+paints, wall quad conforms, "
                    "engrave recesses, seated-host mark rides the seat, "
                    "a ball holds a relief, a mark too large for it drops, cap-on-cyl/cone/frustum "
                    "charts (pointed apex drops), seats ride emboss/engrave "
                    "footprints, region law: stacks/straddles/cancellation "
                    "compose order-independently")


def test_relief_fuzz():
    # Seeded random mark configurations vs the ADDITIVE-HEIGHT ORACLE (§3.9):
    # for random discs/quads (emboss/engrave, arbitrary overlap topology) the
    # realized surface height at every probe point must equal plate-top + the
    # sum of the containing marks' signed depths — measured by ray-cast. Plus:
    # manifold, and everything fused to ONE piece. This is the fuzz harness
    # for the region-arrangement engine; extend seeds to sweep harder.
    import math
    import random as _rnd
    from mathutils.bvhtree import BVHTree
    from mathutils import Vector as _V
    import bmesh as _bm3
    from aitna.parser_postfreeze import parse as _parse
    fails = []
    for seed in range(10):
        r = _rnd.Random(1000 + seed)
        marks = []
        for _i in range(r.randint(2, 4)):
            kind = "disc" if r.random() < 0.5 else "quad"
            cx, cy = r.uniform(-0.2, 0.2), r.uniform(-0.2, 0.2)
            dz = (1 if r.random() < 0.6 else -1) * r.uniform(0.012, 0.05)
            dims = ((r.uniform(0.06, 0.16),) if kind == "disc"
                    else (r.uniform(0.1, 0.3), r.uniform(0.1, 0.3)))
            marks.append((kind, cx, cy, dims, dz))
        lines = ["t = shape {", "  part plate = cube((1.0, 1.0, 0.2))",
                 "  surface top = planar(normal:(0,0,1)) on plate"]
        for i, (kind, cx, cy, dims, dz) in enumerate(marks):
            prof = (f"disc({dims[0]:.4f})" if kind == "disc"
                    else f"quad({dims[0]:.4f}, {dims[1]:.4f})")
            lines.append(f"  surface m{i} = {prof} on top "
                         f"@ ({(cx + 0.5) * 100:.2f}%,{(cy + 0.5) * 100:.2f}%)")
            lines.append(f"  {'emboss' if dz > 0 else 'engrave'} m{i} "
                         f"depth:{abs(dz):.4f}")
        lines.append("}")
        try:
            Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
            objs, _ = Rnd.build(_parse("\n".join(lines)), {})
            o = {x.name: x for x in objs}["plate"]
        except Exception as exc:
            fails.append(f"seed {seed} raised {type(exc).__name__}: {exc}")
            continue
        bm = _bm3.new(); bm.from_mesh(o.data)
        nonman = sum(1 for e in bm.edges if not e.is_manifold)
        tree = BVHTree.FromBMesh(bm)

        def outline_dist(x, y):
            d = 1e9
            for kind, cx, cy, dims, _dz in marks:
                if kind == "disc":
                    d = min(d, abs(math.hypot(x - cx, y - cy) - dims[0]))
                else:
                    dx = abs(x - cx) - dims[0] / 2
                    dy = abs(y - cy) - dims[1] / 2
                    if dx <= 0 and dy <= 0:
                        d = min(d, min(-dx, -dy))
                    elif dx <= 0 or dy <= 0:
                        d = min(d, abs(dx) if dy <= 0 else abs(dy))
                    else:
                        d = min(d, math.hypot(dx, dy))
            return d

        def expect(x, y):
            h = 0.0
            for kind, cx, cy, dims, dz in marks:
                if kind == "disc":
                    inside = (x - cx) ** 2 + (y - cy) ** 2 <= dims[0] ** 2
                else:
                    inside = (abs(x - cx) <= dims[0] / 2
                              and abs(y - cy) <= dims[1] / 2)
                if inside:
                    h += dz
            return 0.1 + h
        bad = 0
        for gx in range(-5, 6):
            for gy in range(-5, 6):
                x, y = gx * 0.07, gy * 0.07
                if outline_dist(x, y) < 8e-3:      # skip the ε-shifted band
                    continue
                hit = tree.ray_cast(_V((x, y, 9.0)), _V((0, 0, -1)))
                got = hit[0].z if hit[0] else None
                if got is None or abs(got - expect(x, y)) > 2e-3:
                    bad += 1
        bm.free()
        try:
            pieces, _isl = Rnd.connected_pieces(objs)
        except Exception:
            pieces = None
        if bad or nonman or pieces != 1:
            fails.append(f"seed {seed}: {bad} height mismatches, "
                         f"nonman={nonman}, pieces={pieces}")
    if fails:
        FAIL.append("relief fuzz: " + "; ".join(fails))
    else:
        PASS.append("relief fuzz: 10 seeded random mark configurations match "
                    "the additive-height oracle (ray-cast), manifold, 1 piece")


def test_boolean_coplanar():
    # Adversarial coplanar/tangent booleans: two boxes with an EXACTLY coincident
    # face plane (the raw-CSG analog of the §3.9 relief straddle). Random operand
    # offsets never align a face plane (measure-zero), so the coplanar-coincident
    # path is otherwise unfuzzed. Every case must build manifold (`ok`) — a solver
    # that mishandles coplanar faces empties or leaves over-manifold soup (verified
    # real guard: the FAST solver empties ~60% of these). Locks the EXACT boolean's
    # coplanar correctness across ∪/∖/∩ × which-face × partial/full overlap.
    from aitna.bpy.fuzz_build import coplanar_audit
    checked, fails = coplanar_audit(40)
    if fails:
        FAIL.append("boolean coplanar: " + "; ".join(
            f"seed {s} ({mode}) {kind}" for s, mode, kind, _ in fails[:6]))
    else:
        PASS.append(f"boolean coplanar: {checked} manufactured coincident-face "
                    "booleans all build manifold (EXACT resolves every coplanar face)")


def test_revolve_fold():
    # Adversarial axis-centered flat revolves: a disc/annulus/sector centered on the
    # lathe axis (incl. hidden behind a `|> bevel`/`|> rotz`) revolves onto ITSELF —
    # coincident-copy over-manifold soup, historically the exact-boolean HANG. The
    # realizer FOLDS these to the swept flat region; random profiles never hit the
    # axis-centered-AND-flat condition, so the fold is otherwise unfuzzed. All must
    # build manifold (verified real guard: fold off → most cases over-manifold). Bare
    # revolves → a regression is caught fast, never as a hang (the boolean-over-
    # straddle hang class is swept only under fuzz_drive isolation).
    from aitna.bpy.fuzz_build import straddle_fold_audit
    checked, fails = straddle_fold_audit(40)
    if fails:
        FAIL.append("revolve fold: " + "; ".join(
            f"seed {s} ({prim}) {kind}" for s, prim, kind, _ in fails[:6]))
    else:
        PASS.append(f"revolve fold: {checked} axis-centered flat revolves all fold to "
                    "the swept region (manifold, no coincident-copy soup)")


# The cases that get no W-ZFIGHT today. Copies round an axis that the rotation does not map onto themselves have no
# identical faces, but their caps lie in one plane and overlap. The rule compares whole faces, and it does not change
# before it is designed (DECISIONS, "the within-part rule does not change until it is designed"). The suite is red for
# a new case, and also for one of these that is right now: delete its seed then.
KNOWN_DEGENERATE = {(s, "radial", "no-zfight") for s in (11, 23, 35, 39)}


def test_degenerate_instancing():
    # Adversarial degenerate instancing: a mirror across a plane through a symmetric
    # body, or a linear/grid/radial that stacks copies in place (zero spacing / zero
    # radius). Each leaves doubled co-facing faces the within-part W-ZFIGHT pass must
    # catch — one geometric signal for every such combinator. Random spacings never
    # land exactly zero, so these are otherwise unfuzzed. Every case MUST raise
    # W-ZFIGHT (verified real guard: pass off → none fire; and legit spaced arrays /
    # offset mirrors stay silent).
    from aitna.bpy.fuzz_build import degenerate_instancing_audit
    checked, fails = degenerate_instancing_audit(40)
    now = {(s, mode, kind) for s, mode, kind, _ in fails}
    wrong = [f"seed {s} ({mode}) {kind}" for s, mode, kind in sorted(now - KNOWN_DEGENERATE)]
    wrong += [f"seed {s} ({mode}) is right now: delete it from KNOWN_DEGENERATE"
              for s, mode, _ in sorted(KNOWN_DEGENERATE - now)]
    if wrong:
        FAIL.append("degenerate instancing: " + "; ".join(wrong[:6]))
    else:
        PASS.append(f"degenerate instancing: {checked - len(now)} of {checked} coincident-copy mirror/array/"
                    f"grid/radial cases raise within-part W-ZFIGHT, and {len(now)} are known")


def test_uv_chart_fuzz():
    # Adversarial extreme-aspect uv:chart targets (near-zero radius, tall-thin/short-fat
    # walls, near-world-X normal). The chart-UV bake normalize/span guards must produce
    # FINITE UVs on every one — a degenerate axis / zero span otherwise writes NaN/inf,
    # a silently-black texture the build swallows (the bake try/excepts to box). Random
    # dims never stress the guards; these manufacture the degeneracy band.
    from aitna.bpy.fuzz_build import uv_chart_audit
    checked, fails = uv_chart_audit(20)
    if fails:
        FAIL.append("uv:chart fuzz: " + "; ".join(
            f"seed {s} ({mode}) {kind}" for s, mode, kind, _ in fails[:6]))
    else:
        PASS.append(f"uv:chart fuzz: {checked} extreme-aspect chart targets all bake finite UVs")


def test_frame_joint_poses():
    # End-to-end: a Frame anchor (`pivot (p) about:(v)`) drives a joint all the way
    # to the Blender empty — its location is the frame origin and its rest rotation
    # is about the frame normal by the DOF default.
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "turret"
        src = """
turret = shape {
  part barrel = box((-0.04, -0.04, 0), (0.04, 0.04, 0.7))
  let m: Frame = pivot((0, 0, 0.2), about: (0, 1, 0))
  joint pitch = hinge barrel to:m -> a: angle in -0.4..0.8 rest: 0.3
}
"""
        nodes = _parse(src)
        objs, rig = Rnd.build(nodes, {})
        bpy.context.scene.frame_set(1)
        e = rig["pitch"]["empty"]
        loc_ok = (e.location - bpy.mathutils.Vector((0, 0, 0.2))).length < 1e-4 \
            if hasattr(bpy, "mathutils") else (
                abs(e.location.x) < 1e-4 and abs(e.location.y) < 1e-4
                and abs(e.location.z - 0.2) < 1e-4)
        ax = e.rotation_quaternion.axis
        axis_ok = abs(abs(ax.y) - 1) < 1e-3 and abs(ax.x) < 1e-3 and abs(ax.z) < 1e-3
        ang_ok = abs(e.rotation_quaternion.angle - 0.3) < 1e-3
        if loc_ok and axis_ok and ang_ok:
            PASS.append("frame→joint: empty at frame origin, rest-rotated about frame normal")
        else:
            FAIL.append(f"frame→joint pose: loc={tuple(e.location)} "
                        f"axis={tuple(ax)} angle={e.rotation_quaternion.angle:.3f} "
                        f"(loc={loc_ok} axis={axis_ok} ang={ang_ok})")
    except Exception as exc:
        FAIL.append(f"frame→joint pose: raised {type(exc).__name__}: {exc}")


def test_frame_binder_places():
    # A `of { f: Frame -> … f … }` closure CONSUMES the frame to place its own geometry
    # (§7.1): the stamp binds the REAL frame value (`f.origin` is the ring point, not
    # float(idx)) and does NOT re-pose the result (re-posing would double-transform a
    # world-space construction). So a cube moved to `f.origin` lands ON the ring (radius
    # ~1), not doubled (~2) nor stacked at the origin (~0). A closure that IGNORES the
    # frame is still posed as before.
    import math as _m
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "fb"
        objs, _ = Rnd.build(_parse("""
fb = shape {
  part studs = place(ring(count: 6, radius: 1)) of { f: Frame -> cube(0.06) |> move(f.origin) }
}
"""), {})
        r1 = [_m.hypot(v.co.x, v.co.y) for v in next(o for o in objs if o.name == "studs").data.vertices]
        placed_ok = bool(r1) and 0.9 < min(r1) and max(r1) < 1.1   # on the ring, not 2× / 0

        Rnd.clear_scene(); Rnd.MAIN_SHAPE = "fi"
        objs2, _ = Rnd.build(_parse("""
fi = shape {
  part studs = place(ring(count: 6, radius: 1)) of { f: Frame -> cube(0.06) }
}
"""), {})
        r2 = [_m.hypot(v.co.x, v.co.y) for v in next(o for o in objs2 if o.name == "studs").data.vertices]
        posed_ok = bool(r2) and 0.9 < min(r2) and max(r2) < 1.1    # frame-ignoring → still posed

        if placed_ok and posed_ok:
            PASS.append("Frame binder: f.origin is the real ring point; a frame-consuming "
                        "closure self-places (no double-transform), a frame-ignoring one poses")
        else:
            FAIL.append(f"Frame binder: placed_ok={placed_ok} (r {min(r1):.2f}..{max(r1):.2f}) "
                        f"posed_ok={posed_ok} (r {min(r2):.2f}..{max(r2):.2f})")
    except Exception as exc:
        import traceback; traceback.print_exc()
        FAIL.append(f"Frame binder: raised {type(exc).__name__}: {exc}")


def test_edges():
    # `edges`/`∂`/`∩` are first-class PATH geometry (a Group of Paths), assembled by
    # connectivity (M1): a direction/normal family stays disjoint; a face rim (`∂`) is
    # one closed loop; `∂A ∩ ∂B` is the shared edge. Bare edges render nothing (like a
    # Path); solid `∩` still booleans (regression).
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import realize as _RZ
    from aitna.bpy import evaluator as _E

    def paths(src, name):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = name
        prts, _, _ = _E.eval_assembly(Rnd.main_shape(_parse(src), name), {})
        return [_RZ._edges_paths(g) for _, g in prts]

    try:
        # direction family: 4 vertical edges of a cube, disjoint → 4 paths of 2 pts
        d = paths('s = shape {\n  part e = edges(cube(1), direction: (0, 0, 1))\n}', "s")[0]
        dir_ok = len(d) == 4 and all(len(p) == 2 for p in d)
        # ∂ of the top face → one closed loop (5 pts: 4 edges + return)
        b = paths('s = shape {\n  part e = ∂ (planar(normal: (0, 0, 1)) on cube(1))\n}', "s")[0]
        bnd_ok = len(b) == 1 and len(b[0]) == 5
        # ∂top ∩ ∂front → one shared edge (2 pts)
        sh = paths('s = shape {\n  part e = ∂ (planar(normal: (0, 0, 1)) on cube(1)) ∩ ∂ (planar(normal: (1, 0, 0)) on cube(1))\n}', "s")[0]
        shr_ok = len(sh) == 1 and len(sh[0]) == 2
        # regression: two solids still boolean to a real solid (not an edge value)
        Rnd.clear_scene(); Rnd.MAIN_SHAPE = "s"
        prts, _, _ = _E.eval_assembly(
            Rnd.main_shape(_parse('s = shape {\n  part e = cube(1) ∩ sphere(0.6)\n}'), "s"), {})
        obj = _RZ.realize(prts[0][1])
        bool_ok = obj is not None and len(obj.data.polygons) > 50

        # edges as a SWEEP RAIL (M2 group-map): 4 vertical edges → 4 tubes; a closed rim
        # → one loop tube; both carry an arc-length U (0..1) for a travelling trace.
        import bmesh as _bm
        def sweep_stats(src):
            Rnd.clear_scene(); Rnd.MAIN_SHAPE = "s"
            objs, _ = Rnd.build(_parse(src), {})
            o = objs[0]
            b = _bm.new(); b.from_mesh(o.data)
            seen, isl = set(), 0
            for v in b.verts:
                if v.index in seen:
                    continue
                isl += 1; st = [v]
                while st:
                    x = st.pop()
                    if x.index in seen:
                        continue
                    seen.add(x.index)
                    st.extend(e.other_vert(x) for e in x.link_edges)
            uvl = b.loops.layers.uv.active
            us = [l[uvl].uv.x for f in b.faces for l in f.loops] if uvl else []
            # non-manifold edge count (edges not shared by exactly 2 faces)
            nonman = sum(1 for e in b.edges if len(e.link_faces) != 2)
            b.free()
            return isl, (min(us), max(us)) if us else None, nonman
        i4, u4, nm4 = sweep_stats('s = shape {\n  part t = sweep(disc(0.04)) along edges(cube(1), direction: (0, 0, 1))\n}')
        i1, u1, nm1 = sweep_stats('s = shape {\n  part t = sweep(disc(0.04)) along (∂ (planar(normal: (0, 0, 1)) on cube(1)))\n}')
        # the closed rim tube must be a CLEAN 2-manifold torus: the seam corner is
        # mitred (cyclic frames) and carries no doubled end-caps — every edge borders
        # exactly two faces (nm1 == 0). A butted/double-capped seam would leave
        # non-manifold edges here.
        sweep_ok = (i4 == 4 and u4 is not None and u4[1] > 0.9
                    and i1 == 1 and u1 is not None and u1[1] > 0.9 and nm1 == 0)

        # BOOLEAN-SPLIT FACE: when a prior boolean notches a face, that face comes
        # back as several coplanar fragments sharing interior seam edges. `∂` must
        # return the TOPOLOGICAL boundary of the selected region (edges bordering
        # exactly one selected fragment) — the outer rim + hole loops — NOT the
        # interior seams. Compute the ground-truth boundary independently from the
        # realized mesh and assert `∂` matches it exactly (and strictly excludes the
        # seams that the naive "all edges of every fragment" collection would keep).
        import bmesh as _bmesh2
        from mathutils import Vector as _Vec
        # a box punched fully THROUGH the top (height 1.4 > cube's 1.0) → a clean
        # square hole in the top plane, no blind-pocket floor to confuse the check.
        SOLID = ("(cube((2,2,1))) ∖ ((cube((0.7,0.7,1.4))) |> move((0.3,0.2,0)))")
        Rnd.clear_scene(); Rnd.MAIN_SHAPE = "s"
        objs, _ = Rnd.build(_parse(f"s = shape {{ part p = {SOLID} }}"), {})
        bmS = _bmesh2.new(); bmS.from_mesh(objs[0].data); bmS.normal_update()
        up = _Vec((0, 0, 1))
        topf = [f for f in bmS.faces if f.normal.length > 1e-9
                and f.normal.normalized().dot(up) > 0.966]
        topset = set(topf)
        allk, bndk = set(), set()
        for f in topf:
            for e in f.edges:
                k = frozenset((_RZ._seg_key(tuple(e.verts[0].co)),
                               _RZ._seg_key(tuple(e.verts[1].co))))
                allk.add(k)
                if sum(1 for lf in e.link_faces if lf in topset) == 1:
                    bndk.add(k)
        bmS.free()
        # the ∂ path edge-set, from the actual selector output
        sp = paths(f"s = shape {{ part e = ∂ (planar(normal:(0,0,1)) on ({SOLID})) }}", "s")[0]
        seg_keys = set()
        for p in sp:
            for a, b2 in zip(p, p[1:]):
                seg_keys.add(frozenset((_RZ._seg_key(a), _RZ._seg_key(b2))))
        zs = [round(pt[2], 3) for p in sp for pt in p]
        split_ok = (len(topf) > 1                       # boolean really split the face
                    and len(bndk) < len(allk)           # seams exist to be excluded
                    and seg_keys == bndk                 # ∂ == true region boundary
                    and all(_RZ._seg_key(p[0]) == _RZ._seg_key(p[-1]) for p in sp)
                    and set(zs) == {0.5})                # every rim vertex on the top plane

        if dir_ok and bnd_ok and shr_ok and bool_ok and sweep_ok and split_ok:
            PASS.append("edges: direction/∂/∩ paths + solid∩ regression + sweep-rail (M2) + "
                        "arc-length UV + closed-rail mitred seam (2-manifold) + "
                        "boolean-split ∂ (interior seams excluded)")
        else:
            FAIL.append(f"edges: dir={dir_ok} boundary={bnd_ok} shared={shr_ok} "
                        f"bool={bool_ok} sweep={sweep_ok} split={split_ok} "
                        f"(i4={i4} u4={u4} i1={i1} u1={u1} nm1={nm1} split_edges={len(seg_keys)})")
    except Exception as exc:
        FAIL.append(f"edges: raised {type(exc).__name__}: {exc}")


def test_curved_boundary():
    # `∂ (planar on <curved solid> normal:n)` on a CURVED solid. `normal:` selects a
    # CONE of tessellation facets (those within ~15° of n), so a curved wall resolves to
    # a strip of facets; the region-boundary rule (edges on exactly one selected facet)
    # then merges that strip into ONE clean rim and drops the interior tessellation seams
    # — the same fix that excludes boolean seams. Asserts real geometry, not facet counts.
    from aitna.parser_postfreeze import parse as _parse
    from aitna.bpy import realize as _RZ
    from aitna.bpy import evaluator as _E
    import math

    def loops(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "s"
        prts, _, _ = _E.eval_assembly(Rnd.main_shape(_parse(src), "s"), {})
        return _RZ._edges_paths(prts[0][1])

    def closed(p):
        return _RZ._seg_key(p[0]) == _RZ._seg_key(p[-1])

    try:
        # (1) cyl top rim: one closed circle in the top plane (z≈0.5, radius≈0.5)
        top = loops('s = shape {\n  part e = ∂ (planar(normal: (0, 0, 1)) on cyl(0.5, 1))\n}')
        tp = [pt for p in top for pt in p]
        top_ok = (len(top) == 1 and closed(top[0])
                  and all(abs(pt[2] - 0.5) < 1e-3 for pt in tp)
                  and all(abs(math.hypot(pt[0], pt[1]) - 0.5) < 1e-2 for pt in tp))
        # (2) cyl side (∂ +X) on the CURVED wall: the facet cone merges into ONE loop
        # (no leaked vertical tessellation seams), spanning the full height, on the wall.
        side = loops('s = shape {\n  part e = ∂ (planar(normal: (1, 0, 0)) on cyl(0.5, 1))\n}')
        sp = [pt for p in side for pt in p]
        side_ok = (len(side) == 1 and closed(side[0])
                   and min(q[2] for q in sp) < -0.4 and max(q[2] for q in sp) > 0.4
                   and all(math.hypot(q[0], q[1]) > 0.48 and q[0] > 0 for q in sp))
        # (3) sphere cap (∂ +Z): one closed latitude circle above the equator
        sph = loops('s = shape {\n  part e = ∂ (planar(normal: (0, 0, 1)) on sphere(0.6))\n}')
        hp = [pt for p in sph for pt in p]
        z0 = hp[0][2]
        sph_ok = (len(sph) == 1 and closed(sph[0]) and z0 > 0.5
                  and all(abs(pt[2] - z0) < 1e-3 for pt in hp))

        if top_ok and side_ok and sph_ok:
            PASS.append("curved ∂: cyl-top circle + cyl-side facet-cone merged to one "
                        "full-height loop + sphere-cap latitude (tessellation seams dropped)")
        else:
            FAIL.append(f"curved ∂: top={top_ok}({len(top)}) side={side_ok}({len(side)}) "
                        f"sphere={sph_ok}({len(sph)})")
    except Exception as exc:
        FAIL.append(f"curved ∂: raised {type(exc).__name__}: {exc}")


def test_edge_wireframe_anim():
    # The marquee composition: edges → sweep → emissive tube wireframe, animated two
    # ways. (1) PULSING: emission_strength as a param keyframes uniformly (composes with
    # the shipped material-channel anim). (2) TRAVELLING TRACE: `flow` (a param) scrolls
    # a bright band along the tube's arc-length U — an `aitna_flow` Value node keyframed
    # per frame (native EEVEE shader, no mesh rebuild; exports as a scrolling emissive).
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    try:
        # (1) pulsing wireframe
        pulse_src = """
glow = shape {
  param pulse: ratio in 0..1 = 0
  part wires = sweep(disc(0.03)) along edges(cube(1))
  let neon: Material = material(emission: (0.2, 0.9, 1), emission_strength: 1 + 8 * pulse)
  finish wires with:neon
  animate pulse loop period: 1.5
}
"""
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "glow"
        nodes = _parse(pulse_src)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        objs, rig = Rnd.build(nodes, {})
        _, _, material, _ = Rnd.resolve_channels(sd, rig, None, nodes, None)
        Rnd.drive_materials(sd, material, 10, nodes, None)
        bsdf = next(n for n in objs[0].data.materials[0].node_tree.nodes
                    if n.type == "BSDF_PRINCIPLED")
        es = bsdf.inputs.get("Emission Strength")
        pv = []
        for f in range(1, 11):
            bpy.context.scene.frame_set(f); pv.append(es.default_value)
        pulse_ok = [n for n, _ in material] == ["pulse"] and (max(pv) - min(pv)) > 4.0

        # (2) travelling trace
        trace_src = """
tracer = shape {
  param phase: ratio in 0..1 = 0
  part wires = sweep(disc(0.03)) along edges(cube(1))
  let tr: Material = material(emission: (1, 0.4, 0.1), emission_strength: 9, flow: phase, flow_width: 0.15)
  finish wires with:tr
  animate phase loop period: 2
}
"""
        Rnd.clear_scene(); Rnd.MAIN_SHAPE = "tracer"
        nodes = _parse(trace_src)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        objs, rig = Rnd.build(nodes, {})
        _, _, material, _ = Rnd.resolve_channels(sd, rig, None, nodes, None)
        trace_chan = [n for n, _ in material] == ["phase"]
        Rnd.drive_materials(sd, material, 12, nodes, None)
        fv = objs[0].data.materials[0].node_tree.nodes.get("aitna_flow")
        fvv = []
        if fv is not None:
            for f in range(1, 13):
                bpy.context.scene.frame_set(f); fvv.append(fv.outputs[0].default_value)
        trace_ok = fv is not None and trace_chan and fvv and min(fvv) < 0.1 and max(fvv) > 0.8

        if pulse_ok and trace_ok:
            PASS.append("edge wireframe anim: pulsing emission (Δ>4) + travelling trace "
                        f"(aitna_flow sweeps {min(fvv):.2f}→{max(fvv):.2f} along U)")
        else:
            FAIL.append(f"edge wireframe anim: pulse={pulse_ok}(Δ={max(pv)-min(pv):.1f}) "
                        f"trace={trace_ok}(flow={fvv[:3] if fvv else None}…)")
    except Exception as exc:
        FAIL.append(f"edge wireframe anim: raised {type(exc).__name__}: {exc}")


def test_selective_bevel():
    # SELECTIVE bevel/round — chamfer/fillet only the edges a selector names, resolved
    # against the solid's bmesh by exact position match. Must handle corners where several
    # selected edges meet AND partial corners (only some edges selected). Global bevel
    # (all edges) is unchanged.
    from aitna.parser_postfreeze import parse as _parse
    def nf(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return sum(len(o.data.polygons) for o in objs)
    try:
        base = nf('t = shape {\n  part p = cube(1)\n}')                       # 6
        glob = nf('t = shape {\n  part p = cube(1) |> bevel(0.08)\n}')         # all 12 edges
        top = nf('t = shape {\n  part p = cube(1) |> round(∂ (planar(normal: (0, 0, 1)) on cube(1)), radius: 0.08)\n}')  # 4-edge rim + corners
        vert = nf('t = shape {\n  part p = cube(1) |> bevel(edges(cube(1), direction: (0, 0, 1)), radius: 0.08)\n}')      # 4 verticals
        one = nf('t = shape {\n  part p = cube(1) |> bevel(∂ (planar(normal: (0, 0, 1)) on cube(1)) ∩ ∂ (planar(normal: (1, 0, 0)) on cube(1)), radius: 0.08)\n}')  # 1 shared edge
        # partial corner on a triangular prism (3-edge apex; select just the 3 side edges)
        prism = nf('t = shape {\n  part p = prism(3, 0.5, 0.8) |> bevel(edges(prism(3, 0.5, 0.8), direction: (0, 0, 1)), radius: 0.05)\n}')
        prism_base = nf('t = shape {\n  part p = prism(3, 0.5, 0.8)\n}')
        # ordering: each selective count sits strictly between base and global; a single
        # shared edge is the smallest change; the prism gained geometry from its bevel.
        ok = (base < one < top <= glob and base < one < vert < glob
              and top > base and prism > prism_base)
        if ok:
            PASS.append("selective bevel: rim / family / shared edge + prism corner (partial), "
                        f"global unchanged (base={base} one={one} rim={top} vert={vert} glob={glob})")
        else:
            FAIL.append(f"selective bevel: base={base} one={one} top={top} vert={vert} "
                        f"glob={glob} prism={prism}/{prism_base}")
    except Exception as exc:
        FAIL.append(f"selective bevel: raised {type(exc).__name__}: {exc}")


def test_bridge():
    # E7 P3: `bridge a b` auto-skins a zero-DOF wall between two built solids' nearest
    # usable faces and returns ONE solid spanning both — no profile/face args.
    from aitna.parser_postfreeze import parse as _parse
    src = ('bt = shape {\n  let a: Solid = cyl(radius: 0.3, height: 0.5)\n  let b: Solid = cyl(radius: 0.3, height: 0.5) |> move((1.6, 0, 0))\n  part joined = bridge(a, b)\n}')
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "bt"
        objs, _ = Rnd.build(_parse(src), {})
        j = next((o for o in objs if o.name == "joined"), None)
        # one part -> one object; transforms are baked, so vertex coords are world.
        xs = [v.co.x for v in j.data.vertices] if j else []
        span = (max(xs) - min(xs)) if xs else 0.0
        nfaces = len(j.data.polygons) if j else 0
        # watertight: no boundary edge (each edge borders 2 faces) — the seam is sealed
        # (caps deleted + loops bridged), not a floating merged wall over the caps.
        import bmesh as _bmesh
        boundary = -1
        if j:
            tb = _bmesh.new(); tb.from_mesh(j.data)
            boundary = sum(1 for e in tb.edges if e.is_boundary)
            tb.free()
        # two 0.6-dia cyls centred 1.6 apart -> X span ~2.2; faces = both cyls + bridge
        obj_ok = j is not None and len(objs) == 1
        span_ok = span > 1.8
        faces_ok = nfaces > 12
        watertight = boundary == 0
        if obj_ok and span_ok and faces_ok and watertight:
            PASS.append("bridge: zero-DOF seam joins two solids into one WATERTIGHT solid")
        else:
            FAIL.append(f"bridge: objs={len(objs)} span={span:.2f} faces={nfaces} "
                        f"boundary_edges={boundary}")
    except Exception as exc:
        FAIL.append(f"bridge: raised {type(exc).__name__}: {exc}")


def test_bridge_keeps_the_texture_space():
    # AF-487: the texture position is on the CORNERS of the faces, and a bridge copies the faces.
    # Both cylinders are leaves, the second with a placement, so each corner of the two reads a
    # position inside the one cylinder, and the corners of the band read those of their vertices.
    from aitna.parser_postfreeze import parse as _parse
    import numpy as np
    for name, turn in (("placed", "align(frame((1.6, 0, 0), normal: (0, 0, 1), up: (0, 1, 0)))"),
                       ("moved", "move((1.6, 0, 0))")):
        src = ("bt = shape {\n  let a: Solid = cyl(radius: 0.3, height: 0.5)\n"
               f"  let b: Solid = cyl(radius: 0.3, height: 0.5) |> {turn}\n  part joined = bridge(a, b)\n}}")
        Rnd.clear_scene()
        Rnd.BASE_DIR, Rnd.MAIN_SHAPE = None, "bt"
        objs, _ = Rnd.build(_parse(src), {})
        me = next(o for o in objs if o.name == "joined").data
        co = Rnd.R._corner_co(me)
        want = co.copy()
        if name == "placed":
            want[co[:, 0] > 0.8, 0] -= 1.6
        a = me.attributes.get("aitna_tex")
        got = np.zeros(3 * len(me.loops))
        if a is not None and a.domain == "CORNER":
            a.data.foreach_get("vector", got)
        off = float(np.abs(got.reshape(-1, 3) - want).max())
        (PASS if off < 1e-5 else FAIL).append(f"bridge texture space, {name}: off by {off:.6f}")


def test_fill_and_faces():
    # E7/fuzzer follow-up: `fill (closed path)` → a planar Surface (the region it
    # bounds); `faces(solid)` → its faces as Surfaces. Both were checker-accepted but
    # realizer-dropped (found by the fuzzer); now realized.
    #
    # The `faces(solid)[k]` sub-cases left with SUBSCRIPTING (DECISIONS.md
    # 2026-08-12). One face is now selected by MEANING — `faces(s, normal:…)` — so
    # that is what this pins. The canonical face ORDER survives as an INTERNAL
    # determinism property of `_face_polys` (it sorts by `_fkey`, normal then
    # centroid, so a paint order does not wander between builds); it is no longer
    # observable from source, and no author-facing test can pin it.
    from aitna.parser_postfreeze import parse as _parse

    def build(src, part="p"):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return next((o for o in objs if o.name == part), None)

    def n0(src):
        o = build(src)
        return tuple(round(x, 2) for x in o.data.polygons[0].normal) if o and o.data.polygons else None

    try:
        # fill a circle → a single planar face
        f = build('t = shape {\n  part p = fill(circle(0.4))\n}')
        fill_ok = f is not None and len(f.data.polygons) == 1 and len(f.data.vertices) >= 3
        # fill then thicken → a closed slab (a solid, >1 face)
        fs = build('t = shape {\n  part p = fill(rect(0.6, 0.4)) |> thicken(0.05)\n}')
        slab_ok = fs is not None and len(fs.data.polygons) >= 5
        # ONE face, named by MEANING: `normal:(0,0,1)` is the +Z face — one quad,
        # 4 verts, on a cube.
        fk = build('t = shape {\n  part p = faces(cube(1), normal: (0, 0, 1))\n}')
        face_ok = fk is not None and len(fk.data.polygons) == 1 and len(fk.data.vertices) == 4
        # bare faces(cube) → all six faces
        fa = build('t = shape {\n  part p = faces(cube(1))\n}')
        all_ok = fa is not None and len(fa.data.polygons) == 6
        # the SAME selector reaches the -X face, so a face is addressable in any
        # direction without an ordinal.
        canon_ok = (n0('t = shape {\n  part p = faces(cube(1), normal: (-1, 0, 0))\n}') == (-1.0, 0.0, 0.0))
        # PRINCIPLED selector: normal:(0,0,1) picks the +Z face on any solid — the
        # cube above, and a cylinder whose +Z face is its cap.
        sel_ok = (n0('t = shape {\n  part p = faces(cube(1), normal: (0, 0, 1))\n}') == (0.0, 0.0, 1.0)
                  and n0('t = shape {\n  part p = faces(cyl(0.4, 0.8), normal: (0, 0, 1))\n}') == (0.0, 0.0, 1.0))
        if fill_ok and slab_ok and face_ok and all_ok and canon_ok and sel_ok:
            PASS.append("fill/faces: fill loop; faces by normal: selector")
        else:
            FAIL.append(f"fill/faces: fill={fill_ok} slab={slab_ok} face={face_ok} "
                        f"all={all_ok} canon={canon_ok} sel={sel_ok}")
    except Exception as exc:
        FAIL.append(f"fill/faces: raised {type(exc).__name__}: {exc}")


def test_detail_ops():
    # `panel`/`inset` are SUGAR: additive composites on a cardinal face (from the
    # analytic AABB), not booleans. panel dist:grid = rows×cols raised plates; panel
    # dist:voronoi = organic cells (half-plane-clip → inset → extrude); inset = a frame.
    from aitna.parser_postfreeze import parse as _parse

    def nf(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return sum(len(o.data.polygons) for o in objs)

    try:
        # base cube (6) + 3×3 = 9 plates × 6 = 54  → 60
        grid_ok = nf('t = shape {\n  part p = cube(1) |> (panel(rows: 3, cols: 3, gap: 0.06) on planar(normal: (0, 0, 1)))\n}') == 60
        # base cube (6) + 4 frame bars (24) + 1 plate (6) = 36
        ins_ok = nf('t = shape {\n  part p = cube(1) |> (inset(size: (0.7, 0.5)) on planar(normal: (0, 0, 1)))\n}') == 36
        # a side face works too (any cardinal): base + 4 plates = 30
        side_ok = nf('t = shape {\n  part p = cube(1) |> (panel(dist: grid, rows: 2, cols: 2, gap: 0.05) on planar(normal: (1, 0, 0)))\n}') == 30
        # gaps swallow the face → graceful (base only)
        graceful = nf('t = shape {\n  part p = cube(1) |> (panel(rows: 3, cols: 3, gap: 0.5) on planar(normal: (0, 0, 1)))\n}') == 6
        # dist:voronoi → organic cell panels: base (6) + N cell prisms (each >6 faces)
        vor = nf('t = shape {\n  part p = cube(1) |> (panel(dist: voronoi, count: 12, gap: 0.02, seed: 3) on planar(normal: (0, 0, 1)))\n}')
        vor_ok = vor > 60          # clearly more than the base + a few grid plates
        if grid_ok and ins_ok and side_ok and graceful and vor_ok:
            PASS.append("detail: panel dist:grid + dist:voronoi cells + inset (sugar, any cardinal)")
        else:
            FAIL.append(f"detail: grid={grid_ok} inset={ins_ok} side={side_ok} "
                        f"graceful={graceful} voronoi={vor_ok}({vor})")
    except Exception as exc:
        FAIL.append(f"detail ops: raised {type(exc).__name__}: {exc}")


def test_fracture():
    # `fracture` is DESTRUCTIVE: it splits one solid into a group of fragment solids
    # (the 3-D sibling of `panel`). dist:grid dices the bbox into nx×ny×nz blocks;
    # dist:voronoi / dist:poisson carve organic shards (solid ∩ Voronoi-cell per seed).
    # Correctness = the mesh really separates into N connected components (islands).
    from aitna.parser_postfreeze import parse as _parse
    import bmesh as _bmesh

    def islands(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        n = 0
        for o in objs:
            bm = _bmesh.new(); bm.from_mesh(o.data)
            seen = set()
            for v in bm.verts:
                if v.index in seen:
                    continue
                n += 1; stack = [v]
                while stack:
                    x = stack.pop()
                    if x.index in seen:
                        continue
                    seen.add(x.index)
                    for e in x.link_edges:
                        stack.append(e.other_vert(x))
            bm.free()
        return n

    try:
        # grid dice: 4×1×2 = 8 separate block fragments
        grid_n = islands('t = shape {\n  part p = cube((1, 0.4, 0.6)) |> fracture(dist: grid, nx: 4, ny: 1, nz: 2, gap: 0.03)\n}')
        grid_ok = grid_n == 8
        # voronoi shards: a cube split into several organic pieces (≥3 survive)
        vor_n = islands('t = shape {\n  part p = cube((1.2, 1.2, 1.2)) |> fracture(dist: voronoi, count: 8, gap: 0.03, seed: 2)\n}')
        vor_ok = vor_n >= 3
        # poisson shards: likewise several pieces
        poi_n = islands('t = shape {\n  part p = cube((1, 0.8, 0.8)) |> fracture(dist: poisson, count: 10, gap: 0.02, seed: 5)\n}')
        poi_ok = poi_n >= 3
        if grid_ok and vor_ok and poi_ok:
            PASS.append("fracture: grid dice (8 blocks) + voronoi/poisson shards (islands)")
        else:
            FAIL.append(f"fracture: grid={grid_n}(want 8) voronoi={vor_n}(≥3) "
                        f"poisson={poi_n}(≥3)")
    except Exception as exc:
        FAIL.append(f"fracture: raised {type(exc).__name__}: {exc}")


def test_scatter():
    # scatter: a structured random arrangement of an element (or kit) on a face —
    # jittered/density-culled/flush, deterministic per seed.
    from aitna.parser_postfreeze import parse as _parse

    def counts(src):
        # capture (nfaces, nverts) IMMEDIATELY — a later build clears the scene and
        # invalidates prior object refs (StructRNA removed).
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return (sum(len(o.data.polygons) for o in objs),
                sum(len(o.data.vertices) for o in objs))

    try:
        base = "t = shape { let s: Surface = quad(2, 2)\n  part p = "
        a = counts(base + "scatter(count:12, seed:3) on s of { cube(0.15) } }")
        single_ok = a[0] > 6
        # deterministic: same seed → identical face/vertex counts
        b = counts(base + "scatter(count:12, seed:3) on s of { cube(0.15) } }")
        det_ok = a == b
        # kit picks vary the element → still builds
        k = counts(base + "scatter(count:14, seed:1) on s of [cube(0.12), sphere(0.1)] }")
        kit_ok = k[0] > 6
        # density < 1 culls slots → fewer faces than density 1.0
        full = counts(base + "scatter(count:16, density:1.0, seed:2) on s of { cube(0.1) } }")
        sparse = counts(base + "scatter(count:16, density:0.4, seed:2) on s of { cube(0.1) } }")
        dens_ok = sparse[0] < full[0]
        if single_ok and det_ok and kit_ok and dens_ok:
            PASS.append("scatter: element + kit, deterministic per seed, density culls")
        else:
            FAIL.append(f"scatter: single={single_ok} det={det_ok} kit={kit_ok} dens={dens_ok}")
    except Exception as exc:
        FAIL.append(f"scatter: raised {type(exc).__name__}: {exc}")


def test_map_element():
    # element-wise functional `map`: the closure gets each VALUE (a face-Surface, a
    # group member) — distinct from indexed `map count:` and frame-driven `place`.
    from aitna.parser_postfreeze import parse as _parse

    def nf(src):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse(src), {})
        return sum(len(o.data.polygons) for o in objs)

    try:
        # panel every face: 6 cube faces, each thickened to a 6-face slab = 36
        faces_ok = nf('t = shape {\n  part p = map(faces(cube(1))) of { f: Surface -> f |> thicken(0.05) }\n}') == 36
        # normal: filter → only the +Z face is mapped (one slab = 6)
        filt_ok = nf('t = shape {\n  part p = map(faces(cube(1), normal: (0, 0, 1))) of { f: Surface -> f |> thicken(0.05) }\n}') == 6
        # map over a group of VALUES (each member transformed)
        grp_ok = nf('t = shape {\n  part p = map(group([sphere(0.2), cube(0.3)])) of { s -> s |> move((1, 0, 0)) }\n}') > 0
        # indexed `map count:` still works (regression)
        cnt_ok = nf('t = shape {\n  part p = map(count: 3) of { i: index -> sphere(0.1) |> move((i * 0.4, 0, 0)) }\n}') > 0
        if faces_ok and filt_ok and grp_ok and cnt_ok:
            PASS.append("map: element-wise over faces/group (+ normal:) and indexed count")
        else:
            FAIL.append(f"map element: faces={faces_ok} filt={filt_ok} grp={grp_ok} count={cnt_ok}")
    except Exception as exc:
        FAIL.append(f"map element: raised {type(exc).__name__}: {exc}")


def test_map_faces_marks():
    # TODO "map (faces s)'s element type inherits Closed from the parent shell":
    # a checker-only bug — the closure element for `map (faces s)`/`map (edges s)`
    # was typed with the PARENT shell's Closed trait, so a mark host (which gates
    # on Closed) wrongly refused a per-face element with a diagnostic describing
    # the parent, not the face. The evaluator was always correct (one single-face
    # node per face); this pins BOTH tiers end-to-end: the checker now accepts the
    # badges idiom with zero diagnostics, AND the evaluator actually produces one
    # ChartedMark per face (not a Group{Closed} degenerate).
    from aitna.parser_postfreeze import parse as _parse
    from aitna import ast as A
    from aitna.checker import check_text, HARD
    from aitna.bpy import evaluator as E
    from aitna.bpy import geo as G

    src = """
badged = shape {
  part blk = cube((0.5, 0.5, 0.5))
  part panels = map(faces(blk)) of { f: Surface -> f |> thicken(0.01) }
  surface badges = map(faces(blk)) of { f: Surface -> (disc(0.1) on f) @ center }
}
"""
    try:
        r = check_text(src, name="<map_faces_marks>")
        # VALID means zero HARD-error diagnostics (checker.py docstring) — an
        # I-LET improvement notice (the two `map (faces blk)` calls are the same
        # sub-expression) is orthogonal to this fix and expected here.
        checker_clean = not any(d.code in HARD for d in r.diagnostics)
        sd = next(n for n in _parse(src) if isinstance(n, A.ShapeDef))
        env = E.Env(sd, {})
        badges = env._resolve_def("badges")
        marks_ok = (isinstance(badges, G.Group) and len(badges.items) == 6
                    and all(isinstance(it, E.ChartedMark) for it in badges.items)
                    and sorted(it.host.index for it in badges.items) == list(range(6)))
        panels = env._resolve_def("panels")
        panels_ok = isinstance(panels, G.Group) and len(panels.items) == 6
        if checker_clean and marks_ok and panels_ok:
            PASS.append("map (faces s): a mark host is no longer typed Closed "
                        "(checker clean + 6 per-face ChartedMarks evaluated)")
        else:
            FAIL.append(f"map faces marks: checker_clean={checker_clean} "
                        f"marks_ok={marks_ok} panels_ok={panels_ok} "
                        f"diags={[(d.code, d.msg) for d in r.diagnostics]}")
    except Exception as exc:
        FAIL.append(f"map faces marks: raised {type(exc).__name__}: {exc}")

    # control: a genuinely closed shell (∂ solid, the WHOLE boundary) still refuses.
    closed_src = """
bad = shape {
  part blk = cube((0.5, 0.5, 0.5))
  surface badge = (disc(0.1) on (∂ blk)) @ center
}
"""
    r2 = check_text(closed_src, name="<map_faces_marks_closed>")
    still_refuses = any(d.code == "E-CAP" and "closed shell" in d.msg for d in r2.diagnostics)
    if still_refuses:
        PASS.append("map (faces s): a genuinely closed shell (∂ solid) still E-CAPs")
    else:
        FAIL.append(f"map faces marks control: expected E-CAP closed-shell refusal, "
                    f"got {[(d.code, d.msg) for d in r2.diagnostics]}")


def test_material_name_slot():
    # E7 P1 C7: a `material name:"…"` finish names the bpy material (→ the GLB slot) so
    # a runtime palette inherits by name; a material with no `name:` has the name of its `let`.
    from aitna.parser_postfreeze import parse as _parse
    src = ('mn = shape {\n  part hull = cube(1)\n  part lamp = sphere(0.3) |> move((0, 0, 0.9))\n  let steel: Material = material(name: "FrostWhite", base_colour: (0.55, 0.58, 0.62), metallic: 1)\n  let plain: Material = material(base_colour: (0.2, 0.2, 0.2))\n  finish hull with:steel\n  finish lamp with:plain\n}')
    try:
        Rnd.clear_scene()
        Rnd.BASE_DIR = None
        Rnd.MAIN_SHAPE = "mn"
        objs, _ = Rnd.build(_parse(src), {})
        by = {o.name: o for o in objs}
        named = by["hull"].data.materials[0].name
        anon = by["lamp"].data.materials[0].name
        # Blender may suffix a duplicate name with .001 — match the stem.
        named_ok = named.split(".")[0] == "FrostWhite"
        anon_ok = anon.split(".")[0] == "plain"
        if named_ok and anon_ok:
            PASS.append("materials: name: carries onto the bpy/GLB material slot")
        else:
            FAIL.append(f"material name slot: named={named!r} anon={anon!r}")
    except Exception as exc:
        FAIL.append(f"material name slot: raised {type(exc).__name__}: {exc}")


MIRROR_PADDLES = """
paddle_unit = shape {
  param stroke: angle in 0..tau = 0
  part hub = cyl(radius: 0.04, height: 0.1) |> roty(pi / 2) |> move((0.2, 0, 0.3))
  part blade = cube((0.03, 0.3, 0.06)) |> move((0.2, 0.18, 0.3))
  joint row = hinge blade to:(hub @ axis) -> b = 0.15 + 0.5 * sin(stroke)
}

rower = shape {
  param stroke: angle in 0..tau = 0
  animate stroke loop
  part hull_box = cube((0.3, 0.5, 0.2)) |> move((0, 0, 0.3))
  part paddles = mirror(axis: x) of { paddle_unit(stroke: stroke) }
}
"""


def test_mirror_of_a_list_varies_the_part_per_side():
    # `mirror(…) of [a, b]` — the instance ordinal spelled positionally: copy 0 is
    # the original and takes `a`, copy 1 is the reflection and takes `b`. This is
    # the RAW-GEO tier of the cycle (a sub-shape body takes the instance path);
    # both sides land in ONE part, so the evidence is the realized geometry: the
    # +x half is the box alone, and the −x half is the reflected cylinder alone.
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        objs, _ = Rnd.build(_parse("""
t = shape {
  part pair = mirror(axis: x) of [cube((0.2, 0.2, 0.2)) |> move((0.4, 0, 0)),
                                  cyl(0.05, 0.6) |> move((0.4, 0, 0))]
}
"""), {})
        pair = [o for o in objs if o.name == "pair"]
        if len(pair) != 1:
            FAIL.append(f"mirror-cycle: expected one `pair` part, got {[o.name for o in objs]}")
            return
        pts = Rnd._eval_world_pts(pair)
        pos = [p for p in pts if p[0] > 0]        # the ORIGINAL side: the box
        neg = [p for p in pts if p[0] < 0]        # the REFLECTED side: the cylinder
        # the box is 0.2 tall and the cylinder 0.6 — the two sides differ in z reach,
        # which is only true when each side took its OWN list entry.
        box_h = max(p[2] for p in pos) - min(p[2] for p in pos)
        cyl_h = max(p[2] for p in neg) - min(p[2] for p in neg)
        if not (abs(box_h - 0.2) < 1e-4 and abs(cyl_h - 0.6) < 1e-4):
            FAIL.append(f"mirror-cycle: side heights {box_h:.3f}/{cyl_h:.3f} — each side "
                        f"must take its own `elems[i % len]` entry")
        else:
            PASS.append("mirror `of [a, b]`: each side takes its own list entry")
    except Exception as exc:
        FAIL.append(f"mirror-cycle raised {type(exc).__name__}: {exc}")


def test_mirror_pose_world_symmetry():
    # END-TO-END transform-law check (opsem 3.2.1): a mirrored pair driven to a
    # NONZERO, ASYMMETRIC pose must occupy mirror-image positions in WORLD
    # space — same y/z reach, x negated. Before hinge axes were treated as
    # pseudovectors, the reflected copy swung the opposite way (anti-mirror)
    # and its blade ended up at a different height.
    import bpy
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene()
        nodes = _parse(MIRROR_PADDLES)
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef"
                  and n.name == "rower")
        Rnd.MAIN_SHAPE = "rower"
        objs, rig = Rnd.build(nodes, {})
        blades = sorted((o for o in objs if "blade" in o.name), key=lambda o: o.name)
        if len(blades) != 2:
            FAIL.append(f"mirror-pose: expected 2 blades, got {[o.name for o in blades]}")
            return
        Rnd.pose_rig(sd, rig, nodes, None, requested="stroke", nframes=8)
        bpy.context.scene.frame_set(3)   # ~quarter cycle: bend well off rest
        cents = []
        for ob in blades:
            pts = Rnd._eval_world_pts([ob])
            n = len(pts) or 1
            cents.append(tuple(sum(p[k] for p in pts) / n for k in range(3)))
        c0, c1 = cents
        mirror_ok = (abs(c0[0] + c1[0]) < 1e-4
                     and abs(c0[1] - c1[1]) < 1e-4
                     and abs(c0[2] - c1[2]) < 1e-4)
        moved = abs(c0[1] - 0.33) + abs(c0[2] - 0.3)   # off the rest centroid
        if not mirror_ok:
            FAIL.append(f"mirror-pose: posed blades are not mirror images: {c0} vs {c1}")
        elif moved < 0.02:
            FAIL.append(f"mirror-pose: pose did not move the blades (centroid {c0})")
        else:
            PASS.append("mirror-pose: posed mirrored pair is a true world mirror image")
        _save_render("mirror_pose_symmetry")
    except Exception as exc:
        FAIL.append(f"mirror-pose: raised {type(exc).__name__}: {exc}")


def test_mirror_winding_outward():
    # The re-derive rule's mesh half: a reflecting bake flips winding back so
    # faces stay outward (shading, booleans, the geometry review all assume it).
    # Discriminator: SIGNED volume — an inside-out lobe contributes negative
    # volume, so a mirrored pair with one inverted copy sums to ~0 while a
    # correct pair sums to ~2x the single lobe. (A naive per-poly outwardness
    # check against the merged centroid false-positives on the inner faces of
    # a two-lobe object.)
    import bmesh as _bmesh

    def signed_volume(src):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(src), {})
        total = 0.0
        for ob in objs:
            if getattr(ob, "data", None) is None or not hasattr(ob.data, "polygons"):
                continue
            bm = _bmesh.new()
            bm.from_mesh(ob.data)
            total += bm.calc_volume(signed=True)
            bm.free()
        return total

    try:
        single = signed_volume("""
w = shape {
  part fin = cube(0.3) |> bevel(0.04) |> move((0.4, 0, 0.15))
}
""")
        pair = signed_volume("""
w = shape {
  part fins = mirror(axis: x) of { cube(0.3) |> bevel(0.04) |> move((0.4, 0, 0.15)) }
}
""")
        if single <= 0.01:
            FAIL.append(f"mirror-winding: single lobe volume degenerate ({single:.4f})")
        elif abs(pair - 2 * single) < 0.1 * single:
            PASS.append("mirror-winding: reflected copy keeps outward faces (signed volume 2x)")
        else:
            FAIL.append(f"mirror-winding: pair signed volume {pair:.4f} vs single "
                        f"{single:.4f} — a reflected lobe is inside-out")
    except Exception as exc:
        FAIL.append(f"mirror-winding: raised {type(exc).__name__}: {exc}")


def _parse_src(src):
    from aitna.parser_postfreeze import parse as _p
    return _p(src)


def _closed_volume(ob):
    """(closed, signed volume) of a mesh object. Closed means every edge that
    carries a face carries exactly two. Wire edges do not count."""
    import bmesh as _bmesh
    bm = _bmesh.new()
    bm.from_mesh(ob.data)
    closed = bool(bm.faces) and all(len(e.link_faces) in (0, 2) for e in bm.edges)
    vol = bm.calc_volume(signed=True)
    bm.free()
    return closed, vol


def test_closed_solids_wound_outward():
    # Every CLOSED solid part winds OUTWARD (positive signed volume). The `Revolve`
    # arm broke this law until 2026-10-21: it kept the SCREW winding, which is
    # INWARD for a meridian traced bottom-outward-up. Three checks:
    #   1. synthetic lathes, every meridian direction x rotation sense x profile kind;
    #   2. every corpus asset that revolves, built fresh by this realizer;
    #   3. the Blender-baked mesh_equiv goldens, whole corpus (a record, not a build).
    # Check 1 is the discriminator: with `_orient_lathe` removed, the
    # bottom-up meridian and the filled-profile cases fail.
    import glob
    import json

    up = "[(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1), (0, 0, 0)]"
    dn = "[(0, 0, 0), (0, 0, 1), (1, 0, 1), (1, 0, 0), (0, 0, 0)]"
    ring = "quad(0.2, 0.4) |> rotx(pi / 2) |> move((0.6, 0, 0))"
    cases = {
        "meridian up, +tau": f"p = polyline({up}) |> revolve(tau)",
        "meridian down, +tau": f"p = polyline({dn}) |> revolve(tau)",
        "meridian up, -tau": f"p = polyline({up}) |> revolve(-tau)",
        "meridian down, -tau": f"p = polyline({dn}) |> revolve(-tau)",
        "open meridian between the poles": "p = polyline([(0, 0, 0), (0.5, 0, 0.2), (0, 0, 1)]) |> revolve(tau)",
        "filled profile, +tau": f"p = {ring} |> revolve(tau)",
        "filled profile, -tau": f"p = {ring} |> revolve(-tau)",
        "filled profile, sector": f"p = {ring} |> revolve(pi)",
    }
    for label, line in cases.items():
        try:
            src = "w = shape {\n  part p = " + line.split(" = ", 1)[1] + "\n}\n"
            Rnd.clear_scene()
            objs, _ = Rnd.build(_parse_src(src), {})
            meshes = [o for o in objs if getattr(o, "data", None) is not None
                      and hasattr(o.data, "polygons") and o.data.polygons]
            if not meshes:
                FAIL.append(f"outward lathe [{label}]: no mesh built")
                continue
            for ob in meshes:
                closed, vol = _closed_volume(ob)
                if closed and vol <= 0.0:
                    FAIL.append(f"outward lathe [{label}]: closed lathe has volume {vol:.5f}")
                else:
                    PASS.append(f"outward lathe [{label}]: closed={closed} volume {vol:.4f}")
        except Exception as exc:
            FAIL.append(f"outward lathe [{label}]: raised {type(exc).__name__}: {exc}")

    # OPEN lathes: the front is `theta_hat x d(meridian)` (op-sem 3.4), whatever
    # the sign of the angle. An upward meridian faces outward, a downward one
    # inward. Every facet must agree.
    import bmesh as _bmesh
    for mname, mer, want in (("up", "[(1, 0, 0), (1, 0, 1)]", 1),
                             ("down", "[(1, 0, 1), (1, 0, 0)]", -1)):
        for ang in ("tau", "-tau", "pi", "-pi"):
            label = f"open front, meridian {mname}, angle {ang}"
            try:
                src = f"w = shape {{\n  part p = polyline({mer}) |> revolve({ang})\n}}\n"
                Rnd.clear_scene()
                objs, _ = Rnd.build(_parse_src(src), {})
                ob = [o for o in objs if getattr(o, "data", None) is not None
                      and hasattr(o.data, "polygons") and o.data.polygons][0]
                bm = _bmesh.new()
                bm.from_mesh(ob.data)
                bm.normal_update()
                vote = sum(1 if (f.calc_center_median().x * f.normal.x
                                 + f.calc_center_median().y * f.normal.y) > 0 else -1
                           for f in bm.faces)
                n = len(bm.faces)
                bm.free()
                if vote == want * n:
                    PASS.append(f"{label}: all {n} facets face the spec front")
                else:
                    FAIL.append(f"{label}: facet vote {vote} of {n}, want {want * n}")
            except Exception as exc:
                FAIL.append(f"{label}: raised {type(exc).__name__}: {exc}")

    root = os.path.join(HERE, "..")
    revolvers = []
    for sub in ("eval/programs", "assets/lib", "gallery"):
        for path in sorted(glob.glob(os.path.join(root, sub, "*.aitna"))):
            if "revolve" in open(path).read() and tested([f"aitna/{sub}/{os.path.basename(path)}"]):
                revolvers.append(path)
    seen = 0
    for path in revolvers:
        name = os.path.relpath(path, root)
        try:
            src = open(path).read()
            Rnd.clear_scene()
            nodes = parse(src)
            Rnd.PROGRAM, Rnd.BASE_DIR = nodes, os.path.dirname(path)
            Rnd.MAIN_SHAPE = os.path.splitext(os.path.basename(path))[0]
            objs, _ = Rnd.build(nodes, {})
        except Exception as exc:
            FAIL.append(f"outward lathe [{name}]: raised {type(exc).__name__}: {exc}")
            continue
        for ob in objs:
            if getattr(ob, "data", None) is None or not hasattr(ob.data, "polygons") \
                    or not ob.data.polygons:
                continue
            closed, vol = _closed_volume(ob)
            if closed:
                seen += 1
                if vol <= 0.0:
                    FAIL.append(f"outward lathe [{name}::{ob.name}]: closed, volume {vol:.5f}")
    if seen:
        PASS.append(f"outward lathe: {seen} closed parts of {len(revolvers)} revolving assets wind outward")
    else:
        FAIL.append("outward lathe: no closed part found in the revolving corpus assets")

    neg = []
    total = 0
    for gp in sorted(glob.glob(os.path.join(root, "golden", "mesh_equiv", "*.json"))):
        for pname, m in (json.load(open(gp)).get("parts") or {}).items():
            if isinstance(m, dict) and "volume" in m and m.get("closed"):
                total += 1
                if m["volume"] < 0.0:      # 0.0 is a flat sheet that welds closed
                    neg.append(f"{os.path.basename(gp)}::{pname} {m['volume']}")
    if neg:
        FAIL.append("outward goldens: closed parts with a negative volume: " + "; ".join(neg))
    else:
        PASS.append(f"outward goldens: all {total} closed golden parts have a non-negative volume")


def test_revolve_offaxis_and_angled():
    # The revolves that must NOT fold have to produce CORRECT geometry:
    #  - ANGLED (tipped into a plane containing the axis, then moved out): a true
    #    square-section ring — radial band d±(w/2), REAL height h, clean manifold.
    #  - OFF-AXIS FLAT (moved off the axis, still in the spin plane): a genuinely
    #    swept flat ring band — radial band d±r, z≡0, no over-manifold soup, no
    #    boundary holes. (I-REVOLVE-BAND suggests authoring it as an `annulus`,
    #    but when written this way it must still be REVOLVED, not folded.)
    #  - CENTERED SECTOR folds to its statically-computed swept set (a disc).
    import bmesh as _bmesh
    import math as _m

    def measure(src):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(src), {})
        obs = [o for o in objs if getattr(o, "data", None) is not None
               and hasattr(o.data, "polygons")]
        bm = _bmesh.new()
        bm.from_mesh(obs[0].data)
        rads = [_m.hypot(v.co.x, v.co.y) for v in bm.verts]
        zs = [v.co.z for v in bm.verts]
        farside = sum(1 for v in bm.verts if v.co.x < -0.3)
        over = sum(1 for e in bm.edges if len(e.link_faces) > 2)
        bound = sum(1 for e in bm.edges if len(e.link_faces) == 1)
        bm.free()
        return min(rads), max(rads), min(zs), max(zs), over, bound, farside

    try:
        # angled: quad 0.2x0.4 tipped upright, moved to x=0.6, full turn
        rmin, rmax, zmin, zmax, over, bound, farside = measure(
            't = shape {\n  part p = quad(0.2, 0.4) |> rotx(pi / 2) |> move((0.6, 0, 0)) |> revolve(tau)\n}')
        if not (abs(rmin - 0.5) < 0.02 and abs(rmax - 0.7) < 0.02
                and abs(zmin + 0.2) < 0.02 and abs(zmax - 0.2) < 0.02
                and over == 0 and bound == 0 and farside > 0):
            FAIL.append(f"revolve-angled: ring wrong: r=[{rmin:.2f},{rmax:.2f}] "
                        f"z=[{zmin:.2f},{zmax:.2f}] over={over} bound={bound}")
        else:
            PASS.append("revolve-angled: tipped off-axis quad lathes a clean square-section ring")

        # off-axis flat: disc r=0.2 at d=0.6, full turn -> flat band [0.4, 0.8]
        rmin, rmax, zmin, zmax, over, bound, farside = measure(
            't = shape {\n  part p = disc(0.2) |> move((0.6, 0, 0)) |> revolve(tau)\n}')
        # `farside` (verts at x < -0.3) is the anti-fold discriminator: a WRONGLY
        # folded off-axis disc has the same radial extents but never reaches the
        # far side of the ring — the true swept band wraps the whole way round.
        if not (abs(rmin - 0.4) < 0.02 and abs(rmax - 0.8) < 0.02
                and abs(zmin) < 1e-4 and abs(zmax) < 1e-4 and over == 0
                and farside > 0):
            FAIL.append(f"revolve-offaxis: band wrong: r=[{rmin:.2f},{rmax:.2f}] "
                        f"z=[{zmin:.3f},{zmax:.3f}] over={over} farside={farside}")
        else:
            PASS.append("revolve-offaxis: off-axis flat disc sweeps the correct flat ring band")

        # centered sector + full wrap folds to a disc (radius kept, no soup)
        rmin, rmax, zmin, zmax, over, bound, farside = measure(
            't = shape {\n  part p = sector(0.3, 0, 2) |> revolve(tau)\n}')
        if not (abs(rmax - 0.3) < 0.02 and over == 0):
            FAIL.append(f"revolve-sector-fold: r=[{rmin:.2f},{rmax:.2f}] over={over}")
        else:
            PASS.append("revolve-sector-fold: centered sector folds to its swept disc, no soup")
    except Exception as exc:
        FAIL.append(f"revolve-offaxis/angled: raised {type(exc).__name__}: {exc}")


def test_scale_lengths():
    """A `scale` scales every length (AF-137): the law is `x |> scale(s) = S·x`, so the
    volume of the scaled part is `|det S|` times the volume of `x`, and its box is the
    scaled box. `rust/aitna-core/tests/scale_lengths.rs` holds the same table."""
    parts = (
        ("extrude", "disc(0.2) |> extrude(1)"),
        ("extrude down", "quad(0.4, 0.3) |> extrude(-0.6)"),
        ("thicken", "disc(0.2) |> thicken(0.4)"),
        ("bevel", "cube(1) |> bevel(0.2)"),
        ("round", "cube(1) |> round(0.2)"),
        ("selective bevel",
         "sel |> bevel(∂ (planar(normal: (0, 0, 1)) on sel), radius: 0.2)"),
        ("shell", "cube(1) |> shell(0.2)"),
        ("offset", "cube(1) |> offset(0.2)"),
        ("offset of a region", "quad(1, 1) |> offset(0.2) |> extrude(0.5)"),
        ("round of a region", "quad(1, 1) |> round(0.2) |> extrude(0.5)"),
        ("smoothmin", "smoothmin(sphere(0.5), sphere(0.5) |> move((0.6, 0, 0)), k: 0.3)"),
        ("weld fillet",
         "weld(group([cube(0.6), cube(0.6) |> move((0.3, 0.3, 0.3))]), fillet: 0.1)"),
        ("fracture gap", "cube(1) |> fracture(dist: grid, nx: 2, ny: 2, nz: 1, gap: 0.1)"),
        ("cut of an extrude", "cube(1) ∖ (disc(0.2) |> extrude(1))"),
        ("cut by a slab group",
         "cube(1) ∖ weld(radial(count: 3, radius: 0.25) of { quad(0.3, 0.1) |> extrude(0.4) })"),
        ("two lengths", "quad(1, 1) |> extrude(0.6) |> bevel(0.1)"))

    def measure(e):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(
            f"t = shape {{\n  let sel: Solid = cube(1)\n  part p = {e}\n}}"), {})
        me = objs[0].data
        me.calc_loop_triangles()
        vs = [tuple(v.co) for v in me.vertices]
        vol = sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
            me.vertices[t.vertices[2]].co)) for t in me.loop_triangles) / 6
        return vol, [(min(c), max(c)) for c in zip(*vs)]

    for nm, e in parts:
        vol, box = measure(e)
        for s in ((0.5, 0.5, 0.5), (3, 3, 3), (1, 1, 0.5), (0.5, 0.75, -2)):
            got, gbox = measure(f"({e}) |> scale({s})")
            want = vol * abs(s[0] * s[1] * s[2])
            wbox = [tuple(sorted((a * k, b * k))) for (a, b), k in zip(box, s)]
            ok = abs(got - want) <= 1e-4 * abs(want) and all(
                abs(g - w) < 1e-5 for p, q in zip(gbox, wbox) for g, w in zip(p, q))
            (PASS if ok else FAIL).append(
                f"scale {s} of {nm}: volume {got}, want {want}; box {gbox}, want {wbox}")


def test_made_selector():
    """The owner of a face that a `bevel` or a `round` makes, and the selector `made:`
    (AF-136). `rust/aitna-core/tests/made_selector.rs` holds the same table."""
    import math as _m
    root = _m.sqrt(2)
    cube = 12 * 0.8 * 0.1 * root + 8 * _m.sqrt(3) / 2 * 0.01
    # a rim of `boss`, a circle of 48 steps and radius 0.3: the chamfer goes 0.02 in or out
    step, inner = 0.6 * _m.sin(_m.pi / 48), 0.3 * _m.cos(_m.pi / 48)

    def ring(out):
        return 48 * step * (2 + out / inner) / 2 * 0.02 * root
    rim, seam = ring(-0.02), ring(0.02)
    for part, sel, want in (
            ("raw |> bevel(0.1)", "faces from raw", 6 * 0.64 + cube),
            ("raw |> bevel(0.1)", "faces from raw(made: bevel)", cube),
            ("raw |> bevel(0.1)", "faces(p, made: bevel)", cube),
            ("raw |> bevel(0.1)", "faces(raw, made: bevel)", cube),
            ("raw |> bevel(0.1)", "faces(p, made: round)", 0),
            ("raw |> bevel(0.1)", "faces(p, normal: (0, 0, 1), made: bevel)", 0),
            ("raw |> bevel(0.1)", "faces(p, normal: (0, 1, 1), made: bevel)", 0.08 * root),
            ("(raw ∪ boss) |> bevel(0.02)", "faces from boss(made: bevel)", rim),
            ("(raw ∪ boss) |> bevel(0.02) |> rotx(0.7)", "faces from boss(made: bevel)", rim),
            ("(boss ∪ raw) |> bevel(0.02)", "faces from boss(made: bevel)", rim + seam),
            ("(boss ∪ raw) |> bevel(0.02) |> rotx(0.7)", "faces from boss(made: bevel)",
             rim + seam),
            ("(raw ∖ bore) |> bevel(0.02)", "faces from bore(made: bevel)", 0),
            ("(raw |> bevel(0.1)) ∖ bore", "faces from raw(made: bevel)", cube),
            ("raw |> bevel(0.1)", "faces from bore", 0)):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(
            "t = shape {\n  let raw: Solid = cube(1)\n"
            "  let boss: Solid = cyl(0.3, 0.8) |> move((0, 0, 0.6))\n"
            f"  let bore: Solid = cyl(0.15, 3)\n  part p = {part}\n"
            f"  finish ({sel}) with: material(base_colour: (1, 0, 0))\n}}"), {})
        me = objs[0].data
        red = {k for k, m in enumerate(me.materials) if m and m.diffuse_color[1] < 0.01}
        got = sum(p.area for p in me.polygons if p.material_index in red)
        (PASS if abs(got - want) < 1e-4 else FAIL).append(
            f"made: {part}: {sel}: area {got}, want {want}")


def test_loft_through_owns_its_faces():
    """`faces from` a `loft([a, b, c])` in a union that then moves (AF-117). `other` stands
    where the source draws the loft before the move, and no face of it takes the finish."""
    Rnd.clear_scene()
    objs, _ = Rnd.build(_parse_src(
        "t = shape {\n  let nose: Solid = loft([disc(0.2), disc(0.3) |> move((0, 0, 0.3)), "
        "disc(0.1) |> move((0, 0, 0.6))])\n"
        "  part p = (cube((1, 1, 0.2)) ∪ nose) |> move((0, 0, 2))\n"
        "  part other = cube(0.6) |> move((0, 0, 0.3))\n"
        "  finish (faces from nose) with: material(base_colour: (1, 0, 0))\n}"), {})
    got = {}
    for o in objs:
        red = {k for k, m in enumerate(o.data.materials) if m and m.diffuse_color[1] < 0.01}
        got[o.name] = sum(p.area for p in o.data.polygons if p.material_index in red)
    # Rust paints 0.882: its circles have the steps of the export
    ok = abs(got["p"] - 0.89) < 0.01 and got["other"] == 0
    (PASS if ok else FAIL).append(f"faces from a loft of three sections: {got}")


def test_bevel_after_flat_boolean():
    """The bevel of an extruded 2-D boolean has the width of the source (AF-133). The caps
    are triangles, and Blender limited the width by their inner edges, to 2e-4 for 0.002."""
    for nm, plan in (
            ("a disc with lobes",
             "disc(0.489) ∪ weld(radial(count: 8, radius: 0.489) of { disc(0.055) })"),
            ("a disc with teeth",
             "disc(0.1) ∪ weld(radial(count: 12, radius: 0.1) of { quad(0.038, 0.02) })"),
            ("a disc with slots",
             "disc(0.1) ∖ weld(radial(count: 12, radius: 0.1) of { quad(0.03, 0.02) })"),
            ("a disc with a hole", "disc(0.4) ∖ disc(0.1)")):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(
            f"t = shape {{\n  part p = ({plan}) |> extrude(0.16) |> bevel(0.002)\n}}"), {})
        below = {round(0.16 - v.co.z, 6) for v in objs[0].data.vertices} - {0.0}
        (PASS if min(below) == 0.002 else FAIL).append(
            f"bevel after a flat boolean: {nm}: the chamfer is {min(below)} high, want 0.002")


def test_bevel_cuts():
    """`bevel(r, segments: n)` is n flat faces, and `edge @ lo..hi` is a part of an edge with
    a plain stop. `rust/aitna-core/tests/bevel_cuts.rs` holds the same cases."""
    def make(part):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(
            "t = shape {\n  let post: Solid = box((-0.6, -0.1, -0.1), (0.3, 0.1, 0.1))\n"
            "  surface top = planar(normal: (0, 0, 1)) on post\n"
            f"  surface front = planar(normal: (0, -1, 0)) on post\n  let span = 0.1..0.7\n"
            f"  part p = {part}\n}}"), {})
        return objs[0].data
    brow = "((∂ top) ∩ (∂ front))"
    for cut, vol, area in (
            (f"bevel({brow} @ 0.0..0.7, radius: 0.06)", 0.036 - 0.0018 * 0.65, 0.775575),
            (f"round({brow} @ 0.3..0.7, radius: 0.05)", 0.0357693, 0.791186),
            (f"bevel({brow} @ 0.3..0.95, radius: 0.08)", 0.0353786, 0.784053),
            (f"bevel({brow} @ 0.0..0.7, radius: 0.06) |> rotz(pi)", 0.036 - 0.0018 * 0.65,
             0.775575)):
        me = make(f"post |> {cut}")
        me.calc_loop_triangles()
        got = sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
            me.vertices[t.vertices[2]].co)) for t in me.loop_triangles) / 6
        a = sum(p.area for p in me.polygons)
        (PASS if abs(got - vol) < 1e-6 and abs(a - area) < 2e-5 else FAIL).append(
            f"{cut}: volume {got}, want {vol}; area {a}, want {area}")
    # a `group` of edges is one selector, and a range does not stop where the next one starts
    sill = "((∂ (planar(normal: (0, 0, -1)) on post)) ∩ (∂ front))"
    for cut, removed in (
            ("bevel(group([brow @ 0.1..0.3, brow @ 0.6..0.9]), radius: 0.05)", 0.00125 * (0.45 + 4 * 0.05 / 3)),  # two ranges of one edge
            ("bevel(group([brow @ 0.1..0.5, brow @ 0.3..0.7]), radius: 0.05)", 0.00125 * (0.54 + 2 * 0.05 / 3)),  # ranges that overlap are one
            ("bevel(group([brow @ 0.1..0.5, brow @ 0.5..0.7]), radius: 0.05)", 0.00125 * (0.54 + 2 * 0.05 / 3)),  # ranges that touch are one
            ("bevel(group([brow @ 0.1..0.5, brow @ 0.6..0.7]), radius: 0.05)", 0.0449551 ** 2 / 2 * (0.45 + 4 * 0.0449551 / 3)),  # half of the 0.09 between them is the room
            ("bevel(group([brow @ 0.1..0.3, group([sill])]), radius: 0.05)", 0.00125 * (0.18 + 2 * 0.05 / 3 + 0.9)),  # a range and a whole edge
            ("bevel(brow @ span, radius: 0.05)", 0.00125 * (0.54 + 2 * 0.05 / 3)),  # a named range
            ("bevel(group([brow @ 0.1..0.3, brow]), radius: 0.05)", 0.00125 * 0.9),  # the whole edge has the range
    ):
        me = make("post |> " + cut.replace("brow", brow).replace("sill", sill))
        me.calc_loop_triangles()
        got = 0.036 - sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
            me.vertices[t.vertices[2]].co)) for t in me.loop_triangles) / 6
        (PASS if abs(got - removed) < 1e-6 else FAIL).append(
            f"{cut}: removes {got}, want {removed}")
    # a transform after the cut does not swap its ends, and one inside the solid comes first
    def half(s):
        return (f"{s} |> bevel(((∂ (planar(normal: (0, 0, 1)) on {s})) ∩ "
                f"(∂ (planar(normal: (0, -1, 0)) on {s}))) @ 0.0..0.4, radius: 0.05)")
    for part, first, last in (
            (half("post"), (-0.6, -0.1, 0.1), (0.3, -0.1, 0.1)),
            (half("post") + " |> move((2, 1, 0))", (1.4, 0.9, 0.1), (2.3, 0.9, 0.1)),
            (half("post") + " |> rotz(pi)", (0.6, 0.1, 0.1), (-0.3, 0.1, 0.1)),
            (half("post") + " |> scale((-2, 1, 1))", (1.2, -0.1, 0.1), (-0.6, -0.1, 0.1)),
            (half("(post |> rotz(pi))"), (-0.3, 0.1, 0.1), (0.6, 0.1, 0.1)),
            (half("(post |> scale((-2, 1, 1)))"), (-0.6, -0.1, 0.1), (1.2, -0.1, 0.1))):
        vs = [v.co for v in make(part).vertices]
        at = [any((q - Vector(p)).length < 1e-6 for q in vs) for p in (first, last)]
        (PASS if at == [False, True] else FAIL).append(f"the ends of {part}: {at}")
    side = "(edges(post, direction: (1, 0, 0)), radius: 0.03"
    for op, want in (("bevel" + side + ")", 10), ("bevel" + side + ", segments: 3)", 18),
                     ("round" + side + ")", 18)):
        me = make(f"post |> {op}")
        seen = {tuple(round(x, 3) + 0.0 for x in n.vector) for n in me.corner_normals}
        (PASS if len(seen) == want else FAIL).append(
            f"{op}: {len(seen)} directions of the normals, want {want}")


def test_wall_cuts():
    """A cut moves the outline of a whole curved wall, and not of each of its facets (AF-310,
    AF-312). `rust/aitna-core/tests/wall_cuts.rs` holds the same tables."""
    import bmesh

    def build(part):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(f"t = shape {{\n  part p = {part}\n}}"), {})
        bm = bmesh.new()
        bm.from_mesh(objs[0].data)
        opened = sum(not (e.is_manifold and e.is_contiguous) for e in bm.edges)
        return bm, not opened and not Rz.NARROW_CUTS and not Rz.WIDE_CUTS
    for solid, volumes in (
            ("((cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) ∖ cyl(0.05, 1))",
             (0.00572, 0.0058168)),
            ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.2)) |> move((0.15, 0, 0))))",
             (0.00813051, 0.00820655)),
            ("((cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) ∪ (cube((0.05, 0.3, 0.08)) |> move((0, 0.15, 0))))",
             (0.00808977, 0.00818499)),
            ("(cyl(0.1, 0.2) ∪ cube((0.5, 0.05, 0.12)))",
             (0.00792063, 0.00800054)),
            ("(cone(0.12, 0.4) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, -0.1))))",
             (0.00717917, 0.00722955)),
            ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.08)) |> roty(0.3) |> move((0.15, 0, 0))))",
             (0.00694216, 0.00701282)),
            ("(cyl(0.1, 0.4) ∪ (cyl(0.06, 0.3) |> roty(pi / 2) |> move((0.15, 0, 0))))",
             (0.01475559, 0.01479781)),
            ("(cyl(0.1, 0.2) ∖ (cube((0.1, 0.05, 0.08)) |> move((0.1, 0, 0))))",
             (0.00598792, 0.00603152)),
            ("(cyl(0.1, 0.2) ∖ (cube((0.1, 0.05, 0.3)) |> move((0.1, 0, 0))))",
             (0.00567862, 0.00573038)),
            ("(sphere(0.1) ∪ (cube((0.3, 0.05, 0.05)) |> move((0.15, 0, 0))))",
             (0.00457723, 0.00460342))):
        for op, want in zip(("bevel", "round"), volumes):
            bm, ok = build(f"{solid} |> {op}(0.012)")
            got = bm.calc_volume(signed=True)
            bm.free()
            (PASS if ok and abs(got - want) < 1e-5 * want else FAIL).append(
                f"{op} of {solid}: closed with no message: {ok}, volume {got}, want {want}")
    # A cut of some edges can end at an edge that stays sharp (AF-482). `low` has the upright edges
    # of a bar or of a slot, and `high` is the same solid over the whole height, so each section of
    # `low` is one of `high` or one of the plain hub, and that gives the volume.
    def volume(part):
        bm, ok = build(part)
        got = bm.calc_volume(signed=True)
        bm.free()
        return got, ok
    hub = volume("cyl(0.1, 0.2)")[0]
    bar = "(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, {})) |> move((0.15, 0, 0))))".format
    slot = "(cyl(0.1, 0.2) ∖ (cube((0.1, 0.05, {})) |> move((0.1, 0, 0))))".format
    for low, high, part in ((bar(0.12), bar(0.2), 0.6), (slot(0.08), slot(0.3), 0.4)):
        for op in ("bevel", "round"):
            for w in (0.003, 0.012, 0.02):
                (got, a), (tall, b) = (volume(
                    f"{s} |> {op}(edges({s}, direction: (0, 0, 1)), radius: {w})") for s in (low, high))
                want = (1.0 - part) * hub + part * tall
                (PASS if a and b and abs(got - want) < 1e-6 * want else FAIL).append(
                    f"{op}({w}) of the upright edges of {low}: {a}, {b}, volume {got}, want {want}")
    # a cut of a selection has its width along the whole round wall, past the first facet: the volume
    # comes from the outline by hand (`wall_cuts.rs` holds the derivation)
    flat = "(cyl(0.1, 0.2) ∖ box((0.06, -0.2, -0.2), (0.2, 0.2, 0.2)))"
    got, ok = volume(f"{flat} |> bevel(edges({flat}, direction: (0, 0, 1)), radius: 0.015)")
    (PASS if ok and abs(got - 0.005336977) < 2e-9 else FAIL).append(
        f"a cut past the first facet: {ok}, volume {got}, want 0.005336977")
    # two posts of one height: the cuts between them end in a notch of the flat base, and no part of
    # the base lies double
    posts = "(cyl(0.1, 0.2) ∪ (cyl(0.1, 0.2) |> move((0.12, 0, 0))))"
    for op in ("bevel", "round"):
        bm, ok = build(f"{posts} |> {op}(edges({posts}, direction: (0, 0, 1)), radius: 0.02)")
        base = [f for f in bm.faces if all(abs(v.co.z + 0.1) < 1e-6 for v in f.verts)]
        down = sum(f.calc_area() for f in base if f.normal.z < 0.0)
        up = sum(f.calc_area() for f in base if f.normal.z > 0.0)
        bm.free()
        (PASS if ok and down > 0.05 and up < 1e-9 else FAIL).append(
            f"{op} between two posts: the base has {down} and {up} the other way round, {ok}")
    # two walls that stop at different places on one sharp edge, and two cuts in one face
    for solid, w, want, whole in (
            ("(cyl(0.1087, 0.3225) ∖ (cone(0.1254, 0.2149) |> move((0.0223, -0.006, 0.0451))))",
             0.0037, 0.00872465, True),
            ("(cube((0.333, 0.0972, 0.1418)) ∪ (cyl(0.0747, 0.1237) |> move((-0.078, -0.0578, -0.0014))))",
             0.0105, 0.00582732, False)):
        got, ok = volume(f"{solid} |> bevel(edges({solid}, normal: (0, 0, 1)), radius: {w})")
        (PASS if ok == whole and not Rz.WIDE_CUTS and abs(got - want) < 1e-5 * want else FAIL).append(
            f"bevel({w}) of {solid}: {ok}, volume {got}, want {want}")
    r, half, step = 0.1, 0.025, math.pi / 24
    seam = math.asin(half / r)

    def off(x, y):
        """How far a point is from the wall of the hub, a prism of 48 sides."""
        mid = (math.floor(math.atan2(y, x) / step) + 0.5) * step
        return x * math.cos(mid) + y * math.sin(mid) - r * math.cos(step / 2)
    for op, w in (("bevel", 0.003), ("bevel", 0.009), ("bevel", 0.019),
                  ("round", 0.003), ("round", 0.009), ("round", 0.019)):
        bm, ok = build(f"(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> {op}({w})")
        hub = bar = math.inf
        for e in bm.edges:                       # the section at z = 0
            a, b = (v.co for v in e.verts)
            if (a.z <= 0.0) != (b.z <= 0.0):
                p = a.lerp(b, a.z / (a.z - b.z))
                if abs(off(p.x, p.y)) < 1e-6 and p.y > half + 1e-6:
                    hub = min(hub, r * (math.atan2(p.y, p.x) - seam))
                if abs(p.y - half) < 1e-7:
                    bar = min(bar, p.x - r * math.cos(seam))
        folds = [f for f in bm.faces if all(abs(off(v.co.x, v.co.y)) < 1e-6 and abs(v.co.z) < 0.1
                                            for v in f.verts)
                 and f.normal.x * f.calc_center_median().x + f.normal.y * f.calc_center_median().y < 0.0]
        bm.free()
        near = all(abs(x - w) < 0.01 * w + 0.0022 * r for x in (hub, bar))
        (PASS if ok and near and not folds else FAIL).append(
            f"{op}({w}) of a lever: {hub} on the hub, {bar} on the bar, {len(folds)} folds, {ok}")


def test_whole_seams():
    """A cut that takes a part of a seam takes the whole of it (AF-482).
    `rust/aitna-core/tests/whole_seams.rs` holds the same table, and the law on random solids."""
    import bmesh
    for solid, volumes in (
            ("((cyl(0.1, 0.36)) ∪ (cyl(0.05, 0.26) |> rotate(deg(90), (0, 1, 0)) |> move((0.13, 0.044, 0))))",
             (0.0125648, 0.0126071)),
            ("((cyl(0.07, 0.5)) ∪ (cyl(0.055, 0.34) |> move((0, 0, 0.17)) |> rotate(deg(38), (0, 1, 0))))",
             (0.0098536, 0.0098805)),
            ("((cyl(0.1, 0.3)) ∖ (cyl(0.04, 0.5) |> rotate(deg(90), (1, 0, 0)) |> move((0.12, 0, 0))))",
             (0.0092245, 0.0092806)),
            ("((sphere(0.1178)) ∖ (sphere(0.0956) |> move((-0.071, -0.0261, 0.0298))))",
             (0.0045191, 0.0045304))):
        for op, want in zip(("bevel", "round"), volumes):
            Rnd.clear_scene()
            objs, _ = Rnd.build(_parse_src(f"t = shape {{\n  part p = {solid} |> {op}(0.012)\n}}"), {})
            bm = bmesh.new()
            bm.from_mesh(objs[0].data)
            opened = sum(not (e.is_manifold and e.is_contiguous) for e in bm.edges)
            got = bm.calc_volume(signed=True)
            bm.free()
            ok = not opened and not Rz.NARROW_CUTS and not Rz.WIDE_CUTS
            (PASS if ok and abs(got - want) < 2e-4 * want else FAIL).append(
                f"{op} of {solid}: closed with no message: {ok}, volume {got}, want {want}")


def test_post_corner():
    """The ball of a fill pivots over the rim at the corner of two posts (AF-482).
    `rust/aitna-core/tests/post_corner.rs` holds the same table."""
    import bmesh

    def built(part):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(f"t = shape {{\n  part p = {part}\n}}"), {})
        bm = bmesh.new()
        bm.from_mesh(objs[0].data)
        return bm, [c[2] for c in Rz.NARROW_CUTS], len(Rz.WIDE_CUTS)

    def flat(f):                                 # a face with no height has a normal of noise
        return f.calc_area() * 2.0 < 2e-5 * max(e.calc_length() for e in f.edges)
    posts = "(cyl(0.1, 0.3) ∪ (cyl(0.1, 0.18) |> move((0.05, 0, -0.06))))"
    for solid, radius, want, most in (
            (posts, 0.012, 0.01113002, 23.0),
            (posts, 0.006, 0.01116436, 23.0),
            (posts.replace("-0.06", "0"), 0.012, 0.01113166, 23.0),
            ("(cyl(0.1, 0.2) ∪ (cyl(0.1, 0.2) |> move((0.05, 0, 0))))", 0.012, 0.0081932, 23.0),
            ("(cyl(0.1196, 0.2878) ∪ (cyl(0.0941, 0.2845) |> move((0.0677, 0.0361, 0.035))))",
             0.0046, 0.01593424, 32.0)):
        bm, narrow, wide = built(f"{solid} |> round({radius})")
        got = bm.calc_volume(signed=True)
        opened = sum(not (e.is_manifold and e.is_contiguous) for e in bm.edges)
        turn = max(math.degrees(e.calc_face_angle(0.0)) for e in bm.edges
                   if not any(flat(f) for f in e.link_faces))
        bm.free()
        ok = not opened and not narrow and not wide and turn < most
        (PASS if ok and abs(got - want) < 1e-4 * want else FAIL).append(
            f"round({radius}) of {solid}: {opened} open edges, {len(narrow) + wide} messages, "
            f"an edge of {turn:.1f} deg, volume {got}, want {want}")
    # the last ball touches a line between two facets, at one place or at another (it was a rounding)
    for at in ("", " |> move((0.47, 0.48, 0.12))"):
        bm, narrow, wide = built(f"((cyl(0.5, 1.6) ∪ (cyl(0.5, 1) |> move((0.135, 0, -0.3)))){at}) |> round(0.0335)")
        got = bm.calc_volume(signed=True)
        bm.free()
        (PASS if not (narrow or wide) and abs(got - 1.38574) < 1e-5 else FAIL).append(
            f"round of two posts at '{at}': {narrow}, {wide}, volume {got}")
    # a `bevel` of one step: the band goes over the rim with its whole width (it was 0.18 mm before)
    for solid, width, want in ((posts, 0.012, 0.01107805), (posts, 0.006, 0.01115093),
                               (posts.replace("-0.06", "0"), 0.012, 0.0110807)):
        bm, narrow, wide = built(f"{solid} |> bevel({width})")
        got, opened = bm.calc_volume(signed=True), sum(not (e.is_manifold and e.is_contiguous) for e in bm.edges)
        bm.free()
        (PASS if not (opened or narrow or wide) and abs(got - want) < 1e-5 * want else FAIL).append(
            f"bevel({width}) of {solid}: {opened} open edges, {narrow}, {wide}, volume {got}, want {want}")
    bm, narrow, _ = built("(cyl(0.1118, 0.3) ∪ (cyl(0.0643, 0.1553) |> move((-0.0432, 0.0391, -0.0137))))"
                          " |> round(0.0047)")
    bm.free()
    ok = len(narrow) == 1 and abs(narrow[0] - 0.003569) < 2e-6
    (PASS if ok else FAIL).append(f"a low top with no room for the ball is built {narrow} wide")
    for r, h, lean, at, radius in (
            (0.0706, 0.1122, 0.2714, "(-0.0089, 0.0442, 0.0148)", 0.0039),
            (0.0618, 0.1062, 0.1886, "(-0.0138, 0.0327, -0.0059)", 0.0075)):
        solid, boxes = f"(cyl(0.1, 0.3) ∪ (cyl({r}, {h}) |> rotx({lean}) |> move({at})))", []
        for part in (solid, f"{solid} |> round({radius})"):
            bm, narrow, _ = built(part)
            boxes.append([max(s * v.co[k] for v in bm.verts) for k in range(3) for s in (1.0, -1.0)])
            bm.free()
        ok = len(narrow) == 1 and all(b < a + 1e-6 for a, b in zip(*boxes))
        (PASS if ok else FAIL).append(f"round({radius}) of {solid} stays in its box: {ok}")


def test_mixed_corners():
    """A round fills the inside edges first where they meet outside ones on flat faces (DECISIONS).
    `rust/aitna-core/tests/mixed_corners.rs` holds the same table."""
    import bmesh
    step = "(box((-0.1, -0.1, -0.1), (0.1, 0, 0)) ∪ box((-0.1, -0.1, -0.01), (0, 0, 0.1)))"
    tower = "(box((-0.1, -0.1, -0.1), (0.1, 0.1, 0)) ∪ box((-0.1, -0.1, -0.01), (0, 0, 0.1)))"
    wedge = ("(box((-0.1, -0.1, -0.1), (0.1, 0.1, 0)) ∪ (polygon([(0, 0), (-0.08, 0), (-0.08, -0.05), "
             "(-0.02, -0.07)]) |> extrude(0.1)))")
    slope = ("(polygon([(-0.1, -0.1), (0.1, -0.1), (0.1, 0), (0.01, 0), (-0.04, 0.09), (-0.1, 0.09)])"
             " |> extrude(0.12))")
    for solid, radius, want, most in ((step, 0.012, 0.00293585, 23.0), (slope, 0.012, 0.00325465, 30.0),
                                      (tower, 0.012, 0.00492299, 29.0),
                                      (wedge, 0.006, 0.00441044, 38.0)):
        for cut in (f"round({radius})", f"round(edges({solid}), radius: {radius})"):
            Rnd.clear_scene()
            objs, _ = Rnd.build(_parse_src(f"t = shape {{\n  part p = {solid} |> {cut}\n}}"), {})
            bm = bmesh.new()
            bm.from_mesh(objs[0].data)
            got = bm.calc_volume(signed=True)
            opened = sum(not (e.is_manifold and e.is_contiguous) for e in bm.edges)
            bmesh.ops.triangulate(bm, faces=bm.faces, quad_method="FIXED")
            high = {f: f.calc_area() * 2.0 > 2e-5 * max(e.calc_length() for e in f.edges) for f in bm.faces}
            turn = max(math.degrees(e.calc_face_angle(0.0)) for e in bm.edges
                       if all(high[f] for f in e.link_faces))
            bm.free()
            ok = not opened and not Rz.NARROW_CUTS and not Rz.WIDE_CUTS and turn < most
            (PASS if ok and abs(got - want) < 5e-5 * want else FAIL).append(
                f"{cut[:12]} of {solid}: {opened} open edges, an edge of {turn:.1f} deg, volume {got}, want {want}")


def test_doubled_faces():
    """No cut leaves a face that lies back on the next one (AF-501).
    `rust/aitna-core/tests/doubled_faces.rs` holds the same table, and the laws on random solids."""
    import bmesh
    slot = "(cyl(0.071, 0.26) ∖ (cube((0.2694, 0.054, 0.1025)) |> rotz(1.5707963) |> move((0.0446, -0.0628, 0.03))))"
    blocks = "(cube((0.1604, 0.0525, 0.1548)) ∪ (cube((0.0859, 0.1848, 0.1452)) |> move((0.1012, -0.0238, -0.0261))))"
    for part, want, built in (
            (f"{slot} |> bevel(edges({slot}, normal: (0, -1, 0)), radius: 0.0013)", 0.00354963, None),
            (f"{blocks} |> round(edges({blocks}, direction: (0, 0, 1)), radius: 0.0042)", 0.00346284, None),
            ("(((disc(0.0575) |> scale((1, 0.6, 1))) |> extrude(0.2221)) ∪ (cyl(0.0936, 0.1131) |> rotx(-0.3624)"
             " |> roty(0.2133) |> move((0.0908, -0.0585, -0.0109)))) |> round(0.014)", 0.0043472, None),
            ("(cyl(0.0657, 0.1606) ∖ (cube((0.2447, 0.1107, 0.1241)) |> rotx(1.5707963) |> roty(1.5707963)"
             " |> rotz(0.9118) |> move((0.0601, 0.068, -0.0386)))) |> round(0.0177)", 0.0017193, None),
            ("(((disc(0.0959) |> scale((1, 0.6, 1))) |> extrude(0.1715)) ∪ (cone(0.1009, 0.2032)"
             " |> rotx(1.5707963) |> move((0.0868, -0.0152, 0.0057)))) |> round(0.014)", 0.00479025, 0.01312)):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(f"t = shape {{\n  part p = {part}\n}}"), {})
        bm = bmesh.new()
        bm.from_mesh(objs[0].data)
        opened = sum(not (e.is_manifold and e.is_contiguous) for e in bm.edges)
        got = bm.calc_volume(signed=True)
        bmesh.ops.triangulate(bm, faces=bm.faces, quad_method="FIXED")
        least = 1e-5 * Vector(objs[0].dimensions).length
        high = {f: f.calc_area() * 2.0 > least * max(e.calc_length() for e in f.edges) for f in bm.faces}
        twice = sum(all(high[f] for f in e.link_faces) and e.calc_face_angle(0.0) > math.radians(179.2)
                    for e in bm.edges)
        bm.free()
        told = [round(c[2], 5) for c in Rz.NARROW_CUTS]
        ok = not opened and not twice and told == ([built] if built else []) and not Rz.WIDE_CUTS
        (PASS if ok and abs(got - want) < 3e-4 * want else FAIL).append(
            f"one face at each place of {part}: {opened} open edges, {twice} doubled, {told}, volume {got}, want {want}")


def test_real_edges():
    """`edges(s)` names no line between two facets of a curved wall (AF-490).
    `rust/aitna-core/tests/real_edges.rs` holds the same tables."""
    from aitna.bpy import evaluator as _E

    def paths(solid):
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "t"
        prog = _parse_src(f"t = shape {{\n  part p = edges({solid})\n}}")
        prts, _, _ = _E.eval_assembly(Rnd.main_shape(prog, "t"), {})
        return Rz._edges_paths(prts[0][1])
    for solid, want in (
            ("cyl(0.1, 0.2)", 2),
            ("cone(0.1, 0.3)", 1),
            ("(cyl(0.1, 0.36) ∪ (cyl(0.05, 0.26) |> rotate(deg(90), (0, 1, 0)) |> move((0.13, 0.044, 0))))", 4),
            ("(sphere(0.1178) ∖ (sphere(0.0956) |> move((-0.071, -0.0261, 0.0298))))", 1),
            ("(quad(1, 0.6) |> round(0.1) |> extrude(0.05))", 2)):
        got = len(paths(solid))
        (PASS if got == want else FAIL).append(f"edges of {solid}: {got} paths, want {want}")
    try:
        said = str(paths("cube(1) |> round(0.1)"))
    except ValueError as e:
        said = str(e)
    (PASS if said == Rz.NO_EDGE else FAIL).append(f"a solid with no edge says so: {said[:80]}")


def test_bevel_ends():
    """A cut that ends at a corner between edges with no cut leaves a closed solid (AF-469).
    `rust/aitna-core/tests/bevel_ends.rs` holds the same table."""
    import bmesh
    bulge, hollow = ((0.8, 0), (1.1, 0.5), (1.3, 2)), ((0.8, 0), (0.9, 0.5), (1.75, 2))
    steep = ((0.9, 0), (1.1, 0.5), (1.15, 2))
    four, five = bulge + ((1.4, 3.5),), bulge + ((1.1, 3.5), (0.8, 4))
    ops = ("bevel(0.03)", "bevel(0.001)", "bevel(0.12)", "bevel(0.03, segments: 3)", "round(0.03)")
    for sections, volumes in (
            (bulge, (10.1098426, 10.1199883, 9.9610932, 10.1146997, 10.1152172)),
            (hollow, (11.9730518, 11.9816572, 11.8481648, 11.9772426, 11.977608)),
            (steep, (9.2300703, 9.2416539, 9.0630927, 9.2355491, 9.2362024)),
            (four, (20.775621, 20.7899832, 20.5634781, 20.7825763, 20.7832366)),
            (five, (20.2281529, 20.2399865, 20.049531, 20.2340737, 20.2344377))):
        for op, want in zip(ops, volumes):
            Rnd.clear_scene()
            octs = ", ".join(f"oct({a}, {z})" for a, z in sections)
            objs, _ = Rnd.build(_parse_src(
                "fn oct(a: Scalar, z: Scalar): Surface = polygon([(a - 0.3, -a), (a, 0.3 - a), "
                "(a, a - 0.3), (a - 0.3, a), (0.3 - a, a), (-a, a - 0.3), (-a, 0.3 - a), "
                "(0.3 - a, -a)]) |> move((0, 0, z))\n"
                f"t = shape {{\n  part p = loft([{octs}], ruled: true) |> {op}\n}}"), {})
            bm = bmesh.new()
            bm.from_mesh(objs[0].data)
            opened = sum(not (e.is_manifold and e.is_contiguous) for e in bm.edges)
            got = bm.calc_volume(signed=True)
            bm.free()
            (PASS if not opened and abs(got - want) < 1e-5 * want else FAIL).append(
                f"{op} of the loft {sections}: {opened} open edges, volume {got}, want {want}")


def test_faces_normal():
    """`faces(s, normal: n)` names faces of the SHAPE and not facets of the mesh (AF-311).
    `rust/aitna-core/tests/faces_normal.rs` holds the same table."""
    import bmesh
    from aitna.bpy import evaluator as E

    def slab(solid, filter):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(
            f"t = shape {{\n  let s = {solid}\n  part p = map(faces(s{filter})) of "
            f"{{ f: Surface -> f |> thicken(0.02) }}\n}}"), {})
        return objs[0].data

    def slabs(solid, normal):
        me = slab(solid, f", normal: {normal}")
        me.calc_loop_triangles()
        return len(me.loop_triangles) // 12

    # a curved face is one face
    disc = lambda r: 24 * r * r * math.sin(math.tau / 48)
    wall, side = (disc(0.12) - disc(0.1)) * 0.2, 0.4 * 0.4 * 0.02
    for solid, filter, want in (
            ("cyl(0.1, 0.2)", ", normal: (1, 0, 0)", wall),
            ("cyl(0.1, 0.2)", ", normal: (1, 0.03, 0)", wall),
            ("cyl(0.1, 0.2) |> rotx(0.7) |> move((1, 2, 3))", ", normal: (1, 0, 0)", wall),
            ("cyl(0.1, 0.2)", "", wall + 2 * disc(0.1) * 0.02),
            ("cube(0.4) ∖ cyl(0.1, 3)", ", normal: (1, 0, 0)", side + (disc(0.1) - disc(0.08)) * 0.4)):
        bm = bmesh.new()
        bm.from_mesh(slab(solid, filter))
        got = bm.calc_volume(signed=True)
        bm.free()
        (PASS if abs(got - want) < 1e-5 * want else FAIL).append(
            f"a slab on faces(s{filter}) of {solid}: volume {got}, want {want}")
    me = slab("cyl(0.1, 0.2)", ", normal: (0, 0, 1)")
    rough = 0
    for loop, n in zip(me.loops, me.attributes[Rnd.SH.NORMAL_ATTR].data):
        p, n = me.vertices[loop.vertex_index].co, n.vector
        rough += abs(n.z) < 0.5 and n.xy.dot(p.xy.normalized()) < 1 - 1e-6
    (FAIL if rough else PASS).append(f"the side of a slab on a cap is smooth: {rough} corners are not")

    posts = "hull([cyl(0.1, 0.2), cyl(0.1, 0.2) |> move((0.5, 0, 0))])"
    for solid, normal, faces in (
            ("cube(0.4) |> round(0.05)", "(0, 0, 1)", 1),
            ("cube(0.4) |> rotz(0.6)", "(cos(0.6), sin(0.6), 0)", 1),
            ("cube(0.4) ∪ (cube(0.2) |> move((0, 0, 0.3)))", "(-1, 0, 0)", 2),
            (posts, "(0, 1, 0)", None)):
        got = slabs(solid, normal)
        (PASS if got == faces or faces is None and got else FAIL).append(
            f"faces(normal: {normal}) of {solid}: {got} faces, want {faces or 'one or more'}")
    for solid, normal in (("cyl(0.1, 0.2)", "(1, 0, 1)"), ("cube(0.2)", "(1, 1, 1)")):
        E.EVAL_SKIPS.clear()
        try:
            slabs(solid, normal)
        except IndexError:                     # the only part is dropped
            pass
        said = " ".join(err for _, _, err in E.EVAL_SKIPS)
        (PASS if "names no face of this solid" in said else FAIL).append(
            f"faces(normal: {normal}) of {solid}: {said}")


def test_paint_by_direction():
    """A `finish` on `faces(s, normal: n)` paints whole faces of the SHAPE (AF-311).
    `rust/aitna-core/tests/paint_by_direction.rs` holds the same table."""
    for solid, n, want in (
            # the whole wall, also between two lines of the mesh and from a tilt
            ("cyl(0.1, 0.2)", (1.0, 0.0, 0.0), 0.12557),
            ("cyl(0.1, 0.2)", (1.0, 0.03, 0.0), 0.12557),
            ("cyl(0.1, 0.2)", (1.0, 0.0, 0.3), 0.12557),
            ("cyl(0.1, 0.2)", (0.0, 0.0, 1.0), 0.03133),
            ("cone(0.1, 0.4)", (1.0, 0.0, 0.0), 0.12942),
            ("sphere(0.1)", (0.0, 0.0, 1.0), 0.12466),
            ("sphere(0.4) ∩ cyl(0.1, 2)", (0.0, 0.0, 1.0), 0.03198),
            # a rounded edge touches the direction of its neighbour, and is not taken with it
            ("cyl(0.1, 0.2) |> round(0.02)", (1.0, 0.0, 0.0), 0.10046),
            ("cyl(0.1, 0.2) |> round(0.02)", (0.6, 0.8, 0.0), 0.10046),
            ("cyl(0.1, 0.2) |> round(0.02)", (0.0, 0.0, 1.0), 0.02005),
            ("cube(0.4) |> round(0.05)", (0.0, 0.0, 1.0), 0.09),
            ("cube(0.4) |> round(0.05) |> rotx(0.3)", (1.0, 0.0, 0.0), 0.09),
            # one rounded edge, and no other
            ("cube(0.4) |> round(0.05)", (1.0, 0.0, 1.0), 0.02341),
            # a block with a bore: the side and the wall of the bore; the top; one long chamfer
            # and the round chamfer of the bore
            ("cube(0.4) ∖ cyl(0.1, 3)", (1.0, 0.0, 0.0), 0.16 + 0.25115),
            ("cube(0.4) ∖ cyl(0.1, 3) |> bevel(0.02)", (0.0, 0.0, 1.0), 0.08446),
            ("cube(0.4) ∖ cyl(0.1, 3) |> bevel(0.02)", (1.0, 0.0, 1.0), 0.02972),
            ("cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))", (0.0, 1.0, 0.0), 0.1439),
            # a cut of a whole curved wall (AF-310): its walls, and its bands
            ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> round(0.012)", (0.0, 0.0, 1.0), 0.02883),
            ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> round(0.012)", (-1.0, 0.0, 0.0), 0.09977),
            ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> bevel(0.012)", (-1.0, 0.0, 1.0), 0.01001),
            ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> bevel(0.012)", (1.0, 0.0, 1.0), 0.01129)):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(f"t = shape {{\n  part p = {solid}\n}}"), {})
        got = sum(objs[0].data.polygons[i].area for i in Rnd._faces_by_normal(objs[0], n))
        (PASS if abs(got - want) <= 1e-4 else FAIL).append(
            f"paint along {n} on {solid}: area {got:.5f}, want {want:.5f}")


def test_edge_selectors():
    """An edge selector names an edge of the solid, in each pose and beside each hole (AF-214,
    AF-217). `rust/aitna-core/tests/edge_selectors.rs` holds the same table."""
    def volume(part):
        Rnd.clear_scene()
        objs, _ = Rnd.build(_parse_src(
            "t = shape {\n  let post: Solid = box((-0.6, -0.1, -0.1), (0.3, 0.1, 0.1))\n"
            "  let e = (∂ (planar(normal: (0, 0, 1)) on post)) ∩ "
            "(∂ (planar(normal: (0, -1, 0)) on post))\n"
            "  let tilted = post |> rotx(0.5)\n  let holed = cube((0.68, 0.4, 0.7)) ∖ cyl(0.1, 3)\n"
            "  let stepped = cube(1) ∪ (cube(0.4) |> move((0, 0, 0.5)))\n"
            f"  part p = {part}\n}}"), {})
        me = objs[0].data
        me.calc_loop_triangles()
        return sum(me.vertices[t.vertices[0]].co.dot(me.vertices[t.vertices[1]].co.cross(
            me.vertices[t.vertices[2]].co)) for t in me.loop_triangles) / 6

    def rim(s):
        return f"(∂ (planar(normal: (0, 0, 1)) on {s})) ∩ (∂ (planar(normal: (0, -1, 0)) on {s}))"
    rows = []
    for pose in ("", " |> move((1, 2, 3))", " |> rotz(0.7)", " |> rotx(1)", " |> rotx(pi / 2)",
                 " |> scale((-1, 1, 1))"):
        rows += [("post |> bevel(e, radius: 0.06)" + pose, 0.0018 * 0.9),
                 ("post |> bevel(edges(post, direction: (1, 0, 0)), radius: 0.03)" + pose,
                  4 * 0.00045 * 0.9)]
    rows += [(f"tilted |> bevel({rim('tilted')}, radius: 0.06)", 0.0018 * 0.9),
             (f"holed |> bevel({rim('holed')}, radius: 0.057)", 0.057 ** 2 / 2 * 0.68),
             ("stepped |> bevel(∂ (planar(normal: (0, 0, 1)) on stepped), radius: 0.05)",
              4 * 0.05 ** 2 / 2 * 0.4 - 4 * 0.05 ** 3 / 3)]
    # AF-393: the round rim of the bore is one edge, so no filter of a direction takes a piece
    # of it. It takes the four edges of the block, and the cut has the width of the text.
    rows += [(f"holed |> bevel(edges(holed, direction: {d}), radius: 0.02)", 4 * 0.0002 * size)
             for d, size in (("(1, 0, 0)", 0.68), ("(0, 1, 0)", 0.4), ("(0, 0, 1)", 0.7))]
    rows += [("holed |> bevel(edges(holed, normal: (1, 0, 0)), radius: 0.02)",
              2 * 0.0002 * (0.4 + 0.7) - 4 * 0.02 ** 3 / 3)]
    for part, removed in rows:
        got = volume(part.split(" |> bevel")[0]) - volume(part)
        (PASS if abs(got - removed) < 2e-6 else FAIL).append(
            f"{part}: removes {got}, want {removed}")

    def advisory(code, s, part):
        src = f"t = shape {{\n  let s = {s}\n  part p = s |> {part}\n}}"
        Rnd.clear_scene()
        Rnd.PROGRAM = _parse_src(src)
        objs, _ = Rnd.build(Rnd.PROGRAM, {})
        return [a["msg"] for a in Rnd.geo_review(Rnd.main_shape(Rnd.PROGRAM), src, objs, "standard")
                if a["code"] == code]
    # a cut that is wider than the wall beside a hole gets the width that fits, with a selector
    # (AF-216) and without one
    hole = "cube((0.34, 0.44, 0.34)) ∖ (cube((0.1, 0.1, 3)) |> rotz(pi / 4))"
    for cut, fits in (("bevel(edges(s, direction: (1, 0, 0)), radius: 0.16)", "built 0.1492"),
                      ("round(edges(s, direction: (1, 0, 0)), radius: 0.16) |> rotx(1)", "built 0.1492"),
                      ("bevel(edges(s, direction: (1, 0, 0)), radius: 0.149)", None),
                      ("bevel(0.05)", "built 0.0411"),  # the hole has a bevel too
                      ("bevel(0.04)", None)):
        got = advisory("W-CUT-NARROW", hole, cut) + advisory("W-CUT-WIDE", hole, cut)
        (PASS if len(got) == (fits is not None)
         and all(fits in m and "has no room for more" in m for m in got) else FAIL).append(
            f"{cut}: the review says that it is {fits}: {got}")
    # A selected cut that ends at an edge that stays sharp has its whole width (AF-482): the corner
    # of a low bar is 0.0009 from the end of a facet of the hub. W-CUT-WIDE stays where the new
    # outline has no answer: the wall of a ball that goes round the end of a face of a block.
    low = "cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))"
    along_z = "round(edges(s, direction: (0, 0, 1)), radius: {})".format
    ball = "cube((0.0742, 0.0722, 0.0513)) ∪ (sphere(0.0732) |> move((0.0125, -0.0572, 0.0299)))"
    for s, cut, fold in ((low, along_z(0.01), False), (low, along_z(0.02), False),
                         (low, along_z(0.00091), False), (low, "round(0.01)", False),
                         (low.replace("0.12", "0.2"), "round(0.01)", False),
                         (ball, "bevel(0.0102)", True)):
        got = advisory("W-CUT-WIDE", s, cut) + ([] if fold else advisory("W-CUT-NARROW", s, cut))
        (PASS if len(got) == fold and all(
            "corner at (-0.0371, -0.0361, -0.0192)" in m and "room for 0.0004499" in m
            for m in got) else FAIL).append(f"{cut} of {s}: the review says {got}")
    # W-CUT-NARROW: the width that is built, and where the limit is (AF-393)
    slab, kernel = "cube((1, 1, 0.06))", "The kernel causes"
    edge = "the edge at (-0.5, -0.5, 0) is only 0.06000 long"
    handle = "cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.2)) |> move((0.15, 0, 0)))"
    notch = "cyl(0.1, 0.2) ∖ (cube((0.3, 0.05, 0.4)) |> move((0.15, 0.003, 0)))"
    pipes = "cyl(0.1, 0.3) ∪ (cyl(0.05, 0.4) |> rotx(pi / 2))"
    for s, cut, built, facet in ((slab, "bevel(0.05)", "0.03000", False),
                                 (slab, "bevel(0.0305)", None, False),
                                 ("cyl(0.1, 1)", "round(0.15)", "0.09978", False),
                                 (handle, "bevel(0.01)", None, False),  # it passes the facet
                                 (notch, "bevel(0.01)", None, False),
                                 (pipes, "round(0.01)", None, False),       # AF-312
                                 (pipes, "round(0.09)", "0.04989", False)):  # its radius
        got = advisory("W-CUT-NARROW", s, cut)
        (PASS if len(got) == (built is not None)
         and all(built in m and facet == (kernel in m) and (s == slab) == (edge in m)
                 for m in got) else FAIL).append(
            f"{s} {cut}: the review says that it is built {built}: {got}")
    # W-CUT-MISS: two cuts in a chain whose edges meet, and two whose edges do not (AF-219)
    for b, c, want in (("(1, 0, 0)", "(0, -1, 0)", True), ("(0, 0, -1)", "(0, 1, 0)", False)):
        got = advisory("W-CUT-MISS", "cube(1)",
                       f"bevel({rim('s')}, radius: 0.1) |> round((∂ (planar(normal: {b}) on s)) ∩ "
                       f"(∂ (planar(normal: {c}) on s)), radius: 0.05)")
        (PASS if want == any("1 of the 1" in m for m in got) else FAIL).append(
            f"a second cut on {b}, {c}: {got}")


def test_texture_space_follows_placement():
    # R13/R18: an instance pose is a PLACEMENT, so the `aitna_tex` attribute
    # (the texture-space position every texture mapping reads) leaves it out.
    # A scale-1 and a scale-2 instance of one sub-shape then carry the SAME
    # texture-space positions on meshes of two sizes: twice the grain on the
    # scale-2 copy. UNRUN where this was written (no Blender in that container).
    from aitna.parser_postfreeze import parse as _parse
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "sc"
        objs, _ = Rnd.build(_parse("""
blk = shape {
  part body = box((0, 0, 0), (1, 1, 1))
}

sc = shape {
  part one = blk()
  part two = blk() |> scale(2) |> move((3, 0, 0))
}
"""), {})

        def pick(name):
            return [o for o in objs if o.name == name or o.name.startswith(name + "__")
                    or o.name.startswith(name + "::")]

        def tex_and_pos(o):
            a = o.data.attributes.get(Rz.TEX_ATTR)
            if a is None:
                return None, None
            tex = sorted(tuple(round(c, 5) for c in d.vector) for d in a.data)
            pos = [tuple(v.co) for v in o.data.vertices]
            return tex, pos

        one, two = pick("one"), pick("two")
        if len(one) != 1 or len(two) != 1:
            FAIL.append(f"tex-space: expected one `one` and one `two`, got {[o.name for o in objs]}")
            return
        t1, p1 = tex_and_pos(one[0])
        t2, p2 = tex_and_pos(two[0])
        if t1 is None or t2 is None:
            FAIL.append("tex-space: a part carries no `aitna_tex` attribute")
            return
        span = lambda pts, k: max(p[k] for p in pts) - min(p[k] for p in pts)
        if t1 != t2:
            FAIL.append("tex-space: the scale-2 instance's texture-space positions differ "
                        "from the scale-1 instance's — the placement leaked into the grain")
        elif not (abs(span(p2, 0) - 2.0) < 1e-4 and abs(span(t2, 0) - 1.0) < 1e-4):
            FAIL.append(f"tex-space: copy spans {span(p2, 0):.4f} with texture span "
                        f"{span(t2, 0):.4f}; want 2 and 1")
        else:
            PASS.append("texture space: a scale-2 instance shows twice the grain (R13)")
    except Exception as exc:
        FAIL.append(f"tex-space raised {type(exc).__name__}: {exc}")


def test_empty_cut():
    """A boolean between two texture spaces that leaves no face gives an empty mesh and no error, in each operation
    (`eval/programs/empty_boolean_probe`, AF-506)."""
    import bpy as _bpy
    from mathutils import Matrix

    def cube(x=0.0, turn=0.0):
        _bpy.ops.mesh.primitive_cube_add(size=1)
        o = _bpy.context.active_object
        Rz._ensure_tex(o)                # the texture space of the cube before its move
        o.data.transform(Matrix.Translation((x, 0, 0)) @ Matrix.Rotation(turn, 4, "Z"))
        return o
    empty = lambda: Rz._boolean(cube(), cube(5), "intersect")
    for name, make in (("apart", empty), ("empty cut by x", lambda: Rz._boolean(empty(), cube(0, 0.3), "diff")),
                       ("empty in x", lambda: Rz._boolean(empty(), cube(0, 0.3), "intersect"))):
        try:
            me = make().data
            good = not len(me.polygons) and Rz._MAP_ATTR not in me.attributes
            (PASS if good else FAIL).append(f"empty boolean, {name}: {len(me.polygons)} faces")
        except Exception as exc:
            FAIL.append(f"empty boolean, {name}: {type(exc).__name__}: {exc}")


def test_grain_across():
    """W-GRAIN-ACROSS on built parts: a copy and an instance carry their grain, a plain turn does not,
    the pieces of a `fracture` are one block, and each foot of a part has its own grain. The twin is `rust/aitna-cli/tests/grain_across.rs`."""
    from aitna.bpy import evaluator as E
    src = """
import std "materials" as mat

plank = shape {
  part board = cube((0.5, 0.05, 0.03))
  finish board with: mat.oak
}

t = shape {
  let bar: Solid = cube((0.5, 0.05, 0.03))
  part along = bar
  part turned = bar |> rotz(90°) |> move((0, 1, 0))
  part star = radial(count: 5, radius: 0.4, at: (2, 0, 0)) of { bar }
  part stood = plank() |> roty(90°) |> move((0, 0, 1))
  part shards = weld((cube((0.5, 0.4, 0.03)) |> fracture(dist: grid, nx: 8, ny: 1, nz: 1, gap: 0.002))) |> move((0, -1, 0))
  let post: Solid = cyl(0.03, 0.1)
  part feet = weld(post |> move((-1, 2, 0)), post |> move((1, 2, 0)), post |> move((-1, 3, 0)), post |> move((1, 3, 0))) ∖ box((-2, 1, 0.03), (2, 4, 0.2))
  finish [along, turned, star, shards] with: mat.oak
  finish feet with: mat.oak(mat.along_z)
}
"""
    try:
        Rnd.clear_scene(); Rnd.BASE_DIR = os.path.dirname(os.path.abspath(__file__)); Rnd.MAIN_SHAPE = "t"
        Rnd.PROGRAM, numbers = Rnd.PK.prepare(_parse_src(src), Rnd.BASE_DIR, "t", {})
        prog = Rnd.PROGRAM
        objs, _ = Rnd.build(prog, numbers)
        sd = next(n for n in prog if getattr(n, "name", "") == "t")
        rows = Rnd.grain_advisories(objs, E._full_assembly_graph(sd, {}, prog, Rnd.BASE_DIR), src)
        want = [(["turned"], "Write `finish turned with: mat.oak(mat.along_y)`.")]
        got = [(r["parts"], r["msg"][-len(want[0][1]):]) for r in rows]
        (PASS if got == want else FAIL).append(f"grain across: {got}")
    except Exception as exc:
        FAIL.append(f"grain across raised {type(exc).__name__}: {exc}")


def test_boolean_texture_space():
    # R13/R18: a cut keeps `aitna_tex`. `tread_plate` (a plate, four embossed
    # pips and one engraved slot) lost it, because two fits of ONE identity map
    # differ by 4e-7 in float32 and the 1e-7 tolerance called them two maps.
    # Every later cut then met a plate with no single map. The reference drew a
    # flat region with banding. Second case: the operands carry DIFFERENT maps.
    import bpy as _bpy
    try:
        def tex_err(o, want):
            a = Rz._tex_attr(o)
            worst = 0.0
            for l, d in zip(o.data.loops, a.data):
                w = want(o.data.vertices[l.vertex_index].co)
                worst = max(worst, max(abs(w[i] - d.vector[i]) for i in range(3)))
            return worst

        Rnd.clear_scene(); Rnd.BASE_DIR = None; Rnd.MAIN_SHAPE = "tread"
        objs, _ = Rnd.build(parse(open(os.path.join(
            os.path.dirname(__file__), "..", "gallery", "tread_plate.aitna")).read()), {})
        plate = [o for o in objs if o.name.startswith("plate")]
        if len(plate) != 1:
            FAIL.append(f"boolean-tex: expected one plate, got {[o.name for o in objs]}")
            return
        e = tex_err(plate[0], lambda c: tuple(c))
        if e > 1e-5:
            FAIL.append(f"boolean-tex: tread_plate `aitna_tex` is {e:.3g} from the "
                        "vertex position after five cuts (want 0)")
        else:
            PASS.append("boolean texture space: tread_plate keeps the identity map through five cuts")

        def cube(name, loc, size, shift):
            _bpy.ops.mesh.primitive_cube_add(size=size, location=loc)
            o = _bpy.context.active_object
            o.name = name
            Rz._ensure_tex(o)
            a = Rz._tex_attr(o)
            for l, d in zip(o.data.loops, a.data):
                x, y, z = o.data.vertices[l.vertex_index].co
                d.vector = (x + shift, y, z)
            return o
        a = cube("ta", (0, 0, 0), 2.0, 0.0)
        b = cube("tb", (0.5, 0.5, 0.5), 1.0, 10.0)
        Rz._boolean(a, b, "union")
        # a face of `a` keeps shift 0 at each corner, and a face of `b` keeps shift 10
        bad, tex = 0, Rz._tex_attr(a).data
        for p in a.data.polygons:
            sh = [tex[i].vector[0] - a.data.vertices[a.data.loops[i].vertex_index].co.x for i in p.loop_indices]
            bad += not any(all(abs(s - want) < 1e-4 for s in sh) for want in (0.0, 10.0))
        if bad:
            FAIL.append(f"boolean-tex: {bad} faces of a cut of two DIFFERENT maps "
                        "carry neither operand's map")
        else:
            PASS.append("boolean texture space: two different maps stay per operand through a cut")
    except Exception as exc:
        FAIL.append(f"boolean-tex raised {type(exc).__name__}: {exc}")


def test_grain_of_a_copy():
    """A board that a combinator turns keeps its grain and its end grain. The twin and the table are in
    `rust/aitna-core/tests/grain_of_a_copy.rs`, which says what the test asks of each triangle."""
    import json as _json
    lo, hi = (-0.2, -0.03, 0.0), (0.2, 0.03, 0.03)
    table = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "rust", "aitna-core", "tests",
                         "grain_cases.json")
    for c in _json.load(open(table, encoding="utf-8")):
        src = ("fn plank(): Solid = box((-0.2, -0.03, 0), (0.2, 0.03, 0.03))\nboard = shape {\n  part b = plank()\n}\n"
               "t = shape {\n" + (f"  let {c['let']}\n" if "let" in c else "") + f"  part a = {c['solid']}\n}}\n")
        try:
            Rnd.clear_scene(); Rnd.BASE_DIR = "."; Rnd.MAIN_SHAPE = "t"
            Rnd.PROGRAM = nodes = parse(src)
            seen = wrong = ends = 0
            for o in Rnd.build(nodes, {})[0]:
                me, tex = o.data, Rz._tex_attr(o).data
                me.calc_loop_triangles()
                for t in me.loop_triangles:
                    p = [o.matrix_world @ me.vertices[v].co for v in t.vertices]
                    q = [tex[i].vector.copy() for i in t.loops]
                    rigid = all(abs((p[k] - p[k - 1]).length - (q[k] - q[k - 1]).length) < 1e-4 for k in range(3))
                    inside = all(lo[k] - 1e-4 < v[k] < hi[k] + 1e-4 for v in q for k in range(3))
                    face = next((k for k in range(3) for b in (lo, hi) if all(abs(v[k] - b[k]) < 1e-4 for v in q)), None)
                    seen += 1
                    wrong += not (rigid and inside and face is not None)
                    ends += face == 0
            ok = wrong > 0 if "open" in c else wrong == 0 and ends > 0
            (PASS if ok else FAIL).append(f"grain: {c['name']}: {wrong} of {seen} triangles read another place, "
                                          f"{ends} an end{', open: ' + c['open'] if 'open' in c else ''}")
        except Exception as exc:
            FAIL.append(f"grain: {c['name']} raised {type(exc).__name__}: {exc}")
    # a cut through a block with turned pins, and one along two flush mirrored halves: the whole face
    # of the cut has the grain of the block, and of the half that did not move
    for name, solid, axis, at in _CUT_FACES:
        try:
            Rnd.clear_scene(); Rnd.BASE_DIR = "."; Rnd.MAIN_SHAPE = "t"
            Rnd.PROGRAM = nodes = parse(f"t = shape {{\n  part a = {solid}\n}}\n")
            seen = wrong = 0
            for o in Rnd.build(nodes, {})[0]:
                me, tex = o.data, Rz._tex_attr(o).data
                for p in me.polygons:
                    co = [me.vertices[v].co for v in p.vertices]
                    if all(abs(v[axis] - at) < 1e-5 for v in co):
                        seen += 1
                        wrong += any((tex[i].vector - v).length > 1e-4 for i, v in zip(p.loop_indices, co))
            (PASS if seen and not wrong else FAIL).append(f"grain: {name}: {wrong} of {seen} faces have the grain of another piece")
        except Exception as exc:
            FAIL.append(f"grain: {name} raised {type(exc).__name__}: {exc}")


def test_grain_of_a_bend():
    """Each corner of a bent board has the grain of its place in the straight board. On an arc of radius 1
    about Z that place is known: the angle from the middle, the distance from the arc, and the height.
    Between two steps of the path a point lies on the chord, here at most 2 mm from the arc."""
    import math
    for name, board in [("a board", "cube((1.2, 0.2, 0.1))"), ("a board with a hole", "cube((1.2, 0.2, 0.1)) ∖ (cyl(0.04, 1) |> move((0.3, 0, 0)))"),
                        ("a mirrored half", "weld(mirror(axis: x) of { box((0, -0.1, -0.05), (0.6, 0.1, 0.05)) })")]:
        try:
            Rnd.clear_scene(); Rnd.BASE_DIR = "."; Rnd.MAIN_SHAPE = "t"
            Rnd.PROGRAM = nodes = parse(f"t = shape {{\n  part a = ({board}) |> bend(along: arc((0, 0, 0), 1, 0, 90°))\n}}\n")
            seen, far = 0, 0.0
            for o in Rnd.build(nodes, {})[0]:
                me, tex = o.data, Rz._tex_attr(o).data
                for lp in me.loops:
                    q, t = me.vertices[lp.vertex_index].co, tex[lp.index].vector
                    own = (abs(math.atan2(q[1], q[0]) - math.pi / 4), abs(math.hypot(q[0], q[1]) - 1), q[2])
                    seen += 1
                    # a mirrored half reads the grain of the half that did not move: the same distances
                    far = max(far, abs(abs(t[0]) - own[0]), abs(abs(t[1]) - own[1]), abs(t[2] - own[2]))
            (PASS if seen and far < 2e-3 else FAIL).append(f"grain: {name} that is bent: {seen} corners, {far:.1e} from the straight place")
        except Exception as exc:
            FAIL.append(f"grain: {name} that is bent raised {type(exc).__name__}: {exc}")


_PINS = "(box((-0.6, -0.4, 0), (0.6, 0.4, 0.5)) ∖ cyl(0.2, 2)) ∪ weld(radial(count: 5, radius: 0.42) of { cyl(0.06, 0.9) })"
# (name, solid, axis of the normal of the cut face, its place)
_CUT_FACES = [
    ("a plane through a block with pins", f"({_PINS}) ∩ box((-2, 0.03, -2), (2, 2, 2))", 1, 0.03),
    ("a corner out of a block with pins", f"({_PINS}) ∖ box((0, -2, 0.25), (2, 0.03, 2))", 2, 0.25),
    ("a groove along two flush halves",
     "weld(mirror(axis: x) of { box((0, 0, 0), (0.5, 0.4, 0.4)) }) ∖ box((-2, 0.1, 0.2), (2, 0.3, 2))", 2, 0.2),
]


def main():
    test_grain_of_a_copy()
    test_grain_of_a_bend()
    test_boolean_texture_space()
    test_empty_cut()
    test_grain_across()
    test_scale_lengths()
    test_made_selector()
    test_loft_through_owns_its_faces()
    test_bevel_after_flat_boolean()
    test_bevel_cuts()
    test_edge_selectors()
    test_bevel_ends()
    test_wall_cuts()
    test_whole_seams()
    test_post_corner()
    test_mixed_corners()
    test_doubled_faces()
    test_real_edges()
    test_paint_by_direction()
    test_faces_normal()
    test_texture_space_follows_placement()
    test_charted_marks()
    test_relief_fuzz()
    test_boolean_coplanar()
    test_revolve_fold()
    test_degenerate_instancing()
    test_uv_chart_fuzz()
    test_frame_joint_poses()
    test_frame_binder_places()
    test_mirror_of_a_list_varies_the_part_per_side()
    test_mirror_pose_world_symmetry()
    test_mirror_winding_outward()
    test_revolve_offaxis_and_angled()
    test_closed_solids_wound_outward()
    test_chain_composition()
    test_chain_tentacle_curls()
    test_travel_follows_curve()
    test_chain_circulates()
    test_sweep_arbitrary_profile()
    test_sweep_open_profile_ribbon()
    test_a_ribbon_chart_is_on_the_ribbon()
    test_extrude_linear_sweep()
    test_sweep_along_segment()
    test_sweep_frame_no_twist()
    test_sweep_up_turns_the_profile()
    test_closed_loop_no_seam_twist()
    test_sweep_covers_its_region()
    test_the_corners_of_a_sweep()
    test_sweep_no_self_intersection()
    test_sharp_closed_rail_is_no_fold()
    test_planar_csg_dispatch()
    test_planar_csg_pieces()
    test_annulus_subsumed_by_csg()
    test_loft_sheet_and_chart()
    test_realizer_ops()
    test_materials_finish()
    test_material_name_slot()
    test_fill_and_faces()
    test_detail_ops()
    test_fracture()
    test_scatter()
    test_map_element()
    test_map_faces_marks()
    test_edges()
    test_curved_boundary()
    test_selective_bevel()
    test_edge_wireframe_anim()
    test_bridge()
    test_bridge_keeps_the_texture_space()
    test_surface_offset()
    test_uv_chart()
    test_finish_lists_and_whole_charts()
    test_finish_lists()
    test_channel_texture()
    test_pattern_nodes()
    test_flush_decal()
    test_inline_image_decal()
    test_one_image_two_decodes()
    test_mix_tree_nodes()
    test_ring_tree_nodes()
    test_uv_projection_modes()
    test_missing_texture_marker()
    test_distributed_marks()
    test_distribution_of_list_cycle()
    test_precise_face_finish()
    test_selector_synth()
    test_synth_tris()
    test_selector_synth_tiers()
    test_naming_path()
    test_provenance_substrate()
    test_material_cycle()
    test_subshape_finish_inherit_override()
    test_subshape_finish_names_and_seat()
    test_finish_subpart()
    test_thin_wall_far_from_the_origin()
    test_flush_extrusions_stay_flush()
    test_coupled_material_channel()
    test_material_channel_anim()
    test_material_cycle_anim()
    test_cycle_survives_transform()
    test_periodic_mount_wraps()
    test_surf_at_mount()
    test_mount_on_extruded_band()
    test_planar_chart_tracks_rotation()
    test_annulus_sweep_mounts_outer_wall()
    test_facing_inner_outer_wall()
    test_facing_shell_and_revolve()
    test_tubular_finish_facing()
    test_align_poses_without_parenting()
    test_boolean_wall_not_charted()
    test_seat_attach_orients_move_translates()
    test_coupled_composition()
    test_subshape_value_build()
    test_geo_review_keeps_subshape_scope()
    test_instanced_rig_animates()
    test_imported_rig_renders()
    test_rest_pose_dof_baked()
    test_rest_pose_analysis()
    test_overlap_semantics()
    test_motion_clash()
    test_lean()
    test_many_pieces()
    test_contact()
    test_neighbour()
    test_overlap_not_asked()
    test_clash_not_asked()
    test_clash_baseline()
    test_detach()
    test_mechanism_tier()
    test_seat_zero_dof()
    test_param_with_the_name_of_a_dof()
    test_seat_line()
    test_rest_clash()
    test_elbow_at_rest()
    test_instanced_idle_channel()
    test_export_once_clip()
    test_polygon_realizes()
    test_a_regular_polygon_stands_on_an_edge()
    test_non_planar_quad_split()
    test_shading_normals()
    test_smooth_normals_do_not_move_a_box_texture()
    test_smoothmin_bulges()
    test_weld_coplanarity()
    test_weld_operand_unions()
    test_a_turned_weld_has_no_triangle_outside_its_faces()
    test_sweep_respects_distance_domain()
    check("zfight fires on flush exposed coincidence", ZF_DECAL, "standard",
          present=["W-ZFIGHT"])
    check("zfight ignores a buried stacked interface", ZF_STACK, "standard",
          absent=["W-ZFIGHT"])
    check("carry fires on seated part of an animated joint", CARRY_SEATED,
          "standard", present=["I-CARRY"])
    check("carry skipped for a non-animated joint (standard)", CARRY_STATIC,
          "standard", absent=["I-CARRY"])
    check("carry caught for any joint (intensive)", CARRY_STATIC, "intensive",
          present=["I-CARRY"])
    check("carry ignores a gimbal with a gap", CARRY_GIMBAL, "standard",
          absent=["I-CARRY"])
    check("carry ignores a bearing on the rotor's axis", CARRY_BEARING,
          "intensive", absent=["I-CARRY"])
    check_carry_pre_af12("carry fired on the bearing before AF-12", CARRY_BEARING,
                         "intensive")
    check("carry ignores a part the author mounted elsewhere", CARRY_MOUNTED,
          "standard", absent=["I-CARRY"])
    check_carry_pre_af12("carry fired on the mounted part before AF-12",
                         CARRY_MOUNTED, "standard")
    check("carry ignores a real gap over a tall rotor", CARRY_TALL_GAP,
          "standard", absent=["I-CARRY"])
    check_carry_pre_eps("carry fired on the tall rotor's gap under eps",
                        CARRY_TALL_GAP, "standard")
    check("carry fires on a seat a rest DOF opens", CARRY_REST_GAP,
          "standard", present=["I-CARRY"])
    check_carry_pre_zero_dof("carry missed the rest-opened seat at the rest pose",
                             CARRY_REST_GAP, "standard")
    check("carry ignores a host that surrounds its rotor", CARRY_WRAP,
          "standard", absent=["I-CARRY"])
    check_carry_pre_wrap("carry fired on the surrounding host before the guard",
                         CARRY_WRAP, "standard")
    check("carry ignores a host its rotor stands proud of", CARRY_PROUD,
          "standard", absent=["I-CARRY"])
    check_carry_pre_solid("carry fired on the proud host before the solid test",
                          CARRY_PROUD, "standard")
    check("carry fires on a wide part resting on a small rotor", CARRY_WIDE_TOP,
          "standard", present=["I-CARRY"])
    check_carry_pre_wrap_top("a containment-only guard swallowed the wide part",
                             CARRY_WIDE_TOP, "standard")
    check("an enclosed part that nothing holds is buried, and gives one row", HIDDEN, "intensive",
          present=["W-BURIED"], absent=["I-HIDDEN", "W-FLOAT"])
    check("hidden fires for an enclosed part that a joint holds", HIDDEN_HELD, "intensive",
          present=["I-HIDDEN"], absent=["W-BURIED"])
    check("hidden silent for a rod between two beams of one part", HIDDEN_ROD,
          "intensive", absent=["I-HIDDEN"])
    check("hidden not flagged in standard tier", HIDDEN_HELD, "standard",
          absent=["I-HIDDEN"])
    check("empty fires when a boolean annihilates a part", EMPTY_ANNIH, "standard",
          present=["W-EMPTY"])
    check("empty silent when the subtraction leaves a real solid", EMPTY_OK, "standard",
          absent=["W-EMPTY"])
    check("empty silenced in the off tier", EMPTY_ANNIH, "off", absent=["W-EMPTY"])
    check("finish-empty fires on an off-axis normal", FINISH_OFFAXIS, "standard",
          present=["W-FINISH-EMPTY"])
    check("finish-empty silent when the normal matches a face", FINISH_MATCHES,
          "standard", absent=["W-FINISH-EMPTY"])
    check("finish-empty fires when provenance contributes no face", FINISH_PROV_CARVED,
          "standard", present=["W-FINISH-EMPTY"])
    check("finish-empty silenced in the off tier", FINISH_OFFAXIS, "off",
          absent=["W-FINISH-EMPTY"])
    for name, mark, want in (
            ("a mark on its face", "disc(0.1) on top @ center", []),
            ("a mark beside its face", "disc(0.1) on top @ (1.4, 0.5)", [["p"]]),
            ("a mark that the edge cuts", "disc(0.1) on top @ (1.02, 0.5)", []),
            ("a mark above the wall", "disc(0.1) on (cylindrical on c) @ (0.5, 1.3)", [["c"]]),
            ("a mark on the seam of a wall", "disc(0.1) on (cylindrical on c) @ (0, 0.5)", []),
            ("a layout of no copy", "linear(count: 0, offset: 1) on top of { disc(0.1) }", [])):
        check_finish_rows(f"finish-empty: {name}", "t = shape {\n  part p = cube(1)\n"
                          "  part c = cyl(0.3, 1) |> move((3, 0, 0))\n"
                          "  surface top = planar(normal: (0, 0, 1)) on p\n"
                          f"  surface m = {mark}\n"
                          "  finish m with: material(base_colour: (1, 0, 0))\n}", want)
    check_finish_rows("finish-empty silent when one copy has the face", FINISH_COPIES_SOME, [])
    check_finish_rows("finish-empty speaks once for the authored finish", FINISH_COPIES_NONE,
                      [["bank__0__body", "bank__1__body", "bank__2__body"]])
    check_finish_rows("finish-empty speaks once for all the parts of an array", FINISH_COPIES_ALL,
                      [[f"bank__{i}__{p}" for i in range(3) for p in ("body", "cap")]])
    check("finish-ambiguous fires when planar catches two disjoint faces", FINISH_AMBIG,
          "standard", present=["W-FINISH-AMBIGUOUS"])
    check("finish-empty silent on an attached part's seated face", FINISH_ATTACHED,
          "standard", absent=["W-FINISH-EMPTY"])
    check_pieces("pieces: a floating part is its own piece", PIECE_FLOAT, 2)
    check_pieces("pieces: a resting part merges into one", PIECE_TOUCH, 1)
    check_pieces("pieces: an attached part seated on a face interior merges", PIECE_SEATED, 1)
    check_pieces("pieces: one part with two disjoint islands splits", PIECE_MIRROR, 2)
    check("float fires on a part touching nothing with no relation", PIECE_FLOAT,
          "standard", present=["W-FLOAT"])
    check("float silent on two parts that stand on the ground", PIECE_GROUND,
          "standard", absent=["W-FLOAT"])
    check("float silent on a resting (touching) part", PIECE_TOUCH,
          "standard", absent=["W-FLOAT"])
    check("float silent on an attached part", PIECE_SEATED, "standard", absent=["W-FLOAT"])
    check("loose fires on a touching-but-unattached pair (intensive)", PIECE_TOUCH,
          "intensive", present=["I-LOOSE"])
    check_finish_rows("loose speaks once for the copies of one pair", LOOSE_COPIES,
                      [["row__0__block", "row__0__plate"] + [f"row__{i}__{p}" for i in (1, 2) for p in ("block", "plate")]],
                      "I-LOOSE", "intensive")
    check("loose silent in the standard tier", PIECE_TOUCH, "standard", absent=["I-LOOSE"])
    check("loose silent on an attached pair (intensive)", PIECE_SEATED,
          "intensive", absent=["I-LOOSE"])
    check("loose silent on a stamped bank vs its `on` host (AF-2)",
          LOOSE_STAMPED_BANK, "intensive", absent=["I-LOOSE", "W-FLOAT"])
    check("float silent on a stamped bank vs its `on` host (AF-2)",
          LOOSE_STAMPED_BANK, "standard", absent=["W-FLOAT"])
    check("loose silent on a let-hosted attach through an opaque wrapper (AF-2)",
          LOOSE_LET_HOSTED_ATTACH, "intensive", absent=["I-LOOSE", "W-FLOAT"])
    check("float silent on a let-hosted attach through an opaque wrapper (AF-2)",
          LOOSE_LET_HOSTED_ATTACH, "standard", absent=["W-FLOAT"])
    check("loose still fires on an unrelated touching pair (AF-2 must not blind it)",
          PIECE_TOUCH, "intensive", present=["I-LOOSE"])
    check("finish-ambiguous silent on a single-face planar", FINISH_MATCHES,
          "standard", absent=["W-FINISH-AMBIGUOUS"])
    check("off tier is silent", ZF_DECAL, "off", absent=["W-ZFIGHT", "I-CARRY"])
    check("suppression silences W-ZFIGHT", ZF_SUPPRESSED, "standard",
          absent=["W-ZFIGHT"])
    check("seam fires on a static part hand-aligned off a face (intensive)",
          SEAM_GAP, "intensive", present=["I-SEAM"])
    check("seam not flagged in standard tier", SEAM_GAP, "standard",
          absent=["I-SEAM"])
    check("seam silent when the pair is properly attached", SEAM_ATTACHED,
          "intensive", absent=["I-SEAM"])
    check("seam silent for a deliberately floating prop (wide gap)", SEAM_FLOATING,
          "intensive", absent=["I-SEAM"])
    check("seam silent for comparable side-by-side runs (not a seat)", SEAM_PARALLEL,
          "intensive", absent=["I-SEAM"])
    check("suppression silences I-SEAM", SEAM_SUPPRESSED, "intensive",
          absent=["I-SEAM"])
    check("seam is scale-invariant — fires on a ×1000 coordinate grid too",
          SEAM_LARGE_GRID, "intensive", present=["I-SEAM"])
    check("seam floor is scale-relative — a flush pair on a large grid is not a seam",
          SEAM_LARGE_TOUCH, "intensive", absent=["I-SEAM"])
    check("seam catches a wider hand-slop gap (6% of face, inside the 6.5% band)",
          SEAM_WIDER, "intensive", present=["I-SEAM"])
    # --- surface mounting (§3.8): the realized MESH is seated on the chart -------
    import math as _m
    # grid on a cylinder wall — every mounted bead's vertices hug radius ≈ 1.0
    check_mount("mount: grid seats on the cylinder wall", """
t = shape {
  let body = cyl(1, 2)
  part wall = body
  part beads = grid(rows: 3, cols: 6, spread: (0.16, 0.2)) on (cylindrical(axis: (0, 0, 1)) on body) of { sphere(0.05) }
}
""", lambda vs: (
        # the bead vertices (radius within ~0.05 of the wall) exist and straddle the wall
        (any(0.95 < _m.hypot(p[0], p[1]) < 1.06 for p in vs)
         and max(_m.hypot(p[0], p[1]) for p in vs) < 1.06),
        f"max radius={max(_m.hypot(p[0], p[1]) for p in vs):.3f}"))

    # a BEVELED cyl is still a valid cylindrical mount host — a bevel is a cosmetic
    # edge treatment, not a new solid, so charting peels it (else `cyl |> bevel` — a
    # natural finish — silently E-CAP-drops the mounted part though the checker passed).
    check_mount("mount: seats on a BEVELED cylinder wall", """
t = shape {
  let body = cyl(1, 2) |> bevel(0.03)
  part wall = body
  part beads = grid(rows: 3, cols: 6, spread: (0.16, 0.2)) on (cylindrical(axis: (0, 0, 1)) on body) of { sphere(0.05) }
}
""", lambda vs: (
        any(0.95 < _m.hypot(p[0], p[1]) < 1.06 for p in vs),
        f"no beads on the wall — beveled cyl lost its host (max r="
        f"{max(_m.hypot(p[0], p[1]) for p in vs):.3f})"))

    # a bevel-wrapped SURFACE VALUE is still chartable — surface_chart peels the
    # cosmetic bevel (same class as the beveled solid host, one level up).
    check_mount("mount: seats on a BEVELED flat surface value", """
t = shape {
  part beads = grid(rows: 2, cols: 3, spread: (0.3, 0.3)) on (quad(1.4, 1.4) |> bevel(0.03)) of { sphere(0.05) }
}
""", lambda vs: (len(vs) > 50, f"only {len(vs)} verts — beveled surface lost its chart"))

    # `cap on X at:start|end` — the flat END cap(s) of a profile-along-an-axis solid,
    # named by construction order (not a geometric normal), one chart for mount+finish.
    # Each marker is a flag that pokes 0.05 OUT along the cap's outward normal (base at
    # the seat), so a vertex past the host along that normal proves the cap was found at
    # the right end AND oriented outward — distinguishing it from the host's own geometry.
    FLAG = "box((-0.012,-0.012,0), (0.012,0.012,0.05))"

    # loft: start = profile a (big quad, z=0), end = profile b (small quad, z=0.5)
    check_mount("mount: cap on a loft at:end seats on the far profile", f"""t = shape {{
      part body = loft(quad(0.4, 0.3), quad(0.2, 0.15) |> move((0, 0, 0.5)))
      part f = {FLAG}
      attach f to:((cap(at:end) on body) @ center)
    }}""", lambda vs: (
        any(p[2] > 0.53 and abs(p[0]) < 0.03 and abs(p[1]) < 0.03 for p in vs),
        "loft cap at:end did not seat on the +Z profile (0,0,0.5)"))
    check_mount("mount: cap on a loft at:start seats on the near profile", f"""t = shape {{
      part body = loft(quad(0.4, 0.3), quad(0.2, 0.15) |> move((0, 0, 0.5)))
      part f = {FLAG}
      attach f to:((cap(at:start) on body) @ center)
    }}""", lambda vs: (
        any(p[2] < -0.03 and abs(p[0]) < 0.03 and abs(p[1]) < 0.03 for p in vs),
        "loft cap at:start did not seat on the −Z profile (0,0,0) facing outward"))

    # sweep: end = profile at rail t=1 (here the rail ends going +X at z=0.25). The flag
    # pokes past x=0.5 at z≈0.25 — a bbox cap would sit at bbox mid-height (z≈0.12).
    check_mount("mount: cap on a swept tube at:end seats at the rail endpoint", f"""t = shape {{
      part tube = sweep(disc(0.06)) along (catmull([(0,0,0),(0.2,0,0.25),(0.5,0,0.25)]))
      part f = {FLAG}
      attach f to:((cap(at:end) on tube) @ center)
    }}""", lambda vs: (
        any(p[0] > 0.53 and abs(p[1]) < 0.03 and 0.21 < p[2] < 0.29 for p in vs),
        "sweep cap at:end did not seat at the rail endpoint (0.5,0,0.25)"))

    # extrude: start = base profile (z=0, −Z), end = top (z=height, +Z)
    check_mount("mount: cap on an extrude at:end/start seats at the two ends", f"""t = shape {{
      part post = disc(0.1) |> extrude(0.4)
      part fe = {FLAG}
      part fs = {FLAG}
      attach fe to:((cap(at:end) on post) @ center)
      attach fs to:((cap(at:start) on post) @ center)
    }}""", lambda vs: (
        any(p[2] > 0.43 and abs(p[0]) < 0.03 for p in vs)
        and any(p[2] < -0.03 and abs(p[0]) < 0.03 for p in vs),
        "extrude caps did not seat at z=0.4 (end,+Z) and z=0 (start,−Z)"))

    # revolve SECTOR: SCREW lathes θ:0→angle, so start = θ=0, end = θ=angle. Here the
    # profile sits at r≈0.35 on the +X axis; a 90° sector caps at θ=0 (+X, facing −Y)
    # and θ=90° (+Y, facing −X). The flags poke off the wedge (−Y and −X).
    check_mount("mount: cap on a sector revolve at:start/end seats at θ=0 and θ=angle",
                f"""t = shape {{
      part wedge = revolve(disc(0.06) |> rotx(pi/2) |> move((0.35,0,0)), pi*0.5)
      part fs = {FLAG}
      part fe = {FLAG}
      attach fs to:((cap(at:start) on wedge) @ center)
      attach fe to:((cap(at:end) on wedge) @ center)
    }}""", lambda vs: (
        any(p[1] < -0.03 and 0.30 < p[0] < 0.40 for p in vs)
        and any(p[0] < -0.03 and 0.30 < p[1] < 0.40 for p in vs),
        "sector-revolve caps did not seat at θ=0 (+X) and θ=angle (+Y)"))

    # hollow (annulus) section: the cap profile has no simply-connected flat chart, but
    # its cap plane is real — the extent falls back to the profile bbox, so a pipe's rim
    # caps still mount/paint (regression: it used to drop the cap → finish painted the
    # WHOLE pipe). `@ center` sits at the ring centre (over the bore) at the rail end.
    check_mount("mount: cap on a hollow (annulus) pipe seats at the rim end", f"""t = shape {{
      part pipe = sweep(annulus(0.05, 0.08)) along (polyline([(0,0,0),(0,0,0.6)]))
      part f = {FLAG}
      attach f to:((cap(at:end) on pipe) @ center)
    }}""", lambda vs: (
        any(p[2] > 0.63 and abs(p[0]) < 0.03 and abs(p[1]) < 0.03 for p in vs),
        "annulus-section cap dropped — pipe rim not paintable/mountable"))

    # a SECTOR revolve's curved WALL is charted θ:0→angle (u=0 = the start-cap edge,
    # u=1 = the end-cap edge), matching the realizer's SCREW and `_revolve_end_cap` —
    # NOT centered on θ=0. Here the 90° wedge has material only at θ∈[0°,90°] (y≥0), so a
    # marker mounted at u=0 must sit at θ=0 (y≈0); the old centered chart put u=0 at
    # θ=−45° (y<0, off the wedge). Guards `_revolve_shell`'s angular convention.
    check_mount("mount: sector-revolve wall u=0 sits at θ=0 (not centered)", """
t = shape {
  part wedge = revolve(disc(0.06) |> rotx(pi / 2) |> move((0.35, 0, 0)), pi * 0.5)
  part m0 = cube(0.02)
  attach m0 to:(wedge @ (0, 0.5))
}
""", lambda vs: (
        not any(p[1] < -0.06 for p in vs),
        "sector wall charted centered — u=0 landed at θ=−angle/2 (below the wedge)"))

    # negative: a host with NO construction cap (a `cube` is not a profile-along-
    # an-axis node) — `cap` is uncharted → the attach E-CAP-DROPS the flag cleanly
    # (build SURVIVES, checker passed on sort alone). Verifies the check/build split is
    # graceful, not a crash, and that nothing seats where a phantom cap would be.
    # (A `cyl`/`cone`/`prism` DOES have construction caps now — the positive below.)
    check_mount("mount: cap on a cap-less solid drops the seat (no phantom mount)",
                f"""t = shape {{
      part block = cube(0.4)
      part f = {FLAG}
      attach f to:((cap(at:end) on block) @ center)
    }}""", lambda vs: (
        not any(abs(p[0]) < 0.03 and abs(p[1]) < 0.03 and p[2] > 0.24 for p in vs),
        "a cap-less host should E-CAP-drop the flag, but something seated past the cube top"))

    # positive: `cap` on the axis PRIMS (cyl/cone/prism join the profile-along-an-
    # axis family) — at:end seats on the cyl TOP (z=+h/2); a POINTED cone's apex is
    # a point, so at:end drops (only at:start, the base, is a cap).
    check_mount("mount: cap on a cyl prim seats at the top", f"""t = shape {{
      part drum = cyl(0.2, 0.4)
      part f = {FLAG}
      attach f to:((cap(at:end) on drum) @ center)
    }}""", lambda vs: (
        any(abs(p[0]) < 0.03 and abs(p[1]) < 0.03 and p[2] > 0.24 for p in vs),
        "cap on a cyl prim did not seat the flag on the top face"))
    check_mount("mount: cap at:end on a POINTED cone drops (apex is a point)",
                f"""t = shape {{
      part spike = cone(0.3, 0.5)
      part f = {FLAG}
      attach f to:((cap(at:end) on spike) @ center)
    }}""", lambda vs: (
        not any(p[2] > 0.28 for p in vs),
        "a pointed cone's apex should E-CAP-drop the seat, but something landed there"))

    # revolve of an OPEN profile (a lathed shell) then thicken — used to crash
    # ('NoneType modifiers': realize(Path)=None fed straight to the SCREW modifier).
    check_mount("revolve open profile thickens to a shell", """
t = shape {
  let prof: Path = catmull([(1.2, 0, 0), (0.8, 0, 3), (0.95, 0, 6)])
  part shell = prof |> revolve(tau) |> thicken(0.07)
}
""", lambda vs: (len(vs) > 100, f"only {len(vs)} verts — open profile didn't lathe"))

    # a MOVED revolve must lathe about its own axis then translate — not collapse to
    # the world origin (SCREW spins about world Z; baking the move first breaks it).
    check_mount("revolve moved off-axis keeps its centre", """
t = shape {
  let prof: Path = catmull([(1, 0, 0), (0.7, 0, 2), (0.9, 0, 4)])
  part shell = prof |> revolve(tau) |> thicken(0.06) |> move((3, 0, 0))
}
""", lambda vs: (
        min(p[0] for p in vs) > 1.5 and max(p[0] for p in vs) < 4.5,
        f"x range [{min(p[0] for p in vs):.2f},{max(p[0] for p in vs):.2f}] — not centred at x=3"))

    # tubular: studs mounted around a swept-tube TORUS wall — every stud vertex sits
    # on the tube surface, i.e. its distance to the tube centreline (a ring of radius
    # 3.0) is ≈ the tube radius 0.5 (± the stud's own half-size).
    check_mount("mount: studs seat on a swept-tube (torus) wall", """
t = shape {
  part studs = grid(rows: 16, cols: 3, spread: (0.15, 0.3)) on (tubular on (sweep(disc(0.5)) along circle(3))) of { cube(0.06) }
}
""", lambda vs: (
        len(vs) > 100 and all(
            abs(_m.sqrt((_m.hypot(p[0], p[1]) - 3.0) ** 2 + p[2] ** 2) - 0.5) < 0.13
            for p in vs),
        f"n={len(vs)} max tube-surface dev="
        f"{max(abs(_m.sqrt((_m.hypot(p[0], p[1]) - 3.0)**2 + p[2]**2) - 0.5) for p in vs):.3f}"
        if vs else "no verts"))

    # BOTH walls of a HOLLOW (annulus) swept tube host a mount — the default/outer wall
    # AND the inner bore (`facing:inward`). A tube-center circle at R=2.5; annulus section
    # ri=0.2, ro=0.45, so a stud CENTER on the outer wall sits ~0.45 from the tube centre
    # and on the bore wall ~0.20. The bore assertion (dist < 0.30) is the discriminator: it
    # fails if `facing:inward` wrongly seats on the 0.45 outer wall. (`finish`-facing has its
    # own test; this proves the MOUNT — frame placement — reaches both surfaces.)
    _tdist = lambda p, R: _m.sqrt((_m.hypot(p[0], p[1]) - R) ** 2 + p[2] ** 2)
    check_mount("mount: studs seat on the OUTER wall of a hollow (annulus) swept tube", """
t = shape {
  part studs = grid(rows: 16, cols: 3, spread: (0.15, 0.3)) on (tubular(facing: outward) on (sweep(annulus(0.2, 0.45)) along circle(2.5))) of { cube(0.05) }
}
""", lambda vs: (
        len(vs) > 100 and all(abs(_tdist(p, 2.5) - 0.45) < 0.14 for p in vs),
        f"n={len(vs)} outer-wall dev max="
        f"{max(abs(_tdist(p, 2.5) - 0.45) for p in vs):.3f}" if vs else "no verts"))

    check_mount("mount: studs seat on the INNER BORE wall of a hollow swept tube (facing:inward)", """
t = shape {
  part studs = grid(rows: 16, cols: 3, spread: (0.15, 0.3)) on (tubular(facing: inward) on (sweep(annulus(0.2, 0.45)) along circle(2.5))) of { cube(0.05) }
}
""", lambda vs: (
        len(vs) > 100 and all(_tdist(p, 2.5) < 0.30 for p in vs),
        f"n={len(vs)} bore max-dist={max(_tdist(p, 2.5) for p in vs):.3f} "
        f"(must be <0.30 — on the 0.20 bore, not the 0.45 outer wall)" if vs else "no verts"))

    # ring of bolts on a flat cap — bolt vertices ring the cap at z≈+h/2, radius≈0.6
    check_mount("mount: radial bolts ring the cap", """
t = shape {
  let body = cyl(1, 0.4)
  part bolts = radial(count: 8, radius: 0.6) on (planar(normal: (0, 0, 1)) on body) of { cyl(0.06, 0.12) }
}
""", lambda vs: (
        all(p[2] > 0.1 for p in vs if _m.hypot(p[0], p[1]) > 0.4),
        "some bolt vertices sit below the cap"))

    check("seat-approx fires on an untiered (swept-ribbon) host", SEAT_APPROX_UNTIERED,
          "standard", present=["I-SEAT-APPROX"])
    try:
        Rnd.clear_scene()
        nodes = parse(SEAT_APPROX_UNTIERED)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
        objs, _ = Rnd.build(nodes, {})
        advs = Rnd.geo_review(sd, SEAT_APPROX_UNTIERED, objs, "standard")
        seat_advs = [a for a in advs if a["code"] == "I-SEAT-APPROX"]
        if len(seat_advs) == 1 and seat_advs[0]["parts"] == ["pad"] \
                and "no analytic inset" in seat_advs[0]["msg"]:
            PASS.append("seat-approx: names the DECLINED part and its reason")
        else:
            FAIL.append(f"seat-approx: names the DECLINED part and its reason "
                        f"— got {seat_advs}")
    except Exception as exc:
        FAIL.append(f"seat-approx: names the DECLINED part and its reason "
                    f"— raised {type(exc).__name__}: {exc}")

    # a correctly-seated asset (a real cylinder-wall inset) emits NO advisory —
    # `gauge_pod` (the corpus dial-housing mount) is the DECISIONS.md worked example.
    try:
        gp_path = os.path.join(HERE, "..", "eval", "programs", "gauge_pod.aitna")
        gp_src = open(gp_path).read()
        Rnd.clear_scene()
        gp_nodes = parse(gp_src)
        Rnd.PROGRAM, Rnd.BASE_DIR, Rnd.MAIN_SHAPE = gp_nodes, os.path.dirname(gp_path), "gauge_pod"
        gp_sd = Rnd.main_shape(gp_nodes)
        gp_objs, _ = Rnd.build(gp_nodes, {})
        gp_advs = Rnd.geo_review(gp_sd, gp_src, gp_objs, "standard")
        gp_codes = {a["code"] for a in gp_advs}
        if "I-SEAT-APPROX" not in gp_codes:
            PASS.append("seat-approx: silent on gauge_pod's real cylinder-wall inset")
        else:
            FAIL.append("seat-approx: silent on gauge_pod's real cylinder-wall inset "
                        f"— got {[a for a in gp_advs if a['code'] == 'I-SEAT-APPROX']}")
    except Exception as exc:
        FAIL.append("seat-approx: silent on gauge_pod's real cylinder-wall inset "
                    f"— raised {type(exc).__name__}: {exc}")

    for f in FAIL:
        print("  FAIL", f)
    print("=" * 60)
    print(f"geometry review tests: {len(PASS)} passed, {len(FAIL)} failed")
    print("=" * 60)
    sys.exit(1 if FAIL else 0)


if __name__ == "__main__":
    main()
