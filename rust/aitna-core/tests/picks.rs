//! A param that picks a named thing (`picks.rs`), against the table of the reference:
//! `python3 -m aitna.test_picks --update` writes `aitna/golden/picks_cases.json`.
//!
//! - `rows`: a program and its errors and warnings, with their text and place.
//! - `laws`: a build with the option `v` has the IR of the program in which the param is `v`.
//! - `values`: a value that is not an option, and the refusal.

use aitna_core::ast::StmtKind;
use aitna_core::modules::Resolver;
use aitna_core::{checker, compile, picks, sem};
use serde_json::Value;
use std::path::Path;

fn table() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/golden/picks_cases.json");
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

fn wire(src: &str, values: &str, r: &Resolver) -> Result<Value, String> {
    let base = Some(Path::new("/ws"));
    let b = picks::open(src, "model.aitna", None, values, base, r).map_err(|e| e.to_string())?;
    let body = b.program.iter().find_map(|s| match &s.kind {
        StmtKind::Shape { name, body } if name == "model" => Some(body),
        _ => None,
    });
    let ir = compile::compile_static_with_params(
        "model", body.unwrap(), src, Some("model.aitna"), &b.params, &b.program, base, &b.resolver,
    )?;
    Ok(serde_json::from_str(&ir.try_to_wire()?).unwrap())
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

#[test]
fn the_rows_are_the_rows_of_the_reference() {
    let t = table();
    let r = resolver(&t);
    for case in t["rows"].as_array().unwrap() {
        let src = case["src"].as_str().unwrap();
        let prog = aitna_core::parse(src).unwrap();
        let mut rows: Vec<(u32, String, String)> =
            checker::check(&prog).iter().map(|d| (d.span.start, d.code.label().into(), d.msg.clone())).collect();
        let found = sem::check_in_with(&prog, Path::new("/ws"), r.clone());
        rows.extend(found.iter().map(|d| (d.span.start, d.code.to_string(), d.msg.clone())));
        rows.retain(|(_, code, _)| code.starts_with(['E', 'W']));
        let place = |at: u32| {
            let before = &src[..at as usize];
            let line = before.rfind('\n').map_or(0, |i| i + 1);
            (before.matches('\n').count() + 1, before[line..].chars().count() + 1)
        };
        let want = case["rows"].as_array().unwrap();
        let mut got: Vec<(usize, usize, String)> =
            rows.iter().map(|(at, code, _)| (place(*at).0, place(*at).1, code.clone())).collect();
        // Another rule can point at another part of the same line in the two kernels.
        let own = |line: usize, code: &str| {
            want.iter().any(|r| r[0] == line && r[2] == *code && r[3].as_str().unwrap().contains("(§11)"))
        };
        got.iter_mut().filter(|g| !own(g.0, &g.2)).for_each(|g| g.1 = 0);
        got.sort();
        let mut places: Vec<(usize, usize, String)> = want
            .iter()
            .map(|r| (r[0].as_u64().unwrap() as usize, r[1].as_u64().unwrap() as usize, r[2].as_str().unwrap().into()))
            .collect();
        places.iter_mut().filter(|g| !own(g.0, &g.2)).for_each(|g| g.1 = 0);
        places.sort();
        assert_eq!(got, places, "`{}`", case["name"]);
        // The text of a rule of the picks is the same. Other rules have their own text.
        for text in want.iter().map(|r| r[3].as_str().unwrap()).filter(|t| t.contains("(§11)")) {
            assert!(rows.iter().any(|(_, _, m)| m == text), "`{}`: no row `{text}` in {rows:#?}", case["name"]);
        }
    }
}

#[test]
fn an_option_is_the_program_with_its_text() {
    let t = table();
    let r = resolver(&t);
    for law in t["laws"].as_array().unwrap() {
        let mut a = wire(law["src"].as_str().unwrap(), &law["values"].to_string(), &r).unwrap();
        let mut b = wire(law["same"].as_str().unwrap(), "", &r).unwrap();
        assert!(!a.to_string().contains('‹'), "`{}`: the mark of a variant", law["name"]);
        assert_eq!(a["skips"], serde_json::json!([]), "`{}`", law["name"]);
        strip(&mut a);
        strip(&mut b);
        assert_eq!(a, b, "`{}`", law["name"]);
    }
}

#[test]
fn a_variant_has_the_name_of_its_shape() {
    let t = table();
    let want = &t["names"];
    let w = wire(want["src"].as_str().unwrap(), "", &resolver(&t)).unwrap();
    let ids: Vec<&Value> = w["parts"].as_array().unwrap().iter().map(|p| &p["id"]).collect();
    assert_eq!(serde_json::json!(ids), want["parts"]);
    let edges: Vec<Value> = w["edges"].as_array().unwrap().iter()
        .map(|e| serde_json::json!([e["kind"], e["child"], e["parent"]])).collect();
    assert_eq!(serde_json::json!(edges), want["edges"]);
    let skips: std::collections::BTreeSet<&str> =
        w["skips"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    assert_eq!(serde_json::json!(skips), want["skips"]);
}

#[test]
fn a_preview_shows_one_option() {
    let t = table();
    let r = resolver(&t);
    let law = |name: &str| {
        let laws = t["laws"].as_array().unwrap();
        laws.iter().find(|l| l["name"] == name).unwrap()["src"].as_str().unwrap().to_string()
    };
    let show = |src: &str, param: &str, option: &str| {
        let text = picks::preview_source(src, "model.aitna", param, option).unwrap();
        wire(&text, "", &r).unwrap()
    };
    let gun = show(&law("an assembly"), "p", "twin(len: 0.9)");
    let ids: Vec<&str> = gun["parts"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["option_shown::base", "option_shown::gun"]);
    let red = show(&law("a colour and a material"), "skin", "radar.red");
    assert_eq!(red["parts"].as_array().unwrap().len(), 1);
    assert_eq!(red["finishes"].as_array().unwrap().len(), 1);
    // an option that reads a `let` and a param of the shape
    let two = show(&law("through a let, a fn and an argument"), "q", "rod(len)");
    assert_eq!(two["skips"], serde_json::json!([]));
    // a `let` that reads a part: the part stays as a value, and it is not shown
    let src = "a = cube(1)\nmodel = shape {\n  param p: Solid in <a, twin> = a\n  part body = cube(2)\n  \
               let twin: Solid = body |> rotz(1)\n  part x = p\n}\n";
    let text = picks::preview_source(src, "model.aitna", "p", "twin").unwrap();
    let errors = sem::check(&aitna_core::parse(&text).unwrap());
    assert!(errors.iter().all(|d| sem::severity(d.code) != "error"), "{errors:?}");
    let twin = show(src, "p", "twin");
    assert_eq!(twin["parts"].as_array().unwrap().len(), 1);
    assert_eq!(twin["skips"], serde_json::json!([]));
    assert!(picks::preview_source(&law("the default"), "model.aitna", "p", "pod").is_err());
}

#[test]
fn a_default_is_written_by_name() {
    let src = "a = cube(1)\nb = cube(2)\ns = shape {\n  param p: Solid in <a, b> = a\n  part x = p\n}\n";
    let set = |v: Value| aitna_core::rewrite::rewrite_param_defaults(src, "s", &serde_json::json!({ "p": v }));
    assert_eq!(set("b".into()).unwrap(), src.replace("= a\n", "= b\n"));
    assert!(set(1.into()).unwrap_err().contains("Set it to a name: `a`, `b`"));
}

#[test]
fn a_value_that_is_no_option_is_refused() {
    let t = table();
    let r = resolver(&t);
    for case in t["values"].as_array().unwrap() {
        let got = wire(case["src"].as_str().unwrap(), &case["values"].to_string(), &r).unwrap_err();
        assert_eq!(got, format!("params: {}", case["error"].as_str().unwrap()));
    }
}

/// One more check of a shape holds the shapes that it can read, and no other body (AF-466).
/// 16 shapes that pass a pick down gave 64 runs with 96 bodies each.
#[test]
fn a_run_of_a_pick_holds_only_the_shapes_that_it_reads() {
    let n = 16;
    let mut src = String::from("let a = (1, 0, 0)\nlet b = (0, 1, 0)\nlet c = (0, 0, 1)\n");
    for i in 0..n {
        src += &format!("u{i} = shape {{\n  param tint: Vec3 in <a, b, c> = a\n  part p = cube(0.1)\n");
        if i > 0 {
            src += &format!("  part sub = u{}(tint: tint)\n", i - 1);
        }
        src += "}\n";
    }
    let program = aitna_core::parse(&src).unwrap();
    let Ok(plan) = picks::plan(&program, None, &Resolver::default()) else { panic!("it has picks") };
    let bodies = |nodes: &[aitna_core::ast::Stmt]| {
        nodes.iter().filter(|s| matches!(&s.kind, StmtKind::Shape { body, .. } if !body.is_empty())).count()
    };
    assert_eq!(plan.runs.len(), n * 2);
    for run in &plan.runs {
        let depth: usize = run.shape[1..].parse().unwrap();
        assert_eq!(bodies(&run.nodes), depth + 1, "{} = {}", run.shape, run.option);
    }
}
