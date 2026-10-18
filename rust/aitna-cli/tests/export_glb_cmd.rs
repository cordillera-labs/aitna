//! End-to-end tests of the installable native executable, not an internal
//! library function. These catch CLI argument, exit-code, and GLB write bugs.
use std::path::{Path, PathBuf};
use std::process::Command;

fn asset(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/eval/programs")
        .join(name)
}

fn output(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("aitna-cli-{}-{name}.glb", std::process::id()))
}

#[test]
fn glb_export_produces_real_binary_meshes() {
    let out = output("beacon_plinth");
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(asset("beacon_plinth.aitna"))
        .args(["--output"])
        .arg(&out)
        .arg("--json")
        .output()
        .expect("launch aitna");
    assert!(
        result.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(report.get("error").is_none(), "{report:?}");
    assert!(report["parts"].as_array().is_some_and(|a| !a.is_empty()));
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.len() > 28);
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2);
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize, bytes.len());
    std::fs::remove_file(out).unwrap();
}

#[test]
fn failed_export_does_not_write_a_glb() {
    let out = output("bad-input");
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "/nonexistent/aitna/source.aitna", "--output"])
        .arg(&out)
        .output()
        .expect("launch aitna");
    assert!(!result.status.success());
    assert!(!out.exists());
}
