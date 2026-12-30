//! `import std "…"` (`GRAMMAR_SPEC` §2, op-sem §4.1). `grammar_freeze/gen_std.py` writes the
//! cases from the reference: the errors with their texts, and the wire. They read the sample
//! library in `tests/std_library/`, with `/ws` as the import root.

use aitna_core::modules::{Library, Resolver};
use aitna_core::{ast::StmtKind, compile, parse, sem};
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
