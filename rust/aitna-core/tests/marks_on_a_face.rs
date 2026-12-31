//! Where a flat mark lies, and the word that a mark is not there (AF-463, AF-474). The Python
//! twins are `test_eval.py::test_mark_of_an_empty_shape`, `test_bounds_of_a_turned_part`, and
//! the `finish-empty` rows of `test_geo.py`.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::ir::AssetIR;
use aitna_core::review::{review, Options, Tier};

/// The IR of the last shape of `src`, and the parts of each `W-FINISH-EMPTY` row.
fn build(src: &str) -> Result<(AssetIR, Vec<Vec<String>>), String> {
    let prog = aitna_core::parse(src).expect("the source parses");
    let last = prog.last().expect("a shape");
    let StmtKind::Shape { name, body, .. } = &last.kind else { panic!("a shape") };
    let ir = compile_static(name, body, src, None, &BTreeMap::new(), &prog)?;
    let said = review(&ir, body, Tier::Standard, &[], None, Options::default());
    let rows = said.advisories.into_iter().filter(|a| a.code == "W-FINISH-EMPTY");
    Ok((ir, rows.map(|a| a.parts).collect()))
}

const RED: &str = "  finish m with: material(base_colour: (1, 0, 0))\n}";

#[test]
fn an_empty_shape_has_no_sort() {
    let marks = |mark: &str| -> Result<usize, String> {
        let (ir, _) = build(&format!(
            "fn some(n: Scalar): Surface = weld(map(count: floor(n)) of {{ i: index -> disc(0.3) }})\n\
             a = shape {{\n  part p = box((0, 0, 0), (1, 6, 2))\n  \
             surface s = planar(normal: (1, 0, 0)) on p\n  surface m = {mark}\n{RED}"
        ))?;
        Ok(ir.finishes[0]["target"][2]["decal"]["marks"].as_array().expect("a decal").len())
    };
    let lay = |body: &str| format!("linear(count: 3, offset: 0.4) on s of {{ i: index -> {body} }}");
    for (want, mark) in [
        (1, "(some(0) ∪ disc(0.2)) on s @ center".to_string()),
        (1, "(disc(0.2) ∪ some(0)) on s @ center".to_string()),
        (1, "weld(disc(0.2), some(0)) on s @ center".to_string()),
        (0, "some(0) on s @ center".to_string()),
        (3, lay("some(0) ∪ disc(0.2)")),
        (2, lay("some(i)")),
        (0, lay("some(0)")),
    ] {
        assert_eq!(marks(&mark), Ok(want), "{mark}");
    }
    let solid = marks(&lay("box((0, 0, 0), (1, 1, 1))")).expect_err("a layout of solids");
    assert!(solid.contains("E-SORT"), "{solid}");
}

#[test]
fn a_turned_part_has_its_own_bounds() {
    let (s, c) = (|a: f64| a.sin(), |a: f64| a.cos());
    for (solid, want) in [
        ("cyl(0.2, 1) |> rotx(0.3)", 0.2 * s(0.3) + 0.5 * c(0.3)),
        ("sphere(0.4) |> rotx(0.3)", 0.4),
        ("polygon([(0, 0), (1, 0), (0, 1)]) |> extrude(0.5) |> rotx(0.7)", s(0.7) + 0.5 * c(0.7)),
        (
            "fill(polyline([(0.1, 0, 0), (0.3, 0, 0.2), (0.1, 0, 0.8), (0.1, 0, 0)])) |> revolve |> roty(0.2)",
            0.1 * s(0.2) + 0.8 * c(0.2),
        ),
    ] {
        let (ir, _) = build(&format!(
            "a = shape {{\n  part p = ({solid}) ∪ cube(0.01)\n  \
             part q = cube(0.1) |> move(planar(normal: (0, 0, 1)) on p @ center)\n}}"
        ))
        .unwrap();
        let geo = aitna_core::realize::realize_value(&ir.parts[1].geo).unwrap().expect("a cube");
        let (lo, hi) = geo.pos.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
        assert!(((lo + hi) / 2.0 - want).abs() < 1e-6, "{solid}: {} for {want}", (lo + hi) / 2.0);
    }
}

/// A wedge that is turned until its top is level, and a box that trims it (AF-463).
#[test]
fn a_mark_lies_on_a_turned_part_that_a_box_trims() {
    let (_, lost) = build(&format!(
        "a = shape {{\n  part p = (polygon([(0, 0), (2, 0), (2, 0.2), (0, 0.3)]) |> extrude(1) |> rotx(0.25◌) \
         |> roty(-atan2(0.05, 1), about: origin)) ∩ box((0.3, -0.9, -1), (1.9, -0.1, 1))\n  \
         surface m = quad(0.3, 0.3) on (planar(normal: (0, 0, 1)) on p) @ center\n{RED}"
    ))
    .unwrap();
    assert!(lost.is_empty(), "{lost:?}");
}

#[test]
fn a_mark_that_paints_nothing_is_not_silent() {
    for (mark, want) in [
        ("disc(0.1) on top @ center", None),
        ("disc(0.1) on top @ (1.4, 0.5)", Some("p")),
        ("disc(0.1) on top @ (1.02, 0.5)", None),
        ("disc(0.1) on (cylindrical on c) @ (0.5, 1.3)", Some("c")),
        ("disc(0.1) on (cylindrical on c) @ (0, 0.5)", None),
        ("linear(count: 0, offset: 1) on top of { disc(0.1) }", None),
    ] {
        let (_, lost) = build(&format!(
            "t = shape {{\n  part p = cube(1)\n  part c = cyl(0.3, 1) |> move((3, 0, 0))\n  \
             surface top = planar(normal: (0, 0, 1)) on p\n  surface m = {mark}\n{RED}"
        ))
        .unwrap();
        let want: Vec<Vec<String>> = want.iter().map(|p| vec![p.to_string()]).collect();
        assert_eq!(lost, want, "{mark}");
    }
}

/// `inner > outer` that the build calculates is `E-ARG`, and a closed ring is not (AF-494).
#[test]
fn an_annulus_is_not_inside_out() {
    for (w, bad) in [("0.1", true), ("0.2", false), ("0.3", false)] {
        let got = build(&format!(
            "a = shape {{ param w: length in 0..1 = {w}\n part r = annulus(0.2, w) |> extrude(1) }}"
        ));
        assert_eq!(got.is_err_and(|e| e.contains("E-ARG")), bad, "{w}");
    }
}
