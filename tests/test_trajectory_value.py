"""Executable local-time trajectory semantics for the canonical Python rig sampler."""
import math
import unittest

from aitna.rigmath import trajectory_value


class TrajectoryValueTests(unittest.TestCase):
    def test_physical_coordinates_and_rate(self):
        m = {"rate": 0.5, "mode": "once", "bounds": (-2.0, 2.0)}
        self.assertAlmostEqual(trajectory_value(m, 0.75, lambda t: t - 1.0), -0.25)
        self.assertAlmostEqual(trajectory_value(m, 3.0, lambda t: t - 1.0), 1.0)

    def test_loop_and_pingpong_local_seconds(self):
        seen = []
        for mode, expected in (("loop", 0.25), ("pingpong", 1.75)):
            m = {"period": 2.0, "mode": mode, "bounds": (0.0, 2.0)}
            seen.append(trajectory_value(m, 2.25, lambda t: t))
            self.assertAlmostEqual(seen[-1], expected)

    def test_direct_coordinate_not_range_normalized(self):
        m = {"period": 2.0, "mode": "once", "bounds": (-10.0, 10.0)}
        self.assertAlmostEqual(trajectory_value(m, 0.5, lambda t: 3 * t), 1.5)

    def test_direct_trajectory_rejects_sweep_metadata(self):
        # The parser also rejects these combinations, but hand-built IR and
        # runtime callers must not silently ignore normalized sweep settings.
        for metadata in (
            {"period": 2.0, "over": (0.0, 1.0)},
            {"period": 2.0, "ease": "linear"},
            {"period": 2.0, "ease": lambda u: u},
        ):
            with self.subTest(metadata=metadata):
                with self.assertRaisesRegex(ValueError, "over or ease"):
                    trajectory_value(metadata, 0.5, lambda t: t)

    def test_negative_local_time_rejected_for_all_playback_modes(self):
        # Match Rust trajectory_local_time: no negative-time clamping or wrapping.
        for mode in ("once", "loop", "pingpong"):
            with self.subTest(mode=mode):
                with self.assertRaisesRegex(ValueError, "nonnegative"):
                    trajectory_value(
                        {"period": 2.0, "mode": mode}, -0.25, lambda t: t
                    )

    def test_pingpong_period_doubling_overflow_is_rejected(self):
        # A finite period can overflow when doubled; reject forward-only fallback.
        huge = 1.0e308
        self.assertAlmostEqual(
            trajectory_value({"period": huge, "mode": "once"}, 0.25, lambda t: t),
            0.25,
        )
        with self.assertRaisesRegex(ValueError, "doubled period"):
            trajectory_value(
                {"period": huge, "mode": "pingpong"}, 0.25, lambda t: t
            )

    def test_invalid_duration_nonfinite_and_bounds(self):
        for meta, seconds, fn in (
            ({"period": 0.0}, 0.0, lambda t: 0.0),
            ({"rate": 0.0}, 0.0, lambda t: 0.0),
            ({"period": math.inf}, 0.0, lambda t: 0.0),
            ({"period": 1.0}, math.nan, lambda t: 0.0),
            ({"period": 1.0}, 0.0, lambda t: math.inf),
            ({"period": 1.0, "bounds": (0.0, 1.0)}, 0.5, lambda t: -1.0),
            ({"period": 1.0, "rate": 1.0}, 0.0, lambda t: 0.0),
        ):
            with self.subTest(meta=meta, seconds=seconds):
                with self.assertRaises(ValueError):
                    trajectory_value(meta, seconds, fn)


if __name__ == "__main__":
    unittest.main()
