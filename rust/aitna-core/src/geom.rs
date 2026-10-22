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

use crate::geo::Geo;
use crate::mat4::{Mat4, Vec3};

/// An axis-aligned box: `(min, max)`.
pub type Aabb = ([f64; 3], [f64; 3]);

/// A `params` scalar with a default (`q.get(key, default)`).
fn pf(params: &Value, key: &str, default: f64) -> f64 {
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
fn as_mat4(node: &Geo) -> Mat4 {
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
            let r = pf(params, "r", 0.5);
            let h = pf(params, "h", 1.0);
            Some(([-r, -r, -h / 2.0], [r, r, h / 2.0]))
        }
        "cone" => {
            let r = pf(params, "r0", 0.5).max(pf(params, "r1", 0.0));
            let h = pf(params, "h", 1.0);
            Some(([-r, -r, -h / 2.0], [r, r, h / 2.0]))
        }
        "sphere" => {
            let r = pf(params, "r", 0.5);
            Some(([-r, -r, -r], [r, r, r]))
        }
        "disc" | "ngon" => {
            let r = pf(params, "r", 0.5);
            Some(([-r, -r, 0.0], [r, r, 0.0]))
        }
        "annulus" => {
            let r = pf(params, "outer", 0.5);
            Some(([-r, -r, 0.0], [r, r, 0.0]))
        }
        "sector" => {
            let r = pf(params, "r", 0.5);
            Some(([-r, -r, 0.0], [r, r, 0.0]))
        }
        "quad" => {
            let w = pf(params, "w", 1.0);
            let h = pf(params, "h", 1.0);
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

/// `_geo_aabb` (`evaluator.py:1345`): axis-aligned bounds of a Geo value (`None`
/// if unmeasurable). Only the modeled Geo variants are matched; an un-modeled kind
/// is unmeasurable (`None`), exactly like the reference's fall-through.
pub fn geo_aabb(geo: &Geo) -> Option<Aabb> {
    match geo {
        Geo::Prim { kind, params, .. } => prim_aabb(kind, params),
        Geo::Xf { mat, child, .. } => {
            let child_bb = child.as_ref().and_then(|c| geo_aabb(c));
            aabb_xform(&as_mat4(mat), child_bb)
        }
        Geo::Bevel { child, .. } => child.as_ref().and_then(|c| geo_aabb(c)),
        // A `Group`/`Weld` is bounded by its bundle — ONE union arm in the
        // reference (`evaluator.py:1358`: `isinstance(geo, (G.Group, G.Weld))`).
        // The `Group` half matters as soon as a part's VALUE is a group (a raw
        // stamp, a `mirror` body, an `|> panel` result): without it a `planar on
        // <that part>` finish/mount finds no measurable extent and silently
        // degrades to the world-normal family match.
        Geo::Group { items, .. } | Geo::Weld { items, .. } => {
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
        Geo::Path { pts, .. } => pts_aabb(pts),
        _ => None,
    }
}

/// `_geo_centroid` (`evaluator.py:1403`): the centre of a geo's AABB, or the
/// origin when it is unmeasurable.
pub fn geo_centroid(geo: &Geo) -> Vec3 {
    match geo_aabb(geo) {
        Some((lo, hi)) => [
            (lo[0] + hi[0]) / 2.0,
            (lo[1] + hi[1]) / 2.0,
            (lo[2] + hi[2]) / 2.0,
        ],
        None => [0.0, 0.0, 0.0],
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
