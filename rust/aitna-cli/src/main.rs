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

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  \
         aitna parse [--json] <file>...   parse Aitna source (--json: dump the AST)\n  \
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
