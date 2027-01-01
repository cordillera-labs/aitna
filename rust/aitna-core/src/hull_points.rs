//! The points that a shape gives to a `hull` (op-sem §3.6), and the texts of its errors. `hull` makes the hull from them.

use crate::geo::Geo;
use crate::geom;
use crate::mat4::Vec3;

/// The text of the error for a set with no area.
pub const NO_AREA: &str = "`hull` has no shape here: there are fewer than three points, or all \
    points lie on one line. Add a point off the line (§3.6)";

/// The text of the error for a flat set that has the sort `Solid`.
pub const FLAT_SOLID: &str = "`hull` is a solid here, but all points lie in one plane. For a \
    solid, move one shape out of the plane. For a flat region, write \
    `hull(…, flat: true)` (§3.6)";

/// The text of the error for a set that is not flat, in a hull that the text calls flat.
pub(crate) const NOT_FLAT: &str = "`hull(…, flat: true)` is a flat region, but its points do \
    not lie in one plane. Move the shapes into one plane, or remove `flat: true` for a solid \
    (§3.6)";

/// The text of the error for a flat hull of values whose points only the mesh knows.
pub(crate) const NOT_SEEN: &str = "`hull(…, flat: true)` takes flat primitives, paths and \
    points, and what you make from them. It does not take a solid or a `section` (§3.6)";

/// Can the realizer read points from `g`? A place on a solid and a material have none.
pub(crate) fn has_points(g: &Geo) -> bool {
    match g {
        Geo::Xf { child, .. } | Geo::Bevel { child, .. } | Geo::Offset { child, .. } => {
            child.as_deref().is_some_and(has_points)
        }
        Geo::Group { items, .. } => items.iter().all(has_points),
        Geo::Mat4 { .. }
        | Geo::MaterialDef { .. }
        | Geo::TextureDef { .. }
        | Geo::TexOp { .. }
        | Geo::Finish { .. }
        | Geo::SurfaceSel { .. }
        | Geo::SubSurf { .. }
        | Geo::SideRef { .. }
        | Geo::Faces { .. } => false,
        _ => true,
    }
}

/// The sampled points of a flat shape or a path, for [`crate::hull::span`]. `None` when the value is a
/// solid, or when only the mesh knows its points. A boolean gives the points of its
/// operands, which lie in the same plane.
pub(crate) fn flat_points(g: &Geo) -> Option<Vec<Vec3>> {
    let all = |xs: &[Geo]| {
        let mut out = Vec::new();
        for x in xs {
            out.extend(flat_points(x)?);
        }
        Some(out)
    };
    match g {
        Geo::Prim { kind, params, .. } if kind == "polygon" => {
            Some(crate::geo::points(params.get("pts")?))
        }
        Geo::Prim { kind, params, .. } if kind == "annulus" => {
            let r = params.get("outer").cloned().unwrap_or_else(|| 0.5.into());
            let disc = serde_json::json!({ "r": r });
            geom::prim_rim("disc", &disc)
        }
        Geo::Prim { kind, params, .. } => geom::prim_rim(kind, params),
        Geo::Path { pts, .. } => Some(geom::path_pts_to_v3(pts)),
        Geo::Xf { mat, child: Some(c), .. } => {
            let m = geom::as_mat4(mat);
            Some(flat_points(c)?.into_iter().map(|p| m.xform_point(p)).collect())
        }
        Geo::Bevel { child: Some(c), .. }
        | Geo::Offset { child: Some(c), .. }
        | Geo::Fill { child: Some(c) } => flat_points(c),
        Geo::Op { op, a: Some(a), b: Some(b) } => {
            let mut out = flat_points(a)?;
            if op == "union" {
                out.extend(flat_points(b)?);
            }
            Some(out)
        }
        Geo::Loft { a: Some(a), b: Some(b) } => {
            let mut out = flat_points(a)?;
            out.extend(flat_points(b)?);
            Some(out)
        }
        Geo::Group { items, .. } | Geo::Weld { items, .. } | Geo::Hull { items } => all(items),
        _ => None,
    }
}
