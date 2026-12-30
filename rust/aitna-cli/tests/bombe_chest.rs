//! The chest cuts every joint from its own params, so its pieces must meet and never enter
//! each other at each bulge, each layout of the dovetails and each place of the drawers. The
//! corpus gates hold the defaults; this test reviews other settings.
//!
//! RELEASE ONLY, like the mesh gate: one review takes some seconds in release.
use std::path::Path;
use std::process::Command;

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_joints_fit_at_every_setting() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery/bombe_chest.aitna");
    let settings = [
        r#"{"open_top": 0.3, "open_middle": 0.15, "show": 0}"#,
        r#"{"bulge": 0, "tails": 2, "open_bottom": 0.3}"#,
        r#"{"bulge": 1, "tails": 5, "open_middle": 0.3}"#,
        // 0.2443 rad is 14°, and 0.0873 rad is 5°
        r#"{"bulge": 1, "flare": 0.2443, "edge": 0.006}"#,
        r#"{"bulge": 0, "flare": 0.0873, "edge": 0.001, "tails": 5}"#,
        r#"{"tails": 3, "flare": 0.2443, "clock": 1.2}"#,
    ];
    std::thread::scope(|scope| {
        for params in settings {
            let path = &path;
            scope.spawn(move || {
                let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
                    .args(["review", "--json", "--tier=animation", "--params", params])
                    .arg(path)
                    .output()
                    .expect("launch aitna");
                let review: serde_json::Value =
                    serde_json::from_slice(&out.stdout).expect("review JSON");
                let of = |key: &str| {
                    review[key]
                        .as_array()
                        .unwrap_or_else(|| panic!("{key}"))
                        .clone()
                };
                assert!(of("clashes").is_empty(), "{params}: {:?}", of("clashes"));
                // this tier names the joints that it does not sweep
                assert!(of("not_run").iter().all(|n| n["reason"] == "tier"), "{params}: {:?}", of("not_run"));
                assert_eq!(review["part_errors"], serde_json::json!({}), "{params}");
                for a in of("advisories") {
                    let code = a["code"].as_str().unwrap();
                    assert!(
                        code.starts_with("I-") || code == "W-OVERLAP",
                        "{params}: {a}"
                    );
                }
                // only the brass goes into other pieces: the line, the ears and the shield are
                // let into the front, and the handles hang in their ears
                for pair in of("overlap_pairs") {
                    let text = pair.to_string();
                    let brass = ["__line", "__ears", "__shield"];
                    assert!(brass.iter().any(|b| text.contains(b)), "{params}: {text}");
                }
            });
        }
    });
}
