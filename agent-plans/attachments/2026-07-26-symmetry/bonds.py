"""The bonds as a lattice plus a cell, in exact numbers, and the test that each one tiles.

copy(r, c) = c * b_u + r * b_v + shift(r, c), turned by turn(r, c). A brick is k wide units
long and 1 unit wide, the mortar joint included. The test counts how often each unit cell
of a window is covered: a bond that tiles covers each cell exactly once.
"""
from collections import Counter

def running(k, rows, cols):                       # rows shifted by half a brick (k even), one brick per cell
    for r in rows:
        for c in cols: yield (k * c + (r % 2) * (k // 2), r, "flat")
def herringbone(k, rows, cols):                   # lattice basis (1, 1) and (2k, 0), two bricks per cell
    for r in rows:
        for c in cols:
            x, y = r + 2 * k * c, r
            yield (x, y, "flat"); yield (x - 1, y, "up")
def basket(k, rows, cols):                        # squares of k bricks, turned like a chess board
    for r in rows:
        for c in cols:
            for j in range(k):
                yield (k * c, k * r + j, "flat") if (r + c) % 2 == 0 else (k * c + j, k * r, "up")

def cells(k, brick):
    x, y, way = brick
    return [(x + i, y) if way == "flat" else (x, y + i) for i in range(k)]

if __name__ == "__main__":
    W = range(-60, 60)
    for f in (running, herringbone, basket):
        for k in (2, 3, 4):
            if f is running and k % 2: continue
            n = Counter(q for b in f(k, W, W) for q in cells(k, b))
            seen = {n[(x, y)] for x in range(-12, 12) for y in range(-12, 12)}
            print(f"{f.__name__:12s} brick {k}:1  covered {sorted(seen)}  {'tiles' if seen == {1} else 'DOES NOT TILE'}")
