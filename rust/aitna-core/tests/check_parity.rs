//! Checker conformance: the Rust `checker::check` must agree with the Python
//! reference (`aitna/checker.py`) on the four CHECKER-layer codes it owns
//! (E-RANGE-CHAIN, E-BIND, E-FINISH-NOWITH, E-RELIEF-NODEPTH — the AST-shape
//! rules of `grammar_freeze/classify.py`).
//!
//! Two contracts, both pinned by `grammar_freeze/gen_check.py`:
//!
//! 1. CLEAN over the corpus — every committed, buildable asset is checker-clean
//!    on these four codes. Since this slice emits *only* these four codes, a
//!    clean asset means zero diagnostics. The synthetic `_boundary_*` fixtures
//!    (which parse permissively but are deliberately invalid) are excluded.
//! 2. POSITIVE over the boundary cases — each `check_cases/` fixture parses and
//!    the checker emits the recorded code.
//!
//! Regenerate the fixtures with
//!
//! ```text
//! PYTHONPATH=. python3 grammar_freeze/gen_check.py
//! ```
//!
//! whenever the corpus or the reference checker changes.

use std::fs;
use std::path::PathBuf;

use aitna_core::{check, parse};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every ACCEPTed corpus asset is checker-clean on the four owned codes.
#[test]
fn corpus_is_checker_clean() {
    let dir = manifest_dir().join("tests/corpus");
    let manifest = fs::read_to_string(dir.join("MANIFEST"))
        .expect("MANIFEST missing — run grammar_freeze/gen_conformance.py");

    let mut checked = 0usize;
    let mut dirty: Vec<String> = Vec::new();

    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, verdict) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad manifest line: {line:?}"));
        // Only the real corpus: skip parse-rejects and the synthetic boundary
        // fixtures (those are the deliberately-invalid positive cases below).
        if verdict != "ACCEPT" || name.starts_with("_boundary_") {
            continue;
        }
        let src = fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"));
        let prog =
            parse(&src).unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        let diags = check(&prog);
        checked += 1;
        if !diags.is_empty() {
            let codes: Vec<&str> = diags.iter().map(|d| d.code.label()).collect();
            dirty.push(format!("  [{name}] emitted {codes:?}"));
        }
    }

    assert!(
        checked > 200,
        "expected the full corpus, checked only {checked}"
    );
    if !dirty.is_empty() {
        panic!(
            "{}/{} corpus assets are NOT checker-clean (reference says they should be):\n{}",
            dirty.len(),
            checked,
            dirty.join("\n")
        );
    }
    eprintln!("checker clean over {checked} corpus assets");
}

/// Each boundary case parses permissively and the checker emits the recorded
/// code (Python-authoritative, from `grammar_freeze/gen_check.py`).
#[test]
fn boundary_codes_match_reference() {
    let dir = manifest_dir().join("tests/check_cases");
    let manifest = fs::read_to_string(dir.join("MANIFEST"))
        .expect("check_cases/MANIFEST missing — run grammar_freeze/gen_check.py");

    let mut total = 0usize;
    let mut mismatches: Vec<String> = Vec::new();

    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, code) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad manifest line: {line:?}"));
        let src = fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"));

        // Permissive-parse contract: the boundary program must parse.
        let prog =
            parse(&src).unwrap_or_else(|e| panic!("boundary fixture {name} failed to parse: {e}"));
        let got: Vec<&str> = check(&prog).iter().map(|d| d.code.label()).collect();
        total += 1;
        if !got.contains(&code) {
            mismatches.push(format!("  [{name}] expected {code}, got {got:?}"));
        }
    }

    assert_eq!(total, 4, "expected the four boundary cases, found {total}");
    if !mismatches.is_empty() {
        panic!(
            "{}/{} boundary code mismatches vs the reference checker:\n{}",
            mismatches.len(),
            total,
            mismatches.join("\n")
        );
    }
    eprintln!("boundary codes OK: {total} cases");
}
