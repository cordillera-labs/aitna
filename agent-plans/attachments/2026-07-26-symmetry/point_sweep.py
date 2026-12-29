"""A swept POINT is a path: X(s) = r(s) + F(s) . R(turn(s)) . diag(k1(s), k2(s)) . p, for one p.

The same law that sweeps a profile with a twist and a scale (field-sort plan) gives the helix, a
conical spring, a strand wound on a bent rail, and a braid strand. Writes one program with the points
typed out, since the language cannot do this yet, and compares the helix with its closed form.
    python3 point_sweep.py OUT.aitna
"""
import math, sys
import numpy as np
def frames(r):                                             # parallel transport, the law of sweep
    t = np.gradient(r, axis=0); t /= np.linalg.norm(t, axis=1)[:, None]
    n = np.array([1.0, 0, 0]) - t[0] * t[0][0]; n /= np.linalg.norm(n); out = []
    for a, b in zip(np.vstack([t[:1], t[:-1]]), t):
        v = np.cross(a, b); c = a @ b; n = n + np.cross(v, n) + np.cross(v, np.cross(v, n)) / (1 + c); n -= b * (n @ b); n /= np.linalg.norm(n); out.append((n, np.cross(b, n)))
    return out
def swept_point(rail, p, turns=lambda s: 0, scale=lambda s: (1, 1), n=400):
    s = np.linspace(0, 1, n); r = np.array([rail(x) for x in s]); out = []
    for x, o, (N, B) in zip(s, r, frames(r)):
        k = scale(x); a = math.tau * turns(x); q = np.array([k[0] * p[0], k[1] * p[1]])
        out.append(o + N * (q[0] * math.cos(a) - q[1] * math.sin(a)) + B * (q[0] * math.sin(a) + q[1] * math.cos(a)))
    return np.array(out)
up = lambda h, x=0: (lambda s: np.array([x, 0, h * s]))
bow = lambda x: (lambda s: np.array([x + 0.12 * math.sin(math.pi * s), 0, 0.3 * s]))
if __name__ == "__main__":
    H = swept_point(up(0.15), (0.1, 0), lambda s: 5 * s); s = np.linspace(0, 1, 400)
    exact = np.c_[0.1 * np.cos(10 * math.pi * s), 0.1 * np.sin(10 * math.pi * s), 0.15 * s]
    print("a swept point against the closed form of the helix: largest distance %.1e m" % np.abs(H - exact).max())
    P = {"spring": (swept_point(up(0.3), (0.07, 0), lambda s: 7 * s, n=170), 0.009),
         "cone_spring": (swept_point(up(0.3, 0.27), (0.09, 0), lambda s: 7 * s, lambda s: (1 - 0.65 * s,) * 2, 170), 0.009)}
    for j in range(3): P[f"rope_{j}"] = (swept_point(bow(0.47), (0.016, 0), lambda s, j=j: 4 * s + j / 3, n=110), 0.0155)
    for j in range(3): P[f"braid_{j}"] = (swept_point(up(0.3, 0.78), (1, 1), scale=lambda s, j=j: (0.027 * math.sin(math.tau * (2 * s + j / 3)), 0.0095 * math.sin(2 * math.tau * (2 * s + j / 3))), n=130), 0.0092)
    out = ["compose = shape {"]
    for k, (q, w) in P.items(): out.append(f"  part {k} = sweep(disc({w})) along catmull([{', '.join('(%.5f, %.5f, %.5f)' % tuple(x - (0.38, 0, 0)) for x in q)}])\n  finish {k} with: material(base_colour: {(0.55, 0.57, 0.6) if 'spring' in k else (0.45, 0.27, 0.11) if k[-1] != '1' else (0.62, 0.42, 0.2)}, metallic: {0.9 if 'spring' in k else 0}, roughness: 0.35)")
    open(sys.argv[1], "w").write("\n".join(out + ["}", ""]))
