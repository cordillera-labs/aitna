//! An empty shape that a boolean leaves follows the laws of `∅` (AF-506).

use std::path::Path;

/// Has the part `p = e` a mesh?
fn solid(e: &str) -> bool {
    let src = format!("t = shape {{\n  part p = {e}\n}}\n");
    let prog = aitna_core::parse(&src).unwrap();
    let aitna_core::ast::StmtKind::Shape { name, body } = &prog[0].kind else { panic!() };
    let ir = aitna_core::compile::compile_static_in(name, body, &src, None, &Default::default(), &prog, Some(Path::new(".")))
        .unwrap();
    aitna_core::realize::realize_value(&ir.parts[0].geo).unwrap().is_some_and(|m| !m.tris.is_empty())
}

#[test]
fn a_boolean_with_an_empty_boolean() {
    let none = "(cube(1) ∩ (cube(1) |> move((5, 0, 0))))";
    for (e, want) in [
        (format!("{none} ∩ cube(0.5)"), false),
        (format!("cube(0.5) ∩ {none}"), false),
        (format!("{none} ∖ cube(0.5)"), false),
        (format!("cube(0.5) ∖ {none}"), true),
        (format!("{none} ∪ cube(0.5)"), true),
    ] {
        assert_eq!(solid(&e), want, "{e}");
    }
}
