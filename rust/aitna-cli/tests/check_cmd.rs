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
    p.push(format!(
        "aitna_check_test_{}_{}.aitna",
        std::process::id(),
        name
    ));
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
    // A truncated program the parser rejects. `parsed:false` is the fuzzer's key
    // (how it separates a parse-mismatch from a parsed-with-diagnostics
    // divergence). The reject also carries a LOCATED `E-PARSE` diagnostic — a
    // code + msg + line/col span — mirroring the Python reference and feeding
    // editor squiggles / IDE highlights. `parse_error` is retained for compat.
    let p = tmp_src("truncated", "x = shape {\n  part p = box (\n");
    let stdout = run_check_json(&p);
    let _ = std::fs::remove_file(&p);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).expect("valid JSON envelope");
    assert_eq!(v["parsed"], serde_json::json!(false));
    assert!(v["parse_error"].is_string(), "parse_error must be present");
    let diags = v["diags"].as_array().expect("reject carries a diags array");
    assert_eq!(diags.len(), 1, "one reject diagnostic");
    let d = &diags[0];
    assert_eq!(d["code"], serde_json::json!("E-PARSE"));
    assert!(d["msg"].is_string(), "reject diag has a message");
    // The span is located (1-based line/col), not a default (0,0).
    let span = &d["span"];
    assert!(
        span["line"].as_u64().unwrap() >= 1 && span["col"].as_u64().unwrap() >= 1,
        "located span, got {span}"
    );
}
