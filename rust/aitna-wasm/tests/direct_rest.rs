//! The rest pose of the direct snapshot is that of the GLB: each corner of each part of a
//! rigged asset is at one place in both. The snapshot holds a part at its place, and the
//! node of a GLB can hold the place of a copied part, so only the corners can say it.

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

fn at(m: &M, p: [f32; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| (0..3).map(|c| m[4 * c + r] * f64::from(p[c])).sum::<f64>() + m[12 + r])
}

/// The corners of a triangle list: `pos` and `index` are the offsets in `bytes`, and an
/// index has `width` bytes.
fn corners(bytes: &[u8], pos: usize, index: usize, width: usize, count: usize) -> Vec<[f32; 3]> {
    let word = |o: usize| <[u8; 4]>::try_from(&bytes[o..o + 4]).unwrap();
    (0..count)
        .map(|i| {
            let at = index + width * i;
            let v = bytes[at..at + width].iter().rev().fold(0, |v, b| v << 8 | usize::from(*b));
            [0, 1, 2].map(|k| f32::from_le_bytes(word(pos + 12 * v + 4 * k)))
        })
        .collect()
}

/// The corners of the mesh of a node, each at its place in the world.
fn glb_corners(doc: &Value, bin: &[u8], n: &Value, world: &M) -> Vec<[f64; 3]> {
    let acc = |i: &Value| &doc["accessors"][i.as_u64().unwrap() as usize];
    let off = |a: &Value| {
        let view = &doc["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        view["byteOffset"].as_u64().unwrap() as usize
    };
    let prims = &doc["meshes"][n["mesh"].as_u64().unwrap() as usize]["primitives"];
    let of = |p: &Value| {
        let idx = acc(&p["indices"]);
        let count = idx["count"].as_u64().unwrap() as usize;
        let width = if idx["componentType"] == 5123 { 2 } else { 4 };
        corners(bin, off(acc(&p["attributes"]["POSITION"])), off(idx), width, count)
    };
    prims.as_array().unwrap().iter().flat_map(of).map(|p| at(world, p)).collect()
}

type Placed = (String, Vec<[f64; 3]>);

fn worlds(doc: &Value, bin: &[u8], i: usize, parent: &M, out: &mut Vec<Placed>) {
    let n = &doc["nodes"][i];
    let world = mul(parent, &node(n));
    if let Some(id) = n["extras"]["aitna_part_id"].as_str() {
        out.push((id.into(), glb_corners(doc, bin, n, &world)));
    }
    for c in n["children"].as_array().into_iter().flatten() {
        worlds(doc, bin, c.as_u64().unwrap() as usize, &world, out);
    }
}

#[test]
fn the_rest_pose_of_a_snapshot_is_that_of_the_glb() {
    let (mut turned, mut copied) = (0, 0);
    for name in ["gripper", "octopod_strider", "pan_tilt_camera", "telescoping_mast"] {
        let path = format!("{}/../../aitna/eval/programs/{name}.aitna", env!("CARGO_MANIFEST_DIR"));
        let src = std::fs::read_to_string(path).unwrap();
        let mut s = BuildSession::new(&src, &format!("{name}.aitna"), "{}", "{}");
        let glb = s.realize_rest(None).glb();
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        let mut want = Vec::new();
        for r in doc["scenes"][0]["nodes"].as_array().unwrap() {
            worlds(&doc, &glb[28 + len..], r.as_u64().unwrap() as usize, &IDENTITY, &mut want);
        }
        let Ok(three) = s.realize_three("rest", 0, "[]", true) else {
            panic!("{name}: no snapshot")
        };
        let data = three.data();
        let manifest: Value = serde_json::from_str(&three.manifest()).unwrap();
        let parts = manifest["parts"].as_array().unwrap();
        assert_eq!(parts.len(), want.len(), "{name}");
        // each copy points to the positions of the first one
        let meshes = doc["meshes"].as_array().unwrap().iter();
        let mut own: Vec<u64> = meshes
            .map(|m| m["primitives"][0]["attributes"]["POSITION"].as_u64().unwrap())
            .collect();
        own.sort_unstable();
        own.dedup();
        copied += want.len() - own.len();
        for (id, want) in &want {
            let part = parts.iter().find(|p| p["id"] == *id).unwrap();
            let mut rest = [0.0; 16];
            for (k, g) in rest.iter_mut().enumerate() {
                let identity = if k % 5 == 0 { 1.0 } else { 0.0 };
                *g = part["rest"][k].as_f64().unwrap_or(identity);
            }
            let g = &part["geometry"];
            let mut attrs = g["attributes"].as_array().into_iter().flatten();
            let Some(pos) = attrs.find(|a| a["name"] == "position") else {
                panic!("{name} {id}: the caller knows no key, so each part has its buffers")
            };
            let n = |v: &Value| v.as_u64().unwrap() as usize;
            let got = corners(&data, n(&pos["offset"]), n(&g["index"]), 4, n(&g["indices"]));
            assert_eq!(got.len(), want.len(), "{name} {id}");
            for (p, w) in got.into_iter().zip(want) {
                // the GLB is Y-up, and the snapshot is Z-up
                let (p, w) = (at(&rest, p), [w[0], -w[2], w[1]]);
                assert!((0..3).all(|k| (p[k] - w[k]).abs() < 1e-5), "{name} {id}: {p:?} {w:?}");
            }
            turned += usize::from((0..16).any(|k| (rest[k] - f64::from(k % 5 == 0)).abs() > 1e-3));
        }
    }
    assert!(copied > 10, "the assets must have copies to test: {copied}");
    assert!(turned > 10, "the assets must have a rest pose to test: {turned}");
}
