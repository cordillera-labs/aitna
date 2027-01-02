//! The wire MIGRATION to the current wire (texture-sort plan §13), the twin of
//! `_test_migration` in `aitna/test_ir_wire.py`: 3.x to 8.x → 9.0.
//!
//! IR 6.0 writes exact values, so each comparison reads the current golden
//! LOWERED to f64 ([`lower_6`]) and allows the one rounding of each exact value
//! ([`same_lowered`]); an older wire held the f64 arithmetic.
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

/// The current golden `rel`, less what no migration can write, because an old wire does not hold
/// it: the `label` of a material (AF-454), and the `domain` of a joint that a formula drives
/// (AF-433).
fn fresh(rel: &str, migrated: &Value) -> Value {
    fn walk(v: &mut Value) {
        match v {
            Value::Array(a) => a.iter_mut().for_each(walk),
            Value::Object(m) => {
                if m.get("$").and_then(Value::as_str) == Some("MaterialDef") {
                    m.remove("label");
                }
                m.values_mut().for_each(walk);
            }
            _ => {}
        }
    }
    let mut v = fresh_9(rel, migrated);
    walk(&mut v);
    v
}

/// `fresh` for a 9.x wire, which holds the `label`.
fn fresh_9(rel: &str, migrated: &Value) -> Value {
    let mut v = load(rel);
    for (j, old) in v["joints"].as_array_mut().unwrap().iter_mut().zip(migrated["joints"].as_array().unwrap()) {
        if old["domain"].is_null() && j["drivers"] != serde_json::json!([]) {
            j["domain"] = Value::Null;
        }
    }
    v
}

/// The node names of an exact expression on the 6.0 wire (opsem §7.1).
const NODES: &[&str] = &["rat", "turns", "pi", "sqrt", "cospi", "sinpi", "add", "mul", "neg", "inv"];

/// `test_ir_wire.py::_lower_6`: a 6.0 wire in the f64 form an older wire holds.
fn lower_6(v: &Value) -> Value {
    match v {
        Value::Array(a) => {
            if let Some(Value::String(h)) = a.first() {
                if NODES.contains(&h.as_str()) {
                    let e = aitna_core::exactnum::Exact::from_wire(v).expect("an exact expression");
                    return serde_json::json!(e.lower());
                }
            }
            Value::Array(a.iter().map(lower_6).collect())
        }
        Value::Object(m) => {
            if m.get("$").and_then(Value::as_str) == Some("Mat4") {
                if let Some(chain) = m.get("x") {
                    let mat = aitna_core::wire6::mat_from_chain(chain).expect("a chain");
                    return serde_json::json!({"$": "Mat4", "m": mat.m.to_vec()});
                }
            }
            let mut out = serde_json::Map::new();
            for (k, x) in m {
                if k == "x" && !m.contains_key("$") {
                    continue; // a joint's or an anchor's exact record
                }
                if k == "param_values" {
                    let pv = x
                        .as_object()
                        .unwrap()
                        .iter()
                        .map(|(n, p)| {
                            let low = match p {
                                Value::String(_) => {
                                    serde_json::json!(aitna_core::exactnum::param_value(p).unwrap().f())
                                }
                                other => lower_6(other),
                            };
                            (n.clone(), low)
                        })
                        .collect();
                    out.insert(k.clone(), Value::Object(pv));
                    continue;
                }
                out.insert(k.clone(), lower_6(x));
            }
            Value::Object(out)
        }
        _ => v.clone(),
    }
}

/// `a == b`, except that two numbers may differ by the rounding of an exact
/// value (4 ulps). `None` when they differ otherwise.
fn same_lowered(a: &Value, b: &Value) -> Option<usize> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64()?, y.as_f64()?);
            if x == y {
                return Some(0);
            }
            let ulp = |v: f64| {
                let v = v.abs();
                f64::from_bits(v.to_bits() + 1) - v
            };
            (((x - y).abs()) <= 4.0 * ulp(x.abs().max(y.abs()))).then_some(1)
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).try_fold(0, |n, (p, q)| Some(n + same_lowered(p, q)?))
        }
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
            x.iter().try_fold(0, |n, (k, p)| Some(n + same_lowered(p, y.get(k)?)?))
        }
        _ => (a == b).then_some(0),
    }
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
        assert!(same_lowered(&got, &strip_4_only(&lower_6(&fresh(new, &got)))).is_some(), "{old}");
        AssetIR::from_wire(&got.to_string()).expect("the reader reads the result");
    }
}

/// (4.x fixture, the current golden of the same asset). 5.0 only added `TexOp`
/// operations, so a migrated 4.x wire equals the golden lowered, with nothing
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
        assert!(same_lowered(&got, &lower_6(&fresh(new, &got))).is_some(), "{old}");
        AssetIR::from_wire(&got.to_string()).expect("the reader reads the result");
    }
}

/// (5.x fixture, the 6.0 golden of the same asset). A 5.x wire is valid 6.0
/// content, so the migration changes only the header, and the result equals
/// the 6.0 golden lowered. The fixtures are the 5.0 goldens of the commit
/// before 6.0.
const FIXTURES_5: &[(&str, &str)] = &[
    (
        "aitna/golden/ir_wire_5x_fixtures/hinge_walker.ir.json",
        "aitna/golden/ir_wire/hinge_walker.ir.json",
    ),
    (
        "aitna/golden/ir_wire_5x_fixtures/tex_image_probe.ir.json",
        "aitna/golden/ir_wire_postfreeze/tex_image_probe.ir.json",
    ),
];

#[test]
fn a_5x_wire_migrates_to_the_current_wire_by_its_header() {
    for (old, new) in FIXTURES_5 {
        let v5 = load(old);
        assert_eq!(v5["aitna_ir"], 5, "{old} is a 5.x fixture");
        let got = AssetIR::migrate(&v5).expect("migrates");
        assert_eq!(got["aitna_ir"], 10);
        let mut header_only = v5.clone();
        header_only["aitna_ir"] = serde_json::json!(10);
        header_only["aitna_ir_minor"] = serde_json::json!(aitna_core::ir::IR_MINOR);
        assert_eq!(got, header_only, "{old}: only the header changes");
        assert!(same_lowered(&got, &lower_6(&fresh(new, &got))).is_some(), "{old}");
        AssetIR::from_wire(&got.to_string()).expect("the reader reads the result");
    }
}

#[test]
fn a_6x_to_a_9x_wire_migrates_to_the_current_wire_by_the_header() {
    // 7.0 only added the node `LoftN` and 8.0 only added to the patterns, and no copy of
    // the fixtures has a `travel` joint or a finish on its faces and no sweep has a law, so the result
    // EQUALS the current golden
    for (old, new) in FIXTURES_5 {
        for major in [6, 7, 8, 9] {
            let v = load(&old.replace("5x", &format!("{major}x")));
            assert_eq!(v["aitna_ir"], major, "{old}");
            let got = AssetIR::migrate(&v).expect("migrates");
            let want = if major < 9 { fresh(new, &got) } else { fresh_9(new, &got) };
            assert_eq!(got, want, "{old}");
        }
    }
}

/// 10.0 added the corners of a `Sweep`. A 9.x wire has none, and the migration does not guess them: the
/// result is the current golden less its `corners`.
#[test]
fn a_9x_sweep_with_a_sharp_corner_migrates_with_no_corners() {
    fn less_corners(v: &mut Value, n: &mut usize) {
        match v {
            Value::Array(a) => a.iter_mut().for_each(|x| less_corners(x, n)),
            Value::Object(o) => {
                *n += usize::from(o.get("$").is_some_and(|t| t == "Sweep") && o.remove("corners").is_some());
                o.values_mut().for_each(|x| less_corners(x, n));
            }
            _ => {}
        }
    }
    let old = load("aitna/golden/ir_wire_9x_fixtures/region_finish_probe.ir.json");
    let mut new = load("aitna/golden/ir_wire_postfreeze/region_finish_probe.ir.json");
    let mut n = 0;
    less_corners(&mut new, &mut n);
    assert!(n > 0, "the golden has a corner");
    assert_eq!(AssetIR::migrate(&old).expect("migrates"), new);
}

/// AF-431: an 8.x wire has `arm::stud::dome` where the part is `arm::stud__dome`.
#[test]
fn a_finish_target_of_an_older_wire_becomes_the_id_of_its_part() {
    let new = load("aitna/golden/ir_wire_postfreeze/nested_finish_probe.ir.json");
    let mut old = new.clone();
    old["aitna_ir"] = serde_json::json!(8);
    let mut moved = 0;
    for f in old["finishes"].as_array_mut().unwrap() {
        let id = f["target"][1].as_str().unwrap().to_string();
        f["target"][1] = id.replace("__dome", "::dome").replace("__shaft", "::shaft").into();
        moved += usize::from(f["target"][1] != id.as_str());
    }
    assert_eq!(moved, 6);
    assert_eq!(AssetIR::migrate(&old).expect("migrates"), new);
}

#[test]
fn the_reader_refuses_an_older_wire_and_names_the_migration() {
    let v6 = "aitna/golden/ir_wire_6x_fixtures/hinge_walker.ir.json";
    let v7 = "aitna/golden/ir_wire_7x_fixtures/hinge_walker.ir.json";
    let v8 = "aitna/golden/ir_wire_8x_fixtures/hinge_walker.ir.json";
    let v9 = "aitna/golden/ir_wire_9x_fixtures/hinge_walker.ir.json";
    for old in [FIXTURES[1].0, FIXTURES_4[0].0, FIXTURES_5[0].0, v6, v7, v8, v9] {
        let v = load(old);
        let err = AssetIR::from_wire(&v.to_string()).expect_err("an old wire");
        assert!(err.contains("AssetIR::migrate"), "{err}");
    }
    assert!(AssetIR::migrate(&load(FIXTURES[1].1)).is_err(), "a wire of today does not migrate");
    // an older reader gets this message for a newer file, so it names both and the repair
    let mut newer = load(FIXTURES[1].1);
    newer["aitna_ir"] = serde_json::json!(11);
    let err = AssetIR::from_wire(&newer.to_string()).expect_err("a newer wire");
    for word in ["major 11", "10.x", "newer Aitna"] {
        assert!(err.contains(word), "{err}");
    }
}
