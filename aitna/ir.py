"""Canonical asset IR — the backend-neutral compiled form of one Aitna shape.

This module is the public boundary between the compiler (parse → check → eval)
and every backend (Blender realizer, GLB export, a browser/three.js viewer).
See `references/aitna_asset_ir.md` for the contract; the short version:

- `compile_ir(sd, …) → AssetIR` produces the canonical, fully-resolved asset:
  parts (with their Geo payloads), the expanded joint tree, instance
  boundaries, typed relationship edges, material targets, animation channels,
  and the driver fan-out. Everything a backend needs is IN the IR — a lowering
  may rename/serialize/adapt but must never infer ownership, invent parentage,
  or repair structure (projection is pure export).
- Node identity is the GRAPH-LOCAL name: instance members keep the `::`
  boundary marker (`cleats::3::run`). The flat `__` spelling used by exports is
  a *projection* (`flat_name`), not the identity.
- `asset_to_json` / `asset_from_json` are the versioned JSON wire format
  (`{"aitna_ir": 1, …}`); `geo_to_json` / `geo_from_json` are the generic codec
  for `aitna.bpy.geo` value trees (Mat4, all Geo/appearance dataclasses).

Pure Python, no bpy: importable in any runtime (CLI, tests, a web service).
"""
from __future__ import annotations

import dataclasses
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple

from . import ast as A
from .bpy import geo as G

IR_VERSION = 1

# ---------------------------------------------------------------------------
#  Stable ids
# ---------------------------------------------------------------------------
# A node id is its graph-local name: authored name segments joined by the
# instance-boundary marker `::` (combinator copy indices live INSIDE segments,
# e.g. `legs__0__hip` harvested through instance `walker` → `walker::legs__0__hip`).
# Ids are name-derived, so they survive statement reordering; they change only
# when the author renames the part/joint or the copy index changes.

ID_SEP = "::"


def id_path(node_id: str) -> Tuple[str, ...]:
    """The id's structured segments (instance boundaries split out)."""
    return tuple(node_id.split(ID_SEP))


def flat_name(node_id: Optional[str]) -> Optional[str]:
    """PROJECTION: the flat namespaced spelling used by file exports (GLB node
    names etc.). Lossy — `__` can collide with authored names — which is exactly
    why it is not the identity."""
    return node_id.replace(ID_SEP, "__") if isinstance(node_id, str) else node_id


# ---------------------------------------------------------------------------
#  Canonical node records
# ---------------------------------------------------------------------------
@dataclass
class PartNode:
    id: str                              # graph-local name (identity)
    geo: Any = None                      # the part's Geo value tree (geo.py nodes)
    owner: Optional[str] = None          # deepest joint that moves this part
    attach_parent: Optional[str] = None  # host part of a surviving attach relation
    instance: Optional[str] = None       # owning InstanceNode id (None = direct part)


@dataclass
class JointNode:
    id: str
    kind: str                            # hinge / slide / travel
    part: Optional[str] = None           # the part this joint actuates
    parent: Optional[str] = None         # articulated parent joint (None = world)
    pivot: Tuple[float, ...] = (0.0, 0.0, 0.0)
    axis: Tuple[float, ...] = (0.0, 0.0, 1.0)            # travel: rest tangent
    rest: float = 0.0                    # actuated DOF magnitude at compile params
    dof: Optional[str] = None            # the DOF's channel name (None = uncoupled)
    dof_kind: Optional[str] = None
    domain: Optional[Tuple[float, float]] = None
    cyclic: bool = False
    drivers: Tuple[str, ...] = ()        # params that actuate this joint
    path: Optional[List[Tuple[float, ...]]] = None       # travel: sampled curve


@dataclass
class InstanceNode:
    id: str                              # the instancing part's name
    parent_part: Optional[str] = None    # host part it attaches to (if any)
    parent_joint: Optional[str] = None   # joint whose motion carries the instance


@dataclass
class EdgeRec:
    """One typed relationship. Kinds today: attach, part-owner, joint-parent,
    instance-parent, instance-part, instance-root-joint, instance-joint-parent."""
    kind: str
    child: str
    parent: Optional[str] = None
    part: Optional[str] = None
    host_part: Optional[str] = None


@dataclass
class ChannelRec:
    """One `animate` channel."""
    name: str
    mode: str = ""
    domain: Optional[Tuple[float, float]] = None
    period: Optional[float] = None
    ease: Optional[str] = None           # ease LABEL (wire form; callables don't wire)


@dataclass
class AssetIR:
    shape: str
    source: Optional[str] = None                       # provenance: source file path
    param_values: Dict[str, float] = field(default_factory=dict)   # compile-time binding
    params: Dict[str, dict] = field(default_factory=dict)          # declared param metas
    channels: List[ChannelRec] = field(default_factory=list)
    drivers: Dict[str, List[str]] = field(default_factory=dict)    # param -> [joint id]
    parts: List[PartNode] = field(default_factory=list)
    joints: List[JointNode] = field(default_factory=list)
    instances: List[InstanceNode] = field(default_factory=list)
    edges: List[EdgeRec] = field(default_factory=list)
    finishes: List[G.Finish] = field(default_factory=list)
    skips: List[str] = field(default_factory=list)     # diagnostics: parts skipped non-strict

    def part(self, node_id: str) -> Optional[PartNode]:
        return next((p for p in self.parts if p.id == node_id), None)

    def joint(self, node_id: str) -> Optional[JointNode]:
        return next((j for j in self.joints if j.id == node_id), None)


# ---------------------------------------------------------------------------
#  Geo value codec — generic over every dataclass in aitna.bpy.geo
# ---------------------------------------------------------------------------
_GEO_TYPES: Dict[str, type] = {
    name: obj for name, obj in vars(G).items()
    if dataclasses.is_dataclass(obj) and isinstance(obj, type)
}


def geo_to_json(v: Any) -> Any:
    """Encode a geo.py value tree (Geo nodes, Mat4, MaterialDef/Finish, plain
    scalars/tuples/lists/dicts/sets) to JSON-ready data. Tagged nodes carry their
    type in "$". Unknown object types raise — no silent junk on the wire."""
    if v is None or isinstance(v, (bool, int, float, str)):
        return v
    if isinstance(v, G.Mat4):
        return {"$": "Mat4", "m": [float(x) for x in v.m]}
    if dataclasses.is_dataclass(v) and type(v).__name__ in _GEO_TYPES:
        out = {"$": type(v).__name__}
        for f in dataclasses.fields(v):
            out[f.name] = geo_to_json(getattr(v, f.name))
        return out
    if isinstance(v, dict):
        return {str(k): geo_to_json(x) for k, x in v.items()}
    if isinstance(v, (set, frozenset)):
        return sorted(geo_to_json(x) for x in v)
    if isinstance(v, (list, tuple)):
        return [geo_to_json(x) for x in v]
    raise TypeError(f"geo_to_json: unencodable {type(v).__name__}: {v!r}")


def geo_from_json(v: Any) -> Any:
    """Decode geo_to_json output. Numeric arrays become tuples (Vec and friends);
    other arrays stay lists. Unknown "$" tags raise; unknown FIELDS on a known tag
    are ignored (forward compatibility within a wire version)."""
    if v is None or isinstance(v, (bool, int, float, str)):
        return v
    if isinstance(v, dict):
        tag = v.get("$")
        if tag == "Mat4":
            return G.Mat4(list(v["m"]))
        if tag is not None:
            cls = _GEO_TYPES.get(tag)
            if cls is None:
                raise ValueError(f"geo_from_json: unknown node tag {tag!r}")
            names = {f.name for f in dataclasses.fields(cls)}
            kw = {k: geo_from_json(x) for k, x in v.items() if k in names}
            obj = cls(**kw)
            if isinstance(obj, G.Finish) and isinstance(obj.target, list):
                obj.target = tuple(obj.target)      # target is a tagged tuple by contract
            return obj
        return {k: geo_from_json(x) for k, x in v.items()}
    if isinstance(v, list):
        if v and all(isinstance(x, (int, float)) and not isinstance(x, bool) for x in v):
            return tuple(v)
        return [geo_from_json(x) for x in v]
    raise ValueError(f"geo_from_json: unexpected {type(v).__name__}")


# ---------------------------------------------------------------------------
#  Compiler → canonical IR
# ---------------------------------------------------------------------------
def compile_ir(sd: A.ShapeDef, params: Optional[Dict[str, float]] = None, program=None,
               base_dir=None, strict: bool = False,
               source: Optional[str] = None) -> AssetIR:
    """Compile one shape to its canonical asset IR at `params` (build-time param
    binding; omitted params take their declared defaults).

    Built from the evaluator's PRE-projection assembly graph, so instance members
    keep their `::` graph-local identity. This function is the supported boundary;
    the evaluator's `_AssemblyGraph` is compiler-internal scratch state."""
    from .bpy import evaluator as E

    params = dict(params or {})
    skips_before = len(E.EVAL_SKIPS)
    graph = E._assembly_graph_with_instances(sd, params, program, base_dir,
                                             strict=strict)
    skips = [f"{shape}:{part}: {msg}"
             for shape, part, msg in E.EVAL_SKIPS[skips_before:]]

    inst_of = {e.child: e.parent for e in graph.assembly_edges
               if e.kind == "instance-part"}
    owner = graph.assembly_part_owner
    parts = [PartNode(id=n, geo=g, owner=owner.get(n),
                      attach_parent=graph.attach_parent.get(n),
                      instance=inst_of.get(n))
             for n, g in graph.assembly_parts]

    def _vec(x):
        return tuple(float(c) for c in x)

    joints = []
    for j in graph.assembly_joints:
        dom = j.get("domain")
        joints.append(JointNode(
            id=j["name"], kind=j["kind"], part=j.get("part"),
            parent=j.get("parent"), pivot=_vec(j["pivot"]), axis=_vec(j["axis"]),
            rest=float(j.get("dof_value", 0.0) or 0.0), dof=j.get("dof") or None,
            dof_kind=j.get("dof_kind") or None,
            domain=(float(dom[0]), float(dom[1])) if dom is not None else None,
            cyclic=bool(j.get("cyclic")),
            drivers=tuple(sorted(j.get("drivers", ()))),
            path=[_vec(p) for p in j["path"]] if j.get("path") is not None else None,
        ))

    drivers: Dict[str, List[str]] = {}
    for j in joints:
        for d in j.drivers:
            drivers.setdefault(d, []).append(j.id)

    elabel = {st.name: E._ease_label(st.ease)
              for st in sd.body if isinstance(st, A.AnimateStmt)}
    channels = []
    for a in E.shape_animations(sd, program, base_dir):
        dom = a.get("domain")
        channels.append(ChannelRec(
            name=a["name"], mode=a.get("mode", ""),
            domain=(float(dom[0]), float(dom[1])) if dom is not None else None,
            period=a.get("period"), ease=elabel.get(a["name"]) or None,
        ))

    return AssetIR(
        shape=sd.name, source=source, param_values=params,
        params={n: dict(m) for n, m in E.shape_params(sd).items()},
        channels=channels, drivers=drivers, parts=parts, joints=joints,
        instances=[InstanceNode(id=i.name, parent_part=i.parent_part,
                                parent_joint=i.parent_joint)
                   for i in graph.assembly_instances],
        edges=[EdgeRec(kind=e.kind, child=e.child, parent=e.parent,
                       part=e.part, host_part=e.host_part)
               for e in graph.assembly_edges],
        finishes=list(graph.assembly_finishes),
        skips=skips,
    )


# ---------------------------------------------------------------------------
#  Wire format
# ---------------------------------------------------------------------------
def asset_to_json(ir: AssetIR) -> dict:
    """The versioned JSON wire form. Everything geo_to_json can carry, plus the
    asset envelope. Deterministic for a given compile (no timestamps, no ids
    invented at serialization time)."""
    def rec(x):
        d = {}
        for f in dataclasses.fields(x):
            d[f.name] = geo_to_json(getattr(x, f.name))
        return d

    return {
        "aitna_ir": IR_VERSION,
        "shape": ir.shape,
        "source": ir.source,
        "param_values": {k: float(v) for k, v in ir.param_values.items()},
        "params": geo_to_json(ir.params),
        "channels": [rec(c) for c in ir.channels],
        "drivers": {k: list(v) for k, v in sorted(ir.drivers.items())},
        "parts": [rec(p) for p in ir.parts],
        "joints": [rec(j) for j in ir.joints],
        "instances": [rec(i) for i in ir.instances],
        "edges": [rec(e) for e in ir.edges],
        "finishes": [geo_to_json(f) for f in ir.finishes],
        "skips": list(ir.skips),
    }


def _rec_from(cls, d: dict):
    names = {f.name for f in dataclasses.fields(cls)}
    return cls(**{k: geo_from_json(v) for k, v in d.items() if k in names})


def asset_from_json(data: dict) -> AssetIR:
    v = data.get("aitna_ir")
    if v != IR_VERSION:
        raise ValueError(f"asset_from_json: wire version {v!r}, expected {IR_VERSION}")

    def fix_joint(j: JointNode) -> JointNode:
        if isinstance(j.drivers, list):
            j.drivers = tuple(j.drivers)
        if j.path is not None and isinstance(j.path, tuple):
            j.path = list(j.path)     # single-point path decoded as bare tuple
        elif isinstance(j.path, list):
            j.path = [tuple(p) if isinstance(p, list) else p for p in j.path]
        return j

    return AssetIR(
        shape=data["shape"],
        source=data.get("source"),
        param_values=dict(data.get("param_values", {})),
        params=geo_from_json(data.get("params", {})),
        channels=[_rec_from(ChannelRec, c) for c in data.get("channels", [])],
        drivers={k: list(v) for k, v in data.get("drivers", {}).items()},
        parts=[_rec_from(PartNode, p) for p in data.get("parts", [])],
        joints=[fix_joint(_rec_from(JointNode, j)) for j in data.get("joints", [])],
        instances=[_rec_from(InstanceNode, i) for i in data.get("instances", [])],
        edges=[_rec_from(EdgeRec, e) for e in data.get("edges", [])],
        finishes=[geo_from_json(f) for f in data.get("finishes", [])],
        skips=list(data.get("skips", [])),
    )
