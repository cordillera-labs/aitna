"""The 7 frieze and the 17 wallpaper groups: a lattice and a short list of maps.

A map is (a, b, c, d, s, t) in LATTICE coordinates (u, v), where one step is 1:
    u' = a u + b v + s      v' = c u + d v + t
The linear part is whole numbers and the shift is a fraction, so each test here is exact.
`cell` gives the two steps in the plane: 'rect' (any two lengths at a right angle), 'oblique',
'square', 'hex' (60 degrees). The rhombic groups cm and cmm use a rect cell with a second
lattice point at its centre, so that both steps stay at a right angle.
"""
from fractions import Fraction as F
from itertools import product
H = F(1, 2)
E, T2 = (1, 0, 0, 1), (-1, 0, 0, -1)
MX, MY = (-1, 0, 0, 1), (1, 0, 0, -1)                    # u -> -u, v -> -v
R4 = (0, -1, 1, 0)                                        # a quarter turn, square cell
R6 = (0, -1, 1, 1)                                        # a sixth of a turn, hex cell
D45 = (0, 1, 1, 0)                                        # swap u and v: a mirror, square and hex

def mul(p, q):                                            # first q, then p
    a, b, c, d, s, t = p; e, f, g, h, x, y = q
    return (a*e + b*g, a*f + b*h, c*e + d*g, c*f + d*h, (a*x + b*y + s) % 1, (c*x + d*y + t) % 1)
def m(l, s=0, t=0): return (*l, F(s) % 1, F(t) % 1)
ONE = m(E)

def close(gens, limit=99):
    out = [ONE]
    for g in out:
        for h in gens:
            k = mul(h, g)
            if k not in out: out.append(k)
            assert len(out) <= limit, "the maps do not close"
    return out

W = {   # name: (cell, order, generators)
 "p1": ("oblique", 1, []), "p2": ("oblique", 2, [m(T2)]),
 "pm": ("rect", 2, [m(MX)]), "pg": ("rect", 2, [m(MX, 0, H)]), "cm": ("rect", 4, [m(MX), m(E, H, H)]),
 "pmm": ("rect", 4, [m(MX), m(MY)]), "pmg": ("rect", 4, [m(T2), m(MX, H, 0)]),
 "pgg": ("rect", 4, [m(T2), m(MX, H, H)]), "cmm": ("rect", 8, [m(MX), m(MY), m(E, H, H)]),
 "p4": ("square", 4, [m(R4)]), "p4m": ("square", 8, [m(R4), m(MX)]), "p4g": ("square", 8, [m(R4), m(MX, H, H)]),
 "p3": ("hex", 3, [mul(m(R6), m(R6))]), "p3m1": ("hex", 6, [mul(m(R6), m(R6)), m(D45)]),
 "p31m": ("hex", 6, [mul(m(R6), m(R6)), mul(m(T2), m(D45))]), "p6": ("hex", 6, [m(R6)]), "p6m": ("hex", 12, [m(R6), m(D45)]),
}
Fr = {  # one step along u; v is not a lattice direction, so its shift is always 0
 "p1": (1, []), "p11g": (2, [m(MY, H, 0)]), "p1m1": (2, [m(MX)]), "p2": (2, [m(T2)]),
 "p2mg": (4, [m(T2), m(MX, H, 0)]), "p11m": (2, [m(MY)]), "p2mm": (4, [m(MX), m(MY)]),
}
FULL = {"pmm": "p2mm", "pmg": "p2mg", "pgg": "p2gg", "cmm": "c2mm", "p4m": "p4mm", "p4g": "p4gm", "p6m": "p6mm"}
METRIC = {"rect": (1, 0, 2), "oblique": (3, 1, 2), "square": (1, 0, 1), "hex": (2, 1, 2)}   # g11, g12, g22 up to scale

def isometry(cell, g):
    a, b, c, d = g[:4]; x, y, z = METRIC[cell]
    q = lambda p, r: p[0]*r[0]*x + (p[0]*r[1] + p[1]*r[0])*y + p[1]*r[1]*z
    return (q((a, c), (a, c)), q((a, c), (b, d)), q((b, d), (b, d))) == (x, y, z)

def kind(g):
    """identity / turn of order n / mirror / glide, from the exact map"""
    a, b, c, d, s, t = g; det, tr = a*d - b*c, a + d
    if det == 1: return {2: "move", -2: "turn2", 0: "turn4", -1: "turn3", 1: "turn6"}[tr]
    u, v = mul(g, g)[4:]; # the square of a reflection is a move; it is a mirror if some lattice copy squares to 0
    for i, j in product((-1, 0, 1), repeat=2):
        x, y = s + i, t + j
        if (a*x + b*y + x, c*x + d*y + y) == (0, 0): return "mirror"
    return "glide"

def threes(maps):
    """Do all centres of a third turn lie on mirrors? Yes for p3m1, no for p31m."""
    third = next(g for g in maps if kind(g) == "turn3"); a, b, c, d = third[:4]; det = (1 - a) * (1 - d) - b * c
    ok = True
    for i, j in product(range(3), repeat=2):                 # the centres x = third(x) + (i, j)
        s, t = third[4] + i, third[5] + j; x = (((1 - d) * s + b * t) / F(det), ((1 - a) * t + c * s) / F(det))
        ok &= any(kind(g) == "mirror" and all((q - r) % 1 == 0 for q, r in zip(x, (g[0]*x[0] + g[1]*x[1] + g[4], g[2]*x[0] + g[3]*x[1] + g[5]))) for g in maps)
    return ok

def signature(maps): 
    from collections import Counter
    return dict(sorted(Counter(kind(g) for g in maps).items()))

if __name__ == "__main__":
    for title, table in (("wallpaper", W), ("frieze", Fr)):
        seen = {}
        for n, row in table.items():
            cell, order, gens = row if len(row) == 3 else ("rect", *row)
            G = close(gens)
            assert len(G) == order, (n, len(G)); assert all(isometry(cell, g) for g in G), n
            assert all(any(mul(g, h) == ONE for h in G) for g in G), n
            if title == "frieze": assert all(g[1] == g[2] == 0 and g[5] == 0 for g in G)
            runs = sorted(g[:4] for g in G) if title == "frieze" else ""    # which way a mirror runs
            sig = (cell, str(signature(G)), str(runs)); assert sig not in seen or {n, seen[sig]} == {"p3m1", "p31m"}, (n, seen[sig]); seen[sig] = n
            print(f"{title:9s} {n:5s} {FULL.get(n, '') if title == 'wallpaper' else '':5s} {cell:8s} {order:2d} maps  {signature(G)}")
    assert threes(close(W["p3m1"][2])) and not threes(close(W["p31m"][2]))
    print("checked: closed, inverses, isometries of the cell, and no two groups alike (p3m1 and p31m differ in where the mirrors run)")
    print("names in both tables, with the full wallpaper names:", sorted(set(Fr) & (set(W) | set(FULL.values()))))
