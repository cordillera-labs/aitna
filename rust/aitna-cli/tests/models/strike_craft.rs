//! The strike craft claims that its mechanism is right at EVERY setting, and that a fresh
//! ship has pictures for its marks alone. This test holds these claims with the real CLI.
//!
//! A `seed` changes one panel, some tiles and the place of the wear. It must move
//! no joint and no port, so the nodes and the clip of two seeds are equal.
//!
//! REVIEWED. The mechanism tier moves the wings, the intakes, the nozzles, the radiators and
//! the turret over their domains. No error and no warning may stay, at both ends and in the
//! middle of `character`, with each mast and each turret, with both folds of the wing tips,
//! and with a short and a long neck.
//!
//! A review of a program with named picks reviews each other option too, so one call here would
//! take six reviews. The test narrows each pick to the one option that it names, and the calls
//! run beside each other. Each option is in at least one of them.
//!
//! MEASURED. The pictures of a fresh ship are the decals: small ones, in a quarter of the budget. A
//! `squadron` and a `number` change these pictures and no solid. A rusted ship stays inside the
//! budget of the asset: 128 MB of graphics memory and a file of 16 MB.
//!
//! RELEASE ONLY, like the mesh gate: one review takes one to three minutes in release.
use std::path::{Path, PathBuf};
use std::process::Command;

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery/strike_craft.aitna")
}

/// The program with one option in each pick.
fn narrowed(mast: &str, turret: &str, fold: &str) -> String {
    let mut text = std::fs::read_to_string(source()).unwrap();
    for (head, option) in [
        ("param mast: Shape in <", mast),
        ("param turret: Shape in <", turret),
        ("param tip_fold: Vec3 in <", fold),
        // a squadron changes no solid (a test below), and each option costs one more review
        ("param squadron: Vec3 in <", "swifts"),
    ] {
        // the last place is the ship. A helper before it keeps its two options
        let at = text.rfind(head).unwrap_or_else(|| panic!("no `{head}`")) + head.len();
        let end = at + text[at..].find('\n').unwrap();
        assert!(text[at..end].contains(option), "`{head}` has no option {option}");
        text.replace_range(at..end, &format!("{option}> = {option}"));
    }
    // a loadout names an option that is gone now, and the compiler refuses that
    text.split_inclusive('\n').filter(|line| !line.trim_start().starts_with("loadout ")).collect()
}

fn review(label: &str, picks: [&str; 3], params: &str) {
    let path = std::env::temp_dir().join(format!("strike_{label}_{}.aitna", std::process::id()));
    std::fs::write(&path, narrowed(picks[0], picks[1], picks[2])).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", "--tier=mechanism", "--params", params])
        .arg(&path)
        .output()
        .expect("launch aitna");
    std::fs::remove_file(&path).unwrap();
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
    review("calm", ["mast_dish", "railgun", "tips_meet"], r#"{"character": 0, "neck": 2.4}"#);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_default_ship_reviews_clean() {
    review("default", ["mast_array", "twin_cannon", "tips_meet"], "{}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_sharp_ship_reviews_clean() {
    review("sharp", ["mast_sensor", "missile_box", "tips_meet"], r#"{"character": 1, "neck": 14}"#);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_calm_ship_with_its_tips_on_the_hull_reviews_clean() {
    review("calm_hull", ["mast_sensor", "twin_cannon", "on_hull"], r#"{"character": 0}"#);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_ship_with_its_tips_on_the_hull_reviews_clean() {
    review("hull", ["mast_dish", "missile_box", "on_hull"], "{}");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_sharp_ship_with_its_tips_on_the_hull_reviews_clean() {
    review("sharp_hull", ["mast_array", "railgun", "on_hull"], r#"{"character": 1}"#);
}

fn export_bytes(label: &str, params: &str) -> Vec<u8> {
    let path = std::env::temp_dir().join(format!("strike_{label}_{}.glb", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["export", "glb", "--merge", "none"])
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
fn a_fresh_ship_has_small_pictures_and_a_rusted_one_stays_in_the_budget() {
    let (_, fresh) = export("fresh", "{}");
    assert!(!fresh.is_empty(), "the marks are missing");
    assert!(fresh.iter().all(|&(w, h)| w.max(h) <= 1024), "a fresh ship: {fresh:?}");
    assert!(memory(&fresh) <= 32_000_000, "a fresh ship: {fresh:?}");
    let (size, rusted) = export("rusted", r#"{"condition": 2}"#);
    assert!(!rusted.is_empty());
    assert!(memory(&rusted) <= 128_000_000, "{} bytes of graphics memory: {rusted:?}", memory(&rusted));
    assert!(size <= 16_000_000, "{size} bytes of file");
}

/// Four bytes for each texel, and a third more for the smaller mip levels.
fn memory(pictures: &[(u32, u32)]) -> u64 {
    pictures.iter().map(|&(w, h)| w as u64 * h as u64 * 16 / 3).sum()
}

/// The name of a node, and its corners.
type Node = (String, Vec<u8>);

/// The corners of each node, and the bytes of the pictures.
fn solids(label: &str, params: &str) -> (Vec<Node>, Vec<Vec<u8>>) {
    let bytes = export_bytes(label, params);
    let (gltf, bin) = split(&bytes);
    let mut out = Vec::new();
    for node in gltf["nodes"].as_array().unwrap() {
        let Some(mesh) = node["mesh"].as_u64() else { continue };
        for primitive in gltf["meshes"][mesh as usize]["primitives"].as_array().unwrap() {
            let a = &gltf["accessors"][primitive["attributes"]["POSITION"].as_u64().unwrap() as usize];
            let view = &gltf["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
            let at = (view["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize;
            let mut corners: Vec<Vec<u8>> =
                bin[at..at + a["count"].as_u64().unwrap() as usize * 12].chunks(12).map(<[u8]>::to_vec).collect();
            corners.sort();
            corners.dedup();
            out.push((node["name"].to_string(), corners.concat()));
        }
    }
    // a face with a badge is a primitive of its own, so compare the corners of the whole node
    out.sort();
    let mut whole: Vec<Node> = Vec::new();
    for (name, corners) in out {
        match whole.last_mut() {
            Some((last, all)) if *last == name => all.extend(corners),
            _ => whole.push((name, corners)),
        }
    }
    for (_, all) in &mut whole {
        let mut corners: Vec<&[u8]> = all.chunks(12).collect();
        corners.sort();
        corners.dedup();
        *all = corners.concat();
    }
    let mut pictures: Vec<Vec<u8>> = gltf["images"]
        .as_array()
        .unwrap()
        .iter()
        .map(|image| {
            let view = &gltf["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
            let at = view["byteOffset"].as_u64().unwrap_or(0) as usize;
            bin[at..at + view["byteLength"].as_u64().unwrap() as usize].to_vec()
        })
        .collect();
    pictures.sort();
    (whole, pictures)
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn a_squadron_and_a_number_change_paint_and_no_solid() {
    let (plain, bare) = solids("bare", r#"{"squadron": "no_squadron"}"#);
    let mut seen = vec![bare.clone()];
    for squadron in ["comets", "swifts", "moths", "beacons", "rams"] {
        let (marked, pictures) = solids(squadron, &format!(r#"{{"squadron": "{squadron}"}}"#));
        assert!(plain == marked, "{squadron} changes a solid");
        assert!(pictures.len() > bare.len(), "{squadron} has no badge");
        // a figure can go with no message (AF-474), and then two badges are the same disc
        assert!(!seen.contains(&pictures), "{squadron} looks like another squadron");
        seen.push(pictures);
    }
    for number in [0, 64, 99] {
        let params = format!(r#"{{"squadron": "no_squadron", "number": {number}}}"#);
        let (marked, pictures) = solids(&format!("number{number}"), &params);
        assert!(plain == marked, "number {number} changes a solid");
        assert!(!seen.contains(&pictures), "number {number} looks like another number");
        seen.push(pictures);
    }
}

/// The clip turns the turret, lifts its gun and spins the dish. A `spin` in a picked mast has
/// its own `animate` line, and AF-448 shows how such a line can go with no message.
#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_clip_moves_each_turret_and_the_dish() {
    for turret in ["twin_cannon", "railgun", "missile_box"] {
        let bytes = export_bytes(
            &format!("search_{turret}"),
            &format!(r#"{{"mast": "mast_dish", "turret": "{turret}"}}"#),
        );
        let (gltf, _) = split(&bytes);
        let moved: Vec<&str> = gltf["animations"][0]["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                gltf["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["name"]
                    .as_str()
                    .unwrap()
            })
            .collect();
        for joint in [format!("{turret}::turn"), format!("{turret}::raise"), "mast_dish::scan".into()] {
            assert!(moved.contains(&joint.as_str()), "{turret}: `{joint}` is not in {moved:?}");
        }
    }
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
