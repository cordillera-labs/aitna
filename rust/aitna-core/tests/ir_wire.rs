//! IR wire-format conformance (Phase D1 — the wire model + codec).
//!
//! `tests/ir_wire_passthrough` answers the formatting question: does serde_json's
//! `to_string_pretty` (sorted keys, 2-space indent) byte-match Python's
//! `json.dumps(sort_keys=True, indent=2, ensure_ascii=False)` for the committed
//! goldens? If so, the Rust IR emitter can produce byte-identical wire.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

fn wire_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/golden/ir_wire")
        .canonicalize()
        .expect("ir_wire dir")
}

fn goldens() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in fs::read_dir(wire_dir()).expect("read ir_wire") {
        let p = e.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("json") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            out.push((name, fs::read_to_string(&p).unwrap()));
        }
    }
    out.sort();
    assert!(out.len() >= 7, "expected the ir_wire goldens, got {}", out.len());
    out
}

/// Python wrote the goldens with `json.dumps(..., indent=2) + "\n"`; serde_json's
/// `to_string_pretty` also uses 2-space indent, and its default Map is sorted —
/// so a parse→pretty-print round-trip should reproduce the bytes exactly.
#[test]
fn ir_wire_passthrough_is_byte_exact() {
    let mut diffs = Vec::new();
    for (name, text) in goldens() {
        let v: Value = serde_json::from_str(&text).expect("parse golden");
        let reemit = serde_json::to_string_pretty(&v).unwrap() + "\n";
        if reemit != text {
            // find first differing line for a compact report
            let (a, b): (Vec<&str>, Vec<&str>) = (text.lines().collect(), reemit.lines().collect());
            let first = (0..a.len().max(b.len()))
                .find(|&i| a.get(i) != b.get(i))
                .unwrap_or(0);
            diffs.push(format!(
                "{name}: first diff at line {}\n  py:   {:?}\n  rust: {:?}",
                first + 1,
                a.get(first),
                b.get(first)
            ));
        }
    }
    assert!(
        diffs.is_empty(),
        "serde_json formatting diverged from Python for {} golden(s):\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}

/// The typed model is lossless AND byte-exact: deserialize each golden into the
/// typed `AssetIR`, re-emit via `to_wire`, and assert byte-identical to the
/// golden. This proves the wire model captures every field (a dropped field
/// would change the re-emitted bytes) and that the emitter reproduces Python's
/// exact wire — the contract the IDE/wasm build depend on. Needs `--features serde`.
#[cfg(feature = "serde")]
#[test]
fn ir_wire_typed_roundtrip_is_byte_exact() {
    use aitna_core::ir::AssetIR;
    let mut diffs = Vec::new();
    for (name, text) in goldens() {
        let ir = match AssetIR::from_wire(&text) {
            Ok(ir) => ir,
            Err(e) => {
                diffs.push(format!("{name}: from_wire failed: {e}"));
                continue;
            }
        };
        let reemit = ir.to_wire();
        if reemit != text {
            let (a, b): (Vec<&str>, Vec<&str>) = (text.lines().collect(), reemit.lines().collect());
            let first = (0..a.len().max(b.len()))
                .find(|&i| a.get(i) != b.get(i))
                .unwrap_or(0);
            diffs.push(format!(
                "{name}: first diff at line {} (py {} lines, rust {} lines)\n  py:   {:?}\n  rust: {:?}",
                first + 1,
                a.len(),
                b.len(),
                a.get(first),
                b.get(first)
            ));
        }
    }
    assert!(
        diffs.is_empty(),
        "typed AssetIR round-trip diverged for {} golden(s):\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}
