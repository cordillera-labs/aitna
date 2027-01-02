//! The arrangement of marks that overlap on one face (op-sem §3.9): flat outlines go in, and closed meshes of the raised
//! and the cut regions come out. The port of `aitna/bpy/arrange.py`. It is pure arithmetic in two dimensions, with the
//! same operations in the same order, so the results have the same bytes.

use serde_json::Value;

use crate::vecnorm::sum as neumaier_sum;

/// Closed polygons. A point is inside when a ray from it crosses them an odd number of times.
pub type Loops = Vec<Vec<P2>>;

/// `_ROT0` — canonical frame rotation (kills vertical edges + duplicate x-events).
const ROT0: f64 = 0.2137948;
/// `_H_TOL_FRAC` — |H| below this fraction of the depth scale reads as flat.
const H_TOL_FRAC: f64 = 1e-7;

/// Python's builtin `round(x)` — round-half-to-EVEN (banker's), NOT `f64::round`
/// (which is round-half-AWAY). A single wrong weld/conform key silently changes the
/// arrangement (RESEARCH.md §3.9), so this is load-bearing.
fn py_round_i64(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Python's `round(x, ndigits)` — correctly-rounded decimal, round-half-to-even.
/// Rust's fixed-precision float formatting rounds half-to-even the same way CPython's
/// `double_round` (dtoa) does, so a format→parse round-trip reproduces it. Used only
/// as a SORT KEY component (`_fp_key`), so exact ordering — not the last ULP of the
/// value — is what must match.
fn py_round_dec(x: f64, nd: usize) -> f64 {
    format!("{:.*}", nd, x).parse::<f64>().unwrap()
}

/// A 2-D point (x, y).
pub type P2 = (f64, f64);
/// A 3-D proto-mesh point (x, y, z).
type P3 = (f64, f64, f64);
/// An arrangement segment: endpoints + owner footprint index.
type Seg = (P2, P2, usize);
/// A proto-mesh face: its polygon + its per-face source span (a `[l,c,el,ec]` Value).
pub type ProtoFace = (Vec<P3>, Value);

/// One input footprint to the arrangement: ONE convex polygon in the 2-D chart frame, or the
/// closed polygons of any region (`any`), which holds a point by the parity of the crossings.
#[derive(Clone, Debug)]
pub struct Fp2d {
    pub loops: Loops,
    pub any: bool,
    pub dz: f64,
    pub spans: Vec<Value>,
}

/// `_rot` (`arrange.py:39`).
fn rot(pts: &[P2], a: f64) -> Vec<P2> {
    let (c, s) = (libm::cos(a), libm::sin(a));
    pts.iter().map(|&(x, y)| (c * x - s * y, c * y + s * x)).collect()
}

/// `_shoelace` (`arrange.py:44`): explicit `s += …` running total → NAIVE fold
/// (NOT `neumaier_sum` — the reference uses an accumulator loop, not `sum()`).
pub(crate) fn shoelace(poly: &[P2]) -> f64 {
    let n = poly.len();
    let mut s = 0.0_f64;
    for i in 0..n {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % n];
        s += x0 * y1 - x1 * y0;
    }
    0.5 * s
}

/// `_area`: the area of a footprint. A hole runs against its outer loop, so it subtracts.
fn area_of(fp: &Fp2d) -> f64 {
    let mut a = 0.0;
    for poly in &fp.loops {
        a += shoelace(poly);
    }
    a.abs()
}

/// `_inside_loops`: is `p` inside an odd number of the closed polygons `loops`?
pub(crate) fn inside_loops(loops: &[Vec<P2>], p: P2) -> bool {
    let (px, py) = p;
    let mut odd = false;
    for poly in loops {
        let (mut x0, mut y0) = poly[poly.len() - 1];
        for &(x1, y1) in poly {
            if (y0 > py) != (y1 > py) && px < x0 + (py - y0) / (y1 - y0) * (x1 - x0) {
                odd = !odd;
            }
            (x0, y0) = (x1, y1);
        }
    }
    odd
}

/// `_inside_convex` (`arrange.py:53`).
fn inside_convex(poly: &[P2], p: P2, area_sign: f64) -> bool {
    let (px, py) = p;
    let n = poly.len();
    for i in 0..n {
        let (x0, y0) = poly[i];
        let (x1, y1) = poly[(i + 1) % n];
        let cr = (x1 - x0) * (py - y0) - (y1 - y0) * (px - x0);
        if cr * area_sign < 0.0 {
            return false;
        }
    }
    true
}

/// `_seg_x_range` (`arrange.py:66`).
fn seg_x_range(s: &Seg) -> (f64, f64) {
    (s.0 .0.min(s.1 .0), s.0 .0.max(s.1 .0))
}

/// `_y_at` (`arrange.py:70`): EXACT at endpoints (shared vertices produce identical
/// corner floats → coincident geometry is exact by construction, never welded after).
fn y_at(a: P2, b: P2, x: f64) -> f64 {
    let (x0, y0) = a;
    let (x1, y1) = b;
    if x == x0 {
        return y0;
    }
    if x == x1 {
        return y1;
    }
    let t = (x - x0) / (x1 - x0);
    y0 + t * (y1 - y0)
}

/// `_isect` (`arrange.py:80`): interior intersection params of two segments, or None.
fn isect(a: (P2, P2), b: (P2, P2), tol: f64) -> Option<(f64, f64)> {
    let ((ax0, ay0), (ax1, ay1)) = a;
    let ((bx0, by0), (bx1, by1)) = b;
    let (dax, day) = (ax1 - ax0, ay1 - ay0);
    let (dbx, dby) = (bx1 - bx0, by1 - by0);
    let den = dax * dby - day * dbx;
    if den.abs() < tol * tol {
        return None;
    }
    let ta = ((bx0 - ax0) * dby - (by0 - ay0) * dbx) / den;
    let tb = ((bx0 - ax0) * day - (by0 - ay0) * dax) / den;
    if (-1e-12..=1.0 + 1e-12).contains(&ta) && (-1e-12..=1.0 + 1e-12).contains(&tb) {
        return Some((ta.clamp(0.0, 1.0), tb.clamp(0.0, 1.0)));
    }
    None
}

/// `_Weld` (`arrange.py:98`): snap-weld nearby 2-D points to one canonical rep.
/// Grid keyed by banker's-rounded cell; first point seen at a cell is the rep, later
/// points within `tol` weld to a rep in the 3×3 neighbourhood (fixed probe order).
struct Weld {
    tol: f64,
    grid: std::collections::HashMap<(i64, i64), P2>,
}
impl Weld {
    fn new(tol: f64) -> Weld {
        Weld { tol, grid: std::collections::HashMap::new() }
    }
    fn get(&mut self, p: P2) -> P2 {
        let k = (py_round_i64(p.0 / self.tol), py_round_i64(p.1 / self.tol));
        const NB: [(i64, i64); 9] = [
            (0, 0), (1, 0), (-1, 0), (0, 1), (0, -1),
            (1, 1), (1, -1), (-1, 1), (-1, -1),
        ];
        for (dx, dy) in NB {
            if let Some(&q) = self.grid.get(&(k.0 + dx, k.1 + dy)) {
                if (q.0 - p.0).powi(2) + (q.1 - p.1).powi(2) <= self.tol * self.tol {
                    return q;
                }
            }
        }
        self.grid.insert(k, p);
        p
    }
}

/// `_split_segments` (`arrange.py:117`): footprint outlines → split, snap-welded
/// segments — every pairwise crossing becomes a shared vertex.
fn split_segments(fps: &[Fp2d], tol: f64, lines: &[Vec<P2>]) -> Vec<Seg> {
    let mut raw: Vec<(P2, P2, usize)> = Vec::new();
    for (ix, fp) in fps.iter().enumerate() {
        for poly in &fp.loops {
            for i in 0..poly.len() {
                raw.push((poly[i], poly[(i + 1) % poly.len()], ix));
            }
        }
    }
    // a line that divides cells and bounds no footprint
    raw.extend(lines.iter().map(|l| (l[0], l[1], usize::MAX)));
    let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); raw.len()];
    // from left to right, so that two edges that lie apart in x never meet here
    let span = |a: f64, b: f64| (a.min(b), a.max(b));
    let boxes: Vec<((f64, f64), (f64, f64))> =
        raw.iter().map(|(a, b, _)| (span(a.0, b.0), span(a.1, b.1))).collect();
    let mut by_x: Vec<usize> = (0..raw.len()).collect();
    by_x.sort_by(|&i, &j| boxes[i].0 .0.total_cmp(&boxes[j].0 .0));
    for (n, &i) in by_x.iter().enumerate() {
        for &j in &by_x[n + 1..] {
            let ((_, xi), yi) = boxes[i];
            let ((xj, _), yj) = boxes[j];
            if xj > xi + tol {
                break;
            }
            // one footprint does not cross itself, and the lines cross each other
            let same = raw[i].2 == raw[j].2 && raw[i].2 != usize::MAX;
            if same || yj.0 > yi.1 + tol || yi.0 > yj.1 + tol {
                continue;
            }
            let (k, m) = (i.min(j), i.max(j));
            if let Some(hit) = isect((raw[k].0, raw[k].1), (raw[m].0, raw[m].1), tol) {
                cuts[k].push(hit.0);
                cuts[m].push(hit.1);
            }
        }
    }
    let mut weld = Weld::new(tol);
    let mut segs: Vec<Seg> = Vec::new();
    for (idx, (a, b, ix)) in raw.iter().enumerate() {
        let mut ts = cuts[idx].clone();
        ts.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let mut pts: Vec<P2> = Vec::with_capacity(ts.len() + 2);
        pts.push(*a);
        for t in &ts {
            pts.push((a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)));
        }
        pts.push(*b);
        let pts: Vec<P2> = pts.into_iter().map(|p| weld.get(p)).collect();
        for k in 0..pts.len() - 1 {
            if pts[k] != pts[k + 1] {
                segs.push((pts[k], pts[k + 1], *ix));
            }
        }
    }
    segs
}

/// `_snap_events`: one x for vertices that are less than `thin` apart in x. The outlines of
/// regions have many vertices, and a slab between two that almost agree gives faces that are
/// thinner than the weld of [`conform`]. The two ends of one segment never take one x.
fn snap_events(segs: &mut [Seg], thin: f64) {
    use std::collections::{HashMap, HashSet};
    let key = |x: f64| (x + 0.0).to_bits();
    let mut joined: HashMap<u64, Vec<u64>> = HashMap::new();
    let mut events: Vec<f64> = Vec::new();
    for &(a, b, _) in segs.iter() {
        joined.entry(key(a.0)).or_default().push(key(b.0));
        joined.entry(key(b.0)).or_default().push(key(a.0));
        events.extend([a.0, b.0]);
    }
    events.sort_by(|a, b| a.partial_cmp(b).expect("finite outlines"));
    events.dedup();
    let mut to: HashMap<u64, f64> = HashMap::new();
    let (mut start, mut members) = (f64::NEG_INFINITY, HashSet::new());
    for x in events {
        if x - start > thin || joined[&key(x)].iter().any(|q| members.contains(q)) {
            start = x;
            members.clear();
        }
        to.insert(key(x), start);
        members.insert(key(x));
    }
    for (a, b, _) in segs {
        a.0 = to[&key(a.0)];
        b.0 = to[&key(b.0)];
    }
}

/// `_turn`: the canonical rotation that leaves no edge of `polys` vertical.
fn turn<'a>(polys: impl Iterator<Item = &'a Vec<P2>> + Clone, tol: f64) -> f64 {
    let mut rot_a = ROT0;
    for _ in 0..4 {
        let steep = polys.clone().any(|p| {
            let q = rot(p, rot_a);
            (0..q.len()).any(|i| (q[i].0 - q[(i + 1) % q.len()].0).abs() <= tol)
        });
        if !steep {
            break;
        }
        // Ten decimals, as the reference has. The std constant has other bits, and the
        // relief goldens hold the result of these.
        #[allow(clippy::approx_constant)]
        let phi = 1.6180339887;
        rot_a += ROT0 * phi;
    }
    rot_a
}

/// `region_loops`: the closed loops of the boundary of a region made from `contours`.
/// `holds(inside)` says if the region has the points that lie in exactly the contours that
/// `inside` marks. The region is on the LEFT of each loop, so a hole runs clockwise.
pub(crate) fn region_loops(contours: &[Vec<P2>], holds: impl Fn(&[bool]) -> bool) -> Loops {
    use std::collections::{HashMap, VecDeque};
    // a Python dict finds −0.0 under 0.0
    let key = |p: P2| ((p.0 + 0.0).to_bits(), (p.1 + 0.0).to_bits());
    let size = contours.iter().flatten().fold(0.0_f64, |m, p| m.max(p.0.abs().max(p.1.abs())));
    let scale = size * 2.0;
    let tol = 1e-7 * scale;
    let rot_a = turn(contours.iter(), tol);
    let turned: Vec<Vec<P2>> = contours.iter().map(|c| rot(c, rot_a)).collect();
    let mut own: HashMap<(u64, u64), P2> = HashMap::new();
    for (c, r) in contours.iter().zip(&turned) {
        for (p, q) in c.iter().zip(r) {
            own.entry(key(*q)).or_insert(*p);
        }
    }
    // each edge once, from its left end to its right end, with the contours that hold it: two
    // contours can run along each other
    let fps: Vec<Fp2d> = turned
        .into_iter()
        .map(|r| Fp2d { loops: vec![r], any: true, dz: 0.0, spans: vec![] })
        .collect();
    let mut edges: Vec<(P2, P2, Vec<usize>)> = Vec::new();
    let mut at: HashMap<[u64; 4], usize> = HashMap::new();
    for (a, b, ix) in split_segments(&fps, tol, &[]) {
        let (a, b) = if a.0 < b.0 { (a, b) } else { (b, a) };
        let ((ax, ay), (bx, by)) = (key(a), key(b));
        let k = *at.entry([ax, ay, bx, by]).or_insert_with(|| {
            edges.push((a, b, vec![]));
            edges.len() - 1
        });
        edges[k].2.push(ix);
    }
    let mut events: Vec<f64> = edges.iter().flat_map(|e| [e.0 .0, e.1 .0]).collect();
    events.sort_by(f64::total_cmp);
    events.dedup();
    edges.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
    // the sweep: in one slab the edges do not cross, so each one, from the lowest up, changes
    // the contours that hold the cell above it
    let (mut active, mut next): (Vec<usize>, usize) = (Vec::new(), 0);
    let mut ahead: HashMap<(u64, u64), VecDeque<P2>> = HashMap::new();
    let mut order: Vec<P2> = Vec::new();
    for w in events.windows(2) {
        let (x0, x1) = (w[0], w[1]);
        active.retain(|&e| edges[e].1 .0 > x0);
        while next < edges.len() && edges[next].0 .0 <= x0 {
            active.push(next);
            next += 1;
        }
        let xm = 0.5 * (x0 + x1);
        let y = |e: usize, x: f64| y_at(edges[e].0, edges[e].1, x);
        active.sort_by(|&i, &j| y(i, xm).total_cmp(&y(j, xm)));
        let (mut inside, mut below) = (vec![false; contours.len()], false);
        for &e in &active {
            for &ix in &edges[e].2 {
                inside[ix] = !inside[ix];
            }
            let above = holds(&inside);
            if above != below {
                let (a, b) = ((x0, y(e, x0)), (x1, y(e, x1)));
                let (p, q) = if above { (a, b) } else { (b, a) };
                ahead.entry(key(p)).or_default().push_back(q);
                order.push(p);
            }
            below = above;
        }
    }
    let un = -rot_a;
    let (cu, su) = (libm::cos(un), libm::sin(un));
    let mut out = Vec::new();
    for start in order {
        let (mut ring, mut p) = (Vec::new(), start);
        while let Some(q) = ahead.get_mut(&key(p)).and_then(VecDeque::pop_front) {
            ring.push(p);
            p = q;
        }
        let n = ring.len();
        let keep: Vec<P2> = (0..n)
            .filter(|&i| off_line(ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]) > 1e-3 * tol)
            .map(|i| ring[i])
            .collect();
        if keep.len() > 2 {
            let back = |q: P2| {
                let turned = (cu * q.0 - su * q.1, cu * q.1 + su * q.0);
                own.get(&key(q)).copied().unwrap_or(turned)
            };
            out.push(keep.into_iter().map(back).collect());
        }
    }
    out
}

/// `_off_line`: how far `p` is from the line through `a` and `b`.
fn off_line(a: P2, p: P2, b: P2) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let ln = (dx * dx + dy * dy).sqrt();
    if ln > 0.0 {
        (dx * (p.1 - a.1) - dy * (p.0 - a.0)).abs() / ln
    } else {
        f64::INFINITY
    }
}

/// `arrangement` (`arrange.py:147`): the trapezoidation of the footprint arrangement.
/// Returns (tris, walls, rot). tris = (p0, p1, p2, subset); walls = ((a,b), below,
/// above, owner_ix); subsets are ascending index sets (empty = outside).
#[allow(clippy::type_complexity)]
fn arrangement(
    fps: &[Fp2d],
    scale: f64,
    thin: f64,
    cuts: &[[P2; 2]],
) -> (
    Vec<(P2, P2, P2, Vec<usize>)>,
    Vec<((P2, P2), Vec<usize>, Vec<usize>, usize)>,
    f64,
) {
    let tol = 1e-7 * scale;
    let lines: Vec<Vec<P2>> = cuts.iter().map(|c| c.to_vec()).collect();
    let rot_a = turn(fps.iter().flat_map(|fp| &fp.loops).chain(&lines), tol);
    let lines: Vec<Vec<P2>> = lines.iter().map(|c| rot(c, rot_a)).collect();
    let rfps: Vec<Fp2d> = fps
        .iter()
        .map(|fp| Fp2d { loops: fp.loops.iter().map(|p| rot(p, rot_a)).collect(), ..fp.clone() })
        .collect();
    let signs: Vec<f64> =
        rfps.iter().map(|fp| if shoelace(&fp.loops[0]) >= 0.0 { 1.0 } else { -1.0 }).collect();

    let subset_at = |p: P2| -> Vec<usize> {
        (0..rfps.len())
            .filter(|&ix| match &rfps[ix] {
                fp if fp.any => inside_loops(&fp.loops, p),
                fp => inside_convex(&fp.loops[0], p, signs[ix]),
            })
            .collect()
    };
    let mut segs = split_segments(&rfps, tol, &lines);
    if !cuts.is_empty() {
        let key = |p: P2| ((p.0 + 0.0).to_bits(), (p.1 + 0.0).to_bits());
        let edge = |s: &Seg| (key(s.0).min(key(s.1)), key(s.0).max(key(s.1)));
        let rims: std::collections::HashSet<_> =
            segs.iter().filter(|s| s.2 != usize::MAX).map(edge).collect();
        segs.retain(|s| s.2 != usize::MAX || !rims.contains(&edge(s)));
    }
    if thin > 0.0 {
        snap_events(&mut segs, thin);
    }

    // events = sorted unique x-coords of all segment endpoints.
    let mut events: Vec<f64> = Vec::new();
    for s in &segs {
        events.push(s.0 .0);
        events.push(s.1 .0);
    }
    events.sort_by(|a, b| a.partial_cmp(b).unwrap());
    events.dedup();

    let tri_ok = |p0: P2, p1: P2, p2: P2| -> bool {
        let ar = (p1.0 - p0.0) * (p2.1 - p0.1) - (p1.1 - p0.1) * (p2.0 - p0.0);
        ar.abs() > tol * tol
    };

    let mut tris: Vec<(P2, P2, P2, Vec<usize>)> = Vec::new();
    let mut walls: Vec<((P2, P2), Vec<usize>, Vec<usize>, usize)> = Vec::new();
    for e in 0..events.len().saturating_sub(1) {
        let (x0, x1) = (events[e], events[e + 1]);
        let xm = 0.5 * (x0 + x1);
        let mut active: Vec<Seg> = segs
            .iter()
            .filter(|s| {
                let (lo, hi) = seg_x_range(s);
                lo <= xm && xm <= hi
            })
            .cloned()
            .collect();
        // stable sort by y at xm (Python computes the key once per element).
        let keyed: Vec<(f64, Seg)> =
            active.iter().map(|s| (y_at(s.0, s.1, xm), *s)).collect();
        let mut keyed = keyed;
        keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        active = keyed.into_iter().map(|(_, s)| s).collect();

        let mut labels: Vec<Vec<usize>> = Vec::new();
        for k in 0..active.len().saturating_sub(1) {
            let lo = &active[k];
            let hi = &active[k + 1];
            let ym = 0.5 * (y_at(lo.0, lo.1, xm) + y_at(hi.0, hi.1, xm));
            labels.push(subset_at((xm, ym)));
        }
        for k in 0..active.len().saturating_sub(1) {
            let sub = &labels[k];
            if sub.is_empty() {
                continue;
            }
            let lo = &active[k];
            let hi = &active[k + 1];
            let p00 = (x0, y_at(lo.0, lo.1, x0));
            let p10 = (x1, y_at(lo.0, lo.1, x1));
            let p11 = (x1, y_at(hi.0, hi.1, x1));
            let p01 = (x0, y_at(hi.0, hi.1, x0));
            if tri_ok(p00, p10, p11) {
                tris.push((p00, p10, p11, sub.clone()));
            }
            if tri_ok(p00, p11, p01) {
                tris.push((p00, p11, p01, sub.clone()));
            }
        }
        for k in 0..active.len() {
            let s = &active[k];
            let below = if k > 0 { labels[k - 1].clone() } else { Vec::new() };
            let above = if k < active.len() - 1 { labels[k].clone() } else { Vec::new() };
            if below != above {
                let a = (x0, y_at(s.0, s.1, x0));
                let b = (x1, y_at(s.0, s.1, x1));
                if a != b {
                    walls.push(((a, b), below, above, s.2));
                }
            }
        }
    }
    (tris, walls, rot_a)
}

/// `_subdivide` (`arrange.py:219`): k rounds of midpoint 4-way triangle split.
#[allow(clippy::type_complexity)]
fn subdivide(
    mut tris: Vec<(P2, P2, P2, Vec<usize>)>,
    mut walls: Vec<((P2, P2), Vec<usize>, Vec<usize>, usize)>,
    k: i64,
) -> (
    Vec<(P2, P2, P2, Vec<usize>)>,
    Vec<((P2, P2), Vec<usize>, Vec<usize>, usize)>,
) {
    for _ in 0..k {
        let mut nt = Vec::with_capacity(tris.len() * 4);
        for (p0, p1, p2, sub) in &tris {
            let m01 = ((p0.0 + p1.0) / 2.0, (p0.1 + p1.1) / 2.0);
            let m12 = ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0);
            let m20 = ((p2.0 + p0.0) / 2.0, (p2.1 + p0.1) / 2.0);
            nt.push((*p0, m01, m20, sub.clone()));
            nt.push((m01, *p1, m12, sub.clone()));
            nt.push((m20, m12, *p2, sub.clone()));
            nt.push((m01, m12, m20, sub.clone()));
        }
        tris = nt;
        let mut nw = Vec::with_capacity(walls.len() * 2);
        for ((a, b), below, above, own) in &walls {
            let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            nw.push(((*a, m), below.clone(), above.clone(), *own));
            nw.push(((m, *b), below.clone(), above.clone(), *own));
        }
        walls = nw;
    }
    (tris, walls)
}

/// `_conform` (`arrange.py:240`): resolve T-junctions — split every face edge at the
/// (welded) vertices lying ON it, then centroid-fan. Insertion-ordered vertex table
/// (later duplicates update the value, keep the position) mirrors Python's dict.
///
/// The vertices of the faces `beside` split an edge too.
fn conform(faces: &[ProtoFace], tol: f64, beside: &[ProtoFace]) -> Vec<ProtoFace> {
    // insertion-ordered vertex dedup keyed by banker's-rounded (x,y,z) cell.
    let mut order: Vec<P3> = Vec::new();
    let mut index: std::collections::HashMap<(i64, i64, i64), usize> =
        std::collections::HashMap::new();
    for (pts, _span) in faces.iter().chain(beside) {
        for &p in pts {
            let key = (
                py_round_i64(p.0 / tol),
                py_round_i64(p.1 / tol),
                py_round_i64(p.2 / tol),
            );
            match index.get(&key) {
                Some(&i) => order[i] = p,
                None => {
                    index.insert(key, order.len());
                    order.push(p);
                }
            }
        }
    }
    // sorted by x, so an edge reads only the vertices in its own span of x
    let mut vlist = order;
    vlist.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<ProtoFace> = Vec::new();
    for (pts, span) in faces {
        let n = pts.len();
        let mut poly: Vec<P3> = Vec::new();
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            poly.push(a);
            let ab = (b.0 - a.0, b.1 - a.1, b.2 - a.2);
            let l2 = ab.0 * ab.0 + ab.1 * ab.1 + ab.2 * ab.2;
            if l2 < tol * tol {
                continue;
            }
            let mut ins: Vec<(f64, P3)> = Vec::new();
            let from = vlist.partition_point(|v| v.0 < a.0.min(b.0) - tol);
            let to = vlist.partition_point(|v| v.0 <= a.0.max(b.0) + tol);
            for &v in &vlist[from..to] {
                let av = (v.0 - a.0, v.1 - a.1, v.2 - a.2);
                let t = (av.0 * ab.0 + av.1 * ab.1 + av.2 * ab.2) / l2;
                if t <= 1e-9 || t >= 1.0 - 1e-9 {
                    continue;
                }
                let dx = av.0 - t * ab.0;
                let dy = av.1 - t * ab.1;
                let dz = av.2 - t * ab.2;
                if dx * dx + dy * dy + dz * dz < tol * tol {
                    ins.push((t, v));
                }
            }
            ins.sort_by(|x, y| {
                x.0.partial_cmp(&y.0)
                    .unwrap()
                    .then(x.1 .0.partial_cmp(&y.1 .0).unwrap())
                    .then(x.1 .1.partial_cmp(&y.1 .1).unwrap())
                    .then(x.1 .2.partial_cmp(&y.1 .2).unwrap())
            });
            for (_t, v) in ins {
                poly.push(v);
            }
        }
        if poly.len() == pts.len() {
            out.push((pts.clone(), span.clone()));
            continue;
        }
        let m = poly.len();
        let c = (
            neumaier_sum(poly.iter().map(|p| p.0)) / (m as f64),
            neumaier_sum(poly.iter().map(|p| p.1)) / (m as f64),
            neumaier_sum(poly.iter().map(|p| p.2)) / (m as f64),
        );
        for i in 0..m {
            let a = poly[i];
            let b = poly[(i + 1) % m];
            if a != b {
                out.push((vec![c, a, b], span.clone()));
            }
        }
    }
    out
}

/// `region_meshes` (`arrange.py:296`): the §3.9 region assembly — (raised, cut)
/// proto-meshes, each a list of faces in the INPUT frame (rotation undone).
///
/// `cuts` (`None` for a group of `disc` and `quad` marks) are the lines where the lift onto a
/// curved host has an edge. Each face then lies in one plane of the lifted surface, so a thin
/// face cannot fold over its neighbour.
///
/// `twin` gives the two solids the SAME triangles on a wall that both have. The lift onto a face
/// with two curvatures twists a wall, and two different triangulations of it cross.
pub fn region_meshes(
    fps: &[Fp2d],
    scale: f64,
    sink: f64,
    subdiv: i64,
    cuts: Option<&[[P2; 2]]>,
    twin: bool,
) -> (Vec<ProtoFace>, Vec<ProtoFace>) {
    // canonical footprint order — geometry, not source order, keys everything.
    let fp_key = |fp: &Fp2d| -> (f64, f64, f64, f64, usize) {
        let pts = || fp.loops.iter().flatten();
        let n = pts().count();
        let cx = neumaier_sum(pts().map(|p| p.0)) / (n as f64);
        let cy = neumaier_sum(pts().map(|p| p.1)) / (n as f64);
        (
            py_round_dec(cx, 9),
            py_round_dec(cy, 9),
            py_round_dec(area_of(fp), 12),
            py_round_dec(fp.dz, 12),
            n,
        )
    };
    let mut order: Vec<usize> = (0..fps.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (fp_key(&fps[i]), fp_key(&fps[j]));
        a.0.partial_cmp(&b.0)
            .unwrap()
            .then(a.1.partial_cmp(&b.1).unwrap())
            .then(a.2.partial_cmp(&b.2).unwrap())
            .then(a.3.partial_cmp(&b.3).unwrap())
            .then(a.4.cmp(&b.4))
    });
    let fps: Vec<Fp2d> = order.into_iter().map(|i| fps[i].clone()).collect();

    let depth_scale = {
        let m = fps.iter().map(|fp| fp.dz.abs()).fold(0.0_f64, f64::max);
        if m == 0.0 {
            1.0
        } else {
            m
        }
    };
    let htol = H_TOL_FRAC * depth_scale;
    let h = |sub: &[usize]| -> f64 {
        let v = neumaier_sum(sub.iter().map(|&ix| fps[ix].dz));
        if v.abs() < htol {
            0.0
        } else {
            v
        }
    };
    let area: Vec<f64> = fps.iter().map(area_of).collect();
    let face_span = |sub: &[usize]| -> Value {
        // min by (area, -ix): smallest area, ties to the LARGEST index.
        let best = *sub
            .iter()
            .min_by(|&&i, &&j| {
                area[i]
                    .partial_cmp(&area[j])
                    .unwrap()
                    .then((j as i64).cmp(&(i as i64)))
            })
            .unwrap();
        fps[best].spans.last().unwrap().clone()
    };

    // a group of `disc` and `quad` marks keeps its vertices: they are few, and they do not
    // almost agree
    let thin = if cuts.is_none() { 0.0 } else { 6.4e-6 * scale };
    let (tris, walls, rot_a) = arrangement(&fps, scale, thin, cuts.unwrap_or(&[]));
    let (tris, walls) = subdivide(tris, walls, subdiv);
    let cut_top = tris
        .iter()
        .filter_map(|t| {
            let hv = h(&t.3);
            if hv > 0.0 {
                Some(hv)
            } else {
                None
            }
        })
        .fold(0.0_f64, f64::max)
        + sink;

    let un = -rot_a;
    let (cu, su) = (libm::cos(un), libm::sin(un));

    let mut raised: Vec<ProtoFace> = Vec::new();
    let mut cut: Vec<ProtoFace> = Vec::new();
    for (p0, p1, p2, sub) in &tris {
        let hv = h(sub);
        let span = face_span(sub);
        if hv > 0.0 {
            raised.push((
                vec![(p0.0, p0.1, hv), (p1.0, p1.1, hv), (p2.0, p2.1, hv)],
                span.clone(),
            ));
            raised.push((
                vec![
                    (p2.0, p2.1, -sink),
                    (p1.0, p1.1, -sink),
                    (p0.0, p0.1, -sink),
                ],
                span,
            ));
        } else if hv < 0.0 {
            cut.push((
                vec![(p2.0, p2.1, hv), (p1.0, p1.1, hv), (p0.0, p0.1, hv)],
                span.clone(),
            ));
            cut.push((
                vec![
                    (p0.0, p0.1, cut_top),
                    (p1.0, p1.1, cut_top),
                    (p2.0, p2.1, cut_top),
                ],
                span,
            ));
        }
    }
    for ((a, b), below, above, own) in &walls {
        let hb = h(below);
        let ha = h(above);
        let span = fps[*own].spans.last().unwrap().clone();
        let (mut up, mut down) = (None, None);
        // raised-solid wall
        let rb = if hb > 0.0 { Some(hb) } else { None };
        let ra = if ha > 0.0 { Some(ha) } else { None };
        if rb.is_some() || ra.is_some() {
            let z0 = match (rb, ra) {
                (Some(rb), Some(ra)) => rb.min(ra),
                _ => -sink,
            };
            let z1 = [rb, ra].into_iter().flatten().fold(f64::NEG_INFINITY, f64::max);
            if z1 > z0 {
                up = Some((z0, z1));
            }
        }
        // cut-solid wall
        let cb = if hb < 0.0 { Some(hb) } else { None };
        let ca = if ha < 0.0 { Some(ha) } else { None };
        if cb.is_some() || ca.is_some() {
            let z0 = [cb, ca].into_iter().flatten().fold(f64::INFINITY, f64::min);
            let z1 = match (cb, ca) {
                (Some(cb), Some(ca)) => cb.max(ca),
                _ => cut_top,
            };
            if z1 > z0 {
                down = Some((z0, z1));
            }
        }
        for (out, wall, other) in [(&mut raised, up, down), (&mut cut, down, up)] {
            let Some((z0, z1)) = wall else { continue };
            let mut z = vec![z0];
            if let (true, Some((p, q))) = (twin, other) {
                z.extend([p, q].into_iter().filter(|v| z0 < *v && *v < z1));
            }
            z.push(z1);
            for w in z.windows(2) {
                let (z0, z1) = (w[0], w[1]);
                let pts = vec![(a.0, a.1, z0), (b.0, b.1, z0), (b.0, b.1, z1), (a.0, a.1, z1)];
                out.push((pts, span.clone()));
            }
        }
    }
    // a region has many vertices, so a thin triangle can pass close to one that is not on its
    // edge: there the test is exact
    let tol = if cuts.is_none() { 8e-7 } else { 1e-9 } * scale;
    let beside = |f: &[ProtoFace]| if twin { f.to_vec() } else { Vec::new() };
    let (by_cut, by_raised) = (beside(&cut), beside(&raised));
    let raised = conform(&raised, tol, &by_cut);
    let cut = conform(&cut, tol, &by_raised);

    let unrot = |faces: Vec<ProtoFace>| -> Vec<ProtoFace> {
        faces
            .into_iter()
            .map(|(pts, span)| {
                let pts = pts
                    .into_iter()
                    .map(|p| (cu * p.0 - su * p.1, cu * p.1 + su * p.0, p.2))
                    .collect();
                (pts, span)
            })
            .collect()
    };
    (unrot(raised), unrot(cut))
}
