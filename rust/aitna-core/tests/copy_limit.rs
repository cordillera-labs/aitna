//! A computed count over `vocab::MAX_COPIES` is refused, with the count in the
//! message, before any frame exists (AF-145). The table is the one of
//! `aitna/bpy/test_eval.py::test_copy_limit`.

use aitna_core::ast::StmtKind;

fn compile(layout: &str) -> Result<usize, String> {
    let src = format!(
        "unit = shape {{ part u = cube(0.1)\n  part w = cube(0.1) |> move((1, 0, 0)) }}\n\
         t = shape {{\n  let n = 100000\n  part base = cube(1)\n  part a = {layout}\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the fixture parses");
    let body = prog
        .iter()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } if name == "t" => Some(body.clone()),
            _ => None,
        })
        .expect("the shape `t`");
    aitna_core::compile::compile_static_in(
        "t",
        &body,
        &src,
        None,
        &std::collections::BTreeMap::new(),
        &prog,
        None,
    )
    .map(|ir| ir.parts.len())
}

#[test]
fn a_computed_count_over_the_limit_is_refused() {
    let over = |head: &str, n: &str| {
        format!("E-ARG: `{head}` makes {n} copies, and the limit is 10000 for one array")
    };
    let nested = "E-ARG: `linear` makes more than 10000 copies with the arrays inside it, and \
                  the limit is 10000 for one array";
    let n = "100000";
    for (layout, msg) in [
        ("grid(rows: n, cols: n, gap: 1) of { cube(0.1) }", over("grid", "10000000000")),
        ("grid(rows: n * n, cols: n * n) of { cube(0.1) }", over("grid", "more than 10^15")),
        ("linear(count: n, offset: (1, 0, 0)) of { unit() }", over("linear", n)),
        ("ring(count: n, radius: 1) of { cube(0.1) }", over("ring", n)),
        ("map(count: n) of { cube(0.1) }", over("map", n)),
        ("chain(count: n) of { unit() }", over("chain", n)),
        (
            "grid(rows: n, cols: 1) on (planar(normal: (0, 0, 1)) on base) of { cube(0.1) }",
            over("grid", n),
        ),
        (
            "linear(count: n) on (planar(normal: (0, 0, 1)) on base) of { cube(0.1) }",
            over("linear", n),
        ),
        ("cube(1) |> panel(rows: n, cols: 1, gap: 0.000001)", over("panel", n)),
        ("cube(1) |> fracture(nx: n)", over("fracture", n)),
        (
            "linear(count: 101, offset: (0, 1, 0)) of { \
             (linear(count: 100, offset: (1, 0, 0)) of { cube(0.1) }) |> move((0, 0, 1)) }",
            nested.to_string(),
        ),
        ("linear(count: 5001, offset: (1, 0, 0)) of { unit() }", nested.to_string()),
    ] {
        assert_eq!(compile(layout), Err(format!("{msg} (line 6)")), "{layout}");
    }
    let legal = "linear(count: 100, offset: (0, 1, 0)) of { \
                 linear(count: 100, offset: (1, 0, 0)) of { cube(0.1) } }";
    assert_eq!(compile(legal), Ok(2));
}

/// A CONSTANT count is a check-time `E-ARG`. A computed one is the evaluator's.
#[test]
fn the_checker_refuses_a_constant_count_over_the_limit() {
    let codes = |layout: &str| -> Vec<String> {
        let src = format!("t = shape {{\n  part a = {layout} of {{ cube(0.1) }}\n}}\n");
        let prog = aitna_core::parse(&src).expect("the fixture parses");
        aitna_core::sem::check(&prog)
            .into_iter()
            .filter(|d| d.code.starts_with("E-"))
            .map(|d| format!("{} {}", d.code, d.msg))
            .collect()
    };
    let over = |head: &str, n: &str| {
        vec![format!("E-ARG `{head}` makes {n} copies, and the limit is 10000 for one array")]
    };
    assert_eq!(codes("grid(rows: 101, cols: 100, gap: 1)"), over("grid", "10100"));
    assert_eq!(codes("grid(100000, 100000)"), over("grid", "10000000000"));
    assert_eq!(codes("ring(count: 10001, radius: 1)"), over("ring", "10001"));
    assert_eq!(codes("linear(count: 10 * 1001, offset: (1, 0, 0))"), over("linear", "10010"));
    assert!(codes("grid(rows: 100, cols: 100, gap: 1)").is_empty());
}
