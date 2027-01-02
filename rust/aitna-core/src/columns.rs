//! The exact extent of a boolean of columns: solids that all stand on one axis.
//!
//! A drilled plate, an inlay and a frame are booleans of extrusions, cylinders and boxes along one
//! axis `a`. Between two heights where no cap lies, the section across `a` is one flat boolean. So
//! `max d·x` is the greatest over these slabs of a flat problem and of the two heights.
//!
//! In the flat problem, a linear function takes its maximum on the border of the region. That
//! point is an end or a stationary point of a piece of an outline, or a place where two outlines
//! cross. [`farthest`] lists all of them, and takes the farthest one that touches the region. The
//! region has a point next to `p` exactly when one of the sectors between the borders at `p` is
//! inside ([`touches`]). Two borders that leave `p` in the same direction give no sector to
//! probe, and the answer is then no proof.
//!
//! The Python twin is `aitna/bpy/columns.py`.

use crate::curve;
use crate::geo::{Geo, Piece};
use crate::geom::as_mat4;
use crate::mat4::{Mat4, Vec3};
use crate::outlines::{columns_of, cross, dot, facing, is_flat, len, outline};

/// Two directions are one when the sine between them is smaller.
const SAME: f64 = 1e-9;
/// The least angle of a sector that a probe can hit.
const NARROW: f64 = 1e-4;
/// The distance of a probe from its point, as a part of the size.
const PROBE: f64 = 1e-6;
/// The most pairs of pieces that one flat problem compares.
const PAIRS: usize = 200_000;

type P2 = [f64; 2];

struct Column {
    pieces: Vec<Flat>,
    lo: f64,
    hi: f64,
}

/// A piece of an outline, in the plane across the axis.
struct Flat {
    pc: Piece,
    lo: P2,
    hi: P2,
}

enum Tree {
    Leaf(Column),
    Union(Vec<Tree>),
    Diff(Box<Tree>, Box<Tree>),
    Meet(Box<Tree>, Box<Tree>),
}

struct Axes {
    a: Vec3,
    u: Vec3,
    v: Vec3,
}

fn det(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn norm(a: P2) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

impl Axes {
    fn of(a: Vec3) -> Axes {
        let n = len(a);
        let a = a.map(|x| x / n);
        let k = if a[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = cross(a, k);
        let m = len(u);
        let u = u.map(|x| x / m);
        Axes { a, u, v: cross(a, u) }
    }
    fn flat(&self, p: Vec3) -> P2 {
        [dot(p, self.u), dot(p, self.v)]
    }
}

/// The axes that the first column of `g` can stand on. A box has three.
fn axes(g: &Geo, m: &Mat4, out: &mut Vec<Vec3>) {
    match g {
        Geo::Xf { mat, child: Some(c), .. } => axes(c, &m.matmul(&as_mat4(mat)), out),
        Geo::Op { a: Some(a), b: Some(b), .. } => {
            axes(a, m, out);
            axes(b, m, out);
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. } => items.iter().for_each(|i| axes(i, m, out)),
        _ => {
            let rises: Vec<Vec3> = match g {
                Geo::Extrude { profile: Some(p), .. } if is_flat(p) => facing(p).into_iter().collect(),
                _ => columns_of(g).into_iter().map(|(_, rise)| rise).collect(),
            };
            for rise in rises {
                let o = m.xform_point([0.0; 3]);
                let e = m.xform_point(rise);
                let a = [e[0] - o[0], e[1] - o[1], e[2] - o[2]];
                let n = len(a);
                let new = |b: &Vec3| len(cross(*b, a)) > SAME * n * len(*b);
                if n > 0.0 && out.iter().all(new) {
                    out.push(a);
                }
            }
        }
    }
}

fn tree(g: &Geo, m: &Mat4, x: &Axes) -> Option<Tree> {
    Some(match g {
        Geo::Xf { mat, child: Some(c), .. } => tree(c, &m.matmul(&as_mat4(mat)), x)?,
        Geo::Op { op, a: Some(a), b: Some(b) } => {
            let (a, b) = (tree(a, m, x)?, tree(b, m, x)?);
            match op.as_str() {
                "diff" => Tree::Diff(a.into(), b.into()),
                "intersect" => Tree::Meet(a.into(), b.into()),
                _ => Tree::Union(vec![a, b]),
            }
        }
        Geo::Group { items, .. } => Tree::Union(items.iter().map(|i| tree(i, m, x)).collect::<Option<_>>()?),
        Geo::Weld { items, fillet } if *fillet <= 0.0 => {
            Tree::Union(items.iter().map(|i| tree(i, m, x)).collect::<Option<_>>()?)
        }
        Geo::Extrude { profile: Some(p), height, .. } if is_flat(p) => {
            let rise = up(facing(p)?.map(|c| c * height), m, x)?;
            region(p, m, rise, x)?
        }
        _ => {
            let (pieces, rise) =
                columns_of(g).into_iter().find_map(|(pieces, rise)| Some((pieces, up(rise, m, x)?)))?;
            column(curve::transform_pieces(&pieces, m), rise, x)?
        }
    })
}

/// The height of `rise` along the axis, when it is parallel to it.
fn up(rise: Vec3, m: &Mat4, x: &Axes) -> Option<f64> {
    let r = m.xform_dir(rise, crate::mat4::DirLaw::Vector);
    (len(cross(r, x.a)) <= SAME * len(r)).then(|| dot(r, x.a))
}

/// The columns on a flat region.
fn region(g: &Geo, m: &Mat4, rise: f64, x: &Axes) -> Option<Tree> {
    let all = |items: &[Geo]| items.iter().map(|i| region(i, m, rise, x)).collect::<Option<_>>().map(Tree::Union);
    match g {
        Geo::Xf { mat, child: Some(c), .. } => region(c, &m.matmul(&as_mat4(mat)), rise, x),
        Geo::Op { op, a: Some(a), b: Some(b) } => {
            let (a, b) = (region(a, m, rise, x)?, region(b, m, rise, x)?);
            Some(match op.as_str() {
                "diff" => Tree::Diff(a.into(), b.into()),
                "intersect" => Tree::Meet(a.into(), b.into()),
                _ => Tree::Union(vec![a, b]),
            })
        }
        Geo::Group { items, .. } => all(items),
        Geo::Weld { items, fillet } if *fillet <= 0.0 => all(items),
        _ => {
            let (pieces, at) = outline(g)?;
            column(curve::transform_pieces(&pieces, &m.matmul(&at)), rise, x)
        }
    }
}

fn column(pieces: Vec<Piece>, rise: f64, x: &Axes) -> Option<Tree> {
    // the caps lie across the axis
    let z0 = dot(curve::piece_start(&pieces[0]), x.a);
    let pieces: Vec<Flat> = pieces
        .into_iter()
        .map(|pc| {
            let (u, v) = (curve::piece_linear_range(&pc, x.u, 0.0), curve::piece_linear_range(&pc, x.v, 0.0));
            Flat { pc, lo: [u.0, v.0], hi: [u.1, v.1] }
        })
        .collect();
    let size = pieces.iter().fold(rise.abs(), |s, p| s.max(p.hi[0] - p.lo[0]).max(p.hi[1] - p.lo[1]));
    for p in &pieces {
        let (lo, hi) = curve::piece_linear_range(&p.pc, x.a, -z0);
        if lo.abs().max(hi.abs()) > SAME * size {
            return None;
        }
    }
    Some(Tree::Leaf(Column { pieces, lo: z0.min(z0 + rise), hi: z0.max(z0 + rise) }))
}

impl Tree {
    fn leaves<'t>(&'t self, out: &mut Vec<&'t Column>) {
        match self {
            Tree::Leaf(c) => out.push(c),
            Tree::Union(all) => all.iter().for_each(|t| t.leaves(out)),
            Tree::Diff(a, b) | Tree::Meet(a, b) => {
                a.leaves(out);
                b.leaves(out);
            }
        }
    }

    /// Is the point at `q`, in the height `z`, inside?
    fn holds(&self, q: P2, z: f64, x: &Axes) -> bool {
        match self {
            Tree::Leaf(c) => c.lo < z && z < c.hi && inside(&c.pieces, q, x),
            Tree::Union(all) => all.iter().any(|t| t.holds(q, z, x)),
            Tree::Diff(a, b) => a.holds(q, z, x) && !b.holds(q, z, x),
            Tree::Meet(a, b) => a.holds(q, z, x) && b.holds(q, z, x),
        }
    }
}

/// Even-odd over a ray to `+u`, with the exact crossing of each piece.
fn inside(pieces: &[Flat], q: P2, x: &Axes) -> bool {
    let mut odd = false;
    for p in pieces {
        if p.hi[0] < q[0] || p.lo[1] > q[1] || p.hi[1] < q[1] {
            continue;
        }
        let mut ts = curve::piece_stationary(&p.pc, x.v);
        ts.extend([0.0, 1.0]);
        ts.sort_by(f64::total_cmp);
        for w in ts.windows(2) {
            let f = |t: f64| dot(curve::piece_point(&p.pc, t), x.v) > q[1];
            let (mut a, mut b) = (w[0], w[1]);
            let up = f(a);
            if up == f(b) {
                continue;
            }
            for _ in 0..60 {
                let m = 0.5 * (a + b);
                if f(m) == up { a = m } else { b = m }
            }
            if dot(curve::piece_point(&p.pc, 0.5 * (a + b)), x.u) > q[0] {
                odd = !odd;
            }
        }
    }
    odd
}

/// The same curve, in one direction or the other. Its ends are in the list already.
fn same_curve(p: &Piece, q: &Piece, size: f64) -> bool {
    let near = |a: Vec3, b: Vec3| len([a[0] - b[0], a[1] - b[1], a[2] - b[2]]) <= SAME * size;
    match (p, q) {
        (Piece::Line { a, b }, Piece::Line { a: c, b: d }) => {
            let e = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let f = [d[0] - c[0], d[1] - c[1], d[2] - c[2]];
            let g = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            len(cross(e, f)) <= SAME * len(e) * len(f) && len(cross(e, g)) <= SAME * size * len(e)
        }
        (Piece::Arc { center: c, radius: r, u, v, .. }, Piece::Arc { center: d, radius: s, u: w, v: y, .. }) => {
            let round = |u: &Vec3, v: &Vec3| dot(*u, *v).abs() <= SAME && (len(*u) - len(*v)).abs() <= SAME;
            near(*c, *d) && (r * len(*u) - s * len(*w)).abs() <= SAME * size && round(u, v) && round(w, y)
        }
        _ => {
            let at = |t: f64| (curve::piece_point(p, t), curve::piece_point(q, t), curve::piece_point(q, 1.0 - t));
            let ts = [0.0, 0.3, 0.7, 1.0];
            ts.iter().all(|t| near(at(*t).0, at(*t).1)) || ts.iter().all(|t| near(at(*t).0, at(*t).2))
        }
    }
}

/// The parameters of `p` where `p` and `q` cross. `None` when there are too many places to look.
fn meets(p: &Flat, q: &Flat, x: &Axes, size: f64) -> Option<Vec<f64>> {
    let tiny = SAME * size;
    let apart = |a: &Flat, b: &Flat| (0..2).any(|k| a.lo[k] > b.hi[k] + tiny || b.lo[k] > a.hi[k] + tiny);
    if apart(p, q) || same_curve(&p.pc, &q.pc, size) {
        return Some(Vec::new());
    }
    let mut out: Vec<f64> = Vec::new();
    let mut work = vec![((0.0, 1.0), (0.0, 1.0))];
    let mut steps = 0;
    while let Some(((a, b), (c, d))) = work.pop() {
        steps += 1;
        if steps > 4000 {
            return None;
        }
        // the chord of a part, and how far the curve can be from it
        let part = |f: &Flat, s: f64, e: f64| {
            let at = |t: f64| x.flat(curve::piece_point(&f.pc, t));
            let (i, j) = (at(s), at(e));
            let bend = if matches!(f.pc, Piece::Line { .. }) {
                0.0
            } else {
                (1..4).fold(0.0f64, |m, k| {
                    let t = k as f64 / 4.0;
                    let q = at(s + (e - s) * t);
                    m.max(norm([q[0] - i[0] - (j[0] - i[0]) * t, q[1] - i[1] - (j[1] - i[1]) * t]))
                }) * 2.0
            };
            (i, j, bend)
        };
        let (p0, p1, pb) = part(p, a, b);
        let (q0, q1, qb) = part(q, c, d);
        let r = pb + qb + tiny;
        if (0..2).any(|k| p0[k].min(p1[k]) > q0[k].max(q1[k]) + r || q0[k].min(q1[k]) > p0[k].max(p1[k]) + r) {
            continue;
        }
        let (e, f) = ([p1[0] - p0[0], p1[1] - p0[1]], [q1[0] - q0[0], q1[1] - q0[1]]);
        let w = [q0[0] - p0[0], q0[1] - p0[1]];
        let den = det(e, f);
        // each corner of one chord on one side of the other
        let off = |o: P2, n: P2, g: P2, h: P2| {
            let s = |z: P2| det(n, [z[0] - o[0], z[1] - o[1]]) / norm(n);
            norm(n) > 0.0 && (s(g).min(s(h)) > r || s(g).max(s(h)) < -r)
        };
        if off(p0, e, q0, q1) || off(q0, f, p0, p1) {
            continue;
        }
        let flat = pb <= 1e-3 * norm(e) && qb <= 1e-3 * norm(f);
        let steep = den.abs() > 0.05 * norm(e) * norm(f);
        if flat && (steep || (pb == 0.0 && qb == 0.0)) {
            if den.abs() <= SAME * norm(e) * norm(f) {
                continue; // parallel lines
            }
            let (mut t, mut s) = (a + (b - a) * det(w, f) / den, c + (d - c) * det(w, e) / den);
            for _ in 0..12 {
                let (i, j) = (x.flat(curve::piece_point(&p.pc, t)), x.flat(curve::piece_point(&q.pc, s)));
                let (g, h) = (x.flat(curve::piece_deriv(&p.pc, t)), x.flat(curve::piece_deriv(&q.pc, s)));
                let (w, k) = ([j[0] - i[0], j[1] - i[1]], det(g, h));
                if k == 0.0 {
                    break;
                }
                let (dt, ds) = (det(w, h) / k, det(w, g) / k);
                t += dt;
                s += ds;
                if dt.abs() + ds.abs() < 1e-16 {
                    break;
                }
            }
            let far = |t: f64, a: f64, b: f64| t < a - 0.01 * (b - a) || t > b + 0.01 * (b - a);
            if !far(t, a, b) && !far(s, c, d) {
                let t = t.clamp(0.0, 1.0);
                if out.iter().all(|o| (o - t).abs() > 1e-12) {
                    out.push(t);
                }
            }
            continue;
        }
        if b - a < 1e-7 && d - c < 1e-7 {
            out.push(0.5 * (a + b));
            continue;
        }
        let (m, n) = (0.5 * (a + b), 0.5 * (c + d));
        if matches!(p.pc, Piece::Line { .. }) && d - c > 1e-7 {
            work.extend([((a, b), (c, n)), ((a, b), (n, d))]);
        } else if matches!(q.pc, Piece::Line { .. }) && b - a > 1e-7 {
            work.extend([((a, m), (c, d)), ((m, b), (c, d))]);
        } else {
            work.extend([((a, m), (c, n)), ((a, m), (n, d)), ((m, b), (c, n)), ((m, b), (n, d))]);
        }
    }
    Some(out)
}

/// Has the region at the height `z` a point next to `p`? `None` is no proof.
fn touches(t: &Tree, all: &[&Flat], p: P2, z: f64, size: f64, x: &Axes) -> Option<bool> {
    let near = 1e-8 * size;
    let mut dirs: Vec<(f64, usize)> = Vec::new();
    for (k, f) in all.iter().enumerate() {
        if (0..2).any(|i| p[i] < f.lo[i] - near || p[i] > f.hi[i] + near) {
            continue;
        }
        let Some(s) = nearest(f, p, near, x) else { continue };
        let g = x.flat(curve::piece_deriv(&f.pc, s));
        let step = near / norm(g).max(f64::MIN_POSITIVE);
        // a whole circle starts and ends at `p`, so it leaves `p` two times there
        let ends = [0.0, 1.0].map(|t| x.flat(curve::piece_point(&f.pc, t)));
        let seam = ends.iter().all(|q| norm([q[0] - p[0], q[1] - p[1]]) <= near);
        let g = |t: f64| if seam { x.flat(curve::piece_deriv(&f.pc, t)) } else { g };
        if seam || s < 1.0 - step {
            let g = g(0.0);
            dirs.push((libm::atan2(g[1], g[0]), k));
        }
        if seam || s > step {
            let g = g(1.0);
            dirs.push((libm::atan2(-g[1], -g[0]), k));
        }
    }
    dirs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let hit = |a: f64| t.holds([p[0] + PROBE * size * libm::cos(a), p[1] + PROBE * size * libm::sin(a)], z, x);
    if dirs.is_empty() {
        return Some(hit(0.0));
    }
    let mut narrow = false;
    for (i, (a, k)) in dirs.iter().enumerate() {
        let (b, l) = if i + 1 < dirs.len() { dirs[i + 1] } else { (dirs[0].0 + std::f64::consts::TAU, dirs[0].1) };
        if b - a > NARROW {
            if hit(0.5 * (a + b)) {
                return Some(true);
            }
        } else {
            narrow |= *k != l && !same_curve(&all[*k].pc, &all[l].pc, size);
        }
    }
    if narrow { None } else { Some(false) }
}

/// The parameter of the point of `f` at `p`, when it is closer than `near`.
fn nearest(f: &Flat, p: P2, near: f64, x: &Axes) -> Option<f64> {
    let d = |t: f64| {
        let q = x.flat(curve::piece_point(&f.pc, t));
        norm([q[0] - p[0], q[1] - p[1]])
    };
    let n = if matches!(f.pc, Piece::Line { .. }) { 1 } else { 32 };
    let best = (0..=n).min_by(|a, b| d(*a as f64 / n as f64).total_cmp(&d(*b as f64 / n as f64)))?;
    let mut t = best as f64 / n as f64;
    for _ in 0..12 {
        let (q, g) = (x.flat(curve::piece_point(&f.pc, t)), x.flat(curve::piece_deriv(&f.pc, t)));
        let k = g[0] * g[0] + g[1] * g[1];
        if k == 0.0 {
            break;
        }
        let next = (t + ((p[0] - q[0]) * g[0] + (p[1] - q[1]) * g[1]) / k).clamp(0.0, 1.0);
        if (next - t).abs() < 1e-15 {
            break;
        }
        t = next;
    }
    (d(t) <= near).then_some(t)
}

/// The points of `g` that are farthest along `d`. The outer `None` is no proof, the inner one an
/// empty shape.
pub fn farthest(g: &Geo, d: Vec3) -> Option<Option<(f64, Vec<Vec3>)>> {
    let mut found = Vec::new();
    axes(g, &Mat4::IDENT, &mut found);
    found.iter().take(6).find_map(|a| along(g, d, &Axes::of(*a)))
}

fn along(g: &Geo, d: Vec3, x: &Axes) -> Option<Option<(f64, Vec<Vec3>)>> {
    let t = tree(g, &Mat4::IDENT, x)?;
    let mut leaves = Vec::new();
    t.leaves(&mut leaves);
    let mut zs: Vec<f64> = leaves.iter().flat_map(|c| [c.lo, c.hi]).collect();
    zs.sort_by(f64::total_cmp);
    let span = |k: usize| {
        let f = |w: &dyn Fn(&Flat) -> f64, big: bool| {
            let all = leaves.iter().flat_map(|c| &c.pieces).map(w);
            if big { all.fold(f64::NEG_INFINITY, f64::max) } else { all.fold(f64::INFINITY, f64::min) }
        };
        f(&|p| p.hi[k], true) - f(&|p| p.lo[k], false)
    };
    let size = span(0).max(span(1)).max(zs.last()? - zs.first()?);
    let (e, rise) = (x.flat(d), dot(d, x.a));
    let n = [0, 1, 2].map(|i| e[0] * x.u[i] + e[1] * x.v[i]);
    let mut best: Option<(f64, Vec<Vec3>)> = None;
    let mut doubt = f64::NEG_INFINITY;
    // the slab that reaches the farthest first
    let mut slabs: Vec<(f64, f64)> =
        zs.windows(2).filter(|w| w[1] - w[0] > SAME * size).map(|w| (w[0], w[1])).collect();
    slabs.sort_by(|a, b| (b.1 * rise).max(b.0 * rise).total_cmp(&(a.1 * rise).max(a.0 * rise)));
    for (lo, hi) in slabs {
        let z = 0.5 * (lo + hi);
        let here: Vec<&Flat> = leaves.iter().filter(|c| c.lo < z && z < c.hi).flat_map(|c| &c.pieces).collect();
        let up = (hi * rise).max(lo * rise);
        let mut spots: Vec<(f64, P2)> = Vec::new();
        let mut put = |pc: &Piece, t: f64| {
            let q = x.flat(curve::piece_point(pc, t));
            spots.push((q[0] * e[0] + q[1] * e[1] + up, q));
        };
        for f in &here {
            put(&f.pc, 0.0);
            put(&f.pc, 1.0);
            curve::piece_stationary(&f.pc, n).into_iter().for_each(|t| put(&f.pc, t));
        }
        if here.len() * here.len() / 2 > PAIRS {
            return None;
        }
        for (i, f) in here.iter().enumerate() {
            for g in &here[i + 1..] {
                meets(f, g, x, size)?.into_iter().for_each(|t| put(&f.pc, t));
            }
        }
        spots.sort_by(|a, b| b.0.total_cmp(&a.0));
        let level = 1e-10 * size * len(d);
        for (h, q) in spots {
            if best.as_ref().is_some_and(|b| h < b.0 - level) {
                break;
            }
            match touches(&t, &here, q, z, size, x) {
                None => doubt = doubt.max(h),
                Some(false) => {}
                Some(true) => {
                    let end = if hi * rise >= lo * rise { hi } else { lo };
                    let p = [0, 1, 2].map(|i| q[0] * x.u[i] + q[1] * x.v[i] + end * x.a[i]);
                    match &mut best {
                        Some(b) => {
                            b.0 = b.0.max(h);
                            b.1.push(p);
                        }
                        None => best = Some((h, vec![p])),
                    }
                }
            }
        }
    }
    let level = 1e-10 * size * len(d);
    if doubt > best.as_ref().map_or(f64::NEG_INFINITY, |b| b.0 + level) { None } else { Some(best) }
}
