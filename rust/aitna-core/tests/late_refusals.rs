//! What the build cannot make, the checker says first, with the same text (AF-399).

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

const AXIS_WORD: &str = "the axis of `rotate` is a vector or a Frame, and `y` is only a word here: \
                         write `roty(angle)` or `rotate(angle, (0, 1, 0))`";
const AXIS_NUMBER: &str =
    "the axis of `rotate` is a vector or a Frame, got Scalar: write `rotate(angle, (0, 0, 1))`";
const CONNECT: &str = "`connect(a, b)` joins the frames of two FrameSets";

const MINUS: &str = "a prefix `-` takes a number, got ";

/// (the messages of the checker, what the build refused) for one part.
fn both(part: &str) -> (Vec<String>, String) {
    let (said, built) = both_ir(part);
    let skips = built.map(|ir| match ir["skips"].as_array() {
        Some(s) if !s.is_empty() => ir["skips"].to_string(),
        _ => String::new(),
    });
    (said, skips.unwrap_or_else(|e| e))
}

fn both_ir(part: &str) -> (Vec<String>, Result<serde_json::Value, String>) {
    let src = format!("d = shape {{\n  {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("a program");
    let said = aitna_core::sem::check(&prog)
        .into_iter()
        .filter(|d| d.code.starts_with("E-"))
        .map(|d| d.msg)
        .collect();
    let StmtKind::Shape { name, body, .. } = &prog[0].kind else { panic!("a shape") };
    let built = compile_static(name, body, &src, None, &BTreeMap::new(), &prog)
        .map(|ir| serde_json::to_value(&ir).expect("an IR"));
    (said, built)
}

#[test]
fn the_checker_and_the_build_refuse_with_one_text() {
    for (part, text) in [
        ("part a = cube(1) |> rotate(0.25◌, y)", AXIS_WORD),
        ("part a = cube(1) |> rotate(0.25◌, 1)", AXIS_NUMBER),
        ("part a = cube(1) |> move(-(1, 0, 0))", MINUS),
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

/// `f.normal`, `f.up` and `f.right` give their direction where a vector goes (AF-414).
#[test]
fn a_basis_member_of_a_frame_is_a_vector() {
    // normal = +X, up = +Z, right = −Y
    let frame = "let f: Frame = frame(origin: (0, 0, 3), normal: (1, 0, 0), up: (0, 0, 1))";
    let geo = |part: &str| {
        let (said, built) = both_ir(&format!("{frame}\n  part a = {part}"));
        let ir = built.expect("a build");
        assert!(said.is_empty() && ir["skips"] == serde_json::json!([]), "{part}: {said:?} {}", ir["skips"]);
        ir["parts"][0]["geo"].clone()
    };
    for (member, vector) in [
        ("move(f.up)", "move((0, 0, 1))"),
        ("move(f.origin + f.normal * 0.5)", "move((0.5, 0, 3))"),
        ("move((0, 0, f.up.z))", "move((0, 0, 1))"),
        ("rotate(0.25◌, f.normal)", "rotate(0.25◌, (1, 0, 0))"),
        ("align(frame(origin: f.origin, normal: f.up))", "align(frame(origin: (0, 0, 3), normal: (0, 0, 1)))"),
    ] {
        let mat = |part: &str| -> Vec<f64> {
            let g = geo(&format!("cube(1) |> {part}"));
            g["mat"]["m"].as_array().expect("a matrix").iter().map(|x| x.as_f64().unwrap()).collect()
        };
        let (got, want) = (mat(member), mat(vector));
        assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-12), "{member}: {got:?} {want:?}");
    }
}
