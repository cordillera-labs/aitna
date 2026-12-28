//! The planetary gearbox derives its tooth counts from two choices, so every
//! combination must run without contact. The corpus gates hold the default; this
//! test turns the four corner designs through one cycle of the clock.
//!
//! RELEASE ONLY, like the mesh gate: one review takes some seconds in release.
use std::path::Path;
use std::process::Command;

fn review(source: &str, planets: &str, teeth: &str) {
    let mut found = 0;
    let body: Vec<String> = source.lines().map(|line| {
        let value = match line {
            l if l.starts_with("  param planets: ") => planets,
            l if l.starts_with("  param teeth: count in <") => teeth,
            l => return l.to_string(),
        };
        found += 1;
        format!("{} = {value}", line.split_once(" = ").expect("a param default").0)
    }).collect();
    assert_eq!(found, 2, "the two choices of the gearbox");
    let path = std::env::temp_dir()
        .join(format!("gearbox_{planets}_{teeth}_{}.aitna", std::process::id()));
    std::fs::write(&path, body.join("\n")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", "--tier=animation"])
        .arg(&path)
        .output()
        .expect("launch aitna");
    std::fs::remove_file(&path).unwrap();
    let mut review: serde_json::Value = serde_json::from_slice(&out.stdout).expect("review JSON");
    // `I-SELF-CROSS` is a rounding error of the boolean kernel, for information only.
    // `W-SELF-CROSS`, a real crossing, stays a failure.
    review["advisories"].as_array_mut().unwrap().retain(|a| a["code"] != "I-SELF-CROSS");
    let parts = 4 + 3 * planets.parse::<usize>().unwrap();
    assert_eq!(review["parts"].as_array().unwrap().len(), parts, "{planets} x {teeth}: parts");
    for (key, empty) in [
        ("advisories", serde_json::json!([])),
        ("not_run", serde_json::json!([])),
        ("part_errors", serde_json::json!({})),
        ("finish_errors", serde_json::json!({})),
    ] {
        assert_eq!(review[key], empty, "{planets} planets of {teeth} teeth: {key}");
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn each_corner_design_turns_without_contact() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../aitna/gallery/planetary_gearbox.aitna");
    let source = std::fs::read_to_string(path).unwrap();
    std::thread::scope(|s| {
        for (planets, teeth) in [("3", "13"), ("3", "29"), ("7", "13"), ("7", "29")] {
            let source = &source;
            s.spawn(move || review(source, planets, teeth));
        }
    });
}
