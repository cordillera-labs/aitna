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

    python -m aitna.test_rigmath
"""
import json
import math
import os

from . import ast as A
from . import ir, pathmath, rigmath
from .parser import parse
from .bpy.geo import Mat4

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, "assets", "lib")
GOLDEN = os.path.join(HERE, "golden", "rigmath_golden.json")

FIXTURES = [("hinge_walker.aitna", "hinge_walker"),   # nested hinge chain + mirror instance
            ("belt_curve.aitna", "belt_curve"),       # travel DOF on a curved path
            ("rail_carrier.aitna", "rail_slider"),    # arm unit riding a slide parent
            ("rail_carrier.aitna", "rail_traveler")]  # …and a travel parent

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
         "path": [(0, 0, 0), (2, 0, 0)]}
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
         "path": [(-0.8, 0, 1.04), (0.8, 0, 1.04)]},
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
    payload = {"format": 1, "tolerance": 1e-9, "assets": [], "track_z_y": [],
               "sample_polyline": []}

    dirs = [(1, 0, 0), (0, 1, 0), (0, 0, 1), (0, 0, -1), (-1, 0, 0),
            (0.3, -0.7, 0.2), (-0.5, 0.4, -0.8), (1, 1, 1), (0.71, -0.71, 0.05),
            (0.9, 0.1, -0.4), (0, 1, 1), (2e-6, 0, 1)]
    payload["track_z_y"] = [
        {"v": list(v), "q": [round(c, 12) for c in rigmath.track_z_y(v)]}
        for v in dirs]

    poly = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0, 0, 0)]   # closed square
    for t in (0.0, 0.1, 0.25, 0.5, 0.99, 1.3, -0.2):
        pt, tang = pathmath.sample_polyline(poly, t)
        payload["sample_polyline"].append(
            {"pts": [list(p) for p in poly], "t": t,
             "point": [round(c, 12) for c in pt],
             "tangent": [round(c, 12) for c in tang]})

    for fname, shape in FIXTURES:
        path = os.path.join(ASSETS, fname)
        nodes = parse(open(path).read())
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
        asset = ir.compile_ir(sd, {}, program=nodes, base_dir=os.path.dirname(path))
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
    return payload


def test_golden():
    payload = _golden_payload()
    if not os.path.exists(GOLDEN) or os.environ.get("REGOLD"):
        os.makedirs(os.path.dirname(GOLDEN), exist_ok=True)
        with open(GOLDEN, "w") as fh:
            json.dump(payload, fh, indent=1, sort_keys=True)
        print(f"  --    golden vectors written: {GOLDEN}")
        _check("golden vectors regenerate deterministically",
               json.dumps(payload, sort_keys=True)
               == json.dumps(_golden_payload(), sort_keys=True))
        return
    want = json.load(open(GOLDEN))
    got = json.loads(json.dumps(payload))    # normalize number types
    _check("golden pose vectors match", got == want,
           "rigmath output drifted from aitna/golden/rigmath_golden.json — if "
           "intentional, regenerate with REGOLD=1 and review the diff as an "
           "animation-contract change")


def main():
    for t in (test_units, test_moving_parent_law, test_golden):
        print(f"-- {t.__name__}")
        t()
    n = len(_FAILS)
    print(f"rigmath tests: {'ALL PASSED' if not n else str(n) + ' FAILED'}")
    return 1 if n else 0


if __name__ == "__main__":
    raise SystemExit(main())
