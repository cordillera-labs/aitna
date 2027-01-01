"""Span-exact source rewrites for the IDE's direct-modelling ops.

Every rewrite parses the CURRENT source with the real parser, locates the
authored statement by its IR SourceRef span, walks the statement's AST to the
exact literal node(s) carrying the requested channel (move vector, rotation
angle, frame basis, pivot axis, path/surface sample, …), and splices new
numbers over those nodes' recorded spans (parser `_finish` end spans).

No pattern matching: if the target is not a literal — an arithmetic
expression, a param, a name that doesn't resolve to a literal `let` — the
rewrite refuses with a clear error instead of guessing at "the last number
in the statement". A name that DOES resolve to a literal `let` (shape body
first, then file scope) is edited at the let's literal, i.e. the authored
parameterization is preserved and every user of that name moves together.
"""
from __future__ import annotations

import dataclasses
from typing import List, Optional, Tuple

from . import ast as A
from .parser_postfreeze import ParseError
from .parser_postfreeze import parse
from .lexer_postfreeze import LexError


# --------------------------------------------------------------------------- #
#  formatting / offsets                                                        #
# --------------------------------------------------------------------------- #
def fmt_num(v: float) -> str:
    s = f"{float(v):.6f}".rstrip("0").rstrip(".")
    if s in ("", "-0"):
        return "0"
    return s


def _offset_at(src: str, line, col) -> int:
    """1-based (line, col) -> byte offset, clamped into the line."""
    line = int(line or 1)
    col = int(col or 1)
    off, cur_line, n = 0, 1, len(src)
    while cur_line < line:
        nl = src.find("\n", off)
        if nl < 0:
            return n
        off = nl + 1
        cur_line += 1
    line_end = src.find("\n", off)
    if line_end < 0:
        line_end = n
    return min(off + col - 1, line_end)


def rotate_vec(v, quat):
    """Rotate a 3-vector by a (possibly unnormalised) quaternion dict."""
    x, y, z = float(v[0]), float(v[1]), float(v[2])
    qx = float(quat.get("x") or 0.0)
    qy = float(quat.get("y") or 0.0)
    qz = float(quat.get("z") or 0.0)
    qw = float(quat.get("w") if quat.get("w") is not None else 1.0)
    n = (qx * qx + qy * qy + qz * qz + qw * qw) ** 0.5
    if n <= 1e-12:
        return x, y, z
    qx /= n; qy /= n; qz /= n; qw /= n
    tx = 2.0 * (qy * z - qz * y)
    ty = 2.0 * (qz * x - qx * z)
    tz = 2.0 * (qx * y - qy * x)
    return (
        x + qw * tx + (qy * tz - qz * ty),
        y + qw * ty + (qz * tx - qx * tz),
        z + qw * tz + (qx * ty - qy * tx),
    )


# --------------------------------------------------------------------------- #
#  AST walking                                                                 #
# --------------------------------------------------------------------------- #
def _walk(node):
    """Yield every AST node under `node` (inclusive), any order."""
    if isinstance(node, A.Node):
        yield node
        for f in dataclasses.fields(node):
            v = getattr(node, f.name)
            if isinstance(v, A.Node):
                yield from _walk(v)
            elif isinstance(v, (list, tuple)):
                for x in v:
                    yield from _walk(x)
            elif isinstance(v, dict):
                for x in v.values():
                    yield from _walk(x)


def _pos_key(node: A.Node):
    return (node.line or 0, node.col or 0, node.end_line or 0, node.end_col or 0)


def _last_call(stmt: A.Node, head: str) -> Optional[A.Call]:
    calls = [n for n in _walk(stmt) if isinstance(n, A.Call) and n.head == head]
    return max(calls, key=_pos_key) if calls else None


def _last_at(stmt: A.Node) -> Optional[A.At]:
    ats = [n for n in _walk(stmt) if isinstance(n, A.At)]
    return max(ats, key=_pos_key) if ats else None


# --------------------------------------------------------------------------- #
#  statement location + name scopes                                            #
# --------------------------------------------------------------------------- #
def _parse(source: str):
    try:
        return parse(source)
    except (ParseError, LexError) as ex:
        raise ValueError(f"source no longer parses: {ex}")


def _span_contains(node: A.Node, line: int, col: int) -> bool:
    if not node.line or not node.end_line:
        return False
    if line < node.line or line > node.end_line:
        return False
    if line == node.line and col < node.col:
        return False
    if line == node.end_line and col > node.end_col:
        return False
    return True


def _locate(source: str, ref: dict):
    """(statement, scopes) for the statement whose span contains the ref start.

    scopes = what a name of the statement resolves in, innermost first: the
    statement itself (its closures and its `fn` bind names inside it), the
    enclosing shape body, then the file's top level.
    """
    line = int(ref.get("line") or 0)
    col = int(ref.get("col") or 1)
    if not line:
        raise ValueError("source_ref has no line")
    nodes = _parse(source)
    best, best_scopes = None, None

    def consider(st, scopes):
        nonlocal best, best_scopes
        if not _span_contains(st, line, col):
            return
        if best is None or _pos_key(st) >= _pos_key(best):
            best, best_scopes = st, scopes

    for n in nodes:
        if isinstance(n, A.ShapeDef):
            for st in n.body:
                consider(st, [st, n.body, nodes])
        consider(n, [n, nodes])
    if best is None:
        raise ValueError(f"no statement at source_ref {line}:{col} "
                         f"(stale ref? recompile first)")
    return best, best_scopes


# --------------------------------------------------------------------------- #
#  literal slots                                                               #
# --------------------------------------------------------------------------- #
class Slot:
    """One editable number in the source: an A.Num (or -A.Num) node's span."""
    __slots__ = ("value", "span")

    def __init__(self, value: float, span: Tuple[int, int, int, int]):
        self.value = value
        self.span = span


def _node_span(node: A.Node) -> Tuple[int, int, int, int]:
    if not node.end_line:
        raise ValueError(f"internal: node {type(node).__name__} at "
                         f"{node.line}:{node.col} has no end span")
    return (node.line, node.col, node.end_line, node.end_col)


def _binds(st, name: str) -> bool:
    """True if the statement binds `name` in its scope."""
    if isinstance(st, A.ImportStmt):
        return st.alias == name
    if isinstance(st, A.JointStmt) and st.dof_name == name:
        return True
    return not isinstance(st, (A.AnimateStmt, A.RangesetStmt, A.LoadoutStmt)) and getattr(st, "name", None) == name


def bound_inside(stmt, at, name: str) -> bool:
    """True if a closure or a `fn` that contains the span `at` binds `name`."""
    def holds(body):                 # a closure records no end span: ask its nodes
        return any(n.line and n.end_line and (n.line, n.col) <= at[:2]
                   and at[2:] <= (n.end_line, n.end_col) for n in _walk(body))
    for n in _walk(stmt):
        if isinstance(n, A.FnStmt):
            if (any(p[0] == name for p in n.params)
                    and any(map(holds, [n.body, *n.defaults.values()]))):
                return True
        elif isinstance(n, A.Closure) and holds(n.body):
            if any(p[0] == name for p in n.params):
                return True
            if isinstance(n.body, A.Block) and any(_binds(s, name) for s in n.body.stmts):
                return True
    return False


def _find_let(expr: A.Name, scopes, seen):
    """(the `let` value that the name denotes, the scopes that it is written in).

    The value of a file-level `let` does not read the names of a shape. The
    nearest binder of the name decides: if it is not a `let` (a `param`, a part,
    a closure parameter), the name has no literal here: (None, None)."""
    for i, scope in enumerate(scopes):
        if isinstance(scope, A.Node):
            if bound_inside(scope, _node_span(expr), expr.id):
                break
            continue
        st = next((s for s in scope if _binds(s, expr.id)), None)
        if st is None:
            continue
        if not isinstance(st, A.LetStmt) or id(st) in seen:
            break
        seen.add(id(st))
        return st.expr, scopes[i:]
    return None, None


def _scalar_slot(expr, scopes, seen=None) -> Optional[Slot]:
    if isinstance(expr, A.Num):
        return Slot(float(expr.val), _node_span(expr))
    if isinstance(expr, A.Unary) and expr.op == "neg" and isinstance(expr.operand, A.Num):
        return Slot(-float(expr.operand.val), _node_span(expr))
    if isinstance(expr, A.Name):
        seen = set() if seen is None else seen
        value, scopes = _find_let(expr, scopes, seen)
        if value is not None:
            return _scalar_slot(value, scopes, seen)
    return None


def _vec3_slots(expr, scopes, seen=None) -> Optional[List[Slot]]:
    if isinstance(expr, A.Name):
        seen = set() if seen is None else seen
        value, scopes = _find_let(expr, scopes, seen)
        return None if value is None else _vec3_slots(value, scopes, seen)
    if not isinstance(expr, A.VecLit) or len(expr.items) != 3:
        return None
    slots = []
    for item in expr.items:
        s = _scalar_slot(item, scopes, set(seen or ()))
        if s is None:
            return None
        slots.append(s)
    return slots


def _require(v, what: str):
    if v is None:
        raise ValueError(f"{what} is not a literal here — edit the source directly")
    return v


# --------------------------------------------------------------------------- #
#  splicing                                                                    #
# --------------------------------------------------------------------------- #
def _splice(source: str, edits: List[Tuple[Slot, float]], text_edits=None) -> str:
    """Apply (slot -> new number) edits; text_edits are raw (slot, str) splices.
    Duplicate slots (two channels resolved to ONE shared literal) are an error
    unless they agree on the value."""
    items = []
    for slot, val in edits:
        items.append((slot.span, fmt_num(val)))
    for slot, text in (text_edits or []):
        items.append((slot.span, text))
    offs = []
    for span, text in items:
        s = _offset_at(source, span[0], span[1])
        e = _offset_at(source, span[2], span[3])
        if e <= s:
            raise ValueError("empty literal span")
        offs.append((s, e, text))
    offs.sort()
    for (s1, e1, t1), (s2, e2, t2) in zip(offs, offs[1:]):
        if s1 == s2 and e1 == e2:
            if t1 != t2:
                raise ValueError("two components share one source literal — "
                                 "give them separate values in the source first")
            continue
        if s2 < e1:
            raise ValueError("overlapping edit spans")
    out = source
    seen = set()
    for s, e, text in sorted(offs, reverse=True):
        if (s, e) in seen:
            continue
        seen.add((s, e))
        out = out[:s] + text + out[e:]
    return out


# --------------------------------------------------------------------------- #
#  channel resolvers                                                           #
# --------------------------------------------------------------------------- #
def _move_slots(source: str, ref: dict) -> List[Slot]:
    stmt, scopes = _locate(source, ref)
    call = _require(_last_call(stmt, "move"), "`|> move …`")
    if not call.pos:
        raise ValueError("`move` has no argument")
    return _require(_vec3_slots(call.pos[0], scopes), "the `move (x,y,z)` vector")


def _stmt_scalar_slot(source: str, ref: dict) -> Slot:
    """The single scalar literal a `let x = 0.5` / `param … = 0.5` binds."""
    stmt, scopes = _locate(source, ref)
    if isinstance(stmt, A.LetStmt):
        return _require(_scalar_slot(stmt.expr, scopes), f"`let {stmt.name}`")
    if isinstance(stmt, A.ParamStmt) and stmt.default is not None:
        return _require(_scalar_slot(stmt.default, scopes),
                        f"`param {stmt.name}` default")
    raise ValueError("source_ref does not name a scalar binding")


def _frame_basis_slots(stmt, scopes):
    call = _require(_last_call(stmt, "frame"), "`frame …`")
    normal = _require(_vec3_slots(call.named.get("normal"), scopes),
                      "the `frame normal:(…)` vector")
    up = _require(_vec3_slots(call.named.get("up"), scopes),
                  "the `frame up:(…)` vector")
    return normal, up


def _axis_segment_slots(stmt, scopes):
    call = _require(_last_call(stmt, "axis"), "`axis (segment …)`")
    seg = call.pos[0] if call.pos else None
    if not (isinstance(seg, A.Call) and seg.head == "segment" and len(seg.pos) >= 2):
        raise ValueError("`axis` is not a literal `segment (…) (…)` here")
    p0 = _require(_vec3_slots(seg.pos[0], scopes), "the segment start vector")
    p1 = _require(_vec3_slots(seg.pos[1], scopes), "the segment end vector")
    return p0, p1


# --------------------------------------------------------------------------- #
#  public rewrites (same names/signatures the service endpoints call)          #
# --------------------------------------------------------------------------- #
def rewrite_move_literal(source: str, source_ref: dict, axis: str, delta: float):
    if axis not in ("x", "y", "z"):
        raise ValueError("axis must be x, y, or z")
    slots = _move_slots(source, source_ref)
    idx = {"x": 0, "y": 1, "z": 2}[axis]
    vals = [s.value for s in slots]
    vals[idx] += float(delta)
    return _splice(source, [(slots[idx], vals[idx])]), vals


def rewrite_move_literal_vec(source: str, source_ref: dict, delta: dict):
    slots = _move_slots(source, source_ref)
    vals = [
        slots[0].value + float(delta.get("x") or 0.0),
        slots[1].value + float(delta.get("y") or 0.0),
        slots[2].value + float(delta.get("z") or 0.0),
    ]
    return _splice(source, list(zip(slots, vals))), vals


def rewrite_rotate_literal(source: str, source_ref: dict, axis: str, delta: float):
    if axis not in ("x", "y", "z"):
        raise ValueError("axis must be x, y, or z")
    stmt, scopes = _locate(source, source_ref)
    call = _require(_last_call(stmt, f"rot{axis}"), f"`|> rot{axis} …`")
    if not call.pos:
        raise ValueError(f"`rot{axis}` has no argument")
    slot = _require(_scalar_slot(call.pos[0], scopes), f"the `rot{axis}` angle")
    val = slot.value + float(delta)
    return _splice(source, [(slot, val)]), val


def rewrite_scalar_literal(source: str, source_ref: dict, delta: float):
    slot = _stmt_scalar_slot(source, source_ref)
    val = slot.value + float(delta)
    return _splice(source, [(slot, val)]), val


def _scale_call(source: str, ref: dict):
    stmt, scopes = _locate(source, ref)
    call = _require(_last_call(stmt, "scale"), "`|> scale …`")
    if not call.pos:
        raise ValueError("`scale` has no argument")
    return call.pos[0], scopes


def _apply_scale(source: str, arg, scopes, scale: dict):
    sx = float(scale.get("x") or 1.0)
    sy = float(scale.get("y") or 1.0)
    sz = float(scale.get("z") or 1.0)
    scalar = _scalar_slot(arg, scopes)
    if scalar is not None:
        if abs(sx - sy) < 1e-6 and abs(sx - sz) < 1e-6:
            val = scalar.value * sx
            return _splice(source, [(scalar, val)]), [val, val, val]
        vals = [scalar.value * sx, scalar.value * sy, scalar.value * sz]
        vec = f"({fmt_num(vals[0])}, {fmt_num(vals[1])}, {fmt_num(vals[2])})"
        return _splice(source, [], [(scalar, vec)]), vals
    slots = _require(_vec3_slots(arg, scopes), "the `scale` argument")
    vals = [slots[0].value * sx, slots[1].value * sy, slots[2].value * sz]
    return _splice(source, list(zip(slots, vals))), vals


def rewrite_scale_literal_vec(source: str, source_ref: dict, scale: dict):
    arg, scopes = _scale_call(source, source_ref)
    return _apply_scale(source, arg, scopes, scale)


def rewrite_scale_value_literal(source: str, source_ref: dict, scale: dict, scale_kind: str):
    if scale_kind not in ("scalar", "vec"):
        raise ValueError("scale_kind must be scalar or vec")
    stmt, scopes = _locate(source, source_ref)
    if not isinstance(stmt, A.LetStmt):
        raise ValueError("source_ref does not name a `let` binding")
    sx = float(scale.get("x") or 1.0)
    sy = float(scale.get("y") or 1.0)
    sz = float(scale.get("z") or 1.0)
    if scale_kind == "scalar":
        if abs(sx - sy) > 1e-6 or abs(sx - sz) > 1e-6:
            raise ValueError("non-uniform scale cannot rewrite a scalar source")
        slot = _require(_scalar_slot(stmt.expr, scopes), f"`let {stmt.name}`")
        val = slot.value * sx
        return _splice(source, [(slot, val)]), [val, val, val]
    slots = _require(_vec3_slots(stmt.expr, scopes), f"`let {stmt.name}` vector")
    vals = [slots[0].value * sx, slots[1].value * sy, slots[2].value * sz]
    return _splice(source, list(zip(slots, vals))), vals


def _component_slots(source: str, refs: dict) -> dict:
    slots = {}
    for axis in ("x", "y", "z"):
        ref = refs.get(axis)
        if isinstance(ref, dict):
            slots[axis] = _stmt_scalar_slot(source, ref)
    return slots


def rewrite_scalar_components_literal(source: str, refs: dict, values: dict, op: str):
    if op not in ("add", "mul", "set"):
        raise ValueError("op must be add, mul, or set")
    slots = _component_slots(source, refs)
    edits, vals = [], {}
    for axis, slot in slots.items():
        raw = values.get(axis)
        default = 1.0 if op == "mul" else 0.0
        amt = float(raw if raw is not None else default)
        nxt = (slot.value + amt if op == "add"
               else slot.value * amt if op == "mul" else amt)
        edits.append((slot, nxt))
        vals[axis] = nxt
    return _splice(source, edits), vals


def rewrite_frame_orientation_components(source: str, normal_refs: dict, up_refs: dict, quat: dict):
    nslots = _component_slots(source, normal_refs)
    uslots = _component_slots(source, up_refs)
    if set(nslots) != {"x", "y", "z"} or set(uslots) != {"x", "y", "z"}:
        raise ValueError("frame component refs must include x/y/z for normal and up")
    normal = [nslots[a].value for a in ("x", "y", "z")]
    up = [uslots[a].value for a in ("x", "y", "z")]
    normal2 = rotate_vec(normal, quat)
    up2 = rotate_vec(up, quat)
    edits = [(nslots[a], normal2[i]) for i, a in enumerate(("x", "y", "z"))]
    edits += [(uslots[a], up2[i]) for i, a in enumerate(("x", "y", "z"))]
    return _splice(source, edits), {
        "normal": tuple(float(v) for v in normal2),
        "up": tuple(float(v) for v in up2),
    }


def rewrite_rotated_vec_components(source: str, refs: dict, quat: dict):
    slots = _component_slots(source, refs)
    if set(slots) != {"x", "y", "z"}:
        raise ValueError("component refs must include x/y/z")
    vec = [slots[a].value for a in ("x", "y", "z")]
    vec2 = rotate_vec(vec, quat)
    edits = [(slots[a], vec2[i]) for i, a in enumerate(("x", "y", "z"))]
    return _splice(source, edits), tuple(float(v) for v in vec2)


def rewrite_axis_segment_components_move(source: str, start_refs: dict, end_refs: dict, delta: dict):
    s_slots = _component_slots(source, start_refs)
    e_slots = _component_slots(source, end_refs)
    if set(s_slots) != {"x", "y", "z"} or set(e_slots) != {"x", "y", "z"}:
        raise ValueError("segment component refs must include x/y/z for start and end")
    d = [float(delta.get(a) or 0.0) for a in ("x", "y", "z")]
    start = [s_slots[a].value + d[i] for i, a in enumerate(("x", "y", "z"))]
    end = [e_slots[a].value + d[i] for i, a in enumerate(("x", "y", "z"))]
    edits = [(s_slots[a], start[i]) for i, a in enumerate(("x", "y", "z"))]
    edits += [(e_slots[a], end[i]) for i, a in enumerate(("x", "y", "z"))]
    return _splice(source, edits), {"start": tuple(start), "end": tuple(end)}


def rewrite_axis_segment_components_rotate(source: str, start_refs: dict, end_refs: dict, quat: dict):
    s_slots = _component_slots(source, start_refs)
    e_slots = _component_slots(source, end_refs)
    if set(s_slots) != {"x", "y", "z"} or set(e_slots) != {"x", "y", "z"}:
        raise ValueError("segment component refs must include x/y/z for start and end")
    start = [s_slots[a].value for a in ("x", "y", "z")]
    end = [e_slots[a].value for a in ("x", "y", "z")]
    direction = [end[i] - start[i] for i in range(3)]
    direction2 = rotate_vec(direction, quat)
    end2 = [start[i] + direction2[i] for i in range(3)]
    edits = [(e_slots[a], end2[i]) for i, a in enumerate(("x", "y", "z"))]
    return _splice(source, edits), {
        "start": tuple(float(v) for v in start),
        "end": tuple(float(v) for v in end2),
    }


def rewrite_anchor_origin_literal(source: str, source_ref: dict, anchor_kind: str, delta: dict):
    stmt, scopes = _locate(source, source_ref)
    dx = float(delta.get("x") or 0.0)
    dy = float(delta.get("y") or 0.0)
    dz = float(delta.get("z") or 0.0)
    if anchor_kind == "axis":
        p0, p1 = _axis_segment_slots(stmt, scopes)
        vals = [p0[0].value + dx, p0[1].value + dy, p0[2].value + dz,
                p1[0].value + dx, p1[1].value + dy, p1[2].value + dz]
        return _splice(source, list(zip(p0 + p1, vals))), vals
    if anchor_kind == "frame":
        call = _require(_last_call(stmt, "frame"), "`frame …`")
        slots = _require(_vec3_slots(call.named.get("origin"), scopes),
                         "the `frame origin:(…)` vector")
    elif anchor_kind == "point":
        call = _require(_last_call(stmt, "point"), "`point (…)`")
        if not call.pos:
            raise ValueError("`point` has no argument")
        slots = _require(_vec3_slots(call.pos[0], scopes), "the `point` vector")
    else:
        raise ValueError("anchor_kind must be axis, frame, or point")
    vals = [slots[0].value + dx, slots[1].value + dy, slots[2].value + dz]
    return _splice(source, list(zip(slots, vals))), vals


def rewrite_mount_origin_literal(source: str, source_ref: dict, mount_kind: str, delta: dict):
    stmt, scopes = _locate(source, source_ref)
    if mount_kind == "pivot":
        call = _require(_last_call(stmt, "pivot"), "`pivot (…) about:(…)`")
        if not call.pos:
            raise ValueError("`pivot` has no origin argument")
        slots = _require(_vec3_slots(call.pos[0], scopes), "the `pivot` origin vector")
    elif mount_kind == "frame":
        call = _require(_last_call(stmt, "frame"), "`frame …`")
        slots = _require(_vec3_slots(call.named.get("origin"), scopes),
                         "the `frame origin:(…)` vector")
    else:
        raise ValueError("mount_kind must be pivot or frame")
    vals = [slots[0].value + float(delta.get("x") or 0.0),
            slots[1].value + float(delta.get("y") or 0.0),
            slots[2].value + float(delta.get("z") or 0.0)]
    return _splice(source, list(zip(slots, vals))), vals


def rewrite_mount_sample_literal(source: str, source_ref: dict, mount_kind: str, delta: dict):
    stmt, scopes = _locate(source, source_ref)
    at = _require(_last_at(stmt), "an `@` sample")
    if mount_kind == "path-sample":
        slot = _require(_scalar_slot(at.coord, scopes), "the `@ t` sample")
        val = slot.value + float(delta.get("t") or 0.0)
        return _splice(source, [(slot, val)]), val
    if mount_kind == "surface-sample":
        coord = at.coord
        if not (isinstance(coord, A.VecLit) and len(coord.items) == 2):
            raise ValueError("the `@ (u,v)` sample is not a literal pair here")
        u = _require(_scalar_slot(coord.items[0], scopes), "the `@ (u,v)` u sample")
        v = _require(_scalar_slot(coord.items[1], scopes), "the `@ (u,v)` v sample")
        vals = [u.value + float(delta.get("u") or 0.0),
                v.value + float(delta.get("v") or 0.0)]
        return _splice(source, [(u, vals[0]), (v, vals[1])]), vals
    raise ValueError("mount_kind must be path-sample or surface-sample")


def rewrite_placement_literal(source: str, source_ref: dict, placement_kind: str, delta: dict):
    stmt, scopes = _locate(source, source_ref)
    if placement_kind == "frame":
        call = _require(_last_call(stmt, "frame"), "`frame …`")
        slots = _require(_vec3_slots(call.named.get("origin"), scopes),
                         "the `frame origin:(…)` vector")
    elif placement_kind == "point":
        call = _require(_last_call(stmt, "point"), "`point (…)`")
        if not call.pos:
            raise ValueError("`point` has no argument")
        slots = _require(_vec3_slots(call.pos[0], scopes), "the `point` vector")
    elif placement_kind == "vec":
        # the placement vec is the LAST `|> move (…)` argument (matching the
        # IR's placement classifier); a bare `let v = (x,y,z)` binding works too
        call = _last_call(stmt, "move")
        arg = (call.pos[0] if call is not None and call.pos
               else stmt.expr if isinstance(stmt, (A.LetStmt, A.PartStmt)) else None)
        slots = _require(_vec3_slots(arg, scopes) if arg is not None else None,
                         "the placement vector")
    else:
        raise ValueError("placement_kind must be frame, point, or vec")
    vals = [slots[0].value + float(delta.get("x") or 0.0),
            slots[1].value + float(delta.get("y") or 0.0),
            slots[2].value + float(delta.get("z") or 0.0)]
    return _splice(source, list(zip(slots, vals))), vals


def rewrite_frame_orientation_literal(source: str, source_ref: dict, quat: dict):
    stmt, scopes = _locate(source, source_ref)
    normal_slots, up_slots = _frame_basis_slots(stmt, scopes)
    normal = rotate_vec([s.value for s in normal_slots], quat)
    up = rotate_vec([s.value for s in up_slots], quat)
    edits = list(zip(normal_slots, normal)) + list(zip(up_slots, up))
    return _splice(source, edits), {"normal": tuple(normal), "up": tuple(up)}


def rewrite_anchor_orientation_literal(source: str, source_ref: dict, anchor_kind: str, quat: dict):
    if anchor_kind == "frame":
        return rewrite_frame_orientation_literal(source, source_ref, quat)
    if anchor_kind != "axis":
        raise ValueError("anchor_kind must be axis or frame")
    stmt, scopes = _locate(source, source_ref)
    p0, p1 = _axis_segment_slots(stmt, scopes)
    start = [s.value for s in p0]
    end = [s.value for s in p1]
    d = [end[i] - start[i] for i in range(3)]
    d2 = rotate_vec(d, quat)
    end2 = [start[i] + d2[i] for i in range(3)]
    vals = start + end2
    return _splice(source, list(zip(p1, end2))), vals


def rewrite_mount_orientation_literal(source: str, source_ref: dict, mount_kind: str, quat: dict):
    if mount_kind == "frame":
        return rewrite_frame_orientation_literal(source, source_ref, quat)
    if mount_kind != "pivot":
        raise ValueError("mount_kind must be pivot or frame")
    stmt, scopes = _locate(source, source_ref)
    call = _require(_last_call(stmt, "pivot"), "`pivot (…) about:(…)`")
    slots = _require(_vec3_slots(call.named.get("about"), scopes),
                     "the `pivot about:(…)` axis vector")
    axis = rotate_vec([s.value for s in slots], quat)
    return _splice(source, list(zip(slots, axis))), tuple(axis)


# --------------------------------------------------------------------------- #
#  literal probe (IDE hover: what does the number under the cursor mean?)      #
# --------------------------------------------------------------------------- #
def probe_literal(source: str, line: int, col: int):
    """Describe the numeric literal at (line, col): its value, exact span, and
    role — enclosing call head, named-arg or positional slot, vector component,
    and the owning statement. Returns None when the position isn't on a number.
    Powers the IDE's hover dimension-lines (Learnable-Programming style)."""
    return _probe_literal_nodes(_parse(source), line, col)


def _probe_literal_nodes(nodes, line: int, col: int):
    """`probe_literal` over an already-parsed source tree.

    The IDE handler uses `probe_literal`. The differential corpus gate parses
    each source once, then calls this helper for every numeric literal.
    """

    def stmt_iter():
        for n in nodes:
            if isinstance(n, A.ShapeDef):
                for st in n.body:
                    yield st
            else:
                yield n

    hit_path = None          # [stmt, ..., num] ancestor chain

    def descend(node, path):
        nonlocal hit_path
        if not isinstance(node, A.Node):
            return
        num_like = isinstance(node, A.Num) or (
            isinstance(node, A.Unary) and node.op == "neg"
            and isinstance(node.operand, A.Num))
        if num_like and _span_contains(node, line, col):
            hit_path = path + [node]
            return                      # a literal has no deeper numbers
        for f in dataclasses.fields(node):
            v = getattr(node, f.name)
            kids = ([v] if isinstance(v, A.Node)
                    else list(v) if isinstance(v, (list, tuple))
                    else list(v.values()) if isinstance(v, dict) else [])
            for kid in kids:
                if isinstance(kid, A.Node):
                    descend(kid, path + [node])

    for st in stmt_iter():
        if _span_contains(st, line, col):
            descend(st, [])
            if hit_path:
                break
    if not hit_path:
        return None

    num = hit_path[-1]
    value = (float(num.val) if isinstance(num, A.Num)
             else -float(num.operand.val))
    out = {
        "value": value,
        "span": {"line": num.line, "col": num.col,
                 "end_line": num.end_line, "end_col": num.end_col},
        "head": None, "named": None, "pos_index": None,
        "component": None, "vec_len": None,
        "stmt_kind": None, "stmt_name": None,
    }

    # nearest enclosing VecLit → component index; nearest Call → head + slot
    for i in range(len(hit_path) - 2, -1, -1):
        node = hit_path[i]
        child = hit_path[i + 1]
        if isinstance(node, A.VecLit) and out["component"] is None:
            if child in node.items:
                out["component"] = node.items.index(child)
                out["vec_len"] = len(node.items)
        elif isinstance(node, A.At) and out["head"] is None:
            out["head"] = "@"
        elif isinstance(node, A.Call) and out["head"] is None:
            out["head"] = node.head
            if child in node.pos:
                out["pos_index"] = node.pos.index(child)
            else:
                for k, v in node.named.items():
                    if v is child:
                        out["named"] = k
                        break
        if out["head"] is not None and out["component"] is not None:
            break

    st = hit_path[0]
    out["stmt_kind"] = type(st).__name__.replace("Stmt", "").replace("Def", "").lower()
    out["stmt_name"] = getattr(st, "name", None)
    return out
