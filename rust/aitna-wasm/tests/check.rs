//! Host-target tests for the wasm `check` / `check_module` envelope. They assert
//! the JSON shape `aitna/service.py`'s `/api/check` produces — `{valid, parsed,
//! diagnostics:[{code,msg,line,col,severity}]}` — so the IDE consumes a wasm
//! result identically to the Python service. (The whole-corpus wasm≡CLI
//! equivalence is exercised by the differential harness; these pin the wrapper's
//! own contract: severity tiers, `valid`, parse-reject shape, import resolution.)

use serde_json::Value;

fn check(src: &str) -> Value {
    serde_json::from_str(&aitna_wasm::check(src, "").unwrap()).unwrap()
}

fn check_styled(src: &str, styles: &str) -> Value {
    serde_json::from_str(&aitna_wasm::check(src, styles).unwrap()).unwrap()
}

fn probe(src: &str, line: u32, col: u32) -> Value {
    serde_json::from_str(&aitna_wasm::probe(src, line, col).unwrap()).unwrap()
}

#[test]
fn probe_describes_a_negative_vector_component() {
    let src = "mk = shape {\n  part p = move((1,-2.5,3)) of { cube(1) }\n}\n";
    let env = probe(src, 2, 20);
    let got = &env["probe"];
    assert_eq!(got["value"], -2.5);
    assert_eq!(got["head"], "move");
    assert_eq!(got["pos_index"], 0);
    assert_eq!(got["component"], 1);
    assert_eq!(got["vec_len"], 3);
    assert_eq!(got["stmt_kind"], "part");
    assert_eq!(got["stmt_name"], "p");
    assert_eq!(
        got["span"],
        serde_json::json!({
            "line": 2, "col": 20, "end_line": 2, "end_col": 24,
        })
    );
}

#[test]
fn probe_returns_null_for_a_parse_broken_buffer() {
    let env = probe("mk = shape {\n  part p = cube(1\n}\n", 2, 17);
    assert_eq!(env, serde_json::json!({"probe": null}));
}

fn codes(env: &Value) -> Vec<(String, String)> {
    env["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["code"].as_str().unwrap().to_string(),
                d["severity"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn clean_program_is_valid_with_no_diagnostics() {
    let env = check("mk = shape {\n  part p = cube(1)\n}\n");
    assert_eq!(env["valid"], true);
    assert_eq!(env["parsed"], true);
    assert!(env["diagnostics"].as_array().unwrap().is_empty());
}

#[test]
fn hard_error_sets_valid_false_with_located_error_diag() {
    // `cube` takes 1 arg → E-ARG (a HARD code → severity "error", valid false).
    let env = check("mk = shape {\n  part p = cube(1, 2, 3)\n}\n");
    assert_eq!(env["parsed"], true);
    assert_eq!(env["valid"], false);
    assert_eq!(codes(&env), vec![("E-ARG".into(), "error".into())]);
    let d = &env["diagnostics"][0];
    // located on the offending node — line 2 (the `part` line), same basing as
    // the CLI / service.
    assert_eq!(d["line"], 2);
    assert_eq!(d["col"], 12);
    assert!(d["msg"].as_str().unwrap().contains("cube"));
}

#[test]
fn parse_reject_is_an_envelope_not_a_throw() {
    // Unlike `parse`, a syntax error is a normal `parsed:false` envelope with one
    // located error diagnostic (mirrors `CheckResult(parsed=False, …)`).
    let env = check("mk = shape {\n  part p = cube(1\n}\n");
    assert_eq!(env["parsed"], false);
    assert_eq!(env["valid"], false);
    let d = &env["diagnostics"][0];
    assert_eq!(d["code"], "E-PARSE");
    assert_eq!(d["severity"], "error");
    assert_eq!(d["line"], 3);
}

#[test]
fn soft_lint_tier_is_valid_true_with_nonerror_severity() {
    // A repeated-parts array trips I-ARRAY (improve) — a non-error tier, so the
    // program stays `valid:true` (only error-severity diagnostics invalidate).
    let src = "mk = shape {\n  \
               part a = cyl(1,1) |> move((2,0,0))\n  \
               part b = cyl(1,1) |> move((4,0,0))\n  \
               part c = cyl(1,1) |> move((6,0,0))\n}\n";
    let env = check(src);
    assert_eq!(env["parsed"], true);
    assert_eq!(env["valid"], true, "improve-tier lints do not invalidate");
    let cs = codes(&env);
    assert!(
        cs.iter().any(|(c, s)| c == "I-ARRAY" && s == "improve"),
        "expected I-ARRAY(improve), got {cs:?}"
    );
}

#[test]
fn style_tier_stays_suppressed_matching_the_service_default() {
    // The service checks with `styles=None` (opt-in off); the bare wasm `check`
    // uses `sem::check`, so a 2-letter binding name emits NO S-NAMING here even
    // though `check_styled` would. (Faithful to what the IDE sees today.)
    let env = check("mk = shape {\n  let bb = 1.5\n  part p = cube(bb)\n}\n");
    assert_eq!(env["valid"], true);
    let cs = codes(&env);
    assert!(
        !cs.iter().any(|(c, _)| c.starts_with("S-")),
        "no style tier from bare check, got {cs:?}"
    );
}

#[test]
fn styles_opt_in_surfaces_the_style_tier() {
    // The SAME buffer, checked with `styles="all"`, now surfaces the S- tier
    // (a 2-letter binding → S-NAMING, style severity). Opt-in per rule works too:
    // `styles="naming"` yields S-NAMING but not S-BEVEL.
    let src = "mk = shape {\n  let bb = 1.5\n  part p = cube(bb)\n}\n";
    let all = check_styled(src, "all");
    assert_eq!(all["valid"], true, "style lints never invalidate");
    let cs = codes(&all);
    assert!(
        cs.iter().any(|(c, s)| c == "S-NAMING" && s == "style"),
        "styles=all surfaces S-NAMING(style), got {cs:?}"
    );
    // per-rule opt-in: naming only
    let just_naming = codes(&check_styled(src, "naming"));
    assert!(just_naming.iter().any(|(c, _)| c == "S-NAMING"));
    assert!(
        !just_naming.iter().any(|(c, _)| c == "S-BEVEL"),
        "opting in `naming` must not surface `bevel`, got {just_naming:?}"
    );
}

fn check_module(src: &str, path: &str, overlays: &str) -> Value {
    serde_json::from_str(&aitna_wasm::check_module(src, path, overlays, "").unwrap()).unwrap()
}

#[test]
fn module_check_resolves_an_in_memory_import() {
    let overlays = r#"{"lib.aitna":"bolt = shape {\n  part p = cube(1)\n}\n"}"#;
    let src = "import \"lib\"\nmk = shape {\n  part p = cube(1)\n}\n";
    let env = check_module(src, "turret.aitna", overlays);
    assert_eq!(env["parsed"], true);
    assert_eq!(env["valid"], true, "import resolves from overlay: {env}");
}

#[test]
fn module_check_reports_a_missing_import_as_e_import() {
    let env = check_module(
        "import \"nope\"\nmk = shape {\n  part p = cube(1)\n}\n",
        "turret.aitna",
        "{}",
    );
    assert_eq!(env["parsed"], true);
    assert_eq!(env["valid"], false);
    assert_eq!(env["diagnostics"][0]["code"], "E-IMPORT");
    assert_eq!(env["diagnostics"][0]["severity"], "error");
}
