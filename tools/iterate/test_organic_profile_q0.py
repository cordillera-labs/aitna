"""Q0: continuous tapered elliptical rest-profile experiment (not canonical mesh data).

Run: python3 -m unittest tools.iterate.test_organic_profile_q0 -v
This field is evaluated on a stable longitudinal/rest-angle domain; vertex
sampling is a consumer operation only. No Aitna source grammar is ratified.
"""
import math
import unittest


def profile(s, theta, length=1.0, major=0.19, minor=0.14):
    """Rest-space ellipse on (s, theta), with C1 tapered ends and mid-belly.

    Coordinates: x is the longitudinal axis, y/z form the cross section.
    The nonzero end caps deliberately require separate watertight closure
    in a downstream surface consumer.
    """
    if not all(math.isfinite(v) for v in (s, theta, length, major, minor)):
        raise ValueError("profile parameters must be finite")
    if length <= 0 or major <= 0 or minor <= 0 or not 0 <= s <= 1:
        raise ValueError("invalid rest-domain coordinate or dimensions")
    # A polynomial with zero slope at both ends; no tessellation dependence.
    taper = 0.65 + 0.35 * (4 * s * (1 - s)) ** 2
    return (length * s, major * taper * math.cos(theta),
            minor * taper * math.sin(theta))


def section_area(s, major=0.19, minor=0.14):
    taper = 0.65 + 0.35 * (4 * s * (1 - s)) ** 2
    return math.pi * major * minor * taper * taper


class OrganicProfileQ0(unittest.TestCase):
    def test_elliptical_taper_and_end_derivatives(self):
        self.assertGreater(section_area(0.5), section_area(0))
        self.assertAlmostEqual(section_area(0), section_area(1), places=14)
        self.assertGreater(profile(0.5, 0)[1], profile(0.5, math.pi / 2)[2])
        h = 1e-5
        for endpoint, neighbor in ((0, h), (1, 1-h)):
            derivative = (section_area(neighbor)-section_area(endpoint))/h
            self.assertLess(abs(derivative), 1e-4)

    def test_tessellation_independent_chart_and_positive_area(self):
        # Sampling density changes only the numerical estimate, not the field.
        analytic = sum(section_area(i/4096) for i in range(1, 4096))/4096
        for segments in (32, 128, 512):
            estimate = sum(section_area((i+0.5)/segments)
                           for i in range(segments))/segments
            self.assertLess(abs(estimate-analytic), 3e-5)
            for i in range(segments+1):
                s = i/segments
                self.assertGreater(section_area(s), 0)
                a, b = profile(s, 0), profile(s, 2*math.pi)
                self.assertLess(math.dist(a, b), 1e-12)

    def test_invalid_domain_rejected(self):
        for s in (-0.01, 1.01, math.nan):
            with self.assertRaises(ValueError):
                profile(s, 0)


if __name__ == "__main__":
    unittest.main()
