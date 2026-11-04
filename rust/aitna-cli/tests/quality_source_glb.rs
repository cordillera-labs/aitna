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
