//! Evaluator conformance (Phase D2, geo core): the Rust evaluator reproduces the
//! symbolic geo trees the reference evaluator builds, byte-for-byte.
//!
//! Geo trees carry no source provenance on the wire, so a post-freeze source
//! parse + eval must produce the exact `geo` payload the golden holds (which was
//! compiled from pre-freeze source — the geometry is invariant under the freeze
//! migration). We parse the post-freeze corpus fixture for `beacon_tower`, find
//! each `part`, evaluate its expression, and compare the resulting `Geo` to the
//! golden part's `geo` by id.

#![cfg(feature = "serde")]

use std::fs;
use std::path::Path;

use aitna_core::ast::{NamedTag, Stmt};
use aitna_core::eval::Env;
use aitna_core::geo::Geo;
use serde_json::Value;

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn beacon_tower_part_geo_matches_golden() {
    // golden: { part id -> geo Value }
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(root().join("aitna/golden/ir_wire/beacon_tower.ir.json")).unwrap(),
    )
    .unwrap();
    let want: std::collections::HashMap<String, Value> = golden["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["id"].as_str().unwrap().to_string(), p["geo"].clone()))
        .collect();

    // post-freeze source (the migration is geometry-invariant)
    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/corpus/eval__programs__beacon_tower.aitna"),
    )
    .unwrap();
    let prog = aitna_core::parse(&src).expect("parse beacon_tower");

    // the single shape's body
    let body = prog
        .iter()
        .find_map(|s| match s {
            Stmt::Shape { name, body } if name == "beacon_tower" => Some(body),
            _ => None,
        })
        .expect("beacon_tower shape");

    let mut env = Env::from_body(body);
    let mut checked = 0usize;
    let mut diffs = Vec::new();
    for st in body {
        if let Stmt::Named {
            tag: NamedTag::Part,
            name,
            value,
        } = st
        {
            let g: Geo = match env.eval(value) {
                Ok(v) => match v.geo() {
                    Ok(g) => g,
                    Err(e) => {
                        diffs.push(format!("{name}: not geometry: {e}"));
                        continue;
                    }
                },
                Err(e) => {
                    diffs.push(format!("{name}: eval failed: {e}"));
                    continue;
                }
            };
            let got = serde_json::to_value(&g).unwrap();
            match want.get(name) {
                Some(w) if &got == w => {}
                Some(w) => diffs.push(format!(
                    "{name}: geo differs\n  want: {w}\n  got:  {got}"
                )),
                None => diffs.push(format!("{name}: no golden part")),
            }
            checked += 1;
        }
    }
    assert_eq!(checked, want.len(), "checked {checked} parts, golden has {}", want.len());
    assert!(diffs.is_empty(), "{} part(s) diverged:\n{}", diffs.len(), diffs.join("\n"));
}
