//! `import std "…"` (`GRAMMAR_SPEC` §2, op-sem §4.1). `grammar_freeze/gen_std.py` writes the
//! cases from the reference: the errors with their texts, and the wire. They read the sample
//! library in `tests/std_library/`, with `/ws` as the import root.

use aitna_core::modules::{Library, Resolver};
use aitna_core::{ast::StmtKind, compile, parse, picks, sem};
use serde_json::{json, Value};
use std::path::Path;

fn resolver() -> Resolver {
    let library = Library(&[
        ("metal", include_str!("std_library/metal.aitna")),
        ("threads", include_str!("std_library/threads.aitna")),
    ]);
    Resolver { library, ..Resolver::confined(Path::new("/ws")) }
}

#[test]
fn a_library_import_gives_what_the_reference_gives() {
    let rows: Vec<Value> = serde_json::from_str(include_str!("std_cases.json")).unwrap();
    let base = Path::new("/ws");
    for r in &rows {
        let src = r["src"].as_str().unwrap();
        let prog = match parse(src) {
            Ok(prog) => prog,
            Err(e) => {
                assert_eq!(json!([["E-PARSE", e.message()]]), r["errors"], "{src}");
                continue;
            }
        };
        let diags = sem::check_in_with(&prog, base, resolver());
        let errors: Vec<_> = diags.iter().filter(|d| d.code.starts_with("E-")).map(|d| json!([d.code, d.msg])).collect();
        assert_eq!(json!(errors), r["errors"], "{src}");
        if r["wire"].is_null() {
            continue;
        }
        let StmtKind::Shape { name, body } = &prog.last().unwrap().kind else { panic!() };
        let (params, cfg) = (Default::default(), resolver());
        let asset = compile::compile_static_in_with_resolver(
            name, body, src, Some("rod.aitna"), &params, &prog, Some(base), &cfg,
        )
        .unwrap();
        let wire = serde_json::from_str::<Value>(&asset.to_wire()).unwrap();
        assert_eq!(wire, r["wire"], "{src}");
    }
    assert!(rows.iter().filter(|r| !r["wire"].is_null()).count() >= 2);
}

/// The look of each material of the library, at the points of the golden that the reference
/// wrote (`gen_std.py --update-samples`).
#[test]
fn each_material_has_the_look_of_the_golden() {
    use aitna_core::texbake::{node_from_value, sample_node_at, Sample, SolidAt};
    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/golden/std_samples.json");
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(golden).unwrap()).unwrap();
    let vec3 = |v: &Value| [0, 1, 2].map(|k| v[k].as_f64().unwrap());
    let materials = golden["materials"].as_object().unwrap();
    assert!(materials.len() >= 6);
    for (name, channels) in materials {
        let module = name.split('.').next().unwrap();
        let src = format!("import std \"{module}\"\nx = shape {{\n  part p = cube(1)\n  finish p with: {name}\n}}\n");
        // a wood is a `fn` with a default trunk, so the bare name needs the pass of the defaults
        let read = picks::prepare(parse(&src).unwrap(), Some(Path::new("/ws")), &Resolver::default(), Some("x"), &Default::default()).unwrap();
        let prog = read.program;
        let StmtKind::Shape { name: shape, body } = &prog.last().unwrap().kind else { panic!() };
        let asset = compile::compile_static_in_with_resolver(
            shape, body, &src, Some("x.aitna"), &Default::default(), &prog, Some(Path::new("/ws")), &read.resolver,
        )
        .unwrap();
        let wire = serde_json::from_str::<Value>(&asset.to_wire()).unwrap();
        for (channel, rows) in channels.as_object().unwrap() {
            let node = node_from_value(&wire["finishes"].as_array().unwrap().last().unwrap()["material"][channel], None).unwrap();
            for (p, want) in golden["points"].as_array().unwrap().iter().zip(rows.as_array().unwrap()) {
                let solid = Some(SolidAt { p: vec3(p), lo: [0.0; 3], span: [1.0; 3], n: [0.0; 3], mark: false });
                let got = sample_node_at(&node, &Sample { uv: [0.0; 2], puv: [0.0; 2], solid });
                for (a, b) in got.iter().zip(vec3(want)) {
                    assert!((a - b).abs() < 1e-6, "{name} {channel} at {p}: {a}, the golden has {b}");
                }
            }
        }
    }
}

/// Each module that ships must pass the checker.
#[test]
fn the_shipped_library_is_valid() {
    let cfg = Resolver::default();
    for (name, src) in cfg.library.0 {
        let errors: Vec<_> = sem::check_in_with(&parse(src).unwrap(), Path::new("/@std"), cfg.clone())
            .into_iter()
            .filter(|d| d.code.starts_with("E-"))
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:?}");
    }
}
