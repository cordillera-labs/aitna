//! The wall of a loft laid flat about one point, for a mark on it (op-sem §3.9). The twin of
//! `aitna/bpy/net.py`.
//!
//! The wall is a grid of facets. Each facet keeps its size and turns about the edge that it has in
//! common with the facet before it, in the order of the distance from the anchor. On flat sides this
//! is exact, also across the edge between two sides: a mark folds there. On a curved wall it is the
//! map of a sticker to the accuracy of the mesh.

use crate::mat4::{Mat4, Vec3};
use crate::shade::{add, cross, dot, muls, sub, unit};
use crate::vecnorm::{dist3, sum};
use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::rc::Rc;

type P2 = (f64, f64);
/// Row and column. A column goes on past the seam.
type Node = (i64, i64);
type Tri = [Node; 3];
/// The row and the column of a cell, and which triangle of it.
type Cell = (i64, i64, usize);

/// The two triangles of the cell between the rows `i`, `i + 1` and the columns `k`, `k + 1`, as
/// `(di, dk)` of their corners, and opposite each corner the next triangle `(di, dk, which)`.
fn triangles(diagonal: i64) -> &'static ([Tri; 2], [[Cell; 3]; 2]) {
    if diagonal == 1 {
        &(
            [[(0, 0), (1, 0), (1, 1)], [(0, 0), (1, 1), (0, 1)]],
            [[(1, 0, 1), (0, 0, 1), (0, -1, 1)], [(0, 1, 0), (-1, 0, 0), (0, 0, 0)]],
        )
    } else {
        &(
            [[(0, 0), (1, 0), (0, 1)], [(1, 0), (1, 1), (0, 1)]],
            [[(0, 0, 1), (-1, 0, 1), (0, -1, 1)], [(0, 1, 0), (0, 0, 0), (1, 0, 0)]],
        )
    }
}

/// The facets of a closed wall: node `i * (cols + 1) + k` of `at` is sample `k` of row `i`, and the
/// last of a row is its first. `w` metres round the first section and `s` metres along name a place.
#[derive(Debug, PartialEq)]
pub struct Wall {
    cols: i64,
    rows: i64,
    at: Vec<Vec3>,
    us: Vec<f64>,
    pub e_w: f64,
    pub e_s: f64,
    ws: Vec<f64>,
    ss: Vec<f64>,
    /// How the realizer divides a cell: 1 from node `(i, k)` to `(i + 1, k + 1)`, −1 the other one.
    diagonal: i64,
}

impl Wall {
    pub fn new(cols: usize, at: Vec<Vec3>, us: Vec<f64>, e_w: f64, diagonal: i64) -> Wall {
        let rows = at.len() / (cols + 1) - 1;
        let e_s = sum((0..rows).map(|i| dist3(at[i * (cols + 1)], at[(i + 1) * (cols + 1)])));
        let ws = us.iter().map(|u| u * e_w).collect();
        let ss = (0..=rows).map(|i| i as f64 / rows as f64 * e_s).collect();
        Wall { cols: cols as i64, rows: rows as i64, at, us, e_w, e_s, ws, ss, diagonal }
    }

    fn transformed(&self, mat: &Mat4, s: f64) -> Wall {
        let at = self.at.iter().map(|&p| mat.xform_point(p)).collect();
        Wall::new(self.cols as usize, at, self.us.clone(), self.e_w * s, self.diagonal)
    }

    fn node(&self, (i, k): Node) -> Vec3 {
        self.at[(i * (self.cols + 1) + k.rem_euclid(self.cols)) as usize]
    }

    fn w(&self, k: i64) -> f64 {
        self.ws[k.rem_euclid(self.cols) as usize] + self.e_w * k.div_euclid(self.cols) as f64
    }

    /// The row and the column of the cell that holds a place.
    fn cell(&self, s: f64, w: f64) -> Node {
        let i = (1..self.rows).rev().find(|&i| self.ss[i as usize] <= s);
        let k = (1..self.cols).rev().find(|&k| self.ws[k as usize] <= w);
        (i.unwrap_or(0), k.unwrap_or(0))
    }

    /// The place of the point `p` of the chart at `(u, v)`. A place goes in step with the two flat
    /// triangles of a cell, and `(u, v)` does not where a side gets narrower.
    pub fn place(&self, u: f64, v: f64, p: Vec3) -> P2 {
        let (i, k) = self.cell(v * self.e_s, u * self.e_w);
        let low = |b: &[f64; 3]| b[0].min(b[1]).min(b[2]);
        let mut best: Option<([f64; 3], Tri)> = None;
        for tri in triangles(self.diagonal).0 {
            let tri = tri.map(|(a, b)| (i + a, k + b));
            let [a, b, c] = tri.map(|t| self.node(t));
            let (e, f, d) = (sub(b, a), sub(c, a), sub(p, a));
            let (ee, ef, ff, de, df) = (dot(e, e), dot(e, f), dot(f, f), dot(d, e), dot(d, f));
            let size = ee * ff - ef * ef;
            if size > 0.0 {
                let (x, y) = ((ff * de - ef * df) / size, (ee * df - ef * de) / size);
                let got = [1.0 - x - y, x, y];
                if best.as_ref().is_none_or(|b| low(&got) > low(&b.0)) {
                    best = Some((got, tri));
                }
            }
        }
        let Some((part, tri)) = best else { return (v * self.e_s, u * self.e_w) };
        let part = part.map(|c| 0.0_f64.max(c));
        let all = sum(part.iter().copied());
        (
            sum((0..3).map(|m| part[m] * self.ss[tri[m].0 as usize])) / all,
            sum((0..3).map(|m| part[m] * self.w(tri[m].1))) / all,
        )
    }

    /// The way round at the row nearest to `s`.
    pub fn round(&self, s: f64) -> f64 {
        let off = |i: i64| (self.ss[i as usize] - s).abs();
        let i = (1..=self.rows).fold(0, |a, b| if off(b) < off(a) { b } else { a });
        sum((0..self.cols).map(|k| dist3(self.node((i, k)), self.node((i, k + 1)))))
    }
}

/// The [`Wall`] of a chart. Most charts hold no mark, so `make` runs on the first read.
#[derive(Clone)]
pub struct Lazy(Rc<(Make, OnceCell<Rc<Wall>>)>);

type Make = Box<dyn Fn() -> Wall>;

impl Lazy {
    pub fn new(make: impl Fn() -> Wall + 'static) -> Lazy {
        Lazy(Rc::new((Box::new(make), OnceCell::new())))
    }

    pub fn wall(&self) -> Rc<Wall> {
        self.0 .1.get_or_init(|| Rc::new(self.0 .0())).clone()
    }

    pub fn transformed(&self, mat: Mat4, s: f64) -> Lazy {
        let own = self.clone();
        Lazy::new(move || own.wall().transformed(&mat, s))
    }
}

/// A node on its way into the plane. The nearest one comes first.
#[derive(PartialEq)]
struct Next(f64, Node, P2);

impl Eq for Next {}

impl Ord for Next {
    fn cmp(&self, o: &Next) -> Ordering {
        let at = |n: &Next| [n.2 .0, n.2 .1];
        o.0.total_cmp(&self.0)
            .then_with(|| o.1.cmp(&self.1))
            .then_with(|| at(o)[0].total_cmp(&at(self)[0]))
            .then_with(|| at(o)[1].total_cmp(&at(self)[1]))
    }
}

impl PartialOrd for Next {
    fn partial_cmp(&self, o: &Next) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// The wall laid flat about the place `(s0, w0)`.
#[derive(Debug, PartialEq)]
pub struct Net {
    wall: Rc<Wall>,
    w0: f64,
    /// The columns of the net.
    lo: i64,
    hi: i64,
    xy: Vec<Option<P2>>,
    /// The cell of the anchor, and which triangle of it.
    start: Cell,
    /// The side of an edge that the next corner of a triangle lies on.
    turn: f64,
}

/// A node that the net does not hold.
const FAR: P2 = (1e9, 1e9);

/// Twice the area of a triangle in the plane, with its sign.
fn area([(ax, ay), (bx, by), (cx, cy)]: [P2; 3]) -> f64 {
    (bx - ax) * (cy - ay) - (cx - ax) * (by - ay)
}

/// The weights of the three corners of a triangle at `(x, y)`.
fn weights(tri: [P2; 3], x: f64, y: f64) -> [f64; 3] {
    let [(ax, ay), (bx, by), (cx, cy)] = tri;
    let d = area(tri);
    let u = ((x - ax) * (cy - ay) - (cx - ax) * (y - ay)) / d;
    let v = ((bx - ax) * (y - ay) - (x - ax) * (by - ay)) / d;
    [1.0 - u - v, u, v]
}

impl Net {
    /// `x` of the plane runs along `way`, and `out` is the side of the wall that the mark is on. None
    /// on the tip of a loft.
    pub fn new(wall: Rc<Wall>, (s0, w0): P2, way: Vec3, out: Vec3) -> Option<Net> {
        let (n, rows) = (wall.cols, wall.rows);
        let (i0, k0) = wall.cell(s0, w0);
        let (lo, hi) = (k0 - n / 2 - 1, k0 + n / 2 + 2);
        let size = ((rows + 1) * (hi - lo + 1)) as usize;
        let start = (i0, k0, 0);
        let mut net = Net { w0, lo, hi, xy: vec![None; size], start, turn: 1.0, wall };
        net.start.2 = net.half((i0, k0), s0, w0);
        let tri = net.corners(net.start);
        let pts = tri.map(|t| net.wall.node(t));
        let b = net.place_in(tri, s0, w0);
        let o: Vec3 = std::array::from_fn(|q| sum((0..3).map(|m| b[m] * pts[m][q])));
        let mut nrm = unit(cross(sub(pts[1], pts[0]), sub(pts[2], pts[0])));
        if nrm == [0.0; 3] {
            return None;
        }
        if dot(nrm, out) < 0.0 {
            nrm = muls(nrm, -1.0);
        }
        let x_ = unit(sub(way, muls(nrm, dot(way, nrm))));
        let y_ = cross(nrm, x_);
        let first = pts.map(|p| (dot(sub(p, o), x_), dot(sub(p, o), y_)));
        net.turn = if area(first) >= 0.0 { 1.0 } else { -1.0 };
        let mut heap: BinaryHeap<Next> =
            (0..3).map(|m| Next(first[m].0 * first[m].0 + first[m].1 * first[m].1, tri[m], first[m])).collect();
        while let Some(Next(_, node, mut at)) = heap.pop() {
            if net.at(node).is_some() {
                continue;
            }
            if !tri.contains(&node) {
                // each triangle that has its other two corners gives a place. The one that the
                // line from the anchor goes through gives the best one
                let got: Vec<_> =
                    net.ready(node, Some(node)).into_iter().filter_map(|(t, m)| net.lay(t, m)).collect();
                let all = sum(got.iter().map(|a| a.1));
                at = (
                    sum(got.iter().map(|a| a.1 * a.0 .0)) / all,
                    sum(got.iter().map(|a| a.1 * a.0 .1)) / all,
                );
            }
            let k = net.index(node);
            net.xy[k] = Some(at);
            for (t, m) in net.ready(node, None) {
                if let Some((p, _)) = net.lay(t, m) {
                    heap.push(Next(p.0 * p.0 + p.1 * p.1, t[m], p));
                }
            }
        }
        Some(net)
    }

    /// The lengths of the whole wall: along and round.
    pub fn size(&self) -> P2 {
        (self.wall.e_s, self.wall.e_w)
    }

    fn index(&self, (i, k): Node) -> usize {
        (i * (self.hi - self.lo + 1) + k - self.lo) as usize
    }

    fn at(&self, n: Node) -> Option<P2> {
        self.xy[self.index(n)]
    }

    fn corners(&self, (i, k, half): Cell) -> Tri {
        triangles(self.wall.diagonal).0[half].map(|(a, b)| (i + a, k + b))
    }

    fn holds_cell(&self, i: i64, k: i64) -> bool {
        (0..self.wall.rows).contains(&i) && (self.lo..self.hi).contains(&k)
    }

    /// Which triangle of a cell holds the place.
    fn half(&self, (i, k): Node, s: f64, w: f64) -> usize {
        let wall = &self.wall;
        let (s0, s1) = (wall.ss[i as usize], wall.ss[i as usize + 1]);
        let a = (s - s0) / (s1 - s0);
        let b = (w - wall.w(k)) / (wall.w(k + 1) - wall.w(k));
        let first = if wall.diagonal == 1 { a >= b } else { a + b <= 1.0 };
        usize::from(!first)
    }

    /// The weights of the corners of `tri` at a place.
    fn place_in(&self, tri: Tri, s: f64, w: f64) -> [f64; 3] {
        weights(tri.map(|(i, k)| (self.wall.w(k), self.wall.ss[i as usize])), w, s)
    }

    /// The triangles about a node with one corner that is not in the plane yet, and which corner:
    /// `only`, or any.
    fn ready(&self, (i, k): Node, only: Option<Node>) -> Vec<(Tri, usize)> {
        let mut out = Vec::new();
        for (di, dk) in [(-1, -1), (-1, 0), (0, -1), (0, 0)] {
            if !self.holds_cell(i + di, k + dk) {
                continue;
            }
            for half in 0..2 {
                let tri = self.corners((i + di, k + dk, half));
                let mut todo = (0..3).filter(|&m| self.at(tri[m]).is_none());
                if let (true, Some(m), None) = (tri.contains(&(i, k)), todo.next(), todo.next()) {
                    if only.is_none_or(|n| n == tri[m]) {
                        out.push((tri, m));
                    }
                }
            }
        }
        out
    }

    /// The place of the corner `m` of a triangle that has its two others in the plane, and its weight.
    fn lay(&self, tri: Tri, m: usize) -> Option<(P2, f64)> {
        let (r, p, q) = (tri[m], tri[(m + 1) % 3], tri[(m + 2) % 3]);
        let (at, (px, py), (qx, qy)) = (self.wall.node(p), self.at(p)?, self.at(q)?);
        let (e, f) = (sub(self.wall.node(q), at), sub(self.wall.node(r), at));
        let ee = dot(e, e);
        let (dx, dy) = (qx - px, qy - py);
        let flat = (dx * dx + dy * dy).sqrt();
        if ee <= 0.0 || flat <= 0.0 {
            return None;
        }
        let t = dot(f, e) / ee;
        let g = sub(f, muls(e, t));
        let h = self.turn * dot(g, g).sqrt();
        let x = px + dx * t - dy / flat * h;
        let y = py + dy * t + dx / flat * h;
        // where the line from the anchor to the corner meets the edge, 0 to 1 on it
        let d = dy * x - dx * y;
        let c = if d != 0.0 { (px * y - py * x) / d } else { 9.0 };
        Some(((x, y), 1.0 / (1e-3 + 0.0_f64.max(-c).max(c - 1.0))))
    }

    /// The corners of a triangle in the plane. None where the net does not hold it or folds.
    fn flat(&self, tri: Tri) -> Option<[P2; 3]> {
        let got = [self.at(tri[0])?, self.at(tri[1])?, self.at(tri[2])?];
        (area(got) * self.turn > 1e-12 * (self.wall.e_w * self.wall.e_w)).then_some(got)
    }

    /// The triangle below `(x, y)` and the weights of its corners: a walk from the anchor toward the
    /// point. Past the end of the wall it is the last triangle, and a weight is negative.
    fn find_triangle(&self, x: f64, y: f64) -> (Tri, [f64; 3]) {
        let mut cell = self.start;
        let mut tri = self.corners(cell);
        let mut b = weights(self.corner_places(tri), x, y);
        'walk: for _ in 0..4 * (self.wall.rows + self.wall.cols) {
            let mut order = [0, 1, 2];
            order.sort_by(|&p, &q| b[p].total_cmp(&b[q]));
            for m in order {
                if b[m] >= -1e-12 {
                    return (tri, b);
                }
                let (di, dk, other) = triangles(self.wall.diagonal).1[cell.2][m];
                let to = (cell.0 + di, cell.1 + dk, other);
                if !self.holds_cell(to.0, to.1) {
                    continue;
                }
                if let Some(flat) = self.flat(self.corners(to)) {
                    (cell, tri, b) = (to, self.corners(to), weights(flat, x, y));
                    continue 'walk;
                }
            }
            break;
        }
        (tri, b)
    }

    fn corner_places(&self, tri: Tri) -> [P2; 3] {
        tri.map(|t| self.at(t).unwrap_or(FAR))
    }

    /// The place `(s, w)` of a point of the plane, and the direction of `x` there.
    pub fn walk(&self, x: f64, y: f64) -> (f64, f64, Vec3) {
        let wall = &self.wall;
        let (tri, b) = self.find_triangle(x, y);
        let s = sum((0..3).map(|m| b[m] * wall.ss[tri[m].0 as usize]));
        let w = sum((0..3).map(|m| b[m] * wall.w(tri[m].1)));
        let flat = self.corner_places(tri);
        let [(_, ay), (_, by), (_, cy)] = flat;
        let [pa, pb, pc] = tri.map(|t| wall.node(t));
        let d = area(flat);
        let way = sub(muls(sub(pb, pa), (cy - ay) / d), muls(sub(pc, pa), (by - ay) / d));
        (s, w, way)
    }

    /// The point of the facets at a point of the plane.
    pub fn point(&self, x: f64, y: f64) -> Vec3 {
        let (tri, b) = self.find_triangle(x, y);
        let [pa, pb, pc] = tri.map(|t| self.wall.node(t));
        add(add(muls(pa, b[0]), muls(pb, b[1])), muls(pc, b[2]))
    }

    /// The `(x, y)` of a place, the near way round. The inverse of [`Net::walk`].
    pub fn find(&self, s: f64, w: f64) -> P2 {
        let wall = &self.wall;
        let w = w - wall.e_w * ((w - self.w0) / wall.e_w + 0.5).floor();
        let k = (self.lo..self.hi).rev().find(|&k| wall.w(k) <= w).unwrap_or(self.lo);
        let i = (1..wall.rows).rev().find(|&i| wall.ss[i as usize] <= s).unwrap_or(0);
        let tri = self.corners((i, k, self.half((i, k), s, w)));
        let (b, got) = (self.place_in(tri, s, w), self.corner_places(tri));
        (sum((0..3).map(|m| b[m] * got[m].0)), sum((0..3).map(|m| b[m] * got[m].1)))
    }

    /// Is the line to `(x, y)` in the net, less than half a turn round?
    pub fn fits(&self, x: f64, y: f64) -> bool {
        let (_, b) = self.find_triangle(x, y);
        let (s, w, _) = self.walk(x, y);
        let past = !(0.0 < s && s < self.wall.e_s);
        (b.iter().all(|&b| b >= -1e-9) || past) && (w - self.w0).abs() < 0.499 * self.wall.e_w
    }

    /// Is the point on the wall?
    pub fn holds(&self, x: f64, y: f64) -> bool {
        let (s, e) = (self.walk(x, y).0, self.wall.e_s);
        -1e-9 * e <= s && s <= e * (1.0 + 1e-9)
    }

    /// How far the facets below `pts` stand off a chord of the length `len`. The cells of a relief are
    /// such chords.
    pub fn off_chord(&self, pts: &[P2], len: f64) -> f64 {
        let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for p in pts {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        let (lo, hi) = ((lo.0 - len, lo.1 - len), (hi.0 + len, hi.1 + len));
        let d = 0.25 * len;
        let (nx, ny) = (((hi.0 - lo.0) / d).ceil() as usize, ((hi.1 - lo.1) / d).ceil() as usize);
        let at: Vec<Vec<Vec3>> = (0..=nx)
            .map(|i| (0..=ny).map(|j| self.point(lo.0 + d * i as f64, lo.1 + d * j as f64)).collect())
            .collect();
        let mut far = 0.0_f64;
        for i in 0..=nx {
            for j in 0..=ny {
                for (a, b) in [(1, 0), (0, 1)] {
                    if i + 4 * a > nx || j + 4 * b > ny {
                        continue;
                    }
                    let (p, q) = (at[i][j], at[i + 4 * a][j + 4 * b]);
                    for m in 1..4 {
                        let (t, c) = (0.25 * m as f64, at[i + m * a][j + m * b]);
                        let g: Vec3 = std::array::from_fn(|z| p[z] + (q[z] - p[z]) * t - c[z]);
                        far = far.max(dot(g, g).sqrt());
                    }
                }
            }
        }
        far
    }

    /// The part of the mesh below the box of a footprint, `s` and then `w`, as `Tube::cells`.
    pub fn cells(&self, [s0, s1, w0, w1]: [f64; 4], place: [f64; 3]) -> serde_json::Value {
        let wall = &self.wall;
        let across = |n: std::ops::RangeInclusive<i64>, at: &dyn Fn(i64) -> f64, lo: f64, hi: f64| {
            let (a, b) = (*n.start(), *n.end());
            let first = n.clone().rev().find(|&k| at(k) <= lo).unwrap_or(a);
            let last = n.clone().find(|&k| at(k) >= hi).unwrap_or(b);
            (first - 1).max(a)..=(last + 1).min(b)
        };
        let rows = across(0..=wall.rows, &|i| wall.ss[i as usize], s0, s1);
        let cols = across(self.lo..=self.hi, &|k| wall.w(k), w0, w1);
        let nodes = || rows.clone().flat_map(|i| cols.clone().map(move |k| (i, k)));
        serde_json::json!({
            "s": rows.clone().map(|i| wall.ss[i as usize]).collect::<Vec<_>>(),
            "w": cols.clone().map(|k| wall.w(k)).collect::<Vec<_>>(),
            "at": nodes().map(|n| wall.node(n)).collect::<Vec<_>>(),
            "xy": nodes().map(|n| self.at(n).unwrap_or(FAR)).collect::<Vec<_>>(),
            "turn": [0.0, wall.e_w],
            "box": [s0, s1, w0, w1],
            "diagonal": wall.diagonal,
            "place": place,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn wall(f: impl Fn(f64, f64) -> Vec3, cols: usize, rows: usize, diagonal: i64) -> Rc<Wall> {
        let u = |k: usize| k as f64 / cols as f64;
        let at: Vec<Vec3> = (0..=rows)
            .flat_map(|i| (0..=cols).map(move |k| (i, k % cols)))
            .map(|(i, k)| f(u(k), i as f64 / rows as f64))
            .collect();
        let round = sum(at[..=cols].windows(2).map(|p| dist3(p[0], p[1])));
        Rc::new(Wall::new(cols, at, (0..=cols).map(u).collect(), round, diagonal))
    }

    /// The anchor is at `u0` round and half of the way along.
    fn net(w: &Rc<Wall>, u0: f64) -> Net {
        let (s, c) = (TAU * u0).sin_cos();
        Net::new(w.clone(), (0.5 * w.e_s, u0 * w.e_w), [-s, c, 0.0], [c, s, 0.0]).unwrap()
    }

    /// A cone has an exact map: its development. Each facet is flat, so the error is that of the
    /// facets, and it goes down with their number.
    #[test]
    fn the_net_of_a_cone_is_its_development() {
        let (r0, r1, h, u0) = (0.2, 0.1, 0.3_f64, 0.3137);
        let f = |u: f64, v: f64| {
            let r = r0 + (r1 - r0) * v;
            [r * (TAU * u).cos(), r * (TAU * u).sin(), h * v]
        };
        let k = (r0 - r1) / h.hypot(r1 - r0);
        for (cols, rows, limit) in [(96, 1, 1.5e-3), (192, 8, 2e-4)] {
            for diagonal in [1, -1] {
                let w = wall(f, cols, rows, diagonal);
                let n = net(&w, u0);
                for j in 0..24 {
                    let a = TAU * f64::from(j) / 24.0;
                    let (x, y) = (0.1 * a.cos(), 0.1 * a.sin());
                    let (s, w_, _) = n.walk(x, y);
                    let rho = |v: f64| (r0 + (r1 - r0) * v) / k;
                    let (rho, th) = (rho(s / w.e_s), (w_ / w.e_w - u0) * TAU * k);
                    let (i, j) = (rho * th.sin(), 0.15 / k - rho * th.cos());
                    assert!((i - x).hypot(j - y) < limit, "{cols} {diagonal} {a}: {i} {j}, not {x} {y}");
                    let back = n.find(s, w_ + w.e_w);
                    assert!((back.0 - x).hypot(back.1 - y) < 1e-12);
                }
            }
        }
    }

    /// On a square tower with sloped sides a mark folds over the corner: a length in the plane is the
    /// length on the two sides, and no triangle changes its size.
    #[test]
    fn the_net_of_flat_sides_is_exact() {
        let f = |u: f64, v: f64| {
            let r = 0.2 - 0.08 * v;
            let (x, y) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][(u * 4.0).round() as usize % 4];
            [r * x, r * y, 0.4 * v]
        };
        for diagonal in [1, -1] {
            let w = wall(f, 4, 1, diagonal);
            let n = Net::new(w.clone(), (0.5 * w.e_s, 0.2 * w.e_w), [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]).unwrap();
            for (i, k) in [(0, 0), (0, 1)] {
                for half in 0..2 {
                    let t = n.corners((i, k, half));
                    for m in 0..3 {
                        let (a, b) = (n.at(t[m]).unwrap(), n.at(t[(m + 1) % 3]).unwrap());
                        let real = dist3(w.node(t[m]), w.node(t[(m + 1) % 3]));
                        assert!(((a.0 - b.0).hypot(a.1 - b.1) - real).abs() < 1e-14);
                    }
                }
            }
            assert!(n.fits(0.1, 0.0) && n.holds(0.1, 0.1) && !n.holds(0.0, 0.3));
            assert!(n.off_chord(&[(-0.15, 0.0), (-0.1, 0.05)], 0.02) < 1e-12);
            assert!(n.off_chord(&[(0.0, 0.0), (0.2, 0.05)], 0.02) > 5e-3);
        }
    }

    /// A mark goes less than half of the way round.
    #[test]
    fn a_net_holds_half_of_the_way_round() {
        let f = |u: f64, v: f64| [0.2 * (TAU * u).cos(), 0.2 * (TAU * u).sin(), 0.4 * v];
        let n = net(&wall(f, 64, 1, 1), 0.9);
        for side in [1.0, -1.0] {
            assert!(n.fits(side * 0.61, 0.1) && !n.fits(side * 0.64, 0.1));
        }
    }

    /// Near the edge of a net the facets of a body that curves both ways do not fold.
    #[test]
    fn no_facet_of_a_vase_folds() {
        let f = |u: f64, v: f64| {
            let r = 0.12 + 0.05 * (1.2 * std::f64::consts::PI * v).sin();
            [r * (TAU * u).cos(), r * (TAU * u).sin(), 0.35 * v]
        };
        for (cols, rows) in [(96, 16), (192, 16), (48, 8)] {
            let n = net(&wall(f, cols, rows, 1), 0.3137);
            for i in 0..rows as i64 {
                for k in n.lo..n.hi {
                    assert!((0..2).all(|h| n.flat(n.corners((i, k, h))).is_some()), "{cols} {i} {k}");
                }
            }
        }
    }
}
