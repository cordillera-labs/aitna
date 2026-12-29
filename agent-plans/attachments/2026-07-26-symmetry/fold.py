"""PLACE and FOLD are two readers of one group. When do they agree, and where does a fold tear?

    place(m)(x) = max over g in G of m(g^-1 x)           the copies of a motif, as a field
    fold(m)(x)  = m(rep(x))                              rep(x) = the point of the orbit of x nearest to p

m is a round spot that is NOT centred on p. (A round spot about p would agree always.) rep has a tear where two points of an orbit
are at the same distance from p. A tear does not show if both sides give m the same value.
"""
import math, os, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gen_groups import table, plane, basis, spot

def orbit(x, G, B, dim):
    out = []
    for g in G:
        L, t = plane(g, B)
        for i in range(-3, 4):
            for j in (range(-3, 4) if dim == 2 else (0,)): out.append(x @ L.T + t + B @ (i, j))
    return np.array(out)                                        # (maps, points, 2)

def rep(x, p, G, B, dim):
    o = orbit(x, G, B, dim); d = ((o - p) ** 2).sum(2); return o[d.argmin(0), np.arange(len(x))]

if __name__ == "__main__":
    rng = np.random.default_rng(0)
    for name, cell, G, dim in table():
        B = basis(cell); d, p = spot(G, B, dim)
        x = (rng.random((4000, 2)) - (0, 0.5 if dim == 1 else 0)) @ B.T; e = 1e-6 * np.array([0.6, 0.8])
        r0 = rep(x, p, G, B, dim)
        row = []
        for r, k in ((0.12 * d, 0.2), (0.3 * d, 0.45)):          # a motif inside its region, and one that crosses it
            c = p + k * d * np.array([0.8, 0.6])
            place = (((orbit(x, G, B, dim) - c) ** 2).sum(2) < r * r).any(0); fold = ((r0 - c) ** 2).sum(1) < r * r
            row.append(float((place != fold).mean()))
        # tears: walk along short lines and look for a jump of rep
        a = x[:300]; s = np.linspace(0, 0.1, 400)[:, None]; torn = 0
        for q in a[:30]:
            path = rep(q + s * (0.6, 0.8), p, G, B, dim); torn += (np.linalg.norm(np.diff(path, axis=0), axis=1) > 5e-3).any()
        print(f"{name:8s} place != fold: motif inside {row[0]:.3f}, motif across the border {row[1]:.3f}   lines with a tear {torn}/30")
