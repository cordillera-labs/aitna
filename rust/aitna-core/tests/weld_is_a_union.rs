//! `weld` makes one solid (DECISIONS, 2026-12-30; AF-363): it is the union of its items.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};

fn part(e: &str) -> Result<Mesh, String> {
    let src = format!(
        "x = shape {{
  let a = box((0, 0, 0), (1, 1, 1))
  let b = box((0, 1, 0), (1, 2, 1))
  let c = cyl(0.3, 3) |> move((0.5, 0.5, 0.5))
  part p = {e}
}}
"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("x", body, &src, None, &BTreeMap::new(), &prog).expect("it compiles");
    Ok(realize_value(&ir.parts[0].geo)?.expect("a solid"))
}

#[test]
fn a_weld_is_the_union_of_its_items() {
    for (weld, union) in [
        ("weld([a, a])", "a ∪ a"),
        ("weld([a, b])", "a ∪ b"),
        ("weld([a, c])", "a ∪ c"),
        ("weld([a, b, c])", "a ∪ b ∪ c"),
        ("weld([weld([a, c]), b])", "(a ∪ c) ∪ b"),
        ("weld([a, b |> move((0, 5, 0))])", "a ∪ (b |> move((0, 5, 0)))"),
    ] {
        for turn in ["", " |> rotx(0.3) |> move((1, 2, 3))"] {
            let (w, u) = (format!("({weld}){turn}"), format!("({union}){turn}"));
            let (m, n) = (part(&w).unwrap(), part(&u).unwrap());
            assert_eq!(m.tris.len(), n.tris.len(), "{w}");
            let (v, z) = (m.signed_volume(), n.signed_volume());
            assert!((v - z).abs() < 1e-6 * z, "{w}: {v} for {z}");
        }
    }
}

#[test]
fn a_group_keeps_its_items_apart() {
    assert_eq!(part("group([a, b])").unwrap().tris.len(), 24);
}
