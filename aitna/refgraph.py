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


def called_names(node) -> set:
    """Every call HEAD named anywhere in `node`.

    `A.Call.head` is a plain string, not an `A.Name` node, so `refd_names` never
    sees it — a `fn` call is invisible to the plain reference closure. A caller
    that must be transitive over `fn` bodies uses this to find the call sites.
    Mirrors `rust/aitna-core/src/sem.rs::called_names` (AF-24).
    """
    out: set = set()

    def w(n):
        if n is None:
            return
        if isinstance(n, A.Call) and n.head:
            out.add(n.head)
        for c in child_nodes(n):
            w(c)

    w(node)
    return out


def fnmap(sd: A.ShapeDef) -> dict:
    """name -> `A.FnStmt`, for the `fn`s the shape BODY declares.

    A file-scope `fn` is deliberately absent. Its body resolves its free names in
    FILE scope, so a shape `param` can never be one of them; the only way a
    file-scope `fn` moves a param is through an argument, and the argument
    expression sits at the call site, where [`refd_names`] already reads it.
    Adding file-scope bodies here could therefore only mask a genuinely dead
    param through a name collision (a file `let` that shares a shape `param`'s
    name). A `fn` local to a `Block` is absent for the opposite reason: the
    `FnStmt` node is a child of the expression under walk, so [`refd_names`]
    already reaches its body.

    Mirrors `rust/aitna-core/src/sem.rs::fnmap` (AF-24).
    """
    return {s.name: s for s in sd.body if isinstance(s, A.FnStmt)}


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


def ref_closure(sd: A.ShapeDef, expr, dm: Optional[dict] = None,
                fns: Optional[dict] = None) -> set:
    """All names transitively referenced by `expr`, following let/part/anchor
    definitions — the symbolic dependency closure (no geometry).

    With `fns` (a [`fnmap`]), the closure is ALSO transitive over `fn` calls: a
    call site `dx()` contributes the free names of `dx`'s body, and a `fn` that
    calls a `fn` chains. The `fn` graph is acyclic (the language has no
    recursion), so the `done_fns` guard makes one pass over each body. Without
    `fns` the result is identical to the plain closure — the `fn` walk costs
    nothing at the call sites that do not ask for it (AF-24).

    A `fn`'s own formal parameters are NOT free names of its body: they are bound
    at the call site. The walk subtracts them, so a formal that shadows a shape
    `param` cannot make the outer `param` look referenced.
    """
    dm = dm if dm is not None else defmap(sd)
    fns = fns or {}
    seen, frontier = set(), list(refd_names(expr))
    pending = list(called_names(expr)) if fns else []
    done_fns: set = set()

    def add(node):
        frontier.extend(refd_names(node))
        if fns:
            pending.extend(called_names(node))

    while frontier or pending:
        while pending:
            f = pending.pop()
            if f in done_fns or f not in fns:
                continue
            done_fns.add(f)
            st = fns[f]
            formals = {p[0] for p in st.params}
            frontier.extend(refd_names(st.body) - formals)
            pending.extend(called_names(st.body))
        if not frontier:
            break
        n = frontier.pop()
        if n in seen:
            continue
        seen.add(n)
        if n in dm:
            add(dm[n])
    return seen


def subtree(sd: A.ShapeDef, root: str, dm: Optional[dict] = None) -> set:
    """The closure of `root`'s own definition, plus `root` itself."""
    dm = dm if dm is not None else defmap(sd)
    if root not in dm:
        return {root}
    return ref_closure(sd, dm[root], dm) | {root}
