//! Default values for the params of a `fn` (`fn_defaults.rs`), against the table of the reference:
//! `python3 -m aitna.test_fn_defaults --update` writes `aitna/golden/fn_defaults_cases.json`.
//!
//! - `laws`: a program that leaves out arguments has the IR of the program with each argument.
//! - `rows`: a program that the checker refuses, with the text and the place of each error.

use aitna_core::ast::StmtKind;
use aitna_core::modules::Resolver;
use aitna_core::{checker, compile, picks, sem};
use serde_json::{json, Value};
use std::path::Path;

fn table() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/golden/fn_defaults_cases.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect(path)).expect("the table is JSON")
}

fn resolver(table: &Value) -> Resolver {
    let root = Path::new("/ws");
    let mut r = Resolver::confined(root);
    for (name, src) in table["files"].as_object().unwrap() {
        r.add_overlay(root, name, src.as_str().unwrap());
    }
    r
}

fn wire(src: &str, r: &Resolver) -> Value {
    let base = Some(Path::new("/ws"));
    let b = picks::open(src, "model.aitna", Some("model"), "", base, r).map_err(|e| e.to_string()).unwrap();
    let body = b.program.iter().find_map(|s| match &s.kind {
        StmtKind::Shape { name, body } if name == "model" => Some(body),
        _ => None,
    });
    let ir = compile::compile_static_with_params(
        "model", body.unwrap(), src, Some("model.aitna"), &b.params, &b.program, base, &b.resolver,
    )
    .unwrap();
    serde_json::from_str(&ir.try_to_wire().unwrap()).unwrap()
}

/// The IR with no source position and no interface: the two programs differ in both.
fn strip(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.retain(|k, _| {
                !k.contains("source_ref") && !["params", "param_values", "source"].contains(&k.as_str())
            });
            m.values_mut().for_each(strip);
        }
        Value::Array(a) => a.iter_mut().for_each(strip),
        _ => {}
    }
}

/// `[line, column, code, text]` of each error.
fn errors(src: &str, r: &Resolver) -> Vec<Value> {
    let prog = aitna_core::parse(src).unwrap();
    let place = |at: u32| {
        let before = &src[..at as usize];
        let line = before.rfind('\n').map_or(0, |i| i + 1);
        (before.matches('\n').count() + 1, before[line..].chars().count() + 1)
    };
    let mut rows: Vec<(u32, String, String)> =
        checker::check(&prog).iter().map(|d| (d.span.start, d.code.label().into(), d.msg.clone())).collect();
    let found = sem::check_in_with(&prog, Path::new("/ws"), r.clone());
    rows.extend(found.iter().map(|d| (d.span.start, d.code.to_string(), d.msg.clone())));
    rows.retain(|(_, code, _)| code.starts_with('E'));
    let mut rows: Vec<_> = rows.into_iter().map(|(at, c, m)| (place(at).0, place(at).1, c, m)).collect();
    rows.sort();
    rows.into_iter().map(|(l, c, code, msg)| json!([l, c, code, msg])).collect()
}

#[test]
fn a_call_that_leaves_out_an_argument_has_its_default() {
    let t = table();
    let r = resolver(&t);
    for law in t["laws"].as_array().unwrap() {
        let (src, same) = (law["src"].as_str().unwrap(), law["same"].as_str().unwrap());
        let (mut a, mut b) = (wire(src, &r), wire(same, &r));
        assert!(!a.to_string().contains('‹'), "`{}`: the mark of a variant", law["name"]);
        assert_eq!(a["skips"], json!([]), "`{}`", law["name"]);
        strip(&mut a);
        strip(&mut b);
        assert_eq!(a, b, "`{}`", law["name"]);
        assert_eq!(errors(src, &r), Vec::<Value>::new(), "`{}`", law["name"]);
    }
}

#[test]
fn the_errors_are_the_errors_of_the_reference() {
    let t = table();
    let r = resolver(&t);
    for case in t["rows"].as_array().unwrap() {
        let got = errors(case["src"].as_str().unwrap(), &r);
        assert_eq!(json!(got), case["rows"], "`{}`", case["name"]);
    }
}
