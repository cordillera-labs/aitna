//! The strike craft claims that its mechanism is right at EVERY setting, and that a fresh
//! ship costs no texture. This test holds these claims with the real CLI.
//!
//! A `seed` changes the number, one panel, some tiles and the place of the wear. It must move
//! no joint and no port, so the nodes and the clip of two seeds are equal.
//!
//! REVIEWED. The mechanism tier moves the wings, the intakes, the nozzles, the radiators and
//! the turret over their domains. No error and no warning may stay, at both ends and in the
//! middle of `character`, with each mast and each turret.
//!
//! MEASURED. The export of a fresh ship holds no picture. A rusted ship stays inside the
//! budget of the asset: 128 MB of graphics memory and a file of 16 MB.
//!
//! RELEASE ONLY, like the mesh gate: one review takes 12 s to 35 s in release.
use std::path::{Path, PathBuf};
use std::process::Command;

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery/strike_craft.aitna")
}

fn review(params: &str) {
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", "--tier=mechanism", "--params", params])
        .arg(source())
        .output()
        .expect("launch aitna");
    let review: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{params}: {e}: {}", String::from_utf8_lossy(&out.stderr)));
    assert!(review["parts"].as_array().unwrap().len() > 100, "{params}: parts are missing");
    let loud: Vec<&serde_json::Value> = review["advisories"]
        .as_array()
        .expect("advisories")
        .iter()
        .filter(|a| !a["code"].as_str().unwrap().starts_with("I-"))
        .collect();
    assert!(loud.is_empty(), "{params}: {loud:#?}");
    for key in ["part_errors", "finish_errors"] {
        assert_eq!(review[key], serde_json::json!({}), "{params}: {key}");
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_calm_ship_reviews_clean() {
    review(r#"{"character": 0, "mast": 1, "turret": 1}"#);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_default_ship_reviews_clean() {
    review("{}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_sharp_ship_reviews_clean() {
    review(r#"{"character": 1, "mast": 2, "turret": 2}"#);
}

fn export_bytes(label: &str, params: &str) -> Vec<u8> {
    let path = std::env::temp_dir().join(format!("strike_{label}_{}.glb", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb"])
        .arg(source())
        .arg("-o")
        .arg(&path)
        .args(["--params", params])
        .output()
        .expect("launch aitna");
    assert!(out.status.success(), "{params}: {}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    bytes
}

/// The JSON of a GLB and its binary chunk.
fn split(bytes: &[u8]) -> (serde_json::Value, &[u8]) {
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    (gltf, &bytes[28 + json_len..])
}

/// The file size, and the size of each picture from its PNG header.
fn export(label: &str, params: &str) -> (usize, Vec<(u32, u32)>) {
    let bytes = export_bytes(label, params);
    let (gltf, bin) = split(&bytes);
    let none = Vec::new();
    let pictures = gltf["images"]
        .as_array()
        .unwrap_or(&none)
        .iter()
        .map(|image| {
            let view = &gltf["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
            let at = view["byteOffset"].as_u64().unwrap_or(0) as usize;
            let side = |o: usize| u32::from_be_bytes(bin[at + o..at + o + 4].try_into().unwrap());
            assert_eq!(&bin[at..at + 8], b"\x89PNG\r\n\x1a\n", "{params}: not a PNG");
            (side(16), side(20))
        })
        .collect();
    (bytes.len(), pictures)
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn a_fresh_ship_holds_no_picture_and_a_rusted_one_stays_in_the_budget() {
    let (_, fresh) = export("fresh", "{}");
    assert!(fresh.is_empty(), "a fresh ship has pictures: {fresh:?}");
    let (size, rusted) = export("rusted", r#"{"condition": 2}"#);
    assert!(!rusted.is_empty());
    // four bytes for each texel, and a third more for the smaller mip levels
    let memory: u64 = rusted.iter().map(|&(w, h)| w as u64 * h as u64 * 16 / 3).sum();
    assert!(memory <= 128_000_000, "{memory} bytes of graphics memory: {rusted:?}");
    assert!(size <= 16_000_000, "{size} bytes of file");
}

/// The place of each node, and the bytes of each track of the clip, by the name of the node.
fn motion(seed: u32) -> (Vec<String>, Vec<(String, Vec<u8>)>) {
    let bytes = export_bytes(&format!("seed{seed}"), &format!(r#"{{"seed": {seed}}}"#));
    let (gltf, bin) = split(&bytes);
    let nodes = gltf["nodes"].as_array().unwrap();
    let places = nodes
        .iter()
        .map(|n| format!("{} {} {} {}", n["name"], n["translation"], n["rotation"], n["scale"]))
        .collect();
    let data = |accessor: &serde_json::Value| {
        let a = &gltf["accessors"][accessor.as_u64().unwrap() as usize];
        let view = &gltf["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0);
        let width = match a["type"].as_str().unwrap() {
            "SCALAR" => 4,
            "VEC3" => 12,
            "VEC4" => 16,
            other => panic!("an accessor of {other}"),
        };
        let end = at + a["count"].as_u64().unwrap() * width;
        bin[at as usize..end as usize].to_vec()
    };
    let mut tracks = Vec::new();
    for clip in gltf["animations"].as_array().unwrap() {
        for channel in clip["channels"].as_array().unwrap() {
            let node = channel["target"]["node"].as_u64().unwrap() as usize;
            let sampler = &clip["samplers"][channel["sampler"].as_u64().unwrap() as usize];
            let label = format!("{} {}", nodes[node]["name"], channel["target"]["path"]);
            tracks.push((label.clone(), data(&sampler["input"])));
            tracks.push((label, data(&sampler["output"])));
        }
    }
    (places, tracks)
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn a_seed_moves_no_joint_and_no_port() {
    let (places, tracks) = motion(0);
    assert!(tracks.len() > 40, "the clip has {} tracks", tracks.len());
    for seed in [1, 5, 42] {
        let (other_places, other_tracks) = motion(seed);
        assert_eq!(places, other_places, "seed {seed}");
        assert!(tracks == other_tracks, "seed {seed} changes the clip");
    }
}
