//! A caller holds the kind, the domain and the `where` of a shape's params (AF-31).
//! `test_eval.py::test_param_domain` reads the same table.
use aitna_core::ast::{Stmt, StmtKind};
use aitna_core::compile::{joint_rests, param_refusal, params_from_json, Params};
use aitna_core::exactnum::Num;
use aitna_core::modules::Resolver;

fn last_shape(prog: &[Stmt]) -> (&str, &[Stmt]) {
    match prog.last().map(|s| &s.kind) {
        Some(StmtKind::Shape { name, body }) => (name, body),
        _ => panic!("a shape"),
    }
}

/// The error of the build of the last shape of `src`, with no line.
fn build_error(src: &str) -> Option<String> {
    let prog = aitna_core::parse(src).expect("the source parses");
    let (name, body) = last_shape(&prog);
    let built = aitna_core::compile::compile_static_with_params(
        name, body, src, None, &Params::new(), &prog, None, &Resolver::default(),
    );
    built.err().map(|e| e.split(" (line ").next().unwrap_or_default().to_string())
}

fn table() -> serde_json::Value {
    serde_json::from_str(include_str!("param_domain_cases.json")).expect("the table is JSON")
}

#[test]
fn the_checker_and_the_build_refuse_an_argument_outside_its_domain() {
    let table = table();
    for case in table["cases"].as_array().expect("cases") {
        let args = case[0].as_str().expect("arguments");
        let leg = table["leg"].as_str().expect("leg");
        let src = format!("{leg}let five = 5\nt = shape {{\n  part a = leg({args})\n}}\n");
        let prog = aitna_core::parse(&src).expect("the source parses");
        let said: Vec<String> = aitna_core::sem::check(&prog)
            .into_iter()
            .filter(|d| d.code == "E-CONSTR")
            .map(|d| d.msg)
            .collect();
        assert_eq!(said.first().map(String::as_str), case[1].as_str(), "checker: leg({args})");
        let want = case[2].as_str().map(|w| format!("E-CONSTR: {w}"));
        assert_eq!(build_error(&src), want, "build: leg({args})");
    }
}

/// An entry point asks the same for the values that its caller gives. A JSON number is an
/// f64, so `0.3` is not the exact `3/10` of the source, and it is no value outside.
#[test]
fn an_entry_point_refuses_the_values_of_its_caller() {
    let table = table();
    let prog = aitna_core::parse(table["leg"].as_str().expect("leg")).expect("the source parses");
    let (name, body) = last_shape(&prog);
    let ask = |json: &str| {
        let values = params_from_json(json).expect("params");
        param_refusal(name, body, &values, &prog, None, &Resolver::default())
    };
    for fine in [r#"{"tall": 0.3}"#, r#"{"tall": 0.1}"#, r#"{"turn": 6.283185307179586}"#, r#"{"any": 900}"#] {
        assert_eq!(ask(fine), None, "{fine}");
    }
    assert!(ask(r#"{"n": 5}"#).is_some_and(|w| w.contains("its choices are 3, 4, 6")));
    assert_eq!(ask(r#"{"wide": 0.7}"#).as_deref(), Some("a `where` of shape `leg` is false at tall = 0.2, wide = 0.7"));
}

/// A clip samples its driver, and each copy of a `map` has its own argument. The refusal
/// must not depend on whether one compile serves all the samples.
#[test]
fn each_copy_and_each_sample_of_a_clip_is_asked() {
    let src = |domain: &str| {
        format!(
            "leg = shape {{\n  param phase: angle{domain} = 0\n  part a = cube(0.1)\n  \
             joint j = hinge a to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> q = phase\n}}\n\
             t = shape {{\n  param drive: angle in 0..tau = 0\n  \
             part legs = map(count: 3) of {{ k: index -> leg(phase: drive + k) |> move((k, 0, 0)) }}\n}}\n"
        )
    };
    let rests = |src: &str| {
        let prog = aitna_core::parse(src).expect("the source parses");
        let (name, body) = last_shape(&prog);
        let at: Vec<Num> = [0.0, 3.0, 6.0].into_iter().map(Num::from).collect();
        joint_rests(name, body, src, None, &Params::new(), &prog, None, &Resolver::default(), "drive", &at)
    };
    assert_eq!(build_error(&src(" in 0..tau")), None, "at rest each copy is inside");
    let why = rests(&src(" in 0..tau")).expect_err("6 + 1 is past one turn");
    assert!(why.starts_with("E-CONSTR: param `phase` of shape `leg` is 7, but its domain is 0..6.28319."), "{why}");
    let all = rests(&src("")).expect("a param with no `in` takes any value");
    assert_eq!(all[2]["legs::2__j"], 8.0);
}
