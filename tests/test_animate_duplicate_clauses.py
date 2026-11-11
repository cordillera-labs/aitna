"""Regression: duplicate animation clauses must never silently replace a driver.

This is a parser safety gate, not evidence that trajectory evaluation/export works.
"""
import unittest

from aitna.parser_postfreeze import ParseError, parse


class DuplicateAnimationClauseTests(unittest.TestCase):
    def test_duplicate_trajectory_is_rejected(self):
        with self.assertRaisesRegex(ParseError, "duplicate animate clause"):
            parse("animate hinge trajectory: first trajectory: second period: 2")

    def test_duplicate_ease_is_rejected(self):
        with self.assertRaisesRegex(ParseError, "duplicate animate clause"):
            parse("animate hinge over 0..1 ease: first ease: second period: 2")

    def test_duplicate_period_is_rejected(self):
        with self.assertRaisesRegex(ParseError, "duplicate animate clause"):
            parse("animate hinge trajectory: first period: 2 period: 3")


if __name__ == "__main__":
    unittest.main()
