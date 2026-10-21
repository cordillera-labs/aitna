//! The mate solver — a byte-exact port of the seat primitives in
//! `aitna/bpy/evaluator.py:997–1171`.
//!
//! An `attach` (and a `joint … by:` mount, which desugars to the identical mate,
//! D8) seats a part by solving ONE matrix: take the part's SOURCE frame (its
//! `by:` port, or its own default frame when there is no `by:`), take the
//! TARGET frame (`to:`, rolled by `roll:`/`flip`), and map one onto the other —
//! `frame_mat(tgt) · frame_inv(src)`.
//!
//! This module is the pure math. It takes values, not AST: the caller resolves
//! `by:`/`to:`/`at:` — evaluating the expressions, charting a Surface and
//! sampling `(u, v)` — and hands the results in as [`SourceHandle`] /
//! [`MateTarget`]. Relief stays here, where the reference has it, as the
//! `relieve` hook on [`attach_target_frame`] / [`attach_mat`] (see
//! [`no_relief`]). That split keeps the float-exactness surface small enough to
//! gate with unit tests minted from the reference, and keeps this module free
//! of the serde-gated tier.
//!
//! # Float-exactness contract
//!
//! Every value here lands on the IR wire inside an `Xf`, so bit-exactness with
//! the reference is the whole specification. Four traps, each verified against
//! the reference and each covered by a test below:
//!
//! * **[`norm3`] is compensated, [`dot3`] is not.** `_norm3` is
//!   `math.sqrt(sum(c * c for c in v)) or 1.0` and CPython's builtin `sum()` is
//!   Neumaier-compensated since 3.12, so the length MUST go through
//!   `pathmath::neumaier_sum` — a naive `x²+y²+z²` differs in the last
//!   ULP on ~19% of random 3-vectors. `_dot3`, ten lines below it, is an
//!   explicit `a[0]*b[0] + a[1]*b[1] + a[2]*b[2]` chain and must stay naive.
//!   Swapping either way diverges silently on every seat.
//! * **`or 1.0` is a Python truthiness guard**, not a comparison against an
//!   epsilon: a zero-length vector divides by `1.0` (so `norm3([0,0,0])` is
//!   `[0,0,0]`, and `-0.0` components survive as `-0.0`).
//! * **[`frame_inv`] is not a general inverse** — it is the transposed basis
//!   with translation `-dot3(axis, origin)`. At a zero origin that is `-0.0`,
//!   and the sign is observable: the `-0.0` launders back to `+0.0` through the
//!   subsequent matmul, so the product is NOT `frame_mat(tgt)` even when the
//!   source frame is the identity. (`eval.rs`'s `align` transform documents the
//!   same law from the other side.)
//! * **The final product goes through [`Mat4::matmul`]**, whose accumulation is
//!   Neumaier-compensated to match the reference's `Mat4.__matmul__`
//!   (`bpy/geo.py:137`, a builtin `sum()`). A naive `+=` loop disagrees on ~87%
//!   of frame-seat products, so this order matters and `Mat4::matmul` owns it —
//!   this module no longer keeps a private compensated twin.
//!
//! # Standing divergence in the rest of the crate
//!
//! Two existing helpers port compensated-`sum()` reference functions with a
//! naive accumulation, so they are one ULP off the reference on ~19% of inputs.
//! They are left alone deliberately — flipping either is a bit-level behaviour
//! change for callers this module does not own:
//!
//! * `eval.rs::fnorm3` and `compile.rs::norm3` — naive `x²+y²+z²`, feeding
//!   `eval.rs::make_frame_val{,_up}` / `frame_mat` / `frame_inv` and
//!   `compile.rs::make_frame`.
//!
//! (`mat4.rs::matmul` was the third; it is now compensated — see its note.)
//!
//! (`compile.rs::make_frame` also truncates the `up:`-parallel message after
//! "degenerate", dropping the reference's second sentence — see
//! [`ERR_UP_PARALLEL`].)
//!
//! # Errors
//!
//! Error strings are wire data — a failed `attach` lands verbatim in
//! `AssetIR.skips`, which `ir_equiv` compares. Every message here is
//! transcribed byte-for-byte from the reference, including the U+2014 em
//! dashes and the U+2026 ellipsis. The two messages the caller raises on this
//! module's behalf (it owns the `at:` evaluation and the chart) are exported as
//! [`ERR_AT_SHAPE`] and [`err_uncharted`] so they cannot drift apart.

use crate::curve;
use crate::geo::Piece;
use crate::mat4::Mat4;
use crate::pathmath::neumaier_sum;
use crate::vecnorm::hypot2;
use std::collections::{BTreeMap, BTreeSet};

/// A 3-vector.
pub type V3 = [f64; 3];

/// A FRAME value — `("frame", origin, normal, up, right)` in the reference: a
/// point of attachment plus an orthonormal basis. `normal` is the outward
/// direction (and the default joint axis); `up`/`right` carry the rest roll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub normal: V3,
    pub up: V3,
    pub right: V3,
}

/// A `by:` mount handle, already evaluated — the shapes `_coerce_source_frame`
/// (`evaluator.py:1069`) accepts, plus the catch-all it rejects.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceHandle {
    /// A `("frame", …)` anchor — the only form that triggers the MATE.
    Frame(Frame),
    /// An `("axis", pivot, dir)` anchor.
    Axis { origin: V3, dir: V3 },
    /// A bare point (a 3-tuple of numbers).
    Point(V3),
    /// A REGION port (`Anchor(Surface)`, wire 2.2): the seating face's centre
    /// frame plus the rectangle the seat inset maximises `g` over. `flat` is
    /// the face's own `Chart.flat` — a curved face has no rectangle in one
    /// tangent plane, so it mates but never insets (opsem §5, "Seat inset").
    Region {
        frame: Frame,
        w_u: f64,
        w_v: f64,
        flat: bool,
    },
    /// Anything else. Carries the reference's `type(src).__name__`, which the
    /// rejection message appends verbatim.
    Other(String),
}

/// The RAW chart sample the caller took for a Surface `to:` target — the
/// reference's `o, nrm, tu, tv = ch.sample(u, v)`, straight off the chart.
///
/// `origin` is deliberately NOT relief-corrected here: `_attach_target_frame`
/// applies `_relieved` itself (`evaluator.py:1109`), so this module does too,
/// through the `relieve` hook its entry points take.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceSample {
    pub origin: V3,
    pub normal: V3,
    pub t_u: V3,
    pub t_v: V3,
    /// The host's tier-1 analytic descriptor (`Chart.seat`), or `None` — the
    /// third condition of the seat inset.
    pub seat: Option<SeatHost>,
    /// The contact's chart `v`. A cone's radius varies along it.
    pub v: f64,
}

/// Bisection steps inside ONE isolated bracket of a SMOOTH tier-2 candidate
/// piece (opsem §5.4). A spec constant, not a tolerance: 64 halvings with no
/// early exit and no epsilon, so the root lands within `(hi − lo)·2⁻⁶⁴` of its
/// bracket. The derivative chain supplies the brackets, and their count is
/// bounded by the degree of the residual polynomial — not by a fixed split.
pub const SEAT_BISECT_STEPS: usize = 64;

/// The analytic host a chart lies on (seating plan §D.3 / §F.9). `sigma` is
/// `+1.0` where the host curves AWAY from the mounted face and `-1.0` for a
/// bore (`facing:inward`).
///
/// The first four are TIER 1 (opsem §5): `g` has a closed form.
/// [`SeatHost::Revolve`] is TIER 2 (opsem §5.4): it carries the profile's EXACT
/// meridian pieces — never `meridian_pts`' samples, so the seat cannot move
/// under a render-quality knob — plus the chart's `v` axis as an arc-length
/// FRACTION window `(v0, v1)` of the whole meridian.
#[derive(Clone, Debug, PartialEq)]
pub enum SeatHost {
    Plane,
    Cylinder {
        r: f64,
        sigma: f64,
    },
    Sphere {
        r: f64,
        sigma: f64,
    },
    Cone {
        r0: f64,
        dr: f64,
        h: f64,
        sigma: f64,
    },
    Revolve {
        pieces: Vec<Piece>,
        sigma: f64,
        v0: f64,
        v1: f64,
    },
}

impl SeatHost {
    /// The descriptor under a uniform scale `s` — the SAME factor
    /// `Chart::transformed` applies to `e_u`/`e_v`.
    pub fn scaled(self, s: f64) -> SeatHost {
        match self {
            SeatHost::Plane => SeatHost::Plane,
            SeatHost::Cylinder { r, sigma } => SeatHost::Cylinder { r: r * s, sigma },
            SeatHost::Sphere { r, sigma } => SeatHost::Sphere { r: r * s, sigma },
            SeatHost::Cone { r0, dr, h, sigma } => SeatHost::Cone {
                r0: r0 * s,
                dr: dr * s,
                h: h * s,
                sigma,
            },
            // every stored coefficient scales; `û`/`v̂` are unit and do not, and
            // an arc-length FRACTION is scale-invariant (opsem §5.4).
            SeatHost::Revolve {
                pieces,
                sigma,
                v0,
                v1,
            } => SeatHost::Revolve {
                pieces: pieces.iter().map(|p| piece_scaled(p, s)).collect(),
                sigma,
                v0,
                v1,
            },
        }
    }

    /// The descriptor re-parameterised onto a chart sub-window `v ∈ [v0, v1]`.
    /// A cone reads the contact's `v`, and a revolve re-windows by EXACT
    /// parameter (never by a sampled arc length, and never by splitting a
    /// piece). `g` is invariant under both maps, so a sub-window seats to the
    /// same depth as the full face.
    pub fn restricted_v(self, v0: f64, v1: f64) -> SeatHost {
        match self {
            SeatHost::Cone { r0, dr, h, sigma } => SeatHost::Cone {
                r0: r0 + dr * v0,
                dr: dr * (v1 - v0),
                h: h * (v1 - v0),
                sigma,
            },
            SeatHost::Revolve {
                pieces,
                sigma,
                v0: s0,
                v1: s1,
            } => SeatHost::Revolve {
                pieces,
                sigma,
                v0: s0 + (s1 - s0) * v0,
                v1: s0 + (s1 - s0) * v1,
            },
            other => other,
        }
    }
}

/// One meridian piece under a uniform scale `s` (`chart._piece_scaled`).
fn piece_scaled(pc: &Piece, s: f64) -> Piece {
    let m = |p: [f64; 3]| [p[0] * s, p[1] * s, p[2] * s];
    match *pc {
        Piece::Line { a, b } => Piece::Line { a: m(a), b: m(b) },
        Piece::Arc {
            center,
            radius,
            a0,
            a1,
            u,
            v,
        } => Piece::Arc {
            center: m(center),
            radius: radius * s,
            a0,
            a1,
            u,
            v,
        },
        Piece::QuadBez { p0, p1, p2 } => Piece::QuadBez {
            p0: m(p0),
            p1: m(p1),
            p2: m(p2),
        },
        Piece::Cubic {
            c0,
            c1,
            c2,
            c3,
            end,
        } => Piece::Cubic {
            c0: m(c0),
            c1: m(c1),
            c2: m(c2),
            c3: m(c3),
            end: m(end),
        },
    }
}

/// `chart.seat_g` — §D.1's `g` at ONE boundary point of the seating face, in
/// closed form. `(x, y)` is the point's offset from the contact in the host
/// chart's tangent basis `(t̂_u, t̂_v)`; `v` is the contact's chart v. `None` is
/// W2's overhang: the ray along `−n̂` does not meet the host. The test is the
/// sign of the discriminant, so it is exact and takes no epsilon.
///
/// The arithmetic order is NORMATIVE (opsem §5, "Seat inset") — it is the order
/// the reference evaluates, and re-associating any line diverges the wire.
pub fn seat_g(host: &SeatHost, v: f64, x: f64, y: f64) -> Option<f64> {
    match *host {
        // TIER 2 has no per-point closed form — `seat_inset` routes a revolve
        // host through `revolve_g`, which needs the shared contact and gate.
        SeatHost::Revolve { .. } => None,
        SeatHost::Plane => Some(0.0),
        SeatHost::Cylinder { r, sigma } => {
            let d = r * r - x * x;
            if d < 0.0 {
                return None;
            }
            Some(sigma * (r - d.sqrt()))
        }
        SeatHost::Sphere { r, sigma } => {
            let d = r * r - (x * x + y * y);
            if d < 0.0 {
                return None;
            }
            Some(sigma * (r - d.sqrt()))
        }
        SeatHost::Cone { r0, dr, h, sigma } => {
            if h == 0.0 {
                return None;
            }
            let l = (h * h + dr * dr).sqrt();
            let a_r = (r0 + dr * v) + y * dr / l;
            let a = (h * h - dr * dr) / (h * h);
            let b = a_r * l / h;
            if a == 0.0 {
                if b == 0.0 {
                    return None;
                }
                return Some(sigma * (x * x / (2.0 * b)));
            }
            let dd = b * b - a * (x * x);
            if dd < 0.0 {
                return None;
            }
            Some(sigma * ((b - dd.sqrt()) / a))
        }
    }
}

/// `chart.seat_inset` — §D.1's `inset = max(0, max over p ∈ ∂F of g(p))`,
/// evaluated at the four corners of the seating rectangle (`g` is convex on a
/// tier-1 host, so a rectangle's maximum sits on a corner). A corner whose ray
/// misses the host is dropped (W2); when every corner misses the inset is 0 and
/// the body seats origin-at-frame (§E). The `s_u`-outer / `s_v`-inner order and
/// the strict `>` are normative — they decide which of two equal values the
/// running maximum keeps.
#[allow(clippy::too_many_arguments)]
pub fn seat_inset(
    host: &SeatHost,
    v: f64,
    w_u: f64,
    w_v: f64,
    e_uu: f64,
    e_vu: f64,
    e_uv: f64,
    e_vv: f64,
) -> f64 {
    // A TIER-2 revolve host (opsem §5.4) solves the contact, the window and the
    // convex-monotone gate ONCE, then reads the same four corners through the
    // same loop — so tier 1 keeps its bytes and the corner rule is single-sourced.
    let ctx = match host {
        SeatHost::Revolve { .. } => match revolve_ctx(host, v, w_u + w_v) {
            Some(c) => Some(c),
            None => return 0.0,
        },
        _ => None,
    };
    let mut best: Option<f64> = None;
    for su in [-1.0f64, 1.0] {
        for sv in [-1.0f64, 1.0] {
            let x_f = su * w_u;
            let y_f = -(sv * w_v); // the mate negates the port's `up`
            let x = x_f * e_uu + y_f * e_vu;
            let y = x_f * e_uv + y_f * e_vv;
            let g = match &ctx {
                Some(c) => revolve_g(c, x, y),
                None => seat_g(host, v, x, y),
            };
            if let Some(g) = g {
                if best.is_none() || g > best.unwrap() {
                    best = Some(g);
                }
            }
        }
    }
    match best {
        Some(d) if d > 0.0 => d,
        Some(_) => 0.0,
        // W2 — every corner's ray missed the host. A LEGITIMATE zero (a `plane`
        // host, or a rectangle that sits flush) never reports; only a DECLINE
        // does.
        None => {
            crate::seat_declines::note(SEAT_W2);
            0.0
        }
    }
}

// ───────────────── tier 2 — a general `revolve` host (opsem §5.4) ─────────────
//
// The meridian is the profile's EXACT pieces, never the sampled polyline: a
// seat that bound to the polyline would move under a render-quality knob. The
// axial-plane gate (`chart::revolve_seat`) is what makes the piece list a
// meridian — inside the +x half of the xz plane the map to (r, z) is the
// identity on x, so every piece KIND survives it.

/// The per-seat tier-2 context: the contact, the ray, and the gated candidate
/// list — `None` when the seat declines to §E.
struct RevolveCtx<'a> {
    sigma: f64,
    i_c: usize,
    t_c: f64,
    r_c: f64,
    z_c: f64,
    t_r: f64,
    t_z: f64,
    d_x: f64,
    d_z: f64,
    /// `(piece index, piece, bracket lo, bracket hi)`.
    cands: Vec<(usize, &'a Piece, f64, f64)>,
}

/// `chart._revolve_ctx`. `w = w_u + w_v` bounds the corner's meridian offset for
/// EVERY roll of the seat, so the window it cuts cannot lose a corner's hit.
fn revolve_ctx(host: &SeatHost, v: f64, w: f64) -> Option<RevolveCtx<'_>> {
    let (pieces, sigma, v0, v1) = match host {
        SeatHost::Revolve {
            pieces,
            sigma,
            v0,
            v1,
        } => (pieces, *sigma, *v0, *v1),
        _ => return None,
    };
    let lens: Vec<f64> = pieces.iter().map(curve::piece_length).collect();
    let total = neumaier_sum(lens.iter().copied());
    if total.is_nan() || total <= 0.0 {
        crate::seat_declines::note(SEAT_WINDOW_EMPTY);
        return None;
    }
    let f = v0 + v * (v1 - v0);
    // `0.0 if f < 0.0 else (1.0 if f > 1.0 else f)` — `clamp` matches it on
    // every input, NaN included.
    let f = f.clamp(0.0, 1.0);
    let sc = f * total;
    // the contact walk — spec §3.7.1's `@ t` walk, with pieces
    let (mut i_c, mut t_c) = (pieces.len() - 1, 1.0);
    let mut acc = 0.0;
    for (i, li) in lens.iter().enumerate() {
        if acc + li >= sc {
            i_c = i;
            t_c = curve::piece_invert(&pieces[i], sc - acc, *li);
            break;
        }
        acc += li;
    }
    let p = curve::piece_point(&pieces[i_c], t_c);
    let d = curve::piece_deriv(&pieces[i_c], t_c);
    let t = norm3v([d[0], 0.0, d[2]]);
    let (t_r, t_z) = (t[0], t[2]);
    let d_x = -sigma * t_z;
    let d_z = sigma * t_r;
    let (s_lo, s_hi) = (sc - w, sc + w);
    let mut cands: Vec<(usize, &Piece, f64, f64)> = Vec::new();
    let mut base = 0.0;
    for (i, li) in lens.iter().enumerate() {
        if *li > 0.0 && base + li >= s_lo && base <= s_hi {
            let a = curve::piece_invert(&pieces[i], li.min((s_lo - base).max(0.0)), *li);
            let b = curve::piece_invert(&pieces[i], li.min((s_hi - base).max(0.0)), *li);
            if b > a {
                cands.push((i, &pieces[i], a, b));
            }
        }
        base += li;
    }
    if cands.is_empty() {
        crate::seat_declines::note(SEAT_WINDOW_EMPTY);
        return None;
    }
    if !revolve_gate(&cands) {
        crate::seat_declines::note(SEAT_GATE_FAILED);
        return None;
    }
    Some(RevolveCtx {
        sigma,
        i_c,
        t_c,
        r_c: p[0],
        z_c: p[2],
        t_r,
        t_z,
        d_x,
        d_z,
        cands,
    })
}

/// The chart's `_norm` spelling: naive `sqrt(dot)`, a zero norm falling to 1.0.
fn norm3v(a: V3) -> V3 {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    [a[0] / l, a[1] / l, a[2] / l]
}

/// `chart._revolve_gate` — the convex-monotone window test on exact derivatives.
fn revolve_gate(cands: &[(usize, &Piece, f64, f64)]) -> bool {
    let (mut rs, mut ts) = (0i32, 0i32);
    for (_i, pc, a, b) in cands {
        let (sr, st) = match (mono_sign(pc, *a, *b), turn_sign(pc, *a, *b)) {
            (Some(sr), Some(st)) => (sr, st),
            _ => return false,
        };
        if sr != 0 {
            if rs != 0 && rs != sr {
                return false;
            }
            rs = sr;
        }
        if st != 0 {
            if ts != 0 && ts != st {
                return false;
            }
            ts = st;
        }
    }
    for k in 0..cands.len().saturating_sub(1) {
        let (i1, p1, _a1, b1) = cands[k];
        let (i2, p2, a2, _b2) = cands[k + 1];
        if i2 != i1 + 1 || b1 != 1.0 || a2 != 0.0 {
            continue;
        }
        let d1 = curve::piece_deriv(p1, 1.0);
        let d2 = curve::piece_deriv(p2, 0.0);
        let cr = d1[0] * d2[2] - d1[2] * d2[0];
        let st = sign_of(cr);
        if st != 0 {
            if ts != 0 && ts != st {
                return false;
            }
            ts = st;
        }
    }
    true
}

fn sign_of(x: f64) -> i32 {
    if x > 0.0 {
        1
    } else if x < 0.0 {
        -1
    } else {
        0
    }
}

/// `chart._mono_sign` — the sign class of `r′(t)` over `[a, b]`.
fn mono_sign(pc: &Piece, a: f64, b: f64) -> Option<i32> {
    match *pc {
        Piece::Line { a: pa, b: pb } => Some(sign_of(pb[0] - pa[0])),
        Piece::Arc {
            radius,
            a0,
            a1,
            u,
            v,
            ..
        } => {
            // r′ ∝ radius·(a1 − a0)·(−sin θ·u_x + cos θ·v_x). Its zeros are π
            // apart, so a bracket shorter than π holds at most one — two ends of
            // one sign then prove no zero inside.
            let span = a1 - a0;
            if (span * (b - a)).abs() >= std::f64::consts::PI {
                return None;
            }
            let k = span * radius;
            let mut e = [0.0f64; 2];
            for (j, t) in [a, b].iter().enumerate() {
                let th = a0 + span * t;
                e[j] = -libm::sin(th) * u[0] + libm::cos(th) * v[0];
            }
            let s0 = sign_of(e[0] * k);
            let s1 = sign_of(e[1] * k);
            if s0 == 0 && s1 == 0 {
                return Some(0);
            }
            if s0 == s1 {
                Some(s0)
            } else {
                None
            }
        }
        Piece::QuadBez { p0, p1, p2 } => {
            let ax = p1[0] - p0[0];
            let bx = p2[0] - 2.0 * p1[0] + p0[0];
            poly_sign(&[2.0 * ax, 2.0 * bx], a, b)
        }
        Piece::Cubic { c1, c2, c3, .. } => poly_sign(&[c1[0], 2.0 * c2[0], 3.0 * c3[0]], a, b),
    }
}

/// `chart._turn_sign` — the sign class of `κ = r′·z″ − z′·r″` over `[a, b]`.
fn turn_sign(pc: &Piece, a: f64, b: f64) -> Option<i32> {
    match *pc {
        Piece::Line { .. } => Some(0),
        Piece::Arc { a0, a1, u, v, .. } => {
            let cr = u[0] * v[2] - u[2] * v[0];
            Some(sign_of((a1 - a0) * cr))
        }
        Piece::QuadBez { p0, p1, p2 } => {
            let ax = p1[0] - p0[0];
            let az = p1[2] - p0[2];
            let bx = p2[0] - 2.0 * p1[0] + p0[0];
            let bz = p2[2] - 2.0 * p1[2] + p0[2];
            Some(sign_of(4.0 * (ax * bz - az * bx)))
        }
        Piece::Cubic { c1, c2, c3, .. } => {
            let (a0, a1, a2) = (c1[0], 2.0 * c2[0], 3.0 * c3[0]);
            let (b0, b1, b2) = (c1[2], 2.0 * c2[2], 3.0 * c3[2]);
            poly_sign(
                &[
                    a0 * b1 - a1 * b0,
                    2.0 * (a0 * b2 - a2 * b0),
                    a1 * b2 - a2 * b1,
                ],
                a,
                b,
            )
        }
    }
}

fn binom(n: usize, k: usize) -> f64 {
    let mut c = 1.0f64;
    for i in 0..k {
        c = c * (n as f64 - i as f64) / (i as f64 + 1.0);
    }
    c
}

fn ipow(x: f64, m: usize) -> f64 {
    let mut r = 1.0f64;
    for _ in 0..m {
        r *= x;
    }
    r
}

/// `chart._poly_sign` — the BERNSTEIN convex-hull test for a power-basis
/// polynomial of degree ≤ 3 over `[a, b]` (opsem §5.4). Conservative: an
/// undecided sign declines to §E, never a wrong inset.
fn poly_sign(coeffs: &[f64], a: f64, b: f64) -> Option<i32> {
    let n = coeffs.len() - 1;
    let h = b - a;
    let mut d = vec![0.0f64; n + 1];
    for (j, cj) in coeffs.iter().enumerate() {
        for (k, dk) in d.iter_mut().enumerate().take(j + 1) {
            *dk += cj * binom(j, k) * ipow(a, j - k) * ipow(h, k);
        }
    }
    let mut bern = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let mut s = 0.0f64;
        for (i, di) in d.iter().enumerate().take(k + 1) {
            s += (binom(k, i) / binom(n, i)) * di;
        }
        bern.push(s);
    }
    if bern.iter().all(|c| *c >= 0.0) {
        return Some(if bern.iter().all(|c| *c == 0.0) { 0 } else { 1 });
    }
    if bern.iter().all(|c| *c <= 0.0) {
        return Some(-1);
    }
    None
}

/// `chart._quad_roots` — the cancellation-stable pair, in the fixed order
/// `q/a` then `c/q`.
fn quad_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    if a == 0.0 {
        return if b == 0.0 { vec![] } else { vec![-c / b] };
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return vec![];
    }
    let sq = disc.sqrt();
    let q = if b != 0.0 {
        -0.5 * (b + sq.copysign(b))
    } else {
        -0.5 * sq
    };
    if q == 0.0 {
        return vec![0.0];
    }
    vec![q / a, c / q]
}

/// `chart._revolve_g` — `g` at ONE boundary point of the seating face on a
/// tier-2 revolve host: the valid candidate with the SMALLEST ray parameter, or
/// `None` (W2's overhang) when no candidate is valid.
fn revolve_g(ctx: &RevolveCtx, x: f64, y: f64) -> Option<f64> {
    let px = ctx.r_c + y * ctx.t_r;
    let pz = ctx.z_c + y * ctx.t_z;
    let mut best: Option<f64> = None;
    let mut out: Vec<f64> = Vec::new();
    for (i, pc, a, b) in ctx.cands.iter() {
        out.clear();
        revolve_hits(ctx, *i, pc, *a, *b, x, y, px, pz, &mut out);
        for g in out.iter() {
            if best.is_none() || *g < best.unwrap() {
                best = Some(*g);
            }
        }
    }
    best
}

/// `chart._revolve_hits` — every hit the ray takes on ONE candidate piece.
#[allow(clippy::too_many_arguments)]
fn revolve_hits(
    ctx: &RevolveCtx,
    i: usize,
    pc: &Piece,
    a: f64,
    b: f64,
    x: f64,
    y: f64,
    px: f64,
    pz: f64,
    out: &mut Vec<f64>,
) {
    let (d_x, d_z) = (ctx.d_x, ctx.d_z);
    if let Piece::Line { a: pa, b: pb } = *pc {
        let (r0, z0) = (pa[0], pa[2]);
        let (dr, dz) = (pb[0] - pa[0], pb[2] - pa[2]);
        if i == ctx.i_c {
            // the contact lies on this piece, so §5's cone form applies with no
            // change — and a revolve of ONE Line seats bit-identically to the
            // tier-1 cone of the same geometry.
            let g = match seat_g(
                &SeatHost::Cone {
                    r0,
                    dr,
                    h: dz,
                    sigma: ctx.sigma,
                },
                ctx.t_c,
                x,
                y,
            ) {
                Some(g) => g,
                None => return,
            };
            let tt = if dz != 0.0 {
                (pz + g * d_z - z0) / dz
            } else if dr != 0.0 {
                (hypot2(px + g * d_x, x) - r0) / dr
            } else {
                return;
            };
            if a <= tt && tt <= b {
                out.push(g);
            }
            return;
        }
        if d_z != 0.0 {
            let q0 = (z0 - pz) / d_z;
            let q1 = dz / d_z;
            let w0 = px + d_x * q0;
            let w1 = d_x * q1;
            let a2 = dr * dr - w1 * w1;
            let a1 = 2.0 * (r0 * dr - w0 * w1);
            let a0 = r0 * r0 - w0 * w0 - x * x;
            for t in quad_roots(a2, a1, a0) {
                if a <= t && t <= b {
                    out.push(q0 + q1 * t);
                }
            }
            return;
        }
        if dz == 0.0 {
            // a horizontal Line revolves to a flat annulus, and the horizontal
            // ray lies IN it: a segment of hits has no first hit.
            return;
        }
        let t = (pz - z0) / dz;
        if a <= t && t <= b {
            arm_b(out, r0 + dr * t, x, px, d_x);
        }
        return;
    }
    // a SMOOTH piece — the fixed-count bisection, once per split sub-bracket
    for t in roots(pc, a, b, x, px, pz, d_x, d_z) {
        let p = curve::piece_point(pc, t);
        if d_z != 0.0 {
            out.push((p[2] - pz) / d_z);
        } else {
            arm_b(out, p[0], x, px, d_x);
        }
    }
}

/// Arm B's radius step: the ray is horizontal, so the meridian radius at the
/// root fixes the ray parameter. `|d_X|` is exactly 1, so `1/d_X = d_X`.
fn arm_b(out: &mut Vec<f64>, r: f64, x: f64, px: f64, d_x: f64) {
    let d = r * r - x * x;
    if d < 0.0 {
        return;
    }
    let u = d.sqrt();
    out.push(d_x * (u - px));
    out.push(d_x * (-u - px));
}

/// `chart._residual` — the arm's residual at piece parameter `t`.
#[allow(clippy::too_many_arguments)]
fn residual(pc: &Piece, t: f64, x: f64, px: f64, pz: f64, d_x: f64, d_z: f64) -> f64 {
    let p = curve::piece_point(pc, t);
    if d_z == 0.0 {
        return p[2] - pz;
    }
    let q = (p[2] - pz) / d_z;
    let w = px + d_x * q;
    p[0] * p[0] - (w * w + x * x)
}

// ---- power-basis polynomial helpers (low degree, float; opsem §5.4) --------

/// `chart._p_eval` — HORNER, from the highest stored coefficient.
fn p_eval(c: &[f64], t: f64) -> f64 {
    let mut r = 0.0f64;
    for a in c.iter().rev() {
        r = r * t + a;
    }
    r
}

/// `chart._p_mul` — `out[i+j] += a_i·b_j`, `i` ascending outer and `j`
/// ascending inner.
fn p_mul(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0f64; a.len() + b.len() - 1];
    for (i, ai) in a.iter().enumerate() {
        for (j, bj) in b.iter().enumerate() {
            out[i + j] += ai * bj;
        }
    }
    out
}

/// `chart._p_add`.
fn p_add(a: &[f64], b: &[f64]) -> Vec<f64> {
    let n = a.len().max(b.len());
    (0..n)
        .map(|i| a.get(i).copied().unwrap_or(0.0) + b.get(i).copied().unwrap_or(0.0))
        .collect()
}

/// `chart._p_scale`.
fn p_scale(a: &[f64], s: f64) -> Vec<f64> {
    a.iter().map(|ai| ai * s).collect()
}

/// `chart._p_deriv` — `c′_(i−1) = i·c_i`.
fn p_deriv(c: &[f64]) -> Vec<f64> {
    (1..c.len()).map(|i| i as f64 * c[i]).collect()
}

/// `chart._p_trim` — drop trailing coefficients that are EXACTLY `0.0`.
fn p_trim(c: &[f64]) -> Vec<f64> {
    let mut n = c.len();
    while n > 1 && c[n - 1] == 0.0 {
        n -= 1;
    }
    c[..n].to_vec()
}

/// `chart._bisect` — `SEAT_BISECT_STEPS` halvings of `f` over one isolated
/// bracket, with no early exit and no epsilon.
fn bisect(f: impl Fn(f64) -> f64, mut lo: f64, mut hi: f64, mut flo: f64) -> f64 {
    for _ in 0..SEAT_BISECT_STEPS {
        let mid = (lo + hi) * 0.5;
        let fm = f(mid);
        if (fm < 0.0) == (flo < 0.0) {
            lo = mid;
            flo = fm;
        } else {
            hi = mid;
        }
    }
    (lo + hi) * 0.5
}

/// `chart._bisect_value` — the value bisection (opsem §5.4). `c` — the
/// residual polynomial `P` — already isolated this bracket, so `P` decides the
/// TOPOLOGY; the returned parameter bisects the arm's own residual `f`, which
/// is what the tier-1 fixtures pin.
fn bisect_value(f: impl Fn(f64) -> f64, c: &[f64], lo: f64, hi: f64) -> f64 {
    let flo = f(lo);
    let fhi = f(hi);
    if flo == 0.0 {
        return lo;
    }
    if fhi == 0.0 {
        return hi;
    }
    if (flo < 0.0) == (fhi < 0.0) {
        let flo0 = p_eval(c, lo);
        let cv = c.to_vec();
        return bisect(move |t| p_eval(&cv, t), lo, hi, flo0);
    }
    bisect(f, lo, hi, flo)
}

/// `chart._poly_roots` — every sign-change root of the polynomial `c` over
/// `[lo, hi]`, ascending, by ISOLATION on the derivative chain (opsem §5.4).
///
/// `P` is strictly monotone between consecutive roots of `P′`, so one sign
/// test per breakpoint interval is COMPLETE — no count `K`, no epsilon, and a
/// cost bounded by the degree alone.
///
/// `f` — the raw residual, for the value bisection; `None` bisects `c` itself.
fn poly_roots(c: &[f64], lo: f64, hi: f64, f: Option<&dyn Fn(f64) -> f64>) -> Vec<f64> {
    let c = p_trim(c);
    let n = c.len() - 1;
    if n == 0 {
        return vec![];
    }
    if n == 1 {
        let t = -c[0] / c[1];
        return if lo <= t && t <= hi { vec![t] } else { vec![] };
    }
    let deriv = p_deriv(&c);
    let mut pts = vec![lo];
    pts.extend(
        poly_roots(&deriv, lo, hi, None)
            .into_iter()
            .filter(|t| lo < *t && *t < hi),
    );
    pts.push(hi);
    let fv: Vec<f64> = pts.iter().map(|t| p_eval(&c, *t)).collect();
    let mut out: Vec<f64> = Vec::new();
    for i in 0..pts.len() - 1 {
        let (t0, t1) = (pts[i], pts[i + 1]);
        let (f0, f1) = (fv[i], fv[i + 1]);
        if f0 == 0.0 {
            if out.last() != Some(&t0) {
                out.push(t0);
            }
            continue;
        }
        if f1 == 0.0 {
            continue;
        }
        if (f0 < 0.0) != (f1 < 0.0) {
            match f {
                None => {
                    let cv = c.clone();
                    out.push(bisect(move |t| p_eval(&cv, t), t0, t1, f0));
                }
                Some(f) => out.push(bisect_value(f, &c, t0, t1)),
            }
        }
    }
    if *fv.last().unwrap() == 0.0 && out.last() != Some(&hi) {
        out.push(hi);
    }
    out
}

/// `chart._piece_rows` — the `(r, z)` power-basis coefficient rows of a smooth
/// non-`Arc` piece. A `Cubic` gives its rows directly; a `QuadBez` converts.
fn piece_rows(pc: &Piece) -> (Vec<f64>, Vec<f64>) {
    match *pc {
        Piece::Cubic { c0, c1, c2, c3, .. } => (
            vec![c0[0], c1[0], c2[0], c3[0]],
            vec![c0[2], c1[2], c2[2], c3[2]],
        ),
        Piece::QuadBez { p0, p1, p2 } => (
            vec![p0[0], 2.0 * (p1[0] - p0[0]), p0[0] - 2.0 * p1[0] + p2[0]],
            vec![p0[2], 2.0 * (p1[2] - p0[2]), p0[2] - 2.0 * p1[2] + p2[2]],
        ),
        _ => unreachable!("not a polynomial piece"),
    }
}

/// `chart._residual_poly` — the residual polynomial `P` (opsem §5.4). Arm A
/// multiplies the residual by the positive constant `d_Z·d_Z`, which keeps
/// every sign; arm B takes the residual as it stands.
fn residual_poly(
    pr: &[f64],
    pz: &[f64],
    x: f64,
    px: f64,
    pz_: f64,
    d_x: f64,
    d_z: f64,
) -> Vec<f64> {
    if d_z == 0.0 {
        return p_add(pz, &[-pz_]);
    }
    let w = p_add(&p_scale(pz, d_x), &[d_z * px - d_x * pz_]);
    let r = p_add(
        &p_scale(&p_mul(pr, pr), d_z * d_z),
        &p_scale(&p_mul(&w, &w), -1.0),
    );
    p_add(&r, &[-(d_z * d_z) * (x * x)])
}

/// `chart._arc_poly` — the `Arc` residual under `u = tan(θ/2)`, times the
/// positive factor `(1 + u²)²` — a degree-4 row in `u` (degree 2 in arm B).
fn arc_poly(pc: &Piece, x: f64, px: f64, pz: f64, d_x: f64, d_z: f64) -> Vec<f64> {
    let (center, radius, u, v) = match *pc {
        Piece::Arc {
            center,
            radius,
            u,
            v,
            ..
        } => (center, radius, u, v),
        _ => unreachable!("not an Arc"),
    };
    let (a0, a1, a2) = (center[0], radius * u[0], radius * v[0]);
    let (c0, c1, c2) = (center[2], radius * u[2], radius * v[2]);
    if d_z == 0.0 {
        let k = c0 - pz;
        return vec![k + c1, 2.0 * c2, k - c1];
    }
    let b0 = d_z * px + d_x * (c0 - pz);
    let (b1, b2) = (d_x * c1, d_x * c2);
    let q0 = d_z * d_z * (a0 * a0 - x * x) - b0 * b0;
    let qc = 2.0 * (d_z * d_z * a0 * a1 - b0 * b1);
    let qs = 2.0 * (d_z * d_z * a0 * a2 - b0 * b2);
    let qcc = d_z * d_z * a1 * a1 - b1 * b1;
    let qcs = 2.0 * (d_z * d_z * a1 * a2 - b1 * b2);
    let qss = d_z * d_z * a2 * a2 - b2 * b2;
    let mut out = [0.0f64; 5];
    for (coef, basis) in [
        (q0, [1.0, 0.0, 2.0, 0.0, 1.0]),
        (qc, [1.0, 0.0, 0.0, 0.0, -1.0]),
        (qs, [0.0, 2.0, 0.0, 2.0, 0.0]),
        (qcc, [1.0, 0.0, -2.0, 0.0, 1.0]),
        (qcs, [0.0, 2.0, 0.0, -2.0, 0.0]),
        (qss, [0.0, 0.0, 4.0, 0.0, 0.0]),
    ] {
        for (i, bi) in basis.iter().enumerate() {
            out[i] += coef * bi;
        }
    }
    out.to_vec()
}

/// `chart._arc_roots` — `Arc` roots in `t` over `[a, b]`, isolated ONCE over
/// the row's CAUCHY root bound (opsem §5.4).
///
/// `u = tan(θ/2)` has a pole at every odd multiple of `π`, and the isolation
/// never brackets one: every real root of the trimmed row lies inside
/// `[−M, M]`, which no pole can inflate. The residual is `2π`-periodic in `θ`
/// and `θ = 2·atan(u)` covers one period, so each root maps onto EVERY whole
/// turn the window reaches. Do not split the window at the poles instead —
/// `f64::tan` at a pole is a large finite number, not `±∞`.
#[allow(clippy::too_many_arguments)]
fn arc_roots(pc: &Piece, a: f64, b: f64, x: f64, px: f64, pz: f64, d_x: f64, d_z: f64) -> Vec<f64> {
    let (a0, a1) = match *pc {
        Piece::Arc { a0, a1, .. } => (a0, a1),
        _ => unreachable!("not an Arc"),
    };
    let span = a1 - a0;
    let (th_a, th_b) = (a0 + span * a, a0 + span * b);
    let (lo_t, hi_t) = (th_a.min(th_b), th_a.max(th_b));
    let c = p_trim(&arc_poly(pc, x, px, pz, d_x, d_z));
    let n = c.len() - 1;
    if n == 0 {
        return vec![];
    }
    let m = 1.0 + c[..n].iter().map(|ci| ci.abs()).fold(0.0f64, f64::max) / c[n].abs();
    let raw = |u: f64| residual(pc, (2.0 * libm::atan(u) - a0) / span, x, px, pz, d_x, d_z);
    let raw_dyn: &dyn Fn(f64) -> f64 = &raw;
    let mut out: Vec<f64> = Vec::new();
    for u in poly_roots(&c, -m, m, Some(raw_dyn)) {
        let th0 = 2.0 * libm::atan(u);
        let mut k = ((lo_t - th0) / (2.0 * std::f64::consts::PI)).floor();
        loop {
            let th = th0 + 2.0 * std::f64::consts::PI * k;
            if th > hi_t {
                break;
            }
            if th >= lo_t {
                let t = (th - a0) / span;
                if a <= t && t <= b {
                    out.push(t);
                }
            }
            k += 1.0;
        }
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

/// `chart._roots` — every sign-change root of the residual over `[a, b]`
/// (opsem §5.4).
///
/// A positive multiple of the residual is a POLYNOMIAL — degree ≤ 6 for a
/// `Cubic`, ≤ 4 for a `QuadBez`, ≤ 4 in `u` for an `Arc` — so the derivative
/// chain isolates every root before any value bisection runs.
#[allow(clippy::too_many_arguments)]
fn roots(pc: &Piece, a: f64, b: f64, x: f64, px: f64, pz: f64, d_x: f64, d_z: f64) -> Vec<f64> {
    if matches!(pc, Piece::Arc { .. }) {
        return arc_roots(pc, a, b, x, px, pz, d_x, d_z);
    }
    let (pr, pz_row) = piece_rows(pc);
    let raw = |t: f64| residual(pc, t, x, px, pz, d_x, d_z);
    let raw_dyn: &dyn Fn(f64) -> f64 = &raw;
    let p = residual_poly(&pr, &pz_row, x, px, pz, d_x, d_z);
    poly_roots(&p, a, b, Some(raw_dyn))
}

/// A `to:` target, already evaluated — the branches of `_attach_target_frame`
/// (`evaluator.py:1085`).
///
/// Note which spelling lands where. `to:(<surface>) at:(u,v)` is the only form
/// that reaches [`MateTarget::Surface`] — it is the sole arm that reads `at:`.
/// The far more common `to:(<surface> @ (u,v))` never gets here as a Surface at
/// all: `_ev_At` → `_surface_at` (`evaluator.py:491-514`) charts, samples,
/// relieves and swaps the tangents on its own and yields a Frame, so it arrives
/// as [`MateTarget::Frame`] with `at:` never consulted. The reference writes
/// that sequence out twice; both copies must relieve.
#[derive(Clone, Debug, PartialEq)]
pub enum MateTarget {
    /// A Frame value, used directly.
    Frame(Frame),
    /// A bare `("axis", pivot, dir)`: Axis×Axis co-aligns the LINE with
    /// coincident origins (D8 — a shared line has no face to press).
    Axis { origin: V3, dir: V3 },
    /// A Surface reached via the `at:(u,v)` spelling. `None` = the statement
    /// carried no `at:` slot, which the reference rejects; `Some` = the caller
    /// charted it and sampled `(u,v)`, RAW (see [`SurfaceSample`]).
    Surface(Option<SurfaceSample>),
    /// Anything else — the reference's final `else: raise`.
    Other,
}

/// The `_relieved` no-op (`evaluator.py:437`, `if not fps: return o`) — the
/// behaviour in a footprint-free environment.
///
/// Pass this only where the reference provably has no footprints. An `attach`
/// running in the assembly pass, AFTER the relief loop, does have them: pass
/// `|o, n| relief::relieved(&fps, o, n)` there, or a seat onto an embossed or
/// engraved face lands on the un-relieved surface and floats or buries itself
/// by the relief height.
pub fn no_relief(o: V3, _n: V3) -> V3 {
    o
}

// ─────────────────────────── error strings ───────────────────────────

/// `evaluator.py:1015` — an `up:` parallel to `normal:`.
pub const ERR_UP_PARALLEL: &str =
    "frame `up:` is parallel to `normal:` — the in-plane basis is degenerate. \
     Pick an `up` transverse to the normal (it sets the port's rest roll)";

/// `evaluator.py:1080` — the prefix of the `by:` rejection; the reference
/// appends `type(src).__name__`.
pub const ERR_BY_SORT: &str =
    "attach `by:` must evaluate to a Frame (or an anchor: a frame, an `axis`, \
     or a point). Got ";

/// `evaluator.py:1104` — a Surface `to:` with no `at:` slot.
pub const ERR_SURFACE_NEEDS_AT: &str = "attach to:Surface needs `at:(u,v)`";

/// `evaluator.py:1107` — the caller's `at:` did not evaluate to a 2-tuple.
/// Raised by the caller (it owns the evaluation), kept here so it cannot drift.
pub const ERR_AT_SHAPE: &str = "attach at: expects a `(u,v)` pair";

/// `evaluator.py:1116` — a `to:` that is neither a Frame, an Axis nor a Surface.
pub const ERR_TO_SORT: &str = "attach `to:` must evaluate to a Frame or Surface";

// ── the seat DECLINE sentences (`B-SEAT-APPROX`, DECISIONS "§F.1 closed") ──
//
// Each names one cause the depth law declines for, in the reference's own
// words (`chart.py::seat_inset` / `evaluator.py::_seat_inset`). The geometry
// review grades the PART a decline names, never this text.

/// The `by:` port names a face that is not flat.
pub const SEAT_FACE_NOT_FLAT: &str = "the port face is not flat";
/// The host kind carries no analytic inset. The reference can name the kind
/// (`Chart.seat_reason`); this port carries no per-host reason, so it always
/// gives the general sentence — a message difference, never a verdict one.
pub const SEAT_HOST_NOT_ANALYTIC: &str = "the host kind has no analytic inset yet";
/// The tier-2 meridian window under the seating face is empty.
pub const SEAT_WINDOW_EMPTY: &str = "the seat window is empty";
/// The tier-2 window holds a kink or an inflection, so `g` is not convex on it.
pub const SEAT_GATE_FAILED: &str =
    "the seat window fails the convex-monotone gate — a kink or inflection sits \
     under the seating face";
/// W2 — every corner of the seating face overhangs the host.
pub const SEAT_W2: &str = "every corner of the seating face overhangs the host (W2)";

/// `evaluator.py:1111` — an un-chartable Surface target. Raised by the caller
/// (it owns the chart), kept here so the wording cannot drift.
pub fn err_uncharted(reason: &str) -> String {
    format!("E-CAP: surface is not charted — {reason}")
}

// ─────────────────────────── vector primitives ───────────────────────────

/// `_norm3` (`evaluator.py:997`) — `math.sqrt(sum(c * c for c in v)) or 1.0`.
///
/// The sum is a builtin `sum()`, hence COMPENSATED (`pathmath::neumaier_sum`); the
/// `or 1.0` is Python truthiness, so a zero length divides by `1.0` rather
/// than producing NaN, and signed zeros pass straight through.
pub fn norm3(v: V3) -> V3 {
    let l = neumaier_sum(v.iter().map(|c| c * c)).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    [v[0] / l, v[1] / l, v[2] / l]
}

/// `_cross3` (`evaluator.py:1001`).
pub fn cross3(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `_dot3` (`evaluator.py:1008`) — an explicit three-term chain, deliberately
/// NAIVE. It sits ten lines below [`norm3`], which is compensated; the pair is
/// the single most error-prone transcription in the whole seat path.
pub fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `_make_frame` (`evaluator.py:1011`) — an orthonormal basis at `origin`
/// facing `normal`.
///
/// With no `up`, the transverse reference is picked by a **strict**
/// `abs(n[2]) < 0.9`: below the boundary use `+Z`, at or above it use `+X`. The
/// comparison is on the NORMALIZED normal and the strictness is observable — a
/// normal that lands on exactly `0.9` takes the `+X` branch and yields a
/// different (still valid) rest roll.
///
/// An explicit `up` parallel to the normal is rejected: the cross product is
/// zero, so the in-plane basis would silently collapse. The degeneracy test is
/// an L1 norm against a strict `< 1e-9`, and it only runs when `up` was given.
pub fn make_frame(origin: V3, normal: V3, up: Option<V3>) -> Result<Frame, String> {
    let n = norm3(normal);
    let reference = up.unwrap_or(if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    });
    let c = cross3(reference, n);
    if up.is_some() && c[0].abs() + c[1].abs() + c[2].abs() < 1e-9 {
        return Err(ERR_UP_PARALLEL.into());
    }
    let right = norm3(c);
    let u = cross3(n, right); // completes the right-handed basis
    Ok(Frame {
        origin,
        normal: n,
        up: u,
        right,
    })
}

/// `_frame_mat` (`evaluator.py:1026`) — the basis as COLUMNS
/// (col0 = right, col1 = up, col2 = normal), translation = origin. Each axis is
/// re-normalized on the way in, so this is not a pure repack.
pub fn frame_mat(f: &Frame) -> Mat4 {
    let (x, y, z) = (norm3(f.right), norm3(f.up), norm3(f.normal));
    Mat4 {
        m: [
            x[0],
            y[0],
            z[0],
            f.origin[0], //
            x[1],
            y[1],
            z[1],
            f.origin[1], //
            x[2],
            y[2],
            z[2],
            f.origin[2], //
            0.0,
            0.0,
            0.0,
            1.0,
        ],
    }
}

/// `_frame_inv` (`evaluator.py:1039`) — the basis TRANSPOSED with translation
/// `-dot3(axis, origin)`.
///
/// This is the inverse of an orthonormal basis written out longhand, NOT a
/// general matrix inverse. At a zero origin the translation column is `-0.0`,
/// three times over — a signed zero the reference emits and the following
/// matmul launders, so it must not be normalized away.
///
/// It IS, measurably, bit-identical to `frame_mat(f).ortho_inverse()`: both
/// normalize the same three axes and both accumulate the translation as
/// `-((a + b) + c)` in the same order (checked over 100 000 random and rolled
/// frames, zero disagreements). That equivalence is a coincidence of the
/// reference's own redundancy, not a licence to substitute one for the other —
/// `ortho_inverse` reads its rotation back out of an already-rounded `Mat4`, so
/// the equivalence would break the moment either side stopped re-normalizing.
/// Transcribed longhand, as the reference writes it.
pub fn frame_inv(f: &Frame) -> Mat4 {
    let (x, y, z) = (norm3(f.right), norm3(f.up), norm3(f.normal));
    Mat4 {
        m: [
            x[0],
            x[1],
            x[2],
            -dot3(x, f.origin), //
            y[0],
            y[1],
            y[2],
            -dot3(y, f.origin), //
            z[0],
            z[1],
            z[2],
            -dot3(z, f.origin), //
            0.0,
            0.0,
            0.0,
            1.0,
        ],
    }
}

/// `_roll_frame` (`evaluator.py:1051`) — spin `up`/`right` about the frame's
/// own normal by `angle`, leaving `origin`/`normal` alone.
///
/// `abs(angle) < 1e-12` returns the frame **unchanged**. That early-out is not
/// an optimization: an `axis_angle` round-trip at a tiny angle still perturbs
/// the last ULP of `up`/`right`, and the perturbation reaches the wire. The
/// boundary is strict, so exactly `1e-12` DOES rotate.
///
/// The rotated axes are taken as tip-minus-origin differences through
/// `xform_point` rather than as directions. That subtraction is provably inert
/// here — `Mat4::axis_angle` always writes `+0.0` into its translation column,
/// so `zero` is `(+0.0, +0.0, +0.0)` and `x - (+0.0) == x` for every `x`
/// including `-0.0`. It is transcribed anyway because it is what the reference
/// writes, and because the inertness depends on `axis_angle`'s translation
/// staying exactly `+0.0`. (Verified: 50 000 random axis/angle pairs, zero
/// non-`+0.0` translations. The gate cannot catch its removal, by construction
/// — see `roll_frame_tip_minus_origin_is_inert`, which pins the premise
/// instead.)
pub fn roll_frame(f: &Frame, angle: f64) -> Frame {
    if angle.abs() < 1e-12 {
        return *f;
    }
    let rot = Mat4::axis_angle(f.normal, angle);
    let zero = rot.xform_point([0.0, 0.0, 0.0]);
    let dir = |v: V3| {
        let tip = rot.xform_point(v);
        [tip[0] - zero[0], tip[1] - zero[1], tip[2] - zero[2]]
    };
    Frame {
        origin: f.origin,
        normal: f.normal,
        up: dir(f.up),
        right: dir(f.right),
    }
}

/// `_mate_frame` (`evaluator.py:1119`) — `mat(S) · diag(1, −1, −1)`: negate
/// `up` and `normal`, keep `right`.
///
/// A π rotation about `right`, so the determinant stays +1. It anti-aligns the
/// two outward normals (the faces press together) while co-aligning
/// `right`/t_u, which is what makes exactly-opposed cardinal chart faces seat
/// by pure translation. Negating only the normal would be det −1 — a reflection
/// that mirrors the part and flips every pseudovector joint axis through it.
pub fn mate_frame(f: &Frame) -> Frame {
    Frame {
        origin: f.origin,
        normal: [-f.normal[0], -f.normal[1], -f.normal[2]],
        up: [-f.up[0], -f.up[1], -f.up[2]],
        right: f.right,
    }
}

/// `_attach_source_frame` (`evaluator.py:1064`) — an absent `by:` is the part's
/// own default frame: at the origin, facing `+Z`, with `up` pinned to `+Y`.
///
/// The explicit `up:(0,1,0)` matters — it bypasses `_make_frame`'s own
/// reference pick, which for `n = (0,0,1)` would take the `+X` branch (`abs(1.0)
/// < 0.9` is false) and hand back a basis rotated 90° in-plane.
pub fn attach_source_frame(raw: Option<&SourceHandle>) -> Result<Frame, String> {
    match raw {
        None => make_frame([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some([0.0, 1.0, 0.0])),
        Some(src) => coerce_source_frame(src),
    }
}

/// `_coerce_source_frame` (`evaluator.py:1068`) — a `by:` source must be a
/// Frame; coerce the mount-handle shapes an anchor can carry. A frame is used
/// directly; an `("axis", pivot, dir)` becomes a frame at the pivot with the
/// axis as its normal; a bare point becomes a frame at that point facing `+Z`
/// (a pure-translation seat).
pub fn coerce_source_frame(src: &SourceHandle) -> Result<Frame, String> {
    match src {
        SourceHandle::Frame(f) => Ok(*f),
        SourceHandle::Axis { origin, dir } => make_frame(*origin, *dir, None),
        SourceHandle::Point(p) => make_frame(*p, [0.0, 0.0, 1.0], Some([0.0, 1.0, 0.0])),
        SourceHandle::Region { frame, .. } => Ok(*frame),
        SourceHandle::Other(ty) => Err(format!("{ERR_BY_SORT}{ty}")),
    }
}

/// `_attach_target_frame` (`evaluator.py:1085`) — the `to:` frame, rolled.
///
/// A Surface sample becomes `("frame", _relieved(o, nrm), nrm, tv, tu)`: the
/// origin is lifted onto the RELIEVED surface first (that is the `relieve`
/// hook — see [`no_relief`]), then `up` takes the **v** tangent and `right` the
/// **u** tangent. The sample's own `(t_u, t_v)` order is swapped on the way in,
/// matching `_surface_at`.
///
/// `roll:` is applied after, and `flip` ADDS π to it (not a separate negation),
/// so a `roll:` and a `flip` on the same statement compose into one rotation.
pub fn attach_target_frame(
    tgt: &MateTarget,
    roll: Option<f64>,
    flip: bool,
    relieve: impl Fn(V3, V3) -> V3,
) -> Result<Frame, String> {
    let frame = match tgt {
        MateTarget::Frame(f) => *f,
        MateTarget::Axis { origin, dir } => make_frame(*origin, *dir, None)?,
        MateTarget::Surface(None) => return Err(ERR_SURFACE_NEEDS_AT.into()),
        MateTarget::Surface(Some(s)) => Frame {
            origin: relieve(s.origin, s.normal),
            normal: s.normal,
            up: s.t_v,
            right: s.t_u,
        },
        MateTarget::Other => return Err(ERR_TO_SORT.into()),
    };
    let mut roll = roll.unwrap_or(0.0);
    if flip {
        roll += std::f64::consts::PI;
    }
    Ok(roll_frame(&frame, roll))
}

/// `_subject_port` (`evaluator.py:1133`) — a bare `by:<port>` resolves ONLY in
/// the SUBJECT's own port record, never the host scope (D9.1: a subject without
/// the port must not silently capture a host anchor of the same name).
///
/// Pass an empty map for a subject that is not a group, or has no rig — the
/// reference's `anchors = {}` default. The missing-port message lists the
/// subject's actual ports with the per-copy stamp prefix (`0__hip`) stripped
/// and duplicates folded, sorted.
pub fn subject_port<'a, T>(anchors: &'a BTreeMap<String, T>, port: &str) -> Result<&'a T, String> {
    if let Some(v) = anchors.get(port) {
        return Ok(v);
    }
    let names: BTreeSet<&str> = anchors
        .keys()
        .map(|k| k.split_once("__").map_or(k.as_str(), |(_, rest)| rest))
        .collect();
    let avail = if names.is_empty() {
        "(none declared)".to_string()
    } else {
        names.into_iter().collect::<Vec<_>>().join(", ")
    };
    Err(format!(
        "attach `by:{port}`: the subject has no port '{port}' — its ports: \
         {avail}. Bare `by:` reads the SUBJECT's ports only; declare \
         `anchor {port} = …` in its shape, or use an inline selector \
         (`by:(planar on <part> … @ center)`)"
    ))
}

/// `_attach_mat` (`evaluator.py:1151`) — **the solver**. Returns the world
/// transform that seats the subject: `frame_mat(tgt) · frame_inv(src)`.
///
/// `raw` is the `by:` handle the caller already resolved — `source_override` if
/// the statement had one, else the subject's own port for a bare `by:<Name>`
/// ([`subject_port`]), else the evaluated `by:` expression, else `None`.
///
/// The MATE is gated on the **RAW tag**, not on the coerced frame: only an
/// *explicit* `by:<Frame>` is a mate (glue two outward-authored faces
/// together). An axis or point handle coerces to a frame above but keeps the
/// plain co-align seat — a shared line has no face to press — and no `by:` at
/// all keeps the orient-and-drop. Testing the coerced value instead would mate
/// every handle and mirror three quarters of the corpus.
///
/// The product is not simplifiable. `frame_inv(src)` of an identity-basis frame
/// at the origin is the identity *except* for a `-0.0` translation column, so
/// even the trivial case is not `frame_mat(tgt)`: the matmul launders those
/// `-0.0`s into `+0.0` and the sign is byte-observable in the goldens.
pub fn attach_mat(
    raw: Option<&SourceHandle>,
    tgt: &MateTarget,
    roll: Option<f64>,
    flip: bool,
    relieve: impl Fn(V3, V3) -> V3,
) -> Result<Mat4, String> {
    let mut src = attach_source_frame(raw)?;
    if matches!(
        raw,
        Some(SourceHandle::Frame(_)) | Some(SourceHandle::Region { .. })
    ) {
        // A REGION port names a FACE, so it presses like an explicit Frame.
        src = mate_frame(&src);
    }
    let host = match tgt {
        MateTarget::Surface(Some(s)) => Some(s.clone()),
        _ => None,
    };
    let tgt = attach_target_frame(tgt, roll, flip, relieve)?;
    let m = frame_mat(&tgt).matmul(&frame_inv(&src));
    Ok(seat_push(
        m,
        tgt.normal,
        seat_depth(raw, host.as_ref(), &tgt),
    ))
}

/// §D.1's inset for one seat, or 0 where any of the three conditions fails: the
/// `by:` port names no FLAT face, the consumer names no host, or the host is
/// not tier 1. The host sample carries its own unrolled `(t̂_u, t̂_v)`; `tgt`
/// carries `roll:`/`flip`.
fn seat_depth(raw: Option<&SourceHandle>, host: Option<&SurfaceSample>, tgt: &Frame) -> f64 {
    // The ORDER is the reference's (`_seat_inset`), and it is observable through
    // the decline channel: a seat with NO face port and NO host chart never asked
    // the depth law for depth, so it declines SILENTLY. Only a seat that named a
    // face on a charted host reports why it got none.
    let (w_u, w_v, flat) = match raw {
        Some(SourceHandle::Region { w_u, w_v, flat, .. }) => (*w_u, *w_v, *flat),
        _ => return 0.0,
    };
    let s = match host {
        Some(s) => s,
        None => return 0.0,
    };
    if !flat {
        crate::seat_declines::note(SEAT_FACE_NOT_FLAT);
        return 0.0;
    }
    let seat = match &s.seat {
        Some(h) => h,
        None => {
            crate::seat_declines::note(SEAT_HOST_NOT_ANALYTIC);
            return 0.0;
        }
    };
    seat_inset(
        seat,
        s.v,
        w_u,
        w_v,
        dot3(tgt.right, s.t_u),
        dot3(tgt.up, s.t_u),
        dot3(tgt.right, s.t_v),
        dot3(tgt.up, s.t_v),
    )
}

/// Push a seat INTO its host by `d` along `−n̂`. A zero inset returns the mate
/// matrix untouched, so every seat the law declines to deepen keeps its pre-§D
/// bytes.
pub fn seat_push(mat: Mat4, normal: V3, d: f64) -> Mat4 {
    if d == 0.0 {
        return mat;
    }
    Mat4::translate([-d * normal[0], -d * normal[1], -d * normal[2]]).matmul(&mat)
}

// ══════════════════════════════ the gate ══════════════════════════════
//
// Every literal in the golden block below was MINTED FROM THE REFERENCE — a
// script imports `aitna.bpy.evaluator`, runs each primitive, and prints the
// values as Rust source (`repr()` is shortest-round-trip in CPython and Rust's
// float parser is correctly rounded, so decimal literals are bit-exact). None
// of them was read back out of this module.
//
// Comparisons go through `bits3` / `bits_mat`, never `assert_eq!` on `f64`:
// `0.0 == -0.0` is true, and several of these cases exist precisely to pin a
// signed zero.

#[cfg(test)]
mod tests {
    use super::*;

    // ── reference goldens — regenerate with tools/mint_seat_goldens.py ──
    //
    // The `&str` goldens stay on ONE line each, over the column limit: they are
    // wire data, and a `\`-continuation would hide which bytes are really there.

    /// A vector whose sum of squares differs between CPython's compensated `sum()` and a naive
    /// chain.
    const NORM_DISC_IN: V3 = [2.795286182862192, 1.2265605329282883, 1.914780461909376];
    /// `_norm3(NORM_DISC_IN)`.
    const NORM_DISC_OUT: V3 = [0.7757366934682907, 0.34039019617598965, 0.5313822510718197];
    /// What a NAIVE sum of squares would have produced — never equal to `NORM_DISC_OUT`.
    const NORM_DISC_NAIVE: V3 = [0.7757366934682908, 0.3403901961759897, 0.5313822510718197];
    /// A pair whose naive dot differs from a compensated one.
    const DOT_DISC_A: V3 = [1.077296016867047, -2.0048069061505274, -2.2500104722164274];
    const DOT_DISC_B: V3 = [0.6713619163485838, 1.9924289663775543, -0.15221507697126224];
    /// `_dot3(DOT_DISC_A, DOT_DISC_B)` — the NAIVE chain (correct).
    const DOT_DISC_NAIVE: f64 = -2.928694316234951;
    /// What a compensated sum would have produced (wrong for `_dot3`).
    const DOT_DISC_COMP: f64 = -2.9286943162349512;

    /// A second, independently-found Neumaier witness — it diverges in all THREE components.
    /// Cardinal and 45° axes agree between the two summations, so a suite built only from those
    /// discriminates nothing.
    const NORM_WITNESS_IN: V3 = [0.5859537450399053, -0.8117530875415631, -0.393197474750949];
    const NORM_WITNESS_OUT: V3 = [
        0.5447753718925048,
        -0.7547064830522199,
        -0.36556520433204853,
    ];
    /// What a NAIVE sum would have produced for `NORM_WITNESS_IN`.
    const NORM_WITNESS_NAIVE: V3 = [0.5447753718925047, -0.7547064830522198, -0.3655652043320485];
    const NORM_PLAIN: V3 = [0.23076923076923078, 0.3076923076923077, 0.9230769230769231];
    /// 1e-200 SQUARED underflows to 0.0, so the length is 0 and the `or 1.0` guard hands the vector
    /// back unscaled rather than producing NaN.
    const NORM_TINY: V3 = [1e-200, 0.0, 0.0];
    /// `_norm3([1e-30, 0, 0])`. The length is 1e-30 — nonzero but far below any plausible epsilon,
    /// so it separates the `or 1.0` truthiness guard from a `< eps` guard: the truthiness guard
    /// divides, an epsilon guard would not.
    const NORM_SMALL_L: V3 = [1.0, 0.0, 0.0];
    /// Same idea with a non-axis-aligned input.
    const NORM_SMALL_L2: V3 = [0.6000000000000001, -0.7999999999999999, 0.0];

    /// Normalizes to `n[2] == 0.9` EXACTLY — `< 0.9` is false.
    const MF_AT_IN: V3 = [0.4358898943540673, 0.0, 0.9];
    /// Normalizes to `nextafter(0.9, 0)` — `< 0.9` is true.
    const MF_BELOW_IN: V3 = [0.43588989435406755, 0.0, 0.8999999999999999];
    /// The negative side of the same boundary.
    const MF_NEG_IN: V3 = [0.4358898943540673, 0.0, -0.9];
    const MF_AT_OUT: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.4358898943540673, 0.0, 0.9],
        up: [0.9, 0.0, -0.4358898943540673],
        right: [0.0, -1.0, 0.0],
    };
    const MF_BELOW_OUT: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.43588989435406755, 0.0, 0.8999999999999999],
        up: [-0.8999999999999999, 0.0, 0.43588989435406755],
        right: [0.0, 1.0, 0.0],
    };
    const MF_NEG_OUT: Frame = Frame {
        origin: [0.0, 0.0, 0.0],
        normal: [0.4358898943540673, 0.0, -0.9],
        up: [0.9, 0.0, 0.4358898943540673],
        right: [-0.0, 1.0, 0.0],
    };
    /// A normal with `n[2] <= -0.9` AND a nonzero `y` — needed because `MF_NEG_IN` has `y == 0`,
    /// where both branches of the transverse pick happen to yield the same basis.
    const MF_NEG_Y_IN: V3 = [0.2, 0.3, -3.0];
    /// Takes the `+X` reference because the test is `abs(n[2]) < 0.9`.
    const MF_NEG_Y_OUT: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [
            0.06619033923214952,
            0.09928550884822426,
            -0.9928550884822427,
        ],
        up: [
            0.9978070149043515,
            -0.006586184916860406,
            0.06586184916860408,
        ],
        right: [-0.0, 0.9950371902099892, 0.0995037190209989],
    };
    /// What DROPPING the `abs()` would have produced (`-0.9928… < 0.9` is true, so the `+Z`
    /// reference is taken instead).
    const MF_NEG_Y_NO_ABS: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [
            0.06619033923214952,
            0.09928550884822426,
            -0.9928550884822427,
        ],
        up: [0.5507369124043172, 0.8261053686064758, 0.1193263310209354],
        right: [-0.8320502943378436, 0.5547001962252291, 0.0],
    };
    /// `n = +Z`: `abs(1.0) < 0.9` is FALSE, so the reference axis is +X.
    const MF_PLUS_Z: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.0, 0.0, 1.0],
        up: [1.0, 0.0, -0.0],
        right: [0.0, -1.0, 0.0],
    };
    const MF_TILTED: Frame = Frame {
        origin: [0.5, -0.25, 4.0],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [-0.14933075420669598, 0.8462076071712773, 0.5115007442942001],
        right: [0.9847835588179369, 0.17378533390904768, -0.0],
    };
    const MF_UP_PLUS_Y: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
    };
    const MF_UP_SKEW: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [0.2923764776346499, 0.8378895066511679, 0.46093076483330714],
        right: [
            0.9521629730230097,
            -0.21026134062228433,
            -0.22175626584992633,
        ],
    };
    /// `up` just OUTSIDE the strict `< 1e-9` degeneracy test (L1 == 1e-9).
    const MF_UP_NEAR: Frame = Frame {
        origin: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        up: [1.0, 0.0, -0.0],
        right: [0.0, -1.0, 0.0],
    };
    /// The reference's degeneracy message, verbatim.
    const ERR_UP_PARALLEL_REF: &str = "frame `up:` is parallel to `normal:` — the in-plane basis is degenerate. Pick an `up` transverse to the normal (it sets the port's rest roll)";

    /// The default source frame: origin, +Z, up = +Y.
    const F_ID: Frame = Frame {
        origin: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
    };
    /// A generic tilted frame off the origin.
    const F_T: Frame = Frame {
        origin: [1.5, -2.25, 0.125],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [-0.14933075420669598, 0.8462076071712773, 0.5115007442942001],
        right: [0.9847835588179369, 0.17378533390904768, -0.0],
    };
    const ROLL_BASE: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [-0.14933075420669598, 0.8462076071712773, 0.5115007442942001],
        right: [0.9847835588179369, 0.17378533390904768, -0.0],
    };
    /// A generic `to:` target.
    const TGT_FRAME: Frame = Frame {
        origin: [4.0, -1.0, 2.5],
        normal: [0.0, 1.0, 0.0],
        up: [0.0, -0.0, 1.0],
        right: [-1.0, 0.0, 0.0],
    };

    const FM_ID: [f64; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    /// Note the `-0.0` translation column — `-dot3(axis, (0,0,0))`.
    const FI_ID: [f64; 16] = [
        1.0, 0.0, 0.0, -0.0, 0.0, 1.0, 0.0, -0.0, 0.0, 0.0, 1.0, -0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    const FM_T: [f64; 16] = [
        0.9847835588179369,
        -0.14933075420669598,
        0.08889132764189397,
        1.5,
        0.17378533390904768,
        0.8462076071712773,
        -0.5037175233040659,
        -2.25,
        -0.0,
        0.5115007442942001,
        0.8592828338716417,
        0.125,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const FI_T: [f64; 16] = [
        0.9847835588179369,
        0.17378533390904768,
        -0.0,
        -1.086158336931548,
        -0.14933075420669598,
        0.8462076071712773,
        0.5115007442942001,
        2.064025654408643,
        0.08889132764189397,
        -0.5037175233040659,
        0.8592828338716417,
        -1.3741117731309447,
        0.0,
        0.0,
        0.0,
        1.0,
    ];

    /// `angle == 1e-12` is NOT `< 1e-12`, so it rotates.
    const ROLL_AT_EPS: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [-0.14933075420768077, 0.8462076071711034, 0.5115007442942001],
        right: [
            0.9847835588177876,
            0.1737853339098939,
            5.115007442942002e-13,
        ],
    };
    const ROLL_07: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [-0.7486294473676857, 0.5352596912789364, 0.39121734806361985],
        right: [0.6570024980196159, 0.6780602625197821, 0.3295178265095673],
    };
    const ROLL_PI: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [
            0.14933075420669584,
            -0.8462076071712774,
            -0.5115007442942001,
        ],
        right: [-0.9847835588179369, -0.17378533390904755, 0.0],
    };

    /// Negating `0.0` yields `-0.0`.
    const MATE_ID: Frame = Frame {
        origin: [0.0, 0.0, 0.0],
        normal: [-0.0, -0.0, -1.0],
        up: [-0.0, -1.0, -0.0],
        right: [1.0, 0.0, 0.0],
    };
    const MATE_T: Frame = Frame {
        origin: [1.5, -2.25, 0.125],
        normal: [
            -0.08889132764189396,
            0.5037175233040658,
            -0.8592828338716416,
        ],
        up: [
            0.14933075420669598,
            -0.8462076071712773,
            -0.5115007442942001,
        ],
        right: [0.9847835588179369, 0.17378533390904768, -0.0],
    };

    const SRC_NONE: Frame = Frame {
        origin: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
    };
    const SRC_AXIS: Frame = Frame {
        origin: [1.0, 2.0, 3.0],
        normal: [0.08889132764189396, -0.5037175233040658, 0.8592828338716416],
        up: [-0.14933075420669598, 0.8462076071712773, 0.5115007442942001],
        right: [0.9847835588179369, 0.17378533390904768, -0.0],
    };
    const SRC_POINT: Frame = Frame {
        origin: [1.5, -2.25, 0.125],
        normal: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
    };
    /// The reference's `by:` rejection for a `Group`.
    const ERR_BY_GROUP_REF: &str = "attach `by:` must evaluate to a Frame (or an anchor: a frame, an `axis`, or a point). Got Group";

    /// The reference's missing-port message (stamp prefixes stripped).
    const ERR_PORT_LIST_REF: &str = "attach `by:nope`: the subject has no port 'nope' — its ports: foot, hip. Bare `by:` reads the SUBJECT's ports only; declare `anchor nope = …` in its shape, or use an inline selector (`by:(planar on <part> … @ center)`)";
    /// …and with no rig at all.
    const ERR_PORT_NONE_REF: &str = "attach `by:foot`: the subject has no port 'foot' — its ports: (none declared). Bare `by:` reads the SUBJECT's ports only; declare `anchor foot = …` in its shape, or use an inline selector (`by:(planar on <part> … @ center)`)";

    /// A Surface sample seats as `('frame', o, nrm, t_v, t_u)` — the tangents SWAP.
    const SURF_FRAME: Frame = Frame {
        origin: [0.25, 1.5, -3.0],
        normal: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
    };
    const SURF_FRAME_FLIP: Frame = Frame {
        origin: [0.25, 1.5, -3.0],
        normal: [0.0, 0.0, 1.0],
        up: [-1.2246467991473532e-16, -1.0, 0.0],
        right: [-1.0, 1.2246467991473532e-16, 0.0],
    };
    /// The Surface arm with a relief footprint: `_attach_target_frame` calls `_relieved(o, nrm)`
    /// BEFORE building the frame, so the origin rises by the emboss depth along the normal. Only
    /// the origin moves.
    const SURF_FRAME_RELIEVED: Frame = Frame {
        origin: [0.25, 1.5, -2.95],
        normal: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
    };

    const AM_NO_BY: [f64; 16] = [
        -1.0, 0.0, 0.0, 4.0, 0.0, 0.0, 1.0, -1.0, 0.0, 1.0, 0.0, 2.5, 0.0, 0.0, 0.0, 1.0,
    ];
    const AM_BY_FRAME: [f64; 16] = [
        -0.9847835588179369,
        -0.17378533390904768,
        0.0,
        5.086158336931548,
        -0.08889132764189397,
        0.5037175233040659,
        -0.8592828338716417,
        0.3741117731309447,
        0.14933075420669598,
        -0.8462076071712773,
        -0.5115007442942001,
        0.43597434559135717,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const AM_BY_AXIS: [f64; 16] = [
        -0.9847835588179369,
        -0.17378533390904768,
        0.0,
        5.332354226636032,
        0.08889132764189397,
        -0.5037175233040659,
        0.8592828338716417,
        -2.6593047826486873,
        -0.14933075420669598,
        0.8462076071712773,
        0.5115007442942001,
        -0.5775866930184588,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const AM_BY_POINT: [f64; 16] = [
        -1.0, 0.0, 0.0, 5.5, 0.0, 0.0, 1.0, -1.125, 0.0, 1.0, 0.0, 4.75, 0.0, 0.0, 0.0, 1.0,
    ];
    const AM_NO_BY_AXIS_TGT: [f64; 16] = [
        -0.894427190999916,
        0.40049474354098635,
        0.19900743804199786,
        4.0,
        0.447213595499958,
        0.8009894870819727,
        0.3980148760839957,
        -1.0,
        0.0,
        0.44499415948998483,
        -0.8955334711889903,
        2.5,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const AM_BY_FRAME_AXIS_TGT: [f64; 16] = [
        -0.8387010455258003,
        -0.3940964928521419,
        -0.37585703472939236,
        4.418316588712555,
        0.5246408895894692,
        -0.3995971655911539,
        -0.7517140694587847,
        -2.5920906982819516,
        0.14605647265595734,
        -0.8276533450504251,
        0.5419016951644846,
        0.3509575527570469,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const AM_ROLL: [f64; 16] = [
        -0.6570024980196157,
        -0.678060262519782,
        -0.3295178265095672,
        3.50105788467361,
        -0.08889132764189397,
        0.5037175233040659,
        -0.8592828338716417,
        0.3741117731309447,
        0.7486294473676857,
        -0.5352596912789364,
        -0.39121734806361985,
        0.22162369207881738,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const AM_FLIP: [f64; 16] = [
        0.9847835588179369,
        0.17378533390904757,
        -6.264077492613809e-17,
        2.913841663068452,
        -0.08889132764189397,
        0.5037175233040659,
        -0.8592828338716417,
        0.3741117731309447,
        -0.14933075420669586,
        0.8462076071712773,
        0.5115007442942001,
        4.564025654408643,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const AM_ROLL_FLIP: [f64; 16] = [
        0.6570024980196156,
        0.6780602625197821,
        0.32951782650956724,
        4.498942115326391,
        -0.08889132764189397,
        0.5037175233040659,
        -0.8592828338716417,
        0.3741117731309447,
        -0.7486294473676858,
        0.5352596912789362,
        0.3912173480636198,
        4.7783763079211825,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    const AM_IDENTITY: [f64; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    const ATF_AXIS_TGT: Frame = Frame {
        origin: [4.0, -1.0, 2.5],
        normal: [0.19900743804199786, 0.3980148760839957, -0.8955334711889903],
        up: [0.40049474354098635, 0.8009894870819727, 0.44499415948998483],
        right: [-0.8944271909999159, 0.4472135954999579, 0.0],
    };
    const ATF_ROLL: Frame = Frame {
        origin: [4.0, -1.0, 2.5],
        normal: [0.0, 1.0, 0.0],
        up: [0.644217687237691, 0.0, 0.7648421872844885],
        right: [-0.7648421872844885, 0.0, 0.644217687237691],
    };
    const ATF_ROLL_FLIP: Frame = Frame {
        origin: [4.0, -1.0, 2.5],
        normal: [0.0, 1.0, 0.0],
        up: [-0.6442176872376911, 0.0, -0.7648421872844884],
        right: [0.7648421872844884, 0.0, -0.6442176872376911],
    };

    /// `AM_BY_FRAME_AXIS_TGT` recomputed with a NAIVE `+=` accumulation instead
    /// of the reference's compensated `sum()`. It differs — that difference is
    /// what `mat4_matmul_is_compensated` pins `Mat4::matmul` away from.
    const AM_BY_FRAME_AXIS_TGT_NAIVE: [f64; 16] = [
        -0.8387010455258003,
        -0.3940964928521419,
        -0.37585703472939236,
        4.418316588712555,
        0.5246408895894692,
        -0.3995971655911538,
        -0.7517140694587847,
        -2.592090698281952,
        0.14605647265595734,
        -0.8276533450504251,
        0.5419016951644846,
        0.350957552757047,
        0.0,
        0.0,
        0.0,
        1.0,
    ];

    // ─────────────────────────── helpers ───────────────────────────

    /// Bit-exact vector comparison — `assert_eq!` on `f64` would wave a
    /// `-0.0` → `+0.0` regression straight through.
    #[track_caller]
    fn bits3(got: V3, want: V3) {
        for i in 0..3 {
            assert_eq!(
                got[i].to_bits(),
                want[i].to_bits(),
                "component {i}: got {got:?} want {want:?}"
            );
        }
    }

    #[track_caller]
    fn bits_frame(got: &Frame, want: &Frame) {
        bits3(got.origin, want.origin);
        bits3(got.normal, want.normal);
        bits3(got.up, want.up);
        bits3(got.right, want.right);
    }

    #[track_caller]
    fn bits_mat(got: &Mat4, want: [f64; 16]) {
        for i in 0..16 {
            assert_eq!(
                got.m[i].to_bits(),
                want[i].to_bits(),
                "entry {i}: got {:?} want {:?}",
                got.m,
                want
            );
        }
    }

    // ─────────────────────────── _norm3 ───────────────────────────

    /// The Neumaier half of the compensation gate. Both witnesses have a sum
    /// of squares that differs by one ULP between CPython's compensated
    /// `sum()` and a naive `x²+y²+z²`; `NORM_WITNESS_IN` diverges in all three
    /// components. Cardinal and 45° axes agree between the two summations, so
    /// a suite built only from those would pass either way — which is exactly
    /// how this class of bug survives. Swapping `neumaier_sum` for a naive
    /// chain fails here, and nowhere in the corpus.
    #[test]
    fn norm3_is_neumaier_compensated() {
        bits3(norm3(NORM_DISC_IN), NORM_DISC_OUT);
        bits3(norm3(NORM_WITNESS_IN), NORM_WITNESS_OUT);
        for i in 0..3 {
            assert_ne!(
                NORM_WITNESS_OUT[i].to_bits(),
                NORM_WITNESS_NAIVE[i].to_bits(),
                "witness component {i} stopped discriminating"
            );
        }
        assert_ne!(
            NORM_DISC_OUT[0].to_bits(),
            NORM_DISC_NAIVE[0].to_bits(),
            "the discriminator stopped discriminating"
        );
        // the trap: these agree between the two summations and prove nothing
        for cardinal in [[0.0f64, 0.0, 1.0], [1.0, 1.0, 0.0], [1.0, 1.0, 1.0]] {
            let naive: [f64; 3] = {
                let l = (cardinal[0] * cardinal[0]
                    + cardinal[1] * cardinal[1]
                    + cardinal[2] * cardinal[2])
                    .sqrt();
                [cardinal[0] / l, cardinal[1] / l, cardinal[2] / l]
            };
            bits3(norm3(cardinal), naive);
        }
    }

    /// `or 1.0` is Python truthiness, not a tolerance: a zero-length vector
    /// divides by `1.0` instead of producing NaN, and signed zeros survive.
    #[test]
    fn norm3_zero_length_divides_by_one() {
        bits3(norm3([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0]);
        bits3(norm3([-0.0, 0.0, -0.0]), [-0.0, 0.0, -0.0]);
        // …and the guard also catches UNDERFLOW: 1e-200 squared is 0.0, so the
        // length is 0 and the vector comes back unscaled rather than as NaN.
        bits3(norm3([1e-200, 0.0, 0.0]), NORM_TINY);
    }

    /// The guard is `l == 0.0`, NOT `l < eps`. These two vectors have lengths
    /// of 1e-30 and 5e-20 — genuinely tiny, but nonzero, so the reference
    /// divides by them. Any epsilon-flavoured rewrite returns them unscaled.
    #[test]
    fn norm3_guard_is_exact_zero_not_an_epsilon() {
        bits3(norm3([1e-30, 0.0, 0.0]), NORM_SMALL_L);
        bits3(norm3([3e-20, -4e-20, 0.0]), NORM_SMALL_L2);
    }

    #[test]
    fn norm3_ordinary() {
        bits3(norm3([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
        bits3(norm3([3.0, 4.0, 12.0]), NORM_PLAIN);
    }

    // ─────────────────────── _cross3 / _dot3 ───────────────────────

    #[test]
    fn cross3_matches_reference() {
        bits3(cross3([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
        bits3(
            cross3([0.3, -1.7, 2.9], [4.1, 0.6, -0.25]),
            [-1.315, 11.964999999999998, 7.149999999999999],
        );
        // anti-commutative, and the sign lands on the zeros
        bits3(cross3([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
    }

    /// The naive half of the compensation gate. `_dot3` is an explicit chain,
    /// so "improving" it to a compensated sum — the obvious symmetry with
    /// `norm3` ten lines above — fails here.
    #[test]
    fn dot3_is_naive_not_compensated() {
        assert_eq!(
            dot3(DOT_DISC_A, DOT_DISC_B).to_bits(),
            DOT_DISC_NAIVE.to_bits()
        );
        assert_ne!(
            DOT_DISC_NAIVE.to_bits(),
            DOT_DISC_COMP.to_bits(),
            "the discriminator stopped discriminating"
        );
        assert_eq!(
            dot3([0.3, -1.7, 2.9], [4.1, 0.6, -0.25]).to_bits(),
            (-0.5150000000000002f64).to_bits()
        );
    }

    // ─────────────────────────── _make_frame ───────────────────────────

    /// The `abs(n[2]) < 0.9` boundary, from both sides. Both inputs have a
    /// length that computes to exactly `1.0`, so `n == normal` and the test
    /// really straddles `0.9`:
    ///   * `n[2] == 0.9` — NOT `< 0.9` — takes the `+X` reference
    ///   * `n[2] == nextafter(0.9, 0)` — `< 0.9` — takes the `+Z` reference
    ///
    /// The two bases differ visibly (`right` flips from `-Y` to `+Y`), so
    /// relaxing the `<` to `<=` swaps them and fails.
    #[test]
    fn make_frame_transverse_pick_is_strict_at_0_9() {
        assert!(MF_AT_IN[2].abs() >= 0.9 && MF_BELOW_IN[2].abs() < 0.9);
        bits_frame(
            &make_frame([1.0, 2.0, 3.0], MF_AT_IN, None).unwrap(),
            &MF_AT_OUT,
        );
        bits_frame(
            &make_frame([1.0, 2.0, 3.0], MF_BELOW_IN, None).unwrap(),
            &MF_BELOW_OUT,
        );
        assert_ne!(MF_AT_OUT.right, MF_BELOW_OUT.right);
    }

    /// The test is on `abs(n[2])`, so the negative side of the boundary takes
    /// the same `+X` branch — and leaves a `-0.0` in `right`. Dropping the
    /// `abs` sends `n[2] = -0.9` down the `+Z` branch instead.
    #[test]
    fn make_frame_boundary_is_on_the_absolute_value() {
        bits_frame(&make_frame([0.0; 3], MF_NEG_IN, None).unwrap(), &MF_NEG_OUT);
        assert!(MF_NEG_OUT.right[0].is_sign_negative());
        // MF_NEG_IN has y == 0, where BOTH branches happen to give the same
        // basis — so it alone cannot catch a dropped `abs()`. MF_NEG_Y_IN can.
        let f = make_frame([1.0, 2.0, 3.0], MF_NEG_Y_IN, None).unwrap();
        bits_frame(&f, &MF_NEG_Y_OUT);
        assert!(
            f.normal[2] < -0.9 && f.normal[2].abs() >= 0.9,
            "the case must sit on the far side of the boundary: {:?}",
            f.normal
        );
        assert_ne!(MF_NEG_Y_OUT.right, MF_NEG_Y_NO_ABS.right);
    }

    #[test]
    fn make_frame_default_reference() {
        // n = +Z: `abs(1.0) < 0.9` is FALSE, so the reference is +X, not +Z —
        // the frame is NOT the identity basis.
        bits_frame(
            &make_frame([1.0, 2.0, 3.0], [0.0, 0.0, 1.0], None).unwrap(),
            &MF_PLUS_Z,
        );
        bits_frame(
            &make_frame([0.5, -0.25, 4.0], [0.3, -1.7, 2.9], None).unwrap(),
            &MF_TILTED,
        );
    }

    #[test]
    fn make_frame_explicit_up() {
        bits_frame(
            &make_frame([1.0, 2.0, 3.0], [0.0, 0.0, 1.0], Some([0.0, 1.0, 0.0])).unwrap(),
            &MF_UP_PLUS_Y,
        );
        bits_frame(
            &make_frame([1.0, 2.0, 3.0], [0.3, -1.7, 2.9], Some([0.11, 0.92, -0.4])).unwrap(),
            &MF_UP_SKEW,
        );
    }

    /// `up ∥ normal` raises — and so does ANTI-parallel, since the L1 test is
    /// on the cross product, which vanishes either way. The message is wire
    /// data (it can reach `AssetIR.skips`), so it is compared verbatim.
    #[test]
    fn make_frame_rejects_up_parallel_to_normal() {
        assert_eq!(
            make_frame([0.0; 3], [0.0, 0.0, 1.0], Some([0.0, 0.0, 2.0])).unwrap_err(),
            ERR_UP_PARALLEL_REF
        );
        assert_eq!(
            make_frame([0.0; 3], [0.0, 0.0, 1.0], Some([0.0, 0.0, -3.0])).unwrap_err(),
            ERR_UP_PARALLEL_REF
        );
        assert_eq!(ERR_UP_PARALLEL, ERR_UP_PARALLEL_REF);
    }

    /// The `1e-9` L1 threshold is STRICT: a cross product of exactly `1e-9`
    /// survives. (`up = (1e-9,0,1) × n = (0,0,1)` → `(0,-1e-9,0)`, L1 = 1e-9.)
    #[test]
    fn make_frame_degeneracy_threshold_is_strict() {
        bits_frame(
            &make_frame([0.0; 3], [0.0, 0.0, 1.0], Some([1e-9, 0.0, 1.0])).unwrap(),
            &MF_UP_NEAR,
        );
    }

    /// The degeneracy test only runs when `up` was GIVEN. The default
    /// reference pick can never be parallel to the normal, so a `None` `up`
    /// never raises — the property every `make_frame(_, _, None).unwrap()` in
    /// this module leans on.
    #[test]
    fn make_frame_without_up_never_raises() {
        for n in [
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0], // even a zero normal: norm3 divides by 1.0
            [0.3, -1.7, 2.9],
        ] {
            assert!(make_frame([0.0; 3], n, None).is_ok(), "n = {n:?}");
        }
    }

    // ──────────────────── _frame_mat / _frame_inv ────────────────────

    #[test]
    fn frame_mat_matches_reference() {
        bits_mat(&frame_mat(&F_ID), FM_ID);
        bits_mat(&frame_mat(&F_T), FM_T);
    }

    /// The `-0.0` translation column at a zero origin: `-dot3(x, (0,0,0))` is
    /// `-0.0`, three times over. Normalizing it to `+0.0` (by adding `0.0`, or
    /// by routing through `Mat4::ortho_inverse`) is byte-observable downstream.
    #[test]
    fn frame_inv_emits_negative_zero_at_a_zero_origin() {
        let m = frame_inv(&F_ID);
        bits_mat(&m, FI_ID);
        for i in [3usize, 7, 11] {
            assert!(m.m[i].is_sign_negative(), "entry {i} lost its sign");
        }
    }

    /// `frame_inv` is the TRANSPOSED basis plus a negated-dot translation, not
    /// a general inverse — `Mat4::inverse` (the adjugate path) is a different
    /// computation and does not reproduce it.
    ///
    /// It IS bit-identical to `frame_mat(f).ortho_inverse()`, verified below
    /// and over 100 000 reference frames. That is recorded as an observation,
    /// not relied on: the longhand form is what the reference writes.
    #[test]
    fn frame_inv_matches_reference() {
        bits_mat(&frame_inv(&F_T), FI_T);
        bits_mat(&frame_mat(&F_T).ortho_inverse(), FI_T);
        assert_ne!(
            frame_mat(&F_T).inverse().m,
            FI_T,
            "the general adjugate inverse must NOT coincide"
        );
    }

    // ─────────────────────────── _roll_frame ───────────────────────────

    /// `abs(angle) < 1e-12` returns the frame UNCHANGED — the reference hands
    /// back the same tuple, with no `axis_angle` round-trip. The boundary is
    /// strict, so exactly `1e-12` DOES rotate and `nextafter(1e-12, 0)` does
    /// not. Dropping the early-out fails on `1e-13` (the round-trip perturbs
    /// the last ULP of `up`/`right`); loosening `<` to `<=` fails on `1e-12`.
    #[test]
    fn roll_frame_early_out_is_strict_at_1e_minus_12() {
        let just_under = f64::from_bits(1e-12f64.to_bits() - 1);
        for a in [0.0, -0.0, 1e-13, -1e-13, just_under, -just_under] {
            bits_frame(&roll_frame(&ROLL_BASE, a), &ROLL_BASE);
        }
        bits_frame(&roll_frame(&ROLL_BASE, 1e-12), &ROLL_AT_EPS);
        assert_ne!(ROLL_AT_EPS.up, ROLL_BASE.up, "1e-12 must actually rotate");
    }

    #[test]
    fn roll_frame_rotates_about_the_frame_normal() {
        bits_frame(&roll_frame(&ROLL_BASE, 0.7), &ROLL_07);
        // π — the angle a bare `flip` produces
        bits_frame(&roll_frame(&ROLL_BASE, std::f64::consts::PI), &ROLL_PI);
        // origin and normal are untouched by a roll
        bits3(ROLL_07.origin, ROLL_BASE.origin);
        bits3(ROLL_07.normal, ROLL_BASE.normal);
    }

    /// `_roll_frame` reads its rotated axes as `xform_point(v) - xform_point(0)`.
    /// That subtraction cannot be gated directly — it is provably inert, because
    /// `axis_angle` always writes `+0.0` into the translation column and
    /// `x - (+0.0) == x` for every `x`, `-0.0` included. So pin the PREMISE
    /// instead: if `axis_angle` ever grew a nonzero translation, the reference
    /// and a "simplified" port would diverge and this test would say so first.
    #[test]
    fn roll_frame_tip_minus_origin_is_inert() {
        for n in [[0.0, 0.0, 1.0], [0.3, -1.7, 2.9], [-1.0, 0.5, 0.0]] {
            for a in [0.7, -2.5, std::f64::consts::PI, 1e-12] {
                let z = Mat4::axis_angle(n, a).xform_point([0.0, 0.0, 0.0]);
                for c in z {
                    assert_eq!(c.to_bits(), 0.0f64.to_bits(), "n={n:?} a={a}");
                }
            }
        }
        assert_eq!(((-0.0f64) - 0.0).to_bits(), (-0.0f64).to_bits());
    }

    // ─────────────────────────── _mate_frame ───────────────────────────

    /// Negates `up` and `normal`, keeps `right` and `origin`. Note the `-0.0`s
    /// on the identity frame: negating `0.0` is not a no-op.
    #[test]
    fn mate_frame_negates_up_and_normal_only() {
        bits_frame(&mate_frame(&F_ID), &MATE_ID);
        bits_frame(&mate_frame(&F_T), &MATE_T);
        // det stays +1 — a π rotation about `right`, NOT a reflection
        assert!(frame_mat(&mate_frame(&F_T)).linear_det() > 0.0);
    }

    // ───────────── _attach_source_frame / _coerce_source_frame ─────────────

    /// No `by:` → the part's own default frame. The explicit `up:(0,1,0)` is
    /// load-bearing: `make_frame(o, +Z, None)` would pick `+X` (see
    /// `MF_PLUS_Z`) and hand back a basis rotated 90° in-plane.
    #[test]
    fn attach_source_frame_default_pins_up_to_plus_y() {
        bits_frame(&attach_source_frame(None).unwrap(), &SRC_NONE);
        assert_ne!(SRC_NONE.right, MF_PLUS_Z.right);
    }

    #[test]
    fn coerce_source_frame_handles() {
        // a Frame passes through untouched — NOT re-normalized
        bits_frame(
            &coerce_source_frame(&SourceHandle::Frame(F_T)).unwrap(),
            &F_T,
        );
        // an axis → a frame at the pivot with the axis as its normal
        bits_frame(
            &coerce_source_frame(&SourceHandle::Axis {
                origin: [1.0, 2.0, 3.0],
                dir: [0.3, -1.7, 2.9],
            })
            .unwrap(),
            &SRC_AXIS,
        );
        // a bare point → a +Z-facing frame there (a pure-translation seat)
        bits_frame(
            &coerce_source_frame(&SourceHandle::Point([1.5, -2.25, 0.125])).unwrap(),
            &SRC_POINT,
        );
    }

    #[test]
    fn coerce_source_frame_rejection_is_wire_exact() {
        assert_eq!(
            coerce_source_frame(&SourceHandle::Other("Group".into())).unwrap_err(),
            ERR_BY_GROUP_REF
        );
        assert_eq!(
            coerce_source_frame(&SourceHandle::Other("str".into())).unwrap_err(),
            ERR_BY_GROUP_REF.replace("Got Group", "Got str")
        );
    }

    // ─────────────────────────── _subject_port ───────────────────────────

    /// A bare `by:<port>` reads the SUBJECT's ports only. The missing-port
    /// message strips the per-copy stamp prefix (`0__hip` → `hip`), folds the
    /// duplicates, and sorts — all three are visible in `ERR_PORT_LIST_REF`.
    #[test]
    fn subject_port_reads_only_the_subjects_own_ports() {
        let anchors: BTreeMap<String, u32> = [
            ("foot".to_string(), 7u32),
            ("0__hip".to_string(), 1),
            ("1__hip".to_string(), 2),
        ]
        .into_iter()
        .collect();
        assert_eq!(*subject_port(&anchors, "foot").unwrap(), 7);
        // an exact key wins even though it also looks like a stamp name
        assert_eq!(*subject_port(&anchors, "0__hip").unwrap(), 1);
        assert_eq!(
            subject_port(&anchors, "nope").unwrap_err(),
            ERR_PORT_LIST_REF
        );
    }

    /// A subject that is not a rigged group has `anchors = {}`.
    #[test]
    fn subject_port_with_no_rig_says_none_declared() {
        let empty: BTreeMap<String, u32> = BTreeMap::new();
        assert_eq!(subject_port(&empty, "foot").unwrap_err(), ERR_PORT_NONE_REF);
    }

    // ─────────────────────── _attach_target_frame ───────────────────────

    const TGT_AXIS: MateTarget = MateTarget::Axis {
        origin: [4.0, -1.0, 2.5],
        dir: [0.2, 0.4, -0.9],
    };

    #[test]
    fn attach_target_frame_axis_coaligns_the_line() {
        bits_frame(
            &attach_target_frame(&TGT_AXIS, None, false, no_relief).unwrap(),
            &ATF_AXIS_TGT,
        );
    }

    /// A Surface sample seats as `("frame", o, nrm, t_v, t_u)` — `up` is the
    /// **v** tangent and `right` the **u** tangent. The sample's own order is
    /// `(o, n, t_u, t_v)`, so the two SWAP on the way in; not swapping them is
    /// a silent 90° roll of every surface-mounted part.
    #[test]
    fn attach_target_frame_surface_swaps_the_tangents() {
        let s = SurfaceSample {
            origin: [0.25, 1.5, -3.0],
            normal: [0.0, 0.0, 1.0],
            t_u: [1.0, 0.0, 0.0],
            t_v: [0.0, 1.0, 0.0],
            seat: None,
            v: 0.0,
        };
        let f = attach_target_frame(
            &MateTarget::Surface(Some(s.clone())),
            None,
            false,
            no_relief,
        )
        .unwrap();
        bits_frame(&f, &SURF_FRAME);
        bits3(f.up, s.t_v);
        bits3(f.right, s.t_u);
        // `flip` = roll += π, applied to the sampled frame
        bits_frame(
            &attach_target_frame(&MateTarget::Surface(Some(s)), None, true, no_relief).unwrap(),
            &SURF_FRAME_FLIP,
        );
    }

    /// `_attach_target_frame` calls `_relieved(o, nrm)` on the Surface arm
    /// (`evaluator.py:1109`) BEFORE it builds the frame — a fifth call site
    /// that is easy to miss, and the reason a part attached over an `emboss`
    /// sits flush instead of buried. The hook must move the ORIGIN only, and
    /// must not touch the Frame or Axis arms, which carry origins that were
    /// already relieved upstream (`_surface_at`) or have no surface at all.
    #[test]
    fn attach_target_frame_relieves_the_surface_origin() {
        // one containing emboss footprint of depth 0.05: o + n * 0.05
        let emboss = |o: V3, n: V3| [o[0] + n[0] * 0.05, o[1] + n[1] * 0.05, o[2] + n[2] * 0.05];
        let s = SurfaceSample {
            origin: [0.25, 1.5, -3.0],
            normal: [0.0, 0.0, 1.0],
            t_u: [1.0, 0.0, 0.0],
            t_v: [0.0, 1.0, 0.0],
            seat: None,
            v: 0.0,
        };
        bits_frame(
            &attach_target_frame(&MateTarget::Surface(Some(s)), None, false, emboss).unwrap(),
            &SURF_FRAME_RELIEVED,
        );
        assert_ne!(SURF_FRAME_RELIEVED.origin, SURF_FRAME.origin);
        bits3(SURF_FRAME_RELIEVED.normal, SURF_FRAME.normal);
        bits3(SURF_FRAME_RELIEVED.up, SURF_FRAME.up);
        bits3(SURF_FRAME_RELIEVED.right, SURF_FRAME.right);
        // the Frame and Axis arms never consult the hook
        bits_frame(
            &attach_target_frame(&MateTarget::Frame(TGT_FRAME), None, false, emboss).unwrap(),
            &TGT_FRAME,
        );
        bits_frame(
            &attach_target_frame(&TGT_AXIS, None, false, emboss).unwrap(),
            &ATF_AXIS_TGT,
        );
    }

    #[test]
    fn attach_target_frame_errors_are_wire_exact() {
        assert_eq!(
            attach_target_frame(&MateTarget::Surface(None), None, false, no_relief).unwrap_err(),
            "attach to:Surface needs `at:(u,v)`"
        );
        assert_eq!(
            attach_target_frame(&MateTarget::Other, None, false, no_relief).unwrap_err(),
            "attach `to:` must evaluate to a Frame or Surface"
        );
        // the two the caller raises on this module's behalf
        assert_eq!(ERR_AT_SHAPE, "attach at: expects a `(u,v)` pair");
        assert_eq!(
            err_uncharted("loft face has no measurable extent"),
            "E-CAP: surface is not charted — loft face has no measurable extent"
        );
    }

    /// `flip` ADDS π to `roll:` — it does not replace or negate it, so
    /// `roll: 0.7 + flip` is a third, distinct frame.
    #[test]
    fn attach_target_frame_flip_adds_pi_to_roll() {
        let t = MateTarget::Frame(TGT_FRAME);
        bits_frame(
            &attach_target_frame(&t, Some(0.7), false, no_relief).unwrap(),
            &ATF_ROLL,
        );
        bits_frame(
            &attach_target_frame(&t, Some(0.7), true, no_relief).unwrap(),
            &ATF_ROLL_FLIP,
        );
        assert_ne!(ATF_ROLL.up, ATF_ROLL_FLIP.up);
        // an absent `roll:` is 0.0, and a roll under the early-out threshold
        // leaves the target frame bit-identical
        bits_frame(
            &attach_target_frame(&t, None, false, no_relief).unwrap(),
            &TGT_FRAME,
        );
        bits_frame(
            &attach_target_frame(&t, Some(1e-13), false, no_relief).unwrap(),
            &TGT_FRAME,
        );
    }

    // ────────────────────── _attach_mat, the solver ──────────────────────

    /// No `by:` — orient-and-drop onto the target frame.
    #[test]
    fn attach_mat_no_by_is_orient_and_drop() {
        bits_mat(
            &attach_mat(None, &MateTarget::Frame(TGT_FRAME), None, false, no_relief).unwrap(),
            AM_NO_BY,
        );
    }

    /// An explicit `by:<Frame>` MATES: the source frame goes through
    /// `mate_frame` first, anti-aligning the two outward normals.
    #[test]
    fn attach_mat_explicit_frame_by_mates() {
        bits_mat(
            &attach_mat(
                Some(&SourceHandle::Frame(F_T)),
                &MateTarget::Frame(TGT_FRAME),
                None,
                false,
                no_relief,
            )
            .unwrap(),
            AM_BY_FRAME,
        );
    }

    /// The mate gate reads the RAW tag, not the coerced frame. This `axis`
    /// handle coerces to a frame with F_T's exact basis (`SRC_AXIS`), yet must
    /// NOT be mated — so `AM_BY_AXIS` and `AM_BY_FRAME` are the discriminator.
    /// Gating on the coerced value instead makes the two identical and mirrors
    /// three quarters of the corpus.
    #[test]
    fn attach_mat_axis_by_keeps_the_coalign_seat() {
        bits3(SRC_AXIS.normal, F_T.normal);
        bits3(SRC_AXIS.up, F_T.up);
        bits3(SRC_AXIS.right, F_T.right);
        bits_mat(
            &attach_mat(
                Some(&SourceHandle::Axis {
                    origin: [1.0, 2.0, 3.0],
                    dir: [0.3, -1.7, 2.9],
                }),
                &MateTarget::Frame(TGT_FRAME),
                None,
                false,
                no_relief,
            )
            .unwrap(),
            AM_BY_AXIS,
        );
        assert_ne!(AM_BY_AXIS, AM_BY_FRAME);
    }

    /// A bare point `by:` is a pure-translation seat — also un-mated.
    #[test]
    fn attach_mat_point_by_is_a_translation_seat() {
        bits_mat(
            &attach_mat(
                Some(&SourceHandle::Point([1.5, -2.25, 0.125])),
                &MateTarget::Frame(TGT_FRAME),
                None,
                false,
                no_relief,
            )
            .unwrap(),
            AM_BY_POINT,
        );
    }

    #[test]
    fn attach_mat_onto_an_axis_target() {
        bits_mat(
            &attach_mat(None, &TGT_AXIS, None, false, no_relief).unwrap(),
            AM_NO_BY_AXIS_TGT,
        );
        bits_mat(
            &attach_mat(
                Some(&SourceHandle::Frame(F_T)),
                &TGT_AXIS,
                None,
                false,
                no_relief,
            )
            .unwrap(),
            AM_BY_FRAME_AXIS_TGT,
        );
    }

    /// The `roll:` / `flip` slots. No corpus asset carries either, so this is
    /// the only coverage they will ever get.
    #[test]
    fn attach_mat_roll_and_flip() {
        let by = SourceHandle::Frame(F_T);
        let t = MateTarget::Frame(TGT_FRAME);
        let am = |roll, flip| attach_mat(Some(&by), &t, roll, flip, no_relief).unwrap();
        bits_mat(&am(Some(0.7), false), AM_ROLL);
        bits_mat(&am(None, true), AM_FLIP);
        bits_mat(&am(Some(0.7), true), AM_ROLL_FLIP);
        // a `roll:` under the early-out threshold is bit-identical to no roll
        bits_mat(&am(Some(1e-13), false), am(None, false).m);
    }

    /// The degenerate seat: no `by:`, target = the same default frame. The
    /// product is EXACTLY the identity — including `+0.0` in the translation
    /// column, where `frame_inv` alone has `-0.0`.
    ///
    /// That laundering is the whole reason the product cannot be simplified to
    /// `frame_mat(tgt)`: the downstream bake gates on `mat.m == Mat4().m`
    /// (`evaluator.py:4263`) with float `==`, and a `-0.0` there still compares
    /// equal — but every non-degenerate seat built the same way would keep a
    /// sign the reference does not have.
    #[test]
    fn attach_mat_identity_seat_launders_negative_zero() {
        let m = attach_mat(None, &MateTarget::Frame(F_ID), None, false, no_relief).unwrap();
        bits_mat(&m, AM_IDENTITY);
        assert_eq!(m.m, Mat4::IDENT.m, "the exact-identity bake gate must fire");
        for i in [3usize, 7, 11] {
            assert!(
                m.m[i].is_sign_positive(),
                "entry {i} kept frame_inv's -0.0 — the matmul was optimized away"
            );
            assert!(frame_inv(&F_ID).m[i].is_sign_negative());
        }
    }

    /// Matrix multiplication is not commutative: swapping the operands changes
    /// the result, so `frame_mat(tgt) · frame_inv(src)` must be transcribed in
    /// that order.
    #[test]
    fn attach_mat_operand_order_is_load_bearing() {
        let src = mate_frame(&F_T);
        let swapped = frame_inv(&src).matmul(&frame_mat(&TGT_FRAME));
        assert_ne!(AM_BY_FRAME, swapped.m);
    }

    /// `Mat4::matmul` is Neumaier-compensated to match the reference's builtin
    /// `sum()`. This pins that: on a product where naive and compensated
    /// accumulation disagree, `matmul` must land on the compensated reference
    /// value (`AM_BY_FRAME_AXIS_TGT`), NOT the naive one — reverting the flip
    /// back to a `+=` loop fails here at a named value.
    #[test]
    fn mat4_matmul_is_compensated() {
        let a = frame_mat(&attach_target_frame(&TGT_AXIS, None, false, no_relief).unwrap());
        let b = frame_inv(&mate_frame(&F_T));
        bits_mat(&a.matmul(&b), AM_BY_FRAME_AXIS_TGT);
        assert_ne!(
            AM_BY_FRAME_AXIS_TGT, AM_BY_FRAME_AXIS_TGT_NAIVE,
            "the naive/compensated discriminator stopped discriminating"
        );
    }
    // ───────────────────────── the seat inset (§D) ─────────────────────────
    //
    // Every literal below was minted from the reference
    // (`aitna.bpy.chart.seat_g` / `seat_inset`) and is compared by BITS. The
    // reference pins the identical numbers in `aitna/bpy/test_eval.py`
    // (`test_seat_inset`), so one divergence reddens both suites.

    const HOST_CYL: SeatHost = SeatHost::Cylinder { r: 0.5, sigma: 1.0 };
    const HOST_SPH: SeatHost = SeatHost::Sphere { r: 0.5, sigma: 1.0 };
    const HOST_BORE: SeatHost = SeatHost::Cylinder {
        r: 0.4,
        sigma: -1.0,
    };
    const HOST_CONE: SeatHost = SeatHost::Cone {
        r0: 0.5,
        dr: -0.25,
        h: 2.0,
        sigma: 1.0,
    };
    const HOST_POST: SeatHost = SeatHost::Cylinder {
        r: 0.05,
        sigma: 1.0,
    };

    const G_CYL: f64 = 0.010102051443364402;
    const G_SPH: f64 = 0.05278640450004207;
    const G_BORE: f64 = -0.01270166537925832;
    const G_CONE_UP: f64 = 0.014459153170617826;
    const G_CONE_DOWN: f64 = 0.01260350488516952;
    const INSET_CYL_ROLLED: f64 = 0.041742430504416006;

    #[track_caller]
    fn bits1(got: f64, want: f64) {
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "got {got:?} ({:#x}), want {want:?} ({:#x})",
            got.to_bits(),
            want.to_bits()
        );
    }

    /// A PLANE is the no-op arm, and it must exist: `g ≡ 0` for every boundary
    /// point, so a flat host never insets.
    #[test]
    fn seat_g_plane_is_zero() {
        bits1(seat_g(&SeatHost::Plane, 0.5, 0.1, 0.2).unwrap(), 0.0);
        bits1(seat_g(&SeatHost::Plane, 0.0, 9.0, -9.0).unwrap(), 0.0);
    }

    /// The cylinder sagitta `R − √(R² − x²)`, on the ACROSS-AXIS component
    /// only: `y` runs along the axis and cannot change the depth.
    #[test]
    fn seat_g_cylinder_is_the_sagitta() {
        bits1(seat_g(&HOST_CYL, 0.5, 0.1, 0.2).unwrap(), G_CYL);
        bits1(seat_g(&HOST_CYL, 0.5, 0.1, -7.0).unwrap(), G_CYL);
        bits1(seat_g(&HOST_CYL, 0.5, 0.0, 0.2).unwrap(), 0.0);
    }

    /// A sphere reads the WHOLE tangential offset, so a rectangle's corner
    /// radius decides it.
    #[test]
    fn seat_g_sphere_reads_both_offsets() {
        bits1(seat_g(&HOST_SPH, 0.5, 0.1, 0.2).unwrap(), G_SPH);
    }

    /// `σ = −1` on a bore: the boundary point is INSIDE the material, so `g` is
    /// negative and the maximum never lifts the seat.
    #[test]
    fn seat_g_bore_is_negative() {
        bits1(seat_g(&HOST_BORE, 0.5, 0.1, 0.2).unwrap(), G_BORE);
    }

    /// The cone's root, and the asymmetry that makes the corner rule matter:
    /// the corner UP the slope (where the cone is narrower) is deeper.
    #[test]
    fn seat_g_cone_varies_along_the_slope() {
        bits1(seat_g(&HOST_CONE, 0.5, 0.1, 0.2).unwrap(), G_CONE_UP);
        bits1(seat_g(&HOST_CONE, 0.5, 0.1, -0.2).unwrap(), G_CONE_DOWN);
        assert!(
            seat_g(&HOST_CONE, 0.5, 0.1, 0.2) > seat_g(&HOST_CONE, 0.5, 0.1, -0.2),
            "the corner rule only matters because the two differ"
        );
    }

    /// A cone with `dr == 0` IS a cylinder, and the closed form must reduce to
    /// the sagitta exactly — not approximately.
    #[test]
    fn seat_g_cone_reduces_to_the_cylinder_at_zero_taper() {
        let straight = SeatHost::Cone {
            r0: 0.5,
            dr: 0.0,
            h: 2.0,
            sigma: 1.0,
        };
        bits1(seat_g(&straight, 0.5, 0.1, 0.2).unwrap(), G_CYL);
    }

    /// W2: the ray misses the host. The test is the SIGN of the discriminant —
    /// exact, no epsilon — and a miss is `None`, not a clamped number.
    #[test]
    fn seat_g_misses_are_none() {
        assert_eq!(seat_g(&HOST_POST, 0.5, 0.1, 0.2), None);
        assert_eq!(seat_g(&HOST_SPH, 0.5, 0.6, 0.0), None);
        // exactly ON the silhouette still hits: the discriminant is 0.
        bits1(seat_g(&HOST_POST, 0.5, 0.05, 0.0).unwrap(), 0.05);
    }

    /// The inset over the four corners of an UNROLLED seat: the maximum is the
    /// across-axis sagitta on a cylinder, the corner-radius one on a sphere,
    /// and the up-slope root on a cone.
    #[test]
    fn seat_inset_takes_the_corner_maximum() {
        bits1(
            seat_inset(&HOST_CYL, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            G_CYL,
        );
        bits1(
            seat_inset(&HOST_SPH, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            G_SPH,
        );
        bits1(
            seat_inset(&HOST_CONE, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            G_CONE_UP,
        );
    }

    /// A quarter turn of the seat swaps which half-extent runs across the axis,
    /// so the inset follows `roll:` rather than the face's authoring order.
    #[test]
    fn seat_inset_follows_the_roll() {
        bits1(
            seat_inset(&HOST_CYL, 0.5, 0.1, 0.2, 0.0, -1.0, 1.0, 0.0),
            INSET_CYL_ROLLED,
        );
    }

    /// Three zeros with three different causes: a plane (`g ≡ 0`), a bore
    /// (every corner is inside the material), and W2 (no corner hits at all).
    /// All three return `+0.0`, so the seat matrix is untouched.
    #[test]
    fn seat_inset_zero_arms() {
        bits1(
            seat_inset(&SeatHost::Plane, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            0.0,
        );
        bits1(
            seat_inset(&HOST_BORE, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            0.0,
        );
        bits1(
            seat_inset(&HOST_POST, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            0.0,
        );
    }

    // ─────────────────── the seat inset, TIER 2 (opsem §5.4) ───────────────
    //
    // The same contract as tier 1: every literal is minted from the reference
    // (`aitna.bpy.chart.seat_inset` on a `("revolve", …)` descriptor) and
    // compared by BITS, and `aitna/bpy/test_eval.py::test_seat_inset_tier2`
    // pins the identical numbers, so one divergence reddens both suites.

    fn tier2_frustum() -> SeatHost {
        SeatHost::Revolve {
            pieces: vec![Piece::Line {
                a: [0.5, 0.0, 0.0],
                b: [0.34, 0.0, 0.9],
            }],
            sigma: 1.0,
            v0: 0.0,
            v1: 1.0,
        }
    }

    /// A meridian ARC centred ON the axis IS a sphere, so the tier-1 closed
    /// form is an independent answer for the bisection to hit.
    fn tier2_dome() -> SeatHost {
        SeatHost::Revolve {
            pieces: vec![Piece::Arc {
                center: [0.0, 0.0, 0.0],
                radius: 1.3,
                a0: 1.4,
                a1: 0.2,
                u: [0.0, 0.0, 1.0],
                v: [1.0, 0.0, 0.0],
            }],
            sigma: 1.0,
            v0: 0.0,
            v1: 1.0,
        }
    }

    fn tier2_bulge() -> SeatHost {
        SeatHost::Revolve {
            pieces: vec![Piece::Cubic {
                c0: [0.40, 0.0, 0.0],
                c1: [0.10, 0.0, 0.9],
                c2: [-0.18, 0.0, 0.0],
                c3: [0.0, 0.0, 0.0],
                end: [0.32, 0.0, 0.9],
            }],
            sigma: 1.0,
            v0: 0.0,
            v1: 1.0,
        }
    }

    /// A LINE candidate carrying the contact takes §5's cone form VERBATIM, so
    /// a revolve of one Line seats BIT-IDENTICALLY to the tier-1 cone.
    #[test]
    fn tier2_line_meridian_reduces_to_the_cone() {
        let host = tier2_frustum();
        let cone = SeatHost::Cone {
            r0: 0.5,
            dr: -0.16,
            h: 0.9,
            sigma: 1.0,
        };
        for v in [0.25, 0.5, 0.75] {
            bits1(
                seat_inset(&host, v, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
                seat_inset(&cone, v, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            );
        }
        bits1(
            seat_inset(&host, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            0.012995881249421078,
        );
    }

    /// The bisection on an ARC meridian must reach the tier-1 SPHERE form. The
    /// spec's bound is `(b − a)·2⁻⁶⁴`; the measured gap is the float floor.
    #[test]
    fn tier2_arc_meridian_meets_the_sphere_form() {
        let dome = tier2_dome();
        let sphere = SeatHost::Sphere { r: 1.3, sigma: 1.0 };
        for v in [0.3, 0.5, 0.7] {
            let got = seat_inset(&dome, v, 0.1, 0.15, 1.0, 0.0, 0.0, 1.0);
            let want = seat_inset(&sphere, v, 0.1, 0.15, 1.0, 0.0, 0.0, 1.0);
            assert!((got - want).abs() < 1e-15, "v={v}: {got:?} vs {want:?}");
        }
    }

    /// A CUBIC candidate, at the reference's bits.
    #[test]
    fn tier2_cubic_meridian_bisects_to_its_inset() {
        bits1(
            seat_inset(&tier2_bulge(), 0.5, 0.08, 0.12, 1.0, 0.0, 0.0, 1.0),
            0.01134943463054318,
        );
    }

    /// The gate. A window whose radius turns around declines to §E; the SAME
    /// meridian read through a narrow window still seats.
    #[test]
    fn tier2_gate_refuses_a_non_monotone_window() {
        let host = SeatHost::Revolve {
            pieces: vec![Piece::Cubic {
                c0: [0.40, 0.0, 0.0],
                c1: [0.30, 0.0, 0.9],
                c2: [-0.60, 0.0, 0.0],
                c3: [0.0, 0.0, 0.0],
                end: [0.40, 0.0, 0.9],
            }],
            sigma: 1.0,
            v0: 0.0,
            v1: 1.0,
        };
        bits1(seat_inset(&host, 0.5, 0.2, 0.2, 1.0, 0.0, 0.0, 1.0), 0.0);
        bits1(
            seat_inset(&host, 0.5, 0.05, 0.05, 1.0, 0.0, 0.0, 1.0),
            0.004578673309843528,
        );
    }

    /// MONOTONE is not enough: three Lines whose two junctions turn apart put a
    /// kink under an edge of `F`, where the four-corner rule would miss the
    /// maximum. The window that sees only ONE junction still seats.
    #[test]
    fn tier2_gate_refuses_a_non_convex_window() {
        let host = SeatHost::Revolve {
            pieces: vec![
                Piece::Line {
                    a: [0.5, 0.0, 0.0],
                    b: [0.4, 0.0, 0.5],
                },
                Piece::Line {
                    a: [0.4, 0.0, 0.5],
                    b: [0.36, 0.0, 1.0],
                },
                Piece::Line {
                    a: [0.36, 0.0, 1.0],
                    b: [0.2, 0.0, 1.5],
                },
            ],
            sigma: 1.0,
            v0: 0.0,
            v1: 1.0,
        };
        bits1(seat_inset(&host, 0.5, 0.4, 0.6, 1.0, 0.0, 0.0, 1.0), 0.0);
        bits1(
            seat_inset(&host, 0.5, 0.02, 0.03, 1.0, 0.0, 0.0, 1.0),
            0.0005291730483643487,
        );
    }

    /// W2 on a tier-2 host: a face far wider than the meridian drops every
    /// corner, and the body seats origin-at-frame.
    #[test]
    fn tier2_w2_drops_every_corner() {
        bits1(
            seat_inset(&tier2_frustum(), 0.5, 5.0, 0.2, 1.0, 0.0, 0.0, 1.0),
            0.0,
        );
    }

    /// The descriptor's two maps: a restriction re-windows by EXACT parameter,
    /// and a uniform scale carries `g`'s degree-1 homogeneity.
    #[test]
    fn tier2_descriptor_restriction_and_scale() {
        let full = tier2_frustum();
        let windowed = full.clone().restricted_v(0.25, 0.75);
        bits1(
            seat_inset(&windowed, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
            seat_inset(&full, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
        );
        bits1(
            seat_inset(&full.clone().scaled(2.0), 0.5, 0.2, 0.4, 1.0, 0.0, 0.0, 1.0),
            2.0 * seat_inset(&full, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0),
        );
    }

    /// `seat_g` has no tier-2 arm — a revolve host has no per-point closed form
    /// and must route through `seat_inset`'s shared contact and gate.
    #[test]
    fn tier2_has_no_per_point_closed_form() {
        assert_eq!(seat_g(&tier2_frustum(), 0.5, 0.1, 0.2), None);
    }

    // ─────────── the class a FIXED split — even K = 1024, even pole-splitting
    // — loses (RESEARCH.md "NO fixed sub-bracket count survives a steep
    // meridian" / "`tan(θ/2)` at a pole is a big float, not `±∞`"). The ray
    // sweeps a HYPERBOLOID about the axis, and its two branches cross a STEEP
    // meridian at nearly the same station; a fixed split reads the pair as
    // none and drops the whole inset. Every pin here matches
    // `aitna.bpy.test_eval.test_seat_inset_tier2` bit for bit.

    /// A steep rolled Cubic. The old `K = 16` split read this seat as `0.0`.
    #[test]
    fn tier2_steep_cubic_keeps_its_inset() {
        let host = SeatHost::Revolve {
            pieces: vec![Piece::Cubic {
                c0: [0.3737482819581889, 0.0, 0.0],
                c1: [-0.005028120611058229, 0.0, 1.8375723702279414],
                c2: [-0.00697194223830136, 0.0, -0.39115988181114986],
                c3: [0.0011594764415272518, 0.0, 0.0],
                end: [0.3629076955503565, 0.0, 1.4464124884167915],
            }],
            sigma: 1.0,
            v0: 0.0,
            v1: 1.0,
        };
        bits1(
            seat_inset(
                &host,
                0.6182733119872712,
                0.23906886906812616,
                0.29971110164355824,
                -0.8395263298895713,
                -0.5433190052097815,
                0.5433190052097815,
                -0.8395263298895713,
            ),
            0.31094776309163175,
        );
    }

    /// The SAME meridian with its `z` coefficients scaled ×16 — this seat
    /// defeated `K = 1024` as well, so no fixed count is enough.
    #[test]
    fn tier2_steeper_cubic_keeps_its_inset() {
        let host = SeatHost::Revolve {
            pieces: vec![Piece::Cubic {
                c0: [0.3737482819581889, 0.0, 0.0],
                c1: [-0.005028120611058229, 0.0, 16.0 * 1.8375723702279414],
                c2: [-0.00697194223830136, 0.0, 16.0 * -0.39115988181114986],
                c3: [0.0011594764415272518, 0.0, 0.0],
                end: [0.3629076955503565, 0.0, 16.0 * 1.4464124884167915],
            }],
            sigma: 1.0,
            v0: 0.0,
            v1: 1.0,
        };
        bits1(
            seat_inset(
                &host,
                0.6182733119872712,
                0.23906886906812616,
                0.29971110164355824,
                -0.8395263298895713,
                -0.5433190052097815,
                0.5433190052097815,
                -0.8395263298895713,
            ),
            0.30583744713909705,
        );
    }

    /// An Arc window that STRADDLES the `tan(θ/2)` pole at `θ = π`. The
    /// pole-splitting draft read this seat as `0.0`.
    #[test]
    fn tier2_arc_window_straddling_the_pole_keeps_its_inset() {
        let host = SeatHost::Revolve {
            pieces: vec![Piece::Arc {
                center: [0.17258258018427888, 0.0, 0.4356747269702833],
                radius: 0.5342465445483437,
                a0: 2.554157246720745,
                a1: 4.295464791234936,
                u: [0.0, 0.0, 1.0],
                v: [1.0, 0.0, 0.0],
            }],
            sigma: -1.0,
            v0: 0.0,
            v1: 1.0,
        };
        bits1(
            seat_inset(
                &host,
                0.9010707813721878,
                0.35129380630789375,
                0.23819819649220256,
                -0.3327938363946636,
                0.9429996089382656,
                -0.9429996089382656,
                -0.3327938363946636,
            ),
            0.1875400269532731,
        );
    }

    /// A zero inset returns the mate matrix ITSELF — the same object bits — so
    /// every seat the law declines to deepen keeps its pre-§D wire.
    #[test]
    fn seat_push_is_inert_at_zero() {
        let m = frame_mat(&TGT_FRAME);
        bits_mat(&seat_push(m, [0.0, 0.0, 1.0], 0.0), frame_mat(&TGT_FRAME).m);
    }

    /// End to end, on the `seat_inset_probe` fixture's cylinder row: a REGION
    /// `by:` handle mates AND insets, and the translation column carries
    /// `0.52 − sagitta` — the byte the golden pins.
    #[test]
    fn attach_mat_insets_a_region_port_on_a_cylinder() {
        let src = SourceHandle::Region {
            frame: Frame {
                origin: [0.0, 0.0, -0.02],
                normal: [0.0, 0.0, -1.0],
                up: [0.0, -1.0, 0.0],
                right: [1.0, 0.0, 0.0],
            },
            w_u: 0.1,
            w_v: 0.2,
            flat: true,
        };
        let host = MateTarget::Surface(Some(SurfaceSample {
            origin: [0.5, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
            t_u: [0.0, 1.0, 0.0],
            t_v: [0.0, 0.0, 1.0],
            seat: Some(HOST_CYL),
            v: 0.5,
        }));
        let m = attach_mat(Some(&src), &host, None, false, no_relief).unwrap();
        bits1(m.m[3], 0.5098979485566356);
        // a face that is NOT flat has no rectangle to maximise over: same mate,
        // no inset.
        let curved = SourceHandle::Region {
            frame: Frame {
                origin: [0.0, 0.0, -0.02],
                normal: [0.0, 0.0, -1.0],
                up: [0.0, -1.0, 0.0],
                right: [1.0, 0.0, 0.0],
            },
            w_u: 0.1,
            w_v: 0.2,
            flat: false,
        };
        let m2 = attach_mat(Some(&curved), &host, None, false, no_relief).unwrap();
        bits1(m2.m[3], 0.52);
    }
}
