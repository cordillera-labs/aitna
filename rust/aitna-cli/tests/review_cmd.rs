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
