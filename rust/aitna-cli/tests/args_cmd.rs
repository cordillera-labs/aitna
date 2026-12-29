//! No subcommand skips an argument that it does not know (AF-258).

use std::path::Path;
use std::process::{Command, Output};

const COMMANDS: &[&str] = &[
    "parse", "check", "module-info", "compile", "ir", "realize", "materials", "textures", "anim",
    "review", "export glb", "dump", "version", "help",
];

fn aitna(line: &str, more: &[&str]) -> Output {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut c = Command::new(env!("CARGO_BIN_EXE_aitna"));
    c.current_dir(root).args(line.split(' ')).args(more).output().expect("aitna runs")
}

const MODEL: &str = "aitna/eval/programs/gear_spinner_beacon.aitna";

#[test]
fn each_subcommand_refuses_an_unknown_option() {
    // the usage text and this list name the same subcommands
    let usage = String::from_utf8(aitna("help", &[]).stderr).unwrap();
    for line in usage.lines().filter_map(|l| l.trim_start().strip_prefix("aitna ")) {
        assert!(line.starts_with("--version") || COMMANDS.iter().any(|c| line.starts_with(c)), "{line}");
    }
    for command in COMMANDS {
        for option in ["--no-such-option", "--no-such-option=1", "-z"] {
            let out = aitna(command, &[MODEL, option]);
            let err = String::from_utf8(out.stderr).unwrap();
            assert_eq!(out.status.code(), Some(2), "{command} {option}: {err}");
            assert!(err.contains("unknown option") && out.stdout.is_empty(), "{command} {option}: {err}");
        }
        assert_eq!(aitna(command, &["--help"]).status.code(), Some(0), "{command} --help");
    }
}

#[test]
fn review_takes_params_as_export_does() {
    let review = |params: &str| {
        let out = aitna("review --json --params", &[params, MODEL]);
        serde_json::from_slice::<serde_json::Value>(&out.stdout).expect(params)
    };
    let plain: serde_json::Value =
        serde_json::from_slice(&aitna("review --json", &[MODEL]).stdout).unwrap();
    assert_eq!(review("{}"), plain);
    assert!(review("{\"tooth_count\": 20}").get("error").is_none());
    let why = "--params: the shape has no param `tooth_cuont`; did you mean `tooth_count`?";
    assert_eq!(review("{\"tooth_cuont\": 20}")["error"], why);
    let glb = std::env::temp_dir().join(format!("aitna_args_{}.glb", std::process::id()));
    let out = aitna("export glb", &[MODEL, "-o", glb.to_str().unwrap(), "--params", "{\"tooth_cuont\": 20}"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stderr).unwrap().contains(why) && !glb.exists());
    assert_eq!(aitna("review --json --params", &["{oops", MODEL]).status.code(), Some(2));
}

/// The value of a param reaches the geometry that the review reads.
#[test]
fn review_params_change_the_answer() {
    let dir = std::env::temp_dir().join(format!("aitna_review_params_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("gap.aitna");
    std::fs::write(
        &file,
        "gap = shape {\n  param lift: distance in 0..2 = 0\n  part a = cube(1) |> move((0, 0, 0.5))\n  \
         part b = cube(1) |> move((0, 0, 1.5 + lift))\n}\n",
    )
    .unwrap();
    let codes = |params: &str| {
        let out = aitna("review --json --params", &[params, file.to_str().unwrap()]);
        let env: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        env["advisories"].to_string()
    };
    assert!(!codes("{}").contains("W-FLOAT"), "{}", codes("{}"));
    assert!(codes("{\"lift\": 1}").contains("W-FLOAT"), "{}", codes("{\"lift\": 1}"));
    let _ = std::fs::remove_dir_all(&dir);
}
