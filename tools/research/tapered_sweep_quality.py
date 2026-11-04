#!/usr/bin/env python3
"""Q0 continuous elliptical/tapered sweep; research-only, no syntax change.

python3 tools/research/tapered_sweep_quality.py --test
python3 tools/research/tapered_sweep_quality.py --csv > /tmp/aitna-q0.csv
Named stable rest domain: tail.arc; sampled rows are measurement artifacts only.
"""
import argparse
import csv
import math
import sys
import unittest

DOMAIN = "tail.arc"
LENGTH_M = 1.2
BASE_RADIUS_M = 0.11

def profile(s, organic=True):
    """Orthogonal section radii (meters) at intrinsic rest-arc fraction."""
    if not math.isfinite(s) or not 0 <= s <= 1:
        raise ValueError("outside tail.arc")
    if not organic:
        return BASE_RADIUS_M, BASE_RADIUS_M
    taper = (1. - 0.82*s)**1.35
    swell = 1. + 0.20*math.exp(-((s-0.24)/0.17)**2)
    return BASE_RADIUS_M*1.16*taper*swell, BASE_RADIUS_M*0.77*taper*swell

def center(s):
    if not math.isfinite(s) or not 0 <= s <= 1:
        raise ValueError("outside tail.arc")
    return (LENGTH_M*s, 0.12*math.sin(math.pi*s), 0.)

def point(s, theta, organic=True):
    """Stable continuous chart (s, theta modulo 2pi) -> rest-space point."""
    x, y, z = center(s)
    dx, dy = LENGTH_M, 0.12*math.pi*math.cos(math.pi*s)
    norm = math.hypot(dx, dy)
    nx, ny = -dy/norm, dx/norm
    a, b = profile(s, organic)
    return (x+a*math.cos(theta)*nx, y+a*math.cos(theta)*ny,
            z+b*math.sin(theta))

def section_area(s, organic=True):
    a, b = profile(s, organic)
    return math.pi*a*b

def measurements(n=101):
    for i in range(n):
        s = i/(n-1)
        a, b = profile(s)
        yield (s, a, b, section_area(s), section_area(s, False),
               section_area(s)/section_area(s, False))

class QualityTests(unittest.TestCase):
    def test_chart_seam(self):
        for s in (0., .13, .5, .89, 1.):
            for p, q in zip(point(s, 0), point(s, 2*math.pi)):
                self.assertAlmostEqual(p, q, places=12)

    def test_positive_taper_and_ellipticity(self):
        for s, a, b, area, _, _ in measurements(1001):
            self.assertGreater(min(a, b, area), 0.)
            self.assertGreater(a/b, 1.4)
        self.assertLess(section_area(1.), section_area(0.)*.05)

    def test_nonzero_finite_surface_jacobian(self):
        # Local area only: does not prove global non-self-intersection.
        h = 1e-5
        for s in (.01, .15, .35, .6, .85, .99):
            for k in range(16):
                theta = 2*math.pi*k/16
                ps = [(v-u)/(2*h) for v,u in zip(point(s+h,theta), point(s-h,theta))]
                pt = [(v-u)/(2*h) for v,u in zip(point(s,theta+h), point(s,theta-h))]
                cross = (ps[1]*pt[2]-ps[2]*pt[1], ps[2]*pt[0]-ps[0]*pt[2],
                         ps[0]*pt[1]-ps[1]*pt[0])
                self.assertGreater(math.sqrt(sum(c*c for c in cross)), 1e-4)

    def test_invalid_coordinates(self):
        for s in (-.1, 1.1, float("nan")):
            with self.assertRaises(ValueError):
                point(s, 0)

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--test", action="store_true")
    parser.add_argument("--csv", action="store_true")
    args = parser.parse_args()
    if args.test:
        unittest.main(argv=[sys.argv[0]])
    elif args.csv:
        writer = csv.writer(sys.stdout)
        writer.writerow(("arc_fraction","radius_normal_m","radius_binormal_m",
                         "organic_area_m2","cylinder_area_m2","area_ratio"))
        writer.writerows(measurements())
    else:
        parser.print_help()
