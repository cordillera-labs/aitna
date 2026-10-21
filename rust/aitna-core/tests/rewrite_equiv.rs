//! Part 11's source-safety gate: Python and Rust must make the same rewrite,
//! or refuse it with the same reason, for every route across the corpus.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}
fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus")
}

fn body(op: &str, reference: &Value) -> Value {
    let delta = json!({"x": 0.25, "y": -0.5, "z": 0.75});
    let quat = json!({"x": 0.2, "y": -0.1, "z": 0.3, "w": 0.9});
    let refs = json!({"x": reference, "y": reference, "z": reference});
    match op {
        "rewrite_move" => json!({"source_ref": reference, "axis":"x", "delta":0.25}),
        "rewrite_move_vec" => json!({"source_ref": reference, "delta":delta}),
        "rewrite_rotate" => json!({"source_ref": reference, "axis":"z", "delta":0.25}),
        "rewrite_scalar" => json!({"source_ref": reference, "delta":0.25}),
        "rewrite_scale" => json!({"source_ref": reference, "scale":{"x":1.5,"y":0.5,"z":2.0}}),
        "rewrite_scale_value" => {
            json!({"source_ref": reference, "scale":{"x":2,"y":2,"z":2}, "scale_kind":"scalar"})
        }
        "rewrite_scalar_components" => json!({"refs":refs, "values":delta, "op":"add"}),
        "rewrite_frame_components_rotate" => json!({"normal_refs":refs,"up_refs":refs,"quat":quat}),
        "rewrite_rotated_vec_components" => json!({"refs":refs,"quat":quat}),
        "rewrite_axis_segment_components_move" => {
            json!({"start_refs":refs,"end_refs":refs,"delta":delta})
        }
        "rewrite_axis_segment_components_rotate" => {
            json!({"start_refs":refs,"end_refs":refs,"quat":quat})
        }
        "rewrite_anchor_move" => {
            json!({"source_ref":reference,"anchor_kind":"point","delta":delta})
        }
        "rewrite_anchor_rotate" => json!({"source_ref":reference,"anchor_kind":"axis","quat":quat}),
        "rewrite_mount_move" => json!({"source_ref":reference,"mount_kind":"pivot","delta":delta}),
        "rewrite_mount_rotate" => json!({"source_ref":reference,"mount_kind":"pivot","quat":quat}),
        "rewrite_mount_sample" => {
            json!({"source_ref":reference,"mount_kind":"path-sample","delta":{"t":0.25}})
        }
        "rewrite_placement_move" => {
            json!({"source_ref":reference,"placement_kind":"vec","delta":delta})
        }
        "rewrite_placement_rotate" => json!({"source_ref":reference,"quat":quat}),
        _ => unreachable!(),
    }
}

fn key(op: &str) -> &'static str {
    match op {
        "rewrite_move" | "rewrite_move_vec" => "move",
        "rewrite_rotate" => "angle",
        "rewrite_scalar" => "value",
        "rewrite_scale" | "rewrite_scale_value" => "scale",
        "rewrite_scalar_components" => "values",
        "rewrite_rotated_vec_components" => "vec",
        "rewrite_axis_segment_components_move" | "rewrite_axis_segment_components_rotate" => {
            "segment"
        }
        "rewrite_anchor_move" | "rewrite_mount_move" | "rewrite_placement_move" => "origin",
        "rewrite_mount_sample" => "sample",
        _ => "basis",
    }
}

#[test]
fn rewrite_routes_match_python_over_the_corpus() {
    let repo = root();
    let dir = corpus();
    let output = Command::new("python3")
        .env("PYTHONPATH", &repo)
        .arg(repo.join("grammar_freeze/rewrite_ref.py"))
        .arg(&dir)
        .output()
        .expect("run reference");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let want: Value = serde_json::from_slice(&output.stdout).expect("reference json");
    let mut failures = Vec::new();
    for (name, cases) in
        serde_json::from_value::<BTreeMap<String, Vec<Value>>>(want["corpus"].clone())
            .expect("corpus cases")
    {
        let src = std::fs::read_to_string(dir.join(&name)).unwrap();
        for case in cases {
            let op = case["op"].as_str().unwrap();
            let got = aitna_core::rewrite::rewrite_request(&src, op, &body(op, &case["ref"]));
            let got = match got {
                Ok(value) => json!({"ok":[value["source"].clone(), value[key(op)].clone()]}),
                Err(error) => json!({"error":error}),
            };
            let expected = if case.get("ok").is_some() {
                json!({"ok":case["ok"]})
            } else {
                json!({"error":case["error"]})
            };
            if got != expected {
                failures.push(format!(
                    "{name} {op} {}: want {:?}, got {got}",
                    case["ref"], case,
                ));
                if failures.len() == 20 {
                    break;
                }
            }
        }
    }
    for case in want["positive"].as_array().expect("positive cases") {
        let op = case["op"].as_str().unwrap();
        let got = aitna_core::rewrite::rewrite_request(
            case["source"].as_str().unwrap(),
            op,
            &case["body"],
        );
        let got = match got {
            Ok(value) => json!({"ok":[value["source"].clone(), value[key(op)].clone()]}),
            Err(error) => json!({"error":error}),
        };
        let expected = json!({"ok":case["ok"]});
        if got != expected {
            failures.push(format!("positive {op}: want {expected}, got {got}"));
        }
    }
    assert!(
        failures.is_empty(),
        "rewrite mismatches:\n{}",
        failures.join("\n")
    );
}
