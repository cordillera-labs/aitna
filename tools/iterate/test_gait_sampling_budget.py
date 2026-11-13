"""Regression tests for analytic gait sampling acceptance, independent of GLB."""
import math
import unittest

from tools.iterate.leg_gait_ik import (
    audit_linear_sampling, recommend_sampling_fps, sample_times,
    gait, forward_leg, joint_kinematics, foot_kinematics,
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

    def test_partial_final_frame_retained(self):
        # The authored endpoint is not necessarily on the FPS grid.
        times = sample_times(1.05, 10)
        self.assertEqual(times[0], 0.0)
        self.assertEqual(times[-1], 1.05)
        self.assertEqual(len(times), 12)
        self.assertTrue(all(b > a for a, b in zip(times, times[1:])))
        self.assertAlmostEqual(times[-2], 1.0)

    def test_subframe_clip_has_two_keys_and_can_be_audited(self):
        # A clip shorter than one frame still has a nonempty interval.
        times = sample_times(0.001, 24)
        self.assertEqual(times, [0.0, 0.001])
        audit = audit_linear_sampling(period=0.001, fps=24)
        self.assertEqual(audit["key_count"], 2)
        self.assertTrue(all(math.isfinite(v) for v in
                            audit["max_joint_error_rad"].values()))

    def test_exact_frame_endpoint_not_duplicated(self):
        times = sample_times(2.0, 24)
        self.assertEqual(len(times), 49)
        self.assertEqual(times[-1], 2.0)
        self.assertTrue(all(b > a for a, b in zip(times, times[1:])))

    def test_analytic_joint_rates_match_off_keyframe_derivatives(self):
        # The Jacobian oracle must differentiate q(t), not sampled keys.
        period = 2.4
        h = 1e-5
        for phase in (0.10, 0.35, 0.58, 0.63, 0.78, 0.95):
            t = period * phase
            rates = joint_kinematics(t, period=period)
            before = gait(t-h, period=period)[:3]
            after = gait(t+h, period=period)[:3]
            for axis, (rate, a, b) in enumerate(zip(rates, before, after)):
                self.assertAlmostEqual(rate, (b-a)/(2*h), delta=2e-4,
                                       msg=f"axis {axis}, phase {phase}")

    def test_fk_reconstructs_world_foot_at_off_keyframe_times(self):
        period = 2.4
        stride = 0.46
        for phase in (0.013, 0.217, 0.599, 0.601, 0.737, 0.983):
            t = period * phase
            hip, knee, _, world_x, world_z, _ = gait(t, period=period)
            x, z = forward_leg(hip, knee)
            self.assertAlmostEqual(x + stride*phase, world_x, delta=1e-9)
            self.assertAlmostEqual(z + 1.52, world_z, delta=1e-9)

    def test_stance_foot_velocity_and_acceleration_are_zero(self):
        for phase in (0.0, 0.2, 0.59):
            self.assertEqual(foot_kinematics(2.4*phase), (0.0,)*4)

    def test_invalid_budgets_and_rates_rejected(self):
        for value in (0, -1, math.inf, math.nan):
            with self.subTest(value=value), self.assertRaises(ValueError):
                recommend_sampling_fps(max_error_rad=value)
        with self.assertRaises(ValueError):
            recommend_sampling_fps(initial_fps=60, max_fps=30)


if __name__ == "__main__":
    unittest.main()
