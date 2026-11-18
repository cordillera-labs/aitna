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



def sample_closed_surface(longitudinal=32, radial=24, *, length=1.0, major=0.19, minor=0.14):
    """Disposable watertight consumer mesh; canonical shape remains profile(s,theta)."""
    if not isinstance(longitudinal, int) or not isinstance(radial, int) or longitudinal < 2 or radial < 3:
        raise ValueError("insufficient tessellation")
    # Validate dimensions even if the consumer is called without a separate chart sample.
    profile(0.0, 0.0, length, major, minor)
    vertices = [profile(i / longitudinal, 2 * math.pi * j / radial, length, major, minor)
                for i in range(longitudinal + 1) for j in range(radial)]
    faces = []
    for i in range(longitudinal):
        for j in range(radial):
            a = i * radial + j
            b = i * radial + (j + 1) % radial
            c = (i + 1) * radial + j
            d = (i + 1) * radial + (j + 1) % radial
            faces.extend(((a, b, c), (b, d, c)))
    start, end = len(vertices), len(vertices) + 1
    vertices.extend(((0., 0., 0.), (length, 0., 0.)))
    for j in range(radial):
        nxt = (j + 1) % radial
        faces.append((start, nxt, j))
        faces.append((end, longitudinal * radial + j, longitudinal * radial + nxt))
    return vertices, faces


def signed_volume(vertices, faces):
    return math.fsum(
        (vertices[a][0] * (vertices[b][1] * vertices[c][2] - vertices[b][2] * vertices[c][1])
         + vertices[a][1] * (vertices[b][2] * vertices[c][0] - vertices[b][0] * vertices[c][2])
         + vertices[a][2] * (vertices[b][0] * vertices[c][1] - vertices[b][1] * vertices[c][0])) / 6
        for a, b, c in faces)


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


    def test_closed_consumer_manifold_and_volume_convergence(self):
        reference = sum(section_area((i + 0.5) / 8192) for i in range(8192)) / 8192
        errors = []
        for longitudinal, radial in ((12, 12), (24, 24), (48, 48)):
            vertices, faces = sample_closed_surface(longitudinal, radial)
            edges = {}
            for a, b, c in faces:
                self.assertEqual(len({a, b, c}), 3)
                for u, v in ((a, b), (b, c), (c, a)):
                    edges.setdefault(tuple(sorted((u, v))), []).append((u, v))
            self.assertTrue(all(len(uses) == 2 and uses[0] == uses[1][::-1]
                                for uses in edges.values()))
            self.assertEqual(len(vertices) - len(edges) + len(faces), 2)
            volume = signed_volume(vertices, faces)
            self.assertGreater(volume, 0)
            errors.append(abs(volume - reference))
        self.assertLess(errors[2], errors[1])
        self.assertLess(errors[1], errors[0])
        self.assertLess(errors[2], 0.0003)

    def test_scaled_consumer_preserves_chart_and_volume(self):
        # A consumer must honor physical dimensions, including its cap locations.
        for length, major, minor in ((2.0, 0.19, 0.14), (0.7, 0.31, 0.08)):
            vertices, faces = sample_closed_surface(48, 48, length=length, major=major, minor=minor)
            self.assertEqual(vertices[-1], (length, 0., 0.))
            self.assertEqual(vertices[0], profile(0, 0, length, major, minor))
            self.assertEqual(vertices[48 * 48], profile(1, 0, length, major, minor))
            expected = length * math.fsum(section_area((i + 0.5) / 8192, major, minor)
                                          for i in range(8192)) / 8192
            self.assertLess(abs(signed_volume(vertices, faces) - expected) / expected, 0.005)

    def test_invalid_domain_rejected(self):
        for s in (-0.01, 1.01, math.nan):
            with self.assertRaises(ValueError):
                profile(s, 0)


if __name__ == "__main__":
    unittest.main()
