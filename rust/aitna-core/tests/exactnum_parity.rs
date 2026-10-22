//! The exact value layer (`B-ZFIGHT` Part 2) — Rust side of its parity fixture.
//!
//! `aitna/exactnum.py` and `src/exactnum.rs` must give IDENTICAL answers on
//! `grammar_freeze/exact_lowering_cases.json`: the canonical wire form of each
//! value, its correctly rounded f64 (as CPython's `float.hex`), its sign, floor
//! and round, the result of each operation, the trigonometry of each exact
//! angle, and the 16 f64 of each lowered `Mat4` chain with the chain written
//! back in its canonical form. `aitna/test_exactnum.py` grades the Python kernel
//! on the same file.

use aitna_core::exactnum::{self as XN, Exact};
use serde_json::Value;

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../grammar_freeze/exact_lowering_cases.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("JSON")
}

/// CPython's `float.hex`.
fn py_hex(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let bits = f.to_bits();
    let sign = if bits >> 63 == 1 { "-" } else { "" };
    let exp = ((bits >> 52) & 0x7ff) as i64;
    let man = bits & ((1u64 << 52) - 1);
    if exp == 0 && man == 0 {
        return format!("{sign}0x0.0p+0");
    }
    let (lead, e) = if exp == 0 { (0, -1022) } else { (1, exp - 1023) };
    let es = if e >= 0 { format!("+{e}") } else { format!("{e}") };
    format!("{sign}0x{lead}.{man:013x}p{es}")
}

#[test]
fn the_float_hex_matches_cpython() {
    assert_eq!(py_hex(0.1), "0x1.999999999999ap-4");
    assert_eq!(py_hex(1.0), "0x1.0000000000000p+0");
    assert_eq!(py_hex(0.0), "0x0.0p+0");
    assert_eq!(py_hex(f64::from_bits(1)), "0x0.0000000000001p-1022");
}

#[test]
fn the_exact_values_match_the_fixture() {
    let data = fixture();
    assert_eq!(data["constants"]["DEGREE_CEILING"].as_u64(), Some(XN::DEGREE_CEILING));
    for c in data["values"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let e = Exact::from_wire(&c["expr"]).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_eq!(e.to_wire(), c["canon"], "{name}: canonical form");
        assert_eq!(py_hex(e.lower()), c["f64"].as_str().unwrap(), "{name}: lowering");
        assert_eq!(e.sign() as i64, c["sign"].as_i64().unwrap(), "{name}: sign");
        assert_eq!(e.floor().to_string(), c["floor"].as_str().unwrap(), "{name}: floor");
        assert_eq!(e.round_half_even().to_string(), c["round"].as_str().unwrap(), "{name}: round");
        assert_eq!(e.degree(), c["degree"].as_u64().unwrap(), "{name}: degree");
    }
}

#[test]
fn the_operations_match_the_fixture() {
    let data = fixture();
    for c in data["ops"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let x = Exact::from_wire(&c["a"]).unwrap();
        let y = Exact::from_wire(&c["b"]).unwrap();
        let (fx, fy) = (x.lower(), y.lower());
        let op = c["op"].as_str().unwrap();
        let (z, f) = match op {
            "+" => (x.add(&y).ok(), fx + fy),
            "-" => (x.sub(&y).ok(), fx - fy),
            "*" => (x.mul(&y).ok(), fx * fy),
            "/" => (x.div(&y).ok(), fx / fy),
            "%" => (x.rem(&y).ok(), {
                let m = fx % fy;
                if m != 0.0 && ((fy < 0.0) != (m < 0.0)) {
                    m + fy
                } else {
                    m
                }
            }),
            "<" => {
                let t = x.cmp_exact(&y).map(|s| s < 0).unwrap_or(fx < fy);
                (Some(Exact::int(t as i64)), t as i64 as f64)
            }
            "==" => {
                let t = x.cmp_exact(&y).map(|s| s == 0).unwrap_or(fx == fy);
                (Some(Exact::int(t as i64)), t as i64 as f64)
            }
            _ => panic!("{op}"),
        };
        match z {
            Some(z) => {
                assert_eq!(z.to_wire(), c["canon"], "{name}: canonical result");
                assert_eq!(py_hex(z.lower()), c["f64"].as_str().unwrap(), "{name}: f64");
            }
            None => {
                assert_eq!(c["canon"], "inexact", "{name}: the result leaves the scope");
                assert_eq!(py_hex(f), c["f64"].as_str().unwrap(), "{name}: inexact f64");
            }
        }
    }
}

#[test]
fn the_trigonometry_matches_the_fixture() {
    let data = fixture();
    for c in data["trig"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let e = Exact::from_wire(&c["angle"]).unwrap();
        for (fun, key) in [("cos", "cos"), ("sin", "sin")] {
            let v = if fun == "cos" { XN::cos_exact(&e) } else { XN::sin_exact(&e) };
            let (w, f) = match v {
                Some(v) => (v.to_wire(), v.lower()),
                None => (Value::from("inexact"), if fun == "cos" { libm::cos(e.lower()) } else { libm::sin(e.lower()) }),
            };
            assert_eq!(w, c[key], "{name}: {fun}");
            assert_eq!(py_hex(f), c[format!("{key}_f64")].as_str().unwrap(), "{name}: {fun} f64");
        }
        let t = XN::turns_of(&e).map(|t| XN::rat_node(&t)).unwrap_or(Value::Null);
        assert_eq!(t, c["turns"], "{name}: turns");
    }
}

#[test]
fn the_chains_lower_as_the_fixture_says() {
    let data = fixture();
    for c in data["chains"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let m = aitna_core::wire6::mat_from_chain(&c["chain"]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let want: Vec<&str> = c["m"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let got: Vec<String> = m.m.iter().map(|&f| py_hex(f)).collect();
        assert_eq!(got, want, "{name}: the lowering");
        let canon = aitna_core::wire6::chain_wire(m.x.as_ref().unwrap());
        assert_eq!(canon, c["canon"], "{name}: the canonical chain");
    }
}

/// Ruling Q14: equal values computed in different fields write one canonical
/// form; ruling Q13: a node outside the closed set (`inexact` included) is
/// refused.
#[test]
fn equal_values_write_equal_bytes_and_the_set_is_closed() {
    let data = fixture();
    for c in data["equal_bytes"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        for e in c["exprs"].as_array().unwrap() {
            let w = Exact::from_wire(e).unwrap_or_else(|err| panic!("{name}: {err}")).to_wire();
            assert_eq!(w, c["canon"], "{name}: {e}");
        }
    }
    for c in data["refused"].as_array().unwrap() {
        assert!(Exact::from_wire(&c["expr"]).is_err(), "{}: accepted", c["name"]);
    }
}

const PROBE: &str = r#"
probe = shape {
  param w: distance in 0.1..2 = 0.3
  part a = box((0, 0, 0), (w, 0.1 + 0.2, 1)) |> rotz(pi / 4) |> move((0.1, 0.2, 0.3))
  part b = cyl(0.1, floor(w / 0.1) / 10)
  part d = ring(count: 4, radius: 1) of { f: Frame -> cube(0.1) |> move(f.origin) }
  part e = cube(0.2) |> rotate(pi / 2, frame(origin: (0.2, 0, 0), normal: (0, 1, 0)))
  part g = cube(0.2) |> move((0.4, 0, 0)) |> rotz(pi / 3, about: center)
}
"#;

fn compile_probe(on: bool) -> aitna_core::ir::AssetIR {
    use aitna_core::ast::StmtKind;
    aitna_core::ir6::forced(on, || {
        let prog = aitna_core::parse(PROBE).expect("parse");
        let body = prog
            .iter()
            .find_map(|st| match &st.kind {
                StmtKind::Shape { name, body } if name == "probe" => Some(body.clone()),
                _ => None,
            })
            .expect("shape probe");
        aitna_core::compile::compile_static(
            "probe",
            &body,
            PROBE,
            Some("probe.aitna"),
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .expect("probe compiles")
    })
}

/// The IR 6.0 development switch end to end (`aitna/test_exactnum.py::_switch`):
/// OFF emits 5.x; ON emits 6.0 with exact chains and exact prim params, decides
/// `floor(0.3 / 0.1)` on the exact value, and a 6.0 wire reads back and writes
/// the same bytes.
#[test]
fn the_switch_emits_and_reads_ir_6() {
    let off = compile_probe(false);
    assert_eq!(off.aitna_ir, aitna_core::ir::IR_MAJOR);
    let on = compile_probe(true);
    assert_eq!((on.aitna_ir, on.aitna_ir_minor), (6, 0));
    let wire = aitna_core::ir6::forced(true, || on.to_wire());
    let v: Value = serde_json::from_str(&wire).unwrap();
    let a = &v["parts"][0]["geo"];
    assert_eq!(a["mat"]["x"][0][0], "translate", "{a}");
    assert_eq!(a["child"]["mat"]["x"][0], serde_json::json!(["rot", "z", ["turns", ["rat", "1/8"]]]));
    assert_eq!(a["child"]["child"]["params"]["max"][1], serde_json::json!(["rat", "3/10"]));
    // floor(0.3 / 0.1) = 3 exactly: the height is 3/10 (OFF: 2/10)
    assert_eq!(v["parts"][1]["geo"]["params"]["h"], serde_json::json!(["rat", "3/10"]));
    let off_wire: Value = serde_json::from_str(&off.to_wire()).unwrap();
    assert_eq!(off_wire["parts"][1]["geo"]["params"]["h"], serde_json::json!(0.2));
    // ruling Q15: a frame the IR names exactly stays exact
    let part = |id: &str| v["parts"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["geo"].clone();
    let d = part("d");
    assert_eq!(
        d["items"][1]["child"]["mat"]["x"],
        serde_json::json!([["translate", ["rat", "0"], ["rat", "1"], ["rat", "0"]]]),
        "a stamp Frame binder is exact (move(f.origin) of ring copy 1): {d}"
    );
    let e = part("e");
    assert_eq!(e["child"]["mat"]["x"][0][0], "axis_angle", "rotate(a, frame(...)) is exact: {e}");
    let g = part("g");
    assert_eq!(g["mat"]["x"], serde_json::json!([["translate", ["rat", "2/5"], ["rat", "0"], ["rat", "0"]]]), "about: center is exact: {g}");
    // the 6.0 wire reads back to the same exact values and writes the same bytes
    let again = aitna_core::ir6::forced(true, || {
        aitna_core::ir::AssetIR::from_wire(&wire).expect("a 6.0 reader reads 6.0").to_wire()
    });
    assert_eq!(again, wire);
    // each reader refuses the other major
    assert!(aitna_core::ir6::forced(false, || aitna_core::ir::AssetIR::from_wire(&wire)).is_err());
    assert!(aitna_core::ir6::forced(true, || aitna_core::ir::AssetIR::from_wire(&off.to_wire())).is_err());
}
