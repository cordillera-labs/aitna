//! The build-time GEOMETRY REVIEW — the Rust port of the ladder in
//! `aitna/bpy/render.py::geo_review`.
//!
//! The review makes a CLAIM about the SOLID a program denotes: "this part built
//! nothing", "this part touches nothing". A claim about a solid must survive a
//! different triangulation, so nothing here reads a triangle count, a vertex
//! order, or a face id. Every predicate is a metric or a topological statement
//! about the realized surface.
//!
//! # What this module implements today
//!
//! | code | tier | reference |
//! |---|---|---|
//! | `W-EMPTY` | all | `realize.py::empty_advisories` |
//! | `W-SELF-CROSS`, `I-SELF-CROSS` | all | none: a fact of the Rust kernel |
//! | `W-FLOAT`, `I-GAP`, `W-BURIED` | all | `render.py::relation_advisories` |
//! | `W-ZFIGHT` | all | `realize.py::zfight_advisories` + `_doubled_face_advisories` |
//! | `I-SEAT-APPROX` | all | `render.py::seat_approx_advisories` |
//! | `W-RAIL-SCALE` | all | `render.py::rail_scale_advisories` |
//! | `W-LOFT-CROSS` | all | `realize.py::loft_cross_advisories` |
//! | `W-CUT-WIDE` | all | `realize.py::cut_wide_advisories` |
//! | `W-CUT-NARROW` | all | `realize.py::cut_narrow_advisories` |
//! | `W-CUT-MISS` | all | `realize.py::cut_miss_advisories` |
//! | `I-SWEEP-MERGE` | all | `realize.py::sweep_merge_advisories` |
//! | `W-GRAIN-ACROSS` | all | `render.py::grain_advisories` (`review/grain.rs`) |
//! | `E-DROP` | all | `ide_worker.py` (the `EVAL_SKIPS` loop) |
//! | `W-SEAT` | standard | `realize.py::seat_advisories` |
//! | `I-CARRY` | standard | `realize.py::carry_advisories` |
//! | `I-LOOSE` | animation | `render.py::relation_advisories` (its `intensive` half) |
//! | `I-HAND-PLACED` | animation | an `I-LOOSE` with a repair; the reference gives the `I-LOOSE` (`review/placed.rs`) |
//! | `I-SEAM` | animation | `realize.py::seam_advisories` |
//! | `I-HIDDEN` | animation | `realize.py::hidden_advisories` |
//! | `W-OVERLAP` | animation | `render.py::overlap_pairs` + `_overlap_depth` |
//! | `W-CLASH` | animation | `render.py::clash_advisories` (`review/clash.rs`) |
//! | `W-LEAN` | animation | `render.py::lean_advisories` (`review/lean.rs`) |
//! | `W-DETACH` | animation | `render.py::detach_advisories` (`review/detach.rs`) |
//! | `W-FINISH-EMPTY` | all | `render.py::apply_finishes` (the miss list) |
//! | `W-FINISH-AMBIGUOUS` | all | `render.py::apply_finishes` + `_face_components` |
//!
//! Every code of the reference is here. When a rule cannot complete, the review
//! SAYS so: [`Review::not_run`]. The differential instrument that grades this port is
//! `grammar_freeze/geo_review_equiv.py`; its Blender side is
//! `tools/dump_review.py`.
//!
//! # The contact analysis, and where it can differ from the reference
//!
//! `W-FLOAT` and `I-LOOSE` read the GEOMETRIC contact graph: which parts touch. The
//! contract is the module note of `review/contact.rs`.
//!
//! One thing is NOT the reference's, and cannot be. The reference splits a part
//! into islands by MESH TOPOLOGY — vertices joined by an edge. Blender's mesh
//! arrives welded from its own operators; this realizer emits triangles that
//! carry no welding guarantee, so a topological split would count one solid as
//! hundreds of islands. The port therefore welds by POSITION first, at
//! [`WELD_REL`] of the part's own AABB diagonal — the recipe
//! `grammar_freeze/mesh_equiv.py` already uses for its topology metrics. The
//! island COUNT is reported in the envelope so the differential can grade it,
//! rather than letting it move a verdict silently.
//!
//! # The world bounding box `W-SEAT`, `I-SEAM` and `I-HIDDEN` read
//!
//! The reference's `realize.py::_world_bbox` is NOT the tight world AABB of the
//! surface. It transforms the eight corners of Blender's LOCAL `bound_box` and
//! takes the AABB of those, so a rotated part gets the box of its rotated local
//! box. The port reproduces exactly that: [`realize_parts`] takes the local AABB
//! of each realized mesh, transforms its eight corners by the part's rest world
//! matrix, and boxes the result. The two agree at every rest pose, and both
//! answers stay triangulation-invariant, which is what the recipe asks for.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde_json::Value;

pub use crate::advisory::{rail_scale_advisories, Advisory};
use crate::advisory::obj_name;
use crate::ast::Stmt;
use crate::exact2d::{coincident_region, face_plane, plane_normal, PlaneKey};
use crate::geo::Piece;
use crate::ir::AssetIR;
use crate::mat4::Vec3;
use crate::realize::Mesh;
use crate::seat_declines::SeatDecline;
use crate::synthesize::point_tri_dist2;
use aitna_measure::triangles::nearest_on_triangle;

mod clash;
mod contact;
mod coverage;
mod detach;
pub mod export;
mod grain;
mod jump;
pub mod options;
mod shapes;
mod solids;
pub use shapes::Shapes;
use solids::{Measure, Solid};
mod bend;
mod lean;
mod placed;
mod sheet;
mod slice;

pub use clash::{Clash, ClashSamples};
pub use coverage::{Motion, NotRun, Reason};

/// The reference's contact tolerance floor and scale
/// (`eps = max(1e-4, 0.003 · ‖scene diagonal‖)`).
pub const CONTACT_EPS_FLOOR: f64 = 1e-4;
/// The scene-relative half of the same tolerance.
pub const CONTACT_EPS_REL: f64 = 0.003;

/// Weld radius for the island split, relative to the part's AABB diagonal
/// (`mesh_equiv`'s topology recipe, `1e-6 · max(diag, 1)`).
pub const WELD_REL: f64 = 1e-6;

/// The review ladder (`render.py::GEO_TIERS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Skip the review.
    Off,
    /// "A plausible static model" — the default.
    Standard,
    /// "A plausible animated model" (`intensive` is the legacy alias).
    Animation,
    /// "A possible physical object".
    Mechanism,
}

impl Tier {
    /// Read a tier name, accepting the reference's `intensive` alias.
    pub fn parse(name: &str) -> Option<Tier> {
        match name {
            "off" => Some(Tier::Off),
            "standard" => Some(Tier::Standard),
            "animation" | "intensive" => Some(Tier::Animation),
            "mechanism" => Some(Tier::Mechanism),
            _ => None,
        }
    }

    /// The most work that `W-CLASH` spends at this tier, in contact triangles
    /// (see `review/clash.rs`, "The ceiling"). A pair over it is refused and named
    /// in [`Review::not_run`]. The heaviest corpus asset is `block_and_tackle`:
    /// 126 000 at `animation` and 208 000 at `mechanism`.
    pub fn clash_ceiling(self) -> u64 {
        match self {
            Tier::Off | Tier::Standard => 0,
            Tier::Animation => 250_000,
            Tier::Mechanism => 1_600_000,
        }
    }
}

/// The knobs of one review. The default is the contract of the tier.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The pose counts of `W-CLASH`.
    pub clash_samples: ClashSamples,
    /// A ceiling other than [`Tier::clash_ceiling`].
    pub clash_ceiling: Option<u64>,
    /// The samples of one loop of a geometry channel, for `W-DETACH`.
    pub detach_samples: usize,
    /// One `I-REACH` for each pair, and not one with their number.
    pub list_reach: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { clash_samples: ClashSamples::default(), clash_ceiling: None, detach_samples: 8, list_reach: false }
    }
}

/// The review of one asset, plus the measurements a differential needs to tell a
/// rule divergence from a realizer divergence.
#[derive(Clone, Debug, Default)]
pub struct Review {
    /// The advisories, sorted by `(code, parts)`.
    pub advisories: Vec<Advisory>,
    /// The findings that an `# aitna-ignore` directive of the source silences
    /// ([`crate::suppress`]). The differential grades them; no front end shows them.
    pub silenced: Vec<Advisory>,
    /// The parts that realized to a mesh, in IR order, under the reference's
    /// object naming (`::` becomes `__`).
    pub parts: Vec<String>,
    /// `part -> the realizer's refusal`, for a part the port cannot build. The
    /// differential must EXCUSE such a part rather than read its silence as a
    /// clean bill.
    pub part_errors: BTreeMap<String, String>,
    /// The parts whose surface crosses itself after a boolean, with the size.
    pub self_crossings: Vec<SelfCrossing>,
    /// `part -> the finish resolver's refusal`, for a finish construct this
    /// port declines to resolve. It excuses the `W-FINISH-*` codes on that
    /// asset and nothing else — the geometry codes read no finish.
    pub finish_errors: BTreeMap<String, String>,
    /// The poses of `W-CLASH` that move two or more joints or params together, at the
    /// `mechanism` tier. A clash between two of them has no row.
    pub mixed_poses: usize,
    /// The params with a range that move no joint, at the `mechanism` tier: each one had its
    /// value in all poses.
    pub not_moved: Vec<String>,
    /// The pairs that overlap at rest, where the motion goes no deeper. `W-CLASH` measured them
    /// against that overlap alone.
    pub overlap_at_rest: Vec<[String; 2]>,
    /// `(finish subject, disjoint component count)` for every `planar` region
    /// finish that painted. The reference counts components over Blender
    /// POLYGONS and the port over welded triangles, so the number is reported
    /// for the differential to grade rather than left inside a verdict.
    pub finish_components: Vec<(String, usize)>,
    /// `(part a, part b, depth)` for every pair `W-OVERLAP` reported, deepest
    /// first — the reference's `render.py::overlap_pairs` list. The PAIR SET is
    /// the verdict the differential grades. The DEPTH is evidence: the reference
    /// probes area-weighted POLYGONS and the port welded TRIANGLES, so the two
    /// numbers agree in magnitude and not to the last digit.
    pub overlap_pairs: Vec<(String, String, f64)>,
    /// The pairs that `W-CLASH` reported, with the depth that the verdict rests
    /// on. The depth is evidence, like the depth of [`Review::overlap_pairs`].
    pub clashes: Vec<Clash>,
    /// The pieces of each `break`.
    pub breaks: Vec<crate::pieces::Broken>,
    /// The weight of each part, at the rest pose in the space of the asset. EMPTY for an
    /// asset with no `density:`. A part whose material has none says so.
    pub masses: Vec<(String, Result<crate::mass::Body, crate::mass::NoMass>)>,
    /// The rules that the tier asks for and the review did not complete, one row
    /// each, and `W-OVERLAP` at `standard` when two parts meet ([`coverage`]). EMPTY
    /// means that every such rule ran: only then is a short
    /// advisory list a clean bill. See [`NotRun`].
    pub not_run: Vec<NotRun>,
    /// The island count the contact analysis measured.
    pub islands: usize,
    /// The islands, merged where they touch (`review/contact.rs`).
    pub pieces: usize,
}

impl Review {
    /// The `aitna review --json` envelope. The CLI and the wasm crate both send
    /// this value, so the two front ends cannot disagree about a field name.
    ///
    /// It carries more than the advisories. `not_run` is the other half of the
    /// verdict: the rules that this review did not complete. `parts` and
    /// `part_errors` let the differential EXCUSE a part the port cannot realize
    /// rather than read its silence as a clean bill, and `islands` / `pieces` are the
    /// counts of the contact analysis. `finish_errors` is the same excuse
    /// one rule narrower: a finish construct the resolver declines excuses the
    /// `W-FINISH-*` codes on that asset alone, because no geometry code reads a
    /// finish. `finish_components` carries the disjoint-face count of each
    /// region that `W-FINISH-AMBIGUOUS` decides on, so the differential grades
    /// the NUMBER and not only the `> 1` predicate.
    pub fn envelope(&self, path: &str, shape: &str, tier: Tier) -> serde_json::Value {
        let mut out = serde_json::json!({
            "aitna_review": 1,
            "path": path,
            "shape": shape,
            "tier": format!("{tier:?}").to_lowercase(),
            "parts": self.parts,
            "part_errors": self.part_errors,
            "self_crossings": self.self_crossings.iter().map(|c| serde_json::json!({
                "part": c.part, "pairs": c.pairs, "depth": c.depth,
                "volume_bound": c.volume_bound, "noise": c.noise,
            })).collect::<Vec<_>>(),
            "finish_errors": self.finish_errors,
            "finish_components": self.finish_components,
            "islands": self.islands,
            "pieces": self.pieces,
            "overlap_pairs": self.overlap_pairs,
            "clashes": self.clashes.iter().map(|c| serde_json::json!({
                "parts": c.parts, "depth": c.depth, "rest": c.rest, "at": c.at,
            })).collect::<Vec<_>>(),
            "advisories": self.advisories.iter().map(Advisory::to_json).collect::<Vec<_>>(),
            "silenced": self.silenced.iter().map(Advisory::to_json).collect::<Vec<_>>(),
            "not_run": self.not_run.iter().map(NotRun::to_json).collect::<Vec<_>>(),
        });
        if !self.breaks.is_empty() {
            out["breaks"] = self.breaks.iter().map(crate::pieces::Broken::to_json).collect();
        }
        if self.mixed_poses > 0 {
            out["mixed_poses"] = self.mixed_poses.into();
        }
        if !self.not_moved.is_empty() {
            out["not_moved"] = self.not_moved.clone().into();
        }
        if !self.overlap_at_rest.is_empty() {
            out["overlap_at_rest"] = serde_json::json!(self.overlap_at_rest);
        }
        if !self.masses.is_empty() {
            out["mass"] = self.mass_json();
        }
        out
    }

    /// `{"parts": {name: body}, "total": body}`, in kg, m and m³. A part whose weight is not
    /// known has a `why`, and then the total has one too: a sum with a guess in it is a guess.
    fn mass_json(&self) -> serde_json::Value {
        use crate::mass::{together, Body, NoMass, NoVolume};
        let row = |b: &Body| {
            serde_json::json!({
                "mass": b.mass, "volume": b.volume, "centre": b.centre, "inertia": b.inertia,
            })
        };
        let parts: serde_json::Map<String, serde_json::Value> = self
            .masses
            .iter()
            .map(|(name, b)| {
                let v = match b {
                    Ok(b) => {
                        let mut v = row(b);
                        match b.twice {
                            Some(0.0) => {}
                            Some(x) => {
                                v["why"] = format!("copies overlap by {x:.3e} m³, which the mass counts twice").into();
                            }
                            None => v["why"] = "not checked: many copies can overlap, and the mass counts an overlap twice".into(),
                        }
                        v
                    }
                    Err(why) => serde_json::json!({ "why": match why {
                        NoMass::NoDensity => "the material that fills the part has no `density:`",
                        NoMass::NoVolume(NoVolume::Open) => "the part is a surface, so it has no volume",
                        NoMass::NoVolume(NoVolume::Empty) => "the part is empty",
                    } }),
                };
                (name.clone(), v)
            })
            .collect();
        let unknown: Vec<&str> =
            parts.iter().filter(|(_, v)| v.get("why").is_some()).map(|(n, _)| n.as_str()).collect();
        let all: Vec<Body> = self.masses.iter().filter_map(|(_, b)| b.ok()).collect();
        let total = match together(&all) {
            Some(b) if unknown.is_empty() => row(&b),
            _ => serde_json::json!({ "why": format!("the weight of these parts is not known: {}", unknown.join(", ")) }),
        };
        serde_json::json!({ "parts": parts, "total": total })
    }
}

/// [`Review::masses`]: which material fills each part, from the finishes of whole parts.
fn masses(
    ir: &AssetIR,
    parts: &[(String, Mesh)],
) -> Vec<(String, Result<crate::mass::Body, crate::mass::NoMass>)> {
    let kind = |f: &&serde_json::Value| {
        matches!(f["target"][0].as_str(), Some("all" | "part" | "subpart"))
    };
    let fills: Vec<serde_json::Value> = ir.finishes.iter().filter(kind).cloned().collect();
    let has = |m: &serde_json::Value| m.get("density").is_some_and(|d| !d.is_null());
    if !fills.iter().any(|f| has(&f["material"]) || f["cycle"].as_array().into_iter().flatten().any(has)) {
        return Vec::new();
    }
    let geo: HashMap<String, &serde_json::Value> = ir.parts.iter().map(|p| (obj_name(&p.id), &p.geo)).collect();
    let ins: Vec<crate::finish::PartIn<'_>> = parts
        .iter()
        .map(|(n, m)| crate::finish::PartIn { name: n, geo: geo[n], mesh: m })
        .collect();
    let filled = crate::finish::apply_finishes(&ins, &fills, None);
    parts.iter().zip(&filled).map(|((n, m), f)| (n.clone(), crate::mass::body(m, &f.density))).collect()
}

pub(crate) use crate::realize::{rest_worlds, vec3_or_zero};

/// Realize every part of `ir` into WORLD space at the rest pose, exactly as
/// `aitna realize --json` does.
///
/// The third return is the reference's `_world_bbox` per part, in the same
/// order — see the module docstring for why it is not the tight world AABB.
///
/// The fourth return is the LOCAL mesh of each part, with the part's index in
/// `ir.parts`, and it is empty unless `want_local` asks for it. `W-FINISH-*`
/// needs it: `render.py::apply_finishes` runs BEFORE the rig poses anything, so
/// every finish selector resolves in the part's own frame. The clone is paid for
/// only by an asset that carries a side or region finish.
///
/// The fifth return is the LOCAL box diagonal of each part, the reference's
/// `render.py::_local_diag`. `W-OVERLAP` scales its depth floor by it, and that
/// box is the part's OWN box, not the transformed box of the third return.
///
/// The sixth return is the LOCAL mesh of each part named in `rotor_names`, keyed
/// by object name. `I-CARRY` reads a rotor at ZERO DOF, and `realize` bakes each
/// part's transform into its vertices, so the zero-DOF pose IS the local mesh —
/// the mesh this function holds before it applies the rest world matrix. Only a
/// joint's own subject is kept, so the clone is paid for by the rig alone.
#[allow(clippy::type_complexity)]
fn realize_parts(
    ir: &AssetIR,
    want_local: bool,
    rotor_names: &HashSet<String>,
    shapes: &Shapes,
    src: &str,
) -> (
    Vec<(String, Mesh)>,
    BTreeMap<String, String>,
    Vec<(Vec3, Vec3)>,
    Vec<(usize, Mesh)>,
    Vec<f64>,
    HashMap<String, Mesh>,
    Vec<SelfCrossing>,
    Vec<Advisory>,
    Vec<Arc<[f64]>>,
) {
    let worlds = rest_worlds(ir);

    let mut out = Vec::with_capacity(ir.parts.len());
    let mut boxes = Vec::with_capacity(ir.parts.len());
    let mut diags = Vec::with_capacity(ir.parts.len());
    let mut locals = Vec::new();
    let mut rotors: HashMap<String, Mesh> = HashMap::new();
    let mut errs = BTreeMap::new();
    let mut crossings = Vec::new();
    let mut wide = Vec::new();
    let woods = grain::woods(ir);
    let mut grains = Vec::new();
    let mut chords = Vec::with_capacity(ir.parts.len());
    shapes.fill(&ir.parts.iter().map(|p| (&p.geo, &p.curves[..])).collect::<Vec<_>>(), true);
    for (pi, p) in ir.parts.iter().enumerate() {
        let name = obj_name(&p.id);
        let made = {
            let _t = crate::timings::span_labelled(crate::timings::Stage::Realize, || p.id.clone());
            shapes.get(&p.geo, &p.curves, true)
        };
        let made = made.get().expect("`get` realized it");
        let realized = made.mesh();
        if let Some(Ok(Some(m))) = &realized {
            wide.extend(made.wide_cut.map(|c| cut_wide_advisory(&name, c)));
            wide.extend(made.narrow_cut.map(|c| cut_narrow_advisory(&name, c)));
            wide.extend(made.missed.map(|c| cut_miss_advisory(&name, c)));
            wide.extend(made.merged_sweep.then(|| sweep_merge_advisory(&name)));
            if let Some(w) = woods.get(&name) {
                let own = || m.tris.iter().map(|t| t.map(|v| m.pos[v as usize])).collect();
                let tex = m.texture_space().map_or_else(own, |(p, _)| p.as_chunks().0.to_vec());
                grains.push((name.clone(), grain::measure(&m.pos, &m.tris, &tex, w.trunk)));
            }
            if let Some(c) = made.crossing {
                let (lo, hi) = aabb(&m.pos);
                let noise = CROSS_NOISE * dist(lo, hi);
                crossings.push(SelfCrossing {
                    part: name.clone(),
                    pairs: c.pairs,
                    depth: c.depth,
                    volume_bound: c.volume_bound,
                    noise: c.depth <= noise,
                });
            }
        }
        let mut mesh = match realized {
            Some(Ok(Some(m))) => m,
            // No mesh of its own (a bare Path/Edges value) — the reference emits
            // no object for it either, so it is not a part of the review.
            Some(Ok(None)) if has_no_object(&p.geo) => continue,
            // A boolean that left nothing. The reference emits an object with no
            // vertices, and `W-EMPTY` reads it.
            Some(Ok(None)) => Mesh::default(),
            Some(Err(msg)) => {
                errs.insert(name, msg);
                continue;
            }
            None => {
                errs.insert(name, "panic in the realizer".to_string());
                continue;
            }
        };
        if want_local {
            locals.push((pi, mesh.clone()));
        }
        if rotor_names.contains(&name) {
            rotors.insert(name.clone(), mesh.clone());
        }
        // The reference's `_world_bbox`: the LOCAL bound box, cornered, moved,
        // then boxed again.
        let (llo, lhi) = aabb(&mesh.pos);
        diags.push(dist(llo, lhi));
        let mut corners = Vec::with_capacity(8);
        for i in 0..8 {
            corners.push([
                if i & 1 == 0 { llo[0] } else { lhi[0] },
                if i & 2 == 0 { llo[1] } else { lhi[1] },
                if i & 4 == 0 { llo[2] } else { lhi[2] },
            ]);
        }
        if let Some(w) = worlds.get(&p.id) {
            mesh.transform(w);
            for c in &mut corners {
                *c = w.xform_point(*c);
            }
        }
        boxes.push(aabb(&corners));
        chords.push(made.chords.clone());
        out.push((name, mesh));
    }
    wide.extend(grain::advisories(&grains, &woods, src));
    (out, errs, boxes, locals, diags, rotors, crossings, wide, chords)
}

/// For a part that realized to NO mesh: does the reference emit no object for it?
/// The Blender realizer returns `None` for a Path, for an Edges value, for a
/// `section` that misses and for a `fracture` of nothing, and an operation on such
/// a value alone passes the `None` on (`realize.py::_realize_dispatch`). Every
/// other empty value, a boolean that left nothing first of all, is an object with
/// no vertices.
fn has_no_object(geo: &serde_json::Value) -> bool {
    let all = |key: &str| geo[key].as_array().is_some_and(|xs| xs.iter().all(has_no_object));
    match geo["$"].as_str() {
        Some("Path" | "Edges" | "Section" | "Fracture") => true,
        Some("Xf" | "Bevel" | "Shell" | "Offset") => has_no_object(&geo["child"]),
        Some("Extrude") => has_no_object(&geo["profile"]),
        Some("Group" | "Weld") => all("items"),
        Some("Op" | "Smin" | "Bridge") => has_no_object(&geo["a"]) && has_no_object(&geo["b"]),
        _ => false,
    }
}

// ------------------------------------------------------------- SELF-CROSS --

/// One part whose mesh crosses itself after a boolean, as the kernel built it.
#[derive(Clone, Debug, PartialEq)]
pub struct SelfCrossing {
    pub part: String,
    /// The number of triangle pairs that cross.
    pub pairs: usize,
    /// The least move that undoes the deepest crossing, in model units.
    pub depth: f64,
    /// An upper bound on the volume that the surface encloses twice.
    pub volume_bound: f64,
    /// Is the depth inside the rounding of the kernel's f32 input?
    pub noise: bool,
}

/// A depth up to this fraction of the part's box diagonal is ROUNDING. The kernel
/// reads f32 positions, so a coordinate carries up to 2⁻²⁴ ≈ 6e-8 of its own size,
/// and a chain of booleans adds a few of them. MEASURED: the deepest of the six
/// corpus parts that cross is 7.3e-8 of its diagonal (`crane_trolley`).
const CROSS_NOISE: f64 = 1e-6;

/// `W-SELF-CROSS` / `I-SELF-CROSS`: the gate of the CSG kernel accepts a crossing
/// that the kernel itself made (DECISIONS, "The kernel's own output skips the
/// crossing test"), and this rule says so. Rounding is not a defect of the model,
/// so it takes the `I-` prefix. The rule reads a fact of the Rust kernel, so the
/// Blender reference has no twin.
fn self_cross_advisories(crossings: &[SelfCrossing]) -> Vec<Advisory> {
    crossings
        .iter()
        .map(|c| {
            let size = format!(
                "depth {:.2e}, volume at most {:.2e}, {} triangle pair(s)",
                c.depth, c.volume_bound, c.pairs
            );
            let (code, msg) = if c.noise {
                ("I-SELF-CROSS", format!(
                    "the surface of part '{}' crosses itself by a rounding error of the \
                     boolean kernel ({size}). It is too small to see, and the part builds.",
                    c.part
                ))
            } else {
                ("W-SELF-CROSS", format!(
                    "the surface of part '{}' crosses itself after a boolean ({size}). The \
                     part builds, but its volume is not exact and a 3-D printer can refuse \
                     it. Move the operands so that no face or edge almost coincides with \
                     another.",
                    c.part
                ))
            };
            Advisory { code: code.into(), parts: vec![c.part.clone()], msg }
        })
        .collect()
}

// ---------------------------------------------------------------- W-EMPTY --

/// `W-EMPTY` — a part that realized to NO geometry. The reference reads
/// `len(mesh.vertices) == 0` on the built object; the port reads the same
/// property of the realized mesh.
fn empty_advisories(parts: &[(String, Mesh)]) -> Vec<Advisory> {
    parts
        .iter()
        .filter(|(_, m)| m.pos.is_empty())
        .map(|(name, _)| Advisory {
            code: "W-EMPTY".into(),
            parts: vec![name.clone()],
            msg: format!(
                "part '{name}' realized to empty geometry (no vertices) — a boolean that \
                 removed everything (subtracting a superset, or intersecting disjoint \
                 solids), a section that misses, or a collapsed op. Check the operands \
                 overlap as intended."
            ),
        })
        .collect()
}

// ------------------------------------------------------- the contact graph --

/// One contiguous chunk of one part, in world space.
struct Island {
    /// The island's vertices.
    verts: Vec<Vec3>,
    /// The island's triangles, indexing `verts`.
    tris: Vec<[usize; 3]>,
    lo: Vec3,
    hi: Vec3,
    /// A triangle BVH, absent when the island carries no triangle.
    bvh: Option<Bvh>,
}

/// Split one part's mesh into islands. Vertices are welded by POSITION first
/// (see the module docstring), then joined through every triangle edge.
fn islands_of(mesh: &Island) -> Vec<Island> {
    let n = mesh.verts.len();
    if n == 0 {
        return Vec::new();
    }
    let (lo, hi) = aabb(&mesh.verts);
    let diag = dist(lo, hi);
    let weld = WELD_REL * diag.max(1.0);
    // Weld by grid bucket. A cell is the weld radius, so a coincident pair lands
    // in the same cell or an adjacent one; the 27-neighbour scan covers both.
    let cell = if weld > 0.0 { weld } else { 1.0 };
    let key = |p: Vec3| {
        [
            (p[0] / cell).floor() as i64,
            (p[1] / cell).floor() as i64,
            (p[2] / cell).floor() as i64,
        ]
    };
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut uf = UnionFind::new(n);
    for (i, &p) in mesh.verts.iter().enumerate() {
        let k = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let nk = [k[0] + dx, k[1] + dy, k[2] + dz];
                    if let Some(bucket) = grid.get(&nk) {
                        for &j in bucket {
                            if dist(p, mesh.verts[j]) <= weld {
                                uf.union(i, j);
                            }
                        }
                    }
                }
            }
        }
        grid.entry(k).or_default().push(i);
    }
    // Then the reference's own rule: vertices joined by an EDGE share an island.
    for t in &mesh.tris {
        uf.union(t[0], t[1]);
        uf.union(t[1], t[2]);
    }

    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        groups.entry(uf.find(i)).or_default().push(i);
    }
    let mut roots: Vec<usize> = groups.keys().copied().collect();
    roots.sort_unstable();
    let mut out = Vec::with_capacity(roots.len());
    for r in roots {
        let gis = &groups[&r];
        let local: HashMap<usize, usize> =
            gis.iter().enumerate().map(|(li, &gi)| (gi, li)).collect();
        let verts: Vec<Vec3> = gis.iter().map(|&gi| mesh.verts[gi]).collect();
        let mut tris = Vec::new();
        for t in &mesh.tris {
            if local.contains_key(&t[0]) {
                tris.push(t.map(|i| local[&i]));
            }
        }
        // An operation can leave a vertex that no triangle uses, for example on the axis of a
        // lathed wall. It is no piece of the part and nothing shows it.
        if tris.is_empty() {
            continue;
        }
        let (lo, hi) = aabb(&verts);
        let bvh = Bvh::build(&verts, &tris);
        out.push(Island { verts, tris, lo, hi, bvh });
    }
    out
}

/// The tolerance of the GROUND rule of a scene with this box. The contact of two parts has
/// no such tolerance (`review/contact.rs`).
fn contact_eps(lo: Vec3, hi: Vec3) -> f64 {
    CONTACT_EPS_FLOOR.max(CONTACT_EPS_REL * dist(lo, hi))
}

/// The highest `z` that still counts as the ground of the scene: the lowest point of
/// all parts, plus the contact tolerance. `None` for a scene with no vertex.
fn ground_top(parts: &[(String, Mesh)]) -> Option<f64> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in parts.iter().flat_map(|(_, m)| &m.pos) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    lo[2].is_finite().then(|| lo[2] + contact_eps(lo, hi))
}

/// The tolerance of `W-DETACH`, which asks for the parts that come APART: a share of the
/// scene, and not the contact of `review/contact.rs` (TECH_DEBT, "Two rules still have a
/// tolerance that grows with the scene").
fn contact_tolerance(parts: &[(String, Mesh)]) -> f64 {
    let all: Vec<Vec3> = parts.iter().flat_map(|(_, m)| m.pos.iter().copied()).collect();
    let (lo, hi) = aabb(&all);
    CONTACT_EPS_FLOOR.max(CONTACT_EPS_REL * dist(lo, hi))
}

/// The reference's `surfaces_touch`: a triangle of each crosses the other, OR a
/// vertex of one lies within `eps` of the other's SURFACE. The second test is
/// what makes a flush seat with no shared vertices register.
fn surfaces_touch(a: &Island, b: &Island, eps: f64) -> bool {
    if let (Some(ba), Some(bb)) = (&a.bvh, &b.bvh) {
        if ba.overlaps(a, bb, b) {
            return true;
        }
    }
    for (src, dst, tree) in [(a, b, &b.bvh), (b, a, &a.bvh)] {
        let Some(tree) = tree else { continue };
        for &v in &src.verts {
            if tree.near(dst, v, eps) {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------- W-FLOAT --

/// The LOGICAL relation graph the review reads: the parts in ANY attach edge,
/// and the parts a joint drives. Mirrors `render.py::_logical_relations` — the
/// assembly graph's `attach_parent` (which the IR carries per part), widened by
/// the two "rides on" edges of AF-2: a `let`-hosted attach target and a
/// surface-mounted stamping bank.
///
/// The third return is the reference's `comp`: the attach-CONNECTED component
/// of each related part, from a union-find over the same edge set. Two parts in
/// one component are related through a common host, which is what makes
/// `I-LOOSE` stay silent on them. A part in NO edge is absent from the map,
/// exactly as it is absent from the reference's `parent` dict.
///
/// AN ATTACH ON A GROUP NEEDS THE GROUP'S OWN EDGE. `attach middle to:base.top`
/// attaches two GROUPS, and the IR records it only on the parts underneath:
/// every part of `middle` carries `attach_parent = "base"`. The reference's
/// assembly graph carries BOTH rows — measured on `stacked_silo_kit`, its
/// `attach_parent` holds `middle__body -> base` AND `middle -> base` — and the
/// GROUP row is what connects the drums into one component, through the shared
/// nodes `base` and `middle`. Measured again on `orbital_dock`: `mast_pylon ->
/// spine` and `radar_head -> mast_pylon` put every part of both groups in one
/// component, and without those rows `I-LOOSE` fires on three pairs the
/// reference calls related (RESEARCH carries both measurements).
///
/// The port reconstructs the group row from the evidence the flattening leaves:
/// when EVERY part under one namespace prefix carries the SAME host, that host
/// was named on the group, and the prefix takes the edge. The "every part" test
/// is what keeps it tight — `attach_parent` gives a graph node ONE host, so two
/// parts of one group attached to two different hosts cannot have been attached
/// as a group, and must not merge through it.
///
/// The group edge relates the GROUP name, never the host's own parts. On
/// `stacked_silo_kit` this reproduces the reference's `related` set exactly:
/// `base`, `middle`, `middle__body`, `roof`, `roof__body` — the host's part
/// `base__body` is NOT in it, so `W-FLOAT` still asks about it.
fn logical_relations(
    ir: &AssetIR,
    body: &[Stmt],
) -> (HashSet<String>, HashSet<String>, HashMap<String, usize>) {
    let mut related: HashSet<String> = HashSet::new();
    let mut edges: Vec<(String, String)> = Vec::new();
    let mut relate = |a: &str, b: &str| {
        let (a, b) = (obj_name(a), obj_name(b));
        related.insert(a.clone());
        related.insert(b.clone());
        edges.push((a, b));
    };
    for p in &ir.parts {
        if let Some(host) = &p.attach_parent {
            relate(&p.id, host);
        }
    }
    for (group, host) in group_attaches(ir) {
        relate(&group, &host);
    }
    let rel = crate::relations::analyze_shape_relations(body);
    for (part, _stmt, host) in &rel.opaque_attach_warnings {
        relate(part, host);
    }
    for (part, hosts) in crate::relations::stamped_host_parts(body) {
        for host in hosts {
            relate(&part, &host);
        }
    }
    let artic: HashSet<String> = ir
        .joints
        .iter()
        .filter_map(|j| j.part.as_deref().map(obj_name))
        .collect();

    let mut slot: HashMap<&str, usize> = HashMap::new();
    for (a, b) in &edges {
        let n = slot.len();
        slot.entry(a.as_str()).or_insert(n);
        let n = slot.len();
        slot.entry(b.as_str()).or_insert(n);
    }
    let mut uf = UnionFind::new(slot.len());
    for (a, b) in &edges {
        uf.union(slot[a.as_str()], slot[b.as_str()]);
    }
    let mut comp: HashMap<String, usize> = HashMap::new();
    for (name, &i) in &slot {
        comp.insert((*name).to_string(), uf.find(i));
    }
    (related, artic, comp)
}

/// `(group, host)` for every namespace prefix whose parts ALL carry the same
/// attach host — the group-level attach the IR flattened onto its parts. See
/// [`logical_relations`] for why the "all parts" test is the whole rule.
///
/// Every prefix is asked, not just the immediate owner, so a group attached
/// through two levels of nesting still takes its edge.
fn group_attaches(ir: &AssetIR) -> Vec<(String, String)> {
    // prefix -> the shared host so far, or `None` once two parts disagree.
    let mut shared: BTreeMap<&str, Option<Option<&str>>> = BTreeMap::new();
    for p in &ir.parts {
        let host = p.attach_parent.as_deref();
        let mut at = 0usize;
        while let Some(i) = p.id[at..].find("::") {
            let cut = at + i;
            let entry = shared.entry(&p.id[..cut]).or_insert(Some(host));
            if *entry != Some(host) {
                *entry = None;
            }
            at = cut + 2;
        }
    }
    shared
        .into_iter()
        .filter_map(|(g, h)| match h {
            Some(Some(host)) => Some((g.to_string(), host.to_string())),
            _ => None,
        })
        .collect()
}

/// The parts that touch no other part and that no attach or joint holds.
///
/// A lone single-part shape is exempt, and an articulated part belongs to the
/// rig (`I-CARRY` owns it). So is a part that its joint holds with play
/// ([`contact::held`]). A part that stands on the ground of the scene
/// ([`ground_top`]) does not float (DECISIONS, "The severity of each `B-` code").
///
/// Each part gives one of three facts (DECISIONS, "A gap between two parts is a fact"):
///
/// * `W-BURIED`: it is inside another solid. Behind glass it is in sight, and the glass holds
///   it, so then there is no row.
/// * `I-GAP`: it stands beside a part, with a gap of at most [`GAP_REL`] of the longest side
///   of the smaller one. That can be a clearance or a fault, so the row gives the number.
/// * `W-FLOAT`: nothing is near it.
///
/// The copies of one part that one joint moves give one row of `W-FLOAT` with all their
/// names. All copies of one part give one row of the other two.
fn float_advisories(
    ir: &AssetIR,
    parts: &[(String, Mesh)],
    solids: &[Arc<Solid>],
    boxes: &[(Vec3, Vec3)],
    touch: &HashMap<String, HashSet<String>>,
    related: &HashSet<String>,
    artic: &HashSet<String>,
) -> Vec<Advisory> {
    if parts.len() < 2 {
        return Vec::new();
    }
    let ground = ground_top(parts);
    let free: Vec<String> = parts
        .iter()
        .filter(|(name, mesh)| {
            !artic.contains(name)
                && !related.contains(name)
                && touch.get(name).is_none_or(HashSet::is_empty)
                && !ground.is_some_and(|g| mesh.pos.iter().any(|p| p[2] <= g))
        })
        .map(|(name, _)| name.clone())
        .collect();
    let held = contact::held(ir, parts, &free);
    let owner: HashMap<String, &str> =
        ir.parts.iter().filter_map(|p| Some((obj_name(&p.id), p.owner.as_deref()?))).collect();
    struct Row<'a> {
        code: &'static str,
        /// The joint and the name without copy numbers. `None` stays alone.
        copies: Option<(Option<&'a str>, String)>,
        first: usize,
        near: Option<(usize, f64)>,
        names: Vec<String>,
    }
    let mut rows: Vec<Row> = Vec::new();
    for (i, (name, _)) in parts.iter().enumerate() {
        if !free.contains(name) || held.contains(name) {
            continue;
        }
        let bare = without_copy_numbers(name);
        let (code, near, copies) = match hidden_in(parts, solids, boxes, i) {
            Some(host) if see_through(ir, &parts[host].0) => continue,
            Some(host) => ("W-BURIED", Some((host, 0.0)), Some((None, bare))),
            None => match contact::beside(solids, boxes, i) {
                Some(near) => ("I-GAP", Some(near), Some((None, bare))),
                None => {
                    let near = contact::nearest(solids, boxes, i);
                    ("W-FLOAT", near, owner.get(name).map(|joint| (Some(*joint), bare)))
                }
            },
        };
        match rows.iter_mut().find(|r| r.code == code && copies.is_some() && r.copies == copies) {
            Some(r) => r.names.push(name.clone()),
            None => rows.push(Row { code, copies, first: i, near, names: vec![name.clone()] }),
        }
    }
    rows.into_iter()
        .map(|Row { code, copies, first: i, near, names }| {
            let (first, n) = (&names[0], names.len());
            let other = near.map_or("", |(k, _)| parts[k].0.as_str());
            let gap = near.map_or(String::new(), |(_, d)| length(d));
            let what = match (code, copies) {
                ("W-BURIED", _) if n > 1 => format!(
                    "{n} copies of one part are inside other solids, for example '{first}' in '{other}' — \
                     nobody can see them, and nothing holds them. Move them out, or remove them"
                ),
                ("W-BURIED", _) => format!(
                    "part '{first}' is inside '{other}' — nobody can see it, and nothing holds it. Move it \
                     out, or remove it"
                ),
                ("I-GAP", _) if n > 1 => format!(
                    "{n} copies of one part touch nothing and stand close to another part, for example \
                     '{first}', {gap} from '{other}'. For a clearance or a seam that is correct"
                ),
                ("I-GAP", _) => format!(
                    "part '{first}' touches no other part: it stands {gap} from '{other}'. For a clearance \
                     or a seam that is correct"
                ),
                (_, Some((Some(joint), _))) if n > 1 => format!(
                    "{n} parts that the joint '{joint}' moves touch no other part, for example '{first}': the \
                     nearest part is '{other}', {gap} away — they float free; `attach` them to a host (or \
                     leave them if they are deliberately separate pieces)"
                ),
                _ => format!(
                    "part '{first}' touches no other part and has no attach/joint: the nearest part is \
                     '{other}', {gap} away — it floats free; `attach` it to a host (or leave it if it is \
                     deliberately a separate piece)"
                ),
            };
            let hint = if code != "W-BURIED" && is_sheet(&parts[i].1) { SHEET_HINT } else { "" };
            Advisory { code: code.into(), msg: what + hint, parts: names }
        })
        .collect()
}

/// A gap of at most this share of the longest side of the smaller part is a neighbour
/// (`I-GAP`). Above it a part hangs in the air (`W-FLOAT`).
const GAP_REL: f64 = 0.05;

/// Can a viewer look into the part: is the material that covers it clear?
fn see_through(ir: &AssetIR, part: &str) -> bool {
    let clear = |m: &serde_json::Value| {
        m["transmission"].as_f64().is_some_and(|t| t > 0.0) || m["alpha"].as_f64().is_some_and(|a| a < 1.0)
    };
    grain::whole(ir)
        .iter()
        .rfind(|(_, parts)| parts.iter().any(|p| p == part))
        .is_some_and(|(f, _)| clear(&f["material"]) || f["cycle"].as_array().is_some_and(|c| c.iter().any(clear)))
}

/// A length for a person: three digits, in millimetres below one metre.
fn length(d: f64) -> String {
    let (x, unit) = if d < 1.0 { (d * 1e3, "mm") } else { (d, "m") };
    let digits = if x >= 100.0 { 0 } else if x >= 10.0 { 1 } else if x >= 1.0 { 2 } else { 3 };
    format!("{x:.digits$} {unit}")
}

/// `pieces__flowers__3__p` → `pieces__flowers__p`: the copies of one part have one such name.
fn without_copy_numbers(name: &str) -> String {
    name.split("__").filter(|w| !w.bytes().all(|b| b.is_ascii_digit())).collect::<Vec<_>>().join("__")
}

/// What `W-FLOAT` adds for a sheet: a flat shape over a face is a decal and not a part.
const SHEET_HINT: &str = ". A flat shape that lies on a face is a decal: `surface mark = \
    disc(0.1) on <face> @ center`, then `finish mark with: <material>`";

/// Is the mesh an open sheet: has it an edge with one triangle? The positions are read as
/// f32, so that the two sides of a seam are one edge.
fn is_sheet(m: &Mesh) -> bool {
    let at = |v: u32| m.pos[v as usize].map(|x| (x as f32 + 0.0).to_bits());
    let mut edges: HashMap<[[u32; 3]; 2], usize> = HashMap::new();
    for t in &m.tris {
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            let mut e = [at(t[i]), at(t[j])];
            e.sort_unstable();
            if e[0] != e[1] {
                *edges.entry(e).or_default() += 1;
            }
        }
    }
    edges.values().any(|&n| n == 1)
}

// --------------------------------------------------------------- W-ZFIGHT --
//
// `W-ZFIGHT` is TWO rules with one geometric signal, and the standard tier runs
// both (`realize.py::zfight_advisories`, which ends by adding
// `_doubled_face_advisories`):
//
// * ACROSS parts — coincident coplanar faces of two parts that BOTH look into
//   air. That is a visible render defect: the two surfaces flicker against each
//   other. A stacked interface (one part's underside on another's top) faces the
//   OPPOSITE way and is not one.
// * WITHIN one part — a co-facing face stacked exactly on another, which a
//   degenerate `mirror` / `linear` / `grid` / `radial` / `ring` leaves behind
//   when its copies land in place.
//
// BOTH HALVES NOW READ EXACT PREDICATES, and the arithmetic lives in
// [`crate::exact2d`], ported from `aitna/coplanar.py`. Read that module's docs
// for the algorithm; the two rulings it implements are DECISIONS, "W-ZFIGHT
// coplanarity is an exact predicate; the rounded key is a filter" and
// "W-ZFIGHT exposure reads the exact coincident region, not one probe per
// face".
//
// THE PLANE IS EXACT, SO IT IS TRIANGULATION-INVARIANT BY CONSTRUCTION. A face
// carries the canonical integer tuple `(A, B, C, D)` of its plane, reduced to
// `gcd = 1`, with `(A, B, C)` a positive multiple of the winding normal. Two
// faces are coplanar AND co-facing exactly when their tuples are equal, so a
// triangle of a polygon carries the polygon's own tuple and the reference's
// Blender polygons group with this port's triangles. The old rounded key
// `(round(n̂, 2), round(n̂·c, 3))` decided the question on a decimal grid, and
// real geometry sits on that grid's edges (`conveyor_tee`'s cleats at
// `−0.1775`, `orbital_dock`'s lens at `2.5605`); it is gone from the verdict.
//
// THE SIGN IS THE WHOLE RULE: two coincident faces that point the same way
// z-fight, and two that point opposite ways are a stacked interface. Dropping
// the sign would fire on every flush seat in the corpus. The exact tuple keeps
// it — a face and its reverse key to negated tuples.
//
// THE EXPOSURE TEST READS THE REGION, NOT THE FACES. Per part, the union of its
// faces in the shared plane is the solid's boundary restricted to that plane.
// The two regions intersect exactly; an empty intersection ends the question
// (which retires the old in-plane bounding-box test, an approximation that
// could match faces that do not overlap), and a non-empty one is probed at the
// interior points of its own CANONICAL decomposition. Both kernels therefore
// probe the SAME points, whatever either one triangulated.
//
// A ZERO-AREA triangle is dropped. It has no plane, so it is not a face of the
// solid; `Vector.normalized()` in the reference hands a degenerate polygon the
// zero vector instead, which buckets it at the origin key with every other
// degenerate face in the scene. That is an artifact of the mesh library, not a
// claim about a solid.

/// How far off the face the exposure test starts its ray (`p + n̂ · 1e-3`).
const ZF_PROBE: f64 = 1e-3;
/// How far past a hit the parity walk restarts (`loc + d · 1e-4`), and the hit
/// cap (64) — `render.py::_inside`. The advance is not a tolerance: it is what
/// makes two COINCIDENT faces count as ONE crossing, which is exactly the
/// geometry this rule is about.
const ZF_RAY_STEP: f64 = 1e-4;
const ZF_RAY_HITS: usize = 64;

/// One world-space face of one part.
struct Face {
    key: PlaneKey,
    tri: [Vec3; 3],
    c: Vec3,
}

/// Every face of one world mesh, carrying its EXACT plane. A zero-area triangle
/// has no plane and is dropped — see the section note.
fn world_faces(pos: &[Vec3], tris: &[[u32; 3]]) -> Vec<Face> {
    let mut out = Vec::with_capacity(tris.len());
    for t in tris {
        // What a renderer reads: the GLB holds f32.
        let at = |i: u32| pos[i as usize].map(|c| f64::from(c as f32));
        let tri = [at(t[0]), at(t[1]), at(t[2])];
        let Some(key) = face_plane(&tri) else { continue };
        let c = [
            (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
            (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
            (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
        ];
        out.push(Face { key, tri, c });
    }
    out
}

/// The triangles of each mesh whose plane can be the plane of a triangle of another mesh. An exact
/// plane is slow, and few triangles share one, so [`world_faces`] then has little to do.
///
/// Each oriented plane `n · p = d` gives one number, `n · W + S d`. The interval round it holds the
/// error of the arithmetic, so equal planes have intervals that meet. The test keeps each run of
/// intervals with triangles of two meshes. A triangle narrower than `1e-7` of its length shows
/// nothing, and it has no exact direction in `f64`, so the test drops it.
fn shared_faces(meshes: &[(&[Vec3], Vec<[u32; 3]>)]) -> Vec<Vec<[u32; 3]>> {
    // A fixed direction with no meaning of its own: clippy sees Euler's constant in it.
    #[allow(clippy::approx_constant)]
    const W: Vec3 = [0.739_085_133, 1.202_056_903, 0.577_215_665];
    const S: f64 = 0.915_965_594;
    let mut spans: Vec<(f64, f64, usize, usize)> = Vec::new();
    for (m, (pos, tris)) in meshes.iter().enumerate() {
        for (k, t) in tris.iter().enumerate() {
            // the corners that `world_faces` reads
            let [a, b, c] = t.map(|i| pos[i as usize].map(|x| f64::from(x as f32)));
            let (u, v) = (sub(b, a), sub(c, a));
            let n = cross(u, v);
            let (len, sides) = (dot(n, n).sqrt(), (dot(u, u) * dot(v, v)).sqrt());
            if len <= 1e-7 * sides {
                continue;
            }
            let n = n.map(|x| x / len);
            let far = 1.0 + a.iter().map(|x| x.abs()).sum::<f64>();
            let (at, off) = (dot(n, W) + S * dot(n, a), 64.0 * f64::EPSILON * far * (1.0 + sides / len));
            spans.push((at - off, at + off, m, k));
        }
    }
    spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then((a.2, a.3).cmp(&(b.2, b.3))));
    let mut keep: Vec<Vec<usize>> = vec![Vec::new(); meshes.len()];
    let mut from = 0;
    while from < spans.len() {
        let (mut to, mut end) = (from + 1, spans[from].1);
        while to < spans.len() && spans[to].0 <= end {
            end = end.max(spans[to].1);
            to += 1;
        }
        let run = &spans[from..to];
        if run.iter().any(|s| s.2 != run[0].2) {
            run.iter().for_each(|s| keep[s.2].push(s.3));
        }
        from = to;
    }
    for k in &mut keep {
        k.sort_unstable();
    }
    keep.iter().zip(meshes).map(|(k, m)| k.iter().map(|&i| m.1[i]).collect()).collect()
}

/// How deep two meshes are in each other, for `aitna measure`, or `None` when they share no volume.
pub(crate) fn depth_shared(a: &Mesh, b: &Mesh) -> Option<f64> {
    clash::depth_shared(&solid_of(a), &solid_of(b))
}

/// The whole mesh as one [`Island`], for the ray-parity test. No island split:
/// `_inside` casts against the object's WHOLE mesh.
#[inline(never)]
fn solid_of(mesh: &Mesh) -> Island {
    let verts = mesh.pos.clone();
    let tris: Vec<[usize; 3]> = mesh
        .tris
        .iter()
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .collect();
    let (lo, hi) = aabb(&verts);
    let bvh = Bvh::build(&verts, &tris);
    Island { verts, tris, lo, hi, bvh }
}

/// `render.py::_inside` — ray parity. Cast `+Z` from `p`, count the crossings,
/// skipping [`ZF_RAY_STEP`] past each one, at most [`ZF_RAY_HITS`] of them.
///
/// The skip is normative. Two coincident faces sit closer together than the
/// step, so the walk counts them as ONE crossing — without that, a doubled face
/// would flip the parity and read as air.
///
/// A CROSSING IS DECIDED EXACTLY. `p` is very often a mesh VERTEX, so the ray
/// runs through the vertices and along the edges of the surface it measures.
/// [`z_cross`] counts each such degenerate incidence exactly once or exactly
/// zero times, under the symbolic perturbation the section note above it
/// states. That note is the porter-facing law; do not replace it with a
/// tolerance.
///
/// THE ORIGIN ON THE SURFACE HAS NO HONEST PARITY, so this function does not
/// answer for one. A crossing at distance exactly zero still counts, so a point
/// on a face the perturbed ray cuts reads as one crossing, while a point on a
/// face the perturbed ray leaves — the minimum-`x` side of a solid — reads
/// outside. The answer is definite but it depends on which way the sheet the
/// origin sits on faces, and no consumer can rely on that. [`classify`] is
/// where the boundary is decided; read its section note for the three-valued
/// law and the per-consumer table. Each caller of THIS function and what it
/// relies on:
///
/// * `W-ZFIGHT`'s exposure test offsets its probe [`ZF_PROBE`] off the face
///   before it asks, so it never puts an origin on a surface. Unchanged, and
///   the `standard` rung measures this: it did not move by one row.
/// * `I-CARRY`'s rotor lattice asks about CELL CENTRES of a grid over the
///   part's box. A centre on the surface is not a case the corpus reaches.
/// * Ruling A's containment scan reads this walk alone. It scans the WHOLE
///   island's vertices exactly because a vertex on the other's surface has no
///   defined parity, and its boundary law is a separate question the revised
///   ruling B owns — see [`islands_inside`].
/// * `I-HIDDEN` does NOT call this function. It means the STRICT interior and
///   reads [`classify`].
///
/// The reference casts along the object's LOCAL `+Z` and this port along the
/// world `+Z`. Parity does not depend on the direction, so the two agree.
fn inside(solid: &Island, p: Vec3) -> bool {
    let Some(bvh) = &solid.bvh else { return false };
    let mut ts = bvh.z_crossings(solid, p);
    ts.sort_by(|a, b| a.partial_cmp(b).expect("z_cross returns finite distances"));
    let mut hits = 0usize;
    let mut floor = f64::NEG_INFINITY;
    for t in ts {
        if t < floor {
            continue;
        }
        hits += 1;
        if hits == ZF_RAY_HITS {
            break;
        }
        floor = t + ZF_RAY_STEP;
    }
    hits % 2 == 1
}

/// `W-ZFIGHT` — both faces of the rule. Returns the advisories in no particular
/// order; the driver sorts.
/// `advice` gives the last sentence of a row, for the parts at two indices, the normal of
/// the shared plane and its area ([`sheet::advice`]).
fn zfight_advisories(
    parts: &[(String, Mesh)],
    solids: &[Arc<Solid>],
    advice: &dyn Fn(usize, usize, Vec3, f64) -> Option<String>,
) -> Vec<Advisory> {
    let faces: Vec<Vec<Face>> = parts.iter().map(|(_, m)| world_faces(&m.pos, &m.tris)).collect();
    let mut out = cross_part_zfight(parts, &faces, solids, advice, &|_, _, _| true);
    out.extend(doubled_face_advisories(parts, &faces, solids));
    out
}

fn offset(c: Vec3, n: Vec3) -> Vec3 {
    [
        c[0] + n[0] * ZF_PROBE,
        c[1] + n[1] * ZF_PROBE,
        c[2] + n[2] * ZF_PROBE,
    ]
}

/// The CROSS-part half: the exact coincident region of two parts in one exact
/// plane, exposed at some interior point.
fn cross_part_zfight(
    parts: &[(String, Mesh)],
    faces: &[Vec<Face>],
    solids: &[Arc<Solid>],
    advice: &dyn Fn(usize, usize, Vec3, f64) -> Option<String>,
    asked: &dyn Fn(usize, usize, &PlaneKey) -> bool,
) -> Vec<Advisory> {
    // Grouped by the EXACT plane, then by part. `BTreeMap` rather than a hash
    // map so the walk is deterministic — the verdict is a SET and does not
    // depend on it, but a reproducible order makes a divergence reproducible.
    let mut planes: BTreeMap<PlaneKey, BTreeMap<usize, Vec<[Vec3; 3]>>> = BTreeMap::new();
    for (pi, fs) in faces.iter().enumerate() {
        for f in fs {
            planes
                .entry(f.key.clone())
                .or_default()
                .entry(pi)
                .or_default()
                .push(f.tri);
        }
    }
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut out = Vec::new();
    for (key, by_part) in &planes {
        if by_part.len() < 2 {
            continue;
        }
        let n = plane_normal(key);
        let owners: Vec<usize> = by_part.keys().copied().collect();
        for (i, &pa) in owners.iter().enumerate() {
            for &pb in &owners[i + 1..] {
                if seen.contains(&(pa, pb)) || !asked(pa, pb, key) {
                    continue;
                }
                let Some((probes, area)) =
                    coincident_region(key, &by_part[&pa], &by_part[&pb])
                else {
                    continue;
                };
                let hit = probes.into_iter().find(|p| {
                    let q = offset(*p, n);
                    !inside(&solids[pa], q) && !inside(&solids[pb], q)
                });
                let Some(hit) = hit else { continue };
                seen.insert((pa, pb));
                let (a, b) = (&parts[pa].0, &parts[pb].0);
                let mut pair = [a.clone(), b.clone()];
                pair.sort();
                let remedy = advice(pa, pb, n, area).unwrap_or_else(|| {
                    "Offset one by a hair, merge them, or trim with a boolean.".into()
                });
                let off = n[0] * hit[0] + n[1] * hit[1] + n[2] * hit[2];
                out.push(Advisory {
                    code: "W-ZFIGHT".into(),
                    parts: pair.to_vec(),
                    msg: format!(
                        "parts '{}' and '{}' have coincident coplanar faces exposed to \
                         view — they will z-fight. The shared plane faces ({:.3}, {:.3}, \
                         {:.3}) at offset {:.4}, over {:.5} of shared area. {remedy}",
                        pair[0], pair[1], n[0], n[1], n[2], off, area
                    ),
                });
            }
        }
    }
    out
}

/// The identity of ONE face for the doubled-face test: its EXACT plane (which
/// carries the facing, so a face and its reverse do not match) and the exact
/// bit pattern of its three vertices, sorted so a re-winding of the same
/// triangle keys the same.
type FaceKey = (PlaneKey, [[u64; 3]; 3]);

fn face_key(f: &Face) -> FaceKey {
    // `-0.0` is normalised to `0.0`: the reference compares Python floats, where
    // the two are equal, so the bit pattern must not tell them apart.
    let z = |x: f64| if x == 0.0 { 0.0f64 } else { x };
    let mut verts = [
        [z(f.tri[0][0]).to_bits(), z(f.tri[0][1]).to_bits(), z(f.tri[0][2]).to_bits()],
        [z(f.tri[1][0]).to_bits(), z(f.tri[1][1]).to_bits(), z(f.tri[1][2]).to_bits()],
        [z(f.tri[2][0]).to_bits(), z(f.tri[2][1]).to_bits(), z(f.tri[2][2]).to_bits()],
    ];
    verts.sort_unstable();
    (f.key.clone(), verts)
}

/// The WITHIN-part half (`realize.py::_doubled_face_advisories`): a co-facing
/// face stacked on the same spot, and exposed.
///
/// THE IDENTITY TEST IS EXACT ON BOTH SIDES NOW. The reference used to call two
/// faces "the same spot" when their centroids round to the same `1e-4` cell.
/// That is safe on a Blender POLYGON, which is large; it is not safe on a
/// triangle. Measured over the corpus, five parts put two DISTINCT slivers of a
/// beveled or booleaned surface in one cell — `console`'s `indicator_row` has
/// two triangles of area `8.1e-6` whose centroids differ by `1.4e-5`, and
/// `hanging_chain`'s `chain_body` two of area `1.2e-7` differing by `4.3e-5`.
/// Neither is geometry stacked on itself. The advisory CLAIMS the faces are
/// stacked exactly, so both kernels now test exactly: two faces are doubled when
/// they carry the same vertices on the same exact plane.
///
/// The dup COUNT in the message is still triangulation-dependent — a doubled
/// polygon is one repeat for the reference and one per triangle here. The
/// advisory's claim is not: it names the PART, which is what the differential
/// grades.
fn doubled_face_advisories(
    parts: &[(String, Mesh)],
    faces: &[Vec<Face>],
    solids: &[Arc<Solid>],
) -> Vec<Advisory> {
    let mut out = Vec::new();
    for (pi, (name, _)) in parts.iter().enumerate() {
        let mut first: HashMap<FaceKey, (Vec3, Vec3)> = HashMap::new();
        // The exposure verdict of one stacking SPOT, memoized: every repeat of a
        // spot probes the identical point, so the ray is cast once.
        let mut exposed: HashMap<FaceKey, bool> = HashMap::new();
        let mut dup = 0usize;
        for f in &faces[pi] {
            let ck = face_key(f);
            let Some(&(c0, n0)) = first.get(&ck) else {
                first.insert(ck, (f.c, plane_normal(&f.key)));
                continue;
            };
            let air = *exposed
                .entry(ck)
                .or_insert_with(|| !inside(&solids[pi], offset(c0, n0)));
            if air {
                dup += 1;
            }
        }
        if dup > 0 {
            out.push(Advisory {
                code: "W-ZFIGHT".into(),
                parts: vec![name.clone()],
                msg: format!(
                    "part '{name}' has {dup} doubled coincident face(s) — geometry stacked \
                     exactly on itself. A `mirror` across a plane through the body, or a \
                     `linear`/`grid`/`radial`/`ring` with zero spacing (or a count/radius \
                     that lands a copy on another), drops every copy in place: they z-fight \
                     and silently double the mesh. Offset the body off the mirror plane, or \
                     fix the spacing/count so copies land apart."
                ),
            });
        }
    }
    out
}

// --------------------------------------------------------- I-SEAT-APPROX --

/// `I-SEAT-APPROX` — the depth law declined to compute a seat's inset
/// (`render.py::seat_approx_advisories`, DECISIONS "§F.1 closed"). The part
/// still seats, flush at its frame; only the DEPTH is not analytic.
///
/// This reads no geometry. The rows come from the compile, through
/// [`crate::seat_declines`] — the reference reads them off the same side channel
/// (`E.EVAL_SEAT_DECLINES`).
fn seat_approx_advisories(declines: &[SeatDecline]) -> Vec<Advisory> {
    declines
        .iter()
        .map(|d| {
            let part = obj_name(&d.part);
            Advisory {
                code: "I-SEAT-APPROX".into(),
                parts: vec![part.clone()],
                msg: format!(
                    "'{part}' seat depth not computed — {}; the part seats flush at its \
                     frame (origin-at-frame)",
                    d.reason
                ),
            }
        })
        .collect()
}

/// How many decimals show four digits of `x` that are not a leading zero.
fn digits(x: f64) -> usize {
    (3.0 - x.max(1e-12).log10().floor()).max(0.0) as usize
}

/// `x` with four digits, rounded down: a cut of that width still fits.
fn down(x: f64) -> f64 {
    let scale = 10f64.powi(digits(x) as i32);
    (x * scale * (1.0 + 1e-6)).floor() / scale
}

/// A point with four decimals.
fn place(p: crate::mat4::Vec3) -> String {
    let [x, y, z] = p.map(|v| libm::rint(v * 1e4) / 1e4 + 0.0); // no `-0`
    format!("({x}, {y}, {z})")
}

// ------------------------------------------------------------- W-CUT-WIDE --

/// `W-CUT-WIDE` — a `bevel` or a `round` that is wider than the wall between its edge and a
/// hole of the same face, so the new edge of the face goes through the hole
/// (`realize.py::cut_wide_advisories`). `bevel.rs` finds it where it cuts.
fn cut_wide_advisory(part: &str, cut: crate::bevel::WideCut) -> Advisory {
    let crate::bevel::WideCut { asked: width, fits, at } = cut;
    let (dw, df) = (digits(width), digits(fits));
    let fits = down(fits);
    if let Some(at) = at {
        return Advisory {
            code: "W-CUT-WIDE".into(),
            parts: vec![part.to_string()],
            msg: format!(
                "part '{part}' has a `bevel` or a `round` of width {width:.dw$}, and a face beside \
                 the corner at {} has room for {fits:.df$} only, so the surface folds there. Make \
                 the cut smaller, or cut each solid before you join them.",
                place(at)
            ),
        };
    }
    Advisory {
        code: "W-CUT-WIDE".into(),
        parts: vec![part.to_string()],
        msg: format!(
            "part '{part}' has a `bevel` or a `round` of width {width:.dw$}, and it goes through \
             a hole of the same face, so the surface folds. The largest width that fits \
             between the edge and the hole is {fits:.df$}. Make the cut smaller, or cut the \
             hole after it."
        ),
    }
}

// ----------------------------------------------------------- W-CUT-NARROW --

/// `W-CUT-NARROW` — the kernel builds a `bevel` or a `round` narrower than its source says
/// (`realize.py::cut_narrow_advisories`). `facet` tells a limit of the kernel from one of the
/// shape. The kernel does not know if a wider cut fits past the facet, and the message says so.
fn cut_narrow_advisory(part: &str, cut: crate::bevel::NarrowCut) -> Advisory {
    let crate::bevel::NarrowCut { asked, built, facet, at, long } = cut;
    let (da, db, dl) = (digits(asked), digits(built), digits(long));
    let built = down(built);
    let limit = match long {
        0.0 => format!("the face at {} has no room for more", place(at)),
        x if x.is_nan() => "a face has no room for more".into(),
        _ => format!("the edge at {} is only {long:.dl$} long", place(at)),
    };
    let why = if facet {
        "The cut stops at the end of one facet of a curve. The kernel causes this limit, so a \
         wider cut can fit. See first if the part is thick enough there for the width."
    } else if long == 0.0 || long.is_nan() {
        "A wider cut folds that face. Write the width that is built, make the part thicker there, \
         or make the hole or the join after the cut."
    } else {
        "A wider cut makes a face or an edge of the part vanish. Write the width that is built, \
         or make the part thicker."
    };
    Advisory {
        code: "W-CUT-NARROW".into(),
        parts: vec![part.to_string()],
        msg: format!(
            "part '{part}' has a `bevel` or a `round` of width {asked:.da$}, and it is built \
             {built:.db$} wide: {limit}. All edges of one cut share the smallest width. {why}"
        ),
    }
}

// ---------------------------------------------------------- I-SWEEP-MERGE --

/// `I-SWEEP-MERGE` — the tube of a `sweep` passes through itself, and the kernel united it
/// (`realize.py::sweep_merge_advisories`). That is the meaning of such a sweep, so it is no defect.
fn sweep_merge_advisory(part: &str) -> Advisory {
    Advisory {
        code: "I-SWEEP-MERGE".into(),
        parts: vec![part.to_string()],
        msg: format!(
            "part '{part}' has a `sweep` that passes through itself. The places that overlap are one \
             solid, with no wall inside it. This is information: you have nothing to change. For \
             separate turns, move them apart or make the profile smaller."
        ),
    }
}

// ------------------------------------------------------------- W-CUT-MISS --

/// `W-CUT-MISS` — the selector of a `bevel` or a `round` names an edge that the solid does
/// not have, so that edge gets no cut (`realize.py::cut_miss_advisories`). An earlier cut
/// that ends at the same corner makes the edge shorter.
fn cut_miss_advisory(part: &str, (missed, asked): (usize, usize)) -> Advisory {
    Advisory {
        code: "W-CUT-MISS".into(),
        parts: vec![part.to_string()],
        msg: format!(
            "part '{part}' has a selective `bevel` or `round` that does not cut {missed} of the \
             {asked} edge(s) that it selects, because the solid that it cuts does not have \
             them. An earlier cut or boolean changed them. Put edges that meet in one \
             selector, `group([e1, e2])`, or select on the solid as it is now."
        ),
    }
}

// ----------------------------------------------------------- W-RAIL-SCALE --

// ----------------------------------------------------------- W-LOFT-CROSS --

/// `W-LOFT-CROSS` — a loft through three or more sections whose wall passes through
/// itself (`realize.py::loft_cross_advisories`). The test is the one that refuses a
/// self-crossing `sweep`, on the canonical mesh of the wall. It is an advisory and
/// not a refusal (smooth-loft plan, L7).
fn loft_cross_advisories(ir: &AssetIR, known: &Shapes) -> Vec<Advisory> {
    // the section count of the first such loft in a part's serialized geometry
    fn crossing(g: &Value, known: &Shapes) -> Option<usize> {
        let o = match g {
            Value::Array(a) => return a.iter().find_map(|g| crossing(g, known)),
            Value::Object(o) => o,
            _ => return None,
        };
        if o.get("$").and_then(Value::as_str) == Some("LoftN") {
            let curves = o.get("curves")?;
            let crosses = known.loft_crosses(g, || {
                let curves: Vec<Vec<Piece>> = serde_json::from_value(curves.clone()).ok()?;
                let ruled = o.get("ruled").and_then(Value::as_bool).unwrap_or(false);
                let wall = crate::realize::bm_loft_n(&curves, ruled, false);
                Some(crate::csg::self_crosses_at_seams(&wall))
            });
            if crosses? {
                return curves.as_array().map(Vec::len);
            }
        }
        o.values().find_map(|g| crossing(g, known))
    }
    ir.parts
        .iter()
        .filter_map(|p| Some((obj_name(&p.id), crossing(&p.geo, known)?)))
        .map(|(name, n)| Advisory {
            code: "W-LOFT-CROSS".into(),
            msg: format!(
                "part '{name}' has a `loft` through {n} sections whose wall passes through \
                 itself, so it bounds no well-defined solid and has no clean front. Sections \
                 with very unequal spacing overshoot: space them evenly, move two sections \
                 that cross apart, or join them with `ruled: true`"
            ),
            parts: vec![name],
        })
        .collect()
}

// ----------------------------------------------------------------- E-DROP --

/// `E-DROP` — a part the evaluator dropped, so it never reached the mesh
/// (`aitna/bpy/ide_worker.py`: the loop over `build_skips`). The static check
/// stays green and the part simply vanishes, which is the whole reason the code
/// exists.
///
/// This reads no geometry. The rows are [`AssetIR::skips`], which `compile.rs`
/// carries in the reference's own spelling, `"{shape}:{part}: {note}"`.
///
/// The reference keys the rows by `(shape, part)` in a dict before it emits
/// them, so two rows for one part of one shape collapse and the LAST note wins.
/// The map below reproduces that.
fn drop_advisories(skips: &[String]) -> Vec<Advisory> {
    let mut rows: BTreeMap<(String, String), String> = BTreeMap::new();
    for row in skips {
        let Some((shape, rest)) = row.split_once(':') else {
            continue;
        };
        let Some((part, note)) = rest.split_once(": ") else {
            continue;
        };
        rows.insert((shape.to_string(), part.to_string()), note.to_string());
    }
    rows.into_iter()
        .map(|((_, part), note)| Advisory {
            code: "E-DROP".into(),
            parts: vec![part.clone()],
            msg: format!("part '{part}' dropped at eval — {note}"),
        })
        .collect()
}

// ----------------------------------------------------------------- W-SEAT --

/// The distance of the box `[lo, hi]` from the line `p + t·a`, or from the point `p` when
/// `a` is 0 (`realize.py::_line_box_distance`). The square of the distance at `t` is convex,
/// and a parabola between two values of `t` where the line meets the plane of a face. So its
/// least value is at such a `t`, or at the vertex of one of the parabolas.
fn line_box_distance(p: Vec3, a: Vec3, lo: Vec3, hi: Vec3) -> f64 {
    let gap = |d: usize, t: f64| {
        let x = p[d] + t * a[d];
        if x < lo[d] { x - lo[d] } else if x > hi[d] { x - hi[d] } else { 0.0 }
    };
    let far = |t: f64| (0..3).map(|d| gap(d, t) * gap(d, t)).sum::<f64>();
    let mut ts: Vec<f64> = (0..3)
        .filter(|&d| a[d] != 0.0)
        .flat_map(|d| [(lo[d] - p[d]) / a[d], (hi[d] - p[d]) / a[d]])
        .collect();
    ts.sort_by(f64::total_cmp);
    let mut best = ts.iter().map(|&t| far(t)).fold(far(0.0), f64::min);
    for w in ts.windows(2) {
        let m = (w[0] + w[1]) / 2.0;
        let (mut top, mut low) = (0.0, 0.0);
        for (d, k) in a.iter().enumerate() {
            let g = gap(d, m);
            if g != 0.0 {
                top += k * g;
                low += k * k;
            }
        }
        if low > 0.0 {
            best = best.min(far((m - top / low).clamp(w[0], w[1])));
        }
    }
    best.sqrt()
}

/// `W-SEAT` — a hinge subject whose pivot lies OUTSIDE its own bounds by more
/// than half its box diagonal (`realize.py::seat_advisories`). A joint
/// ANNOTATES placement; it does not move a part, so the author who expected it
/// to gets a part left where it was authored, orbiting a distant anchor.
///
/// THE DISTANCE IS TO THE LINE of the joint (AF-422). A turn about a line does not change
/// when the author writes other points of it, so the advisory must not change either:
/// `axis(segment(a, b))` says a direction and any two points. Only a target that names a
/// PLACE, a Frame or `f.normal`, is measured from that place ([`JointNode::place`]): there
/// the author expects the part, and a wheel under its stem is on the line and still wrong.
///
/// The measurement is the reference's exactly: the distance to the part's bounding
/// box (zero inside it), against half the box diagonal. Both terms read a box, so the
/// predicate is triangulation-invariant.
///
/// BOTH SIDES ARE READ AT ZERO DOF. `JointNode::pivot` is written in the frame the
/// author drew the part in, so the box must be too, and that is the box of the LOCAL
/// mesh. The posed box includes every ancestor's rest DOF.
///
/// The TIER GATE is the reference's too, and it is not on this rule — it is on
/// the joint list. `render.py::geo_review` narrows the joints to the ANIMATED
/// ones below the animation tier, so the standard rung asks the question only
/// of a hinge some `animate` channel drives. Above it, every hinge is asked.
fn seat_advisories(ir: &AssetIR, locals: &HashMap<String, Mesh>, tier: Tier) -> Vec<Advisory> {
    let named = coverage::named_joints(ir);
    let mut out = Vec::new();
    for j in &ir.joints {
        if j.kind != "hinge" {
            continue;
        }
        if tier < Tier::Animation && !named.contains(j.id.as_str()) {
            continue;
        }
        let Some(part) = j.part.as_deref().map(obj_name) else {
            continue;
        };
        let Some(local) = locals.get(&part).filter(|m| !m.pos.is_empty()) else {
            continue;
        };
        let (lo, hi) = aabb(&local.pos);
        let piv = vec3_or_zero(&j.pivot);
        let diag = dist(lo, hi);
        let diag = if diag == 0.0 { 1e-9 } else { diag };
        let along = if j.place { [0.0; 3] } else { vec3_or_zero(&j.axis) };
        let d = line_box_distance(piv, along, lo, hi);
        if d > diag * 0.5 {
            let name = &j.id;
            out.push(Advisory {
                code: "W-SEAT".into(),
                parts: vec![part.clone()],
                msg: format!(
                    "joint '{name}' pivots '{part}' about {} {d:.2} away from the \
                     part (outside its bounds) and the part carries no seat — joints \
                     ANNOTATE placement, they don't move parts. To place it at the anchor, \
                     mount it (`{} {part} to:<anchor> by:<port>`) or author the part AT its \
                     pivot.",
                    if j.place { "an anchor" } else { "a line" },
                    j.kind
                ),
            });
        }
    }
    out
}

// ---------------------------------------------------------------- I-CARRY --

// `I-CARRY` (`realize.py::carry_advisories`) names a part that SITS ON a rotor
// the joint does not carry: it stays where the author drew it while the rotor
// turns out from under it. The rule is a chain of exact predicates with five
// exemptions, and every one of them is the reference's:
//
//   * the author already named a host for the candidate (`mounted`);
//   * the candidate SURROUNDS the rotor ([`wraps_footprint`]) — the pair is the
//     other way round;
//   * the rotor turns INSIDE the candidate ([`lies_inside`]) — at least
//     [`CARRY_INSIDE_FRAC`] of the rotor's solid sample falls in the candidate's
//     convex hull;
//   * the candidate is a BEARING — a hinge's axis crosses it ([`line_hits_box`]),
//     it is a body of revolution about that axis ([`axisymmetric`]), and it
//     carries no further joint ([`carries_a_chain`]);
//   * the candidate is parented by the rig, or is the rotor itself.
//
// The pose the rule reads is the reference's: a rotor on an unbroken chain of
// hinges ([`hinge_chain`]) is read at ZERO DOF, which is the part's own basis —
// `realize` bakes each part's transform into its vertices, so the zero-DOF pose
// is exactly the LOCAL mesh this port holds before it applies the rest world
// matrix. Every other rotor, and every candidate, is read in world space.

/// The fraction of the rotor's solid that must fall in the candidate's hull for
/// the rotor to read as INSIDE it (`realize.py::CARRY_INSIDE_FRAC`).
const CARRY_INSIDE_FRAC: f64 = 0.1;
/// The rotor's solid sample is the cell centres of an `n³` lattice over its own
/// box (`realize.py::_CARRY_GRID`).
const CARRY_GRID: usize = 14;
/// A part reads as a body of revolution when a generic rotation about the axis
/// moves every surface point by less than this fraction of its radius
/// (`realize.py::AXISYM_TOL_FRAC` — `0.03` ⇔ a 13-gon reads as round).
const AXISYM_TOL_FRAC: f64 = 0.03;
/// The two GENERIC test angles, in radians — deliberately not a facet multiple.
const AXISYM_ANGLES: [f64; 2] = [0.7, 1.9];
/// At most this many vertices are sampled, by STRIDE and not by prefix.
const AXISYM_SAMPLES: usize = 600;

/// The reference's axis normalization: a degenerate axis falls back to `+Z`.
fn unit_axis(a: Vec3) -> Vec3 {
    let l = norm3(a);
    if l > 1e-9 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn norm3(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

/// `realize.py::_line_hits_box` — does the INFINITE line `p0 + t·d` cross the
/// axis-aligned box? The slab method; an axis the line runs parallel to
/// contributes a containment test instead.
fn line_hits_box(p0: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> bool {
    let (mut t0, mut t1) = (-1e30f64, 1e30f64);
    for i in 0..3 {
        if d[i].abs() < 1e-9 {
            if p0[i] < lo[i] || p0[i] > hi[i] {
                return false;
            }
            continue;
        }
        let (a, b) = ((lo[i] - p0[i]) / d[i], (hi[i] - p0[i]) / d[i]);
        let (l, h) = if a <= b { (a, b) } else { (b, a) };
        t0 = t0.max(l);
        t1 = t1.min(h);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Rotate `v` about the UNIT axis `a` by `th` — Rodrigues' rotation, which is
/// `mathutils.Matrix.Rotation(th, 4, a)` applied to a vector.
fn rotate_about(v: Vec3, a: Vec3, th: f64) -> Vec3 {
    let (c, s) = (th.cos(), th.sin());
    let k = cross(a, v);
    let d = dot(a, v) * (1.0 - c);
    [
        v[0] * c + k[0] * s + a[0] * d,
        v[1] * c + k[1] * s + a[1] * d,
        v[2] * c + k[2] * s + a[2] * d,
    ]
}

/// `realize.py::_axisymmetric` — is the part a BODY OF REVOLUTION about the line
/// `(pivot, axis)`?
///
/// A solid `S` is a body of revolution about the axis when `R_θ S = S` for every
/// angle `θ`. The mesh only approximates `S`, so the test asks the same law
/// within a tolerance: rotate a sample of the part's own vertices by the two
/// generic angles of [`AXISYM_ANGLES`], and ask whether each rotated point still
/// lands on the part's surface, within `AXISYM_TOL_FRAC · R`. `R` is the largest
/// distance from the axis, so the measure is scale-free. A part ON the axis with
/// no radius is trivially invariant and answers `true`.
///
/// The reference reads `find_nearest(q)` and compares its distance against the
/// limit; [`Bvh::near`] answers the same question with the same limit.
fn axisymmetric(mesh: &Mesh, solid: &Island, pivot: Vec3, axis: Vec3) -> bool {
    let Some(bvh) = &solid.bvh else { return false };
    if mesh.pos.is_empty() {
        return false;
    }
    let a = unit_axis(axis);
    let rel: Vec<Vec3> = mesh.pos.iter().map(|&v| sub(v, pivot)).collect();
    let radial: Vec<f64> = rel
        .iter()
        .map(|&d| norm3(sub(d, mul(a, dot(d, a)))))
        .collect();
    let r = radial.iter().copied().fold(0.0f64, f64::max);
    if r < 1e-9 {
        return true;
    }
    // A STRIDE over the whole list, not a prefix: a prefix reads one end of the
    // part only.
    let idx: Vec<usize> = if rel.len() > AXISYM_SAMPLES {
        let step = rel.len() as f64 / AXISYM_SAMPLES as f64;
        (0..AXISYM_SAMPLES)
            .map(|k| (k as f64 * step) as usize)
            .collect()
    } else {
        (0..rel.len()).collect()
    };
    let lim = AXISYM_TOL_FRAC * r;
    for th in AXISYM_ANGLES {
        for &i in &idx {
            if radial[i] < 0.05 * r {
                continue; // a near-axis point never moves
            }
            let q = add(pivot, rotate_about(rel[i], a, th));
            if !bvh.near(solid, q, lim) {
                return false;
            }
        }
    }
    true
}

/// `realize.py::_carries_a_chain` — does the candidate stand between the rotor
/// and ANOTHER joint on the same axis? A bearing is the LAST part on the axis; a
/// part with a further joint is a LINK, it holds that joint's whole sub-chain
/// clear of the rotor, and the bearing exemption does not apply.
///
/// The test is in the rotor's axis frame: `â` is the joint axis, `h` the
/// distance along it from the pivot, `r` the distance from the axis line.
/// Another joint qualifies when its pivot lies inside the candidate's own radius
/// (`r ≤ R`) and no nearer the rotor than the candidate's near end (`h ≥ h₀`).
fn carries_a_chain(
    lo: Vec3,
    hi: Vec3,
    j: &crate::ir::JointNode,
    all: &[crate::ir::JointNode],
) -> bool {
    let a = unit_axis(vec3_or_zero(&j.axis));
    let p0 = vec3_or_zero(&j.pivot);
    let mut r = 0.0f64;
    let mut h0 = f64::INFINITY;
    for i in 0..8 {
        let c = sub(
            [
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ],
            p0,
        );
        let h = dot(c, a);
        r = r.max(norm3(sub(c, mul(a, h))));
        h0 = h0.min(h);
    }
    for jo in all {
        if jo.id == j.id {
            continue;
        }
        let d = sub(vec3_or_zero(&jo.pivot), p0);
        let h = dot(d, a);
        if norm3(sub(d, mul(a, h))) <= r + 1e-6 && h >= h0 - 1e-6 {
            return true;
        }
    }
    false
}

/// `realize.py::_hinge_chain` — is every joint from `j` up to the root a HINGE?
///
/// A hinge's rest DOF TURNS its part about a pivot, so the part stays where the
/// author drew it. A `slide` or a `travel` rest DOF PLACES its part instead, and
/// there the rest pose IS the authored placement. Only on a chain of hinges does
/// `I-CARRY` read the rotor at zero DOF.
fn hinge_chain(j: &crate::ir::JointNode, by: &HashMap<&str, &crate::ir::JointNode>) -> bool {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut cur = Some(j);
    while let Some(c) = cur {
        if !seen.insert(c.id.as_str()) {
            break;
        }
        if c.kind != "hinge" {
            return false;
        }
        cur = c.parent.as_deref().and_then(|p| by.get(p).copied());
    }
    true
}

/// `realize.py::_carry_contact` — does the candidate TOUCH the rotor, or sink
/// into it? Exact and constant-free: the candidate's underside does not clear
/// the rotor's top.
fn carry_contact(cand: (Vec3, Vec3), rotor: (Vec3, Vec3)) -> bool {
    cand.0[2] <= rotor.1[2]
}

/// `realize.py::_wraps_footprint` — does the candidate SURROUND the rotor, so
/// that the candidate is the HOST and the rotor the rider? PROPER containment of
/// the rotor's footprint, and the candidate's underside STRICTLY below the
/// rotor's top. Both conditions are exact.
fn wraps_footprint(cand: (Vec3, Vec3), rotor: (Vec3, Vec3)) -> bool {
    let (c0, c1) = cand;
    let (t0, t1) = rotor;
    (0..2).all(|i| c0[i] <= t0[i] && c1[i] >= t1[i])
        && (0..2).any(|i| c0[i] < t0[i] || c1[i] > t1[i])
        && c0[2] < t1[2]
}

/// `realize.py::_solid_points` — points of a regular grid inside the rotor's own
/// SOLID, in the frame the rule reads it in.
///
/// This is the sample the "how much of the rotor lies inside the candidate"
/// fraction must use. A surface sample answers a different question and a vertex
/// sample answers the tessellation. The grid holds the cell centres of a
/// [`CARRY_GRID`]³ lattice over the part's box, kept when the parity walk says
/// the point is in the part.
fn solid_points(pose: &Island, lo: Vec3, hi: Vec3) -> Vec<Vec3> {
    let n = CARRY_GRID;
    let mut out = Vec::new();
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                let p = [
                    lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.5) / n as f64,
                    lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.5) / n as f64,
                    lo[2] + (hi[2] - lo[2]) * (k as f64 + 0.5) / n as f64,
                ];
                if inside(pose, p) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// `realize.py::_lies_inside` — does the rotor lie INSIDE the candidate?
///
/// The law: at least [`CARRY_INSIDE_FRAC`] of the rotor's SOLID falls in the
/// candidate's convex hull, so the candidate encloses the rotor and is the HOST.
/// The threshold is READ OFF the 661-pair table (`tools/measure_carry.py`), not
/// fitted — see `DECISIONS.md` "I-CARRY reads the rotor's solid, not its box".
///
/// The hull is built from the candidate's world VERTICES ONLY, never its faces;
/// `hull.rs`'s header states why, and a degenerate cloud contains nothing there
/// exactly as a `None` hull contains nothing in the reference.
fn lies_inside(rotor_solid: &[Vec3], cand_hull: &crate::hull::Hull) -> bool {
    cand_hull.contained_fraction(rotor_solid) >= CARRY_INSIDE_FRAC
}

/// `I-CARRY` — a part seated on a rotor the joint does not carry.
///
/// The TIER GATE is the reference's, and it sits on the JOINT LIST, not on the
/// rule: `render.py::geo_review` narrows the joints to the ANIMATED ones below
/// the animation tier, so the standard rung asks the question only of a joint
/// some `animate` channel drives. `all` stays the FULL joint set at every tier —
/// [`hinge_chain`] and [`carries_a_chain`] must see a joint the tier filter hid.
fn carry_advisories(
    ir: &AssetIR,
    parts: &[(String, Mesh)],
    boxes: &[(Vec3, Vec3)],
    rotor_locals: &HashMap<String, Mesh>,
    parented: &HashSet<String>,
    mounted: &HashSet<String>,
    tier: Tier,
) -> Vec<Advisory> {
    let index: HashMap<&str, usize> = parts
        .iter()
        .enumerate()
        .map(|(i, (n, _))| (n.as_str(), i))
        .collect();
    let by: HashMap<&str, &crate::ir::JointNode> =
        ir.joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let named = coverage::named_joints(ir);

    // The candidate's world solid, its BVH and its hull, all built once.
    let mut hulls: HashMap<usize, crate::hull::Hull> = HashMap::new();
    let mut solids: HashMap<usize, Island> = HashMap::new();

    let mut out = Vec::new();
    for j in &ir.joints {
        if tier < Tier::Animation && !named.contains(j.id.as_str()) {
            continue;
        }
        let Some(target) = j.part.as_deref().map(obj_name) else {
            continue;
        };
        let Some(&ti) = index.get(target.as_str()) else {
            continue;
        };
        let zdof = hinge_chain(j, &by);
        // At zero DOF the rotor is its own basis, which is this port's LOCAL
        // mesh; otherwise it is the world mesh the realizer already posed.
        let local = rotor_locals.get(&target);
        let rotor_mesh = match (zdof, local) {
            (true, Some(m)) => m,
            _ => &parts[ti].1,
        };
        let (tlo, thi) = if zdof {
            aabb(&rotor_mesh.pos)
        } else {
            boxes[ti]
        };
        let tcz = (tlo[2] + thi[2]) / 2.0;
        let mut rotor_solid: Option<Vec<Vec3>> = None;

        for (ci, (name, mesh)) in parts.iter().enumerate() {
            if ci == ti || parented.contains(name) || mounted.contains(name) {
                continue;
            }
            let (clo, chi) = boxes[ci];
            let cx = (clo[0] + chi[0]) / 2.0;
            let cy = (clo[1] + chi[1]) / 2.0;
            let in_foot = tlo[0] - 1e-4 <= cx
                && cx <= thi[0] + 1e-4
                && tlo[1] - 1e-4 <= cy
                && cy <= thi[1] + 1e-4;
            // Stacked ON the rotor: centred above it, and touching it — not
            // floating with a gap (a gimbal), not off to one side (a bracket).
            let above = (clo[2] + chi[2]) / 2.0 > tcz;
            if !(in_foot && above && carry_contact((clo, chi), (tlo, thi))) {
                continue;
            }
            if wraps_footprint((clo, chi), (tlo, thi)) {
                continue; // the candidate is the host
            }
            let sample = rotor_solid.get_or_insert_with(|| {
                let pose = solid_of(rotor_mesh);
                solid_points(&pose, tlo, thi)
            });
            let hull = hulls
                .entry(ci)
                .or_insert_with(|| crate::hull::convex_hull(&mesh.pos));
            if lies_inside(sample, hull) {
                continue; // the rotor turns INSIDE it
            }
            if j.kind == "hinge"
                && !carries_a_chain(clo, chi, j, &ir.joints)
                && line_hits_box(
                    vec3_or_zero(&j.pivot),
                    vec3_or_zero(&j.axis),
                    clo,
                    chi,
                )
            {
                let solid = solids.entry(ci).or_insert_with(|| solid_of(mesh));
                if axisymmetric(mesh, solid, vec3_or_zero(&j.pivot), vec3_or_zero(&j.axis)) {
                    continue; // a bearing — it turns with nothing to show for it
                }
            }
            let jn = &j.id;
            out.push(Advisory {
                code: "I-CARRY".into(),
                parts: vec![name.clone()],
                msg: format!(
                    "part '{name}' is seated on '{target}' (moves under joint '{jn}') but \
                     isn't carried by it — it stays put when the joint moves. `attach \
                     {name} to:(… on {target} …)` so the rig carries it; a part with a \
                     joint of its own chains instead with `on {jn}`."
                ),
            });
        }
    }
    out
}

/// `render.py::_explicit_hosts` — the parts whose carrier the AUTHOR named: the
/// assembly graph's `attach_parent`, widened by the same two "rides on" edges
/// [`logical_relations`] adds (a `let`-hosted attach target, a surface-mounted
/// stamping bank — AF-2). `I-CARRY` stays silent on such a part (AF-12).
///
/// A part that is only a HOST is absent: hosting somebody else does not say who
/// carries you. The GROUP attach edges are absent too — the reference's map is
/// keyed by the child the author named, and a group edge names no child.
fn explicit_hosts(ir: &AssetIR, body: &[Stmt]) -> HashSet<String> {
    let mut out: HashSet<String> = HashSet::new();
    for p in &ir.parts {
        if p.attach_parent.as_deref().is_some_and(|h| !h.is_empty()) {
            out.insert(obj_name(&p.id));
        }
    }
    let rel = crate::relations::analyze_shape_relations(body);
    for (part, _stmt, host) in &rel.opaque_attach_warnings {
        if !host.is_empty() {
            out.insert(obj_name(part));
        }
    }
    for (part, hosts) in crate::relations::stamped_host_parts(body) {
        if hosts.iter().any(|h| !h.is_empty()) {
            out.insert(obj_name(&part));
        }
    }
    out
}

// ---------------------------------------------------------------- I-LOOSE --

/// `I-LOOSE` — two parts that TOUCH but sit in different attach components with
/// no relation between them (`render.py::relation_advisories`, its `intensive`
/// half). They read as one piece and are not bound; the overlap counterpart of
/// `I-SEAM`'s gap.
///
/// One row tells all pairs of two FAMILIES of copies ([`family_of`]), so that 1551 contacts
/// of a marquetry give 44 rows. Its `parts` are the first pair, and then the other parts.
///
/// The contact graph is the one `W-FLOAT` already builds, and the components
/// are `logical_relations`'s union-find over the attach edges. An articulated
/// part is exempt on either side — the rig owns it.
/// Above this number of rows, `I-LOOSE` gives one row for each part that many others touch.
const LOOSE_ROWS: usize = 100;

/// The rows of a landscape: every tree, wall and car touches the grass. Take the part with
/// the most pairs, give one row for it and the parts that touch it, and go on with the
/// pairs that are left. Equal counts go by name.
fn loose_by_host(pairs: BTreeSet<[String; 2]>) -> Vec<Advisory> {
    let mut left = pairs;
    let mut out = Vec::new();
    while !left.is_empty() {
        let mut count: BTreeMap<&String, usize> = BTreeMap::new();
        for [a, b] in &left {
            *count.entry(a).or_default() += 1;
            *count.entry(b).or_default() += 1;
        }
        let most = *count.values().max().expect("a pair has two parts");
        let host = (*count.iter().find(|(_, &n)| n == most).expect("the maximum").0).clone();
        let (mine, rest): (BTreeSet<_>, BTreeSet<_>) =
            left.into_iter().partition(|pair| pair.contains(&host));
        left = rest;
        let on: Vec<String> =
            mine.into_iter().map(|[a, b]| if a == host { b } else { a }).collect::<BTreeSet<_>>().into_iter().collect();
        let named = on.iter().take(6).map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", ");
        out.push(Advisory {
            code: "I-LOOSE".into(),
            msg: format!(
                "'{host}' touches {} part(s) that share no attach/joint with it ({named}{}). \
                 `attach` those that should ride on it",
                on.len(),
                if on.len() > 6 { ", …" } else { "" }
            ),
            parts: std::iter::once(host).chain(on).collect(),
        });
    }
    out
}

fn loose_advisories(
    parts: &[(String, Mesh)],
    touch: &HashMap<String, HashSet<String>>,
    artic: &HashSet<String>,
    comp: &HashMap<String, usize>,
    placed: &dyn Fn(&str, &str) -> Option<placed::Seat>,
) -> Vec<Advisory> {
    if parts.len() < 2 {
        return Vec::new();
    }
    // the pairs of two families of copies, by the names of the families
    let mut groups: BTreeMap<[String; 2], BTreeSet<[String; 2]>> = BTreeMap::new();
    for (p, _) in parts {
        let Some(others) = touch.get(p) else { continue };
        if artic.contains(p) {
            continue;
        }
        for q in others {
            if artic.contains(q) {
                continue;
            }
            let mut key = [p.clone(), q.clone()];
            key.sort();
            if let (Some(a), Some(b)) = (comp.get(p), comp.get(q)) {
                if a == b {
                    continue;
                }
            }
            let mut family = [family_of(p), family_of(q)];
            family.sort();
            groups.entry(family).or_default().insert(key);
        }
    }
    if groups.len() > LOOSE_ROWS {
        return loose_by_host(groups.into_values().flatten().collect());
    }
    // one part has one seat
    let mut seats: BTreeMap<[String; 2], placed::Seat> = BTreeMap::new();
    for pair in groups.values().filter(|pairs| pairs.len() == 1).flatten() {
        let Some(seat) = placed(&pair[0], &pair[1]) else { continue };
        match seats.iter().find(|(_, s)| s.guest == seat.guest).map(|(k, s)| (k.clone(), s.rank)) {
            Some((_, rank)) if rank <= seat.rank => continue,
            Some((old, _)) => drop(seats.remove(&old)),
            None => {}
        }
        seats.insert(pair.clone(), seat);
    }
    let row = |(family, pairs): ([String; 2], BTreeSet<[String; 2]>)| {
        let first = pairs.first().expect("a group has a pair").clone();
        let [p, q] = &first;
        if let Some(seat) = seats.remove(&first) {
            return Advisory { code: "I-HAND-PLACED".into(), msg: seat.msg, parts: first.to_vec() };
        }
        let rest: BTreeSet<&String> = pairs.iter().flatten().filter(|n| *n != p && *n != q).collect();
        let more = match pairs.len() {
            1 => String::new(),
            n => format!(" ({n} pairs of the copies of '{}' and '{}', and this is the first)", family[0], family[1]),
        };
        Advisory {
            code: "I-LOOSE".into(),
            msg: format!(
                "'{p}' and '{q}' touch but share no attach/joint{more} — they read as one \
                 piece yet aren't bound; `attach` one to the other if it should ride it"
            ),
            parts: [p, q].into_iter().chain(rest).cloned().collect(),
        }
    };
    groups.into_iter().map(row).collect()
}

/// The name of a part without the numbers of its copies: `field__3__1__strip` is one of the family
/// `field__strip`. The twin is `render.py::_family_of`.
fn family_of(part: &str) -> String {
    let named: Vec<&str> =
        part.split("__").filter(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit())).collect();
    named.join("__")
}

// ----------------------------------------------------------------- I-SEAM --
//
// `I-SEAM` reads WORLD BOUNDING BOXES and the attach relation set alone. It is
// therefore triangulation-invariant by construction, and it is not a UV or a
// material rule despite where it sits in the reference's tier table.
//
// The four fractions below are the reference's, corpus-calibrated over 120
// assets; `realize.py::seam_advisories` argues each one. They decide the
// verdict, so they are copied, not re-tuned.

/// The upper end of the hand-alignment band, as a fraction of the face scale.
const SEAM_BAND_FRAC: f64 = 0.065;
/// The overlap each perpendicular axis needs for the pair to read face-over-face.
const SEAM_MIN_OVERLAP_FRAC: f64 = 0.35;
/// The lower end of the band — below it the parts are effectively touching.
const SEAM_MIN_GAP_FRAC: f64 = 0.005;
/// Two footprints within this ratio on BOTH perpendicular axes are comparable,
/// which reads as coincidental adjacency rather than a detail on a host.
const SEAM_ASYM_FRAC: f64 = 0.7;

/// `I-SEAM` — a STATIC part hovering a hand-alignment gap off another's face,
/// aligned like a seat but with no attach or joint between them
/// (`realize.py::seam_advisories`). The signature of a typed `move` that did not
/// quite land flush.
///
/// `related` is the attach-edge pair set, and an articulated part is excluded by
/// the caller, exactly as `render.py::geo_review` excludes it.
fn seam_advisories(
    parts: &[(String, Mesh)],
    boxes: &[(Vec3, Vec3)],
    artic: &HashSet<String>,
    related: &HashSet<[String; 2]>,
) -> Vec<Advisory> {
    let live: Vec<usize> = (0..parts.len())
        .filter(|&i| !artic.contains(&parts[i].0))
        .collect();
    let mut out = Vec::new();
    for (ii, &i) in live.iter().enumerate() {
        for &k in &live[ii + 1..] {
            let (a, b) = (&parts[i].0, &parts[k].0);
            let mut pair = [a.clone(), b.clone()];
            pair.sort();
            if related.contains(&pair) {
                continue;
            }
            // Two copies of ONE instanced array (they share the root before
            // `__`) — an internal seam there is the design's own.
            if let (Some(ra), Some(rb)) = (a.split_once("__"), b.split_once("__")) {
                if ra.0 == rb.0 {
                    continue;
                }
            }
            let (amn, amx) = boxes[i];
            let (bmn, bmx) = boxes[k];
            let mut gaps = [0.0f64; 3];
            for d in 0..3 {
                gaps[d] = (bmn[d] - amx[d]).max(amn[d] - bmx[d]).max(0.0);
            }
            let sep: Vec<usize> = (0..3).filter(|&d| gaps[d] > 1e-6).collect();
            if sep.len() != 1 {
                continue; // overlapping, touching, or a corner/edge near-miss
            }
            let s = sep[0];
            let other: Vec<usize> = (0..3).filter(|&d| d != s).collect();
            let ea = [amx[0] - amn[0], amx[1] - amn[1], amx[2] - amn[2]];
            let eb = [bmx[0] - bmn[0], bmx[1] - bmn[1], bmx[2] - bmn[2]];
            let face_scale = ea[other[0]]
                .min(eb[other[0]])
                .min(ea[other[1]].min(eb[other[1]]));
            if face_scale < 1e-6 {
                continue;
            }
            let lo = 1e-6f64.max(SEAM_MIN_GAP_FRAC * face_scale);
            if !(lo <= gaps[s] && gaps[s] <= SEAM_BAND_FRAC * face_scale) {
                continue; // touching, or an intentional standoff
            }
            let thin = other.iter().any(|&x| {
                let ov = (amx[x].min(bmx[x]) - amn[x].max(bmn[x])).max(0.0);
                ov < SEAM_MIN_OVERLAP_FRAC * ea[x].min(eb[x])
            });
            if thin {
                continue; // not a real face-over-face seat
            }
            let comparable = other
                .iter()
                .all(|&x| ea[x].min(eb[x]) >= SEAM_ASYM_FRAC * ea[x].max(eb[x]));
            if comparable {
                continue;
            }
            // The DETAIL is the part with the smaller seat footprint.
            let (detail, host) = if ea[other[0]] * ea[other[1]] <= eb[other[0]] * eb[other[1]] {
                (a, b)
            } else {
                (b, a)
            };
            out.push(Advisory {
                code: "I-SEAM".into(),
                parts: pair.to_vec(),
                msg: format!(
                    "part '{detail}' sits {:.4} apart from '{host}' with aligned, \
                     overlapping faces but no attach/joint between them — a hand-placed \
                     seat that didn't quite land flush. Seat it with a relation instead: \
                     `attach {detail} to:(planar on {host} normal:… @ (u,v))` closes the \
                     gap exactly and tracks '{host}' if it moves or resizes; a raw `move` \
                     leaves this gap and drifts when a build param moves it. (geo-review \
                     intensive heuristic; suppress with `# aitna-ignore: I-SEAM`.)",
                    gaps[s]
                ),
            });
        }
    }
    out
}

// --------------------------------------------------------------- I-HIDDEN --

/// `I-HIDDEN` — an emitted part every vertex of which lies inside another solid
/// (`realize.py::hidden_advisories`): invisible, wasted geometry.
///
/// The reference's two steps: a bounding-box containment pre-filter, then a
/// containment test on every vertex.
///
/// EVERY VERTEX STRICTLY IN. A vertex exactly ON the host's surface is a shared
/// face, not a burial, so [`classify`] must answer [`Side::In`] and `Side::On`
/// does not admit. The parity walk alone answers such a vertex by which way the
/// shared sheet faces — measured on `boom_crane`, whose telescoping sections
/// all start at `x = 0.0`, the minimum-`x` face of the section they nest in.
/// The reference counted them hidden AND fired `W-ZFIGHT` on the same pair,
/// which is a contradiction: a part cannot be both invisible and shimmering.
/// See DECISIONS.md, "`I-HIDDEN` reads the OPEN interior".
///
/// `buried` holds the parts that have a row of `W-BURIED`: one fact gives one row. A part inside
/// glass is in sight.
fn hidden_advisories(
    ir: &AssetIR,
    parts: &[(String, Mesh)],
    solids: &[Arc<Solid>],
    boxes: &[(Vec3, Vec3)],
    buried: &HashSet<String>,
) -> Vec<Advisory> {
    (0..parts.len())
        .filter(|&x| !buried.contains(&parts[x].0))
        .filter_map(|x| Some((&parts[x].0, &parts[hidden_in(parts, solids, boxes, x)?].0)))
        .filter(|(_, host)| !see_through(ir, host))
        .map(|(part, host)| Advisory {
            code: "I-HIDDEN".into(),
            parts: vec![part.clone()],
            msg: format!(
                "part '{part}' is fully enclosed inside '{host}' — invisible, wasted \
                 geometry. Remove it or fold it in with a boolean."
            ),
        })
        .collect()
}

/// The first other part that has each vertex of the part `x` strictly inside it.
fn hidden_in(parts: &[(String, Mesh)], solids: &[Arc<Solid>], boxes: &[(Vec3, Vec3)], x: usize) -> Option<usize> {
    let (xmn, xmx) = boxes[x];
    (0..parts.len()).filter(|&y| y != x).find(|&y| {
        let (ymn, ymx) = boxes[y];
        let (sy, pos) = (&solids[y], &parts[x].1.pos);
        (0..3).all(|d| ymn[d] <= xmn[d] && ymx[d] >= xmx[d])
            && pos.iter().all(|&v| classify(sy, v) == Side::In)
            // vertices in two arms of one part leave the middle in the air (AF-429)
            && !matches!((&solids[x].bvh, &sy.bvh), (Some(a), Some(b)) if a.overlaps(&solids[x], b, sy))
            // a ray that clips a thin wall reads a part in the air as inside
            && pos.first().is_none_or(|&v| clash::winds(sy, v))
    })
}

// -------------------------------------------------------------- W-OVERLAP --
//
// `W-OVERLAP` (`render.py::overlap_pairs` + `_overlap_depth`) names the part
// pairs whose VOLUMES interpenetrate at the rest pose, each with the DEPTH of
// the interpenetration. Flush contact is depth 0 and is not a finding: an attach
// seat and a sliding running fit are correct authored relations.
//
//   1. RELATION. The rule asks UNRELATED pairs only — neither part articulated,
//      and the two in no common attach component. That is [`loose_advisories`]'
//      own exemption set, off the one map [`logical_relations`] builds. The seat
//      law PRESCRIBES cross-part penetration on a related pair (opsem §5), so a
//      related pair's contact discipline belongs to the seating law, not here.
//      See DECISIONS, "`W-OVERLAP` asks UNRELATED pairs only".
//   2. CANDIDATE FILTER, TWO CLAUSES, unchanged. A pair is a candidate when the
//      two world surfaces INTERSECT ([`Bvh::overlap_bands`], whose band the
//      depth then reads), or when any ISLAND of one part lies INSIDE the other's
//      solid ([`islands_inside`]). The filter is a COST gate, not a verdict: a
//      pair it admits still measures 0 and stays silent.
//   3. DEPTH — the exact order-free measure [`overlap_depth`] below.
//   4. THRESHOLD — the pair fires when the depth passes
//      `eps = max(1e-6, 5e-4 · min(local diagonal))`.
//
// THE VERDICT KEEPS ITS THRESHOLD, AND THAT IS THE PORTER-FACING LAW. A review
// verdict that turns on a knife-edge geometric predicate cannot be reproduced by
// a second kernel, however exact both kernels are. Exactness is a property of a
// predicate over ONE set of coordinates, and the two kernels hold two solids a
// few ULP apart — `mesh_equiv` grades them against an ε envelope, and the
// reference then rounds to f32 through `mathutils`. `depth > eps` is not a
// tolerance covering for a weak predicate. It is the term that makes the verdict
// CONTINUOUS in the geometry, and continuity is what makes a verdict portable.
// RESEARCH, "An EXACT interior predicate cannot converge across two kernels",
// carries the measurement that established it: the bare predicate took the
// animation rung from 19 FAIL to 34 FAIL.
//
// ---------------------------------------------------------------------------
// THE MEASURE, EXACTLY
// ---------------------------------------------------------------------------
//
// ```text
// depth(A, B) = max( pen(A, B), pen(B, A) )
//
// pen(X, Y)   = max over c ∈ C(X, Y) of  d(c, ∂Y) · [ c ∈ int Y ]
//
// C(X, Y)     = V(X)  ∪  M(X, Y)
// ```
//
// * `V(X)` is the VERTEX SET of `X`.
// * `M(X, Y)` is the MIDPOINT SET: for each edge `e = (p, q)` of `X` in the
//   contact band, the breakpoints `0 = t₀ < t₁ < … < t_k = 1` are the segment's
//   proper crossings of `Y`'s triangles ([`seg_crosses_tri`], four `orient3d`
//   signs), and `M` takes the midpoint of each `[tᵢ, tᵢ₊₁]`.
// * `d(c, ∂Y)` is the Euclidean distance to `Y`'s surface ([`Bvh::depth_beyond`]),
//   and `[ c ∈ int Y ]` is `Y`'s own BOX and then the exact STRICT interior
//   test [`classify`]. The box is part of the predicate — see [`overlap_depth`].
//
// The four properties the measure is built for, each with its witness:
//
// 1. ORDER-FREE. `C` is a function of the vertex and triangle SETS of the two
//    meshes: every vertex is read, and a midpoint is named by the geometry of
//    its own edge. There is no probe PLACEMENT for two kernels to disagree
//    about — the class of divergence RESEARCH names "Every surviving
//    `W-OVERLAP` row is ONE class" (43 rows) had no other mechanism.
// 2. CONTINUOUS. `d(·, ∂Y)` is 1-Lipschitz, and the interior indicator does not
//    make it jump: a candidate crossing the boundary carries `d → 0` as it goes.
//    An f32-against-f64 difference of `2⁻²³ · scale` therefore moves the depth
//    by about the same, which vanishes against `eps`. `banked_racetrack`'s 14
//    flush `post`+`end_cap` pairs are the witness: the reference measured
//    `1.19e-07`, exactly the f32 mantissa step, and both kernels must stay
//    sub-`eps` and silent.
// 3. ZERO ON CONTACT. Two solids that share a face have no common interior: no
//    vertex of either is strictly inside the other, and a coplanar edge properly
//    crosses no triangle, so `C` holds no interior point and the maximum is
//    EXACTLY 0. The docstring's own law — "flush contact is depth 0" — is now a
//    theorem rather than a hope. 260 corpus pairs measured exactly 0 on both
//    kernels under the withdrawn predicate; they stay silent here.
// 4. COMPLETE. A bar piercing a plate with NO vertex of either inside the other
//    is the vertex-only measure's blind spot. `M` closes it: the bar's side
//    edges cross the plate's faces, and the midpoint of the inside interval sits
//    half the plate's thickness from `∂plate`. `a_bar_through_a_plate_measures_
//    its_half_thickness` pins the number.
//
// WHY THE MIDPOINT AND NOT THE INTERVAL'S TRUE MAXIMIZER. Along an inside
// interval `d(·, ∂Y)` is the lower envelope of one convex function per triangle
// of `Y`, so its maximizer sits at a breakpoint of that envelope. Enumerating
// those breakpoints exactly costs a per-triangle-PAIR solve — `O(|Y|²)` per edge
// — and `W-CLASH` inherits the measure once per swept sample. The midpoint is
// the interval's own canonical point: it is exact, order-free, and it reads the
// same interior distance the maximizer would to within the interval's own
// curvature. The two agree on the case the term exists for — a bar through a
// plate, where the deepest point of a straight chord IS its midpoint.
//
// WHERE THE PORT MEASURES. The reference measures in the other part's LOCAL
// frame, mapping each candidate by `rel = W_b⁻¹ · W_a`. This port holds every
// part in WORLD space already, so it measures there. A distance is invariant
// under a rigid map, so the two answers agree wherever the rest world matrix is
// rigid.
//
// WHAT STILL CANNOT AGREE TO THE LAST DIGIT. The reference's edge set comes from
// Blender's `loop_triangles` and this port's from its own realizer, so the two
// hold different diagonals across a planar quad and `M` differs by those
// midpoints. The difference reaches the VERDICT only where every candidate is
// shallow, which is exactly where `eps` absorbs it. The depth NUMBER stays
// evidence, reported in [`Review::overlap_pairs`] for the differential to log
// rather than to grade.

/// The depth floor and the scale of the reference's `eps`.
const OVERLAP_EPS_FLOOR: f64 = 1e-6;
const OVERLAP_EPS_REL: f64 = 5e-4;

/// The point `p + t · (q − p)`.
fn along(p: Vec3, q: Vec3, t: f64) -> Vec3 {
    [
        p[0] + (q[0] - p[0]) * t,
        p[1] + (q[1] - p[1]) * t,
        p[2] + (q[2] - p[2]) * t,
    ]
}

/// Where the segment `(p, q)` meets the PLANE of `t`, as a fraction of the
/// segment. The caller has already decided EXACTLY that the crossing is proper
/// ([`seg_crosses_tri`]), so this only has to place it: a plain `f64` plane
/// evaluation, never the [`orient3d`] returns, whose magnitude is the raw
/// determinant on the filtered path and `±1` on the exact one.
fn plane_param(p: Vec3, q: Vec3, t: [Vec3; 3]) -> Option<f64> {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let dp = dot(n, sub(p, t[0]));
    let dq = dot(n, sub(q, t[0]));
    let den = dp - dq;
    if den == 0.0 || !den.is_finite() {
        return None;
    }
    let u = dp / den;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    Some(u)
}

/// `pen(X, Y)` of the section note: how deep `x` reaches into `y`.
///
/// `band` names the triangles of `x` that meet `y` — every edge that properly
/// crosses `∂y` belongs to one of them, because the triangles carrying that edge
/// meet the triangle it crosses. So the midpoint term reads the CONTACT BAND
/// alone and not the whole surface, and the maximum is the same.
///
/// THE SEARCH IS BEST-FIRST, and it does not move the number. Both terms take a
/// MAXIMUM over candidates whose distance to `∂y` is cheap and whose interior
/// test [`classify`] is not. Reading the candidates in DESCENDING distance ends
/// each term at its first strictly interior candidate and skips every candidate
/// that could not beat the best so far. An edge is ranked by its midpoint
/// distance plus its half-length, which bounds every point of it because
/// `d(·, ∂y)` is 1-Lipschitz along the edge. The maximum is the same whatever
/// order the candidates are read in; only the cost changes, and the reference
/// does not finish `solar_concentrator` without it.
///
/// `floor` is a depth that the caller already has: the answer is
/// `max(floor, pen(x, y))`. A candidate deeper than `floor` lies at least
/// `floor` inside each face of `y`'s box, so a caller with a threshold skips the
/// shallow candidates before it measures them. `0.0` asks for `pen` itself.
///
/// `skip` leaves a candidate out of `C(X, Y)`. It runs only on a candidate that
/// is strictly inside and deeper than every earlier one. `W-CLASH` uses it to
/// confirm the parity answer.
// four calls, and the browser build pays for each copy
#[inline(never)]
fn overlap_depth(
    x: &Island,
    y: &Island,
    band: &HashSet<usize>,
    floor: f64,
    skip: &dyn Fn(Vec3) -> bool,
) -> f64 {
    let Some(ybvh) = &y.bvh else { return floor };
    let mut worst = floor;
    // THE BOX TEST IS PART OF THE PREDICATE, not an optimization. The interior
    // of `y` sits inside `y`'s own box, so a candidate outside that box is
    // outside `y` whatever a parity walk says — and a walk cast from a point on
    // a degenerate incidence answers arbitrarily. Measured on the former `sensor_tower`,
    // whose `prism(8, 0.28, …)` shaft runs its vertical edges exactly along the
    // inner wall of its `annulus(0.28, 0.55)` ring: the reference called a
    // point 1.62 BELOW the ring inside it and reported a depth larger than the
    // whole ring. This port's own exact walk lost the same way on
    // `beam_scanner`.
    //
    // `d` is the candidate's distance to `∂y`. A point that is clearly off the
    // surface needs the parity walk alone: a point that [`on_surface`] calls ON
    // has a computed distance of a few ULP, so the exact test runs only there.
    let near = 1e-12
        * (0..3).fold(1.0f64, |m, d| m.max(libm::fabs(y.lo[d])).max(libm::fabs(y.hi[d])));
    let strict = |p: Vec3, d: f64| {
        (0..3).all(|k| p[k] >= y.lo[k] && p[k] <= y.hi[k])
            && if d > near { inside(y, p) } else { classify(y, p) == Side::In }
    };
    // Term 1 — the vertices of `x` strictly inside `y`.
    let mut ranked: Vec<(f64, Vec3)> = Vec::new();
    for &v in &x.verts {
        if (0..3).any(|d| v[d] < y.lo[d] + floor || v[d] > y.hi[d] - floor) {
            continue;
        }
        if let Some(d) = ybvh.depth_beyond(y, v, floor) {
            ranked.push((d, v));
        }
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    for &(d, v) in &ranked {
        if d <= worst {
            break;
        }
        if strict(v, d) && !skip(v) {
            worst = d;
            break;
        }
    }
    // Term 2 — the interior sub-segments of `x`'s edges in the contact band.
    let mut edges: HashSet<[usize; 2]> = HashSet::new();
    for &t in band {
        let tri = x.tris[t];
        for (a, b) in [(0usize, 1usize), (1, 2), (2, 0)] {
            let (u, w) = (tri[a], tri[b]);
            edges.insert(if u < w { [u, w] } else { [w, u] });
        }
    }
    let mut bounded: Vec<(f64, Vec3, Vec3)> = Vec::new();
    for e in &edges {
        let (p, q) = (x.verts[e[0]], x.verts[e[1]]);
        let half = 0.5 * dist(p, q);
        let mid = along(p, q, 0.5);
        // An edge whose bound is not over `worst` is never read.
        if let Some(d) = ybvh.depth_beyond(y, mid, worst - half) {
            bounded.push((d + half, p, q));
        }
    }
    bounded.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut hits: Vec<usize> = Vec::new();
    let mut cuts: Vec<f64> = Vec::new();
    let mut here: Vec<(f64, Vec3)> = Vec::new();
    for &(bound, p, q) in &bounded {
        if bound <= worst {
            break;
        }
        hits.clear();
        ybvh.segment_tris(p, q, &mut hits);
        cuts.clear();
        cuts.push(0.0);
        cuts.push(1.0);
        for &ti in &hits {
            let tri = tri_of(y, ti);
            if seg_crosses_tri(p, q, tri) {
                if let Some(u) = plane_param(p, q, tri) {
                    cuts.push(u);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        here.clear();
        for w in cuts.windows(2) {
            let c = along(p, q, 0.5 * (w[0] + w[1]));
            if let Some(d) = ybvh.depth_beyond(y, c, worst) {
                here.push((d, c));
            }
        }
        here.sort_by(|a, b| b.0.total_cmp(&a.0));
        for &(d, c) in &here {
            if d <= worst {
                break;
            }
            if strict(c, d) && !skip(c) {
                worst = d;
                break;
            }
        }
    }
    worst
}

/// The vertices of each ISLAND of a part, the witnesses clause 2 of the
/// candidate filter tests.
///
/// THE CLAUSE SCANS AN ISLAND, IT DOES NOT TRUST ITS FIRST VERTEX. "No
/// crossing, therefore every island is wholly in or wholly out" holds only
/// where the two surfaces are DISJOINT, and the pairs this clause exists to
/// catch are the opposite case — two solids that share faces and differ in the
/// volume between them. A vertex ON the other's surface has no defined parity.
/// Measured in the reference on `softened_console` (`console` is
/// `cabinet |> bevel(...)`, five faces coincident): the deciding vertex of
/// `cabinet` is index 6 of 8. The reference scans the same way
/// (`render.py::overlap_pairs`, `islands_inside`).
///
/// Does any of the islands `pieces` reach inside `solid`? Stops at the first vertex
/// the parity walk calls inside. A vertex outside `solid`'s box cannot be
/// inside it, so the box test carries most of the cost.
///
/// THIS ADMISSION READS THE PARITY WALK ALONE, and it is a COST GATE rather
/// than a verdict. A parity the boundary makes arbitrary can only admit a pair
/// [`overlap_depth`] then measures at ~0, which `eps` refuses. The verdict's
/// own boundary law is exact and lives in that measure.
#[inline(never)]
fn islands_inside(pieces: &[Island], solid: &Island) -> bool {
    pieces.iter().flat_map(|p| &p.verts).any(|&v| {
        (0..3).all(|d| v[d] >= solid.lo[d] && v[d] <= solid.hi[d]) && inside(solid, v)
    })
}

/// Do the two parts' world boxes meet? The guard on clause 2, so a containment
/// test costs a parity ray only where the boxes already overlap.
fn boxes_meet(a: &Island, b: &Island) -> bool {
    (0..3).all(|d| a.lo[d] <= b.hi[d] && b.lo[d] <= a.hi[d])
}

/// The reference's `overlap_pairs`: `(a, b, depth)` per interpenetrating pair,
/// in the enumeration order of `parts`.
///
/// UNRELATED PAIRS ONLY. `artic` and `comp` are [`loose_advisories`]' own
/// exemption set: a part named by a joint is exempt, and so is a pair in one
/// attach component. See the section note and DECISIONS, "`W-OVERLAP` asks
/// UNRELATED pairs only".
///
/// THE CANDIDATE FILTER HAS TWO CLAUSES, and it gates COST, not the verdict.
/// Clause 1 is the surface crossing, whose CONTACT BAND
/// ([`Bvh::overlap_bands`]) the depth then reads for its midpoint term. Clause 2
/// is CONTAINMENT: a part wholly inside another crosses no surface, so clause 1
/// alone refuses a pair whose depth the measure itself reports
/// (`softened_console`: no crossing, depth 0.0278, eps 0.0008). Clause 2 scans
/// each ISLAND's vertices of each part against the other's solid
/// ([`islands_inside`], and see it for why one vertex does not decide an
/// island), and it is symmetric — either part may be the contained one. An
/// admitted pair still runs [`overlap_depth`], so flush-fit containment measures
/// exactly 0 and stays silent. See DECISIONS.md, "The `W-OVERLAP` candidate
/// filter has two clauses".
fn overlap_pairs(
    known: &Shapes,
    parts: &[(String, Mesh)],
    solids: &[Arc<Solid>],
    diags: &[f64],
    artic: &HashSet<String>,
    comp: &HashMap<String, usize>,
) -> Vec<(String, String, f64)> {
    let n = parts.len();
    let live: Vec<usize> = (0..n).filter(|&i| !parts[i].1.pos.is_empty()).collect();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (ii, &i) in live.iter().enumerate() {
        for &k in &live[ii + 1..] {
            let (a, b) = (&parts[i].0, &parts[k].0);
            let related = matches!((comp.get(a), comp.get(b)), (Some(x), Some(y)) if x == y);
            if !related && !artic.contains(a) && !artic.contains(b) {
                pairs.push((i, k));
            }
        }
    }
    let depths = shapes::map_on_all_cores(&pairs, |&(i, k)| {
        let (si, sk) = (&solids[i], &solids[k]);
        if !boxes_meet(si, sk) {
            return 0.0;
        }
        let eps = OVERLAP_EPS_FLOOR.max(OVERLAP_EPS_REL * diags[i].min(diags[k]));
        known.measured(Measure::Overlap, si, sk, eps, || overlap(si, sk, eps))
    });
    let deep = pairs.iter().zip(depths).filter(|(_, d)| *d > 0.0);
    deep.map(|((i, k), d)| (parts[*i].0.clone(), parts[*k].0.clone(), d)).collect()
}

/// The depth of one pair of [`overlap_pairs`], and 0 when it is not over `eps`.
fn overlap(si: &Solid, sk: &Solid, eps: f64) -> f64 {
    let (band_i, band_k) = match (&si.bvh, &sk.bvh) {
        (Some(ba), Some(bb)) => ba.overlap_bands(si, bb, sk),
        _ => (HashSet::new(), HashSet::new()),
    };
    // one part can hold the other whole: ask the vertices of each island
    if band_i.is_empty() && !islands_inside(si.pieces(), sk) && !islands_inside(sk.pieces(), si) {
        return 0.0;
    }
    // A ray of the parity walk that clips a thin wall counts one of its two
    // hits, and a point in the air then reads as inside. So a pair that fires
    // is measured again, and each witness needs the winding number too, as in
    // `W-CLASH` (`review/clash.rs`, "Each witness is confirmed").
    let measure = |confirm: bool| {
        overlap_depth(si, sk, &band_i, 0.0, &|c| confirm && !clash::winds(sk, c))
            .max(overlap_depth(sk, si, &band_k, 0.0, &|c| confirm && !clash::winds(si, c)))
    };
    if measure(false) <= eps {
        return 0.0;
    }
    Some(measure(true)).filter(|&depth| depth > eps).unwrap_or(0.0)
}

/// The `not_run` row of `W-OVERLAP` at the `standard` tier, which does not run the
/// rule: the unrelated pairs whose surfaces cross. A pair that crosses nothing is no
/// subject. The reference is `render.py::_unasked_overlap`.
fn unasked_overlap(
    parts: &[(String, Mesh)],
    solids: &[Arc<Solid>],
    diags: &[f64],
    artic: &HashSet<String>,
    comp: &HashMap<String, usize>,
) -> Option<NotRun> {
    let live: Vec<usize> = (0..parts.len())
        .filter(|&i| !parts[i].1.pos.is_empty() && !artic.contains(&parts[i].0))
        .collect();
    let mut pairs: Vec<[String; 2]> = Vec::new();
    for (x, &i) in live.iter().enumerate() {
        for &k in &live[x + 1..] {
            let (a, b) = (&parts[i].0, &parts[k].0);
            if comp.get(a).is_some_and(|c| comp.get(b) == Some(c)) {
                continue;
            }
            let eps = OVERLAP_EPS_FLOOR.max(OVERLAP_EPS_REL * diags[i].min(diags[k]));
            let (s, t) = (&solids[i], &solids[k]);
            let meet = clash::boxes_allow(s.lo, s.hi, t.lo, t.hi, eps)
                && matches!((&s.bvh, &t.bvh), (Some(p), Some(q)) if !p.overlap_bands(s, q, t).0.is_empty());
            if meet {
                pairs.push([a.clone(), b.clone()]);
            }
        }
    }
    let named: Vec<String> = pairs.iter().take(4).map(|[a, b]| format!("'{a}'+'{b}'")).collect();
    (!pairs.is_empty()).then(|| NotRun {
        code: "W-OVERLAP".into(),
        reason: Reason::Tier,
        msg: format!(
            "{} pair(s) of parts meet ({}{}), and this tier does not measure how deep. The \
             `animation` tier does",
            pairs.len(),
            named.join(", "),
            if pairs.len() > 4 { ", …" } else { "" }
        ),
        pairs,
    })
}

/// `W-OVERLAP` — one row for each interpenetrating pair, so that a `# aitna-ignore` on a part
/// hides the rows of that part and no other (DECISIONS). Each row names its depth, because a
/// hair's overshoot on a recess and a part buried in another need different remedies.
fn overlap_advisory((a, b, d): &(String, String, f64)) -> Advisory {
    Advisory {
        code: "W-OVERLAP".into(),
        parts: vec![a.clone(), b.clone()],
        msg: format!(
            "parts '{a}' and '{b}' overlap: their volumes share a depth of ~{d:.4} (flush contact \
             doesn't count); trim with a boolean, bore a real clearance, or re-anchor."
        ),
    }
}

// ------------------------------------------------ W-FINISH-EMPTY / -AMBIGUOUS --
//
// Both codes read the FINISH MANIFEST against the resolved face sets, and the
// reference collects them in `render.py::apply_finishes` rather than in
// `geo_review` — `geo_review` only replays the `FINISH_MISS` list it left
// behind, at EVERY tier. The port runs the same loop here.
//
// Two facts of the reference decide the shape of this function:
//
//   * A finish resolves in the part's OWN frame. `apply_finishes` runs before
//     the rig poses anything, so the selector reads the LOCAL mesh. That is why
//     [`realize_parts`] keeps a local copy for this pass.
//   * The advisory is per FINISH, not per part. `painted` sums over every object
//     the finish owns, and the component count is the MAXIMUM over them.

/// How many CONNECTED components the selected triangles form, the reference's
/// `render.py::_face_components`.
///
/// The reference's adjacency is a SHARED VERTEX of Blender's welded mesh. This
/// realizer emits triangles with no welding guarantee, so the port welds by
/// POSITION first at [`WELD_REL`] of the part's AABB diagonal — the same recipe
/// [`islands_of`] uses — and then joins two selected triangles that share a
/// welded vertex. One coherent face is 1, whatever its triangulation; two
/// disjoint coplanar faces are 2.
fn face_components(mesh: &Mesh, idxs: &[usize]) -> usize {
    if idxs.is_empty() {
        return 0;
    }
    let (lo, hi) = aabb(&mesh.pos);
    let weld = WELD_REL * dist(lo, hi).max(1.0);
    let cell = if weld > 0.0 { weld } else { 1.0 };
    let key = |p: Vec3| {
        [
            (p[0] / cell).floor() as i64,
            (p[1] / cell).floor() as i64,
            (p[2] / cell).floor() as i64,
        ]
    };
    // Weld only the vertices the SELECTION touches — the rest cannot join two
    // selected triangles, and the grid stays small on a big part.
    let mut wanted: Vec<usize> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for &t in idxs {
        for &v in &mesh.tris[t] {
            if seen.insert(v as usize) {
                wanted.push(v as usize);
            }
        }
    }
    let mut uf = UnionFind::new(mesh.pos.len());
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for &i in &wanted {
        let p = mesh.pos[i];
        let k = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(bucket) = grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                        for &j in bucket {
                            if dist(p, mesh.pos[j]) <= weld {
                                uf.union(i, j);
                            }
                        }
                    }
                }
            }
        }
        grid.entry(k).or_default().push(i);
    }
    // Then the reference's rule: two SELECTED faces that share a vertex are one
    // component. `first` is its `vfirst` map, over welded vertex roots.
    let mut tri_uf = UnionFind::new(idxs.len());
    let mut first: HashMap<usize, usize> = HashMap::new();
    for (ti, &t) in idxs.iter().enumerate() {
        for &v in &mesh.tris[t] {
            let r = uf.find(v as usize);
            match first.get(&r) {
                Some(&other) => tri_uf.union(ti, other),
                None => {
                    first.insert(r, ti);
                }
            }
        }
    }
    let roots: HashSet<usize> = (0..idxs.len()).map(|i| tri_uf.find(i)).collect();
    roots.len()
}

/// What the finish pass answers.
struct FinishReview {
    advisories: Vec<Advisory>,
    /// `part -> the resolver's refusal`, for a construct this port declines.
    errors: BTreeMap<String, String>,
    /// `(finish subject, disjoint component count)` per `planar` region finish.
    components: Vec<(String, usize)>,
}

/// `W-FINISH-EMPTY` and `W-FINISH-AMBIGUOUS`
/// (`render.py::apply_finishes`, its side/region arm).
///
/// * `W-FINISH-EMPTY` — a side or region finish that painted NO face on any
///   object it owns. The reference's own hint text branches on the SELECTOR
///   kind, so the port carries the same three branches.
/// * `W-FINISH-AMBIGUOUS` — a `planar` finish that painted, whose selection
///   splits into more than one disjoint face on some object it owns. `planar`
///   names exactly ONE face; a count above one means the normal names a family.
///
/// REFUSAL IS NOT AN EMPTY MATCH. Where [`crate::finish::resolve`] declines a
/// construct the reference paints — a relief-sugar target
/// the wire cannot narrow — the port has NO answer for that finish. It records
/// the refusal in [`Review::finish_errors`] and emits neither code, because a
/// refusal reported as an empty match reads as an authoring defect.
///
/// The returned counts are the per-region component numbers
/// ([`Review::finish_components`]), which the differential grades against the
/// reference's own — the two count over different face units (Blender polygons
/// against welded triangles) and agree only when the weld is right.
fn finish_advisories(
    ir: &AssetIR,
    parts: &[(String, Mesh)],
    locals: &[(usize, Mesh)],
) -> FinishReview {
    if locals.len() != parts.len() {
        return FinishReview { advisories: Vec::new(), errors: BTreeMap::new(), components: Vec::new() };
    }
    let parts: Vec<Finished> = parts
        .iter()
        .zip(locals)
        .map(|((name, _), (at, mesh))| Finished { name, geo: &ir.parts[*at].geo, mesh })
        .collect();
    finish_rows(ir, &parts, false)
}

/// A part in its own frame, as the finish pass reads it.
pub struct Finished<'a> {
    pub name: &'a str,
    pub geo: &'a serde_json::Value,
    pub mesh: &'a Mesh,
}

/// The `W-FINISH-EMPTY` rows of the flat marks of `ir`: an export says that a mark is not in the
/// file (AF-463).
pub fn lost_marks(ir: &AssetIR, parts: &[Finished<'_>]) -> Vec<Advisory> {
    finish_rows(ir, parts, true).advisories
}

fn finish_rows(ir: &AssetIR, parts: &[Finished<'_>], marks_only: bool) -> FinishReview {
    use crate::finish::{export_name, resolve, PartGeo, Selector};

    let mut out = Vec::new();
    let mut errs: BTreeMap<String, String> = BTreeMap::new();
    let mut comps: Vec<(String, usize)> = Vec::new();
    if ir.finishes.is_empty() {
        return FinishReview { advisories: out, errors: errs, components: comps };
    }
    let geos: Vec<PartGeo> = parts.iter().map(|p| PartGeo::new(p.geo)).collect();
    // `owned`: the named object, every namespaced copy under it, or — with no
    // owner named — every part. The reference's `apply_finishes::owned`.
    let index: HashMap<&str, usize> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name, i))
        .collect();
    let owned = |name: Option<&str>| -> Vec<usize> {
        match name {
            None => (0..parts.len()).collect(),
            Some(n) => {
                let n = export_name(n);
                if let Some(&i) = index.get(n.as_str()) {
                    return vec![i];
                }
                let pre = format!("{n}__");
                (0..parts.len())
                    .filter(|&i| parts[i].name.starts_with(&pre))
                    .collect()
            }
        }
    };
    let mut ordered: Vec<&serde_json::Value> = ir.finishes.iter().collect();
    ordered.sort_by_key(|f| f.get("specificity").and_then(|v| v.as_i64()).unwrap_or(0));

    let runs = authored_runs(&ordered);
    let (mut painted, mut ambiguous, mut refused) = (0usize, 0usize, false);
    for (f, (first, run)) in ordered.iter().zip(runs) {
        if first {
            (painted, ambiguous, refused) = (0, 0, false);
        }
        let Some(target) = f.get("target").and_then(|v| v.as_array()) else {
            continue;
        };
        let kind = target.first().and_then(|v| v.as_str()).unwrap_or("");
        if kind != "side" && kind != "region" {
            continue; // all / part / subpart never reach the miss list
        }
        let owner = target.get(1).and_then(|v| v.as_str());
        let targets = owned(owner);
        if targets.is_empty() {
            continue; // the reference prints "no part to finish" and emits nothing
        }
        let sel = target.get(2).cloned().unwrap_or(serde_json::Value::Null);
        let selector = Selector::new(&sel);
        // `sel.get("kind", kind)` — a side names its face group with a bare
        // string, so its selector kind is the target kind itself.
        let subkind = sel
            .as_object()
            .and_then(|o| o.get("kind"))
            .and_then(|v| v.as_str())
            .unwrap_or(kind)
            .to_string();
        let decal = sel.get("decal").filter(|d| !d.is_null());
        if marks_only && decal.is_none() {
            continue;
        }
        let marks = decal.and_then(|d| crate::decal::Decal::read(d, &serde_json::Value::Null));

        for i in targets {
            let mesh = parts[i].mesh;
            let idxs = match resolve(mesh, &geos[i], kind, &selector) {
                Ok(v) => v,
                Err(why) => {
                    errs.entry(parts[i].name.to_string()).or_insert(why);
                    refused = true;
                    continue;
                }
            };
            if idxs.is_empty() {
                continue;
            }
            if decal.is_some() {
                // A layout with no copy paints nothing, and its author said so.
                if marks.as_ref().is_none_or(|d| d.touches(mesh, &idxs)) {
                    painted += idxs.len();
                }
                continue;
            }
            if subkind == "planarplane" {
                ambiguous = ambiguous.max(face_components(mesh, &idxs));
            }
            painted += idxs.len();
        }
        // the last copy of a run speaks for all of them
        let Some(run) = run.filter(|_| !refused) else {
            continue; // `refused`: no answer for this finish — see the doc comment
        };
        // The manifest names its subject by PART ID (`field::0__reflector`); the
        // reference's advisory names the OBJECT (`field__0__reflector`), because
        // `apply_finishes` reads the object it just painted. `export_name` is the
        // same substitution `obj_name` makes for every other code here.
        let mut sub = owner.map(export_name).unwrap_or_default();
        let named: Vec<String> = run.iter().map(|o| export_name(o)).collect();
        if named.len() > 1 {
            // a run of copies has the name of the array and the part, `bank__body`
            sub = without_copy_index(&sel["of"].as_str().map_or_else(|| named[0].clone(), export_name));
        }
        let place = if sub.is_empty() { "any part" } else { sub.as_str() };
        if painted > 0 && subkind == "planarplane" {
            comps.push((sub.clone(), ambiguous));
        }
        if painted > 0 && subkind == "planarplane" && ambiguous > 1 {
            out.push(Advisory {
                code: "W-FINISH-AMBIGUOUS".into(),
                parts: named.clone(),
                msg: format!(
                    "`planar` finish on '{place}' matched {ambiguous} disjoint faces, not \
                     one — the normal names a whole family here; narrow it (`faces from \
                     <operand>` for a boolean-made face, or a more specific selector) so \
                     it targets a single face"
                ),
            });
        }
        if painted == 0 {
            if decal.is_some() {
                out.push(Advisory {
                    code: "W-FINISH-EMPTY".into(),
                    parts: named.clone(),
                    msg: format!(
                        "the mark on '{place}' lies on no face, so it painted nothing — its place \
                         is off the face, or a boolean cut that face away"
                    ),
                });
                continue;
            }
            let hint = match subkind.as_str() {
                "normal" | "planarplane" => {
                    " — a normal that matches no face is usually OFF-AXIS (e.g. (1,1,0) \
                     on a box); use a real face's outward normal"
                }
                "provenance" => {
                    " — the operand contributes no face here (it may be fully carved \
                     away, or isn't part of this solid)"
                }
                _ => "",
            };
            out.push(Advisory {
                code: "W-FINISH-EMPTY".into(),
                parts: named.clone(),
                msg: format!(
                    "finish on the {subkind} region of '{place}' matched no faces, so it \
                     painted nothing{hint}"
                ),
            });
        }
    }
    FinishReview { advisories: out, errors: errs, components: comps }
}

/// The name of a copy without its indices: `bank__0__body` is `bank__body`.
fn without_copy_index(name: &str) -> String {
    let parts: Vec<&str> = name.split("__").collect();
    let last = parts.len() - 1;
    let index = |i: usize| {
        i > 0 && i < last && !parts[i].is_empty() && parts[i].bytes().all(|b| b.is_ascii_digit())
    };
    (0..parts.len()).filter(|&i| !index(i)).map(|i| parts[i]).collect::<Vec<_>>().join("__")
}

/// `render.py::_authored_runs`: `(first, owners)` for each finish. One authored
/// `finish (<selector> on bank.body)` is one finish for each copy, so "it painted nothing" is a
/// verdict on the RUN of them, and not on a copy that has no such face. `owners` is on the last
/// finish of the run. Two neighbours are of one run when they differ in the copy index of the
/// owner only, and no owner comes two times (a second finish on the same faces starts again at
/// the first copy). The copies of a run differ in the direction too, and their selector then
/// names the target of the finish in `of` (AF-235). The material can differ: a `with:` list gives each copy its own entry.
fn authored_runs<'f>(finishes: &[&'f serde_json::Value]) -> Vec<(bool, Option<Vec<&'f str>>)> {
    let owner = |f: &'f serde_json::Value| f["target"][1].as_str();
    let of = |f: &'f serde_json::Value| {
        f["target"][2]["of"].as_str().map(|o| without_copy_index(&crate::finish::export_name(o)))
    };
    let bare = |f: &'f serde_json::Value| {
        let own = crate::finish::export_name(owner(f).filter(|_| f["target"][0] == "region")?);
        let bare = without_copy_index(&own);
        (bare != own && f["target"][2]["kind"] != "provenance").then_some(bare)
    };
    let same = |a: &'f serde_json::Value, b: &'f serde_json::Value| {
        let one = match (of(a), of(b)) {
            (Some(a), Some(b)) => a == b,
            _ => bare(a).is_some_and(|n| Some(n) == bare(b)) && a["target"][2] == b["target"][2],
        };
        one
            && a["uv"] == b["uv"]
            && a["specificity"] == b["specificity"]
    };
    let mut runs: Vec<Vec<&'f serde_json::Value>> = Vec::new();
    for f in finishes {
        match runs.last_mut() {
            Some(run) if same(run[0], f) && run.iter().all(|g| owner(g) != owner(f)) => run.push(f),
            _ => runs.push(vec![f]),
        }
    }
    let of_run = |run: &Vec<&'f serde_json::Value>| {
        let owners: Vec<&str> = run.iter().filter_map(|f| owner(f)).collect();
        let last = run.len() - 1;
        (0..run.len()).map(|j| (j == 0, (j == last).then(|| owners.clone()))).collect::<Vec<_>>()
    };
    runs.iter().flat_map(of_run).collect()
}

// ------------------------------------------------------------- the driver --

/// Run the geometry review over one compiled asset.
///
/// `body` is the entry-point shape's statement list, which the logical relation
/// graph reads for the two AF-2 "rides on" edges the IR does not carry.
///
/// `declines` is what the compile collected on [`crate::seat_declines`] — the
/// evidence `I-SEAT-APPROX` reads. Pass an empty slice for a caller that did not
/// open a collector; the code then stays silent, exactly as the reference stays
/// silent when `E.EVAL_SEAT_DECLINES` is empty.
///
/// `motion` is the source program behind `ir`, which a rule about motion needs.
/// Without it such a rule gives a [`Review::not_run`] row, never a silent pass.
///
/// The advisories come back sorted by `(code, parts)` — a differential compares
/// SETS, and a stable order keeps a diff readable.
pub fn review(
    ir: &AssetIR,
    body: &[Stmt],
    tier: Tier,
    declines: &[SeatDecline],
    motion: Option<&Motion<'_>>,
    opts: Options,
) -> Review {
    review_with(ir, body, tier, declines, motion, opts, &Shapes::default(), None)
}

/// A caller that shows rows before the review is complete ([`review_with`]).
pub type Early<'a> = Option<&'a dyn Fn(Review)>;

/// [`review`], with the shapes that another review of the same program realized.
///
/// Above the `standard` tier, `early` gets the rows of the review that are there: one time
/// before the rules that `animation` adds for the model at rest, and one time before the
/// rules about motion, which take the longest. Its `not_run` has a row for each rule that the
/// review did not get to, with [`Reason::Unfinished`], so it is a true answer if no other one
/// comes. The complete review holds each of its rows and does nothing two times for it.
#[allow(clippy::too_many_arguments)]
pub fn review_with(
    ir: &AssetIR,
    body: &[Stmt],
    tier: Tier,
    declines: &[SeatDecline],
    motion: Option<&Motion<'_>>,
    opts: Options,
    shapes: &Shapes,
    early: Early<'_>,
) -> Review {
    let _t = crate::timings::span(crate::timings::Stage::Review);
    let mut out = Review::default();
    if tier == Tier::Off {
        return out;
    }
    // A side or region finish resolves on the LOCAL mesh, and `W-CLASH` poses it.
    // Keep one only when the manifest carries such a target or a joint can move.
    let want_local = (tier >= Tier::Animation && !ir.joints.is_empty()) || ir.finishes.iter().any(|f| {
        matches!(
            f.get("target")
                .and_then(|t| t.get(0))
                .and_then(|v| v.as_str()),
            Some("side") | Some("region")
        )
    });
    // `I-CARRY` reads a rotor on a hinge chain at ZERO DOF, which is its LOCAL
    // mesh, and `W-SEAT` reads every hinge subject there. Keep one per joint subject.
    let rotor_names: HashSet<String> = ir
        .joints
        .iter()
        .filter_map(|j| j.part.as_deref().map(obj_name))
        .collect();
    let (parts, part_errors, boxes, locals, diags, rotor_locals, self_crossings, wide_cuts, chords) =
        realize_parts(ir, want_local, &rotor_names, shapes, motion.map_or("", |m| m.src));
    out.parts = parts.iter().map(|(n, _)| n.clone()).collect();
    out.part_errors = part_errors;

    let mut advisories = empty_advisories(&parts);
    advisories.extend(drop_advisories(&ir.skips));
    advisories.extend(self_cross_advisories(&self_crossings));
    out.self_crossings = self_crossings;
    let fin = finish_advisories(ir, &parts, &locals);
    advisories.extend(fin.advisories);
    out.finish_errors = fin.errors;
    out.finish_components = fin.components;
    out.masses = masses(ir, &parts);
    out.breaks = crate::pieces::broken(ir, None);

    let solids: Vec<Arc<Solid>> = parts.iter().map(|(_, m)| shapes.solid(m)).collect();
    let contact::Contact { touch, pieces, islands } = contact::measure(&parts, &chords);
    out.islands = islands;
    out.pieces = pieces;
    let (related, artic, comp) = logical_relations(ir, body);
    let floats = float_advisories(ir, &parts, &solids, &boxes, &touch, &related, &artic);
    let buried: HashSet<String> =
        floats.iter().filter(|a| a.code == "W-BURIED").flat_map(|a| a.parts.iter().cloned()).collect();
    advisories.extend(floats);
    // A candidate must be UNPARENTED — the reference's `o.parent is not None`.
    // `render.build` parents a part under a joint empty exactly when the rig
    // owns it, which is `PartNode::owner` naming a joint the IR carries.
    let joint_ids: HashSet<&str> = ir.joints.iter().map(|j| j.id.as_str()).collect();
    let parented: HashSet<String> = ir
        .parts
        .iter()
        .filter(|p| {
            p.owner
                .as_deref()
                .is_some_and(|o| joint_ids.contains(o))
        })
        .map(|p| obj_name(&p.id))
        .collect();
    advisories.extend(carry_advisories(
        ir,
        &parts,
        &boxes,
        &rotor_locals,
        &parented,
        &explicit_hosts(ir, body),
        tier,
    ));
    advisories.extend(seat_advisories(ir, &rotor_locals, tier));
    advisories.extend(zfight_advisories(&parts, &solids, &|a, b, n, area| {
        let part = |i: usize| (parts[i].0.as_str(), &parts[i].1);
        sheet::advice(part(a), part(b), n, area, ir, motion)
    }));
    advisories.extend(seat_approx_advisories(declines));
    advisories.extend(loft_cross_advisories(ir, shapes));
    advisories.extend(rail_scale_advisories(ir));
    advisories.extend(bend::long(ir));
    advisories.extend(wide_cuts);
    let sup = motion.map(|m| crate::suppress::Suppressions::scan(m.src)).unwrap_or_default();
    let settle = |mut out: Review, mut advisories: Vec<Advisory>| {
        advisories.sort_by(|a, b| (&a.code, &a.parts).cmp(&(&b.code, &b.parts)));
        (out.silenced, out.advisories) =
            advisories.into_iter().partition(|a| sup.silences_parts(&a.code, &a.parts));
        out
    };
    let channels = motion
        .filter(|_| tier >= Tier::Animation)
        .map(|m| m.channels(ir));
    let tell = |out: &Review, advisories: &[Advisory], at_rest: &[&str]| {
        let at_rest = [at_rest, &[jump::CODE]].concat();
        let not_run = coverage::unfinished(ir, tier, channels.as_deref(), &at_rest);
        if let (Some(early), false) = (early, not_run.is_empty()) {
            early(settle(Review { not_run, ..out.clone() }, advisories.to_vec()));
        }
    };
    if tier >= Tier::Animation {
        tell(&out, &advisories, &["I-HIDDEN", "I-LOOSE", "I-SEAM", "W-OVERLAP"]);
        let ground = ground_top(&parts).unwrap_or(f64::NEG_INFINITY);
        let body = |name: &str| parts.iter().position(|(n, _)| n == name).map(|i| (parts[i].0.as_str(), &parts[i].1, boxes[i], &*chords[i]));
        let placed = |a: &str, b: &str| placed::advice(body(a)?, body(b)?, ground, ir, motion?);
        advisories.extend(loose_advisories(&parts, &touch, &artic, &comp, &placed));
        advisories.extend(hidden_advisories(ir, &parts, &solids, &boxes, &buried));
        // `I-SEAM`'s relation set is the ATTACH edges only, not the widened
        // `related` above — `render.py::geo_review` builds it from
        // `attach_parent` alone.
        let mut attached: HashSet<[String; 2]> = HashSet::new();
        for p in &ir.parts {
            if let Some(host) = &p.attach_parent {
                let mut pair = [obj_name(&p.id), obj_name(host)];
                pair.sort();
                attached.insert(pair);
            }
        }
        advisories.extend(seam_advisories(&parts, &boxes, &artic, &attached));
        // DEEPEST FIRST, and the sort is stable, so equal depths keep the pair
        // enumeration order — `render.py::geo_review` sorts the same list the
        // same way with Python's own stable sort.
        let mut pairs = overlap_pairs(shapes, &parts, &solids, &diags, &artic, &comp);
        pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
        advisories.extend(pairs.iter().map(overlap_advisory));
        out.overlap_pairs = pairs;
        tell(&out, &advisories, &[]);
    }
    if let (Some(m), Some(ch)) = (motion, &channels) {
        let _t = crate::timings::span_labelled(crate::timings::Stage::Review, || "W-CLASH".into());
        if tier >= Tier::Mechanism {
            out.not_run.extend(clash::open_domains(ir));
            out.not_moved = clash::held(ir);
        }
        match clash::plan(ir, m, ch, opts.clash_samples, tier) {
            Ok(plan) => {
                out.mixed_poses = plan.mixed;
                let ceiling = opts.clash_ceiling.unwrap_or(tier.clash_ceiling());
                let mut swept = clash::sweep(ir, &locals, &plan, tier, ceiling, shapes);
                // `W-LEAN` names the correction, so it goes before a clash of the rest pose.
                let moving: Vec<Clash> = swept.hits.iter().filter(|c| !c.still).cloned().collect();
                let (rows, left) = lean::lean(ir, &locals, Some(&plan), &moving, ceiling);
                let leaning: Vec<Advisory> = rows.iter().map(lean::advisory).collect();
                let told = |c: &Clash| leaning.iter().any(|a| c.parts.iter().all(|p| a.parts.contains(p)));
                swept.hits.retain(|c| !(c.still && told(c)));
                advisories.extend(leaning);
                out.not_run.extend(left);
                advisories.extend(swept.hits.iter().map(|c| clash::advisory(c, tier)));
                let told = swept.hits.iter().map(|c| c.parts.clone()).chain(swept.refused.iter().cloned()).collect();
                if let Some(more) = clash::reach(ir, &locals, &plan, &told, tier, ceiling, shapes) {
                    advisories.extend(clash::reach_advisories(ir, &plan, &more.hits, opts.list_reach));
                    out.not_run.extend(clash::refusal(more.refused, ceiling).map(|n| NotRun { code: "I-REACH".into(), ..n }));
                }
                out.clashes = swept.hits;
                out.overlap_at_rest = swept.excused;
                out.not_run.extend(clash::refusal(swept.refused, ceiling));
                out.not_run.extend(clash::unbuilt(&swept.failed));
            }
            // The reference returns an empty list here, which reads as clean.
            Err(why) => out.not_run.push(NotRun {
                code: "W-CLASH".into(),
                reason: Reason::Error,
                msg: format!("a pose of the sweep does not compile: {why}"),
                pairs: Vec::new(),
            }),
        }
        drop(_t);
        let (rows, not_run) = detach::detach(ir, m, ch, &parts, shapes, &solids, &diags, opts.detach_samples);
        advisories.extend(rows);
        out.not_run.extend(not_run);
    } else {
        out.not_run = coverage::no_source(ir, tier);
    }
    let _jump = crate::timings::span_labelled(crate::timings::Stage::Review, || "W-FRAME-JUMP".into());
    let (rows, not_run) = jump::jump(
        ir,
        motion,
        if tier == Tier::Mechanism { usize::MAX } else { jump::CEILING },
    );
    drop(_jump);
    advisories.extend(rows);
    out.not_run.extend(not_run);
    if tier < Tier::Mechanism && (channels.is_some() || tier == Tier::Standard) {
        out.not_run.extend(clash::unasked(ir, channels.as_deref().unwrap_or_default()));
    }
    if tier == Tier::Standard {
        out.not_run.extend(unasked_overlap(&parts, &solids, &diags, &artic, &comp));
    }

    // Only the last answer: before it, a rule that still runs can give the row of a directive.
    // At other values of the params, or with another option of a pick, a row can be absent that
    // the directive is for.
    if motion.is_some_and(|m| m.params.is_empty() && !crate::picks::has_picks(m.src)) && out.part_errors.is_empty() {
        let rows = advisories
            .iter()
            .flat_map(|a| sup.lines(&a.code, &a.parts).into_iter().map(|l| (a.code.clone(), l)))
            .collect();
        let ran = if tier >= Tier::Animation { &["standard", "animation"][..] } else { &["standard"] };
        let unused = sup.unused(&rows, ran, |c| out.not_run.iter().any(|n| n.code == c));
        advisories.extend(unused.into_iter().map(|(d, msg)| Advisory {
            code: "W-IGNORE".into(),
            parts: Vec::new(),
            msg: format!("line {}: {msg}", d.line),
        }));
    }
    settle(out, advisories)
}

// ------------------------------------------------------------- primitives --

struct UnionFind {
    par: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> UnionFind {
        UnionFind { par: (0..n).collect() }
    }
    fn find(&mut self, mut a: usize) -> usize {
        while self.par[a] != a {
            self.par[a] = self.par[self.par[a]];
            a = self.par[a];
        }
        a
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.par[ra] = rb;
        }
    }
}

/// The unit winding normal of a triangle, or `None` when it has no area. A
/// zero-area triangle carries no normal, so it takes no part in a nearest query
/// — `world_faces` drops it from the plane rules for the same reason.
fn tri_unit_normal(t: [Vec3; 3]) -> Option<Vec3> {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let len = dot(n, n).sqrt();
    if len <= 0.0 {
        return None;
    }
    Some([n[0] / len, n[1] / len, n[2] / len])
}

fn dist(a: Vec3, b: Vec3) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn aabb(pts: &[Vec3]) -> (Vec3, Vec3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pts {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    if pts.is_empty() {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

// ------------------------------------------------------------------- BVH ----

/// A median-split AABB tree over an island's triangles. It is an ACCELERATOR
/// only: every predicate it answers (`overlaps`, `near`) is exact, so the review
/// verdict does not depend on the tree's shape.
struct Bvh {
    nodes: Vec<BvhNode>,
    order: Vec<usize>,
}

struct BvhNode {
    lo: Vec3,
    hi: Vec3,
    /// `(start, count)` into `order`. `count == 0` marks an INNER node, whose
    /// children are `left` and `right`. The right child index is stored rather
    /// than derived: the left SUBTREE is built first, so the right child does
    /// NOT sit at `left + 1`.
    start: usize,
    count: usize,
    left: usize,
    right: usize,
}

const BVH_LEAF: usize = 8;

impl Bvh {
    fn build(verts: &[Vec3], tris: &[[usize; 3]]) -> Option<Bvh> {
        if tris.is_empty() {
            return None;
        }
        let boxes: Vec<(Vec3, Vec3)> = tris
            .iter()
            .map(|t| aabb(&[verts[t[0]], verts[t[1]], verts[t[2]]]))
            .collect();
        let mut order: Vec<usize> = (0..tris.len()).collect();
        let mut nodes: Vec<BvhNode> = Vec::new();
        build_node(&boxes, &mut order, 0, tris.len(), &mut nodes);
        Some(Bvh { nodes, order })
    }

    /// Does the box of any triangle of `self` meet the box `lo..hi`?
    fn meets(&self, mine: &Island, lo: Vec3, hi: Vec3) -> bool {
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if !boxes_touch(n.lo, n.hi, lo, hi, 0.0) {
                continue;
            }
            if n.count == 0 {
                stack.extend([n.left, n.right]);
            } else if self.order[n.start..n.start + n.count].iter().any(|&t| {
                let (a, b) = aabb(&tri_of(mine, t));
                boxes_touch(a, b, lo, hi, 0.0)
            }) {
                return true;
            }
        }
        false
    }

    /// Does any triangle of `self` intersect any triangle of `other`?
    fn overlaps(&self, mine: &Island, other: &Bvh, theirs: &Island) -> bool {
        let mut stack = vec![(0usize, 0usize)];
        while let Some((a, b)) = stack.pop() {
            let (na, nb) = (&self.nodes[a], &other.nodes[b]);
            if !boxes_touch(na.lo, na.hi, nb.lo, nb.hi, 0.0) {
                continue;
            }
            match (na.count > 0, nb.count > 0) {
                (true, true) => {
                    for &ia in &self.order[na.start..na.start + na.count] {
                        let ta = tri_of(mine, ia);
                        for &ib in &other.order[nb.start..nb.start + nb.count] {
                            if tri_tri_intersect(ta, tri_of(theirs, ib)) {
                                return true;
                            }
                        }
                    }
                }
                (true, false) => {
                    stack.push((a, nb.left));
                    stack.push((a, nb.right));
                }
                (false, true) => {
                    stack.push((na.left, b));
                    stack.push((na.right, b));
                }
                (false, false) => {
                    stack.push((na.left, nb.left));
                    stack.push((na.left, nb.right));
                    stack.push((na.right, nb.left));
                    stack.push((na.right, nb.right));
                }
            }
        }
        false
    }

    /// The CONTACT BAND of the two solids: the triangles of `self` that meet a
    /// triangle of `other`, and the triangles of `other` that meet one of
    /// `self`. Same descent as [`Bvh::overlaps`], collecting instead of
    /// stopping.
    ///
    /// [`overlap_depth`] reads the band because every edge that properly
    /// crosses the other surface belongs to a triangle in it: the triangles
    /// carrying that edge meet the triangle it crosses. So the midpoint term
    /// costs the contact region and not the whole surface, and the maximum is
    /// unchanged.
    #[inline(never)]
    fn overlap_bands(
        &self,
        mine: &Island,
        other: &Bvh,
        theirs: &Island,
    ) -> (HashSet<usize>, HashSet<usize>) {
        let (mut ma, mut mb) = (HashSet::new(), HashSet::new());
        let mut stack = vec![(0usize, 0usize)];
        while let Some((a, b)) = stack.pop() {
            let (na, nb) = (&self.nodes[a], &other.nodes[b]);
            if !boxes_touch(na.lo, na.hi, nb.lo, nb.hi, 0.0) {
                continue;
            }
            match (na.count > 0, nb.count > 0) {
                (true, true) => {
                    for &ia in &self.order[na.start..na.start + na.count] {
                        let ta = tri_of(mine, ia);
                        for &ib in &other.order[nb.start..nb.start + nb.count] {
                            if tri_tri_intersect(ta, tri_of(theirs, ib)) {
                                ma.insert(ia);
                                mb.insert(ib);
                            }
                        }
                    }
                }
                (true, false) => {
                    stack.push((a, nb.left));
                    stack.push((a, nb.right));
                }
                (false, true) => {
                    stack.push((na.left, b));
                    stack.push((na.right, b));
                }
                (false, false) => {
                    stack.push((na.left, nb.left));
                    stack.push((na.left, nb.right));
                    stack.push((na.right, nb.left));
                    stack.push((na.right, nb.right));
                }
            }
        }
        (ma, mb)
    }

    /// Every triangle whose box meets the segment's own box — the conservative
    /// PRE-FILTER [`overlap_depth`] hands to the exact [`seg_crosses_tri`]. A
    /// box is a bound on its triangle, so a triangle the segment crosses always
    /// lies in a box the closed test keeps: the test over-visits and never
    /// misses.
    fn segment_tris(&self, p: Vec3, q: Vec3, out: &mut Vec<usize>) {
        let lo = [p[0].min(q[0]), p[1].min(q[1]), p[2].min(q[2])];
        let hi = [p[0].max(q[0]), p[1].max(q[1]), p[2].max(q[2])];
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if !boxes_touch(n.lo, n.hi, lo, hi, 0.0) {
                continue;
            }
            if n.count > 0 {
                out.extend_from_slice(&self.order[n.start..n.start + n.count]);
            } else {
                stack.push(n.left);
                stack.push(n.right);
            }
        }
    }

    /// EVERY crossing of the `+Z` ray from `o`, as a distance ahead of `o`, in
    /// no particular order. The counting law is [`z_cross`]'s.
    ///
    /// The descent keeps a node whose box holds `o` in `x` and in `y` and
    /// reaches at or above `o` in `z`. The box test is CLOSED on every face: a
    /// box is a bound on its triangles, so a triangle the ray crosses always
    /// lies in a box the closed test keeps. The test over-visits and never
    /// misses, and [`z_cross`] decides.
    fn z_crossings(&self, island: &Island, o: Vec3) -> Vec<f64> {
        let mut out = Vec::new();
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if o[0] < n.lo[0]
                || o[0] > n.hi[0]
                || o[1] < n.lo[1]
                || o[1] > n.hi[1]
                || o[2] > n.hi[2]
            {
                continue;
            }
            if n.count > 0 {
                for &t in &self.order[n.start..n.start + n.count] {
                    if let Some(d) = z_cross(o, tri_of(island, t)) {
                        out.push(d);
                    }
                }
            } else {
                stack.push(n.left);
                stack.push(n.right);
            }
        }
        out
    }

    /// The distance from `p` to the island's surface when it is over `lim`, else
    /// `None`: `BVHTree.find_nearest(p)` of the reference, for a caller that has
    /// no use for a distance of `lim` or less. A `lim` under zero asks for every
    /// distance. An island with no triangle answers `None`, and a triangle with
    /// no area carries no surface and is skipped.
    ///
    /// The walk visits the NEARER child first and prunes a node whose box is
    /// farther than the best point so far. It stops at the first point within
    /// `lim`, which is what makes a contact cheap: most candidates of a flush
    /// pair lie on the surface. The answer does not depend on the tree's shape.
    fn depth_beyond(&self, island: &Island, p: Vec3, lim: f64) -> Option<f64> {
        let stop = if lim < 0.0 { f64::NEG_INFINITY } else { lim * lim };
        let mut best = f64::INFINITY;
        let mut stack = vec![(box_dist2(self.nodes[0].lo, self.nodes[0].hi, p), 0usize)];
        while let Some((d, i)) = stack.pop() {
            if d >= best {
                continue;
            }
            let n = &self.nodes[i];
            if n.count > 0 {
                for &t in &self.order[n.start..n.start + n.count] {
                    let tri = tri_of(island, t);
                    let q = sub(nearest_on_triangle(p, tri), p);
                    let d2 = dot(q, q);
                    if d2 < best && tri_unit_normal(tri).is_some() {
                        if d2 <= stop {
                            return None;
                        }
                        best = d2;
                    }
                }
            } else {
                let at = |c: usize| (box_dist2(self.nodes[c].lo, self.nodes[c].hi, p), c);
                let (l, r) = (at(n.left), at(n.right));
                let (near, far) = if l.0 <= r.0 { (l, r) } else { (r, l) };
                stack.push(far);
                stack.push(near);
            }
        }
        best.is_finite().then(|| best.sqrt())
    }

    /// Is `p` within `eps` of the island's surface? (`BVHTree.find_nearest(v,
    /// eps)` answering non-`None`.)
    fn near(&self, island: &Island, p: Vec3, eps: f64) -> bool {
        let lim = eps * eps;
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if box_dist2(n.lo, n.hi, p) > lim {
                continue;
            }
            if n.count > 0 {
                for &t in &self.order[n.start..n.start + n.count] {
                    if point_tri_dist2(p, tri_of(island, t)) <= lim {
                        return true;
                    }
                }
            } else {
                stack.push(n.left);
                stack.push(n.right);
            }
        }
        false
    }
}

fn build_node(
    boxes: &[(Vec3, Vec3)],
    order: &mut Vec<usize>,
    start: usize,
    count: usize,
    nodes: &mut Vec<BvhNode>,
) -> usize {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &t in &order[start..start + count] {
        for d in 0..3 {
            lo[d] = lo[d].min(boxes[t].0[d]);
            hi[d] = hi[d].max(boxes[t].1[d]);
        }
    }
    let me = nodes.len();
    nodes.push(BvhNode { lo, hi, start, count, left: 0, right: 0 });
    if count <= BVH_LEAF {
        return me;
    }
    let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
    let slice = &mut order[start..start + count];
    slice.sort_by(|&a, &b| {
        let ca = boxes[a].0[axis] + boxes[a].1[axis];
        let cb = boxes[b].0[axis] + boxes[b].1[axis];
        ca.total_cmp(&cb)
    });
    let half = count / 2;
    nodes[me].count = 0;
    let left = build_node(boxes, order, start, half, nodes);
    let right = build_node(boxes, order, start + half, count - half, nodes);
    nodes[me].left = left;
    nodes[me].right = right;
    me
}

fn tri_of(island: &Island, t: usize) -> [Vec3; 3] {
    let f = island.tris[t];
    [island.verts[f[0]], island.verts[f[1]], island.verts[f[2]]]
}

fn boxes_touch(alo: Vec3, ahi: Vec3, blo: Vec3, bhi: Vec3, eps: f64) -> bool {
    (0..3).all(|d| alo[d] - eps <= bhi[d] && blo[d] - eps <= ahi[d])
}

// ------------------------------------- the +Z parity ray, exactly ----------
//
// THE TIE-BREAK LAW. THE PORTER READS THIS ONE.
//
// A `+Z` ray cast from a MESH VERTEX is degenerate by construction: it runs
// through the vertices and along the edges of the very surface it measures. An
// inexact ray-triangle test then answers a degenerate incidence twice or not at
// all, and the parity — an ODD/EVEN count — flips. There is no tolerance that
// repairs this: a shared edge is a shared edge at every scale.
//
// The rule here is a SYMBOLIC PERTURBATION (simulation of simplicity), not an
// epsilon. Before it is cast, the ray is displaced in `xy` by the fixed
// infinitesimal
//
//     u = (−η, −η²),   0 < η² ≪ η ≪ every real length in the scene.
//
// `η` is never computed. Every consequence of the displacement is decided
// EXACTLY on the original coordinates, because the sign of an orientation
// determinant at `o + u` is a finite case split on the determinant at `o`:
//
//     w(o + u) = w(o) + (E.x·u.y − E.y·u.x) = w(o) + η·E.y − η²·E.x
//
// so when `w(o) = 0` the sign is `E.y`'s, and `−E.x`'s when `E.y = 0` too. That
// is the classic TOP-LEFT fill rule of a rasterizer, and it is exact.
//
// Three consequences, which together are the law:
//
//   1. A triangle whose `xy` projection has ZERO signed area contributes NO
//      crossing. Its plane contains the `+Z` direction, the perturbed ray
//      misses it, and the parity is carried by its non-degenerate neighbours.
//   2. A crossing on a shared EDGE or at a shared VERTEX is counted by EXACTLY
//      ONE of the triangles that meet there. The rule is antisymmetric in the
//      edge direction — for `E` and `−E` exactly one of them is "left or top" —
//      and two triangles that share an edge traverse it in opposite directions
//      once both projections are read counter-clockwise.
//   3. A SILHOUETTE edge, where one neighbour projects clockwise and the other
//      counter-clockwise, is counted TWICE or not at all. That is correct: the
//      perturbed ray either cuts the fold or misses it, and the parity is
//      unchanged either way.
//
// The predicate that decides 1 and 2 is [`orient2d`], whose SIGN is exact — it
// falls back to an exact expansion when the floating-point determinant is
// smaller than its own error bound. This is what makes the law a law rather
// than a hope. Measured on `cooling_towers`: a lens vertex at
// `y = −1.2989e-17` sits `8.09e-34` (in determinant units) off the housing's
// seam edge, which Möller–Trumbore's barycentric division reports as `u < 0`
// on one neighbour AND `u + v > 1` on the other. Both refused the crossing, the
// count came out even, and a vertex 0.0495 deep inside the housing read as air.
//
// The DISTANCE along the ray is not part of the law. It orders the crossings
// for the [`ZF_RAY_STEP`] merge and nothing else, so it is computed in plain
// floating point — with `orient2d`'s sign-exact determinant as the plane
// normal's `z`, which cannot be zero once rule 1 has passed.

/// The crossing distance of the `+Z` ray from `o` through the triangle, or
/// `None` when the perturbed ray misses it. See the section note for the law.
fn z_cross(o: Vec3, t: [Vec3; 3]) -> Option<f64> {
    // Twice the signed area of the `xy` projection, which is also the `z`
    // component of the triangle's winding normal. Zero means the plane holds
    // the ray — rule 1.
    let nz = orient2d(t[0], t[1], t[2]);
    if nz == 0.0 {
        return None;
    }
    // Read the projection counter-clockwise, so the edge rule reads one way.
    let v = if nz > 0.0 {
        [t[0], t[1], t[2]]
    } else {
        [t[0], t[2], t[1]]
    };
    for i in 0..3 {
        let (a, b) = (v[i], v[(i + 1) % 3]);
        let w = orient2d(a, b, o);
        if w < 0.0 {
            return None;
        }
        if w == 0.0 {
            // On the edge's line. The perturbation keeps a LEFT or TOP edge.
            // `b − a` and `a − b` are exact negatives in floating point, so the
            // two triangles that share this edge answer opposite ways.
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            if !(ey > 0.0 || (ey == 0.0 && ex < 0.0)) {
                return None;
            }
        }
    }
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let n = cross(e1, e2);
    let d = (n[0] * (t[0][0] - o[0]) + n[1] * (t[0][1] - o[1]) + nz * (t[0][2] - o[2])) / nz;
    if d >= 0.0 && d.is_finite() {
        Some(d)
    } else {
        None
    }
}

/// Shewchuk's `orient2d`: `> 0` when `c` lies LEFT of the directed line `a → b`,
/// `< 0` right, and `0` EXACTLY when the three points are collinear.
///
/// The SIGN is exact. The fast path is the plain floating-point determinant,
/// kept only when it is larger than the error bound its own inputs admit;
/// otherwise [`orient2d_exact`] re-evaluates the determinant as an exact
/// expansion of the raw coordinates. The MAGNITUDE is an approximation and the
/// callers here read only the sign — except [`z_cross`], which reads it as the
/// plane normal's `z`, where the relative error is immaterial.
fn orient2d(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let left = (a[0] - c[0]) * (b[1] - c[1]);
    let right = (a[1] - c[1]) * (b[0] - c[0]);
    let det = left - right;
    // The two products must have the SAME sign for cancellation to be possible.
    let sum = if left > 0.0 {
        if right <= 0.0 {
            return det;
        }
        left + right
    } else if left < 0.0 {
        if right >= 0.0 {
            return det;
        }
        -left - right
    } else {
        return det;
    };
    let bound = CCW_ERRBOUND * sum;
    if det >= bound || -det >= bound {
        return det;
    }
    orient2d_exact(a, b, c)
}

/// `(3 + 16ε)·ε` with `ε = 2⁻⁵³` — Shewchuk's `ccwerrboundA`, the largest the
/// floating-point determinant can be while its sign is still in doubt.
const CCW_ERRBOUND: f64 = (3.0 + 16.0 * 1.1102230246251565e-16) * 1.1102230246251565e-16;

/// The determinant of [`orient2d`] evaluated EXACTLY, returned as a float whose
/// sign is the exact sign and whose value is zero only when the exact value is.
///
/// Expanded over the raw coordinates —
/// `aₓb_y − aₓc_y − a_ybₓ + a_ycₓ + bₓc_y − b_ycₓ` — because a difference such
/// as `aₓ − cₓ` is itself rounded, so no amount of care in the products alone
/// recovers the exact sign. Each of the six products is split into an exact
/// pair by [`two_product`], and the twelve parts are summed into a
/// non-overlapping expansion whose LAST component carries the sign.
fn orient2d_exact(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let terms = [
        two_product(a[0], b[1], 1.0),
        two_product(a[0], c[1], -1.0),
        two_product(a[1], b[0], -1.0),
        two_product(a[1], c[0], 1.0),
        two_product(b[0], c[1], 1.0),
        two_product(b[1], c[0], -1.0),
    ];
    let mut e: Vec<f64> = Vec::with_capacity(13);
    for (hi, lo) in terms {
        expansion_add(&mut e, lo);
        expansion_add(&mut e, hi);
    }
    e.last().copied().unwrap_or(0.0)
}

/// `sign · x · y` as an exact pair `(hi, lo)` with `hi + lo == sign·x·y`. The
/// fused multiply-add is what makes the remainder exact.
///
/// A target without a fused instruction (wasm, and x86-64 at its baseline) runs
/// `mul_add` in software, which is slow. The remainder of a product far from
/// the ends of the exponent range is the same float by Dekker's splitting, so
/// that is the usual path, and `mul_add` decides the rest.
fn two_product(x: f64, y: f64, sign: f64) -> (f64, f64) {
    const SPLIT: f64 = 134_217_729.0; // 2²⁷ + 1
    let hi = x * y;
    let safe = |v: f64| (1e-120..1e120).contains(&libm::fabs(v));
    let lo = if safe(x) && safe(y) {
        let (cx, cy) = (SPLIT * x, SPLIT * y);
        let (xh, yh) = (cx - (cx - x), cy - (cy - y));
        let (xl, yl) = (x - xh, y - yh);
        xl * yl - (((hi - xh * yh) - xl * yh) - xh * yl)
    } else {
        x.mul_add(y, -hi)
    };
    (sign * hi, sign * lo)
}

/// Grow a non-overlapping expansion by one float, EXACTLY — Shewchuk's
/// `grow_expansion` with zero elimination. The components stay non-overlapping
/// and increase in magnitude, so the last one carries the sum's sign.
///
/// It writes in place: each step writes at most one component and reads one, so
/// the write never passes the read. The exact predicates call it 48 times for
/// one determinant, and an allocation for each call was a third of the cost of a
/// flush contact.
fn expansion_add(e: &mut Vec<f64>, b: f64) {
    if b == 0.0 {
        return;
    }
    let mut q = b;
    let mut kept = 0;
    for i in 0..e.len() {
        let ei = e[i];
        // `two_sum`: `s + err == q + ei` exactly, for any two floats.
        let s = q + ei;
        let bv = s - q;
        let av = s - bv;
        let err = (q - av) + (ei - bv);
        if err != 0.0 {
            e[kept] = err;
            kept += 1;
        }
        q = s;
    }
    e.truncate(kept);
    if q != 0.0 {
        e.push(q);
    }
}

// ------------------------------------- the boundary, decided exactly -------
//
// THE THREE-VALUED BOUNDARY. THE PORTER READS THIS ONE TOO.
//
// [`inside`] answers a PARITY question, and a parity is two-valued. A point
// that lies exactly ON the surface has no honest parity: the ray starts on the
// sheet it is meant to count. The perturbed ray of the section above gives such
// a point a DEFINITE answer, but the answer depends on which side of the solid
// the sheet faces — a point on a box's minimum-`x` face reads OUT and one on
// its top face reads IN. That is not a contract a consumer can rely on.
//
// So the boundary is classified rather than counted. [`classify`] answers
// [`Side::In`], [`Side::On`] or [`Side::Out`], and `On` is decided FIRST and
// EXACTLY, before any parity is read:
//
//     p is ON the solid  ⟺  some triangle of the solid CARRIES p,
//     and a triangle (a, b, c) carries p  ⟺
//         orient3d(a, b, c, p) = 0                        (p is in its plane)
//       ∧ p projects inside the triangle's edges          (p is in its span)
//
// Both tests are EXACT over the RAW coordinates, on the same Shewchuk
// expansion machinery [`orient2d_exact`] uses: [`orient3d`] filters the
// floating-point determinant against its own error bound and falls back to
// [`orient3d_exact`], and the edge test is three [`orient2d`] signs in the
// projection the triangle has area in. Zero is a legal answer to the edge test
// — a point on an edge or at a vertex is on the triangle — so a degenerate
// incidence is decided rather than lost.
//
// PER-CONSUMER LAW. `Side` is a classification, not a policy: each consumer
// says what it does with `On`.
//
//   * `I-HIDDEN` requires every vertex STRICTLY `In`. A vertex on the host's
//     surface is a shared face, not a burial. See [`hidden_advisories`] and
//     DECISIONS, "`I-HIDDEN` reads the OPEN interior".
//   * `W-OVERLAP`'s containment clause ([`islands_inside`]) reads the parity
//     walk alone. Its boundary law is a SEPARATE question — see that function.
//   * `W-ZFIGHT` and `I-CARRY` never put an origin on a surface (the first
//     offsets its probe by [`ZF_PROBE`], the second asks about cell centres),
//     so they read [`inside`] unchanged.

/// Which side of a solid's boundary a point lies on. See the section note.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    In,
    On,
    Out,
}

/// The three-valued boundary classification. `On` is decided first and exactly,
/// so `In` means STRICTLY inside and `Out` STRICTLY outside.
///
/// A caller that wants `In` ALONE may ask [`inside`] first and [`on_surface`]
/// only of a point the walk calls inside: a strictly interior point always has
/// odd parity, so an even parity ends the question with no exact work. The
/// reference takes that order in `realize.py::_all_inside`, where the vertex
/// loop is the bake's cost. The verdict is the same.
fn classify(solid: &Island, p: Vec3) -> Side {
    if on_surface(solid, p) {
        Side::On
    } else if inside(solid, p) {
        Side::In
    } else {
        Side::Out
    }
}

/// Does any triangle of the solid CARRY `p`? The BVH descent keeps a node whose
/// CLOSED box holds `p` in all three axes. A box is a bound on its triangles
/// built from their own coordinates, so a triangle that carries `p` always lies
/// in a box the closed test keeps: the test over-visits and never misses.
fn on_surface(solid: &Island, p: Vec3) -> bool {
    let Some(bvh) = &solid.bvh else { return false };
    let mut stack = vec![0usize];
    while let Some(i) = stack.pop() {
        let n = &bvh.nodes[i];
        if (0..3).any(|d| p[d] < n.lo[d] || p[d] > n.hi[d]) {
            continue;
        }
        if n.count > 0 {
            for &t in &bvh.order[n.start..n.start + n.count] {
                if tri_carries(tri_of(solid, t), p) {
                    return true;
                }
            }
        } else {
            stack.push(n.left);
            stack.push(n.right);
        }
    }
    false
}

/// Does the triangle carry `p`? Exactly: `p` lies in its plane by [`orient3d`],
/// and inside its edges by three [`orient2d`] signs in a projection the
/// triangle has area in. A triangle with NO area carries no surface and is
/// skipped, the same rule [`Bvh::depth_beyond`] applies.
fn tri_carries(t: [Vec3; 3], p: Vec3) -> bool {
    if orient3d(t[0], t[1], t[2], p) != 0.0 {
        return false;
    }
    // The projection to read the edges in. A triangle with area has a non-zero
    // signed area in at least one of the three axis pairs, and the choice is
    // made on the EXACT sign, so it does not depend on the rounding.
    for (i, j) in [(0usize, 1usize), (1, 2), (2, 0)] {
        let (a, b, c) = (proj(t[0], i, j), proj(t[1], i, j), proj(t[2], i, j));
        let area = orient2d(a, b, c);
        if area == 0.0 {
            continue;
        }
        let s = if area > 0.0 { 1.0 } else { -1.0 };
        let q = proj(p, i, j);
        return s * orient2d(a, b, q) >= 0.0
            && s * orient2d(b, c, q) >= 0.0
            && s * orient2d(c, a, q) >= 0.0;
    }
    false
}

/// Does the segment `(p, q)` PROPERLY cross the triangle `t`? Touching is not
/// crossing: an endpoint in the plane, a passage through an edge and a passage
/// through a vertex all answer `false`, because none of them separates the
/// segment's two ends by the triangle's INTERIOR.
///
/// ```text
/// (p, q) ⋔ (u, v, w)  ⟺  orient3d(u, v, w, p), orient3d(u, v, w, q)
///                          non-zero and OPPOSITE
///                       ∧ orient3d(p, q, u, v), orient3d(p, q, v, w),
///                         orient3d(p, q, w, u) non-zero and of ONE sign
/// ```
///
/// Every sign is exact over the RAW coordinates, so the verdict is decided, not
/// estimated. The reference is `realize.py::seg_crosses_tri`.
fn seg_crosses_tri(p: Vec3, q: Vec3, t: [Vec3; 3]) -> bool {
    let sp = orient3d(t[0], t[1], t[2], p);
    let sq = orient3d(t[0], t[1], t[2], q);
    if !((sp > 0.0 && sq < 0.0) || (sp < 0.0 && sq > 0.0)) {
        return false;
    }
    let a = orient3d(p, q, t[0], t[1]);
    let b = orient3d(p, q, t[1], t[2]);
    let c = orient3d(p, q, t[2], t[0]);
    (a > 0.0 && b > 0.0 && c > 0.0) || (a < 0.0 && b < 0.0 && c < 0.0)
}

/// Two of a point's coordinates, as a point of the `xy` plane [`orient2d`]
/// reads. The coordinates are COPIED, never combined, so the exactness holds.
fn proj(p: Vec3, i: usize, j: usize) -> Vec3 {
    [p[i], p[j], 0.0]
}

/// Shewchuk's `orient3d`: `> 0`, `< 0` or EXACTLY `0` when `d` lies in the
/// plane of `a`, `b`, `c`. The SIGN is exact — the floating-point determinant
/// is kept only when it beats the error bound its own inputs admit, and
/// [`orient3d_exact`] decides otherwise.
fn orient3d(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f64 {
    let (adx, ady, adz) = (a[0] - d[0], a[1] - d[1], a[2] - d[2]);
    let (bdx, bdy, bdz) = (b[0] - d[0], b[1] - d[1], b[2] - d[2]);
    let (cdx, cdy, cdz) = (c[0] - d[0], c[1] - d[1], c[2] - d[2]);
    let (bdxcdy, cdxbdy) = (bdx * cdy, cdx * bdy);
    let (cdxady, adxcdy) = (cdx * ady, adx * cdy);
    let (adxbdy, bdxady) = (adx * bdy, bdx * ady);
    let det = adz * (bdxcdy - cdxbdy) + bdz * (cdxady - adxcdy) + cdz * (adxbdy - bdxady);
    let permanent = libm::fabs(adz) * (libm::fabs(bdxcdy) + libm::fabs(cdxbdy))
        + libm::fabs(bdz) * (libm::fabs(cdxady) + libm::fabs(adxcdy))
        + libm::fabs(cdz) * (libm::fabs(adxbdy) + libm::fabs(bdxady));
    let bound = O3D_ERRBOUND * permanent;
    if det > bound || -det > bound {
        return det;
    }
    orient3d_exact(a, b, c, d)
}

/// `(7 + 56ε)·ε` with `ε = 2⁻⁵³` — Shewchuk's `o3derrboundA`, the largest the
/// filtered determinant can be while its sign is still in doubt.
const O3D_ERRBOUND: f64 = (7.0 + 56.0 * 1.1102230246251565e-16) * 1.1102230246251565e-16;

/// The determinant of [`orient3d`] evaluated EXACTLY, returned as a float whose
/// sign is the exact sign and which is zero only when the exact value is.
///
/// Expanded over the RAW coordinates, through the 4×4 form whose last column is
/// all ones —
///
/// ```text
/// orient3d(a,b,c,d) = det3(a,b,c) − det3(b,c,d) + det3(a,c,d) − det3(a,b,d)
/// ```
///
/// — because a difference such as `aₓ − dₓ` is itself rounded, so no care in
/// the products alone recovers the exact sign. This is [`orient2d_exact`]'s
/// argument one degree up.
fn orient3d_exact(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f64 {
    let mut e: Vec<f64> = Vec::with_capacity(97);
    det3_into(&mut e, b, c, d, -1.0);
    det3_into(&mut e, a, c, d, 1.0);
    det3_into(&mut e, a, b, d, -1.0);
    det3_into(&mut e, a, b, c, 1.0);
    e.last().copied().unwrap_or(0.0)
}

/// Add `sign · det3(p, q, r)` to the expansion, exactly. Six triple products of
/// raw coordinates.
fn det3_into(e: &mut Vec<f64>, p: Vec3, q: Vec3, r: Vec3, sign: f64) {
    for (i, j, k, s) in [
        (0usize, 1usize, 2usize, 1.0),
        (0, 2, 1, -1.0),
        (1, 0, 2, -1.0),
        (1, 2, 0, 1.0),
        (2, 0, 1, 1.0),
        (2, 1, 0, -1.0),
    ] {
        triple_into(e, p[i], q[j], r[k], sign * s);
    }
}

/// Add `sign · x · y · z` to the expansion, exactly. `x · y` splits into an
/// exact pair, and each half times `z` splits again, so the four parts sum to
/// the product with no rounding anywhere.
fn triple_into(e: &mut Vec<f64>, x: f64, y: f64, z: f64, sign: f64) {
    let (hi, lo) = two_product(x, y, 1.0);
    for v in [hi, lo] {
        let (h2, l2) = two_product(v, z, sign);
        expansion_add(e, l2);
        expansion_add(e, h2);
    }
}

fn box_dist2(lo: Vec3, hi: Vec3, p: Vec3) -> f64 {
    let mut s = 0.0;
    for d in 0..3 {
        let v = if p[d] < lo[d] {
            lo[d] - p[d]
        } else if p[d] > hi[d] {
            p[d] - hi[d]
        } else {
            0.0
        };
        s += v * v;
    }
    s
}

// ------------------------------------------------ triangle ∩ triangle -------

/// Do two triangles intersect? Möller's interval-overlap test.
///
/// COPLANAR triangles answer `false` here, which matches the reference in the
/// only way the review can observe: two coplanar COINCIDENT faces put every
/// vertex of one at zero distance from the other's surface, so the `eps` near
/// test of `W-DETACH` ([`surfaces_touch`]) already reports that contact. The intersection
/// test exists for the case the near test misses — two solids that CROSS with
/// every vertex further than `eps` from the other's surface.
///
/// "Coplanar" here means coplanar within f64 resolution, not exactly coplanar.
/// A pipe end flush against a flange face puts the two faces in one plane to
/// about 1e-16, and the interval arithmetic below then divides by that noise and
/// reports a crossing where the reference reports none. That was measured on
/// `duct_elbow`.
fn tri_tri_intersect(a: [Vec3; 3], b: [Vec3; 3]) -> bool {
    let n2 = cross(sub(b[1], b[0]), sub(b[2], b[0]));
    let d2 = -dot(n2, b[0]);
    let dv = [
        dot(n2, a[0]) + d2,
        dot(n2, a[1]) + d2,
        dot(n2, a[2]) + d2,
    ];
    if same_side(dv) {
        return false;
    }
    let n1 = cross(sub(a[1], a[0]), sub(a[2], a[0]));
    let d1 = -dot(n1, a[0]);
    let du = [
        dot(n1, b[0]) + d1,
        dot(n1, b[1]) + d1,
        dot(n1, b[2]) + d1,
    ];
    if same_side(du) {
        return false;
    }
    // The line of intersection of the two planes. Its direction vanishes as the
    // planes become parallel, and every step after this divides by quantities
    // that vanish with it — so a NEARLY coplanar pair must take the coplanar
    // exit, not the interval arithmetic. The test is the SINE of the angle
    // between the two planes, which is dimensionless and therefore needs no
    // length scale: `‖n1 × n2‖ ≤ 1e-12 · ‖n1‖ · ‖n2‖` is 1e-12 radians, the f64
    // noise floor. Two flush coplanar faces reach here with a sine of ~3e-15,
    // and answering "they intersect" there is what a false contact is made of.
    let dir = cross(n1, n2);
    let scale = dot(n1, n1).sqrt() * dot(n2, n2).sqrt();
    if dot(dir, dir).sqrt() <= 1e-12 * scale {
        return false; // coplanar within f64 resolution — see the docstring
    }
    let axis = (0..3).max_by(|&i, &j| dir[i].abs().total_cmp(&dir[j].abs())).unwrap();
    let Some((a0, a1)) = plane_interval(a, dv, axis) else {
        return false;
    };
    let Some((b0, b1)) = plane_interval(b, du, axis) else {
        return false;
    };
    a0.max(b0) <= a1.min(b1)
}

/// All three signed distances strictly on one side of the plane.
fn same_side(d: [f64; 3]) -> bool {
    (d[0] > 0.0 && d[1] > 0.0 && d[2] > 0.0) || (d[0] < 0.0 && d[1] < 0.0 && d[2] < 0.0)
}

/// The triangle's interval on the intersection line, parameterized by the
/// dominant coordinate `axis` of the line direction.
fn plane_interval(t: [Vec3; 3], d: [f64; 3], axis: usize) -> Option<(f64, f64)> {
    // The odd vertex out is the one whose sign differs from the other two.
    let pick = if d[0] * d[1] > 0.0 {
        2
    } else if d[0] * d[2] > 0.0 {
        1
    } else if d[1] * d[2] > 0.0 || d[0] != 0.0 {
        0
    } else if d[1] != 0.0 {
        1
    } else if d[2] != 0.0 {
        2
    } else {
        return None;
    };
    let (i, j) = ((pick + 1) % 3, (pick + 2) % 3);
    let p = [t[0][axis], t[1][axis], t[2][axis]];
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for k in [i, j] {
        let denom = d[pick] - d[k];
        if denom == 0.0 {
            continue;
        }
        let x = p[pick] + (p[k] - p[pick]) * d[pick] / denom;
        lo = lo.min(x);
        hi = hi.max(x);
    }
    if lo > hi {
        None
    } else {
        Some((lo, hi))
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[cfg(test)]
mod tests {
    /// Dekker's remainder is the fused remainder, bit for bit, inside the range
    /// that [`two_product`] gives it, and the ends fall back.
    /// [`shared_faces`] drops no triangle whose exact plane another mesh has.
    #[test]
    fn the_quick_plane_test_keeps_each_plane_that_two_meshes_share() {
        let mut seed = 7u64;
        let mut any = |lo: f64, hi: f64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            lo + (hi - lo) * ((seed >> 33) as f64 / (1u64 << 31) as f64)
        };
        // each mesh has triangles in planes `x + a y + b z = c` with short binary fractions, which
        // `f32` holds exactly, and triangles with no rule
        let mut mesh = |own: u32| {
            let (mut pos, mut tris): (Vec<Vec3>, Vec<[u32; 3]>) = (Vec::new(), Vec::new());
            for k in 0..400u32 {
                let far = [1.0, 64.0, 4096.0][k as usize % 3];
                let plane = f64::from(k % 20 + if k % 2 == 0 { 0 } else { 100 * own });
                for _ in 0..3 {
                    let snap = |x: f64| (x * 16.0).round() / 16.0;
                    let (y, z) = (snap(any(-far, far)), snap(any(-far, far)));
                    let free = if k % 5 == 0 { any(0.0, 1.0) } else { 0.0 };
                    pos.push([plane / 8.0 - 0.5 * y - 0.25 * z + free, y, z]);
                }
                tris.push([3 * k, 3 * k + 1, 3 * k + 2]);
            }
            (pos, tris)
        };
        let (a, b) = (mesh(1), mesh(2));
        let keys = |m: &(Vec<Vec3>, Vec<[u32; 3]>)| -> Vec<Option<PlaneKey>> {
            let corner = |i: u32| m.0[i as usize].map(|x| f64::from(x as f32));
            m.1.iter().map(|t| face_plane(&t.map(corner))).collect()
        };
        let kept = shared_faces(&[(&a.0, a.1.clone()), (&b.0, b.1.clone())]);
        let (ka, kb) = (keys(&a), keys(&b));
        let mut both = 0;
        for (m, mine, other, kept) in [(&a, &ka, &kb, &kept[0]), (&b, &kb, &ka, &kept[1])] {
            for (t, key) in m.1.iter().zip(mine) {
                if key.is_some() && other.contains(key) {
                    both += 1;
                    assert!(kept.contains(t), "{t:?}");
                }
            }
            assert!(kept.len() < 300, "{} of 400 stay", kept.len());
        }
        assert!(both > 200, "{both}");
    }

    #[test]
    fn two_product_matches_the_fused_remainder() {
        let mut x = 0.734_512_9_f64;
        for i in 0..20_000 {
            x = (x * 7919.123).fract() + 1e-9;
            let y = (x * 104_729.77).fract() - 0.5;
            let (a, b) = (x * 10f64.powi(i % 60 - 30), y * 10f64.powi(i % 37 - 18));
            assert_eq!(super::two_product(a, b, 1.0), (a * b, a.mul_add(b, -(a * b))));
        }
        for (a, b) in [(0.0, 3.0), (1e-200, 1e-120), (1e200, 1e100), (-0.0, 1.0)] {
            let (hi, lo) = super::two_product(a, b, -1.0);
            assert_eq!((hi, lo), (-(a * b), -a.mul_add(b, -(a * b))));
        }
    }

    use super::*;

    fn solids(parts: &[(String, Mesh)]) -> Vec<Arc<Solid>> {
        let known = Shapes::default();
        parts.iter().map(|(_, m)| known.solid(m)).collect()
    }
    use crate::realize::{bm_box, bm_sphere};

    fn floats(parts: &[(String, Mesh)], touch: &HashMap<String, HashSet<String>>) -> Vec<Advisory> {
        let boxes: Vec<_> = parts.iter().map(|(_, m)| aabb(&m.pos)).collect();
        float_advisories(&no_rig(), parts, &solids(parts), &boxes, touch, &HashSet::new(), &HashSet::new())
    }

    fn contact_of(parts: &[(String, Mesh)]) -> contact::Contact {
        let chords: Vec<_> = parts.iter().map(|(_, m)| contact::chord_errors(m)).collect();
        contact::measure(parts, &chords)
    }

    /// A model with no joint.
    fn no_rig() -> AssetIR {
        let wire = format!(r#"{{"aitna_ir": {}, "aitna_ir_minor": 0, "shape": "t", "parts": []}}"#, crate::ir::IR_MAJOR);
        AssetIR::from_wire(&wire).expect("the test wire parses")
    }

    /// A vertex that no triangle uses is no piece: the wall of `brass_hand_bell` keeps ten of
    /// them on its axis, and the review counted 15 pieces for the 10 of the other kernel.
    #[test]
    fn a_vertex_with_no_triangle_is_no_island() {
        let mut m = Mesh::new();
        for p in [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 5.0]] {
            m.vert(p);
        }
        m.tris.push([0, 1, 2]);
        let solid = Shapes::default().solid(&m);
        let got = solid.pieces();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].verts.len(), 3);
    }

    fn moved(mut m: Mesh, d: Vec3) -> Mesh {
        m.transform(&crate::mat4::Mat4::translate(d));
        m
    }

    #[test]
    fn two_boxes_that_share_a_face_touch() {
        let parts = vec![
            ("a".to_string(), bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
            (
                "b".to_string(),
                moved(bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), [1.0, 0.0, 0.0]),
            ),
        ];
        let contact::Contact { touch, islands, .. } = contact_of(&parts);
        assert_eq!(islands, 2);
        assert!(touch["a"].contains("b"));
    }

    #[test]
    fn two_boxes_a_long_way_apart_do_not_touch() {
        let parts = vec![
            ("a".to_string(), bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])),
            (
                "b".to_string(),
                moved(bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]), [50.0, 0.0, 0.0]),
            ),
        ];
        let touch = contact_of(&parts).touch;
        assert!(touch.is_empty());
        // Both stand on the ground of the scene.
        assert!(floats(&parts, &touch).is_empty());
    }

    /// The ground is the lowest point of the scene, not `z = 0`, and it has the
    /// contact tolerance. A part above it floats.
    #[test]
    fn a_part_on_the_ground_does_not_float() {
        let at = |name: &str, x: f64, z: f64| {
            (name.to_string(), moved(bm_box([0.0; 3], [1.0; 3]), [x, 0.0, z]))
        };
        let parts = vec![at("low", 0.0, -5.0), at("near", 5.0, -4.99), at("high", 10.0, 0.0)];
        let touch = contact_of(&parts).touch;
        let out = floats(&parts, &touch);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].code.as_str(), &out[0].parts[..]), ("W-FLOAT", &["high".to_string()][..]));
        assert_eq!(out[0].stage(), "review");
    }

    /// A gap of 5 % of the smaller part is a neighbour, and the row has no advice to attach.
    #[test]
    fn a_part_beside_another_gives_its_gap() {
        let at = |gap: f64| {
            let parts = vec![
                ("floor".to_string(), bm_box([-9.0, -9.0, -9.0], [-8.0, -8.0, -8.0])),
                ("frame".to_string(), bm_box([0.0; 3], [5.0, 1.0, 1.0])),
                ("panel".to_string(), moved(bm_box([0.0; 3], [1.0; 3]), [0.0, 1.0 + gap, 0.0])),
            ];
            floats(&parts, &HashMap::new()).into_iter().filter(|a| a.parts == ["panel"]).collect::<Vec<_>>()
        };
        let near = at(0.049);
        assert_eq!((near.len(), near[0].code.as_str()), (1, "I-GAP"));
        assert!(near[0].msg.contains("stands 49.0 mm from 'frame'") && !near[0].msg.contains("attach"), "{}", near[0].msg);
        let far = at(0.051);
        assert_eq!((far.len(), far[0].code.as_str()), (1, "W-FLOAT"));
        assert!(far[0].msg.contains("the nearest part is 'frame', 51.0 mm away"), "{}", far[0].msg);
    }

    #[test]
    fn a_part_inside_another_is_buried_and_gives_one_row() {
        let src = |finish: &str| {
            format!(
                "t = shape {{
  part body = cube(1)
  part chip = cube(0.2)
  part leg = cube((0.1, 0.1, 1)) |> move((0, 0, -1))
  finish body with: material(base_colour: (0.5, 0.5, 0.5){finish})
}}"
            )
        };
        let solid = src("");
        assert_eq!(rows_of(&solid, "W-BURIED"), [["chip"]]);
        for code in ["W-FLOAT", "I-GAP", "I-HIDDEN"] {
            assert!(rows_of(&solid, code).is_empty(), "{code}");
        }
        // behind glass the chip is in sight, and the glass holds it
        for finish in [", transmission: 0.9", ", alpha: 0.4"] {
            for code in ["W-BURIED", "W-FLOAT", "I-GAP", "I-HIDDEN"] {
                assert!(rows_of(&src(finish), code).is_empty(), "{code} {finish}");
            }
        }
    }

    #[test]
    fn the_copies_of_a_buried_part_give_one_row() {
        let src = "foot = shape { part pad = cube(0.1) }
t = shape {
  part body = cube(2)
  part feet = linear(count: 3, offset: (0.3, 0, 0)) of { foot() }
}";
        let rows = rows_of(src, "W-BURIED");
        assert_eq!((rows.len(), rows[0].len()), (1, 3));
    }

    #[test]
    fn a_crossing_bar_registers_through_the_intersection_test() {
        // A thin bar THROUGH a plate, with every vertex far from the other's
        // surface at the scene's eps — only the triangle intersection sees it.
        let plate = bm_box([-40.0, -40.0, -0.5], [40.0, 40.0, 0.5]);
        let bar = bm_box([-0.2, -0.2, -30.0], [0.2, 0.2, 30.0]);
        let parts = vec![("plate".to_string(), plate), ("bar".to_string(), bar)];
        let touch = contact_of(&parts).touch;
        assert!(touch["bar"].contains("plate"));
    }

    #[test]
    fn a_single_part_shape_never_floats() {
        let parts = vec![("only".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        let out = floats(&parts, &HashMap::new());
        assert!(out.is_empty());
    }

    #[test]
    fn an_empty_mesh_is_empty() {
        let parts = vec![("gone".to_string(), Mesh::new())];
        let out = empty_advisories(&parts);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].parts, vec!["gone".to_string()]);
    }

    #[test]
    fn two_faces_flush_in_one_plane_do_not_read_as_crossing() {
        // A pipe end against a flange face: both faces lie in x = 0.45 to about
        // 1e-16, and the interval arithmetic divides by that noise. The
        // reference reports no crossing pair here, and so must the port —
        // measured on `duct_elbow`.
        let a = [
            [0.45, -0.126_936_534_446_597_6, 0.352_598_171_358_604_7],
            [0.45, -0.142_803_601_252_422_3, 0.340_422_942_778_430_3],
            [0.450_000_000_000_000_07, -0.127_279_220_613_578_55, 0.322_720_779_386_421_46],
        ];
        let b = [
            [0.45, -0.22, 0.230_000_419_616_699_26],
            [0.45, -0.158_671_112_060_546_88, 0.328_247_947_692_871_13],
            [0.45, -0.141_421_051_025_390_63, 0.308_578_414_916_992_2],
        ];
        assert!(!tri_tri_intersect(a, b));
    }

    #[test]
    fn a_stripe_flush_on_a_floor_z_fights() {
        // Both top faces lie in z = 0.1 and both point +Z into air — the
        // canonical cross-part case (a decal stripe laid flush on a floor).
        let floor = bm_box([0.0, 0.0, 0.0], [2.0, 2.0, 0.1]);
        let stripe = bm_box([0.5, 0.5, 0.05], [1.5, 1.5, 0.1]);
        let parts = vec![("floor".to_string(), floor), ("stripe".to_string(), stripe)];
        let out = zfight_advisories(&parts, &solids(&parts), &|_, _, _, _| None);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "W-ZFIGHT");
        assert_eq!(out[0].parts, vec!["floor".to_string(), "stripe".to_string()]);
    }

    #[test]
    fn a_stacked_interface_does_not_z_fight() {
        // A smaller box resting on a bigger one. The shared plane carries the
        // lower box's +Z face and the upper box's −Z face, which the SIGNED key
        // separates — a hidden interface, not a visible defect. The upper box is
        // INSET so that no side plane of the two coincides either: two flush
        // columns share their side planes along the seam, and the reference
        // reports THAT pair (`boom_crane`, `pile_driver`).
        let lower = bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let upper = bm_box([0.2, 0.2, 1.0], [0.8, 0.8, 2.0]);
        let parts = vec![("lower".to_string(), lower), ("upper".to_string(), upper)];
        assert!(zfight_advisories(&parts, &solids(&parts), &|_, _, _, _| None).is_empty());
    }

    #[test]
    fn a_body_stacked_on_itself_is_a_doubled_face() {
        // A degenerate `mirror`: the same solid dropped twice in place. Every
        // face has a co-facing twin at the same spot, and the outer ones are
        // exposed.
        let doubled = concat(bm_box([0.0; 3], [1.0, 1.0, 1.0]), bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        let parts = vec![("twin".to_string(), doubled)];
        let out = zfight_advisories(&parts, &solids(&parts), &|_, _, _, _| None);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].parts, vec!["twin".to_string()]);
    }

    #[test]
    fn one_body_alone_has_no_doubled_face() {
        let parts = vec![("solo".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        assert!(zfight_advisories(&parts, &solids(&parts), &|_, _, _, _| None).is_empty());
    }

    #[test]
    fn ray_parity_reads_a_box_inside_and_out() {
        let solid = solid_of(&bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        assert!(inside(&solid, [0.5, 0.5, 0.5]));
        assert!(!inside(&solid, [0.5, 0.5, 1.5]));
        assert!(!inside(&solid, [0.5, 0.5, -0.5]));
        assert!(!inside(&solid, [5.0, 5.0, 0.5]));
    }

    // ---------------------------------- the exact +Z tie-break ------------

    /// A mesh straight from vertices and triangles, for the crossing tests.
    fn raw(pos: Vec<Vec3>, tris: Vec<[u32; 3]>) -> Mesh {
        let mut m = Mesh::new();
        m.pos = pos;
        m.tris = tris;
        m
    }

    /// How many crossings the `+Z` ray from `p` makes, before the
    /// [`ZF_RAY_STEP`] merge — the raw parity count the law governs.
    fn crossings(m: &Mesh, p: Vec3) -> usize {
        let solid = solid_of(m);
        solid
            .bvh
            .as_ref()
            .expect("a mesh with triangles")
            .z_crossings(&solid, p)
            .len()
    }

    #[test]
    fn a_ray_through_a_shared_edge_crosses_once() {
        // Two triangles of one square in the z = 1 plane, sharing the diagonal
        // from (0,0) to (1,1). The ray rises through a point exactly ON that
        // diagonal, so both triangles claim the incidence and exactly one may
        // count it.
        let m = raw(
            vec![
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        );
        assert_eq!(crossings(&m, [0.5, 0.5, 0.0]), 1);
        // Both endpoints of the shared edge are vertices of both triangles.
        assert_eq!(crossings(&m, [0.25, 0.25, 0.0]), 1);
    }

    #[test]
    fn a_ray_through_a_shared_vertex_crosses_once() {
        // A closed fan of six triangles around the origin, all in z = 1. The
        // ray rises exactly through the hub, which every triangle carries.
        let mut pos = vec![[0.0, 0.0, 1.0]];
        let mut tris = Vec::new();
        for k in 0..6u32 {
            let a = core::f64::consts::TAU * (k as f64) / 6.0;
            pos.push([libm::cos(a), libm::sin(a), 1.0]);
        }
        for k in 0..6u32 {
            tris.push([0, 1 + k, 1 + (k + 1) % 6]);
        }
        let m = raw(pos, tris);
        assert_eq!(crossings(&m, [0.0, 0.0, 0.0]), 1);
    }

    #[test]
    fn a_coplanar_fan_carries_the_ray_and_crosses_zero_times() {
        // Four triangles whose common plane (x = 0) CONTAINS the +Z direction.
        // The perturbed ray misses every one of them.
        let m = raw(
            vec![
                [0.0, -1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 2.0],
                [0.0, -1.0, 2.0],
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        );
        assert_eq!(crossings(&m, [0.0, 0.0, -1.0]), 0);
        assert_eq!(crossings(&m, [0.0, 0.5, 1.0]), 0);
    }

    #[test]
    fn a_seam_plane_vertex_reads_inside_its_host() {
        // `cooling_towers`, reduced. A UV sphere's azimuth ring closes through
        // `sin(π)`, so the meridian opposite the seam carries `y` values a few
        // 1e-17 off zero rather than zero. A vertex of the INNER sphere at such
        // a `y` casts a +Z ray that runs along the OUTER sphere's own seam
        // edges. Every vertex of the inner sphere is 0.05 deep inside the
        // outer, so every one of them must read inside.
        let outer = solid_of(&moved(bm_sphere(0.2), [-3.0, 0.0, 8.76]));
        let inner = moved(bm_sphere(0.15), [-3.0, 0.0, 8.76]);
        let seam: Vec<Vec3> = inner
            .pos
            .iter()
            .copied()
            .filter(|v| v[1] != 0.0 && v[1].abs() < 1e-15)
            .collect();
        assert!(!seam.is_empty(), "the sphere carries a seam meridian");
        for v in &inner.pos {
            assert!(inside(&outer, *v), "vertex {v:?} is 0.05 inside the host");
        }
    }

    #[test]
    fn the_exact_orientation_outranks_the_floating_determinant() {
        // The `cooling_towers` incidence itself, in raw coordinates: the query
        // sits 8.09e-34 (in determinant units) off the housing's seam edge.
        // `orient2d` must report that sign, not zero and not the other one.
        let a = [-3.076536686473018, -9.373040810652597e-18, 8.944775906502256];
        let b = [-3.1111140466039204, -1.36075461513801e-17, 8.92629392246051];
        let q = [-3.106066017177982, -1.2989340843532398e-17, 8.866066017177982];
        assert!(orient2d(a, b, q) > 0.0);
        assert!(orient2d(b, a, q) < 0.0);
        // Exactly collinear stays exactly zero, whatever the rounding.
        let c = [1.0, 1.0, 0.0];
        let d = [3.0, 3.0, 0.0];
        let e = [1e-17, 1e-17, 0.0];
        assert_eq!(orient2d(c, d, e), 0.0);
    }

    #[test]
    fn the_parity_walk_agrees_with_the_solid_it_reads() {
        // PROPERTY. A seeded walk over a closed welded mesh, with no clock in
        // it. The oracle is the CONVEX solid's own containment: a point well
        // inside the inscribed radius is inside, one well outside the
        // circumscribed radius is not, and the band between them is the
        // tessellation's business and is not asserted.
        let mut rng = 0x2026_0815_u64;
        let mut next = move || {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((rng >> 11) as f64) / ((1u64 << 53) as f64)
        };
        let sphere = bm_sphere(1.0);
        let solid = solid_of(&sphere);
        for _ in 0..400 {
            let p = [
                next() * 6.0 - 3.0,
                next() * 6.0 - 3.0,
                next() * 6.0 - 3.0,
            ];
            let r = libm::sqrt(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]);
            if r < 0.9 {
                assert!(inside(&solid, p), "{p:?} at r={r} is inside");
            } else if r > 1.1 {
                assert!(!inside(&solid, p), "{p:?} at r={r} is outside");
            }
        }
        // The AXIS-ALIGNED degenerate family, which the random walk never
        // reaches: the ray's `xy` is a mesh VERTEX's `xy`, so it runs through
        // the surface's own vertices and edges. `cooling_towers` is this case.
        for v in &sphere.pos {
            let rho = libm::sqrt(v[0] * v[0] + v[1] * v[1]);
            if rho > 0.85 {
                continue; // the ray would graze the silhouette, not cross it
            }
            assert!(inside(&solid, [v[0], v[1], 0.0]), "the equator plane at {v:?}");
            assert!(!inside(&solid, [v[0], v[1], 2.0]), "clear above at {v:?}");
            assert!(!inside(&solid, [v[0], v[1], -2.0]), "clear below at {v:?}");
        }
        // A BOX reads the same way from its own vertices' columns, inset off
        // the silhouette so the question has an answer.
        let bx = solid_of(&bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        assert!(inside(&bx, [0.5, 0.5, 0.5]));
        assert!(!inside(&bx, [0.5, 0.5, 2.0]));
    }

    #[test]
    fn the_plane_key_survives_a_re_triangulation() {
        // Two triangles of ONE square face bucket together: the key reads the
        // plane, and `n̂·c` is the plane's offset wherever the centroid falls.
        let a = [[0.0, 0.0, 2.0], [1.0, 0.0, 2.0], [1.0, 1.0, 2.0]];
        let b = [[0.0, 0.0, 2.0], [1.0, 1.0, 2.0], [0.0, 1.0, 2.0]];
        let mut m = Mesh::new();
        m.pos = vec![a[0], a[1], a[2], b[0], b[1], b[2]];
        m.tris = vec![[0, 1, 2], [3, 4, 5]];
        let fs = world_faces(&m.pos, &m.tris);
        assert_eq!(fs.len(), 2);
        assert_eq!(fs[0].key, fs[1].key);
    }

    #[test]
    fn a_declined_seat_is_seat_approx() {
        let rows = vec![SeatDecline {
            part: "rig::perch".to_string(),
            reason: crate::seat::SEAT_W2.to_string(),
        }];
        let out = seat_approx_advisories(&rows);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "I-SEAT-APPROX");
        assert_eq!(out[0].parts, vec!["rig__perch".to_string()]);
    }

    // ------------------------------------------------ the five S-size codes --

    #[test]
    fn an_eval_skip_is_one_drop() {
        let rows = vec![
            "chest_body:carcass: EvalError: unsupported head 'height'".to_string(),
            "outer:attach@12: EvalError: no such face".to_string(),
        ];
        let out = drop_advisories(&rows);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|a| a.code == "E-DROP"));
        let parts: Vec<&str> = out.iter().map(|a| a.parts[0].as_str()).collect();
        assert!(parts.contains(&"carcass"));
        assert!(parts.contains(&"attach@12"));
        assert!(out[0].msg.contains("dropped at eval — "));
    }

    #[test]
    fn a_second_skip_for_one_part_collapses() {
        // The reference keys `(shape, part)` in a dict, so the LAST note wins.
        let rows = vec![
            "s:p: first".to_string(),
            "s:p: second".to_string(),
        ];
        let out = drop_advisories(&rows);
        assert_eq!(out.len(), 1);
        assert!(out[0].msg.ends_with("second"));
    }

    #[test]
    fn a_build_with_no_skip_is_silent() {
        assert!(drop_advisories(&[]).is_empty());
    }

    /// A thin tube round a track: closed sections, and the last one is the first again.
    /// The two sides of the seam touch, and a touch is no crossing (AF-280).
    #[test]
    fn a_loft_that_closes_on_its_first_section_does_not_cross() {
        let src = "a = shape {
  fn r(o: distance, z: distance): Path = catmull([(o, 0, z), (0, o, z), (-o, 0, z), (0, -o, z), (o, 0, z)])
  part cable = loft([r(5, 1.02), r(4.98, 1), r(5.02, 1), r(5, 1.02)], ruled: true)
}";
        let r = coverage::tests::run(src, Tier::Standard, true);
        assert!(r.advisories.iter().all(|a| a.code != "W-LOFT-CROSS"), "{:?}", r.advisories);
    }

    /// The part names of one code, for a review at the `animation` tier.
    fn rows_of(src: &str, code: &str) -> Vec<Vec<String>> {
        let r = coverage::tests::run(src, Tier::Animation, true);
        r.advisories.into_iter().filter(|a| a.code == code).map(|a| a.parts).collect()
    }

    /// The lines of the row are a program that builds the part at the same place.
    #[test]
    fn a_part_that_typed_numbers_put_on_another_gets_its_attach() {
        let row = |parts: &str| {
            let src = format!("t = shape {{\n  part base = cube((0.4, 0.4, 0.1))\n{parts}\n}}\n");
            let r = coverage::tests::run(&src, Tier::Animation, true);
            r.advisories.into_iter().map(|a| (a.code, a.msg)).collect::<Vec<_>>()
        };
        for (post, lines) in [
            ("cube((0.1, 0.1, 0.5)) |> move((0, 0, 0.3))", "@ center) by:(planar(normal: (0, 0, -1)) on post)"),
            ("cube((0.1, 0.1, 0.5)) |> move((0.1, -0.05, 0.5 / 2 + 0.05))", "@ (75%, 37.5%))"),
            (
                "cube((0.1, 0.1, 0.05)) |> move((0, 0, -0.075))\n  part low = cube(0.1) |> move((3, 0, -1))",
                "planar(normal: (0, 0, -1)) on base",
            ),
            ("cube((0.1, 0.1, 0.1)) |> move((0.25, 0, 0))", "planar(normal: (1, 0, 0)) on base"),
        ] {
            let got = row(&format!("  part post = {post}"));
            assert!(got.iter().any(|(c, m)| c == "I-HAND-PLACED" && m.contains(lines)), "{post}: {got:?}");
            assert!(!got.iter().any(|(c, _)| c == "I-LOOSE"), "one fact gives one row: {got:?}");
        }
        // a name can be a size of both parts, and a place with no short number is no better than the `move`
        for parts in [
            "  let top = 0.05\n  part post = cube((0.1, 0.1, 0.5)) |> move((0, 0, top + 0.25))",
            "  part post = cube((0.1, 0.1, 0.5)) |> move((0.01234567, 0, 0.3))",
            "  part post = cyl(0.05, 1) |> rotx(90°) |> move((0, 0, 0.1))",
            // the cap reads the place of the post before an `attach`, so the `attach` would leave it behind
            "  part post = cube((0.1, 0.1, 0.5)) |> move((0, 0, 0.3))\n  part cap = post ∩ cube((1, 0.05, 2))",
        ] {
            let got = row(parts);
            assert!(got.iter().any(|(c, _)| c == "I-LOOSE") && !got.iter().any(|(c, _)| c == "I-HAND-PLACED"), "{got:?}");
        }
        // a part between two others has one seat: it stands on the lower one
        let got = row("  part post = cube((0.1, 0.1, 0.5)) |> move((0, 0, 0.3))\n  part lid = cube((0.4, 0.4, 0.1)) |> move((0, 0, 0.6 + 0))");
        let seats: Vec<_> = got.iter().filter(|(c, _)| c == "I-HAND-PLACED").map(|(_, m)| &m[..24]).collect();
        assert_eq!(seats, ["'post' stands on 'base' o", "'lid' stands on 'post' on"].map(|s| &s[..24]), "{got:?}");
        // the plate has the numbers, and the post is the guest: no advice for the plate
        let src = "t = shape {\n  part post = cube((0.1, 0.1, 0.5))\n  part base = cube((0.4, 0.4, 0.1)) |> move((0, 0, -0.3))\n}\n";
        assert_eq!((rows_of(src, "I-LOOSE").len(), rows_of(src, "I-HAND-PLACED").len()), (1, 0));
    }

    /// The parts that touch nothing, near a neighbour or not.
    fn free_of(src: &str) -> Vec<Vec<String>> {
        ["W-FLOAT", "I-GAP"].iter().flat_map(|code| rows_of(src, code)).collect()
    }

    /// AF-479: two parts that touch in a line are in contact. A gap that the meshes cannot show is
    /// no gap. The Python twin is `test_geo.py::LINE_CONTACT`.
    #[test]
    fn a_contact_in_a_line_is_a_contact() {
        const PANEL: &str = "cube((0.3, 0.2, 0.02))";
        for (name, a, x, touch) in [
            ("a line, at the end of a panel", PANEL, "cyl(0.04, 0.1) |> move((0.19, 0, 0))", true),
            ("a line, on the other side", PANEL, "cyl(0.04, 0.1) |> move((-0.19, 0, 0))", true),
            ("a line, on the long side", PANEL, "cyl(0.04, 0.1) |> move((0, 0.14, 0))", true),
            ("a line, far from the origin", "cube((0.3, 0.2, 0.02)) |> move((3, 0, 0))", "cyl(0.04, 0.1) |> move((3.19, 0, 0))", true),
            ("a line, in numbers that are exact", "cube((0.5, 0.25, 0.0625))", "cyl(0.125, 0.25) |> move((0.375, 0, 0))", true),
            ("a cylinder that lies on a plate", "cube((1, 1, 0.1))", "cyl(0.1, 2) |> rotx(90°) |> move((0, 0, 0.15))", true),
            ("a line with its ends on the face", "cube((0.3, 0.2, 0.2))", "cyl(0.04, 0.1) |> move((0.19, 0, 0))", true),
            ("an edge on a face", "cube((1, 1, 1))", "cube((0.5, 0.5, 2)) |> rotz(45°) |> move((0.85355339059, 0, 0))", true),
            ("an overlap of 1e-8", PANEL, "cyl(0.04, 0.1) |> move((0.18999999, 0, 0))", true),
            ("an overlap of 1e-6", PANEL, "cyl(0.04, 0.1) |> move((0.189999, 0, 0))", true),
            ("an overlap of 1e-4", PANEL, "cyl(0.04, 0.1) |> move((0.1899, 0, 0))", true),
            ("a gap of 1e-8", PANEL, "cyl(0.04, 0.1) |> move((0.19000001, 0, 0))", true),
            ("a gap of 1e-6", PANEL, "cyl(0.04, 0.1) |> move((0.190001, 0, 0))", true),
            ("a gap of 1e-4", PANEL, "cyl(0.04, 0.1) |> move((0.1901, 0, 0))", false),
            ("a gap of 5e-4", PANEL, "cyl(0.04, 0.1) |> move((0.1905, 0, 0))", false),
        ] {
            let src = format!("t = shape {{\n  part a = {a}\n  part x = {x}\n}}\n");
            let got = (rows_of(&src, "I-LOOSE").len(), free_of(&src).len());
            assert_eq!(got, if touch { (1, 0) } else { (0, 1) }, "{name}");
        }
    }

    /// The mesh of a rail on an arc is inside the arc between two of its points. The exact curve of the rail says
    /// how far, so a pin that touches the rail touches it at each angle. Without the curve it floated at most of them.
    #[test]
    fn a_pin_touches_a_curved_rail_at_each_angle() {
        for at in [45.0, 45.5, 45.94, 46.4, 46.9, 47.3, 47.8] {
            let src = format!("t = shape {{
  part rail = sweep(quad(0.02, 0.02)) along arc((0, 0, 0), 1, 0°, 90°)
  part pin = cyl(0.02, 0.1) |> move((1.03 * cos({at:?}°), 1.03 * sin({at:?}°), 0))
}}");
            assert_eq!((rows_of(&src, "I-LOOSE").len(), free_of(&src).len()), (1, 0), "{at}");
        }
    }

    /// `x` high over the ground beside `a`, both times `k`: does `x` touch nothing?
    fn floats_at_each_scale(a: &str, x: &str, want: bool) {
        for k in [1.0, 0.01, 100.0] {
            let src = format!("t = shape {{
  part ground = cube((9, 9, 0.1)) |> move((0, 0, -4)) |> scale({k:?})
  part a = {a} |> scale({k:?})
  part x = {x} |> scale({k:?})
}}");
            let rows = free_of(&src);
            assert_eq!(rows.iter().any(|p| p == &["x"]), want, "{x} at {k}: {rows:?}");
        }
    }

    /// Contact is touch or overlap at each size of the model, and a gap is a gap.
    #[test]
    fn contact_is_the_same_at_each_scale() {
        let block = "cube((1, 1, 0.2)) |> move((0, 0, -0.1))";
        floats_at_each_scale(block, "cube(0.1) |> move((0, 0, 0.05))", false);
        floats_at_each_scale(block, "cube(0.1) |> move((0, 0, 0.051))", true);
        // The facets of a sphere stay over the plane that the sphere touches.
        floats_at_each_scale(block, "sphere(0.2) |> rotx(0.3) |> move((0, 0, 0.2))", false);
        floats_at_each_scale(block, "sphere(0.2) |> rotx(0.3) |> move((0, 0, 0.203))", true);
        // Two round bars that cross touch between their vertices.
        let bar = "cyl(0.02, 1) |> roty(pi / 2)";
        floats_at_each_scale(bar, "cyl(0.02, 1) |> rotx(pi / 2) |> move((0, 0, 0.04))", false);
        floats_at_each_scale(bar, "cyl(0.02, 1) |> rotx(pi / 2) |> move((0, 0, 0.042))", true);
        // A sheet over a face is a gap too.
        floats_at_each_scale(block, "disc(0.1) |> move((0, 0, 0.0005))", true);
    }

    /// The hinge holds the hub on its pin with play. The rim is round the axis too, and the
    /// hub comes first, so the rim floats.
    #[test]
    fn a_joint_holds_the_part_that_is_next_to_its_pin() {
        let src = |joint: &str| format!("
wheel = shape {{
  part hub = cyl(0.1, 0.1) ∖ cyl(0.055, 1)
  part rim = cyl(0.35, 0.1) ∖ cyl(0.3, 1)
}}
t = shape {{
  part base = cube((1, 1, 0.1)) |> move((0, 0, -2))
  part post = cyl(0.05, 2) |> move((0, 0, -1))
  part w = wheel() |> move((0, 0, -0.3))
{joint}}}");
        let hinge = "  joint turn = hinge w to:(axis(segment((0, 0, -1), (0, 0, 0)))) -> a: angle in 0..1\n";
        assert_eq!(free_of(&src(hinge)), [["w__rim"]]);
        // with no joint, the play of the hub is a gap and no fault
        assert_eq!((rows_of(&src(""), "W-FLOAT"), rows_of(&src(""), "I-GAP")), (vec![vec!["w__rim".to_string()]], vec![vec!["w__hub".to_string()]]));
    }

    /// A joint lifts a tray of loose tiles: one row for the copies of each part.
    #[test]
    fn the_copies_that_one_joint_lifts_are_one_row() {
        let src = |joint: &str| {
            format!("
tray = shape {{
  part tiles = linear(count: 3, offset: (0.2, 0, 0)) of {{ cube(0.1) }}
  part knob = sphere(0.05) |> move((0, 0.5, 0))
}}
t = shape {{
  part base = cube((1, 1, 0.1)) |> move((0, 0, -2))
  part low = tray() |> move((0, 0, -0.3))
  part high = map(count: 3) of {{ i: index -> tray() |> move((0, i * 1.0, 1)) }}
{joint}}}")
        };
        let slide = "  joint raise = slide high to: segment((0, 0, 0), (0, 0, 1)) -> z: distance in 0..1\n";
        let rows = rows_of(&src(slide), "W-FLOAT");
        assert_eq!(rows.iter().filter(|r| r[0].starts_with("high")).map(Vec::len).collect::<Vec<_>>(), [3, 3], "{rows:?}");
        assert!(rows.iter().filter(|r| r[0].starts_with("low")).all(|r| r.len() == 1), "{rows:?}");
        assert!(rows_of(&src(""), "W-FLOAT").iter().all(|r| r.len() == 1));
    }

    /// A landscape gets one row for the part that many others touch.
    #[test]
    fn the_loose_parts_of_a_landscape_are_one_row() {
        let stones = |n: usize| {
            let rows: String = (0..n)
                .map(|i| format!("  part s{i} = cube(0.1) |> move(({:?}, 0, 0.05))\n", i as f64 * 0.2 - 12.0))
                .collect();
            let src = format!("t = shape {{\n  let top = -0.05\n  part grass = cube((30, 1, 0.1)) |> move((0, 0, top))\n{rows}}}");
            [rows_of(&src, "I-LOOSE"), rows_of(&src, "I-HAND-PLACED")].concat()
        };
        assert_eq!(stones(LOOSE_ROWS).len(), LOOSE_ROWS);
        let one = stones(LOOSE_ROWS + 1);
        assert_eq!(one.len(), 1);
        assert_eq!((one[0].len(), one[0][0].as_str()), (LOOSE_ROWS + 2, "grass"));
    }

    /// The contact analysis has no limit on the number of islands, so only the part that is
    /// alone in the air floats, and the studs touch their rail.
    #[test]
    fn a_model_of_many_pieces_has_its_contact_measured() {
        let src = "t = shape {
  part ground = cube((14, 1, 0.1))
  part rail = cube((14, 0.1, 0.1)) |> move((0, 0, 2))
  part studs = map(count: 700) of { i: index -> cube(0.01) |> move((i * 0.019 - 6.6, 0, 2.055)) }
  part lone = cube(0.1) |> move((0, 0, 4))
}";
        let r = coverage::tests::run(src, Tier::Animation, true);
        assert!(r.islands > 700, "{}", r.islands);
        let float: Vec<_> = r.advisories.iter().filter(|a| a.code == "W-FLOAT").collect();
        assert_eq!(float.len(), 1, "{float:?}");
        assert_eq!(float[0].parts, ["lone"]);
        let loose: Vec<_> = r.advisories.iter().filter(|a| a.code == "I-LOOSE").map(|a| &a.parts).collect();
        assert_eq!(loose, [&["rail", "studs"]]);
    }

    #[test]
    fn a_loft_that_passes_through_itself_is_named() {
        // four circles; the last one goes back down through the wall, or it does not
        let ir = |r: f64, z: f64| {
            let ring = |(r, z): (f64, f64)| {
                format!(
                    r#"[{{"$": "Arc", "center": [0.0, 0.0, {z:?}], "radius": {r:?}, "a0": 0.0,
                         "a1": 6.283185307179586, "u": [1.0, 0.0, 0.0], "v": [0.0, 1.0, 0.0]}}]"#
                )
            };
            let curves = [(0.4, 0.0), (0.4, 1.0), (0.2, 1.02), (r, z)].map(ring).join(",");
            AssetIR::from_wire(&format!(
                r#"{{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "t", "parts": [
                     {{"id": "in::pot", "geo": {{"$": "Xf", "mat": {{"$": "Mat4", "m":
                       [1.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0, 0.0,0.0,1.0,0.0, 0.0,0.0,0.0,1.0]}},
                       "child": {{"$": "LoftN", "sections": [], "ruled": false,
                                  "curves": [{curves}]}}}}}}]}}"#
            ))
            .expect("the test wire parses")
        };
        let out = loft_cross_advisories(&ir(0.5, 0.5), &Shapes::default());
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].code.as_str(), &out[0].parts[..]), ("W-LOFT-CROSS", &["in__pot".to_string()][..]));
        assert!(out[0].msg.contains("4 sections"), "{}", out[0].msg);
        assert!(loft_cross_advisories(&ir(0.3, 2.0), &Shapes::default()).is_empty());
    }

    /// A minimal wire with the joints and channels a `W-SEAT` test needs.
    fn ir_with(joints: &str, channels: &str) -> AssetIR {
        AssetIR::from_wire(&format!(
            r#"{{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "t",
                 "channels": [{channels}], "joints": [{joints}]}}"#
        ))
        .expect("the test wire parses")
    }

    #[test]
    fn a_pivot_far_outside_the_part_is_seat() {
        let locals = HashMap::from([("wheel".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))]);
        // Half the diagonal is 0.866; the pivot sits 4 away on +X.
        let ir = ir_with(
            r#"{"id": "spin", "kind": "hinge", "part": "wheel", "dof": "turn",
                "pivot": [5.0, 0.5, 0.5]}"#,
            r#"{"name": "turn", "mode": ""}"#,
        );
        let out = seat_advisories(&ir, &locals, Tier::Standard);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "W-SEAT");
        assert_eq!(out[0].parts, vec!["wheel".to_string()]);
        assert!(out[0].msg.contains("4.00 away from the part"));
    }

    #[test]
    fn a_pivot_inside_the_part_is_silent() {
        let locals = HashMap::from([("wheel".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))]);
        let ir = ir_with(
            r#"{"id": "spin", "kind": "hinge", "part": "wheel", "dof": "turn",
                "pivot": [0.5, 0.5, 0.5]}"#,
            r#"{"name": "turn", "mode": ""}"#,
        );
        assert!(seat_advisories(&ir, &locals, Tier::Standard).is_empty());
    }

    #[test]
    fn the_standard_rung_asks_only_the_animated_hinges() {
        let locals = HashMap::from([("wheel".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))]);
        let ir = ir_with(
            r#"{"id": "spin", "kind": "hinge", "part": "wheel", "dof": "turn",
                "pivot": [5.0, 0.5, 0.5]}"#,
            "",
        );
        assert!(seat_advisories(&ir, &locals, Tier::Standard).is_empty());
        assert_eq!(seat_advisories(&ir, &locals, Tier::Animation).len(), 1);
    }

    /// A param with the name of the DOF takes the `animate` line (AF-419), and a joint of an
    /// instance has no DOF name in the shape above it.
    #[test]
    fn a_param_with_the_name_of_the_dof_is_the_animated_one() {
        let locals = HashMap::from([("wheel".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))]);
        let of = |id: &str| {
            let joint = format!(
                r#"{{"id": "{id}", "kind": "hinge", "part": "wheel", "dof": "turn",
                    "pivot": [5.0, 0.5, 0.5]}}"#
            );
            ir_with(&joint, r#"{"name": "turn", "mode": ""}"#)
        };
        assert_eq!(seat_advisories(&of("spin"), &locals, Tier::Standard).len(), 1);
        assert!(seat_advisories(&of("unit::spin"), &locals, Tier::Standard).is_empty());
        let mut ir = of("spin");
        ir.params = serde_json::json!({"turn": {"kind": "angle"}});
        assert!(seat_advisories(&ir, &locals, Tier::Standard).is_empty());
    }

    /// AF-422: the distance is to the line, so the points that the author writes on it do
    /// not matter. Brute force over the line gives the same least value.
    #[test]
    fn the_distance_from_a_line_does_not_read_its_points() {
        let mut seed = 422u64;
        let mut r = |lo: f64, hi: f64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            lo + (hi - lo) * ((seed >> 11) as f64 / (1u64 << 53) as f64)
        };
        for case in 0..300 {
            let lo = [r(-1.0, 1.0), r(-1.0, 1.0), r(-1.0, 1.0)];
            let hi: Vec3 = std::array::from_fn(|d| lo[d] + r(0.0, 1.0));
            let p = [r(-3.0, 3.0), r(-3.0, 3.0), r(-3.0, 3.0)];
            let mut a = [r(-1.0, 1.0), r(-1.0, 1.0), r(-1.0, 1.0)];
            if case % 3 == 0 {
                a[case % 2] = 0.0;
            }
            let d = line_box_distance(p, a, lo, hi);
            let (s, k) = (r(-5.0, 5.0), r(0.01, 4.0));
            let q: Vec3 = std::array::from_fn(|i| p[i] + s * a[i]);
            assert!((line_box_distance(q, a.map(|x| -k * x), lo, hi) - d).abs() < 1e-9);
            let far = |t: f64| {
                let at = |i: usize| p[i] + t * a[i];
                let g = |i: usize| (lo[i] - at(i)).max(0.0).max(at(i) - hi[i]);
                (0..3).map(|i| g(i) * g(i)).sum::<f64>().sqrt()
            };
            let near = (-40_000..=40_000).map(|i| far(i as f64 * 1e-3)).fold(f64::MAX, f64::min);
            assert!(d <= near + 1e-9 && near - d < 2e-3, "{d} and {near}: {p:?} {a:?}");
        }
        // With no direction it is the distance of the point.
        assert_eq!(line_box_distance([3.0, 0.5, 0.5], [0.0; 3], [0.0; 3], [1.0; 3]), 2.0);
    }

    #[test]
    fn a_slide_is_not_a_seat_subject() {
        let locals = HashMap::from([("sled".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))]);
        let ir = ir_with(
            r#"{"id": "glide", "kind": "slide", "part": "sled", "dof": "pos",
                "pivot": [5.0, 0.5, 0.5]}"#,
            r#"{"name": "pos", "mode": ""}"#,
        );
        assert!(seat_advisories(&ir, &locals, Tier::Animation).is_empty());
    }

    #[test]
    fn two_touching_parts_in_different_components_are_loose() {
        let parts = vec![
            ("a".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            (
                "b".to_string(),
                moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [1.0, 0.0, 0.0]),
            ),
        ];
        let touch = contact_of(&parts).touch;
        let out = loose_advisories(&parts, &touch, &HashSet::new(), &HashMap::new(), &|_, _| None);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "I-LOOSE");
        assert_eq!(out[0].parts, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn the_copies_of_one_pair_are_one_loose_row() {
        let at = |n: &str, x: f64| (n.to_string(), moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [x, 0.0, 0.0]));
        let parts = vec![at("row__0__a", 0.0), at("row__0__b", 1.0), at("row__1__a", 5.0), at("row__1__b", 6.0)];
        let touch = contact_of(&parts).touch;
        let out = loose_advisories(&parts, &touch, &HashSet::new(), &HashMap::new(), &|_, _| None);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].parts, ["row__0__a", "row__0__b", "row__1__a", "row__1__b"]);
        assert!(out[0].msg.contains("(2 pairs of the copies of 'row__a' and 'row__b', and this is the first)"));
    }

    #[test]
    fn above_the_limit_the_loose_rows_go_by_host() {
        let mut parts = vec![("grass".to_string(), bm_box([0.0; 3], [1.0; 3]))];
        let named: HashSet<String> = (0..=LOOSE_ROWS).map(|i| format!("s{i}")).collect();
        parts.extend(named.iter().map(|n| (n.clone(), bm_box([0.0; 3], [1.0; 3]))));
        let touch = HashMap::from([("grass".to_string(), named)]);
        let out = loose_advisories(&parts, &touch, &HashSet::new(), &HashMap::new(), &|_, _| None);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].parts[0].as_str(), out[0].parts.len()), ("grass", LOOSE_ROWS + 2));
    }

    #[test]
    fn one_attach_component_silences_loose() {
        let parts = vec![
            ("a".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            (
                "b".to_string(),
                moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [1.0, 0.0, 0.0]),
            ),
        ];
        let touch = contact_of(&parts).touch;
        let comp: HashMap<String, usize> =
            [("a".to_string(), 0), ("b".to_string(), 0)].into_iter().collect();
        assert!(loose_advisories(&parts, &touch, &HashSet::new(), &comp, &|_, _| None).is_empty());
        // An articulated part on either side is exempt too.
        let artic: HashSet<String> = ["b".to_string()].into_iter().collect();
        assert!(loose_advisories(&parts, &touch, &artic, &HashMap::new(), &|_, _| None).is_empty());
    }

    /// Two named boxes with the geometry `I-SEAM` reads.
    fn seam_case(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> Vec<Advisory> {
        let parts = vec![
            ("host".to_string(), bm_box(a.0, a.1)),
            ("detail".to_string(), bm_box(b.0, b.1)),
        ];
        let boxes = vec![a, b];
        seam_advisories(&parts, &boxes, &HashSet::new(), &HashSet::new())
    }

    #[test]
    fn a_small_pad_hovering_over_a_plate_is_seam() {
        // A 0.01 gap under a 0.3-wide pad: 3.3% of the face scale, inside the band.
        let out = seam_case(
            ([0.0, 0.0, 0.0], [1.0, 1.0, 0.2]),
            ([0.3, 0.3, 0.21], [0.6, 0.6, 0.3]),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "I-SEAM");
        assert_eq!(out[0].parts, vec!["detail".to_string(), "host".to_string()]);
        assert!(out[0].msg.contains("sits 0.0100 apart"));
    }

    #[test]
    fn a_deliberate_standoff_is_not_seam() {
        // A 0.10 gap over the same 0.3-wide pad face — far above the band.
        let out = seam_case(
            ([0.0, 0.0, 0.0], [1.0, 1.0, 0.2]),
            ([0.3, 0.3, 0.3], [0.6, 0.6, 0.4]),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn an_attached_pair_is_not_seam() {
        let a = ([0.0, 0.0, 0.0], [1.0, 1.0, 0.2]);
        let b = ([0.3, 0.3, 0.22], [0.6, 0.6, 0.3]);
        let parts = vec![
            ("host".to_string(), bm_box(a.0, a.1)),
            ("detail".to_string(), bm_box(b.0, b.1)),
        ];
        let related: HashSet<[String; 2]> =
            [["detail".to_string(), "host".to_string()]].into_iter().collect();
        assert!(seam_advisories(&parts, &[a, b], &HashSet::new(), &related).is_empty());
        // An articulated part is the caller's exclusion, and it silences the rule too.
        let artic: HashSet<String> = ["detail".to_string()].into_iter().collect();
        assert!(seam_advisories(&parts, &[a, b], &artic, &HashSet::new()).is_empty());
    }

    #[test]
    fn two_comparable_footprints_a_hair_apart_are_not_seam() {
        // Same-size stacked layers: coincidental adjacency, not a detail on a host.
        let out = seam_case(
            ([0.0, 0.0, 0.0], [1.0, 1.0, 0.2]),
            ([0.0, 0.0, 0.22], [1.0, 1.0, 0.4]),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn a_part_buried_in_another_is_hidden() {
        let outer = bm_box([0.0; 3], [2.0, 2.0, 2.0]);
        let inner = bm_box([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]);
        let parts = vec![("outer".to_string(), outer), ("inner".to_string(), inner)];
        let boxes = vec![
            ([0.0; 3], [2.0, 2.0, 2.0]),
            ([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]),
        ];
        let out = hidden_advisories(&no_rig(), &parts, &solids(&parts), &boxes, &HashSet::new());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "I-HIDDEN");
        assert_eq!(out[0].parts, vec!["inner".to_string()]);
    }

    #[test]
    fn a_part_that_pokes_out_is_not_hidden() {
        let outer = bm_box([0.0; 3], [2.0, 2.0, 2.0]);
        let spike = bm_box([0.5, 0.5, 1.0], [1.5, 1.5, 3.0]);
        let parts = vec![("outer".to_string(), outer), ("spike".to_string(), spike)];
        let boxes = vec![
            ([0.0; 3], [2.0, 2.0, 2.0]),
            ([0.5, 0.5, 1.0], [1.5, 1.5, 3.0]),
        ];
        assert!(hidden_advisories(&no_rig(), &parts, &solids(&parts), &boxes, &HashSet::new()).is_empty());
    }

    /// Each vertex of the rod is in one of the two beams, and the middle of it is in the air.
    #[test]
    fn a_rod_between_two_beams_of_one_part_is_not_hidden() {
        let mut beams = bm_box([-0.07, 0.0, 0.0], [-0.05, 0.1, 1.0]);
        let right = bm_box([0.05, 0.0, 0.0], [0.07, 0.1, 1.0]);
        let n = beams.pos.len() as u32;
        beams.pos.extend(right.pos);
        beams.tris.extend(right.tris.iter().map(|t| t.map(|i| i + n)));
        let hidden = |x0: f64, x1: f64| {
            let (lo, hi) = ([x0, 0.04, 0.4], [x1, 0.06, 0.42]);
            let parts = vec![("beams".to_string(), beams.clone()), ("rod".to_string(), bm_box(lo, hi))];
            let boxes = vec![([-0.07, 0.0, 0.0], [0.07, 0.1, 1.0]), (lo, hi)];
            hidden_advisories(&no_rig(), &parts, &solids(&parts), &boxes, &HashSet::new()).len()
        };
        assert_eq!(hidden(-0.06, 0.06), 0);
        assert_eq!(hidden(0.055, 0.065), 1, "a rod in one beam");
    }

    // ------------------------------------------- the attach-component map --

    #[test]
    fn a_group_hosted_attach_joins_one_component() {
        // `stacked_silo_kit`, reduced: three sub-shapes stacked with
        // `attach middle to:base.top` and `attach roof to:middle.top`. The wire
        // names the GROUP in `attach_parent` (`base`, `middle`), and no part
        // carries either name — the parts are `base::body`, `middle::body`,
        // `roof::body`. All three belong to ONE attach component, so `I-LOOSE`
        // must stay silent on every pair of them.
        let ir = AssetIR::from_wire(
            r#"{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "stacked_silo_kit",
                "parts": [
                  {"id": "base::body", "geo": {"$": "Box"}},
                  {"id": "middle::body", "geo": {"$": "Box"}, "attach_parent": "base"},
                  {"id": "roof::body", "geo": {"$": "Box"}, "attach_parent": "middle"}]}"#,
        )
        .expect("the test wire parses");
        let (related, _artic, comp) = logical_relations(&ir, &[]);
        // The reference's own answer, measured through `_logical_relations`:
        // the host's part `base__body` is NOT related — only the group node
        // `base` is.
        let mut got: Vec<&str> = related.iter().map(String::as_str).collect();
        got.sort_unstable();
        assert_eq!(got, ["base", "middle", "middle__body", "roof", "roof__body"]);
        assert_eq!(comp["middle__body"], comp["roof__body"]);
        assert_eq!(comp["middle__body"], comp["base"]);

        // And the rule that reads the map. `middle__body` and `roof__body` are
        // one component, so `I-LOOSE` stays silent on that pair. The pair
        // `base__body`+`middle__body` still fires: the host's own part is
        // outside the component map on BOTH sides, and the golden agrees.
        let parts = vec![
            ("base__body".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            (
                "middle__body".to_string(),
                moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [0.0, 0.0, 1.0]),
            ),
            (
                "roof__body".to_string(),
                moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [0.0, 0.0, 2.0]),
            ),
        ];
        let touch = contact_of(&parts).touch;
        assert!(touch["base__body"].contains("middle__body"));
        assert!(touch["middle__body"].contains("roof__body"));
        let out = loose_advisories(&parts, &touch, &HashSet::new(), &comp, &|_, _| None);
        let pairs: Vec<Vec<String>> = out.iter().map(|a| a.parts.clone()).collect();
        assert_eq!(
            pairs,
            vec![vec!["base__body".to_string(), "middle__body".to_string()]]
        );
    }

    #[test]
    fn a_group_attached_to_a_part_host_takes_its_edge_too() {
        // `orbital_dock`: every part of `mast_pylon` carries the host `spine`
        // (a PART), and every part of `radar_head` carries `mast_pylon`. The
        // reference's graph holds `mast_pylon -> spine` and
        // `radar_head -> mast_pylon`, so all of it is one component and
        // `I-LOOSE` stays silent across the two groups.
        let ir = AssetIR::from_wire(
            r#"{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "t",
                "parts": [
                  {"id": "spine", "geo": {"$": "Box"}},
                  {"id": "mast_pylon::boom", "geo": {"$": "Box"}, "attach_parent": "spine"},
                  {"id": "mast_pylon::tip_plate", "geo": {"$": "Box"}, "attach_parent": "spine"},
                  {"id": "radar_head::hub", "geo": {"$": "Box"}, "attach_parent": "mast_pylon"},
                  {"id": "radar_head::dish", "geo": {"$": "Box"}, "attach_parent": "mast_pylon"}]}"#,
        )
        .expect("the test wire parses");
        let (_related, _artic, comp) = logical_relations(&ir, &[]);
        assert_eq!(comp["mast_pylon__boom"], comp["radar_head__hub"]);
        assert_eq!(comp["mast_pylon__tip_plate"], comp["radar_head__dish"]);
        assert_eq!(comp["mast_pylon__boom"], comp["spine"]);
    }

    #[test]
    fn a_part_attached_to_another_part_adds_no_group_edge() {
        // Two parts of ONE group attached to two different PARTS must not merge
        // through their group: `attach_parent` gives a node one host, so the
        // reference cannot merge them either.
        let ir = AssetIR::from_wire(
            r#"{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "t",
                "parts": [
                  {"id": "h1", "geo": {"$": "Box"}},
                  {"id": "h2", "geo": {"$": "Box"}},
                  {"id": "g::x", "geo": {"$": "Box"}, "attach_parent": "h1"},
                  {"id": "g::y", "geo": {"$": "Box"}, "attach_parent": "h2"}]}"#,
        )
        .expect("the test wire parses");
        let (related, _artic, comp) = logical_relations(&ir, &[]);
        assert!(!related.contains("g"), "no group edge on a part host");
        assert_ne!(comp["g__x"], comp["g__y"]);
    }

    #[test]
    fn every_namespace_prefix_is_asked_for_its_group_edge() {
        // A group nested two deep still takes its edge: both `a` and `a::b`
        // carry the same host, so both prefixes answer.
        let ir = AssetIR::from_wire(
            r#"{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "t",
                "parts": [
                  {"id": "deck", "geo": {"$": "Box"}},
                  {"id": "a::b::x", "geo": {"$": "Box"}, "attach_parent": "deck"},
                  {"id": "a::b::y", "geo": {"$": "Box"}, "attach_parent": "deck"}]}"#,
        )
        .expect("the test wire parses");
        let mut got = group_attaches(&ir);
        got.sort();
        assert_eq!(
            got,
            vec![
                ("a".to_string(), "deck".to_string()),
                ("a::b".to_string(), "deck".to_string()),
            ]
        );
        // A part of the shape itself has no prefix, so it mints no group edge.
        let ir = AssetIR::from_wire(
            r#"{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "t",
                "parts": [
                  {"id": "deck", "geo": {"$": "Box"}},
                  {"id": "stud", "geo": {"$": "Box"}, "attach_parent": "deck"}]}"#,
        )
        .expect("the test wire parses");
        assert!(group_attaches(&ir).is_empty());
    }

    // ---------------------------------------------------------- W-OVERLAP --

    #[test]
    fn two_boxes_that_interpenetrate_are_overlap() {
        // A 0.3 bite: the upper box sinks 0.3 into the lower one.
        let parts = vec![
            ("lower".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            ("upper".to_string(), bm_box([0.2, 0.2, 0.7], [0.8, 0.8, 1.7])),
        ];
        let diags = vec![dist([0.0; 3], [1.0, 1.0, 1.0]); 2];
        let pairs = overlap_pairs(&Shapes::default(), &parts, &solids(&parts), &diags, &no_artic(), &no_comp());
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].0, "lower");
        assert_eq!(pairs[0].1, "upper");
        assert!(
            (pairs[0].2 - 0.3).abs() < 1e-6,
            "the depth is the 0.3 bite, measured {}",
            pairs[0].2
        );
        let adv = overlap_advisory(&pairs[0]);
        assert_eq!(adv.code, "W-OVERLAP");
        assert_eq!(adv.parts, vec!["lower".to_string(), "upper".to_string()]);
        assert!(adv.msg.contains("'lower' and 'upper' overlap") && adv.msg.contains("~0.3000"));
    }

    #[test]
    fn two_boxes_flush_on_one_face_are_not_overlap() {
        // The whole point of the rule: an attach seat is contact, not
        // interpenetration, and contact is the correct authored relation.
        let parts = vec![
            ("lower".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            ("upper".to_string(), bm_box([0.2, 0.2, 1.0], [0.8, 0.8, 2.0])),
        ];
        let diags = vec![dist([0.0; 3], [1.0, 1.0, 1.0]); 2];
        assert!(overlap_pairs(&Shapes::default(), &parts, &solids(&parts), &diags, &no_artic(), &no_comp()).is_empty());
    }

    /// `hazard_pad_tile`, reduced: a thin bar laid FLUSH on a plate's top face
    /// and OVERHANGING its rim. The two solids only touch, so the depth is 0.
    /// Without the inside gate the plate's own bottom corner reads the bar's
    /// top-face normal across a long lateral offset and reports the plate's
    /// thickness as penetration.
    #[test]
    fn a_bar_flush_on_a_plate_and_over_its_rim_is_not_overlap() {
        let parts = vec![
            ("plate".to_string(), bm_box([0.0, 0.0, 0.0], [1.0, 1.0, 0.104])),
            ("bar".to_string(), bm_box([0.9, 0.4, 0.104], [1.3, 0.6, 0.112])),
        ];
        let diags = vec![dist([0.0; 3], [1.0, 1.0, 0.104]); 2];
        let pairs = overlap_pairs(&Shapes::default(), &parts, &solids(&parts), &diags, &no_artic(), &no_comp());
        assert!(pairs.is_empty(), "flush contact over a rim is depth 0: {pairs:?}");
    }

    /// Clause 2 of the candidate filter, the `softened_console` shape: a part
    /// wholly INSIDE another. The two surfaces never cross, so clause 1 alone
    /// refuses the pair; the island-containment clause admits it and the
    /// unchanged depth measure reports the burial depth.
    #[test]
    fn a_box_wholly_inside_another_is_overlap() {
        let outer = bm_box([0.0; 3], [2.0, 2.0, 2.0]);
        let inner = bm_box([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]);
        let so = solid_of(&outer);
        let si = solid_of(&inner);
        let crossing = so
            .bvh
            .as_ref()
            .expect("outer has triangles")
            .overlaps(&so, si.bvh.as_ref().expect("inner has triangles"), &si);
        assert!(!crossing, "clause 1 sees no surface crossing here");

        let diags = vec![dist([0.0; 3], [2.0, 2.0, 2.0]), dist([0.5; 3], [1.5; 3])];
        let parts = vec![
            ("outer".to_string(), outer.clone()),
            ("inner".to_string(), inner.clone()),
        ];
        let pairs = overlap_pairs(&Shapes::default(), &parts, &solids(&parts), &diags, &no_artic(), &no_comp());
        assert_eq!(pairs.len(), 1, "containment is a candidate: {pairs:?}");
        assert_eq!((pairs[0].0.as_str(), pairs[0].1.as_str()), ("outer", "inner"));
        assert!(
            (pairs[0].2 - 0.5).abs() < 1e-6,
            "the depth is the 0.5 burial, measured {}",
            pairs[0].2
        );

        // SYMMETRIC: the contained part may be either side of the pair.
        let swapped = vec![("inner".to_string(), inner), ("outer".to_string(), outer)];
        let diags = vec![diags[1], diags[0]];
        let pairs2 = overlap_pairs(&Shapes::default(), &swapped, &solids(&swapped), &diags, &no_artic(), &no_comp());
        assert_eq!(pairs2.len(), 1);
        assert!((pairs2[0].2 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn two_boxes_a_long_way_apart_are_not_overlap() {
        let parts = vec![
            ("a".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            (
                "b".to_string(),
                moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [50.0, 0.0, 0.0]),
            ),
        ];
        let diags = vec![dist([0.0; 3], [1.0, 1.0, 1.0]); 2];
        assert!(overlap_pairs(&Shapes::default(), &parts, &solids(&parts), &diags, &no_artic(), &no_comp()).is_empty());
    }

    #[test]
    fn a_bar_through_a_plate_is_overlap_by_the_plate_thickness() {
        // Every vertex of the bar sits outside the plate and every vertex of the
        // plate outside the bar — only the face-interior probes see this one,
        // which is why the probe set tops up inside the faces.
        let plate = bm_box([-4.0, -4.0, -0.5], [4.0, 4.0, 0.5]);
        let bar = bm_box([-0.2, -0.2, -3.0], [0.2, 0.2, 3.0]);
        let parts = vec![("plate".to_string(), plate), ("bar".to_string(), bar)];
        let diags = vec![dist([-4.0, -4.0, -0.5], [4.0, 4.0, 0.5]), dist([-0.2, -0.2, -3.0], [0.2, 0.2, 3.0])];
        let pairs = overlap_pairs(&Shapes::default(), &parts, &solids(&parts), &diags, &no_artic(), &no_comp());
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0].2 > 0.1, "the bar sinks through the plate");
    }

    #[test]
    fn a_vertex_on_a_shared_face_reads_on_and_is_not_hidden() {
        // `boom_crane`, reduced. `boom_section_b` nests inside `boom_section_a`
        // and both start at `x = 0.0`, so four vertices of the inner box lie
        // EXACTLY on the outer box's minimum-`x` face. The law is STRICTLY in,
        // so the part is not hidden — it is one face of it that is visible, and
        // `W-ZFIGHT` is the advisory that names the shared face.
        let outer = bm_box([0.0, 0.0, 0.0], [1.6, 1.0, 1.0]);
        let inner = bm_box([0.0, 0.2, 0.2], [1.2, 0.8, 0.8]);
        let so = solid_of(&outer);
        let shared: Vec<Vec3> = inner.pos.iter().copied().filter(|v| v[0] == 0.0).collect();
        assert_eq!(shared.len(), 4, "the inner box shares four vertices' plane");
        for v in &shared {
            assert_eq!(classify(&so, *v), Side::On, "{v:?} is on the shared face");
        }
        for v in inner.pos.iter().filter(|v| v[0] != 0.0) {
            assert_eq!(classify(&so, *v), Side::In, "{v:?} is strictly inside");
        }
        let parts = vec![
            ("boom_section_a".to_string(), outer.clone()),
            ("boom_section_b".to_string(), inner.clone()),
        ];
        let boxes = vec![aabb(&outer.pos), aabb(&inner.pos)];
        assert!(hidden_advisories(&no_rig(), &parts, &solids(&parts), &boxes, &HashSet::new()).is_empty());
    }

    #[test]
    fn a_vertex_eight_nanometres_off_the_surface_reads_out() {
        // `carousel_lamp`'s deciding vertex sits 8.33e-09 from its host. The
        // classification is exact, not tolerant: that is OUT, not ON.
        let so = solid_of(&bm_box([0.0, 0.0, 0.0], [1.6, 1.0, 1.0]));
        assert_eq!(classify(&so, [-8.33e-9, 0.5, 0.5]), Side::Out);
        // The same distance on the INSIDE is strictly in, not on.
        assert_eq!(classify(&so, [8.33e-9, 0.5, 0.5]), Side::In);
    }

    #[test]
    fn the_on_test_decides_an_edge_and_a_vertex_incidence() {
        // One triangle, tilted so no coordinate of its plane is trivial. A
        // point ON an edge and a point AT a vertex are both on the triangle;
        // a point in the plane but past the edge is not.
        let t = [[0.0, 0.0, 0.0], [2.0, 0.0, 1.0], [0.0, 2.0, 1.0]];
        assert!(tri_carries(t, t[0]), "a vertex");
        assert!(tri_carries(t, t[1]), "a vertex");
        assert!(tri_carries(t, [1.0, 0.0, 0.5]), "the midpoint of an edge");
        assert!(tri_carries(t, [1.0, 1.0, 1.0]), "the midpoint of the far edge");
        assert!(tri_carries(t, [0.5, 0.5, 0.5]), "the interior");
        assert!(!tri_carries(t, [3.0, 0.0, 1.5]), "in the plane, past the edge");
        assert!(!tri_carries(t, [-1.0, 0.0, -0.5]), "in the plane, behind a vertex");
        // One ULP off the plane is off the plane. `1e-300` would not be: it
        // rounds away in the addition itself, which is the reason the test is
        // on the coordinates and not on a distance.
        let ulp = f64::from_bits((0.5f64).to_bits() + 1);
        assert!(!tri_carries(t, [0.5, 0.5, ulp]), "one ULP off the plane");
        // A triangle with NO area carries no surface, even for a point on it.
        let flat = [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [2.0, 2.0, 2.0]];
        assert!(!tri_carries(flat, [1.0, 1.0, 1.0]));
    }

    #[test]
    fn the_exact_orient3d_outranks_the_floating_determinant() {
        // Three points of the `z = 1` plane and a query ONE ULP above it. The
        // filtered determinant of so small an offset falls inside its own
        // error bound; the exact expansion decides it.
        let (a, b, c) = ([0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]);
        assert_eq!(orient3d(a, b, c, [0.25, 0.25, 1.0]), 0.0);
        let up = f64::from_bits((1.0f64).to_bits() + 1);
        let down = f64::from_bits((1.0f64).to_bits() - 1);
        assert!(orient3d(a, b, c, [0.25, 0.25, up]) != 0.0);
        assert!(orient3d(a, b, c, [0.25, 0.25, down]) != 0.0);
        // The sign is antisymmetric in a swap of two rows, exactly.
        let d = [0.25, 0.25, 2.0];
        assert!(orient3d(a, b, c, d) * orient3d(b, a, c, d) < 0.0);
        // Raw coordinates whose DIFFERENCES round: the four points are exactly
        // coplanar and the filtered determinant must not invent a sign.
        let s = 1e-17;
        assert_eq!(
            orient3d([1.0, 1.0, 0.0], [1.0 + s, 1.0, 0.0], [1.0, 1.0 + s, 0.0], [3.0, 4.0, 0.0]),
            0.0
        );
    }

    /// The distance query of the depth measure: the distance to the surface from
    /// either side, and `None` at or under the limit.
    #[test]
    fn the_depth_query_answers_the_distance_beyond_a_limit() {
        let solid = solid_of(&bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        let bvh = solid.bvh.as_ref().expect("a box has triangles");
        for p in [[0.5, 0.5, 0.9], [0.5, 0.5, 1.1]] {
            let d = bvh.depth_beyond(&solid, p, -1.0).expect("a hit");
            assert!((d - 0.1).abs() < 1e-12, "{d}");
            assert_eq!(bvh.depth_beyond(&solid, p, 0.05), Some(d));
            assert_eq!(bvh.depth_beyond(&solid, p, 0.11), None);
        }
        // On the surface: a distance of 0 is an answer only below a limit of 0.
        assert_eq!(bvh.depth_beyond(&solid, [0.5, 0.5, 1.0], -1.0), Some(0.0));
        assert_eq!(bvh.depth_beyond(&solid, [0.5, 0.5, 1.0], 0.0), None);
    }

    /// `depth(a, b)` of the section note, over two whole meshes.
    fn depth_of(a: &Mesh, b: &Mesh) -> f64 {
        let (sa, sb) = (solid_of(a), solid_of(b));
        let (ba, bb) = (
            sa.bvh.as_ref().expect("a triangle"),
            sb.bvh.as_ref().expect("a triangle"),
        );
        let (band_a, band_b) = ba.overlap_bands(&sa, bb, &sb);
        overlap_depth(&sa, &sb, &band_a, 0.0, &|_| false)
            .max(overlap_depth(&sb, &sa, &band_b, 0.0, &|_| false))
    }

    /// PROPERTY 3 — flush contact measures EXACTLY zero, on the shared face and
    /// on a box sunk flush into a bigger one. The docstring's law is a theorem
    /// of the measure, not a threshold that happens to hide it.
    #[test]
    fn flush_contact_measures_exactly_zero() {
        // Two boxes that share the plane `z = 1`.
        let a = bm_box([0.0; 3], [1.0, 1.0, 1.0]);
        let b = bm_box([0.0, 0.0, 1.0], [1.0, 1.0, 2.0]);
        assert_eq!(depth_of(&a, &b), 0.0);
        // A small box seated flush INSIDE a face of a bigger one: four vertices
        // on the shared face, four outside, no common interior.
        let host = bm_box([0.0; 3], [4.0, 4.0, 1.0]);
        let stud = bm_box([1.0, 1.0, 1.0], [2.0, 2.0, 2.0]);
        assert_eq!(depth_of(&host, &stud), 0.0);
    }

    /// PROPERTY 4 — a bar piercing a plate has NO vertex of either inside the
    /// other, so the vertex term alone reads 0 and the pair is the named blind
    /// spot. The midpoint term measures it: the deepest candidate is the
    /// plate's own face chord on the bar's axis, half the bar's width from the
    /// bar's wall.
    #[test]
    fn a_bar_through_a_plate_is_not_the_vertex_measure_blind_spot() {
        let plate = bm_box([-5.0, -5.0, 0.0], [5.0, 5.0, 0.4]);
        // The bar spans z from -2 to 2, so neither end is inside the plate and
        // the plate's corners are far outside the bar.
        let bar = bm_box([-0.5, -0.5, -2.0], [0.5, 0.5, 2.0]);
        let (sp, sb) = (solid_of(&plate), solid_of(&bar));
        for &v in &sb.verts {
            assert_ne!(classify(&sp, v), Side::In, "no bar vertex inside the plate");
        }
        for &v in &sp.verts {
            assert_ne!(classify(&sb, v), Side::In, "no plate vertex inside the bar");
        }
        let d = depth_of(&plate, &bar);
        // Half the bar's 1.0 width. The bar's own side edges reach 0.2 into the
        // plate — half its thickness — and the measure takes the deeper of the
        // two directions, which is the plate's chord inside the bar.
        assert!((d - 0.5).abs() < 1e-9, "half the bar's width, got {d}");
    }

    /// PROPERTY 2 — the measure is CONTINUOUS in the geometry. A box lifted from
    /// one f32 step below a flush seat to one step above moves the depth by
    /// about that step, never from 0 to a scale length.
    #[test]
    fn the_measure_is_continuous_across_a_flush_seat() {
        let host = bm_box([0.0; 3], [4.0, 4.0, 1.0]);
        let step = f64::from(f32::EPSILON); // 2⁻²³, the f32 mantissa step
        for k in [-4.0, -1.0, 0.0, 1.0, 4.0] {
            let stud = bm_box([1.0, 1.0, 1.0 - k * step], [2.0, 2.0, 2.0]);
            let d = depth_of(&host, &stud);
            assert!(d <= 4.0 * step, "k = {k} measured {d}");
        }
    }

    /// PROPERTY 1 — the measure is ORDER-FREE. Reversing the vertex and triangle
    /// order of both meshes names the same sets, so it gives the same number.
    #[test]
    fn the_measure_does_not_read_the_vertex_order() {
        let host = bm_box([0.0; 3], [4.0, 4.0, 1.0]);
        let stud = bm_box([1.0, 1.0, 0.7], [2.0, 2.0, 2.0]);
        let straight = depth_of(&host, &stud);
        assert!(straight > 0.29 && straight < 0.31, "0.3 deep, got {straight}");
        let flip = |m: &Mesh| {
            let n = m.pos.len() as u32;
            let mut out = m.clone();
            out.pos.reverse();
            out.tris = m
                .tris
                .iter()
                .rev()
                .map(|t| [n - 1 - t[0], n - 1 - t[1], n - 1 - t[2]])
                .collect();
            out
        };
        assert_eq!(straight, depth_of(&flip(&host), &flip(&stud)));
    }

    /// The empty relation maps — an asset with no `attach` and no joint, which
    /// is what a bare two-mesh probe is. `W-OVERLAP` asks unrelated pairs only,
    /// and these say every pair is unrelated.
    fn no_artic() -> HashSet<String> {
        HashSet::new()
    }
    fn no_comp() -> HashMap<String, usize> {
        HashMap::new()
    }

    /// Two meshes as one triangle soup — a stamp that dropped its copy in place.
    fn concat(mut a: Mesh, b: Mesh) -> Mesh {
        let base = a.pos.len() as u32;
        a.pos.extend(b.pos);
        a.tris.extend(b.tris.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
        a
    }

    // ------------------------------------------------------ the finish codes --

    /// A wire with one part per name and the finish manifest under test.
    fn ir_finished(parts: &[&str], finishes: &str) -> AssetIR {
        let ps: Vec<String> = parts
            .iter()
            .map(|n| format!(r#"{{"id": "{n}", "geo": {{"$": "Box"}}}}"#))
            .collect();
        AssetIR::from_wire(&format!(
            r#"{{"aitna_ir": 10, "aitna_ir_minor": 0, "shape": "t",
                 "parts": [{}], "finishes": [{finishes}]}}"#,
            ps.join(",")
        ))
        .expect("the test wire parses")
    }

    /// The `(parts, locals)` pair `finish_advisories` takes.
    type PartPair = (Vec<(String, Mesh)>, Vec<(usize, Mesh)>);

    /// `(parts, locals)` for one named part with one mesh.
    fn one_part(name: &str, mesh: Mesh) -> PartPair {
        (vec![(name.to_string(), mesh.clone())], vec![(0, mesh)])
    }

    #[test]
    fn one_flat_face_is_one_component() {
        let m = bm_box([0.0; 3], [1.0, 1.0, 1.0]);
        let top = crate::select::on_plane(
            &m,
            [0.5, 0.5, 1.0],
            [0.0, 0.0, 1.0],
            crate::select::NORMAL_TOL_DEG,
        );
        assert!(top.len() >= 2, "a square face is at least two triangles");
        assert_eq!(face_components(&m, &top), 1);
    }

    #[test]
    fn two_disjoint_coplanar_faces_are_two_components() {
        let m = concat(
            bm_box([0.0; 3], [1.0, 1.0, 1.0]),
            moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [3.0, 0.0, 0.0]),
        );
        let top = crate::select::on_plane(
            &m,
            [0.5, 0.5, 1.0],
            [0.0, 0.0, 1.0],
            crate::select::NORMAL_TOL_DEG,
        );
        assert_eq!(face_components(&m, &top), 2);
    }

    #[test]
    fn a_planar_finish_over_two_tabs_is_finish_ambiguous() {
        let m = concat(
            bm_box([0.0; 3], [1.0, 1.0, 1.0]),
            moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [3.0, 0.0, 0.0]),
        );
        let (parts, locals) = one_part("plate", m);
        let ir = ir_finished(
            &["plate"],
            r#"{"specificity": 3, "material": {"color": [1,0,0]},
                "target": ["region", "plate",
                           {"kind": "planarplane", "point": [0.5, 0.5, 1.0],
                            "normal": [0, 0, 1]}]}"#,
        );
        let fin = finish_advisories(&ir, &parts, &locals);
        assert!(fin.errors.is_empty());
        assert_eq!(fin.components, vec![("plate".to_string(), 2)]);
        assert_eq!(fin.advisories.len(), 1);
        assert_eq!(fin.advisories[0].code, "W-FINISH-AMBIGUOUS");
        assert_eq!(fin.advisories[0].parts, vec!["plate".to_string()]);
        assert!(fin.advisories[0].msg.contains("matched 2 disjoint faces"));
    }

    #[test]
    fn a_planar_finish_on_one_face_is_silent() {
        let (parts, locals) = one_part("plate", bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        let ir = ir_finished(
            &["plate"],
            r#"{"specificity": 3, "material": {"color": [1,0,0]},
                "target": ["region", "plate",
                           {"kind": "planarplane", "point": [0.5, 0.5, 1.0],
                            "normal": [0, 0, 1]}]}"#,
        );
        let fin = finish_advisories(&ir, &parts, &locals);
        assert_eq!(fin.components, vec![("plate".to_string(), 1)]);
        assert!(fin.advisories.is_empty());
    }

    /// A crossing that the gate accepts is reported, with its depth and volume.
    #[test]
    fn an_accepted_crossing_states_its_size() {
        let row = |depth: f64, noise: bool| SelfCrossing {
            part: "hull".into(), pairs: 2, depth, volume_bound: 3.5e-7, noise,
        };
        let a = self_cross_advisories(&[row(2.5e-3, false), row(4e-9, true)]);
        assert_eq!(a[0].code, "W-SELF-CROSS");
        assert_eq!(a[1].code, "I-SELF-CROSS");
        assert!(a[0].msg.contains("depth 2.50e-3, volume at most 3.50e-7, 2 triangle"), "{}", a[0].msg);
        assert!(a[1].msg.contains("depth 4.00e-9"), "{}", a[1].msg);
    }

    /// The whole path: one rounding-level crossing of the corpus reaches the
    /// review and its JSON as a suggestion, and a plain union gives no row.
    #[test]
    fn a_rounding_crossing_of_the_corpus_is_a_suggestion() {
        let src = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/corpus/eval__programs__crane_trolley.aitna"
        ))
        .unwrap();
        let r = coverage::tests::run(&src, Tier::Standard, false);
        let row = r.self_crossings.iter().find(|c| c.part == "hoist_unit").expect("the row");
        assert!(row.noise && row.depth > 0.0 && row.depth < 1e-6, "{row:?}");
        assert!(r.advisories.iter().any(|a| a.code == "I-SELF-CROSS"));
        assert!(!r.advisories.iter().any(|a| a.code == "W-SELF-CROSS"));
        let plain = coverage::tests::run(
            "p = shape {\n  part a = cube(1) ∪ (cube(1) |> move((0.5, 0.5, 0.5)))\n}\n",
            Tier::Standard,
            false,
        );
        assert!(plain.self_crossings.is_empty());
    }

    /// A crossing above the rounding limit, from a real program: the two cones share
    /// a base plane, each operand carries the turn, and the kernel cuts that plane
    /// into slivers (AUTHORING_ISSUES, AF-57). The part builds and the review warns.
    #[test]
    fn a_sliver_crossing_of_a_real_part_is_a_warning() {
        let r = coverage::tests::run(
            "x = shape {\n  \
             let a = (cone(0.075, 0.1, 0.02) |> move((0, 0, -0.05))) |> roty(-0.9)\n  \
             let b = (cone(0.07, 0.094, 0.0144) |> move((0, 0, -0.053))) |> roty(-0.9)\n  \
             part shade = a ∖ b\n}\n",
            Tier::Standard,
            false,
        );
        let row = r.self_crossings.iter().find(|c| c.part == "shade").expect("the row");
        assert!(!row.noise && row.depth < 1e-5 && row.volume_bound > 0.0, "{row:?}");
        let w = r.advisories.iter().find(|a| a.code == "W-SELF-CROSS").expect("the warning");
        assert!(w.msg.contains("depth ") && w.msg.contains("volume at most "), "{}", w.msg);
    }

    /// A crossing that ONLY an operand has: the last boolean cuts the slivers of the
    /// program above away, so the finished part is clean. The review must measure the
    /// operands for this row, and no program of the corpus needs that.
    #[test]
    fn a_crossing_that_only_an_operand_has_is_reported() {
        let part = |last: &str| {
            format!(
                "x = shape {{\n  \
                 let a = (cone(0.075, 0.1, 0.02) |> move((0, 0, -0.05))) |> roty(-0.9)\n  \
                 let b = (cone(0.07, 0.094, 0.0144) |> move((0, 0, -0.053))) |> roty(-0.9)\n  \
                 let floor = (cube(0.4) |> move((0, 0, -0.25))) |> roty(-0.9)\n  \
                 part shade = {last}\n}}\n"
            )
        };
        let src = part("(a ∖ b) ∖ floor");
        let program = crate::parse(&src).unwrap();
        let crate::ast::StmtKind::Shape { name, body } = &program[0].kind else {
            panic!("the program is one shape");
        };
        let built =
            crate::compile::compile_static(name, body, &src, None, &BTreeMap::new(), &program)
                .unwrap();
        let mesh = crate::realize::realize_value(&built.parts[0].geo).unwrap().unwrap();
        assert!(crate::csg::crossing(&mesh).is_none(), "the finished part must be clean");
        assert!(crate::csg::take_admitted_crossing().is_none(), "a build does not measure");
        let r = coverage::tests::run(&src, Tier::Standard, false);
        assert!(r.self_crossings.iter().any(|c| c.part == "shade"), "{:?}", r.self_crossings);
        assert!(r.advisories.iter().any(|a| a.code == "W-SELF-CROSS"));
    }

    #[test]
    fn an_off_axis_normal_is_finish_empty() {
        let (parts, locals) = one_part("plate", bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        let ir = ir_finished(
            &["plate"],
            r#"{"specificity": 3, "material": {"color": [1,0,0]},
                "target": ["region", "plate",
                           {"kind": "normal", "normal": [1, 1, 0]}]}"#,
        );
        let fin = finish_advisories(&ir, &parts, &locals);
        assert!(fin.errors.is_empty());
        assert_eq!(fin.advisories.len(), 1);
        let a = &fin.advisories[0];
        assert_eq!(a.code, "W-FINISH-EMPTY");
        assert_eq!(a.parts, vec!["plate".to_string()]);
        assert!(a.msg.contains("the normal region of 'plate' matched no faces"));
        assert!(a.msg.contains("OFF-AXIS"));
    }

    #[test]
    fn a_refused_selector_answers_nothing_rather_than_an_empty_match() {
        let (parts, locals) = one_part("rail", bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        let ir = ir_finished(
            &["rail"],
            r#"{"specificity": 3, "material": {"color": [1,0,0]},
                "target": ["region", "rail", {"kind": "provenance",
                           "geo": {"$": "MeshData", "verts": [], "faces": []}}]}"#,
        );
        let fin = finish_advisories(&ir, &parts, &locals);
        assert!(fin.advisories.is_empty(), "a refusal is not an authoring defect");
        assert_eq!(fin.errors.len(), 1);
        assert!(fin.errors["rail"].contains("relief"));
    }

    #[test]
    fn a_whole_part_finish_never_reaches_the_miss_list() {
        let (parts, locals) = one_part("plate", bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        let ir = ir_finished(
            &["plate"],
            r#"{"specificity": 1, "material": {"color": [1,0,0]},
                "target": ["part", "plate"]}"#,
        );
        let fin = finish_advisories(&ir, &parts, &locals);
        assert!(fin.advisories.is_empty() && fin.errors.is_empty()
                && fin.components.is_empty());
    }

    #[test]
    fn triangles_that_cross_intersect() {
        let a = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let b = [[0.2, 0.2, -1.0], [0.2, 0.2, 1.0], [0.6, 0.4, 1.0]];
        assert!(tri_tri_intersect(a, b));
        let far = [[9.0, 9.0, -1.0], [9.0, 9.0, 1.0], [9.6, 9.4, 1.0]];
        assert!(!tri_tri_intersect(a, far));
    }
}
