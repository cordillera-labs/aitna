"""Regression tests for non-frame-aligned traveling gait cycle seams."""
import math
import unittest

from tools.iterate.leg_gait_ik import (
    audit_traveling_glb_interpolation,
    sample_times,
    traveling_sample_times,
)


class TravelingCycleSeamTests(unittest.TestCase):
    def test_nonintegral_frame_cycle_has_exact_seams(self):
        period, fps, cycles = 2.405, 60, 3
        keys = traveling_sample_times(period, fps, cycles)
        self.assertEqual(keys[0], 0.0)
        self.assertEqual(keys[-1], period * cycles)
        self.assertIn(period, keys)
        self.assertIn(period * 2, keys)
        self.assertTrue(all(a < b for a, b in zip(keys, keys[1:])))
        self.assertNotIn(period, sample_times(period * cycles, fps))

    def test_frame_aligned_seams_not_duplicated(self):
        keys = traveling_sample_times(2.4, 60, 2)
        self.assertEqual(len(keys), len(set(keys)))
        self.assertTrue(all(math.isfinite(t) for t in keys))
        self.assertIn(2.4, keys)

    def test_nonintegral_cycle_audit_runs(self):
        report = audit_traveling_glb_interpolation(
            period=2.405, fps=60, cycles=2, probes_per_interval=2)
        self.assertGreater(report["stance_probes"], 0)
        self.assertTrue(math.isfinite(report["max_off_keyframe_foot_error_m"]))

    def test_invalid_cycle_count_rejected(self):
        with self.assertRaises(ValueError):
            traveling_sample_times(2.4, 60, 1)


if __name__ == "__main__":
    unittest.main()
