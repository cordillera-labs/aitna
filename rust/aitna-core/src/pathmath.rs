//! Pure path sampling — a port of `aitna/pathmath.py`. Currently the one
//! function the rig pose core needs: [`sample_polyline`], the single
//! parameterization shared by `@ t` spine sampling, the `travel` joint's pose,
//! and every runtime port (so a `travel` rides exactly the curve `@ t` samples).
//! The heavier curvature analytics (catmull_rom, sustained_turn_fraction) are
//! not needed until the checker port and are omitted here.

use crate::mat4::Vec3;

fn dist(a: Vec3, b: Vec3) -> f64 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Sum floats the way CPython's built-in `sum()` does since 3.12 — NEUMAIER
/// compensated summation. The reference's `total = sum(seglen)` uses it, so the
/// polyline's total arc length (and hence the `target` a fraction maps to) must
/// match bit-for-bit; a naive running total diverges by ~1 ULP over many
/// segments and shifts the sampled point.
fn neumaier_sum(vals: impl Iterator<Item = f64>) -> f64 {
    let mut sum = 0.0_f64;
    let mut c = 0.0_f64;
    for x in vals {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            c += (sum - t) + x;
        } else {
            c += (x - t) + sum;
        }
        sum = t;
    }
    sum + c
}

fn unit(v: Vec3) -> Vec3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let n = if n == 0.0 { 1.0 } else { n };
    [v[0] / n, v[1] / n, v[2] / n]
}

/// `(point, unit tangent)` at arc-length fraction `t ∈ [0, 1]` along a polyline.
///
/// A CLOSED path (first ≈ last) wraps the fraction (`t mod 1`); an OPEN path
/// clamps `t` to `[0, 1]`. Returns `None` for an empty path. Faithful to
/// `pathmath.sample_polyline` (same segment walk and accumulation order).
pub fn sample_polyline(pts: &[Vec3], t: f64) -> Option<(Vec3, Vec3)> {
    if pts.is_empty() {
        return None;
    }
    if pts.len() == 1 {
        return Some((pts[0], [0.0, 0.0, 1.0]));
    }
    let closed = dist(pts[0], pts[pts.len() - 1]) < 1e-9;
    let t = if closed {
        t.rem_euclid(1.0)
    } else {
        t.clamp(0.0, 1.0)
    };
    let seglen: Vec<f64> = pts.windows(2).map(|w| dist(w[0], w[1])).collect();
    let total: f64 = neumaier_sum(seglen.iter().copied());
    let target = t * total;
    let mut acc = 0.0;
    for (i, &d) in seglen.iter().enumerate() {
        if acc + d >= target {
            let f = if d > 1e-12 { (target - acc) / d } else { 0.0 };
            let (a, b) = (pts[i], pts[i + 1]);
            let p = [
                a[0] + (b[0] - a[0]) * f,
                a[1] + (b[1] - a[1]) * f,
                a[2] + (b[2] - a[2]) * f,
            ];
            let tang = if d > 1e-12 {
                unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]])
            } else {
                [0.0, 0.0, 1.0]
            };
            return Some((p, tang));
        }
        acc += d;
    }
    let a = pts[pts.len() - 2];
    let b = pts[pts.len() - 1];
    Some((b, unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]])))
}
