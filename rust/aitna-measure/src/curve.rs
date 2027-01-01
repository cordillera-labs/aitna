//! A piece of a curve: its points, its arc length, and the point at a given length.
//!
//! The arithmetic is normative, down to its order (`spec/aitna_operational_semantics.md` §3.7.1).
//! `aitna/bpy/curve.py` is the Python twin, and the two give the same bits.
//!
//! | Piece | Arc length |
//! |---|---|
//! | `Line` | the distance of its ends |
//! | `Arc` that is a circle | radius times angle |
//! | `QuadBez` | the closed form with `asinh` |
//! | `Cubic`, and an `Arc` that is an ellipse | an integral, with an error below 1e-12 of the length |

use crate::norm::{dist3, sum, vector_norm};

/// One piece, over the parameter `t` in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    /// From `a` to `b`.
    Line { a: [f64; 3], b: [f64; 3] },
    /// `center + radius·(cos θ·u + sin θ·v)`, with `θ = a0 + (a1 − a0)·t`.
    Arc { center: [f64; 3], radius: f64, a0: f64, a1: f64, u: [f64; 3], v: [f64; 3] },
    /// `(1−t)²·p0 + 2(1−t)t·p1 + t²·p2`.
    QuadBez { p0: [f64; 3], p1: [f64; 3], p2: [f64; 3] },
    /// `c0 + c1·t + c2·t² + c3·t³`, and `end` at `t = 1`.
    Cubic { c0: [f64; 3], c1: [f64; 3], c2: [f64; 3], c3: [f64; 3], end: [f64; 3] },
}

/// The panels of the composite Gauss-Legendre rule for the arc length of a cubic, before a split.
const CUBIC_PANELS: usize = 24;

/// The same for an `Arc` that is an ellipse, over its whole span.
const ELLIPSE_PANELS: usize = 48;

/// The error that the arc length of one piece can have, as a part of that length, and the
/// largest number of times that a panel is halved for it. The estimate for a panel is its
/// difference to its two halves. A turn of a curve with the speed 0 needs about 20 splits.
const LENGTH_REL: f64 = 1e-12;
const LENGTH_SPLITS: u32 = 40;

/// An `Arc` is a circle when `u` and `v` are orthonormal to this tolerance. It is larger
/// than the one of a similarity in `aitna-core`, so an arc under a similarity stays a circle.
const CIRCLE_REL: f64 = 1e-8;

/// Where a curve turns back, its speed is zero, and a Newton step from a residual that is only
/// rounding goes far away. So at a speed and a residual below these parts of the length, the
/// parameter is the answer.
const TURN_SPEED: f64 = 1e-6;
const TURN_REST: f64 = 1e-15;

/// Safeguarded-Newton steps for the arc-length inversion inside ONE piece.
const NEWTON_STEPS: usize = 8;

/// The 5-node Gauss-Legendre rule on `[-1, 1]`, as `(nodes, weights)` in a
/// FIXED order: `-outer, -inner, 0, +inner, +outer`.
///
/// Derived, not transcribed. Every value is a closed form over integer
/// literals and `sqrt`, and IEEE-754 `sqrt` is correctly rounded, so Python
/// and Rust compute bit-identical constants from the same expressions.
pub fn gl5() -> ([f64; 5], [f64; 5]) {
    let inner = (5.0_f64 - 2.0 * (10.0_f64 / 7.0).sqrt()).sqrt() / 3.0;
    let outer = (5.0_f64 + 2.0 * (10.0_f64 / 7.0).sqrt()).sqrt() / 3.0;
    let w_inner = (322.0_f64 + 13.0 * 70.0_f64.sqrt()) / 900.0;
    let w_outer = (322.0_f64 - 13.0 * 70.0_f64.sqrt()) / 900.0;
    let w_mid = 128.0_f64 / 225.0;
    (
        [-outer, -inner, 0.0, inner, outer],
        [w_outer, w_inner, w_mid, w_inner, w_outer],
    )
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm3(v: [f64; 3]) -> f64 {
    vector_norm(&mut [v[0], v[1], v[2]])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `p(t)` on one piece, `t ∈ [0, 1]`. INCLUDES the endpoint pinning: a Line,
/// QuadBez or Cubic returns its stored endpoint at `t = 0.0` / `1.0` rather
/// than the rounding of its own polynomial there, so a piece ends ON the
/// point it interpolates. `Arc` evaluates its formula at every `t`.
pub fn point(pc: &Piece, t: f64) -> [f64; 3] {
    match pc {
        Piece::Line { a, b } => {
            if t == 0.0 {
                *a
            } else if t == 1.0 {
                *b
            } else {
                [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                ]
            }
        }
        Piece::Arc { center, radius, a0, a1, u, v } => {
            let th = a0 + (a1 - a0) * t;
            let (co, si) = (libm::cos(th), libm::sin(th));
            [
                center[0] + (radius * co) * u[0] + (radius * si) * v[0],
                center[1] + (radius * co) * u[1] + (radius * si) * v[1],
                center[2] + (radius * co) * u[2] + (radius * si) * v[2],
            ]
        }
        Piece::QuadBez { p0, p1, p2 } => {
            if t == 0.0 {
                *p0
            } else if t == 1.0 {
                *p2
            } else {
                let (om_t, tt) = (1.0 - t, t);
                [
                    om_t * om_t * p0[0] + 2.0 * om_t * tt * p1[0] + tt * tt * p2[0],
                    om_t * om_t * p0[1] + 2.0 * om_t * tt * p1[1] + tt * tt * p2[1],
                    om_t * om_t * p0[2] + 2.0 * om_t * tt * p1[2] + tt * tt * p2[2],
                ]
            }
        }
        Piece::Cubic { c0, c1, c2, c3, end } => {
            if t == 0.0 {
                *c0
            } else if t == 1.0 {
                *end
            } else {
                let (t2, t3) = (t * t, t * t * t);
                [
                    c0[0] + c1[0] * t + c2[0] * t2 + c3[0] * t3,
                    c0[1] + c1[1] * t + c2[1] * t2 + c3[1] * t3,
                    c0[2] + c1[2] * t + c2[2] * t2 + c3[2] * t3,
                ]
            }
        }
    }
}

/// `dp/dt` on one piece — NOT normalized (its magnitude is the speed the
/// quadrature and the Newton inversion both read).
pub fn derivative(pc: &Piece, t: f64) -> [f64; 3] {
    match pc {
        Piece::Line { a, b } => sub(*b, *a),
        Piece::Arc { radius, a0, a1, u, v, .. } => {
            let dth = a1 - a0;
            let th = a0 + dth * t;
            let (co, si) = (libm::cos(th), libm::sin(th));
            let k = radius * dth;
            [
                (k * -si) * u[0] + (k * co) * v[0],
                (k * -si) * u[1] + (k * co) * v[1],
                (k * -si) * u[2] + (k * co) * v[2],
            ]
        }
        Piece::QuadBez { p0, p1, p2 } => {
            // p′(t) = 2·(A + B·t),  A = p1 − p0,  B = p2 − 2·p1 + p0
            let a = sub(*p1, *p0);
            let b = [
                p2[0] - 2.0 * p1[0] + p0[0],
                p2[1] - 2.0 * p1[1] + p0[1],
                p2[2] - 2.0 * p1[2] + p0[2],
            ];
            [
                2.0 * (a[0] + b[0] * t),
                2.0 * (a[1] + b[1] * t),
                2.0 * (a[2] + b[2] * t),
            ]
        }
        Piece::Cubic { c1, c2, c3, .. } => [
            c1[0] + 2.0 * c2[0] * t + 3.0 * c3[0] * t * t,
            c1[1] + 2.0 * c2[1] * t + 3.0 * c3[1] * t * t,
            c1[2] + 2.0 * c2[2] * t + 3.0 * c3[2] * t * t,
        ],
    }
}

/// The piece's whole arc length — DEFINED as `partial_length(pc, 1.0)`
/// so the total and the partial can never disagree at the upper end.
pub fn length(pc: &Piece) -> f64 {
    partial_length(pc, 1.0)
}

/// Arc length from the piece's start to parameter `t ∈ [0, 1]`.
pub fn partial_length(pc: &Piece, t: f64) -> f64 {
    match pc {
        Piece::Line { a, b } => dist3(*a, *b) * t,
        Piece::Arc { .. } if !is_circle(pc) => speed_integral(pc, t, ELLIPSE_PANELS),
        // the speed is constant
        Piece::Arc { radius, a0, a1, .. } => radius * (a1 - a0).abs() * t,
        Piece::QuadBez { .. } => quadbez_partial(pc, t),
        Piece::Cubic { .. } => speed_integral(pc, t, CUBIC_PANELS),
    }
}

/// `∫₀ᵗ |p′|` for a quadratic Bézier, in CLOSED form.
///
/// With `A = p1 − p0` and `B = p2 − 2·p1 + p0`, `p′(τ) = 2·(A + B·τ)`, so
///
/// ```text
/// S(τ) = |A + B·τ|,  a = B·B,  b = A·B,  Δ = |A × B|² = a·c − b²
/// ∫ 2·S dτ = (a·τ + b)·S(τ)/a + (Δ/(a·√a))·asinh((a·τ + b)/√Δ)
/// ```
///
/// Two degeneracies get EXACT componentwise-zero predicates, not an epsilon:
///
///   B = 0             the control points are equally spaced on a line; the
///                     speed 2·|A| is constant, so L(t) = 2·|A|·t.
///   A × B = 0 (B ≠ 0) the controls are collinear: the curve lies ON a line
///                     and S(τ) = √a·|τ − τ*| with τ* = −b/a. Monotone
///                     outside (0, 1); a cusp inside it, where the halves add.
fn quadbez_partial(pc: &Piece, t: f64) -> f64 {
    let Piece::QuadBez { p0, p1, p2 } = pc else {
        unreachable!()
    };
    let a_v = sub(*p1, *p0);
    let b_v = [
        p2[0] - 2.0 * p1[0] + p0[0],
        p2[1] - 2.0 * p1[1] + p0[1],
        p2[2] - 2.0 * p1[2] + p0[2],
    ];
    if b_v == [0.0, 0.0, 0.0] {
        return 2.0 * norm3(a_v) * t;
    }
    let a = dot(b_v, b_v);
    let b = dot(a_v, b_v);
    let x_v = cross(a_v, b_v);
    if x_v == [0.0, 0.0, 0.0] {
        let ra = a.sqrt();
        let ts = -b / a;
        let (s0, s1) = (ra * (0.0 - ts).abs(), ra * (t - ts).abs());
        if 0.0 < ts && ts < t {
            return (s0 * s0 + s1 * s1) / ra;
        }
        return (s0 + s1) * t; // |s0² − s1²| / √a, and |s0 − s1| = √a·t
    }
    let d = norm3(x_v); // √Δ = |A × B|
    let ra = a.sqrt();
    let s = |tau: f64| {
        norm3([
            a_v[0] + b_v[0] * tau,
            a_v[1] + b_v[1] * tau,
            a_v[2] + b_v[2] * tau,
        ])
    };
    let k = (d * d) / (a * ra);
    let hi = (a * t + b) * s(t) / a + k * ((a * t + b) / d).asinh();
    let lo = b * s(0.0) / a + k * (b / d).asinh();
    hi - lo
}

/// True for each piece that is not an `Arc` with `u` and `v` that are not orthonormal,
/// which is an ellipse.
fn is_circle(pc: &Piece) -> bool {
    let Piece::Arc { u, v, .. } = pc else { return true };
    (dot(*u, *u) - 1.0).abs() <= CIRCLE_REL
        && (dot(*v, *v) - 1.0).abs() <= CIRCLE_REL
        && dot(*u, *v).abs() <= CIRCLE_REL
}

/// `∫₀ᵗ |p′|` for a power-basis cubic or an ellipse, by COMPOSITE Gauss-Legendre: 5 nodes on
/// each of `k` equal panels of `[0, t]`. A panel whose two halves give another value than the
/// panel is split, until the difference is below [`LENGTH_REL`] of the integral for each of the
/// `k` panels. So a sharp turn, where the speed is almost zero, costs more and stays exact, and
/// a panel that is good keeps its value. The terms are summed in the order of the curve.
fn speed_integral(pc: &Piece, t: f64, k: usize) -> f64 {
    let (nodes, weights) = gl5();
    let rule = |mid: f64, half: f64| -> [f64; 5] {
        std::array::from_fn(|i| half * weights[i] * norm3(derivative(pc, mid + half * nodes[i])))
    };
    let half = t / (2.0 * k as f64);
    let mut todo: Vec<(f64, f64, [f64; 5], u32)> = (0..k)
        .map(|j| t * (2 * j + 1) as f64 / (2.0 * k as f64))
        .map(|mid| (mid, half, rule(mid, half), 0))
        .collect();
    let most = LENGTH_REL * sum(todo.iter().flat_map(|p| p.2)) / k as f64;
    todo.reverse();
    let mut terms: Vec<f64> = Vec::with_capacity(5 * k);
    while let Some((mid, half, own, depth)) = todo.pop() {
        let h = 0.5 * half;
        let (a, b) = (rule(mid - h, h), rule(mid + h, h));
        let off = sum(a.into_iter().chain(b)) - sum(own.into_iter());
        if depth == LENGTH_SPLITS || off.abs() <= most {
            terms.extend(own);
        } else {
            todo.push((mid + h, h, b, depth + 1));
            todo.push((mid - h, h, a, depth + 1));
        }
    }
    sum(terms.into_iter())
}

/// The parameter `t` with `partial_length(pc, t) == s`, for
/// `s ∈ [0, length]`.
///
/// A `Line` and a circle travel at constant speed, so the inversion is the exact
/// division `s/length`. An ellipse, a `QuadBez` and a `Cubic` use SAFEGUARDED NEWTON: a
/// bracket `[lo, hi]` that starts at `[0, 1]` and never widens, at most `NEWTON_STEPS`
/// steps, and a bisection step whenever the Newton
/// candidate leaves the bracket or the speed is exactly zero.
///
/// The bracket test is NON-STRICT (`lo <= nt && nt <= hi`) and that is
/// load-bearing. Once Newton converges, `f` is exactly 0, so the next
/// candidate EQUALS the current `t` — which the bracket update has just made
/// an endpoint. A strict test rejects that candidate, bisects away from the
/// answer, and the remaining fixed-count steps wander. The non-strict test
/// makes the converged point a FIXED POINT of the iteration, so running out
/// the full step count costs nothing. A NaN
/// candidate still fails the test (Rust float comparisons are false on NaN,
/// same as Python's `not (lo <= nt <= hi)`) and falls to bisection.
pub fn at_length(pc: &Piece, s: f64, length: f64) -> f64 {
    if length <= 0.0 {
        return 0.0;
    }
    if matches!(pc, Piece::Line { .. } | Piece::Arc { .. }) && is_circle(pc) {
        return s / length;
    }
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    let mut t = s / length;
    for _ in 0..NEWTON_STEPS {
        let f = partial_length(pc, t) - s;
        if f > 0.0 {
            hi = t;
        } else {
            lo = t;
        }
        let d = norm3(derivative(pc, t));
        if d <= TURN_SPEED * length && f.abs() <= TURN_REST * length {
            return t;
        }
        let mut nt = if d > 0.0 { t - f / d } else { 0.5 * (lo + hi) };
        if !(lo <= nt && nt <= hi) {
            nt = 0.5 * (lo + hi);
        }
        // The same bits: the next step reads this `t`, so it finds the same `f` and `d` and sets the
        // same end of the bracket to the value that it has. Then it gives this `nt` again.
        if nt.to_bits() == t.to_bits() {
            return t;
        }
        t = nt;
    }
    t
}

/// The part of one piece from `t0` to `t1`, as a piece with its own `[0, 1]`.
pub fn part(pc: &Piece, t0: f64, t1: f64) -> Piece {
    if t0 == 0.0 && t1 == 1.0 {
        return *pc;
    }
    let (p, q) = (point(pc, t0), point(pc, t1));
    match pc {
        Piece::Line { .. } => Piece::Line { a: p, b: q },
        Piece::Arc { center, radius, a0, a1, u, v } => {
            let d = a1 - a0;
            Piece::Arc {
                center: *center,
                radius: *radius,
                a0: a0 + d * t0,
                a1: if t1 == 1.0 { *a1 } else { a0 + d * t1 },
                u: *u,
                v: *v,
            }
        }
        Piece::QuadBez { p0, p1, p2 } => {
            let w0 = (1.0 - t0) * (1.0 - t1);
            let w1 = (1.0 - t0) * t1 + t0 * (1.0 - t1);
            let w2 = t0 * t1;
            let mid = std::array::from_fn(|k| w0 * p0[k] + w1 * p1[k] + w2 * p2[k]);
            Piece::QuadBez { p0: p, p1: mid, p2: q }
        }
        Piece::Cubic { c2, c3, .. } => {
            let h = t1 - t0;
            let d = derivative(pc, t0);
            Piece::Cubic {
                c0: p,
                c1: std::array::from_fn(|k| h * d[k]),
                c2: std::array::from_fn(|k| h * h * (c2[k] + 3.0 * c3[k] * t0)),
                c3: std::array::from_fn(|k| h * h * h * c3[k]),
                end: q,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{PI, TAU};

    const O: [f64; 3] = [0.0; 3];
    const X: [f64; 3] = [1.0, 0.0, 0.0];
    const Y: [f64; 3] = [0.0, 1.0, 0.0];

    fn near(pc: Piece, want: f64) {
        let got = length(&pc);
        assert!((got - want).abs() <= LENGTH_REL * want, "{pc:?}: {got} and not {want}");
        // the point at a share of the length, and the two parts give the whole
        for share in [0.0, 0.01, 0.3, 0.5, 0.77, 0.999, 1.0] {
            let t = at_length(&pc, share * got, got);
            assert!((partial_length(&pc, t) - share * got).abs() <= LENGTH_REL * want, "{pc:?} at {share}");
        }
        for cut in [0.01, 0.3, 0.77] {
            let t = at_length(&pc, cut * got, got);
            let two = (length(&part(&pc, 0.0, t)), length(&part(&pc, t, 1.0)));
            assert!((two.0 - cut * want).abs() <= 1e-11 * want, "{pc:?} up to {cut}");
            assert!((two.0 + two.1 - want).abs() <= 1e-11 * want, "{pc:?} in two parts at {cut}");
        }
    }

    /// A part is the same curve: its point at `s` is the point of the whole at `t0 + s·(t1 − t0)`.
    #[test]
    fn a_part_of_a_piece_lies_on_the_piece() {
        for pc in [
            Piece::Line { a: X, b: [4.0, 5.0, 1.0] },
            Piece::Arc { center: Y, radius: 0.5, a0: 2.0, a1: 0.5, u: [2.0, 0.0, 0.0], v: Y },
            Piece::QuadBez { p0: O, p1: [1.0, 0.25, 0.0], p2: [1.5, 2.5, 0.0] },
            Piece::Cubic { c0: O, c1: X, c2: [1.5, 8.0, -4.0], c3: [-1.5, -5.0, 3.0], end: [1.0, 3.0, -1.0] },
        ] {
            let sub = part(&pc, 0.2, 0.7);
            for s in [0.0, 0.3, 0.5, 1.0] {
                assert!(dist3(point(&sub, s), point(&pc, 0.2 + 0.5 * s)) < 1e-14, "{pc:?} at {s}");
            }
        }
    }

    #[test]
    fn a_line_and_a_circle_have_a_closed_form() {
        near(Piece::Line { a: [1.0, 1.0, 1.0], b: [4.0, 5.0, 1.0] }, 5.0);
        let arc = |a0, a1| Piece::Arc { center: [3.0, 0.0, 1.0], radius: 0.5, a0, a1, u: X, v: Y };
        near(arc(0.0, TAU), PI);
        near(arc(0.0, PI), PI / 2.0);
        near(arc(2.0, 0.5), 0.75);
    }

    /// The numbers of the next three tests are from `mpmath` 1.x with 40 digits: `quad` of the
    /// speed with a split at each turn, and `ellipe` for an ellipse.
    #[test]
    fn a_wiggly_catmull_rom_has_its_length() {
        // the four pieces through (0,0,0), (1,2,0), (2,-1,1), (3,2,0), (1,1,3)
        let row = |c1, c2, c3, l| near(Piece::Cubic { c0: O, c1, c2, c3, end: O }, l);
        row([0.5, 1.0, 0.0], [1.0, 4.5, -0.5], [-0.5, -3.5, 0.5], 2.324_656_360_091_361);
        row([1.0, -0.5, 0.5], [0.0, -8.0, 2.0], [0.0, 5.5, -1.5], 3.364_950_400_521_809);
        row([1.0, 0.0, 0.0], [1.5, 8.0, -4.0], [-1.5, -5.0, 3.0], 3.436_392_897_747_488_5);
        row([-0.5, 1.0, 1.0], [-4.0, -4.5, 5.5], [2.5, 2.5, -3.5], 3.791_131_292_350_525);
    }

    #[test]
    fn a_turn_with_almost_no_speed_converges() {
        // the speed is 0 at t = 1/4
        let cusp = Piece::Cubic { c0: O, c1: [-0.25, 0.0, 0.0], c2: [0.5, -0.125, 0.0], c3: [0.0, 1.0 / 3.0, 0.0], end: O };
        near(cusp, 0.385_350_834_158_614_7);
        // the speed is 1e-4 at t = 0.4
        near(Piece::Cubic { c0: O, c1: [1e-4, -0.8, 0.0], c2: Y, c3: O, end: O }, 0.520_000_051_915_382_8);
        // there and back on one line, with a stop at the far end
        near(Piece::Cubic { c0: O, c1: [2.0, 0.0, 0.0], c2: [-2.0, 0.0, 0.0], c3: O, end: O }, 1.0);
        let point = Piece::Cubic { c0: X, c1: O, c2: O, c3: O, end: X };
        assert_eq!((length(&point), at_length(&point, 0.0, 0.0)), (0.0, 0.0));
    }

    #[test]
    fn an_ellipse_and_a_quadratic_have_their_lengths() {
        let ellipse = |a: f64| Piece::Arc { center: O, radius: 1.0, a0: 0.0, a1: TAU, u: [a, 0.0, 0.0], v: Y };
        near(ellipse(10.0), 40.639_741_801_008_96);
        near(ellipse(1000.0), 4_000.015_588_104_688);
        near(Piece::QuadBez { p0: O, p1: [1.0, 0.25, 0.0], p2: [1.5, 2.5, 0.0] }, 3.048_918_807_954_594);
        // there and back on one line
        near(Piece::QuadBez { p0: O, p1: X, p2: O }, 1.0);
    }
}
