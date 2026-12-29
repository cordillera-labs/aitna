"""The GLB lowering of a Form, and its distance to the exact form.

The rest mesh is an extraction at the rest pose. The skin weights are the mix factors
of the blend. The morph targets are the largest modes of what the skin leaves over:
each vertex is carried along S(q) from the rest pose, its step from the skinned place
is pulled back through the mixed matrix (glTF applies a morph BEFORE the skin), and
the modes are the singular vectors of all the steps.
"""
import numpy as np
from scipy.spatial import cKDTree
from form import blend_round


def four(w):
    """glTF core holds four slots for each vertex."""
    w = np.where(w >= np.sort(w, 1)[:, [-min(4, w.shape[1])]], w, 0)
    return w / w.sum(1)[:, None]


def tri_distance(p, a, b, c):
    """The distance of each point to its triangle (Ericson 5.1.5, by cases)."""
    n = np.cross(b - a, c - a)
    nn = np.maximum((n * n).sum(-1), 1e-300)
    side = lambda u, v: (np.cross(v - u, p - u) * n).sum(-1) >= 0
    inside = side(a, b) & side(b, c) & side(c, a)

    def seg(u, v):
        e = v - u
        s = np.clip(((p - u) * e).sum(-1) / np.maximum((e * e).sum(-1), 1e-300), 0, 1)
        return np.linalg.norm(p - u - s[..., None] * e, axis=-1)
    edge = np.minimum(np.minimum(seg(a, b), seg(b, c)), seg(c, a))
    return np.where(inside, np.abs(((p - a) * n).sum(-1)) / np.sqrt(nn), edge)


def to_mesh(p, v, t, near=16):
    """The distance from each point to the mesh."""
    a, b, c = v[t[:, 0]], v[t[:, 1]], v[t[:, 2]]
    tree, out = cKDTree((a + b + c) / 3), []
    for k in range(0, len(p), 50000):                  # all the points at once need gigabytes
        x = p[k:k + 50000]
        i = tree.query(x, k=near)[1]
        out.append(tri_distance(x[:, None], a[i], b[i], c[i]).min(1))
    return np.concatenate(out)


def samples(v, t):
    """The vertices, the middle of each triangle and of each edge."""
    a, b, c = v[t[:, 0]], v[t[:, 1]], v[t[:, 2]]
    e = np.unique(np.sort(np.r_[t[:, :2], t[:, 1:], t[:, [2, 0]]], 1), axis=0)
    return np.r_[v, (a + b + c) / 3, (v[e[:, 0]] + v[e[:, 1]]) / 2]


def carry(form, v, t, q, step=np.radians(4)):
    """Carry the mesh of S(0) to S(q): small steps of the pose, and in each step a
    vertex moves with the mix of the motions that acts at it, then back onto the
    surface. A tight bend swallows skin, so a vertex whose edges stretch past 1.5 of
    their rest length moves towards the mean of its neighbours."""
    n = max(1, int(np.ceil(np.abs(q).sum() / step / 2)))
    e = np.unique(np.sort(np.r_[t[:, :2], t[:, 1:], t[:, [2, 0]]], 1), axis=0)
    i, j = np.r_[e[:, 0], e[:, 1]], np.r_[e[:, 1], e[:, 0]]
    count = np.bincount(i, minlength=len(v))
    long = np.zeros(len(v))
    np.maximum.at(long, i, np.linalg.norm(v[i] - v[j], axis=1))
    long = np.maximum(long, 1e-9)
    x, Wa = v, form.worlds(0 * q)
    for s in range(n):
        a, b = q * s / n, q * (s + 1) / n
        Wb = form.worlds(b)
        w = blend_round(form.distances(x, a)[0], form.k)[1]
        y = sum(wi[:, None] * p.move(x, a, b, Wa, Wb) for p, wi in zip(form.pieces, w))
        x, Wa = form.project(y, b), Wb
        for _ in range(6):
            now = np.zeros(len(v))
            np.maximum.at(now, i, np.linalg.norm(x[i] - x[j], axis=1))
            pull = 0.6 * np.clip((now / long - 1.5) / 0.5, 0, 1)
            m = np.flatnonzero(pull)
            if not len(m):
                break
            mean = np.stack([np.bincount(i, x[j, c], minlength=len(v)) for c in range(3)], 1) / count[:, None]
            x = x.copy()
            x[m] = form.project(x[m] + pull[m, None] * (mean[m] - x[m]), b)
    return x


class Glb:
    """What the file holds: a rest mesh, weights, morph targets, a pose track."""

    def __init__(self, form, rest_v, rest_t, morphs=0, poses=25, reach=0.1, bones=None):
        self.form, self.v, self.t = form, rest_v, rest_t
        rest = np.zeros(len(form.joints))
        self.keep = form.keep(bones) if bones else None
        self.w = four(form.joint_weights(rest_v, rest, reach, self.keep))
        self.key = np.arange(poses + 1) / poses           # the last key closes the loop
        self.targets, self.track = np.zeros((0, *rest_v.shape)), np.zeros((poses + 1, 0))
        self.energy = None
        if morphs:
            self.fit(morphs)

    def fit(self, morphs, steps=None):
        """`steps` holds `self.step(t)` of each key, if the caller computed them."""
        poses = len(self.key) - 1
        R = np.array(steps or [self.step(t) for t in self.key[:-1]]).reshape(poses, -1)
        val, vec = np.linalg.eigh(R @ R.T)
        val, vec = val[::-1], vec[:, ::-1]
        self.energy = val / max(val.sum(), 1e-300)
        U = vec[:, :morphs]
        self.targets = (U.T @ R).reshape(-1, *self.v.shape)
        self.track = np.r_[U, U[:1]]

    def step(self, t):
        """What the skin leaves over at time t, in the space of the rest mesh."""
        q = self.form.pose(t)
        p, A = self.form.skin(self.v, self.w, q)
        step = carry(self.form, self.v, self.t, q) - p
        return np.einsum("vab,vb->va", np.linalg.pinv(A, rcond=0.05), step)

    def cut(self, morphs):
        """The same file with only the first targets (the modes are in order)."""
        g = object.__new__(Glb)
        g.__dict__.update(self.__dict__)
        g.targets, g.track = self.targets[:morphs], self.track[:, :morphs]
        return g

    def at(self, t):
        """The vertices at time t, as a player gives them: the morph weights are linear
        between two keys."""
        c = np.array([np.interp(t % 1, self.key, self.track[:, i]) for i in range(len(self.targets))])
        v = self.v + np.tensordot(c, self.targets, 1) if len(c) else self.v
        return self.form.skin(v, self.w, self.form.pose(t))[0]


def errors(form, v, t, q, exact):
    """The distances between a mesh and S(q), which `exact` (points, triangles) samples.

    way     the largest distance from the mesh to S(q)
    seen    what a viewer can see: the largest distance of a mesh point OUTSIDE S(q),
            and of a point of S(q) that the mesh does not cover
    vert    the largest distance of a VERTEX to S(q): no triangle size in it
    p999    99.9 % of the points of S(q) are nearer to the mesh than this"""
    p = samples(v, t)
    f = form.f(p, q)
    d = np.linalg.norm(form.project(p, q) - p, axis=1)
    far = d > 2e-3                     # the way along the normals can miss the near side
    if far.any():
        d[far] = np.minimum(d[far], to_mesh(p[far], *exact))
    cover = to_mesh(samples(*exact), v, t)
    out = d[f > 0].max(initial=0.0)
    return dict(way=d.max(), vert=d[:len(v)].max(), out=out, bare=cover.max(), seen=max(out, cover.max()),
                p999=np.quantile(cover, 0.999), mean=cover.mean())
