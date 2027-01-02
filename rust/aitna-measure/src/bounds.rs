//! How far a curve, or a set of points, reaches: along one direction, and as a box along the axes.
//!
//! The farthest point of a piece is at one of its ends or where the curve is square to the direction.
//! Each of those places has a closed form, so there is no sampling. The arithmetic is normative, and
//! `aitna/bpy/curve.py` is the Python twin.

use crate::curve::{dot, point, sub, Piece};

/// The least and the greatest corner of a box.
pub type Bounds = ([f64; 3], [f64; 3]);

/// The `t` inside `(0, 1)` where `n·p(t)` is stationary.
pub fn stationary(pc: &Piece, n: [f64; 3]) -> Vec<f64> {
    let mut cands = Vec::new();
    match pc {
        Piece::Arc { radius, a0, a1, u, v, .. } => {
            // f(θ) = n·c + radius·((n·u)·cos θ + (n·v)·sin θ) = C + R·cos(θ − φ)
            let cu = radius * dot(n, *u);
            let cv = radius * dot(n, *v);
            if !(cu == 0.0 && cv == 0.0) {
                let phi = libm::atan2(cv, cu);
                let span = a1 - a0;
                if span != 0.0 {
                    // each turn that the piece has. More than eight turns only repeat the points
                    let turn = 2.0 * std::f64::consts::PI;
                    let first = ((a0.min(*a1) - phi) / turn).floor() as i64 - 1;
                    let last = (((a0.max(*a1) - phi) / turn).ceil() as i64).min(first + 9);
                    for kk in first..=last {
                        for base in [phi, phi + std::f64::consts::PI] {
                            let th = base + (kk as f64) * 2.0 * std::f64::consts::PI;
                            let tt = (th - a0) / span;
                            if 0.0 < tt && tt < 1.0 {
                                cands.push(tt);
                            }
                        }
                    }
                }
            }
        }
        Piece::QuadBez { p0, p1, p2 } => {
            // f(t) is quadratic: f′(t) = 2·(A·n + (B·n)·t)
            let a = dot(n, sub(*p1, *p0));
            let b = dot(
                n,
                [
                    p2[0] - 2.0 * p1[0] + p0[0],
                    p2[1] - 2.0 * p1[1] + p0[1],
                    p2[2] - 2.0 * p1[2] + p0[2],
                ],
            );
            if b != 0.0 {
                let tt = -a / b;
                if 0.0 < tt && tt < 1.0 {
                    cands.push(tt);
                }
            }
        }
        Piece::Cubic { c1, c2, c3, .. } => {
            // f′(t) = (n·c1) + 2·(n·c2)·t + 3·(n·c3)·t²
            let cc1 = dot(n, *c1);
            let cc2 = 2.0 * dot(n, *c2);
            let cc3 = 3.0 * dot(n, *c3);
            cands.extend(quadratic_roots_in_unit(cc3, cc2, cc1));
        }
        Piece::Line { .. } => {}
    }
    cands
}

/// Roots of `a·t² + b·t + c` that lie strictly inside `(0, 1)`, in a fixed
/// order. A zero leading coefficient degrades to the linear case exactly.
fn quadratic_roots_in_unit(a: f64, b: f64, c: f64) -> Vec<f64> {
    let mut out = Vec::new();
    if a == 0.0 {
        if b != 0.0 {
            out.push(-c / b);
        }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let sq = disc.sqrt();
            // the numerically stable pair (avoids cancellation on one root)
            let q = if b != 0.0 {
                -0.5 * (b + sq.copysign(b))
            } else {
                -0.5 * sq
            };
            if q != 0.0 {
                out.push(q / a);
                out.push(c / q);
            } else {
                out.push(0.0);
            }
        }
    }
    out.into_iter().filter(|&t| 0.0 < t && t < 1.0).collect()
}

/// The least and the greatest `n·p` on one piece.
pub fn piece_range(pc: &Piece, n: [f64; 3]) -> (f64, f64) {
    let at = |t: f64| dot(n, point(pc, t));
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for x in [0.0, 1.0].into_iter().chain(stationary(pc, n)).map(at) {
        (lo, hi) = (lo.min(x), hi.max(x));
    }
    (lo, hi)
}

/// The box of a curve, or `None` for no pieces.
pub fn bounds(pieces: &[Piece]) -> Option<Bounds> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for pc in pieces {
        for k in 0..3 {
            let mut n = [0.0; 3];
            n[k] = 1.0;
            let (a, b) = piece_range(pc, n);
            (lo[k], hi[k]) = (lo[k].min(a), hi[k].max(b));
        }
    }
    (!pieces.is_empty()).then_some((lo, hi))
}

/// The box of a set of points, or `None` for no points.
pub fn bounds_of_points<'p>(points: impl IntoIterator<Item = &'p [f64; 3]>) -> Option<Bounds> {
    let mut all = points.into_iter();
    let first = *all.next()?;
    Some(all.fold((first, first), |(mut lo, mut hi), p| {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
        (lo, hi)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

    const O: [f64; 3] = [0.0; 3];
    const X: [f64; 3] = [1.0, 0.0, 0.0];
    const Y: [f64; 3] = [0.0, 1.0, 0.0];

    fn near(got: Option<Bounds>, lo: [f64; 3], hi: [f64; 3]) {
        let (a, b) = got.unwrap();
        assert!((0..3).all(|k| (a[k] - lo[k]).abs() < 1e-14 && (b[k] - hi[k]).abs() < 1e-14), "{a:?} {b:?}, not {lo:?} {hi:?}");
    }

    fn arc(a0: f64, a1: f64) -> Piece {
        Piece::Arc { center: [3.0, 0.0, 1.0], radius: 0.5, a0, a1, u: X, v: Y }
    }

    #[test]
    fn a_line_and_an_arc_have_their_box() {
        near(bounds(&[Piece::Line { a: [1.0, 5.0, 1.0], b: [4.0, 2.0, 1.0] }]), [1.0, 2.0, 1.0], [4.0, 5.0, 1.0]);
        near(bounds(&[arc(0.0, TAU)]), [2.5, -0.5, 1.0], [3.5, 0.5, 1.0]);
        // from 45° to 135°: the top is inside, and the ends are at ±√½
        let c = 0.5 * FRAC_1_SQRT_2;
        near(bounds(&[arc(PI / 4.0, 3.0 * PI / 4.0)]), [3.0 - c, c, 1.0], [3.0 + c, 0.5, 1.0]);
        assert_eq!(bounds(&[]), None);
    }

    /// The angles of an arc have no limit, and more than one turn is the whole circle.
    #[test]
    fn an_arc_far_from_the_angle_zero_has_its_box() {
        for turns in [-7.0, -3.0, 3.0, 40.0] {
            let (a0, a1) = (PI / 4.0 + TAU * turns, 3.0 * PI / 4.0 + TAU * turns);
            for pc in [arc(a0, a1), arc(a1, a0)] {
                let (lo, hi) = bounds(&[pc]).unwrap();
                assert!((hi[1] - 0.5).abs() < 1e-14 && (lo[1] - 0.5 * FRAC_1_SQRT_2).abs() < 1e-13, "{turns}: {lo:?} {hi:?}");
            }
        }
        near(bounds(&[arc(0.3, 0.3 + 1000.0 * TAU)]), [2.5, -0.5, 1.0], [3.5, 0.5, 1.0]);
    }

    #[test]
    fn the_range_of_an_ellipse_is_its_support() {
        // x = 2 cos θ + sin θ, y = sin θ: along (1, 1) the height is 2 cos θ + 2 sin θ, so √8
        let pc = Piece::Arc { center: O, radius: 1.0, a0: 0.0, a1: TAU, u: [2.0, 0.0, 0.0], v: [1.0, 1.0, 0.0] };
        let (lo, hi) = piece_range(&pc, [1.0, 1.0, 0.0]);
        assert!((hi - 8f64.sqrt()).abs() < 1e-14 && (lo + 8f64.sqrt()).abs() < 1e-14, "{lo} {hi}");
    }

    #[test]
    fn a_bezier_and_a_cubic_turn_inside() {
        // y = 2t(1 − t) has its top ½ at t = ½
        near(bounds(&[Piece::QuadBez { p0: O, p1: [1.0, 1.0, 0.0], p2: [2.0, 0.0, 0.0] }]), O, [2.0, 0.5, 0.0]);
        // y = t − 3t² + 2t³ = t(1 − t)(1 − 2t) has its turns at t = ½ ∓ √3/6, with the heights ±√3/18
        let pc = Piece::Cubic { c0: O, c1: [1.0, 1.0, 0.0], c2: [0.0, -3.0, 0.0], c3: [0.0, 2.0, 0.0], end: X };
        let h = 3f64.sqrt() / 18.0;
        near(bounds(&[pc]), [0.0, -h, 0.0], [1.0, h, 0.0]);
    }

    #[test]
    fn points_have_a_box() {
        let all = [[1.0, -2.0, 3.0], [0.0, 5.0, 3.0], [0.5, 0.0, -1.0]];
        assert_eq!(bounds_of_points(&all), Some(([0.0, -2.0, -1.0], [1.0, 5.0, 3.0])));
        assert_eq!(bounds_of_points(&[]), None);
    }
}
