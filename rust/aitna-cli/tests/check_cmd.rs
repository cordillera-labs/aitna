//! `aitna check --json` integration coverage.
//!
//! The Python↔Rust semantic differential fuzzer (`grammar_freeze/fuzz_sem.py`)
//! subprocesses this exact command and keys on its envelope, so the envelope
//! shape is load-bearing: a parsed file yields `{"parsed": true, "diags": […]}`
//! and a parse reject yields `{"parsed": false, "parse_error": …}`. These tests
//! pin both shapes and that a known-emitting program surfaces its code.

use std::io::Write;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_aitna"))
}

/// Write `src` to a temp file and return its path (kept alive by the caller).
fn tmp_src(name: &str, src: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("aitna_check_test_{}_{}.aitna", std::process::id(), name));
    let mut f = std::fs::File::create(&p).unwrap();
    f.write_all(src.as_bytes()).unwrap();
    p
}

fn run_check_json(path: &std::path::Path) -> String {
    let out = bin()
        .arg("check")
        .arg("--json")
        .arg(path)
        .output()
        .expect("run aitna check --json");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn json_envelope_carries_range_chain_and_sort() {
    // `1..2..3` — a chained range. The AST-shape layer (checker::check) emits
    // E-RANGE-CHAIN; the semantic layer then sees a Range where a scalar bound
    // is required and emits E-SORT. Both must ride the same envelope, proving
    // the command concatenates both checker layers like the reference.
    let p = tmp_src("range_chain", "d = 1..2..3\n");
    let stdout = run_check_json(&p);
    let _ = std::fs::remove_file(&p);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).expect("valid JSON envelope");
    assert_eq!(v["parsed"], serde_json::json!(true), "should have parsed");
    let codes: Vec<&str> = v["diags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"E-RANGE-CHAIN"), "codes were {codes:?}");
    assert!(codes.contains(&"E-SORT"), "codes were {codes:?}");
}

#[test]
fn json_envelope_carries_sem_name_error() {
    // A clean parse whose only fault is a semantic one (an undeclared name in an
    // `animate` target → E-NAME from sem::check). Confirms the semantic layer
    // reaches the envelope.
    let src = "s = shape {\n  \
               part b = cube(1)\n  \
               animate nope loop period: 1\n}\n";
    let p = tmp_src("bad_name", src);
    let stdout = run_check_json(&p);
    let _ = std::fs::remove_file(&p);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).expect("valid JSON envelope");
    assert_eq!(v["parsed"], serde_json::json!(true));
    let codes: Vec<&str> = v["diags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"E-NAME"), "codes were {codes:?}");
}

#[test]
fn json_envelope_reports_parse_reject() {
    // A truncated program the parser rejects. The envelope must say parsed:false
    // and carry the error string — this is how the fuzzer separates a
    // parse-mismatch from a parsed-with-diagnostics divergence.
    let p = tmp_src("truncated", "x = shape {\n  part p = box (\n");
    let stdout = run_check_json(&p);
    let _ = std::fs::remove_file(&p);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).expect("valid JSON envelope");
    assert_eq!(v["parsed"], serde_json::json!(false));
    assert!(v["parse_error"].is_string(), "parse_error must be present");
    assert!(v.get("diags").is_none(), "reject envelope has no diags");
}
