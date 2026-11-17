"""Numerical acceptance of source-authored Fourier gait against the IK oracle.

Run: python3 -m unittest tools.iterate.test_source_gait_fidelity -v
This audits source expressions, not GLB interpolation or rendered anatomy.
"""
import math
import re
import unittest
from pathlib import Path

from tools.iterate.leg_gait_ik import gait, forward_leg

SOURCE = Path(__file__).resolve().parents[1] / "research/quality_fixtures/stacked_six_dof_leg_traveling_root.aitna"


def authored_function(source, name):
    match = re.search(r"^\s*fn\s+" + re.escape(name) +
                      r"\(t:\s*Number\):\s*Number\s*=\s*(.+)$",
                      source, re.MULTILINE)
    if not match:
        raise AssertionError(f"missing source trajectory {name}")
    expression = match.group(1)
    # Explicitly restrict this numerical audit to arithmetic and sin/cos.
    if not re.fullmatch(r"[0-9.t +*()/\-sincos]+", expression):
        raise AssertionError(f"unexpected expression in {name}")
    return compile(expression, f"<{name}>", "eval")


def evaluate(expression, t):
    return eval(expression, {"__builtins__": {}}, {"t": t, "sin": math.sin, "cos": math.cos})


class SourceGaitFidelity(unittest.TestCase):
    def test_fourier_trajectories_against_independent_ik(self):
        source = SOURCE.read_text()
        functions = [authored_function(source, n) for n in ("hip_ik", "knee_ik", "ankle_ik")]
        errors = [0.0] * 3
        for i in range(2401):
            t = 2.4 * i / 2400
            reference = gait(t)[:3]
            for axis, expression in enumerate(functions):
                actual = evaluate(expression, t)
                self.assertTrue(math.isfinite(actual))
                errors[axis] = max(errors[axis], abs(actual - reference[axis]))
        # Fourier truncation is approximate, not an exact IK solution.
        # This budget is intentionally loose until calibrated with real Cycles evidence.
        self.assertLess(max(errors), 0.05, f"source Fourier/IK max errors (rad): {errors}")

    def test_fourier_gait_reconstructs_world_foot_and_planted_stance(self):
        """Measure the foot, not just individual joint-angle approximation.

        This is a source-side FK oracle; the GLB decoder and Cycles render
        remain independent mandatory acceptance gates.
        """
        source = SOURCE.read_text()
        hip_fn = authored_function(source, "hip_ik")
        knee_fn = authored_function(source, "knee_ik")
        max_target_error = 0.0
        planted_x = []
        planted_z = []
        for i in range(7201):
            t = 7.2 * i / 7200
            phase = 2.4 * (i % 2400) / 2400
            hip = evaluate(hip_fn, phase)
            knee = evaluate(knee_fn, phase)
            local_x, local_z = forward_leg(hip, knee)
            world_x = 0.46 * t / 2.4 + local_x
            world_z = 1.52 + local_z
            reference = gait(phase)
            cycle = i // 2400
            error = math.hypot(world_x - (reference[3] + cycle * 0.46),
                               world_z - reference[4])
            max_target_error = max(max_target_error, error)
            if reference[5] == 1:
                planted_x.append(world_x - cycle * 0.46)
                planted_z.append(world_z)
        # Three consecutive periods catch unintended root wrapping and gait drift.
        # The Fourier fit is approximate; constrain the physically meaningful
        # FK residual as well as the separate per-joint angular residual.
        self.assertLess(max_target_error, 0.10,
                        f"source Fourier FK target residual: {max_target_error} m")
        self.assertLess(max(planted_x) - min(planted_x), 0.10,
                        "source Fourier cycle-local planted-foot horizontal sliding")
        self.assertLess(max(planted_z) - min(planted_z), 0.10,
                        "source Fourier planted-foot vertical sliding")

    def test_root_progress_is_unwrapped_and_physical(self):
        source = SOURCE.read_text()
        progress = authored_function(source, "root_progress")
        for t in (0, 0.31, 2.4, 3.77, 4.8, 7.2):
            self.assertAlmostEqual(1.38 * evaluate(progress, t),
                                   0.46 * t / 2.4, places=10)
        self.assertIn("animate root_travel once period:7.2 trajectory:root_progress", source)


if __name__ == "__main__":
    unittest.main()
