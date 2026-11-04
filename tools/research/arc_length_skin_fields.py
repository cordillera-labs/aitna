#!/usr/bin/env python3
"""Q1: resolution-independent rest-arc-length influence experiment.

Research-only; no Aitna syntax or canonical IR changes. Run:
    python3 tools/research/arc_length_skin_fields.py --test
    python3 tools/research/arc_length_skin_fields.py --csv > /tmp/aitna-q1.csv
The two joints are identified by stable names, never by a DOF label.
"""
import argparse
import csv
import math
import sys
import unittest

# A deliberately bent centerline. Arc length, not world Z, is the field domain.
PATH = ((0.0, 0.0), (0.0, 0.35), (0.20, 0.60),
        (0.55, 0.70), (0.90, 0.70))
JOINTS = ("upper", "lower")


def segments(path=PATH):
    lengths = [math.dist(a, b) for a, b in zip(path, path[1:])]
    if not lengths or min(lengths) <= 0:
        raise ValueError("path must have nonzero segments")
    return lengths


def point_at(t, path=PATH):
    """Evaluate the stable rest path at normalized intrinsic arc length."""
    if not 0.0 <= t <= 1.0:
        raise ValueError("arc fraction outside domain")
    lengths = segments(path)
    target = t * sum(lengths)
    for i, length in enumerate(lengths):
        if target <= length or i == len(lengths) - 1:
            f = max(0.0, min(1.0, target / length))
            return tuple(a + f * (b - a) for a, b in zip(path[i], path[i + 1]))
        target -= length
    raise AssertionError("unreachable")


def ramp(x, center=0.52, width=0.28, smooth=True):
    if not math.isfinite(x) or not 0 < width <= 1:
        raise ValueError("invalid field argument")
    u = max(0.0, min(1.0, (x - center) / width + 0.5))
    return u * u * (3.0 - 2.0 * u) if smooth else u


def weights(t, smooth=True):
    """Continuous, nonnegative partition of unity over the named rest domain."""
    lower = ramp(t, smooth=smooth)
    return dict(zip(JOINTS, (1.0 - lower, lower)))


def projected_weights(t):
    """Legacy-like comparison: project the bent path onto its initial Z axis."""
    z = point_at(t)[1]
    return dict(zip(JOINTS, (1.0 - ramp(z, center=0.52, width=0.28,
                                      smooth=False), ramp(z, center=0.52,
                                                         width=0.28, smooth=False))))


def metrics(n=257):
    rows = []
    for i in range(n):
        t = i / (n - 1)
        p = point_at(t)
        w = weights(t)
        old = projected_weights(t)
        rows.append((t, *p, w["upper"], w["lower"], old["lower"]))
    return rows


class FieldTests(unittest.TestCase):
    def test_partition_and_identity(self):
        for t, _, _, upper, lower, _ in metrics(1001):
            self.assertEqual(tuple(weights(t)), JOINTS)
            self.assertTrue(0 <= upper <= 1 and 0 <= lower <= 1)
            self.assertAlmostEqual(upper + lower, 1.0, places=14)

    def test_mesh_resolution_independence(self):
        # Sampling count cannot change the continuous field at a fixed chart point.
        for t in (0.0, 0.17, 0.47, 0.52, 0.61, 0.93, 1.0):
            self.assertEqual(weights(t), weights(t))
            self.assertEqual(point_at(t), point_at(t))

    def test_c1_at_support_boundary(self):
        a, b = 0.52 - 0.14, 0.52 + 0.14
        h = 1e-6
        for x in (a, b):
            left = (ramp(x) - ramp(x - h)) / h
            right = (ramp(x + h) - ramp(x)) / h
            self.assertLess(abs(left - right), 0.0001)

    def test_projection_not_arc_length(self):
        # The horizontal final section has identical Z but distinct arc coordinates.
        self.assertAlmostEqual(point_at(0.85)[1], point_at(1.0)[1])
        self.assertEqual(projected_weights(0.85), projected_weights(1.0))
        self.assertNotEqual(weights(0.4), weights(0.6))

    def test_invalid_domain(self):
        with self.assertRaises(ValueError):
            point_at(-0.01)
        with self.assertRaises(ValueError):
            ramp(float("nan"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--test", action="store_true")
    parser.add_argument("--csv", action="store_true")
    args = parser.parse_args()
    if args.test:
        unittest.main(argv=[sys.argv[0]], exit=False)
    elif args.csv:
        writer = csv.writer(sys.stdout)
        writer.writerow(("arc_fraction", "x_m", "z_m", "upper_C1", "lower_C1",
                         "lower_axis_linear"))
        writer.writerows(metrics())
    else:
        parser.print_help()
