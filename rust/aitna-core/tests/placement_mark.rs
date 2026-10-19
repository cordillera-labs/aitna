//! R18: the evaluator marks a PLACEMENT `Xf` (a stamper copy, an instance pose)
//! with `"place": true` and leaves a modelling pipe unmarked. The Python twin is
//! `aitna/test_ir.py::test_placement_mark_on_xf`. A 3.x wire has no `place` key.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use serde_json::Value;

const SRC: &str = "\
foot = shape {
  part pad = box((0,0,0),(0.2,0.2,0.1))
}

rig = shape {
  part row = linear(count: 3, offset: (1,0,0)) of { box((0,0,0),(0.2,0.2,0.2)) }
  part inst = foot() |> move((0,2,0))
  part modelled = box((0,0,0),(0.2,0.2,0.2)) |> move((0,4,0))
}
";

fn marks(v: &Value, acc: &mut Vec<Value>) {
    match v {
        Value::Object(m) => {
            if m.get("$").and_then(Value::as_str) == Some("Xf") {
                acc.push(m.get("place").cloned().unwrap_or(Value::Null));
            }
            m.values().for_each(|x| marks(x, acc));
        }
        Value::Array(a) => a.iter().for_each(|x| marks(x, acc)),
        _ => {}
    }
}

/// The `place` value of every `Xf` under the parts whose id contains `stem`
/// (`Null` = absent), and the whole wire text.
fn compile(stem: &str) -> (Vec<Value>, String) {
    let prog = aitna_core::parse(SRC).expect("parse");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "rig" => Some(body.clone()),
            _ => None,
        })
        .expect("shape rig");
    let ir = compile_static(
        "rig",
        &body,
        SRC,
        Some("rig.aitna"),
        &BTreeMap::new(),
        &prog,
    )
    .expect("rig must compile");
    let mut acc = Vec::new();
    for p in ir.parts.iter().filter(|p| p.id.contains(stem)) {
        marks(&p.geo, &mut acc);
    }
    (acc, ir.to_wire())
}

#[test]
fn a_placement_xf_carries_place_true_and_a_modelling_pipe_does_not() {
    aitna_core::ir4::forced(true, || {
        let (row, wire) = compile("row");
        assert!(
            !row.is_empty() && row.iter().all(|m| *m == Value::Bool(true)),
            "{row:?}"
        );
        let (inst, _) = compile("inst");
        assert!(inst.contains(&Value::Bool(true)), "{inst:?}");
        let (modelled, _) = compile("modelled");
        assert_eq!(modelled, vec![Value::Null]);
        assert!(!wire.contains("\"place\":false"));
    });
}

#[test]
fn a_3x_wire_has_no_place_key() {
    aitna_core::ir4::forced(false, || {
        let (_, wire) = compile("row");
        assert!(!wire.contains("\"place\""));
    });
}
