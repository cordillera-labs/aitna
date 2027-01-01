//! The 3-D CONVEX HULL of a point cloud, and the point-in-hull test built on it.
//!
//! # Why this module exists
//!
//! `I-CARRY` (`aitna/bpy/realize.py::carry_advisories`) stays silent when the
//! rotor lies INSIDE the candidate. The reference states that relation as
//! `_lies_inside`: at least `CARRY_INSIDE_FRAC` of the rotor's solid sample
//! falls in the CONVEX HULL of the candidate. The reference builds that hull
//! with `bmesh.ops.convex_hull` and answers the point test with a parity ray
//! (`_hull_bvh` + `_in_hull`). This module is the Blender-free replacement for
//! both halves. It holds what its two consumers need: hull faces and a containment
//! test over them, and for the operator `hull` (op-sem §3.6) the planar facets of a
//! hull, the outline of a flat one, and the dimension of a point set.
//!
//! `hull` does not call the hull of `manifold-rust`. This one keeps the input points bit
//! for bit, where that kernel works on its own rounded copy; its answer is a function of
//! the point SET; it is tested against brute force; and `I-CARRY` puts it in the browser
//! bundle already.
//!
//! Two semantics of the reference that an `I-CARRY` integrator must reproduce:
//!
//! * The reference feeds `convex_hull` the candidate's world VERTICES ONLY,
//!   never its faces (`_hull_bvh`, `use_existing_faces=False`; the same call in
//!   `realize.py::_hull` documents why). So does this port: [`convex_hull`]
//!   takes a point slice, and a hull is a function of the point set alone.
//! * A degenerate hull answers [`Hull::contains`] `false` at every point.
//!   NOTE this is NOT the reference's behavior: `bmesh.ops.convex_hull`
//!   emits a two-triangle sheet for a coplanar cloud, `_hull_bvh` therefore
//!   returns a tree (it answers `None` only on zero faces), and the parity
//!   ray then reads the whole +Z column under the sheet as inside. That is
//!   one instance of the measured `_in_hull` defect — its `1e-4` re-launch
//!   skips the exit surface of any hull thinner than `1e-4` along the ray,
//!   so the column under a THIN OR FLAT part reads as inside at any
//!   distance. This port's halfspace answer is the correct one; see the
//!   RESEARCH.md entry "`_in_hull`'s 1e-4 re-launch reads the whole COLUMN
//!   under a thin part as inside". The two sides agree only on hulls
//!   thicker than `1e-4` along +Z, outside a ~`1e-8` float32-BVH band at
//!   the faces.
//!
//! # Orientation convention
//!
//! Every face `[a, b, c]` of a [`HullKind::Solid`] hull winds COUNTER-CLOCKWISE
//! seen from OUTSIDE. Equivalently the face normal
//!
//! ```text
//! n = (v[b] − v[a]) × (v[c] − v[a])
//! ```
//!
//! points AWAY from the hull interior, so `n · (q − v[a]) ≤ 0` for every hull
//! point `q`. The convention makes the signed volume
//! `V = Σ v[a] · (v[b] × v[c]) / 6` POSITIVE ([`Hull::signed_volume`]), which is
//! the property the orientation test asserts.
//!
//! # The tolerance model
//!
//! Quickhull's classic failure is a mishandled epsilon on a nearly-coplanar
//! cloud: a point counted "above" a face by a rounding error opens the hull,
//! and the horizon walk then builds a surface that is not closed. Qhull's answer
//! is a tolerance PROPORTIONAL to the magnitude of the input coordinates, not an
//! absolute constant, because the rounding error of a plane evaluation scales
//! with the coordinates it reads. This module follows it:
//!
//! ```text
//! scale = max |coordinate| over the input        (0 for the empty cloud)
//! eps   = EPS_REL · max(scale, 1)                 EPS_REL = 1e-12
//! ```
//!
//! `eps` is the ONE tolerance of the module. It decides the dimension of the
//! cloud (is the next point off the line, off the plane?), it decides face
//! visibility during the incremental build, and it decides containment. Face
//! normals are NORMALIZED before any distance is taken, so a distance is a true
//! length in the input's own units and one relative tolerance covers all three
//! uses.
//!
//! `EPS_REL = 1e-12` is about 4500 machine epsilons. It stands above the
//! accumulated rounding of a normalize-then-dot plane evaluation, and it stands
//! far below `review::CONTACT_EPS_FLOOR` (`1e-4`), the smallest length the
//! review calls a real feature. A cloud is therefore never flattened by this
//! tolerance at a scale the review can see.
//!
//! # The algorithm
//!
//! Beneath-beyond (incremental) construction, which is quickhull's own face
//! update without the conflict lists: seed a tetrahedron from four extreme
//! points, then add the remaining points one at a time. For each added point,
//! find the visible faces, remove them, and rebuild the opening from the horizon
//! edges. Two robustness rules make the surface stay closed:
//!
//! * The visible set is a FLOOD FILL from the single most-visible face through
//!   face adjacency, never an independent per-face test. A connected visible set
//!   has a single horizon cycle, so the rebuild is manifold even when a
//!   near-coplanar face reads as visible by a rounding error alone.
//! * A point that sees every face, or no face, is DROPPED. The first is
//!   impossible for a point outside a closed convex surface, so it only ever
//!   reports numerical noise; the second is the ordinary interior point.
//!
//! Cost is one plane test for each of the `n` points and `F` hull faces, with an
//! `O(n log n)` sort in front of it. The input order is normalized by that sort, so the
//! output is a function of the point SET and not of its order.
//!
//! # Why this module is `pub`
//!
//! Every module of `aitna-core` is `pub`, and `tests/hull_diff_harness.rs` reads it.

use crate::geo::Geo;
use crate::geom;
use crate::mat4::Vec3;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The relative half of the module's one tolerance. See the module header.
pub const EPS_REL: f64 = 1e-12;

/// What the input cloud turned out to be. `I-CARRY`'s caller branches on this
/// to tell a FLAT part from a real hull: only [`HullKind::Solid`] encloses a
/// volume, and only a solid hull can contain a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HullKind {
    /// The cloud held no finite point.
    Empty,
    /// Every point of the cloud is one point, to within `eps`.
    Point,
    /// The cloud is collinear: `verts` holds the two endpoints of the segment.
    Segment,
    /// The cloud is coplanar (but not collinear): `verts` holds the boundary
    /// polygon of the flat hull, counter-clockwise about the plane normal.
    Planar,
    /// The cloud encloses a volume: `faces` holds the closed, outward-oriented
    /// triangulation of the hull surface.
    Solid,
}

/// The convex hull of a point cloud.
///
/// For a [`HullKind::Solid`] hull, `verts` holds the hull's own corner points
/// (no interior point survives) and `faces` indexes them. For every lower
/// dimension `faces` is EMPTY and `verts` holds the degenerate answer described
/// on the [`HullKind`] variant.
#[derive(Clone, Debug)]
pub struct Hull {
    /// The hull's vertices. A `Solid` hull uses every one of them in `faces`.
    pub verts: Vec<Vec3>,
    /// Outward-oriented triangles, indexing `verts`. Empty unless `kind` is
    /// [`HullKind::Solid`].
    pub faces: Vec<[usize; 3]>,
    /// The dimension the cloud turned out to have.
    pub kind: HullKind,
    /// The scale-relative tolerance this hull was built with, and the one
    /// [`Hull::contains`] answers with. See the module header.
    pub eps: f64,
}

impl Hull {
    /// Does the hull enclose a volume? The `I-CARRY` caller reads this to tell
    /// "flat part" from "real hull"; the reference's equivalent is
    /// `_hull_bvh` returning `None`.
    pub fn is_solid(&self) -> bool {
        self.kind == HullKind::Solid
    }

    /// Is the point inside the hull, or on its surface to within [`Hull::eps`]?
    ///
    /// A convex body is the intersection of the halfspaces of its faces, so this
    /// tests every face plane instead of casting a ray. The answer agrees with
    /// the reference's parity ray (`_in_hull`) everywhere the parity test is
    /// itself well defined — the two differ only within `eps` of the surface,
    /// where a ray that grazes a face gives no reliable answer at all. This test
    /// is boundary-INCLUSIVE and total: it returns the same answer for the same
    /// point every time.
    ///
    /// A degenerate hull contains nothing, which is what `_lies_inside` reads
    /// off a `None` tree.
    pub fn contains(&self, p: Vec3) -> bool {
        if !self.is_solid() {
            return false;
        }
        for f in &self.faces {
            let (a, b, c) = (self.verts[f[0]], self.verts[f[1]], self.verts[f[2]]);
            let n = cross(sub(b, a), sub(c, a));
            let len = norm(n);
            if len <= 0.0 {
                // A sliver face carries no usable plane. Its halfspace is the
                // one of its neighbours, to within its own vanishing area, so
                // dropping it cannot open the body.
                continue;
            }
            let nn = [n[0] / len, n[1] / len, n[2] / len];
            if dot(nn, sub(p, a)) > self.eps {
                return false;
            }
        }
        true
    }

    /// `Σ v[a] · (v[b] × v[c]) / 6` over the faces — POSITIVE for the outward
    /// orientation this module builds, and `0.0` for every degenerate hull.
    pub fn signed_volume(&self) -> f64 {
        let mut v = 0.0;
        for f in &self.faces {
            let (a, b, c) = (self.verts[f[0]], self.verts[f[1]], self.verts[f[2]]);
            v += dot(a, cross(b, c));
        }
        v / 6.0
    }

    /// The fraction of `points` the hull contains, in `[0, 1]`. This is the one
    /// measure `_lies_inside` takes; an empty sample answers `0.0`, which keeps
    /// the advisory speaking, exactly as the reference's `not rotor_solid`
    /// guard does.
    pub fn contained_fraction(&self, points: &[Vec3]) -> f64 {
        if points.is_empty() {
            return 0.0;
        }
        let n = points.iter().filter(|&&p| self.contains(p)).count();
        n as f64 / points.len() as f64
    }
}

/// The convex hull of a point cloud.
///
/// Non-finite points are DROPPED before anything reads them, so no NaN can
/// reach a predicate. Duplicate points are harmless. The function never panics:
/// every cloud, including the empty one, answers a [`Hull`] whose [`HullKind`]
/// states what it found. See the module header for the orientation convention
/// and the tolerance model.
pub fn convex_hull(points: &[Vec3]) -> Hull {
    let mut pts: Vec<Vec3> = points
        .iter()
        .copied()
        .filter(|p| p.iter().all(|c| c.is_finite()))
        .collect();
    let scale = pts
        .iter()
        .flat_map(|p| p.iter().map(|c| c.abs()))
        .fold(0.0f64, f64::max);
    let eps = EPS_REL * scale.max(1.0);

    if pts.is_empty() {
        return Hull {
            verts: Vec::new(),
            faces: Vec::new(),
            kind: HullKind::Empty,
            eps,
        };
    }
    // Sort and dedup: the hull is a function of the point SET, so the build must
    // not depend on the order the caller happened to hold the cloud in.
    pts.sort_by(|a, b| lex(*a).partial_cmp(&lex(*b)).unwrap());
    pts.dedup();

    // ---- the four seed points, one dimension at a time --------------------
    let p0 = pts[0];
    let i1 = argmax(&pts, |p| dist(p, p0));
    if dist(pts[i1], p0) <= eps {
        return Hull {
            verts: vec![p0],
            faces: Vec::new(),
            kind: HullKind::Point,
            eps,
        };
    }
    let p1 = pts[i1];
    let i2 = argmax(&pts, |p| line_dist(p, p0, p1));
    if line_dist(pts[i2], p0, p1) <= eps {
        return Hull {
            verts: vec![p0, p1],
            faces: Vec::new(),
            kind: HullKind::Segment,
            eps,
        };
    }
    let p2 = pts[i2];
    let n = unit(cross(sub(p1, p0), sub(p2, p0)));
    let i3 = argmax(&pts, |p| dot(n, sub(p, p0)).abs());
    if dot(n, sub(pts[i3], p0)).abs() <= eps {
        return Hull {
            verts: planar_hull(&pts, p0, n, eps),
            faces: Vec::new(),
            kind: HullKind::Planar,
            eps,
        };
    }
    let p3 = pts[i3];

    // ---- the seed tetrahedron, every face turned outward ------------------
    let seed = [p0, p1, p2, p3];
    let mid = [
        (p0[0] + p1[0] + p2[0] + p3[0]) / 4.0,
        (p0[1] + p1[1] + p2[1] + p3[1]) / 4.0,
        (p0[2] + p1[2] + p2[2] + p3[2]) / 4.0,
    ];
    let mut verts: Vec<Vec3> = seed.to_vec();
    let mut faces: Vec<[usize; 3]> = Vec::new();
    for t in [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]] {
        let (a, b, c) = (verts[t[0]], verts[t[1]], verts[t[2]]);
        let fnv = cross(sub(b, a), sub(c, a));
        if dot(fnv, sub(mid, a)) > 0.0 {
            faces.push([t[0], t[2], t[1]]);
        } else {
            faces.push(t);
        }
    }

    // ---- beneath-beyond over the rest of the cloud ------------------------
    let mut hull = Build::new(&verts, faces);
    for &p in &pts {
        if seed.contains(&p) {
            continue;
        }
        let mut best = None;
        let mut best_d = eps;
        for (i, f) in hull.faces.iter().enumerate() {
            if let Some((nn, d)) = f.plane {
                let dd = dot(nn, p) - d;
                if dd > best_d {
                    best_d = dd;
                    best = Some(i);
                }
            }
        }
        let Some(start) = best else { continue }; // inside the hull already
        // Faces that are flat to the noise of the points can give a visible set with a hole or
        // a pinch, and no closed surface comes from that. With a wider tolerance such a face
        // counts as not visible. When no tolerance below the distance of the point helps, the
        // point is noise itself.
        let patch = std::iter::successors(Some(eps), |e| Some(e * 10.0))
            .take_while(|e| *e < best_d)
            .find_map(|e| {
                let visible = hull.flood_visible(p, e, start);
                hull.horizon(&visible).map(|h| (visible, h))
            });
        let Some((visible, horizon)) = patch else { continue };
        verts.push(p);
        hull.replace(&verts, &visible, horizon);
    }
    let faces = hull.faces.iter().map(|f| f.v).collect();

    compact(verts, faces, eps)
}

// ------------------------------------------------------------- the build --

/// The plane of a face as `(unit normal, offset)`, so `n · x = d` is the plane
/// and `n · x − d` is a true SIGNED LENGTH. A sliver face has no plane.
fn face_plane(verts: &[Vec3], f: &[usize; 3]) -> Option<(Vec3, f64)> {
    let (a, b, c) = (verts[f[0]], verts[f[1]], verts[f[2]]);
    let n = cross(sub(b, a), sub(c, a));
    let len = norm(n);
    if len <= 0.0 {
        return None;
    }
    let nn = [n[0] / len, n[1] / len, n[2] / len];
    Some((nn, dot(nn, a)))
}

/// One face of the hull under construction, with its plane.
struct Face {
    v: [usize; 3],
    plane: Option<(Vec3, f64)>,
}

/// The hull under construction. `at` maps each directed edge to its face, so the
/// neighbour over the edge `a → b` is `at[(b, a)]`.
struct Build {
    faces: Vec<Face>,
    at: HashMap<(usize, usize), usize>,
}

fn edges_of(v: [usize; 3]) -> [(usize, usize); 3] {
    [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])]
}

impl Build {
    fn new(verts: &[Vec3], faces: Vec<[usize; 3]>) -> Build {
        let mut b = Build { faces: Vec::new(), at: HashMap::new() };
        for v in faces {
            b.push(verts, v);
        }
        b
    }

    fn push(&mut self, verts: &[Vec3], v: [usize; 3]) {
        for e in edges_of(v) {
            self.at.insert(e, self.faces.len());
        }
        self.faces.push(Face { v, plane: face_plane(verts, &v) });
    }

    /// The visible set, as a flood fill from `start` through shared edges, in index
    /// order. Growing the set through adjacency (instead of testing every face on its
    /// own) is what keeps the horizon a single closed cycle, and so the rebuilt
    /// surface closed.
    fn flood_visible(&self, p: Vec3, eps: f64, start: usize) -> BTreeSet<usize> {
        let mut vis = BTreeSet::from([start]);
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            for (a, b) in edges_of(self.faces[i].v) {
                let j = self.at[&(b, a)];
                let above = self.faces[j].plane.is_some_and(|(nn, d)| dot(nn, p) - d > eps);
                if above && vis.insert(j) {
                    stack.push(j);
                }
            }
        }
        vis
    }

    /// The horizon: the directed edges of the visible faces whose opposite edge is NOT
    /// visible. `None` when they are not ONE closed loop that meets each vertex once.
    fn horizon(&self, visible: &BTreeSet<usize>) -> Option<Vec<(usize, usize)>> {
        let mut horizon: Vec<(usize, usize)> = Vec::new();
        for &i in visible {
            for (a, b) in edges_of(self.faces[i].v) {
                if !visible.contains(&self.at[&(b, a)]) {
                    horizon.push((a, b));
                }
            }
        }
        let next: HashMap<usize, usize> = horizon.iter().copied().collect();
        let first = horizon.first()?.0;
        let round = std::iter::successors(next.get(&first), |v| next.get(v)).take_while(|v| **v != first).take(horizon.len());
        (next.len() == horizon.len() && round.count() + 1 == horizon.len()).then_some(horizon)
    }

    /// Remove the visible faces and close the opening with faces to the newest
    /// vertex, over the edges of [`Build::horizon`]. The direction is the visible face's own winding, so a new
    /// face `[a, b, p]` inherits the outward orientation with no further test.
    fn replace(&mut self, verts: &[Vec3], visible: &BTreeSet<usize>, horizon: Vec<(usize, usize)>) {
        for &i in visible {
            for e in edges_of(self.faces[i].v) {
                self.at.remove(&e);
            }
        }
        // a new face takes the slot of a removed one, so no other face moves
        let ip = verts.len() - 1;
        let mut free = visible.iter().copied();
        for (a, b) in horizon {
            let v = [a, b, ip];
            let f = Face { v, plane: face_plane(verts, &v) };
            let k = free.next().unwrap_or(self.faces.len());
            for e in edges_of(v) {
                self.at.insert(e, k);
            }
            if k < self.faces.len() {
                self.faces[k] = f;
            } else {
                self.faces.push(f);
            }
        }
        // each other slot takes the last face
        let rest: Vec<usize> = free.collect();
        for k in rest.into_iter().rev() {
            self.faces.swap_remove(k);
            if let Some(f) = self.faces.get(k) {
                for e in edges_of(f.v) {
                    self.at.insert(e, k);
                }
            }
        }
    }
}

/// Drop every vertex no face uses, and renumber. An interior seed point can end
/// up unused, and `_hull_bvh` deletes exactly the same geometry
/// (`geom_interior`) before it builds its tree.
fn compact(verts: Vec<Vec3>, faces: Vec<[usize; 3]>, eps: f64) -> Hull {
    let mut map = vec![usize::MAX; verts.len()];
    let mut out: Vec<Vec3> = Vec::new();
    let mut fs: Vec<[usize; 3]> = Vec::new();
    for f in &faces {
        let mut t = [0usize; 3];
        for (k, &v) in f.iter().enumerate() {
            if map[v] == usize::MAX {
                map[v] = out.len();
                out.push(verts[v]);
            }
            t[k] = map[v];
        }
        fs.push(t);
    }
    Hull {
        verts: out,
        faces: fs,
        kind: HullKind::Solid,
        eps,
    }
}

/// The boundary polygon of a COPLANAR cloud, counter-clockwise about `n`.
///
/// The points are mapped into an orthonormal basis of the plane and run through
/// a monotone chain, then mapped back. The caller gets the flat hull's corners,
/// which is the most a flat cloud can answer; `faces` stays empty because a flat
/// hull encloses no volume.
fn planar_hull(pts: &[Vec3], origin: Vec3, n: Vec3, eps: f64) -> Vec<Vec3> {
    let u = unit(any_perp(n));
    let v = cross(n, u);
    let mut q: Vec<(f64, f64, usize)> = pts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let d = sub(*p, origin);
            (dot(d, u), dot(d, v), i)
        })
        .collect();
    q.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap());
    // how far `a` is to the right of the line `o → b`: a corner of the hull is outside it
    let bulge = |o: (f64, f64, usize), a: (f64, f64, usize), b: (f64, f64, usize)| {
        let (x, y) = (b.0 - o.0, b.1 - o.1);
        let l = (x * x + y * y).sqrt();
        if l <= eps { 0.0 } else { ((a.0 - o.0) * y - (a.1 - o.1) * x) / l }
    };
    let mut chain: Vec<(f64, f64, usize)> = Vec::new();
    for pass in 0..2 {
        // The pass may not eat into the chain the previous pass built: it stops
        // two entries above that floor, which is where `len - 2` stays valid.
        let lo = chain.len() + 2;
        let it: Vec<(f64, f64, usize)> = if pass == 0 {
            q.clone()
        } else {
            q.iter().rev().copied().collect()
        };
        for p in it {
            while chain.len() >= lo
                && bulge(chain[chain.len() - 2], chain[chain.len() - 1], p) <= eps
            {
                chain.pop();
            }
            chain.push(p);
        }
        chain.pop();
    }
    chain.iter().map(|c| pts[c.2]).collect()
}

// ------------------------------------------------- the operator `hull` (§3.6) --

/// A point set is FLAT when no point is farther from its best plane than this part of
/// its size, and it is a LINE by the same measure. Blender stores float32 (6e-8
/// relative), so a thinner set has no thickness there. The twin is `bpy/hull.py`.
pub const FLAT_REL: f64 = 1e-6;

/// Two faces of a hull are one planar facet when they are this close to one plane, as a
/// part of the size of the hull. The boolean kernels round to float32.
const FACET_REL: f64 = 2e-7;

/// The text of the error for a set with no area.
pub const NO_AREA: &str = "`hull` has no shape here: there are fewer than three points, or all \
    points lie on one line. Add a point off the line (§3.6)";

/// The text of the error for a flat set that has the sort `Solid`.
pub const FLAT_SOLID: &str = "`hull` is a solid here, but all points lie in one plane. For a \
    solid, move one shape out of the plane. For a flat region, write \
    `hull(…, flat: true)` (§3.6)";

/// The text of the error for a set that is not flat, in a hull that the text calls flat.
pub(crate) const NOT_FLAT: &str = "`hull(…, flat: true)` is a flat region, but its points do \
    not lie in one plane. Move the shapes into one plane, or remove `flat: true` for a solid \
    (§3.6)";

/// The text of the error for a flat hull of values whose points only the mesh knows.
pub(crate) const NOT_SEEN: &str = "`hull(…, flat: true)` takes flat primitives, paths and \
    points, and what you make from them. It does not take a solid or a `section` (§3.6)";

/// The number of dimensions that a point set spans, by [`FLAT_REL`], its size, and the
/// unit normal of its plane when it spans two or more.
pub fn span(pts: &[Vec3]) -> (usize, f64, Vec3) {
    let Some(&p0) = pts.first() else { return (0, 0.0, [0.0; 3]) };
    let p1 = pts[argmax(pts, |p| dist(p, p0))];
    let size = dist(p1, p0);
    if size <= EPS_REL * p0.iter().fold(0.0, |m: f64, c| m.max(c.abs())) {
        return (0, size, [0.0; 3]);
    }
    let p2 = pts[argmax(pts, |p| line_dist(p, p0, p1))];
    if line_dist(p2, p0, p1) <= FLAT_REL * size {
        return (1, size, [0.0; 3]);
    }
    let n = unit(cross(sub(p1, p0), sub(p2, p0)));
    let off = pts.iter().fold(0.0, |m: f64, p| m.max(dot(n, sub(*p, p0)).abs()));
    (if off <= FLAT_REL * size { 2 } else { 3 }, size, n)
}

/// Can the realizer read points from `g`? A place on a solid and a material have none.
pub(crate) fn has_points(g: &Geo) -> bool {
    match g {
        Geo::Xf { child, .. } | Geo::Bevel { child, .. } | Geo::Offset { child, .. } => {
            child.as_deref().is_some_and(has_points)
        }
        Geo::Group { items, .. } => items.iter().all(has_points),
        Geo::Mat4 { .. }
        | Geo::MaterialDef { .. }
        | Geo::TextureDef { .. }
        | Geo::TexOp { .. }
        | Geo::Finish { .. }
        | Geo::SurfaceSel { .. }
        | Geo::SubSurf { .. }
        | Geo::SideRef { .. }
        | Geo::Faces { .. } => false,
        _ => true,
    }
}

/// The sampled points of a flat shape or a path, for [`span`]. `None` when the value is a
/// solid, or when only the mesh knows its points. A boolean gives the points of its
/// operands, which lie in the same plane.
pub(crate) fn flat_points(g: &Geo) -> Option<Vec<Vec3>> {
    let all = |xs: &[Geo]| {
        let mut out = Vec::new();
        for x in xs {
            out.extend(flat_points(x)?);
        }
        Some(out)
    };
    match g {
        Geo::Prim { kind, params, .. } if kind == "polygon" => {
            Some(crate::geo::points(params.get("pts")?))
        }
        Geo::Prim { kind, params, .. } if kind == "annulus" => {
            let r = params.get("outer").cloned().unwrap_or_else(|| 0.5.into());
            let disc = serde_json::json!({ "r": r });
            geom::prim_rim("disc", &disc)
        }
        Geo::Prim { kind, params, .. } => geom::prim_rim(kind, params),
        Geo::Path { pts, .. } => Some(geom::path_pts_to_v3(pts)),
        Geo::Xf { mat, child: Some(c), .. } => {
            let m = geom::as_mat4(mat);
            Some(flat_points(c)?.into_iter().map(|p| m.xform_point(p)).collect())
        }
        Geo::Bevel { child: Some(c), .. }
        | Geo::Offset { child: Some(c), .. }
        | Geo::Fill { child: Some(c) } => flat_points(c),
        Geo::Op { op, a: Some(a), b: Some(b) } => {
            let mut out = flat_points(a)?;
            if op == "union" {
                out.extend(flat_points(b)?);
            }
            Some(out)
        }
        Geo::Loft { a: Some(a), b: Some(b) } => {
            let mut out = flat_points(a)?;
            out.extend(flat_points(b)?);
            Some(out)
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => all(items),
        _ => None,
    }
}

/// `n` or `-n`: the front of a flat hull in the frame `mat` (op-sem §3.6). It has a
/// positive z there, as a `disc` has. A plane that holds the z axis takes the sign from
/// y, and then from x.
pub(crate) fn front(n: Vec3, mat: &crate::mat4::Mat4) -> Vec3 {
    let o = mat.xform_point([0.0; 3]);
    let ax = |v: Vec3| sub(mat.xform_point(v), o);
    let (x, y, z) = (ax([1.0, 0.0, 0.0]), ax([0.0, 1.0, 0.0]), ax([0.0, 0.0, 1.0]));
    let det = mat.linear_det();
    for (a, b) in [(x, y), (z, x), (y, z)] {
        let up = cross(a, b);
        let s = dot(n, up) * det;
        if s.abs() > FLAT_REL * dot(up, up).sqrt() * det.abs() {
            return if s > 0.0 { n } else { n.map(|c| -c) };
        }
    }
    n
}

/// The corners of the hull of a flat set, counter-clockwise about `n`.
pub fn outline(pts: &[Vec3], n: Vec3, size: f64) -> Vec<Vec3> {
    planar_hull(pts, pts[0], n, FACET_REL * size)
}

/// The planar facets of a solid hull, as loops of its corners, counter-clockwise seen from
/// outside. A vertex inside a facet or on a straight edge goes. `None` when the faces do
/// not group into simple loops; the caller then keeps the triangles.
pub fn facets(h: &Hull, size: f64) -> Option<Vec<Vec<usize>>> {
    let tol = FACET_REL * size;
    let tri = |i: usize| h.faces[i].map(|v| h.verts[v]);
    let area = |i: usize| {
        let [a, b, c] = tri(i);
        norm(cross(sub(b, a), sub(c, a)))
    };
    let at: HashMap<(usize, usize), usize> =
        h.faces.iter().enumerate().flat_map(|(i, f)| edges_of(*f).map(|e| (e, i))).collect();
    // the largest face of a facet has the best plane, so it starts the facet
    let mut order: Vec<usize> = (0..h.faces.len()).collect();
    order.sort_by(|&i, &j| area(j).total_cmp(&area(i)).then(i.cmp(&j)));
    let mut of = vec![usize::MAX; h.faces.len()];
    let mut loops: Vec<Vec<usize>> = Vec::new();
    for s in order {
        if of[s] != usize::MAX {
            continue;
        }
        let id = loops.len();
        let (n, d) = face_plane(&h.verts, &h.faces[s])?;
        of[s] = id;
        let mut stack = vec![s];
        let mut next: BTreeMap<usize, usize> = BTreeMap::new();
        let mut members = vec![s];
        while let Some(i) = stack.pop() {
            for (a, b) in edges_of(h.faces[i]) {
                let j = *at.get(&(b, a))?;
                let flat = of[j] == usize::MAX
                    && tri(j).iter().all(|p| (dot(n, *p) - d).abs() <= tol)
                    && face_plane(&h.verts, &h.faces[j]).is_none_or(|(m, _)| dot(m, n) > 0.0);
                if flat {
                    of[j] = id;
                    stack.push(j);
                    members.push(j);
                }
            }
        }
        for i in members {
            for (a, b) in edges_of(h.faces[i]) {
                if of[at[&(b, a)]] != id && next.insert(a, b).is_some() {
                    return None;
                }
            }
        }
        let first = *next.keys().next()?;
        let mut lp = vec![first];
        while next[&lp[lp.len() - 1]] != first {
            lp.push(next[&lp[lp.len() - 1]]);
            if lp.len() > next.len() {
                return None;
            }
        }
        if lp.len() != next.len() {
            return None;
        }
        loops.push(lp);
    }
    // a vertex of two facets is on their common edge; it goes when that edge is straight
    let mut uses: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (k, lp) in loops.iter().enumerate() {
        for &v in lp {
            uses.entry(v).or_default().push(k);
        }
    }
    for (v, ks) in uses {
        if ks.len() > 2 || ks.iter().any(|&k| loops[k].len() < 4) {
            continue;
        }
        let i = loops[ks[0]].iter().position(|&x| x == v)?;
        let lp = &loops[ks[0]];
        let (a, b) = (lp[(i + lp.len() - 1) % lp.len()], lp[(i + 1) % lp.len()]);
        if line_dist(h.verts[v], h.verts[a], h.verts[b]) <= tol {
            for k in ks {
                loops[k].retain(|&x| x != v);
            }
        }
    }
    Some(loops)
}

// --------------------------------------------------------------- vectors --

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: Vec3) -> Vec3 {
    let l = norm(a);
    if l <= 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

fn dist(a: Vec3, b: Vec3) -> f64 {
    norm(sub(a, b))
}

/// The distance from `p` to the LINE through `a` and `b`.
fn line_dist(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let ab = sub(b, a);
    let l = norm(ab);
    if l <= 0.0 {
        return dist(p, a);
    }
    norm(cross(ab, sub(p, a))) / l
}

/// Any unit-length direction at right angles to `n`.
fn any_perp(n: Vec3) -> Vec3 {
    let a = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    cross(n, a)
}

fn lex(p: Vec3) -> (f64, f64, f64) {
    // Normalize the sign of zero so `-0.0` and `0.0` are one point to `dedup`.
    let z = |c: f64| if c == 0.0 { 0.0 } else { c };
    (z(p[0]), z(p[1]), z(p[2]))
}

fn argmax(pts: &[Vec3], f: impl Fn(Vec3) -> f64) -> usize {
    let mut bi = 0;
    let mut bv = f64::NEG_INFINITY;
    for (i, &p) in pts.iter().enumerate() {
        let v = f(p);
        if v > bv {
            bv = v;
            bi = i;
        }
    }
    bi
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed-seed SplitMix64. The property tests must be the same run to run,
    /// so nothing here reads a clock or the system entropy pool.
    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        /// A double in `[-1, 1)`.
        fn unit(&mut self) -> f64 {
            let m = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
            m * 2.0 - 1.0
        }
        fn point(&mut self) -> Vec3 {
            [self.unit(), self.unit(), self.unit()]
        }
    }

    fn cube(r: f64) -> Vec<Vec3> {
        let mut v = Vec::new();
        for &x in &[-r, r] {
            for &y in &[-r, r] {
                for &z in &[-r, r] {
                    v.push([x, y, z]);
                }
            }
        }
        v
    }

    fn has(h: &Hull, p: Vec3) -> bool {
        h.verts.iter().any(|q| dist(*q, p) <= 1e-9)
    }

    /// Is the surface closed? Every directed edge must have exactly one
    /// opposite. This is the invariant a mishandled epsilon breaks.
    fn closed(h: &Hull) -> bool {
        let mut e: Vec<(usize, usize)> = Vec::new();
        for f in &h.faces {
            e.push((f[0], f[1]));
            e.push((f[1], f[2]));
            e.push((f[2], f[0]));
        }
        e.iter()
            .all(|&(a, b)| e.iter().filter(|&&x| x == (b, a)).count() == 1)
    }

    #[test]
    fn a_tetrahedron_keeps_its_four_corners() {
        let p = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let h = convex_hull(&p);
        assert_eq!(h.kind, HullKind::Solid);
        assert_eq!(h.verts.len(), 4);
        assert_eq!(h.faces.len(), 4);
        assert!(p.iter().all(|&q| has(&h, q)));
        assert!(closed(&h));
        assert!((h.signed_volume() - 1.0 / 6.0).abs() < 1e-12);
    }

    #[test]
    fn a_cube_keeps_its_eight_corners_and_twelve_triangles() {
        let h = convex_hull(&cube(1.0));
        assert_eq!(h.kind, HullKind::Solid);
        assert_eq!(h.verts.len(), 8);
        assert_eq!(h.faces.len(), 12);
        assert!(cube(1.0).iter().all(|&q| has(&h, q)));
        assert!(closed(&h));
    }

    #[test]
    fn an_octahedron_keeps_its_six_corners_and_eight_faces() {
        let p: Vec<Vec3> = vec![
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ];
        let h = convex_hull(&p);
        assert_eq!(h.verts.len(), 6);
        assert_eq!(h.faces.len(), 8);
        assert!(closed(&h));
        assert!((h.signed_volume() - 4.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn the_orientation_is_outward_at_every_scale() {
        for s in [1e-3, 1.0, 1e6] {
            let h = convex_hull(&cube(s));
            // The cube of half-edge s has volume (2s)³.
            assert!((h.signed_volume() - 8.0 * s * s * s).abs() <= 1e-9 * s * s * s);
            // And every face turns away from the interior.
            for f in &h.faces {
                let (a, b, c) = (h.verts[f[0]], h.verts[f[1]], h.verts[f[2]]);
                let n = cross(sub(b, a), sub(c, a));
                for q in &h.verts {
                    assert!(dot(n, sub(*q, a)) <= 1e-9 * s * s * s);
                }
            }
        }
    }

    #[test]
    fn a_sphere_cloud_keeps_every_point() {
        let mut p: Vec<Vec3> = Vec::new();
        for i in 0..14 {
            for j in 0..14 {
                let th = std::f64::consts::PI * (i as f64 + 0.5) / 14.0;
                let ph = 2.0 * std::f64::consts::PI * (j as f64) / 14.0;
                p.push([th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()]);
            }
        }
        let h = convex_hull(&p);
        assert_eq!(h.kind, HullKind::Solid);
        assert!(closed(&h));
        // Every point of a sphere sample is extreme, so none is dropped.
        assert!(p.iter().all(|&q| has(&h, q)));
    }

    #[test]
    fn interior_points_are_dropped() {
        let mut p = cube(1.0);
        let mut r = Rng(0x000A_171A);
        for _ in 0..200 {
            let q = r.point();
            p.push([q[0] * 0.8, q[1] * 0.8, q[2] * 0.8]);
        }
        let h = convex_hull(&p);
        assert_eq!(h.verts.len(), 8, "only the cube's corners are extreme");
        assert_eq!(h.faces.len(), 12);
        assert!(closed(&h));
    }

    #[test]
    fn duplicates_change_nothing() {
        let mut p = cube(1.0);
        p.extend(cube(1.0));
        p.extend(cube(1.0));
        p.push([0.0, -0.0, 0.0]);
        p.push([-0.0, 0.0, -0.0]);
        let h = convex_hull(&p);
        assert_eq!(h.verts.len(), 8);
        assert_eq!(h.faces.len(), 12);
    }

    #[test]
    fn a_degenerate_cloud_answers_its_own_dimension() {
        let e = convex_hull(&[]);
        assert_eq!(e.kind, HullKind::Empty);
        assert!(e.faces.is_empty());

        let one = convex_hull(&[[3.0, 4.0, 5.0], [3.0, 4.0, 5.0]]);
        assert_eq!(one.kind, HullKind::Point);
        assert_eq!(one.verts.len(), 1);

        let two = convex_hull(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
        assert_eq!(two.kind, HullKind::Segment);
        assert_eq!(two.verts.len(), 2);

        let line: Vec<Vec3> = (0..9).map(|i| [i as f64, 2.0 * i as f64, 0.0]).collect();
        let l = convex_hull(&line);
        assert_eq!(l.kind, HullKind::Segment);
        assert!(l.faces.is_empty());

        let mut grid: Vec<Vec3> = Vec::new();
        for i in 0..5 {
            for j in 0..5 {
                grid.push([i as f64, j as f64, 7.0]);
            }
        }
        let g = convex_hull(&grid);
        assert_eq!(g.kind, HullKind::Planar);
        assert!(g.faces.is_empty());
        assert_eq!(g.verts.len(), 4, "the square's four corners");
        assert!((g.signed_volume() - 0.0).abs() < 1e-15);

        // Not one of them contains anything — the reference's `None` tree.
        for h in [&e, &one, &two, &l, &g] {
            assert!(!h.is_solid());
            assert!(!h.contains([0.0, 0.0, 0.0]));
            assert!(!h.contains([1.0, 1.0, 7.0]));
            assert_eq!(h.contained_fraction(&grid), 0.0);
        }
    }

    #[test]
    fn a_three_point_triangle_is_planar_not_solid() {
        let h = convex_hull(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
        assert_eq!(h.kind, HullKind::Planar);
        assert_eq!(h.verts.len(), 3);
    }

    #[test]
    fn a_nearly_coplanar_cloud_stays_closed() {
        // A 1e-9 bump on a 1-unit sheet: far above `eps` at this scale, so the
        // cloud is a real (very thin) solid and the surface must close.
        let mut p: Vec<Vec3> = Vec::new();
        let mut r = Rng(0xC0FFEE);
        for i in 0..9 {
            for j in 0..9 {
                p.push([i as f64 / 8.0, j as f64 / 8.0, 1e-9 * r.unit()]);
            }
        }
        let h = convex_hull(&p);
        assert_eq!(h.kind, HullKind::Solid);
        assert!(closed(&h));
        assert!(h.signed_volume() > 0.0);
        assert!(h.contains([0.5, 0.5, 0.0]));
        assert!(!h.contains([0.5, 0.5, 1.0]));
    }

    #[test]
    fn a_cloud_flat_under_eps_reads_as_planar() {
        // The same sheet with the bump BELOW the tolerance is flat, by the
        // module's stated law, and the caller sees `Planar`.
        let mut p: Vec<Vec3> = Vec::new();
        for i in 0..9 {
            for j in 0..9 {
                let z = if (i + j) % 2 == 0 { 1e-15 } else { -1e-15 };
                p.push([i as f64 / 8.0, j as f64 / 8.0, z]);
            }
        }
        assert_eq!(convex_hull(&p).kind, HullKind::Planar);
    }

    #[test]
    fn non_finite_points_are_dropped_and_never_panic() {
        let mut p = cube(1.0);
        p.push([f64::NAN, 0.0, 0.0]);
        p.push([0.0, f64::INFINITY, 0.0]);
        p.push([0.0, 0.0, f64::NEG_INFINITY]);
        let h = convex_hull(&p);
        assert_eq!(h.verts.len(), 8);
        assert_eq!(h.faces.len(), 12);
        assert!(!convex_hull(&[[f64::NAN, f64::NAN, f64::NAN]]).is_solid());
        assert_eq!(convex_hull(&[[f64::NAN, 0.0, 0.0]]).kind, HullKind::Empty);
    }

    #[test]
    fn containment_reads_the_cube_inside_out_and_on_the_face() {
        let h = convex_hull(&cube(1.0));
        assert!(h.contains([0.0, 0.0, 0.0]));
        assert!(h.contains([0.9999, -0.5, 0.5]));
        assert!(h.contains([1.0, 0.0, 0.0]), "on a face: inclusive");
        assert!(h.contains([1.0, 1.0, 1.0]), "on a corner: inclusive");
        assert!(!h.contains([1.001, 0.0, 0.0]));
        assert!(!h.contains([0.0, 0.0, 5.0]));
        assert_eq!(h.contained_fraction(&[]), 0.0);
        assert_eq!(
            h.contained_fraction(&[[0.0, 0.0, 0.0], [9.0, 0.0, 0.0]]),
            0.5
        );
    }

    // ---- the brute-force reference ------------------------------------

    /// The `O(n⁴)` hull: a triple spans a face when every other point sits on
    /// one side of its plane. Only the VERTEX SET is read back, because a
    /// coplanar group has many valid triangulations and none of them is the
    /// answer under test.
    fn brute_vertices(pts: &[Vec3], tol: f64) -> Vec<usize> {
        let n = pts.len();
        let mut on = vec![false; n];
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    if i == j || j == k || i == k {
                        continue;
                    }
                    let nv = cross(sub(pts[j], pts[i]), sub(pts[k], pts[i]));
                    if norm(nv) <= tol {
                        continue;
                    }
                    let u = unit(nv);
                    let mut pos = false;
                    let mut neg = false;
                    for (m, q) in pts.iter().enumerate() {
                        if m == i || m == j || m == k {
                            continue;
                        }
                        let d = dot(u, sub(*q, pts[i]));
                        if d > tol {
                            pos = true;
                        }
                        if d < -tol {
                            neg = true;
                        }
                    }
                    if !(pos && neg) {
                        on[i] = true;
                        on[j] = true;
                        on[k] = true;
                    }
                }
            }
        }
        (0..n).filter(|&i| on[i]).collect()
    }

    /// Brute-force containment: inside every face halfspace of the brute hull.
    fn brute_contains(pts: &[Vec3], p: Vec3, tol: f64) -> bool {
        let n = pts.len();
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    if i == j || j == k || i == k {
                        continue;
                    }
                    let nv = cross(sub(pts[j], pts[i]), sub(pts[k], pts[i]));
                    if norm(nv) <= tol {
                        continue;
                    }
                    let u = unit(nv);
                    let mut pos = false;
                    let mut neg = false;
                    for (m, q) in pts.iter().enumerate() {
                        if m == i || m == j || m == k {
                            continue;
                        }
                        let d = dot(u, sub(*q, pts[i]));
                        if d > tol {
                            pos = true;
                        }
                        if d < -tol {
                            neg = true;
                        }
                    }
                    if pos && neg {
                        continue;
                    }
                    // An outward face turns away from the body: flip if the
                    // body lies on the positive side.
                    let s = if pos { -1.0 } else { 1.0 };
                    if s * dot(u, sub(p, pts[i])) > tol {
                        return false;
                    }
                }
            }
        }
        true
    }

    #[test]
    fn the_hull_agrees_with_the_brute_force_hull_on_random_clouds() {
        let mut r = Rng(0x5EED_5EED);
        for trial in 0..60 {
            let n = 5 + (trial % 8);
            let pts: Vec<Vec3> = (0..n).map(|_| r.point()).collect();
            let h = convex_hull(&pts);
            let want: Vec<Vec3> = brute_vertices(&pts, 1e-9).iter().map(|&i| pts[i]).collect();
            if !h.is_solid() {
                // A random cloud of 5 points is never flat; if it were, the
                // brute force would find no face at all.
                assert!(want.is_empty(), "trial {trial}: flat but brute found faces");
                continue;
            }
            assert!(closed(&h), "trial {trial}: the surface is not closed");
            assert!(h.signed_volume() > 0.0, "trial {trial}: inward orientation");
            assert_eq!(
                h.verts.len(),
                want.len(),
                "trial {trial}: vertex count {:?} vs {:?}",
                h.verts,
                want
            );
            for q in &want {
                assert!(has(&h, *q), "trial {trial}: missing hull vertex {q:?}");
            }
            // And the containment answer agrees away from the surface.
            for _ in 0..40 {
                let q = r.point();
                let a = h.contains(q);
                let b = brute_contains(&pts, q, 1e-9);
                if a != b {
                    // Only a query within the tolerance of the surface may
                    // disagree; assert it is one.
                    let near = h.faces.iter().any(|f| {
                        let (x, y, z) = (h.verts[f[0]], h.verts[f[1]], h.verts[f[2]]);
                        let u = unit(cross(sub(y, x), sub(z, x)));
                        dot(u, sub(q, x)).abs() <= 1e-9
                    });
                    assert!(near, "trial {trial}: {q:?} {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn a_coplanar_heavy_cloud_closes_and_holds_every_input_point() {
        // The clouds `I-CARRY` reads are MESH vertices: a cylinder's two caps
        // and its side are each a large coplanar or co-cylindrical group, which
        // is the input a tolerance error opens the hull on. A QUANTIZED random
        // cloud repeats the same hazard with many exactly-coplanar triples.
        let mut cyl: Vec<Vec3> = Vec::new();
        for i in 0..24 {
            let a = 2.0 * std::f64::consts::PI * (i as f64) / 24.0;
            for &z in &[-0.5, 0.5] {
                cyl.push([a.cos(), a.sin(), z]);
                cyl.push([0.5 * a.cos(), 0.5 * a.sin(), z]); // an inner cap ring
            }
        }
        let mut r = Rng(0xB0A7);
        let mut grid: Vec<Vec3> = (0..300)
            .map(|_| {
                let p = r.point();
                [
                    (p[0] * 10.0).round() / 10.0,
                    (p[1] * 10.0).round() / 10.0,
                    (p[2] * 10.0).round() / 10.0,
                ]
            })
            .collect();
        grid.extend(cube(1.0)); // pin the extremes so the cloud is a real solid
        for cloud in [cyl, grid] {
            let h = convex_hull(&cloud);
            assert!(h.is_solid());
            assert!(closed(&h), "the surface is not closed");
            assert!(h.signed_volume() > 0.0);
            for p in &cloud {
                assert!(h.contains(*p), "the hull drops its own input {p:?}");
            }
        }
    }

    #[test]
    fn the_answer_does_not_depend_on_the_input_order() {
        let mut r = Rng(0xD1CE);
        let pts: Vec<Vec3> = (0..40).map(|_| r.point()).collect();
        let a = convex_hull(&pts);
        let mut rev = pts.clone();
        rev.reverse();
        let b = convex_hull(&rev);
        assert_eq!(a.faces.len(), b.faces.len());
        assert_eq!(a.verts.len(), b.verts.len());
        assert!((a.signed_volume() - b.signed_volume()).abs() < 1e-12);
    }

    /// Slabs, plates and wedges whose faces hold many points, each off its plane by the f32
    /// rounding: the clouds that the pieces of a break have.
    #[test]
    fn a_noisy_flat_cloud_gives_a_closed_hull() {
        let rnd = |a: usize, b: usize, c: usize| crate::vocab::hash01(&[a as f64, b as f64, c as f64, 5.0]);
        for seed in 0..400 {
            let at = [rnd(seed, 0, 90) * 2.0, rnd(seed, 0, 91), rnd(seed, 0, 92)];
            let (turn, thick) = (rnd(seed, 0, 93) * 6.0, [0.0016, 0.02, 0.3][seed % 3]);
            let cloud: Vec<Vec3> = (0..40 + seed % 90)
                .map(|i| {
                    let (x, y) = (0.2 * rnd(seed, i, 1), 0.1 * rnd(seed, i, 2));
                    // on the two faces of a slab, and on its sides
                    let z = if rnd(seed, i, 3) < 0.5 { 0.0 } else { thick };
                    let x = if i % 3 == 0 { (x * 10.0).round() / 10.0 } else { x };
                    let (s, c) = turn.sin_cos();
                    let p = [c * x - s * z, y, s * x + c * z];
                    crate::csg::quantize(std::array::from_fn(|k| p[k] + at[k]))
                })
                .collect();
            let h = convex_hull(&cloud);
            assert_eq!(h.kind, HullKind::Solid, "seed {seed}");
            let mut edges = std::collections::HashMap::new();
            for f in &h.faces {
                for (a, b) in edges_of(*f) {
                    *edges.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
                }
                let (n, d) = match face_plane(&h.verts, f) { Some(p) => p, None => continue };
                let area = norm(cross(sub(h.verts[f[1]], h.verts[f[0]]), sub(h.verts[f[2]], h.verts[f[0]])));
                // the plane of a sliver says little about a point far from it
                if area > 1e-4 {
                    let out = cloud.iter().map(|p| dot(n, *p) - d).fold(0.0, f64::max);
                    assert!(out < 2e-5, "seed {seed}: a point is {out} outside");
                }
            }
            assert!(edges.values().all(|n| *n == 0), "seed {seed}: open");
        }
    }
}
