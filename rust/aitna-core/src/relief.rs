//! Charted-mark relief (§3.9): emboss/engrave a mark into its host part.
//!
//! Port of the PURE-ARITHMETIC relief path in `aitna/bpy/evaluator.py`
//! (`_relief_mesh`, `_disc_grid`, `_quad_grid`, `_curv_radius`,
//! `_relief_footprint`, `_fp_relation` + helpers) and the `_apply_single_relief`
//! wrapping. This is the byte-exact tier (Phase 3a): the relief solid is
//! GENERATED as a symbolic `MeshData` and grafted onto the host with an
//! `Op(union|diff, host, mesh)` — the boolean is NOT executed here (that is
//! Phase 3b / manifold).
//!
//! The disjoint-mark case (`tread_plate`: a regular stud pattern) is fully
//! ported. The interacting/overlapping-marks case (`_apply_relief_group` →
//! `arrange.region_meshes`, the exact 2-D arrangement) is DEFERRED — a group of
//! >1 interacting marks returns an explicit error rather than a silently-wrong
//! mesh (the reference's region arrangement is untested by any golden and needs
//! the 2-D offsetter / endpoint-exact welds; RESEARCH.md §3.9).

use std::f64::consts::TAU;

use crate::chart::{surface_chart, Chart};
use crate::geo::Geo;
use serde_json::{json, Value};

/// `geo.COINCIDENCE_EPS_FRAC` — the single-source coincidence epsilon (× a mark's
/// span) that floors the relief base sink and the footprint coincidence band.
pub const COINCIDENCE_EPS_FRAC: f64 = 5e-4;

const HOST_SEG: f64 = 48.0; // realize's `_CYL_SEG` — the curved-host facet count
const MAX_STEPS: i64 = 64; // conform-tessellation cap per profile axis

/// A resolved mark's profile in its host chart — the byte-exact-relevant fields of
/// the reference `ChartedMark` (kind/params/anchor/orientation). `host` (the
/// surface value it charts) rides on the evaluator `Val::Mark`, not here.
#[derive(Clone, Debug)]
pub struct MarkGeom {
    pub kind: String, // "disc" | "quad"
    pub w: f64,       // quad width  (disc: 2r)
    pub h: f64,       // quad height (disc: 2r)
    pub r: f64,       // disc radius (quad: unused)
    pub u: f64,
    pub v: f64,
    pub theta: f64,
}

impl MarkGeom {
    /// (w, h) — a disc is `2r × 2r`, matching `_relief_mesh`/`_relief_footprint`.
    fn wh(&self) -> (f64, f64) {
        if self.kind == "disc" {
            (2.0 * self.r, 2.0 * self.r)
        } else {
            (self.w, self.h)
        }
    }
}

fn e_guard(e: f64) -> f64 {
    if e.abs() > 1e-9 {
        e
    } else {
        1e-9
    }
}

/// `_curv_radius` (`evaluator.py:3483`): curvature RADIUS of the chart across the
/// chart-space offset ±d about (u0,v0), from the normal turn per world distance.
/// `None` = flat (`ang < 1e-4` or `dist < 1e-9`). Naive `sqrt`·dot for `dist`
/// (the reference uses `math.sqrt(dx·dx)`, NOT `math.dist`).
fn curv_radius(ch: &Chart, u0: f64, v0: f64, d: (f64, f64)) -> Option<f64> {
    let a = ch.sample(u0 - d.0, v0 - d.1);
    let b = ch.sample(u0 + d.0, v0 + d.1);
    let (na, nb) = (a.1, b.1);
    let dot = (na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2]).clamp(-1.0, 1.0);
    let ang = dot.acos();
    let dx = (a.0[0] - b.0[0], a.0[1] - b.0[1], a.0[2] - b.0[2]);
    let dist = (dx.0 * dx.0 + dx.1 * dx.1 + dx.2 * dx.2).sqrt();
    if ang < 1e-4 || dist < 1e-9 {
        return None;
    }
    Some(dist / ang)
}

/// `_disc_grid` (`evaluator.py:3498`): polar grid of a disc profile — 2-D points,
/// top faces, ordered boundary. `M = 48` spokes, `K` curvature-driven rings.
fn disc_grid(r: f64, k: i64) -> (Vec<(f64, f64)>, Vec<Vec<usize>>, Vec<usize>) {
    const M: i64 = 48;
    let kk = k.clamp(2, 24);
    let mut pts = vec![(0.0, 0.0)];
    for j in 1..=kk {
        let rr = r * (j as f64) / (kk as f64);
        for i in 0..M {
            let th = TAU * (i as f64) / (M as f64);
            pts.push((rr * th.cos(), rr * th.sin()));
        }
    }
    let idx = |j: i64, i: i64| -> usize { (1 + (j - 1) * M + i.rem_euclid(M)) as usize };
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for i in 0..M {
        faces.push(vec![0, idx(1, i), idx(1, i + 1)]);
    }
    for j in 1..kk {
        for i in 0..M {
            faces.push(vec![idx(j, i), idx(j + 1, i), idx(j + 1, i + 1), idx(j, i + 1)]);
        }
    }
    let boundary: Vec<usize> = (0..M).map(|i| idx(kk, i)).collect();
    (pts, faces, boundary)
}

/// `_quad_grid` (`evaluator.py:3519`): rect grid of a quad profile — 2-D points,
/// top faces, CCW-ordered boundary.
fn quad_grid(w: f64, h: f64, nu: i64, nv: i64) -> (Vec<(f64, f64)>, Vec<Vec<usize>>, Vec<usize>) {
    let nu = nu.max(1);
    let nv = nv.max(1);
    let mut pts = Vec::new();
    for jv in 0..=nv {
        for iu in 0..=nu {
            pts.push((
                w * ((iu as f64) / (nu as f64) - 0.5),
                h * ((jv as f64) / (nv as f64) - 0.5),
            ));
        }
    }
    let idx = |iu: i64, jv: i64| -> usize { (jv * (nu + 1) + iu) as usize };
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for j in 0..nv {
        for i in 0..nu {
            faces.push(vec![idx(i, j), idx(i + 1, j), idx(i + 1, j + 1), idx(i, j + 1)]);
        }
    }
    let mut boundary: Vec<usize> = Vec::new();
    for i in 0..nu {
        boundary.push(idx(i, 0));
    }
    for j in 0..nv {
        boundary.push(idx(nu, j));
    }
    for i in (1..=nu).rev() {
        boundary.push(idx(i, nv));
    }
    for j in (1..=nv).rev() {
        boundary.push(idx(0, j));
    }
    (pts, faces, boundary)
}

/// `steps` (`evaluator.py:3565`): conform-tessellation steps for a profile axis.
fn steps(r: Option<f64>, span: f64) -> i64 {
    match r {
        None => 1,
        Some(rr) => {
            let raw = ((span / rr) / (TAU / 96.0)).ceil() as i64;
            raw.clamp(1, MAX_STEPS)
        }
    }
}

/// `_relief_mesh` (`evaluator.py:3536`): conform-lift the mark's profile through
/// the host chart into a watertight relief solid (a symbolic `Geo::MeshData`).
pub fn relief_mesh(ch: &Chart, mark: &MarkGeom, depth: f64, kind: &str, base_h: f64) -> Geo {
    let e_u = e_guard(ch.e_u);
    let e_v = e_guard(ch.e_v);
    let (u0, v0) = (mark.u, mark.v);
    let (w, h) = mark.wh();
    let ru = curv_radius(ch, u0, v0, (0.5 * w / e_u, 0.0));
    let rv = curv_radius(ch, u0, v0, (0.0, 0.5 * h / e_v));
    let sag = [ru, rv]
        .into_iter()
        .flatten()
        .map(|rr| rr * (1.0 - (std::f64::consts::PI / HOST_SEG).cos()))
        .fold(0.0_f64, f64::max);
    let sink = 2.0 * sag + (COINCIDENCE_EPS_FRAC * w.max(h)).max(0.05 * depth);
    let (z_top, z_bot) = if kind == "emboss" {
        (base_h + depth, base_h - sink)
    } else {
        (base_h + sink, base_h - depth)
    };

    let th = mark.theta;
    let (ct, stn) = if th != 0.0 {
        (th.cos(), th.sin())
    } else {
        (1.0, 0.0)
    };
    let lift = |x: f64, y: f64, z: f64| -> (f64, f64, f64) {
        let (xr, yr) = if th != 0.0 {
            (x * ct - y * stn, x * stn + y * ct)
        } else {
            (x, y)
        };
        let (o, nrm, _tu, _tv) = ch.sample(u0 + xr / e_u, v0 + yr / e_v);
        (o[0] + nrm[0] * z, o[1] + nrm[1] * z, o[2] + nrm[2] * z)
    };

    let (pts, tris, boundary) = if mark.kind == "disc" {
        let k = steps(ru, w).max(steps(rv, h));
        disc_grid(0.5 * w, k)
    } else {
        quad_grid(w, h, steps(ru, w), steps(rv, h))
    };
    let nb = pts.len();
    let mut verts: Vec<Value> = Vec::with_capacity(2 * nb);
    for &(x, y) in &pts {
        let p = lift(x, y, z_top);
        verts.push(json!([p.0, p.1, p.2]));
    }
    for &(x, y) in &pts {
        let p = lift(x, y, z_bot);
        verts.push(json!([p.0, p.1, p.2]));
    }
    let mut faces: Vec<Value> = Vec::new();
    for f in &tris {
        faces.push(json!(f));
    }
    for f in &tris {
        // `tuple(nb + i for i in reversed(f))`
        let rev: Vec<usize> = f.iter().rev().map(|&i| nb + i).collect();
        faces.push(json!(rev));
    }
    let m = boundary.len();
    for i in 0..m {
        let a = boundary[i];
        let b = boundary[(i + 1) % m];
        faces.push(json!([a, b, nb + b, nb + a]));
    }
    Geo::MeshData {
        verts: json!(verts),
        faces: json!(faces),
        spans: json!([]),
    }
}

// --------------------------------------------------------------------------- //
//  Footprint interaction classification (§3.9 — grouping / coincidence)        //
// --------------------------------------------------------------------------- //

/// `_relief_footprint` (`evaluator.py:3598`): a mark's anchor frame + extents +
/// signed height, used by the interaction classification (containment / straddle
/// / coincidence between marks).
#[derive(Clone, Debug)]
pub struct Footprint {
    o: [f64; 3],
    n: [f64; 3],
    tu: [f64; 3],
    tv: [f64; 3],
    kind: String,
    hw: f64,
    hh: f64,
    pub dz: f64,
    ztol: f64,
    ndot: f64,
}

pub fn relief_footprint(ch: &Chart, mark: &MarkGeom, depth: f64, kind: &str) -> Footprint {
    let e_u = e_guard(ch.e_u);
    let e_v = e_guard(ch.e_v);
    let (w, h) = mark.wh();
    let (o, n, tu0, tv0) = ch.sample(mark.u, mark.v);
    let th = mark.theta;
    let (tu, tv) = if th != 0.0 {
        let (c, s) = (th.cos(), th.sin());
        (
            [
                tu0[0] * c + tv0[0] * s,
                tu0[1] * c + tv0[1] * s,
                tu0[2] * c + tv0[2] * s,
            ],
            [
                -tu0[0] * s + tv0[0] * c,
                -tu0[1] * s + tv0[1] * c,
                -tu0[2] * s + tv0[2] * c,
            ],
        )
    } else {
        (tu0, tv0)
    };
    let ru = curv_radius(ch, mark.u, mark.v, (0.5 * w / e_u, 0.0));
    let rv = curv_radius(ch, mark.u, mark.v, (0.0, 0.5 * h / e_v));
    let (mut dev, mut ndot) = (0.0_f64, 0.999_f64);
    for (r, span) in [(ru, w), (rv, h)] {
        if let Some(rr) = r {
            let a = (0.5 * span / rr).min(1.0);
            dev = dev.max(rr * (1.0 - a.cos()));
            ndot = ndot.min(a.cos() - 1e-3);
        }
    }
    Footprint {
        o,
        n,
        tu,
        tv,
        kind: mark.kind.clone(),
        hw: 0.5 * w,
        hh: 0.5 * h,
        dz: if kind == "emboss" { depth } else { -depth },
        ztol: dev + 1e-5,
        ndot,
    }
}

/// `_fp_side` (`evaluator.py:3630`): which side of footprint `fp` the surface point
/// `p` is on (+1 inside, −1 outside/other face, 0 within the coincidence band `m`).
fn fp_side(fp: &Footprint, p: [f64; 3], m: f64) -> i32 {
    let d = [p[0] - fp.o[0], p[1] - fp.o[1], p[2] - fp.o[2]];
    let z = d[0] * fp.n[0] + d[1] * fp.n[1] + d[2] * fp.n[2];
    if z.abs() > fp.ztol {
        return -1;
    }
    let x = d[0] * fp.tu[0] + d[1] * fp.tu[1] + d[2] * fp.tu[2];
    let y = d[0] * fp.tv[0] + d[1] * fp.tv[1] + d[2] * fp.tv[2];
    let dist = if fp.kind == "disc" {
        fp.hw - (x * x + y * y).sqrt()
    } else {
        (fp.hw - x.abs()).min(fp.hh - y.abs())
    };
    if dist > m {
        1
    } else if dist < -m {
        -1
    } else {
        0
    }
}

/// `_fp_samples` (`evaluator.py:3651`): a footprint's centre then `k` outline points
/// walked in PERIMETER ORDER (so the coincidence run-test sees adjacent samples).
fn fp_samples(fp: &Footprint) -> Vec<[f64; 3]> {
    const K: i64 = 24;
    let at = |x: f64, y: f64| -> [f64; 3] {
        [
            fp.o[0] + fp.tu[0] * x + fp.tv[0] * y,
            fp.o[1] + fp.tu[1] * x + fp.tv[1] * y,
            fp.o[2] + fp.tu[2] * x + fp.tv[2] * y,
        ]
    };
    let mut pts = vec![fp.o];
    if fp.kind == "disc" {
        let r = fp.hw;
        for i in 0..K {
            let a = TAU * (i as f64) / (K as f64);
            pts.push(at(r * a.cos(), r * a.sin()));
        }
    } else {
        let (hw, hh) = (fp.hw, fp.hh);
        let q = (K / 4).max(1);
        for i in 0..q {
            pts.push(at(-hw + 2.0 * hw * (i as f64) / (q as f64), -hh));
        }
        for i in 0..q {
            pts.push(at(hw, -hh + 2.0 * hh * (i as f64) / (q as f64)));
        }
        for i in 0..q {
            pts.push(at(hw - 2.0 * hw * (i as f64) / (q as f64), hh));
        }
        for i in 0..q {
            pts.push(at(-hw, hh - 2.0 * hh * (i as f64) / (q as f64)));
        }
    }
    pts
}

/// `_max_zero_run` (`evaluator.py:3688`): longest run of consecutive 0s in a CYCLIC
/// side-sign list (a collinear coincident segment vs a lone transversal crossing).
fn max_zero_run(sides: &[i32]) -> usize {
    let n = sides.len();
    if n == 0 {
        return 0;
    }
    if sides.iter().all(|&s| s == 0) {
        return n;
    }
    let start = sides.iter().position(|&s| s != 0).unwrap();
    let (mut best, mut run) = (0usize, 0usize);
    for j in 0..n {
        if sides[(start + j) % n] == 0 {
            run += 1;
            best = best.max(run);
        } else {
            run = 0;
        }
    }
    best
}

/// `_fp_relation` (`evaluator.py:3703`): the interaction between two footprints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Disjoint,
    AInB,
    BInA,
    Straddle,
    Coincident,
}

pub fn fp_relation(a: &Footprint, b: &Footprint) -> Relation {
    if a.n[0] * b.n[0] + a.n[1] * b.n[1] + a.n[2] * b.n[2] < a.ndot.min(b.ndot) {
        return Relation::Disjoint;
    }
    let m = COINCIDENCE_EPS_FRAC * a.hw.max(a.hh).max(b.hw).max(b.hh);
    let sa: Vec<i32> = fp_samples(a).iter().map(|&p| fp_side(b, p, m)).collect();
    let sb: Vec<i32> = fp_samples(b).iter().map(|&p| fp_side(a, p, m)).collect();
    if max_zero_run(&sa[1..]) >= 2 || max_zero_run(&sb[1..]) >= 2 {
        return Relation::Coincident;
    }
    if sa.iter().all(|&s| s > 0) {
        return Relation::AInB;
    }
    if sb.iter().all(|&s| s > 0) {
        return Relation::BInA;
    }
    if sa.iter().all(|&s| s < 0) && sb.iter().all(|&s| s < 0) {
        return Relation::Disjoint;
    }
    Relation::Straddle
}

/// Chart the host surface value of a mark (`_chart.surface_chart(env, mark.host)`).
pub fn chart_host(host: &Geo) -> Chart {
    surface_chart(host)
}
