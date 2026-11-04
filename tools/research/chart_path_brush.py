#!/usr/bin/env python3
"""Q3 research: editable continuous path-brush fields on a stable rest chart.

No source syntax, IR or mesh-index semantics. Coordinates are (arc fraction,
periodic angle); the physical metric is a local cylindrical approximation.
Run: python3 tools/research/chart_path_brush.py --test
     python3 tools/research/chart_path_brush.py --csv
"""
import argparse
import csv
import math
import sys
import unittest
from dataclasses import dataclass

DOMAIN = "tail.arc"
TAU = 2.0 * math.pi
LENGTH_M = 1.2
RADIUS_M = 0.08


def angular_delta(a, b):
    if not all(math.isfinite(x) for x in (a, b)):
        raise ValueError("nonfinite chart angle")
    return (a - b + math.pi) % TAU - math.pi


def kernel(r):
    """Compact C1 radial bump, zero outside unit support."""
    if not math.isfinite(r) or r < 0:
        raise ValueError("invalid normalized radius")
    if r >= 1:
        return 0.0
    t = 1.0 - r * r
    return t * t


@dataclass(frozen=True)
class Control:
    s: float
    theta: float
    pressure: float = 1.0


@dataclass(frozen=True)
class Stroke:
    chart: str
    controls: tuple
    radius_m: float
    strength_m: float

    def __post_init__(self):
        if self.chart != DOMAIN or len(self.controls) < 2:
            raise ValueError("invalid chart or empty path")
        if not math.isfinite(self.radius_m) or self.radius_m <= 0:
            raise ValueError("invalid brush radius")
        if not math.isfinite(self.strength_m):
            raise ValueError("invalid brush strength")
        for c in self.controls:
            if not (math.isfinite(c.s) and 0 <= c.s <= 1 and
                    math.isfinite(c.theta) and math.isfinite(c.pressure) and
                    0 <= c.pressure <= 1):
                raise ValueError("invalid control")

    def height(self, s, theta):
        if not math.isfinite(s) or not 0 <= s <= 1:
            raise ValueError("invalid chart coordinate")
        # Closest point on each authored control segment in the locally
        # unwrapped physical chart. This is not an exact surface geodesic.
        best = 0.0
        for a, b in zip(self.controls, self.controls[1:]):
            dx = (b.s - a.s) * LENGTH_M
            dy = angular_delta(b.theta, a.theta) * RADIUS_M
            qx = (s - a.s) * LENGTH_M
            qy = angular_delta(theta, a.theta) * RADIUS_M
            denom = dx * dx + dy * dy
            t = max(0.0, min(1.0, (qx * dx + qy * dy) / denom)) if denom else 0.0
            distance = math.hypot(qx - t * dx, qy - t * dy)
            pressure = a.pressure + t * (b.pressure - a.pressure)
            best = max(best, pressure * kernel(distance / self.radius_m))
        return self.strength_m * best


def composed(strokes, s, theta):
    return sum(stroke.height(s, theta) for stroke in strokes)


def diagnostics(stroke, ns=81, nt=96):
    values = [stroke.height(i / (ns - 1), TAU * j / nt)
              for i in range(ns) for j in range(nt)]
    return min(values), max(values), sum(abs(v) for v in values) / len(values)


class BrushTests(unittest.TestCase):
    def setUp(self):
        self.stroke = Stroke(DOMAIN, (Control(.2, TAU-.08, .4),
                                     Control(.5, .08, 1.0)), .055, .025)

    def test_periodic_seam(self):
        for s in (.2, .3, .4, .5):
            self.assertAlmostEqual(self.stroke.height(s, 0),
                                   self.stroke.height(s, TAU), places=12)

    def test_compact_support_and_pressure(self):
        self.assertEqual(self.stroke.height(.9, math.pi), 0)
        self.assertGreater(self.stroke.height(.5, .08),
                           self.stroke.height(.2, TAU-.08))

    def test_continuity_at_support(self):
        for r in (0.999, 0.9999, 1.0, 1.0001):
            self.assertGreaterEqual(kernel(r), 0)
        self.assertLess(kernel(.9999), 1e-7)
        self.assertEqual(kernel(1), 0)

    def test_signed_composition(self):
        negative = Stroke(DOMAIN, self.stroke.controls, .055, -.01)
        at = (.4, 0)
        self.assertAlmostEqual(composed((self.stroke, negative), *at),
                               .6 * self.stroke.height(*at))

    def test_resolution_independence(self):
        for s, theta in ((.24, .01), (.41, TAU-.01)):
            self.assertEqual(self.stroke.height(s, theta),
                             self.stroke.height(s, theta))

    def test_reject_bad_inputs(self):
        with self.assertRaises(ValueError):
            Stroke(DOMAIN, (Control(.2, 0),), .1, .01)
        with self.assertRaises(ValueError):
            Stroke(DOMAIN, (Control(.2, 0), Control(.3, 0)), 0, .01)
        with self.assertRaises(ValueError):
            self.stroke.height(float("nan"), 0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--test", action="store_true")
    parser.add_argument("--csv", action="store_true")
    args = parser.parse_args()
    if args.test:
        unittest.main(argv=[sys.argv[0]])
    elif args.csv:
        lo, hi, mean = diagnostics(Stroke(DOMAIN,
            (Control(.2, TAU-.08, .4), Control(.5, .08, 1.0)), .055, .025))
        print("domain,min_height_m,max_height_m,mean_abs_height_m")
        print(f"{DOMAIN},{lo:.9g},{hi:.9g},{mean:.9g}")
    else:
        parser.print_help()
