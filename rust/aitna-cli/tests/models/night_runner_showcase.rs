//! Native end-to-end guard for the procedural NIGHT RUNNER showcase.
 //! Uses the real CLI source→core→realizer→glTF exporter, not synthetic images.
use std::path::{Path, PathBuf};
use std::process::Command;

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/gallery/night_runner.aitna")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(args)
        .output()
        .expect("launch native Aitna CLI")
}

#[test]
fn night_runner_has_valid_source_and_declared_parameters() {
    let path = source();
    let source = std::fs::read_to_string(&path).expect("showcase source exists");
    for knob in [
        "body_style", "wheelbase", "body_width", "ride_height", "wheel_scale",
        "nose_length", "tail_length", "roof_height", "cabin_shift", "aggression",
        "paint_style", "paint_hue", "accent_hue", "livery_scale", "neon_style",
        "neon_power", "lamp_style", "tail_style", "wheel_style", "spoke_count",
        "wing_style", "vent_count",
    ] {
        assert!(
            source.contains(&format!("param {knob}:")),
            "missing artist-facing knob {knob}"
        );
    }
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .arg("check")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "night_runner checker failed:\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

// Architecture gate. The wheels and the wing are separate assemblies, each
// mated port to port. Every other part reads the same body curves, so it has no
// placement of its own that could drift.
#[test]
fn night_runner_mounts_its_assemblies_on_ports() {
    use aitna_core::ast::{ExprKind, NamedTag, StmtKind};
    use std::collections::{BTreeMap, BTreeSet};

    let text = std::fs::read_to_string(source()).unwrap();
    let ast = aitna_core::parse(&text).expect("parse actual showcase AST");
    let car = ast
        .iter()
        .find_map(|node| match &node.kind {
            StmtKind::Shape { name, body } if name == "night_runner" => Some(body.as_slice()),
            _ => None,
        })
        .expect("missing night_runner shape");
    let named = |wanted: NamedTag| -> BTreeSet<&str> {
        car.iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Named { tag, name, .. } if *tag == wanted => Some(name.as_str()),
                _ => None,
            })
            .collect()
    };
    let (parts, ports) = (named(NamedTag::Part), named(NamedTag::Anchor));
    let mut graph = BTreeMap::new();
    for statement in car {
        let StmtKind::Attach { subject, to: Some(to), by, .. } = &statement.kind else { continue };
        let (ExprKind::Name(child), ExprKind::Name(port)) = (&subject.kind, &to.kind) else {
            panic!("an assembly must mount by name on a named port");
        };
        assert!(parts.contains(child.as_str()), "{child}: not a declared part");
        assert!(ports.contains(port.as_str()), "{child}: missing port {port}");
        let Some(ExprKind::Name(own)) = by.as_ref().map(|x| &x.kind) else {
            panic!("{child}: must seat by its own port");
        };
        let earlier = graph.insert(child.as_str(), (port.as_str(), own.as_str()));
        assert!(earlier.is_none(), "{child}: double attachment");
    }
    let expected = BTreeMap::from([
        ("wheel_front_left", ("front_left_hub", "axle_port")),
        ("wheel_front_right", ("front_right_hub", "axle_port")),
        ("wheel_rear_left", ("rear_left_hub", "axle_port")),
        ("wheel_rear_right", ("rear_right_hub", "axle_port")),
        ("rear_wing", ("rear_wing_mount", "foot")),
    ]);
    assert_eq!(graph, expected);
}

// The first version of this car had its head lamps completely inside the body,
// and the standard review tier does not report that.
#[test]
fn night_runner_lamps_are_not_buried_in_the_body() {
    let path = source();
    let result = run(&["review", "--json", "--tier=mechanism", path.to_str().unwrap()]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let review: serde_json::Value = serde_json::from_slice(&result.stdout).expect("review JSON");
    assert_eq!(review["part_errors"], serde_json::json!({}));
    for advisory in review["advisories"].as_array().expect("advisories") {
        let code = advisory["code"].as_str().unwrap();
        assert_ne!(code, "W-ZFIGHT", "{}", advisory["msg"]);
        if code == "I-HIDDEN" {
            let part = advisory["parts"][0].as_str().unwrap();
            // Open-ended pipes and rims: the review reads their hollow as solid.
            assert!(part == "afterburners" || part.ends_with("back_plate"), "{}", advisory["msg"]);
        }
    }
}

/// Locate a named part in the exported GLB and measure its *actual mesh*
/// extents. Counting total meshes is insufficient: a windshield and four
/// detached wheels can make an empty-bodied "car" pass that test.
fn exported_part_bounds(
    doc: &serde_json::Value,
    binary: &[u8],
    name_fragment: &str,
) -> ([f32; 3], [f32; 3]) {
    let nodes = doc["nodes"].as_array().expect("GLB nodes");
    let node = nodes.iter()
        .find(|node| {
            node["mesh"].is_u64()
                && node["name"].as_str().is_some_and(|name| name.contains(name_fragment))
        })
        .unwrap_or_else(|| panic!("missing {name_fragment} mesh node in the exported GLB"));
    let mesh_id = node["mesh"].as_u64().unwrap() as usize;
    let primitive = &doc["meshes"][mesh_id]["primitives"][0];
    let pos_id = primitive["attributes"]["POSITION"].as_u64().unwrap() as usize;
    let accessor = &doc["accessors"][pos_id];
    assert_eq!(accessor["componentType"], 5126, "{name_fragment} must have float vertices");
    assert_eq!(accessor["type"], "VEC3");
    let view_id = accessor["bufferView"].as_u64().unwrap() as usize;
    let view = &doc["bufferViews"][view_id];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
        + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    let count = accessor["count"].as_u64().unwrap() as usize;
    assert!(count >= 8, "{name_fragment} geometry has fewer than eight vertices");
    assert!(start + 12 * count <= binary.len(), "{name_fragment} POSITION buffer out of range");
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for pos in binary[start..start + count * 12].as_chunks::<12>().0 {
        for axis in 0..3 {
            let v = f32::from_le_bytes(pos[4 * axis..4 * axis + 4].try_into().unwrap());
            assert!(v.is_finite(), "{name_fragment} contains invalid coordinates");
            low[axis] = low[axis].min(v);
            high[axis] = high[axis].max(v);
        }
    }
    (low, high)
}

fn exported_part_span(doc: &serde_json::Value, binary: &[u8], name_fragment: &str) -> [f32; 3] {
    let (low, high) = exported_part_bounds(doc, binary, name_fragment);
    std::array::from_fn(|axis| high[axis] - low[axis])
}

fn assert_glb_variant(label: &str, params: &str) -> (usize, usize) {
    let filename = format!(
        "aitna-night-runner-{}-{label}.glb",
        std::process::id()
    );
    let output = std::env::temp_dir().join(filename);
    let _ = std::fs::remove_file(&output);
    let mut command = Command::new(env!("CARGO_BIN_EXE_aitna"));
    command.args(["export", "glb", "--merge", "none"])
        .arg(source())
        .arg("--output")
        .arg(&output)
        .args(["--target", "generic", "--json", "--max-texture-size", "256"]);
    if !params.is_empty() {
        command.args(["--params", params]);
    }
    let result = command.output().expect("launch GLB export");
    assert!(
        result.status.success(),
        "{label} export failed:\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = std::fs::read(&output).expect("GLB output exists");
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2);
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize, bytes.len());

    let json_length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let document: serde_json::Value =
        serde_json::from_slice(&bytes[20..20 + json_length]).expect("GLB JSON");
    let meshes = document["meshes"].as_array().expect("mesh list");
    let materials = document["materials"].as_array().expect("materials");
    assert!(meshes.len() >= 10, "{label}: unexpectedly few meshes: {}", meshes.len());
    assert!(materials.len() >= 5, "{label}: expected multiple distinct materials");
    assert!(
        materials.iter().any(|material| material.get("emissiveFactor").is_some()),
        "{label}: missing exported neon emission"
    );
    assert!(bytes.len() > 4000, "{label}: suspiciously small geometry export");

    // GLB is header(12), JSON chunk(8 + padded json_length), then BIN
    // chunk(8 + binary bytes). glTF is Y-up: [X, Z(height), -Y(width)].
    let binary_offset = 28 + json_length;
    assert!(binary_offset < bytes.len(), "{label}: missing GLB BIN chunk");
    assert_eq!(&bytes[json_length + 24..json_length + 28], b"BIN\0",
        "{label}: malformed GLB binary chunk");
    let binary = &bytes[binary_offset..];
    let body = exported_part_span(&document, binary, "body_shell");
    assert!(body[0] > 3.7 && body[1] > 0.26 && body[2] > 1.4,
        "{label}: the car's body collapsed (X/height/width spans: {body:?})");
    let glass = exported_part_span(&document, binary, "glazing");
    assert!(glass[0] > 1.0 && glass[1] > 0.17 && glass[2] > 0.62,
        "{label}: the canopy lost its glass (spans: {glass:?})");
    // A canopy can be large but may not SUBSTITUTE for a missing body.
    assert!(body[0] > glass[0] * 1.7 && body[2] > glass[2],
        "{label}: windshield dominates or replaces the body (body={body:?}, glass={glass:?})");
    for part in ["head_lamps", "tail_lamps", "body_sides", "rear_wing__foils"] {
        if part != "rear_wing__foils" || !params.contains("\"wing_style\":0") {
            exported_part_bounds(&document, binary, part);
        }
    }

    let _ = std::fs::remove_file(output);
    (meshes.len(), bytes.len())
}

#[test]
fn night_runner_exports_default_and_topology_changing_variants() {
    let base = assert_glb_variant("default", "");
    // The ends of the declared ranges, and a new value of every style family,
    // through the exact CLI --params path.
    let large = assert_glb_variant(
        "large-longtail",
        r#"{"body_style":1,"wheelbase":3.05,"body_width":2.10,"ride_height":0.15,"wheel_scale":1.08,"nose_length":1.40,"tail_length":1,"roof_height":1.22,"cabin_shift":1,"aggression":1,"paint_style":1,"neon_style":3,"lamp_style":"claw_lamps","tail_style":"loop_tail","wheel_style":"turbine","spoke_count":9,"wing_style":3,"vent_count":7}"#,
    );
    let small = assert_glb_variant(
        "small-racer",
        r#"{"body_style":2,"wheelbase":2.56,"body_width":1.94,"ride_height":0.085,"wheel_scale":0.94,"nose_length":0.85,"tail_length":0,"roof_height":1.04,"cabin_shift":0,"aggression":0,"paint_style":2,"neon_style":0,"lamp_style":"pixel_lamps","tail_style":"bar_code_tail","wheel_style":"split_y","spoke_count":5,"wing_style":0,"vent_count":3}"#,
    );
    // Here the cutter of the air slash grazed the lamp pocket under the skin,
    // and the kernel refused the union of the two.
    assert_glb_variant(
        "slash-by-lamp",
        r#"{"body_width":2.079,"ride_height":0.145,"wheel_scale":0.943,"nose_length":0.939,"aggression":0.132}"#,
    );
    assert!(large.0 > base.0, "the longtail adds spats and a fin");
    assert!(base.1 != large.1 && base.1 != small.1, "variant geometry did not affect the export");
}
