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


if __name__ == "__main__":
    unittest.main()
