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
    assert!(matches!(&shell.kind, ExprKind::Bin(op, ..) if op == "∪" || op == "union"),
        "the fenders, nose, tail, and tub must remain ONE joined shell");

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
