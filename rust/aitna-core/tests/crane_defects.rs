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
