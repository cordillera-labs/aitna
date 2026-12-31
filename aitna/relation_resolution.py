from __future__ import annotations

from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple

from . import ast as A
from . import refgraph
from .picks import plain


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
    node: A.Node                       # the OVERRIDING statement (the replacer)
    replaced_kind: str
    replaced_joints: Tuple[str, ...] = ()
    replaced_node: A.Node = None       # the DEAD statement — where the diagnostic belongs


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
    # (part, attach node) — the attach target selects `on <X>` where X traces to a
    # raw CSG expression (a Bin). A Bin is by-value and takes NO dependency edge,
    # so the seat would silently not ride a later attach of the operands (D11.2:
    # the checker turns these into an error-with-steer).
    csg_host_attaches: List[Tuple[str, A.Node]] = field(default_factory=list)
    # (part, second joint node, joint names) — more than one by:-joint seats the
    # same part (a part carries exactly one seat; E-RESEAT class).
    multi_seat_joint_errors: List[Tuple[str, A.Node, Tuple[str, ...]]] = field(default_factory=list)
    # (part, stamp-call node, combinator head) — an attached part (surviving seat)
    # is ALSO referenced inside a body-combinator's `of {…}`/`of {…}` block, which
    # re-emits it UNSEATED per copy while the seated original remains. See the lint.
    stamped_attach_warnings: List[Tuple[str, A.Call, str]] = field(default_factory=list)


def _attach_host_parts(sd: A.ShapeDef, node, dm=None, _seen=None):
    """Host part(s) an attach target is structurally derived from, if any."""
    return {host for host, _port in _attach_host_ports(sd, node, dm, _seen)}


def _attach_host_ports(sd: A.ShapeDef, node, dm=None, _seen=None):
    """`(host part, port)` for each host an attach target is derived from. `port`
    is the first member read off the host (`arm.pad.origin` gives `pad`), or None
    when the target names the host itself. A port matters only for a host that is
    an instance: it says which of the instance's own parts the target sits on
    (`seat_expressions`, `port_anchor`)."""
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
            return {(node.id, None)}
        bound = dm.get(node.id)
        if bound is not None:
            return _attach_host_ports(sd, bound, dm, _seen)
        return set()
    if isinstance(node, A.At):
        return _attach_host_ports(sd, node.base, dm, _seen)
    if isinstance(node, A.FieldAcc):
        return {(host, port or node.name)
                for host, port in _attach_host_ports(sd, node.base, dm, _seen)}
    if isinstance(node, A.Call):
        if node.head == "frame":
            args = [node.named.get("origin", node.pos[0] if node.pos else None),
                    node.named.get("normal"), node.named.get("up")]
        elif node.head == "pivot":
            args = [node.pos[0] if node.pos else node.named.get("origin"),
                    node.named.get("about", node.named.get("normal"))]
        else:
            host = node.clause_expr.get("on") or node.clause_expr.get("from")
            return _attach_host_ports(sd, host, dm, _seen)
        hosts = set()
        for arg in args:
            hosts |= _attach_host_ports(sd, arg, dm, set(_seen))
        return hosts
    return set()


def seat_expressions(sd: A.ShapeDef) -> Dict[str, object]:
    """member -> the expression that says where it is mounted: the `to:` of its
    surviving `attach`, else the `to:` of its first surviving joint, else the host
    evidence of its distribution site (`grid(…) on S of {…}`). A joint is only a
    CANDIDATE: a joint on an axis or a path does not mount its part, and only the
    evaluated target says so (the caller keeps the joints that registered a host)."""
    rel = analyze_shape_relations(sd)
    out: Dict[str, object] = {}
    for part, rels in rel.by_part.items():
        live = [r for r in rels
                if (r.kind == "attach" and id(r.node) in rel.surviving_attach_ids)
                or (r.kind == "joint"
                    and r.joint_name in rel.surviving_joint_names)]
        live.sort(key=lambda r: r.kind != "attach")
        if live:
            out[part] = live[0].node.to
    lets = refgraph.letmap(sd)
    for st in sd.body:
        if isinstance(st, A.PartStmt) and st.name not in out:
            evidence = _site_evidence(st, lets)
            if evidence is not None:
                out[st.name] = evidence
    return out


def _attach_host_part(sd: A.ShapeDef, node, dm=None):
    hosts = sorted(_attach_host_parts(sd, node, dm))
    if len(hosts) == 1:
        return hosts[0]
    return None


def _traces_to_csg(sd: A.ShapeDef, node, dm, _seen=None):
    """Does an `on`/`from` clause HOST trace (through transparent Name hops) to a
    raw CSG expression? A named PART whose def is CSG is fine (the part name IS
    the edge); a bare Bin — inline or behind a `let` — is the D11.2 trap."""
    if node is None:
        return False
    if _seen is None:
        _seen = set()
    if isinstance(node, A.Bin):
        return True
    if isinstance(node, A.Pipe):
        return _traces_to_csg(sd, node.left, dm, _seen)
    if isinstance(node, A.Name):
        if node.id in _seen:
            return False
        _seen.add(node.id)
        if node.id in {s.name for s in sd.body if isinstance(s, A.PartStmt)}:
            return False
        bound = dm.get(node.id)
        return _traces_to_csg(sd, bound, dm, _seen) if bound is not None else False
    return False


def _csg_clause_hosts(sd: A.ShapeDef, node, dm, _out, _seen=None):
    """Collect every on/from clause in an attach target whose host traces to CSG."""
    if node is None or not isinstance(node, A.Node):
        return _out
    if isinstance(node, A.Call):
        host = node.clause_expr.get("on") or node.clause_expr.get("from")
        if host is not None and _traces_to_csg(sd, host, dm):
            _out.append(node)
    for c in refgraph.child_nodes(node):
        _csg_clause_hosts(sd, c, dm, _out, _seen)
    return _out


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


# The stamping heads that mount copies onto a named host via an `on` clause.
# `place` seats a FrameSet it is handed (no `on` host of its own), `map` never
# reads `on` (§F.5 of the seating-and-frame-consumers plan), and `chain` self-hosts
# its own copies tip-to-tail — none of the three has a host edge to register.
_STAMP_HOST_HEADS = ("grid", "linear", "ring", "radial", "scatter")


def _unwrap_stamp_call(node, lets):
    """Peel `A.At` / `A.FieldAcc` / `A.Pipe` wrappers and `let` names (`lets`, a
    `refgraph.letmap`) to the stamping `Call` underneath, if the statement's value is
    (or is built from) one — e.g. `part bank = (grid … on S of {…}) |> move(…)`
    still counts; the host is the stamp's, not the pipe's."""
    for _ in range(64):                 # a cyclic `let` must not hang the checker
        node = refgraph.follow(node, lets)
        if isinstance(node, A.At):
            node = node.base
        elif isinstance(node, A.FieldAcc):
            node = node.base
        elif isinstance(node, A.Pipe):
            node = node.left
        else:
            break
    return node


def stamped_host_parts(sd: A.ShapeDef, dm=None) -> Dict[str, set]:
    """part -> resolved host part(s), for PART statements defined by a stamping
    call (`grid`/`linear`/`ring`/`radial`/`scatter`) carrying an `on` clause.

    This is the surface-mount half of AF-2: `grid rows:3 cols:2 on (planar on
    frame …) of { bolt_hex }` bound as a part mounts a bank on a host and
    registers no `attach_parent` edge at all, so nothing resolves its host today.
    Reuses `_attach_hidden_host_parts` — the same opaque-wrapper walk `let`-hosted
    attach already uses — on the `on` clause's target."""
    if dm is None:
        dm = refgraph.defmap(sd)
    lets = refgraph.letmap(sd)
    out: Dict[str, set] = {}
    for st in sd.body:
        if not isinstance(st, A.PartStmt):
            continue
        call = _unwrap_stamp_call(st.expr, lets)
        if not (isinstance(call, A.Call) and call.head in _STAMP_HOST_HEADS):
            continue
        host = call.clause_expr.get("on")
        if host is None:
            continue
        hosts = _attach_hidden_host_parts(sd, host, dm)
        if hosts:
            out[st.name] = hosts
    return out


def _site_evidence(st: A.PartStmt, lets):
    """The expression a stamped part is laid out on, or None: the `on` clause of a
    stamping call, or the frames handed to `place`."""
    call = _unwrap_stamp_call(st.expr, lets)
    if not isinstance(call, A.Call):
        return None
    if call.head in _STAMP_HOST_HEADS:
        return call.clause_expr.get("on")
    if call.head == "place" and getattr(call, "pos", None):
        return call.pos[0]
    return None


def distribution_site_hosts(sd: A.ShapeDef, dm=None) -> Dict[str, str]:
    """part -> the SINGLE host part its distribution site mounts copies on.

    The IR records a surviving seat's host, and a distribution site is one
    producer of a seat (spec/aitna_asset_ir.md, "Seat hosts"): a stamping call
    with an `on` clause (`_STAMP_HOST_HEADS`), or a `place` handed frames laid
    on a host (its first positional argument is the host evidence). The walk is
    `_attach_hidden_host_parts`, the same walk `stamped_host_parts` uses. A
    site whose evidence names zero or several parts records nothing."""
    if dm is None:
        dm = refgraph.defmap(sd)
    lets = refgraph.letmap(sd)
    out: Dict[str, str] = {}
    for st in sd.body:
        if not isinstance(st, A.PartStmt):
            continue
        evidence = _site_evidence(st, lets)
        if evidence is None:
            continue
        hosts = _attach_hidden_host_parts(sd, evidence, dm)
        if len(hosts) == 1:
            out[st.name] = next(iter(hosts))
    return out


def seat_host_map(sd: A.ShapeDef) -> Dict[str, str]:
    """part -> the host of its recorded seat, over every STATIC seat producer:
    a surviving `attach`/seating joint first, else the distribution site's host
    (`distribution_site_hosts`). The instance-record overlay reads this map."""
    rel = analyze_shape_relations(sd)
    hosts = {p: h for p, h in rel.attach_parent.items() if h}
    for p, h in distribution_site_hosts(sd).items():
        hosts.setdefault(p, h)
    return hosts


def _body_combinator_calls(node, _out=None):
    """Every `Call` in `node` carrying an `of {…}`/`of {…}` block — a stamp /
    mirror / reflect combinator that re-emits its block body as INDEPENDENT copies.
    (Colon args like `finish … with:m` are named args, not blocks, so they never
    appear in `.blocks` — only true closure bodies do.)"""
    if _out is None:
        _out = []
    if node is None:
        return _out
    if isinstance(node, A.Call) and node.blocks:
        _out.append(node)
    for c in refgraph.child_nodes(node):
        _body_combinator_calls(c, _out)
    return _out


def attach_subject_names(sd: A.ShapeDef, shape_names=None) -> Dict[int, str]:
    """id(AttachStmt) → subject part name, covering ANONYMOUS instance
    subjects: an instance CALL (`attach beacon(dome_r:…) to:… by:foot`) or a
    bare SHAPE NAME with no part binding (`spin searchlight_head to:… by:foot`
    — the natural no-args spelling; declared members shadow shapes, so a part
    of the same name wins). The mint names after the shape head — `beacon`,
    then `beacon_2`, … in statement order, skipping every declared member
    name. The auto-name is an OUTPUT identity (parts dict / IR / manifest),
    not a source binding — to address an instance downstream (finish,
    selectors, `on`), bind it: `part b = beacon(…)`. Shared by the relation
    pass and the evaluator so the two can never disagree on identity;
    `shape_names` (the program's shape table) enables the bare-Name mint —
    without it a bare Name is always read as a part reference."""
    declared = {getattr(s, "name", None) for s in sd.body} - {None}
    taken = set(declared)
    out: Dict[int, str] = {}

    def auto(base):
        base = plain(base)      # the head can name a variant of a shape (`picks.py`)
        name, k = base, 1
        while name in taken:
            k += 1
            name = f"{base}_{k}"
        taken.add(name)
        return name

    for st in sd.body:
        if isinstance(st, A.AttachStmt):
            subj = st.shape
        elif isinstance(st, A.JointStmt) and getattr(st, "by", None) is not None:
            # a joint-as-mount (`by:` slot) seats its subject exactly like an
            # attach — same identity rules, incl. anonymous instance calls
            # (`spin turret(barrel_l:0.6) to:hp by:foot`).
            subj = st.of
        else:
            continue
        if isinstance(subj, A.Name):
            if subj.id not in declared and shape_names and subj.id in shape_names:
                out[id(st)] = auto(subj.id)      # bare shape-name mint
            else:
                out[id(st)] = subj.id
        elif isinstance(subj, A.Call) and subj.head:
            out[id(st)] = auto(subj.head)
    return out


def analyze_shape_relations(sd: A.ShapeDef) -> RelationAnalysis:
    """Resolve same-part attach/joint replacement for one shape body."""
    out = RelationAnalysis()
    dependents: Dict[str, set] = {}
    dm = refgraph.defmap(sd)
    subj_names = attach_subject_names(sd)

    for idx, st in enumerate(sd.body):
        if isinstance(st, A.JointStmt) and isinstance(st.on, A.Name):
            dependents.setdefault(st.on.id, set()).add(st.name)
        if isinstance(st, A.AttachStmt) and id(st) in subj_names:
            part = subj_names[id(st)]
            out.by_part.setdefault(part, []).append(
                RelationRecord(part, "attach", idx, st)
            )
            if _csg_clause_hosts(sd, st.to, dm, []):
                out.csg_host_attaches.append((part, st))
        elif isinstance(st, A.JointStmt) and (
                isinstance(st.of, A.Name) or id(st) in subj_names):
            part = st.of.id if isinstance(st.of, A.Name) else subj_names[id(st)]
            out.by_part.setdefault(part, []).append(
                RelationRecord(part, "joint", idx, st, joint_name=st.name)
            )
            if getattr(st, "by", None) is not None \
                    and _csg_clause_hosts(sd, st.to, dm, []):
                out.csg_host_attaches.append((part, st))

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
                        OverrideWarning(part, rec.node, "attach",
                                        replaced_node=active_attach.node)
                    )
                elif live_joints:
                    dead = tuple(j.joint_name for j in live_joints if j.joint_name)
                    out.dead_joint_names.update(dead)
                    out.override_warnings.append(
                        OverrideWarning(part, rec.node, "joint", dead,
                                        replaced_node=live_joints[0].node)
                    )
                    live_joints = []
                active_attach = rec
            else:
                if active_attach is not None:
                    out.dead_attach_ids.add(id(active_attach.node))
                    out.override_warnings.append(
                        OverrideWarning(part, rec.node, "attach",
                                        replaced_node=active_attach.node)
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

    # A joint-as-mount (`by:` slot) SEATS its part like an attach: it takes the
    # same host edge in the parenting graph (so its seat rides the host's final
    # placement and cycles are detected). A part may carry at most ONE seat —
    # a second by:-joint on the same part is the E-RESEAT class.
    for part, rels in out.by_part.items():
        seat_joints = [rec for rec in rels
                       if rec.kind == "joint"
                       and rec.joint_name in out.surviving_joint_names
                       and getattr(rec.node, "by", None) is not None]
        if not seat_joints:
            continue
        if len(seat_joints) > 1:
            out.multi_seat_joint_errors.append(
                (part, seat_joints[1].node,
                 tuple(r.joint_name for r in seat_joints)))
        if part not in out.attach_parent:
            rec = seat_joints[0]
            hosts = tuple(sorted(_attach_host_parts(sd, rec.node.to, dm)))
            if len(hosts) > 1:
                out.ambiguous_attach_errors.append((part, rec.node, hosts))
            out.attach_parent[part] = hosts[0] if len(hosts) == 1 else None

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

    # footgun: a part with a SURVIVING seat that is also referenced inside a
    # body-combinator (`mirror`/`ring`/… `of {…}`) — the stamp re-emits it unseated
    # at its local origin, the seated original stays, so copies duplicate/misplace.
    # (A part attached INSIDE the stamped sub-shape is NOT flagged: that attach is in
    # the sub-shape's own body, so it never becomes a surviving attach HERE.)
    subjects = set(out.attach_parent.keys())        # parts with a surviving attach
    if subjects:
        seen_pairs = set()
        for st in sd.body:
            expr = getattr(st, "expr", None)
            if expr is None or isinstance(st, A.AttachStmt):
                continue
            for call in _body_combinator_calls(expr):
                body_names: set = set()
                for clause in call.blocks.values():
                    body_names |= refgraph.refd_names(getattr(clause, "body", None))
                for s in sorted(subjects & body_names):
                    key = (s, id(call))
                    if key in seen_pairs:
                        continue
                    seen_pairs.add(key)
                    out.stamped_attach_warnings.append((s, call, call.head))
    return out
