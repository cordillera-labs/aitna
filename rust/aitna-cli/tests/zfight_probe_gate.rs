//! `B-ZFIGHT` probe gate: five reduced probes graded against their EXACT TRUTH.
//!
//! `geo_review_equiv_gate` grades this review against the Blender goldens and
//! cannot say which side is wrong when they differ. This gate runs
//! `grammar_freeze/zfight_probes.py --check`, which grades the Rust review with
//! the IR 6.0 switch OFF and ON, and the committed Blender verdicts, against the
//! verdict the denotation gives for each probe. Read that script's docstring.
//!
//! A side that is wrong carries a STRICT expected-failure entry. The test fails
//! the day that verdict changes, so a fix must delete its entry. The entries name
//! the Part of `agent-plans/2026-10-19-zfight-visibility-precision.md` (section
//! J.7) that retires them.
//!
//! The gate needs no Blender: the reference verdicts are committed. Only
//! `--bake-reference` needs one. It skips, as the other gates do, when python3
//! or the `grammar_freeze` package is unavailable.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("resolve repo root")
}

#[test]
fn every_side_holds_its_recorded_verdict_against_the_exact_truth() {
    let root = repo_root();
    let out = match Command::new("python3")
        .args(["grammar_freeze/zfight_probes.py", "--check"])
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        // The binary cargo just built for THIS test run.
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"))
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping zfight probe gate - python3 unavailable ({e})");
            return;
        }
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ModuleNotFoundError") || stderr.contains("No module named") {
        eprintln!("skipping zfight probe gate - grammar_freeze not importable:\n{stderr}");
        return;
    }
    assert!(
        out.status.success(),
        "a probe moved off its recorded verdict. A side that now gives the TRUE \
         verdict is a fix: delete its EXPECT entry in grammar_freeze/zfight_probes.py. \
         Any other move is a regression or an unexplained change.\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        stderr,
    );
}
