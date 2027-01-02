"""Canonical asset IR — the backend-neutral compiled form of one Aitna shape.

This module is the public boundary between the compiler (parse → check → eval)
and every backend (Blender realizer, GLB export, a browser/three.js viewer).
See `spec/aitna_asset_ir.md` for the contract; the short version:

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
  (`{"aitna_ir": 1, "aitna_ir_minor": 0, …}` — major.minor, see IR_MAJOR/IR_MINOR);
  `geo_to_json` / `geo_from_json` are the generic codec
  for `aitna.bpy.geo` value trees (Mat4, all Geo/appearance dataclasses).

Pure Python, no bpy: importable in any runtime (CLI, tests, a web service).
"""
from __future__ import annotations

import copy
import dataclasses
import os
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple

from . import ast as A
from . import exactnum as _XN
from . import clips, vocab
from .picks import plain
from .bpy import geo as G

# The frame-basis selectors (`_ev_FieldAcc`, evaluator.py): each names ONE axis of
# a Frame, so the mount stays the frame the selector reads.
_BASIS_SELECTORS = ("normal", "axis", "up", "right")

# Wire version is major.minor (glTF-style). MAJOR bumps on a BREAKING change
# (a field renamed / removed / re-typed, or a semantic change) — a reader rejects
# a wire whose major differs from its own. MINOR bumps on an ADDITIVE change (a
# new OPTIONAL field) — a reader of the same major accepts ANY minor and ignores
# fields it does not know, so a newer producer stays readable by an older consumer
# (the IDE, the server, and the wasm build move on different cadences). `aitna_ir`
# stays the major integer for backward compatibility; the minor rides alongside.
# v2 (DECISIONS 8c88f54): `finishes` now carries EVERY finish painting the
# assembly — the shape's OWN direct/composition-site finishes AND propagated
# instanced ones — not just harvested-instance ones. MAJOR because a decoder that
# re-derives the shape's own finishes from source (the old realizer/IDE) would
# double-count against a v2 wire; it must reject, not mis-render.
# v3 (DECISIONS "The wire carries pieces only; the canonical sampler is spec
# text", 2026-08-02): `JointNode.path` — a sampled 49-point polyline — is GONE,
# replaced by `JointNode.path_pieces`, the travel rail's EXACT curve in world
# space (a list of geo `Line`/`Arc`/`QuadBez`/`Cubic` pieces). MAJOR because the
# field is removed: a v2 reader given a v3 wire finds no `path`, and
# `rigmath.joint_local` then poses the travel joint at the IDENTITY — the part
# silently sits at the shape origin instead of on its rail. That is exactly the
# "must reject, not mis-render" case the v2 note below records, so the reader
# must reject on the major.
# v4 (texture-sort plan §8, R16; DECISIONS "IR 4.0 is ONE release commit"): five
# incompatible changes ship together as the first 4.0 emission. (1) R10: the
# MaterialDef key `base_color` is `base_colour` and the TextureDef key `colors` is
# `colours`, the same words as the source keys. (2) A new node `TexOp`
# (`{"$": "TexOp", "op": "mix", "args": [a, b, m]}`) carries a composed texture.
# (3) An image TextureDef carries `decode` (`srgb` | `linear`, R15) and `filter`
# (`linear` | `nearest`, R6). (4) A MaterialDef channel the author did not state
# is `null` (`∅`, plan §6); a consumer fills it with `geo.complete`. (5) An `Xf`
# that PLACES its child (an instance pose, an attach seat, a stamper copy)
# carries `"place": true` (R13, R18). MAJOR because a 3.x reader would read none
# of them correctly: it would drop a `TexOp` channel, ignore a decode, misread a
# `null` channel, and texture a placed copy in the wrong space. It must reject,
# not mis-render. `migrate_wire` upgrades a 3.x wire to 4.0 on request.
# v5 (texture-sort plan step 2, §8 "After 4.0"): `TexOp` gains six operations —
# `mul`, `add` and `sub` (the lifted `*`, `+`, `-`, args [a, b]) and
# `smoothstep`, `clamp` and `remap` (args [t, lo, hi]). A 4.0 reader REFUSES a
# `TexOp` whose `op` it does not know, so a 4.0 reader cannot accept any minor
# that holds one: a new operation takes a new major (`aitna_asset_ir.md`,
# "Texture and material values"). No other field changes, so a 4.0 wire IS a
# 5.0 wire under a new header, and `migrate_wire` upgrades 3.x and 4.x alike.
# v6 (`W-ZFIGHT` Part 2, the exact value layer; DECISIONS "The value layer is
# EXACT; a float is a lowering"): an exact value is a tagged expression over the
# closed node set of opsem §7.1. A `Mat4` writes its CHAIN of factors (`x`) in
# place of its entries (`m`), a prim's params, an extrude's height and a
# revolve's angle write their exact values, `param_values` writes a rational
# string, and a joint or an anchor carries its exact record `x` beside its
# lowering (ruling Q16). MAJOR because `Xf` changes meaning: a 5.x reader would
# read no matrix. A 5.x wire IS valid 6.0 content (every number is an INEXACT
# f64 and a `Mat4` keeps `m`), so `migrate_wire` changes only its header.
# v7 (`loft([a, b, c])`; DECISIONS "A loft through three or more sections is
# smooth"): a new geo node `LoftN` holds the sections of such a loft, their matched
# exact curves and `ruled`. MAJOR because a 6.x reader cannot draw the node. No other
# field changes, so a 6.0 wire IS a 7.0 wire under a new header.
# v8 (patterns in a frame): a pattern leaf
# holds `frame` and `stretch`, `pattern` has the word `rings`, and `TexOp` has the
# operation `phase` (`aitna_asset_ir.md`, "Texture and material values"). MAJOR because
# a 7.x reader ignores the two keys and reads `rings` as `gradient`: it draws a wrong
# surface and reports nothing. A 7.0 wire IS an 8.0 wire under a new header.
# v9 is MAJOR because an 8.x reader ignores the new keys, draws the file wrong and gives no message.
# An 8.x wire IS a 9.0 wire under a new header, but for the owner of a finish target.
# - The travel rail of a copy (AF-39): the geometry of a part on the carriage of a posed
#   instance no longer holds the pose, and a `travel` joint has the keys `rail_turn` and
#   `rail_uneven`. An 8.x reader rolls the carriage of a turned copy wrongly.
# - `sweep(…, scale:, twist:, up:)`: a `Sweep` holds `law`, `up`, `start` and `end`, and with no `up`
#   it stands in the frame law (`frame_law.py`). An 8.x reader draws a straight section with another roll.
# - `bend(…, along:)`: the node `Bend`, which an 8.x reader cannot draw.
# - The faces of each copy (AF-235): a `normal` region of a finish holds `copies`, one
#   direction for each copy of an array, and `of`, the name of the target. An 8.x reader paints
#   each copy by the direction of the first one.
# - The owner of a finish target is the id of the part (AF-431): it had another spelling for a
#   shape inside a shape. `migrate_wire` repairs that.
# - `domain` of a joint that a formula drives holds the exact range, where it is known (AF-433).
# - The mark kind `region`, a decal of any flat shape, which an 8.x reader draws as a rectangle.
# - An `Arc` in `path_pieces` can also be an ellipse (AF-306), whose speed is not constant. An 8.x
#   reader puts the follower at a wrong place of the curve.
# - The mark keys `sticker` and `cells`, a decal on a cone, a sphere or a tube. An 8.x reader draws
#   it flat.
# v10 is MAJOR for the same reason.
# - The sharp corners of a sweep: a `Sweep` holds `corners` and `pivot`. A 9.x reader ignores them and
#   draws the corner with a narrow section (AF-523). A 9.x wire IS a 10.0 wire under a new header.
IR_MAJOR = 10
IR_MINOR = 0   # 10.0: BREAKING — the corners of a `Sweep`, above.
#              9.0: BREAKING — the travel rail and the faces of a copy, the fields of `Sweep`, the finish targets and a decal of any flat shape, above.
# 8.1: optional keys that change no picture: `density` of a material, `covers` of a finish, `breaks`.
#              8.0: BREAKING — the frame, `rings` and `phase` of a pattern, above.
#              7.0: BREAKING — the node `LoftN` above.
#              6.0: BREAKING — the exact value layer above.
#              5.0: BREAKING — the six `TexOp` operations above.
#              4.0: BREAKING — the five texture-sort changes above (R16).
#              3.2: additive — a SOLITARY relief's `MeshData` carries per-face
#              `spans`, and a relief-sugar finish TARGET carries the relief
#              statement's span in the same field. The identity the opsem §3.9
#              names now rides the wire (`spec/aitna_asset_ir.md` § "Relief
#              identity"). Forward-compatible: an older reader that ignores
#              `spans` sees the same verts and faces it saw before.
#              3.1: additive — a geo `MaterialDef` carries `mid`, the material
#              IDENTITY token (`spec/aitna_asset_ir.md` § "Material identity").
#              A backend partitions the finishes by it and derives the GLB slot
#              names from that partition. Forward-compatible: an older reader
#              ignores the field and falls back to its own identity rule.
#              3.0: BREAKING — `JointNode.path` (sampled polyline) removed;
#              `JointNode.path_pieces` (exact curve, world space) added. A
#              reader samples it by the CANONICAL law of spec
#              `aitna_operational_semantics.md` §3.7.1 to recover a polyline.
#              2.2: additive — AnchorNode gains the region payload
#              (`kind='region'` + nullable `region_form/region_host/region_u0/
#              region_u1/region_v0/region_v1`): a Surface-valued anchor now
#              emits a node. Forward-compatible: older readers ignore the new
#              fields and read the row as its centre frame.
#              2.1: additive — geo Bevel nodes now carry a `segments` field
#              (author-set cut count; default 1). Forward-compatible: older
#              readers ignore the new field.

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
class SourceRef:
    """Source-level provenance for one authored declaration."""
    path: Optional[str] = None
    line: int = 0
    col: int = 0
    end_line: int = 0
    end_col: int = 0
    kind: str = ""
    name: str = ""


@dataclass
class PartNode:
    id: str                              # graph-local name (identity)
    geo: Any = None                      # the part's Geo value tree (geo.py nodes)
    owner: Optional[str] = None          # deepest joint that moves this part
    attach_parent: Optional[str] = None  # host part of a surviving attach relation
    instance: Optional[str] = None       # owning InstanceNode id (None = direct part)
    placement_target: Optional[str] = None
    placement_kind: Optional[str] = None
    placement_anchor_kind: Optional[str] = None
    placement_value: Optional[Any] = None
    placement_basis_u: Optional[Tuple[float, ...]] = None
    placement_basis_v: Optional[Tuple[float, ...]] = None
    placement_origin_x_source_ref: Optional[SourceRef] = None
    placement_origin_y_source_ref: Optional[SourceRef] = None
    placement_origin_z_source_ref: Optional[SourceRef] = None
    placement_normal_x_source_ref: Optional[SourceRef] = None
    placement_normal_y_source_ref: Optional[SourceRef] = None
    placement_normal_z_source_ref: Optional[SourceRef] = None
    placement_up_x_source_ref: Optional[SourceRef] = None
    placement_up_y_source_ref: Optional[SourceRef] = None
    placement_up_z_source_ref: Optional[SourceRef] = None
    placement_x_source_ref: Optional[SourceRef] = None
    placement_y_source_ref: Optional[SourceRef] = None
    placement_z_source_ref: Optional[SourceRef] = None
    rotate_x_source_ref: Optional[SourceRef] = None
    rotate_y_source_ref: Optional[SourceRef] = None
    rotate_z_source_ref: Optional[SourceRef] = None
    scale_kind: Optional[str] = None
    scale_source_ref: Optional[SourceRef] = None
    scale_x_source_ref: Optional[SourceRef] = None
    scale_y_source_ref: Optional[SourceRef] = None
    scale_z_source_ref: Optional[SourceRef] = None
    source_ref: Optional[SourceRef] = None
    placement_source_ref: Optional[SourceRef] = None


@dataclass
class JointNode:
    id: str
    kind: str                            # hinge / slide / travel
    part: Optional[str] = None           # the part this joint actuates
    parent: Optional[str] = None         # articulated parent joint (None = world)
    mount: Optional[str] = None          # direct named anchor this joint mounts to
    mount_kind: Optional[str] = None     # anchor / pivot / frame / ...
    mount_value: Optional[Any] = None    # sampled mount parameter(s), e.g. t or (u,v)
    mount_basis_u: Optional[Tuple[float, ...]] = None   # world delta per +1 param-u / +1 t
    mount_basis_v: Optional[Tuple[float, ...]] = None   # world delta per +1 param-v
    mount_origin_x_source_ref: Optional[SourceRef] = None
    mount_origin_y_source_ref: Optional[SourceRef] = None
    mount_origin_z_source_ref: Optional[SourceRef] = None
    mount_normal_x_source_ref: Optional[SourceRef] = None
    mount_normal_y_source_ref: Optional[SourceRef] = None
    mount_normal_z_source_ref: Optional[SourceRef] = None
    mount_up_x_source_ref: Optional[SourceRef] = None
    mount_up_y_source_ref: Optional[SourceRef] = None
    mount_up_z_source_ref: Optional[SourceRef] = None
    mount_axis_x_source_ref: Optional[SourceRef] = None
    mount_axis_y_source_ref: Optional[SourceRef] = None
    mount_axis_z_source_ref: Optional[SourceRef] = None
    pivot: Tuple[float, ...] = (0.0, 0.0, 0.0)
    axis: Tuple[float, ...] = (0.0, 0.0, 1.0)            # travel: rest tangent
    rest: float = 0.0                    # actuated DOF magnitude at compile params
    dof: Optional[str] = None            # the DOF's channel name (None = uncoupled)
    dof_kind: Optional[str] = None
    domain: Optional[Tuple[float, float]] = None
    cyclic: bool = False
    drivers: Tuple[str, ...] = ()        # params that actuate this joint
    # travel: the rail's EXACT curve in WORLD space — an ordered list of geo
    # pieces (`Line` / `Arc` / `QuadBez` / `Cubic`), never a sampled polyline
    # and never a declared sample count (wire 3.0). A pose reads this curve
    # exactly (`curve.PathRead`). A reader that needs one agreed polyline takes the CANONICAL sampling of spec §3.7.1
    # (`curve.sample_pieces`).
    path_pieces: Optional[List[Any]] = None
    # travel: the rotation that the pose of an instance gave to the rail, nine numbers
    # row by row (a quarter turn is exact in a matrix). The carriage keeps its roll in the turned frame
    # (`rigmath.travel_turn`). None for no rotation, and the wire then has no key.
    rail_turn: Optional[Tuple[float, ...]] = None
    # travel: a pose scaled a rail that bends, and not by one factor. What the carriage
    # holds is then right at the rest pose alone (`W-RAIL-SCALE`). The wire has the key
    # only when it is true.
    rail_uneven: bool = False
    source_ref: Optional[SourceRef] = None
    mount_source_ref: Optional[SourceRef] = None
    # IR 6.0 (`W-ZFIGHT` Part 2): the EXACT pivot, axis and rest, beside their
    # lowering in `pivot` / `axis` / `rest` (ruling Q16). The exact members
    # only; None when none is exact. The wire writes it as `x` on 6.0 only.
    x: Optional[dict] = None


@dataclass
class AnchorNode:
    id: str
    kind: str                            # point / axis / frame / region
    origin: Tuple[float, ...] = (0.0, 0.0, 0.0)
    axis: Optional[Tuple[float, ...]] = None
    up: Optional[Tuple[float, ...]] = None
    right: Optional[Tuple[float, ...]] = None
    # Region payload (wire 2.2, kind="region" only — null on every other kind).
    # A Surface-valued anchor carries its face: `region_form` names the region's
    # parameterisation ("subsurf" today; "disc"/"quad" are reserved for the
    # chart-region forms of seating-plan §A0.7 and are NOT emitted yet),
    # `region_host` is the part whose chart the region lives on (null when the
    # host is not a named part), and `region_u0..region_v1` are the chart window
    # in the ROOT surface's chart coordinates (a full face is 0,1,0,1).
    # SUBSUMPTION: `origin/axis/up/right` hold the region's CENTRE frame — the
    # chart sample at the window's midpoint, axis = the outward normal — so a
    # frame consumer reads a region anchor unchanged.
    region_form: Optional[str] = None
    region_host: Optional[str] = None
    region_u0: Optional[float] = None
    region_u1: Optional[float] = None
    region_v0: Optional[float] = None
    region_v1: Optional[float] = None
    origin_x_source_ref: Optional[SourceRef] = None
    origin_y_source_ref: Optional[SourceRef] = None
    origin_z_source_ref: Optional[SourceRef] = None
    axis_x_source_ref: Optional[SourceRef] = None
    axis_y_source_ref: Optional[SourceRef] = None
    axis_z_source_ref: Optional[SourceRef] = None
    up_x_source_ref: Optional[SourceRef] = None
    up_y_source_ref: Optional[SourceRef] = None
    up_z_source_ref: Optional[SourceRef] = None
    axis_start_x_source_ref: Optional[SourceRef] = None
    axis_start_y_source_ref: Optional[SourceRef] = None
    axis_start_z_source_ref: Optional[SourceRef] = None
    axis_end_x_source_ref: Optional[SourceRef] = None
    axis_end_y_source_ref: Optional[SourceRef] = None
    axis_end_z_source_ref: Optional[SourceRef] = None
    source_ref: Optional[SourceRef] = None
    # IR 6.0: the EXACT origin / axis / up / right of an `axis` or `frame`
    # anchor, beside their lowering (ruling Q16). The wire writes `x` on 6.0.
    x: Optional[dict] = None


@dataclass
class InstanceNode:
    id: str                              # the instancing part's name
    parent_part: Optional[str] = None    # host part it attaches to (if any)
    parent_joint: Optional[str] = None   # joint whose motion carries the instance
    source_ref: Optional[SourceRef] = None


@dataclass
class BinderRec:
    """One closure binder of a distribution, as the provider bound it for this
    copy. `role` follows the ordinal law (DECISIONS.md, "The closure binder names
    what the PROVIDER supplies"): `ordinal` carries the copy index in `value`,
    `frame` carries the placement frame, which the record holds in `frame_*`."""
    name: str
    sort: Optional[str] = None
    role: str = "ordinal"
    value: Optional[float] = None


@dataclass
class ArgBinding:
    """One argument the copy passed into the sub-shape it instances. `kind` is
    `number`, `vector`, `bool`, or the value's type name when the value is not a
    number (a Material, a Solid) — the record explains a placement, it does not
    duplicate the value layer."""
    name: str
    sort: Optional[str] = None
    kind: str = "number"
    value: Optional[float] = None
    vector: Optional[Tuple[float, ...]] = None
    from_default: bool = False
    source_ref: Optional[SourceRef] = None


@dataclass
class InstanceRecord:
    """One realized copy of a distribution — the OPT-IN authoring overlay of
    `compile_ir(..., instance_records=True)`. See `spec/aitna_asset_ir.md`
    § "Instance-context records"."""
    path: str                                  # `heliostat_field::0__1`
    parent_path: Optional[str] = None          # the enclosing copy, or the part
    # the seat host of the record's part statement, as a graph-local part id
    # (spec "Seat hosts" + the overlay's `host` law). None when no single host
    # resolves statically.
    host: Optional[str] = None
    provider: Optional[str] = None             # `map` / `place` / `ring` / …
    frames_provider: Optional[str] = None      # `ring`, for `place (ring …)`
    ordinal: int = 0
    count: int = 0
    frame_placed: bool = False                 # the closure placed the copy itself
    binders: List[BinderRec] = field(default_factory=list)
    # the placement frame the distribution GENERATED for this copy (origin +
    # basis vectors, the `_frame_value` column law). Null when the provider
    # folds (`chain`) or reflects (`mirror`) instead of laying frames down.
    frame_origin: Optional[Tuple[float, ...]] = None
    frame_right: Optional[Tuple[float, ...]] = None
    frame_up: Optional[Tuple[float, ...]] = None
    frame_normal: Optional[Tuple[float, ...]] = None
    # the pose the distribution APPLIED to the copy. Equal to the frame above
    # for an ordinary stamp; identity when `frame_placed`; the seat pose when
    # the site carries `by:`.
    placement_origin: Optional[Tuple[float, ...]] = None
    placement_right: Optional[Tuple[float, ...]] = None
    placement_up: Optional[Tuple[float, ...]] = None
    placement_normal: Optional[Tuple[float, ...]] = None
    callee: Optional[str] = None               # the sub-shape this copy instances
    call_args: List[ArgBinding] = field(default_factory=list)
    source_ref: Optional[SourceRef] = None     # the combinator call site
    frames_source_ref: Optional[SourceRef] = None
    call_source_ref: Optional[SourceRef] = None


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
    # the `clip` that holds the line; the key is absent for a line outside each clip
    clip: Optional[str] = None
    # the steps of a channel of a `sequence`; the key is absent for each other line
    steps: List[dict] = field(default_factory=list)


@dataclass
class AssetIR:
    shape: str
    source: Optional[str] = None                       # provenance: source file path
    param_values: Dict[str, float] = field(default_factory=dict)   # compile-time binding
    params: Dict[str, dict] = field(default_factory=dict)          # declared param metas
    channels: List[ChannelRec] = field(default_factory=list)
    drivers: Dict[str, List[str]] = field(default_factory=dict)    # param -> [joint id]
    parts: List[PartNode] = field(default_factory=list)
    anchors: List[AnchorNode] = field(default_factory=list)
    joints: List[JointNode] = field(default_factory=list)
    instances: List[InstanceNode] = field(default_factory=list)
    edges: List[EdgeRec] = field(default_factory=list)
    finishes: List[G.Finish] = field(default_factory=list)
    # one entry for each `break`: {"parts": [part id], "with": the Fracture, with no child}
    breaks: List[dict] = field(default_factory=list)
    # the `rangeset` of the shape: [{"name", "axes": [{"name", "range": [lo, hi]} | {"name", "at"}]}]
    rangesets: List[dict] = field(default_factory=list)
    # the `loadout` of the shape: [{"name", "values": {param: value}}], and the values are those that
    # `--params` takes: a number, a rational text, or the name of an option
    loadouts: List[dict] = field(default_factory=list)
    skips: List[str] = field(default_factory=list)     # diagnostics: parts skipped non-strict
    # OPT-IN authoring overlay: empty unless the caller asked for it with
    # `compile_ir(..., instance_records=True)`. It never reaches the default
    # wire — `asset_to_json` writes the key only when the list is non-empty.
    instance_records: List[InstanceRecord] = field(default_factory=list)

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
    if type(v) is _XN.Exact:
        # an exact value at a position the wire does not carry exact (IR 6.0
        # switch ON): its lowering. The exact positions are below.
        return float(v)
    if isinstance(v, G.Mat4):
        if v.ops is not None:
            # IR 6.0: an exact matrix is its CHAIN of factors; each consumer
            # lowers it (plan Part 2, changes 3 to 5)
            return {"$": "Mat4", "x": [_XN.factor_wire(f) for f in v.ops]}
        return {"$": "Mat4", "m": [float(x) for x in v.m]}
    # An unstated MaterialDef channel holds `None` (`∅`), and the wire writes the
    # `null` (texture-sort plan §6). A consumer reads it through `G.complete`.
    if dataclasses.is_dataclass(v) and type(v).__name__ in _GEO_TYPES:
        out = {"$": type(v).__name__}
        for f in dataclasses.fields(v):
            # a field marked `wire: False` is value-layer only and never encoded
            # (`Path.pieces` — a geo Path node still ships its sampled `pts`;
            # `JointNode.path_pieces` is the one curve on the wire today, and it
            # carries the piece dataclasses through this same tagged encoder).
            if f.metadata.get("wire") is False:
                continue
            # a field marked `wire: "nondefault"` is written only when it differs
            # from its default (the `Xf.place` mark: a modelling transform writes
            # no mark).
            if f.metadata.get("wire") == "nondefault" and getattr(v, f.name) == f.default:
                continue
            out[f.name] = geo_to_json(getattr(v, f.name))
        xr = getattr(v, "x", None)
        if xr and isinstance(v, _EXACT_FIELDS):
            _write_exact(v, xr, out)
        return out
    if isinstance(v, dict):
        return {str(k): geo_to_json(x) for k, x in v.items()}
    if isinstance(v, (set, frozenset)):
        return sorted(geo_to_json(x) for x in v)
    if isinstance(v, (list, tuple)):
        return [geo_to_json(x) for x in v]
    raise TypeError(f"geo_to_json: unencodable {type(v).__name__}: {v!r}")


# The geo nodes that carry exact fields on the IR 6.0 wire (`W-ZFIGHT` Part 2):
# a prim's params, an extrude's height and a revolve's angle. Each holds its
# lowering in the field and its exact value in `x`; the 6.0 wire writes the
# exact value in the field's place. A `Mat4` carries its chain (above).
_EXACT_FIELDS = (G.Prim, G.Extrude, G.Revolve)
_ANGLE_PARAMS = {("sector", "a0"), ("sector", "a1")}


def _write_exact(v, xr: dict, out: dict):
    if isinstance(v, G.Prim):
        params = dict(out["params"])
        for k, e in xr.items():
            params[k] = _XN.param_wire_value(e, angle=(v.kind, k) in _ANGLE_PARAMS)
        out["params"] = params
    elif isinstance(v, G.Extrude):
        out["height"] = _XN.to_wire(xr["height"])
    elif isinstance(v, G.Revolve):
        out["angle"] = _XN.angle_wire(xr["angle"])


def _read_exact(obj, raw: dict):
    """Lower the exact fields of a 6.0 node read from `raw`, keeping the exact
    values in `obj.x`."""
    if isinstance(obj, G.Prim):
        params, xr = {}, {}
        for k, val in (raw.get("params") or {}).items():
            low, ex = _XN.param_from_wire(val)
            params[k] = low if ex is not None else geo_from_json(val)
            if ex is not None:
                xr[k] = ex
        if xr:
            obj.params, obj.x = params, xr
    elif isinstance(obj, (G.Extrude, G.Revolve)):
        name = "height" if isinstance(obj, G.Extrude) else "angle"
        val = raw.get(name)
        if _XN.is_wire_exact(val):
            e = _XN.from_wire(val)
            setattr(obj, name, float(e))
            obj.x = {name: e}


def _mat_from_chain(chain) -> "G.Mat4":
    """The exact `Mat4` of a 6.0 chain: the product of its factors, in order,
    lowered once (each consumer's lowering; plan Part 2, change 5)."""
    out = G.Mat4()
    for n in chain:
        f = _XN.factor_from_wire(n)
        k = f[0]
        if k == "translate":
            m = G.Mat4.translate(f[1])
        elif k == "scale":
            m = G.Mat4.scale(f[1])
        elif k == "rot":
            m = G.Mat4.rot(f[1], _XN.TAU * _XN.Exact.rat(f[2]))
        elif k == "axis_angle":
            m = G.Mat4.axis_angle(f[1], _XN.TAU * _XN.Exact.rat(f[2]))
        else:
            e = f[1] + (_XN.ZERO, _XN.ZERO, _XN.ZERO, _XN.ONE)
            m = G.Mat4._exact(e, (f,))
        if m.x is None:
            raise ValueError(f"geo_from_json: a Mat4 factor {n!r} is not exact")
        out = out @ m
    if out.x is None:
        raise ValueError("geo_from_json: a Mat4 chain left the exact scope")
    return out




def geo_from_json(v: Any) -> Any:
    """Decode geo_to_json output. Numeric arrays become tuples (Vec and friends);
    other arrays stay lists. Unknown "$" tags raise, and so does a `TexOp` whose
    `op` is not in `G.TEX_OPS` (texture-sort plan §13: a loud refusal that names
    the operation, never a fallback render). Unknown FIELDS on a known tag are
    ignored (forward compatibility within a wire version)."""
    if v is None or isinstance(v, (bool, int, float, str)):
        return v
    if isinstance(v, dict):
        tag = v.get("$")
        if tag == "Mat4":
            if "x" in v:
                return _mat_from_chain(v["x"])
            return G.Mat4(list(v["m"]))
        if tag is not None:
            cls = _GEO_TYPES.get(tag)
            if cls is None:
                raise ValueError(f"geo_from_json: unknown node tag {tag!r}")
            if tag == "TexOp" and v.get("op") not in G.TEX_OPS:
                raise ValueError(
                    f"geo_from_json: unknown texture operation {v.get('op')!r} "
                    f"(this reader knows {', '.join(G.TEX_OPS)})")
            if tag == "Bevel" and v.get("faces") not in (None, "flat"):
                raise ValueError(f"geo_from_json: this reader does not know `faces: "
                                 f"{v['faces']}` of a Bevel")
            names = {f.name for f in dataclasses.fields(cls)}
            kw = {k: geo_from_json(x) for k, x in v.items() if k in names}
            obj = cls(**kw)
            if isinstance(obj, G.TexOp):
                obj.args = list(obj.args)           # three numbers decode as a tuple
            if isinstance(obj, G.Finish) and isinstance(obj.target, list):
                obj.target = tuple(obj.target)      # target is a tagged tuple by contract
            if isinstance(obj, _EXACT_FIELDS):
                _read_exact(obj, v)
            return obj
        return {k: geo_from_json(x) for k, x in v.items()}
    if isinstance(v, list):
        if v and all(isinstance(x, _XN.NUM_TYPES) and not isinstance(x, bool) for x in v):
            return tuple(v)
        return [geo_from_json(x) for x in v]
    raise ValueError(f"geo_from_json: unexpected {type(v).__name__}")


# ---------------------------------------------------------------------------
#  Compiler → canonical IR
# ---------------------------------------------------------------------------
def compile_ir(sd: A.ShapeDef, params: Optional[Dict[str, float]] = None, program=None,
               base_dir=None, strict: bool = False,
               source: Optional[str] = None,
               source_root: Optional[str] = None,
               instance_records: bool = False) -> AssetIR:
    """Compile one shape to its canonical asset IR at `params` (build-time param
    binding; omitted params take their declared defaults).

    Built from the evaluator's PRE-projection assembly graph, so instance members
    keep their `::` graph-local identity. This function is the supported boundary;
    the evaluator's `_AssemblyGraph` is compiler-internal scratch state.

    `instance_records=True` adds the AUTHORING OVERLAY of AF-14: one
    `InstanceRecord` per realized copy of a distribution, with the bound binder
    values, the generated placement frame, and the sub-shape argument bindings.
    The overlay is OPT-IN. At the default the list is empty and the JSON wire is
    byte-identical to a compile that never knew the flag."""
    from .bpy import evaluator as E
    from . import instance_records as _irec

    params = dict(params or {})
    skips_before = len(E.EVAL_SKIPS)
    if instance_records:
        with _irec.collect() as collector:
            graph = E._assembly_graph_with_instances(sd, params, program, base_dir,
                                                     strict=strict)
        raw_records = list(collector.records.values())
    else:
        graph = E._assembly_graph_with_instances(sd, params, program, base_dir,
                                                 strict=strict)
        raw_records = []
    skips = [f"{plain(shape)}:{part}: {plain(msg)}"
             for shape, part, msg in E.EVAL_SKIPS[skips_before:]]

    inst_of = {e.child: e.parent for e in graph.assembly_edges
               if e.kind == "instance-part"}
    owner = graph.assembly_part_owner

    def _src_path(path: Optional[str]) -> Optional[str]:
        if not isinstance(path, str) or not path:
            return path
        if source_root and os.path.isabs(path):
            rel = os.path.relpath(path, source_root)
            if not rel.startswith("..") and not os.path.isabs(rel):
                return rel.replace("\\", "/")
        return path.replace("\\", "/")

    def _src(st, kind, name, path: Optional[str] = source) -> SourceRef:
        return SourceRef(path=_src_path(path), line=st.line, col=st.col,
                         end_line=st.end_line, end_col=st.end_col,
                         kind=kind, name=name)

    part_src = {st.name: _src(st, "part", st.name)
                for st in sd.body if isinstance(st, A.PartStmt)}
    anchor_src = {st.name: _src(st, "anchor", st.name)
                  for st in sd.body if isinstance(st, A.AnchorStmt)}
    let_src = {st.name: _src(st, "let", st.name)
               for st in sd.body if isinstance(st, A.LetStmt)}
    joint_src = {st.name: _src(st, "joint", st.name)
                 for st in sd.body if isinstance(st, A.JointStmt)}
    joint_stmt = {st.name: st for st in sd.body if isinstance(st, A.JointStmt)}
    let_stmt = {st.name: st for st in sd.body if isinstance(st, A.LetStmt)}

    def _resolve_name_expr(name: str, seen=None):
        seen = set() if seen is None else seen
        if name in seen:
            return None
        seen.add(name)
        st = let_stmt.get(name)
        if not isinstance(st, A.LetStmt):
            return None
        expr = st.expr
        if isinstance(expr, A.Name):
            return _resolve_name_expr(expr.id, seen) or expr
        return expr

    def _resolve_name_expr_ref(name: str, seen=None):
        seen = set() if seen is None else seen
        if name in seen:
            return None, None
        seen.add(name)
        st = let_stmt.get(name)
        if not isinstance(st, A.LetStmt):
            if name in anchor_src:
                return A.Name(id=name), anchor_src.get(name)
            if name in part_src:
                return A.Name(id=name), part_src.get(name)
            return None, None
        expr = st.expr
        if isinstance(expr, A.Name):
            inner_expr, inner_ref = _resolve_name_expr_ref(expr.id, seen)
            if inner_expr is not None:
                return inner_expr, inner_ref
        return expr, let_src.get(name)

    def _resolve_name_ref(name: str, seen=None):
        seen = set() if seen is None else seen
        if name in seen:
            return None
        seen.add(name)
        if name in part_src:
            return part_src.get(name)
        if name in anchor_src:
            return anchor_src.get(name)
        st = let_stmt.get(name)
        if isinstance(st, A.LetStmt):
            ref = _resolve_expr_ref(st.expr, seen)
            if ref is not None:
                return ref
        if name in let_src:
            return let_src.get(name)
        return None

    def _literal_mount_value(expr):
        if isinstance(expr, A.At):
            if isinstance(expr.coord, A.Num):
                return float(expr.coord.val)
            if isinstance(expr.coord, A.VecLit) and len(expr.coord.items) == 2 \
                    and all(isinstance(it, A.Num) for it in expr.coord.items):
                return tuple(float(it.val) for it in expr.coord.items)
        return None

    def _literal_vec3(expr):
        if isinstance(expr, A.VecLit) and len(expr.items) == 3 \
                and all(isinstance(it, A.Num) for it in expr.items):
            return tuple(float(it.val) for it in expr.items)
        return None

    def _literal_scalar(expr):
        if isinstance(expr, A.Num):
            return float(expr.val)
        if isinstance(expr, A.Unary) and expr.op == "neg" and isinstance(expr.operand, A.Num):
            return -float(expr.operand.val)
        return None

    def _mount_base_expr(expr):
        """Peel a FRAME-BASIS SELECTOR off a joint `to:` target.

        `f.normal` / `f.up` / `f.right` (and the `.axis` alias) select ONE axis
        out of the frame `f`; the mount is still `f`. The IR already carries the
        selected direction in `JointNode.axis`, so the selector adds nothing to
        the mount metadata — it only hid the base from the classifier (the 15
        sites `f32ae7a` migrated all read `mount: null`). Peel it here so the
        mount is the anchor / `let` / part the author named."""
        while isinstance(expr, A.FieldAcc) and expr.name in _BASIS_SELECTORS:
            expr = expr.base
        return expr

    def _derived_mount_kind(expr):
        if isinstance(expr, A.At) and isinstance(expr.coord, A.Name) \
                and expr.coord.id in ("axis", "center", "centre", "centroid"):
            return "derived-axis" if expr.coord.id == "axis" else "derived-center"
        return None

    def _resolve_base_name(expr, seen=None):
        seen = set() if seen is None else seen
        if isinstance(expr, A.Name):
            if expr.id in seen:
                return expr.id
            seen.add(expr.id)
            st = let_stmt.get(expr.id)
            if isinstance(st, A.LetStmt):
                return _resolve_base_name(st.expr, seen) or expr.id
            return expr.id
        if isinstance(expr, A.At):
            return _resolve_base_name(expr.base, seen)
        return None

    def _resolve_expr_ref(expr, seen=None):
        bname = _resolve_base_name(expr, seen)
        if bname is not None:
            return _resolve_name_ref(bname)
        return None

    def _sample_mount_basis(expr):
        if not isinstance(expr, A.At):
            return None, None
        val = _literal_mount_value(expr)
        if isinstance(val, float):
            base = env.eval(expr.base)
            pts = env._geo_path_pts(base)
            if not pts or len(pts) < 2:
                return None, None
            # the mount basis carries the rail's LENGTH on its tangent, so both
            # come from the exact curve (spec §3.7.1) — the sampled polyline
            # under-measured every curved rail by its chord defect.
            plen = env._path_length(base, pts)
            s = env._path_at(base, pts, val)
            if not s or plen <= 1e-12:
                return None, None
            tan = tuple(float(c) for c in s[1])
            return tuple(c * plen for c in tan), None
        if isinstance(val, tuple) and len(val) == 2:
            base = env.eval(expr.base)
            ch = E._chart.surface_chart(env, base)
            if not ch.charted:
                return None, None
            u, v = float(val[0]), float(val[1])
            du = dv = 1e-3
            u0 = max(0.0, u - du); u1 = min(1.0, u + du)
            v0 = max(0.0, v - dv); v1 = min(1.0, v + dv)
            pu0 = ch.sample(u0, v)[0]; pu1 = ch.sample(u1, v)[0]
            pv0 = ch.sample(u, v0)[0]; pv1 = ch.sample(u, v1)[0]
            bu = tuple((pu1[i] - pu0[i]) / max(1e-9, (u1 - u0)) for i in range(3))
            bv = tuple((pv1[i] - pv0[i]) / max(1e-9, (v1 - v0)) for i in range(3))
            return bu, bv
        return None, None

    def _local_ref(node_id: str, direct: Dict[str, SourceRef]) -> Optional[SourceRef]:
        if node_id in direct:
            return direct[node_id]
        root = id_path(node_id)[0]
        return direct.get(root)

    def _vec(x):
        return tuple(float(c) for c in x)

    def _scalar_ref(expr):
        if isinstance(expr, A.Name):
            resolved, resolved_ref = _resolve_name_expr_ref(expr.id)
            resolved = resolved or let_stmt.get(expr.id).expr if isinstance(let_stmt.get(expr.id), A.LetStmt) else resolved
            resolved_ref = resolved_ref or _resolve_name_ref(expr.id)
            if _literal_scalar(resolved) is not None and resolved_ref is not None:
                return resolved_ref
        return None

    def _vec_component_refs(expr):
        if not isinstance(expr, A.VecLit) or len(expr.items) != 3:
            return None
        refs = []
        for item in expr.items:
            ref = _scalar_ref(item)
            if ref is None:
                return None
            refs.append(ref)
        return refs

    def _resolved_vec_component_refs(expr):
        if isinstance(expr, A.Name):
            resolved, _ = _resolve_name_expr_ref(expr.id)
            expr = resolved or let_stmt.get(expr.id).expr if isinstance(let_stmt.get(expr.id), A.LetStmt) else resolved
        return _vec_component_refs(expr)

    def _axis_segment_component_refs(expr):
        if not (isinstance(expr, A.Call) and expr.head == "axis" and expr.pos):
            return None, None
        seg = expr.pos[0]
        if not (isinstance(seg, A.Call) and seg.head == "segment" and len(seg.pos) >= 2):
            return None, None
        return _resolved_vec_component_refs(seg.pos[0]), _resolved_vec_component_refs(seg.pos[1])

    def _frame_component_refs(expr):
        if not (isinstance(expr, A.Call) and expr.head == "frame"):
            return None, None, None
        return (
            _resolved_vec_component_refs(expr.named.get("origin")),
            _resolved_vec_component_refs(expr.named.get("normal")),
            _resolved_vec_component_refs(expr.named.get("up")),
        )

    def _point_component_refs(expr):
        if isinstance(expr, A.Call) and expr.head == "point" and expr.pos:
            return _resolved_vec_component_refs(expr.pos[0])
        return None

    def _pivot_component_refs(expr):
        if not (isinstance(expr, A.Call) and expr.head == "pivot"):
            return None, None
        origin_refs = _resolved_vec_component_refs(expr.pos[0]) if expr.pos else None
        axis_refs = _resolved_vec_component_refs(expr.named.get("about"))
        return origin_refs, axis_refs

    env = E.Env(sd, params, base_dir=base_dir, outer=E._file_scope(program, base_dir),
                source_path=source)

    surface_stmt = {st.name: st for st in sd.body if isinstance(st, A.SurfaceStmt)}

    def _surface_host_name(expr, seen=None):
        """The PART whose chart a Surface-valued anchor lives on, read off the
        selector AST: descend `@` restrictions, resolve names through `let` and
        `surface` statements, and land on the `on` clause's host name. None when
        the host is not a named part (e.g. an inline geo expression)."""
        seen = set() if seen is None else seen
        if isinstance(expr, A.At):
            return _surface_host_name(expr.base, seen)
        if isinstance(expr, A.Name):
            if expr.id in seen:
                return None
            seen.add(expr.id)
            if expr.id in part_src:
                return expr.id
            st2 = surface_stmt.get(expr.id) or let_stmt.get(expr.id)
            return _surface_host_name(st2.expr, seen) if st2 is not None else None
        if isinstance(expr, A.Call) and "on" in expr.clause_expr:
            return _surface_host_name(expr.clause_expr["on"], seen)
        return None

    def _region_window(v):
        """(u0, u1, v0, v1) of a (possibly nested) SubSurf in the ROOT surface's
        chart coordinates; a bare Surface is the identity window."""
        if isinstance(v, G.SubSurf):
            bu0, bu1, bv0, bv1 = _region_window(v.base)
            du, dv = bu1 - bu0, bv1 - bv0
            return (bu0 + du * v.u0, bu0 + du * v.u1,
                    bv0 + dv * v.v0, bv0 + dv * v.v1)
        return (0.0, 1.0, 0.0, 1.0)

    direct_anchors = []
    for st in sd.body:
        if not isinstance(st, A.AnchorStmt):
            continue
        origin_refs = None
        axis_refs = None
        up_refs = None
        axis_start_refs = None
        axis_end_refs = None
        if isinstance(st.expr, A.Call):
            if st.expr.head == "axis":
                axis_start_refs, axis_end_refs = _axis_segment_component_refs(st.expr)
            elif st.expr.head == "frame":
                origin_refs, axis_refs, up_refs = _frame_component_refs(st.expr)
            elif st.expr.head == "point":
                origin_refs = _point_component_refs(st.expr)
        try:
            val = env.eval(st.expr)
        except Exception:
            continue
        vx = E.tup_x(val) if E.exact_anchor_expr(env.follow(st.expr)[0]) else None
        fx = E.frame_x(val)
        if isinstance(val, tuple) and len(val) == 3 and val and val[0] == "axis":
            direct_anchors.append(AnchorNode(
                id=st.name, kind="axis",
                origin=_vec(_XN.lower(vx[0]) if vx else val[1]),
                axis=_vec(_XN.lower(vx[1]) if vx else val[2]),
                x={"origin": vx[0], "axis": vx[1]} if vx else None,
                axis_start_x_source_ref=(axis_start_refs or [None, None, None])[0],
                axis_start_y_source_ref=(axis_start_refs or [None, None, None])[1],
                axis_start_z_source_ref=(axis_start_refs or [None, None, None])[2],
                axis_end_x_source_ref=(axis_end_refs or [None, None, None])[0],
                axis_end_y_source_ref=(axis_end_refs or [None, None, None])[1],
                axis_end_z_source_ref=(axis_end_refs or [None, None, None])[2],
                source_ref=anchor_src.get(st.name),
            ))
        elif isinstance(val, tuple) and len(val) == 5 and val and val[0] == "frame":
            direct_anchors.append(AnchorNode(
                id=st.name, kind="frame",
                origin=_vec(val[1]), axis=_vec(val[2]),
                up=_vec(val[3]), right=_vec(val[4]),
                x=({"origin": fx[0], "axis": fx[1], "up": fx[2], "right": fx[3]}
                   if fx else None),
                origin_x_source_ref=(origin_refs or [None, None, None])[0],
                origin_y_source_ref=(origin_refs or [None, None, None])[1],
                origin_z_source_ref=(origin_refs or [None, None, None])[2],
                axis_x_source_ref=(axis_refs or [None, None, None])[0],
                axis_y_source_ref=(axis_refs or [None, None, None])[1],
                axis_z_source_ref=(axis_refs or [None, None, None])[2],
                up_x_source_ref=(up_refs or [None, None, None])[0],
                up_y_source_ref=(up_refs or [None, None, None])[1],
                up_z_source_ref=(up_refs or [None, None, None])[2],
                source_ref=anchor_src.get(st.name),
            ))
        elif isinstance(val, tuple) and len(val) == 3 \
                and all(isinstance(c, _XN.NUM_TYPES) for c in val):
            direct_anchors.append(AnchorNode(
                id=st.name, kind="point",
                origin=_vec(val),
                origin_x_source_ref=(origin_refs or [None, None, None])[0],
                origin_y_source_ref=(origin_refs or [None, None, None])[1],
                origin_z_source_ref=(origin_refs or [None, None, None])[2],
                source_ref=anchor_src.get(st.name),
            ))
        elif isinstance(val, (G.SurfaceSel, G.SubSurf)):
            # A Surface-valued anchor is a REGION port (wire 2.2, seating plan
            # §F.0): the node carries the chart window AND its centre frame, so
            # a frame consumer reads it unchanged (the subsumption rule). An
            # uncharted surface emits no node — the pre-2.2 behaviour.
            ch = E._chart.surface_chart(env, val)
            if ch.charted:
                o, nrm, tu, tv = ch.sample(0.5, 0.5)
                u0, u1, v0, v1 = _region_window(val)
                direct_anchors.append(AnchorNode(
                    id=st.name, kind="region",
                    origin=_vec(o), axis=_vec(nrm),
                    up=_vec(tv), right=_vec(tu),
                    region_form="subsurf",
                    region_host=_surface_host_name(st.expr),
                    region_u0=float(u0), region_u1=float(u1),
                    region_v0=float(v0), region_v1=float(v1),
                    source_ref=anchor_src.get(st.name),
                ))
    anchors = list(direct_anchors)
    anchor_kind_map = {a.id: a.kind for a in direct_anchors}

    def _last_move_arg(expr):
        cur = expr
        found = None
        while isinstance(cur, A.Pipe):
            if isinstance(cur.right, A.Call) and cur.right.head == "move" and len(cur.right.pos) == 1:
                found = cur.right.pos[0]
            cur = cur.left
        return found

    def _last_scale_arg(expr):
        cur = expr
        found = None
        while isinstance(cur, A.Pipe):
            if isinstance(cur.right, A.Call) and cur.right.head == "scale" and len(cur.right.pos) == 1:
                found = cur.right.pos[0]
            cur = cur.left
        return found

    def _resolved_part_expr_ref(expr, default_ref):
        if isinstance(expr, A.Name):
            resolved, resolved_ref = _resolve_name_expr_ref(expr.id)
            resolved = resolved or expr
            resolved_ref = resolved_ref or _resolve_name_ref(expr.id) or default_ref
            return resolved, resolved_ref
        return expr, default_ref

    def _classify_part_scale(expr, default_ref):
        if expr is None:
            return None, None, None
        if isinstance(expr, A.Name):
            resolved, resolved_ref = _resolve_name_expr_ref(expr.id)
            resolved = resolved or let_stmt.get(expr.id).expr if isinstance(let_stmt.get(expr.id), A.LetStmt) else resolved
            resolved_ref = resolved_ref or _resolve_name_ref(expr.id)
            if _literal_scalar(resolved) is not None:
                return "scalar", resolved_ref, None
            if _literal_vec3(resolved) is not None:
                return "vec", resolved_ref, None
            comp_refs = _vec_component_refs(resolved)
            if comp_refs is not None:
                return "vec", None, comp_refs
            return None, None, None
        if _literal_scalar(expr) is not None:
            return "scalar", default_ref, None
        if _literal_vec3(expr) is not None:
            return "vec", default_ref, None
        return None, None, None

    def _rotation_targets(expr, default_ref):
        cur = expr
        found: Dict[str, SourceRef] = {}
        while isinstance(cur, A.Pipe):
            if isinstance(cur.right, A.Call) and cur.right.head in ("rotx", "roty", "rotz") \
                    and len(cur.right.pos) == 1:
                axis = cur.right.head[-1]
                arg = cur.right.pos[0]
                if isinstance(arg, A.Name):
                    resolved, resolved_ref = _resolve_name_expr_ref(arg.id)
                    resolved = resolved or let_stmt.get(arg.id).expr if isinstance(let_stmt.get(arg.id), A.LetStmt) else resolved
                    resolved_ref = resolved_ref or _resolve_name_ref(arg.id)
                    if _literal_scalar(resolved) is not None and resolved_ref is not None:
                        found[axis] = resolved_ref
                elif _literal_scalar(arg) is not None:
                    found[axis] = default_ref
            cur = cur.left
        return found

    def _classify_part_placement(expr, default_ref):
        target = None
        kind = None
        anchor_kind = None
        value = None
        basis_u = None
        basis_v = None
        ref = None
        comp_refs = None
        origin_comp_refs = None
        normal_comp_refs = None
        up_comp_refs = None
        if isinstance(expr, A.Name):
            target = expr.id
            if expr.id in anchor_src:
                kind = "anchor"
                anchor_kind = anchor_kind_map.get(expr.id)
                ref = anchor_src.get(expr.id)
            else:
                resolved, resolved_ref = _resolve_name_expr_ref(expr.id)
                resolved = resolved or let_stmt.get(expr.id).expr if isinstance(let_stmt.get(expr.id), A.LetStmt) else resolved
                resolved_ref = resolved_ref or _resolve_name_ref(expr.id)
                if isinstance(resolved, A.Name) and resolved.id in anchor_src:
                    target = resolved.id
                    kind = "anchor"
                    anchor_kind = anchor_kind_map.get(target)
                    ref = anchor_src.get(target)
                elif isinstance(resolved, A.Call) and resolved.head in ("frame", "point"):
                    kind = resolved.head
                    ref = resolved_ref
                    if resolved.head == "frame":
                        origin_comp_refs = _resolved_vec_component_refs(resolved.named.get("origin"))
                        normal_comp_refs = _resolved_vec_component_refs(resolved.named.get("normal"))
                        up_comp_refs = _resolved_vec_component_refs(resolved.named.get("up"))
                    elif resolved.head == "point" and resolved.pos:
                        origin_comp_refs = _resolved_vec_component_refs(resolved.pos[0])
                elif _literal_vec3(resolved) is not None:
                    kind = "vec"
                    ref = resolved_ref
                    value = _literal_vec3(resolved)
                elif isinstance(resolved, A.At):
                    val = _literal_mount_value(resolved)
                    if isinstance(val, tuple):
                        kind = "surface-sample"
                        ref = resolved_ref
                        value = val
                        basis_u, basis_v = _sample_mount_basis(resolved)
                    elif isinstance(val, float):
                        kind = "path-sample"
                        ref = resolved_ref
                        value = val
                        basis_u, basis_v = _sample_mount_basis(resolved)
                else:
                    comp_refs = _vec_component_refs(resolved)
                    if comp_refs is not None:
                        kind = "vec"
        elif isinstance(expr, A.Call) and expr.head in ("frame", "point"):
            kind = expr.head
            ref = default_ref
            if expr.head == "frame":
                origin_comp_refs = _resolved_vec_component_refs(expr.named.get("origin"))
                normal_comp_refs = _resolved_vec_component_refs(expr.named.get("normal"))
                up_comp_refs = _resolved_vec_component_refs(expr.named.get("up"))
            elif expr.head == "point" and expr.pos:
                origin_comp_refs = _resolved_vec_component_refs(expr.pos[0])
        elif _literal_vec3(expr) is not None:
            kind = "vec"
            ref = default_ref
            value = _literal_vec3(expr)
        elif isinstance(expr, A.At):
            val = _literal_mount_value(expr)
            if isinstance(val, tuple):
                kind = "surface-sample"
                ref = default_ref
                value = val
                basis_u, basis_v = _sample_mount_basis(expr)
            elif isinstance(val, float):
                kind = "path-sample"
                ref = default_ref
                value = val
                basis_u, basis_v = _sample_mount_basis(expr)
        return {
            "target": target,
            "kind": kind,
            "anchor_kind": anchor_kind,
            "value": value,
            "basis_u": basis_u,
            "basis_v": basis_v,
            "source_ref": ref,
            "origin_component_refs": origin_comp_refs,
            "normal_component_refs": normal_comp_refs,
            "up_component_refs": up_comp_refs,
            "component_refs": comp_refs,
        }

    part_stmt = {st.name: st for st in sd.body if isinstance(st, A.PartStmt)}

    def _resolved_instance_expr(expr):
        """`(node, scope)`: the sub-shape call behind the pipes and the `let` names
        of a part expression, and the scope that its arguments evaluate in."""
        cur, scope = expr, E.Scope(env, 0)
        seen = set()
        while True:
            if isinstance(cur, A.Pipe):
                cur = cur.left
                continue
            if isinstance(cur, A.Name) and cur.id not in seen:
                seen.add(cur.id)
                nxt = _resolve_name_expr_ref(cur.id)[0] if scope.env is env else None
                top = env.outer if scope.env is env else scope.env
                if nxt is None and top is not None:       # a file-level `let`
                    st = top.defs.get(cur.id)
                    if isinstance(st, A.LetStmt):
                        nxt, scope = st.expr, E.Scope(top, 0)
                if nxt is not None:
                    cur = nxt
                    continue
            if isinstance(cur, A.FieldAcc) and isinstance(cur.base, A.Name):
                module = scope.env._find_module(cur.base.id)      # a `let` of an imported file
                st = module.defs.get(cur.name) if module is not None else None
                if isinstance(st, A.LetStmt):
                    cur, scope, seen = st.expr, E.Scope(module, 0), set()
                    continue
            return cur, scope

    def _instance_asset(root_name: str):
        st = part_stmt.get(root_name)
        if st is None:
            return None
        expr, scope = _resolved_instance_expr(st.expr)
        resolved = scope.env._resolved_subshape_call(expr) if expr is not None else None
        if resolved is None:
            return None
        (tgt, named, pos) = resolved
        sub, prog, bdir, src_path = tgt
        if sub is None or prog is None:
            return None
        same_file = any(n is sub for n in (program or []))
        if not same_file and not src_path:
            return None
        given = {}
        for i, pst in enumerate(s for s in sub.body if isinstance(s, A.ParamStmt)):
            ae = named.get(pst.name, pos[i] if i < len(pos) else None)
            if ae is not None:
                given[pst.name] = scope.eval(ae)
        bind = E.bind_params(sub, given, prog, bdir)
        return compile_ir(sub, bind, program=prog, base_dir=bdir, source=src_path or source,
                          source_root=source_root)

    instance_assets = {
        inst.name: sub_asset for inst in graph.assembly_instances
        if (sub_asset := _instance_asset(inst.name)) is not None
    }

    def _ns_inner(root: str, local_id: Optional[str]) -> Optional[str]:
        return f"{root}{ID_SEP}{local_id}" if isinstance(local_id, str) and local_id else local_id

    def _inst_part_meta(node_id: str):
        path = id_path(node_id)
        if len(path) < 2:
            return None
        root = path[0]
        asset = instance_assets.get(root)
        if asset is None:
            return None
        local_id = ID_SEP.join(path[1:])
        part = asset.part(local_id)
        return (root, asset, part) if part is not None else None

    def _inst_joint_meta(node_id: str):
        path = id_path(node_id)
        if len(path) < 2:
            return None
        root = path[0]
        asset = instance_assets.get(root)
        if asset is None:
            return None
        local_id = ID_SEP.join(path[1:])
        joint = asset.joint(local_id)
        return (root, asset, joint) if joint is not None else None

    for root, asset2 in instance_assets.items():
        for local in asset2.anchors:
            anchors.append(AnchorNode(
                id=_ns_inner(root, local.id), kind=local.kind,
                origin=local.origin, axis=local.axis, up=local.up, right=local.right,
                region_form=local.region_form,
                region_host=local.region_host,
                region_u0=local.region_u0, region_u1=local.region_u1,
                region_v0=local.region_v0, region_v1=local.region_v1,
                origin_x_source_ref=local.origin_x_source_ref,
                origin_y_source_ref=local.origin_y_source_ref,
                origin_z_source_ref=local.origin_z_source_ref,
                axis_x_source_ref=local.axis_x_source_ref,
                axis_y_source_ref=local.axis_y_source_ref,
                axis_z_source_ref=local.axis_z_source_ref,
                up_x_source_ref=local.up_x_source_ref,
                up_y_source_ref=local.up_y_source_ref,
                up_z_source_ref=local.up_z_source_ref,
                axis_start_x_source_ref=local.axis_start_x_source_ref,
                axis_start_y_source_ref=local.axis_start_y_source_ref,
                axis_start_z_source_ref=local.axis_start_z_source_ref,
                axis_end_x_source_ref=local.axis_end_x_source_ref,
                axis_end_y_source_ref=local.axis_end_y_source_ref,
                axis_end_z_source_ref=local.axis_end_z_source_ref,
                source_ref=local.source_ref,
                x=local.x,
            ))

    parts = []
    for n, g in graph.assembly_parts:
        ps = _local_ref(n, part_src)
        inst_meta = _inst_part_meta(n)
        if inst_meta is not None:
            root, asset2, local = inst_meta
            anchor_ids = {a.id for a in asset2.anchors}
            part_ids = {p.id for p in asset2.parts}
            target = local.placement_target
            if target in anchor_ids or target in part_ids:
                target = _ns_inner(root, target)
            parts.append(PartNode(
                id=n, geo=g, owner=owner.get(n),
                attach_parent=graph.attach_parent.get(n),
                instance=inst_of.get(n),
                placement_target=target,
                placement_kind=local.placement_kind,
                placement_anchor_kind=local.placement_anchor_kind,
                placement_value=local.placement_value,
                placement_basis_u=local.placement_basis_u,
                placement_basis_v=local.placement_basis_v,
                placement_origin_x_source_ref=local.placement_origin_x_source_ref,
                placement_origin_y_source_ref=local.placement_origin_y_source_ref,
                placement_origin_z_source_ref=local.placement_origin_z_source_ref,
                placement_normal_x_source_ref=local.placement_normal_x_source_ref,
                placement_normal_y_source_ref=local.placement_normal_y_source_ref,
                placement_normal_z_source_ref=local.placement_normal_z_source_ref,
                placement_up_x_source_ref=local.placement_up_x_source_ref,
                placement_up_y_source_ref=local.placement_up_y_source_ref,
                placement_up_z_source_ref=local.placement_up_z_source_ref,
                placement_x_source_ref=local.placement_x_source_ref,
                placement_y_source_ref=local.placement_y_source_ref,
                placement_z_source_ref=local.placement_z_source_ref,
                rotate_x_source_ref=local.rotate_x_source_ref,
                rotate_y_source_ref=local.rotate_y_source_ref,
                rotate_z_source_ref=local.rotate_z_source_ref,
                scale_kind=local.scale_kind,
                scale_source_ref=local.scale_source_ref,
                scale_x_source_ref=local.scale_x_source_ref,
                scale_y_source_ref=local.scale_y_source_ref,
                scale_z_source_ref=local.scale_z_source_ref,
                source_ref=local.source_ref,
                placement_source_ref=local.placement_source_ref,
            ))
            continue
        move_expr = None
        scale_expr = None
        root = id_path(n)[0]
        st = part_stmt.get(n) or part_stmt.get(root)
        if st is not None:
            part_expr, part_expr_ref = _resolved_part_expr_ref(st.expr, ps)
            move_expr = _last_move_arg(part_expr)
            scale_expr = _last_scale_arg(part_expr)
        else:
            part_expr, part_expr_ref = None, ps
        placement = _classify_part_placement(move_expr, part_expr_ref) if move_expr is not None else {}
        rot_targets = _rotation_targets(part_expr, part_expr_ref) if part_expr is not None else {}
        scale_kind, scale_ref, scale_comp_refs = _classify_part_scale(scale_expr, part_expr_ref)
        parts.append(PartNode(
            id=n, geo=g, owner=owner.get(n),
            attach_parent=graph.attach_parent.get(n),
            instance=inst_of.get(n),
            placement_target=placement.get("target"),
            placement_kind=placement.get("kind"),
            placement_anchor_kind=placement.get("anchor_kind"),
            placement_value=placement.get("value"),
            placement_basis_u=placement.get("basis_u"),
            placement_basis_v=placement.get("basis_v"),
            placement_origin_x_source_ref=(placement.get("origin_component_refs")
                                           or [None, None, None])[0],
            placement_origin_y_source_ref=(placement.get("origin_component_refs")
                                           or [None, None, None])[1],
            placement_origin_z_source_ref=(placement.get("origin_component_refs")
                                           or [None, None, None])[2],
            placement_normal_x_source_ref=(placement.get("normal_component_refs")
                                           or [None, None, None])[0],
            placement_normal_y_source_ref=(placement.get("normal_component_refs")
                                           or [None, None, None])[1],
            placement_normal_z_source_ref=(placement.get("normal_component_refs")
                                           or [None, None, None])[2],
            placement_up_x_source_ref=(placement.get("up_component_refs")
                                       or [None, None, None])[0],
            placement_up_y_source_ref=(placement.get("up_component_refs")
                                       or [None, None, None])[1],
            placement_up_z_source_ref=(placement.get("up_component_refs")
                                       or [None, None, None])[2],
            placement_x_source_ref=(placement.get("component_refs") or [None, None, None])[0],
            placement_y_source_ref=(placement.get("component_refs") or [None, None, None])[1],
            placement_z_source_ref=(placement.get("component_refs") or [None, None, None])[2],
            rotate_x_source_ref=rot_targets.get("x"),
            rotate_y_source_ref=rot_targets.get("y"),
            rotate_z_source_ref=rot_targets.get("z"),
            scale_kind=scale_kind,
            scale_source_ref=scale_ref,
            scale_x_source_ref=(scale_comp_refs or [None, None, None])[0],
            scale_y_source_ref=(scale_comp_refs or [None, None, None])[1],
            scale_z_source_ref=(scale_comp_refs or [None, None, None])[2],
            source_ref=ps,
            placement_source_ref=placement.get("source_ref"),
        ))

    joints = []
    for j in graph.assembly_joints:
        dom = j.get("domain")
        inst_meta = _inst_joint_meta(j["name"])
        if inst_meta is not None:
            root, asset2, local = inst_meta
            anchor_ids = {a.id for a in asset2.anchors}
            part_ids = {p.id for p in asset2.parts}
            mount = local.mount
            if mount in anchor_ids or mount in part_ids:
                mount = _ns_inner(root, mount)
            joints.append(JointNode(
                id=j["name"], kind=j["kind"], part=j.get("part"),
                parent=j.get("parent"), mount=mount, mount_kind=local.mount_kind,
                mount_value=local.mount_value,
                mount_basis_u=local.mount_basis_u, mount_basis_v=local.mount_basis_v,
                mount_origin_x_source_ref=local.mount_origin_x_source_ref,
                mount_origin_y_source_ref=local.mount_origin_y_source_ref,
                mount_origin_z_source_ref=local.mount_origin_z_source_ref,
                mount_normal_x_source_ref=local.mount_normal_x_source_ref,
                mount_normal_y_source_ref=local.mount_normal_y_source_ref,
                mount_normal_z_source_ref=local.mount_normal_z_source_ref,
                mount_up_x_source_ref=local.mount_up_x_source_ref,
                mount_up_y_source_ref=local.mount_up_y_source_ref,
                mount_up_z_source_ref=local.mount_up_z_source_ref,
                mount_axis_x_source_ref=local.mount_axis_x_source_ref,
                mount_axis_y_source_ref=local.mount_axis_y_source_ref,
                mount_axis_z_source_ref=local.mount_axis_z_source_ref,
                pivot=_vec(j["pivot"]), axis=_vec(j["axis"]),
                rest=float(j.get("dof_value", 0.0) or 0.0), dof=j.get("dof") or None,
                dof_kind=j.get("dof_kind") or None,
                domain=(float(dom[0]), float(dom[1])) if dom is not None else None,
                cyclic=bool(j.get("cyclic")),
                drivers=tuple(sorted(j.get("drivers", ()))),
                path_pieces=list(j["path_pieces"]) if j.get("path_pieces") is not None else None,
                rail_turn=j.get("rail_turn"),
                rail_uneven=bool(j.get("rail_uneven")),
                source_ref=local.source_ref,
                mount_source_ref=local.mount_source_ref,
                x=j.get("x"),
            ))
            continue
        st = joint_stmt.get(j["name"])
        # classify through a frame-basis selector to the BASE (`to:pin.normal`
        # mounts on `pin`); `_mount_base_expr` says why.
        to_node = _mount_base_expr(st.to) if st is not None else None
        mount = to_node.id if isinstance(to_node, A.Name) else None
        mount_kind = None
        mount_ref = None
        mount_value = None
        mount_basis_u = None
        mount_basis_v = None
        mount_origin_refs = None
        mount_normal_refs = None
        mount_up_refs = None
        mount_axis_refs = None
        if st is not None and to_node is not None:
            if isinstance(to_node, A.Name):
                if mount in anchor_src:
                    mount_kind = "anchor"
                    mount_ref = anchor_src.get(mount)
                else:
                    letv = let_stmt.get(mount)
                    if isinstance(letv, A.LetStmt):
                        resolved, resolved_ref = _resolve_name_expr_ref(mount)
                        resolved = _mount_base_expr(resolved or letv.expr)
                        resolved_ref = resolved_ref or let_src.get(mount)
                        if isinstance(resolved, A.Name) and resolved.id in anchor_src:
                            mount_kind = "anchor"
                            mount = resolved.id
                            mount_ref = anchor_src.get(mount)
                        if isinstance(resolved, A.Call) and resolved.head in ("pivot", "frame", "axis"):
                            mount_kind = resolved.head
                            mount_ref = resolved_ref
                            if resolved.head == "frame":
                                mount_origin_refs, mount_normal_refs, mount_up_refs = _frame_component_refs(resolved)
                            elif resolved.head == "pivot":
                                mount_origin_refs, mount_axis_refs = _pivot_component_refs(resolved)
                            # `axis` (a raw `axis(segment(a, b))` call, not wrapped in an
                            # anchor) has no dedicated origin/direction ref fields on the
                            # wire — `mount_kind` alone names it; the joint's `pivot`/
                            # `axis` fields already carry the resolved numbers.
                        elif isinstance(resolved, A.At):
                            val = _literal_mount_value(resolved)
                            if isinstance(val, tuple):
                                mount_kind = "surface-sample"
                                mount_ref = resolved_ref
                                mount_value = val
                                mount_basis_u, mount_basis_v = _sample_mount_basis(resolved)
                            elif isinstance(val, float):
                                mount_kind = "path-sample"
                                mount_ref = resolved_ref
                                mount_value = val
                                mount_basis_u, mount_basis_v = _sample_mount_basis(resolved)
                            else:
                                dkind = _derived_mount_kind(resolved)
                                bname = _resolve_base_name(resolved)
                                if dkind and bname:
                                    mount_kind = dkind
                                    mount = bname
                                    mount_ref = _resolve_name_ref(mount)
                        elif isinstance(resolved, A.FieldAcc) and resolved.name not in _BASIS_SELECTORS:
                            # a `let`-aliased face-named PORT (`let ax = gauge.back;
                            # to:ax`) — same census gap as the direct arm below, one
                            # `let` hop out. `mount_source_ref` falls back to the
                            # joint's own `to:` ref (mirrors the Call/`@` arms above,
                            # which use `resolved_ref`/`joint_src` rather than chase
                            # the port's declaration into the sub-shape's own file).
                            pbname = _resolve_base_name(resolved.base)
                            if pbname is not None and pbname in part_src:
                                mount_kind = "port"
                                mount = f"{pbname}.{resolved.name}"
                                mount_ref = joint_src.get(st.name)
            elif isinstance(to_node, A.Call) and to_node.head in ("pivot", "frame", "axis"):
                mount_kind = to_node.head
                mount_ref = joint_src.get(st.name)
                if to_node.head == "frame":
                    mount_origin_refs, mount_normal_refs, mount_up_refs = _frame_component_refs(to_node)
                elif to_node.head == "pivot":
                    mount_origin_refs, mount_axis_refs = _pivot_component_refs(to_node)
                # `axis` (`to:(axis(segment(a, b)))` direct, no anchor/`let` hop): same
                # ref gap as the `let`-alias arm above — `mount_kind` names it, the
                # joint's `pivot`/`axis` fields already carry the resolved numbers.
            elif isinstance(to_node, A.At):
                val = _literal_mount_value(to_node)
                if isinstance(val, tuple):
                    mount_kind = "surface-sample"
                    mount_ref = joint_src.get(st.name)
                    mount_value = val
                    mount_basis_u, mount_basis_v = _sample_mount_basis(to_node)
                elif isinstance(val, float):
                    mount_kind = "path-sample"
                    mount_ref = joint_src.get(st.name)
                    mount_value = val
                    mount_basis_u, mount_basis_v = _sample_mount_basis(to_node)
                else:
                    dkind = _derived_mount_kind(to_node)
                    bname = _resolve_base_name(to_node)
                    if dkind and bname:
                        mount_kind = dkind
                        mount = bname
                        mount_ref = _resolve_name_ref(mount)
            elif isinstance(to_node, A.FieldAcc) and to_node.name not in _BASIS_SELECTORS:
                # `to:gauge.back` / `to:turret.pan_axis` — a face-named PORT read off
                # a part/instance (the census's REAL `mount_kind: null` residue,
                # RESEARCH.md). The evaluator resolves this mount across instances
                # since `442f081`; this closes the wire-metadata gap only — the
                # joint's `pivot`/`axis` numbers were already correct.
                # `mount_source_ref` is the joint's own `to:` ref: chasing the
                # port's declaration into the sub-shape's own file (a different
                # program, possibly a different file) is out of scope for a
                # metadata-only fix and would put a second, harder-to-verify
                # resolution path on the byte-identity gate between the two
                # front ends.
                pbname = _resolve_base_name(to_node.base)
                if pbname is not None and pbname in part_src:
                    mount_kind = "port"
                    mount = f"{pbname}.{to_node.name}"
                    mount_ref = joint_src.get(st.name)
        joints.append(JointNode(
            id=j["name"], kind=j["kind"], part=j.get("part"),
            parent=j.get("parent"), mount=mount, mount_kind=mount_kind, mount_value=mount_value,
            mount_basis_u=mount_basis_u, mount_basis_v=mount_basis_v,
            mount_origin_x_source_ref=(mount_origin_refs or [None, None, None])[0],
            mount_origin_y_source_ref=(mount_origin_refs or [None, None, None])[1],
            mount_origin_z_source_ref=(mount_origin_refs or [None, None, None])[2],
            mount_normal_x_source_ref=(mount_normal_refs or [None, None, None])[0],
            mount_normal_y_source_ref=(mount_normal_refs or [None, None, None])[1],
            mount_normal_z_source_ref=(mount_normal_refs or [None, None, None])[2],
            mount_up_x_source_ref=(mount_up_refs or [None, None, None])[0],
            mount_up_y_source_ref=(mount_up_refs or [None, None, None])[1],
            mount_up_z_source_ref=(mount_up_refs or [None, None, None])[2],
            mount_axis_x_source_ref=(mount_axis_refs or [None, None, None])[0],
            mount_axis_y_source_ref=(mount_axis_refs or [None, None, None])[1],
            mount_axis_z_source_ref=(mount_axis_refs or [None, None, None])[2],
            pivot=_vec(j["pivot"]), axis=_vec(j["axis"]),
            rest=float(j.get("dof_value", 0.0) or 0.0), dof=j.get("dof") or None,
            dof_kind=j.get("dof_kind") or None,
            domain=(float(dom[0]), float(dom[1])) if dom is not None else None,
            cyclic=bool(j.get("cyclic")),
            drivers=tuple(sorted(j.get("drivers", ()))),
            path_pieces=list(j["path_pieces"]) if j.get("path_pieces") is not None else None,
            rail_turn=j.get("rail_turn"),
            rail_uneven=bool(j.get("rail_uneven")),
            source_ref=_local_ref(j["name"], joint_src) or _local_ref(j["name"], part_src),
            mount_source_ref=mount_ref,
            x=j.get("x"),
        ))

    drivers: Dict[str, List[str]] = {}
    for j in joints:
        for d in j.drivers:
            drivers.setdefault(d, []).append(j.id)

    refused = clips.one_clip_for_each_name(
        [(st.clip,) for st in sd.body if isinstance(st, A.AnimateStmt) and st.clip and " " not in st.clip]
        + [(st.name,) for st in sd.body if isinstance(st, A.SequenceStmt)]
        + [a["clip"] for j in graph.assembly_joints for a in j.get("animate", ()) if a.get("clip")]
        + [path for _, path in graph.clip_clocks]) or clips.one_home_for_each_clock(graph.clip_clocks)
    if refused:
        raise E.EvalError(refused)
    channels = []
    for a in E.shape_animations(sd, program, base_dir, graph.assembly_joints):
        dom = a.get("domain")
        channels.append(ChannelRec(
            name=a["name"], mode=a.get("mode", ""),
            domain=(float(dom[0]), float(dom[1])) if dom is not None else None,
            period=a.get("period"), ease=a.get("label"), clip=a["clip"][0] if a.get("clip") else None,
            steps=[{"start": s["start"], "secs": s["secs"], **({"clip": s["clip"]} if s["clip"] else {}),
                    "mode": s["mode"], "domain": list(s["domain"]), "period": s["period"], "ease": s["label"]}
                   for s in a.get("steps", ())],
        ))

    part_ids = {flat_name(p.id): p.id for p in parts}
    return AssetIR(
        shape=sd.name, source=source, param_values=params,
        params={n: dict(m) for n, m in E.shape_params(sd, program, base_dir).items()},
        channels=channels, drivers=drivers, parts=parts, anchors=anchors, joints=joints,
        instances=[InstanceNode(id=i.name, parent_part=i.parent_part,
                                parent_joint=i.parent_joint,
                                source_ref=part_src.get(i.name))
                   for i in graph.assembly_instances],
        edges=[EdgeRec(kind=e.kind, child=e.child, parent=e.parent,
                       part=e.part, host_part=e.host_part)
               for e in graph.assembly_edges],
        finishes=canonical_material_ids(
            [dataclasses.replace(f, target=_target_on_part(f.target, part_ids))
             for f in graph.assembly_finishes if not isinstance(f, G.Break)], [p.id for p in parts]),
        breaks=_breaks([f for f in graph.assembly_finishes if isinstance(f, G.Break)],
                       [p.id for p in parts], owner),
        rangesets=E.shape_rangesets(sd, program, base_dir, graph.assembly_joints),
        loadouts=E.shape_loadouts(sd, program, base_dir),
        skips=skips,
        instance_records=[_instance_record(r, _src_path) for r in raw_records],
    )


def _target_on_part(target, ids: Dict[str, str]):
    """A finish target with its owner spelled as the id of that part (AF-431). `ids` is
    `flat_name(id)` to id. A shape inside a shape gives `arm::stud::dome`, and the part is
    `arm::stud__dome`. An owner that is no part (an instance, an array) keeps its name."""
    owner = target[1]
    if isinstance(owner, str):
        owner = ids.get(flat_name(owner), owner)
    return type(target)([target[0], owner, *target[2:]])


def _breaks(found: List["G.Break"], ids: List[str], owner: Dict[str, str]) -> List[dict]:
    """The `breaks` of the wire. A name stands for the part, or for each part of an instance. A
    part is in one entry only: the shape that places an instance has the last word."""
    flat = {p: p.replace("::", "__") for p in ids}
    out: List[dict] = []
    for b in found:
        names = [n.replace("::", "__") for n in b.target[1]]
        mine = [p for p in ids if any(flat[p] == n or flat[p].startswith(n + "__") for n in names)]
        if len({owner.get(p) for p in mine}) > 1:
            from .bpy.evaluator import EvalError
            raise EvalError("E-ARG: " + vocab.BREAK_JOINT.format(", ".join(f"`{p}`" for p in mine)))
        for e in out:
            e["parts"] = [p for p in e["parts"] if p not in mine]
        out.append({"parts": mine, "with": b.fracture})
    return [e for e in out if e["parts"]]


def _instance_record(raw: dict, src_path) -> InstanceRecord:
    """One raw collector record (`aitna.instance_records`) as an `InstanceRecord`.
    The collector holds spans as 4-tuples and one source path; this is where they
    become `SourceRef`s, so the evaluator stays free of the IR wire types."""
    def ref(span, kind, name, path):
        if span is None:
            return None
        line, col, end_line, end_col = span
        return SourceRef(path=src_path(path), line=line, col=col,
                         end_line=end_line, end_col=end_col, kind=kind, name=name)

    def axes(v, i):
        return tuple(float(c) for c in v[i]) if v is not None else None

    frame, place = raw.get("frame"), raw.get("placement")
    call = raw.get("call") or {}
    spath = raw.get("source_path")
    return InstanceRecord(
        path=raw["path"],
        parent_path=raw.get("parent_path"),
        host=raw.get("host"),
        provider=raw.get("provider"),
        frames_provider=raw.get("frames_provider"),
        ordinal=int(raw.get("ordinal", 0)),
        count=int(raw.get("count", 0)),
        frame_placed=bool(raw.get("frame_placed")),
        binders=[BinderRec(name=b["name"], sort=b.get("sort"), role=b.get("role", "ordinal"),
                           value=(None if b.get("value") is None else float(b["value"])))
                 for b in raw.get("binders", [])],
        frame_origin=axes(frame, 0), frame_right=axes(frame, 1),
        frame_up=axes(frame, 2), frame_normal=axes(frame, 3),
        placement_origin=axes(place, 0), placement_right=axes(place, 1),
        placement_up=axes(place, 2), placement_normal=axes(place, 3),
        callee=call.get("callee"),
        call_args=[ArgBinding(
            name=a["name"], sort=a.get("sort"), kind=a.get("kind", "number"),
            value=(None if a.get("value") is None else float(a["value"])),
            vector=(None if a.get("vector") is None
                    else tuple(float(c) for c in a["vector"])),
            from_default=bool(a.get("from_default")),
            source_ref=ref(a.get("source_ref"), "arg", a["name"],
                           call.get("source_path")))
            for a in call.get("args", [])],
        source_ref=ref(raw.get("provider_source_ref"), "combinator",
                       raw.get("provider"), spath),
        frames_source_ref=ref(raw.get("frames_source_ref"), "combinator",
                              raw.get("frames_provider"), spath),
        call_source_ref=ref(call.get("span"), "call", call.get("callee"),
                            call.get("source_path")),
    )


def canonical_material_ids(finishes: List["G.Finish"], ids: List[str] = ()) -> List["G.Finish"]:
    """`finishes` with every `MaterialDef.mid` rewritten to its CANONICAL form.

    The evaluator mints a `mid` per MaterialDef it constructs, and that token
    carries the whole contract in one relation: two finishes share ONE backend
    material — and therefore ONE GLB slot name — exactly when their `mid`s are
    equal. The MINTED spelling is an evaluator's private business; a port that
    re-enters a sub-shape a different number of times cannot reproduce it. The
    WIRE spelling is normative, so it is derived from the relation alone: `m0`,
    `m1`, … in FIRST-APPEARANCE order over the manifest, each finish's `material`
    before its `cycle` entries. Two producers that partition the finishes the same
    way now emit the same bytes; two that partition them differently still differ.

    `evaluator.label_materials` gives each material its `label`. `ids` are the parts.

    See `spec/aitna_asset_ir.md` § "Material identity"."""
    from .bpy.evaluator import label_materials
    seen: Dict[Any, str] = {}

    def canon(m):
        if not isinstance(m, G.MaterialDef):
            return m
        key = m.mid if m.mid is not None else id(m)
        tok = seen.get(key)
        if tok is None:
            tok = seen[key] = "m%d" % len(seen)
        return dataclasses.replace(m, mid=tok)

    return [dataclasses.replace(f, material=canon(f.material),
                                cycle=[canon(c) for c in f.cycle])
            for f in label_materials(finishes, ids)]


# ---------------------------------------------------------------------------
#  Wire format
# ---------------------------------------------------------------------------
# The migration to the current wire (texture-sort plan §13). A 3.x wire names the
# R10 keys with their old spelling, and its image leaves carry no decode: the 3.x
# wire could carry an image only when its decode was the one its slot implies. A
# 4.x wire needs only the new header (5.0 added operations and changed no field).
# The Rust twin is `AssetIR::migrate`.
_RENAMED_WIRE_KEYS = {"MaterialDef": ("base_color", "base_colour"),
                      "TextureDef": ("colors", "colours")}
# The decode each MaterialDef channel implies for an image leaf: a colour slot
# reads sRGB, a scalar slot reads linear.
_SLOT_DECODE = {"base_colour": "srgb", "emission": "srgb",
                "metallic": "linear", "roughness": "linear", "normal": "linear"}


def migrate_wire(data: dict) -> dict:
    """A 3.x to 9.x wire `data`, upgraded to the current wire (10.0). A new
    dict; `data` is not changed. The owner of each finish target of a 3.x to 8.x wire becomes the id of that part
    (AF-431). The `domain` of a joint that a formula drives stays null, because the wire has no
    formula (AF-433). A 4.x to 9.x wire gets the new header and no other change: 5.0 only added `TexOp` operations, a 5.x wire is valid
    6.0 content (every number is an INEXACT f64, a `Mat4` keeps `m`), 7.0 only
    added the node `LoftN`, 8.0 only added to the patterns, 9.0 added the law of a `Sweep`, an 8.x wire poses under the
    9.0 law as it did before, and its finish regions keep their form, and 10.0 added the corners of a `Sweep`, so an
    older sweep keeps its narrow section at a sharp corner. A 3.x wire takes the
    4.0 changes first:

    - The header becomes the current one.
    - R10: each `MaterialDef.base_color` becomes `base_colour`, and each
      `TextureDef.colors` becomes `colours`.
    - Each `TextureDef` gets `filter: "linear"` (the only filter 3.x could carry)
      and `decode`: for an image leaf, the decode its MaterialDef channel implies
      (`base_colour`/`emission` → `srgb`, a scalar channel → `linear`; an image
      outside a channel takes the R15 default `srgb`); for a pattern leaf, `null`.
    - The material channels stay COMPLETED: a 3.x wire wrote every channel, and a
      completed material is a valid 4.0 material. The migration cannot know
      which channels the author left unstated, so it writes no `null`.
    - No `Xf` gets a `place` mark. 3.x did not record placement, so the migration
      cannot recover it: a migrated file reads every transform as modelling, as
      the 3.x reader did (the grain of a placed copy follows the world, not the
      copy; R13).

    A 3.x wire holds no `TexOp`. Readers still REFUSE a 3.x to 9.x wire at
    the header (R16); migration is an explicit call. A wire that is not 3.x to 9.x
    raises."""
    major = data.get("aitna_ir")
    if major not in range(3, IR_MAJOR) or isinstance(major, bool):
        raise ValueError(f"migrate_wire: wire major {major!r}; "
                         f"this migration reads 3.x to {IR_MAJOR - 1}.x only")

    def current(out):
        ids = {flat_name(p["id"]): p["id"] for p in out.get("parts", [])}
        for f in out.get("finishes", []) if major < 9 else ():
            f["target"] = _target_on_part(f["target"], ids)
        out["aitna_ir"], out["aitna_ir_minor"] = IR_MAJOR, IR_MINOR
        return out

    if major > 3:
        return current(copy.deepcopy(data))

    def walk(v, chan=None):
        if isinstance(v, list):
            return [walk(x, chan) for x in v]
        if not isinstance(v, dict):
            return v
        tag = v.get("$")
        out = {}
        for k, x in v.items():
            if tag in _RENAMED_WIRE_KEYS and k == _RENAMED_WIRE_KEYS[tag][0]:
                k = _RENAMED_WIRE_KEYS[tag][1]
            out[k] = walk(x, k if tag == "MaterialDef" else None)
        if tag == "TextureDef":
            image = out.get("image")
            out["decode"] = (_SLOT_DECODE.get(chan, "srgb")
                             if isinstance(image, str) and image else None)
            out["filter"] = "linear"
        return out

    return current(walk(data))


def asset_to_json(ir: AssetIR) -> dict:
    """The versioned JSON wire form. Everything geo_to_json can carry, plus the
    asset envelope. Deterministic for a given compile (no timestamps, no ids
    invented at serialization time)."""
    def wire(v):
        if isinstance(v, SourceRef):
            return {f.name: getattr(v, f.name) for f in dataclasses.fields(v)}
        return geo_to_json(v)

    def rec(x):
        d = {}
        for f in dataclasses.fields(x):
            if (f.name in ("rail_turn", "rail_uneven")
                    or f.name in ("clip", "steps") and isinstance(x, ChannelRec)) and not getattr(x, f.name):
                continue                # an ADDITIVE key: absent, not null
            if f.name == "x" and isinstance(x, (JointNode, AnchorNode)):
                # the exact record: on the 6.0 wire only, and only when it is
                # exact (ruling Q16)
                if x.x:
                    d["x"] = _exact_record_wire(x.x)
                continue
            d[f.name] = wire(getattr(x, f.name))
        return d

    out = {
        "aitna_ir": IR_MAJOR,
        "aitna_ir_minor": IR_MINOR,
        "shape": ir.shape,
        "source": ir.source,
        # IR 6.0: an exact parameter value is a rational STRING (ruling Q9)
        "param_values": {k: _XN.param_wire(v) for k, v in ir.param_values.items()},
        "params": geo_to_json(ir.params),
        "channels": [rec(c) for c in ir.channels],
        "drivers": {k: list(v) for k, v in sorted(ir.drivers.items())},
        "parts": [rec(p) for p in ir.parts],
        "anchors": [rec(a) for a in ir.anchors],
        "joints": [rec(j) for j in ir.joints],
        "instances": [rec(i) for i in ir.instances],
        "edges": [rec(e) for e in ir.edges],
        "finishes": [geo_to_json(f) for f in ir.finishes],
        "skips": list(ir.skips),
    }
    # The OPT-IN authoring overlay. The key is ABSENT when no caller asked for
    # records, so the default wire is byte-identical to one written before the
    # overlay existed — that identity is what `test_ir_wire` and `ir_equiv`
    # grade, and it is why the overlay does NOT take a wire minor.
    if ir.breaks:
        out["breaks"] = [geo_to_json(b) for b in ir.breaks]
    if ir.rangesets:
        out["rangesets"] = ir.rangesets
    if ir.loadouts:
        out["loadouts"] = ir.loadouts
    if ir.instance_records:
        out["instance_records"] = [_instance_record_json(r) for r in ir.instance_records]
    return out


def _instance_record_json(r: InstanceRecord) -> dict:
    def ref(v):
        return None if v is None else {f.name: getattr(v, f.name)
                                       for f in dataclasses.fields(v)}

    def vec(v):
        return None if v is None else [float(c) for c in v]

    return {
        "path": r.path, "parent_path": r.parent_path, "host": r.host,
        "provider": r.provider,
        "frames_provider": r.frames_provider, "ordinal": r.ordinal,
        "count": r.count, "frame_placed": r.frame_placed,
        "binders": [{"name": b.name, "sort": b.sort, "role": b.role,
                     "value": b.value} for b in r.binders],
        "frame_origin": vec(r.frame_origin), "frame_right": vec(r.frame_right),
        "frame_up": vec(r.frame_up), "frame_normal": vec(r.frame_normal),
        "placement_origin": vec(r.placement_origin),
        "placement_right": vec(r.placement_right),
        "placement_up": vec(r.placement_up),
        "placement_normal": vec(r.placement_normal),
        "callee": r.callee,
        "call_args": [{"name": a.name, "sort": a.sort, "kind": a.kind,
                       "value": a.value, "vector": vec(a.vector),
                       "from_default": a.from_default,
                       "source_ref": ref(a.source_ref)} for a in r.call_args],
        "source_ref": ref(r.source_ref),
        "frames_source_ref": ref(r.frames_source_ref),
        "call_source_ref": ref(r.call_source_ref),
    }


def _instance_record_from_json(d: dict) -> InstanceRecord:
    def ref(v):
        return SourceRef(**v) if isinstance(v, dict) else None

    def vec(v):
        return None if v is None else tuple(float(c) for c in v)

    return InstanceRecord(
        path=d["path"], parent_path=d.get("parent_path"), host=d.get("host"),
        provider=d.get("provider"), frames_provider=d.get("frames_provider"),
        ordinal=int(d.get("ordinal", 0)), count=int(d.get("count", 0)),
        frame_placed=bool(d.get("frame_placed")),
        binders=[BinderRec(name=b["name"], sort=b.get("sort"),
                           role=b.get("role", "ordinal"), value=b.get("value"))
                 for b in d.get("binders", [])],
        frame_origin=vec(d.get("frame_origin")), frame_right=vec(d.get("frame_right")),
        frame_up=vec(d.get("frame_up")), frame_normal=vec(d.get("frame_normal")),
        placement_origin=vec(d.get("placement_origin")),
        placement_right=vec(d.get("placement_right")),
        placement_up=vec(d.get("placement_up")),
        placement_normal=vec(d.get("placement_normal")),
        callee=d.get("callee"),
        call_args=[ArgBinding(name=a["name"], sort=a.get("sort"),
                              kind=a.get("kind", "number"), value=a.get("value"),
                              vector=vec(a.get("vector")),
                              from_default=bool(a.get("from_default")),
                              source_ref=ref(a.get("source_ref")))
                   for a in d.get("call_args", [])],
        source_ref=ref(d.get("source_ref")),
        frames_source_ref=ref(d.get("frames_source_ref")),
        call_source_ref=ref(d.get("call_source_ref")),
    )


# The exact record of a joint or an anchor on the 6.0 wire (ruling Q16): an
# object whose members are an exact scalar (`rest`) or a list of three exact
# expressions (`pivot`, `axis`, `origin`, `up`, `right`).
_EXACT_RECORD_SCALARS = ("rest",)


def _exact_record_wire(xr: dict) -> dict:
    return {k: (_XN.to_wire(v) if k in _EXACT_RECORD_SCALARS
                else [_XN.to_wire(c) for c in v])
            for k, v in sorted(xr.items())}


def _exact_record_from_wire(v) -> dict:
    if not isinstance(v, dict):
        raise ValueError(f"asset_from_json: an exact record is an object, got {v!r}")
    return {k: (_XN.from_wire(e) if k in _EXACT_RECORD_SCALARS
                else tuple(_XN.from_wire(c) for c in e))
            for k, e in v.items()}


def _rec_from(cls, d: dict):
    names = {f.name for f in dataclasses.fields(cls)}
    vals = {}
    for k, v in d.items():
        if k not in names:
            continue
        if k == "x" and cls in (JointNode, AnchorNode):
            vals[k] = _exact_record_from_wire(v) if v is not None else None
            continue
        if k in ("source_ref", "mount_source_ref", "placement_source_ref",
                 "origin_x_source_ref", "origin_y_source_ref", "origin_z_source_ref",
                 "axis_x_source_ref", "axis_y_source_ref", "axis_z_source_ref",
                 "up_x_source_ref", "up_y_source_ref", "up_z_source_ref",
                 "axis_start_x_source_ref", "axis_start_y_source_ref", "axis_start_z_source_ref",
                 "axis_end_x_source_ref", "axis_end_y_source_ref", "axis_end_z_source_ref",
                 "mount_origin_x_source_ref", "mount_origin_y_source_ref",
                 "mount_origin_z_source_ref",
                 "mount_normal_x_source_ref", "mount_normal_y_source_ref",
                 "mount_normal_z_source_ref",
                 "mount_up_x_source_ref", "mount_up_y_source_ref",
                 "mount_up_z_source_ref",
                 "mount_axis_x_source_ref", "mount_axis_y_source_ref",
                 "mount_axis_z_source_ref",
                 "placement_origin_x_source_ref", "placement_origin_y_source_ref",
                 "placement_origin_z_source_ref",
                 "placement_normal_x_source_ref", "placement_normal_y_source_ref",
                 "placement_normal_z_source_ref",
                 "placement_up_x_source_ref", "placement_up_y_source_ref",
                 "placement_up_z_source_ref",
                 "rotate_x_source_ref", "rotate_y_source_ref", "rotate_z_source_ref",
                 "scale_source_ref",
                 "placement_x_source_ref", "placement_y_source_ref", "placement_z_source_ref",
                 "scale_x_source_ref", "scale_y_source_ref", "scale_z_source_ref"):
            vals[k] = SourceRef(**v) if isinstance(v, dict) else None
        else:
            vals[k] = geo_from_json(v)
    return cls(**vals)


def asset_from_json(data: dict) -> AssetIR:
    major = data.get("aitna_ir")
    speaks = IR_MAJOR
    if major != speaks or isinstance(major, bool):
        hint = (f" — `migrate_wire` upgrades a {major}.x wire"
                if major in range(3, speaks) else
                " — a newer Aitna wrote this file, so read it with that version"
                if isinstance(major, int) and major > speaks else "")
        raise ValueError(
            f"asset_from_json: wire major {major!r}, this reader speaks aitna_ir "
            f"{speaks}.x (a different major is a breaking change){hint}")
    # MINOR is forward-compatible: a higher wire minor just carries additive
    # optional fields this reader may not use — accepted, unknown keys ignored by
    # the decoders below. (No check needed; documented for the contract.)
    for f in data.get("finishes", []):
        # a reader that dropped the word would paint the whole operand
        sel = f["target"][2] if len(f.get("target", ())) > 2 else None
        made = sel.get("made") if isinstance(sel, dict) else None
        if made is not None and made not in vocab.MADE_BY:
            raise ValueError(f"asset_from_json: this reader does not know `made: {made}`")

    def fix_joint(j: JointNode) -> JointNode:
        if isinstance(j.drivers, list):
            j.drivers = tuple(j.drivers)
        if isinstance(j.rail_turn, list):
            j.rail_turn = tuple(j.rail_turn)
        # `path_pieces` decodes through `geo_from_json` into the geo piece
        # dataclasses already — a one-piece list never collapses to a bare tuple
        # the way the old point polyline could, because every piece is a tagged
        # object. Nothing to repair here.
        return j

    return AssetIR(
        shape=data["shape"],
        source=data.get("source"),
        param_values=dict(data.get("param_values", {})),
        params=geo_from_json(data.get("params", {})),
        channels=[_rec_from(ChannelRec, c) for c in data.get("channels", [])],
        drivers={k: list(v) for k, v in data.get("drivers", {}).items()},
        parts=[_rec_from(PartNode, p) for p in data.get("parts", [])],
        anchors=[_rec_from(AnchorNode, a) for a in data.get("anchors", [])],
        joints=[fix_joint(_rec_from(JointNode, j)) for j in data.get("joints", [])],
        instances=[_rec_from(InstanceNode, i) for i in data.get("instances", [])],
        edges=[_rec_from(EdgeRec, e) for e in data.get("edges", [])],
        finishes=[geo_from_json(f) for f in data.get("finishes", [])],
        breaks=[geo_from_json(b) for b in data.get("breaks", [])],
        rangesets=data.get("rangesets", []),
        loadouts=data.get("loadouts", []),
        skips=list(data.get("skips", [])),
        instance_records=[_instance_record_from_json(r)
                          for r in data.get("instance_records", [])],
    )
