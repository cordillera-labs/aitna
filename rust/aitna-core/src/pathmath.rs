//! Pure path sampling — a port of `aitna/pathmath.py`. Currently the one
//! function the rig pose core needs: [`sample_polyline`], the single
//! parameterization shared by `@ t` spine sampling, the `travel` joint's pose,
//! and every runtime port (so a `travel` rides exactly the curve `@ t` samples).
//! The heavier curvature analytics (catmull_rom, sustained_turn_fraction) are
//! not needed until the checker port and are omitted here.

use crate::mat4::Vec3;
use crate::vecnorm::dist3;

/// Sum floats the way CPython's built-in `sum()` does since 3.12 — NEUMAIER
/// compensated summation. The reference's `total = sum(seglen)` uses it, so the
/// polyline's total arc length (and hence the `target` a fraction maps to) must
/// match bit-for-bit; a naive running total diverges by ~1 ULP over many
/// segments and shifts the sampled point.
///
/// This is the crate's ONE compensated-sum kernel (`compile` re-exports it).
pub(crate) fn neumaier_sum(vals: impl Iterator<Item = f64>) -> f64 {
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

/// `pathmath.py::_unit` — `math.sqrt(sum(c * c for c in v)) or 1.0`. CPython's
/// builtin `sum()` is Neumaier-compensated (3.12+), so the norm MUST go through
/// [`neumaier_sum`]: a naive `v0²+v1²+v2²` differs in the last ULP on ~9.4% of
/// random 3-vectors, and this value lands on the wire as a `travel` joint `axis`.
fn unit(v: Vec3) -> Vec3 {
    let n = neumaier_sum(v.iter().map(|c| c * c)).sqrt();
    let n = if n == 0.0 { 1.0 } else { n };
    [v[0] / n, v[1] / n, v[2] / n]
}

/// `(point, unit tangent)` at arc-length fraction `t ∈ [0, 1]` along a polyline.
///
/// A CLOSED path (first ≈ last) wraps the fraction (`t mod 1`); an OPEN path
/// clamps `t` to `[0, 1]`. Returns `None` for an empty path. Faithful to
/// `pathmath.sample_polyline` (same segment walk and accumulation order).
///
/// Float-exactness contract (`pathmath.py:32`): `math.dist` = [`dist3`]
/// (`vecnorm`'s correctly-rounded `vector_norm`) for BOTH the closure test and
/// every `seglen`; the arc-length `total` is a builtin `sum()` =
/// [`neumaier_sum`]; `_unit` is `sqrt` over a builtin `sum()` too. NB the walk
/// accumulates `acc += d` NAIVELY while `total` is compensated — that asymmetry
/// is the reference's own, so it is preserved deliberately; "fixing" it into a
/// compensated walk breaks parity.
pub fn sample_polyline(pts: &[Vec3], t: f64) -> Option<(Vec3, Vec3)> {
    if pts.is_empty() {
        return None;
    }
    if pts.len() == 1 {
        return Some((pts[0], [0.0, 0.0, 1.0]));
    }
    let closed = dist3(pts[0], pts[pts.len() - 1]) < 1e-9;
    let t = if closed {
        t.rem_euclid(1.0)
    } else {
        t.clamp(0.0, 1.0)
    };
    let seglen: Vec<f64> = pts.windows(2).map(|w| dist3(w[0], w[1])).collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// REGRESSION GATE for the `math.dist` / Neumaier-`_unit` fix.
    ///
    /// This module used to compute `dist` as a naive `sqrt(dx²+dy²+dz²)` and
    /// `_unit`'s norm as a naive `sqrt(v0²+v1²+v2²)`. The reference uses
    /// `math.dist` (correctly-rounded `vector_norm`) and `math.sqrt(sum(…))`
    /// (Neumaier), which differ in the last ULP on ~18% / ~9% of random
    /// 3-vectors — enough to move a `travel` joint's wire `pivot`/`axis`.
    ///
    /// The fixture is `gondola_line`'s real `catmull` cable rail (41 points, the
    /// sag curve at its default params). Under the naive sampler t = 0.25 / 0.5 /
    /// 0.77 each land one ULP off in `pivot[0]`; the expectations below are minted
    /// from CPython 3.12 `aitna.pathmath.sample_polyline` and must match to 0 ULP.
    #[test]
    fn sample_polyline_matches_cpython_bit_exact() {
        #[rustfmt::skip]
        let pts: [Vec3; 41] = [
            [-3.0, 0.0, 2.4],
            [-2.9107499999999997, 0.0, 2.371875],
            [-2.796, 0.0, 2.334],
            [-2.6602499999999996, 0.0, 2.288625],
            [-2.508, 0.0, 2.238],
            [-2.34375, 0.0, 2.184375],
            [-2.1719999999999997, 0.0, 2.13],
            [-1.9972500000000002, 0.0, 2.0771249999999997],
            [-1.8239999999999998, 0.0, 2.0279999999999996],
            [-1.6567500000000002, 0.0, 1.9848749999999993],
            [-1.5, 0.0, 1.95],
            [-1.35, 0.0, 1.9215],
            [-1.2, 0.0, 1.896],
            [-1.05, 0.0, 1.8735],
            [-0.8999999999999999, 0.0, 1.8539999999999999],
            [-0.75, 0.0, 1.8374999999999997],
            [-0.6000000000000001, 0.0, 1.8239999999999998],
            [-0.4500000000000002, 0.0, 1.8135],
            [-0.2999999999999998, 0.0, 1.8059999999999996],
            [-0.1499999999999999, 0.0, 1.8014999999999997],
            [0.0, 0.0, 1.7999999999999998],
            [0.15000000000000002, 0.0, 1.8014999999999999],
            [0.30000000000000004, 0.0, 1.8059999999999998],
            [0.44999999999999996, 0.0, 1.8135],
            [0.6000000000000001, 0.0, 1.8239999999999998],
            [0.75, 0.0, 1.8375],
            [0.8999999999999999, 0.0, 1.8539999999999999],
            [1.0499999999999998, 0.0, 1.8735],
            [1.2000000000000002, 0.0, 1.8959999999999997],
            [1.35, 0.0, 1.9214999999999998],
            [1.5, 0.0, 1.95],
            [1.65675, 0.0, 1.984875],
            [1.824, 0.0, 2.0279999999999996],
            [1.99725, 0.0, 2.077125],
            [2.172, 0.0, 2.13],
            [2.34375, 0.0, 2.184375],
            [2.508, 0.0, 2.238],
            [2.6602499999999996, 0.0, 2.288625],
            [2.7960000000000003, 0.0, 2.334],
            [2.91075, 0.0, 2.371875],
            [3.0, 0.0, 2.4],
        ];
        #[rustfmt::skip]
        let cases: &[(f64, Vec3, Vec3)] = &[
            (0.25, [-1.5278049203551292, 0.0, 1.956186262184275],
                   [0.9761320819465085, 0.0, -0.21717771201201777]),
            (0.5,  [4.4406700705476585e-16, 0.0, 1.7999999999999998],
                   [0.9999500037496877, 0.0, 0.009999500037497253]),
            (0.77, [1.647939535296557, 0.0, 1.9829147769918176],
                   [0.9761320819465075, 0.0, 0.217177712012022]),
        ];
        for &(t, p_ref, tan_ref) in cases {
            let (p, tan) = sample_polyline(&pts, t).expect("non-empty path");
            for k in 0..3 {
                assert_eq!(
                    p[k].to_bits(),
                    p_ref[k].to_bits(),
                    "t={t} point[{k}]: {:?} != ref {:?}",
                    p[k],
                    p_ref[k]
                );
                assert_eq!(
                    tan[k].to_bits(),
                    tan_ref[k].to_bits(),
                    "t={t} tangent[{k}]: {:?} != ref {:?}",
                    tan[k],
                    tan_ref[k]
                );
            }
        }
    }
}
