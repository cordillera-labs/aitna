//! Surface charts for placement (opsem §3.8) — the FLAT tier of `aitna/bpy/chart.py`.
//!
//! A `Surface` value is a 2-parameter placement domain. [`surface_chart`] returns a
//! [`Chart`] for it: a map χ_S : [0,1]² → (origin, outward normal, in-surface tangent
//! basis) plus the extent `(E_u, E_v)`. `χ_S` is reused by `surf @ (u,v)` (a single
//! seated Frame, via [`eval`](crate::eval)) and — later — by `C … on S`.
//!
//! SCOPE (through Phase 2 Slice 4): the FLAT arms — `_flat_chart` (a bare planar
//! prim), `_planar_on_solid` (a cardinal bbox face) — plus the CURVED-HOST arms
//! `_cylindrical/_conical/_spherical_on_solid` (cyl/cone/sphere walls: cos/sin +
//! `_norm`(sqrt) only, `Shell` bore peel, periodic-u / POLES-v domains), and their
//! `_subrange` / `_side` / `_peel_xf` wrappers with `_axis_basis`. The cone stores
//! `E_v = hypot(h, dr)` faithfully but `metric=false` keeps it off the frame bytes.
//! Still stubbed (Slice 5, arc-length): `cap`/`caps`, `tubular`, and the `Sweep` /
//! `Revolve` / `Loft` / `Faces` surface VALUES — reaching one raises the reference
//! E-CAP (loud, never a silently-wrong mount).

use serde_json::Value;

use crate::geo::Geo;
use crate::geom;
use crate::mat4::{DirLaw, Mat4};
use crate::vocab;

// ---- per-axis parameter-domain topology (opsem §3.8) ------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    Bounded,
    Periodic,
    Poles,
}

// ---- tiny vec3 helpers (chart math is world-space float tuples) -------------
type V3 = [f64; 3];
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn norm(a: V3) -> V3 {
    let l = {
        let l = length(a);
        if l == 0.0 {
            1.0
        } else {
            l
        }
    };
    [a[0] / l, a[1] / l, a[2] / l]
}

/// A direction through a Mat4 (drop translation): `xf(d) − xf(0)` (`_xform_dir`).
fn xform_dir_delta(mat: &Mat4, d: V3) -> V3 {
    let o = mat.xform_point([0.0, 0.0, 0.0]);
    sub(mat.xform_point(d), o)
}

/// A frame the chart samples: `(origin, n̂, t̂_u, t̂_v)`.
pub type Frame4 = (V3, V3, V3, V3);

type SampleFn = Box<dyn Fn(f64, f64) -> Frame4>;
type ContainsFn = Box<dyn Fn(f64, f64) -> bool>;

/// χ_S plus its placement metadata. `sample(u,v)` → (origin, n̂, t̂_u, t̂_v).
pub struct Chart {
    sample_fn: SampleFn,
    pub e_u: f64,
    pub e_v: f64,
    pub charted: bool,
    pub reason: String,
    pub metric: bool,
    pub metric_reason: String,
    pub simply: bool,
    contains_fn: Option<ContainsFn>,
    pub domain_u: Domain,
    pub domain_v: Domain,
}

impl Chart {
    fn new(sample_fn: SampleFn, e_u: f64, e_v: f64) -> Chart {
        Chart {
            sample_fn,
            e_u,
            e_v,
            charted: true,
            reason: String::new(),
            metric: true,
            metric_reason: String::new(),
            simply: true,
            contains_fn: None,
            domain_u: Domain::Bounded,
            domain_v: Domain::Bounded,
        }
    }

    /// Sample the chart; a PERIODIC axis folds its coordinate into [0,1) first
    /// (matches the reference `Chart.sample`) — so a curved-host layout that runs
    /// symmetrically about its anchor, or past the seam, re-enters the ring instead
    /// of piling up at u=0. Inert on the flat (BOUNDED) tier.
    pub fn sample(&self, u: f64, v: f64) -> Frame4 {
        let u = if self.domain_u == Domain::Periodic {
            u - u.floor()
        } else {
            u
        };
        let v = if self.domain_v == Domain::Periodic {
            v - v.floor()
        } else {
            v
        };
        (self.sample_fn)(u, v)
    }

    /// `Chart.contains` — inside the [0,1]² patch (or a per-kind footprint for a
    /// round rim).
    pub fn contains(&self, u: f64, v: f64) -> bool {
        if let Some(c) = &self.contains_fn {
            return c(u, v);
        }
        (-1e-9..=1.0 + 1e-9).contains(&u) && (-1e-9..=1.0 + 1e-9).contains(&v)
    }

    /// Push the whole chart through a Mat4 (`Chart.transformed`, `chart.py:107`) —
    /// each frame component by its transformation law (normal = covector, u-tangent
    /// = vector, t_v re-derived as n × t_u to stay right-handed under reflection).
    pub fn transformed(self, mat: Mat4) -> Chart {
        let s = {
            let l = length(xform_dir_delta(&mat, [1.0, 0.0, 0.0]));
            if l == 0.0 {
                1.0
            } else {
                l
            }
        };
        let inner = self.sample_fn;
        let sample_fn: SampleFn = Box::new(move |u, v| {
            let (o, n, tu, _tv) = inner(u, v);
            let n2 = norm(mat.xform_dir(n, DirLaw::Covector));
            let tu2 = norm(mat.xform_dir(tu, DirLaw::Vector));
            (mat.xform_point(o), n2, tu2, norm(cross(n2, tu2)))
        });
        Chart {
            sample_fn,
            e_u: self.e_u * s,
            e_v: self.e_v * s,
            charted: self.charted,
            reason: self.reason,
            metric: self.metric,
            metric_reason: self.metric_reason,
            simply: self.simply,
            contains_fn: self.contains_fn,
            domain_u: self.domain_u,
            domain_v: self.domain_v,
        }
    }
}

/// An un-chartable surface (`_uncharted`): a degenerate identity chart carrying the
/// E-CAP reason. Reaching `sample`/`@` on one raises the reference's E-CAP.
fn uncharted(reason: impl Into<String>) -> Chart {
    let sample_fn: SampleFn = Box::new(|_u, _v| {
        (
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        )
    });
    Chart {
        sample_fn,
        e_u: 0.0,
        e_v: 0.0,
        charted: false,
        reason: reason.into(),
        metric: true,
        metric_reason: String::new(),
        simply: true,
        contains_fn: None,
        domain_u: Domain::Bounded,
        domain_v: Domain::Bounded,
    }
}

/// `mat_is_identity` (`chart.py:627`).
fn mat_is_identity(mat: &Mat4) -> bool {
    mat.m
        .iter()
        .zip(Mat4::IDENT.m.iter())
        .all(|(a, b)| (a - b).abs() < 1e-12)
}

/// Strip Xf transforms AND cosmetic Bevel wrappers, accumulating the transform
/// outer→inner (`_peel_xf`, `chart.py:139`).
fn peel_xf(geo: &Geo) -> (&Geo, Mat4) {
    let mut mat = Mat4::IDENT;
    let mut cur = geo;
    loop {
        match cur {
            Geo::Xf { mat: m, child: Some(c) } => {
                mat = mat.matmul(&as_mat4(m));
                cur = c;
            }
            Geo::Bevel { child: Some(c), .. } => {
                cur = c;
            }
            _ => break,
        }
    }
    (cur, mat)
}

fn as_mat4(node: &Geo) -> Mat4 {
    if let Geo::Mat4 { m } = node {
        if m.len() == 16 {
            let mut arr = [0.0f64; 16];
            arr.copy_from_slice(&m[..16]);
            return Mat4 { m: arr };
        }
    }
    Mat4::IDENT
}

// --------------------------------------------------------------------------- //
//  Per-kind charts (FLAT tier)                                                //
// --------------------------------------------------------------------------- //

/// A flat primitive: bbox-tangent chart in its local XY plane (`_flat_chart`,
/// `chart.py:171`). u = the first winding edge (polygon) else local +X; v = n̂ × t̂_u;
/// n̂ = +Z.
fn flat_chart(prim_kind: &str, params: &Value) -> Chart {
    if !vocab::is_chartable_flat_kind(prim_kind) {
        return uncharted(format!(
            "a {prim_kind} is multiply-connected / non-convex — its bbox-center is in \
             the void; use a standalone `radial count:N radius:r of {{…}}` (no `on`), \
             `@ (u,v)` on the un-holed parent, or a hole-free sub-range"
        ));
    }
    let Some((bmin, bmax)) = geom::prim_aabb(prim_kind, params) else {
        return uncharted(format!("{prim_kind} has no measurable chart"));
    };
    let (x0, y0) = (bmin[0], bmin[1]);
    let (x1, y1) = (bmax[0], bmax[1]);
    let mut cx = (x0 + x1) / 2.0;
    let mut cy = (y0 + y1) / 2.0;
    let mut e_u = x1 - x0;
    let mut e_v = y1 - y0;
    let n: V3 = [0.0, 0.0, 1.0];
    let mut t_u: V3 = [1.0, 0.0, 0.0];
    if prim_kind == "polygon" {
        if let Some(pts) = params.get("pts").and_then(Value::as_array) {
            let get = |p: &Value, i: usize| -> f64 {
                p.as_array()
                    .and_then(|a| a.get(i))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
            };
            let pt = |i: usize| -> V3 {
                let p = &pts[i];
                [get(p, 0), get(p, 1), get(p, 2)]
            };
            if !pts.is_empty() {
                let e0 = if pts.len() > 1 {
                    sub(pt(1), pt(0))
                } else {
                    [1.0, 0.0, 0.0]
                };
                if length(e0) > 1e-9 {
                    t_u = norm([e0[0], e0[1], 0.0]);
                }
                let t_v0 = cross(n, t_u);
                let us: Vec<f64> = (0..pts.len())
                    .map(|i| dot(sub(pt(i), [cx, cy, 0.0]), t_u))
                    .collect();
                let vs: Vec<f64> = (0..pts.len())
                    .map(|i| dot(sub(pt(i), [cx, cy, 0.0]), t_v0))
                    .collect();
                let umin = us.iter().cloned().fold(f64::INFINITY, f64::min);
                let umax = us.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let vmin = vs.iter().cloned().fold(f64::INFINITY, f64::min);
                let vmax = vs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                e_u = umax - umin;
                e_v = vmax - vmin;
                let shifted = add(
                    [cx, cy, 0.0],
                    add(mul(t_u, (umax + umin) / 2.0), mul(t_v0, (vmax + vmin) / 2.0)),
                );
                cx = shifted[0];
                cy = shifted[1];
            }
        }
    }
    let t_v = cross(n, t_u);
    let c: V3 = [cx, cy, 0.0];
    let (eu, ev) = (e_u, e_v);
    let sample_fn: SampleFn = Box::new(move |u, v| {
        let o = add(
            c,
            add(mul(t_u, (u - 0.5) * eu), mul(t_v, (v - 0.5) * ev)),
        );
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, e_u, e_v);
    // disc/ngon: round face → the [0,1]² corners fall outside the rim.
    if prim_kind == "disc" || prim_kind == "ngon" {
        let r = geom_param(params, "r", 0.5);
        ch.contains_fn = Some(Box::new(move |u, v| {
            ((u - 0.5) * eu).powi(2) + ((v - 0.5) * ev).powi(2) <= r * r + 1e-9
        }));
    }
    ch
}

fn geom_param(params: &Value, key: &str, default: f64) -> f64 {
    params.get(key).and_then(Value::as_f64).unwrap_or(default)
}

/// `ev._geo_centroid` (`evaluator.py:1403`): the AABB midpoint of a geo value —
/// pure arithmetic (`(lo+hi)/2` per axis; NO `dist`/summation), so it stays
/// byte-exact. `(0,0,0)` for an unmeasurable geo, matching the reference.
fn geo_centroid(geo: &Geo) -> V3 {
    match geom::geo_aabb(geo) {
        Some((lo, hi)) => [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ],
        None => [0.0, 0.0, 0.0],
    }
}

/// The selector's own `facing:` word (built into `SurfaceSel.params` at eval),
/// defaulting to `"outward"` — matching `geo.params.get("facing", facing)` in the
/// reference (a selector `facing:` WINS over the combinator's).
fn facing_of(params: &Value) -> &str {
    params.get("facing").and_then(Value::as_str).unwrap_or("outward")
}

/// 2π as the reference spells it (`TAU = 2 * math.pi`). The `std` constant is the
/// correctly-rounded 2π, which equals CPython's `2*math.pi` (an exact exponent
/// bump of the correctly-rounded π) bit-for-bit.
const TAU: f64 = std::f64::consts::TAU;

/// Two in-plane unit axes (t_u, t_v) for a face whose outward normal is N,
/// right-handed so N = t_u × t_v (`_axis_basis`, `chart.py:218`).
fn axis_basis(n: V3) -> (V3, V3) {
    let n = norm(n);
    for a in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
        if dot(a, n).abs() < 1.0 - 1e-9 {
            let t_u = norm(sub(a, mul(n, dot(a, n))));
            let t_v = norm(cross(n, t_u));
            return (t_u, t_v);
        }
    }
    // Unreachable for a real (unit) face normal.
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
}

/// `planar on <solid>` — chart a cardinal bbox face in the host's own (peeled)
/// frame, then push the chart through the host transform (`_planar_on_solid`,
/// `chart.py:436`).
fn planar_on_solid(host: &Geo, n: V3) -> Chart {
    let (base, mat) = peel_xf(host);
    let Some((bmin, bmax)) = geom::geo_aabb(base) else {
        return uncharted("planar host has no measurable extent");
    };
    let (x0, y0, z0) = (bmin[0], bmin[1], bmin[2]);
    let (x1, y1, z1) = (bmax[0], bmax[1], bmax[2]);
    let c: V3 = [(x0 + x1) / 2.0, (y0 + y1) / 2.0, (z0 + z1) / 2.0];
    let half: V3 = [(x1 - x0) / 2.0, (y1 - y0) / 2.0, (z1 - z0) / 2.0];
    let n = norm(n);
    // The normal must name a CARDINAL ±X/±Y/±Z face — else the face slide lands off
    // the geometry (a silent float). Reject an oblique normal loudly.
    if n.iter().filter(|k| k.abs() > 1e-6).count() != 1 {
        return uncharted(
            "planar on a solid charts an axis-aligned face — normal: must be a cardinal \
             ±X/±Y/±Z of the host's own frame. An OBLIQUE face (a boolean-cut wedge, a \
             lofted/tapered end) has no bounding-box face to chart, so the mount would \
             float; model the slanted surface as its own flat prim and mount on that, or \
             select an end cap with `cap on <profile-solid> at:start|end`",
        );
    }
    let face_c: V3 = [
        c[0] + n[0] * half[0],
        c[1] + n[1] * half[1],
        c[2] + n[2] * half[2],
    ];
    let (t_u, t_v) = axis_basis(n);
    let e_u = 2.0 * dot(t_u, half).abs();
    let e_v = 2.0 * dot(t_v, half).abs();
    let (eu, ev) = (e_u, e_v);
    let sample_fn: SampleFn = Box::new(move |u, v| {
        let o = add(
            face_c,
            add(mul(t_u, (u - 0.5) * eu), mul(t_v, (v - 0.5) * ev)),
        );
        (o, n, t_u, t_v)
    });
    let ch = Chart::new(sample_fn, e_u, e_v);
    if mat_is_identity(&mat) {
        ch
    } else {
        ch.transformed(mat)
    }
}

// --------------------------------------------------------------------------- //
//  Curved-host charts (cyl / cone / sphere) — Phase 2 Slice 4                 //
// --------------------------------------------------------------------------- //

/// `cylindrical on <cyl|prism | disc/annulus |> extrude | any of those |> shell>`
/// (`_cylindrical_on_solid`, `chart.py:518`). The wall develops to a metric
/// rectangle (E_u = τr, E_v = h, periodic u). `smp` is cos/sin only — the arc-
/// length τr is analytic (a multiply), never a summation. `facing:inward` charts
/// a real bore (`annulus` inner / a `shell`ed wall's `r − t`); a solid cylinder
/// has only an outer wall → E-CAP.
fn cylindrical_on_solid(host: &Geo, facing: &str) -> Chart {
    const REASON: &str = "cylindrical needs a cylinder/prism host (a `cyl`/`prism`, a \
        `disc`/`annulus` extruded into a band, or any of those `|> shell`ed); a \
        boolean-hollowed or otherwise-derived solid has no recognized wall";
    let (mut base, mut mat) = peel_xf(host);
    // `cyl |> shell t` hollows the solid to a wall: the OUTER wall stays at r, a
    // real INNER wall appears at r − t. Peel the Shell to its solid, remember t.
    let mut shell_t: Option<f64> = None;
    if let Geo::Shell { child: Some(c), thickness } = base {
        shell_t = Some(*thickness);
        let (b2, m2) = peel_xf(c);
        base = b2;
        mat = mat.matmul(&m2);
    }
    // (outer radius, height, inner-bore radius) from a cyl/prism prim, or a
    // disc/annulus extruded into a band (whose outer radius IS the wall).
    let (r_out, h, mut inner) = match base {
        Geo::Prim { kind, params } if kind == "cyl" || kind == "prism" => {
            (geom_param(params, "r", 0.5), geom_param(params, "h", 1.0), None)
        }
        Geo::Extrude { profile: Some(p), height } => match p.as_ref() {
            Geo::Prim { kind, params } if kind == "disc" || kind == "annulus" => {
                let r = params
                    .get("outer")
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| geom_param(params, "r", 0.5));
                (r, *height, params.get("inner").and_then(Value::as_f64))
            }
            _ => return uncharted(REASON),
        },
        _ => return uncharted(REASON),
    };
    if let Some(t) = shell_t {
        inner = Some(r_out - t); // the `shell`ed wall's inner face is a real bore
    }
    let mut r = r_out;
    if facing == "inward" {
        match inner {
            Some(ri) => r = ri,
            None => {
                return uncharted(
                    "`facing:inward` needs a HOLLOW host with a bore — this is a solid \
                     cylinder (only an outer wall); hollow it with `|> shell t` or build \
                     it as `annulus … |> extrude` so the inner wall is real",
                )
            }
        }
    }
    let flip = if facing == "inward" { -1.0 } else { 1.0 };
    let c = geo_centroid(base); // LOCAL centroid; `mat` applies the move once
    let z0 = c[2] - h / 2.0;
    let sample_fn: SampleFn = Box::new(move |u, v| {
        let th = TAU * (u - 0.5);
        let (cs, sn) = (th.cos(), th.sin());
        let o = [c[0] + r * cs, c[1] + r * sn, z0 + v * h];
        let n = [flip * cs, flip * sn, 0.0]; // inner wall faces the axis
        let t_u = [flip * -sn, flip * cs, 0.0]; // flip a tangent too → RH frame
        let t_v = [0.0, 0.0, 1.0];
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, TAU * r, h);
    ch.domain_u = Domain::Periodic;
    if mat_is_identity(&mat) {
        ch
    } else {
        ch.transformed(mat)
    }
}

/// `conical on <cone>` (`_conical_on_solid`, `chart.py:571`). `metric=false` (a
/// cone develops to a wedge). `smp` is cos/sin + `_norm` (sqrt) only. `E_v =
/// hypot(h, dr)` is stored FAITHFULLY but, because `metric=false`, is never read
/// for a position (only the metric `gap` path divides by `E_v`, and it is blocked
/// here) — so its bits never reach a baked frame. `facing:inward` → E-CAP.
fn conical_on_solid(host: &Geo, facing: &str) -> Chart {
    let (base, mat) = peel_xf(host);
    let (r0, r1, h) = match base {
        Geo::Prim { kind, params } if kind == "cone" => (
            geom_param(params, "r0", 0.5),
            geom_param(params, "r1", 0.0),
            geom_param(params, "h", 1.0),
        ),
        _ => return uncharted("conical needs a cone host"),
    };
    if facing == "inward" {
        return uncharted(
            "`facing:inward` has no chartable inner wall on a cone — a hollow cone is a \
             boolean (not charted). Mount on the outer wall (default)",
        );
    }
    let c = geo_centroid(base); // LOCAL centroid; `mat` applies the move once
    let z0 = c[2] - h / 2.0;
    let dr = r1 - r0;
    let sample_fn: SampleFn = Box::new(move |u, v| {
        let th = TAU * (u - 0.5);
        let (cs, sn) = (th.cos(), th.sin());
        let r = r0 + dr * v;
        let o = [c[0] + r * cs, c[1] + r * sn, z0 + v * h];
        let n = norm([h * cs, h * sn, -dr]);
        let t_u = [-sn, cs, 0.0];
        let t_v = norm([dr * cs, dr * sn, h]);
        (o, n, t_u, t_v)
    });
    // E_v = hypot(h, dr): ported faithfully, but metric=false keeps it off the frame.
    let mut ch = Chart::new(sample_fn, TAU * (r0 + r1) / 2.0, h.hypot(dr));
    ch.metric = false;
    ch.metric_reason =
        "a cone develops to a wedge — circumference varies with height; use `spread`".into();
    ch.domain_u = Domain::Periodic;
    if mat_is_identity(&mat) {
        ch
    } else {
        ch.transformed(mat)
    }
}

/// `spherical on <sphere>` (`_spherical_on_solid`, `chart.py:601`). `metric=false`
/// (doubly curved), periodic u, POLES v (degenerate at ψ=0 and ψ=π). `smp` is
/// sin/cos only; `E_u = τr`, `E_v = πr` are analytic multiplies (no summation).
/// `facing:inward` → E-CAP.
fn spherical_on_solid(host: &Geo, facing: &str) -> Chart {
    let (base, mat) = peel_xf(host);
    let r = match base {
        Geo::Prim { kind, params } if kind == "sphere" => geom_param(params, "r", 0.5),
        _ => return uncharted("spherical needs a sphere host"),
    };
    if facing == "inward" {
        return uncharted(
            "`facing:inward` has no chartable inner wall on a sphere — a hollow sphere is \
             a boolean (not charted). Mount on the outer face (default)",
        );
    }
    let c = geo_centroid(base); // LOCAL centroid; `mat` applies the move once
    let pi = std::f64::consts::PI;
    let sample_fn: SampleFn = Box::new(move |u, v| {
        let phi = TAU * (u - 0.5);
        let psi = pi * v;
        let (sp, cp) = (psi.sin(), psi.cos());
        let (cs, sn) = (phi.cos(), phi.sin());
        let dir = [sp * cs, sp * sn, cp];
        let o = add(c, mul(dir, r));
        let t_u = [-sn, cs, 0.0];
        let t_v = [cp * cs, cp * sn, -sp];
        (o, dir, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, TAU * r, pi * r);
    ch.metric = false;
    ch.metric_reason = "a sphere is doubly-curved — no metric chart; use `spread`".into();
    ch.domain_u = Domain::Periodic;
    ch.domain_v = Domain::Poles;
    if mat_is_identity(&mat) {
        ch
    } else {
        ch.transformed(mat)
    }
}

// --------------------------------------------------------------------------- //
//  Sub-range and side wrappers                                                //
// --------------------------------------------------------------------------- //

/// `_subrange` (`chart.py:1005`): restrict + rescale the parent chart.
fn subrange(parent: Chart, u0: f64, u1: f64, v0: f64, v1: f64) -> Chart {
    if !parent.charted {
        return parent;
    }
    let e_u = parent.e_u * (u1 - u0);
    let e_v = parent.e_v * (v1 - v0);
    let metric = parent.metric;
    let metric_reason = parent.metric_reason.clone();
    // a PROPER sub-window of a periodic axis no longer wraps; a full [0,1] keeps it.
    let restrict = |dom: Domain, lo: f64, hi: f64| -> Domain {
        let full = lo.abs() < 1e-9 && (hi - 1.0).abs() < 1e-9;
        if full {
            dom
        } else {
            Domain::Bounded
        }
    };
    let domain_u = restrict(parent.domain_u, u0, u1);
    let domain_v = restrict(parent.domain_v, v0, v1);
    let inner = parent;
    let sample_fn: SampleFn = Box::new(move |u, v| {
        inner.sample(u0 + (u1 - u0) * u, v0 + (v1 - v0) * v)
    });
    Chart {
        sample_fn,
        e_u,
        e_v,
        charted: true,
        reason: String::new(),
        metric,
        metric_reason,
        simply: true,
        contains_fn: None,
        domain_u,
        domain_v,
    }
}

/// `_side` (`chart.py:1031`): `.front` = the parent; `.back` flips one tangent so
/// n̂ stays outward (the layout mirrors in u).
fn side(parent: Chart, which: &str) -> Chart {
    if !parent.charted || which == "front" {
        return parent;
    }
    let (e_u, e_v) = (parent.e_u, parent.e_v);
    let metric = parent.metric;
    let metric_reason = parent.metric_reason.clone();
    let (domain_u, domain_v) = (parent.domain_u, parent.domain_v);
    let simply = parent.simply;
    let inner = parent;
    let sample_fn: SampleFn = Box::new(move |u, v| {
        let (o, n, tu, tv) = inner.sample(1.0 - u, v);
        (o, mul(n, -1.0), mul(tu, -1.0), tv)
    });
    Chart {
        sample_fn,
        e_u,
        e_v,
        charted: true,
        reason: String::new(),
        metric,
        metric_reason,
        simply,
        contains_fn: None,
        domain_u,
        domain_v,
    }
}

// --------------------------------------------------------------------------- //
//  Dispatch                                                                   //
// --------------------------------------------------------------------------- //

/// Resolve a surface value to its Chart (opsem §3.8). FLAT tier only — the curved
/// arms are explicit `uncharted` stubs (see the module header).
pub fn surface_chart(geo: &Geo) -> Chart {
    match geo {
        Geo::SubSurf { base, u0, u1, v0, v1 } => {
            let Some(b) = base else {
                return uncharted("sub-range of an empty surface");
            };
            let parent = surface_chart(b);
            subrange(parent, *u0, *u1, *v0, *v1)
        }
        Geo::SideRef { base, side: s } => {
            let Some(b) = base else {
                return uncharted("side of an empty surface");
            };
            let parent = surface_chart(b);
            side(parent, s)
        }
        Geo::Xf { .. } | Geo::Bevel { .. } => {
            // peel transforms AND a cosmetic bevel off a surface VALUE, then push
            // the chart through the accumulated transform.
            let (base, mat) = peel_xf(geo);
            let ch = surface_chart(base);
            if ch.charted {
                ch.transformed(mat)
            } else {
                ch
            }
        }
        Geo::SurfaceSel { kind, host, params } => {
            let Some(host) = host else {
                return uncharted(format!("{kind} has no host to chart"));
            };
            match kind.as_str() {
                "planar" => {
                    let n = params
                        .get("normal")
                        .and_then(|v| v.as_array())
                        .and_then(|a| {
                            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
                        })
                        .unwrap_or([0.0, 0.0, 1.0]);
                    planar_on_solid(host, n)
                }
                // Curved-host arms (Phase 2 Slice 4). The SurfaceSel carries its own
                // `facing:` (built at eval); the reference `surface_chart` lets that
                // selector `facing:` WIN over the combinator's, so read it here.
                "cylindrical" => cylindrical_on_solid(host, facing_of(params)),
                "conical" => conical_on_solid(host, facing_of(params)),
                "spherical" => spherical_on_solid(host, facing_of(params)),
                // `cap`/`caps` (end-cap profile chart) and `tubular` (swept tube) stay
                // Slice 5 stubs — reaching one raises the reference E-CAP.
                "cap" | "caps" => uncharted(
                    "`cap`/`caps` charts are not ported yet (Phase 2 Slice 5): an end-cap \
                     needs the profile-along-an-axis chart",
                ),
                "tubular" => uncharted(
                    "`tubular` charts are not ported yet (Phase 2 Slice 5): a swept tube \
                     wall needs the arc-length section-frame tier",
                ),
                other => uncharted(format!("unknown surface selector {other}")),
            }
        }
        Geo::Prim { kind, params } => {
            if vocab::is_flat_surface_kind(kind) {
                flat_chart(kind, params)
            } else {
                uncharted(format!("a {kind} is a solid, not a mountable surface"))
            }
        }
        // CURVED / composite surface values — not ported in Slice 1.
        Geo::Sweep { .. } => uncharted(
            "sweep-ribbon / tube charts are not ported yet (Phase 2 Slice 3+)",
        ),
        Geo::Op { op, .. } if op == "diff" => uncharted(
            "a holed / boolean face has no single chart — mount a world-space `ring`, or \
             a hole-free sub-range",
        ),
        _ => uncharted("not a charted surface"),
    }
}
