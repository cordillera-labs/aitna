//! The section correspondence of `loft` — the twin of `aitna/bpy/loft.py`.
//!
//! The first part is `loft(a, b)`. The last part, "Three or more sections", is
//! `loft([a, b, c, …])`: the matched exact curves, the surface and its mesh.
//!
//! A loft is the ruled surface `S(u, v) = (1 − v)·C_a(u) + v·C_b(u)`. It depends
//! on which point of section `b` goes with which point of section `a`. This
//! module is the ONE place that decides that, and both readers use it: the
//! realizer (`realize::bm_loft`) builds one quad between two consecutive pairs,
//! and the chart (`chart::loft_ribbon`) interpolates inside the same two pairs.
//! So a mark on a loft cannot leave the mesh (op-sem §3.4, "Which points of two
//! loft sections correspond"). The arithmetic order follows the Python text.
//!
//! A section is `(pieces, mat)`: exact curve pieces and the transform above them,
//! the pair [`crate::chart::geo_path_pieces`] returns.

use crate::curve;
use crate::geo::{Geo, Piece};
use crate::mat4::{Mat4, Vec3};
use crate::pathmath::neumaier_sum;
use crate::sem::ordinal;
use crate::shade::{add, cross, dot, sub, unit};
use crate::vecnorm::dist3;

/// Two joints whose arc-length fractions differ by less than this are ONE joint.
const JOINT_EPS: f64 = 1e-9;
/// The threshold of `chart::closed_loop3`.
const CLOSED_EPS: f64 = 1e-6;

pub const TOPOLOGY_MSG: &str = "E-CAP: loft profiles must agree topologically: all open \
     Paths or all closed loops — can't loft a closed loop to an open curve (§9.4)";
pub const POINTS_MSG: &str = "E-CAP: both `loft` profiles collapse to a point, so there is \
     no surface between them";

pub fn no_outline_msg(which: &str) -> String {
    format!(
        "E-CAP: the {which} `loft` profile has no outline to loft — a profile is a Path \
         (`polyline`, `arc`, `circle`, …) or a flat region (`disc`, `quad`, …)"
    )
}

pub fn short_ring_msg(which: &str) -> String {
    format!(
        "E-CAP: the {which} `loft` profile is a closed loop with fewer than 3 distinct \
         points, so it bounds no wall"
    )
}

pub type Section = (Vec<Piece>, Mat4);
/// One sample of section `a` and the sample of section `b` that goes with it.
pub type Pair = (Vec3, Vec3);

/// A sampled polyline as pieces: one `Line` for each span.
pub fn lines(pts: &[Vec3]) -> Vec<Piece> {
    pts.windows(2).map(|w| Piece::Line { a: w[0], b: w[1] }).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Open,
    Closed,
    Point,
}

/// The kind of one sampled section.
pub fn kind(pts: &[Vec3]) -> Kind {
    if pts.iter().all(|&p| dist3(pts[0], p) < CLOSED_EPS) {
        Kind::Point
    } else if pts.len() >= 3 && dist3(pts[0], pts[pts.len() - 1]) < CLOSED_EPS {
        Kind::Closed
    } else {
        Kind::Open
    }
}

/// `Open` or `Closed` for two sampled sections. A section that collapses to a
/// point fits either one. `Err` when the sections do not agree.
pub fn topology(a: &[Vec3], b: &[Vec3]) -> Result<Kind, &'static str> {
    match (kind(a), kind(b)) {
        (Kind::Point, Kind::Point) => Err(POINTS_MSG),
        (Kind::Point, k) | (k, Kind::Point) => Ok(k),
        (ka, kb) if ka == kb => Ok(ka),
        _ => Err(TOPOLOGY_MSG),
    }
}

// --------------------------------------------------------------------------- //
//  Open sections                                                              //
// --------------------------------------------------------------------------- //

/// The arc-length read of one section: the joint fractions, and the piece
/// parameter at a fraction. When the exact read is refused (a curved piece under
/// a non-uniform scale, §3.7.1) it measures the canonical samples instead.
struct Measure<'a> {
    pieces: &'a [Piece],
    /// `Some(similarity scale)` when the exact read is allowed.
    exact: Option<Option<f64>>,
    runs: Vec<Vec<f64>>,
    lens: Vec<f64>,
    total: f64,
    start: Vec<f64>,
    /// The fraction where piece `j` ends; the last one is 1 by definition.
    end: Vec<f64>,
}

impl<'a> Measure<'a> {
    fn new(sec: &'a Section) -> Self {
        let (pieces, mat) = (&sec.0[..], &sec.1);
        let exact = curve::exact_read(Some(sec.clone())).map(|(_, _, s)| s);
        let mut runs = Vec::new();
        let lens: Vec<f64> = match exact {
            Some(s) => curve::piece_lengths(pieces, mat, s),
            None => {
                for pc in pieces {
                    let s: Vec<Vec3> = curve::sample_piece(pc, curve::canonical_steps(pc))
                        .into_iter()
                        .map(|p| mat.xform_point(p))
                        .collect();
                    runs.push(s.windows(2).map(|w| dist3(w[0], w[1])).collect::<Vec<f64>>());
                }
                runs.iter().map(|r| neumaier_sum(r.iter().copied())).collect()
            }
        };
        let total = neumaier_sum(lens.iter().copied());
        let n = lens.len();
        let mut start = Vec::with_capacity(n);
        let mut acc = 0.0;
        for d in &lens {
            start.push(acc);
            acc += d;
        }
        let end = (0..n)
            .map(|j| {
                if j + 1 == n {
                    1.0
                } else if total > 0.0 {
                    (start[j] + lens[j]) / total
                } else {
                    (j + 1) as f64 / n as f64
                }
            })
            .collect();
        Measure { pieces, exact, runs, lens, total, start, end }
    }

    /// The own parameter of piece `j` at arc-length fraction `frac`.
    fn param(&self, j: usize, frac: f64) -> f64 {
        let d = self.lens[j];
        if d <= 0.0 {
            return 0.0;
        }
        let s = (frac * self.total - self.start[j]).min(d).max(0.0);
        match self.exact {
            Some(None) | Some(Some(0.0)) => curve::piece_invert(&self.pieces[j], s, d),
            Some(Some(k)) => curve::piece_invert(&self.pieces[j], s / k, d / k),
            None => {
                let run = &self.runs[j];
                let mut acc = 0.0;
                for (i, &e) in run.iter().enumerate() {
                    if acc + e >= s {
                        let f = if e > 0.0 { (s - acc) / e } else { 0.0 };
                        return (i as f64 + f) / run.len() as f64;
                    }
                    acc += e;
                }
                1.0
            }
        }
    }
}

/// On one span, piece `j` of a section runs from `t0` to `t1` of its own
/// parameter.
type Run = (usize, f64, f64);

fn spans(a: &Section, b: &Section) -> Vec<(Run, Run)> {
    let (na, nb) = (a.0.len(), b.0.len());
    if na == nb {
        return (0..na).map(|j| ((j, 0.0, 1.0), (j, 0.0, 1.0))).collect();
    }
    let (ma, mb) = (Measure::new(a), Measure::new(b));
    let mut out = Vec::new();
    let (mut ja, mut jb, mut ta, mut tb) = (0usize, 0usize, 0.0f64, 0.0f64);
    while ja < na && jb < nb {
        let (ea, eb) = (ma.end[ja], mb.end[jb]);
        if (ea - eb).abs() <= JOINT_EPS {
            out.push(((ja, ta, 1.0), (jb, tb, 1.0)));
            (ja, jb, ta, tb) = (ja + 1, jb + 1, 0.0, 0.0);
        } else if ea < eb {
            let t = tb.max(mb.param(jb, ea));
            out.push(((ja, ta, 1.0), (jb, tb, t)));
            (ja, ta, tb) = (ja + 1, 0.0, t);
        } else {
            let t = ta.max(ma.param(ja, eb));
            out.push(((ja, ta, t), (jb, tb, 1.0)));
            (jb, tb, ta) = (jb + 1, 0.0, t);
        }
    }
    out
}

fn sub_steps(pc: &Piece, (_, t0, t1): Run) -> usize {
    let n = curve::canonical_steps(pc) as f64;
    ((n * (t1 - t0) - 1e-9).ceil() as usize).max(1)
}

fn sample(sec: &Section, (j, t0, t1): Run, n: usize) -> Vec<Vec3> {
    let pc = &sec.0[j];
    let pts = if t0 == 0.0 && t1 == 1.0 {
        curve::sample_piece(pc, n)
    } else {
        (0..=n)
            .map(|i| {
                let t = if i == n { t1 } else { t0 + (t1 - t0) * (i as f64 / n as f64) };
                curve::piece_point(pc, t)
            })
            .collect()
    };
    pts.into_iter().map(|p| sec.1.xform_point(p)).collect()
}

/// Each matched span of two OPEN sections and its sample count. A span takes the
/// larger count of its two pieces, so neither curve loses a sample.
fn runs(a: &Section, b: &Section) -> Vec<(Run, Run, usize)> {
    spans(a, b)
        .into_iter()
        .map(|(ra, rb)| (ra, rb, sub_steps(&a.0[ra.0], ra).max(sub_steps(&b.0[rb.0], rb))))
        .collect()
}

/// The paired samples of two OPEN sections, in section order.
pub fn sheet_pairs(a: &Section, b: &Section) -> Vec<Pair> {
    let mut out: Vec<Pair> = Vec::new();
    for (ra, rb, n) in runs(a, b) {
        let skip = usize::from(!out.is_empty());
        out.extend(sample(a, ra, n).into_iter().zip(sample(b, rb, n)).skip(skip));
    }
    out
}

/// The section tangents of one step of [`sheet_pairs`], at its two ends: those of
/// `a`, then those of `b`.
pub type StepSides = ((Vec3, Vec3), (Vec3, Vec3));

/// The section tangents at the two ends of each step of [`sample`]. A zero
/// derivative takes the chord.
fn tangents(sec: &Section, (j, t0, t1): Run, n: usize) -> Vec<(Vec3, Vec3)> {
    let (o, pts) = (sec.1.xform_point([0.0; 3]), sample(sec, (j, t0, t1), n));
    (0..n)
        .map(|i| {
            let c = unit(sub(pts[i + 1], pts[i]));
            let at = |k: usize| {
                let t = if k == n { t1 } else { t0 + (t1 - t0) * (k as f64 / n as f64) };
                let d = unit(sub(sec.1.xform_point(curve::piece_deriv(&sec.0[j], t)), o));
                if dot(d, c) > 0.0 { d } else { c }
            };
            (at(i), at(i + 1))
        })
        .collect()
}

/// For each step of [`sheet_pairs`], the tangents of both sections at its two ends.
/// The shading normal reads them.
pub fn sheet_sides(a: &Section, b: &Section) -> Vec<StepSides> {
    runs(a, b)
        .into_iter()
        .flat_map(|(ra, rb, n)| tangents(a, ra, n).into_iter().zip(tangents(b, rb, n)))
        .collect()
}

// --------------------------------------------------------------------------- //
//  Closed sections                                                            //
// --------------------------------------------------------------------------- //

/// The paired samples of two CLOSED sections, or `None` when sample `i` of `a`
/// does not go with sample `i` of `b`.
///
/// The realizer aligns two rings before it joins them (`realize::bridge_rings`):
/// it takes the start point and the direction of `b` that give the smallest sum
/// of squared distances. The chart has no realized mesh, so it accepts only the
/// case where that alignment changes nothing.
pub fn ring_pairs(a: &[Vec3], b: &[Vec3]) -> Option<Vec<Pair>> {
    if a.len() != b.len() {
        return None;
    }
    let n = a.len() - 1; // drop the repeated closing point
    let cost = |off: usize, rev: bool| -> f64 {
        let mut acc = 0.0;
        for (k, p) in a[..n].iter().enumerate() {
            let q = b[(if rev { n - k } else { k } + off) % n];
            acc += (p[0] - q[0]) * (p[0] - q[0])
                + (p[1] - q[1]) * (p[1] - q[1])
                + (p[2] - q[2]) * (p[2] - q[2]);
        }
        acc
    };
    let lim = cost(0, false) * (1.0 - 1e-9);
    for rev in [false, true] {
        if (0..n).any(|off| cost(off, rev) < lim) {
            return None;
        }
    }
    Some(a.iter().copied().zip(b.iter().copied()).collect())
}

// --------------------------------------------------------------------------- //
//  The chart's walk                                                           //
// --------------------------------------------------------------------------- //

/// `u` → the pair of section points, on the pairs above. `u` is the arc-length
/// fraction of the FIRST section (of the second one when the first is a point).
/// Same walk as [`crate::pathmath::sample_polyline`]: a closed section wraps
/// `u`, an open one clamps it.
pub struct Walk {
    pairs: Vec<Pair>,
    lens: Vec<f64>,
    total: f64,
    closed: bool,
}

impl Walk {
    pub fn new(pairs: Vec<Pair>) -> Self {
        let read = |first: bool| {
            let pts: Vec<Vec3> =
                pairs.iter().map(|p| if first { p.0 } else { p.1 }).collect();
            let lens: Vec<f64> = pts.windows(2).map(|w| dist3(w[0], w[1])).collect();
            let total = neumaier_sum(lens.iter().copied());
            (lens, total, dist3(pts[0], pts[pts.len() - 1]) < 1e-9)
        };
        let mut got = read(true);
        if got.1 <= 0.0 {
            got = read(false);
        }
        let (lens, total, closed) = got;
        Walk { pairs, lens, total, closed }
    }

    pub fn at(&self, u: f64) -> Pair {
        let u = if self.closed { u.rem_euclid(1.0) } else { u.clamp(0.0, 1.0) };
        let target = u * self.total;
        let mut acc = 0.0;
        for (i, &d) in self.lens.iter().enumerate() {
            if acc + d >= target {
                let f = if d > 1e-12 { (target - acc) / d } else { 0.0 };
                let ((a0, b0), (a1, b1)) = (self.pairs[i], self.pairs[i + 1]);
                let mix = |p: Vec3, q: Vec3| -> Vec3 {
                    std::array::from_fn(|k| p[k] + (q[k] - p[k]) * f)
                };
                return (mix(a0, a1), mix(b0, b1));
            }
            acc += d;
        }
        self.pairs[self.pairs.len() - 1]
    }
}

// --------------------------------------------------------------------------- //
//  Three or more sections (op-sem §3.4, "A loft through three or more          //
//  sections")                                                                  //
// --------------------------------------------------------------------------- //
//
// [`matched`] runs ONCE, in the evaluator. It gives one list of exact pieces for
// each section, in the frame of the loft, and every list has the same length: piece
// `j` of one section goes with piece `j` of the next one, each by its own parameter.
// The IR node `LoftN` carries these lists, so the realizer, the chart, the shading
// normal and a reader of the wire need no arc length.

/// Mesh steps between two sections: `catmull`'s own count.
const STEPS: usize = 10;
/// The sin² of the angle below which two tangents give no normal.
const SINGULAR: f64 = 1e-18;
/// How far, toward the middle of its cell, a normal then reads.
const NUDGE: f64 = 1e-3;

const NO_SURFACE_MSG: &str = "E-CAP: every `loft` profile collapses to a point, so there is \
     no surface between them";

fn no_exact_outline_msg(i: usize) -> String {
    format!(
        "E-CAP: the {} `loft` profile has no exact outline — a loft through three or more \
         sections takes a Path, a `disc`, `quad`, `ngon`, `polygon` or `sector`, moved, \
         turned or scaled. A region with a hole, a boolean of regions and a region with \
         rounded corners are not supported",
        ordinal(i)
    )
}

fn turned_msg(i: usize) -> String {
    format!(
        "E-CAP: the {} and the {} `loft` profiles are closed loops whose start points or \
         directions do not agree, so the wall between them would twist — a loft through \
         three or more sections joins start to start (`disc` and `circle` start at angle 0, \
         `quad` and `rect` at the corner (-w/2, -h/2)). Turn one profile with `rotz`, or \
         draw both in one direction",
        ordinal(i),
        ordinal(i + 1)
    )
}

/// The part of one piece from `t0` to `t1`, as a piece with its own `[0, 1]`.
fn sub_piece(pc: &Piece, t0: f64, t1: f64) -> Piece {
    if t0 == 0.0 && t1 == 1.0 {
        return pc.clone();
    }
    let (p, q) = (curve::piece_point(pc, t0), curve::piece_point(pc, t1));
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
            let d = curve::piece_deriv(pc, t0);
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

/// The pieces in the frame of the loft. Every kind is closed under an affine map
/// here: an `Arc` that becomes an ellipse keeps its angles, and its `u` and `v` are
/// then neither unit nor perpendicular.
fn baked(pieces: &[Piece], mat: &Mat4) -> Vec<Piece> {
    if let Some(out) = curve::transform_pieces(pieces, mat) {
        return out;
    }
    let o = mat.xform_point([0.0; 3]);
    let (point, dir) = (|p: Vec3| mat.xform_point(p), |v: Vec3| sub(mat.xform_point(v), o));
    pieces
        .iter()
        .map(|pc| match pc {
            Piece::Line { a, b } => Piece::Line { a: point(*a), b: point(*b) },
            Piece::Arc { center, radius, a0, a1, u, v } => Piece::Arc {
                center: point(*center),
                radius: *radius,
                a0: *a0,
                a1: *a1,
                u: dir(*u),
                v: dir(*v),
            },
            Piece::QuadBez { p0, p1, p2 } => {
                Piece::QuadBez { p0: point(*p0), p1: point(*p1), p2: point(*p2) }
            }
            Piece::Cubic { c0, c1, c2, c3, end } => Piece::Cubic {
                c0: point(*c0),
                c1: dir(*c1),
                c2: dir(*c2),
                c3: dir(*c3),
                end: point(*end),
            },
        })
        .collect()
}

/// The pieces of each section after each one is split at the arc-length fractions of
/// the joints of all the others. Equal piece counts are not split.
fn split(secs: &[Section]) -> Vec<Vec<Piece>> {
    if secs.iter().all(|s| s.0.len() == secs[0].0.len()) {
        return secs.iter().map(|s| s.0.clone()).collect();
    }
    let ms: Vec<Measure> = secs.iter().map(Measure::new).collect();
    // (piece, own parameter) of each walk
    let mut at = vec![(0usize, 0.0f64); secs.len()];
    let mut out = vec![Vec::new(); secs.len()];
    while at.iter().zip(&ms).all(|(a, m)| a.0 < m.end.len()) {
        let e = at.iter().zip(&ms).map(|(a, m)| m.end[a.0]).fold(f64::INFINITY, f64::min);
        for ((a, m), pieces) in at.iter_mut().zip(&ms).zip(&mut out) {
            let (j, t) = *a;
            if m.end[j] - e <= JOINT_EPS {
                pieces.push(sub_piece(&m.pieces[j], t, 1.0));
                *a = (j + 1, 0.0);
            } else {
                let t1 = t.max(m.param(j, e));
                pieces.push(sub_piece(&m.pieces[j], t, t1));
                *a = (j, t1);
            }
        }
    }
    out
}

fn span_steps(curves: &[Vec<Piece>]) -> Vec<usize> {
    (0..curves[0].len())
        .map(|j| curves.iter().map(|c| curve::canonical_steps(&c[j])).max().unwrap_or(1))
        .collect()
}

/// The samples of every section, with ONE count for each matched span: sample `k` of
/// one section goes with sample `k` of the next one.
pub fn section_samples(curves: &[Vec<Piece>]) -> Vec<Vec<Vec3>> {
    let steps = span_steps(curves);
    let row = |c: &Vec<Piece>| {
        let mut out: Vec<Vec3> = Vec::new();
        for (pc, &n) in c.iter().zip(&steps) {
            let skip = usize::from(!out.is_empty());
            out.extend(curve::sample_piece(pc, n).into_iter().skip(skip));
        }
        out
    };
    curves.iter().map(row).collect()
}

/// Do two closed rings of samples fit better from another start point, or in the
/// other direction? A start is a joint of the sections or a quarter of the ring.
fn turned(p: &[Vec3], q: &[Vec3], joints: &[usize]) -> bool {
    let n = p.len() - 1; // drop the repeated closing point
    let cost = |off: usize, rev: bool| -> f64 {
        let mut acc = 0.0;
        for (k, a) in p[..n].iter().enumerate() {
            let b = q[(if rev { n - k } else { k } + off) % n];
            acc += (a[0] - b[0]) * (a[0] - b[0])
                + (a[1] - b[1]) * (a[1] - b[1])
                + (a[2] - b[2]) * (a[2] - b[2]);
        }
        acc
    };
    let lim = cost(0, false) * (1.0 - 1e-9);
    let quarters = (0..4).map(|i| n * i / 4);
    joints.iter().copied().chain(quarters).any(|o| cost(o, false) < lim || cost(o, true) < lim)
}

/// The matched pieces of three or more sections, in the frame of the loft. `secs`
/// holds `None` for a profile with no exact outline. `Err` when no surface joins them.
pub fn matched(secs: Vec<Option<Section>>) -> Result<Vec<Vec<Piece>>, String> {
    let secs = secs
        .into_iter()
        .enumerate()
        .map(|(i, s)| s.ok_or_else(|| no_exact_outline_msg(i)))
        .collect::<Result<Vec<Section>, String>>()?;
    let curves: Vec<Vec<Piece>> =
        split(&secs).iter().zip(&secs).map(|(p, s)| baked(p, &s.1)).collect();
    let rows = section_samples(&curves);
    let kinds: Vec<Kind> = rows.iter().map(|r| kind(r)).collect();
    let has = |k: Kind| kinds.contains(&k);
    if kinds.iter().all(|k| *k == Kind::Point) {
        return Err(NO_SURFACE_MSG.into());
    }
    if has(Kind::Open) && has(Kind::Closed) {
        return Err(TOPOLOGY_MSG.into());
    }
    if has(Kind::Closed) {
        for (i, r) in rows.iter().enumerate() {
            let mut seen: Vec<Vec3> = Vec::new();
            for p in &r[..r.len() - 1] {
                if seen.len() < 3 && !seen.contains(p) {
                    seen.push(*p);
                }
            }
            if kinds[i] == Kind::Closed && seen.len() < 3 {
                return Err(short_ring_msg(&ordinal(i)));
            }
        }
        let mut joints = Vec::new();
        let mut at = 0;
        for m in span_steps(&curves) {
            joints.push(at);
            at += m;
        }
        for i in 0..rows.len() - 1 {
            if !kinds[i..i + 2].contains(&Kind::Point) && turned(&rows[i], &rows[i + 1], &joints) {
                return Err(turned_msg(i));
            }
        }
    }
    Ok(curves)
}

/// The weights of the outer sections and of the next one, at parameter `s`; the
/// weight of the section itself is what is left of 1.
fn weights(s: f64) -> [f64; 3] {
    let (s2, s3) = (s * s, s * s * s);
    [
        0.5 * (-s + 2.0 * s2 - s3),
        0.5 * (s + 4.0 * s2 - 3.0 * s3),
        0.5 * (-s2 + s3),
    ]
}

/// `w · (p − a)` over the three other sections, summed left to right.
fn lean(ps: &[Vec3], i: usize, w: [f64; 3]) -> Vec3 {
    let (a, p, b, q) = (ps[i], ps[i.saturating_sub(1)], ps[i + 1], ps[(i + 2).min(ps.len() - 1)]);
    std::array::from_fn(|k| w[0] * (p[k] - a[k]) + w[1] * (b[k] - a[k]) + w[2] * (q[k] - a[k]))
}

/// The point at parameter `s` between sections `i` and `i + 1`. `ps` holds the points
/// of all sections at one section parameter. They are the control points of a
/// `catmull` with doubled ends, or of a polyline when `ruled`.
fn blend(ps: &[Vec3], i: usize, s: f64, ruled: bool) -> Vec3 {
    let (a, b) = (ps[i], ps[i + 1]);
    if s == 0.0 {
        a
    } else if s == 1.0 {
        b
    } else if ruled {
        std::array::from_fn(|k| a[k] + s * (b[k] - a[k]))
    } else {
        add(a, lean(ps, i, weights(s)))
    }
}

/// The derivative of [`blend`] by `s`.
fn blend_deriv(ps: &[Vec3], i: usize, s: f64, ruled: bool) -> Vec3 {
    if ruled {
        return sub(ps[i + 1], ps[i]);
    }
    let s2 = s * s;
    let w = [
        0.5 * (-1.0 + 4.0 * s - 3.0 * s2),
        0.5 * (1.0 + 8.0 * s - 9.0 * s2),
        0.5 * (-2.0 * s + 3.0 * s2),
    ];
    lean(ps, i, w)
}

/// The point and the derivative of every section at one own parameter of a span.
type Node = (Vec<Vec3>, Vec<Vec3>);

fn node(curves: &[Vec<Piece>], j: usize, t: f64) -> Node {
    (
        curves.iter().map(|c| curve::piece_point(&c[j], t)).collect(),
        curves.iter().map(|c| curve::piece_deriv(&c[j], t)).collect(),
    )
}

/// `(∂S/∂section, ∂S/∂ruling)` at own parameter `t` of span `j`, between sections `i`
/// and `i + 1`; `at` is [`node`] there. Where they give no normal (a section that is
/// one point, two sections that meet), they are read a little toward the middle of
/// the cell.
fn surface_tangents(
    (curves, ruled): (&[Vec<Piece>], bool),
    (j, t): (usize, f64),
    (i, s): (usize, f64),
    at: &Node,
) -> (Vec3, Vec3) {
    let read = |n: &Node, s: f64| (blend(&n.1, i, s, ruled), blend_deriv(&n.0, i, s, ruled));
    let (a, b) = read(at, s);
    let n = cross(a, b);
    if dot(n, n) > SINGULAR * (dot(a, a) * dot(b, b)) {
        return (a, b);
    }
    read(&node(curves, j, t + (0.5 - t) * NUDGE), s + (0.5 - s) * NUDGE)
}

/// The steps along a section: the span, and its parameter at each end.
fn cells(curves: &[Vec<Piece>]) -> Vec<(usize, f64, f64)> {
    span_steps(curves)
        .into_iter()
        .enumerate()
        .flat_map(|(j, m)| {
            (0..m).map(move |k| (j, k as f64 / m as f64, (k + 1) as f64 / m as f64))
        })
        .collect()
}

/// The points of the surface, `na` steps between two sections, and the vertex of each
/// one by row and column. Two neighbours at one place share one vertex, and a closed
/// section shares its first and last.
fn grid(curves: &[Vec<Piece>], ruled: bool, na: usize) -> (Vec<Vec3>, Vec<Vec<u32>>) {
    let rows = section_samples(curves);
    let shut = rows.iter().all(|r| dist3(r[0], r[r.len() - 1]) < CLOSED_EPS);
    let width = rows[0].len();
    let mut verts: Vec<Vec3> = Vec::new();
    let mut ids: Vec<Vec<u32>> = Vec::new();
    for r in 0..=(curves.len() - 1) * na {
        let (i, q) = (r / na, r % na);
        let mut row: Vec<u32> = Vec::with_capacity(width);
        for k in 0..width {
            if shut && k == width - 1 {
                row.push(row[0]);
                continue;
            }
            let ps: Vec<Vec3> = rows.iter().map(|x| x[k]).collect();
            let p = if q == 0 { ps[i] } else { blend(&ps, i, q as f64 / na as f64, ruled) };
            let same = |v: Option<&u32>| v.copied().filter(|&v| verts[v as usize] == p);
            // a point section, then sections that meet
            let id = same(row.last()).or_else(|| same(ids.last().map(|x| &x[k])));
            row.push(id.unwrap_or(verts.len() as u32));
            if id.is_none() {
                verts.push(p);
            }
        }
        ids.push(row);
    }
    (verts, ids)
}

/// The mesh of a loft. A face is its loop, and the surface normal at each corner of a
/// wall face. A wall face is wound to the front, profile × ruling. A capped loft is a
/// solid, and its faces are turned outward: `flipped` says that this moved the front
/// to the back.
pub struct Skin {
    pub verts: Vec<Vec3>,
    pub faces: Vec<(Vec<u32>, Option<Vec<Vec3>>)>,
    pub flipped: bool,
}

/// The mesh of `loft([a, b, c, …])`, from its matched curves.
pub fn skin(curves: &[Vec<Piece>], ruled: bool, capped: bool) -> Skin {
    let na = if ruled { 1 } else { STEPS };
    let (verts, ids) = grid(curves, ruled, na);
    let cells = cells(curves);
    let nodes: Vec<[Node; 2]> =
        cells.iter().map(|&(j, t0, t1)| [node(curves, j, t0), node(curves, j, t1)]).collect();
    let mut faces: Vec<(Vec<u32>, Option<Vec<Vec3>>)> = Vec::new();
    for r in 0..ids.len() - 1 {
        let (i, q) = (r / na, r % na);
        let (s0, s1) = (q as f64 / na as f64, (q + 1) as f64 / na as f64);
        for (k, &(j, t0, t1)) in cells.iter().enumerate() {
            let mut lp: Vec<u32> = Vec::with_capacity(4);
            let mut ns: Vec<Vec3> = Vec::with_capacity(4);
            for (v, e, s) in [
                (ids[r][k], 0, s0),
                (ids[r][k + 1], 1, s0),
                (ids[r + 1][k + 1], 1, s1),
                (ids[r + 1][k], 0, s1),
            ] {
                let t = if e == 1 { t1 } else { t0 };
                let (a, b) = surface_tangents((curves, ruled), (j, t), (i, s), &nodes[k][e]);
                let n = unit(cross(a, b));
                // a corner that rests takes the mean
                if let Some(x) = lp.iter().position(|&y| y == v) {
                    ns[x] = add(ns[x], n);
                } else {
                    lp.push(v);
                    ns.push(n);
                }
            }
            if lp.len() >= 3 {
                faces.push((lp, Some(ns)));
            }
        }
    }
    let mut out = Skin { verts, faces, flipped: false };
    if !capped {
        return out;
    }
    let mut first = ids[0].clone();
    first.reverse();
    for mut ring in [first, ids[ids.len() - 1].clone()] {
        let mut seen = std::collections::HashSet::new();
        ring.retain(|v| seen.insert(*v));
        if ring.len() >= 3 {
            out.faces.push((ring, None));
        }
    }
    let at = |v: u32| out.verts[v as usize];
    let mut vol = 0.0;
    for (f, _) in &out.faces {
        for w in f[1..].windows(2) {
            vol += dot(at(f[0]), cross(at(w[0]), at(w[1])));
        }
    }
    if vol < 0.0 {
        out.flipped = true;
        for (f, n) in &mut out.faces {
            // keep the first corner, so that a quad keeps its diagonal
            f[1..].reverse();
            if let Some(n) = n {
                n[1..].reverse();
            }
        }
    }
    out
}

/// A loft is a solid when EVERY section is a filled region, not an outline.
pub fn capped(sections: &[Geo]) -> bool {
    fn outline(g: &Geo) -> bool {
        match g {
            Geo::Xf { child: Some(c), .. } => outline(c),
            Geo::Path { .. } => true,
            _ => false,
        }
    }
    !sections.iter().any(outline)
}

/// The box of the canonical mesh, as a `Path` is measured by its samples.
pub fn bounds(curves: &[Vec<Piece>], ruled: bool) -> (Vec3, Vec3) {
    let (verts, _) = grid(curves, ruled, if ruled { 1 } else { STEPS });
    let (mut lo, mut hi) = (verts[0], verts[0]);
    for p in &verts {
        for k in 0..3 {
            // the first of two equal values stays, as Python's `min` keeps it
            if p[k] < lo[k] {
                lo[k] = p[k];
            }
            if p[k] > hi[k] {
                hi[k] = p[k];
            }
        }
    }
    (lo, hi)
}

/// The chart's read of `loft([a, b, c, …])`. `u` is the arc-length fraction of the
/// first section that is not a point, on its canonical samples; `v` runs over the
/// sections, with section `i` of `n` at `i / (n − 1)`. The point and the tangents are
/// those of the exact surface.
pub struct Through {
    curves: Vec<Vec<Piece>>,
    ruled: bool,
    cells: Vec<(usize, f64, f64)>,
    lens: Vec<f64>,
    total: f64,
    pub closed: bool,
}

impl Through {
    pub fn new(curves: Vec<Vec<Piece>>, ruled: bool) -> Through {
        let rows = section_samples(&curves);
        let pts = rows.iter().find(|r| kind(r) != Kind::Point).unwrap_or(&rows[0]);
        let lens: Vec<f64> = pts.windows(2).map(|w| dist3(w[0], w[1])).collect();
        Through {
            cells: cells(&curves),
            total: neumaier_sum(lens.iter().copied()),
            closed: dist3(pts[0], pts[pts.len() - 1]) < CLOSED_EPS,
            lens,
            curves,
            ruled,
        }
    }

    fn span(&self, u: f64) -> (usize, f64) {
        let u = if self.closed { u.rem_euclid(1.0) } else { u.clamp(0.0, 1.0) };
        let target = u * self.total;
        let mut acc = 0.0;
        for (&(j, t0, t1), &d) in self.cells.iter().zip(&self.lens) {
            if acc + d >= target {
                let f = if d > 1e-12 { (target - acc) / d } else { 0.0 };
                return (j, t0 + (t1 - t0) * f);
            }
            acc += d;
        }
        (self.cells[self.cells.len() - 1].0, 1.0)
    }

    /// `(point, ∂S/∂section, ∂S/∂ruling)`, with tangents of any length.
    pub fn at(&self, u: f64, v: f64) -> (Vec3, Vec3, Vec3) {
        let (j, t) = self.span(u);
        let n = self.curves.len();
        let x = v.clamp(0.0, 1.0) * (n - 1) as f64;
        let i = (x as usize).min(n - 2);
        let s = x - i as f64;
        let at = node(&self.curves, j, t);
        let (a, b) = surface_tangents((&self.curves, self.ruled), (j, t), (i, s), &at);
        (blend(&at.0, i, s, self.ruled), a, b)
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_eval.py::test_loft_correspondence`. Bit equality with the
    //! reference is held by the wire golden of `loft_sheet_probe`.
    use super::*;

    fn sec(pts: &[Vec3]) -> Section {
        (lines(pts), Mat4::IDENT)
    }

    #[test]
    fn equal_piece_counts_pair_joint_to_joint() {
        let a = [[0.0, 0.0, 0.0], [0.1, 0.3, 0.0], [1.0, 0.0, 0.0]];
        let b = [[0.0, 0.0, 1.0], [0.9, 0.3, 1.0], [1.0, 0.0, 1.0]];
        let want: Vec<Pair> = a.iter().copied().zip(b).collect();
        let got = sheet_pairs(&sec(&a), &sec(&b));
        assert_eq!(got, want);
        // the chart reads both sections at ONE own parameter
        let (p, q) = Walk::new(got).at(0.5);
        let f = (p[0] - 0.1) / 0.9;
        assert!((q[0] - (0.9 + 0.1 * f)).abs() < 1e-12, "{p:?} {q:?}");
    }

    #[test]
    fn unequal_sections_split_at_the_joints_of_each_other() {
        let three = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0, 3.0, 0.0]];
        let one = [[0.0, 0.0, 1.0], [4.0, 0.0, 1.0]];
        let got = sheet_pairs(&sec(&three), &sec(&one));
        let xs: Vec<f64> = got.iter().map(|p| p.1[0]).collect();
        assert_eq!(xs, vec![0.0, 1.0, 2.0, 4.0]);
        assert_eq!(got.iter().map(|p| p.0).collect::<Vec<_>>(), three);
        // a joint at 1/2 meets the joint of `three` at 1/2: ONE joint
        let two = [[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [4.0, 0.0, 1.0]];
        assert_eq!(sheet_pairs(&sec(&three), &sec(&two)).len(), 4);
        // a joint at 3/4 is a new one
        let both = [[0.0, 0.0, 1.0], [3.0, 0.0, 1.0], [4.0, 0.0, 1.0]];
        let got = sheet_pairs(&sec(&three), &sec(&both));
        assert_eq!(got.len(), 5);
        assert!(both.iter().all(|q| got.iter().any(|p| p.1 == *q)));
    }

    #[test]
    fn a_curve_under_a_non_uniform_scale_splits_on_its_samples() {
        let arc = Piece::Arc {
            center: [0.0; 3],
            radius: 1.0,
            a0: 0.0,
            a1: core::f64::consts::PI,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let mut m = Mat4::IDENT;
        m.m[0] = 2.0;
        let two = [[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [4.0, 0.0, 1.0]];
        let got = sheet_pairs(&(vec![arc], m), &sec(&two));
        assert!(got
            .iter()
            .any(|(p, q)| dist3(*p, [0.0, 1.0, 0.0]) < 1e-6 && dist3(*q, [2.0, 0.0, 1.0]) < 1e-6));
    }

    #[test]
    fn closed_sections_pair_only_when_the_alignment_changes_nothing() {
        let ring = |r: f64, z: f64, k: usize| -> Vec<Vec3> {
            (0..=8)
                .map(|i| {
                    let a = core::f64::consts::TAU * ((i + k) % 8) as f64 / 8.0;
                    [r * libm::cos(a), r * libm::sin(a), z]
                })
                .collect()
        };
        let a = ring(1.0, 0.0, 0);
        assert!(ring_pairs(&a, &ring(0.5, 1.0, 0)).is_some());
        assert!(ring_pairs(&a, &ring(0.5, 1.0, 2)).is_none(), "turned");
        let mut back = ring(0.5, 1.0, 0);
        back.reverse();
        assert!(ring_pairs(&a, &back).is_none(), "reversed");
        assert!(ring_pairs(&a, &a[..5]).is_none(), "unequal counts");
    }

    #[test]
    fn a_point_fits_an_open_and_a_closed_section() {
        let pt = [[0.0, 0.0, 1.0]; 2];
        let open = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let shut = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 0.0, 0.0]];
        assert_eq!(topology(&open, &pt), Ok(Kind::Open));
        assert_eq!(topology(&pt, &shut), Ok(Kind::Closed));
        assert_eq!(topology(&open, &shut), Err(TOPOLOGY_MSG));
        assert_eq!(topology(&pt, &pt), Err(POINTS_MSG));
    }
}
