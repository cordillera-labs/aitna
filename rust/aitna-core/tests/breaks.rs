//! `break <parts> with: fracture(…)`: the pieces, their materials and their masses.

use aitna_core::ast::StmtKind;
use aitna_core::pieces::{broken, Piece};

/// The pieces of the first `break` of the last shape of `src`.
fn pieces(src: &str) -> Result<Vec<Piece>, String> {
    let prog = aitna_core::parse(src).expect(src);
    let StmtKind::Shape { name, body } = &prog.last().unwrap().kind else { panic!("a shape") };
    let ir = aitna_core::compile::compile_static(name, body, src, None, &Default::default(), &prog)?;
    broken(&ir, None).remove(0).pieces
}

const MATS: &str = "  let pine = material(density: 500, base_colour: (0, 0, 1))\n  let steel = material(density: 7850, base_colour: (0, 1, 0))\n  \
                    let paint = material(base_colour: (1, 0, 0))\n";

fn shape(rest: &str) -> String {
    format!("s = shape {{\n{MATS}{rest}}}\n")
}

fn mass(p: &[Piece]) -> f64 {
    p.iter().map(|p| p.body.unwrap().mass).sum()
}

fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() <= 1e-4 * want, "{what}: {got} is not {want}");
}

/// At `gap: 0` the pieces fill the parts, so their masses add up to the mass of the parts.
#[test]
fn the_masses_add_up() {
    let hollow = "cube(1) ∖ cube(0.9)";
    let crossed = "weld(cube((1, 0.2, 0.2)), cube((0.2, 1, 0.2)))";
    let row = "linear(count: 3, offset: (1, 0, 0)) of { cube(0.5) }";
    for (what, solid, volume) in [
        ("box", "cube((1, 2, 3))", 6.0),
        ("hollow", hollow, 1.0 - 0.729),
        ("crossed", crossed, 0.08 - 0.008),
        ("row", row, 0.375),
    ] {
        for seed in 0..4 {
            let src = shape(&format!("  part a = {solid}\n  finish a with: pine\n  break a with: fracture(count: 9, seed: {seed})\n"));
            let p = pieces(&src).expect(what);
            assert!(p.len() > 4, "{what}: {} pieces", p.len());
            near(mass(&p), 500.0 * volume, what);
        }
    }
}

/// One set of cracks goes through all the parts of a list, and a piece has the mass of each.
#[test]
fn a_list_breaks_with_the_same_cracks() {
    let rest = "  part board = cube((1, 1, 0.1))\n  part plate = cube((1, 1, 0.1)) |> move((0, 0, 0.1))\n  finish board with: pine\n  \
                finish plate with: steel\n  break [board, plate] with: fracture(nx: 2, ny: 2)\n";
    let p = pieces(&shape(rest)).unwrap();
    assert_eq!(p.len(), 4);
    for one in &p {
        let names: Vec<&str> = one.fragments.iter().map(|f| f.part.as_str()).collect();
        assert_eq!(names, ["board", "plate"]);
        near(one.body.unwrap().mass, 0.025 * (500.0 + 7850.0), "one piece");
    }
}

/// An old face keeps its material. A face that the break makes shows the inside, also under a list.
#[test]
fn a_new_face_shows_the_inside() {
    let colour = |f: &aitna_core::pieces::Fragment, t: usize| f.mats.slots[f.mats.tri_slot[t] as usize].pbr["base_color"][2] == 1.0;
    for finish in ["finish a with: paint inside: pine", "finish a with: [paint, paint] inside: [pine]", "finish a with: pine\n  finish (faces(a)) with: paint"] {
        let array = if finish.contains('[') { "linear(count: 2, offset: (2, 0, 0)) of { cube(1) }" } else { "cube(1)" };
        let p = pieces(&shape(&format!("  part a = {array}\n  {finish}\n  break a with: fracture(count: 7, seed: 1)\n"))).unwrap();
        let (mut old, mut new) = (0, 0);
        for f in p.iter().flat_map(|p| &p.fragments) {
            for (t, source) in f.source.iter().enumerate() {
                assert_eq!(colour(f, t), source.is_none(), "{finish}: triangle {t}");
                *(if source.is_none() { &mut new } else { &mut old }) += 1;
            }
        }
        assert!(old > 10 && new > 10, "{finish}: {old} old and {new} new triangles");
    }
}

/// The pieces of a `fracture` with no `gap:` touch. A cut of them is the cut of each (AF-381).
#[test]
fn touching_pieces_can_be_cut() {
    let volume = |expr: &str| {
        let src = format!("s = shape {{\n  part a = {expr}\n}}\n");
        let prog = aitna_core::parse(&src).expect(&src);
        let StmtKind::Shape { name, body } = &prog[0].kind else { panic!() };
        let ir = aitna_core::compile::compile_static(name, body, &src, None, &Default::default(), &prog).expect(&src);
        aitna_core::realize::realize_value(&ir.parts[0].geo).unwrap_or_else(|e| panic!("{e}\n{src}")).unwrap().signed_volume()
    };
    for solid in ["cube((0.4, 0.3, 0.1))", "cube((0.4, 0.26, 0.036))"] {
        for seed in 0..12 {
            let shards = format!("({solid} |> fracture(dist: voronoi, count: 8, seed: {seed}) |> rotz(0.3))");
            for (cut, whole) in [("∖ cyl(0.05, 1)", "difference"), ("∩ cyl(0.12, 1)", "intersect")] {
                let want = volume(&format!("({solid} |> rotz(0.3)) {cut}"));
                near(volume(&format!("weld({shards}) {cut}")), want, whole);
                let twice = volume(&format!("(weld({shards}) {cut}) ∖ (cube(0.05) |> move((0.1, 0, 0)))"));
                near(twice, volume(&format!("(({solid} |> rotz(0.3)) {cut}) ∖ (cube(0.05) |> move((0.1, 0, 0)))")), "two cuts");
            }
        }
    }
}

/// A part that moves breaks where it is at rest, and the cracks do not depend on the pose.
#[test]
fn parts_that_move_against_each_other_do_not_break_together() {
    let rig = |brk: &str| {
        shape(&format!(
            "  part post = cube(1)\n  part lid = cube(1) |> move((0, 0, 1))\n  finish all with: pine\n  \
             joint h = hinge lid to: axis((0, 0, 1), (1, 0, 0)) -> open: angle in 0..1\n  break {brk} with: fracture(count: 3)\n"
        ))
    };
    let why = pieces(&rig("[post, lid]")).unwrap_err();
    assert!(why.contains("move against each other (`post`, `lid`)"), "{why}");
    near(mass(&pieces(&rig("lid")).unwrap()), 500.0, "the lid");
}
