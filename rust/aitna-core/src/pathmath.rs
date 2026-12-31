//! Pure path sampling — a port of `aitna/pathmath.py`. Two functions so far:
//! [`sample_polyline`], the single parameterization shared by `@ t` spine
//! sampling, the `travel` joint's pose, and every runtime port (so a `travel`
//! rides exactly the curve `@ t` samples), and [`catmull_rom`], the spline the
//! `catmull [...]` path constructor lays down (the curve a `travel` then rides).
//! The curvature analytics (`sustained_turn_fraction`) are not needed until the
//! checker port and are omitted here.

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

/// The two control points that the first and the last span of a `catmull` need — a
/// port of `pathmath._catmull_net`. An OPEN list doubles its end points. A CLOSED
/// list (its last point is its first point, and it has three or more different
/// points) takes the neighbours across the seam, so the curve does not depend on
/// the point where the list starts. `p` has two points or more.
fn catmull_ends(p: &[Vec3]) -> (Vec3, Vec3) {
    let n = p.len();
    let far = p.iter().map(|q| dist3(p[0], *q)).fold(0.0_f64, f64::max);
    if n > 3 && dist3(p[0], p[n - 1]) <= 1e-9 * far {
        (p[n - 2], p[1])
    } else {
        (p[0], p[n - 1])
    }
}

/// Uniform Catmull-Rom through `p`, with the ends of [`catmull_ends`] — a port of
/// `pathmath.catmull_rom`, the sampling `catmull [...]` uses.
///
/// Yields `(p.len() - 1) * spp + 1` points: `spp` samples per control segment
/// (`t = s/spp`, so the segment's own endpoint is emitted by the NEXT segment's
/// `t = 0`) plus the final control point appended verbatim. Fewer than 2 control
/// points passes through unchanged.
///
/// Float-exactness contract: the basis is transcribed from the reference
/// expression term for term. `+` associates left-to-right in BOTH languages and
/// float addition is not associative, so the sum order — `2·p1`, then the `t`
/// term, then `t²`, then `t³`, and inside each coefficient the same left fold —
/// is load-bearing; factoring it into a Horner form, or merely commuting a term
/// of a coefficient sum, changes the last ULP. (`t3 = t * t * t` is written as
/// the reference writes it; that one IS `t2 * t` bit-for-bit, since `*` is
/// left-associative — a rare place where a rewrite happens to be safe.) There is
/// no `sum()` here, so no compensated summation is involved.
pub fn catmull_rom(p: &[Vec3], spp: usize) -> Vec<Vec3> {
    let n = p.len();
    if n < 2 {
        return p.to_vec();
    }
    // `ext = _catmull_net(P)` — indexed rather than materialized.
    let (before, after) = catmull_ends(p);
    let ext = |i: usize| -> Vec3 {
        if i == 0 {
            before
        } else if i > n {
            after
        } else {
            p[i - 1]
        }
    };
    let mut out = Vec::with_capacity((n - 1) * spp + 1);
    // `for i in range(1, len(ext) - 2)` with `len(ext) == n + 2` → `1..n`.
    for i in 1..n {
        let (p0, p1, p2, p3) = (ext(i - 1), ext(i), ext(i + 1), ext(i + 2));
        for s in 0..spp {
            let t = (s as f64) / (spp as f64);
            let t2 = t * t;
            let t3 = t * t * t;
            let mut q = [0.0_f64; 3];
            for (k, qk) in q.iter_mut().enumerate() {
                *qk = 0.5
                    * ((2.0 * p1[k])
                        + (-p0[k] + p2[k]) * t
                        + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                        + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3);
            }
            out.push(q);
        }
    }
    out.push(p[n - 1]);
    out
}

/// The EXACT cubic pieces of `catmull_rom(p)` — a port of
/// `pathmath.catmull_pieces`. One piece per span, as `(c0, c1, c2, c3, end)` in
/// POWER basis `c0 + c1·t + c2·t² + c3·t³` over t ∈ [0, 1], plus the span's
/// exact endpoint (the control point it interpolates).
///
/// Same ends as [`catmull_rom`] ([`catmull_ends`]), and the coefficients are that
/// function's own terms with its `0.5` factor folded in. Folding is safe:
/// multiplication by a power of two is exact and commutes with rounding, so the
/// two agree bit-for-bit — `piece_coherence` pins it. Empty for < 2 points.
///
/// The caller wraps each tuple in a `geo::Piece::Cubic`; this module stays free
/// of the geo layer, exactly as the reference keeps `pathmath` free of it.
#[allow(clippy::type_complexity)]
pub fn catmull_pieces(p: &[Vec3]) -> Vec<(Vec3, Vec3, Vec3, Vec3, Vec3)> {
    let n = p.len();
    if n < 2 {
        return Vec::new();
    }
    let (before, after) = catmull_ends(p);
    let ext = |i: usize| -> Vec3 {
        if i == 0 {
            before
        } else if i > n {
            after
        } else {
            p[i - 1]
        }
    };
    let mut out = Vec::with_capacity(n - 1);
    for i in 1..n {
        let (p0, p1, p2, p3) = (ext(i - 1), ext(i), ext(i + 1), ext(i + 2));
        let mut c = [[0.0_f64; 3]; 4];
        for k in 0..3 {
            c[0][k] = 0.5 * (2.0 * p1[k]);
            c[1][k] = 0.5 * (-p0[k] + p2[k]);
            c[2][k] = 0.5 * (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]);
            c[3][k] = 0.5 * (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]);
        }
        out.push((c[0], c[1], c[2], c[3], p2));
    }
    out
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
/// The `arc` VALUE constructor's own resolution (`eval.rs`/`compile.rs`'s
/// `arc` handling) — the definition of "the curve" for `arc`. A port of
/// `pathmath.ARC_STEPS` (`pathmath.py`). The I-TRAVEL-SEG checker lint
/// (`sem.rs`) must sample the SAME curve the value builds, not an
/// independent resolution — the bug the resolution-invariant-denotation
/// sampling survey found was the lint sampling at n=48 while the value used
/// steps=24, two different curves for one `arc`.
pub const ARC_STEPS: usize = 24;

/// The corners `(x, y)` of a regular polygon with `n` sides, the centre at the origin and the
/// distance `r` from the centre to each corner (`pathmath.polygon_corners`). ONE law for each
/// use of `ngon` and `prism` (DECISIONS, "A regular polygon stands on a flat edge").
///
/// An edge is parallel to X on the -Y side. The first corner is the left end of that edge, as
/// the first corner of a `quad`, and the order is counter-clockwise. The angle of a corner is
/// measured from -Y, so the two halves are mirrors of each other to the last bit, and each edge
/// that is parallel to X has ONE y.
pub fn polygon_corners(n: usize, r: f64) -> Vec<[f64; 2]> {
    (0..n as i64)
        .map(|k| {
            let n = n as i64;
            // the angle from -Y, in half sides
            let m = 2 * k - 1;
            let m = if m > n { m - 2 * n } else { m };
            if m == n {
                return [0.0, r]; // the top corner of an odd polygon
            }
            let a = core::f64::consts::PI * m as f64 / n as f64;
            [r * libm::sin(a), -(r * libm::cos(a))]
        })
        .collect()
}

/// `pathmath.arc_points` (`pathmath.py`) — sample an `arc` (circle segment in
/// the XY plane at `center[2]`) into an `n + 1`-point polyline.
pub fn arc_points(center: Vec3, radius: f64, a0: f64, a1: f64, n: usize) -> Vec<Vec3> {
    let (cx, cy, cz) = (center[0], center[1], center[2]);
    (0..=n)
        .map(|i| {
            let ang = a0 + (a1 - a0) * (i as f64) / (n as f64);
            [cx + radius * libm::cos(ang), cy + radius * libm::sin(ang), cz]
        })
        .collect()
}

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

    fn assert_bits(got: &[Vec3], want: &[Vec3], what: &str) {
        assert_eq!(got.len(), want.len(), "{what}: length");
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            for k in 0..3 {
                assert_eq!(
                    g[k].to_bits(),
                    w[k].to_bits(),
                    "{what}: [{i}][{k}]: {:?} != ref {:?}",
                    g[k],
                    w[k]
                );
            }
        }
    }

    /// BIT-EXACT GATE for [`catmull_rom`] against CPython-minted expectations
    /// (twin of `sample_polyline_matches_cpython_bit_exact` and `vecnorm`'s
    /// `dist_matches_cpython_bit_exact`).
    ///
    /// Case 1 is `gondola_line`'s real cable rail at its default params — the
    /// SAME 41 points the `sample_polyline` fixture above rides, so the two tests
    /// pin the whole `catmull → travel` chain end to end. Its visible asymmetry
    /// (`-2.9107499999999997` against `+2.91075` for a geometrically mirrored
    /// control net) is exactly the sum-order signal being gated.
    ///
    /// Case 2 is a deliberately gnarly net (π/7, √2, e², 1/7, 0.1+0.2) with
    /// `spp = 3`, so a mis-transcribed coefficient fold or a Horner-factored
    /// basis shows up where the round numbers of case 1 might hide it.
    ///
    /// TEETH VERIFIED by perturbation: factoring the basis into a Horner form
    /// fails at `[1][0]` (-2.91075 vs -2.9107499999999997), and merely commuting
    /// `4*p2` ahead of `-5*p1` inside the `t²` coefficient fails at `[15][2]`
    /// (1.8375 vs 1.8374999999999997).
    // The gnarly fixture below deliberately holds √2, e² and π/7 as LITERALS —
    // they are CPython-minted expectations, not constants to be rebuilt.
    #[allow(clippy::approx_constant)]
    #[test]
    fn catmull_rom_matches_cpython_bit_exact() {
        #[rustfmt::skip]
        let gondola_ctrl: [Vec3; 5] = [
            [-3.0, 0.0, 2.4],
            [-1.5, 0.0, 1.95],
            [0.0, 0.0, 1.7999999999999998],
            [1.5, 0.0, 1.95],
            [3.0, 0.0, 2.4],
        ];
        #[rustfmt::skip]
        let gondola_want: [Vec3; 41] = [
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
        assert_bits(&catmull_rom(&gondola_ctrl, 10), &gondola_want, "gondola_line rail");

        #[rustfmt::skip]
        let gnarly_ctrl: [Vec3; 5] = [
            [0.1, -0.7, 0.3333333333333333],
            [0.4487989505128276, 1.4142135623730951, -0.123456789],
            [-2.718281828459045, 0.30000000000000004, 5.5],
            [0.001, -0.14285714285714285, 7.3890560989306495],
            [7.7, 0.30000000000000004, -3.141592653589793],
        ];
        #[rustfmt::skip]
        let gnarly_want: [Vec3; 13] = [
            [0.1, -0.7, 0.3333333333333333],
            [0.32064712529905526, -0.03229918291267199, -0.01028806546913584],
            [0.5800496895439802, 0.870314252216111, -0.404663922308642],
            [0.4487989505128276, 1.4142135623730951, -0.123456789],
            [-0.5644725368652601, 1.257086738988598, 1.4389512839038032],
            [-1.9683973275194253, 0.7412457906323016, 3.676942346955755],
            [-2.718281828459045, 0.30000000000000004, 5.5],
            [-2.4323154184690963, 0.06984661442738986, 6.86629670822095],
            [-1.4923087187646018, -0.08571161342122564, 7.817660006434194],
            [0.001, -0.14285714285714285, 7.3890560989306495],
            [2.483613468774744, -0.04444444444444443, 4.4087939573639],
            [5.519528956609594, 0.1523809523809524, 0.04856461008036339],
            [7.7, 0.30000000000000004, -3.141592653589793],
        ];
        assert_bits(&catmull_rom(&gnarly_ctrl, 3), &gnarly_want, "gnarly net");

        // Degenerate arms: < 2 control points pass through unchanged.
        assert!(catmull_rom(&[], 10).is_empty());
        assert_bits(&catmull_rom(&[[1.0, 2.0, 3.0]], 10), &[[1.0, 2.0, 3.0]], "single");
    }

    /// A CLOSED `catmull` is a smooth loop, and the curve does not depend on the point
    /// where the list starts (AF-173). The points are CPython-minted.
    #[allow(clippy::approx_constant)]
    #[test]
    fn a_closed_catmull_does_not_depend_on_its_first_point() {
        #[rustfmt::skip]
        let c: [Vec3; 4] = [
            [0.1, -0.7, 0.3333333333333333],
            [0.4487989505128276, 1.4142135623730951, -0.123456789],
            [-2.718281828459045, 0.30000000000000004, 5.5],
            [0.001, -0.14285714285714285, 7.3890560989306495],
        ];
        #[rustfmt::skip]
        let want: [Vec3; 13] = [
            [0.1, -0.7, 0.3333333333333333],
            [0.32798045863238867, -0.07356902418251333, -0.5329341962541222],
            [0.583716356210647, 0.84967933158119, -0.6659869877011348],
            [0.4487989505128276, 1.4142135623730951, -0.123456789],
            [-0.5644725368652601, 1.257086738988598, 1.4389512839038032],
            [-1.9683973275194253, 0.7412457906323016, 3.676942346955755],
            [-2.718281828459045, 0.30000000000000004, 5.5],
            [-2.150833936987615, 0.1068836514644269, 6.737595745742315],
            [-0.9293457558016387, -0.01163753934715156, 7.560258081476923],
            [0.001, -0.14285714285714285, 7.3890560989306495],
            [0.218843137274269, -0.4190449467545591, 5.455319809871987],
            [0.14554384916419966, -0.707931163350388, 2.527719202532438],
            [0.1, -0.7, 0.3333333333333333],
        ];
        for k in 0..4 {
            let mut net: Vec<Vec3> = (0..4).map(|i| c[(i + k) % 4]).collect();
            net.push(net[0]);
            let turned: Vec<Vec3> = (0..13).map(|i| want[(i + 3 * k) % 12]).collect();
            assert_bits(&catmull_rom(&net, 3), &turned, "closed net");
            // The tangent at the end of the last piece is the tangent at the start of the first.
            let pieces = catmull_pieces(&net);
            let (first, last) = (pieces[0], pieces[3]);
            for a in 0..3 {
                let end = last.1[a] + 2.0 * last.2[a] + 3.0 * last.3[a];
                assert!((end - first.1[a]).abs() < 1e-12, "the seam has a corner");
            }
        }
    }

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
