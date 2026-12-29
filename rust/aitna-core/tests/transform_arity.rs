//! AF-59: a transform or a build op without its argument is an error with the
//! text of the checker, and never a panic. `compile` does not run the checker.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

fn compile(part: &str) -> Result<(), String> {
    let src = format!("x = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    compile_static("x", body, &src, None, &BTreeMap::new(), &prog).map(|_| ())
}

#[test]
fn a_transform_without_its_argument_gives_the_text_of_the_checker() {
    for part in [
        "cube(1) |> move()",
        "cube(1) |> rotx",
        "cube(1) |> rotate(axis: (0, 0, 1), angle: 0.5)",
        "cube(1) |> rotate(0.5)",
        "cube(1) |> scale()",
        "cube(1) |> scale(1, 2, 3)",
        "cube(1) |> align",
        "disc(1) |> extrude()",
        "extrude(disc(1))",
    ] {
        let src = format!("x = shape {{\n  part p = {part}\n}}\n");
        let prog = aitna_core::parse(&src).unwrap();
        let checked: Vec<String> = aitna_core::sem::check(&prog)
            .into_iter()
            .filter(|d| d.code == "E-ARG")
            .map(|d| format!("E-ARG: {} (line 2)", d.msg)) // the compile adds the line
            .collect();
        let got = compile(part).expect_err(part);
        assert_eq!(checked, [got], "{part}");
    }
}

#[test]
fn a_build_op_without_an_operand_is_an_error() {
    for part in [
        "cube(1) |> bridge",
        "cube(1) |> smoothmin()",
        "bridge(cube(1))",
        "smoothmin(cube(1))",
        "thicken()",
        "shell()",
        "offset()",
        "double_sided()",
    ] {
        let got = compile(part).expect_err(part);
        assert!(got.starts_with("E-ARG: `"), "{part}: {got}");
    }
}

#[test]
fn an_instance_pose_without_its_argument_is_an_error() {
    let src = "g = shape {\n  part a = cube(1)\n}\nx = shape {\n  part p = g() |> rotx()\n}\n";
    let prog = aitna_core::parse(src).unwrap();
    let StmtKind::Shape { body, .. } = &prog[1].kind else { panic!("a shape") };
    let got = compile_static("x", body, src, None, &BTreeMap::new(), &prog).expect_err("no angle");
    assert!(got.starts_with("E-ARG: `rotx`"), "{got}");
}

/// A wrong number of operands gives one text in the checker and at build (AF-96).
#[test]
fn a_wrong_number_of_operands_gives_the_text_of_the_checker() {
    for part in [
        "group(cube(1), cube(2))",
        "bridge(cube(1), cube(1), cube(1))",
        "bridge(cube(1))",
        "smoothmin()",
        "hull()",
        "cube(1) |> shell(0.1, 0.2)",
        "quad(1) |> extrude(1, 2)",
        "cube(1) |> round(0.1, 0.2)",
        "disc(1, 2)",
        "disc()",
        "quad(1, 2, 3)",
        "sector(1, 0, 1, 2)",
        "disc(1, radius: 2)",
        "sweep(disc(1), disc(1)) along segment((0, 0, 0), (0, 0, 1))",
    ] {
        let src = format!("x = shape {{\n  part p = {part}\n}}\n");
        let prog = aitna_core::parse(&src).unwrap();
        let checked: Vec<String> = aitna_core::sem::check(&prog)
            .into_iter()
            .filter(|d| d.code == "E-ARG")
            .map(|d| format!("E-ARG: {} (line 2)", d.msg)) // the compile adds the line
            .collect();
        assert_eq!(checked, [compile(part).expect_err(part)], "{part}");
    }
}

/// `f(x, …)` is `x |> f(…)` for each head that a pipe takes (AF-95).
#[test]
fn the_call_form_of_a_pipe_head_builds() {
    for part in [
        "round(cube(1), 0.1)",
        "round(quad(1), 0.1)",
        "bevel(cube(1), 0.1)",
        "bevel(quad(1), 0.1)",
        "move(cube(1), (1, 0, 0))",
        "scale(cube(1), 2)",
        "rotz(cube(1), 1, about: center)",
        "rotate(cube(1), 1, (0, 0, 1))",
        "align(cube(1), quad(1) @ center)",
    ] {
        compile(part).unwrap_or_else(|e| panic!("{part}: {e}"));
    }
}
