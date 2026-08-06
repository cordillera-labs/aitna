//! Host-side driver for the wasm realize entry: read one `.aitna` file, run
//! [`aitna_wasm::realize_glb`], write `<out>.glb` and print the review JSON.
//!
//! This exists for the smoke differential against `aitna realize --json` (the
//! CLI and the wasm entry share the compile → rest-pose → realize path; the
//! GLB adds only the f64 → f32 cast and the Y-up basis, which the comparator
//! inverts). Usage:
//!
//!   cargo run -p aitna-wasm --release --example emit_glb -- FILE.aitna OUT.glb
//!   cargo run -p aitna-wasm --release --example emit_glb -- FILE.aitna OUT.glb \
//!       --clip walk=stride,scan --clip idle=scan
//!
//! `--clip NAME=chan,chan` is repeatable and takes the syntax of
//! `aitna/bpy/export.py`'s own flag, so one asset exports the same NAMED
//! animations through either path. With no `--clip` the writer emits the ONE
//! seamless whole-asset loop, named `loop`, and nothing about the file changes.

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: emit_glb FILE.aitna OUT.glb [--clip NAME=chan1,chan2 …]");
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positional: Vec<&str> = Vec::new();
    // Declaration order is the clip order, so this is a list, not a map.
    let mut clips: Vec<serde_json::Value> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--clip" {
            let Some(spec) = args.get(i + 1) else { return usage() };
            let (name, chans) = spec.split_once('=').unwrap_or((spec.as_str(), ""));
            let channels: Vec<&str> = chans.split(',').filter(|c| !c.is_empty()).collect();
            clips.push(serde_json::json!({ "name": name, "channels": channels }));
            i += 2;
            continue;
        }
        if a.starts_with("--") {
            return usage();
        }
        positional.push(a);
        i += 1;
    }
    let [file, out] = positional.as_slice() else {
        return usage();
    };
    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("emit_glb: {file}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let clips_json = (!clips.is_empty()).then(|| serde_json::json!(clips).to_string());
    let res = aitna_wasm::realize_glb(&src, file, "", clips_json);
    if let Err(e) = std::fs::write(out, res.glb()) {
        eprintln!("emit_glb: {out}: {e}");
        return ExitCode::FAILURE;
    }
    // The `--clip` notes ride the review as `W-ANIM-CLIP` advisories. Print them
    // on stderr too, in `export.py`'s own wording: an author who names a channel
    // the rig does not have must be told, not left reading JSON.
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&res.review()) {
        for a in v["advisories"].as_array().into_iter().flatten() {
            if a["code"] == "W-ANIM-CLIP" {
                if let Some(m) = a["message"].as_str() {
                    eprintln!("{m}");
                }
            }
        }
    }
    println!("{}", res.review());
    ExitCode::SUCCESS
}
