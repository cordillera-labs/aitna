//! No subcommand skips an argument that it does not know (AF-258).

use std::path::Path;
use std::process::{Command, Output};

const COMMANDS: &[&str] = &[
    "parse", "check", "module-info", "compile", "ir", "realize", "materials", "textures", "anim",
    "review", "measure", "export glb", "dump", "version", "help",
];

fn aitna(line: &str, more: &[&str]) -> Output {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut c = Command::new(env!("CARGO_BIN_EXE_aitna"));
    c.current_dir(root).args(line.split(' ')).args(more).output().expect("aitna runs")
}

const MODEL: &str = "aitna/eval/programs/gear_spinner_beacon.aitna";

#[test]
fn each_subcommand_refuses_an_unknown_option() {
    for command in COMMANDS {
        for option in ["--no-such-option", "--no-such-option=1", "-z"] {
            let out = aitna(command, &[MODEL, option]);
            let err = String::from_utf8(out.stderr).unwrap();
            assert_eq!(out.status.code(), Some(2), "{command} {option}: {err}");
            assert!(err.contains("unknown option") && out.stdout.is_empty(), "{command} {option}: {err}");
        }
        let help = aitna(command, &["--help"]);
        assert_eq!(help.status.code(), Some(0), "{command} --help");
        let text = String::from_utf8(help.stdout).unwrap();
        // the page of this command, and the first page for the two that have none
        let own = !["version", "help"].contains(command);
        assert_eq!(text.contains(&format!("usage: aitna {command}")), own, "{command} --help: {text}");
    }
}

#[test]
fn help_is_on_stdout_and_a_wrong_line_names_the_page() {
    let text = |o: &Output, err: bool| String::from_utf8(if err { &o.stderr } else { &o.stdout }.clone()).unwrap();
    let top = text(&aitna("--help", &[]), false);
    assert!(top.contains("aitna <command> --help"), "{top}");
    assert_eq!(text(&aitna("help review", &[]), false), text(&aitna("review --help", &[]), false));
    assert_eq!(text(&aitna("export --help", &[]), false), text(&aitna("export glb --help", &[]), false));
    for (line, why) in [
        ("review", "aitna review: name a file, for example `aitna review model.aitna`. See `aitna review --help`"),
        ("export glb", "aitna export glb: name a file"),
        ("export", "write the format too"),
        ("mesure m.aitna", "unknown command \"mesure\"; did you mean `measure`?"),
        ("help mesure", "unknown command \"mesure\"; did you mean `measure`?"),
        ("zzzzzz", "unknown command \"zzzzzz\". See `aitna --help`"),
    ] {
        let out = aitna(line, &[]);
        assert_eq!((out.status.code(), text(&out, false).as_str()), (Some(2), ""), "{line}");
        assert!(text(&out, true).contains(why), "{line}: {}", text(&out, true));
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

/// `--params` holds the domain of each param (AF-31), and a default outside its own domain
/// is no design to review.
#[test]
fn params_hold_the_domain_that_the_shape_declares() {
    let why = "--params: E-CONSTR: param `tooth_count` of shape `gear_spinner_beacon` is 13, but its choices are";
    let error = |out: Output| -> String {
        let env: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        env["error"].as_str().unwrap_or_default().to_string()
    };
    let bad = "{\"tooth_count\": 13}";
    assert!(error(aitna("review --json --params", &[bad, MODEL])).starts_with(why));
    let dir = std::env::temp_dir().join(format!("aitna_domain_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let glb = dir.join("out.glb");
    let out = aitna("export glb", &[MODEL, "-o", glb.to_str().unwrap(), "--params", bad]);
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.code() == Some(2) && err.contains(why) && !glb.exists(), "{err}");
    let file = dir.join("off.aitna");
    std::fs::write(&file, "off = shape {\n  param n: count in <3, 4> = 5\n  part a = prism(n, 1, 1)\n}\n").unwrap();
    let said = error(aitna("review --json", &[file.to_str().unwrap()]));
    assert!(said.starts_with("E-CONSTR: param 'n': default 5 not in choice set") && said.ends_with("(line 2)"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `compile` and `realize` refuse what `check` refuses (AF-430), and take `--params` (AF-434).
#[test]
fn compile_and_realize_ask_the_checker_and_take_params() {
    let dir = std::env::temp_dir().join(format!("aitna_refused_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| {
        let file = dir.join(name);
        std::fs::write(&file, text).unwrap();
        file.to_str().unwrap().to_string()
    };
    let bad = write("bad.aitna", "bad = shape {\n  param s: Scalar = 1\n  part a = cube(s)\n}\n");
    let good = write("good.aitna", "good = shape {\n  param s: distance in 0.5..4 = 1\n  part a = cube(s)\n}\n");
    let json = |out: &Output| -> serde_json::Value { serde_json::from_slice(&out.stdout).unwrap() };
    for command in ["compile --json", "realize --json"] {
        let out = aitna(command, &[&bad]);
        assert_eq!(out.status.code(), Some(1), "{command}");
        let env = json(&out);
        assert_eq!((&env["errors"][0]["code"], &env["errors"][0]["line"]), (&"E-SORT".into(), &2.into()), "{command}");
        assert!(env.get("wire").is_none() && env.get("parts").is_none(), "{command}");
        assert_eq!(aitna(command, &[&good]).status.code(), Some(0), "{command}");
        for (params, code) in [("{\"s\": 9}", 1), ("{\"t\": 1}", 1), ("{oops", 2)] {
            assert_eq!(aitna(command, &["--params", params, &good]).status.code(), Some(code), "{command} {params}");
        }
        // the batch of the differentials
        assert_eq!(aitna(command, &[dir.to_str().unwrap()]).status.code(), Some(0), "{command}");
    }
    // `review` measures what it can, and says that the program is refused
    let out = aitna("review --json", &[&bad]);
    assert_eq!(out.status.code(), Some(1));
    let env = json(&out);
    assert_eq!((&env["errors"][0]["code"], &env["parts"]), (&"E-SORT".into(), &serde_json::json!(["a"])));
    assert!(String::from_utf8(out.stderr).unwrap().contains("E-SORT"));
    let out = aitna("review --json", &[&good]);
    assert!(out.status.code() == Some(0) && json(&out).get("errors").is_none());
    let params = ["--params", "{\"s\": 3}", &good];
    let mesh = json(&aitna("realize --json", &params));
    assert_eq!(mesh["parts"][0]["positions"][0], -1.5);
    let wire: serde_json::Value =
        serde_json::from_str(json(&aitna("compile --json", &params))["wire"].as_str().unwrap()).unwrap();
    assert_eq!(wire["param_values"]["s"].as_f64(), Some(3.0));
    std::fs::remove_dir_all(&dir).unwrap();
}
