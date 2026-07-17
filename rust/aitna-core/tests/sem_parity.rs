//! Semantic-checker conformance: the Rust `sem::check` must agree with the
//! Python reference (`aitna/checker.py`) on E-NAME (name resolution) — the first
//! SEMANTIC row of `grammar_freeze/classify.py`.
//!
//! Two contracts, both pinned by `grammar_freeze/gen_sem.py`:
//!
//! 1. CLEAN over the corpus — every committed, buildable asset is E-NAME-clean.
//!    Since this slice emits only E-NAME, a clean asset means zero diagnostics.
//!    The synthetic `_boundary_*` fixtures (invalid on purpose) are excluded.
//! 2. POSITIVE over the boundary cases — each `sem_cases/` fixture parses and the
//!    checker emits E-NAME.
//!
//! Regenerate the fixtures with
//!
//! ```text
//! PYTHONPATH=. python3 grammar_freeze/gen_sem.py
//! ```
//!
//! whenever the corpus or the reference checker changes. (The corpus-clean guard
//! runs over each side's own corpus — the pre/post-freeze parser split means the
//! Python and Rust file sets differ; both satisfy "valid assets are E-NAME-clean".)

use std::fs;
use std::path::PathBuf;

use aitna_core::{parse, sem};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every ACCEPTed corpus asset is E-NAME-clean.
#[test]
fn corpus_is_ename_clean() {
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
        if verdict != "ACCEPT" || name.starts_with("_boundary_") {
            continue;
        }
        let src = fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"));
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("ACCEPT fixture {name} failed to parse: {e}"));
        checked += 1;
        let diags = sem::check(&prog);
        let ename: Vec<&str> = diags
            .iter()
            .filter(|d| d.code == "E-NAME")
            .map(|d| d.msg.as_str())
            .collect();
        if !ename.is_empty() {
            dirty.push(format!("  [{name}] {ename:?}"));
        }
    }

    assert!(checked > 200, "expected the full corpus, checked only {checked}");
    if !dirty.is_empty() {
        panic!(
            "{}/{} corpus assets are NOT E-NAME-clean (reference says they should be):\n{}",
            dirty.len(),
            checked,
            dirty.join("\n")
        );
    }
    eprintln!("E-NAME clean over {checked} corpus assets");
}

/// Each boundary case parses and the checker emits E-NAME (Python-authoritative,
/// from `grammar_freeze/gen_sem.py`).
#[test]
fn boundary_ename_positives() {
    let dir = manifest_dir().join("tests/sem_cases");
    let manifest = fs::read_to_string(dir.join("MANIFEST"))
        .expect("sem_cases/MANIFEST missing — run grammar_freeze/gen_sem.py");

    let mut total = 0usize;
    let mut misses: Vec<String> = Vec::new();

    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, code) = line
            .rsplit_once(' ')
            .unwrap_or_else(|| panic!("bad manifest line: {line:?}"));
        assert_eq!(code, "E-NAME", "this slice pins only E-NAME");
        let src = fs::read_to_string(dir.join(name))
            .unwrap_or_else(|e| panic!("cannot read fixture {name}: {e}"));
        let prog = parse(&src)
            .unwrap_or_else(|e| panic!("boundary fixture {name} failed to parse: {e}"));
        total += 1;
        let got: Vec<&str> = sem::check(&prog).iter().map(|d| d.code).collect();
        if !got.contains(&"E-NAME") {
            misses.push(format!("  [{name}] expected E-NAME, got {got:?}"));
        }
    }

    assert_eq!(total, 4, "expected the four boundary cases, found {total}");
    if !misses.is_empty() {
        panic!(
            "{}/{} boundary E-NAME misses vs the reference:\n{}",
            misses.len(),
            total,
            misses.join("\n")
        );
    }
    eprintln!("boundary E-NAME OK: {total} cases");
}
