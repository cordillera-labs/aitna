//! AF-361: a head whose result sort depends on an operand of unknown sort gives an unknown
//! sort, so a correct boolean passes. The Python twin is in `aitna/run_tests.py`.

const KIT: &str = "fn flat(z: Scalar) = quad(1, 1) |> move((0, 0, z))
fn flat_s(z: Scalar): Surface = quad(1, 1) |> move((0, 0, z))
fn ring_p(z: Scalar): Path = circle(1) |> move((0, 0, z))
";

const CASES: &[(&str, &str, &[&str])] = &[
    ("flat", "(loft([X(0), X(1)], ruled: true)) ∖ cube(0.2)", &[]),
    ("flat", "loft([X(0), X(1)], ruled: true)", &[]),
    (
        "flat",
        "loft([X(0), quad(1, 1) |> move((0, 0, 1))]) ∖ cube(0.2)",
        &[],
    ),
    ("flat", "(X(0) |> extrude(0.2)) ∖ cube(0.2)", &[]),
    (
        "flat_s",
        "(loft([X(0), X(1)], ruled: true)) ∖ cube(0.2)",
        &[],
    ),
    (
        "ring_p",
        "(loft([X(0), X(1)], ruled: true)) ∖ cube(0.2)",
        &["E-SORT"],
    ),
    ("ring_p", "(X(0) |> extrude(0.2)) ∖ cube(0.2)", &["E-SORT"]),
];

#[test]
fn an_unknown_operand_gives_an_unknown_sort() {
    let dir = std::env::temp_dir().join(format!("aitna_unknown_sorts_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("kit.aitna"), KIT).unwrap();
    for (pre, m) in [(KIT, ""), ("import \"kit.aitna\" as kit\n", "kit.")] {
        for (f, body, want) in CASES {
            let body = body.replace('X', &format!("{m}{f}"));
            let src = format!("{pre}t = shape {{\n  part a = {body}\n}}\n");
            let prog = aitna_core::parse(&src).expect("the source parses");
            let got: Vec<&str> = aitna_core::sem::check_in(&prog, &dir)
                .into_iter()
                .map(|d| d.code)
                .filter(|c| c.starts_with("E-") || *c == "I-DOUBLE-SIDED")
                .collect();
            assert_eq!(got, *want, "{src}");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
