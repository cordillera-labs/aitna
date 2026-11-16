"""Regression tests for analytic gait sampling acceptance, independent of GLB."""
import math
import unittest

from tools.iterate.leg_gait_ik import (
    audit_linear_sampling, recommend_sampling_fps, sample_times,
    gait, forward_leg, joint_kinematics, foot_kinematics,
)



def evaluate_authored_trajectory(expression, t):
    """Evaluate the restricted authored Fourier subset without Python eval.

    This is a source-test oracle, not the production Aitna evaluator.
    Unsupported syntax and nonfinite results fail closed.
    """
    import ast

    if not math.isfinite(t):
        raise ValueError("nonfinite local trajectory time")

    def finite(value):
        if not math.isfinite(value):
            raise ValueError("nonfinite intermediate trajectory value")
        return value

    def walk(node):
        if isinstance(node, ast.Expression):
            return walk(node.body)
        if isinstance(node, ast.Constant) and type(node.value) in (int, float):
            return finite(float(node.value))
        if isinstance(node, ast.Name) and node.id == "t":
            return t
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, (ast.USub, ast.UAdd)):
            operand = walk(node.operand)
            return finite(-operand if isinstance(node.op, ast.USub) else operand)
        if isinstance(node, ast.BinOp) and isinstance(node.op, (ast.Add, ast.Sub, ast.Mult, ast.Div)):
            a, b = walk(node.left), walk(node.right)
            if isinstance(node.op, ast.Add):
                return finite(a + b)
            if isinstance(node.op, ast.Sub):
                return finite(a - b)
            if isinstance(node.op, ast.Mult):
                return finite(a * b)
            if b == 0:
                raise ValueError("division by zero in authored trajectory")
            return finite(a / b)
        if (isinstance(node, ast.Call) and len(node.args) == 1
                and not node.keywords and isinstance(node.func, ast.Name)
                and node.func.id in ("sin", "cos")):
            return finite(getattr(math, node.func.id)(walk(node.args[0])))
        raise ValueError(f"unsupported trajectory expression: {ast.dump(node)}")

    result = walk(expression)
    if not math.isfinite(result):
        raise ValueError("nonfinite authored trajectory coordinate")
    return result

class GaitSamplingBudgetTests(unittest.TestCase):
    def test_authored_expression_oracle_rejects_unsafe_and_nonfinite(self):
        import ast
        for expression in ("__import__('os').system('true')", "t.__class__",
                           "[t]", "t ** 2", "sin(t, t)", "True", "1e309", "1/0", "1e308*1e308", "sin(1e309)"):
            with self.subTest(expression=expression), self.assertRaises((ValueError, OverflowError)):
                evaluate_authored_trajectory(ast.parse(expression, mode="eval"), 0.3)
        import ast
        for time in (math.nan, math.inf, -math.inf):
            with self.subTest(time=time), self.assertRaises(ValueError):
                evaluate_authored_trajectory(ast.parse("t", mode="eval"), time)
        self.assertAlmostEqual(
            evaluate_authored_trajectory(ast.parse("sin(t) + 2*cos(-t)", mode="eval"), 0.3),
            math.sin(0.3) + 2*math.cos(-0.3),
        )

    def test_higher_rate_reduces_error(self):
        coarse = audit_linear_sampling(fps=15, probes_per_interval=8)
        fine = audit_linear_sampling(fps=120, probes_per_interval=8)
        for joint in ("hip", "knee", "ankle"):
            self.assertLess(
                fine["max_joint_error_rad"][joint],
                coarse["max_joint_error_rad"][joint],
                joint,
            )

    def test_recommended_rate_meets_budget(self):
        result = recommend_sampling_fps(
            max_error_rad=0.001, initial_fps=15, max_fps=960)
        self.assertLessEqual(result["max_error_rad"], 0.001)
        self.assertEqual(
            result["audit"]["key_count"],
            len(sample_times(2.4, result["recommended_fps"])),
        )

    def test_impossible_budget_fails_closed(self):
        with self.assertRaisesRegex(ValueError, "budget not met"):
            recommend_sampling_fps(
                max_error_rad=1e-14, initial_fps=15, max_fps=15)

    def test_partial_final_frame_retained(self):
        # The authored endpoint is not necessarily on the FPS grid.
        times = sample_times(1.05, 10)
        self.assertEqual(times[0], 0.0)
        self.assertEqual(times[-1], 1.05)
        self.assertEqual(len(times), 12)
        self.assertTrue(all(b > a for a, b in zip(times, times[1:])))
        self.assertAlmostEqual(times[-2], 1.0)

    def test_subframe_clip_has_two_keys_and_can_be_audited(self):
        # A clip shorter than one frame still has a nonempty interval.
        times = sample_times(0.001, 24)
        self.assertEqual(times, [0.0, 0.001])
        audit = audit_linear_sampling(period=0.001, fps=24)
        self.assertEqual(audit["key_count"], 2)
        self.assertTrue(all(math.isfinite(v) for v in
                            audit["max_joint_error_rad"].values()))

    def test_exact_frame_endpoint_not_duplicated(self):
        times = sample_times(2.0, 24)
        self.assertEqual(len(times), 49)
        self.assertEqual(times[-1], 2.0)
        self.assertTrue(all(b > a for a, b in zip(times, times[1:])))

    def test_analytic_joint_rates_match_off_keyframe_derivatives(self):
        # The Jacobian oracle must differentiate q(t), not sampled keys.
        period = 2.4
        h = 1e-5
        for phase in (0.10, 0.35, 0.58, 0.63, 0.78, 0.95):
            t = period * phase
            rates = joint_kinematics(t, period=period)
            before = gait(t-h, period=period)[:3]
            after = gait(t+h, period=period)[:3]
            for axis, (rate, a, b) in enumerate(zip(rates, before, after)):
                self.assertAlmostEqual(rate, (b-a)/(2*h), delta=2e-4,
                                       msg=f"axis {axis}, phase {phase}")

    def test_fk_reconstructs_world_foot_at_off_keyframe_times(self):
        period = 2.4
        stride = 0.46
        for phase in (0.013, 0.217, 0.599, 0.601, 0.737, 0.983):
            t = period * phase
            hip, knee, _, world_x, world_z, _ = gait(t, period=period)
            x, z = forward_leg(hip, knee)
            self.assertAlmostEqual(x + stride*phase, world_x, delta=1e-9)
            self.assertAlmostEqual(z + 1.52, world_z, delta=1e-9)

    def test_stance_foot_velocity_and_acceleration_are_zero(self):
        for phase in (0.0, 0.2, 0.59):
            self.assertEqual(foot_kinematics(2.4*phase), (0.0,)*4)


    def test_authored_trajectory_functions_match_analytic_ik_off_grid(self):
        """Check the actual .aitna Fourier drivers, not only the CSV oracle.

        This is a source-side numerical gate; GLB consumer decoding remains
        a separate required acceptance test.
        """
        import ast
        import re
        from pathlib import Path

        source = Path(
            "tools/research/quality_fixtures/stacked_six_dof_leg.aitna"
        ).read_text()
        expected_channels = {
            "hip_flex": "hip_ik",
            "knee_flex": "knee_ik",
            "ankle_flex": "ankle_ik",
            "hip_abduct": "hip_abduction",
            "hip_rotate": "hip_axial",
            "ankle_invert": "ankle_inversion",
        }
        for joint, fn in expected_channels.items():
            self.assertRegex(
                source,
                rf"(?m)^\s*animate {joint} loop period:2\.4 trajectory:{fn}\s*$",
            )
        self.assertEqual(
            len(re.findall(r"(?m)^\s*animate \w+ ", source)), 6
        )

        # Parse each authored expression once; the 997 off-grid probes per
        # channel must measure the expression, not repeated AST parsing.
        parsed_functions = {}
        for name in expected_channels.values():
            match = re.search(
                rf"(?m)^\s*fn {name}\(t: Number\): Number = (.+)$",
                source,
            )
            self.assertIsNotNone(match, f"missing authored {name}")
            parsed_functions[name] = ast.parse(match.group(1), mode="eval")

        def evaluate_function(name, t):
            return evaluate_authored_trajectory(parsed_functions[name], t)

        # Irrational-offset probes avoid coinciding with the Fourier fit grid,
        # the 60 fps export grid, or the gait's stance/swing transition.
        worst = [0.0, 0.0, 0.0]
        for i in range(173):
            t = 2.4 * ((i + 0.317) / 173)
            oracle = gait(t)[:3]
            actual = tuple(evaluate_function(name, t) for name in
                           ("hip_ik", "knee_ik", "ankle_ik"))
            for axis, (a, b) in enumerate(zip(actual, oracle)):
                self.assertTrue(math.isfinite(a))
                worst[axis] = max(worst[axis], abs(a - b))
        # Looping GLB clips must not jump at the seam. The fitted source
        # functions, not just the analytic IK oracle, must close in physical
        # joint coordinates and have matching one-sided angular velocities.
        # A visually small position jump can still create a severe impulse.
        h = 1e-4
        # Every exported channel, including auxiliary balance axes, must
        # respect its physical joint bounds between keys. The source-side
        # gate complements (but does not replace) independent GLB decoding.
        bounds = {
            "hip_ik": (-0.9, 1.1),
            "knee_ik": (0.0, 2.1),
            "ankle_ik": (-0.4, 0.5),
            "hip_abduction": (-0.5, 0.5),
            "hip_axial": (-0.5, 0.5),
            "ankle_inversion": (-0.25, 0.25),
        }
        # Bind the numerical oracle to the actual source declarations. A
        # fixture edit must not silently invalidate hard-coded test limits.
        for joint, fn in expected_channels.items():
            match = re.search(
                rf"(?m)^\s*joint {joint} = hinge .*? -> \w+: angle in "
                rf"(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?) rest:",
                source,
            )
            self.assertIsNotNone(match, f"missing typed joint bounds: {joint}")
            declared = tuple(float(v) for v in match.groups())
            self.assertEqual(declared, bounds[fn],
                             f"{joint} trajectory test bounds drifted from source")
        for name, (lower, upper) in bounds.items():
            for i in range(997):
                t = 2.4 * ((i + 0.271828) / 997)
                value = evaluate_function(name, t)
                self.assertTrue(math.isfinite(value), f"{name} nonfinite at {t}")
                self.assertGreaterEqual(value, lower,
                                        f"{name} below joint bound at {t}")
                self.assertLessEqual(value, upper,
                                     f"{name} above joint bound at {t}")

        for name in bounds:
            start = evaluate_function(name, 0.0)
            end = evaluate_function(name, 2.4)
            self.assertAlmostEqual(start, end, delta=1e-3,
                                   msg=f"{name} position loop seam")
            left_rate = (end - evaluate_function(name, 2.4-h)) / h
            right_rate = (evaluate_function(name, h) - start) / h
            self.assertAlmostEqual(left_rate, right_rate, delta=0.02,
                                   msg=f"{name} velocity loop seam")

        for axis, error in enumerate(worst):
            self.assertLess(error, 0.04,
                            f"source trajectory axis {axis} deviates from IK by {error} rad")

    def test_authored_stance_foot_is_planted_off_export_grid(self):
        """Reconstruct the authored foot in world space during planted stance.

        Unlike an IK-only test, this consumes the actual .aitna hip/knee
        functions. It is a source-side anatomical gate, not a GLB render.
        """
        import ast
        import re
        from pathlib import Path

        source = Path(
            "tools/research/quality_fixtures/stacked_six_dof_leg.aitna"
        ).read_text()
        expressions = {}
        for name in ("hip_ik", "knee_ik"):
            match = re.search(
                rf"(?m)^\s*fn {name}\(t: Number\): Number = (.+)$",
                source,
            )
            self.assertIsNotNone(match, name)
            expressions[name] = ast.parse(match.group(1), mode="eval")

        period = 2.4
        stride = 0.46
        world_feet = []
        for i in range(121):
            # Irrational offset avoids matching the export sampling grid.
            phase = 0.60 * (i + 0.41421356237) / 122
            t = period * phase
            hip = evaluate_authored_trajectory(expressions["hip_ik"], t)
            knee = evaluate_authored_trajectory(expressions["knee_ik"], t)
            x, z = forward_leg(hip, knee)
            world_feet.append((x + stride * phase, z + 1.52))
        reference = world_feet[0]
        maximum = max(math.hypot(x - reference[0], z - reference[1])
                      for x, z in world_feet)
        # Fourier-fit approximation can move the planted foot slightly,
        # but visible sliding larger than 5 cm is unacceptable.
        self.assertLess(maximum, 0.05,
                        f"authored stance foot drift {maximum:.6g} m")

    def test_authored_sagittal_velocity_tracks_analytic_ik(self):
        """Measure authored gait velocity against independent IK Jacobian.

        This checks actual source functions at off-keyframe times, not only
        their periodicity or their position fit. Rendering remains mandatory.
        """
        import ast
        import re
        from pathlib import Path

        source = Path(
            "tools/research/quality_fixtures/stacked_six_dof_leg.aitna"
        ).read_text()
        functions = {}
        for name in ("hip_ik", "knee_ik", "ankle_ik"):
            match = re.search(
                rf"(?m)^\s*fn {name}\(t: Number\): Number = (.+)$",
                source,
            )
            self.assertIsNotNone(match, name)
            functions[name] = ast.parse(match.group(1), mode="eval")

        period = 2.4
        h = 1e-4
        maximum = [0.0, 0.0, 0.0]
        # Avoid the stance/swing boundary, where the reference's acceleration
        # can change sharply; compare physical angular velocities in rad/s.
        for phase in (0.071, 0.193, 0.327, 0.471, 0.573,
                      0.629, 0.703, 0.817, 0.937):
            t = period * phase
            expected = joint_kinematics(t, period=period)
            for axis, name in enumerate(("hip_ik", "knee_ik", "ankle_ik")):
                expr = functions[name]
                actual = (
                    evaluate_authored_trajectory(expr, t + h)
                    - evaluate_authored_trajectory(expr, t - h)
                ) / (2 * h)
                self.assertTrue(math.isfinite(actual), (name, t))
                maximum[axis] = max(maximum[axis], abs(actual - expected[axis]))
        # Independently evaluated the fixture Fourier functions against the
        # analytic two-link IK at these phases: worst observed error was
        # 0.0143 rad/s. Keep margin for platform floating-point differences,
        # but reject materially degraded gait timing. GLB/Cycles remain gated.
        for axis, error in enumerate(maximum):
            self.assertLess(
                error, 0.05,
                f"sagittal axis {axis} authored velocity error {error:.6g} rad/s",
            )

    def test_authored_six_channel_linear_sampling_between_glb_keys(self):
        """Audit the authored Fourier drivers at times absent from 60 fps keys.

        This is a source-side interpolation budget, NOT independent GLB
        decoding. The consumer-side Blender gate remains mandatory.
        """
        import ast
        import re
        from pathlib import Path

        source = Path(
            "tools/research/quality_fixtures/stacked_six_dof_leg.aitna"
        ).read_text()
        channels = (
            "hip_ik", "knee_ik", "ankle_ik",
            "hip_abduction", "hip_axial", "ankle_inversion",
        )
        expressions = {}
        for name in channels:
            match = re.search(
                rf"(?m)^\s*fn {name}\(t: Number\): Number = (.+)$",
                source,
            )
            self.assertIsNotNone(match, name)
            expressions[name] = ast.parse(match.group(1), mode="eval")

        def value(name, t):
            return evaluate_authored_trajectory(expressions[name], t)

        times = sample_times(2.4, 60)
        for name in channels:
            maximum = 0.0
            worst_time = 0.0
            for left, right in zip(times, times[1:]):
                a, b = value(name, left), value(name, right)
                for fraction in (0.173, 0.391, 0.617, 0.829):
                    t = left + fraction * (right - left)
                    error = abs(value(name, t) -
                                (a + fraction * (b - a)))
                    if error > maximum:
                        maximum, worst_time = error, t
            self.assertLess(
                maximum, 0.01,
                f"{name}: 60 fps linear sampling deviates by "
                f"{maximum:.6g} rad at {worst_time:.6g} s",
            )

    def test_authored_loop_trajectories_are_periodic_at_off_grid_times(self):
        """A looping physical-coordinate driver must repeat after its period.

        Probe the authored functions outside the exported clip as well as
        inside it; matching only the two seam endpoints misses drift.
        This tests the source functions, not glTF playback wrapping.
        """
        import ast
        import re
        from pathlib import Path

        source = Path(
            "tools/research/quality_fixtures/stacked_six_dof_leg.aitna"
        ).read_text()
        channels = (
            "hip_ik", "knee_ik", "ankle_ik",
            "hip_abduction", "hip_axial", "ankle_inversion",
        )
        for name in channels:
            match = re.search(
                rf"(?m)^\s*fn {name}\(t: Number\): Number = (.+)$",
                source,
            )
            self.assertIsNotNone(match, name)
            expression = ast.parse(match.group(1), mode="eval")
            for i in range(31):
                t = 2.4 * (i + 0.41421356237) / 31
                baseline = evaluate_authored_trajectory(expression, t)
                for offset in (-2.4, 2.4, 4.8):
                    shifted = evaluate_authored_trajectory(expression, t + offset)
                    self.assertAlmostEqual(
                        baseline, shifted, delta=1e-3,
                        msg=f"{name}: period drift at {t:.6g}s + {offset}s",
                    )

    def test_authored_periodic_joint_velocities_repeat_off_grid(self):
        """Looped physical trajectories must repeat velocity, not just pose.

        This probes the source-authored continuous functions at shifted
        local times. It is not a substitute for exported GLB decoding or
        independent Blender playback.
        """
        import ast
        import re
        from pathlib import Path

        source = Path(
            "tools/research/quality_fixtures/stacked_six_dof_leg.aitna"
        ).read_text()
        channels = (
            "hip_ik", "knee_ik", "ankle_ik",
            "hip_abduction", "hip_axial", "ankle_inversion",
        )
        period = 2.4
        h = 1e-4
        for name in channels:
            match = re.search(
                rf"(?m)^\s*fn {name}\(t: Number\): Number = (.+)$",
                source,
            )
            self.assertIsNotNone(match, name)
            expression = ast.parse(match.group(1), mode="eval")

            def rate(t):
                before = evaluate_authored_trajectory(expression, t - h)
                after = evaluate_authored_trajectory(expression, t + h)
                return (after - before) / (2 * h)

            for i in range(31):
                t = period * (i + 0.61803398875) / 31
                baseline = rate(t)
                for cycles in (-2, -1, 1, 2):
                    shifted = rate(t + cycles * period)
                    self.assertAlmostEqual(
                        baseline, shifted, delta=0.002,
                        msg=f"{name}: velocity period drift at {t:.6g}s, "
                            f"cycle {cycles}",
                    )

    def test_interpolated_stance_slip_is_finite_and_reduces_with_sampling(self):
        """Measure the actual interpolated FK contact error, not analytic IK."""
        from tools.iterate.leg_gait_ik import audit_interpolated_stance_slip
        coarse = audit_interpolated_stance_slip(fps=15, probes_per_interval=8)
        fine = audit_interpolated_stance_slip(fps=120, probes_per_interval=8)
        for result in (coarse, fine):
            self.assertGreater(result["stance_probes"], 0)
            self.assertTrue(math.isfinite(result["max_interpolated_stance_slip_m"]))
            self.assertGreaterEqual(result["max_interpolated_stance_slip_m"], 0)
            self.assertGreaterEqual(result["worst_time_s"], 0)
            self.assertLess(result["worst_time_s"], 2.4)
        self.assertLess(fine["max_interpolated_stance_slip_m"],
                        coarse["max_interpolated_stance_slip_m"])

    def test_terminal_wrap_slip_is_not_hidden_from_acceptance(self):
        """Separate the discontinuous final GLB interval without discarding it."""
        from tools.iterate.leg_gait_ik import audit_interpolated_stance_slip
        for fps in (15, 60, 120):
            result = audit_interpolated_stance_slip(fps=fps)
            # Terminal interval lies in swing, so a stance-only probe count
            # of zero is expected. The full-interval seam error is the gate.
            self.assertEqual(result["terminal_seam_probes"], 0)
            self.assertGreater(result["terminal_max_foot_error_m"], 0)
            self.assertTrue(math.isfinite(result["terminal_max_foot_error_m"]))
            self.assertTrue(math.isfinite(result["max_terminal_seam_slip_m"]))
            self.assertTrue(math.isfinite(result["max_interior_stance_slip_m"]))
            self.assertAlmostEqual(
                result["max_interpolated_stance_slip_m"],
                max(result["max_terminal_seam_slip_m"],
                    result["max_interior_stance_slip_m"]),
                delta=1e-12,
            )

    def test_interpolated_stance_slip_honors_custom_geometry(self):
        """A changed leg length or stride must reach both IK keys and FK."""
        from tools.iterate.leg_gait_ik import audit_interpolated_stance_slip
        custom = dict(period=2.4, fps=30, probes_per_interval=6,
                      stance_fraction=0.55, stride=0.32,
                      thigh=0.91, shin=0.82, hip_height=1.48)
        result = audit_interpolated_stance_slip(**custom)
        self.assertGreater(result["stance_probes"], 0)
        self.assertTrue(math.isfinite(result["max_interpolated_stance_slip_m"]))
        # The same model at a finer key rate should reduce contact drift.
        finer = audit_interpolated_stance_slip(**{**custom, "fps": 120})
        self.assertLess(finer["max_interpolated_stance_slip_m"],
                        result["max_interpolated_stance_slip_m"])

    def test_interpolated_stance_slip_rejects_invalid_inputs(self):
        from tools.iterate.leg_gait_ik import audit_interpolated_stance_slip
        for kwargs in ({"probes_per_interval": 0},
                       {"stance_fraction": 0},
                       {"stance_fraction": 1},
                       {"stance_fraction": math.nan},
                       {"hip_height": 0},
                       {"hip_height": math.inf},
                       {"fps": 0},
                       {"period": 0}):
            with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                audit_interpolated_stance_slip(**kwargs)

    def test_invalid_budgets_and_rates_rejected(self):
        for value in (0, -1, math.inf, math.nan):
            with self.subTest(value=value), self.assertRaises(ValueError):
                recommend_sampling_fps(max_error_rad=value)
        with self.assertRaises(ValueError):
            recommend_sampling_fps(initial_fps=60, max_fps=30)


if __name__ == "__main__":
    unittest.main()
