//! Automated three-way parser-convergence gate.
//!
//! Runs `grammar_freeze.same_source_equiv --strict` over the WHOLE corpus, which feeds
//! one source to all three parsers (RD hand-rolled / PEG prototype / this Rust CLI) and
//! fails on any divergence class NOT in its ALLOW list. The RECONCILED param-sort
//! classes (closure/param-sort, fn/param-sort, fn/ret-sort) were removed from ALLOW,
//! so if a future edit drops a closure/fn param sort in the Rust parser OR the PEG,
//! `--strict` returns non-zero and this test fails — the guard the AST goldens (Rust
//! vs committed) and the diagnostic-level regression/fuzzer suites structurally can't
//! give (the frame-placed spelling is parser-disjoint; sort-carrying is diagnostic-
//! neutral).
//!
//! **Why the full corpus and not `--probes-only`.** The 11 curated probes cover the
//! divergence-prone EXPRESSION nodes, but several statement-level fields have no
//! standalone probe and are only reachable through real assets — `ReliefStmt.kind`
//! (emboss/engrave needs surface-mounting scaffolding) is called out in the probe
//! table itself. Probes-only therefore left the statement layer ungated. The full
//! sweep is 267 sources (11 probes + 256 corpus assets) and runs in **~3s**, so the
//! runtime argument for probes-only no longer holds.
//!
//! Caveat worth knowing: the corpus half feeds files through the PRE-freeze reference
//! parser and re-emits them post-freeze, so the 28 `#`-commented assets under
//! `aitna/eval/programs/` are silently skipped (they lex-error pre-freeze — the same
//! invisibility CONTRIBUTING.md step 1 warns about). 256 of 285 `.aitna` files are
//! actually swept.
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
fn same_source_corpus_converges() {
    let root = repo_root();
    let mut cmd = Command::new("python3");
    cmd.args(["-m", "grammar_freeze.same_source_equiv", "--strict"])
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
        "same_source_equiv --strict (full corpus) reported a NEW parser divergence \
         (a param sort or a statement-level field may have been dropped again):\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr,
    );
}

/// Run a check of `grammar_freeze` that compares the two parsers, and ask for exit code 0.
fn compares(module: &str) {
    let root = repo_root();
    let out = Command::new("python3")
        .args(["-m", module])
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"))
        .output();
    let Ok(out) = out else {
        eprintln!("skipping {module} — python3 unavailable");
        return;
    };
    let said = [out.stdout, out.stderr].map(|b| String::from_utf8_lossy(&b).into_owned()).concat();
    assert!(out.status.success() || said.contains("No module named"), "{said}");
}

/// The texts of the parse errors that both parsers write by hand are the same.
#[test]
fn parse_error_texts_are_equal() {
    compares("grammar_freeze.juxtaposition_parity");
}

/// The Python parser accepts no program with one token too many that Rust refuses (AF-443).
#[test]
fn a_token_too_many_is_refused_by_both() {
    compares("grammar_freeze.token_insertion");
}
