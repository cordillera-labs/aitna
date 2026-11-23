"""Regression tests for non-frame-aligned traveling gait cycle seams."""
import math
import unittest

from tools.iterate.leg_gait_ik import (
    audit_traveling_glb_interpolation,
    sample_times,
    traveling_sample_times,
)


class TravelingCycleSeamTests(unittest.TestCase):
    def test_traveling_cli_reuses_one_interpolation_audit_for_reporting_and_gate(self):
        """The expensive full-clip audit must not run twice for one export."""
        import contextlib
        import io
        import sys
        from unittest.mock import patch
        from tools.iterate import leg_gait_ik

        real_audit = leg_gait_ik.audit_traveling_glb_interpolation
        calls = []

        def counted_audit(*args, **kwargs):
            calls.append((args, kwargs))
            return real_audit(*args, **kwargs)

        with (patch.object(leg_gait_ik, "audit_traveling_glb_interpolation",
                           side_effect=counted_audit),
              patch.object(sys, "argv",
                           ["leg_gait_ik.py", "--traveling-root", "--cycles", "3",
                            "--fps", "24", "--period", "0.7",
                            "--max-stance-slip-m", "1"]),
              contextlib.redirect_stdout(io.StringIO()),
              contextlib.redirect_stderr(io.StringIO())):
            leg_gait_ik.main()
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][1]["cycles"], 3)

    def test_traveling_cli_stance_budget_uses_unwrapped_root(self):
        """The CLI must gate the exported traveling clip, not a wrapped-root oracle."""
        import subprocess
        import sys
        from pathlib import Path

        period, fps = 2.405, 60
        audit = audit_traveling_glb_interpolation(
            period=period, fps=fps, cycles=2)
        actual = audit["max_stance_foot_error_m"]
        self.assertGreater(actual, 0)
        script = Path(__file__).with_name("leg_gait_ik.py")
        command = [sys.executable, str(script), "--traveling-root",
                   "--cycles", "2", "--period", str(period),
                   "--fps", str(fps), "--max-stance-slip-m"]
        accepted = subprocess.run(
            command + [format(actual * 1.01, ".17g")],
            capture_output=True, text=True)
        self.assertEqual(accepted.returncode, 0, accepted.stderr)
        rejected = subprocess.run(
            command + [format(actual * 0.5, ".17g")],
            capture_output=True, text=True)
        self.assertNotEqual(rejected.returncode, 0)
        self.assertIn("exceeds budget", rejected.stderr)

    def test_many_cycles_preserve_all_folds_without_duplicate_keys(self):
        """Long clips must not require a frame-grid scan per cycle."""
        period, fps, cycles = 0.7, 24, 1000
        keys = traveling_sample_times(period, fps, cycles)
        self.assertEqual(keys[0], 0.0)
        self.assertEqual(keys[-1], period * cycles)
        self.assertTrue(all(a < b for a, b in zip(keys, keys[1:])))
        key_set = set(keys)
        self.assertTrue(all(period * cycle in key_set
                            for cycle in range(1, cycles)))
        # No near-identical frame keys should survive beside an authored fold.
        for cycle in range(1, cycles):
            seam = period * cycle
            index = keys.index(seam)
            for neighbor in keys[max(0, index - 1):index] + keys[index + 1:index + 2]:
                self.assertGreater(abs(neighbor - seam), 2 * math.ulp(seam))

    def test_nonintegral_frame_cycle_has_exact_seams(self):
        period, fps, cycles = 2.405, 60, 3
        keys = traveling_sample_times(period, fps, cycles)
        self.assertEqual(keys[0], 0.0)
        self.assertEqual(keys[-1], period * cycles)
        self.assertIn(period, keys)
        self.assertIn(period * 2, keys)
        self.assertTrue(all(a < b for a, b in zip(keys, keys[1:])))
        self.assertNotIn(period, sample_times(period * cycles, fps))

    def test_cli_emits_exact_non_frame_aligned_cycle_folds(self):
        """Exercise the actual CSV command, not just its sampling helper."""
        import csv
        import io
        import subprocess
        import sys
        from pathlib import Path

        period, fps, cycles = 0.7, 24, 3
        script = Path(__file__).with_name("leg_gait_ik.py")
        completed = subprocess.run(
            [sys.executable, str(script), "--traveling-root",
             "--cycles", str(cycles), "--period", str(period),
             "--fps", str(fps)],
            capture_output=True, text=True, check=True,
        )
        rows = list(csv.DictReader(io.StringIO(completed.stdout)))
        times = [float(row["time_s"]) for row in rows]
        self.assertEqual(times[0], 0.0)
        self.assertEqual(times[-1], period * cycles)
        self.assertIn(period, times)
        self.assertIn(2 * period, times)
        self.assertTrue(all(a < b for a, b in zip(times, times[1:])))
        self.assertEqual(len(times), len(set(times)))
        for cycle in (1, 2, 3):
            seam = period * cycle
            row = rows[times.index(seam)]
            self.assertAlmostEqual(float(row["root_x_m"]), 0.46 * cycle,
                                   places=12)
            self.assertAlmostEqual(float(row["hip_flex_rad"]),
                                   float(rows[0]["hip_flex_rad"]), places=10)
            self.assertAlmostEqual(float(row["knee_flex_rad"]),
                                   float(rows[0]["knee_flex_rad"]), places=10)

    def test_cli_in_place_multicycle_preserves_non_frame_aligned_folds(self):
        """Without root travel, the CSV still needs exact loop-boundary keys."""
        import csv
        import io
        import subprocess
        import sys
        from pathlib import Path

        period, fps, cycles = 0.7, 24, 3
        completed = subprocess.run(
            [sys.executable, str(Path(__file__).with_name("leg_gait_ik.py")),
             "--cycles", str(cycles), "--period", str(period),
             "--fps", str(fps)],
            capture_output=True, text=True, check=True,
        )
        rows = list(csv.DictReader(io.StringIO(completed.stdout)))
        times = [float(row["time_s"]) for row in rows]
        self.assertEqual(times[0], 0.0)
        self.assertEqual(times[-1], period * cycles)
        self.assertIn(period, times)
        self.assertIn(2 * period, times)
        self.assertEqual(len(times), len(set(times)))
        self.assertTrue(all(a < b for a, b in zip(times, times[1:])))
        self.assertNotIn("root_x_m", rows[0])
        for cycle in (1, 2, 3):
            seam = rows[times.index(period * cycle)]
            self.assertAlmostEqual(float(seam["hip_flex_rad"]),
                                   float(rows[0]["hip_flex_rad"]), places=10)
            self.assertAlmostEqual(float(seam["knee_flex_rad"]),
                                   float(rows[0]["knee_flex_rad"]), places=10)
            self.assertEqual(int(seam["stance_contact"]), 1)

    def test_traveling_joint_pose_is_period_invariant_at_physical_phase(self):
        """q(t) depends on cycle phase, not the animation's period or cycle index.

        Root travel is intentionally unwrapped; only the joint coordinates
        and root-relative foot should repeat at equal physical gait phase.
        This is an analytic source oracle, not independent GLB verification.
        """
        from tools.iterate.leg_gait_ik import traveling_gait
        stride = 0.46
        phases = (0.0, 0.08, 0.3, 0.59, 0.61, 0.8, 0.95)
        for phase in phases:
            reference = traveling_gait(2.4 * phase, period=2.4, stride=stride)
            for period in (0.7, 1.2, 4.8):
                for cycle in (0, 1, 3):
                    actual = traveling_gait(
                        period * (cycle + phase), period=period, stride=stride)
                    for index in range(3):
                        self.assertAlmostEqual(
                            actual[index], reference[index], delta=1e-11,
                            msg=f"joint {index}, period={period}, cycle={cycle}, phase={phase}")
                    self.assertEqual(actual[5], reference[5])
                    self.assertAlmostEqual(
                        actual[3] - actual[6], reference[3] - reference[6],
                        delta=1e-11)
                    self.assertAlmostEqual(actual[4], reference[4], delta=1e-11)

    def test_physical_joint_rates_scale_with_inverse_period(self):
        """Changing duration preserves q(phase), but rescales dq/dt in rad/s.

        This guards against interpreting authored trajectory time as a
        normalized sweep fraction. Avoid stance/swing transitions and seams,
        where a one-sided derivative would require a separate convention.
        """
        from tools.iterate.leg_gait_ik import gait, joint_kinematics
        phases = (0.08, 0.3, 0.55, 0.66, 0.8, 0.95)
        reference_period = 2.4
        for phase in phases:
            reference_pose = gait(reference_period * phase,
                                  period=reference_period)[:3]
            reference_rates = joint_kinematics(reference_period * phase,
                                               period=reference_period)
            for period in (0.7, 1.2, 4.8):
                pose = gait(period * phase, period=period)[:3]
                rates = joint_kinematics(period * phase, period=period)
                for joint, (actual, expected) in enumerate(zip(pose, reference_pose)):
                    self.assertAlmostEqual(actual, expected, delta=1e-11,
                                           msg=f"joint {joint}, phase={phase}, period={period}")
                for joint, (actual, expected) in enumerate(zip(rates, reference_rates)):
                    self.assertAlmostEqual(
                        actual * period, expected * reference_period,
                        delta=1e-10,
                        msg=f"rate {joint}, phase={phase}, period={period}")

    def test_rounded_terminal_fold_uses_new_cycle_pose_and_world_foot(self):
        """0.7 * 3 / 0.7 rounds below three: no pre-fold swing at final key."""
        from tools.iterate.leg_gait_ik import traveling_gait
        period = 0.7
        terminal = period * 3
        self.assertLess(terminal / period, 3)
        first = traveling_gait(0, period=period)
        last = traveling_gait(terminal, period=period)
        for joint in range(3):
            self.assertEqual(last[joint], first[joint])
        self.assertAlmostEqual(last[6], 3 * 0.46, places=12)
        self.assertAlmostEqual(last[3], first[3] + 3 * 0.46, places=12)
        self.assertEqual(last[5], 1)

    def test_root_and_foot_share_snapped_cycle_at_rounded_fold(self):
        """Root and foot must not disagree at a binary64-rounded fold."""
        from tools.iterate.leg_gait_ik import traveling_gait
        period, stride = 0.7, 0.46
        for cycle in range(1, 101):
            t = period * cycle
            sample = traveling_gait(t, period=period, stride=stride)
            self.assertEqual(sample[6], cycle * stride)
            self.assertAlmostEqual(sample[3] - sample[6],
                                   traveling_gait(0.0, period=period,
                                                  stride=stride)[3],
                                   delta=1e-12)
            self.assertEqual(sample[5], 1)

    def test_analytic_derivatives_agree_with_pose_at_rounded_terminal_fold(self):
        """The physical q(t) and its velocity oracle must share seam semantics."""
        from tools.iterate.leg_gait_ik import (
            foot_kinematics, joint_kinematics, traveling_gait,
        )
        period = 0.7
        terminal = period * 3
        self.assertLess(terminal / period, 3)
        for t in (0.0, period, period * 2, terminal):
            pose = traveling_gait(t, period=period)
            self.assertEqual(pose[5], 1)
            self.assertEqual(foot_kinematics(t, period=period),
                             (0.0, 0.0, 0.0, 0.0))
            for actual, expected in zip(
                    joint_kinematics(t, period=period),
                    joint_kinematics(0.0, period=period)):
                self.assertAlmostEqual(actual, expected, places=11)

    def test_ulp_adjacent_frame_key_is_replaced_by_exact_cycle_fold(self):
        # A binary64 grid sample may sit one ULP beside an authored fold.
        # Such an interval is not a meaningful animation segment.
        period = math.nextafter(1.0 / 24.0, math.inf)
        keys = traveling_sample_times(period, 24, 3)
        for cycle in (1, 2):
            seam = period * cycle
            self.assertIn(seam, keys)
            self.assertFalse(any(
                t != seam and 0 < abs(t - seam) <= 2 * math.ulp(seam)
                for t in keys))
        self.assertEqual(keys[0], 0.0)
        self.assertEqual(keys[-1], period * 3)
        self.assertTrue(all(a < b for a, b in zip(keys, keys[1:])))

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

    def test_off_keyframe_stance_slip_converges_with_sampling_rate(self):
        # This is a numerical quality gate on GLB-style LINEAR interpolation,
        # not a substitute for independently decoding and rendering a GLB.
        # A finer key grid should reduce FK-reconstructed planted-foot slip.
        coarse = audit_traveling_glb_interpolation(
            period=2.405, fps=30, cycles=2, probes_per_interval=4)
        fine = audit_traveling_glb_interpolation(
            period=2.405, fps=120, cycles=2, probes_per_interval=4)
        self.assertGreater(coarse["stance_probes"], 0)
        self.assertGreater(fine["stance_probes"], 0)
        self.assertGreater(coarse["max_stance_foot_error_m"], 0)
        self.assertLess(fine["max_stance_foot_error_m"],
                        coarse["max_stance_foot_error_m"])
        self.assertLess(fine["max_off_keyframe_foot_error_m"],
                        coarse["max_off_keyframe_foot_error_m"])
        self.assertLess(fine["max_off_keyframe_root_error_m"], 1e-12)

    def test_analytic_joint_velocity_reconstructs_world_foot_velocity(self):
        # Independent differential-FK quality check, at both stance and swing.
        # The root travels at stride/period; omitting that term can produce a
        # seemingly smooth pose with a physically sliding planted foot.
        from tools.iterate.leg_gait_ik import (
            foot_kinematics, gait, joint_kinematics,
        )
        period, stride = 2.405, 0.46
        thigh, shin = 0.88, 0.84
        for phase in (0.1, 0.3, 0.55, 0.64, 0.72, 0.85, 0.96):
            t = period * phase
            hip, knee, *_ = gait(t, period=period, stride=stride)
            hip_rate, knee_rate, ankle_rate = joint_kinematics(
                t, period=period, stride=stride)
            foot_vx, foot_vz, _, _ = foot_kinematics(
                t, period=period, stride=stride)
            predicted_vx = (stride / period
                            + thigh * math.cos(hip) * hip_rate
                            + shin * math.cos(hip + knee) * (hip_rate + knee_rate))
            predicted_vz = (thigh * math.sin(hip) * hip_rate
                            + shin * math.sin(hip + knee) * (hip_rate + knee_rate))
            self.assertAlmostEqual(predicted_vx, foot_vx, places=10)
            self.assertAlmostEqual(predicted_vz, foot_vz, places=10)
            self.assertAlmostEqual(hip_rate + knee_rate + ankle_rate,
                                   0.0, places=12)
            if phase < 0.60:
                self.assertAlmostEqual(predicted_vx, 0.0, places=10)
                self.assertAlmostEqual(predicted_vz, 0.0, places=10)

    def test_joint_rates_match_independent_central_differences(self):
        # Unlike the algebraic Jacobian reconstruction, this checks the
        # actual authored q(t) against time derivatives at off-keyframe poses.
        from tools.iterate.leg_gait_ik import gait, joint_kinematics
        period = 2.405
        h = period * 1e-5
        for phase in (0.08, 0.27, 0.48, 0.67, 0.79, 0.93):
            t = period * phase
            before = gait(t - h, period=period)[:3]
            after = gait(t + h, period=period)[:3]
            rates = joint_kinematics(t, period=period)
            for joint, (lo, hi, rate) in enumerate(zip(before, after, rates)):
                numeric = (hi - lo) / (2 * h)
                self.assertTrue(math.isfinite(numeric))
                self.assertAlmostEqual(
                    numeric, rate, delta=2e-5,
                    msg=f"joint {joint} at phase {phase}: finite difference disagrees")

    def test_two_cycle_traveling_pose_and_world_foot_are_continuous(self):
        # At a cycle fold, the local IK pose repeats but the root advances.
        # The planted foot must not teleport in world coordinates.
        from tools.iterate.leg_gait_ik import traveling_gait, forward_leg
        period, stride = 2.405, 0.46
        for cycle in (1, 2):
            t = cycle * period
            before = traveling_gait(math.nextafter(t, -math.inf),
                                    period=period, stride=stride)
            at = traveling_gait(t, period=period, stride=stride)
            self.assertAlmostEqual(at[6], cycle * stride, places=12)
            self.assertAlmostEqual(at[3], before[3], places=9)
            self.assertAlmostEqual(at[4], before[4], places=9)
            self.assertAlmostEqual(at[0], traveling_gait(0, period=period)[0], places=12)
            self.assertAlmostEqual(at[1], traveling_gait(0, period=period)[1], places=12)
            # Independent FK at the seam, in the unwrapped world frame.
            dx, dz = forward_leg(at[0], at[1])
            self.assertAlmostEqual(at[6] + dx, at[3], places=9)
            self.assertAlmostEqual(1.52 + dz, at[4], places=9)

    def test_huge_cycle_count_fails_before_allocating_seams(self):
        with self.assertRaisesRegex(ValueError, "ten million cycle seams"):
            traveling_sample_times(1e-12, 60, 10_000_001)

    def test_finite_time_with_overflowing_world_root_is_rejected(self):
        """Finite q(t) inputs must never leak infinite GLB translations."""
        from tools.iterate.leg_gait_ik import traveling_gait
        # t/period is finite; multiplying by stride overflows binary64.
        with self.assertRaisesRegex(ValueError, "displacement is not representable"):
            traveling_gait(8e307, period=0.5, stride=1.2)
        ordinary = traveling_gait(1.0, period=0.5, stride=1.2)
        self.assertTrue(all(math.isfinite(v) for v in ordinary[:5]))
        self.assertTrue(math.isfinite(ordinary[6]))

    def test_nonfinite_traveling_duration_rejected(self):
        with self.assertRaisesRegex(ValueError, "duration must be finite"):
            traveling_sample_times(1e308, 60, 2)

    def test_invalid_cycle_count_rejected(self):
        with self.assertRaises(ValueError):
            traveling_sample_times(2.4, 60, 1)


if __name__ == "__main__":
    unittest.main()
