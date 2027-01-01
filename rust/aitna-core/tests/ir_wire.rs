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

/// The typed Geo IR model round-trips every symbolic geo payload (each part's
/// `geo` subtree and each top-level `finish`) losslessly: deserialize the wire
/// value into `geo::Geo`, re-serialize, and assert Value-equality against the
/// original. This proves the typed geometry model (the tree the evaluator will
/// build) matches the wire — the data-model half of the compile_ir port (D2).
#[test]
fn geo_typed_roundtrip_matches_wire() {
    use aitna_core::geo::Geo;
    use serde_json::Value;

    let mut checked = 0usize;
    let mut diffs = Vec::new();
    let mut check = |label: String, original: &Value| {
        // null geo (e.g. an anchor-only part) has nothing to model.
        if original.is_null() {
            return;
        }
        // a 6.0 geo payload reads through `wire6::read` and writes back
        // through `wire6::emit`
        let mut read = original.clone();
        if let Err(e) = aitna_core::wire6::read(&mut read) {
            diffs.push(format!("{label}: wire6 read failed: {e}"));
            return;
        }
        match serde_json::from_value::<Geo>(read) {
            Ok(g) => {
                let mut back = serde_json::to_value(&g).expect("geo serializes");
                aitna_core::wire6::emit(&mut back);
                if &back != original {
                    diffs.push(format!("{label}: geo round-trip differs"));
                }
            }
            Err(e) => diffs.push(format!("{label}: geo deserialize failed: {e}")),
        }
    };

    for (name, text) in goldens() {
        let root: Value = serde_json::from_str(&text).unwrap();
        if let Some(parts) = root["parts"].as_array() {
            for p in parts {
                let id = p["id"].as_str().unwrap_or("?");
                check(format!("{name}:{id}.geo"), &p["geo"]);
                checked += 1;
            }
        }
        if let Some(fins) = root["finishes"].as_array() {
            for (i, fnode) in fins.iter().enumerate() {
                check(format!("{name}:finish[{i}]"), fnode);
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "no geo payloads exercised");
    assert!(
        diffs.is_empty(),
        "typed Geo model diverged for {} payload(s):\n{}",
        diffs.len(),
        diffs.join("\n")
    );
}

/// Round-trip cases for the `Geo` variants added after the pre-freeze
/// `golden/ir_wire` set was frozen. `geo_typed_roundtrip_matches_wire` sweeps only
/// those goldens, so a NEW node kind has no coverage there — and `Geo`
/// deserialization is documented to loud-error on an unmodeled tag, which is
/// exactly the failure this pins. Each literal below is the wire the REFERENCE
/// emits (`geo_to_json` walks every dataclass field, so `None`/empty fields ride
/// too).
#[test]
fn geo_typed_roundtrip_covers_post_freeze_node_kinds() {
    use aitna_core::geo::Geo;
    use serde_json::Value;

    let cases: &[(&str, &str)] = &[
        // `bridge(a, b)` — a zero-DOF auto-face loft between two SOLIDS.
        (
            "Bridge",
            r#"{"$": "Bridge",
                "a": {"$": "Prim", "kind": "cyl", "params": {"h": 0.04, "r": 0.1}},
                "b": {"$": "Prim", "kind": "cyl", "params": {"h": 0.04, "r": 0.06}}}"#,
        ),
        // `bend(s, along: p, up: d)` — the straight solid and the exact curve.
        (
            "Bend",
            r#"{"$": "Bend", "at": 0.5, "child": {"$": "Prim", "kind": "box", "params": {"max": [0.5, 0.1, 0.1], "min": [-0.5, -0.1, -0.1]}},
                "path": [{"$": "Line", "a": [0.0, 0.0, 0.0], "b": [1.0, 0.0, 0.0]}], "up": [0.0, 0.0, 1.0]}"#,
        ),
        // `loft([a, b, c])` — the sections, their matched exact curves, `ruled`. An
        // ellipse is an `Arc` whose `u` is not a unit vector.
        (
            "LoftN",
            r#"{"$": "LoftN", "ruled": false,
                "sections": [{"$": "Prim", "kind": "disc", "params": {"r": 1.0}},
                             {"$": "Path", "pts": [[1.0, 0.0, 1.0], [-1.0, 0.0, 1.0]]},
                             {"$": "Prim", "kind": "disc", "params": {"r": 2.0}}],
                "curves": [[{"$": "Arc", "center": [0.0, 0.0, 0.0], "radius": 1.0, "a0": 0.0,
                             "a1": 3.0, "u": [2.0, 0.0, 0.0], "v": [0.0, 1.0, 0.0]}],
                           [{"$": "Line", "a": [1.0, 0.0, 1.0], "b": [-1.0, 0.0, 1.0]}],
                           [{"$": "Line", "a": [2.0, 0.0, 2.0], "b": [-2.0, 0.0, 2.0]}]]}"#,
        ),
        // A `Bridge` with both slots empty — the dataclass defaults are `None`.
        ("Bridge/empty", r#"{"$": "Bridge", "a": null, "b": null}"#),
        // `|> fracture` — a pure param record. `seed` is a FLOAT (the evaluator
        // always writes `float(...)`), the four counts are ints.
        (
            "Fracture",
            r#"{"$": "Fracture",
                "child": {"$": "Prim", "kind": "cyl", "params": {"h": 0.3, "r": 0.2}},
                "dist": "poisson", "count": 7,
                "nx": 2, "ny": 1, "nz": 1,
                "gap": 0.008, "seed": 3.0}"#,
        ),
        // `edges x` — ALL FIVE fields ride the wire, three of them null here.
        (
            "Edges",
            r#"{"$": "Edges",
                "child": {"$": "Prim", "kind": "cyl", "params": {"h": 0.3, "r": 0.2}},
                "by": "all", "vec": null, "other": null, "index": null}"#,
        ),
        // The filtered form, and the `other`/`index` slots the `∂` family fills.
        (
            "Edges/shared",
            r#"{"$": "Edges",
                "child": {"$": "Prim", "kind": "sphere", "params": {"r": 0.2}},
                "by": "shared", "vec": [0.0, 0.0, 1.0],
                "other": {"$": "Edges", "child": null, "by": "boundary",
                          "vec": null, "other": null, "index": null},
                "index": 2}"#,
        ),
        // `weld a b fillet:r` — the ∪-fold bundle. `items` is `_flatten` order and
        // BOTH fields ride the wire (`geo_to_json` walks every dataclass field).
        (
            "Weld",
            r#"{"$": "Weld",
                "items": [{"$": "Prim", "kind": "cyl", "params": {"h": 0.3, "r": 0.2}},
                          {"$": "Prim", "kind": "sphere", "params": {"r": 0.1}}],
                "fillet": 0.05}"#,
        ),
        // An EMPTY bundle (every operand was a dropped FrameSet) and the default
        // fillet still serialize — `items: []` is not elided.
        ("Weld/empty", r#"{"$": "Weld", "items": [], "fillet": 0.0}"#),
        // `smoothmin a b k:` — the binary field blend.
        (
            "Smin",
            r#"{"$": "Smin",
                "a": {"$": "Prim", "kind": "cyl", "params": {"h": 0.7, "r": 0.12}},
                "b": {"$": "Prim", "kind": "sphere", "params": {"r": 0.2}},
                "k": 0.05}"#,
        ),
        // Both operand slots default to `None` on the dataclass and still ride.
        ("Smin/empty", r#"{"$": "Smin", "a": null, "b": null, "k": 0.05}"#),
        // `offset(x, d)` — a NEGATIVE distance shrinks; the field is a plain float.
        (
            "Offset",
            r#"{"$": "Offset",
                "child": {"$": "Prim", "kind": "cyl", "params": {"h": 0.6, "r": 0.1}},
                "distance": -0.02}"#,
        ),
        ("Offset/empty", r#"{"$": "Offset", "child": null, "distance": 0.0}"#),
    ];

    let mut diffs = Vec::new();
    for (label, text) in cases {
        let original: Value = serde_json::from_str(text).expect("case parses");
        match serde_json::from_value::<Geo>(original.clone()) {
            Ok(g) => {
                let back = serde_json::to_value(&g).expect("geo serializes");
                if back != original {
                    diffs.push(format!("{label}: round-trip differs\n  got {back}"));
                }
            }
            Err(e) => diffs.push(format!("{label}: deserialize failed: {e}")),
        }
    }
    assert!(
        diffs.is_empty(),
        "post-freeze Geo node kinds diverged:\n{}",
        diffs.join("\n")
    );
}
