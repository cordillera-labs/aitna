"""Regression: spin sugar targets the joint, never its independent DOF label."""
import unittest

from aitna import ast as A
from aitna.parser_postfreeze import parse


class SpinDesugaringTests(unittest.TestCase):
    def _animations(self, source):
        shapes = [node for node in parse(source) if isinstance(node, A.ShapeDef)]
        self.assertEqual(len(shapes), 1)
        return [node.name for node in shapes[0].body if isinstance(node, A.AnimateStmt)]

    def test_implicit_spin_targets_joint_identity(self):
        source = """sample = shape {
  part wheel = cyl(0.1, 0.2)
  anchor axle = frame(origin:(0,0,0), normal:(0,0,1), up:(0,1,0))
  joint handwheel_turn = spin wheel to:axle -> turn: angle in 0..tau rest: 0
}"""
        self.assertEqual(self._animations(source), ["handwheel_turn"])

    def test_explicit_joint_animation_is_not_duplicated(self):
        source = """sample = shape {
  part wheel = cyl(0.1, 0.2)
  anchor axle = frame(origin:(0,0,0), normal:(0,0,1), up:(0,1,0))
  joint handwheel_turn = spin wheel to:axle -> turn: angle in 0..tau rest: 0
  animate handwheel_turn loop period: 2
}"""
        self.assertEqual(self._animations(source), ["handwheel_turn"])


if __name__ == "__main__":
    unittest.main()
