from __future__ import annotations

from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple

from . import ast as A
from . import refgraph


@dataclass(frozen=True)
class RelationRecord:
    part: str
    kind: str
    index: int
    node: A.Node
    joint_name: Optional[str] = None


@dataclass(frozen=True)
class OverrideWarning:
    part: str
    node: A.Node
    replaced_kind: str
    replaced_joints: Tuple[str, ...] = ()


@dataclass
class RelationAnalysis:
    by_part: Dict[str, List[RelationRecord]] = field(default_factory=dict)
    attach_parent: Dict[str, Optional[str]] = field(default_factory=dict)
    ambiguous_attach_errors: List[Tuple[str, A.AttachStmt, Tuple[str, ...]]] = field(default_factory=list)
    opaque_attach_warnings: List[Tuple[str, A.AttachStmt, str]] = field(default_factory=list)
    surviving_attach_ids: set = field(default_factory=set)
    dead_attach_ids: set = field(default_factory=set)
    surviving_joint_names: set = field(default_factory=set)
    dead_joint_names: set = field(default_factory=set)
    blocked_attach_errors: List[Tuple[str, A.AttachStmt, Tuple[str, ...]]] = field(default_factory=list)
    override_warnings: List[OverrideWarning] = field(default_factory=list)
    attach_cycles: List[Tuple[str, ...]] = field(default_factory=list)


def _attach_host_parts(sd: A.ShapeDef, node, dm=None, _seen=None):
    """Host part(s) an attach target is structurally derived from, if any."""
    if node is None:
        return set()
    if dm is None:
        dm = refgraph.defmap(sd)
    if _seen is None:
        _seen = set()
    part_names = {s.name for s in sd.body if isinstance(s, A.PartStmt)}
    if isinstance(node, A.Name):
        if node.id in _seen:
            return set()
        _seen.add(node.id)
        if node.id in part_names:
            return {node.id}
        bound = dm.get(node.id)
        if bound is not None:
            return _attach_host_parts(sd, bound, dm, _seen)
        return set()
    if isinstance(node, A.At):
        return _attach_host_parts(sd, node.base, dm, _seen)
    if isinstance(node, A.FieldAcc):
        return _attach_host_parts(sd, node.base, dm, _seen)
    if isinstance(node, A.Call):
        if node.head == "frame":
            hosts = set()
            if "origin" in node.named:
                hosts |= _attach_host_parts(sd, node.named["origin"], dm, set(_seen))
            elif node.pos:
                hosts |= _attach_host_parts(sd, node.pos[0], dm, set(_seen))
            if "normal" in node.named:
                hosts |= _attach_host_parts(sd, node.named["normal"], dm, set(_seen))
            if "up" in node.named:
                hosts |= _attach_host_parts(sd, node.named["up"], dm, set(_seen))
            return hosts
        if node.head == "pivot":
            hosts = set()
            if node.pos:
                hosts |= _attach_host_parts(sd, node.pos[0], dm, set(_seen))
            elif "origin" in node.named:
                hosts |= _attach_host_parts(sd, node.named["origin"], dm, set(_seen))
            if "about" in node.named:
                hosts |= _attach_host_parts(sd, node.named["about"], dm, set(_seen))
            elif "normal" in node.named:
                hosts |= _attach_host_parts(sd, node.named["normal"], dm, set(_seen))
            return hosts
        host = node.clause_expr.get("on") or node.clause_expr.get("from")
        return _attach_host_parts(sd, host, dm, _seen)
    return set()


def _attach_host_part(sd: A.ShapeDef, node, dm=None):
    hosts = sorted(_attach_host_parts(sd, node, dm))
    if len(hosts) == 1:
        return hosts[0]
    return None


def _attach_hidden_host_parts(sd: A.ShapeDef, node, dm=None, _seen=None):
    """Host evidence reachable through opaque wrappers, used only for warnings."""
    if node is None:
        return set()
    if dm is None:
        dm = refgraph.defmap(sd)
    if _seen is None:
        _seen = set()
    part_names = {s.name for s in sd.body if isinstance(s, A.PartStmt)}
    if isinstance(node, A.Name):
        if node.id in _seen:
            return set()
        _seen.add(node.id)
        if node.id in part_names:
            return {node.id}
        bound = dm.get(node.id)
        return _attach_hidden_host_parts(sd, bound, dm, _seen) if bound is not None else set()
    if isinstance(node, A.At):
        return _attach_hidden_host_parts(sd, node.base, dm, _seen)
    if isinstance(node, A.FieldAcc):
        return _attach_hidden_host_parts(sd, node.base, dm, _seen)
    if isinstance(node, A.Call):
        if node.head in ("frame", "pivot"):
            return _attach_host_parts(sd, node, dm, set(_seen))
        hosts = set()
        for arg in node.pos:
            hosts |= _attach_hidden_host_parts(sd, arg, dm, set(_seen))
        for arg in node.named.values():
            hosts |= _attach_hidden_host_parts(sd, arg, dm, set(_seen))
        for arg in node.clause_expr.values():
            hosts |= _attach_hidden_host_parts(sd, arg, dm, set(_seen))
        return hosts
    return set()


def analyze_shape_relations(sd: A.ShapeDef) -> RelationAnalysis:
    """Resolve same-part attach/joint replacement for one shape body."""
    out = RelationAnalysis()
    dependents: Dict[str, set] = {}
    dm = refgraph.defmap(sd)

    for idx, st in enumerate(sd.body):
        if isinstance(st, A.JointStmt) and isinstance(st.on, A.Name):
            dependents.setdefault(st.on.id, set()).add(st.name)
        if isinstance(st, A.AttachStmt) and isinstance(st.shape, A.Name):
            out.by_part.setdefault(st.shape.id, []).append(
                RelationRecord(st.shape.id, "attach", idx, st)
            )
        elif isinstance(st, A.JointStmt) and isinstance(st.of, A.Name):
            out.by_part.setdefault(st.of.id, []).append(
                RelationRecord(st.of.id, "joint", idx, st, joint_name=st.name)
            )

    for part, rels in out.by_part.items():
        active_attach: Optional[RelationRecord] = None
        live_joints: List[RelationRecord] = []
        for rec in rels:
            if rec.kind == "attach":
                blocking = tuple(sorted(
                    j.joint_name for j in live_joints if j.joint_name and dependents.get(j.joint_name)
                ))
                if blocking:
                    out.blocked_attach_errors.append((part, rec.node, blocking))
                    out.dead_attach_ids.add(id(rec.node))
                    continue
                if active_attach is not None:
                    out.dead_attach_ids.add(id(active_attach.node))
                    out.override_warnings.append(
                        OverrideWarning(part, rec.node, "attach")
                    )
                elif live_joints:
                    dead = tuple(j.joint_name for j in live_joints if j.joint_name)
                    out.dead_joint_names.update(dead)
                    out.override_warnings.append(
                        OverrideWarning(part, rec.node, "joint", dead)
                    )
                    live_joints = []
                active_attach = rec
            else:
                if active_attach is not None:
                    out.dead_attach_ids.add(id(active_attach.node))
                    out.override_warnings.append(
                        OverrideWarning(part, rec.node, "attach")
                    )
                    active_attach = None
                live_joints.append(rec)
        if active_attach is not None:
            out.surviving_attach_ids.add(id(active_attach.node))
        out.surviving_joint_names.update(
            j.joint_name for j in live_joints if j.joint_name is not None
        )
    for part, rels in out.by_part.items():
        for rec in rels:
            if rec.kind == "attach" and id(rec.node) in out.surviving_attach_ids:
                hosts = tuple(sorted(_attach_host_parts(sd, rec.node.to, dm)))
                if len(hosts) > 1:
                    out.ambiguous_attach_errors.append((part, rec.node, hosts))
                out.attach_parent[part] = hosts[0] if len(hosts) == 1 else None
                if not hosts:
                    hidden = tuple(sorted(_attach_hidden_host_parts(sd, rec.node.to, dm)))
                    if len(hidden) == 1:
                        out.opaque_attach_warnings.append((part, rec.node, hidden[0]))
                break

    # detect surviving attach ancestry cycles
    for part in out.attach_parent:
        chain, seen, cur = [], {}, part
        while cur in out.attach_parent:
            if cur in seen:
                cyc = tuple(chain[seen[cur]:] + [cur])
                if cyc not in out.attach_cycles:
                    out.attach_cycles.append(cyc)
                break
            seen[cur] = len(chain)
            chain.append(cur)
            nxt = out.attach_parent.get(cur)
            if nxt is None:
                break
            cur = nxt
    return out
