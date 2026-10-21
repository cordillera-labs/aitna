//! Part 12's source-safety gate: all five structured edit operations produce
//! Python-identical splices and metadata, and refuse the same malformed or
//! checker-rejected request.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn structured_edits_match_python() {
    let repo = root();
    let output = Command::new("python3")
        .env("PYTHONPATH", &repo)
        .arg(repo.join("grammar_freeze/edit_ref.py"))
        .output()
        .expect("run Python edit oracle");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let oracle: Value = serde_json::from_slice(&output.stdout).expect("oracle JSON");

    let mut failures = Vec::new();
    for case in oracle["success"].as_array().unwrap() {
        let got = aitna_core::edit::edit_request(
            case["source"].as_str().unwrap(),
            case["op"].as_str().unwrap(),
            &case["body"],
        );
        match got {
            Ok(got) if got == case["ok"] => {}
            Ok(got) => failures.push(format!(
                "{} success: want {}, got {got}",
                case["op"], case["ok"]
            )),
            Err(error) => failures.push(format!("{} unexpectedly refused: {error}", case["op"])),
        }
    }
    for case in oracle["refusal"].as_array().unwrap() {
        let got = aitna_core::edit::edit_request(
            case["source"].as_str().unwrap(),
            case["op"].as_str().unwrap(),
            &case["body"],
        );
        if got.is_ok() {
            failures.push(format!("{} accepted a Python refusal: {got:?}", case["op"]));
        }
        assert!(
            case.get("error").is_some(),
            "oracle must itself refuse: {case}"
        );
    }
    assert!(
        failures.is_empty(),
        "edit mismatches:\n{}",
        failures.join("\n")
    );
}

#[test]
fn unknown_operation_refuses() {
    let source = "w = shape {\n  part body = cube(1)\n}\n";
    let got = aitna_core::edit::edit_request(source, "nope", &json!({}));
    assert!(got.unwrap_err().contains("unknown edit op"));
}
