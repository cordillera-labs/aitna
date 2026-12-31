//! The repair that `I-SEAT-TANGENT` writes for the `to:` side (AF-480), put into the program: the
//! advice goes, and the part sinks by the seat inset. `test_eval.py::test_seat_tangent_repairs` is
//! the twin, with more spellings.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;

const WALL: &str = "(cylindrical(axis: (0, 0, 1)) on hub)";
const SOLE: &str = "(planar(normal: (0, 0, -1)) on bar)";

fn program(to: &str, by: &str) -> String {
    format!(
        "s = shape {{\n  part hub = cyl(0.1, 0.4)\n  part bar = cube((0.05, 0.06, 0.1))\n  \
         attach bar to: {to} by: {by}\n}}\n"
    )
}

/// The advice about the seat, and the smallest x of the bar.
fn look(src: &str) -> (Vec<String>, f64) {
    let prog = aitna_core::parse(src).expect("parses");
    let said = aitna_core::sem::check(&prog)
        .into_iter()
        .filter(|d| d.code == "I-SEAT-TANGENT")
        .map(|d| d.msg)
        .collect();
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let none = BTreeMap::new();
    let ir = aitna_core::compile::compile_static("s", body, src, None, &none, &prog).expect("compiles");
    let bar = ir.parts.iter().find(|p| p.id == "bar").expect("the bar");
    let mesh = aitna_core::realize::realize_part(&bar.geo, &bar.curves).expect("builds").expect("a mesh");
    (said, mesh.pos.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min))
}

#[test]
fn the_repair_of_a_projected_host_sinks_the_part() {
    let sagitta = 0.1 - (0.1f64 * 0.1 - 0.025 * 0.025).sqrt();
    for (to, by) in [
        (format!("({WALL} @ (0.5, 0.3))"), SOLE.to_string()),
        (format!("({WALL} @ center)"), SOLE.to_string()),
        (format!("({WALL} @ (0.5, 0.3))"), format!("({SOLE} @ center)")),
    ] {
        let (said, before) = look(&program(&to, &by));
        assert_eq!(said.len(), 1, "one message for both sides: {said:?}");
        // the texts between back quotes after `write `
        let fix: Vec<_> = said[0].split_once("write ").expect("a repair").1.split('`').collect();
        let get = |key: &str| fix.iter().find_map(|t| t.strip_prefix(key)).map(str::to_string);
        let fixed = program(&get("to: ").expect("`to:`"), &get("by: ").unwrap_or(by));
        let (said, after) = look(&fixed);
        assert!(said.is_empty(), "{fixed}\n{said:?}");
        assert!((before - after - sagitta).abs() < 1e-12, "{fixed}\n{before} {after}");
    }
}

#[test]
fn a_joint_never_sinks_so_its_repair_is_a_fixed_foot() {
    let joint = |to: &str, by: &str| {
        program(to, by).replace("attach bar", "joint turn = spin bar").replace("\n}", " -> a: angle in 0..tau rest: 0\n}")
    };
    let at = format!("({WALL} @ (0.5, 0.3))");
    for by in [SOLE.to_string(), format!("({SOLE} @ center)")] {
        let (said, x) = look(&joint(&at, &by));
        assert!(said.len() == 1 && said[0].contains("`attach foot to: "), "{said:?}");
        assert!((x - 0.1).abs() < 1e-12, "a joint seats at zero inset: {x}");
    }
    let foot = joint("((planar(normal: (0, 0, 1)) on foot) @ center)", SOLE).replace(
        "  joint",
        &format!(
            "  part foot = cyl(0.04, 0.02)\n  attach foot to: {WALL} at: (0.5, 0.3) \
             by: (planar(normal: (0, 0, -1)) on foot)\n  joint"
        ),
    );
    let (said, x) = look(&foot);
    let sagitta = 0.1 - (0.1f64 * 0.1 - 0.04 * 0.04).sqrt();
    assert!(said.is_empty(), "{said:?}");
    assert!((x - (0.12 - sagitta)).abs() < 1e-12, "the bar is on the foot: {x}");
}
