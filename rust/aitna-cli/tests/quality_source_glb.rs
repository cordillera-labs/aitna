//! Quality integration gate: real Aitna source -> compiler -> skinned animated GLB.
//! This is deliberately separate from the six structural fixtures and the
//! research-only analytic field probes. The native exporter must realize the
//! tapered elliptical loft rather than silently substituting a cylinder.
use std::path::Path;
use std::process::Command;

fn glb_document(bytes: &[u8]) -> (serde_json::Value, &[u8]) {
    assert!(bytes.len() > 28 && &bytes[..4] == b"glTF", "expected GLB");
    let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(total, bytes.len(), "GLB length");
    let json_size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&bytes[20..20 + json_size]).expect("glTF JSON");
    let bin_start = 20 + json_size;
    let bin_len = u32::from_le_bytes(bytes[bin_start..bin_start + 4].try_into().unwrap()) as usize;
    assert_eq!(&bytes[bin_start + 4..bin_start + 8], b"BIN\0");
    let bin = &bytes[bin_start + 8..bin_start + 8 + bin_len];
    (doc, bin)
}

fn positions(doc: &serde_json::Value, bin: &[u8], accessor: usize) -> Vec<[f32; 3]> {
    let acc = &doc["accessors"][accessor];
    assert_eq!(acc["componentType"], 5126, "POSITION must be f32");
    assert_eq!(acc["type"], "VEC3");
    let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let count = acc["count"].as_u64().unwrap() as usize;
    let stride = view["byteStride"].as_u64().unwrap_or(12) as usize;
    assert!(stride >= 12);
    let first = view["byteOffset"].as_u64().unwrap_or(0) as usize
        + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    (0..count)
        .map(|i| {
            let start = first + i * stride;
            assert!(start + 12 <= bin.len(), "POSITION accessor out of range");
            std::array::from_fn(|k| {
                let a = start + k * 4;
                f32::from_le_bytes(bin[a..a + 4].try_into().unwrap())
            })
        })
        .collect()
}

#[test]
fn tapered_elliptical_arm_source_compiles_to_animated_skinned_glb() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/research/quality_fixtures/tapered_elliptical_arm.aitna");
    assert!(src.is_file(), "missing source: {}", src.display());
    let dest = std::env::temp_dir().join(format!(
        "aitna-quality-tapered-arm-{}.glb", std::process::id()
    ));
    let _ = std::fs::remove_file(&dest);
    let output = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(&src)
        .arg("-o")
        .arg(&dest)
        .arg("--json")
        .output()
        .expect("run native Aitna exporter");
    assert!(
        output.status.success(),
        "source-to-GLB failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let review: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("export JSON review");
    assert!(
        review["animation_error"].is_null(),
        "animation error: {}",
        review["animation_error"]
    );

    let glb = std::fs::read(&dest).expect("exporter wrote GLB");
    let (doc, bin) = glb_document(&glb);
    let skins = doc["skins"].as_array().expect("missing skin");
    assert_eq!(skins.len(), 1);
    assert_eq!(skins[0]["joints"].as_array().unwrap().len(), 2);
    let tissue = doc["nodes"]
        .as_array()
        .expect("GLB nodes")
        .iter()
        .find(|n| n["extras"]["aitna_part_id"] == "tissue")
        .expect("named tissue node");
    assert_eq!(tissue["skin"], 0);
    let mesh = &doc["meshes"][tissue["mesh"].as_u64().unwrap() as usize];
    let mut rest = Vec::new();
    for primitive in mesh["primitives"].as_array().expect("mesh primitives") {
        let attrs = &primitive["attributes"];
        assert!(attrs["JOINTS_0"].is_u64(), "missing joint weights");
        assert!(attrs["WEIGHTS_0"].is_u64(), "missing skin weights");
        rest.extend(positions(
            &doc,
            bin,
            attrs["POSITION"].as_u64().expect("POSITION accessor") as usize,
        ));
    }
    assert!(!rest.is_empty(), "no realized tissue");
    assert!(rest.iter().flatten().all(|x| x.is_finite()));

    // The GLB basis rotates Z-up to Y-up but does not change X or the
    // radial norm sqrt(y^2 + z^2). This is independent of triangulation.
    let radial = |p: &&[f32; 3]| (p[1] * p[1] + p[2] * p[2]).sqrt();
    let root: Vec<_> = rest.iter().filter(|p| p[0].abs() < 0.05).collect();
    let tip: Vec<_> = rest.iter().filter(|p| (p[0] + 2.0).abs() < 0.05).collect();
    assert!(!root.is_empty() && !tip.is_empty(), "missing both loft endpoints");
    let root_radius = root.iter().map(&radial).fold(0.0f32, f32::max);
    let tip_radius = tip.iter().map(&radial).fold(0.0f32, f32::max);
    assert!(
        root_radius > tip_radius * 1.7,
        "realized tissue did not taper: root={root_radius}, tip={tip_radius}"
    );
    let root_y = root.iter().map(|p| p[1].abs()).fold(0.0f32, f32::max);
    let root_z = root.iter().map(|p| p[2].abs()).fold(0.0f32, f32::max);
    assert!(
        (root_y / root_z).max(root_z / root_y) > 1.15,
        "realized loft lost ellipse anisotropy: {root_y} vs {root_z}"
    );

    let animations = doc["animations"].as_array().expect("joint animation missing");
    assert!(!animations.is_empty());
    assert!(animations.iter().any(|a| {
        a["channels"].as_array().is_some_and(|cs| cs.iter().any(|c| {
            c["target"]["path"] == "rotation"
        }))
    }), "missing rotation animation");
    std::fs::remove_file(dest).expect("remove temporary GLB");
}

fn arm_payload(doc: &serde_json::Value, bin: &[u8]) -> (Vec<[f32; 3]>, Vec<[f32; 4]>) {
    let tissue = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["extras"]["aitna_part_id"] == "tissue")
        .expect("named tissue node");
    assert_eq!(tissue["skin"], 0, "arm must stay skinned");
    let mesh = &doc["meshes"][tissue["mesh"].as_u64().unwrap() as usize];
    let mut vertices = Vec::new();
    let mut weights = Vec::new();
    for primitive in mesh["primitives"].as_array().unwrap() {
        let attrs = &primitive["attributes"];
        vertices.extend(positions(
            doc,
            bin,
            attrs["POSITION"].as_u64().unwrap() as usize,
        ));
        let acc = &doc["accessors"][attrs["WEIGHTS_0"].as_u64().unwrap() as usize];
        assert_eq!(acc["componentType"], 5126);
        assert_eq!(acc["type"], "VEC4");
        let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
            + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = view["byteStride"].as_u64().unwrap_or(16) as usize;
        for i in 0..acc["count"].as_u64().unwrap() as usize {
            let off = start + i * stride;
            assert!(off + 16 <= bin.len());
            weights.push(std::array::from_fn(|k| {
                f32::from_le_bytes(bin[off + 4 * k..off + 4 * (k + 1)].try_into().unwrap())
            }));
        }
    }
    (vertices, weights)
}

#[test]
fn authored_additive_rest_fields_change_arm_glb_without_rebinding_skin() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/research/quality_fixtures/field_sculpted_arm.aitna");
    let source = std::fs::read_to_string(&fixture).expect("field-sculpted arm fixture");
    // A second export of the EXACT same source with only the rest-field
    // relations omitted is the baseline. Mesh topology and skin identities
    // should not change when a rest sculpt modifies the embedding.
    let undisplaced: String = source
        .lines()
        .filter(|s| !s.trim_start().starts_with("displace tissue with:"))
        .map(|s| format!("{s}\n"))
        .collect();
    let dir = std::env::temp_dir().join(format!("aitna-field-arm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let plain = dir.join("base.aitna");
    std::fs::write(&plain, undisplaced).unwrap();

    let export = |source_path: &Path, output_name: &str| {
        let out = dir.join(output_name);
        let status = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["export", "glb"])
            .arg(source_path)
            .arg("-o")
            .arg(&out)
            .arg("--json")
            .output()
            .expect("run Aitna exporter");
        assert!(
            status.status.success(),
            "{}: stdout {} stderr {}",
            source_path.display(),
            String::from_utf8_lossy(&status.stdout),
            String::from_utf8_lossy(&status.stderr),
        );
        let review: serde_json::Value =
            serde_json::from_slice(&status.stdout).expect("export review");
        assert!(review["animation_error"].is_null(), "{}", review["animation_error"]);
        let glb = std::fs::read(out).unwrap();
        let (doc, bytes) = glb_document(&glb);
        let (vertices, weights) = arm_payload(&doc, bytes);
        assert!(doc["animations"].as_array().is_some_and(|v| !v.is_empty()));
        (vertices, weights)
    };

    let (base, base_weights) = export(&plain, "base.glb");
    let (sculpt, sculpt_weights) = export(&fixture, "sculpt.glb");
    assert_eq!(base.len(), sculpt.len(), "a displacement must not change topology");
    assert_eq!(base_weights, sculpt_weights, "sculpt changed original-rest skin weights");
    let differences: Vec<f32> = base.iter().zip(&sculpt).map(|(a,b)| {
        ((a[0]-b[0]).powi(2) + (a[1]-b[1]).powi(2) + (a[2]-b[2]).powi(2)).sqrt()
    }).collect();
    assert!(
        differences.iter().any(|&d| d > 0.04),
        "authoring displace made no meaningful change: maximum delta {:?}",
        differences.iter().copied().reduce(f32::max)
    );
    assert!(
        differences.iter().any(|&d| d < 1e-6),
        "local fields unexpectedly displaced every tissue vertex"
    );
    assert!(sculpt.iter().flatten().all(|v| v.is_finite()));
    std::fs::remove_dir_all(dir).unwrap();
}


#[test]
fn source_authored_elbow_correctives_export_nonconstant_morph_weights() {
    // I2 integration gate: exercise the actual .aitna parser, compiler and
    // native GLB exporter, not an isolated deformation adapter or JSON mock.
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/research/quality_fixtures/field_sculpted_arm.aitna");
    let dest = std::env::temp_dir().join(format!(
        "aitna-corrective-morph-{}.glb", std::process::id()
    ));
    let _ = std::fs::remove_file(&dest);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(&fixture)
        .arg("-o")
        .arg(&dest)
        .arg("--json")
        .output()
        .expect("launch native exporter");
    assert!(
        result.status.success(),
        "source-to-GLB failed: stdout {} stderr {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let review: serde_json::Value =
        serde_json::from_slice(&result.stdout).expect("export review");
    assert!(review["animation_error"].is_null(), "{}", review["animation_error"]);
    let glb = std::fs::read(&dest).expect("GLB output");
    let (doc, bin) = glb_document(&glb);
    let tissue = doc["nodes"].as_array().unwrap().iter()
        .find(|node| node["extras"]["aitna_part_id"] == "tissue")
        .expect("source tissue node");
    assert!(tissue["skin"].is_u64(), "correctives must remain pre-skin");
    let mesh = &doc["meshes"][tissue["mesh"].as_u64().unwrap() as usize];
    let primitives = mesh["primitives"].as_array().expect("tissue primitives");
    assert!(!primitives.is_empty());
    let target_count = primitives[0]["targets"].as_array()
        .expect("source corrective morph targets").len();
    assert!(target_count >= 2, "expected both elbow correctives");
    let mut nonzero_geometry = false;
    for primitive in primitives {
        let targets = primitive["targets"].as_array().expect("morph targets on every primitive");
        assert_eq!(targets.len(), target_count);
        for target in targets {
            let index = target["POSITION"].as_u64().expect("POSITION morph delta") as usize;
            let deltas = positions(&doc, bin, index);
            assert!(deltas.iter().flatten().all(|x| x.is_finite()));
            nonzero_geometry |= deltas.iter().any(|d| d.iter().any(|x| x.abs() > 1e-5));
        }
    }
    assert!(nonzero_geometry, "source correctives lowered to zero morph geometry");

    let tissue_index = doc["nodes"].as_array().unwrap().iter()
        .position(|node| node["extras"]["aitna_part_id"] == "tissue")
        .unwrap() as u64;
    let mut animated = false;
    for animation in doc["animations"].as_array().expect("source animation") {
        let samplers = animation["samplers"].as_array().unwrap();
        for channel in animation["channels"].as_array().unwrap() {
            if channel["target"]["node"].as_u64() != Some(tissue_index)
                || channel["target"]["path"] != "weights" {
                continue;
            }
            let sampler = &samplers[channel["sampler"].as_u64().unwrap() as usize];
            let input = &doc["accessors"][sampler["input"].as_u64().unwrap() as usize];
            let output = &doc["accessors"][sampler["output"].as_u64().unwrap() as usize];
            assert_eq!(input["type"], "SCALAR");
            assert_eq!(output["type"], "SCALAR");
            assert_eq!(output["componentType"], 5126);
            let key_count = input["count"].as_u64().unwrap() as usize;
            assert!(key_count > 1, "corrective clip must have multiple poses");
            assert_eq!(input["componentType"], 5126, "time samples must be f32");
            assert_eq!(sampler["interpolation"], "LINEAR",
                "off-keyframe reconstruction requires linear GLB morph interpolation");
            let input_view = &doc["bufferViews"][input["bufferView"].as_u64().unwrap() as usize];
            let time_base = input_view["byteOffset"].as_u64().unwrap_or(0) as usize
                + input["byteOffset"].as_u64().unwrap_or(0) as usize;
            let time_stride = input_view["byteStride"].as_u64().unwrap_or(4) as usize;
            assert!(time_stride >= 4);
            let times: Vec<f32> = (0..key_count).map(|i| {
                let offset = time_base + i * time_stride;
                assert!(offset + 4 <= bin.len(), "morph time accessor out of bounds");
                f32::from_le_bytes(bin[offset..offset + 4].try_into().unwrap())
            }).collect();
            assert!(times.iter().all(|t| t.is_finite()));
            assert!(times.windows(2).all(|w| w[1] > w[0]),
                "morph clip timestamps must strictly increase");
            assert_eq!(output["count"].as_u64().unwrap() as usize, key_count * target_count);
            let view = &doc["bufferViews"][output["bufferView"].as_u64().unwrap() as usize];
            let base = view["byteOffset"].as_u64().unwrap_or(0) as usize
                + output["byteOffset"].as_u64().unwrap_or(0) as usize;
            let values: Vec<f32> = (0..key_count * target_count).map(|i| {
                let offset = base + i * 4;
                assert!(offset + 4 <= bin.len());
                f32::from_le_bytes(bin[offset..offset + 4].try_into().unwrap())
            }).collect();
            assert!(values.iter().all(|v| v.is_finite() && *v >= -1e-6 && *v <= 1.0 + 1e-6));
            assert!(values[..target_count].iter().all(|v| v.abs() < 1e-5),
                "rest pose must not activate a corrective");
            animated |= values.chunks_exact(target_count).skip(1)
                .any(|weights| weights.iter().any(|v| *v > 1e-4));
            // Decode a pose strictly between exported keys, rather than treating
            // nonconstant key values as proof of interpolated GLB motion.
            let mut off_keyframe_motion = false;
            for i in 0..key_count - 1 {
                let t = (times[i] as f64 + times[i + 1] as f64) * 0.5;
                let alpha = (t - times[i] as f64)
                    / (times[i + 1] as f64 - times[i] as f64);
                assert!(alpha > 0.0 && alpha < 1.0);
                let left = &values[i * target_count..(i + 1) * target_count];
                let right = &values[(i + 1) * target_count..(i + 2) * target_count];
                let midpoint: Vec<f64> = left.iter().zip(right).map(|(&a, &b)| {
                    (1.0 - alpha) * a as f64 + alpha * b as f64
                }).collect();
                assert!(midpoint.iter().all(|v| v.is_finite()));
                if left.iter().zip(right).any(|(a,b)| (a-b).abs() > 1e-4) {
                    assert!(midpoint.iter().zip(left).any(|(m,l)| (m - *l as f64).abs() > 1e-6));
                    assert!(midpoint.iter().zip(right).any(|(m,r)| (m - *r as f64).abs() > 1e-6));
                    off_keyframe_motion = true;
                }
            }
            assert!(off_keyframe_motion,
                "no independently decoded off-keyframe morph motion");
        }
    }
    assert!(animated, "no nonconstant pose-driven morph-weight clip exported");
    std::fs::remove_file(dest).unwrap();
}
