"""An example, a number and a picture for each open question of §8 of the plan.

`python questions.py OUTDIR` prints the numbers and writes the meshes that
`page.mjs OUTDIR THREE_DIR views` draws."""
import json, sys
import numpy as np
import shapes
from form import Form, Piece, blend_exp, blend_round, extract
from glb import SKINS

OUT, VIEWS = sys.argv[1], []


def picture(name, form, q, h, lo, hi, eye, at, fov, colours):
    v, t = extract(form, q, h, lo, hi)
    a, b = (np.array(c) for c in colours)
    m = colour(form, v, q)[:, None]
    with open(f"{OUT}/{name}.view", "wb") as fh:
        fh.write(np.array([len(v), len(t)], "<u4").tobytes() + v.astype("<f4").tobytes()
                 + np.c_[a * (1 - m) + b * m, np.ones(len(v))].astype("<f4").tobytes() + t.astype("<u4").tobytes())
    VIEWS.append(dict(name=name, eye=eye, at=at, fov=fov))
    return v, t


def colour(form, x, q):
    d, _, foot = form.distances(x, q)
    _, w = blend_round(d, form.k)
    if not form.mask:
        return form.evaluate(x, q)[1][-1]
    if form.address == "mixed":
        return form.mask(np.einsum("im,imc->mc", w, foot))
    return sum(wi * form.mask(f) for wi, f in zip(w, foot))


def reach():
    print("1. The reach of the blend. Two spheres of radius 0.3; how far the surface of the")
    print("   first one moves at the point that faces the second (k = 0.1):")
    for gap in (0.05, 0.1, 0.15, 0.2, 0.3):
        s = np.linspace(-0.05, gap / 2, 200001)               # outwards from sphere 1
        d = np.array([s, gap - s])
        top = [s[np.flatnonzero(f <= 0)[-1]] for f in (blend_round(d, 0.1)[0], blend_exp(d, 0.1))]
        print("   gap %.2f m: round %5.2f mm, exponential %5.2f mm" % (gap, *(1e3 * x for x in top)))


def swelling():
    print("2. A straight joint. The height of the ring on the raptor tail at rest, k = 80 mm:")
    for r in ("const", "angle"):
        f = shapes.tail(reach=r)
        f.height = 0
        z = np.zeros(4)
        x = np.array([[-0.9, 0.05, 0.125]])
        up = x + [[0, 0, 0.08]]
        lo, hi = 0.0, 0.08
        for _ in range(50):
            m = (lo + hi) / 2
            lo, hi = (m, hi) if f.f(x + [[0, 0, m]], z)[0] < 0 else (lo, m)
        print("   reach=%s: %.1f mm" % (r, 1e3 * lo))
        f = shapes.tail(reach=r)
        picture(f"swell_{r}", f, z, 0.008, (-1.7, -0.3, -0.3), (0.3, 0.4, 0.3), (-0.8, -3.2, 0.9), (-0.75, 0.05, 0), 30, SKINS["tail"])


def lure_gaps(f, q):
    """The clear way from the lure to the brow, and to the lower half of the stalk."""
    brow, tube, lure = f.pieces
    W = f.worlds(q)
    n = np.random.default_rng(0).normal(size=(4000, 3))
    c, a = lure.args(q)
    y = np.array(c) + np.array(a) * n / np.linalg.norm(n, axis=1)[:, None]
    R, t = W[lure.joint + 1]
    x = y @ R.T + t
    line = tube.line(W)[0][:25]
    stalk = np.sqrt(((x[:, None] - line[None]) ** 2).sum(-1)) - tube.r[:25]
    return brow.locate(x, q, W)[0].min(), stalk.min()


def which_pieces():
    print("3. Which pieces blend. The lure comes near the brow, and near its own stalk (k = 50 mm):")
    for spot in ("brow", "stalk"):
        g = shapes.bent_stalk()
        if spot == "brow":                                    # the pose with a gap of 12 mm to the brow
            tries = [np.array([u, 0, u, 0.8 * u]) for u in np.linspace(0.5, 1.4, 91)]
            q4 = min(tries, key=lambda q: abs(lure_gaps(g, g.share @ q)[0] - 0.012))
        else:
            tries = [np.array([0.1, 0, u, 0.87 * u]) for u in np.linspace(1.0, 1.8, 81)]
            q4 = min(tries, key=lambda q: abs(lure_gaps(g, g.share @ q)[1] - 0.012))
        q = g.share @ q4
        print("   gaps: brow %.0f mm, stalk %.0f mm" % tuple(1e3 * x for x in lure_gaps(g, q)))
        for name, groups in (("all", None), ("jointed", [(0, 1), (1, 2)])):
            f = shapes.bent_stalk(groups=groups)
            v, t = picture(f"touch_{spot}_{name}", f, q, 0.006, (-0.4, -0.3, -0.35), (0.95, 0.3, 0.95),
                           (0.45, -2.2, 0.75), (0.25, 0, 0.18), 26, SKINS["stalk"])
            print("     %-8s loops through the solid: %d" % (name, handles(v, t)))


def handles(v, t):
    """The genus of the surface: 1 when the flesh closes a ring that the gap leaves open."""
    from scipy.spatial import cKDTree
    # vertices that the projection put on one point count once
    pairs = cKDTree(v).query_pairs(1e-7, output_type="ndarray")
    one = np.arange(len(v))
    for a, b in pairs:
        one[one == one[b]] = one[a]
    t = one[t]
    t = t[(t[:, 0] != t[:, 1]) & (t[:, 1] != t[:, 2]) & (t[:, 2] != t[:, 0])]
    e = np.unique(np.sort(np.r_[t[:, :2], t[:, 1:], t[:, [2, 0]]], 1), axis=0)
    return int(round((2 - (len(np.unique(t)) - len(e) + len(t))) / 2))


def address():
    print("4. A spot across a joint. The rigid tail, the root at 23 degrees; the paint of the spots near it:")
    for a in ("each", "mixed"):
        f = shapes.tail(address=a)
        f.mask = shapes.spots([(-0.01, -0.105, 0.133), (0.0, -0.169, 0.02), (-0.16, -0.12, 0.09), (0.12, -0.13, 0.115)], 0.05)
        q = np.array([0.4, 0, 0, 0])
        v, t = picture(f"spot_{a}", f, q, 0.005, (-0.5, -0.45, -0.25), (0.35, 0.3, 0.25), (-0.15, -1.6, 0.75), (-0.06, -0.05, 0.03), 22, SKINS["tail"])
        m = colour(f, v, q)
        near = np.abs(v[:, 0]) < 0.075
        print("   %-5s full paint covers %.1f cm2, faint paint (5 to 60 %%) %.1f cm2" % (
            a, area(v, t, near & (m > 0.6)) * 1e4, area(v, t, near & (m > 0.05) & (m <= 0.6)) * 1e4))


def area(v, t, on):
    a = np.linalg.norm(np.cross(v[t[:, 1]] - v[t[:, 0]], v[t[:, 2]] - v[t[:, 0]]), axis=1) / 2
    return a[on[t].all(1)].sum()


def line():
    print("5. The same four joints: rigid pieces, and one tube on a bent line. The turn of the centre")
    print("   line between two neighbour pieces, at most, in degrees:")
    for name, f in (("rigid", shapes.tail()), ("bent", shapes.bent_tail())):
        q = f.pose(0.2)
        turn = np.degrees(np.abs(q).max()) if name == "rigid" else np.degrees(np.abs(f.share * f.author(0.2)).max())
        print("   %-5s %.1f" % (name, turn))
        picture(f"line_{name}", f, q, f.h, *f.bounds, (-1.5, -5.0, 3.4), (-1.18, 0, 0), 33, SKINS["tail"])


if __name__ == "__main__":
    for part in (reach, swelling, which_pieces, address, line):
        part()
    json.dump(VIEWS, open(f"{OUT}/views.json", "w"))
