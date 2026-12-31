//! Instance-context records, graded Python ↔ Rust.
//!
//! `compile_ir(..., instance_records=True)` (reference) and
//! [`aitna_core::compile::compile_static_recorded`] (port) each add the OPT-IN
//! authoring overlay of AF-14: one record per realized copy of a distribution,
//! carrying the bound binder values, the generated placement frame, the applied
//! pose, and the sub-shape argument bindings (`spec/aitna_asset_ir.md`
//! § "Instance-context records").
//!
//! A port is not finished without a differential gate, so this is that gate, in
//! the shape the repo's other cross-language gates take (`ir_equiv`,
//! `ide_envelope_equiv`): the Python reference publishes its answer through
//! `grammar_freeze/instance_records_ref.py`, and this test reproduces it.
//!
//! Scope. The REAL corpus — `aitna/eval/programs`, `aitna/gallery`,
//! `aitna/assets/lib` — walked at repo-relative paths, so an `import "lib/x"`
//! resolves on both sides and the newest assets are graded. Every top-level
//! shape of every file is compiled, not the entry point alone. The flat twin in
//! `tests/corpus/` is NOT used: it has no `lib/` directory, so an importing
//! asset compiles to something neither side means, and it lags the source
//! corpus (the solar concentrator — AF-14's own acceptance case — is not in it).
//!
//! The comparison is on the WIRE: both sides render the records array with the
//! canonical layout (sorted keys, 2-space indent, CPython float spelling), and
//! the strings must be EQUAL. That grades float formatting and record ORDER, not
//! only field values.
//!
//! Verdicts per shape: PASS (bytes equal), SKIP (the Rust static compile refuses
//! a construct outside its ported surface — `ir_equiv`'s ground, not this
//! gate's), REF-FAIL (the reference itself could not compile), FAIL (a real
//! divergence). The test SKIPS wholesale when `python3` is absent, like any
//! host-tool-dependent gate.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

/// `{ relpath: { shape: {"wire": …} | {"error": …} } }` from the reference
/// emitter, or `None` when `python3` is unavailable.
fn reference() -> Option<BTreeMap<String, BTreeMap<String, Value>>> {
    let root = repo_root();
    let out = Command::new("python3")
        .current_dir(&root)
        .env("PYTHONPATH", &root)
        .arg("grammar_freeze/instance_records_ref.py")
        .output()
        .ok()?;
    assert!(
        out.status.success(),
        "reference emitter failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(serde_json::from_slice(&out.stdout).expect("reference JSON"))
}

/// The canonical wire string for one records array — `AssetIR::to_wire`'s law,
/// applied to the overlay alone so a divergence reads as a record diff.
fn records_wire(records: &[aitna_core::ir::InstanceRecord]) -> String {
    let v = serde_json::to_value(records).expect("records serialize");
    aitna_core::pyjson::dumps_pretty(&v) + "\n"
}

/// The first differing line of two wire strings, with context.
fn first_diff(want: &str, got: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    let i = (0..a.len().max(b.len()))
        .find(|&i| a.get(i) != b.get(i))
        .unwrap_or(0);
    let lo = i.saturating_sub(6);
    format!(
        "first diff at line {} (py {} lines, rust {} lines)\n    context: {:?}\n    py:   {:?}\n    rust: {:?}",
        i + 1,
        a.len(),
        b.len(),
        &a[lo..i.min(a.len())],
        a.get(i),
        b.get(i),
    )
}

/// The shapes whose records differ, each with its entry. One that agrees again fails the test.
const KNOWN: &[(&str, &str)] = &[];

#[test]
fn instance_records_match_the_reference() {
    let Some(refs) = reference() else {
        eprintln!("python3 unavailable — skipping the instance-records gate");
        return;
    };
    let root = repo_root();
    let resolver = aitna_core::modules::Resolver::default();
    let no_params = aitna_core::compile::Params::new();

    let (mut pass, mut skip, mut ref_fail, mut records) = (0usize, 0usize, 0usize, 0usize);
    let mut fails: Vec<String> = Vec::new();
    let mut skip_reasons: BTreeMap<String, usize> = BTreeMap::new();
    // The two cases the port has to answer, named so a silent SKIP cannot hide
    // them: AF-14's acceptance asset, and a NESTED distribution (`map` over
    // `place (ring …)`, whose inner copies extend the outer copy's path).
    let mut graded_solar = false;
    let mut graded_nested = false;
    let mut seen = std::collections::BTreeSet::new();

    for (rel, shapes) in &refs {
        let abs = root.join(rel);
        let Ok(src) = std::fs::read_to_string(&abs) else { continue };
        let Ok(prog) = aitna_core::parse(&src) else {
            // Neither side compiles what neither side parses; `same_source_equiv`
            // owns the parse verdict.
            ref_fail += shapes.len();
            continue;
        };
        let none = serde_json::Map::new();
        let p = aitna_core::picks::prepare(prog, abs.parent(), &resolver, None, &none).expect("no values");
        let (prog, resolver) = (p.program, p.resolver);
        for (shape, want) in shapes {
            if want.get("error").is_some() || shape == "__parse__" {
                ref_fail += 1;
                continue;
            }
            let want_wire = want["wire"].as_str().expect("reference wire string");
            let Some(body) = prog.iter().find_map(|s| match &s.kind {
                aitna_core::ast::StmtKind::Shape { name, body } if name == shape => {
                    Some(body.as_slice())
                }
                _ => None,
            }) else {
                continue;
            };
            let got = aitna_core::compile::compile_static_recorded(
                shape,
                body,
                &src,
                Some(rel),
                &no_params,
                &prog,
                abs.parent(),
                &resolver,
            );
            let asset = match got {
                Ok(a) => a,
                Err(e) => {
                    skip += 1;
                    *skip_reasons.entry(e.chars().take(70).collect()).or_default() += 1;
                    continue;
                }
            };
            let got_wire = records_wire(&asset.instance_records);
            if got_wire == want_wire {
                pass += 1;
                records += asset.instance_records.len();
                if rel.ends_with("solar_concentrator.aitna") && shape == "solar_concentrator" {
                    graded_solar = !asset.instance_records.is_empty();
                }
                if asset
                    .instance_records
                    .iter()
                    .any(|r| r.parent_path.as_deref().is_some_and(|p| p.contains("::")))
                {
                    graded_nested = true;
                }
            } else if let Some(k) = KNOWN.iter().find(|(file, _)| file == rel) {
                eprintln!("known difference, {}: {rel}::{shape}", k.1);
                seen.insert(k.0);
            } else {
                fails.push(format!("{rel}::{shape}: {}", first_diff(want_wire, &got_wire)));
            }
        }
    }

    eprintln!(
        "instance-records gate: {pass} shape(s) PASS ({records} record(s)), \
         {skip} SKIP, {ref_fail} ref-fail, {} FAIL",
        fails.len()
    );
    for (reason, n) in &skip_reasons {
        eprintln!("  SKIP ×{n}: {reason}");
    }
    for (file, entry) in KNOWN {
        assert!(seen.contains(file), "{file} agrees now: close {entry} and take it out of KNOWN");
    }
    if !fails.is_empty() {
        let shown: Vec<&String> = fails.iter().take(8).collect();
        panic!(
            "{} shape(s) diverged from the reference records:\n{}",
            fails.len(),
            shown
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    assert!(
        graded_solar,
        "the solar concentrator must be in the graded set — it is AF-14's \
         acceptance case (36 mirrors under `map` + `place (ring …)`)"
    );
    assert!(
        graded_nested,
        "a NESTED distribution must be in the graded set — the inner copy's path \
         has to extend the outer copy's"
    );
    assert!(pass > 300, "expected the whole corpus graded, got {pass}");
}

/// The overlay is OPT-IN, and that is what keeps the default wire byte-identical
/// to one written before it existed (`spec/aitna_asset_ir.md`, rule 2). The
/// plain entry collects nothing and writes no key; the recorded entry collects
/// and writes one, and the REST of the wire is unchanged.
#[test]
fn the_overlay_is_opt_in_and_the_default_wire_is_untouched() {
    let root = repo_root();
    let rel = "aitna/eval/programs/solar_concentrator.aitna";
    let abs = root.join(rel);
    let src = std::fs::read_to_string(&abs).expect("the solar concentrator");
    let prog = aitna_core::parse(&src).expect("parse");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            aitna_core::ast::StmtKind::Shape { name, body } if name == "solar_concentrator" => {
                Some(body.as_slice())
            }
            _ => None,
        })
        .expect("the solar_concentrator shape");
    let resolver = aitna_core::modules::Resolver::default();
    let params: BTreeMap<String, f64> = BTreeMap::new();
    let xparams = aitna_core::compile::Params::new();

    let plain = aitna_core::compile::compile_static_in_with_resolver(
        "solar_concentrator", body, &src, Some(rel), &params, &prog, abs.parent(), &resolver,
    )
    .expect("plain compile");
    let mut rich = aitna_core::compile::compile_static_recorded(
        "solar_concentrator", body, &src, Some(rel), &xparams, &prog, abs.parent(), &resolver,
    )
    .expect("recorded compile");

    assert!(plain.instance_records.is_empty(), "the default compile records nothing");
    let field: Vec<_> = rich.instance_records.iter().filter(|r| r.path.starts_with("heliostat_field")).collect();
    let mirrors = field.iter().filter(|r| r.callee.as_deref() == Some("heliostat")).count();
    let rows = field.iter().filter(|r| r.provider.as_deref() == Some("map")).count();
    assert_eq!((rows, mirrors), (3, 36), "one record for each row and for each mirror");
    assert!(
        !plain.to_wire().contains("instance_records"),
        "the default wire carries no `instance_records` key"
    );
    assert!(rich.to_wire().contains("instance_records"));

    // …and the overlay is the ONLY difference: drop it and the bytes are equal.
    rich.instance_records.clear();
    assert_eq!(plain.to_wire(), rich.to_wire());
}

/// AF-485: `test_ir.py::test_instance_records_of_a_name` has the same program and the same list.
#[test]
fn each_copy_of_a_named_instance_has_its_call() {
    let src = "u = shape {\n\
  param w: length = 0.1\n\
  part a = cube(w)\n\
}\n\
rec = shape {\n\
  let one = u(w: 0.2)\n\
  let line = linear(count: 2, offset: (0, 1, 0)) of { u(w: 0.3) }\n\
  part row = linear(count: 2, offset: (1, 0, 0)) of { one }\n\
  part first = line\n\
  part second = line |> move((9, 0, 0))\n\
  part grid_of = linear(count: 2, offset: (3, 0, 0)) of { line }\n\
}\n";
    let prog = aitna_core::parse(src).expect("parse");
    let aitna_core::ast::StmtKind::Shape { body, .. } = &prog[1].kind else { panic!("a shape") };
    let a = aitna_core::compile::compile_static_recorded(
        "rec", body, src, None, &Default::default(), &prog, None, &Default::default(),
    )
    .expect("compile");
    let row = |r: &aitna_core::ir::InstanceRecord| match &r.callee {
        Some(c) => format!("{} {c} {}", r.path, r.call_args[0].value.unwrap()),
        None => r.path.clone(),
    };
    let got: Vec<String> = a.instance_records.iter().map(row).collect();
    let want = [
        "row::0 u 0.2", "row::1 u 0.2", "first::0 u 0.3", "first::1 u 0.3",
        "second::0 u 0.3", "second::1 u 0.3", "grid_of::0", "grid_of::0__0 u 0.3",
        "grid_of::0__1 u 0.3", "grid_of::1", "grid_of::1__0 u 0.3", "grid_of::1__1 u 0.3",
    ];
    assert_eq!(got, want);
}

/// `mirror(axis: y) of { … }` with no binder has no record of its own, so the copy round it keeps
/// the pose of its own layout.
#[test]
fn a_mirror_inside_a_ring_keeps_the_pose_of_the_ring() {
    let src = "peg = shape {\n  part p = cube(0.1) |> move((1, 0.2, 0))\n}\nx = shape {\n  \
               part a = place(ring(count: 4, radius: 0)) of { mirror(axis: y) of { peg() } }\n}\n";
    let prog = aitna_core::parse(src).unwrap();
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            aitna_core::ast::StmtKind::Shape { name, body } if name == "x" => Some(body.as_slice()),
            _ => None,
        })
        .unwrap();
    let asset = aitna_core::compile::compile_static_recorded(
        "x",
        body,
        src,
        None,
        &aitna_core::compile::Params::new(),
        &prog,
        None,
        &aitna_core::modules::Resolver::default(),
    )
    .unwrap();
    let right: Vec<[f64; 2]> = asset
        .instance_records
        .iter()
        .filter(|r| r.parent_path.as_deref() == Some("a"))
        .map(|r| {
            let v = r.placement_right.as_ref().unwrap();
            [v[0].round(), v[1].round()]
        })
        .collect();
    assert_eq!(right, [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]]);
}
