"""Warm Blender worker for the aitna IDE service (aitna/service.py).

Runs INSIDE Blender (launched once by the service, kept warm — the
WARM_BLENDER_DESIGN pattern applied to the IDE loop). Protocol: one JSON job
per stdin line, one `@@RESULT {json}` line per job on stdout (Blender build
chatter also lands on stdout, so results are prefix-framed):

  {"src": "/abs/file.aitna", "shape": "name"|null, "out": "/abs/out.glb"}
    → @@RESULT {"ok": true, "parts": N, "ms": 1234}
    → @@RESULT {"ok": false, "error": "..."}

Each job resets the scene (read_factory_settings keeps RSS flat — verified in
the forge optimizer's warm server), rebuilds the asset at rest, and exports a
STATIC GLB (no animation): the IDE client drives part matrices itself from the
canonical IR via the rigmath pose engine, so meshes only need dof-0 vertex data
and part-named nodes. Never exits on a job error — the service owns lifecycle.
"""
import json
import os
import re
import sys
import time
import traceback

import bpy

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(os.path.dirname(HERE))
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

from aitna.parser import parse                       # noqa: E402
from aitna import ast as A                           # noqa: E402
from aitna import ir as AIR                          # noqa: E402
from aitna import modules as MOD                     # noqa: E402
from aitna.bpy import render as RD                   # noqa: E402
from aitna.bpy import export as EX                   # noqa: E402


def _respond(payload):
    sys.stdout.write("@@RESULT " + json.dumps(payload) + "\n")
    sys.stdout.flush()


def _pick_shape(nodes, src, want):
    shapes = [n for n in nodes if isinstance(n, A.ShapeDef)]
    if not shapes:
        raise ValueError("no shape in file")
    if want:
        for n in shapes:
            if n.name == want:
                return n
        raise ValueError(f"shape '{want}' not in file")
    stem = os.path.splitext(os.path.basename(src))[0]
    return next((n for n in shapes if n.name == stem), shapes[-1])


def run_synth(job):
    """`op:synthesize` — the face-paint reverse lookup. Given a world hit point on a
    part, return the ranked candidate selectors (synth.synthesize does its own eval +
    realize, so this needs Blender). No export; no GLB."""
    t0 = time.time()
    src = job["src"]
    from aitna.bpy import synth as SY
    RD.BASE_DIR = os.path.dirname(os.path.abspath(src))
    with MOD.source_overlays(job.get("overlay_root") or RD.BASE_DIR,
                             job.get("overlays") or {}):
        nodes = parse(open(src).read())
        RD.PROGRAM = nodes
        sd = _pick_shape(nodes, src, job.get("shape"))
        RD.MAIN_SHAPE = sd.name
        normal = job.get("normal")
        cands = SY.synthesize(
            sd, job.get("params") or {}, job["part"], tuple(job["point"]),
            normal=tuple(normal) if normal else None,
            program=nodes, base_dir=RD.BASE_DIR)
    return {"ok": True, "shape": sd.name, "candidates": cands,
            "ms": int((time.time() - t0) * 1000)}


def run_job(job):
    if job.get("op") == "synthesize":
        return run_synth(job)
    t0 = time.time()
    src, out = job["src"], job["out"]
    RD.BASE_DIR = os.path.dirname(os.path.abspath(src))
    with MOD.source_overlays(job.get("overlay_root") or RD.BASE_DIR,
                             job.get("overlays") or {}):
        nodes = parse(open(src).read())
        RD.PROGRAM = nodes
        sd = _pick_shape(nodes, src, job.get("shape"))
        RD.MAIN_SHAPE = sd.name
        RD.clear_scene()
        objs, _rig = RD.build(nodes, job.get("params") or {})
        asset = AIR.compile_ir(sd, dict(job.get("params") or {}), program=nodes,
                               base_dir=RD.BASE_DIR, source=src)
    flat_to_id = {AIR.flat_name(p.id): p.id for p in asset.parts}
    for obj in objs:
        flat = re.sub(r"\.\d+$", "", obj.name)
        part_id = flat_to_id.get(flat)
        if not part_id:
            continue
        obj["aitna_part_id"] = part_id
        obj["aitna_part_flat"] = flat
    EX.export(out, sd.name, anim=False)
    # Contiguity review: the piece-count stat + the standard-tier relation advisories
    # (B-FLOAT — a part floating free of everything with no attach/joint). One contact
    # pass feeds both. B-LOOSE stays intensive-only (too noisy for live editing).
    an = RD._contact_analysis(objs)
    advisories = RD.relation_advisories(sd, objs, intensive=False, analysis=an)
    # B-FINISH-EMPTY advisories from this build's apply_finishes — a finish (often a
    # freshly synthesized selector) that resolved to zero faces painted nothing. Surface
    # them so a dead selector isn't silent in the live editor. (ide_worker doesn't run the
    # full geo_review, so without this NO B-* reaches the IDE — see IDE_BACKLOG.)
    return {"ok": True, "shape": sd.name, "parts": len(objs),
            "pieces": an["pieces"], "islands": an["islands"],
            "advisories": advisories,
            "ms": int((time.time() - t0) * 1000),
            "finish_miss": list(RD.FINISH_MISS)}


def main():
    _respond({"ok": True, "ready": True})
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            job = json.loads(line)
            if job.get("quit"):
                break
            _respond(run_job(job))
        except Exception as e:                        # noqa: BLE001 — worker must survive
            traceback.print_exc()
            _respond({"ok": False, "error": f"{type(e).__name__}: {e}"})


if __name__ == "__main__":
    main()
