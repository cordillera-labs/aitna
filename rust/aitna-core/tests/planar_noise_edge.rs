//! A 2-D boolean must not leave a noise edge in its contour.
//!
//! `sector(0.46, 0°, 70°) ∖ disc(0.126)` turned 240° puts a disc vertex on the
//! sector edge. The f32 clipper split that vertex into two points 9.5e-7 apart.
//! The global clamp of `bevel` reads every boundary edge, so that edge clamped
//! the bevel width to 3e-7 and the arc kept its sharp rim (r = 0.46). Every other
//! turn bevelled to r = 0.4545. RESEARCH, "A noise edge in a 2-D boolean".

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

/// The vertex count of the leaf, and the largest radius of a vertex on z = 0.
fn leaf(turn: u32) -> (usize, f64) {
    let src = format!(
        "leaf = shape {{\n  let profile: Surface = sector(0.46, deg(0), deg(70)) ∖ disc(0.126)\n  \
         let lf: Solid = profile |> extrude(0.05) |> bevel(0.012)\n  part p = lf |> rotz(deg({turn}))\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "leaf" => Some(body.clone()),
            _ => None,
        })
        .expect("shape leaf");
    let ir = compile_static("leaf", &body, &src, Some("leaf.aitna"), &BTreeMap::new(), &prog)
        .expect("leaf must compile");
    let part = ir.parts.iter().find(|p| p.id == "p").expect("part p");
    let m = aitna_core::realize::realize_value(&part.geo)
        .expect("realize")
        .expect("a mesh");
    let flat = m
        .pos
        .iter()
        .filter(|p| p[2].abs() < 1e-9)
        .map(|p| p[0].hypot(p[1]))
        .fold(0.0, f64::max);
    (m.pos.len(), flat)
}

#[test]
fn a_turned_leaf_bevels_like_the_unturned_leaf() {
    let (n0, r0) = leaf(0);
    assert!(r0 < 0.455, "the unturned flat reaches r = {r0}");
    for turn in [60, 120, 180, 240, 300] {
        let (n, r) = leaf(turn);
        assert_eq!(n, n0, "turn {turn}: vertex count");
        assert!(r < 0.455, "turn {turn}: the bottom flat reaches r = {r}, not 0.4545");
    }
}
