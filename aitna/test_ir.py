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
import json
import math
import os

from . import ast as A
from . import ir
from .parser import parse
from .bpy import geo as G

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, "assets", "reroute")

FIXTURES = [
    ("conveyor_bend.aitna", "conveyor_bend"),   # import + travel joints + map instances
    ("robot_rover.aitna", "robot_rover"),       # hinges + nested instanced sub-shape
]

_FAILS = []


def _check(name, cond, detail=""):
    if cond:
        print(f"  ok    {name}")
    else:
        _FAILS.append(name)
        print(f"  FAIL  {name}  {detail}")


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
    mat = G.MaterialDef(base_color=(0.2, 0.3, 0.4), metallic=1.0,
                        emission=G.TextureDef(pattern="grid", scale=2.0,
                                              colors=[(1, 0, 0), (0, 0, 1)]),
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
def test_asset_roundtrip():
    for fname, shape in FIXTURES:
        sd, nodes, bdir = _compile(fname, shape)
        a = ir.compile_ir(sd, {}, program=nodes, base_dir=bdir, source=fname)
        s1 = json.dumps(ir.asset_to_json(a), sort_keys=True)
        a2 = ir.asset_from_json(json.loads(s1))
        s2 = json.dumps(ir.asset_to_json(a2), sort_keys=True)
        _check(f"asset round-trip {shape}", s1 == s2)
        _check(f"asset non-trivial {shape}",
               a.parts and a.joints and a.edges,
               f"parts={len(a.parts)} joints={len(a.joints)}")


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
        _check(f"purity owner {shape}",
               {ir.flat_name(p.id): ir.flat_name(p.owner)
                for p in a.parts if p.owner}
               == dict(flat.assembly_part_owner))

        def jrow(j):    # the fields projection may rename
            return (j["name"], j["kind"], j.get("part"), j.get("parent"),
                    j.get("dof") or None)
        _check(f"purity joints {shape}",
               [(ir.flat_name(j.id), j.kind, ir.flat_name(j.part),
                 ir.flat_name(j.parent), ir.flat_name(j.dof))
                for j in a.joints]
               == [jrow(j) for j in flat.assembly_joints])

        _check(f"purity edges {shape}",
               [(e.kind, ir.flat_name(e.child), ir.flat_name(e.parent),
                 ir.flat_name(e.part), ir.flat_name(e.host_part))
                for e in a.edges]
               == [(e.kind, e.child, e.parent, e.part, e.host_part)
                   for e in flat.assembly_edges])

        _check(f"purity finishes {shape}",
               [ir.geo_to_json(E._ns_finish(f, ir.flat_name)) for f in a.finishes]
               == [ir.geo_to_json(f) for f in flat.assembly_finishes])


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
  part base = cube (0.2, 0.2, 0.05) |> move (0, 0, 0.025)
  part rotor = cyl radius:0.04 height:0.08 |> move (0, 0, 0.05)
  part beacon = sphere 0.03 |> move (0.08, 0, 0.05)
  anchor mast = axis (segment (0, 0, 0.05) (0, 0, 0.13))
  joint whirl = hinge of rotor to:mast -> a = spin
  joint blink = hinge of beacon to:mast -> b = spin * 2
}
"""
# same program, independent statements reordered
_REORDER_B = """
gizmo = shape {
  param spin: angle in 0..tau = 0
  part beacon = sphere 0.03 |> move (0.08, 0, 0.05)
  part rotor = cyl radius:0.04 height:0.08 |> move (0, 0, 0.05)
  part base = cube (0.2, 0.2, 0.05) |> move (0, 0, 0.025)
  anchor mast = axis (segment (0, 0, 0.05) (0, 0, 0.13))
  joint blink = hinge of beacon to:mast -> b = spin * 2
  joint whirl = hinge of rotor to:mast -> a = spin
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
#  6. wire version gate                                                        #
# --------------------------------------------------------------------------- #
def test_version_gate():
    try:
        ir.asset_from_json({"aitna_ir": 999, "shape": "x"})
        _check("wire version gate", False, "accepted version 999")
    except ValueError:
        _check("wire version gate", True)


def main():
    for t in (test_geo_codec, test_asset_roundtrip, test_projection_purity,
              test_completeness, test_stable_ids, test_version_gate):
        print(f"-- {t.__name__}")
        t()
    n = len(_FAILS)
    print(f"asset IR tests: {'ALL PASSED' if not n else str(n) + ' FAILED'}")
    return 1 if n else 0


if __name__ == "__main__":
    raise SystemExit(main())
