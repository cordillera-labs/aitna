//! The exact range of a joint DOF that a formula gives (AF-433). The Python suite
//! `aitna.test_dof_range` writes the table and proves each range over a grid of the params.

use std::collections::BTreeMap;
use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use serde_json::{json, Value};

#[test]
fn the_ranges_are_those_of_the_reference() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/golden/dof_range_cases.json");
    let rows: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut wrong = Vec::new();
    for row in &rows {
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
