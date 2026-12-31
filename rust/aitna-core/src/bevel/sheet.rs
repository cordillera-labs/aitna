//! The offset of a face of the SHAPE for a cut: a curved wall is one sheet (AF-310, AF-312).
//!
//! The mesh holds a cylinder wall as a row of flat facets. The outline that an author sees is
//! the outline of the whole wall, and a cut moves that one inward. So this module joins the
//! facets into a [`Sheet`], lays each facet flat beside the one before it, and moves the outline
//! in that plane. The outline can then go across the line between two facets. The new outline
//! goes back onto the facets, and each facet gets its part of it.
//!
//! No step needs the plane of the whole sheet. An edge of the outline has the frame of the facet
//! beside it, and [`Turn`] carries a point from the frame of one facet into the frame of the next
//! one. That is exact, because two facets that share a line lie flat together. Round a point
//! inside the wall three or more facets meet, and they do not lie flat together. Such a point
//! stays (the tip of a cone). Where the new outline comes so near to it that two ways round it do
//! not agree, or where it takes the point away, [`offset`] gives `None`: a part of a ball.
//!
//! A step of the outline can vanish: beside the corner of a bar, the arc of a hub starts with a
//! short step. When a cut is wider than the step has room for, the step goes away and its two
//! neighbours meet. That is right for a step of a curve only, so a straight edge that vanishes is
//! the limit of the width.
//!
//! `aitna/bpy/sheet.py` holds the twin of this file.

use super::{add, cross, dot, muls, plane_basis, sub, triangulate_face, unit, ANGLE_LIMIT, STRAIGHT};
use crate::mat4::Vec3;
use crate::region::{FaceEdge, Regions};
use std::collections::{BTreeMap, HashMap, HashSet};

type P2 = [f64; 2];
type Edge = (u32, u32);

fn sub2(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross2(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot2(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn along(a: P2, d: P2, t: f64) -> P2 {
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

/// A rigid motion of the plane: it carries the frame of one facet into the frame of another.
#[derive(Clone, Copy, Debug)]
struct Turn {
    c: f64,
    s: f64,
    at: P2,
}

impl Turn {
    const NONE: Turn = Turn { c: 1.0, s: 0.0, at: [0.0, 0.0] };
    fn point(&self, p: P2) -> P2 {
        let d = self.way(p);
        [d[0] + self.at[0], d[1] + self.at[1]]
    }
    fn way(&self, p: P2) -> P2 {
        [self.c * p[0] - self.s * p[1], self.s * p[0] + self.c * p[1]]
    }
    fn then(&self, o: &Turn) -> Turn {
        let at = self.point(o.at);
        Turn { c: self.c * o.c - self.s * o.s, s: self.s * o.c + self.c * o.s, at }
    }
    fn back(&self) -> Turn {
        let r = Turn { c: self.c, s: -self.s, at: [0.0, 0.0] };
        let at = r.way(self.at);
        Turn { at: [-at[0], -at[1]], ..r }
    }
}

/// A facet in its own frame.
struct Facet {
    u: Vec3,
    v: Vec3,
    n: Vec3,
    /// `n · x` of its plane.
    d: f64,
    /// The axis of `n`, and the plane on it: the points of such a facet stay in its plane to the
    /// bit (`corner_points`, "The flat interior").
    axis: Option<(usize, f64)>,
    /// The next edge of its outline after the directed edge.
    next: HashMap<Edge, Edge>,
    /// The edges that it shares with another facet of the sheet, in its own direction.
    inner: Vec<Edge>,
}

impl Facet {
    fn flat(&self, p: Vec3) -> P2 {
        [dot(p, self.u), dot(p, self.v)]
    }
    fn solid(&self, p: P2) -> Vec3 {
        let mut q = add(add(muls(self.u, p[0]), muls(self.v, p[1])), muls(self.n, self.d));
        if let Some((i, x)) = self.axis {
            q[i] = x;
        }
        q
    }
}

/// The faces of the shape: which facets are one sheet.
pub(super) struct Sheets {
    /// The sheet of each region.
    pub of: Vec<u32>,
    facets: Vec<Facet>,
    /// The region that walks each directed edge.
    side: HashMap<Edge, u32>,
    /// The outlines of each sheet.
    pub loops: Vec<Vec<Vec<u32>>>,
    /// The points inside a sheet, such as the tip of a cone. They stay where they are.
    tips: Vec<u32>,
}

/// Join the regions of `r` over each smooth edge that is not cut. `None` when a sheet does not
/// lie flat, or when a cut ends inside one or at an edge that stays sharp.
pub(super) fn join(r: &Regions, edges: &[FaceEdge], cut: &HashMap<Edge, ()>) -> Option<Sheets> {
    let mut of: Vec<u32> = (0..r.regions.len() as u32).collect();
    fn root(of: &mut [u32], mut i: u32) -> u32 {
        while of[i as usize] != i {
            of[i as usize] = of[of[i as usize] as usize];
            i = of[i as usize];
        }
        i
    }
    let mut inner: HashSet<Edge> = HashSet::new();
    for e in edges.iter().filter(|e| e.angle <= ANGLE_LIMIT && !cut.contains_key(&(e.a, e.b))) {
        let (a, b) = (root(&mut of, e.r0), root(&mut of, e.r1));
        of[a.max(b) as usize] = a.min(b);
        inner.insert((e.a, e.b));
    }
    let of: Vec<u32> = (0..of.len() as u32).map(|i| root(&mut of, i)).collect();
    let is_inner = |a: u32, b: u32| inner.contains(&(a.min(b), a.max(b)));

    let (mut side, mut facets) = (HashMap::new(), Vec::new());
    for (i, reg) in r.regions.iter().enumerate() {
        let (u, v) = plane_basis(reg.normal);
        let mut f = Facet { u, v, n: reg.normal, d: 0.0, axis: None, next: HashMap::new(), inner: Vec::new() };
        let p = r.pos[*reg.loops.first()?.first()? as usize];
        f.d = dot(reg.normal, p);
        f.axis = (0..3).find(|&i| reg.normal[i].abs() >= super::AXIS_COS).map(|i| (i, p[i]));
        for lp in &reg.loops {
            let l = lp.len();
            for k in 0..l {
                let e = (lp[k], lp[(k + 1) % l]);
                f.next.insert(e, (e.1, lp[(k + 2) % l]));
                if is_inner(e.0, e.1) {
                    f.inner.push(e);
                }
                if side.insert(e, i as u32).is_some() {
                    return None;
                }
            }
        }
        facets.push(f);
    }
    // the outlines: from an edge of the outline to the next one, round their common point
    let mut loops: Vec<Vec<Vec<u32>>> = vec![Vec::new(); r.regions.len()];
    let mut seen: HashSet<Edge> = HashSet::new();
    let mut starts: Vec<Edge> = side.keys().copied().filter(|e| !is_inner(e.0, e.1)).collect();
    starts.sort_unstable();
    let out = Sheets { of, facets, side, loops: Vec::new(), tips: Vec::new() };
    let mut corner: HashSet<(u32, u32)> = HashSet::new();
    let mut rim: HashSet<u32> = HashSet::new();
    for &e0 in &starts {
        if seen.contains(&e0) {
            continue;
        }
        let sheet = out.of[out.side[&e0] as usize];
        let (mut lp, mut e) = (Vec::new(), e0);
        loop {
            // a sheet that touches itself, or that lies on both sides of a cut
            if !seen.insert(e) || !corner.insert((sheet, e.0)) || out.side.get(&(e.1, e.0)).is_none_or(|&f| out.of[f as usize] == sheet) {
                return None;
            }
            lp.push(e.0);
            rim.insert(e.0);
            e = out.round(e)?.last()?.1;
            if e == e0 {
                break;
            }
        }
        loops[sheet as usize].push(lp);
    }
    let mut tips: Vec<u32> =
        r.regions.iter().flat_map(|g| &g.loops).flatten().copied().filter(|v| !rim.contains(v)).collect();
    tips.sort_unstable();
    tips.dedup();
    // where a cut ends, the old rule holds
    let mut cuts: HashMap<u32, [bool; 2]> = HashMap::new();
    for e in &starts {
        let is_cut = cut.contains_key(&(e.0.min(e.1), e.0.max(e.1)));
        for v in [e.0, e.1] {
            cuts.entry(v).or_default()[is_cut as usize] = true;
        }
    }
    if cuts.values().any(|c| *c == [true, true]) {
        return None;
    }
    Some(Sheets { loops, tips, ..out })
}

impl Sheets {
    /// The facets round the end of the outline edge `e`, from the one beside `e` to the one
    /// beside the next outline edge: each with the edge that leaves the point in it.
    fn round(&self, e: Edge) -> Option<Vec<(u32, Edge)>> {
        let mut out = Vec::new();
        let (mut f, mut e) = (*self.side.get(&e)?, e);
        loop {
            let out_edge = *self.facets[f as usize].next.get(&e)?;
            out.push((f, out_edge));
            let over = (out_edge.1, out_edge.0);
            match self.side.get(&over) {
                Some(&g) if self.of[g as usize] == self.of[f as usize] => (f, e) = (g, over),
                _ => return Some(out),
            }
            if out.len() > 4096 {
                return None;
            }
        }
    }

    /// The motion that carries the frame of `g` into the frame of `f`, over their common edge.
    fn over(&self, r: &Regions, f: u32, g: u32, e: Edge) -> Turn {
        let (f, g) = (&self.facets[f as usize], &self.facets[g as usize]);
        let (a, b) = (r.pos[e.0 as usize], r.pos[e.1 as usize]);
        let (p, q) = (f.flat(a), g.flat(a));
        let (x, y) = (sub2(f.flat(b), p), sub2(g.flat(b), q));
        let l = libm::hypot(x[0], x[1]) * libm::hypot(y[0], y[1]);
        let t = Turn { c: dot2(y, x) / l, s: cross2(y, x) / l, at: [0.0, 0.0] };
        let h = libm::hypot(t.c, t.s);
        let t = Turn { c: t.c / h, s: t.s / h, at: [0.0, 0.0] };
        let w = t.way(q);
        Turn { at: sub2(p, w), ..t }
    }

    /// The normal of the facet beside the outline edge `e`.
    pub fn edge_normal(&self, e: Edge) -> Option<Vec3> {
        self.side.get(&e).map(|&f| self.facets[f as usize].n)
    }
}

/// A point of a new outline.
pub(super) struct Node {
    pub pos: Vec3,
    /// The normal of the wall there: of its facet, or the mean of two on their common line.
    pub n: Vec3,
}

/// The new outlines of all the sheets.
pub(super) struct Offset {
    pub nodes: Vec<Node>,
    /// The new corner of each `(sheet, vertex)`.
    pub at: HashMap<(u32, u32), usize>,
    /// The points where the new outline goes over a line between two facets, for the directed
    /// edge of the old outline, in its direction.
    pub over: HashMap<Edge, Vec<usize>>,
    /// The part of each facet that is left: its triangles, as nodes.
    pub faces: Vec<(u32, Vec<[u32; 3]>)>,
}

pub(super) enum Fit {
    Whole(Offset),
    /// The largest width at which each edge that is no step of a curve is still there, and the
    /// ends of the edge that vanishes.
    Narrow(f64, Vec3, Vec3),
}

/// One edge of an outline: it moves inward by its width.
struct Side {
    e: Edge,
    facet: u32,
    a: P2,
    d: P2,
    w: f64,
    /// The frame of the next side, in the frame of this one.
    next: Turn,
    /// The outline goes on smoothly at its start, and at its end.
    smooth: [bool; 2],
}

/// Where a point lies: in a facet, with the frame of the facet, and on which line of it.
#[derive(Clone, Copy)]
struct Place {
    facet: u32,
    frame: Turn,
    on: Option<Edge>,
}

pub(super) fn offset(r: &Regions, s: &Sheets, cut: &HashMap<Edge, ()>, w: f64, size: f64) -> Option<Fit> {
    let eps = 1e-7 * size;
    let mut out = Offset { nodes: Vec::new(), at: HashMap::new(), over: HashMap::new(), faces: Vec::new() };
    let mut lim = (f64::INFINITY, [0.0; 3], [0.0; 3]);
    // the pieces of the outlines in each facet, and the nodes on each line between two facets
    let mut pieces: HashMap<u32, Vec<(usize, usize)>> = HashMap::new();
    let mut lines: BTreeMap<Edge, Vec<usize>> = BTreeMap::new();
    let mut corner_nodes: Vec<(u32, usize)> = Vec::new(); // the old points that stay
    for (sheet, loops) in s.loops.iter().enumerate() {
        for lp in loops {
            let l = lp.len();
            let mut sides: Vec<Side> = Vec::with_capacity(l);
            for k in 0..l {
                let e = (lp[k], lp[(k + 1) % l]);
                let facet = s.side[&e];
                let f = &s.facets[facet as usize];
                let (a, b) = (f.flat(r.pos[e.0 as usize]), f.flat(r.pos[e.1 as usize]));
                let v = sub2(b, a);
                let len = libm::hypot(v[0], v[1]);
                if len < 1e-12 * size {
                    return None;
                }
                let fan = s.round(e)?;
                let mut next = Turn::NONE;
                for p in fan.windows(2) {
                    next = next.then(&s.over(r, p[0].0, p[1].0, p[0].1));
                }
                let is_cut = cut.contains_key(&(e.0.min(e.1), e.0.max(e.1)));
                let d = [v[0] / len, v[1] / len];
                sides.push(Side { e, facet, a, d, w: if is_cut { w } else { 0.0 }, next, smooth: [false; 2] });
            }
            for k in 0..l {
                let j = (k + 1) % l;
                let turn = dot2(sides[k].d, sides[k].next.way(sides[j].d));
                if turn > libm::cos(ANGLE_LIMIT) {
                    sides[k].smooth[1] = true;
                    sides[j].smooth[0] = true;
                }
            }
            // the frame of side `j` in the frame of side `i`, on the way forward
            let ahead = |i: usize, j: usize| {
                let (mut t, mut k) = (Turn::NONE, i);
                loop {
                    t = t.then(&sides[k].next);
                    k = (k + 1) % l;
                    if k == j {
                        return t;
                    }
                }
            };
            // where the moved sides `i` and `j` meet, in the frame of `i`
            let meet = |i: usize, j: usize, part: f64| -> Option<P2> {
                let t = ahead(i, j);
                let (p, q) = (&sides[i], &sides[j]);
                let (d, e) = (p.d, t.way(q.d));
                let (a, b) = (along(p.a, [-d[1], d[0]], p.w * part), along(t.point(q.a), [-e[1], e[0]], q.w * part));
                let sin = cross2(d, e);
                if sin.abs() < STRAIGHT {
                    if dot2(d, e) < 0.0 {
                        return None;
                    }
                    return Some(along(a, d, dot2(sub2(b, a), d)));
                }
                Some(along(a, d, cross2(sub2(b, a), e) / sin))
            };
            let mut live: Vec<usize> = (0..l).collect();
            loop {
                let m = live.len();
                // the side that vanishes first, and the part of the width where it does
                let mut first: Option<(f64, usize)> = None;
                for x in 0..m {
                    let (h, i, j) = (live[(x + m - 1) % m], live[x], live[(x + 1) % m]);
                    let long = |part: f64| -> Option<f64> {
                        let from = ahead(h, i).back().point(meet(h, i, part)?);
                        Some(dot2(sub2(meet(i, j, part)?, from), sides[i].d))
                    };
                    let (half, whole) = (long(0.5)?, long(1.0)?);
                    if whole > eps {
                        continue;
                    }
                    let part = if whole < half { 1.0 - whole / (whole - half) * 0.5 } else { 0.0 };
                    if first.is_none_or(|(p, _)| part < p - 1e-9) {
                        first = Some((part, x));
                    }
                }
                let Some((part, x)) = first else { break };
                if sides[live[x]].smooth == [false; 2] || m <= 3 {
                    let e = sides[live[x]].e;
                    if w * part < lim.0 {
                        lim = (w * part, r.pos[e.0 as usize], r.pos[e.1 as usize]);
                    }
                    break;
                }
                live.remove(x);
            }
            if lim.0 < w {
                continue;
            }
            let m = live.len();
            // the new corner between two live sides, for each old point between them
            let mut corner: Vec<usize> = Vec::with_capacity(m); // at the END of live[x]
            for x in 0..m {
                let (i, j) = (live[x], live[(x + 1) % m]);
                let id = out.nodes.len();
                let mut k = i;
                loop {
                    out.at.insert((sheet as u32, sides[k].e.1), id);
                    k = (k + 1) % l;
                    if k == j {
                        break;
                    }
                }
                corner.push(id);
                out.nodes.push(Node { pos: [f64::NAN; 3], n: [0.0; 3] });
                if sides[i].w == 0.0 && sides[j].w == 0.0 {
                    let v = sides[i].e.1;
                    let mut n = [0.0; 3];
                    for (f, _) in s.round(sides[i].e)? {
                        n = add(n, s.facets[f as usize].n);
                    }
                    out.nodes[id] = Node { pos: r.pos[v as usize], n: unit(n) };
                    corner_nodes.push((v, id));
                }
            }
            for x in 0..m {
                let (h, i, j) = (live[(x + m - 1) % m], live[x], live[(x + 1) % m]);
                let (from, to) = (corner[(x + m - 1) % m], corner[x]);
                let side = &sides[i];
                let start = ahead(h, i).back().point(meet(h, i, 1.0)?);
                let end = meet(i, j, 1.0)?;
                let mut here = if side.w == 0.0 {
                    Place { facet: side.facet, frame: Turn::NONE, on: None }
                } else {
                    // from the old point to the new one, and then along the side
                    s.reach(r, sides[(i + l - 1) % l].e, side.a, start, eps)?
                };
                if out.nodes[from].pos[0].is_nan() {
                    let f = &s.facets[here.facet as usize];
                    let p = f.solid(here.frame.back().point(start));
                    let n = here.on.map_or(f.n, |e| {
                        let g = s.side[&(e.1, e.0)];
                        unit(add(f.n, s.facets[g as usize].n))
                    });
                    out.nodes[from] = Node { pos: p, n };
                    if let Some(e) = here.on {
                        lines.entry((e.0.min(e.1), e.0.max(e.1))).or_default().push(from);
                    }
                }
                let way = sub2(end, start);
                let long = libm::hypot(way[0], way[1]);
                let d = [way[0] / long, way[1] / long];
                // a start on a line belongs to the facet that the side goes into
                if let Some(e) = here.on {
                    let g = s.side[&(e.1, e.0)];
                    let f = &s.facets[here.facet as usize];
                    let run = sub2(f.flat(r.pos[e.1 as usize]), f.flat(r.pos[e.0 as usize]));
                    let run = here.frame.way(run);
                    let into = cross2(run, d) / libm::hypot(run[0], run[1]);
                    // along the line itself, the sheet is on the left
                    if into < -1e-9 || into.abs() <= 1e-9 && dot2(run, d) < 0.0 {
                        here.frame = here.frame.then(&s.over(r, here.facet, g, e));
                        here.facet = g;
                    }
                }
                let (mut at, mut done, mut came) = (from, 0.0, here.on.map(|e| (e.0.min(e.1), e.0.max(e.1))));
                let mut over = Vec::new();
                loop {
                    let hit = s.leave(r, &here, start, d, done, came, eps);
                    match hit.filter(|(t, _)| *t < long - eps) {
                        None => {
                            pieces.entry(here.facet).or_default().push((at, to));
                            break;
                        }
                        Some((t, e)) => {
                            let g = *s.side.get(&(e.1, e.0))?;
                            if s.of[g as usize] != sheet as u32 {
                                return None; // through the old outline: the cut is too wide
                            }
                            let f = &s.facets[here.facet as usize];
                            let pos = f.solid(here.frame.back().point(along(start, d, t)));
                            let n = unit(add(f.n, s.facets[g as usize].n));
                            let id = out.nodes.len();
                            out.nodes.push(Node { pos, n });
                            pieces.entry(here.facet).or_default().push((at, id));
                            let key = (e.0.min(e.1), e.0.max(e.1));
                            lines.entry(key).or_default().push(id);
                            over.push(id);
                            here.frame = here.frame.then(&s.over(r, here.facet, g, e));
                            here.facet = g;
                            (at, done, came) = (id, t, Some(key));
                            if over.len() > 4096 {
                                return None;
                            }
                        }
                    }
                }
                if !over.is_empty() {
                    out.over.insert(side.e, over);
                }
            }
        }
    }
    if lim.0 < w {
        return Some(Fit::Narrow(lim.0, lim.1, lim.2));
    }
    for &v in &s.tips {
        corner_nodes.push((v, out.nodes.len()));
        out.nodes.push(Node { pos: r.pos[v as usize], n: [0.0; 3] });
    }
    // the lines between the facets, from outline to outline
    for (v, id) in corner_nodes {
        for f in s.side.iter().filter(|(e, _)| e.0 == v).map(|(e, _)| *e) {
            if s.side.get(&(f.1, f.0)).is_some_and(|g| s.of[*g as usize] == s.of[s.side[&f] as usize]) {
                let line = lines.entry((f.0.min(f.1), f.0.max(f.1))).or_default();
                if !line.contains(&id) {
                    line.push(id);
                }
            }
        }
    }
    let mut runs: HashMap<u32, Vec<(usize, usize)>> = HashMap::new();
    for (e, mut ids) in lines {
        let a = r.pos[e.0 as usize];
        let d = sub(r.pos[e.1 as usize], a);
        ids.sort_by(|x, y| dot(sub(out.nodes[*x].pos, a), d).total_cmp(&dot(sub(out.nodes[*y].pos, a), d)));
        if ids.len() % 2 == 1 {
            return None;
        }
        for p in ids.chunks(2) {
            runs.entry(s.side[&e]).or_default().push((p[0], p[1]));
            runs.entry(s.side[&(e.1, e.0)]).or_default().push((p[1], p[0]));
        }
    }
    let pos: Vec<Vec3> = out.nodes.iter().map(|n| n.pos).collect();
    if pos.iter().flatten().any(|x| !x.is_finite()) {
        return None;
    }
    let mut left: Vec<u32> = pieces.keys().chain(runs.keys()).copied().collect();
    left.sort_unstable();
    left.dedup();
    for f in left {
        let mut next: BTreeMap<usize, usize> = BTreeMap::new();
        for &(a, b) in pieces.get(&f).into_iter().chain(runs.get(&f)).flatten() {
            if next.insert(a, b).is_some() {
                return None;
            }
        }
        let mut loops: Vec<Vec<u32>> = Vec::new();
        while let Some((&a0, _)) = next.iter().next() {
            let (mut lp, mut a) = (Vec::new(), a0);
            while let Some(b) = next.remove(&a) {
                lp.push(a as u32);
                a = b;
            }
            if a != a0 {
                return None;
            }
            loops.push(lp);
        }
        let n = s.facets[f as usize].n;
        let bounds: Vec<Vec<Vec3>> =
            loops.iter().map(|lp| lp.iter().map(|&i| pos[i as usize]).collect()).collect();
        let area: f64 = bounds
            .iter()
            .map(|lp| (0..lp.len()).map(|k| dot(n, cross(lp[k], lp[(k + 1) % lp.len()]))).sum::<f64>())
            .sum();
        if area <= 0.0 || !super::boundary_is_simple(&bounds, n) {
            return None;
        }
        out.faces.push((f, triangulate_face(&pos, &loops, n)?));
    }
    Some(Fit::Whole(out))
}

impl Sheets {
    /// The place of `to`, on a straight way from the old point at the end of the outline edge
    /// `before`. `at` and `to` are in the frame of the edge AFTER that point.
    fn reach(&self, r: &Regions, before: Edge, at: P2, to: P2, eps: f64) -> Option<Place> {
        // from the facet beside the edge after the point, back to the one beside `before`
        let fan = self.round(before)?;
        let way = sub2(to, at);
        let long = libm::hypot(way[0], way[1]);
        let d = [way[0] / long, way[1] / long];
        let mut frame = Turn::NONE;
        let mut best: Option<(f64, Place)> = None;
        for k in (0..fan.len()).rev() {
            let (f, out) = fan[k];
            let g = &self.facets[f as usize];
            let v = r.pos[before.1 as usize];
            // the facet lies to the left of the edge that leaves the point, and to the right of
            // the way back along the edge that comes in
            let come = if k == 0 { before.0 } else { fan[k - 1].1 .1 };
            let ray = |q: u32| {
                let x = frame.way(sub2(g.flat(r.pos[q as usize]), g.flat(v)));
                let h = libm::hypot(x[0], x[1]);
                [x[0] / h, x[1] / h]
            };
            let (x, y) = (ray(out.1), ray(come));
            let (p, q) = (cross2(x, d), cross2(d, y));
            let inside = if cross2(x, y) >= 0.0 && dot2(x, y) > -1.0 + 1e-12 { p.min(q) } else { p.max(q) };
            if best.is_none_or(|b| inside > b.0 + 1e-9) {
                best = Some((inside, Place { facet: f, frame, on: None }));
            }
            if k > 0 {
                let (h, e) = fan[k - 1];
                frame = frame.then(&self.over(r, f, h, e));
            }
        }
        let (inside, mut here) = best?;
        if inside < -1e-6 {
            return None;
        }
        let (mut done, mut came) = (0.0, None);
        while let Some((t, e)) = self.leave(r, &here, at, d, done, came, eps).filter(|(t, _)| *t < long - eps) {
            let g = *self.side.get(&(e.1, e.0))?;
            if self.of[g as usize] != self.of[here.facet as usize] {
                return None;
            }
            here.frame = here.frame.then(&self.over(r, here.facet, g, e));
            here.facet = g;
            (done, came) = (t, Some((e.0.min(e.1), e.0.max(e.1))));
        }
        let f = &self.facets[here.facet as usize];
        let p = here.frame.back().point(to);
        for &e in &f.inner {
            let (a, b) = (f.flat(r.pos[e.0 as usize]), f.flat(r.pos[e.1 as usize]));
            let v = sub2(b, a);
            let l = libm::hypot(v[0], v[1]);
            let t = dot2(sub2(p, a), v) / l;
            if (cross2(v, sub2(p, a)) / l).abs() < eps && t > -eps && t < l + eps {
                here.on = Some(e);
            }
        }
        Some(here)
    }

    /// Where the way from `start` along `d` leaves the facet of `here`, past `done`: the length
    /// and the edge, in the direction of the facet. `came` is the edge that it came in over.
    #[allow(clippy::too_many_arguments)]
    fn leave(&self, r: &Regions, here: &Place, start: P2, d: P2, done: f64, came: Option<Edge>, eps: f64) -> Option<(f64, Edge)> {
        let f = &self.facets[here.facet as usize];
        let mut best: Option<(f64, Edge)> = None;
        let mut edges: Vec<Edge> = f.next.keys().copied().collect();
        edges.sort_unstable();
        for e in edges {
            if came == Some((e.0.min(e.1), e.0.max(e.1))) {
                continue;
            }
            let a = here.frame.point(f.flat(r.pos[e.0 as usize]));
            let b = here.frame.point(f.flat(r.pos[e.1 as usize]));
            let v = sub2(b, a);
            let sin = cross2(d, v);
            let l = libm::hypot(v[0], v[1]);
            // out of the facet, which is on the left of its edges
            if sin <= 1e-9 * l {
                continue;
            }
            let t = cross2(sub2(a, start), v) / sin;
            let u = cross2(sub2(a, start), d) / sin;
            if t > done + eps && u > -eps / l && u < 1.0 + eps / l && best.is_none_or(|b| t < b.0) {
                best = Some((t, e));
            }
        }
        best
    }
}
