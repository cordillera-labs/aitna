//! What the build cannot make, the checker says first, with the same text (AF-399).

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

const AXIS_WORD: &str = "the axis of `rotate` is a vector or a Frame, and `y` is only a word here: \
                         write `roty(angle)` or `rotate(angle, (0, 1, 0))`";
const AXIS_NUMBER: &str =
    "the axis of `rotate` is a vector or a Frame, got Scalar: write `rotate(angle, (0, 0, 1))`";
const CONNECT: &str = "`connect(a, b)` joins the frames of two FrameSets";

/// (the messages of the checker, what the build refused) for one part.
fn both(part: &str) -> (Vec<String>, String) {
    let src = format!("d = shape {{\n  {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("a program");
    let said = aitna_core::sem::check(&prog)
        .into_iter()
        .filter(|d| d.code.starts_with("E-"))
        .map(|d| d.msg)
        .collect();
    let StmtKind::Shape { name, body, .. } = &prog[0].kind else { panic!("a shape") };
    let built = match compile_static(name, body, &src, None, &BTreeMap::new(), &prog) {
        Ok(ir) => {
            let skips = serde_json::to_value(&ir).expect("an IR")["skips"].clone();
            match skips.as_array() {
                Some(s) if !s.is_empty() => skips.to_string(),
                _ => String::new(),
            }
        }
        Err(e) => e,
    };
    (said, built)
}

#[test]
fn the_checker_and_the_build_refuse_with_one_text() {
    for (part, text) in [
        ("part a = cube(1) |> rotate(0.25◌, y)", AXIS_WORD),
        ("part a = cube(1) |> rotate(0.25◌, 1)", AXIS_NUMBER),
        ("part a = connect(cube(1), ring(count: 3, radius: 1))", CONNECT),
        ("part a = connect(ring(count: 3, radius: 1), (0, 0, 1))", CONNECT),
    ] {
        let (said, built) = both(part);
        assert!(said.len() == 1 && said[0].contains(text), "{part}: {said:?}");
        assert!(built.contains("E-SORT") && built.contains(text), "{part}: {built}");
    }
}

#[test]
fn the_repairs_build() {
    for part in [
        "part a = cube(1) |> roty(0.25◌)",
        "part a = cube(1) |> rotate(0.25◌, (0, 1, 0))",
        "let y = (0, 1, 0)\n  part a = cube(1) |> rotate(0.25◌, y)",
        "part a = cube(1) |> rotate(0.25◌, point(0, 0, 1))",
        "part a = sweep(disc(0.05)) along segment((0, 0, 0), (0, 0, 1))",
        "part a = connect(ring(count: 3, radius: 1), ring(count: 3, radius: 2))",
    ] {
        assert_eq!(both(part), (vec![], String::new()), "{part}");
    }
}
