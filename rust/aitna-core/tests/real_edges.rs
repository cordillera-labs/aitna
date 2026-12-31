//! `edges(s)` names the edges of the shape, and never a line between two facets of a curved wall
//! (AF-490). `test_geo.py::test_real_edges` holds the same tables.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};

fn build(part: &str) -> Result<Mesh, String> {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    realize_value(&ir.parts[0].geo).map(|m| m.expect("a mesh"))
}

/// How many tubes a sweep along the edges makes: one for each path that they join into.
fn paths(solid: &str) -> usize {
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    let m = build(&format!("sweep(disc(0.0005)) along edges({solid})")).unwrap();
    let mut up: Vec<u32> = (0..m.pos.len() as u32).collect();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2])] {
            let (a, b) = (root(&mut up, a), root(&mut up, b));
            up[a as usize] = b;
        }
    }
    m.tris.iter().map(|t| root(&mut up, t[0])).collect::<std::collections::BTreeSet<_>>().len()
}

/// The rim of a cylinder is one path. No edge here branches: the split of a branch into paths is not
/// the same in the two kernels.
#[test]
fn an_edge_set_holds_no_line_between_two_facets() {
    for (solid, want) in [
        ("cyl(0.1, 0.2)", 2),
        ("cone(0.1, 0.3)", 1),
        ("(cyl(0.1, 0.36) ∪ (cyl(0.05, 0.26) |> rotate(deg(90), (0, 1, 0)) |> move((0.13, 0.044, 0))))", 4),
        ("(sphere(0.1178) ∖ (sphere(0.0956) |> move((-0.071, -0.0261, 0.0298))))", 1),
        ("(quad(1, 0.6) |> round(0.1) |> extrude(0.05))", 2),
    ] {
        assert_eq!(paths(solid), want, "{solid}");
    }
}

/// Where each edge turns by more than 40°, the cut of `edges(s)` is the cut with no selector.
#[test]
fn a_cut_of_all_edges_is_the_cut_with_no_selector() {
    for solid in ["cyl(0.1, 0.2)", "cube(0.4) ∖ cyl(0.1, 3)", "(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0))))"] {
        let cut = |cut: String| build(&format!("({solid}) |> {cut}")).unwrap();
        let (a, b) = (cut(format!("round(edges({solid}), radius: 0.004)")), cut("round(0.004)".into()));
        assert_eq!(a.tris.len(), b.tris.len(), "{solid}");
        assert!((a.signed_volume() - b.signed_volume()).abs() < 1e-9, "{solid}");
    }
}

/// A solid that is smooth all round has no edge, and says so.
#[test]
fn a_solid_with_no_edge_speaks() {
    let said = build("sweep(disc(0.01)) along edges(cube(1) |> round(0.1))").unwrap_err();
    assert!(said.starts_with("E-ARG: `edges(s)` names no edge") && said.contains("circle(1)"), "{said}");
}
