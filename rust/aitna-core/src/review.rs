//! The build-time GEOMETRY REVIEW (`B-*`) — the Rust port of the ladder in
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
//! | `B-EMPTY` | all | `realize.py::empty_advisories` |
//! | `B-FLOAT` | all | `render.py::relation_advisories` |
//! | `B-ZFIGHT` | all | `realize.py::zfight_advisories` + `_doubled_face_advisories` |
//! | `B-SEAT-APPROX` | all | `render.py::seat_approx_advisories` |
//! | `B-DROP` | all | `ide_worker.py` (the `EVAL_SKIPS` loop) |
//! | `B-SEAT` | standard | `realize.py::seat_advisories` |
//! | `B-LOOSE` | animation | `render.py::relation_advisories` (its `intensive` half) |
//! | `B-SEAM` | animation | `realize.py::seam_advisories` |
//! | `B-HIDDEN` | animation | `realize.py::hidden_advisories` |
//! | `B-FINISH-EMPTY` | all | `render.py::apply_finishes` (the miss list) |
//! | `B-FINISH-AMBIGUOUS` | all | `render.py::apply_finishes` + `_face_components` |
//!
//! The remaining 5 codes of the ladder stay in the Blender back end. The
//! differential instrument that grades this port is
//! `grammar_freeze/geo_review_equiv.py`; its Blender side is
//! `tools/dump_review.py`.
//!
//! # The contact analysis, and where it can differ from the reference
//!
//! `B-FLOAT` reads the GEOMETRIC contact graph, which the reference builds in
//! `render.py::_contact_analysis`. Two parts touch when any ISLAND of one and
//! any island of the other either intersect (a triangle of each crosses the
//! other) or come within `eps` — the reference's own contact tolerance,
//! `max(1e-4, 0.003 · ‖scene AABB diagonal‖)`.
//!
//! Three constants are the reference's, copied because they decide the verdict:
//! that `eps`, the island cap [`ISLAND_CAP`] (above it the reference reports NO
//! contact at all, so every unrelated part reads as floating), and the
//! vertex-to-face direction of the near test.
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
//! # The world bounding box `B-SEAT`, `B-SEAM` and `B-HIDDEN` read
//!
//! The reference's `realize.py::_world_bbox` is NOT the tight world AABB of the
//! surface. It transforms the eight corners of Blender's LOCAL `bound_box` and
//! takes the AABB of those, so a rotated part gets the box of its rotated local
//! box. The port reproduces exactly that: [`realize_parts`] takes the local AABB
//! of each realized mesh, transforms its eight corners by the part's rest world
//! matrix, and boxes the result. The two agree at every rest pose, and both
//! answers stay triangulation-invariant, which is what the recipe asks for.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ast::Stmt;
use crate::exact2d::{coincident_region, face_plane, plane_normal, PlaneKey};
use crate::ir::AssetIR;
use crate::mat4::Vec3;
use crate::realize::{realize_value, rest_part_worlds, Mesh};
use crate::seat_declines::SeatDecline;
use crate::synthesize::point_tri_dist2;

/// The reference's island cap (`render.py::_contact_analysis`, `cap=600`).
/// Above it the reference returns an EMPTY contact graph, which makes every
/// unrelated part read as floating. Reproduced exactly: it is a verdict, not an
/// optimization.
pub const ISLAND_CAP: usize = 600;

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
}

/// One advisory. `parts` is the advisory's SUBJECT set, which is what the
/// differential grades; `msg` is prose for an author and is not graded.
#[derive(Clone, Debug, PartialEq)]
pub struct Advisory {
    pub code: String,
    pub parts: Vec<String>,
    pub msg: String,
}

/// The review of one asset, plus the measurements a differential needs to tell a
/// rule divergence from a realizer divergence.
#[derive(Clone, Debug, Default)]
pub struct Review {
    /// The advisories, sorted by `(code, parts)`.
    pub advisories: Vec<Advisory>,
    /// The parts that realized to a mesh, in IR order, under the reference's
    /// object naming (`::` becomes `__`).
    pub parts: Vec<String>,
    /// `part -> the realizer's refusal`, for a part the port cannot build. The
    /// differential must EXCUSE such a part rather than read its silence as a
    /// clean bill.
    pub part_errors: BTreeMap<String, String>,
    /// `part -> the finish resolver's refusal`, for a finish construct this
    /// port declines to resolve. It excuses the `B-FINISH-*` codes on that
    /// asset and nothing else — the geometry codes read no finish.
    pub finish_errors: BTreeMap<String, String>,
    /// `(finish subject, disjoint component count)` for every `planar` region
    /// finish that painted. The reference counts components over Blender
    /// POLYGONS and the port over welded triangles, so the number is reported
    /// for the differential to grade rather than left inside a verdict.
    pub finish_components: Vec<(String, usize)>,
    /// The island count the contact analysis measured.
    pub islands: usize,
    /// Whether the island count passed [`ISLAND_CAP`], which empties the contact
    /// graph.
    pub islands_capped: bool,
}

/// The reference's object name for an IR part id — `render.build` flattens the
/// namespace separator (`realize_parts` in `aitna-cli` makes the same map).
fn obj_name(id: &str) -> String {
    id.replace("::", "__")
}

/// Realize every part of `ir` into WORLD space at the rest pose, exactly as
/// `aitna realize --json` does.
///
/// The third return is the reference's `_world_bbox` per part, in the same
/// order — see the module docstring for why it is not the tight world AABB.
///
/// The fourth return is the LOCAL mesh of each part, with the part's index in
/// `ir.parts`, and it is empty unless `want_local` asks for it. `B-FINISH-*`
/// needs it: `render.py::apply_finishes` runs BEFORE the rig poses anything, so
/// every finish selector resolves in the part's own frame. The clone is paid for
/// only by an asset that carries a side or region finish.
#[allow(clippy::type_complexity)]
fn realize_parts(
    ir: &AssetIR,
    want_local: bool,
) -> (
    Vec<(String, Mesh)>,
    BTreeMap<String, String>,
    Vec<(Vec3, Vec3)>,
    Vec<(usize, Mesh)>,
) {
    use crate::rigmath::{Joint, JointKind};

    let joints: Vec<Joint> = ir
        .joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: vec3_or_zero(&j.pivot),
            axis: vec3_or_zero(&j.axis),
            path_pieces: j.path_pieces.clone(),
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
        .collect();
    let worlds = rest_part_worlds(&joints, &owner);

    let mut out = Vec::with_capacity(ir.parts.len());
    let mut boxes = Vec::with_capacity(ir.parts.len());
    let mut locals = Vec::new();
    let mut errs = BTreeMap::new();
    for (pi, p) in ir.parts.iter().enumerate() {
        let name = obj_name(&p.id);
        let realized =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| realize_value(&p.geo)));
        let mut mesh = match realized {
            Ok(Ok(Some(m))) => m,
            // No mesh of its own (a bare Path/Edges value) — the reference emits
            // no object for it either, so it is not a part of the review.
            Ok(Ok(None)) => continue,
            Ok(Err(msg)) => {
                errs.insert(name, msg);
                continue;
            }
            Err(panic) => {
                errs.insert(name, "panic in the realizer".to_string());
                let _ = panic;
                continue;
            }
        };
        if want_local {
            locals.push((pi, mesh.clone()));
        }
        // The reference's `_world_bbox`: the LOCAL bound box, cornered, moved,
        // then boxed again.
        let (llo, lhi) = aabb(&mesh.pos);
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
        out.push((name, mesh));
    }
    (out, errs, boxes, locals)
}

fn vec3_or_zero(v: &[f64]) -> Vec3 {
    [
        v.first().copied().unwrap_or(0.0),
        v.get(1).copied().unwrap_or(0.0),
        v.get(2).copied().unwrap_or(0.0),
    ]
}

// ---------------------------------------------------------------- B-EMPTY --

/// `B-EMPTY` — a part that realized to NO geometry. The reference reads
/// `len(mesh.vertices) == 0` on the built object; the port reads the same
/// property of the realized mesh.
fn empty_advisories(parts: &[(String, Mesh)]) -> Vec<Advisory> {
    parts
        .iter()
        .filter(|(_, m)| m.pos.is_empty())
        .map(|(name, _)| Advisory {
            code: "B-EMPTY".into(),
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
    /// The part this island belongs to.
    owner: usize,
    /// A triangle BVH, absent when the island carries no triangle.
    bvh: Option<Bvh>,
}

/// Split one part's mesh into islands. Vertices are welded by POSITION first
/// (see the module docstring), then joined through every triangle edge.
fn islands_of(mesh: &Mesh, owner: usize) -> Vec<Island> {
    let n = mesh.pos.len();
    if n == 0 {
        return Vec::new();
    }
    let (lo, hi) = aabb(&mesh.pos);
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
    for (i, &p) in mesh.pos.iter().enumerate() {
        let k = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let nk = [k[0] + dx, k[1] + dy, k[2] + dz];
                    if let Some(bucket) = grid.get(&nk) {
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
    // Then the reference's own rule: vertices joined by an EDGE share an island.
    for t in &mesh.tris {
        uf.union(t[0] as usize, t[1] as usize);
        uf.union(t[1] as usize, t[2] as usize);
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
        let verts: Vec<Vec3> = gis.iter().map(|&gi| mesh.pos[gi]).collect();
        let mut tris = Vec::new();
        for t in &mesh.tris {
            let a = t[0] as usize;
            if !local.contains_key(&a) {
                continue;
            }
            tris.push([local[&a], local[&(t[1] as usize)], local[&(t[2] as usize)]]);
        }
        let (lo, hi) = aabb(&verts);
        let bvh = Bvh::build(&verts, &tris);
        out.push(Island { verts, tris, lo, hi, owner, bvh });
    }
    out
}

/// `part -> the OTHER parts it touches`, the reference's
/// `_contact_analysis()["part_touch"]`, plus the island count and whether the
/// cap emptied the graph.
fn contact_analysis(parts: &[(String, Mesh)]) -> (HashMap<String, HashSet<String>>, usize, bool) {
    let mut islands: Vec<Island> = Vec::new();
    for (i, (_, mesh)) in parts.iter().enumerate() {
        islands.extend(islands_of(mesh, i));
    }
    let n = islands.len();
    let mut touch: HashMap<String, HashSet<String>> = HashMap::new();
    if n <= 1 {
        return (touch, n, false);
    }
    if n > ISLAND_CAP {
        return (touch, n, true);
    }
    let lo = fold3(&islands, |i| i.lo, f64::min);
    let hi = fold3(&islands, |i| i.hi, f64::max);
    let eps = CONTACT_EPS_FLOOR.max(CONTACT_EPS_REL * dist(lo, hi));

    for i in 0..n {
        for j in (i + 1)..n {
            if islands[i].owner == islands[j].owner {
                // Same part: the reference unions them for the piece count, which
                // `B-FLOAT` never reads. A part cannot touch itself.
                continue;
            }
            if !aabb_touch(&islands[i], &islands[j], eps) {
                continue;
            }
            if !surfaces_touch(&islands[i], &islands[j], eps) {
                continue;
            }
            let (a, b) = (parts[islands[i].owner].0.clone(), parts[islands[j].owner].0.clone());
            touch.entry(a.clone()).or_default().insert(b.clone());
            touch.entry(b).or_default().insert(a);
        }
    }
    (touch, n, false)
}

fn aabb_touch(a: &Island, b: &Island, eps: f64) -> bool {
    (0..3).all(|d| a.lo[d] - eps <= b.hi[d] && b.lo[d] - eps <= a.hi[d])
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

// ---------------------------------------------------------------- B-FLOAT --

/// The LOGICAL relation graph the review reads: the parts in ANY attach edge,
/// and the parts a joint drives. Mirrors `render.py::_logical_relations` — the
/// assembly graph's `attach_parent` (which the IR carries per part), widened by
/// the two "rides on" edges of AF-2: a `let`-hosted attach target and a
/// surface-mounted stamping bank.
///
/// The third return is the reference's `comp`: the attach-CONNECTED component
/// of each related part, from a union-find over the same edge set. Two parts in
/// one component are related through a common host, which is what makes
/// `B-LOOSE` stay silent on them. A part in NO edge is absent from the map,
/// exactly as it is absent from the reference's `parent` dict.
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

/// `B-FLOAT` — a part that touches no other part and carries no attach or joint.
/// A lone single-part shape is exempt, and an articulated part belongs to the
/// rig (`B-CARRY` owns it).
fn float_advisories(
    parts: &[(String, Mesh)],
    touch: &HashMap<String, HashSet<String>>,
    related: &HashSet<String>,
    artic: &HashSet<String>,
) -> Vec<Advisory> {
    if parts.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (name, _) in parts {
        if artic.contains(name) || related.contains(name) {
            continue;
        }
        if touch.get(name).is_some_and(|s| !s.is_empty()) {
            continue;
        }
        out.push(Advisory {
            code: "B-FLOAT".into(),
            parts: vec![name.clone()],
            msg: format!(
                "part '{name}' touches no other part and has no attach/joint — it floats \
                 free; `attach` it to a host (or leave it if it is deliberately a separate \
                 piece)"
            ),
        });
    }
    out
}

// --------------------------------------------------------------- B-ZFIGHT --
//
// `B-ZFIGHT` is TWO rules with one geometric signal, and the standard tier runs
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
// for the algorithm; the two rulings it implements are DECISIONS, "B-ZFIGHT
// coplanarity is an exact predicate; the rounded key is a filter" and
// "B-ZFIGHT exposure reads the exact coincident region, not one probe per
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
fn world_faces(mesh: &Mesh) -> Vec<Face> {
    let mut out = Vec::with_capacity(mesh.tris.len());
    for t in &mesh.tris {
        let tri = [
            mesh.pos[t[0] as usize],
            mesh.pos[t[1] as usize],
            mesh.pos[t[2] as usize],
        ];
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

/// The whole mesh as one [`Island`], for the ray-parity test. No island split:
/// `_inside` casts against the object's WHOLE mesh.
fn solid_of(mesh: &Mesh) -> Island {
    let verts = mesh.pos.clone();
    let tris: Vec<[usize; 3]> = mesh
        .tris
        .iter()
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .collect();
    let (lo, hi) = aabb(&verts);
    let bvh = Bvh::build(&verts, &tris);
    Island { verts, tris, lo, hi, owner: 0, bvh }
}

/// `render.py::_inside` — ray parity. Cast `+Z` from `p`, count the hits,
/// restarting [`ZF_RAY_STEP`] past each one, at most [`ZF_RAY_HITS`] times.
///
/// The restart step is normative. Two coincident faces sit closer together than
/// the step, so the walk counts them as ONE crossing — without that, a doubled
/// face would flip the parity and read as air.
///
/// The reference casts along the object's LOCAL `+Z` and this port along the
/// world `+Z`. Parity does not depend on the direction, so the two agree except
/// where a ray grazes an edge; the direction is not part of the claim.
fn inside(solid: &Island, p: Vec3) -> bool {
    let Some(bvh) = &solid.bvh else { return false };
    let d = [0.0, 0.0, 1.0];
    let mut cur = p;
    let mut hits = 0usize;
    for _ in 0..ZF_RAY_HITS {
        let Some(t) = bvh.ray_hit(solid, cur, d) else { break };
        hits += 1;
        cur = [cur[0] + d[0] * t, cur[1] + d[1] * t, cur[2] + d[2] * t];
        cur[2] += ZF_RAY_STEP;
    }
    hits % 2 == 1
}

/// `B-ZFIGHT` — both faces of the rule. Returns the advisories in no particular
/// order; the driver sorts.
fn zfight_advisories(parts: &[(String, Mesh)]) -> Vec<Advisory> {
    let faces: Vec<Vec<Face>> = parts.iter().map(|(_, m)| world_faces(m)).collect();
    let solids: Vec<Island> = parts.iter().map(|(_, m)| solid_of(m)).collect();
    let mut out = cross_part_zfight(parts, &faces, &solids);
    out.extend(doubled_face_advisories(parts, &faces, &solids));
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
    solids: &[Island],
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
                if seen.contains(&(pa, pb)) {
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
                let off = n[0] * hit[0] + n[1] * hit[1] + n[2] * hit[2];
                out.push(Advisory {
                    code: "B-ZFIGHT".into(),
                    parts: pair.to_vec(),
                    msg: format!(
                        "parts '{}' and '{}' have coincident coplanar faces exposed to \
                         view — they will z-fight. The shared plane faces ({:.3}, {:.3}, \
                         {:.3}) at offset {:.4}, over {:.5} of shared area. Offset one by \
                         a hair, merge them, or trim with a boolean.",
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
    solids: &[Island],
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
                code: "B-ZFIGHT".into(),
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

// --------------------------------------------------------- B-SEAT-APPROX --

/// `B-SEAT-APPROX` — the depth law declined to compute a seat's inset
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
                code: "B-SEAT-APPROX".into(),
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

// ----------------------------------------------------------------- B-DROP --

/// `B-DROP` — a part the evaluator dropped, so it never reached the mesh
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
            code: "B-DROP".into(),
            parts: vec![part.clone()],
            msg: format!("part '{part}' dropped at eval — {note}"),
        })
        .collect()
}

// ----------------------------------------------------------------- B-SEAT --

/// `B-SEAT` — a hinge subject whose pivot lies OUTSIDE its own bounds by more
/// than half its box diagonal (`realize.py::seat_advisories`). A joint
/// ANNOTATES placement; it does not move a part, so the author who expected it
/// to gets a part left where it was authored, orbiting a distant anchor.
///
/// The measurement is the reference's exactly: the distance from the pivot to
/// the part's world bounding box (zero inside it), against half the box
/// diagonal. Both terms read the box of the module docstring, so the predicate
/// is triangulation-invariant.
///
/// The TIER GATE is the reference's too, and it is not on this rule — it is on
/// the joint list. `render.py::geo_review` narrows the joints to the ANIMATED
/// ones below the animation tier, so the standard rung asks the question only
/// of a hinge some `animate` channel drives. Above it, every hinge is asked.
fn seat_advisories(
    ir: &AssetIR,
    parts: &[(String, Mesh)],
    boxes: &[(Vec3, Vec3)],
    tier: Tier,
) -> Vec<Advisory> {
    let index: HashMap<&str, usize> = parts
        .iter()
        .enumerate()
        .map(|(i, (n, _))| (n.as_str(), i))
        .collect();
    let chan: HashSet<&str> = ir.channels.iter().map(|c| c.name.as_str()).collect();
    let mut out = Vec::new();
    for j in &ir.joints {
        if j.kind != "hinge" {
            continue;
        }
        if tier < Tier::Animation {
            let driven = chan.contains(j.id.as_str())
                || j.dof.as_deref().is_some_and(|d| chan.contains(d));
            if !driven {
                continue;
            }
        }
        let Some(part) = j.part.as_deref().map(obj_name) else {
            continue;
        };
        let Some(&pi) = index.get(part.as_str()) else {
            continue;
        };
        let (lo, hi) = boxes[pi];
        let piv = vec3_or_zero(&j.pivot);
        let diag = dist(lo, hi);
        let diag = if diag == 0.0 { 1e-9 } else { diag };
        let mut sq = 0.0;
        for d in 0..3 {
            let g = (lo[d] - piv[d]).max(0.0).max(piv[d] - hi[d]);
            sq += g * g;
        }
        let d = sq.sqrt();
        if d > diag * 0.5 {
            let name = &j.id;
            out.push(Advisory {
                code: "B-SEAT".into(),
                parts: vec![part.clone()],
                msg: format!(
                    "joint '{name}' pivots '{part}' about an anchor {d:.2} away from the \
                     part (outside its bounds) and the part carries no seat — joints \
                     ANNOTATE placement, they don't move parts. To place it at the anchor, \
                     mount it (`{} {part} to:<anchor> by:<port>`) or author the part AT its \
                     pivot.",
                    j.kind
                ),
            });
        }
    }
    out
}

// ---------------------------------------------------------------- B-LOOSE --

/// `B-LOOSE` — two parts that TOUCH but sit in different attach components with
/// no relation between them (`render.py::relation_advisories`, its `intensive`
/// half). They read as one piece and are not bound; the overlap counterpart of
/// `B-SEAM`'s gap.
///
/// The contact graph is the one `B-FLOAT` already builds, and the components
/// are `logical_relations`'s union-find over the attach edges. An articulated
/// part is exempt on either side — the rig owns it.
fn loose_advisories(
    parts: &[(String, Mesh)],
    touch: &HashMap<String, HashSet<String>>,
    artic: &HashSet<String>,
    comp: &HashMap<String, usize>,
) -> Vec<Advisory> {
    if parts.len() < 2 {
        return Vec::new();
    }
    let mut seen: HashSet<[String; 2]> = HashSet::new();
    let mut out = Vec::new();
    for (p, _) in parts {
        let Some(others) = touch.get(p) else { continue };
        if artic.contains(p) {
            continue;
        }
        let mut others: Vec<&String> = others.iter().collect();
        others.sort();
        for q in others {
            if artic.contains(q) {
                continue;
            }
            let mut key = [p.clone(), q.clone()];
            key.sort();
            if !seen.insert(key.clone()) {
                continue;
            }
            if let (Some(a), Some(b)) = (comp.get(p), comp.get(q)) {
                if a == b {
                    continue;
                }
            }
            out.push(Advisory {
                code: "B-LOOSE".into(),
                parts: key.to_vec(),
                msg: format!(
                    "'{p}' and '{q}' touch but share no attach/joint — they read as one \
                     piece yet aren't bound; `attach` one to the other if it should ride it"
                ),
            });
        }
    }
    out
}

// ----------------------------------------------------------------- B-SEAM --
//
// `B-SEAM` reads WORLD BOUNDING BOXES and the attach relation set alone. It is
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

/// `B-SEAM` — a STATIC part hovering a hand-alignment gap off another's face,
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
                code: "B-SEAM".into(),
                parts: pair.to_vec(),
                msg: format!(
                    "part '{detail}' sits {:.4} apart from '{host}' with aligned, \
                     overlapping faces but no attach/joint between them — a hand-placed \
                     seat that didn't quite land flush. Seat it with a relation instead: \
                     `attach {detail} to:(planar on {host} normal:… @ (u,v))` closes the \
                     gap exactly and tracks '{host}' if it moves or resizes; a raw `move` \
                     leaves this gap and drifts when a build param moves it. (geo-review \
                     intensive heuristic; suppress with `# aitna-ignore: B-SEAM`.)",
                    gaps[s]
                ),
            });
        }
    }
    out
}

// --------------------------------------------------------------- B-HIDDEN --

/// `B-HIDDEN` — an emitted part every vertex of which lies inside another solid
/// (`realize.py::hidden_advisories`): invisible, wasted geometry.
///
/// The reference's two steps, unchanged: a bounding-box containment pre-filter,
/// then the ray-parity test [`inside`] on every vertex. Both pieces already
/// exist here — the box from the module docstring, the parity walk from
/// `B-ZFIGHT`'s exposure test.
fn hidden_advisories(parts: &[(String, Mesh)], boxes: &[(Vec3, Vec3)]) -> Vec<Advisory> {
    let n = parts.len();
    let mut solids: Vec<Option<Island>> = Vec::new();
    solids.resize_with(n, || None);
    let mut out = Vec::new();
    for x in 0..n {
        let (xmn, xmx) = boxes[x];
        for y in 0..n {
            if y == x {
                continue;
            }
            let (ymn, ymx) = boxes[y];
            if !(0..3).all(|d| ymn[d] <= xmn[d] && ymx[d] >= xmx[d]) {
                continue; // x's box is not inside y's
            }
            if solids[y].is_none() {
                solids[y] = Some(solid_of(&parts[y].1));
            }
            let sy = solids[y].as_ref().expect("just built");
            if parts[x].1.pos.iter().all(|&v| inside(sy, v)) {
                let (xn, yn) = (&parts[x].0, &parts[y].0);
                out.push(Advisory {
                    code: "B-HIDDEN".into(),
                    parts: vec![xn.clone()],
                    msg: format!(
                        "part '{xn}' is fully enclosed inside '{yn}' — invisible, wasted \
                         geometry. Remove it or fold it in with a boolean."
                    ),
                });
                break;
            }
        }
    }
    out
}

// ------------------------------------------------ B-FINISH-EMPTY / -AMBIGUOUS --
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

/// `B-FINISH-EMPTY` and `B-FINISH-AMBIGUOUS`
/// (`render.py::apply_finishes`, its side/region arm).
///
/// * `B-FINISH-EMPTY` — a side or region finish that painted NO face on any
///   object it owns. The reference's own hint text branches on the SELECTOR
///   kind, so the port carries the same three branches.
/// * `B-FINISH-AMBIGUOUS` — a `planar` finish that painted, whose selection
///   splits into more than one disjoint face on some object it owns. `planar`
///   names exactly ONE face; a count above one means the normal names a family.
///
/// REFUSAL IS NOT AN EMPTY MATCH. Where [`crate::finish::resolve`] declines a
/// construct the reference paints — a `tubular` selector, a relief-sugar target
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
    use crate::finish::{export_name, is_group_part, resolve};

    let mut out = Vec::new();
    let mut errs: BTreeMap<String, String> = BTreeMap::new();
    let mut comps: Vec<(String, usize)> = Vec::new();
    if ir.finishes.is_empty() || locals.len() != parts.len() {
        return FinishReview { advisories: out, errors: errs, components: comps };
    }
    let geo_of = |i: usize| &ir.parts[locals[i].0].geo;
    // `owned`: the named object, every namespaced copy under it, or — with no
    // owner named — every part. The reference's `apply_finishes::owned`.
    let index: HashMap<&str, usize> = parts
        .iter()
        .enumerate()
        .map(|(i, (n, _))| (n.as_str(), i))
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
                    .filter(|&i| parts[i].0.starts_with(&pre))
                    .collect()
            }
        }
    };
    // A plain-array `with:[…]` cycle paints per copy BEFORE the join, and this
    // port does not reproduce that path (`finish.rs::apply_finishes` marks the
    // part unanswerable). The set is that function's own: a GROUP part named by
    // a `part`-kind finish that carries a cycle.
    let mut pre_join: HashSet<usize> = HashSet::new();
    for f in &ir.finishes {
        let cycle = f.get("cycle").and_then(|v| v.as_array());
        let t = f.get("target").and_then(|v| v.as_array());
        if let (Some(c), Some(t)) = (cycle, t) {
            if c.is_empty() || t.first().and_then(|v| v.as_str()) != Some("part") {
                continue;
            }
            let Some(n) = t.get(1).and_then(|v| v.as_str()) else {
                continue;
            };
            if let Some(&i) = index.get(export_name(n).as_str()) {
                if is_group_part(geo_of(i)) {
                    pre_join.insert(i);
                }
            }
        }
    }

    let mut ordered: Vec<&serde_json::Value> = ir.finishes.iter().collect();
    ordered.sort_by_key(|f| f.get("specificity").and_then(|v| v.as_i64()).unwrap_or(0));

    for f in ordered {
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
        // `sel.get("kind", kind)` — a side names its face group with a bare
        // string, so its selector kind is the target kind itself.
        let subkind = sel
            .as_object()
            .and_then(|o| o.get("kind"))
            .and_then(|v| v.as_str())
            .unwrap_or(kind)
            .to_string();
        let decal = sel.get("decal").filter(|d| !d.is_null());

        let mut painted = 0usize;
        let mut ambiguous = 0usize;
        let mut refused = false;
        for i in targets {
            if pre_join.contains(&i) {
                errs.entry(parts[i].0.clone()).or_insert_with(|| {
                    "a plain-array `with:[…]` cycle paints per copy BEFORE the join — \
                     not ported"
                        .into()
                });
                refused = true;
                continue;
            }
            let idxs = match resolve(&locals[i].1, geo_of(i), kind, &sel) {
                Ok(v) => v,
                Err(why) => {
                    errs.entry(parts[i].0.clone()).or_insert(why);
                    refused = true;
                    continue;
                }
            };
            if idxs.is_empty() {
                continue;
            }
            if let Some(d) = decal {
                // A flush DECAL paints its host faces, so it is never an empty
                // match — EXCEPT the one shape the reference refuses to bake: a
                // DISTRIBUTED decal on a cylinder wall. There it paints nothing,
                // reports `B-DECAL-DIST-CYL`, and `B-FINISH-EMPTY` follows.
                let marks = d.get("marks").and_then(|m| m.as_array()).map_or(0, Vec::len);
                let wall = d.get("axis").is_some_and(|a| !a.is_null());
                if marks == 0 || (marks > 1 && wall) {
                    continue;
                }
                painted += idxs.len();
                continue;
            }
            if subkind == "planarplane" {
                ambiguous = ambiguous.max(face_components(&locals[i].1, &idxs));
            }
            painted += idxs.len();
        }
        if refused {
            continue; // no answer for this finish — see the doc comment
        }
        // The manifest names its subject by PART ID (`field::0__reflector`); the
        // reference's advisory names the OBJECT (`field__0__reflector`), because
        // `apply_finishes` reads the object it just painted. `export_name` is the
        // same substitution `obj_name` makes for every other code here.
        let sub = owner.map(export_name).unwrap_or_default();
        let place = if sub.is_empty() { "any part" } else { sub.as_str() };
        if painted > 0 && subkind == "planarplane" {
            comps.push((sub.clone(), ambiguous));
        }
        if painted > 0 && subkind == "planarplane" && ambiguous > 1 {
            out.push(Advisory {
                code: "B-FINISH-AMBIGUOUS".into(),
                parts: owner.map(|_| vec![sub.clone()]).unwrap_or_default(),
                msg: format!(
                    "`planar` finish on '{place}' matched {ambiguous} disjoint faces, not \
                     one — the normal names a whole family here; narrow it (`faces from \
                     <operand>` for a boolean-made face, or a more specific selector) so \
                     it targets a single face"
                ),
            });
        }
        if painted == 0 {
            let hint = match subkind.as_str() {
                "normal" | "planarplane" => {
                    " — a normal that matches no face is usually OFF-AXIS (e.g. (1,1,0) \
                     on a box); use a real face's outward normal. If the part is \
                     `attach`ed, a face-region is resolved in its PRE-attach frame and \
                     misses — finish it by whole-part name (`finish <part> with:…`), or \
                     finish the host's named surface"
                }
                "provenance" => {
                    " — the operand contributes no face here (it may be fully carved \
                     away, or isn't part of this solid)"
                }
                _ => "",
            };
            out.push(Advisory {
                code: "B-FINISH-EMPTY".into(),
                parts: owner.map(|_| vec![sub.clone()]).unwrap_or_default(),
                msg: format!(
                    "finish on the {subkind} region of '{place}' matched no faces, so it \
                     painted nothing{hint}"
                ),
            });
        }
    }
    FinishReview { advisories: out, errors: errs, components: comps }
}

// ------------------------------------------------------------- the driver --

/// Run the geometry review over one compiled asset.
///
/// `body` is the entry-point shape's statement list, which the logical relation
/// graph reads for the two AF-2 "rides on" edges the IR does not carry.
///
/// `declines` is what the compile collected on [`crate::seat_declines`] — the
/// evidence `B-SEAT-APPROX` reads. Pass an empty slice for a caller that did not
/// open a collector; the code then stays silent, exactly as the reference stays
/// silent when `E.EVAL_SEAT_DECLINES` is empty.
///
/// The advisories come back sorted by `(code, parts)` — a differential compares
/// SETS, and a stable order keeps a diff readable.
pub fn review(ir: &AssetIR, body: &[Stmt], tier: Tier, declines: &[SeatDecline]) -> Review {
    let mut out = Review::default();
    if tier == Tier::Off {
        return out;
    }
    // A side or region finish resolves on the LOCAL mesh, so keep one only when
    // the manifest carries such a target.
    let want_local = ir.finishes.iter().any(|f| {
        matches!(
            f.get("target")
                .and_then(|t| t.get(0))
                .and_then(|v| v.as_str()),
            Some("side") | Some("region")
        )
    });
    let (parts, part_errors, boxes, locals) = realize_parts(ir, want_local);
    out.parts = parts.iter().map(|(n, _)| n.clone()).collect();
    out.part_errors = part_errors;

    let mut advisories = empty_advisories(&parts);
    advisories.extend(drop_advisories(&ir.skips));
    let fin = finish_advisories(ir, &parts, &locals);
    advisories.extend(fin.advisories);
    out.finish_errors = fin.errors;
    out.finish_components = fin.components;

    let (touch, islands, capped) = contact_analysis(&parts);
    out.islands = islands;
    out.islands_capped = capped;
    let (related, artic, comp) = logical_relations(ir, body);
    advisories.extend(float_advisories(&parts, &touch, &related, &artic));
    advisories.extend(seat_advisories(ir, &parts, &boxes, tier));
    advisories.extend(zfight_advisories(&parts));
    advisories.extend(seat_approx_advisories(declines));
    if tier >= Tier::Animation {
        advisories.extend(loose_advisories(&parts, &touch, &artic, &comp));
        advisories.extend(hidden_advisories(&parts, &boxes));
        // `B-SEAM`'s relation set is the ATTACH edges only, not the widened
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
    }

    advisories.sort_by(|a, b| (&a.code, &a.parts).cmp(&(&b.code, &b.parts)));
    out.advisories = advisories;
    out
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

fn fold3(islands: &[Island], pick: fn(&Island) -> Vec3, f: fn(f64, f64) -> f64) -> Vec3 {
    let mut acc = pick(&islands[0]);
    for i in &islands[1..] {
        let v = pick(i);
        for d in 0..3 {
            acc[d] = f(acc[d], v[d]);
        }
    }
    acc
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

    /// The distance to the NEAREST triangle the ray `(o, d)` hits ahead of `o`,
    /// or `None` — `BVHTree.ray_cast(o, d)[0]` reduced to its parameter.
    ///
    /// `d` must be a unit vector, so the parameter is a distance. A hit exactly
    /// at `o` counts: the parity walk restarts a step PAST each hit, so it never
    /// asks about a surface it is standing on.
    fn ray_hit(&self, island: &Island, o: Vec3, d: Vec3) -> Option<f64> {
        let inv = [
            if d[0] != 0.0 { 1.0 / d[0] } else { f64::INFINITY },
            if d[1] != 0.0 { 1.0 / d[1] } else { f64::INFINITY },
            if d[2] != 0.0 { 1.0 / d[2] } else { f64::INFINITY },
        ];
        let mut best = f64::INFINITY;
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            match ray_box(n.lo, n.hi, o, inv) {
                Some(t) if t <= best => {}
                _ => continue,
            }
            if n.count > 0 {
                for &t in &self.order[n.start..n.start + n.count] {
                    if let Some(hit) = ray_tri(o, d, tri_of(island, t)) {
                        if hit < best {
                            best = hit;
                        }
                    }
                }
            } else {
                stack.push(n.left);
                stack.push(n.right);
            }
        }
        if best.is_finite() {
            Some(best)
        } else {
            None
        }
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

/// The ray parameter at which `(o, 1/d)` enters the box, or 0 when `o` is
/// already inside — `None` when the ray misses it. The slab test, with the
/// `INFINITY` reciprocal of a zero component doing the parallel case.
fn ray_box(lo: Vec3, hi: Vec3, o: Vec3, inv: Vec3) -> Option<f64> {
    let mut t0 = 0.0f64;
    let mut t1 = f64::INFINITY;
    for k in 0..3 {
        let a = (lo[k] - o[k]) * inv[k];
        let b = (hi[k] - o[k]) * inv[k];
        let (near, far) = if a <= b { (a, b) } else { (b, a) };
        if near.is_nan() || far.is_nan() {
            // The ray is parallel to this slab AND starts on its plane. It
            // neither enters nor leaves, so the slab does not constrain it.
            continue;
        }
        t0 = t0.max(near);
        t1 = t1.min(far);
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

/// Möller–Trumbore: the distance from `o` along the unit `d` to the triangle, or
/// `None`. A ray in the triangle's own plane misses — a grazing hit is not a
/// crossing, and counting it would flip the parity.
fn ray_tri(o: Vec3, d: Vec3, t: [Vec3; 3]) -> Option<f64> {
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det == 0.0 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let dist = dot(e2, q) * inv;
    if dist >= 0.0 {
        Some(dist)
    } else {
        None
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
/// test in [`surfaces_touch`] already reports that contact. The intersection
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::bm_box;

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
        let (touch, islands, capped) = contact_analysis(&parts);
        assert_eq!(islands, 2);
        assert!(!capped);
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
        let (touch, _, _) = contact_analysis(&parts);
        assert!(touch.is_empty());
        let out = float_advisories(&parts, &touch, &HashSet::new(), &HashSet::new());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].code, "B-FLOAT");
    }

    #[test]
    fn a_crossing_bar_registers_through_the_intersection_test() {
        // A thin bar THROUGH a plate, with every vertex far from the other's
        // surface at the scene's eps — only the triangle intersection sees it.
        let plate = bm_box([-40.0, -40.0, -0.5], [40.0, 40.0, 0.5]);
        let bar = bm_box([-0.2, -0.2, -30.0], [0.2, 0.2, 30.0]);
        let parts = vec![("plate".to_string(), plate), ("bar".to_string(), bar)];
        let (touch, _, _) = contact_analysis(&parts);
        assert!(touch["bar"].contains("plate"));
    }

    #[test]
    fn a_single_part_shape_never_floats() {
        let parts = vec![("only".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        let out = float_advisories(&parts, &HashMap::new(), &HashSet::new(), &HashSet::new());
        assert!(out.is_empty());
    }

    #[test]
    fn an_empty_mesh_is_b_empty() {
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
        let out = zfight_advisories(&parts);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "B-ZFIGHT");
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
        assert!(zfight_advisories(&parts).is_empty());
    }

    #[test]
    fn a_body_stacked_on_itself_is_a_doubled_face() {
        // A degenerate `mirror`: the same solid dropped twice in place. Every
        // face has a co-facing twin at the same spot, and the outer ones are
        // exposed.
        let doubled = concat(bm_box([0.0; 3], [1.0, 1.0, 1.0]), bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        let parts = vec![("twin".to_string(), doubled)];
        let out = zfight_advisories(&parts);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].parts, vec!["twin".to_string()]);
    }

    #[test]
    fn one_body_alone_has_no_doubled_face() {
        let parts = vec![("solo".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        assert!(zfight_advisories(&parts).is_empty());
    }

    #[test]
    fn ray_parity_reads_a_box_inside_and_out() {
        let solid = solid_of(&bm_box([0.0; 3], [1.0, 1.0, 1.0]));
        assert!(inside(&solid, [0.5, 0.5, 0.5]));
        assert!(!inside(&solid, [0.5, 0.5, 1.5]));
        assert!(!inside(&solid, [0.5, 0.5, -0.5]));
        assert!(!inside(&solid, [5.0, 5.0, 0.5]));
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
        let fs = world_faces(&m);
        assert_eq!(fs.len(), 2);
        assert_eq!(fs[0].key, fs[1].key);
    }

    #[test]
    fn a_declined_seat_is_b_seat_approx() {
        let rows = vec![SeatDecline {
            part: "rig::perch".to_string(),
            reason: crate::seat::SEAT_W2.to_string(),
        }];
        let out = seat_approx_advisories(&rows);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "B-SEAT-APPROX");
        assert_eq!(out[0].parts, vec!["rig__perch".to_string()]);
    }

    // ------------------------------------------------ the five S-size codes --

    #[test]
    fn an_eval_skip_is_one_b_drop() {
        let rows = vec![
            "chest_body:carcass: EvalError: unsupported head 'height'".to_string(),
            "outer:attach@12: EvalError: no such face".to_string(),
        ];
        let out = drop_advisories(&rows);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|a| a.code == "B-DROP"));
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

    /// A minimal wire with the joints and channels a `B-SEAT` test needs.
    fn ir_with(joints: &str, channels: &str) -> AssetIR {
        AssetIR::from_wire(&format!(
            r#"{{"aitna_ir": 3, "aitna_ir_minor": 0, "shape": "t",
                 "channels": [{channels}], "joints": [{joints}]}}"#
        ))
        .expect("the test wire parses")
    }

    #[test]
    fn a_pivot_far_outside_the_part_is_b_seat() {
        let parts = vec![("wheel".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        let boxes = vec![([0.0; 3], [1.0, 1.0, 1.0])];
        // Half the diagonal is 0.866; the pivot sits 4 away on +X.
        let ir = ir_with(
            r#"{"id": "spin", "kind": "hinge", "part": "wheel", "dof": "turn",
                "pivot": [5.0, 0.5, 0.5]}"#,
            r#"{"name": "turn", "mode": ""}"#,
        );
        let out = seat_advisories(&ir, &parts, &boxes, Tier::Standard);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "B-SEAT");
        assert_eq!(out[0].parts, vec!["wheel".to_string()]);
        assert!(out[0].msg.contains("4.00 away from the part"));
    }

    #[test]
    fn a_pivot_inside_the_part_is_silent() {
        let parts = vec![("wheel".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        let boxes = vec![([0.0; 3], [1.0, 1.0, 1.0])];
        let ir = ir_with(
            r#"{"id": "spin", "kind": "hinge", "part": "wheel", "dof": "turn",
                "pivot": [0.5, 0.5, 0.5]}"#,
            r#"{"name": "turn", "mode": ""}"#,
        );
        assert!(seat_advisories(&ir, &parts, &boxes, Tier::Standard).is_empty());
    }

    #[test]
    fn the_standard_rung_asks_only_the_animated_hinges() {
        let parts = vec![("wheel".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        let boxes = vec![([0.0; 3], [1.0, 1.0, 1.0])];
        let ir = ir_with(
            r#"{"id": "spin", "kind": "hinge", "part": "wheel", "dof": "turn",
                "pivot": [5.0, 0.5, 0.5]}"#,
            "",
        );
        assert!(seat_advisories(&ir, &parts, &boxes, Tier::Standard).is_empty());
        assert_eq!(seat_advisories(&ir, &parts, &boxes, Tier::Animation).len(), 1);
    }

    #[test]
    fn a_slide_is_not_a_b_seat_subject() {
        let parts = vec![("sled".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0]))];
        let boxes = vec![([0.0; 3], [1.0, 1.0, 1.0])];
        let ir = ir_with(
            r#"{"id": "glide", "kind": "slide", "part": "sled", "dof": "pos",
                "pivot": [5.0, 0.5, 0.5]}"#,
            r#"{"name": "pos", "mode": ""}"#,
        );
        assert!(seat_advisories(&ir, &parts, &boxes, Tier::Animation).is_empty());
    }

    #[test]
    fn two_touching_parts_in_different_components_are_b_loose() {
        let parts = vec![
            ("a".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            (
                "b".to_string(),
                moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [1.0, 0.0, 0.0]),
            ),
        ];
        let (touch, _, _) = contact_analysis(&parts);
        let out = loose_advisories(&parts, &touch, &HashSet::new(), &HashMap::new());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "B-LOOSE");
        assert_eq!(out[0].parts, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn one_attach_component_silences_b_loose() {
        let parts = vec![
            ("a".to_string(), bm_box([0.0; 3], [1.0, 1.0, 1.0])),
            (
                "b".to_string(),
                moved(bm_box([0.0; 3], [1.0, 1.0, 1.0]), [1.0, 0.0, 0.0]),
            ),
        ];
        let (touch, _, _) = contact_analysis(&parts);
        let comp: HashMap<String, usize> =
            [("a".to_string(), 0), ("b".to_string(), 0)].into_iter().collect();
        assert!(loose_advisories(&parts, &touch, &HashSet::new(), &comp).is_empty());
        // An articulated part on either side is exempt too.
        let artic: HashSet<String> = ["b".to_string()].into_iter().collect();
        assert!(loose_advisories(&parts, &touch, &artic, &HashMap::new()).is_empty());
    }

    /// Two named boxes with the geometry `B-SEAM` reads.
    fn seam_case(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> Vec<Advisory> {
        let parts = vec![
            ("host".to_string(), bm_box(a.0, a.1)),
            ("detail".to_string(), bm_box(b.0, b.1)),
        ];
        let boxes = vec![a, b];
        seam_advisories(&parts, &boxes, &HashSet::new(), &HashSet::new())
    }

    #[test]
    fn a_small_pad_hovering_over_a_plate_is_b_seam() {
        // A 0.01 gap under a 0.3-wide pad: 3.3% of the face scale, inside the band.
        let out = seam_case(
            ([0.0, 0.0, 0.0], [1.0, 1.0, 0.2]),
            ([0.3, 0.3, 0.21], [0.6, 0.6, 0.3]),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "B-SEAM");
        assert_eq!(out[0].parts, vec!["detail".to_string(), "host".to_string()]);
        assert!(out[0].msg.contains("sits 0.0100 apart"));
    }

    #[test]
    fn a_deliberate_standoff_is_not_b_seam() {
        // A 0.10 gap over the same 0.3-wide pad face — far above the band.
        let out = seam_case(
            ([0.0, 0.0, 0.0], [1.0, 1.0, 0.2]),
            ([0.3, 0.3, 0.3], [0.6, 0.6, 0.4]),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn an_attached_pair_is_not_b_seam() {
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
    fn two_comparable_footprints_a_hair_apart_are_not_b_seam() {
        // Same-size stacked layers: coincidental adjacency, not a detail on a host.
        let out = seam_case(
            ([0.0, 0.0, 0.0], [1.0, 1.0, 0.2]),
            ([0.0, 0.0, 0.22], [1.0, 1.0, 0.4]),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn a_part_buried_in_another_is_b_hidden() {
        let outer = bm_box([0.0; 3], [2.0, 2.0, 2.0]);
        let inner = bm_box([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]);
        let parts = vec![("outer".to_string(), outer), ("inner".to_string(), inner)];
        let boxes = vec![
            ([0.0; 3], [2.0, 2.0, 2.0]),
            ([0.5, 0.5, 0.5], [1.5, 1.5, 1.5]),
        ];
        let out = hidden_advisories(&parts, &boxes);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, "B-HIDDEN");
        assert_eq!(out[0].parts, vec!["inner".to_string()]);
    }

    #[test]
    fn a_part_that_pokes_out_is_not_b_hidden() {
        let outer = bm_box([0.0; 3], [2.0, 2.0, 2.0]);
        let spike = bm_box([0.5, 0.5, 1.0], [1.5, 1.5, 3.0]);
        let parts = vec![("outer".to_string(), outer), ("spike".to_string(), spike)];
        let boxes = vec![
            ([0.0; 3], [2.0, 2.0, 2.0]),
            ([0.5, 0.5, 1.0], [1.5, 1.5, 3.0]),
        ];
        assert!(hidden_advisories(&parts, &boxes).is_empty());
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
            r#"{{"aitna_ir": 3, "aitna_ir_minor": 0, "shape": "t",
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
    fn a_planar_finish_over_two_tabs_is_b_finish_ambiguous() {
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
        assert_eq!(fin.advisories[0].code, "B-FINISH-AMBIGUOUS");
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

    #[test]
    fn an_off_axis_normal_is_b_finish_empty() {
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
        assert_eq!(a.code, "B-FINISH-EMPTY");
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
                "target": ["region", "rail", {"kind": "tubular", "caps": []}]}"#,
        );
        let fin = finish_advisories(&ir, &parts, &locals);
        assert!(fin.advisories.is_empty(), "a refusal is not an authoring defect");
        assert_eq!(fin.errors.len(), 1);
        assert!(fin.errors["rail"].contains("tubular"));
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
