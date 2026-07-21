//! Python↔Rust IMPORT-surface differential gate.
//!
//! Runs `grammar_freeze.import_equiv`, which for every corpus file compares the
//! importer-facing SURFACE the Python reference computes against this Rust CLI's
//! `aitna module-info --json`: the TYPED export map (`export_types`) and the
//! drivable authoring signatures (`shape_sigs` = params + independent joint DOFs
//! of surviving joints). The reference reads the ORIGINAL tree; the Rust CLI reads
//! a post-freeze twin the harness MATERIALIZES ON THE FLY into a tempdir (real
//! subdirs preserved so `import "lib/x"` resolves) — deliberately NOT the
//! gitignored `corpus_postfreeze/`. One batch subprocess covers the whole corpus.
//!
//! This is the coverage no other gate gives: a library whose exported member gets
//! a different inferred TYPE or drivable SIGNATURE in Rust than in Python — an
//! export-surface divergence invisible to the diagnostic-based gates (the type
//! never changes a code) — over ALL corpus libs, imported or not. It caught three
//! real divergences on first run (coupled/non-surviving DOFs wrongly drivable;
//! member-access easing presets typed `Any` not `Ease`; a non-uniform `scale` not
//! dropping `Field`), all since fixed.
//!
//! Skips (does not fail) when python3 or the grammar_freeze package is
//! unavailable, so a pure-Rust environment still builds green — the twin of
//! same_source_gate's python-unavailable skip.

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
fn import_surfaces_converge() {
    let root = repo_root();
    let mut cmd = Command::new("python3");
    cmd.args(["-m", "grammar_freeze.import_equiv"])
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"));

    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping import_equiv gate — python3 unavailable ({e})");
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ModuleNotFoundError") || stderr.contains("No module named") {
        eprintln!("skipping import_equiv gate — grammar_freeze not importable:\n{stderr}");
        return;
    }
    assert!(
        out.status.success(),
        "import_equiv reported a Python↔Rust import-surface divergence (an exported \
         member's inferred type or a shape's drivable signature differs):\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr,
    );
}
