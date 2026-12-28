//! An edge selector names an edge of the solid, in each pose and beside each hole (AF-214,
//! AF-217). `test_geo.py::test_edge_selectors` holds the same table.
use std::collections::BTreeMap;

use aitna_core::ast::StmtKind;
use aitna_core::compile::compile_static;
use aitna_core::realize::realize_value;

fn volume(part: &str) -> f64 {
    let src = format!(
        "t = shape {{\n  let post: Solid = box((-0.6, -0.1, -0.1), (0.3, 0.1, 0.1))\n  \
         let e = (∂ (planar(normal: (0, 0, 1)) on post)) ∩ (∂ (planar(normal: (0, -1, 0)) on post))\n  \
         let tilted = post |> rotx(0.5)\n  let holed = cube((0.68, 0.4, 0.7)) ∖ cyl(0.1, 3)\n  \
         let stepped = cube(1) ∪ (cube(0.4) |> move((0, 0, 0.5)))\n  part p = {part}\n}}\n"
    );
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    realize_value(&ir.parts[0].geo).unwrap().expect("a solid").signed_volume()
}

#[test]
fn a_selector_names_an_edge_of_the_solid() {
    let mut bad = Vec::new();
    let mut check = |part: &str, removed: f64| {
        let whole = part.split(" |> bevel").next().unwrap();
        let got = volume(whole) - volume(part);
        if (got - removed).abs() > 1e-6 {
            bad.push(format!("{part}: removes {got}, want {removed}"));
        }
    };
    // a cut of width w along a length L removes w²/2·L
    for pose in ["", " |> move((1, 2, 3))", " |> rotz(0.7)", " |> rotx(1)", " |> rotx(pi / 2)", " |> scale((-1, 1, 1))"] {
        check(&format!("post |> bevel(e, radius: 0.06){pose}"), 0.0018 * 0.9);
        check(&format!("post |> bevel(edges(post, direction: (1, 0, 0)), radius: 0.03){pose}"), 4.0 * 0.00045 * 0.9);
    }
    // the face of a tilted solid is named in its own frame, as a mount names it
    let rim = |s: &str| format!("(∂ (planar(normal: (0, 0, 1)) on {s})) ∩ (∂ (planar(normal: (0, -1, 0)) on {s}))");
    check(&format!("tilted |> bevel({}, radius: 0.06)", rim("tilted")), 0.0018 * 0.9);
    // the wall of a bore has facets that face the front too
    check(&format!("holed |> bevel({}, radius: 0.057)", rim("holed")), 0.057 * 0.057 / 2.0 * 0.68);
    // `planar` names the outermost face: the top of the step, and not the shoulder
    let (w, l) = (0.05, 0.4);
    check(&format!("stepped |> bevel(∂ (planar(normal: (0, 0, 1)) on stepped), radius: {w})"), 4.0 * w * w / 2.0 * l - 4.0 * w * w * w / 3.0);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `W-CUT-WIDE` and the width that it names (AF-216).
#[test]
fn a_cut_that_goes_through_a_hole_speaks() {
    use aitna_core::review::{review, Options, Tier};
    let hole = "cube((0.34, 0.44, 0.34)) ∖ (cube((0.1, 0.1, 3)) |> rotz(pi / 4))";
    for (cut, fits) in [
        ("bevel(edges(self, direction: (1, 0, 0)), radius: 0.16)", Some("0.1492")),
        ("round(edges(self, direction: (1, 0, 0)), radius: 0.16) |> rotx(1)", Some("0.1492")),
        ("bevel(edges(self, direction: (1, 0, 0)), radius: 0.149)", None),
        ("bevel(0.05)", Some("0.0411")), // the hole has a bevel too
        ("bevel(0.04)", None),
    ] {
        let src = format!("t = shape {{\n  let s = {hole}\n  part p = s |> {}\n}}\n", cut.replace("self", "s"));
        let prog = aitna_core::parse(&src).expect("the source parses");
        let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
        let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
        let out = review(&ir, body, Tier::Standard, &[], None, Options::default());
        let msg = out.advisories.iter().find(|a| a.code == "W-CUT-WIDE").map(|a| a.msg.as_str());
        assert_eq!(msg.is_some(), fits.is_some(), "{cut}: {msg:?}");
        assert!(fits.is_none_or(|f| msg.unwrap().contains(f)), "{cut}: {msg:?}");
    }
}
