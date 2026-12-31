//! A `finish` on `faces(s, normal: n)` paints whole faces of the SHAPE (AF-311): the wall of a
//! cylinder is one face. `test_geo.py::test_paint_by_direction` holds the same table.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::realize_value;
use aitna_core::select::{faces_by_normal, NORMAL_TOL_DEG};

/// The area that the filter `n` takes on `solid`.
fn area(solid: &str, n: [f64; 3]) -> f64 {
    let src = format!("t = shape {{\n  part p = {solid}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let m = realize_value(&ir.parts[0].geo).unwrap().expect("a solid");
    let size = |i: usize| {
        let [a, b, c] = m.tris[i].map(|v| m.pos[v as usize]);
        let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let x = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        x.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.0
    };
    faces_by_normal(&m, n, NORMAL_TOL_DEG).into_iter().map(size).sum()
}

#[test]
fn a_filter_paints_a_curved_face_whole() {
    let mut bad = Vec::new();
    for (solid, n, want) in [
        // the whole wall, also between two lines of the mesh and from a tilt
        ("cyl(0.1, 0.2)", [1.0, 0.0, 0.0], 0.12557),
        ("cyl(0.1, 0.2)", [1.0, 0.03, 0.0], 0.12557),
        ("cyl(0.1, 0.2)", [1.0, 0.0, 0.3], 0.12557),
        ("cyl(0.1, 0.2)", [0.0, 0.0, 1.0], 0.03133),
        ("cone(0.1, 0.4)", [1.0, 0.0, 0.0], 0.12942),
        ("sphere(0.1)", [0.0, 0.0, 1.0], 0.12466),
        ("sphere(0.4) ∩ cyl(0.1, 2)", [0.0, 0.0, 1.0], 0.03198),
        // a rounded edge touches the direction of its neighbour, and is not taken with it
        ("cyl(0.1, 0.2) |> round(0.02)", [1.0, 0.0, 0.0], 0.10046),
        ("cyl(0.1, 0.2) |> round(0.02)", [0.6, 0.8, 0.0], 0.10046),
        ("cyl(0.1, 0.2) |> round(0.02)", [0.0, 0.0, 1.0], 0.02005),
        ("cube(0.4) |> round(0.05)", [0.0, 0.0, 1.0], 0.09),
        ("cube(0.4) |> round(0.05) |> rotx(0.3)", [1.0, 0.0, 0.0], 0.09),
        // one rounded edge, and no other
        ("cube(0.4) |> round(0.05)", [1.0, 0.0, 1.0], 0.02341),
        // a block with a bore: the side and the wall of the bore; the top; one long chamfer
        // and the round chamfer of the bore
        ("cube(0.4) ∖ cyl(0.1, 3)", [1.0, 0.0, 0.0], 0.16 + 0.25115),
        ("cube(0.4) ∖ cyl(0.1, 3) |> bevel(0.02)", [0.0, 0.0, 1.0], 0.08446),
        ("cube(0.4) ∖ cyl(0.1, 3) |> bevel(0.02)", [1.0, 0.0, 1.0], 0.02972),
        ("cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))", [0.0, 1.0, 0.0], 0.1439),
        // a cut of a whole curved wall (AF-310): its walls, and its bands
        ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> round(0.012)", [0.0, 0.0, 1.0], 0.02883),
        ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> round(0.012)", [-1.0, 0.0, 0.0], 0.09977),
        ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> bevel(0.012)", [-1.0, 0.0, 1.0], 0.01001),
        ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> bevel(0.012)", [1.0, 0.0, 1.0], 0.01129),
    ] {
        let got = area(solid, n);
        if (got - want).abs() > 1e-4 {
            bad.push(format!("{solid} along {n:?}: {got:.5}, want {want}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
