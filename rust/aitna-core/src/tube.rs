//! The geodesics of the wall of a swept tube, for a mark on it (op-sem §3.9). The twin of
//! `Bends` and `_tube_sticker` in `chart.py`.

use crate::mat4::Vec3;
use crate::mesh::{add, cross, dot, muls as mul, sub};

/// The point, the normal and the two tangents (`chart::Frame4`).
type Frame4 = (Vec3, Vec3, Vec3, Vec3);
/// The miter at one end of a run: its place, the length of the leg, and the lean of the two axes of the
/// section there.
type Miter = (f64, f64, [f64; 2]);
/// The length of a leg, and the lean of the two axes of the section at its end.
type Lean = (f64, [f64; 2]);
type SampleFn = std::rc::Rc<dyn Fn(f64, f64) -> Frame4>;

/// A vector of the length 1, as `chart.py::_norm`.
fn norm(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    a.map(|c| c / l)
}
use std::f64::consts::PI;
use std::rc::Rc;

/// How a tube bends: `f(s, w)` is the length on the wall for one metre of the rail, at `s` metres
/// of the rail and `w` metres round the section, and `e_s` and `e_w` are the whole lengths. `f = 1 − κ(s)·p(w)`: `κ` is the curvature of the
/// rail in the frame of the section, and `p` the point of the section.
#[derive(Debug, PartialEq)]
pub struct Bends {
    pub e_s: f64,
    pub e_w: f64,
    closed: bool,
    sec: Vec<[f64; 2]>,
    ws: Vec<f64>,
    ss: Vec<f64>,
    corners: Vec<f64>,
    /// For each corner with a miter, its `(len, lean)` on the leg before it and on the leg after it.
    leans: Vec<Option<[Lean; 2]>>,
    bends: Vec<(f64, f64, (f64, f64))>,
}

impl Bends {
    pub fn new(
        frames: &[(Vec3, Vec3, Vec3)],
        seglen: &[f64],
        sec: &[[f64; 2]],
        per: &[f64],
        (e_s, e_w): (f64, f64),
        (total, perim): (f64, f64),
        (closed, pivot): (bool, bool),
    ) -> Bends {
        let (ks, kw) = (e_s / total, e_w / perim);
        let (mut ws, mut acc) = (vec![0.0], 0.0);
        for d in per {
            acc += d;
            ws.push(acc * kw);
        }
        // the turn of the rail at each of its points, spread over half a step on each side. A
        // rail that turns by more than 0.35 at one point has a corner there. With `corner: pivot` each
        // corner of the rail is one: the wall fans out on one side of it and folds on the other
        let m = seglen.len();
        let dirs: Vec<Vec3> = frames.windows(2).map(|w| norm(sub(w[1].0, w[0].0))).collect();
        let (mut bends, mut corners, mut leans, mut at) = (Vec::new(), Vec::new(), Vec::new(), 0.0);
        let mut ss = vec![0.0];
        for i in 0..=m {
            let sides = match i {
                _ if closed && (i == 0 || i == m) => Some((m - 1, 0)),
                0 => None,
                _ if i == m => None,
                _ => Some((i - 1, i)),
            };
            if let Some((before, after)) = sides {
                let turn = sub(dirs[after], dirs[before]);
                let half = 0.5 * seglen[before].min(seglen[after]) * ks;
                let (_, e1, e2) = frames[i];
                let k = (dot(turn, e1) / (2.0 * half), dot(turn, e2) / (2.0 * half));
                if dot(turn, turn) > 0.1225 || pivot && crate::frame_law::is_mitered(&frames[i]) {
                    corners.push(at);
                    let lean = |i: usize| (seglen[i] * ks, [dot(e1, dirs[i]), dot(e2, dirs[i])]);
                    leans.push((!pivot).then(|| [lean(before), lean(after)]));
                } else if k != (0.0, 0.0) {
                    bends.push((at - half, at + half, k));
                }
            }
            if i < m {
                at += seglen[i] * ks;
                ss.push(at);
            }
        }
        Bends { e_s, e_w, closed, sec: sec.to_vec(), ws, ss, corners, leans, bends }
    }

    /// The same tube at `k` times the size.
    pub fn scaled(&self, k: f64) -> Bends {
        Bends {
            e_s: self.e_s * k,
            e_w: self.e_w * k,
            closed: self.closed,
            sec: self.sec.iter().map(|p| [p[0] * k, p[1] * k]).collect(),
            ws: self.ws.iter().map(|w| w * k).collect(),
            ss: self.ss.iter().map(|s| s * k).collect(),
            corners: self.corners.iter().map(|c| c * k).collect(),
            leans: self.leans.iter().map(|l| l.map(|ends| ends.map(|(len, a)| (len * k, a)))).collect(),
            bends: self.bends.iter().map(|&(a, b, (x, y))| (a * k, b * k, (x / k, y / k))).collect(),
        }
    }

    /// The miters at the two ends of the run of the rail that holds `s0`: at the corner before it,
    /// and at the one after it (see [`Run`]).
    fn legs(&self, s0: f64) -> Run {
        let turns: &[f64] = if self.closed { &[-1.0, 0.0, 1.0] } else { &[0.0] };
        let (mut lo, mut hi) = (None::<(f64, Option<Miter>)>, None::<(f64, Option<Miter>)>);
        for (c, lean) in self.corners.iter().zip(&self.leans) {
            for k in turns {
                let c = c + k * self.e_s;
                let end = |i: usize| (c, lean.map(|l| (c, l[i].0, l[i].1)));
                if c <= s0 && lo.is_none_or(|x| c > x.0) {
                    lo = Some(end(1));
                }
                if c > s0 && hi.is_none_or(|x| c < x.0) {
                    hi = Some(end(0));
                }
            }
        }
        Run { lo: lo.and_then(|x| x.1), hi: hi.and_then(|x| x.1) }
    }

    /// The point of the section at `w`, and its direction there.
    fn section(&self, w: f64) -> (f64, f64, f64, f64) {
        let w = w - self.e_w * (w / self.e_w).floor();
        let (mut lo, mut hi) = (0, self.sec.len());
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if self.ws[mid] <= w {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (a, b) = (self.sec[lo], self.sec[(lo + 1) % self.sec.len()]);
        let d = self.ws[lo + 1] - self.ws[lo];
        let t = if d > 0.0 { (w - self.ws[lo]) / d } else { 0.0 };
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let k = if d > 0.0 { 1.0 / d } else { 0.0 };
        (a[0] + dx * t, a[1] + dy * t, dx * k, dy * k)
    }

    /// `κ` at `s` metres of the rail.
    fn curve(&self, s: f64) -> (f64, f64) {
        let s = if self.closed { s - self.e_s * (s / self.e_s).floor() } else { s };
        let wraps = |lo: f64, hi: f64| self.closed && (lo <= s - self.e_s || s + self.e_s < hi);
        self.bends
            .iter()
            .find(|&&(lo, hi, _)| lo <= s && s < hi || wraps(lo, hi))
            .map_or((0.0, 0.0), |b| b.2)
    }

    /// `(f, ∂f/∂w)`.
    fn f(&self, s: f64, w: f64) -> (f64, f64) {
        let (a, b) = self.curve(s);
        if a == 0.0 && b == 0.0 {
            return (1.0, 0.0);
        }
        let (x, y, dx, dy) = self.section(w);
        (1.0 - a * x - b * y, -a * dx - b * dy)
    }
}

/// One run of the rail, between two corners. At a miter the line of one `s` lies in the plane of the
/// miter, and it turns until it is square to the rail at the far end of the leg. So the point
/// `(s, w)` is `z = s + (a·p(w))·(1 − t/len)` metres along the leg, `t` metres from the corner, with
/// `a` the lean of the axes of the section there. In `(z, w)` the leg unrolls to a plane.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Run {
    lo: Option<Miter>,
    hi: Option<Miter>,
}

impl Run {
    fn leans(&self, b: &Bends, w: f64) -> (f64, f64) {
        let (x, y, ..) = b.section(w);
        let lean = |end: Option<Miter>| end.map_or(0.0, |(_, _, a)| a[0] * x + a[1] * y);
        (lean(self.lo), lean(self.hi))
    }

    /// `z` of the place `(s, w)`.
    fn lay(&self, b: &Bends, s: f64, w: f64) -> f64 {
        if self.lo.is_none() && self.hi.is_none() {
            return s;
        }
        let (a, c) = self.leans(b, w);
        let at_lo = self.lo.map_or(0.0, |(at, len, _)| a * (1.0 - (s - at) / len).max(0.0));
        let at_hi = self.hi.map_or(0.0, |(at, len, _)| c * (1.0 - (at - s) / len).max(0.0));
        s + at_lo + at_hi
    }

    /// `s` of the place `(z, w)`.
    fn lift(&self, b: &Bends, z: f64, w: f64) -> f64 {
        if self.lo.is_none() && self.hi.is_none() {
            return z;
        }
        let (a, c) = self.leans(b, w);
        match (self.lo, self.hi) {
            // one leg between two miters
            (Some((lo, len, _)), Some((hi, ..))) if hi - lo < 1.000001 * len => {
                lo + (z - lo - a) / (1.0 + (c - a) / len)
            }
            (Some((lo, len, _)), _) if z < lo + len => lo + (z - lo - a) / (1.0 - a / len),
            (_, Some((hi, len, _))) if z > hi - len => hi - (hi - z + c) / (1.0 + c / len),
            _ => z,
        }
    }
}

/// The geodesic map of a tube from one anchor. On the wall, `w` metres round the section and `s`
/// metres along the rail are square to each other, and a length is `dℓ² = dw² + f² ds²` with `f`
/// of [`Bends`]. `x` runs round and `y` along. A geodesic with the angle `φ` to the section obeys
///
/// ```text
/// dw/dℓ = cos φ      ds/dℓ = sin φ / f      dφ/dℓ = −(∂f/∂w / f)·sin φ
/// ```
///
/// and steps of Runge and Kutta follow it.
#[derive(Clone)]
pub struct Tube {
    b: Rc<Bends>,
    face: SampleFn,
    /// Is the rail a closed loop?
    ring: bool,
    s0: f64,
    w0: f64,
    run: Run,
    /// `z` of the anchor in the run.
    z0: f64,
    /// `x` runs with `w` and `y` with `s`, or against it.
    sx: f64,
    sy: f64,
}

impl std::fmt::Debug for Tube {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tube").field("s0", &self.s0).field("w0", &self.w0).finish()
    }
}

impl PartialEq for Tube {
    fn eq(&self, o: &Tube) -> bool {
        self.b == o.b && (self.s0, self.w0) == (o.s0, o.w0)
    }
}

impl Tube {
    /// The length of the tube and the way round it.
    pub fn size(&self) -> (f64, f64) {
        (self.b.e_s, self.b.e_w)
    }

    pub(crate) fn new(
        b: Rc<Bends>,
        (face, ring): (SampleFn, bool),
        (u, v): (f64, f64),
        (sx, sy): (f64, f64),
    ) -> Tube {
        let (s0, w0) = (v * b.e_s, u * b.e_w);
        let run = b.legs(s0);
        let z0 = run.lay(&b, s0, w0);
        Tube { b, face, ring, s0, w0, run, z0, sx, sy }
    }

    fn rate(&self, s: f64, w: f64, phi: f64) -> (f64, f64, f64) {
        let (f, fw) = self.b.f(s, w);
        let c = libm::sin(phi);
        (self.sy * c / f, self.sx * libm::cos(phi), -self.sx * fw / f * c)
    }

    /// `(s, w, turn)` at the end of the geodesic: the place, not folded at a seam, and how far
    /// the direction turned from the section.
    pub fn walk(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let (z, w, turn) = self.unrolled(x, y);
        (self.run.lift(&self.b, z, w), w, turn)
    }

    /// `(z, w, turn)` at the end of the geodesic, with `z` of [`Run`].
    fn unrolled(&self, x: f64, y: f64) -> (f64, f64, f64) {
        let d = (x * x + y * y).sqrt();
        if d < 1e-15 {
            return (self.z0, self.w0, 0.0);
        }
        let phi0 = libm::atan2(y, x);
        let (mut s, mut w, mut phi) = (self.z0, self.w0, phi0);
        let hop = self.b.e_w / (8.0 * PI);
        let m = (d / hop).ceil().clamp(4.0, 256.0);
        let h = d / m;
        for _ in 0..m as usize {
            let (a1, b1, c1) = self.rate(s, w, phi);
            let (a2, b2, c2) = self.rate(s + 0.5 * h * a1, w + 0.5 * h * b1, phi + 0.5 * h * c1);
            let (a3, b3, c3) = self.rate(s + 0.5 * h * a2, w + 0.5 * h * b2, phi + 0.5 * h * c2);
            let (a4, b4, c4) = self.rate(s + h * a3, w + h * b3, phi + h * c3);
            s += h / 6.0 * (a1 + 2.0 * a2 + 2.0 * a3 + a4);
            w += h / 6.0 * (b1 + 2.0 * b2 + 2.0 * b3 + b4);
            phi += h / 6.0 * (c1 + 2.0 * c2 + 2.0 * c3 + c4);
        }
        (s, w, phi - phi0)
    }

    fn at(&self, s: f64, w: f64) -> Frame4 {
        let (u, v) = (w / self.b.e_w, s / self.b.e_s);
        (self.face)(u - u.floor(), if self.ring { v - v.floor() } else { v })
    }

    pub fn sample(&self, x: f64, y: f64) -> Frame4 {
        let (s, w, turn) = self.walk(x, y);
        let (p, n, t, _) = self.at(s, w);
        let t = norm(sub(t, mul(n, dot(t, n))));
        let q = cross(n, t);
        let (cs, sn) = (libm::cos(turn), libm::sin(turn));
        let tu = add(mul(t, cs), mul(q, sn));
        (p, n, tu, cross(n, tu))
    }

    /// The `(x, y)` of the place `(s, w)`, the near way round a closed axis.
    pub fn find(&self, mut s: f64, mut w: f64, fold: bool) -> (f64, f64) {
        let (e_s, e_w) = (self.b.e_s, self.b.e_w);
        if fold && self.ring {
            s -= e_s * ((s - self.s0) / e_s + 0.5).floor();
        }
        if fold {
            w -= e_w * ((w - self.w0) / e_w + 0.5).floor();
        }
        let z = self.run.lay(&self.b, s, w);
        let mut x = self.sx * (w - self.w0);
        let mut y = self.sy * (z - self.z0) * self.b.f(self.z0, self.w0).0;
        for _ in 0..30 {
            let (a, b, turn) = self.unrolled(x, y);
            let (dx, dy) = (self.sx * (w - b), self.sy * (z - a) * self.b.f(a, b).0);
            let (cs, sn) = (libm::cos(turn), libm::sin(turn));
            let (i, j) = (dx * cs + dy * sn, dy * cs - dx * sn);
            x += i;
            y += j;
            if i * i + j * j < (1e-12 * e_w) * (1e-12 * e_w) {
                break;
            }
        }
        (x, y)
    }

    pub fn holds(&self, x: f64, y: f64) -> bool {
        self.ring || (-1e-9..=self.b.e_s + 1e-9).contains(&self.walk(x, y).0)
    }

    /// Is the end of the line within half a turn of each closed axis, with no corner of the rail
    /// on the way?
    pub fn fits(&self, x: f64, y: f64) -> bool {
        let (s, w, _) = self.walk(x, y);
        let (lo, hi) = (s.min(self.s0), s.max(self.s0));
        let e_s = self.b.e_s;
        // an anchor ON the corner has the corner below each of its lines
        let below = |c: f64| lo < c && c < hi || lo < hi && (c - self.s0).abs() < 1e-9 * e_s;
        let corner = |c: &f64| [-1.0, 0.0, 1.0].iter().any(|k| below(c + k * e_s));
        (w - self.w0).abs() < 0.499 * self.b.e_w
            && (!self.ring || hi - lo < 0.499 * e_s)
            && !self.b.corners.iter().any(corner)
    }

    /// How far the section stands off a chord of the length `len`, along the line from its centre,
    /// at a corner of the section below `pts`. The cells of a relief are such chords.
    pub fn off_chord(&self, pts: &[(f64, f64)], len: f64) -> f64 {
        let b = &self.b;
        let n = b.sec.len();
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for &(x, y) in pts {
            let w = self.walk(x, y).1;
            (lo, hi) = (lo.min(w - len), hi.max(w + len));
        }
        let mean = |k: usize| crate::vecnorm::sum(b.sec.iter().map(|p| p[k])) / n as f64;
        let (cx, cy) = (mean(0), mean(1));
        let mut far = 0.0_f64;
        for i in 0..n {
            let w = b.ws[i];
            if w + b.e_w * ((hi - w) / b.e_w).floor() < lo {
                continue;
            }
            let (qx, qy) = (b.sec[i][0] - cx, b.sec[i][1] - cy);
            for j in 1..8 {
                let back = len * f64::from(j) / 8.0;
                let (p, q) = (b.section(w - back), b.section(w - back + len));
                let (px, py, dx, dy) = (p.0 - cx, p.1 - cy, q.0 - p.0, q.1 - p.1);
                let across = qx * dy - qy * dx;
                if across != 0.0 {
                    let part = (px * dy - py * dx) / across;
                    far = far.max((1.0 - part).abs() * (qx * qx + qy * qy).sqrt());
                }
            }
        }
        far
    }

    /// The part of the mesh below a footprint: the lines `s` and `w`, and for each node (`w`
    /// first) its point and its `(x, y)` in the plane of the sticker. `box` is the footprint itself,
    /// `s` and then `w`.
    pub fn cells(&self, hw: f64, hh: f64, [x0, y0, th]: [f64; 3]) -> serde_json::Value {
        let walk = |x: f64, y: f64| {
            let (s, w, _) = self.walk(x, y);
            (s, w)
        };
        let [s0, s1, w0, w1] = footprint_box(walk, hw, hh, [x0, y0, th]);
        let b = &self.b;
        let ring = if self.ring { b.e_s } else { 0.0 };
        let (ls, lw) = (lines(&b.ss, ring, s0, s1), lines(&b.ws, b.e_w, w0, w1));
        let nodes = || ls.iter().flat_map(|&s| lw.iter().map(move |&w| (s, w)));
        serde_json::json!({
            "s": ls,
            "w": lw,
            "at": nodes().map(|(s, w)| self.at(s, w).0).collect::<Vec<_>>(),
            "xy": nodes().map(|(s, w)| self.find(s, w, false)).collect::<Vec<_>>(),
            "turn": [ring, b.e_w],
            "box": [s0, s1, w0, w1],
            "place": [x0, y0, th],
        })
    }
}

/// The `s` from and to, and the `w` from and to, of the box of a footprint. `walk` gives the place of a
/// point of the plane.
pub(crate) fn footprint_box(
    walk: impl Fn(f64, f64) -> (f64, f64),
    hw: f64,
    hh: f64,
    [x0, y0, th]: [f64; 3],
) -> [f64; 4] {
    let (cs, sn) = (libm::cos(th), libm::sin(th));
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for i in 0..64 {
        let k = f64::from(i % 16) / 8.0 - 1.0;
        let (x, y) = [(k, -1.0), (1.0, k), (-k, 1.0), (-1.0, -k)][i as usize / 16];
        let (x, y) = (x * hw, y * hh);
        let (s, w) = walk(x0 + x * cs - y * sn, y0 + x * sn + y * cs);
        lo = (lo.0.min(s), lo.1.min(w));
        hi = (hi.0.max(s), hi.1.max(w));
    }
    [lo.0, hi.0, lo.1, hi.1]
}

/// The lines of the mesh across `lo..hi`, with one more on each side. A closed axis goes on past
/// its seam.
fn lines(knots: &[f64], turn: f64, lo: f64, hi: f64) -> Vec<f64> {
    let n = knots.len() as i64 - 1;
    let at: Vec<f64> = if turn > 0.0 {
        let far = |k: i64| knots[k.rem_euclid(n) as usize] + turn * k.div_euclid(n) as f64;
        (-n..=2 * n).map(far).collect()
    } else {
        knots.to_vec()
    };
    let first = at.iter().rposition(|&x| x <= lo).unwrap_or(0);
    let last = at.iter().position(|&x| x >= hi).unwrap_or(at.len() - 1);
    at[first.saturating_sub(1)..(last + 2).min(at.len())].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wall of a torus, whose geodesics obey Clairaut: `f·sin φ` keeps its value. `f` is the
    /// distance from the axis as a part of the radius of the rail.
    #[test]
    fn a_geodesic_of_a_ring_obeys_clairaut() {
        let (big, r) = (0.6, 0.15);
        let turn = |n: usize, k: usize| std::f64::consts::TAU * k as f64 / n as f64;
        let rail: Vec<Vec3> =
            (0..=192).map(|k| turn(192, k)).map(|a| [big * a.cos(), big * a.sin(), 0.0]).collect();
        let frames: Vec<_> =
            (0..=192).map(|k| turn(192, k)).zip(&rail).map(|(a, p)| (*p, [a.cos(), a.sin(), 0.0], [0.0, 0.0, 1.0])).collect();
        let sec: Vec<[f64; 2]> =
            (0..192).map(|k| turn(192, k)).map(|a| [r * a.cos(), r * a.sin()]).collect();
        let seg = vec![turn(192, 1) * big; 192];
        let per = vec![turn(192, 1) * r; 192];
        let (e_s, e_w) = (std::f64::consts::TAU * big, std::f64::consts::TAU * r);
        let b = Rc::new(Bends::new(&frames, &seg, &sec, &per, (e_s, e_w), (e_s, e_w), (true, false)));
        let face: SampleFn = Rc::new(|_, _| ([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0; 3]));
        let t = Tube::new(b.clone(), (face, true), (0.2, 0.3), (1.0, 1.0));
        let clairaut = |x: f64, y: f64| {
            let (s, w, turned) = t.walk(x, y);
            b.f(s, w).0 * (libm::atan2(y, x) + turned).sin()
        };
        for k in 0..24 {
            let a = 0.26 * f64::from(k);
            let (x, y) = (0.2 * a.cos(), 0.2 * a.sin());
            let start = clairaut(1e-9 * a.cos(), 1e-9 * a.sin());
            assert!((clairaut(x, y) - start).abs() < 2e-3, "{a}: {start} {}", clairaut(x, y));
            let (s, w, _) = t.walk(x, y);
            let (i, j) = t.find(s + e_s, w - e_w, true);
            // the slope of `f` jumps at each corner of the section, so the end of a line can jump by
            // about 1e-5 there, and `find` stops that far from it
            assert!((i - x).abs() + (j - y).abs() < 3e-5, "{a}: {i} {j}");
        }
        // a straight pipe is flat
        let up = [([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])];
        let b = Rc::new(Bends::new(&up, &[1.0], &sec, &per, (1.0, e_w), (1.0, e_w), (false, false)));
        let face: SampleFn = Rc::new(|_, _| ([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0; 3]));
        let t = Tube::new(b, (face, false), (0.5, 0.5), (1.0, 1.0));
        let (s, w, _) = t.walk(0.2, -0.1);
        assert!((s - 0.4).abs() < 1e-14 && (w - (0.5 * e_w + 0.2)).abs() < 1e-14);
        assert!(t.holds(0.0, 0.4) && !t.holds(0.0, 0.6) && !t.fits(0.5, 0.0));
    }
}
