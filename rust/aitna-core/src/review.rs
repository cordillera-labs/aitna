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
//!
//! The remaining 12 codes of the ladder stay in the Blender back end. The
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

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ast::Stmt;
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
fn realize_parts(ir: &AssetIR) -> (Vec<(String, Mesh)>, BTreeMap<String, String>) {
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
    let mut errs = BTreeMap::new();
    for p in &ir.parts {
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
        if let Some(w) = worlds.get(&p.id) {
            mesh.transform(w);
        }
        out.push((name, mesh));
    }
    (out, errs)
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
fn logical_relations(ir: &AssetIR, body: &[Stmt]) -> (HashSet<String>, HashSet<String>) {
    let mut related: HashSet<String> = HashSet::new();
    let mut relate = |a: &str, b: &str| {
        related.insert(obj_name(a));
        related.insert(obj_name(b));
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
    (related, artic)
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
// THE PLANE KEY IS THE LAW, AND IT IS TRIANGULATION-INVARIANT. `_world_faces`
// buckets a face by `(round(n̂, 2), round(n̂·c, 3))` on the SIGNED normal. Both
// halves survive a re-triangulation of the same face: `n̂` is the face's plane
// normal, and `n̂·c` is the plane's signed offset — the centroid `c` lies IN the
// plane, so the product does not depend on where in the face `c` falls. A
// triangle of a polygon therefore lands in the polygon's own bucket, which is
// what lets this port read triangles where the reference reads Blender polygons.
//
// The SIGN is the whole rule: two coincident faces that point the same way
// z-fight, and two that point opposite ways are a stacked interface. Dropping
// the sign would fire on every flush seat in the corpus.
//
// WHAT THIS PORT DOES NOT REPRODUCE. The reference measures the in-plane overlap
// with the bounding box of a whole POLYGON; this port has the polygon's
// triangles, whose boxes are smaller. Two faces that overlap only in the slack
// between a triangle's box and its polygon's box therefore read as coincident
// for the reference and clear for the port. The advisory's own claim — the two
// faces overlap in plane — is the port's answer, and the divergence is measured
// where the corpus shows it.
//
// A ZERO-AREA triangle is dropped. It has no plane, so it is not a face of the
// solid; `Vector.normalized()` in the reference hands a degenerate polygon the
// zero vector instead, which buckets it at the origin key with every other
// degenerate face in the scene. That is an artifact of the mesh library, not a
// claim about a solid.

/// The decimal places `_world_faces` rounds the normal to.
const ZF_NORMAL_DIGITS: i32 = 2;
/// The decimal places `_world_faces` rounds the signed plane offset to.
const ZF_OFFSET_DIGITS: i32 = 3;
/// The decimal places `_doubled_face_advisories` rounds the centroid to.
const ZF_CENTROID_DIGITS: i32 = 4;
/// How far off the face the exposure test starts its ray (`c + n̂ · 1e-3`).
const ZF_PROBE: f64 = 1e-3;
/// How far past a hit the parity walk restarts (`loc + d · 1e-4`), and the hit
/// cap (64) — `render.py::_inside`. The advance is not a tolerance: it is what
/// makes two COINCIDENT faces count as ONE crossing, which is exactly the
/// geometry this rule is about.
const ZF_RAY_STEP: f64 = 1e-4;
const ZF_RAY_HITS: usize = 64;

/// The signed plane bucket of a face: `(round(n̂.x, 2), round(n̂.y, 2),
/// round(n̂.z, 2), round(n̂·c, 3))`, each held as the scaled integer.
type PlaneKey = [i64; 4];

/// One world-space face of one part.
struct Face {
    key: PlaneKey,
    tri: [Vec3; 3],
    n: Vec3,
    c: Vec3,
}

/// `round(x, digits)` as an integer multiple of `10⁻ᵈⁱᵍⁱᵗˢ`.
///
/// The decimal rounding runs through the formatter rather than through
/// `(x · 10ᵈ).round()`: the reference rounds the DECIMAL value with ties to
/// even, and scaling by a power of ten first moves a value across a bucket edge.
/// `-0.0` collapses to `0` on the cast, which is the reference's behavior too —
/// its tuple key hashes `-0.0` and `0.0` alike.
fn round_key(x: f64, digits: i32) -> i64 {
    if !x.is_finite() {
        return i64::MIN;
    }
    let text = format!("{:.*}", digits as usize, x);
    let r: f64 = text.parse().unwrap_or(0.0);
    (r * 10f64.powi(digits)).round() as i64
}

/// Every face of one world mesh, keyed by signed plane. A zero-area triangle has
/// no plane and is dropped — see the section note.
fn world_faces(mesh: &Mesh) -> Vec<Face> {
    let mut out = Vec::with_capacity(mesh.tris.len());
    for t in &mesh.tris {
        let tri = [
            mesh.pos[t[0] as usize],
            mesh.pos[t[1] as usize],
            mesh.pos[t[2] as usize],
        ];
        let raw = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let len = dot(raw, raw).sqrt();
        // A zero-area (or non-finite) triangle has no plane — see the section
        // note. `is_normal` also drops a subnormal length, which no real face has.
        if !len.is_normal() || len <= 0.0 {
            continue;
        }
        let n = [raw[0] / len, raw[1] / len, raw[2] / len];
        let c = [
            (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
            (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0,
            (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
        ];
        let key = [
            round_key(n[0], ZF_NORMAL_DIGITS),
            round_key(n[1], ZF_NORMAL_DIGITS),
            round_key(n[2], ZF_NORMAL_DIGITS),
            round_key(dot(n, c), ZF_OFFSET_DIGITS),
        ];
        out.push(Face { key, tri, n, c });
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

/// The in-plane basis the reference derives from a face's normal
/// (`zfight_advisories`): `u = n̂ × ẑ` unless the normal is nearly `±ẑ`, in which
/// case `u = n̂ × x̂`; then `v = n̂ × u`.
fn plane_basis(n: Vec3) -> (Vec3, Vec3) {
    let u = if n[2].abs() < 0.9 {
        cross(n, [0.0, 0.0, 1.0])
    } else {
        cross(n, [1.0, 0.0, 0.0])
    };
    let u = norm_or_zero(u);
    let v = norm_or_zero(cross(n, u));
    (u, v)
}

fn norm_or_zero(v: Vec3) -> Vec3 {
    let len = dot(v, v).sqrt();
    if len > 0.0 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0; 3]
    }
}

/// A face's bounding box in the `(u, v)` basis: `(u₀, u₁, v₀, v₁)`.
fn plane_bbox(tri: &[Vec3; 3], u: Vec3, v: Vec3) -> (f64, f64, f64, f64) {
    let us = [dot(tri[0], u), dot(tri[1], u), dot(tri[2], u)];
    let vs = [dot(tri[0], v), dot(tri[1], v), dot(tri[2], v)];
    (
        us.iter().copied().fold(f64::INFINITY, f64::min),
        us.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        vs.iter().copied().fold(f64::INFINITY, f64::min),
        vs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    )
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

/// The CROSS-part half: coincident co-facing faces of two parts, both exposed.
fn cross_part_zfight(
    parts: &[(String, Mesh)],
    faces: &[Vec<Face>],
    solids: &[Island],
) -> Vec<Advisory> {
    // The bucket holds `(part, face)` indices. `BTreeMap` rather than a hash map
    // so the walk is deterministic — the verdict is a SET and does not depend on
    // it, but a reproducible order makes a divergence reproducible too.
    let mut buckets: BTreeMap<PlaneKey, Vec<(usize, usize)>> = BTreeMap::new();
    for (pi, fs) in faces.iter().enumerate() {
        for (fi, f) in fs.iter().enumerate() {
            buckets.entry(f.key).or_default().push((pi, fi));
        }
    }
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut out = Vec::new();
    for entries in buckets.values() {
        // Group the bucket by part, so only CROSS-part face pairs are walked. The
        // reference walks every pair and drops the same-part ones; the result is
        // the same set of pairs, at a fraction of the cost on a part whose flat
        // face carries thousands of triangles.
        let mut by_part: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &(pi, fi) in entries {
            by_part.entry(pi).or_default().push(fi);
        }
        if by_part.len() < 2 {
            continue;
        }
        let owners: Vec<usize> = by_part.keys().copied().collect();
        for (i, &pa) in owners.iter().enumerate() {
            for &pb in &owners[i + 1..] {
                if seen.contains(&(pa, pb)) {
                    continue;
                }
                if zfight_pair(&by_part[&pa], &by_part[&pb], &faces[pa], &faces[pb],
                               &solids[pa], &solids[pb])
                {
                    seen.insert((pa, pb));
                    let (a, b) = (&parts[pa].0, &parts[pb].0);
                    let mut pair = [a.clone(), b.clone()];
                    pair.sort();
                    out.push(Advisory {
                        code: "B-ZFIGHT".into(),
                        parts: pair.to_vec(),
                        msg: format!(
                            "parts '{}' and '{}' have coincident coplanar faces exposed to \
                             view — they will z-fight. Offset one by a hair, merge them, or \
                             trim with a boolean.",
                            pair[0], pair[1]
                        ),
                    });
                }
            }
        }
    }
    out
}

/// Does any face of `ia` coincide with any face of `ib` in plane, with BOTH
/// looking into air?
fn zfight_pair(
    ia: &[usize],
    ib: &[usize],
    fa: &[Face],
    fb: &[Face],
    sa: &Island,
    sb: &Island,
) -> bool {
    for &i in ia {
        let a = &fa[i];
        let (u, v) = plane_basis(a.n);
        let abox = plane_bbox(&a.tri, u, v);
        for &k in ib {
            let b = &fb[k];
            let bbox = plane_bbox(&b.tri, u, v);
            if !(abox.0 <= bbox.1 && bbox.0 <= abox.1 && abox.2 <= bbox.3 && bbox.2 <= abox.3) {
                continue;
            }
            // Both faces must look into AIR. A face buried by the other part is a
            // hidden stacked interface, not a visible defect.
            if inside(sb, offset(a.c, a.n)) || inside(sa, offset(b.c, a.n)) {
                continue;
            }
            return true;
        }
    }
    false
}

/// The identity of ONE face for the doubled-face test: its signed plane bucket,
/// its rounded centroid cell (the reference's grid, kept as the bucket), and the
/// EXACT bit pattern of its three vertices, sorted so a re-winding of the same
/// triangle keys the same.
type FaceKey = ([i64; 7], [[u64; 3]; 3]);

fn face_key(f: &Face) -> FaceKey {
    let mut verts = [
        [f.tri[0][0].to_bits(), f.tri[0][1].to_bits(), f.tri[0][2].to_bits()],
        [f.tri[1][0].to_bits(), f.tri[1][1].to_bits(), f.tri[1][2].to_bits()],
        [f.tri[2][0].to_bits(), f.tri[2][1].to_bits(), f.tri[2][2].to_bits()],
    ];
    verts.sort_unstable();
    (
        [
            f.key[0],
            f.key[1],
            f.key[2],
            f.key[3],
            round_key(f.c[0], ZF_CENTROID_DIGITS),
            round_key(f.c[1], ZF_CENTROID_DIGITS),
            round_key(f.c[2], ZF_CENTROID_DIGITS),
        ],
        verts,
    )
}

fn offset(c: Vec3, n: Vec3) -> Vec3 {
    [
        c[0] + n[0] * ZF_PROBE,
        c[1] + n[1] * ZF_PROBE,
        c[2] + n[2] * ZF_PROBE,
    ]
}

/// The WITHIN-part half (`realize.py::_doubled_face_advisories`): a co-facing
/// face stacked on the same spot, and exposed.
///
/// THE IDENTITY TEST IS EXACT HERE, AND THE REFERENCE'S IS A GRID. The reference
/// calls two faces "the same spot" when their centroids round to the same
/// `1e-4` cell. That is safe on a Blender POLYGON, which is large; it is not
/// safe on a triangle. Measured over the corpus, five parts put two DISTINCT
/// slivers of a beveled or booleaned surface in one cell — `console`'s
/// `indicator_row` has two triangles of area `8.1e-6` whose centroids differ by
/// `1.4e-5`, and `hanging_chain`'s `chain_body` two of area `1.2e-7` differing by
/// `4.3e-5`. Neither is geometry stacked on itself. The advisory CLAIMS the
/// faces are stacked exactly, so this port tests exactly: two faces are doubled
/// when they carry the same three vertices and face the same way. The grid stays
/// as the bucket, which costs nothing and keeps the reference's shape.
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
                first.insert(ck, (f.c, f.n));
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
    let (parts, part_errors) = realize_parts(ir);
    out.parts = parts.iter().map(|(n, _)| n.clone()).collect();
    out.part_errors = part_errors;

    let mut advisories = empty_advisories(&parts);

    let (touch, islands, capped) = contact_analysis(&parts);
    out.islands = islands;
    out.islands_capped = capped;
    let (related, artic) = logical_relations(ir, body);
    advisories.extend(float_advisories(&parts, &touch, &related, &artic));
    advisories.extend(zfight_advisories(&parts));
    advisories.extend(seat_approx_advisories(declines));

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

    /// Two meshes as one triangle soup — a stamp that dropped its copy in place.
    fn concat(mut a: Mesh, b: Mesh) -> Mesh {
        let base = a.pos.len() as u32;
        a.pos.extend(b.pos);
        a.tris.extend(b.tris.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
        a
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
