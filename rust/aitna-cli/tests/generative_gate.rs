//! The GENERATIVE gate: random programs, built by this CLI and compared between the
//! two kernels (the per-seed RATCHET).
//!
//! Runs `grammar_freeze.generative --gate`. It generates the programs of a fixed list of
//! seeds with `aitna/fuzz.py`, exports each one with the CLI, and compares the IR of the
//! Python reference and of this port. The rule is "accepted means built": a program that
//! a checker accepts either builds, or the kernel refuses the geometry with a reason that
//! the lane lists.
//!
//! The known gaps are the SEEDS in `grammar_freeze/generative_baseline.json`. A seed that
//! starts to fail is a regression: repair it, do not pin it. A seed that stops failing is
//! red too, until `--update-baseline` records it.
//!
//! RELEASE ONLY: `cargo test -p aitna-cli --release --test generative_gate`. The lane
//! starts the CLI about 2,000 times, and that takes about one minute in release.
//!
//! Skips (does not fail) when python3 or the `grammar_freeze` package is unavailable, as
//! `ir_equiv_gate` does.

use std::path::PathBuf;
use std::process::Command;

/// Run one Python gate of `grammar_freeze` on the binary that cargo built for this test.
fn python_gate(args: &[&str]) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("resolve repo root");
    let out = match Command::new("python3")
        .arg("-m")
        .args(args)
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"))
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping {args:?} — python3 unavailable ({e})");
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("No module named 'grammar_freeze'") {
        eprintln!("skipping {args:?} — grammar_freeze not importable:\n{stderr}");
        return;
    }
    assert!(
        out.status.success(),
        "python3 -m {} is red\n{}\n{stderr}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
    );
}

/// Replay one seed with `python3 -m grammar_freeze.generative --seed N`.
#[test]
#[cfg_attr(debug_assertions, ignore = "run with --release; see the module header")]
fn generated_programs_hold_their_baseline() {
    python_gate(&["grammar_freeze.generative", "--gate"]);
}

/// The laws that each kernel must hold by itself ("a move by d moves the result by d").
#[test]
fn each_kernel_holds_the_motion_laws() {
    python_gate(&["grammar_freeze.generative_laws"]);
}
