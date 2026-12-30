//! The `animate` line of a unit moves each copy of the unit, at each depth, and no other
//! joint (AF-416). `eval/programs/nested_motion_probe.aitna` holds the same cases against
//! the reference.

use std::collections::BTreeMap;

use serde_json::Value;

const UNIT: &str = "u = shape {
  part b = cube(0.1)
  part a = cube(0.1) |> move((0, 0, 0.11))
  joint j = spin a to:(axis((0, 0, 1))) -> t: angle in 0..tau rest: 0
  animate j loop period: 2
}
";

/// The nodes that a clip of the GLB turns or moves, each with the count of its keys.
fn moved(src: &str, overlays: &str) -> BTreeMap<String, u64> {
    let out = aitna_wasm::realize_glb_with_overlays(
        src, "s.aitna", "", overlays, None, None, None, None,
    );
    let b = out.glb();
    assert!(b.len() > 20, "{src}\n{}", out.review());
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let mut found = BTreeMap::new();
    for a in doc["animations"].as_array().into_iter().flatten() {
        for c in a["channels"].as_array().unwrap() {
            let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
            let keys = &doc["accessors"][s["output"].as_u64().unwrap() as usize]["count"];
            let node = c["target"]["node"].as_u64().unwrap() as usize;
            let name = doc["nodes"][node]["name"].as_str().unwrap().to_string();
            if c["target"]["path"] == "rotation" {
                found.insert(name, keys.as_u64().unwrap());
            }
        }
    }
    found
}

fn names(src: &str) -> Vec<String> {
    moved(src, "{}").into_keys().collect()
}

#[test]
fn a_unit_keeps_its_motion_at_each_depth() {
    let two = format!("{UNIT}m = shape {{ part p = u() }}\n");
    assert_eq!(names(&two), ["p::j"]);
    let three = format!("{two}n = shape {{ part q = m() }}\n");
    assert_eq!(names(&three), ["q::p::j"]);
    let four = format!("{three}o = shape {{ part r = n() |> scale(2) }}\n");
    assert_eq!(names(&four), ["r::q::p::j"]);
}

#[test]
fn each_copy_of_a_unit_moves() {
    let src = format!(
        "{UNIT}m = shape {{
  part l = u()
  part r = u() |> move((1, 0, 0))
}}
s = shape {{ part row = linear(count: 2, offset: (0, 1, 0)) of {{ m() }} }}
"
    );
    assert_eq!(names(&src), ["row::0__l::j", "row::0__r::j", "row::1__l::j", "row::1__r::j"]);
}

/// The unit comes from a module that another module imports, and its curve is there too.
#[test]
fn a_unit_of_an_imported_module_keeps_its_motion() {
    let unit = format!("let soft: Ease = sine.inOut\n{}", UNIT.replace("loop", "loop ease: soft"));
    let kit = "import \"unit\" as deep\nm = shape { part p = deep.u() }\n";
    let files = serde_json::json!({ "unit.aitna": unit, "kit.aitna": kit }).to_string();
    let src = "import \"kit\" as kit\ns = shape { part q = kit.m() }\n";
    let found = moved(src, &files);
    assert_eq!(found.keys().collect::<Vec<_>>(), ["q::p::j"], "{found:?}");
}

#[test]
fn a_unit_that_a_choice_picks_moves() {
    let src = |pick: &str| {
        format!(
            "{UNIT}still = shape {{ part a = cube(0.1) }}
m = shape {{
  param x: Shape in <u, still> = {pick}
  part p = x()
}}
s = shape {{ part q = m() }}
"
        )
    };
    assert_eq!(names(&src("u")), ["q::p::j"]);
    assert_eq!(names(&src("still")), Vec::<String>::new());
}

/// A joint in the middle that a param of the outer shape drives has the motion of that param.
/// With a constant nothing drives it, and it has its own line. The unit on it moves in both.
#[test]
fn a_driven_joint_in_the_middle_keeps_its_driver() {
    let src = |lean: &str| {
        format!(
            "{UNIT}m = shape {{
  param lean: angle in 0..1 = 0
  part post = cube(0.1) |> move((0, 0, -0.2))
  part p = u()
  joint tilt = hinge p to:(axis((1, 0, 0))) -> k = lean
  animate tilt loop period: 1
}}
s = shape {{
  param sway: angle in 0..1 = 0
  part q = m(lean: {lean})
}}
"
        )
    };
    assert_eq!(names(&src("sway")), ["q::p::j"]);
    assert_eq!(names(&src("0.5")), ["q::p::j", "q::tilt"]);
}

/// The old search took each joint whose name has the same end. A `spin` turns by itself, so
/// the still unit has a hinge.
#[test]
fn a_unit_with_no_line_stands_still() {
    let still = UNIT
        .replace("u = shape", "w = shape")
        .replace("spin", "hinge")
        .replace("  animate j loop period: 2\n", "");
    let src = format!(
        "{UNIT}{still}s = shape {{\n  part q = u()\n  part r = w() |> move((1, 0, 0))\n}}\n"
    );
    assert_eq!(names(&src), ["q::j"]);
}
