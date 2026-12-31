"""Emit Python rewrite-oracle results for the Rust Part 11 differential gate.

The corpus sweep deliberately sends every route to every authored statement.
Most combinations refuse; those refusals are part of the source-safety contract.
The companion Rust test adds a focused success fixture for each route family.
"""
from __future__ import annotations

import dataclasses
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from aitna import ast as A  # noqa: E402
from aitna import rewrite  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna.lexer_postfreeze import LexError  # noqa: E402
from aitna.parser_postfreeze import ParseError  # noqa: E402
from grammar_freeze.forkmap import fork_map  # noqa: E402

DELTA = {"x": 0.25, "y": -0.5, "z": 0.75}
QUAT = {"x": 0.2, "y": -0.1, "z": 0.3, "w": 0.9}


def ref(st):
    return {"line": st.line, "col": st.col, "end_line": st.end_line, "end_col": st.end_col}


def calls(source, source_ref):
    refs = {"x": source_ref, "y": source_ref, "z": source_ref}
    return [
        ("rewrite_move", lambda: rewrite.rewrite_move_literal(source, source_ref, "x", 0.25)),
        ("rewrite_move_vec", lambda: rewrite.rewrite_move_literal_vec(source, source_ref, DELTA)),
        ("rewrite_rotate", lambda: rewrite.rewrite_rotate_literal(source, source_ref, "z", 0.25)),
        ("rewrite_scalar", lambda: rewrite.rewrite_scalar_literal(source, source_ref, 0.25)),
        ("rewrite_scale", lambda: rewrite.rewrite_scale_literal_vec(source, source_ref, {"x": 1.5, "y": 0.5, "z": 2})),
        ("rewrite_scale_value", lambda: rewrite.rewrite_scale_value_literal(source, source_ref, {"x": 2, "y": 2, "z": 2}, "scalar")),
        ("rewrite_scalar_components", lambda: rewrite.rewrite_scalar_components_literal(source, refs, DELTA, "add")),
        ("rewrite_frame_components_rotate", lambda: rewrite.rewrite_frame_orientation_components(source, refs, refs, QUAT)),
        ("rewrite_rotated_vec_components", lambda: rewrite.rewrite_rotated_vec_components(source, refs, QUAT)),
        ("rewrite_axis_segment_components_move", lambda: rewrite.rewrite_axis_segment_components_move(source, refs, refs, DELTA)),
        ("rewrite_axis_segment_components_rotate", lambda: rewrite.rewrite_axis_segment_components_rotate(source, refs, refs, QUAT)),
        ("rewrite_anchor_move", lambda: rewrite.rewrite_anchor_origin_literal(source, source_ref, "point", DELTA)),
        ("rewrite_anchor_rotate", lambda: rewrite.rewrite_anchor_orientation_literal(source, source_ref, "axis", QUAT)),
        ("rewrite_mount_move", lambda: rewrite.rewrite_mount_origin_literal(source, source_ref, "pivot", DELTA)),
        ("rewrite_mount_rotate", lambda: rewrite.rewrite_mount_orientation_literal(source, source_ref, "pivot", QUAT)),
        ("rewrite_mount_sample", lambda: rewrite.rewrite_mount_sample_literal(source, source_ref, "path-sample", {"t": 0.25})),
        ("rewrite_placement_move", lambda: rewrite.rewrite_placement_literal(source, source_ref, "vec", DELTA)),
        ("rewrite_placement_rotate", lambda: rewrite.rewrite_frame_orientation_literal(source, source_ref, QUAT)),
    ]


def one(name, source):
    try:
        nodes = parse(source)
    except (ParseError, LexError):
        return []
    # One authored body statement per corpus asset keeps the all-route refusal
    # sweep practical. Focused success fixtures below the Rust test exercise
    # every route's positive path.
    statements = []
    for node in nodes:
        if isinstance(node, A.ShapeDef) and node.body:
            candidate = next((st for st in node.body if st.line and st.end_line), None)
            if candidate is not None:
                statements.append(candidate)
            break
    if not statements:
        statements.extend(st for st in nodes if st.line and st.end_line)
    out = []
    for st in statements:
        source_ref = ref(st)
        for op, fn in calls(source, source_ref):
            try:
                edited, value = fn()
                out.append({"op": op, "ref": source_ref, "ok": [edited, value]})
            except ValueError as ex:
                out.append({"op": op, "ref": source_ref, "error": str(ex)})
    return out


def positive_cases():
    """One successful, AST-located edit for every public route head."""
    src = '''fixture = shape {
  let x = 1
  let y = 2
  let z = 3
  let v = (x, y, z)
  let a = 0.5
  let n = (0, 0, 1)
  let u = (0, 1, 0)
  let p0 = (0, 0, 0)
  let p1 = (0, 0, 1)
  part moved = cube(1) |> move(v) |> rotz(a) |> scale(v)
  anchor pointy = point(v)
  anchor axis_a = axis(segment(p0, p1))
  let seat = frame(origin:v, normal:n, up:u)
  let pivot = pivot(v, about:n)
  part sampled = cube(1) |> move(circle(1) @ a)
  part surfed = cube(1) |> move(quad(1) @ (x, y))
}
'''
    nodes = parse(src)
    body = nodes[0].body
    by_name = {getattr(st, "name", None): ref(st) for st in body}
    # AST classes use distinct field names, so bind the statement refs by their
    # authored order for the non-named declarations.
    refs = {"x": ref(body[0]), "y": ref(body[1]), "z": ref(body[2])}
    moved, pointy, axis_a, seat, pivot, sampled, surfed = map(ref, (body[9], body[10], body[11], body[12], body[13], body[14], body[15]))
    scale = {"x": 1.5, "y": 0.5, "z": 2.0}
    cases = [
        ("rewrite_move", moved, {"axis":"x", "delta":0.25}, lambda: rewrite.rewrite_move_literal(src, moved, "x", .25)),
        ("rewrite_move_vec", moved, {"delta":DELTA}, lambda: rewrite.rewrite_move_literal_vec(src, moved, DELTA)),
        ("rewrite_rotate", moved, {"axis":"z", "delta":.25}, lambda: rewrite.rewrite_rotate_literal(src, moved, "z", .25)),
        ("rewrite_scalar", refs["x"], {"delta":.25}, lambda: rewrite.rewrite_scalar_literal(src, refs["x"], .25)),
        ("rewrite_scale", moved, {"scale":scale}, lambda: rewrite.rewrite_scale_literal_vec(src, moved, scale)),
        ("rewrite_scale_value", refs["x"], {"scale":{"x":2,"y":2,"z":2},"scale_kind":"scalar"}, lambda: rewrite.rewrite_scale_value_literal(src, refs["x"], {"x":2,"y":2,"z":2}, "scalar")),
        ("rewrite_scalar_components", None, {"refs":refs,"values":DELTA,"op":"add"}, lambda: rewrite.rewrite_scalar_components_literal(src, refs, DELTA, "add")),
        ("rewrite_frame_components_rotate", None, {"normal_refs":refs,"up_refs":refs,"quat":QUAT}, lambda: rewrite.rewrite_frame_orientation_components(src, refs, refs, QUAT)),
        ("rewrite_rotated_vec_components", None, {"refs":refs,"quat":QUAT}, lambda: rewrite.rewrite_rotated_vec_components(src, refs, QUAT)),
        ("rewrite_axis_segment_components_move", None, {"start_refs":refs,"end_refs":refs,"delta":DELTA}, lambda: rewrite.rewrite_axis_segment_components_move(src, refs, refs, DELTA)),
        ("rewrite_axis_segment_components_rotate", None, {"start_refs":refs,"end_refs":refs,"quat":QUAT}, lambda: rewrite.rewrite_axis_segment_components_rotate(src, refs, refs, QUAT)),
        ("rewrite_anchor_move", pointy, {"anchor_kind":"point","delta":DELTA}, lambda: rewrite.rewrite_anchor_origin_literal(src, pointy, "point", DELTA)),
        ("rewrite_anchor_rotate", axis_a, {"anchor_kind":"axis","quat":QUAT}, lambda: rewrite.rewrite_anchor_orientation_literal(src, axis_a, "axis", QUAT)),
        ("rewrite_mount_move", pivot, {"mount_kind":"pivot","delta":DELTA}, lambda: rewrite.rewrite_mount_origin_literal(src, pivot, "pivot", DELTA)),
        ("rewrite_mount_rotate", pivot, {"mount_kind":"pivot","quat":QUAT}, lambda: rewrite.rewrite_mount_orientation_literal(src, pivot, "pivot", QUAT)),
        ("rewrite_mount_sample", sampled, {"mount_kind":"path-sample","delta":{"t":.25}}, lambda: rewrite.rewrite_mount_sample_literal(src, sampled, "path-sample", {"t":.25})),
        ("rewrite_placement_move", pointy, {"placement_kind":"point","delta":DELTA}, lambda: rewrite.rewrite_placement_literal(src, pointy, "point", DELTA)),
        ("rewrite_placement_rotate", seat, {"quat":QUAT}, lambda: rewrite.rewrite_frame_orientation_literal(src, seat, QUAT)),
    ]
    out = []
    for op, source_ref, body, fn in cases:
        edited, value = fn()
        if source_ref is not None:
            body = {"source_ref": source_ref, **body}
        out.append({"source": src, "op": op, "body": body, "ok": [edited, value]})
    return out


# A file-level name and a shape name that are equal. `scope_cases` holds the
# source that each edit must write, or None for a refusal.
CLASH = """let d = 5
let v = (0, 0, d)
let w = v
let n = 1
s = shape {
  let d = 0.3
  param n: count in 1..3 = 2
  let e = (0, 0, d)
  part a = cube(d) |> move(w)
  part b = cube(d) |> move(e)
  part c = cube(d) |> move((0, 0, n))
  part f = linear(count: 2, offset: (9, 0, 0)) of { d: index -> cube(1) |> move((0, 0, d)) }
  part g = linear(count: 2, offset: (9, 0, 0)) of { i: index -> cube(1) |> move((0, 0, d)) }
}
fn h(d: length): Solid = cube(1) |> move((0, 0, d))
fn k(d: length, s: Solid = cube(1) |> move((0, 0, d))): Solid = s
"""


def scope_cases():
    """The scope rule: a value reads the names of the place it is written in."""
    want = {"a": CLASH.replace("d = 5", "d = 5.25"), "b": CLASH.replace("d = 0.3", "d = 0.55"),
            "c": None, "f": None, "g": CLASH.replace("d = 0.3", "d = 0.55"), "h": None, "k": None}
    nodes = parse(CLASH)
    out = []
    for st in [*next(n for n in nodes if isinstance(n, A.ShapeDef)).body, *nodes[-2:]]:
        if st.name not in want:
            continue
        body = {"source_ref": ref(st), "axis": "z", "delta": 0.25}
        try:
            got = list(rewrite.rewrite_move_literal(CLASH, ref(st), "z", 0.25))
        except ValueError as ex:
            got, error = None, str(ex)
        assert (got[0] if got else None) == want.pop(st.name), (st.name, got)
        out.append({"source": CLASH, "op": "rewrite_move", "body": body,
                    **({"ok": got} if got else {"error": error})})
    assert not want, want
    return out


def main():
    root = sys.argv[1]
    names = sorted(name for name in os.listdir(root) if name.endswith(".aitna"))
    output = dict(zip(names, fork_map(lambda name: one(name, open(os.path.join(root, name)).read()), names)))
    json.dump({"corpus": output, "positive": positive_cases() + scope_cases()}, sys.stdout, default=lambda value: list(value) if isinstance(value, tuple) else dataclasses.asdict(value))


if __name__ == "__main__":
    main()
