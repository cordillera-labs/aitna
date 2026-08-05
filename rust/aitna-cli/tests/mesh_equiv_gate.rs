//! Python↔Rust ε MESH differential gate (the count RATCHET).
//!
//! The twin of `ir_equiv_gate.rs`, one tier lower. `ir_equiv` gates the port
//! byte-exact up to the IR wire; this gates the tier BELOW that, where
//! byte-exactness is physically unavailable (Blender stores mesh coordinates in
//! single precision, and a different kernel triangulates the same solid
//! differently by design). It runs `grammar_freeze/mesh_equiv.py --gate`, which
//! realizes every corpus asset through `aitna realize --json` and compares each
//! PART's metric vector — volume, AABB, component/genus count, sampled
//! nearest-surface distances — against the committed Blender-baked golden.
//!
//! What this gate asserts is NOT "SKIP == 0". The port has a large, enumerated
//! tail (booleans, bevel, solidify, the SDF trio), so SKIP is nonzero on
//! purpose. The contract is the committed RATCHET in
//! `grammar_freeze/mesh_equiv_baseline.json`:
//!
//!   * PASS may not fall; SKIP / FAIL / ref-fail / no-golden may not rise
//!     -> REGRESSION, fix the part, do NOT re-pin
//!   * any of them moving the RIGHT way is ALSO non-zero -> record the win:
//!     `PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py --update-baseline`
//!     and commit the JSON alongside the change that earned it.
//!
//! The gate needs NO Blender: the goldens are metric VECTORS, so only the bake
//! (`--bake-goldens`) needs one. Skips (does not fail) when python3 or the
//! `grammar_freeze` package is unavailable, so a pure-Rust environment still
//! builds green — the same skip `ir_equiv_gate` takes.
//!
//! RUN THIS SUITE IN RELEASE: `cargo test -p aitna-cli --release --test
//! mesh_equiv_gate`. The test grades the binary cargo built for ITS OWN
//! profile (`CARGO_BIN_EXE_aitna` below — it deliberately ignores an
//! inherited `AITNA_RUST_BIN`, or the no-stale-binary guarantee dies), and
//! the SDF-heavy corpus sweep is ~4 minutes in release against ~22 in
//! debug. The debug run is correct, just slow.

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
fn mesh_differential_holds_its_baseline() {
    let root = repo_root();
    let mut cmd = Command::new("python3");
    cmd.args(["grammar_freeze/mesh_equiv.py", "--gate"])
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        // The binary cargo just built for THIS test run — so the differential
        // can never grade a stale binary (mesh_equiv refuses one with exit 2).
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"));

    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping mesh_equiv gate — python3 unavailable ({e})");
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ModuleNotFoundError") || stderr.contains("No module named") {
        eprintln!("skipping mesh_equiv gate — grammar_freeze not importable:\n{stderr}");
        return;
    }
    if stderr.contains("no golden index") {
        eprintln!("skipping mesh_equiv gate — the metric goldens are not baked:\n{stderr}");
        return;
    }
    assert!(
        out.status.success(),
        "mesh_equiv --gate moved off its committed baseline. Read the BASELINE \
         RATCHET block below: a WRONG-way move is a port regression (fix the part, \
         do not re-pin, and never loosen a tolerance); a RIGHT-way move just needs \
         recording with\n    PYTHONPATH=. python3 grammar_freeze/mesh_equiv.py \
         --update-baseline\nand the resulting grammar_freeze/mesh_equiv_baseline.json \
         committed with your change.\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr,
    );
}
