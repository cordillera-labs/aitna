//! The path of a `bend`, and the way back from a bent solid to the straight one (op-sem §3.6, "The
//! bend"). The twin is the class `Rail` of `aitna/bend.py`.
//!
//! [`Rail::map`] is `B` of [`crate::bend`], and [`Rail::back`] is its inverse. A mesh keeps a [`Way`]
//! for the solids that a `bend` made, so that a later cut shows the grain of the bent wood.

use std::rc::Rc;

use crate::frame_law::{self, axes_up, posed};
use crate::geo::{Geo, Piece};
use crate::mat4::{Mat4, Vec3};
use crate::normal_field::{add, cross, dot, len, muls, sub};

/// A point this near to a plane lies on it, as a part of the length of the path.
const ON: f64 = 1e-6;

/// Two unit tangents closer than this (sine of the angle, about 0.06°) are one
/// tangent: the outline is smooth at the point they share.
pub const SMOOTH_SIN: f64 = 1.0e-3;

/// `a / |a|`. The twin divides too, and `shade::unit` multiplies: the last bits differ.
pub(crate) fn unit(a: Vec3) -> Vec3 {
    let l = len(a);
    if l > 1e-300 && l.is_finite() { a.map(|x| x / l) } else { [0.0; 3] }
}

/// `steps`, with more of them on each piece that turns by more than `most` (its cosine) in one
/// step. A sweep of a thin profile does not show such a turn, and a thick solid does.
pub fn fine(pieces: &[Piece], steps: &[usize], most: f64) -> Vec<usize> {
    let at = |pc: &Piece, t: f64| unit(crate::curve::piece_deriv(pc, t));
    let turns = |pc: &Piece, n: usize| {
        let ts: Vec<Vec3> = (0..=n).map(|i| at(pc, i as f64 / n as f64)).collect();
        ts.windows(2).any(|w| dot(w[0], w[1]) < most - 1e-9)
    };
    pieces
        .iter()
        .zip(steps)
        .map(|(pc, &n)| {
            // a turn with no speed stays a sharp one, so the count has an end
            (0..6).map(|k| n << k).find(|&n| !turns(pc, n)).unwrap_or(n << 6)
        })
        .collect()
}

/// The curvature vector of a piece: `κ` times the direction to the centre of the turn.
fn curvature(pc: &Piece, t: f64) -> Vec3 {
    let p2: Vec3 = match pc {
        Piece::Line { .. } => return [0.0; 3],
        Piece::Arc { center, a0, a1, .. } => {
            muls(sub(*center, crate::curve::piece_point(pc, t)), (a1 - a0) * (a1 - a0))
        }
        Piece::QuadBez { p0, p1, p2 } => std::array::from_fn(|k| 2.0 * (p2[k] - 2.0 * p1[k] + p0[k])),
        Piece::Cubic { c2, c3, .. } => std::array::from_fn(|k| 2.0 * c2[k] + 6.0 * c3[k] * t),
    };
    let p1 = crate::curve::piece_deriv(pc, t);
    let v2 = dot(p1, p1);
    if v2 <= 0.0 {
        return [0.0; 3];
    }
    muls(sub(p2, muls(p1, dot(p1, p2) / v2)), 1.0 / v2)
}

/// One step of the path: `C`, `T`, `X` and `Y` at its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Station {
    pub(crate) s: f64,
    p: Vec3,
    t: Vec3,
    x: Vec3,
    y: Vec3,
}

/// The path of a bend, at the steps that a `sweep` along it takes.
#[derive(Debug, PartialEq)]
pub struct Rail {
    pub(crate) at: Vec<Station>,
    /// The stations where the path has a corner.
    pub(crate) corners: Vec<usize>,
    /// The curvature of the path at five places of each step.
    bow: Vec<[Vec3; 5]>,
    pub(crate) closed: bool,
}

/// The exact length of the path.
pub fn length(path: &[Piece]) -> f64 {
    crate::pathmath::neumaier_sum(path.iter().map(crate::curve::piece_length))
}

impl Rail {
    /// The path of a `Geo::Bend`, at the steps of its mesh (`bent.py::rail`).
    pub fn of(g: &Geo) -> Result<Rail, String> {
        let Geo::Bend { path, up, .. } = g else { return Err("a `bend` has a path".into()) };
        let steps: Vec<usize> = path.iter().map(crate::curve::canonical_steps).collect();
        Rail::new(path, &fine(path, &steps, crate::detail::step_cos()), *up)
    }

    /// The path at `steps[i]` steps for the piece `i`.
    pub fn new(path: &[Piece], steps: &[usize], up: Option<Vec3>) -> Result<Rail, String> {
        if path.is_empty() || length(path) <= 0.0 {
            return Err("E-ARG: the path of a `bend` has no length".into());
        }
        let mut pts = crate::curve::sample_steps(path, steps);
        let mut sides = path_sides_at(path, &pts, steps);
        let mut s = vec![0.0];
        for (pc, &n) in path.iter().zip(steps) {
            let from = s[s.len() - 1];
            s.extend((1..=n).map(|i| from + crate::curve::piece_partial_length(pc, i as f64 / n as f64)));
        }
        let mut bow: Vec<[Vec3; 5]> = path
            .iter()
            .zip(steps)
            .flat_map(|(pc, &n)| (0..n).map(move |i| (pc, i, n)))
            .map(|(pc, i, n)| std::array::from_fn(|q| curvature(pc, (i as f64 + q as f64 / 4.0) / n as f64)))
            .collect();
        // two equal points of a `catmull` make steps with no length
        let least = 1e-3 * ON * s[s.len() - 1];
        for i in (1..s.len()).rev() {
            if s[i] - s[i - 1] <= least {
                s.remove(i);
                pts.remove(i);
                sides.remove(i - 1);
                bow.remove(i - 1);
            }
        }
        let last = pts.len() - 1;
        let frames = frame_law::rail_frames(&pts, [Some(sides[0].0), Some(sides[last - 1].1)], up);
        let mut corners = Vec::new();
        let at: Vec<Station> = (0..=last)
            .map(|i| {
                let (a, b) = (sides[i.max(1) - 1].1, sides[i.min(last - 1)].0);
                let t = match i {
                    0 => b,
                    _ if i == last => a,
                    _ => {
                        if !smooth_join(a, b) {
                            corners.push(i);
                        }
                        unit(add(a, b))
                    }
                };
                let x = match up.and_then(|up| axes_up(t, up)) {
                    Some((x, _)) => x,
                    None => posed(frames[i].1, t),
                };
                Station { s: s[i], p: pts[i], t, x, y: cross(t, x) }
            })
            .collect();
        Ok(Rail { at, corners, bow, closed: frame_law::is_loop(&pts) })
    }

    pub fn length(&self) -> f64 {
        self.at[self.at.len() - 1].s
    }

    /// A box around the box `lo` to `hi` after the bend, with `x = 0` at the length `x0`.
    pub fn bounds(&self, lo: Vec3, hi: Vec3, x0: f64) -> (Vec3, Vec3) {
        let (from, to) = (lo[0] + x0, hi[0] + x0);
        let inside = self.at.iter().map(|a| a.s).filter(|s| *s > from && *s < to);
        let mut out = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for s in [from, to].into_iter().chain(inside) {
            for (y, z) in [(lo[1], lo[2]), (hi[1], lo[2]), (hi[1], hi[2]), (lo[1], hi[2])] {
                let p = self.map(self.step(s), s, y, z).0;
                for (k, x) in p.into_iter().enumerate() {
                    out.0[k] = out.0[k].min(x);
                    out.1[k] = out.1[k].max(x);
                }
            }
        }
        out
    }

    /// The step that holds `s`: 0 is before the path, and `at.len()` after it.
    pub(crate) fn step(&self, s: f64) -> usize {
        self.at.partition_point(|a| a.s <= s)
    }

    /// `B` in the step `k`, and its derivative along the path.
    pub(crate) fn map(&self, k: usize, s: f64, y: f64, z: f64) -> (Vec3, [Vec3; 3]) {
        let n = self.at.len();
        if k == 0 || k == n {
            let a = &self.at[k.min(n - 1)];
            let p = add(add(a.p, muls(a.t, s - a.s)), add(muls(a.x, y), muls(a.y, z)));
            return (p, [a.t, a.x, a.y]);
        }
        let (a, b) = (&self.at[k - 1], &self.at[k]);
        let f = (s - a.s) / (b.s - a.s);
        let mix = |u: Vec3, v: Vec3| add(muls(u, 1.0 - f), muls(v, f));
        let ring = |c: &Station| add(c.p, add(muls(c.x, y), muls(c.y, z)));
        let d = 1.0 / (b.s - a.s);
        let turn = add(muls(sub(b.x, a.x), y * d), muls(sub(b.y, a.y), z * d));
        (mix(ring(a), ring(b)), [add(unit(mix(a.t, b.t)), turn), unit(mix(a.x, b.x)), unit(mix(a.y, b.y))])
    }

    /// The part of its length that the solid keeps at the length `s` and the place `(y, z)` of the
    /// step `k`, and the curvature there.
    pub(crate) fn kept(&self, k: usize, s: f64, y: f64, z: f64) -> (f64, f64) {
        let (a, b) = (&self.at[k - 1], &self.at[k]);
        let f = ((s - a.s) / (b.s - a.s)).clamp(0.0, 1.0);
        let off = |c: &Station| add(muls(c.x, y), muls(c.y, z));
        let q = (4.0 * f).min(3.0).floor();
        let (bow, g) = (&self.bow[k - 1], 4.0 * f - q);
        let bow = add(muls(bow[q as usize], 1.0 - g), muls(bow[q as usize + 1], g));
        (1.0 - dot(bow, add(muls(off(a), 1.0 - f), muls(off(b), f))), len(bow))
    }
    /// The station within [`ON`] of the length `s`, or `s` itself.
    pub(crate) fn snap(&self, s: f64) -> f64 {
        let (k, n, on) = (self.step(s), self.at.len(), ON * self.length());
        let near = [k.max(1) - 1, k.min(n - 1)].map(|i| self.at[i].s);
        near.into_iter().find(|a| (a - s).abs() <= on).unwrap_or(s)
    }

    /// How far `p` lies after the plane of the station `i`.
    pub(crate) fn past(&self, i: usize, p: Vec3) -> f64 {
        dot(sub(p, self.at[i].p), self.at[i].t)
    }

    /// The straight place of a point in the plane of the station `i`.
    pub(crate) fn ring(&self, i: usize, p: Vec3) -> Vec3 {
        let a = &self.at[i];
        let d = sub(p, a.p);
        [a.s, dot(d, a.x), dot(d, a.y)]
    }

    /// The inverse of [`Rail::map`]: the step of the point `p`, and its straight place `(s, y, z)`.
    ///
    /// The search starts in the step `k`. A straight segment in the solid goes through the plane of a
    /// station one time at most, so the walk from one end of an edge finds the other end. A point has a
    /// place on each turn of a coil, and the walk takes the one on the turn that it starts from.
    pub(crate) fn back(&self, k: usize, p: Vec3) -> (usize, Vec3) {
        let n = self.at.len();
        let from = k.min(n);
        let mut k = from;
        while k < n && self.past(k, p) > 0.0 {
            k += 1;
        }
        while k <= from && k > 0 && self.past(k - 1, p) < 0.0 {
            k -= 1;
        }
        if k == 0 || k == n {
            let a = &self.at[k.min(n - 1)];
            let d = sub(p, a.p);
            return (k, [a.s + dot(d, a.t), dot(d, a.x), dot(d, a.y)]);
        }
        let (a, b) = (&self.at[k - 1], &self.at[k]);
        let at = |f: f64| {
            let mix = |u: Vec3, v: Vec3| add(muls(u, 1.0 - f), muls(v, f));
            (sub(p, mix(a.p, b.p)), mix(a.x, b.x), mix(a.y, b.y))
        };
        let off = |f: f64| {
            let (d, x, y) = at(f);
            dot(d, cross(x, y))
        };
        // the secant between two places that hold the answer, and a half step each third time
        let (mut lo, mut hi, mut u, mut v) = (0.0, 1.0, off(0.0), off(1.0));
        for i in 0..40 {
            if u <= 0.0 || v >= 0.0 || hi - lo < 1e-13 {
                break;
            }
            let f = if i % 3 == 2 { 0.5 * (lo + hi) } else { lo + (hi - lo) * u / (u - v) };
            let w = off(f);
            if w > 0.0 { (lo, u) = (f, w) } else { (hi, v) = (f, w) }
        }
        let f = if u <= 0.0 { lo } else if v >= 0.0 { hi } else { lo + (hi - lo) * u / (u - v) };
        let (d, x, y) = at(f);
        let (xx, xy, yy, dx, dy) = (dot(x, x), dot(x, y), dot(y, y), dot(d, x), dot(d, y));
        let det = xx * yy - xy * xy;
        (k, [a.s + (b.s - a.s) * f, (yy * dx - xy * dy) / det, (xx * dy - xy * dx) / det])
    }
}

/// One `bend` of a [`Way`]: `into` takes a point to the frame of the bend, `rail` takes it back, and
/// `x = 0` lies at the length `at`.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub(crate) into: Mat4,
    pub(crate) rail: Rc<Rail>,
    pub(crate) at: f64,
}

/// The exact way from a point of a bent solid to its texture space: back through each `bend`, the
/// outermost first, and then `last`. Each triangle of the solid has an affine map too, which is this way
/// on that triangle only.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub(crate) turns: Vec<Turn>,
    pub(crate) last: Mat4,
}

impl Way {
    /// The way of a solid that `rail` bends now. Before the bend it had the way `old`, or the map `map`.
    pub fn bent(rail: &Rc<Rail>, at: f64, old: Option<&Way>, map: &Mat4) -> Way {
        let turn = Turn { into: Mat4::IDENT, rail: Rc::clone(rail), at };
        let (rest, last) = old.map_or((&[][..], map), |w| (&w.turns[..], &w.last));
        Way { turns: std::iter::once(turn).chain(rest.iter().cloned()).collect(), last: last.clone() }
    }

    /// The way `p → left · way(right · p)`.
    pub fn moved(&self, left: &Mat4, right: &Mat4) -> Way {
        let mut out = self.clone();
        out.turns[0].into = out.turns[0].into.matmul(right);
        out.last = left.matmul(&out.last);
        out
    }

    /// The way with the bends left out. It puts two ways in an order.
    pub(crate) fn plain(&self) -> Mat4 {
        self.turns.iter().rev().fold(self.last.clone(), |m, t| m.matmul(&t.into))
    }

    /// Are the two ways one, within `tol` in each entry?
    pub(crate) fn near(&self, o: &Way, tol: f64) -> bool {
        let close = |a: &Mat4, b: &Mat4| a.m.iter().zip(b.m).all(|(x, y)| (x - y).abs() < tol);
        let turn = |(a, b): (&Turn, &Turn)| (a.at - b.at).abs() < tol && close(&a.into, &b.into) && a.rail == b.rail;
        self.turns.len() == o.turns.len() && close(&self.last, &o.last) && self.turns.iter().zip(&o.turns).all(turn)
    }
}

/// Is the outline smooth where a side that ends with tangent `t0` meets a side
/// that starts with tangent `t1`?
pub fn smooth_join(t0: Vec3, t1: Vec3) -> bool {
    dot(t0, t1) > 0.0 && len(cross(t0, t1)) < SMOOTH_SIN
}

/// The tangents at the two ends of each step of the polyline `pts` that
/// samples `pieces`. With no pieces, or with pieces that do not sample to
/// `pts`, each step is a straight line: the outline is then the polyline.
pub fn path_sides(pieces: &[crate::geo::Piece], pts: &[Vec3]) -> Vec<(Vec3, Vec3)> {
    let steps: Vec<usize> = pieces.iter().map(crate::curve::canonical_steps).collect();
    path_sides_at(pieces, pts, &steps)
}

/// [`path_sides`] with `steps[i]` steps for piece `i`.
pub(crate) fn path_sides_at(
    pieces: &[crate::geo::Piece],
    pts: &[Vec3],
    steps: &[usize],
) -> Vec<(Vec3, Vec3)> {
    use crate::curve::piece_deriv;
    use crate::normal_field::unit as plain;
    let mut out: Vec<(Vec3, Vec3)> = pts
        .windows(2)
        .map(|w| {
            let c = plain(sub(w[1], w[0]));
            (c, c)
        })
        .collect();
    if steps.iter().sum::<usize>() != out.len() {
        return out;
    }
    let mut k = 0;
    for (pc, &n) in pieces.iter().zip(steps) {
        for i in 0..n {
            let c = out[k].0;
            // a curve can stop at a point (a zero derivative); its chord then
            // gives the direction
            let at = |t: f64| {
                let d = plain(piece_deriv(pc, t));
                if dot(d, c) > 0.0 { d } else { c }
            };
            out[k] = (at(i as f64 / n as f64), at((i + 1) as f64 / n as f64));
            k += 1;
        }
    }
    out
}
