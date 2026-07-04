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


def run_job(job):
    t0 = time.time()
    src, out = job["src"], job["out"]
    RD.BASE_DIR = os.path.dirname(os.path.abspath(src))
    nodes = parse(open(src).read())
    RD.PROGRAM = nodes
    sd = _pick_shape(nodes, src, job.get("shape"))
    RD.MAIN_SHAPE = sd.name
    RD.clear_scene()
    objs, _rig = RD.build(nodes, job.get("params") or {})
    EX.export(out, sd.name, anim=False)
    return {"ok": True, "shape": sd.name, "parts": len(objs),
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
