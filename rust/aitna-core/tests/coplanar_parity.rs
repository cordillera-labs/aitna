//! The `B-ZFIGHT` exact-kernel differential — Rust side.
//!
//! `crate::exact2d` and `aitna/coplanar.py` must answer IDENTICALLY on
//! identical face inputs. `grammar_freeze/coplanar_cases.json` holds the
//! fixture and the expected plane keys, canonical probe points and region
//! areas; `aitna/test_coplanar.py` reads the same file. Read that module's
//! docstring for what each case covers and why.
//!
//! The corpus differential (`grammar_freeze/geo_review_equiv.py`) grades the
//! two ladders end to end, but it needs Blender and it feeds each kernel its
//! OWN mesh, so it cannot isolate the kernel from the mesh. This is the seam
//! where both sides see the same faces.

use std::path::PathBuf;

use aitna_core::exact2d::{coincident_region, face_plane};
use aitna_core::mat4::Vec3;
use serde_json::Value;

fn cases_path() -> PathBuf {
    // CARGO_MANIFEST_DIR = <root>/rust/aitna-core
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grammar_freeze/coplanar_cases.json")
}

fn tris(v: &Value) -> Vec<[Vec3; 3]> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|t| {
            let vs = t.as_array().unwrap();
            let pt = |i: usize| -> Vec3 {
                let c = vs[i].as_array().unwrap();
                [
                    c[0].as_f64().unwrap(),
                    c[1].as_f64().unwrap(),
                    c[2].as_f64().unwrap(),
                ]
            };
            [pt(0), pt(1), pt(2)]
        })
        .collect()
}

/// The plane key as the reference prints it: four decimal integers.
fn key_str(k: &aitna_core::exact2d::PlaneKey) -> String {
    format!("{:?}", k.iter().map(|i| i.to_string()).collect::<Vec<_>>())
}

fn want_key(v: &Value) -> String {
    format!(
        "{:?}",
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap().to_string())
            .collect::<Vec<_>>()
    )
}

#[test]
fn the_exact_kernel_matches_the_reference_case_for_case() {
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(cases_path()).unwrap()).unwrap();
    for case in doc["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let a = tris(&case["a"]);
        let b = tris(&case["b"]);
        let ka = face_plane(&a[0]).unwrap_or_else(|| panic!("{name}: face a has no plane"));
        let kb = face_plane(&b[0]).unwrap_or_else(|| panic!("{name}: face b has no plane"));
        assert_eq!(key_str(&ka), want_key(&case["key_a"]), "{name}: key_a");
        assert_eq!(key_str(&kb), want_key(&case["key_b"]), "{name}: key_b");
        let got = if ka == kb {
            coincident_region(&ka, &a, &b)
        } else {
            None
        };
        let want = &case["region"];
        if want.is_null() {
            assert!(got.is_none(), "{name}: expected no region, got one");
            continue;
        }
        let (probes, area) = got.unwrap_or_else(|| panic!("{name}: expected a region, got none"));
        let want_probes: Vec<Vec3> = want["probes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                let c = p.as_array().unwrap();
                [
                    c[0].as_f64().unwrap(),
                    c[1].as_f64().unwrap(),
                    c[2].as_f64().unwrap(),
                ]
            })
            .collect();
        assert_eq!(probes, want_probes, "{name}: probes");
        assert_eq!(area, want["area"].as_f64().unwrap(), "{name}: area");
    }
}
