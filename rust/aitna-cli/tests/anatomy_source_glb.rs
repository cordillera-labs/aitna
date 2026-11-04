//! Source -> Rust compiler -> optional deformation IR -> native GLB.
//! Six structural anatomy stress fixtures from research PR #46. These test
//! skinning semantics, not absence of inverted tissue at deep flexion.
use std::path::Path;
use std::process::Command;

const CASES: [(&str, usize); 6] = [
    ("human_arm", 2),
    ("human_forearm_twist", 3),
    ("human_leg", 3),
    ("quadruped_fore", 3),
    ("quadruped_hind", 3),
    ("raptor_tail", 4),
];

fn document(buf: &[u8]) -> (serde_json::Value, &[u8]) {
    assert!(buf.len() > 28 && &buf[0..4] == b"glTF", "expected binary glTF");
    let total = u32::from_le_bytes(buf[8..12].try_into().unwrap()) as usize;
    assert_eq!(buf.len(), total);
    let n = u32::from_le_bytes(buf[12..16].try_into().unwrap()) as usize;
    let doc = serde_json::from_slice(&buf[20..20 + n]).expect("valid glTF JSON");
    (doc, &buf[20 + n + 8..])
}

#[test]
fn six_authored_anatomy_types_export_continuous_skinned_gltf() {
    for (name, joint_count) in CASES {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../aitna/eval/programs/anatomy_deform")
            .join(format!("{name}.aitna"));
        assert!(path.exists(), "missing authored source: {}", path.display());
        let dest = std::env::temp_dir()
            .join(format!("aitna-anatomy-{name}-{}.glb", std::process::id()));
        let _ = std::fs::remove_file(&dest);
        let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb"])
            .arg(&path)
            .arg("-o")
            .arg(&dest)
            .arg("--json")
            .output()
            .expect("launch native Aitna exporter");
        assert!(result.status.success(),
            "{name}: stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr));
        let review: serde_json::Value = serde_json::from_slice(&result.stdout)
            .expect("CLI --json returned export review");
        // The tail's three incommensurate periods produce a 4754.1-second
        // rational-LCM loop. Sampling it with the bounded GLB clip budget
        // would alias motion. The exporter must fail closed, not silently
        // emit a structurally valid but physically misleading animation.
        // Other five fixtures still have to export and decode successfully.
        if name == "raptor_tail" {
            // An exporter may avoid the pathological LCM by baking separate
            // clips. In that case it MUST pass the same real GLB decoding
            // assertions as every other fixture below. Only an explicit
            // bounded-timebase diagnostic permits skipping those assertions.
            if let Some(error) = review["animation_error"].as_str() {
                assert!(error.contains("E-ANIM-GLTF-TIMEBASE"),
                    "unexpected tail export error: {error}");
                assert!(error.contains("4096"),
                    "tail error must explain the bounded sampling budget: {error}");
                let _ = std::fs::remove_file(&dest);
                continue;
            }
        }
        assert!(review["animation_error"].is_null(),
            "{name}: animation bake failed: {}", review["animation_error"]);
        let bytes = std::fs::read(&dest).expect("source produced a GLB");
        let (doc, bin) = document(&bytes);
        let skins = doc["skins"].as_array().expect("source should emit glTF skins");
        assert_eq!(skins.len(), 1, "{name}: {doc:?}");
        let skin = &skins[0];
        assert_eq!(skin["joints"].as_array().unwrap().len(), joint_count, "{name}");
        let ibm = skin["inverseBindMatrices"].as_u64().unwrap() as usize;
        assert_eq!(doc["accessors"][ibm]["count"].as_u64().unwrap() as usize,
                   joint_count, "{name} inverse-bind matrix palette");

        let tissue = doc["nodes"].as_array().unwrap().iter()
            .find(|n| n["extras"]["aitna_part_id"] == "tissue")
            .unwrap_or_else(|| panic!("{name}: no named tissue node"));
        assert_eq!(tissue["skin"], 0, "{name} must bind tissue to skin");
        let mesh_idx = tissue["mesh"].as_u64().unwrap() as usize;
        let primitives = doc["meshes"][mesh_idx]["primitives"].as_array().unwrap();
        assert!(!primitives.is_empty(), "{name}: no tissue geometry");
        let mut weight_samples = 0;
        let mut seen_joints = std::collections::BTreeSet::new();
        for p in primitives {
            let a = &p["attributes"];
            for k in ["POSITION", "NORMAL", "JOINTS_0", "WEIGHTS_0"] {
                assert!(a[k].is_number(), "{name}: missing {k}");
            }
            let wi = a["WEIGHTS_0"].as_u64().unwrap() as usize;
            let ji = a["JOINTS_0"].as_u64().unwrap() as usize;
            let wacc = &doc["accessors"][wi];
            let jacc = &doc["accessors"][ji];
            assert_eq!(wacc["type"], "VEC4");
            assert_eq!(jacc["type"], "VEC4");
            assert_eq!(wacc["componentType"], 5126);
            assert_eq!(jacc["componentType"], 5123);
            assert_eq!(wacc["count"], jacc["count"], "{name}");
            let wview = &doc["bufferViews"][wacc["bufferView"].as_u64().unwrap() as usize];
            let jview = &doc["bufferViews"][jacc["bufferView"].as_u64().unwrap() as usize];
            let wn = wacc["count"].as_u64().unwrap() as usize;
            let wo = wview["byteOffset"].as_u64().unwrap_or(0) as usize
                   + wacc["byteOffset"].as_u64().unwrap_or(0) as usize;
            let jo = jview["byteOffset"].as_u64().unwrap_or(0) as usize
                   + jacc["byteOffset"].as_u64().unwrap_or(0) as usize;
            for i in 0..wn {
                let mut sum = 0.0;
                for k in 0..4 {
                    let offset = wo + (i * 4 + k) * 4;
                    let w = f32::from_le_bytes(bin[offset..offset + 4].try_into().unwrap());
                    let offset = jo + (i * 4 + k) * 2;
                    let j = u16::from_le_bytes(bin[offset..offset + 2].try_into().unwrap()) as usize;
                    assert!(w.is_finite() && w >= 0.0, "{name}: invalid weight");
                    if w > 0.0 {
                        assert!(j < joint_count, "{name}: invalid palette index {j}");
                        seen_joints.insert(j);
                    }
                    sum += w;
                }
                assert!((sum - 1.0).abs() < 1e-4, "{name}: unnormalized weights {sum}");
                weight_samples += 1;
            }
        }
        assert!(weight_samples > 0, "{name}: no sampled skin geometry");
        assert!(seen_joints.len() >= 2,
                "{name}: expected spatially distributed joint influence, got {seen_joints:?}");
        let animation = doc["animations"].as_array().expect("authored joint animation channels");
        assert!(!animation.is_empty(), "{name}: missing animation");
        let palette: std::collections::BTreeSet<usize> = skin["joints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| node.as_u64().expect("skin joint node index") as usize)
            .collect();
        assert_eq!(palette.len(), joint_count, "{name}: duplicate skin joint nodes");
        let mut animated_skin_joints = std::collections::BTreeSet::new();
        let mut nontrivial_rotation = false;
        for clip in animation {
            for channel in clip["channels"].as_array().expect("animation channels") {
                if channel["target"]["path"] == "rotation" {
                    let node = channel["target"]["node"]
                        .as_u64()
                        .expect("rotation target node") as usize;
                    assert!(palette.contains(&node),
                        "{name}: rotation channel targets non-skin node {node}");
                    let sampler_id = channel["sampler"].as_u64().expect("sampler ID") as usize;
                    let sampler = &clip["samplers"][sampler_id];
                    let output_id = sampler["output"].as_u64().expect("output accessor") as usize;
                    let output = &doc["accessors"][output_id];
                    assert_eq!(output["type"], "VEC4", "{name}: rotation output type");
                    assert_eq!(output["componentType"], 5126);
                    let count = output["count"].as_u64().unwrap() as usize;
                    assert!(count > 1, "{name}: rotation output needs multiple keys");
                    let view = &doc["bufferViews"][output["bufferView"].as_u64().unwrap() as usize];
                    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
                        + output["byteOffset"].as_u64().unwrap_or(0) as usize;
                    let quaternion = |i: usize| -> [f32; 4] {
                        std::array::from_fn(|k| {
                            let off = start + (i * 4 + k) * 4;
                            f32::from_le_bytes(bin[off..off + 4].try_into().unwrap())
                        })
                    };
                    let first = quaternion(0);
                    assert!(first.iter().all(|q| q.is_finite()));
                    for i in 1..count {
                        let next = quaternion(i);
                        assert!(next.iter().all(|q| q.is_finite()));
                        let dot: f32 = first.iter().zip(next).map(|(a, b)| a * b).sum();
                        if (1.0 - dot.abs()).abs() > 1e-4 {
                            nontrivial_rotation = true;
                        }
                    }
                    animated_skin_joints.insert(node);
                }
            }
        }
        assert!(!animated_skin_joints.is_empty(),
            "{name}: no skin palette joint has a rotation animation");
        assert!(nontrivial_rotation, "{name}: all exported quaternion samples are the same pose");
        std::fs::remove_file(dest).unwrap();
    }
}
