"""The four walkers of the corpus, and the two that the symmetry plan rebuilds.

Run from the repo root, with a release build of the CLI (about 3 minutes, most of it
the hexapod): python3 agent-plans/attachments/2026-07-26-symmetry/gaits.py
"""
import sys, os, math, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); from feet import *
P = "aitna/eval/programs/"
def low(v): return v[v[:, 2] <= v[:, 2].min() + 0.004].mean(0)
def tip(v, ax=0):
    r = np.linalg.norm(v[:, :2], axis=1); return v[r > r.max() - 0.01].mean(0)
def each(match):
    return lambda parts: [low(parts[k]) for k in sorted(parts) if match in k]
def pair(parts):
    v = parts["legs"]; return [v[v[:, 0] > 0].mean(0), v[v[:, 0] < 0].mean(0)]
def octo(parts):
    r = []
    for k in sorted(parts):
        if "limb" in k:
            v = parts[k]; r.append(low(v))
    return r
if __name__ == "__main__":
    report("strider_body", foot_tracks(P + "strider_body.aitna", "hip_swing", each("shin"), 16, (-.5, .5)))
    s = open(P + "millipede_drone.aitna").read().replace("part legs = map(count: segments)", "part legs = map(count: 1)").replace("thigh ∪ shin ∪ foot", "foot")
    t = P + "_tmp_millipede_pair.aitna"; open(t, "w").write(s)
    try: report("millipede_drone, one pair", foot_tracks(t, "gait", pair))
    finally: os.unlink(t)
    report("octopod_strider", foot_tracks(P + "octopod_strider.aitna", "phase", octo))
    here = os.path.dirname(os.path.abspath(__file__)) + "/"
    report("strider_walks", foot_tracks(here + "strider_walks.aitna", "gait", each("shin")))
    report("millipede_declared", foot_tracks(here + "millipede_declared.aitna", "gait", each("limb")))
    report("hexapod", foot_tracks(P + "hexapod.aitna", "drive", each("__sole"), 8))
