//! The exact extent of a shape: how far it reaches in a direction, with a proof or not at all.
//!
//! `h(s, d) = max over s of d·x`. The box of a shape is six calls ([`bounds`]). No mesh is read:
//! a number of the value layer does not depend on the tessellation.
//!
//! - A transform moves the direction and not a box: `h(M·s + t, d) = h(s, Mᵀd) + d·t`.
//! - A union, a group and a hull have the greatest `h` of their items.
//! - An outline has the stationary points of its exact pieces ([`curve::piece_linear_range`]).
//! - A cut, an intersection and a bevel can only remove. So the answer of the body stays when ONE
//!   of its farthest points stays. [`Reach::at`] holds such points, and [`side`] says whether a
//!   point is outside another shape for certain. No point left means no proof, and the answer is
//!   an error and never an estimate.
//!
//! The Python twin is `aitna/bpy/extent.py`.

use std::f64::consts::{PI, TAU};

use crate::bent_extent;
use crate::curve;
use crate::frame_law;
use crate::geo::{Geo, Piece};
use crate::exactnum::{nums3, Exact, Num};
use crate::geom::{self, as_mat4};
use crate::loft;
use crate::mat4::{DirLaw, Mat4, Vec3};
use crate::outlines::{add, cross, dot, facing, is_flat, len, mul, ngon, outline, param, sub, vec3};

/// A farthest point, and the distance on the surface from it to the nearest edge of the shape (a
/// lower bound). A bevel of a smaller width leaves the point.
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub p: Vec3,
    pub clear: f64,
}

/// How far a shape reaches in one direction, and some of the points that reach it.
#[derive(Clone, Debug)]
pub struct Reach {
    pub h: f64,
    pub at: Vec<Touch>,
}

/// Why there is no proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// A boolean takes each farthest point that is known.
    Cut,
    Intersect,
    Bevel,
    /// The word of an operation whose exact extent has no formula here.
    Form(&'static str),
}

type Answer = Result<Option<Reach>, No>;

/// Not `libm::hypot`: the Python twin has the same bits.
fn hypot(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}
fn zero(x: f64, d: Vec3) -> bool {
    x.abs() <= 1e-12 * len(d)
}

/// `Mᵀd` and `d·t`.
fn pull(m: &Mat4, d: Vec3) -> (Vec3, f64) {
    let o = m.xform_point([0.0; 3]);
    let mut out = [0.0; 3];
    for (i, x) in out.iter_mut().enumerate() {
        let mut e = [0.0; 3];
        e[i] = 1.0;
        *x = dot(d, m.xform_dir(e, DirLaw::Vector));
    }
    (out, dot(d, o))
}

/// The least factor by which `m` can shrink a length: a lower bound, exact for a similarity.
fn least_scale(m: &Mat4) -> f64 {
    let c: Vec<Vec3> = (0..3)
        .map(|i| {
            let mut e = [0.0; 3];
            e[i] = 1.0;
            m.xform_dir(e, DirLaw::Vector)
        })
        .collect();
    let n = [len(c[0]), len(c[1]), len(c[2])];
    let square = dot(c[0], c[1]).abs() + dot(c[0], c[2]).abs() + dot(c[1], c[2]).abs();
    let most = n[0].max(n[1]).max(n[2]);
    if square <= 1e-9 * most * most {
        return n[0].min(n[1]).min(n[2]);
    }
    // det / (product of the two greatest singular values) ≥ det / most²·3
    m.linear_det().abs() / (3.0 * most * most)
}

/// Keep the touches that reach `h`, for a value that has the size `size`.
fn reach(h: f64, d: Vec3, all: Vec<Touch>) -> Reach {
    let size = all.iter().fold(h.abs(), |m, t| m.max(len(t.p) * len(d)));
    let at = all.into_iter().filter(|t| dot(t.p, d) >= h - 1e-10 * size).collect();
    Reach { h, at }
}

fn best(all: Vec<Touch>, d: Vec3) -> Answer {
    let h = all.iter().map(|t| dot(t.p, d)).fold(f64::NEG_INFINITY, f64::max);
    Ok((!all.is_empty()).then(|| reach(h, d, all)))
}

fn most(items: Vec<Reach>, d: Vec3) -> Option<Reach> {
    let h = items.iter().map(|r| r.h).fold(f64::NEG_INFINITY, f64::max);
    (!items.is_empty()).then(|| reach(h, d, items.into_iter().flat_map(|r| r.at).collect()))
}

const AROUND: usize = 16;

fn around(k: usize) -> (f64, f64) {
    let a = TAU * k as f64 / AROUND as f64;
    (libm::cos(a), libm::sin(a))
}

/// The points of a cone between the circles `(r0, z0)` and `(r1, z1)`: a cylinder has `r0 = r1`.
fn cone(r: [f64; 2], z: [f64; 2], d: Vec3) -> Vec<Touch> {
    let flat = hypot(d[0], d[1]);
    let side = hypot(z[1] - z[0], r[1] - r[0]);
    let mut out = Vec::new();
    if zero(flat, d) {
        for i in 0..2 {
            out.push(Touch { p: [0.0, 0.0, z[i]], clear: r[i] });
            for f in [0.5, 0.8, 1.0] {
                for k in 0..AROUND {
                    let (c, s) = around(k);
                    out.push(Touch { p: [f * r[i] * c, f * r[i] * s, z[i]], clear: (1.0 - f) * r[i] });
                }
            }
        }
        return out;
    }
    let (c, s) = (d[0] / flat, d[1] / flat);
    for t in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
        let (q, h) = (r[0] + (r[1] - r[0]) * t, z[0] + (z[1] - z[0]) * t);
        out.push(Touch { p: [q * c, q * s, h], clear: side * f64::min(t, 1.0 - t) });
    }
    out
}

/// The corners of the solid `ring × [z0, z1]`, and points of the faces that they span.
fn column(ring: &[Vec3], z: [f64; 2], d: Vec3) -> Vec<Touch> {
    let mut out = Vec::new();
    let n = ring.len();
    let mid = mul(ring.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / n as f64);
    let depth = (0..n)
        .map(|i| {
            let (a, e) = (ring[i], sub(ring[(i + 1) % n], ring[i]));
            let m = sub(mid, a);
            ((m[0] * e[1] - m[1] * e[0]) / len(e)).abs()
        })
        .fold(f64::INFINITY, f64::min);
    for (i, h) in z.into_iter().enumerate() {
        let at = |p: Vec3| [p[0], p[1], h];
        if zero(d[0], d) && zero(d[1], d) {
            out.push(Touch { p: at(mid), clear: depth });
        }
        for (k, a) in ring.iter().enumerate() {
            out.push(Touch { p: at(*a), clear: 0.0 });
            for f in [0.5, 0.9] {
                out.push(Touch { p: at(add(mid, mul(sub(*a, mid), f))), clear: (1.0 - f) * depth });
            }
            let (b, tall) = (ring[(k + 1) % n], z[1] - z[0]);
            for f in [0.25, 0.5, 0.75] {
                let q = add(*a, mul(sub(b, *a), f));
                out.push(Touch { p: at(q), clear: 0.0 });
                if i == 0 {
                    for g in [0.25, 0.5, 0.75] {
                        let clear = (len(sub(b, *a)) * f64::min(f, 1.0 - f)).min(tall * f64::min(g, 1.0 - g));
                        out.push(Touch { p: [q[0], q[1], z[0] + tall * g], clear });
                    }
                }
            }
        }
    }
    out
}

fn prim(kind: &str, q: &serde_json::Value, d: Vec3) -> Answer {
    let h = param(q, "h", 1.0) / 2.0;
    let r = param(q, "r", 0.5);
    match kind {
        "box" => {
            let (Some(a), Some(b)) = (vec3(q, "min"), vec3(q, "max")) else { return Ok(None) };
            let (lo, hi) = ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])));
            best(column(&[[lo[0], lo[1], 0.0], [hi[0], lo[1], 0.0], [hi[0], hi[1], 0.0], [lo[0], hi[1], 0.0]], [lo[2], hi[2]], d), d)
        }
        "cyl" => best(cone([r, r], [-h, h], d), d),
        "cone" => best(cone([param(q, "r0", 0.5), param(q, "r1", 0.0)], [-h, h], d), d),
        "sphere" => best(vec![Touch { p: mul(d, r / len(d)), clear: f64::INFINITY }], d),
        "prism" => best(column(&ngon(r, param(q, "sides", 3.0)), [-h, h], d), d),
        _ => Err(No::Form("shape")),
    }
}

/// The least and the greatest `n·p` over the pieces.
fn path_range(pieces: &[Piece], m: &Mat4, n: Vec3) -> (f64, f64) {
    let (n, o) = pull(m, n);
    pieces
        .iter()
        .map(|pc| curve::piece_linear_range(pc, n, o))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Points of the pieces `at` that are farthest along `d`.
fn along(pieces: &[Piece], m: &Mat4, d: Vec3) -> Vec<Touch> {
    let (n, _) = pull(m, d);
    let mut out = Vec::new();
    for pc in pieces {
        let mut ts = curve::piece_stationary(pc, n);
        ts.extend([0.0, 0.25, 0.5, 0.75, 1.0]);
        out.extend(ts.into_iter().map(|t| Touch { p: m.xform_point(curve::piece_point(pc, t)), clear: 0.0 }));
    }
    out
}

/// Points inside a flat region, with their distance to its outline.
fn inner(g: &Geo) -> Vec<Touch> {
    let Some(n) = facing(g) else { return Vec::new() };
    let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = mul(cross(n, a), 1.0 / len(cross(n, a)));
    let v = cross(n, u);
    let far = |d: Vec3| hull_reach(g, d);
    let (Some(u1), Some(u0), Some(v1), Some(v0), Some(w)) = (far(u), far(mul(u, -1.0)), far(v), far(mul(v, -1.0)), far(n)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    const N: usize = 12;
    for i in 0..=N {
        for k in 0..=N {
            let (s, t) = (i as f64 / N as f64, k as f64 / N as f64);
            let p = add(add(mul(u, -u0 + (u1 + u0) * s), mul(v, -v0 + (v1 + v0) * t)), mul(n, w));
            let (_, hi) = side(g, p);
            if hi < 0.0 {
                out.push(Touch { p, clear: -hi });
            }
        }
    }
    out
}

/// An upper bound of the extent that needs no proof: the body before each cut.
fn hull_reach(g: &Geo, d: Vec3) -> Option<f64> {
    match g {
        Geo::Xf { mat, child: Some(c), .. } => {
            let (e, o) = pull(&as_mat4(mat), d);
            Some(hull_reach(c, e)? + o)
        }
        Geo::Op { op, a: Some(a), b: Some(b) } => {
            let (x, y) = (hull_reach(a, d), hull_reach(b, d));
            match op.as_str() {
                "diff" => x,
                "intersect" => match (x, y) {
                    (Some(x), Some(y)) => Some(x.min(y)),
                    (x, y) => x.or(y),
                },
                _ => Some(x?.max(y?)),
            }
        }
        Geo::Bevel { child: Some(c), .. } => hull_reach(c, d),
        Geo::Offset { child: Some(c), distance } => Some(hull_reach(c, d)? + distance.max(0.0) * len(d)),
        Geo::Extrude { profile: Some(p), height, .. } => {
            let up = if is_flat(p) { facing(p)? } else { [0.0, 0.0, 1.0] };
            Some(hull_reach(p, d)? + f64::max(0.0, height * dot(up, d)))
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. } => {
            let all: Option<Vec<f64>> = items.iter().map(|i| hull_reach(i, d)).collect();
            all?.into_iter().reduce(f64::max)
        }
        // `farthest` asks `inner` for points of a flat region, and `inner` asks here
        _ if is_flat(g) => {
            let (pieces, m) = outline(g)?;
            best(along(&pieces, &m, d), d).ok().flatten().map(|r| r.h)
        }
        _ => farthest(g, d).ok().flatten().map(|r| r.h),
    }
}

/// What a node above asks for beside `h`.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Want {
    Height,
    /// Points that reach it, for a boolean above.
    Points,
    /// Their distance to the edges too, for a bevel above.
    Edges,
}

fn points(want: Want) -> Want {
    if want == Want::Height { Want::Points } else { want }
}

/// How far `g` reaches along `d`. `Ok(None)` is an empty shape.
pub fn farthest(g: &Geo, d: Vec3) -> Answer {
    far(g, d, Want::Height)
}

fn far(g: &Geo, d: Vec3, want: Want) -> Answer {
    match reach_of(g, d, want) {
        // a boolean that takes each known point can still be a boolean of columns
        Err(why @ (No::Cut | No::Intersect)) => match crate::columns::farthest(g, d) {
            Some(found) => Ok(found.map(|(h, at)| {
                Reach { h, at: at.into_iter().map(|p| Touch { p, clear: 0.0 }).collect() }
            })),
            None => Err(why),
        },
        answer => answer,
    }
}

fn reach_of(g: &Geo, d: Vec3, want: Want) -> Answer {
    match g {
        Geo::Xf { mat, child: Some(c), .. } => {
            let m = as_mat4(mat);
            let (e, o) = pull(&m, d);
            if len(e) <= 1e-300 {
                return Err(No::Form("scale"));
            }
            let s = least_scale(&m);
            Ok(far(c, e, want)?.map(|r| Reach {
                h: r.h + o,
                at: r.at.into_iter().map(|t| Touch { p: m.xform_point(t.p), clear: t.clear * s }).collect(),
            }))
        }
        Geo::Bevel { width, child: Some(c), .. } if !loft::is_rounded(g) => {
            let Some(r) = far(c, d, Want::Edges)? else { return Ok(None) };
            // the kernel moves the border of each face in by `width`, at every angle of an edge
            let cut = width.abs();
            let at: Vec<Touch> =
                r.at.into_iter().filter(|t| t.clear >= cut * (1.0 - 1e-9)).map(|t| Touch { p: t.p, clear: t.clear - cut }).collect();
            if at.is_empty() { Err(No::Bevel) } else { Ok(Some(Reach { h: r.h, at })) }
        }
        Geo::Group { items, .. } | Geo::Hull { items } => union(items.iter(), d, want),
        // the fillet of a `weld` fills a corner, inside the hull of the items
        Geo::Weld { items, .. } => union(items.iter(), d, want),
        Geo::Op { op, a: Some(a), b: Some(b) } => match op.as_str() {
            "diff" => {
                let Some(r) = far(a, d, points(want))? else { return Ok(None) };
                keep(r, |p| side(b, p).0, No::Cut)
            }
            "intersect" => {
                let near = |x: &Geo, y: &Geo| -> Answer {
                    let Some(r) = far(x, d, points(want))? else { return Ok(None) };
                    keep(r, |p| -side(y, p).1, No::Intersect)
                };
                match (near(a, b), near(b, a)) {
                    (Ok(r), _) | (_, Ok(r)) => Ok(r),
                    (Err(e), _) => Err(e),
                }
            }
            _ => union([a.as_ref(), b.as_ref()].into_iter(), d, want),
        },
        Geo::Smin { a: Some(a), b: Some(b), k } => {
            let (x, y) = (far(a, d, want)?, far(b, d, want)?);
            let (Some(x), Some(y)) = (x, y) else { return Err(No::Form("smoothmin")) };
            // a piece whose distance is greater by `k` has no part in the blend. Beyond the plane
            // through the farther one, the other is at least the difference away.
            if *k > 0.0 && (x.h - y.h).abs() < k * len(d) {
                return Err(No::Form("smoothmin"));
            }
            Ok(most(vec![x, y], d))
        }
        Geo::Extrude { profile: Some(p), height, .. } => extrude(p, *height, d, want),
        Geo::Revolve { profile: Some(p), angle, .. } => revolve(p, *angle, d),
        Geo::Sweep { law, .. } if !law.is_empty() => Err(No::Form("sweep` with a `scale:` or a `twist:")),
        Geo::Sweep { pivot: true, corners, .. } if !corners.is_empty() => Err(No::Form("sweep` with `corner: pivot")),
        Geo::Sweep { profile: Some(p), rail: Some(r), up, start, end, .. } => sweep(p, r, (*up, [*start, *end]), d),
        Geo::Bend { .. } => {
            let found = bent_extent::farthest(g, d, &|b, p| side(b, p).0, least_scale).map_err(|no| match no {
                bent_extent::No::Bend => No::Form("bend"),
                bent_extent::No::Cut => No::Cut,
                bent_extent::No::Bevel => No::Bevel,
            })?;
            Ok(found.map(|(h, at)| Reach { h, at: at.into_iter().map(|p| Touch { p, clear: 0.0 }).collect() }))
        }
        Geo::Loft { a: Some(a), b: Some(b) } => {
            // straight between two points of the outlines
            let (Ok(a), Ok(b)) = (loft::section(a), loft::section(b)) else { return Err(No::Form("loft")) };
            best([along(&a.0, &a.1, d), along(&b.0, &b.1, d)].concat(), d)
        }
        Geo::LoftN { curves, ruled: true, .. } => {
            best(curves.iter().flat_map(|c| along(c, &Mat4::IDENT, d)).collect(), d)
        }
        Geo::LoftN { .. } => Err(No::Form("loft")),
        // the wall of a shell stands outside its shape
        Geo::Shell { child: Some(c), thickness } => {
            let grown = grow(c, thickness.abs()).ok_or(No::Form("shell"))?;
            far(&grown, d, want)
        }
        Geo::Offset { child: Some(c), distance } if *distance >= 0.0 && !is_flat(c) => {
            let out = mul(d, distance / len(d));
            Ok(far(c, d, want)?.map(|r| Reach {
                h: r.h + distance * len(d),
                at: r.at.into_iter().map(|t| Touch { p: add(t.p, out), clear: t.clear }).collect(),
            }))
        }
        Geo::MeshData { verts, .. } => {
            best(crate::geo::points(verts).into_iter().map(|p| Touch { p, clear: 0.0 }).collect(), d)
        }
        Geo::Path { pts, pieces, .. } if pieces.is_empty() => {
            let pts = crate::geom::path_pts_to_v3(pts);
            best(pts.into_iter().map(|p| Touch { p, clear: 0.0 }).collect(), d)
        }
        Geo::Path { pieces, .. } => best(along(pieces, &Mat4::IDENT, d), d),
        Geo::Offset { .. } => Err(No::Form("offset")),
        Geo::Fracture { .. } => Err(No::Form("fracture")),
        Geo::Bridge { .. } => Err(No::Form("bridge")),
        Geo::Section { .. } => Err(No::Form("section")),
        _ if is_flat(g) => {
            let Some((pieces, m)) = outline(g) else { return Err(No::Form("fill")) };
            let mut at = along(&pieces, &m, d);
            if want != Want::Height && facing(g).is_some_and(|n| zero(len(cross(n, d)), d)) {
                at.extend(inner(g));
            }
            best(at, d)
        }
        Geo::Prim { kind, params, .. } => prim(kind, params, d),
        _ => Err(No::Form("shape")),
    }
}

/// A solid of the kernel with each face moved out by `t`.
fn grow(g: &Geo, t: f64) -> Option<Geo> {
    match g {
        Geo::Xf { mat, child: Some(c), place } => {
            let s = curve::similarity_scale(&as_mat4(mat))?;
            Some(Geo::Xf { mat: mat.clone(), child: Some(Box::new(grow(c, t / s)?)), place: *place })
        }
        Geo::Prim { kind, params, .. } => {
            let mut q = params.clone();
            let add = |q: &mut serde_json::Value, k: &str, d: f64, by: f64| {
                let v = param(q, k, d) + by;
                q[k] = v.into();
            };
            match kind.as_str() {
                "box" => {
                    let (a, b) = (vec3(params, "min")?, vec3(params, "max")?);
                    q["min"] = [0, 1, 2].map(|i| a[i].min(b[i]) - t).to_vec().into();
                    q["max"] = [0, 1, 2].map(|i| a[i].max(b[i]) + t).to_vec().into();
                }
                "cyl" => {
                    add(&mut q, "r", 0.5, t);
                    add(&mut q, "h", 1.0, 2.0 * t);
                }
                "sphere" => add(&mut q, "r", 0.5, t),
                _ => return None,
            }
            Some(Geo::Prim { kind: kind.clone(), params: q, x: None })
        }
        _ => None,
    }
}

fn union<'g>(items: impl Iterator<Item = &'g Geo> + Clone, d: Vec3, want: Want) -> Answer {
    let mut first: Vec<(&Geo, Reach)> = Vec::new();
    for g in items.clone() {
        if let Some(r) = far(g, d, Want::Height)? {
            first.push((g, r));
        }
    }
    if want == Want::Height {
        return Ok(most(first.into_iter().map(|(_, r)| r).collect(), d));
    }
    // only the items that reach the farthest have points to give
    let h = first.iter().map(|(_, r)| r.h).fold(f64::NEG_INFINITY, f64::max);
    let mut all = Vec::new();
    for (g, low) in first {
        if low.h < h - 1e-9 * h.abs().max(low.h.abs()) {
            continue;
        }
        let Some(mut r) = far(g, d, want)? else { continue };
        if want == Want::Edges {
            // another item can meet the surface near the point, and make an edge there
            for t in r.at.iter_mut() {
                for o in items.clone().filter(|o| !std::ptr::eq(*o, g)) {
                    if t.clear > 0.0 {
                        t.clear = t.clear.min(side(o, t.p).0.max(0.0));
                    }
                }
            }
        }
        all.push(r);
    }
    Ok(most(all, d))
}

fn keep(r: Reach, room: impl Fn(Vec3) -> f64, why: No) -> Answer {
    let tiny = 1e-9 * r.at.iter().fold(r.h.abs(), |m, t| m.max(len(t.p)));
    let at: Vec<Touch> = r
        .at
        .into_iter()
        .filter_map(|t| {
            let free = room(t.p);
            (free > tiny).then_some(Touch { p: t.p, clear: t.clear.min(free) })
        })
        .collect();
    if at.is_empty() { Err(why) } else { Ok(Some(Reach { h: r.h, at })) }
}

fn is_path(g: &Geo) -> bool {
    match g {
        Geo::Xf { child: Some(c), .. } => is_path(c),
        Geo::Path { .. } => true,
        Geo::Group { items, .. } => items.iter().all(is_path),
        _ => false,
    }
}

fn extrude(p: &Geo, height: f64, d: Vec3, want: Want) -> Answer {
    let region = is_flat(p);
    if !region && !is_path(p) {
        // `thicken` of a curved sheet goes along its normals
        return Err(No::Form("thicken"));
    }
    let up = if region { facing(p).ok_or(No::Form("extrude"))? } else { [0.0, 0.0, 1.0] };
    let Some(r) = far(p, d, want)? else { return Ok(None) };
    let rise = height * dot(up, d);
    let mut at = Vec::new();
    for t in &r.at {
        for f in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let end = height.abs() * f64::min(f, 1.0 - f);
            let on_cap = f == 0.0 || f == 1.0;
            // a point of the wall is as far from an edge as its outline point is from a corner
            let clear = match (on_cap, want) {
                (true, _) => t.clear,
                (_, Want::Edges) => end.min(corner_room(p, t.p)),
                _ => 0.0,
            };
            at.push(Touch { p: add(t.p, mul(up, height * f)), clear });
        }
    }
    Ok(Some(reach(r.h + rise.max(0.0), d, at)))
}

/// The distance from `q` on the outline of `p` to the nearest end of one of its pieces.
fn corner_room(p: &Geo, q: Vec3) -> f64 {
    let Some((pieces, m)) = outline(p) else { return 0.0 };
    if let [Piece::Arc { .. }] = pieces[..] {
        return f64::INFINITY;
    }
    pieces
        .iter()
        .flat_map(|pc| [curve::piece_start(pc), curve::piece_end(pc)])
        .map(|e| len(sub(m.xform_point(e), q)))
        .fold(f64::INFINITY, f64::min)
}

fn revolve(p: &Geo, angle: f64, d: Vec3) -> Answer {
    let (pieces, m) = outline(p).ok_or(No::Form("revolve"))?;
    // the half-plane of the meridian: each point is `(x·c, x·s, z)`
    let pts: Vec<Vec3> = curve::sample_pieces(&pieces).into_iter().map(|q| m.xform_point(q)).collect();
    let wide = pts.iter().copied().max_by(|a, b| hypot(a[0], a[1]).total_cmp(&hypot(b[0], b[1])));
    let Some(w) = wide else { return Ok(None) };
    let r = hypot(w[0], w[1]);
    if r == 0.0 {
        return Err(No::Form("revolve"));
    }
    let (c, s) = (w[0] / r, w[1] / r);
    if pts.iter().any(|q| (q[1] * c - q[0] * s).abs() > 1e-9 * r) {
        return Err(No::Form("revolve"));
    }
    // `d·R(θ)(c, s)` for the angles of the turn
    let base = libm::atan2(s, c);
    let to = libm::atan2(d[1], d[0]);
    let flat = hypot(d[0], d[1]);
    let full = angle.abs() >= TAU - 1e-9;
    let mut turns: Vec<f64> = vec![0.0, angle];
    for k in -3..=3 {
        for t in [to - base + TAU * k as f64, to - base + PI + TAU * k as f64] {
            if full && (0.0..TAU).contains(&t) || !full && t > angle.min(0.0) && t < angle.max(0.0) {
                turns.push(t);
            }
        }
    }
    if zero(flat, d) {
        turns.extend((0..AROUND).map(|k| angle * k as f64 / AROUND as f64));
    }
    let mut at = Vec::new();
    for t in turns {
        let (ct, st) = (libm::cos(t), libm::sin(t));
        let turn = |q: Vec3| [q[0] * ct - q[1] * st, q[0] * st + q[1] * ct, q[2]];
        let back = [d[0] * ct + d[1] * st, d[1] * ct - d[0] * st, d[2]];
        at.extend(along(&pieces, &m, back).into_iter().map(|q| Touch { p: turn(q.p), clear: 0.0 }));
    }
    best(at, d)
}

fn sweep(p: &Geo, rail: &Geo, (up, ends): (Option<Vec3>, frame_law::Ends), d: Vec3) -> Answer {
    const NONE: No = No::Form("sweep");
    let (pieces, m) = match rail {
        Geo::Edges { .. } => return Err(NONE),
        _ => outline(rail).ok_or(NONE)?,
    };
    if !curve_keeps_shape(&m) {
        return Err(NONE);
    }
    let straight = pieces.iter().all(|pc| matches!(pc, Piece::Line { .. }));
    if straight {
        // the rings of the mesh ARE the shape: it is straight between two of them
        let pts: Vec<Vec3> = curve::sample_pieces(&pieces).into_iter().map(|q| m.xform_point(q)).collect();
        let mut at = Vec::new();
        let corners = frame_law::corners(&pts, &crate::shade::path_sides(&[], &pts));
        for (o, u, v) in frame_law::rail_frames(&pts, ends, up, &corners) {
            let Some(r) = farthest(p, [dot(u, d), dot(v, d), 0.0])
                .or_else(|e| if zero(len(cross(cross(u, v), d)), d) { Ok(None) } else { Err(e) })?
            else {
                at.push(Touch { p: o, clear: 0.0 });
                continue;
            };
            at.extend(r.at.iter().map(|t| Touch { p: add(o, add(mul(u, t.p[0]), mul(v, t.p[1]))), clear: 0.0 }));
        }
        return best(at, d);
    }
    // A round tube about a smooth rail. The point of the ring at `t` that is farthest along `d` is
    // `c + r·w`, with `w` the part of `d` across the rail. Its stationary points are those of `d·c`
    // itself while the rail bends less than the tube is thick, and the kernel refuses a tube that
    // folds. So the ends, and the points where the rail is square to `d`.
    let r = tube(p).ok_or(NONE)?;
    let ends = |pc: &Piece| (curve::piece_deriv(pc, 0.0), curve::piece_deriv(pc, 1.0));
    for w in pieces.windows(2) {
        let (a, b) = (ends(&w[0]).1, ends(&w[1]).0);
        if len(cross(a, b)) > 1e-6 * len(a) * len(b) || dot(a, b) <= 0.0 {
            return Err(NONE);
        }
    }
    let (n, _) = pull(&m, d);
    let mut at = Vec::new();
    for pc in &pieces {
        for t in curve::piece_stationary(pc, n).into_iter().chain([0.0, 1.0]) {
            let c = m.xform_point(curve::piece_point(pc, t));
            let tan = m.xform_dir(curve::piece_deriv(pc, t), DirLaw::Vector);
            let tan = mul(tan, 1.0 / len(tan));
            let w = sub(d, mul(tan, dot(d, tan)));
            let w = if zero(len(w), d) { [0.0; 3] } else { mul(w, r / len(w)) };
            at.push(Touch { p: add(c, w), clear: 0.0 });
        }
    }
    best(at, d)
}

fn curve_keeps_shape(m: &Mat4) -> bool {
    curve::similarity_scale(m).is_some()
}

/// The radius of a round profile about the rail.
fn tube(p: &Geo) -> Option<f64> {
    let (pieces, m) = outline(p)?;
    let s = curve::similarity_scale(&m)?;
    let Piece::Arc { center, radius, a0, a1, .. } = pieces.first()? else { return None };
    let round = (a1 - a0).abs() >= TAU - 1e-9 && len(m.xform_point(*center)) <= 1e-12 * radius;
    let level = facing(&Geo::Xf {
        mat: Box::new(Geo::Mat4 { m: m.m.to_vec(), x: None }),
        child: Some(Box::new(Geo::Prim { kind: "disc".into(), params: serde_json::json!({}), x: None })),
        place: false,
    })?;
    (round && level[2].abs() > 1.0 - 1e-12).then_some(radius * s)
}

// ------------------------------------------------------------------ on which side is a point

const UNKNOWN: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);

/// `(lo, hi)` for the point `p`. When `lo > 0`, `p` is outside `g` and at least `lo` from it. When
/// `hi < 0`, `p` is inside and at least `-hi` from the surface. A flat region stands for the
/// endless column on it.
pub fn side(g: &Geo, p: Vec3) -> (f64, f64) {
    match g {
        Geo::Xf { mat, child: Some(c), .. } => {
            let m = as_mat4(mat);
            if m.linear_det().abs() < 1e-15 {
                return UNKNOWN;
            }
            let q = m.inverse().xform_point(p);
            let ((lo, hi), s) = (side(c, q), least_scale(&m));
            (lo * s, hi * s)
        }
        Geo::Group { items, .. } => either(items.iter().map(|i| side(i, p))),
        Geo::Weld { items, fillet } => {
            let (lo, hi) = either(items.iter().map(|i| side(i, p)));
            (if *fillet > 0.0 { apart(g, p) } else { lo }, hi)
        }
        Geo::Op { op, a: Some(a), b: Some(b) } => {
            let ((a0, a1), (b0, b1)) = (side(a, p), side(b, p));
            match op.as_str() {
                "diff" => (a0.max(-b1), a1.max(-b0)),
                "intersect" => (a0.max(b0), a1.max(b1)),
                _ => (a0.min(b0), a1.min(b1)),
            }
        }
        Geo::Smin { a: Some(a), b: Some(b), k } => {
            let (lo, hi) = either([side(a, p), side(b, p)].into_iter());
            (lo - k / 4.0, hi)
        }
        Geo::Prim { kind, params, .. } => side_of_prim(kind, params, p),
        Geo::Extrude { profile: Some(f), height, .. } if is_flat(f) => {
            let (Some(up), Some(w)) = (facing(f), facing(f).and_then(|n| hull_reach(f, n))) else { return UNKNOWN };
            let z = dot(p, up) - w;
            let (z0, z1) = (height.min(0.0), height.max(0.0));
            let slab = (z0 - z).max(z - z1);
            let (lo, hi) = side(f, p);
            (lo.max(slab), hi.max(slab))
        }
        // an inside edge gets a fill. It is inside the hull, and no point of it is farther from the
        // walls than the width.
        Geo::Bevel { width, child: Some(c), .. } if !loft::is_rounded(g) => {
            let (lo, w) = (side(c, p).0, width.abs());
            (if no_fill(c, p, w) { lo } else { (lo - w).max(apart(c, p)) }, f64::INFINITY)
        }
        Geo::Shell { child: Some(c), thickness } => match grow(c, thickness.abs()) {
            Some(g) => (side(&g, p).0, f64::INFINITY),
            None => UNKNOWN,
        },
        Geo::Offset { child: Some(c), distance } => {
            let (lo, hi) = side(c, p);
            (lo - distance, hi - distance)
        }
        Geo::Revolve { profile: Some(f), angle, .. } if angle.abs() >= TAU - 1e-9 => {
            let level = |(pieces, m): &(Vec<Piece>, Mat4)| {
                let (y0, y1) = path_range(pieces, m, [0.0, 1.0, 0.0]);
                let (x0, x1) = path_range(pieces, m, [1.0, 0.0, 0.0]);
                let tiny = 1e-9 * x1.abs();
                y0.abs().max(y1.abs()) <= tiny && x0 >= -tiny
            };
            match outline(f).filter(level) {
                Some((pieces, m)) => {
                    let q = [hypot(p[0], p[1]), 0.0, p[2]];
                    side_of_outline(&pieces, &m, q, [0.0, 1.0, 0.0])
                }
                None => apart_or(g, p),
            }
        }
        _ if is_flat(g) => match outline(g) {
            Some((pieces, m)) => {
                let Some(n) = facing(g) else { return UNKNOWN };
                side_of_outline(&pieces, &m, p, n)
            }
            None => UNKNOWN,
        },
        _ => apart_or(g, p),
    }
}

/// Does no fill of the width `w` come near `p`? A fill has two walls, and each one is at most `2w`
/// from its points.
fn no_fill(g: &Geo, p: Vec3, w: f64) -> bool {
    let one = |items: Vec<&Geo>| {
        let near: Vec<&Geo> = items.into_iter().filter(|i| side(i, p).0 < 2.0 * w).collect();
        near.len() < 2 && near.iter().all(|i| no_fill(i, p, w))
    };
    match g {
        Geo::Xf { mat, child: Some(c), .. } => {
            let m = as_mat4(mat);
            m.linear_det().abs() >= 1e-15 && no_fill(c, m.inverse().xform_point(p), w / least_scale(&m))
        }
        Geo::Group { items, .. } | Geo::Weld { items, fillet: 0.0 } => one(items.iter().collect()),
        Geo::Op { op, a: Some(a), b: Some(b) } if op == "union" => one(vec![a, b]),
        Geo::Extrude { profile: Some(f), .. } => no_fill(f, p, w),
        // a convex shape has no inside edge
        Geo::Prim { kind, .. } => {
            matches!(kind.as_str(), "box" | "cyl" | "cone" | "sphere" | "prism" | "disc" | "quad" | "ngon")
        }
        Geo::Hull { .. } => true,
        _ => false,
    }
}

fn apart_or(g: &Geo, p: Vec3) -> (f64, f64) {
    (apart(g, p), f64::INFINITY)
}

/// The greatest distance from `p` to a plane that has all of `g` behind it.
fn apart(g: &Geo, p: Vec3) -> f64 {
    let mut lo = f64::NEG_INFINITY;
    for i in 0..3 {
        for s in [1.0, -1.0] {
            let mut d = [0.0; 3];
            d[i] = s;
            if let Some(h) = hull_reach(g, d) {
                lo = lo.max(dot(p, d) - h);
            }
        }
    }
    lo
}

fn either(all: impl Iterator<Item = (f64, f64)>) -> (f64, f64) {
    all.fold((f64::INFINITY, f64::INFINITY), |m, x| (m.0.min(x.0), m.1.min(x.1)))
}

fn side_of_prim(kind: &str, q: &serde_json::Value, p: Vec3) -> (f64, f64) {
    let h = param(q, "h", 1.0) / 2.0;
    let r = param(q, "r", 0.5);
    let s = match kind {
        "box" => {
            let (Some(a), Some(b)) = (vec3(q, "min"), vec3(q, "max")) else { return UNKNOWN };
            (0..3).map(|i| (a[i].min(b[i]) - p[i]).max(p[i] - a[i].max(b[i]))).fold(f64::NEG_INFINITY, f64::max)
        }
        "cyl" => (hypot(p[0], p[1]) - r).max(p[2].abs() - h),
        "sphere" => len(p) - r,
        "cone" => {
            let (r0, r1) = (param(q, "r0", 0.5), param(q, "r1", 0.0));
            let (n, m) = (2.0 * h, r0 - r1);
            let l = hypot(n, m);
            let wall = ((hypot(p[0], p[1]) - r0) * n + (p[2] + h) * m) / l;
            wall.max(p[2].abs() - h)
        }
        "prism" => {
            let ring = ngon(r, param(q, "sides", 3.0));
            let flat = (0..ring.len())
                .map(|i| {
                    let (a, e) = (ring[i], sub(ring[(i + 1) % ring.len()], ring[i]));
                    ((p[0] - a[0]) * e[1] - (p[1] - a[1]) * e[0]) / len(e)
                })
                .fold(f64::NEG_INFINITY, f64::max);
            flat.max(p[2].abs() - h)
        }
        _ => {
            let g = Geo::Prim { kind: kind.into(), params: q.clone(), x: None };
            return match outline(&g) {
                Some((pieces, m)) => side_of_outline(&pieces, &m, p, [0.0, 0.0, 1.0]),
                None => UNKNOWN,
            };
        }
    };
    (s, s)
}

/// The side of `p` for the column over a closed outline with the normal `n`. Each piece becomes
/// chords, and the interval grows by the greatest distance of a chord from its curve.
fn side_of_outline(pieces: &[Piece], m: &Mat4, p: Vec3, n: Vec3) -> (f64, f64) {
    let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = mul(cross(n, a), 1.0 / len(cross(n, a)));
    let v = cross(n, u);
    let flat = |q: Vec3| [dot(q, u), dot(q, v)];
    let q = flat(p);
    let (mut near, mut odd, mut slack) = (f64::INFINITY, false, 0.0f64);
    for pc in pieces {
        let steps = if matches!(pc, Piece::Line { .. }) { 1 } else { 64 };
        let mut last = flat(m.xform_point(curve::piece_start(pc)));
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let next = flat(m.xform_point(curve::piece_point(pc, t)));
            let mid = flat(m.xform_point(curve::piece_point(pc, t - 0.5 / steps as f64)));
            if steps > 1 {
                let c = [(last[0] + next[0]) / 2.0, (last[1] + next[1]) / 2.0];
                slack = slack.max(2.0 * hypot(mid[0] - c[0], mid[1] - c[1]));
            }
            let e = [next[0] - last[0], next[1] - last[1]];
            let w = [q[0] - last[0], q[1] - last[1]];
            let l2 = e[0] * e[0] + e[1] * e[1];
            let f = if l2 > 0.0 { ((w[0] * e[0] + w[1] * e[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            near = near.min(hypot(w[0] - f * e[0], w[1] - f * e[1]));
            if (last[1] > q[1]) != (next[1] > q[1]) && q[0] < last[0] + e[0] * (q[1] - last[1]) / e[1] {
                odd = !odd;
            }
            last = next;
        }
    }
    let s = if odd { -near } else { near };
    (s - slack, s + slack)
}

// ------------------------------------------------------------------ the box

/// The exact box of `g`. `Ok(None)` is an empty shape. An error holds the axis, the sign and the
/// reason of the first side with no proof.
pub fn bounds(g: &Geo) -> Result<Option<(Vec3, Vec3)>, (usize, f64, No)> {
    let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
    for i in 0..3 {
        for s in [1.0, -1.0] {
            let mut d = [0.0; 3];
            d[i] = s;
            match farthest(g, d) {
                Ok(Some(r)) if r.h.is_finite() => (if s > 0.0 { &mut hi } else { &mut lo })[i] = r.h * s,
                Ok(Some(_)) => return Err((i, s, No::Form("shape"))),
                Ok(None) => return Ok(None),
                Err(e) => return Err((i, s, e)),
            }
        }
    }
    Ok(Some((lo, hi)))
}

/// The box that a PLACE on a shape reads: `@ center`, `about: center`, a face, a layout on a face and
/// the next copy of a `chain`. It is the proven box. A shape with no proof has limits that can be too
/// wide (`geom::geo_aabb`), because a place has always an answer and `bounds(s)` has not.
pub fn place_box(g: &Geo) -> Option<(Vec3, Vec3)> {
    bounds(g).ok().flatten().or_else(|| geom::geo_aabb(g))
}

/// The middle of [`place_box`], as exact numbers where the box has them, and the origin for a shape
/// that has no measure.
pub fn centre(g: &Geo) -> [Num; 3] {
    let Some((lo, hi)) = place_box(g) else { return [0, 0, 0].map(Num::int) };
    let size = (0..3).fold(0.0f64, |m, k| m.max(hi[k] - lo[k]));
    let exact = geom::geo_aabb_x(g).and_then(|(a, b)| {
        let same = |x: &Exact, v: f64| (x.lower() - v).abs() <= 1e-12 * size;
        let half = |k: usize| a[k].add(&b[k]).ok()?.div(&Exact::int(2)).ok();
        (0..3).all(|k| same(&a[k], lo[k]) && same(&b[k], hi[k])).then_some(())?;
        Some([half(0)?, half(1)?, half(2)?])
    });
    match exact {
        Some(c) => nums3(&c),
        None => [0, 1, 2].map(|k| Num::from((lo[k] + hi[k]) / 2.0)),
    }
}

/// The error of `bounds(what)` for a side with no proof. `before` is the text of the shape before the
/// cut or the bevel, where the program has one.
pub fn refusal(what: &str, axis: usize, sign: f64, no: No, before: Option<&str>) -> String {
    let side = format!("{}{}", if sign > 0.0 { '+' } else { '-' }, ['x', 'y', 'z'][axis]);
    let shape = before.map_or(String::new(), |b| format!(": `bounds({b})`"));
    let (cause, repair) = match no {
        No::Cut => (
            "a cut takes the outermost place of the shape there".to_string(),
            format!("Take the box of the shape before the cut{shape}"),
        ),
        No::Intersect => (
            "an intersection takes the outermost place of both of its shapes there".into(),
            "Take the box of one of the two shapes, or write the size as a `let` that both use".into(),
        ),
        No::Bevel => (
            "a `bevel` or a `round` takes the outermost edge there".into(),
            format!("Take the box of the shape before the `bevel`{shape}"),
        ),
        No::Form(word) => (
            format!("a `{word}` has no exact size there"),
            "Take the box of the shapes that it is made from, or write the size as a `let` that both use".into(),
        ),
    };
    format!(
        "`bounds({what})` has no exact answer on the {side} side: {cause}. {repair}. `aitna measure` prints the \
         size of the mesh"
    )
}

/// The error of `bounds(what)` for a shape with no thickness along `axis`.
pub fn flat(what: &str, axis: usize) -> String {
    format!(
        "`bounds({what})` has no thickness along {}, and a box is a solid. Give the shape a thickness first: \
         `bounds({what} |> extrude(0.01))`",
        ['x', 'y', 'z'][axis]
    )
}
