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
        None, None, None,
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

/// The clips of the GLB: `node.path` → the values of its keys. The review comes second.
fn tracks(src: &str, overlays: &str) -> (BTreeMap<String, Vec<f32>>, String) {
    let out = aitna_wasm::realize_glb_with_overlays(
        src, "s.aitna", "", overlays, None, None, None, None,
        None, None, None,
    );
    let b = out.glb();
    assert!(b.len() > 20, "{src}\n{}", out.review());
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let bin = &b[28 + n..];
    let mut found = BTreeMap::new();
    for a in doc["animations"].as_array().into_iter().flatten() {
        for c in a["channels"].as_array().unwrap() {
            let s = &a["samplers"][c["sampler"].as_u64().unwrap() as usize];
            let acc = &doc["accessors"][s["output"].as_u64().unwrap() as usize];
            let wide = match acc["type"].as_str().unwrap() {
                "SCALAR" => 1,
                "VEC3" => 3,
                _ => 4,
            };
            let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
            let at = view["byteOffset"].as_u64().unwrap_or(0) + acc["byteOffset"].as_u64().unwrap_or(0);
            let count = acc["count"].as_u64().unwrap() as usize * wide;
            let bytes = &bin[at as usize..][..4 * count];
            let values = bytes.chunks(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
            let node = c["target"]["node"].as_u64().unwrap() as usize;
            let name = doc["nodes"][node]["name"].as_str().unwrap();
            found.insert(format!("{name}.{}", c["target"]["path"].as_str().unwrap()), values);
        }
    }
    (found, out.review())
}

fn keys(src: &str) -> Vec<String> {
    tracks(src, "{}").0.into_keys().collect()
}

/// `reach` has a default that reads the param.
const GUN: &str = "gun = shape {
  param flex: ratio in 0..1 = 0
  param reach: ratio in 0..1 = 1 - flex
  part barrel = cyl(0.03, 0.2) |> move((0, 0, 0.5 * flex))
  part rod = cyl(0.01, 0.1) |> move((0.1, 0, 0.5 * reach))
  animate flex pingpong period: 2
}
";

/// A param that the unit animates itself (AF-448): a copy moves as the unit alone does.
#[test]
fn a_copy_keeps_the_param_that_its_shape_animates() {
    let alone = tracks(GUN, "{}").0;
    assert_eq!(alone.len(), 2);
    let src = format!("{GUN}pod = shape {{ part g = gun() }}\ns = shape {{ part q = pod() }}\n");
    let copy = tracks(&src, "{}").0;
    let as_copy: BTreeMap<String, Vec<f32>> =
        alone.into_iter().map(|(k, v)| (format!("q__g__{k}"), v)).collect();
    assert_eq!(copy, as_copy);
}

#[test]
fn each_copy_in_a_layout_or_a_let_moves() {
    let src = format!(
        "{GUN}let g = gun()
s = shape {{
  part row = linear(count: 2, offset: (0, 1, 0)) of {{ gun() }}
  part one = g |> move((1, 0, 0))
}}
"
    );
    let want = ["one__barrel", "one__rod", "row__0__barrel", "row__0__rod", "row__1__barrel", "row__1__rod"];
    assert_eq!(keys(&src), want.map(|p| format!("{p}__motion.translation")));
}

/// The call owns a param that it gives: a constant stands still, and a param of the outer
/// shape moves the copy with its own line.
#[test]
fn a_value_from_the_call_stops_the_line_of_the_shape() {
    let src = |arg: &str, line: &str| {
        format!("{GUN}s = shape {{\n  param q: ratio in 0..1 = 0\n  part a = gun({arg})\n  part b = cube(0.1 + 0 * q)\n  {line}\n}}\n")
    };
    assert_eq!(keys(&src("flex: 0.5", "")), Vec::<String>::new());
    assert_eq!(keys(&src("flex: q", "")), Vec::<String>::new());
    let host = &tracks(&src("flex: q", "animate q loop period: 2"), "{}").0;
    let own = &tracks(&src("", ""), "{}").0;
    let barrel = "a__barrel__motion.translation";
    assert_ne!(host[barrel], own[barrel], "a loop is no pingpong");
}

#[test]
fn a_copy_keeps_a_joint_that_its_param_drives() {
    let src = "wing = shape {
  param open: ratio in 0..1 = 0
  let swing: angle = open * 90°
  part root = cube(0.1)
  part flap = cube(0.1) |> move((0, 0, 0.11))
  joint h = hinge flap to:(axis((0, 1, 0))) -> a = swing
  animate open pingpong period: 2
}
s = shape { part pair = mirror(axis: x) of { wing() |> move((0.5, 0, 0)) } }
";
    assert_eq!(names(src), ["pair::0__h", "pair::1__h"]);
}

/// A size of a copy is morph targets, and a material of a copy has the row of a material.
#[test]
fn a_size_and_a_material_of_a_copy_are_not_lost() {
    let size = "m = shape {
  param flex: ratio in 0..1 = 0
  part belly = cyl(0.03 + 0.01 * flex, 0.2)
  animate flex pingpong period: 2
}
s = shape { part a = m() }
";
    assert_eq!(keys(size), ["a__belly.weights"]);
    let lamp = "lamp = shape {
  param glow: ratio in 0..1 = 0
  let light: Material = material(emission: (1, 0, 0), emission_strength: 1 + glow)
  part bulb = cube(0.1)
  finish bulb with: light
  animate glow loop period: 1
}
s = shape { part a = lamp() }
";
    let review = tracks(lamp, "{}").1;
    assert!(review.contains("W-ANIM-MATERIAL") && review.contains("lamp.glow"), "{review}");
}

/// Two files can have a shape of one name. Each one keeps its own line.
#[test]
fn two_shapes_of_one_name_have_two_clocks() {
    let files = serde_json::json!({ "arms.aitna": GUN }).to_string();
    let own = GUN.replace("0.5 * flex", "0.2 * flex").replace("pingpong", "loop");
    let src = format!("import \"arms\" as arms\n{own}s = shape {{\n  part a = arms.gun()\n  part b = gun()\n}}\n");
    let found = tracks(&src, &files).0;
    let top = |k: &str| {
        let t: &Vec<f32> = &found[&format!("{k}__barrel__motion.translation")];
        t.iter().copied().fold(f32::MIN, f32::max) - t.iter().copied().fold(f32::MAX, f32::min)
    };
    assert!((top("a") - 0.5).abs() < 1e-6, "{}", top("a"));
    assert!((top("b") - 0.2).abs() < 1e-6, "{}", top("b"));
}

/// A value that an imported file makes from its shapes is an instance, as a call from here is
/// (AF-451). `span` is another number in the module.
#[test]
fn a_ready_made_instance_of_a_module_keeps_its_rig_and_its_names() {
    let kit = format!(
        "import \"inner\" as deep\n{UNIT}let span = 0.5\nlet one = u() |> move((span, 0, 0))\n\
         let row = linear(count: 2, offset: (0, span, 0)) of {{ u }}\nlet far = deep.one |> move((0, 0, 1))\n"
    );
    let inner = format!("{UNIT}let one = u()\n");
    let overlays = serde_json::json!({ "kit.aitna": kit, "inner.aitna": inner }).to_string();
    let of = |value: &str| {
        let src = format!("import \"kit\" as kit\nlet span = 9\ns = shape {{\n  part c = {value}\n}}\n");
        moved(&src, &overlays).into_keys().collect::<Vec<_>>()
    };
    assert_eq!(of("kit.one"), ["c::j"]);
    assert_eq!(of("kit.far"), ["c::j"]);
    assert_eq!(of("kit.row"), ["c::0__j", "c::1__j"]);
    assert_eq!(of("linear(count: 2, offset: (0, 0, 1)) of { kit.one }"), ["c::0__j", "c::1__j"]);
    assert_eq!(of("linear(count: 2, offset: (0, 0, 1)) of { kit.row }").len(), 4);

    let place = |value: &str| {
        let src = format!("import \"kit\" as kit\nlet span = 9\ns = shape {{\n  part c = {value}\n}}\n");
        let wire = aitna_wasm::ir_wire(&src, "s.aitna", "", &overlays).expect("a compile");
        serde_json::from_str::<Value>(&wire).unwrap()["asset"]["joints"][0]["pivot"].clone()
    };
    assert_eq!(place("kit.one"), place("kit.u() |> move((0.5, 0, 0))"));
}

/// The editor builds a design with the value that a clock has on screen. The clock stays a
/// channel of that build and of its export (AF-450).
#[test]
fn a_clock_with_a_value_is_still_a_channel() {
    let src = "u = shape {\n  param q: ratio in 0..1 = 0.25\n  part a = cube(0.1) |> move((0, 0, q))\n  animate q pingpong period: 2\n}\n\
               s = shape {\n  part c = u()\n}\n";
    let copies = |params: &str| {
        let wire = aitna_wasm::ir_wire(src, "s.aitna", params, "{}").expect("a compile");
        serde_json::from_str::<Value>(&wire).unwrap()["copies"].clone()
    };
    let rest = copies("{}");
    assert_eq!(rest["channels"][0]["name"], "u.q");
    assert_eq!(rest["params"]["u.q"]["default"], 0.25);
    assert_eq!(copies(r#"{"u.q": 0.7}"#), rest);

    let joint = format!("{UNIT}s = shape {{\n  part c = u()\n}}\n");
    let wire = aitna_wasm::ir_wire(&joint, "s.aitna", "", "{}").expect("a compile");
    let row = &serde_json::from_str::<Value>(&wire).unwrap()["copies"]["channels"][0];
    assert_eq!((&row["name"], &row["period"]), (&"c::j".into(), &2.0.into()));

    let clip = format!("{GRIPPER}s = shape {{ part tool = gripper() }}\n");
    let wire = aitna_wasm::ir_wire(&clip, "s.aitna", "", "{}").expect("a compile");
    let rows = &serde_json::from_str::<Value>(&wire).unwrap()["copies"]["channels"];
    assert_eq!((&rows[0]["clip"], &rows[1]["clip"]), (&"tool__grab".into(), &"tool__drop".into()));
}

/// One wheel turns by its own clock, and the other one by a `fn` that reads the clock of the
/// clip (AF-448, AF-481). Each moves as it does in a model without the other: the reduced
/// shape of one channel leaves out nothing that the other one moves.
#[test]
fn a_copy_with_its_own_clock_stands_beside_one_that_the_clip_drives() {
    let src = |left: &str, line: &str| {
        format!(
            "wheel = shape {{
  param turn: ratio in 0..1 = 0
  part rim = cyl(0.2, 0.05)
  part mark = cube(0.05) |> move((0.2 + 0.1 * turn, 0, 0))
  joint spin = hinge rim to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> r = turn
  animate turn loop period: 4
}}
cart = shape {{
  param t: ratio in 0..1 = 0
  let a: Scalar = min(max(t / 0.4, 0), 1)
  fn side_at(x: Scalar): Scalar = x + 0.3 * a
  part body = cube(0.5)
  {left}
  part right = wheel(turn: side_at(0.2)) |> move((0.5, 0, 0))
  part lid = cube(0.1) |> move((0, 0, 0.5))
  joint lift = hinge lid to:(axis(segment((0, 0, 0.5), (0, 1, 0.5)))) -> t = side_at(0.2)
  {line}
}}
"
        )
    };
    let (wheel, clip) = ("part left = wheel() |> scale((-1, 1, 1)) |> move((-0.5, 0, 0))", "animate t loop period: 4");
    let both = tracks(&src(wheel, clip), "{}").0;
    let names: Vec<&str> = both.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["left::spin.rotation", "left__mark__motion.translation", "lift.rotation", "right::spin.rotation", "right__mark__motion.translation"]
    );
    let mut each = tracks(&src(wheel, ""), "{}").0;
    each.extend(tracks(&src("", clip), "{}").0);
    let differ: Vec<_> = both.keys().filter(|k| each.get(*k) != both.get(*k)).collect();
    assert!(differ.is_empty() && each.len() == both.len(), "{differ:?}");
}

const GRIPPER: &str = "gripper = shape {
  param close: ratio in 0..1 = 0
  part palm = cube(0.1)
  part jaw = cube(0.05) |> move((0, 0, 0.1))
  part pad = cube(0.02) |> move((0, 0.2 + 0.1 * close, 0))
  joint reach = slide jaw to: (segment((0, 0, 0), (0.1, 0, 0))) -> a = close
  clip grab = { animate close once period: 1 }
  clip drop = { animate close over 1..0 once period: 2 }
}
";

/// Each animation of the GLB, with the nodes that have more than one key in it.
fn clips(src: &str) -> BTreeMap<String, Vec<String>> {
    let out = aitna_wasm::realize_glb_with_overlays(src, "s.aitna", "", "{}", None, None, None, None, None, None, None);
    let b = out.glb();
    assert!(b.len() > 20, "{src}\n{}", out.review());
    let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let doc: Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
    let at = |v: &Value| v.as_u64().unwrap() as usize;
    let row = |a: &Value| {
        let mut moving: Vec<String> = (a["channels"].as_array().unwrap().iter())
            .filter(|c| {
                let input = &a["samplers"][at(&c["sampler"])]["input"];
                doc["accessors"][at(input)]["count"].as_u64() > Some(1)
            })
            .map(|c| doc["nodes"][at(&c["target"]["node"])]["name"].as_str().unwrap().to_string())
            .collect();
        moving.sort();
        moving.dedup();
        (a["name"].as_str().unwrap().to_string(), moving)
    };
    doc["animations"].as_array().into_iter().flatten().map(row).collect()
}

/// A clip that moves a param of its shape goes with the instance: the joint that follows the
/// param and the part that it moves. The copies of one layout play together.
#[test]
fn a_clip_of_an_instance_moves_a_param() {
    let one = clips(&format!("{GRIPPER}s = shape {{ part tool = gripper() }}"));
    assert_eq!(one.keys().collect::<Vec<_>>(), ["tool__drop", "tool__grab"]);
    assert!(one.values().all(|v| *v == ["tool::reach", "tool__pad__motion"]), "{one:?}");
    let row = clips(&format!(
        "{GRIPPER}arm = shape {{ part hand = gripper() }}
s = shape {{ part row = linear(count: 2, offset: (1, 0, 0)) of {{ arm() }} }}"
    ));
    assert_eq!(row.keys().collect::<Vec<_>>(), ["row__hand__drop", "row__hand__grab"]);
    assert_eq!(row["row__hand__grab"].len(), 4, "{row:?}");
}

/// The clip of one of two instances would move the other one too.
#[test]
fn a_clip_of_each_of_two_instances_cannot_move_one_param() {
    let two = |right: &str| {
        let src = format!("{GRIPPER}s = shape {{\n  param q: ratio in 0..1 = 0\n  part left = gripper()\n  part right = {right} |> move((1, 0, 0))\n  clip right_grab = {{ animate q once period: 1 }}\n}}");
        let out = aitna_wasm::realize_glb_with_overlays(&src, "s.aitna", "", "{}", None, None, None, None, None, None, None);
        (src, out.glb().len() > 20, out.review().to_string())
    };
    let (_, built, why) = two("gripper()");
    assert!(!built && why.contains("the clip `grab` of `left` and the clip `grab` of `right`"), "{why}");
    let (src, built, why) = two("gripper(close: q)");
    assert!(built, "{why}");
    let own = clips(&src);
    assert_eq!(own["right_grab"], ["right::reach", "right__pad__motion"]);
    assert_eq!(own["left__grab"], ["left::reach", "left__pad__motion"]);
}

/// A clip that moves a joint belongs to its instance: two instances of one shape each have
/// their own, and a clip of one of them moves nothing of the other one.
#[test]
fn a_clip_of_each_of_two_instances_moves_its_own_joint() {
    let gun = "gun = shape {
  part base = cube(0.1)
  part barrel = cube(0.05) |> move((0, 0, 0.1))
  joint kick = slide barrel to: (segment((0, 0, 0), (0, 0, 0.1))) -> a: ratio in 0..1 rest: 0
  clip fire = { animate kick once period: 1 }
}
s = shape {
  part left = gun()
  part right = gun() |> move((1, 0, 0))
}
";
    let own = clips(gun);
    assert_eq!(own.keys().collect::<Vec<_>>(), ["left__fire", "right__fire"]);
    assert_eq!(own["left__fire"], ["left::kick"]);
    assert_eq!(own["right__fire"], ["right::kick"]);
}

/// A sequence moves a param and a joint of an instance, one after the other, and a step with no
/// name is no animation of the file.
#[test]
fn a_sequence_of_an_instance_plays_its_steps() {
    let src = "gun = shape {
  param open: distance in 0..0.1 = 0
  part base = cube(0.1)
  part hatch = cube(0.02) |> move((0.2 + open, 0, 0))
  part barrel = cube(0.05) |> move((0, 0, 0.1))
  joint kick = slide barrel to: (segment((0, 0, 0), (0, 0, 0.1))) -> a: ratio in 0..1 rest: 0
  clip fire = { animate kick over 1..0 once period: 1 }
  sequence arm = [{ animate open once period: 0.5 }, fire, { animate open over 0.1..0 once period: 1 }]
}
s = shape { part gun_1 = gun() }
";
    let own = clips(src);
    assert_eq!(own.keys().collect::<Vec<_>>(), ["gun_1__arm", "gun_1__fire"]);
    assert_eq!(own["gun_1__arm"], ["gun_1::kick", "gun_1__hatch__motion"]);
    let wire = aitna_wasm::ir_wire(src, "s.aitna", "", "{}").expect("a compile");
    let copies = serde_json::from_str::<Value>(&wire).unwrap()["copies"]["channels"].clone();
    let rows: Vec<&Value> = copies.as_array().unwrap().iter().filter(|r| r["clip"] == "gun_1__arm").collect();
    // (name, the steps with their start and their range in the unit of the channel)
    let steps = |r: &Value| -> Vec<(f64, f64, f64)> {
        let of = |s: &Value| (s["start"].as_f64().unwrap(), s["domain"][0].as_f64().unwrap(), s["domain"][1].as_f64().unwrap());
        r["steps"].as_array().unwrap().iter().map(of).collect()
    };
    assert_eq!((rows[0]["name"].as_str(), steps(rows[0])), (Some("gun_1::kick"), vec![(0.5, 0.1, 0.0)]));
    assert_eq!((rows[1]["name"].as_str(), steps(rows[1])), (Some("gun.open"), vec![(0.0, 0.0, 0.1), (1.5, 0.1, 0.0)]));
}
