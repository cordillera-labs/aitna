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

    def tree(o):
        t = trees.get(o.name)
        if t is None:
            t = trees[o.name] = R._bvh_world(o)
        return t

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
            # only pay the BVH / axisym cost where a rule could plausibly fire
            interesting = current or (in_foot and above and ratio <= max(KS))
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
