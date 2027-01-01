//! Stated numbers for the small programs of the conformance set.
//!
//! A comparison of two kernels is blind to a defect that both have. So where a program has a number that geometry
//! gives without a kernel, that number stands here. Each one is calculated below, and none comes from a build.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};

/// The parts of `aitna/eval/programs/<name>.aitna`, by name.
fn parts(name: &str) -> BTreeMap<String, Mesh> {
    let path = format!("{}/../../aitna/eval/programs/{name}.aitna", env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[prog.len() - 1].kind else { panic!("a shape") };
    let ir = compile_static(name, body, &src, None, &BTreeMap::new(), &prog).expect("it compiles");
    ir.parts.iter().filter_map(|p| Some((p.id.clone(), realize_value(&p.geo).expect("it builds")?))).collect()
}

/// The area of a disc of radius `r`: a polygon with 48 sides.
fn disc(r: f64) -> f64 {
    24.0 * r * r * (std::f64::consts::TAU / 48.0).sin()
}

/// AF-311: a drum of radius 0.1 and height 0.2, and an arm of 0.1 by 0.16 that ends at x = 0.15. The arm leaves the drum
/// at the corners of the polygon at 30°, so the drum fills eight whole steps of the arm.
fn arm_and_drum() -> f64 {
    let at = |k: i32| (f64::from(k) * std::f64::consts::TAU / 48.0).sin_cos();
    let filled: f64 = (-4..4).map(|k| (at(k + 1).0 - at(k).0) * (at(k).1 + at(k + 1).1) / 2.0 * 0.01).sum();
    disc(0.1) * 0.2 + (0.15 * 0.1 - filled) * 0.16
}

/// What a bevel of width `w` takes from the four edges of an end face of `a` by `b`.
fn framed(a: f64, b: f64, w: f64) -> f64 {
    (a + b) * w * w - 4.0 * w * w * w / 3.0
}

/// A cone with its tip cut off, `h` high, from a disc of radius `a` to one of radius `b`.
fn frustum(a: f64, b: f64, h: f64) -> f64 {
    h / 3.0 * (disc(a) + disc(b) + (disc(a) * disc(b)).sqrt())
}

/// How far a cut of width `w` moves a corner of the polygon: the width is on a side of it.
fn corner(w: f64) -> f64 {
    w / (std::f64::consts::PI / 48.0).cos()
}

#[test]
fn the_volumes_are_those_of_geometry() {
    for (program, part, want) in [
        // AF-393: a plate with a bore, less four chamfers of 0.8 mm on its long edges
        ("edges_beside_bore_probe", "block", 0.06 * 0.04 * 0.03 - disc(0.004) * 0.03 - 4.0 * 0.0008 * 0.0008 / 2.0 * 0.06),
        ("flat_faces_only_probe", "p", arm_and_drum() - framed(0.1, 0.16, 0.008)),
        // AF-311: a cut round one side of a block and round both rims of its bore, and one round both rims of a drum
        (
            "whole_wall_probe",
            "bored",
            0.4 * 0.4 * 0.4 - disc(0.1) * 0.36 - 2.0 * frustum(0.1, 0.1 + corner(0.02), 0.02) - framed(0.4, 0.4, 0.02),
        ),
        ("whole_wall_probe", "capped", disc(0.1) * 0.18 + 2.0 * frustum(0.1, 0.1 - corner(0.01), 0.01)),
        ("soft_offset_probe", "zero", 0.4 * 0.4 * 0.4),
        // the cube, and the two ends of the rod that stand out of it
        ("soft_weld_probe", "zero", 0.4 * 0.4 * 0.4 + disc(0.15) * 0.3),
    ] {
        let got = parts(program)[part].signed_volume();
        assert!((got - want).abs() < 1e-6 * want, "{program}, {part}: volume {got}, want {want}");
    }
}

#[test]
fn a_cut_keeps_its_width_past_the_facets_of_a_curve() {
    // AF-310: the flat face is a chord at 0.06 of a circle of 0.1, so it ends at 0.08. The cut takes 0.015 of it. The wall
    // is a polygon, and that moves the edge by less than 0.0003. A cut that stops at a facet leaves 0.0679.
    let cut = &parts("cut_past_facets_probe")["p"];
    let edge = cut.pos.iter().filter(|p| (p[0] - 0.06).abs() < 1e-6).map(|p| p[1].abs()).fold(0.0, f64::max);
    assert!((edge - 0.065).abs() < 3e-4, "the flat face ends at {edge}");
}

#[test]
fn a_layout_of_no_copies_makes_no_part() {
    let made = parts("no_copies_on_face_probe");
    assert_eq!(made.keys().collect::<Vec<_>>(), ["p"], "AF-459");
}

/// The least and the greatest corner of the box round a part.
fn bounds(m: &Mesh) -> [[f64; 3]; 2] {
    [f64::min as fn(f64, f64) -> f64, f64::max].map(|pick| [0, 1, 2].map(|k| m.pos.iter().map(|p| p[k]).reduce(pick).unwrap()))
}

#[test]
fn a_mounted_part_is_where_geometry_puts_it() {
    // each kind stands with its own foot on the drum, whose top is at 0.1
    let made = parts("two_kinds_on_a_ring_probe");
    let pads: Vec<_> = made.iter().filter(|(name, _)| name.starts_with("pads")).collect();
    assert_eq!(pads.len(), 4, "{:?}", made.keys());
    for (name, pad) in pads {
        assert!((bounds(pad)[0][2] - 0.1).abs() < 1e-6, "{name}: {:?}", bounds(pad));
    }
    // a turn about its own middle leaves the middle of a box in its place
    let still = bounds(&parts("turn_about_own_middle_probe")["still"]);
    for (k, want) in [0.1, 0.05, 0.05].into_iter().enumerate() {
        let got = (still[0][k] + still[1][k]) / 2.0;
        assert!((got - want).abs() < 1e-6, "axis {k}: the middle is at {got}, want {want}");
    }
    // the pipe has a mirror plane at x = 0, and its middle and the housing are in that plane
    let housing = bounds(&parts("mount_on_elbow_probe")["housing"]);
    assert!((housing[0][0] + housing[1][0]).abs() < 1e-6, "{housing:?}");
}
