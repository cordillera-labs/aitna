//! Surface charts for placement (opsem §3.8) — the FLAT tier of `aitna/bpy/chart.py`.
//!
//! A `Surface` value is a 2-parameter placement domain. [`surface_chart`] returns a
//! [`Chart`] for it: a map χ_S : [0,1]² → (origin, outward normal, in-surface tangent
//! basis) plus the extent `(E_u, E_v)`. `χ_S` is reused by `surf @ (u,v)` (a single
//! seated Frame, via [`eval`](crate::eval)) and — later — by `C … on S`.
//!
//! SCOPE (through Phase 2 Slice 5a): the FLAT arms — `_flat_chart` (a bare planar
//! prim), `_planar_on_solid` (a cardinal bbox face) — plus the CURVED-HOST arms
//! `_cylindrical/_conical/_spherical_on_solid` (cyl/cone/sphere walls: cos/sin +
//! `_norm`(sqrt) only, `Shell` bore peel, periodic-u / POLES-v domains), the SWEEP
//! charts `_sweep_ribbon` (open profile → ruled ribbon) + `_sweep_tube_chart`
//! (closed section → tube/torus wall) via `_section_frames` (parallel transport,
//! atan2 + Rodrigues) and arc-length `at_u`/`rail_at`/`sec_at` (`math.dist` =
//! `vecnorm::vector_norm`, `sum()` = `neumaier_sum`), and the `tubular` selector.
//! Their `_subrange` / `_side` / `_peel_xf` wrappers with `_axis_basis`. The cone
//! stores `E_v = hypot(h, dr)` faithfully but `metric=false` keeps it off the frame
//! bytes. Slice 5b adds the `Revolve` shell (`_revolve_shell` + `_meridian_pts`:
//! `math.hypot`/`math.dist` = `vecnorm`, meridian arc-length `mer_at` + Neumaier;
//! θ=ang·u cos/sin, naive `_norm`/`_cross` frame) and the `Loft` ribbon
//! (`_loft_ribbon` over [`crate::loft`]'s pairs: `math.dist` = `vecnorm`
//! seglens + Neumaier total, lerp + finite-diff frame). Slice 5c completes the
//! analytic tier: the CAP family (`cap on X at:start|end` → `_cap_on_solid` →
//! `_cap_chart` dispatch over loft/sweep/revolve-sector/extrude/prim end caps +
//! `_cap_chart_from`/`_profile_extent`) and the `Faces` planar-cut face
//! (`_planar_cut_chart`: plane clipped to the host AABB's 12 edges, `neumaier_sum`
//! centroid). No analytic surface kind remains a "not-ported" stub — reaching an
//! `uncharted` now always means a genuine geometric E-CAP reason (loud, never a
//! silently-wrong mount).

use serde_json::{json, Value};

use crate::curve;
use crate::geo::{line_pieces, Geo, Piece};
use crate::geom;
use crate::loft;
use crate::mat4::{DirLaw, Mat4};
use crate::pathmath::{neumaier_sum, sample_polyline};
use crate::vecnorm::{dist2, dist3, hypot2};
use crate::vocab;

/// How far off its plane a revolve profile may sit and still be read as a
/// MERIDIAN (see [`meridian_exact`]). Relative to the profile's own radial
/// extent — spec §3.7.1.
const MERIDIAN_PLANARITY_REL: f64 = 1e-9;

// ---- per-axis parameter-domain topology (opsem §3.8) ------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    Bounded,
    Periodic,
    Poles,
}

// ---- tiny vec3 helpers (chart math is world-space float tuples) -------------
type V3 = [f64; 3];
pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub(crate) fn norm(a: V3) -> V3 {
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

pub(crate) type SampleFn = std::rc::Rc<dyn Fn(f64, f64) -> Frame4>;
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
    /// The chart's image is a PLANE. A seating face must be flat for the seat
    /// inset to read its extent as a rectangle in one tangent plane (opsem §5,
    /// "Seat inset"). An affine map preserves it, so `transformed` carries it.
    pub flat: bool,
    /// The tier-1 analytic host the chart lies on, or `None`. NOT `metric`: a
    /// cone is `metric = false` and still tier 1, because `g` casts a ray and
    /// never divides a length by `e_u`.
    pub seat: Option<crate::seat::SeatHost>,
    /// Of a ribbon: the v of each rail point, and the exact length of the rail over the length
    /// of the walk. For [`Chart::line_at`].
    rail: Option<(Vec<f64>, f64)>,
    /// How a swept tube bends, for the sticker of a mark on it.
    pub(crate) bends: Option<std::rc::Rc<crate::tube::Bends>>,
    /// The facets of a loft, for the same.
    net: Option<crate::net::Lazy>,
    /// Of a part of a tube: the whole tube and `[u0, u1, v0, v1]`, for the same sticker.
    window: Option<Box<(Chart, [f64; 4])>>,
}

/// A line `v -> sample(u, v)` of a ribbon (`chart.py::Line`): the length from `v = 0` to each knot.
pub(crate) struct Line {
    knots: Vec<f64>,
    acc: Vec<f64>,
}

impl Line {
    pub(crate) fn length(&self) -> f64 {
        self.acc[self.acc.len() - 1]
    }

    /// The value at `x` of the chain `xs -> ys`. Past an end it goes on by whole spans.
    fn read(xs: &[f64], ys: &[f64], x: f64) -> f64 {
        let last = xs.len() - 1;
        let turns = if x == xs[last] { 0.0 } else { (x / xs[last]).floor() };
        let x = x - turns * xs[last];
        let i = (1..last).find(|&i| x <= xs[i]).unwrap_or(last);
        let d = xs[i] - xs[i - 1];
        let f = if d > 1e-12 { (x - xs[i - 1]) / d } else { 0.0 };
        turns * ys[last] + ys[i - 1] + (ys[i] - ys[i - 1]) * f
    }

    pub(crate) fn length_at(&self, v: f64) -> f64 {
        Line::read(&self.knots, &self.acc, v)
    }

    pub(crate) fn v_at(&self, length: f64) -> f64 {
        Line::read(&self.acc, &self.knots, length)
    }

    pub(crate) fn same(&self, other: &Line) -> bool {
        let near = |(a, b): (&f64, &f64)| (a - b).abs() <= 1e-9 * self.length();
        self.acc.iter().zip(&other.acc).all(near)
    }
}

/// [`Chart::rail`] on the window `v0..v1` of the rail (`_map_rail`).
fn map_rail(rail: &Option<(Vec<f64>, f64)>, v0: f64, v1: f64) -> Option<(Vec<f64>, f64)> {
    let (knots, exact) = rail.as_ref().filter(|_| v0 != v1)?;
    let mut inside: Vec<f64> = knots.iter().map(|k| (k - v0) / (v1 - v0)).collect();
    inside.retain(|k| 1e-12 < *k && *k < 1.0 - 1e-12);
    inside.sort_by(f64::total_cmp);
    Some(([vec![0.0], inside, vec![1.0]].concat(), *exact))
}

impl Chart {
    /// The same points, for the sticker of a part of this tube.
    fn sampler(&self) -> Chart {
        Chart {
            domain_u: self.domain_u,
            domain_v: self.domain_v,
            bends: self.bends.clone(),
            net: self.net.clone(),
            ..Chart::new(self.sample_fn.clone(), self.e_u, self.e_v)
        }
    }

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
            flat: false,
            seat: None,
            rail: None,
            bends: None,
            net: None,
            window: None,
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

    /// `(su, sv, even)`: how much `mat`, which is no similarity, lengthens the steps along u and
    /// along v (`Chart._stretch`, AF-503). Not `even`: the factor is not the same all over the
    /// surface, so a length has no one step there. A ribbon measures its own lines, so its v is
    /// exempt.
    fn stretch(&self, mat: &Mat4, s: f64) -> (f64, f64, bool) {
        if !self.metric {
            return (s, s, true);
        }
        let (mut us, mut vs) = (Vec::new(), Vec::new());
        for i in 0..13 {
            for j in 0..5 {
                let f = (self.sample_fn)((i as f64 + 0.5) / 13.0, (j as f64 + 0.5) / 5.0);
                us.push(length(xform_dir_delta(mat, f.2)));
                vs.push(length(xform_dir_delta(mat, f.3)));
            }
        }
        let even = |fs: &[f64]| {
            let hi = fs.iter().copied().fold(f64::MIN, f64::max);
            hi - fs.iter().copied().fold(f64::MAX, f64::min) <= 1e-9 * hi
        };
        let one = |f: f64| if f == 0.0 { 1.0 } else { f };
        (one(us[0]), one(vs[0]), even(&us) && (self.rail.is_some() || even(&vs)))
    }

    /// The line `v -> sample(u, v)` of a ribbon, where its lengths are not those of `e_v`
    /// (`Chart.line_at`): a ribbon that bends in its own plane is longer on the outside of the
    /// bend. Else `None`.
    pub(crate) fn line_at(&self, u: f64) -> Option<Line> {
        let (knots, exact) = self.rail.as_ref()?;
        let pts: Vec<V3> = knots.iter().map(|&v| (self.sample_fn)(u, v).0).collect();
        let mut acc = vec![0.0];
        for w in pts.windows(2) {
            acc.push(acc[acc.len() - 1] + dist3(w[0], w[1]) * exact);
        }
        let on_the_rail = |(v, s): (&f64, &f64)| (s - v * self.e_v).abs() <= 1e-9 * self.e_v;
        if knots.iter().zip(&acc).all(on_the_rail) {
            return None;
        }
        Some(Line { knots: knots.clone(), acc })
    }

    /// Do the lines of a ribbon at each of `us` have the same lengths (`_one_line`)?
    pub(crate) fn one_line(&self, us: &[f64]) -> bool {
        let Some((u0, rest)) = us.split_first().filter(|_| self.rail.is_some()) else { return true };
        let first = self.line_at(*u0);
        rest.iter().all(|u| match (self.line_at(*u), &first) {
            (None, None) => true,
            (Some(a), Some(b)) => a.same(b),
            _ => false,
        })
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
        let (su, sv, even) = if is_similarity(&mat) { (s, s, true) } else { self.stretch(&mat, s) };
        let window = self.window.map(|w| Box::new((w.0.transformed(mat.clone()), w.1)));
        let net = self.net.map(|n| n.transformed(mat.clone(), s));
        let inner = self.sample_fn;
        let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
            let (o, n, tu, _tv) = inner(u, v);
            let n2 = norm(mat.xform_dir(n, DirLaw::Covector));
            let tu2 = norm(mat.xform_dir(tu, DirLaw::Vector));
            (mat.xform_point(o), n2, tu2, norm(cross(n2, tu2)))
        });
        Chart {
            sample_fn,
            e_u: self.e_u * su,
            e_v: self.e_v * sv,
            charted: self.charted,
            reason: self.reason,
            metric: self.metric && even,
            metric_reason: if even { self.metric_reason } else { STRETCHED.into() },
            simply: self.simply,
            contains_fn: self.contains_fn,
            domain_u: self.domain_u,
            domain_v: self.domain_v,
            flat: self.flat,
            // `g` is homogeneous of degree 1 in the host lengths and the face
            // offsets, so the descriptor scales by the SAME `su` as `e_u`.
            seat: self.seat.map(|h| h.scaled(su)),
            rail: self.rail,
            bends: self.bends.map(|b| b.scaled(s).into()),
            net,
            window,
        }
    }
}

/// `chart.STRETCHED`.
const STRETCHED: &str = "this surface is scaled by a different factor on each axis, and its lengths \
    are uneven — give the shape its real sizes, or use `spread`";

/// Does `mat` scale each direction by one factor (`_is_similarity`)?
fn is_similarity(mat: &Mat4) -> bool {
    let [a, b, c] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| xform_dir_delta(mat, e));
    let aa = dot(a, a);
    [dot(b, b) - aa, dot(c, c) - aa, dot(a, b), dot(b, c), dot(a, c)].iter().all(|x| x.abs() <= 1e-9 * aa)
}

/// A sphere as a rectangle, for a raster that holds many marks: the angle about the axis `a` as
/// a length on the circle through one anchor, and the way up from the equator.
#[derive(Clone, Debug, PartialEq)]
pub struct Globe {
    r: f64,
    c: V3,
    a: V3,
    e1: V3,
    e2: V3,
    round: f64,
}

impl Globe {
    /// The length of a whole turn.
    pub fn turn(&self) -> f64 {
        TAU * self.round
    }

    pub fn at(&self, p: V3) -> (f64, f64) {
        let w = sub(p, self.c);
        let z = dot(w, self.a);
        let q = sub(w, mul(self.a, z));
        let around = self.round * libm::atan2(dot(w, self.e2), dot(w, self.e1));
        (around, self.r * libm::atan2(z, dot(q, q).sqrt()))
    }

    /// The point of the sphere, and its normal.
    pub fn point(&self, around: f64, up: f64) -> (V3, V3) {
        let quarter = 0.5 * std::f64::consts::PI;
        let (t, lat) = (around / self.round, (up / self.r).clamp(-quarter, quarter));
        let e = add(mul(self.e1, libm::cos(t)), mul(self.e2, libm::sin(t)));
        let q = add(mul(e, libm::cos(lat)), mul(self.a, libm::sin(lat)));
        (add(self.c, mul(q, self.r)), q)
    }

    pub fn poles(&self) -> [V3; 2] {
        [add(self.c, mul(self.a, self.r)), sub(self.c, mul(self.a, self.r))]
    }
}

/// A place on a face: a point of a cone or a sphere, or the metres along the rail and round the
/// section of a tube.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Point(V3),
    Wall(f64, f64),
}

/// The chart of a mark on a curved face, with its anchor at `(0, 0)`: the geodesic map
/// (`sticker_chart`, chart.py; op-sem §3.9). [`Sticker::sample`] of `(x, y)` is the point at the
/// end of the geodesic that leaves the anchor in the direction `x·x̂ + y·ŷ` with the length
/// `√(x² + y²)`, all in metres. `x̂` is `t̂_u` of the face and `ŷ = n̂ × x̂`, so a shape is never
/// mirrored.
#[derive(Clone, Debug, PartialEq)]
pub struct Sticker {
    /// `(u, v)` on the face.
    pub anchor: (f64, f64),
    /// The radius of the largest disc about the anchor that does not meet itself.
    pub reach: f64,
    o: V3,
    n: V3,
    x: V3,
    y: V3,
    on: StickerOn,
}

#[derive(Clone, Debug, PartialEq)]
enum StickerOn {
    Sphere { r: f64, c: V3 },
    /// `r` is the radius at the anchor, `k` is the sine of the half angle and `s` the side of `ŷ` that the apex is on. `a` is the
    /// axis, and `e` the direction from the axis to the anchor.
    Cone {
        r: f64,
        r0: f64,
        dr: f64,
        h: f64,
        l: f64,
        k: f64,
        s: f64,
        rho0: f64,
        apex: V3,
        a: V3,
        e: V3,
    },
    Tube(crate::tube::Tube),
    /// The wall of a loft, and its chart.
    Net(std::rc::Rc<crate::net::Net>, Face),
}

/// The points of a chart. It is a closure, so its anchor says which one it is.
#[derive(Clone)]
struct Face(SampleFn);

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Face")
    }
}

impl PartialEq for Face {
    fn eq(&self, _: &Face) -> bool {
        true
    }
}

impl StickerOn {
    fn sphere(o: V3, n: V3, r: f64) -> (StickerOn, f64) {
        (StickerOn::Sphere { r, c: sub(o, mul(n, r)) }, std::f64::consts::PI * r)
    }

    /// `r` is the radius at the anchor.
    fn cone(o: V3, n: V3, y: V3, [r0, dr, h]: [f64; 3], r: f64) -> Option<(StickerOn, f64)> {
        use std::f64::consts::PI;
        let l = crate::vecnorm::hypot2(h, dr);
        let k = dr.abs() / l;
        if k < 1e-9 || r < 1e-9 {
            return None;
        }
        let s = if dr < 0.0 { 1.0 } else { -1.0 };
        let rho0 = r / k;
        let a = norm(sub(mul(y, h), mul(n, dr)));
        let e = norm(add(mul(y, dr), mul(n, h)));
        let apex = add(o, mul(y, s * rho0));
        let reach = rho0 * libm::sin((PI * k).min(PI / 2.0));
        Some((StickerOn::Cone { r, r0, dr, h, l, k, s, rho0, apex, a, e }, reach))
    }
}

impl Sticker {
    pub fn is_ball(&self) -> bool {
        matches!(self.on, StickerOn::Sphere { .. })
    }

    /// The sticker of the face `ch` at `(u, v)`. `None` for a face that has no such map yet. A part
    /// of a tube, as one side of square tubing, takes that of the whole tube, so a mark goes on past
    /// the edge of that part.
    pub fn new(ch: &Chart, u: f64, v: f64) -> Option<Sticker> {
        use crate::seat::SeatHost;
        if let Some(w) = &ch.window {
            let (whole, [u0, u1, v0, v1]) = &**w;
            return Sticker::new(whole, u0 + (u1 - u0) * u, v0 + (v1 - v0) * v);
        }
        if let Some(wall) = &ch.net {
            let wall = wall.wall();
            let u = u - u.floor();
            let (o, n, x, _tv) = ch.sample(u, v);
            let (s0, w0) = wall.place(u, v, o);
            let net = crate::net::Net::new(wall.clone(), (s0, w0), x, n)?;
            let on = StickerOn::Net(net.into(), Face(ch.sample_fn.clone()));
            let reach = 0.5 * wall.round(s0);
            return Some(Sticker { anchor: (u, v), reach, o, n, x, y: cross(n, x), on });
        }
        if let Some(bends) = &ch.bends {
            let fold = |x: f64, d: Domain| if d == Domain::Periodic { x - x.floor() } else { x };
            let (u, v) = (fold(u, ch.domain_u), fold(v, ch.domain_v));
            let (o, n, x, _tv) = ch.sample(u, v);
            let y = cross(n, x);
            // does `x` run with `w`, and `y` with `s`, or against it? The frame of a bore or of a
            // mirrored body turns, so the points say it
            let with = |t: V3, a: (f64, f64), b: (f64, f64)| {
                if dot(t, sub(ch.sample(a.0, a.1).0, ch.sample(b.0, b.1).0)) >= 0.0 { 1.0 } else { -1.0 }
            };
            let signs =
                (with(x, (u + 1e-3, v), (u - 1e-3, v)), with(y, (u, v + 1e-3), (u, v - 1e-3)));
            let face = (ch.sample_fn.clone(), ch.domain_v == Domain::Periodic);
            let tube = crate::tube::Tube::new(bends.clone(), face, (u, v), signs);
            let reach = 0.5 * bends.e_w;
            return Some(Sticker { anchor: (u, v), reach, o, n, x, y, on: StickerOn::Tube(tube) });
        }
        let seat = ch.seat.as_ref()?;
        if !matches!(seat, SeatHost::Sphere { .. } | SeatHost::Cone { .. }) {
            return None;
        }
        let (o, n, x, _tv) = ch.sample(u, v);
        let y = cross(n, x);
        let (on, reach) = match *seat {
            SeatHost::Sphere { r, .. } => StickerOn::sphere(o, n, r),
            SeatHost::Cone { r0, dr, h, .. } => StickerOn::cone(o, n, y, [r0, dr, h], r0 + dr * v)?,
            _ => return None,
        };
        Some(Sticker { anchor: (u, v), reach, o, n, x, y, on })
    }

    /// The record of a decal: the frame at the anchor, and the face.
    pub fn to_wire(&self) -> serde_json::Value {
        let mut w = serde_json::json!({ "o": self.o, "n": self.n, "x": self.x, "y": self.y });
        match &self.on {
            StickerOn::Sphere { r, .. } => w["sphere"] = serde_json::json!(r),
            StickerOn::Cone { r, dr, h, .. } => w["cone"] = serde_json::json!([r, dr, h]),
            StickerOn::Tube(_) | StickerOn::Net(..) => {}
        }
        w
    }

    /// The inverse of [`Sticker::to_wire`]. The edge of the face is not in the record.
    pub fn read(w: &serde_json::Value) -> Option<Sticker> {
        let v3 = |k: &str| {
            let a = w.get(k)?.as_array()?;
            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
        };
        let (o, n, x, y) = (v3("o")?, v3("n")?, v3("x")?, v3("y")?);
        let (on, reach) = match (w.get("sphere").and_then(|r| r.as_f64()), v3("cone")) {
            (Some(r), _) => StickerOn::sphere(o, n, r),
            (_, Some([r, dr, h])) => StickerOn::cone(o, n, y, [r, dr, h], r)?,
            _ => return None,
        };
        Some(Sticker { anchor: (0.0, 0.0), reach, o, n, x, y, on })
    }

    /// Do the two stand at one anchor?
    pub fn same_anchor(&self, b: &Sticker) -> bool {
        self.o == b.o && self.x == b.x && self.y == b.y
    }

    /// The sphere about `axis`. A cone has none, because its own plane holds each mark.
    pub fn globe(&self, axis: V3) -> Option<Globe> {
        let StickerOn::Sphere { r, c } = self.on else { return None };
        let z = dot(self.n, axis).clamp(-1.0, 1.0);
        let out = sub(self.n, mul(axis, z));
        let e1 = if length(out) > 1e-6 { norm(out) } else { norm(cross(axis, self.x)) };
        let round = r * (1.0 - z * z).sqrt().max(0.3);
        Some(Globe { r, c, a: axis, e1, e2: cross(axis, e1), round })
    }

    /// The angle of `p` about the axis of a cone, from the anchor.
    pub fn angle(&self, p: V3) -> Option<f64> {
        let StickerOn::Cone { apex, a, e, .. } = self.on else { return None };
        let w = sub(p, apex);
        let q = sub(w, mul(a, dot(w, a)));
        Some(libm::atan2(dot(q, self.x), dot(q, e)))
    }

    /// The sticker of a cone with its anchor turned by `th` about the axis.
    pub fn turned(&self, th: f64) -> Sticker {
        let StickerOn::Cone { r, dr, h, l, s, rho0, apex, a, e, .. } = self.on else {
            return self.clone();
        };
        let (cs, sn) = (libm::cos(th), libm::sin(th));
        let e2 = add(mul(e, cs), mul(self.x, sn));
        let x = sub(mul(self.x, cs), mul(e, sn));
        let y = mul(add(mul(e2, dr), mul(a, h)), 1.0 / l);
        let n = mul(sub(mul(e2, h), mul(a, dr)), 1.0 / l);
        let o = sub(apex, mul(y, s * rho0));
        match StickerOn::cone(o, n, y, [r, dr, h], r) {
            Some((on, reach)) => Sticker { anchor: self.anchor, reach, o, n, x, y, on },
            None => self.clone(),
        }
    }

    /// The `(x, y)` of the point of a cone at the angle `th`, which can be past half a turn.
    pub fn locate_at(&self, p: V3, th: f64) -> (f64, f64) {
        let StickerOn::Cone { k, s, rho0, apex, .. } = self.on else { return self.locate(p) };
        let w = sub(p, apex);
        let rho = dot(w, w).sqrt();
        (rho * libm::sin(th * k), s * (rho0 - rho * libm::cos(th * k)))
    }

    /// The point, the normal and the two tangents at `(x, y)`.
    pub fn sample(&self, x: f64, y: f64) -> Frame4 {
        match self.on {
            StickerOn::Tube(ref t) => t.sample(x, y),
            StickerOn::Net(ref net, ref face) => {
                let (s, w, way) = net.walk(x, y);
                let (e_s, e_w) = net.size();
                let u = w / e_w;
                let n2 = face.0(u - u.floor(), s / e_s).1;
                let tu = norm(sub(way, mul(n2, dot(way, n2))));
                (net.point(x, y), n2, tu, cross(n2, tu))
            }
            StickerOn::Sphere { r, c } => {
                let d = (x * x + y * y).sqrt();
                if d < 1e-15 {
                    return (self.o, self.n, self.x, self.y);
                }
                let t = add(mul(self.x, x / d), mul(self.y, y / d));
                let (cs, sn) = (libm::cos(d / r), libm::sin(d / r));
                let n2 = add(mul(self.n, cs), mul(t, sn));
                let t2 = sub(mul(t, cs), mul(self.n, sn));
                let s2 = cross(n2, t2); // square to the geodesic
                let tu = sub(mul(t2, x / d), mul(s2, y / d));
                (add(c, mul(n2, r)), n2, tu, cross(n2, tu))
            }
            StickerOn::Cone { dr, h, l, k, s, rho0, apex, a, e, .. } => {
                let down = rho0 - s * y;
                let rho = (x * x + down * down).sqrt();
                let th = libm::atan2(x, down) / k;
                let (cs, sn) = (libm::cos(th), libm::sin(th));
                let e2 = add(mul(e, cs), mul(self.x, sn));
                let g = mul(add(mul(e2, dr), mul(a, h)), 1.0 / l); // along the wall, to v = 1
                let n2 = mul(sub(mul(e2, h), mul(a, dr)), 1.0 / l);
                let t = sub(mul(self.x, cs), mul(e, sn));
                // the line to the apex turned by `ψ = atan2(x, down)` in the development
                let (c1, s1) = if rho > 1e-15 { (down / rho, x / rho) } else { (1.0, 0.0) };
                let tu = add(mul(t, c1), mul(g, -s * s1));
                (add(apex, mul(g, -s * rho)), n2, tu, cross(n2, tu))
            }
        }
    }

    /// The `(x, y)` of a point of the face: the inverse of [`Sticker::sample`].
    pub fn locate(&self, p: V3) -> (f64, f64) {
        match self.on {
            // a point of a tube has no closed form: `find` takes the place on the wall
            StickerOn::Tube(_) | StickerOn::Net(..) => (f64::INFINITY, 0.0),
            StickerOn::Sphere { r, c } => {
                let q = norm(sub(p, c));
                let (a, b, h) = (dot(q, self.x), dot(q, self.y), dot(q, self.n));
                let s = (a * a + b * b).sqrt();
                if s <= 1e-15 {
                    // the anchor, or the far point
                    return (if h > 0.0 { 0.0 } else { std::f64::consts::PI * r }, 0.0);
                }
                let k = r * libm::atan2(s, h) / s;
                (a * k, b * k)
            }
            StickerOn::Cone { k, s, rho0, apex, a, e, .. } => {
                let w = sub(p, apex);
                let z = dot(w, a);
                let q = sub(w, mul(a, z));
                let th = libm::atan2(dot(q, self.x), dot(q, e));
                let rho = dot(w, w).sqrt();
                (rho * libm::sin(th * k), s * (rho0 - rho * libm::cos(th * k)))
            }
        }
    }

    /// The place of `(x, y)` on the face, in a form that a sticker with another anchor on the same
    /// face can read ([`Sticker::find`]).
    pub fn place(&self, x: f64, y: f64) -> Place {
        match &self.on {
            StickerOn::Tube(t) => {
                let (s, w, _) = t.walk(x, y);
                Place::Wall(s, w)
            }
            StickerOn::Net(net, _) => {
                let (s, w, _) = net.walk(x, y);
                Place::Wall(s, w)
            }
            _ => Place::Point(self.sample(x, y).0),
        }
    }

    /// The `(x, y)` of a place.
    pub fn find(&self, p: Place) -> (f64, f64) {
        match (&self.on, p) {
            (StickerOn::Tube(t), Place::Wall(s, w)) => t.find(s, w, true),
            (StickerOn::Net(net, _), Place::Wall(s, w)) => net.find(s, w),
            (_, Place::Point(p)) => self.locate(p),
            _ => (f64::INFINITY, 0.0),
        }
    }

    /// The `(x, y)` in the plane of `st`, a sticker on the same face, of a point of this one.
    pub fn find_in(&self, st: &Sticker, x: f64, y: f64) -> (f64, f64) {
        st.find(self.place(x, y))
    }

    /// The part of the mesh of a tube below a footprint.
    pub fn cells(&self, hw: f64, hh: f64, at: [f64; 3]) -> Option<serde_json::Value> {
        match &self.on {
            StickerOn::Tube(t) => Some(t.cells(hw, hh, at)),
            StickerOn::Net(net, _) => {
                let walk = |x: f64, y: f64| {
                    let (s, w, _) = net.walk(x, y);
                    (s, w)
                };
                Some(net.cells(crate::tube::footprint_box(walk, hw, hh, at), at))
            }
            _ => None,
        }
    }

    /// [`crate::tube::Tube::off_chord`]; 0 on a face with no corner.
    pub fn off_chord(&self, pts: &[(f64, f64)], len: f64) -> f64 {
        match &self.on {
            StickerOn::Tube(t) => t.off_chord(pts, len),
            StickerOn::Net(net, _) => net.off_chord(pts, len),
            _ => 0.0,
        }
    }

    /// On a tube, 0.9 of the radius of a round section of the same length; else 0.
    pub fn round(&self) -> f64 {
        if self.is_tube() {
            0.9 * self.reach / std::f64::consts::PI
        } else {
            0.0
        }
    }

    /// On a tube, 1.5 times the radius of a round section of the same length.
    pub fn most_round(&self) -> f64 {
        1.5 * self.reach / std::f64::consts::PI
    }

    /// On a tube, the larger of its length and the way round.
    pub fn size(&self) -> Option<f64> {
        let (s, w) = match &self.on {
            StickerOn::Tube(t) => t.size(),
            StickerOn::Net(net, _) => net.size(),
            _ => return None,
        };
        Some(s.max(w))
    }

    pub fn is_tube(&self) -> bool {
        matches!(self.on, StickerOn::Tube(_) | StickerOn::Net(..))
    }

    /// Does the line to `(x, y)` stay where the map has one answer? `part` is the part of the reach
    /// that a cone and a sphere allow.
    pub fn fits(&self, x: f64, y: f64, part: f64) -> bool {
        match &self.on {
            StickerOn::Tube(t) => t.fits(x, y),
            StickerOn::Net(net, _) => net.fits(x, y),
            _ => (x * x + y * y).sqrt() <= part * self.reach,
        }
    }

    /// Is `(x, y)` on the face?
    pub fn holds(&self, x: f64, y: f64) -> bool {
        match &self.on {
            StickerOn::Tube(t) => return t.holds(x, y),
            StickerOn::Net(net, _) => return net.holds(x, y),
            _ => {}
        }
        let StickerOn::Cone { r0, dr, k, s, rho0, .. } = self.on else { return true };
        let down = rho0 - s * y;
        let t = ((x * x + down * down).sqrt() * k - r0) / dr;
        (-1e-9..=1.0 + 1e-9).contains(&t)
    }

    /// The same as a metric [`Chart`], so a relief and a decal take it as they take a wall.
    pub fn chart(&self) -> Chart {
        let st = self.clone();
        let mut ch = Chart::new(std::rc::Rc::new(move |x, y| st.sample(x, y)), 1.0, 1.0);
        ch.contains_fn = Some(Box::new(|_x, _y| true));
        ch
    }
}

/// An un-chartable surface (`_uncharted`): a degenerate identity chart carrying the
/// E-CAP reason. Reaching `sample`/`@` on one raises the reference's E-CAP.
fn uncharted(reason: impl Into<String>) -> Chart {
    let sample_fn: SampleFn = std::rc::Rc::new(|_u, _v| {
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
        flat: false,
        seat: None,
        rail: None,
        bends: None,
        net: None,
        window: None,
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
pub(crate) fn peel_xf(geo: &Geo) -> (&Geo, Mat4) {
    let mut mat = Mat4::IDENT;
    let mut cur = geo;
    loop {
        match cur {
            Geo::Xf { mat: m, child: Some(c), .. } => {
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

pub(crate) fn as_mat4(node: &Geo) -> Mat4 {
    if let Geo::Mat4 { m, .. } = node {
        if m.len() == 16 {
            let mut arr = [0.0f64; 16];
            arr.copy_from_slice(&m[..16]);
            return Mat4::of(arr);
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
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let o = add(
            c,
            add(mul(t_u, (u - 0.5) * eu), mul(t_v, (v - 0.5) * ev)),
        );
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, e_u, e_v);
    ch.flat = true;
    ch.seat = Some(crate::seat::SeatHost::Plane);
    // disc/ngon: round face → the [0,1]² corners fall outside the rim.
    if prim_kind == "disc" || prim_kind == "ngon" {
        let r = geom_param(params, "r", 0.5);
        ch.contains_fn = Some(Box::new(move |u, v| {
            ((u - 0.5) * eu).powi(2) + ((v - 0.5) * ev).powi(2) <= r * r + 1e-9
        }));
    }
    ch
}

pub(crate) fn geom_param(params: &Value, key: &str, default: f64) -> f64 {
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

/// `geo.params.get("facing", facing)` (`chart.py:963`) — the selector's own `facing:`
/// word (built into `SurfaceSel.params` at eval) WINS; falling back to the word the
/// mount combinator carried, which is `"outward"` when there was no combinator.
fn facing_of<'a>(params: &'a Value, facing: &'a str) -> &'a str {
    params.get("facing").and_then(Value::as_str).unwrap_or(facing)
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

/// The flat side of a `prism` or an extruded `ngon` that faces along the cardinal `n`: its
/// distance from the axis, and its width. The bounds of a polygon hold its circle, and a side is
/// inside that. `None` when a corner points along `n`.
fn polygon_side(base: &Geo, n: V3) -> Option<(f64, f64)> {
    let params = match base {
        Geo::Prim { kind, params, .. } if kind == "prism" => params,
        Geo::Extrude { profile: Some(p), .. } => match p.as_ref() {
            Geo::Prim { kind, params, .. } if kind == "ngon" => params,
            _ => return None,
        },
        _ => return None,
    };
    if n[2].abs() > 0.5 {
        return None;
    }
    let sides = params.get("sides").and_then(Value::as_f64).unwrap_or(3.0) as i64;
    let r = geom_param(params, "r", 0.5);
    let c = crate::pathmath::polygon_corners(sides.max(3) as usize, r);
    let far = |p: [f64; 2]| p[0] * n[0] + p[1] * n[1];
    (0..c.len()).find_map(|i| {
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        let side = (far(a) - far(b)).abs() <= 1e-9 * r && far(a) > 0.0;
        side.then(|| (far(a), hypot2(a[0] - b[0], a[1] - b[1])))
    })
}

/// `planar on <solid>` — chart a cardinal bbox face in the host's own (peeled)
/// frame, then push the chart through the host transform (`_planar_on_solid`,
/// `chart.py:436`).
fn planar_on_solid(host: &Geo, n: V3) -> Chart {
    let (base, mat) = peel_xf(host);
    let Some((bmin, bmax)) = geom::face_aabb(base) else {
        return uncharted("planar host has no measurable extent");
    };
    let (x0, y0, z0) = (bmin[0], bmin[1], bmin[2]);
    let (x1, y1, z1) = (bmax[0], bmax[1], bmax[2]);
    let c: V3 = [(x0 + x1) / 2.0, (y0 + y1) / 2.0, (z0 + z1) / 2.0];
    let mut half: V3 = [(x1 - x0) / 2.0, (y1 - y0) / 2.0, (z1 - z0) / 2.0];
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
    if let Some((far, wide)) = polygon_side(base, n) {
        let i = usize::from(n[0].abs() < 0.5);
        (half[i], half[1 - i]) = (far, wide / 2.0);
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
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let o = add(
            face_c,
            add(mul(t_u, (u - 0.5) * eu), mul(t_v, (v - 0.5) * ev)),
        );
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, e_u, e_v);
    ch.flat = true;
    ch.seat = Some(crate::seat::SeatHost::Plane);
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
        Geo::Prim { kind, params, .. } if kind == "cyl" || kind == "prism" => {
            (geom_param(params, "r", 0.5), geom_param(params, "h", 1.0), None)
        }
        Geo::Extrude { profile: Some(p), height, .. } => match p.as_ref() {
            Geo::Prim { kind, params, .. } if kind == "disc" || kind == "annulus" => {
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
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let th = TAU * (u - 0.5);
        let (cs, sn) = (libm::cos(th), libm::sin(th));
        let o = [c[0] + r * cs, c[1] + r * sn, z0 + v * h];
        let n = [flip * cs, flip * sn, 0.0]; // inner wall faces the axis
        let t_u = [flip * -sn, flip * cs, 0.0]; // flip a tangent too → RH frame
        let t_v = [0.0, 0.0, 1.0];
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, TAU * r, h);
    ch.seat = Some(crate::seat::SeatHost::Cylinder { r, sigma: flip });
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
        Geo::Prim { kind, params, .. } if kind == "cone" => (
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
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let th = TAU * (u - 0.5);
        let (cs, sn) = (libm::cos(th), libm::sin(th));
        let r = r0 + dr * v;
        let o = [c[0] + r * cs, c[1] + r * sn, z0 + v * h];
        let n = norm([h * cs, h * sn, -dr]);
        let t_u = [-sn, cs, 0.0];
        let t_v = norm([dr * cs, dr * sn, h]);
        (o, n, t_u, t_v)
    });
    // E_v = hypot(h, dr): ported faithfully, but metric=false keeps it off the frame.
    let mut ch = Chart::new(sample_fn, TAU * (r0 + r1) / 2.0, hypot2(h, dr));
    ch.seat = Some(crate::seat::SeatHost::Cone { r0, dr, h, sigma: 1.0 });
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
        Geo::Prim { kind, params, .. } if kind == "sphere" => geom_param(params, "r", 0.5),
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
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let phi = TAU * (u - 0.5);
        let psi = pi * v;
        let (sp, cp) = (libm::sin(psi), libm::cos(psi));
        let (cs, sn) = (libm::cos(phi), libm::sin(phi));
        let dir = [sp * cs, sp * sn, cp];
        let o = add(c, mul(dir, r));
        let t_u = [-sn, cs, 0.0];
        let t_v = [cp * cs, cp * sn, -sp];
        (o, dir, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, TAU * r, pi * r);
    ch.seat = Some(crate::seat::SeatHost::Sphere { r, sigma: 1.0 });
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
    let flat = parent.flat;
    let seat = parent.seat.clone().map(|h| h.restricted_v(v0, v1));
    let window = match &parent.window {
        _ if parent.bends.is_some() || parent.net.is_some() => Some((parent.sampler(), [u0, u1, v0, v1])),
        Some(w) => {
            let (whole, [a0, a1, b0, b1]) = &**w;
            let (a, b) = (a1 - a0, b1 - b0);
            Some((whole.sampler(), [a0 + a * u0, a0 + a * u1, b0 + b * v0, b0 + b * v1]))
        }
        None => None,
    };
    let rail = map_rail(&parent.rail, v0, v1);
    let inner = parent;
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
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
        // `flat` and `seat` survive a restriction: the window cuts the DOMAIN,
        // and the host primitive under it does not change. A CONE reads the
        // contact's `v`, so its descriptor re-parameterises onto the window;
        // `g` is invariant under that map.
        flat,
        seat,
        rail,
        bends: None,
        net: None,
        window: window.map(Box::new),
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
    let flat = parent.flat;
    // `.back` is the far side of a sheet. A PLANE seats the same from either
    // side (`g ≡ 0`); on a curved host the far side is inside the material and
    // is not a mountable analytic surface, so the descriptor drops (§E).
    let seat = match &parent.seat {
        Some(crate::seat::SeatHost::Plane) => Some(crate::seat::SeatHost::Plane),
        _ => None,
    };
    let rail = parent.rail.clone();
    let inner = parent;
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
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
        flat,
        seat,
        rail,
        bends: None,
        net: None,
        window: None,
    }
}

// --------------------------------------------------------------------------- //
//  Sweep charts (ruled ribbon + tube) — Phase 2 Slice 5a                      //
// --------------------------------------------------------------------------- //
//
// The ARC-LENGTH tier. Two distance functions live here, and using the wrong one
// for a site breaks byte-exact (see the chart.py header): `math.dist` — CPython's
// correctly-rounded `vector_norm` ([`dist3`]/[`dist2`]) — backs the `seglen`/`per`
// segment lengths and `_closed_loop`; the NAIVE `_len` (sqrt of a manual dot,
// [`length`]) backs `_section_frames`' `_len(axis)` and `_profile_width`. Every
// builtin `sum()` (arc-length totals, section centroid) is CPython-Neumaier
// ([`neumaier_sum`]); `atan2` / `cos` / `sin` are already 0-ULP so use them direct.

/// `_closed_loop` (`chart.py:35`): a chain whose first ≈ last point closes (that
/// axis is periodic). Uses `math.dist` (`vector_norm`).
fn closed_loop3(pts: &[V3]) -> bool {
    pts.len() >= 3 && dist3(pts[0], pts[pts.len() - 1]) < 1e-6
}

/// Path pts `Value` (a JSON array of `[x,y,z]`) → world-space vec3 list.
pub(crate) fn path_pts_to_v3(pts: &Value) -> Vec<V3> {
    pts.as_array()
        .map(|arr| {
            arr.iter()
                .map(|p| {
                    let a = p.as_array();
                    let g = |i: usize| a.and_then(|a| a.get(i)).and_then(Value::as_f64).unwrap_or(0.0);
                    [g(0), g(1), g(2)]
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The closed rim of a regular polygon, from the left end of its bottom edge.
fn polygon_ring(sides: usize, r: f64) -> Vec<V3> {
    let c = crate::pathmath::polygon_corners(sides, r);
    c.iter().chain(&c[..1]).map(|p| [p[0], p[1], 0.0]).collect()
}

/// `_prim_rim` (`evaluator.py:1594`): the closed boundary loop of a planar Prim
/// (the curve a `disc`/`quad`/`ngon`/`sector` denotes), in local coords. `None`
/// for a Prim with no planar rim. `2 * math.pi * i / seg` in the reference's
/// exact order.
fn prim_rim(kind: &str, params: &Value) -> Option<Vec<V3>> {
    use std::f64::consts::PI;
    match kind {
        "disc" => {
            let r = geom_param(params, "r", 0.5);
            let seg = 48usize;
            Some(
                (0..=seg)
                    .map(|i| {
                        let a = 2.0 * PI * (i as f64) / (seg as f64);
                        [r * libm::cos(a), r * libm::sin(a), 0.0]
                    })
                    .collect(),
            )
        }
        "quad" => {
            let w = geom_param(params, "w", 1.0) / 2.0;
            let h = geom_param(params, "h", 1.0) / 2.0;
            Some(vec![
                [-w, -h, 0.0],
                [w, -h, 0.0],
                [w, h, 0.0],
                [-w, h, 0.0],
                [-w, -h, 0.0],
            ])
        }
        "ngon" => {
            let r = geom_param(params, "r", 0.5);
            let sides = params.get("sides").and_then(Value::as_f64).unwrap_or(3.0);
            let seg = (sides as i64).max(3) as usize;
            Some(polygon_ring(seg, r))
        }
        "sector" => {
            // the closed boundary of a `sector(r, a0, a1)`: the arc from a0 to
            // a1, then the two radial edges closing through the centre — a
            // sector is not full-circle in general, so the boundary is NOT the
            // arc alone. u=0 lands at the arc's own start (rim at a0), the
            // sector's counterpart of disc's u=0 at angle 0 (disc has no a0 of
            // its own to start from). The arc portion samples at
            // `pathmath::ARC_STEPS` — the VALUE-layer `arc` convention, not the
            // mesher's adaptive `_bm_sector` segment count.
            let r = geom_param(params, "r", 0.5);
            let a0 = geom_param(params, "a0", 0.0);
            let a1 = geom_param(params, "a1", 2.0 * PI);
            let steps = crate::pathmath::ARC_STEPS;
            let mut pts: Vec<V3> = (0..=steps)
                .map(|i| {
                    let a = a0 + (a1 - a0) * (i as f64) / (steps as f64);
                    [r * libm::cos(a), r * libm::sin(a), 0.0]
                })
                .collect();
            let start = pts[0];
            pts.push([0.0, 0.0, 0.0]);
            pts.push(start);
            Some(pts)
        }
        _ => None,
    }
}

/// `_prim_rim_pieces` (`evaluator.py`): the EXACT rim of a planar Prim — the
/// pieces [`prim_rim`] samples, in the prim's LOCAL frame. `None` where
/// `prim_rim` is `None`. Same rim convention: a disc starts at angle 0, an ngon at the
/// left end of its bottom edge, a sector at `a0`, and it closes through the centre.
pub(crate) fn prim_rim_pieces(kind: &str, params: &Value) -> Option<Vec<Piece>> {
    use std::f64::consts::PI;
    let (ux, vy) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    match kind {
        "disc" => Some(vec![Piece::Arc {
            center: [0.0, 0.0, 0.0],
            radius: geom_param(params, "r", 0.5),
            a0: 0.0,
            a1: 2.0 * PI,
            u: ux,
            v: vy,
        }]),
        "quad" => {
            let w = geom_param(params, "w", 1.0) / 2.0;
            let h = geom_param(params, "h", 1.0) / 2.0;
            Some(line_pieces(&[
                [-w, -h, 0.0],
                [w, -h, 0.0],
                [w, h, 0.0],
                [-w, h, 0.0],
                [-w, -h, 0.0],
            ]))
        }
        "ngon" => {
            // a regular polygon is EXACTLY its own edges — the vertices sit on
            // the circumcircle, so the rim is a line piece per side, not an arc.
            let r = geom_param(params, "r", 0.5);
            let sides = params.get("sides").and_then(Value::as_f64).unwrap_or(3.0);
            let seg = (sides as i64).max(3) as usize;
            Some(line_pieces(&polygon_ring(seg, r)))
        }
        "sector" => {
            let r = geom_param(params, "r", 0.5);
            let a0 = geom_param(params, "a0", 0.0);
            let a1 = geom_param(params, "a1", 2.0 * PI);
            let o = [0.0, 0.0, 0.0];
            let rim = |a: f64| [r * libm::cos(a), r * libm::sin(a), 0.0];
            Some(vec![
                Piece::Arc {
                    center: o,
                    radius: r,
                    a0,
                    a1,
                    u: ux,
                    v: vy,
                },
                Piece::Line { a: rim(a1), b: o },
                Piece::Line { a: o, b: rim(a0) },
            ])
        }
        _ => None,
    }
}

/// `_geo_path_pieces` (`evaluator.py`): the EXACT curve of a path-like value —
/// `(pieces, mat)`, where `pieces` are LOCAL to the value that owns them and
/// `mat` is the transform stack accumulated above them. `None` if the value has
/// no spine.
///
/// The carry is deliberate. Pieces stay local exactly like geometry does — an
/// `Xf` wrapper is the pose, and a consumer composes `mat` when it reads. Baking
/// a transform into a piece is not free: a non-uniform scale takes an ARC to an
/// ellipse, which no `Piece` kind can hold, and that question belongs to the
/// first consumer (the plan's §E), not to the minting phase. Phase D2 mints;
/// nothing reads yet.
#[allow(dead_code)]
pub(crate) fn geo_path_pieces(geo: &Geo) -> Option<(Vec<Piece>, Mat4)> {
    match geo {
        Geo::Path { pieces, .. } => {
            if pieces.is_empty() {
                None
            } else {
                Some((pieces.clone(), Mat4::IDENT))
            }
        }
        Geo::Prim { kind, params, .. } => prim_rim_pieces(kind, params).map(|p| (p, Mat4::IDENT)),
        Geo::Sweep { rail, .. } => geo_path_pieces(rail.as_deref()?),
        Geo::Xf { mat, child: Some(c), .. } => {
            let (pieces, inner) = geo_path_pieces(c)?;
            Some((pieces, as_mat4(mat).matmul(&inner)))
        }
        Geo::Bevel { .. } if crate::loft::is_rounded(geo) => crate::loft::rounded(geo, false),
        Geo::Bevel { child: Some(c), .. } => geo_path_pieces(c),
        _ => None,
    }
}

/// `_geo_path_pts` (`evaluator.py:1417`): the 1-D spine of a path-like value (a
/// `Path`, a `Prim`'s rim, a `Sweep`'s rail, through `Xf`/`Bevel`). `None` if the
/// value has no spine. The `segment`-tuple arm has no Rust twin (no tuple value).
pub(crate) fn geo_path_pts(geo: &Geo) -> Option<Vec<V3>> {
    match geo {
        Geo::Path { pts, .. } => Some(path_pts_to_v3(pts)),
        Geo::Prim { kind, params, .. } => prim_rim(kind, params),
        Geo::Sweep { rail, .. } => match rail.as_deref() {
            Some(Geo::Path { pts, .. }) => Some(path_pts_to_v3(pts)),
            _ => None,
        },
        Geo::Xf { mat, child: Some(c), .. } => {
            let pts = geo_path_pts(c)?;
            let m = as_mat4(mat);
            Some(pts.iter().map(|p| m.xform_point(*p)).collect())
        }
        Geo::Bevel { .. } if crate::loft::is_rounded(geo) => {
            Some(curve::sample_pieces(&crate::loft::rounded(geo, false)?.0))
        }
        Geo::Bevel { child: Some(c), .. } => geo_path_pts(c),
        _ => None,
    }
}

/// `exact_or_sampled_length` (`chart.py`): the EXTENT of a path-like value —
/// its exact arc length from the pieces (spec §3.7.1), or the sampled
/// polyline's length when the exact read is refused.
///
/// The extent is the DENOTATION — what a metric coordinate divides by, what
/// the chart's arc-length walk spaces seats along. The chart's INTERIOR
/// samplers keep walking the polyline: they have to land on the realized
/// mesh, which the realizer still tessellates at the D2 constants.
pub(crate) fn exact_or_sampled_length(geo: &Geo, pts: &[V3]) -> f64 {
    if let Some(l) = curve::path_length(geo_path_pieces(geo)) {
        return l;
    }
    neumaier_sum(pts.windows(2).map(|w| dist3(w[0], w[1])))
}

/// `_meridian_exact` (`chart.py`): the exact meridian read of a revolve
/// profile: `(length, (rmin, rmax), (zmin, zmax))`, or `None` when the
/// profile is not a meridian this phase can read exactly.
///
/// A revolve profile is a MERIDIAN when it lies in a half-plane bounded by
/// the Z axis. There the map `Φ(x, y, z) = (hypot(x, y), z)` is an ISOMETRY
/// on the curve, so the meridian's arc length IS the profile's own 3-D arc
/// length, and the radius `r` is the LINEAR functional `n̂·p` for the
/// half-plane's radial direction `n̂` — which [`curve::path_linear_range`]
/// ranges exactly over every piece kind.
///
/// `n̂` comes from the piece ENDPOINTS (exact curve points, not samples): the
/// one furthest from the axis. The half-plane claim is then VERIFIED, not
/// assumed — the perpendicular functional's range must vanish and the
/// radial range must stay non-negative.
#[allow(clippy::type_complexity)]
fn meridian_exact(prof: &Geo) -> Option<(f64, (f64, f64), (f64, f64))> {
    let got = meridian_pieces(prof);
    let (pieces, mat, _s) = curve::exact_read(got.clone())?;
    // n̂ is the endpoint furthest from the Z axis, searched over every piece's
    // START in piece order FOLLOWED BY every piece's END in piece order, with
    // the FIRST maximum winning a tie (`max(ends, key=...)`, Python's `max`
    // keeps the first). `Iterator::max_by` keeps the LAST maximum on a tie, so
    // a strict `>` fold (not `>=`) is used instead to match.
    let mut ends: Vec<V3> = pieces.iter().map(|p| mat.xform_point(curve::piece_start(p))).collect();
    ends.extend(pieces.iter().map(|p| mat.xform_point(curve::piece_end(p))));
    let mut ends_iter = ends.into_iter();
    let mut far = ends_iter.next()?;
    let mut far_r = hypot2(far[0], far[1]);
    for p in ends_iter {
        let r = hypot2(p[0], p[1]);
        if r > far_r {
            far = p;
            far_r = r;
        }
    }
    let rad = hypot2(far[0], far[1]);
    if rad == 0.0 {
        return None; // the whole profile sits ON the axis
    }
    let n: V3 = [far[0] / rad, far[1] / rad, 0.0];
    let perp: V3 = [-n[1], n[0], 0.0];
    let off = curve::path_linear_range(got.clone(), perp)?;
    let rng = curve::path_linear_range(got.clone(), n)?;
    let zr = curve::path_linear_range(got, [0.0, 0.0, 1.0])?;
    if off.0.abs().max(off.1.abs()) > MERIDIAN_PLANARITY_REL * rad {
        return None; // not planar with the axis
    }
    if rng.0 < 0.0 {
        return None; // the profile crosses the axis — Φ folds
    }
    Some((curve::path_length(Some((pieces, mat))).unwrap_or(0.0), rng, zr))
}

/// The stored coefficients of one piece — what the axial-plane gate tests.
fn seat_piece_coeffs(pc: &crate::geo::Piece) -> Vec<V3> {
    use crate::geo::Piece;
    match *pc {
        Piece::Line { a, b } => vec![a, b],
        Piece::Arc { center, u, v, .. } => vec![center, u, v],
        Piece::QuadBez { p0, p1, p2 } => vec![p0, p1, p2],
        Piece::Cubic { c0, c1, c2, c3, end } => vec![c0, c1, c2, c3, end],
    }
}

/// `_revolve_seat` (`chart.py`): the TIER-2 host descriptor of a `revolve`
/// profile (opsem §5.4), or `None`.
///
/// THE AXIAL-PLANE GATE. `Φ(x, y, z) = (hypot(x, y), z)` maps any profile to a
/// meridian, but it is not kind-preserving: a Line off the axial plane maps to
/// a HYPERBOLA in (r, z) and a Cubic maps worse. Inside the +x half of the xz
/// plane `Φ` is the identity on x — `r = x`, `z = z`, no arithmetic — so the
/// baked pieces ARE the meridian pieces and every kind survives.
///
/// The test is EXACT: every stored coefficient carries a `y` of exactly 0.0,
/// and every piece's exact x range stays ≥ 0. A profile in another axial
/// half-plane meets the same geometry through a rotation, but no float test of
/// that rotation is exact, so tier 2 declines it — silently, to §E.
fn revolve_seat(prof: Option<&Geo>, sigma: f64) -> Option<crate::seat::SeatHost> {
    let (pieces, mat, _s) = curve::exact_read(meridian_pieces(prof?))?;
    let pieces = curve::transform_pieces(&pieces, &mat);
    if pieces.is_empty() {
        return None;
    }
    for pc in pieces.iter() {
        for c in seat_piece_coeffs(pc) {
            if c[1] != 0.0 {
                return None;
            }
        }
        if curve::piece_linear_range(pc, [1.0, 0.0, 0.0], 0.0).0 < 0.0 {
            return None;
        }
    }
    Some(crate::seat::SeatHost::Revolve {
        pieces,
        sigma,
        v0: 0.0,
        v1: 1.0,
    })
}

/// `chart.NO_WIDTH`.
const NO_WIDTH: &str = "the profile of this ribbon has no width across the rail — a sweep reads the x \
    and the y of a profile, so draw it there: `segment((-0.5, 0, 0), (0.5, 0, 0))`";

/// The open profile of a ribbon in the frame of the section (`_open_section`): its points
/// `(x, y)`, its exact length, and the read of its exact tangent. With no profile: the unit
/// chord round the rail, for [`rail_chart`]. The sweep drops the z of a profile, so the length
/// does too, and it is 0 for a profile that runs along the rail.
fn open_section(prof: Option<&Geo>) -> (Vec<[f64; 2]>, f64, Option<curve::PathRead>) {
    let pts = prof.and_then(geo_path_pts).unwrap_or_default();
    match prof {
        Some(g) if pts.len() >= 2 => {
            let sec: Vec<[f64; 2]> = pts.iter().map(|p| [p[0], p[1]]).collect();
            if pts.iter().any(|p| p[2] != 0.0) {
                let l = neumaier_sum(sec.windows(2).map(|s| dist2(s[0], s[1])));
                return (sec, l, None);
            }
            (sec, exact_or_sampled_length(g, &pts), curve::PathRead::of(geo_path_pieces(g)))
        }
        _ => (vec![[-0.5, 0.0], [0.5, 0.0]], 1.0, None),
    }
}

/// The point `(x, y)` of an open profile at `v` of its length, and its direction there. The
/// point is on the samples, as the wall is. The direction is the exact one.
fn open_section_at(
    sec: &[[f64; 2]],
    per: &[f64],
    perim: f64,
    exact: Option<&curve::PathRead>,
    v: f64,
) -> ([f64; 2], V3) {
    let target = v.clamp(0.0, 1.0) * perim;
    let mut acc = 0.0;
    let last = per.len() - 1;
    for (i, &d) in per.iter().enumerate() {
        if acc + d >= target || i == last {
            let f = if d > 1e-12 { (target - acc) / d } else { 0.0 };
            let (a, b) = (sec[i], sec[i + 1]);
            let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
            let d = match exact {
                Some(read) => read.at(v.clamp(0.0, 1.0)).1,
                None => [b[0] - a[0], b[1] - a[1], 0.0],
            };
            return (p, norm([d[0], d[1], 0.0]));
        }
        acc += d;
    }
    unreachable!("a profile has two points")
}

/// `_lerp_dir` (`chart.py:687`).
fn lerp_dir(a: V3, b: V3, f: f64) -> V3 {
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

/// The frames of a sweep along `rail`, at each point of `pts`: those of the realizer.
pub(crate) fn rail_frames(rail: Option<&Geo>, pts: &[V3], up: Option<V3>) -> Vec<(V3, V3, V3)> {
    crate::frame_law::rail_frames(pts, rail_ends(rail, pts), up)
}

/// The exact directions of `rail` at its two ends, where its points `pts` do not hold them.
pub(crate) fn rail_ends(rail: Option<&Geo>, pts: &[V3]) -> crate::frame_law::Ends {
    let at = |s: f64| curve::path_sample_at(rail.and_then(geo_path_pieces), s).map(|s| s.1);
    match (at(0.0), at(1.0)) {
        (Some(a), Some(b)) => crate::frame_law::curve_ends(pts, a, b),
        _ => [None; 2],
    }
}

/// `_sweep_ribbon` (`chart.py`): a CLOSED section (a circle, a rect) sweeps to a tube. An OPEN
/// profile sweeps to the flat ribbon, with the same order: `u` across the profile, `v` along the
/// rail.
fn sweep_ribbon(profile: Option<&Geo>, rail: Option<&Geo>, up: Option<V3>, facing: &str) -> Chart {
    let pts = path_samples(rail);
    let Some(rail) = rail.filter(|_| pts.len() >= 2) else {
        return uncharted("sweep ribbon has a degenerate rail");
    };
    match sweep_tube(profile, rail, up, facing) {
        Some(Err(why)) => return uncharted(why),
        Some(Ok(tube)) => return tube.chart(),
        None => {}
    }
    let Ribbon { at, length, width, rail } = match ribbon(rail, &pts, up, profile) {
        Ok(strip) => strip,
        Err(why) => return uncharted(why),
    };
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let (o, n, t, _) = at(v, u);
        (o, n, norm(cross(t, n)), t) // the front keeps its side, so `t̂_u` turns
    });
    let mut ch = Chart::new(sample_fn, width, length);
    ch.domain_v = way_round(&pts);
    ch.rail = Some(rail);
    ch
}

/// The strip that an open profile makes along a rail.
struct Ribbon {
    /// `at(s, w)` at `s` of the rail and `w` of the profile, both by length: the point, the
    /// normal, the direction along and the direction across.
    at: SampleFn,
    /// The exact lengths of the rail and of the profile.
    length: f64,
    width: f64,
    /// [`Chart::rail`].
    rail: (Vec<f64>, f64),
}

fn way_round(rail: &[V3]) -> Domain {
    if closed_loop3(rail) { Domain::Periodic } else { Domain::Bounded }
}

/// The samples of a rail.
fn path_samples(rail: Option<&Geo>) -> Vec<V3> {
    match rail {
        Some(Geo::Path { pts, .. }) => path_pts_to_v3(pts),
        _ => Vec::new(),
    }
}

/// `_ribbon`. It has no surface where the profile has no width.
fn ribbon(rail: &Geo, pts: &[V3], up: Option<V3>, profile: Option<&Geo>) -> Result<Ribbon, &'static str> {
    let frames = rail_frames(Some(rail), pts, up);
    let seglen: Vec<f64> = pts.windows(2).map(|w| dist3(w[0], w[1])).collect();
    // `total` is the WALK total — `at_u` steps this, sampled, deliberately.
    let total = or_one(neumaier_sum(seglen.iter().copied()));
    // `E_u` is the DENOTATION — the rail's exact arc length (spec §3.7.1).
    let length = exact_or_sampled_length(rail, pts);
    let length = if length == 0.0 { total } else { length };
    let (sec, width, exact) = open_section(profile);
    if width < 1e-9 {
        return Err(NO_WIDTH);
    }
    let per: Vec<f64> = sec.windows(2).map(|s| dist2(s[0], s[1])).collect();
    let perim = or_one(neumaier_sum(per.iter().copied()));
    let mitre = mitred(rail, pts);
    let mut knots = vec![0.0];
    for d in &seglen {
        knots.push(knots[knots.len() - 1] + d / total);
    }
    let last = knots.len() - 1;
    knots[last] = 1.0;
    let pts = pts.to_vec();
    let at: SampleFn = std::rc::Rc::new(move |s, w| {
        // `eu` and `ev` are not unit beside a corner of the rail (`mitred`)
        let (p, eu, ev, t) = rail_at(&pts, &frames, &seglen, total, &mitre, s);
        let ([x, y], [dx, dy, _]) = open_section_at(&sec, &per, perim, exact.as_ref(), w);
        let o = add(p, add(mul(eu, x), mul(ev, y)));
        let across = add(mul(unit_axis(eu), dx), mul(unit_axis(ev), dy));
        (o, norm(cross(t, across)), t, across) // normal = rail × profile
    });
    Ok(Ribbon { at, length, width, rail: (knots, length / total) })
}

/// Python's `x or 1.0`.
fn or_one(x: f64) -> f64 {
    if x == 0.0 { 1.0 } else { x }
}

/// `(point, unit tangent)` of `path @ t` (`evaluator.py::_path_at`): exact from the pieces of
/// the path, else from its samples.
pub(crate) fn path_point(path: &Geo, t: f64) -> Option<(V3, V3)> {
    curve::path_sample_at(geo_path_pieces(path), t)
        .or_else(|| sample_polyline(&geo_path_pts(path)?, t))
}

/// The chart of a path as a ribbon (`chart.py::rail_chart`): `sample(u, 0.5)` is
/// `(point, up, along, left)`.
pub(crate) fn rail_chart(rail: &Geo) -> Chart {
    let pts = path_samples(Some(rail));
    if pts.len() < 2 {
        return uncharted("sweep ribbon has a degenerate rail");
    }
    let strip = ribbon(rail, &pts, None, None).unwrap_or_else(|why| unreachable!("{why}"));
    let mut ch = Chart::new(strip.at, strip.length, strip.width);
    ch.domain_u = way_round(&pts);
    ch
}

/// [`norm`] of an axis that [`rail_at`] gives (`_unit`). One that is unit stays as it is, bit
/// for bit.
fn unit_axis(d: V3) -> V3 {
    if (dot(d, d) - 1.0).abs() < 1e-12 { d } else { norm(d) }
}

/// Of each step of a rail (`_mitred`): does it run to a real corner? The ring at a corner is part
/// of the surface, and the wall goes from it to the next ring by straight lines. On a smooth rail
/// the rings are samples alone, and the section keeps its size between them.
fn mitred(rail: &Geo, pts: &[V3]) -> Vec<bool> {
    let pieces: &[Piece] = match rail {
        Geo::Path { pieces, .. } => pieces,
        _ => &[],
    };
    let sides = crate::shade::path_sides(pieces, pts);
    let (n, closed) = (sides.len(), closed_loop3(pts));
    // the corner at the start of step `k`, and `k = n` is the end
    let corner = |k: usize| {
        (closed || (0 < k && k < n)) && !crate::shade::smooth_join(sides[(k + n - 1) % n].1, sides[k % n].0)
    };
    let straight = |s: &(V3, V3)| dot(s.0, s.1) > 1.0 - 1e-12;
    sides.iter().enumerate().map(|(k, s)| straight(s) && (corner(k) || corner(k + 1))).collect()
}

/// Arc-length walk of a rail → (point, e_u, e_v, tangent). On a step of `mitred`, `e_u` and
/// `e_v` are the means of the two frames, and not unit.
fn rail_at(
    rail: &[V3],
    frames: &[(V3, V3, V3)],
    seglen: &[f64],
    total: f64,
    mitred: &[bool],
    u: f64,
) -> (V3, V3, V3, V3) {
    // Bounds-clamp only: a non-finite u is refused upstream, at the evaluator's
    // chart-coordinate mint points (`eval.rs`/`compile.rs`, `ERR_CHART_COORD_
    // NONFINITE`) — `Chart::sample` never dispatches to this closure with a NaN/
    // inf u, so a plain `clamp` is honest here (see chart.py's matching note).
    let target = u.clamp(0.0, 1.0) * total;
    let mut acc = 0.0;
    let m = seglen.len();
    for (i, &d) in seglen.iter().enumerate() {
        if acc + d >= target || i == m - 1 {
            let f = if d > 1e-12 { (target - acc) / d } else { 0.0 };
            let p = lerp_dir(rail[i], rail[i + 1], f);
            let unit = |d: V3| if mitred[i] { d } else { norm(d) };
            let eu = unit(lerp_dir(frames[i].1, frames[i + 1].1, f));
            let evv = unit(lerp_dir(frames[i].2, frames[i + 1].2, f));
            let t = norm(sub(rail[i + 1], rail[i]));
            return (p, eu, evv, t);
        }
        acc += d;
    }
    let last = rail.len() - 1;
    (
        rail[last],
        frames[last].1,
        frames[last].2,
        norm(sub(rail[last], rail[last - 1])),
    )
}

/// One side wall of a body that a closed outline makes along a rail: a sweep, an `extrude`, a
/// `prism`. `walls[0]` is the outline that the wall follows, and the others are the rest of the
/// outlines of the section (the bore of square tubing, or its outer wall).
struct Tube {
    walls: Vec<Vec<Piece>>,
    /// −1 for the wall of a bore.
    flip: f64,
    /// `(P, e_u, e_v)` at each point of the rail.
    frames: Vec<(V3, V3, V3)>,
    rail: Vec<V3>,
    /// The exact length of the rail.
    length: f64,
    /// [`mitred`] of the rail.
    mitre: Vec<bool>,
}

/// The facets of one wall. Node `i * (cols + 1) + k` is sample `k` of row `i`.
pub(crate) struct Facets {
    pub cols: usize,
    pub at: Vec<V3>,
}

impl Tube {
    /// The outline of the first section, in the frame of the body, and its sample counts.
    fn outline(&self) -> (Vec<Piece>, Vec<usize>) {
        let (p, eu, ev) = self.frames[0];
        let t = cross(eu, ev);
        let mat = Mat4::of([
            eu[0], ev[0], t[0], p[0], eu[1], ev[1], t[1], p[1], eu[2], ev[2], t[2], p[2], 0.0, 0.0, 0.0, 1.0,
        ]);
        let flat =
            Mat4::of([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        let row = curve::transform_pieces(&curve::transform_pieces(&self.walls[0], &flat), &mat);
        (row, self.walls[0].iter().map(curve::canonical_steps).collect())
    }

    fn grid(&self, k: usize) -> Facets {
        let sec = curve::sample_pieces(&self.walls[k]);
        let node = |&(p, eu, ev): &(V3, V3, V3), q: &V3| add(p, add(mul(eu, q[0]), mul(ev, q[1])));
        let at = self.frames.iter().flat_map(|f| sec.iter().map(move |q| node(f, q))).collect();
        Facets { cols: sec.len() - 1, at }
    }

    /// `u` ROUND the outline (periodic, by arc length from its start), `v` ALONG the rail
    /// (periodic when the rail closes: a torus), and the normal away from the material. The
    /// section rides the frames of the realizer, so the chart is on the realized mesh.
    fn chart(self) -> Chart {
        let Tube { mut walls, flip, frames, rail, length, mitre } = self;
        let row = walls.swap_remove(0);
        let steps: Vec<usize> = row.iter().map(curve::canonical_steps).collect();
        let sec = curve::sample_pieces(&row);
        let n = sec.len() - 1;
        let sec2d: Vec<[f64; 2]> = sec[..n].iter().map(|p| [p[0], p[1]]).collect();
        // each step of the samples: its piece, its place in the piece, and the steps of the piece
        let at: Vec<(usize, usize, usize)> =
            steps.iter().enumerate().flat_map(|(j, &c)| (0..c).map(move |m| (j, m, c))).collect();
        let area = neumaier_sum((0..n).map(|i| {
            let (a, b) = (sec2d[(i + n - 1) % n], sec2d[i]);
            a[0] * b[1] - b[0] * a[1]
        }));
        let out = if area >= 0.0 { flip } else { -flip }; // the outside of the outline
        // the WALK totals, of the samples
        let seglen: Vec<f64> = rail.windows(2).map(|w| dist3(w[0], w[1])).collect();
        let total = or_one(neumaier_sum(seglen.iter().copied()));
        let per: Vec<f64> = (0..n).map(|i| dist2(sec2d[i], sec2d[(i + 1) % n])).collect();
        let perim = or_one(neumaier_sum(per.iter().copied()));
        // the EXTENTS are the exact curve's (spec §3.7.1)
        let round = curve::path_length(Some((row.clone(), Mat4::IDENT))).filter(|&l| l != 0.0);
        let e_u = round.unwrap_or(perim);
        let e_v = if length == 0.0 { total } else { length };
        let closed = closed_loop3(&rail);
        let bends = crate::tube::Bends::new(
            &frames,
            &seglen,
            &sec2d,
            &per,
            (e_v, e_u),
            (total, perim),
            closed,
        );
        // the point of the outline at `u`, and the exact direction of its piece there
        let sec_at = move |u: f64| -> ([f64; 2], V3) {
            let target = u.clamp(0.0, 1.0) * perim;
            let mut acc = 0.0;
            for i in 0..n {
                let d = per[i];
                if acc + d >= target || i == n - 1 {
                    let f = if d > 1e-12 { (target - acc) / d } else { 0.0 };
                    let (a, b) = (sec2d[i], sec2d[(i + 1) % n]);
                    let (j, m, c) = at[i];
                    let way = curve::piece_deriv(&row[j], (m as f64 + f) / c as f64);
                    let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                    return (p, norm([way[0], way[1], 0.0]));
                }
                acc += d;
            }
            (sec2d[0], [1.0, 0.0, 0.0])
        };
        let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
            let (p, eu, ev, t) = rail_at(&rail, &frames, &seglen, total, &mitre, v);
            let ([x, y], [dx, dy, _]) = sec_at(u);
            // `eu` and `ev` are not unit beside a corner of the rail (`mitred`)
            let o = add(p, add(mul(eu, x), mul(ev, y)));
            let (eu, ev) = (unit_axis(eu), unit_axis(ev));
            let nrm = norm(add(mul(eu, dy * out), mul(ev, -dx * out)));
            // `t` is a chord of the samples of the rail. It leans by up to half a step, and a
            // frame that leans shears the part on it.
            let t_v = norm(sub(t, mul(nrm, dot(t, nrm))));
            (o, nrm, norm(cross(t_v, nrm)), t_v)
        });
        let mut ch = Chart::new(sample_fn, e_u, e_v);
        ch.metric = false;
        ch.metric_reason = "a swept tube is doubly-curved — use `spread`".into();
        ch.domain_u = Domain::Periodic;
        ch.domain_v = if closed { Domain::Periodic } else { Domain::Bounded };
        ch.bends = Some(bends.into());
        ch
    }
}

/// `_walls`: the outlines of the section `region`, with the one that `facing:` asks for in front,
/// and the side of the material.
fn section_walls(region: &Geo, facing: &str, what: &str) -> Result<(Vec<Vec<Piece>>, f64), String> {
    let (outer, mut holes) = loft::outlines(region).map_err(|why| {
        format!("the section of this {what} {why}, so its sides have no coordinates")
    })?;
    if facing != "inward" {
        holes.insert(0, outer);
        return Ok((holes, 1.0));
    }
    match holes.len() {
        0 => Err(format!(
            "`facing: inward` needs a HOLLOW section, and the section of this {what} has no hole: it has \
             only an outer wall"
        )),
        1 => Ok((vec![holes.remove(0), outer], -1.0)),
        n => Err(format!(
            "the section of this {what} has {n} holes, so `facing: inward` names no one wall"
        )),
    }
}

/// `_sweep_tube`: the [`Tube`] of a sweep with a CLOSED section. `None` for an OPEN profile, which
/// sweeps to a ribbon.
fn sweep_tube(
    profile: Option<&Geo>,
    rail: &Geo,
    up: Option<V3>,
    facing: &str,
) -> Option<Result<Tube, String>> {
    let (pts, profile) = (path_samples(Some(rail)), profile?);
    let open = || !closed_loop3(&geo_path_pts(profile).unwrap_or_default());
    if pts.len() < 2 || matches!(peel_xf(profile).0, Geo::Path { .. }) && open() {
        return None;
    }
    Some(section_walls(profile, facing, "sweep").map(|(walls, flip)| Tube {
        walls,
        flip,
        frames: rail_frames(Some(rail), &pts, up),
        length: exact_or_sampled_length(rail, &pts),
        mitre: mitred(rail, &pts),
        rail: pts,
    }))
}

/// `_straight_tube`: the [`Tube`] of an `extrude` or a `prism`, its section along a straight rail.
fn straight_tube(base: &Geo, facing: &str) -> Result<Tube, String> {
    let (region, h, what, n) = match base {
        Geo::Extrude { profile: Some(p), height, .. } => {
            let end = extrude_end_cap(Some(p), *height, "end").ok_or(
                "the section of this extrude has no measured extent, so its sides have no coordinates",
            )?;
            ((**p).clone(), *height, "extrude", end.sample(0.5, 0.5).1)
        }
        Geo::Prim { params, .. } => {
            let section = json!({ "sides": params["sides"], "r": params["r"] });
            let ngon = Geo::Prim { kind: "ngon".into(), params: section, x: None };
            (ngon, geom_param(params, "h", 1.0), "prism", [0.0, 0.0, 1.0])
        }
        _ => return Err("this body has no section".into()),
    };
    let (mut walls, flip) = section_walls(&region, facing, what)?;
    let x = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let eu = norm(sub(x, mul(n, dot(x, n))));
    let ev = cross(n, eu);
    let p = if what == "prism" {
        [0.0, 0.0, geo_centroid(base)[2] - h / 2.0]
    } else {
        let p = mul(n, dot(n, curve::sample_pieces(&walls[0])[0]));
        let into = Mat4::of([
            eu[0], eu[1], eu[2], 0.0, ev[0], ev[1], ev[2], 0.0, n[0], n[1], n[2], 0.0, 0.0, 0.0, 0.0, 1.0,
        ]);
        walls = walls.iter().map(|w| curve::transform_pieces(w, &into)).collect();
        p
    };
    let rail = vec![p, add(p, mul(n, h))];
    Ok(Tube { walls, flip, frames: rail.iter().map(|&p| (p, eu, ev)).collect(), rail, length: h, mitre: vec![false] })
}

pub const LAW_NO_CHART: &str = "a mark, one side or a place on the sides of a sweep with `scale:` or `twist:` is not \
                                implemented yet. A `finish` of all the sides works. Put a part on an end cap, or on a \
                                frame of the rail (`rail @ s`)";

/// What [`side_wall`] finds.
enum Sides<'a> {
    Tube(Tube),
    Loft(&'a Geo),
    /// The wall of a round primitive: the head of its own selector, and its chart.
    Round(&'static str, Box<Chart>),
}

const ONE_SIDE: &str =
    "this body has no corner round it, so it has ONE side all round. Leave out `direction:`";

/// `side_wall`: the sides of a body that an outline makes along a way, with no end cap, and the
/// transform above them (op-sem §3.8).
fn side_wall<'a>(host: &'a Geo, facing: &str, way: Option<V3>) -> Result<(Sides<'a>, Mat4), String> {
    let (base, mat) = peel_xf(host);
    match base {
        Geo::Sweep { law, .. } if !law.is_empty() => return Err(LAW_NO_CHART.into()),
        Geo::Sweep { profile, rail: Some(rail), up, .. } => {
            return match sweep_tube(profile.as_deref(), rail, *up, facing) {
                None => Err("`tubular` needs a CLOSED section. An OPEN section sweeps to a ribbon: mount \
                             on that ribbon directly"
                    .into()),
                Some(tube) => Ok((Sides::Tube(tube?), mat)),
            };
        }
        Geo::LoftN { .. } | Geo::Loft { .. } => {
            let solid = match base {
                Geo::LoftN { sections, .. } => loft::capped(sections),
                Geo::Loft { a: Some(a), b: Some(b), .. } => loft::capped(&[(**a).clone(), (**b).clone()]),
                _ => false,
            };
            if !solid {
                return Err("this `loft` joins outlines, so it is a surface already: mount on the loft \
                            itself, without `tubular`"
                    .into());
            }
            if facing == "inward" {
                return Err(
                    "`facing: inward` needs a HOLLOW section, and a loft has only an outer wall".into()
                );
            }
            return Ok((Sides::Loft(base), mat));
        }
        _ => {}
    }
    if let Some((shape, ch)) = round_wall(host, base, facing) {
        return match way {
            _ if !ch.charted => Err(ch.reason),
            Some(_) => Err(ONE_SIDE.into()),
            None => Ok((Sides::Round(shape, Box::new(ch)), Mat4::IDENT)),
        };
    }
    let prism = matches!(base, Geo::Prim { kind, .. } if kind == "prism");
    if prism || matches!(base, Geo::Extrude { profile: Some(p), .. } if loft::is_region(p)) {
        return Ok((Sides::Tube(straight_tube(base, facing)?), mat));
    }
    let say = match base {
        Geo::Prim { kind, .. } if kind == "sphere" => "; for this body write `spherical on` it",
        Geo::Prim { kind, .. } if kind == "box" => {
            "; for this body write `planar(normal: …) on` it, which names one flat side"
        }
        _ => "",
    };
    Err(format!(
        "`tubular` needs a body that ONE outline makes along a way: a `sweep`, a `loft`, an `extrude`, a \
         `cyl`, a `cone` or a `prism`{say}"
    ))
}

/// `_round_wall`: the wall of a `cyl` or a `cone`, also as the `extrude` of a round section or under
/// a `shell`.
fn round_wall(host: &Geo, base: &Geo, facing: &str) -> Option<(&'static str, Chart)> {
    let under = match base {
        Geo::Shell { child: Some(c), .. } => peel_xf(c).0,
        _ => base,
    };
    let disc = |p: &Geo| matches!(p, Geo::Prim { kind, .. } if kind == "disc" || kind == "annulus");
    match under {
        Geo::Prim { kind, .. } if kind == "cone" => Some(("conical", conical_on_solid(host, facing))),
        Geo::Prim { kind, .. } if kind == "cyl" => {
            Some(("cylindrical", cylindrical_on_solid(host, facing)))
        }
        Geo::Extrude { profile: Some(p), .. } if disc(p) => {
            Some(("cylindrical", cylindrical_on_solid(host, facing)))
        }
        _ => None,
    }
}

/// The side toward `way` of the outline of the first section.
fn side_of(what: &Sides, way: V3) -> Result<loft::Side, String> {
    let (row, steps) = match what {
        Sides::Tube(tube) => tube.outline(),
        Sides::Loft(base) => loft::wall_outline(base).ok_or("this loft has no outline")?,
        Sides::Round(..) => return Err(ONE_SIDE.into()),
    };
    loft::side_toward(&row, &steps, way).map_err(String::from)
}

/// `tubular_on_solid`: the chart of `tubular on s`. With `direction:`, of the one side that a ray
/// from the middle of the first section meets; `u` and `v` then run over that side alone.
fn tubular_on_solid(host: &Geo, facing: &str, way: Option<V3>) -> Chart {
    let chart = || -> Result<Chart, String> {
        let (what, mat) = side_wall(host, facing, way)?;
        let side = way.map(|way| side_of(&what, way));
        let mut ch = match what {
            Sides::Round(_, ch) => return Ok(*ch),
            Sides::Tube(tube) => tube.chart(),
            Sides::Loft(base) => {
                let mut ch = surface_chart(base);
                if ch.charted {
                    let (base, e_u) = (base.clone(), ch.e_u);
                    ch.net = Some(crate::net::Lazy::new(move || loft_wall(&base, e_u)));
                }
                ch
            }
        };
        if !ch.charted {
            return Ok(ch);
        }
        if let Some(side) = side {
            let side = side?;
            ch = subrange(ch, side.u.0, side.u.1, 0.0, 1.0);
        }
        Ok(if mat_is_identity(&mat) { ch } else { ch.transformed(mat) })
    };
    chart().unwrap_or_else(uncharted)
}

/// What a finish of `tubular on s` reads beside the planes of the end caps.
pub(crate) enum SideRegion {
    /// The region of the selector of this name, for a round primitive.
    Round(&'static str),
    /// The facets of each wall with the named one first, and the columns of the side toward `way`.
    Walls(Vec<Facets>, Option<(i64, i64)>),
}

/// `tubular_region`, with the refusals of [`tubular_on_solid`]. It has no walls where the named wall
/// is all of the body between its caps.
pub(crate) fn tubular_region(host: &Geo, facing: &str, way: Option<V3>) -> Result<SideRegion, String> {
    let ch = tubular_on_solid(host, facing, way);
    if !ch.charted {
        return Err(ch.reason);
    }
    let (what, mat) = side_wall(host, facing, way)?;
    let side = way.map(|way| side_of(&what, way)).transpose()?;
    let mut walls = match &what {
        Sides::Round(shape, _) => return Ok(SideRegion::Round(shape)),
        Sides::Tube(tube) => (0..tube.walls.len()).map(|k| tube.grid(k)).collect(),
        Sides::Loft(base) => vec![loft_grid(base)],
    };
    if way.is_none() && walls.len() == 1 {
        walls.clear();
    }
    for p in walls.iter_mut().flat_map(|w| &mut w.at) {
        *p = mat.xform_point(*p);
    }
    Ok(SideRegion::Walls(walls, side.map(|s| s.k)))
}

// --------------------------------------------------------------------------- //
//  Revolve + loft charts — Phase 2 Slice 5b                                    //
// --------------------------------------------------------------------------- //
//
// Same ARC-LENGTH discipline as the sweep tier: `math.dist`/`math.hypot` =
// [`dist2`]/[`dist3`]/[`hypot2`] (`vector_norm`), every builtin `sum()` =
// [`neumaier_sum`], naive `_len` (sqrt·dot, [`length`]) only for the `_norm`/
// `_cross` frame math.

/// `_closed_loop` for a 2-D meridian `(r, z)` chain — `math.dist` on 2-tuples
/// (`vector_norm`). Drives the revolve's `dv` (a closed meridian → a torus).
fn closed_loop2(pts: &[[f64; 2]]) -> bool {
    pts.len() >= 3 && dist2(pts[0], pts[pts.len() - 1]) < 1e-6
}

/// The exact curve of a revolve profile. A filled path and a `polygon` have no spine
/// ([`geo_path_pieces`]), so their curve is the outline that `loft` reads.
fn meridian_pieces(prof: &Geo) -> Option<(Vec<Piece>, Mat4)> {
    geo_path_pieces(prof).or_else(|| crate::loft::section(prof).ok())
}

/// `(r, z)` samples of the outline of a revolve profile, empty where it has not one outline.
fn meridian_outline(prof: &Geo) -> Vec<[f64; 2]> {
    geo_path_pts(prof)
        .filter(|pts| !pts.is_empty())
        .or_else(|| {
            let (pieces, mat) = meridian_pieces(prof)?;
            Some(curve::sample_pieces(&pieces).iter().map(|p| mat.xform_point(*p)).collect())
        })
        .unwrap_or_default()
        .iter()
        .map(|p| [hypot2(p[0], p[1]), p[2]])
        .collect()
}

/// Two opposite corners `(r, z)` of the bounds of a revolve profile that has not one
/// outline, such as a region with a hole. The profile lies in a half-plane of the Z axis,
/// so the least and the largest |x| and |y| belong to the least and the largest radius.
fn meridian_box(prof: &Geo) -> Vec<[f64; 2]> {
    let Some((lo, hi)) = geom::geo_aabb(prof) else { return Vec::new() };
    let near = |i: usize| if lo[i] <= 0.0 && hi[i] >= 0.0 { 0.0 } else { lo[i].abs().min(hi[i].abs()) };
    let far = |i: usize| lo[i].abs().max(hi[i].abs());
    vec![[hypot2(near(0), near(1)), lo[2]], [hypot2(far(0), far(1)), hi[2]]]
}

/// `_meridian_pts` (`chart.py:894`): `(r, z)` samples of a revolve profile —
/// `r = math.hypot(x, y)` (distance from the Z axis, `vector_norm`), `z`. Falls
/// back to the `_geo_aabb` (already in `geom`) when the profile has no path spine:
/// a vertical segment at the max |x| of the bbox.
fn meridian_pts(prof: &Geo) -> Vec<[f64; 2]> {
    let pts = meridian_outline(prof);
    if !pts.is_empty() {
        return pts;
    }
    if let Some((lo, hi)) = geom::geo_aabb(prof) {
        let r = lo[0].abs().max(hi[0].abs());
        return vec![[r, lo[2]], [r, hi[2]]];
    }
    Vec::new()
}

/// The revolve meridian arc-length walk (`mer_at`, `chart.py:854`) →
/// `(r, z, dr, dz)` at v. Its own inline table (NOT `sample_polyline`), with the
/// `or i == last` clamp — same shape as `rail_at`.
fn mer_at(mer: &[[f64; 2]], seg: &[f64], total: f64, v: f64) -> (f64, f64, f64, f64) {
    // Bounds-clamp only — non-finite v is refused upstream, see `rail_at`.
    let target = v.clamp(0.0, 1.0) * total;
    let mut acc = 0.0;
    let m = seg.len();
    for (i, &d) in seg.iter().enumerate() {
        if acc + d >= target || i == m - 1 {
            let f = if d > 1e-12 { (target - acc) / d } else { 0.0 };
            let r = mer[i][0] + (mer[i + 1][0] - mer[i][0]) * f;
            let z = mer[i][1] + (mer[i + 1][1] - mer[i][1]) * f;
            let dr = mer[i + 1][0] - mer[i][0];
            let dz = mer[i + 1][1] - mer[i][1];
            return (r, z, dr, dz);
        }
        acc += d;
    }
    let last = mer.len() - 1;
    (mer[last][0], mer[last][1], 0.0, 1.0)
}

/// `_revolve_shell` (`chart.py:842`): a surface of revolution about Z from an OPEN
/// meridian. `smp` places `o = (r·cosθ, r·sinθ, z)` at `θ = ang·u`; the meridian
/// tangent `(dr·cs, dr·sn, dz)` and `n = flip·norm((−sn,cs,0) × t_v)` are naive
/// `_norm`/`_cross`. `E_u = ang·(rmin+rmax)/2`, `E_v = total` (meridian arc-length).
/// metric iff the meridian is vertical (a cylinder); PERIODIC-u iff a full (τ)
/// revolution; PERIODIC-v iff the meridian closes (a torus). `facing:inward` flips
/// the frame to the concave side.
fn revolve_shell(profile: Option<&Geo>, angle: f64, facing: &str) -> Chart {
    let mer: Vec<[f64; 2]> = profile.map(meridian_pts).unwrap_or_default();
    if mer.len() < 2 {
        return uncharted("revolve shell has a degenerate profile");
    }
    // `getattr(rev, "angle", TAU) or TAU`: a falsy (zero) angle folds to τ.
    let ang = if angle == 0.0 { TAU } else { angle };
    let (mut rmin, mut rmax) = mer.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), m| {
        (lo.min(m[0]), hi.max(m[0]))
    });
    // `seg`/`total` are the WALK — `mer_at` steps this, sampled, deliberately.
    let seg: Vec<f64> = mer.windows(2).map(|w| dist2(w[0], w[1])).collect();
    let total = {
        let s = neumaier_sum(seg.iter().copied());
        if s == 0.0 {
            1.0
        } else {
            s
        }
    };
    // the EXTENTS are the exact meridian's: E_v its arc length, E_u the mean
    // radius swept through `ang` (spec §3.7.1, `meridian_exact`).
    let mut e_v = total;
    if let Some(profile) = profile {
        if let Some((len, (r0, r1), _zr)) = meridian_exact(profile) {
            e_v = if len == 0.0 { total } else { len };
            rmin = r0;
            rmax = r1;
        }
    }
    let flip = if facing == "inward" { -1.0 } else { 1.0 };
    // vertical meridian (POSSIBLY the exact rmin/rmax) ⇒ cylinder ⇒ metric.
    let straight = (rmax - rmin) < 1e-6;
    let du = if (ang - TAU).abs() < 1e-6 {
        Domain::Periodic
    } else {
        Domain::Bounded
    };
    let dv = if closed_loop2(&mer) {
        Domain::Periodic
    } else {
        Domain::Bounded
    };
    let (mer_c, seg_c) = (mer.clone(), seg);
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let th = ang * u;
        let (cs, sn) = (libm::cos(th), libm::sin(th));
        let (r, z, dr, dz) = mer_at(&mer_c, &seg_c, total, v);
        let o = [r * cs, r * sn, z];
        let t_u = [flip * -sn, flip * cs, 0.0]; // flip a tangent too → RH frame
        let t_v = norm([dr * cs, dr * sn, dz]);
        let n = mul(norm(cross([-sn, cs, 0.0], t_v)), flip);
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, ang * (rmin + rmax) / 2.0, e_v);
    ch.metric = straight;
    ch.metric_reason =
        "a curved/slanted meridian develops non-rectangularly — use `spread`".into();
    ch.domain_u = du;
    ch.domain_v = dv;
    ch.seat = revolve_seat(profile, flip);
    ch
}

// `sample_polyline` (`pathmath.py:32`, reached via `_path_sample_at`,
// `evaluator.py:1410`) lives in ONE place — `crate::pathmath` — because the rig
// pose core (`travel` joints) and the chart layer (`@ t`, loft profiles) MUST
// ride bit-identical curves. It used to be duplicated here; the two copies
// silently diverged (the `compile`-side twin was naive `sqrt(Σ)` where the
// reference is `math.dist`), which is exactly the failure mode a second copy
// invites. Do not re-inline it.

/// `_loft_ribbon` (`chart.py`): a skinned band between two profiles. The pairs of
/// profile points come from [`crate::loft`], the ONE correspondence the realizer
/// reads too. `smp` lerps the pair at `u` by `v`; `t_u` is a central
/// finite-difference along the profile AT `v`, `t_v = norm(pb − pa)`,
/// `n = norm(t_u × t_v)` (naive `_norm`/`_cross`). `E_u` is the first profile's
/// exact arc length, `E_v = 1`, `metric = false`, PERIODIC-u iff BOTH profiles
/// close.
fn loft_ribbon(a: Option<&Geo>, b: Option<&Geo>) -> Chart {
    // the samples of one profile, with its rounded corners
    let rim = |g: &Geo| match loft::rounded(g, false) {
        Some((p, m)) => Some(curve::sample_pieces(&p).iter().map(|&q| m.xform_point(q)).collect()),
        None => geo_path_pts(g),
    };
    let a_pts: Vec<V3> = a.and_then(rim).unwrap_or_default();
    let b_pts: Vec<V3> = b.and_then(rim).unwrap_or_default();
    if a_pts.is_empty() || b_pts.is_empty() {
        return uncharted("loft ribbon needs two open profiles");
    }
    let pairs = match loft::topology(&a_pts, &b_pts) {
        Err(e) => return uncharted(e.trim_start_matches("E-CAP: ")),
        Ok(loft::Kind::Closed) => match loft::ring_pairs(&a_pts, &b_pts) {
            Some(p) => p,
            None => {
                return uncharted(
                    "the wall of this loft does not pair its two closed profiles point by \
                     point (they differ in outline, start or direction), so a (u, v) names \
                     no one place on it — give both profiles the same outline, start and \
                     direction",
                )
            }
        },
        Ok(_) => {
            let sec = |g: Option<&Geo>, pts: &[V3]| {
                g.and_then(geo_path_pieces)
                    .unwrap_or_else(|| (loft::lines(pts), Mat4::IDENT))
            };
            loft::sheet_pairs(&sec(a, &a_pts), &sec(b, &b_pts))
        }
    };
    // `E_u` is the first profile's EXACT arc length (spec §3.7.1); the walk below
    // stays on the canonical samples — it has to land on the realized mesh.
    let la = exact_or_sampled_length(a.unwrap(), &a_pts);
    let du = if closed_loop3(&a_pts) && closed_loop3(&b_pts) {
        Domain::Periodic
    } else {
        Domain::Bounded
    };
    let walk = loft::Walk::new(pairs);
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let (pa, pb) = walk.at(u);
        let o = lerp_dir(pa, pb, v);
        let (a1, b1) = walk.at((u + 1e-3).min(1.0));
        let (a0, b0) = walk.at((u - 1e-3).max(0.0));
        let (mut past, mut back) = (lerp_dir(a1, b1, v), lerp_dir(a0, b0, v));
        let at = |u: f64| {
            let (a, b) = walk.at(u);
            lerp_dir(a, b, v)
        };
        let (e, f) = (sub(past, at(u + 1e-3 - 1e-7)), sub(at(u - 1e-3 + 1e-7), back));
        let inside = (1e-3..=1.0 - 1e-3).contains(&u);
        if inside && dot(e, f) < 0.98 * (dot(e, e) * dot(f, f)).sqrt() {
            // near a corner of the profile: the tangent is the one of its own side
            (past, back) = (at(u + 1e-7), at(u - 1e-7));
        }
        let t_u = norm(sub(past, back));
        let t_v = norm(sub(pb, pa));
        let n = norm(cross(t_u, t_v));
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, la, 1.0);
    ch.metric = false;
    ch.metric_reason = "a loft is generally warped — use `spread`".into();
    ch.domain_u = du;
    ch
}

/// A loft of three or more FILLED sections (`chart.py::is_solid_loft`): a solid, so
/// `@ center` is its centroid.
pub(crate) fn is_solid_loft(geo: &Geo) -> bool {
    matches!(peel_xf(geo).0, Geo::LoftN { sections, .. } if loft::capped(sections))
}

/// The wall of `loft([a, b, c, …])` (`chart.py::_loft_through`), read on the exact
/// surface ([`loft::Through`]). Its front is profile × ruling; the front of a solid
/// is its outside.
fn loft_through(sections: &[Geo], curves: &[Vec<Piece>], ruled: bool) -> Chart {
    let flip = loft::capped(sections) && loft::skin(curves, ruled, true).flipped;
    let la = exact_or_sampled_length(&sections[0], &loft::section_samples(curves)[0]);
    let walk = loft::Through::new(curves.to_vec(), ruled);
    let du = if walk.closed { Domain::Periodic } else { Domain::Bounded };
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let (o, a, b) = walk.at(u, v);
        let (mut t_u, t_v) = (norm(a), norm(b));
        let mut n = norm(cross(t_u, t_v));
        if flip {
            // one tangent turns with the normal
            t_u = mul(t_u, -1.0);
            n = mul(n, -1.0);
        }
        (o, n, t_u, t_v)
    });
    let mut ch = Chart::new(sample_fn, la, 1.0);
    ch.metric = false;
    ch.metric_reason = "a loft is generally warped — use `spread`".into();
    ch.domain_u = du;
    ch
}

/// `_loft_columns`: the `u` of each column of the facets of a solid loft.
fn loft_columns(base: &Geo) -> Vec<f64> {
    let (row, steps) = loft::wall_outline(base).unwrap_or_default();
    let pts = loft::outline_samples(&row, &steps);
    let lens: Vec<f64> = pts.windows(2).map(|w| dist3(w[0], w[1])).collect();
    let total = neumaier_sum(lens.iter().copied());
    let (mut us, mut acc) = (vec![0.0], 0.0);
    for d in &lens {
        acc += d;
        us.push(acc / total);
    }
    us
}

/// `_loft_wall`: the facets of a solid loft with their measures, for a mark on them.
fn loft_wall(base: &Geo, e_u: f64) -> crate::net::Wall {
    let grid = loft_grid(base);
    let round = || crate::vecnorm::sum(grid.at[..=grid.cols].windows(2).map(|p| dist3(p[0], p[1])));
    let e_u = if e_u == 0.0 { round() } else { e_u };
    let diagonal = if matches!(base, Geo::LoftN { .. }) { 1 } else { -1 };
    crate::net::Wall::new(grid.cols, grid.at, loft_columns(base), e_u, diagonal)
}

/// `_loft_grid`: the facets of the wall of a solid loft.
fn loft_grid(base: &Geo) -> Facets {
    let (ch, mut us) = (surface_chart(base), loft_columns(base));
    let rows = match base {
        Geo::LoftN { curves, ruled, .. } => (curves.len() - 1) * if *ruled { 1 } else { loft::STEPS },
        _ => 1,
    };
    let n = us.len() - 1;
    us[n] = 0.0; // the seam
    let row = |i: usize| us.iter().map(move |&u| (u, i as f64 / rows as f64));
    Facets { cols: n, at: (0..=rows).flat_map(row).map(|(u, v)| ch.sample(u, v).0).collect() }
}

// --------------------------------------------------------------------------- //
//  Cap family + planar-cut (faces) charts — Phase 2 Slice 5c                   //
// --------------------------------------------------------------------------- //
//
// A "profile-along-an-axis" solid (loft / sweep / sector-revolve / extrude / cyl·
// cone·prism) has END caps that ARE its profile posed at the two ends of the axis.
// `cap on X at:start|end` charts one exactly from that profile — centre, plane,
// extent — beating the bbox face (which mis-centres a drooped/tapered/rail-posed
// cap). All builders share `cap_chart_from`. `_geo_centroid`/`_geo_aabb`/
// `_path_sample_at`/`_meridian_pts` reuse the already-ported measurers.

/// A V3 from a JSON array (`[x,y,z]`) — `None` if not a 3-number array.
fn v3_of(v: &Value) -> Option<V3> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

/// `_cap_chart_from` (`chart.py:252`): a planar Chart for one end cap — origin `o`,
/// outward unit normal `n_out`, in-plane tangents `t_u`/`t_v`, profile extents.
/// `metric=true`, `simply=true` (the `Chart::new` defaults).
fn cap_chart_from(o: V3, n_out: V3, e_u: f64, e_v: f64, t_u: V3, t_v: V3) -> Chart {
    let (c, n, tu, tv, eu, ev) = (o, n_out, t_u, t_v, e_u, e_v);
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let oo = add(c, add(mul(tu, (u - 0.5) * eu), mul(tv, (v - 0.5) * ev)));
        (oo, n, tu, tv)
    });
    let mut ch = Chart::new(sample_fn, e_u, e_v);
    ch.flat = true;
    ch.seat = Some(crate::seat::SeatHost::Plane);
    ch
}

/// `_profile_extent` (`chart.py:261`): (E_u, E_v) of a cap profile — its flat chart
/// when it has one, else its `_geo_aabb`'s two broad spans (a hollow annulus/sector
/// has no flat chart but a real ring cap face). `None` only if it has no extent.
fn profile_extent(prof: &Geo) -> Option<(f64, f64)> {
    let pch = surface_chart(prof);
    if pch.charted && (pch.e_u != 0.0 || pch.e_v != 0.0) {
        return Some((pch.e_u, pch.e_v));
    }
    let (lo, hi) = geom::geo_aabb(prof)?;
    let mut spans = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    // sorted(..., reverse=True): the two broad axes (the profile is ~flat in the 3rd)
    spans.sort_by(|a, b| b.partial_cmp(a).unwrap());
    Some((spans[0], spans[1]))
}

/// `_prim_end_cap` (`chart.py:317`): a cyl/cone/prism's ±Z caps (start = bottom
/// face −Z, end = top +Z). A pointed cone (r≤0 at the queried end) has no cap.
/// The bottom swaps tangents to stay right-handed.
fn prim_end_cap(kind: &str, params: &Value, which: &str) -> Option<Chart> {
    let r = if kind == "cone" {
        if which == "start" {
            geom_param(params, "r0", 0.5)
        } else {
            geom_param(params, "r1", 0.0)
        }
    } else {
        geom_param(params, "r", 0.5)
    };
    if r <= 1e-9 {
        return None;
    }
    let h = geom_param(params, "h", 1.0);
    let e = 2.0 * r;
    if which == "start" {
        Some(cap_chart_from(
            [0.0, 0.0, -h / 2.0],
            [0.0, 0.0, -1.0],
            e,
            e,
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
        ))
    } else {
        Some(cap_chart_from(
            [0.0, 0.0, h / 2.0],
            [0.0, 0.0, 1.0],
            e,
            e,
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ))
    }
}

/// `_loft_end_cap` (`chart.py`): a loft's caps ARE its end profiles (start = the
/// first, end = the last), each beside its neighbour section, oriented OUTWARD
/// (away from the other). A charted profile gives the
/// exact plane; a hollow (annulus) profile falls back to its centroid + the
/// profile-to-profile axis.
fn loft_end_cap(a: Option<&Geo>, b: Option<&Geo>, which: &str) -> Option<Chart> {
    let (prof, other) = if which == "start" { (a, b) } else { (b, a) };
    let prof = prof?;
    let other_c = other.map(geo_centroid).unwrap_or([0.0, 0.0, 0.0]);
    let pch = surface_chart(prof);
    if pch.charted {
        let (o, pn, mut t_u, mut t_v) = pch.sample(0.5, 0.5);
        if dot(pn, pn) >= 1e-12 {
            let mut pn = norm(pn);
            if dot(pn, sub(o, other_c)) < 0.0 {
                pn = mul(pn, -1.0);
                std::mem::swap(&mut t_u, &mut t_v);
            }
            return Some(cap_chart_from(o, pn, pch.e_u, pch.e_v, t_u, t_v));
        }
    }
    let ext = profile_extent(prof)?;
    let o_c = geo_centroid(prof);
    let n_out = sub(o_c, other_c);
    if dot(n_out, n_out) < 1e-12 {
        return None;
    }
    let n_out = norm(n_out);
    let (t_u, t_v) = axis_basis(n_out);
    Some(cap_chart_from(o_c, n_out, ext.0, ext.1, t_u, t_v))
}

/// `_sweep_end_cap` (`chart.py:362`): the profile posed at the rail ends (start =
/// t=0 faces −tangent, end = t=1 faces +tangent). A CLOSED rail (a torus) has no
/// caps. Origin+normal come from the RAIL, so a hollow (annulus) pipe caps fine.
fn sweep_end_cap(
    rail: Option<&Geo>,
    profile: Option<&Geo>,
    law: &[crate::sweep_law::Row],
    which: &str,
) -> Option<Chart> {
    let pts = rail.and_then(geo_path_pts)?;
    if pts.len() < 2 {
        return None;
    }
    let dlast = sub(pts[0], pts[pts.len() - 1]);
    if dot(dlast, dlast) < 1e-9 {
        return None; // closed loop → no caps
    }
    let mut ext = profile.and_then(profile_extent)?;
    let (t, sgn) = if which == "start" { (0.0, -1.0) } else { (1.0, 1.0) };
    // the end section has the scale of that end
    if let Some(row) = if which == "start" { law.first() } else { law.last() } {
        if row[1] == 0.0 {
            return None;
        }
        ext = (ext.0 * row[1], ext.1 * row[2]);
    }
    // the exact end frame (spec §3.7.1), with the sampled polyline as fallback.
    let (o, tan) = match curve::path_sample_at(rail.and_then(geo_path_pieces), t) {
        Some(s) => s,
        None => sample_polyline(&pts, t)?,
    };
    if dot(tan, tan) < 1e-12 {
        return None;
    }
    let n_out = norm(mul(tan, sgn));
    let (t_u, t_v) = axis_basis(n_out);
    Some(cap_chart_from(o, n_out, ext.0, ext.1, t_u, t_v))
}

/// `_revolve_end_cap` (`chart.py:386`): a PARTIAL revolve (a sector, angle < τ) has
/// two flat caps — the meridian profile in its radial/Z plane at θ=0 (start) and
/// θ=angle (end); the normal is the ∓θ̂. A full revolution is closed → None.
fn revolve_end_cap(profile: Option<&Geo>, angle: f64, which: &str) -> Option<Chart> {
    let ang = if angle == 0.0 { TAU } else { angle };
    if ang >= TAU - 1e-6 {
        return None;
    }
    // the corners of the bounds stand for a region with no one outline
    let mer: Vec<[f64; 2]> = profile
        .map(|p| Some(meridian_outline(p)).filter(|m| !m.is_empty()).unwrap_or_else(|| meridian_box(p)))
        .unwrap_or_default();
    if mer.len() < 2 {
        return None;
    }
    let (mut rmin, mut rmax) = mer
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), m| {
            (lo.min(m[0]), hi.max(m[0]))
        });
    let (mut zmin, mut zmax) = mer
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), m| {
            (lo.min(m[1]), hi.max(m[1]))
        });
    // the cap IS the meridian in its radial/Z plane, so its extents are the
    // EXACT extremes of the two linear functionals (spec §3.7.1) — a sampled
    // curve's extremes sit inside the true ones by the sagitta.
    if let Some(profile) = profile {
        if let Some((_len, (r0, r1), (z0, z1))) = meridian_exact(profile) {
            rmin = r0;
            rmax = r1;
            zmin = z0;
            zmax = z1;
        }
    }
    let r_c = (rmin + rmax) / 2.0;
    let z_c = (zmin + zmax) / 2.0;
    let e_u = rmax - rmin;
    let e_v = zmax - zmin;
    let th = if which == "start" { 0.0 } else { ang }; // SCREW lathes θ: 0 → angle
    let (cs, sn) = (libm::cos(th), libm::sin(th));
    let radial: V3 = [cs, sn, 0.0];
    let zc: V3 = [0.0, 0.0, 1.0];
    let o: V3 = [r_c * cs, r_c * sn, z_c];
    Some(if which == "start" {
        cap_chart_from(o, [sn, -cs, 0.0], e_u, e_v, radial, zc) // −θ̂(0) = radial × Z
    } else {
        // +θ̂(angle) = Z × radial: u runs along Z here, so the two extents change places too
        cap_chart_from(o, [-sn, cs, 0.0], e_v, e_u, zc, radial)
    })
}

/// `_extrude_end_cap` (`chart.py:412`): the profile at the base (start, −axis) and
/// top (end, +axis·height). A hollow (annulus) profile falls back to centroid +
/// local ±Z + bbox extent.
fn extrude_end_cap(profile: Option<&Geo>, h: f64, which: &str) -> Option<Chart> {
    let profile = profile?;
    let pch = surface_chart(profile);
    if pch.charted {
        let (o, pn, t_u, t_v) = pch.sample(0.5, 0.5);
        if dot(pn, pn) >= 1e-12 {
            let pn = norm(pn); // profile plane normal = extrude axis
            if which == "start" {
                return Some(cap_chart_from(o, mul(pn, -1.0), pch.e_u, pch.e_v, t_v, t_u)); // swap → RH
            }
            return Some(cap_chart_from(add(o, mul(pn, h)), pn, pch.e_u, pch.e_v, t_u, t_v));
        }
    }
    let e = profile_extent(profile)?;
    let c = geo_centroid(profile);
    if which == "start" {
        Some(cap_chart_from(
            c,
            [0.0, 0.0, -1.0],
            e.0,
            e.1,
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
        ))
    } else {
        Some(cap_chart_from(
            add(c, [0.0, 0.0, h]),
            [0.0, 0.0, 1.0],
            e.0,
            e.1,
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ))
    }
}

/// `_cap_chart` (`chart.py:301`): the local (un-transformed) Chart of `base`'s
/// start|end cap, or `None` if `base` has no such cap. Dispatch over the
/// profile-along-an-axis family. (No `G.Group` arm — an instance host is not a
/// modeled `Geo` node in the Rust subset, so it can never reach here.)
fn cap_chart(base: &Geo, which: &str) -> Option<Chart> {
    match base {
        Geo::Loft { a, b } => loft_end_cap(a.as_deref(), b.as_deref(), which),
        Geo::LoftN { sections, .. } => {
            let n = sections.len();
            let i = if which == "start" { 0 } else { n.checked_sub(2)? };
            loft_end_cap(sections.get(i), sections.get(i + 1), which)
        }
        Geo::Sweep { profile, rail, law, .. } => {
            sweep_end_cap(rail.as_deref(), profile.as_deref(), law, which)
        }
        Geo::Revolve { profile, angle, .. } => revolve_end_cap(profile.as_deref(), *angle, which),
        Geo::Extrude { profile, height, .. } => extrude_end_cap(profile.as_deref(), *height, which),
        Geo::Prim { kind, params, .. } if matches!(kind.as_str(), "cyl" | "cone" | "prism") => {
            prim_end_cap(kind, params, which)
        }
        _ => None,
    }
}

/// `_cap_on_solid` (`chart.py:277`): `cap on <profile-along-axis solid> at:start|end`
/// — chart the START/END cap in the host's own (peeled) frame, then push through
/// the host transform. A cap-less host is `_uncharted` → the evaluator's E-CAP.
fn cap_on_solid(host: &Geo, which: &str) -> Chart {
    let (base, mat) = peel_xf(host);
    // An INSTANCE value is a `Group` (`chart.py:993`). A selector charts raw solids,
    // so it cannot reach a sub-shape's members: the steer names the port instead.
    if let Geo::Group { .. } = base {
        return uncharted(
            "`cap` cannot reach inside a sub-shape INSTANCE — an instance is \
             mounted/measured by its PORTS: declare `anchor top = …` in the \
             shape and use `to:<part>.top` (selectors chart raw solids only)",
        );
    }
    match cap_chart(base, which) {
        Some(ch) => {
            if mat_is_identity(&mat) {
                ch
            } else {
                ch.transformed(mat)
            }
        }
        None => uncharted(
            "`cap` needs a profile-along-an-axis solid with an end cap — a loft, an \
             open-rail sweep, a partial `revolve` (a sector), an extrude, or a \
             cyl/cone/prism. A full revolution / closed-rail sweep is end-less; a \
             pointed cone's apex is a point (only `at:start` has a cap); a cube / \
             sphere / boolean has no construction cap (select its face with \
             `planar` / `cylindrical`).",
        ),
    }
}

/// `_planar_cut_chart` (`chart.py:479`): the PLANAR face a plane cut into an
/// axis-aligned box — the analytic mount face of `A ∩|∖ halfspace` (§10). Clip the
/// plane to the box's 12 edges, take the crossing polygon's centroid (`sum()` =
/// [`neumaier_sum`]) + extent in the `axis_basis` tangent frame. `_uncharted` if
/// the plane misses the box (< 3 crossings). The single `t = da/(da−db)` per edge
/// and the tangent-frame dots are exact; only the centroid is Neumaier.
fn planar_cut_chart(bmin: V3, bmax: V3, n_out: V3, p: V3) -> Chart {
    let n_out = norm(n_out);
    let d = dot(n_out, p); // plane: N·x = d
    let xs = [bmin[0], bmax[0]];
    let ys = [bmin[1], bmax[1]];
    let zs = [bmin[2], bmax[2]];
    let mut corners: Vec<V3> = Vec::with_capacity(8);
    for &x in &xs {
        for &y in &ys {
            for &z in &zs {
                corners.push([x, y, z]);
            }
        }
    }
    let mut pts: Vec<V3> = Vec::new();
    for i in 0..corners.len() {
        let a = corners[i];
        for b in &corners[i + 1..] {
            let b = *b;
            // a box edge differs in exactly ONE axis
            if (0..3).filter(|&k| (a[k] - b[k]).abs() > 1e-12).count() != 1 {
                continue;
            }
            let da = dot(n_out, a) - d;
            let db = dot(n_out, b) - d;
            if (da > 0.0) != (db > 0.0) && (da - db).abs() > 1e-12 {
                let t = da / (da - db);
                pts.push([
                    a[0] + t * (b[0] - a[0]),
                    a[1] + t * (b[1] - a[1]),
                    a[2] + t * (b[2] - a[2]),
                ]);
            }
        }
    }
    if pts.len() < 3 {
        return uncharted(
            "the cut plane does not cross the host solid — no cut face to mount on",
        );
    }
    let n = pts.len() as f64;
    let o0: V3 = [
        neumaier_sum(pts.iter().map(|q| q[0])) / n,
        neumaier_sum(pts.iter().map(|q| q[1])) / n,
        neumaier_sum(pts.iter().map(|q| q[2])) / n,
    ];
    let (t_u, t_v) = axis_basis(n_out);
    let us: Vec<f64> = pts.iter().map(|q| dot(sub(*q, o0), t_u)).collect();
    let vs: Vec<f64> = pts.iter().map(|q| dot(sub(*q, o0), t_v)).collect();
    let umin = us.iter().cloned().fold(f64::INFINITY, f64::min);
    let umax = us.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let vmin = vs.iter().cloned().fold(f64::INFINITY, f64::min);
    let vmax = vs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let e_u = umax - umin;
    let e_v = vmax - vmin;
    // recentre the origin on the extent box (the chart's (0.5,0.5) = face centre)
    let face_c = add(
        o0,
        add(mul(t_u, (umax + umin) / 2.0), mul(t_v, (vmax + vmin) / 2.0)),
    );
    let (c, nn, tu, tv, eu, ev) = (face_c, n_out, t_u, t_v, e_u, e_v);
    let sample_fn: SampleFn = std::rc::Rc::new(move |u, v| {
        let o = add(c, add(mul(tu, (u - 0.5) * eu), mul(tv, (v - 0.5) * ev)));
        (o, nn, tu, tv)
    });
    let mut ch = Chart::new(sample_fn, e_u, e_v);
    ch.flat = true;
    ch.seat = Some(crate::seat::SeatHost::Plane);
    ch
}

// --------------------------------------------------------------------------- //
//  Dispatch                                                                   //
// --------------------------------------------------------------------------- //

/// The `cap`/`caps` selector's `end:` word (built at eval), defaulting to `"end"`.
fn cap_end_of(params: &Value) -> &str {
    params.get("end").and_then(Value::as_str).unwrap_or("end")
}

/// Resolve a surface value to its Chart (opsem §3.8). The analytic tier is
/// complete: flat, curved-host (cyl/cone/sphere), sweep/revolve/loft, cap, and the
/// planar-cut (`Faces`) face all chart. No analytic surface kind remains a
/// "not-ported" stub — only genuine geometric `_uncharted` reasons remain.
///
/// The `facing="outward"` default of `surface_chart(ev, geo, facing="outward")`
/// (`chart.py:934`) — every reference call site EXCEPT the two mount tiers, which
/// carry the combinator's own word (see [`surface_chart_facing`]).
pub fn surface_chart(geo: &Geo) -> Chart {
    surface_chart_facing(geo, "outward")
}

/// The chart of a rounded region (`_rounded_chart`), from the chart `ch` of the sharp one:
/// the same axes, and the box of the rounded outline. The chart of a region is affine.
fn rounded_chart(mut ch: Chart, pieces: &[Piece]) -> Chart {
    if !ch.charted {
        return ch;
    }
    let corner = |c: &Chart| {
        let o = c.sample(0.0, 0.0).0;
        (o, sub(c.sample(1.0, 0.0).0, o), sub(c.sample(0.0, 1.0).0, o))
    };
    let (mut o, mut du, mut dv) = corner(&ch);
    let n = cross(du, dv);
    // the dual axes: u and v of a point
    let ends = |w: V3| {
        let w = mul(w, 1.0 / dot(n, n));
        pieces.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), pc| {
            let (a, b) = curve::piece_linear_range(pc, w, -dot(o, w));
            (lo.min(a), hi.max(b))
        })
    };
    let ((u0, u1), (v0, v1)) = (ends(cross(dv, n)), ends(cross(n, du)));
    if [u0, u1 - 1.0, v0, v1 - 1.0].iter().any(|e| e.abs() > 1e-12) {
        ch = subrange(ch, u0, u1, v0, v1);
        (o, du, dv) = corner(&ch);
    }
    let ring = curve::sample_pieces(pieces);
    ch.contains_fn = Some(Box::new(move |u, v| {
        crate::loft::in_region(&ring, add(o, add(mul(du, u), mul(dv, v))))
    }));
    ch
}

/// `surface_chart(ev, geo, facing)` (`chart.py:934`) — `facing` is the inner/outer
/// side asked for when the surface is mounted DIRECTLY (a `revolve` shell / `sweep`
/// tube), carried from the mount combinator's `facing:` arg. A SELECTOR host carries
/// its own `facing:` in `params`, and that one WINS.
///
/// The word must be threaded from the combinator, not defaulted: `_chart_frames`
/// passes `self._enum_word(n, "facing", "outward")` (`evaluator.py:2695`), so
/// `radial … on (revolve …) facing:inward` charts the CONCAVE side. Defaulting to
/// `"outward"` there flips the u/normal basis columns of every stamp — a sign
/// divergence with no other visible symptom.
pub fn surface_chart_facing(geo: &Geo, facing: &str) -> Chart {
    match geo {
        Geo::SubSurf { base, u0, u1, v0, v1 } => {
            let Some(b) = base else {
                return uncharted("sub-range of an empty surface");
            };
            let parent = surface_chart_facing(b, facing);
            subrange(parent, *u0, *u1, *v0, *v1)
        }
        Geo::SideRef { base, side: s } => {
            let Some(b) = base else {
                return uncharted("side of an empty surface");
            };
            let parent = surface_chart_facing(b, facing);
            side(parent, s)
        }
        Geo::Bevel { child: Some(c), .. } if crate::loft::is_rounded(geo) => {
            let ch = surface_chart_facing(c, facing);
            match crate::loft::rounded(geo, false) {
                Some((pieces, _)) => rounded_chart(ch, &pieces),
                None => ch,
            }
        }
        Geo::Xf { mat, child: Some(c), .. } if crate::loft::rounded(geo, false).is_some() => {
            let ch = surface_chart_facing(c, facing);
            if ch.charted { ch.transformed(as_mat4(mat)) } else { ch }
        }
        Geo::Xf { .. } | Geo::Bevel { .. } => {
            // peel transforms AND a cosmetic bevel off a surface VALUE, then push
            // the chart through the accumulated transform.
            let (base, mat) = peel_xf(geo);
            let ch = surface_chart_facing(base, facing);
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
                "cylindrical" => cylindrical_on_solid(host, facing_of(params, facing)),
                "conical" => conical_on_solid(host, facing_of(params, facing)),
                "spherical" => spherical_on_solid(host, facing_of(params, facing)),
                // `cap on X at:start|end` charts one END cap from its profile;
                // `caps` names BOTH ends (finish-only — mounting on it E-CAPs).
                "cap" => cap_on_solid(host, cap_end_of(params)),
                "caps" => uncharted(
                    "`caps` names BOTH end caps — mount a single seat with \
                     `cap on X at:start|end`; `caps` is for finishing both ends at once",
                ),
                "tubular" => {
                    let way = params.get("direction").and_then(v3_of);
                    tubular_on_solid(host, facing_of(params, facing), way)
                }
                other => uncharted(format!("unknown surface selector {other}")),
            }
        }
        Geo::Prim { kind, params, .. } => {
            if vocab::is_flat_surface_kind(kind) {
                flat_chart(kind, params)
            } else {
                uncharted(format!("a {kind} is a solid, not a mountable surface"))
            }
        }
        // A `Sweep` surface VALUE (an open profile → ruled ribbon; a closed section
        // → tube). A DIRECT mount has no selector to carry `facing:`, so the word
        // comes straight from the combinator.
        Geo::Sweep { law, .. } if !law.is_empty() => uncharted(LAW_NO_CHART),
        Geo::Sweep { profile, rail, up, .. } => {
            sweep_ribbon(profile.as_deref(), rail.as_deref(), *up, facing)
        }
        // A `Revolve` surface VALUE (an open meridian → a surface of revolution);
        // same direct-mount rule as `Sweep`. Loft charts a ruled band between two
        // open profiles and has no inner/outer side.
        Geo::Revolve { profile, angle, .. } => revolve_shell(profile.as_deref(), *angle, facing),
        Geo::Loft { a, b } => loft_ribbon(a.as_deref(), b.as_deref()),
        Geo::LoftN { sections, curves, ruled } => loft_through(sections, curves, *ruled),
        // `faces from <halfspace>` — the single PLANAR cut face charts analytically
        // (plane clipped to the host bbox). `cut` carries `(N_out, P, aabb)` (a
        // tuple → JSON array), or a string E-CAP reason, or null (a general cutter).
        Geo::Faces { cut, .. } => match cut {
            Value::String(s) => uncharted(s.clone()),
            Value::Array(a) => {
                let parsed = (|| {
                    let n_out = v3_of(a.first()?)?;
                    let p = v3_of(a.get(1)?)?;
                    let aabb = a.get(2)?.as_array()?;
                    let bmin = v3_of(aabb.first()?)?;
                    let bmax = v3_of(aabb.get(1)?)?;
                    Some((n_out, p, bmin, bmax))
                })();
                match parsed {
                    Some((n_out, p, bmin, bmax)) => planar_cut_chart(bmin, bmax, n_out, p),
                    None => uncharted("malformed `faces from` cut data"),
                }
            }
            _ => uncharted(
                "mounting on `faces from X` needs X to be a HALFSPACE (a plane) — its one \
                 planar cut face charts analytically. A general cutter (a cyl/box/…) makes \
                 non-planar or several faces with no single chart: cut with a `halfspace` \
                 to mount on the cut face, or mount on the cutter's own primitive face",
            ),
        },
        Geo::Op { op, .. } if op == "diff" => uncharted(
            "a holed / boolean face has no single chart — mount a world-space `ring`, or \
             a hole-free sub-range",
        ),
        // A `Group` of surfaces (`chart.py:999`): many charts, no single one — the
        // steer is to MAP the mount over the faces instead. Without this arm a group
        // fell through to the generic "not a charted surface", losing the steer.
        Geo::Group { .. } => uncharted(
            "a group of surfaces has many charts — map the mount over the faces instead",
        ),
        _ => uncharted("not a charted surface"),
    }
}

// ---------------------------------------------------------------------------
//  Curve identity — the coherence invariant between `pieces` and `pts`
// ---------------------------------------------------------------------------
#[cfg(test)]
mod piece_coherence {
    //! THE COHERENCE INVARIANT (phase D2). For every minting constructor, `pts`
    //! is EXACTLY the sampling of `pieces` at today's normative constants —
    //! bit-equal (`to_bits`), not approximately. This is what makes phase D3
    //! safe: when a consumer moves from `pts` to `pieces`, the equivalence is
    //! already machine-checked here. The twin of
    //! `aitna/bpy/test_eval.py::test_path_pieces`.
    //!
    //! THE SAMPLER LIVES HERE ON PURPOSE. A Path value MEANS its pieces; `pts`
    //! samples them. `sample_pieces` becomes the realizer's sampler in phase
    //! D5; until then it must not sit on any denotation path, so it is
    //! `#[cfg(test)]`.
    //!
    //! The convention: each piece samples INCLUSIVELY at t = i/n, and a
    //! following piece drops its first sample (the junction belongs to the
    //! piece that ends there). Line / QuadBez / Cubic PIN their endpoints — a
    //! piece ends ON the point it interpolates, not on the rounding of its own
    //! polynomial at t = 1.
    use super::{geo_path_pieces, geo_path_pts, prim_rim, prim_rim_pieces, V3};
    use crate::ast::StmtKind;
    use crate::eval::Env;
    use crate::geo::{Geo, Piece};
    use crate::mat4::Mat4;
    use serde_json::json;

    /// The polyline a piece list denotes at `steps` samples per piece —
    /// resolution is the SAMPLER's, never the piece's. It drives the SHIPPING
    /// per-piece sampler (`curve::sample_piece`, D4's canonical law), so the
    /// coherence invariant checks the normative code and not a test copy of it.
    /// Every `steps` a test passes must be the piece's CANONICAL count.
    fn sample_pieces(pieces: &[Piece], steps: &[usize]) -> Vec<V3> {
        let mut out: Vec<V3> = Vec::new();
        for (j, (pc, n)) in pieces.iter().zip(steps.iter()).enumerate() {
            assert_eq!(
                crate::curve::canonical_steps(pc),
                *n,
                "the canonical count of {pc:?} is not the constructor's own"
            );
            let s = crate::curve::sample_piece(pc, *n);
            out.extend(if j == 0 { &s[..] } else { &s[1..] }.iter().copied());
        }
        out
    }

    fn bits(pts: &[V3]) -> Vec<[u64; 3]> {
        pts.iter()
            .map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
            .collect()
    }

    /// Evaluate `let p: Path = <expr>` in an empty shape.
    fn path(expr: &str) -> Geo {
        let src = format!("t = shape {{\n  let p: Path = {expr}\n}}");
        let prog = crate::parse(&src).expect("parse");
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { body, .. } => Some(body),
                _ => None,
            })
            .expect("shape body");
        let value = body
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Let { value, .. } => Some(value),
                _ => None,
            })
            .expect("let");
        Env::from_body(body).eval(value).expect("eval").geo().unwrap()
    }

    fn parts(g: &Geo) -> (Vec<V3>, Vec<Piece>) {
        match g {
            Geo::Path { pts, pieces, .. } => (super::path_pts_to_v3(pts), pieces.clone()),
            other => panic!("not a Path: {other:?}"),
        }
    }

    fn coherent(name: &str, g: &Geo, steps: &[usize]) {
        let (pts, pieces) = parts(g);
        assert_eq!(pieces.len(), steps.len(), "{name}: piece count");
        let got = sample_pieces(&pieces, steps);
        assert_eq!(
            bits(&got),
            bits(&pts),
            "{name}: pts is NOT exactly the sampling of pieces"
        );
    }

    fn kinds(pieces: &[Piece]) -> Vec<&'static str> {
        pieces
            .iter()
            .map(|p| match p {
                Piece::Line { .. } => "Line",
                Piece::Arc { .. } => "Arc",
                Piece::QuadBez { .. } => "QuadBez",
                Piece::Cubic { .. } => "Cubic",
            })
            .collect()
    }

    /// The frame `(point, section x, section y)` of a tube along the EXACT closed
    /// `catmull` through `net`, at the fraction `u` of its length, with no use of the chart
    /// or the realizer: tangents from the derivative of the pieces, the smallest turn from
    /// step to step, and the turn that is left at the seam spread by arc length.
    fn exact_wall(net: &[V3], u: f64) -> [V3; 3] {
        use super::{add, cross, dot, mul, norm, sub};
        use crate::vecnorm::dist3;
        let (mut pts, mut tan) = (Vec::new(), Vec::new());
        for (c0, c1, c2, c3, _) in crate::pathmath::catmull_pieces(net) {
            for s in 0..400 {
                let t = f64::from(s) / 400.0;
                let at = |k: usize| c0[k] + t * (c1[k] + t * (c2[k] + t * c3[k]));
                let slope = |k: usize| c1[k] + t * (2.0 * c2[k] + t * 3.0 * c3[k]);
                pts.push([at(0), at(1), at(2)]);
                tan.push(norm([slope(0), slope(1), slope(2)]));
            }
        }
        let n = pts.len();
        let mut xs = vec![norm(cross([0.0, 0.0, 1.0], tan[0]))];
        for i in (1..n).chain([0]) {
            let x = xs[xs.len() - 1];
            xs.push(norm(sub(x, mul(tan[i], dot(x, tan[i])))));
        }
        let left = dot(cross(xs[n], xs[0]), tan[0]).atan2(dot(xs[n], xs[0]));
        let mut acc = vec![0.0];
        for i in 0..n {
            acc.push(acc[i] + dist3(pts[i], pts[(i + 1) % n]));
        }
        let far = |i: usize| (acc[i] / acc[n] - u).abs();
        let i = (0..n).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap();
        let a = left * acc[i] / acc[n];
        let x = add(mul(xs[i], a.cos()), mul(cross(tan[i], xs[i]), a.sin()));
        [pts[i], x, cross(tan[i], x)]
    }

    /// A mount on a closed sweep lies on the exact surface of the tube, before, at and after
    /// the seam (AF-177). The wall has 10 steps for each span, so the limits are the error of
    /// that sampling: the mount was up to 23 degrees off.
    #[test]
    fn a_mount_on_a_closed_tube_is_on_the_exact_wall() {
        use super::{dot, mul, sub, sweep_tube, Chart};
        let bar = path("quad(0.12, 0.12)");
        let wall = |rail: &str| sweep_tube(Some(&bar), &path(rail), None, "outward").unwrap().unwrap().chart();
        let check = |ch: &Chart, v: f64, [p, x, y]: [V3; 3], deg: f64, mm: f64| {
            for (u, n) in [(0.125, mul(y, -1.0)), (0.375, x), (0.625, y), (0.875, mul(x, -1.0))] {
                let f = ch.sample(u, v);
                let off = dot(f.1, n).clamp(-1.0, 1.0).acos().to_degrees();
                let high = 1000.0 * (dot(sub(f.0, p), n) - 0.06).abs();
                assert!(off < deg && high < mm, "u={u} v={v}: {off} degrees, {high} mm");
            }
        };
        // a ring in one plane: the exact wall is known in closed form
        let ring = wall("circle(1)");
        for u in [0.0, 1.0 / 48.0, 47.0 / 48.0, 0.5] {
            let (s, c) = (std::f64::consts::TAU * u).sin_cos();
            check(&ring, u, [[c, s, 0.0], [-c, -s, 0.0], [0.0, 0.0, 1.0]], 1e-3, 1e-3);
        }
        for tilt in [0.0, 1.0] {
            let net: Vec<V3> = [
                [0.6, 0.0, 0.1],
                [0.35, 0.5, -0.1],
                [-0.4, 0.42, 0.2],
                [-0.55, -0.1, 0.0],
                [0.05, -0.5, -0.15],
                [0.6, 0.0, 0.1],
            ]
            .map(|p| [p[0], p[1], p[2] * tilt])
            .to_vec();
            let text: Vec<String> =
                net.iter().map(|p| format!("({}, {}, {})", p[0], p[1], p[2])).collect();
            let ch = wall(&format!("catmull([{}])", text.join(", ")));
            for u in [0.99, 0.998, 0.0, 0.002, 0.01, 0.25, 0.5, 0.75] {
                let deg = if u == 0.0 { 0.5 } else { 4.0 };
                check(&ch, u, exact_wall(&net, u), deg, 1.5);
            }
        }
    }

    #[test]
    fn circle_is_one_full_arc() {
        let g = path("circle(0.6)");
        assert_eq!(kinds(&parts(&g).1), ["Arc"]);
        coherent("circle (seg=48)", &g, &[48]);
    }

    #[test]
    fn rect_is_four_lines() {
        let g = path("rect(1.2, 0.8)");
        assert_eq!(kinds(&parts(&g).1), ["Line"; 4]);
        coherent("rect (exact)", &g, &[1; 4]);
    }

    #[test]
    fn polyline_is_one_line_per_span() {
        let g = path("polyline([(0,0,0), (1,0,0), (1,2,0.5), (-1,2,0)])");
        assert_eq!(kinds(&parts(&g).1), ["Line"; 3]);
        coherent("polyline (exact)", &g, &[1; 3]);
    }

    #[test]
    fn catmull_is_one_cubic_per_span() {
        let g = path("catmull([(0,0,0), (1,0.5,0), (2,-0.5,0.25), (3,0,0)])");
        assert_eq!(kinds(&parts(&g).1), ["Cubic"; 3]);
        coherent("catmull (spp=10)", &g, &[10; 3]);
    }

    #[test]
    fn arc_is_one_arc() {
        let g = path("arc((0.1,-0.2,0.3), 0.5, 0.4, 2.7)");
        assert_eq!(kinds(&parts(&g).1), ["Arc"]);
        coherent("arc (ARC_STEPS)", &g, &[crate::pathmath::ARC_STEPS]);
    }

    #[test]
    fn elbow_bare_is_two_lines() {
        let g = path("elbow(from:(-2,0,0), via:(0,0,0), to:(2,1,0))");
        assert_eq!(kinds(&parts(&g).1), ["Line"; 2]);
        coherent("elbow bare (exact)", &g, &[1; 2]);
    }

    #[test]
    fn elbow_fillet_is_line_quadbez_line() {
        let g = path("elbow(from:(-2,0,0), via:(0,0,0), to:(0,2,0), fillet:0.5)");
        assert_eq!(kinds(&parts(&g).1), ["Line", "QuadBez", "Line"]);
        coherent("elbow fillet (steps=8)", &g, &[1, 8, 1]);
    }

    #[test]
    fn segment_is_one_line() {
        let g = path("segment((0,0,0), (1,2,3))");
        assert_eq!(kinds(&parts(&g).1), ["Line"]);
        coherent("segment (exact)", &g, &[1]);
    }

    #[test]
    fn prim_rims_are_exactly_their_pieces() {
        let cases: [(&str, &str, serde_json::Value, Vec<usize>); 4] = [
            ("disc rim (seg=48)", "disc", json!({ "r": 0.4 }), vec![48]),
            (
                "quad rim (exact)",
                "quad",
                json!({ "w": 1.2, "h": 0.8 }),
                vec![1; 4],
            ),
            (
                "ngon rim (exact)",
                "ngon",
                json!({ "r": 0.5, "sides": 7 }),
                vec![1; 7],
            ),
            (
                "sector rim (ARC_STEPS)",
                "sector",
                json!({ "r": 1.0, "a0": 0.0, "a1": std::f64::consts::FRAC_PI_2 }),
                vec![crate::pathmath::ARC_STEPS, 1, 1],
            ),
        ];
        for (name, kind, params, steps) in cases {
            let pieces = prim_rim_pieces(kind, &params).expect("pieces");
            let rim = prim_rim(kind, &params).expect("rim");
            assert_eq!(pieces.len(), steps.len(), "{name}: piece count");
            assert_eq!(
                bits(&sample_pieces(&pieces, &steps)),
                bits(&rim),
                "{name}: the rim is NOT exactly the sampling of pieces"
            );
        }
        assert_eq!(
            kinds(&prim_rim_pieces("sector", &json!({"r": 1.0, "a0": 0.0, "a1": 1.0})).unwrap()),
            ["Arc", "Line", "Line"]
        );
    }

    #[test]
    fn an_xf_carries_its_matrix_and_leaves_the_pieces_local() {
        let moved = Geo::Xf {
            mat: Box::new(Geo::Mat4 {
                m: Mat4::translate([5.0, 0.0, 0.0]).m.to_vec(), x: None,
            }),
            child: Some(Box::new(path("circle(0.6)"))),
            place: false,
        };
        let (pieces, mat) = geo_path_pieces(&moved).expect("pieces");
        match &pieces[0] {
            Piece::Arc { center, .. } => assert_eq!(*center, [0.0, 0.0, 0.0]),
            other => panic!("expected an Arc, got {other:?}"),
        }
        assert_eq!(mat.xform_point([0.0, 0.0, 0.0]), [5.0, 0.0, 0.0]);
        // …and the carried matrix reproduces the world spine the sampler is not
        // allowed to bake (the D3 consumer's job, once the composition rule lands).
        let world: Vec<V3> = sample_pieces(&pieces, &[48])
            .into_iter()
            .map(|p| mat.xform_point(p))
            .collect();
        assert_eq!(bits(&world), bits(&geo_path_pts(&moved).unwrap()));
    }

    #[test]
    fn pieces_never_reach_the_wire() {
        let v = serde_json::to_value(path("circle(0.6)")).unwrap();
        assert!(v.get("pieces").is_none(), "pieces leaked onto the wire: {v}");
    }
}

#[cfg(test)]
mod planar_on_lathe_and_loft_tests {
    //! `planar on <solid>` charts a bounding-box face, so it needs a measurable
    //! host. A revolve and a loft are measurable in the reference
    //! (`evaluator.py:1676`, `:1687`). Before the fix, `geom::geo_aabb` returned
    //! `None` for both, and an `attach … to:(planar(…) on <revolve>) @ (u,v)`
    //! dropped its seat with an `E-CAP` skip row (r49 `rusted_oil_drum`).
    use super::planar_on_solid;
    use crate::geo::Geo;
    use serde_json::json;

    fn polyline(pts: serde_json::Value) -> Geo {
        Geo::Path { pts, pieces: Vec::new(), seg: None }
    }

    fn disc(r: f64) -> Geo {
        Geo::Prim { kind: "disc".into(), params: json!({ "r": r }), x: None }
    }

    #[test]
    fn planar_top_of_a_closed_lathe_profile_is_charted() {
        // A closed meridian in the XZ plane (x = radius, z = height).
        let profile = polyline(json!([
            [0.0, 0.0, 0.0], [0.3, 0.0, 0.0], [0.3, 0.0, 0.9],
            [0.0, 0.0, 0.9], [0.0, 0.0, 0.0]
        ]));
        let body = Geo::Revolve {
            profile: Some(Box::new(profile)),
            angle: std::f64::consts::TAU,
            axis: "z".into(), x: None,
        };
        let ch = planar_on_solid(&body, [0.0, 0.0, 1.0]);
        assert!(ch.charted, "revolve host is uncharted: {}", ch.reason);
        assert_eq!((ch.e_u, ch.e_v), (0.6, 0.6));
        let (o, n, _, _) = ch.sample(0.5, 0.5);
        assert_eq!(o, [0.0, 0.0, 0.9]);
        assert_eq!(n, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn planar_top_of_a_loft_is_charted() {
        let top = Geo::Xf {
            mat: serde_json::from_value(json!({
                "$": "Mat4",
                "m": [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
                      0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0]
            }))
            .expect("mat"),
            child: Some(Box::new(disc(0.2))),
            place: false,
        };
        let loft = Geo::Loft { a: Some(Box::new(disc(0.5))), b: Some(Box::new(top)) };
        let ch = planar_on_solid(&loft, [0.0, 0.0, 1.0]);
        assert!(ch.charted, "loft host is uncharted: {}", ch.reason);
        assert_eq!((ch.e_u, ch.e_v), (1.0, 1.0));
        assert_eq!(ch.sample(0.5, 0.5).0, [0.0, 0.0, 1.0]);
    }

    /// The laws of [`Sticker`]: the way back, lengths along a line from the anchor, no change of
    /// size at all on a cone, and a frame that is not mirrored.
    #[test]
    fn a_sticker_keeps_lengths_and_finds_its_way_back() {
        use super::*;
        use crate::seat::SeatHost;
        let cone = |r0: f64, dr: f64, h: f64| {
            let f: SampleFn = std::rc::Rc::new(move |u, v| {
                let (cs, sn) = ((TAU * u).cos(), (TAU * u).sin());
                let r = r0 + dr * v;
                let n = norm([h * cs, h * sn, -dr]);
                ([r * cs, r * sn, v * h], n, [-sn, cs, 0.0], norm([dr * cs, dr * sn, h]))
            });
            let mut c = Chart::new(f, 1.0, 1.0);
            c.seat = Some(SeatHost::Cone { r0, dr, h, sigma: 1.0 });
            c
        };
        let ball: SampleFn = std::rc::Rc::new(|u, v| {
            let (a, b) = (TAU * u, std::f64::consts::PI * v);
            let n = [b.sin() * a.cos(), b.sin() * a.sin(), b.cos()];
            (mul(n, 0.4), n, [-a.sin(), a.cos(), 0.0], [0.0; 3])
        });
        let mut ball = Chart::new(ball, 1.0, 1.0);
        ball.seat = Some(SeatHost::Sphere { r: 0.4, sigma: 1.0 });
        for (ch, flat) in [(cone(0.4, -0.3, 0.8), true), (cone(0.1, 0.4, 0.3), true), (ball, false)] {
            let st = Sticker::new(&ch, 0.2, 0.4).unwrap();
            let (o, n, ..) = ch.sample(0.2, 0.4);
            assert!(length(sub(st.sample(0.0, 0.0).0, o)) < 1e-15);
            for i in 0..40 {
                let (a, d) = (f64::from(i) * 0.7, st.reach * 0.02 * f64::from(i));
                let (x, y) = (d * a.cos(), d * a.sin());
                let (p, m, tu, tv) = st.sample(x, y);
                let (bx, by) = st.locate(p);
                assert!((bx - x).abs() + (by - y).abs() < 1e-12, "{x} {y} -> {bx} {by}");
                assert!(dot(cross(tu, tv), m) > 0.999_999);
                let e = 1e-6;
                let speed = |i: f64, j: f64| {
                    let q = sub(st.sample(x + e * i, y + e * j).0, st.sample(x - e * i, y - e * j).0);
                    length(q) / (2.0 * e)
                };
                assert!((speed(a.cos(), a.sin()) - 1.0).abs() < 1e-8);
                let across = speed(-a.sin(), a.cos());
                assert!(if flat { (across - 1.0).abs() < 1e-8 } else { across <= 1.0 + 1e-8 });
            }
            assert!(dot(n, st.sample(0.0, 0.0).1) > 0.999_999);
        }
        let far = Sticker::new(&cone(0.4, -0.3, 0.8), 0.2, 0.4).unwrap();
        assert!(far.holds(0.0, 0.1) && !far.holds(0.0, -0.5));
    }

    /// A letter on a bent tube reads the same after the body is turned or mirrored: `+y` of the
    /// mark is `n̂ × x̂` on the body too. `t̂_v` of a moved chart cannot say how `v` runs.
    #[test]
    fn a_sticker_on_a_tube_is_never_mirrored() {
        use super::*;
        use crate::tube::Bends;
        let (big, r) = (0.6, 0.15);
        let turn = |k: usize| TAU * k as f64 / 192.0;
        // the chart is right-handed for `way` = −1 alone
        for way in [1.0, -1.0] {
            let frames: Vec<_> = (0..=192)
                .map(turn)
                .map(|a| ([big * a.cos(), big * a.sin(), 0.0], [a.cos(), a.sin(), 0.0], [0.0, 0.0, way]))
                .collect();
            let sec: Vec<[f64; 2]> = (0..192).map(turn).map(|a| [r * a.cos(), r * a.sin()]).collect();
            let (seg, per) = (vec![turn(1) * big; 192], vec![turn(1) * r; 192]);
            let e = (TAU * big, TAU * r);
            let ring: SampleFn = std::rc::Rc::new(move |u, v| {
                let (a, b) = (TAU * v, TAU * u);
                let (out, up) = (b.cos(), way * b.sin());
                let n = [out * a.cos(), out * a.sin(), up];
                let tu = [-b.sin() * a.cos(), -b.sin() * a.sin(), way * b.cos()];
                (add([big * a.cos(), big * a.sin(), 0.0], mul(n, r)), n, tu, [-a.sin(), a.cos(), 0.0])
            });
            for pose in [Mat4::ident(), crate::eval::align_z([0.6, 0.64, 0.48]), Mat4::scale([-1.0, 1.0, 1.0])] {
                let mut ch = Chart::new(ring.clone(), e.1, e.0);
                ch.bends = Some(Bends::new(&frames, &seg, &sec, &per, e, e, true).into());
                let st = Sticker::new(&ch.transformed(pose), 0.2, 0.3).unwrap();
                let (at, d) = (|x, y| st.sample(x, y).0, 1e-3);
                let (_, n, x, y) = st.sample(0.0, 0.0);
                assert!(dot(norm(sub(at(d, 0.0), at(-d, 0.0))), x) > 0.999);
                assert!(dot(norm(sub(at(0.0, d), at(0.0, -d))), y) > 0.999, "way {way}");
                assert!(dot(cross(x, y), n) > 0.999);
            }
        }
    }
}
