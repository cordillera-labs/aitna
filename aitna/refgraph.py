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
from dataclasses import replace
from typing import Optional
from . import ast as A
from . import vocab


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


def free_names(node) -> set:
    """`refd_names` without a name that a closure, a `fn` or a block inside `node` binds itself.
    A block binds its locals in order, so the value of a `let` still reads the name outside."""
    if isinstance(node, A.Name):
        return {node.id}
    if isinstance(node, A.Block):
        out, bound = set(), set()
        for st in node.stmts:
            out |= free_names(st) - bound
            bound.add(st.name)
        return out | (free_names(node.result) - bound)
    if isinstance(node, (A.Closure, A.FnStmt)):
        out = free_names(node.body) - {p[0] for p in node.params}
        return out.union(*map(free_names, getattr(node, "defaults", {}).values()))
    return set().union(*map(free_names, child_nodes(node)))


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


def letmap(sd: A.ShapeDef) -> dict:
    """name -> expression, for the `let`s alone. A walk that must stop at a part,
    an anchor or a surface follows this map and not [`defmap`]."""
    return {s.name: s.expr for s in sd.body if isinstance(s, A.LetStmt)}


def finish_lets(sd) -> dict:
    """name → expression of each `let` and `surface` of a shape: the names that can stand for
    the target of a `finish` (`sem.rs::finish_lets`)."""
    return {s.name: s.expr for s in sd.body if isinstance(s, (A.LetStmt, A.SurfaceStmt))}


def finish_entries(target, material, lets):
    """`[(target, material)]`, one pair for each entry of a `finish`.

    `finish [a, b, c] with: m` finishes each entry with `m`, and `with: [p, q]` gives entry
    `i` the material `i mod 2`. So one material of the list belongs to one entry, also when
    the entry is an array. A target that is no list is one pair, and its `with:` list stays
    whole: it cycles over the copies of an array. `lets` maps a name to its expression: the
    target can be the name of a list. None when the target is an empty list.
    Rust twin: `sem.rs::finish_entries`."""
    items = target
    for _ in range(64):
        if not (isinstance(items, A.Name) and items.id in lets):
            break
        items = lets[items.id]
    if not isinstance(items, A.ListLit):
        return [(target, material)]
    mats = material.items if isinstance(material, A.ListLit) and material.items else [material]
    return [(t, mats[i % len(mats)]) for i, t in enumerate(items.items)]


def field_path(e) -> list:
    """`p.inner.lid` as `["p", "inner", "lid"]`; `[]` for an expression that is no such chain."""
    path = []
    while isinstance(e, A.FieldAcc):
        path.insert(0, e.name)
        e = e.base
    return [e.id, *path] if isinstance(e, A.Name) and path else []


def last_name(name: str, dm: dict) -> str:
    """The last name of the chain `let a = b`, `let b = …` from `name`: two names
    of one value have the same last name. `dm` maps a name to its expression."""
    seen = set()
    while name not in seen and isinstance(dm.get(name), A.Name):
        seen.add(name)
        name = dm[name].id
    return name


def follow(e, dm: dict):
    """The expression that `e` stands for, through each name that `dm` maps. The
    static twin of `evaluator.Scope.follow`, for a pass that has no `Env`. Mirrors
    `rust/aitna-core/src/sem.rs::follow`."""
    if not isinstance(e, A.Name):
        return e
    last = last_name(e.id, dm)
    if last in dm and not isinstance(dm[last], A.Name):
        return dm[last]
    return e if last == e.id else A.Name(e.line, e.col, id=last)


def block_value(body, dm: dict):
    """The expression that a closure body gives: the `result` of a block, through
    the block's own `let`s first."""
    if isinstance(body, A.Block):
        dm = {**dm, **{s.name: s.expr for s in body.stmts if isinstance(s, A.LetStmt)}}
        body = body.result
    return follow(body, dm)


def mark_subject(node, is_value=lambda name: False):
    """The SHAPE of the charted mark `<shape> on <face>`: the expression before `on`, or None
    when the `on` belongs to the head (a selector, a layout, a detail) or when there is none.
    `is_value(name)` says if a bare head is the name of a value (`let badge = …`) and no call.
    The checker and the evaluator share this function, so they read one shape (op-sem §3.9)."""
    if not (isinstance(node, A.Call) and "on" in node.clause_expr) \
            or node.head in vocab.ON_HEADS:
        return None
    bare = not node.pos and not node.named and not node.blocks
    if node.head == "@apply" and len(node.pos) == 1 and not node.named \
            and not isinstance(node.pos[0], A.FieldAcc):
        return node.pos[0]                 # `(a ∖ b) on f`
    if bare and is_value(node.head):
        return A.Name(node.line, node.col, id=node.head)
    return replace(node, clause_expr={k: v for k, v in node.clause_expr.items() if k != "on"})


def on_call(node, dm: dict):
    """The Call with an `on` clause that `node` stands for, through the anchor `@` and through
    each name in `dm`, else None."""
    node = follow(node, dm)
    for _ in range(16):                 # a cyclic `let` must not hang the checker
        if not isinstance(node, A.At):
            break
        node = follow(node.base, dm)
    return node if isinstance(node, A.Call) and "on" in node.clause_expr else None


def mark_call(node, dm: dict, lays_marks=lambda call: False):
    """The Call that makes a charted mark, if `node` stands for one, else None: a
    single `<shape> on <face> [@ …]`, or a distributed `<layout> on <face> of
    { <shape> }` or `of [shapes]` (§4). It looks through the anchor `@` and
    through each name in `dm`. Both spellings hold the host face on
    `clause_expr["on"]`. A layout makes a mark when its body is a flat shape: `disc` and
    `quad` show that by themselves, and `lays_marks(call)` answers for each other body, by
    its type in the checker and by its value in the evaluator."""
    node = on_call(node, dm)
    if node is None:
        return None

    def is_profile(e):
        return isinstance(e, A.Call) and vocab.prim_kind(e.head) in ("disc", "quad")
    if node.head not in vocab.LAYOUT_HEADS:
        return node if mark_subject(node) is not None else None
    blk, items = node.blocks.get("of"), node.clause_expr.get("of")
    first = block_value(blk.body, dm) if isinstance(blk, A.Closure) else \
        follow(items.items[0], dm) if isinstance(items, A.ListLit) and items.items else None
    if first is None:
        return None
    return node if is_profile(first) or lays_marks(node) else None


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
