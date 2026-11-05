"""Experimental authored skeletal weights -> continuous IR field records.

This expression subset is deliberately independent of tessellation and reuses
existing joint IDs.  It must not silently reinterpret instance-local joints.
"""
from __future__ import annotations
import math
from . import ast as A


def _number(expr):
    if isinstance(expr, A.Num):
        value = expr.val
    elif isinstance(expr, A.Unary) and expr.op in ("-", "neg"):
        value = -_number(expr.operand)
    else:
        raise ValueError("deform: expected a numeric literal")
    if not math.isfinite(value):
        raise ValueError("deform: numeric field parameters must be finite")
    return value


def _call(expr, name):
    if not isinstance(expr, A.Call) or expr.head != name:
        raise ValueError(f"deform: expected {name}(...)")
    return expr.pos, expr.named


def _field(expr):
    if isinstance(expr, A.Num) or (isinstance(expr, A.Unary)
                                   and expr.op in ("-", "neg")):
        return {"kind": "constant", "value": _number(expr)}
    if isinstance(expr, A.Bin) and expr.op == "*":
        return {"kind": "product", "factors": [_field(expr.left),
                                               _field(expr.right)]}
    if isinstance(expr, A.Bin) and expr.op == "+":
        return {"kind": "sum", "terms": [_field(expr.left), _field(expr.right)]}
    if isinstance(expr, A.Bin) and expr.op == "-" and _number_or_none(expr.left) == 1:
        return {"kind": "complement", "of": _field(expr.right)}
    if isinstance(expr, A.Call) and expr.head == "complement":
        pos, named = _call(expr, "complement")
        if len(pos) != 1 or named:
            raise ValueError("deform: complement expects one field")
        return {"kind": "complement", "of": _field(pos[0])}
    if isinstance(expr, A.Call) and expr.head == "smoothstep":
        pos, named = _call(expr, "smoothstep")
        if len(pos) != 1 or named:
            raise ValueError("deform: smoothstep expects one mask")
        return {"kind": "smoothstep", "of": _field(pos[0])}
    if isinstance(expr, A.Call) and expr.head == "ramp":
        pos, named = _call(expr, "ramp")
        if pos or set(named) != {"along", "over"} or len(named) != 2:
            raise ValueError("deform: ramp expects along:(x,y,z), over:start..end")
        along, interval = named["along"], named["over"]
        if not isinstance(along, A.VecLit) or len(along.items) != 3:
            raise ValueError("deform: ramp along: must be a 3-vector")
        if not isinstance(interval, A.Range):
            raise ValueError("deform: ramp over: must be a range")
        axis = [_number(v) for v in along.items]
        start, end = _number(interval.lo), _number(interval.hi)
        if end <= start or not any(axis):
            raise ValueError("deform: ramp needs increasing bounds and a nonzero axis")
        return {"kind": "ramp", "axis": axis, "start": start, "end": end}
    raise ValueError("deform: expected a constant, ramp, complement or +/* fields")


def _number_or_none(expr):
    try:
        return _number(expr)
    except ValueError:
        return None


def lower_binding(expr, joints):
    pos, named = _call(expr, "weights")
    if pos or not named:
        raise ValueError("deform: weights expects one or more named joint fields")
    if len(set(joints)) != len(joints):
        raise ValueError("deform: duplicate resolved joint identity in palette")
    influences = []
    for joint, value in named.items():
        if joint not in joints:
            raise ValueError(f"deform: unknown joint {joint!r}")
        influences.append({"joint": joint, "field": _field(value)})
    return {"skin": {"influences": influences}}


def lower_displacement_field(expr):
    """Lower a scalar mask using exactly the skin influence field algebra."""
    pos, named = _call(expr, "displacement")
    if pos or set(named) != {"vector", "mask"} or len(named) != 2:
        raise ValueError("displace: expected displacement(vector:(x,y,z), mask:field)")
    vector = named["vector"]
    if not isinstance(vector, A.VecLit) or len(vector.items) != 3:
        raise ValueError("displace: vector must be a finite 3-vector in rest coordinates")
    return {"vector": [_number(x) for x in vector.items], "mask": _field(named["mask"])}


def lower_corrective(name, displacement, response, joints, rest_pose):
    """Lower named additive corrective from actual-joint pose interval fields."""
    if not name:
        raise ValueError("correct: target name must not be empty")
    if len(set(joints)) != len(joints):
        raise ValueError("correct: duplicate resolved joint identity in palette")
    factors = []
    def add_factor(node):
        if isinstance(node, A.Bin) and node.op == "*":
            add_factor(node.left)
            add_factor(node.right)
            return
        pos, named = _call(node, "activate")
        if len(pos) != 1 or set(named) != {"over"} or len(named) != 1:
            raise ValueError("correct: activate requires one joint and over:start..end")
        joint = pos[0]
        if not isinstance(joint, A.Name):
            raise ValueError("correct: activate requires a resolved joint name")
        if joint.id not in joints:
            raise ValueError(f"correct: unknown joint {joint.id!r}")
        if any(f["joint"] == joint.id for f in factors):
            raise ValueError(f"correct: duplicate pose factor for {joint.id!r}")
        interval = named["over"]
        if not isinstance(interval, A.Range):
            raise ValueError("correct: activate over: requires start..end")
        start, end = _number(interval.lo), _number(interval.hi)
        if start == end:
            raise ValueError("correct: activate interval must have nonzero width")
        factors.append({"joint": joint.id, "start": start, "end": end})
    add_factor(response)
    # A multi-DOF response is a PRODUCT: one active factor does not make
    # the correction active when another factor is neutral. Match Rust's
    # PoseDriver evaluation and reject missing resolved rest coordinates.
    activation = 1.0
    for f in factors:
        if f["joint"] not in rest_pose:
            raise ValueError(f"correct: missing resolved rest coordinate for {f['joint']!r}")
        q = float(rest_pose[f["joint"]])
        if not math.isfinite(q):
            raise ValueError("correct: resolved rest coordinate must be finite")
        # Compare before subtracting to avoid overflow at extreme finite poses.
        lo, hi = f["start"], f["end"]
        if lo < hi:
            active = 0.0 if q <= lo else 1.0 if q >= hi else (q - lo) / (hi - lo)
        else:
            active = 0.0 if q >= lo else 1.0 if q <= hi else (lo - q) / (lo - hi)
        activation *= active
    if activation > 1e-9:
        raise ValueError(f"correct: {name!r} activates at resolved rest pose")
    return {"name": name, "displacement": lower_displacement_field(displacement),
            "driver": {"factors": factors}}
