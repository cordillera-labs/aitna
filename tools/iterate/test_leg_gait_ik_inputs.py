"""Regression tests for analytic gait input validation (stdlib unittest)."""
import math
import unittest

from leg_gait_ik import gait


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

    def test_nominal_gait_is_finite(self):
        for i in range(241):
            result = gait(i * 0.01)
            self.assertTrue(all(math.isfinite(x) for x in result))


if __name__ == "__main__":
    unittest.main()
