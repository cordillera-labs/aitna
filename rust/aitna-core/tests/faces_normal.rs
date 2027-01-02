//! `faces(s, normal: n)` names faces of the SHAPE and not facets of the mesh (AF-311).
//! `test_geo.py::test_faces_normal` holds the same table.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use aitna_core::shade::corner_normals;

/// A slab on each face of `solid` that `filter` takes, as one mesh.
fn slab(solid: &str, filter: &str) -> Result<Mesh, String> {
    let src = format!(
        "t = shape {{\n  let s = {solid}\n  part p = map(faces(s{filter})) of \
         {{ f: Surface -> f |> thicken(0.02) }}\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).map_err(|e| format!("{e:?}"))?;
    Ok(realize_value(&ir.parts[0].geo)?.expect("a solid"))
}

/// The number of triangles of a slab on each face of `solid` that looks along `normal`.
fn slabs(solid: &str, normal: &str) -> Result<usize, String> {
    Ok(slab(solid, &format!(", normal: {normal}"))?.tris.len())
}

const SLAB: usize = 12;

#[test]
fn the_filter_takes_a_flat_face() {
    for (solid, normal, faces) in [
        // a round edge looks along +Z only at its seam with the top
        ("cube(0.4) |> round(0.05)", "(0, 0, 1)", 1),
        ("cube(0.4) |> rotz(0.6)", "(cos(0.6), sin(0.6), 0)", 1),
        ("cube(0.4) ∪ (cube(0.2) |> move((0, 0, 0.3)))", "(-1, 0, 0)", 2),
    ] {
        assert_eq!(slabs(solid, normal), Ok(faces * SLAB), "{solid} along {normal}");
    }
}

#[test]
fn the_flat_side_of_a_hull_of_curves_stays() {
    let posts = "hull([cyl(0.1, 0.2), cyl(0.1, 0.2) |> move((0.5, 0, 0))])";
    assert!(slabs(posts, "(0, 1, 0)").unwrap() >= SLAB);
}

#[test]
fn a_filter_that_names_no_face_says_why() {
    for (solid, normal) in [("cyl(0.1, 0.2)", "(1, 0, 1)"), ("cube(0.2)", "(1, 1, 1)")] {
        let said = slabs(solid, normal).unwrap_err();
        assert!(said.contains("names no face of this solid"), "{solid}: {said}");
    }
}

/// The volume of `slab`, for a curved face that is taken whole. The cylinder is a polygon with 48 sides.
#[test]
fn a_curved_face_is_one_face() {
    let disc = |r: f64| 24.0 * r * r * (std::f64::consts::TAU / 48.0).sin();
    let wall = (disc(0.12) - disc(0.1)) * 0.2;
    let side = 0.4 * 0.4 * 0.02;
    for (solid, filter, want) in [
        ("cyl(0.1, 0.2)", ", normal: (1, 0, 0)", wall),
        // between two lines of the mesh, and in a pose
        ("cyl(0.1, 0.2)", ", normal: (1, 0.03, 0)", wall),
        ("cyl(0.1, 0.2) |> rotx(0.7) |> move((1, 2, 3))", ", normal: (1, 0, 0)", wall),
        // the two caps and the wall
        ("cyl(0.1, 0.2)", "", wall + 2.0 * disc(0.1) * 0.02),
        // the side and the whole bore, where the slab goes to the axis
        ("cube(0.4) ∖ cyl(0.1, 3)", ", normal: (1, 0, 0)", side + (disc(0.1) - disc(0.08)) * 0.4),
    ] {
        let got = slab(solid, filter).unwrap().signed_volume();
        assert!((got - want).abs() < 1e-5 * want, "{solid}{filter}: volume {got}, want {want}");
    }
}

/// The rim of a cap is a circle, so the side of a slab on it is smooth.
#[test]
fn a_slab_on_a_cap_has_a_smooth_side() {
    let m = slab("cyl(0.1, 0.2)", ", normal: (0, 0, 1)").unwrap();
    for (t, ns) in m.tris.iter().zip(corner_normals(&m)) {
        for (&v, n) in t.iter().zip(ns).filter(|(_, n)| n[2].abs() < 0.5) {
            let p = m.pos[v as usize];
            assert!((n[0] * p[0] + n[1] * p[1]) / p[0].hypot(p[1]) > 1.0 - 1e-6, "{n:?} at {p:?}");
        }
    }
}
