//! `sweep(p, corner: pivot)`: at a corner of the rail the profile stops and turns in its place
//! (op-sem §3.6). The twin of `aitna/pivot_law.py`.
//!
//! The axis of the turn goes through the corner, normal to the two legs. So the solid is the union of
//!
//! - a tube for each LEG, the part of the rail between two corners, with a square end at each corner;
//! - a WEDGE for each corner: the part of the profile outside the axis, turned from the end of one
//!   leg to the start of the next. The part inside the axis turns into the legs. It gets a wedge of
//!   its own only where the legs do not hold it ([`holds_inside`]).
//!
//! A leg and its wedge share points, and no two of their points are almost equal, so that the union
//! has no thin sheet between them. For that the outline has a point where an axis crosses it
//! ([`cut_outline`]).

use crate::frame_law::{self, Corner};
use crate::mat4::Vec3;
use crate::sweep_law::{self, Outline, Pose, Row};
use crate::vecnorm::dist3;

/// The largest turn between two sections of a wedge.
const STEP: f64 = std::f64::consts::TAU / 48.0;
/// A point nearer to the axis than this part of the profile lies on it.
const TOL: f64 = 1e-9;
/// A coordinate less than this part of the largest one is 0.
const NOISE: f64 = 1e-14;

type Tri = [usize; 3];
type Loops = [(Vec<usize>, bool)];
type Rows = [(Row, Option<usize>)];

fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}
fn mix<const N: usize>(a: [f64; N], b: [f64; N], t: f64) -> [f64; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// A wall: its points, and the normal at each one where the outline has tangents.
pub type Face = (Vec<u32>, Vec<Vec3>);

/// A tube: the points, and the walls in the steps of the tube.
pub struct Piece {
    pub pts: Vec<Vec3>,
    /// The walls of each step.
    pub walls: Vec<Vec<Face>>,
    /// The triangles of each section; empty where it is one point.
    pub caps: Vec<Vec<[u32; 3]>>,
    /// The sections of a leg, for [`sweep_law::folds`].
    pub fold: (Vec<Pose>, Vec<Vec<Vec3>>),
}

struct Turn<'a> {
    at: Vec3,
    /// The direction of the rail before the corner, and after it.
    legs: [Vec3; 2],
    axis: Vec3,
    turn: f64,
    /// The square frame before the corner, and the one after it.
    frames: [Pose; 2],
    /// The row of the law at the end of the leg before the corner.
    row: &'a (Row, Option<usize>),
    /// The distance of each point of the outline outside the axis; 0.0 is ON it.
    out: Vec<f64>,
    /// The triangles of the section, each one on one side of the axis.
    tris: Vec<Tri>,
    /// The points of the section before the turn and after it, with the ones that cut `tris`. A
    /// point on the axis is the same one in both.
    sections: [Vec<Vec3>; 2],
}

/// The frame of a miter, slid along the leg with the direction `t` to the section square to it.
fn square((p, u, v): Pose, t: Vec3) -> Pose {
    let flat = |w: Vec3| -> Vec3 {
        let d = dot(w, t);
        std::array::from_fn(|i| w[i] - t[i] * d)
    };
    (p, flat(u), flat(v))
}

impl<'a> Turn<'a> {
    fn new(row: &'a (Row, Option<usize>), pose: Pose, (_, t0, t1): Corner) -> Result<Turn<'a>, String> {
        let axis = cross(t0, t1);
        let n = len(axis);
        if n < crate::shade::SMOOTH_SIN && dot(t0, t1) < 0.0 {
            return Err(format!(
                "the rail of the `sweep` turns back on itself at ({}), so `corner: pivot` has no plane \
                 to turn in. Move a point of the rail",
                sweep_law::place(&pose.0)
            ));
        }
        Ok(Turn {
            at: pose.0,
            legs: [t0, t1],
            axis: frame_law::unit(axis),
            turn: libm::atan2(n, dot(t0, t1)),
            frames: [square(pose, t0), square(pose, t1)],
            row,
            out: Vec::new(),
            tris: Vec::new(),
            sections: [Vec::new(), Vec::new()],
        })
    }

    /// The distance of each point outside the axis, and 0.0 for a point on the axis.
    fn distances(&self, verts: &[[f64; 2]]) -> Vec<f64> {
        let (_, u, v) = self.frames[0];
        let inside = cross(self.axis, self.legs[0]);
        let (x, y) = (dot(u, inside), dot(v, inside));
        let [_, kx, ky, phi] = self.row.0;
        let at: Vec<[f64; 2]> = verts.iter().map(|p| sweep_law::spin(phi, kx * p[0], ky * p[1])).collect();
        let tol = TOL * at.iter().map(|p| libm::hypot(p[0], p[1])).fold(0.0, f64::max);
        at.iter()
            .map(|p| 0.0 - (p[0] * x + p[1] * y))
            .map(|d| if d.abs() > tol { d } else { 0.0 })
            .collect()
    }

    /// Cut the triangles of the section at the axis, and set the points of the two sections.
    fn cut_inside(&mut self, mut tris: Vec<Tri>, mut first: Vec<Vec3>, mut last: Vec<Vec3>) {
        let n = self.out.len();
        for (i, d) in self.out.iter().enumerate() {
            if *d == 0.0 {
                last[i] = first[i];
            }
        }
        let over = |d: &[f64], t: &Tri| {
            (0..3).map(|i| (t[i], t[(i + 1) % 3])).find(|&(p, q)| p < n && q < n && d[p] * d[q] < 0.0)
        };
        while let Some((p, q)) = tris.iter().find_map(|t| over(&self.out, t)) {
            let m = mix(first[p], first[q], self.out[p] / (self.out[p] - self.out[q]));
            tris = split(&tris, p, q, first.len());
            first.push(m);
            last.push(m);
        }
        self.out.resize(first.len(), 0.0);
        self.tris = tris;
        self.sections = [first, last];
    }
}

/// `tris` with the point `m` on the edge between `p` and `q`.
fn split(tris: &[Tri], p: usize, q: usize, m: usize) -> Vec<Tri> {
    let mut out = Vec::with_capacity(tris.len() + 2);
    for t in tris {
        let on = (0..3).find(|&i| [(p, q), (q, p)].contains(&(t[i], t[(i + 1) % 3])));
        match on {
            None => out.push(*t),
            Some(i) => {
                let (a, b, c) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
                out.extend([[a, m, c], [m, b, c]]);
            }
        }
    }
    out
}

/// The section with a point where the axis crosses the outline. `d` is [`Turn::distances`].
fn cut_outline(d: &[f64], (mut verts, loops, sides): Outline, mut tris: Vec<Tri>) -> (Outline, Vec<Tri>) {
    let (mut out, mut new_sides) = (Vec::new(), Vec::new());
    for (li, (l, wraps)) in loops.into_iter().enumerate() {
        let (mut ids, mut steps) = (Vec::new(), Vec::new());
        for (k, &p) in l.iter().enumerate() {
            let q = l[(k + 1) % l.len()];
            let own = sides.get(li).and_then(|s| s.get(k)).copied();
            ids.push(p);
            if d[p] * d[q] < 0.0 {
                let (t, m) = (d[p] / (d[p] - d[q]), verts.len());
                verts.push(mix(verts[p], verts[q], t));
                tris = split(&tris, p, q, m);
                ids.push(m);
                if let Some((a, b)) = own {
                    steps.extend([(a, mix(a, b, t)), (mix(a, b, t), b)]);
                }
            } else {
                steps.extend(own);
            }
        }
        out.push((ids, wraps));
        new_sides.push(steps);
    }
    ((verts, out, if sides.is_empty() { sides } else { new_sides }), tris)
}

/// The triangles of the faces of a section, by the rule of the mesh ([`crate::mesh::Mesh::face`]).
pub fn triangles(faces: &[Vec<usize>], verts: &[[f64; 2]]) -> Vec<Tri> {
    let mut out = Vec::new();
    for f in faces {
        let pts: Vec<Vec3> = f.iter().map(|&i| [verts[i][0], verts[i][1], 0.0]).collect();
        out.extend(crate::mesh::triangulate(&pts).into_iter().map(|t| t.map(|i| f[i])));
    }
    out
}

/// `tris` with the points that [`sweep_law::refine`] puts on the outline.
pub fn cut_triangles(mut tris: Vec<Tri>, cuts: &sweep_law::Cuts) -> Vec<Tri> {
    for ((p, q), own) in cuts {
        let mut p = *p;
        for &m in own {
            tris = split(&tris, p, *q, m);
            p = m;
        }
    }
    tris
}

/// The rail of a sweep: the fractions of its points, its frames ([`frame_law::rail_frames`]) with the
/// corners `turns`, and the directions of its steps.
pub struct Rail<'a> {
    pub fr: &'a [f64],
    pub frames: &'a [Pose],
    pub turns: &'a [Corner],
    pub sides: &'a [(Vec3, Vec3)],
    pub closed: bool,
}

/// The pieces of a sweep that [`pieces`] gives.
pub struct Pieces {
    pub legs: Vec<Piece>,
    pub wedges: Vec<Piece>,
    pub loops: Vec<(Vec<usize>, bool)>,
}

/// The legs and the wedges of a sweep. `rows` are those of [`sweep_law::merge`]. With no corner the
/// one leg is the sweep.
pub fn pieces(rows: &Rows, rail: &Rail, mut outline: Outline, mut tris: Vec<Tri>) -> Result<Pieces, String> {
    let (n, points) = (rows.len() - 1, rail.frames.len() - 1);
    let mut found: std::collections::BTreeMap<usize, Turn> = Default::default();
    for (r, row) in rows.iter().enumerate().skip(1) {
        let Some(j) = row.1 else { continue };
        if let Some(c) = rail.turns.iter().find(|c| c.0 == j % points) {
            found.insert(r, Turn::new(row, rail.frames[j], *c)?);
        }
    }
    for c in found.values() {
        (outline, tris) = cut_outline(&c.distances(&outline.0), outline, tris);
    }
    let (verts, loops, sides) = &outline;
    for (&r, c) in found.iter_mut() {
        c.out = c.distances(verts);
        let first = sweep_law::ring(&c.row.0, &c.frames[0], verts);
        let last = sweep_law::ring(&rows[r % n].0, &c.frames[1], verts);
        c.cut_inside(tris.clone(), first, last);
    }
    let smooth = sweep_law::smooth_rows(rows, rail.sides, rail.closed);
    let mut cuts: Vec<usize> = found.keys().copied().chain([0, n]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut legs = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let before = if a == 0 && rail.closed { n } else { a };
        let ends = [found.get(&before), found.get(&b)];
        let mut own = rail.frames.to_vec();
        for (end, row, k) in [(ends[0], &rows[a], 1), (ends[1], &rows[b], 0)] {
            if let (Some(c), Some(j)) = (end, row.1) {
                own[j] = c.frames[k];
            }
        }
        let rows_here = &rows[a..=b];
        let poses = sweep_law::poses(rows_here, rail.fr, &own);
        let mut rings: Vec<Vec<Vec3>> =
            rows_here.iter().zip(&poses).map(|(r, f)| sweep_law::ring(&r.0, f, verts)).collect();
        if rail.closed && b == n {
            rings[b - a] = sweep_law::ring(&rows[0].0, &poses[b - a], verts);
        }
        let mut smooth = smooth[a..=b].to_vec();
        smooth[0] = true;
        smooth[b - a] = true;
        legs.push(leg(rows_here, poses, rings, ends, (loops, sides, &tris), smooth));
    }
    let mut wedges = Vec::new();
    for (r, c) in &found {
        let i = cuts.iter().position(|x| x == r).expect("a corner is a cut");
        wedges.extend(wedge(c, 1.0, loops, sides));
        if !holds_inside(c, [&legs[i - 1], &legs[i % legs.len()]], loops, verts.len()) {
            wedges.extend(wedge(c, -1.0, loops, sides));
        }
    }
    // Rounding puts a point of a section that lies in a plane through the origin at 1e-17 from it. Then
    // the union can keep a sheet between two pieces there, so such a coordinate is 0.
    let size = legs.iter().flat_map(|l| &l.pts).flatten().fold(0.0f64, |s, x| s.max(x.abs()));
    for x in legs.iter_mut().chain(&mut wedges).flat_map(|p| &mut p.pts).flatten() {
        if x.abs() < NOISE * size {
            *x = 0.0;
        }
    }
    Ok(Pieces { legs, wedges, loops: loops.clone() })
}

/// The steps of the outline: the loop, the step in it, and its two points.
fn steps(loops: &Loops) -> impl Iterator<Item = (usize, usize, usize, usize)> + '_ {
    loops.iter().enumerate().flat_map(|(li, (l, wraps))| {
        (0..if *wraps { l.len() } else { l.len().saturating_sub(1) })
            .map(move |k| (li, k, l[k], l[(k + 1) % l.len()]))
    })
}

/// The tube of the part of the rail with the sections `rings`.
fn leg(
    rows: &Rows,
    poses: Vec<Pose>,
    mut rings: Vec<Vec<Vec3>>,
    ends: [Option<&Turn>; 2],
    (loops, outline, tris): (&Loops, &[sweep_law::Sides], &[Tri]),
    smooth: Vec<bool>,
) -> Piece {
    let (n, count) = (rows.len() - 1, rings[0].len());
    let mut full = rings.clone();
    let mut own = vec![tris; n + 1];
    for (end, r, k) in [(ends[0], 0, 1), (ends[1], n, 0)] {
        if let Some(c) = end {
            rings[r] = c.sections[k][..count].to_vec();
            full[r].clone_from(&c.sections[k]);
            own[r] = &c.tris;
        }
    }
    let tip = |r: usize| rows[r].0[1] == 0.0;
    let (mut pts, mut ids): (Vec<Vec3>, Vec<Vec<u32>>) = Default::default();
    for (r, ring) in full.iter().enumerate() {
        let base = pts.len() as u32;
        ids.push((0..ring.len() as u32).map(|p| if tip(r) { base } else { base + p }).collect());
        pts.extend(if tip(r) { &ring[..1] } else { ring });
    }
    let wall = sweep_law::Wall { rows, rings: &rings, smooth, to: None };
    let normal = |r: usize, end: usize, p: usize, t: Vec3| {
        let [x, y] = sweep_law::tangent(rows, r + end, r + 1 - end, t);
        let (_, u, v) = poses[r + end];
        frame_law::unit(cross(std::array::from_fn(|i| u[i] * x + v[i] * y), wall.along(r, end == 1, p)))
    };
    let walls = (0..n)
        .map(|r| {
            let (a, b) = (&ids[r], &ids[r + 1]);
            steps(loops)
                .map(|(li, k, p, q)| {
                    let mut face = vec![a[p], a[q], b[q], b[p]];
                    let mut normals = outline.get(li).and_then(|s| s.get(k)).map_or(Vec::new(), |&(tp, tq)| {
                        vec![normal(r, 0, p, tp), normal(r, 0, q, tq), normal(r, 1, q, tq), normal(r, 1, p, tp)]
                    });
                    // a triangle where the points of a section are one
                    if let Some((keep, drop)) = if tip(r) { Some((0, 1)) } else { tip(r + 1).then_some((2, 3)) } {
                        join(&mut face, &mut normals, keep, drop);
                    }
                    (face, normals)
                })
                .collect()
        })
        .collect();
    let caps = (0..=n)
        .map(|r| if tip(r) { Vec::new() } else { own[r].iter().map(|t| t.map(|p| ids[r][p])).collect() })
        .collect();
    Piece { pts, walls, caps, fold: (poses, rings) }
}

/// The quad `face` as a triangle: the corner `drop` is the same point as `keep`, which takes the sum
/// of the two normals.
fn join(face: &mut Vec<u32>, normals: &mut Vec<Vec3>, keep: usize, drop: usize) {
    face.remove(drop);
    if !normals.is_empty() {
        normals[keep] = add(normals[keep], normals[drop]);
        normals.remove(drop);
    }
}

/// The part of the profile on one side of the axis, turned from the leg before the corner to the leg
/// after it. `None` where the profile has no such part.
fn wedge(c: &Turn, side: f64, loops: &Loops, outline: &[sweep_law::Sides]) -> Option<Piece> {
    let tris: Vec<&Tri> = c.tris.iter().filter(|t| t.iter().any(|&p| side * c.out[p] > 0.0)).collect();
    if tris.is_empty() {
        return None;
    }
    let n = ((c.turn / STEP - 1e-9).ceil() as usize).max(1);
    let used: std::collections::BTreeSet<usize> = tris.iter().flat_map(|t| **t).collect();
    let (mut pts, mut ids): (Vec<Vec3>, Vec<Vec<u32>>) = Default::default();
    let angle = |k: usize| c.turn * k as f64 / n as f64;
    for k in 0..=n {
        let mut own = vec![0; c.out.len()];
        for &p in &used {
            if k > 0 && c.out[p] == 0.0 {
                own[p] = ids[0][p];
                continue;
            }
            own[p] = pts.len() as u32;
            pts.push(match k {
                0 => c.sections[0][p],
                _ if k == n => c.sections[1][p],
                _ => add(c.at, frame_law::rotate(sub(c.sections[0][p], c.at), c.axis, angle(k))),
            });
        }
        ids.push(own);
    }
    let (_, u, v) = c.frames[0];
    let normal = |k: usize, p: usize, other: usize, t: Vec3| {
        let [x, y] = sweep_law::tangent(std::slice::from_ref(c.row), 0, 0, t);
        let t = frame_law::rotate(std::array::from_fn(|i| u[i] * x + v[i] * y), c.axis, angle(k));
        let arm = pts[ids[k][if c.out[p] == 0.0 { other } else { p }] as usize];
        frame_law::unit(cross(t, cross(c.axis, sub(arm, c.at))))
    };
    let walls = (0..n)
        .map(|k| {
            let (a, b) = (&ids[k], &ids[k + 1]);
            steps(loops)
                .filter_map(|(li, step, p, q)| {
                    let (x, y) = (side * c.out[p], side * c.out[q]);
                    if x.min(y) < 0.0 || x.max(y) == 0.0 {
                        return None;
                    }
                    let mut face = vec![a[p], a[q], b[q], b[p]];
                    let mut normals = outline.get(li).and_then(|s| s.get(step)).map_or(Vec::new(), |&(tp, tq)| {
                        vec![normal(k, p, q, tp), normal(k, q, p, tq), normal(k + 1, q, p, tq), normal(k + 1, p, q, tp)]
                    });
                    if x == 0.0 {
                        join(&mut face, &mut normals, 0, 3);
                    } else if y == 0.0 {
                        join(&mut face, &mut normals, 1, 2);
                    }
                    Some((face, normals))
                })
                .collect()
        })
        .collect();
    let caps = ids.iter().map(|i| tris.iter().map(|t| t.map(|p| i[p])).collect()).collect();
    Some(Piece { pts, walls, caps, fold: Default::default() })
}

/// Do the two legs hold the part of the profile inside the axis while it turns? They do where the
/// legs are straight and long enough beside the corner, and each line of the section across the axis
/// goes from it to the outline with no gap.
fn holds_inside(c: &Turn, legs: [&Piece; 2], loops: &Loops, count: usize) -> bool {
    let reach = c.out.iter().map(|d| 0.0 - d).fold(0.0, f64::max);
    if reach <= 0.0 {
        return true;
    }
    for (k, t) in c.legs.into_iter().enumerate() {
        let (poses, rings) = &legs[k].fold;
        let (i, j) = if k == 0 { (poses.len() - 1, poses.len() - 2) } else { (0, 1) };
        let long = dist3(poses[j].0, poses[i].0);
        let bent = |(a, b): (&Vec3, &Vec3)| len(cross(sub(*b, *a), t)) > TOL * long;
        if long < reach || rings[i].iter().zip(&rings[j]).any(bent) {
            return false;
        }
    }
    let up: Vec<f64> = c.sections[0][..count].iter().map(|p| dot(sub(*p, c.at), c.axis)).collect();
    let signs: std::collections::BTreeSet<(usize, bool)> = steps(loops)
        .filter(|&(_, _, p, q)| {
            let (a, b) = (c.out[p], c.out[q]);
            a.max(b) <= 0.0 && a.min(b) < 0.0 && (up[q] - up[p]).abs() > TOL * reach
        })
        .map(|(li, _, p, q)| (li, up[q] > up[p]))
        .collect();
    signs.len() == 1
}
