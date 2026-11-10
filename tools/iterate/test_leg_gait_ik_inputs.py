"""Regression tests for analytic gait input validation (stdlib unittest)."""
import math
import unittest

from leg_gait_ik import gait, forward_leg, solve_leg


class GaitInputValidation(unittest.TestCase):
    def test_rejects_nonfinite_inputs(self):
        for name in ("t", "period", "stance_fraction", "stride", "hip_height", "clearance"):
            for value in (math.nan, math.inf, -math.inf):
                with self.subTest(parameter=name, value=value):
                    with self.assertRaises(ValueError):
                        gait(0.25, **{name: value}) if name != "t" else gait(value)

    def test_rejects_degenerate_geometry(self):
        for kwargs in ({"period": 0}, {"stance_fraction": 0},
                       {"stance_fraction": 1}, {"stride": 0},
                       {"clearance": -0.1}, {"hip_height": 0}):
            with self.subTest(kwargs=kwargs):
                with self.assertRaises(ValueError):
                    gait(0.25, **kwargs)

    def test_ik_fk_reconstruction_across_reachable_targets(self):
        """Independent FK must recover each IK target, including near extension."""
        # Every grid point must be strictly within the 0.88 + 0.84 m reach.
        # At x=±0.40, z=-1.70 has radius 1.7464 m and is unreachable.
        for x in (-0.40, -0.20, 0.0, 0.20, 0.40):
            for z in (-1.65, -1.60, -1.50, -1.30):
                with self.subTest(x=x, z=z):
                    hip, knee = solve_leg(x, z)
                    recovered_x, recovered_z = forward_leg(hip, knee)
                    self.assertAlmostEqual(recovered_x, x, delta=1e-10)
                    self.assertAlmostEqual(recovered_z, z, delta=1e-10)

    def test_near_full_extension_reconstructs(self):
        hip, knee = solve_leg(0.0, -1.719)
        x, z = forward_leg(hip, knee)
        self.assertAlmostEqual(x, 0.0, delta=1e-10)
        self.assertAlmostEqual(z, -1.719, delta=1e-10)

    def test_unreachable_ik_targets_fail_closed(self):
        for x, z in ((0, 0), (0, -1.72), (0, -2.0), (2.0, 0)):
            with self.subTest(x=x, z=z):
                with self.assertRaises(ValueError):
                    solve_leg(x, z)

    def test_ik_rejects_nonfinite_and_degenerate_inputs(self):
        for value in (math.nan, math.inf, -math.inf):
            for args in ((value, -1.5), (0.2, value),
                         (0.2, -1.5, value, 0.84),
                         (0.2, -1.5, 0.88, value)):
                with self.subTest(args=args):
                    with self.assertRaises(ValueError):
                        solve_leg(*args)
        for lengths in ((0, 0.84), (-0.88, 0.84),
                        (0.88, 0), (0.88, -0.84)):
            with self.subTest(lengths=lengths):
                with self.assertRaises(ValueError):
                    solve_leg(0.2, -1.5, *lengths)

    def test_nominal_gait_is_finite(self):
        for i in range(241):
            result = gait(i * 0.01)
            self.assertTrue(all(math.isfinite(x) for x in result))


if __name__ == "__main__":
    unittest.main()
