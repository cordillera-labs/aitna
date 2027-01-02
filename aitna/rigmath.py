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
           `curve.PathRead.rail(path_pieces).at(dof)` — the exact point and
           tangent of the curve that the joint carries, the read that `@ t`
           takes (spec §3.7.1) — and `track_z_y` seats +Z along the tangent with a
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


def mat3_to_quat(r: Tuple[Vec, Vec, Vec]) -> Quat:
    """The quaternion of the rotation with the ROWS `r`: the inverse of
    `quat_to_mat4`, up to the sign. `w` is never negative. The largest of the four
    squared components selects the branch, so no branch divides by a small number.
    Rust twin: `rigmath.rs::mat3_to_quat`."""
    (a, b, c), (d, e, f), (g, h, i) = r
    t = a + e + i
    if t >= a and t >= e and t >= i:
        s = math.sqrt(1.0 + t) * 2.0
        q = (s / 4.0, (h - f) / s, (c - g) / s, (d - b) / s)
    elif a >= e and a >= i:
        s = math.sqrt(1.0 + a - e - i) * 2.0
        q = ((h - f) / s, s / 4.0, (b + d) / s, (c + g) / s)
    elif e >= i:
        s = math.sqrt(1.0 + e - a - i) * 2.0
        q = ((c - g) / s, (b + d) / s, s / 4.0, (f + h) / s)
    else:
        s = math.sqrt(1.0 + i - a - e) * 2.0
        q = ((d - b) / s, (c + g) / s, (f + h) / s, s / 4.0)
    return tuple(-x for x in q) if q[0] < 0.0 else q


def travel_turn(turn: Optional[Vec], tangent: Vec) -> Quat:
    """The rotation of a carriage on a rail with the tangent `tangent`.

    `track_z_y` rolls the carriage so that its +Y looks up in the WORLD. `turn` is
    the rotation `Q` that the pose of an instance gave to the rail (`rail_turn`: nine
    numbers, row by row; None for none). The roll is then a roll in the frame of the
    instance, so the carriage keeps its place on a rail that the pose tilts:
    `Q · track_z_y(Q⁻¹ · tangent)`."""
    if turn is None:
        return track_z_y(tangent)
    q = _turn_rows(turn)
    return quat_mul(mat3_to_quat(q), track_z_y(_back(q, tangent)))


def travel_frame(turn: Optional[Vec], tangent: Vec) -> Mat4:
    """`travel_turn` as a matrix. A tangent along an axis gives a signed permutation,
    whose entries are 0, 1 and −1; `track_z_y` goes through `acos` and `atan2` and
    misses them by an ulp. The entries are integers here, so a face of the carriage
    that denotes an axis plane IS in that plane (`W-ZFIGHT` reads it exactly)."""
    q = _turn_rows(turn) if turn is not None else None
    u = tuple(tangent) if q is None else _back(q, tangent)
    m = _rows3(quat_to_mat4(track_z_y(u)).m)
    if sum(1 for c in u if c == 0.0) == 2:
        m = tuple(tuple(1.0 if c > 0.5 else -1.0 if c < -0.5 else 0.0 for c in row) for row in m)
    if q is not None:
        m = _mul3(q, m)
    return Mat4([m[0][0], m[0][1], m[0][2], 0.0,
                 m[1][0], m[1][1], m[1][2], 0.0,
                 m[2][0], m[2][1], m[2][2], 0.0,
                 0.0, 0.0, 0.0, 1.0])


def _turn_rows(turn) -> Tuple[Vec, Vec, Vec]:
    t = tuple(float(c) for c in turn)
    return t[0:3], t[3:6], t[6:9]


def _back(q, v) -> Vec:
    """`Q⁻¹ · v` of a rotation with the rows `q`."""
    x, y, z = v
    return tuple(q[0][i] * x + q[1][i] * y + q[2][i] * z for i in range(3))


def pose_carriage(turn: Optional[Vec], tangent: Vec, mat: Mat4) -> Tuple[Optional[Vec], Mat4]:
    """`(turn', K)` of a travel joint that the pose `mat` of an instance moves.

    The rail moves by `mat`, so the frame `F` of the carriage does too. The things
    on the carriage are in the frame of the carriage, so they must NOT move by `mat`
    again: they take `K`, with `mat · F = F' · K` at each point of the rail.

    - A rotation and a translation: `turn'` holds the rotation, and `K` is the
      identity.
    - A uniform scale `s` as well: `K = s·I`.
    - A reflection as well: `K = s·diag(−1, 1, 1)`. The law of `track_z_y` is
      symmetric in x, so the carriage of the reflected rail is the reflected carriage.
    - Any other matrix does not keep the angles, and no one `K` is right on the
      whole rail. `turn` stays, and `K` is right at the rest pose, where the
      tangent is `tangent`.

    Rust twin: `rigmath.rs::pose_carriage`, operation for operation."""
    m = [float(c) for c in mat.m]
    lin = ((m[0], m[1], m[2]), (m[4], m[5], m[6]), (m[8], m[9], m[10]))
    s = _curve.similarity_scale(mat)
    if s is None:
        old = travel_frame(turn, tangent).m
        new = travel_frame(turn, _mul3v(lin, tangent)).m
        k = _mul3(((new[0], new[4], new[8]), (new[1], new[5], new[9]),
                   (new[2], new[6], new[10])),
                  _mul3(lin, _rows3(old)))
        return turn, Mat4([k[0][0], k[0][1], k[0][2], 0.0,
                           k[1][0], k[1][1], k[1][2], 0.0,
                           k[2][0], k[2][1], k[2][2], 0.0,
                           0.0, 0.0, 0.0, 1.0])
    if abs(s - 1.0) <= 1e-12:
        s = 1.0
    a = lin if turn is None else _mul3(lin, _turn_rows(turn))
    # the SIGN of the determinant alone selects the reflection
    side = -1.0 if (a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
                    - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
                    + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])) < 0.0 else 1.0
    r = tuple((side * row[0] / s, row[1] / s, row[2] / s) for row in a)
    still = all(abs(r[i][j] - (1.0 if i == j else 0.0)) <= 1e-12
                for i in range(3) for j in range(3))
    return (None if still else r[0] + r[1] + r[2]), Mat4.scale((side * s, s, s))


def _rows3(m) -> Tuple[Vec, Vec, Vec]:
    return ((m[0], m[1], m[2]), (m[4], m[5], m[6]), (m[8], m[9], m[10]))


def _mul3(a, b) -> Tuple[Vec, Vec, Vec]:
    return tuple(tuple(a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j]
                       for j in range(3)) for i in range(3))


def _mul3v(a, v) -> Vec:
    return tuple(a[i][0] * v[0] + a[i][1] * v[1] + a[i][2] * v[2] for i in range(3))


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
        # the joint carries the EXACT curve (`path_pieces`, wire 3.0), and the pose is a
        # point ON it: the same read as `@ t` (AF-305).
        rail = _curve.PathRead.rail(_get(j, "path_pieces"))
        if rail is None:
            return Mat4()
        pt, tang = rail.at(dof)
        return Mat4.translate(pt) @ travel_frame(_get(j, "rail_turn"), tang)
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


def fair_count(n: int, cycles) -> int:
    """The least sample count from `n` up that shares no factor with any of
    `cycles`. A channel that runs `c` cycles in a shared loop, read at `n` even
    samples, shows `n / gcd(n, c)` phases; at this count each channel shows all
    of them. The Rust twin is `rigmath::fair_count`."""
    n = max(1, n)
    while any(math.gcd(n, max(1, c)) != 1 for c in cycles):
        n += 1
    return n


def spread(i: int, axes: int) -> List[float]:
    """Point `i` (from 0) of the sequence that fills the unit box of `axes` axes. Axis
    `k` takes the fraction of `(i + 1) * sqrt(p_k)`, where `p_k` is prime number `k`: no
    whole-number relation holds between the roots of two primes, so the points of each
    two axes fill their square. With steps that are multiples of ONE number, all points
    lie on one curve. The Rust twin is `rigmath::spread`."""
    primes, n = [], 2
    while len(primes) < axes:
        if all(n % p for p in primes):
            primes.append(n)
        n += 1
    return [((i + 1) * math.sqrt(p)) % 1.0 for p in primes]


def end_rows(axes: int) -> List[List[bool]]:
    """Rows of ends, `True` the high one: each two of the `axes` axes have their four
    combinations of ends in these rows. Two axes differ in some bit of their numbers, so the
    row of that bit and its reverse have (low, high) and (high, low), and the first two rows
    have the other two. That is `2 + 2 * ceil(log2(axes))` rows. The Rust twin is
    `rigmath::end_rows`."""
    if axes < 2:
        return []
    rows = [[False] * axes, [True] * axes]
    for bit in range((axes - 1).bit_length()):
        rows += [[bool(k >> bit & 1) != flip for k in range(axes)] for flip in (False, True)]
    return rows


#: The least count of a clip that a rate sizes, the most keys of one clip, and the
#: keys for each second when the caller states nothing. The Rust twins are
#: `rigmath::MIN_KEYS`, `MAX_KEYS` and `KeyRate::default`.
MIN_KEYS, MAX_KEYS, KEYS_PER_SECOND = 24, 2400, 24.0


def clip_keys(duration: float, grid: int = 1, per_second: float = KEYS_PER_SECOND,
              count: Optional[int] = None) -> int:
    """The keys of a clip of `duration` seconds, without the one that closes the
    loop. `count` is exact, for each clip. A rate gives at least `MIN_KEYS`, and
    takes the next multiple of `grid` (`key_grid`) when that costs a quarter more
    at most, so that a key falls on each extreme. The Rust twin is
    `rigmath::clip_keys`."""
    if count is not None:
        return min(max(count, 1), MAX_KEYS)
    n = min(max(math.ceil(duration * per_second - 1e-9), MIN_KEYS), MAX_KEYS)
    on_grid = -(-n // max(1, grid)) * max(1, grid)
    return on_grid if on_grid <= min(n + n // 4, MAX_KEYS) else n


def key_grid(cycles) -> int:
    """The least count that puts a key on each extreme of each channel. `cycles`
    holds `(cycles in the shared loop, is it a pingpong)`: a `pingpong` turns in the
    middle of a cycle. The Rust twin is `rigmath::key_grid`."""
    return math.lcm(1, *(max(1, c) * (2 if pingpong else 1) for c, pingpong in cycles))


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
