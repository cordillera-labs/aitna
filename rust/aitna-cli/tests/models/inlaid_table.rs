//! The pieces of the inlay come from one motif at four sizes, so they must fit at each width of
//! the border and at each size of the top. The corpus gates hold the defaults; this test
//! reviews other settings, each one through the whole lift.
//!
//! RELEASE ONLY, like the mesh gate: one review takes some seconds in release.
use std::path::Path;
use std::process::Command;

#[test]
#[cfg_attr(debug_assertions, ignore = "slow in debug: run with --release")]
fn the_inlay_fits_at_every_setting() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../aitna/gallery/inlaid_table.aitna");
    let settings = [
        // the largest number of cells
        r#"{"band": 0.028, "size_r": 0.36, "pairs": 2, "slant": 0.785}"#,
        // the opposite aprons are nearest, and the leg inlay is at the front edge
        r#"{"band": 0.05, "size_r": 0.26, "curve": 1, "tall": 0.42, "inlay": "padauk"}"#,
        // the joint `raise` holds the inlay in the air, so its pieces touch nothing
        r#"{"curve": 0, "tall": 0.7, "lift": 0.02}"#,
    ];
    std::thread::scope(|scope| {
        for params in settings {
            let path = &path;
            scope.spawn(move || {
                let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
                    .args(["review", "--json", "--tier=mechanism", "--params", params])
                    .arg(path)
                    .output()
                    .expect("launch aitna");
                let review: serde_json::Value =
                    serde_json::from_slice(&out.stdout).expect("review JSON");
                let empty = serde_json::json!([]);
                for key in ["clashes", "not_run", "overlap_pairs"] {
                    assert_eq!(review[key], empty, "{params}: {key}");
                }
                assert_eq!(review["part_errors"], serde_json::json!({}), "{params}");
                for a in review["advisories"].as_array().unwrap() {
                    let lifted = params.contains("lift")
                        && a["code"] == "W-FLOAT"
                        && a["parts"][0].as_str().unwrap().starts_with("pieces__");
                    assert!(
                        lifted || a["code"].as_str().unwrap().starts_with("I-"),
                        "{params}: {a}"
                    );
                }
            });
        }
    });
}
