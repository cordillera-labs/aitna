//! AF-36: a joint reads its driver through the body of a `fn` that the shape
//! declares, as it does through a `let`. The Python twin is in
//! `aitna/bpy/test_eval.py`, "driver in a fn body".

use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;

const BELT: &str = "\
cleat = shape {
  param station: ratio in 0..1 = 0
  part p = cube(0.1)
  joint j = hinge p to:(axis(segment((0, 0, 0), (1, 0, 0)))) -> q = station
}
belt = shape {
  param drive: ratio in 0..1 = 0
  param n: ratio in 0..1 = 0
  fn along_rail(n: index): ratio = mod(drive + n / 6, 1)
  fn half(n: index): ratio = along_rail(n) * 0.5
  part lead = cleat(station: along_rail(1))
  part arm = cube(0.1) |> move((1, 0, 0))
  joint own = hinge arm to:(axis(segment((1, 0, 0), (2, 0, 0)))) -> a = half(2)
}
";

#[test]
fn a_driver_in_a_fn_body_reaches_the_joint() {
    let prog = aitna_core::parse(BELT).expect("the source parses");
    let (name, body) = prog
        .iter()
        .rev()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name, body)),
            _ => None,
        })
        .expect("a shape");
    let ir = compile_static(name, body, BELT, None, &BTreeMap::new(), &prog).expect("it compiles");
    // `n` is a formal of both `fn`s, so the param of that name drives nothing.
    let want = BTreeMap::from([("drive".to_string(), vec!["lead::j".to_string(), "own".to_string()])]);
    let got: BTreeMap<_, _> = ir
        .drivers
        .iter()
        .map(|(k, v)| {
            let mut v = v.clone();
            v.sort();
            (k.clone(), v)
        })
        .collect();
    assert_eq!(got, want);
}
