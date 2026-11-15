"""Independent regression for the traveling-cycle root seam diagnostic.

Run: python -m unittest discover -s tools/iterate -p 'test_gait_root_seam.py'
"""
import math
import unittest
from leg_gait_ik import audit_unwrapped_root_seam


class RootSeamTests(unittest.TestCase):
    def test_unwrapped_root_removes_large_terminal_reset(self):
        for fps in (15, 60, 120):
            with self.subTest(fps=fps):
                result = audit_unwrapped_root_seam(fps=fps)
                self.assertTrue(math.isfinite(result["unwrapped_terminal_foot_error_m"]))
                self.assertLess(result["unwrapped_terminal_foot_error_m"],
                                result["wrapped_terminal_foot_error_m"])
                self.assertAlmostEqual(result["root_endpoint_unwrapped_m"], 0.46)

    def test_parameterized_stride_and_leg_geometry(self):
        result = audit_unwrapped_root_seam(
            fps=30, stride=0.35, thigh=0.90, shin=0.85, hip_height=1.54)
        self.assertAlmostEqual(result["root_endpoint_unwrapped_m"], 0.35)
        self.assertGreater(result["wrapped_terminal_foot_error_m"], 0.0)

    def test_invalid_inputs(self):
        for kwargs in ({"fps": 0}, {"probes_per_interval": 0},
                       {"stride": float("nan")}, {"stance_fraction": 1.0},
                       {"hip_height": 0}):
            with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                audit_unwrapped_root_seam(**kwargs)


if __name__ == "__main__":
    unittest.main()
