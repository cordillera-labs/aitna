//! A PORT CARRIES (operational semantics, section 5): a member mounted on a port that a
//! NESTED instance forwards rides the joint inside that instance. The corpus asset
//! `port_carry_probe` holds the other cases, and `ir_equiv` grades them. A nested
//! instance cannot sit there, because the two kernels spell the ids of its anchors
//! differently.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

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
