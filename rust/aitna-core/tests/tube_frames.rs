//! A part that a frame of a swept tube poses keeps its shape (AF-252). The two tangents of
//! the chart were chords of its samples, and leaned from the normal by up to 3.7 degrees.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::realize_value;

#[test]
fn a_box_on_a_tube_is_a_box() {
    for (u, v) in [(0.25, 0.5), (0.3, 0.4), (0.0, 0.1), (0.77, 0.93)] {
        for wall in ["disc(0.2)", "annulus(0.1, 0.2)", "quad(0.3, 0.2)"] {
            let src = format!(
                "t = shape {{\n  let h: Surface = tubular on (sweep({wall}) along circle(1))\n  \
                 part p = box((0, 0, 0), (0.1, 0.2, 0.3)) |> align(h @ ({u}, {v}))\n}}\n"
            );
            let prog = aitna_core::parse(&src).expect("the source parses");
            let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
            let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
            let m = realize_value(&ir.parts[0].geo).unwrap().expect("a solid");
            // the longest distance between two corners of a box is its diagonal
            let mut far: f64 = 0.0;
            for a in &m.pos {
                for b in &m.pos {
                    far = far.max((0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt());
                }
            }
            assert!((far - 0.14f64.sqrt()).abs() < 1e-9, "{wall} @ ({u}, {v}): {far}");
        }
    }
}

/// A part on a tube or on a ribbon is turned and never mirrored, and its Y goes along the rail.
#[test]
fn a_part_on_a_sweep_is_not_mirrored() {
    for body in ["tubular on (sweep(disc(0.1)) along r)", "sweep(polyline([(0, -0.1, 0), (0, 0.1, 0)])) along r"] {
        for (u, v) in [(0.25, 0.5), (0.6, 0.7), (0.9, 0.1)] {
            let part = |name: &str, at: &str| {
                format!("  part {name} = cube((0.01, 0.01, 0.01)) |> move({at}) |> align(h @ ({u}, {v}))\n")
            };
            let places = [("o", "(0, 0, 0)"), ("x", "(1, 0, 0)"), ("y", "(0, 1, 0)"), ("z", "(0, 0, 1)")];
            let parts: String = places.iter().map(|(name, at)| part(name, at)).collect();
            let src = format!(
                "t = shape {{\n  let r: Path = polyline([(0, 0, 0), (1, 0, 0)])\n  let h: Surface = {body}\n{parts}}}\n"
            );
            let prog = aitna_core::parse(&src).expect("the source parses");
            let StmtKind::Shape { body: stmts, .. } = &prog[0].kind else { panic!("a shape") };
            let ir = compile_static("t", stmts, &src, None, &BTreeMap::new(), &prog).unwrap();
            let middle = |i: usize| -> [f64; 3] {
                let m = realize_value(&ir.parts[i].geo).unwrap().expect("a solid");
                std::array::from_fn(|k| {
                    let all = || m.pos.iter().map(|p| p[k]);
                    (all().fold(f64::INFINITY, f64::min) + all().fold(f64::NEG_INFINITY, f64::max)) / 2.0
                })
            };
            let o = middle(0);
            let [x, y, z] = [1, 2, 3].map(|i| middle(i).iter().zip(o).map(|(a, b)| a - b).collect::<Vec<_>>());
            let hand = x[0] * (y[1] * z[2] - y[2] * z[1]) - x[1] * (y[0] * z[2] - y[2] * z[0])
                + x[2] * (y[0] * z[1] - y[1] * z[0]);
            assert!((hand - 1.0).abs() < 1e-6, "{body} @ ({u}, {v}): {hand}");
            assert!((y[0] - 1.0).abs() < 1e-6, "{body} @ ({u}, {v}): {y:?}");
        }
    }
}

/// A row of a `grid` goes round the body, and the rows follow each other along it.
#[test]
fn a_grid_on_a_tube_is_rings() {
    let way = "along segment((0, 0, 0), (0, 0, 4))";
    for host in [
        &format!("tubular on (sweep(disc(0.5)) {way})"),
        &format!("tubular on (sweep(quad(1, 1)) {way})"),
        "tubular on cyl(0.5, 4)",
        "cylindrical on cyl(0.5, 4)",
    ] {
        let src = format!(
            "t = shape {{\n  let s: Surface = {host}\n  part p = grid(rows: 3, cols: 5) on s of {{ cube(0.02) }}\n}}\n"
        );
        let prog = aitna_core::parse(&src).expect("the source parses");
        let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
        let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
        let m = realize_value(&ir.parts[0].geo).unwrap().expect("a solid");
        let each = m.pos.len() / 15;
        let middle = |c: &[[f64; 3]], k: usize| c.iter().map(|p| p[k]).sum::<f64>() / each as f64;
        let at: Vec<[f64; 3]> = m.pos.chunks(each).map(|c| [0, 1, 2].map(|k| middle(c, k))).collect();
        for (i, p) in at.iter().enumerate() {
            let first = at[i - i % 5];
            assert!((p[2] - first[2]).abs() < 1e-9, "{host}: one ring is at one height: {at:?}");
            assert!((first[2] - at[0][2] - 2.0 * (i / 5) as f64).abs() < 1e-9, "{host}: the rings go along: {at:?}");
            let apart = |q: &[f64; 3]| (p[0] - q[0]).hypot(p[1] - q[1]) > 0.1;
            assert!(at[i - i % 5..i].iter().all(apart), "{host}: the copies go round: {at:?}");
        }
    }
}
