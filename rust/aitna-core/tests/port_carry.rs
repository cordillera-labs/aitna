//! A PORT CARRIES (operational semantics, section 5): a member mounted on a port that a
//! NESTED instance forwards rides the joint inside that instance. The corpus asset
//! `port_carry_probe` holds the other cases, and `ir_equiv` grades them. A nested
//! instance cannot sit there, because the two kernels spell the ids of its anchors
//! differently.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::realize_part;

const SRC: &str = "\
link = shape {
  param bend: angle in 0..1.5 = 0
  part base = box((-0.05, -0.05, 0), (0.05, 0.05, 0.02))
  part arm = box((-0.02, 0, 0.03), (0.02, 0.3, 0.05))
  anchor foot = (planar(normal: (0, 0, -1)) on base) @ center
  anchor pad = (planar(normal: (0, 1, 0)) on arm) @ center
  joint swing = hinge arm to:axis(segment((-0.02, 0, 0.04), (0.02, 0, 0.04))) -> a = bend
}
double = shape {
  param first: angle in 0..1.5 = 0
  part lower = link(bend: first)
  part upper = link(bend: first)
  attach upper to:lower.pad by:upper.foot
  anchor pad = upper.pad
  anchor foot = lower.foot
  anchor loose = frame(origin: (0, 0, 1), normal: (0, 0, 1))
}
top = shape {
  param a: angle in 0..1.5 = 0
  part unit = double(first: a) |> move((0.5, 0, 0))
  part tip = cube(0.02)
  attach tip to:unit.pad
  part still = cube(0.02)
  attach still to:unit.foot
  part loose = cube(0.02)
  attach loose to:unit.loose
  part head = link(bend: a)
  joint pan = spin head to:unit.pad by:head.foot -> p = a
  part crane = link(bend: a)
  joint slew = hinge crane to:axis(segment((0, 0, 0), (0, 0, 1))) -> w = a
}
";

#[test]
fn a_member_rides_the_joint_that_moves_its_port() {
    let prog = aitna_core::parse(SRC).expect("the source parses");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "top" => Some(body.clone()),
            _ => None,
        })
        .expect("shape top");
    let ir = compile_static("top", &body, SRC, Some("port_carry.aitna"), &BTreeMap::new(), &prog)
        .expect("the source compiles");
    let owner = |id: &str| {
        ir.parts.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("part {id}")).owner.clone()
    };
    let parent = |id: &str| {
        ir.joints.iter().find(|j| j.id == id).unwrap_or_else(|| panic!("joint {id}")).parent.clone()
    };
    let some = |s: &str| Some(s.to_string());

    assert_eq!(owner("tip"), some("unit::upper::swing"), "a forwarded port");
    assert_eq!(owner("still"), None, "a port on a part that no joint moves");
    assert_eq!(owner("loose"), None, "a hand-built port names no part");
    assert_eq!(parent("unit::upper::swing"), some("unit::lower::swing"), "the chain, one level down");
    assert_eq!(parent("pan"), some("unit::upper::swing"), "the member's own joint nests");
    assert_eq!(parent("head::swing"), some("pan"), "and its rig nests under that one");
    assert_eq!(owner("head::base"), some("pan"));
    // a joint on a whole assembly, with no port in play
    assert_eq!(parent("crane::swing"), some("slew"), "the assembly's own joints ride it");
    assert_eq!(owner("crane::base"), some("slew"));
}

/// A FACE CARRIES A LAYOUT (section 5): the seat of the host and the same place typed in its own
/// geometry give one model. The corpus asset `layout_carry_probe` holds the kinds of host.
#[test]
fn a_layout_goes_where_the_seat_of_its_host_goes() {
    let boxes = |host: &str, seat: &str| {
        let src = format!(
            "t = shape {{
  part bus = cube(0.4)
  part panel = {host}
  surface front = planar(normal: (0, 1, 0)) on panel
  part cells = grid(rows: 2, cols: 3, gap: (0.1, 0.1)) on front of {{ cube((0.06, 0.06, 0.01)) }}
  part dots = linear(count: 2, gap: 0.02) on (planar(normal: (0, 1, 0)) on cells) of {{ cube(0.004) }}
  {seat}
}}"
        );
        let prog = aitna_core::parse(&src).expect("the source parses");
        let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
        let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).expect("it compiles");
        ["panel", "cells", "dots"].map(|id| {
            let part = ir.parts.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("part {id}"));
            let mesh = realize_part(&part.geo, &part.curves).expect("it builds").expect("a mesh");
            [0, 1, 2].map(|k| {
                let at = || mesh.pos.iter().map(|p| p[k]);
                (at().fold(f64::INFINITY, f64::min), at().fold(f64::NEG_INFINITY, f64::max))
            })
        })
    };
    let typed = boxes("cube((0.7, 0.04, 0.36)) |> move((0.55, 0, 0))", "");
    let seated = boxes(
        "cube((0.7, 0.04, 0.36))",
        "attach panel to:((planar(normal: (1, 0, 0)) on bus) @ center) by:(planar(normal: (-1, 0, 0)) on panel)",
    );
    for (a, b) in typed.iter().flatten().zip(seated.iter().flatten()) {
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{typed:?}\n{seated:?}");
    }
}
