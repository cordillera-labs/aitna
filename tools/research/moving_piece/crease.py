"""Does the bend of ONE piece help at the crease? `python crease.py OUT.json [CASE ...]`.

A superfrustum with round sections and a bend is a `Tube` whose stations all turn by the same
part of one angle, so the exact form, the blend, the bones and the errors of `posed_form` do
the work. `stalk_joints` is the stalk of that experiment. Each case has 16 bones."""
import json, os, sys, time
os.environ["OPENBLAS_NUM_THREADS"] = "1"
import numpy as np
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../posed_form"))
import measure, shapes
from form import Piece, Tube, rot
from shapes import Bent, TAU


def arc(name, start, along, length, radii, turns, rest_bend, before, after, k, m=48, root=False):
    """One tube of m stations. `turns(u)` is the density of the bend along it, with the
    integral 1. The author has one number, the bend, and with `root` a hinge at the base."""
    u = (np.arange(m) + 0.5) / m
    share = turns(u) / turns(u).sum()
    p, d = [np.array(start, float)], np.array(along, float)
    for i in range(m):
        d = rot((0, 1, 0), rest_bend * share[i]) @ d
        p.append(p[-1] + d * length / m)
    p = np.array(p)
    joints = [(i - 1, p[i], (0, 1, 0)) for i in range(m)]
    tube = Tube(np.arange(m) + 1, p, radii(np.arange(m + 1) / m))
    f = Bent(name, joints, before + [tube] + after(m - 1, p[-1], d), k)
    f.tube, f.share = tube, share
    lean = np.eye(m)[0] if root else 0
    f.bend = lambda b, r=0.0: share * b + lean * r
    return f


def stalk(name, root, straight=0.0):
    """One even bend. `straight` is the part of the length, from the brow, that stays straight."""
    brow = Piece(-1, "ellipsoid", (0, 0, -0.06), (0.26, 0.2, 0.11))
    lure = lambda j, end, d: [Piece(j, "ellipsoid", tuple(end + 0.08 * d), (0.075, 0.075, 0.075))]
    f = arc(name, (0, 0, 0.0), (0, 0, 1), 0.95, lambda u: 0.045 - 0.027 * u, lambda u: (u > straight).astype(float), 1.5, [brow], lure, 0.05, root=root)
    f.pose = lambda t: f.bend(1.6 * np.sin(TAU * t), 0.35 * np.sin(TAU * t + 0.9))
    f.bounds, f.h = ((-0.8, -0.3, -0.25), (1.0, 0.3, 1.15)), 0.006
    return f


def elbow(name, region):
    """An arm of one tube: 0.31 m, the elbow, 0.26 m. The 130 degrees go to a region of this
    length around the elbow, with an even curve."""
    L, at = 0.57, 0.31
    lo, hi = (at - region / 2) / L, (at + region / 2) / L
    m = 96
    r = lambda u: np.interp(u * L, [0, at, L], [0.05, 0.04, 0.026])
    # the part of each station that lies in the region
    dens = lambda u: np.clip(np.minimum(u + 0.5 / m, hi) - np.maximum(u - 0.5 / m, lo), 0, None)
    f = arc(name, (-at, 0, 0), (1, 0, 0), L, r, dens, 0.0, [], lambda *a: [], 0.03, m=m)
    f.pose = lambda t: f.bend(-np.radians(130) * 0.5 * (1 - np.cos(TAU * t)))
    f.bounds, f.h = ((-0.38, -0.08, -0.08), (0.34, 0.08, 0.34)), 0.004
    return f


def hinge():
    """The elbow of `posed_form` without its muscle: two cones and one hinge."""
    f = shapes.elbow()
    f.pieces, f.name, f.h = [f.pieces[0], f.pieces[2]], "elbow", 0.004
    return f


def joints():
    f = shapes.bent_stalk()
    f.h = 0.006
    return f


CASES = {"stalk_joints": (joints, 16), "stalk_arc": (lambda: stalk("stalk", False), 16), "stalk_arc_root": (lambda: stalk("stalk", True), 16),
         "stalk_late": (lambda: stalk("stalk", False, 0.15), 16),
         "elbow_hinge": (hinge, None), "elbow_60": (lambda: elbow("elbow", 0.06), 32), "elbow_100": (lambda: elbow("elbow", 0.10), 32),
         "elbow_160": (lambda: elbow("elbow", 0.16), 32)}

if __name__ == "__main__":
    out = {}
    for c in sys.argv[2:] or CASES:
        t0, (make, bones) = time.time(), CASES[c]
        print("==", c, flush=True)
        out[c] = measure.table(make(), [dict(bones=bones) if bones else dict(reach=0.1)], (0, 4, 8), 4)
        print(round(time.time() - t0), "s", flush=True)
        json.dump(out, open(sys.argv[1], "w"), indent=1)
