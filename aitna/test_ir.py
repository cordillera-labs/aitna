"""Canonical asset IR tests (aitna/ir.py) — the Phase-1 contract teeth:

  1. Geo codec: every geo.py node kind survives encode→decode→encode byte-stable.
  2. Asset round-trip on real assets (rigged travel conveyor, instanced robot).
  3. PROJECTION PURITY: the evaluator's flat namespaced export equals a pure
     rename (`flat_name`) of the canonical IR — projection may not add, drop, or
     re-derive structure.
  4. Referential completeness: every edge endpoint / owner / joint part in the
     IR resolves to a node that exists.
  5. Stable ids: statement reordering does not change the id set.
  6. Wire version gate.

    python -m aitna.test_ir
"""
import contextlib
import io
import json
import math
import os
import tempfile
from dataclasses import fields

from . import ast as A
from . import ir
from . import service
from .parser_postfreeze import parse
from .bpy import geo as G

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, "assets", "lib")
PROGRAMS = os.path.join(HERE, "eval", "programs")

FIXTURES = [
    ("belt_curve.aitna", "belt_curve"),      # travel DOF on a curved path + map-instanced cleats
    ("hinge_walker.aitna", "hinge_walker"),  # nested hinges + mirror-instanced sub-shape (leg)
]

_FAILS = []


def _check(name, cond, detail=""):
    if cond:
        print(f"  ok    {name}")
    else:
        _FAILS.append(name)
        print(f"  FAIL  {name}  {detail}")


def _ref_dict(ref):
    return {f.name: getattr(ref, f.name) for f in fields(ir.SourceRef)}


def _vec_close(a, b, eps=1e-6):
    return len(a) == len(b) and all(abs(float(x) - float(y)) <= eps for x, y in zip(a, b))


def _compile(fname, shape):
    path = os.path.join(ASSETS, fname)
    nodes = parse(open(path).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
    return sd, nodes, os.path.dirname(path)


# --------------------------------------------------------------------------- #
#  1. geo codec unit round-trips                                               #
# --------------------------------------------------------------------------- #
def test_geo_codec():
    box = G.Prim("box", {"min": (-0.1, -0.1, 0.0), "max": (0.1, 0.1, 0.2)})
    cyl = G.Prim("cyl", {"radius": 0.05, "height": 0.2, "segments": 24})
    mat = G.MaterialDef(base_colour=(0.2, 0.3, 0.4), metallic=1.0,
                        emission=G.TextureDef(pattern="grid", scale=2.0,
                                              colours=[(1, 0, 0), (0, 0, 1)]),
                        flow=0.25, name="GlowBeltA")
    samples = [
        box,
        G.Xf(G.Mat4.rot("z", 0.3) @ G.Mat4.translate((0, 1, 0)), box),
        G.Bevel(0.01, box, sel=G.Edges(box, by="direction", vec=(0, 0, 1))),
        G.Op("diff", box, cyl),
        G.Group(items=[box, cyl],
                rig=G.Rig(parts=[("a", box), ("b", cyl)],
                          joints=[{"name": "j", "kind": "hinge", "part": "a",
                                   "pivot": (0, 0, 0), "axis": (0, 0, 1),
                                   "parent": None, "drivers": {"spin"}}],
                          part_owner={"a": "j"})),
        G.Weld(items=[box, cyl], fillet=0.02),
        G.Smin(box, cyl, k=0.05),
        G.Extrude(G.Prim("disc", {"radius": 0.1}), height=0.3),
        G.Revolve(G.Prim("quad", {}), angle=math.pi, axis="x"),
        G.Sweep(G.Prim("disc", {"radius": 0.01}),
                G.Path(pts=[(0, 0, 0), (0, 1, 0), (1, 1, 0)])),
        G.Shell(box, thickness=0.02),
        G.Offset(box, distance=0.01),
        G.Hull(items=[box, cyl]),
        G.Loft(G.Prim("disc", {"radius": 0.1}), G.Prim("disc", {"radius": 0.2})),
        G.LoftN([G.Path(pts=[(0, 0, z), (1, 0, z)]) for z in (0, 1, 2)],
                [[G.Line((0, 0, z), (1, 0, z))] for z in (0, 1, 2)], ruled=True),
        G.Bridge(box, cyl),
        G.Fracture(box, dist="voronoi", count=7, gap=0.002, seed=3),
        G.Edges(box, by="boundary"),
        G.Fill(G.Path(pts=[(0, 0, 0), (1, 0, 0), (1, 1, 0)])),
        G.Skin(profiles=[G.Prim("disc", {"radius": r}) for r in (0.1, 0.2)]),
        G.Faces(box, index=2, normal=(0, 0, 1)),
        G.Section(box, point=(0, 0, 0.1), normal=(0, 0, 1)),
        G.SurfaceSel("cylindrical", cyl, params={"axis": (0, 0, 1)}),
        G.SubSurf(G.SurfaceSel("planar", box), u0=0.2, u1=0.8, v0=0.0, v1=0.5),
        G.SideRef(G.SurfaceSel("planar", box), side="back"),
        G.FrameSet(frames=[G.Frame(pos=(1, 2, 3), rot=G.Mat4.rot("x", 0.5))]),
        G.Finish(target=("part", "hull"), material=mat, specificity=0,
                 cycle=[mat, G.MaterialDef(name="Steel")]),
        G.Finish(target=("region", G.Faces(box, normal=(0, 0, 1))),
                 material=mat, specificity=1),
        G.Finish(target=("side", "panel", "front"), material=mat),
    ]
    for s in samples:
        e1 = ir.geo_to_json(s)
        s2 = ir.geo_from_json(json.loads(json.dumps(e1)))
        e2 = ir.geo_to_json(s2)
        kind = type(s).__name__ + (f"({s.kind})" if isinstance(s, G.Prim) else "")
        _check(f"geo codec {kind}", e1 == e2 and type(s2) is type(s))
    # decode coerces a Finish target back to a tuple
    f = ir.geo_from_json(json.loads(json.dumps(ir.geo_to_json(samples[-1]))))
    _check("geo codec Finish.target is tuple", isinstance(f.target, tuple))


# --------------------------------------------------------------------------- #
#  2. asset wire round-trip                                                    #
# --------------------------------------------------------------------------- #
def test_made_word_is_known():
    """A reader that dropped the word of `made` would paint the whole operand."""
    with open(os.path.join(HERE, "golden", "ir_wire_postfreeze",
                           "made_faces_probe.ir.json"), encoding="utf-8") as f:
        wire = f.read()
    ir.asset_from_json(json.loads(wire))
    try:
        ir.asset_from_json(json.loads(wire.replace('"made": "bevel"', '"made": "weld"')))
        _check("a reader refuses an unknown `made`", False)
    except ValueError as e:
        _check("a reader refuses an unknown `made`", "`made: weld`" in str(e), str(e))


def test_asset_roundtrip():
    for fname, shape in FIXTURES:
        sd, nodes, bdir = _compile(fname, shape)
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=bdir, source=fname)
        wants_anchors = any(isinstance(st, A.AnchorStmt) for st in sd.body)
        s1 = json.dumps(ir.asset_to_json(a), sort_keys=True)
        a2 = ir.asset_from_json(json.loads(s1))
        s2 = json.dumps(ir.asset_to_json(a2), sort_keys=True)
        _check(f"asset round-trip {shape}", s1 == s2)
        _check(f"asset non-trivial {shape}",
               a.parts and a.joints and a.edges and (a.anchors if wants_anchors else True),
               f"parts={len(a.parts)} anchors={len(a.anchors)} joints={len(a.joints)}")


# --------------------------------------------------------------------------- #
#  3. projection purity: flat export == pure rename of the canonical IR        #
# --------------------------------------------------------------------------- #
def test_projection_purity():
    from .bpy import evaluator as E
    for fname, shape in FIXTURES:
        sd, nodes, bdir = _compile(fname, shape)
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=bdir)
        flat = E._full_assembly_graph(sd, {}, program=nodes, base_dir=bdir)

        _check(f"purity parts {shape}",
               [ir.flat_name(p.id) for p in a.parts]
               == [n for n, _ in flat.assembly_parts])
        _check(f"purity part geo {shape}",
               [ir.geo_to_json(p.geo) for p in a.parts]
               == [ir.geo_to_json(g) for _, g in flat.assembly_parts])
        # p.owner is "the deepest joint that moves this part" — joint-space,
        # so it keeps `::` (A8/R7); only the part-side id flattens.
        _check(f"purity owner {shape}",
               {ir.flat_name(p.id): p.owner
                for p in a.parts if p.owner}
               == dict(flat.assembly_part_owner))

        def jrow(j):    # the fields projection may rename
            return (j["name"], j["kind"], j.get("part"), j.get("parent"),
                    j.get("dof") or None)
        # A8/R7: a joint's own identity (id/parent/dof) is joint-space and
        # keeps the canonical `::` spelling — only `part` (a PART reference)
        # goes through `flat_name`.
        _check(f"purity joints {shape}",
               [(j.id, j.kind, ir.flat_name(j.part), j.parent, j.dof)
                for j in a.joints]
               == [jrow(j) for j in flat.assembly_joints])

        # An edge's `child`/`parent` name a PART or a JOINT depending on
        # `kind` (evaluator.py::_project_assembly_graph); `part`/`host_part`
        # are always a part.
        _joint_child_kinds = {"joint-parent", "instance-joint-parent", "instance-root-joint"}
        _joint_parent_kinds = {"joint-parent", "instance-joint-parent", "part-owner"}

        def erow(e):
            child = e.child if e.kind in _joint_child_kinds else ir.flat_name(e.child)
            parent = e.parent if e.kind in _joint_parent_kinds else ir.flat_name(e.parent)
            return (e.kind, child, parent, ir.flat_name(e.part), ir.flat_name(e.host_part))
        _check(f"purity edges {shape}",
               [erow(e) for e in a.edges]
               == [(e.kind, e.child, e.parent, e.part, e.host_part)
                   for e in flat.assembly_edges])

        # The IR applies ONE transform the graph does not: `canonical_material_ids`
        # renumbers each `MaterialDef.mid` to `m0`, `m1`, … in first-appearance
        # order, because the token's MINTED spelling is evaluator-private and its
        # WIRE spelling is normative. Everything else must be the graph verbatim.
        _check(f"purity finishes {shape}",
               [ir.geo_to_json(E._ns_finish(f, ir.flat_name)) for f in a.finishes]
               == [ir.geo_to_json(f)
                   for f in ir.canonical_material_ids(flat.assembly_finishes, [ir.flat_name(p.id) for p in a.parts])])
        # an owner is a part, or an instance that stands for the parts whose id starts with it
        _check(f"finish targets {shape}",
               all(any(p.id == f.target[1] or p.id.startswith((f.target[1] + "::", f.target[1] + "__"))
                       for p in a.parts) for f in a.finishes if f.target[0] == "part"))


# --------------------------------------------------------------------------- #
#  4. referential completeness                                                 #
# --------------------------------------------------------------------------- #
def test_completeness():
    for fname, shape in FIXTURES:
        sd, nodes, bdir = _compile(fname, shape)
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=bdir)
        parts = {p.id for p in a.parts}
        joints = {j.id for j in a.joints}
        dofs = {j.dof for j in a.joints if j.dof}
        insts = {i.id for i in a.instances}
        every = parts | joints | dofs | insts

        bad = [p.id for p in a.parts
               if (p.owner and p.owner not in joints)
               or (p.instance and p.instance not in insts)]
        _check(f"completeness parts {shape}", not bad, str(bad[:3]))

        bad = [j.id for j in a.joints
               if (j.part and j.part not in parts)
               or (j.parent and j.parent not in joints)]
        _check(f"completeness joints {shape}", not bad, str(bad[:3]))

        bad = [i.id for i in a.instances
               if (i.parent_part and i.parent_part not in parts)
               or (i.parent_joint and i.parent_joint not in joints)]
        _check(f"completeness instances {shape}", not bad, str(bad[:3]))

        bad = [(e.kind, e.child) for e in a.edges
               if e.child not in every
               or (e.parent and e.parent not in every)]
        _check(f"completeness edges {shape}", not bad, str(bad[:3]))

        bad = [(p, js) for p, js in a.drivers.items()
               if any(j not in joints for j in js)]
        _check(f"completeness drivers {shape}", not bad, str(bad[:3]))


# --------------------------------------------------------------------------- #
#  5. stable ids under statement reordering                                    #
# --------------------------------------------------------------------------- #
_REORDER_A = """
gizmo = shape {
  param spin: angle in 0..tau = 0
  part base = cube((0.2, 0.2, 0.05)) |> move((0, 0, 0.025))
  part rotor = cyl(radius: 0.04, height: 0.08) |> move((0, 0, 0.05))
  part beacon = sphere(0.03) |> move((0.08, 0, 0.05))
  anchor mast = axis(segment((0, 0, 0.05), (0, 0, 0.13)))
  joint whirl = hinge rotor to:mast -> a = spin
  joint blink = hinge beacon to:mast -> b = spin * 2
}
"""
# same program, independent statements reordered
_REORDER_B = """
gizmo = shape {
  param spin: angle in 0..tau = 0
  part beacon = sphere(0.03) |> move((0.08, 0, 0.05))
  part rotor = cyl(radius: 0.04, height: 0.08) |> move((0, 0, 0.05))
  part base = cube((0.2, 0.2, 0.05)) |> move((0, 0, 0.025))
  anchor mast = axis(segment((0, 0, 0.05), (0, 0, 0.13)))
  joint blink = hinge beacon to:mast -> b = spin * 2
  joint whirl = hinge rotor to:mast -> a = spin
}
"""

_INLINE_MOUNT = """
rig = shape {
  part body = cube(1)
  part wheel = cyl(0.2, 0.1)
  anchor mast = axis(segment((0, 0, 0), (0, 0, 1)))
  joint pan = hinge body to:pivot((0, 0, 0.2), about: (0, 1, 0)) -> a: angle in 0..1 rest: 0
  let seat: Frame = frame(origin: (1, 2, 3), normal: (0, 0, 1), up: (0, 1, 0))
  joint tilt = hinge body on pan to:seat -> b: angle in 0..1 rest: 0
  let seat_alias: Frame = seat
  joint alias_tilt = hinge body on pan to:seat_alias -> g: angle in 0..1 rest: 0
  let rail: Path = polyline([(0, 0, 0), (0, 0, 1)])
  part b_slide = cube(0.2)
  joint slide = hinge b_slide to:(rail @ 0.25) -> c: angle in 0..1 rest: 0
  let rail_ref: Path = rail
  let rail_pose: Frame = rail_ref @ 0.75
  let rail_pose_alias: Frame = rail_pose
  part b_aslide = cube(0.2)
  joint alias_slide = hinge b_aslide to:rail_pose_alias -> h: angle in 0..1 rest: 0
  let face: Surface = planar(normal: (0, 0, 1)) on body
  part b_perch = cube(0.2)
  joint perch = hinge b_perch to:(face @ (0.4, 0.6)) -> d: angle in 0..1 rest: 0
  let face_ref: Surface = face
  let face_pose: Frame = face_ref @ (0.2, 0.8)
  let face_pose_alias: Frame = face_pose
  part b_aperch = cube(0.2)
  joint alias_perch = hinge b_aperch to:face_pose_alias -> i: angle in 0..1 rest: 0
  part b_spin = cube(0.2)
  joint spin = hinge b_spin to:(wheel @ axis) -> e: angle in 0..1 rest: 0
  let wheel_ref: Solid = wheel
  let wheel_axis: Frame = wheel_ref @ axis
  part b_aspin = cube(0.2)
  joint alias_spin = hinge b_aspin to:wheel_axis -> f: angle in 0..1 rest: 0
  let mast_alias: Path = mast
  part b_mast = cube(0.2)
  joint mast_spin = hinge b_mast to:mast_alias -> j: angle in 0..1 rest: 0
  part b_axd = cube(0.2)
  joint axis_direct = hinge b_axd to:axis(segment((0, 0, 0.3), (0, 0, 0.5))) -> k: angle in 0..1 rest: 0
  let raw_axis = axis(segment((0, 0, 0.6), (0, 0, 0.8)))
  part b_axa = cube(0.2)
  joint axis_alias = hinge b_axa to:raw_axis -> l: angle in 0..1 rest: 0
  part b_null = cube(0.2)
  joint axis_computed_null = hinge b_null to:(rail @ (0.1 + 0.1)) -> m: angle in 0..1 rest: 0
}
"""

_INLINE_PART_PLACEMENT = """
rig = shape {
  part body = cube(1)
  anchor mast = point((0, 0, 1))
  let mast_alias: Point = mast
  let seat: Frame = frame(origin: (1, 2, 3), normal: (0, 0, 1), up: (0, 1, 0))
  let seat_alias: Frame = seat
  let off = (4, 5, 6)
  let rail: Path = polyline([(0, 0, 0), (0, 0, 1)])
  let rail_pose: Frame = rail @ 0.25
  let rail_pose_alias: Frame = rail_pose
  let face: Surface = planar(normal: (0, 0, 1)) on body
  let face_pose: Frame = face @ (0.2, 0.8)
  let face_pose_alias: Frame = face_pose
  part cap_anchor = sphere(0.2) |> move(mast_alias)
  part cap_frame = sphere(0.2) |> move(seat_alias)
  part cap_vec = sphere(0.2) |> move(off)
  part cap_path = sphere(0.2) |> move(rail_pose_alias)
  part cap_surface = sphere(0.2) |> move(face_pose_alias)
}
"""

_INLINE_PART_ROTATION = """
rig = shape {
  let tilt = 0.3
  let tilt_alias = tilt
  let yaw = -0.4
  let yaw_alias = yaw
  part cap = cube(1) |> rotx(tilt_alias) |> roty(yaw_alias) |> rotz(0.2)
}
"""

_INLINE_PART_SCALE = """
rig = shape {
  let s = 1.2
  let s_alias = s
  let dims = (1, 2, 3)
  let dims_alias = dims
  part cap_scalar = cube(1) |> scale(s_alias)
  part cap_vec = cube(1) |> scale(dims_alias)
  part cap_inline = cube(1) |> scale((1, 1, 1))
}
"""

_INLINE_PART_ALIAS_TRANSFORMS = """
rig = shape {
  let tilt = 0.3
  let s = 1.2
  let off = (1, 2, 3)
  let core: Solid = cube(1) |> rotx(tilt) |> scale(s) |> move(off)
  let core_alias: Solid = core
  part cap = core_alias
}
"""

_INLINE_PART_COMPONENT_TRANSFORMS = """
rig = shape {
  let x = 1
  let y = 2
  let z = 3
  let off = (x, y, z)
  let sx = 1
  let sy = 2
  let sz = 3
  let dims = (sx, sy, sz)
  part cap = cube(1) |> move(off) |> scale(dims)
}
"""

_INLINE_PART_FRAME_COMPONENT_PLACEMENT = """
rig = shape {
  let ox = 1
  let oy = 2
  let oz = 3
  let nx = 0
  let ny = 0
  let nz = 1
  let ux = 0
  let uy = 1
  let uz = 0
  let off = (ox, oy, oz)
  let normal = (nx, ny, nz)
  let upv = (ux, uy, uz)
  let seat: Frame = frame(origin: off, normal: normal, up: upv)
  part cap = cube(1) |> move(seat)
}
"""

_INLINE_ANCHOR_COMPONENTS = """
rig = shape {
  let px = 1
  let py = 2
  let pz = 3
  let p = (px, py, pz)
  anchor pointy = point(p)
  let ox = 4
  let oy = 5
  let oz = 6
  let nx = 0
  let ny = 0
  let nz = 1
  let ux = 0
  let uy = 1
  let uz = 0
  let off = (ox, oy, oz)
  let normal = (nx, ny, nz)
  let upv = (ux, uy, uz)
  anchor framey = frame(origin: off, normal: normal, up: upv)
  let ax0 = 0
  let ay0 = 0
  let az0 = 0
  let ax1 = 0
  let ay1 = 0
  let az1 = 1
  let a0 = (ax0, ay0, az0)
  let a1 = (ax1, ay1, az1)
  anchor mast = axis(segment(a0, a1))
}
"""

_INLINE_MOUNT_COMPONENTS = """
rig = shape {
  part body = cube(1)
  let ox = 1
  let oy = 2
  let oz = 3
  let nx = 0
  let ny = 0
  let nz = 1
  let ux = 0
  let uy = 1
  let uz = 0
  let off = (ox, oy, oz)
  let normal = (nx, ny, nz)
  let upv = (ux, uy, uz)
  let seat: Frame = frame(origin: off, normal: normal, up: upv)
  joint tilt = hinge body to:seat -> a: angle in 0..1 rest: 0
  let px = 4
  let py = 5
  let pz = 6
  let ax = 0
  let ay = 1
  let az = 0
  let pivot_pos = (px, py, pz)
  let pivot_axis = (ax, ay, az)
  let pin: Frame = pivot(pivot_pos, about: pivot_axis)
  part body_pan = cube(0.2)
  joint pan = hinge body_pan to:pin -> b: angle in 0..1 rest: 0
}
"""

_INLINE_LOCAL_INSTANCE_PROVENANCE = """
inner = shape {
  let inner_s = 1.5
  let inner_off = (1, 2, 3)
  let inner_px = 4
  let inner_py = 5
  let inner_pz = 6
  let inner_point = (inner_px, inner_py, inner_pz)
  anchor tip_point = point(inner_point)
  part tip = cube(1) |> move(inner_off) |> scale(inner_s)
  joint pan = hinge tip to:pivot((0, 0, 0), about: (0, 1, 0)) -> a: angle in 0..1 rest: 0
}

rig = shape {
  part arm = inner
}
"""

_IMPORTED_INSTANCE_LIB = """
inner = shape {
  let inner_s = 1.5
  let inner_px = 4
  let inner_py = 5
  let inner_pz = 6
  let inner_point = (inner_px, inner_py, inner_pz)
  anchor tip_point = point(inner_point)
  part tip = cube(1) |> scale(inner_s)
}
"""

_IMPORTED_INSTANCE_MAIN = """
import "./lib.aitna" as lib

rig = shape {
  part arm = lib.inner
}
"""


def test_stable_ids():
    ids = []
    for src in (_REORDER_A, _REORDER_B):
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=HERE)
        ids.append(({p.id for p in a.parts}, {j.id for j in a.joints},
                    {(e.kind, e.child, e.parent) for e in a.edges}))
    _check("stable part ids under reorder", ids[0][0] == ids[1][0], str(ids))
    _check("stable joint ids under reorder", ids[0][1] == ids[1][1])
    _check("stable edges under reorder", ids[0][2] == ids[1][2])


# --------------------------------------------------------------------------- #
#  6. source provenance                                                        #
# --------------------------------------------------------------------------- #
def test_source_refs():
    for fname, shape in FIXTURES:
        sd, nodes, bdir = _compile(fname, shape)
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=bdir, source=fname)

        bad = [p.id for p in a.parts if p.source_ref is None]
        _check(f"source refs parts {shape}", not bad, str(bad[:3]))

        bad = [an.id for an in a.anchors if an.source_ref is None]
        _check(f"source refs anchors {shape}", not bad, str(bad[:3]))

        bad = [j.id for j in a.joints if j.source_ref is None]
        _check(f"source refs joints {shape}", not bad, str(bad[:3]))

        for p in a.parts[:3]:
            _check(f"source ref path part {shape}:{p.id}",
                   isinstance(p.source_ref.path, str) and p.source_ref.path.endswith(".aitna"),
                   repr(p.source_ref))
            _check(f"source ref span part {shape}:{p.id}",
                   (p.source_ref.end_line, p.source_ref.end_col)
                   >= (p.source_ref.line, p.source_ref.col))
        for an in a.anchors[:3]:
            _check(f"source ref path anchor {shape}:{an.id}",
                   isinstance(an.source_ref.path, str) and an.source_ref.path.endswith(".aitna"),
                   repr(an.source_ref))
            _check(f"source ref span anchor {shape}:{an.id}",
                   (an.source_ref.end_line, an.source_ref.end_col)
                   >= (an.source_ref.line, an.source_ref.col))
        for j in a.joints[:3]:
            _check(f"source ref path joint {shape}:{j.id}",
                   isinstance(j.source_ref.path, str) and j.source_ref.path.endswith(".aitna"),
                   repr(j.source_ref))
            _check(f"source ref span joint {shape}:{j.id}",
                   (j.source_ref.end_line, j.source_ref.end_col)
                   >= (j.source_ref.line, j.source_ref.col))
        mounted = next((j for j in a.joints if j.mount and j.mount_source_ref), None)
        if mounted is not None:
            _check(f"joint mount ref present {shape}:{mounted.id}",
                   mounted.mount_source_ref.path is not None
                   and (mounted.mount_source_ref.end_line, mounted.mount_source_ref.end_col)
                   >= (mounted.mount_source_ref.line, mounted.mount_source_ref.col))

        roots = {i.id: i for i in a.instances}
        inst_part = next((p for p in a.parts if "::" in p.id and p.source_ref), None)
        if inst_part is not None:
            root = ir.id_path(inst_part.id)[0]
            iref = roots[root].source_ref if root in roots else None
            _check(f"source refs instanced part has path {shape}",
                   inst_part.source_ref.path is not None, repr(inst_part.source_ref))
            _check(f"source refs instanced part source kind {shape}",
                   inst_part.source_ref.kind in ("part", "let"), repr(inst_part.source_ref))
            if iref is not None and inst_part.source_ref.path == iref.path:
                _check(f"source refs instanced part host fallback {shape}",
                       inst_part.source_ref.line == iref.line
                       and inst_part.source_ref.col == iref.col)

        inst_joint = next((j for j in a.joints if "::" in j.id and j.source_ref), None)
        if inst_joint is not None:
            root = ir.id_path(inst_joint.id)[0]
            iref = roots[root].source_ref if root in roots else None
            _check(f"source refs instanced joint has path {shape}",
                   inst_joint.source_ref.path is not None, repr(inst_joint.source_ref))
            _check(f"source refs instanced joint source kind {shape}",
                   inst_joint.source_ref.kind in ("joint", "part"), repr(inst_joint.source_ref))
            if iref is not None and inst_joint.source_ref.path == iref.path:
                _check(f"source refs instanced joint host fallback {shape}",
                       inst_joint.source_ref.line == iref.line
                       and inst_joint.source_ref.col == iref.col)


def test_mount_source_refs():
    nodes = parse(_INLINE_MOUNT)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    pan = next(j for j in a.joints if j.id == "pan")
    tilt = next(j for j in a.joints if j.id == "tilt")
    alias_tilt = next(j for j in a.joints if j.id == "alias_tilt")
    slide = next(j for j in a.joints if j.id == "slide")
    alias_slide = next(j for j in a.joints if j.id == "alias_slide")
    perch = next(j for j in a.joints if j.id == "perch")
    alias_perch = next(j for j in a.joints if j.id == "alias_perch")
    spin = next(j for j in a.joints if j.id == "spin")
    alias_spin = next(j for j in a.joints if j.id == "alias_spin")
    mast_spin = next(j for j in a.joints if j.id == "mast_spin")
    _check("inline pivot mount kind", pan.mount_kind == "pivot", pan.mount_kind)
    _check("inline pivot mount source ref", pan.mount_source_ref is not None
           and pan.mount_source_ref.kind == "joint")
    _check("let frame mount kind", tilt.mount_kind == "frame", tilt.mount_kind)
    _check("let frame mount source ref", tilt.mount_source_ref is not None
           and tilt.mount_source_ref.kind == "let"
           and tilt.mount_source_ref.name == "seat")
    _check("aliased frame mount kind", alias_tilt.mount_kind == "frame", alias_tilt.mount_kind)
    _check("aliased frame mount source ref", alias_tilt.mount_source_ref is not None
           and alias_tilt.mount_source_ref.kind == "let"
           and alias_tilt.mount_source_ref.name == "seat")
    _check("path sample mount kind", slide.mount_kind == "path-sample", slide.mount_kind)
    _check("path sample mount value", slide.mount_value == 0.25, repr(slide.mount_value))
    _check("path sample mount basis", slide.mount_basis_u is not None, repr(slide.mount_basis_u))
    _check("aliased path sample mount kind",
           alias_slide.mount_kind == "path-sample", alias_slide.mount_kind)
    _check("aliased path sample source ref", alias_slide.mount_source_ref is not None
           and alias_slide.mount_source_ref.kind == "let"
           and alias_slide.mount_source_ref.name == "rail_pose")
    _check("surface sample mount kind", perch.mount_kind == "surface-sample", perch.mount_kind)
    _check("surface sample mount value", perch.mount_value == (0.4, 0.6), repr(perch.mount_value))
    _check("surface sample mount basis u", perch.mount_basis_u is not None, repr(perch.mount_basis_u))
    _check("surface sample mount basis v", perch.mount_basis_v is not None, repr(perch.mount_basis_v))
    _check("aliased surface sample mount kind",
           alias_perch.mount_kind == "surface-sample", alias_perch.mount_kind)
    _check("aliased surface sample source ref", alias_perch.mount_source_ref is not None
           and alias_perch.mount_source_ref.kind == "let"
           and alias_perch.mount_source_ref.name == "face_pose")
    _check("derived axis mount kind", spin.mount_kind == "derived-axis", spin.mount_kind)
    _check("derived axis mount source ref", spin.mount_source_ref is not None
           and spin.mount_source_ref.kind == "part"
           and spin.mount_source_ref.name == "wheel")
    _check("aliased derived axis mount kind", alias_spin.mount_kind == "derived-axis",
           alias_spin.mount_kind)
    _check("aliased derived axis mount source ref", alias_spin.mount_source_ref is not None
           and alias_spin.mount_source_ref.kind == "part"
           and alias_spin.mount_source_ref.name == "wheel")
    _check("aliased anchor mount kind", mast_spin.mount_kind == "anchor", mast_spin.mount_kind)
    _check("aliased anchor mount name", mast_spin.mount == "mast", repr(mast_spin.mount))
    _check("aliased anchor mount source ref", mast_spin.mount_source_ref is not None
           and mast_spin.mount_source_ref.kind == "anchor"
           and mast_spin.mount_source_ref.name == "mast")
    _check("mount source refs decode as SourceRef", isinstance(
        next(j for j in a2.joints if j.id == "alias_spin").mount_source_ref, ir.SourceRef))

    axis_direct = next(j for j in a.joints if j.id == "axis_direct")
    axis_alias = next(j for j in a.joints if j.id == "axis_alias")
    axis_computed_null = next(j for j in a.joints if j.id == "axis_computed_null")
    _check("direct axis call mount kind", axis_direct.mount_kind == "axis", axis_direct.mount_kind)
    _check("direct axis call mount source ref", axis_direct.mount_source_ref is not None
           and axis_direct.mount_source_ref.kind == "joint")
    _check("aliased axis call mount kind", axis_alias.mount_kind == "axis", axis_alias.mount_kind)
    _check("aliased axis call mount source ref", axis_alias.mount_source_ref is not None
           and axis_alias.mount_source_ref.kind == "let"
           and axis_alias.mount_source_ref.name == "raw_axis")
    # A genuinely COMPUTED sample coordinate (`0.1 + 0.1`, not a literal) has no
    # source-level mount name — `mount_kind` stays null by design, not by gap.
    _check("computed sample coordinate stays mount_kind null",
           axis_computed_null.mount_kind is None, axis_computed_null.mount_kind)


# `_INLINE_MOUNT` above is pre-freeze-dialect source (`cube 1`, bare-juxtaposition
# calls) fed through the POST-freeze parser — already a parse error on `main`,
# independent of this change (RESEARCH.md: "`_INLINE_MOUNT` predates the postfreeze
# grammar migration and no longer parses"). `test_mount_source_refs` never actually
# runs today: `test_stable_ids`, three tests earlier in `main()`'s list, throws
# first. This fixture is deliberately POST-freeze-valid so the port case is
# actually exercised.
_INLINE_PORT_MOUNT = """
gauge_unit = shape {
  part face = cube(1)
  anchor back = axis(segment((0, 0, 0), (0, 0, 1)))
}

rig = shape {
  part body = cube(1)
  part gauge = gauge_unit
  joint port_direct = hinge body to:gauge.back -> n: angle in 0..1 rest:0
  let gauge_back_alias = gauge.back
  joint port_alias = hinge body to:gauge_back_alias -> o: angle in 0..1 rest:0
}
"""


def test_face_named_port_mount():
    nodes = parse(_INLINE_PORT_MOUNT)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    port_direct = next(j for j in a.joints if j.id == "port_direct")
    port_alias = next(j for j in a.joints if j.id == "port_alias")
    _check("direct face-named port mount kind", port_direct.mount_kind == "port",
           port_direct.mount_kind)
    _check("direct face-named port mount name", port_direct.mount == "gauge.back",
           repr(port_direct.mount))
    _check("direct face-named port mount source ref", port_direct.mount_source_ref is not None
           and port_direct.mount_source_ref.kind == "joint"
           and port_direct.mount_source_ref.name == "port_direct")
    _check("aliased face-named port mount kind", port_alias.mount_kind == "port",
           port_alias.mount_kind)
    _check("aliased face-named port mount name", port_alias.mount == "gauge.back",
           repr(port_alias.mount))
    _check("aliased face-named port mount source ref", port_alias.mount_source_ref is not None
           and port_alias.mount_source_ref.kind == "joint"
           and port_alias.mount_source_ref.name == "port_alias")
    _check("port mount source ref decodes as SourceRef", isinstance(
        next(j for j in a2.joints if j.id == "port_direct").mount_source_ref, ir.SourceRef))


_INLINE_MIRROR_CYCLE = """
plain = shape {
  part body = box((0,0,0),(0.2,0.2,0.2))
}

horned = shape {
  part body = box((0,0,0),(0.2,0.2,0.2))
  part horn = cyl(0.02, 0.3)
}

rig = shape {
  part pair = mirror(axis:x) of [plain, horned]
}
"""


def test_mirror_of_a_list_cycles_the_part_per_side():
    """`mirror … of [a, b]` — the instance ordinal spelled positionally. Copy 0 is
    the original and takes `a`; copy 1 is the reflection and takes `b`, so the two
    sides can be DIFFERENT parts. `finish X with:[m0, m1]` varies only the material
    and the `i` binder varies only the arguments, so this tier is the only one that
    answers "one side carries an antenna". The Rust instance path already cycled
    this list (`compile::combinator_of`); the reference raised an IndexError and the
    part was SKIPPED (AUTHORING_ISSUES AF-18)."""
    nodes = parse(_INLINE_MIRROR_CYCLE)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna", strict=True)
    ids = [p.id for p in a.parts]
    _check("mirror cycle side 0 takes the FIRST entry", "pair::0__body" in ids, ids)
    _check("mirror cycle side 1 takes the SECOND entry", "pair::1__body" in ids, ids)
    _check("mirror cycle side 1 carries the second entry's OWN part",
           "pair::1__horn" in ids, ids)
    _check("mirror cycle side 0 does NOT carry it", "pair::0__horn" not in ids, ids)


_INLINE_PLACE_MARK = """
foot = shape {
  part pad = box((0,0,0),(0.2,0.2,0.1))
}

rig = shape {
  part row = linear(count: 3, offset: (1,0,0)) of { box((0,0,0),(0.2,0.2,0.2)) }
  part inst = foot() |> move((0,2,0))
  part modelled = box((0,0,0),(0.2,0.2,0.2)) |> move((0,4,0))
}
"""


def _xf_marks(node, acc):
    """Collect `(place key present, place value)` for every Xf node of a wire tree."""
    if isinstance(node, dict):
        if node.get("$") == "Xf":
            acc.append(node.get("place", "absent"))
        for v in node.values():
            _xf_marks(v, acc)
    elif isinstance(node, list):
        for v in node:
            _xf_marks(v, acc)
    return acc


def test_placement_mark_on_xf():
    """R18: a placement `Xf` (a stamper copy, an instance pose) carries
    `"place": true` on the wire; a modelling pipe carries no mark."""
    nodes = parse(_INLINE_PLACE_MARK)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")

    def wire():
        a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna", strict=True)
        return {p.id: ir.geo_to_json(p.geo) for p in a.parts}

    on = wire()
    by_stem = lambda w, stem: [g for k, g in w.items() if stem in k]
    row = _xf_marks(by_stem(on, "row"), [])
    inst = _xf_marks(by_stem(on, "inst"), [])
    modelled = _xf_marks(by_stem(on, "modelled"), [])
    _check("stamper copies carry place:true", row and all(m is True for m in row), row)
    _check("an instance pose carries place:true", inst and True in inst, inst)
    _check("a modelling pipe carries no mark", modelled == ["absent"], modelled)
    _check("no wire writes place:false", '"place": false' not in json.dumps(on), "")


def test_part_placement_refs():
    nodes = parse(_INLINE_PART_PLACEMENT)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    by_id = {p.id: p for p in a.parts}
    _check("part anchor placement kind", by_id["cap_anchor"].placement_kind == "anchor",
           by_id["cap_anchor"].placement_kind)
    _check("part anchor placement target", by_id["cap_anchor"].placement_target == "mast",
           repr(by_id["cap_anchor"].placement_target))
    _check("part anchor placement ref", by_id["cap_anchor"].placement_source_ref is not None
           and by_id["cap_anchor"].placement_source_ref.kind == "anchor"
           and by_id["cap_anchor"].placement_source_ref.name == "mast")
    _check("part frame placement kind", by_id["cap_frame"].placement_kind == "frame",
           by_id["cap_frame"].placement_kind)
    _check("part frame placement ref", by_id["cap_frame"].placement_source_ref is not None
           and by_id["cap_frame"].placement_source_ref.kind == "let"
           and by_id["cap_frame"].placement_source_ref.name == "seat")
    _check("part vec placement kind", by_id["cap_vec"].placement_kind == "vec",
           by_id["cap_vec"].placement_kind)
    _check("part vec placement ref", by_id["cap_vec"].placement_source_ref is not None
           and by_id["cap_vec"].placement_source_ref.kind == "let"
           and by_id["cap_vec"].placement_source_ref.name == "off")
    _check("part path placement kind", by_id["cap_path"].placement_kind == "path-sample",
           by_id["cap_path"].placement_kind)
    _check("part path placement value", by_id["cap_path"].placement_value == 0.25,
           repr(by_id["cap_path"].placement_value))
    _check("part path placement ref", by_id["cap_path"].placement_source_ref is not None
           and by_id["cap_path"].placement_source_ref.kind == "let"
           and by_id["cap_path"].placement_source_ref.name == "rail_pose")
    _check("part surface placement kind", by_id["cap_surface"].placement_kind == "surface-sample",
           by_id["cap_surface"].placement_kind)
    _check("part surface placement value", by_id["cap_surface"].placement_value == (0.2, 0.8),
           repr(by_id["cap_surface"].placement_value))
    _check("part surface placement ref", by_id["cap_surface"].placement_source_ref is not None
           and by_id["cap_surface"].placement_source_ref.kind == "let"
           and by_id["cap_surface"].placement_source_ref.name == "face_pose")
    _check("part placement refs decode as SourceRef", isinstance(
        next(p for p in a2.parts if p.id == "cap_frame").placement_source_ref, ir.SourceRef))


def test_part_rotation_refs():
    nodes = parse(_INLINE_PART_ROTATION)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    cap = next(p for p in a.parts if p.id == "cap")
    _check("part rot x ref", cap.rotate_x_source_ref is not None
           and cap.rotate_x_source_ref.kind == "let"
           and cap.rotate_x_source_ref.name == "tilt")
    _check("part rot y ref", cap.rotate_y_source_ref is not None
           and cap.rotate_y_source_ref.kind == "let"
           and cap.rotate_y_source_ref.name == "yaw")
    _check("part rot z inline ref", cap.rotate_z_source_ref is not None
           and cap.rotate_z_source_ref.kind == "part"
           and cap.rotate_z_source_ref.name == "cap")
    _check("part rot refs decode as SourceRef", isinstance(
        next(p for p in a2.parts if p.id == "cap").rotate_x_source_ref, ir.SourceRef))


def test_part_scale_refs():
    nodes = parse(_INLINE_PART_SCALE)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    by_id = {p.id: p for p in a.parts}
    _check("part scalar scale kind", by_id["cap_scalar"].scale_kind == "scalar",
           repr(by_id["cap_scalar"].scale_kind))
    _check("part scalar scale ref", by_id["cap_scalar"].scale_source_ref is not None
           and by_id["cap_scalar"].scale_source_ref.kind == "let"
           and by_id["cap_scalar"].scale_source_ref.name == "s")
    _check("part vec scale kind", by_id["cap_vec"].scale_kind == "vec",
           repr(by_id["cap_vec"].scale_kind))
    _check("part vec scale ref", by_id["cap_vec"].scale_source_ref is not None
           and by_id["cap_vec"].scale_source_ref.kind == "let"
           and by_id["cap_vec"].scale_source_ref.name == "dims")
    _check("part inline scale ref", by_id["cap_inline"].scale_source_ref is not None
           and by_id["cap_inline"].scale_source_ref.kind == "part"
           and by_id["cap_inline"].scale_source_ref.name == "cap_inline")
    _check("part scale refs decode as SourceRef", isinstance(
        next(p for p in a2.parts if p.id == "cap_scalar").scale_source_ref, ir.SourceRef))


def test_part_alias_transform_refs():
    nodes = parse(_INLINE_PART_ALIAS_TRANSFORMS)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    cap = next(p for p in a.parts if p.id == "cap")
    _check("part alias placement kind", cap.placement_kind == "vec", repr(cap.placement_kind))
    _check("part alias placement ref", cap.placement_source_ref is not None
           and cap.placement_source_ref.kind == "let"
           and cap.placement_source_ref.name == "off")
    _check("part alias rot x ref", cap.rotate_x_source_ref is not None
           and cap.rotate_x_source_ref.kind == "let"
           and cap.rotate_x_source_ref.name == "tilt")
    _check("part alias scale kind", cap.scale_kind == "scalar", repr(cap.scale_kind))
    _check("part alias scale ref", cap.scale_source_ref is not None
           and cap.scale_source_ref.kind == "let"
           and cap.scale_source_ref.name == "s")


def test_part_component_transform_refs():
    nodes = parse(_INLINE_PART_COMPONENT_TRANSFORMS)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    cap = next(p for p in a.parts if p.id == "cap")
    _check("part component placement kind", cap.placement_kind == "vec", repr(cap.placement_kind))
    _check("part component placement ref absent", cap.placement_source_ref is None,
           repr(cap.placement_source_ref))
    _check("part component placement x ref", cap.placement_x_source_ref is not None
           and cap.placement_x_source_ref.kind == "let"
           and cap.placement_x_source_ref.name == "x")
    _check("part component placement y ref", cap.placement_y_source_ref is not None
           and cap.placement_y_source_ref.kind == "let"
           and cap.placement_y_source_ref.name == "y")
    _check("part component placement z ref", cap.placement_z_source_ref is not None
           and cap.placement_z_source_ref.kind == "let"
           and cap.placement_z_source_ref.name == "z")
    _check("part component scale kind", cap.scale_kind == "vec", repr(cap.scale_kind))
    _check("part component scale ref absent", cap.scale_source_ref is None,
           repr(cap.scale_source_ref))
    _check("part component scale x ref", cap.scale_x_source_ref is not None
           and cap.scale_x_source_ref.kind == "let"
           and cap.scale_x_source_ref.name == "sx")
    _check("part component scale y ref", cap.scale_y_source_ref is not None
           and cap.scale_y_source_ref.kind == "let"
           and cap.scale_y_source_ref.name == "sy")
    _check("part component scale z ref", cap.scale_z_source_ref is not None
           and cap.scale_z_source_ref.kind == "let"
           and cap.scale_z_source_ref.name == "sz")
    cap2 = next(p for p in a2.parts if p.id == "cap")
    _check("part component placement refs decode as SourceRef",
           isinstance(cap2.placement_x_source_ref, ir.SourceRef))
    _check("part component scale refs decode as SourceRef",
           isinstance(cap2.scale_x_source_ref, ir.SourceRef))


def test_part_frame_component_placement_refs():
    nodes = parse(_INLINE_PART_FRAME_COMPONENT_PLACEMENT)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    cap = next(p for p in a.parts if p.id == "cap")
    _check("part frame component placement kind", cap.placement_kind == "frame",
           repr(cap.placement_kind))
    _check("part frame component placement ref", cap.placement_source_ref is not None
           and cap.placement_source_ref.kind == "let"
           and cap.placement_source_ref.name == "seat")
    _check("part frame component origin x ref", cap.placement_origin_x_source_ref is not None
           and cap.placement_origin_x_source_ref.kind == "let"
           and cap.placement_origin_x_source_ref.name == "ox")
    _check("part frame component origin y ref", cap.placement_origin_y_source_ref is not None
           and cap.placement_origin_y_source_ref.kind == "let"
           and cap.placement_origin_y_source_ref.name == "oy")
    _check("part frame component origin z ref", cap.placement_origin_z_source_ref is not None
           and cap.placement_origin_z_source_ref.kind == "let"
           and cap.placement_origin_z_source_ref.name == "oz")
    _check("part frame component normal z ref", cap.placement_normal_z_source_ref is not None
           and cap.placement_normal_z_source_ref.kind == "let"
           and cap.placement_normal_z_source_ref.name == "nz")
    _check("part frame component up y ref", cap.placement_up_y_source_ref is not None
           and cap.placement_up_y_source_ref.kind == "let"
           and cap.placement_up_y_source_ref.name == "uy")
    cap2 = next(p for p in a2.parts if p.id == "cap")
    _check("part frame component origin refs decode as SourceRef",
           isinstance(cap2.placement_origin_x_source_ref, ir.SourceRef))
    _check("part frame component normal refs decode as SourceRef",
           isinstance(cap2.placement_normal_x_source_ref, ir.SourceRef))
    _check("part frame component up refs decode as SourceRef",
           isinstance(cap2.placement_up_x_source_ref, ir.SourceRef))


def test_anchor_component_refs():
    nodes = parse(_INLINE_ANCHOR_COMPONENTS)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    by_id = {an.id: an for an in a.anchors}
    _check("anchor point origin x ref", by_id["pointy"].origin_x_source_ref is not None
           and by_id["pointy"].origin_x_source_ref.name == "px")
    _check("anchor frame normal z ref", by_id["framey"].axis_z_source_ref is not None
           and by_id["framey"].axis_z_source_ref.name == "nz")
    _check("anchor frame up y ref", by_id["framey"].up_y_source_ref is not None
           and by_id["framey"].up_y_source_ref.name == "uy")
    _check("anchor axis start z ref", by_id["mast"].axis_start_z_source_ref is not None
           and by_id["mast"].axis_start_z_source_ref.name == "az0")
    _check("anchor axis end z ref", by_id["mast"].axis_end_z_source_ref is not None
           and by_id["mast"].axis_end_z_source_ref.name == "az1")
    by_id2 = {an.id: an for an in a2.anchors}
    _check("anchor origin refs decode as SourceRef",
           isinstance(by_id2["pointy"].origin_x_source_ref, ir.SourceRef))
    _check("anchor axis endpoint refs decode as SourceRef",
           isinstance(by_id2["mast"].axis_end_x_source_ref, ir.SourceRef))


def test_mount_component_refs():
    nodes = parse(_INLINE_MOUNT_COMPONENTS)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    a2 = ir.asset_from_json(json.loads(json.dumps(ir.asset_to_json(a))))
    by_id = {j.id: j for j in a.joints}
    _check("mount frame origin x ref", by_id["tilt"].mount_origin_x_source_ref is not None
           and by_id["tilt"].mount_origin_x_source_ref.name == "ox")
    _check("mount frame normal z ref", by_id["tilt"].mount_normal_z_source_ref is not None
           and by_id["tilt"].mount_normal_z_source_ref.name == "nz")
    _check("mount frame up y ref", by_id["tilt"].mount_up_y_source_ref is not None
           and by_id["tilt"].mount_up_y_source_ref.name == "uy")
    _check("mount pivot origin z ref", by_id["pan"].mount_origin_z_source_ref is not None
           and by_id["pan"].mount_origin_z_source_ref.name == "pz")
    _check("mount pivot axis y ref", by_id["pan"].mount_axis_y_source_ref is not None
           and by_id["pan"].mount_axis_y_source_ref.name == "ay")
    by_id2 = {j.id: j for j in a2.joints}
    _check("mount component refs decode as SourceRef",
           isinstance(by_id2["tilt"].mount_normal_x_source_ref, ir.SourceRef))


_INLINE_STAMPED_ATTACH_PROVENANCE = """
leg = shape {
  part hip = cube(0.2)
  part shin = box((-0.03, -0.03, -0.4), (0.03, 0.03, 0))
  surface base = planar(normal: (0, 0, -1)) on hip
  attach shin to:(base @ (0.5, 0.5))
}

robot = shape {
  part body = cube(1)
  part legs = mirror(axis: x) of { leg }
}
"""


def test_stamped_attach_member_provenance():
    # A stamped (mirror) sub-shape carries its OWN internal attach seat per copy:
    # each namespaced shin must point at its OWN namespaced hip, not lose the
    # relation (the prereq-2b provenance carry). Both mirror copies get their seat.
    nodes = parse(_INLINE_STAMPED_ATTACH_PROVENANCE)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "robot")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    by_id = {p.id: p for p in a.parts}
    for copy in (0, 1):
        shin = by_id.get(f"legs::{copy}__shin")
        _check(f"stamped copy {copy} shin exists", shin is not None,
               sorted(by_id))
        _check(f"stamped copy {copy} shin keeps its seat to its own hip",
               shin is not None and shin.attach_parent == f"legs::{copy}__hip",
               shin.attach_parent if shin else None)
    # a top-level part with no attach stays parentless (no false provenance).
    body = by_id.get("body")
    _check("unattached top-level part has no attach_parent",
           body is not None and body.attach_parent is None,
           body.attach_parent if body else None)


_INLINE_DISTRIBUTED_ROOT_SEAT = """
leg = shape {
  anchor hip = frame(origin: (0, 0, 0.2), normal: (0, 0, 1), up: (0, 1, 0))
  part shin = cyl(radius: 0.03, height: 0.35) |> move((0.3, 0, -0.175))
  joint bend = hinge shin to:axis(segment((0.25, 0, 0), (0.35, 0, 0))) -> a: angle in -1..1 rest: 0
}

critter = shape {
  part body = cube((0.8, 0.4, 0.2))
  part legs = mirror(axis: x) of { leg }
  attach legs to:((planar(normal: (0, 0, -1)) on body) @ (0.5, 0.5)) by:leg.hip
}
"""


def test_distributed_attach_root_seat_provenance():
    # A distributed attach (§5.3) bakes the seat per copy; each copy's ROOT part —
    # here `shin`, moved by a joint with no internal seat to a sibling — must record
    # attach_parent = the HOST part `body`, so the flat IR shows every leg copy riding
    # the body directly (not just the instance carrying the seat).
    nodes = parse(_INLINE_DISTRIBUTED_ROOT_SEAT)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "critter")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    by_id = {p.id: p for p in a.parts}
    for copy in (0, 1):
        shin = by_id.get(f"legs::{copy}__shin")
        _check(f"distributed copy {copy} shin exists", shin is not None, sorted(by_id))
        _check(f"distributed copy {copy} root part seats to the host body",
               shin is not None and shin.attach_parent == "body",
               shin.attach_parent if shin else None)
    body = by_id.get("body")
    _check("host body itself stays parentless",
           body is not None and body.attach_parent is None,
           body.attach_parent if body else None)


def test_local_instance_member_provenance():
    nodes = parse(_INLINE_LOCAL_INSTANCE_PROVENANCE)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    tip = next(p for p in a.parts if p.id == "arm::tip")
    tip_point = next(an for an in a.anchors if an.id == "arm::tip_point")
    pan = next(j for j in a.joints if j.id == "arm::pan")
    _check("local instance part source ref", tip.source_ref is not None
           and tip.source_ref.kind == "part"
           and tip.source_ref.name == "tip")
    _check("local instance anchor source ref", tip_point.source_ref is not None
           and tip_point.source_ref.kind == "anchor"
           and tip_point.source_ref.name == "tip_point")
    _check("local instance anchor origin x source ref", tip_point.origin_x_source_ref is not None
           and tip_point.origin_x_source_ref.kind == "let"
           and tip_point.origin_x_source_ref.name == "inner_px")
    _check("local instance part placement source ref", tip.placement_source_ref is not None
           and tip.placement_source_ref.kind == "let"
           and tip.placement_source_ref.name == "inner_off")
    _check("local instance part scale source ref", tip.scale_source_ref is not None
           and tip.scale_source_ref.kind == "let"
           and tip.scale_source_ref.name == "inner_s")
    _check("local instance joint source ref", pan.source_ref is not None
           and pan.source_ref.kind == "joint"
           and pan.source_ref.name == "pan")
    _check("local instance mount source ref", pan.mount_source_ref is not None
           and pan.mount_source_ref.kind == "joint"
           and pan.mount_source_ref.name == "pan")


def test_imported_instance_member_provenance():
    with tempfile.TemporaryDirectory() as tmp:
        lib_path = os.path.join(tmp, "lib.aitna")
        main_path = os.path.join(tmp, "rig.aitna")
        with open(lib_path, "w") as fh:
            fh.write(_IMPORTED_INSTANCE_LIB)
        with open(main_path, "w") as fh:
            fh.write(_IMPORTED_INSTANCE_MAIN)
        nodes = parse(open(main_path).read())
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=tmp,
                          source=main_path, source_root=tmp)
    tip = next(p for p in a.parts if p.id == "arm::tip")
    tip_point = next(an for an in a.anchors if an.id == "arm::tip_point")
    _check("imported instance part source ref", tip.source_ref is not None
           and tip.source_ref.kind == "part"
           and tip.source_ref.name == "tip")
    _check("imported instance anchor source ref", tip_point.source_ref is not None
           and tip_point.source_ref.kind == "anchor"
           and tip_point.source_ref.name == "tip_point")
    _check("imported instance anchor source path", tip_point.source_ref is not None
           and tip_point.source_ref.path == "lib.aitna", repr(tip_point.source_ref))
    _check("imported instance part source path", tip.source_ref is not None
           and tip.source_ref.path == "lib.aitna", repr(tip.source_ref))
    _check("imported instance scale source ref", tip.scale_source_ref is not None
           and tip.scale_source_ref.kind == "let"
           and tip.scale_source_ref.name == "inner_s")
    _check("imported instance scale source path", tip.scale_source_ref is not None
           and tip.scale_source_ref.path == "lib.aitna", repr(tip.scale_source_ref))


def test_rewrite_scalar_component_literals():
    src = _INLINE_PART_COMPONENT_TRANSFORMS
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    cap = next(p for p in a.parts if p.id == "cap")
    moved, moved_vals = service.rewrite_scalar_components_literal(src, {
        "x": _ref_dict(cap.placement_x_source_ref),
        "y": _ref_dict(cap.placement_y_source_ref),
        "z": _ref_dict(cap.placement_z_source_ref),
    }, {"x": 0.5, "y": -1.0, "z": 2.0}, "add")
    _check("rewrite scalar components add values",
           moved_vals == {"x": 1.5, "y": 1.0, "z": 5.0}, repr(moved_vals))
    _check("rewrite scalar components add source",
           "let x = 1.5" in moved and "let y = 1" in moved and "let z = 5" in moved, moved)
    scaled, scaled_vals = service.rewrite_scalar_components_literal(src, {
        "x": _ref_dict(cap.scale_x_source_ref),
        "y": _ref_dict(cap.scale_y_source_ref),
        "z": _ref_dict(cap.scale_z_source_ref),
    }, {"x": 2.0, "y": 0.5, "z": 4.0}, "mul")
    _check("rewrite scalar components mul values",
           scaled_vals == {"x": 2.0, "y": 1.0, "z": 12.0}, repr(scaled_vals))
    _check("rewrite scalar components mul source",
           "let sx = 2" in scaled and "let sy = 1" in scaled and "let sz = 12" in scaled, scaled)


def test_rewrite_frame_component_orientation_literals():
    src = _INLINE_PART_FRAME_COMPONENT_PLACEMENT
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    cap = next(p for p in a.parts if p.id == "cap")
    q = {"x": 0.70710678, "y": 0.0, "z": 0.0, "w": 0.70710678}
    rotated, vals = service.rewrite_frame_orientation_components(src, {
        "x": _ref_dict(cap.placement_normal_x_source_ref),
        "y": _ref_dict(cap.placement_normal_y_source_ref),
        "z": _ref_dict(cap.placement_normal_z_source_ref),
    }, {
        "x": _ref_dict(cap.placement_up_x_source_ref),
        "y": _ref_dict(cap.placement_up_y_source_ref),
        "z": _ref_dict(cap.placement_up_z_source_ref),
    }, q)
    _check("rewrite frame component normal",
           _vec_close(vals["normal"], (0.0, -1.0, 0.0)), repr(vals["normal"]))
    _check("rewrite frame component up",
           _vec_close(vals["up"], (0.0, 0.0, 1.0)), repr(vals["up"]))
    _check("rewrite frame component source",
           "let ny = -1" in rotated and "let nz = 0" in rotated and "let uy = 0" in rotated
           and "let uz = 1" in rotated, rotated)


def test_rewrite_axis_segment_component_literals():
    src = _INLINE_ANCHOR_COMPONENTS
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    mast = next(an for an in a.anchors if an.id == "mast")
    moved, vals = service.rewrite_axis_segment_components_move(src, {
        "x": _ref_dict(mast.axis_start_x_source_ref),
        "y": _ref_dict(mast.axis_start_y_source_ref),
        "z": _ref_dict(mast.axis_start_z_source_ref),
    }, {
        "x": _ref_dict(mast.axis_end_x_source_ref),
        "y": _ref_dict(mast.axis_end_y_source_ref),
        "z": _ref_dict(mast.axis_end_z_source_ref),
    }, {"x": 1.0, "y": 2.0, "z": 3.0})
    _check("rewrite axis segment move start", vals["start"] == (1.0, 2.0, 3.0), repr(vals))
    _check("rewrite axis segment move end", vals["end"] == (1.0, 2.0, 4.0), repr(vals))
    _check("rewrite axis segment move source",
           "let ax0 = 1" in moved and "let ay0 = 2" in moved and "let az1 = 4" in moved, moved)
    q = {"x": 0.70710678, "y": 0.0, "z": 0.0, "w": 0.70710678}
    rotated, vals2 = service.rewrite_axis_segment_components_rotate(src, {
        "x": _ref_dict(mast.axis_start_x_source_ref),
        "y": _ref_dict(mast.axis_start_y_source_ref),
        "z": _ref_dict(mast.axis_start_z_source_ref),
    }, {
        "x": _ref_dict(mast.axis_end_x_source_ref),
        "y": _ref_dict(mast.axis_end_y_source_ref),
        "z": _ref_dict(mast.axis_end_z_source_ref),
    }, q)
    _check("rewrite axis segment rotate end",
           _vec_close(vals2["end"], (0.0, -1.0, 0.0)), repr(vals2["end"]))
    _check("rewrite axis segment rotate source",
           "let ay1 = -1" in rotated and "let az1 = 0" in rotated, rotated)


def test_rewrite_mount_pivot_axis_components():
    src = _INLINE_MOUNT_COMPONENTS
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    pan = next(j for j in a.joints if j.id == "pan")
    q = {"x": 0.70710678, "y": 0.0, "z": 0.0, "w": 0.70710678}
    rotated, vec = service.rewrite_rotated_vec_components(src, {
        "x": _ref_dict(pan.mount_axis_x_source_ref),
        "y": _ref_dict(pan.mount_axis_y_source_ref),
        "z": _ref_dict(pan.mount_axis_z_source_ref),
    }, q)
    _check("rewrite mount pivot axis vec",
           _vec_close(vec, (0.0, 0.0, 1.0)), repr(vec))
    _check("rewrite mount pivot axis source",
           "let ay = 0" in rotated and "let az = 1" in rotated, rotated)


# --------------------------------------------------------------------------- #
#  7. wire version gate                                                        #
# --------------------------------------------------------------------------- #

def test_rewrite_span_exactness():
    # the regex era re-found literals by pattern + last-match inside the whole
    # statement text; these are the cases that mis-targeted. Spans must be exact.
    src = """
rig = shape {
  let off = 0.5
  part deck = cube((9, 8, 7)) |> rotz(0.25) |> move((1, 2, 3)) |> move((4, 5, 6))  # keep 0.9 clear
  part strut = cube((0.1, 0.2, 0.3)) |> move((0, off, 1))
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna")
    deck = next(pt for pt in a.parts if pt.id == "deck")
    strut = next(pt for pt in a.parts if pt.id == "strut")

    # 1. two `|> move`: only the LAST vector moves; cube dims + first move intact
    out, vals = service.rewrite_move_literal(src, _ref_dict(deck.source_ref), "x", 10.0)
    _check("span rewrite edits last move only",
           "move((14, 5, 6))" in out and "move((1, 2, 3))" in out
           and "cube((9, 8, 7))" in out, out)
    _check("span rewrite move values", vals == [14.0, 5.0, 6.0], repr(vals))

    # 2. the trailing comment's number is untouchable (it is outside every span)
    _check("span rewrite leaves comments alone", "keep 0.9 clear" in out, out)

    # 3. rotz literal is edited exactly, not "some number in the statement"
    out2, val2 = service.rewrite_rotate_literal(src, _ref_dict(deck.source_ref), "z", 0.25)
    _check("span rewrite rotz exact", "rotz(0.5)" in out2
           and "cube((9, 8, 7))" in out2, out2)
    _check("span rewrite rotz value", abs(val2 - 0.5) < 1e-9, repr(val2))

    # 4. a named component resolves to ITS let literal (authored parameterization)
    out3, vals3 = service.rewrite_move_literal(src, _ref_dict(strut.source_ref), "y", 0.25)
    _check("span rewrite resolves let component",
           "let off = 0.75" in out3 and "move((0, off, 1))" in out3, out3)
    _check("span rewrite let component value", vals3 == [0.0, 0.75, 1.0], repr(vals3))

    # 5. a non-literal component refuses instead of guessing
    src_expr = """
rig = shape {
  param k: angle in 0..1 = 0.5
  part deck = cube((1, 1, 1)) |> move((0, k * 2, 1))
}
"""
    nodes2 = parse(src_expr)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "rig")
    a2 = ir.compile_ir(sd2, {}, program=nodes2, source="inline.aitna")
    deck2 = next(pt for pt in a2.parts if pt.id == "deck")
    try:
        service.rewrite_move_literal(src_expr, _ref_dict(deck2.source_ref), "y", 1.0)
        _check("span rewrite refuses non-literal", False, "edited an expression")
    except ValueError as ex:
        _check("span rewrite refuses non-literal", "not a literal" in str(ex), str(ex))


def test_boolean_call_form_spans():
    """The IDE reads the source of `union(a, b, c)` at the span of the whole form: a part of
    it is not an expression."""
    from aitna.outline import build_outline
    form = "difference(cube(1), cyl(0.2, 3) |> move((0, 0, 0.5)), sphere(0.1))"
    src = f"w = shape {{\n  part a = {form}\n  part b = cube(1) |> union(sphere(1))\n}}\n"
    a, b = parse(src)[0].body
    text = lambda n: src.split("\n")[n.line - 1][n.col - 1:n.end_col - 1]
    _check("each node of a call form has its whole span",
           text(a.expr) == text(a.expr.left) == form, (text(a.expr), text(a.expr.left)))
    _check("a piped call form has the span of the pipe",
           text(b.expr) == "cube(1) |> union(sphere(1))", text(b.expr))
    _check("the outline names the first value",
           [m["meta"] for m in build_outline(src)["shapes"][0]["members"]] == ["cube", "cube"])
    st = {"line": a.line, "col": a.col, "end_line": a.end_line, "end_col": a.end_col}
    out, _ = service.rewrite_move_literal(src, st, "z", 0.25)
    _check("a rewrite edits a literal in a call form", out == src.replace("0, 0.5", "0, 0.75"), out)


def test_outline_authored_structure():
    # the IDE tree view: one node per SOURCE construct — a mirrored assembly
    # is ONE part node referencing its sub-shape, never per-stamp copies
    from aitna.outline import build_outline
    src = open(os.path.join(HERE, "assets", "lib", "hinge_walker.aitna")).read()
    o = build_outline(src)
    names = [s["name"] for s in o["shapes"]]
    _check("outline lists both shapes", names == ["leg", "hinge_walker"], names)
    rover = next(s for s in o["shapes"] if s["name"] == "hinge_walker")
    sides = next(m for m in rover["members"] if m["name"] == "legs")
    _check("mirror part is one authored node",
           sides["kind"] == "part" and sides["combinators"] == ["mirror"]
           and sides["instances"] == ["leg"], repr(sides))
    _check("no per-stamp outline nodes",
           not any("::" in (m.get("name") or "") for s in o["shapes"]
                   for m in s["members"]))
    side = next(s for s in o["shapes"] if s["name"] == "leg")
    kinds = {m["kind"] for m in side["members"]}
    _check("sub-shape members typed",
           {"param", "let", "part", "anchor", "joint", "finish"} <= kinds, kinds)
    spans_ok = all(m["span"]["end_line"] >= m["span"]["line"] > 0
                   for s in o["shapes"] for m in s["members"])
    _check("outline member spans populated", spans_ok)


def test_edit_insert_statement():
    # edit.py insertion seam: append a statement to a shape body, splicing around
    # untouched source, and pass the checker gate. This is `add_finish`'s write path.
    from aitna import edit as ED
    src = ('w = shape {\n  let neon: Material = matte((1, 0, 0))\n  part body = cube(1)\n}')
    out, info = ED.insert_statement(src, "finish (planar(normal:(0,0,1)) on body) with:neon")
    _check("insert reports the new line", info["line"] == 4, info)
    _check("inserted statement present",
           "finish (planar(normal:(0,0,1)) on body) with:neon" in out, out)
    # untouched region byte-identical (surgical splice, never a reprint)
    _check("untouched prefix survives verbatim",
           out.startswith("w = shape {\n  let neon: Material = matte((1, 0, 0))\n"
                          "  part body = cube(1)\n"), out)
    _check("body indent detected", "\n  finish (" in out, out)
    parse(out)  # re-parses

    # refusal: a garbage statement fails the checker gate rather than corrupting the buffer
    try:
        ED.insert_statement(src, "part = cube")   # missing name → parse/checker error
        _check("insert refuses broken statement", False, "accepted broken source")
    except ValueError:
        _check("insert refuses broken statement", True)

    # `shape=None` appends to the LAST shape (append-target default); also exercises the
    # inline `{ … }` break-out path (the `}` shares its statement's line).
    two = ('a = shape {\n  part p = cube(1)\n}\n\nb = shape {\n  let m: Material = matte((1, 0, 0))\n  part q = cube(1)\n}')
    out2, _ = ED.insert_statement(two, "finish (planar(normal:(0,0,1)) on q) with:m")
    _check("last-shape default appends once to shape b",
           out2.count("finish") == 1 and out2.rstrip().endswith("}"), out2)
    _check("inline shape body broken out cleanly", "\n  finish (planar(normal:(0,0,1)) on q" in out2, out2)
    parse(out2)


def test_edit_section_grouping():
    # insert_statement GROUPS a new statement with its own section — a finish among
    # the finishes, a joint among the joints — instead of always tacking it on at
    # end-of-body. Order is house-style (the checker pre-binds names), so we group by
    # kind and respect whatever run-order the file uses (a finish run may sit before
    # OR after the animation). Empty section → end-of-body fallback (unchanged).
    from aitna import edit as ED
    mats = ('let steel: Material = matte((0.5, 0.5, 0.5))\n\nlet amber: Material = matte((0.9, 0.6, 0.1))\n')
    anc = "  anchor ax = axis(segment((0,0,0), (0,0,1)))\n"
    starts = lambda l, kw: l.strip().startswith(kw)

    # geo → finish → anim: a new finish lands in the finish run, BEFORE the joint
    a = ("g = shape {\n" + mats + "  part hull = cube(1)\n  part cap = cube(0.5)\n"
         + "  finish hull with:steel\n" + anc
         + "  joint spin = hinge cap to:ax -> d = 0\n}\n")
    out, info = ED.insert_statement(a, "finish cap with:amber")
    lines = out.splitlines()
    fin = [i for i, l in enumerate(lines) if starts(l, "finish")]
    joint = [i for i, l in enumerate(lines) if starts(l, "joint")]
    _check("new finish grouped with finishes",
           lines[info["line"] - 1].strip() == "finish cap with:amber", out)
    _check("finish run stays contiguous", fin == [fin[0], fin[0] + 1], out)
    _check("finish inserted before the animation run", max(fin) < min(joint), out)
    parse(out)

    # a new joint groups after the last joint
    out2, info2 = ED.insert_statement(a, "joint roll = hinge hull to:ax -> e = 0")
    l2 = out2.splitlines()
    j2 = [i for i, l in enumerate(l2) if starts(l, "joint")]
    _check("new joint grouped after the last joint",
           starts(l2[info2["line"] - 1], "joint roll") and j2 == [j2[0], j2[0] + 1], out2)
    parse(out2)

    # anim-first ordering (geo → anim → finish): finish still groups with finishes
    b = ("h = shape {\n" + mats + "  part hull = cube(1)\n" + anc
         + "  joint spin = hinge hull to:ax -> d = 0\n  finish hull with:steel\n}\n")
    out3, info3 = ED.insert_statement(b, "finish hull with:amber")
    l3 = out3.splitlines()
    f3 = [i for i, l in enumerate(l3) if starts(l, "finish")]
    _check("finish groups with finishes even when the run is last",
           f3 == [f3[0], f3[0] + 1]
           and l3[info3["line"] - 1].strip() == "finish hull with:amber", out3)
    parse(out3)

    # empty finish section → end-of-body fallback (unchanged behaviour)
    c = "k = shape {\n" + mats + "  part hull = cube(1)\n}\n"
    out4, info4 = ED.insert_statement(c, "finish hull with:steel")
    _check("empty section falls back to end-of-body",
           out4.splitlines()[info4["line"] - 1].strip() == "finish hull with:steel"
           and out4.rstrip().endswith("}"), out4)
    parse(out4)


def test_edit_replace_and_repaint():
    # replace_statement swaps a statement IN PLACE (position + neighbouring lines kept);
    # upsert_finish REPAINTS an existing finish on the same target rather than stacking a
    # duplicate (N-FINISH-OVERRIDE silently kills the earlier one), and INSERTS a grouped
    # finish for a new target.
    from aitna import edit as ED
    src = ('w = shape {\n  let steel: Material = matte((0.5, 0.5, 0.5))\n  let amber: Material = matte((0.9, 0.6, 0.1))\n  part hull = cube(1)\n  part cap = cube(0.5)\n  finish hull with:steel\n}')
    fl = 6                                            # the finish line
    fcol = src.splitlines()[fl - 1].index("finish") + 1
    out, info = ED.replace_statement(src, fl, fcol, "finish cap with:amber")
    _check("replace reports the statement line", info["line"] == fl, info)
    _check("statement replaced in place",
           out.splitlines()[fl - 1].strip() == "finish cap with:amber", out)
    _check("neighbouring lines untouched",
           out.splitlines()[fl - 2] == src.splitlines()[fl - 2]
           and out.splitlines()[fl] == src.splitlines()[fl], out)
    parse(out)
    try:
        ED.replace_statement(src, 99, 1, "finish cap with:amber")
        _check("replace refuses a missing statement", False, "accepted a bad location")
    except ValueError:
        _check("replace refuses a missing statement", True)

    # repaint the SAME target → one finish, material swapped (no duplicate)
    rep, ri = ED.upsert_finish(src, "hull", "amber")
    fins = [l.strip() for l in rep.splitlines() if l.strip().startswith("finish")]
    _check("repaint sets the replaced flag", ri["replaced"] is True, ri)
    _check("repaint keeps a single finish, material swapped (bare name unparenthesized)",
           fins == ["finish hull with:amber"], rep)
    parse(rep)

    # a NEW target inserts (grouped), never replaces
    ins, ii = ED.upsert_finish(src, "cap", "amber")
    fins2 = [l.strip() for l in ins.splitlines() if l.strip().startswith("finish")]
    _check("new target inserts rather than replaces",
           ii["replaced"] is False and len(fins2) == 2, ins)
    parse(ins)


def test_edit_name_surface():
    # name a FACE: author `surface <name> = <selector>` — a reusable region handle bound to
    # GEOMETRY only (no appearance), grouped with the geometry run; a finish then TARGETS the
    # name, bare and unparenthesized. First-class named face.
    from aitna import edit as ED
    src = ('w = shape {\n  let steel: Material = matte((0.5, 0.5, 0.5))\n  part hull = cube(1)\n  finish hull with:steel\n}')
    out, _ = ED.name_surface(src, "topface", "planar(normal:(0,0,1)) on hull")
    lines = out.splitlines()
    _check("surface binding authored",
           any(l.strip() == "surface topface = planar(normal:(0,0,1)) on hull"
               for l in lines), out)
    si = next(i for i, l in enumerate(lines) if l.strip().startswith("surface"))
    fi = next(i for i, l in enumerate(lines) if l.strip().startswith("finish"))
    _check("surface grouped in geometry (before the finish run)", si < fi, out)
    _check("no appearance declared in the surface binding", "with:" not in lines[si], out)
    parse(out)

    try:
        ED.name_surface(out, "topface", "planar(normal:(0,0,1)) on hull")
        _check("name_surface refuses a collision", False, "accepted a duplicate name")
    except ValueError:
        _check("name_surface refuses a collision", True)
    try:
        ED.name_surface(src, "2bad", "planar(normal:(0,0,1)) on hull")
        _check("name_surface refuses a bad identifier", False, "accepted 2bad")
    except ValueError:
        _check("name_surface refuses a bad identifier", True)

    # a finish targets the NAME, bare (no parens) — reusable handle, no duplicate stacked
    fin, _ = ED.upsert_finish(out, "topface", "steel")
    _check("finish targets the surface name unparenthesized",
           any(l.strip() == "finish topface with:steel" for l in fin.splitlines()), fin)
    parse(fin)


def test_edit_extract_to_let():
    # the NAMING PATH: hoist an unnamed inline operand to a `let`, rewrite its use to the
    # name — so `faces from <name>` becomes authorable (isolable-if-named). Verbatim span
    # splice + checker gate.
    from aitna import edit as ED
    src = ('w = shape {\n  part body = cube(1) ∖ (cyl(0.2, 3) |> move((0, 0, 0.5)))\n}')
    nodes = parse(src)
    sd = nodes[0]
    cutter = sd.body[0].expr.right          # the Pipe `cyl 0.2 3 |> move (…)`
    span = (cutter.line, cutter.col, cutter.end_line, cutter.end_col)
    out, info = ED.extract_to_let(src, span, "cutter", ann="Solid")
    _check("hoisted let inserted before owner",
           'let cutter: Solid = cyl(0.2, 3) |> move((0, 0, 0.5))' in out, out)
    _check("inline use rewritten to the name", "∖ (cutter)" in out, out)
    _check("extracted text is verbatim (no re-serialization)",
           "cyl(0.2, 3) |> move((0, 0, 0.5))" in out, out)
    _check("let reported line", info["name"] == "cutter" and info["let_line"] == 2, info)
    parse(out)

    # collision refusal: the name is already bound
    try:
        ED.extract_to_let('w = shape {\n  let cutter: Solid = cube(1)\n  part body = cube(1) ∖ cyl(0.2, 3)\n}',
                          (3, 25, 3, 34), "cutter")
        _check("extract refuses name collision", False, "accepted a duplicate name")
    except ValueError as ex:
        _check("extract refuses name collision", "already bound" in str(ex), str(ex))

    # bad identifier refusal
    try:
        ED.extract_to_let(src, span, "2bad")
        _check("extract refuses bad identifier", False)
    except ValueError as ex:
        _check("extract refuses bad identifier", "identifier" in str(ex), str(ex))


def test_edit_delete_statement():
    from aitna import edit as ED
    src = ('w = shape {\n  part a = cube(1)\n  part b = cube(2)\n}')
    out, info = ED.delete_statement(src, 3, 3)
    _check("statement removed", "part b" not in out and "part a = cube(1)" in out, out)
    _check("removed text reported", "part b = cube(2)" in info["removed"], info)
    parse(out)


def test_service_edit_dispatch():
    # The /api/edit seam's pure dispatch (service.apply_edit_op) → edit.py, without a
    # server or Blender. Arg-mapping + refusal-as-exception (the handler maps to a 400).
    from aitna.service import apply_edit_op
    src = ('w = shape {\n  let neon: Material = matte((1, 0, 0))\n  part body = cube(1) ∖ (cyl(0.2, 3) |> move((0, 0, 0.5)))\n}')
    out, _ = apply_edit_op("add_finish", src, None,
                           {"selector": "planar(normal:(0,0,1)) on body", "material": "neon"})
    _check("edit dispatch: add_finish inserts the finish",
           "finish (planar(normal:(0,0,1)) on body) with:neon" in out, out)

    cutter = parse(src)[0].body[1].expr.right           # the inline `cyl … |> move …`
    span = [cutter.line, cutter.col, cutter.end_line, cutter.end_col]
    out, info = apply_edit_op("name_operand", src, None, {"span": span, "name": "cutter"})
    _check("edit dispatch: name_operand hoists the operand",
           'let cutter: Solid = cyl(0.2, 3) |> move((0, 0, 0.5))' in out
           and info["name"] == "cutter", out)

    out, _ = apply_edit_op("delete", src, None, {"line": 2, "col": 3})
    _check("edit dispatch: delete removes the statement",
           "let neon" not in out and "part body" in out, out)

    for bad, why in [({"op": "nope"}, "unknown op"),
                     ({"span": span, "name": "2bad"}, "bad identifier")]:
        try:
            apply_edit_op(bad.get("op", "name_operand"), src, None, bad)
            _check(f"edit dispatch refuses ({why})", False, "no exception")
        except (ValueError, KeyError):
            _check(f"edit dispatch refuses ({why})", True)


def test_material_identity_tokens():
    """`MaterialDef.mid` — the material identity token (wire 3.1).

    The token answers ONE question, and every backend needs the answer before it
    can name a GLB material slot: which finishes share one material? The four
    cases below are the whole law, and each one is a case some other rule gets
    wrong: a value-keyed rule merges (1) and (2), an evaluation-order-keyed rule
    splits (3)."""
    def mids(src):
        nodes = parse(src)
        sd = [n for n in nodes if isinstance(n, A.ShapeDef)][-1]
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=None)
        return [(f.target[1], f.material.mid) for f in a.finishes]

    # (1) ONE binding used twice is ONE material.
    got = mids("probe = shape {\n"
               "  let paint: Material = material(base_colour: (1, 0, 0))\n"
               "  part a = cube(1)\n"
               "  part b = cube(1) |> move((2, 0, 0))\n"
               "  finish a with:paint\n"
               "  finish b with:paint\n}\n")
    _check("mid: one binding, one token", got[0][1] == got[1][1], got)

    # (2) TWO calls with IDENTICAL arguments are TWO materials — identity is
    #     authored, so no function of the material's VALUE can decide it.
    got = mids("probe = shape {\n"
               "  part a = cube(1)\n"
               "  part b = cube(1) |> move((2, 0, 0))\n"
               "  finish a with:material(base_colour: (1, 0, 0))\n"
               "  finish b with:material(base_colour: (1, 0, 0))\n}\n")
    _check("mid: identical arguments, two tokens", got[0][1] != got[1][1], got)

    # (5) A part has ONE value, so a part that reuses it shares its material, and the
    #     order of the two statements does not count (AF-201).
    unit = ("unit = shape {\n  part a = cube(1)\n"
            "  finish a with:material(base_colour: (1, 0, 0))\n}\n")
    for body in ("  part p = unit()\n  part q = p\n", "  part q = p\n  part p = unit()\n"):
        got = mids(unit + "probe = shape {\n" + body + "}\n")
        _check("mid: a reused part, one token", len(got) == 2 and got[0][1] == got[1][1], got)

    # (3) A BINDER-FREE `mirror` evaluates its body ONCE, so both sides carry the
    #     one material; (4) an INDEXED stamper evaluates per copy and does not.
    sub = ("unit = shape {\n"
           "  part body = cube(1)\n"
           "  finish body with:material(base_colour: (0, 1, 0))\n}\n")
    got = mids(sub + "probe = shape {\n"
               "  part pair = mirror(axis: y) of { unit() |> move((0, 1, 0)) }\n}\n")
    _check("mid: a binder-free mirror shares one token",
           len(got) == 2 and got[0][1] == got[1][1], got)
    got = mids(sub + "probe = shape {\n"
               "  part row = linear(count: 2, offset: (2, 0, 0)) "
               "of { i: index -> unit() }\n}\n")
    _check("mid: an indexed stamper mints one token per copy",
           len(got) == 2 and got[0][1] != got[1][1], got)

    # The WIRE spelling is canonical — `m0`, `m1`, … in first-appearance order
    # over `finishes` — so two producers that partition the same way emit the
    # same bytes (this is what keeps `ir_equiv` byte-exact across the port).
    _check("mid: canonical spelling", all(m.startswith("m") and m[1:].isdigit()
                                          for _, m in got), got)


# --------------------------------------------------------------------------- #
#  Instance-context records — the OPT-IN authoring overlay (AF-14)             #
# --------------------------------------------------------------------------- #
_INLINE_NESTED_DISTRIBUTION = """
tile = shape {
  param row: index = 0

  part base = cube((0.3, 0.3, 0.04))
  part studs = place(ring(count: 3, radius: 0.1)) of { k: index ->
    cyl(radius: 0.02, height: 0.05) |> move((0, 0, 0.02 + 0.01 * row))
  }
}

board = shape {
  part rail = cube((1.2, 0.2, 0.05))
  part tiles = map(count: 2) of { row: index ->
    tile(row: row)
  }
}
"""


def _xf_frames(geo):
    """Every `Xf` matrix on `geo`'s spine, as (origin, right, up, normal) —
    the axis tuple an `InstanceRecord` carries for its placement."""
    out = []
    node = geo
    while isinstance(node, G.Xf):
        m = node.mat.m
        out.append(((m[3], m[7], m[11]), (m[0], m[4], m[8]),
                    (m[1], m[5], m[9]), (m[2], m[6], m[10])))
        node = node.child
    return out


def test_instance_records_solar_field():
    # AF-14's acceptance case: one authored `heliostat` under `map` + `place(ring …)`
    # gives 36 copies. For a SELECTED copy the records must answer "why is this
    # mirror at this angle" — the two bound indices, the ring-generated frame, and
    # the arguments the copy passed into `heliostat`.
    path = os.path.join(PROGRAMS, "solar_concentrator.aitna")
    nodes = parse(open(path).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef)
              and n.name == "solar_concentrator")
    a = ir.compile_ir(sd, {}, program=nodes, base_dir=PROGRAMS,
                      source="solar_concentrator.aitna", instance_records=True)
    by_path = {r.path: r for r in a.instance_records}
    # a copy of the facet grid inside a reflector has its own record; it is not a mirror
    field = [r for r in a.instance_records if r.path.startswith("heliostat_field")
             and (r.provider == "map" or r.callee == "heliostat")]
    _check("solar: one record per realized copy (3 rows + 36 mirrors)",
           len(field) == 39, len(field))

    row = by_path.get("heliostat_field::1")
    _check("solar: the row copy is the outer `map`",
           row is not None and row.provider == "map" and row.count == 3,
           row)
    _check("solar: the row binder carries the ordinal",
           row is not None and [(b.name, b.role, b.value) for b in row.binders]
           == [("row_index", "ordinal", 1.0)],
           row.binders if row else None)

    sel = by_path.get("heliostat_field::1__5")
    _check("solar: the mirror copy is the inner `place (ring …)`",
           sel is not None and sel.provider == "place"
           and sel.frames_provider == "ring" and sel.count == 12,
           sel)
    _check("solar: the mirror copy nests under its row",
           sel is not None and sel.parent_path == "heliostat_field::1",
           sel.parent_path if sel else None)
    _check("solar: the sector binder carries the ordinal",
           sel is not None and [(b.name, b.role, b.value) for b in sel.binders]
           == [("sector_index", "ordinal", 5.0)],
           sel.binders if sel else None)

    # the two indices as the sub-shape RECEIVES them (the ordinal law: the binder
    # names what the provider supplies, and the call passes it on by name)
    args = {x.name: x.value for x in (sel.call_args if sel else [])}
    _check("solar: the copy instances `heliostat`",
           sel is not None and sel.callee == "heliostat", sel.callee if sel else None)
    _check("solar: the argument bindings carry both indices",
           args.get("row_index") == 1.0 and args.get("sector_index") == 5.0,
           args)
    _check("solar: the argument bindings carry the shared driver and geometry",
           args.get("mirror_count") == 12.0 and args.get("solar_drive") == -0.82
           and args.get("inner_radius", 0) > 2 and args.get("row_pitch", 0) > 1, args)

    # the ring-generated frame: row 1 sits at inner_radius + 1 * row_pitch, and
    # sector 5 of 12 is 165° around it (the ring starts at half a sector).
    radius = args.get("inner_radius", 0) + 1 * args.get("row_pitch", 0)
    ang = (5 + 0.5) * 2 * math.pi / 12
    _check("solar: the generated frame is the ring's own placement",
           sel is not None and _vec_close(
               sel.frame_origin, (radius * math.cos(ang), radius * math.sin(ang), 0.0)),
           sel.frame_origin if sel else None)

    # …and that frame IS the pose the realized part carries.
    drive_head = a.part("heliostat_field::1__5__drive_head")
    _check("solar: the selected copy's part exists", drive_head is not None)
    frames = _xf_frames(drive_head.geo) if drive_head is not None else []
    _check("solar: the record's placement matches the realized placement",
           sel is not None and any(
               _vec_close(o, sel.placement_origin) and _vec_close(r, sel.placement_right)
               and _vec_close(u, sel.placement_up) and _vec_close(nrm, sel.placement_normal)
               for (o, r, u, nrm) in frames),
           (sel.placement_origin if sel else None, frames))

    # source navigation: the combinator site, the ring, and the call all resolve
    _check("solar: the record carries its combinator span",
           sel is not None and sel.source_ref is not None
           and sel.source_ref.kind == "combinator" and sel.source_ref.name == "place",
           _ref_dict(sel.source_ref) if sel and sel.source_ref else None)
    _check("solar: the record carries the frame generator's span",
           sel is not None and sel.frames_source_ref is not None
           and sel.frames_source_ref.name == "ring",
           _ref_dict(sel.frames_source_ref) if sel and sel.frames_source_ref else None)
    _check("solar: the record carries the sub-shape call's span",
           sel is not None and sel.call_source_ref is not None
           and sel.call_source_ref.kind == "call"
           and sel.call_source_ref.name == "heliostat",
           _ref_dict(sel.call_source_ref) if sel and sel.call_source_ref else None)


def test_instance_records_nested_distribution():
    # Nesting composes: a distribution INSIDE an instanced sub-shape extends the
    # enclosing copy's path, so one stamp inside a nested distribution is
    # addressable by that path alone.
    nodes = parse(_INLINE_NESTED_DISTRIBUTION)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "board")
    a = ir.compile_ir(sd, {}, program=nodes, source="inline.aitna",
                      instance_records=True)
    got = [r.path for r in a.instance_records]
    want = ["tiles::0", "tiles::0__studs::0", "tiles::0__studs::1",
            "tiles::0__studs::2", "tiles::1", "tiles::1__studs::0",
            "tiles::1__studs::1", "tiles::1__studs::2"]
    _check("nested: one record per copy at both levels", got == want, got)

    by_path = {r.path: r for r in a.instance_records}
    inner = by_path["tiles::1__studs::2"]
    _check("nested: the inner copy names its own provider",
           inner.provider == "place" and inner.ordinal == 2 and inner.count == 3,
           inner)
    _check("nested: the inner copy's binder is its own ordinal",
           [(b.name, b.value) for b in inner.binders] == [("k", 2.0)], inner.binders)
    _check("nested: the inner copy's parent is the part it lives in",
           inner.parent_path == "tiles::1__studs", inner.parent_path)
    outer = by_path["tiles::1"]
    _check("nested: the outer copy passes its ordinal into the sub-shape",
           outer.callee == "tile"
           and [(x.name, x.value) for x in outer.call_args] == [("row", 1.0)],
           (outer.callee, outer.call_args))
    # the path is the copy's ADDRESS; where a copy owns parts, it is exactly
    # their name prefix.
    _check("nested: an owning copy's path prefixes its parts",
           {p.id for p in a.parts} >= {"tiles::1__base", "tiles::1__studs"},
           sorted(p.id for p in a.parts))


def test_instance_records_of_a_name():
    # A name does not change the result (AF-485): each copy of a NAMED instance has its call, and
    # each reader of a named row has the copies. `tests/instance_records_equiv.rs` has this list too.
    nodes = parse("""
u = shape {
  param w: length = 0.1
  part a = cube(w)
}
rec = shape {
  let one = u(w: 0.2)
  let line = linear(count: 2, offset: (0, 1, 0)) of { u(w: 0.3) }
  part row = linear(count: 2, offset: (1, 0, 0)) of { one }
  part first = line
  part second = line |> move((9, 0, 0))
  part grid_of = linear(count: 2, offset: (3, 0, 0)) of { line }
}
""")
    a = ir.compile_ir(nodes[1], {}, program=nodes, source="inline.aitna", instance_records=True)
    got = [" ".join([r.path] + ([r.callee, str(r.call_args[0].value)] if r.callee else []))
           for r in a.instance_records]
    want = ["row::0 u 0.2", "row::1 u 0.2", "first::0 u 0.3", "first::1 u 0.3",
            "second::0 u 0.3", "second::1 u 0.3", "grid_of::0", "grid_of::0__0 u 0.3",
            "grid_of::0__1 u 0.3", "grid_of::1", "grid_of::1__0 u 0.3", "grid_of::1__1 u 0.3"]
    _check("a name: each copy has its record and its call", got == want, got)
    b = ir.compile_ir(nodes[1], {}, program=nodes, source="inline.aitna")
    a.instance_records.clear()
    _check("a name: the records change nothing else", ir.asset_to_json(a) == ir.asset_to_json(b))


def test_instance_records_ignore_a_finish_selector():
    # `finish (faces from w)` evaluates `w` a second time, to name its faces. The
    # distribution in `w` must file its copies once, under the part that owns
    # them, and never as a rootless `0`, `1` (found on `sensor_tower`).
    nodes = parse("""
p = shape {
  let studs: Solid = weld(linear(count: 2, offset: (1, 0, 0)) of { cube(0.5) })
  part body = cube(3) ∪ studs
  finish (faces from studs) with:material(base_colour: (1, 0, 0))
}
""")
    a = ir.compile_ir(nodes[0], {}, program=nodes, source="inline.aitna",
                      instance_records=True)
    got = [r.path for r in a.instance_records]
    _check("finish selector: each copy has one record, under its part",
           got == ["body::0", "body::1"], got)
    # and the same inside an instanced unit: no copy under the name of the unit
    nodes = parse("""
unit = shape {
  let studs: Solid = weld(linear(count: 2, offset: (1, 0, 0)) of { cube(0.5) })
  part body = cube(3) ∪ studs
  finish (faces from studs) with:material(base_colour: (1, 0, 0))
}
kit = shape {
  part top = unit()
}
""")
    a = ir.compile_ir(nodes[1], {}, program=nodes, source="inline.aitna",
                      instance_records=True)
    got = [r.path for r in a.instance_records]
    _check("finish selector in a unit: no record under the unit's own name",
           got == ["body::0", "body::1"], got)


def test_provenance_tells_two_calls_of_one_fn_apart():
    # `faces from a` selects by the identity of the node that made a face. Two
    # calls of one `fn` made nodes with ONE identity, the span inside the body, so
    # `finish (faces from band)` painted the shaft too (found on `sensor_tower`).
    from aitna.bpy import evaluator as E, geo as G
    nodes = parse("""
p = shape {
  let wide: distance = 3
  let plate: Solid = cube(wide)
  fn rod(r: distance): Solid = cyl(r, 1) ∪ plate
  fn pair(r: distance): Solid = rod(r) ∪ rod(2 * r)
  part a = rod(0.1)
  part b = rod(0.2)
  part c = pair(0.1)
  part d = plate
}
""")
    parts = dict(E.eval_shape(nodes[0], {}, program=nodes, strict=True))
    ids = {k: G.prov_ids(g) for k, g in parts.items()}
    shared = ids["d"]
    _check("provenance: two calls of one fn share only the operand they name",
           ids["a"] & ids["b"] == shared, (ids, shared))
    _check("provenance: a nested call has its own identity",
           ids["c"] & ids["a"] == shared, ids)
    _check("provenance: a let has one identity, whoever reads it first",
           len(shared) == len(G.owned_ids(1)), shared)   # its faces, and those made on them


def test_instance_records_are_opt_in():
    # The overlay is EXPLANATION, not model semantics: without the flag there are
    # no records, and the JSON wire is byte-identical to a compile that never knew
    # the flag existed. This is what keeps `test_ir_wire` and `ir_equiv` untouched.
    sd, nodes, base = _compile("hinge_walker.aitna", "hinge_walker")
    plain = ir.compile_ir(sd, {}, program=nodes, base_dir=base, source="w.aitna")
    rich = ir.compile_ir(sd, {}, program=nodes, base_dir=base, source="w.aitna",
                         instance_records=True)
    _check("opt-in: the default compile records nothing",
           plain.instance_records == [], len(plain.instance_records))
    _check("opt-in: the flag records the mirror's copies",
           len(rich.instance_records) > 0
           and all(r.provider == "mirror" for r in rich.instance_records),
           [(r.path, r.provider) for r in rich.instance_records])

    plain_json = ir.asset_to_json(plain)
    rich_json = ir.asset_to_json(rich)
    _check("opt-in: the default wire carries no `instance_records` key",
           "instance_records" not in plain_json, sorted(plain_json))
    _check("opt-in: the requested wire carries the key",
           "instance_records" in rich_json, sorted(rich_json))
    stripped = {k: v for k, v in rich_json.items() if k != "instance_records"}
    _check("opt-in: the rest of the wire is byte-identical",
           json.dumps(stripped, sort_keys=True) == json.dumps(plain_json, sort_keys=True))
    # the overlay itself survives the wire round-trip
    back = ir.asset_from_json(rich_json)
    _check("opt-in: records round-trip through the wire",
           ir.asset_to_json(back)["instance_records"] == rich_json["instance_records"])


def test_material_absent_channels():
    """R8 (texture-sort plan §6): an omitted channel holds `None` (`∅`).
    `material()` and `material(metallic: 0)` are two values that `complete` makes
    equal; the wire writes the null.
    Rust twin: `eval_geo.rs::material_absent_channels_are_null_on_the_wire`."""
    import dataclasses

    def fin_mat(m):
        nodes = parse("probe = shape {\n  part a = cube(1)\n"
                      f"  finish a with:material({m})\n}}\n")
        sd = [n for n in nodes if isinstance(n, A.ShapeDef)][-1]
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=None)
        return a, a.finishes[0].material

    a_bare, bare = fin_mat("")
    a_met, stated = fin_mat("metallic: 0")
    _check("absent: an omitted channel is None", bare.metallic is None, bare)
    _check("absent: a stated 0 stays 0.0", stated.metallic == 0.0, stated)
    _check("absent: the two values differ",
           dataclasses.replace(bare, mid=None) != dataclasses.replace(stated, mid=None))
    _check("absent: complete makes them equal",
           dataclasses.replace(G.complete(bare), mid=None)
           == dataclasses.replace(G.complete(stated), mid=None))
    _check("absent: complete is idempotent",
           G.complete(G.complete(bare)) == G.complete(bare))
    _check("absent: emission, normal and flow stay None after complete",
           (G.complete(bare).emission, G.complete(bare).normal,
            G.complete(bare).flow) == (None, None, None))
    a_part, _ = fin_mat("roughness: 0.3")
    w4 = ir.asset_to_json(a_part)
    m4 = w4["finishes"][0]["material"]
    _check("absent: the wire writes null for an unstated channel",
           m4["metallic"] is None and m4["roughness"] == 0.3, m4)
    _check("absent: the wire spells the colour key base_colour",
           "base_colour" in m4 and "base_color" not in m4, m4)
    back = ir.asset_from_json(json.loads(json.dumps(w4)))
    _check("absent: a round trip keeps the nulls",
           back.finishes[0].material.metallic is None
           and back.finishes[0].material.roughness == 0.3)
    _check("absent: the IDE material hash sees a stated channel",
           service._geo_hash(a_bare) != service._geo_hash(a_part))


def test_service_tracks_bind_params():
    """The tracks bind the slider values: a key compiles `params` plus the
    driver. A cache hit must not hide a changed slider either."""
    src = (
        "rig = shape {\n"
        "  param swivel: angle in 0..tau = 0\n"
        "  param k: ratio in 0..2 = 1\n"
        "  part top = box((-0.4, -0.3, 0), (0.4, 0.3, 0.04))\n"
        "  surface top_face = planar(normal: (0, 0, 1)) on top\n"
        "  part head = box((-0.1, -0.1, 0), (0.1, 0.1, 0.2))\n"
        "  joint turn = spin head to:(top_face @ center) -> az = swivel * k\n"
        "  animate swivel loop period: 2\n"
        "}\n")

    def last(params):
        t = service.channel_tracks(src, "rig.aitna", samples=4, params=params)
        return t["channels"]["swivel"]["joints"]["turn"][-1]

    tau = 2 * math.pi
    _check("tracks: the default binding reads the default gain",
           abs(last(None) - tau) < 1e-6)
    _check("tracks: a slider binding reaches the keys",
           abs(last({"k": 2}) - 2 * tau) < 1e-6)
    _check("tracks: the cache does not hide the default again",
           abs(last({}) - tau) < 1e-6)


def test_axis_of_a_named_line():
    """A NAMED line and an inline one are the same line, and a value with no
    line in it is loud. The Rust twin, with the same law over the whole corpus,
    is `rust/aitna-core/tests/axis_named_line.rs`."""
    seg = "segment((-0.1, 0, 0.5), (0.1, 0, 0.5))"

    def joint(body):
        src = ("x = shape {\n  param a: angle in 0..1 = 0.5\n  part p = cube(1)\n"
               f"{body}\n}}\n")
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):   # a refusal prints its `!` note
            nodes = parse(src)
            sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
            a = ir.compile_ir(sd, {}, program=nodes)
        return a.joints[0], a.skips

    want = ((0.0, 0.0, 0.5), (0.2, 0.0, 0.0))
    for label, body in (
            ("inline", f"  joint j = hinge p to:(axis({seg})) -> q = a"),
            ("named", f"  let ln: Path = {seg}\n  joint j = hinge p to:(axis(ln)) -> q = a"),
            ("anchor", f"  let ln: Path = {seg}\n  anchor h = axis(ln)\n"
                       "  joint j = hinge p to:h -> q = a")):
        j, skips = joint(body)
        _check(f"axis of a line: {label}",
               (tuple(j.pivot), tuple(j.axis)) == want and not skips, (j.pivot, j.axis))
    for arg in ("p", "2", "arc((0, 0, 0.5), 0.3, 0, 1)"):
        _, skips = joint(f"  joint j = hinge p to:(axis({arg})) -> q = a")
        _check(f"axis of no line is loud: {arg}",
               any("needs a straight line" in s for s in skips), skips)


def test_version_gate():
    try:
        ir.asset_from_json({"aitna_ir": 999, "shape": "x"})
        _check("wire version gate", False, "accepted version 999")
    except ValueError:
        _check("wire version gate", True)


def main():
    for t in (test_geo_codec, test_asset_roundtrip, test_made_word_is_known, test_projection_purity,
              test_completeness, test_stable_ids, test_source_refs,
              test_mount_source_refs,
              test_face_named_port_mount,
              test_mirror_of_a_list_cycles_the_part_per_side,
              test_placement_mark_on_xf,
              test_part_placement_refs,
              test_part_rotation_refs,
              test_part_scale_refs,
              test_part_alias_transform_refs,
              test_part_component_transform_refs,
              test_part_frame_component_placement_refs,
              test_anchor_component_refs,
              test_mount_component_refs,
              test_local_instance_member_provenance,
              test_stamped_attach_member_provenance,
              test_distributed_attach_root_seat_provenance,
              test_imported_instance_member_provenance,
              test_rewrite_scalar_component_literals,
              test_rewrite_frame_component_orientation_literals,
              test_rewrite_axis_segment_component_literals,
              test_rewrite_mount_pivot_axis_components,
              test_rewrite_span_exactness,
              test_outline_authored_structure,
              test_edit_insert_statement,
              test_edit_section_grouping,
              test_edit_replace_and_repaint,
              test_edit_name_surface,
              test_edit_extract_to_let,
              test_edit_delete_statement,
              test_service_edit_dispatch,
              test_material_identity_tokens,
              test_instance_records_solar_field,
              test_instance_records_nested_distribution,
              test_instance_records_of_a_name,
              test_instance_records_ignore_a_finish_selector,
              test_provenance_tells_two_calls_of_one_fn_apart,
              test_instance_records_are_opt_in,
              test_service_tracks_bind_params,
              test_axis_of_a_named_line,
              test_version_gate,
              test_material_absent_channels,
              test_boolean_call_form_spans):
        print(f"-- {t.__name__}")
        # DEGRADATION IS FAILURE here. The evaluator's assembly build is
        # deliberately lenient — a refused joint/attach degrades with a
        # console note (`  ! … skipped: …`) so a preview still renders. This
        # module asserts EXACT IR structure, so a degraded fixture means the
        # assertions downstream run against less IR than the fixture wrote —
        # coverage vanishing without a red suite. That happened twice: the
        # pre-freeze fixtures parsed to nothing (RESEARCH, the _INLINE_MOUNT
        # entry), then the one-seating-law refused multi-seat fixtures and
        # five mount cases skipped silently. Any `!` line during a test is
        # therefore a FAILURE naming the fixture drift.
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            t()
        out = buf.getvalue()
        print(out, end="")
        for line in out.splitlines():
            if line.lstrip().startswith("! "):
                _FAILS.append(f"{t.__name__}: evaluator degraded the fixture")
                print(f"  FAIL  {t.__name__}: fixture degraded, assertions "
                      f"skipped — {line.strip()}")
    n = len(_FAILS)
    print(f"asset IR tests: {'ALL PASSED' if not n else str(n) + ' FAILED'}")
    return 1 if n else 0


if __name__ == "__main__":
    raise SystemExit(main())
