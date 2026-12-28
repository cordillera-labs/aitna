//! AF-57: a turn of a boolean does not change the solid that it cuts. The bases of
//! the two cones share a plane. Under the turn each vertex rounds to float32 on its
//! own, and the kernel then cut the two bases into slivers: 1166 triangles for
//! 380, with a genus of 16. The next boolean refused that result.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};

fn part(pipe: &str, which: &str) -> Result<Mesh, String> {
    let src = format!(
        "x = shape {{
  let bell = (cone(0.075, 0.1, 0.02) |> move((0, 0, -0.05))) ∖ (cone(0.07, 0.094, 0.0144) |> move((0, 0, -0.053)))
  let collar = annulus(0.014, 0.02) |> extrude(0.035) |> move((0, 0, -0.005))
  let both = bell ∪ collar
  part shade = {which}{pipe}
}}
"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("x", body, &src, None, &BTreeMap::new(), &prog).expect("it compiles");
    Ok(realize_value(&ir.parts[0].geo)?.expect("a solid"))
}

#[test]
fn a_turned_boolean_is_the_turn_of_the_boolean() {
    for which in ["bell", "both"] {
        for (scale, turn) in [
            ("", " |> roty(-0.9)"),
            ("", " |> rotx(0.3) |> move((1, 2, 3))"),
            ("", " |> rotate(1.3, (1, 1, 0))"),
            ("", " |> rotz(0.4) |> rotx(2)"),
            // the extrusion keeps its height under a scale, so the solid is not
            // the unscaled one times 8
            (" |> scale(2)", " |> roty(0.7)"),
        ] {
            let still = part(scale, which).unwrap();
            let pipe = format!("{scale}{turn}");
            let turned = part(&pipe, which).unwrap_or_else(|e| panic!("{which}{pipe}: {e}"));
            assert_eq!(turned.tris.len(), still.tris.len(), "{which}{pipe}");
            let (v, w) = (turned.signed_volume(), still.signed_volume());
            assert!((v - w).abs() < 1e-6 * w, "{which}{pipe}: {v} for {w}");
        }
    }
}
