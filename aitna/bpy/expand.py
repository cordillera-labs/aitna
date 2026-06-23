"""Instance expansion — desugar a jointed sub-shape replicated through a
combinator into ordinary per-copy parts/anchors/joints.

`part legs = place (ring count:4 radius:0.4) of { leg(swing: phase) }` where `leg`
is a sibling `shape` that owns joints expands, for each frame i, into a copy of
leg's parts/anchors/joints:
  - names namespaced + indexed   (leg__0__thigh, leg__0__hip, …)
  - leg's params bound to the instance's args (or defaults), with the copy index
    `i` baked to a literal
  - intra-leg references (a joint's of/on/to, exprs) rewritten to the copy names
  - the frame transform applied to each part/anchor (a ring frame is Z-rot +
    translate, emitted as `… |> rotz θ |> move pos`)

The result is a flat body of normal statements, so eval_shape / eval_joints /
eval_rig / coupled_drivers / build_rig all rig the copies with no further
changes — a sub-shape's rig becomes the parent's rig, replicated.

This runs in the EVAL path only (render/eval); the checker validates the parent
shape and the leg shape independently, so it does not need the expansion.
"""
import copy
import dataclasses
import math

from .. import ast as A

# combinators that lay down a FrameSet and stamp a closure body per frame
_STAMP_HEADS = {"place", "map", "ring", "radial", "linear", "grid"}
# sub-shape statements that become per-copy declarations (params are consumed by
# argument binding; animate/where/emit/import are shape-level, dropped on inline)
_INLINE = (A.LetStmt, A.FnStmt, A.PartStmt, A.AnchorStmt, A.SurfaceStmt, A.JointStmt)


def expand_instances(sd: A.ShapeDef, program=None, base_dir=None) -> A.ShapeDef:
    """Return `sd` with every jointed sub-shape instance expanded in place.
    Idempotent: a shape with no such instances is returned unchanged."""
    shapes = {s.name: s for s in (program or [])
              if isinstance(s, A.ShapeDef) and s is not sd}
    if not shapes:
        return sd
    new_body, changed = [], False
    for st in sd.body:
        rep = _expand_part(st, shapes, sd, program, base_dir)
        if rep is None:
            new_body.append(st)
        else:
            new_body.extend(rep)
            changed = True
    return dataclasses.replace(sd, body=new_body) if changed else sd


def _expand_part(st, shapes, sd, program, base_dir):
    if not isinstance(st, A.PartStmt) or not isinstance(st.expr, A.Call):
        return None
    call = st.expr
    if call.head not in _STAMP_HEADS:
        return None
    block = call.blocks.get("of") or call.blocks.get("with")
    if block is None:
        return None
    body = block.body
    sname = (body.head if isinstance(body, A.Call)
             else body.id if isinstance(body, A.Name) else None)
    sub = shapes.get(sname)
    if sub is None or not any(isinstance(s, A.JointStmt) for s in sub.body):
        return None                      # not a jointed sub-shape → leave as-is

    from .evaluator import Env, _file_scope          # lazy: avoid import cycle
    env = Env(sd, {}, base_dir=base_dir,
              outer=_file_scope(program, base_dir))
    frames = env._frames_for(call).frames

    idx_name = block.params[0][0] if block.params else None
    arg_exprs = dict(body.named) if isinstance(body, A.Call) else {}
    sparams = {s.name: s for s in sub.body if isinstance(s, A.ParamStmt)}
    decls = {s.name for s in sub.body if isinstance(s, _INLINE)}

    out = []
    for i, fr in enumerate(frames):
        prefix = f"{st.name}__{i}"
        rename = {nm: f"{prefix}__{nm}" for nm in decls}
        subst = {}
        for pn, pst in sparams.items():
            ae = arg_exprs.get(pn, pst.default)
            ae = ae if ae is not None else A.Num(val=0.0)
            if idx_name:                                # bake the copy index
                ae = _rewrite(ae, {}, {idx_name: A.Num(val=float(i))})
            subst[pn] = ae
        theta = math.atan2(fr.rot.m[4], fr.rot.m[0])
        pos = fr.pos
        for s in sub.body:
            if not isinstance(s, _INLINE):
                continue
            cl = _rewrite(s, rename, subst)
            # rename the declaration's OWN name (a plain string field, so the
            # generic Name/Call rewrite above doesn't touch it) to its copy name.
            if cl.name in rename:
                cl = dataclasses.replace(cl, name=rename[cl.name])
            if isinstance(cl, (A.PartStmt, A.AnchorStmt)):
                cl = dataclasses.replace(cl, expr=_pose(cl.expr, theta, pos))
            if isinstance(cl, A.JointStmt) and cl.dof_name:
                cl = dataclasses.replace(cl, dof_name=f"{prefix}__{cl.dof_name}")
            out.append(cl)
    return out


def _pose(expr, theta, pos):
    """Wrap a part/anchor RHS in the copy's frame transform (Z-rot + translate)."""
    e = expr
    if abs(theta) > 1e-9:
        e = A.Pipe(left=e, right=A.Call(head="rotz", pos=[A.Num(val=theta)]))
    if any(abs(c) > 1e-9 for c in pos):
        e = A.Pipe(left=e, right=A.Call(
            head="move", pos=[A.VecLit(items=[A.Num(val=pos[0]),
                                              A.Num(val=pos[1]),
                                              A.Num(val=pos[2])])]))
    return e


def _rewrite(node, rename: dict, subst: dict):
    """Deep-clone `node`, substituting Name→subtree (param binding) and renaming
    Name.id / Call.head (sub-shape local → namespaced copy name)."""
    if node is None:
        return None
    if isinstance(node, A.Name):
        if node.id in subst:
            return copy.deepcopy(subst[node.id])
        if node.id in rename:
            return dataclasses.replace(node, id=rename[node.id])
        return node
    if not dataclasses.is_dataclass(node):
        return node
    changes = {}
    if isinstance(node, A.Call) and node.head in rename:
        changes["head"] = rename[node.head]
    for f in dataclasses.fields(node):
        if f.name in ("line", "col") or f.name in changes:
            continue
        nv = _rewrite_val(getattr(node, f.name), rename, subst)
        changes[f.name] = nv
    return dataclasses.replace(node, **changes)


def _rewrite_val(v, rename, subst):
    if isinstance(v, A.Node):
        return _rewrite(v, rename, subst)
    if isinstance(v, list):
        return [_rewrite_val(x, rename, subst) for x in v]
    if isinstance(v, tuple):
        return tuple(_rewrite_val(x, rename, subst) for x in v)
    if isinstance(v, dict):
        return {k: _rewrite_val(x, rename, subst) for k, x in v.items()}
    return v
