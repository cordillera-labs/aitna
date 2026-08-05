//! Host-side driver for the wasm realize entry: read one `.aitna` file, run
//! [`aitna_wasm::realize_glb`], write `<out>.glb` and print the review JSON.
//!
//! This exists for the smoke differential against `aitna realize --json` (the
//! CLI and the wasm entry share the compile → rest-pose → realize path; the
//! GLB adds only the f64 → f32 cast and the Y-up basis, which the comparator
//! inverts). Usage:
//!
//!   cargo run -p aitna-wasm --release --example emit_glb -- FILE.aitna OUT.glb

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let [_, file, out] = args.as_slice() else {
        eprintln!("usage: emit_glb FILE.aitna OUT.glb");
        return ExitCode::FAILURE;
    };
    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("emit_glb: {file}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let res = aitna_wasm::realize_glb(&src, file, "");
    if let Err(e) = std::fs::write(out, res.glb()) {
        eprintln!("emit_glb: {out}: {e}");
        return ExitCode::FAILURE;
    }
    println!("{}", res.review());
    ExitCode::SUCCESS
}
