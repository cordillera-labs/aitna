"""Authored-structure outline for the IDE's tree view.

Builds a tree that matches the SOURCE, not the flattened assembly: a mirrored
assembly is one part node annotated `mirror` that references its sub-shape
once — never one node per stamp (the IDE overlays stamp counts from the IR).
Parse-only (no eval), so it works on any buffer the parser accepts and stays
cheap enough to rebuild on every compile tick.
"""
from __future__ import annotations

from . import ast as A
from . import vocab
from .lexer_postfreeze import LexError
from .parser_postfreeze import ParseError
from .parser_postfreeze import parse

# heads that multiply / arrange copies of their operand (one authored node,
# many stamps) — `mirror` is not a stamp head in vocab but behaves like one
COMBINATORS = set(vocab.STAMP_HEADS) | {"mirror"}


def _span(n: A.Node) -> dict:
    return {"line": n.line, "col": n.col,
            "end_line": n.end_line, "end_col": n.end_col}


def _name_of(expr):
    if isinstance(expr, A.Name):
        return expr.id
    if isinstance(expr, A.FieldAcc) and isinstance(expr.base, A.Name):
        return f"{expr.base.id}.{expr.name}"
    if isinstance(expr, A.Call):
        return expr.head
    if isinstance(expr, A.ListLit):          # `finish [lid, base] with: …`
        return ", ".join(_name_of(x) or "…" for x in expr.items)
    return None


def _leftmost_head(expr):
    """The generating head of an expression: descend the left spine of
    pipes/booleans to the first call head or name (`cube`, `mirror`, …)."""
    n = expr
    while True:
        if isinstance(n, (A.Pipe, A.Bin)):
            n = n.left
        elif isinstance(n, A.Call):
            return n.head if n.head != "@apply" else (
                _name_of(n.pos[0]) if n.pos else None)
        elif isinstance(n, (A.Name, A.FieldAcc)):
            return _name_of(n)
        else:
            return None


def _walk(node):
    import dataclasses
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


def _scan_part_expr(expr, shape_names):
    """(combinator heads, referenced shape names) inside a part expression,
    both in source order and deduped."""
    combos, refs = [], []
    for n in _walk(expr):
        if isinstance(n, A.Call):
            if n.head in COMBINATORS and n.head not in combos:
                combos.append(n.head)
            if n.head in shape_names and n.head not in refs:
                refs.append(n.head)
            if n.head == "@apply" and n.pos:
                nm = _name_of(n.pos[0])
                if nm and (nm in shape_names or "." in nm) and nm not in refs:
                    refs.append(nm)
        elif isinstance(n, A.Name) and n.id in shape_names and n.id not in refs:
            refs.append(n.id)
    return combos, refs


def build_outline(source: str) -> dict:
    try:
        nodes = parse(source)
    except (ParseError, LexError) as ex:
        raise ValueError(str(ex))
    shape_names = {n.name for n in nodes if isinstance(n, A.ShapeDef)}
    shapes = []
    for n in nodes:
        if not isinstance(n, A.ShapeDef):
            continue
        members = []
        for st in n.body:
            if isinstance(st, A.ParamStmt):
                members.append({"kind": "param", "name": st.name,
                                "span": _span(st), "meta": st.kind or ""})
            elif isinstance(st, A.LetStmt):
                members.append({"kind": "let", "name": st.name,
                                "span": _span(st),
                                "meta": _leftmost_head(st.expr) or ""})
            elif isinstance(st, A.PartStmt):
                combos, refs = _scan_part_expr(st.expr, shape_names)
                members.append({"kind": "part", "name": st.name,
                                "span": _span(st),
                                "meta": _leftmost_head(st.expr) or "",
                                "combinators": combos, "instances": refs})
            elif isinstance(st, A.AnchorStmt):
                members.append({"kind": "anchor", "name": st.name,
                                "span": _span(st),
                                "meta": _leftmost_head(st.expr) or ""})
            elif isinstance(st, A.SurfaceStmt):
                members.append({"kind": "surface", "name": st.name,
                                "span": _span(st),
                                "meta": _leftmost_head(st.expr) or ""})
            elif isinstance(st, A.JointStmt):
                members.append({"kind": "joint", "name": st.name,
                                "span": _span(st), "meta": st.jkind,
                                "of": _name_of(st.of), "on": _name_of(st.on)})
            elif isinstance(st, A.AnimateStmt):
                members.append({"kind": "animate", "name": st.name,
                                "span": _span(st), "meta": st.mode or ""})
            elif isinstance(st, A.SequenceStmt):
                members.append({"kind": "sequence", "name": st.name, "span": _span(st), "meta": ""})
            elif isinstance(st, A.RangesetStmt):
                members.append({"kind": "rangeset", "name": st.name, "span": _span(st), "meta": ""})
            elif isinstance(st, A.LoadoutStmt):
                members.append({"kind": "loadout", "name": st.name, "span": _span(st), "meta": ""})
            elif isinstance(st, A.FinishStmt):
                members.append({"kind": "finish",
                                "name": _name_of(st.target) or "finish",
                                "span": _span(st),
                                "meta": _name_of(st.material) or ""})
            elif isinstance(st, A.BreakStmt):
                members.append({"kind": "break", "name": _name_of(st.target) or "break",
                                "span": _span(st), "meta": ""})
        shapes.append({"name": n.name, "span": _span(n), "members": members})
    return {"shapes": shapes}
