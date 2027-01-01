//! The corners where the ball that fills an inside edge runs over the rim of its floor (AF-482).
//!
//! `round(r)` fills the inside edges with a ball and then rounds the outside edges with the same
//! ball (DECISIONS). Where a low top ends in the crease between two walls, the ball that fills comes
//! to the end of that top. It pivots over the rim and still touches the wall, until it lies in the
//! crease. The ball that rounds the rim lies inside the solid: it touches the side below the rim, and
//! the first ball from outside. So for each place of the first ball the surface is two arcs, one round
//! each ball, and no search is in the surface itself.
//!
//! `aitna/bpy/sheet.py` holds the twin.

use super::{cross2, dot2, key, sub2, Edge, Regions, Sheets, Turn, Vec3, ANGLE_LIMIT, P2};
use crate::bevel::{add, cross, dot, muls, norm, sub, unit};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// One step of an outline: both its ends, and the facet beyond it.
#[derive(Clone, Copy)]
struct Step {
    a: Vec3,
    b: Vec3,
    f: u32,
}

/// The corner of an outline: the point before it, the point, and the one after it.
type Corner = [u32; 3];

/// A corner with a ball: its vertex, the crease, the other inside edge, if it is a foot that keeps the width of
/// the crease, and its outline corners.
type Found = (u32, u32, Option<u32>, bool, Vec<Corner>);

/// Where a ball touches a wall: the point, the normal there and the facet.
#[derive(Clone, Copy)]
pub(in crate::bevel) struct Touch {
    pub at: Vec3,
    pub n: Vec3,
    pub f: u32,
    /// How far the point lies out of the facet, over its lines to the next ones.
    off: f64,
    /// The point lies on the line between two facets.
    line: bool,
}

/// One place of the two balls.
#[derive(Clone, Copy)]
pub(in crate::bevel) struct Row {
    /// On the wall, and on the side.
    pub hands: [Touch; 2],
    /// The ball that fills, and the one that rounds.
    pub c: Vec3,
    pub m: Vec3,
    /// The point where they touch.
    pub mid: Vec3,
}

/// Where a ball lies in the crease between two walls, in the plane of the flat face at its end.
struct Bed {
    v: u32,
    n: Vec3,
    /// The way along each wall, away from the crease.
    walls: [Vec<Step>; 2],
}

struct Lie {
    centre: Vec3,
    /// On each wall: the step that the ball touches, the point there, and the way to it.
    steps: [usize; 2],
    points: [Vec3; 2],
    ways: [f64; 2],
}

/// An inside edge, an outside edge and a crease meet in one point.
pub(in crate::bevel) struct Pivot {
    pub v: u32,
    pub wall: Corner,
    pub floor: Corner,
    pub side: Corner,
    /// The other ends of the inside edge, of the rim and of the crease.
    pub up: u32,
    pub rim: u32,
    pub crease: u32,
    n: Vec3,
    lines: Vec<Step>,
    edges: Vec<Step>,
    bed: Bed,
}

/// A crease ends at a flat base with two outside edges. The ball that fills goes on along the
/// crease, and the ball that rounds goes round it, from the one wall to the other.
pub(in crate::bevel) struct Foot {
    pub v: u32,
    pub base: Corner,
    pub crease: u32,
    /// The corners on the two walls, beside the first and the second edge of the base.
    walls: [Corner; 2],
    pub n: Vec3,
    /// Where the ball lies. `None`: the walls are flat with these normals, and the crease has a cut of
    /// its own, as wide as the others.
    bed: Result<Bed, [Vec3; 2]>,
}

/// An outside edge stands upright on a flat face, as the edge of a tower on a plate. The ball `c` of
/// the fill goes round the edge, so the fill is a part of a torus there. The ball `m` of the round
/// comes down between the two fills until its centre is on the edge, and there it touches the whole
/// torus.
pub(in crate::bevel) struct Tower {
    pub base: Corner,
    /// The other end of the upright edge.
    pub edge: u32,
    at: Vec3,
    n: Vec3,
    /// The normals of the walls beside the first and the second edge of the base.
    walls: [Vec3; 2],
}

/// The points of a tower for one step of the fill, from the one wall to the other, and the normals.
type Level = Vec<(Vec3, Vec3)>;

impl Tower {
    /// For each step of the fill from the walls down to the base: its [`Level`].
    fn levels(&self, w: f64, segs: usize) -> Vec<Level> {
        let (slerp, [f, g], n, v) = (super::super::slerp, self.walls, self.n, self.at);
        let half = 0.5 * libm::acos(dot(f, g).clamp(-1.0, 1.0));
        let r = w / libm::tan(half); // of the round: its strip is `w` wide
        let part = |x: usize| x as f64 / segs as f64;
        let level = |k: usize| {
            let down = FRAC_PI_2 * part(k);
            let (sin, cos) = (libm::sin(down), libm::cos(down));
            let deep = (w + r) * cos - w; // of `m` under both walls
            if deep > 0.0 {
                let flat = muls(add(f, g), -0.5 * deep / libm::cos(half).powi(2));
                let m = add(add(v, flat), muls(n, w - (w + r) * sin));
                let way = [f, g].map(|x| add(muls(x, cos), muls(n, sin)));
                let point = |x: usize| {
                    let out = slerp(way[0], way[1], part(x));
                    (add(m, muls(out, r)), out)
                };
                return (0..=segs).map(point).collect();
            }
            let point = |x: usize| {
                let out = slerp(f, g, part(x));
                let p = add(add(v, muls(out, w - w * cos)), muls(n, w - w * sin));
                (p, add(muls(out, cos), muls(n, sin)))
            };
            (0..=segs).map(point).collect()
        };
        (0..=segs).map(level).collect()
    }
}

/// All of them in one solid.
#[derive(Default)]
pub(in crate::bevel) struct Corners {
    pub pivots: BTreeMap<u32, Pivot>,
    pub feet: BTreeMap<u32, Foot>,
    pub towers: BTreeMap<u32, Tower>,
    /// The edges of the creases.
    pub soft: HashSet<Edge>,
    /// Each facet of a curve is a face of its own, so a ball cannot go over a curved wall.
    pub by_facet: bool,
    /// The facets of curved walls.
    pub curved: HashSet<u32>,
    /// The outline edge before each one.
    pub before: HashMap<Edge, Edge>,
}

/// The places at one width.
#[derive(Default)]
pub(in crate::bevel) struct Rows {
    pub pivots: BTreeMap<u32, Vec<Row>>,
    /// For each step round the ball of a foot: the point on the base, the ball that rounds and the
    /// point on the fill.
    pub feet: BTreeMap<u32, Vec<[Vec3; 3]>>,
    pub towers: BTreeMap<u32, Vec<Level>>,
    /// The width of each edge of a crease, on the wall that walks it.
    pub width: HashMap<Edge, f64>,
}

fn has(c: &Corner, q: u32) -> bool {
    c[0] == q || c[2] == q
}

/// The angles `u` with `a cos u + b sin u = c`.
fn angles(a: f64, b: f64, c: f64) -> impl Iterator<Item = f64> {
    let h = libm::hypot(a, b);
    let found = h >= 1e-12 && c.abs() <= h * (1.0 + 1e-9);
    let (mid, half) = (libm::atan2(b, a), libm::acos((c / h.max(1e-300)).clamp(-1.0, 1.0)));
    [mid - half, mid + half].into_iter().filter(move |_| found).map(|x| (x + PI).rem_euclid(TAU) - PI)
}

fn lerp(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    add(muls(a, 1.0 - t), muls(b, t))
}

/// The point on the three planes `n · x = d`.
fn on_planes(p: [(Vec3, f64); 3]) -> Option<Vec3> {
    let [(a, x), (b, y), (c, z)] = p;
    let det = dot(a, cross(b, c));
    (det.abs() > 1e-12).then(|| muls(add(add(muls(cross(b, c), x), muls(cross(c, a), y)), muls(cross(a, b), z)), 1.0 / det))
}

impl Corners {
    /// No ball runs over a corner.
    pub fn is_empty(&self) -> bool {
        self.pivots.is_empty() && self.feet.is_empty() && self.towers.is_empty()
    }

    /// The new faces of the corner `v` come from the places of its balls.
    pub fn has(&self, v: u32) -> bool {
        self.pivots.contains_key(&v) || self.feet.contains_key(&v) || self.towers.contains_key(&v)
    }
}

impl Sheets {
    /// How far `p` lies out of the facet `f`, over its lines to the next facets.
    fn outside(&self, r: &Regions, f: u32, p: Vec3) -> f64 {
        let g = &self.facets[f as usize];
        let q = g.flat(p);
        let off = |e: &Edge| {
            let (a, b) = (g.flat(r.pos[e.0 as usize]), g.flat(r.pos[e.1 as usize]));
            let d = sub2(b, a);
            -cross2(d, sub2(q, a)) / libm::hypot(d[0], d[1])
        };
        g.inner.iter().map(off).fold(0.0, f64::max)
    }

    /// The point of the lines of the facet `f` that is nearest to `x`: a ball in the wedge past the
    /// end of a facet touches the wall there.
    fn to_line(&self, r: &Regions, f: u32, x: Vec3) -> Option<Touch> {
        let g = &self.facets[f as usize];
        let e = *g.inner.iter().min_by(|a, b| super::nearest(r, **a, x).1.total_cmp(&super::nearest(r, **b, x).1))?;
        let n = unit(add(g.n, self.facets[self.side[&(e.1, e.0)] as usize].n));
        Some(Touch { at: super::nearest(r, e, x).0, n, f, off: 0.0, line: true })
    }

    /// The normal of the curved wall at the point `p` of the facet `f`: that of the facet in its
    /// middle, and at a line to the next facet the mean of both.
    fn soft_normal(&self, r: &Regions, f: u32, p: Vec3) -> Vec3 {
        let g = &self.facets[f as usize];
        let mut n = g.n;
        for e in &g.inner {
            let (a, b) = (r.pos[e.0 as usize], r.pos[e.1 as usize]);
            let across = cross(g.n, unit(sub(b, a))); // from the line into the facet
            let wide = g.next.keys().map(|q| dot(sub(r.pos[q.0 as usize], a), across)).fold(0.0, f64::max);
            let off = dot(sub(p, a), across).max(0.0);
            if off < 0.5 * wide {
                let other = self.facets[self.side[&(e.1, e.0)] as usize].n;
                n = add(n, muls(sub(other, g.n), 0.5 - off / wide));
            }
        }
        unit(n)
    }

    /// The steps of the outline of a flat face from its `corner` outward, over the edge to `q`.
    fn steps(&self, r: &Regions, soft: &HashSet<Edge>, corner: Corner, q: u32) -> Option<Vec<Step>> {
        let (lp, k) = self.loops.iter().flatten().find_map(|lp| {
            let l = lp.len();
            (0..l).find(|&k| [lp[(k + l - 1) % l], lp[k], lp[(k + 1) % l]] == corner).map(|k| (lp, k))
        })?;
        let l = lp.len();
        let on = corner[2] == q;
        let (mut out, mut first): (Vec<Step>, Option<Vec3>) = (Vec::new(), None);
        for i in 0..l {
            let at = |i: usize| lp[if on { k + i } else { k + 2 * l - i } % l];
            let (a, b) = (at(i), at(i + 1));
            let f = *self.side.get(&if on { (b, a) } else { (a, b) })?;
            let n = self.facets[f as usize].n;
            if first.is_some_and(|m| dot(n, m) < libm::cos(ANGLE_LIMIT)) {
                break;
            }
            out.push(Step { a: r.pos[a as usize], b: r.pos[b as usize], f });
            first = Some(n);
            if soft.iter().any(|e| e.0 == b || e.1 == b) {
                break; // the next crease
            }
        }
        Some(out)
    }

    /// The way along the wall beside the edge `e` of a crease, away from it, in the plane of the face
    /// with the normal `n`.
    fn section(&self, r: &Regions, v: u32, e: Edge, n: Vec3, size: f64) -> Vec<Step> {
        let mut f = self.side[&e];
        let (mut at, mut out, mut came): (Vec3, Vec<Step>, Option<Edge>) = (r.pos[v as usize], Vec::new(), None);
        let mut into = cross(self.facets[f as usize].n, sub(r.pos[e.1 as usize], r.pos[e.0 as usize]));
        for _ in 0..64 {
            let g = &self.facets[f as usize];
            let d = unit(cross(n, g.n));
            into = if dot(d, into) > 0.0 { d } else { muls(d, -1.0) };
            let here = super::Place { facet: f, frame: Turn::NONE, on: None };
            let way: P2 = [dot(into, g.u), dot(into, g.v)];
            let Some((t, q)) = self.leave(r, &here, g.flat(at), way, 0.0, came, 1e-7 * size) else {
                // a sliver can end in the corner: the next facet is on
                let on = g.inner.iter().find(|q| (q.0 == v || q.1 == v) && Some(key(**q)) != came);
                let Some(on) = on.filter(|_| out.is_empty()) else { break };
                (came, f) = (Some(key(*on)), self.side[&(on.1, on.0)]);
                continue;
            };
            let to = add(at, muls(into, t));
            out.push(Step { a: at, b: to, f });
            if !self.inner.contains(&key(q)) {
                break;
            }
            (at, came, f) = (to, Some(key(q)), self.side[&(q.1, q.0)]);
        }
        out
    }

    /// The angle between the two faces at an edge: under zero for an inside edge.
    fn turn(&self, r: &Regions, a: u32, b: u32) -> f64 {
        let (f, g) = (self.facets[self.side[&(a, b)] as usize].n, self.facets[self.side[&(b, a)] as usize].n);
        let angle = libm::acos(dot(f, g).clamp(-1.0, 1.0));
        if dot(cross(f, g), sub(r.pos[b as usize], r.pos[a as usize])) < 0.0 { -angle } else { angle }
    }

    /// The corners of the creases `soft`, and all those like them in the solid. The faces beside each
    /// other cut edge there must stand at a right angle, because each wall takes the width of the
    /// cut. With `plain`, the plain cut has its whole width, so each crease with a cut of its own
    /// keeps that. A `round` has the two corners of flat faces too. `None` where a crease ends in
    /// another way.
    pub(in crate::bevel) fn corners(&self, r: &Regions, cut: &HashMap<Edge, ()>, soft: &[Edge], [plain, round]: [bool; 2], size: f64) -> Option<Corners> {
        let mut out = Corners { soft: soft.iter().copied().collect(), by_facet: self.corners.by_facet, curved: HashSet::new(), ..Corners::default() };
        let mut at: BTreeMap<u32, Vec<Corner>> = BTreeMap::new();
        for lp in self.loops.iter().flatten() {
            let l = lp.len();
            for k in 0..l {
                let c = [lp[(k + l - 1) % l], lp[k], lp[(k + 1) % l]];
                at.entry(c[1]).or_default().push(c);
                out.before.insert((c[1], c[2]), (c[0], c[1]));
            }
        }
        let mut made: Vec<Found> = Vec::new();
        let mut late = Vec::new();
        for (&v, corners) in &at {
            let ends: BTreeSet<u32> = corners.iter().flat_map(|c| [c[0], c[2]]).collect();
            let mine = ends.iter().any(|q| out.soft.contains(&key((*q, v))));
            if mine && ends.len() == 2 {
                continue; // a step inside a crease
            }
            if ends.len() != 3 || corners.len() != 3 || ends.iter().any(|q| !cut.contains_key(&key((*q, v)))) {
                if mine {
                    return None;
                }
                continue;
            }
            // the crease is the flattest inside edge
            let turn = |q: &u32| self.turn(r, *q, v);
            let (mut inner, rims): (Vec<u32>, Vec<u32>) = ends.iter().partition(|q| turn(q) < 0.0);
            inner.sort_by(|a, b| turn(a).abs().total_cmp(&turn(b).abs()));
            if inner.is_empty() || inner.len() > 2 {
                continue;
            }
            let (crease, up) = (inner[0], inner.get(1).copied());
            let right = |q: &u32| (turn(q).abs() - FRAC_PI_2).abs() <= 1e-4;
            let floor = corners.iter().find(|c| !has(c, crease))?;
            let n = self.facets[self.side[&(floor[0], v)] as usize].n;
            let edge = whole_edge(cut, crease, v);
            let level = |e: &Edge| {
                let d = unit(sub(r.pos[e.1 as usize], r.pos[e.0 as usize]));
                dot(d, n).abs() > 1.0 - 1e-6
            };
            let flat = round && !corners.iter().any(|c| self.corners.curved.contains(&self.side[&(c[0], v)]));
            if let (true, Some(up), [rim]) = (flat && !mine && right(&crease), up.filter(right), &rims[..]) {
                let base = corners.iter().copied().find(|c| !has(c, *rim))?;
                let normal = |c: &Corner| self.facets[self.side[&(c[0], v)] as usize].n;
                let wall = |q: u32| corners.iter().find(|c| **c != base && has(c, q)).map(normal);
                debug_assert!(has(&base, up) && has(&base, crease));
                let walls = [wall(base[0])?, wall(base[2])?];
                out.towers.insert(v, Tower { base, edge: *rim, at: r.pos[v as usize], n: normal(&base), walls });
                continue;
            }
            // a foot with a ball that keeps the width of the crease
            let foot = flat && up.is_none() && !mine;
            let old = !foot && (right(&crease) || out.by_facet || plain && !mine);
            if !up.iter().chain(&rims).all(right) || old || !edge.iter().all(level) {
                if mine {
                    return None;
                }
                continue; // the old rule holds there
            }
            let row = (v, crease, up, foot, corners.clone());
            if up.is_none() && !foot && !mine {
                late.push((edge, row)); // only with a pivot on the same crease, which makes it narrow
                continue;
            }
            if !foot {
                out.soft.extend(edge);
            }
            made.push(row);
        }
        made.extend(late.into_iter().filter(|(edge, _)| edge.iter().any(|e| out.soft.contains(e))).map(|l| l.1));
        for (v, crease, up, foot, corners) in made {
            let without = |q: u32| corners.iter().copied().find(|c| !has(c, q));
            let floor = without(crease)?;
            let n = self.facets[self.side[&(floor[0], v)] as usize].n;
            let bed = |walls: [Corner; 2]| Bed {
                v,
                n,
                walls: walls.map(|c| self.section(r, v, if c[0] == crease { (crease, v) } else { (v, crease) }, n, size)),
            };
            if let Some(up) = up {
                let rim = if floor[0] == up { floor[2] } else { floor[0] };
                let (wall, side) = (without(rim)?, without(up)?);
                let (lines, edges) = (self.steps(r, &out.soft, floor, up)?, self.steps(r, &out.soft, floor, rim)?);
                out.pivots.insert(v, Pivot { v, wall, floor, side, up, rim, crease, n, lines, edges, bed: bed([wall, side]) });
            } else {
                let beside = |q: u32| corners.iter().copied().find(|c| *c != floor && has(c, q));
                let walls = [beside(floor[0])?, beside(floor[2])?];
                let normals = walls.map(|c| self.facets[self.side[&(c[0], v)] as usize].n);
                let bed = if foot { Err(normals) } else { Ok(bed(walls)) };
                out.feet.insert(v, Foot { v, base: floor, crease, walls, n, bed });
            }
        }
        Some(out)
    }

    /// The width of each edge of the crease that starts at `v` with the edge to `q`, on both walls.
    fn widths(&self, all: &Corners, v: u32, q: u32, walls: [Corner; 2], ways: [f64; 2], out: &mut HashMap<Edge, f64>) -> Option<()> {
        for (c, way) in walls.into_iter().zip(ways) {
            let ahead = c[2] == q;
            let mut e = if ahead { (v, q) } else { (q, v) };
            while all.soft.contains(&key(e)) {
                out.insert(e, way);
                e = if ahead { self.round(e)?.last()?.1 } else { *all.before.get(&e)? };
            }
        }
        Some(())
    }

    /// The places of the balls at each corner for the width `w`, with arcs of `segs` steps.
    pub(super) fn rows(&self, r: &Regions, all: &Corners, w: f64, segs: usize, size: f64) -> Option<Rows> {
        let mut out = Rows::default();
        for (&v, p) in &all.pivots {
            let lie = p.bed.lie(self, r, w, size)?;
            out.pivots.insert(v, p.places(self, r, &lie, w, segs, size)?);
            self.widths(all, v, p.crease, [p.wall, p.side], lie.ways, &mut out.width)?;
        }
        out.towers = all.towers.iter().map(|(v, p)| (*v, p.levels(w, segs))).collect();
        for (&v, p) in &all.feet {
            let (centre, ball, [f, g]) = match &p.bed {
                Ok(bed) => {
                    let lie = bed.lie(self, r, w, size)?;
                    self.widths(all, v, p.crease, p.walls, lie.ways, &mut out.width)?;
                    (lie.centre, w, [0, 1].map(|k| self.facets[bed.walls[k][lie.steps[k]].f as usize].n))
                }
                Err([f, g]) => {
                    let along = dot(*f, *g);
                    let ball = w * libm::sqrt((1.0 + along) / (1.0 - along)); // of a fill that is `w` wide
                    (add(r.pos[v as usize], muls(add(*f, *g), ball / (1.0 + along))), ball, [*f, *g])
                }
            };
            let row = |k: usize| {
                let to = muls(super::super::slerp(f, g, k as f64 / segs as f64), -1.0);
                let on = add(centre, muls(to, ball + w));
                [on, sub(on, muls(p.n, w)), sub(add(centre, muls(to, ball)), muls(p.n, w))]
            };
            out.feet.insert(v, (0..=segs).map(row).collect());
        }
        Some(out)
    }
}

/// The steps of the edge that starts at `v` with the one to `q`, up to the next corner.
fn whole_edge(cut: &HashMap<Edge, ()>, mut q: u32, v: u32) -> Vec<Edge> {
    let mut out = vec![key((q, v))];
    loop {
        let after: Vec<Edge> = cut.keys().copied().filter(|e| (e.0 == q || e.1 == q) && !out.contains(e)).collect();
        let [e] = after[..] else { return out };
        out.push(e);
        q = if e.0 == q { e.1 } else { e.0 };
    }
}

impl Bed {
    fn lie(&self, s: &Sheets, r: &Regions, w: f64, size: f64) -> Option<Lie> {
        let at = r.pos[self.v as usize];
        let mut best: Option<(f64, f64, Lie)> = None;
        for (i, one) in self.walls[0].iter().enumerate() {
            let f = s.facets[one.f as usize].n;
            for (j, two) in self.walls[1].iter().enumerate() {
                let g = s.facets[two.f as usize].n;
                if norm(cross(f, g)) < 1e-6 {
                    continue;
                }
                // both planes, a ball further out, and the plane of the face
                let planes = [(f, dot(f, one.a) + w), (g, dot(g, two.a) + w), (self.n, dot(self.n, at))];
                let Some(centre) = on_planes(planes) else { continue };
                let mut out: f64 = 0.0;
                let points = [(one, f), (two, g)].map(|(p, m)| {
                    let (foot, d) = (sub(centre, muls(m, w)), sub(p.b, p.a));
                    let t = dot(sub(foot, p.a), d) / dot(d, d);
                    out = out.max((-t).max(t - 1.0) * norm(d));
                    add(p.a, muls(d, t.clamp(0.0, 1.0)))
                });
                // the walls can have a second crease, so the one at `v` is the nearest
                let far = norm(sub(centre, at)) + 1e3 * (out - 1e-6 * size).max(0.0);
                if best.as_ref().is_none_or(|b| far < b.0 - 1e-12) {
                    best = Some((far, out, Lie { centre, steps: [i, j], points, ways: [0.0; 2] }));
                }
            }
        }
        let (_, out, mut lie) = best?;
        if out > 0.1 * w {
            return None;
        }
        for h in 0..2 {
            let (wall, k) = (&self.walls[h], lie.steps[h]);
            lie.ways[h] = wall[..k].iter().map(|p| norm(sub(p.b, p.a))).sum::<f64>() + norm(sub(lie.points[h], wall[k].a));
        }
        Some(lie)
    }
}

/// Where the way `one` first meets `two`: the step of each, and the point.
fn meet(one: &[[Vec3; 2]], two: &[[Vec3; 2]]) -> Option<(usize, usize, Vec3)> {
    let near = |x: f64| (-1e-9..=1.0 + 1e-9).contains(&x);
    for (i, [a, b]) in one.iter().enumerate() {
        let mut best: Option<(f64, usize)> = None;
        for (j, [p, q]) in two.iter().enumerate() {
            let (d, e) = (sub(*b, *a), sub(*q, *p));
            let k = cross(d, e);
            let kk = dot(k, k);
            if kk < 1e-18 * dot(d, d) * dot(e, e) {
                continue;
            }
            let (x, y) = (dot(cross(sub(*p, *a), e), k) / kk, dot(cross(sub(*p, *a), d), k) / kk);
            if near(x) && near(y) && best.is_none_or(|b| x < b.0) {
                best = Some((x, j));
            }
        }
        if let Some((x, j)) = best {
            return Some((i, j, add(*a, muls(sub(*b, *a), x))));
        }
    }
    None
}

/// One leg of the way of the ball: over the floor, or over the step `rim` of the rim.
struct Leg {
    rim: Option<usize>,
    a: Vec3,
    b: Vec3,
}

/// What each place needs.
struct Way<'a> {
    s: &'a Sheets,
    r: &'a Regions,
    n: Vec3,
    w: f64,
    near: f64,
    walls: Vec<u32>,
    rims: Vec<u32>,
    edges: &'a [Step],
    /// How far along the rim each step starts.
    past: Vec<f64>,
    /// The normal of the side along the rim. In the middle of a step it is that of the facet, and at
    /// a point between two steps the mean of both. At the end it is that of the ball.
    knots: Vec<(f64, Vec3)>,
}

impl Way<'_> {
    fn beside(&self, k: usize, p: Vec3) -> Vec3 {
        let x = self.past[k] + norm(sub(p, self.edges[k].a));
        for q in self.knots.windows(2) {
            if x <= q[1].0 {
                return unit(lerp(q[0].1, q[1].1, ((x - q[0].0) / (q[1].0 - q[0].0)).max(0.0)));
            }
        }
        self.knots[self.knots.len() - 1].1
    }

    /// The facet of `of` that a ball touches from outside (`sign` 1) or from inside (-1).
    fn touch(&self, of: &[u32], c: Vec3, sign: f64) -> Option<Touch> {
        let mut best: Option<Touch> = None;
        for &f in of {
            let g = &self.s.facets[f as usize];
            if (dot(g.n, c) - g.d - sign * self.w).abs() > self.near {
                continue;
            }
            let at = sub(c, muls(g.n, sign * self.w));
            let off = self.s.outside(self.r, f, at);
            if best.is_none_or(|b| off < b.off - 1e-12) {
                best = Some(Touch { at, n: g.n, f, off, line: false });
            }
        }
        best
    }

    /// The place at the part `t` of a leg.
    fn place(&self, leg: &Leg, t: f64) -> Option<Row> {
        let (n, w, p) = (self.n, self.w, lerp(leg.a, leg.b, t));
        let (wall, c, foot, bent, share) = match leg.rim {
            None => {
                let c = add(p, muls(n, w));
                (self.touch(&self.walls, c, 1.0)?, c, muls(n, -1.0), n, 0.0)
            }
            Some(k) => {
                let m = self.beside(k, p);
                let turn = libm::acos(dot(n, m).clamp(-1.0, 1.0));
                let (sin, cos) = (libm::sin(turn), libm::cos(turn));
                let mut best: Option<(Touch, Vec3, f64)> = None;
                for &f in &self.walls {
                    // the ball over the rim that touches the wall
                    let g = &self.s.facets[f as usize];
                    let (a, b) = (dot(g.n, n), dot(g.n, m));
                    for u in angles(a * sin, b - a * cos, (g.d + w - dot(g.n, p)) / w * sin) {
                        if !(-1e-6..=turn + 1e-6).contains(&u) {
                            continue;
                        }
                        let c = add(p, muls(add(muls(n, libm::sin(turn - u)), muls(m, libm::sin(u))), w / sin));
                        if let Some(got) = self.touch(&[f], c, 1.0) {
                            if best.is_none_or(|b| got.off < b.0.off - 1e-12) {
                                best = Some((got, c, u));
                            }
                        }
                    }
                }
                let (wall, c, u) = best?;
                // The ball inside is in the plane of the circle where the surface of the way of `c`
                // touches `c`. Up to the crease it goes over into the cross section of the rim: there
                // the way of `c` turns so fast that no ball touches it in the first plane.
                let bent = sub(muls(n, libm::cos(turn - u)), muls(m, libm::cos(u)));
                (wall, c, unit(sub(p, c)), bent, (1.4 * u / turn).min(1.0))
            }
        };
        let to = muls(self.s.soft_normal(self.r, wall.f, wall.at), -1.0);
        let up = sub(to, muls(foot, dot(to, foot)));
        if norm(up) < 1e-9 {
            return None;
        }
        let most = libm::acos(dot(to, foot).clamp(-1.0, 1.0));
        let up = if share > 0.0 { unit(lerp(unit(up), unit(bent), share)) } else { unit(up) };
        let mut best: Option<((f64, f64), Row)> = None;
        for &f in &self.rims {
            let g = &self.s.facets[f as usize];
            for u in angles(dot(g.n, foot), dot(g.n, up), (g.d - w - dot(g.n, c)) / (2.0 * w)) {
                if !(-1e-6..=most + 1e-6).contains(&u) {
                    continue;
                }
                let way = add(muls(foot, libm::cos(u)), muls(up, libm::sin(u)));
                let m = add(c, muls(way, 2.0 * w));
                let Some(side) = self.touch(&[f], m, -1.0) else { continue };
                // the first one from the foot on, on its own facet
                let rank = (side.off.max(self.near), u);
                if best.is_none_or(|b| rank < b.0) {
                    best = Some((rank, Row { hands: [wall, side], c, m, mid: add(c, muls(way, w)) }));
                }
            }
        }
        best.map(|b| b.1)
    }
}

impl Pivot {
    /// The lines in the plane of the floor below a ball that touches the floor and the facet of each
    /// step: outside the solid (`sign` 1), or inside (-1). From the corner outward, and the first one
    /// from far beyond it.
    fn moved(&self, s: &Sheets, r: &Regions, steps: &[Step], w: f64, sign: f64) -> Vec<[Vec3; 2]> {
        let at = r.pos[self.v as usize];
        let lines: Vec<(Vec3, Vec3)> = steps
            .iter()
            .map(|p| {
                let g = &s.facets[p.f as usize];
                let d = unit(cross(self.n, g.n));
                let across = cross(d, self.n); // in the plane, and out of the solid over the rim
                let x = (g.d + sign * w - dot(g.n, add(at, muls(self.n, sign * w)))) / dot(g.n, across);
                let way = if dot(d, sub(p.b, p.a)) > 0.0 { d } else { muls(d, -1.0) };
                (add(at, muls(across, x)), way)
            })
            .collect();
        let cross_of = |k: usize| {
            let ((p, d), (q, e)) = (lines[k], lines[k + 1]);
            let k = cross(d, e);
            (norm(k) >= 1e-6).then(|| add(p, muls(d, dot(cross(sub(q, p), e), k) / dot(k, k))))
        };
        (0..steps.len())
            .map(|k| {
                let (p, d) = lines[k];
                let foot = |q: Vec3| add(p, muls(d, dot(sub(q, p), d)));
                let before = if k == 0 { Some(sub(foot(steps[k].a), muls(d, 1e3 * w))) } else { cross_of(k - 1) };
                let after = if k + 1 < steps.len() { cross_of(k) } else { None };
                [before.unwrap_or_else(|| foot(steps[k].a)), after.unwrap_or_else(|| foot(steps[k].b))]
            })
            .collect()
    }

    /// The places from the floor to the crease.
    fn places(&self, s: &Sheets, r: &Regions, lie: &Lie, w: f64, segs: usize, size: f64) -> Option<Vec<Row>> {
        let (n, near) = (self.n, 1e-6 * size);
        let line = self.moved(s, r, &self.lines, w, 1.0);
        let rim: Vec<[Vec3; 2]> = self.edges.iter().map(|e| [e.a, e.b]).collect();
        let (i1, r1, on_rim) = meet(&line, &rim)?;
        let (i0, r0, first) = meet(&line, &self.moved(s, r, &self.edges, w, -1.0))?;
        // the end: the ball touches the wall and the side beside the crease
        let foot = lie.points[1];
        let g = self.bed.walls[1][lie.steps[1]].f;
        let last = self.edges.iter().position(|e| e.f == g).filter(|k| *k <= r1 && i0 >= i1)?;
        // the way: points of the floor, and then points of the rim
        let mut legs: Vec<Leg> = Vec::new();
        let mut t = first;
        for b in (i1 + 1..=i0).rev().map(|k| line[k][0]).chain([on_rim]) {
            legs.push(Leg { rim: None, a: t, b });
            t = b;
        }
        for k in (last..=r1).rev() {
            let b = if k > last { self.edges[k].a } else { foot };
            if norm(sub(b, t)) > 1e-4 * w {
                legs.push(Leg { rim: Some(k), a: t, b });
                t = b;
            }
        }
        let long: Vec<f64> = rim.iter().map(|e| norm(sub(e[1], e[0]))).collect();
        let past: Vec<f64> = (0..long.len()).map(|k| long[..k].iter().sum()).collect();
        let start = past[last] + norm(sub(foot, self.edges[last].a));
        let mut knots = vec![(start, unit(sub(lie.centre, foot)))];
        for k in last..(r1 + 2).min(long.len()) {
            let m = s.facets[self.edges[k].f as usize].n;
            knots.push((past[k] + 0.5 * long[k], m));
            if k + 1 < long.len() {
                knots.push((past[k] + long[k], unit(add(m, s.facets[self.edges[k + 1].f as usize].n))));
            }
        }
        let mut i = 0;
        knots.retain(|q| {
            i += 1;
            i == 1 || q.0 > start + 0.2 * w
        });
        // beside the crease the ball touches the walls past the corner too
        let all = |a: &[Step], b: &[Step]| a.iter().chain(b).map(|e| e.f).collect::<BTreeSet<u32>>().into_iter().collect();
        let walls = all(&self.lines, &self.bed.walls[0]);
        let rims = all(&self.edges, &self.bed.walls[1]);
        let way = Way { s, r, n, w, near, walls, rims, edges: &self.edges, past, knots };

        let step = w * FRAC_PI_2 / segs.max(6) as f64;
        let mut at: Vec<(usize, f64)> = Vec::new();
        for (k, leg) in legs.iter().enumerate() {
            let end = k + 1 == legs.len(); // the ball turns fastest at the end
            let m = (libm::ceil(norm(sub(leg.b, leg.a)) / step - 1e-9) as usize).max(if end { 4 } else { 1 });
            let part = |x: usize| x as f64 / m as f64;
            at.extend((usize::from(k > 0)..=m).map(|x| (k, if end { 1.0 - (1.0 - part(x)) * (1.0 - part(x)) } else { part(x) })));
        }
        // the two ends are exact: there an angle comes from the cosine of nearly zero
        let exact = |f: u32, x: Vec3| {
            if s.outside(r, f, x) > near {
                return s.to_line(r, f, x);
            }
            Some(Touch { at: x, n: s.facets[f as usize].n, f, off: 0.0, line: false })
        };
        let (c, m) = (add(first, muls(n, w)), sub(first, muls(n, w)));
        let (f, g) = (self.lines[i0].f, self.edges[r0].f);
        let hands = [
            exact(f, sub(c, muls(s.facets[f as usize].n, w)))?,
            exact(g, add(m, muls(s.facets[g as usize].n, w)))?,
        ];
        let mut got: Vec<Row> = vec![Row { hands, c, m, mid: first }];
        for &(k, t) in at.get(1..at.len() - 1)? {
            got.push(way.place(&legs[k], t)?);
        }
        let hands = [0, 1].map(|h| {
            let f = self.bed.walls[h][lie.steps[h]].f;
            Touch { at: lie.points[h], n: s.facets[f as usize].n, f, off: 0.0, line: false }
        });
        got.push(Row { hands, c: lie.centre, m: sub(muls(foot, 2.0), lie.centre), mid: foot });
        way.on_lines(&legs, &at, got).and_then(|rows| in_order(rows, 0.3 * step, near))
    }
}

impl Way<'_> {
    /// The places with one on each line between two facets that a ball goes over. A ball in the wedge
    /// past the end of a facet touches the line there, so its own place goes.
    fn on_lines(&self, legs: &[Leg], at: &[(usize, f64)], got: Vec<Row>) -> Option<Vec<Row>> {
        let mut out: Vec<Row> = Vec::new();
        for (x, p) in got.iter().enumerate() {
            if x > 0 {
                let ((k0, t0), (k, t), q) = (at[x - 1], at[x], &got[x - 1]);
                let mut extra: Vec<(f64, usize, Row)> = Vec::new();
                // the last place can touch the line itself, and no ball goes over it then
                let end = |h: usize| x + 1 == got.len() && self.s.outside(self.r, q.hands[h].f, p.hands[h].at) < self.near;
                for h in (0..2).filter(|h| q.hands[*h].f != p.hands[*h].f && !end(*h)) {
                    let (mut lo, mut hi) = (if k0 == k { t0 } else { 0.0 }, t);
                    for _ in 0..50 {
                        let mid = 0.5 * (lo + hi);
                        if self.place(&legs[k], mid)?.hands[h].f == q.hands[h].f {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    extra.push((lo, h, self.place(&legs[k], lo)?));
                }
                extra.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (_, h, mut row) in extra {
                    for (i, hand) in row.hands.iter_mut().enumerate() {
                        if i == h || hand.off > self.near {
                            *hand = self.s.to_line(self.r, hand.f, hand.at)?;
                        }
                    }
                    out.push(row);
                }
            }
            if x == 0 || x + 1 == got.len() || p.hands[0].off.max(p.hands[1].off) < self.near {
                out.push(*p);
            }
        }
        Some(out)
    }
}

/// Two places beside a line can come out the wrong way round, or too near to each other. The one
/// where the way turns back goes, and else the one on the line stays.
fn in_order(mut out: Vec<Row>, least: f64, near: f64) -> Option<Vec<Row>> {
    let way = |p: &Row, q: &Row| [sub(q.hands[0].at, p.hands[0].at), sub(q.hands[1].at, p.hands[1].at), sub(q.mid, p.mid)];
    let on_line = |p: &Row| p.hands.iter().any(|h| h.line);
    let mut x = 1;
    while x < out.len() {
        let d = way(&out[x - 1], &out[x]);
        let back = x > 1
            && way(&out[x - 2], &out[x - 1]).iter().zip(&d).any(|(p, q)| {
                let (a, b) = (norm(*p), norm(*q));
                a.min(b) > near && dot(*p, *q) < 0.5 * a * b
            });
        let last = x + 1 == out.len();
        if back || !last && d.iter().all(|q| norm(*q) < least) {
            if x == 1 && last {
                return None;
            }
            let first = back || on_line(&out[x]) && !on_line(&out[x - 1]);
            out.remove(if first && x > 1 { x - 1 } else { x });
            x = x.saturating_sub(2).max(1);
            continue;
        }
        x += 1;
    }
    Some(out)
}

/// The chain of sides through `points`, each with its facet, between the sides `i` and `j`.
pub(super) fn chain(work: &super::Work, sides: &mut [super::Side], i: usize, j: usize, points: &[(Vec3, u32)]) -> Option<Vec<super::Side>> {
    let &super::Work { r, s, w, size, .. } = work;
    let (l, old) = (sides.len(), sides[j].a);
    let mut found: Vec<P2> = Vec::new();
    for &(x, f) in points {
        let flat = s.facets[f as usize].flat(x);
        let mut got = None;
        let (mut k, mut t) = (i, sides[i].next);
        while got.is_none() {
            // back over the steps before the corner
            if sides[k].facet == f {
                got = Some(t.back().point(flat));
            }
            if !sides[k].smooth[0] {
                break;
            }
            k = (k + l - 1) % l;
            t = sides[k].next.then(&t);
        }
        let (mut k, mut t) = (j, Turn::NONE);
        while got.is_none() {
            // and on over those after it
            if sides[k].facet == f {
                got = Some(t.point(flat));
            } else if !sides[k].smooth[1] {
                break;
            }
            t = t.then(&sides[k].next);
            k = (k + 1) % l;
        }
        for (k, mut t) in [(i, sides[i].next.back()), (j, Turn::NONE)] {
            // a facet that has no side of the outline there
            if got.is_some() {
                break;
            }
            let Some(way) = s.between(r, sides[k].facet, f, x, w) else { continue };
            let mut h = sides[k].facet;
            for e in way {
                let g = s.side[&(e.1, e.0)];
                t = t.then(&s.over(r, h, g, e));
                h = g;
            }
            got = Some(t.point(flat));
        }
        let got = got?;
        if found.last().is_none_or(|p| libm::hypot(got[0] - p[0], got[1] - p[1]) > 1e-6 * size) {
            found.push(got);
        }
    }
    // the steps of the outline up to the first point, and from the last one
    let (mut k, mut t) = (i, sides[i].next);
    while dot2(sub2(t.point(*found.first()?), sides[k].a), sides[k].d) < 0.0 {
        sides[k].away = true;
        if !sides[k].smooth[0] {
            return None;
        }
        k = (k + l - 1) % l;
        t = sides[k].next.then(&t);
    }
    let last = *found.last()?;
    let (mut k, mut t) = (j, Turn::NONE);
    let mut x = dot2(sub2(last, sides[k].a), sides[k].d);
    while x > sides[k].long {
        sides[k].away = true;
        if !sides[k].smooth[1] {
            return None;
        }
        t = t.then(&sides[k].next);
        k = (k + 1) % l;
        x = dot2(sub2(t.back().point(last), sides[k].a), sides[k].d);
    }
    // that step starts beside the last point: the way there can lie on its own line
    sides[k].a = super::along(sides[k].a, sides[k].d, x);
    sides[k].long -= x;
    let v = sides[j].e.0;
    let to = |p: &[P2]| {
        let d = sub2(p[1], p[0]);
        let long = libm::hypot(d[0], d[1]);
        super::Side {
            e: (r.pos.len() as u32, v),
            a: p[0],
            d: [d[0] / long, d[1] / long],
            w: 0.0,
            long,
            next: Turn::NONE,
            smooth: [false; 2],
            chord: Some(old),
            away: false,
            split: None,
            ..sides[j]
        }
    };
    Some(found.windows(2).map(to).collect())
}
