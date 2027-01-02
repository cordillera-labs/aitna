"""Emit the Python `aitna.edit` oracle for the Rust Part 12 gate.

Each public edit operation gets a success case and a refusal case.  The Rust
test compares the complete successful service envelope (the surgical source
splice plus its metadata) and checks that both implementations refuse the bad
request.  The latter deliberately does not pin parser/checker prose: the
language diagnostic code, rather than its English wording, is the contract.
"""
from __future__ import annotations

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from aitna import rewrite  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna.service import apply_edit_op  # noqa: E402


BASE = '''let neon: Material = matte((1, 0, 0))
w = shape {
  part body = cube(1) ∖ (cyl(0.2, 3) |> move((0, 0, 0.5)))
  finish body with:neon
}
'''


def request(op, source, **body):
    return {"op": op, "source": source, "body": body}


def run(case):
    try:
        source, info = apply_edit_op(case["op"], case["source"], None, case["body"])
        return {"ok": {"source": source, **info}}
    except (ValueError, KeyError) as exc:
        return {"error": str(exc)}


def cases():
    cutter = parse(BASE)[1].body[0].expr.right
    span = [cutter.line, cutter.col, cutter.end_line, cutter.end_col]
    repaint = '''w = shape {
  let steel: Material = matte((0.5, 0.5, 0.5))
  let amber: Material = matte((0.9, 0.6, 0.1))
  part hull = cube(1)
  part cap = cube(0.5)
  finish hull with:steel uv:chart
}
'''
    two_shapes = '''a = shape {
  part p = cube(1)
}
b = shape {
  part q = cube(1)
}
'''
    called = BASE.replace("cube(1) ∖ (cyl(0.2, 3) |> move((0, 0, 0.5)))",
                          "union(difference(cube(1), cyl(0.2, 3) |> move((0, 0, 0.5))), cube(2))")
    inner = parse(called)[1].body[0].expr.left              # a call form, and one operand of it
    # `cube(d)` reads the closure's `d`. A `let` outside it reads the file's `d`.
    copies = '''let d = 5
w = shape {
  part p = linear(count: 2, offset: (9, 0, 0)) of { d: index -> cube(1) ∪ cube(d + 1) }
}
'''
    union = next(n for n in rewrite._walk(parse(copies)[1]) if getattr(n, "op", None) == "∪")
    left, right = ([n.line, n.col, n.end_line, n.end_col] for n in (union.left, union.right))
    # a `clip` block holds `animate` lines alone: a new line stands outside it
    clip = '''w = shape {
  part jib = cube(1)
  part cap = cube(1)
  joint a = slide jib to: (segment((0, 0, 0), (1, 0, 0))) -> t: ratio in 0..1 rest: 0
  joint b = slide cap to: (segment((0, 0, 0), (0, 1, 0))) -> u: ratio in 0..1 rest: 0
  clip out = {
    animate a over 0..(0.5 + 0.1) once period: 1
    animate b once period: 1
  }
}
'''
    good = [
        request("name_surface", clip, name="top", selector="planar(normal:(0,0,1)) on jib"),
        request("add_finish", "let neon: Material = matte((1, 0, 0))\n" + clip, selector="jib", material="neon"),
        request("delete", clip, line=8, col=5),
        request("name_operand", copies, span=left, name="one"),
        *(request("name_operand", called, name="cutter",
                  span=[n.line, n.col, n.end_line, n.end_col]) for n in (inner, inner.right)),
        request("add_finish", BASE, selector="planar(normal:(0,0,1)) on body", material="neon"),
        request("replace", BASE, line=4, col=3, text="finish body with:neon"),
        request("name_operand", BASE, span=span, name="cutter"),
        request("name_surface", BASE, name="top", selector="planar(normal:(0,0,1)) on body"),
        request("delete", BASE, line=4, col=3),
        # Repaint is the upsert branch: preserve both its source position and
        # its projection hint rather than stacking a duplicate finish.
        request("add_finish", repaint, selector="hull", material="amber"),
        # and what fills the part: the paint covers
        *(request("add_finish", repaint.replace("with:steel", f"with:steel inside:{fill}"),
                  selector="hull", material="amber") for fill in ("amber", "(matte((0.1, 0.2, 0.3)))")),
        # With no explicit shape the Python contract targets the final shape.
        request("name_surface", two_shapes, name="top", selector="planar(normal:(0,0,1)) on q"),
    ]
    bad = [
        request("name_operand", copies, span=right, name="two"),
        request("name_operand", copies.replace("let d", "let c"), span=left, name="d"),
        request("add_finish", BASE, selector="body", material="missing"),
        request("replace", BASE, line=4, col=3, text="part = cube"),
        request("name_operand", BASE, span=span, name="2bad"),
        request("name_surface", BASE, name="body", selector="planar(normal:(0,0,1)) on body"),
        request("delete", BASE, line=99, col=1),
    ]
    return {"success": [{**case, **run(case)} for case in good],
            "refusal": [{**case, **run(case)} for case in bad]}


if __name__ == "__main__":
    json.dump(cases(), sys.stdout)
