//! The faces of the corners where a ball runs over a rim (`sheet/pivot.rs` finds the places of the
//! ball). `aitna/bpy/sheet.py::_pivot` and `_foot` are the twins.

use super::sheet::{Foot, Offset, Pivot, Row, Sheets, Tower};
use super::{add, arc_point, cross, dot, emit_band, muls, norm, sub, unit};
use crate::mat4::Vec3;
use crate::mesh::Mesh;
use std::collections::HashMap;

type Rings = HashMap<((u32, u32), u32), Vec<u32>>;

pub(super) struct Work<'a> {
    pub s: &'a Sheets,
    pub off: &'a Offset,
    pub rings: &'a Rings,
    pub segs: usize,
    pub size: f64,
}

/// The normals of the new triangles, by their index.
type Known = HashMap<usize, [Vec3; 3]>;

/// One arc of the fill and one of the round, and the balls that they lie on. `at` holds the last of
/// the points of the wall and of the side that the arcs end on.
struct Arcs {
    at: [usize; 2],
    fill: Vec<u32>,
    round: Vec<u32>,
    c: Vec3,
    m: Vec3,
}

impl Work<'_> {
    /// Emit the faces of the corner `v`, and return their normals. `None` when its rings do not meet.
    pub fn fill(&self, out: &mut Mesh, v: u32) -> Option<Known> {
        let (all, rows) = (&self.s.corners, &self.off.rows);
        if let Some(p) = all.pivots.get(&v) {
            self.pivot(out, p, &rows.pivots[&v])
        } else if let Some(p) = all.towers.get(&v) {
            self.tower(out, v, p, &rows.towers[&v])
        } else {
            self.foot(out, &all.feet[&v], &rows.feet[&v])
        }
    }

    /// The points of the new outline at the corner `c`, from the side of the edge to `first` on.
    fn nodes(&self, c: [u32; 3], first: u32) -> Vec<u32> {
        let e = (c[0], c[1]);
        let more = self.off.chord.get(&e).into_iter().flatten().copied();
        let mut out: Vec<u32> = [self.off.at[&e]].into_iter().chain(more).map(|i| i as u32).collect();
        if c[0] != first {
            out.reverse();
        }
        out
    }

    /// The ring at `v` of the edge to `q`, from the point `from` on.
    fn ring(&self, out: &Mesh, v: u32, q: u32, from: u32) -> Option<Vec<u32>> {
        let mut got = self.rings.get(&((v.min(q), v.max(q)), v))?.clone();
        let here = |i: u32| out.pos[i as usize] == out.pos[from as usize];
        if !here(got[0]) {
            got.reverse();
        }
        here(got[0]).then_some(got)
    }

    /// The arc from the point `a` to `b`, with the normals there.
    fn arc(&self, out: &mut Mesh, a: u32, b: u32, n: [Vec3; 2]) -> Vec<u32> {
        let (p, q) = (out.pos[a as usize], out.pos[b as usize]);
        let mut ids = vec![a];
        for k in 1..self.segs {
            out.pos.push(arc_point(p, q, n[0], n[1], k as f64 / self.segs as f64));
            ids.push((out.pos.len() - 1) as u32);
        }
        ids.push(b);
        ids
    }

    /// The way out of the solid at the point `x` of an arc round the centre `o`. `side` is 1 where the
    /// ball is in the solid and -1 where it is outside. A `bevel` has the chord of the arc, and the
    /// way out is the same along it.
    fn way_out(&self, out: &Mesh, arc: &[u32], x: u32, o: Vec3, side: f64) -> Vec3 {
        let at = |i: u32| out.pos[i as usize];
        let p = if self.segs > 1 { at(x) } else { muls(add(at(arc[0]), at(arc[1])), 0.5) };
        muls(unit(sub(p, o)), side)
    }

    /// A grid between the two creases of a tower, its edge and the arc on its base.
    fn tower(&self, out: &mut Mesh, v: u32, p: &Tower, rows: &[Vec<(Vec3, Vec3)>]) -> Option<Known> {
        let segs = self.segs;
        let ring = |out: &Mesh, q: u32, x: Vec3| {
            let mut got = self.rings.get(&((v.min(q), v.max(q)), v))?.clone();
            let far = |i: u32| norm(sub(out.pos[i as usize], x));
            if far(got[segs]) < far(got[0]) {
                got.reverse();
            }
            Some(got)
        };
        let base = self.nodes(p.base, p.base[0]);
        let (one, two) = (ring(out, p.base[0], rows[0][0].0)?, ring(out, p.base[2], rows[0][segs].0)?);
        let mut grid = vec![ring(out, p.edge, rows[0][0].0)?];
        for k in 1..segs {
            let mut row = vec![one[k]];
            for q in &rows[k][1..segs] {
                out.pos.push(q.0);
                row.push((out.pos.len() - 1) as u32);
            }
            row.push(two[k]);
            grid.push(row);
        }
        grid.push(base);
        if grid.iter().any(|row| row.len() != segs + 1) {
            return None;
        }
        let mut known = Known::new();
        for (k, x) in (0..segs).flat_map(|k| (0..segs).map(move |x| (k, x))) {
            let at = [(k, x), (k, x + 1), (k + 1, x + 1), (k + 1, x)];
            let ids = at.map(|(i, j)| grid[i][j]);
            let from = out.tris.len();
            super::emit_poly(out, &ids);
            for (i, t) in out.tris.iter().enumerate().skip(from) {
                let way = |v: u32| ids.iter().position(|q| *q == v).map_or([0.0; 3], |c| rows[at[c].0][at[c].1].1);
                known.insert(i, t.map(way));
            }
        }
        Some(known)
    }

    fn foot(&self, out: &mut Mesh, foot: &Foot, rows: &[[Vec3; 3]]) -> Option<Known> {
        let (v, segs) = (foot.v, self.segs);
        let base = self.nodes(foot.base, foot.base[0]);
        let mut fill = self.rings.get(&((v.min(foot.crease), v.max(foot.crease)), v))?.clone();
        // from the wall beside the first edge of the base
        let far = |i: u32| norm(sub(out.pos[i as usize], rows[0][2]));
        if far(fill[0]) > far(fill[segs]) {
            fill.reverse();
        }
        if base.len() != segs + 1 {
            return None;
        }
        let (mut last, mut known): (Option<(Vec<u32>, Vec3)>, _) = (None, Known::new());
        for (k, [_, m, z]) in rows.iter().enumerate() {
            let now = if k == 0 || k == segs {
                self.ring(out, v, foot.base[if k == 0 { 0 } else { 2 }], base[k])?
            } else {
                self.arc(out, base[k], fill[k], [foot.n, unit(sub(*z, *m))])
            };
            if let Some((old, o)) = last {
                let from = out.tris.len();
                (0..segs).for_each(|x| super::emit_poly(out, &[old[x], old[x + 1], now[x + 1], now[x]]));
                self.normals(out, from, [(&old, o), (&now, *m)], 1.0, &mut known);
            }
            last = Some((now, *m));
        }
        Some(known)
    }

    /// The normals of the triangles from `from` on, which lie between two arcs with their centres.
    fn normals(&self, out: &Mesh, from: usize, arcs: [(&[u32], Vec3); 2], side: f64, known: &mut Known) {
        for (i, t) in out.tris.iter().enumerate().skip(from) {
            let n = t.map(|v| {
                let on = |(arc, o): &(&[u32], Vec3)| arc.contains(&v).then(|| self.way_out(out, arc, v, *o, side));
                // a point of the outline between the two arcs takes the mean
                arcs.iter().find_map(on).unwrap_or_else(|| {
                    unit(arcs.iter().fold([0.0; 3], |s, (arc, o)| {
                        let x = if self.segs > 1 { v } else { arc[0] };
                        add(s, self.way_out(out, arc, x, *o, side))
                    }))
                })
            });
            known.insert(i, n);
        }
    }

    fn pivot(&self, out: &mut Mesh, p: &Pivot, rows: &[Row]) -> Option<Known> {
        let v = p.v;
        let (up, rim) = (self.nodes(p.wall, p.up), self.nodes(p.side, p.rim));
        let near = |out: &Mesh, ids: &[u32], x: Vec3, low: usize| {
            let far = |k: &usize| norm(sub(out.pos[ids[*k] as usize], x));
            (low..ids.len()).min_by(|a, b| far(a).total_cmp(&far(b)))
        };
        let (mut last, mut known): (Option<Arcs>, _) = (None, Known::new());
        for (k, row) in rows.iter().enumerate() {
            let before = last.as_ref().map_or([0, 0], |a| a.at);
            let (at, fill, round) = if k == 0 {
                let floor = self.off.at[&(p.floor[0], v)] as u32;
                let round = self.ring(out, v, p.rim, floor)?;
                let fill = self.ring(out, v, p.up, up[0])?;
                if out.pos[*fill.last()? as usize] != out.pos[floor as usize] {
                    return None;
                }
                (before, fill, round)
            } else if k + 1 == rows.len() {
                let fill = self.ring(out, v, p.crease, *up.last()?)?;
                let tip = *fill.last()?;
                ([up.len() - 1, rim.len() - 1], fill, vec![tip; self.segs + 1])
            } else {
                let at = [near(out, &up, row.hands[0].at, before[0])?, near(out, &rim, row.hands[1].at, before[1])?];
                let to = unit(sub(row.c, row.mid));
                out.pos.push(row.mid);
                let mid = (out.pos.len() - 1) as u32;
                let fill = self.arc(out, up[at[0]], mid, [row.hands[0].n, to]);
                (at, fill, self.arc(out, mid, rim[at[1]], [to, row.hands[1].n]))
            };
            let now = Arcs { at, fill, round, c: row.c, m: row.m };
            if let Some(a) = last {
                // the corner lies on the left of the way of the wall to the crease, or on its right
                let turned = p.wall[0] != p.up;
                let (c, m) = (muls(add(a.c, now.c), 0.5), muls(add(a.m, now.m), 0.5));
                let between = |ids: &[u32], h: usize| ids[(a.at[h] + 1).min(now.at[h])..now.at[h]].to_vec();
                let from = out.tris.len();
                self.strip(out, [&a.fill, &now.fill], [between(&up, 0), Vec::new()], turned, |x| sub(c, x));
                self.normals(out, from, [(&a.fill, a.c), (&now.fill, now.c)], -1.0, &mut known);
                let from = out.tris.len();
                self.strip(out, [&a.round, &now.round], [Vec::new(), between(&rim, 1)], turned, |x| sub(x, m));
                self.normals(out, from, [(&a.round, a.m), (&now.round, now.m)], 1.0, &mut known);
            }
            last = Some(now);
        }
        Some(known)
    }

    /// The faces between two arcs. `ends` holds the points of the outlines between their first points
    /// and between their last ones, and `out_of` the way out of the solid at a point.
    fn strip(&self, out: &mut Mesh, [p, q]: [&[u32]; 2], ends: [Vec<u32>; 2], turned: bool, out_of: impl Fn(Vec3) -> Vec3) {
        let least = 1e-12 * self.size * self.size;
        for x in 0..self.segs {
            let row = |k: usize, more: &[u32]| {
                let mut ids = [&[p[k]], more, &[q[k]]].concat();
                if !turned {
                    ids.reverse();
                }
                ids
            };
            let one = row(x, if x == 0 { &ends[0] } else { &[] });
            let two = row(x + 1, if x + 1 == self.segs { &ends[1] } else { &[] });
            if one.len() + two.len() > 4 {
                emit_band(out, &one, &two);
                continue;
            }
            // the two halves of the quad that look out of the solid best
            let [i, j, k, l] = if turned { [one[0], one[1], two[1], two[0]] } else { [one[1], two[1], two[0], one[0]] };
            let looks = |halves: &[[u32; 3]; 2]| {
                let look = |t: &[u32; 3]| {
                    let [a, b, c] = t.map(|v| out.pos[v as usize]);
                    let n = cross(sub(b, a), sub(c, a));
                    let mid = muls(add(add(a, b), c), 1.0 / 3.0);
                    if norm(n) > least { dot(unit(n), unit(out_of(mid))) } else { 1.0 }
                };
                look(&halves[0]).min(look(&halves[1]))
            };
            let (one, two) = ([[i, j, k], [i, k, l]], [[i, j, l], [j, k, l]]);
            let best = if looks(&two) > looks(&one) { two } else { one };
            best.iter().for_each(|t| super::emit_poly(out, t));
        }
    }
}

/// The place where a face from `first` on lies back on the next one: the cosine between the two
/// normals is below `limit`.
pub(super) fn folded(m: &Mesh, first: usize, size: f64, limit: f64) -> Option<Vec3> {
    if m.pos.iter().flatten().any(|x| !x.is_finite()) {
        return Some([f64::NAN; 3]);
    }
    // a triangle with no height has a normal of noise, and it gets none
    let n: Vec<Option<Vec3>> = m
        .tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|v| m.pos[v as usize]);
            let n = cross(sub(b, a), sub(c, a));
            let long = norm(sub(b, a)).max(norm(sub(c, a))).max(norm(sub(c, b)));
            (norm(n) > 1e-6 * size * long).then(|| unit(n))
        })
        .collect();
    let edges = |t: &[u32; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    let side: HashMap<(u32, u32), usize> = m.tris.iter().enumerate().flat_map(|(i, t)| edges(t).map(|e| (e, i))).collect();
    let lies_back = |e: &(u32, u32), i: usize| {
        let j = *side.get(&(e.1, e.0))?;
        let (a, b) = n[i].zip(n[j])?;
        (i.max(j) >= first && dot(a, b) < limit).then(|| m.pos[e.0 as usize])
    };
    m.tris.iter().enumerate().find_map(|(i, t)| edges(t).iter().find_map(|e| lies_back(e, i)))
}

/// A point of a triangle of `m` that is outside the box of the solid `old`. A cut takes the corners
/// of a solid away or fills them, so it never leaves that box.
pub(super) fn outside(m: &Mesh, old: &Mesh, size: f64) -> Option<Vec3> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in old.tris.iter().flatten().map(|v| old.pos[*v as usize]) {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let near = 1e-6 * size;
    let points = m.tris.iter().flatten().map(|v| m.pos[*v as usize]);
    points.into_iter().find(|p| (0..3).any(|k| p[k] < lo[k] - near || p[k] > hi[k] + near))
}
