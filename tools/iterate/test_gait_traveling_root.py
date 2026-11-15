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

    def test_invalid_inputs(self):
        for kwargs in ({"t": -1}, {"t": float("nan")},
                       {"t": 0, "period": 0}, {"t": 0, "stride": float("inf")}):
            with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                traveling_gait(**kwargs)


if __name__ == "__main__":
    unittest.main()
