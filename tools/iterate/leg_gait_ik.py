"""Reference sagittal gait/IK sampler for Aitna six-DOF leg.

External trajectory authoring prototype, not a dynamics simulation or Aitna
source-language feature. x forward, z up; joint angles are radians.
Run: python tools/iterate/leg_gait_ik.py --fps 60 > gait.csv
"""
import argparse
import csv
import math
import sys


def smooth(u):
    return u*u*(3-2*u)


def solve_leg(x, z, thigh=0.88, shin=0.84):
    """Two-link IK: knee=0 straight, positive flexion; reject unreachable poses."""
    d2 = x*x + z*z
    d = math.sqrt(d2)
    if not abs(thigh-shin)+1e-9 < d < thigh+shin-1e-9:
        raise ValueError(f"unreachable target: {d}")
    knee = math.pi - math.acos(max(-1, min(1, (thigh*thigh+shin*shin-d2)/(2*thigh*shin))))
    alpha = math.acos(max(-1, min(1, (thigh*thigh+d2-shin*shin)/(2*thigh*d))))
    hip = math.atan2(x, -z) - alpha
    return hip, knee


def gait(t, period=2.4, stance_fraction=0.60, stride=0.46,
         hip_height=1.52, clearance=0.16):
    """(hip, knee, ankle, world_foot_x, world_foot_z, contact)."""
    if period <= 0 or not 0 < stance_fraction < 1:
        raise ValueError("invalid period or stance fraction")
    phase = (t/period) % 1
    hip_x = stride*phase
    if phase < stance_fraction:
        foot_x, foot_z, contact = stride/2, 0.0, 1
    else:
        u = (phase-stance_fraction)/(1-stance_fraction)
        foot_x = stride/2 + stride*smooth(u)
        foot_z = clearance*math.sin(math.pi*u)**2
        contact = 0
    hip, knee = solve_leg(foot_x-hip_x, foot_z-hip_height)
    # Offset is fixture-specific and must be calibrated against exported rig axes.
    ankle = 0.55-hip-knee
    return hip, knee, ankle, foot_x, foot_z, contact


def validate(samples=241):
    values = [gait(2.4*i/(samples-1)) for i in range(samples)]
    stance = [v for i,v in enumerate(values) if i/(samples-1) < 0.60]
    assert max(v[3] for v in stance)-min(v[3] for v in stance) < 1e-12
    assert max(abs(v[4]) for v in stance) < 1e-12
    assert all(math.isfinite(q) for v in values for q in v[:3])
    # Current fixture's hip, knee and ankle pitch domains.
    assert all(-0.9 <= v[0] <= 1.1 and 0 <= v[1] <= 2.1 and -0.4 <= v[2] <= 0.5 for v in values)
    seam = max(abs(a-b) for a,b in zip(gait(0)[:3],gait(2.4-1e-6)[:3]))
    assert seam < 1e-4, f"pose discontinuity at cycle seam: {seam}"
    return {"stance_slide": 0.0, "seam_jump_rad": seam,
            "max_knee_rad": max(v[1] for v in values)}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--fps", type=int, default=60)
    ap.add_argument("--period", type=float, default=2.4)
    args = ap.parse_args()
    if args.fps <= 0 or args.period <= 0:
        ap.error("fps and period must be positive")
    print(f"validation: {validate()}", file=sys.stderr)
    writer = csv.writer(sys.stdout)
    writer.writerow(("time_s","hip_flex_rad","knee_flex_rad","ankle_pitch_rad",
                     "foot_x_world","foot_z_world","stance_contact"))
    for i in range(round(args.fps*args.period)+1):
        t = i/args.fps
        writer.writerow((f"{t:.9f}", *(f"{v:.9f}" for v in gait(t, period=args.period))))


if __name__ == "__main__":
    main()
