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
//! The arithmetic of ONE piece is in the crate `aitna-measure`. This module reads whole paths.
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

use crate::geo::{Curve, Geo, Piece};
use aitna_measure::curve as measure;
pub(crate) use aitna_measure::curve::gl5;
use crate::mat4::{DirLaw, Mat4, Vec3};
use crate::pathmath::neumaier_sum;
use crate::vecnorm::{dist3, vector_norm};

// --------------------------------------------------------------------------- //
//  Normative constants                                                        //
// --------------------------------------------------------------------------- //

/// A matrix counts as a SIMILARITY when its three linear columns are equal in
/// norm and pairwise orthogonal to this RELATIVE tolerance — normative,
/// shared with the Python reference.
pub const SIMILARITY_REL: f64 = 1e-9;

/// The closed-path predicate, shared verbatim with `pathmath::sample_polyline`.
pub const CLOSED_EPS: f64 = 1e-9;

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

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// --------------------------------------------------------------------------- //
//  Point / derivative on ONE piece                                            //
// --------------------------------------------------------------------------- //

impl From<&Piece> for measure::Piece {
    fn from(pc: &Piece) -> measure::Piece {
        match *pc {
            Piece::Line { a, b } => measure::Piece::Line { a, b },
            Piece::Arc { center, radius, a0, a1, u, v } => measure::Piece::Arc { center, radius, a0, a1, u, v },
            Piece::QuadBez { p0, p1, p2 } => measure::Piece::QuadBez { p0, p1, p2 },
            Piece::Cubic { c0, c1, c2, c3, end } => measure::Piece::Cubic { c0, c1, c2, c3, end },
        }
    }
}

impl From<measure::Piece> for Piece {
    fn from(pc: measure::Piece) -> Piece {
        match pc {
            measure::Piece::Line { a, b } => Piece::Line { a, b },
            measure::Piece::Arc { center, radius, a0, a1, u, v } => Piece::Arc { center, radius, a0, a1, u, v },
            measure::Piece::QuadBez { p0, p1, p2 } => Piece::QuadBez { p0, p1, p2 },
            measure::Piece::Cubic { c0, c1, c2, c3, end } => Piece::Cubic { c0, c1, c2, c3, end },
        }
    }
}

pub fn piece_start(pc: &Piece) -> Vec3 {
    piece_point(pc, 0.0)
}

pub fn piece_end(pc: &Piece) -> Vec3 {
    piece_point(pc, 1.0)
}

/// [`measure::point`].
pub fn piece_point(pc: &Piece, t: f64) -> Vec3 {
    measure::point(&pc.into(), t)
}

/// [`measure::derivative`].
pub fn piece_deriv(pc: &Piece, t: f64) -> Vec3 {
    measure::derivative(&pc.into(), t)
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
    sample_steps(pieces, &pieces.iter().map(canonical_steps).collect::<Vec<_>>())
}

/// [`sample_pieces`] with `steps[i]` steps for the piece `i`.
pub fn sample_steps(pieces: &[Piece], steps: &[usize]) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::new();
    for (j, (pc, &n)) in pieces.iter().zip(steps).enumerate() {
        let s = sample_piece(pc, n);
        out.extend(if j == 0 { &s[..] } else { &s[1..] });
    }
    out
}

/// The path `pieces` with an arc of the radius `r` at each corner (`sweep(…, corner: fillet(r))`,
/// `rounded.py`). The arc touches the two legs at `r·tan(θ/2)` from the corner, where `θ` is the turn
/// there. A closed path with a corner at its seam starts at the end of that arc. The error names a
/// corner where the arc does not fit.
pub fn rounded(pieces: &[Piece], r: f64) -> Result<Vec<Piece>, String> {
    use crate::{normal_field as nf, sweep_law::place};
    if !(r.is_finite() && r > 0.0) {
        return Err(format!("the radius of `corner: fillet(r)` must be more than 0, not {r}"));
    }
    let (n, mut at, mut starts) = (pieces.len(), 0, std::collections::HashMap::new());
    for (i, pc) in pieces.iter().enumerate() {
        starts.insert(at, i);
        at += canonical_steps(pc);
    }
    let pts = sample_pieces(pieces);
    let mut legs: Vec<[Vec3; 2]> = pieces.iter().map(|pc| [piece_start(pc), piece_end(pc)]).collect();
    let line = |i: usize| matches!(pieces[i], Piece::Line { .. });
    struct Corner {
        at: Vec3,
        t: [Vec3; 2],
        turn: f64,
        trim: f64,
    }
    let mut arcs = std::collections::BTreeMap::new();
    for (k, t0, t1) in crate::frame_law::corners(&pts, &crate::shade::path_sides(pieces, &pts)) {
        let i = starts.get(&k).copied().filter(|&i| line((i + n - 1) % n) && line(i)).ok_or_else(|| {
            format!(
                "`corner: fillet(r)` rounds a corner between two straight legs, and the corner at ({}) has a \
                 curve beside it. Draw the arc in the path itself",
                place(&pts[k])
            )
        })?;
        let turn = libm::atan2(norm3(nf::cross(t0, t1)), dot(t0, t1));
        let trim = r * libm::sin(turn / 2.0) / libm::cos(turn / 2.0).max(1e-12);
        arcs.insert(i, Corner { at: pts[k], t: [t0, t1], turn, trim });
    }
    for (i, pc) in pieces.iter().enumerate() {
        let cut: Vec<&Corner> = [i, i + 1].iter().filter_map(|j| arcs.get(&(j % n))).collect();
        let need: f64 = cut.iter().map(|c| c.trim).sum();
        let long = if cut.is_empty() { 0.0 } else { piece_length(pc) };
        if need > long * (1.0 + 1e-9) {
            return Err(format!(
                "`corner: fillet({r})` does not fit at the corner ({}) of the rail: the arcs need {} of the leg \
                 beside it, which is {} long. Make the radius smaller, or the leg longer",
                place(&cut[0].at),
                place(&[need]),
                place(&[long])
            ));
        }
    }
    let mut round = std::collections::HashMap::new();
    for (&i, c) in &arcs {
        let [t0, t1] = c.t;
        let a: Vec3 = std::array::from_fn(|k| c.at[k] - c.trim * t0[k]);
        legs[(i + n - 1) % n][1] = a;
        legs[i][0] = std::array::from_fn(|k| c.at[k] + c.trim * t1[k]);
        let d = dot(t0, t1);
        let side = nf::unit(std::array::from_fn(|k| t1[k] - t0[k] * d));
        round.insert(i, Piece::Arc {
            center: std::array::from_fn(|k| a[k] + r * side[k]),
            radius: r,
            a0: 0.0,
            a1: c.turn,
            u: side.map(|c| -c),
            v: t0,
        });
    }
    let mut out = Vec::new();
    for (i, (pc, [a, b])) in pieces.iter().zip(legs).enumerate() {
        out.extend(round.get(&i).filter(|_| i > 0).cloned());
        if !line(i) {
            out.push(pc.clone());
        } else if crate::vecnorm::dist3(a, b) > 1e-9 * piece_length(pc) {
            out.push(Piece::Line { a, b });
        }
    }
    out.extend(round.remove(&0));
    Ok(out)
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

/// [`measure::length`].
pub fn piece_length(pc: &Piece) -> f64 {
    measure::length(&pc.into())
}

/// [`measure::partial_length`].
pub fn piece_partial_length(pc: &Piece, t: f64) -> f64 {
    measure::partial_length(&pc.into(), t)
}

/// [`measure::at_length`].
pub fn piece_invert(pc: &Piece, s: f64, length: f64) -> f64 {
    measure::at_length(&pc.into(), s, length)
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

/// [`measure::part`].
pub(crate) fn sub_piece(pc: &Piece, t0: f64, t1: f64) -> Piece {
    measure::part(&pc.into(), t0, t1).into()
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
    cands.extend(piece_stationary(pc, n));
    let vals: Vec<f64> = cands.into_iter().map(f).collect();
    let lo = vals.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    (lo, hi)
}

/// The `t` inside `(0, 1)` where `n·p(t)` is stationary.
pub fn piece_stationary(pc: &Piece, n: Vec3) -> Vec<f64> {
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

impl Geo {
    /// The CURVED paths of this value, for `PartNode::curves`. A path whose
    /// pieces are all lines is the polyline its points state, so it is left out.
    pub fn curves(&mut self) -> Vec<Curve> {
        let mut out: Vec<Curve> = Vec::new();
        let mut stack = vec![self];
        while let Some(g) = stack.pop() {
            if let Geo::Path { pts, pieces, .. } = g {
                if pieces.iter().all(|p| matches!(p, Piece::Line { .. })) {
                    continue;
                }
                let sampled = sample_pieces(pieces);
                let same = serde_json::from_value::<Vec<[f64; 3]>>(pts.clone())
                    .is_ok_and(|p| p == sampled);
                if same && !out.iter().any(|c| c.pts == sampled) {
                    out.push(Curve { pts: sampled, pieces: pieces.clone() });
                }
                continue;
            }
            stack.extend(g.children_mut());
        }
        out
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
