"""Pure rigmath tests + the GOLDEN POSE VECTORS for runtime ports.

Layers:
  1. Frame-law unit tests — hinge/slide/travel locals and 2-joint composition
     against hand-computed matrices.
  2. Golden vectors — for the fixture assets, sampled DOF bindings → every
     joint/part world matrix, plus track_z_y quats and sample_polyline probes,
     written to `aitna/golden/rigmath_golden.json` on first run and ASSERTED
     against thereafter. A TypeScript (or any) port of rigmath must reproduce
     this file bit-for-bit within 1e-9 — that is the port's conformance test.
     Regenerate deliberately with REGOLD=1 (a diff of the golden file is a
     semantic change to the animation contract and should be reviewed as one).

     REGOLD also rewrites the JS port's IR fixtures (`ide/test/fixtures/`) from
     FIXTURES, because the golden stores only matrices — the port needs the joint
     METADATA from the IR to replay them, and it has no compiler in node. The two
     MUST regenerate together: repointing FIXTURES while leaving stale fixtures
     behind silently un-tests the port (every asset entry misses its fixture and
     the conformance run degrades to "file missing").

    python -m aitna.test_rigmath
"""
import json
import math
import os

from . import ast as A
from . import ir, pathmath, rigmath
from .parser_postfreeze import parse
from . import exactnum as XN
from .bpy import curve, geo as G
from .bpy.geo import Mat4

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)                     # the dir holding aitna/ and ide/
ASSETS = os.path.join(HERE, "assets", "lib")
GOLDEN = os.path.join(HERE, "golden", "rigmath_golden.json")
PORT_FIXTURES = os.path.join(ROOT, "ide", "test", "fixtures")

FIXTURES = [("hinge_walker.aitna", "hinge_walker"),   # nested hinge chain + mirror instance
            ("belt_curve.aitna", "belt_curve"),       # travel DOF on a curved path
            ("rail_carrier.aitna", "rail_slider"),    # arm unit riding a slide parent
            ("rail_carrier.aitna", "rail_traveler")]  # …and a travel parent

_X, _Y, _Z = (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)


def _cubics(points):
    return [G.Cubic(*c) for c in pathmath.catmull_pieces(points)]


_SHEAR = Mat4.scale((1.0, 3.0, 0.5)) @ Mat4.rot("z", 0.5)

# The rails of the `rail` vectors: each kind of piece, a closed rail, an ellipse, a
# circle and a cubic after a shear, a mirrored circle, a flat one, and a path that turns
# back (AF-306), and the two degenerate cases of `QuadBez` (a constant speed, and a straight one that speeds up).
RAILS = [
    _cubics([(-0.4, 0.0, 0.0), (0.0, 0.2, 0.1), (0.4, 0.0, 0.3), (0.5, 0.3, 0.2)]),
    _cubics([(1.0, 0.0, 0.0), (0.0, 1.0, 0.2), (-1.0, 0.0, 0.0), (1.0, 0.0, 0.0)]),
    [G.Arc((0.1, 0.0, 0.0), 0.5, 0.0, 2 * math.pi, _X, _Y)],
    [G.Line((0.0, 0.0, 0.0), _X), G.QuadBez(_X, (2.0, 0.0, 0.0), (2.0, 1.0, 0.0)),
     G.Arc((2.0, 1.0, 1.0), 1.0, -math.pi / 2, 0.4, _Y, _Z)],
    [G.QuadBez((0.0, 0.0, 0.0), _X, (2.0, 0.0, 0.0)), G.QuadBez((2.0, 0.0, 0.0), (3.0, 0.0, 0.0), (6.0, 0.0, 0.0))],
    [G.Arc((0.1, 0.0, 0.0), 0.5, 0.0, 2 * math.pi, _X, (0.0, 3.0, 0.0))],
    curve.transform_pieces([G.Arc((0.1, 0.0, 0.0), 0.5, 0.0, 2 * math.pi, _X, _Y)], _SHEAR),
    curve.transform_pieces(_cubics([(-0.4, 0.0, 0.0), (0.0, 0.2, 0.1), (0.4, 0.0, 0.3)]), _SHEAR),
    curve.transform_pieces([G.Arc((0.1, 0.0, 0.0), 0.5, 0.0, 2 * math.pi, _X, _Y)],
                           Mat4.scale((1.0, -3.0, 1.0))),
    [G.Arc((0.1, 0.0, 0.0), 0.5, 0.0, math.pi / 2, _X, (0.0, 0.0, 0.0))],
    _cubics([(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 0.0, 0.0)]),
]

_FAILS = []


def _check(name, cond, detail=""):
    if cond:
        print(f"  ok    {name}")
    else:
        _FAILS.append(name)
        print(f"  FAIL  {name}  {detail}")


def _close(a: Mat4, b, tol=1e-9):
    ra = a.rows()
    rb = b.rows() if isinstance(b, Mat4) else b
    return max(abs(ra[i][j] - rb[i][j]) for i in range(4) for j in range(4)) < tol


# --------------------------------------------------------------------------- #
#  1. frame-law units                                                          #
# --------------------------------------------------------------------------- #
def test_units():
    # hinge about +Z at pivot (1, 0, 0), dof = 90°: local = T(pivot)·Rz(90°)
    j = {"name": "h", "kind": "hinge", "pivot": (1, 0, 0), "axis": (0, 0, 1)}
    got = rigmath.joint_local(j, math.pi / 2)
    want = Mat4.translate((1, 0, 0)) @ Mat4.rot("z", math.pi / 2)
    _check("hinge local", _close(got, want))

    # slide along +X from pivot (0, 2, 0), dof 0.5 → T(0.5, 2, 0)
    j = {"name": "s", "kind": "slide", "pivot": (0, 2, 0), "axis": (1, 0, 0)}
    _check("slide local", _close(rigmath.joint_local(j, 0.5),
                                 Mat4.translate((0.5, 2, 0))))

    # travel on a straight +X path: at t=0.25 of a 2-long path → x=0.5, and
    # +Z must track +X (the track frame maps local Z to the tangent)
    j = {"name": "t", "kind": "travel", "pivot": (0, 0, 0), "axis": (1, 0, 0),
         "path_pieces": [G.Line((0, 0, 0), (2, 0, 0))]}
    got = rigmath.joint_local(j, 0.25)
    r = got.rows()
    _check("travel local position", abs(r[0][3] - 0.5) < 1e-9)
    _check("travel local Z→tangent",
           abs(r[0][2] - 1) < 1e-9 and abs(r[1][2]) < 1e-9 and abs(r[2][2]) < 1e-9)

    # composition: child hinge under parent hinge — child pivot orbits parent
    js = [
        {"name": "p", "kind": "hinge", "pivot": (0, 0, 0), "axis": (0, 0, 1),
         "parent": None},
        {"name": "c", "kind": "hinge", "pivot": (1, 0, 0), "axis": (0, 0, 1),
         "parent": "p"},
    ]
    w = rigmath.joint_worlds(js, {"p": math.pi / 2, "c": 0.0})
    # parent rotated 90°: the child empty's world position (its translation
    # column) is the parent-rotated child pivot — (1,0,0) must land at (0,1,0)
    pos = (w["c"].rows()[0][3], w["c"].rows()[1][3], w["c"].rows()[2][3])
    _check("2-joint composition (pivot orbits)",
           max(abs(pos[0] - 0), abs(pos[1] - 1), abs(pos[2])) < 1e-9, str(pos))

    # part under hinge at dof 0: world = identity (verts baked in place)
    pw = rigmath.part_worlds(js, {"arm": "p"}, {"p": 0.0, "c": 0.0})
    _check("part at rest = identity", _close(pw["arm"], Mat4()))


def test_pose_carriage():
    """`mat · F = F' · K` at each tangent (AF-39), for a chain of poses: the turn of the
    first pose is the start of the second one."""
    def frame(turn, v):
        return rigmath.quat_to_mat4(rigmath.travel_turn(turn, v))

    dirs = [(1, 0, 0), (0, 0, 1), (0.3, -0.7, 0.2), (-0.5, 0.4, -0.8), (0.9, 0.1, -0.4)]
    rot, sc = Mat4.rot, Mat4.scale
    poses = [Mat4.translate((1, 2, 3)), rot("z", 0.7), rot("x", 2.9), sc(3.0),
             sc((1.0, -1.0, 1.0)), sc((-2.0, -2.0, -2.0)),
             Mat4.axis_angle((1, 2, 3), 1.9) @ sc((1.0, 1.0, -1.0))]
    for a in poses:
        for b in poses:
            turn, whole, carried = None, Mat4(), Mat4()
            for m in (a, b):
                turn, k = rigmath.pose_carriage(turn, (1.0, 0.0, 0.0), m)
                whole, carried = m @ whole, k @ carried
            lin = whole.linear()
            s = abs(whole.linear_det()) ** (1.0 / 3.0)
            bad = max(max(abs(x - y) for x, y in zip((lin @ frame(None, v)).m,
                                                     (frame(turn, lin.xform_dir(v)) @ carried).m))
                      for v in dirs)
            _check(f"pose_carriage {poses.index(a)}, {poses.index(b)}", bad < 1e-12 * max(1.0, s),
                   str(bad))
            if turn is not None:
                q = rigmath.travel_turn(turn, (1.0, 0.0, 0.0))
                _check("  … the quaternion is that of the matrix", _close(
                    rigmath.quat_to_mat4(q), rigmath.travel_frame(turn, (1.0, 0.0, 0.0)), 1e-12))
    # a quarter turn is exact: each entry of the frame is 0, 1 or -1
    axes = [(1.0, 0.0, 0.0), (0.0, -1.0, 0.0), (0.0, 0.0, 1.0), (0.0, 0.0, -1.0)]
    quarter = G.Mat4.rot("x", XN.TAU / 4)
    for m in (Mat4(), quarter, quarter @ G.Mat4.rot("z", XN.TAU / 4)):
        turn, _ = rigmath.pose_carriage(None, axes[0], m)
        _check("a quarter turn of a rail is exact", all(
            c in (0.0, 1.0, -1.0) for v in axes for c in rigmath.travel_frame(turn, v).m))
    turn, k = rigmath.pose_carriage(None, (1.0, 0.0, 0.0), Mat4.translate((0, 2, 0)))
    _check("a translation gives no turn and moves nothing on the carriage",
           turn is None and k.m == Mat4().m)


def test_moving_parent_law():
    """A moving carriage (slide or travel `ride`) carrying a hinge chain: the
    whole jointed subtree must ride it RIGIDLY — at rest child DOFs, a part
    owned by any chain joint has the SAME world matrix as the carriage itself.
    The travel case is the composition law fix: a travel parent has no
    T(pivot)-shaped rest, so its children compose with the IDENTITY parent-
    inverse (exactly like travel-owned meshes), not T(-pivot_parent)."""
    owner = {"carriage": "ride", "upper": "sh", "fore": "el"}

    # -- slide parent: pinned regression (correct behavior, must stay) --------
    js = [
        {"name": "ride", "kind": "slide", "pivot": (0, 0, 1.04),
         "axis": (1, 0, 0), "parent": None},
        {"name": "sh", "kind": "hinge", "pivot": (0, 0, 1.14),
         "axis": (1, 0, 0), "parent": "ride"},
        {"name": "el", "kind": "hinge", "pivot": (0, 0, 1.54),
         "axis": (1, 0, 0), "parent": "sh"},
    ]
    for s in (0.0, 0.7):
        pw = rigmath.part_worlds(js, owner, {"ride": s, "sh": 0.0, "el": 0.0})
        _check(f"slide parent: chain rides rigidly (s={s})",
               _close(pw["upper"], pw["carriage"])
               and _close(pw["fore"], pw["carriage"]))
    # a bent elbow on a slid carriage rotates about the TRANSLATED pivot
    s, b = 0.7, math.pi / 2
    pw = rigmath.part_worlds(js, owner, {"ride": s, "sh": 0.0, "el": b})
    want = (Mat4.translate((s, 0, 0)) @ Mat4.translate((0, 0, 1.54))
            @ Mat4.rot("x", b) @ Mat4.translate((0, 0, -1.54)))
    _check("slide parent: bent child orbits the translated pivot",
           _close(pw["fore"], want))

    # -- travel parent: THE FIX (fails under T(-pivot_parent) composition) ----
    js = [
        {"name": "ride", "kind": "travel", "pivot": (-0.8, 0, 1.04),
         "axis": (1, 0, 0), "parent": None,
         "path_pieces": [G.Line((-0.8, 0, 1.04), (0.8, 0, 1.04))]},
        {"name": "sh", "kind": "hinge", "pivot": (0, 0, 1.14),
         "axis": (1, 0, 0), "parent": "ride"},
        {"name": "el", "kind": "hinge", "pivot": (0, 0, 1.54),
         "axis": (1, 0, 0), "parent": "sh"},
    ]
    for t in (0.0, 0.5, 1.0):
        dofs = {"ride": t, "sh": 0.0, "el": 0.0}
        pw = rigmath.part_worlds(js, owner, dofs)
        _check(f"travel parent: chain rides rigidly (t={t})",
               _close(pw["upper"], pw["carriage"])
               and _close(pw["fore"], pw["carriage"]))
        # child pivots live in the follower's curve frame:
        # world(sh) = world(ride) · local(sh)
        jw = rigmath.joint_worlds(js, dofs)
        _check(f"travel parent: child pivot in the curve frame (t={t})",
               _close(jw["sh"], jw["ride"] @ Mat4.translate((0, 0, 1.14))))
    # a bent elbow while travelling: the rotation happens INSIDE the curve
    # frame — world(fore) = world(ride) · [T(el)·Rx(b)·T(-el)]
    t, b = 0.5, math.pi / 3
    dofs = {"ride": t, "sh": 0.0, "el": b}
    pw = rigmath.part_worlds(js, owner, dofs)
    jw = rigmath.joint_worlds(js, dofs)
    want = (jw["ride"] @ Mat4.translate((0, 0, 1.54))
            @ Mat4.rot("x", b) @ Mat4.translate((0, 0, -1.54)))
    _check("travel parent: bent child rotates inside the curve frame",
           _close(pw["fore"], want))


# --------------------------------------------------------------------------- #
#  2. golden vectors                                                           #
# --------------------------------------------------------------------------- #
def _golden_payload():
    """-> (golden payload, {shape: IR wire json}) — the port needs both, from one list."""
    payload = {"format": 1, "tolerance": 1e-9, "assets": [], "track_z_y": [],
               "sample_polyline": []}
    irs = {}

    dirs = [(1, 0, 0), (0, 1, 0), (0, 0, 1), (0, 0, -1), (-1, 0, 0),
            (0.3, -0.7, 0.2), (-0.5, 0.4, -0.8), (1, 1, 1), (0.71, -0.71, 0.05),
            (0.9, 0.1, -0.4), (0, 1, 1), (2e-6, 0, 1)]
    payload["track_z_y"] = [
        {"v": list(v), "q": [round(c, 12) for c in rigmath.track_z_y(v)]}
        for v in dirs]

    turns = [sum((r[:3] for r in Mat4.axis_angle(a, r).rows()[:3]), []) for a, r in
             (((1, 0, 0), 1.2), ((0, 0, 1), -0.6), ((1, 2, 3), 2.5))]
    payload["travel_turn"] = [
        {"turn": [round(c, 12) for c in t], "v": list(v),
         "q": [round(c, 12) for c in rigmath.travel_turn(t, v)]}
        for t in turns for v in dirs[:-1]]

    poly = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0, 0, 0)]   # closed square
    for t in (0.0, 0.1, 0.25, 0.5, 0.99, 1.3, -0.2):
        pt, tang = pathmath.sample_polyline(poly, t)
        payload["sample_polyline"].append(
            {"pts": [list(p) for p in poly], "t": t,
             "point": [round(c, 12) for c in pt],
             "tangent": [round(c, 12) for c in tang]})

    payload["rail"] = [
        {"pieces": [ir.geo_to_json(p) for p in pieces], "t": t,
         "point": [round(c, 12) for c in pt], "tangent": [round(c, 12) for c in tang]}
        for pieces in RAILS for t in (0.0, 0.1, 0.37, 0.5, 0.83, 1.0, 1.3, -0.2)
        for pt, tang in [curve.PathRead.rail(pieces).at(t)]]

    for fname, shape in FIXTURES:
        path = os.path.join(ASSETS, fname)
        nodes = parse(open(path).read())
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
        asset = ir.compile_ir(sd, {}, program=nodes, base_dir=os.path.dirname(path),
                              source=os.path.relpath(path, ROOT), source_root=ROOT)
        irs[shape] = ir.asset_to_json(asset)
        owner = {p.id: p.owner for p in asset.parts if p.owner}
        entry = {"asset": shape, "bindings": []}
        for k in range(3):     # three deterministic DOF bindings
            dofs = {}
            for i, j in enumerate(asset.joints):
                if j.kind == "travel":
                    dofs[j.id] = (k * 0.37 + i * 0.11) % 1.0
                elif j.domain:
                    lo, hi = j.domain
                    dofs[j.id] = lo + (hi - lo) * ((k + 1) * (i + 1) % 7) / 7.0
                else:
                    dofs[j.id] = (k - 1) * 0.6 + i * 0.05
            jw = rigmath.joint_worlds(asset.joints, dofs)
            pw = rigmath.part_worlds(asset.joints, owner, dofs)
            entry["bindings"].append({
                "dofs": {n: round(v, 12) for n, v in dofs.items()},
                "joints": {n: [round(x, 9) for x in m.m] for n, m in sorted(jw.items())},
                "parts": {n: [round(x, 9) for x in m.m] for n, m in sorted(pw.items())},
            })
        payload["assets"].append(entry)
    return payload, irs


def _write_port_fixtures(irs):
    """Rewrite the JS port's IR fixtures from FIXTURES, pruning any that FIXTURES
    no longer names — a stale leftover would sit next to a golden that never
    references it while the shape it IS named for goes untested."""
    os.makedirs(PORT_FIXTURES, exist_ok=True)
    keep = {f"{shape}.ir.json" for shape in irs}
    for shape, obj in irs.items():
        with open(os.path.join(PORT_FIXTURES, f"{shape}.ir.json"), "w") as fh:
            json.dump(obj, fh, sort_keys=True, indent=1, ensure_ascii=False)
            fh.write("\n")
    stale = [f for f in os.listdir(PORT_FIXTURES)
             if f.endswith(".ir.json") and f not in keep]
    for f in stale:
        os.remove(os.path.join(PORT_FIXTURES, f))
    print(f"  --    port IR fixtures written: {PORT_FIXTURES} "
          f"({len(keep)} kept{', ' + str(len(stale)) + ' pruned' if stale else ''})")


def test_golden():
    payload, irs = _golden_payload()
    if not os.path.exists(GOLDEN) or os.environ.get("REGOLD"):
        os.makedirs(os.path.dirname(GOLDEN), exist_ok=True)
        with open(GOLDEN, "w") as fh:
            json.dump(payload, fh, indent=1, sort_keys=True)
        print(f"  --    golden vectors written: {GOLDEN}")
        _write_port_fixtures(irs)
        _check("golden vectors regenerate deterministically",
               json.dumps(payload, sort_keys=True)
               == json.dumps(_golden_payload()[0], sort_keys=True))
        return
    want = json.load(open(GOLDEN))
    got = json.loads(json.dumps(payload))    # normalize number types
    _check("golden pose vectors match", got == want,
           "rigmath output drifted from aitna/golden/rigmath_golden.json — if "
           "intentional, regenerate with REGOLD=1 and review the diff as an "
           "animation-contract change")
    # The port's fixtures are the golden's other half; assert them HERE, in the
    # suite that actually runs. (`ide/` tests are a separate `pnpm test` — when
    # only they guarded this, a FIXTURES repoint left them stale and unnoticed.)
    missing = [s for s in irs if not os.path.exists(
        os.path.join(PORT_FIXTURES, f"{s}.ir.json"))]
    _check("port IR fixtures present for every golden asset", not missing,
           f"ide/test/fixtures/ missing {missing} — regenerate with REGOLD=1")
    drifted = []
    for shape, obj in irs.items():
        p = os.path.join(PORT_FIXTURES, f"{shape}.ir.json")
        if os.path.exists(p) and json.load(open(p)) != json.loads(json.dumps(obj)):
            drifted.append(shape)
    _check("port IR fixtures match compiled IR", not drifted,
           f"ide/test/fixtures/ stale for {drifted} — the JS port would replay "
           "the golden against out-of-date joint metadata; REGOLD=1 to sync")


def test_rail_is_the_curve():
    """AF-305: a point of a rail is on the exact curve, and its direction does not stay
    constant and then jump."""
    for i, pieces in enumerate(RAILS):
        rail = curve.PathRead.rail(pieces)
        fine = curve.sample_pieces(pieces, [8000] * len(pieces))
        got = [(rail.at(k / 50), pathmath.sample_polyline(fine, k / 50)) for k in range(1, 50)]
        worst = max(max(math.dist(p, q), math.dist(u, v)) for (p, u), (q, v) in got)
        _check(f"rail {i} is its exact curve", worst < 2e-3, f"off by {worst}")


def test_clip_keys():
    """The Rust twin is `rigmath.rs`, `the_keys_of_a_clip_follow_its_length`."""
    k = rigmath.clip_keys
    top = rigmath.MAX_KEYS
    got = [k(0.5), k(1.6), k(24.0), k(1.6, 2), k(1.6, 10), k(1.6, 100), k(1e4), k(1e4, 7),
           k(2.0, 2, 60.0), k(60.0, 2, count=7), k(1.0, count=0)]
    _check("clip keys follow the length of the clip",
           got == [24, 39, 576, 40, 40, 39, top, top, 120, 7, 1], str(got))
    got = (rigmath.key_grid([(1, True), (3, False), (2, True)]), rigmath.key_grid([]))
    _check("the key grid holds each extreme", got == (12, 1), str(got))


def test_spread():
    """The points of each two axes fill their square. The Rust twin is `rigmath.rs`,
    `the_points_of_each_two_axes_fill_their_square`."""
    pts = [rigmath.spread(i, 8) for i in range(400)]
    empty = [(a, b, x, y) for a in range(8) for b in range(a)
             for x in range(5) for y in range(5)
             if not any(int(5 * p[a]) == x and int(5 * p[b]) == y for p in pts)]
    _check("the points of each two axes fill their square", not empty, str(empty[:4]))
    _check("the first point of the sequence", rigmath.spread(0, 3)
           == [0.41421356237309515, 0.7320508075688772, 0.2360679774997898], str(rigmath.spread(0, 3)))


def test_end_rows():
    """The Rust twin is `rigmath.rs`, `each_two_axes_meet_at_their_four_ends`."""
    bad = [(n, a, b) for n in range(2, 41) for a in range(n) for b in range(a)
           if len({(r[a], r[b]) for r in rigmath.end_rows(n)}) != 4]
    _check("each two axes meet at their four ends", not bad, str(bad[:4]))
    got = [len(rigmath.end_rows(n)) for n in (0, 1, 2, 9, 40)]
    _check("the number of end rows", got == [0, 0, 4, 10, 14], str(got))


def main():
    for t in (test_units, test_rail_is_the_curve, test_clip_keys, test_spread, test_end_rows, test_pose_carriage, test_moving_parent_law, test_golden):
        print(f"-- {t.__name__}")
        t()
    n = len(_FAILS)
    print(f"rigmath tests: {'ALL PASSED' if not n else str(n) + ' FAILED'}")
    return 1 if n else 0


if __name__ == "__main__":
    raise SystemExit(main())
