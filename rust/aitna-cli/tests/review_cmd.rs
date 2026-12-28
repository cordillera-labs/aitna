//! `aitna review`: a rule that the tier asks for and the core did not complete
//! is announced TWICE — one line on stderr for a person, one row of the
//! `not_run` field for an automation. A command that is silent on both reads as
//! a clean bill.

use std::process::Command;

fn review(name: &str, src: &str, tier: &str) -> (serde_json::Value, String) {
    let dir = std::env::temp_dir().join(format!("aitna-review-cmd-{}-{name}-{tier}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.aitna");
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
        .args(["review", "--json", &format!("--tier={tier}")])
        .arg(&file)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(out.status.success());
    (
        serde_json::from_slice(&out.stdout).expect("one JSON envelope"),
        String::from_utf8(out.stderr).unwrap(),
    )
}

const GEOMETRY_CHANNEL: &str = "t = shape {
  param grow: ratio in 0..1 = 0
  part base = cube((1, 1, 0.1))
  part block = cube((0.2, 0.2, 0.2)) |> move((grow, 0, 0.15))
  animate grow loop
}
";

#[test]
fn an_unmeasured_rule_is_on_stderr_and_in_the_json() {
    let (env, err) = review("geom", GEOMETRY_CHANNEL, "animation");
    assert_eq!(env["not_run"][0]["code"], "B-DETACH");
    assert_eq!(env["not_run"][0]["reason"], "not-ported");
    assert!(err.contains("B-DETACH NOT MEASURED (not-ported)"), "{err}");
}

#[test]
fn a_complete_review_is_silent_on_both() {
    let (env, err) = review("geom", GEOMETRY_CHANNEL, "standard");
    assert_eq!(env["not_run"], serde_json::json!([]));
    assert_eq!(err, "");
}

/// The library hinge holds `bend` inside its clear range, so it is clean although
/// `bend` is driven past that range. Without the hold, the tongue swings through the
/// bracket and the bench.
#[test]
fn a_clashing_hinge_is_reported_at_both_motion_tiers() {
    let lib = concat!(env!("CARGO_MANIFEST_DIR"), "/../../aitna/assets/lib/clevis_hinge.aitna");
    let edit = |src: &str, from: &str, to: &str| {
        assert_eq!(src.matches(from).count(), 1, "{from}");
        src.replace(from, to)
    };
    let held = std::fs::read_to_string(lib).unwrap();
    let held = edit(&held, "param bend: angle in -0.2..1.5", "param bend: angle in -1.5..3.0");
    let held = edit(
        &held,
        "attach clevis(bend: 0.65 + sin(sway) * 0.8)",
        "attach clevis(bend: 0.75 + sin(sway) * 2.2)",
    );
    let free = edit(&held, "-> a = held_bend", "-> a = bend");
    let clashes = |env: &serde_json::Value| -> Vec<serde_json::Value> {
        let rows = env["advisories"].as_array().unwrap();
        rows.iter().filter(|a| a["code"] == "B-CLASH").map(|a| a["parts"].clone()).collect()
    };
    for tier in ["animation", "mechanism"] {
        let (env, err) = review("hinge", &free, tier);
        assert_eq!(
            clashes(&env),
            [
                serde_json::json!(["bench", "clevis__tongue"]),
                serde_json::json!(["clevis__bracket", "clevis__tongue"]),
            ],
            "{tier}"
        );
        assert_eq!((&env["not_run"], err.as_str()), (&serde_json::json!([]), ""));
        let (env, err) = review("hinge-held", &held, tier);
        assert_eq!(clashes(&env), [] as [serde_json::Value; 0], "{tier}");
        assert_eq!((&env["not_run"], err.as_str()), (&serde_json::json!([]), ""));
    }
}

/// One sample holds no motion, so the command refuses it.
#[test]
fn a_bad_knob_is_a_usage_error() {
    for bad in ["--clash-samples=1", "--clash-samples=x", "--clash-ceiling=-1"] {
        let out = Command::new(env!("CARGO_BIN_EXE_aitna"))
            .args(["review", "--json", bad, "t.aitna"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{bad}");
    }
}
