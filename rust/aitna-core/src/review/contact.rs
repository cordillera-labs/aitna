//! When do two parts touch? The contact graph that `W-FLOAT` and `I-LOOSE` read, the
//! piece count, and the neighbour of a part that touches nothing. The reference is `aitna/bpy/contact.py`.
//!
//! # The contract
//!
//! ```text
//! touch(A, B)  ⟺  a triangle t of A and a triangle t' of B have  d(t, t') ≤ s(t) + s(t') + r
//! ```
//!
//! `d` is the distance of the two closed triangles, 0 when they meet. The tolerance is only
//! what the two MESHES lose. It is no share of a size, so the answer is the same for a model
//! at each scale (DECISIONS, "Contact is touch or overlap, with no share of a size").
//!
//! `s(t)` is the chord error of the triangle `t` ([`chord_error`]). The sagitta of an edge
//! `p q` is `|(q − p)·(n_q − n_p)| / (4 (1 + cos(θ/2)))`, with `n` the shading normal of the
//! denoted surface at a corner (`shade::corner_normals`) and `θ` the angle of the two
//! normals. On an arc of radius `R` that is `R (1 − cos(θ/2))`, because the numerator is
//! `4R sin²(θ/2)`. An edge along the axis of a cylinder adds nothing, and a flat face has 0.
//! `r` is the rounding: 8 f32 steps at the largest coordinate of the two islands.
//!
//! THE ERROR HAS ONE SIDE. Two parts that touch are never apart here. A gap that is finer
//! than the two meshes can show reads as a touch.
//!
//! The predicate asks for the distance of two triangles and not of a vertex and a face: two
//! round bars that cross touch between their vertices.
//!
//! # The cost
//!
//! There is no limit on the number of islands. The pairs come from a tree over the boxes of
//! the islands, and a pair that changes neither the piece count nor the graph of the parts
//! is not measured. The 82 760 islands of `speedway` take about 15 s.
//!
//! # A joint with play holds its part
//!
//! A hub turns on its pin with a gap all round, so the two do not touch. [`held`] says when a
//! joint is the reason. The joint CARRIES the part, and does not carry the other one. One of
//! the two is the pin: a point of the axis is inside it. The other one is the first thing
//! after the pin in each direction across the axis.
//!
//! The rim of a wheel is round its axis too, and its own hub comes first, so a rim that
//! misses its spokes floats. The lip of an intake is round its rotor, and no joint carries
//! the lip, so it floats too: a joint hangs its load on the base and not the base on the load.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{
    aabb, boxes_touch, build_node, cross, dist, dot, inside, obj_name, solid_of, sub, tri_of,
    tri_tri_intersect, Bvh, BvhNode, Island, Solid, UnionFind, GAP_REL, WELD_REL,
};
use crate::ir::AssetIR;
use crate::mat4::Vec3;
use crate::realize::Mesh;
use crate::rigmath;
use crate::synthesize::point_tri_dist2;

/// One island with the chord error of each of its triangles.
struct Body {
    island: Island,
    /// The part that it belongs to.
    owner: usize,
    sag: Vec<f64>,
    most: f64,
    far: f64,
}

/// The contact of a scene.
pub(super) struct Contact {
    /// `part -> the OTHER parts it touches`.
    pub touch: HashMap<String, HashSet<String>>,
    /// The islands, merged where they touch.
    pub pieces: usize,
    pub islands: usize,
}

/// The most that the denoted surface leaves the flat triangle.
///
/// `e` holds the sagitta of each edge. The surface over the triangle is a quadratic form to
/// the second order, so its height at the barycentric point `λ` is `4 Σ λi λj e_ij`. The
/// largest value is on the longest edge, or inside: then it is
/// `4 e0 e1 e2 / (2 (e0 e1 + e1 e2 + e2 e0) − e0² − e1² − e2²)`. On a sphere that is the
/// centre of an acute triangle, a third more than its edge.
fn chord_error(p: [Vec3; 3], n: [Vec3; 3]) -> f64 {
    let [x, y, z] = [(1, 2), (2, 0), (0, 1)].map(|(i, j): (usize, usize)| {
        let half = (0.5 * (1.0 + dot(n[i], n[j]))).max(0.0).sqrt(); // cos(θ/2)
        dot(sub(p[j], p[i]), sub(n[j], n[i])).abs() / (4.0 * (1.0 + half))
    });
    let edge = x.max(y).max(z);
    let inside = x < y + z && y < z + x && z < x + y;
    if !inside {
        return edge;
    }
    let den = 2.0 * (x * y + y * z + z * x) - x * x - y * y - z * z;
    if den > 0.0 { edge.max(4.0 * x * y * z / den) } else { edge }
}

/// [`chord_error`] of each triangle of a mesh that knows its smooth surfaces.
pub(super) fn chord_errors(mesh: &Mesh) -> Arc<[f64]> {
    let normals = crate::shade::corner_normals(mesh);
    mesh.tris.iter().zip(&normals).map(|(t, n)| chord_error(t.map(|v| mesh.pos[v as usize]), *n)).collect()
}

/// The islands of a mesh, as `super::islands_of`, in one pass over the triangles.
fn bodies_of(mesh: &Mesh, chords: &[f64], owner: usize, out: &mut Vec<Body>) {
    let n = mesh.pos.len();
    if n == 0 {
        return;
    }
    let (lo, hi) = aabb(&mesh.pos);
    let weld = WELD_REL * dist(lo, hi);
    let mut uf = UnionFind::new(n);
    if weld > 0.0 {
        let key = |p: Vec3| p.map(|x| (x / weld).floor() as i64);
        let mut grid: HashMap<[i64; 3], usize> = HashMap::new();
        // `head` and `next` are one list of vertices for each cell.
        let mut next = vec![usize::MAX; n];
        for (i, &p) in mesh.pos.iter().enumerate() {
            let k = key(p);
            for d in 0..27i64 {
                let nk = [k[0] + d % 3 - 1, k[1] + d / 3 % 3 - 1, k[2] + d / 9 - 1];
                let mut j = grid.get(&nk).copied().unwrap_or(usize::MAX);
                while j != usize::MAX {
                    if dist(p, mesh.pos[j]) <= weld {
                        uf.union(i, j);
                    }
                    j = next[j];
                }
            }
            let old = grid.insert(k, i);
            next[i] = old.unwrap_or(usize::MAX);
        }
    }
    for t in &mesh.tris {
        uf.union(t[0] as usize, t[1] as usize);
        uf.union(t[1] as usize, t[2] as usize);
    }
    let mut slot: HashMap<usize, usize> = HashMap::new();
    let mut local = vec![0usize; n];
    let mut verts: Vec<Vec<Vec3>> = Vec::new();
    for (i, (at, p)) in local.iter_mut().zip(&mesh.pos).enumerate() {
        let s = *slot.entry(uf.find(i)).or_insert_with(|| {
            verts.push(Vec::new());
            verts.len() - 1
        });
        *at = verts[s].len();
        verts[s].push(*p);
    }
    let mut tris: Vec<Vec<[usize; 3]>> = vec![Vec::new(); verts.len()];
    let mut sags: Vec<Vec<f64>> = vec![Vec::new(); verts.len()];
    for (t, sag) in mesh.tris.iter().zip(chords) {
        let s = slot[&uf.find(t[0] as usize)];
        tris[s].push(t.map(|v| local[v as usize]));
        sags[s].push(*sag);
    }
    for ((verts, tris), sag) in verts.into_iter().zip(tris).zip(sags) {
        // a vertex that no triangle uses is no piece of the part
        if tris.is_empty() {
            continue;
        }
        let (lo, hi) = aabb(&verts);
        let bvh = Bvh::build(&verts, &tris);
        let far = lo.iter().chain(&hi).fold(0.0f64, |m, x| m.max(x.abs()));
        let most = sag.iter().copied().fold(0.0, f64::max);
        out.push(Body { island: Island { verts, tris, lo, hi, bvh }, owner, sag, most, far });
    }
}

/// The squared distance of two segments.
fn seg_seg_dist2(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f64 {
    let (d1, d2, r) = (sub(q1, p1), sub(q2, p2), sub(p1, p2));
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let clamp = |x: f64| x.clamp(0.0, 1.0);
    let (s, t);
    if a <= 0.0 && e <= 0.0 {
        return dot(r, r);
    }
    if a <= 0.0 {
        s = 0.0;
        t = clamp(f / e);
    } else {
        let c = dot(d1, r);
        if e <= 0.0 {
            t = 0.0;
            s = clamp(-c / a);
        } else {
            let b = dot(d1, d2);
            let den = a * e - b * b;
            let s0 = if den > 1e-14 * a * e { clamp((b * f - c * e) / den) } else { 0.0 };
            let t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t = 0.0;
                s = clamp(-c / a);
            } else if t0 > 1.0 {
                t = 1.0;
                s = clamp((b - c) / a);
            } else {
                t = t0;
                s = s0;
            }
        }
    }
    let at = |p: Vec3, d: Vec3, s: f64| -> Vec3 { std::array::from_fn(|k| p[k] + d[k] * s) };
    let w = sub(at(p1, d1, s), at(p2, d2, t));
    dot(w, w)
}

fn tri_tri_dist2(a: [Vec3; 3], b: [Vec3; 3]) -> f64 {
    if tri_tri_intersect(a, b) {
        return 0.0;
    }
    let mut d = f64::INFINITY;
    for k in 0..3 {
        d = d.min(point_tri_dist2(a[k], b)).min(point_tri_dist2(b[k], a));
        for m in 0..3 {
            d = d.min(seg_seg_dist2(a[k], a[(k + 1) % 3], b[m], b[(m + 1) % 3]));
        }
    }
    d
}

fn box_box_dist2(a: &BvhNode, b: &BvhNode) -> f64 {
    (0..3).map(|d| (a.lo[d] - b.hi[d]).max(b.lo[d] - a.hi[d]).max(0.0).powi(2)).sum()
}

/// The predicate of the module note, for two islands.
fn islands_touch(a: &Body, b: &Body) -> bool {
    let r = rounding(a.far, b.far);
    let (Some(ta), Some(tb)) = (&a.island.bvh, &b.island.bvh) else { return false };
    let most = a.most + b.most + r;
    let mut stack = vec![(0usize, 0usize)];
    while let Some((i, j)) = stack.pop() {
        let (na, nb) = (&ta.nodes[i], &tb.nodes[j]);
        if box_box_dist2(na, nb) > most * most {
            continue;
        }
        match (na.count > 0, nb.count > 0) {
            (true, true) => {
                for &x in &ta.order[na.start..na.start + na.count] {
                    for &y in &tb.order[nb.start..nb.start + nb.count] {
                        let tol = a.sag[x] + b.sag[y] + r;
                        if tri_tri_dist2(tri_of(&a.island, x), tri_of(&b.island, y)) <= tol * tol {
                            return true;
                        }
                    }
                }
            }
            (true, false) => stack.extend([(i, nb.left), (i, nb.right)]),
            (false, true) => stack.extend([(na.left, j), (na.right, j)]),
            (false, false) => stack.extend([
                (na.left, nb.left),
                (na.left, nb.right),
                (na.right, nb.left),
                (na.right, nb.right),
            ]),
        }
    }
    false
}

fn rounding(a: f64, b: f64) -> f64 {
    8.0 * f64::from(f32::EPSILON) * a.max(b)
}

/// Measure the contact of the parts, in world space. `chords` holds the [`chord_errors`] of each
/// part, in the frame of its own: the rest pose moves a part and does not scale it.
pub(super) fn measure(parts: &[(String, Mesh)], chords: &[Arc<[f64]>]) -> Contact {
    let mut bodies: Vec<Body> = Vec::new();
    for (i, ((_, m), sag)) in parts.iter().zip(chords).enumerate() {
        bodies_of(m, sag, i, &mut bodies);
    }
    let mut out = Contact { touch: HashMap::new(), pieces: 0, islands: bodies.len() };
    if bodies.is_empty() {
        return out;
    }
    let boxes: Vec<(Vec3, Vec3)> = bodies.iter().map(|b| (b.island.lo, b.island.hi)).collect();
    let mut order: Vec<usize> = (0..bodies.len()).collect();
    let mut nodes: Vec<BvhNode> = Vec::new();
    build_node(&boxes, &mut order, 0, bodies.len(), &mut nodes);
    let most = bodies.iter().map(|b| b.most).fold(0.0, f64::max);
    let far = bodies.iter().map(|b| b.far).fold(0.0, f64::max);
    let mut uf = UnionFind::new(bodies.len());
    let mut linked: HashSet<(usize, usize)> = HashSet::new();
    for (i, a) in bodies.iter().enumerate() {
        let x = a.owner;
        let widest = a.most + most + rounding(a.far, far);
        let mut stack = vec![0usize];
        while let Some(k) = stack.pop() {
            let n = &nodes[k];
            if !boxes_touch(a.island.lo, a.island.hi, n.lo, n.hi, widest) {
                continue;
            }
            if n.count == 0 {
                stack.extend([n.left, n.right]);
                continue;
            }
            for &j in order[n.start..n.start + n.count].iter().filter(|&&j| j > i) {
                let b = &bodies[j];
                let y = b.owner;
                let key = (x.min(y), x.max(y));
                if uf.find(i) == uf.find(j) && (x == y || linked.contains(&key)) {
                    continue;
                }
                let tol = a.most + b.most + rounding(a.far, b.far);
                if boxes_touch(a.island.lo, a.island.hi, b.island.lo, b.island.hi, tol)
                    && islands_touch(a, b)
                {
                    uf.union(i, j);
                    if x != y {
                        linked.insert(key);
                    }
                }
            }
        }
    }
    out.pieces = (0..bodies.len()).filter(|&i| uf.find(i) == i).count();
    for &(x, y) in &linked {
        let (a, b) = (&parts[x].0, &parts[y].0);
        out.touch.entry(a.clone()).or_default().insert(b.clone());
        out.touch.entry(b.clone()).or_default().insert(a.clone());
    }
    out
}

// ------------------------------------------------------------ a neighbour --

/// Two distances that differ by a smaller share are equal. Then the first part is the neighbour,
/// so that the two kernels name the same one.
const TIE: f64 = 1e-4;

/// The distance of two surfaces, when it is smaller than `most`.
fn gap(a: &Island, b: &Island, most: f64) -> Option<f64> {
    let (ta, tb) = (a.bvh.as_ref()?, b.bvh.as_ref()?);
    let mut best = most * most;
    let mut found = false;
    let mut stack = vec![(0usize, 0usize, box_box_dist2(&ta.nodes[0], &tb.nodes[0]))];
    while let Some((i, j, least)) = stack.pop() {
        if least >= best {
            continue;
        }
        let (na, nb) = (&ta.nodes[i], &tb.nodes[j]);
        let mut next = match (na.count > 0, nb.count > 0) {
            (true, true) => {
                for &x in &ta.order[na.start..na.start + na.count] {
                    for &y in &tb.order[nb.start..nb.start + nb.count] {
                        let d = tri_tri_dist2(tri_of(a, x), tri_of(b, y));
                        if d < best {
                            (best, found) = (d, true);
                        }
                    }
                }
                continue;
            }
            (true, false) => vec![(i, nb.left), (i, nb.right)],
            (false, true) => vec![(na.left, j), (na.right, j)],
            (false, false) => {
                vec![(na.left, nb.left), (na.left, nb.right), (na.right, nb.left), (na.right, nb.right)]
            }
        }
        .into_iter()
        .map(|(i, j)| (i, j, box_box_dist2(&ta.nodes[i], &tb.nodes[j])))
        .collect::<Vec<_>>();
        next.sort_by(|x, y| y.2.total_cmp(&x.2)); // the nearest comes off the stack first
        stack.extend(next);
    }
    found.then(|| best.sqrt())
}

/// The first of the nearest parts of `p`. `most(q)` is the largest distance that counts for `q`.
fn first_near(
    solids: &[Arc<Solid>],
    boxes: &[(Vec3, Vec3)],
    p: usize,
    most: impl Fn(usize) -> f64,
) -> Option<(usize, f64)> {
    let (lo, hi) = boxes[p];
    let apart = |q: usize| {
        let (l, h) = boxes[q];
        (0..3).map(|d| (lo[d] - h[d]).max(l[d] - hi[d]).max(0.0).powi(2)).sum::<f64>().sqrt()
    };
    let mut ask: Vec<(f64, usize)> = (0..solids.len())
        .filter(|&q| q != p && solids[q].bvh.is_some())
        .map(|q| (apart(q), q))
        .filter(|&(d, q)| d <= most(q))
        .collect();
    ask.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut near: Vec<(usize, f64)> = Vec::new();
    let mut best = f64::INFINITY;
    for (least, q) in ask {
        let limit = best * (1.0 + TIE);
        if least > limit {
            break;
        }
        // one step more than the limit, because `gap` wants a smaller one
        if let Some(d) = gap(&solids[p], &solids[q], limit.min(most(q)) * (1.0 + 1e-12)) {
            best = best.min(d);
            near.push((q, d));
        }
    }
    near.into_iter().filter(|&(_, d)| d <= best * (1.0 + TIE)).min_by_key(|&(q, _)| q)
}

/// The nearest other part, and its distance.
pub(super) fn nearest(solids: &[Arc<Solid>], boxes: &[(Vec3, Vec3)], p: usize) -> Option<(usize, f64)> {
    first_near(solids, boxes, p, |_| f64::INFINITY)
}

/// The nearest of the parts that stand beside `p`: the gap is at most [`GAP_REL`] of the longest
/// side of the smaller of the two.
pub(super) fn beside(solids: &[Arc<Solid>], boxes: &[(Vec3, Vec3)], p: usize) -> Option<(usize, f64)> {
    let side = |i: usize| (0..3).map(|d| boxes[i].1[d] - boxes[i].0[d]).fold(0.0, f64::max);
    first_near(solids, boxes, p, |q| GAP_REL * side(p).min(side(q)))
}

// ------------------------------------------------------ a joint with play --

/// The directions across the axis that [`held`] reads.
const ROUND: usize = 8;
/// The most points on the axis that [`held`] reads for one part and one joint.
const ALONG: usize = 64;

/// The distances from `c` along the unit vector `d` at which the ray meets the surface.
fn hits(s: &Island, c: Vec3, d: Vec3) -> Vec<f64> {
    let Some(tree) = &s.bvh else { return Vec::new() };
    let mut out = Vec::new();
    let mut stack = vec![0usize];
    while let Some(i) = stack.pop() {
        let n = &tree.nodes[i];
        let (mut near, mut far) = (0.0f64, f64::INFINITY);
        for k in 0..3 {
            if d[k].abs() < 1e-15 {
                if c[k] < n.lo[k] || c[k] > n.hi[k] {
                    far = -1.0;
                }
                continue;
            }
            let (a, b) = ((n.lo[k] - c[k]) / d[k], (n.hi[k] - c[k]) / d[k]);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        if near > far {
            continue;
        }
        if n.count == 0 {
            stack.extend([n.left, n.right]);
            continue;
        }
        for &t in &tree.order[n.start..n.start + n.count] {
            let [p, q, r] = tri_of(s, t);
            let (e, f, o) = (sub(q, p), sub(r, p), sub(c, p));
            let h = cross(d, f);
            let det = dot(e, h);
            if det.abs() < 1e-300 {
                continue;
            }
            let u = dot(o, h) / det;
            let g = cross(o, e);
            let v = dot(d, g) / det;
            let at = dot(f, g) / det;
            if u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 && at >= 0.0 {
                out.push(at);
            }
        }
    }
    out
}

/// The parts of `ask` that a joint holds with play (the module note).
pub(super) fn held(ir: &AssetIR, parts: &[(String, Mesh)], ask: &[String]) -> HashSet<String> {
    let mut out = HashSet::new();
    let turning = |k: &str| matches!(k, "hinge" | "spin" | "slide");
    if ask.is_empty() || !ir.joints.iter().any(|j| turning(&j.kind)) {
        return out;
    }
    let up: HashMap<&str, Option<&str>> =
        ir.joints.iter().map(|j| (j.id.as_str(), j.parent.as_deref())).collect();
    let mut load: HashMap<String, HashSet<&str>> = HashMap::new();
    for p in &ir.parts {
        let mut at = p.owner.as_deref();
        let above = load.entry(obj_name(&p.id)).or_default();
        while let Some(j) = at.filter(|j| up.contains_key(j)) {
            if !above.insert(j) {
                break;
            }
            at = up[j];
        }
    }
    let dofs = ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect();
    let worlds = rigmath::joint_worlds(&crate::anim::joints_of(ir), &dofs);
    let solids: Vec<Island> = parts.iter().map(|(_, m)| solid_of(m)).collect();
    let carried = |i: usize, j: &str| load.get(&parts[i].0).is_some_and(|l| l.contains(j));
    for (p, (name, mesh)) in parts.iter().enumerate() {
        if !ask.contains(name) || mesh.pos.is_empty() {
            continue;
        }
        for j in ir.joints.iter().filter(|j| turning(&j.kind)) {
            let Some(w) = worlds.get(&j.id) else { continue };
            let o = w.xform_point([0.0; 3]);
            let tip = std::array::from_fn(|d| j.axis.get(d).copied().unwrap_or(0.0));
            let a = sub(w.xform_point(tip), o);
            let len = dot(a, a).sqrt();
            if len < 1e-12 {
                continue;
            }
            let a = a.map(|x| x / len);
            if !carried(p, &j.id) {
                continue;
            }
            let others: Vec<usize> = (0..parts.len())
                .filter(|&q| !carried(q, &j.id) && !parts[q].1.pos.is_empty())
                .collect();
            // Between two neighbour vertices along the axis the section of the part is of
            // one kind, so the middle of each such slab is enough.
            let mut at: Vec<f64> = mesh.pos.iter().map(|&v| dot(sub(v, o), a)).collect();
            at.sort_by(f64::total_cmp);
            let least = 1e-6 * (at[at.len() - 1] - at[0]);
            let mut mids: Vec<f64> =
                at.windows(2).filter(|w| w[1] - w[0] > least).map(|w| 0.5 * (w[0] + w[1])).collect();
            if mids.len() > ALONG {
                let n = mids.len();
                mids = (0..ALONG).map(|k| mids[k * n / ALONG]).collect();
            }
            let least_axis = (0..3).min_by(|&x, &y| a[x].abs().total_cmp(&a[y].abs())).unwrap_or(0);
            let u = cross(a, std::array::from_fn(|d| if d == least_axis { 1.0 } else { 0.0 }));
            let u = u.map(|x| x / dot(u, u).sqrt());
            let v = cross(a, u);
            let round = |pin: usize, hub: usize, c: Vec3| {
                inside(&solids[pin], c)
                    && (0..ROUND).all(|k| {
                        let (s, t) = libm::sincos(std::f64::consts::TAU * k as f64 / ROUND as f64);
                        let d: Vec3 = std::array::from_fn(|i| t * u[i] + s * v[i]);
                        let first = |i: usize, from: f64| {
                            hits(&solids[i], c, d).into_iter().filter(|&x| x >= from).fold(f64::INFINITY, f64::min)
                        };
                        let edge = first(pin, 0.0);
                        let to = first(hub, edge);
                        to.is_finite()
                            && (0..parts.len()).all(|i| i == pin || i == hub || first(i, edge) >= to)
                    })
            };
            let hit = mids.iter().any(|&t| {
                let c: Vec3 = std::array::from_fn(|d| o[d] + a[d] * t);
                others.iter().any(|&q| round(q, p, c) || round(p, q, c))
            });
            if hit {
                out.insert(name.clone());
                break;
            }
        }
    }
    out
}
