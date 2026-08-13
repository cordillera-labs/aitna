"""B-CARRY contact-rule measurement. Runs under Blender:

    blender -b -P tools/measure_carry.py -- . OUT.jsonl \\
        aitna/eval/programs/*.aitna aitna/assets/lib/*.aitna aitna/gallery/*.aitna

It enumerates EVERY (joint, unparented candidate part) pair in each asset and
records the geometry each candidate rule reads. It changes no shipped code.

WHY THIS IS COMMITTED. `TECH_DEBT.md` ("B-CARRY still reads seven hosts as
riders") obliges any replacement predicate to be graded on the SAME 661-pair
table this produces, and to keep all 5 true positives. An acceptance rule that
names an artifact nobody can rebuild is not an acceptance rule.

The whole-corpus sweep (293 files) takes tens of minutes and writes about
600 kB of JSONL. That output is DERIVED and is not committed; this file and
`tools/carry_labels.py` are what cannot be regenerated — the labels are a
reading of each asset's source, not a measurement.

COLUMNS. `shipped` is the rule `realize.py::carry_advisories` runs today,
assembled from that module's own helpers, so the table always grades a
replacement against the rule in the tree. The columns after it are CONTINUOUS
readings of the same pair — `vol_frac` (how much of the rotor's SOLID lies
inside the candidate's convex hull, on a grid), `hull_frac` and
`hull_area_frac` (the same question read on the rotor's vertices and on its
surface), `hull_centroid` / `hull_acentroid` with their signed clearances, and
`pivot_d` / `pivot_in_cand_hull` / `axis_frac` (where the joint's own pivot and
travel line sit in the candidate). A threshold must be READ OFF the table as a
gap between two populations, not fitted to the false positives.

Read the results with `tools/carry_labels.py`: join on
(asset, joint, candidate), then count true positives kept, false positives
removed, and false negatives introduced, per candidate rule. Two rules were
killed by exactly this table on 2026-08-08 — a z-span fraction and a
dimensionless ratio against a local length — because the true-positive band
lies INSIDE the false-positive band. See `RESEARCH.md`, "A scale-relative
contact ratio does not separate B-CARRY's populations".
"""
import json
import os
import sys
import traceback

argv = sys.argv[sys.argv.index("--") + 1:]
REPO, OUT = argv[0], argv[1]
FILES = argv[2:]
sys.path.insert(0, REPO)

import bpy                                                        # noqa: E402
from mathutils import Vector, Matrix                              # noqa: E402
from aitna.bpy import render as RN                                # noqa: E402
from aitna.bpy import realize as R                                # noqa: E402
from aitna.bpy import evaluator as E                              # noqa: E402
from aitna import relation_resolution                             # noqa: E402
from aitna.checker import scan_suppressions                       # noqa: E402
from aitna.parser_postfreeze import parse                         # noqa: E402

KS = [0.0003, 0.001, 0.003, 0.01, 0.03, 0.1, 0.3, 1.0]


# ---- AF-12's predicate, copied verbatim for the interaction column ----------
AXISYM_TOL_FRAC = 0.03
_AXISYM_ANGLES = (0.7, 1.9)
_AXISYM_SAMPLES = 600


def _line_hits_box(p0, d, mn, mx):
    t0, t1 = -1e30, 1e30
    for i in range(3):
        if abs(d[i]) < 1e-9:
            if p0[i] < mn[i] or p0[i] > mx[i]:
                return False
            continue
        a, b = (mn[i] - p0[i]) / d[i], (mx[i] - p0[i]) / d[i]
        lo, hi = (a, b) if a <= b else (b, a)
        t0, t1 = max(t0, lo), min(t1, hi)
        if t0 > t1:
            return False
    return True


def _axisymmetric(o, pivot, axis, tol_frac=AXISYM_TOL_FRAC):
    a = Vector(axis)
    a = a.normalized() if a.length > 1e-9 else Vector((0, 0, 1))
    p0 = Vector(pivot)
    data = getattr(o, "data", None)
    if data is None or not getattr(data, "vertices", None):
        return False
    mw = o.matrix_world
    rel = [(mw @ v.co) - p0 for v in data.vertices]
    radial = [(d - a * d.dot(a)) for d in rel]
    Rr = max((r.length for r in radial), default=0.0)
    if Rr < 1e-9:
        return True
    idx = list(range(len(rel)))
    if len(idx) > _AXISYM_SAMPLES:
        step = len(idx) / _AXISYM_SAMPLES
        idx = [int(k * step) for k in range(_AXISYM_SAMPLES)]
    bvh = R._bvh_world(o)
    lim = tol_frac * Rr
    for th in _AXISYM_ANGLES:
        rot = Matrix.Rotation(th, 4, a)
        for i in idx:
            if radial[i].length < 0.05 * Rr:
                continue
            q = p0 + (rot @ rel[i])
            hit = bvh.find_nearest(q)
            if hit is None or hit[3] is None or hit[3] > lim:
                return False
    return True


def _carries_a_chain(o, j, all_joints):
    a = Vector(j["axis"])
    a = a.normalized() if a.length > 1e-9 else Vector((0, 0, 1))
    p0 = Vector(j["pivot"])
    mn, mx = R._world_bbox(o)
    corners = [Vector((x, y, z)) - p0
               for x in (mn.x, mx.x) for y in (mn.y, mx.y) for z in (mn.z, mx.z)]
    hs = [c.dot(a) for c in corners]
    Rr = max((c - a * c.dot(a)).length for c in corners)
    h0 = min(hs)
    for jo in all_joints:
        if jo.get("name") == j.get("name"):
            continue
        d = Vector(jo["pivot"]) - p0
        h = d.dot(a)
        if (d - a * h).length <= Rr + 1e-6 and h >= h0 - 1e-6:
            return True
    return False


def _explicit_hosts(sd):
    hosts = {}
    try:
        for child, host in E._full_assembly_graph(
                sd, {}, RN.PROGRAM, RN.BASE_DIR).attach_parent.items():
            if host:
                hosts[child] = host
    except Exception:
        pass
    try:
        rel = relation_resolution.analyze_shape_relations(sd)
        for part, _node, host in rel.opaque_attach_warnings:
            hosts.setdefault(part, host)
        for part, hs in relation_resolution.stamped_host_parts(sd).items():
            for host in sorted(hs):
                hosts.setdefault(part, host)
    except Exception:
        pass
    return hosts


# ---- the SOLID columns: convex hull, centroid, pivot anchor ----------------
# `TECH_DEBT.md` ("B-CARRY still reads seven hosts as riders") names the exit:
# replace the XY box containment of `_wraps_footprint` with a SOLID test. A box
# cannot express "the rotor turns INSIDE the candidate" when either part
# protrudes on one axis, and all seven residual false positives do protrude.
# These columns are CONTINUOUS on purpose — a threshold must be read off the
# table as a gap between two populations, not fitted to the seven.
_HULL_SAMPLES = 600
_AXIS_SAMPLES = 9
_GRID = 14


def _pose_verts(o, zero_dof):
    """The part's vertices in world space at the pose the shipped rule reads.
    `zero_dof` drops the parent chain through `matrix_basis`, the same reading
    `realize.py::_zero_dof_bbox` makes of the rotor on a chain of hinges."""
    data = getattr(o, "data", None)
    if data is None or not getattr(data, "vertices", None):
        return []
    m = o.matrix_basis if zero_dof else o.matrix_world
    return [m @ v.co for v in data.vertices]


def _stride(seq, limit):
    """A fixed-stride sample of `seq`, the sampling `_axisymmetric` uses."""
    if len(seq) <= limit:
        return list(seq)
    step = len(seq) / limit
    return [seq[int(k * step)] for k in range(limit)]


def _pose_tris(o, zero_dof):
    """Surface sample points with their weights, in world space at the pose the
    shipped rule reads: for each TRIANGLE of the evaluated mesh, its three
    vertices and its centroid, each carrying a quarter of the triangle's area.

    A VERTEX sample is not a reading of the solid: a box contributes 8 corners
    and a 48-facet handle contributes 96, so a small protruding feature
    outvotes the whole body. A CENTROID sample is not one either: a lathed disc
    carries its top as one ngon whose centroid sits on the axis, and Blender
    fans that ngon into triangles that keep a centroid near the axis. Both
    readings put `radar_sentry`'s 29 cm turntable inside a 3.5 cm mast — 74% by
    polygon centroid, 31% by triangle centroid. The four points per triangle
    hold the sample on the surface it measures."""
    dg = bpy.context.evaluated_depsgraph_get()
    ev = o.evaluated_get(dg)
    me = ev.to_mesh()
    me.calc_loop_triangles()
    m = o.matrix_basis if zero_dof else ev.matrix_world
    out = []
    for t in me.loop_triangles:
        vs = [m @ me.vertices[i].co for i in t.vertices]
        w = t.area / 4.0
        out.append(((vs[0] + vs[1] + vs[2]) / 3, w))
        for v in vs:
            out.append((v, w))
    ev.to_mesh_clear()
    return out


def _pose_bvh(o, zero_dof):
    """A BVH of the part's own evaluated mesh, at the pose the shipped rule
    reads."""
    from mathutils.bvhtree import BVHTree
    dg = bpy.context.evaluated_depsgraph_get()
    ev = o.evaluated_get(dg)
    me = ev.to_mesh()
    m = o.matrix_basis if zero_dof else ev.matrix_world
    verts = [m @ v.co for v in me.vertices]
    polys = [tuple(p.vertices) for p in me.polygons]
    ev.to_mesh_clear()
    return BVHTree.FromPolygons(verts, polys)


def _solid_points(o, zero_dof, n=_GRID):
    """Points of a regular grid inside the part's own SOLID, in world space at
    the pose the shipped rule reads.

    This is the sample a fraction "how much of the rotor lies inside the
    candidate" must use. A surface sample answers a different question and a
    vertex sample answers the tessellation. The grid holds the cell centres of
    an n³ lattice over the part's box, kept when the parity ray says the point
    is in the part."""
    bvh = _pose_bvh(o, zero_dof)
    mn, mx = (R._zero_dof_bbox(o) if zero_dof else R._world_bbox(o))
    out = []
    for i in range(n):
        for jj in range(n):
            for k in range(n):
                p = Vector((mn.x + (mx.x - mn.x) * (i + 0.5) / n,
                            mn.y + (mx.y - mn.y) * (jj + 0.5) / n,
                            mn.z + (mx.z - mn.z) * (k + 0.5) / n))
                if _in_hull(bvh, p):
                    out.append(p)
    return out


def _hull_bvh(o):
    """A world-space BVH of the part's CONVEX HULL.

    `bmesh.ops.convex_hull` builds the hull from the evaluated mesh's world
    vertices; the interior and unused geometry it reports is deleted, so the
    tree holds the hull surface alone."""
    import bmesh
    from mathutils.bvhtree import BVHTree
    dg = bpy.context.evaluated_depsgraph_get()
    ev = o.evaluated_get(dg)
    me = ev.to_mesh()
    mw = ev.matrix_world
    bm = bmesh.new()
    for v in me.vertices:
        bm.verts.new(mw @ v.co)
    ev.to_mesh_clear()
    bm.verts.ensure_lookup_table()
    res = bmesh.ops.convex_hull(bm, input=bm.verts[:],
                                use_existing_faces=False)
    junk = list({g for k in ("geom_interior", "geom_unused", "geom_holes")
                 for g in res.get(k, [])})
    if junk:
        bmesh.ops.delete(bm, geom=junk, context="VERTS")
    bm.verts.ensure_lookup_table()
    bm.faces.ensure_lookup_table()
    for i, v in enumerate(bm.verts):
        v.index = i
    verts = [v.co.copy() for v in bm.verts]
    polys = [tuple(v.index for v in f.verts) for f in bm.faces]
    bm.free()
    if not polys:
        return None
    return BVHTree.FromPolygons(verts, polys)


def _in_hull(bvh, p):
    """Is the world point inside the hull? A parity ray test — the pattern
    `realize.py::_inside` uses, cast along +Z and counting the crossings."""
    if bvh is None:
        return False
    d = Vector((0, 0, 1))
    hits, cur = 0, p.copy()
    for _ in range(64):
        loc = bvh.ray_cast(cur, d)[0]
        if loc is None:
            break
        hits += 1
        cur = loc + d * 1e-4
    return hits % 2 == 1


def _signed_clearance(bvh, p):
    """The distance from the point to the hull surface, POSITIVE inside."""
    if bvh is None:
        return None
    hit = bvh.find_nearest(p)
    if hit is None or hit[3] is None:
        return None
    return hit[3] if _in_hull(bvh, p) else -hit[3]


def measure(path, sink):
    RN.BASE_DIR = os.path.dirname(os.path.abspath(path))
    RN.MAIN_SHAPE = os.path.splitext(os.path.basename(path))[0]
    src = open(path).read()
    nodes = parse(src)
    RN.PROGRAM = nodes
    sd = RN.main_shape(nodes)
    RN.clear_scene()
    objs, _rig = RN.build(nodes, {})
    all_joints = E.eval_joints(sd, {}, RN.PROGRAM, RN.BASE_DIR)
    chan = {a["name"] for a in E.shape_animations(sd, RN.PROGRAM, RN.BASE_DIR)}
    std = {j["name"] for j in all_joints
           if j["name"] in chan or j.get("dof") in chan}
    hosts = _explicit_hosts(sd)
    sup = scan_suppressions(src)
    plines = RN._part_lines(src)
    by = {o.name: o for o in objs}
    trees = {}
    hulls = {}

    def tree(o):
        t = trees.get(o.name)
        if t is None:
            t = trees[o.name] = R._bvh_world(o)
        return t

    def hull(o):
        if o.name not in hulls:
            hulls[o.name] = _hull_bvh(o)
        return hulls[o.name]

    def diag(o):
        mn, mx = R._world_bbox(o)
        return (mx - mn).length

    for j in all_joints:
        tgt = by.get(j["part"])
        if tgt is None:
            continue
        tmn, tmx = R._world_bbox(tgt)
        eps = max(0.02, (tmx.z - tmn.z) * 0.5)
        tcz = (tmn.z + tmx.z) / 2
        tdiag = diag(tgt)
        # the SHIPPED rule reads the rotor at zero DOF on a chain of hinges
        zdof = bool(R._hinge_chain(j, all_joints))
        smn, smx = (R._zero_dof_bbox(tgt) if zdof else (tmn, tmx))
        stcz = (smn.z + smx.z) / 2
        rverts = rfaces = rsolid = None
        for o in objs:
            if o is tgt or o.parent is not None:
                continue
            mn, mx = R._world_bbox(o)
            cx, cy = (mn.x + mx.x) / 2, (mn.y + mx.y) / 2
            in_foot = (tmn.x - 1e-4 <= cx <= tmx.x + 1e-4 and
                       tmn.y - 1e-4 <= cy <= tmx.y + 1e-4)
            above = (mn.z + mx.z) / 2 > tcz
            rises = mx.z > tmx.z - eps
            touching = mn.z <= tmx.z + eps
            current = bool(in_foot and above and rises and touching)
            gap = mn.z - tmx.z
            cdiag = diag(o)
            L = min(cdiag, tdiag) or 1e-12
            ratio = gap / L
            # ---- the SHIPPED rule, from `realize`'s own helpers ------------
            # `carry_advisories` in one expression, on this one pair. The
            # column must fire exactly where the shipped advisory fires.
            shipped = bool(
                not hosts.get(o.name)
                and (smn.x - 1e-4 <= cx <= smx.x + 1e-4)
                and (smn.y - 1e-4 <= cy <= smx.y + 1e-4)
                and (mn.z + mx.z) / 2 > stcz
                and R._carry_contact((mn, mx), (smn, smx))
                and not R._wraps_footprint((mn, mx), (smn, smx)))
            if shipped and j.get("kind") == "hinge":
                try:
                    if (not R._carries_a_chain(o, j, all_joints)
                            and R._line_hits_box(Vector(j["pivot"]),
                                                 Vector(j["axis"]), mn, mx)
                            and R._axisymmetric(o, j["pivot"], j["axis"])):
                        shipped = False           # a bearing
                except Exception:
                    pass
            # only pay the BVH / hull / axisym cost where a rule could
            # plausibly fire — and ALWAYS where the shipped rule fires
            interesting = (shipped or current
                           or (in_foot and above and ratio <= max(KS)))
            tris = None
            axisym = chain = straddle = None
            if interesting:
                try:
                    tris = len(tree(o).overlap(tree(tgt)))
                except Exception:
                    tris = -1
                try:
                    straddle = bool(_line_hits_box(Vector(j["pivot"]),
                                                   Vector(j["axis"]), mn, mx))
                    chain = bool(_carries_a_chain(o, j, all_joints))
                    axisym = bool(straddle and _axisymmetric(o, j["pivot"], j["axis"]))
                except Exception:
                    pass
            # ---- the solid columns ----------------------------------------
            hull_frac = hull_cent = hull_cent_d = None
            hull_area = hull_acent = hull_acent_d = vol_frac = None
            pivot_d = pivot_hull = axis_frac = None
            if interesting:
                try:
                    ch = hull(o)
                    if rverts is None:
                        rverts = _stride(_pose_verts(tgt, zdof), _HULL_SAMPLES)
                    if rverts:
                        ins = sum(1 for p in rverts if _in_hull(ch, p))
                        hull_frac = ins / len(rverts)
                        cen = sum(rverts, Vector((0, 0, 0))) / len(rverts)
                        hull_cent = _in_hull(ch, cen)
                        hull_cent_d = _signed_clearance(ch, cen)
                    if rsolid is None:
                        rsolid = _solid_points(tgt, zdof)
                    if rsolid:
                        vol_frac = (sum(1 for p in rsolid if _in_hull(ch, p))
                                    / len(rsolid))
                    if rfaces is None:
                        rfaces = _stride(_pose_tris(tgt, zdof),
                                         _HULL_SAMPLES * 4)
                    tot = sum(a for _c, a in rfaces)
                    if tot > 0:
                        hull_area = sum(a for c, a in rfaces
                                        if _in_hull(ch, c)) / tot
                        ac = sum((c * a for c, a in rfaces),
                                 Vector((0, 0, 0))) / tot
                        hull_acent = _in_hull(ch, ac)
                        hull_acent_d = _signed_clearance(ch, ac)
                    piv = Vector(j["pivot"])
                    hit = tree(o).find_nearest(piv)
                    if hit is not None and hit[3] is not None:
                        pivot_d = hit[3] / (cdiag or 1e-12)
                    pivot_hull = _in_hull(ch, piv)
                    if j.get("kind") in ("slide", "travel"):
                        # the rotor's travel is along (pivot, axis); sample the
                        # segment the rotor's own extent spans on that line
                        a = Vector(j["axis"])
                        a = (a.normalized() if a.length > 1e-9
                             else Vector((0, 0, 1)))
                        hsv = [(Vector((x, y, z)) - piv).dot(a)
                               for x in (smn.x, smx.x) for y in (smn.y, smx.y)
                               for z in (smn.z, smx.z)]
                        lo, hi = min(hsv), max(hsv)
                        n = _AXIS_SAMPLES
                        pts = [piv + a * (lo + (hi - lo) * k / (n - 1))
                               for k in range(n)]
                        axis_frac = (sum(1 for p in pts if _in_hull(ch, p))
                                     / len(pts))
                except Exception:
                    pass
            ln = plines.get(o.name, 0)
            sink.write(json.dumps({
                "asset": os.path.basename(path),
                "path": path,
                "joint": j["name"], "kind": j.get("kind"), "rotor": j["part"],
                "cand": o.name,
                "tier_std": j["name"] in std,
                "gap": gap, "cand_diag": cdiag, "rotor_diag": tdiag,
                "L": L, "ratio": ratio,
                "eps": eps,
                "in_foot": in_foot, "above": above, "rises": rises,
                "touching": touching,
                "current": current,
                "shipped": shipped, "zero_dof": zdof,
                "shipped_bb": [list(smn), list(smx)],
                "hull_frac": hull_frac, "hull_area_frac": hull_area,
                "vol_frac": vol_frac,
                "hull_acentroid": hull_acent,
                "hull_acentroid_d": hull_acent_d,
                "hull_centroid": hull_cent, "hull_centroid_d": hull_cent_d,
                "pivot_d": pivot_d, "pivot_in_cand_hull": pivot_hull,
                "axis_frac": axis_frac,
                "exact": (None if tris is None else tris >= 2),
                "tris": tris,
                "cand_bb": [list(mn), list(mx)],
                "rotor_bb": [list(tmn), list(tmx)],
                "mounted": hosts.get(o.name),
                "af12_straddle": straddle, "af12_axisym": axisym,
                "af12_chain": chain,
                "suppressed": bool(sup.covers("B-CARRY", ln)),
            }) + "\n")


def run():
    with open(OUT, "w") as sink:
        for i, f in enumerate(FILES):
            try:
                measure(f, sink)
                print(f"[{i+1}/{len(FILES)}] OK   {f}", flush=True)
            except Exception as exc:
                print(f"[{i+1}/{len(FILES)}] FAIL {f}: {exc}", flush=True)
                traceback.print_exc()
            sink.flush()


run()
