//! A decal as a surface of its own (`aitna export glb --decals layers`; DECISIONS, "`--decals
//! layers` gives each mark its own mesh and material").
//!
//! The faces of a layer are the faces of the host, cut to the marks in the development of the
//! host. So a mark does not cover a hole or a groove, and it follows the wall of a cylinder.

use super::{cross, dot, sub, Decal, Ground, Host, Mark, Outline, Place, Spot, Stack};
use crate::outline2::Loops;
use crate::mesh::Mesh;
use crate::relief::P2;
use crate::texbake::{Image, AUTO_MAX_PX};
use std::f64::consts::TAU;

/// The most edges of an outline that cuts the faces. The outline of a mark is in the alpha of
/// its picture when it has more, or when it is not convex.
const CUT_EDGES: usize = 64;

/// The most edges of all outlines of one decal that cut the faces. Each edge is a triangle or more.
const CUT_ALL: usize = 4096;

/// One decal on one part, apart from its host.
pub struct Layer {
    pub decal: Decal,
    /// Does a later mark lie on one of these marks?
    pub covered: bool,
    /// The triangles of the host that can hold it.
    tris: Vec<usize>,
    /// This decal alone, in the plane of its host.
    pub(super) stack: Stack,
    /// The raster: a cell for each shape of mark, in a grid. One shape fills it.
    raster: Stack,
    /// The cells of a row and of a column.
    cells: (u32, u32),
    /// The cell of each mark.
    cell: Vec<usize>,
    /// How many marks lie below each mark, and itself.
    levels: Vec<u32>,
    /// The convex outline of each mark, when it cuts the faces.
    cut: Option<Vec<Vec<P2>>>,
}

/// One triangle of a layer.
pub struct Face {
    /// The triangle of the host that it is a part of.
    pub tri: usize,
    /// Each corner as weights of the three corners of `tri`.
    pub at: [[f64; 3]; 3],
    /// The raster coordinate of each corner, `v` down.
    pub uv: [P2; 3],
    /// Each corner in metres from the centre of its mark, along the axes of the mark.
    pub on: [P2; 3],
    /// The place of each corner across the box of its mark, 0 to 1, `v` down.
    pub across: [P2; 3],
    /// The mark, as an index of the marks of the decal.
    pub mark: usize,
    /// How many marks lie below it, and itself.
    pub level: u32,
}

/// A raster of one channel. A texel that no mark covers holds the value of its neighbours, so a
/// filter mixes no other colour into the edge of a mark.
pub struct Texels {
    pub size: (u32, u32),
    pub values: Vec<[f64; 3]>,
    pub alpha: Vec<f64>,
}

/// The layers of one part, bottom first. Each entry of `slots` is the decals of one slot, bottom
/// first, and the triangles of it. A mark over two materials of its host is in two slots.
pub fn layers(slots: &[(Vec<Decal>, Vec<usize>)]) -> Vec<Layer> {
    let mut all: Vec<Layer> = Vec::new();
    for (decals, tris) in slots {
        let mut next = 0;
        let mut mine = Vec::with_capacity(decals.len());
        for d in decals {
            let known = all[next..].iter().position(|l| l.decal == *d);
            let at = next + known.unwrap_or(0);
            if known.is_none() {
                all.insert(at, Layer::new(d));
            }
            all[at].tris.extend(tris);
            mine.push(at);
            next = at + 1;
        }
        let stack = Stack::new(decals);
        let host = &stack.host;
        let mut below: Vec<(usize, &Spot, u32)> = Vec::new();
        for (&at, spots) in mine.iter().zip(&stack.layers) {
            for (i, s) in spots.iter().enumerate() {
                let mut level = 1;
                for &(k, b, up) in &below {
                    if meet(s, b, host) {
                        level = level.max(up + 1);
                        all[k].covered |= k != at;
                    }
                }
                all[at].levels[i] = all[at].levels[i].max(level);
                below.push((at, s, level));
            }
        }
    }
    all
}

/// Do the boxes of two marks have a common area? Two discs compare their circles.
fn meet(a: &Spot, b: &Spot, host: &Host) -> bool {
    let (turn, up) = (host.turn(), host.up());
    let near = |d: f64, turn: f64| if turn > 0.0 { d - turn * (d / turn).round() } else { d };
    let d = (near(b.c.0 - a.c.0, turn), near(b.c.1 - a.c.1, up));
    if !matches!(host, Host::Flat(..) | Host::Wall(..)) {
        // the sides of a mark are curves in this plane, so its box there answers
        return d.0.abs() < a.ex + b.ex && d.1.abs() < a.ey + b.ey;
    }
    let slack = 1e-6 * a.hw.min(a.hh).min(b.hw).min(b.hh);
    if let (Outline::Disc, Outline::Disc) = (&a.outline, &b.outline) {
        return (d.0 * d.0 + d.1 * d.1).sqrt() < a.hw + b.hw - slack;
    }
    // a line between two rectangles is parallel to a side of one
    let reach = |s: &Spot, n: P2| {
        s.hw * (s.ax.0 * n.0 + s.ax.1 * n.1).abs() + s.hh * (s.ay.0 * n.0 + s.ay.1 * n.1).abs()
    };
    [a.ax, a.ay, b.ax, b.ay]
        .iter()
        .all(|&n| (d.0 * n.0 + d.1 * n.1).abs() < reach(a, n) + reach(b, n) - slack)
}

/// The outline of a mark when it is convex with few edges, in the direction of a left turn.
fn convex(m: &Mark) -> Option<Vec<P2>> {
    if let Some(l) = &m.loops {
        return convex_loop(l);
    }
    Some(if m.disc {
        let at = |i: usize| TAU * i as f64 / CUT_EDGES as f64;
        (0..CUT_EDGES).map(|i| (m.hw * at(i).cos(), m.hw * at(i).sin())).collect()
    } else {
        vec![(-m.hw, -m.hh), (m.hw, -m.hh), (m.hw, m.hh), (-m.hw, m.hh)]
    })
}

fn convex_loop(loops: &Loops) -> Option<Vec<P2>> {
    let [outline] = &loops[..] else { return None };
    let mut p = outline.clone();
    p.dedup();
    if p.first() == p.last() {
        p.pop();
    }
    let n = p.len();
    if !(3..=CUT_EDGES).contains(&n) {
        return None;
    }
    let edge = |i: usize| (p[(i + 1) % n].0 - p[i % n].0, p[(i + 1) % n].1 - p[i % n].1);
    let turns: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (edge(i), edge(i + 1));
            (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1)
        })
        .collect();
    // one turn and no more: the outline of a star also turns to one side only
    let all: f64 = turns.iter().sum();
    let one = (all.abs() - TAU).abs() < 1e-6;
    if !one || turns.iter().any(|t| t * all.signum() < -1e-9) {
        return None;
    }
    if all < 0.0 {
        p.reverse();
    }
    Some(p)
}

/// A corner of a cut face: its place on the mark, and its weights on the face of the host.
type Corner = (P2, [f64; 3]);

/// The part of a convex polygon where `inside` is not negative.
fn half(poly: &[Corner], inside: impl Fn(P2) -> f64) -> Vec<Corner> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, b) in poly.iter().enumerate() {
        let a = &poly[(i + poly.len() - 1) % poly.len()];
        let (da, db) = (inside(a.0), inside(b.0));
        if (da < 0.0) != (db < 0.0) {
            let t = da / (da - db);
            let mix = |a: f64, b: f64| a + (b - a) * t;
            out.push((
                (mix(a.0 .0, b.0 .0), mix(a.0 .1, b.0 .1)),
                [0, 1, 2].map(|k| mix(a.1[k], b.1[k])),
            ));
        }
        if db >= 0.0 {
            out.push(*b);
        }
    }
    out
}

/// How much larger a cell is than its mark, when the raster has many cells.
const CELL_GAP: f64 = 1.125;

impl Layer {
    fn new(d: &Decal) -> Layer {
        let stack = Stack::new(std::slice::from_ref(d));
        let spots = &stack.layers[0];
        let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs();
        let mut shapes: Vec<usize> = Vec::new();
        let mut cell = Vec::with_capacity(spots.len());
        for (i, k) in d.marks.iter().enumerate() {
            // a pattern of the part below is another picture at each mark
            let known = shapes.iter().position(|&s| {
                if d.part.is_some() {
                    return false;
                }
                let m = &d.marks[s];
                same(k.hw, m.hw) && same(k.hh, m.hh) && k.disc == m.disc && k.loops == m.loops
            });
            cell.push(known.unwrap_or_else(|| {
                shapes.push(i);
                shapes.len() - 1
            }));
        }
        let widest = |f: fn(&Mark) -> f64| shapes.iter().map(|&i| f(&d.marks[i])).fold(1e-12, f64::max);
        // a filter reads the neighbours of a texel, so two cells have a space between them
        let gap = if shapes.len() > 1 { 2.0 * CELL_GAP } else { 2.0 };
        let (w, h) = (gap * widest(|m| m.hw), gap * widest(|m| m.hh));
        let n = shapes.len() as f64;
        let across = (n * h / w).sqrt().ceil().clamp(1.0, n);
        let down = (n / across).ceil();
        let put = |(k, &i): (usize, &usize)| {
            let (m, s) = (&d.marks[i], &spots[i]);
            let at = k as f64;
            Spot {
                c: (w * (at % across + 0.5), h * ((at / across).floor() + 0.5)),
                ax: (1.0, 0.0),
                ay: (0.0, 1.0),
                ex: m.hw,
                ey: m.hh,
                hw: m.hw,
                hh: m.hh,
                outline: match &s.outline {
                    Outline::Disc => Outline::Disc,
                    Outline::Quad => Outline::Quad,
                    Outline::Region(f) => Outline::Region(f.clone()),
                },
                sticker: None,
                cells: None,
            }
        };
        let raster = Stack {
            host: Host::Flat([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            layers: vec![shapes.iter().enumerate().map(put).collect()],
            lo: (0.0, 0.0),
            hi: (w * across, h * down),
            facing: None,
        };
        let cells = (across as u32, down as u32);
        let cut: Option<Vec<Vec<P2>>> = d.marks.iter().map(convex).collect();
        let many = |c: &Vec<Vec<P2>>| c.iter().filter(|p| p.len() > 4).map(Vec::len).sum::<usize>();
        let cut = cut.filter(|c| many(c) <= CUT_ALL);
        let levels = vec![1; spots.len()];
        Layer { decal: d.clone(), covered: false, tris: Vec::new(), raster, cells, cell, levels, cut, stack }
    }

    /// Do the faces end at the outline of the mark? If not, the alpha of the picture cuts it.
    pub fn is_cut(&self) -> bool {
        self.cut.is_some()
    }

    /// What the raster depends on, beside the material: two layers with one key have one raster.
    pub fn raster_key(&self) -> String {
        let fine = |v: f64| (v * 1e9).round() as i64;
        let mut seen = 0;
        let mut key = match &self.decal.part {
            Some(part) => format!("{part:?}{:?}{:?}", self.decal.marks, self.decal.axis),
            None => String::new(),
        };
        for (m, &c) in self.decal.marks.iter().zip(&self.cell) {
            if c == seen {
                seen += 1;
                key += &format!("{:?}", (fine(m.hw), fine(m.hh), m.disc, &m.loops));
            }
        }
        key
    }

    /// This layer with the decal of another pose of its host.
    pub(super) fn at_pose(&self, d: &Decal) -> Layer {
        Layer { tris: self.tris.clone(), levels: self.levels.clone(), ..Layer::new(d) }
    }

    /// The area of a mark that no edge of the host cuts. `bounds` is the area of its box.
    pub(super) fn area(&self, mark: usize, bounds: f64) -> f64 {
        let Some(cut) = &self.cut else { return bounds };
        let p = &cut[mark];
        let next = p.iter().cycle().skip(1);
        0.5 * p.iter().zip(next).map(|(a, b)| a.0 * b.1 - a.1 * b.0).sum::<f64>()
    }

    /// The size of the raster, with about `detail` texels across the short side of a cell. The
    /// texels are about square, so a stripe is as sharp along it as across it.
    pub fn size(&self, detail: u32) -> (u32, u32) {
        let (across, down) = self.cells;
        let (w, h) = (self.raster.hi.0 / f64::from(across), self.raster.hi.1 / f64::from(down));
        let long = (w.max(h) / w.min(h).max(1e-12)).min(64.0);
        // one step down is less than a third of the texels
        let side = |x: f64| ((x / 1.3).ceil() as u32).next_power_of_two();
        let most = AUTO_MAX_PX.max(detail);
        let far = side(f64::from(detail) * long).clamp(detail, most);
        let near = side(f64::from(far) / long).clamp(32, far);
        let (w, h) = if w >= h { (far, near) } else { (near, far) };
        let all = |cell: u32, n: u32| {
            let least = f64::from(n) * super::MARK_PX;
            side(f64::from(cell) * f64::from(n)).min(most.max(side(least)))
        };
        (all(w, across), all(h, down))
    }

    /// The faces of the host cut to the marks.
    pub fn faces(&self, mesh: &Mesh) -> Vec<Face> {
        let host = &self.stack.host;
        let turn = host.turn();
        let mut out = Vec::new();
        for &tri in &self.tris {
            let p = mesh.tris[tri].map(|v| mesh.pos[v as usize]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            if self.stack.facing.is_some_and(|f| dot(n, f) <= 0.0) {
                continue;
            }
            let near = |s: f64, to: f64| if turn > 0.0 { s - turn * ((s - to) / turn).round() } else { s };
            let marks = self.decal.marks.iter().zip(&self.stack.layers[0]).enumerate();
            let (own, flat): (Vec<_>, Vec<_>) =
                marks.partition(|(_, (_, s))| s.sticker.is_some() || s.cells.is_some());
            for (i, (mark, spot)) in own {
                if let Some(q) = spot.corners(mark, p) {
                    self.cut_face(tri, q, i, spot, 0.0, &mut out);
                }
            }
            if flat.is_empty() {
                continue;
            }
            let mut q = p.map(|p| host.at(p));
            (q[1].0, q[2].0) = (near(q[1].0, q[0].0), near(q[2].0, q[0].0));
            for (i, (_, spot)) in flat {
                let first = near(q[0].0, spot.c.0) - q[0].0;
                // a face can reach a mark from each side of the seam
                let copies: &[f64] = if turn > 0.0 { &[-1.0, 0.0, 1.0] } else { &[0.0] };
                for k in copies {
                    let q = q.map(|(s, t)| (s + first + k * turn - spot.c.0, t - spot.c.1));
                    let apart = |v: [f64; 3], e: f64| v.iter().all(|x| *x >= e) || v.iter().all(|x| *x <= -e);
                    if apart(q.map(|q| q.0), spot.ex) || apart(q.map(|q| q.1), spot.ey) {
                        continue;
                    }
                    let along = |(s, t): P2| (s * spot.ax.0 + t * spot.ax.1, s * spot.ay.0 + t * spot.ay.1);
                    self.cut_face(tri, q.map(along), i, spot, turn, &mut out);
                }
            }
        }
        out
    }

    /// One face of the host on one mark. `q` is the face in the footprint coordinate of the mark.
    fn cut_face(&self, tri: usize, q: [P2; 3], i: usize, spot: &Spot, turn: f64, out: &mut Vec<Face>) {
        let corner = |k: usize| {
            let mut w = [0.0; 3];
            w[k] = 1.0;
            (q[k], w)
        };
        let mut poly: Vec<Corner> = (0..3).map(corner).collect();
        let (hw, hh) = (spot.hw, spot.hh);
        let sides = vec![(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)];
        let sides = self.cut.as_ref().map_or(&sides, |c| &c[i]);
        for (k, a) in sides.iter().enumerate() {
            let b = sides[(k + 1) % sides.len()];
            poly = half(&poly, |p| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0));
        }
        if turn > 0.0 && spot.ex > 0.5 * turn {
            // the mark is wider than the wall: each point shows the nearest part of it
            let along = |p: P2| p.0 * spot.ax.0 + p.1 * spot.ay.0;
            poly = half(&poly, |p| 0.5 * turn - along(p));
            poly = half(&poly, |p| 0.5 * turn + along(p));
        }
        let (c, hi) = (self.raster.layers[0][self.cell[i]].c, self.raster.hi);
        let uv = |(x, y): P2| ((c.0 + x) / hi.0, 1.0 - (c.1 + y) / hi.1);
        for k in 1..poly.len().max(1) - 1 {
            let c = [poly[0], poly[k], poly[k + 1]];
            let [a, b, d] = c.map(|c| c.0);
            let area = (b.0 - a.0) * (d.1 - a.1) - (b.1 - a.1) * (d.0 - a.0);
            if area.abs() <= 1e-10 * hw * hh {
                continue;
            }
            let across = |(x, y): P2| (0.5 + 0.5 * x / hw.max(1e-12), 0.5 - 0.5 * y / hh.max(1e-12));
            out.push(Face {
                tri,
                at: c.map(|c| c.1),
                uv: c.map(|c| uv(c.0)),
                on: c.map(|c| c.0),
                across: c.map(|c| across(c.0)),
                mark: i,
                level: self.levels[i],
            });
        }
    }

    /// The sample at `at` of the mark that the cell `k` of the raster shows.
    fn sample(&self, k: usize, at: P2, part: P2) -> Place<'_> {
        let mark = self.cell.iter().position(|&c| c == k).unwrap_or(0);
        Place { at, part, on: Ground::Mark(&self.stack.host, &self.stack.layers[0][mark]) }
    }

    /// One channel of the decal. `paint` is that of [`Stack::bake`].
    pub fn texels(&self, (w, h): (u32, u32), paint: impl Fn(&Place) -> ([f64; 3], f64)) -> Texels {
        const SS: usize = 2;
        let r = &self.raster;
        let (du, dv) = ((r.hi.0 - r.lo.0) / f64::from(w), (r.hi.1 - r.lo.1) / f64::from(h));
        let sample = du.max(dv) / SS as f64;
        let mut values = Vec::with_capacity(w as usize * h as usize);
        let (mut alpha, mut shown, mut met) = (values.clone(), Vec::new(), Vec::new());
        for j in 0..h {
            let row = r.hi.1 - (f64::from(j) + 0.5) * dv;
            let spots = r.layers[0].iter().enumerate();
            let spots: Vec<(usize, &Spot)> =
                spots.filter(|(_, s)| (row - s.c.1).abs() <= s.ey + 4.0 * dv).collect();
            for i in 0..w {
                let col = r.lo.0 + (f64::from(i) + 0.5) * du;
                let (mut sum, mut a_sum, mut seen) = ([0.0; 3], 0.0, 0.0);
                for k in 0..SS * SS {
                    let off = |k: usize| (k as f64 + 0.5) / SS as f64 - 0.5;
                    let (s, t) = (col + off(k % SS) * du, row - off(k / SS) * dv);
                    let (mut c, mut a, mut hit) = ([0.0; 3], 0.0, false);
                    for (k, spot) in &spots {
                        let (x, y) = spot.local(s, t, 0.0, None);
                        // the faces are the outline, so the picture goes on a little beyond it
                        let cover = match self.is_cut() {
                            true if spots.len() == 1 && self.cells == (1, 1) => 1.0,
                            true => f64::from(u8::from(spot.cover(x, y, 8.0 * sample) > 0.0)),
                            false => spot.cover(x, y, sample),
                        };
                        if cover <= 0.0 {
                            continue;
                        }
                        hit = true;
                        let part = (x / spot.hw.max(1e-12), y / spot.hh.max(1e-12));
                        let (v, own) = paint(&self.sample(*k, (x, y), part));
                        let k = cover * own;
                        (0..3).for_each(|n| c[n] += (v[n] - c[n]) * k);
                        a += (1.0 - a) * k;
                    }
                    (0..3).for_each(|n| sum[n] += c[n]);
                    a_sum += a;
                    seen += f64::from(u8::from(hit));
                }
                shown.push(a_sum > 1e-6);
                met.push(seen > 0.0);
                values.push(sum.map(|c| if a_sum > 1e-6 { c / a_sum } else { 0.0 }));
                let all = if self.is_cut() { f64::max(seen, 1.0) } else { (SS * SS) as f64 };
                alpha.push([a_sum / all, 0.0, 0.0]);
            }
        }
        spread(w as usize, &mut values, shown);
        if self.is_cut() {
            spread(w as usize, &mut alpha, met);
        }
        Texels { size: (w, h), values, alpha: alpha.iter().map(|a| a[0]).collect() }
    }

    /// The normal texture of the decal ([`Stack::bake_normal`]).
    pub fn normals(&self, size: (u32, u32), height: impl Fn(&Place) -> f64) -> Image {
        // the composite has one layer, so the centre of a cell says which one it is
        let cell = |p: &Place| match p.on {
            Ground::Plane(_, at) => {
                let all = self.raster.layers[0].iter().map(|s| (at.0 - s.c.0).hypot(at.1 - s.c.1));
                all.enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |(k, _)| k)
            }
            Ground::Mark(..) => 0,
        };
        self.raster.bake_normal(size, |_, p| height(&self.sample(cell(p), p.at, p.part)), |_, _| 1.0)
    }
}

/// Give each texel with no value the mean of its neighbours that have one, 8 texels far, and the
/// others the mean of all.
fn spread(w: usize, px: &mut [[f64; 3]], mut known: Vec<bool>) {
    let h = px.len() / w.max(1);
    let mean = |at: &mut dyn Iterator<Item = [f64; 3]>| {
        let (sum, n) = at.fold(([0.0; 3], 0.0), |(s, n), v| ([0, 1, 2].map(|k| s[k] + v[k]), n + 1.0));
        (n > 0.0).then(|| sum.map(|c| c / n))
    };
    if known.iter().all(|k| *k) {
        return;
    }
    let all = mean(&mut px.iter().zip(&known).filter(|(_, k)| **k).map(|(v, _)| *v));
    for _ in 0..8 {
        let mut found = Vec::new();
        for i in (0..px.len()).filter(|&i| !known[i]) {
            let (x, y) = (i % w, i / w);
            let around = (y.saturating_sub(1)..=(y + 1).min(h - 1))
                .flat_map(|y| (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |x| y * w + x));
            if let Some(v) = mean(&mut around.filter(|&k| known[k]).map(|k| px[k])) {
                found.push((i, v));
            }
        }
        for (i, v) in found {
            (px[i], known[i]) = (v, true);
        }
    }
    for i in (0..px.len()).filter(|&i| !known[i]) {
        px[i] = all.unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// A decal on the plane z = 0, or on the wall of radius `r` about z. Each mark is
    /// `(x or angle, y or height, turn, hw, hh)`.
    fn decal(kind: &str, r: f64, loops: Option<Value>, marks: &[[f64; 5]]) -> Decal {
        let marks: Vec<Value> = marks
            .iter()
            .map(|&[u, v, turn, hw, hh]| {
                let (e, f) = if r > 0.0 {
                    ([-u.sin(), u.cos(), 0.0], [0.0, 0.0, 1.0])
                } else {
                    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
                };
                let (o, n) = if r > 0.0 {
                    ([r * u.cos(), r * u.sin(), v], [u.cos(), u.sin(), 0.0])
                } else {
                    ([u, v, 0.0], [0.0, 0.0, 1.0])
                };
                let mix = |a: f64, b: f64| [0, 1, 2].map(|k| a * e[k] + b * f[k]);
                let (c, s) = (turn.cos(), turn.sin());
                let mut m = json!({ "kind": kind, "o": o, "n": n, "tu": mix(c, s), "tv": mix(-s, c),
                                    "hw": hw, "hh": hh });
                if r > 0.0 {
                    m["radius"] = json!(r);
                }
                if let Some(l) = &loops {
                    m["loops"] = l.clone();
                }
                m
            })
            .collect();
        let axis = if r > 0.0 { json!([0.0, 0.0, 1.0]) } else { Value::Null };
        let rec = json!({ "marks": marks, "axis": axis, "surface": "badge" });
        Decal::read(&rec, &json!({ "base_colour": [1.0, 0.0, 0.0] })).expect("a decal")
    }

    /// A square of side 2 with its middle square of side 1 cut out, as 8 triangles.
    fn frame() -> Mesh {
        let at = |s: f64| [[-s, -s, 0.0], [s, -s, 0.0], [s, s, 0.0], [-s, s, 0.0]];
        let pos = [at(1.0), at(0.5)].concat();
        let side = |k: u32| [[k, (k + 1) % 4, 4 + (k + 1) % 4], [k, 4 + (k + 1) % 4, 4 + k]];
        Mesh { pos, tris: (0..4).flat_map(side).collect(), ..Default::default() }
    }

    fn mesh_point(m: &Mesh, f: &Face, k: usize) -> [f64; 3] {
        let p = m.tris[f.tri].map(|v| m.pos[v as usize]);
        [0, 1, 2].map(|c| (0..3).map(|j| f.at[k][j] * p[j][c]).sum::<f64>())
    }

    fn area(m: &Mesh, faces: &[Face]) -> f64 {
        let at = |f: &Face, k: usize| mesh_point(m, f, k);
        let one = |f: &Face| {
            let n = cross(sub(at(f, 1), at(f, 0)), sub(at(f, 2), at(f, 0)));
            0.5 * dot(n, n).sqrt()
        };
        faces.iter().map(one).sum()
    }

    fn only(d: Decal, tris: usize) -> Layer {
        layers(&[(vec![d], (0..tris).collect())]).remove(0)
    }

    #[test]
    fn a_mark_does_not_cover_the_hole_of_its_host() {
        let l = only(decal("quad", 0.0, None, &[[0.0, 0.0, 0.0, 0.8, 0.2]]), 8);
        // 1.6 by 0.4, less the part over the hole
        assert!((area(&frame(), &l.faces(&frame())) - (0.64 - 0.4)).abs() < 1e-12);
        assert!(l.is_cut());
        // a turned mark in the hole has no face
        let l = only(decal("quad", 0.0, None, &[[0.0, 0.0, 0.7, 0.2, 0.2]]), 8);
        assert!(l.faces(&frame()).is_empty());
    }

    #[test]
    fn a_convex_outline_cuts_the_faces_and_another_one_does_not() {
        let hex: Vec<P2> = (0..6).map(|i| (TAU * f64::from(i) / 6.0).sin_cos()).map(|(s, c)| (0.1 * c, 0.1 * s)).collect();
        let star: Vec<P2> = (0..5).map(|i| (TAU * f64::from(i) * 0.4).sin_cos()).map(|(s, c)| (0.1 * c, 0.1 * s)).collect();
        let back: Vec<P2> = hex.iter().rev().copied().collect();
        let ell = [(-0.1, -0.1), (0.1, -0.1), (0.1, 0.0), (0.0, 0.0), (0.0, 0.1), (-0.1, 0.1)];
        let marks = [[0.75, 0.0, 0.0, 0.1, 0.1]];
        for loops in [&hex, &back] {
            let l = only(decal("region", 0.0, Some(json!([loops])), &marks), 8);
            assert!(l.is_cut());
            let want = 1.5 * 3f64.sqrt() * 0.01;
            assert!((area(&frame(), &l.faces(&frame())) - want).abs() < 1e-12);
        }
        for loops in [json!([star]), json!([ell]), json!([hex, hex])] {
            let l = only(decal("region", 0.0, Some(loops), &marks), 8);
            assert!(!l.is_cut());
            assert!((area(&frame(), &l.faces(&frame())) - 0.04).abs() < 1e-12);
        }
        let l = only(decal("disc", 0.0, None, &marks), 8);
        let disc = area(&frame(), &l.faces(&frame()));
        assert!((disc / (0.5 * TAU * 0.01) - 1.0).abs() < 2e-3);
        // thousands of discs are pictures, and thousands of rectangles are not
        let many = vec![marks[0]; 200];
        assert!(!only(decal("disc", 0.0, None, &many), 8).is_cut());
        assert!(only(decal("quad", 0.0, None, &vec![marks[0]; 2000]), 8).is_cut());
    }

    #[test]
    fn a_mark_on_the_seam_of_a_wall_is_whole() {
        let n = 24;
        let ring = |z: f64| (0..n).map(move |i| (TAU * f64::from(i) / f64::from(n), z));
        let pos = ring(0.0).chain(ring(1.0)).map(|(a, z)| [a.cos(), a.sin(), z]).collect();
        let n = n as u32;
        let side = |k: u32| [[k, (k + 1) % n, n + (k + 1) % n], [k, n + (k + 1) % n, n + k]];
        let m = Mesh { pos, tris: (0..n).flat_map(side).collect(), ..Default::default() };
        for u in [0.0, 0.1, 3.0, 3.2, 6.2] {
            // a second mark puts the seam of the plane at different places
            let l = only(decal("quad", 1.0, None, &[[u, 0.5, 0.3, 0.4, 0.2], [u + 1.0, 0.5, 0.0, 0.1, 0.1]]), 48);
            let faces = l.faces(&m);
            // a facet is a chord, so a little less than the arc
            assert!((area(&m, &faces) / (0.32 + 0.04) - 1.0).abs() < 0.01, "{u}");
            assert!(faces.iter().flat_map(|f| f.uv).all(|(a, b)| (0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b)));
        }
        // a band wider than the wall covers it one time
        let l = only(decal("quad", 1.0, None, &[[0.0, 0.5, 0.0, 5.0, 0.1]]), 48);
        assert!((area(&m, &l.faces(&m)) / (TAU * 0.2) - 1.0).abs() < 0.01);
    }

    #[test]
    fn a_mark_on_a_mark_stands_higher_and_the_lower_one_is_covered() {
        let low = decal("quad", 0.0, None, &[[0.7, 0.0, 0.0, 0.2, 0.2], [0.7, 0.8, 0.0, 0.1, 0.1]]);
        let high = decal("disc", 0.0, None, &[[0.8, 0.1, 0.0, 0.1, 0.1]]);
        let beside = decal("quad", 0.0, None, &[[0.7, 0.3, 0.0, 0.2, 0.1]]);
        let got = layers(&[
            (vec![low.clone(), high.clone(), beside.clone()], vec![0, 1]),
            (vec![low.clone(), beside], vec![2]),
        ]);
        let levels: Vec<_> = got.iter().map(|l| (l.levels.clone(), l.covered, l.tris.clone())).collect();
        // `beside` touches both of them
        assert_eq!(levels, [
            (vec![1, 1], true, vec![0, 1, 2]),
            (vec![2], false, vec![0, 1]),
            (vec![1], false, vec![0, 1, 2]),
        ]);
        // a second slot can know a mark that lies between two of the first
        let got = layers(&[(vec![low.clone(), high.clone()], vec![0]), (vec![low.clone(), decal("quad", 0.0, None, &[[0.7, 0.0, 0.0, 0.1, 0.1]]), high.clone()], vec![1])]);
        let order: Vec<bool> = got.iter().map(|l| l.decal == high).collect();
        assert_eq!(order, [false, false, true]);
        assert_eq!(got[2].levels, [3]);
    }

    #[test]
    fn the_texels_of_a_stripe_are_about_square() {
        let size = |hw: f64, hh: f64| only(decal("quad", 0.0, None, &[[0.0, 0.0, 0.0, hw, hh]]), 8).size(256);
        assert_eq!(size(0.1, 0.1), (256, 256));
        assert_eq!(size(0.12, 0.1), (256, 256));
        assert_eq!(size(0.1, 0.2), (256, 512));
        assert_eq!(size(0.85, 0.11), (1024, 128));
        assert_eq!(size(0.001, 1.0), (32, 1024));
    }

    #[test]
    fn marks_of_one_shape_share_the_picture_of_one_mark() {
        let red = |_: &Place| ([1.0, 0.0, 0.0], 1.0);
        let ell = json!([[[-0.1, -0.1], [0.1, -0.1], [0.1, 0.0], [0.0, 0.0], [0.0, 0.1], [-0.1, 0.1]]]);
        let l = only(decal("region", 0.0, Some(ell), &[[0.0, 0.0, 0.0, 0.1, 0.1], [0.5, 0.0, 1.0, 0.1, 0.1]]), 8);
        assert_eq!(l.cells, (1, 1));
        let px = l.texels((32, 32), red);
        // the upper right quarter is not covered, and holds the colour all the same
        assert!(px.alpha[31] == 0.0 && (px.alpha[31 * 32] - 1.0).abs() < 1e-12);
        assert!(px.values.iter().all(|v| (v[0] - 1.0).abs() < 1e-12 && v[1] == 0.0));
        // each size has a cell, and the faces read the cell of their mark
        let sizes = [0.1, 0.05, 0.1, 0.08].map(|h| [0.75, 0.0, 0.0, 0.1, h]);
        let l = only(decal("quad", 0.0, None, &sizes), 8);
        assert_eq!((l.cells, &l.cell[..], l.size(256)), ((2, 2), &[0, 1, 0, 2][..], (512, 512)));
        assert!(l.texels((64, 32), red).alpha.iter().all(|a| (*a - 1.0).abs() < 1e-12));
        let l = only(decal("disc", 0.0, None, &[[0.75, 0.0, 0.0, 0.1, 0.1], [-0.75, 0.0, 0.0, 0.05, 0.05]]), 8);
        // the corners of each face on the outline of the small disc have one distance from its cell
        let c = |f: &Face, k: usize| {
            let p = mesh_point(&frame(), f, k);
            ((p[0] + 0.75) / l.raster.hi.0, -p[1] / l.raster.hi.1, f.uv[k])
        };
        let mid = l.raster.layers[0][1].c;
        for f in l.faces(&frame()).iter().filter(|f| c(f, 0).0 < 0.5) {
            for k in 0..3 {
                let (x, y, uv) = c(f, k);
                let want = (mid.0 / l.raster.hi.0 + x, 1.0 - mid.1 / l.raster.hi.1 + y);
                assert!((uv.0 - want.0).abs() < 1e-12 && (uv.1 - want.1).abs() < 1e-12);
            }
        }
    }
}
