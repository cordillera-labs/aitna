//! A cut moves the outline of a whole curved wall, and not of each of its facets (AF-310,
//! AF-312). `test_geo.py::test_wall_cuts` holds the same tables.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::{realize_value, Mesh};
use aitna_core::review::{review, Options, Tier};

/// The mesh of the part, and the codes of its `W-CUT-…` messages.
fn build(part: &str) -> (Mesh, Vec<String>) {
    let src = format!("t = shape {{\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let said = review(&ir, body, Tier::Standard, &[], None, Options::default());
    let codes = said.advisories.into_iter().map(|a| a.code).filter(|c| c.starts_with("W-CUT")).collect();
    (realize_value(&ir.parts[0].geo).unwrap().expect("a solid"), codes)
}

fn is_closed(m: &Mesh) -> bool {
    let mut n: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for t in &m.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *n.entry((a, b)).or_default() += 1;
            *n.entry((b, a)).or_default() -= 1;
        }
    }
    n.values().all(|c| *c == 0)
}

/// Each corner between a curved wall and another body, with a cut of 0.012: a `bevel`, a `round`.
#[test]
fn a_cut_beside_a_curved_wall_has_its_whole_width() {
    let mut bad = Vec::new();
    for (solid, volumes) in [
        ("((cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) ∖ cyl(0.05, 1))", [0.00572, 0.0058168]),
        ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.2)) |> move((0.15, 0, 0))))", [0.00813051, 0.00820655]),
        ("((cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) ∪ (cube((0.05, 0.3, 0.08)) |> move((0, 0.15, 0))))", [0.00808977, 0.00818499]),
        ("(cyl(0.1, 0.2) ∪ cube((0.5, 0.05, 0.12)))", [0.00792063, 0.00800054]),
        ("(cone(0.12, 0.4) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, -0.1))))", [0.00717917, 0.00722955]),
        ("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.08)) |> roty(0.3) |> move((0.15, 0, 0))))", [0.00694216, 0.00701282]),
        ("(cyl(0.1, 0.4) ∪ (cyl(0.06, 0.3) |> roty(pi / 2) |> move((0.15, 0, 0))))", [0.01475559, 0.01479781]),
        ("(cyl(0.1, 0.2) ∖ (cube((0.1, 0.05, 0.08)) |> move((0.1, 0, 0))))", [0.00598792, 0.00603152]),
        ("(cyl(0.1, 0.2) ∖ (cube((0.1, 0.05, 0.3)) |> move((0.1, 0, 0))))", [0.00567862, 0.00573038]),
        ("(sphere(0.1) ∪ (cube((0.3, 0.05, 0.05)) |> move((0.15, 0, 0))))", [0.00457723, 0.00460342]),
    ] {
        for (op, want) in ["bevel", "round"].iter().zip(volumes) {
            let (m, said) = build(&format!("{solid} |> {op}(0.012)"));
            let got = m.signed_volume();
            if !is_closed(&m) || !said.is_empty() || (got - want).abs() > 5e-4 * want {
                bad.push(format!("{solid} {op}: closed {}, {said:?}, volume {got}, want {want}", is_closed(&m)));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A cut of some edges can end at an edge that stays sharp (AF-482). `low` has the four upright
/// edges of a bar or of a slot, and `high` is the same solid with the bar or the slot over the whole
/// height. So each section of `low` is one of `high` or one of the plain hub, and that gives the
/// volume.
#[test]
fn a_cut_that_ends_at_a_sharp_edge_has_its_whole_width() {
    let volume = |part: &str| {
        let (m, said) = build(part);
        assert!(is_closed(&m) && said.is_empty(), "{part}: {said:?}");
        m.signed_volume()
    };
    let hub = volume("cyl(0.1, 0.2)");
    let bar = |h: f64| format!("(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, {h})) |> move((0.15, 0, 0))))");
    let slot = |h: f64| format!("(cyl(0.1, 0.2) ∖ (cube((0.1, 0.05, {h})) |> move((0.1, 0, 0))))");
    for (low, high, part) in [(bar(0.12), bar(0.2), 0.6), (slot(0.08), slot(0.3), 0.4)] {
        for op in ["bevel", "round"] {
            for w in [0.003, 0.012, 0.02] {
                let cut = |s: &str| volume(&format!("{s} |> {op}(edges({s}, direction: (0, 0, 1)), radius: {w})"));
                let (got, want) = (cut(&low), (1.0 - part) * hub + part * cut(&high));
                assert!((got - want).abs() < 1e-6 * want, "{low} {op}({w}): {got}, want {want}");
            }
        }
    }
    // two walls that stop at different places on one sharp edge, and two cuts in one face
    for (solid, cut, want, narrow) in [
        ("(cyl(0.1087, 0.3225) ∖ (cone(0.1254, 0.2149) |> move((0.0223, -0.006, 0.0451))))", "0.0037", 0.00872465, false),
        ("(cube((0.333, 0.0972, 0.1418)) ∪ (cyl(0.0747, 0.1237) |> move((-0.078, -0.0578, -0.0014))))", "0.0105", 0.00582732, true),
    ] {
        let (m, said) = build(&format!("{solid} |> bevel(edges({solid}, normal: (0, 0, 1)), radius: {cut})"));
        let got = m.signed_volume();
        assert!(is_closed(&m) && (got - want).abs() < 1e-5 * want, "{solid}: {got}, want {want}");
        assert_eq!(said, vec!["W-CUT-NARROW"; narrow as usize], "{solid}");
    }
}

/// A cut of a selection has its width along the whole round wall, past the first facet
/// (`cut_past_facets_probe.aitna`). The volume comes from the outline by hand: a polygon of 48 sides
/// with the radius 0.1, clipped at x = 0.06, has a height of 0.2 and 0.005375910 of volume. Each of
/// its two corners loses the polygon between the point 0.015 along the flat face and the point 0.015
/// along the round wall, which is past one corner of the 48.
#[test]
fn a_cut_of_a_selection_goes_past_the_first_facet() {
    let solid = "(cyl(0.1, 0.2) ∖ box((0.06, -0.2, -0.2), (0.2, 0.2, 0.2)))";
    let (m, said) = build(&format!("{solid} |> bevel(edges({solid}, direction: (0, 0, 1)), radius: 0.015)"));
    let got = m.signed_volume();
    assert!(is_closed(&m) && said.is_empty() && (got - 0.005336977).abs() < 2e-9, "{got} {said:?}");
}

/// Two posts of one height: the two cuts between them end at the flat base, in a notch of its
/// outline. No part of the base lies double.
#[test]
fn a_cut_that_ends_in_a_notch_leaves_the_base_flat() {
    let posts = "(cyl(0.1, 0.2) ∪ (cyl(0.1, 0.2) |> move((0.12, 0, 0))))";
    for op in ["bevel", "round"] {
        let (m, said) = build(&format!("{posts} |> {op}(edges({posts}, direction: (0, 0, 1)), radius: 0.02)"));
        assert!(is_closed(&m) && said.is_empty(), "{op}: {said:?}");
        let (mut down, mut up) = (0.0, 0.0);
        for t in &m.tris {
            let p = t.map(|v| m.pos[v as usize]);
            if p.iter().all(|p| (p[2] + 0.1).abs() < 1e-6) {
                let turn = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
                *if turn > 0.0 { &mut up } else { &mut down } += turn.abs() / 2.0;
            }
        }
        assert!(down > 0.05 && up < 1e-9, "{op}: the base has {down} and {up} the other way round");
    }
}

/// A lever: a round hub with a lower bar. The section at z = 0 has the wall of the hub up to
/// `w` from the seam, and the side of the bar from `w` past it. No triangle in the wall of the
/// hub looks inward.
#[test]
fn a_lever_has_the_width_on_both_sides_of_its_seam() {
    let (r, half, high) = (0.1, 0.025, 0.06);
    let seam = f64::asin(half / r);
    let step = std::f64::consts::PI / 24.0;
    for (op, w) in [("bevel", 0.003), ("bevel", 0.009), ("bevel", 0.019), ("round", 0.003), ("round", 0.009), ("round", 0.019)] {
        let (m, said) = build(&format!(
            "(cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> {op}({w})"
        ));
        assert!(is_closed(&m) && said.is_empty(), "{op}({w}): {said:?}");
        // the distance from the wall of the hub, a prism of 48 sides
        let off = |x: f64, y: f64| {
            let k = (y.atan2(x) / step).floor();
            let mid = (k + 0.5) * step;
            x * mid.cos() + y * mid.sin() - r * (step / 2.0).cos()
        };
        let (mut hub, mut bar) = (f64::INFINITY, f64::INFINITY);
        for t in &m.tris {
            let p = t.map(|v| m.pos[v as usize]);
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                if (a[2] <= 0.0) == (b[2] <= 0.0) {
                    continue;
                }
                let s = a[2] / (a[2] - b[2]);
                let (x, y) = (a[0] + s * (b[0] - a[0]), a[1] + s * (b[1] - a[1]));
                if off(x, y).abs() < 1e-6 && y > half + 1e-6 {
                    hub = hub.min(r * (y.atan2(x) - seam));
                }
                if (y - half).abs() < 1e-7 {
                    bar = bar.min(x - r * seam.cos());
                }
            }
            let n = [0, 1].map(|i| {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                (p[1][j] - p[0][j]) * (p[2][k] - p[0][k]) - (p[1][k] - p[0][k]) * (p[2][j] - p[0][j])
            });
            let c = [0, 1].map(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.0);
            let on_hub = p.iter().all(|q| off(q[0], q[1]).abs() < 1e-6 && q[2].abs() < high + 0.04);
            assert!(!on_hub || n[0] * c[0] + n[1] * c[1] >= -1e-12, "{op}({w}): a fold at {c:?}");
        }
        // a facet is flat, so its arc and its seam are up to a sagitta away
        let near = |got: f64| (got - w).abs() < 0.01 * w + 0.0022 * r;
        assert!(near(hub) && near(bar), "{op}({w}): {hub} on the hub, {bar} on the bar");
    }
}
