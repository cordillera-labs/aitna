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
//!
//! The remaining 14 codes of the ladder stay in the Blender back end. The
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

// ------------------------------------------------------------- the driver --

/// Run the geometry review over one compiled asset.
///
/// `body` is the entry-point shape's statement list, which the logical relation
/// graph reads for the two AF-2 "rides on" edges the IR does not carry.
///
/// The advisories come back sorted by `(code, parts)` — a differential compares
/// SETS, and a stable order keeps a diff readable.
pub fn review(ir: &AssetIR, body: &[Stmt], tier: Tier) -> Review {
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
    fn triangles_that_cross_intersect() {
        let a = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let b = [[0.2, 0.2, -1.0], [0.2, 0.2, 1.0], [0.6, 0.4, 1.0]];
        assert!(tri_tri_intersect(a, b));
        let far = [[9.0, 9.0, -1.0], [9.0, 9.0, 1.0], [9.6, 9.4, 1.0]];
        assert!(!tri_tri_intersect(a, far));
    }
}
