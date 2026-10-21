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
//!   cargo run -p aitna-wasm --release --example emit_glb -- FILE.aitna OUT.glb \
//!       --target babylon
//!
//! `--clip NAME=chan,chan` is repeatable and takes the syntax of
//! `aitna/bpy/export.py`'s own flag, so one asset exports the same NAMED
//! animations through either path. With no `--clip` the writer emits the ONE
//! seamless whole-asset loop, named `loop`, and nothing about the file changes.
//!
//! `--target PROFILE` names the CONSUMER this GLB is lowered for
//! (`aitna_core::profile`). The default is `generic` — core glTF 2.0, the
//! floor every consumer reads — so an export that names no target is the file
//! this tool always produced. A pointer-capable target additionally gets the
//! material motion glTF core cannot carry. Either way the tool prints, on
//! stderr, what the output requires of its consumer.

use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!("usage: emit_glb FILE.aitna OUT.glb [--clip NAME=chan1,chan2 …] [--target PROFILE]");
    eprintln!("  --target: {}", aitna_core::profile::names().join(", "));
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positional: Vec<&str> = Vec::new();
    // Declaration order is the clip order, so this is a list, not a map.
    let mut clips: Vec<serde_json::Value> = Vec::new();
    let mut target: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--target" {
            let Some(want) = args.get(i + 1) else {
                return usage();
            };
            // Refuse an unknown profile HERE, with the list — the caller must
            // not learn from a silently weaker file that its word was wrong.
            if aitna_core::profile::by_name(want).is_none() {
                eprintln!("emit_glb: unknown --target `{want}`");
                eprintln!("  valid: {}", aitna_core::profile::names().join(", "));
                return ExitCode::FAILURE;
            }
            target = Some(want.clone());
            i += 2;
            continue;
        }
        if a == "--clip" {
            let Some(spec) = args.get(i + 1) else {
                return usage();
            };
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
    let res = aitna_wasm::realize_glb(&src, file, "", clips_json, target);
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
        // The CAPABILITY REPORT (DECISIONS, "GLB export lowers per TARGET
        // CONSUMER PROFILE"): what this file requires of its consumer. It
        // prints on EVERY export, including `generic`, because "this output
        // needs nothing beyond core glTF" is the fact a caller most wants
        // confirmed.
        let t = &v["target"];
        if let Some(p) = t["profile"].as_str() {
            let exts: Vec<&str> = t["extensions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e.as_str())
                .collect();
            eprintln!(
                "target {p}: requires {}",
                if exts.is_empty() {
                    "core glTF 2.0 only".into()
                } else {
                    exts.join(" + ")
                }
            );
            let n = t["pointer_channels"].as_u64().unwrap_or(0);
            if n > 0 {
                let mats: Vec<&str> = t["materials_animated"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| m.as_str())
                    .collect();
                eprintln!(
                    "  {n} KHR_animation_pointer channel(s) on material(s) {} — a \
                     consumer that reads no pointer shows the baked snapshot instead",
                    mats.join(", ")
                );
            }
        }
    }
    println!("{}", res.review());
    ExitCode::SUCCESS
}
