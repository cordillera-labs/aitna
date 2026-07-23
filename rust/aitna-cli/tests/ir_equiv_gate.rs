//! Python↔Rust IR-WIRE differential gate (the count RATCHET).
//!
//! Runs `grammar_freeze.ir_equiv --gate`, which compiles every asset under
//! `aitna/eval/programs/` + `aitna/gallery/` (~264 files, ~301 shapes) twice — once
//! through the Python reference's `compile_ir` on the ORIGINAL pre-freeze source,
//! once through this CLI's `aitna compile --json` over a post-freeze twin the
//! harness MATERIALIZES ON THE FLY into a tempdir — and buckets each shape
//! PASS / PROV-ONLY / SKIP / FAIL / ref-fail.
//!
//! What this gate asserts is NOT "FAIL == 0". The port has a known, enumerated tail
//! (unported `attach`, the mate solver), so FAIL is nonzero on purpose. The contract
//! is the committed RATCHET in `grammar_freeze/ir_equiv_baseline.json`:
//!
//!   * PASS may not fall, PASS+PROV-ONLY may not fall,
//!     SKIP / FAIL / ref-fail may not rise           -> REGRESSION, fix the port
//!   * any of them moving the RIGHT way is ALSO non-zero -> record the win:
//!     `PYTHONPATH=. python3 -m grammar_freeze.ir_equiv --update-baseline`
//!     and commit the JSON alongside the change that earned it.
//!
//! Before this gate existed, `ir_equiv` was documentation only — no CI, no Makefile,
//! no runner — and exited non-zero solely on FAIL. SKIP could grow 37 -> 150, PASS
//! could collapse 6 -> 0, and ref-fail could grow, all exiting 0.
//!
//! Skips (does not fail) when python3 or the grammar_freeze package is unavailable,
//! so a pure-Rust environment still builds green — the twin of import_equiv_gate's
//! python-unavailable skip.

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
fn ir_wire_differential_holds_its_baseline() {
    let root = repo_root();
    let mut cmd = Command::new("python3");
    cmd.args(["-m", "grammar_freeze.ir_equiv", "--gate"])
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        // The binary cargo just built for THIS test run — so the differential can
        // never grade a stale binary (ir_equiv refuses one with exit 2).
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"));

    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping ir_equiv gate — python3 unavailable ({e})");
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ModuleNotFoundError") || stderr.contains("No module named") {
        eprintln!("skipping ir_equiv gate — grammar_freeze not importable:\n{stderr}");
        return;
    }
    assert!(
        out.status.success(),
        "ir_equiv --gate moved off its committed baseline. Read the BASELINE RATCHET \
         block below: a WRONG-way move is a port regression (fix the shape, do not \
         re-pin); a RIGHT-way move just needs recording with\n    PYTHONPATH=. \
         python3 -m grammar_freeze.ir_equiv --update-baseline\nand the resulting \
         grammar_freeze/ir_equiv_baseline.json committed with your change.\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr,
    );
}
