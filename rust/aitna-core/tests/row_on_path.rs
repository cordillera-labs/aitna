//! `linear(…) along path` (op-sem §3.8, "A row on a path"): where each copy is and how it
//! stands. The Python wire has the same numbers (`test_ir_wire_postfreeze`, `footprint_trail`).

use serde_json::Value;

/// The 12 numbers of each copy of `part a = <expr>`, or the error of the build.
fn copies(expr: &str) -> Result<Vec<Vec<f64>>, String> {
    let src = format!("t = shape {{\n  part a = {expr} of {{ cube(0.1) }}\n}}\n");
    let prog = aitna_core::parse(&src).map_err(|e| format!("{e:?}"))?;
    let Some(aitna_core::ast::StmtKind::Shape { name, body }) = prog.last().map(|s| s.kind.clone())
    else {
        panic!("one shape")
    };
    let none = std::collections::BTreeMap::new();
    let ir = aitna_core::compile::compile_static_in(&name, &body, &src, None, &none, &prog, None)?;
    let Some(part) = ir.parts.first() else {
        return Err(format!("{:?}", ir.skips));
    };
    let geo: Value = serde_json::to_value(&part.geo).unwrap();
    let items = geo["items"].as_array().expect("a group of copies");
    Ok(items
        .iter()
        .map(|c| c["mat"]["m"].as_array().unwrap()[..12].iter().map(|x| x.as_f64().unwrap()).collect())
        .collect())
}

fn near(a: &[f64], b: &[f64], eps: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= eps)
}

#[test]
fn a_row_on_a_path_is_the_row_on_its_ribbon() {
    // on the ribbon Y is along the path, and on the path X is: a quarter turn about Z
    let path = "segment((0, 0, 0), (2, 1, 1))";
    let a = copies(&format!("linear(count: 5) along {path}")).unwrap();
    let ribbon = format!("(sweep(segment((-0.05, 0, 0), (0.05, 0, 0))) along {path})");
    let b = copies(&format!("grid(rows: 5, cols: 1) on {ribbon}")).unwrap();
    assert_eq!(a.len(), 5);
    for (x, y) in a.iter().zip(&b) {
        let turned: Vec<f64> = y.chunks(4).flat_map(|r| [r[1], -r[0], r[2], r[3]]).collect();
        assert!(near(x, &turned, 1e-12), "{x:?}\n{y:?}");
    }
}

#[test]
fn a_copy_on_a_circle_has_the_exact_direction() {
    let a = copies("linear(count: 8) along circle(2)").unwrap();
    for (j, m) in a.iter().enumerate() {
        // 8 copies on a closed path: none is there twice
        let (s, c) = (j as f64 * std::f64::consts::TAU / 8.0).sin_cos();
        // X along the path, Y to the left (to the centre), Z up
        let want = [-s, -c, 0.0, 2.0 * c, c, -s, 0.0, 2.0 * s, 0.0, 0.0, 1.0, 0.0];
        assert!(near(m, &want, 1e-9), "{j}: {m:?}");
    }
}

#[test]
fn offset_up_and_roll() {
    let path = "segment((0, 0, 0), (3, 0, 4))";
    let a = copies(&format!("linear(count: 3, offset: 1, up: (0, 0, 2)) along {path}")).unwrap();
    // 1 m of the path between two copies, about its middle, and each copy upright
    for (m, x) in a.iter().zip([0.9, 1.5, 2.1]) {
        let want = [1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, x * 4.0 / 3.0];
        assert!(near(m, &want, 1e-12), "{m:?}");
    }
    let r = copies("linear(count: 2, roll: 90°) along segment((0, 0, 0), (1, 0, 0))").unwrap();
    // a quarter turn about +X takes +Y of the copy to +Z
    assert!(near(&r[0], &[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 1e-12), "{:?}", r[0]);
}

#[test]
fn a_row_that_cannot_be_says_why() {
    let line = "segment((0, 0, 0), (0, 0, 1))";
    for (expr, want) in [
        (format!("linear(count: 9, offset: 0.5) along {line}"), "the row is 4 long and its path is 1 long"),
        (format!("linear(count: 3, up: (0, 0, 1)) along {line}"), "the path runs along `up:`"),
    ] {
        let e = copies(&expr).unwrap_err();
        assert!(e.contains(want), "{expr}: {e}");
    }
}
