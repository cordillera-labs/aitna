//! The Stewart platform solves six legs from one pose, so its legs come nearest to
//! each other, and its rods to the ends of their tubes, at the combined limits of
//! the six sliders. The corpus gates hold the default pose; this test reviews the
//! corners of the travel.
//!
//! RELEASE ONLY, like the mesh gate: one review takes some seconds in release.
use std::path::Path;
use std::process::Command;

/// x, y, z in metres, then rx, ry, rz in degrees: the limits of the sliders.
const LIMITS: [(&str, f64, &str); 6] = [
    ("x", 0.04, ""), ("y", 0.04, ""), ("z", 0.04, ""), ("rx", 9.0, "°"), ("ry", 9.0, "°"), ("rz", 12.0, "°"),
];

/// Review the platform with each slider at `sign * limit` and the clock off.
fn review(source: &str, signs: [f64; 6]) -> serde_json::Value {
    let mut found = 0;
    let mut in_platform = false;
    let body: Vec<String> = source.lines().map(|line| {
        in_platform |= line.starts_with("stewart_platform = shape {");
        let name = line.trim_start().strip_prefix("param ").and_then(|l| l.split(':').next());
        let value = match name.filter(|_| in_platform) {
            Some("show") => "0".to_string(),
            Some(n) => match LIMITS.iter().position(|l| l.0 == n) {
                Some(i) => format!("{}{}", signs[i] * LIMITS[i].1, LIMITS[i].2),
                None => return line.to_string(),
            },
            None => return line.to_string(),
        };
        found += 1;
        format!("{} = {value}", line.split_once(" = ").expect("a param default").0)
    }).collect();
    assert_eq!(found, 7, "the six sliders and `show`");
    let tag: String = signs.iter().map(|s| if *s < 0.0 { 'n' } else if *s > 0.0 { 'p' } else { '0' }).collect();
    let path = std::env::temp_dir().join(format!("stewart_{tag}_{}.aitna", std::process::id()));
    std::fs::write(&path, body.join("\n")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", "--tier=animation"])
        .arg(&path)
        .output()
        .expect("launch aitna");
    std::fs::remove_file(&path).unwrap();
    serde_json::from_slice(&out.stdout).expect("review JSON")
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn each_corner_pose_has_no_contact() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/gallery/stewart_platform.aitna");
    let source = std::fs::read_to_string(path).unwrap();
    // Up and down with each sense of the two tilts and of the turn, and the four
    // corners of the shift.
    let poses = [
        [1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        [-1.0, -1.0, -1.0, -1.0, -1.0, -1.0],
        [1.0, -1.0, 1.0, -1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0, 1.0, -1.0, 1.0],
        [1.0, 1.0, -1.0, -1.0, 1.0, 1.0],
        [-1.0, -1.0, 1.0, 1.0, -1.0, -1.0],
        [0.0, 0.0, -1.0, 0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    ];
    std::thread::scope(|s| {
        for pose in poses {
            let source = &source;
            s.spawn(move || {
                let review = review(source, pose);
                let of = |key: &str| review[key].as_array().unwrap_or_else(|| panic!("{key}")).clone();
                let contact: Vec<_> = of("advisories").into_iter()
                    .filter(|a| !a["code"].as_str().unwrap_or("").starts_with("I-"))
                    .collect();
                assert!(contact.is_empty(), "{pose:?}: {contact:?}");
                // this tier names the joints that it does not sweep
                assert!(of("not_run").iter().all(|n| n["reason"] == "tier"), "{pose:?}: {:?}", review["not_run"]);
                assert_eq!(review["part_errors"], serde_json::json!({}), "{pose:?}");
            });
        }
    });
}
