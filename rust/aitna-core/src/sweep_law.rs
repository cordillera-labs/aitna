//! The scale and the twist of a `sweep` along its rail (op-sem §3.6), the twin of
//! `aitna/sweep_law.py`.
//!
//! ```text
//! X(s, p) = r(s) + F(s) · R(φ(s)) · diag(k₁(s), k₂(s)) · p,    s in 0..1
//! ```
//!
//! `r` is the rail and `F = [u v]` its transported frame (`realize::section_frames`). [`table`]
//! samples `(k₁, k₂, φ)` at the stations that the rail and the law need. The IR holds that table,
//! `Sweep.law`, and the realizer makes one ring for each row.

use std::collections::HashMap;

use crate::mat4::Vec3;
use crate::mesh::{add, muls, sub};

pub use crate::geo::LawRow as Row;

/// The largest turn between two rings, up to rounding.
pub const TURN: f64 = std::f64::consts::TAU / 64.0;
/// The error of a chord of `k`, as a part of the largest `k`.
const FLAT: f64 = 1.0 / 512.0;
/// No two stations are closer than this, except on the rail.
const FINEST: f64 = 1.0 / 4096.0;
const GRID: usize = 64;
/// The longest edge of a section that turns, as a part of its reach.
const EDGE: f64 = 1.0 / 8.0;
/// Two stations this close are one.
const SAME: f64 = 1e-9;

/// The fraction of the length of the polyline `pts` at each of its points.
pub fn fractions(pts: &[Vec3]) -> Vec<f64> {
    let mut acc = vec![0.0];
    for w in pts.windows(2) {
        acc.push(acc[acc.len() - 1] + crate::vecnorm::dist3(w[0], w[1]));
    }
    let n = acc.len() - 1;
    let total = if acc[n] == 0.0 { 1.0 } else { acc[n] };
    let mut out: Vec<f64> = acc.iter().map(|a| a / total).collect();
    out[n] = 1.0;
    out
}

/// `s` as the reference prints it (`{s:g}`).
fn short(s: f64) -> f64 {
    format!("{s:.5e}").parse().unwrap_or(s)
}

type Law<'f> = dyn FnMut(f64) -> Result<[f64; 3], String> + 'f;

struct Sampler<'a, 'f> {
    f: &'a mut Law<'f>,
    seen: HashMap<u64, [f64; 3]>,
    rows: Vec<Row>,
    lim: [f64; 3],
    turn: f64,
    point: bool,
}

impl Sampler<'_, '_> {
    fn at(&mut self, s: f64) -> Result<[f64; 3], String> {
        if let Some(y) = self.seen.get(&s.to_bits()) {
            return Ok(*y);
        }
        let y = (self.f)(s)?;
        let (lo, hi, at) = (y[0].min(y[1]), y[0].max(y[1]), short(s));
        if y.iter().any(|c| !c.is_finite()) {
            return Err(format!(
                "E-ARG: the `scale:` or `twist:` of a `sweep` is no finite number at s = {at}"
            ));
        }
        if !self.point && lo < 0.0 {
            return Err(format!("E-ARG: the `scale:` of a `sweep` is negative at s = {at}"));
        }
        if !self.point && lo == 0.0 && (0.0 < s && s < 1.0 || hi > 0.0) {
            return Err(format!(
                "E-ARG: the `scale:` of a `sweep` is 0 at s = {at}: it can be 0 only at an end of \
                 the rail, and for X and Y together"
            ));
        }
        self.seen.insert(s.to_bits(), y);
        Ok(y)
    }

    fn straight(&mut self, a: f64, b: f64) -> Result<bool, String> {
        let (ya, yb) = (self.at(a)?, self.at(b)?);
        if (yb[2] - ya[2]).abs() > self.turn * (1.0 + 1e-9) {
            return Ok(false);
        }
        let grid = GRID as f64;
        let mut probes: Vec<f64> = [0.25, 0.5, 0.75].map(|t| a + (b - a) * t).to_vec();
        probes.extend(((a * grid) as usize + 1..GRID).map(|j| j as f64 / grid).filter(|&s| s < b));
        for s in probes {
            let t = (s - a) / (b - a);
            let y = self.at(s)?;
            if (0..3).any(|i| (ya[i] + (yb[i] - ya[i]) * t - y[i]).abs() > self.lim[i]) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn split(&mut self, a: f64, b: f64) -> Result<(), String> {
        if b - a > FINEST && !self.straight(a, b)? {
            let m = (a + b) / 2.0;
            self.split(a, m)?;
            return self.split(m, b);
        }
        let y = self.at(b)?;
        self.rows.push([b, y[0], y[1], y[2]]);
        Ok(())
    }
}

/// The rows of the law `f(s) = [k₁, k₂, φ]`, with a row at each fraction of `fr` and rows between
/// them where the law needs them. An error names a bad value and its `s`. For a `point` each scale
/// is legal: a point has no area that can fold.
pub fn table(f: &mut Law<'_>, fr: &[f64], turn: f64, point: bool) -> Result<Vec<Row>, String> {
    let (seen, rows, lim) = (HashMap::new(), Vec::new(), [0.0; 3]);
    let mut m = Sampler { f, seen, rows, lim, turn, point };
    let mut peak = 0.0f64;
    for j in 0..=GRID {
        let y = m.at(j as f64 / GRID as f64)?;
        peak = peak.max(y[0].abs()).max(y[1].abs());
    }
    m.lim = [FLAT * peak, FLAT * peak, turn / 16.0];
    let y = m.at(0.0)?;
    m.rows.push([0.0, y[0], y[1], y[2]]);
    for w in fr.windows(2) {
        if w[1] > w[0] {
            m.split(w[0], w[1])?;
        }
    }
    Ok(m.rows)
}

pub fn is_plain(rows: &[Row]) -> bool {
    rows.iter().all(|r| r[1..] == [1.0, 1.0, 0.0])
}

/// The rows of `law` and a row at each point of the rail, each with its rail point.
pub fn merge(law: &[Row], fr: &[f64]) -> Vec<(Row, Option<usize>)> {
    let (mut out, mut j) = (Vec::new(), 0);
    for (i, row) in law.iter().enumerate() {
        while j < fr.len() && fr[j] < row[0] - SAME {
            let a = &law[i - 1];
            let t = (fr[j] - a[0]) / (row[0] - a[0]);
            let mut r = [fr[j]; 4];
            for c in 1..4 {
                r[c] = a[c] + (row[c] - a[c]) * t;
            }
            out.push((r, Some(j)));
            j += 1;
        }
        let mut own = None;
        while j < fr.len() && (fr[j] - row[0]).abs() <= SAME {
            own = own.or(Some(j));
            j += 1;
        }
        out.push((*row, own));
    }
    out
}

pub(crate) fn spin(phi: f64, x: f64, y: f64) -> [f64; 2] {
    let (c, s) = (libm::cos(phi), libm::sin(phi));
    [c * x - s * y, s * x + c * y]
}

/// The outline tangents at the two ends of each step of a loop.
pub type Sides = Vec<(Vec3, Vec3)>;

/// The outline of a section: its points, its loops, and the tangents of each loop.
pub type Outline = (Vec<[f64; 2]>, Vec<(Vec<usize>, bool)>, Vec<Sides>);

/// The new points on the edge of the outline from the first point to the second.
pub type Cuts = Vec<((usize, usize), Vec<usize>)>;

/// Split the long edges of the outline where the section turns. A strip of the wall between two
/// turned edges is a saddle, and its two triangles lie beside it by `length · Δφ / 4`.
pub fn refine(rows: &[(Row, Option<usize>)], (verts, loops, sides): Outline) -> (Outline, Cuts) {
    if rows.iter().all(|(r, _)| r[3] == rows[0].0[3]) {
        return ((verts, loops, sides), Vec::new());
    }
    let reach = verts.iter().map(|p| libm::hypot(p[0], p[1])).fold(0.0, f64::max);
    let (mut out, mut new_loops, mut new_sides) = (verts.clone(), Vec::new(), Vec::new());
    let mut cuts = Vec::new();
    for (li, (l, wraps)) in loops.iter().enumerate() {
        let (mut ids, mut steps) = (Vec::new(), Vec::new());
        for k in 0..if *wraps { l.len() } else { l.len().saturating_sub(1) } {
            let (p, q) = (l[k], l[(k + 1) % l.len()]);
            let (a, b) = (verts[p], verts[q]);
            let long = libm::hypot(b[0] - a[0], b[1] - a[1]);
            let n = ((long / (EDGE * reach) - SAME).ceil() as usize).max(1);
            let own: Vec<usize> = (out.len()..out.len() + n - 1).collect();
            let part = |i: usize| i as f64 / n as f64;
            out.extend((1..n).map(|i| [0, 1].map(|c| a[c] + (b[c] - a[c]) * part(i))));
            ids.push(p);
            ids.extend(&own);
            if n > 1 {
                cuts.push(((p, q), own));
            }
            if let Some(&(tp, tq)) = sides.get(li).and_then(|s| s.get(k)) {
                let at = |i: usize| add(tp, muls(sub(tq, tp), part(i)));
                steps.extend((0..n).map(|i| (at(i), at(i + 1))));
            }
        }
        if !wraps {
            ids.extend(l.last());
        }
        new_loops.push((ids, *wraps));
        new_sides.push(steps);
    }
    ((out, new_loops, if sides.is_empty() { sides } else { new_sides }), cuts)
}

/// The triangles of a cap with the new points of its rim.
pub fn cut_caps(caps: Vec<Vec<usize>>, cuts: &Cuts) -> Vec<Vec<usize>> {
    let mut out = caps;
    for ((p, q), own) in cuts {
        let on = |t: &Vec<usize>| {
            (0..3).find(|&i| {
                let e = (t[i], t[(i + 1) % 3]);
                e == (*p, *q) || e == (*q, *p)
            })
        };
        let Some((at, i)) = out.iter().enumerate().find_map(|(k, t)| on(t).map(|i| (k, i))) else {
            continue;
        };
        let t = out.swap_remove(at);
        let mut line = vec![*p];
        line.extend(own);
        line.push(*q);
        if t[i] == *q {
            line.reverse();
        }
        out.extend(line.windows(2).map(|e| vec![e[0], e[1], t[(i + 2) % 3]]));
    }
    out
}

pub type Pose = (Vec3, Vec3, Vec3);

/// The frame `(P, u, v)` of each row: that of its rail point, else the point between two
/// neighbours, so the wall is the wall of the sweep with no law.
pub fn poses(rows: &[(Row, Option<usize>)], fr: &[f64], frames: &[Pose]) -> Vec<Pose> {
    let mut i = 0;
    rows.iter()
        .map(|(row, j)| {
            if let Some(j) = j {
                return frames[*j];
            }
            while fr[i + 1] < row[0] {
                i += 1;
            }
            let t = (row[0] - fr[i]) / (fr[i + 1] - fr[i]);
            let mix = |a: Vec3, b: Vec3| add(a, muls(sub(b, a), t));
            let (a, b) = (&frames[i], &frames[i + 1]);
            (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
        })
        .collect()
}

/// The points of one section.
pub fn ring(row: &Row, (p, u, v): &Pose, verts2d: &[[f64; 2]]) -> Vec<Vec3> {
    verts2d
        .iter()
        .map(|[x, y]| {
            let [a, b] = spin(row[3], row[1] * x, row[2] * y);
            std::array::from_fn(|i| p[i] + u[i] * a + v[i] * b)
        })
        .collect()
}

/// On a closed rail: the point of the first section that each point of the last one meets.
pub fn closing(
    rows: &[(Row, Option<usize>)],
    verts2d: &[[f64; 2]],
    loops: &[(Vec<usize>, bool)],
) -> Result<Vec<usize>, String> {
    let at = |r: &Row| -> Vec<[f64; 2]> {
        verts2d.iter().map(|p| spin(r[3], r[1] * p[0], r[2] * p[1])).collect()
    };
    let (a, b) = (&rows[0].0, &rows[rows.len() - 1].0);
    let (first, last) = (at(a), at(b));
    let tol = 1e-6 * first.iter().map(|p| libm::hypot(p[0], p[1])).fold(0.0, f64::max);
    let gap = |p: usize, q: usize| {
        libm::hypot(last[p][0] - first[q][0], last[p][1] - first[q][1])
    };
    let mut to: Vec<usize> = (0..verts2d.len()).collect();
    for (l, closed) in loops {
        for &p in l {
            let q = l.iter().copied().fold(l[0], |m, q| if gap(p, q) < gap(p, m) { q } else { m });
            if a[1] == 0.0 || gap(p, q) > tol || (!closed && q != p) {
                return Err("on a closed rail the section of a `sweep` at the end must be the \
                            section at the start: give `scale:` one value at 0 and at 1, and let \
                            `twist:` make whole turns, or turns that the profile repeats at"
                    .into());
            }
            to[p] = q;
        }
    }
    Ok(to)
}

/// Does a point of the outline go back along the rail between two sections? There the scaled
/// profile is wider than the bend (`k·ρ·κ ≥ 1`) and the solid is inside out. Its wall need not
/// cross itself, because the sections have different sizes.
pub fn folds(poses: &[Pose], rings: &[Vec<Vec3>], loops: &[(Vec<usize>, bool)]) -> bool {
    poses.windows(2).zip(rings.windows(2)).any(|(f, x)| goes_back(f, x, loops))
}

fn goes_back(f: &[Pose], x: &[Vec<Vec3>], loops: &[(Vec<usize>, bool)]) -> bool {
    let t = sub(f[1].0, f[0].0);
    loops.iter().flat_map(|(l, _)| l).any(|&p| {
        let d = sub(x[1][p], x[0][p]);
        d[0] * t[0] + d[1] * t[1] + d[2] * t[2] <= 0.0
    })
}

/// The numbers of a message, to four places.
pub(crate) fn place(p: &[f64]) -> String {
    p.iter().map(|c| ((c * 1e4).round() / 1e4 + 0.0).to_string()).collect::<Vec<_>>().join(", ")
}

/// The message for a miter that does not fit: a step beside a corner of the rail is shorter than the
/// miter reaches along it, so a point of the outline goes back there. `None` where each one fits.
/// `turns` tells for each section whether it is at a corner.
pub fn short_leg(
    poses: &[Pose],
    rings: &[Vec<Vec3>],
    loops: &[(Vec<usize>, bool)],
    turns: impl Fn(usize) -> bool,
) -> Option<String> {
    poses.windows(2).zip(rings.windows(2)).enumerate().find_map(|(i, (f, x))| {
        let at = (0..2).find(|k| turns(i + k)).filter(|_| goes_back(f, x, loops))?;
        Some(format!(
            "the `sweep` has no room for the miter at the corner ({}) of its rail: the leg beside it is {} \
             long, and the profile needs more. Make the leg longer, or round the corner with `corner: \
             fillet(r)`, or turn the profile there with `corner: pivot`",
            place(&f[at].0),
            place(&[crate::vecnorm::dist3(f[0].0, f[1].0)])
        ))
    })
}

/// The steps of a rail in the longest runs in which no two steps cross (`sweep_law.py::runs`).
/// `crossed` holds the pairs `(i, j)` of steps that cross, with `i < j`.
pub fn runs(crossed: &std::collections::BTreeSet<(usize, usize)>, steps: usize) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut start) = (Vec::new(), 0);
    for j in 1..steps {
        if crossed.iter().any(|&(a, b)| b == j && a >= start) {
            out.push(start..j);
            start = j;
        }
    }
    out.push(start..steps);
    out
}

/// For each loop of a section, is it the rim of a hole (`sweep_law.py::holes`)? A hole lies inside an
/// odd number of the other loops. The test takes the middle of the first edge, because two loops can
/// share a point.
pub fn holes(verts: &[[f64; 2]], loops: &[(Vec<usize>, bool)]) -> Vec<bool> {
    let inside = |[x, y]: [f64; 2], l: &[usize]| {
        (0..l.len()).fold(false, |odd, k| {
            let ([ax, ay], [bx, by]) = (verts[l[k]], verts[l[(k + 1) % l.len()]]);
            odd ^ ((ay > y) != (by > y) && x < ax + (bx - ax) * (y - ay) / (by - ay))
        })
    };
    loops
        .iter()
        .enumerate()
        .map(|(i, (l, _))| {
            let (a, b) = (verts[l[0]], verts[l[1]]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            loops.iter().enumerate().filter(|&(j, (o, _))| j != i && inside(mid, o)).count() % 2 == 1
        })
        .collect()
}

/// The derivative at `x[0]` of the parabola through three points `(s, point)`.
fn slope(x: [(f64, Vec3); 3]) -> Vec3 {
    let [(a, p), (b, q), (c, r)] = x;
    let wa = ((a - b) + (a - c)) / ((a - b) * (a - c));
    let wb = (a - c) / ((b - a) * (b - c));
    let wc = (a - b) / ((c - a) * (c - b));
    std::array::from_fn(|i| wa * p[i] + wb * q[i] + wc * r[i])
}

/// The rings of a swept wall, and the direction ALONG the wall at each point.
pub struct Wall<'a> {
    pub rows: &'a [(Row, Option<usize>)],
    pub rings: &'a [Vec<Vec3>],
    pub smooth: Vec<bool>,
    /// [`closing`] of a closed rail.
    pub to: Option<&'a [usize]>,
}

impl Wall<'_> {
    /// `(s, point)` of the point `p` of ring `r`, or `None` past an open end.
    fn at(&self, r: isize, p: usize) -> Option<(f64, Vec3)> {
        let n = self.rows.len() as isize - 1;
        let get = |r: isize, p: usize, turn: f64| {
            (self.rows[r as usize].0[0] + turn, self.rings[r as usize][p])
        };
        if (0..=n).contains(&r) {
            return Some(get(r, p, 0.0));
        }
        let to = self.to?;
        if r < 0 {
            return Some(get(r + n, to.iter().position(|&q| q == p)?, -1.0));
        }
        Some(get(r - n, to[p], 1.0))
    }

    /// At the start (or the end) of the quad between the rings `r` and `r + 1`.
    pub fn along(&self, r: usize, end: bool, p: usize) -> Vec3 {
        let (q, d) = if end { (r as isize + 1, -1) } else { (r as isize, 1) };
        let (here, there) = (self.at(q, p).expect("a ring"), self.at(q + d, p).expect("a ring"));
        let mut other = if self.smooth[q as usize] { self.at(q - d, p) } else { None };
        let mid = q + d;
        if other.is_none() && 0 < mid && mid < self.rows.len() as isize - 1 && self.smooth[mid as usize]
        {
            other = self.at(q + 2 * d, p);
        }
        match other {
            Some(o) => slope([here, there, o]),
            None => muls(sub(there.1, here.1), d as f64),
        }
    }
}

/// Is the rail smooth at each row? `sides` are the tangents of the steps of the rail.
pub fn smooth_rows(
    rows: &[(Row, Option<usize>)],
    sides: &[(Vec3, Vec3)],
    closed: bool,
) -> Vec<bool> {
    let n = sides.len();
    rows.iter()
        .map(|(_, j)| match *j {
            None => true,
            Some(j) if !closed && (j == 0 || j == n) => true,
            Some(j) => crate::shade::smooth_join(sides[(j + n - 1) % n].1, sides[j % n].0),
        })
        .collect()
}

/// The outline tangent `t` of the profile in the section `r`, in the frame of the rail. A section
/// that is a point takes the scale of the section `near`.
pub fn tangent(rows: &[(Row, Option<usize>)], r: usize, near: usize, t: Vec3) -> [f64; 2] {
    let k = if rows[r].0[1] != 0.0 { &rows[r].0 } else { &rows[near].0 };
    spin(rows[r].0[3], k[1] * t[0], k[2] * t[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runs_are_the_longest_ones_with_no_crossing_inside() {
        // steps 0 to 9, and each step crosses the one that lies four later
        let crossed = (0..6).map(|i| (i, i + 4)).collect();
        assert_eq!(runs(&crossed, 10), [0..4, 4..8, 8..10]);
        assert_eq!(runs(&[(2, 7)].into(), 10), [0..7, 7..10]);
        assert_eq!(runs(&[].into(), 10), vec![0..10; 1]);
    }

    #[test]
    fn a_hole_lies_inside_an_odd_number_of_loops() {
        let square = |x: f64, r: f64| [[x - r, -r], [x + r, -r], [x + r, r], [x - r, r]];
        let verts = [square(0.0, 4.0), square(0.0, 3.0), square(0.0, 1.0), square(9.0, 1.0)].concat();
        let loops: Vec<_> = (0..4).map(|i| ((4 * i..4 * i + 4).collect(), true)).collect();
        assert_eq!(holes(&verts, &loops), [false, true, false, false]);
    }
}
