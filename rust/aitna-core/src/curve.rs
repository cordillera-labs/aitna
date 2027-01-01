//! Exact arithmetic on the curve PIECES a Path value denotes — the Rust mirror
//! of `aitna/bpy/curve.py`. `spec/aitna_operational_semantics.md` §3.7.1
//! ("Exact curve arithmetic") is NORMATIVE for everything here, down to the
//! arithmetic order; this module must agree with the Python reference
//! bit-for-bit.
//!
//! A `Path` value MEANS its pieces, not the sampled polyline
//! (DECISIONS.md, "The language denotes the EXACT curve — sampling is a
//! realizer act"). This module is the denotation-side reader: arc length, the
//! arc-length parameter `@ t`, and the extremes of a linear functional — all
//! from the pieces, none from the samples.
//!
//! Three closed forms and one quadrature:
//!
//!   Line     L = |b − a|                                (`vecnorm::dist3`)
//!   Arc      L = radius · |a1 − a0| for a circle (u, v orthonormal). An uneven
//!            scale makes an ellipse of it, whose u and v are not: quadrature
//!   QuadBez  the log/sqrt closed form below, with two exact degenerate
//!            branches selected by componentwise-zero predicates (no epsilon)
//!   Cubic    no closed form — composite Gauss-Legendre, 5 nodes per panel,
//!            `CUBIC_PANELS` panels, no early exit. The 5-node constants are
//!            DERIVED from integer literals and `sqrt` (never transcribed), so
//!            the two front ends cannot drift on a pasted digit.
//!
//! Pieces are LOCAL to the value; the transform above them stays a `Mat4`
//! carried alongside (`chart::geo_path_pieces` returns the pair). This module
//! composes the matrix at read time under one rule: **arc length is a
//! similarity invariant up to the scale factor**. A similarity scales every
//! length by exactly `s` and leaves every arc-length FRACTION unchanged, so
//! `@ t` inverts in the piece's own frame and only the resulting point and
//! tangent go through the matrix. Under any other matrix (an uneven scale, a shear)
//! the fractions change, so [`exact_read`] puts the matrix INTO the pieces first:
//! every kind is closed under an affine map.

use crate::geo::Piece;
use crate::mat4::{DirLaw, Mat4, Vec3};
use crate::pathmath::neumaier_sum;
use crate::vecnorm::{dist3, vector_norm};

// --------------------------------------------------------------------------- //
//  Normative constants                                                        //
// --------------------------------------------------------------------------- //

/// Composite Gauss-Legendre panel count for a Cubic's arc length — spec
/// §3.7.1, measured 2026-08-02 over the 107 distinct cubic pieces the corpus
/// evaluates (worst relative error 3.5e-12 at K=24).
pub const CUBIC_PANELS: usize = 24;

/// The same rule for an `Arc` that is an ellipse, over its whole span. The worst relative
/// error of a full turn is below 1e-12 up to an aspect of 4, 2.4e-10 at 10 and 1.1e-7 at 30.
pub const ELLIPSE_PANELS: usize = 48;

/// An `Arc` is a circle when `u` and `v` are orthonormal to this tolerance. It is larger
/// than `SIMILARITY_REL`, so an arc under a similarity stays a circle.
pub const CIRCLE_REL: f64 = 1e-8;

/// Where a curve turns back, its speed is zero, and a Newton step from a residual that is only
/// rounding goes far away. So at a speed and a residual below these parts of the length, the
/// parameter is the answer.
pub const TURN_SPEED: f64 = 1e-6;
pub const TURN_REST: f64 = 1e-15;

/// Safeguarded-Newton steps for the arc-length inversion inside ONE piece.
pub const NEWTON_STEPS: usize = 8;

/// A matrix counts as a SIMILARITY when its three linear columns are equal in
/// norm and pairwise orthogonal to this RELATIVE tolerance — normative,
/// shared with the Python reference.
pub const SIMILARITY_REL: f64 = 1e-9;

/// The closed-path predicate, shared verbatim with `pathmath::sample_polyline`.
pub const CLOSED_EPS: f64 = 1e-9;

/// The 5-node Gauss-Legendre rule on `[-1, 1]`, as `(nodes, weights)` in a
/// FIXED order: `-outer, -inner, 0, +inner, +outer`.
///
/// Derived, not transcribed. Every value is a closed form over integer
/// literals and `sqrt`, and IEEE-754 `sqrt` is correctly rounded, so Python
/// and Rust compute bit-identical constants from the same expressions.
pub(crate) fn gl5() -> ([f64; 5], [f64; 5]) {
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

// --------------------------------------------------------------------------- //
//  Small vector helpers — the byte-pinned spellings                           //
// --------------------------------------------------------------------------- //

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `math.hypot(v0,v1,v2)` — CPython's correctly-rounded `vector_norm`.
fn norm3(v: Vec3) -> f64 {
    vector_norm(&mut [v[0], v[1], v[2]])
}

/// The tangent normalization `pathmath::sample_polyline`'s `unit` uses,
/// character for character: a COMPENSATED sum of the squares, then `sqrt`,
/// with a zero norm falling back to 1.0. NOT `norm3` — the two differ in the
/// last ULP and this spelling is the pinned one (spec §3.7.1).
fn unit(v: Vec3) -> Vec3 {
    let n = neumaier_sum(v.iter().map(|c| c * c)).sqrt();
    let n = if n == 0.0 { 1.0 } else { n };
    [v[0] / n, v[1] / n, v[2] / n]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// --------------------------------------------------------------------------- //
//  Point / derivative on ONE piece                                            //
// --------------------------------------------------------------------------- //

pub fn piece_start(pc: &Piece) -> Vec3 {
    piece_point(pc, 0.0)
}

pub fn piece_end(pc: &Piece) -> Vec3 {
    piece_point(pc, 1.0)
}

/// `p(t)` on one piece, `t ∈ [0, 1]`. INCLUDES the endpoint pinning: a Line,
/// QuadBez or Cubic returns its stored endpoint at `t = 0.0` / `1.0` rather
/// than the rounding of its own polynomial there, so a piece ends ON the
/// point it interpolates. `Arc` evaluates its formula at every `t`.
pub fn piece_point(pc: &Piece, t: f64) -> Vec3 {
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
pub fn piece_deriv(pc: &Piece, t: f64) -> Vec3 {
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

/// The direction of a piece where its speed is zero: there the curve turns back, and p″
/// points along the way that it leaves. At `t = 1` it is the way that it arrives.
/// Not a unit vector, and zero when p″ is.
fn turn_direction(pc: &Piece, t: f64) -> Vec3 {
    let w = match pc {
        // p″ = (a1 − a0)²·(c − p)
        Piece::Arc { center, .. } => sub(*center, piece_point(pc, t)),
        Piece::QuadBez { p0, p1, p2 } => std::array::from_fn(|k| p2[k] - 2.0 * p1[k] + p0[k]),
        Piece::Cubic { c2, c3, .. } => std::array::from_fn(|k| c2[k] + 3.0 * c3[k] * t),
        Piece::Line { .. } => [0.0; 3],
    };
    if t == 1.0 { w.map(|c| -c) } else { w }
}

// --------------------------------------------------------------------------- //
//  CANONICAL SAMPLING — the published consistency target                      //
// --------------------------------------------------------------------------- //
// A piece list denotes a curve, not a polyline. A backend that needs ONE agreed
// polyline — a wire reader posing a `travel` joint, a runtime port, a diff tool —
// samples it by the CANONICAL law of spec §3.7.1 ("Canonical sampling"), which
// this section implements. The Python twin is `curve.sample_pieces`.

/// One full turn — the predicate that separates a `circle`/disc rim
/// (`FULL_TURN_SEG`) from an `arc`/sector rim (`ARC_SEG`). Both mint a
/// [`Piece::Arc`], so the ANGULAR SPAN is what a reader keys on. The test is
/// EXACT equality against `2·π`, not a tolerance.
const TAU: f64 = std::f64::consts::TAU;
/// `circle`, `disc` rim — the closed-ring constant.
pub const FULL_TURN_SEG: usize = 48;
/// `arc`, `sector` rim — `pathmath::ARC_STEPS`'s twin.
pub const ARC_SEG: usize = 24;
/// `elbow`'s fillet.
pub const QUADBEZ_SEG: usize = 8;
/// One `catmull` span.
pub const CUBIC_SEG: usize = 10;

/// The canonical sample count of ONE piece — a pure function of the piece. The mesh of an export
/// at `low` or `high` has another one ([`crate::detail`]).
pub fn canonical_steps(pc: &Piece) -> usize {
    crate::detail::piece(pc, fixed_steps(pc))
}

fn fixed_steps(pc: &Piece) -> usize {
    match pc {
        Piece::Line { .. } => 1,
        Piece::Arc { a0, a1, .. } => {
            if (a1 - a0).abs() == TAU {
                FULL_TURN_SEG
            } else {
                ARC_SEG
            }
        }
        Piece::QuadBez { .. } => QUADBEZ_SEG,
        Piece::Cubic { .. } => CUBIC_SEG,
    }
}

/// The n+1 samples of ONE piece, at t = i/n for i in 0..=n.
///
/// The ARITHMETIC is normative, not just the values. [`Piece::Arc`] forms its
/// angle as `a0 + (a1 − a0) * i / n` — the multiply BEFORE the divide — which is
/// not bit-equal to `a0 + (a1 − a0) * (i/n)` in general. `Line`, `QuadBez` and
/// `Cubic` PIN their endpoints: at i = 0 and i = n they return the stored point,
/// never the rounding of their own polynomial there.
pub fn sample_piece(pc: &Piece, n: usize) -> Vec<Vec3> {
    let nf = n as f64;
    (0..=n)
        .map(|i| {
            let fi = i as f64;
            match pc {
                Piece::Line { a, b } => {
                    if i == 0 {
                        *a
                    } else if i == n {
                        *b
                    } else {
                        let t = fi / nf;
                        [
                            a[0] + (b[0] - a[0]) * t,
                            a[1] + (b[1] - a[1]) * t,
                            a[2] + (b[2] - a[2]) * t,
                        ]
                    }
                }
                Piece::Arc {
                    center,
                    radius,
                    a0,
                    a1,
                    u,
                    v,
                } => {
                    let th = a0 + (a1 - a0) * fi / nf;
                    let (co, si) = (libm::cos(th), libm::sin(th));
                    [
                        center[0] + (radius * co) * u[0] + (radius * si) * v[0],
                        center[1] + (radius * co) * u[1] + (radius * si) * v[1],
                        center[2] + (radius * co) * u[2] + (radius * si) * v[2],
                    ]
                }
                Piece::QuadBez { p0, p1, p2 } => {
                    if i == 0 {
                        *p0
                    } else if i == n {
                        *p2
                    } else {
                        let t = fi / nf;
                        std::array::from_fn(|k| {
                            (1.0 - t) * (1.0 - t) * p0[k]
                                + 2.0 * (1.0 - t) * t * p1[k]
                                + t * t * p2[k]
                        })
                    }
                }
                Piece::Cubic {
                    c0,
                    c1,
                    c2,
                    c3,
                    end,
                } => {
                    if i == 0 {
                        *c0
                    } else if i == n {
                        *end
                    } else {
                        let t = fi / nf;
                        let (t2, t3) = (t * t, t * t * t);
                        std::array::from_fn(|k| c0[k] + c1[k] * t + c2[k] * t2 + c3[k] * t3)
                    }
                }
            }
        })
        .collect()
}

/// The polyline a piece list denotes at the CANONICAL counts.
///
/// Each piece samples INCLUSIVELY at t = i/n, and every piece after the first
/// DROPS its first sample — the junction belongs to the piece that ends there.
pub fn sample_pieces(pieces: &[Piece]) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::new();
    for (j, pc) in pieces.iter().enumerate() {
        let s = sample_piece(pc, canonical_steps(pc));
        out.extend(if j == 0 { &s[..] } else { &s[1..] });
    }
    out
}

// --------------------------------------------------------------------------- //
//  Baking a transform INTO the pieces                                         //
// --------------------------------------------------------------------------- //

/// The piece list in the READ frame — the pieces with `mat` applied.
///
/// Every kind is closed under an affine map: a `Line`, `QuadBez` or `Cubic` is a
/// polynomial and rides on its coefficients. Under a SIMILARITY an `Arc` keeps its
/// orthonormal `(û, v̂)`, and the scale moves into `radius`. Under any other map it is an
/// ELLIPSE: `u` and `v` take the matrix and are then not orthonormal. The own parameter
/// `t` of a piece means the same point before and after. The direction transform is the
/// TRUE VECTOR law by hand (tip minus origin), matching `geo_path_pts`'s
/// point-by-point spelling, so a baked piece samples to the same bits.
pub fn transform_pieces(pieces: &[Piece], mat: &Mat4) -> Vec<Piece> {
    let even = similarity_scale(mat).is_some();
    let o = mat.xform_point([0.0, 0.0, 0.0]);
    let dir = |v: Vec3| -> Vec3 {
        let w = mat.xform_point(v);
        [w[0] - o[0], w[1] - o[1], w[2] - o[2]]
    };
    let mut out = Vec::with_capacity(pieces.len());
    for pc in pieces {
        out.push(match pc {
            Piece::Line { a, b } => Piece::Line {
                a: mat.xform_point(*a),
                b: mat.xform_point(*b),
            },
            Piece::QuadBez { p0, p1, p2 } => Piece::QuadBez {
                p0: mat.xform_point(*p0),
                p1: mat.xform_point(*p1),
                p2: mat.xform_point(*p2),
            },
            Piece::Cubic {
                c0,
                c1,
                c2,
                c3,
                end,
            } => Piece::Cubic {
                c0: mat.xform_point(*c0),
                c1: dir(*c1),
                c2: dir(*c2),
                c3: dir(*c3),
                end: mat.xform_point(*end),
            },
            Piece::Arc {
                center,
                radius,
                a0,
                a1,
                u,
                v,
            } => {
                let (du, dv) = (dir(*u), dir(*v));
                let su = if even { norm3(du) } else { 1.0 };
                Piece::Arc {
                    center: mat.xform_point(*center),
                    radius: radius * su,
                    a0: *a0,
                    a1: *a1,
                    u: [du[0] / su, du[1] / su, du[2] / su],
                    v: [dv[0] / su, dv[1] / su, dv[2] / su],
                }
            }
        });
    }
    out
}

/// The WORLD-frame piece list for a `(pieces, mat)` pair — what the wire
/// carries. `pts` is the value's world polyline. It is the curve of a value that has
/// no pieces, one `Line` per span.
pub fn baked_pieces(got: Option<(Vec<Piece>, Mat4)>, pts: &[Vec3]) -> Option<Vec<Piece>> {
    if let Some((pieces, mat)) = got.filter(|g| !g.0.is_empty()) {
        return Some(transform_pieces(&pieces, &mat));
    }
    if pts.len() < 2 {
        return None;
    }
    Some(crate::geo::line_pieces(pts))
}

// --------------------------------------------------------------------------- //
//  Arc length of ONE piece                                                    //
// --------------------------------------------------------------------------- //

/// The piece's whole arc length — DEFINED as `piece_partial_length(pc, 1.0)`
/// so the total and the partial can never disagree at the upper end.
pub fn piece_length(pc: &Piece) -> f64 {
    piece_partial_length(pc, 1.0)
}

/// Arc length from the piece's start to parameter `t ∈ [0, 1]`.
pub fn piece_partial_length(pc: &Piece, t: f64) -> f64 {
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

/// `∫₀ᵗ |p′|` for a power-basis cubic or an ellipse, by COMPOSITE Gauss-Legendre: 5 nodes
/// on each of `k` equal panels of `[0, t]`. The `5·k` terms are summed in PANEL-MAJOR,
/// node order by [`neumaier_sum`].
fn speed_integral(pc: &Piece, t: f64, k: usize) -> f64 {
    let (nodes, weights) = gl5();
    let half = t / (2.0 * k as f64);
    let mut terms: Vec<f64> = Vec::with_capacity(5 * k);
    for j in 0..k {
        let mid = t * (2 * j + 1) as f64 / (2.0 * k as f64);
        for i in 0..5 {
            let (xi, w) = (nodes[i], weights[i]);
            terms.push(half * w * norm3(piece_deriv(pc, mid + half * xi)));
        }
    }
    neumaier_sum(terms.into_iter())
}

// --------------------------------------------------------------------------- //
//  Arc-length inversion inside ONE piece                                      //
// --------------------------------------------------------------------------- //

/// The parameter `t` with `piece_partial_length(pc, t) == s`, for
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
pub fn piece_invert(pc: &Piece, s: f64, length: f64) -> f64 {
    if length <= 0.0 {
        return 0.0;
    }
    if matches!(pc, Piece::Line { .. } | Piece::Arc { .. }) && is_circle(pc) {
        return s / length;
    }
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    let mut t = s / length;
    for _ in 0..NEWTON_STEPS {
        let f = piece_partial_length(pc, t) - s;
        if f > 0.0 {
            hi = t;
        } else {
            lo = t;
        }
        let d = norm3(piece_deriv(pc, t));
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

// --------------------------------------------------------------------------- //
//  The carried transform                                                      //
// --------------------------------------------------------------------------- //

/// The uniform scale factor `s` of a similarity, or `None` when `mat` is not
/// one (non-uniform scale or shear).
///
/// A similarity is exactly the class under which arc length is well behaved:
/// every length scales by `s`, so every arc-length FRACTION is invariant and
/// `@ t` can invert in the piece's own frame. A reflection is a similarity —
/// `mirror` keeps an arc an arc. An uneven scale is not: it takes a circle to an
/// ellipse, whose speed is not constant.
///
/// `s` is `|M·x̂|`, the SAME spelling `Chart::transformed` already uses, so an
/// extent read here and an extent scaled there compose consistently.
pub fn similarity_scale(mat: &Mat4) -> Option<f64> {
    let m = &mat.m;
    let c0 = [m[0], m[4], m[8]];
    let c1 = [m[1], m[5], m[9]];
    let c2 = [m[2], m[6], m[10]];
    let (n0, n1, n2) = (norm3(c0), norm3(c1), norm3(c2));
    let smax = n0.max(n1).max(n2);
    if smax == 0.0 {
        return None;
    }
    let smin = n0.min(n1).min(n2);
    if smax - smin > SIMILARITY_REL * smax {
        return None;
    }
    let lim = SIMILARITY_REL * smax * smax;
    if dot(c0, c1).abs() > lim || dot(c0, c2).abs() > lim || dot(c1, c2).abs() > lim {
        return None;
    }
    Some(n0)
}

/// `(pieces, mat, s)` for a `(pieces, mat)` pair a consumer may read EXACTLY,
/// or `None` for a value with no pieces. Its consumer then reads the sampled polyline.
///
/// `s` is the similarity factor of `mat`: every length scales by it. Under any other
/// matrix the pieces take the matrix themselves, and `mat` is then the identity. The own
/// parameter of each piece stays the same, so a caller can use it with the pieces that it
/// passed.
pub fn exact_read(got: Option<(Vec<Piece>, Mat4)>) -> Option<(Vec<Piece>, Mat4, f64)> {
    let (pieces, mat) = got?;
    if pieces.is_empty() {
        return None;
    }
    Some(match similarity_scale(&mat) {
        Some(s) => (pieces, mat, s),
        None => (transform_pieces(&pieces, &mat), Mat4::IDENT, 1.0),
    })
}

// --------------------------------------------------------------------------- //
//  Whole-path reads                                                           //
// --------------------------------------------------------------------------- //

/// Per-piece arc length in the READ frame, for the `(pieces, _, s)` of [`exact_read`].
pub fn piece_lengths(pieces: &[Piece], s: f64) -> Vec<f64> {
    pieces.iter().map(|p| piece_length(p) * s).collect()
}

/// The exact arc length of a piece list under its carried transform, or
/// `None` if the read is refused. Summed in piece order by [`neumaier_sum`]
/// (`sum()` in Python).
pub fn path_length(got: Option<(Vec<Piece>, Mat4)>) -> Option<f64> {
    let (pieces, _, s) = exact_read(got)?;
    Some(neumaier_sum(piece_lengths(&pieces, s).into_iter()))
}

/// One path that a caller reads at many arc-length fractions: the exact curve, and the
/// lengths that each read needs.
pub struct PathRead {
    pieces: Vec<Piece>,
    mat: Mat4,
    s: f64,
    lens: Vec<f64>,
    total: f64,
    closed: bool,
}

impl PathRead {
    /// `None` when the read is refused ([`exact_read`]).
    pub fn of(got: Option<(Vec<Piece>, Mat4)>) -> Option<PathRead> {
        let (pieces, mat, s) = exact_read(got)?;
        let lens = piece_lengths(&pieces, s);
        let total: f64 = neumaier_sum(lens.iter().copied());
        // The closed test runs on the READ-FRAME (transformed) endpoints, not the
        // local ones: `CLOSED_EPS` is an ABSOLUTE distance and
        // `pathmath::sample_polyline` takes the same test on world points.
        // Reading it in the local frame would make a scaled-down path pick a
        // different branch (wrap vs clamp) than the sampled path it replaces.
        let closed = dist3(
            mat.xform_point(piece_start(&pieces[0])),
            mat.xform_point(piece_end(&pieces[pieces.len() - 1])),
        ) < CLOSED_EPS;
        Some(PathRead { pieces, mat, s, lens, total, closed })
    }

    /// The rail of a `travel` joint, whose pieces are in the frame of the joint.
    pub fn rail(pieces: Option<&[Piece]>) -> Option<PathRead> {
        PathRead::of(Some((pieces?.to_vec(), Mat4::IDENT)))
    }

    /// `(point, unit tangent)` at arc-length fraction `t`.
    pub fn at(&self, t: f64) -> (Vec3, Vec3) {
        let t = if self.closed { t.rem_euclid(1.0) } else { t.clamp(0.0, 1.0) };
        let target = t * self.total;
        let mut acc = 0.0;
        for (pc, &li) in self.pieces.iter().zip(&self.lens) {
            if acc + li >= target {
                // invert in the piece's OWN frame: a similarity leaves every
                // arc-length fraction unchanged, so only the target scales back.
                let u = piece_invert(pc, (target - acc) / self.s, li / self.s);
                return posed(pc, u, &self.mat);
            }
            acc += li;
        }
        posed(&self.pieces[self.pieces.len() - 1], 1.0, &self.mat)
    }
}

/// `(point, unit tangent)` at arc-length fraction `t` — the exact `@ t`, and the pose of
/// a `travel` joint (opsem §5).
///
/// Structurally the same walk as `pathmath::sample_polyline`, with pieces
/// where it had segments: a CLOSED path wraps `t`, an open one clamps; the
/// walk takes the FIRST piece whose accumulated length reaches the target.
/// Returns `None` when the read is refused (the caller falls back to the
/// polyline).
pub fn path_sample_at(got: Option<(Vec<Piece>, Mat4)>, t: f64) -> Option<(Vec3, Vec3)> {
    PathRead::of(got).map(|r| r.at(t))
}

/// A part of a piece that is shorter than this part of the whole path is no piece: a limit at a
/// corner is there only to the last bits.
const SLIVER_REL: f64 = 1e-12;

/// The part of one piece from `t0` to `t1`, as a piece with its own `[0, 1]`.
pub(crate) fn sub_piece(pc: &Piece, t0: f64, t1: f64) -> Piece {
    if t0 == 0.0 && t1 == 1.0 {
        return pc.clone();
    }
    let (p, q) = (piece_point(pc, t0), piece_point(pc, t1));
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
            let d = piece_deriv(pc, t0);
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

/// The pieces of `path @ lo..hi` in the READ frame, for `0 <= lo < hi <= 1`: the curve between
/// two arc-length fractions. `None` when the read is refused (`curve.py::sub_pieces`).
pub fn sub_pieces(got: Option<(Vec<Piece>, Mat4)>, lo: f64, hi: f64) -> Option<Vec<Piece>> {
    let rd = PathRead::of(got)?;
    let (a, b, least) = (lo * rd.total, hi * rd.total, SLIVER_REL * rd.total);
    let (mut out, mut acc) = (Vec::new(), 0.0);
    for (pc, &li) in rd.pieces.iter().zip(&rd.lens) {
        let end = acc + li;
        if b.min(end) - a.max(acc) > least {
            let at = |x: f64| piece_invert(pc, (x - acc) / rd.s, li / rd.s);
            let u0 = if a <= acc { 0.0 } else { at(a) };
            let u1 = if hi == 1.0 || b >= end { 1.0 } else { at(b) };
            out.push(sub_piece(pc, u0, u1));
        }
        acc = end;
    }
    Some(transform_pieces(&out, &rd.mat))
}

fn posed(pc: &Piece, u: f64, mat: &Mat4) -> (Vec3, Vec3) {
    let p = mat.xform_point(piece_point(pc, u));
    let mut d = mat.xform_dir(piece_deriv(pc, u), DirLaw::Vector);
    if d == [0.0, 0.0, 0.0] {
        d = mat.xform_dir(turn_direction(pc, u), DirLaw::Vector);
    }
    (p, if d == [0.0, 0.0, 0.0] { [0.0, 0.0, 1.0] } else { unit(d) })
}

/// `(start, end)` of a path-like value's exact curve — the two points a
/// chord read spans — or `None` if the read is refused.
pub fn path_chord(got: Option<(Vec<Piece>, Mat4)>) -> Option<(Vec3, Vec3)> {
    let (pieces, mat, _s) = exact_read(got)?;
    Some((
        mat.xform_point(piece_start(&pieces[0])),
        mat.xform_point(piece_end(&pieces[pieces.len() - 1])),
    ))
}

// --------------------------------------------------------------------------- //
//  Exact extremes of a LINEAR functional                                      //
// --------------------------------------------------------------------------- //

/// `(n_local, offset)` with `n·(mat·p) == n_local·p + offset` for every `p`.
///
/// A linear functional pulls back through an affine map by the TRANSPOSE of
/// the linear part — not by the covector law, which carries the extra
/// `1/det` factor and the inverse. Doing the pullback once lets every piece
/// kind read its extremes in its own frame, where the closed forms live.
pub fn pullback(mat: &Mat4, n: Vec3) -> (Vec3, f64) {
    let m = &mat.m;
    let n_local = [
        m[0] * n[0] + m[4] * n[1] + m[8] * n[2],
        m[1] * n[0] + m[5] * n[1] + m[9] * n[2],
        m[2] * n[0] + m[6] * n[1] + m[10] * n[2],
    ];
    let offset = n[0] * m[3] + n[1] * m[7] + n[2] * m[11];
    (n_local, offset)
}

/// `(min, max)` of the linear functional `f(p) = n·p + offset` over ONE
/// piece, with `n` already in the piece's OWN frame (see [`pullback`]) —
/// exactly.
///
/// Every extent this phase reads is of this form: a revolve meridian's
/// radius is `n = the profile half-plane's radial direction`, its height is
/// `n = ẑ`. The functional composed with the piece is a trigonometric
/// polynomial (`Arc`) or an ordinary polynomial of degree ≤ 3 (the rest), so
/// its stationary points are the roots of a closed form — no sampling, no
/// scan.
pub fn piece_linear_range(pc: &Piece, n: Vec3, offset: f64) -> (f64, f64) {
    let f = |t: f64| dot(n, piece_point(pc, t)) + offset;
    let mut cands = vec![0.0_f64, 1.0_f64];
    match pc {
        Piece::Arc { radius, a0, a1, u, v, .. } => {
            // f(θ) = n·c + radius·((n·u)·cos θ + (n·v)·sin θ) = C + R·cos(θ − φ)
            let cu = radius * dot(n, *u);
            let cv = radius * dot(n, *v);
            if !(cu == 0.0 && cv == 0.0) {
                let phi = libm::atan2(cv, cu);
                let span = a1 - a0;
                if span != 0.0 {
                    for kk in -2..=2 {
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
    let vals: Vec<f64> = cands.into_iter().map(f).collect();
    let lo = vals.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    (lo, hi)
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

/// `(min, max)` of `n·p` over a whole piece list under its carried transform,
/// or `None` if the read is refused.
pub fn path_linear_range(got: Option<(Vec<Piece>, Mat4)>, n: Vec3) -> Option<(f64, f64)> {
    let (pieces, mat, _s) = exact_read(got)?;
    let (n_local, offset) = pullback(&mat, n);
    let mut lo: Option<f64> = None;
    let mut hi: Option<f64> = None;
    for pc in &pieces {
        let (a, b) = piece_linear_range(pc, n_local, offset);
        lo = Some(lo.map_or(a, |l| l.min(a)));
        hi = Some(hi.map_or(b, |h| h.max(b)));
    }
    match (lo, hi) {
        (Some(l), Some(h)) => Some((l, h)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ident() -> Mat4 {
        Mat4::IDENT
    }

    /// THE CANONICAL COUNT LAW (spec §3.7.1, "Canonical sampling"). The count
    /// is a pure function of the piece, and an `Arc`'s turns on the ANGULAR
    /// SPAN — a full turn is a `circle`/disc rim at 48, anything else an
    /// `arc`/sector rim at 24. Both mint the same kind, so the span is the only
    /// thing a source-free reader can key on.
    #[test]
    fn canonical_counts_are_a_function_of_the_piece() {
        let arc = |a0: f64, a1: f64| Piece::Arc {
            center: [0.0, 0.0, 0.0],
            radius: 1.0,
            a0,
            a1,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let tau = std::f64::consts::TAU;
        assert_eq!(canonical_steps(&arc(0.0, tau)), 48);
        assert_eq!(canonical_steps(&arc(tau, 0.0)), 48, "a reversed full turn");
        assert_eq!(canonical_steps(&arc(0.0, tau / 2.0)), 24);
        assert_eq!(
            canonical_steps(&Piece::Line {
                a: [0.0, 0.0, 0.0],
                b: [1.0, 0.0, 0.0]
            }),
            1
        );
        assert_eq!(
            canonical_steps(&Piece::QuadBez {
                p0: [0.0; 3],
                p1: [1.0, 0.0, 0.0],
                p2: [1.0, 1.0, 0.0]
            }),
            8
        );
        assert_eq!(
            canonical_steps(&Piece::Cubic {
                c0: [0.0; 3],
                c1: [1.0, 0.0, 0.0],
                c2: [0.0; 3],
                c3: [0.0; 3],
                end: [1.0, 0.0, 0.0]
            }),
            10
        );
    }

    /// The junction rule: a piece samples n+1 points, and every piece after the
    /// first drops its first sample, so a two-Line chain gives 3 points and not
    /// 4. The shared junction belongs to the piece that ends there.
    #[test]
    fn canonical_sampling_drops_the_junction_once() {
        let chain = vec![
            Piece::Line {
                a: [0.0, 0.0, 0.0],
                b: [1.0, 0.0, 0.0],
            },
            Piece::Line {
                a: [1.0, 0.0, 0.0],
                b: [1.0, 1.0, 0.0],
            },
        ];
        let pts = sample_pieces(&chain);
        assert_eq!(pts.len(), 3);
        assert_eq!(pts[0], [0.0, 0.0, 0.0]);
        assert_eq!(pts[1], [1.0, 0.0, 0.0]);
        assert_eq!(pts[2], [1.0, 1.0, 0.0]);
    }

    /// Every kind is closed under an uneven scale (AF-306). An `Arc` is then an ellipse, and
    /// its length and its `@ t` are the ones of the ellipse.
    #[test]
    fn a_curve_under_an_uneven_scale_stays_exact() {
        let m = Mat4::scale([1.0, 2.0, 1.0]);
        let arc = Piece::Arc {
            center: [0.0, 0.0, 0.0],
            radius: 1.0,
            a0: 0.0,
            a1: std::f64::consts::TAU,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let turn = baked_pieces(Some((vec![arc.clone()], m.clone())), &[]).expect("pieces");
        let oval = Piece::Arc {
            center: [0.0; 3],
            radius: 1.0,
            a0: 0.0,
            a1: std::f64::consts::TAU,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 2.0, 0.0],
        };
        assert_eq!(turn, vec![oval]);
        // 8·E(3/4), the length of an ellipse with the half axes 1 and 2
        let read = PathRead::of(Some((vec![arc], m.clone()))).expect("a read");
        assert!((read.total - 9.688448220547675).abs() < 1e-11, "{}", read.total);
        for i in 0..16 {
            let (p, d) = read.at(f64::from(i) / 16.0);
            assert!((p[0] * p[0] + p[1] * p[1] / 4.0 - 1.0).abs() < 1e-12, "{p:?}");
            assert!((d[0] * p[0] + d[1] * p[1] / 4.0).abs() < 1e-12, "{d:?}");
        }
        assert!((read.at(0.25).0[1] - 2.0).abs() < 1e-12); // a quarter of the length
        let line = Piece::Line {
            a: [0.0, 0.0, 0.0],
            b: [1.0, 1.0, 0.0],
        };
        let baked = transform_pieces(std::slice::from_ref(&line), &m);
        assert_eq!(
            baked,
            vec![Piece::Line {
                a: [0.0, 0.0, 0.0],
                b: [1.0, 2.0, 0.0]
            }]
        );
    }

    /// A similarity bake commutes with the canonical sampler: baking then
    /// sampling gives the same BITS as sampling then transforming. That is the
    /// property the world-space wire rests on.
    #[test]
    fn a_similarity_bake_commutes_with_canonical_sampling() {
        let m = Mat4::rot('x', 0.7).matmul(&Mat4::scale([2.0, 2.0, 2.0]));
        let pieces = vec![Piece::Arc {
            center: [0.1, -0.2, 0.3],
            radius: 0.5,
            a0: 0.4,
            a1: 2.7,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        }];
        let baked = transform_pieces(&pieces, &m);
        let a: Vec<Vec3> = sample_pieces(&pieces)
            .into_iter()
            .map(|p| m.xform_point(p))
            .collect();
        let b = sample_pieces(&baked);
        assert_eq!(a.len(), b.len());
        for (p, q) in a.iter().zip(b.iter()) {
            for k in 0..3 {
                assert!(
                    (p[k] - q[k]).abs() <= 8.0 * f64::EPSILON * p[k].abs().max(1.0),
                    "bake/sample commute at {k}: {p:?} vs {q:?}"
                );
            }
        }
    }

    /// A full circle's length is EXACTLY `radius * (a1 - a0)`, and equals
    /// `2*pi*r` to under one ULP (spec §3.7.1, `Arc`'s constant-speed form).
    #[test]
    fn circle_length_exact() {
        let r = 3.0_f64;
        let a0 = 0.0_f64;
        let a1 = 2.0 * std::f64::consts::PI;
        let pc = Piece::Arc {
            center: [0.0, 0.0, 0.0],
            radius: r,
            a0,
            a1,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let l = piece_length(&pc);
        assert_eq!(l, r * (a1 - a0));
        let want = 2.0 * std::f64::consts::PI * r;
        assert!((l - want).abs() <= f64::EPSILON * want.abs() * 4.0);
    }

    /// `@ 0.25` on a circle is the exact quarter point with tangent
    /// `(-1, 0, 0)`.
    #[test]
    fn circle_quarter_point() {
        let r = 2.0_f64;
        let pc = Piece::Arc {
            center: [0.0, 0.0, 0.0],
            radius: r,
            a0: 0.0,
            a1: 2.0 * std::f64::consts::PI,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let got = path_sample_at(Some((vec![pc], ident())), 0.25).expect("exact read");
        let (p, tan) = got;
        assert!((p[0] - 0.0).abs() < 1e-12);
        assert!((p[1] - r).abs() < 1e-12);
        assert!((p[2] - 0.0).abs() < 1e-12);
        assert!((tan[0] - (-1.0)).abs() < 1e-12);
        assert!(tan[1].abs() < 1e-12);
        assert!(tan[2].abs() < 1e-12);
    }

    /// The QuadBez closed form on a right-angle fillet.
    #[test]
    fn quadbez_right_angle_fillet() {
        let pc = Piece::QuadBez {
            p0: [0.0, 0.0, 0.0],
            p1: [1.0, 0.0, 0.0],
            p2: [1.0, 1.0, 0.0],
        };
        let l = piece_length(&pc);
        // Reference value: the closed form evaluated by hand for A=(1,0,0),
        // B=(-1,1,0). Sanity bounds: strictly between the chord (√2) and the
        // control polygon (2.0).
        assert!(l > 2.0_f64.sqrt());
        assert!(l < 2.0);
    }

    /// Degenerate branch: `B == 0` — controls equally spaced on a line.
    #[test]
    fn quadbez_degenerate_b_zero() {
        let pc = Piece::QuadBez {
            p0: [0.0, 0.0, 0.0],
            p1: [1.0, 0.0, 0.0],
            p2: [2.0, 0.0, 0.0],
        };
        let l = piece_length(&pc);
        assert_eq!(l, 2.0);
    }

    /// Degenerate branch: collinear-monotone (`A x B == 0`, cusp outside
    /// `(0, 1)`).
    #[test]
    fn quadbez_degenerate_collinear_monotone() {
        let pc = Piece::QuadBez {
            p0: [0.0, 0.0, 0.0],
            p1: [1.0, 0.0, 0.0],
            p2: [3.0, 0.0, 0.0],
        };
        let l = piece_length(&pc);
        assert!((l - 3.0).abs() < 1e-12);
    }

    /// Degenerate branch: collinear WITH an interior cusp — the curve
    /// reverses direction inside `(0, 1)`, so the two halves ADD rather than
    /// cancel.
    #[test]
    fn quadbez_degenerate_collinear_cusp() {
        // A = p1-p0 = (1,0,0), B = p2-2p1+p0 = (-3,0,0): tau* = -b/a =
        // -dot(A,B)/dot(B,B) = 3/9 = 1/3, inside (0,1).
        let pc = Piece::QuadBez {
            p0: [0.0, 0.0, 0.0],
            p1: [1.0, 0.0, 0.0],
            p2: [-1.0, 0.0, 0.0],
        };
        let l = piece_length(&pc);
        // p(t) = (1-t)^2*0 + 2(1-t)t*1 + t^2*(-1) = 2t - 2t^2 - t^2 = 2t - 3t^2
        // p'(t) = 2 - 6t, zero at t=1/3 -> cusp inside (0,1): total length is
        // NOT |p(1)-p(0)| (which is 1) since the curve backtracks.
        assert!(l > 1.0);
    }

    /// The GL-5 nodes/weights are symmetric and the weights sum to 2 within
    /// 4 ULP.
    #[test]
    fn gl5_symmetric_and_normalized() {
        let (nodes, weights) = gl5();
        assert_eq!(nodes[0], -nodes[4]);
        assert_eq!(nodes[1], -nodes[3]);
        assert_eq!(nodes[2], 0.0);
        assert_eq!(weights[0], weights[4]);
        assert_eq!(weights[1], weights[3]);
        let sum: f64 = neumaier_sum(weights.iter().copied());
        assert!((sum - 2.0).abs() <= f64::EPSILON * 8.0);
    }

    /// `similarity_scale` accepts a rotation, a uniform scale, and a MIRROR
    /// (negative determinant), and rejects a non-uniform scale and a shear.
    #[test]
    fn similarity_scale_classification() {
        assert!(similarity_scale(&Mat4::rot('z', 0.7)).is_some());
        assert!(similarity_scale(&Mat4::scale_uniform(2.5)).is_some());
        // A mirror: negate one axis (det < 0), still orthonormal columns.
        let mirror = Mat4::scale([-1.0, 1.0, 1.0]);
        let s = similarity_scale(&mirror);
        assert!(s.is_some());
        assert!((s.unwrap() - 1.0).abs() < 1e-12);
        // Non-uniform scale: rejected.
        assert!(similarity_scale(&Mat4::scale([1.0, 2.0, 1.0])).is_none());
        // Shear: rejected.
        let shear = Mat4::of([
                1.0, 1.0, 0.0, 0.0, //
                0.0, 1.0, 0.0, 0.0, //
                0.0, 0.0, 1.0, 0.0, //
                0.0, 0.0, 0.0, 1.0,
            ]);
        assert!(similarity_scale(&shear).is_none());
    }
}
