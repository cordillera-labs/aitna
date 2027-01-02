//! AF-424: a bracket with soft edges is an operand of the next boolean. An inner corner of its
//! outline moves into the face, and so does the outline past a point that a union left inside.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};

fn mesh(part: &str) -> Result<Mesh, String> {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    Ok(realize_value(&ir.parts[0].geo)?.expect("a solid"))
}

fn volume(part: &str) -> Result<f64, String> {
    Ok(mesh(part)?.signed_volume())
}

const L: &str = "(box((0, 0, 0), (0.06, 0.04, 0.005)) ∪ box((0, 0, 0), (0.005, 0.04, 0.05)))";
const U: &str = "(cube((0.149, 0.1916, 0.018)) ∪ box((-0.0745, -0.0958, 0), (-0.0565, 0.0958, 0.199)) \
    ∪ box((0.0565, -0.0958, 0), (0.0745, 0.0958, 0.199)))";
const CORNER: &str = "(box((0, 0, 0), (0.1917, 0.132, 0.005)) ∪ box((0, 0, 0), (0.005, 0.132, 0.075)) \
    ∪ box((0, 0, 0), (0.1917, 0.005, 0.075)))";

#[test]
fn a_bracket_with_soft_edges_takes_a_hole() {
    let mut bad = Vec::new();
    for (name, body, sizes) in [
        ("L", L, &[0.0004, 0.0008, 0.0012, 0.0015, 0.002, 0.0024][..]),
        ("U", U, &[0.0009, 0.0055, 0.008]),
        ("corner", CORNER, &[0.0005, 0.0015, 0.0021]),
    ] {
        for size in sizes {
            for cut in ["bevel", "round"] {
                for pose in ["", " |> rotz(0.3)", " |> rotx(1) |> move((0.1, 0.2, 0.3))"] {
                    let soft = format!("({body} |> {cut}({size})){pose}");
                    // a hole that is far from the bracket keeps the volume
                    let (whole, holed) = (volume(&soft), volume(&format!("({soft}) ∖ (cube(0.01) |> move((9, 9, 9)))")));
                    match (whole, holed) {
                        (Ok(a), Ok(b)) if (a - b).abs() < 1e-5 * a => {}
                        other => bad.push(format!("{name} {cut}({size}){pose}: {other:?}")),
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The kernel builds a wider cut as half of the plate, so the face on the side has no height.
#[test]
fn a_plate_with_a_cut_of_half_its_height_takes_a_hole() {
    let mut bad = Vec::new();
    for (size, high) in [("0.1625, 0.1054", 0.0258), ("0.1215, 0.0772", 0.0244), ("0.2507, 0.1886", 0.029)] {
        for cut in ["bevel", "round"] {
            for pose in ["", " |> rotz(0.3)", " |> rotx(1)"] {
                for share in [0.5, 0.6] {
                    let soft = format!("(cube(({size}, {high})) |> {cut}({})){pose}", high * share);
                    match (volume(&soft), volume(&format!("({soft}) ∖ (cyl(0.004, 2){pose})"))) {
                        (Ok(whole), Ok(holed)) if holed < whole => {}
                        other => bad.push(format!("{soft}: {other:?}")),
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A corner where two outer edges and one inner edge meet, on an L-shaped prism. The inner edge is
/// filled first (DECISIONS), so the round of the top goes round the axis of the fill: a part of a
/// torus with the radii 2 and 1, in units of the width of the cut. It was the smooth surface of
/// Blender before (AF-440), and a star of flat triangles before that.
#[test]
fn the_inside_corner_of_a_round_is_a_torus() {
    let l = "box((-1, -1, -1), (1, 0, 0)) ∪ box((-1, -1, -1), (0, 1, 0))";
    let m = mesh(&format!("({l}) |> round(0.2)")).expect("a mesh");
    for (round, down) in (0..=4).flat_map(|i| (0..=4).map(move |k| (i, k))) {
        let (a, b) = (round as f64 * 22.5f64.to_radians(), down as f64 * 22.5f64.to_radians());
        let out = 2.0 - b.sin(); // from the axis, which is at (1, 1)
        let p = [1.0 - out * a.sin(), 1.0 - out * a.cos(), b.cos() - 1.0];
        let far = |q: &[f64; 3]| (0..3).map(|k| (q[k] / 0.2 - p[k]).powi(2)).sum::<f64>().sqrt();
        let near = m.pos.iter().map(far).fold(f64::INFINITY, f64::min);
        assert!(near < 1e-6, "no point at {p:?}: {near}");
    }
}
