"""The exact posed form `F(x, q)` of agent-plans/2026-12-29-posed-form-denotation.md.

    d_i(y)   the TRUE distance to piece i in its rest space (negative inside)
    T_i(q)   the rigid motion of piece i
    F(x, q)  = B(d_1(T_1(q)^-1 x) - h, ..., d_n(T_n(q)^-1 x) - h),   S(q) = {F <= 0}

An experiment by hand: nothing here is Aitna syntax. It needs numpy.

THE BLEND `B` is the round union of n pieces: `b` is the root of

    sum_i max(0, k + b - d_i)^2 = k^2

It is symmetric, and a piece acts only where its distance is less than k from the
nearest one. For two walls that meet at a right angle the fillet is the circle of
radius k. The gradient of `b` is the mix `sum_i w_i grad d_i` with
`w_i = u_i / sum u`, `u_i = max(0, k + b - d_i)`, so the slope of `F` is at most 1
and the `w_i` are the mix factors for the skin and for the colour.

`reach="angle"` uses `k (1 - |sum_i w_i n_i|^2)` in place of `k`, where `n_i` is the
normal of piece i: two pieces whose surfaces run in one direction do not swell.
"""
import numpy as np


def unit(v):
    return np.asarray(v, float) / np.linalg.norm(v)


def rot(axis, a):
    x, y, z = unit(axis)
    c, s, t = np.cos(a), np.sin(a), 1 - np.cos(a)
    return np.array([[t*x*x+c, t*x*y-s*z, t*x*z+s*y],
                     [t*x*y+s*z, t*y*y+c, t*y*z-s*x],
                     [t*x*z-s*y, t*y*z+s*x, t*z*z+c]])


# ------------------------------------------------------------ pieces: (d, n)
def round_cone(p, a, b, ra, rb):
    """The hull of two spheres. The nearest point lies on the sphere with centre
    `c(s)` on the segment, and `s` is the foot along the slanted normal."""
    a, b = np.asarray(a, float), np.asarray(b, float)
    L = np.linalg.norm(b - a)
    u, sin = (b - a) / L, (ra - rb) / L
    v = p - a
    y = v @ u
    x = np.linalg.norm(v - y[:, None] * u, axis=1)
    s = np.clip(y - x * sin / np.sqrt(1 - sin * sin), 0, L)
    w = v - s[:, None] * u
    r = np.maximum(np.linalg.norm(w, axis=1), 1e-300)
    return r - (ra - s * sin), w / r[:, None]


def ellipsoid(p, c, axes):
    """The true distance: the nearest point is `a^2 y / (t + a^2)` for the largest
    root `t` of a convex decreasing function, found by Newton from the left."""
    a = np.asarray(axes, float)
    y = p - np.asarray(c, float)
    y = np.where(np.abs(y) < 1e-12, 1e-12, y)
    # each single term gives a lower bound of the root
    t = np.max(a * np.abs(y) - a * a, axis=1)
    for _ in range(60):
        g = a * y / (t[:, None] + a * a)
        f = (g * g).sum(1) - 1
        df = -2 * (g * g / (t[:, None] + a * a)).sum(1)
        step = f / df
        t = t - step
        if np.max(np.abs(step)) < 1e-13:
            break
    q = a * a * y / (t[:, None] + a * a)
    n = q / (a * a)
    n /= np.linalg.norm(n, axis=1)[:, None]
    return ((y - q) * n).sum(1), n


class Piece:
    """One solid, in the shared rest space, that rides on `joint` (-1: the fixed body).
    `args` are the numbers of its distance, or a function of the pose that gives them:
    a dimension that reads a joint value. cone: (a, b, ra, rb). ellipsoid: (c, axes)."""
    KINDS = {"cone": round_cone, "ellipsoid": ellipsoid}

    def __init__(self, joint, kind, *args):
        self.joint, self.kind, self._args = joint, kind, args

    def args(self, q):
        return self._args[0](q) if callable(self._args[0]) else self._args

    def locate(self, x, q, W):
        """(d, n in the world, the nearest point in the rest space)."""
        R, t = W[self.joint + 1]
        y = (x - t) @ R
        d, n = self.KINDS[self.kind](y, *self.args(q))
        return d, n @ R.T, y - d[:, None] * n

    def move(self, x, a, b, Wa, Wb):
        """Where the piece takes a point x of the pose a when the pose becomes b."""
        (Ra, ta), (Rb, tb) = Wa[self.joint + 1], Wb[self.joint + 1]
        return ((x - ta) @ Ra) @ Rb.T + tb

    def bones(self, x, q, W, n):
        """The share of each of the n rigid motions at x."""
        out = np.zeros((len(x), n))
        out[:, self.joint + 1] = 1
        return out


class Tube:
    """The union of the balls with centre `c(s)` and radius `r(s)`, on a centre line
    that bends smoothly: a joint turns the line over a length and not at a point.

        d(x) = min over s of |x - c(s; q)| - r(s)

    That is the true distance outside, as for the round cone. The line is held as many
    short pieces. Piece i rides on the motion `at[i]` of the form. A step of about 3
    degrees leaves a facet of r a^2 / 8, some hundredths of a millimetre."""
    kind = "tube"

    def __init__(self, at, points, radii):
        self.at, self.p, self.r = np.asarray(at), np.asarray(points, float), np.asarray(radii, float)

    def args(self, q):
        return (np.c_[self.p, self.r],)

    def line(self, W):
        """The posed stations, and the rotation of the piece after each one."""
        R, t = np.array([W[i][0] for i in self.at]), np.array([W[i][1] for i in self.at])
        c = np.einsum("iab,ib->ia", R, self.p[:-1]) + t
        return np.r_[c, [R[-1] @ self.p[-1] + t[-1]]], R, t

    def nearest(self, x, W):
        """(d, n, piece, fraction) from the pieces near the nearest station."""
        from scipy.spatial import cKDTree
        c, _, _ = self.line(W)
        m = len(self.p) - 1
        _, near = cKDTree(c).query(x, k=2)
        best = (np.full(len(x), np.inf), np.zeros_like(x), np.zeros(len(x), int), np.zeros(len(x)))
        for i in sorted({*range(-2, 2)}):
            for base in (near[:, 0], near[:, 1]) if i in (-1, 0) else (near[:, 0],):
                j = np.clip(base + i, 0, m - 1)
                a, ab = c[j], c[j + 1] - c[j]
                L = np.linalg.norm(ab, axis=1)
                u, sn = ab / L[:, None], (self.r[j] - self.r[j + 1]) / L
                v = x - a
                y = (v * u).sum(1)
                e = np.linalg.norm(v - y[:, None] * u, axis=1)
                s = np.clip(y - e * sn / np.sqrt(1 - sn * sn), 0, L)
                w = v - s[:, None] * u
                h = np.maximum(np.linalg.norm(w, axis=1), 1e-300)
                d = h - (self.r[j] - s * sn)
                win = d < best[0]
                for o, new in zip(best, (d, w / h[:, None], j, s / L)):
                    o[win] = new[win]
        return best

    def locate(self, x, q, W):
        d, n, j, s = self.nearest(x, W)
        _, R, t = self.line(W)
        foot = x - d[:, None] * n
        return d, n, sum(w[:, None] * np.einsum("vab,va->vb", R[k], foot - t[k]) for k, w in self.soft(j, s))

    def soft(self, j, s):
        """The motions at the fraction s of piece j. Half a piece before a station the
        turn of the next piece starts to act, so an address does not jump."""
        far = np.clip(j + np.where(s > 0.5, 1, -1), 0, len(self.at) - 1)
        return (j, 1 - np.abs(s - 0.5)), (far, np.abs(s - 0.5))

    def move(self, x, a, b, Wa, Wb):
        _, _, j, s = self.nearest(x, Wa)
        (_, Ra, ta), (_, Rb, tb) = self.line(Wa), self.line(Wb)
        out = np.zeros_like(x)
        for k, w in self.soft(j, s):
            y = np.einsum("vab,va->vb", Ra[k], x - ta[k])
            out += w[:, None] * (np.einsum("vab,vb->va", Rb[k], y) + tb[k])
        return out

    def bones(self, x, q, W, n):
        _, _, j, s = self.nearest(x, W)
        out = np.zeros((len(x), n))
        out[np.arange(len(x)), self.at[j]] = 1
        return out

    def hats(self, x, W, n, keep):
        """The share of each KEPT piece at x: linear along the line between two."""
        _, _, j, s = self.nearest(x, W)
        out, rows = np.zeros((len(x), n)), np.arange(len(x))
        if len(keep) == 1:
            out[:, self.at[keep[0]]] = 1
            return out
        c = np.clip(j + s - 0.5, keep[0], keep[-1])          # the middle of piece j is j
        hi = np.clip(np.searchsorted(keep, c, side="right"), 1, len(keep) - 1)
        f = (c - keep[hi - 1]) / (keep[hi] - keep[hi - 1])
        out[rows, self.at[keep[hi - 1]]] = 1 - f
        out[rows, self.at[keep[hi]]] += f
        return out


FIXED = (np.eye(3), np.zeros(3))


# ------------------------------------------------------------ blends
def blend_round(d, k):
    """(b, w): d is (n, m); k is a number or (m,)."""
    n, m = d.shape
    k = np.broadcast_to(np.asarray(k, float), (m,))
    lo = d.min(0)
    e = np.sort(d - lo, axis=0)
    # how many pieces act: g(u) = sum max(0, u - e)^2 rises, and g(u) = k^2
    act = np.zeros(m, int)
    for i in range(n):
        act += (np.maximum(0, e[i] - e) ** 2).sum(0) < np.maximum(k * k, 1e-300)
    c1, c2 = np.cumsum(e, 0), np.cumsum(e * e, 0)
    j = np.maximum(act, 1) - 1
    s1, s2, cnt = c1[j, np.arange(m)], c2[j, np.arange(m)], j + 1.0
    u = (s1 + np.sqrt(np.maximum(0, s1 * s1 - cnt * (s2 - k * k)))) / cnt
    w = np.maximum(0, u - (d - lo))
    tot = w.sum(0)
    hard = tot <= 0
    if hard.any():
        w[:, hard] = d[:, hard] == lo[hard]
        tot = w.sum(0)
    return lo + u - k, w / tot


def blend_quad(a, b, k):
    """The present `smoothmin`, for a comparison."""
    h = np.maximum(k - np.abs(a - b), 0) / k
    return np.minimum(a, b) - h * h * k / 4


def blend_exp(d, k):
    """The sum of exponentials, scaled to the depth of `blend_round` at d_1 = d_2."""
    s = k * (1 - 2 ** -0.5) / np.log(2)
    lo = d.min(0)
    return lo - s * np.log(np.exp(-(d - lo) / s).sum(0))


# ------------------------------------------------------------ the form
class Form:
    """joints: [(parent, pivot, axis)], pieces: [Piece]. With `groups` None each piece
    blends with each other piece in reach. Else only the pieces of one group blend, and
    the groups meet as a plain union."""

    def __init__(self, name, joints, pieces, k, reach="angle", address="mixed", groups=None,
                 height=0.0, mask=None):
        """`address` says where the mask is read. "each": each piece reads it at its own
        rest point, and the blend mixes the results. "mixed": it is read one time, at the
        mix of the rest points."""
        self.address, self.groups = address, groups
        self.name, self.joints, self.pieces = name, joints, pieces
        self.k, self.reach, self.height, self.mask = k, reach, height, mask

    def worlds(self, q):
        """The motions as (R, t), rest space to the posed world: the fixed body, then
        each joint."""
        out = []
        for (par, piv, ax), a in zip(self.joints, q):
            R, piv = rot(ax, a), np.asarray(piv, float)
            t = piv - R @ piv
            if par >= 0:
                Rp, tp = out[par]
                R, t = Rp @ R, Rp @ t + tp
            out.append((R, t))
        return [FIXED] + out

    def distances(self, x, q):
        """(d, n in the world, the nearest point in the rest space) of each piece."""
        W, D, N, Y = self.worlds(q), [], [], []
        for piece in self.pieces:
            d, n, foot = piece.locate(x, q, W)
            if self.height and self.address == "each":
                d = d - self.height * self.mask(foot)
            D.append(d), N.append(n), Y.append(foot)
        return np.array(D), np.array(N), np.array(Y)

    def evaluate(self, x, q):
        """(F, w, g). `w` is the mix factor of each piece with the full reach `k`. `g`
        is the mix of the normals: the gradient of F, less the slope of the height and
        of the reach."""
        d, n, foot = self.distances(x, q)
        if self.groups:
            return self.union_of_groups(d, n, foot)
        return self.blend(d, n, foot)

    def union_of_groups(self, d, n, foot):
        b, w, g = np.full(d.shape[1], np.inf), np.zeros_like(d), np.zeros((d.shape[1], 3))
        for ids in self.groups:
            ids = list(ids)
            bi, wi, gi = self.blend(d[ids], n[ids], foot[ids])
            win = bi < b
            b[win], g[win] = bi[win], gi[win]
            w[:, win] = 0
            for i, row in zip(ids, wi):
                w[i, win] = row[win]
        return b, w, g

    def blend(self, d, n, foot):
        b, w = blend_round(d, self.k)
        g = np.einsum("im,imc->mc", w, n)
        if self.reach == "angle":
            b, v = blend_round(d, self.k * np.maximum(0, 1 - (g * g).sum(1)))
            g = np.einsum("im,imc->mc", v, n)
        if self.height and self.address == "mixed":
            b = b - self.height * self.mask(np.einsum("im,imc->mc", w, foot))
        return b, w, g

    def f(self, x, q):
        out = np.empty(len(x))
        for i in range(0, len(x), 200000):
            out[i:i+200000] = self.evaluate(x[i:i+200000], q)[0]
        return out

    def grad(self, x, q, h=1e-6):
        """The gradient of F. On the inner side of a bend the nearest point skips from one
        piece of a centre line to the next, so the address of the mask, and F with it,
        has a jump of some micrometres. A difference across it is not a slope. The
        differences to the two sides then disagree, and the one nearer to the mix of
        the normals is the slope."""
        f0, near = self.f(x, q), self.evaluate(x, q)[2]
        g = np.empty_like(x)
        for c in range(3):
            o = np.zeros(3); o[c] = h
            up, down = (self.f(x + o, q) - f0) / h, (f0 - self.f(x - o, q)) / h
            one = np.where(np.abs(up - near[:, c]) < np.abs(down - near[:, c]), up, down)
            g[:, c] = np.where(np.abs(up - down) > 0.05, one, (up + down) / 2)
        return g

    def project(self, x, q, steps=40, tol=1e-9):
        """The point of S(q) that the normals lead to from x. A step is never longer
        than 1.5 |F|, because |F| is near the distance and the mix of two opposite
        normals can be near zero."""
        x = x.copy()
        live = np.arange(len(x))
        for _ in range(steps):
            b, g = np.empty(len(live)), np.empty((len(live), 3))
            for i in range(0, len(live), 200000):
                b[i:i+200000], _, g[i:i+200000] = self.evaluate(x[live[i:i+200000]], q)
            keep = np.abs(b) > tol
            live, b, g = live[keep], b[keep], g[keep]
            if not len(live):
                break
            m = np.maximum(np.linalg.norm(g, axis=1), 1e-9)
            x[live] -= (np.sign(b) * np.minimum(np.abs(b) / m, 1.5 * np.abs(b)) / m)[:, None] * g
        return x

    def joint_weights(self, x, q, reach=1.0, keep=None):
        """The skin weights that the blend gives: the mix factors of the pieces of
        each joint, for a blend with `reach` times k. Column 0 is the fixed body. `keep`
        names the pieces of a tube that have a bone in the file."""
        W, n = self.worlds(q), len(self.joints) + 1
        w = blend_round(self.distances(x, q)[0], reach * self.k)[1]
        return sum(wi[:, None] * (p.hats(x, W, n, keep) if keep is not None and p.kind == "tube"
                                  else p.bones(x, q, W, n)) for p, wi in zip(self.pieces, w))

    def skin(self, p, w, q):
        """Linear blend skinning. Also the mixed matrix of each vertex."""
        W, on = self.worlds(q), np.flatnonzero(w.max(0) > 0)
        w = w[:, on]
        A = (w @ np.array([W[j][0].ravel() for j in on])).reshape(-1, 3, 3)
        return np.einsum("vab,vb->va", A, p) + w @ np.array([W[j][1] for j in on]), A


def extract(form, q, h, lo, hi):
    """Marching cubes on `F`, each vertex then moved onto F = 0. A block of the grid
    with |F| above its radius holds no surface (the slope is near 1)."""
    from skimage.measure import marching_cubes
    lo, B = np.asarray(lo, float), 8
    n = np.ceil((np.asarray(hi) - lo) / h / B).astype(int) * B
    blocks = np.stack(np.meshgrid(*[np.arange(0, m, B) for m in n], indexing="ij"), -1).reshape(-1, 3)
    fc = form.f(lo + (blocks + B / 2) * h, q)
    near = np.abs(fc) < 1.6 * np.sqrt(3) * (B / 2 + 1) * h
    vol = np.repeat(np.repeat(np.repeat(fc.reshape(n // B), B, 0), B, 1), B, 2)
    vol = np.pad(vol, (0, 1), mode="edge")
    c = np.arange(B + 1)
    cell = np.stack(np.meshgrid(c, c, c, indexing="ij"), -1).reshape(-1, 3)
    idx = np.unique((blocks[near][:, None] + cell).reshape(-1, 3), axis=0)
    vol[tuple(idx.T)] = form.f(lo + idx * h, q)
    seen = np.zeros(vol.shape, bool); seen[tuple(idx.T)] = True
    v, t, _, _ = marching_cubes(vol, 0.0, mask=seen)
    p = form.project(lo + v * h, q)
    # marching_cubes winds a surface with low values inside towards them
    a, b, c = p[t[:, 0]], p[t[:, 1]], p[t[:, 2]]
    if np.einsum("ij,ij->i", a, np.cross(b, c)).sum() < 0:
        t = t[:, ::-1]
    return p, t.copy()
