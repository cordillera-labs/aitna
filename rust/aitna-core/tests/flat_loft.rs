//! A `loft` of filled sections that all lie in one plane is a solid with no volume: E-ARG (AF-521).
//! `test_eval.py::test_flat_loft` holds the same table.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

#[test]
fn a_loft_in_one_plane_is_an_error_of_the_build() {
    let mut bad = Vec::new();
    for (e, flat) in [
        ("loft(quad(1, 1), quad(1, 1) |> move((0, 1, w)))", true),
        ("loft(quad(1, 1) |> rotx(1), quad(2, 1) |> rotx(1))", true),
        ("loft([disc(1) ∖ disc(0.5), disc(0.5), quad(0.1, 0.1)] )", true),
        ("loft(quad(1, 1), quad(1, 1) |> rotx(0.5))", false),
        ("loft(quad(1, 1), disc(0.3) |> move((0, 0, 0.5)))", false),
        ("loft(circle(1), circle(0.5))", false),
    ] {
        let src = format!("a = shape {{ param w: distance in 0..1 = 0\n part r = {e} }}");
        let prog = aitna_core::parse(&src).expect("the source parses");
        let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
        let got = match compile_static("a", body, &src, None, &BTreeMap::new(), &prog) {
            Ok(ir) => ir.skips.join("\n"),
            Err(e) => e.to_string(),
        };
        if got.contains("E-ARG: every section of this `loft` lies in one plane") != flat {
            bad.push(format!("{e}: {got}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
