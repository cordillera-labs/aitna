"""Which phases does a layout allow, and in which direction can it walk?

A layout is a list of generators. Each generator has a linear part (what it does to a
direction) and relations. A phase is a map from the group to the circle R/Z (1 = a full
turn) with phase(gh) = phase(g) + phase(h). Such a map exists exactly when each relation
sums to a whole number of turns. The Smith normal form of the relation matrix lists all
of them. No matrix library: the entries are small integers.
"""
from fractions import Fraction as F
from itertools import product

def smith(rows, n):
    """rows: exponent sums of the relations. Returns (diagonal, V) with U*A*V = D."""
    A = [r[:] for r in rows]; V = [[int(i == j) for j in range(n)] for i in range(n)]; d = []; r = 0
    for c in range(n):
        while True:
            piv = [(abs(A[i][j]), i, j) for i in range(r, len(A)) for j in range(c, n) if A[i][j]]
            if not piv: return d, V
            _, i, j = min(piv); A[r], A[i] = A[i], A[r]
            for M in (A, V):
                for row in M: row[c], row[j] = row[j], row[c]
            p = A[r][c]; clean = True
            for i in range(r + 1, len(A)):
                q = A[i][c] // p; A[i] = [a - q * b for a, b in zip(A[i], A[r])]; clean &= A[i][c] == 0
            for j in range(c + 1, n):
                q = A[r][j] // p
                for M in (A, V):
                    for row in M: row[j] -= q * row[c]
                clean &= A[r][j] == 0
            if clean: d.append(abs(p)); r += 1; break
        if r == len(A): return d, V
    return d, V

def phases(gens, rels):
    """All homomorphisms: a list of finite solutions, and the free directions."""
    n = len(gens); rows = [[rel.get(g, 0) for g in gens] for rel in rels]
    d, V = smith(rows, n) if rows else ([], [[int(i == j) for j in range(n)] for i in range(n)])
    fin = [tuple(sum(V[i][k] * F(c, d[k]) for k, c in enumerate(cs)) % 1 for i in range(n)) for cs in product(*[range(x) for x in d])]
    free = [tuple(V[i][k] for i in range(n)) for k in range(len(d), n)]
    return sorted(set(fin)), free

I, Mx, My, HALF = (1, 1), (-1, 1), (1, -1), (-1, -1)          # linear part, diagonal cases
CASES = [   # name, generators, exponent sums of the relations, linear parts (None = a rotation of order n)
    ("linear, N copies (T)", "T", [], [I]),
    ("closed rail or ring of 6: T^6 = 1", "T", [{"T": 6}], [None]),
    ("mirror: M^2 = 1", "M", [{"M": 2}], [Mx]),
    ("sides of a row, along y: M^2, MT = TM", "MT", [{"M": 2}], [Mx, I]),
    ("ends of a row, along y: M^2, MTM = T^-1", "MT", [{"M": 2}, {"T": 2}], [My, I]),
    ("mirror of mirror: M^2, L^2, ML = LM", "ML", [{"M": 2}, {"L": 2}], [Mx, My]),
    ("glide: G^2 = T", "GT", [{"G": 2, "T": -1}], [Mx, I]),
    ("glide on a closed rail of 8 prints: G^8 = 1", "G", [{"G": 8}], [None]),
    ("mirror of radial, n = 5: R^5, M^2, MRM = R^-1", "MR", [{"M": 2}, {"R": 5}, {"R": 2}], [Mx, None]),
    ("mirror of radial, n = 6", "MR", [{"M": 2}, {"R": 6}, {"R": 2}], [Mx, None]),
    ("running bond: S^2 = U V^2 (S = half a brick across and one course up)", "UVS", [{"S": 2, "U": -1, "V": -2}], [I, I, I]),
]

def drive(parts):
    """Directions that every generator keeps: the only ones in which the machine can push."""
    keep = [all(p is not None and p[a] == 1 for p in parts) for a in (0, 1)]
    return "x and y" if all(keep) else "x only" if keep[0] else "y only" if keep[1] else "none"

if __name__ == "__main__":
    for name, gens, rels, lin in CASES:
        fin, free = phases(list(gens), rels)
        s = "  ".join("(" + ", ".join(f"{g}:{v}" for g, v in zip(gens, f)) + ")" for f in fin[:8])
        fr = "; free: " + ", ".join("+".join(f"{c}·{g}" for g, c in zip(gens, v) if c) for v in free) if free else ""
        print(f"{name}\n    phases in turns: {s}{fr}\n    can push along: {drive(lin)}")
    # every solution really is a homomorphism: each relation sums to a whole turn
    for name, gens, rels, _ in CASES:
        for f in phases(list(gens), rels)[0]:
            assert all(sum(rel.get(g, 0) * v for g, v in zip(gens, f)).denominator == 1 for rel in rels), name
    print("checked: each relation of each solution sums to a whole number of turns")
