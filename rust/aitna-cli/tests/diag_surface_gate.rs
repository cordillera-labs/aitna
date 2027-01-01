//! The two checkers give the same diagnostics, and the audits of the harness hold.
//!
//! Each test runs one script of `grammar_freeze/`, against the binary that cargo built:
//!
//! * `diag_surface`: each diagnostic, with its line and column, on each program of the repo;
//! * `fuzz_sem`: random programs. Each code of the reference is a code of the Rust checker;
//! * `aitna.test_imported_names`: a use of a declared name has the same diagnostics when the
//!   name comes from an import;
//! * `aitna.test_declared_sorts`: a joint reads the declared kind of its driver, and a value
//!   with no known sort gives no new diagnostic (AF-360, AF-361);
//! * `aitna.test_double_names`: two declarations with one name give no internal error;
//! * `aitna.test_slot_sorts`: each argument of a built-in head with a value of each sort;
//! * `canon_completeness`: each field of the AST has a row that says if the canon reads it;
//! * `align_audit`: the grammar and the checker refuse what `classify.py` gives to each.
//!
//! No job ran these scripts before 2026-12-30, and two of them were red.
//!
//! Skips (does not fail) when python3 is unavailable, as `ir_equiv_gate` does.

use std::path::PathBuf;
use std::process::Command;

fn holds(args: &[&str]) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new("python3")
        .arg("-m")
        .args(args)
        .current_dir(&root)
        .env("AITNA_RUST_BIN", env!("CARGO_BIN_EXE_aitna"))
        .output();
    let out = match out {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipping {} — python3 unavailable ({e})", args[0]);
            return;
        }
    };
    assert!(
        out.status.success(),
        "{} failed.\n{}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}

#[test]
fn each_diagnostic_has_the_code_the_line_and_the_column_of_the_reference() {
    holds(&["grammar_freeze.diag_surface"]);
}

#[test]
fn each_code_of_the_reference_on_a_random_program_is_a_code_of_rust() {
    holds(&["grammar_freeze.fuzz_sem", "1500"]);
}

#[test]
fn an_imported_name_gets_each_check_of_a_local_name() {
    holds(&["aitna.test_imported_names", "--rust"]);
}

#[test]
fn two_declarations_with_one_name_never_stop_the_checker() {
    holds(&["aitna.test_double_names", "--rust"]);
}

#[test]
fn a_declared_sort_is_read_and_an_unknown_one_is_not_guessed() {
    holds(&["aitna.test_declared_sorts", "--rust"]);
}

#[test]
fn the_export_refuses_no_accepted_call_for_the_sort_of_an_argument() {
    holds(&["aitna.test_slot_sorts"]);
}

#[test]
fn each_field_of_the_ast_has_a_row_in_the_canon_audit() {
    holds(&["grammar_freeze.canon_completeness"]);
}

#[test]
fn the_grammar_and_the_checker_refuse_what_the_classification_says() {
    holds(&["grammar_freeze.align_audit"]);
}
