//! A solid after a bend along a path (op-sem §3.6, "The bend"), the twin of `aitna/bend.py`.
//!
//! ```text
//! B(x, y, z) = C(s) + y·X(s) + z·Y(s),    s = x + x0
//! ```
//!
//! `C` is the path by its exact length, and `X`, `Y` are the axes of [`crate::frame_law`]. The
//! mesh of the straight solid is cut at one plane for each step of the path, and each point then
//! moves by `B`. Before the first step and after the last one the path goes on straight.

use std::collections::HashMap;

use crate::frame_law::{self, axes_up, posed};
use crate::geo::{Geo, Piece};
use crate::mat4::{Mat4, Vec3};
use crate::shade::{add, cross, dot, len, muls, sub};

/// The part of its length that a layer must keep. Less is a solid that folds.
const FOLDS: f64 = 0.01;
/// A point this near to a plane lies on it, as a part of the length of the path.
const ON: f64 = 1e-6;

/// `a / |a|`. The twin divides too, and `shade::unit` multiplies: the last bits differ.
fn unit(a: Vec3) -> Vec3 {
    let l = len(a);
    if l > 1e-300 && l.is_finite() { a.map(|x| x / l) } else { [0.0; 3] }
}

/// `steps`, with more of them on each piece that turns by more than `most` (its cosine) in one
/// step. A sweep of a thin profile does not show such a turn, and a thick solid does.
pub fn fine(pieces: &[Piece], steps: &[usize], most: f64) -> Vec<usize> {
    let at = |pc: &Piece, t: f64| unit(crate::curve::piece_deriv(pc, t));
    let turns = |pc: &Piece, n: usize| {
        let ts: Vec<Vec3> = (0..=n).map(|i| at(pc, i as f64 / n as f64)).collect();
        ts.windows(2).any(|w| dot(w[0], w[1]) < most - 1e-9)
    };
    pieces
        .iter()
        .zip(steps)
        .map(|(pc, &n)| {
            // a turn with no speed stays a sharp one, so the count has an end
            (0..6).map(|k| n << k).find(|&n| !turns(pc, n)).unwrap_or(n << 6)
        })
        .collect()
}

/// The curvature vector of a piece: `κ` times the direction to the centre of the turn.
fn curvature(pc: &Piece, t: f64) -> Vec3 {
    let p2: Vec3 = match pc {
        Piece::Line { .. } => return [0.0; 3],
        Piece::Arc { center, a0, a1, .. } => {
            muls(sub(*center, crate::curve::piece_point(pc, t)), (a1 - a0) * (a1 - a0))
        }
        Piece::QuadBez { p0, p1, p2 } => std::array::from_fn(|k| 2.0 * (p2[k] - 2.0 * p1[k] + p0[k])),
        Piece::Cubic { c2, c3, .. } => std::array::from_fn(|k| 2.0 * c2[k] + 6.0 * c3[k] * t),
    };
    let p1 = crate::curve::piece_deriv(pc, t);
    let v2 = dot(p1, p1);
    if v2 <= 0.0 {
        return [0.0; 3];
    }
    muls(sub(p2, muls(p1, dot(p1, p2) / v2)), 1.0 / v2)
}

/// One step of the path: `C`, `T`, `X` and `Y` at its start.
#[derive(Clone, Copy, Debug)]
struct Station {
    s: f64,
    p: Vec3,
    t: Vec3,
    x: Vec3,
    y: Vec3,
}

/// The path of a bend, at the steps that a `sweep` along it takes.
#[derive(Debug)]
pub struct Rail {
    at: Vec<Station>,
    /// The stations where the path has a corner.
    corners: Vec<usize>,
    /// The curvature of the path at five places of each step.
    bow: Vec<[Vec3; 5]>,
    closed: bool,
}

/// The exact length of the path.
pub fn length(path: &[Piece]) -> f64 {
    crate::pathmath::neumaier_sum(path.iter().map(crate::curve::piece_length))
}

impl Rail {
    /// The path of a `Geo::Bend`, at the steps of its mesh (`bent.py::rail`).
    pub fn of(g: &Geo) -> Result<Rail, String> {
        let Geo::Bend { path, up, .. } = g else { return Err("a `bend` has a path".into()) };
        let steps: Vec<usize> = path.iter().map(crate::curve::canonical_steps).collect();
        Rail::new(path, &fine(path, &steps, crate::detail::step_cos()), *up)
    }

    /// The path at `steps[i]` steps for the piece `i`.
    pub fn new(path: &[Piece], steps: &[usize], up: Option<Vec3>) -> Result<Rail, String> {
        if path.is_empty() || length(path) <= 0.0 {
            return Err("E-ARG: the path of a `bend` has no length".into());
        }
        let mut pts = crate::curve::sample_steps(path, steps);
        let mut sides = crate::shade::path_sides_at(path, &pts, steps);
        let mut s = vec![0.0];
        for (pc, &n) in path.iter().zip(steps) {
            let from = s[s.len() - 1];
            s.extend((1..=n).map(|i| from + crate::curve::piece_partial_length(pc, i as f64 / n as f64)));
        }
        let mut bow: Vec<[Vec3; 5]> = path
            .iter()
            .zip(steps)
            .flat_map(|(pc, &n)| (0..n).map(move |i| (pc, i, n)))
            .map(|(pc, i, n)| std::array::from_fn(|q| curvature(pc, (i as f64 + q as f64 / 4.0) / n as f64)))
            .collect();
        // two equal points of a `catmull` make steps with no length
        let least = 1e-3 * ON * s[s.len() - 1];
        for i in (1..s.len()).rev() {
            if s[i] - s[i - 1] <= least {
                s.remove(i);
                pts.remove(i);
                sides.remove(i - 1);
                bow.remove(i - 1);
            }
        }
        let last = pts.len() - 1;
        let frames = frame_law::rail_frames(&pts, [Some(sides[0].0), Some(sides[last - 1].1)], up, &[]);
        let mut corners = Vec::new();
        let at: Vec<Station> = (0..=last)
            .map(|i| {
                let (a, b) = (sides[i.max(1) - 1].1, sides[i.min(last - 1)].0);
                let t = match i {
                    0 => b,
                    _ if i == last => a,
                    _ => {
                        if !crate::shade::smooth_join(a, b) {
                            corners.push(i);
                        }
                        unit(add(a, b))
                    }
                };
                let x = match up.and_then(|up| axes_up(t, up)) {
                    Some((x, _)) => x,
                    None => posed(frames[i].1, t),
                };
                Station { s: s[i], p: pts[i], t, x, y: cross(t, x) }
            })
            .collect();
        Ok(Rail { at, corners, bow, closed: frame_law::is_loop(&pts) })
    }

    pub fn length(&self) -> f64 {
        self.at[self.at.len() - 1].s
    }

    /// A box around the box `lo` to `hi` after the bend, with `x = 0` at the length `x0`.
    pub fn bounds(&self, lo: Vec3, hi: Vec3, x0: f64) -> (Vec3, Vec3) {
        let (from, to) = (lo[0] + x0, hi[0] + x0);
        let inside = self.at.iter().map(|a| a.s).filter(|s| *s > from && *s < to);
        let mut out = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for s in [from, to].into_iter().chain(inside) {
            for (y, z) in [(lo[1], lo[2]), (hi[1], lo[2]), (hi[1], hi[2]), (lo[1], hi[2])] {
                let p = self.map(self.step(s), s, y, z).0;
                for (k, x) in p.into_iter().enumerate() {
                    out.0[k] = out.0[k].min(x);
                    out.1[k] = out.1[k].max(x);
                }
            }
        }
        out
    }

    /// The step that holds `s`: 0 is before the path, and `at.len()` after it.
    fn step(&self, s: f64) -> usize {
        self.at.partition_point(|a| a.s <= s)
    }

    /// `B` in the step `k`, and its derivative along the path.
    fn map(&self, k: usize, s: f64, y: f64, z: f64) -> (Vec3, [Vec3; 3]) {
        let n = self.at.len();
        if k == 0 || k == n {
            let a = &self.at[k.min(n - 1)];
            let p = add(add(a.p, muls(a.t, s - a.s)), add(muls(a.x, y), muls(a.y, z)));
            return (p, [a.t, a.x, a.y]);
        }
        let (a, b) = (&self.at[k - 1], &self.at[k]);
        let f = (s - a.s) / (b.s - a.s);
        let mix = |u: Vec3, v: Vec3| add(muls(u, 1.0 - f), muls(v, f));
        let ring = |c: &Station| add(c.p, add(muls(c.x, y), muls(c.y, z)));
        let d = 1.0 / (b.s - a.s);
        let turn = add(muls(sub(b.x, a.x), y * d), muls(sub(b.y, a.y), z * d));
        (mix(ring(a), ring(b)), [add(unit(mix(a.t, b.t)), turn), unit(mix(a.x, b.x)), unit(mix(a.y, b.y))])
    }

    /// The part of its length that the solid keeps at the length `s` and the place `(y, z)` of the
    /// step `k`, and the curvature there.
    fn kept(&self, k: usize, s: f64, y: f64, z: f64) -> (f64, f64) {
        let (a, b) = (&self.at[k - 1], &self.at[k]);
        let f = ((s - a.s) / (b.s - a.s)).clamp(0.0, 1.0);
        let off = |c: &Station| add(muls(c.x, y), muls(c.y, z));
        let q = (4.0 * f).min(3.0).floor();
        let (bow, g) = (&self.bow[k - 1], 4.0 * f - q);
        let bow = add(muls(bow[q as usize], 1.0 - g), muls(bow[q as usize + 1], g));
        (1.0 - dot(bow, add(muls(off(a), 1.0 - f), muls(off(b), f))), len(bow))
    }
}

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

/// Bend the triangles `tris` with the corner normals `normals`. `x = 0` lies at the length `x0`.
pub fn bend(
    pos: &[Vec3],
    tris: &[[u32; 3]],
    normals: &[[Vec3; 3]],
    rail: &Rail,
    x0: f64,
) -> Result<Bent, String> {
    let (n, total) = (rail.at.len(), rail.length());
    let on = ON * total;
    // the length on the path of each point; a point on a plane takes its exact place
    let mut s: Vec<f64> = pos
        .iter()
        .map(|p| {
            let s = p[0] + x0;
            let k = rail.step(s);
            [k.max(1) - 1, k.min(n - 1)]
                .into_iter()
                .map(|i| rail.at[i].s)
                .find(|a| (a - s).abs() <= on)
                .unwrap_or(s)
        })
        .collect();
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
        let (a, b) = t.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(s[v as usize]), b.max(s[v as usize]))
        });
        // the steps that the triangle has an inside in; a triangle in a plane takes the one after it
        let first = rail.step(a);
        let last = rail.at.partition_point(|q| q.s < b).max(first);
        for k in first..=last {
            let from = if k > first { rail.at[k - 1].s } else { f64::NEG_INFINITY };
            let to = if k < last { rail.at[k].s } else { f64::INFINITY };
            // the corners of the piece between the two planes: the point and its normal
            let mut loop_: Vec<(u32, Vec3)> = Vec::with_capacity(5);
            for c in 0..3 {
                let (v, w) = (t[c], t[(c + 1) % 3]);
                let (sv, sw) = (s[v as usize], s[w as usize]);
                if sv >= from && sv <= to {
                    loop_.push((v, normals[i][c]));
                }
                let mut planes = [(from, k.wrapping_sub(1)), (to, k)];
                if sw < sv {
                    planes.reverse();
                }
                for (at, plane) in planes {
                    if (sv < at) == (sw < at) || sv == at || sw == at {
                        continue;
                    }
                    let q = *cuts.entry((v.min(w), v.max(w), plane)).or_insert_with(|| {
                        let (p, q) = (v.min(w) as usize, v.max(w) as usize);
                        let f = (at - s[p]) / (s[q] - s[p]);
                        let (p, q) = (pos[p], pos[q]);
                        out.straight.push([at - x0, p[1] + (q[1] - p[1]) * f, p[2] + (q[2] - p[2]) * f]);
                        s.push(at);
                        (out.straight.len() - 1) as u32
                    });
                    let f = (at - sv) / (sw - sv);
                    let (p, r) = (normals[i][c], normals[i][(c + 1) % 3]);
                    loop_.push((q, unit(add(muls(p, 1.0 - f), muls(r, f)))));
                }
            }
            for j in 2..loop_.len() {
                let c = [loop_[0], loop_[j - 1], loop_[j]];
                out.tris.push(c.map(|c| c.0));
                out.normals.push(c.map(|c| c.1));
                out.from.push(i as u32);
                out.step.push(k as u32);
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bend_crosses as crosses, Mesh};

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
