//! The owner of a face that a `bevel` or a `round` makes, and the selector `made:` (AF-136).
//! `test_geo.py::test_made_selector` holds the same programs and the same areas.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::finish::{apply_finishes, slot_areas, PartIn};
use aitna_core::realize::realize_value;

/// The area of the faces of `part` that `sel` selects, through the finish wire.
fn area(part: &str, sel: &str) -> f64 {
    let src = format!(
        "t = shape {{\n  let raw: Solid = cube(1)\n  let boss: Solid = cyl(0.3, 0.8) |> move((0, 0, 0.6))\n  \
         let bore: Solid = cyl(0.15, 3)\n  part p = {part}\n  \
         finish ({sel}) with: material(base_colour: (1, 0, 0))\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).expect("it compiles");
    let mesh = realize_value(&ir.parts[0].geo).unwrap().expect("a solid");
    let geo = serde_json::to_value(&ir.parts[0].geo).unwrap();
    let parts = [PartIn { name: "p", geo: &geo, mesh: &mesh }];
    let done = apply_finishes(&parts, &ir.finishes, None);
    let red = done[0].slots.iter().position(|s| s.pbr["base_color"][1] == 0.0);
    red.map_or(0.0, |k| slot_areas(&mesh, &done[0])[k])
}

const SQRT_2: f64 = std::f64::consts::SQRT_2;
/// 12 chamfers of width 0.1 and length 0.8, and 8 corners.
const CUBE: f64 = 12.0 * 0.8 * 0.1 * SQRT_2 + 8.0 * 0.866_025_403_784 * 0.01;
/// The chamfer 0.02 of a rim of `boss`, a circle of 48 steps and radius 0.3: 48 trapezoids. It goes
/// 0.02 in at the top, and 0.02 out at the seam with `raw`.
const RIM: f64 = 0.051_497;
const SEAM: f64 = 0.055_056;

/// `part`, a selector, and its area. A chamfer of width `w` on an edge of length `L` has the
/// area `√2·w·L` and a corner of a box has a triangle of `√3/2·w²`.
const TABLE: [(&str, &str, f64); 14] = [
    // the default: the chamfers of a box belong to the box
    ("raw |> bevel(0.1)", "faces from raw", 6.0 * 0.64 + CUBE),
    ("raw |> bevel(0.1)", "faces from raw(made: bevel)", CUBE),
    ("raw |> bevel(0.1)", "faces(p, made: bevel)", CUBE),
    ("raw |> bevel(0.1)", "faces(raw, made: bevel)", CUBE),
    ("raw |> bevel(0.1)", "faces(p, made: round)", 0.0),
    // `made:` combines with `normal:`: no chamfer faces +Z within 33°
    ("raw |> bevel(0.1)", "faces(p, normal: (0, 0, 1), made: bevel)", 0.0),
    ("raw |> bevel(0.1)", "faces(p, normal: (0, 1, 1), made: bevel)", 0.8 * 0.1 * SQRT_2),
    // an edge between two operands belongs to the first one, in each order and in each pose
    ("(raw ∪ boss) |> bevel(0.02)", "faces from boss(made: bevel)", RIM),
    ("(raw ∪ boss) |> bevel(0.02) |> rotx(0.7)", "faces from boss(made: bevel)", RIM),
    ("(boss ∪ raw) |> bevel(0.02)", "faces from boss(made: bevel)", RIM + SEAM),
    ("(boss ∪ raw) |> bevel(0.02) |> rotx(0.7)", "faces from boss(made: bevel)", RIM + SEAM),
    // the rim of a cut belongs to the body, and the wall stays with the cutter
    ("(raw ∖ bore) |> bevel(0.02)", "faces from bore(made: bevel)", 0.0),
    // a boolean after the bevel keeps the owner
    ("(raw |> bevel(0.1)) ∖ bore", "faces from raw(made: bevel)", CUBE),
    ("raw |> bevel(0.1)", "faces from bore", 0.0),
];

/// A reader that dropped the word of `made` would paint the whole operand.
#[test]
fn a_reader_refuses_an_unknown_word() {
    let path = "../../aitna/golden/ir_wire_postfreeze/made_faces_probe.ir.json";
    let wire = std::fs::read_to_string(path).expect("the wire golden");
    assert!(aitna_core::ir::AssetIR::from_wire(&wire).is_ok());
    let odd = wire.replace("\"made\": \"bevel\"", "\"made\": \"weld\"");
    assert!(odd != wire && aitna_core::ir::AssetIR::from_wire(&odd).unwrap_err().contains("`made: "));
}

#[test]
fn each_selector_has_its_area() {
    let bad: Vec<String> = TABLE
        .iter()
        .map(|&(p, sel, want)| (p, sel, want, area(p, sel)))
        .filter(|(_, _, want, got)| (got - want).abs() > 1e-4)
        .map(|(p, sel, want, got)| format!("{p}: {sel}: {got}, want {want}"))
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
