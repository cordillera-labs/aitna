//! Differential-regression gate, Rust side: reads the golden
//! `grammar_freeze/regressions/REGRESSIONS_EXPECT` (written by
//! `python3 -m grammar_freeze.gen_regressions`) and asserts `sem::check`
//! (plus `checker::check`, mirroring the CLI's `cmd_check` — the same
//! concatenation `aitna-cli/src/main.rs` builds) reproduces the frozen
//! `rust=` code multiset for every fixture under `grammar_freeze/regressions/`,
//! byte-for-byte.
//!
//! This is a STANDALONE suite: it does not read/write anything under
//! `tests/corpus`, `tests/sem_cases`, or `tests/sem_modules`, and it must
//! never be merged into `sem_parity.rs` — see `grammar_freeze/regressions/
//! README.md` for why. Its whole point is to let `cargo test` alone catch a
//! Rust-side regression on one of these fixtures without needing Python
//! around at all (the golden already carries the Python side, frozen).
//!
//! The full differential assertion (`py == rust`, not just `rust == golden`)
//! lives in `grammar_freeze/check_regressions.py`, which needs the Python
//! reference and so cannot live in `cargo test`.
//!
//! Regenerate the golden with:
//!
//! ```text
//! python3 -m grammar_freeze.gen_regressions
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use aitna_core::{checker, parse, sem};

/// `<repo root>/grammar_freeze/regressions` — three levels up from this
/// crate's manifest dir (`rust/aitna-core`), same layout `sem_parity.rs`
/// walks for `tests/corpus`.
fn regressions_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grammar_freeze/regressions")
}

/// Parse `REGRESSIONS_EXPECT`: `<slug> | py=CODE,CODE,... | rust=CODE,CODE,...`
/// into slug -> (py codes, rust codes), both sorted.
fn load_golden() -> BTreeMap<String, (Vec<String>, Vec<String>)> {
    let dir = regressions_dir();
    let text = fs::read_to_string(dir.join("REGRESSIONS_EXPECT")).expect(
        "grammar_freeze/regressions/REGRESSIONS_EXPECT missing — run \
         `python3 -m grammar_freeze.gen_regressions`",
    );
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(|p| p.trim()).collect();
        assert_eq!(parts.len(), 3, "bad REGRESSIONS_EXPECT line: {line:?}");
        let slug = parts[0].to_string();
        let py = parts[1]
            .strip_prefix("py=")
            .unwrap_or_else(|| panic!("bad py= field: {line:?}"));
        let rust = parts[2]
            .strip_prefix("rust=")
            .unwrap_or_else(|| panic!("bad rust= field: {line:?}"));
        let mut py_codes: Vec<String> = py
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        let mut rust_codes: Vec<String> = rust
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        py_codes.sort();
        rust_codes.sort();
        out.insert(slug, (py_codes, rust_codes));
    }
    out
}

/// The diagnostic codes `sem::check` + `checker::check` emit for `src`,
/// sorted — the same concatenation `aitna-cli`'s `cmd_check` builds (the
/// checker-layer AST-shape codes never fire on these common-subset fixtures,
/// but combining both keeps this test faithful to the CLI path the golden
/// was generated against).
fn rust_codes(name: &str, src: &str) -> Vec<String> {
    let prog = parse(src).unwrap_or_else(|e| panic!("fixture {name} failed to parse: {e}"));
    let shape = checker::check(&prog);
    let dir = regressions_dir();
    let sem = sem::check_in(&prog, &dir);
    let mut codes: Vec<String> = shape
        .iter()
        .map(|d| d.code.label().to_string())
        .chain(sem.iter().map(|d| d.code.to_string()))
        .collect();
    codes.sort();
    codes
}

/// Every fixture parses, and its Rust code multiset matches the golden's
/// `rust=` side exactly.
#[test]
fn regressions_match_golden() {
    let golden = load_golden();
    assert!(
        !golden.is_empty(),
        "golden is empty — run gen_regressions.py"
    );

    let dir = regressions_dir();
    let mut checked = 0usize;
    let mut diverged: Vec<String> = Vec::new();
    for (slug, (_py, want_rust)) in &golden {
        let path = dir.join(format!("{slug}.aitna"));
        let src =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read fixture {slug}: {e}"));
        checked += 1;
        let got = rust_codes(slug, &src);
        if &got != want_rust {
            diverged.push(format!("  [{slug}] got {got:?}, golden {want_rust:?}"));
        }
    }
    assert_eq!(checked, golden.len());
    if !diverged.is_empty() {
        panic!(
            "{}/{} regression fixture(s) diverge from REGRESSIONS_EXPECT:\n{}",
            diverged.len(),
            checked,
            diverged.join("\n")
        );
    }
    eprintln!("{checked} regression fixture(s) reproduced against the golden");
}

/// Every fixture parses cleanly (the dual-parse invariant, Rust half — the
/// Python half is enforced by `gen_regressions.py`/`check_regressions.py`).
#[test]
fn regressions_all_parse_clean() {
    let golden = load_golden();
    let dir = regressions_dir();
    let mut bad: Vec<String> = Vec::new();
    for slug in golden.keys() {
        let path = dir.join(format!("{slug}.aitna"));
        let src =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read fixture {slug}: {e}"));
        if parse(&src).is_err() {
            bad.push(slug.clone());
        }
    }
    assert!(
        bad.is_empty(),
        "fixture(s) failed to parse under the Rust front end: {bad:?}"
    );
}
