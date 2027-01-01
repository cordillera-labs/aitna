//! The symbolic Geo IR — the value tree the evaluator builds and the realizer
//! bakes, a typed port of `aitna/bpy/geo.py`'s geo nodes + the `geo_to_json`
//! codec (`aitna/ir.py`). Only available with the `serde` feature.
//!
//! Each node is tagged with `"$": <TypeName>` on the wire (serde internal
//! tagging), matching `geo_to_json`. This is the data-model half of the IR
//! evaluator (D2): the evaluator produces these trees, and `tests/ir_wire.rs`
//! proves the model round-trips the geo payloads of the committed goldens
//! byte-for-byte.
//!
//! Scope: the node kinds that occur in the `aitna_ir` goldens are modeled with
//! precise fields; child slots are `Box<Geo>`, and open scalar/dict fields (a
//! Prim's `params`, a MaterialDef channel that may hold a colour or a texture)
//! ride as `serde_json::Value`. A node kind not yet modeled surfaces as a loud
//! deserialization error rather than silent loss — the model grows with the
//! evaluator.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Default cut count for a `Bevel` whose wire omits `segments` (pre-2.1 IR):
/// a single flat chamfer, matching the `bevel` op default.
/// What the cuts of a `Bevel` are, when they are not samples of an arc. A reader refuses
/// another word.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CutFaces {
    /// Each cut is a flat face with sharp edges.
    Flat,
}

fn bevel_segments_default() -> i64 {
    1
}

/// The default of one material channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MatDefault {
    /// A colour channel: a linear rgb triple.
    Vec3([f64; 3]),
    /// A scalar channel.
    Num(f64),
    /// The channel has no default: `complete` leaves `null` as it is.
    Absent,
}

/// The channel defaults of a material, in ONE table (texture-sort plan §6, R8).
/// A channel the author omits holds `null` (`∅`); [`complete`] replaces each
/// `null` channel with its entry here. `emission`, `normal` and `flow` have no
/// default: "no emission", "no normal map", "no travelling band". The Python twin
/// is `geo.MATERIAL_DEFAULTS`. `name` and `mid` are not channels.
pub const MATERIAL_DEFAULTS: [(&str, MatDefault); 11] = [
    ("base_colour", MatDefault::Vec3([0.72, 0.55, 0.40])),
    ("metallic", MatDefault::Num(0.0)),
    ("roughness", MatDefault::Num(0.5)),
    ("emission", MatDefault::Absent),
    ("emission_strength", MatDefault::Num(1.0)),
    ("transmission", MatDefault::Num(0.0)),
    ("ior", MatDefault::Num(1.45)),
    ("alpha", MatDefault::Num(1.0)),
    ("normal", MatDefault::Absent),
    ("flow", MatDefault::Absent),
    ("flow_width", MatDefault::Num(0.18)),
];

/// [`complete`] on the JSON form of a material: every `null` or missing channel
/// of the object `m` takes its [`MATERIAL_DEFAULTS`] entry. A value that is not
/// an object passes through. The consumers that read a material as JSON call
/// this once at their entry.
pub fn complete_json(m: &Value) -> Value {
    let mut out = m.clone();
    if let Some(obj) = out.as_object_mut() {
        complete_object(obj);
    }
    out
}

/// [`complete_json`] in place on the object `obj`. The 3.x → 4.0 migration
/// test completes each fresh `MaterialDef` with it before the comparison.
pub fn complete_object(obj: &mut serde_json::Map<String, Value>) {
    for (key, default) in MATERIAL_DEFAULTS {
        let filled = match default {
            MatDefault::Vec3(v) => serde_json::json!([v[0], v[1], v[2]]),
            MatDefault::Num(x) => serde_json::json!(x),
            MatDefault::Absent => continue,
        };
        if obj.get(key).is_none_or(Value::is_null) {
            obj.insert(key.to_string(), filled);
        }
    }
}

/// A copy of the material `m` with every `null` channel replaced by its
/// [`MATERIAL_DEFAULTS`] entry. `name` and `mid` are not channels and pass
/// through. A node that is not a `MaterialDef` is returned unchanged. `complete`
/// is idempotent, and `complete(material())` equals
/// `complete(material(metallic: 0))`.
pub fn complete(m: &Geo) -> Geo {
    if !matches!(m, Geo::MaterialDef { .. }) {
        return m.clone();
    }
    let filled = complete_json(&serde_json::to_value(m).expect("a Geo node serializes"));
    serde_json::from_value(filled).expect("a completed MaterialDef deserializes")
}

/// One exact piece of a `Path`'s curve — the port of `geo.py`'s `Line` / `Arc`
/// / `QuadBez` / `Cubic`.
///
/// A Path VALUE means its pieces; `Path.pts` is a SAMPLE of them at the current
/// constants (DECISIONS.md, "The language denotes the EXACT curve — sampling is
/// a realizer act", 2026-08-01). Every piece takes its own natural parameter
/// t ∈ [0, 1]; the whole-path parameter is piecewise by PIECE INDEX, and there
/// is no global arc-length table (that needs the quadrature constants — phase
/// D3). Pieces are LOCAL to the value: a transform stays an `Xf` wrapper and a
/// consumer composes the accumulated matrix when it reads
/// (`chart::geo_path_pieces` returns the pair). Nothing reads them yet.
/// The `$` tag is the reference geo type name (`Line`, `Arc`, `QuadBez`,
/// `Cubic`), so the JSON matches `geo_to_json` exactly — a piece reaches the
/// wire as `JointNode.path_pieces` (wire 3.0).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "$")]
pub enum Piece {
    /// a → b.
    Line { a: [f64; 3], b: [f64; 3] },
    /// p(t) = center + radius·(cos θ·u + sin θ·v), θ = a0 + (a1 − a0)·t.
    /// `u` is the plane's 0-angle axis, `v` its quarter-turn axis (n = u × v).
    Arc {
        center: [f64; 3],
        radius: f64,
        a0: f64,
        a1: f64,
        u: [f64; 3],
        v: [f64; 3],
    },
    /// p(t) = (1−t)²·p0 + 2(1−t)t·p1 + t²·p2 — `elbow`'s fillet. It stays
    /// QUADRATIC: degree elevation to a cubic is exact in ℝ, but its evaluation
    /// is not bit-equal to the Bernstein form the constructor samples.
    QuadBez {
        p0: [f64; 3],
        p1: [f64; 3],
        p2: [f64; 3],
    },
    /// p(t) = c0 + c1·t + c2·t² + c3·t³, POWER basis (not Bézier) — `catmull`'s
    /// own basis. `end` is the exact endpoint: equal to c0+c1+c2+c3 in ℝ, and
    /// carried because the float sum is not the interpolated control point.
    Cubic {
        c0: [f64; 3],
        c1: [f64; 3],
        c2: [f64; 3],
        c3: [f64; 3],
        end: [f64; 3],
    },
}

/// The exact pieces of a polyline: one [`Piece::Line`] per consecutive pair.
/// Fewer than 2 points is a degenerate path with no pieces. The port of
/// `evaluator.py::_line_pieces`.
pub(crate) fn line_pieces(pts: &[[f64; 3]]) -> Vec<Piece> {
    pts.windows(2)
        .map(|w| Piece::Line { a: w[0], b: w[1] })
        .collect()
}

/// The exact curve behind the sampled points of one `Path` of a part. The wire
/// leaves `Path.pieces` out, so the compiler keeps the pair beside the part's
/// `geo` (`PartNode::curves`), and the realizer finds the pieces by the points.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub pts: Vec<[f64; 3]>,
    pub pieces: Vec<Piece>,
}

/// Give every `Path` of `g` the exact pieces that `curves` holds for its points.
/// The wire carries `Path.pts` alone (`Geo::Path`), and the points do not say
/// whether they sample a curve or are the corners of a polyline.
pub(crate) fn attach_curves(g: &mut Geo, curves: &[Curve]) {
    if let Geo::Path { pts, pieces, .. } = g {
        if pieces.is_empty() {
            let p = points(pts);
            if let Some(c) = curves.iter().find(|c| c.pts == p) {
                *pieces = c.pieces.clone();
            }
        }
        return;
    }
    for c in g.children_mut() {
        attach_curves(c, curves);
    }
}

/// Read a node from its JSON. It gives the value, and the error, of the derived
/// `Deserialize`. That one reads the whole subtree into a buffer at EACH node, to find the
/// tag, so a deep tree costs its depth times its size. This one reads the nodes that make a
/// tree deep one at a time, and leaves every other node to the derive.
pub fn decode(v: &Value) -> Result<Geo, serde_json::Error> {
    let tag = v.get("$").and_then(Value::as_str).unwrap_or_default();
    let below: &[&str] = match tag {
        "Xf" | "Offset" | "Shell" => &["child"],
        "Op" => &["a", "b"],
        "Group" | "Weld" | "Hull" => &["items"],
        _ => return Geo::deserialize(v),
    };
    let Some(fields) = v.as_object() else { return Geo::deserialize(v) };
    if v.get("items").is_some_and(|x| !x.is_array()) {
        return Geo::deserialize(v);
    }
    let own = fields.iter().filter(|(k, _)| !below.contains(&k.as_str()));
    let mut node: Geo = serde_json::from_value(own.map(|(k, x)| (k.clone(), x.clone())).collect())?;
    let one = |k: &str| match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => decode(x).map(|g| Some(Box::new(g))),
    };
    match &mut node {
        Geo::Xf { child, .. } | Geo::Offset { child, .. } | Geo::Shell { child, .. } => *child = one("child")?,
        Geo::Op { a, b, .. } => (*a, *b) = (one("a")?, one("b")?),
        Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => {
            *items = v["items"].as_array().into_iter().flatten().map(decode).collect::<Result<_, _>>()?;
        }
        _ => unreachable!("the tag names one of the kinds above"),
    }
    Ok(node)
}

impl Geo {
    /// The nodes that this node's GEOMETRY reads, in field order.
    pub fn children_mut(&mut self) -> Vec<&mut Geo> {
        match self {
            Geo::Xf { child, .. }
            | Geo::Offset { child, .. }
            | Geo::Fracture { child, .. }
            | Geo::Shell { child, .. }
            | Geo::Bend { child, .. }
            | Geo::Fill { child }
            | Geo::Section { solid: child, .. }
            | Geo::Faces { child, .. } => child.as_deref_mut().into_iter().collect(),
            Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => {
                items.iter_mut().collect()
            }
            Geo::LoftN { sections, .. } => sections.iter_mut().collect(),
            Geo::Smin { a, b, .. }
            | Geo::Op { a, b, .. }
            | Geo::Loft { a, b }
            | Geo::Bridge { a, b } => a.as_deref_mut().into_iter().chain(b.as_deref_mut()).collect(),
            Geo::Bevel { child, sel, .. } => {
                child.as_deref_mut().into_iter().chain(sel.as_deref_mut()).collect()
            }
            Geo::Edges { child, other, .. } => {
                child.as_deref_mut().into_iter().chain(other.as_deref_mut()).collect()
            }
            Geo::Extrude { profile, .. } | Geo::Revolve { profile, .. } => {
                profile.as_deref_mut().into_iter().collect()
            }
            Geo::Sweep { profile: a, rail, .. } => {
                a.as_deref_mut().into_iter().chain(rail.as_deref_mut()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// [`Geo::children_mut`], to read.
    pub fn children(&self) -> Vec<&Geo> {
        match self {
            Geo::Xf { child, .. }
            | Geo::Offset { child, .. }
            | Geo::Fracture { child, .. }
            | Geo::Shell { child, .. }
            | Geo::Bend { child, .. }
            | Geo::Faces { child, .. } => child.as_deref().into_iter().collect(),
            Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => {
                items.iter().collect()
            }
            Geo::LoftN { sections, .. } => sections.iter().collect(),
            Geo::Smin { a, b, .. }
            | Geo::Op { a, b, .. }
            | Geo::Loft { a, b }
            | Geo::Bridge { a, b } => a.as_deref().into_iter().chain(b.as_deref()).collect(),
            Geo::Bevel { child, sel, .. } => {
                child.as_deref().into_iter().chain(sel.as_deref()).collect()
            }
            Geo::Edges { child, other, .. } => {
                child.as_deref().into_iter().chain(other.as_deref()).collect()
            }
            Geo::Extrude { profile, .. } | Geo::Revolve { profile, .. } => {
                profile.as_deref().into_iter().collect()
            }
            Geo::Sweep { profile: a, rail, .. } => {
                a.as_deref().into_iter().chain(rail.as_deref()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The copies that a stamped value holds: the items of its groups
    /// (`evaluator.py::_copies`).
    pub fn copies(&self) -> usize {
        match self {
            Geo::Group { items, .. } => items.iter().map(Geo::copies).sum(),
            Geo::Xf { child: Some(c), .. } => c.copies(),
            _ => 1,
        }
    }

    /// The CURVED paths of this value, for `PartNode::curves`. A path whose
    /// pieces are all lines is the polyline its points state, so it is left out.
    pub fn curves(&mut self) -> Vec<Curve> {
        let mut out: Vec<Curve> = Vec::new();
        let mut stack = vec![self];
        while let Some(g) = stack.pop() {
            if let Geo::Path { pts, pieces, .. } = g {
                if pieces.iter().all(|p| matches!(p, Piece::Line { .. })) {
                    continue;
                }
                let sampled = crate::curve::sample_pieces(pieces);
                let same = serde_json::from_value::<Vec<[f64; 3]>>(pts.clone())
                    .is_ok_and(|p| p == sampled);
                if same && !out.iter().any(|c| c.pts == sampled) {
                    out.push(Curve { pts: sampled, pieces: pieces.clone() });
                }
                continue;
            }
            stack.extend(g.children_mut());
        }
        out
    }
}

/// [`Geo::copies`] of a wire `geo` payload.
pub fn wire_copies(v: &Value) -> usize {
    match v.get("$").and_then(Value::as_str) {
        Some("Group") => {
            v.get("items").and_then(Value::as_array).map_or(0, |a| a.iter().map(wire_copies).sum())
        }
        Some("Xf") => v.get("child").map_or(1, wire_copies),
        _ => 1,
    }
}

/// `skip_serializing_if` for a `bool` that is never written when false.
fn is_false(b: &bool) -> bool {
    !*b
}

/// A node in the symbolic geometry tree. The `$` tag is the reference geo type
/// name (`Prim`, `Xf`, …), so the JSON matches `geo_to_json` exactly.
/// The EXACT ends of a `segment(a, b)` value, `None` when an end is INEXACT. A
/// segment keeps them through a name, a `fn` and an argument, so
/// `axis(line(0.1))` is as exact as `axis(segment(…))`.
#[derive(Clone, Debug, PartialEq)]
pub struct SegEnds(pub Option<[[crate::exactnum::Exact; 3]; 2]>);

/// One row of the scale and the twist along a rail: `[s, k₁, k₂, φ]` ([`crate::sweep_law`]).
pub type LawRow = [f64; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "$")]
// `MaterialDef` holds eleven nullable channels as `Value`; a `Box` per field would
// touch every pattern that destructures the node, for a node the tree holds once
// per material.
#[allow(clippy::large_enum_variant)]
pub enum Geo {
    /// A row-major 4×4 matrix (`geo_to_json` tags `Mat4` specially). `x` is
    /// its exact form (`W-ZFIGHT` Part 2): `m` is then
    /// its lowering, and the 6.0 wire writes the chain in its place
    /// ([`crate::wire6`]).
    Mat4 {
        m: Vec<f64>,
        #[serde(rename = "$x", default, skip_serializing_if = "Option::is_none", with = "crate::wire6::xmat_serde")]
        x: Option<std::rc::Rc<crate::mat4::XMat>>,
    },

    /// A parametric primitive (box/cyl/cone/sphere/prism/disc/…). `params` is an
    /// open scalar/vector dict. `x` holds the 6.0 wire form of each EXACT param
    ///; `params` holds its lowering.
    Prim {
        kind: String,
        params: Value,
        #[serde(rename = "$x", default, skip_serializing_if = "Option::is_none")]
        x: Option<Value>,
    },

    /// An affine transform applied to a child subtree. `place` is true when the
    /// transform PLACES the child (an instance pose, an `attach` seat, a stamper
    /// copy) and false for a modelling transform (R18). A false mark is never
    /// written (IR 4.0).
    Xf {
        mat: Box<Geo>,
        #[serde(default)]
        child: Option<Box<Geo>>,
        #[serde(default, skip_serializing_if = "is_false")]
        place: bool,
    },

    /// A group VALUE (`geo.py:269`): the raw-geo body of a combinator (`mirror`/
    /// `scatter`/… `of { <raw geo> }`) bakes a `G.Group` of the posed `items`
    /// rather than instance `::`-PartNodes. `rig` carries a value-level Rig when the
    /// Group is a stamp of a JOINTED sub-shape — `None` for a raw-geo group (the
    /// `mirror_geo`/`scatter` case, the only Group that reaches the IR today); it
    /// rides as a raw `Value` so a populated rig (future rigged-stamp slices)
    /// round-trips losslessly without modeling the whole `Rig` payload here.
    /// `stamps` holds per-copy stamp maps when the Group is a stamp (empty
    /// otherwise). `geo_to_json` emits ALL three fields even when null/empty (it
    /// walks every dataclass field), so they serialize unconditionally to byte-match.
    Group {
        #[serde(default)]
        items: Vec<Geo>,
        #[serde(default)]
        rig: Option<Value>,
        #[serde(default)]
        stamps: Vec<Geo>,
    },

    /// `weld a b …` / `x |> weld` (`geo.py:280`) — the ∪-fold of a bundle of solids
    /// into ONE body, with `fillet:r` naming a rolling-ball (morphological-closing)
    /// seam. `items` is the `_flatten` order (`evaluator.py:3321`): a `Group` and a
    /// plain list are recursed into, a `FrameSet` is DROPPED, everything else is a
    /// leaf — so `weld (radial … of {…})` folds the combinator's copies in place
    /// rather than nesting a Group. Symbolic here: the fold + the fillet are the
    /// realizer's job, so this node only records the bundle.
    Weld {
        #[serde(default)]
        items: Vec<Geo>,
        fillet: f64,
    },

    /// `hull([a, b, …])` (`geo.py::Hull`): the convex hull of the points of all items.
    /// The loose points of the call are ONE `Path` at the end of `items`. The result is a
    /// solid, or a flat region when all points lie in one plane; the evaluator refuses a
    /// flat set that the checker typed as a solid (op-sem §3.6).
    Hull {
        #[serde(default)]
        items: Vec<Geo>,
    },

    /// `smoothmin a b k:` / `a |> smoothmin b k:` (`geo.py:286`) — the binary
    /// smooth-minimum of two fields, an ORGANIC blend rather than a boolean. `k` is
    /// a smoothness AMOUNT, not a geometric radius, and defaults to 0.05 — the
    /// reference reads it as `float(named(…, 0.05) or 0.05)`, so an explicit `k:0`
    /// also lands on 0.05. Symbolic here: the field blend is the realizer's job.
    Smin {
        #[serde(default)]
        a: Option<Box<Geo>>,
        #[serde(default)]
        b: Option<Box<Geo>>,
        k: f64,
    },

    /// `offset(x, d)` / `x |> offset d` (`geo.py:323`) — grow (`d`>0) or shrink
    /// (`d`<0) a Solid by a uniform distance (a B-rep Minkowski / SDF offset). `d`
    /// defaults to 0.0 when the argument is omitted. Symbolic here, like `Shell`.
    Offset {
        #[serde(default)]
        child: Option<Box<Geo>>,
        distance: f64,
    },

    /// A bevel/round. `sel` (an edge selector) is `None` for a global bevel.
    /// `segments` is the author-set cut count across the edge (1 = a single flat
    /// chamfer; higher = a rounded edge). Additive in `aitna_ir` 2.1 — older wire
    /// without it defaults to 1.
    Bevel {
        width: f64,
        #[serde(default)]
        child: Option<Box<Geo>>,
        #[serde(default)]
        sel: Option<Box<Geo>>,
        #[serde(default = "bevel_segments_default")]
        segments: i64,
        /// A `bevel` with more than one cut: each cut is a flat face with sharp edges,
        /// and not a sample of an arc. Absent for a `round` and for one cut (IR 7.0).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        faces: Option<CutFaces>,
    },

    /// A boolean (`union` / `diff` / `intersect`).
    Op {
        op: String,
        #[serde(default)]
        a: Option<Box<Geo>>,
        #[serde(default)]
        b: Option<Box<Geo>>,
    },

    /// A linear extrude of a planar profile. `x` is the 6.0 wire form of an
    /// EXACT height.
    Extrude {
        #[serde(default)]
        profile: Option<Box<Geo>>,
        height: f64,
        #[serde(rename = "$x", default, skip_serializing_if = "Option::is_none")]
        x: Option<Value>,
    },

    /// A sampled polyline (a sweep rail / map target) and, since phase D2, the
    /// EXACT curve it samples. `pieces` is value-layer only: `#[serde(skip)]`
    /// keeps it off the wire, exactly like the reference's `wire: False`
    /// metadata on `Path.pieces`. See the `Piece` docs below.
    Path {
        pts: Value,
        #[serde(skip)]
        pieces: Vec<Piece>,
        /// Set when the value is a `segment(a, b)`, the reference's tagged
        /// `("segment", a, b)` tuple. Value-layer only, as `pieces` is.
        #[serde(skip)]
        seg: Option<std::rc::Rc<SegEnds>>,
    },

    /// A profile swept along a rail path.
    Sweep {
        #[serde(default)]
        profile: Option<Box<Geo>>,
        #[serde(default)]
        rail: Option<Box<Geo>>,
        /// The scale and the twist along the rail (`sweep_law::table`); empty with neither.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        law: Vec<LawRow>,
        /// The direction that the Y of the profile follows along the rail ([`crate::frame_law::axes_up`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<[f64; 3]>,
        /// The exact direction in which a curved rail starts ([`crate::frame_law::curve_start`]):
        /// the points of the rail do not hold it, and the first section reads it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<[f64; 3]>,
    },

    /// A solid that a path bends ([`crate::bend`], `geo.py::Bend`): its X goes along the path.
    Bend {
        #[serde(default)]
        child: Option<Box<Geo>>,
        /// The exact curve, as in [`Geo::LoftN`]: the steps, the length and the fold need it.
        path: Vec<Piece>,
        /// The length on the path at which `x = 0` of the child lies.
        at: f64,
        /// As in [`Geo::Sweep`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        up: Option<[f64; 3]>,
    },

    /// A surface/solid of revolution: an open meridian profile lathed about Z
    /// (`geo.py:295` — `profile`/`angle`/`axis`). An OPEN-meridian revolve is a
    /// Surface shell charted by `_revolve_shell`; a filled region revolves to a
    /// Solid. `axis` rides for round-trip completeness (the chart lathes about Z).
    Revolve {
        #[serde(default)]
        profile: Option<Box<Geo>>,
        angle: f64,
        axis: String,
        /// The 6.0 wire form of an EXACT angle, in turns.
        #[serde(rename = "$x", default, skip_serializing_if = "Option::is_none")]
        x: Option<Value>,
    },

    /// A loft/skin between two profiles (`geo.py:330` — `a`/`b`). Two OPEN
    /// profiles → a ruled ribbon Surface charted by `_loft_ribbon`; two filled
    /// regions → a capped Solid.
    Loft {
        #[serde(default)]
        a: Option<Box<Geo>>,
        #[serde(default)]
        b: Option<Box<Geo>>,
    },

    /// `loft([a, b, c, …])` (`geo.py::LoftN`, IR 7.0): ONE surface through three
    /// or more sections. `curves` holds the exact pieces of each section in the
    /// frame of this node, matched: every list has the same length, and piece `j`
    /// of one section goes with piece `j` of the next one, each by its own
    /// parameter. An `Arc` here can have a `u` and a `v` that are neither unit nor
    /// perpendicular (an ellipse).
    LoftN {
        sections: Vec<Geo>,
        curves: Vec<Vec<Piece>>,
        ruled: bool,
    },

    /// A zero-DOF auto-face loft between two built SOLIDS (`geo.py:339` — `a`/`b`):
    /// each solid's nearest usable flat face is picked and a wall skinned between
    /// them, with no author-supplied profiles. Symbolic here — the face pick and the
    /// skin live in the realizer.
    Bridge {
        #[serde(default)]
        a: Option<Box<Geo>>,
        #[serde(default)]
        b: Option<Box<Geo>>,
    },

    /// A solid's edges as PATH geometry — a Group of Paths, first-class enough to
    /// be a sweep rail / map target or a bevel selector (`geo.py:357`). `by` is
    /// `all | direction | normal | boundary | shared`; `vec` the direction/normal
    /// filter; `other` the second edge set for `by:"shared"` (`(∂A) ∩ (∂B)`);
    /// `index` the k-th assembled path (an `edges(x)[k]` subscript). `geo_to_json`
    /// walks every dataclass field, so ALL FIVE ride the wire even when null.
    /// Connectivity assembly (edges → maximal polylines/loops) lives in the
    /// realizer, so this node is symbolic here.
    Edges {
        #[serde(default)]
        child: Option<Box<Geo>>,
        by: String,
        #[serde(default)]
        vec: Option<[f64; 3]>,
        #[serde(default)]
        other: Option<Box<Geo>>,
        #[serde(default)]
        index: Option<i64>,
        /// `edge @ lo..hi`: the part of each path between two fractions of its length,
        /// from the end that is first in x, then in y, then in z. Absent when the source
        /// has no range (IR 7.0).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        span: Option<[f64; 2]>,
    },

    /// Destructively split ONE solid into a Group of fragment solids — the 3-D
    /// sibling of `panel` (`geo.py:345`). `dist` is `grid` (nx/ny/nz block dice) or
    /// `voronoi`/`poisson` (`count` organic shards); `gap` is the kerf. RECORDING
    /// only: `_xf_fracture` copies its params and defers every bmesh decision to the
    /// realizer — the seeded Voronoi machinery belongs to `panel`, not here. `seed`
    /// rides as a float because the evaluator always writes `float(...)`.
    Fracture {
        #[serde(default)]
        child: Option<Box<Geo>>,
        dist: String,
        count: i64,
        nx: i64,
        ny: i64,
        nz: i64,
        gap: f64,
        seed: f64,
    },

    /// Hollow a Solid to a wall (Solidify, offset inward): the OUTER wall stays,
    /// a real INNER wall appears at `outer − thickness`. Mirrors `geo.py:312`
    /// (`child`/`thickness`). Only reached as a `cylindrical`-selector host (a
    /// `cyl |> shell` bore), never realized directly in the ported subset, so —
    /// like `SurfaceSel` — its serialization exists for round-trip completeness.
    Shell {
        #[serde(default)]
        child: Option<Box<Geo>>,
        thickness: f64,
    },

    /// An explicit watertight mesh (a charted-mark relief conformed to a host).
    MeshData {
        verts: Value,
        faces: Value,
        #[serde(default)]
        spans: Value,
    },

    /// A backend-agnostic PBR material. A channel the author did not state holds
    /// `null` (`∅`, texture-sort plan §6); [`complete`] fills it from
    /// [`MATERIAL_DEFAULTS`]. A channel that may hold a number, a colour or a
    /// texture rides as `Value`. A completed material (every channel present)
    /// and an uncompleted one (unstated channels `null`) both deserialize.
    MaterialDef {
        #[serde(default)]
        base_colour: Value,
        #[serde(default)]
        metallic: Value,
        #[serde(default)]
        roughness: Value,
        #[serde(default)]
        emission: Value,
        #[serde(default)]
        emission_strength: Value,
        #[serde(default)]
        transmission: Value,
        #[serde(default)]
        ior: Value,
        #[serde(default)]
        alpha: Value,
        #[serde(default)]
        normal: Value,
        #[serde(default)]
        flow: Value,
        #[serde(default)]
        flow_width: Value,
        #[serde(default)]
        name: Value,
        /// The material IDENTITY TOKEN. The evaluator mints it once, when it
        /// builds this node, and every clone carries it. Two finishes share ONE
        /// backend material — and therefore ONE GLB slot name — exactly when
        /// their `mid`s are equal. OPAQUE: a backend compares it and never parses
        /// it. See `crate::eval::mint_material_id` and `spec/aitna_asset_ir.md`
        /// § "Material identity".
        #[serde(default)]
        mid: Value,
        /// kg/m³. No shading channel: [`complete`] fills no default, because a mass is
        /// never guessed. The wire has the key only where the author wrote it.
        #[serde(default, skip_serializing_if = "Value::is_null")]
        density: Value,
        /// The material UNDER this one. `compile::shape_finishes` splits it off, so the
        /// wire never has it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inside: Option<Box<Geo>>,
        /// What the program calls this material: the `let` or the `fn` that makes it
        /// (`crate::eval::called`). A backend uses it where `name` is empty.
        #[serde(default, skip_serializing_if = "Value::is_null")]
        label: Value,
        /// A `let` of a file or of a shape holds this material, so the label stays.
        #[serde(skip)]
        held: bool,
    },

    /// An image- or procedure-backed map a material channel can carry
    /// (`_call_texture` → `G.TextureDef`). `image` XOR `pattern` names the source;
    /// `colours`/`scale`/`range`/`pitch` tune it. Rides a channel `Value` (a
    /// `MaterialDef` base_colour / roughness / … may hold this instead of a scalar).
    TextureDef {
        #[serde(default)]
        image: Value,
        #[serde(default)]
        pattern: Value,
        scale: f64,
        #[serde(default)]
        colours: Vec<Value>,
        #[serde(default)]
        range: Value,
        #[serde(default)]
        pitch: Value,
        /// IMAGE leaves only (texture-sort plan §2.6; `null` on a pattern leaf).
        /// The ELABORATED decode, `"srgb"` or `"linear"` (R15). An IR 4.0
        /// wire field.
        #[serde(default)]
        decode: Value,
        /// The reconstruction between samples, `"linear"` or `"nearest"` (R6).
        /// An IR 4.0 wire field, like `decode`.
        #[serde(default = "default_filter")]
        filter: String,
        /// PATTERN leaves only: the frame that a SOLID leaf reads, `[origin,
        /// normal, up]` in the object space of the part, unit and orthogonal. The
        /// wire holds no key for the default frame.
        #[serde(default, skip_serializing_if = "Value::is_null")]
        frame: Value,
        /// PATTERN leaves only: a SOLID leaf is this many times longer along the normal of
        /// its frame. The wire holds no key for 1.
        #[serde(default = "one", skip_serializing_if = "is_one")]
        stretch: f64,
    },

    /// An operation on textures (texture-sort plan §8, R16): `mix(a, b, mask: m)`
    /// is `TexOp { op: "mix", args: [a, b, m] }`; `a * b`, `a + b` and `a - b`
    /// are `TexOp { op: "mul" | "add" | "sub", args: [a, b] }`; `smoothstep(t,
    /// lo, hi)`, `clamp(t, lo, hi)` and `remap(t, lo, hi)` are `TexOp { op:
    /// <head>, args: [t, lo, hi] }`. Each texture arg is a `TextureDef`, a
    /// `TexOp`, a number (a constant scalar) or a 3-array (a constant colour);
    /// `lo` and `hi` are numbers.
    /// An IR wire node; a reader refuses an `op` that is not in [`TEX_OPS`]. Rides a channel `Value` like `TextureDef`. The Python twin
    /// is `geo.TexOp`.
    TexOp {
        op: String,
        #[serde(default)]
        args: Vec<Value>,
    },

    /// One `finish <target> with:<material>` binding. `target` is a tagged tuple
    /// (`("part", name)` / `("side", part, side)` / `("region", geo)`).
    Finish {
        target: Value,
        #[serde(default)]
        material: Option<Box<Geo>>,
        uv: String,
        specificity: i64,
        #[serde(default)]
        cycle: Vec<Value>,
        /// True: this finish covers the faces of a part that another finish fills
        /// (`inside:`). It has the look, and it adds no weight.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        covers: bool,
    },

    /// A surface-placement VALUE (opsem §3.8): `planar|cylindrical|conical|
    /// spherical|tubular on <solid>`. NOT realized geometry on its own — consumed
    /// by `surf @ (u,v)` / `C … on S` to lay frames via the surface's chart
    /// (`chart.rs`). Never appears on the IR wire (`geo_to_json` has no arm for it),
    /// so its serialization exists only for round-trip completeness. Mirrors
    /// `geo.py:394-398` (`kind`/`host`/`params`).
    SurfaceSel {
        kind: String,
        #[serde(default)]
        host: Option<Box<Geo>>,
        #[serde(default)]
        params: Value,
    },

    /// `S @ (a..b, c..d)` — a restricted+rescaled sub-patch of a surface value.
    /// Mirrors `geo.py:401-407` (`base`/`u0`/`u1`/`v0`/`v1`).
    SubSurf {
        #[serde(default)]
        base: Option<Box<Geo>>,
        u0: f64,
        u1: f64,
        v0: f64,
        v1: f64,
    },

    /// `S.front` / `S.back` — a named side of a surface value. Mirrors
    /// `geo.py:410-413` (`base`/`side`).
    SideRef {
        #[serde(default)]
        base: Option<Box<Geo>>,
        side: String,
    },

    /// `fill(path)` — the flat region that a closed path bounds (`geo.py::Fill`).
    Fill {
        #[serde(default)]
        child: Option<Box<Geo>>,
    },

    /// `section(solid, plane)` — the flat region where a plane cuts a solid
    /// (`geo.py::Section`). `point: null` is the centre of the solid's bounds.
    Section {
        #[serde(default)]
        solid: Option<Box<Geo>>,
        #[serde(default)]
        point: Option<[f64; 3]>,
        normal: [f64; 3],
    },

    /// `faces X` / `faces from X` — a solid's faces as mountable Surfaces, in a
    /// canonical order (`geo.py:375` — `child`/`index`/`normal`/`cut`). Like
    /// `SurfaceSel` this is a surface VALUE consumed by `@`/`on`, never realized as
    /// geometry on the wire, so its serialization exists for round-trip
    /// completeness. `cut` carries the `faces from <halfspace>` analytic planar-cut
    /// data `(N_out, P, aabb)` (or a string E-CAP reason), charted by
    /// `chart::surface_chart` (`_planar_cut_chart`).
    Faces {
        #[serde(default)]
        child: Option<Box<Geo>>,
        #[serde(default)]
        index: Value,
        #[serde(default)]
        normal: Value,
        #[serde(default)]
        cut: Value,
    },
}

/// The size bound of a composed texture (plan §8.3): the evaluator refuses a
/// `TexOp` tree deeper than the first or with more nodes than the second. The
/// Python twin is `geo.TEXTURE_TREE_MAX_DEPTH` / `TEXTURE_TREE_MAX_NODES`.
pub const TEXTURE_TREE_MAX_DEPTH: usize = 16;
pub const TEXTURE_TREE_MAX_NODES: usize = 256;

/// The texture operations this IR knows (texture-sort plan §8, §13). A reader
/// refuses a `TexOp` whose `op` is not in this set, loudly and by name, so a
/// new operation never renders as a fallback, and so a new operation takes a
/// new IR major. `mix` is IR 4.0; the ring operations and the three point
/// functions of step 2 are IR 5.0. The Python twin is `geo.TEX_OPS`.
pub const TEX_OPS: &[&str] = &["mix", "mul", "add", "sub", "smoothstep", "clamp", "remap", "phase"];

/// The source spelling of a texture operation, for a message
/// (`geo.TEX_OP_HEAD`).
pub fn tex_op_head(op: &str) -> &str {
    match op {
        "mul" => "*",
        "add" => "+",
        "sub" => "-",
        "phase" => "phase:",
        other => other,
    }
}

/// `(depth, nodes)` of a texture tree in JSON form. A leaf, a constant and an op
/// each count one node; a leaf has depth 1. The Python twin is `geo.tex_tree_size`.
pub fn tex_tree_size(v: &Value) -> (usize, usize) {
    let is_op = v.get("$").and_then(Value::as_str) == Some("TexOp");
    let Some(args) = v.get("args").and_then(Value::as_array).filter(|_| is_op) else {
        return (1, 1);
    };
    let (mut depth, mut nodes) = (0, 1);
    for a in args {
        let (d, n) = tex_tree_size(a);
        depth = depth.max(d);
        nodes += n;
    }
    (1 + depth, nodes)
}

/// The serde default of `TextureDef::filter`: bilinear reconstruction (R6).
fn one() -> f64 {
    1.0
}
fn is_one(x: &f64) -> bool {
    *x == 1.0
}
fn default_filter() -> String {
    "linear".to_string()
}

/// The points of a JSON list of triples. A missing number is 0.
pub(crate) fn points(v: &Value) -> Vec<[f64; 3]> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| p.as_array())
                .map(|p| {
                    [
                        p.first().and_then(|x| x.as_f64()).unwrap_or(0.0),
                        p.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0),
                        p.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0),
                    ]
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The reference's type name for a geo node, the discriminant the provenance hash mixes
/// (`crate::select`).
pub(crate) fn geo_kind(g: &Geo) -> &'static str {
    match g {
        Geo::Mat4 { .. } => "Mat4",
        Geo::Prim { .. } => "Prim",
        Geo::Xf { .. } => "Xf",
        Geo::Group { .. } => "Group",
        Geo::Weld { .. } => "Weld",
        Geo::Hull { .. } => "Hull",
        Geo::Smin { .. } => "Smin",
        Geo::Offset { .. } => "Offset",
        Geo::Bevel { .. } => "Bevel",
        Geo::Op { .. } => "Op",
        Geo::Extrude { .. } => "Extrude",
        Geo::Path { .. } => "Path",
        Geo::Sweep { .. } => "Sweep",
        Geo::Revolve { .. } => "Revolve",
        Geo::Loft { .. } => "Loft",
        Geo::LoftN { .. } => "LoftN",
        Geo::Bridge { .. } => "Bridge",
        Geo::Edges { .. } => "Edges",
        Geo::Fracture { .. } => "Fracture",
        Geo::Shell { .. } => "Shell",
        Geo::Bend { .. } => "Bend",
        Geo::MeshData { .. } => "MeshData",
        Geo::MaterialDef { .. } => "MaterialDef",
        Geo::TextureDef { .. } => "TextureDef",
        Geo::TexOp { .. } => "TexOp",
        Geo::Finish { .. } => "Finish",
        Geo::SurfaceSel { .. } => "SurfaceSel",
        Geo::SubSurf { .. } => "SubSurf",
        Geo::SideRef { .. } => "SideRef",
        Geo::Faces { .. } => "Faces",
        Geo::Fill { .. } => "Fill",
        Geo::Section { .. } => "Section",
    }
}

#[cfg(test)]
mod decode_tests {
    use super::*;
    use serde_json::json;

    /// [`decode`] is the derived reading, for the value and for the error.
    #[test]
    fn a_node_reads_as_the_derive_reads_it() {
        let prim = json!({"$": "Prim", "kind": "box", "params": {"min": [0, 0, 0], "max": [1, 1, 1]}});
        let xf = |child: Value| json!({"$": "Xf", "mat": {"$": "Mat4", "m": [1.0, 0.0]}, "child": child, "place": true});
        let op = json!({"$": "Op", "op": "diff", "a": xf(prim.clone()), "b": null});
        let good = [
            json!({"$": "Group", "items": [xf(op.clone()), prim], "rig": {"k": 1}, "stamps": [prim]}),
            json!({"$": "Weld", "items": [op, {"$": "Hull", "items": []}], "fillet": 0.5}),
            json!({"$": "Offset", "child": {"$": "Shell", "child": prim, "thickness": 0.1}, "distance": 1}),
            json!({"$": "Group"}),
            json!({"$": "Op", "op": "union"}),
        ];
        let bad = [
            json!({"$": "Nothing"}),
            json!([1]),
            json!({"items": []}),
            json!({"$": "Xf", "child": prim}),
            json!({"$": "Weld", "items": 3, "fillet": 0}),
            json!({"$": "Hull", "items": [xf(json!({"$": "Nothing"}))]}),
            json!({"$": "Op", "a": prim}),
        ];
        for v in good.iter().chain(&bad) {
            let text = |r: Result<Geo, serde_json::Error>| r.map(|g| format!("{g:?}")).map_err(|e| e.to_string());
            assert_eq!(text(decode(v)), text(serde_json::from_value(v.clone())), "{v}");
        }
        assert!(good.iter().all(|v| decode(v).is_ok()) && bad.iter().all(|v| decode(v).is_err()));
    }
}
