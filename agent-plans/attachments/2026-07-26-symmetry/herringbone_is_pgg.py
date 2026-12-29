"""Herringbone is a pgg pattern of ONE brick, and each brick sits on a half-turn centre.

So the four maps of pgg give each brick twice. A layout by group must place a motif once for each
coset of its own symmetry, or refuse a motif that lies on a centre or a mirror.
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bonds import herringbone
k = 2; bricks = set(herringbone(k, range(-20, 20), range(-20, 20)))
box = lambda b: (b[0], b[1], b[0] + (k if b[2] == "flat" else 1), b[1] + (1 if b[2] == "flat" else k))
B = {box(b) for b in bricks}; inner = [b for b in B if max(map(abs, b)) < 7]
def holds(f): return all((lambda p, q: (min(p[0], q[0]), min(p[1], q[1]), max(p[0], q[0]), max(p[1], q[1])))(f(b[0], b[1]), f(b[2], b[3])) in B for b in inner)
b0 = min(inner, key=lambda b: abs(b[0]) + abs(b[1])); cx, cy = b0[0] + b0[2], b0[1] + b0[3]
print("half turn about the middle of a brick keeps the pattern:", holds(lambda x, y: (cx - x, cy - y)))
# reflections across a diagonal, with every shift in half units: mirrors square to nothing, glides to a step
m = [(s, t) for s in range(-6, 7) for t in range(-6, 7) if holds(lambda x, y: (y + s, x + t))]
print("reflections across the diagonal:", len(m), "of which mirrors:", sum(s + t == 0 for s, t in m), "-> glides only:", all(s + t != 0 for s, t in m))
