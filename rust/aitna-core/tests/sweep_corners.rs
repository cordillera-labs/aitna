//! A sharp corner of the rail of a `sweep`, and the three forms of `corner:` (op-sem §3.6).
//! `test_geo.py::test_the_corners_of_a_sweep` holds the same volumes.
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use serde_json::Value;

const KNEE: &str = "(polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0)]))";

fn geo(part: &str) -> Result<Value, String> {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    Ok(compile_static("t", body, &src, None, &BTreeMap::new(), &prog)?.parts.remove(0).geo)
}

fn build(part: &str) -> Result<Mesh, String> {
    Ok(realize_value(&geo(part)?)?.expect("a solid"))
}

/// Does each directed edge have its opposite one time, after the rounding to f32?
fn watertight(m: &Mesh) -> bool {
    let at = |v: u32| m.pos[v as usize].map(|x| (x as f32 + 0.0).to_bits());
    let mut edges = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            *edges.entry((at(t[k]), at(t[(k + 1) % 3]))).or_insert(0) += 1;
        }
    }
    edges.iter().all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)) == Some(&1))
}

#[test]
fn a_bar_keeps_its_width_around_a_sharp_corner() {
    let legs = 1.2 * 0.16 * 0.16;
    let quarter = 12.0 * 0.5 * 0.08 * 0.08 * (TAU / 48.0).sin() * 0.16;
    for (corner, want) in [
        ("", legs),
        (", corner: miter", legs),
        (", corner: pivot", legs - 0.16 * 0.08 * 0.08 + quarter),
        (", corner: fillet(0.2)", (0.8 + 0.2 * PI / 2.0) * 0.16 * 0.16),
    ] {
        let m = build(&format!("sweep(quad(0.16, 0.16){corner}) along {KNEE}")).unwrap();
        assert!((m.signed_volume() / want - 1.0).abs() < 2e-3, "{corner}: {} and not {want}", m.signed_volume());
        assert!(watertight(&m), "{corner}");
    }
}

/// Each union of legs and wedges is closed: a hollow pipe, a law, a closed rail, a profile beside the
/// rail, a rail that crosses itself, and a corner in a plane through the origin.
#[test]
fn a_pivot_is_watertight() {
    for (bar, rail) in [
        ("annulus(0.05, 0.08)", "(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0)"),
        ("quad(0.1, 0.2), twist: { s -> tau * s / 4 }, scale: { s -> 1 - 0.5 * s }", "(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0), (0, 0.6, 0.4)"),
        ("quad(0.1, 0.2)", "(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0), (0, 0.6, 0), (0, 0, 0)"),
        ("quad(0.05, 0.05) |> move((0.05, 0, 0))", "(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0.2)"),
        ("disc(0.05)", "(0, 0, 0), (0.6, 0, 0), (0.3, 0.3, 0), (0.3, -0.3, 0)"),
        ("disc(0.113)", "(0, 0, 0), (0, 0, 0.5), (0, 0.2, 0.5), (0.5, 0.2, 0.5), (0.5, 0.7, 0.5)"),
    ] {
        let m = build(&format!("sweep({bar}, corner: pivot) along (polyline([{rail}]))")).unwrap();
        assert!(watertight(&m) && m.signed_volume() > 0.0, "{bar} along {rail}");
    }
}

#[test]
fn a_corner_that_does_not_fit_is_refused_with_a_repair() {
    for (sweep, text) in [
        ("sweep(quad(0.3, 0.3)) along (polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.1, 0)]))", "no room for the miter"),
        ("sweep(disc(0.05), corner: fillet(1.5)) along (polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0)]))", "does not fit at the corner (0.6, 0, 0)"),
        ("sweep(disc(0.05), corner: fillet(0)) along (polyline([(0, 0, 0), (0.6, 0, 0), (0.6, 0.6, 0)]))", "must be more than 0"),
        ("sweep(disc(0.05), corner: pivot) along (polyline([(0, 0, 0), (0.6, 0, 0), (0.1, 0, 0)]))", "turns back on itself"),
        ("sweep(disc(0.05), corner: pivot) along edges(cube(1))", "no `corner:`"),
    ] {
        let got = build(sweep).err().unwrap_or_else(|| panic!("{sweep} builds"));
        assert!(got.contains(text), "{got}");
    }
}

/// The wire names the corners, so a curve without its pieces is no row of corners.
#[test]
fn the_wire_has_the_corners_of_the_rail() {
    for (sweep, want) in [
        (format!("sweep(disc(0.05)) along {KNEE}"), vec![1]),
        ("sweep(disc(0.05)) along rect(1, 1)".into(), vec![0, 1, 2, 3]),
        ("sweep(disc(0.05)) along (catmull([(0, 0, 0), (1, 0, 0), (1, 1, 0)]))".into(), vec![]),
        (format!("sweep(disc(0.05), corner: fillet(0.2)) along {KNEE}"), vec![]),
    ] {
        let node = geo(&sweep).unwrap();
        let got = node["corners"].as_array().map_or(vec![], |c| c.iter().map(|c| c[0].as_u64().unwrap()).collect());
        assert_eq!(got, want, "{node}");
        assert!(node.get("pivot").is_none());
    }
}
