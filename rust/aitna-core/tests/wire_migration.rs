//! The wire MIGRATION to the current wire (texture-sort plan §13), the twin of
//! `_test_migration` in `aitna/test_ir_wire.py`: 3.x → 5.0 and 4.x → 5.0.
//!
//! Each fixture in `aitna/golden/ir_wire_3x_fixtures/` is a 3.x wire golden
//! copied byte for byte from the commit before the 4.0 release. The test
//! migrates it with [`AssetIR::migrate`] and compares the result with
//! the current golden of the same asset, after it removes the two things a 3.x wire
//! cannot hold: every `Xf.place` mark, and the `null` of each unstated
//! material channel (each MaterialDef is completed). Every other value must be
//! equal.

use std::path::{Path, PathBuf};

use aitna_core::ir::AssetIR;
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn load(rel: &str) -> Value {
    let text = std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    serde_json::from_str(&text).unwrap()
}

/// The 4.0 wire `v` less its `Xf.place` marks, with each MaterialDef completed.
fn strip_4_only(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(strip_4_only).collect()),
        Value::Object(m) => {
            let tag = m.get("$").and_then(Value::as_str);
            let mut out = serde_json::Map::new();
            for (k, x) in m {
                if tag == Some("Xf") && k == "place" {
                    continue;
                }
                out.insert(k.clone(), strip_4_only(x));
            }
            if tag == Some("MaterialDef") {
                aitna_core::geo::complete_object(&mut out);
            }
            Value::Object(out)
        }
        _ => v.clone(),
    }
}

/// (3.x fixture, the 4.0 golden of the same asset)
const FIXTURES: &[(&str, &str)] = &[
    (
        "aitna/golden/ir_wire_3x_fixtures/hazard_bollard.ir.json",
        "aitna/golden/ir_wire/hazard_bollard.ir.json",
    ),
    (
        "aitna/golden/ir_wire_3x_fixtures/hinge_walker.ir.json",
        "aitna/golden/ir_wire/hinge_walker.ir.json",
    ),
    (
        "aitna/golden/ir_wire_3x_fixtures/tex_image_probe.ir.json",
        "aitna/golden/ir_wire_postfreeze/tex_image_probe.ir.json",
    ),
];

#[test]
fn a_3x_wire_migrates_to_the_current_wire_less_place_marks_and_nulls() {
    for (old, new) in FIXTURES {
        let v3 = load(old);
        assert_eq!(v3["aitna_ir"], 3, "{old} is a 3.x fixture");
        let got = AssetIR::migrate(&v3).expect("migrates");
        assert_eq!(got, strip_4_only(&load(new)), "{old}");
        AssetIR::from_wire(&got.to_string()).expect("a 5.0 reader reads the result");
    }
}

/// (4.x fixture, the 5.0 golden of the same asset). 5.0 only added `TexOp`
/// operations, so a migrated 4.x wire EQUALS the 5.0 golden, with nothing
/// removed. The fixtures are the 4.0 goldens of the commit before 5.0.
const FIXTURES_4: &[(&str, &str)] = &[
    (
        "aitna/golden/ir_wire_4x_fixtures/hinge_walker.ir.json",
        "aitna/golden/ir_wire/hinge_walker.ir.json",
    ),
    (
        "aitna/golden/ir_wire_4x_fixtures/tex_image_probe.ir.json",
        "aitna/golden/ir_wire_postfreeze/tex_image_probe.ir.json",
    ),
];

#[test]
fn a_4x_wire_migrates_to_the_current_wire_by_its_header() {
    for (old, new) in FIXTURES_4 {
        let v4 = load(old);
        assert_eq!(v4["aitna_ir"], 4, "{old} is a 4.x fixture");
        let got = AssetIR::migrate(&v4).expect("migrates");
        assert_eq!(got, load(new), "{old}");
        AssetIR::from_wire(&got.to_string()).expect("a 5.0 reader reads the result");
    }
}

#[test]
fn a_5_0_reader_refuses_a_3x_or_4x_wire_and_names_the_migration() {
    for old in [FIXTURES[1].0, FIXTURES_4[0].0] {
        let v = load(old);
        let err = AssetIR::from_wire(&v.to_string()).expect_err("an old wire");
        assert!(err.contains("AssetIR::migrate"), "{err}");
    }
    assert!(
        AssetIR::migrate(&load(FIXTURES[1].1)).is_err(),
        "a 5.0 wire does not migrate"
    );
}
