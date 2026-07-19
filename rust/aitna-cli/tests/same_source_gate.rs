//! Automated three-way parser-convergence gate.
//!
//! Runs `grammar_freeze.same_source_equiv --strict --probes-only`, which feeds one
//! source to all three parsers (RD hand-rolled / PEG prototype / this Rust CLI) and
//! fails on any divergence class NOT in its ALLOW list. The RECONCILED param-sort
//! classes (closure/param-sort, fn/param-sort, fn/ret-sort) were removed from ALLOW,
//! so if a future edit drops a closure/fn param sort in the Rust parser OR the PEG,
//! `--strict` returns non-zero and this test fails — the guard the AST goldens (Rust
//! vs committed) and the diagnostic-level regression/fuzzer suites structurally can't
//! give (the frame-placed spelling is parser-disjoint; sort-carrying is diagnostic-
//! neutral). Probes-only keeps it ~0.2s; the full corpus sweep stays a manual gate.
//!
//! Skips (does not fail) when python3 or the grammar_freeze package is unavailable,
//! so a pure-Rust environment still builds green.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    // rust/aitna-cli -> repo root is two levels up.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("resolve repo root")
}

#[test]
fn same_source_probes_converge() {
    let root = repo_root();
    let mut cmd = Command::new("python3");
    cmd.args([
        "-m",
        "grammar_freeze.same_source_equiv",
        "--strict",
        "--probes-only",
    ])
    .current_dir(&root)
    .env("PYTHONPATH", &root)
    .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"));

    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping same_source gate — python3 unavailable ({e})");
            return;
        }
    };
    // A missing package (import error) is an environment gap, not a divergence: skip.
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ModuleNotFoundError") || stderr.contains("No module named") {
        eprintln!("skipping same_source gate — grammar_freeze not importable:\n{stderr}");
        return;
    }
    assert!(
        out.status.success(),
        "same_source_equiv --strict --probes-only reported a NEW parser divergence \
         (a param sort may have been dropped again):\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr,
    );
}
