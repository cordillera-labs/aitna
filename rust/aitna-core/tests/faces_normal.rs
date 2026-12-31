//! `faces(s, normal: n)` names faces of the SHAPE and not facets of the mesh (AF-311).
//! `test_geo.py::test_faces_normal` holds the same table.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::realize_value;

/// The number of triangles of a slab on each face of `solid` that looks along `normal`.
fn slabs(solid: &str, normal: &str) -> Result<usize, String> {
    let src = format!(
        "t = shape {{\n  let s = {solid}\n  part p = map(faces(s, normal: {normal})) of \
         {{ f: Surface -> f |> thicken(0.02) }}\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).map_err(|e| format!("{e:?}"))?;
    Ok(realize_value(&ir.parts[0].geo)?.expect("a solid").tris.len())
}

const SLAB: usize = 12;

#[test]
fn the_filter_takes_a_flat_face_and_no_facet() {
    for (solid, normal, faces) in [
        // the wall of the bore looks along +X too, and so does each round edge
        ("cube(0.4) ∖ cyl(0.1, 3)", "(1, 0, 0)", 1),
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
    for (solid, normal) in [("cyl(0.1, 0.2)", "(1, 0, 0)"), ("cube(0.2)", "(1, 1, 1)")] {
        let said = slabs(solid, normal).unwrap_err();
        assert!(said.contains("names no face of this solid"), "{solid}: {said}");
    }
}
