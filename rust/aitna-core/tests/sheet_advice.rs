//! The advice of `W-ZFIGHT` for a flat sheet on a face (`review/sheet.rs`): each line that
//! it shows is a line of a program that the checker accepts and that has no such row.

use aitna_core::ast::StmtKind;
use aitna_core::review::{review, Motion, Options, Tier};

/// The `W-ZFIGHT` messages of `shape t`. The checker must accept the program.
fn rows(src: &str) -> Vec<String> {
    let prog = aitna_core::parse(src).expect("the source parses");
    let found: Vec<&str> = aitna_core::sem::check(&prog).iter().map(|d| d.code).collect();
    assert!(found.iter().all(|c| !c.starts_with("E-")), "{found:?} in\n{src}");
    let body = prog
        .iter()
        .find_map(|st| match &st.kind {
            StmtKind::Shape { name, body } if name == "t" => Some(body),
            _ => None,
        })
        .unwrap();
    let params = Default::default();
    let ir = aitna_core::compile::compile_static("t", body, src, None, &Default::default(), &prog).unwrap();
    let resolver = Default::default();
    let motion = Motion {
        reads: None,
        shape: "t", body, src, source: None, params: &params, program: &prog, base_dir: None,
        resolver: &resolver,
    };
    review(&ir, body, Tier::Standard, &[], Some(&motion), Options::default())
        .advisories
        .into_iter()
        .filter(|a| a.code == "W-ZFIGHT")
        .map(|a| a.msg)
        .collect()
}

const FACE: &str = "(planar(normal: (0, 0, 1)) on base)";

fn program(part: &str, seat: &str, rest: &str) -> String {
    format!("t = shape {{\n  part base = cube((1, 1, 0.2))\n  {part}\n  {seat}\n  {rest}\n}}\n")
}

/// The text in the `k`-th pair of back quotes.
fn quoted(msg: &str, k: usize) -> &str {
    msg.split('`').nth(2 * k + 1).unwrap_or_else(|| panic!("no line {k} in {msg}"))
}

#[test]
fn a_sheet_on_a_face_becomes_a_decal() {
    let paint = "finish b with:material(base_colour: (0.8, 0.1, 0.1))";
    for (shape, seat) in [
        ("disc(0.3)", format!("attach b to:{FACE} at:(0.5, 0.5)")),
        ("quad(0.3, 0.1)", format!("attach b to:({FACE} @ (0.3, 0.6))")),
    ] {
        for rest in [paint, ""] {
            let msgs = rows(&program(&format!("part b = {shape}"), &seat, rest));
            let msg = &msgs[0];
            assert!(msg.contains("paint it on the face"), "{msg}");
            // `part`, the mark, `attach`, then the finish that stays or the one to add
            assert!(quoted(msg, 3).starts_with("finish b with:"), "{msg}");
            let after = program(quoted(msg, 1), "", quoted(msg, 3));
            assert!(after.contains(&format!("surface b = {shape} on")), "{after}");
            assert_eq!(rows(&after), Vec::<String>::new(), "{after}");
        }
    }
}

/// Each flat shape gets the same treatment, and not only a circle.
#[test]
fn each_flat_shape_becomes_a_decal() {
    let seat = format!("attach b to:{FACE} at:(0.5, 0.5)");
    for (shape, mark) in [
        ("ngon(6, 0.3)", "ngon(6, 0.3)"),
        ("annulus(0.1, 0.2)", "annulus(0.1, 0.2)"),
        ("polygon([(0, 0), (0.3, 0), (0, 0.2)])", "polygon([(0, 0), (0.3, 0), (0, 0.2)])"),
        ("fill(rect(0.3, 0.2))", "fill(rect(0.3, 0.2))"),
        ("quad(0.2) ∪ disc(0.15)", "(quad(0.2) ∪ disc(0.15))"),
        ("quad(0.4) ∖ disc(0.1)", "(quad(0.4) ∖ disc(0.1))"),
        ("quad(0.1, 0.3) |> rotz(30°)", "(quad(0.1, 0.3) |> rotz(30°))"),
        ("disc(0.1) |> move((0.2, 0.1, 0))", "(disc(0.1) |> move((0.2, 0.1, 0)))"),
    ] {
        let msg = &rows(&program(&format!("part b = {shape}"), &seat, ""))[0];
        let line = quoted(msg, 1);
        assert!(line.starts_with(&format!("surface b = {mark} on")), "{msg}");
        let after = program(line, "", quoted(msg, 3));
        assert_eq!(rows(&after), Vec::<String>::new(), "{after}");
    }
}

/// An `attach` lays a part along the axes of the face, and a mark stands upright. On two walls of
/// a box these differ by half a turn, and the line says so.
#[test]
fn a_decal_lies_where_the_sheet_was() {
    for (n, turn) in [("(1, 0, 0)", ""), ("(-1, 0, 0)", "180°"), ("(0, 1, 0)", "180°"), ("(0, -1, 0)", "")] {
        let wall = format!("(planar(normal: {n}) on base)");
        let seat = format!("attach b to:{wall} at:(0.5, 0.5)");
        let tell = |shape: &str| rows(&program(&format!("part b = {shape}"), &seat, "")).remove(0);
        let msg = tell("polygon([(0, 0), (0.1, 0), (0, 0.05)])");
        let line = quoted(&msg, 1);
        assert_eq!(line.contains("rotz"), !turn.is_empty(), "{n}: {msg}");
        assert!(line.contains(turn), "{n}: {msg}");
        assert_eq!(rows(&program(line, "", quoted(&msg, 3))), Vec::<String>::new(), "{line}");
        // the half turn of a rectangle is the same rectangle
        assert!(!tell("quad(0.1, 0.05)").contains("rotz"), "{n}");
    }
}

#[test]
fn a_sheet_that_a_decal_cannot_replace_gets_a_thickness() {
    let on = |at: &str| format!("attach b to:{FACE} at:{at}");
    let glass = "finish b with:material(transmission: 1)";
    let rider = "part c = cube(0.1) |> move((0, 0, 0.05))\n  attach c to:(b @ center)";
    for (part, seat, rest) in [
        ("part b = disc(0.3)", on("(0.95, 0.5)"), ""),   // past the edge
        ("part b = disc(0.3)", on("(0.5, 0.5)"), glass), // see-through
        ("part b = disc(0.3)", on("(0.5, 0.5)"), rider), // another part stands on it
        // no mark has this shape, because it has no exact outline
        ("part b = disc(0.1) |> offset(0.05)", on("(0.5, 0.5)"), ""),
        ("part b = quad(0.3, 0.1)", format!("{} roll:0.5", on("(0.5, 0.5)")), ""),
    ] {
        let msgs = rows(&program(part, &seat, rest));
        let line = quoted(&msgs[0], 0);
        assert!(line.contains("|> thicken("), "{}", msgs[0]);
        assert_eq!(rows(&program(line, &seat, rest)), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn two_solids_keep_the_common_advice() {
    let msgs = rows(&program("part b = cube((0.5, 0.5, 0.2)) |> move((0.4, 0, 0))", "", ""));
    assert!(!msgs.is_empty() && msgs.iter().all(|m| m.ends_with("or trim with a boolean.")), "{msgs:?}");
}
