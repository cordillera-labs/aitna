//! The detail of an exported mesh: `low`, `standard` or `high`
//! (`agent-plans/2026-12-31-export-quality.md`).
//!
//! A value, a chart, a seat and the IR have no detail. They read the curves at the fixed counts
//! (op-sem §3.7.1), and `standard` is those counts. Only the export makes a mesh inside
//! [`Detail::run`]. There, a curve takes the count that keeps its chords within one length `ε` of
//! it. `low` never takes more than the fixed count, and `high` never fewer, so a large circle does
//! not get finer at `low`.
//!
//! The count of a circle is a function of its radius in the world alone. So two parts that share a
//! circle have the same points on it.

use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, TAU};

use crate::geo::Piece;
use crate::mat4::Mat4;

/// `ε` of `low`, as a part of the diagonal of the box around the model.
pub const LOW: f64 = 2e-4;
/// `ε` of `high`.
pub const HIGH: f64 = 5e-5;

/// A level of `--geometry-detail`, which is [`Level::detail`], or of `--texture-detail`, which is
/// [`crate::raster_budget::Budget::at`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    Low,
    #[default]
    Standard,
    High,
}

impl Level {
    pub fn of(name: &str) -> Option<Level> {
        Some(match name {
            "low" => Level::Low,
            "standard" => Level::Standard,
            "high" => Level::High,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Standard => "standard",
            Level::High => "high",
        }
    }

    /// The detail for a model with the diagonal `size`. `None` is the fixed counts.
    pub fn detail(self, size: f64) -> Option<Detail> {
        match self {
            Level::Low => Some(Detail { high: false, eps: LOW * size }),
            Level::Standard => None,
            Level::High => Some(Detail { high: true, eps: HIGH * size }),
        }
        .filter(|d| d.eps > 0.0 && d.eps.is_finite())
    }
}

/// `low` or `high`, with its largest distance from a curve to a chord, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
    high: bool,
    pub eps: f64,
}

/// The detail of this thread. `here` is the scale from the frame of the node to the world, and
/// `outer` is the scale of the frames that a node put aside to work in its own frame.
#[derive(Clone, Copy)]
struct State {
    detail: Detail,
    outer: f64,
    here: f64,
}

thread_local! {
    static STATE: Cell<Option<State>> = const { Cell::new(None) };
}

/// Puts the state of before back, also after a panic.
pub(crate) struct Back(Option<State>);

impl Drop for Back {
    fn drop(&mut self) {
        STATE.with(|s| s.set(self.0));
    }
}

fn swap(new: Option<State>) -> Back {
    Back(STATE.with(|s| s.replace(new)))
}

impl Detail {
    /// The word of `--geometry-detail`.
    pub fn name(self) -> &'static str {
        if self.high {
            "high"
        } else {
            "low"
        }
    }

    /// Run `f`, which makes a mesh, at this detail.
    pub fn run<R>(self, f: impl FnOnce() -> R) -> R {
        run(Some(self), f)
    }
}

/// [`Detail::run`], or `f` at `standard`, also inside another detail.
pub fn run<R>(detail: Option<Detail>, f: impl FnOnce() -> R) -> R {
    let _back = swap(detail.map(|detail| State { detail, outer: 1.0, here: 1.0 }));
    f()
}

/// The detail of this thread.
pub(crate) fn current() -> Option<Detail> {
    STATE.with(Cell::get).map(|s| s.detail)
}

/// A node realizes under `mat`, in the frame that [`aside`] left.
pub(crate) fn frame(mat: &Mat4) -> Option<Back> {
    let s = STATE.with(Cell::get)?;
    let long = |c: usize| (0..3).map(|r| mat.m[4 * r + c] * mat.m[4 * r + c]).sum::<f64>().sqrt();
    Some(swap(Some(State { here: s.outer * long(0).max(long(1)).max(long(2)), ..s })))
}

/// Run `f`, which starts again at the identity, for a mesh that the node moves later.
pub(crate) fn aside<R>(f: impl FnOnce() -> R) -> R {
    let _back = STATE.with(Cell::get).map(|s| swap(Some(State { outer: s.here, ..s })));
    f()
}

/// The bits that a store adds to its key, or nothing at `standard`.
pub(crate) fn key() -> Vec<u64> {
    STATE.with(Cell::get).map_or(Vec::new(), |s| {
        vec![u64::from(s.detail.high), s.detail.eps.to_bits(), s.here.to_bits()]
    })
}

/// Is this thread inside a mesh of `low` or `high`?
pub(crate) fn on() -> bool {
    STATE.with(Cell::get).is_some()
}

/// The count for a curve that has `fixed` steps at `standard`. `need` gives the count that `ε`
/// asks for, from `ε` in the frame of the curve.
fn count(fixed: usize, need: impl FnOnce(f64) -> f64) -> usize {
    let Some(s) = STATE.with(Cell::get) else { return fixed };
    // two equal radii after different arithmetic differ in the last bits
    let n = (need(s.detail.eps / s.here) * (1.0 - 1e-9)).ceil().clamp(1.0, 4096.0) as usize;
    if s.detail.high { n.max(fixed) } else { n.min(fixed) }
}

/// The steps of an arc of radius `r` and angle `turn`, before they are a whole number.
fn arc(r: f64, turn: f64, eps: f64) -> f64 {
    if r > eps { turn / (2.0 * libm::acos(1.0 - eps / r)) } else { 1.0 }
}

/// The steps of a whole circle, a multiple of 4 from 8 up.
fn whole(r: f64, eps: f64) -> f64 {
    ((arc(r, TAU, eps) * (1.0 - 1e-9) / 4.0).ceil() * 4.0).max(8.0)
}

/// The steps of a circle of radius `r`.
pub(crate) fn ring(r: f64, fixed: usize) -> usize {
    count(fixed, |eps| whole(r.abs(), eps))
}

/// The steps of a part `turn` of a circle, which are its part of the steps of the circle.
pub(crate) fn sector(r: f64, turn: f64, fixed: usize) -> usize {
    count(fixed, |eps| whole(r.abs(), eps) * turn.abs() / TAU)
}

/// The steps of the quarter turn of a `round(r)`. One step is a `bevel`.
pub(crate) fn round(r: f64, fixed: usize) -> usize {
    count(fixed, |eps| arc(r, FRAC_PI_2, eps).max(2.0))
}

/// The cosine of the largest turn of a path in one step of a bent solid: 1/48 of a turn, and half or
/// twice as many at `high` and `low`.
pub(crate) fn step_cos() -> f64 {
    // cos(tau / 48), cos(tau / 96) and cos(tau / 24)
    match STATE.with(Cell::get) {
        None => 0.991_444_861_373_810_4,
        Some(s) if s.detail.high => 0.997_858_923_238_603_5,
        Some(_) => 0.965_925_826_289_068_3,
    }
}

/// The steps of a curve over a unit parameter whose second derivative is at most `bend`: a chord
/// over `1/n` is within `bend / 8n²` of the curve.
pub(crate) fn curve(bend: f64, fixed: usize) -> usize {
    count(fixed, |eps| (bend / (8.0 * eps)).sqrt())
}

/// The steps of one piece of a path, with `fixed` at `standard`.
pub(crate) fn piece(pc: &Piece, fixed: usize) -> usize {
    if STATE.with(Cell::get).is_none() {
        return fixed;
    }
    let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let at = |f: &dyn Fn(usize) -> f64| len(std::array::from_fn(f));
    match pc {
        Piece::Line { .. } => fixed,
        Piece::Arc { radius, a0, a1, u, v, .. } => {
            let (r, turn) = (radius * len(*u).max(len(*v)), (a1 - a0).abs());
            if turn == TAU { ring(r, fixed) } else { sector(r, turn, fixed) }
        }
        Piece::QuadBez { p0, p1, p2 } => curve(at(&|k| 2.0 * (p0[k] - 2.0 * p1[k] + p2[k])), fixed),
        // the second derivative of a cubic is a line, so its largest length is at an end
        Piece::Cubic { c2, c3, .. } => {
            curve(at(&|k| 2.0 * c2[k]).max(at(&|k| 2.0 * c2[k] + 6.0 * c3[k])), fixed)
        }
    }
}

/// The step of the lattice of a soft form. `least` is its least feature, and `fixed` the step at
/// `standard`. A step stays between 1/400 and 1/40 of the size, and `low` keeps each feature.
pub(crate) fn lattice(size: f64, least: f64, fixed: f64) -> f64 {
    let Some(s) = STATE.with(Cell::get) else { return fixed };
    // a cell of the step `h` is within `h²/8ρ` of a surface with the radius `ρ`
    let h = (8.0 * s.detail.eps / s.here * least / 0.18).sqrt();
    if s.detail.high { h.clamp(size / 400.0, fixed.max(size / 400.0)) } else { h.clamp(fixed, (1.5 * fixed).min(size / 40.0).max(fixed)) }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    const LOW_1: Detail = Detail { high: false, eps: 2e-4 };
    const HIGH_1: Detail = Detail { high: true, eps: 5e-5 };

    #[test]
    fn a_circle_keeps_its_chords_within_the_error() {
        for d in [LOW_1, HIGH_1] {
            for r in [1e-5, 0.003, 0.01, 0.05, 0.2, 0.7] {
                let n = d.run(|| ring(r, 48));
                let off = r * (1.0 - libm::cos(PI / n as f64));
                assert!(n % 4 == 0 && n >= 8, "{r}: {n}");
                assert!(off <= d.eps || (!d.high && n == 48), "{r}: {n} steps are {off} off");
                assert!(if d.high { n >= 48 } else { n <= 48 }, "{r}: {n}");
            }
        }
        assert_eq!(ring(0.7, 48), 48, "no detail is the fixed count");
    }

    #[test]
    fn the_count_reads_the_radius_in_the_world() {
        let scaled = |s: f64, r: f64| {
            LOW_1.run(|| {
                let _f = frame(&Mat4::scale_uniform(s));
                aside(|| {
                    let _g = frame(&Mat4::IDENT);
                    ring(r, 48)
                })
            })
        };
        assert_eq!(scaled(10.0, 0.003), LOW_1.run(|| ring(0.03, 48)));
        assert_eq!(scaled(0.1, 0.3), LOW_1.run(|| ring(0.03, 48)));
        assert!(LOW_1.run(|| ring(0.003, 48)) < LOW_1.run(|| ring(0.03, 48)));
    }

    #[test]
    fn a_quarter_has_the_points_of_its_circle() {
        let both = |d: Detail, r: f64| d.run(|| (ring(r, 48), sector(r, FRAC_PI_2, 24)));
        for r in [0.01, 0.05] {
            let (all, part) = both(LOW_1, r);
            assert_eq!(all, 4 * part, "{r}");
        }
        // the circle needs 88 steps, and `low` gives each curve no more than `standard` does
        assert_eq!(both(LOW_1, 0.3), (48, 22));
    }
}
