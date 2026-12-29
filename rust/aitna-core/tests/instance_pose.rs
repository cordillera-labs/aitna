//! AF-38: the pose of an instance, and the PATH ports of an instance. Each
//! expected number is the one the Python kernel gives.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::ir::AssetIR;

fn compile(src: &str) -> AssetIR {
    let prog = aitna_core::parse(src).expect("the source parses");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "top" => Some(body),
            _ => None,
        })
        .expect("shape top");
    compile_static("top", body, src, None, &BTreeMap::new(), &prog).expect("the source compiles")
}

/// `guide() |> <pose>`, a plate aligned to its pad, and a joint to its stroke.
fn unit(stroke: &str, pose: &str, kind: &str) -> AssetIR {
    compile(&format!(
        "guide = shape {{
  part car = cube(0.1) |> move((-0.3, 0, 0.1))
  anchor stroke = {stroke}
  anchor pad = (planar(normal: (0, 0, 1)) on car) @ center
}}
top = shape {{
  param run: ratio in 0..1 = 0.25
  part g = guide(){pose}
  part plate = cube(0.05) |> align(g.pad)
  joint ride = {kind} plate to:g.stroke -> s = run
}}
"
    ))
}

fn near(got: &[f64], want: [f64; 3], what: &str) {
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-12), "{what}: {got:?} for {want:?}");
}

/// The centre of a part's bounding box.
fn centre(ir: &AssetIR, id: &str) -> Vec<f64> {
    let part = ir.parts.iter().find(|p| p.id == id).unwrap();
    let m = aitna_core::realize::realize_value(&part.geo).unwrap().unwrap();
    (0..3)
        .map(|k| {
            let lo = m.pos.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
            let hi = m.pos.iter().map(|p| p[k]).fold(f64::MIN, f64::max);
            (lo + hi) / 2.0
        })
        .collect()
}

const SEGMENT: &str = "segment((-0.3, 0, 0.1), (0.3, 0, 0.1))";
const ALIGN: &str = " |> align(frame(origin: (0, 1, 0), normal: (0, 1, 0)))";

#[test]
fn a_slide_reads_the_segment_port_of_an_instance() {
    let ir = unit(SEGMENT, "", "slide");
    near(&ir.joints[0].pivot, [0.0, 0.0, 0.1], "pivot");
    near(&ir.joints[0].axis, [0.6, 0.0, 0.0], "axis");
    assert!((ir.joints[0].rest - 0.15).abs() < 1e-12, "a ratio is a fraction of the segment");
    let ir = unit(SEGMENT, " |> move((0, 1, 0))", "slide");
    near(&ir.joints[0].pivot, [0.0, 1.0, 0.1], "the segment rides the pose");
}

#[test]
fn a_travel_reads_the_segment_port_of_an_instance() {
    let ir = unit(SEGMENT, " |> move((0, 1, 0))", "travel");
    near(&ir.joints[0].pivot, [-0.15, 1.0, 0.1], "pivot");
    assert_eq!(ir.joints[0].path_pieces.as_ref().map(Vec::len), Some(1));
}

#[test]
fn a_travel_reads_the_arc_port_of_an_instance() {
    let ir = unit("arc((0, 0, 0), 0.5, 0, 2)", "", "travel");
    near(&ir.joints[0].pivot, [0.5 * 0.5f64.cos(), 0.5 * 0.5f64.sin(), 0.0], "pivot");
}

#[test]
fn an_aligned_instance_carries_its_parts_and_its_ports() {
    let ir = unit(SEGMENT, ALIGN, "slide");
    near(&centre(&ir, "g::car"), [0.3, 1.1, 0.0], "car");
    near(&centre(&ir, "plate"), [0.3, 1.15, 0.0], "plate");
    near(&ir.joints[0].pivot, [0.0, 1.1, 0.0], "pivot");
    near(&ir.joints[0].axis, [-0.6, 0.0, 0.0], "axis");
}

#[test]
fn a_rotation_of_an_instance_reads_its_pivot() {
    // each turn carries the car from x = -0.3 to the far side of its pivot
    for (pose, want) in [
        (" |> rotz(180°, about: (1, 0, 0))", [2.3, 0.0, 0.1]),
        (" |> rotz(180°, about: center)", [-0.3, 0.0, 0.1]),
        (" |> rotate(180°, frame(origin: (0, 1, 0), normal: (0, 0, 1)))", [0.3, 2.0, 0.1]),
        (" |> rotz(180°)", [0.3, 0.0, 0.1]),
    ] {
        near(&centre(&unit(SEGMENT, pose, "slide"), "g::car"), want, pose);
    }
}
