//! Rig-pose golden conformance — the port's animation contract.
//!
//! Reproduces `aitna/golden/rigmath_golden.json` (emitted by
//! `aitna/test_rigmath.py`): the `track_z_y` quats, `sample_polyline` probes,
//! and full per-binding joint/part world matrices for the fixture assets. Joint
//! METADATA (kind/pivot/axis/parent/path) comes from the committed IR fixtures
//! `ide/test/fixtures/<asset>.ir.json` (same hermetic replay the JS port uses in
//! `ide/test/pose-conformance.mjs`). The golden is the authority: if this fails,
//! the Rust port drifted from `rigmath.py` — fix the port, never the golden.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use aitna_core::curve::PathRead;
use aitna_core::geo::Piece;
use aitna_core::mat4::{Mat4, Vec3};
use aitna_core::rigmath::{
    joint_worlds, part_worlds, quat_to_mat4, track_z_y, Joint, JointKind, Quat,
};
use aitna_core::pathmath::sample_polyline;
use serde_json::Value;

/// Contract tolerance. The golden stores matrices rounded to 9 decimals and
/// quats to 12; the port runs the same IEEE-754 ops, so the residual is
/// rounding + a few transcendental ULPs — comfortably under the golden's own
/// stated `tolerance` of 1e-9.
const TOL: f64 = 1e-9;

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = <root>/rust/aitna-core
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn vec3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("array");
    [f(&a[0]), f(&a[1]), f(&a[2])]
}
fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}
fn mat16(v: &Value) -> [f64; 16] {
    let a = v.as_array().expect("array");
    let mut m = [0.0; 16];
    for (i, e) in a.iter().enumerate() {
        m[i] = f(e);
    }
    m
}

fn mat_err(a: &[f64; 16], b: &[f64; 16]) -> f64 {
    (0..16).fold(0.0, |w, i| w.max((a[i] - b[i]).abs()))
}

/// Load the pose-relevant joint records + part→joint owner map from an IR
/// fixture (the pose math reads only a subset of the full IR record).
fn load_fixture(asset: &str) -> (Vec<Joint>, HashMap<String, String>) {
    let path = repo_root()
        .join("ide/test/fixtures")
        .join(format!("{asset}.ir.json"));
    let ir: Value = serde_json::from_str(&fs::read_to_string(&path).expect("fixture")).unwrap();
    let joints = ir["joints"]
        .as_array()
        .expect("joints")
        .iter()
        .map(|j| Joint {
            id: j["id"].as_str().unwrap().to_string(),
            kind: JointKind::from(j["kind"].as_str().unwrap()),
            pivot: vec3(&j["pivot"]),
            axis: vec3(&j["axis"]),
            path_pieces: j["path_pieces"]
                .as_array()
                .map(|ps| ps.iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect()),
            rail_turn: serde_json::from_value(j["rail_turn"].clone()).unwrap(),
            parent: j["parent"].as_str().map(str::to_string),
            rest: j["rest"].as_f64().unwrap_or(0.0),
        })
        .collect();
    let owner = ir["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|p| {
            let owner = p["owner"].as_str()?;
            Some((p["id"].as_str().unwrap().to_string(), owner.to_string()))
        })
        .collect();
    (joints, owner)
}

fn golden() -> Value {
    let path = repo_root().join("aitna/golden/rigmath_golden.json");
    serde_json::from_str(&fs::read_to_string(&path).expect("golden")).unwrap()
}

#[test]
fn travel_turn_matches_golden() {
    let g = golden();
    let entries = g["travel_turn"].as_array().unwrap();
    assert!(!entries.is_empty());
    for e in entries {
        let quat = |v: &Value| -> Quat { serde_json::from_value(v.clone()).unwrap() };
        let got = quat_to_mat4(aitna_core::rigmath::travel_turn(
            serde_json::from_value(e["turn"].clone()).unwrap(),
            vec3(&e["v"]),
        )).m;
        let err = mat_err(&got, &quat_to_mat4(quat(&e["q"])).m);
        assert!(err < 1e-9, "{e}: {err}");
    }
}

#[test]
fn track_z_y_matches_golden() {
    let g = golden();
    let entries = g["track_z_y"].as_array().unwrap();
    assert!(!entries.is_empty());
    let mut worst = 0.0;
    for e in entries {
        let v = vec3(&e["v"]);
        let q_golden: Quat = {
            let a = e["q"].as_array().unwrap();
            [f(&a[0]), f(&a[1]), f(&a[2]), f(&a[3])]
        };
        // Compare as ROTATIONS (sign-insensitive), like the JS conformance test.
        let got = quat_to_mat4(track_z_y(v)).m;
        let want = quat_to_mat4(q_golden).m;
        worst = f64::max(worst, mat_err(&got, &want));
    }
    assert!(worst < TOL, "track_z_y worst error {worst:e} >= {TOL:e}");
}

#[test]
fn sample_polyline_matches_golden() {
    let g = golden();
    let entries = g["sample_polyline"].as_array().unwrap();
    assert!(!entries.is_empty());
    let mut worst: f64 = 0.0;
    for e in entries {
        let pts: Vec<Vec3> = e["pts"].as_array().unwrap().iter().map(vec3).collect();
        let t = f(&e["t"]);
        let (point, tangent) = sample_polyline(&pts, t).expect("sample");
        let gp = vec3(&e["point"]);
        let gt = vec3(&e["tangent"]);
        for k in 0..3 {
            worst = worst.max((point[k] - gp[k]).abs());
            worst = worst.max((tangent[k] - gt[k]).abs());
        }
    }
    assert!(worst < TOL, "sample_polyline worst error {worst:e} >= {TOL:e}");
}

/// AF-305: a point of a rail is on the exact curve.
#[test]
fn rail_matches_golden() {
    let g = golden();
    let entries = g["rail"].as_array().unwrap();
    assert!(!entries.is_empty());
    for e in entries {
        let pieces: Vec<Piece> = serde_json::from_value(e["pieces"].clone()).expect("pieces");
        let (point, tangent) = PathRead::rail(Some(&pieces)).expect("a rail").at(f(&e["t"]));
        let (gp, gt) = (vec3(&e["point"]), vec3(&e["tangent"]));
        for k in 0..3 {
            let err = (point[k] - gp[k]).abs().max((tangent[k] - gt[k]).abs());
            assert!(err < TOL, "{e}: {point:?} {tangent:?}");
        }
    }
}

#[test]
fn asset_poses_match_golden() {
    let g = golden();
    let assets = g["assets"].as_array().unwrap();
    assert!(!assets.is_empty());
    let mut report = Vec::new();
    for a in assets {
        let name = a["asset"].as_str().unwrap();
        let (joints, owner) = load_fixture(name);
        let mut worst_j: f64 = 0.0;
        let mut worst_p: f64 = 0.0;
        for b in a["bindings"].as_array().unwrap() {
            let dofs: HashMap<String, f64> = b["dofs"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), f(v)))
                .collect();
            let jw = joint_worlds(&joints, &dofs);
            let pw = part_worlds(&joints, &owner, &dofs);
            for (n, m) in b["joints"].as_object().unwrap() {
                let got = jw.get(n).unwrap_or_else(|| panic!("{name}: joint {n} not posed"));
                worst_j = worst_j.max(mat_err(&got.m, &mat16(m)));
            }
            for (n, m) in b["parts"].as_object().unwrap() {
                let got = pw.get(n).unwrap_or_else(|| panic!("{name}: part {n} not posed"));
                worst_p = worst_p.max(mat_err(&got.m, &mat16(m)));
            }
        }
        report.push(format!(
            "{name}: worst joint {worst_j:e}, worst part {worst_p:e}"
        ));
        assert!(
            worst_j < TOL && worst_p < TOL,
            "{name}: pose drift (joint {worst_j:e}, part {worst_p:e}) >= {TOL:e}"
        );
    }
    // Surface the residuals so a marginal port is visible in `--nocapture`.
    for line in report {
        println!("  {line}");
    }
}

// Frame-law unit checks (mirror aitna/test_rigmath.test_units) — lock the laws
// independently of the golden fixtures.
#[test]
fn frame_law_units() {
    use std::f64::consts::PI;
    let close = |a: &Mat4, b: &Mat4| mat_err(&a.m, &b.m) < 1e-12;

    // hinge about +Z at pivot (1,0,0), dof 90° = T(pivot)·Rz(90°)
    let j = Joint {
        id: "h".into(),
        kind: JointKind::Hinge,
        pivot: [1.0, 0.0, 0.0],
        axis: [0.0, 0.0, 1.0],
        path_pieces: None,
        rail_turn: None,
        parent: None,
        rest: 0.0,
    };
    let got = aitna_core::rigmath::joint_local(&j, PI / 2.0);
    let want = Mat4::translate([1.0, 0.0, 0.0]).matmul(&Mat4::rot('z', PI / 2.0));
    assert!(close(&got, &want), "hinge local");

    // slide along +X from pivot (0,2,0), dof 0.5 → T(0.5,2,0)
    let s = Joint {
        id: "s".into(),
        kind: JointKind::Slide,
        pivot: [0.0, 2.0, 0.0],
        axis: [1.0, 0.0, 0.0],
        path_pieces: None,
        rail_turn: None,
        parent: None,
        rest: 0.0,
    };
    assert!(
        close(
            &aitna_core::rigmath::joint_local(&s, 0.5),
            &Mat4::translate([0.5, 2.0, 0.0])
        ),
        "slide local"
    );

    // travel on straight +X path at t=0.25 of a 2-long path → x=0.5, +Z→tangent
    let t = Joint {
        id: "t".into(),
        kind: JointKind::Travel,
        pivot: [0.0, 0.0, 0.0],
        axis: [1.0, 0.0, 0.0],
        path_pieces: Some(vec![aitna_core::geo::Piece::Line {
            a: [0.0, 0.0, 0.0],
            b: [2.0, 0.0, 0.0],
        }]),
        rail_turn: None,
        parent: None,
        rest: 0.0,
    };
    let r = aitna_core::rigmath::joint_local(&t, 0.25).rows();
    assert!((r[0][3] - 0.5).abs() < 1e-9, "travel position");
    assert!(
        (r[0][2] - 1.0).abs() < 1e-9 && r[1][2].abs() < 1e-9 && r[2][2].abs() < 1e-9,
        "travel Z→tangent"
    );
}
