//! AF-360: `Ratio` and `ratio` are one kind in each place, for the checker and the build. The
//! Python twin is `test_one_spelling_of_a_sort` (`aitna/bpy/test_eval.py`).

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;

const PLACES: &[(&str, &str)] = &[
    (
        "param",
        "  param out: KIND in 0..1 = 0.5\n JOINT -> s = out\n",
    ),
    ("let", "  let out: KIND = 0.5\n JOINT -> s = out\n"),
    (
        "let in an expression",
        "  param d: ratio in 0..1 = 0.5\n  let out: KIND = 0.5\n JOINT -> s = out * d\n",
    ),
    ("dof", " JOINT -> s: KIND in 0..1 rest: 0.5\n"),
    (
        "fn result",
        "  fn f(x: ratio): KIND = x\n JOINT -> s = f(0.5)\n",
    ),
    (
        "fn argument",
        "  fn f(x: KIND): KIND = x\n  let out = f(0.5)\n JOINT -> s = out\n",
    ),
];
const JOINTS: &[(&str, &str)] = &[
    (
        "slide",
        "  joint j = slide seg to:(segment((0, 0, 0), (0, 0, 0.13)))",
    ),
    (
        "travel",
        "  joint j = travel seg to:(polyline([(0, 0, 0), (0, 3, 0)]))",
    ),
    (
        "hinge",
        "  joint j = hinge seg to:(pivot((0, 0, 0), about: (0, 0, 1)))",
    ),
];

/// The codes of the checker, and the joint on the wire.
fn read(src: &str) -> (Vec<String>, serde_json::Value) {
    let prog = aitna_core::parse(src).expect("the source parses");
    let mut codes: Vec<String> = aitna_core::sem::check(&prog)
        .into_iter()
        .map(|d| d.code.to_string())
        .collect();
    codes.sort();
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "t" => Some(body),
            _ => None,
        })
        .expect("shape t");
    let ir = aitna_core::compile::compile_static("t", body, src, None, &BTreeMap::new(), &prog)
        .expect("the source compiles");
    let mut joint = serde_json::to_value(&ir.joints).unwrap();
    joint[0].as_object_mut().unwrap().remove("source_ref");
    (codes, joint)
}

fn rest(joint: &serde_json::Value) -> f64 {
    joint[0]["rest"].as_f64().expect("a rest value")
}

#[test]
fn one_spelling_of_a_kind() {
    for (place, body) in PLACES {
        for (jk, joint) in JOINTS {
            for kind in ["ratio", "distance", "length", "angle", "count", "scale"] {
                let src = format!(
                    "t = shape {{\n  part seg = cube(0.1)\n{}}}\n",
                    body.replace(" JOINT", joint)
                );
                let upper = kind[..1].to_uppercase() + &kind[1..];
                assert_eq!(
                    read(&src.replace("KIND", kind)),
                    read(&src.replace("KIND", &upper)),
                    "{kind} in a {place} of a {jk}"
                );
            }
        }
    }
}

#[test]
fn the_result_kind_of_a_fn_decides_the_units() {
    let slide = JOINTS[0].1;
    let src = format!("fn f(x: ratio): Ratio = x\nt = shape {{\n  part seg = cube(0.1)\n{slide} -> s = f(0.5)\n}}\n");
    let (codes, joint) = read(&src);
    assert!(!codes.iter().any(|c| c == "W-DOF-UNITS"), "{codes:?}");
    assert!((rest(&joint) - 0.065).abs() < 1e-12, "{joint}");
    // a length over a bare radius is an angle, so a hinge does not refuse it
    let hinge = JOINTS[2].1;
    let src = format!("t = shape {{\n  part seg = cube(0.1)\n  fn rope(x: ratio): distance = x\n{hinge} -> a = rope(0.5) / 0.028\n}}\n");
    assert!(!read(&src).0.iter().any(|c| c == "E-DOF"));
}

#[test]
fn one_spelling_of_a_value_sort() {
    for (a, b) in [
        ("Solid", "solid"),
        ("Path", "path"),
        ("Material", "material"),
        ("Bool", "bool"),
    ] {
        let codes = |w: &str| {
            read_codes(&format!(
                "t = shape {{\n  let r: {w} = 3\n  part p = cube(1)\n}}\n"
            ))
        };
        assert_eq!(codes(a), codes(b), "{a}");
    }
}

fn read_codes(src: &str) -> Vec<String> {
    let prog = aitna_core::parse(src).expect("the source parses");
    aitna_core::sem::check(&prog)
        .into_iter()
        .map(|d| d.code.to_string())
        .collect()
}
