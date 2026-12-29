//! Blender↔Rust GEOMETRY REVIEW differential gate (the count RATCHET).
//!
//! The twin of `mesh_equiv_gate.rs`, one tier up. `mesh_equiv` grades the
//! METRICS of a realized solid; this grades the VERDICTS the review reads off
//! that solid — the review advisories. It runs
//! `grammar_freeze/geo_review_equiv.py --gate`, which compares
//! `aitna review --json` against the Blender-baked goldens in
//! `aitna/golden/geo_review/`, asset by asset, CODE for code and PART SET for
//! part set.
//!
//! The gate needs NO Blender: the goldens are committed advisory records, so
//! only the bake (`--bake-goldens`) needs one.
//!
//! BASELINE RATCHET, `grammar_freeze/geo_review_baseline.json`:
//!
//!   * PASS may not fall; FAIL / SKIP / ref-fail / no-golden may not rise
//!     -> REGRESSION, fix the port, do NOT re-pin
//!   * any of them moving the RIGHT way is ALSO non-zero -> record the win:
//!     `PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py
//!     --update-baseline` and commit the JSON alongside the change that earned
//!     it.
//!
//! `PORTED_CODES` in that instrument names what is graded — read it there
//! rather than here. The remaining codes of the ladder are Blender only, and are
//! ignored on BOTH sides rather than counted as failures. Grow the tuple in the
//! commit that ports a code.
//!
//! ALL THREE RUNGS ARE GATED, one test each. The `animation` rung has its own golden
//! tree (`aitna/golden/geo_review_animation/`), its own baseline
//! (`grammar_freeze/geo_review_baseline_animation.json`), its own pin table and
//! five more codes — `I-LOOSE`, `I-SEAM`, `I-HIDDEN`, `W-OVERLAP`, `W-CLASH`. It is a
//! different QUESTION, not a superset of the standard verdicts: `W-SEAT` asks
//! only the animated hinges at `standard`, so one baseline could not hold both.
//! The `mechanism` rung grades `W-CLASH` alone, over the whole DOF domain box.
//! Each test runs the same instrument with its own `--tier`, and the three
//! baselines ratchet independently.
//!
//! RUN THIS SUITE IN RELEASE: `cargo test -p aitna-cli --release --test
//! geo_review_equiv_gate`. The test grades the binary cargo built for ITS OWN
//! profile, and the corpus sweep realizes every part of every asset — about
//! 4 minutes in release against over 10 in debug. The debug run is correct,
//! just slow.
//!
//! Skips (does not fail) when python3 or the `grammar_freeze` package is
//! unavailable, so a pure-Rust environment still builds green — the skip
//! `ir_equiv_gate` and `mesh_equiv_gate` both take.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("resolve repo root")
}

/// Run `geo_review_equiv --gate` at one rung and assert its exit code. `tier` is
/// the rung's name; it also names the baseline file the ratchet reads.
fn gate_at(tier: &str) {
    let root = repo_root();
    let mut cmd = Command::new("python3");
    cmd.args(["grammar_freeze/geo_review_equiv.py", "--gate", "--tier", tier])
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        // The binary cargo just built for THIS test run — so the differential
        // can never grade a stale binary.
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"));

    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping geo_review_equiv gate ({tier}) — python3 unavailable ({e})");
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ModuleNotFoundError") || stderr.contains("No module named") {
        eprintln!(
            "skipping geo_review_equiv gate ({tier}) — grammar_freeze not importable:\n{stderr}"
        );
        return;
    }
    if stderr.contains("no baseline") {
        eprintln!("skipping geo_review_equiv gate ({tier}) — no committed baseline yet:\n{stderr}");
        return;
    }
    let suffix = if tier == "standard" { String::new() } else { format!("_{tier}") };
    assert!(
        out.status.success(),
        "geo_review_equiv --gate --tier {tier} moved off its committed baseline. \
         Read the BASELINE RATCHET block above: a WRONG-way move is a port \
         regression (fix the review, do not re-pin, and never drop a code from \
         PORTED_CODES to go green); a RIGHT-way move just needs recording \
         with\n    PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py \
         --tier {tier} --update-baseline\nand the resulting \
         grammar_freeze/geo_review_baseline{suffix}.json committed with your \
         change.\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr,
    );
}

#[test]
fn geo_review_differential_holds_its_baseline() {
    gate_at("standard");
}

/// The ANIMATION rung — the same instrument, its own tree, baseline and pins.
#[test]
fn geo_review_animation_differential_holds_its_baseline() {
    gate_at("animation");
}

/// The MECHANISM rung: `W-CLASH` over every pose that a hand can reach.
#[test]
fn geo_review_mechanism_differential_holds_its_baseline() {
    gate_at("mechanism");
}
