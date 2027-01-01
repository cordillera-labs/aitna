//! The end faces of a sweep are square to the exact curve of its rail (AF-307).

use aitna_core::ast::StmtKind;

fn build(part: &str) -> Result<aitna_core::realize::Mesh, String> {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).unwrap();
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("no shape") };
    let ir = aitna_core::compile::compile_static("t", body, &src, None, &Default::default(), &prog)?;
    match ir.parts.first() {
        Some(p) => Ok(aitna_core::realize::realize_part(&p.geo, &[])?.unwrap()),
        None => Err(format!("{:?}", ir.skips)),
    }
}

/// How far the vertices of the end near `at` leave the plane through `at` with the normal `n`.
fn lean(m: &aitna_core::realize::Mesh, at: [f64; 3], n: [f64; 3]) -> f64 {
    let off = |p: &[f64; 3]| -> f64 { (0..3).map(|k| (p[k] - at[k]) * n[k]).sum() };
    let near = |p: &&[f64; 3]| (0..3).map(|k| (p[k] - at[k]).powi(2)).sum::<f64>().sqrt() < 0.1001 && off(p).abs() < 0.02;
    let ring: Vec<f64> = m.pos.iter().filter(near).map(|p| off(p).abs()).collect();
    assert!(ring.len() >= 4, "{ring:?}");
    ring.into_iter().fold(0.0, f64::max)
}

#[test]
fn an_end_face_is_square_to_the_curve() {
    for head in [
        "sweep(disc(0.1))",
        "sweep(quad(0.1, 0.05), up: (0, 0, 1))",
        "sweep(quad(0.1, 0.05), twist: { s -> pi * s })",
    ] {
        let m = build(&format!("{head} along arc((0, 0, 0), 1, 0, tau / 4)")).unwrap();
        for (at, n) in [([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0])] {
            assert!(lean(&m, at, n) < 1e-9, "{head}: {}", lean(&m, at, n));
        }
    }
}

/// The points of the rail never have the direction of its end, so the check reads the curve.
#[test]
fn an_up_along_the_exact_end_is_an_error() {
    let why = build("sweep(quad(0.1, 0.05), up: (1, 0, 0)) along arc((0, 0, 0), 1, 0, tau / 4)").unwrap_err();
    assert!(why.contains("E-ARG") && why.contains("at 100 % of its length"), "{why}");
}
