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
use crate::vocab::ordinal;
use crate::shade::{add, cross, dot, len, muls, sub, unit};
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
/// parameter at a fraction.
struct Measure<'a> {
    /// `split` cuts these, with the parameters of the ones that `param` reads.
    pieces: &'a [Piece],
    read: Vec<Piece>,
    k: f64,
    lens: Vec<f64>,
    total: f64,
    start: Vec<f64>,
    /// The fraction where piece `j` ends; the last one is 1 by definition.
    end: Vec<f64>,
}

impl<'a> Measure<'a> {
    fn new(sec: &'a Section) -> Self {
        let pieces = &sec.0[..];
        let (read, _, k) =
            curve::exact_read(Some(sec.clone())).unwrap_or_else(|| (Vec::new(), Mat4::IDENT, 1.0));
        let lens = curve::piece_lengths(&read, k);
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
        Measure { pieces, read, k, lens, total, start, end }
    }

    /// The own parameter of piece `j` at arc-length fraction `frac`.
    fn param(&self, j: usize, frac: f64) -> f64 {
        let d = self.lens[j];
        if d <= 0.0 {
            return 0.0;
        }
        let s = (frac * self.total - self.start[j]).min(d).max(0.0);
        curve::piece_invert(&self.read[j], s / self.k, d / self.k)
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
//  The sides of a wall                                                         //
// --------------------------------------------------------------------------- //

/// One side of the wall of a loft: its range of the arc length, and the samples at its two ends.
/// An end can be past the start of the outline.
pub struct Side {
    pub u: (f64, f64),
    pub k: (i64, i64),
}

/// `_sides`: the breaks between the sides of the closed outline `row`, as indices of its samples.
/// A side is a straight part, or a run of curved pieces that go on with no corner.
fn sides(row: &[Piece], steps: &[usize]) -> Vec<usize> {
    let (mut at, mut long) = (0, Vec::new());
    for (pc, n) in row.iter().zip(steps) {
        at += n;
        if curve::piece_length(pc) > JOINT_EPS {
            long.push((pc, at));
        }
    }
    let line = |pc: &Piece| matches!(pc, Piece::Line { .. });
    let mut out = Vec::new();
    for (i, &(pc, end)) in long.iter().enumerate() {
        let last = i == long.len() - 1;
        let nxt = long[if last { 0 } else { i + 1 }].0;
        let a = crate::shade::unit(curve::piece_deriv(pc, 1.0));
        let b = crate::shade::unit(curve::piece_deriv(nxt, 0.0));
        // the cosine between two pieces that run on with no corner
        let on = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] > 1.0 - 1e-9;
        if !(on && line(pc) == line(nxt)) {
            out.push(if last { 0 } else { end });
        }
    }
    out.sort_unstable();
    out
}

/// The pieces of the first section of a loft that is not a point, with the sample count of each
/// (`chart.py::_wall_outline`).
pub(crate) fn wall_outline(loft: &Geo) -> Option<(Vec<Piece>, Vec<usize>)> {
    match loft {
        Geo::LoftN { curves, .. } => {
            let rows = section_samples(curves);
            let k = rows.iter().position(|r| kind(r) != Kind::Point)?;
            Some((curves[k].clone(), span_steps(curves)))
        }
        Geo::Loft { a, b, .. } => {
            let mut row = Vec::new();
            for s in [a, b] {
                let s = s.as_deref()?;
                let (p, m) = rounded(s, false).or_else(|| section(s).ok())?;
                row = curve::transform_pieces(&p, &m);
                if kind(&curve::sample_pieces(&row)) != Kind::Point {
                    break;
                }
            }
            let steps = row.iter().map(curve::canonical_steps).collect();
            Some((row, steps))
        }
        _ => None,
    }
}

/// The samples of an outline, `steps[j]` for piece `j`.
pub(crate) fn outline_samples(row: &[Piece], steps: &[usize]) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::new();
    for (pc, &n) in row.iter().zip(steps) {
        let skip = usize::from(!out.is_empty());
        out.extend(curve::sample_piece(pc, n).into_iter().skip(skip));
    }
    out
}

/// `side_toward`: the side of the closed outline `row` that the ray from its middle along `way`
/// meets. The middle is the centroid of the area, and the ray lies in the plane of the outline.
pub(crate) fn side_toward(row: &[Piece], steps: &[usize], way: Vec3) -> Result<Side, &'static str> {
    use crate::mesh::{cross, dot, sub};
    use crate::shade::unit;
    let pts = outline_samples(row, steps);
    let n = pts.len() - 1;
    let o = pts[0];
    let mut nn = [0.0f64; 3];
    for w in pts.windows(2) {
        let c = cross(sub(w[0], o), sub(w[1], o));
        nn = [nn[0] + c[0], nn[1] + c[1], nn[2] + c[2]];
    }
    let nn = unit(nn);
    let (mut area, mut mid) = (0.0f64, [0.0f64; 3]);
    for e in pts.windows(2) {
        let (p, q) = (sub(e[0], o), sub(e[1], o));
        let w = dot(cross(p, q), nn);
        area += w;
        mid = [0, 1, 2].map(|i| mid[i] + w * (p[i] + q[i]));
    }
    let mid = [0, 1, 2].map(|i| o[i] + mid[i] / (3.0 * area));
    let way = unit(way);
    let up = dot(way, nn);
    let way = [0, 1, 2].map(|i| way[i] - up * nn[i]);
    if dot(way, way) < 1e-12 {
        return Err("`direction:` runs along this body, and its sides stand round it. Give a direction that \
                    points out to one side; `cap(at: end) on` the body is its end");
    }
    let way = unit(way);
    let left = cross(nn, way);
    let lens: Vec<f64> = pts.windows(2).map(|w| dist3(w[0], w[1])).collect();
    let total = neumaier_sum(lens.iter().copied());
    let (mut best, mut hit, mut acc) = (None::<f64>, 0.0, 0.0);
    for (e, len) in pts.windows(2).zip(&lens) {
        let (p, q) = (sub(e[0], mid), sub(e[1], mid));
        let (a, b) = (dot(p, left), dot(q, left));
        // the outline runs round `nn`, so this is a way out
        if a <= 0.0 && 0.0 < b {
            let f = a / (a - b);
            let far = dot(p, way) + (dot(q, way) - dot(p, way)) * f;
            if far > 0.0 && best.is_none_or(|best| far < best) {
                (best, hit) = (Some(far), (acc + len * f) / total);
            }
        }
        acc += len;
    }
    if best.is_none() {
        return Err("the middle of this section lies outside its outline, and no side lies along \
                    `direction:`. Use a place on all of the sides, `tubular on s @ (u, v)`");
    }
    let breaks = sides(row, steps);
    if breaks.is_empty() {
        return Err("this body has no corner round it, so it has ONE side all round. Leave out \
                    `direction:`");
    }
    let (mut at, mut acc) = (vec![0.0], 0.0);
    for d in &lens {
        acc += d;
        at.push(acc / total);
    }
    let us: Vec<f64> = breaks.iter().map(|&k| at[k]).collect();
    if us.iter().any(|u| (hit - u).abs() < 1e-6 || (hit - u).abs() > 1.0 - 1e-6) {
        return Err("`direction:` points at the corner between two sides. Turn it to one of them");
    }
    let j = us.iter().filter(|&&u| u < hit).count();
    let (n, k) = (n as i64, |i: usize| breaks[i] as i64);
    let last = us.len() - 1;
    let (k0, u0) = if j > 0 { (k(j - 1), us[j - 1]) } else { (k(last) - n, us[last] - 1.0) };
    let (k1, u1) = if j <= last { (k(j), us[j]) } else { (k(0) + n, us[0] + 1.0) };
    Ok(Side { u: (u0, u1), k: (k0, k1) })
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
pub(crate) const STEPS: usize = 10;

/// The steps from one section to the next one. At `low` and `high` they come from the second
/// differences of the samples at [`STEPS`].
fn across(curves: &[Vec<Piece>]) -> usize {
    if !crate::detail::on() {
        return STEPS;
    }
    let (verts, ids) = grid(curves, false, STEPS);
    let mut bend = 0.0f64;
    for span in ids.windows(STEPS + 1).step_by(STEPS) {
        for w in span.windows(3) {
            for k in 0..w[1].len() {
                let [a, b, c] = [0, 1, 2].map(|i| verts[w[i][k] as usize]);
                bend = bend.max(len(std::array::from_fn(|i| a[i] - 2.0 * b[i] + c[i])));
            }
        }
    }
    crate::detail::curve(bend * (STEPS * STEPS) as f64, STEPS)
}
/// The sin² of the angle below which two tangents give no normal.
const SINGULAR: f64 = 1e-18;
/// How far, toward the middle of its cell, a normal then reads.
const NUDGE: f64 = 1e-3;

const NO_SURFACE_MSG: &str = "E-CAP: every `loft` profile collapses to a point, so there is \
     no surface between them";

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
                pieces.push(curve::sub_piece(&m.pieces[j], t, 1.0));
                *a = (j + 1, 0.0);
            } else {
                let t1 = t.max(m.param(j, e));
                pieces.push(curve::sub_piece(&m.pieces[j], t, t1));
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

// --------------------------------------------------------------------------- //
//  The outline of one section                                                 //
// --------------------------------------------------------------------------- //

const HOLE: &str = "is a region with a hole, so it has two outlines and not one";
const NO_OUTLINE: &str = "has no exact outline — a loft through three or more sections takes a \
     Path, or a `disc`, `quad`, `ngon`, `polygon` or `sector`, moved, turned, scaled or with \
     rounded corners. A boolean of regions is not supported";

// why `∂` of a flat region is refused
const NO_RIM: &str = "E-CAP: `∂` of this region has no exact outline. It takes a `disc`, `quad`, `ngon`, \
     `polygon`, `sector` or `fill` of a closed Path, moved, turned, scaled or with rounded corners";
const TWO_RIMS: &str = "E-CAP: `∂` of a region with a hole has two outlines and not one";

/// The text of the refusal of `∂ region`, where [`section`] gives `why`.
pub(crate) fn no_rim(why: &str) -> String {
    if why == HOLE { TWO_RIMS } else { NO_RIM }.into()
}

// why `round(r)` of a flat region is refused: it has no exact outline
const OVERLAP: &str = "E-CAP: `round` does not fit this region: two corners need more than \
     the whole length of the edge between them. Use a smaller radius (§3.4)";
const MIXED: &str = "E-CAP: `round` of this region has no exact outline: an arc or a curve \
     meets another edge at a corner. Only a corner between two straight edges has an exact \
     fillet (§3.4)";
const BOOLEAN: &str = "E-CAP: `round` of this boolean of regions has no exact outline. Only \
     a region less holes that touch no other contour has one. Round each region before the \
     boolean (§3.4)";
pub(crate) const NO_ROUND: &str = "E-CAP: `round` of this region has no exact outline. It \
     takes a `quad`, `ngon`, `polygon` or `fill` of a closed Path, moved, turned or scaled \
     (§3.4)";
/// `segments` of a `round` node; a region does not read it.
const ROUND_SEGMENTS: i64 = 4;

/// The closed outline `pieces` with an arc of radius `r` at every corner between
/// two lines, tangent to both. The outline starts at the middle of its first arc, where
/// the corner was. `r = 0` gives arcs of no length, so a sharp section can pair corner
/// to corner with a rounded one. With `whole`, the outline starts at the start of its
/// first arc, so each corner is one piece.
fn corners(pieces: &[Piece], r: f64, whole: bool) -> Result<Vec<Piece>, &'static str> {
    let edge = |p: &&Piece| !matches!(p, Piece::Line { a, b } if a == b);
    let pieces: Vec<&Piece> = pieces.iter().filter(edge).collect();
    let n = pieces.len();
    let mut cuts: Vec<Option<Piece>> = Vec::with_capacity(n);
    // what each piece loses at its two ends
    let (mut back, mut ahead) = (vec![0.0f64; n], vec![0.0f64; n]);
    for j in 0..n {
        let i = (j + n - 1) % n;
        let (prev, pc) = (pieces[i], pieces[j]);
        let (a, b) = (unit(curve::piece_deriv(prev, 1.0)), unit(curve::piece_deriv(pc, 0.0)));
        let (cos, sin) = (dot(a, b), len(cross(a, b)));
        if sin <= 1e-9 && cos > 0.0 {
            cuts.push(None); // no corner here
            continue;
        }
        let (Piece::Line { .. }, Piece::Line { a: p, .. }) = (prev, pc) else { return Err(MIXED) };
        if 1.0 + cos <= 1e-9 {
            return Err(MIXED);
        }
        let t = r * (sin / (1.0 + cos)); // r · tan(turn / 2)
        (ahead[i], back[j]) = (t, t);
        let q = sub(*p, muls(a, t));
        let m = unit(sub(b, muls(a, cos)));
        cuts.push(Some(Piece::Arc {
            center: add(q, muls(m, r)),
            radius: r,
            a0: 0.0,
            a1: libm::atan2(sin, cos),
            u: muls(m, -1.0),
            v: a,
        }));
    }
    let cut_first = !whole && cuts[0].is_some();
    let mut out: Vec<Piece> = Vec::with_capacity(2 * n + 1);
    for (j, (pc, cut)) in pieces.iter().zip(cuts).enumerate() {
        out.extend(cut);
        let Piece::Line { a, b } = pc else {
            out.push((*pc).clone());
            continue;
        };
        if back[j] == 0.0 && ahead[j] == 0.0 {
            out.push((*pc).clone());
            continue;
        }
        if back[j] + ahead[j] > dist3(*a, *b) * (1.0 + 1e-9) {
            return Err(OVERLAP);
        }
        let e = unit(sub(*b, *a));
        out.push(Piece::Line { a: add(*a, muls(e, back[j])), b: sub(*b, muls(e, ahead[j])) });
    }
    if cut_first {
        let first = std::mem::replace(&mut out[0], pieces[0].clone());
        out[0] = curve::sub_piece(&first, 0.5, 1.0);
        out.push(curve::sub_piece(&first, 0.0, 0.5));
    }
    Ok(out)
}

/// The exact outline of one `loft` section under any transforms, or a sentence that
/// says why it has none.
pub(crate) fn section(geo: &Geo) -> Result<Section, &'static str> {
    use crate::chart::{as_mat4, path_pts_to_v3, prim_rim_pieces};
    let mut mat = Mat4::IDENT;
    let mut cur = geo;
    loop {
        match cur {
            Geo::Xf { mat: m, child: Some(c), .. } => {
                mat = mat.matmul(&as_mat4(m));
                cur = c;
            }
            Geo::Fill { child: Some(c) } => cur = c, // a region has the outline of its rim
            _ => break,
        }
    }
    let pieces = match cur {
        Geo::Bevel { width, child: Some(c), .. } if is_rounded(cur) => {
            corners(&sharp(c).map_err(|_| NO_OUTLINE)?, *width, false).map_err(|_| NO_OUTLINE)?
        }
        Geo::Path { pts, pieces, .. } if pieces.is_empty() => lines(&path_pts_to_v3(pts)),
        Geo::Path { pieces, .. } => pieces.clone(),
        Geo::Prim { kind, params, .. } if kind == "polygon" => {
            let mut pts = params.get("pts").map(path_pts_to_v3).unwrap_or_default();
            if pts.first() != pts.last() {
                pts.push(pts[0]);
            }
            lines(&pts)
        }
        Geo::Prim { kind, .. } if kind == "annulus" => return Err(HOLE),
        Geo::Prim { kind, params, .. } => prim_rim_pieces(kind, params).unwrap_or_default(),
        _ => return Err(NO_OUTLINE),
    };
    if pieces.is_empty() { Err(NO_OUTLINE) } else { Ok((pieces, mat)) }
}

/// Is `geo` a flat filled region? A solid is not one, and neither is a `Path`.
pub(crate) fn is_region(geo: &Geo) -> bool {
    match geo {
        Geo::Xf { child: Some(c), .. }
        | Geo::Bevel { child: Some(c), .. }
        | Geo::Offset { child: Some(c), .. } => is_region(c),
        Geo::Fill { .. } => true,
        Geo::Prim { kind, .. } => {
            matches!(kind.as_str(), "disc" | "quad" | "ngon" | "polygon" | "annulus" | "sector")
        }
        Geo::Op { op, a: Some(a), b } => {
            is_region(a) && (op == "diff" || b.as_deref().is_some_and(is_region))
        }
        // ∅ adds nothing to a union, so it does not change the sort of the rest
        Geo::Group { items, .. } | Geo::Weld { items, .. } => {
            items.iter().any(is_region) && items.iter().all(|g| is_region(g) || is_empty(g))
        }
        Geo::Hull { .. } => {
            crate::hull_points::flat_points(geo).is_some_and(|p| crate::hull::span(&p).0 == 2)
        }
        _ => false,
    }
}

/// Is `g` ∅, the shape with no point: a bundle or a `weld` of no copy, also moved or inside
/// another bundle (`loft.py::is_empty`)?
pub(crate) fn is_empty(g: &Geo) -> bool {
    match g {
        Geo::Group { items, rig: None, .. } | Geo::Weld { items, .. } => items.iter().all(is_empty),
        Geo::Xf { child: Some(c), .. } => is_empty(c),
        _ => false,
    }
}

/// Is `geo` the node of `round(r)` on a flat region? The `round` of a solid has the same
/// node, and `bevel` has one cut.
pub(crate) fn is_rounded(geo: &Geo) -> bool {
    matches!(geo, Geo::Bevel { child: Some(c), sel: None, segments, .. }
        if *segments > 1 && is_region(c))
}

/// The outline that `round` of the region `child` rounds, in the frame of its node.
fn sharp(child: &Geo) -> Result<Vec<Piece>, &'static str> {
    let (p, m) = section(child).map_err(|_| NO_ROUND)?;
    let mut out = curve::transform_pieces(&p, &m);
    out.retain(|pc| curve::piece_length(pc) > JOINT_EPS);
    Ok(out)
}

/// `round(r)` of the flat region `geo`. A region with no corner is its own result. `Err`
/// when the result has no exact outline.
pub(crate) fn round_region(geo: Geo, r: f64) -> Result<Geo, &'static str> {
    let mut base = &geo;
    while let Geo::Xf { child: Some(c), .. } = base {
        base = c;
    }
    match base {
        Geo::Prim { kind, .. } if kind == "disc" || kind == "annulus" => return Ok(geo),
        Geo::Op { .. } | Geo::Weld { .. } => {
            let (out, outer, holes) = round_parts(&geo, r, &|g| g)?;
            return match &outer[..] {
                [one] if apart(one, &holes) => Ok(out),
                _ => Err(BOOLEAN),
            };
        }
        _ => {}
    }
    if let Geo::Group { items, rig, stamps } = geo {
        let items = items.into_iter().map(|g| round_region(g, r)).collect::<Result<_, _>>()?;
        return Ok(Geo::Group { items, rig, stamps });
    }
    let edges = sharp(&geo)?;
    if corners(&edges, r, true)?.len() == edges.len() {
        return Ok(geo);
    }
    let child = Some(Box::new(geo));
    Ok(Geo::Bevel { width: r, child, sel: None, segments: ROUND_SEGMENTS, faces: None })
}

/// The points of an outline, and how far the outline can be from them.
type Ring = (Vec<Vec3>, f64);
/// One contour of a region: its ring before `round`, and its ring after.
type Contour = (Ring, Ring);

/// `round(r)` of a region less its holes, contour by contour: the region, its outer
/// contours and its holes. `wrap` puts the transforms above `geo` on each part, so that
/// `round` comes after them.
fn round_parts(
    geo: &Geo,
    r: f64,
    wrap: &dyn Fn(Geo) -> Geo,
) -> Result<(Geo, Vec<Contour>, Vec<Contour>), &'static str> {
    match geo {
        Geo::Xf { mat, child: Some(c), place } => round_parts(c, r, &|g| {
            wrap(Geo::Xf { mat: mat.clone(), child: Some(Box::new(g)), place: *place })
        }),
        Geo::Op { op, a: Some(a), b: Some(b) } if op == "diff" => {
            let (a, outer, mut holes) = round_parts(a, r, wrap)?;
            let (b, more, inner) = round_parts(b, r, wrap)?;
            if !inner.is_empty() {
                return Err(BOOLEAN);
            }
            holes.extend(more);
            let (a, b) = (Some(Box::new(a)), Some(Box::new(b)));
            Ok((Geo::Op { op: op.clone(), a, b }, outer, holes))
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. }
            if !matches!(geo, Geo::Weld { fillet, .. } if *fillet != 0.0) =>
        {
            let (mut parts, mut outer) = (Vec::new(), Vec::new());
            for g in items {
                let (p, o, inner) = round_parts(g, r, wrap)?;
                if !inner.is_empty() {
                    return Err(BOOLEAN);
                }
                parts.push(p);
                outer.extend(o);
            }
            let mut out = geo.clone();
            if let Geo::Group { items, .. } | Geo::Weld { items, .. } = &mut out {
                *items = parts;
            }
            Ok((out, outer, Vec::new()))
        }
        Geo::Op { .. } | Geo::Weld { .. } => Err(BOOLEAN),
        _ => {
            let out = round_region(wrap(geo.clone()), r)?;
            let contour = (ring(&wrap(geo.clone()))?, ring(&out)?);
            Ok((out, vec![contour], Vec::new()))
        }
    }
}

/// The exact outline of a flat region, and the outline of each of its holes.
pub(crate) fn outlines(geo: &Geo) -> Result<(Vec<Piece>, Vec<Vec<Piece>>), &'static str> {
    let (mut outer, holes) = contours(geo, &|g| g)?;
    if outer.len() != 1 {
        return Err(MANY);
    }
    if !holes.is_empty() {
        // `apart` reads a ring before and after a `round`, and here the two are one
        let rings: Option<Vec<Contour>> =
            outer.iter().chain(&holes).map(|c| pieces_ring(c).map(|r| (r.clone(), r))).collect();
        let rings = rings.ok_or("has a hole beside a curve that is no arc")?;
        if !apart(&rings[0], &rings[1..]) {
            return Err("has a hole that touches its outline or another hole");
        }
    }
    Ok((outer.remove(0), holes))
}

const MANY: &str = "is not one outline with holes in it";

/// The outer outlines and the holes of a region.
type Outlines = (Vec<Vec<Piece>>, Vec<Vec<Piece>>);

/// The outlines of a region, as [`round_parts`] walks it.
fn contours(geo: &Geo, wrap: &dyn Fn(Geo) -> Geo) -> Result<Outlines, &'static str> {
    let all = |items: &[&Geo]| {
        let (mut outer, mut holes) = (Vec::new(), Vec::new());
        for g in items {
            let (o, h) = contours(g, wrap)?;
            outer.extend(o);
            holes.extend(h);
        }
        if items.len() != 1 && !holes.is_empty() { Err(MANY) } else { Ok((outer, holes)) }
    };
    match geo {
        Geo::Xf { mat, child: Some(c), place } => contours(c, &|g| {
            wrap(Geo::Xf { mat: mat.clone(), child: Some(Box::new(g)), place: *place })
        }),
        Geo::Op { op, a: Some(a), b: Some(b) } if op == "diff" => {
            let (outer, mut holes) = contours(a, wrap)?;
            let (more, inner) = contours(b, wrap)?;
            if !inner.is_empty() {
                return Err(MANY);
            }
            holes.extend(more);
            Ok((outer, holes))
        }
        Geo::Op { op, a: Some(a), b: Some(b) } if op == "union" => all(&[a, b]),
        Geo::Group { items, .. } => all(&items.iter().collect::<Vec<_>>()),
        Geo::Weld { items, fillet, .. } if *fillet == 0.0 => all(&items.iter().collect::<Vec<_>>()),
        Geo::Prim { kind, params, .. } if kind == "annulus" => {
            let ro = crate::chart::geom_param(params, "outer", 0.5);
            let disc = |r: f64| {
                let params = serde_json::json!({ "r": r });
                contours(&Geo::Prim { kind: "disc".into(), params, x: None }, wrap)
            };
            Ok((disc(ro)?.0, disc(crate::chart::geom_param(params, "inner", ro * 0.5))?.0))
        }
        _ => {
            let g = wrap(geo.clone());
            let got = rounded(&g, false).map_or_else(|| section(&g), Ok);
            let (p, m) = got.map_err(|_| "has no exact outline")?;
            let mut row = curve::transform_pieces(&p, &m);
            row.retain(|pc| curve::piece_length(pc) > JOINT_EPS);
            Ok((vec![row], Vec::new()))
        }
    }
}

/// The ring of a region of lines and arcs.
fn ring(geo: &Geo) -> Result<Ring, &'static str> {
    let (p, m) = section(geo).map_err(|_| BOOLEAN)?;
    pieces_ring(&curve::transform_pieces(&p, &m)).ok_or(BOOLEAN)
}

/// [`ring`] of an outline. `None` where a piece is no line and no arc.
fn pieces_ring(pieces: &[Piece]) -> Option<Ring> {
    let mut off = 0.0f64;
    for pc in pieces {
        match pc {
            Piece::Arc { radius, a0, a1, u, v, .. } => {
                let half = 0.5 * (a1 - a0).abs() / curve::canonical_steps(pc) as f64;
                off = off.max(radius * (1.0 - libm::cos(half)) * (len(*u) + len(*v)));
            }
            Piece::Line { .. } => {}
            _ => return None,
        }
    }
    Some((curve::sample_pieces(pieces), off))
}

/// Are all `holes` inside `outer`, and does no contour touch another one, both before and
/// after `round`? True only when the bounds prove it.
fn apart(outer: &Contour, holes: &[Contour]) -> bool {
    let all: Vec<&Contour> = std::iter::once(outer).chain(holes).collect();
    [false, true].iter().all(|&after| {
        let rings: Vec<&Ring> = all.iter().map(|c| if after { &c.1 } else { &c.0 }).collect();
        (0..rings.len()).all(|i| {
            let (p, dp) = rings[i];
            rings[i + 1..].iter().all(|(q, dq)| {
                gap(p, q) > dp + dq + JOINT_EPS
                    && in_region(p, q[0]) == (i == 0)
                    && !in_region(q, p[0])
            })
        })
    })
}

/// The distance between two polygons in one plane, 0 when they cross.
fn gap(p: &[Vec3], q: &[Vec3]) -> f64 {
    let n = newell(p);
    let side = |x: Vec3, y: Vec3, z: Vec3| dot(cross(sub(y, x), sub(z, x)), n);
    let to = |p: Vec3, a: Vec3, b: Vec3| {
        let (d, e) = (sub(b, a), sub(p, a));
        let l2 = dot(d, d);
        let t = if l2 > 0.0 { (dot(e, d) / l2).clamp(0.0, 1.0) } else { 0.0 };
        len(sub(e, muls(d, t)))
    };
    let mut best = f64::INFINITY;
    for s in p.windows(2) {
        for w in q.windows(2) {
            let ((a, b), (c, d)) = ((s[0], s[1]), (w[0], w[1]));
            let (x, y) = (side(a, b, c), side(a, b, d));
            if x * y <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0 && (x != 0.0 || y != 0.0) {
                return 0.0;
            }
            best = best.min(to(a, c, d)).min(to(b, c, d)).min(to(c, a, b)).min(to(d, a, b));
        }
    }
    best
}

/// [`section`] for a region with rounded corners, without its pieces of no length, else
/// `None`. With `whole`, the outline starts at the start of its first arc and not at the
/// middle, so each corner is one piece.
pub(crate) fn rounded(geo: &Geo, whole: bool) -> Option<Section> {
    let mut mat = Mat4::IDENT;
    let mut base = geo;
    while let Geo::Xf { mat: m, child: Some(c), .. } = base {
        mat = mat.matmul(&crate::chart::as_mat4(m));
        base = c;
    }
    let Geo::Bevel { width, child: Some(c), .. } = base else { return None };
    if !is_rounded(base) {
        return None;
    }
    let mut pieces = corners(&sharp(c).ok()?, *width, whole).ok()?;
    pieces.retain(|pc| curve::piece_length(pc) > JOINT_EPS);
    Some((pieces, mat))
}

/// The exact box of the rounded region `geo` (a `round` node).
pub(crate) fn region_bounds(geo: &Geo) -> Option<(Vec3, Vec3)> {
    let (pieces, _) = rounded(geo, false)?;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for k in 0..3 {
        let mut n = [0.0; 3];
        n[k] = 1.0;
        for pc in &pieces {
            let (a, b) = curve::piece_linear_range(pc, n, 0.0);
            (lo[k], hi[k]) = (lo[k].min(a), hi[k].max(b));
        }
    }
    Some((lo, hi))
}

/// The step count of one piece in the mesh of a region: an arc takes its part of the
/// `seg` steps of a whole circle, as a `sector` does.
pub(crate) fn region_steps(pc: &Piece, seg: usize) -> usize {
    match pc {
        Piece::Arc { a0, a1, .. } => {
            let part = seg as f64 * (a1 - a0).abs() / core::f64::consts::TAU;
            ((part - 1e-9).ceil() as usize).max(2)
        }
        _ => curve::canonical_steps(pc),
    }
}

/// Twice the area vector of a closed polygon.
fn newell(ring: &[Vec3]) -> Vec3 {
    ring.windows(2)
        .fold([0.0; 3], |n, w| add(n, cross(sub(w[0], ring[0]), sub(w[1], ring[0]))))
}

/// Is the point `p` inside the closed polygon `ring`? Both lie in one plane.
pub(crate) fn in_region(ring: &[Vec3], p: Vec3) -> bool {
    let n = newell(ring);
    let k = (0..3).fold(0, |m, i| if n[i].abs() > n[m].abs() { i } else { m });
    let (x, y) = ((k + 1) % 3, (k + 2) % 3);
    let mut odd = false;
    for w in ring.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a[y] > p[y]) != (b[y] > p[y])
            && p[x] < a[x] + (p[y] - a[y]) / (b[y] - a[y]) * (b[x] - a[x])
        {
            odd = !odd;
        }
    }
    odd
}

// --------------------------------------------------------------------------- //
//  Where a closed section starts (op-sem §3.4, "Closed sections line up")      //
// --------------------------------------------------------------------------- //

/// Two fits that differ by less than this, relatively, are equal.
const TIE: f64 = 1e-9;
/// Gauss-Legendre panels of [`phase`] on one piece.
const PANELS: usize = 8;

/// The same piece, drawn from its end to its start.
fn backward(pc: &Piece) -> Piece {
    match pc {
        Piece::Line { a, b } => Piece::Line { a: *b, b: *a },
        Piece::Arc { center, radius, a0, a1, u, v } => {
            Piece::Arc { center: *center, radius: *radius, a0: *a1, a1: *a0, u: *u, v: *v }
        }
        Piece::QuadBez { p0, p1, p2 } => Piece::QuadBez { p0: *p2, p1: *p1, p2: *p0 },
        Piece::Cubic { c0, c1, c2, c3, end } => Piece::Cubic {
            c0: *end,
            c1: std::array::from_fn(|k| -(c1[k] + 2.0 * c2[k] + 3.0 * c3[k])),
            c2: std::array::from_fn(|k| c2[k] + 3.0 * c3[k]),
            c3: std::array::from_fn(|k| -c3[k]),
            end: *c0,
        },
    }
}

/// One whole turn of a circle or an ellipse: a section with no corner.
fn is_circle(pieces: &[Piece]) -> bool {
    matches!(pieces, [Piece::Arc { a0, a1, .. }] if (a1 - a0).abs() == core::f64::consts::TAU)
}

/// The outline from each place where it can start, the present one first: its joints,
/// or, when it starts at the middle of a rounded corner, the middle of each rounded corner. So
/// every start gives the same number of pieces.
fn starts(pieces: &[Piece]) -> Vec<Vec<Piece>> {
    let n = pieces.len();
    if let (
        Piece::Arc { center, radius, a0, a1, u, v },
        Piece::Arc { center: zc, radius: zr, a0: z0, a1: z1, u: zu, v: zv },
    ) = (&pieces[0], &pieces[n - 1])
    {
        if n > 1 && z1 == a0 && (center, radius, u, v) == (zc, zr, zu, zv) {
            let whole =
                Piece::Arc { center: *center, radius: *radius, a0: *z0, a1: *a1, u: *u, v: *v };
            let mut ring = vec![whole];
            ring.extend_from_slice(&pieces[1..n - 1]);
            let mut out = vec![pieces.to_vec()];
            for j in 1..ring.len() {
                if matches!(ring[j], Piece::Arc { .. }) {
                    let mut p = vec![curve::sub_piece(&ring[j], 0.5, 1.0)];
                    p.extend_from_slice(&ring[j + 1..]);
                    p.extend_from_slice(&ring[..j]);
                    p.push(curve::sub_piece(&ring[j], 0.0, 0.5));
                    out.push(p);
                }
            }
            return out;
        }
    }
    (0..n).map(|j| [&pieces[j..], &pieces[..j]].concat()).collect()
}

/// `∫ |P − Q|²` over the arc-length fraction of `p`: the mean squared length of the
/// straight lines that join two matched sections. Stops when it passes `limit`.
fn misfit(p: &Section, q: Section, limit: f64) -> f64 {
    let ab = joined(&[p.clone(), q]);
    let lens: Vec<f64> = ab[0].iter().map(curve::piece_length).collect();
    let total = neumaier_sum(lens.iter().copied());
    let (nodes, weights) = curve::gl5();
    let mut acc = 0.0;
    for ((x, y), d) in ab[0].iter().zip(&ab[1]).zip(&lens) {
        if *d <= 0.0 {
            continue;
        }
        let mut w = 0.0;
        for (xi, g) in nodes.iter().zip(&weights) {
            let t = 0.5 + 0.5 * xi;
            let e = sub(curve::piece_point(x, t), curve::piece_point(y, t));
            w += g * dot(e, e);
        }
        acc += 0.5 * w * (d / total);
        if acc > limit {
            break;
        }
    }
    acc
}

/// The circle `q`, turned in its own outline to the start and the direction that fit
/// `p` best. For a circle `c + r(cos θ·u + sin θ·v)` the misfit is a constant less
/// `2r(A cos δ + B sin δ)`, where `A` and `B` are the first Fourier coefficients of
/// `p` along `u` and `v`. So the best start is `δ = atan2(B, A)`, with no search.
fn phase(p: &Section, q: Section) -> Section {
    use core::f64::consts::TAU;
    let pieces = curve::transform_pieces(&p.0, &p.1);
    let lens: Vec<f64> = pieces.iter().map(curve::piece_length).collect();
    let total = neumaier_sum(lens.iter().copied());
    let arc = curve::transform_pieces(&q.0, &q.1);
    let (Piece::Arc { center: c, u: bu, v: bv, .. }, Piece::Arc { center, radius, a0, a1, u, v }) =
        (&arc[0], &q.0[0])
    else {
        return q;
    };
    // ∫ P·u cos θ, P·u sin θ, …
    let (mut cu, mut su, mut cv, mut sv) = (0.0, 0.0, 0.0, 0.0);
    let (mut size, mut at) = (0.0, 0.0);
    let (nodes, weights) = curve::gl5();
    for (x, d) in pieces.iter().zip(&lens) {
        for k in 0..PANELS {
            for (xi, g) in nodes.iter().zip(&weights) {
                let t = (k as f64 + 0.5 + 0.5 * xi) / PANELS as f64;
                let th = TAU * ((at + d * t) / total);
                let w = g * d / total;
                let e = sub(curve::piece_point(x, t), *c);
                let (a, b) = (dot(e, *bu), dot(e, *bv));
                let (co, si) = (libm::cos(th), libm::sin(th));
                (cu, su) = (cu + w * a * co, su + w * a * si);
                (cv, sv) = (cv + w * b * co, sv + w * b * si);
                size += w * (a.abs() + b.abs());
            }
        }
        at += d;
    }
    let mut sg = if a1 > a0 { 1.0 } else { -1.0 };
    // in the present direction, and in the other one
    let fits = [(cu + sg * sv, cv - sg * su), (cu - sg * sv, cv + sg * su)];
    let r = fits.map(|(a, b): (f64, f64)| (a * a + b * b).sqrt());
    let turn = usize::from(r[1] > r[0] * (1.0 + TIE));
    if r[turn] <= TIE * size {
        return q; // no start is better than another
    }
    let (a, b) = fits[turn];
    // the angle, from `u` toward `v`, where the outline starts
    let de = libm::atan2(b, a);
    if turn == 0 && de.abs() <= TIE {
        return q; // the present start is the best one
    }
    let (co, si) = (libm::cos(de), libm::sin(de));
    if turn == 1 {
        sg = -sg;
    }
    let turned = Piece::Arc {
        center: *center,
        radius: *radius,
        a0: 0.0,
        a1: sg * TAU,
        u: std::array::from_fn(|k| co * u[k] + si * v[k]),
        v: std::array::from_fn(|k| -si * u[k] + co * v[k]),
    };
    (vec![turned], q.1)
}

/// The closed sections with their starts and directions moved so that they fit. The
/// first section with a corner stays; each other one, outward from it, moves to fit
/// its neighbour. When all are circles the first one stays. Without `corners`, only the
/// circles move.
fn line_up(secs: Vec<Section>, kinds: &[Kind], corners: bool) -> Vec<Section> {
    let mut out = secs;
    let solid: Vec<usize> = (0..out.len()).filter(|&i| kinds[i] != Kind::Point).collect();
    let k = solid.iter().position(|&i| !is_circle(&out[i].0)).unwrap_or(0);
    let left: Vec<usize> = solid[..=k].iter().rev().copied().collect();
    for run in [&solid[k..], &left[..]] {
        for w in run.windows(2) {
            let (p, q) = (out[w[0]].clone(), out[w[1]].clone());
            if is_circle(&q.0) {
                out[w[1]] = phase(&p, q);
                continue;
            }
            if !corners {
                continue;
            }
            let mut cost = misfit(&p, q.clone(), f64::INFINITY);
            let back: Vec<Piece> = q.0.iter().rev().map(backward).collect();
            for start in [&q.0, &back].into_iter().flat_map(|x| starts(x)) {
                let lim = cost * (1.0 - TIE);
                let c = misfit(&p, (start.clone(), q.1.clone()), lim);
                if c < lim {
                    out[w[1]] = (start, q.1.clone());
                    cost = c;
                }
            }
        }
    }
    out
}

/// The matched pieces of `secs`, in the frame of the loft.
fn joined(secs: &[Section]) -> Vec<Vec<Piece>> {
    split(secs).iter().zip(secs).map(|(p, s)| curve::transform_pieces(p, &s.1)).collect()
}

/// The matched pieces of three or more sections, in the frame of the loft. `secs`
/// holds one [`section`] for each. `Err` when no surface joins them.
pub fn matched(secs: Vec<Result<Section, &'static str>>) -> Result<Vec<Vec<Piece>>, String> {
    let secs = secs
        .into_iter()
        .enumerate()
        .map(|(i, s)| s.map_err(|e| format!("E-CAP: the {} `loft` profile {e}", ordinal(i))))
        .collect::<Result<Vec<Section>, String>>()?;
    let mut curves = joined(&secs);
    let mut rows = section_samples(&curves);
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
        // a start on a whole circle is no intent of the author, so circles always line up
        if secs.iter().any(|s| is_circle(&s.0)) {
            curves = joined(&line_up(secs.clone(), &kinds, false));
            rows = section_samples(&curves);
        }
        let mut joints = Vec::new();
        let mut at = 0;
        for m in span_steps(&curves) {
            joints.push(at);
            at += m;
        }
        let agree = (0..rows.len() - 1).all(|i| {
            kinds[i..i + 2].contains(&Kind::Point) || !turned(&rows[i], &rows[i + 1], &joints)
        });
        if !agree {
            return Ok(joined(&line_up(secs, &kinds, true)));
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
    let na = if ruled { 1 } else { across(curves) };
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
    let (verts, _) = grid(curves, ruled, if ruled { 1 } else { across(curves) });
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

    /// A square, a circle, a square: the circle starts at the first corner of the square,
    /// which is `atan2` of its first Fourier coefficients, with no `rotz` by the author.
    #[test]
    fn a_circle_takes_the_start_that_fits_the_square() {
        let quad = |w: f64, z: f64| -> Result<Section, &'static str> {
            Ok(sec(&[[-w, -w, z], [w, -w, z], [w, w, z], [-w, w, z], [-w, -w, z]]))
        };
        let disc = Piece::Arc {
            center: [0.0, 0.0, 0.5],
            radius: 0.3,
            a0: 0.0,
            a1: core::f64::consts::TAU,
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
        };
        let got = matched(vec![quad(0.3, 0.0), Ok((vec![disc], Mat4::IDENT)), quad(0.2, 1.0)]);
        let got = got.unwrap();
        let s = 0.3 * 0.5f64.sqrt();
        for (pc, want) in got[1].iter().zip([[-s, -s], [s, -s], [s, s], [-s, s]]) {
            assert!(dist3(curve::piece_point(pc, 0.0), [want[0], want[1], 0.5]) < 1e-15);
        }
        // the squares do not move
        assert_eq!(curve::piece_point(&got[0][0], 0.0), [-0.3, -0.3, 0.0]);
    }

    /// `round(r)` at the four corners of a rectangle: length `2(w + h) − 8r + 2πr`.
    #[test]
    fn a_rounded_rectangle_is_lines_and_arcs() {
        let (x, y) = (0.5, 0.3);
        let q = lines(&[[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0], [-x, -y, 0.0]]);
        let out = corners(&q, 0.15, false).unwrap();
        assert_eq!(out.len(), 9);
        let total: f64 = out.iter().map(curve::piece_length).sum();
        let want = 2.0 * 1.6 - 8.0 * 0.15 + core::f64::consts::TAU * 0.15;
        assert!((total - want).abs() < 1e-14, "{total} {want}");
        assert_eq!(corners(&q, 0.31, false).unwrap_err(), OVERLAP);
    }
}
