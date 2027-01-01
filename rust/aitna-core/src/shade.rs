//! The SHADING NORMAL of a realized mesh: the normal of the surface that the
//! program describes, sampled at each triangle corner.
//!
//! `aitna/shade.py` is the Python twin; the two files keep the same functions
//! in the same order. The rule is `DECISIONS.md`, "The shading normal is the
//! normal of the denoted surface". The design is
//! `agent-plans/2026-12-28-smooth-normals.md`.
//!
//! # The model
//!
//! A mesh samples a surface. A constructor that samples a CURVED surface knows
//! the exact normal at each vertex it writes, and it records that fact in a
//! [`NormalField`] beside the mesh:
//!
//! * a [`Patch`] is one facet of a smooth piece: a triangle and the exact unit
//!   normal of the denoted surface at its three corners;
//! * a [`Rim`] is one segment of a smooth OUTLINE of a flat region: a segment
//!   and the tangent of the denoted curve at its two ends. The wall that an
//!   `extrude` raises over it reads its normals from the tangents.
//!
//! A flat face has no patch. A face with no patch takes its own geometric
//! normal, so "sharp" is the default and "smooth" is the recorded fact. No rule
//! here compares the angle between two faces of a mesh with provenance.
//!
//! # Why the field is a set, and not a layer on the triangles
//!
//! A boolean, a bevel and a solidify cut, move and re-triangulate the faces.
//! Each piece of a cut face still lies IN the facet it came from, so
//! [`corner_normals`] finds the patch of a triangle by containment: the patch
//! whose plane holds the triangle and whose area holds its centroid. An op
//! therefore only has to concatenate the fields of its operands and add the
//! facets of its own new surface. A patch whose facet was cut away matches
//! nothing. The boolean kernel sees no new face id, so no vertex moves.
//!
//! # The fallback
//!
//! An op that loses the source surface (a voxel remesh, a relief mesh, the
//! stitch of a `bridge`) calls [`crease`] on the faces it made: two faces that
//! share a vertex blend when their normals differ by less than
//! [`CREASE_DEG`]. That is an angle cutoff, and it applies to those faces only.

use crate::mat4::{Mat4, Vec3};
use crate::mesh::Mesh;
use std::collections::HashMap;

/// The fallback cutoff of [`crease`], in degrees. A regular 12-gon turns 30° at
/// each corner, so it and every coarser polygon stay sharp.
pub const CREASE_DEG: f64 = 28.0;

/// Two unit tangents closer than this (sine of the angle, about 0.06°) are one
/// tangent: the outline is smooth at the point they share.
pub const SMOOTH_SIN: f64 = 1.0e-3;

/// A stored normal must agree with the geometric normal of the face that reads
/// it by at least this cosine; otherwise the face reads its geometric normal.
const FACE_AGREE: f64 = 0.05;

/// The containment tolerance, relative to the largest coordinate of the mesh.
/// The boolean kernel and Blender store float32 (6e-8 relative); a cut vertex
/// adds a few roundings.
const MATCH_REL: f64 = 4.0e-6;

/// What a facet of a [`NormalField`] samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    /// The surface that a constructor made.
    Wall,
    /// The band that a `bevel` or a `round` puts along an edge. A smooth rim has one band.
    Strip,
    /// The corner of a `round`, between the bands.
    Fill,
    /// [`crease`] made it: the normals are a guess, and the surface can be flat here.
    Guess,
}

/// One facet of a smooth piece: a triangle and the unit normal of the denoted
/// surface at each corner, on the side the triangle winds to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    pub piece: Piece,
}

/// One segment of a smooth outline, `a` to `b`, and the unit tangent of the
/// denoted curve at each end, in the direction `a` to `b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim {
    pub a: Vec3,
    pub b: Vec3,
    pub ta: Vec3,
    pub tb: Vec3,
}

/// What a mesh knows about the smooth surfaces it samples (the module docs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NormalField {
    pub patches: Vec<Patch>,
    pub rims: Vec<Rim>,
}

pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn muls(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(crate) fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn len(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}
/// The unit vector of `a`, or zero when `a` has no direction.
pub(crate) fn unit(a: Vec3) -> Vec3 {
    let l = len(a);
    if l > 1e-300 && l.is_finite() {
        muls(a, 1.0 / l)
    } else {
        [0.0; 3]
    }
}

/// The unit geometric normal of a triangle, or zero for a triangle with no area.
pub fn face_normal(p: [Vec3; 3]) -> Vec3 {
    unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))
}

/// `n` on the side of `f`; `f` itself when `n` has no direction or does not
/// agree with `f`.
fn on_side(n: Vec3, f: Vec3) -> Vec3 {
    let n = unit(n);
    let d = dot(n, f);
    if d >= FACE_AGREE {
        n
    } else if d <= -FACE_AGREE {
        muls(n, -1.0)
    } else {
        f
    }
}

impl NormalField {
    /// Is there nothing to say (every face is flat)?
    pub fn is_empty(&self) -> bool {
        self.patches.is_empty() && self.rims.is_empty()
    }

    /// Take the patches and the rims of `o` as well.
    pub fn extend(&mut self, o: &NormalField) {
        self.patches.extend_from_slice(&o.patches);
        self.rims.extend_from_slice(&o.rims);
    }

    /// Carry the field through an affine map: a point by `M`, a tangent by the
    /// linear part of `M`, a normal by its inverse transpose (op-sem §3.2.1). A
    /// singular map collapses the surface, so the patches go.
    pub fn transform(&mut self, m: &Mat4) {
        if self.is_empty() {
            return;
        }
        let a = &m.m;
        let lin = |v: Vec3| {
            [
                a[0] * v[0] + a[1] * v[1] + a[2] * v[2],
                a[4] * v[0] + a[5] * v[1] + a[6] * v[2],
                a[8] * v[0] + a[9] * v[1] + a[10] * v[2],
            ]
        };
        for r in self.rims.iter_mut() {
            (r.a, r.b) = (m.xform_point(r.a), m.xform_point(r.b));
            (r.ta, r.tb) = (unit(lin(r.ta)), unit(lin(r.tb)));
        }
        if m.linear_det().abs() < 1e-300 {
            self.patches.clear();
            return;
        }
        // the cofactor matrix is det(M)·M⁻ᵀ, and `push` fixes the sign
        let (r0, r1, r2) = ([a[0], a[1], a[2]], [a[4], a[5], a[6]], [a[8], a[9], a[10]]);
        let c = [cross(r1, r2), cross(r2, r0), cross(r0, r1)];
        for q in std::mem::take(&mut self.patches) {
            self.record(
                q.p.map(|p| m.xform_point(p)),
                q.n.map(|n| [dot(c[0], n), dot(c[1], n), dot(c[2], n)]),
                q.piece,
            );
        }
    }

    /// Record one facet: the triangle `p` and the surface normals at its
    /// corners, in any length and on either side. A facet that is flat records
    /// nothing, because a face with no patch is flat already.
    pub fn push(&mut self, p: [Vec3; 3], n: [Vec3; 3]) {
        self.record(p, n, Piece::Wall);
    }

    /// [`NormalField::push`], with the piece of surface that the facet samples.
    fn record(&mut self, p: [Vec3; 3], n: [Vec3; 3], piece: Piece) {
        let f = face_normal(p);
        if f == [0.0; 3] {
            return;
        }
        let n = n.map(|n| on_side(n, f));
        if n.iter().all(|n| dot(*n, f) > 1.0 - 1e-14) {
            return;
        }
        self.patches.push(Patch { p, n, piece });
    }

    /// [`NormalField::record`] for a facet whose normals are known, with their side. A facet with
    /// almost no height keeps them, because its own normal is a rounding.
    fn record_known(&mut self, p: [Vec3; 3], n: [Vec3; 3]) {
        if face_normal(p) != [0.0; 3] {
            self.patches.push(Patch { p, n: n.map(unit), piece: Piece::Fill });
        }
    }

    /// Record one outline segment. A straight one records nothing.
    pub fn push_rim(&mut self, a: Vec3, b: Vec3, t: (Vec3, Vec3)) {
        let c = unit(sub(b, a));
        if c == [0.0; 3] || (dot(t.0, c) > 1.0 - 1e-14 && dot(t.1, c) > 1.0 - 1e-14) {
            return;
        }
        self.rims.push(Rim { a, b, ta: t.0, tb: t.1 });
    }
}

/// Is the outline smooth where a side that ends with tangent `t0` meets a side
/// that starts with tangent `t1`?
pub fn smooth_join(t0: Vec3, t1: Vec3) -> bool {
    dot(t0, t1) > 0.0 && len(cross(t0, t1)) < SMOOTH_SIN
}

/// The tangents at the two ends of each step of the polyline `pts` that
/// samples `pieces`. With no pieces, or with pieces that do not sample to
/// `pts`, each step is a straight line: the outline is then the polyline.
pub fn path_sides(pieces: &[crate::geo::Piece], pts: &[Vec3]) -> Vec<(Vec3, Vec3)> {
    let steps: Vec<usize> = pieces.iter().map(crate::curve::canonical_steps).collect();
    path_sides_at(pieces, pts, &steps)
}

/// [`path_sides`] with `steps[i]` steps for piece `i`.
pub(crate) fn path_sides_at(
    pieces: &[crate::geo::Piece],
    pts: &[Vec3],
    steps: &[usize],
) -> Vec<(Vec3, Vec3)> {
    use crate::curve::piece_deriv;
    let mut out: Vec<(Vec3, Vec3)> = pts
        .windows(2)
        .map(|w| {
            let c = unit(sub(w[1], w[0]));
            (c, c)
        })
        .collect();
    if steps.iter().sum::<usize>() != out.len() {
        return out;
    }
    let mut k = 0;
    for (pc, &n) in pieces.iter().zip(steps) {
        for i in 0..n {
            let c = out[k].0;
            // a curve can stop at a point (a zero derivative); its chord then
            // gives the direction
            let at = |t: f64| {
                let d = unit(piece_deriv(pc, t));
                if dot(d, c) > 0.0 { d } else { c }
            };
            out[k] = (at(i as f64 / n as f64), at((i + 1) as f64 / n as f64));
            k += 1;
        }
    }
    out
}

/// The tangents of a list of sides after the linear part of `m`.
pub fn xform_sides(sides: &[(Vec3, Vec3)], m: &Mat4) -> Vec<(Vec3, Vec3)> {
    let o = m.xform_point([0.0; 3]);
    let f = |t: Vec3| unit(sub(m.xform_point(t), o));
    sides.iter().map(|s| (f(s.0), f(s.1))).collect()
}

/// Emit one polygon of a smooth surface: the faces of [`Mesh::face`], and the
/// facet of each. `n` holds the surface normal at each corner of `loop_`.
pub fn smooth_face(m: &mut Mesh, loop_: &[u32], n: &[Vec3]) {
    let before = m.tris.len();
    m.face(loop_);
    if loop_.len() == 4 && m.tris.len() == before + 2 {
        m.quads.push(before as u32);
    }
    for i in before..m.tris.len() {
        let t = m.tris[i];
        let at = |v: u32| n[loop_.iter().position(|&x| x == v).expect("a corner of the loop")];
        m.field.push(t.map(|v| m.pos[v as usize]), t.map(at));
    }
}

// --------------------------------------------------------------------------- //
//  reading the field                                                           //
// --------------------------------------------------------------------------- //

/// The distance from `x` to the triangle `p`, and the barycentric weights of
/// the nearest point.
fn nearest(p: &[Vec3; 3], x: Vec3) -> (f64, [f64; 3]) {
    let (u, v, w) = (sub(p[1], p[0]), sub(p[2], p[0]), sub(x, p[0]));
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let (wu, wv) = (dot(w, u), dot(w, v));
    let den = uu * vv - uv * uv;
    if den > 0.0 {
        let b1 = (vv * wu - uv * wv) / den;
        let b2 = (uu * wv - uv * wu) / den;
        if b1 >= 0.0 && b2 >= 0.0 && b1 + b2 <= 1.0 {
            let q = add(p[0], add(muls(u, b1), muls(v, b2)));
            return (len(sub(x, q)), [1.0 - b1 - b2, b1, b2]);
        }
    }
    let mut best = (f64::INFINITY, [1.0, 0.0, 0.0]);
    for i in 0..3 {
        let j = (i + 1) % 3;
        let e = sub(p[j], p[i]);
        let l2 = dot(e, e);
        let t = if l2 > 0.0 { (dot(sub(x, p[i]), e) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let d = len(sub(x, add(p[i], muls(e, t))));
        if d < best.0 {
            let mut b = [0.0; 3];
            b[i] = 1.0 - t;
            b[j] = t;
            best = (d, b);
        }
    }
    best
}

/// Reads the outline of a field at an edge.
pub struct RimReader<'a> {
    rims: &'a [Rim],
    tree: Tree,
}

impl<'a> RimReader<'a> {
    pub fn new(field: &'a NormalField) -> RimReader<'a> {
        let boxes: Vec<[Vec3; 3]> = field.rims.iter().map(|r| [r.a, r.b, r.b]).collect();
        RimReader { rims: &field.rims, tree: Tree::new(&boxes) }
    }

    /// The tangents of the outline at the two ends of the edge `a` to `b`: from
    /// the rim that holds the edge, or the direction of the edge itself. An op
    /// can cut an edge, so the edge may be a part of its rim. Of two rims that
    /// both hold it, the nearer one wins, then the first one.
    pub fn side(&self, a: Vec3, b: Vec3) -> (Vec3, Vec3) {
        let c = unit(sub(b, a));
        // the 2-D boolean rounds a coordinate to a decimal grid of 1e-6
        let tol = 1e-6 + MATCH_REL * a.iter().chain(&b).fold(0.0f64, |m, x| m.max(x.abs()));
        let mut best: Option<(f64, usize, (Vec3, Vec3))> = None;
        // twice `tol`, so that a rounding in the test of the box loses no rim
        self.tree.near(a, 2.0 * tol, &mut |j| {
            let r = &self.rims[j];
            let d = sub(r.b, r.a);
            let l2 = dot(d, d);
            let at = |p: Vec3| -> (f64, f64) {
                let t = dot(sub(p, r.a), d) / l2;
                (t, len(sub(p, add(r.a, muls(d, t.clamp(0.0, 1.0))))))
            };
            let ((sa, da), (sb, db)) = (at(a), at(b));
            let e = da.max(db);
            if e > tol || best.as_ref().is_some_and(|b| (b.0, b.1) <= (e, j)) {
                return;
            }
            let sg = if dot(d, c) < 0.0 { -1.0 } else { 1.0 };
            let t = |s: f64| {
                let s = s.clamp(0.0, 1.0);
                unit(muls(add(muls(r.ta, 1.0 - s), muls(r.tb, s)), sg))
            };
            best = Some((e, j, (t(sa), t(sb))));
        });
        best.map_or((c, c), |b| b.2)
    }
}

#[cfg(test)]
thread_local! {
    /// The items that `Tree::near` gave, for the tests of the cost.
    pub(crate) static GIVEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A bounding-volume tree over triangles.
pub(crate) struct Tree {
    order: Vec<u32>,
    /// `(lo, hi, first, count, right child)`; `count` is 0 on an inner node,
    /// whose left child is the next node.
    nodes: Vec<(Vec3, Vec3, u32, u32, u32)>,
}

impl Tree {
    pub(crate) fn new(ps: &[[Vec3; 3]]) -> Tree {
        let mut t = Tree { order: (0..ps.len() as u32).collect(), nodes: Vec::new() };
        if !ps.is_empty() {
            t.build(ps, 0, ps.len());
        }
        t
    }

    fn build(&mut self, ps: &[[Vec3; 3]], lo: usize, hi: usize) -> u32 {
        let (mut a, mut b) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for &i in &self.order[lo..hi] {
            for q in &ps[i as usize] {
                for k in 0..3 {
                    a[k] = a[k].min(q[k]);
                    b[k] = b[k].max(q[k]);
                }
            }
        }
        let me = self.nodes.len();
        self.nodes.push((a, b, lo as u32, (hi - lo) as u32, 0));
        if hi - lo > 4 {
            let d = sub(b, a);
            let ax = if d[0] >= d[1] && d[0] >= d[2] { 0 } else if d[1] >= d[2] { 1 } else { 2 };
            let c = |i: u32| {
                let p = &ps[i as usize];
                p[0][ax] + p[1][ax] + p[2][ax]
            };
            let mid = (lo + hi) / 2;
            self.order[lo..hi].select_nth_unstable_by(mid - lo, |&i, &j| {
                c(i).total_cmp(&c(j)).then(i.cmp(&j))
            });
            self.build(ps, lo, mid);
            let r = self.build(ps, mid, hi);
            self.nodes[me].3 = 0;
            self.nodes[me].4 = r;
        }
        me as u32
    }

    /// Call `f` with each pair of triangles whose boxes touch, in no order, until `f` returns
    /// true. `boxes` holds the box of each triangle, from its least corner to its greatest. It
    /// walks the tree against itself, so two parts of the mesh that are apart cost one test.
    pub(crate) fn touching_pairs(&self, boxes: &[(Vec3, Vec3)], f: &mut impl FnMut(usize, usize) -> bool) {
        // six comparisons are cheap, and their answer is hard to guess: no short circuit
        let touch = |a: &(Vec3, Vec3), b: &(Vec3, Vec3)| {
            (0..3).fold(true, |t, k| t & (a.0[k] <= b.1[k]) & (b.0[k] <= a.1[k]))
        };
        // the boxes in the order of the leaves, so that a leaf reads one stretch of memory
        let boxes: Vec<(Vec3, Vec3)> = self.order.iter().map(|&i| boxes[i as usize]).collect();
        let mut stack = if self.nodes.is_empty() { Vec::new() } else { vec![(0u32, 0u32)] };
        while let Some((i, j)) = stack.pop() {
            let (a, b) = (&self.nodes[i as usize], &self.nodes[j as usize]);
            if i == j {
                if a.3 == 0 {
                    stack.extend([(i + 1, i + 1), (a.4, a.4), (i + 1, a.4)]);
                    continue;
                }
            } else if !touch(&(a.0, a.1), &(b.0, b.1)) {
                continue;
            } else if a.3 == 0 {
                stack.extend([(i + 1, j), (a.4, j)]);
                continue;
            } else if b.3 == 0 {
                stack.extend([(i, j + 1), (i, b.4)]);
                continue;
            }
            for p in a.2 as usize..(a.2 + a.3) as usize {
                let from = if i == j { p + 1 } else { b.2 as usize };
                for q in from..(b.2 + b.3) as usize {
                    if touch(&boxes[p], &boxes[q]) && f(self.order[p] as usize, self.order[q] as usize) {
                        return;
                    }
                }
            }
        }
    }

    /// Call `f` with each triangle whose box is within `eps` of `x`, in no order.
    pub(crate) fn near(&self, x: Vec3, eps: f64, f: &mut impl FnMut(usize)) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let (a, b, first, count, right) = self.nodes[i as usize];
            if (0..3).any(|k| x[k] < a[k] - eps || x[k] > b[k] + eps) {
                continue;
            }
            if count == 0 {
                stack.push(right);
                stack.push(i + 1);
            } else {
                #[cfg(test)]
                GIVEN.with(|n| n.set(n.get() + count as usize));
                for &j in &self.order[first as usize..(first + count) as usize] {
                    f(j as usize);
                }
            }
        }
    }
}

/// Reads a field at a point of a face.
pub struct Reader<'a> {
    field: &'a NormalField,
    facets: Vec<Vec3>,
    tree: Tree,
    eps: f64,
}

impl<'a> Reader<'a> {
    /// `scale` is the largest absolute coordinate of the mesh that reads.
    pub fn new(field: &'a NormalField, scale: f64) -> Reader<'a> {
        Reader {
            field,
            facets: field.patches.iter().map(|q| face_normal(q.p)).collect(),
            tree: Tree::new(&field.patches.iter().map(|q| q.p).collect::<Vec<_>>()),
            eps: 1e-9 + MATCH_REL * scale,
        }
    }

    /// The patch that holds the point `x` of a face with normal `f` and corners
    /// `poly`. `f` is zero for a face with no area, which matches by position
    /// alone. Of two patches that both hold the face, the better fit wins, then
    /// the first one.
    fn find(&self, x: Vec3, f: Vec3, poly: &[Vec3]) -> Option<(usize, [f64; 3])> {
        self.find_within(x, f, poly, 1e-3, self.eps)
    }

    /// [`Reader::find`], where `1 − cos` of the angle between the two normals is at most `turn`, and
    /// the patch is at most `eps` away.
    fn find_within(&self, x: Vec3, f: Vec3, poly: &[Vec3], turn: f64, eps: f64) -> Option<(usize, [f64; 3])> {
        let mut best: Option<(f64, usize, [f64; 3])> = None;
        self.tree.near(x, eps, &mut |j| {
            let (q, g) = (&self.field.patches[j], self.facets[j]);
            let mut off = 1.0 - dot(f, g).abs();
            if f == [0.0; 3] {
                off = 0.0;
            } else if off > turn {
                return;
            }
            let fit = poly.iter().fold(0.0f64, |m, p| m.max(dot(sub(*p, q.p[0]), g).abs()));
            if fit > eps {
                return;
            }
            let (d, b) = nearest(&q.p, x);
            if d > eps {
                return;
            }
            let score = d.max(fit) / eps + 1e3 * off;
            if best.as_ref().is_none_or(|s| score < s.0 || (score == s.0 && j < s.1)) {
                best = Some((score, j, b));
            }
        });
        best.map(|(_, j, b)| (j, b))
    }

    fn eval(&self, j: usize, b: [f64; 3], f: Vec3) -> Vec3 {
        let n = &self.field.patches[j].n;
        let v = add(add(muls(n[0], b[0]), muls(n[1], b[1])), muls(n[2], b[2]));
        on_side(v, if f == [0.0; 3] { self.facets[j] } else { f })
    }

    /// The patch that holds the point `x` of a flat region with normal `f` and outline `poly`.
    /// A boolean can leave a region a few µm thin, and the weld of a noise edge then turns its normal
    /// by some degrees. The
    /// reference can put a vertex 0.02 mm off the wall. For these the patch must hold the whole
    /// outline, but less exactly.
    fn on_region(&self, x: Vec3, f: Vec3, poly: &[Vec3]) -> Option<(usize, [f64; 3])> {
        self.find(x, f, &[x]).or_else(|| self.find_within(x, f, poly, 0.034, 30.0 * self.eps))
    }

    /// Do two flat regions, each `(normal, outline)`, lie on one smooth surface along their common
    /// line `ends`? The exact normals agree along it. The tip of a cone has no normal, and each
    /// facet of the cone has its own there. So it is enough when the two patches share a line, and
    /// agree at one end of that line.
    pub(crate) fn one_wall(&self, ends: [Vec3; 2], f: (Vec3, &[Vec3]), g: (Vec3, &[Vec3])) -> bool {
        let agree = |a: Vec3, b: Vec3| dot(a, b) > 0.0 && len(cross(a, b)) < SMOOTH_SIN;
        let normal = |x: Vec3, (n, poly): (Vec3, &[Vec3])| {
            self.on_region(x, n, poly).map_or(n, |(j, b)| self.eval(j, b, n))
        };
        if ends.iter().all(|x| agree(normal(*x, f), normal(*x, g))) {
            return true;
        }
        let mid = muls(add(ends[0], ends[1]), 0.5);
        let (Some((j, _)), Some((k, _))) = (self.on_region(mid, f.0, f.1), self.on_region(mid, g.0, g.1)) else {
            return false;
        };
        let (p, q) = (&self.field.patches[j], &self.field.patches[k]);
        let shared: Vec<_> = (0..3).flat_map(|a| (0..3).map(move |b| (a, b))).filter(|&(a, b)| len(sub(p.p[a], q.p[b])) <= self.eps).collect();
        shared.len() >= 2 && shared.iter().any(|&(a, b)| agree(on_side(p.n[a], f.0), on_side(q.n[b], g.0)))
    }

    /// The normals at the corners of a face with no width, by position alone.
    fn at_points(&self, p: [Vec3; 3]) -> Option<[Vec3; 3]> {
        let mut out = [[0.0; 3]; 3];
        for (o, x) in out.iter_mut().zip(p) {
            let (j, b) = self.find(x, [0.0; 3], &[x])?;
            *o = self.eval(j, b, [0.0; 3]);
        }
        Some(out)
    }

    /// The shading normal at each corner of the face `poly`, or `None` when the
    /// face is flat. The patch at the centroid decides that. A corner that lies
    /// outside it (a face that covers several facets of one plane) reads the
    /// patch that holds the corner.
    pub fn face(&self, poly: &[Vec3], f: Vec3) -> Option<Vec<Vec3>> {
        let c = muls(poly.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / poly.len() as f64);
        let (j, _) = self.find(c, f, poly)?;
        Some(
            poly.iter()
                .map(|&x| {
                    let (d, b) = nearest(&self.field.patches[j].p, x);
                    match (d > self.eps).then(|| self.find(x, f, poly)).flatten() {
                        Some((k, b)) => self.eval(k, b, f),
                        None => self.eval(j, b, f),
                    }
                })
                .collect(),
        )
    }
}

/// The largest absolute coordinate of a point list.
pub fn scale_of(pos: &[Vec3]) -> f64 {
    pos.iter().flatten().fold(0.0, |m, x| m.max(x.abs()))
}

/// The shading normal at each corner of each triangle of `m`: a unit vector on
/// the geometric side of the triangle. A triangle with no area and no patch
/// takes the normal of a triangle that shares a corner with it, then `+Z`.
pub fn corner_normals(m: &Mesh) -> Vec<[Vec3; 3]> {
    let geo: Vec<Vec3> =
        m.tris.iter().map(|t| face_normal(t.map(|v| m.pos[v as usize]))).collect();
    let mut at_vert: Vec<Vec3> = Vec::new();
    if geo.contains(&[0.0; 3]) {
        at_vert = vec![[0.0; 3]; m.pos.len()];
        for (t, f) in m.tris.iter().zip(&geo) {
            for &v in t {
                if at_vert[v as usize] == [0.0; 3] {
                    at_vert[v as usize] = *f;
                }
            }
        }
    }
    let smooth = smooth_corners(m, &m.field);
    m.tris
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if let Some(n) = smooth[i] {
                return n;
            }
            let f = if geo[i] != [0.0; 3] {
                geo[i]
            } else {
                t.iter()
                    .map(|&v| at_vert[v as usize])
                    .find(|n| *n != [0.0; 3])
                    .unwrap_or([0.0, 0.0, 1.0])
            };
            [f; 3]
        })
        .collect()
}

/// [`corner_normals`] of the smooth triangles alone: `None` for a flat one.
pub fn smooth_corners(m: &Mesh, field: &NormalField) -> Vec<Option<[Vec3; 3]>> {
    if field.patches.is_empty() {
        return vec![None; m.tris.len()];
    }
    let rd = Reader::new(field, scale_of(&m.pos));
    m.tris
        .iter()
        .map(|t| {
            let p = t.map(|v| m.pos[v as usize]);
            rd.face(&p, face_normal(p)).map(|n| [n[0], n[1], n[2]])
        })
        .collect()
}

/// The piece of CURVED surface that each triangle samples. `None` for a flat one, and for one
/// that only a guess of [`crease`] calls curved. The Python twin is `shade.py::pieces`.
pub fn pieces(m: &Mesh) -> Vec<Option<Piece>> {
    let mut out = vec![None; m.tris.len()];
    for piece in [Piece::Wall, Piece::Strip, Piece::Fill] {
        let patches = m.field.patches.iter().filter(|q| q.piece == piece).copied().collect();
        let smooth = smooth_corners(m, &NormalField { patches, rims: Vec::new() });
        for (o, _) in out.iter_mut().zip(smooth).filter(|(o, n)| o.is_none() && n.is_some()) {
            *o = Some(piece);
        }
    }
    out
}

// --------------------------------------------------------------------------- //
//  the ops that make new surface                                               //
// --------------------------------------------------------------------------- //

/// The corner angle of triangle `t` at corner `k`.
fn corner_angle(pos: &[Vec3], t: [u32; 3], k: usize) -> f64 {
    let p = pos[t[k] as usize];
    let a = sub(pos[t[(k + 1) % 3] as usize], p);
    let b = sub(pos[t[(k + 2) % 3] as usize], p);
    libm::atan2(len(cross(a, b)), dot(a, b))
}

/// THE FALLBACK (the module docs): blend the faces from index `from` on by the
/// angle between them, and record the result as patches.
pub fn crease(m: &mut Mesh, from: usize) {
    let lim = libm::cos(CREASE_DEG.to_radians());
    let geo: Vec<Vec3> =
        m.tris.iter().map(|t| face_normal(t.map(|v| m.pos[v as usize]))).collect();
    let mut fans: HashMap<[u64; 3], Vec<(usize, f64)>> = HashMap::new();
    let key = |v: u32| m.pos[v as usize].map(|x| (x + 0.0).to_bits());
    for (i, t) in m.tris.iter().enumerate().skip(from) {
        for k in 0..3 {
            let a = corner_angle(&m.pos, *t, k);
            fans.entry(key(t[k])).or_default().push((i, a));
        }
    }
    let mut add_: Vec<([Vec3; 3], [Vec3; 3])> = Vec::new();
    for (i, t) in m.tris.iter().enumerate().skip(from) {
        let n = t.map(|v| {
            fans[&key(v)]
                .iter()
                .filter(|(j, _)| dot(geo[*j], geo[i]) > lim)
                .fold([0.0; 3], |s, (j, a)| add(s, muls(geo[*j], *a)))
        });
        add_.push((t.map(|v| m.pos[v as usize]), n));
    }
    for (p, n) in add_ {
        m.field.record(p, n, Piece::Guess);
    }
}

/// The field of `solidify(src, …)`, whose vertices are the displaced copies of
/// `src.pos` followed by `src.pos` itself. The displaced shell is parallel to
/// the source, so it has the source normals; the source shell keeps its
/// patches; the wall over a smooth outline is normal to the outline tangent and
/// to the wall direction.
pub fn solidify_field(src: &Mesh, out: &mut Mesh) {
    out.field.patches = src.field.patches.clone();
    out.field.rims.clear();
    if src.field.is_empty() || out.pos.len() != 2 * src.pos.len() {
        return;
    }
    for (t, n) in src.tris.iter().zip(smooth_corners(src, &src.field)) {
        if let Some(n) = n {
            out.field.push(t.map(|v| out.pos[v as usize]), n);
        }
    }
    if src.field.rims.is_empty() {
        return;
    }
    let k = src.pos.len();
    let rims = RimReader::new(&src.field);
    for (a, b) in crate::solidify::boundary_edges(src) {
        let (a, b) = (a as usize, b as usize);
        let s = rims.side(src.pos[a], src.pos[b]);
        let (a1, b1) = (out.pos[a], out.pos[b]);
        let (a0, b0) = (out.pos[a + k], out.pos[b + k]);
        let na = cross(s.0, sub(a1, a0));
        let nb = cross(s.1, sub(b1, b0));
        // the wall of a planar outline is a flat quad; its two halves by the
        // diagonal `solidify` uses
        out.field.push([b1, a1, a0], [nb, na, na]);
        out.field.push([b1, a0, b0], [nb, na, nb]);
    }
}

/// The field of `surface_offset(src, …)`, which moves the vertices of `src` and
/// keeps their indexes.
pub fn offset_field(src: &Mesh, out: &mut Mesh) {
    out.field = NormalField::default();
    if src.field.is_empty() {
        return;
    }
    for (t, n) in src.tris.iter().zip(smooth_corners(src, &src.field)) {
        if let Some(n) = n {
            out.field.push(t.map(|v| out.pos[v as usize]), n);
        }
    }
    if !src.field.rims.is_empty() {
        let rims = RimReader::new(&src.field);
        for (a, b) in crate::solidify::boundary_edges(src) {
            let s = rims.side(src.pos[a as usize], src.pos[b as usize]);
            out.field.push_rim(out.pos[a as usize], out.pos[b as usize], s);
        }
    }
}

/// The strip of a bevel over one edge: its triangles and its outline. `loop_[2]`
/// and `loop_[3]` lie on the source face with normal `n0`, and `loop_[0]` and
/// `loop_[1]` on the one with normal `n1`.
pub struct Strip {
    pub tris: std::ops::Range<usize>,
    pub loop_: [u32; 4],
    /// The outline of each cut, in the same order, from the `n0` side to the `n1` side.
    pub cuts: Vec<[u32; 4]>,
    /// The triangles of a cut whose sides have more points: the cut, the triangle, and for each
    /// corner the part of the way from the end `[1]` of `loop_` to the end `[0]`.
    pub fans: Vec<(usize, [u32; 3], [f64; 3])>,
    pub n0: Vec3,
    pub n1: Vec3,
}

/// The field of a bevel. The triangles before `first_new` are the source faces,
/// pulled in; the rest are the bevel's own: the strips, then the corner fills.
///
/// * A ROUND (not `flat`) is a rolling-ball band, tangent to both faces. Where
///   the band meets a source face it has the normal of that face. Inside the
///   band the samples are at equal angles, so the angle-weighted mean of the
///   strip's facets around a vertex is the normal of the arc. Two strips are one
///   band when their edges turn by less than [`CREASE_DEG`] (a round rim). A
///   corner fill takes the strip's normal where it touches a strip, and the mean
///   of its own facets elsewhere.
/// * A CHAMFER (`flat`) is one or more flat cuts, and each cut keeps both of its long
///   edges. Along a smooth rim a cut is a cone band: at each end its normal is
///   between the two face normals there. For one cut that is the bisector, because
///   the two offsets are equal. Cut `k` of `n` is at `(k + ½)/n` of the angle. The
///   corner faces of a chamfer are flat.
/// * `known` holds new triangles whose normals the kernel computed: the faces of a ball that runs
///   over a rim (`bevel/ball.rs`).
pub fn bevel_field(
    src: &Mesh,
    out: &mut Mesh,
    first_new: usize,
    strips: &[Strip],
    flat: bool,
    known: &HashMap<usize, [Vec3; 3]>,
) {
    let mut field = NormalField { patches: src.field.patches.clone(), rims: Vec::new() };
    let mut ids: Vec<usize> = known.keys().copied().collect();
    ids.sort_unstable();
    for i in ids {
        field.record_known(out.tris[i].map(|v| out.pos[v as usize]), known[&i]);
    }
    if flat && src.field.patches.is_empty() {
        out.field = field;
        return;
    }
    let geo: Vec<Vec3> =
        out.tris.iter().map(|t| face_normal(t.map(|v| out.pos[v as usize]))).collect();
    // the normals of the source faces at each vertex
    let mut old: Vec<Vec<Vec3>> = vec![Vec::new(); out.pos.len()];
    let head = Mesh {
        pos: out.pos.clone(),
        tris: out.tris[..first_new].to_vec(),
        ..Mesh::default()
    };
    let thin = 1e-6 * scale_of(&out.pos);
    let pulled_scale = scale_of(&out.pos);
    let pulled = Reader::new(&src.field, pulled_scale);
    for (i, smooth) in smooth_corners(&head, &src.field).into_iter().enumerate() {
        let p = out.tris[i].map(|v| out.pos[v as usize]);
        // two bands can meet and leave a source face between them with no width.
        // Its normal is then a rounding: the position alone finds the source piece,
        // and both of its sides count.
        let flat_out = no_width(p, thin);
        let smooth = match flat_out {
            true => pulled
                .at_points(p)
                .or_else(|| Reader::new(&facets_of(src), pulled_scale).at_points(p)),
            false => smooth,
        };
        for k in 0..3 {
            let n = smooth.map_or(geo[i], |n| n[k]);
            if n != [0.0; 3] {
                old[out.tris[i][k] as usize].push(n);
                if flat_out {
                    old[out.tris[i][k] as usize].push(muls(n, -1.0));
                }
            }
        }
    }
    // the source normal at `v` that is nearest to `f`
    let best = |v: u32, f: Vec3| -> Option<Vec3> {
        old[v as usize].iter().copied().fold(None, |b: Option<Vec3>, n| match b {
            Some(b) if dot(b, f) >= dot(n, f) => Some(b),
            _ => Some(n),
        })
    };
    if flat {
        for s in strips {
            let [b0, b1, a1, a0] = s.loop_;
            for (k, cut) in s.cuts.iter().enumerate() {
                let t = (k as f64 + 0.5) / s.cuts.len() as f64;
                let at = |v0: u32, v1: u32| {
                    let (n0, n1) = (best(v0, s.n0).unwrap_or(s.n0), best(v1, s.n1).unwrap_or(s.n1));
                    between(n0, n1, t)
                };
                let (n0, n1) = (at(a0, b0), at(a1, b1));
                if s.fans.iter().any(|f| f.0 == k) {
                    let (a, b) = (unit(n0), unit(n1));
                    for (_, tri, part) in s.fans.iter().filter(|f| f.0 == k) {
                        let n = part.map(|x| add(muls(b, 1.0 - x), muls(a, x)));
                        field.record(tri.map(|v| out.pos[v as usize]), n, Piece::Strip);
                    }
                    continue;
                }
                let p = cut.map(|v| out.pos[v as usize]);
                field.record([p[0], p[1], p[2]], [n0, n1, n1], Piece::Strip);
                field.record([p[0], p[2], p[3]], [n0, n1, n0], Piece::Strip);
            }
        }
        out.field = field;
        return;
    }
    // the edge direction of the strip that made each new triangle
    let mut dir: Vec<Option<Vec3>> = vec![None; out.tris.len()];
    for s in strips {
        let d = unit(sub(out.pos[s.loop_[2] as usize], out.pos[s.loop_[3] as usize]));
        dir[s.tris.clone()].fill(Some(d));
    }
    // per vertex: the weighted facets around it, with the strip of each
    let mut fan: HashMap<u32, Vec<(Option<Vec3>, Vec3)>> = HashMap::new();
    for i in (first_new..out.tris.len()).filter(|i| !known.contains_key(i)) {
        if no_width(out.tris[i].map(|v| out.pos[v as usize]), thin) {
            continue; // its normal is a rounding
        }
        for k in 0..3 {
            let w = muls(geo[i], corner_angle(&out.pos, out.tris[i], k));
            fan.entry(out.tris[i][k]).or_default().push((dir[i], w));
        }
    }
    let around = |v: u32| fan.get(&v).map_or(&[][..], |f| f.as_slice());
    let lim = libm::cos(CREASE_DEG.to_radians());
    let at = |v: u32, f: Vec3, own: Option<Vec3>| match best(v, f) {
        Some(n) if dot(n, f) > BAND_TANGENT => n,
        _ => band_mean(around(v), own, lim),
    };
    // the corner fills: triangles that no strip made, joined by their vertices
    let mut patch: HashMap<u32, u32> = HashMap::new();
    fn root(patch: &mut HashMap<u32, u32>, mut v: u32) -> u32 {
        while let Some(&p) = patch.get(&v).filter(|&&p| p != v) {
            v = p;
        }
        patch.entry(v).or_insert(v);
        v
    }
    let fills: Vec<usize> = (first_new..out.tris.len()).filter(|i| dir[*i].is_none() && !known.contains_key(i)).collect();
    for &i in &fills {
        let r = out.tris[i].map(|v| root(&mut patch, v));
        let low = r[0].min(r[1]).min(r[2]);
        r.iter().for_each(|&x| {
            patch.insert(x, low);
        });
    }
    // the rim of each fill: the vertices that a strip also has, with their normals
    let mut rim: std::collections::BTreeMap<u32, Vec<(Vec3, Vec3)>> = Default::default();
    let mut met: Vec<u32> = patch.keys().copied().collect();
    met.sort_unstable();
    for v in met {
        if around(v).iter().any(|(d, _)| d.is_some()) {
            let mean = unit(band_mean(around(v), None, lim));
            let r = root(&mut patch, v);
            rim.entry(r).or_default().push((out.pos[v as usize], unit(at(v, mean, None))));
        }
    }
    let balls: HashMap<u32, (Vec3, f64)> =
        rim.iter().filter_map(|(&r, pn)| Some((r, corner_ball(pn)?))).collect();
    for i in (first_new..out.tris.len()).filter(|i| !known.contains_key(i)) {
        let t = out.tris[i];
        let ball = match dir[i] {
            None => balls.get(&root(&mut patch, t[0])),
            Some(_) => None,
        };
        let n = t.map(|v| match ball {
            Some(&(c, r)) => muls(sub(out.pos[v as usize], c), r.signum()),
            None => at(v, geo[i], dir[i]),
        });
        let piece = if dir[i].is_some() { Piece::Strip } else { Piece::Fill };
        field.record(t.map(|v| out.pos[v as usize]), n, piece);
    }
    out.field = field;
}

/// The direction at the part `t` of the angle from the unit normal `n0` to `n1`, not of
/// unit length. `t = ½` is the plain sum.
fn between(n0: Vec3, n1: Vec3, t: f64) -> Vec3 {
    let angle = libm::acos(dot(n0, n1).clamp(-1.0, 1.0));
    if t == 0.5 || angle < 1e-9 {
        return add(n0, n1);
    }
    add(muls(n0, libm::sin((1.0 - t) * angle)), muls(n1, libm::sin(t * angle)))
}

/// The ball `(centre, radius)` whose surface passes through the points `p` with the unit
/// normals `n`, by least squares on `p = c + r·n`. The rolling ball of a `round` rests in
/// such a ball at a corner of equal radii. `None` when the rim is not on one ball. The
/// radius is negative on a concave corner.
fn corner_ball(rim: &[(Vec3, Vec3)]) -> Option<(Vec3, f64)> {
    let k = 1.0 / rim.len() as f64;
    let (p0, n0) = rim
        .iter()
        .fold(([0.0; 3], [0.0; 3]), |(p, n), r| (add(p, muls(r.0, k)), add(n, muls(r.1, k))));
    let (num, den) = rim.iter().fold((0.0, 0.0), |(a, b), (p, n)| {
        let d = sub(*n, n0);
        (a + dot(sub(*p, p0), d), b + dot(d, d))
    });
    if rim.len() < 4 || den < 1e-6 {
        return None;
    }
    let r = num / den;
    let c = sub(p0, muls(n0, r));
    let fits = |(p, n): &(Vec3, Vec3)| {
        let e = sub(sub(*p, c), muls(*n, r));
        dot(e, e).sqrt() < BALL_FIT * r.abs()
    };
    rim.iter().all(fits).then_some((c, r))
}

/// How far a rim point can be from the corner ball, as a part of the radius.
const BALL_FIT: f64 = 0.02;

/// The mean of the facets around a vertex of a round, for a facet of the strip
/// with edge direction `own` (`None` for a corner fill).
fn band_mean(fan: &[(Option<Vec3>, Vec3)], own: Option<Vec3>, lim: f64) -> Vec3 {
    let on_strip = fan.iter().any(|(d, _)| d.is_some());
    fan.iter()
        .filter(|(d, _)| match (d, own) {
            (Some(d), Some(o)) => dot(*d, o).abs() > lim,
            (d, None) => d.is_some() == on_strip,
            (None, Some(_)) => false,
        })
        .fold([0.0; 3], |s, (_, w)| add(s, *w))
}

/// Is the triangle `p` thinner than `thin`?
fn no_width(p: [Vec3; 3], thin: f64) -> bool {
    let e = [sub(p[1], p[0]), sub(p[2], p[0]), sub(p[2], p[1])];
    let long = e.iter().fold(0.0f64, |m, e| m.max(len(*e)));
    len(cross(e[0], e[1])) <= thin * long
}

/// Each triangle of `m` as a patch with its own flat normal.
fn facets_of(m: &Mesh) -> NormalField {
    let patch = |t: &[u32; 3]| {
        let p = t.map(|v| m.pos[v as usize]);
        Patch { p, n: [face_normal(p); 3], piece: Piece::Wall }
    };
    NormalField { patches: m.tris.iter().map(patch).collect(), rims: Vec::new() }
}

/// A band facet and the source face it is tangent to differ by less than half
/// of one arc step, which is at most 45°. A source face the band only ENDS on
/// is steeper than this cosine allows.
const BAND_TANGENT: f64 = 0.6;
