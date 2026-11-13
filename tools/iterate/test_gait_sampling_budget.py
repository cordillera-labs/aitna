"""Regression tests for analytic gait sampling acceptance, independent of GLB."""
import math
import unittest

from tools.iterate.leg_gait_ik import (
    audit_linear_sampling, recommend_sampling_fps, sample_times,
)


class GaitSamplingBudgetTests(unittest.TestCase):
    def test_higher_rate_reduces_error(self):
        coarse = audit_linear_sampling(fps=15, probes_per_interval=8)
        fine = audit_linear_sampling(fps=120, probes_per_interval=8)
        for joint in ("hip", "knee", "ankle"):
            self.assertLess(
                fine["max_joint_error_rad"][joint],
                coarse["max_joint_error_rad"][joint],
                joint,
            )

    def test_recommended_rate_meets_budget(self):
        result = recommend_sampling_fps(
            max_error_rad=0.001, initial_fps=15, max_fps=960)
        self.assertLessEqual(result["max_error_rad"], 0.001)
        self.assertEqual(
            result["audit"]["key_count"],
            len(sample_times(2.4, result["recommended_fps"])),
        )

    def test_impossible_budget_fails_closed(self):
        with self.assertRaisesRegex(ValueError, "budget not met"):
            recommend_sampling_fps(
                max_error_rad=1e-14, initial_fps=15, max_fps=15)

    def test_invalid_budgets_and_rates_rejected(self):
        for value in (0, -1, math.inf, math.nan):
            with self.subTest(value=value), self.assertRaises(ValueError):
                recommend_sampling_fps(max_error_rad=value)
        with self.assertRaises(ValueError):
            recommend_sampling_fps(initial_fps=60, max_fps=30)


if __name__ == "__main__":
    unittest.main()
