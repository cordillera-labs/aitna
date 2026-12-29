//! An evaluation inside more than `vocab::MAX_NESTED` definitions is an error, and no
//! program ends the process with a stack overflow (AF-118). The table is the one of
//! `aitna/bpy/test_eval.py::test_nested_limit`.

use aitna_core::ast::StmtKind;
use aitna_core::vocab::{MAX_NESTED, TOO_LARGE, TOO_NESTED};

/// Compile the last shape of `src` on a thread that has `mib` of stack, with the budget
/// that the CLI gives it.
fn compile(src: String, mib: usize) -> Result<usize, String> {
    let work = move || {
        aitna_core::eval::set_stack_budget((mib << 20) / 4 * 3);
        let prog = aitna_core::parse(&src).expect("the fixture parses");
        let StmtKind::Shape { name, body } = &prog.last().unwrap().kind else { panic!("a shape") };
        let none = std::collections::BTreeMap::new();
        aitna_core::compile::compile_static_in(name, body, &src, None, &none, &prog, None)
            .map(|ir| ir.parts.len())
    };
    std::thread::Builder::new().stack_size(mib << 20).spawn(work).unwrap().join().expect("no panic")
}

fn lets(n: usize) -> String {
    let chain: String = (1..n).map(|i| format!("  let a{i} = a{} + 0.001\n", i - 1)).collect();
    format!("d = shape {{\n  let a0 = 1\n{chain}  part p = cube(a{})\n}}\n", n - 1)
}

/// `n` functions, each of which calls the one before inside `open … close`.
fn fns(n: usize, open: &str, close: &str) -> String {
    let one = |i: usize| format!("fn f{i}(x: Scalar): Scalar = {open}f{}(x){close}\n", i - 1);
    let chain: String = (1..n).map(one).collect();
    format!("fn f0(x: Scalar): Scalar = x\n{chain}d = shape {{\n  part p = cube(f{}(1))\n}}\n", n - 1)
}

/// A build with no optimization needs about five times the stack of a release.
const BIG: usize = 1024;

#[test]
fn the_limit_is_the_one_of_the_reference() {
    for (what, src, ok) in [
        ("lets", lets(MAX_NESTED), true),
        ("lets", lets(MAX_NESTED + 1), false),
        ("fns", fns(MAX_NESTED, "abs(", ") + 1"), true),
        ("fns", fns(MAX_NESTED + 1, "abs(", ") + 1"), false),
        ("fn", "fn f(n: Scalar): Scalar = f(n - 1) + 1\nd = shape {\n  part p = cube(f(9))\n}\n".into(), false),
        ("shape", "leg = shape {\n  part a = leg()\n}\nd = shape {\n  part p = leg()\n}\n".into(), false),
    ] {
        // the compile drops a part that the limit refuses, and stops for an instance
        match compile(src, BIG) {
            Ok(parts) => assert_eq!(parts, ok as usize, "{what}"),
            Err(e) => assert!(!ok && e.contains(TOO_NESTED), "{what}: {e}"),
        }
    }
}

/// Large expressions use the stack before the count is at its limit. The refusal comes
/// before the end of the stack, whatever its size.
#[test]
fn a_small_stack_is_a_refusal_and_not_an_abort() {
    let brackets = fns(MAX_NESTED, &"abs(".repeat(50), &")".repeat(50));
    let operators = fns(MAX_NESTED, "", &" + 1".repeat(400));
    for src in [lets(5000), fns(5000, "", " + 1"), brackets, operators] {
        assert!(matches!(compile(src, 8), Ok(0)), "the part is dropped");
    }
    assert!(aitna_core::eval::is_argument_refusal(TOO_LARGE));
}
