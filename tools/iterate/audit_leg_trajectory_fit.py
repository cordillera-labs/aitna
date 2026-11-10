"""Audit authored Fourier gait against analytical IK before accepting a render.

Run from repository root:
    python tools/iterate/audit_leg_trajectory_fit.py

This audits source equations, not GLB interpolation or Blender rig axes.
"""
import ast
import math
from pathlib import Path
import re

from leg_gait_ik import gait, forward_leg

FIXTURE = Path(__file__).resolve().parents[1] / "research/quality_fixtures/stacked_six_dof_leg.aitna"
PERIOD = 2.4  # Analytical IK reference period, checked against source declarations.
CHANNELS = {"hip_ik": 0, "knee_ik": 1, "ankle_ik": 2}
EXPECTED_TARGETS = {"hip_flex": "hip_ik", "knee_flex": "knee_ik",
                    "ankle_flex": "ankle_ik", "hip_abduct": "hip_abduction",
                    "hip_rotate": "hip_axial", "ankle_invert": "ankle_inversion"}
# These are the physical radian limits of the six declared hinge DOFs.
JOINT_BOUNDS = {"hip_ik": (-0.9, 1.1), "knee_ik": (0.0, 2.1),
                "ankle_ik": (-0.4, 0.5), "hip_abduction": (-0.5, 0.5),
                "hip_axial": (-0.5, 0.5), "ankle_inversion": (-0.25, 0.25)}
ALLOWED = {ast.Add: lambda a,b:a+b, ast.Sub: lambda a,b:a-b,
           ast.Mult: lambda a,b:a*b, ast.Div: lambda a,b:a/b}


def evaluate(node, t):
    """Evaluate only the arithmetic and trig subset used by authored trajectories."""
    if isinstance(node, ast.Expression):
        return evaluate(node.body, t)
    if isinstance(node, ast.Constant) and type(node.value) in (int, float):
        return float(node.value)
    if isinstance(node, ast.Name) and node.id == "t":
        return t
    if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
        return -evaluate(node.operand, t)
    if isinstance(node, ast.BinOp) and type(node.op) in ALLOWED:
        return ALLOWED[type(node.op)](evaluate(node.left,t),evaluate(node.right,t))
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and len(node.args)==1 and not node.keywords:
        if node.func.id in ("sin", "cos"):
            return getattr(math,node.func.id)(evaluate(node.args[0],t))
    raise ValueError(f"unsupported trajectory expression: {ast.dump(node)}")


def load_functions(source):
    functions = {}
    # Fail closed if an authored animation silently changes its playback
    # period or mode: the analytical reference is explicitly 2.4 seconds.
    # Validate the target as well as the function: swapping hip/knee drivers
    # previously passed because only the set of function names was checked.
    # Regex escapes must be single in raw strings: doubled escapes match literal backslashes.
    declarations = re.findall(r"^\s*animate\s+(\w+)\s+([^#\n]+)", source, re.M)
    seen = {}
    for target, body in declarations:
        if target not in EXPECTED_TARGETS:
            continue
        if target in seen:
            raise AssertionError(f"duplicate animation for {target}")
        seen[target] = body.strip()
    if set(seen) != set(EXPECTED_TARGETS):
        raise AssertionError(f"IK targets mismatch: {set(seen)}")
    for target, expected_name in EXPECTED_TARGETS.items():
        match = re.fullmatch(
            r"(once|loop|pingpong)\s+period:([^\s]+)\s+trajectory:(\w+)",
            seen[target])
        if not match:
            raise AssertionError(f"invalid trajectory declaration for {target}: {seen[target]}")
        mode, period_text, name = match.groups()
        if name != expected_name:
            raise AssertionError(f"{target} must use {expected_name}, not {name}")
        try:
            period = float(period_text)
        except ValueError as exc:
            raise AssertionError(f"invalid period for {target}: {period_text}") from exc
        if mode != "loop" or not math.isfinite(period) or period != PERIOD:
            raise AssertionError(f"{target} requires loop period {PERIOD}, got {mode} {period_text}")
    # Audit the *declared* physical bounds, not only a stale parallel table.
    # A fixture edit must not silently widen a hinge while the reference
    # checks continue validating the old interval.
    for target, function_name in EXPECTED_TARGETS.items():
        joint = re.findall(
            r"^\s*joint\s+" + target +
            r"\s*=\s*hinge\b[^\n]*?->\s*\w+:\s*angle\s+in\s+"
            r"([^\s]+)\.\.([^\s]+)\s+rest:([^\s]+)",
            source, re.M)
        if len(joint) != 1:
            raise AssertionError(f"missing or ambiguous physical hinge bounds: {target}")
        try:
            lo, hi, rest = map(float, joint[0])
        except ValueError as exc:
            raise AssertionError(f"invalid physical hinge bounds: {target}") from exc
        if not all(map(math.isfinite, (lo, hi, rest))) or lo >= hi or not lo <= rest <= hi:
            raise AssertionError(f"invalid hinge domain/rest: {target}")
        if (lo, hi) != JOINT_BOUNDS[function_name]:
            raise AssertionError(
                f"physical bounds drift for {target}: declared {(lo, hi)}, "
                f"audited {JOINT_BOUNDS[function_name]}")
    for name in JOINT_BOUNDS:
        matches = re.findall(r"^\s*fn\s+" + name + r"\(t:\s*Number\):\s*Number\s*=\s*(.+)$", source, re.M)
        if len(matches) != 1:
            raise AssertionError(f"expected exactly one {name} function, found {len(matches)}")
        functions[name] = ast.parse(matches[0], mode="eval")
    return functions



def validate_joint_bounds(functions, samples=2048):
    """Reject finite trajectories that leave their declared physical DOF bounds."""
    for name, tree in functions.items():
        lo, hi = JOINT_BOUNDS[name]
        for i in range(samples + 1):
            t = PERIOD * i / samples
            q = evaluate(tree, t)
            if not math.isfinite(q) or not lo <= q <= hi:
                raise AssertionError(f"{name} outside [{lo}, {hi}] at t={t}: {q}")


def validate_loop_seam(functions, samples=2048):
    """Check physical-coordinate position and velocity at a periodic seam."""
    h = PERIOD / samples
    for name, tree in functions.items():
        q0, q1 = evaluate(tree, 0.0), evaluate(tree, PERIOD)
        v0 = (evaluate(tree, h) - q0) / h
        v1 = (q1 - evaluate(tree, PERIOD - h)) / h
        if not all(math.isfinite(v) for v in (q0, q1, v0, v1)):
            raise AssertionError(f"nonfinite loop seam for {name}")
        if abs(q1 - q0) >= 1e-5:
            raise AssertionError(f"loop position seam for {name}")
        if abs(v1 - v0) >= 0.01:
            raise AssertionError(f"loop velocity seam for {name}")


def test_binding_rejections():
    """Mutation regressions for the actual authored fixture, not synthetic declarations."""
    source = FIXTURE.read_text()
    functions = load_functions(source)
    # A passing parser alone is not a valid positive control: if evaluation
    # breaks globally, every negative mutation would appear to be rejected.
    # Exercise all three real authored functions at interior and seam times.
    for name, tree in functions.items():
        for t in (0.0, PERIOD / 3, PERIOD * 0.6, PERIOD):
            value = evaluate(tree, t)
            if not math.isfinite(value):
                raise AssertionError(f"positive trajectory nonfinite: {name} at {t}")
    validate_joint_bounds(functions)
    validate_loop_seam(functions)
    mutations = {
        "swapped hip/knee": source.replace("trajectory:hip_ik", "trajectory:knee_ik", 1),
        "duplicate hip": source + "\nanimate hip_flex loop period:2.4 trajectory:hip_ik\n",
        "wrong period": source.replace("period:2.4 trajectory:hip_ik",
                                       "period:2.5 trajectory:hip_ik", 1),
        "nonfinite period": source.replace("period:2.4 trajectory:hip_ik",
                                          "period:nan trajectory:hip_ik", 1),
        "wrong mode": source.replace("loop period:2.4 trajectory:hip_ik",
                                     "once period:2.4 trajectory:hip_ik", 1),
        "conflicting ease": source.replace("trajectory:hip_ik",
                                          "ease:linear trajectory:hip_ik", 1),
        "trajectory over": source.replace("trajectory:hip_ik",
                                         "trajectory:hip_ik over:0..1", 1),
    }
    mutations["out of bounds hip"] = re.sub(
        r"^(\s*fn\s+hip_ik\(t:\s*Number\):\s*Number\s*=\s*).+$",
        lambda match: match.group(1) + "2.0", source, count=1, flags=re.M)
    mutations["widened hip DOF"] = source.replace(
        "angle in -0.9..1.1 rest:0", "angle in -1.2..1.1 rest:0", 1)
    mutations["narrowed hip DOF"] = source.replace(
        "angle in -0.9..1.1 rest:0", "angle in -0.3..1.1 rest:0", 1)
    mutations["duplicate hip function"] = source + "\nfn hip_ik(t: Number): Number = 0\n"
    mutations["missing knee function"] = re.sub(
        r"^\s*fn\s+knee_ik\(t:.*$", "", source, count=1, flags=re.M)
    # A syntactically valid binding must not conceal an invalid trajectory body.
    # These cases exercise the same restricted evaluator used for the IK audit.
    for label, replacement in {
        "nonfinite trajectory": "1e309",
        "undefined trajectory symbol": "unknown_time",
        "unsupported trajectory call": "tan(t)",
        "trajectory division by zero": "1 / (t - t)",
        "interior trajectory singularity": "1 / (t - 0.6)",
        # 0.6005859375 is halfway between two 2048-step export keys.
        "off-keyframe trajectory singularity": "1 / (t - 0.6005859375)",
    }.items():
        mutated = re.sub(
            r"^(\s*fn\s+hip_ik\(t:\s*Number\):\s*Number\s*=\s*).+$",
            lambda match: match.group(1) + replacement,
            source, count=1, flags=re.M)
        if mutated == source:
            raise AssertionError(f"mutation fixture did not match: {label}")
        mutations[label] = mutated
    seam_mutation = re.sub(
        r"^(\s*fn\s+hip_ik\(t:\s*Number\):\s*Number\s*=\s*)(.+)$",
        lambda match: match.group(1) + "(" + match.group(2) + ") + 0.1*t",
        source, count=1, flags=re.M)
    if seam_mutation == source:
        raise AssertionError("nonperiodic mutation did not match")
    mutations["nonperiodic trajectory"] = seam_mutation
    # Endpoint equality alone cannot establish a smooth periodic gait.
    # This perturbation is zero at both ends but has unequal endpoint
    # derivatives; the velocity-seam gate must reject it independently.
    velocity_seam_mutation = re.sub(
        r"^(\s*fn\s+hip_ik\(t:\s*Number\):\s*Number\s*=\s*)(.+)$",
        lambda match: match.group(1) + "(" + match.group(2) + ") + 0.1*t*(2.4-t)",
        source, count=1, flags=re.M)
    if velocity_seam_mutation == source:
        raise AssertionError("velocity seam mutation did not match")
    # This negative control must isolate the velocity gate. Verify it still
    # satisfies all physical bounds and the positional seam, rather than
    # passing merely because an unrelated guard rejects it.
    velocity_functions = load_functions(velocity_seam_mutation)
    validate_joint_bounds(velocity_functions)
    hip_tree = velocity_functions["hip_ik"]
    if abs(evaluate(hip_tree, PERIOD) - evaluate(hip_tree, 0.0)) >= 1e-5:
        raise AssertionError("velocity-only mutation also breaks the position seam")
    try:
        validate_loop_seam(velocity_functions)
    except AssertionError as exc:
        if "loop velocity seam" not in str(exc):
            raise AssertionError("velocity-only mutation rejected for wrong reason") from exc
    else:
        raise AssertionError("velocity-only mutation escaped velocity seam gate")
    mutations["velocity-only seam discontinuity"] = velocity_seam_mutation
    for label, mutated in mutations.items():
        if mutated == source:
            raise AssertionError(f"mutation fixture did not match: {label}")
        try:
            functions = load_functions(mutated)
            for tree in functions.values():
                # Check the entire export sampling window, not just three
                # probes: a singularity at t=0.6 was previously missed.
                for i in range(4097):
                    # Check both export-grid points and off-grid midpoints.
                    # A singularity between two keys must not evade validation.
                    t = PERIOD * i / 4096
                    value = evaluate(tree, t)
                    if not math.isfinite(value):
                        raise AssertionError(f"nonfinite trajectory in {label}")
            validate_joint_bounds(functions)
            validate_loop_seam(functions)
        except (AssertionError, ValueError, ZeroDivisionError, OverflowError, NameError):
            continue
        raise AssertionError(f"invalid binding accepted: {label}")
    return len(mutations)


def audit(samples=4096):
    if samples < 4096:
        raise ValueError("audit must include export-grid points and intervening half-step times (4096 intervals)")
    functions = load_functions(FIXTURE.read_text())
    validate_joint_bounds(functions, samples)
    validate_loop_seam(functions, samples)
    angular_error = {name:0.0 for name in CHANNELS}
    relative_foot_error = 0.0
    stance_foot_drift = 0.0
    seam_error = 0.0
    seam_velocity_error = 0.0
    max_joint_speed = {name: 0.0 for name in CHANNELS}
    # Audit all six authored channels, not just the three sagittal IK axes.
    # A constant abduction/axial/inversion channel can otherwise satisfy the
    # analytic FK fit while producing a visibly incomplete six-DOF gait.
    extrema = {name: [math.inf, -math.inf] for name in JOINT_BOUNDS}
    previous_actual = None
    previous_stance = None
    for i in range(samples+1):
        t = PERIOD*i/samples
        expected = gait(t)
        actual = {name:evaluate(tree,t) for name,tree in functions.items()}
        if not all(math.isfinite(v) for v in actual.values()):
            raise AssertionError(f"nonfinite authored trajectory at t={t}: {actual}")
        for name, value in actual.items():
            extrema[name][0] = min(extrema[name][0], value)
            extrema[name][1] = max(extrema[name][1], value)
        if previous_actual is not None:
            for name in CHANNELS:
                speed = abs(actual[name] - previous_actual[name]) * samples / PERIOD
                max_joint_speed[name] = max(max_joint_speed[name], speed)
        previous_actual = actual
        for name,idx in CHANNELS.items():
            angular_error[name] = max(angular_error[name],abs(actual[name]-expected[idx]))
        x,z = forward_leg(actual["hip_ik"],actual["knee_ik"])
        x_expected,z_expected = forward_leg(expected[0],expected[1])
        relative_foot_error = max(relative_foot_error,math.hypot(x-x_expected,z-z_expected))
        # Relative FK foot coordinates in the moving hip frame; compensate
        # for the prescribed hip translation to inspect world-space planting.
        if t < PERIOD*0.6:
            world_foot = (x + 0.46*(t/PERIOD),z + 1.52)
            if previous_stance is None:
                previous_stance = world_foot
            stance_foot_drift = max(stance_foot_drift,math.dist(world_foot,previous_stance))
        if i == samples:
            seam_error = max(abs(actual[name]-evaluate(tree,0.0)) for name,tree in functions.items())
    # Periodic position alone is insufficient for a smooth walking loop:
    # report the left/right endpoint velocity mismatch as an independent
    # numerical diagnostic (not yet an acceptance threshold).
    h = PERIOD / samples
    for name, tree in functions.items():
        v_start = (evaluate(tree, h) - evaluate(tree, 0.0)) / h
        v_end = (evaluate(tree, PERIOD) - evaluate(tree, PERIOD-h)) / h
        seam_velocity_error = max(seam_velocity_error, abs(v_start-v_end))
    excursions = {name: high-low for name, (low, high) in extrema.items()}
    for name, excursion in excursions.items():
        if not math.isfinite(excursion) or excursion <= 1e-4:
            raise AssertionError(f"authored six-DOF trajectory is constant: {name} excursion={excursion}")
    return {"samples":samples,"joint_excursion_rad":excursions,
            "max_joint_error_rad":angular_error,
            "max_joint_speed_rad_s":max_joint_speed,
            "loop_seam_velocity_error_rad_s":seam_velocity_error,
            "max_foot_error_m":relative_foot_error,
            "max_stance_drift_m":stance_foot_drift,
            "loop_seam_error_rad":seam_error}


if __name__ == "__main__":
    import json
    print(f"binding mutation regressions passed: {test_binding_rejections()}")
    print(json.dumps(audit(),indent=2,sort_keys=True))
