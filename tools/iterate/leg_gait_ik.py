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
    """Minimum-jerk C2 swing progression, zero endpoint velocity/acceleration."""
    return u*u*u*(10 + u*(-15 + 6*u))


def solve_leg(x, z, thigh=0.88, shin=0.84):
    """Two-link IK: knee=0 straight, positive flexion; reject unreachable poses."""
    if not all(math.isfinite(v) for v in (x, z, thigh, shin)):
        raise ValueError("IK target and segment lengths must be finite")
    if thigh <= 0 or shin <= 0:
        raise ValueError("IK segment lengths must be positive")
    d = math.hypot(x, z)
    d2 = d*d
    if not abs(thigh-shin)+1e-9 < d < thigh+shin-1e-9:
        raise ValueError(f"unreachable target: {d}")
    knee = math.pi - math.acos(max(-1, min(1, (thigh*thigh+shin*shin-d2)/(2*thigh*shin))))
    alpha = math.acos(max(-1, min(1, (thigh*thigh+d2-shin*shin)/(2*thigh*d))))
    hip = math.atan2(x, -z) - alpha
    return hip, knee


def _cycle_phase(t, period):
    """Return a stable cycle and phase at binary64-represented fold keys.

    A constructed terminal key such as 0.7 * 3 can divide by 0.7 to
    2.9999999999999996. Treating it as the *previous* swing phase makes
    q(t) disagree with the unwrapped root at the exact exported seam.
    Only snap within two ulps of the constructed boundary, not an
    arbitrary fraction of the period.
    """
    turns = t / period
    # Finite inputs can still overflow the quotient (e.g. 1e308 / 1e-308).
    # Fail with a controlled diagnostic rather than round(inf) raising an
    # OverflowError in the trajectory sampler.
    if not math.isfinite(turns):
        raise ValueError("gait time/period ratio is not representable")
    nearest = round(turns)
    if nearest >= 0:
        boundary = period * nearest
        tolerance = 2 * max(math.ulp(boundary), math.ulp(t))
        if abs(t - boundary) <= tolerance:
            return nearest, 0.0
    cycle = math.floor(turns)
    return cycle, turns - cycle


def gait(t, period=2.4, stance_fraction=0.60, stride=0.46,
         hip_height=1.52, clearance=0.16, thigh=0.88, shin=0.84):
    """(hip, knee, ankle, world_foot_x, world_foot_z, contact)."""
    if not all(math.isfinite(v) for v in (t, period, stance_fraction, stride, hip_height, clearance)):
        raise ValueError("gait parameters must be finite")
    if period <= 0 or not 0 < stance_fraction < 1 or stride <= 0 or clearance <= 0 or hip_height <= 0:
        raise ValueError("invalid gait period, stance fraction or geometry")
    _, phase = _cycle_phase(t, period)
    hip_x = stride*phase
    if phase < stance_fraction:
        foot_x, foot_z, contact = stride/2, 0.0, 1
    else:
        u = (phase-stance_fraction)/(1-stance_fraction)
        foot_x = stride/2 + stride*smooth(u)
        foot_z = clearance*math.sin(math.pi*u)**4
        contact = 0
    hip, knee = solve_leg(foot_x-hip_x, foot_z-hip_height, thigh=thigh, shin=shin)
    # Offset is fixture-specific and must be calibrated against exported rig axes.
    ankle = 0.55-hip-knee
    return hip, knee, ankle, foot_x, foot_z, contact




def traveling_gait(t, period=2.4, stride=0.46, **kwargs):
    """Export-ready traveling cycle: periodic joint pose, continuous world root.

    The authored gait's foot coordinates are cycle-local. Preserve its joint
    trajectories, but add cycle displacement to the world foot and emit an
    unwrapped root channel. The terminal key at t=period MUST carry root=stride,
    not zero; subsequent cycles continue advancing rather than teleporting.
    """
    if not math.isfinite(t) or t < 0 or not math.isfinite(period) or period <= 0:
        raise ValueError("traveling gait requires finite nonnegative time and positive period")
    if not math.isfinite(stride) or stride <= 0:
        raise ValueError("traveling gait requires a finite positive stride")
    q = gait(t, period=period, stride=stride, **kwargs)
    # The phase quotient may be finite while multiplying by the authored
    # stride overflows. Never emit nonfinite root/foot coordinates to a GLB.
    cycle, phase = _cycle_phase(t, period)
    # Use the same snapped fold classification for both world root and foot.
    # t / period can round just below an authored terminal fold (0.7 * 3),
    # while the pose and foot have already advanced to the next cycle.
    # At exact folds this also avoids an artificial root/foot discrepancy.
    root_x = math.fsum((cycle * stride, phase * stride))
    world_foot_x = q[3] + cycle * stride
    if not math.isfinite(root_x) or not math.isfinite(world_foot_x):
        raise ValueError("traveling gait root or foot displacement is not representable")
    return (*q[:3], world_foot_x, q[4], q[5], root_x)


def foot_kinematics(t, period=2.4, stance_fraction=0.60,
                    stride=0.46, clearance=0.16):
    """Analytic world-foot velocity and acceleration (m/s, m/s²).

    Differentiates the same C2 swing fields used by gait(), rather than
    finite-differencing a sampled GLB. At the periodic seam these are local
    stride derivatives; world position is intentionally translated by stride.
    """
    if not all(math.isfinite(v) for v in
               (t, period, stance_fraction, stride, clearance)):
        raise ValueError("foot kinematics parameters must be finite")
    if period <= 0 or not 0 < stance_fraction < 1 or stride <= 0 or clearance <= 0:
        raise ValueError("invalid foot kinematics parameters")
    # Use the same binary64 fold classification as gait() and traveling_gait().
    # Otherwise the analytic derivative can describe the previous swing
    # while the exported joint pose has already entered the next stance.
    _, phase = _cycle_phase(t, period)
    if phase < stance_fraction:
        return 0.0, 0.0, 0.0, 0.0
    duration = period * (1.0 - stance_fraction)
    u = (phase - stance_fraction) / (1.0 - stance_fraction)
    s, c = math.sin(math.pi * u), math.cos(math.pi * u)
    vx = stride * 30.0 * u*u * (1.0-u)**2 / duration
    ax = stride * 60.0 * u * (1.0-u) * (1.0-2.0*u) / duration**2
    vz = clearance * 4.0 * math.pi * s**3 * c / duration
    az = clearance * 4.0 * math.pi**2 * (3.0*s*s*c*c - s**4) / duration**2
    return vx, vz, ax, az



def joint_kinematics(t, period=2.4, stance_fraction=0.60, stride=0.46,
                     hip_height=1.52, clearance=0.16, thigh=0.88, shin=0.84):
    """Physical angular velocities of the three sagittal joints (rad/s).

    Differentiate the authored IK trajectory using the exact two-link FK
    Jacobian, rather than differentiating sampled animation keys. The hip
    translates at stride/period, so world-foot velocity must be expressed
    relative to that moving hip. This is a quality oracle, not a GLB driver.
    """
    hip, knee, _, _, _, _ = gait(
        t, period=period, stance_fraction=stance_fraction, stride=stride,
        hip_height=hip_height, clearance=clearance,
        thigh=thigh, shin=shin)
    foot_vx, foot_vz, _, _ = foot_kinematics(
        t, period=period, stance_fraction=stance_fraction,
        stride=stride, clearance=clearance)
    c1, c12 = math.cos(hip), math.cos(hip + knee)
    s1, s12 = math.sin(hip), math.sin(hip + knee)
    a = thigh*c1 + shin*c12
    b = shin*c12
    c = thigh*s1 + shin*s12
    d = shin*s12
    determinant = a*d - b*c
    if abs(determinant) < 1e-10:
        raise ValueError("singular gait Jacobian; cannot evaluate joint velocity")
    relative_vx = foot_vx - stride/period
    hip_rate = (d*relative_vx - b*foot_vz)/determinant
    knee_rate = (a*foot_vz - c*relative_vx)/determinant
    ankle_rate = -hip_rate - knee_rate
    rates = (hip_rate, knee_rate, ankle_rate)
    if not all(math.isfinite(v) for v in rates):
        raise ValueError("nonfinite gait joint velocity")
    return rates


def forward_leg(hip, knee, thigh=0.88, shin=0.84):
    """Independent sagittal FK oracle: hip at origin, x forward, z up."""
    return (thigh*math.sin(hip) + shin*math.sin(hip+knee),
            -thigh*math.cos(hip) - shin*math.cos(hip+knee))


def validate(samples=241, period=2.4):
    if samples < 3 or not math.isfinite(period) or period <= 0:
        raise ValueError("validation requires >=3 samples and a finite positive period")
    values = [gait(period*i/(samples-1), period=period) for i in range(samples)]
    stance = [v for i,v in enumerate(values) if i/(samples-1) < 0.60]
    assert max(v[3] for v in stance)-min(v[3] for v in stance) < 1e-12
    assert max(abs(v[4]) for v in stance) < 1e-12
    assert all(math.isfinite(q) for v in values for q in v[:3])
    # Current fixture's hip, knee and ankle pitch domains.
    assert all(-0.9 <= v[0] <= 1.1 and 0 <= v[1] <= 2.1 and -0.4 <= v[2] <= 0.5 for v in values)
    # Reconstruct the foot from joint coordinates independently of the IK solver.
    # World hip advances within each cycle, then resets at the periodic seam.
    # The final sample is t=period (phase zero), NOT the end of the prior
    # cycle. Using i/(samples-1) here falsely reports a full-stride FK error.
    fk_error = max(math.hypot(*(a-b for a,b in zip(
        forward_leg(v[0], v[1]),
        (v[3] - 0.46*((i/(samples-1)) % 1.0), v[4] - 1.52))))
        for i,v in enumerate(values))
    assert fk_error < 1e-9, f"IK/FK foot mismatch: {fk_error}"
    # Explicitly guard the duplicate phase-zero endpoint in periodic exports.
    assert abs(values[-1][0] - values[0][0]) < 1e-12
    assert abs(values[-1][1] - values[0][1]) < 1e-12
    # World-space positions advance by one stride per cycle. Compare local
    # coordinates after subtracting that translation; otherwise a physically
    # continuous planted-to-planted gait appears to teleport at the seam.
    end = gait(period * (1.0 - 1e-6), period=period)
    start = gait(0, period=period)
    relative_end_x = end[3] - 0.46
    assert abs(relative_end_x - start[3]) < 1e-7, (
        f"relative foot x discontinuity: {relative_end_x - start[3]}")
    assert abs(end[4] - start[4]) < 1e-7, "foot height discontinuity"
    # Check the planted foot stays fixed and the swing endpoint has zero
    # horizontal/vertical velocity (C1 at the cycle boundary).
    h = min(1e-5, period * 1e-5)
    before = gait(period - h, period=period)
    near = gait(period - 2*h, period=period)
    swing_velocity = math.hypot((before[3] - near[3])/h,
                                (before[4] - near[4])/h)
    assert swing_velocity < 1e-3, f"swing foot lands with velocity {swing_velocity}"
    # Compare the *relative* foot and joint pose across the wrapping boundary.
    seam = max(abs(a-b) for a,b in zip(gait(0, period=period)[:3],
                                       gait(period * (1.0 - 1e-6), period=period)[:3]))
    assert seam < 1e-4, f"pose discontinuity at cycle seam: {seam}"
    # C1 periodic joint continuity is a separate acceptance condition from
    # matching positions. A source gait can look closed at the seam while
    # causing an instantaneous angular-velocity impulse in the GLB.
    # Compare one-sided finite differences at the wrapped boundary.
    dt = period * 1e-5
    left_a = gait(period - 2*dt, period=period)[:3]
    left_b = gait(period - dt, period=period)[:3]
    right_a = gait(0, period=period)[:3]
    right_b = gait(dt, period=period)[:3]
    seam_velocity_error = max(abs((b-a)/dt - (d-c)/dt)
                              for a,b,c,d in zip(left_a,left_b,right_a,right_b))
    assert seam_velocity_error < 0.002, (
        f"joint velocity discontinuity at loop seam: {seam_velocity_error} rad/s")
    swing = [v[4] for i,v in enumerate(values)
             if i/(samples-1) > 0.60 and i < samples-1]
    assert swing and max(swing) > 0.15, "swing foot fails to clear the ground"
    # Analytic quality metrics expose excessive swing accelerations even when
    # contact, joint limits and IK/FK closure all pass.
    swing_kinematics = [foot_kinematics(period * (0.60 + 0.40 * i / 512),
                                       period=period) for i in range(513)]
    peak_swing_speed = max(math.hypot(v[0], v[1]) for v in swing_kinematics)
    peak_swing_acceleration = max(math.hypot(v[2], v[3]) for v in swing_kinematics)
    assert all(math.isfinite(v) for row in swing_kinematics for v in row)
    # Joint-space speed is the relevant animation sampling burden; a smooth
    # world-foot curve can still generate fast joint motion near extension.
    joint_rates = [joint_kinematics(period * i / 4096, period=period)
                   for i in range(4096)]
    peak_joint_rate = max(abs(rate) for rates in joint_rates for rate in rates)
    stance_slide = max(v[3] for v in stance) - min(v[3] for v in stance)
    # Independently audit two complete traveling cycles, including the exact
    # cycle boundary. The local gait resets its phase there; the exported
    # traveling root and world foot must not reset with it.
    traveling_fk_error = 0.0
    traveling_stance_x = []
    for i in range(2 * (samples - 1) + 1):
        t = 2 * period * i / (2 * (samples - 1))
        hip_q, knee_q, _, foot_x, foot_z, contact, root_x = traveling_gait(
            t, period=period)
        relative_x, relative_z = forward_leg(hip_q, knee_q)
        traveling_fk_error = max(
            traveling_fk_error,
            math.hypot(relative_x + root_x - foot_x,
                       relative_z + 1.52 - foot_z))
        if contact:
            traveling_stance_x.append((math.floor(t / period), foot_x))
    assert traveling_fk_error < 1e-9, (
        f"traveling two-cycle IK/FK mismatch: {traveling_fk_error}")
    for cycle in (0, 1):
        planted = [x for c, x in traveling_stance_x if c == cycle]
        assert planted and max(planted) - min(planted) < 1e-12, (
            f"traveling stance foot slides in cycle {cycle}")
    before_boundary = traveling_gait(period * (1 - 1e-6), period=period)
    at_boundary = traveling_gait(period, period=period)
    assert abs(before_boundary[3] - at_boundary[3]) < 1e-6, (
        "traveling foot teleports at cycle boundary")
    assert abs(at_boundary[6] - 0.46) < 1e-12, (
        "traveling root fails to advance one stride at cycle boundary")
    return {"stance_slide": stance_slide, "seam_jump_rad": seam,
            "seam_velocity_jump_rad_per_s": seam_velocity_error,
            "max_fk_error_m": fk_error, "traveling_fk_error_m": traveling_fk_error, "swing_clearance_m": max(swing),
            "max_knee_rad": max(v[1] for v in values),
            "landing_speed_m_per_s": swing_velocity,
            "peak_swing_speed_m_per_s": peak_swing_speed,
            "peak_swing_acceleration_m_per_s2": peak_swing_acceleration,
            "peak_joint_rate_rad_per_s": peak_joint_rate}



def validate_period_invariance(periods=(1.2, 2.4, 4.8), samples=241):
    """Equal gait phase must produce equal physical coordinates at any period.

    This tests analytic IK, not the exported GLB's off-keyframe interpolation.
    """
    if samples < 3 or not periods or any(not math.isfinite(p) or p <= 0 for p in periods):
        raise ValueError("periods must be finite and positive; samples >= 3")
    reference = [gait(periods[0]*i/(samples-1), period=periods[0])
                 for i in range(samples)]
    max_error = 0.0
    for period in periods:
        validate(samples=samples, period=period)
        for i, expected in enumerate(reference):
            actual = gait(period*i/(samples-1), period=period)
            max_error = max(max_error, *(abs(a-b) for a, b in
                                         zip(actual[:5], expected[:5])))
            assert actual[5] == expected[5], "contact changed with period"
    assert max_error < 1e-12, f"period-dependent gait pose: {max_error}"
    return {"periods_s": list(periods), "max_pose_difference": max_error}


def sample_times(period, fps):
    """Frame-grid samples with an exact terminal key, never beyond duration.

    Exporting a partial final frame at period is preferable to silently
    evaluating the next frame past the authored animation window.
    """
    if not math.isfinite(period) or period <= 0 or not isinstance(fps, int) or fps <= 0:
        raise ValueError("sampling requires a finite positive period and integer fps")
    # Compare exact binary64 ratios rather than rounding period*fps.
    # An absolute 1e-12 tolerance previously discarded a legitimate final
    # partial frame (and its preceding grid key) for sub-nanosecond clips.
    numerator, denominator = period.as_integer_ratio()
    whole_frames = (numerator * fps) // denominator
    # Reject impractically large requests before allocating a huge list.
    if whole_frames > 10_000_000:
        raise ValueError("sampling exceeds ten million frames")
    times = [i / fps for i in range(whole_frames + 1)]
    # Even a clip shorter than one frame needs two distinct keys: time zero
    # and the authored endpoint. Keep the partial interval for interpolation
    # and off-keyframe error audits rather than returning a single key.
    # A frame-grid point can round to the same float as the terminal time;
    # do not duplicate it, but always retain the exact authored endpoint.
    if times[-1] < period:
        times.append(period)
    else:
        times[-1] = period
    # Extremely short positive clips may have an endpoint that rounds to
    # zero at the requested sampling precision; never emit duplicate keys.
    if len(times) < 2 or not times[1] > times[0]:
        raise ValueError("animation duration is too short for distinct keys")
    return times




def traveling_sample_times(period, fps, cycles):
    """Frame-grid keys plus exact cycle seams for an unwrapped traveling clip."""
    if not isinstance(cycles, int) or cycles < 2:
        raise ValueError("traveling sampling requires at least two cycles")
    if not math.isfinite(period) or period <= 0:
        raise ValueError("traveling sampling requires finite positive period")
    duration = period * cycles
    if not math.isfinite(duration):
        raise ValueError("traveling sampling duration must be finite")
    # The frame-grid budget alone does not bound seam allocation: a tiny
    # period and enormous cycle count can otherwise exhaust the runner.
    # Reject before constructing either list, including folds that collapse
    # to the same binary64 timestamp at very large absolute times.
    if cycles > 10_000_000:
        raise ValueError("traveling sampling exceeds ten million cycle seams")
    seams = [period * i for i in range(1, cycles)]
    if any(not (0.0 < seam < duration) for seam in seams):
        raise ValueError("traveling sampling has an unrepresentable cycle seam")
    if any(not b > a for a, b in zip(seams, seams[1:])):
        raise ValueError("traveling sampling has collapsed cycle seams")
    # A frame-grid key can round to one or two ULPs beside a constructed
    # fold (e.g. period * cycle). Keeping both produces an almost-zero GLB
    # interpolation interval, even though the two samples represent the
    # same authored cycle boundary. Prefer the exact authored fold.
    grid = sample_times(duration, fps)
    # Both sequences are ordered. Merge once instead of filtering the entire
    # frame grid for every seam (quadratic in long multi-cycle exports).
    # A grid key within two ULPs of an authored seam is replaced by that
    # seam, even when rounding puts it on either side of the boundary.
    times = []
    seam_index = 0
    for t in grid:
        while seam_index < len(seams) and seams[seam_index] < t:
            seam = seams[seam_index]
            if t - seam <= 2 * math.ulp(seam):
                break
            times.append(seam)
            seam_index += 1
        nearby = False
        for candidate in (seam_index - 1, seam_index):
            if 0 <= candidate < len(seams):
                seam = seams[candidate]
                if abs(t - seam) <= 2 * math.ulp(seam):
                    nearby = True
                    break
        if not nearby:
            times.append(t)
    times.extend(seams[seam_index:])
    times = sorted(set(times))
    if any(not right > left for left, right in zip(times, times[1:])):
        raise ValueError("traveling GLB timeline has duplicate or reversed keys")
    return times


def audit_traveling_glb_interpolation(period=2.4, fps=60, cycles=2,
                                      probes_per_interval=4):
    """Independent off-keyframe LINEAR GLB-style traveling-leg error budget.

    Interpolate the actual export coordinates (joint angles and unwrapped
    root translation), reconstruct the foot by FK, and compare against
    continuous analytic IK at interior times, including cycle boundaries.
    This is an authoring oracle, NOT evidence that a GLB was exported.
    """
    if not isinstance(cycles, int) or cycles < 2:
        raise ValueError("traveling interpolation audit requires >=2 cycles")
    if not isinstance(probes_per_interval, int) or probes_per_interval < 1:
        raise ValueError("probes_per_interval must be positive")
    duration = period * cycles
    if not math.isfinite(duration):
        raise ValueError("traveling animation duration must be finite")
    # Exact seams prevent LINEAR interpolation across phase resets when
    # period*fps is nonintegral. The Rust exporter must follow this law too.
    times = traveling_sample_times(period, fps, cycles)
    max_foot_error = max_root_error = max_stance_slip = 0.0
    worst_foot_time = 0.0
    stance_probes = 0
    for left, right in zip(times, times[1:]):
        if not right > left:
            raise ValueError("traveling GLB key times must increase")
        a = traveling_gait(left, period=period)
        b = traveling_gait(right, period=period)
        for j in range(1, probes_per_interval + 1):
            u = j / (probes_per_interval + 1)
            t = left + (right - left) * u
            q_hip = a[0] + (b[0] - a[0]) * u
            q_knee = a[1] + (b[1] - a[1]) * u
            root = a[6] + (b[6] - a[6]) * u
            x, z = forward_leg(q_hip, q_knee)
            x += root
            z += 1.52
            expected = traveling_gait(t, period=period)
            foot_error = math.hypot(x - expected[3], z - expected[4])
            if foot_error > max_foot_error:
                max_foot_error, worst_foot_time = foot_error, t
            max_root_error = max(max_root_error, abs(root - expected[6]))
            if expected[5]:
                stance_probes += 1
                max_stance_slip = max(max_stance_slip, foot_error)
    if not stance_probes:
        raise ValueError("traveling GLB audit evaluated no stance probes")
    return {"cycles": cycles, "fps": fps, "period_s": period,
            "max_off_keyframe_foot_error_m": max_foot_error,
            "max_off_keyframe_root_error_m": max_root_error,
            "max_stance_foot_error_m": max_stance_slip,
            "stance_probes": stance_probes,
            "worst_foot_time_s": worst_foot_time}


def audit_linear_sampling(period=2.4, fps=60, probes_per_interval=4):
    """Compare actual analytic IK q(t) against GLB-style linear coordinate keys.

    This is an independent authoring-side error budget; it does not prove
    the Rust exporter emits these keys or Blender decodes them faithfully.
    """
    if not isinstance(probes_per_interval, int) or probes_per_interval < 1:
        raise ValueError("probes_per_interval must be a positive integer")
    times = sample_times(period, fps)
    if len(times) < 2:
        raise ValueError("animation must contain at least two distinct keys")
    max_errors = [0.0, 0.0, 0.0]
    worst_times = [0.0, 0.0, 0.0]
    for left, right in zip(times, times[1:]):
        if not right > left:
            raise ValueError("non-increasing animation sample timestamps")
        q0, q1 = gait(left, period=period)[:3], gait(right, period=period)[:3]
        for j in range(1, probes_per_interval + 1):
            u = j / (probes_per_interval + 1)
            t = left + (right - left) * u
            expected = gait(t, period=period)[:3]
            for k in range(3):
                interpolated = q0[k] + (q1[k] - q0[k]) * u
                error = abs(expected[k] - interpolated)
                if error > max_errors[k]:
                    max_errors[k], worst_times[k] = error, t
    return {"fps": fps, "period_s": period, "key_count": len(times),
            "max_joint_error_rad": dict(zip(("hip", "knee", "ankle"), max_errors)),
            "worst_time_s": dict(zip(("hip", "knee", "ankle"), worst_times))}



def audit_interpolated_stance_slip(period=2.4, fps=60, probes_per_interval=8,
                                   stance_fraction=0.60, stride=0.46,
                                   thigh=0.88, shin=0.84, hip_height=1.52):
    """Measure planted-foot sliding after GLB-style LINEAR joint interpolation.

    Unlike the exact analytic IK stance invariant, this reconstructs world
    foot position from interpolated hip/knee keys. The moving root follows
    the authored stride/period. It is an independent authoring-side sampling
    diagnostic, NOT evidence that Blender decoded the exported GLB.
    """
    if not isinstance(probes_per_interval, int) or probes_per_interval < 1:
        raise ValueError("stance probes must be a positive integer")
    if not 0 < stance_fraction < 1 or not math.isfinite(stance_fraction):
        raise ValueError("stance fraction must lie strictly between zero and one")
    if not math.isfinite(hip_height) or hip_height <= 0:
        raise ValueError("hip height must be finite and positive")
    times = sample_times(period, fps)
    max_slip = 0.0
    worst_time = 0.0
    stance_probes = 0
    # The source resets its local root and joint coordinates at t=period.
    # A LINEAR GLB clip cannot interpolate that discontinuity faithfully.
    # Report seam contamination separately rather than mistaking it for
    # ordinary between-key IK interpolation error.
    max_seam_slip = 0.0
    max_interior_slip = 0.0
    seam_probe_count = 0
    for left, right in zip(times, times[1:]):
        if not right > left:
            raise ValueError("non-increasing animation sample timestamps")
        q0 = gait(left, period=period, stance_fraction=stance_fraction,
                  stride=stride, hip_height=hip_height, thigh=thigh, shin=shin)[:2]
        q1 = gait(right, period=period, stance_fraction=stance_fraction,
                  stride=stride, hip_height=hip_height, thigh=thigh, shin=shin)[:2]
        for j in range(probes_per_interval + 1):
            u = j / (probes_per_interval + 1)
            t = left + (right - left) * u
            phase = (t / period) % 1.0
            if phase >= stance_fraction:
                continue
            hip = q0[0] + (q1[0] - q0[0]) * u
            knee = q0[1] + (q1[1] - q0[1]) * u
            foot_x, foot_z = forward_leg(hip, knee, thigh=thigh, shin=shin)
            # The analytic planted foot is at stride/2, ground z=0.
            foot_x += stride * phase
            foot_z += hip_height
            slip = math.hypot(foot_x - stride/2, foot_z)
            stance_probes += 1
            # Only the terminal interval ends at the wrapped phase-zero key.
            # This is a real exported interpolation defect, not a reason to
            # discard the interval from the acceptance metric.
            if right == period:
                seam_probe_count += 1
                max_seam_slip = max(max_seam_slip, slip)
            else:
                max_interior_slip = max(max_interior_slip, slip)
            if slip > max_slip:
                max_slip, worst_time = slip, t
    # A seam in the final swing interval has no stance probes at all. Report
    # the wrapped root discontinuity independently; a zero stance-slip
    # measurement must not be interpreted as a continuous GLB root channel.
    # Quantify the entire terminal interval, including swing where the
    # planted-foot-only metric has no probes. Interpolate BOTH the wrapped
    # root channel and joint channels, then compare against the analytic
    # local-cycle foot. This measures the actual GLB-style seam distortion
    # rather than reporting the nominal stride as if it were an error sample.
    terminal_left, terminal_right = times[-2:]
    terminal_q0 = gait(terminal_left, period=period,
                       stance_fraction=stance_fraction, stride=stride,
                       hip_height=hip_height, thigh=thigh, shin=shin)[:2]
    terminal_q1 = gait(terminal_right, period=period,
                       stance_fraction=stance_fraction, stride=stride,
                       hip_height=hip_height, thigh=thigh, shin=shin)[:2]
    terminal_phase0 = (terminal_left / period) % 1.0
    terminal_max_foot_error_m = 0.0
    terminal_worst_time_s = terminal_left
    for j in range(1, probes_per_interval + 1):
        u = j / (probes_per_interval + 1)
        t = terminal_left + (terminal_right - terminal_left) * u
        phase = (t / period) % 1.0
        q = tuple(a + (b-a)*u for a, b in zip(terminal_q0, terminal_q1))
        x, z = forward_leg(*q, thigh=thigh, shin=shin)
        interpolated_root_x = stride * terminal_phase0 * (1.0-u)
        actual_x, actual_z = x + interpolated_root_x, z + hip_height
        expected = gait(t, period=period, stance_fraction=stance_fraction,
                        stride=stride, hip_height=hip_height,
                        thigh=thigh, shin=shin)
        error = math.hypot(actual_x - expected[3], actual_z - expected[4])
        if error > terminal_max_foot_error_m:
            terminal_max_foot_error_m, terminal_worst_time_s = error, t
    terminal_root_jump_m = stride
    last_key = times[-2]
    terminal_joint_key_jump_rad = max(
        abs(a - b) for a, b in zip(
            gait(last_key, period=period, stance_fraction=stance_fraction,
                 stride=stride, hip_height=hip_height, thigh=thigh, shin=shin)[:2],
            gait(period, period=period, stance_fraction=stance_fraction,
                 stride=stride, hip_height=hip_height, thigh=thigh, shin=shin)[:2]))
    if stance_probes == 0:
        raise ValueError("no planted-foot samples evaluated")
    return {"fps": fps, "period_s": period, "stance_probes": stance_probes,
            "max_interpolated_stance_slip_m": max_slip,
            "max_interior_stance_slip_m": max_interior_slip,
            "max_terminal_seam_slip_m": max_seam_slip,
            "terminal_seam_probes": seam_probe_count,
            "terminal_root_reset_m": terminal_root_jump_m,
            "terminal_max_foot_error_m": terminal_max_foot_error_m,
            "terminal_worst_time_s": terminal_worst_time_s,
            "terminal_joint_key_delta_rad": terminal_joint_key_jump_rad,
            "worst_time_s": worst_time}



def audit_unwrapped_root_seam(period=2.4, fps=60, probes_per_interval=8,
                              stance_fraction=0.60, stride=0.46,
                              thigh=0.88, shin=0.84, hip_height=1.52):
    """Compare wrapped versus continuous root translation at the final GLB key.

    The gait is a *traveling* cycle: its joint angles repeat, but its world
    root must advance by a stride. A GLB LINEAR root channel with a wrapped
    terminal key interpolates backwards across the final interval. This
    diagnostic holds the same authored IK joint keys and tests both root
    policies against the physically unwrapped source foot. It does not
    modify the source gait or pretend the GLB exporter already uses this.
    """
    if not isinstance(probes_per_interval, int) or probes_per_interval < 1:
        raise ValueError("seam probes must be a positive integer")
    if not math.isfinite(stride) or stride <= 0:
        raise ValueError("stride must be finite and positive")
    if not math.isfinite(stance_fraction) or not 0 < stance_fraction < 1:
        raise ValueError("stance fraction must lie strictly between zero and one")
    if not math.isfinite(hip_height) or hip_height <= 0:
        raise ValueError("hip height must be finite and positive")
    times = sample_times(period, fps)
    left, right = times[-2:]
    def joint(t):
        return gait(t, period=period, stance_fraction=stance_fraction,
                    stride=stride, thigh=thigh, shin=shin,
                    hip_height=hip_height)[:2]
    q0, q1 = joint(left), joint(right)
    max_wrapped = max_unwrapped = 0.0
    for j in range(1, probes_per_interval + 1):
        u = j / (probes_per_interval + 1)
        t = left + (right-left)*u
        hip, knee = (a + (b-a)*u for a, b in zip(q0, q1))
        x, z = forward_leg(hip, knee, thigh=thigh, shin=shin)
        # Source foot is expressed in the continuous world frame, with the
        # cycle index added before comparing to a root-motion GLB channel.
        expected = gait(t, period=period, stance_fraction=stance_fraction,
                        stride=stride, thigh=thigh, shin=shin,
                        hip_height=hip_height)
        expected_x = expected[3] + stride * math.floor(t/period)
        wrapped_root = stride * ((left/period) % 1.0) * (1-u)
        continuous_root = stride * t/period
        max_wrapped = max(max_wrapped, math.hypot(
            x + wrapped_root - expected_x, z + hip_height - expected[4]))
        max_unwrapped = max(max_unwrapped, math.hypot(
            x + continuous_root - expected_x, z + hip_height - expected[4]))
    return {"fps": fps, "period_s": period,
            "wrapped_terminal_foot_error_m": max_wrapped,
            "unwrapped_terminal_foot_error_m": max_unwrapped,
            "root_endpoint_wrapped_m": 0.0,
            "root_endpoint_unwrapped_m": stride,
            "probes": probes_per_interval}


def recommend_sampling_fps(period=2.4, max_error_rad=0.001,
                           initial_fps=15, max_fps=960, probes_per_interval=8):
    """Find a frame rate meeting the analytic off-keyframe angular error budget.

    The result is a source-side recommendation, not proof of decoded GLB
    fidelity. Double the sampling rate until all three IK coordinates meet
    the requested tolerance. Never silently accept an inadequate max_fps.
    """
    if not math.isfinite(max_error_rad) or max_error_rad <= 0:
        raise ValueError("angular error budget must be finite and positive")
    if not isinstance(initial_fps, int) or not isinstance(max_fps, int) or (
            initial_fps <= 0 or max_fps < initial_fps):
        raise ValueError("invalid sampling rate bounds")
    fps = initial_fps
    while True:
        audit = audit_linear_sampling(period, fps, probes_per_interval)
        worst = max(audit["max_joint_error_rad"].values())
        if worst <= max_error_rad:
            return {"recommended_fps": fps, "max_error_rad": worst,
                    "budget_rad": max_error_rad, "audit": audit}
        if fps == max_fps:
            raise ValueError(
                f"angular sampling budget not met at {max_fps} fps: "
                f"{worst:.9g} > {max_error_rad:.9g} rad")
        fps = min(max_fps, fps * 2)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--fps", type=int, default=60)
    ap.add_argument("--period", type=float, default=2.4)
    ap.add_argument("--traveling-root", action="store_true",
                    help="emit continuous root_x_m and unwrapped world foot positions")
    ap.add_argument("--cycles", type=int, default=1,
                    help="number of complete gait cycles to export (default: 1)")
    ap.add_argument("--max-stance-slip-m", type=float, default=None,
                    help="fail when GLB-style interpolated stance drift exceeds this distance")
    ap.add_argument("--max-angular-error-rad", type=float, default=None,
                    help="fail if analytic off-keyframe IK error exceeds this budget")
    args = ap.parse_args()
    if args.fps <= 0 or not math.isfinite(args.period) or args.period <= 0:
        ap.error("fps and period must be finite and positive")
    if args.cycles <= 0:
        ap.error("cycles must be a positive integer")
    duration = args.period * args.cycles
    if not math.isfinite(duration):
        ap.error("total duration must be finite")
    print(f"validation: {validate(period=args.period)}", file=sys.stderr)
    print(f"period invariance: {validate_period_invariance()}", file=sys.stderr)
    traveling_audit = audit_traveling_glb_interpolation(
        period=args.period, fps=args.fps, cycles=max(2, args.cycles))
    print(f"two-cycle traveling GLB interpolation oracle: {traveling_audit}", file=sys.stderr)
    print(f"analytic off-keyframe interpolation audit: {audit_linear_sampling(period=args.period, fps=args.fps)}", file=sys.stderr)
    # A traveling GLB has an unwrapped root and exact cycle-fold keys.
    # The legacy single-cycle audit intentionally models a wrapped root and
    # therefore reports a false seam failure for a valid traveling export.
    slip_audit = (traveling_audit if args.traveling_root else
                  audit_interpolated_stance_slip(period=args.period, fps=args.fps))
    slip_metric = ("max_stance_foot_error_m" if args.traveling_root
                   else "max_interpolated_stance_slip_m")
    print(f"interpolated planted-foot slip: {slip_audit}", file=sys.stderr)
    if args.max_stance_slip_m is not None:
        if not math.isfinite(args.max_stance_slip_m) or args.max_stance_slip_m <= 0:
            ap.error("stance slip budget must be finite and positive")
        if slip_audit[slip_metric] > args.max_stance_slip_m:
            ap.error(f"interpolated stance slip {slip_audit[slip_metric]:.9g} m exceeds "
                     f"budget {args.max_stance_slip_m:.9g} m")
    if args.max_angular_error_rad is not None:
        if not math.isfinite(args.max_angular_error_rad) or args.max_angular_error_rad <= 0:
            ap.error("angular error budget must be finite and positive")
        audit = audit_linear_sampling(period=args.period, fps=args.fps)
        worst = max(audit["max_joint_error_rad"].values())
        if worst > args.max_angular_error_rad:
            ap.error(f"analytic interpolation error {worst:.9g} rad exceeds "
                     f"budget {args.max_angular_error_rad:.9g} rad")
    writer = csv.writer(sys.stdout)
    columns = ("time_s","hip_flex_rad","knee_flex_rad","ankle_pitch_rad",
               "foot_x_world","foot_z_world","stance_contact")
    writer.writerow(columns + (("root_x_m",) if args.traveling_root else ()))
    # All multi-cycle clips require explicit keys at every period fold,
    # including in-place animation without a traveling root. A frame grid
    # alone misses folds when period*fps is nonintegral, causing LINEAR
    # interpolation to bridge a gait phase reset.
    times = (traveling_sample_times(args.period, args.fps, args.cycles)
             if args.cycles >= 2
             else sample_times(duration, args.fps))
    for t in times:
        # Preserve binary64 coordinates and timestamps for downstream fitting.
        # Nine decimal places quantize short clips and high-rate exports.
        values = (traveling_gait(t, period=args.period) if args.traveling_root
                  else gait(t, period=args.period))
        writer.writerow((format(t, ".17g"), *(format(v, ".17g") for v in values)))


if __name__ == "__main__":
    main()
