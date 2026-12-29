"""The error of a GLB for each piece of `motions.py`: `python export.py OUT.json`.

Each contender has the same mesh (an equal grid), the same bones and the same number of
morph targets. A piece that bends has 8 bones along its centre line; any other piece has one
rigid bone. The targets are the principal modes of what the bones leave over at 25 poses, and
the track of the morph weights has 100 keys. The errors come from 13 poses between two keys of it."""
import json, os, sys
os.environ["OPENBLAS_NUM_THREADS"] = "1"
from concurrent.futures import ProcessPoolExecutor
import numpy as np
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../posed_form"))
from lower import to_mesh, samples
from motions import MOTIONS
from pieces import bend_line, grid, volume

KEYS, BONES, MORPHS = 25, 8, (0, 1, 2, 4)
TRACK = 100
BETWEEN = (np.arange(3, TRACK, 8) + 0.5) / TRACK
NU, NV = 40, 72
FINE = 2                                               # the reference has 4 times the triangles


def frames(motion, what, t):
    """The posed frames of the bones, as (R, origin)."""
    numbers, _, turn, bends = MOTIONS[motion]
    p, a = numbers(t), turn(t) if turn else 0.0
    c, s = np.cos(a), np.sin(a)
    T = np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])
    if not bends or what == "ellipsoid":
        return [(T, np.zeros(3))]
    H, b, out = p["height"], p["bend"], []
    for i in range(BONES):
        z = (i + 0.5) / BONES
        q = b * z
        R = np.array([[np.cos(q), 0, np.sin(q)], [0, 1, 0], [-np.sin(q), 0, np.cos(q)]])
        out.append((T @ R, T @ bend_line(*(np.array(k, float) for k in (0, 0, z * H)), H, b)))
    return out


def weights(motion, what, rest):
    """Linear between the middles of two bones, by the place along the rest centre line."""
    F = frames(motion, what, 0)
    if len(F) == 1:
        return np.ones((len(rest), 1))
    d = np.stack([((rest - o) @ R)[:, 2] for R, o in F], 1)       # past the middle of bone i by d
    H = MOTIONS[motion][0](0)["height"] / BONES
    near = np.argmin(np.stack([np.linalg.norm(rest - o, axis=1) for _, o in F], 1), 1)
    r = np.arange(len(rest))
    s = np.clip(near + np.clip(d[r, near] / H, -0.5, 0.5), 0, BONES - 1)
    i = np.minimum(s.astype(int), BONES - 2)
    w = np.zeros((len(rest), BONES))
    w[r, i], w[r, i + 1] = 1 - (s - i), s - i
    return w


def one(job):
    motion, what = job
    chart, near = MOTIONS[motion][1][what], 64 if motion == "gill" else 20   # a thin plate has long triangles
    f, g, t = grid(NU, NV)
    ff, gg, tt = grid(NU * FINE, NV * FINE)
    rest = chart(f, g, 0.0)
    w, F0 = weights(motion, what, rest), frames(motion, what, 0)

    def mats(x):
        M = [(R @ R0.T, o - R @ R0.T @ o0) for (R, o), (R0, o0) in zip(frames(motion, what, x), F0)]
        return np.einsum("vb,bij->vij", w, np.array([m[0] for m in M])), w @ np.array([m[1] for m in M])

    def step(x):
        A, b = mats(x)
        return (np.einsum("vij,vj->vi", np.linalg.pinv(A), chart(f, g, x) - b) - rest).ravel()

    S = np.array([step(k / KEYS) for k in range(KEYS)])
    val, vec = np.linalg.eigh(S @ S.T)
    U = vec[:, ::-1]
    D = U.T @ S
    key = np.arange(TRACK + 1) / TRACK
    size2 = (D * D).sum(1)
    real = size2 > 1e-9 * size2.max()                 # a motion of two modes has no third one
    track = np.array([np.where(real, D @ step(x) / np.where(real, size2, 1), 0) for x in key])
    D = D.reshape(KEYS, *rest.shape)
    rows = []
    for m in MORPHS:
        e = dict(vertex=0.0, total=0.0, address=0.0)
        for x in BETWEEN:
            c = [np.interp(x, key, track[:, i]) for i in range(m)]
            A, b = mats(x)
            v = np.einsum("vij,vj->vi", A, rest + (np.tensordot(c, D[:m], 1) if m else 0)) + b
            exact, fine = chart(f, g, x), chart(ff, gg, x)
            d = to_mesh(samples(v, t), fine, tt, near)
            cover = to_mesh(fine, v, t, near)
            for n, y in (("vertex", d[:len(v)].max()), ("total", max(d.max(), cover.max())), ("address", np.linalg.norm(v - exact, axis=1).max())):
                e[n] = max(e[n], 1e3 * float(y))
        rows.append(dict(morphs=m, **e))
    vol = [volume(chart(ff, gg, x), tt) for x in key[:-1]]
    size = max(np.linalg.norm(np.ptp(chart(f, g, x), 0)) for x in key[:-1])
    # how far this form is from the superfrustum it stands for
    far = 0.0
    if what != "superfrustum":
        for x in BETWEEN[::3]:
            a, b = chart(ff, gg, x), MOTIONS[motion][1]["superfrustum"](ff, gg, x)
            far = max(far, 1e3 * float(max(to_mesh(a, b, tt, near).max(), to_mesh(b, a, tt, near).max())))
    return dict(motion=motion, what=what, eps=0.1 * size, triangles=len(t), rows=rows, far=far,
                volume=[min(vol) / vol[0], max(vol) / vol[0]])


if __name__ == "__main__":
    jobs = [(m, w) for m in ("gill", "muscle", "squash", "tentacle") for w in MOTIONS[m][1]]
    with ProcessPoolExecutor(4) as ex:
        out = []
        for r in ex.map(one, jobs):
            out.append(r)
            print("%-9s %-13s eps %.3f far %6.2f volume %.2f..%.2f |" % (r["motion"], r["what"], r["eps"], r["far"], *r["volume"]),
                  "  ".join("%d: %.3f/%.3f" % (q["morphs"], q["vertex"], q["total"]) for q in r["rows"]), flush=True)
    json.dump(out, open(sys.argv[1], "w"), indent=1)
