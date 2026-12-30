//! The arguments of every built-in head: nothing is silent (AF-98).
//!
//! The Rust twin of `aitna/test_signatures.py`, over the same generated cases
//! (`grammar_freeze/gen_signatures.py`).

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use serde_json::Value;

/// Heads that the checker accepts and this kernel does not build: a build of one must say so.
const UNBUILT: &[&str] = &["bounds"];

/// The arguments of `vocab.WORD_ARGS`: a build refuses a wrong word too.
const WORD_ARGS: &[&str] = &["dist", "yaw", "facing"];

fn codes(src: &str) -> Vec<String> {
    match aitna_core::parse(src) {
        Ok(prog) => {
            let all = aitna_core::sem::check(&prog)
                .into_iter()
                .map(|d| d.code.to_string());
            all.filter(|c| c.starts_with("E-")).collect()
        }
        Err(_) => vec!["E-PARSE".into()],
    }
}

/// (the IR of the last shape, what the build refused).
fn build(src: &str) -> (String, String) {
    let Ok(prog) = aitna_core::parse(src) else {
        return (String::new(), "E-PARSE".into());
    };
    let shape = prog.iter().rev().find_map(|st| match &st.kind {
        StmtKind::Shape { name, body, .. } => Some((name, body)),
        _ => None,
    });
    let (name, body) = shape.expect("a shape");
    match compile_static(name, body, src, None, &BTreeMap::new(), &prog) {
        Ok(ir) => {
            let ir = serde_json::to_value(&ir).expect("an IR");
            let skips = ir["skips"]
                .as_array()
                .filter(|s| !s.is_empty())
                .map(|s| format!("{s:?}"));
            (ir.to_string(), skips.unwrap_or_default())
        }
        Err(e) => (String::new(), e),
    }
}

/// What is wrong with one case, or `None`.
fn problem(case: &Value) -> Option<String> {
    let text = |k: &str| case[k].as_str().unwrap_or_default();
    let (src, kind) = (text("src"), text("kind"));
    if kind == "animated" {
        let prog = aitna_core::parse(src).expect("a program");
        let mut said = aitna_core::sem::check(&prog);
        said.retain(|d| d.code == "E-ANIM");
        let own = format!("(`{}`)", text("head"));
        return if case["builds"] == true {
            (said.is_empty())
                .then(|| "an animated value goes into the mesh, with no message".into())
        } else {
            let wrong = said.iter().find(|d| d.msg.contains(&own));
            wrong.map(|d| format!("it does not go into a mesh: {}", d.msg))
        };
    }
    if kind == "count" {
        let prog = aitna_core::parse(src).expect("a program");
        let own = format!("`{}` needs a distance", text("head"));
        let said = aitna_core::sem::check(&prog).iter().any(|d| d.msg.contains(&own));
        return (case["distance"] != said).then(|| format!("a count: the checker says {said}"));
    }
    let found = codes(src);
    let (ir, said) = build(src);
    if kind == "reads" && !UNBUILT.contains(&text("head")) {
        let other = text("other");
        let bad = [found, codes(other)].concat();
        if !bad.is_empty() {
            return Some(format!("a listed argument is refused: {bad:?}"));
        }
        let same = (ir, said.clone()) == build(other);
        return (same || !said.is_empty())
            .then(|| format!("a listed argument changes nothing or fails: {said}"));
    }
    if kind == "word" {
        if found.is_empty() {
            return Some("the checker accepts a word that nothing defines".into());
        }
        if !WORD_ARGS.contains(&text("name")) || !found.contains(&"E-ARG".to_string()) {
            return None;
        }
    }
    if kind == "legal" || kind == "reads" {
        if !found.is_empty() {
            return Some(format!("the checker refuses a legal call: {found:?}"));
        }
        return if UNBUILT.contains(&text("head")) {
            (!said.contains("unsupported ")).then(|| "an unbuilt head is silent".into())
        } else {
            (!said.is_empty()).then(|| format!("the build refuses a legal call: {said}"))
        };
    }
    if !found
        .iter()
        .any(|c| matches!(c.as_str(), "E-ARG" | "E-CALL" | "E-PARSE"))
    {
        return Some(format!("the checker accepts it: {found:?}"));
    }
    (found.iter().any(|c| c == "E-ARG") && !said.contains("E-ARG"))
        .then(|| format!("the build accepts it: {said:?}"))
}

#[test]
fn no_argument_is_silent() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("signature_cases.json")).unwrap();
    let fails: Vec<String> = cases
        .iter()
        .filter_map(|c| {
            let form = c
                .get("form")
                .or_else(|| c.get("name"))
                .unwrap_or(&Value::Null);
            problem(c).map(|why| format!("{} {} {form}: {why}\n{}", c["head"], c["kind"], c["src"]))
        })
        .collect();
    assert!(
        fails.is_empty(),
        "{} of {} failed\n{}",
        fails.len(),
        cases.len(),
        fails.join("\n")
    );
}

/// The geometry, the finishes and the channels of an IR. The other fields hold source positions
/// and hints of the written form for the IDE.
fn shape_of(ir: &str) -> Value {
    let ir: Value = serde_json::from_str(ir).unwrap_or(Value::Null);
    let parts = ir["parts"].as_array().cloned().unwrap_or_default();
    let geo: Vec<Value> = parts.iter().map(|p| p["geo"].clone()).collect();
    serde_json::json!([geo, ir["finishes"], ir["channels"]])
}

#[test]
fn a_pipe_builds_what_the_call_builds() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("signature_cases.json")).unwrap();
    let mut calls: BTreeMap<String, Value> = BTreeMap::new();
    for case in cases.iter().filter(|c| c["kind"] == "legal") {
        let built = shape_of(&build(case["src"].as_str().unwrap()).0);
        let call = calls
            .entry(case["head"].to_string())
            .or_insert_with(|| built.clone());
        assert_eq!(
            *call, built,
            "`x |> f(a)` is not `f(x, a)`: {}",
            case["src"]
        );
    }
}
