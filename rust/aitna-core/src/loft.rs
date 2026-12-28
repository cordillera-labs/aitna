//! The section correspondence of `loft(a, b)` — the twin of `aitna/bpy/loft.py`.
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
use crate::geo::Piece;
use crate::mat4::{Mat4, Vec3};
use crate::pathmath::neumaier_sum;
use crate::shade::{dot, sub, unit};
use crate::vecnorm::dist3;

/// Two joints whose arc-length fractions differ by less than this are ONE joint.
const JOINT_EPS: f64 = 1e-9;
/// The threshold of `chart::closed_loop3`.
const CLOSED_EPS: f64 = 1e-6;

pub const TOPOLOGY_MSG: &str = "E-CAP: loft profiles must agree topologically: both open \
     Paths or both closed loops — can't loft a closed loop to an open curve (§9.4)";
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
