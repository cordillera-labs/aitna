//! A cut that ends at a corner between edges with no cut leaves a closed solid (AF-469).
//! `test_geo.py::test_bevel_ends` holds the same table, and Blender's cut gave the volumes.
//! The two kernels shape a corner a little differently, so the volumes are near and not equal.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};

/// A loft with flat walls through octagons: `(half width, z)` of each. The ribs of a steep part
/// turn by less than 40°, so a bevel cuts the ribs of the other parts alone.
fn cut(sections: &[(f64, f64)], op: &str) -> Mesh {
    let list: Vec<String> = sections.iter().map(|(a, z)| format!("oct({a}, {z})")).collect();
    let src = format!(
        "fn oct(a: Scalar, z: Scalar): Surface = polygon([(a - 0.3, -a), (a, 0.3 - a), \
         (a, a - 0.3), (a - 0.3, a), (0.3 - a, a), (-a, a - 0.3), (-a, 0.3 - a), (0.3 - a, -a)]) \
         |> move((0, 0, z))\nt = shape {{\n  part p = loft([{}], ruled: true) |> {op}\n}}\n",
        list.join(", ")
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let shape = prog.iter().find(|s| matches!(s.kind, StmtKind::Shape { .. })).unwrap();
    let StmtKind::Shape { body, .. } = &shape.kind else { unreachable!() };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    realize_value(&ir.parts[0].geo).unwrap().expect("a solid")
}

/// The directed edges with no partner: another triangle must walk each edge the other way.
fn open_edges(m: &Mesh) -> usize {
    let mut n: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *n.entry((a, b)).or_default() += 1;
            *n.entry((b, a)).or_default() -= 1;
        }
    }
    n.values().filter(|c| **c != 0).count()
}

#[test]
fn a_cut_that_ends_at_a_corner_leaves_a_closed_solid() {
    let bulge = &[(0.8, 0.0), (1.1, 0.5), (1.3, 2.0)][..];
    let hollow = &[(0.8, 0.0), (0.9, 0.5), (1.75, 2.0)][..];
    let steep = &[(0.9, 0.0), (1.1, 0.5), (1.15, 2.0)][..];
    let four = &[(0.8, 0.0), (1.1, 0.5), (1.3, 2.0), (1.4, 3.5)][..];
    let five = &[(0.8, 0.0), (1.1, 0.5), (1.3, 2.0), (1.1, 3.5), (0.8, 4.0)][..];
    let ops = ["bevel(0.03)", "bevel(0.001)", "bevel(0.12)", "bevel(0.03, segments: 3)", "round(0.03)"];
    let mut bad = Vec::new();
    for (sections, volumes) in [
        (bulge, [10.1098426, 10.1199883, 9.9610932, 10.1146997, 10.1152172]),
        (hollow, [11.9730518, 11.9816572, 11.8481648, 11.9772426, 11.977608]),
        (steep, [9.2300703, 9.2416539, 9.0630927, 9.2355491, 9.2362024]),
        (four, [20.775621, 20.7899832, 20.5634781, 20.7825763, 20.7832366]),
        (five, [20.2281529, 20.2399865, 20.049531, 20.2340737, 20.2344377]),
    ] {
        for (op, want) in ops.iter().zip(volumes) {
            let m = cut(sections, op);
            let (open, got) = (open_edges(&m), m.signed_volume());
            if open != 0 || (got - want).abs() > 3e-4 * want {
                bad.push(format!("{sections:?} {op}: {open} open edges, volume {got}, want {want}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
