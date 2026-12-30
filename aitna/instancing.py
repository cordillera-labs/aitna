"""Shared STRUCTURAL facts about rigged instancing — the single source of truth
both the checker (geometry-free validation) and the evaluator (value-level
instancing) consult, so they cannot drift on "what is a rigged-instance body."

They drifted once: the value-lift made the evaluator accept any closure body that
evaluates to a `Group{rig}` (a bare sub-shape ref, OR one posed by rig-preserving
pipes / wrapped in a block), while the checker still hard-errored those forms.
Routing both through `shape_ref` + `peel_transforms` keeps them in step.

Pure AST — NO bpy, NO evaluation (the checker must stay geometry-free)."""
from __future__ import annotations

from dataclasses import replace

from . import ast as A
from . import vocab

# Pipe heads that pose a value through a matrix and PRESERVE a Group{rig}
# (evaluator._apply_mat handles all of them): the rigid isometries (the shared
# RIGID_HEADS) plus `scale` (a scaled Group{rig} stays a Group{rig} at eval).
# Folds/builds (weld/hull/∪/extrude/…) are deliberately absent: they collapse the
# Group, so the rig is gone — peeling stops at them, matching eval.
RIG_PRESERVING_PIPES = vocab.RIGID_HEADS | {"scale"}


def _pipe_head(rhs) -> str | None:
    return (rhs.head if isinstance(rhs, A.Call)
            else rhs.id if isinstance(rhs, A.Name) else None)


def peel_transforms(node):
    """Strip rig-preserving pipes and result-blocks to the inner expression, the
    way the evaluator's pose/eval does dynamically — so `leg(a) |> move(…)` and
    `{ … ; result leg(a) }` both reduce to the `leg(a)` call, but `leg |> weld`
    stops at the weld (the rig is dropped there)."""
    while True:
        if isinstance(node, A.Pipe) and _pipe_head(node.right) in RIG_PRESERVING_PIPES:
            node = node.left
        elif isinstance(node, A.Block):
            node = node.result
        else:
            return node


def shape_ref(node):
    """The shape a node references, as `(alias, name)` — `alias` is None for a
    local sibling (`leg` / `leg(args)`) or the import alias for a member
    (`radar.scanner` / `radar.scanner(args)`).  None if `node` is not a shape
    reference (a primitive/fn/combinator call, a literal, …).  Resolving whether
    that name is actually a defined shape is the caller's job (it owns the program
    + imports); this only reads the syntactic reference."""
    if isinstance(node, A.Name):
        return (None, node.id)
    if isinstance(node, A.FieldAcc) and isinstance(node.base, A.Name):
        return (node.base.id, node.name)
    if isinstance(node, A.Call):
        # `alias.shape(args)` parses as @apply with the member as pos[0]
        if node.head == "@apply" and node.pos and isinstance(node.pos[0], A.FieldAcc):
            fa = node.pos[0]
            if isinstance(fa.base, A.Name):
                return (fa.base.id, fa.name)
        elif node.head != "@apply":
            return (None, node.head)
    return None


def instance_ref(body):
    """The shape a stamp/closure BODY instances — peel transforms, then read the
    shape reference.  Returns `(alias, name)` or None (a plain geometry stamp like
    `of { box 0.1 }`, whose body is a primitive, not a shape)."""
    return shape_ref(peel_transforms(body))


def call_args(node):
    """(named, pos) arg-expression nodes of a shape/fn call."""
    if isinstance(node, A.Call):
        if node.head == "@apply":
            return dict(node.named), list(node.pos[1:])
        return dict(node.named), list(node.pos)
    return {}, []


def _subst(node, env, shadow=frozenset()):
    if node is None:
        return None
    if isinstance(node, A.Name):
        return env.get(node.id, node) if node.id not in shadow else node
    if isinstance(node, A.Call):
        return replace(
            node,
            pos=[_subst(x, env, shadow) for x in node.pos],
            named={k: _subst(v, env, shadow) for k, v in node.named.items()},
            blocks={k: _subst(v, env, shadow) for k, v in node.blocks.items()},
            clause_expr={k: _subst(v, env, shadow) for k, v in node.clause_expr.items()},
        )
    if isinstance(node, A.Pipe):
        return replace(node,
                       left=_subst(node.left, env, shadow),
                       right=_subst(node.right, env, shadow))
    if isinstance(node, A.Bin):
        return replace(node,
                       left=_subst(node.left, env, shadow),
                       right=_subst(node.right, env, shadow))
    if isinstance(node, A.Unary):
        return replace(node, operand=_subst(node.operand, env, shadow))
    if isinstance(node, A.At):
        return replace(node,
                       base=_subst(node.base, env, shadow),
                       coord=_subst(node.coord, env, shadow))
    if isinstance(node, A.Subscript):
        return replace(node,
                       base=_subst(node.base, env, shadow),
                       index=_subst(node.index, env, shadow))
    if isinstance(node, A.FieldAcc):
        return replace(node, base=_subst(node.base, env, shadow))
    if isinstance(node, A.VecLit):
        return replace(node, items=[_subst(x, env, shadow) for x in node.items])
    if isinstance(node, A.ListLit):
        return replace(node, items=[_subst(x, env, shadow) for x in node.items])
    if isinstance(node, A.ChoiceSet):
        return replace(node, items=[_subst(x, env, shadow) for x in node.items])
    if isinstance(node, A.Range):
        return replace(node,
                       lo=_subst(node.lo, env, shadow),
                       hi=_subst(node.hi, env, shadow))
    if isinstance(node, A.Closure):
        bound = shadow | {n for n, _ in node.params}
        return replace(node, body=_subst(node.body, env, bound))
    if isinstance(node, A.Block):
        bound = set(shadow)
        new_stmts = []
        for st in node.stmts:
            if isinstance(st, A.LetStmt):
                new_stmts.append(replace(st, expr=_subst(st.expr, env, frozenset(bound))))
                bound.add(st.name)
            elif isinstance(st, A.FnStmt):
                inner = bound | {p for p, _ in st.params}
                new_stmts.append(replace(st, body=_subst(st.body, env, frozenset(inner)), defaults={
                    p: _subst(e, env, frozenset(inner)) for p, e in st.defaults.items()}))
                bound.add(st.name)
            else:
                new_stmts.append(st)
        return replace(node, stmts=new_stmts, result=_subst(node.result, env, frozenset(bound)))
    return node


def _unwrap_fn_info(info, lookup_local_fn, lookup_import_fn, scope_alias):
    if info is None:
        return None
    if isinstance(info, tuple):
        if len(info) == 4:
            return info
        if len(info) == 3:
            return info[0], info[1], info[2], scope_alias
    return info, lookup_local_fn, lookup_import_fn, scope_alias


def resolve_shape_call(node, lookup_local_fn, lookup_import_fn, seen=None, scope_alias=None):
    """Resolve a direct or transparently wrapped shape call/reference.

    Returns `((alias, name), named_args, pos_args)` or None. Transparent wrappers
    are user/imported fns whose body reduces to another shape call/reference after
    peeling rig-preserving pipes/blocks and substituting the fn params.
    """
    if seen is None:
        seen = set()
    inner = peel_transforms(node)
    if isinstance(inner, A.Call):
        fn = None
        next_local = lookup_local_fn
        next_import = lookup_import_fn
        next_scope = scope_alias
        key = None
        if inner.head == "@apply" and inner.pos and isinstance(inner.pos[0], A.FieldAcc):
            fa = inner.pos[0]
            if isinstance(fa.base, A.Name):
                key = (fa.base.id, fa.name)
                info = _unwrap_fn_info(lookup_import_fn(fa.base.id, fa.name),
                                       lookup_local_fn, lookup_import_fn, fa.base.id)
                if info is not None:
                    fn, next_local, next_import, next_scope = info
        else:
            key = (None, inner.head)
            info = _unwrap_fn_info(lookup_local_fn(inner.head),
                                   lookup_local_fn, lookup_import_fn, scope_alias)
            if info is not None:
                fn, next_local, next_import, next_scope = info
        if fn is not None:
            if key in seen:
                return None
            named, pos = call_args(inner)
            env = {}
            for i, (pname, _) in enumerate(fn.params):
                if pname in named:
                    env[pname] = named[pname]
                elif i < len(pos):
                    env[pname] = pos[i]
            return resolve_shape_call(_subst(fn.body, env), next_local, next_import,
                                      seen | {key}, next_scope)
    ref = shape_ref(inner)
    if ref is not None:
        named, pos = call_args(inner)
        if scope_alias is not None and ref[0] is None:
            ref = (scope_alias, ref[1])
        return ref, named, pos
    return None
