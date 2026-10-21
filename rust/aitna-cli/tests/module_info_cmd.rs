//! `aitna module-info --json` integration coverage.
//!
//! The cross-language import differential (`grammar_freeze/import_equiv.py`)
//! subprocesses this exact command and keys on its envelope, so the shape is
//! LOAD-BEARING (same status as `check --json`, pinned by `check_cmd.rs`): a
//! parsed file yields `{"parsed": true, "exports": {member: "<Type>"},
//! "sigs": {shape: [key,…]}, "diags": […]}`; a parse reject yields
//! `{"parsed": false, "parse_error": …, "diags": [E-PARSE]}`; a directory yields
//! NDJSON with a `"path"` key per line. These tests pin all three, that
//! exports/sigs are sorted, that imports resolve (base_dir = the file's parent),
//! and that a COUPLED DOF is not a drivable signature (the reference's rule).

use std::io::Write;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_aitna"))
}

/// A fresh temp directory unique to this test process + `tag`.
fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("aitna_modinfo_{}_{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn write(path: &std::path::Path, src: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(src.as_bytes()).unwrap();
}

fn module_info_json(path: &std::path::Path) -> serde_json::Value {
    let out = bin()
        .arg("module-info")
        .arg("--json")
        .arg(path)
        .output()
        .expect("run aitna module-info --json");
    let stdout = String::from_utf8(out.stdout).unwrap();
    serde_json::from_str(stdout.trim()).expect("valid JSON envelope")
}

#[test]
fn envelope_carries_exports_and_sigs() {
    let dir = tmp_dir("surface");
    let f = dir.join("part.aitna");
    // A shape with a param (drivable), an INDEPENDENT joint DOF (drivable), and a
    // COUPLED joint DOF (`-> b = spin` — driven, NOT drivable). Plus a top-level
    // material export, to check the typed export map.
    write(
        &f,
        "steel = material(base_colour:(0.5,0.5,0.5))\n\
         arm = shape {\n  \
           param spin: angle in 0..tau = 0\n  \
           part hub = cyl(0.3, 0.1)\n  \
           anchor pin = axis(segment((0,0,0),(0,0,1)))\n  \
           joint j = hinge hub to:pin -> tilt: angle in 0..1\n  \
           joint k = hinge hub on j to:pin -> b = spin\n\
         }\n",
    );
    let v = module_info_json(&f);
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(v["parsed"], serde_json::json!(true));
    // Export map is typed (Material export present).
    assert_eq!(v["exports"]["steel"], serde_json::json!("Material"));
    assert!(
        v["exports"]["arm"].is_string(),
        "shape exported with a type"
    );

    // arm's drivable signature: param `spin` + independent DOF `tilt`, but NOT
    // the coupled DOF `b` (the reference's `dof_domain is not None` rule).
    let sig: Vec<&str> = v["sigs"]["arm"]
        .as_array()
        .expect("arm has a sig list")
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert_eq!(
        sig,
        vec!["spin", "tilt"],
        "coupled DOF `b` must be excluded"
    );
}

#[test]
fn exports_and_sigs_are_sorted() {
    let dir = tmp_dir("sorted");
    let f = dir.join("m.aitna");
    write(
        &f,
        "zeta = material(base_colour:(1,0,0))\n\
         alpha = material(base_colour:(0,1,0))\n\
         mid = material(base_colour:(0,0,1))\n",
    );
    let out = bin()
        .arg("module-info")
        .arg("--json")
        .arg(&f)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    // The raw serialized order of the exports object must be sorted (BTreeMap),
    // so a byte scan finds the keys in ascending order.
    let a = stdout.find("alpha").unwrap();
    let m = stdout.find("mid").unwrap();
    let z = stdout.find("zeta").unwrap();
    assert!(
        a < m && m < z,
        "export keys must be emitted sorted: {stdout}"
    );
}

#[test]
fn batch_dir_emits_ndjson_and_resolves_imports() {
    let root = tmp_dir("batch");
    // A lib exporting a shape, and an entry importing it. Real subdir so the
    // `import "lib/rig"` path resolves exactly as the reference's modules.load.
    write(
        &root.join("lib/rig.aitna"),
        "scanner = shape {\n  param az: ratio in 0..1 = 0\n  part dish = cyl(0.3,0.1)\n}\n",
    );
    write(
        &root.join("mast.aitna"),
        "import \"lib/rig\" as r\n\
         tower = shape {\n  part s = r.scanner(az: 0.5)\n}\n",
    );

    let out = bin()
        .arg("module-info")
        .arg("--json")
        .arg(&root)
        .output()
        .expect("run batch module-info");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let _ = std::fs::remove_dir_all(&root);

    // NDJSON: one object per line, each with a relative "path" key.
    let mut by_path = std::collections::HashMap::new();
    for line in stdout.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line).expect("each line is a JSON object");
        let path = v["path"]
            .as_str()
            .expect("batch line has a path")
            .to_string();
        by_path.insert(path, v);
    }
    // Both files present, keyed by relative path.
    let mast = by_path.get("mast.aitna").expect("mast.aitna in stream");
    let rig = by_path
        .get("lib/rig.aitna")
        .expect("lib/rig.aitna in stream");

    // The import resolved cleanly (a bad import would surface E-IMPORT here).
    assert_eq!(mast["parsed"], serde_json::json!(true));
    let mast_codes: Vec<&str> = mast["diags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert!(
        !mast_codes.contains(&"E-IMPORT") && !mast_codes.contains(&"E-NAME"),
        "clean import + valid driver key, got {mast_codes:?}"
    );
    // The lib's own drivable sig crossed fine.
    assert_eq!(rig["sigs"]["scanner"], serde_json::json!(["az"]));
}

#[test]
fn parse_reject_envelope() {
    let dir = tmp_dir("reject");
    let f = dir.join("bad.aitna");
    write(&f, "x = shape {\n  part p = box (\n");
    let v = module_info_json(&f);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(v["parsed"], serde_json::json!(false));
    assert!(v["parse_error"].is_string(), "parse_error present");
    let diags = v["diags"].as_array().expect("reject carries diags");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0]["code"], serde_json::json!("E-PARSE"));
}
