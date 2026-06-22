"""Symbolic reference graph over a ShapeDef — the part/let/anchor dependency
closure that defines coordinate lineage (and, for joints, the *carried set*).
Pure AST, no geometry, no bpy.

This is the SINGLE source of truth for "what does X depend on", shared by the
checker's rig lints (I-CARRY / I-MOUNT) and the bpy rig builder's joint nesting
(a chain composes iff one joint's target rides in another joint's lineage).
Keeping it in one place structurally kills the drift class — the same closure
the lint reasons about is the one the rig is built from.
"""
from __future__ import annotations
import dataclasses
from typing import Optional
from . import ast as A


def child_nodes(n):
    """Immediate AST-node children of a node (through fields, lists, dicts)."""
    for f in dataclasses.fields(n):
        v = getattr(n, f.name)
        if isinstance(v, A.Node):
            yield v
        elif isinstance(v, list):
            for x in v:
                if isinstance(x, A.Node):
                    yield x
        elif isinstance(v, dict):
            for x in v.values():
                if isinstance(x, A.Node):
                    yield x


def refd_names(node) -> set:
    """Every Name referenced anywhere in `node` (one level of names, not a
    closure — does not follow definitions)."""
    out: set = set()

    def w(n):
        if n is None:
            return
        if isinstance(n, A.Name):
            out.add(n.id)
            return
        for c in child_nodes(n):
            w(c)

    w(node)
    return out


def defmap(sd: A.ShapeDef) -> dict:
    """name -> defining expression, for the value bindings whose coordinates can
    thread a dependency (let / part / anchor / surface)."""
    m = {}
    for s in sd.body:
        e = getattr(s, "expr", None)
        nm = getattr(s, "name", None)
        if nm and e is not None and isinstance(
                s, (A.LetStmt, A.PartStmt, A.AnchorStmt, A.SurfaceStmt)):
            m[nm] = e
    return m


def ref_closure(sd: A.ShapeDef, expr, dm: Optional[dict] = None) -> set:
    """All names transitively referenced by `expr`, following let/part/anchor
    definitions — the symbolic dependency closure (no geometry)."""
    dm = dm if dm is not None else defmap(sd)
    seen, frontier = set(), list(refd_names(expr))
    while frontier:
        n = frontier.pop()
        if n in seen:
            continue
        seen.add(n)
        if n in dm:
            frontier.extend(refd_names(dm[n]))
    return seen


def subtree(sd: A.ShapeDef, root: str, dm: Optional[dict] = None) -> set:
    """The closure of `root`'s own definition, plus `root` itself."""
    dm = dm if dm is not None else defmap(sd)
    if root not in dm:
        return {root}
    return ref_closure(sd, dm[root], dm) | {root}
