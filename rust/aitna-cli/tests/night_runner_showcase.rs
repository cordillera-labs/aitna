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
