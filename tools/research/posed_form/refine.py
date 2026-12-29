"""Smaller triangles where the surface is curved, and the error of the normals.

`python refine.py NAME BONES OUT.json TOL [TOL ...]`. TOL is the tolerance of the split,
in parts of ε; 0 keeps the uniform extraction. An edge is split if its middle is farther
than TOL from the exact form, at rest or at one of 5 poses. The errors are those of
`lower.errors`, but the reference is a set of points ON the exact form: here the triangles
of the reference must not add an error of their own."""
import json, multiprocessing, os, sys, time
os.environ["OPENBLAS_NUM_THREADS"] = "1"
from concurrent.futures import ProcessPoolExecutor
import numpy as np
import shapes
from form import extract
from glb import normals
from lower import Glb, carry, samples, to_mesh

KEYS = 25
BETWEEN = (np.arange(0, KEYS, 2) + 0.5) / KEYS
WATCH = (0.0, 0.2, 0.4, 0.6, 0.8)
MORPHS = (0, 4, 8, 16)
F = G = None


def edges(t):
    """The unique edges, and the three edges of each triangle: ab, bc, ca."""
    e = np.sort(np.stack([t[:, [0, 1]], t[:, [1, 2]], t[:, [2, 0]]], 1).reshape(-1, 2), 1)
    u, i = np.unique(e, axis=0, return_inverse=True)
    return u, i.reshape(-1, 3)


def split(t, te, new):
    """Split the marked edges. `new[e]` is the vertex in the middle of the edge, or -1.
    Each neighbour splits the same edge at the same vertex, so no gap opens."""
    m = new[te]
    n = (m >= 0).sum(1)
    out = [t[n == 0]]
    for r in range(3):                       # turn each triangle until its case matches
        a, b, c = (t[:, (r + k) % 3] for k in range(3))
        x, y, z = (m[:, (r + k) % 3] for k in range(3))
        i = (n == 1) & (x >= 0)
        out += [np.c_[a, x, c][i], np.c_[x, b, c][i]]
        i = (n == 2) & (z < 0)
        out += [np.c_[x, b, y][i], np.c_[a, x, y][i], np.c_[a, y, c][i]]
    a, b, c, x, y, z = (v[n == 3] for v in (*t.T, *m.T))
    return np.concatenate(out + [np.c_[a, x, z], np.c_[x, b, y], np.c_[z, y, c], np.c_[x, y, z]])


def refine(form, v, t, tol, rounds=5):
    """The mesh of S(0), split until each middle is within `tol` at each watched pose."""
    poses = [0 * form.pose(0)] + [form.pose(x) for x in WATCH]
    X = [v] + [carry(form, v, t, q) for q in poses[1:]]
    for _ in range(rounds):
        u, te = edges(t)
        mark = np.zeros(len(u), bool)
        for x, q in zip(X, poses):
            mark |= np.abs(form.f((x[u[:, 0]] + x[u[:, 1]]) / 2, q)) > tol
            bad = np.abs(form.f(x[t].mean(1), q)) > tol
            mark[te[bad].ravel()] = True
        if not mark.any():
            break
        new = np.full(len(u), -1)
        new[mark] = len(X[0]) + np.arange(mark.sum())
        X = [np.r_[x, form.project((x[u[mark, 0]] + x[u[mark, 1]]) / 2, q)] for x, q in zip(X, poses)]
        t = split(t, te, new)
    return X[0], t


def unit(a):
    return a / np.maximum(np.linalg.norm(a, axis=1), 1e-300)[:, None]


def rest_normal(form, g, q, p):
    """The rest normal that the skin turns into the exact normal at p."""
    A = form.skin(g.v, g.w, q)[1]
    return np.einsum("vab,vb->va", np.linalg.pinv(A, rcond=0.05), unit(form.grad(p, q)))


def key_step(i):
    """What the skin leaves over at one key: the step of the vertex, and of its normal."""
    q = F.pose(i / KEYS)
    A = F.skin(G.v, G.w, q)[1]
    x = carry(F, G.v, G.t, q)
    step = np.einsum("vab,vb->va", np.linalg.pinv(A, rcond=0.05), x - F.skin(G.v, G.w, q)[0])
    return step, rest_normal(F, G, q, x) - G.n


def one(x):
    """The errors at one time, for each number of morph targets."""
    q, rows = F.pose(x), []
    ref = extract(F, q, F.h, *F.bounds)
    ref = F.project(samples(*ref), q)
    for m in MORPHS:
        g = G.cut(m)
        v = g.at(x)
        p = samples(v, G.t)
        d = np.linalg.norm(F.project(p, q) - p, axis=1)
        out = d[F.f(p, q) > 0].max(initial=0.0)
        cover = to_mesh(ref, v, G.t, 48)
        c = np.array([np.interp(x, G.key, G.track[:, i]) for i in range(m)])
        A = F.skin(G.v, G.w, q)[1]
        exact = unit(F.grad(F.project(v, q), q))
        turn = lambda n: np.einsum("vab,vb->va", A, n)
        blend = lambda targets: np.tensordot(c, targets[:m], 1) if m else 0
        angle = lambda n: np.degrees(np.arccos(np.clip((unit(n) * exact).sum(1), -1, 1)))
        a = dict(faces=angle(turn(G.nf + blend(G.nft))), exact=angle(turn(G.n + blend(G.nt))),
                 again=angle(normals(v, G.t)))
        r = dict(vert=d[:len(v)].max(), out=out, bare=cover.max(), seen=max(out, cover.max()),
                 p999=np.quantile(cover, 0.999))
        for k, b in a.items():
            r.update({k + "_max": b.max(), k + "_p99": np.quantile(b, 0.99), k + "_mean": b.mean(), k + "_over": 100 * np.mean(b > 5)})
        rows.append(r)
    return rows


def table(form, tol, bones, jobs=4):
    global F, G
    F, fork = form, multiprocessing.get_context("fork")
    zero = 0 * form.pose(0)
    v, t = extract(F, zero, F.h, *F.bounds)
    eps = 1e-4 * np.linalg.norm(np.ptp(v, 0))
    if tol:
        v, t = refine(F, v, t, tol * eps)
    G = Glb(F, v, t, 0, KEYS, bones=bones)
    G.n, G.nf = unit(F.grad(v, zero)), normals(v, t)
    with ProcessPoolExecutor(jobs, fork) as ex:
        steps = list(ex.map(key_step, range(KEYS)))
    G.fit(max(MORPHS), [s for s, _ in steps])
    # the track is orthonormal over the keys, so this is the least-squares normal target
    G.nt = np.tensordot(G.track[:-1].T, np.array([n for _, n in steps]), 1)
    G.nft = np.array([normals(v + x, t) - G.nf for x in G.targets])
    with ProcessPoolExecutor(jobs, fork) as ex:
        per = list(ex.map(one, BETWEEN))
    out = []
    for i, m in enumerate(MORPHS):
        r = {k: float((np.mean if k.endswith("mean") else max)([p[i][k] for p in per])) for k in per[0][i]}
        out.append(dict(tol=tol, morphs=m, verts=len(v), tris=len(t), eps=float(eps), **r))
        print("tol %.2f  %7d triangles  morphs %2d | vertex %5.2f  seen %5.2f  of eps %.2f mm | normals, max / 99 %% / mean deg, %% over 5 deg:"
              "  of the faces %5.1f %5.2f %5.2f %5.2f  exact %5.1f %5.2f %5.2f %5.2f  again %5.1f %5.2f %5.2f %5.2f" % (
                  tol, len(t), m, 1e3 * r["vert"], 1e3 * r["seen"], 1e3 * eps,
                  *(r[a + b] for a in ("faces", "exact", "again") for b in ("_max", "_p99", "_mean", "_over"))), flush=True)
    return out


if __name__ == "__main__":
    name, bones, path = sys.argv[1], int(sys.argv[2]) or None, sys.argv[3]
    rows = []
    for tol in map(float, sys.argv[4:]):
        t0 = time.time()
        rows += table(shapes.ALL[name](), tol, bones)
        json.dump(rows, open(path, "w"), indent=1)
        print(round(time.time() - t0), "s", flush=True)
