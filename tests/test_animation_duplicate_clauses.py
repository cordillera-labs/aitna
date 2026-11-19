"""Regression: animation clauses cannot silently replace earlier drivers.

Run: python3 -m unittest tests.test_animation_duplicate_clauses -v
"""
import unittest

from aitna.parser import ParseError, parse


class AnimationDuplicateClauses(unittest.TestCase):
    def test_reject_duplicate_driver_arguments(self):
        for clause in (
            "ease:linear ease:linear",
            "trajectory:walk trajectory:walk",
            "period:2 period:3",
            "rate:1 rate:2",
        ):
            with self.subTest(clause=clause), self.assertRaises(ParseError):
                parse("animate knee loop " + clause)

    def test_reject_multiple_playback_modes(self):
        for clause in ("loop once", "pingpong loop", "once once"):
            with self.subTest(clause=clause), self.assertRaises(ParseError):
                parse("animate knee " + clause + " period:2")

    def test_distinct_arguments_remain_parseable(self):
        for clause in (
            "loop period:2 ease:linear",
            "loop period:2 trajectory:walk",
            "period:2 loop trajectory:walk",
        ):
            with self.subTest(clause=clause):
                self.assertEqual(len(parse("animate knee " + clause)), 1)


if __name__ == "__main__":
    unittest.main()
