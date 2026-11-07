//! Six single-DOF stacked-joint source-to-GLB smoke test.
//! This intentionally exercises production parsing, rig resolution and export.
use std::path::Path;
use std::process::Command;

#[test]
fn six_dof_stacked_leg_exports_skin_and_animation() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/research/quality_fixtures/stacked_six_dof_leg.aitna");
    assert!(source.is_file(), "missing six-DOF fixture");
    let out = std::env::temp_dir().join(format!(
        "aitna-six-dof-leg-{}.glb", std::process::id()
    ));
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(&source)
        .arg("-o")
        .arg(&out)
        .arg("--json")
        .output()
        .expect("launch production Aitna exporter");
    assert!(
        result.status.success(),
        "six-DOF leg source/export failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let review: serde_json::Value =
        serde_json::from_slice(&result.stdout).expect("JSON export review");
    assert!(review["animation_error"].is_null(), "{}", review["animation_error"]);
    let bytes = std::fs::read(&out).expect("exported GLB");
    assert!(bytes.len() > 28 && &bytes[..4] == b"glTF");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&bytes[20..20 + json_len]).expect("GLB JSON");
    let skins = doc["skins"].as_array().expect("missing skin");
    assert_eq!(skins.len(), 1);
    let joints = skins[0]["joints"].as_array().expect("skin joint palette");
    assert!(joints.len() >= 3, "expected hip, knee and ankle skin influences");
    let channels = doc["animations"]
        .as_array()
        .expect("missing animation clips")
        .iter()
        .flat_map(|a| a["channels"].as_array().into_iter().flatten())
        .filter(|c| c["target"]["path"] == "rotation")
        .count();
    assert!(channels >= 6, "expected all six rotation channels, got {channels}");
    std::fs::remove_file(out).expect("remove test GLB");
}
