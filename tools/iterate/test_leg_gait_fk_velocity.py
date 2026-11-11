"""Independent velocity-level IK/FK acceptance for the authored six-DOF gait.

Run: python -m unittest discover -s tools/iterate -p 'test_leg_gait_fk_velocity.py'
This is a source-level oracle; it does not substitute for Blender GLB evidence.
"""
import math
import unittest

from leg_gait_ik import (
    foot_kinematics, forward_leg, gait, joint_kinematics,
)


class GaitVelocityClosure(unittest.TestCase):
    def test_joint_rates_reconstruct_relative_foot_velocity(self):
        # Independent derivative of forward_leg; the test must not reuse the
        # inverse Jacobian or its determinant from joint_kinematics().
        thigh, shin, stride = 0.88, 0.84, 0.46
        for period in (1.2, 2.4, 4.8):
            for phase in (0.1, 0.3, 0.7, 0.85, 0.95):
                with self.subTest(period=period, phase=phase):
                    t = period * phase
                    hip, knee, _, *_ = gait(t, period=period)
                    dh, dk, da = joint_kinematics(t, period=period)
                    vx, vz, _, _ = foot_kinematics(t, period=period)
                    expected_vx = vx - stride / period
                    expected_vz = vz
                    actual_vx = (
                        thigh * math.cos(hip) * dh
                        + shin * math.cos(hip + knee) * (dh + dk)
                    )
                    actual_vz = (
                        thigh * math.sin(hip) * dh
                        + shin * math.sin(hip + knee) * (dh + dk)
                    )
                    self.assertAlmostEqual(actual_vx, expected_vx, delta=1e-10)
                    self.assertAlmostEqual(actual_vz, expected_vz, delta=1e-10)
                    self.assertAlmostEqual(dh + dk + da, 0, delta=1e-12)

    def test_nondefault_segment_lengths_preserve_fk_velocity_closure(self):
        # A customized rig must not solve positions with default lengths
        # while differentiating a different Jacobian.
        for thigh, shin in ((0.95, 0.80), (0.80, 0.95)):
            for period in (1.2, 2.4, 4.8):
                for phase in (0.2, 0.75, 0.9):
                    with self.subTest(thigh=thigh, shin=shin, period=period, phase=phase):
                        t = period * phase
                        h = period * 1e-6
                        kwargs = dict(period=period, thigh=thigh, shin=shin)
                        q = gait(t, **kwargs)
                        reconstructed = forward_leg(q[0], q[1], thigh, shin)
                        expected = (q[3] - 0.46 * phase, q[4] - 1.52)
                        for actual, target in zip(reconstructed, expected):
                            self.assertAlmostEqual(actual, target, delta=1e-10)
                        rates = joint_kinematics(t, **kwargs)
                        before = gait(t - h, **kwargs)
                        after = gait(t + h, **kwargs)
                        observed = tuple(
                            (b - a) / (2*h) for a, b in zip(
                                forward_leg(before[0], before[1], thigh, shin),
                                forward_leg(after[0], after[1], thigh, shin)))
                        hip, knee = q[:2]
                        predicted = (
                            thigh*math.cos(hip)*rates[0]
                            + shin*math.cos(hip+knee)*(rates[0]+rates[1]),
                            thigh*math.sin(hip)*rates[0]
                            + shin*math.sin(hip+knee)*(rates[0]+rates[1]))
                        for actual, target in zip(predicted, observed):
                            self.assertAlmostEqual(actual, target, delta=2e-6)

    def test_periodic_joint_rate_seam_matches_analytic_oracle(self):
        # The periodic joint coordinates must also close in velocity. This
        # catches a visible animation jerk even when the first and last GLB
        # keys have identical rotations. Check both sides of the wrap without
        # treating the translated world foot as a periodic position.
        for period in (1.2, 2.4, 4.8):
            with self.subTest(period=period):
                epsilon = period * 1e-7
                left = joint_kinematics(period - epsilon, period=period)
                right = joint_kinematics(epsilon, period=period)
                at_seam = joint_kinematics(0.0, period=period)
                for a, b, c in zip(left, right, at_seam):
                    self.assertTrue(all(math.isfinite(x) for x in (a, b, c)))
                    self.assertAlmostEqual(a, c, delta=2e-5)
                    self.assertAlmostEqual(b, c, delta=2e-5)

    def test_off_keyframe_fk_derivative_matches_joint_rates(self):
        for period in (1.2, 2.4, 4.8):
            h = period * 1e-6
            for phase in (0.17, 0.73, 0.91):
                with self.subTest(period=period, phase=phase):
                    t = period * phase
                    before = gait(t - h, period=period)
                    after = gait(t + h, period=period)
                    p_before = forward_leg(before[0], before[1])
                    p_after = forward_leg(after[0], after[1])
                    observed = tuple((b - a) / (2*h)
                                     for a, b in zip(p_before, p_after))
                    vx, vz, _, _ = foot_kinematics(t, period=period)
                    self.assertAlmostEqual(observed[0], vx - 0.46/period,
                                           delta=2e-6)
                    self.assertAlmostEqual(observed[1], vz, delta=2e-6)


if __name__ == "__main__":
    unittest.main()
