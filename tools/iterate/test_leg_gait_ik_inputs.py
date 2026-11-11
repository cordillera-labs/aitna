"""Regression tests for analytic gait input validation (stdlib unittest)."""
import math
import io
import csv
import contextlib
from unittest.mock import patch
import unittest

from leg_gait_ik import gait, forward_leg, solve_leg, validate, validate_period_invariance, sample_times, main, smooth, foot_kinematics, joint_kinematics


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

    def test_full_cycle_fk_and_contact_across_periods(self):
        """Exercise the reference gait's physical acceptance checks in required CI."""
        for period in (1.2, 2.4, 4.8):
            with self.subTest(period=period):
                report = validate(samples=241, period=period)
                self.assertLess(report["max_fk_error_m"], 1e-9)
                self.assertLess(report["stance_slide"], 1e-12)
                self.assertLess(report["seam_velocity_jump_rad_per_s"], 0.002)
                self.assertGreater(report["swing_clearance_m"], 0.15)
                self.assertLess(report["landing_speed_m_per_s"], 1e-3)

    def test_gait_pose_is_period_invariant(self):
        """Time scaling changes speed, never the pose at an equal phase."""
        report = validate_period_invariance(periods=(1.2, 2.4, 4.8), samples=241)
        self.assertLess(report["max_pose_difference"], 1e-12)

    def test_export_sampling_ends_at_exact_duration(self):
        """Non-integral frame durations must not emit out-of-window keys."""
        for period, fps in ((2.4, 60), (2.405, 60), (0.001, 60), (1.0, 7)):
            with self.subTest(period=period, fps=fps):
                times = sample_times(period, fps)
                self.assertEqual(times[0], 0.0)
                self.assertEqual(times[-1], period)
                self.assertTrue(all(a < b for a, b in zip(times, times[1:])))
                self.assertTrue(all(0 <= t <= period for t in times))
                self.assertLessEqual(max((b-a for a, b in zip(times, times[1:])), default=0), 1/fps + 1e-12)

    def test_partial_final_frame_is_not_dropped_by_absolute_tolerance(self):
        """A genuine fractional frame must survive even at subnanosecond scale."""
        period = 1 / 60 + 5e-13
        times = sample_times(period, 60)
        self.assertEqual(times, [0.0, 1 / 60, period])
        self.assertTrue(all(a < b for a, b in zip(times, times[1:])))
        # A duration smaller than a frame still needs its own endpoint.
        self.assertEqual(sample_times(4e-13, 60), [0.0, 4e-13])

    def test_exact_binary64_frame_boundary_and_bounded_allocation(self):
        self.assertEqual(sample_times(1.0, 60)[-2:], [59 / 60, 1.0])
        with self.assertRaisesRegex(ValueError, "ten million"):
            sample_times(1e12, 60)

    def test_export_sampling_rejects_invalid_duration_and_rate(self):
        for period, fps in ((0, 60), (-1, 60), (math.nan, 60),
                            (math.inf, 60), (2.4, 0), (2.4, -10),
                            (2.4, 60.5)):
            with self.subTest(period=period, fps=fps):
                with self.assertRaises(ValueError):
                    sample_times(period, fps)

    def test_csv_export_uses_exact_final_timestamp(self):
        """Verify the actual CLI CSV path, not only the time helper."""
        out = io.StringIO()
        with patch("sys.argv", ["leg_gait_ik.py", "--fps", "60", "--period", "2.405"]):
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                main()
        rows = list(csv.DictReader(io.StringIO(out.getvalue())))
        self.assertEqual(float(rows[-1]["time_s"]), 2.405)
        self.assertTrue(all(float(row["time_s"]) <= 2.405 for row in rows))

    def test_csv_preserves_subnanosecond_time_and_joint_precision(self):
        """The CSV is numerical interchange, not a nine-decimal display format."""
        period = 0.0000000004
        out = io.StringIO()
        with patch("sys.argv", ["leg_gait_ik.py", "--fps", "60", "--period", str(period)]), \
             patch("leg_gait_ik.validate"), patch("leg_gait_ik.validate_period_invariance"):
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
                main()
        rows = list(csv.DictReader(io.StringIO(out.getvalue())))
        self.assertEqual(len(rows), 2)
        self.assertEqual(float(rows[-1]["time_s"]), period)
        for row, t in zip(rows, sample_times(period, 60)):
            self.assertEqual(float(row["time_s"]), t)
            expected = gait(t, period=period)
            for key, value in zip(("hip_flex_rad", "knee_flex_rad", "ankle_pitch_rad",
                                   "foot_x_world", "foot_z_world", "stance_contact"), expected):
                self.assertEqual(float(row[key]), float(value))

    def test_swing_has_c2_contact_transitions(self):
        """Minimum-jerk swing should enter/leave stance without acceleration jumps.

        Compare finite-difference acceleration of the world-space foot on
        either side of toe-off. At the cycle seam remove the authored stride
        translation before comparing local foot coordinates.
        """
        h = 1e-4
        for period in (1.2, 2.4, 4.8):
            with self.subTest(period=period):
                def foot(phase):
                    # The analytic gait resets its world stride at phase 1.
                    # Reconstruct the left-hand endpoint in the unwrapped
                    # stride frame rather than sampling wrapped phase zero.
                    if phase == 1.0:
                        q = gait(0.0, period=period)
                        return (q[3] + 0.46, q[4])
                    q = gait(phase * period, period=period)
                    return (q[3], q[4])

                for channel in (0, 1):
                    # Toe-off: stance acceleration is zero.
                    left = (foot(0.60)[channel] - 2*foot(0.60-h)[channel]
                            + foot(0.60-2*h)[channel]) / (period*h)**2
                    right = (foot(0.60+2*h)[channel] - 2*foot(0.60+h)[channel]
                             + foot(0.60)[channel]) / (period*h)**2
                    self.assertLess(abs(right-left), 0.05)
                # Swing terminates at phase 1.0, next stance at phase 0.
                for channel in (0, 1):
                    left = (foot(1.0)[channel] - 2*foot(1.0-h)[channel]
                            + foot(1.0-2*h)[channel]) / (period*h)**2
                    self.assertLess(abs(left), 0.05)

        self.assertEqual(smooth(0.0), 0.0)
        self.assertEqual(smooth(1.0), 1.0)

    def test_analytic_swing_kinematics_matches_independent_position_differences(self):
        """Q7: physical swing velocity/acceleration must match authored foot path."""
        for period in (1.2, 2.4, 4.8):
            with self.subTest(period=period):
                h = period * 1e-4
                for phase in (0.65, 0.72, 0.83, 0.94):
                    t = period * phase
                    before = gait(t-h, period=period)
                    middle = gait(t, period=period)
                    after = gait(t+h, period=period)
                    vx, vz, ax, az = foot_kinematics(t, period=period)
                    for channel, velocity, acceleration in ((3, vx, ax), (4, vz, az)):
                        measured_v = (after[channel]-before[channel]) / (2*h)
                        measured_a = (after[channel]-2*middle[channel]+before[channel]) / h**2
                        self.assertAlmostEqual(measured_v, velocity, delta=1e-5)
                        self.assertAlmostEqual(measured_a, acceleration, delta=0.002)
                for phase in (0.0, 0.3, 0.60, 1.0):
                    self.assertEqual(foot_kinematics(phase*period, period=period),
                                     (0.0, 0.0, 0.0, 0.0))
                report = validate(period=period)
                self.assertGreater(report["peak_swing_speed_m_per_s"], 0)
                self.assertGreater(report["peak_swing_acceleration_m_per_s2"], 0)

    def test_analytic_joint_rates_match_off_keyframe_pose_differences(self):
        """Q7: Jacobian-derived rates must agree with independently sampled IK."""
        for period in (1.2, 2.4, 4.8):
            for phase in (0.15, 0.4, 0.67, 0.83, 0.95):
                with self.subTest(period=period, phase=phase):
                    t = period * phase
                    dt = period * 1e-5
                    before = gait(t-dt, period=period)[:3]
                    after = gait(t+dt, period=period)[:3]
                    expected = joint_kinematics(t, period=period)
                    for measured, analytic in zip(
                        ((b-a)/(2*dt) for a,b in zip(before,after)), expected
                    ):
                        self.assertAlmostEqual(measured, analytic, delta=1e-5)
            self.assertGreater(validate(period=period)["peak_joint_rate_rad_per_s"], 0)

    def test_nominal_gait_is_finite(self):
        for i in range(241):
            result = gait(i * 0.01)
            self.assertTrue(all(math.isfinite(x) for x in result))


if __name__ == "__main__":
    unittest.main()
