"""The laws of §6 of the plan, on the test forms. `python -m unittest test_form`."""
import unittest
import numpy as np
import shapes
from form import Form, Piece, blend_quad, blend_round, ellipsoid, rot, round_cone


def near(f, q, n=20000, seed=3):
    x = np.random.default_rng(seed).uniform(*f.bounds, (n, 3))
    return x[np.abs(f.f(x, q)) < 0.15]


class Laws(unittest.TestCase):
    def forms(self):
        for name, make in shapes.ALL.items():
            f = make()
            yield name, f, f.pose(0.21)

    def test_the_order_of_the_pieces_does_not_matter(self):
        for name, f, q in self.forms():
            x = near(f, q)
            a = f.f(x, q)
            f.pieces = f.pieces[::-1]
            self.assertLess(np.abs(a - f.f(x, q)).max(), 1e-12, name)

    def test_k_to_zero_is_the_plain_union(self):
        for name, f, q in self.forms():
            x, f.height, f.k = near(f, q), 0.0, 1e-9
            self.assertLess(np.abs(f.f(x, q) - f.distances(x, q)[0].min(0)).max(), 1e-8, name)

    def test_a_rigid_motion_of_all_the_pieces_moves_the_solid(self):
        R, t = rot((1, 2, 3), 0.8), np.array([0.3, -0.2, 0.5])
        for name, f, q in self.forms():
            x, old = near(f, q), f.worlds
            a = f.f(x, q)
            f.worlds = lambda p: [(R @ Ri, R @ ti + t) for Ri, ti in old(p)]
            self.assertLess(np.abs(a - f.f(x @ R.T + t, q)).max(), 1e-9, name)

    def test_the_slope_of_the_round_blend_is_at_most_one(self):
        f = shapes.stalk(reach="const")
        x = near(f, f.pose(0.21))
        self.assertLess(np.linalg.norm(f.grad(x, f.pose(0.21)), axis=1).max(), 1 + 1e-6)

    def test_the_paint_and_the_height_have_one_edge(self):
        # The shape with the mask differs from the shape without it exactly where the
        # mask, read at the same address, is not zero.
        f, q = shapes.bent_tail(), shapes.bent_tail().pose(0.21)
        x = near(f, q)
        d, n, foot = f.distances(x, q)
        _, w = blend_round(d, f.k)
        m = f.mask(np.einsum("im,imc->mc", w, foot))
        with_height = f.f(x, q)
        h, f.height = f.height, 0.0
        self.assertLess(np.abs(f.f(x, q) - with_height - h * m).max(), 1e-12)

    def test_the_distances_are_true(self):
        rng = np.random.default_rng(5)
        x = rng.uniform(-0.5, 0.5, (3000, 3))
        for fn, args in ((round_cone, ((-0.2, 0, 0), (0.2, 0.1, 0), 0.12, 0.05)),
                         (ellipsoid, ((0, 0, 0), (0.3, 0.2, 0.1)))):
            d, n = fn(x, *args)
            foot = x - d[:, None] * n
            self.assertLess(np.abs(fn(foot, *args)[0]).max(), 1e-9)          # it is on the surface
            # no point of the surface is nearer
            s = rng.normal(size=(4000, 3)) * 0.3
            ds, ns = fn(s, *args)
            s = s - ds[:, None] * ns
            gap = np.sqrt(((x[:, None] - s[None]) ** 2).sum(-1)).min(1)
            self.assertGreater((gap - np.abs(d)).min(), -1e-9)

    def test_the_present_blend_depends_on_the_order(self):
        # the table of §7: three spheres, radius 0.3, 0.35 from the centre, k 0.3
        c = 0.35 * np.array([[np.cos(a), np.sin(a), 0] for a in 2 * np.pi * np.arange(3) / 3])
        z = np.linspace(0, 0.6, 60001)
        p = np.c_[np.tile(0.4 * c[0][:2], (len(z), 1)), z]
        d = np.array([np.linalg.norm(p - s, axis=1) - 0.3 for s in c])
        top = lambda f: z[np.flatnonzero(f <= 0)[-1]]
        chain = [top(blend_quad(blend_quad(d[i], d[j], 0.3), d[k], 0.3)) for i, j, k in ((0, 1, 2), (1, 2, 0))]
        self.assertAlmostEqual(chain[0], 0.24436, places=4)
        self.assertAlmostEqual(chain[1], 0.25900, places=4)
        a, b = (top(blend_round(d[o], 0.3)[0]) for o in ([0, 1, 2], [1, 2, 0]))
        self.assertEqual(a, b)


if __name__ == "__main__":
    unittest.main()
