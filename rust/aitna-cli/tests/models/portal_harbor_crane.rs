//! The portal harbor crane derives its load path from its sizes, so every
//! combination of its params must review clean at the mechanism tier. The corpus
//! gates hold the default; this test holds each tool at both ends of the domains.
//!
//! RELEASE ONLY, like the mesh gate: one review takes about 2 s in release.
use std::path::{Path, PathBuf};
use std::process::Command;

fn gallery() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery")
}

/// The source with each `param NAME: … = DEFAULT` of the crane replaced.
fn with_params(source: &str, shape: &str, params: &[(&str, &str)]) -> String {
    let lib = gallery().join("../assets/lib").canonicalize().unwrap();
    let source = source.replace("\"../assets/lib/", &format!("\"{}/", lib.display()));
    let (head, main) = source.split_once("\nportal_harbor_crane = shape {").expect("main shape");
    let mut body = String::new();
    let mut left: Vec<&str> = params.iter().map(|p| p.0).collect();
    for line in main.lines() {
        let name = line.strip_prefix("  param ").and_then(|l| l.split(':').next());
        match params.iter().find(|p| Some(p.0) == name) {
            Some((n, v)) => {
                let (decl, _) = line.rsplit_once(" = ").expect("a param default");
                body.push_str(&format!("{decl} = {v}\n"));
                left.retain(|l| l != n);
            }
            None => body.push_str(&format!("{line}\n")),
        }
    }
    assert!(left.is_empty(), "no such param: {left:?}");
    format!("{head}\n{shape} = shape {{{body}")
}

fn review(label: &str, params: &[(&str, &str)]) {
    let source = std::fs::read_to_string(gallery().join("portal_harbor_crane.aitna")).unwrap();
    let shape = format!("crane_{label}_{}", std::process::id());
    let path = std::env::temp_dir().join(format!("{shape}.aitna"));
    std::fs::write(&path, with_params(&source, &shape, params)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", "--tier=mechanism"])
        .arg(&path)
        .output()
        .expect("launch aitna");
    std::fs::remove_file(&path).unwrap();
    let review: serde_json::Value = serde_json::from_slice(&out.stdout).expect("review JSON");
    assert!(review["parts"].as_array().unwrap().len() > 60, "{label}: parts are missing");
    for (key, empty) in [
        ("advisories", serde_json::json!([])),
        ("not_run", serde_json::json!([])),
        ("part_errors", serde_json::json!({})),
        ("finish_errors", serde_json::json!({})),
    ] {
        assert_eq!(review[key], empty, "{label}: {key}");
    }
}

const LOW: [(&str, &str); 9] = [
    ("boom_length", "1.35"), ("tower_height", "0.7"), ("portal_height", "0.45"),
    ("rail_gauge", "0.6"), ("boom_bays", "9"), ("outreach", "0"), ("inreach", "0"),
    ("travel_run", "0"), ("carry_height", "0.45"),
];
const HIGH: [(&str, &str); 9] = [
    ("boom_length", "2.0"), ("tower_height", "1.0"), ("portal_height", "0.68"),
    ("rail_gauge", "0.9"), ("boom_bays", "18"), ("outreach", "1"), ("inreach", "1"),
    ("travel_run", "0.5"), ("carry_height", "0.6"),
];

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn each_tool_reviews_clean_at_both_ends_of_the_domains() {
    for tool in ["0", "1", "2"] {
        for (label, sizes) in [("low", LOW), ("high", HIGH)] {
            let mut params = sizes.to_vec();
            params.push(("tool", tool));
            // the shortest boom with the farthest drop, and the other way round
            params.push(("drop_angle", if tool == "1" { "3.14" } else { "2.5" }));
            params.push(("cab_side", if label == "low" { "0" } else { "1" }));
            review(&format!("{label}{tool}"), &params);
        }
    }
}
