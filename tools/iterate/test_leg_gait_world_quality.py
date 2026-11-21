"""Independent gait quality regression at non-keyframe times.

This checks the analytic authoring oracle, not Blender/GLB visual acceptance.
Run: python3 -m unittest tools.iterate.test_leg_gait_world_quality -v
"""
import math
import unittest

from tools.iterate.leg_gait_ik import (
    forward_leg, foot_kinematics, joint_kinematics, traveling_gait,
)


class TravelingGaitWorldQualityTests(unittest.TestCase):
    def test_multicycle_world_foot_plant_and_swing_clearance(self):
        period, stride, hip_height = 2.405, 0.46, 1.52
        clearance = 0.16
        # Deliberately probe away from the exported frame grid.
        for cycle in range(3):
            planted_x = stride * (cycle + 0.5)
            for fraction in (0.03, 0.17, 0.31, 0.48, 0.59):
                t = period * (cycle + fraction)
                hip, knee, _, foot_x, foot_z, contact, root_x = traveling_gait(
                    t, period=period, stride=stride, clearance=clearance)
                self.assertEqual(contact, 1)
                self.assertAlmostEqual(foot_x, planted_x, delta=1e-11)
                self.assertAlmostEqual(foot_z, 0, delta=1e-11)
                dx, dz = forward_leg(hip, knee)
                self.assertAlmostEqual(root_x + dx, foot_x, delta=1e-10)
                self.assertAlmostEqual(hip_height + dz, foot_z, delta=1e-10)
                vx, vz, ax, az = foot_kinematics(
                    t, period=period, stride=stride, clearance=clearance)
                self.assertEqual((vx, vz, ax, az), (0, 0, 0, 0))
            for fraction in (0.65, 0.72, 0.8, 0.9, 0.97):
                t = period * (cycle + fraction)
                pose = traveling_gait(
                    t, period=period, stride=stride, clearance=clearance)
                self.assertEqual(pose[5], 0)
                self.assertGreater(pose[4], 0)
                self.assertLessEqual(pose[4], clearance + 1e-12)
                self.assertTrue(all(math.isfinite(q) for q in pose[:3]))

    def test_joint_rates_match_off_grid_world_foot_velocity(self):
        period, stride = 2.405, 0.46
        for cycle in range(3):
            for fraction in (0.13, 0.42, 0.67, 0.78, 0.94):
                t = period * (cycle + fraction)
                hip, knee, *_ = traveling_gait(t, period=period, stride=stride)
                hip_rate, knee_rate, ankle_rate = joint_kinematics(
                    t, period=period, stride=stride)
                foot_vx, foot_vz, *_ = foot_kinematics(
                    t, period=period, stride=stride)
                predicted_vx = (stride / period
                    + 0.88 * math.cos(hip) * hip_rate
                    + 0.84 * math.cos(hip + knee) * (hip_rate + knee_rate))
                predicted_vz = (0.88 * math.sin(hip) * hip_rate
                    + 0.84 * math.sin(hip + knee) * (hip_rate + knee_rate))
                self.assertAlmostEqual(predicted_vx, foot_vx, delta=1e-9)
                self.assertAlmostEqual(predicted_vz, foot_vz, delta=1e-9)
                self.assertAlmostEqual(
                    hip_rate + knee_rate + ankle_rate, 0, delta=1e-10)


    def test_off_grid_trajectory_rates_against_independent_finite_differences(self):
        """Detect a shared analytic-derivative bug with sampled q(t +/- dt).

        The independent central difference uses actual traveling-gait poses
        rather than foot_kinematics or joint_kinematics as its oracle.
        Stay away from contact switches and cycle folds, where derivatives
        can be one-sided or discontinuous.
        """
        period, stride, clearance = 2.405, 0.46, 0.16
        dt = period * 1e-5
        for cycle in range(3):
            for fraction in (0.12, 0.28, 0.43, 0.69, 0.81, 0.93):
                t = period * (cycle + fraction)
                before = traveling_gait(
                    t - dt, period=period, stride=stride, clearance=clearance)
                after = traveling_gait(
                    t + dt, period=period, stride=stride, clearance=clearance)
                current = traveling_gait(
                    t, period=period, stride=stride, clearance=clearance)
                # The central difference must not straddle a contact switch.
                self.assertEqual(before[5], current[5])
                self.assertEqual(after[5], current[5])
                rates = joint_kinematics(
                    t, period=period, stride=stride, clearance=clearance)
                for index, rate in enumerate(rates):
                    sampled_rate = (after[index] - before[index]) / (2 * dt)
                    self.assertAlmostEqual(
                        sampled_rate, rate, delta=2e-5,
                        msg=f"joint {index}, cycle {cycle}, phase {fraction}")
                velocity = foot_kinematics(
                    t, period=period, stride=stride, clearance=clearance)
                for index, analytic in ((3, velocity[0]), (4, velocity[1])):
                    sampled = (after[index] - before[index]) / (2 * dt)
                    self.assertAlmostEqual(
                        sampled, analytic, delta=2e-5,
                        msg=f"foot coordinate {index}, cycle {cycle}, phase {fraction}")


    def test_off_grid_foot_acceleration_against_velocity_and_position_differences(self):
        """Independent acceleration oracle across stance and swing.

        A closed-form acceleration can agree with a mistaken analytic velocity;
        compare both with sampled world positions, avoiding contact switches.
        """
        period, stride, clearance = 2.405, 0.46, 0.16
        h = period * 1e-4
        for cycle in range(3):
            for fraction in (0.11, 0.35, 0.52, 0.67, 0.76, 0.88, 0.96):
                t = period * (cycle + fraction)
                before = traveling_gait(
                    t - h, period=period, stride=stride, clearance=clearance)
                current = traveling_gait(
                    t, period=period, stride=stride, clearance=clearance)
                after = traveling_gait(
                    t + h, period=period, stride=stride, clearance=clearance)
                self.assertEqual((before[5], after[5]), (current[5], current[5]))
                v_before = foot_kinematics(
                    t - h, period=period, stride=stride, clearance=clearance)
                v_after = foot_kinematics(
                    t + h, period=period, stride=stride, clearance=clearance)
                analytic = foot_kinematics(
                    t, period=period, stride=stride, clearance=clearance)
                for position_index, acceleration_index in ((3, 2), (4, 3)):
                    from_position = (
                        after[position_index] - 2 * current[position_index]
                        + before[position_index]) / (h * h)
                    velocity_index = position_index - 3
                    from_velocity = (
                        v_after[velocity_index] - v_before[velocity_index]) / (2 * h)
                    expected = analytic[acceleration_index]
                    self.assertAlmostEqual(
                        from_position, expected, delta=2e-3,
                        msg=f"position acceleration axis {position_index}, cycle {cycle}, phase {fraction}")
                    self.assertAlmostEqual(
                        from_velocity, expected, delta=2e-3,
                        msg=f"velocity acceleration axis {position_index}, cycle {cycle}, phase {fraction}")


    def test_time_rescaling_preserves_pose_and_scales_physical_derivatives(self):
        """A different gait period must not alter q(phase) or world geometry.

        Physical velocity scales as 1/T and acceleration as 1/T².
        Check the sampled joint trajectory as well as the foot oracle; this
        catches accidentally treating seconds as normalized animation phase.
        """
        stride, clearance = 0.46, 0.16
        baseline_period = 2.405
        for cycle in range(3):
            for phase in (0.09, 0.37, 0.58, 0.66, 0.79, 0.95):
                baseline_t = baseline_period * (cycle + phase)
                base = traveling_gait(
                    baseline_t, period=baseline_period,
                    stride=stride, clearance=clearance)
                base_rates = joint_kinematics(
                    baseline_t, period=baseline_period,
                    stride=stride, clearance=clearance)
                base_foot = foot_kinematics(
                    baseline_t, period=baseline_period,
                    stride=stride, clearance=clearance)
                for scale in (0.5, 1.75, 3.0):
                    period = baseline_period * scale
                    t = period * (cycle + phase)
                    pose = traveling_gait(
                        t, period=period, stride=stride,
                        clearance=clearance)
                    for index in range(5):
                        self.assertAlmostEqual(
                            pose[index], base[index], delta=1e-10,
                            msg=f"pose {index}, phase {phase}, scale {scale}")
                    self.assertEqual(pose[5], base[5])
                    self.assertAlmostEqual(pose[6], base[6], delta=1e-10)
                    rates = joint_kinematics(
                        t, period=period, stride=stride,
                        clearance=clearance)
                    for rate, baseline in zip(rates, base_rates):
                        self.assertAlmostEqual(
                            rate * scale, baseline, delta=1e-9)
                    foot = foot_kinematics(
                        t, period=period, stride=stride,
                        clearance=clearance)
                    for index, (actual, baseline) in enumerate(
                            zip(foot, base_foot)):
                        factor = scale if index < 2 else scale * scale
                        self.assertAlmostEqual(
                            actual * factor, baseline, delta=1e-9)


    def test_contact_transitions_are_c2_in_world_foot_coordinates(self):
        """Check the actual authored gait on both sides of contact transitions.

        At lift-off and at the cycle fold the foot position, velocity and
        acceleration must join continuously. This probes the source trajectory
        in seconds, not the analytic velocity oracle alone. Contact itself is
        intentionally discrete and is checked separately.
        """
        period, stride = 2.405, 0.46
        epsilon = period * 1e-5
        for cycle in range(1, 4):
            for boundary, before_contact, after_contact in (
                (period * (cycle - 1 + 0.60), 1, 0),
                (period * cycle, 0, 1),
            ):
                before = traveling_gait(boundary - epsilon, period=period, stride=stride)
                at = traveling_gait(boundary, period=period, stride=stride)
                after = traveling_gait(boundary + epsilon, period=period, stride=stride)
                self.assertEqual(before[5], before_contact)
                self.assertEqual(at[5], after_contact)
                self.assertEqual(after[5], after_contact)
                # Both one-sided position slopes approach the same derivative.
                # The expected second-order mismatch is O(epsilon^2), since
                # the authored swing is C2 at either end.
                for axis in (3, 4):
                    left_velocity = (at[axis] - before[axis]) / epsilon
                    right_velocity = (after[axis] - at[axis]) / epsilon
                    self.assertAlmostEqual(left_velocity, right_velocity, delta=1e-5)
                    self.assertAlmostEqual(
                        at[axis], before[axis], delta=2e-4)
                    self.assertAlmostEqual(
                        at[axis], after[axis], delta=2e-4)
                left = foot_kinematics(boundary - epsilon, period=period, stride=stride)
                right = foot_kinematics(boundary + epsilon, period=period, stride=stride)
                for index in range(4):
                    self.assertAlmostEqual(left[index], right[index], delta=2e-3)



    def test_contact_transitions_are_c1_in_joint_coordinates(self):
        """Foot continuity alone does not rule out a visible knee/ankle snap.

        Independently sample q(t) on both sides of lift-off and the loop
        fold. Compare the two one-sided physical angular velocities against
        the analytic joint rates. All three joints must join continuously,
        including the dependent ankle channel.
        """
        period = 2.405
        dt = period * 1e-5
        for cycle in range(1, 4):
            for boundary in (period * (cycle - 1 + 0.60), period * cycle):
                left = traveling_gait(boundary - dt, period=period)
                at = traveling_gait(boundary, period=period)
                right = traveling_gait(boundary + dt, period=period)
                left_rate = joint_kinematics(boundary - dt, period=period)
                right_rate = joint_kinematics(boundary + dt, period=period)
                for axis in range(3):
                    one_sided_left = (at[axis] - left[axis]) / dt
                    one_sided_right = (right[axis] - at[axis]) / dt
                    self.assertAlmostEqual(
                        one_sided_left, one_sided_right, delta=2e-3,
                        msg=f"joint {axis} at contact boundary {boundary}")
                    self.assertAlmostEqual(
                        left_rate[axis], right_rate[axis], delta=2e-3,
                        msg=f"analytic joint {axis} at {boundary}")


if __name__ == "__main__":
    unittest.main()
