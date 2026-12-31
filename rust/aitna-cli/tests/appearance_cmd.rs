//! `aitna materials` and `aitna anim`: which part a finish paints, and which
//! channels move a material. Each expected value is the one the Blender build gives.

use std::process::Command;

fn run(cmd: &str, name: &str, src: &str) -> serde_json::Value {
    let file = std::env::temp_dir().join(format!("aitna-appearance-{}-{name}.aitna", std::process::id()));
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna")).args([cmd, "--json"]).arg(&file).output().unwrap();
    std::fs::remove_file(&file).unwrap();
    serde_json::from_slice(&out.stdout).expect("one JSON envelope")
}

/// AF-63: `finish u.body` paints that part of a PLAIN instance, as
/// `finish rams.body` paints it in each copy of an array.
#[test]
fn a_finish_names_a_part_of_a_plain_instance() {
    let env = run(
        "materials",
        "subpart",
        "let brass: Material = material(name: \"BR\", base_colour: (0.9, 0.6, 0.1))
unit = shape {
  part body = cube(0.1)
  part cap = cube(0.05) |> move((0, 0, 0.2))
  finish body with: material(name: \"INNER\", base_colour: (0, 0, 1))
}
top = shape {
  part u = unit()
  part rams = linear(count: 2, offset: (0.5, 0, 0)) of { unit() |> move((0, 3, 0)) }
  finish u.body with: brass
  finish rams.body with: brass
}
",
    );
    let parts = env["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 6);
    for p in parts {
        let name = p["name"].as_str().unwrap();
        let want = if name.ends_with("body") { "BR" } else { "aitna_clay" };
        assert_eq!(p["slots"][0]["name"], want, "{name}");
    }
}

/// AF-66: one clock turns an arm AND blinks a lamp.
#[test]
fn a_coupled_channel_also_animates_a_material() {
    let env = run(
        "anim",
        "coupled",
        "d = shape {
  param cycle: angle in 0..tau = 0
  part lamp = cube(0.1)
  part arm = cube(0.1) |> move((1, 0, 0))
  joint turn_arm = hinge arm to:(axis(segment((1, 0, 0), (1, 0, 1)))) -> a = cycle
  finish lamp with: material(emission: (1, 0, 0), emission_strength: 1 + sin(cycle))
  animate cycle loop period: 4
}
",
    );
    assert_eq!(env["channels"]["coupled"], serde_json::json!(["cycle"]));
    assert_eq!(env["channels"]["material"], serde_json::json!(["cycle"]));
}

/// AF-454: the slot has the name that the program gives the material. The twin is
/// `test_the_label_of_a_material` in `aitna/bpy/test_eval.py`.
#[test]
fn a_slot_has_the_name_of_the_program() {
    let env = run(
        "materials",
        "label",
        r#"import std "materials" as metal
let red: Material = material(base_colour: (1, 0, 0))
fn steel(r: Ratio): Material = material(metallic: 1, roughness: r)
fn coat(): Material = { let base: Material = steel(0.2)
  result base }
t = shape {
  let own: Material = material(roughness: 0.2)
  let second: Material = red
  let top_wood: Material = metal.oak
  let tiles: Texture = pattern(noise, pitch: 0.1)
  part row = linear(count: 12, offset: (0.2, 0, 0)) of { cube(0.1) }
  part a = cube(0.1) |> move((0, 1, 0))
  part b = cube(0.1) |> move((0, 2, 0))
  part c = cube(0.1) |> move((0, 3, 0))
  finish a with: material(roughness: 0.4) inside: material(density: 500)
  finish b with: material(name: "Own", roughness: 0.5)
  finish c with: tiles
  finish row with: [metal.brushed_steel, metal.oak(trunk: metal.along_z), metal.brass, red, second, own, top_wood,
    steel(0.3), coat(), material(roughness: 0.6)]
}
"#,
    );
    let slots = |part: &str| -> Vec<String> {
        let p = env["parts"].as_array().unwrap().iter().find(|p| p["name"] == part).expect(part);
        p["slots"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(slots("a"), ["a_finish"]);
    assert_eq!(slots("b"), ["Own"]);
    assert_eq!(slots("c"), ["tiles"]);
    let row = ["brushed_steel", "oak", "brass", "red", "own", "top_wood", "steel", "coat", "row_finish"];
    assert_eq!(slots("row"), row, "`second` is `red`");
}
