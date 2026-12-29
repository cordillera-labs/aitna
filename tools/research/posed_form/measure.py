"""The tables of the experiment: `[KEYS=25] python measure.py CASE OUT.json [threads]`.

The morphs are fitted at KEYS poses of the loop. Each error is measured at poses that
lie BETWEEN the fitted ones, where a player interpolates."""
import json, multiprocessing, os, sys, time
os.environ["OPENBLAS_NUM_THREADS"] = "1"          # a fork needs a BLAS with no threads
from concurrent.futures import ProcessPoolExecutor
import numpy as np
import shapes
from form import extract
from lower import Glb, errors

POSES = int(os.environ.get("KEYS", 25))
BETWEEN = (np.arange(0, POSES, 2) + 0.5) / POSES
F = G = None


def left_over(a):
    return G[a[0]].step(a[1])


def one(a):
    """Every file at one time, against one extraction."""
    t, rows = a
    q = F.pose(t)
    exact = extract(F, q, F.h, *F.bounds)
    return [errors(F, G[i].cut(m).at(t), G[i].t, q, exact) for i, m in rows]


def table(form, files, morphs, jobs):
    """`files` is a list of dict(reach=, bones=): each gives one skin."""
    global F, G
    F, fork = form, multiprocessing.get_context("fork")      # F and G go along
    zero = np.zeros(len(F.joints))
    v, t = extract(F, zero, F.h, *F.bounds)
    G = [Glb(F, v, t, 0, POSES, **f) for f in files]
    rows = [(i, m) for i in range(len(G)) for m in morphs]
    with ProcessPoolExecutor(jobs, fork) as ex:
        steps = list(ex.map(left_over, [(i, x) for i in range(len(G)) for x in G[0].key[:-1]]))
    for i, g in enumerate(G):
        g.fit(max(morphs), steps[i * POSES:(i + 1) * POSES])
    with ProcessPoolExecutor(jobs, fork) as ex:
        per = list(ex.map(one, [(x, rows) for x in BETWEEN]))
    diag = float(np.linalg.norm(np.ptp(v, 0)))
    floor = errors(F, v, t, zero, extract(F, zero, F.h, *F.bounds))["way"]
    out = dict(form=F.name, k=F.k, verts=len(v), tris=len(t), diag=diag, eps=1e-4 * diag, floor=floor, rows=[])
    for n, (i, m) in enumerate(rows):
        r = {k: float(max(p[n][k] for p in per)) for k in per[0][n]}
        r["mean"] = float(np.mean([p[n]["mean"] for p in per]))
        r["by_pose"] = [float(p[n]["seen"]) for p in per]
        out["rows"].append(dict(files[i], morphs=m, bones=int((G[i].w.max(0) > 0).sum()), **r))
        print("%-22s morphs %2d | seen %6.2f  vertex %6.2f  p99.9 %6.2f  mean %5.3f mm" % (
            files[i], m, *(1e3 * r[k] for k in ("seen", "vert", "p999", "mean"))), flush=True)
    print("eps %.2f mm, mesh floor %.2f mm, %d vertices" % (out["eps"] * 1e3, floor * 1e3, len(v)), flush=True)
    return out


CASES = {"elbow": ("elbow", [dict(reach=1.0), dict(reach=0.1)], (0, 1, 2, 4, 8)),
         "tail": ("tail", [dict(reach=1.0), dict(reach=0.1)], (0, 1, 2, 4, 8)),
         "stalk": ("stalk", [dict(reach=1.0), dict(reach=0.1)], (0, 1, 2, 4, 8)),
         "tail_bent": ("tail_bent", [dict(bones=n) for n in (4, 8, 16, 32)], (0, 2, 4, 8)),
         "stalk_bent": ("stalk_bent", [dict(bones=n) for n in (4, 8, 16, 32)], (0, 2, 4, 8)),
         "stalk_more": ("stalk_bent", [dict(bones=8)], (4, 8, 12, 16))}

if __name__ == "__main__":
    case, path, jobs = sys.argv[1], sys.argv[2], int((sys.argv + ["4"])[3])
    t0 = time.time()
    name, files, morphs = CASES[case]
    json.dump(table(shapes.ALL[name](), files, morphs, jobs), open(path, "w"), indent=1)
    print(case, round(time.time() - t0), "s")
