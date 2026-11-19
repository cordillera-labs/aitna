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


def influence_at_distance(distance_meters, total_meters, *, center_fraction=.5,
                          width_fraction=.25, width_meters=None):
    """Continuous C1 mask in physical arc-length space; independent of tessellation.

    Consumers may evaluate their own rest-chart path metric and reuse this field
    without re-projecting samples onto a world axis or constructing vertex weights.
    """
    values = (distance_meters, total_meters, center_fraction, width_fraction)
    if not all(map(math.isfinite, values)) or total_meters <= 0:
        raise ValueError("invalid physical path metric")
    if not 0 <= distance_meters <= total_meters or not 0 <= center_fraction <= 1:
        raise ValueError("distance or center outside path")
    if width_meters is None:
        if not 0 < width_fraction <= 1:
            raise ValueError("invalid fractional support width")
        width = width_fraction * total_meters
    else:
        if not math.isfinite(width_meters) or width_meters <= 0:
            raise ValueError("invalid physical support width")
        width = width_meters
    # Finite inputs can still overflow products or quotients (e.g. huge
    # model extent and tiny authored width). Reject instead of silently
    # producing saturated weights or losing the transition altogether.
    center = center_fraction * total_meters
    if not math.isfinite(width) or width <= 0 or not math.isfinite(center):
        raise ValueError("unrepresentable physical influence support")
    offset = distance_meters - center
    if not math.isfinite(offset):
        raise ValueError("unrepresentable physical influence offset")
    # Avoid offset/width overflow for samples far outside the support:
    # the field is exactly constant there, and this also preserves C1.
    half_width = width / 2.
    if half_width == 0. and offset == 0.:
        # The smallest positive subnormal support has no representable half-width.
        # Preserve the exact center value instead of misclassifying it as an edge.
        child = .5
    elif offset <= -half_width:
        child = 0.
    elif offset >= half_width:
        child = 1.
    else:
        child = smoothstep01(offset / width + .5)
    return (1. - child, child)


def influence(t, *, length=1., bend=.3, center_fraction=.5, width_fraction=.25, width_meters=None):
    """Sample the continuous physical-distance mask on the reference rest chart."""
    total = arc_length(1., length=length, bend=bend)
    distance = arc_length(t, length=length, bend=bend)
    return influence_at_distance(distance, total, center_fraction=center_fraction,
                                 width_fraction=width_fraction, width_meters=width_meters)


class ArcLengthInfluenceQ1(unittest.TestCase):
    def test_distance_consumer_agrees_with_chart_sampling(self):
        for length, bend in ((1., 0.), (2., .4), (4., 1.2)):
            total = arc_length(1., length=length, bend=bend)
            for t in (.1, .35, .5, .62, .9):
                distance = arc_length(t, length=length, bend=bend)
                self.assertEqual(
                    influence_at_distance(distance, total, width_meters=.3),
                    influence(t, length=length, bend=bend, width_meters=.3))

    def test_physical_metric_rejects_invalid_distance(self):
        for distance, total in ((-1., 2.), (3., 2.), (0., 0.),
                                (float("nan"), 2.), (1., float("inf"))):
            with self.subTest(distance=distance, total=total):
                with self.assertRaises(ValueError):
                    influence_at_distance(distance, total)

    def test_extreme_finite_metrics_are_safe_or_rejected(self):
        # Large finite distances outside a narrow support saturate exactly,
        # rather than overflowing a quotient and generating NaN.
        self.assertEqual(influence_at_distance(0., 1e300, width_meters=1e-300),
                         (1., 0.))
        self.assertEqual(influence_at_distance(1e300, 1e300, width_meters=1e-300),
                         (0., 1.))
        for kwargs in (dict(width_fraction=1.),
                       dict(width_meters=1e-300)):
            self.assertAlmostEqual(influence_at_distance(5e299, 1e300, **kwargs)[0]
                                   + influence_at_distance(5e299, 1e300, **kwargs)[1], 1.)
        with self.assertRaises(ValueError):
            influence_at_distance(1., 1e308, width_fraction=1e308)

    def test_subnormal_support_preserves_center(self):
        width = math.ulp(0.)
        self.assertEqual(influence_at_distance(.5, 1., width_meters=width), (.5, .5))
        self.assertEqual(influence_at_distance(0., 1., width_meters=width), (1., 0.))
        self.assertEqual(influence_at_distance(1., 1., width_meters=width), (0., 1.))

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

    def test_physical_support_width_is_not_normalized_by_model_scale(self):
        # An authored 0.2 m transition must stay 0.2 m after rescaling the host.
        for length in (1., 2., 4.):
            # Straight centerline: t is distance / length.
            left = influence((length / 2 - .1) / length, length=length,
                             bend=0., width_meters=.2)[1]
            middle = influence(.5, length=length, bend=0., width_meters=.2)[1]
            right = influence((length / 2 + .1) / length, length=length,
                              bend=0., width_meters=.2)[1]
            self.assertAlmostEqual(left, 0., places=12)
            self.assertAlmostEqual(middle, .5, places=12)
            self.assertAlmostEqual(right, 1., places=12)

    def test_nonfinite_and_nonpositive_support_rejected(self):
        for bad in (float("nan"), float("inf"), -float("inf"), 0., -.1):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    influence(.5, width_fraction=bad)
                with self.assertRaises(ValueError):
                    influence(.5, width_meters=bad)
        for bad in (float("nan"), float("inf"), -float("inf")):
            with self.assertRaises(ValueError):
                influence(.5, center_fraction=bad)


if __name__ == "__main__":
    unittest.main()
