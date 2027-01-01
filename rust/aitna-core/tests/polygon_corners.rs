//! `ngon` and `prism` stand on a flat edge toward -Y, in each way to use them (op-sem §3.1,
//! AF-442). Before, the plain shape had a corner at +Y, and `round`, a loft of three sections,
//! `∂` and a mark had one at +X.

use aitna_core::ast::StmtKind;
use aitna_core::ir::PartNode;
use aitna_core::pathmath::polygon_corners;
use aitna_core::realize::realize_part;

/// The points of the parts of a shape with the statements `body`.
fn points(body: &str) -> Vec<[f64; 3]> {
    let src = format!("t = shape {{\n{body}\n}}\n");
    let prog = aitna_core::parse(&src).unwrap_or_else(|e| panic!("{body}: {e:?}"));
    let nodes = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { body, .. } => Some(body.clone()),
            _ => None,
        })
        .unwrap();
    let ir = aitna_core::compile::compile_static_in(
        "t",
        &nodes,
        &src,
        None,
        &Default::default(),
        &prog,
        None,
    )
    .unwrap_or_else(|e| panic!("{body}: {e:?}"));
    let one = |p: &PartNode| {
        realize_part(&p.geo, &p.curves).unwrap_or_else(|e| panic!("{body}: {e}"))
    };
    ir.parts.iter().filter_map(|p| Some(one(p)?.pos)).flatten().collect()
}

#[test]
fn the_law_gives_an_edge_along_x_at_the_bottom() {
    for n in [3, 4, 5, 6, 7, 8, 12, 48] {
        let c = polygon_corners(n, 0.7);
        assert_eq!(c.len(), n);
        assert_eq!(c[0][1], c[1][1], "{n}: one y");
        assert_eq!(c[0][0], -c[1][0], "{n}: the edge is centred");
        assert!(c[0][0] < 0.0 && c.iter().all(|p| p[1] >= c[0][1]), "{n}");
        let area: f64 = (0..n)
            .map(|i| c[i][0] * c[(i + 1) % n][1] - c[i][1] * c[(i + 1) % n][0])
            .sum();
        assert!(area > 0.0, "{n}: counter-clockwise");
        for p in &c {
            assert!((p[0].hypot(p[1]) - 0.7).abs() < 1e-15, "{n}");
        }
    }
    // a square stands as a `quad`
    let q = polygon_corners(4, 0.5f64.sqrt());
    for (p, want) in q.iter().zip([[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]]) {
        assert!((p[0] - want[0]).abs() < 1e-15 && (p[1] - want[1]).abs() < 1e-15, "{q:?}");
    }
}

#[test]
fn each_use_of_a_polygon_has_the_same_corners() {
    let uses = [
        ("plain", "  part a = ngon(N, 1)"),
        ("extrude", "  part a = ngon(N, 1) |> extrude(1)"),
        ("prism", "  part a = prism(N, 1, 1)"),
        ("two sections", "  part a = loft(ngon(N, 1), ngon(N, 1) |> move((0, 0, 1)))"),
        ("three sections",
         "  part a = loft([ngon(N, 1), ngon(N, 1) |> move((0, 0, 1)), ngon(N, 1) |> move((0, 0, 2))])"),
        ("the edge", "  part a = sweep(disc(0.000001)) along (∂ (ngon(N, 1)))"),
        ("a hull", "  part a = hull([ngon(N, 1), ngon(N, 1) |> move((0, 0, 1))])"),
        ("a relief",
         "  part b = cube((4, 4, 1)) |> move((0, 0, -0.5))\n  \
          surface m = ngon(N, 1) on (planar(normal: (0, 0, 1)) on b) @ center\n  emboss m depth: 0.5"),
    ];
    for n in [3usize, 4, 5, 6, 7, 8, 12] {
        let want = polygon_corners(n, 1.0);
        for (what, body) in uses {
            let mut got = points(&body.replace('N', &n.to_string()));
            if what == "a relief" {
                got.retain(|p| p[2] > 0.1);
            }
            assert!(!got.is_empty(), "{what} of {n}");
            for c in &want {
                let near = |p: &[f64; 3]| (p[0] - c[0]).hypot(p[1] - c[1]) < 1e-5;
                assert!(got.iter().any(near), "{what} of {n}: no corner at {c:?}");
            }
            let far = got.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
            assert!(far < 1.0 + 1e-5, "{what} of {n}: {far}");
        }
    }
}

#[test]
fn a_rounded_polygon_keeps_its_flat_edge() {
    for n in [3usize, 4, 5, 6, 8, 12] {
        let got = points(&format!("  part a = ngon({n}, 1) |> round(0.05) |> extrude(1)"));
        let low = got.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let side = -(std::f64::consts::PI / n as f64).cos();
        assert!((low - side).abs() < 1e-9, "{n}: {low} for {side}");
        let on: Vec<f64> = got.iter().filter(|p| p[1] < low + 1e-9).map(|p| p[0]).collect();
        let (a, b) = on.iter().fold((0.0f64, 0.0f64), |(a, b), x| (a.min(*x), b.max(*x)));
        assert!((a + b).abs() < 1e-9 && b > 0.1, "{n}: the edge is {a}..{b}");
    }
}

#[test]
fn a_part_on_a_flat_side_touches_it() {
    let far = |n: usize, d: &str, k: usize| {
        let got = points(&format!(
            "  part p = prism({n}, 1, 1)\n  part c = cube(0.2) |> move((0, 0, 0.1))\n  \
             attach c to:(planar(normal: {d}) on p) at: (0.5, 0.5)"
        ));
        got.iter().map(|p| p[k].abs()).fold(0.0, f64::max)
    };
    let flat = |n: f64| (std::f64::consts::PI / n).cos();
    assert!((far(6, "(0, -1, 0)", 1) - (flat(6.0) + 0.2)).abs() < 1e-9);
    assert!((far(3, "(0, -1, 0)", 1) - 1.0).abs() < 1e-9, "the corner of a triangle is farther");
    assert!((far(8, "(1, 0, 0)", 0) - (flat(8.0) + 0.2)).abs() < 1e-9);
    // a corner points along X here
    assert!((far(6, "(1, 0, 0)", 0) - 1.2).abs() < 1e-9);
}
