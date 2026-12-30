//! The crate of the showcase must break correctly for each number of pieces and each set of
//! cracks: the pieces weigh what the crate weighs, no part is lost, and no advisory is new.
use std::process::Command;

fn review(source: &str, pieces: &str, seed: &str) -> usize {
    let mut found = 0;
    let body: Vec<String> = source
        .lines()
        .map(|line| {
            let value = match line {
                l if l.starts_with("  param pieces: ") => pieces,
                l if l.starts_with("  param pattern_no: ") => seed,
                l => return l.to_string(),
            };
            found += 1;
            format!("{} = {value}", line.split_once(" = ").expect("a param default").0)
        })
        .collect();
    assert_eq!(found, 2, "the two params of the cracks");
    let name = format!("crate_{pieces}_{seed}_{}.aitna", std::process::id());
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, body.join("\n")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json"])
        .arg(&path)
        .output()
        .expect("launch aitna");
    std::fs::remove_file(&path).unwrap();
    let review: serde_json::Value = serde_json::from_slice(&out.stdout).expect("review JSON");
    let at = format!("{pieces} cells, seed {seed}");
    for (key, empty) in [
        ("advisories", serde_json::json!([])),
        ("part_errors", serde_json::json!({})),
        ("finish_errors", serde_json::json!({})),
    ] {
        assert_eq!(review[key], empty, "{at}: {key}");
    }
    let sum = |of: Vec<&serde_json::Value>| -> f64 {
        of.iter().map(|one| one["mass"].as_f64().expect("a mass")).sum()
    };
    let parts = review["mass"]["parts"].as_object().unwrap();
    assert_eq!(parts.len(), 6, "{at}: parts");
    let broken = review["breaks"][0]["pieces"].as_array().unwrap();
    let (whole, split) = (sum(parts.values().collect()), sum(broken.iter().collect()));
    assert!((whole - split).abs() < 1e-3, "{at}: {whole} kg whole, {split} kg in pieces");
    broken.len()
}

#[test]
fn the_pieces_weigh_what_the_crate_weighs() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/gallery/breakable_crate.aitna");
    let source = std::fs::read_to_string(path).unwrap();
    std::thread::scope(|s| {
        for (pieces, seed) in [("8", "0"), ("30", "4"), ("60", "50")] {
            let source = &source;
            s.spawn(move || {
                let n = review(source, pieces, seed);
                assert!(n > 6 && n <= pieces.parse().unwrap(), "{pieces} cells gave {n} pieces");
            });
        }
    });
}
