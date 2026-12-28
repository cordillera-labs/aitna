//! A part that a frame of a swept tube poses keeps its shape (AF-210). The two tangents of
//! the chart were chords of its samples, and leaned from the normal by up to 3.7 degrees.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::realize_value;

#[test]
fn a_box_on_a_tube_is_a_box() {
    for (u, v) in [(0.25, 0.5), (0.3, 0.4), (0.0, 0.1), (0.77, 0.93)] {
        for wall in ["disc(0.2)", "annulus(0.1, 0.2)", "quad(0.3, 0.2)"] {
            let src = format!(
                "t = shape {{\n  let h: Surface = tubular on (sweep({wall}) along circle(1))\n  \
                 part p = box((0, 0, 0), (0.1, 0.2, 0.3)) |> align(h @ ({u}, {v}))\n}}\n"
            );
            let prog = aitna_core::parse(&src).expect("the source parses");
            let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
            let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
            let m = realize_value(&ir.parts[0].geo).unwrap().expect("a solid");
            // the longest distance between two corners of a box is its diagonal
            let mut far: f64 = 0.0;
            for a in &m.pos {
                for b in &m.pos {
                    far = far.max((0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt());
                }
            }
            assert!((far - 0.14f64.sqrt()).abs() < 1e-9, "{wall} @ ({u}, {v}): {far}");
        }
    }
}
