"""Numerical acceptance of source-authored Fourier gait against the IK oracle.

Run: python3 -m unittest tools.iterate.test_source_gait_fidelity -v
This audits source expressions, not GLB interpolation or rendered anatomy.
"""
import ast
import math
import operator
import re
import unittest
from pathlib import Path

from tools.iterate.leg_gait_ik import gait, forward_leg, foot_kinematics

SOURCE = Path(__file__).resolve().parents[1] / "research/quality_fixtures/stacked_six_dof_leg_traveling_root.aitna"


def authored_function(source, name):
    match = re.search(r"^\s*fn\s+" + re.escape(name) +
                      r"\(t:\s*Number\):\s*Number\s*=\s*(.+)$",
                      source, re.MULTILINE)
    if not match:
        raise AssertionError(f"missing source trajectory {name}")
    expression = match.group(1)
    return ast.parse(expression, mode="eval")


_BINARY = {ast.Add: operator.add, ast.Sub: operator.sub,
           ast.Mult: operator.mul, ast.Div: operator.truediv}
_UNARY = {ast.UAdd: operator.pos, ast.USub: operator.neg}
_TRIG = {"sin": math.sin, "cos": math.cos}


def evaluate(expression, t):
    """Interpret the source audit's explicit numeric subset; never execute Python."""
    def walk(node):
        if isinstance(node, ast.Expression):
            return walk(node.body)
        if isinstance(node, ast.Constant) and type(node.value) in (int, float):
            return float(node.value)
        if isinstance(node, ast.Name) and node.id == "t":
            return t
        if isinstance(node, ast.BinOp) and type(node.op) in _BINARY:
            return _BINARY[type(node.op)](walk(node.left), walk(node.right))
        if isinstance(node, ast.UnaryOp) and type(node.op) in _UNARY:
            return _UNARY[type(node.op)](walk(node.operand))
        if (isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
                and node.func.id in _TRIG and len(node.args) == 1
                and not node.keywords):
            return _TRIG[node.func.id](walk(node.args[0]))
        raise ValueError(f"unsupported authored trajectory expression: {ast.dump(node)}")

    if not math.isfinite(t):
        raise ValueError("nonfinite trajectory time")
    try:
        value = walk(expression)
    except (ArithmeticError, OverflowError) as exc:
        raise ValueError("invalid authored trajectory arithmetic") from exc
    if not math.isfinite(value):
        raise ValueError("nonfinite authored trajectory sample")
    return value


class SourceGaitFidelity(unittest.TestCase):
    def test_gait_rejects_unrepresentable_physical_time_ratio(self):
        # Both inputs are finite, but dividing them overflows binary64.
        # This must not escape as OverflowError from round(inf) in the
        # cycle-fold classifier used by real gait trajectory sampling.
        with self.assertRaisesRegex(ValueError, "not representable"):
            gait(1e308, period=1e-308)
        # Ordinary finite periods remain accepted at the exact cycle fold.
        self.assertAlmostEqual(gait(2.4)[0], gait(0.0)[0])

    def test_trajectory_audit_rejects_python_execution(self):
        for t in (float("nan"), float("inf"), -float("inf")):
            with self.subTest(time=t), self.assertRaises(ValueError):
                evaluate(ast.parse("t", mode="eval"), t)
        for source in ("__import__('os').system('echo unsafe')",
                       "t.__class__", "[t for t in (1,)]",
                       "sin(t, t)", "pow(t, 2)", "1e309",
                       "1 / (t - t)", "1e308 * 1e308"):
            with self.subTest(source=source):
                with self.assertRaises((ValueError, SyntaxError)):
                    evaluate(ast.parse(source, mode="eval"), 0.5)
        self.assertAlmostEqual(
            evaluate(ast.parse("sin(t) + cos(-t) / 2", mode="eval"), 0.5),
            math.sin(0.5) + math.cos(-0.5) / 2)

    def test_all_seven_authored_channels_use_physical_time_and_respect_bounds(self):
        """Audit the actual source bindings, not merely the presence of fn declarations.

        A detached or miswired Fourier function can pass numerical IK checks
        while the production exporter animates a different DOF. This remains
        source-level evidence; the independent GLB and Cycles gates are required.
        """
        source = SOURCE.read_text()
        expected = {
            "root_travel": ("once", 7.2, "root_progress", 0.0, 1.38),
            "hip_flex": ("loop", 2.4, "hip_ik", -0.9, 1.1),
            "hip_abduct": ("loop", 2.4, "hip_abduction", -0.5, 0.5),
            "hip_rotate": ("loop", 2.4, "hip_axial", -0.5, 0.5),
            "knee_flex": ("loop", 2.4, "knee_ik", 0.0, 2.1),
            "ankle_flex": ("loop", 2.4, "ankle_ik", -0.4, 0.5),
            "ankle_invert": ("loop", 2.4, "ankle_inversion", -0.25, 0.25),
        }
        declarations = re.findall(
            r"^\s*animate\s+(\w+)\s+(once|loop|pingpong)\s+"
            r"period:([0-9.]+)\s+trajectory:(\w+)\s*$",
            source, re.MULTILINE)
        self.assertEqual(len(declarations), len(expected),
                         "unexpected or unrecognized source animation channels")
        self.assertEqual(set(name for name, *_ in declarations), set(expected))
        # A source audit must fail closed on duplicate function declarations:
        # authored_function() otherwise selects the first match and can certify
        # a different expression than the production compiler resolves.
        for _, _, _, function in declarations:
            definitions = re.findall(
                r"^\s*fn\s+" + re.escape(function) + r"\s*\(",
                source, re.MULTILINE)
            self.assertEqual(len(definitions), 1,
                             f"trajectory {function} must have exactly one definition")
        # The physical-time driver cannot be combined with normalized easing
        # or an over: range; neither should silently change its semantics.
        for line in source.splitlines():
            if re.match(r"^\s*animate\s+", line) and "trajectory:" in line:
                self.assertNotRegex(line, r"\b(?:ease|over):",
                                    "trajectory must not mix driver/range modes")
        for name, mode, period_text, function in declarations:
            with self.subTest(channel=name):
                wanted_mode, period, wanted_fn, low, high = expected[name]
                self.assertEqual((mode, function), (wanted_mode, wanted_fn))
                self.assertAlmostEqual(float(period_text), period)
                expression = authored_function(source, function)
                for i in range(1001):
                    t = period * i / 1000
                    value = evaluate(expression, t)
                    self.assertGreaterEqual(value, low - 1e-8)
                    self.assertLessEqual(value, high + 1e-8)
                if mode == "loop":
                    self.assertAlmostEqual(
                        evaluate(expression, 0.0),
                        evaluate(expression, period), delta=1e-8,
                        msg="loop seam must be position-continuous")
                else:
                    self.assertAlmostEqual(evaluate(expression, 0.0), low)
                    self.assertAlmostEqual(evaluate(expression, period), high)

    def test_analytic_joint_rates_match_independent_finite_differences(self):
        """Catch IK Jacobian sign/axis errors before trusting gait sampling budgets.

        The analytic velocity oracle is differentiated independently from the
        position-level IK, away from the stance/swing and periodic seams.
        This is a source-level numeric check, not GLB/Cycles acceptance.
        """
        from tools.iterate.leg_gait_ik import joint_kinematics

        # Scaling the cycle duration changes angular velocity by 1/period,
        # but must not change the physical pose at the same phase. Checking
        # several periods catches hidden hard-coded 2.4-second derivatives.
        for period in (1.2, 2.4, 4.8):
            h = period * 1e-5 / 2.4
            for i in range(1, 240):
                t = period * i / 240
                if min(abs(t - 0.60 * period), t, period - t) < period * 0.005 / 2.4:
                    continue
                before = gait(t - h, period=period)[:3]
                after = gait(t + h, period=period)[:3]
                rates = joint_kinematics(t, period=period)
                for axis, (left, right, rate) in enumerate(zip(before, after, rates)):
                    with self.subTest(period=period, t=t, axis=axis):
                        self.assertTrue(math.isfinite(rate))
                        numerical = (right - left) / (2 * h)
                        self.assertAlmostEqual(rate, numerical,
                                               delta=2e-5 * 2.4 / period)

    def test_stance_to_swing_foot_velocity_and_acceleration_are_continuous(self):
        """Q1 motion-quality oracle: no impulsive foot motion at contact transitions.

        Test the analytic IK target, not a rendered approximation. The foot
        must be stationary through stance and enter/leave swing with C2
        continuity. The GLB and Cycles gates remain independent.
        """
        period = 2.4
        stance_end = period * 0.60
        for boundary in (stance_end, period):
            with self.subTest(boundary=boundary):
                epsilon = 1e-5
                before = foot_kinematics(boundary - epsilon)
                after = foot_kinematics(boundary + epsilon)
                self.assertTrue(all(math.isfinite(v) for v in (*before, *after)))
                for i, (left, right) in enumerate(zip(before, after)):
                    tolerance = 0.001 if i < 2 else 0.01
                    self.assertLess(abs(left - right), tolerance,
                                    f"foot derivative {i} jumps at {boundary}s")
        for i in range(1201):
            t = stance_end * i / 1201
            self.assertEqual(foot_kinematics(t), (0.0, 0.0, 0.0, 0.0))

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
        root_fn = authored_function(source, "root_progress")
        # Reconstruct the actual authored root coordinate, not an independent
        # hard-coded ideal translation that could mask a broken source channel.
        root_span_m = 1.0  # root_progress now returns metres, not a unitless ratio
        max_target_error = 0.0
        planted_x = []
        planted_z = []
        for i in range(7201):
            t = 7.2 * i / 7200
            phase = 2.4 * (i % 2400) / 2400
            hip = evaluate(hip_fn, phase)
            knee = evaluate(knee_fn, phase)
            local_x, local_z = forward_leg(hip, knee)
            world_x = root_span_m * evaluate(root_fn, t) + local_x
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
        # Five-millimetre budgets discriminate real stance drift from the
        # sub-millimetre Fourier truncation measured against independent IK.
        # The Fourier fit is approximate; constrain the physically meaningful
        # FK residual as well as the separate per-joint angular residual.
        self.assertLess(max_target_error, 0.005,
                        f"source Fourier FK target residual: {max_target_error} m")
        self.assertLess(max(planted_x) - min(planted_x), 0.005,
                        "source Fourier cycle-local planted-foot horizontal sliding")
        self.assertLess(max(planted_z) - min(planted_z), 0.005,
                        "source Fourier planted-foot vertical sliding")

    def test_all_seven_authored_channels_obey_bounds_and_loop_seams(self):
        """Audit physical q(t), including auxiliary axes omitted by sagittal IK.

        A periodic channel must not jump at its seam; root travel is once-only
        and must not be confused with the six looped joint coordinates.
        """
        source = SOURCE.read_text()
        channels = (
            ("hip_flex", "hip_ik", -0.9, 1.1),
            ("hip_abduct", "hip_abduction", -0.5, 0.5),
            ("hip_rotate", "hip_axial", -0.5, 0.5),
            ("knee_flex", "knee_ik", 0.0, 2.1),
            ("ankle_flex", "ankle_ik", -0.4, 0.5),
            ("ankle_invert", "ankle_inversion", -0.25, 0.25),
        )
        self.assertEqual(source.count("animate "), 7)
        for joint, function, lower, upper in channels:
            with self.subTest(joint=joint):
                self.assertIn(
                    f"animate {joint} loop period:2.4 trajectory:{function}",
                    source,
                )
                expression = authored_function(source, function)
                values = [evaluate(expression, 2.4 * i / 2400)
                          for i in range(2401)]
                self.assertTrue(all(math.isfinite(value) for value in values))
                self.assertGreaterEqual(min(values), lower - 1e-9)
                self.assertLessEqual(max(values), upper + 1e-9)
                self.assertLess(abs(values[0] - values[-1]), 1e-6,
                                f"{joint} loop seam discontinuity")
        self.assertIn(
            "animate root_travel once period:7.2 trajectory:root_progress",
            source,
        )
        root = authored_function(source, "root_progress")
        samples = [evaluate(root, 7.2 * i / 7200)
                   for i in range(7201)]
        self.assertTrue(all(math.isfinite(value) for value in samples))
        self.assertAlmostEqual(samples[0], 0.0)
        self.assertAlmostEqual(samples[-1], 1.38)
        self.assertTrue(all(b > a for a, b in zip(samples, samples[1:])),
                        "once-only traveling root must advance monotonically")

    def test_off_keyframe_linear_glb_sampling_preserves_foot_placement(self):
        """Bound the error introduced by 60 Hz GLB LINEAR joint sampling.

        Source Fourier accuracy alone cannot establish that interpolated
        exported motion remains faithful between sample times. This is an
        independent source-side interpolation budget; binary GLB decoding and
        Blender rendering remain separate mandatory checks.
        """
        source = SOURCE.read_text()
        hip_fn = authored_function(source, "hip_ik")
        knee_fn = authored_function(source, "knee_ik")
        root_fn = authored_function(source, "root_progress")
        maximum = 0.0
        for frame in range(432):
            left = frame / 60
            right = (frame + 1) / 60
            for fraction in (0.13, 0.37, 0.73):
                t = left + fraction * (right - left)
                # Looping channels are evaluated in their local period; root
                # progress is once-only across the full three-cycle clip.
                def sampled(expression, time):
                    a = evaluate(expression, left % 2.4)
                    b = evaluate(expression, right % 2.4)
                    return a + fraction * (b - a)
                hip = sampled(hip_fn, t)
                knee = sampled(knee_fn, t)
                local_x, local_z = forward_leg(hip, knee)
                root_a = evaluate(root_fn, left)
                root_b = evaluate(root_fn, right)
                root_x = root_a + fraction * (root_b - root_a)
                reference = gait(t % 2.4)
                cycle = int(t // 2.4)
                maximum = max(maximum, math.hypot(
                    root_x + local_x - (reference[3] + cycle * 0.46),
                    1.52 + local_z - reference[4]))
        self.assertLess(maximum, 0.005,
                        f"60 Hz interpolated gait foot error: {maximum} m")

    def test_all_six_off_keyframe_channels_match_analytic_trajectories(self):
        """Check actual six-axis LINEAR sampling, not just sagittal FK.

        The source-side interpolation audit catches a poorly sampled auxiliary
        joint even when hip/knee foot placement remains within tolerance.
        Binary GLB decoding and Blender inspection are separate gates.
        """
        source = SOURCE.read_text()
        functions = (
            "hip_ik", "hip_abduction", "hip_axial",
            "knee_ik", "ankle_ik", "ankle_inversion",
        )
        for name in functions:
            with self.subTest(trajectory=name):
                expression = authored_function(source, name)
                maximum = 0.0
                for frame in range(144):
                    left = frame / 60
                    right = (frame + 1) / 60
                    a = evaluate(expression, left)
                    b = evaluate(expression, right)
                    for fraction in (0.13, 0.37, 0.73):
                        t = left + fraction * (right - left)
                        interpolated = a + fraction * (b - a)
                        actual = evaluate(expression, t)
                        self.assertTrue(math.isfinite(interpolated))
                        self.assertTrue(math.isfinite(actual))
                        maximum = max(maximum, abs(interpolated - actual))
                self.assertLess(maximum, 0.001,
                                f"{name} 60 Hz angular interpolation error: {maximum} rad")

    def test_looped_gait_channels_interpolate_across_three_cycle_seams(self):
        """Exercise the actual three-cycle GLB timeline around loop boundaries.

        Interpolating a wrapped function at the seam must not introduce a
        discontinuity or a frame-sized angular excursion.
        """
        source = SOURCE.read_text()
        for name in ("hip_ik", "hip_abduction", "hip_axial",
                     "knee_ik", "ankle_ik", "ankle_inversion"):
            expression = authored_function(source, name)
            with self.subTest(trajectory=name):
                for seam in (2.4, 4.8):
                    left = seam - 1 / 60
                    right = seam
                    a = evaluate(expression, left % 2.4)
                    b = evaluate(expression, 2.4)
                    self.assertAlmostEqual(
                        b, evaluate(expression, 0.0), delta=1e-6,
                        msg=f"{name} source loop seam")
                    for fraction in (0.13, 0.37, 0.73):
                        t = left + fraction / 60
                        linear = a + fraction * (b - a)
                        analytic = evaluate(expression, t % 2.4)
                        self.assertLess(
                            abs(linear - analytic), 0.001,
                            f"{name} three-cycle seam interpolation at {t}s")

    def test_looped_gait_velocity_is_continuous_at_cycle_boundaries(self):
        """A loop can be position-continuous but visibly jerk at every repeat.

        Check one-sided analytic finite-difference velocities against the
        repeated source trajectory. This is a source-side C1 quality gate;
        actual GLB interpolation and Blender motion remain independent gates.
        """
        source = SOURCE.read_text()
        dt = 1e-4
        for name in ("hip_ik", "hip_abduction", "hip_axial",
                     "knee_ik", "ankle_ik", "ankle_inversion"):
            expression = authored_function(source, name)
            with self.subTest(trajectory=name):
                start = evaluate(expression, 0.0)
                end = evaluate(expression, 2.4)
                before = evaluate(expression, 2.4 - dt)
                after = evaluate(expression, dt)
                left_velocity = (end - before) / dt
                right_velocity = (after - start) / dt
                self.assertTrue(math.isfinite(left_velocity))
                self.assertTrue(math.isfinite(right_velocity))
                self.assertLess(
                    abs(left_velocity - right_velocity), 0.05,
                    f"{name} loop seam velocity jump: "
                    f"{left_velocity} vs {right_velocity} rad/s",
                )

    def test_root_rail_metric_matches_distance_typed_trajectory(self):
        """Reject a source/rail metric mismatch before exporting a binary GLB.

        A distance-typed slide must traverse the physical segment in metres.
        This is deliberately independent of the exporter and does not replace
        its mandatory binary-motion audit.
        """
        source = SOURCE.read_text()
        match = re.search(
            r"anchor\s+root_track\s*=\s*segment\(\(([^)]+)\),\(([^)]+)\)\)",
            source,
        )
        self.assertIsNotNone(match, "missing physical root rail")
        start = tuple(float(v.strip()) for v in match.group(1).split(","))
        end = tuple(float(v.strip()) for v in match.group(2).split(","))
        self.assertEqual(len(start), 3)
        self.assertEqual(len(end), 3)
        rail_length = math.dist(start, end)
        self.assertGreater(rail_length, 0.0)
        joint = re.search(
            r"joint\s+root_travel\s*=\s*slide\s+\w+\s+to:root_track"
            r"\s*->\s*progress:\s*distance\s+in\s+"
            r"([0-9.]+)\.\.([0-9.]+)\s+rest:([0-9.]+)",
            source,
        )
        self.assertIsNotNone(joint, "root slide must use a distance coordinate")
        lower, upper, rest = map(float, joint.groups())
        self.assertAlmostEqual(lower, 0.0)
        self.assertAlmostEqual(rest, lower)
        self.assertAlmostEqual(upper - lower, rail_length, places=10)
        trajectory = authored_function(source, "root_progress")
        self.assertAlmostEqual(evaluate(trajectory, 0.0), lower, places=10)
        self.assertAlmostEqual(evaluate(trajectory, 7.2), upper, places=10)
        for i in range(721):
            value = evaluate(trajectory, 7.2 * i / 720)
            self.assertTrue(math.isfinite(value))
            self.assertGreaterEqual(value, lower - 1e-10)
            self.assertLessEqual(value, upper + 1e-10)

    def test_root_distance_interpolation_remains_physical_across_cycle_seams(self):
        """Audit the once-only metre channel on the actual three-cycle timeline.

        A periodic wrap mistakenly applied to root travel can pass tests that
        only inspect the first cycle or the source endpoints. Sample the same
        60 Hz LINEAR schedule used for rotational channels, including both
        2.4 s seams and interior off-keyframe times.
        """
        source = SOURCE.read_text()
        root = authored_function(source, "root_progress")
        maximum = 0.0
        last = -math.inf
        for frame in range(432):
            left = frame / 60
            right = (frame + 1) / 60
            a = evaluate(root, left)
            b = evaluate(root, right)
            self.assertGreater(b, a, "root translation must not wrap or reverse")
            for fraction in (0.13, 0.37, 0.73):
                t = left + fraction * (right - left)
                interpolated = a + fraction * (b - a)
                analytic = evaluate(root, t)
                self.assertGreater(interpolated, last)
                self.assertGreaterEqual(interpolated, -1e-10)
                self.assertLessEqual(interpolated, 1.38 + 1e-10)
                self.assertTrue(math.isfinite(interpolated))
                maximum = max(maximum, abs(interpolated - analytic))
                last = interpolated
        self.assertLess(maximum, 1e-8,
                        f"physical root LINEAR interpolation error: {maximum} m")
        for seam in (2.4, 4.8):
            self.assertAlmostEqual(evaluate(root, seam), 1.38 * seam / 7.2,
                                   delta=1e-10)

    def test_root_progress_is_unwrapped_and_physical(self):
        source = SOURCE.read_text()
        progress = authored_function(source, "root_progress")
        for t in (0, 0.31, 2.4, 3.77, 4.8, 7.2):
            self.assertAlmostEqual(evaluate(progress, t),
                                   0.46 * t / 2.4, places=10)
        self.assertIn("animate root_travel once period:7.2 trajectory:root_progress", source)
        self.assertIn("progress: distance in 0..1.38 rest:0", source)


if __name__ == "__main__":
    unittest.main()
