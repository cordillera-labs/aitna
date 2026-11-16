"""Traveling-root gait export regression (source oracle, not GLB evidence)."""
import math
import unittest
from leg_gait_ik import gait, traveling_gait, forward_leg, sample_times


class TravelingRootTests(unittest.TestCase):
    def test_terminal_root_advances_while_joint_pose_repeats(self):
        for period, stride in ((2.4, 0.46), (1.2, 0.35)):
            with self.subTest(period=period, stride=stride):
                start = traveling_gait(0, period=period, stride=stride)
                end = traveling_gait(period, period=period, stride=stride)
                self.assertEqual(start[:3], end[:3])
                self.assertAlmostEqual(start[-1], 0.0)
                self.assertAlmostEqual(end[-1], stride)
                self.assertAlmostEqual(end[3] - start[3], stride)
                self.assertEqual(start[5], end[5])

    def test_independent_fk_matches_continuous_world_foot_off_grid(self):
        for t in (0.17, 0.73, 1.62, 2.399, 2.4, 2.73, 4.8):
            with self.subTest(t=t):
                hip, knee, _, foot_x, foot_z, _, root = traveling_gait(t)
                x, z = forward_leg(hip, knee)
                self.assertLess(math.hypot(x + root - foot_x, z + 1.52 - foot_z), 1e-9)

    def test_sampling_terminal_root_is_not_wrapped(self):
        for fps in (15, 60, 120):
            samples = [traveling_gait(t)[-1] for t in sample_times(2.4, fps)]
            self.assertAlmostEqual(samples[-1], 0.46)
            self.assertTrue(all(b > a for a, b in zip(samples, samples[1:])))

    def test_planted_foot_remains_world_fixed_across_multiple_cycles(self):
        # A traveling root must not make the planted foot slide during stance.
        # The stance contact point advances exactly one stride per cycle.
        for period, stride in ((2.4, 0.46), (1.2, 0.35)):
            for cycle in range(3):
                expected_x = (cycle + 0.5) * stride
                for fraction in (0.0, 0.11, 0.27, 0.43, 0.59):
                    t = period * (cycle + fraction)
                    hip, knee, _, foot_x, foot_z, contact, root = traveling_gait(
                        t, period=period, stride=stride)
                    with self.subTest(period=period, cycle=cycle, fraction=fraction):
                        self.assertEqual(contact, 1)
                        self.assertAlmostEqual(foot_x, expected_x, places=10)
                        self.assertAlmostEqual(foot_z, 0.0, places=10)
                        local_x, local_z = forward_leg(hip, knee)
                        self.assertLess(
                            math.hypot(local_x + root - expected_x,
                                       local_z + 1.52), 1e-9)

    def test_root_translation_is_linear_at_off_keyframe_times(self):
        # This root channel can be represented exactly by glTF LINEAR keys.
        for fps in (15, 60, 120):
            times = sample_times(2.4, fps)
            for left, right in zip(times, times[1:]):
                root0 = traveling_gait(left)[-1]
                root1 = traveling_gait(right)[-1]
                for fraction in (0.125, 0.375, 0.625, 0.875):
                    t = left + (right - left) * fraction
                    interpolated = root0 + (root1 - root0) * fraction
                    self.assertAlmostEqual(interpolated, traveling_gait(t)[-1],
                                           places=12)

    def test_multicycle_csv_export_preserves_unwrapped_root(self):
        import csv
        import io
        import subprocess
        import sys
        from pathlib import Path

        script = Path(__file__).with_name("leg_gait_ik.py")
        result = subprocess.run(
            [sys.executable, str(script), "--traveling-root",
             "--cycles", "3", "--period", "2.4", "--fps", "15"],
            capture_output=True, text=True, check=True)
        rows = list(csv.DictReader(io.StringIO(result.stdout)))
        self.assertEqual(len(rows), len(sample_times(7.2, 15)))
        self.assertAlmostEqual(float(rows[0]["root_x_m"]), 0.0)
        self.assertAlmostEqual(float(rows[-1]["root_x_m"]), 3 * 0.46)
        for row in rows:
            t = float(row["time_s"])
            self.assertAlmostEqual(float(row["root_x_m"]), 0.46 * t / 2.4,
                                   places=12)
            q = traveling_gait(t)
            self.assertAlmostEqual(float(row["foot_x_world"]), q[3], places=12)
        self.assertTrue(all(float(b["root_x_m"]) > float(a["root_x_m"])
                            for a, b in zip(rows, rows[1:])))

    def test_multicycle_cli_rejects_invalid_count(self):
        import subprocess
        import sys
        from pathlib import Path
        script = Path(__file__).with_name("leg_gait_ik.py")
        for count in ("0", "-1"):
            result = subprocess.run(
                [sys.executable, str(script), "--cycles", count],
                capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("cycles must be a positive integer", result.stderr)

    def test_invalid_inputs(self):
        for kwargs in ({"t": -1}, {"t": float("nan")},
                       {"t": 0, "period": 0}, {"t": 0, "stride": float("inf")}):
            with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                traveling_gait(**kwargs)


if __name__ == "__main__":
    unittest.main()
