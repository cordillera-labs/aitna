//! The defects that the portal harbor crane exposed (AUTHORING_ISSUES AF-63 to
//! AF-74). Each expected value is the one the Python kernel or Blender gives.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::ir::AssetIR;

fn compile(src: &str) -> AssetIR {
    let prog = aitna_core::parse(src).expect("the source parses");
    let (name, body) = prog
        .iter()
        .rev()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name, body)),
            _ => None,
        })
        .expect("a shape");
    compile_static(name, body, src, None, &BTreeMap::new(), &prog).expect("the source compiles")
}

/// AF-70: the ear clipper of the kernel returned inverted triangles for a region
/// whose holes were not sorted from the right, and the extrusion went both ways.
#[test]
fn a_flat_region_with_holes_extrudes_one_way() {
    let hole = |x: f64, y: f64, r: f64| format!(" ∖ (disc({r}) |> move(({x}, {y}, 0)))");
    let three = [(0.35, 0.0, 0.1), (-0.2, 0.3, 0.1), (-0.2, -0.3, 0.1)];
    let ring: Vec<(f64, f64, f64)> = (0..9)
        .map(|i| {
            let a = f64::from(i) * 2.4; // not in the order of x
            (0.35 * a.cos(), 0.35 * a.sin(), 0.03 + 0.003 * f64::from(i))
        })
        .collect();
    let plate = |profile: &str| {
        let ir = compile(&format!("d = shape {{\n  part p = ({profile}) |> extrude(0.2)\n}}\n"));
        aitna_core::realize::realize_value(&ir.parts[0].geo).unwrap().unwrap()
    };
    let disc = |r: f64| plate(&format!("disc({r})")).signed_volume();
    for holes in [&three[..], &ring[..]] {
        let cut: String = holes.iter().map(|&(x, y, r)| hole(x, y, r)).collect();
        let m = plate(&format!("disc(0.5){cut}"));
        let z = |f: fn(f64, f64) -> f64, i: f64| m.pos.iter().map(|p| p[2]).fold(i, f);
        assert_eq!((z(f64::min, 9.0), z(f64::max, -9.0)), (0.0, 0.2), "{} holes", holes.len());
        let want = disc(0.5) - holes.iter().map(|h| disc(h.2)).sum::<f64>();
        let got = m.signed_volume();
        assert!((got - want).abs() < 1e-6, "{} holes: {got} for {want}", holes.len());
    }
}

const UNIT: &str = "\
unit = shape {
  param t: ratio in 0..1 = 0
  part turn_table = cube(0.1)
  part lid = cube(0.05)
  part arm = cube(0.03)
  attach lid to:((planar(normal: (0, 0, 1)) on turn_table) @ center)
  joint j = hinge arm to:((planar(normal: (0, 1, 0)) on turn_table) @ center) -> a = t
  anchor foot = (planar(normal: (0, 0, -1)) on turn_table) @ center
}
";

/// AF-73: a part that the sub-shape seats keeps that host in the assembly. A seat
/// that a joint makes is not in the record, as in the reference.
#[test]
fn a_seat_inside_an_instance_keeps_its_host() {
    let seated = "top = shape {
  part base = cube(1)
  part u = unit()
  attach u to:((planar(normal: (0, 0, 1)) on base) @ center) by:u.foot
}
";
    let plain = "top = shape {\n  part u = unit() |> move((1, 0, 0))\n}\n";
    let row = "top = shape {\n  part r = linear(count: 2, offset: (1, 0, 0)) of { unit() }\n}\n";
    for (src, root, pre) in [(seated, Some("base"), "u::"), (plain, None, "u::"), (row, None, "r::1__")] {
        let ir = compile(&format!("{UNIT}{src}"));
        let host = |p: &str| {
            let id = format!("{pre}{p}");
            ir.parts.iter().find(|n| n.id == id).expect("the part").attach_parent.clone()
        };
        let table = format!("{pre}turn_table");
        assert_eq!(host("lid").as_deref(), Some(table.as_str()), "{src}");
        assert_eq!(host("turn_table").as_deref(), root, "{src}");
        assert_eq!(host("arm").as_deref(), root, "{src}");
        let lid = format!("{pre}lid");
        assert!(
            ir.edges.iter().any(|e| e.kind == "attach" && e.child == lid && e.parent.as_ref() == Some(&table)),
            "{src}"
        );
    }
}

/// AF-74: a segment keeps its exact ends through a `fn`, a block, a name and an
/// argument, so the joint keeps its exact record.
#[test]
fn an_axis_through_a_fn_is_exact() {
    for to in [
        "axis(segment((0.1, -0.02, 0), (0.1, 0.02, 0)))",
        "axis(line(0.1))",
        "axis(ln)",
        "axis(block(0.1))",
        "axis(pick(line(0.1)))",
    ] {
        let ir = compile(&format!(
            "fn line(x: Scalar): Path = segment((x, -0.02, 0), (x, 0.02, 0))
fn block(x: Scalar): Path = {{
  let s = line(x)
  result s
}}
fn pick(p: Path): Path = p
d = shape {{
  param turn: angle in 0..1 = 0
  let ln = line(0.1)
  part wheel = cube(0.1)
  joint j = hinge wheel to:({to}) -> a = turn
}}
"
        ));
        let x = ir.joints[0].x.as_ref().unwrap_or_else(|| panic!("{to}: no exact record"));
        assert_eq!(x["axis"], serde_json::json!([["rat", "0"], ["rat", "1/25"], ["rat", "0"]]), "{to}");
        assert_eq!(x["pivot"], serde_json::json!([["rat", "1/10"], ["rat", "0"], ["rat", "0"]]), "{to}");
    }
}
