"""Pure rig pose math — the runtime animation contract's evaluation core.

`agent-plans/2026-06-30-animation-carry-unification.md` fixes the canonical realtime animation
representation as scene-graph node-TRS; this module IS the semantics of that
representation: given the canonical IR's joint tree (aitna/ir.py `JointNode`s,
or the evaluator's joint dicts — both accepted) and per-joint DOF values, it
computes every joint's and part's WORLD matrix. The Blender realizer keyframes
exactly these poses (realize.assemble_rig / render.keyframe_joint consume this
module); a web/three.js runtime ports these functions and is validated against
the golden vectors `test_rigmath` emits. If a backend disagrees with rigmath,
the backend is wrong.

Frame laws (single source — previously implicit in bpy/mathutils calls):

- hinge  — local = T(pivot) · R(axis, dof)
- slide  — local = T(pivot + axis·dof)
- travel — local = T(P(t)) · R(track_z_y(T'(t))), where (P, T') is
           `pathmath.sample_polyline(curve.sample_pieces(path_pieces), dof)` —
           the joint carries its EXACT curve and this module samples it by the
           CANONICAL law (spec §3.7.1), the same parameterization
           `@ t` samples — and `track_z_y` seats +Z along the tangent with a
           +Y-up-ish roll (Blender `to_track_quat("Z","Y")` parity; validated
           by the in-Blender fuzz in bpy/test_rig_parity.py). NOTE: this roll
           is heuristic, not parallel transport — keep travel-path tangents
           away from ±Z (the conveyor vertical-riser lesson).

Composition (Blender parenting parity):

- world(j) = world(parent) · T(-pivot_parent) · local(j)   (root: local(j));
  a TRAVEL parent uses the identity parent-inverse instead of T(-pivot):
  world(j) = world(travel_parent) · local(j) — travel has no T(pivot)-shaped
  rest, and its children must ride the curve frame exactly like its meshes
  (the gantry-rider law: a jointed arm on a travelling carriage stays rigid).
- a part owned by hinge/slide j: world(part) = world(j) · T(-pivot_j)
- a part owned by travel j:      world(part) = world(j)    (followers seat
  ABSOLUTELY on the curve frame; identity parent-inverse)
- unowned part: identity (meshes bake their transform into vertices).

Quaternions are (w, x, y, z), matrices are geo.Mat4. Pure Python, no bpy.
"""
from __future__ import annotations

import math
from . import fmath
from typing import Dict, List, Optional, Tuple

from . import pathmath
from .bpy import curve as _curve
from .bpy.geo import Mat4

Quat = Tuple[float, float, float, float]
Vec = Tuple[float, ...]                    # (x, y, z)


# --------------------------------------------------------------------------- #
#  quaternions                                                                 #
# --------------------------------------------------------------------------- #
def quat_axis_angle(axis: Vec, angle: float) -> Quat:
    x, y, z = axis
    n = math.sqrt(x * x + y * y + z * z)
    if n < 1e-12:
        return (1.0, 0.0, 0.0, 0.0)
    s = fmath.sin(angle / 2.0) / n
    return (fmath.cos(angle / 2.0), x * s, y * s, z * s)


def quat_mul(a: Quat, b: Quat) -> Quat:
    aw, ax, ay, az = a
    bw, bx, by, bz = b
    return (aw * bw - ax * bx - ay * by - az * bz,
            aw * bx + ax * bw + ay * bz - az * by,
            aw * by + ay * bw + az * bx - ax * bz,
            aw * bz + az * bw + ax * by - ay * bx)


def quat_to_mat4(q: Quat) -> Mat4:
    w, x, y, z = q
    n = math.sqrt(w * w + x * x + y * y + z * z) or 1.0
    w, x, y, z = w / n, x / n, y / n, z / n
    return Mat4([
        1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y), 0,
        2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x), 0,
        2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y), 0,
        0, 0, 0, 1,
    ])


def track_z_y(vec: Vec) -> Quat:
    """The travel frame law: the rotation that points local +Z along `vec`,
    rolling so local +Y faces world +Z-ish. This is Blender's
    `Vector(vec).to_track_quat("Z","Y")` algorithm (vec_to_quat, axis=Z, up=Y —
    ported verbatim from math_rotation.c at f64), which rigmath now OWNS: the
    realizer consumes this function, so backends agree by construction.

    Parity note (documented, fuzz-tested in bpy/test_rig_parity.py): outside a
    razor cone around ±Z (|x|+|y| ≳ 1e-3·|v|) this matches mathutils to ~1e-6.
    INSIDE that cone Blender's float32 branch selection is implementation-
    defined and its result stops tracking `vec` exactly (the tilt doubles);
    this f64 port stays deterministic and keeps +Z exactly on `vec` there —
    strictly better behavior, and travel paths with near-vertical tangents are
    advised against regardless (roll is heuristic, not parallel transport)."""
    vx, vy, vz = vec
    ln = math.sqrt(vx * vx + vy * vy + vz * vz)
    if ln < 1e-12:
        return (1.0, 0.0, 0.0, 0.0)
    # mathutils negates the input; vec_to_quat's positive-Z branch negates
    # again — net: tvec = vec.
    tx, ty, tz = vx, vy, vz
    # first rotation: take +Z to tvec about Z × tvec (degenerate cone → X axis)
    nx, ny = -ty, tx
    if abs(tx) + abs(ty) < 1e-4:
        nx, ny = 1.0, 0.0
    co = max(-1.0, min(1.0, tz / ln))
    q = quat_axis_angle((nx, ny, 0.0), fmath.acos(co))
    # up correction (axis=Z, up=Y): roll about tvec by -atan2(-fpx, -fpy)/2,
    # fp = the rotated Z basis (Blender mat[2] column).
    m = quat_to_mat4(q).m
    fp0, fp1 = m[2], m[6]              # rotated-Z basis x,y (column 2)
    angle = -0.5 * fmath.atan2(-fp0, -fp1)
    si = fmath.sin(angle) / ln
    q2 = (fmath.cos(angle), tx * si, ty * si, tz * si)
    return quat_mul(q2, q)


# --------------------------------------------------------------------------- #
#  joint locals + world composition                                            #
# --------------------------------------------------------------------------- #
def _get(j, key, default=None):
    if isinstance(j, dict):
        return j.get(key, default)
    return getattr(j, key, default)


def _jname(j) -> str:
    return str(_get(j, "name") or _get(j, "id"))


def _rest(j) -> float:
    v = _get(j, "dof_value", None)
    if v is None:
        v = _get(j, "rest", 0.0)
    return float(v or 0.0)


def joint_local(j, dof: float) -> Mat4:
    """The joint node's LOCAL matrix at DOF value `dof` (the frame law)."""
    kind = _get(j, "kind")
    pivot = tuple(float(c) for c in _get(j, "pivot", (0, 0, 0)))
    axis = tuple(float(c) for c in _get(j, "axis", (0, 0, 1)))
    n = math.sqrt(sum(c * c for c in axis))
    axis = tuple(c / n for c in axis) if n > 1e-9 else (0.0, 0.0, 1.0)
    if kind == "slide":
        return Mat4.translate(tuple(p + a * dof for p, a in zip(pivot, axis)))
    if kind == "travel":
        # the joint carries the EXACT curve (`path_pieces`, wire 3.0); the pose
        # rides the CANONICAL polyline of spec §3.7.1, so every port — this
        # module, the Rust twin, the browser — walks the same points.
        pcs = _get(j, "path_pieces")
        s = pathmath.sample_polyline(_curve.sample_pieces(pcs) if pcs else [], dof)
        if s is None:
            return Mat4()
        pt, tang = s
        return Mat4.translate(pt) @ quat_to_mat4(track_z_y(tang))
    # hinge
    return Mat4.translate(pivot) @ quat_to_mat4(quat_axis_angle(axis, dof))


def joint_worlds(joints: List, dofs: Optional[Dict[str, float]] = None) -> Dict[str, Mat4]:
    """WORLD matrix per joint id. `joints` = canonical-IR JointNodes or evaluator
    joint dicts (any order — parents are resolved by name). `dofs` overrides per
    joint id; a joint absent from `dofs` poses at its rest DOF."""
    dofs = dofs or {}
    by = { _jname(j): j for j in joints }
    out: Dict[str, Mat4] = {}

    def world(name: str, stack=()) -> Mat4:
        if name in out:
            return out[name]
        j = by[name]
        loc = joint_local(j, float(dofs.get(name, _rest(j))))
        parent = _get(j, "parent")
        if parent and parent in by and parent not in stack:
            if _get(by[parent], "kind") == "travel":
                # a travel parent has no T(pivot)-shaped rest — its followers
                # (meshes AND stacked child joints alike) seat ABSOLUTELY on
                # the curve frame: identity parent-inverse, so the whole
                # jointed subtree rides the carriage rigidly.
                w = world(parent, stack + (name,)) @ loc
            else:
                ppivot = tuple(float(c) for c in _get(by[parent], "pivot", (0, 0, 0)))
                w = world(parent, stack + (name,)) \
                    @ Mat4.translate(tuple(-c for c in ppivot)) @ loc
        else:
            w = loc
        out[name] = w
        return w

    for nm in by:
        world(nm)
    return out


def part_worlds(joints: List, part_owner: Dict[str, str],
                dofs: Optional[Dict[str, float]] = None) -> Dict[str, Mat4]:
    """WORLD matrix per part id (parts absent from `part_owner` are static at
    identity — their transform is baked into vertices)."""
    jw = joint_worlds(joints, dofs)
    by = { _jname(j): j for j in joints }
    out: Dict[str, Mat4] = {}
    for part, owner in part_owner.items():
        j = by.get(owner)
        if j is None or owner not in jw:
            continue
        if _get(j, "kind") == "travel":
            out[part] = jw[owner]
        else:
            pivot = tuple(float(c) for c in _get(j, "pivot", (0, 0, 0)))
            out[part] = jw[owner] @ Mat4.translate(tuple(-c for c in pivot))
    return out


# --------------------------------------------------------------------------- #
#  channel sweeps (time → driver value), pure mirrors of render.py             #
# --------------------------------------------------------------------------- #
def loop_timebase(periods) -> Optional[float]:
    """Smallest T where every period completes whole cycles (lcm over rationals);
    None when no periods. Pure mirror of render._loop_timebase."""
    from fractions import Fraction
    fr = [Fraction(p).limit_denominator(1000) for p in periods if p]
    if not fr:
        return None
    num, den = 1, 0
    for f in fr:
        num = math.lcm(num, f.numerator)
        den = math.gcd(den, f.denominator)
    return float(Fraction(num, den or 1))


#: Seconds per cycle for a channel that declares neither `period:` nor `rate:`.
#: The ONE authority for a periodless clip's real-time length — `clip_duration`
#: below is the only reader, and every export path calls it. The Rust twin is
#: `aitna_core::rigmath::DEFAULT_PERIOD`.
DEFAULT_PERIOD = 1.6


def clip_duration(loop_secs: Optional[float]) -> float:
    """A clip's real-time length: the shared loop period when some channel
    declares one, else `DEFAULT_PERIOD` per cycle.

    Before this existed, each export path answered differently and neither
    answer came from the source program: the single-clip path inherited
    whatever Blender's scene fps happened to be (`nframes / 24`), and the
    multi-clip path used a literal `1.6`. A duration the program does not state
    must at least be ONE stated number."""
    return float(loop_secs) if loop_secs else DEFAULT_PERIOD


def sweep_value(meta, phase: float, ease=None) -> float:
    """The driver's value at total phase `phase` (cycles, may exceed 1) — the
    continuous form of render.sweep_values (which samples this at frame ticks).
    `meta` = {kind, domain, mode} (ChannelRec fields or shape_params meta);
    `ease` overrides meta["ease"] (a callable [0,1]→ℝ)."""
    dom = _get(meta, "domain")
    kind = _get(meta, "kind")
    mode = _get(meta, "mode", "") or ""
    ease = ease if ease is not None else _get(meta, "ease")
    if dom is None and kind == "angle":
        dom = (0.0, 2 * math.pi)
    if isinstance(dom, tuple) and dom[1] - dom[0] < 1e-9:
        dom = (0.0, 2 * math.pi)
    if not mode:
        mode = "loop" if kind == "angle" else ("pingpong" if isinstance(dom, tuple) else "once")
    if not isinstance(dom, tuple):
        dom = (0.0, 2 * math.pi)
    lo, hi = float(dom[0]), float(dom[1])
    t = phase - math.floor(phase)
    if mode == "once":
        t = min(1.0, max(0.0, phase))
    u = (1.0 - abs(2.0 * t - 1.0)) if mode == "pingpong" else t
    if callable(ease):
        u = ease(u)
    return lo + (hi - lo) * u


def trajectory_value(meta, seconds: float, trajectory) -> float:
    """Evaluate a typed coordinate trajectory at local clip time in seconds.

    Unlike `sweep_value`, this never normalizes to a declared range. The
    caller supplies an already type-checked function of seconds; this pure
    sampler enforces finite time, duration, coordinate and joint bounds.
    The same q(t) can drive a joint transform and pose-dependent correctives.
    """
    # Keep direct-coordinate trajectories disjoint from normalized range sweeps.
    # Checking here as well as in the parser prevents hand-built IR and callers
    # from silently discarding an authored sweep range or ease function.
    if _get(meta, "over") is not None or _get(meta, "ease") is not None:
        raise ValueError("trajectory cannot be combined with over or ease")
    if not callable(trajectory):
        raise ValueError("trajectory must be an executable typed function")
    period = _get(meta, "period")
    rate = _get(meta, "rate")
    if (period is None) == (rate is None):
        raise ValueError("trajectory requires exactly one finite period or rate")
    raw = float(period if period is not None else rate)
    if not math.isfinite(raw) or raw <= 0.0:
        raise ValueError("trajectory period or rate must be positive and finite")
    duration = raw if period is not None else 1.0 / raw
    if not math.isfinite(duration) or duration <= 0.0:
        raise ValueError("trajectory duration must be positive and finite")
    t = float(seconds)
    if not math.isfinite(t) or t < 0.0:
        raise ValueError("trajectory time must be finite and nonnegative")
    mode = _get(meta, "mode", "once") or "once"
    if mode == "once":
        local = min(duration, max(0.0, t))
    elif mode == "loop":
        local = t % duration
    elif mode == "pingpong":
        if not math.isfinite(2.0 * duration):
            raise ValueError("trajectory pingpong doubled period must be finite")
        folded = t % (2.0 * duration)
        local = min(folded, 2.0 * duration - folded)
    else:
        raise ValueError(f"unsupported trajectory playback mode: {mode}")
    value = float(trajectory(local))
    if not math.isfinite(value):
        raise ValueError("trajectory returned a nonfinite joint coordinate")
    bounds = _get(meta, "bounds")
    if bounds is not None:
        lo, hi = map(float, bounds)
        if not (math.isfinite(lo) and math.isfinite(hi) and lo <= hi):
            raise ValueError("invalid joint coordinate bounds")
        if not lo <= value <= hi:
            raise ValueError(f"trajectory coordinate {value} outside [{lo}, {hi}]")
    return value
