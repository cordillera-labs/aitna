"""Pieces whose own numbers move with the pose, each as a chart X(address; numbers).

An address names one point of the surface for ALL the values of the numbers, so a vertex
of a file keeps its address while the piece changes. Lengths are metres.

superfrustum(width, depth, height, taper, bulge, bend, roundness)
    The order: size -> taper and bulge -> roundness -> bend.
    * The section at the part s of the height is a rounded rectangle. Its half sizes are
      width/2 and depth/2 times  m(s) = 1 + (taper - 1) s + 4 bulge s (1 - s).
    * roundness 0..1: the radius of the corners is this part of the smaller half size. Each
      end has the rounding R = roundness min(width, depth)/2 times m at that end, at most
      half the height, so a narrow tip is a small ball.
    * bend: the centre line is ONE circle arc with this total angle, in the plane of the
      width, and its length stays `height`. A section folds if bend * half width > height.
This is a definition for the experiment and not a ruling."""
import numpy as np


def rounded(a, b, r, f):
    """Points of the rounded rectangles with half sizes a, b and corner radius r, at the
    part f of a turn. Equal parts of f go to equal parts of one corner piece, so an
    address stays on its corner when the numbers change."""
    k = np.floor(f * 4).astype(int) % 4
    u = (f * 4) % 1                                   # one quarter: half a side, a corner, half a side
    sx, sy = np.array([1, -1, -1, 1])[k], np.array([1, 1, -1, -1])[k]
    u = np.where(sx * sy > 0, u, 1 - u)               # each quarter from the x axis to the y axis
    side, turn = 0.2, 0.6
    t = np.clip((u - side) / turn, 0, 1) * np.pi / 2
    x = a - r + r * np.cos(t)
    y = b - r + r * np.sin(t)
    y = np.where(u < side, (b - r) * u / side, y)
    x = np.where(u > 1 - side, (a - r) * (1 - u) / side, x)
    return sx * x, sy * y


def bend_line(x, y, z, H, bend):
    if abs(bend) < 1e-9:
        return np.stack([x, y, z], -1)
    p, R = bend * z / H, H / bend
    return np.stack([R - (R - x) * np.cos(p), y, (R - x) * np.sin(p)], -1)


def superfrustum(f, g, width=0.1, depth=0.1, height=0.2, taper=1.0, bulge=0.0, bend=0.0, roundness=1.0):
    """f: the part of a turn. g in 0..1: from the middle of the base, over its edge, along
    the wall, over the other edge, to the middle of the top."""
    R = np.minimum(roundness * min(width, depth) / 2 * np.where(g < 0.5, 1, taper), 0.499 * height)
    cap, edge = 0.08, 0.17
    e = np.minimum(g, 1 - g)
    t = np.clip((e - cap) / edge, 0, 1) * np.pi / 2   # along the round edge
    inset = np.where(e < cap + edge, R * (1 - np.sin(t)), 0)
    away = np.where(e < cap + edge, R * (1 - np.cos(t)), R + (height / 2 - R) * (e - cap - edge) / (0.5 - cap - edge))
    z = np.where(g < 0.5, away, height - away)
    s = z / height
    m = 1 + (taper - 1) * s + 4 * bulge * s * (1 - s)
    a, b = np.maximum(width / 2 * m - inset, 1e-6), np.maximum(depth / 2 * m - inset, 1e-6)
    r = np.clip(roundness * np.minimum(width, depth) / 2 * m - inset, 0, np.minimum(a, b))
    x, y = rounded(a, b, r, f)
    k = np.minimum(e / cap, 1)                        # the flat rest of the two ends
    return bend_line(x * k, y * k, z, height, bend)


def ellipsoid(f, g, width=0.1, depth=0.1, height=0.2):
    u, v = 2 * np.pi * f, np.pi * g
    return np.stack([width / 2 * np.sin(v) * np.cos(u), depth / 2 * np.sin(v) * np.sin(u), height / 2 * (1 - np.cos(v))], -1)


def loft(f, g, sections):
    """A smooth surface through the sections, each a function of f: a uniform Catmull-Rom
    spline as in `loft([...])`, with flat ends."""
    P = np.stack([s(f) for s in sections])
    n, cap = len(P) - 1, 0.08
    x = np.clip((g - cap) / (1 - 2 * cap), 0, 1) * n
    i = np.minimum(x.astype(int), n - 1)
    u, at = (x - i)[:, None], np.arange(len(f))
    T = np.concatenate([[P[1] - P[0]], (P[2:] - P[:-2]) / 2, [P[-1] - P[-2]]])
    q = ((2*u**3 - 3*u*u + 1) * P[i, at] + (u**3 - 2*u*u + u) * T[i, at]
         + (3*u*u - 2*u**3) * P[i + 1, at] + (u**3 - u*u) * T[i + 1, at])
    F = np.arange(64) / 64
    for end, s, k in ((g < cap, sections[0], g / cap), (g > 1 - cap, sections[-1], (1 - g) / cap)):
        mid = s(F).mean(0)
        q[end] = mid + (q[end] - mid) * k[end, None]
    return q


def grid(nu, nv):
    """The addresses and the triangles of a closed mesh: nv - 1 rings and two poles."""
    f, g = np.meshgrid(np.arange(nu) / nu, np.arange(1, nv) / nv)
    f, g = np.r_[f.ravel(), 0, 0], np.r_[g.ravel(), 0, 1]
    j, i = np.meshgrid(np.arange(nv - 2), np.arange(nu), indexing="ij")
    a, b = (j * nu + i).ravel(), (j * nu + (i + 1) % nu).ravel()
    ring = np.arange(nu)
    lo, hi = len(f) - 2, len(f) - 1
    last = (nv - 2) * nu
    t = np.r_[np.c_[a, b, b + nu], np.c_[a, b + nu, a + nu],
              np.c_[np.full(nu, lo), (ring + 1) % nu, ring], np.c_[np.full(nu, hi), last + ring, last + (ring + 1) % nu]]
    return f, g, t


def volume(v, t):
    a, b, c = v[t[:, 0]], v[t[:, 1]], v[t[:, 2]]
    return np.einsum("ij,ij->i", a, np.cross(b, c)).sum() / 6
