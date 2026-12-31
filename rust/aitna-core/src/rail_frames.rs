//! The frames that a sweep carries along its rail.

use crate::mat4::Vec3;
use crate::mesh::{cross, dot, norm, sub, unit};

/// Unit tangent at each rail point, central difference
/// (`realize.py::_rail_tangents`).
fn rail_tangents(pts: &[Vec3], closed: bool) -> Vec<Vec3> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let t = if closed {
                sub(pts[(i + 1) % n], pts[(i + n - 1) % n])
            } else if i == 0 {
                sub(pts[1], pts[0])
            } else if i == n - 1 {
                sub(pts[n - 1], pts[n - 2])
            } else {
                sub(pts[i + 1], pts[i - 1])
            };
            if norm(t) > 1e-9 {
                unit(t)
            } else {
                [0.0, 0.0, 1.0]
            }
        })
        .collect()
}

/// Rotate `v` about `axis` by `angle` (Rodrigues) — the vector form of the
/// quaternion the reference applies to a frame axis.
fn rotate_about(v: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let k = unit(axis);
    let (c, s) = (libm::cos(angle), libm::sin(angle));
    let kv = cross(k, v);
    let kd = dot(k, v);
    [
        v[0] * c + kv[0] * s + k[0] * kd * (1.0 - c),
        v[1] * c + kv[1] * s + k[1] * kd * (1.0 - c),
        v[2] * c + kv[2] * s + k[2] * kd * (1.0 - c),
    ]
}

fn angle_between(a: Vec3, b: Vec3) -> f64 {
    libm::atan2(norm(cross(a, b)), dot(a, b))
}

/// Per-rail-point parallel-transport frames `(origin, u, v)`
/// (`realize.py::_section_frames`), including the closed-rail holonomy unwind.
pub(crate) fn section_frames(pts: &[Vec3], closed: bool) -> Vec<(Vec3, Vec3, Vec3)> {
    let tangents = rail_tangents(pts, closed);
    let t0 = tangents[0];
    let reference = if t0[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let mut u = unit(cross(reference, t0));
    let mut v = unit(cross(t0, u));
    let mut out = vec![(pts[0], u, v)];
    for i in 1..pts.len() {
        let (tp, tc) = (tangents[i - 1], tangents[i]);
        let axis = cross(tp, tc);
        if norm(axis) > 1e-9 {
            let a = angle_between(tp, tc);
            u = unit(rotate_about(u, axis, a));
            v = unit(rotate_about(v, axis, a));
        }
        out.push((pts[i], u, v));
    }
    if !closed {
        return out;
    }
    let n = pts.len();
    let mut u_end = out[n - 1].1;
    let (tp, tc) = (tangents[n - 1], tangents[0]);
    let axis = cross(tp, tc);
    if norm(axis) > 1e-9 {
        u_end = unit(rotate_about(u_end, axis, angle_between(tp, tc)));
    }
    let drift = libm::atan2(dot(cross(u_end, out[0].1), t0), dot(u_end, out[0].1));
    if drift.abs() < 1e-9 {
        return out;
    }
    let seg: Vec<f64> = (0..n)
        .map(|i| crate::vecnorm::dist3(pts[(i + 1) % n], pts[i]))
        .collect();
    let total = {
        let s: f64 = seg.iter().sum();
        if s == 0.0 {
            1.0
        } else {
            s
        }
    };
    let mut acc = 0.0;
    let mut corrected = Vec::with_capacity(n);
    for (i, (p, ui, vi)) in out.iter().enumerate() {
        let roll = drift * (acc / total);
        corrected.push((
            *p,
            unit(rotate_about(*ui, tangents[i], roll)),
            unit(rotate_about(*vi, tangents[i], roll)),
        ));
        acc += seg[i];
    }
    corrected
}
