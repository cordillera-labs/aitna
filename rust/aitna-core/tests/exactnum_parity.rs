//! The exact value layer (`W-ZFIGHT` Part 2) — Rust side of its parity fixture.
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

/// `hash` and `rand` match the reference (`exactnum.hash01` / `rand`). The
/// values are CPython's.
#[test]
fn hash_and_rand_match_the_reference() {
    use aitna_core::exactnum::Num;
    let f = |v: f64| Num::from(v);
    let q = |n: i64, d: i64| Num::exact(Exact::rat(num_rational::BigRational::new(n.into(), d.into())));
    // an INEXACT input quantizes on its f64; the result lowers exactly
    let off = |args: &[Num]| XN::hash01_num(args).unwrap().f();
    assert_eq!(off(&[f(3.0)]), 0.4312838015612215);
    assert_eq!(off(&[f(0.5), f(2.0)]), 0.7675248018931597);
    assert_eq!(off(&[f(-1.25)]), 0.13291156548075378);
    assert_eq!(off(&[f(1e12)]), 0.9433934392873198);
    // 0.5015 * 1000.0 is 501.49999999999994 in f64: the f64 quantizes to 501
    assert_eq!(off(&[f(0.5015)]), 0.8581603900529444);
    let r = XN::rand_num(&f(1.0), &f(2.0), &[f(7.0), f(3.0)]).unwrap().f();
    assert_eq!(r, 1.3917438830249012);
    assert!(XN::hash01_num(&[f(f64::NAN)]).is_err());
    // an exact input quantizes on its exact value (1003/2000 * 1000 is the
    // tie 501.5, to even 502), and the result is the exact h / 2^32
    let on = |args: &[Num]| XN::hash01_num(args).unwrap();
    assert_eq!(on(&[q(1003, 2000)]).ex(), q(247441917, 1073741824).ex());
    assert_eq!(on(&[f(0.5015)]).ex(), q(1842885405, 2147483648).ex());
    assert_eq!(on(&[q(-5, 4)]).ex(), q(570850827, 4294967296).ex());
    let r = XN::rand_num(&q(1, 1), &q(2, 1), &[q(7, 1)]).unwrap();
    assert_eq!(r.ex(), q(3784442869, 2147483648).ex());
    // the evaluator calls them: `cube(hash(3))` is a cube of the hash (the
    // reference writes the same half-size)
    let src = "h = shape {\n  part p = cube(hash(3))\n}\n";
    let prog = aitna_core::parse(src).expect("parse");
    let body = match &prog[0].kind {
        aitna_core::ast::StmtKind::Shape { body, .. } => body.clone(),
        _ => panic!("a shape"),
    };
    let ir = aitna_core::compile::compile_static("h", &body, src, None, &Default::default(), &prog)
        .expect("compiles");
    let wire = ir.to_wire();
    // a cube of size s is the box of half-size s / 2: hash(3) = 1852349823 / 2^32
    assert!(wire.contains("1852349823/8589934592"), "{wire}");
}

/// Exact joint pivots, axes and rests (ruling Q16); the twin of
/// `test_exactnum.py::JOINT_SRC`, pinning the same records.
const JOINT_SRC: &str = r#"knuckle = shape {
  param bend: angle in 0..tau = 0.1
  part link = box((0, -0.05, -0.05), (0.3, 0.05, 0.05))
  anchor ax = axis(segment((0.1, 0, 0.3), (0.1, 0.2, 0.3)))
  joint flex = hinge link to:ax -> b = bend
}

exact_joint_probe = shape {
  param drive: ratio in 0..1 = 0.3
  param turn: ratio in 0..1 = 0.125
  part base = box((-0.5, -0.5, 0), (0.5, 0.5, 0.1))
  part car = cube((0.2, 0.1, 0.1))
  part lid = box((0, 0, 0), (0.4, 0.4, 0.02))
  part arm = cube((0.1, 0.1, 0.3))
  part flap = cube((0.1, 0.02, 0.1))
  anchor rail = segment((0.1, 0, 0), (0.4, 0, 0))
  anchor seat = frame(origin: (0.2, 0.1, 0.7), normal: (0, 0, 1))
  let hinge_f = pivot((0.25, 0, 0.1), about: (1, 1, 0))
  joint ride = slide car to:rail -> p = drive
  joint open = hinge lid to:hinge_f.normal reversed -> o = turn
  joint lean = hinge arm to:seat.up -> l: angle in 0..pi rest: pi / 4
  joint wag = hinge flap to:axis((0, 1, 0)) -> w: angle in 0..1 rest: 0.3
  part left = knuckle(bend: 0.2) |> move((0.1, 0.2, 0.3))
  part pair = mirror(axis: x) of { knuckle(bend: 0.3) }
}
"#;

const JOINT_X: &[(&str, &str)] = &[
    ("ride", r#"{"axis": [["rat", "3/10"], ["rat", "0"], ["rat", "0"]], "pivot": [["rat", "1/4"], ["rat", "0"], ["rat", "0"]], "rest": ["rat", "9/100"]}"#),
    ("open", r#"{"axis": [["mul", ["rat", "-1/2"], ["sqrt", ["rat", "2"]]], ["mul", ["rat", "-1/2"], ["sqrt", ["rat", "2"]]], ["rat", "0"]], "pivot": [["rat", "1/4"], ["rat", "0"], ["rat", "1/10"]], "rest": ["mul", ["rat", "1/4"], ["pi"]]}"#),
    ("pair::1__flex", r#"{"axis": [["rat", "0"], ["rat", "-1/5"], ["rat", "0"]], "pivot": [["rat", "-1/10"], ["rat", "1/10"], ["rat", "3/10"]], "rest": ["rat", "3/10"]}"#),
];

const ANCHOR_X: &str = r#"{"axis": [["rat", "0"], ["rat", "0"], ["rat", "1"]], "origin": [["rat", "1/5"], ["rat", "1/10"], ["rat", "7/10"]], "right": [["rat", "1"], ["rat", "0"], ["rat", "0"]], "up": [["rat", "0"], ["rat", "1"], ["rat", "0"]]}"#;

/// A JSON value as CPython's `json.dumps(v, sort_keys=True)` writes it.
fn py_dumps(v: &Value) -> String {
    aitna_core::pyjson::dumps_compact(v)
}

#[test]
fn joints_carry_exact_pivots_axes_and_rests() {
    use aitna_core::ast::StmtKind;
    let prog = aitna_core::parse(JOINT_SRC).expect("parse");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "exact_joint_probe" => Some(body.clone()),
            _ => None,
        })
        .expect("shape");
    let ir = aitna_core::compile::compile_static(
        "exact_joint_probe",
        &body,
        JOINT_SRC,
        None,
        &Default::default(),
        &prog,
    )
    .expect("compiles");
    let on: Value = serde_json::from_str(&ir.to_wire()).expect("json");
    let joint = |w: &Value, id: &str| -> Value {
        w["joints"].as_array().unwrap().iter().find(|j| j["id"] == id).cloned().expect(id)
    };
    for (id, want) in JOINT_X {
        assert_eq!(py_dumps(&joint(&on, id)["x"]), *want, "joint {id}");
    }
    // the lowering of the exact chord 0.4 - 0.1 = 3/10 (not 0.30000000000000004)
    assert_eq!(joint(&on, "ride")["axis"][0], 0.3);
    let seat = on["anchors"].as_array().unwrap().iter().find(|a| a["id"] == "seat").unwrap();
    assert_eq!(py_dumps(&seat["x"]), ANCHOR_X);
    // a 6.0 wire with exact records reads back and writes the same bytes
    let wire = serde_json::to_string(&on).unwrap();
    let again = aitna_core::ir::AssetIR::from_wire(&wire).expect("reads").to_wire();
    assert_eq!(serde_json::from_str::<Value>(&again).unwrap(), on);
}

/// Two `where` predicates that hold on the exact values and fail on the f64
/// ones (`test_exactnum.py::WHERE_SRC`).
const WHERE_SRC: &str = r#"
tie = shape {
  param a: distance in 0..1 = 0.1
  param b: distance in 0..1 = 0.2
  let s = a + b
  where s == 0.3
  where sqrt(2) * sqrt(2) == 2
  part p = cube(s)
}
"#;

/// The checker's `where` fold decides a tie as the evaluator does: the f64
/// values (0.30000000000000004, 2.0000000000000004) would fail both
/// predicates; the exact values hold.
#[test]
fn the_where_fold_is_exact() {
    let prog = aitna_core::parse(WHERE_SRC).expect("parse");
    let count = aitna_core::sem::check(&prog).iter().filter(|d| d.code == "W-WHERE-REST").count();
    assert_eq!(count, 0, "both predicates hold on the exact values");
}

fn compile_probe() -> aitna_core::ir::AssetIR {
    compile_shape(PROBE, "probe")
}

fn compile_shape(src: &str, shape: &str) -> aitna_core::ir::AssetIR {
    use aitna_core::ast::StmtKind;
    {
        let prog = aitna_core::parse(src).expect("parse");
        let body = prog
            .iter()
            .find_map(|st| match &st.kind {
                StmtKind::Shape { name, body } if name == shape => Some(body.clone()),
                _ => None,
            })
            .expect("the shape");
        aitna_core::compile::compile_static(
            shape,
            &body,
            src,
            Some("probe.aitna"),
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .expect("probe compiles")
    }
}

/// The IR 6.0 wire end to end (`aitna/test_exactnum.py::_switch`): exact
/// chains and exact prim params, `floor(0.3 / 0.1)` decided on the exact
/// value, and a 6.0 wire that reads back and writes the same bytes.
#[test]
fn the_compiler_emits_and_reads_the_exact_wire() {
    let on = compile_probe();
    assert_eq!((on.aitna_ir, on.aitna_ir_minor), (10, 0));
    assert_eq!(aitna_core::ir::IR_MAJOR, 10);
    let wire = on.to_wire();
    let v: Value = serde_json::from_str(&wire).unwrap();
    let a = &v["parts"][0]["geo"];
    assert_eq!(a["mat"]["x"][0][0], "translate", "{a}");
    assert_eq!(a["child"]["mat"]["x"][0], serde_json::json!(["rot", "z", ["turns", ["rat", "1/8"]]]));
    assert_eq!(a["child"]["child"]["params"]["max"][1], serde_json::json!(["rat", "3/10"]));
    // floor(0.3 / 0.1) = 3 exactly: the height is 3/10 (the f64 quotient gives 2/10)
    assert_eq!(v["parts"][1]["geo"]["params"]["h"], serde_json::json!(["rat", "3/10"]));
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
    let again = aitna_core::ir::AssetIR::from_wire(&wire).expect("the reader reads its own wire").to_wire();
    assert_eq!(again, wire);
    // the reader refuses a 5.x header; `AssetIR::migrate` upgrades it
    let mut old = v.clone();
    old["aitna_ir"] = serde_json::json!(5);
    assert!(aitna_core::ir::AssetIR::from_wire(&serde_json::to_string(&old).unwrap()).is_err());
    assert_eq!(aitna_core::ir::AssetIR::migrate(&old).unwrap()["aitna_ir"], 10);
}

/// The postfix angle units and `turns` (`test_exactnum.py::TURN_SRC`).
const TURN_SRC: &str = r#"turn_probe = shape {
  param q: angle in 0°..90° = 30°
  let s = (1/7)◌
  where s*7 == tau
  where q == deg(30)
  where q*3 == 0.25◌
  part a = cube(1) |> rotz((1/7)◌)
  part b = cube(1) |> rotz(-0.25◌)
  part c = cube(1) |> rotz(45°)
  part d = cube(1) |> rotz(turns(1/7))
  part e = cube(1) |> rotz(s + s + s + s + s + s + s)
  part f = cube(1) |> rotz((sin(0.3))◌)
  part g = cube(1) |> rotz((sin(0.3))°)
}
"#;

/// Each part's matrix on the wire (`test_exactnum.py::TURN_MAT`).
const TURN_MAT: &[(&str, &str)] = &[
    ("a", r#"{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1/7"]]]]}"#),
    ("b", r#"{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "-1/4"]]]]}"#),
    ("c", r#"{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1/8"]]]]}"#),
    ("d", r#"{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1/7"]]]]}"#),
    ("e", r#"{"$": "Mat4", "x": [["rot", "z", ["turns", ["rat", "1"]]]]}"#),
    ("f", r#"{"$": "Mat4", "m": [-0.28212838274277957, -0.9593766599469385, 0.0, 0.0, 0.9593766599469385, -0.28212838274277957, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]}"#),
    ("g", r#"{"$": "Mat4", "m": [0.9999866985759094, -0.005157777743696401, 0.0, 0.0, 0.005157777743696401, 0.9999866985759094, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]}"#),
];

#[test]
fn the_angle_units_carry_exact_turns() {
    let v: Value = serde_json::from_str(&compile_shape(TURN_SRC, "turn_probe").to_wire()).unwrap();
    let parts = v["parts"].as_array().unwrap();
    assert_eq!(parts.len(), TURN_MAT.len());
    for (part, (id, want)) in parts.iter().zip(TURN_MAT) {
        assert_eq!(part["id"], *id);
        assert_eq!(part["geo"]["mat"], serde_json::from_str::<Value>(want).unwrap(), "part {id}");
    }
    let prog = aitna_core::parse(TURN_SRC).expect("parse");
    let rests: Vec<_> =
        aitna_core::sem::check(&prog).into_iter().filter(|d| d.code == "W-WHERE-REST").collect();
    assert!(rests.is_empty(), "the `where` fold reads a unit exactly: {rests:?}");
}
