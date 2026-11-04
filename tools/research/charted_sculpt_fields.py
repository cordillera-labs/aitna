#!/usr/bin/env python3
"""Q2: analytic signed normal fields on the stable tail.arc rest chart.

Research-only: no Aitna syntax or IR changes. Discrete samples are diagnostics,
not the definition. Units are meters; theta is periodic in radians.
Run: python3 tools/research/charted_sculpt_fields.py --test
     python3 tools/research/charted_sculpt_fields.py --csv
"""
import argparse
import csv
import math
import sys
import unittest

DOMAIN = "tail.arc"
LENGTH_M = 1.2
BASE_RADIUS_M = 0.11
TAU = 2.0 * math.pi


def wrapped_angle(a, b):
    return (a - b + math.pi) % TAU - math.pi


def radii(s):
    if not math.isfinite(s) or not 0 <= s <= 1:
        raise ValueError("invalid rest-chart arc fraction")
    taper = (1.0 - 0.82 * s) ** 1.35
    swell = 1.0 + 0.20 * math.exp(-((s - 0.24) / 0.17) ** 2)
    return BASE_RADIUS_M * 1.16 * taper * swell, BASE_RADIUS_M * 0.77 * taper * swell


def center(s):
    return (LENGTH_M * s, 0.12 * math.sin(math.pi * s), 0.0)


def surface(s, theta):
    """Analytic rest chart; normal derived from cross product of tangents."""
    a, b = radii(s)
    dx, dy = LENGTH_M, 0.12 * math.pi * math.cos(math.pi * s)
    length = math.hypot(dx, dy)
    nx, ny = -dy / length, dx / length
    cx, cy, cz = center(s)
    return (cx + a * math.cos(theta) * nx,
            cy + a * math.cos(theta) * ny, cz + b * math.sin(theta))


def cross(a, b):
    return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2],
            a[0]*b[1]-a[1]*b[0])


def subtract(a, b):
    return tuple(x-y for x, y in zip(a, b))


def norm(v):
    return math.sqrt(sum(x*x for x in v))


def normal(s, theta):
    h = 1e-5
    lo, hi = max(0.0, s-h), min(1.0, s+h)
    ds = tuple(x/(hi-lo) for x in subtract(surface(hi,theta),surface(lo,theta)))
    dt = tuple(x/(2*h) for x in subtract(surface(s,theta+h),surface(s,theta-h)))
    n = cross(dt, ds)
    magnitude = norm(n)
    if magnitude < 1e-10:
        raise ValueError("degenerate chart")
    return tuple(x/magnitude for x in n)


def signed_height(s, theta):
    """Continuous bicep ridge and tendon groove, physically scaled in meters.

    Angular distances use local ellipse mean radius; longitudinal distance
    uses approximate physical rest-path length, not UV/pixel distances.
    This local metric approximation is NOT a geodesic solver.
    """
    a, b = radii(s)
    radius = math.sqrt((a*a+b*b)/2)
    def bump(sc, tc, longitudinal_m, circumferential_m, amplitude_m):
        x = (s-sc)*LENGTH_M/longitudinal_m
        y = wrapped_angle(theta,tc)*radius/circumferential_m
        r2 = x*x+y*y
        return amplitude_m*math.exp(-4*r2) if r2 < 9 else 0.0
    return (bump(.32, 0.0, .23, .12, .022)
            - bump(.55, math.pi*.72, .18, .035, .009))


def sculpted(s, theta):
    p, n = surface(s,theta), normal(s,theta)
    h = signed_height(s,theta)
    return tuple(x+h*y for x,y in zip(p,n))


def area_element(fn,s,theta,h=1e-4):
    lo,hi=max(0,s-h),min(1,s+h)
    ds=tuple(x/(hi-lo) for x in subtract(fn(hi,theta),fn(lo,theta)))
    dt=tuple(x/(2*h) for x in subtract(fn(s,theta+h),fn(s,theta-h)))
    return norm(cross(ds,dt))


def diagnostics(n_s=80,n_t=64):
    min_ratio=float("inf")
    max_ratio=0.
    max_height=0.
    for i in range(1,n_s):
        s=i/n_s
        for j in range(n_t):
            theta=TAU*j/n_t
            base=area_element(surface,s,theta)
            candidate=area_element(sculpted,s,theta)
            ratio=candidate/base
            min_ratio=min(min_ratio,ratio)
            max_ratio=max(max_ratio,ratio)
            max_height=max(max_height,abs(signed_height(s,theta)))
    return min_ratio,max_ratio,max_height


class FieldTests(unittest.TestCase):
    def test_periodic_seam(self):
        for s in (.12,.32,.55,.9):
            for fn in (surface,sculpted):
                self.assertLess(norm(subtract(fn(s,0),fn(s,TAU))),1e-10)
            self.assertAlmostEqual(signed_height(s,0),signed_height(s,TAU),places=12)

    def test_signed_field(self):
        self.assertGreater(signed_height(.32,0),.015)
        self.assertLess(signed_height(.55,math.pi*.72),-.005)

    def test_mesh_independent_sampling(self):
        for s,theta in ((.32,.1),(.55,2.2),(.8,5.9)):
            p=sculpted(s,theta)
            self.assertEqual(p,sculpted(s,theta))
            self.assertTrue(all(math.isfinite(x) for x in p))

    def test_local_area_not_collapsed(self):
        minimum,maximum,_=diagnostics(30,32)
        self.assertGreater(minimum,0.1)
        self.assertLess(maximum,3.0)

    def test_invalid_domain(self):
        for s in (-.01,1.01,float("nan")):
            with self.assertRaises(ValueError):
                sculpted(s,0)


if __name__ == "__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--test",action="store_true")
    parser.add_argument("--csv",action="store_true")
    args=parser.parse_args()
    if args.test:
        unittest.main(argv=[sys.argv[0]])
    elif args.csv:
        print("domain,min_area_ratio,max_area_ratio,max_abs_height_m")
        print("%s,%.9g,%.9g,%.9g"%(DOMAIN,*diagnostics()))
    else:
        parser.print_help()
