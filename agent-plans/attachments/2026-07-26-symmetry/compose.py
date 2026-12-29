"""Which group does a composition give? And do MOTIF x LAYOUT x ALTERNATION reach all 24?

A composition is a list of copies of one asymmetric motif: exact maps in the coordinates (u, v) of the
layout, modulo a cell that is large enough. `classify` reads the group back from that list alone,
so it is also the proof that a compiler can recover the group from the stamp maps.
"""
import os, sys
from fractions import Fraction as F
from itertools import product
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from groups import R4, R6, MX, MY, T2, E, D45, H
def lin(p, q): a, b, c, d = p; e, f, g, h = q; return (a*e + b*g, a*f + b*h, c*e + d*g, c*f + d*h)
def powers(r, n):
    out = [E]
    for _ in range(n - 1): out.append(lin(r, out[-1]))
    return out
def neg(m): return tuple(-x for x in m)
TURN = {"rect": {1: E, 2: T2, 4: R4}, "hex": {1: E, 2: T2, 3: lin(R6, R6), 6: R6}}
# a motif: (order of the pinwheel, mirror or None). D45 is the mirror along the long diagonal of the hex cell
MOTIFS = {"rect": {"one": (1, None), "pair": (2, None), "pinwheel 4": (4, None), "face, upright": (1, MX), "face, lying": (1, MY), "flower 2": (2, MX), "flower 4": (4, MX)},
          "hex": {"one": (1, None), "pinwheel 3": (3, None), "pinwheel 6": (6, None), "flower 3, to the gaps": (3, D45), "flower 3, to the neighbours": (3, neg(D45)), "flower 6": (6, D45)}}
def rosette(grid, name):
    n, m = MOTIFS[grid][name]; t = powers(TURN[grid][n], n); return t + ([lin(x, m) for x in t] if m else [])

def copies(motif, layout, flip, axis=MX, dim=2):
    """Maps modulo the cell 2 x 2 (4 x 2 is not needed: each choice repeats after two steps)."""
    grid = "hex" if layout == "hexagonal" else "rect"; out = set()
    for c, r in product(range(2), range(2) if dim == 2 else (0,)):
        odd = {"none": 0, "along the row": c, "row by row": r, "chessboard": c + r}[flip] % 2
        x = c + (F(r, 2) if layout == "staggered" else 0)
        for g in rosette(grid, motif): out.add((*(lin(axis, g) if odd else g), F(x) % 2, F(r) % 2))
    return out, grid
def mul(p, q):
    a, b, c, d, s, t = p; e, f, g, h, x, y = q
    return (a*e + b*g, a*f + b*h, c*e + d*g, c*f + d*h, (a*x + b*y + s) % 2, (c*x + d*y + t) % 2)

def classify(S, grid, square=True, dim=2):
    """The standard name of the group of the copies, or None if they are not one orbit of a group."""
    if any(mul(p, q) not in S for p in S for q in S): return None
    det = lambda g: g[0]*g[3] - g[1]*g[2]; tr = lambda g: g[0] + g[3]
    T = {g[4:] for g in S if g[:4] == E}                                     # the lattice, modulo 2
    order = max({2: 1, -2: 2, 0: 4, -1: 3, 1: 6}[tr(g)] for g in S if det(g) == 1)
    refl = [g for g in S if det(g) < 0]
    def fixes(g, v): return (g[0]*v[0] + g[1]*v[1], g[2]*v[0] + g[3]*v[1]) == tuple(v)
    def is_mirror(g):                                                         # its square is a move by 0 once the seam of the cell is undone
        a, b, c, d, s, t = g; return any((a*x + b*y + x, c*x + d*y + y) == (0, 0) for x in (s-4, s-2, s, s+2) for y in (t-4, t-2, t, t+2))
    mirrors = [g for g in refl if is_mirror(g)]; axes = {g[:4] for g in refl}; maxes = {g[:4] for g in mirrors}
    if dim == 1:
        up, lie = MX in maxes, MY in maxes; gl = MY in axes and not lie
        return {(1, 0, 0, 0): "p1", (1, 0, 0, 1): "p11g", (1, 1, 0, 0): "p1m1", (1, 0, 1, 0): "p11m", (2, 0, 0, 0): "p2", (2, 1, 0, 1): "p2mg", (2, 1, 1, 0): "p2mm"}.get((order, up, lie, gl))
    pure = [g for g in refl if not is_mirror(g) and not any(is_mirror((*g[:4], (g[4] + t[0]) % 2, (g[5] + t[1]) % 2)) for t in T)]
    # a reflection that is a glide even after each lattice move, so no mirror runs that way
    ways, bare = len(axes), {g[:4] for g in pure} - maxes
    # rhombic: some step t has a part along the mirror, (t + M t) / 2, that is no step itself
    centred = any(tuple(F(x + y, 2) % 2 for x, y in zip(t, (m[0]*t[0] + m[1]*t[1], m[2]*t[0] + m[3]*t[1]))) not in T
                  for m in maxes for t in [(a + i, b + j) for a, b in T for i in (0, 2) for j in (0, 2)])
    if order == 1: return "p1" if not refl else "pg" if not mirrors else "cm" if centred else "pm"
    if order == 2: return "p2" if not refl else "pgg" if not mirrors else "pmg" if bare else "cmm" if centred else "pmm"
    if order == 4:
        if not refl: return "p4"
        c4 = [g for g in S if g[:4] in (R4, neg(R4))]                         # p4m: a mirror runs through a quarter-turn centre
        def centre(g): s, t = g[4], g[5]; a, b, c, d = g[:4]; k = F((1-a)*(1-d) - b*c); return ((1-d)*s + b*t) / k, ((1-a)*t + c*s) / k
        for q in c4:
            x = centre(q)
            if any((m[0]*x[0] + m[1]*x[1] + m[4] - x[0]) % 2 == 0 and (m[2]*x[0] + m[3]*x[1] + m[5] - x[1]) % 2 == 0 for m in mirrors): return "p4m"
        return "p4g"
    if order == 6: return "p6m" if refl else "p6"
    if not refl: return "p3"
    ok = True                                                                 # p3m1: EVERY centre of a third turn lies on a mirror
    for q in (g for g in S if tr(g) == -1 and det(g) == 1):
        a, b, c, d, s, t = q; k = F((1-a)*(1-d) - b*c)
        for i, j in product((0, 2), repeat=2):
            x = (((1-d)*(s+i) + b*(t+j)) / k, ((1-a)*(t+j) + c*(s+i)) / k)
            ok &= any((m[0]*x[0] + m[1]*x[1] + m[4] - x[0]) % 2 == 0 and (m[2]*x[0] + m[3]*x[1] + m[5] - x[1]) % 2 == 0 for m in mirrors)
    return "p3m1" if ok else "p31m"

def every(dim=2):
    for layout in (("straight", "staggered", "hexagonal") if dim == 2 else ("straight",)):
        for motif in MOTIFS["hex" if layout == "hexagonal" else "rect"]:
            if dim == 1 and motif.endswith("4"): continue
            for flip in (("none", "along the row", "row by row", "chessboard") if dim == 2 else ("none", "along the row")):
                for axis, how in ((MX, "left for right"), (MY, "top for bottom")):
                    if layout == "hexagonal": axis = {MX: D45, MY: neg(D45)}[axis]
                    if flip == "none" and axis in (MY, neg(D45)): continue
                    S, grid = copies(motif, layout, flip, axis, dim); yield classify(S, grid, dim=dim), layout, motif, flip, how if flip != "none" else ""

HAND = [("p1", "straight", "one", "none"), ("p2", "straight", "pair", "none"), ("pm", "straight", "face, upright", "none"), ("pmm", "straight", "flower 2", "none"), ("p4", "straight", "pinwheel 4", "none"), ("p4m", "straight", "flower 4", "none"),
        ("cm", "staggered", "face, upright", "none"), ("cmm", "staggered", "flower 2", "none"), ("p3", "hexagonal", "pinwheel 3", "none"), ("p6", "hexagonal", "pinwheel 6", "none"), ("p6m", "hexagonal", "flower 6", "none"),
        ("p3m1", "hexagonal", "flower 3, to the gaps", "none"), ("p31m", "hexagonal", "flower 3, to the neighbours", "none"),
        ("pg", "straight", "one", "row by row"), ("pmg", "straight", "pair", "along the row"), ("pgg", "straight", "pair", "chessboard"), ("p4g", "straight", "pinwheel 4", "chessboard")]
if __name__ == "__main__":
    print("the 17 by hand, checked:")
    for want, layout, motif, flip in HAND:
        for axis, how in ((MX, "left for right"), (MY, "top for bottom")):
            S, g = copies(motif, layout, flip, axis if layout != "hexagonal" else D45); got = classify(S, g)
            if flip == "none" and axis == MY: continue
            print(f"   {want:5s} {layout}, {motif}, {flip}{', ' + how if flip != 'none' else ''}: {got} {'' if got == want else '<-- NOT ' + want}")
    for dim, n in ((2, 17), (1, 7)):
        first, count = {}, 0
        for row in every(dim):
            count += 1
            if row[0]: first.setdefault(row[0], []).append(row[1:])
        print(f"\n{count} compositions reach {len(first)} of {n} groups")
        for k, v in first.items(): print(f"   {k:5s} {len(v):2d} ways, first: {', '.join(x for x in v[0] if x)}")
