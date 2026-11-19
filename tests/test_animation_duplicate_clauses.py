"""Regression: animation clauses cannot silently replace earlier drivers.

Run: python3 -m unittest tests.test_animation_duplicate_clauses -v
"""
import unittest

from aitna import parser, parser_postfreeze


class AnimationDuplicateClauses(unittest.TestCase):
    def test_reject_duplicate_driver_arguments(self):
        for clause in (
            "ease:linear ease:linear",
            "trajectory:walk trajectory:walk",
            "period:2 period:3",
            "rate:1 rate:2",
        ):
            for implementation in (parser, parser_postfreeze):
                with self.subTest(clause=clause, parser=implementation.__name__):
                    with self.assertRaises(implementation.ParseError):
                        implementation.parse("gait = shape { animate knee loop " + clause + " }")

    def test_reject_multiple_playback_modes(self):
        for clause in ("loop once", "pingpong loop", "once once"):
            for implementation in (parser, parser_postfreeze):
                with self.subTest(clause=clause, parser=implementation.__name__):
                    with self.assertRaises(implementation.ParseError):
                        implementation.parse("gait = shape { animate knee " + clause + " period:2 }")

    def test_trajectory_cannot_mix_with_ease_or_range(self):
        # Both parsers must reject conflicting drivers regardless of clause order.
        for clause in (
            "loop period:2 ease:linear trajectory:walk",
            "loop period:2 trajectory:walk ease:linear",
            "over 0..1 loop period:2 trajectory:walk",
            "loop period:2 trajectory:walk over 0..1",
        ):
            for implementation in (parser, parser_postfreeze):
                with self.subTest(clause=clause, parser=implementation.__name__):
                    with self.assertRaises(implementation.ParseError):
                        implementation.parse("gait = shape { animate knee " + clause + " }")

    def test_explicit_over_requires_a_range(self):
        # An empty `over` must not be discarded before trajectory/range checks.
        for clause in (
            "over",
            "over loop period:2",
            "over trajectory:walk period:2",
            "loop over",
            "loop over period:2",
            "period:2 over trajectory:walk",
            "trajectory:walk period:2 over",
        ):
            for implementation in (parser, parser_postfreeze):
                with self.subTest(clause=clause, parser=implementation.__name__):
                    with self.assertRaises(implementation.ParseError):
                        implementation.parse("gait = shape { animate knee " + clause + " }")

    def test_distinct_arguments_remain_parseable(self):
        for clause in (
            "loop period:2 ease:linear",
            "loop period:2 trajectory:walk",
            "period:2 loop trajectory:walk",
        ):
            for implementation in (parser, parser_postfreeze):
                with self.subTest(clause=clause, parser=implementation.__name__):
                    self.assertEqual(len(implementation.parse("gait = shape { animate knee " + clause + " }")[0].body), 1)


if __name__ == "__main__":
    unittest.main()
