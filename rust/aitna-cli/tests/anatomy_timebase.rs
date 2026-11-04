//! Regression: a useful commensurate tail loop exports while a pathological
//! shared-loop LCM reports its timebase loss. Never silently under-sample it.
use std::path::Path;
use std::process::Command;

#[test]
fn incommensurate_tail_animation_reports_bounded_export_error() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/eval/programs/anatomy_deform/raptor_tail.aitna");
    let authored = std::fs::read_to_string(&source).expect("raptor source fixture");
    let originals = [
        ("animate tail_mid pingpong period: 2.0", "animate tail_mid pingpong period: 1.95"),
        ("animate tail_distal pingpong period: 2.4", "animate tail_distal pingpong period: 2.3"),
        ("animate tail_tip pingpong period: 3.0", "animate tail_tip pingpong period: 2.65"),
    ];
    let mut bad_timebase = authored;
    for (normal, pathological) in originals {
        assert!(bad_timebase.contains(normal), "base fixture changed: missing {normal}");
        bad_timebase = bad_timebase.replace(normal, pathological);
    }
    let source_path = std::env::temp_dir()
        .join(format!("aitna-raptor-bad-timebase-{}.aitna", std::process::id()));
    let dest_path = std::env::temp_dir()
        .join(format!("aitna-raptor-bad-timebase-{}.glb", std::process::id()));
    std::fs::write(&source_path, bad_timebase).expect("write timebase stress source");
    let _ = std::fs::remove_file(&dest_path);
    let output = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(&source_path)
        .arg("-o")
        .arg(&dest_path)
        .arg("--json")
        .output()
        .expect("launch native exporter");
    // The review currently carries animation errors in JSON, even when the
    // CLI itself returns success. Require the precise refusal, not a crash.
    assert!(
        output.status.success(),
        "unexpected CLI failure: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let review: serde_json::Value = serde_json::from_slice(&output.stdout)
        .expect("export review JSON");
    let error = review["animation_error"].as_str().unwrap_or("");
    assert!(
        error.contains("E-ANIM-GLTF-TIMEBASE"),
        "pathological three-period loop must be diagnosed, got {review}"
    );
    let _ = std::fs::remove_file(source_path);
    let _ = std::fs::remove_file(dest_path);
}


/// Read an ordinary tightly packed float accessor from a binary glTF chunk.
/// The glTF writer may place accessors at different buffer-view offsets.
fn float_accessor(doc: &serde_json::Value, bin: &[u8], id: usize, width: usize) -> Vec<Vec<f32>> {
    let accessor = &doc["accessors"][id];
    assert_eq!(accessor["componentType"], 5126, "expected f32 accessor");
    assert_eq!(
        accessor["type"],
        if width == 1 { "SCALAR" } else { "VEC4" }
    );
    let view = &doc["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
    let count = accessor["count"].as_u64().unwrap() as usize;
    let stride = view["byteStride"].as_u64().unwrap_or((width * 4) as u64) as usize;
    assert!(stride >= width * 4);
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
        + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    (0..count)
        .map(|i| {
            (0..width)
                .map(|k| {
                    let offset = start + stride * i + 4 * k;
                    assert!(offset + 4 <= bin.len(), "accessor exceeds BIN chunk");
                    f32::from_le_bytes(bin[offset..offset + 4].try_into().unwrap())
                })
                .collect()
        })
        .collect()
}

fn rotation_at(times: &[f32], rotations: &[Vec<f32>], t: f32) -> [f32; 4] {
    assert_eq!(times.len(), rotations.len());
    let (idx, nearest) = times
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| ((**a - t).abs()).total_cmp(&((**b - t).abs())))
        .expect("nonempty animation track");
    assert!(
        (*nearest - t).abs() <= 0.07,
        "animation sampling too sparse at {t}s; nearest key is {nearest}s"
    );
    rotations[idx].as_slice().try_into().expect("quaternion accessor")
}

fn quaternion_similarity(a: [f32; 4], b: [f32; 4]) -> f32 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum::<f32>().abs()
}

#[test]
fn raptor_tail_export_preserves_three_distinct_joint_periods() {
    // The periods deliberately differ, but have a small common loop.
    // If the exporter drives every joint with the same waveform, this test
    // fails even when all three rotation channels are nonconstant.
    const PERIODS: [(&str, f32); 3] = [
        ("tail_mid", 2.0),
        ("tail_distal", 2.4),
        ("tail_tip", 3.0),
    ];
    assert!(PERIODS[0].1 != PERIODS[1].1 && PERIODS[1].1 != PERIODS[2].1);

    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/eval/programs/anatomy_deform/raptor_tail.aitna");
    let authored = std::fs::read_to_string(&source).expect("raptor source");
    for (joint, period) in PERIODS {
        let line = format!("animate {joint} pingpong period: {period:.1}");
        assert!(authored.contains(&line), "fixture period changed: {line}");
    }

    let dest = std::env::temp_dir().join(format!(
        "aitna-raptor-periods-{}.glb",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&dest);
    let output = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(&source)
        .arg("-o")
        .arg(&dest)
        .arg("--json")
        .output()
        .expect("run native exporter");
    assert!(
        output.status.success(),
        "export failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)
        .expect("export review JSON");
    assert!(report["animation_error"].is_null(), "{report}");

    let data = std::fs::read(&dest).expect("exported raptor GLB");
    assert_eq!(&data[..4], b"glTF");
    let json_len = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value =
        serde_json::from_slice(&data[20..20 + json_len]).expect("glTF JSON");
    let bin_start = 20 + json_len;
    assert_eq!(&data[bin_start + 4..bin_start + 8], b"BIN\0");
    let bin = &data[bin_start + 8..];
    let animation = &doc["animations"][0];
    let channels = animation["channels"].as_array().expect("glTF channels");
    let samplers = animation["samplers"].as_array().expect("glTF samplers");
    let nodes = doc["nodes"].as_array().expect("glTF nodes");

    for (joint, period) in PERIODS {
        let joint_node = nodes
            .iter()
            .position(|node| node["extras"]["aitna_joint_id"] == joint)
            .unwrap_or_else(|| panic!("no named joint {joint}"));
        let channel = channels.iter().find(|c| {
            c["target"]["node"].as_u64() == Some(joint_node as u64)
                && c["target"]["path"] == "rotation"
        }).unwrap_or_else(|| panic!("no rotation channel for {joint}"));
        let sampler = &samplers[channel["sampler"].as_u64().unwrap() as usize];
        let times = float_accessor(
            &doc, bin, sampler["input"].as_u64().unwrap() as usize, 1
        ).into_iter().map(|v| v[0]).collect::<Vec<_>>();
        let quats = float_accessor(
            &doc, bin, sampler["output"].as_u64().unwrap() as usize, 4
        );
        assert!(times.len() > 25, "{joint}: insufficient samples");
        assert!(times.windows(2).all(|p| p[0] < p[1]), "{joint}: bad time order");
        assert!(times[0].abs() < 1e-5);
        assert!((times[times.len() - 1] - 12.0).abs() < 1e-3,
            "{joint}: expected the bounded 12 s common loop");

        let neutral = rotation_at(&times, &quats, 0.0);
        let peak = rotation_at(&times, &quats, period * 0.5);
        let repeat = rotation_at(&times, &quats, period);
        let seam = rotation_at(&times, &quats, 12.0);
        assert!(
            quaternion_similarity(neutral, peak) < 0.995,
            "{joint}: half-period pose did not move"
        );
        assert!(
            quaternion_similarity(neutral, repeat) > 0.995,
            "{joint}: did not repeat after its OWN {period}s period"
        );
        assert!(
            quaternion_similarity(neutral, seam) > 0.999,
            "{joint}: 12s common loop seam is discontinuous"
        );
    }
    std::fs::remove_file(dest).expect("remove temporary GLB");
}
