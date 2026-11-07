"""Regression tests for the accepted trajectory grammar (runtime deliberately gated).

Run: python -m unittest tests.test_animation_trajectory_parser
"""
import unittest

from aitna import ast as A
from aitna import parser, parser_postfreeze
from grammar_freeze import grammar_peg


class AnimationTrajectoryParserTests(unittest.TestCase):
    def test_both_reference_parsers_preserve_trajectory_expression(self):
        src = """s = shape {
  fn gait(t: Number): Number = 0.25 + 0.35 * t
  part leg = cube(1)
  anchor axis = axis(segment((0,0,0),(0,0,1)))
  joint knee = hinge leg to:axis -> bend: angle in 0..2.1 rest:0
  animate knee loop period:2.4 trajectory:gait
}
"""
        for parse in (parser.parse, parser_postfreeze.parse):
            with self.subTest(parser=parse.__module__):
                shapes = parse(src)
                shape = next(s for s in shapes if isinstance(s, A.ShapeDef))
                anim = next(s for s in shape.body if isinstance(s, A.AnimateStmt))
                self.assertEqual(anim.name, "knee")
                self.assertEqual(anim.mode, "loop")
                self.assertIsNotNone(anim.period)
                self.assertIsNotNone(anim.trajectory)
                self.assertIsNone(anim.ease)
                self.assertIsNone(anim.domain)

    def test_trajectory_and_ease_are_both_retained_for_checker_rejection(self):
        src = """s = shape {
  param a: angle in 0..1 = 0
  part b = cube(1) |> rotz(a)
  animate a once period:2 ease:sine trajectory:gait
}
"""
        for parse in (parser.parse, parser_postfreeze.parse):
            with self.subTest(parser=parse.__module__):
                shape = next(s for s in parse(src) if isinstance(s, A.ShapeDef))
                anim = next(s for s in shape.body if isinstance(s, A.AnimateStmt))
                self.assertIsNotNone(anim.ease)
                self.assertIsNotNone(anim.trajectory)

    def test_trajectory_and_over_are_both_retained_for_checker_rejection(self):
        src = """s = shape {
  param a: angle in 0..1 = 0
  part b = cube(1) |> rotz(a)
  animate a over 0..1 period:2 trajectory:gait
}
"""
        for parse in (parser.parse, parser_postfreeze.parse):
            with self.subTest(parser=parse.__module__):
                shape = next(s for s in parse(src) if isinstance(s, A.ShapeDef))
                anim = next(s for s in shape.body if isinstance(s, A.AnimateStmt))
                self.assertIsNotNone(anim.domain)
                self.assertIsNotNone(anim.trajectory)


if __name__ == "__main__":
    unittest.main()
