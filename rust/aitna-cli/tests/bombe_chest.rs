//! The chest cuts every joint from its own params, so its pieces must meet and never enter
//! each other at each bulge, each layout of the dovetails and each place of the drawers. The
//! corpus gates hold the defaults; this test reviews other settings.
//!
//! RELEASE ONLY, like the mesh gate: one review takes some seconds in release.
use std::path::Path;
use std::process::Command;

/// The source with other defaults in the last shape, which is the chest.
fn with(source: &str, params: &[(&str, &str)]) -> String {
    let start = source.find("\nbombe_chest = shape {").expect("the chest");
    let (head, chest) = source.split_at(start);
    let mut lines: Vec<String> = chest.lines().map(str::to_string).collect();
    for (name, value) in params {
        let line = lines
            .iter_mut()
            .find(|l| l.starts_with(&format!("  param {name}:")))
            .unwrap_or_else(|| panic!("param {name}"));
        *line = format!("{} = {value}", line.split_once(" = ").expect("a default").0);
    }
    format!("{head}{}\n", lines.join("\n"))
}

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_joints_fit_at_every_setting() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery/bombe_chest.aitna");
    let source = std::fs::read_to_string(path).unwrap();
    let settings: [&[(&str, &str)]; 6] = [
        &[("open_top", "0.3"), ("open_middle", "0.15"), ("show", "0")],
        &[("bulge", "0"), ("tails", "2"), ("open_bottom", "0.3")],
        &[("bulge", "1"), ("tails", "5"), ("open_middle", "0.3")],
        &[("bulge", "1"), ("flare", "deg(14)"), ("edge", "0.006")],
        &[
            ("bulge", "0"),
            ("flare", "deg(5)"),
            ("edge", "0.001"),
            ("tails", "5"),
        ],
        &[("tails", "3"), ("flare", "deg(14)"), ("clock", "1.2")],
    ];
    std::thread::scope(|scope| {
        for (i, params) in settings.into_iter().enumerate() {
            let source = &source;
            scope.spawn(move || {
                let file =
                    std::env::temp_dir().join(format!("chest_{i}_{}.aitna", std::process::id()));
                std::fs::write(&file, with(source, params)).unwrap();
                let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
                    .args(["review", "--json", "--tier=animation"])
                    .arg(&file)
                    .output()
                    .expect("launch aitna");
                std::fs::remove_file(&file).unwrap();
                let review: serde_json::Value =
                    serde_json::from_slice(&out.stdout).expect("review JSON");
                let of = |key: &str| {
                    review[key]
                        .as_array()
                        .unwrap_or_else(|| panic!("{key}"))
                        .clone()
                };
                assert!(of("clashes").is_empty(), "{params:?}: {:?}", of("clashes"));
                assert!(of("not_run").is_empty(), "{params:?}: {:?}", of("not_run"));
                assert_eq!(review["part_errors"], serde_json::json!({}), "{params:?}");
                for a in of("advisories") {
                    let code = a["code"].as_str().unwrap();
                    assert!(
                        code.starts_with("I-") || code == "W-OVERLAP",
                        "{params:?}: {a}"
                    );
                }
                // only the brass goes into other pieces: the line, the ears and the shield are
                // let into the front, and the handles hang in their ears
                for pair in of("overlap_pairs") {
                    let text = pair.to_string();
                    let brass = ["__line", "__ears", "__shield"]
                        .iter()
                        .any(|b| text.contains(b));
                    assert!(brass, "{params:?}: {text}");
                }
            });
        }
    });
}
