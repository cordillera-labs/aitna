//! The points of a bent solid that reach the farthest in a direction (op-sem §3.6, "The bend").
//!
//! ```text
//! B(x, y, z) = C(s) + y·X(s) + z·Y(s),    s = x + x0
//! ```
//!
//! On a path in ONE plane the axes `X` and `Y` turn about the normal `n` of the plane, so each of
//! them is a fixed sum of `n` and `n × T`, and no step of a mesh is in them. Then `∂B/∂s = λ·T`, and
//! `λ > 0` because the kernel refuses a solid that folds. So `d·B` is stationary in `s` only where
//! the path is square to `d`, at the same `s` for each `(y, z)`. The Python twin is
//! `aitna/bpy/bent_extent.py`.

use crate::curve;
use crate::frame_law;
use crate::geo::{Geo, Piece};
use crate::geom::as_mat4;
use crate::loft;
use crate::mat4::{DirLaw, Mat4, Vec3};
use crate::outlines::{add, cross, dot, facing, len, mul, param, sub, vec3};

/// Why there is no proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    Bend,
    Cut,
    Bevel,
}

fn unit(a: Vec3) -> Result<Vec3, No> {
    let n = len(a);
    if n <= 1e-300 { Err(No::Bend) } else { Ok(mul(a, 1.0 / n)) }
}

fn axis(i: usize) -> Vec3 {
    let mut e = [0.0; 3];
    e[i] = 1.0;
    e
}

/// The directions that hold a piece: it lies in the plane that they span.
fn spans(pc: &Piece) -> Vec<Vec3> {
    match pc {
        Piece::Line { a, b } => vec![sub(*b, *a)],
        Piece::Arc { u, v, .. } => vec![*u, *v],
        Piece::QuadBez { p0, p1, p2 } => vec![sub(*p1, *p0), sub(*p2, *p1)],
        Piece::Cubic { c1, c2, c3, .. } => vec![*c1, *c2, *c3],
    }
}

/// The path of a bend: a point, and the direction there, at each length.
struct Way<'g> {
    pieces: &'g [Piece],
    start: Vec<f64>,
    total: f64,
    /// The directions at the two ends.
    ends: [Vec3; 2],
    /// The normal of the plane, and `X` and `Y` as sums of it and `n × T`.
    n: Vec3,
    x: [f64; 2],
    y: [f64; 2],
}

/// `(s, point, direction)`.
type Station = (f64, Vec3, Vec3);

impl<'g> Way<'g> {
    fn new(pieces: &'g [Piece], up: Option<Vec3>) -> Result<Way<'g>, No> {
        let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else { return Err(No::Bend) };
        let (mut start, mut total) = (Vec::new(), 0.0);
        for pc in pieces {
            start.push(total);
            total += curve::piece_length(pc);
        }
        for w in pieces.windows(2) {
            let (a, b) = (curve::piece_deriv(&w[0], 1.0), curve::piece_deriv(&w[1], 0.0));
            if len(cross(a, b)) > 1e-6 * len(a) * len(b) || dot(a, b) <= 0.0 {
                return Err(No::Bend);
            }
        }
        let ends = [unit(curve::piece_deriv(first, 0.0))?, unit(curve::piece_deriv(last, 1.0))?];
        let axes = match up {
            None => frame_law::axes(ends[0]),
            Some(up) => frame_law::axes_up(ends[0], up).ok_or(No::Bend)?,
        };
        let all: Vec<Vec3> = pieces.iter().flat_map(spans).collect();
        let (mut most, mut n) = (0.0, axes.0);
        for v in &all {
            let w = cross(ends[0], *v);
            if len(w) > most {
                (most, n) = (len(w), w);
            }
        }
        if most <= 1e-9 * all.iter().map(|v| len(*v)).fold(0.0, f64::max) {
            n = axes.0; // a straight path: each normal is one
        } else {
            n = unit(n)?;
            if all.iter().any(|v| dot(*v, n).abs() > 1e-9 * len(*v)) {
                return Err(No::Bend);
            }
            // the axes keep their angle to the plane
            let closed = len(sub(curve::piece_start(first), curve::piece_end(last))) < 1e-6;
            let lean = match up {
                Some(up) => Some(unit(up)?),
                // the seam reads the points of the mesh, and a level ring does not show it
                None => closed.then_some([0.0, 0.0, 1.0]),
            };
            if lean.is_some_and(|l| dot(l, n).abs() > 1e-9 && len(cross(l, n)) > 1e-9) {
                return Err(No::Bend);
            }
        }
        let side = cross(n, ends[0]);
        let on = |a: Vec3| [dot(a, n), dot(a, side)];
        Ok(Way { pieces, start, total, ends, n, x: on(axes.0), y: on(axes.1) })
    }

    /// The point and the direction at the length `s`. The path goes on straight at its ends.
    fn at(&self, s: f64) -> Result<Station, No> {
        let last = self.pieces.len() - 1;
        if s <= 0.0 {
            return Ok((s, add(curve::piece_start(&self.pieces[0]), mul(self.ends[0], s)), self.ends[0]));
        }
        if s >= self.total {
            let beyond = mul(self.ends[1], s - self.total);
            return Ok((s, add(curve::piece_end(&self.pieces[last]), beyond), self.ends[1]));
        }
        let i = (0..=last).rev().find(|&i| i == 0 || self.start[i] <= s).unwrap_or(0);
        let pc = &self.pieces[i];
        let t = curve::piece_invert(pc, s - self.start[i], curve::piece_length(pc));
        Ok((s, curve::piece_point(pc, t), unit(curve::piece_deriv(pc, t))?))
    }

    fn axes(&self, t: Vec3) -> [Vec3; 2] {
        let side = cross(self.n, t);
        [self.x, self.y].map(|[a, b]| add(mul(self.n, a), mul(side, b)))
    }

    /// The two ends, the joints of the path, the places where it is square to `d`, and the places
    /// between them.
    fn stations(&self, a: f64, b: f64, d: Vec3) -> Result<Vec<Station>, No> {
        let mut at = vec![self.at(a)?, self.at(b)?];
        for &s in self.start.iter().chain([&self.total]).filter(|s| a < **s && **s < b) {
            at.push(self.at(s)?);
        }
        for (from, pc) in self.start.iter().zip(self.pieces) {
            for t in curve::piece_stationary(pc, d) {
                let s = from + curve::piece_partial_length(pc, t);
                if a < s && s < b {
                    at.push((s, curve::piece_point(pc, t), unit(curve::piece_deriv(pc, t))?));
                }
            }
        }
        at.sort_by(|u, v| u.0.total_cmp(&v.0));
        let mid: Vec<f64> = at.windows(2).map(|w| (w[0].0 + w[1].0) / 2.0).collect();
        for s in mid {
            at.push(self.at(s)?);
        }
        Ok(at)
    }
}

/// A point of the solid, before the bend and after it. `clear` is the distance on the straight
/// surface to the nearest edge.
#[derive(Clone, Copy)]
struct Item {
    q: Vec3,
    p: Vec3,
    clear: f64,
}

fn height(items: &[Item], d: Vec3) -> f64 {
    items.iter().map(|i| dot(i.p, d)).fold(f64::NEG_INFINITY, f64::max)
}

/// The items that reach the farthest.
fn top(items: Vec<Item>, d: Vec3) -> Vec<Item> {
    let h = height(&items, d);
    let size = items.iter().fold(h.abs(), |m, i| m.max(len(i.p) * len(d)));
    items.into_iter().filter(|i| dot(i.p, d) >= h - 1e-10 * size).collect()
}

/// A box as its centre and three half sides.
fn brick(g: &Geo) -> Option<(Vec3, [Vec3; 3])> {
    match g {
        Geo::Prim { kind, params, .. } if kind == "box" => {
            let (a, b) = (vec3(params, "min")?, vec3(params, "max")?);
            let (lo, hi) = ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])));
            Some((mul(add(lo, hi), 0.5), [0, 1, 2].map(|i| mul(axis(i), (hi[i] - lo[i]) / 2.0))))
        }
        Geo::Extrude { profile: Some(f), height, .. } => {
            let (mut m, mut p) = (None::<Mat4>, f.as_ref());
            while let Geo::Xf { mat, child: Some(c), .. } = p {
                m = Some(m.map_or_else(|| as_mat4(mat), |m| m.matmul(&as_mat4(mat))));
                p = c;
            }
            let Geo::Prim { kind, params, .. } = p else { return None };
            if kind != "quad" {
                return None;
            }
            let mut sides = [mul(axis(0), param(params, "w", 1.0) / 2.0), mul(axis(1), param(params, "h", 1.0) / 2.0)];
            let (rise, mut c) = (mul(facing(f)?, height / 2.0), [0.0; 3]);
            if let Some(m) = m {
                sides = sides.map(|v| m.xform_dir(v, DirLaw::Vector));
                c = m.xform_point(c);
            }
            Some((add(c, rise), [sides[0], sides[1], rise]))
        }
        _ => None,
    }
}

/// The one axis that `v` lies along.
fn level(v: Vec3) -> Option<usize> {
    let mut big = (0..3).filter(|&i| v[i].abs() > 1e-12 * len(v));
    big.next().filter(|_| big.next().is_none())
}

/// What `extent` lends: `side(g, p).0` and `least_scale`.
type Room<'f> = &'f dyn Fn(&Geo, Vec3) -> f64;
type Least = fn(&Mat4) -> f64;

struct Solid<'f> {
    way: Way<'f>,
    x0: f64,
    d: Vec3,
    room: Room<'f>,
    least: Least,
}

impl Solid<'_> {
    fn items(&self, g: &Geo, m: &Mat4) -> Result<Vec<Item>, No> {
        match g {
            Geo::Xf { mat, child: Some(c), .. } => self.items(c, &m.matmul(&as_mat4(mat))),
            Geo::Group { items, .. } | Geo::Weld { items, fillet: 0.0 } => {
                let all: Result<Vec<_>, No> = items.iter().map(|i| self.items(i, m)).collect();
                Ok(all?.concat())
            }
            Geo::Op { op, a: Some(a), b: Some(b) } if op == "union" => {
                Ok([self.items(a, m)?, self.items(b, m)?].concat())
            }
            Geo::Op { op, a: Some(a), b: Some(b) } if op == "diff" => {
                let got = self.items(a, m)?;
                if got.is_empty() {
                    return Ok(got);
                }
                if m.linear_det().abs() < 1e-15 {
                    return Err(No::Bend);
                }
                let (back, s) = (m.inverse(), (self.least)(m));
                let kept: Vec<Item> = top(got, self.d)
                    .into_iter()
                    .filter_map(|i| {
                        let free = (self.room)(b, back.xform_point(i.q)) * s;
                        (free > 1e-9 * len(i.q).max(len(i.p))).then_some(Item { clear: i.clear.min(free), ..i })
                    })
                    .collect();
                if kept.is_empty() { Err(No::Cut) } else { Ok(kept) }
            }
            Geo::Bevel { width, child: Some(c), .. } if !loft::is_rounded(g) => {
                // one box or one cylinder has no inside edge to fill
                let mut one = c.as_ref();
                while let Geo::Xf { child: Some(c), .. } = one {
                    one = c;
                }
                if !matches!(one, Geo::Prim { .. } | Geo::Extrude { .. }) {
                    return Err(No::Bend);
                }
                let grow = (0..3).map(|i| len(m.xform_dir(axis(i), DirLaw::Vector))).fold(0.0, f64::max);
                let cut = width.abs() * grow;
                let kept: Vec<Item> = top(self.items(c, m)?, self.d)
                    .into_iter()
                    .filter(|i| i.clear >= cut * (1.0 - 1e-9))
                    .map(|i| Item { clear: i.clear - cut, ..i })
                    .collect();
                if kept.is_empty() { Err(No::Bevel) } else { Ok(kept) }
            }
            Geo::Prim { kind, params, .. } if kind == "cyl" => {
                self.rod(param(params, "r", 0.5), param(params, "h", 1.0), m)
            }
            _ => self.board(brick(g).ok_or(No::Bend)?, m),
        }
    }

    fn board(&self, (c, sides): (Vec3, [Vec3; 3]), m: &Mat4) -> Result<Vec<Item>, No> {
        let (c, sides) = (m.xform_point(c), sides.map(|v| m.xform_dir(v, DirLaw::Vector)));
        let mut along = sides.map(level);
        along.sort();
        if along != [Some(0), Some(1), Some(2)] {
            return Err(No::Bend);
        }
        let half = [0, 1, 2].map(|i| sides[0][i].abs() + sides[1][i].abs() + sides[2][i].abs());
        let mut out = Vec::new();
        for (s, p, t) in self.way.stations(c[0] - half[0] + self.x0, c[0] + half[0] + self.x0, self.d)? {
            let [x, y] = self.way.axes(t);
            for j in [-1.0, 0.0, 1.0] {
                for k in [-1.0, 0.0, 1.0] {
                    let q = [s - self.x0, c[1] + j * half[1], c[2] + k * half[2]];
                    // the second smallest distance to a side: the nearest edge of the face
                    let mut off = [0, 1, 2].map(|i| half[i] - (q[i] - c[i]).abs());
                    off.sort_by(f64::total_cmp);
                    out.push(Item { q, p: add(p, add(mul(x, q[1]), mul(y, q[2]))), clear: off[1].max(0.0) });
                }
            }
        }
        Ok(out)
    }

    /// A cylinder whose axis lies along X.
    fn rod(&self, r: f64, h: f64, m: &Mat4) -> Result<Vec<Item>, No> {
        let [u, v, w] = [0, 1, 2].map(|i| m.xform_dir(axis(i), DirLaw::Vector));
        let (r, half) = (r * len(u), h / 2.0 * len(w));
        if level(w) != Some(0)
            || (len(u) - len(v)).abs() > 1e-9 * len(u)
            || dot(u, v).abs() > 1e-9 * len(u) * len(v)
            || u[0].abs().max(v[0].abs()) > 1e-9 * len(u)
        {
            return Err(No::Bend);
        }
        let (c, d) = (m.xform_point([0.0; 3]), self.d);
        let mut out = Vec::new();
        for (s, p, t) in self.way.stations(c[0] - half + self.x0, c[0] + half + self.x0, d)? {
            let [x, y] = self.way.axes(t);
            let (a, b) = (dot(d, x), dot(d, y));
            let flat = len([a, b, 0.0]);
            // an end that is square to `d` reaches it with the whole disc
            let (a, b, clear) = if flat <= 1e-12 * len(d) {
                (0.0, 0.0, r)
            } else {
                (r * a / flat, r * b / flat, (half - (s - self.x0 - c[0]).abs()).max(0.0))
            };
            let q = [s - self.x0, c[1] + a, c[2] + b];
            out.push(Item { q, p: add(p, add(mul(x, q[1]), mul(y, q[2]))), clear });
        }
        Ok(out)
    }
}

/// `(h, points)` of a `Geo::Bend` along `d`. `Ok(None)` is no solid.
pub(crate) fn farthest(g: &Geo, d: Vec3, room: Room, least: Least) -> Result<Option<(f64, Vec<Vec3>)>, No> {
    let Geo::Bend { child: Some(c), path, at, up } = g else { return Err(No::Bend) };
    let solid = Solid { way: Way::new(path, *up)?, x0: *at, d, room, least };
    let items = solid.items(c, &Mat4::IDENT)?;
    if items.is_empty() {
        return Ok(None);
    }
    Ok(Some((height(&items, d), top(items, d).into_iter().map(|i| i.p).collect())))
}
