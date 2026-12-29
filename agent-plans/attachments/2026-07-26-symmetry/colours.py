"""Two-colour versions: maps from a group to {+1, -1}. The same rule serves a colour swap and over/under.

Each relation g h = k T_u^i T_v^j must keep the sign. The free signs are those of the two steps and of the coset maps.
"""
import os, sys
from itertools import product
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from groups import W, Fr, close, mul

def full(p, q):                                                  # the product, with the whole steps that `mul` drops
    a, b, c, d, s, t = p; x, y = q[4:]; k = mul(p, q); return k, int(a*x + b*y + s - k[4]), int(c*x + d*y + t - k[5])
def signs(G, dim):
    rows = []; n = len(G); ix = {g: i for i, g in enumerate(G)}
    for g in G:
        for h in G:
            k, i, j = full(g, h); rows.append(1 << ix[g] ^ 1 << ix[h] ^ 1 << ix[k] ^ (i % 2) << n ^ (j % 2) << n + 1)
        a, b, c, d = g[:4]                                       # g T_u = T_u^a T_v^c g, and the same for T_v
        rows += [((a - 1) % 2) << n ^ (c % 2) << n + 1, (b % 2) << n ^ ((d - 1) % 2) << n + 1]
    if dim == 1: rows.append(1 << n + 1)
    basis = []
    for r in rows:
        for b in basis: r = min(r, r ^ b)
        if r: basis.append(r)
    return 2 ** (n + 2 - len(basis)) - 1
if __name__ == "__main__":
    print("wallpaper:", {n: signs(close(g), 2) for n, (_, _, g) in W.items()})
    print("frieze:   ", {n: signs(close(g), 1) for n, (_, g) in Fr.items()})
