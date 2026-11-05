//! Independent GLB-buffer checks for the production skin/morph writer.
//! These deliberately inspect the bytes, not merely the source IR.

use super::*;
use aitna_core::anim::{GltfClip, JointTrack};
use aitna_core::skinning::{
    CorrectiveTarget, Deformation, DisplacementField, JointInfluence, PoseDriver, PoseFactor,
    SkeletalBinding, WeightField,
};
use serde_json::Value;

fn fixture() -> (Vec<PartOut>, Vec<Joint>, Vec<GltfClip>) {
    let mut mesh = Mesh::new();
    mesh.pos = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 0.2, 0.0],
        [1.0, 0.2, 0.0],
    ];
    mesh.tris = vec![[0, 1, 4], [1, 2, 3], [1, 3, 4]];
    let ramp = WeightField::Ramp {
        axis: [1.0, 0.0, 0.0],
        start: 0.5,
        end: 1.5,
    };
    let deformation = Deformation {
        skin: SkeletalBinding {
            influences: vec![
                JointInfluence {
                    joint: "upper".into(),
                    field: WeightField::Complement {
                        of: Box::new(ramp.clone()),
                    },
                },
                JointInfluence {
                    joint: "elbow".into(),
                    field: ramp,
                },
            ],
        },
        correctives: vec![CorrectiveTarget {
            name: "elbow_bulge".into(),
            displacement: DisplacementField {
                vector: [0.0, 0.2, 0.0],
                mask: WeightField::Ramp {
                    axis: [1.0, 0.0, 0.0],
                    start: 0.0,
                    end: 2.0,
                },
            },
            driver: PoseDriver {
                factors: vec![PoseFactor {
                    joint: "elbow".into(),
                    start: 0.0,
                    end: std::f64::consts::FRAC_PI_2,
                }],
            },
        }],
    };
    let parts = vec![PartOut {
        name: "continuous_arm".into(),
        part_id: "continuous_arm".into(),
        owner: None,
        deformation: Some(deformation),
        source_rest: None,
        mesh: Some(mesh),
        mats: None,
        error: None,
    }];
    let joints = vec![
        Joint {
            id: "upper".into(),
            kind: JointKind::Hinge,
            pivot: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            path_pieces: None,
            parent: None,
            rest: 0.0,
        },
        Joint {
            id: "elbow".into(),
            kind: JointKind::Hinge,
            pivot: [1.0, 0.0, 0.0],
            axis: [0.0, 0.0, 1.0],
            path_pieces: None,
            parent: Some("upper".into()),
            rest: 0.0,
        },
    ];
    let a = std::f64::consts::FRAC_PI_4;
    let clip = GltfClip {
        name: "bend".into(),
        duration: 1.0,
        times: vec![0.0, 1.0],
        joint_dofs: BTreeMap::from([
            ("upper".into(), vec![0.0, 0.0]),
            ("elbow".into(), vec![0.0, std::f64::consts::FRAC_PI_2]),
        ]),
        tracks: vec![JointTrack {
            joint: "elbow".into(),
            translation: None,
            rotation: Some(vec![[1.0, 0.0, 0.0, 0.0], [a.cos(), 0.0, 0.0, a.sin()]]),
        }],
        rest_hold: Vec::new(),
        advisories: Vec::new(),
        material: Vec::new(),
        geom: Vec::new(),
    };
    (parts, joints, vec![clip])
}

fn decode(bytes: &[u8]) -> (Value, &[u8]) {
    assert_eq!(&bytes[0..4], b"glTF");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 2);
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
        bytes.len()
    );
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&bytes[16..20], b"JSON");
    let doc: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let off = 20 + json_len;
    assert_eq!(&bytes[off + 4..off + 8], b"BIN\0");
    let len = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as usize;
    (doc, &bytes[off + 8..off + 8 + len])
}

fn accessor<'a>(doc: &Value, bin: &'a [u8], index: usize) -> (&'a [u8], usize) {
    let acc = &doc["accessors"][index];
    let view = &doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap_or(0) as usize
        + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let count = acc["count"].as_u64().unwrap() as usize;
    let comps = match acc["type"].as_str().unwrap() {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        ty => panic!("unsupported accessor type {ty}"),
    };
    let size = match acc["componentType"].as_u64().unwrap() {
        5123 => 2,
        5126 => 4,
        component => panic!("unsupported component {component}"),
    };
    (&bin[start..start + count * comps * size], count)
}

fn read_f32(doc: &Value, bin: &[u8], index: usize) -> Vec<f32> {
    assert_eq!(doc["accessors"][index]["componentType"], 5126);
    accessor(doc, bin, index)
        .0
        .chunks_exact(4)
        .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
        .collect()
}

fn read_u16(doc: &Value, bin: &[u8], index: usize) -> Vec<u16> {
    assert_eq!(doc["accessors"][index]["componentType"], 5123);
    accessor(doc, bin, index)
        .0
        .chunks_exact(2)
        .map(|x| u16::from_le_bytes(x.try_into().unwrap()))
        .collect()
}

// Independent, glTF-column-major 4x4 application, not the core Mat4 evaluator.
fn apply_glb_matrix(m: &[f32], v: [f32; 3]) -> [f32; 3] {
    [
        m[0] * v[0] + m[4] * v[1] + m[8] * v[2] + m[12],
        m[1] * v[0] + m[5] * v[1] + m[9] * v[2] + m[13],
        m[2] * v[0] + m[6] * v[1] + m[10] * v[2] + m[14],
    ]
}

// Rotate using the exported glTF (x,y,z,w) quaternion.
fn rotate_quaternion(v: [f32; 3], q: [f32; 4]) -> [f32; 3] {
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let xyz = [q[0], q[1], q[2]];
    let c = cross(xyz, v);
    let t = [2.0 * c[0], 2.0 * c[1], 2.0 * c[2]];
    let d = cross(xyz, t);
    [
        v[0] + q[3] * t[0] + d[0],
        v[1] + q[3] * t[1] + d[1],
        v[2] + q[3] * t[2] + d[2],
    ]
}

#[test]
fn production_glb_emits_skin_morph_and_pose_baked_weight_animation() {
    let (parts, joints, clips) = fixture();
    let (bytes, _) = build_glb(
        &parts,
        &joints,
        &clips,
        None,
        &profile::GENERIC,
        None,
        None,
        None,
    );
    let (doc, bin) = decode(&bytes);

    assert_eq!(doc["skins"].as_array().unwrap().len(), 1);
    assert_eq!(doc["skins"][0]["joints"].as_array().unwrap().len(), 2);
    let primitive = &doc["meshes"][0]["primitives"][0];
    let attrs = &primitive["attributes"];
    for a in ["POSITION", "JOINTS_0", "WEIGHTS_0", "NORMAL"] {
        assert!(attrs[a].is_number(), "missing skinned attribute {a}");
    }
    let idx = |v: &Value| v.as_u64().unwrap() as usize;
    let positions = read_f32(&doc, bin, idx(&attrs["POSITION"]));
    let weights = read_f32(&doc, bin, idx(&attrs["WEIGHTS_0"]));
    let joint_ids = read_u16(&doc, bin, idx(&attrs["JOINTS_0"]));
    assert_eq!(positions.len(), 5 * 3);
    assert_eq!(weights.len(), 5 * 4);
    assert_eq!(joint_ids.len(), 5 * 4);
    for ws in weights.chunks_exact(4) {
        assert!((ws.iter().sum::<f32>() - 1.0).abs() < 2e-6);
    }

    // Vertex #1 lies exactly in the two-joint blend zone. This is the
    // numerical case a fully weighted tip-only assertion cannot exercise.
    // It must survive the writer as two half weights, in palette order.
    assert_eq!(&joint_ids[4..8], &[0, 1, 0, 0]);
    assert_eq!(&weights[4..8], &[0.5, 0.5, 0.0, 0.0]);

    let targets = primitive["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 1);
    assert!(targets[0]["POSITION"].is_number());
    assert!(targets[0]["NORMAL"].is_number());
    assert_eq!(doc["meshes"][0]["weights"][0], 0.0);
    assert_eq!(doc["meshes"][0]["extras"]["targetNames"][0], "elbow_bulge");

    // Source vertex #2 is fully carried by elbow. Its corrective moves
    // +0.2 in authored Y, which is -0.2 in glTF Z.
    assert_eq!(&weights[8..12], &[1.0, 0.0, 0.0, 0.0]);
    assert_eq!(joint_ids[8], 1);
    let morph = read_f32(&doc, bin, idx(&targets[0]["POSITION"]));
    assert!((morph[2 * 3 + 2] + 0.2).abs() < 1e-6);

    // At the blend vertex, the same corrective has half the displacement
    // of the tip. This checks continuous field sampling, not just endpoints.
    assert!((morph[1 * 3 + 2] + 0.1).abs() < 1e-6);

    let ibm = read_f32(&doc, bin, idx(&doc["skins"][0]["inverseBindMatrices"]));
    assert_eq!(ibm.len(), 32);
    assert!((ibm[16 + 12] + 1.0).abs() < 1e-6);
    let anim = &doc["animations"][0];
    let node = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .position(|n| n["name"] == "continuous_arm")
        .unwrap();
    assert_eq!(doc["nodes"][node]["skin"], 0);
    let morph_channel = anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"]["node"] == node && c["target"]["path"] == "weights")
        .unwrap();
    let morph_sampler = &anim["samplers"][idx(&morph_channel["sampler"])];
    let driven_weights = read_f32(&doc, bin, idx(&morph_sampler["output"]));
    assert_eq!(driven_weights, vec![0.0, 1.0]);

    let elbow_node = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .position(|n| n["name"] == "elbow")
        .unwrap();
    let rot_channel = anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"]["node"] == elbow_node && c["target"]["path"] == "rotation")
        .unwrap();
    let rot_sampler = &anim["samplers"][idx(&rot_channel["sampler"])];
    let rot = read_f32(&doc, bin, idx(&rot_sampler["output"]));
    let q: [f32; 4] = rot[4..8].try_into().unwrap();

    // Decode and apply morph-before-skin *from the GLB buffers*, independently
    // of Aitna's evaluator. At 90-degree flexion, source point (2,0,0)
    // becomes (0.8,1,0) in Aitna Z-up, or (0.8,0,-1) in glTF Y-up.
    let p = [
        positions[6] + morph[6] * driven_weights[1],
        positions[7] + morph[7] * driven_weights[1],
        positions[8] + morph[8] * driven_weights[1],
    ];
    let local = apply_glb_matrix(&ibm[16..32], p);
    let rotated = rotate_quaternion(local, q);
    let t = doc["nodes"][elbow_node]["translation"].as_array().unwrap();
    let out = [
        rotated[0] + t[0].as_f64().unwrap() as f32,
        rotated[1] + t[1].as_f64().unwrap() as f32,
        rotated[2] + t[2].as_f64().unwrap() as f32,
    ];
    for (got, expected) in out.into_iter().zip([0.8, 0.0, -1.0]) {
        assert!(
            (got - expected).abs() < 3e-5,
            "GLB skin+morph mismatch: {got} != {expected}"
        );
    }
    // Independently reconstruct the blended vertex at 90 degrees. In glTF
    // coordinates its morphed point is (1, 0, -0.1). Root contributes half
    // unchanged; elbow contributes half after inverse-bind and rotation:
    // (0.9, 0, 0). Expected final result: (0.95, 0, -0.05).
    let blend = [
        positions[3] + morph[3] * driven_weights[1],
        positions[4] + morph[4] * driven_weights[1],
        positions[5] + morph[5] * driven_weights[1],
    ];
    let elbow_local = apply_glb_matrix(&ibm[16..32], blend);
    let elbow_rotated = rotate_quaternion(elbow_local, q);
    let elbow_posed = [
        elbow_rotated[0] + t[0].as_f64().unwrap() as f32,
        elbow_rotated[1] + t[1].as_f64().unwrap() as f32,
        elbow_rotated[2] + t[2].as_f64().unwrap() as f32,
    ];
    let blended = [
        0.5 * blend[0] + 0.5 * elbow_posed[0],
        0.5 * blend[1] + 0.5 * elbow_posed[1],
        0.5 * blend[2] + 0.5 * elbow_posed[2],
    ];
    for (got, expected) in blended.into_iter().zip([0.95, 0.0, -0.05]) {
        assert!(
            (got - expected).abs() < 3e-5,
            "GLB blended skin+morph mismatch: {got} != {expected}"
        );
    }
}

#[test]
fn production_glb_without_deformation_has_no_skin_or_morph_channel() {
    let (mut parts, joints, clips) = fixture();
    parts[0].deformation = None;
    let (bytes, _) = build_glb(
        &parts,
        &joints,
        &clips,
        None,
        &profile::GENERIC,
        None,
        None,
        None,
    );
    let (doc, _) = decode(&bytes);
    assert!(doc.get("skins").is_none());
    assert!(doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].is_null());
    assert!(doc["meshes"][0]["primitives"][0].get("targets").is_none());
    assert!(!doc["animations"][0]["channels"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["target"]["path"] == "weights"));
}

#[test]
fn duplicated_surface_corners_retain_identical_skin_and_corrective_samples() {
    // Two topologically distinct vertices at the same rest-space point mimic
    // a material/UV seam. Deformation is sampled from the continuous rest
    // domain, not from incidental vertex indices or triangle ownership.
    let (mut parts, joints, clips) = fixture();
    let mesh = parts[0].mesh.as_mut().unwrap();
    mesh.pos.push(mesh.pos[1]);
    mesh.tris[1][0] = 5;
    let (bytes, _) = build_glb(
        &parts,
        &joints,
        &clips,
        None,
        &profile::GENERIC,
        None,
        None,
        None,
    );
    let (doc, bin) = decode(&bytes);
    let primitive = &doc["meshes"][0]["primitives"][0];
    let attrs = &primitive["attributes"];
    let index = |v: &Value| v.as_u64().unwrap() as usize;
    let positions = read_f32(&doc, bin, index(&attrs["POSITION"]));
    let weights = read_f32(&doc, bin, index(&attrs["WEIGHTS_0"]));
    let joints = read_u16(&doc, bin, index(&attrs["JOINTS_0"]));
    let morph = read_f32(&doc, bin, index(&primitive["targets"][0]["POSITION"]));
    // Both the base normal and the morph normal delta must be duplicated at
    // the seam, not merely POSITION, JOINTS_0, WEIGHTS_0 and morph POSITION.
    // Otherwise the two coincident corners can shade differently in motion.
    let normals = read_f32(&doc, bin, index(&attrs["NORMAL"]));
    let morph_normals = read_f32(&doc, bin, index(&primitive["targets"][0]["NORMAL"]));
    assert_eq!(normals.len(), 6 * 3);
    assert_eq!(morph_normals.len(), 6 * 3);
    assert_eq!(&normals[3..6], &normals[15..18]);
    assert_eq!(&morph_normals[3..6], &morph_normals[15..18]);
    assert!(normals.iter().all(|v| v.is_finite()));
    assert!(morph_normals.iter().all(|v| v.is_finite()));
    assert_eq!(
        positions.len(),
        6 * 3,
        "seam corner was unexpectedly welded"
    );
    assert_eq!(weights.len(), 6 * 4);
    assert_eq!(joints.len(), 6 * 4);
    assert_eq!(morph.len(), 6 * 3);
    assert_eq!(&positions[3..6], &positions[15..18]);
    assert_eq!(&weights[4..8], &weights[20..24]);
    assert_eq!(&joints[4..8], &joints[20..24]);
    assert_eq!(&morph[3..6], &morph[15..18]);
    assert_eq!(&weights[20..24], &[0.5, 0.5, 0.0, 0.0]);
    assert!((morph[17] + 0.1).abs() < 1e-6);

    // Reconstruct both seam corners at the *animated* pose, not just at rest.
    // This catches divergent skinning after export even when the static
    // attributes happen to compare equal.
    let ibm = read_f32(&doc, bin, index(&doc["skins"][0]["inverseBindMatrices"]));
    let anim = &doc["animations"][0];
    let elbow_node = doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .position(|node| node["name"] == "elbow")
        .unwrap();
    let rotation_channel = anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| {
            channel["target"]["node"] == elbow_node && channel["target"]["path"] == "rotation"
        })
        .unwrap();
    let rotation_sampler = &anim["samplers"][index(&rotation_channel["sampler"])];
    let rotations = read_f32(&doc, bin, index(&rotation_sampler["output"]));
    let q: [f32; 4] = rotations[4..8].try_into().unwrap();
    let translation = doc["nodes"][elbow_node]["translation"].as_array().unwrap();
    let t = [
        translation[0].as_f64().unwrap() as f32,
        translation[1].as_f64().unwrap() as f32,
        translation[2].as_f64().unwrap() as f32,
    ];
    let morph_channel = anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["target"]["path"] == "weights")
        .unwrap();
    let morph_sampler = &anim["samplers"][index(&morph_channel["sampler"])];
    let animated_weights = read_f32(&doc, bin, index(&morph_sampler["output"]));
    assert_eq!(animated_weights, vec![0.0, 1.0]);
    let posed = |vertex: usize| -> [f32; 3] {
        let base = vertex * 3;
        let p = [
            positions[base] + morph[base] * animated_weights[1],
            positions[base + 1] + morph[base + 1] * animated_weights[1],
            positions[base + 2] + morph[base + 2] * animated_weights[1],
        ];
        let elbow_local = apply_glb_matrix(&ibm[16..32], p);
        let elbow_rotated = rotate_quaternion(elbow_local, q);
        let elbow_posed = [
            elbow_rotated[0] + t[0],
            elbow_rotated[1] + t[1],
            elbow_rotated[2] + t[2],
        ];
        let mut out = [0.0; 3];
        for slot in 0..4 {
            let weight = weights[vertex * 4 + slot];
            let joint = joints[vertex * 4 + slot];
            let transformed = match joint {
                0 => p,
                1 => elbow_posed,
                other => panic!("unexpected joint palette index {other}"),
            };
            for axis in 0..3 {
                out[axis] += weight * transformed[axis];
            }
        }
        out
    };
    // glTF channels interpolate between keyframes: SLERP for rotation,
    // linear interpolation for the morph weight. Exercise half-time too.
    let q_half_raw = [q[0], q[1], q[2], q[3] + 1.0];
    let q_half_norm = q_half_raw.iter().map(|v| v * v).sum::<f32>().sqrt();
    let q_half = q_half_raw.map(|v| v / q_half_norm);
    let posed_half = |vertex: usize| -> [f32; 3] {
        let base = vertex * 3;
        let p = [
            positions[base] + 0.5 * morph[base],
            positions[base + 1] + 0.5 * morph[base + 1],
            positions[base + 2] + 0.5 * morph[base + 2],
        ];
        let local = apply_glb_matrix(&ibm[16..32], p);
        let rotated = rotate_quaternion(local, q_half);
        let elbow = [rotated[0] + t[0], rotated[1] + t[1], rotated[2] + t[2]];
        let mut out = [0.0; 3];
        for slot in 0..4 {
            let point = match joints[vertex * 4 + slot] {
                0 => p,
                1 => elbow,
                other => panic!("unexpected joint palette index {other}"),
            };
            for axis in 0..3 {
                out[axis] += weights[vertex * 4 + slot] * point[axis];
            }
        }
        out
    };
    // Half morph gives (1,0,-0.05); elbow-relative offset rotates 45 degrees.
    let expected_half = [
        1.0 - 0.025 * std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        -0.025 * (1.0 + std::f32::consts::FRAC_1_SQRT_2),
    ];
    for vertex in [1, 5] {
        for (actual, expected) in posed_half(vertex).into_iter().zip(expected_half) {
            assert!(
                (actual - expected).abs() < 3e-5,
                "interpolated seam vertex {vertex}: {actual} != {expected}"
            );
        }
    }

    // Quarter-time is not the quaternion midpoint: glTF uses spherical
    // interpolation, whereas normalized linear interpolation differs here.
    // Independently reconstruct a 22.5-degree pose from exported endpoints.
    let q_start: [f32; 4] = rotations[0..4].try_into().unwrap();
    let dot = q_start.iter().zip(q).map(|(a, b)| a * b).sum::<f32>();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    let omega = dot.abs().clamp(-1.0, 1.0).acos();
    assert!(omega > 0.1, "fixture must have a nontrivial rotation");
    let sin_omega = omega.sin();
    let quarter_q: [f32; 4] = std::array::from_fn(|axis| {
        ((0.75 * omega).sin() * q_start[axis] + (0.25 * omega).sin() * sign * q[axis]) / sin_omega
    });
    let quarter_expected = [
        1.0 - 0.0125 * 22.5_f32.to_radians().sin(),
        0.0,
        -0.0125 * (1.0 + 22.5_f32.to_radians().cos()),
    ];
    for vertex in [1, 5] {
        let base = vertex * 3;
        let p = [
            positions[base] + 0.25 * morph[base],
            positions[base + 1] + 0.25 * morph[base + 1],
            positions[base + 2] + 0.25 * morph[base + 2],
        ];
        let local = apply_glb_matrix(&ibm[16..32], p);
        let rotated = rotate_quaternion(local, quarter_q);
        let elbow = [rotated[0] + t[0], rotated[1] + t[1], rotated[2] + t[2]];
        let mut result = [0.0; 3];
        for slot in 0..4 {
            let point = match joints[vertex * 4 + slot] {
                0 => p,
                1 => elbow,
                other => panic!("unexpected joint palette index {other}"),
            };
            for axis in 0..3 {
                result[axis] += weights[vertex * 4 + slot] * point[axis];
            }
        }
        for (actual, expected) in result.into_iter().zip(quarter_expected) {
            assert!(
                (actual - expected).abs() < 3e-5,
                "quarter-time seam vertex {vertex}: {actual} != {expected}"
            );
        }
    }

    for vertex in [1, 5] {
        for (actual, expected) in posed(vertex).into_iter().zip([0.95, 0.0, -0.05]) {
            assert!(
                (actual - expected).abs() < 3e-5,
                "animated seam vertex {vertex}: {actual} != {expected}"
            );
        }
    }
}

#[test]
fn sculpted_rest_mesh_exports_correctives_from_original_chart_addresses() {
    // The export mesh is a completed-rest sample. Its x coordinates are
    // deliberately shifted so re-evaluating the ramp on sculpted positions
    // would give a different morph delta (0.14 instead of 0.10 at vertex 1).
    // source_rest is a sampling view, never a canonical per-vertex field.
    let (mut parts, joints, clips) = fixture();
    let original = parts[0].mesh.as_ref().unwrap().pos.clone();
    parts[0].source_rest = Some(original.clone());
    for p in &mut parts[0].mesh.as_mut().unwrap().pos {
        p[0] += 0.4;
    }
    let (bytes, _) = build_glb(
        &parts,
        &joints,
        &clips,
        None,
        &profile::GENERIC,
        None,
        None,
        None,
    );
    let (doc, bin) = decode(&bytes);
    let primitive = &doc["meshes"][0]["primitives"][0];
    let attrs = &primitive["attributes"];
    let positions = read_f32(&doc, bin, attrs["POSITION"].as_u64().unwrap() as usize);
    let morph = read_f32(
        &doc,
        bin,
        primitive["targets"][0]["POSITION"].as_u64().unwrap() as usize,
    );
    let weights = read_f32(&doc, bin, attrs["WEIGHTS_0"].as_u64().unwrap() as usize);
    let joint_slots = read_u16(&doc, bin, attrs["JOINTS_0"].as_u64().unwrap() as usize);
    assert_eq!(positions.len(), original.len() * 3);
    assert_eq!(morph.len(), positions.len());
    for (i, point) in original.iter().enumerate() {
        assert!((positions[3 * i] - (point[0] + 0.4) as f32).abs() < 1e-5);
        // The fixture corrective is +0.2 in Aitna Y, mapped to glTF -Z,
        // with a rest-domain ramp from x=0 to x=2.
        let expected = -0.2 * (point[0] / 2.0).clamp(0.0, 1.0);
        assert!(
            (f64::from(morph[3 * i + 2]) - expected).abs() < 1e-5,
            "vertex {i}: corrective sampled completed rest instead of original chart"
        );
        // The same original chart also drives the elbow skin influence.
        let expected_elbow = ((point[0] - 0.5) / 1.0).clamp(0.0, 1.0);
        // glTF packs active influences into the first available slot.
        // A fully elbow-owned vertex can therefore use slot 0, not slot 1.
        let actual_elbow: f64 = (0..4)
            .filter(|&slot| joint_slots[4 * i + slot] == 1)
            .map(|slot| f64::from(weights[4 * i + slot]))
            .sum();
        assert!(
            (actual_elbow - expected_elbow).abs() < 1e-5,
            "vertex {i}: skin and corrective chart identities diverged"
        );
    }
    assert!((morph[5] + 0.1).abs() < 1e-5);
}

#[test]
fn morph_response_depends_on_resolved_pose_not_clip_duration_or_declared_range() {
    // Two clips sample the same resolved elbow angle at different timestamps.
    // Morph weights must be a pure function of the joint DOF, not normalized
    // clip time, period, or the clip's authored angular excursion.
    let (parts, joints, mut clips) = fixture();
    let mut slow = clips[0].clone();
    slow.name = "slow_wide_range".into();
    slow.duration = 9.0;
    slow.times = vec![0.0, 9.0];
    slow.joint_dofs
        .insert("elbow".into(), vec![0.0, std::f64::consts::PI]);
    let mut same_pose = clips[0].clone();
    same_pose.name = "same_pose_later".into();
    same_pose.duration = 7.0;
    same_pose.times = vec![0.0, 7.0];
    // Same resolved pose at the second key, despite a different clip duration.
    clips[0].name = "original".into();
    clips.push(same_pose);
    clips.push(slow);
    let (bytes, _) = build_glb(
        &parts,
        &joints,
        &clips,
        None,
        &profile::GENERIC,
        None,
        None,
        None,
    );
    let (doc, bin) = decode(&bytes);
    let animations = doc["animations"].as_array().expect("animations");
    assert_eq!(animations.len(), 3);
    let mut end_weights = Vec::new();
    for animation in animations {
        let channel = animation["channels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|channel| channel["target"]["path"] == "weights")
            .expect("pose-driven morph weight channel");
        let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
        let weights = read_f32(&doc, bin, sampler["output"].as_u64().unwrap() as usize);
        assert_eq!(weights.len(), 2);
        assert!(weights[0].abs() < 1e-6, "rest must remain neutral");
        end_weights.push(weights[1]);
    }
    assert!(
        (end_weights[0] - end_weights[1]).abs() < 1e-6,
        "identical resolved pose produced different morph weights across clip durations"
    );
    assert!((end_weights[0] - 1.0).abs() < 1e-6);
    assert!(
        (end_weights[2] - 1.0).abs() < 1e-6,
        "response should clamp outside its authored interval, not normalize to clip excursion"
    );
}
