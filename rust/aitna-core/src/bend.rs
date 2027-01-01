//! A solid after a bend along a path (op-sem §3.6, "The bend"), the twin of `aitna/bend.py`.
//!
//! ```text
//! B(x, y, z) = C(s) + y·X(s) + z·Y(s),    s = x + x0
//! ```
//!
//! `C` is the path by its exact length, and `X`, `Y` are the axes of [`crate::frame_law`]. The
//! mesh of the straight solid is cut at one plane for each step of the path, and each point then
//! moves by `B`. Before the first step and after the last one the path goes on straight.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use crate::mat4::{Mat4, Vec3};
use crate::mesh::{Mesh, Texture};
use crate::rail::{unit, Rail, Way};
use crate::shade::{add, cross, len, muls, sub, dot};

/// The part of its length that a layer must keep. Less is a solid that folds.
const FOLDS: f64 = 0.01;

/// The mesh of a bent solid. Each triangle is a piece of the triangle `from` of the straight mesh.
#[derive(Debug, Default)]
pub struct Bent {
    pub pos: Vec<Vec3>,
    /// The place of each point before the bend.
    pub straight: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
    pub from: Vec<u32>,
    /// The normal at each corner of each triangle.
    pub normals: Vec<[Vec3; 3]>,
    /// The step of the path that holds each triangle.
    pub step: Vec<u32>,
}

fn show(x: f64) -> f64 {
    format!("{x:.3e}").parse().unwrap_or(x)
}

/// Divide the triangle `t` at the planes of the stations. `s` is the length on the path at each corner.
/// `cut(v, w, i)`, with `v < w`, gives the point of the edge `v w` on the plane `i`. `put` takes the step
/// of a piece and its corners: the point, the side of `t` that holds it, and its place on that side.
fn slice(
    rail: &Rail,
    t: [u32; 3],
    s: [f64; 3],
    mut cut: impl FnMut(u32, u32, usize) -> u32,
    mut put: impl FnMut(usize, [(u32, usize, f64); 3]),
) {
    let (a, b) = s.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| (a.min(x), b.max(x)));
    // the steps that the triangle has an inside in; a triangle in a plane takes the one after it
    let first = rail.step(a);
    let last = rail.at.partition_point(|q| q.s < b).max(first);
    for k in first..=last {
        let from = if k > first { rail.at[k - 1].s } else { f64::NEG_INFINITY };
        let to = if k < last { rail.at[k].s } else { f64::INFINITY };
        // the corners of the piece between the two planes
        let mut loop_: Vec<(u32, usize, f64)> = Vec::with_capacity(5);
        for c in 0..3 {
            let (v, w) = (t[c], t[(c + 1) % 3]);
            let (sv, sw) = (s[c], s[(c + 1) % 3]);
            if sv >= from && sv <= to {
                loop_.push((v, c, 0.0));
            }
            let mut planes = [(from, k.wrapping_sub(1)), (to, k)];
            if sw < sv {
                planes.reverse();
            }
            for (at, plane) in planes {
                if (sv < at) == (sw < at) || sv == at || sw == at {
                    continue;
                }
                loop_.push((cut(v.min(w), v.max(w), plane), c, (at - sv) / (sw - sv)));
            }
        }
        for j in 2..loop_.len() {
            put(k, [loop_[0], loop_[j - 1], loop_[j]]);
        }
    }
}

/// Bend the triangles `tris` with the corner normals `normals`. `x = 0` lies at the length `x0`.
pub fn bend(
    pos: &[Vec3],
    tris: &[[u32; 3]],
    normals: &[[Vec3; 3]],
    rail: &Rail,
    x0: f64,
) -> Result<Bent, String> {
    let (n, total) = (rail.at.len(), rail.length());
    // the length on the path of each point; a point on a plane takes its exact place
    let mut s: Vec<f64> = pos.iter().map(|p| rail.snap(p[0] + x0)).collect();
    let used = tris.iter().flatten().map(|&v| s[v as usize]);
    let (lo, hi) = used.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    if rail.closed && (lo < 0.0 || hi > total) {
        return Err(format!(
            "E-ARG: the solid of this `bend` is {} long and does not fit on its closed path, which is {} \
             long: its two ends cross. Make the solid shorter, or the path longer",
            show(hi - lo),
            show(total)
        ));
    }
    if let Some(&i) = rail.corners.iter().find(|&&i| rail.at[i].s > lo && rail.at[i].s < hi) {
        return Err(format!(
            "E-ARG: the path of this `bend` has a corner at {} % of its length, and a solid cannot bend \
             over a corner. Round the path with `elbow(…, fillet: r)`, or draw it with `arc` or `catmull`",
            show(100.0 * rail.at[i].s / total)
        ));
    }

    let mut out = Bent { straight: pos.to_vec(), ..Bent::default() };
    let mut cuts: HashMap<(u32, u32, usize), u32> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        let at = t.map(|v| s[v as usize]);
        let cut = |p: u32, q: u32, plane: usize| {
            *cuts.entry((p, q, plane)).or_insert_with(|| {
                let (at, p, q) = (rail.at[plane].s, p as usize, q as usize);
                let f = (at - s[p]) / (s[q] - s[p]);
                let (p, q) = (pos[p], pos[q]);
                out.straight.push([at - x0, p[1] + (q[1] - p[1]) * f, p[2] + (q[2] - p[2]) * f]);
                s.push(at);
                (out.straight.len() - 1) as u32
            })
        };
        slice(rail, *t, at, cut, |k, c| {
            out.tris.push(c.map(|c| c.0));
            out.normals.push(c.map(|(_, c, f)| {
                let (p, r) = (normals[i][c], normals[i][(c + 1) % 3]);
                if f == 0.0 { p } else { unit(add(muls(p, 1.0 - f), muls(r, f))) }
            }));
            out.from.push(i as u32);
            out.step.push(k as u32);
        });
    }

    // the solid folds where a layer keeps no length
    let mut worst = (FOLDS, 0.0, 0.0, 0.0);
    for (t, &k) in out.tris.iter().zip(&out.step) {
        let k = k as usize;
        if k == 0 || k == n {
            continue;
        }
        let at = |v: u32| [s[v as usize], out.straight[v as usize][1], out.straight[v as usize][2]];
        let mut look = |[s, y, z]: Vec3| {
            let (kept, bow) = rail.kept(k, s, y, z);
            if kept < worst.0 - 1e-9 {
                worst = (kept, s, 1.0 / bow, (1.0 - kept) / bow);
            }
        };
        // the corners, and the triangle at each place between them that has its own curvature
        let (from, to) = (rail.at[k - 1].s, rail.at[k].s);
        for c in 0..3 {
            let (p, q) = (at(t[c]), at(t[(c + 1) % 3]));
            look(p);
            for i in 1..4 {
                let s = from + (to - from) * f64::from(i) / 4.0;
                if (p[0] < s) != (q[0] < s) {
                    let f = (s - p[0]) / (q[0] - p[0]);
                    look(std::array::from_fn(|i| p[i] + (q[i] - p[i]) * f));
                }
            }
        }
    }
    if worst.0 < FOLDS {
        let (_, at, radius, reach) = worst;
        return Err(format!(
            "E-ARG: this `bend` folds the solid at {} % of the path: the radius of the path is {} there, and \
             the solid reaches {} from the path toward the centre. Use a path with a larger radius, or a \
             thinner solid",
            show((100.0 * at / total).clamp(0.0, 100.0)),
            show(radius),
            show(reach)
        ));
    }

    // a point on a plane has the same place in the step before it and in the one after it
    out.pos = (0..out.straight.len())
        .map(|v| {
            let [_, y, z] = out.straight[v];
            rail.map(rail.step(s[v]), s[v], y, z).0
        })
        .collect();
    for (i, t) in out.tris.iter().enumerate() {
        for (c, &v) in t.iter().enumerate() {
            let v = v as usize;
            let [_, y, z] = out.straight[v];
            let d = rail.map(out.step[i] as usize, s[v], y, z).1;
            let q = out.normals[i][c];
            // the cofactors of the derivative
            out.normals[i][c] = unit(add(
                muls(cross(d[1], d[2]), q[0]),
                add(muls(cross(d[2], d[0]), q[1]), muls(cross(d[0], d[1]), q[2])),
            ));
        }
    }
    Ok(out)
}

/// The affine map that takes the triangle `p` to the triangle `q`, and the normal to the normal.
pub fn affine(p: [Vec3; 3], q: [Vec3; 3]) -> Mat4 {
    let edges = |t: [Vec3; 3]| (sub(t[1], t[0]), sub(t[2], t[0]));
    let ((a, b), (c, d)) = (edges(p), edges(q));
    let (n, m) = (cross(a, b), unit(cross(c, d)));
    let area = len(n);
    if area <= 1e-300 {
        return Mat4::translate(sub(q[0], p[0]));
    }
    let n = muls(n, 1.0 / area);
    // the rows of the inverse of [a b n]
    let (ra, rb) = (muls(cross(b, n), 1.0 / area), muls(cross(n, a), 1.0 / area));
    let row = |k: usize| add(add(muls(ra, c[k]), muls(rb, d[k])), muls(n, m[k]));
    let mut out = Mat4::IDENT.m;
    for k in 0..3 {
        let r = row(k);
        out[4 * k..4 * k + 3].copy_from_slice(&r);
        out[4 * k + 3] = q[0][k] - dot(r, p[0]);
    }
    Mat4::of(out)
}

/// The points of the cut edges: for the edge `v w` with `v < w`, each point from `v` to `w` with its plane.
type Cuts = HashMap<(u32, u32), Vec<(usize, u32)>>;

/// Divide a triangle beside a wall at the points of its edges.
fn divide(t: [u32; 3], cuts: &Cuts, put: &mut impl FnMut([u32; 3])) {
    for c in 0..3 {
        let (v, w, far) = (t[c], t[(c + 1) % 3], t[(c + 2) % 3]);
        let Some(on) = cuts.get(&(v.min(w), v.max(w))).filter(|on| !on.is_empty()) else { continue };
        let mut line: Vec<u32> = on.iter().map(|c| c.1).collect();
        if v > w {
            line.reverse();
        }
        line.insert(0, v);
        line.push(w);
        // the piece at each end has one more side of `t`
        return line.windows(2).for_each(|e| divide([e[0], e[1], far], cuts, put));
    }
    put(t);
}

/// Give the walls of a cut the grain of the bent solid that was cut. A triangle `i` with `wall[i]` has the
/// [`Way`] of that solid, and a map that holds at another place of it. The function divides these triangles
/// at the planes of the stations, as [`bend`] does, and each piece takes the affine map of its own place.
/// The solid keeps its form and stays closed. The twin is `realize.py::_follow_bend`.
pub fn follow(m: &mut Mesh, wall: &[bool]) {
    let mut look: Vec<Texture> = (0..m.tris.len()).map(|i| m.texture_of(i)).collect();
    let mut ways: Vec<Rc<Way>> = Vec::new();
    for w in look.iter().zip(wall).filter(|(_, wall)| **wall).filter_map(|(t, _)| t.1.as_ref()) {
        if !ways.iter().any(|o| Rc::ptr_eq(o, w)) {
            ways.push(Rc::clone(w));
        }
    }
    if ways.is_empty() {
        return;
    }
    let kernel = m.is_kernel_output();
    let mut wall = wall.to_vec();
    let mut from: Vec<u32> = (0..m.tris.len() as u32).collect();
    for way in ways {
        let same = |t: &Texture| t.1.as_ref().is_some_and(|w| Rc::ptr_eq(w, &way) || *w == way);
        let mine: Vec<bool> = look.iter().zip(&wall).map(|(t, &wall)| wall && same(t)).collect();
        let beside: Vec<bool> = look.iter().zip(&wall).map(|(t, &wall)| !wall && same(t)).collect();
        let Some(new) = along(m, &mine, &beside, &look, &way) else { continue };
        (m.pos, m.tris) = (new.pos, new.tris);
        look = new.from.iter().zip(new.maps).map(|(&i, map)| match map {
            Some(map) => (map, Some(Rc::clone(&way))),
            None => look[i as usize].clone(),
        }).collect();
        wall = new.from.iter().map(|&i| wall[i as usize]).collect();
        from = new.from.iter().map(|&i| from[i as usize]).collect();
    }
    if !m.prov.is_empty() {
        m.prov = from.iter().map(|&i| m.prov.get(i as usize).copied().unwrap_or(crate::mesh::PROV_UNSET)).collect();
    }
    m.set_textures(&look);
    if kernel {
        m.mark_kernel_output(); // the same surface, with more edges on it
    }
}

/// A mesh with the walls of one [`Way`] divided.
struct Along {
    pos: Vec<Vec3>,
    tris: Vec<[u32; 3]>,
    from: Vec<u32>,
    /// The map of a piece of a wall, and `None` for another triangle.
    maps: Vec<Option<Mat4>>,
}

/// Divide the walls `mine` along `way`. The triangles `beside` are on the bent solid itself. Their maps tell
/// on which turn of a coil a wall lies, and from there the walk goes along the edges of the walls.
fn along(m: &Mesh, mine: &[bool], beside: &[bool], look: &[Texture], way: &Way) -> Option<Along> {
    let mut wet = vec![false; m.pos.len()];
    let tris_of = |on: &[bool]| -> Vec<usize> { (0..m.tris.len()).filter(|&i| on[i]).collect() };
    tris_of(mine).iter().flat_map(|&i| m.tris[i]).for_each(|v| wet[v as usize] = true);
    // the straight place for each path, at the points where a wall meets the bent solid
    let mut seeds: Vec<Vec<(u32, Vec3)>> = vec![Vec::new(); way.turns.len()];
    let (out_of, mut seen) = (way.last.inverse(), vec![false; m.pos.len()]);
    for i in tris_of(beside) {
        for v in m.tris[i] {
            if !wet[v as usize] || std::mem::replace(&mut seen[v as usize], true) {
                continue;
            }
            let mut q = out_of.xform_point(look[i].0.xform_point(m.pos[v as usize]));
            for (turn, seeds) in way.turns.iter().zip(&mut seeds).rev() {
                let s = q[0] + turn.at;
                seeds.push((v, [s, q[1], q[2]]));
                q = turn.into.inverse().xform_point(turn.rail.map(turn.rail.step(s), s, q[1], q[2]).0);
            }
        }
    }

    let mut out = Along {
        pos: m.pos.clone(),
        tris: m.tris.clone(),
        from: (0..m.tris.len() as u32).collect(),
        maps: mine.iter().map(|&on| on.then_some(Mat4::IDENT)).collect(),
    };
    let mut at = m.pos.clone();
    for (turn, seeds) in way.turns.iter().zip(seeds) {
        let rail = &*turn.rail;
        let mut u: Vec<Vec3> = at.iter().map(|&p| turn.into.xform_point(p)).collect();
        let walls = || out.tris.iter().zip(&out.maps).filter(|(_, map)| map.is_some()).map(|(t, _)| t);
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); u.len()];
        for t in walls() {
            for c in 0..3 {
                next[t[c] as usize].extend([t[(c + 1) % 3], t[(c + 2) % 3]]);
            }
        }
        // the step and the straight place of each point of the walls
        let mut place: Vec<Option<(usize, Vec3)>> = vec![None; u.len()];
        for (v, p) in seeds {
            place[v as usize] = Some((rail.step(p[0]), p));
        }
        let mut todo: VecDeque<usize> = (0..u.len()).filter(|&v| place[v].is_some()).collect();
        while let Some(v) = todo.pop_front() {
            let k = place[v].map_or(0, |p| p.0);
            for &w in &next[v] {
                let w = w as usize;
                if place[w].is_none() {
                    place[w] = Some(rail.back(k, u[w]));
                    todo.push_back(w);
                }
            }
        }
        if walls().flatten().any(|&v| place[v as usize].is_none()) {
            return None;
        }
        let mut straight: Vec<Vec3> =
            place.iter().map(|p| p.map_or([0.0; 3], |(_, [s, y, z])| [rail.snap(s), y, z])).collect();
        // the points of the edges on the planes
        let mut cuts = Cuts::new();
        for t in walls().copied().collect::<Vec<_>>() {
            for c in 0..3 {
                let (v, w) = (t[c].min(t[(c + 1) % 3]), t[c].max(t[(c + 1) % 3]));
                if cuts.contains_key(&(v, w)) {
                    continue;
                }
                let (p, q) = (v as usize, w as usize);
                let (sp, sq) = (straight[p][0], straight[q][0]);
                let mut planes: Vec<usize> =
                    (rail.step(sp.min(sq))..rail.at.partition_point(|a| a.s < sp.max(sq))).collect();
                if sp > sq {
                    planes.reverse();
                }
                let (mut line, mut least) = (Vec::with_capacity(planes.len()), 0.0f64);
                for i in planes {
                    let (a, b) = (rail.past(i, u[p]), rail.past(i, u[q]));
                    let f = if a * b < 0.0 { a / (a - b) } else { (rail.at[i].s - sp) / (sq - sp) };
                    least = f.max(least);
                    let on = |a: Vec3, b: Vec3| add(a, muls(sub(b, a), least));
                    line.push((i, out.pos.len() as u32));
                    out.pos.push(on(out.pos[p], out.pos[q]));
                    u.push(on(u[p], u[q]));
                    straight.push(rail.ring(i, u[u.len() - 1]));
                }
                cuts.insert((v, w), line);
            }
        }
        let (mut tris, mut from, mut maps) = (Vec::new(), Vec::new(), Vec::new());
        let flat = |v: u32| sub(straight[v as usize], [turn.at, 0.0, 0.0]);
        for ((t, &i), map) in out.tris.iter().zip(&out.from).zip(&out.maps) {
            let Some(map) = map else {
                divide(*t, &cuts, &mut |t| {
                    tris.push(t);
                    from.push(i);
                    maps.push(None);
                });
                continue;
            };
            let point = |v: u32, w: u32, plane: usize| {
                cuts[&(v, w)].iter().find(|c| c.0 == plane).expect("the edge meets the plane").1
            };
            let map = turn.into.matmul(map);
            slice(rail, *t, t.map(|v| straight[v as usize][0]), point, |_, c| {
                let t = c.map(|c| c.0);
                tris.push(t);
                from.push(i);
                maps.push(Some(affine(t.map(|v| u[v as usize]), t.map(flat)).matmul(&map)));
            });
        }
        straight.iter_mut().for_each(|p| p[0] -= turn.at);
        (out.tris, out.from, out.maps, at) = (tris, from, maps, straight);
    }
    out.maps.iter_mut().flatten().for_each(|map| *map = way.last.matmul(map));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::Piece;
    use crate::realize::bend_crosses as crosses;

    fn arc(r: f64, turn: f64, n: usize) -> Rail {
        // the turn starts at the origin along X, to the left
        let pieces = [Piece::Arc {
            center: [0.0, r, 0.0],
            radius: r,
            a0: 0.0,
            a1: turn,
            u: [0.0, -1.0, 0.0],
            v: [1.0, 0.0, 0.0],
        }];
        Rail::new(&pieces, &[n], None).unwrap()
    }

    fn cube(l: f64, w: f64, h: f64) -> (Vec<Vec3>, Vec<[u32; 3]>, Vec<[Vec3; 3]>) {
        let pos: Vec<Vec3> = (0..8)
            .map(|i| {
                let c = |k: usize, d: f64| if i >> k & 1 == 1 { d / 2.0 } else { -d / 2.0 };
                [c(0, l), c(1, w), c(2, h)]
            })
            .collect();
        let quads = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
        let tris: Vec<[u32; 3]> =
            quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        let normals = tris
            .iter()
            .map(|t| [crate::shade::face_normal(t.map(|v| pos[v as usize])); 3])
            .collect();
        (pos, tris, normals)
    }

    fn volume(b: &Bent) -> f64 {
        Mesh { pos: b.pos.clone(), tris: b.tris.clone(), ..Mesh::default() }.signed_volume()
    }

    fn closed(b: &Bent) -> bool {
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &b.tris {
            for c in 0..3 {
                *edges.entry((t[c], t[(c + 1) % 3])).or_default() += 1;
            }
        }
        edges.iter().all(|(&(a, c), &n)| n == 1 && edges.get(&(c, a)) == Some(&1))
    }

    #[test]
    fn a_bar_keeps_its_volume_and_stays_closed() {
        let rail = arc(0.3, 3.0, 96);
        for l in [0.5, 0.9, 1.4] {
            let (p, t, n) = cube(l, 0.04, 0.06);
            let b = bend(&p, &t, &n, &rail, 0.45).unwrap();
            assert!(closed(&b), "{l}");
            assert!((volume(&b) / (l * 0.04 * 0.06) - 1.0).abs() < 2e-4, "{l}: {}", volume(&b));
        }
    }

    #[test]
    fn a_normal_is_that_of_the_exact_surface() {
        let rail = arc(0.3, 3.0, 96);
        let (p, t, n) = cube(0.9, 0.04, 0.06);
        let b = bend(&p, &t, &n, &rail, 0.45).unwrap();
        let centre = [0.0, 0.3, 0.0];
        for (i, t) in b.tris.iter().enumerate() {
            let q = n[b.from[i] as usize][0];
            for c in 0..3 {
                let r = sub(b.pos[t[c] as usize], centre);
                let out = unit([r[0], r[1], 0.0]);
                let m = b.normals[i][c];
                // the Z of the solid stays up, and its Y goes to the centre or from it
                if q[0] == 0.0 {
                    let want = if q[2] != 0.0 { [0.0, 0.0, 1.0] } else { out };
                    assert!(dot(m, want).abs() > 1.0 - 1e-6, "{m:?} {want:?}");
                }
                assert!(dot(m, crate::shade::face_normal(t.map(|v| b.pos[v as usize]))) > 0.99);
            }
        }
    }

    #[test]
    fn a_solid_that_reaches_the_centre_folds() {
        let rail = arc(0.05, 1.5, 24);
        let (p, t, n) = cube(0.06, 0.12, 0.12);
        let e = bend(&p, &t, &n, &rail, 0.0375).unwrap_err();
        assert!(e.contains("folds") && e.contains("0.05 there") && e.contains("0.06 from"), "{e}");
        let (p, t, n) = cube(0.06, 0.09, 0.09);
        assert!(bend(&p, &t, &n, &rail, 0.0375).is_ok());
    }

    #[test]
    fn a_triangle_goes_back_to_its_straight_place() {
        let rail = arc(0.3, 3.0, 96);
        let (p, t, n) = cube(0.9, 0.04, 0.06);
        let b = bend(&p, &t, &n, &rail, 0.45).unwrap();
        for t in &b.tris {
            let (p, q) = (t.map(|v| b.pos[v as usize]), t.map(|v| b.straight[v as usize]));
            let m = affine(p, q);
            assert!(m.linear_det() > 0.0);
            for c in 0..3 {
                assert!(len(sub(m.xform_point(p[c]), q[c])) < 1e-12);
            }
        }
    }

    #[test]
    fn a_path_that_comes_back_makes_the_solid_cross() {
        // one turn and a half of a circle
        let (p, t, n) = cube(0.9, 0.04, 0.06);
        let rail = arc(0.1, 9.0, 288);
        assert!(crosses(&bend(&p, &t, &n, &rail, 0.45).unwrap()));
        let rail = arc(0.1, 6.0, 192);
        let (p, t, n) = cube(0.6, 0.04, 0.06);
        assert!(!crosses(&bend(&p, &t, &n, &rail, 0.3).unwrap()));
    }

    /// The mesh is finer at a high detail, and a solid that builds at one detail builds at each.
    #[test]
    fn the_fold_does_not_depend_on_the_steps() {
        let pieces = [Piece::Cubic {
            c0: [0.0; 3],
            c1: [0.5, 0.0, 0.0],
            c2: [0.5, 1.5, 0.0],
            c3: [0.0, -1.0, 0.0],
            end: [1.0, 0.5, 0.0],
        }];
        let l = crate::curve::piece_length(&pieces[0]);
        let folds = |n: usize, w: f64| {
            let rail = Rail::new(&pieces, &[n], None).unwrap();
            let (p, t, q) = cube(0.9 * l, w, 0.01);
            bend(&p, &t, &q, &rail, 0.5 * l).is_err()
        };
        let edge = |n: usize| {
            let (mut lo, mut hi) = (0.01, 2.0);
            while hi - lo > 1e-4 {
                let mid = 0.5 * (lo + hi);
                if folds(n, mid) { hi = mid } else { lo = mid }
            }
            lo
        };
        let fine = edge(160);
        for n in [10, 20, 40] {
            assert!((edge(n) / fine - 1.0).abs() < 0.02, "{n}: {} and {fine}", edge(n));
        }
    }

    #[test]
    fn a_doubled_point_makes_no_step_with_no_length() {
        let pts = [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let rail = Rail::new(&crate::geo::line_pieces(&pts), &[1, 1, 1], None).unwrap();
        let (p, t, n) = cube(1.8, 0.1, 0.1);
        let b = bend(&p, &t, &n, &rail, 1.0).unwrap();
        assert!(closed(&b) && (volume(&b) - 0.018).abs() < 1e-12);
    }

    #[test]
    fn a_corner_of_the_path_is_refused_where_the_solid_is() {
        let pts = [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let rail = Rail::new(&crate::geo::line_pieces(&pts), &[1, 1], None).unwrap();
        let (p, t, n) = cube(0.5, 0.1, 0.1);
        assert!(bend(&p, &t, &n, &rail, 1.0).unwrap_err().contains("corner at 50 %"));
        assert!(bend(&p, &t, &n, &rail, 0.5).is_ok());
    }
}
