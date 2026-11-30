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
        "wheelbase", "track_width", "ride_height", "wheel_scale",
        "canopy_height", "canopy_shift", "body_aggression", "nose_length",
        "aero_package", "spoke_count", "paint_tone", "neon_power",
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

// Architecture gate: the model must remain an actual chassis-rooted assembly,
// not a collection of independently moved, visually coincident primitives.
// The native checker/export tests below additionally exercise real resolution.
#[test]
fn night_runner_has_a_ported_chassis_and_an_explicit_attachment_graph() {
    use aitna_core::ast::{ExprKind, NamedTag, Stmt, StmtKind};
    use std::collections::{BTreeMap, BTreeSet};

    let text = std::fs::read_to_string(source()).unwrap();
    let ast = aitna_core::parse(&text).expect("parse actual showcase AST");
    let shape = |name: &str| -> &[Stmt] {
        ast.iter()
            .find_map(|node| match &node.kind {
                StmtKind::Shape { name: n, body } if n == name => Some(body.as_slice()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {name} shape"))
    };
    let chassis = shape("nr_chassis");
    let mounts = shape("night_runner");
    let ports: BTreeSet<_> = chassis.iter().filter_map(|s| match &s.kind {
        StmtKind::Named { tag: NamedTag::Anchor, name, .. } => Some(name.as_str()),
        _ => None,
    }).collect();
    for port in [
        "front_left_hub", "front_right_hub", "rear_left_hub", "rear_right_hub",
        "canopy_mount", "front_light_mount", "rear_light_mount",
        "sill_light_mount", "splitter_mount", "diffuser_mount", "rear_wing_mount",
    ] {
        assert!(ports.contains(port), "chassis port {port} disappeared");
    }
    let shell = chassis.iter().find_map(|s| match &s.kind {
        StmtKind::Named { tag: NamedTag::Part, name, value }
            if name == "body_shell" => Some(value),
        _ => None,
    }).expect("joined painted body shell required");
    // Regression for the 2026-11-29 "floating windshield" failure:
    // a source expression can parse without the native realizer supporting
    // it. The body must use native-supported profile extrusion, and the
    // actual GLB mesh-presence / bounds gate below validates realization.
    assert!(matches!(&shell.kind, ExprKind::Pipe(..)),
        "the exterior must be a transform of a real extruded solid");
    assert!(chassis.iter().any(|s| matches!(
        &s.kind, StmtKind::Let { name, .. } if name == "body_profile"
    )), "the body must have a real planar side profile");

    let parts: BTreeSet<_> = mounts.iter().filter_map(|s| match &s.kind {
        StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
        _ => None,
    }).collect();
    assert!(parts.contains("chassis"), "root chassis must be a real part");

    let mut graph = BTreeMap::<&str, &str>::new();
    for statement in mounts {
        if let StmtKind::Attach { subject, to: Some(to), by, .. } = &statement.kind {
            let ExprKind::Name(child) = &subject.kind else {
                panic!("attach subjects must be named subassemblies");
            };
            assert!(parts.contains(child.as_str()), "{child}: not a declared part");
            let ExprKind::Field(parent, port) = &to.kind else {
                panic!("{child}: must mount through a named chassis port");
            };
            assert!(matches!(&parent.kind, ExprKind::Name(n) if n == "chassis"),
                "{child}: mount must be a child of the chassis instance");
            assert!(ports.contains(port.as_str()), "{child}: missing chassis port {port}");
            if child.starts_with("wheel_") {
                assert!(matches!(by.as_ref().map(|x| &x.kind), Some(ExprKind::Name(n)) if n == "axle_port"),
                    "{child}: wheel must be seated by its own hub port");
            }
            assert!(graph.insert(child, port).is_none(), "{child}: double attachment");
        }
    }
    let expected = [
        "wheel_front_left", "wheel_front_right", "wheel_rear_left", "wheel_rear_right",
        "canopy", "front_lamps", "rear_lamps", "side_lamps",
        "splitter", "diffuser", "rear_wing",
    ];
    assert_eq!(graph.len(), expected.len(), "unexpected number of mounted assemblies");
    for child in expected {
        assert!(graph.contains_key(child), "floating assembly: {child}");
    }
}

/// Locate a named part in the exported GLB and measure its *actual mesh*
/// extents. Counting total meshes is insufficient: a windshield and four
/// detached wheels can make an empty-bodied "car" pass that test.
fn exported_part_span(
    doc: &serde_json::Value,
    binary: &[u8],
    name_fragment: &str,
) -> [f32; 3] {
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
    for pos in binary[start..start + count * 12].chunks_exact(12) {
        for axis in 0..3 {
            let v = f32::from_le_bytes(pos[4 * axis..4 * axis + 4].try_into().unwrap());
            assert!(v.is_finite(), "{name_fragment} contains invalid coordinates");
            low[axis] = low[axis].min(v);
            high[axis] = high[axis].max(v);
        }
    }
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
    command.args(["export", "glb"])
        .arg(source())
        .arg("--output")
        .arg(&output)
        .args(["--target", "generic", "--json"]);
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
    let body = exported_part_span(&document, &bytes[binary_offset..], "body_shell");
    assert!(body[0] > 3.7 && body[1] > 0.26 && body[2] > 1.12,
        "{label}: the car's body collapsed (X/height/width spans: {body:?})");
    let glass = exported_part_span(&document, &bytes[binary_offset..], "glazing");
    assert!(glass[0] > 1.7 && glass[1] > 0.17 && glass[2] > 0.62,
        "{label}: cockpit lost its closed raked canopy (spans: {glass:?})");
    // A canopy can be large but may not SUBSTITUTE for a missing body.
    // The body must be longer AND wider than the glazing at every extreme.
    assert!(body[0] > glass[0] * 1.7 && body[2] > glass[2],
        "{label}: windshield dominates or replaces the body (body={body:?}, glass={glass:?})");

    let _ = std::fs::remove_file(output);
    (meshes.len(), bytes.len())
}

#[test]
fn night_runner_exports_default_and_topology_changing_variants() {
    let base = assert_glb_variant("default", "");
    // Deliberately exercise the ends of multiple declared ranges and a
    // discrete spoke topology change through the exact CLI --params path.
    let wide = assert_glb_variant(
        "wide-ten-spoke",
        r#"{"wheelbase":3.2,"track_width":1.98,"ride_height":0.18,"wheel_scale":1.10,"spoke_count":10,"aero_package":3,"canopy_height":0.40,"canopy_shift":0.92,"body_aggression":1,"nose_length":1.25,"paint_tone":0.9,"neon_power":1}"#,
    );
    assert!(base.0 > 0 && wide.0 > 0);
    assert_ne!(base.1, wide.1, "variant geometry did not affect exported bytes");
}
