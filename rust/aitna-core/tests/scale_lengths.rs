//! A `scale` scales every length (AF-137): the law is `x |> scale(s) = S·x`, so the volume
//! of the scaled part is `|det S|` times the volume of `x`, and its box is the scaled box.
//! `test_geo.py::test_scale_lengths` holds the same table for the reference.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};

/// Each program holds a length outside its leaves.
const PARTS: [(&str, &str); 16] = [
    ("extrude", "disc(0.2) |> extrude(1)"),
    ("extrude down", "quad(0.4, 0.3) |> extrude(-0.6)"),
    ("thicken", "disc(0.2) |> thicken(0.4)"),
    ("bevel", "cube(1) |> bevel(0.2)"),
    ("round", "cube(1) |> round(0.2)"),
    ("selective bevel", "sel |> bevel(∂ (planar(normal: (0, 0, 1)) on sel), radius: 0.2)"),
    ("shell", "cube(1) |> shell(0.2)"),
    ("offset", "cube(1) |> offset(0.2)"),
    ("offset of a region", "quad(1, 1) |> offset(0.2) |> extrude(0.5)"),
    ("round of a region", "quad(1, 1) |> round(0.2) |> extrude(0.5)"),
    ("smoothmin", "smoothmin(sphere(0.5), sphere(0.5) |> move((0.6, 0, 0)), k: 0.3)"),
    ("weld fillet", "weld(group([cube(0.6), cube(0.6) |> move((0.3, 0.3, 0.3))]), fillet: 0.1)"),
    ("fracture gap", "cube(1) |> fracture(dist: grid, nx: 2, ny: 2, nz: 1, gap: 0.1)"),
    ("cut of an extrude", "cube(1) ∖ (disc(0.2) |> extrude(1))"),
    ("cut by a slab group",
     "cube(1) ∖ weld(radial(count: 3, radius: 0.25) of { quad(0.3, 0.1) |> extrude(0.4) })"),
    ("two lengths", "quad(1, 1) |> extrude(0.6) |> bevel(0.1)"),
];
const SCALES: [[f64; 3]; 4] = [[0.5, 0.5, 0.5], [3.0, 3.0, 3.0], [1.0, 1.0, 0.5], [0.5, 0.75, -2.0]];

fn build(expr: &str) -> Mesh {
    let src = format!("t = shape {{\n  let sel: Solid = cube(1)\n  part p = {expr}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).expect("it compiles");
    realize_value(&ir.parts[0].geo).unwrap_or_else(|e| panic!("{expr}: {e}")).expect("a mesh")
}

fn bounds(m: &Mesh) -> [[f64; 2]; 3] {
    [0, 1, 2].map(|k| {
        m.pos.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[k]), b[1].max(p[k])])
    })
}

#[test]
fn a_scale_scales_every_length() {
    let mut bad = Vec::new();
    for (name, expr) in PARTS {
        let base = build(expr);
        let (vol, bb) = (base.signed_volume(), bounds(&base));
        for s in SCALES {
            let got = build(&format!("({expr}) |> scale(({}, {}, {}))", s[0], s[1], s[2]));
            let want = vol * (s[0] * s[1] * s[2]).abs();
            let tol = 1e-5 * want.abs();
            if (got.signed_volume() - want).abs() > tol {
                bad.push(format!("{name} × {s:?}: volume {} for {want}", got.signed_volume()));
            }
            let b = bounds(&got);
            for k in 0..3 {
                let (a, z) = (bb[k][0] * s[k], bb[k][1] * s[k]);
                if (b[k][0] - a.min(z)).abs() > 1e-6 || (b[k][1] - a.max(z)).abs() > 1e-6 {
                    bad.push(format!("{name} × {s:?}: axis {k} {:?} for {:?}", b[k], [a.min(z), a.max(z)]));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} failures:\n{}", bad.len(), bad.join("\n"));
}

/// A scale that is only the rounding error of a chain of turns moves no vertex.
#[test]
fn a_rounding_error_is_no_scale() {
    let e = "quad(1, 1) |> rotx(0.4) |> extrude(0.3)";
    let still = build(e);
    let near = build(&format!("({e}) |> scale(1.0000001)"));
    assert_eq!(still.tris, near.tris);
    for (a, b) in still.pos.iter().zip(&near.pos) {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-6), "{a:?} for {b:?}");
    }
}
