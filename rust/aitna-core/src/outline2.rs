//! The shape of a charted mark: any flat region, as closed loops (op-sem §3.9). The port of
//! `aitna/bpy/outline2.py`, whose module text is the description of both. Each function has the
//! name of its counterpart there and the same arithmetic in the same order: the loops of a
//! decal are on the wire.

use crate::curve::{canonical_steps, sample_piece};
use crate::geo::{Geo, Piece};
use crate::hull;
use crate::loft;
use crate::mat4::{Mat4, Vec3};
use crate::relief::{self, P2};
use std::f64::consts::TAU;
use std::sync::Arc;

/// The steps of a whole turn in the outline of a decal.
const FINE: usize = 192;
/// The steps of a whole turn in a relief: the count of `realize`'s disc.
const COARSE: usize = 48;

const NO_OUTLINE: &str = "E-CAP: a mark needs a flat region with an exact outline: a `disc`, \
    `quad`, `ngon`, `polygon`, `annulus`, `sector` or `fill`, moved, turned, scaled or rounded, \
    or a `∪`, `∩`, `∖` or a group of these (§3.9)";
const OFF_PLANE: &str = "E-CAP: the shape of a mark lies in the plane z = 0, and `on <face>` \
    puts that plane on the face. Turn it with `rotz`, and move it in x and y only (§3.9)";
const EMPTY: &str =
    "E-CAP: the shape of this mark is empty, so there is nothing to put on the face (§3.9)";

/// Closed polygons. A point is inside when a ray from it crosses them an odd number of times.
pub type Loops = Vec<Vec<P2>>;

/// The footprint of a mark that is no `disc` and no `quad`.
#[derive(Debug, PartialEq)]
pub struct Region {
    /// The outline of a decal.
    pub loops: Loops,
    /// The outline of a relief.
    pub coarse: Loops,
    pub hw: f64,
    pub hh: f64,
}

/// What [`profile`] reads from a flat region.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Disc { r: f64 },
    Quad { w: f64, h: f64 },
    Region(Arc<Region>),
}

/// The region as a tree over contours, each an index into the list of them.
enum Tree {
    Leaf(usize),
    Op(&'static str, Vec<Tree>),
}

fn steps(pc: &Piece, n: usize) -> usize {
    match pc {
        Piece::Arc { a0, a1, .. } => {
            ((n as f64 * (a1 - a0).abs() / TAU - 1e-9).ceil() as usize).max(1)
        }
        Piece::Line { .. } => canonical_steps(pc),
        _ => canonical_steps(pc) * (n / COARSE),
    }
}

/// Append the contours of `geo` to `out`, and give the tree of the region over them.
fn contours(geo: &Geo, mat: &Mat4, n: usize, out: &mut Loops) -> Result<Tree, &'static str> {
    let all = |items: &[Geo], out: &mut Loops| {
        items.iter().map(|g| contours(g, mat, n, out)).collect::<Result<Vec<_>, _>>()
    };
    let pts: Vec<Vec3> = match geo {
        Geo::Xf { mat: m, child: Some(c), .. } => {
            return contours(c, &mat.matmul(&crate::chart::as_mat4(m)), n, out)
        }
        Geo::Op { op, a: Some(a), b: Some(b) } => {
            let op = match op.as_str() {
                "union" => "union",
                "diff" => "diff",
                _ => "intersect",
            };
            let first = contours(a, mat, n, out)?;
            return Ok(Tree::Op(op, vec![first, contours(b, mat, n, out)?]));
        }
        Geo::Group { items, .. } => return Ok(Tree::Op("union", all(items, out)?)),
        Geo::Weld { items, fillet } if *fillet == 0.0 => {
            return Ok(Tree::Op("union", all(items, out)?))
        }
        Geo::Prim { kind, params, .. } if kind == "annulus" => {
            let rim = |k: &str| {
                let r = params.get(k).cloned().unwrap_or_default();
                Geo::Prim { kind: "disc".into(), params: serde_json::json!({ "r": r }), x: None }
            };
            let first = contours(&rim("outer"), mat, n, out)?;
            return Ok(Tree::Op("diff", vec![first, contours(&rim("inner"), mat, n, out)?]));
        }
        Geo::Hull { .. } => {
            let pts = hull::flat_points(geo).ok_or(NO_OUTLINE)?;
            let (dim, size, up) = hull::span(&pts);
            if dim != 2 {
                return Err(NO_OUTLINE);
            }
            let rim = hull::outline(&pts, up, size);
            rim.into_iter().map(|p| mat.xform_point(p)).collect()
        }
        _ => {
            let (pieces, m) = loft::section(geo).map_err(|_| NO_OUTLINE)?;
            let pieces = crate::curve::transform_pieces(&pieces, &mat.matmul(&m));
            let mut pts: Vec<Vec3> = Vec::new();
            for (j, pc) in pieces.iter().enumerate() {
                let s = sample_piece(pc, steps(pc, n));
                pts.extend(if j == 0 { &s[..] } else { &s[1..] });
            }
            pts.pop();
            pts.dedup();
            pts
        }
    };
    let size = pts.iter().fold(0.0_f64, |m, p| m.max(p[0].abs()).max(p[1].abs()));
    if pts.iter().any(|p| p[2].abs() > 1e-6 * size.max(1e-9)) {
        return Err(OFF_PLANE);
    }
    out.push(pts.into_iter().map(|p| (p[0], p[1])).collect());
    Ok(Tree::Leaf(out.len() - 1))
}

/// Is a cell in the region of `tree`? `inside[k]` says that contour `k` holds the cell.
fn holds(tree: &Tree, inside: &[bool]) -> bool {
    match tree {
        Tree::Leaf(k) => inside[*k],
        Tree::Op("union", ts) => ts.iter().any(|t| holds(t, inside)),
        Tree::Op("intersect", ts) => ts.iter().all(|t| holds(t, inside)),
        Tree::Op(_, ts) => holds(&ts[0], inside) && !ts[1..].iter().any(|t| holds(t, inside)),
    }
}

/// The closed loops of the flat region `geo`, with `n` steps for a whole turn.
fn loops(geo: &Geo, n: usize) -> Result<Loops, &'static str> {
    let mut cs = Vec::new();
    let tree = contours(geo, &Mat4::IDENT, n, &mut cs)?;
    if cs.len() == 1 {
        if relief::shoelace(&cs[0]) < 0.0 {
            cs[0].reverse();
        }
        return Ok(cs);
    }
    if cs.is_empty() {
        return Ok(cs);
    }
    Ok(relief::region_loops(&cs, |inside| holds(&tree, inside)))
}

/// `(dx, dy, turn)` when the matrix `m` moves and turns in the plane only.
fn rigid(m: &[f64; 16]) -> Option<[f64; 3]> {
    let (a, b, c, d) = (m[0], m[1], m[4], m[5]);
    let flat = [m[2], m[6], m[8], m[9], m[11], m[10] - 1.0];
    if (a - d).abs().max((b + c).abs()).max((a * a + c * c - 1.0).abs()) > 1e-9
        || flat.iter().any(|k| k.abs() > 1e-9)
    {
        return None;
    }
    let turn = if a == 1.0 && c == 0.0 { 0.0 } else { libm::atan2(c, a) };
    Some([m[3], m[7], turn])
}

/// `(shape, at)` of the flat region `geo`, or `None` when it is no flat region. `at = (dx, dy,
/// turn)` places the footprint in the frame of the mark.
pub fn profile(geo: &Geo) -> Result<Option<(Shape, [f64; 3])>, &'static str> {
    if !loft::is_region(geo) {
        return Ok(None);
    }
    let (mut base, mut mat) = (geo, Mat4::IDENT);
    while let Geo::Xf { mat: m, child: Some(c), .. } = base {
        mat = mat.matmul(&crate::chart::as_mat4(m));
        base = c;
    }
    let at = match rigid(&mat.m) {
        Some(at) => at,
        None => {
            base = geo;
            [0.0; 3]
        }
    };
    if let Geo::Prim { kind, params, .. } = base {
        let get = |k: &str| params.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
        match kind.as_str() {
            "disc" => return Ok(Some((Shape::Disc { r: get("r") }, at))),
            "quad" => return Ok(Some((Shape::Quad { w: get("w"), h: get("h") }, at))),
            _ => {}
        }
    }
    let fine = loops(base, FINE)?;
    if fine.is_empty() {
        return Err(EMPTY);
    }
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for p in fine.iter().flatten() {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    let (cx, cy) = (0.5 * (lo.0 + hi.0), 0.5 * (lo.1 + hi.1));
    let centred = |ls: Loops| -> Loops {
        ls.into_iter().map(|c| c.into_iter().map(|(x, y)| (x - cx, y - cy)).collect()).collect()
    };
    let region = Region {
        loops: centred(fine),
        coarse: centred(loops(base, COARSE)?),
        hw: 0.5 * (hi.0 - lo.0),
        hh: 0.5 * (hi.1 - lo.1),
    };
    let (cs, sn) = (libm::cos(at[2]), libm::sin(at[2]));
    let at = [at[0] + (cs * cx - sn * cy), at[1] + (sn * cx + cs * cy), at[2]];
    Ok(Some((Shape::Region(Arc::new(region)), at)))
}

/// The signed distance from `(x, y)` to the boundary of the region: positive inside.
pub fn distance(loops: &[Vec<P2>], x: f64, y: f64) -> f64 {
    let (mut best, mut odd) = (f64::INFINITY, false);
    for c in loops {
        let Some(&(mut ax, mut ay)) = c.last() else { continue };
        for &(bx, by) in c {
            let (dx, dy, px, py) = (bx - ax, by - ay, x - ax, y - ay);
            if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
                odd = !odd;
            }
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 { ((px * dx + py * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let (ex, ey) = (px - dx * t, py - dy * t);
            best = best.min(ex * ex + ey * ey);
            (ax, ay) = (bx, by);
        }
    }
    if odd { best.sqrt() } else { -best.sqrt() }
}
