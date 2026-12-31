//! The exact range of a joint DOF that a formula gives (AF-433). The Python suite
//! `aitna.test_dof_range` writes the table and proves each range over a grid of the params.

use std::collections::BTreeMap;
use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::compile::{compile_static, compile_static_with_params};
use aitna_core::ir::AssetIR;
use aitna_core::modules::Resolver;
use aitna_core::picks;
use serde_json::{json, Value};

fn rows() -> Vec<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/golden/dof_range_cases.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_ranges_are_those_of_the_reference() {
    let rows = rows();
    let mut wrong = Vec::new();
    for row in rows.iter().filter(|r| r.get("shape").is_none()) {
        let src = row["program"].as_str().unwrap();
        let program = aitna_core::parse(src).expect("parses");
        let StmtKind::Shape { name, body } = &program.last().unwrap().kind else { panic!("{src}") };
        let ir = compile_static(name, body, src, None, &BTreeMap::new(), &program).expect("compiles");
        let got = json!(ir.joints[0].domain);
        if got != row["domain"] {
            wrong.push(format!("{got} and not {}\n{src}", row["domain"]));
        }
    }
    assert!(rows.len() > 50 && wrong.is_empty(), "{}", wrong.join("\n"));
}

fn build(src: &str, shape: &str, values: &Value) -> AssetIR {
    let b = picks::open(src, "t.aitna", Some(shape), &values.to_string(), None, &Resolver::default());
    let b = b.unwrap_or_else(|e| panic!("{e}\n{src}"));
    let body = b.program.iter().find_map(|s| match &s.kind {
        StmtKind::Shape { name, body } if name == shape => Some(body),
        _ => None,
    });
    compile_static_with_params(shape, body.unwrap(), src, None, &b.params, &b.program, None, &b.resolver)
        .unwrap_or_else(|e| panic!("{e}\n{src}"))
}

/// One range for all builds: with each option of each pick and at the ends of each param, and in
/// an instance. The range holds the value of each build.
#[test]
fn no_option_and_no_value_changes_a_range() {
    let mut programs = 0;
    for row in rows().iter().filter(|r| r.get("shape").is_some()) {
        let (src, want) = (row["program"].as_str().unwrap(), &row["domain"]);
        for n in 0..16 {
            let vec = |bit: i32| if n & bit == 0 { "navy" } else { "sand" };
            let at = json!({"tint": vec(1), "trim": vec(2), "a": n >> 2 & 1, "b": if n & 8 == 0 { -2 } else { 3 }});
            let ir = build(src, "t", &at);
            let joint = &ir.joints[0];
            assert_eq!(json!(joint.domain), *want, "{at}\n{src}");
            if let Some([lo, hi]) = joint.domain.as_deref() {
                assert!(lo - 1e-9 <= joint.rest && joint.rest <= hi + 1e-9, "{at}: {}\n{src}", joint.rest);
            }
        }
        for joint in &build(src, "pair", &json!({})).joints {
            assert_eq!(json!(joint.domain), *want, "an instance\n{src}");
        }
        programs += 1;
    }
    assert!(programs > 40);
}
