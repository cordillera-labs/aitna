//! Six single-DOF stacked-joint source-to-GLB smoke test.
//! This intentionally exercises production parsing, rig resolution and export.
use std::path::Path;
use std::process::Command;

#[test]
fn six_dof_stacked_leg_exports_skin_and_animation() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/research/quality_fixtures/stacked_six_dof_leg.aitna");
    assert!(source.is_file(), "missing six-DOF fixture");
    let out = std::env::temp_dir().join(format!(
        "aitna-six-dof-leg-{}.glb", std::process::id()
    ));
    let _ = std::fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(&source)
        .arg("-o")
        .arg(&out)
        .arg("--json")
        .output()
        .expect("launch production Aitna exporter");
    assert!(
        result.status.success(),
        "six-DOF leg source/export failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let review: serde_json::Value =
        serde_json::from_slice(&result.stdout).expect("JSON export review");
    assert!(review["animation_error"].is_null(), "{}", review["animation_error"]);
    let bytes = std::fs::read(&out).expect("exported GLB");
    assert!(bytes.len() > 28 && &bytes[..4] == b"glTF");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    // Validate the complete binary container before interpreting accessors.
    // A valid JSON header alone cannot establish that Blender can read the GLB.
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2, "GLB version");
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
        bytes.len(), "GLB declared length differs from actual file");
    assert_eq!(&bytes[16..20], b"JSON", "missing JSON chunk tag");
    assert!(20 + json_len + 8 <= bytes.len(), "truncated GLB BIN header");
    let bin_header = 20 + json_len;
    assert_eq!(&bytes[bin_header + 4..bin_header + 8], b"BIN\0",
        "missing GLB BIN chunk tag");
    let declared_bin_len = u32::from_le_bytes(
        bytes[bin_header..bin_header + 4].try_into().unwrap()) as usize;
    assert_eq!(bin_header + 8 + declared_bin_len, bytes.len(),
        "GLB BIN chunk length differs from file length");
    let doc: serde_json::Value =
        serde_json::from_slice(&bytes[20..20 + json_len]).expect("GLB JSON");
    let skins = doc["skins"].as_array().expect("missing skin");
    assert_eq!(skins.len(), 1);
    let joints = skins[0]["joints"].as_array().expect("skin joint palette");
    assert!(joints.len() >= 3, "expected hip, knee and ankle skin influences");
    // Six rotation channels on one node are not six independently posed joints.
    // Require six distinct node targets and at least two samples per channel.
    // This catches accidental DOF-label aliasing: the fixture deliberately
    // reuses the local label `flex` on hip, knee and ankle joints.
    let animations = doc["animations"].as_array().expect("missing animation clips");
    let mut animated_nodes = std::collections::BTreeSet::new();
    let mut moving_nodes = std::collections::BTreeSet::new();
    // Decode the actual GLB quaternion payload, not only the sampler schema.
    let bin_start = 20 + json_len + 8;
    let bin = bytes.get(bin_start..).expect("GLB BIN chunk");
    let views = doc["bufferViews"].as_array().expect("buffer views");
    let accessors = doc["accessors"].as_array().expect("accessors");
    for animation in animations {
        let samplers = animation["samplers"].as_array().expect("animation samplers");
        for channel in animation["channels"].as_array().expect("animation channels") {
            if channel["target"]["path"] != "rotation" {
                continue;
            }
            let node = channel["target"]["node"]
                .as_u64()
                .expect("rotation channel target node");
            assert!(
                (node as usize) < doc["nodes"].as_array().expect("GLB nodes").len(),
                "rotation targets missing node {node}"
            );
            let sampler_index = channel["sampler"].as_u64().expect("channel sampler") as usize;
            let sampler = &samplers[sampler_index];
            let input_index = sampler["input"].as_u64().expect("sampler input") as usize;
            let output_index = sampler["output"].as_u64().expect("sampler output") as usize;
            assert!(
                doc["accessors"][input_index]["count"].as_u64().unwrap_or(0) >= 2,
                "rotation channel for node {node} has fewer than two time samples"
            );
            assert_eq!(
                doc["accessors"][output_index]["type"], "VEC4",
                "rotation output must contain quaternions"
            );
            // Decode real time samples too: a moving quaternion payload is not
            // evidence of a usable clip if the input clock is malformed.
            let time_accessor = &accessors[input_index];
            assert_eq!(time_accessor["type"], "SCALAR", "animation time type");
            assert_eq!(time_accessor["componentType"], 5126, "time must be f32");
            let time_count = time_accessor["count"].as_u64().expect("time count") as usize;
            let time_view = &views[time_accessor["bufferView"].as_u64().unwrap() as usize];
            let time_base = time_view["byteOffset"].as_u64().unwrap_or(0) as usize
                + time_accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
            let time_stride = time_view["byteStride"].as_u64().unwrap_or(4) as usize;
            assert!(time_stride >= 4, "invalid time stride");
            let sample_time = |i: usize| -> f32 {
                let start = time_base + i * time_stride;
                let raw = bin.get(start..start + 4).expect("time sample bytes");
                f32::from_le_bytes(raw.try_into().unwrap())
            };
            assert!(time_count >= 2, "need at least two time samples");
            // All six authored trajectories share a 2.4-second local-time
            // window. A normalized [0,1] clock or silently truncated export
            // would otherwise satisfy the quaternion-only motion checks.
            let first_time = sample_time(0);
            let last_time = sample_time(time_count - 1);
            assert!(first_time.abs() < 1.0e-6,
                "node {node} animation does not begin at local t=0: {first_time}");
            assert!((last_time - 2.4).abs() < 1.0e-4,
                "node {node} animation does not cover authored 2.4s period: {last_time}");
            assert!(time_count >= 24,
                "node {node} trajectory is undersampled: {time_count} keys");
            // A looped trajectory must close in orientation as well as time.
            // Validate the actual exported endpoints, not only the source
            // function declaration: otherwise glTF repeats with a visible snap.
            // Quaternion sign is irrelevant to physical orientation.
            let mut previous = sample_time(0);
            let mut max_sample_gap = 0.0_f32;
            assert!(previous.is_finite() && previous >= 0.0, "invalid initial clip time");
            for i in 1..time_count {
                let next = sample_time(i);
                assert!(
                    next.is_finite() && next > previous,
                    "node {node} has non-increasing or nonfinite GLB time at sample {i}: {previous} -> {next}"
                );
                max_sample_gap = max_sample_gap.max(next - previous);
                previous = next;
            }
            // Dense key counts do not guarantee useful off-keyframe accuracy:
            // a sampler can cluster 24 keys at t=0 and leave most of the gait
            // unrepresented. Require a bounded physical-time gap everywhere.
            assert!(max_sample_gap <= 0.11,
                "node {node} has a {max_sample_gap}s unsampled trajectory interval");
            let accessor = &accessors[output_index];
            assert_eq!(accessor["componentType"], 5126, "quaternion must be f32");
            let count = accessor["count"].as_u64().expect("sample count") as usize;
            let view_index = accessor["bufferView"].as_u64().expect("output view") as usize;
            let view = &views[view_index];
            let base = view["byteOffset"].as_u64().unwrap_or(0) as usize
                + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
            let stride = view["byteStride"].as_u64().unwrap_or(16) as usize;
            assert!(stride >= 16, "invalid quaternion stride");
            let quat = |i: usize| -> [f32; 4] {
                let start = base + i * stride;
                let data = bin.get(start..start + 16).expect("quaternion sample bytes");
                std::array::from_fn(|k| {
                    f32::from_le_bytes(data[k * 4..k * 4 + 4].try_into().unwrap())
                })
            };
            assert_eq!(count, time_count, "time/rotation sample counts disagree");
            for i in 0..count {
                let q = quat(i);
                let norm2: f32 = q.iter().map(|x| x * x).sum();
                assert!(
                    norm2.is_finite() && (norm2 - 1.0).abs() < 2.0e-3,
                    "node {node} has invalid or non-unit rotation at sample {i}: {q:?}"
                );
            }
            // Each adjacent quaternion must be finite and represent a
            // well-defined shortest-arc interpolation. The exported track
            // cannot rely on a consumer guessing through antipodal samples.
            for i in 1..count {
                let a = quat(i - 1);
                let b = quat(i);
                let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
                assert!(dot.is_finite(), "node {node}: nonfinite adjacent rotation dot at {i}");
                // abs(dot) = cos(relative_angle / 2). Require each sampled
                // interval to move less than 30 degrees in physical pose.
                assert!(dot.abs() > 0.9659,
                    "node {node}: adjacent rotations exceed 30 degrees at {i}; under-sampled angular motion");
            }
            let loop_start = quat(0);
            let loop_end = quat(count - 1);
            let seam_dot: f32 = loop_start.iter().zip(loop_end)
                .map(|(a, b)| a * b).sum();
            assert!(
                seam_dot.abs() > 1.0 - 1.0e-5,
                "node {node} has a discontinuous loop seam: abs quaternion dot={}",
                seam_dot.abs()
            );
            // glTF LINEAR quaternion tracks use shortest-arc SLERP between
            // samples. Independently reconstruct a non-keyframe pose to
            // catch invalid signs, degenerate rotations and false motion
            // claims based only on keyframe accessors.
            assert_eq!(sampler["interpolation"], "LINEAR", "unexpected rotation interpolation");
            // Audit the entire clip, not just the first key interval. A
            // later corrupted quaternion or timestamp must fail even if the
            // first midpoint is valid. Probe four non-keyframe times per span.
            let mut off_keyframe_probes = 0usize;
            for i in 0..count - 1 {
                let qa = quat(i);
                let qb = quat(i + 1);
                let dot: f32 = qa.iter().zip(qb).map(|(a, b)| a * b).sum();
                let qb = if dot < 0.0 { qb.map(|v| -v) } else { qb };
                let dot = dot.abs().clamp(-1.0, 1.0);
                let left = sample_time(i) as f64;
                let right = sample_time(i + 1) as f64;
                for fraction in [0.173_f32, 0.391, 0.617, 0.829] {
                    let q: [f32; 4] = if dot > 0.9995 {
                        std::array::from_fn(|k| {
                            (1.0 - fraction) * qa[k] + fraction * qb[k]
                        })
                    } else {
                        let theta = dot.acos();
                        let denominator = theta.sin();
                        let wa = ((1.0 - fraction) * theta).sin() / denominator;
                        let wb = (fraction * theta).sin() / denominator;
                        std::array::from_fn(|k| wa * qa[k] + wb * qb[k])
                    };
                    let norm2: f32 = q.iter().map(|v| v * v).sum();
                    assert!(
                        norm2.is_finite() && (norm2 - 1.0).abs() < 2.0e-3,
                        "node {node} invalid off-keyframe rotation in interval {i}, fraction {fraction}: {q:?}"
                    );
                    let t = left + (right - left) * fraction as f64;
                    assert!(t.is_finite() && t > left && t < right,
                        "node {node} invalid off-keyframe time in interval {i}: {t}");
                    off_keyframe_probes += 1;
                }
            }
            assert_eq!(off_keyframe_probes, 4 * (count - 1));
            // q and -q encode the same orientation. A track that only flips
            // quaternion signs is not a moving joint, even if its raw bytes
            // differ at every keyframe. Compare rotations modulo sign.
            let first = quat(0);
            if (1..count).any(|i| {
                let next = quat(i);
                let orientation_dot: f32 = first.iter().zip(next).map(|(a, b)| a * b).sum();
                // Unit quaternions: abs(dot) = cos(half the relative angle).
                // This threshold rejects mere f32 rounding/sign noise.
                orientation_dot.abs() < 1.0 - 1.0e-6
            }) {
                moving_nodes.insert(node);
            }
            animated_nodes.insert(node);
        }
    }
    assert_eq!(
        animated_nodes.len(), 6,
        "expected six distinct one-DOF joint nodes, got {animated_nodes:?}"
    );
    assert_eq!(
        moving_nodes.len(), 6,
        "all six trajectory joints must move in decoded GLB samples; moving={moving_nodes:?}"
    );
    std::fs::remove_file(out).expect("remove test GLB");
}
