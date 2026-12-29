//! The defaults of an instance belong to the shape, and not to its caller (AF-49).
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::ir::AssetIR;

/// The last shape of `src`, compiled.
fn compile(src: &str) -> AssetIR {
    let prog = aitna_core::parse(src).expect("the source parses");
    let Some(StmtKind::Shape { name, body }) = prog.last().map(|s| &s.kind) else { panic!("a shape") };
    let ir = compile_static(name, body, src, None, &BTreeMap::new(), &prog).expect("it compiles");
    assert!(ir.skips.is_empty(), "{:?}", ir.skips);
    ir
}

/// The radius and the height of the one `cyl` of the instance `call` in a shape with `lets`.
fn pin(call: &str, lets: &str) -> String {
    let src = format!(
        "let tall = 3\npin = shape {{\n  let r0 = 0.25\n  param r: distance in 0.1..5 = r0\n  \
         param h: distance in 0.1..50 = r * 4 + tall\n  part p = cyl(r, h)\n}}\n\
         x = shape {{\n{lets}  part a = {call}\n}}\n"
    );
    let geo = &compile(&src).parts[0].geo;
    format!("{} {}", geo["params"]["r"], geo["params"]["h"])
}

#[test]
fn a_default_reads_its_shape_and_not_the_caller() {
    let own = "0.25 4.0";
    assert_eq!(pin("pin()", ""), own);
    // names of the caller that are equal: they had the value of the caller
    assert_eq!(pin("pin()", "  let r0 = 0.5\n  let r = 2\n  let tall = 9\n"), own);
    // a default that reads another param reads the value that the call gives
    assert_eq!(pin("pin(r: 0.5)", "  let r = 2\n"), "0.5 5.0");
}

/// A joint that reads a default follows the argument that the default reads.
#[test]
fn a_default_carries_the_driver_of_the_argument_it_reads() {
    let ir = compile(
        "leg = shape {\n  param t: angle in 0..1 = 0\n  param u: angle in 0..3 = t * 2\n  \
         param k: angle in 0..1 = 0\n  part p = cube(0.1)\n  part q = cube(0.1)\n  \
         joint a = hinge p to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> aa = u\n  \
         joint b = hinge q to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> bb = k\n}\n\
         x = shape {\n  param k: angle in 0..1 = 0.1\n  part one = leg(t: k)\n  part two = leg()\n}\n",
    );
    let drivers: Vec<(&str, usize)> = ir.joints.iter().map(|j| (j.id.as_str(), j.drivers.len())).collect();
    // `two::b` has the default of its own `k`, which is not the `k` of the caller
    assert_eq!(drivers, [("one::a", 1), ("one::b", 0), ("two::a", 0), ("two::b", 0)]);
}
