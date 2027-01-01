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
//! Both cases are ported byte-exact. The disjoint-mark case (`tread_plate`: a
//! regular stud pattern) uses the conform-grid path above. The interacting/
//! overlapping-marks case (`_apply_relief_group` → `arrange.region_meshes`, the
//! exact 2-D arrangement) is the `region_meshes` block at the bottom of this file:
//! a sweep-line trapezoidation of the footprint outlines with snap-welding
//! (banker's-round keys), per-cell additive-height labels, and conform T-junction
//! resolution → (raised, cut) proto-meshes. Gated by `overlap_relief_probe`
//! (RESEARCH.md §3.9 endpoint-exact welds / 1e-7 off-line note is load-bearing).

use std::f64::consts::TAU;

pub use crate::outline2::Loops;
use crate::outline2::Region;
use std::sync::Arc;
use crate::chart::{surface_chart, Chart, Sticker};
use crate::geo::Geo;
use crate::vecnorm::hypot2;
use serde_json::{json, Value};

/// `geo.COINCIDENCE_EPS_FRAC` — the single-source coincidence epsilon (× a mark's
/// span) that floors the relief base sink and the footprint coincidence band.
pub const COINCIDENCE_EPS_FRAC: f64 = 5e-4;

/// Where the first strip of a wall starts, in strips from the first mark. A shape often has an
/// edge at x = 0 or on a simple fraction, and no edge must run along the edge of a strip.
pub const STRIP_PHASE: f64 = 0.381966;

pub const HOST_SEG: f64 = 48.0; // realize's `_CYL_SEG` — the curved-host facet count

/// The lowest place of a facet of a round wall, as a part of the radius.
pub fn facet_cos() -> f64 {
    libm::cos(std::f64::consts::PI / HOST_SEG)
}
const MAX_STEPS: i64 = 64; // conform-tessellation cap per profile axis

/// A resolved mark's profile in its host chart — the byte-exact-relevant fields of
/// the reference `ChartedMark` (kind/params/anchor/orientation). `host` (the
/// surface value it charts) rides on the evaluator `Val::Mark`, not here.
#[derive(Clone, Debug)]
pub struct MarkGeom {
    pub kind: String, // "disc" | "quad" | "region"
    pub w: f64,       // quad width  (disc: 2r)
    pub h: f64,       // quad height (disc: 2r)
    pub r: f64,       // disc radius (quad: unused)
    pub u: f64,
    pub v: f64,
    /// The turn `(cos, sin)` of the mark from the axes of the chart.
    pub turn: (f64, f64),
    /// The outline of a `region`.
    pub region: Option<Arc<Region>>,
}

impl MarkGeom {
    /// (w, h) — a disc is `2r × 2r`, matching `_relief_mesh`/`_relief_footprint`.
    fn wh(&self) -> (f64, f64) {
        if self.kind == "disc" {
            (2.0 * self.r, 2.0 * self.r)
        } else if let Some(g) = &self.region {
            (2.0 * g.hw, 2.0 * g.hh)
        } else {
            (self.w, self.h)
        }
    }
}

/// `_upright` (`evaluator.py`): the turn `(cos, sin)` that stands a mark upright, from the chart
/// axes `tu`, `tv` of its anchor. The `y` of the mark is `+Z` projected on the face. A face whose
/// normal is nearest to `±Z` keeps the chart axes.
pub fn upright(n: [f64; 3], tu: [f64; 3], tv: [f64; 3]) -> (f64, f64) {
    if n[2].abs() > n[0].abs().max(n[1].abs()) {
        return (1.0, 0.0);
    }
    let length = (tu[2] * tu[2] + tv[2] * tv[2]).sqrt();
    let (c, s) = (tv[2] / length, -tu[2] / length);
    if s.abs() < 1e-9 { (1f64.copysign(c), 0.0) } else { (c, s) }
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
pub fn curv_radius(ch: &Chart, u0: f64, v0: f64, d: (f64, f64)) -> Option<f64> {
    let a = ch.sample(u0 - d.0, v0 - d.1);
    let b = ch.sample(u0 + d.0, v0 + d.1);
    let (na, nb) = (a.1, b.1);
    let dot = (na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2]).clamp(-1.0, 1.0);
    let ang = libm::acos(dot);
    let dx = (a.0[0] - b.0[0], a.0[1] - b.0[1], a.0[2] - b.0[2]);
    let dist = (dx.0 * dx.0 + dx.1 * dx.1 + dx.2 * dx.2).sqrt();
    if ang < 1e-4 || dist < 1e-9 {
        return None;
    }
    Some(dist / ang)
}

/// A profile grid (`_disc_grid`/`_quad_grid`): 2-D points, top faces, ordered boundary.
type ProfileGrid = (Vec<(f64, f64)>, Vec<Vec<usize>>, Vec<usize>);

/// `_disc_grid` (`evaluator.py:3498`): polar grid of a disc profile — 2-D points,
/// top faces, ordered boundary. `M = 48` spokes, `K` curvature-driven rings.
fn disc_grid(r: f64, k: i64) -> ProfileGrid {
    const M: i64 = 48;
    let kk = k.clamp(2, 24);
    let mut pts = vec![(0.0, 0.0)];
    for j in 1..=kk {
        let rr = r * (j as f64) / (kk as f64);
        for i in 0..M {
            let th = TAU * (i as f64) / (M as f64);
            pts.push((rr * libm::cos(th), rr * libm::sin(th)));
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
fn quad_grid(w: f64, h: f64, nu: i64, nv: i64) -> ProfileGrid {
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
///
/// `span` is the relief statement's source span `[l, c, el, ec]`. Every face of
/// a solitary relief comes from that one statement, so every face takes it —
/// the per-face `spans` encoding the group path writes
/// (`spec/aitna_asset_ir.md` § "Relief identity").
pub fn relief_mesh(
    ch: &Chart,
    mark: &MarkGeom,
    depth: f64,
    kind: &str,
    base_h: f64,
    span: &Value,
) -> Geo {
    let e_u = e_guard(ch.e_u);
    let e_v = e_guard(ch.e_v);
    let (u0, v0) = (mark.u, mark.v);
    let (w, h) = mark.wh();
    let (ct, stn) = match mark.turn {
        // half a turn of a disc or a quad is no turn
        (c, s) if c == -1.0 && s == 0.0 => (1.0, 0.0),
        t => t,
    };
    let ru = curv_radius(ch, u0, v0, (0.5 * w * ct / e_u, 0.5 * w * stn / e_v));
    let rv = curv_radius(ch, u0, v0, (-0.5 * h * stn / e_u, 0.5 * h * ct / e_v));
    let sag = [ru, rv]
        .into_iter()
        .flatten()
        .map(|rr| rr * (1.0 - facet_cos()))
        .fold(0.0_f64, f64::max);
    let sink = 2.0 * sag + (COINCIDENCE_EPS_FRAC * w.max(h)).max(0.05 * depth);
    let (z_top, z_bot) = if kind == "emboss" {
        (base_h + depth, base_h - sink)
    } else {
        (base_h + sink, base_h - depth)
    };

    let lift = |x: f64, y: f64, z: f64| -> (f64, f64, f64) {
        let (xr, yr) = if stn != 0.0 || ct != 1.0 {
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
    let spans: Vec<Value> = vec![span.clone(); faces.len()];
    Geo::MeshData {
        verts: json!(verts),
        faces: json!(faces),
        spans: json!(spans),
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
    pub o: [f64; 3],
    pub n: [f64; 3],
    pub tu: [f64; 3],
    pub tv: [f64; 3],
    pub kind: String,
    pub hw: f64,
    pub hh: f64,
    pub dz: f64,
    pub ztol: f64,
    ndot: f64,
    /// The outline of a `region`.
    pub region: Option<Arc<Region>>,
    /// `(x, y, turn, round)`: where the mark lies in the plane of its chart. A chart that does
    /// not close has no way `round`.
    plane: (f64, f64, (f64, f64), f64),
    /// The chart of the mark on a cone or a sphere. Its plane belongs to its anchor.
    pub sticker: Option<Sticker>,
}

pub fn relief_footprint(ch: &Chart, mark: &MarkGeom, depth: f64, kind: &str) -> Footprint {
    let e_u = e_guard(ch.e_u);
    let e_v = e_guard(ch.e_v);
    let (w, h) = mark.wh();
    let (o, n, tu0, tv0) = ch.sample(mark.u, mark.v);
    let (c, s) = mark.turn;
    let (tu, tv) = if s != 0.0 || c != 1.0 {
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
    let ru = curv_radius(ch, mark.u, mark.v, (0.5 * w * c / e_u, 0.5 * w * s / e_v));
    let rv = curv_radius(ch, mark.u, mark.v, (-0.5 * h * s / e_u, 0.5 * h * c / e_v));
    let (mut dev, mut ndot) = (0.0_f64, 0.999_f64);
    for (r, span) in [(ru, w), (rv, h)] {
        if let Some(rr) = r {
            let a = (0.5 * span / rr).min(1.0);
            dev = dev.max(rr * (1.0 - libm::cos(a)));
            ndot = ndot.min(libm::cos(a) - 1e-3);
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
        region: mark.region.clone(),
        plane: (
            mark.u * e_u,
            mark.v * e_v,
            mark.turn,
            if ch.domain_u == crate::chart::Domain::Periodic { e_u } else { 0.0 },
        ),
        sticker: None,
    }
}

/// `Env._relieved` (`evaluator.py:437`): land a face-chart frame origin on the
/// RELIEVED surface (§3.9). Inside an embossed mark's footprint the seat rises by
/// its depth, inside an engraved one it sinks — so a part attached (or a joint
/// anchored) over a mark stays flush with the geometry the boolean actually
/// produced instead of burying/floating by the relief height.
///
/// The height field is ADDITIVE: every footprint whose membership test the point
/// passes contributes its signed `dz`, and all footprints live on the ORIGINAL
/// surface (as does the sampled frame), so the tests are independent and
/// order-free. The ACCUMULATION is not: `total += dz` is a naive left-to-right
/// fold (the reference is a `for` loop, NOT builtin `sum()`), so `fps` must
/// arrive in the reference's append order — group order, then member order
/// within each group (`_apply_reliefs`, `evaluator.py:3870`).
///
/// Membership is a tangent-frame test about the mark anchor: exact on flat hosts,
/// sagitta-tolerant (`ztol`/`ndot`) on curved ones. Footprints exist only once the
/// relief loop has run (assembly time), so an empty list is the identity — the
/// pre-relief part-expression evaluation is untouched.
///
/// The final displacement is gated on Python's `if total:` TRUTHINESS, not on a
/// tolerance: a `total` of ±0.0 leaves `o` untouched bit-for-bit rather than
/// running it through `o[i] + n[i] * 0.0` (which would flip a −0.0 component to
/// +0.0). NaN is truthy in Python and `!= 0.0` in Rust, so both displace.
pub fn relieved(fps: &[Footprint], o: [f64; 3], n: [f64; 3]) -> [f64; 3] {
    if fps.is_empty() {
        return o;
    }
    let mut total = 0.0_f64;
    for fp in fps {
        let fnv = fp.n;
        if n[0] * fnv[0] + n[1] * fnv[1] + n[2] * fnv[2] < fp.ndot {
            continue; // a different face orientation
        }
        let fo = fp.o;
        let d = [o[0] - fo[0], o[1] - fo[1], o[2] - fo[2]];
        let z = d[0] * fnv[0] + d[1] * fnv[1] + d[2] * fnv[2];
        if z.abs() > fp.ztol {
            continue; // not on this face's surface
        }
        let x = d[0] * fp.tu[0] + d[1] * fp.tu[1] + d[2] * fp.tu[2];
        let y = d[0] * fp.tv[0] + d[1] * fp.tv[1] + d[2] * fp.tv[2];
        let inside = if fp.kind == "disc" {
            x * x + y * y <= fp.hw * fp.hw
        } else if let Some(g) = &fp.region {
            inside_loops(&g.coarse, (x, y))
        } else {
            x.abs() <= fp.hw && y.abs() <= fp.hh
        };
        if inside {
            total += fp.dz;
        }
    }
    if total != 0.0 {
        return [
            o[0] + n[0] * total,
            o[1] + n[1] * total,
            o[2] + n[2] * total,
        ];
    }
    o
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
    } else if let Some(g) = &fp.region {
        crate::outline2::distance(&g.coarse, x, y)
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

/// `_fp_parallel` (`evaluator.py`): do the two footprints lie in PARALLEL planes?
/// EXACT — the two normals must be the same vector componentwise, no epsilon.
fn fp_parallel(a: &Footprint, b: &Footprint) -> bool {
    a.n[0] == b.n[0] && a.n[1] == b.n[1] && a.n[2] == b.n[2]
}

/// `_fp_plane_offset`: the constant height of a's plane above b's, once parallel.
fn fp_plane_offset(a: &Footprint, b: &Footprint) -> f64 {
    let d = [a.o[0] - b.o[0], a.o[1] - b.o[1], a.o[2] - b.o[2]];
    d[0] * b.n[0] + d[1] * b.n[1] + d[2] * b.n[2]
}

/// A footprint's outline in another footprint's tangent frame, as exact 2-D
/// geometry (`_fp_outline`). A disc keeps its centre and radius; a quad keeps its
/// four corners. The other footprint reads from its own `hw`/`hh` in that frame.
struct Outline {
    disc: bool,
    c: [f64; 2],
    r: f64,
    corners: [[f64; 2]; 4],
}

fn fp_outline(a: &Footprint, b: &Footprint) -> Outline {
    let d = [a.o[0] - b.o[0], a.o[1] - b.o[1], a.o[2] - b.o[2]];
    let c = [
        d[0] * b.tu[0] + d[1] * b.tu[1] + d[2] * b.tu[2],
        d[0] * b.tv[0] + d[1] * b.tv[1] + d[2] * b.tv[2],
    ];
    if a.kind == "disc" {
        return Outline {
            disc: true,
            c,
            r: a.hw,
            corners: [[0.0; 2]; 4],
        };
    }
    let ux = a.tu[0] * b.tu[0] + a.tu[1] * b.tu[1] + a.tu[2] * b.tu[2];
    let uy = a.tu[0] * b.tv[0] + a.tu[1] * b.tv[1] + a.tu[2] * b.tv[2];
    let vx = a.tv[0] * b.tu[0] + a.tv[1] * b.tu[1] + a.tv[2] * b.tu[2];
    let vy = a.tv[0] * b.tv[0] + a.tv[1] * b.tv[1] + a.tv[2] * b.tv[2];
    let (hw, hh) = (a.hw, a.hh);
    let mut corners = [[0.0f64; 2]; 4];
    for (i, (sx, sy)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .into_iter()
        .enumerate()
    {
        corners[i] = [
            c[0] + sx * hw * ux + sy * hh * vx,
            c[1] + sx * hw * uy + sy * hh * vy,
        ];
    }
    Outline {
        disc: false,
        c,
        r: 0.0,
        corners,
    }
}

/// The four closed edges of a corner list.
fn edges_of(corners: &[[f64; 2]; 4]) -> [([f64; 2], [f64; 2]); 4] {
    [
        (corners[0], corners[1]),
        (corners[1], corners[2]),
        (corners[2], corners[3]),
        (corners[3], corners[0]),
    ]
}

/// The four edges of the axis-aligned rectangle [-hw,hw]x[-hh,hh] (`_rect_edges`).
fn rect_edges(hw: f64, hh: f64) -> [([f64; 2], [f64; 2]); 4] {
    edges_of(&[[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]])
}

/// `_seg_point_range`: (min, max) of |x − c| over the segment p→q, closed form.
/// The MAX sits at an endpoint (|x − c| is convex); the MIN at the foot of the
/// perpendicular when it lands on the segment. Degenerate branch: a zero-length
/// segment is the point itself.
fn seg_point_range(p: [f64; 2], q: [f64; 2], c: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let (px, py) = (p[0] - c[0], p[1] - c[1]);
    let lp = hypot2(px, py);
    let lq = hypot2(q[0] - c[0], q[1] - c[1]);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return (lp, lp);
    }
    let t = -(px * dx + py * dy) / l2;
    let mn = if t <= 0.0 {
        lp
    } else if t >= 1.0 {
        lq
    } else {
        hypot2(px + t * dx, py + t * dy)
    };
    (mn, lp.max(lq))
}

/// `_outline_radius_range`: (min, max) of |x − c| over the outline.
fn outline_radius_range(out: &Outline, c: [f64; 2]) -> (f64, f64) {
    let lo = hypot2(out.c[0] - c[0], out.c[1] - c[1]);
    if out.disc {
        return ((lo - out.r).abs(), lo + out.r);
    }
    let (mut mn, mut mx) = (f64::INFINITY, f64::NEG_INFINITY);
    for (p, q) in edges_of(&out.corners) {
        let (a, b) = seg_point_range(p, q, c);
        mn = mn.min(a);
        mx = mx.max(b);
    }
    (mn, mx)
}

/// `_outline_abs_extent`: (max|x|, max|y|) over the outline.
fn outline_abs_extent(out: &Outline) -> (f64, f64) {
    if out.disc {
        return (out.c[0].abs() + out.r, out.c[1].abs() + out.r);
    }
    let mut e = (0.0f64, 0.0f64);
    for p in out.corners.iter() {
        e = (e.0.max(p[0].abs()), e.1.max(p[1].abs()));
    }
    e
}

/// `_seg_meets_rect`: Liang–Barsky. Degenerate branch: a direction component of
/// exactly zero makes that coordinate constant, so the segment misses unless the
/// constant already lies in the slab.
fn seg_meets_rect(p: [f64; 2], q: [f64; 2], hw: f64, hh: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (d, s, lo, hi) in [
        (q[0] - p[0], p[0], -hw, hw),
        (q[1] - p[1], p[1], -hh, hh),
    ] {
        if d == 0.0 {
            if s < lo || s > hi {
                return false;
            }
            continue;
        }
        let (mut a, mut b) = ((lo - s) / d, (hi - s) / d);
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// `_outline_meets_rect`: does the outline meet the CLOSED rectangle? A circle
/// meets it exactly when its radius lies between the nearest and the farthest
/// distance from its centre to the rectangle.
fn outline_meets_rect(out: &Outline, hw: f64, hh: f64) -> bool {
    if !out.disc {
        return edges_of(&out.corners)
            .into_iter()
            .any(|(p, q)| seg_meets_rect(p, q, hw, hh));
    }
    let nx = out.c[0].clamp(-hw, hw);
    let ny = out.c[1].clamp(-hh, hh);
    let mn = hypot2(out.c[0] - nx, out.c[1] - ny);
    let mut mx = f64::NEG_INFINITY;
    for (cx, cy) in [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)] {
        mx = mx.max(hypot2(out.c[0] - cx, out.c[1] - cy));
    }
    mn <= out.r && out.r <= mx
}

/// `_fp_all_inside`: is EVERY point of the outline strictly inside `b` by more
/// than the band `m`?
fn fp_all_inside(b: &Footprint, out: &Outline, m: f64) -> bool {
    if b.kind == "disc" {
        return outline_radius_range(out, [0.0, 0.0]).1 < b.hw - m;
    }
    let (ax, ay) = outline_abs_extent(out);
    ax < b.hw - m && ay < b.hh - m
}

/// `_fp_all_outside`: is EVERY point of the outline strictly outside `b` by more
/// than `m`? For a quad that is "the outline misses the rectangle grown by m".
fn fp_all_outside(b: &Footprint, out: &Outline, m: f64) -> bool {
    if b.kind == "disc" {
        return outline_radius_range(out, [0.0, 0.0]).0 > b.hw + m;
    }
    !outline_meets_rect(out, b.hw + m, b.hh + m)
}

/// `_segs_run_together`: is the whole stretch over which two segments pair up
/// within the band `m`? The stretch is the part of q0→q1 whose foot lands on
/// p0→p1; the offset from p's line is affine along q, so the two ends bound it.
/// A transversal crossing fails — it leaves the band before the stretch ends.
fn segs_run_together(p0: [f64; 2], p1: [f64; 2], q0: [f64; 2], q1: [f64; 2], m: f64) -> bool {
    let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return false;
    }
    let ln = l2.sqrt();
    let (ux, uy) = (dx / ln, dy / ln);
    let t0 = (q0[0] - p0[0]) * ux + (q0[1] - p0[1]) * uy;
    let t1 = (q1[0] - p0[0]) * ux + (q1[1] - p0[1]) * uy;
    let o0 = -(q0[0] - p0[0]) * uy + (q0[1] - p0[1]) * ux;
    let o1 = -(q1[0] - p0[0]) * uy + (q1[1] - p0[1]) * ux;
    let (lo, hi) = if t0 <= t1 { (t0, t1) } else { (t1, t0) };
    let (s_lo, s_hi) = (lo.max(0.0), hi.min(ln));
    if s_hi <= s_lo {
        return false; // no shared stretch, or a single point
    }
    let f_lo = o0 + (o1 - o0) * (s_lo - t0) / (t1 - t0);
    let f_hi = o0 + (o1 - o0) * (s_hi - t0) / (t1 - t0);
    f_lo.abs() <= m && f_hi.abs() <= m
}

/// `_fp_run_together`: do the two OUTLINES run together — does a positive-length
/// stretch of one stay within the band `m` of the other along the whole stretch
/// where the two pair up? Edge vs edge, edge vs rim (the WHOLE edge in the band),
/// rim vs rim (concentric to within `m`). A transversal crossing is not
/// coincident at any angle; a zero-size outline never runs together.
fn fp_run_together(b: &Footprint, out_a: &Outline, m: f64) -> bool {
    let (ra, rb) = (out_a.r, b.hw);
    if out_a.disc && b.kind == "disc" {
        if ra <= 0.0 || rb <= 0.0 {
            return false;
        }
        let lc = hypot2(out_a.c[0], out_a.c[1]);
        return lc + ra <= rb + m && (lc - ra).abs() >= rb - m;
    }
    if b.kind == "disc" {
        if rb <= 0.0 {
            return false;
        }
        return edges_of(&out_a.corners).into_iter().any(|(p, q)| {
            if p == q {
                return false;
            }
            let (mn, mx) = seg_point_range(p, q, [0.0, 0.0]);
            mn >= rb - m && mx <= rb + m
        });
    }
    if out_a.disc {
        if ra <= 0.0 {
            return false;
        }
        return rect_edges(b.hw, b.hh).into_iter().any(|(p, q)| {
            if p == q {
                return false;
            }
            let (mn, mx) = seg_point_range(p, q, out_a.c);
            mn >= ra - m && mx <= ra + m
        });
    }
    let eb = rect_edges(b.hw, b.hh);
    edges_of(&out_a.corners)
        .into_iter()
        .any(|(pa, qa)| eb.into_iter().any(|(pb, qb)| segs_run_together(pa, qa, pb, qb, m)))
}

/// `_fp_slab_clear`: does the WHOLE of footprint `a` sit clear of `b`'s tangent
/// slab |z| <= ztol — the test `fp_side` makes per point, taken over the
/// footprint in closed form?
fn fp_slab_clear(a: &Footprint, b: &Footprint) -> bool {
    let d = [a.o[0] - b.o[0], a.o[1] - b.o[1], a.o[2] - b.o[2]];
    let z0 = d[0] * b.n[0] + d[1] * b.n[1] + d[2] * b.n[2];
    let zu = a.tu[0] * b.n[0] + a.tu[1] * b.n[1] + a.tu[2] * b.n[2];
    let zv = a.tv[0] * b.n[0] + a.tv[1] * b.n[1] + a.tv[2] * b.n[2];
    let amp = if a.kind == "disc" {
        a.hw * hypot2(zu, zv)
    } else {
        a.hw * zu.abs() + a.hh * zv.abs()
    };
    z0 - amp > b.ztol || z0 + amp < -b.ztol
}

/// `_fp_relation` (`evaluator.py`): the interaction between two footprints, in
/// CLOSED FORM — every verdict is a function of the two outlines, never of a
/// probe count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Disjoint,
    AInB,
    BInA,
    Straddle,
    Coincident,
}

/// `same_host` says that both marks are on one host surface value.
pub fn fp_relation(a: &Footprint, b: &Footprint, same_host: bool) -> Relation {
    if let (true, Some(own), Some(st)) = (same_host, &a.sticker, &b.sticker) {
        // two marks that are far apart: the outline of one can go round the far point of the
        // other
        let near = hypot2(a.hw, a.hh) + hypot2(b.hw, b.hh);
        if crate::vecnorm::dist3(a.o, b.o) > near {
            return Relation::Disjoint;
        }
        let (ax, ay, ..) = a.plane;
        let (x, y) = own.find_in(st, ax, ay);
        let (x0, y0, ..) = b.plane;
        if hypot2(x - x0, y - y0) > near {
            return Relation::Disjoint;
        }
        let m = COINCIDENCE_EPS_FRAC * a.hw.max(a.hh).max(b.hw).max(b.hh);
        return region_relation(&loops_on_sticker(a, st), &loops_on_sticker(b, st), m);
    }
    if a.n[0] * b.n[0] + a.n[1] * b.n[1] + a.n[2] * b.n[2] < a.ndot.min(b.ndot) {
        return Relation::Disjoint;
    }
    let m = COINCIDENCE_EPS_FRAC * a.hw.max(a.hh).max(b.hw).max(b.hh);
    let region = a.region.is_some() || b.region.is_some();
    if region && same_host {
        return region_relation(&loops_on_chart(a, b), &fp_loops(b), m);
    }
    if !fp_parallel(a, b) {
        if fp_slab_clear(a, b) && fp_slab_clear(b, a) {
            return Relation::Disjoint;
        }
        return Relation::Straddle;
    }
    if region {
        let z0 = fp_plane_offset(a, b).abs();
        if z0 > b.ztol && z0 > a.ztol {
            return Relation::Disjoint;
        }
        return region_relation(&loops_in(a, b), &fp_loops(b), m);
    }
    // parallel planes: one plane offset, then exact 2-D. `off_a` says a's whole
    // footprint sits outside b's slab, so `fp_side` scores every point of it −1
    let z0 = fp_plane_offset(a, b).abs();
    let (off_a, off_b) = (z0 > b.ztol, z0 > a.ztol);
    let (out_a, out_b) = (fp_outline(a, b), fp_outline(b, a));
    if !(off_a && off_b) && fp_run_together(b, &out_a, m) {
        return Relation::Coincident;
    }
    let (ca, cb) = (fp_side(b, a.o, m), fp_side(a, b.o, m));
    if ca > 0 && fp_all_inside(b, &out_a, m) {
        return Relation::AInB;
    }
    if cb > 0 && fp_all_inside(a, &out_b, m) {
        return Relation::BInA;
    }
    if ca < 0
        && cb < 0
        && (off_a || fp_all_outside(b, &out_a, m))
        && (off_b || fp_all_outside(a, &out_b, m))
    {
        return Relation::Disjoint;
    }
    Relation::Straddle
}

/// `_fp_loops`: the closed polygons of a footprint in its own tangent frame, as the relief
/// builds it.
fn fp_loops(fp: &Footprint) -> Loops {
    if let Some(g) = &fp.region {
        return g.coarse.clone();
    }
    if fp.kind == "disc" {
        let at = |i: usize| {
            let a = std::f64::consts::TAU * i as f64 / 48.0;
            (fp.hw * libm::cos(a), fp.hw * libm::sin(a))
        };
        return vec![(0..48).map(at).collect()];
    }
    let (hw, hh) = (fp.hw, fp.hh);
    vec![vec![(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]]
}

/// `_loops_in`: the loops of footprint `a` in the tangent frame of `b`, in parallel planes.
fn loops_in(a: &Footprint, b: &Footprint) -> Loops {
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let d = [a.o[0] - b.o[0], a.o[1] - b.o[1], a.o[2] - b.o[2]];
    let (cx, cy) = (dot(d, b.tu), dot(d, b.tv));
    let (ux, uy) = (dot(a.tu, b.tu), dot(a.tu, b.tv));
    let (vx, vy) = (dot(a.tv, b.tu), dot(a.tv, b.tv));
    let to = |(x, y): P2| (cx + x * ux + y * vx, cy + x * uy + y * vy);
    fp_loops(a).into_iter().map(|c| c.into_iter().map(to).collect()).collect()
}

/// `_loops_on_sticker`: the loops of footprint `fp` in the chart `st` of a sticker on the same
/// face. A straight edge of one chart is a curve in the other, so a long edge gives more points.
pub fn loops_on_sticker(fp: &Footprint, st: &Sticker) -> Loops {
    let (x0, y0, (cs, sn), _) = fp.plane;
    let to = |(x, y): P2| (x0 + x * cs - y * sn, y0 + x * sn + y * cs);
    let loops: Loops =
        fp_loops(fp).into_iter().map(|c| c.into_iter().map(to).collect()).collect();
    let Some(own) = fp.sticker.as_ref().filter(|o| o.anchor != st.anchor) else { return loops };
    let step = fp.hw.max(fp.hh) / 8.0;
    let moved = |c: &Vec<P2>| -> Vec<P2> {
        let mut out = Vec::new();
        for i in 0..c.len() {
            let (p, q) = (c[i], c[(i + 1) % c.len()]);
            let n = (hypot2(q.0 - p.0, q.1 - p.1) / step).ceil().max(1.0);
            for k in 0..n as usize {
                let k = k as f64;
                let at = (p.0 + (q.0 - p.0) * k / n, p.1 + (q.1 - p.1) * k / n);
                out.push(own.find_in(st, at.0, at.1));
            }
        }
        out
    };
    loops.iter().map(moved).collect()
}

/// `_placed_marks`: `(chart, mark, sticker)` for each anchor of `mark` on the face `ch`. A face
/// with a flat development holds all of them in one chart. On a cone or a sphere each anchor has
/// its own, and the place of the shape about its anchor is in metres there.
pub fn placed_marks(
    ch: &Chart,
    mark: &crate::eval::Mark,
    name: &str,
    relief: bool,
) -> Result<Vec<(Option<Sticker>, MarkGeom)>, String> {
    if ch.metric {
        return Ok(mark.instances(ch).iter().map(|m| (None, m.geom())).collect());
    }
    let mut out = Vec::new();
    let who = if name == "?" { "a mark".into() } else { format!("the mark '{name}'") };
    for (i, (u, v)) in mark.positions().into_iter().enumerate() {
        let st = Sticker::new(ch, u, v).ok_or_else(|| no_mark_here(ch))?;
        let m = mark.at_anchor(i).instances(&st.chart()).swap_remove(0).geom();
        let fp = relief_footprint(&st.chart(), &m, 0.0, "emboss");
        let pts: Vec<P2> = loops_on_sticker(&fp, &st).into_iter().flatten().collect();
        let far = pts.iter().map(|p| hypot2(p.0, p.1)).fold(0.0, f64::max);
        if st.is_tube() {
            if !pts.iter().all(|p| st.fits(p.0, p.1, 1.0)) {
                return Err(format!(
                    "E-CAP: {who} goes more than half way round this tube and would meet \
                     itself, or the rail has a corner below it. Half of the way round is {:.3} m. \
                     Make the mark smaller, or move its anchor (§3.9)",
                    st.reach
                ));
            }
        } else if far > 0.999 * st.reach {
            return Err(format!(
                "E-CAP: {who} reaches {far:.3} m from its anchor and would meet itself on \
                 this face, where at most {:.3} m fits. Make it smaller, or lay a row of marks \
                 around the body (§3.9)",
                st.reach
            ));
        }
        if relief && !pts.iter().all(|p| st.holds(p.0, p.1)) {
            return Err(format!(
                "E-CAP: {who} goes past the edge of its face, and a relief has no \
                 surface there. Move its anchor, or make it smaller (§3.9)"
            ));
        }
        out.push((Some(st), m));
    }
    Ok(out)
}

/// `_group_sticker`: the one chart for marks that overlap on a cone or a sphere, that of the
/// mark in the middle. A row can overlap in a chain that goes round the body, and no one chart
/// holds it.
pub(crate) fn group_sticker<'a>(marks: &[&'a crate::eval::GroupRec]) -> Result<&'a Sticker, String> {
    let far = |st: &Sticker| {
        let to = |f: &Footprint| {
            let (own, (u, v, ..)) = (f.sticker.as_ref().unwrap_or(st), f.plane);
            let (x, y) = own.find_in(st, u, v);
            hypot2(x, y) + hypot2(f.hw, f.hh)
        };
        marks.iter().map(|m| to(&m.fp)).fold(0.0, f64::max)
    };
    let mut all = marks.iter().filter_map(|m| m.fp.sticker.as_ref());
    let mut best = all.next().ok_or("a sticker is missing")?;
    for st in all {
        if far(st) < far(best) * (1.0 - 1e-9) {
            best = st;
        }
    }
    let holds = if best.is_tube() {
        let mut all = marks.iter().flat_map(|m| loops_on_sticker(&m.fp, best)).flatten();
        all.all(|p| best.fits(p.0, p.1, 1.0))
    } else {
        far(best) <= 0.5 * best.reach
    };
    if marks.len() > 1 && !holds {
        let mut names: Vec<&str> = Vec::new();
        for m in marks {
            if !names.contains(&m.name.as_str()) {
                names.push(&m.name);
            }
        }
        return Err(format!(
            "E-CAP: the marks '{}' overlap in a chain that goes too far round the body. Leave a \
             gap between the marks of the row (§3.9)",
            names.join("', '")
        ));
    }
    Ok(best)
}

/// `_loops_on_chart`: the loops of footprint `a` in the frame of `b`, in the plane of the one
/// chart that holds both. The wall of a cylinder unrolls to that plane, so two marks on it
/// compare exactly as two marks on a flat face do.
fn loops_on_chart(a: &Footprint, b: &Footprint) -> Loops {
    let ((ax, ay, (ac, as_), round), (bx, by, (cs, sn), _)) = (a.plane, b.plane);
    let (mut dx, dy) = (ax - bx, ay - by);
    if round != 0.0 {
        dx -= round * (dx / round + 0.5).floor(); // the near way round
    }
    let (cx, cy) = (dx * cs + dy * sn, dy * cs - dx * sn);
    let (ct, st) = (ac * cs + as_ * sn, as_ * cs - ac * sn);
    let to = |(x, y): P2| (cx + x * ct - y * st, cy + x * st + y * ct);
    fp_loops(a).into_iter().map(|c| c.into_iter().map(to).collect()).collect()
}

/// `_region_relation`: [`fp_relation`] of two outlines in one plane when one of them is any
/// region. Each verdict comes from the edges of the two.
fn region_relation(la: &Loops, lb: &Loops, m: f64) -> Relation {
    let edges = |ls: &Loops| -> Vec<(P2, P2)> {
        ls.iter().flat_map(|c| (0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()]))).collect()
    };
    let eb = edges(lb);
    let v = |p: P2| [p.0, p.1];
    let mut near = false;
    for (p0, p1) in edges(la) {
        let lo = (p0.0.min(p1.0) - m, p0.1.min(p1.1) - m);
        let hi = (p0.0.max(p1.0) + m, p0.1.max(p1.1) + m);
        for &(q0, q1) in &eb {
            if q0.0.max(q1.0) < lo.0
                || q0.0.min(q1.0) > hi.0
                || q0.1.max(q1.1) < lo.1
                || q0.1.min(q1.1) > hi.1
            {
                continue;
            }
            if segs_run_together(v(p0), v(p1), v(q0), v(q1), m) {
                return Relation::Coincident;
            }
            near = true;
        }
    }
    if near {
        return Relation::Straddle;
    }
    let inside = |of: &Loops, ls: &Loops| -> Vec<bool> {
        of.iter().map(|c| inside_loops(ls, c[0])).collect()
    };
    let a_in = inside(la, lb);
    if a_in.iter().all(|&i| i) {
        return Relation::AInB;
    }
    let b_in = inside(lb, la);
    if b_in.iter().all(|&i| i) {
        return Relation::BInA;
    }
    if a_in.into_iter().chain(b_in).any(|i| i) {
        Relation::Straddle
    } else {
        Relation::Disjoint
    }
}

/// The error for a mark on a face that has no flat development. The reason of the chart can
/// end in advice for a mounting (`spread`), which does not help a mark.
pub fn no_mark_here(ch: &Chart) -> String {
    let why = ch.metric_reason.as_str();
    let why = why.strip_suffix(" — use `spread`").unwrap_or(why);
    let why = why.strip_suffix("; use `spread`").unwrap_or(why);
    format!(
        "E-CAP: a mark lies on a flat face, or on the wall of a cylinder, a cone, a sphere or a \
         swept tube, and {why} (§3.9)"
    )
}

/// Chart the host surface value of a mark (`_chart.surface_chart(env, mark.host)`).
pub fn chart_host(host: &Geo) -> Chart {
    surface_chart(host)
}

// --------------------------------------------------------------------------- //
//  §3.9 region ARRANGEMENT (`aitna/bpy/arrange.py`) — the interacting/          //
//  overlapping-marks path. Two-D exact arrangement of footprint outlines →     //
//  (raised, cut) proto-meshes. Pure arithmetic, byte-exact tier.               //
// --------------------------------------------------------------------------- //

use crate::vecnorm::sum as neumaier_sum;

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
fn inside_loops(loops: &[Vec<P2>], p: P2) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    const UP: [f64; 3] = [0.0, 0.0, 1.0];
    const TU: [f64; 3] = [1.0, 0.0, 0.0];
    const TV: [f64; 3] = [0.0, 1.0, 0.0];

    /// A mark stands upright on each wall and slope, and it is never mirrored.
    #[test]
    fn a_mark_stands_upright() {
        let (cross, dot) = (
            |a: [f64; 3], b: [f64; 3]| {
                [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
            },
            |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2],
        );
        for i in 0..200 {
            let (a, b) = (f64::from(i) * 0.7, (f64::from(i) * 0.31).sin());
            let r = (1.0 - b * b).sqrt();
            let n = [r * a.cos(), r * a.sin(), b];
            // any pair of axes of the face
            let t = cross(n, if i % 2 == 0 { UP } else { TV });
            let l = dot(t, t).sqrt();
            let tu = t.map(|k| k / l);
            let tv = cross(n, tu);
            let (c, s) = upright(n, tu, tv);
            assert!((c * c + s * s - 1.0).abs() < 1e-12);
            if n[2].abs() > n[0].abs().max(n[1].abs()) {
                assert_eq!((c, s), (1.0, 0.0));
                continue;
            }
            let x = [0, 1, 2].map(|k| c * tu[k] + s * tv[k]);
            let y = [0, 1, 2].map(|k| c * tv[k] - s * tu[k]);
            assert!(x[2].abs() < 1e-8 && y[2] > 0.5, "{n:?}: {x:?} {y:?}");
        }
        // the front of a body: the chart runs down there
        assert_eq!(upright([0.0, 1.0, 0.0], TU, [0.0, 0.0, -1.0]), (-1.0, 0.0));
    }

    #[allow(clippy::too_many_arguments)]
    fn fp(
        o: [f64; 3],
        n: [f64; 3],
        tu: [f64; 3],
        tv: [f64; 3],
        kind: &str,
        hw: f64,
        hh: f64,
        dz: f64,
        ztol: f64,
        ndot: f64,
    ) -> Footprint {
        Footprint {
            o,
            n,
            tu,
            tv,
            kind: kind.to_string(),
            hw,
            hh,
            dz,
            ztol,
            ndot,
            region: None,
            plane: (0.0, 0.0, (1.0, 0.0), 0.0),
            sticker: None,
        }
    }

    fn flat(kind: &str, o: [f64; 3], hw: f64, hh: f64, dz: f64) -> Footprint {
        fp(o, UP, TU, TV, kind, hw, hh, dz, 1e-5, 0.999)
    }

    /// The §3.9 relation LATTICE, one exact-value case per shape pair — the byte
    /// twin of `test_eval.py::test_relief_fp_relation` (D6). Every verdict is a
    /// closed-form consequence of the two outlines: no probe count enters, and
    /// the TIES (tangency, an edge exactly on a rim) are exact, so the boundary
    /// convention is the one the numbers state.
    #[test]
    fn fp_relation_lattice_is_closed_form() {
        let quad = |x: f64, y: f64, hw: f64, hh: f64| flat("quad", [x, y, 0.0], hw, hh, 0.02);
        let disc = |x: f64, y: f64, r: f64| flat("disc", [x, y, 0.0], r, r, 0.02);
        let rel = |a: &Footprint, b: &Footprint| {
            let (r1, r2) = (fp_relation(a, b, false), fp_relation(b, a, false));
            let flip = match r1 {
                Relation::AInB => Relation::BInA,
                Relation::BInA => Relation::AInB,
                other => other,
            };
            assert_eq!(r2, flip, "relation is not order-independent: {r1:?}/{r2:?}");
            r1
        };

        // disc vs disc. m = COINCIDENCE_EPS_FRAC × the largest half-extent.
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.2), &disc(1.0, 0.0, 0.1)),
            Relation::Disjoint
        );
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.1), &disc(0.0, 0.0, 0.3)),
            Relation::AInB
        );
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.2), &disc(0.25, 0.0, 0.2)),
            Relation::Straddle
        );
        // concentric within the band (m ≈ 1.0e-4, the radii 5e-5 apart)
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.2), &disc(0.0, 0.0, 0.20005)),
            Relation::Coincident
        );
        // EXACT tangency, both flavours: the rims meet at one point, so no
        // stretch runs together and no containment holds by more than the band
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.2), &disc(0.3, 0.0, 0.1)),
            Relation::Straddle
        );
        assert_eq!(
            rel(&disc(0.2, 0.0, 0.1), &disc(0.0, 0.0, 0.3)),
            Relation::Straddle
        );

        // disc vs quad
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.1), &quad(0.0, 0.0, 0.3, 0.3)),
            Relation::AInB
        );
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.5), &quad(0.5, 0.0, 0.1, 0.1)),
            Relation::Straddle
        );
        // a small pad butted on the rim: its left edge (x = 0.5, |y| ≤ 0.002)
        // stays inside [r−m, r+m] = [0.49975, 0.50025] over its whole length
        assert_eq!(
            rel(&disc(0.0, 0.0, 0.5), &quad(0.502, 0.0, 0.002, 0.002)),
            Relation::Coincident
        );

        // quad vs quad: an edge pair NEARLY parallel (1e-4 rad) but within the
        // band over the whole shared stretch — a degenerate zero-width wall
        let th: f64 = 1e-4;
        let mut tilted = quad(0.4, 0.0, 0.2, 0.2);
        tilted.tu = [libm::cos(th), libm::sin(th), 0.0];
        tilted.tv = [-libm::sin(th), libm::cos(th), 0.0];
        assert_eq!(rel(&quad(0.0, 0.0, 0.2, 0.2), &tilted), Relation::Coincident);

        // degenerate branch: a zero-size footprint has no positive-length stretch
        assert_eq!(
            rel(&quad(0.0, 0.0, 0.2, 0.2), &quad(0.2, 0.0, 0.0, 0.0)),
            Relation::Straddle
        );

        // parallel planes, offset past the slack: `fp_side` scores every point −1
        let mut lifted = quad(0.0, 0.0, 0.2, 0.2);
        lifted.o = [0.0, 0.0, 0.01];
        assert_eq!(rel(&quad(0.0, 0.0, 0.2, 0.2), &lifted), Relation::Disjoint);

        // planes NOT parallel (1° apart, inside the face gate): the slab decides
        let (c, s) = (libm::cos(1.0f64.to_radians()), libm::sin(1.0f64.to_radians()));
        let mut tip = quad(0.0, 0.0, 0.2, 0.2);
        tip.n = [0.0, -s, c];
        tip.tv = [0.0, c, s];
        assert_eq!(rel(&quad(0.0, 0.0, 0.2, 0.2), &tip), Relation::Straddle);
        let mut far_tip = tip.clone();
        far_tip.o = [0.0, 0.0, 0.05];
        assert_eq!(rel(&quad(0.0, 0.0, 0.2, 0.2), &far_tip), Relation::Disjoint);
    }

    fn assert_bits(what: &str, got: [f64; 3], want: [f64; 3]) {
        for k in 0..3 {
            assert_eq!(
                got[k].to_bits(),
                want[k].to_bits(),
                "{what}: [{k}]: {:?} != ref {:?}  (got {:?}, ref {:?})",
                got[k],
                want[k],
                got,
                want
            );
        }
    }

    /// BIT-EXACT GATE for [`relieved`] (`Env._relieved`, `evaluator.py:437`)
    /// against CPython-minted expectations.
    ///
    /// `control_pedestal`'s three footprints are the REAL ones, harvested by
    /// running the reference's `_eval_assembly_graph` and reading
    /// `env._relief_footprints` — a nested engrave (`pressed_ring`, dz −0.015)
    /// and emboss (`raised_boss`, dz +0.05) on the top cap, plus the curved
    /// `label_panel` on the cylinder wall (dz +0.008, ztol/ndot from the
    /// sagitta). The `pedestal_center_seat` case is exactly the origin that
    /// `attach housing to:(column_top @ center)` seats on: the reference's
    /// `local_attach_mats["housing"]` translation is
    /// `(0, 0, 0.29500000000000004)`, i.e. 0.26 + (−0.015 + 0.05), and a no-op
    /// `_relieved` would silently leave it at 0.26.
    ///
    /// MINT RECIPE (normative-first — every expectation below is a CPython
    /// `repr()`, none was read off this port), from the repo root with
    /// `PYTHONPATH=.`:
    ///
    /// ```text
    /// from aitna import parser as P, ast as A
    /// from aitna.bpy import evaluator as E
    /// prog = P.parse(open('aitna/eval/programs/control_pedestal.aitna').read())
    /// sd   = [n for n in prog if isinstance(n, A.ShapeDef)][0]
    /// env  = E.Env(sd, {}, base_dir=None, outer=E._file_scope(prog, None))
    /// E._eval_assembly_graph(sd, env, strict=True)
    /// print(env._relief_footprints)                 # the pedestal fixtures
    /// e = E.Env.__new__(E.Env); e._relief_footprints = [...]
    /// print(repr(e._relieved(o, n)))                # one case
    /// ```
    ///
    /// TEETH VERIFIED by perturbation — each line is one edit to [`relieved`] and
    /// the case + values it then fails at:
    ///
    /// ```text
    /// return `o` unconditionally (the pre-port no-op)
    ///     pedestal_center_seat[2]    0.26   vs 0.29500000000000004
    /// `total = total.max(fp.dz)` instead of `+=` (max, not additive)
    ///     pedestal_center_seat[2]    0.31   vs 0.29500000000000004
    /// fold with `pathmath::neumaier_sum` instead of the naive `+=`
    ///     fold_order_big_one_neg[2]  1.0    vs 0.0
    /// `<= fp.ndot` instead of `< fp.ndot` (the orientation gate is strict)
    ///     disc_ndot_exact[2]         0.26   vs 0.30995
    /// `>= fp.ztol` instead of `> fp.ztol` (the surface gate is strict)
    ///     ztol_exact[2]              1e-5   vs 0.050010000000000006
    /// `< fp.hw * fp.hw` instead of `<=` (the disc boundary is inclusive)
    ///     disc_boundary_exact[2]     0.26   vs 0.31
    /// `y.abs() <= fp.hw` instead of `fp.hh` (an hh/hw swap)
    ///     quad_out_v[2]              0.245  vs 0.26
    /// drop the `kind == "disc"` branch (treat every footprint as a quad)
    ///     disc_corner_out[2]         0.31   vs 0.26
    /// drop the `total != 0.0` guard and displace unconditionally
    ///     cancel_to_zero[0]          +0.0   vs -0.0  (BIT-compared, not value-compared)
    /// read `x`/`y` from the swapped tangents (`tv`/`tu`)
    ///     quad_corner_exact[2]       0.26   vs 0.245
    /// ```
    ///
    /// NOT a tooth: reversing `d` to `fo − o` passes, and correctly so — every
    /// membership test (`|z|`, `|x|`, `|y|`, `x²+y²`) is EVEN in `d`, so the
    /// difference's sign is unobservable here (it is in `_fp_side` too).
    #[test]
    fn relieved_matches_cpython_bit_exact() {
        // --- control_pedestal, harvested from the reference assembly graph ---
        let pedestal = vec![
            fp(
                [0.0, 0.0, 0.26],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                "disc",
                0.31200000000000006,
                0.31200000000000006,
                -0.015,
                1e-05,
                0.999,
            ),
            fp(
                [0.0, 0.0, 0.26],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                "disc",
                0.16000000000000003,
                0.16000000000000003,
                0.05,
                1e-05,
                0.999,
            ),
            fp(
                [0.4, 0.0, 0.13],
                [1.0, 0.0, 0.0],
                [-0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                "quad",
                0.24,
                0.07150000000000001,
                0.008,
                0.0739617418357787,
                0.802543626311546,
            ),
        ];

        let disc = flat("disc", [0.0, 0.0, 0.26], 0.3, 0.3, 0.05);
        // a NON-SQUARE quad: hw != hh, so an hw/hh swap is detectable
        let quad = flat("quad", [0.1, 0.2, 0.26], 0.25, 0.125, -0.015);
        // DISC's extents with kind="quad": the corner (0.29,0.29) is inside this
        // and outside `disc` — pins the kind branch
        let square = flat("quad", [0.0, 0.0, 0.26], 0.3, 0.3, 0.05);
        let cancel_a = flat("quad", [0.0, 0.0, 0.0], 1.0, 1.0, 0.25);
        let cancel_b = flat("disc", [0.0, 0.0, 0.0], 0.5, 0.5, -0.25);
        // ORDER-SENSITIVE: (1e16 + 1.0) − 1e16 == 0.0 but 1e16 − 1e16 + 1.0 == 1.0
        let big_p = flat("quad", [0.0, 0.0, 0.0], 1.0, 1.0, 1e16);
        let one = flat("quad", [0.0, 0.0, 0.0], 1.0, 1.0, 1.0);
        let big_m = flat("quad", [0.0, 0.0, 0.0], 1.0, 1.0, -1e16);
        // `ztol` boundary probe: a footprint at z = 0 with ztol = 1e-5 exactly, so a
        // sample at z = ±1e-5 sits EXACTLY on the tolerance (`>` is strict → member).
        let ztol_fp = flat("quad", [0.0, 0.0, 0.0], 1.0, 1.0, 0.05);
        let oblique = fp(
            [1.0, 2.0, 3.0],
            [0.0, 0.6, 0.8],
            [1.0, 0.0, 0.0],
            [0.0, -0.8, 0.6],
            "quad",
            0.4,
            0.4,
            0.07,
            1e-5,
            0.999,
        );

        // (label, footprints, o, n, expected) — expectations are CPython repr()s.
        type Case = (&'static str, Vec<Footprint>, [f64; 3], [f64; 3], [f64; 3]);
        let cases: Vec<Case> = vec![
            // DEGENERATE: no footprints at all must be the IDENTITY (the pre-port
            // behaviour, which must not regress).
            (
                "no_footprints_empty",
                vec![],
                [1.5, -2.5, 0.26],
                UP,
                [1.5, -2.5, 0.26],
            ),
            // control_pedestal's `column_top @ center` seat: −0.015 then +0.05.
            (
                "pedestal_center_seat",
                pedestal.clone(),
                [0.0, 0.0, 0.26],
                UP,
                [0.0, 0.0, 0.29500000000000004],
            ),
            // inside the pressed ring, outside the raised boss
            (
                "pedestal_ring_only",
                pedestal.clone(),
                [0.25, 0.0, 0.26],
                UP,
                [0.25, 0.0, 0.245],
            ),
            // outside every footprint on the top cap
            (
                "pedestal_outside",
                pedestal.clone(),
                [0.35, 0.0, 0.26],
                UP,
                [0.35, 0.0, 0.26],
            ),
            // the curved label panel, sampled at its own anchor
            (
                "pedestal_wall_anchor",
                pedestal.clone(),
                [0.4, 0.0, 0.13],
                [1.0, 0.0, 0.0],
                [0.40800000000000003, 0.0, 0.13],
            ),
            // the SAME point with the top-cap normal: `ndot` rejects the wall panel
            (
                "pedestal_wall_wrong_normal",
                pedestal.clone(),
                [0.4, 0.0, 0.13],
                UP,
                [0.4, 0.0, 0.13],
            ),
            (
                "disc_center",
                vec![disc.clone()],
                [0.0, 0.0, 0.26],
                UP,
                [0.0, 0.0, 0.31],
            ),
            // EXACTLY on the disc boundary (x*x + y*y == hw*hw): `<=` includes it
            (
                "disc_boundary_exact",
                vec![disc.clone()],
                [0.3, 0.0, 0.26],
                UP,
                [0.3, 0.0, 0.31],
            ),
            // one ULP outside
            (
                "disc_boundary_out",
                vec![disc.clone()],
                [0.30000000000000004, 0.0, 0.26],
                UP,
                [0.30000000000000004, 0.0, 0.26],
            ),
            // the disc/quad branch split
            (
                "disc_corner_out",
                vec![disc.clone()],
                [0.29, 0.29, 0.26],
                UP,
                [0.29, 0.29, 0.26],
            ),
            (
                "square_corner_in",
                vec![square],
                [0.29, 0.29, 0.26],
                UP,
                [0.29, 0.29, 0.31],
            ),
            // EXACTLY on the quad boundary in BOTH axes: `<=` includes it
            (
                "quad_corner_exact",
                vec![quad.clone()],
                [0.35, 0.325, 0.26],
                UP,
                [0.35, 0.325, 0.245],
            ),
            (
                "quad_out_u",
                vec![quad.clone()],
                [0.3500000000000001, 0.325, 0.26],
                UP,
                [0.3500000000000001, 0.325, 0.26],
            ),
            (
                "quad_out_v",
                vec![quad.clone()],
                [0.35, 0.3250000000000001, 0.26],
                UP,
                [0.35, 0.3250000000000001, 0.26],
            ),
            // inside hw, past hh — an hw/hh swap would let this through
            (
                "quad_in_u_out_v",
                vec![quad.clone()],
                [0.2, 0.35, 0.26],
                UP,
                [0.2, 0.35, 0.26],
            ),
            // off the face by more than ztol
            (
                "quad_off_surface",
                vec![quad.clone()],
                [0.1, 0.2, 0.2600101],
                UP,
                [0.1, 0.2, 0.2600101],
            ),
            // off the face by LESS than ztol — still a member
            (
                "quad_within_ztol",
                vec![quad.clone()],
                [0.1, 0.2, 0.260009],
                UP,
                [0.1, 0.2, 0.24500899999999998],
            ),
            (
                "disc_flipped_normal",
                vec![disc.clone()],
                [0.0, 0.0, 0.26],
                [0.0, 0.0, -1.0],
                [0.0, 0.0, 0.26],
            ),
            // dot EXACTLY == ndot: the `<` gate is strict, so it PASSES
            (
                "disc_ndot_exact",
                vec![disc.clone()],
                [0.0, 0.0, 0.26],
                [0.0, 0.0, 0.999],
                [0.0, 0.0, 0.30995],
            ),
            (
                "disc_ndot_under",
                vec![disc.clone()],
                [0.0, 0.0, 0.26],
                [0.0, 0.0, 0.9989999999999999],
                [0.0, 0.0, 0.26],
            ),
            // OVERLAP: the field is ADDITIVE, so this must SUM (0.05 − 0.015),
            // not take the max (0.05).
            (
                "overlap_sum",
                vec![disc, quad],
                [0.1, 0.2, 0.26],
                UP,
                [0.1, 0.2, 0.29500000000000004],
            ),
            // net-zero total: `if total:` is FALSY, so `o` returns UNTOUCHED —
            // the −0.0 in x survives (a blind `o[0] + n[0]*total` makes it +0.0).
            (
                "cancel_to_zero",
                vec![cancel_a.clone(), cancel_b.clone()],
                [-0.0, 0.0, 0.0],
                UP,
                [-0.0, 0.0, 0.0],
            ),
            (
                "cancel_outer_only",
                vec![cancel_a, cancel_b],
                [0.75, 0.0, 0.0],
                UP,
                [0.75, 0.0, 0.25],
            ),
            // the fold ORDER is wire-visible, and the fold is NAIVE: a compensated
            // sum would answer 1.0 to all three.
            (
                "fold_order_big_one_neg",
                vec![big_p.clone(), one.clone(), big_m.clone()],
                [0.0, 0.0, 0.0],
                UP,
                [0.0, 0.0, 0.0],
            ),
            (
                "fold_order_one_big_neg",
                vec![one.clone(), big_p.clone(), big_m.clone()],
                [0.0, 0.0, 0.0],
                UP,
                [0.0, 0.0, 0.0],
            ),
            (
                "fold_order_big_neg_one",
                vec![big_p, big_m, one],
                [0.0, 0.0, 0.0],
                UP,
                [0.0, 0.0, 1.0],
            ),
            // EXACTLY on ztol in both directions: `> fp.ztol` is strict → member
            (
                "ztol_exact",
                vec![ztol_fp.clone()],
                [0.0, 0.0, 1e-05],
                UP,
                [0.0, 0.0, 0.050010000000000006],
            ),
            (
                "ztol_neg_exact",
                vec![ztol_fp.clone()],
                [0.0, 0.0, -1e-05],
                UP,
                [0.0, 0.0, 0.04999],
            ),
            // one ULP past ztol: rejected
            (
                "ztol_over",
                vec![ztol_fp],
                [0.0, 0.0, 1.0000000000000003e-05],
                UP,
                [0.0, 0.0, 1.0000000000000003e-05],
            ),
            // a non-axis-aligned face
            (
                "oblique_face",
                vec![oblique],
                [1.1, 2.0, 3.0],
                [0.0, 0.6, 0.8],
                [1.1, 2.042, 3.056],
            ),
        ];

        for (label, fps, o, n, want) in cases {
            assert_bits(label, relieved(&fps, o, n), want);
        }
    }
}
