//! The exact outlines of flat regions, and of the solids that stand on one.
//!
//! The Python twin is `aitna/bpy/outlines.py`.

use std::f64::consts::{PI, TAU};

use crate::curve;
use crate::geo::{Geo, Piece};
use crate::geom::as_mat4;
use crate::loft;
use crate::mat4::{DirLaw, Mat4, Vec3};

pub(crate) fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn mul(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    add(a, mul(b, -1.0))
}
pub(crate) fn len(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn param(v: &serde_json::Value, k: &str, d: f64) -> f64 {
    v.get(k).and_then(serde_json::Value::as_f64).unwrap_or(d)
}

pub(crate) fn vec3(v: &serde_json::Value, k: &str) -> Option<Vec3> {
    let a = v.get(k)?.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

pub(crate) fn ngon(r: f64, sides: f64) -> Vec<Vec3> {
    let n = (sides as i64).max(3) as usize;
    // the ring of the mesh starts at +Y
    let at = |k: usize| PI / 2.0 + TAU * k as f64 / n as f64;
    (0..n).map(|k| [r * libm::cos(at(k)), r * libm::sin(at(k)), 0.0]).collect()
}

pub(crate) fn circle(radius: f64) -> Vec<Piece> {
    vec![Piece::Arc { center: [0.0; 3], radius, a0: 0.0, a1: TAU, u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] }]
}

/// The solids of the kernel that are columns: an outline, and the way from it to the other cap.
/// A box is one in three ways.
pub(crate) fn columns_of(g: &Geo) -> Vec<(Vec<Piece>, Vec3)> {
    let Geo::Prim { kind, params: q, .. } = g else { return Vec::new() };
    let (r, h) = (param(q, "r", 0.5), param(q, "h", 1.0));
    let at = |z: f64, pc: Vec<Piece>| {
        curve::transform_pieces(&pc, &Mat4::translate([0.0, 0.0, z]))
    };
    match kind.as_str() {
        "cyl" => vec![(at(-h / 2.0, circle(r)), [0.0, 0.0, h])],
        "prism" => {
            let mut ring = ngon(r, param(q, "sides", 3.0));
            ring.push(ring[0]);
            vec![(at(-h / 2.0, loft::lines(&ring)), [0.0, 0.0, h])]
        }
        "box" => {
            let (Some(a), Some(b)) = (vec3(q, "min"), vec3(q, "max")) else { return Vec::new() };
            let side = |k: usize| {
                let (i, j) = ((k + 1) % 3, (k + 2) % 3);
                let p = |s: bool, t: bool| {
                    let mut c = a;
                    c[i] = if s { b[i] } else { a[i] };
                    c[j] = if t { b[j] } else { a[j] };
                    c
                };
                let ring = [p(false, false), p(true, false), p(true, true), p(false, true), p(false, false)];
                let mut rise = [0.0; 3];
                rise[k] = b[k] - a[k];
                (loft::lines(&ring), rise)
            };
            vec![side(2), side(0), side(1)]
        }
        _ => Vec::new(),
    }
}

/// The exact outline of a flat region or a path: its pieces, and the transform above them.
pub(crate) fn outline(g: &Geo) -> Option<(Vec<Piece>, Mat4)> {
    let (mut mat, mut base) = (Mat4::IDENT, g);
    while let Geo::Xf { mat: m, child: Some(c), .. } = base {
        mat = mat.matmul(&as_mat4(m));
        base = c;
    }
    if let Geo::Prim { kind, params, .. } = base {
        match kind.as_str() {
            "ngon" => {
                let mut ring = ngon(param(params, "r", 0.5), param(params, "sides", 3.0));
                ring.push(ring[0]);
                return Some((loft::lines(&ring), mat));
            }
            "annulus" => {
                let mut both = circle(param(params, "outer", 0.5));
                both.extend(circle(param(params, "inner", 0.0)));
                return Some((both, mat));
            }
            "box" | "cyl" | "cone" | "sphere" | "prism" => return None,
            _ => {}
        }
    }
    loft::section(g).ok()
}

/// The unit normal of a flat region, on the side that it faces.
pub(crate) fn facing(g: &Geo) -> Option<Vec3> {
    match g {
        Geo::Xf { mat, child: Some(c), .. } => {
            let (m, n) = (as_mat4(mat), facing(c)?);
            let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
            let u = cross(n, a);
            let v = cross(n, u);
            let w = cross(m.xform_dir(u, DirLaw::Vector), m.xform_dir(v, DirLaw::Vector));
            Some(mul(w, 1.0 / len(w)))
        }
        Geo::Prim { .. } => Some([0.0, 0.0, 1.0]),
        Geo::Bevel { child: Some(c), .. } | Geo::Offset { child: Some(c), .. } | Geo::Op { a: Some(c), .. } => facing(c),
        Geo::Fill { .. } => {
            let (pieces, m) = outline(g)?;
            let pts: Vec<Vec3> = curve::sample_pieces(&pieces).into_iter().map(|p| m.xform_point(p)).collect();
            let w = pts.windows(2).fold([0.0; 3], |w, e| add(w, cross(sub(e[0], pts[0]), sub(e[1], pts[0]))));
            (len(w) > 0.0).then(|| mul(w, 1.0 / len(w)))
        }
        Geo::Hull { .. } => {
            let p = crate::hull::flat_points(g)?;
            Some(crate::hull::front(crate::hull::span(&p).2, &Mat4::IDENT))
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. } => {
            let n = facing(items.first()?)?;
            let same = |g: &Geo| facing(g).is_some_and(|m| len(sub(m, n)) < 1e-9);
            items.iter().all(same).then_some(n)
        }
        _ => None,
    }
}

pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn is_flat(g: &Geo) -> bool {
    match g {
        Geo::Xf { child: Some(c), .. } => is_flat(c),
        Geo::Prim { kind, .. } => !matches!(kind.as_str(), "box" | "cyl" | "cone" | "sphere" | "prism"),
        Geo::Fill { .. } | Geo::Section { .. } => true,
        Geo::Bevel { child: Some(c), .. } | Geo::Offset { child: Some(c), .. } => is_flat(c),
        Geo::Op { a: Some(a), b: Some(b), .. } => is_flat(a) && is_flat(b),
        Geo::Weld { items, .. } | Geo::Group { items, .. } => !items.is_empty() && items.iter().all(is_flat),
        Geo::Hull { .. } => loft::is_region(g),
        _ => false,
    }
}
