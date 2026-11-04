//! Regression: a useful commensurate tail loop exports while a pathological
//! shared-loop LCM reports its timebase loss. Never silently under-sample it.
use std::path::Path;
use std::process::Command;

#[test]
fn incommensurate_tail_animation_reports_bounded_export_error() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/eval/programs/anatomy_deform/raptor_tail.aitna");
    let authored = std::fs::read_to_string(&source).expect("raptor source fixture");
    let originals = [
        ("animate tail_mid pingpong period: 2.0", "animate tail_mid pingpong period: 1.95"),
        ("animate tail_distal pingpong period: 2.4", "animate tail_distal pingpong period: 2.3"),
        ("animate tail_tip pingpong period: 3.0", "animate tail_tip pingpong period: 2.65"),
    ];
    let mut bad_timebase = authored;
    for (normal, pathological) in originals {
        assert!(bad_timebase.contains(normal), "base fixture changed: missing {normal}");
        bad_timebase = bad_timebase.replace(normal, pathological);
    }
    let source_path = std::env::temp_dir()
        .join(format!("aitna-raptor-bad-timebase-{}.aitna", std::process::id()));
    let dest_path = std::env::temp_dir()
        .join(format!("aitna-raptor-bad-timebase-{}.glb", std::process::id()));
    std::fs::write(&source_path, bad_timebase).expect("write timebase stress source");
    let _ = std::fs::remove_file(&dest_path);
    let output = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(&source_path)
        .arg("-o")
        .arg(&dest_path)
        .arg("--json")
        .output()
        .expect("launch native exporter");
    // The review currently carries animation errors in JSON, even when the
    // CLI itself returns success. Require the precise refusal, not a crash.
    assert!(
        output.status.success(),
        "unexpected CLI failure: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let review: serde_json::Value = serde_json::from_slice(&output.stdout)
        .expect("export review JSON");
    let error = review["animation_error"].as_str().unwrap_or("");
    assert!(
        error.contains("E-ANIM-GLTF-TIMEBASE"),
        "pathological three-period loop must be diagnosed, got {review}"
    );
    let _ = std::fs::remove_file(source_path);
    let _ = std::fs::remove_file(dest_path);
}
