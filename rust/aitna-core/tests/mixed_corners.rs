//! A `round` fills the inside edges first and then rounds the outside edges, also where they meet on
//! flat faces (DECISIONS): the front of a step, and a tower on a plate. Both forms are parts of a
//! torus. `test_geo.py::test_mixed_corners` holds the same table.
use std::collections::{BTreeMap, HashMap};

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use aitna_core::review::{review, Options, Tier};

/// The mesh of the part, and its `W-CUT-…` messages.
fn build(part: &str) -> (Mesh, Vec<String>) {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let said = review(&ir, body, Tier::Standard, &[], None, Options::default());
    let said = said.advisories.into_iter().filter(|a| a.code.starts_with("W-CUT")).map(|a| a.code + " " + &a.msg);
    (realize_value(&ir.parts[0].geo).unwrap().expect("a solid"), said.collect())
}

/// The largest angle, in degrees, between two triangles that share an edge. A triangle with a
/// height below 0.02 mm does not count: its normal is the rounding of its points. The mesh must be
/// closed.
fn largest_turn(m: &Mesh) -> f64 {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let norm = |a: [f64; 3]| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let mut side: HashMap<(u32, u32), usize> = HashMap::new();
    let mut normals: Vec<Option<[f64; 3]>> = Vec::new();
    for (i, t) in m.tris.iter().enumerate() {
        let [a, b, c] = t.map(|v| m.pos[v as usize]);
        let (u, w) = (sub(b, a), sub(c, a));
        let n = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let long = norm(u).max(norm(w)).max(norm(sub(c, b)));
        normals.push((norm(n) > 2e-5 * long).then(|| n.map(|x| x / norm(n))));
        for k in 0..3 {
            assert!(side.insert((t[k], t[(k + 1) % 3]), i).is_none(), "an edge with three faces");
        }
    }
    let mut most: f64 = 0.0;
    for (e, &i) in &side {
        let j = *side.get(&(e.1, e.0)).expect("a closed mesh");
        if let (Some(a), Some(b)) = (normals[i], normals[j]) {
            most = most.max((a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0).acos().to_degrees());
        }
    }
    most
}

/// The step ends at a front face: one inside edge and two outside ones.
const STEP: &str = "(box((-0.1, -0.1, -0.1), (0.1, 0, 0)) ∪ box((-0.1, -0.1, -0.01), (0, 0, 0.1)))";
/// The edge of a tower stands on a plate: two inside edges and one outside.
const TOWER: &str = "(box((-0.1, -0.1, -0.1), (0.1, 0.1, 0)) ∪ box((-0.1, -0.1, -0.01), (0, 0, 0.1)))";
/// The step has a riser that leans, so its inside edge has an angle of 61° and not of 90°.
const SLOPE: &str = "(polygon([(-0.1, -0.1), (0.1, -0.1), (0.1, 0), (0.01, 0), (-0.04, 0.09), (-0.1, 0.09)]) |> extrude(0.12))";
/// A tower with four other angles between its walls.
const WEDGE: &str = "(box((-0.1, -0.1, -0.1), (0.1, 0.1, 0)) ∪ (polygon([(0, 0), (-0.08, 0), (-0.08, -0.05), (-0.02, -0.07)]) |> extrude(0.1)))";

/// The surface was compared with a ball that closes and then opens the solid, on a grid of 0.65 mm: it
/// is within the chord of the arcs. The largest edge was 38° at the first two, and more at the last one.
#[test]
fn a_round_fills_first_where_inside_and_outside_edges_meet() {
    let mut bad = Vec::new();
    for (solid, radius, want, most) in [
        (STEP, 0.012, 0.00293585, 23.0),
        (SLOPE, 0.012, 0.00325465, 30.0),
        (TOWER, 0.012, 0.00492299, 29.0),
        (WEDGE, 0.006, 0.00441044, 38.0),
    ] {
        for part in [format!("{solid} |> round({radius})"), format!("{solid} |> round(edges({solid}), radius: {radius})")] {
            let (m, said) = build(&part);
            let (got, turn) = (m.signed_volume(), largest_turn(&m));
            if !said.is_empty() || (got - want).abs() > 2e-5 * want || turn > most {
                bad.push(format!("{part}: {said:?}, volume {got}, want {want}, an edge of {turn}°"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The front of the step has an arc of two radii round the axis of the fill, and no sharp inner
/// corner. The foot of the tower has an arc of one radius round its edge.
#[test]
fn the_outline_of_a_mixed_corner_is_an_arc() {
    for (solid, flat, axis, far) in [(STEP, 1, [0.012, 0.0, 0.012], 0.024), (TOWER, 2, [0.0; 3], 0.012)] {
        let (m, _) = build(&format!("{solid} |> round(0.012)"));
        // the points of the face y = 0 or z = 0 that are not on a straight part of its outline
        let arc: Vec<f64> = m
            .pos
            .iter()
            .filter(|p| p[flat].abs() < 1e-9)
            .map(|p| (0..3).filter(|k| *k != flat).map(|k| (p[k] - axis[k]).powi(2)).sum::<f64>().sqrt())
            .filter(|d| *d < 0.03)
            .collect();
        assert!(arc.len() >= 5 && arc.iter().all(|d| (d - far).abs() < 1e-7), "{solid}: {arc:?}");
    }
}

/// A `bevel` has no ball, so its corner keeps the old form.
#[test]
fn a_bevel_keeps_its_corner() {
    for solid in [STEP, TOWER] {
        let (m, said) = build(&format!("{solid} |> bevel(0.012)"));
        assert!(said.is_empty() && largest_turn(&m) > 44.0, "{solid}: {said:?}");
    }
}
