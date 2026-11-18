"""Q1: continuous C1 skin influences measured along physical path arc length.

Run: python3 -m unittest tools.iterate.test_arc_length_influence_q1 -v
Research-only field semantics; no new Aitna grammar or canonical vertex arrays.
"""
import math
import unittest


def smoothstep01(x):
    """Reference polynomial for existing smoothstep(field,lo,hi)."""
    if not math.isfinite(x):
        raise ValueError("nonfinite argument")
    u = max(0., min(1., x))
    return u * u * (3. - 2. * u)


def arc_length(t, *, length=1., bend=.3, steps=512):
    """Metric length along c(t)=(length*t,bend*sin(pi*t),0)."""
    if not all(map(math.isfinite, (t, length, bend))) or not 0 <= t <= 1 or length <= 0 or steps < 2:
        raise ValueError("invalid path coordinate or dimensions")
    dt = t / steps
    return math.fsum(math.hypot(length, bend * math.pi * math.cos(math.pi * (i + .5) * dt))
                     for i in range(steps)) * dt


def influence(t, *, length=1., bend=.3, center_fraction=.5, width_fraction=.25):
    """Parent/child weights derived from a C1 scalar spatial mask."""
    if not 0 < width_fraction <= 1 or not 0 <= center_fraction <= 1:
        raise ValueError("invalid influence support")
    total = arc_length(1., length=length, bend=bend)
    s = arc_length(t, length=length, bend=bend) / total
    child = smoothstep01((s - center_fraction) / width_fraction + .5)
    return (1. - child, child)


class ArcLengthInfluenceQ1(unittest.TestCase):
    def test_partition_of_unity_and_monotonicity(self):
        for bend in (0., .3, .8):
            weights = [influence(i / 100, bend=bend) for i in range(101)]
            for parent, child in weights:
                self.assertAlmostEqual(parent + child, 1., places=14)
                self.assertGreaterEqual(min(parent, child), 0.)
                self.assertLessEqual(max(parent, child), 1.)
            self.assertTrue(all(a[1] <= b[1] for a, b in zip(weights, weights[1:])))

    def test_straight_path_matches_axis_projection(self):
        for i in range(101):
            t = i / 100
            self.assertAlmostEqual(influence(t, bend=0.)[1],
                                   smoothstep01((t - .5) / .25 + .5), places=12)

    def test_bent_path_differs_from_axis_projection(self):
        delta = abs(influence(.43, bend=.8)[1] - smoothstep01((.43 - .5) / .25 + .5))
        self.assertGreater(delta, .001)

    def test_c1_at_support_edges(self):
        for edge in (.375, .625):
            h = 1e-4
            left = (influence(edge, bend=0.)[1] - influence(edge-h, bend=0.)[1]) / h
            right = (influence(edge+h, bend=0.)[1] - influence(edge, bend=0.)[1]) / h
            self.assertLess(abs(left), .01)
            self.assertLess(abs(right), .01)

    def test_uniform_physical_scale_invariance(self):
        for t in (.1, .3, .5, .7, .9):
            a = influence(t, length=1., bend=.3)
            b = influence(t, length=3., bend=.9)
            self.assertLess(max(abs(x-y) for x, y in zip(a, b)), 1e-12)


if __name__ == "__main__":
    unittest.main()
