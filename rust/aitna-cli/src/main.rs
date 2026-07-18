//! `aitna` — the command-line front-end for the Rust language core.
//!
//! The same `aitna-core` crate powers this native binary and the wasm module
//! (`aitna-wasm`); this is the CLI half of the "drops into both" target. It
//! currently exposes the front stage (parse); `check` and `ir` land as those
//! stages are ported.
//!
//! Usage:
//!   aitna parse <file>...        parse each file, report OK / the parse error
//!   aitna parse --json <file>    print the AST as JSON (serde form)
//!   aitna check <file>...        parse + run the semantic checker
//!   aitna check --json <file>    one JSON envelope per file (parse + diags)

use std::path::Path;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  \
         aitna parse [--json] <file>...   parse Aitna source (--json: dump the AST)\n  \
         aitna check [--json] <file>...   parse + semantic-check (--json: envelope per file)\n  \
         aitna ir [--check] <wire.json>...  read an aitna_ir wire (--check: verify round-trip)\n"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return usage();
    }
    let cmd = args[0].as_str();
    let rest = &args[1..];
    match cmd {
        "parse" => cmd_parse(rest),
        "check" => cmd_check(rest),
        "ir" => cmd_ir(rest),
        "-h" | "--help" | "help" => {
            usage();
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("aitna: unknown command {other:?}");
            usage()
        }
    }
}

/// `aitna ir <wire.json>...` — read an `aitna_ir` wire file and re-emit it in
/// canonical form (validates the version + confirms a lossless round-trip).
fn cmd_ir(args: &[String]) -> ExitCode {
    let check = args.iter().any(|a| a == "--check");
    let files: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if files.is_empty() {
        return usage();
    }
    let mut had_error = false;
    for path in files {
        let text = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
        };
        match aitna_core::ir::AssetIR::from_wire(&text) {
            Ok(ir) => {
                let wire = ir.to_wire();
                if check {
                    if wire == text {
                        println!("{path}: OK — round-trips byte-for-byte");
                    } else {
                        eprintln!("{path}: DRIFT — re-emitted wire differs");
                        had_error = true;
                    }
                } else {
                    print!("{wire}");
                }
            }
            Err(e) => {
                eprintln!("{path}: {e}");
                had_error = true;
            }
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `aitna check [--json] <file>...` — parse each file and run the full semantic
/// checker, reporting diagnostics.
///
/// Faithful to the Python `check_file` / `check_text`: it runs BOTH checker
/// layers the reference runs in one pass — the AST-shape rules
/// (`checker::check`: E-BIND / E-RANGE-CHAIN / E-FINISH-NOWITH / E-RELIEF-NODEPTH)
/// and the semantic layer (`sem::check_in`), concatenated into one diagnostic
/// list. `sem::check_in` is given `base_dir` = the file's parent directory, so
/// `import`s resolve exactly as the reference resolves them relative to the
/// source file's directory.
///
/// `--json` prints one envelope per file so a caller can tell a *parse reject*
/// (`{"parsed": false, "parse_error": …}`) apart from a *parsed-with-diagnostics*
/// result (`{"parsed": true, "diags": [{"code", "msg"}, …]}`). This distinction
/// is what the Python↔Rust differential fuzzer keys on.
fn cmd_check(args: &[String]) -> ExitCode {
    let as_json = args.iter().any(|a| a == "--json");
    let files: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if files.is_empty() {
        return usage();
    }
    let mut had_error = false;
    for path in files {
        let src = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
        };
        match aitna_core::parse(&src) {
            Ok(prog) => {
                // base_dir = the file's parent directory (faithful to Python
                // `check_file`). Bare file with no imports → identical to
                // `sem::check`.
                let base_dir = Path::new(path).parent().unwrap_or_else(|| Path::new("."));
                // The reference emits both layers in a single list. checker::check
                // owns the four AST-shape codes; sem::check_in never emits those,
                // so a plain concatenation matches without double-counting.
                let shape = aitna_core::checker::check(&prog);
                let sem = aitna_core::sem::check_in(&prog, base_dir);
                if as_json {
                    let mut objs: Vec<serde_json::Value> = Vec::new();
                    for d in &shape {
                        objs.push(serde_json::json!({"code": d.code.label(), "msg": d.msg}));
                    }
                    for d in &sem {
                        objs.push(serde_json::json!({"code": d.code, "msg": d.msg}));
                    }
                    let env = serde_json::json!({"parsed": true, "diags": objs});
                    println!("{env}");
                } else {
                    let n = shape.len() + sem.len();
                    let mut codes: Vec<&str> =
                        shape.iter().map(|d| d.code.label()).collect();
                    codes.extend(sem.iter().map(|d| d.code));
                    if n == 0 {
                        println!("{path}: OK — no diagnostics");
                    } else {
                        println!("{path}: {n} diagnostic(s) — {}", codes.join(", "));
                    }
                }
            }
            Err(e) => {
                if as_json {
                    let env = serde_json::json!({
                        "parsed": false,
                        "parse_error": format!("{e:?}"),
                    });
                    println!("{env}");
                } else {
                    println!("{path}: REJECT — {e:?}");
                }
                // A parse reject is a legitimate verdict for `check` (the harness
                // reads the envelope), not a process error — mirror `cmd_parse`'s
                // exit convention only for the non-JSON path.
                if !as_json {
                    had_error = true;
                }
            }
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_parse(args: &[String]) -> ExitCode {
    let as_json = args.iter().any(|a| a == "--json");
    let files: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if files.is_empty() {
        return usage();
    }
    let mut had_error = false;
    for path in files {
        let src = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("aitna: {path}: {e}");
                had_error = true;
                continue;
            }
        };
        match aitna_core::parse(&src) {
            Ok(prog) => {
                if as_json {
                    match serde_json::to_string_pretty(&prog) {
                        Ok(j) => println!("{j}"),
                        Err(e) => {
                            eprintln!("aitna: {path}: serialize: {e}");
                            had_error = true;
                        }
                    }
                } else {
                    println!("{path}: OK — {} toplevel(s)", prog.len());
                }
            }
            Err(e) => {
                eprintln!("{path}: REJECT — {e:?}");
                had_error = true;
            }
        }
    }
    if had_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
