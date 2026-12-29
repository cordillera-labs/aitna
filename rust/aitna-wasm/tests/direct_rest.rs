//! The rest pose of the direct snapshot is that of the GLB: for each part of a rigged
//! asset, the matrix of the manifest is the product of the nodes above the part.

use aitna_wasm::BuildSession;
use serde_json::Value;

type M = [f64; 16]; // column by column

#[rustfmt::skip]
const IDENTITY: M = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn mul(a: &M, b: &M) -> M {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[4 * c + r] = (0..4).map(|k| a[4 * k + r] * b[4 * c + k]).sum();
        }
    }
    o
}

/// The local matrix of a glTF node with a translation and a rotation `(x, y, z, w)`.
fn node(n: &Value) -> M {
    let v = |key: &str, k: usize, d: f64| n[key][k].as_f64().unwrap_or(d);
    let [x, y, z] = [0, 1, 2].map(|k| v("rotation", k, 0.0));
    let w = v("rotation", 3, 1.0);
    #[rustfmt::skip]
    let m = [
        1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y), 0.0,
        2.0 * (x * y - w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + w * x), 0.0,
        2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y), 0.0,
        v("translation", 0, 0.0), v("translation", 1, 0.0), v("translation", 2, 0.0), 1.0,
    ];
    m
}

fn worlds(doc: &Value, i: usize, parent: &M, out: &mut Vec<(String, M)>) {
    let n = &doc["nodes"][i];
    let world = mul(parent, &node(n));
    if let Some(id) = n["extras"]["aitna_part_id"].as_str() {
        out.push((id.into(), world));
    }
    for c in n["children"].as_array().into_iter().flatten() {
        worlds(doc, c.as_u64().unwrap() as usize, &world, out);
    }
}

#[test]
fn the_rest_pose_of_a_snapshot_is_that_of_the_glb() {
    #[rustfmt::skip]
    let (yup, zup): (M, M) = (
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    );
    let mut turned = 0;
    for name in ["gripper", "octopod_strider", "pan_tilt_camera", "telescoping_mast"] {
        let path = format!("{}/../../aitna/eval/programs/{name}.aitna", env!("CARGO_MANIFEST_DIR"));
        let src = std::fs::read_to_string(path).unwrap();
        let mut s = BuildSession::new(&src, &format!("{name}.aitna"), "{}", "{}");
        let glb = s.realize_rest(None).glb();
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        let mut want = Vec::new();
        for r in doc["scenes"][0]["nodes"].as_array().unwrap() {
            worlds(&doc, r.as_u64().unwrap() as usize, &IDENTITY, &mut want);
        }
        let Ok(three) = s.realize_three("rest", 0, "[]", true) else {
            panic!("{name}: no snapshot")
        };
        let manifest: Value = serde_json::from_str(&three.manifest()).unwrap();
        let parts = manifest["parts"].as_array().unwrap();
        assert_eq!(parts.len(), want.len(), "{name}");
        for (id, m) in &want {
            // the GLB is Y-up, and the snapshot is Z-up
            let m = mul(&zup, &mul(m, &yup));
            let part = parts.iter().find(|p| p["id"] == *id).unwrap();
            let mut got = [0.0; 16];
            for (k, g) in got.iter_mut().enumerate() {
                let identity = if k % 5 == 0 { 1.0 } else { 0.0 };
                *g = part["rest"][k].as_f64().unwrap_or(identity);
            }
            for k in 0..16 {
                assert!((got[k] - m[k]).abs() < 1e-6, "{name} {id}: {got:?}, not {m:?}");
            }
            turned += usize::from((0..16).any(|k| (got[k] - f64::from(k % 5 == 0)).abs() > 1e-3));
        }
    }
    assert!(turned > 10, "the assets must have a rest pose to test: {turned}");
}
