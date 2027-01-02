//! The canonical asset IR wire model — the backend-neutral compiled form of one
//! Aitna shape, a port of the data model + wire codec in `aitna/ir.py`.
//!
//! This is the READ/WRITE model the wasm IDE and the CLI share: `AssetIR`
//! deserializes and re-serializes the `aitna_ir` JSON wire byte-for-byte (see
//! `tests/ir_wire.rs`, which round-trips the committed goldens). It is only
//! available with the `serde` feature.
//!
//! Scope: this module models the wire *structure* faithfully and losslessly.
//! The structural fields every backend reads (ids, kinds, parentage, pivots,
//! axes, paths, domains, drivers, channels) are typed; the long tail of
//! per-axis `*_source_ref` provenance and placement/mount detail is carried
//! verbatim as JSON via a flattened catch-all, so nothing is dropped. The `geo`
//! payloads and `finishes` stay as generic JSON values here — the symbolic Geo
//! tree is interpreted by the evaluator/realizer, not by the wire model.
//!
//! `IR_MAJOR.IR_MINOR` is the wire version (glTF-style): a reader rejects a
//! different major; a higher minor is forward-compatible (additive optional
//! fields, ignored if unknown).

pub(crate) use crate::clock::Stamp;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Wire major — a breaking change (renamed/removed/re-typed field) bumps this.
// v4 (texture-sort plan §8, R16; DECISIONS "IR 4.0 is ONE release commit"):
// five incompatible changes ship together as the first 4.0 emission. (1) R10:
// the MaterialDef key `base_color` is `base_colour` and the TextureDef key
// `colors` is `colours`, the same words as the source keys. (2) A new node
// `TexOp` (`{"$": "TexOp", "op": "mix", "args": [a, b, m]}`) carries a composed
// texture. (3) An image TextureDef carries `decode` (`srgb` | `linear`, R15) and
// `filter` (`linear` | `nearest`, R6). (4) A MaterialDef channel the author did
// not state is `null` (`∅`, plan §6); a consumer fills it with
// `geo::complete_json`. (5) An `Xf` that PLACES its child carries
// `"place": true` (R13, R18). A 3.x reader would drop a `TexOp` channel, ignore
// a decode, misread a `null` channel and texture a placed copy in the wrong
// space, so it must reject, not mis-render. [`AssetIR::migrate`] upgrades a
// 3.x wire on request.
// v5 (texture-sort plan step 2, §8 "After 4.0"): `TexOp` gains six operations
// — `mul`, `add` and `sub` (the lifted `*`, `+`, `-`, args [a, b]) and
// `smoothstep`, `clamp` and `remap` (args [t, lo, hi]). A 4.0 reader REFUSES a
// `TexOp` whose `op` it does not know, so it cannot accept any minor that holds
// one: a new operation takes a new major. No other field changes, so a 4.0
// wire IS a 5.0 wire under a new header; [`AssetIR::migrate`] upgrades 3.x and
// 4.x alike.
// v6 (`W-ZFIGHT` Part 2, the exact value layer; DECISIONS "The value layer is
// EXACT; a float is a lowering"): an exact value is a tagged expression over
// the closed node set of opsem §7.1 (`crate::wire6`). A `Mat4` writes its
// CHAIN of factors (`x`) in place of `m`, a prim's params, an extrude's height
// and a revolve's angle write their exact values, `param_values` writes a
// rational string, and a joint or an anchor carries its exact record `x`
// beside its lowering (ruling Q16). MAJOR because `Xf` changes meaning. A 5.x
// wire IS valid 6.0 content (every number is an INEXACT f64, a `Mat4` keeps
// `m`), so [`AssetIR::migrate`] changes only its header.
// v7 (`loft([a, b, c])`; DECISIONS "A loft through three or more sections is
// smooth"): a new geo node `LoftN` holds the sections of such a loft, their matched
// exact curves and `ruled`. MAJOR because a 6.x reader cannot draw the node. No other
// field changes, so a 6.0 wire IS a 7.0 wire under a new header.
// v8 (patterns in a frame): a pattern leaf
// holds `frame` and `stretch`, `pattern` has the word `rings`, and `TexOp` has the
// operation `phase` (`aitna_asset_ir.md`, "Texture and material values"). MAJOR because
// a 7.x reader ignores the two keys and reads `rings` as `gradient`: it draws a wrong
// surface and reports nothing. A 7.0 wire IS an 8.0 wire under a new header.
// v9 is MAJOR because an 8.x reader ignores the new keys, draws the file wrong and gives no message.
// An 8.x wire IS a 9.0 wire under a new header, but for the owner of a finish target.
// - The travel rail of a copy (AF-39): the geometry of a part on the carriage of a posed
//   instance no longer holds the pose, and a `travel` joint has the keys `rail_turn` and
//   `rail_uneven`. An 8.x reader rolls the carriage of a turned copy wrongly.
// - `sweep(…, scale:, twist:, up:)`: a `Sweep` holds `law`, `up`, `start` and `end`, and with no `up`
//   it stands in the frame law (`frame_law.rs`). An 8.x reader draws a straight section with another roll.
// - `bend(…, along:)`: the node `Bend`, which an 8.x reader cannot draw.
// - The faces of each copy (AF-235): a `normal` region of a finish holds `copies`, one
//   direction for each copy of an array, and `of`, the name of the target. An 8.x reader paints
//   each copy by the direction of the first one.
// - The owner of a finish target is the id of the part (AF-431): it had another spelling for a
//   shape inside a shape. `AssetIR::migrate` repairs that.
// - `domain` of a joint that a formula drives holds the exact range, where it is known (AF-433).
// - The mark kind `region`, a decal of any flat shape, which an 8.x reader draws as a rectangle.
// - An `Arc` in `path_pieces` can also be an ellipse (AF-306), whose speed is not constant. An 8.x
//   reader puts the follower at a wrong place of the curve.
// - The mark keys `sticker` and `cells`, a decal on a cone, a sphere or a tube. An 8.x reader draws
//   it flat.
// v10 is MAJOR for the same reason.
// - The sharp corners of a sweep: a `Sweep` holds `corners` and `pivot`. A 9.x reader ignores them and
//   draws the corner with a narrow section (AF-523). A 9.x wire IS a 10.0 wire under a new header.
// v3 (DECISIONS "The wire carries pieces only; the canonical sampler is spec
// text", 2026-08-02): `JointNode.path` — a sampled polyline — is GONE, replaced
// by `JointNode.path_pieces`, the travel rail's EXACT curve in world space. A v2
// reader handed a v3 wire finds no `path` and poses every travel joint at the
// IDENTITY, so it must reject on the major rather than mis-render.
// v2 (DECISIONS 8c88f54): `finishes` carries EVERY finish — the shape's OWN
// direct/composition-site finishes plus the propagated instanced ones — so a v1
// decoder that re-derived direct finishes must reject a v2 wire.
pub const IR_MAJOR: u32 = 10;
/// Wire minor — an additive optional field bumps this.
/// 10.0: BREAKING — the corners of a `Sweep`, above.
/// 9.0: BREAKING — the travel rail and the faces of a copy, the fields of `Sweep`, the finish targets and a decal of any flat shape, above.
/// 8.1: optional keys that change no picture: `density` of a material, `covers` of a finish, `breaks`.
/// 8.0: BREAKING — the frame, `rings` and `phase` of a pattern, above.
/// 7.0: BREAKING — the node `LoftN` above.
/// 6.0: BREAKING — the exact value layer above.
/// 5.0: BREAKING — the six `TexOp` operations above.
/// 4.0: BREAKING — the five texture-sort changes above (R16).
/// 3.2: a SOLITARY relief's `MeshData` carries per-face `spans`, and a
/// relief-sugar finish TARGET carries the relief statement's span in the same
/// field (`spec/aitna_asset_ir.md` § "Relief identity"). The identity opsem
/// §3.9 names now rides the wire, so a consumer finishes one mark of many.
/// 3.1: a geo `MaterialDef` carries `mid`, the material IDENTITY token
/// (`spec/aitna_asset_ir.md` § "Material identity"). A backend partitions the
/// finishes by it and derives the GLB slot names from that partition.
/// 3.0: BREAKING — `JointNode.path` removed, `JointNode.path_pieces` added; a
/// reader recovers a polyline by the CANONICAL sampling law of spec
/// `aitna_operational_semantics.md` §3.7.1 (`curve::sample_pieces`).
/// 2.2: `AnchorNode` gains the region payload (`kind="region"` + nullable
/// `region_form/region_host/region_u0..region_v1`) — a Surface-valued anchor
/// now emits a node. 2.1: geo `Bevel` nodes carry a `segments` cut-count field
/// (default 1).
pub const IR_MINOR: u32 = 0;

/// Refuse a `TexOp` anywhere in `v` whose `op` is not in [`crate::geo::TEX_OPS`].
/// The Python twin is the check in `ir.geo_from_json`.
fn require_known_tex_ops(v: &Value) -> Result<(), String> {
    match v {
        Value::Object(m) => {
            if m.get("$").and_then(Value::as_str) == Some("TexOp") {
                let op = m.get("op").unwrap_or(&Value::Null);
                if !op
                    .as_str()
                    .is_some_and(|o| crate::geo::TEX_OPS.contains(&o))
                {
                    return Err(format!(
                        "from_wire: unknown texture operation {op} (this reader knows {})",
                        crate::geo::TEX_OPS.join(", ")
                    ));
                }
            }
            m.values().try_for_each(require_known_tex_ops)
        }
        Value::Array(a) => a.iter().try_for_each(require_known_tex_ops),
        _ => Ok(()),
    }
}

/// The decode each MaterialDef channel implies for an image leaf on a 3.x wire:
/// a colour slot reads sRGB, a scalar slot reads linear.
const SLOT_DECODE: &[(&str, &str)] = &[
    ("base_colour", "srgb"),
    ("emission", "srgb"),
    ("metallic", "linear"),
    ("roughness", "linear"),
    ("normal", "linear"),
];

/// One node of the 3.x step of [`AssetIR::migrate`]. `chan` is the MaterialDef channel
/// that holds `v`, when one does.
fn migrate_node(v: &Value, chan: Option<&str>) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(|x| migrate_node(x, chan)).collect()),
        Value::Object(m) => {
            let tag = m.get("$").and_then(Value::as_str);
            let mut out = serde_json::Map::new();
            for (k, x) in m {
                let k = match (tag, k.as_str()) {
                    (Some("MaterialDef"), "base_color") => "base_colour",
                    (Some("TextureDef"), "colors") => "colours",
                    _ => k.as_str(),
                };
                let inner = if tag == Some("MaterialDef") {
                    Some(k)
                } else {
                    None
                };
                out.insert(k.to_string(), migrate_node(x, inner));
            }
            if tag == Some("TextureDef") {
                let image = out
                    .get("image")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty());
                let decode = if image {
                    let d = SLOT_DECODE
                        .iter()
                        .find(|(c, _)| Some(*c) == chan)
                        .map_or("srgb", |(_, d)| *d);
                    Value::from(d)
                } else {
                    Value::Null
                };
                out.insert("decode".into(), decode);
                out.insert("filter".into(), Value::from("linear"));
            }
            Value::Object(out)
        }
        _ => v.clone(),
    }
}

/// The owner of each finish target becomes the id of that part (AF-431). A shape inside a
/// shape gives `arm::stud::dome`, and the part is `arm::stud__dome`. An owner that is no part
/// (an instance, an array) keeps its name. `ir.py::_target_on_part`.
pub(crate) fn finishes_on_part_ids<'a>(finishes: &mut [Value], parts: impl Iterator<Item = &'a str>) {
    let ids: std::collections::HashMap<String, &str> = parts.map(|p| (p.replace("::", "__"), p)).collect();
    for f in finishes {
        let Some(owner) = f.get_mut("target").and_then(|t| t.get_mut(1)) else { continue };
        if let Some(id) = owner.as_str().and_then(|o| ids.get(&o.replace("::", "__"))) {
            *owner = Value::from(*id);
        }
    }
}

/// Source-level provenance for one authored declaration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceRef {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub line: i64,
    #[serde(default)]
    pub col: i64,
    #[serde(default)]
    pub end_line: i64,
    #[serde(default)]
    pub end_col: i64,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
}

/// A part — a leaf mesh with its symbolic Geo payload and placement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartNode {
    pub id: String,
    #[serde(default)]
    pub geo: Value,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub attach_parent: Option<String>,
    #[serde(default)]
    pub instance: Option<String>,
    /// The exact curves that the `Path` nodes of `geo` sample. This field is NOT
    /// on the wire, exactly like `Path.pieces`; the shading normals read it
    /// (`realize::realize_part`).
    #[serde(skip)]
    pub curves: Vec<crate::geo::Curve>,
    /// The names from the root to this part, each with the indices of its copy:
    /// `legs::0__post` is `[("legs", [0]), ("post", [])]`. The compiler writes it when it
    /// makes the id, because the text of an id cannot say it: a part can have the name
    /// `arm__2` with no array. It is NOT on the wire. The merge of an export reads it.
    #[serde(skip)]
    pub names: Vec<(String, Vec<usize>)>,
    /// Placement + provenance detail (`placement_*`, `rotate_*`, `scale_*`,
    /// `source_ref`, …) carried verbatim.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A joint — one articulated degree of freedom.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JointNode {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub mount: Option<String>,
    #[serde(default)]
    pub pivot: Vec<f64>,
    #[serde(default)]
    pub axis: Vec<f64>,
    #[serde(default)]
    pub rest: f64,
    #[serde(default)]
    pub dof: Option<String>,
    #[serde(default)]
    pub dof_kind: Option<String>,
    #[serde(default)]
    pub domain: Option<Vec<f64>>,
    #[serde(default)]
    pub cyclic: bool,
    #[serde(default)]
    pub drivers: Vec<String>,
    /// travel: the rail's EXACT curve in WORLD space — an ordered list of geo
    /// pieces, never a sampled polyline and never a declared sample count
    /// (wire 3.0). A pose reads this curve exactly (`curve::PathRead`). A reader
    /// that needs one agreed polyline takes the CANONICAL
    /// sampling of spec §3.7.1 (`curve::sample_pieces`).
    #[serde(default)]
    pub path_pieces: Option<Vec<crate::geo::Piece>>,
    /// travel: the rotation that the pose of an instance gave to the rail, nine numbers
    /// row by row. The carriage keeps its roll in the turned frame
    /// ([`crate::rigmath::travel_turn`]). `None` for no rotation, and the wire then
    /// has no key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_turn: Option<crate::rigmath::Turn>,
    /// travel: a pose scaled a rail that bends, and not by one factor. What the carriage
    /// holds is then right at the rest pose alone (`W-RAIL-SCALE`). The wire has the key
    /// only when it is true.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rail_uneven: bool,
    /// IR 6.0 (`W-ZFIGHT` Part 2, ruling Q16): the EXACT `pivot` / `axis` /
    /// `rest`, beside their lowering in the fields above, in its wire form
    /// (`{"pivot": [e, e, e], "axis": [e, e, e], "rest": e}`, the exact
    /// members only). `None` when nothing is exact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Value>,
    /// Mount + provenance detail (`mount_*`, `*_source_ref`) carried verbatim.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
    /// Not wire data. `rest` at each further value of a param that
    /// [`crate::compile::joint_rests`] asks for. Empty when `rest` is the same at
    /// each of them.
    #[serde(skip)]
    pub(crate) lanes: Vec<RestLane>,
    /// Not wire data. From the unit in which the author writes the DOF to the unit of
    /// `rest` and `domain`: the length of the rail for a `ratio` slide, a full turn for a
    /// `ratio` hinge. The range of an `animate` line takes it ([`JointNode::sweep`]).
    #[serde(skip, default = "one")]
    pub dof_scale: f64,
    /// Not wire data. The `animate` lines that the shape of this joint has for it: one, or
    /// one in each clip. An instance keeps them at each level, so the outermost shape has them.
    #[serde(skip)]
    pub(crate) animate: Vec<Stamp>,
    /// Not wire data. The clocks of instances ([`crate::clock::Clock`]) that move the DOF.
    /// `drivers` has the params of the outermost shape only.
    #[serde(skip)]
    pub(crate) clocks: std::collections::BTreeSet<String>,
    /// Not wire data. The target of the joint names a PLACE: a Frame, or a direction of one
    /// (`f.normal`). Any other axis is a line, and `pivot` is a point of it that means nothing.
    #[serde(skip)]
    pub(crate) place: bool,
}

fn one() -> f64 {
    1.0
}

impl JointNode {
    /// The range of a channel that drives this joint, in the unit of `rest`: the `over`
    /// range of its `animate` line, or else the domain of the joint.
    pub(crate) fn sweep(&self, over: Option<(f64, f64)>) -> Option<(f64, f64)> {
        let k = self.dof_scale;
        over.map(|(lo, hi)| (lo * k, hi * k)).or(match self.domain.as_deref() {
            Some([lo, hi]) => Some((*lo, *hi)),
            _ => None,
        })
    }
}

/// [`JointNode::rest`] at one lane, with its exact value where it has one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RestLane {
    pub(crate) rest: f64,
    pub(crate) x: Option<crate::exactnum::Exact>,
}

/// An anchor — a named point/axis/frame/region.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnchorNode {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub origin: Vec<f64>,
    #[serde(default)]
    pub axis: Option<Vec<f64>>,
    #[serde(default)]
    pub up: Option<Vec<f64>>,
    #[serde(default)]
    pub right: Option<Vec<f64>>,
    /// Region payload (wire 2.2, `kind="region"` only — null on every other
    /// kind). `region_form` is "subsurf" today ("disc"/"quad" reserved);
    /// `region_host` the part the chart lives on; `region_u0..region_v1` the
    /// chart window in ROOT chart coordinates. `origin/axis/up/right` hold the
    /// region's CENTRE frame (subsumption: frame consumers read it unchanged).
    #[serde(default)]
    pub region_form: Option<String>,
    #[serde(default)]
    pub region_host: Option<String>,
    #[serde(default)]
    pub region_u0: Option<f64>,
    #[serde(default)]
    pub region_u1: Option<f64>,
    #[serde(default)]
    pub region_v0: Option<f64>,
    #[serde(default)]
    pub region_v1: Option<f64>,
    /// IR 6.0 (ruling Q16): the EXACT `origin` / `axis` / `up` / `right` of an
    /// `axis` or `frame` anchor, in its wire form; `None` when inexact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Value>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// An instance boundary — an instancing part and what carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstanceNode {
    pub id: String,
    #[serde(default)]
    pub parent_part: Option<String>,
    #[serde(default)]
    pub parent_joint: Option<String>,
    #[serde(default)]
    pub source_ref: Option<SourceRef>,
}


/// Source provenance for one instance-record datum. Distinct from [`SourceRef`]:
/// a record's `name` is NULL where the datum names no head — `place (<piped
/// frames>)` has a frame span but no frame-generator name — and the reference
/// writes that null on the wire (`ir.py::_instance_record`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordRef {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub line: i64,
    #[serde(default)]
    pub col: i64,
    #[serde(default)]
    pub end_line: i64,
    #[serde(default)]
    pub end_col: i64,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// One closure binder of a distribution, as the provider bound it for this copy.
/// `role` follows the ordinal law (`DECISIONS.md`, "The closure binder names what
/// the PROVIDER supplies"): `ordinal` carries the copy index in `value`, `frame`
/// carries the placement frame, which the record holds in `frame_*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BinderRec {
    pub name: String,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub value: Option<f64>,
}

/// One argument the copy passed into the sub-shape it instances. `kind` is
/// `number`, `vector`, `bool`, or the value's type name when the value is not a
/// number — the record explains a placement, it does not duplicate the value
/// layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArgBinding {
    pub name: String,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub vector: Option<Vec<f64>>,
    #[serde(default)]
    pub from_default: bool,
    #[serde(default)]
    pub source_ref: Option<RecordRef>,
}

/// One realized copy of a distribution — the OPT-IN authoring overlay of the
/// recorded compile entry. See `spec/aitna_asset_ir.md` § "Instance-context
/// records" for the three rules and the field law.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstanceRecord {
    /// The copy's address, e.g. `heliostat_field::0__1`.
    pub path: String,
    #[serde(default)]
    pub parent_path: Option<String>,
    /// The seat host of the record's part statement, as a graph-local part id
    /// (`spec/aitna_asset_ir.md`, "Seat hosts" + the overlay's `host` law).
    /// `None` when no single host resolves statically.
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub frames_provider: Option<String>,
    #[serde(default)]
    pub ordinal: i64,
    #[serde(default)]
    pub count: i64,
    /// The closure consumed a `Frame` binder and placed the copy itself.
    #[serde(default)]
    pub frame_placed: bool,
    #[serde(default)]
    pub binders: Vec<BinderRec>,
    /// The placement frame the distribution GENERATED for this copy (origin plus
    /// the basis columns). Null when the provider folds (`chain`) or reflects
    /// (`mirror`) instead of laying frames down.
    #[serde(default)]
    pub frame_origin: Option<Vec<f64>>,
    #[serde(default)]
    pub frame_right: Option<Vec<f64>>,
    #[serde(default)]
    pub frame_up: Option<Vec<f64>>,
    #[serde(default)]
    pub frame_normal: Option<Vec<f64>>,
    /// The pose the distribution APPLIED to the copy.
    #[serde(default)]
    pub placement_origin: Option<Vec<f64>>,
    #[serde(default)]
    pub placement_right: Option<Vec<f64>>,
    #[serde(default)]
    pub placement_up: Option<Vec<f64>>,
    #[serde(default)]
    pub placement_normal: Option<Vec<f64>>,
    #[serde(default)]
    pub callee: Option<String>,
    #[serde(default)]
    pub call_args: Vec<ArgBinding>,
    #[serde(default)]
    pub source_ref: Option<RecordRef>,
    #[serde(default)]
    pub frames_source_ref: Option<RecordRef>,
    #[serde(default)]
    pub call_source_ref: Option<RecordRef>,
}

/// One typed relationship edge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeRec {
    pub kind: String,
    pub child: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub host_part: Option<String>,
}

/// One seat: the place of the target where the port of the part landed, before the pose of the rig.
#[derive(Clone, Debug, PartialEq)]
pub struct Seat {
    /// A part of the shape, or an instance.
    pub part: String,
    /// The joint that seats the part. `None` for an `attach`.
    pub joint: Option<String>,
    /// The part that the target is on, when there is one.
    pub host: Option<String>,
    /// The number of the copy, for the copies of an array that seat one by one.
    pub copy: Option<usize>,
    /// The line of the statement.
    pub line: i64,
    pub point: [f64; 3],
    /// The normal of the target, away from its solid.
    pub normal: [f64; 3],
}

/// One `animate` channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelRec {
    pub name: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub domain: Option<Vec<f64>>,
    #[serde(default)]
    pub period: Option<f64>,
    #[serde(default)]
    pub ease: Option<String>,
    /// The `clip` that holds the line. The key is absent for a line outside each clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
    /// The steps of a channel of a `sequence`. The key is absent for each other line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepRec>,
}

/// What one step of a `sequence` gives to a channel. The times are in seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepRec {
    pub start: f64,
    pub secs: f64,
    /// The clip of the step. The key is absent for a step with no name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
    pub mode: String,
    pub domain: [f64; 2],
    pub period: f64,
    pub ease: Option<String>,
}

/// A `rangeset` of the shape: its axes take each value of their ranges in each combination.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RangesetRec {
    pub name: String,
    pub axes: Vec<RangesetAxisRec>,
}

/// One axis of a [`RangesetRec`]: a param, or a joint in the unit of its `rest`. It has a `range`, or
/// the one value `at`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RangesetAxisRec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
}

/// A `loadout` of the shape. `values` is what `--params` takes ([`crate::picks::open`]): the name of the
/// option of a pick, else a number as in `param_values`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoadoutRec {
    pub name: String,
    pub values: BTreeMap<String, Value>,
}

/// Parts that break with one set of cracks. The parts are whole in `parts`: a consumer
/// that can use the pieces makes them ([`crate::pieces`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BreakRec {
    pub parts: Vec<String>,
    /// A `Geo::Fracture` with no child.
    pub with: Value,
}

/// The canonical asset IR — the exact `asset_to_json` wire envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssetIR {
    pub aitna_ir: u32,
    pub aitna_ir_minor: u32,
    pub shape: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    #[serde(serialize_with = "crate::ir::ser_param_values", deserialize_with = "crate::ir::de_param_values")]
    pub param_values: BTreeMap<String, crate::exactnum::Num>,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub channels: Vec<ChannelRec>,
    #[serde(default)]
    pub drivers: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub parts: Vec<PartNode>,
    #[serde(default)]
    pub anchors: Vec<AnchorNode>,
    #[serde(default)]
    pub joints: Vec<JointNode>,
    #[serde(default)]
    pub instances: Vec<InstanceNode>,
    #[serde(default)]
    pub edges: Vec<EdgeRec>,
    /// The `decal` record of a mark also holds [`MARK_NAME`], which is not wire data.
    #[serde(default, serialize_with = "ser_finishes")]
    pub finishes: Vec<Value>,
    /// The names of materials that the program gives: a `name:`, or the name of a `let`, of a `fn` or
    /// of a texture. A name that the compiler makes from a part, `lid_finish`, is not here.
    /// It is NOT on the wire. The merge of an export reads it.
    #[serde(skip)]
    pub material_names: std::collections::BTreeSet<String>,
    /// Where each `attach`, and each joint that seats a part, put it. Only the statements of this
    /// shape are here, and not those of its instances. It is NOT on the wire:
    /// [`crate::measure`] reads it.
    #[serde(skip)]
    pub seats: Vec<Seat>,
    /// One entry for each `break` statement. The key is absent when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<BreakRec>,
    /// The `rangeset` of the shape, in its order. The key is absent when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rangesets: Vec<RangesetRec>,
    /// The `loadout` of the shape, in its order. The key is absent when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loadouts: Vec<LoadoutRec>,
    #[serde(default)]
    pub skips: Vec<String>,
    /// The OPT-IN authoring overlay: empty unless the caller compiled through
    /// the recorded entry point. It never reaches the default wire — the key is
    /// ABSENT when the list is empty, so a default compile emits the bytes it
    /// emitted before the overlay existed, and the overlay takes NO wire minor.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instance_records: Vec<InstanceRecord>,
    /// The pose of each copy of the arrays and of each instance, for the finishes of a shape
    /// that a parent instances (AF-235). It is no part of the wire.
    #[serde(skip)]
    pub(crate) copy_frames: Unwired<Vec<(String, crate::mat4::Mat4)>>,
    /// Not wire data. The params that an instance animates itself.
    #[serde(skip)]
    pub(crate) clocks: Vec<crate::clock::Clock>,
}

/// A value beside the wire: two assets with one wire are equal, whatever it holds.
#[derive(Clone, Debug, Default)]
pub(crate) struct Unwired<T>(pub(crate) T);

impl<T> PartialEq for Unwired<T> {
    fn eq(&self, _: &Unwired<T>) -> bool {
        true
    }
}

/// The key of a `decal` record that holds the name of its `surface`. The wire does not carry it.
pub const MARK_NAME: &str = "surface";

/// The finishes as the wire holds them: without the names of the marks.
pub fn wire_finishes(finishes: &[Value]) -> Vec<Value> {
    let mut out = finishes.to_vec();
    for f in &mut out {
        if let Some(d) = f.pointer_mut("/target/2/decal").and_then(Value::as_object_mut) {
            d.remove(MARK_NAME);
        }
    }
    out
}

fn ser_finishes<S: serde::Serializer>(v: &[Value], s: S) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(&wire_finishes(v), s)
}

/// `param_values` on the wire (`exactnum::param_wire`).
pub fn ser_param_values<S: serde::Serializer>(
    v: &BTreeMap<String, crate::exactnum::Num>,
    s: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut m = s.serialize_map(Some(v.len()))?;
    for (k, n) in v {
        m.serialize_entry(k, &crate::exactnum::param_wire(n))?;
    }
    m.end()
}

/// `param_values` read back (`exactnum::param_value`).
pub fn de_param_values<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, crate::exactnum::Num>, D::Error> {
    let raw: BTreeMap<String, Value> = serde::Deserialize::deserialize(d)?;
    raw.into_iter()
        .map(|(k, v)| crate::exactnum::param_value(&v).map(|n| (k, n)).map_err(serde::de::Error::custom))
        .collect()
}

impl AssetIR {
    /// Read the wire, rejecting a wrong major (mirrors `asset_from_json`) and a
    /// `TexOp` whose `op` this reader does not know (texture-sort plan §13: a
    /// loud refusal that names the operation, never a fallback render).
    pub fn from_wire(text: &str) -> Result<AssetIR, String> {
        // the wire is rewritten into the in-memory form first (`wire6::read`)
        let speaks = IR_MAJOR;
        let mut raw: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if raw.get("aitna_ir").and_then(Value::as_u64) == Some(u64::from(speaks)) {
            crate::wire6::read(&mut raw)?;
        }
        // the header first: the rest of a wire of another major can have any form
        if let Some(major) = raw.get("aitna_ir").and_then(Value::as_u64).filter(|m| *m != u64::from(speaks)) {
            let hint = match major {
                3..=9 => format!(" — `AssetIR::migrate` upgrades a {major}.x wire"),
                m if m > u64::from(speaks) => {
                    " — a newer Aitna wrote this file, so read it with that version".into()
                }
                _ => String::new(),
            };
            return Err(format!("from_wire: wire major {major}, this reader speaks aitna_ir {speaks}.x{hint}"));
        }
        let ir: AssetIR = serde_json::from_value(raw).map_err(|e| e.to_string())?;
        for p in &ir.parts {
            require_known_tex_ops(&p.geo)?;
        }
        for f in &ir.finishes {
            require_known_tex_ops(f)?;
            // a reader that dropped the word would paint the whole operand
            let made = f.pointer("/target/2/made").unwrap_or(&Value::Null);
            if !made.is_null() && !crate::select::MADE_BY.iter().any(|w| made == w) {
                return Err(format!("from_wire: this reader does not know `made: {made}`"));
            }
        }
        Ok(ir)
    }

    /// A 3.x to 9.x wire `v`, upgraded to the current wire (10.0). The twin of
    /// `ir.migrate_wire`. A 4.x to 9.x wire gets the new header and nothing
    /// else: 5.0 only added `TexOp` operations, a 5.x wire is valid 6.0 content
    /// (every number is an INEXACT f64, a `Mat4` keeps `m`), 7.0 only added the node
    /// `LoftN`, 8.0 only added to the patterns, 9.0 added the law of a `Sweep`, an 8.x wire poses under the 9.0 law as it did
    /// before, and its finish regions keep their form, and 10.0 added the corners of a `Sweep`, so an older
    /// sweep keeps its narrow section at a sharp corner. A 3.x wire takes the 4.0 changes first:
    ///
    /// - the header becomes the current one;
    /// - R10: each `MaterialDef.base_color` becomes `base_colour`, and each
    ///   `TextureDef.colors` becomes `colours`;
    /// - each `TextureDef` gets `filter: "linear"` (the only filter 3.x could
    ///   carry) and `decode`: for an image leaf, the decode its MaterialDef
    ///   channel implies (`base_colour`/`emission` → `srgb`, a scalar channel →
    ///   `linear`; an image outside a channel takes the R15 default `srgb`); for
    ///   a pattern leaf, `null`;
    /// - the material channels stay COMPLETED: a 3.x wire wrote every channel,
    ///   and a completed material is a valid 4.0 material;
    /// - no `Xf` gets a `place` mark: 3.x did not record placement, so a
    ///   migrated file reads every transform as modelling, as the 3.x reader did.
    ///
    /// Readers still refuse a 3.x to 9.x wire at the header (R16); migration is
    /// an explicit call. A wire that is not 3.x to 9.x is an error.
    pub fn migrate(v: &Value) -> Result<Value, String> {
        let major = v.get("aitna_ir").and_then(Value::as_u64);
        if !matches!(major, Some(3..=9)) {
            return Err(format!(
                "migrate: wire major {}; this migration reads 3.x to 9.x only",
                v.get("aitna_ir").unwrap_or(&Value::Null)
            ));
        }
        let mut out = if major != Some(3) {
            v.clone()
        } else {
            migrate_node(v, None)
        };
        let parts: Vec<String> = (out["parts"].as_array().into_iter().flatten())
            .filter_map(|p| p["id"].as_str().map(str::to_string))
            .collect();
        let finishes = out.get_mut("finishes").and_then(Value::as_array_mut);
        if let Some(finishes) = finishes.filter(|_| major != Some(9)) {
            finishes_on_part_ids(finishes, parts.iter().map(String::as_str));
        }
        out["aitna_ir"] = Value::from(IR_MAJOR);
        out["aitna_ir_minor"] = Value::from(IR_MINOR);
        Ok(out)
    }

    /// The canonical wire string: `json.dumps(sort_keys=True, indent=2,
    /// ensure_ascii=False) + "\n"` parity.
    ///
    /// Three things have to line up for that parity to be byte-exact:
    /// * **key order** — `serde_json::to_value` collects maps into a `BTreeMap`,
    ///   so object keys come out sorted, matching `sort_keys=True`;
    /// * **layout** — 2-space pretty indent, matching `indent=2`; non-ASCII is
    ///   emitted raw, matching `ensure_ascii=False`;
    /// * **floats** — `crate::pyjson::PyPrettyFormatter` renders every `f64` as
    ///   CPython's `repr` would. Shortest-round-trip DIGITS agree between
    ///   serde_json's default formatter and CPython already; what does NOT
    ///   agree is the presentation, so this is not the default formatter:
    ///   CPython goes exponential at `exp10 < -4` (serde_json holds positional
    ///   one decade longer: `1e-05` vs `0.00001`) and pads the exponent to two
    ///   digits (`1e-06` vs `1e-6`). See `pyjson` for the rule and its gate.
    ///
    /// Panics only when the IR does not serialize; [`AssetIR::try_to_wire`]
    /// returns that error instead.
    pub fn to_wire(&self) -> String {
        self.try_to_wire().expect("a serializable IR")
    }

    /// [`AssetIR::to_wire`], or the serializer's error.
    pub fn try_to_wire(&self) -> Result<String, String> {
        let mut v = serde_json::to_value(self).map_err(|e| e.to_string())?;
        // since IR 6.0: the exact side records stand in their fields' place
        if self.aitna_ir >= 6 {
            crate::wire6::emit(&mut v);
        }
        Ok(crate::pyjson::dumps_pretty(&v) + "\n")
    }

    /// Look up a part by id.
    pub fn part(&self, id: &str) -> Option<&PartNode> {
        self.parts.iter().find(|p| p.id == id)
    }
    /// Look up a joint by id.
    pub fn joint(&self, id: &str) -> Option<&JointNode> {
        self.joints.iter().find(|j| j.id == id)
    }
}

/// The material's IDENTITY — the `mid` token the evaluator minted and the IR wire
/// carries (`spec/aitna_asset_ir.md` § "Material identity"). Two finishes share
/// one slot exactly when their tokens are equal.
///
/// The fallback for a wire that carries no `mid` is the material's canonical
/// JSON. That partition is COARSER — two `material(…)` calls with identical
/// arguments collapse into one slot — but it keeps an older wire renderable.
pub fn mat_identity(mdef: &Value) -> String {
    match mdef.get("mid").and_then(Value::as_str) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => mdef.to_string(),
    }
}
