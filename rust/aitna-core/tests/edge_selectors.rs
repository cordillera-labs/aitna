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
    // AF-393: the round rim of the bore is one edge, so no filter of a direction takes a piece
    // of it. It takes the four edges of the block, and the cut has the width of the text.
    for (d, l) in [("(1, 0, 0)", 0.68), ("(0, 1, 0)", 0.4), ("(0, 0, 1)", 0.7)] {
        check(&format!("holed |> bevel(edges(holed, direction: {d}), radius: 0.02)"), 4.0 * 0.0002 * l);
    }
    check("holed |> bevel(edges(holed, normal: (1, 0, 0)), radius: 0.02)", 2.0 * 0.0002 * (0.4 + 0.7) - 4.0 * 0.02f64.powi(3) / 3.0);
    // `planar` names the outermost face: the top of the step, and not the shoulder
    let (w, l) = (0.05, 0.4);
    check(&format!("stepped |> bevel(∂ (planar(normal: (0, 0, 1)) on stepped), radius: {w})"), 4.0 * w * w / 2.0 * l - 4.0 * w * w * w / 3.0);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The message of `code` in the review of `t`, whose part is `part`.
fn advisory(code: &str, lets: &str, part: &str) -> Option<String> {
    use aitna_core::review::{review, Options, Tier};
    let src = format!("t = shape {{\n  {lets}\n  part p = {part}\n}}\n");
    let prog = aitna_core::parse(&src).expect("the source parses");
    let StmtKind::Shape { body, .. } = &prog[0].kind else { panic!("a shape") };
    let ir = compile_static("t", body, &src, None, &BTreeMap::new(), &prog).unwrap();
    let out = review(&ir, body, Tier::Standard, &[], None, Options::default());
    out.advisories.into_iter().find(|a| a.code == code).map(|a| a.msg)
}

/// `W-CUT-MISS`: two cuts in a chain whose edges meet, and two whose edges do not (AF-219).
#[test]
fn a_cut_of_an_edge_that_is_gone_speaks() {
    let edge = |a: &str, b: &str| format!("((∂ (planar(normal: {a}) on s)) ∩ (∂ (planar(normal: {b}) on s)))");
    let brow = edge("(0, 0, 1)", "(0, -1, 0)");
    let said = |second: &str| {
        advisory("W-CUT-MISS", "let s = cube(1)", &format!("s |> bevel({brow}, radius: 0.1) |> round({second}, radius: 0.05)"))
    };
    assert!(said(&edge("(1, 0, 0)", "(0, -1, 0)")).is_some_and(|m| m.contains("1 of the 1")));
    assert_eq!(said(&edge("(0, 0, -1)", "(0, 1, 0)")), None);
}

/// `W-CUT-NARROW`: the width that is built, and where the limit is. The slab is too thin for the
/// cut, and that is the shape. The slot has room, and the cut stops at a facet of its end.
#[test]
fn a_cut_that_is_built_narrower_speaks() {
    let slot = "hull(disc(0.1) ∪ (disc(0.1) |> move((0.4, 0, 0)))) |> extrude(0.2)";
    let handle = "cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.2)) |> move((0.15, 0, 0)))";
    let pipes = "cyl(0.1, 0.3) ∪ (cyl(0.05, 0.4) |> rotx(pi / 2))";
    let notch = "cyl(0.1, 0.2) ∖ (cube((0.3, 0.05, 0.4)) |> move((0.15, 0.003, 0)))";
    // the wall beside the slot is 0.0135 thick (AF-424)
    let channel = "cube((0.293, 0.054, 0.29)) ∖ box((-0.293, -0.0135, -0.0725), (0.293, 0.0135, 0.29))";
    for (solid, cut, built, kernel) in [
        (channel, "round(0.0137)", Some("0.006750"), false),
        (channel, "round(0.0067)", None, false),
        ("cube((1, 1, 0.06))", "bevel(0.05)", Some("0.03000"), false),
        ("cube((1, 1, 0.06))", "bevel(0.0305)", None, false), // 1.6 %
        ("cube((1, 1, 0.06))", "bevel(0.03)", None, false),
        ("cyl(0.1, 1)", "round(0.15)", Some("0.09978"), false), // the whole cap vanishes
        (slot, "bevel(0.05)", None, false),
        (handle, "bevel(0.01)", None, false), // the cut passes the facet (AF-310)
        (notch, "bevel(0.01)", None, false),
        (pipes, "round(0.01)", None, false), // the outline of a whole wall moves (AF-312)
        (pipes, "round(0.09)", Some("0.04989"), false), // the small pipe has a radius of 0.05
    ] {
        let msg = advisory("W-CUT-NARROW", &format!("let s = {solid}"), &format!("s |> {cut}"));
        assert_eq!(msg.is_some(), built.is_some(), "{solid} {cut}: {msg:?}");
        let Some(msg) = msg else { continue };
        assert!(built.is_none_or(|b| msg.contains(b)), "{solid} {cut}: {msg}");
        assert_eq!(msg.contains("The kernel causes"), kernel, "{solid} {cut}: {msg}");
        let edge = "the edge at (-0.5, -0.5, 0) is only 0.06000 long";
        assert_eq!(msg.contains(edge), solid.contains("0.06"), "{solid} {cut}: {msg}");
    }
}

/// `W-CUT-WIDE` on a face with one outline (AF-312). The corner of the bar is 0.0009 from the
/// end of a facet of the hub, and that facet goes on above and below the bar. A cut of all the
/// edges moves the outline of the whole hub. A cut of the edges along Z alone ends at edges that
/// stay sharp, and there the outline of each facet moves.
#[test]
fn a_cut_that_folds_a_face_speaks() {
    let bar = |h: &str, cut: &str| {
        advisory("W-CUT-WIDE", &format!("let s = cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, {h})) |> move((0.15, 0, 0)))"), cut)
    };
    let msg = bar("0.12", "s |> round(edges(s, direction: (0, 0, 1)), radius: 0.01)").expect("the cut folds the hub");
    assert!(msg.contains("corner at (0.0968, ") && msg.contains("room for 0.000899"), "{msg}");
    assert!(bar("0.12", "s |> round(edges(s, direction: (0, 0, 1)), radius: 0.00091)").is_some());
    assert_eq!(bar("0.12", "s |> round(0.01)"), None);
    // the two repairs of the message, and a bar that is as high as its hub
    assert_eq!(bar("0.12", "s |> round(edges(s, direction: (0, 0, 1)), radius: 0.00089)"), None);
    assert_eq!(bar("0.2", "s |> round(0.01)"), None);
    let each = "(cyl(0.1, 0.2) |> round(0.01)) ∪ (cube((0.3, 0.05, 0.12)) |> round(0.01) |> move((0.15, 0, 0)))";
    assert_eq!(bar("0.12", each), None);
}

/// `W-CUT-WIDE` and the width that it names (AF-216).
#[test]
fn a_cut_that_goes_through_a_hole_speaks() {
    let hole = "cube((0.34, 0.44, 0.34)) ∖ (cube((0.1, 0.1, 3)) |> rotz(pi / 4))";
    for (cut, fits) in [
        ("bevel(edges(self, direction: (1, 0, 0)), radius: 0.16)", Some("0.1492")),
        ("round(edges(self, direction: (1, 0, 0)), radius: 0.16) |> rotx(1)", Some("0.1492")),
        ("bevel(edges(self, direction: (1, 0, 0)), radius: 0.149)", None),
        ("bevel(0.05)", None), // the kernel builds the width that fits
    ] {
        let msg = advisory("W-CUT-WIDE", &format!("let s = {hole}"), &format!("s |> {}", cut.replace("self", "s")));
        assert_eq!(msg.is_some(), fits.is_some(), "{cut}: {msg:?}");
        assert!(fits.is_none_or(|f| msg.as_ref().unwrap().contains(f)), "{cut}: {msg:?}");
    }
    // a cut of all the edges: the hole has a bevel too
    let msg = advisory("W-CUT-NARROW", &format!("let s = {hole}"), "s |> bevel(0.05)").expect("no room");
    assert!(msg.contains("built 0.0411") && msg.contains("has no room for more"), "{msg}");
    assert_eq!(advisory("W-CUT-NARROW", &format!("let s = {hole}"), "s |> bevel(0.04)"), None);
}
