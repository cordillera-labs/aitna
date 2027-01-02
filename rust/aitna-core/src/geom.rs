//! Analytic geometry measurers — the build-time AABB kernel the chart layer runs
//! off the symbolic Geo IR. A faithful port of `evaluator.py`'s `_prim_aabb`
//! (`:1311`) and `_geo_aabb` (`:1345`) plus their `_pts_aabb` / `_aabb_union` /
//! `_aabb_intersect` / `_aabb_xform` helpers. Pure (no evaluator state), so the
//! chart kernel and the placement classifier share one measurer.
//!
//! Every variant the reference's `_geo_aabb` measures is matched. Any other kind
//! returns `None`, exactly as an unmeasurable host does in the reference. A
//! variant that is missing here is NOT a refusal: the chart layer reads `None` as
//! "uncharted" and the mount drops with an `E-CAP` skip row (RESEARCH.md, the
//! `geo_aabb` coverage entry).

use serde_json::Value;

use crate::geo::{line_pieces, Geo, Piece};
use crate::exactnum::Exact;
use crate::mat4::{DirLaw, Mat4, Vec3};

/// An axis-aligned box: `(min, max)`.
pub type Aabb = ([f64; 3], [f64; 3]);

/// A `params` scalar with a default (`q.get(key, default)`).
pub(crate) fn geom_param(params: &Value, key: &str, default: f64) -> f64 {
    params.get(key).and_then(Value::as_f64).unwrap_or(default)
}

/// A `params` 3-vector (`q[key]`) as `[f64; 3]`, `None` if absent/short.
fn pv3(params: &Value, key: &str) -> Option<[f64; 3]> {
    let a = params.get(key)?.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

/// AABB of a list of JSON points (`_pts_aabb`, `evaluator.py:1293`). A point may
/// be 2-D (z defaults to 0).
fn pts_aabb(pts: &Value) -> Option<Aabb> {
    let arr = pts.as_array()?;
    if arr.is_empty() {
        return None;
    }
    let comp = |p: &Value, i: usize| -> f64 {
        p.as_array()
            .and_then(|a| a.get(i))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    };
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in arr {
        for i in 0..3 {
            let c = comp(p, i);
            if c < lo[i] {
                lo[i] = c;
            }
            if c > hi[i] {
                hi[i] = c;
            }
        }
    }
    Some((lo, hi))
}

/// `_aabb_union` (`evaluator.py:1298`): the bounds enclosing both (either `None`
/// passes the other through).
pub fn aabb_union(a: Option<Aabb>, b: Option<Aabb>) -> Option<Aabb> {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(a), Some(b)) => Some((
            [
                a.0[0].min(b.0[0]),
                a.0[1].min(b.0[1]),
                a.0[2].min(b.0[2]),
            ],
            [
                a.1[0].max(b.1[0]),
                a.1[1].max(b.1[1]),
                a.1[2].max(b.1[2]),
            ],
        )),
    }
}

/// `_aabb_intersect` (`evaluator.py:1336`): the interval intersection (`None` when
/// disjoint or either operand absent-with-a-present-partner behaves as `a or b`).
pub fn aabb_intersect(a: Option<Aabb>, b: Option<Aabb>) -> Option<Aabb> {
    match (a, b) {
        (None, b) => b,
        (a, None) => a,
        (Some(a), Some(b)) => {
            let lo = [
                a.0[0].max(b.0[0]),
                a.0[1].max(b.0[1]),
                a.0[2].max(b.0[2]),
            ];
            let hi = [
                a.1[0].min(b.1[0]),
                a.1[1].min(b.1[1]),
                a.1[2].min(b.1[2]),
            ];
            if (0..3).any(|i| lo[i] > hi[i]) {
                None
            } else {
                Some((lo, hi))
            }
        }
    }
}

/// `_aabb_xform` (`evaluator.py:1305`): transform the 8 corners of `bb` through
/// `mat` and re-bound.
fn aabb_xform(mat: &Mat4, bb: Option<Aabb>) -> Option<Aabb> {
    let (lo, hi) = bb?;
    let mut corners = Vec::with_capacity(8);
    for &x in &[lo[0], hi[0]] {
        for &y in &[lo[1], hi[1]] {
            for &z in &[lo[2], hi[2]] {
                corners.push(Value::from(
                    mat.xform_point([x, y, z]).to_vec(),
                ));
            }
        }
    }
    pts_aabb(&Value::Array(corners))
}

/// A `Geo::Mat4` node → a `Mat4` (identity if malformed).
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

/// `_prim_aabb` (`evaluator.py:1311`): the analytic bounds of a primitive, `None`
/// if it has no measurable box.
pub fn prim_aabb(kind: &str, params: &Value) -> Option<Aabb> {
    match kind {
        "box" => Some((pv3(params, "min")?, pv3(params, "max")?)),
        "cyl" | "prism" => {
            let r = geom_param(params, "r", 0.5);
            let h = geom_param(params, "h", 1.0);
            Some(([-r, -r, -h / 2.0], [r, r, h / 2.0]))
        }
        "cone" => {
            let r = geom_param(params, "r0", 0.5).max(geom_param(params, "r1", 0.0));
            let h = geom_param(params, "h", 1.0);
            Some(([-r, -r, -h / 2.0], [r, r, h / 2.0]))
        }
        "sphere" => {
            let r = geom_param(params, "r", 0.5);
            Some(([-r, -r, -r], [r, r, r]))
        }
        "disc" | "ngon" => {
            let r = geom_param(params, "r", 0.5);
            Some(([-r, -r, 0.0], [r, r, 0.0]))
        }
        "annulus" => {
            let r = geom_param(params, "outer", 0.5);
            Some(([-r, -r, 0.0], [r, r, 0.0]))
        }
        "sector" => {
            let r = geom_param(params, "r", 0.5);
            Some(([-r, -r, 0.0], [r, r, 0.0]))
        }
        "quad" => {
            let w = geom_param(params, "w", 1.0);
            let h = geom_param(params, "h", 1.0);
            Some(([-w / 2.0, -h / 2.0, 0.0], [w / 2.0, h / 2.0, 0.0]))
        }
        "polygon" => {
            let pts = params.get("pts")?;
            if pts.as_array().map(|a| a.is_empty()).unwrap_or(true) {
                return None;
            }
            pts_aabb(pts)
        }
        _ => None,
    }
}

/// `_geo_aabb`: bounds of a shape that can be too wide (`None` if the shape has no measure). Each
/// place that reads a box calls `extent::place_box`, which takes the proven box where there is one.
///
/// A turned part gives its own extent and not the extent of its turned box (AF-463).
pub fn geo_aabb(geo: &Geo) -> Option<Aabb> {
    match geo {
        Geo::Prim { kind, params, .. } => prim_aabb(kind, params),
        Geo::Xf { mat, child: Some(c), .. } if turned(&as_mat4(mat)) => {
            let m = as_mat4(mat);
            let mut bb = ([0.0; 3], [0.0; 3]);
            for k in 0..3 {
                let row = [m.m[4 * k], m.m[4 * k + 1], m.m[4 * k + 2]];
                bb.0[k] = m.m[4 * k + 3] - reach(c, row.map(|x| -x))?;
                bb.1[k] = m.m[4 * k + 3] + reach(c, row)?;
            }
            Some(bb)
        }
        Geo::Xf { mat, child, .. } => {
            let child_bb = child.as_ref().and_then(|c| geo_aabb(c));
            aabb_xform(&as_mat4(mat), child_bb)
        }
        Geo::Bevel { .. } if crate::loft::is_rounded(geo) => crate::loft::region_bounds(geo),
        Geo::Bevel { child, .. } => child.as_ref().and_then(|c| geo_aabb(c)),
        // A `Group`/`Weld` is bounded by its bundle — ONE union arm in the
        // reference (`evaluator.py:1358`: `isinstance(geo, (G.Group, G.Weld))`).
        // The `Group` half matters as soon as a part's VALUE is a group (a raw
        // stamp, a `mirror` body, an `|> panel` result): without it a `planar on
        // <that part>` finish/mount finds no measurable extent and silently
        // degrades to the world-normal family match.
        // the bounds of a convex hull are the bounds of its points
        Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => {
            let mut bb = None;
            for it in items {
                bb = aabb_union(bb, geo_aabb(it));
            }
            bb
        }
        // A smooth-min is bounded by BOTH operands (`evaluator.py:1369`) — the blend
        // can bulge outside either one, so it is a union, not an intersection.
        Geo::Smin { a, b, .. } => {
            let ba = a.as_ref().and_then(|g| geo_aabb(g));
            let bb = b.as_ref().and_then(|g| geo_aabb(g));
            aabb_union(ba, bb)
        }
        Geo::Op { op, a, b } => {
            let ba = a.as_ref().and_then(|g| geo_aabb(g));
            match op.as_str() {
                "diff" => ba,
                "intersect" => {
                    let bb = b.as_ref().and_then(|g| geo_aabb(g));
                    aabb_intersect(ba, bb)
                }
                _ => {
                    let bb = b.as_ref().and_then(|g| geo_aabb(g));
                    aabb_union(ba, bb)
                }
            }
        }
        Geo::Extrude { profile, height, .. } => {
            let (lo, hi) = profile.as_ref().and_then(|p| geo_aabb(p))?;
            Some((
                [lo[0], lo[1], 0.0f64.min(*height)],
                [hi[0], hi[1], 0.0f64.max(*height)],
            ))
        }
        // A loft is skinned BETWEEN its two profiles, so the union of the two
        // profile boxes bounds it (`evaluator.py:1676`).
        Geo::Loft { a, b } => {
            let ba = a.as_ref().and_then(|g| geo_aabb(g));
            let bb = b.as_ref().and_then(|g| geo_aabb(g));
            aabb_union(ba, bb)
        }
        // NOT the union of the sections: a smooth surface can bulge past them.
        Geo::LoftN { curves, ruled, .. } => Some(crate::loft::bounds(curves, *ruled)),
        // A solid of revolution about Z (the SCREW axis, `evaluator.py:1688`): the
        // radial extent `r` is the largest |x| or |y| of the profile box, and the Z
        // range is the profile's Z range. The reference reads neither `angle` nor
        // `axis` here, so a partial revolve gets the full-turn box too.
        Geo::Revolve { profile, .. } => {
            let (lo, hi) = profile.as_ref().and_then(|p| geo_aabb(p))?;
            let r = lo[0].abs().max(hi[0].abs()).max(lo[1].abs()).max(hi[1].abs());
            Some(([-r, -r, lo[2]], [r, r, hi[2]]))
        }
        Geo::Sweep { rail, .. } => match rail.as_deref() {
            Some(Geo::Path { pts, .. }) => pts_aabb(pts),
            _ => None,
        },
        Geo::Bend { child, at, .. } => {
            let (lo, hi) = child.as_ref().and_then(|g| geo_aabb(g))?;
            crate::bend::Rail::of(geo).ok().map(|r| r.bounds(lo, hi, *at))
        }
        Geo::Path { pts, .. } => pts_aabb(pts),
        Geo::Fill { child: Some(rim) } => geo_aabb(rim),
        _ => None,
    }
}

/// Does `m` turn a box so that its sides leave the axes?
fn turned(m: &Mat4) -> bool {
    (0..3).any(|k| {
        let row = [m.m[4 * k], m.m[4 * k + 1], m.m[4 * k + 2]].map(f64::abs);
        let most = row[0].max(row[1]).max(row[2]);
        row.iter().filter(|x| **x > 1e-9 * most).count() > 1
    })
}

/// How far `geo` goes along `d`: the largest `d · p` of its points `p` (`_reach`). The answer is
/// exact for a box, a round primitive, a polygon, and for the moves, unions, hulls, extrudes and
/// lofts of these. A boolean that removes the farthest point, and each other node, gives an upper
/// limit.
fn reach(geo: &Geo, d: Vec3) -> Option<f64> {
    let of = |g: &Option<Box<Geo>>, d: Vec3| g.as_deref().and_then(|g| reach(g, d));
    let most = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let dot = |p: Vec3| d[0] * p[0] + d[1] * p[1] + d[2] * p[2];
    let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let point = |p: &Value| [0, 1, 2].map(|k| p.get(k).and_then(Value::as_f64).unwrap_or(0.0));
    match geo {
        Geo::Prim { kind, params, .. } => match kind.as_str() {
            "cyl" => Some(flat * geom_param(params, "r", 0.5) + d[2].abs() * geom_param(params, "h", 1.0) / 2.0),
            "cone" => {
                let up = d[2] * geom_param(params, "h", 1.0) / 2.0;
                Some((flat * geom_param(params, "r0", 0.5) - up).max(flat * geom_param(params, "r1", 0.0) + up))
            }
            "sphere" => Some(dot(d).sqrt() * geom_param(params, "r", 0.5)),
            "disc" => Some(flat * geom_param(params, "r", 0.5)),
            "annulus" => Some(flat * geom_param(params, "outer", 0.5)),
            "polygon" => {
                let pts = params.get("pts")?.as_array()?;
                pts.iter().fold(None, |far, p| most(far, Some(dot(point(p)))))
            }
            _ => prim_aabb(kind, params).map(|bb| box_reach(bb, d)),
        },
        Geo::Xf { mat, child, .. } => {
            let m = as_mat4(mat);
            let own = [0, 1, 2].map(|c| d[0] * m.m[c] + d[1] * m.m[4 + c] + d[2] * m.m[8 + c]);
            Some(of(child, own)? + dot([m.m[3], m.m[7], m.m[11]]))
        }
        Geo::Bevel { child, .. } if !crate::loft::is_rounded(geo) => of(child, d),
        Geo::Fill { child } => of(child, d),
        Geo::Path { pts, .. } => pts.as_array()?.iter().fold(None, |far, p| most(far, Some(dot(point(p))))),
        Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => {
            items.iter().fold(None, |far, g| most(far, reach(g, d)))
        }
        Geo::Smin { a, b, .. } | Geo::Loft { a, b } => most(of(a, d), of(b, d)),
        Geo::Op { op, a, b } => match op.as_str() {
            "diff" => of(a, d),
            "intersect" => match (of(a, d), of(b, d)) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
            _ => most(of(a, d), of(b, d)),
        },
        Geo::Extrude { profile, height, .. } => {
            Some(of(profile, [d[0], d[1], 0.0])? + (d[2] * height).max(0.0))
        }
        // a meridian in the plane y = 0, on one side of the axis or on both
        Geo::Revolve { profile: Some(p), axis, .. } if axis == "z" && in_xz(p) => {
            most(reach(p, [flat, 0.0, d[2]]), reach(p, [-flat, 0.0, d[2]]))
        }
        _ => geo_aabb(geo).map(|bb| box_reach(bb, d)),
    }
}

fn in_xz(profile: &Geo) -> bool {
    geo_aabb(profile).is_some_and(|(lo, hi)| lo[1].abs().max(hi[1].abs()) <= 1e-12)
}

fn box_reach((lo, hi): Aabb, d: Vec3) -> f64 {
    let far = |k: usize| if d[k] > 0.0 { d[k] * hi[k] } else { d[k] * lo[k] };
    far(0) + far(1) + far(2)
}

/// Path pts `Value` (a JSON array of `[x,y,z]`) → world-space vec3 list.
pub(crate) fn path_pts_to_v3(pts: &Value) -> Vec<Vec3> {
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
fn polygon_ring(sides: usize, r: f64) -> Vec<Vec3> {
    let c = crate::pathmath::polygon_corners(sides, r);
    c.iter().chain(&c[..1]).map(|p| [p[0], p[1], 0.0]).collect()
}

/// `_prim_rim` (`evaluator.py:1594`): the closed boundary loop of a planar Prim
/// (the curve a `disc`/`quad`/`ngon`/`sector` denotes), in local coords. `None`
/// for a Prim with no planar rim. `2 * math.pi * i / seg` in the reference's
/// exact order.
pub(crate) fn prim_rim(kind: &str, params: &Value) -> Option<Vec<Vec3>> {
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
            let mut pts: Vec<Vec3> = (0..=steps)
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
/// `prim_rim` is `None`. Same rim convention: a disc/ngon starts at angle 0, a
/// sector at `a0` and closes through the centre.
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

/// Radial prims whose generating axis is local +Z (`vocab.AXIS_PRIM_KINDS`).
const AXIS_PRIM_KINDS: &[&str] = &["cyl", "cone", "prism", "disc", "annulus", "sector", "ngon"];

/// `_geo_axis` (`evaluator.py:1461`): the `(origin, direction)` of a geo's
/// generating axis (local +Z of a cyl/cone/prism/disc/…), pushed through the
/// transform stack. `None` when the value has no such axis.
pub fn geo_axis(geo: &Geo) -> Option<(Vec3, Vec3)> {
    match geo {
        Geo::Prim { kind, .. } => {
            if AXIS_PRIM_KINDS.contains(&kind.as_str()) {
                Some(([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]))
            } else {
                None
            }
        }
        Geo::Xf { mat, child, .. } => {
            let (o0, d0) = geo_axis(child.as_deref()?)?;
            let m = as_mat4(mat);
            let o = m.xform_point(o0);
            let z = m.xform_point([0.0, 0.0, 0.0]);
            let t = m.xform_point(d0);
            Some((o, [t[0] - z[0], t[1] - z[1], t[2] - z[2]]))
        }
        Geo::Bevel { child, .. } => child.as_deref().and_then(geo_axis),
        Geo::Revolve { axis, .. } => {
            let d = match axis.as_str() {
                "x" => [1.0, 0.0, 0.0],
                "y" => [0.0, 1.0, 0.0],
                _ => [0.0, 0.0, 1.0],
            };
            Some(([0.0, 0.0, 0.0], d))
        }
        Geo::Group { items, .. } => items.iter().find_map(geo_axis),
        Geo::Op { a, b, .. } => a
            .as_deref()
            .and_then(geo_axis)
            .or_else(|| b.as_deref().and_then(geo_axis)),
        _ => None,
    }
}

/// The direction of the axis of the first round wall of `geo`, for a selector of a wall that
/// states no `axis:` (`evaluator.py::_wall_axis`). It goes through a `shell`, a `bevel` and a
/// boolean too. `None` when no operand is round.
pub fn wall_axis(geo: &Geo) -> Option<Vec3> {
    let of = |c: &Option<Box<Geo>>| c.as_deref().and_then(wall_axis);
    match geo {
        Geo::Prim { kind, .. } => {
            let round = kind == "sphere" || AXIS_PRIM_KINDS.contains(&kind.as_str());
            round.then_some([0.0, 0.0, 1.0])
        }
        Geo::Revolve { .. } => geo_axis(geo).map(|a| a.1),
        Geo::Extrude { profile, .. } => of(profile),
        Geo::Xf { mat, child, .. } => Some(as_mat4(mat).xform_dir(of(child)?, DirLaw::Vector)),
        Geo::Bevel { child, .. } | Geo::Shell { child, .. } => of(child),
        Geo::Group { items, .. } | Geo::Weld { items, .. } => items.iter().find_map(wall_axis),
        Geo::Op { a, b, .. } => of(a).or_else(|| of(b)),
        _ => None,
    }
}

// ---- the EXACT bounds (ruling Q15): the twin of `Env._geo_aabb_x` -----------

/// Exact axis-aligned bounds.
pub type XAabb = ([Exact; 3], [Exact; 3]);

fn xmin(a: &Exact, b: &Exact) -> Option<Exact> {
    // Python `min(a, b)`: `b` only when `b < a`
    Some(if b.cmp_exact(a)? < 0 { b.clone() } else { a.clone() })
}

fn xmax(a: &Exact, b: &Exact) -> Option<Exact> {
    Some(if b.cmp_exact(a)? > 0 { b.clone() } else { a.clone() })
}

fn xunion(a: &XAabb, b: &XAabb) -> Option<XAabb> {
    let lo = [xmin(&a.0[0], &b.0[0])?, xmin(&a.0[1], &b.0[1])?, xmin(&a.0[2], &b.0[2])?];
    let hi = [xmax(&a.1[0], &b.1[0])?, xmax(&a.1[1], &b.1[1])?, xmax(&a.1[2], &b.1[2])?];
    Some((lo, hi))
}

fn xpts(pts: &[[Exact; 3]]) -> Option<XAabb> {
    let mut lo = pts.first()?.clone();
    let mut hi = lo.clone();
    for p in &pts[1..] {
        for i in 0..3 {
            lo[i] = xmin(&lo[i], &p[i])?;
            hi[i] = xmax(&hi[i], &p[i])?;
        }
    }
    Some((lo, hi))
}

/// `Env._prim_aabb_x`: a prim's bounds from its exact params.
fn prim_aabb_x(kind: &str, params: &Value, x: &Option<Value>) -> Option<XAabb> {
    let g = |name: &str, num: i64, den: i64| -> Option<Exact> {
        if let Some(w) = x.as_ref().and_then(|x| x.get(name)) {
            return Exact::from_wire(w).ok();
        }
        if params.get(name).is_some() {
            return None;
        }
        Some(Exact::rat(num_rational::BigRational::new(num.into(), den.into())))
    };
    let z = Exact::zero;
    let two = Exact::int(2);
    let half = |v: &Exact| v.div(&two).ok();
    match kind {
        "box" => {
            let rd = |k: &str| -> Option<[Exact; 3]> {
                let a = x.as_ref()?.get(k)?.as_array()?;
                Some([Exact::from_wire(&a[0]).ok()?, Exact::from_wire(&a[1]).ok()?, Exact::from_wire(&a[2]).ok()?])
            };
            Some((rd("min")?, rd("max")?))
        }
        "quad" => {
            let (w, h) = (g("w", 1, 1)?, g("h", 1, 1)?);
            let (hw, hh) = (half(&w)?, half(&h)?);
            Some(([hw.neg(), hh.neg(), z()], [hw, hh, z()]))
        }
        "cyl" | "prism" | "cone" | "sphere" | "disc" | "ngon" | "annulus" | "sector" => {
            let r = match kind {
                "cone" => xmax(&g("r0", 1, 2)?, &g("r1", 0, 1)?)?,
                "annulus" => g("outer", 1, 2)?,
                _ => g("r", 1, 2)?,
            };
            match kind {
                "cyl" | "prism" | "cone" => {
                    let hh = half(&g("h", 1, 1)?)?;
                    Some(([r.neg(), r.neg(), hh.neg()], [r.clone(), r, hh]))
                }
                "sphere" => Some(([r.neg(), r.neg(), r.neg()], [r.clone(), r.clone(), r])),
                _ => Some(([r.neg(), r.neg(), z()], [r.clone(), r, z()])),
            }
        }
        _ => None,
    }
}

/// `Env._geo_aabb_x`: the EXACT bounds of a closed subset of geo nodes, or
/// `None` (the caller then takes [`geo_aabb`]).
pub fn geo_aabb_x(geo: &Geo) -> Option<XAabb> {
    match geo {
        Geo::Prim { kind, params, x } => prim_aabb_x(kind, params, x),
        Geo::Xf { mat, child, .. } => {
            let (lo, hi) = geo_aabb_x(child.as_ref()?)?;
            let Geo::Mat4 { m, x } = mat.as_ref() else { return None };
            let mut arr = [0.0f64; 16];
            arr.copy_from_slice(&m[..16]);
            let mat4 = Mat4 { m: arr, x: x.clone() };
            mat4.x.as_ref()?;
            let mut pts = Vec::with_capacity(8);
            for a in [&lo[0], &hi[0]] {
                for b in [&lo[1], &hi[1]] {
                    for c in [&lo[2], &hi[2]] {
                        pts.push(mat4.xform_point_x(&[a.clone(), b.clone(), c.clone()])?);
                    }
                }
            }
            xpts(&pts)
        }
        Geo::Bevel { child, .. } => {
            let child = child.as_deref()?;
            let bb = geo_aabb_x(child)?;
            if crate::loft::is_rounded(geo) {
                // exact when each side of the box keeps a part of a straight edge
                let (a, b) = (crate::loft::region_bounds(geo)?, geo_aabb(child)?);
                let size = (0..3).fold(0.0f64, |m, k| m.max(b.1[k] - b.0[k]));
                let off = |p: Vec3, q: Vec3| (0..3).any(|k| (p[k] - q[k]).abs() > 1e-12 * size);
                if off(a.0, b.0) || off(a.1, b.1) {
                    return None;
                }
            }
            Some(bb)
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => {
            let mut out = geo_aabb_x(items.first()?)?;
            for it in &items[1..] {
                out = xunion(&out, &geo_aabb_x(it)?)?;
            }
            Some(out)
        }
        Geo::Op { op, a, b } => {
            let ba = geo_aabb_x(a.as_ref()?);
            if op == "diff" {
                return ba;
            }
            let (ba, bb) = (ba?, geo_aabb_x(b.as_ref()?)?);
            if op == "intersect" {
                let lo = [xmax(&ba.0[0], &bb.0[0])?, xmax(&ba.0[1], &bb.0[1])?, xmax(&ba.0[2], &bb.0[2])?];
                let hi = [xmin(&ba.1[0], &bb.1[0])?, xmin(&ba.1[1], &bb.1[1])?, xmin(&ba.1[2], &bb.1[2])?];
                if (0..3).any(|i| lo[i].cmp_exact(&hi[i]).is_some_and(|s| s > 0)) {
                    return None;
                }
                return Some((lo, hi));
            }
            xunion(&ba, &bb)
        }
        Geo::Smin { a, b, .. } | Geo::Loft { a, b } => {
            xunion(&geo_aabb_x(a.as_ref()?)?, &geo_aabb_x(b.as_ref()?)?)
        }
        Geo::Extrude { profile, x, .. } => {
            let (lo, hi) = geo_aabb_x(profile.as_ref()?)?;
            let h = Exact::from_wire(x.as_ref()?).ok()?;
            let z = Exact::zero();
            Some(([lo[0].clone(), lo[1].clone(), xmin(&z, &h)?], [hi[0].clone(), hi[1].clone(), xmax(&z, &h)?]))
        }
        _ => None,
    }
}
