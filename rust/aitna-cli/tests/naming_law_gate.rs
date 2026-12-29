//! The naming law on the Rust kernel: to give an expression a name does not
//! change the result.
//!
//! Runs `aitna.test_naming_law --rust`, which rewrites the text of each corpus
//! asset, and compares `aitna check --json` and `aitna compile --json` before and
//! after. The module docstring has the method, the documented exceptions and the
//! known defects. The Python half of the law is a suite of `python3 -m aitna.tests`.
//!
//! The sample is seeded, and the output prints the command that replays it. For
//! every site, run by hand:
//!
//!     python3 -m aitna.test_naming_law --rust --full
//!
//! Skips (does not fail) when python3 is unavailable, as `ir_equiv_gate` does.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn a_name_does_not_change_the_result() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new("python3")
        .args(["-m", "aitna.test_naming_law", "--rust"])
        .current_dir(&root)
        // the binary that cargo built for this test run
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"))
        .output();
    let out = match out {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping the naming law — python3 unavailable ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "the naming law failed. A row that is STALE means that a defect is fixed: \
         delete the row in aitna/test_naming_law.py.\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}
