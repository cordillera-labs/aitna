//! `faces from X` gives the faces of `X` and no other operand, when two operands hold an
//! equal node (AF-110).
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::finish::{apply_finishes, slot_areas, PartIn};
use aitna_core::realize::realize_value;

/// The area of the faces that `finish (faces from thin)` paints on `part`.
fn area(part: &str) -> f64 {
    let src = format!(
        "fn slab(thick: Scalar, chamfer: Scalar): Solid = quad(0.4, 0.2) |> extrude(thick) \
         |> move((0, 0, -thick / 2)) |> bevel(chamfer)\nt = shape {{\n  \
         let thin: Solid = slab(0.012, 0.002)\n  part p = {part}\n  \
         finish (faces from thin) with: material(base_colour: (1, 0, 0))\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let body = prog.iter().find_map(|s| match &s.kind {
        StmtKind::Shape { body, .. } => Some(body),
        _ => None,
    });
    let ir = compile_static("t", body.unwrap(), &src, None, &BTreeMap::new(), &prog).expect("it compiles");
    let geo = serde_json::to_value(&ir.parts[0].geo).unwrap();
    let mesh = realize_value(&ir.parts[0].geo).unwrap().expect("a solid");
    let done = apply_finishes(&[PartIn { name: "p", geo: &geo, mesh: &mesh }], &ir.finishes, None);
    let red = done[0].slots.iter().position(|s| s.pbr["base_color"][1] == 0.0);
    red.map_or(0.0, |k| slot_areas(&mesh, &done[0])[k])
}

/// The two slabs hold the same `quad`. The flat faces of the thin one are inside the thick
/// one, and only its rim and a ledge of 1.5 mm show, 0.0200 m². The rim of the thick slab
/// lies in the same four planes, and those 0.0060 m² can belong to either slab.
#[test]
fn a_slab_with_the_same_outline_keeps_its_faces() {
    for part in ["slab(0.016, 0.0055) ∪ thin", "thin ∪ slab(0.016, 0.0055)",
        "(slab(0.016, 0.0055) ∪ thin) |> rotx(0.7) |> move((0, 0, 1))"] {
        let got = area(part);
        assert!((0.0139..0.0201).contains(&got), "{part}: {got}");
    }
}

/// Each copy of the operand is the operand, wherever it stands in the part.
#[test]
fn each_copy_of_the_operand_answers() {
    let one = area("thin");
    let two = area("thin ∪ (thin |> move((1, 0, 0))) ∪ (slab(0.016, 0.0055) |> move((2, 0, 0)))");
    assert!((two - 2.0 * one).abs() < 1e-4, "{one} {two}");
}
