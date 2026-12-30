"""Warm Blender worker for the aitna IDE service (aitna/service.py).

Runs INSIDE Blender (launched once by the service, kept warm — the
WARM_BLENDER_DESIGN pattern applied to the IDE loop). Protocol: one JSON job
per stdin line, one `@@RESULT {json}` line per job on stdout (Blender build
chatter also lands on stdout, so results are prefix-framed):

  {"src": "/abs/file.aitna", "shape": "name"|null, "out": "/abs/out.glb"}
    → @@RESULT {"ok": true, "parts": N, "ms": 1234}
    → @@RESULT {"ok": false, "error": "..."}

Each job resets the scene (read_factory_settings keeps RSS flat — verified in
a warm build server), rebuilds the asset at rest, and exports a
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

from aitna.parser_postfreeze import parse  # noqa: E402
from aitna import ast as A                           # noqa: E402
from aitna import ir as AIR                          # noqa: E402
from aitna import modules as MOD                     # noqa: E402
from aitna import picks as PK                       # noqa: E402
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


def _program(text, src, job):
    """`(program, shape, numbers)` of a job, with its picks in place (`aitna/picks.py`)."""
    nodes = parse(text)
    name = _pick_shape(nodes, src, job.get("shape")).name
    nodes, numbers = PK.prepare(nodes, RD.BASE_DIR, name, job.get("params"))
    return nodes, _pick_shape(nodes, src, name), numbers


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
        nodes, sd, params = _program(open(src).read(), src, job)
        RD.PROGRAM = nodes
        RD.MAIN_SHAPE = sd.name
        normal = job.get("normal")
        cands = SY.synthesize(
            sd, params, job["part"], tuple(job["point"]),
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
        src_text = open(src).read()
        nodes, sd, params = _program(src_text, src, job)
        RD.PROGRAM = nodes
        RD.MAIN_SHAPE = sd.name
        geo_tier = job.get("geo_tier") or "standard"
        if geo_tier not in ("standard", "animation", "mechanism"):
            raise ValueError(f"unknown physical review tier {geo_tier!r}")
        RD.NOT_RUN.clear()
        # W-DETACH builds the model once for each sample, so it runs before the
        # build that this job keeps.
        detached = ([] if geo_tier == "standard" else RD.unsuppressed(
            RD.detach_advisories(sd, nodes, params), src_text))
        RD.clear_scene()
        objs, _rig = RD.build(nodes, params)
        # this build's silently-dropped parts (build() clears EVAL_SKIPS at its start,
        # then populates it) — capture before compile_ir runs its own eval pass.
        build_skips = list(RD.E.EVAL_SKIPS)
        asset = AIR.compile_ir(sd, dict(params), program=nodes,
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
    # Full build-time diagnostics for the editor at the explicitly selected
    # physical-review rung. Standard covers the rest pose; animation sweeps the
    # declared motion; mechanism checks the reachable DOF domain. PLUS
    # this build's EVAL_SKIPS (parts silently dropped at eval, e.g. `attach` onto an
    # un-chartable face → a whole part vanishes while the static check stays green). One
    # contact pass feeds geo_review's relation advisory AND the piece-count stat.
    # (I-LOOSE stays intensive-only — too noisy for live editing.)
    an = RD._contact_analysis(objs)
    advisories = detached + RD.geo_review(sd, src_text, objs, geo_tier, analysis=an)
    for (shp, part), err in {(s, p): e for s, p, e in build_skips}.items():
        advisories.append({"code": "E-DROP", "parts": [part],
                           "msg": f"part '{part}' dropped at eval — {err}"})
    for a in advisories:           # the stage is metadata, not part of the code
        a["stage"] = "build" if a["code"] == "E-DROP" else "review"
    return {"ok": True, "shape": sd.name, "parts": len(objs),
            "pieces": an["pieces"], "islands": an["islands"],
            "advisories": advisories, "lint_tier": geo_tier,
            "not_run": list(RD.NOT_RUN),
            "ms": int((time.time() - t0) * 1000)}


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
