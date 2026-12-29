"""The three forms of the experiment, their pose paths and their boxes."""
import numpy as np
from form import Form, Piece, Tube

TAU = 2 * np.pi
SPOT_HEIGHT = 0.006


def spots(centres, radius):
    """One mask, 0 to 1, in the shared rest space. The colour and the height read it."""
    centres = np.asarray(centres, float)

    def m(y):
        out = np.zeros(len(y))
        for c in centres:
            s = np.clip(1 - ((y - c) ** 2).sum(1) / radius ** 2, 0, 1)
            out = np.maximum(out, s * s * (3 - 2 * s))
        return out
    m.centres, m.radius = centres, radius
    return m


# The joints, axes and limits of anatomy_deform/raptor_tail.aitna (PR #47). The asset
# is a tube of one radius; here the tail tapers, and a fixed hip holds the root.
RAPTOR = [((0, 0, 0), (0, 0, 1), 0.40), ((-0.9, 0.05, 0), (0, 1, 0), 0.70),
          ((-1.45, 0.08, 0.03), (0, 0, 1), 0.65), ((-2.6, 0.15, 0.1), (0, 1, 0), 0.55)]
RAPTOR_END = (-3.1, 0.17, 0.12)


def radius_at(x):
    return np.interp(-x, [-0.5, 0, 0.9, 1.45, 2.6, 3.1], [0.20, 0.17, 0.125, 0.1, 0.05, 0.022])


def tail(joints=None, **kw):
    """The raptor tail. `joints=n` puts n joints at equal steps with the same total
    bend in each plane."""
    if joints is None:
        J = RAPTOR
    else:
        path = np.array([p for p, _, _ in RAPTOR] + [RAPTOR_END])
        s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(path, axis=0), axis=1))]
        at = np.linspace(0, s[-1], joints + 1)[:-1]
        pts = np.stack([np.interp(at, s, path[:, c]) for c in range(3)], 1)
        # yaw 1.05 and pitch 1.25 in total, as the four limits give
        n = [(joints + 1) // 2, joints // 2]
        J = [(tuple(p), [(0, 0, 1), (0, 1, 0)][i % 2], [1.05, 1.25][i % 2] / max(n[i % 2], 1))
             for i, p in enumerate(pts)]
    pts = [p for p, _, _ in J] + [RAPTOR_END]
    seg = lambda j, a, b: Piece(j, "cone", a, b, radius_at(a[0]), radius_at(b[0]))
    pieces = [seg(-1, (0.5, 0, 0), pts[0])]
    pieces += [seg(i, pts[i], pts[i + 1]) for i in range(len(J))]
    rng, C = np.random.default_rng(7), []
    while len(C) < 60:
        x = rng.uniform(-2.7, 0.4)
        r, a = radius_at(x), rng.uniform(0, TAU)
        base = [np.interp(-x, [-p[0] for p in pts], [p[c] for p in pts]) if x < 0 else 0 for c in (1, 2)]
        c = np.array([x, base[0] + r * np.cos(a), base[1] + r * np.sin(a)])
        if all(np.linalg.norm(c - o) > 0.1 for o in C):
            C.append(c)
    f = Form("tail", [(i - 1, p, a) for i, (p, a, _) in enumerate(J)], pieces, k=0.08,
             height=SPOT_HEIGHT, mask=spots(C, 0.042), **kw)
    lim = np.array([l for _, _, l in J])
    # a wave that travels down the tail
    f.pose = lambda t: lim * np.sin(TAU * t - np.arange(len(J)) * (TAU * 0.62 / max(len(J) - 1, 1)))
    f.bounds, f.h = ((-3.4, -1.9, -1.9), (0.75, 1.9, 1.9)), 0.010
    return f


def stalk(**kw):
    """An anglerfish stalk: a fixed foot on a brow, four joints, and the lure."""
    pts = [(0, 0, 0.04), (0.05, 0, 0.30), (0.17, 0, 0.53), (0.36, 0, 0.68), (0.58, 0, 0.70)]
    r = [0.045, 0.034, 0.027, 0.022, 0.018]
    lim = np.array([0.35, 0.45, 0.55, 0.6])
    pieces = [Piece(-1, "ellipsoid", (0, 0, -0.06), (0.26, 0.2, 0.11))]
    pieces += [Piece(i, "cone", pts[i], pts[i + 1], r[i], r[i + 1]) for i in range(4)]
    pieces += [Piece(3, "ellipsoid", (0.665, 0, 0.685), (0.095, 0.075, 0.075))]
    ax = [(0, 1, 0), (1, 0, 0), (0, 1, 0), (0, 1, 0)]
    f = Form("stalk", [(i - 1, pts[i], ax[i]) for i in range(4)], pieces, k=0.05, **kw)
    f.pose = lambda t: lim * np.sin(TAU * t - np.arange(4) * 0.9)
    f.bounds, f.h = ((-0.75, -0.75, -0.2), (1.0, 0.75, 1.05)), 0.0045
    return f


class Bent(Form):
    """A form with one `Tube`. The author has a few joints; each one turns the centre
    line over the length to its neighbours. The file can have any number of bones."""

    def keep(self, bones):
        """The pieces of the tube that have a bone in a file with that many bones."""
        m = len(self.tube.p) - 1
        return np.unique(np.round((np.arange(bones) + 0.5) * m / bones - 0.5).astype(int))


def bent(name, limits, pts, radii, m, before, after, k, phase, **kw):
    """`pts` has the joints and the end; a joint shares its turn among the stations
    between its neighbours, with a hat function."""
    pts = np.asarray(pts, float)
    s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(pts, axis=0), axis=1))]
    at = np.linspace(0, s[-1], m + 1)
    # a soft centre line through the joints: the mean of the polyline over a window
    fine = np.linspace(0, s[-1], 4001)
    line = np.stack([np.interp(fine, s, pts[:, c]) for c in range(3)], 1)
    h = 0.5 * np.minimum(np.minimum(fine, s[-1] - fine), 0.45 * np.diff(s).min() * np.ones(4001))
    cum = np.r_[np.zeros((1, 3)), np.cumsum((line[1:] + line[:-1]) / 2 * np.diff(fine)[:, None], 0)]
    I = lambda x: np.stack([np.interp(x, fine, cum[:, c]) for c in range(3)], 1)
    soft = np.where(h[:, None] > 1e-9, (I(fine + h) - I(fine - h)) / np.maximum(2 * h, 1e-9)[:, None], line)
    p = np.stack([np.interp(at, fine, soft[:, c]) for c in range(3)], 1)
    J = [(j, a) for j, (_, a, _) in enumerate(limits)]
    joints, share = [], []
    for i in range(m):
        for n, (j, ax) in enumerate(J):
            lo, hi = s[j - 1] if j else -s[1], s[j + 1]
            hat = max(0.0, min((at[i] - lo) / (s[j] - lo), (hi - at[i]) / (hi - s[j])))
            joints.append((len(joints) - 1, p[i], ax)), share.append((j, hat))
    n = len(J)
    # the piece after station i rides on the last joint of that station
    tube = Tube(n * (np.arange(m) + 1), p, radii(at / s[-1]))
    M = np.zeros((len(joints), n))
    for i, (j, hat) in enumerate(share):
        M[i, j] = hat
    M /= M.sum(0)
    f = Bent(name, joints, before + [tube] + after(len(joints) - 1), k, **kw)
    f.tube, f.share = tube, M
    lim = np.array([l for _, _, l in limits])
    f.author = lambda t: lim * np.sin(TAU * t - phase * np.arange(n))
    f.pose = lambda t: M @ f.author(t)
    return f


def elbow(**kw):
    """One hinge, 0 to 130 degrees. The upper-arm muscle is a dimension that reads the
    pose: it gets shorter and thicker, at the same volume."""
    def muscle(q):
        g = 1 + 0.35 * np.sin(q[0] / 2) ** 2
        return (-0.155, 0, 0.032), (0.105 / g, 0.036, 0.034 * g)
    pieces = [Piece(-1, "cone", (-0.31, 0, 0), (0, 0, 0), 0.05, 0.04),
              Piece(-1, "ellipsoid", muscle),
              Piece(0, "cone", (0, 0, 0), (0.26, 0, 0), 0.04, 0.026)]
    f = Form("elbow", [(-1, (0, 0, 0), (0, -1, 0))], pieces, k=0.03, **kw)
    f.pose = lambda t: np.array([np.radians(130) * 0.5 * (1 - np.cos(TAU * t))])
    f.bounds, f.h = ((-0.38, -0.08, -0.08), (0.33, 0.08, 0.33)), 0.003
    return f


def bent_tail(**kw):
    """The raptor tail with one tube: the same joints, limits, radii and wave."""
    base = tail()
    pts = [p for p, _, _ in RAPTOR] + [RAPTOR_END]
    s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(pts, axis=0), axis=1))] / 1.0
    r = lambda u: np.interp(u * s[-1], s, [radius_at(p[0]) for p in pts])
    f = bent("tail", RAPTOR, pts, r, 48, [base.pieces[0]], lambda j: [], base.k, TAU * 0.62 / 3,
             height=SPOT_HEIGHT, mask=base.mask, **kw)
    f.bounds, f.h = base.bounds, base.h
    return f


def bent_stalk(**kw):
    base = stalk()
    cones = base.pieces[1:5]
    pts = [p.args(None)[0] for p in cones] + [cones[-1].args(None)[1]]
    r = [p.args(None)[2] for p in cones] + [cones[-1].args(None)[3]]
    s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(pts, axis=0), axis=1))]
    limits = [(p, a, l) for (_, p, a), l in zip(base.joints, (0.35, 0.45, 0.55, 0.6))]
    lure = lambda j: [Piece(j, "ellipsoid", (0.665, 0, 0.685), (0.095, 0.075, 0.075))]
    f = bent("stalk", limits, pts, lambda u: np.interp(u * s[-1], s, r), 48, [base.pieces[0]], lure,
             base.k, 0.9, **kw)
    f.bounds, f.h = base.bounds, base.h
    return f


ALL = {"tail": tail, "stalk": stalk, "elbow": elbow, "tail_bent": bent_tail, "stalk_bent": bent_stalk}
