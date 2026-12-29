//! `faces from X` gives the faces of `X` and no other operand, when two operands hold an
//! equal node (AF-110).
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::finish::{apply_finishes, slot_areas, PartIn};
use aitna_core::realize::realize_value;

/// The area of the faces that `finish (faces from thin)` paints on `part`.
fn area(part: &str) -> f64 {
    painted(&format!(
        "fn slab(thick: Scalar, chamfer: Scalar): Solid = quad(0.4, 0.2) |> extrude(thick) \
         |> move((0, 0, -thick / 2)) |> bevel(chamfer)\nt = shape {{\n  \
         let thin: Solid = slab(0.012, 0.002)\n  part p = {part}\n  \
         finish (faces from thin) with: material(base_colour: (1, 0, 0))\n}}\n"
    ))
}

/// The area of the red faces of the one part of the shape in `src`.
fn painted(src: &str) -> f64 {
    let prog = aitna_core::parse(src).expect("the source parses");
    let body = prog.iter().find_map(|s| match &s.kind {
        StmtKind::Shape { body, .. } => Some(body),
        _ => None,
    });
    let ir = compile_static("t", body.unwrap(), src, None, &BTreeMap::new(), &prog).expect("it compiles");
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

/// Two equal bosses at two places in one solid.
const BOSSES: &str = "  let a: Solid = cyl(0.1, 0.4) |> move((-0.3, 0, 0.3))
  let b: Solid = cyl(0.1, 0.4) |> move((0.3, 0, 0.3))
";

/// A finish on one boss does not paint its twin: all its faces, its top, or its chamfers.
#[test]
fn a_finish_on_one_boss_leaves_its_twin() {
    for (part, sel, want) in [
        // the wall and the top above the plate, `2πrh + πr²` with `h` = 0.4
        ("cube((1, 0.5, 0.2)) ∪ a ∪ b", "faces from a", 0.2827),
        ("cube((1, 0.5, 0.2)) ∪ a ∪ b", "faces from a(normal: (0, 0, 1))", 0.0314),
        ("(cube((1, 0.5, 0.2)) ∪ a ∪ b) |> bevel(0.01)", "faces from a(made: bevel)", 0.0084),
    ] {
        let got = painted(&format!(
            "t = shape {{\n{BOSSES}  part p = {part}\n  \
             finish ({sel}) with: material(base_colour: (1, 0, 0))\n}}\n"
        ));
        assert!((got - want).abs() < 5e-4, "{sel}: {got}, want {want}");
    }
}

/// A click on one boss offers the name of that boss, and not the name of its twin.
#[test]
fn a_click_on_one_boss_names_that_boss() {
    let src = format!("t = shape {{\n{BOSSES}  part p = cube((1, 0.5, 0.2)) ∪ a ∪ b\n}}\n");
    for (x, own, twin) in [(-0.3, "faces from a", "faces from b"), (0.3, "faces from b", "faces from a")] {
        let (got, _) = aitna_core::synthesize::synthesize_source(
            &src, "t.aitna", "p", [x, 0.0, 0.5], None, None, &BTreeMap::new(), None, &Default::default(),
        )
        .expect("it answers");
        let texts: Vec<&str> = got.iter().filter_map(|c| c.text.as_deref()).collect();
        assert!(texts.contains(&own), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains(twin)), "{texts:?}");
    }
}

/// Two equal items of an array share one realize, and each keeps its own face ids.
#[test]
fn a_finish_on_one_item_of_an_array_leaves_its_twin() {
    let red_of = |one: &str, sel: &str| {
        painted(&format!(
            "t = shape {{\n  let one: Solid = {one}\n  \
             let a: Solid = one |> move((-1, 0, 0))\n  \
             let b: Solid = one |> rotz(0.4) |> move((1, 0, 0.3))\n  part p = group([a, b])\n  \
             finish ({sel}) with: material(base_colour: (1, 0, 0))\n}}\n"
        ))
    };
    let red = |sel: &str| red_of("cube(0.2) ∖ cyl(0.05, 1)", sel);
    // six sides less two discs, and the wall of the bore
    let want = 0.24 - 0.005 * std::f64::consts::PI + 0.02 * std::f64::consts::PI;
    for sel in ["faces from a", "faces from b"] {
        assert!((red(sel) - want).abs() < 1e-3, "{sel}: {}, want {want}", red(sel));
    }
    assert!((red("faces from one") - 2.0 * want).abs() < 2e-3, "each copy answers");

    // the faces that a bevel or a round made
    for made in ["bevel", "round"] {
        let one = format!("(cube(0.2) ∖ cyl(0.05, 1)) |> {made}(0.01)");
        let area = |sel: &str| red_of(&one, &format!("faces from {sel}(made: {made})"));
        let (a, b, both) = (area("a"), area("b"), area("one"));
        assert!(a > 0.02 && (a - b).abs() < 1e-6, "{made}: {a} {b}");
        assert!((both - a - b).abs() < 1e-6, "{made}: {both}, not {a} + {b}");
    }
}

/// A click on one item of an array offers the name of that item, though both share a mesh.
#[test]
fn a_click_on_one_item_of_an_array_names_that_item() {
    let src = "t = shape {\n  let one: Solid = cube(0.2) ∖ cyl(0.05, 1)\n  \
               let a: Solid = one |> move((-1, 0, 0))\n  \
               let b: Solid = one |> rotz(0.4) |> move((1, 0, 0.3))\n  part p = group([a, b])\n}\n";
    for (at, own, twin) in [
        ([-0.93, 0.0, 0.1], "faces from a", "faces from b"),
        ([1.07, 0.0, 0.4], "faces from b", "faces from a"),
    ] {
        let (got, _) = aitna_core::synthesize::synthesize_source(
            src, "t.aitna", "p", at, None, None, &BTreeMap::new(), None, &Default::default(),
        )
        .expect("it answers");
        let texts: Vec<&str> = got.iter().filter_map(|c| c.text.as_deref()).collect();
        assert!(texts.iter().any(|t| t.contains(own)), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains(twin)), "{texts:?}");
    }
}
