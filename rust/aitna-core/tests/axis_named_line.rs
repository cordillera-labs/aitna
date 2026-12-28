//! A NAMED line and an inline one are the same line. `let ln = segment(a, b)`
//! … `axis(ln)` checked clean and compiled to the default axis (+Z through the
//! origin), with no diagnostic; the reference read the segment.
//!
//! The corpus could not show it: every `axis(…)` in it holds a literal
//! `segment(…)`. So the second test states the LAW over the corpus: to give an
//! inner expression a name does not change a joint or an anchor. The Python
//! twin is `test_ir.py::test_axis_of_a_named_line`.

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::ir::AssetIR;

/// Each shape of `src`, compiled. `Err` keeps a shape this entry point cannot
/// compile alone (an unresolved import).
fn compile(src: &str) -> Vec<(String, Result<AssetIR, String>)> {
    let prog = aitna_core::parse(src).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
    prog.iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((
                name.clone(),
                compile_static(name, body, src, None, &BTreeMap::new(), &prog),
            )),
            _ => None,
        })
        .collect()
}

/// The numbers a joint and an anchor carry. A source ref moves with the text,
/// so it is not part of the law.
fn lines_of(ir: &AssetIR) -> Vec<String> {
    let j = ir.joints.iter().map(|j| {
        format!("joint {} {:?} {:?} {:?} {:?}", j.id, j.pivot, j.axis, j.rest, j.x)
    });
    let a = ir.anchors.iter().map(|a| format!("anchor {} {:?} {:?} {:?}", a.id, a.origin, a.axis, a.x));
    j.chain(a).chain(ir.skips.iter().map(|s| format!("skip {s}"))).collect()
}

fn probe(body: &str) -> AssetIR {
    let src = format!("x = shape {{\n  param a: angle in 0..1 = 0.5\n  part p = cube(1)\n{body}\n}}\n");
    compile(&src).remove(0).1.unwrap()
}

const LN: &str = "  let ln: Path = segment((-0.1, 0, 0.5), (0.1, 0, 0.5))\n";

#[test]
fn a_named_segment_gives_its_own_line() {
    let inline = probe("  joint j = hinge p to:(axis(segment((-0.1, 0, 0.5), (0.1, 0, 0.5)))) -> q = a");
    assert_eq!(inline.joints[0].pivot, [0.0, 0.0, 0.5]);
    assert_eq!(inline.joints[0].axis, [0.2, 0.0, 0.0]);
    for body in [
        "  joint j = hinge p to:(axis(ln)) -> q = a",
        "  let l2: Path = ln\n  joint j = hinge p to:(axis(l2)) -> q = a",
        "  let h = axis(ln)\n  joint j = hinge p to:h -> q = a",
    ] {
        let ir = probe(&format!("{LN}{body}"));
        assert_eq!(lines_of(&ir), lines_of(&inline), "{body}");
    }
    let ir = probe(&format!("{LN}  anchor h = axis(ln)\n  joint j = hinge p to:h -> q = a"));
    assert_eq!(ir.joints[0].pivot, [0.0, 0.0, 0.5]);
    assert_eq!(ir.joints[0].axis, [0.2, 0.0, 0.0]);
    // a transformed segment is still one straight line
    let ir = probe("  let ln: Path = segment((-0.1, 0, 0.5), (0.1, 0, 0.5)) |> move((0, 1, 0))\n  joint j = hinge p to:(axis(ln)) -> q = a");
    assert_eq!(ir.joints[0].pivot, [0.0, 1.0, 0.5]);
}

#[test]
fn a_value_with_no_line_is_loud() {
    for arg in ["p", "2", "arc((0, 0, 0.5), 0.3, 0, 1)"] {
        let ir = probe(&format!("  joint j = hinge p to:(axis({arg})) -> q = a"));
        assert!(ir.skips.iter().any(|s| s.contains("needs a straight line")), "{arg}: {:?}", ir.skips);
    }
}

/// Move each `segment(…)` inside an `axis(…)` to a `let` before its statement.
fn name_the_lines(src: &str) -> (String, usize) {
    let mut s = src.to_string();
    let mut n = 0;
    while let Some(at) = s.find("axis(segment(") {
        let seg = at + "axis(".len();
        let mut depth = 0;
        let len = s[seg..]
            .char_indices()
            .find_map(|(i, c)| {
                depth += i32::from(c == '(') - i32::from(c == ')');
                (c == ')' && depth == 0).then_some(i + 1)
            })
            .unwrap();
        let text = s[seg..seg + len].to_string();
        // the statement that holds it: the nearest `anchor` / `joint` line above
        let mut line = s[..at].rfind('\n').map_or(0, |i| i + 1);
        while !["anchor ", "joint ", "let "].iter().any(|k| s[line..].trim_start().starts_with(k)) {
            line = s[..line - 1].rfind('\n').map_or(0, |i| i + 1);
        }
        s.replace_range(seg..seg + len, &format!("named_line_{n}"));
        s.insert_str(line, &format!("  let named_line_{n}: Path = {text}\n"));
        n += 1;
    }
    (s, n)
}

#[test]
fn a_name_changes_no_joint_in_the_corpus() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
    let (mut named, mut compared) = (0, 0);
    for f in std::fs::read_dir(dir).unwrap() {
        let path = f.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap_or_default();
        // a comment that quotes the spelling is not a use
        let code: String =
            src.lines().map(|l| l.split('#').next().unwrap()).collect::<Vec<_>>().join("\n");
        if !path.extension().is_some_and(|e| e == "aitna") || !code.contains("axis(segment(") {
            continue;
        }
        let (renamed, n) = name_the_lines(&code);
        named += n;
        for ((shape, a), (_, b)) in compile(&code).into_iter().zip(compile(&renamed)) {
            let at = format!("{} {shape}", path.display());
            match (a, b) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(lines_of(&a), lines_of(&b), "{at}");
                    compared += 1;
                }
                (a, b) => assert_eq!(a.is_ok(), b.is_ok(), "{at}"),
            }
        }
    }
    assert!(named > 100 && compared > 50, "the sweep went empty: {named} lines, {compared} shapes");
}

#[test]
fn the_checker_refuses_a_value_with_no_line() {
    let refused = |pre: &str, arg: &str| {
        let src = format!(
            "x = shape {{\n  param a: angle in 0..1 = 0.5\n  part p = cube(1)\n{pre}  joint j = hinge p to:(axis({arg})) -> q = a\n}}\n"
        );
        let prog = aitna_core::parse(&src).unwrap();
        aitna_core::sem::check(&prog)
            .iter()
            .any(|d| d.code == "E-SORT" && d.msg.contains("needs a straight line"))
    };
    let curve = "  let rim: Path = arc((0, 0, 0.5), 0.3, 0, 1)\n";
    assert!(refused("", "p"));
    assert!(refused("", "2"));
    assert!(refused(curve, "rim"));
    assert!(!refused(LN, "ln"));
    assert!(!refused("", "(0, 1, 0)"));
}
