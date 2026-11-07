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
    // Six rotation channels on one node are not six independently posed joints.
    // Require six distinct node targets and at least two samples per channel.
    // This catches accidental DOF-label aliasing: the fixture deliberately
    // reuses the local label `flex` on hip, knee and ankle joints.
    let animations = doc["animations"].as_array().expect("missing animation clips");
    let mut animated_nodes = std::collections::BTreeSet::new();
    for animation in animations {
        let samplers = animation["samplers"].as_array().expect("animation samplers");
        for channel in animation["channels"].as_array().expect("animation channels") {
            if channel["target"]["path"] != "rotation" {
                continue;
            }
            let node = channel["target"]["node"]
                .as_u64()
                .expect("rotation channel target node");
            assert!(
                (node as usize) < doc["nodes"].as_array().expect("GLB nodes").len(),
                "rotation targets missing node {node}"
            );
            let sampler_index = channel["sampler"].as_u64().expect("channel sampler") as usize;
            let sampler = &samplers[sampler_index];
            let input_index = sampler["input"].as_u64().expect("sampler input") as usize;
            let output_index = sampler["output"].as_u64().expect("sampler output") as usize;
            assert!(
                doc["accessors"][input_index]["count"].as_u64().unwrap_or(0) >= 2,
                "rotation channel for node {node} has fewer than two time samples"
            );
            assert_eq!(
                doc["accessors"][output_index]["type"], "VEC4",
                "rotation output must contain quaternions"
            );
            animated_nodes.insert(node);
        }
    }
    assert_eq!(
        animated_nodes.len(), 6,
        "expected six distinct one-DOF joint nodes, got {animated_nodes:?}"
    );
    std::fs::remove_file(out).expect("remove test GLB");
}
