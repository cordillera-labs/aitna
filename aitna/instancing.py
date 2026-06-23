"""Shared STRUCTURAL facts about rigged instancing — the single source of truth
both the checker (geometry-free validation) and the evaluator (value-level
instancing) consult, so they cannot drift on "what is a rigged-instance body."

They drifted once: the value-lift made the evaluator accept any closure body that
evaluates to a `Group{rig}` (a bare sub-shape ref, OR one posed by rig-preserving
pipes / wrapped in a block), while the checker still hard-errored those forms.
Routing both through `shape_ref` + `peel_transforms` keeps them in step.

Pure AST — NO bpy, NO evaluation (the checker must stay geometry-free)."""
from __future__ import annotations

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
