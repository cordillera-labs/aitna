//! `bounds(s)`: the exact box of a shape, or an error that says why there is none.
//!
//! `bounds.json` has cases that a person can check by hand. `aitna.test_bounds` reads it too.

use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::geo::Geo;
use aitna_core::{extent, realize};
use serde_json::Value;

fn build(src: &str) -> Result<aitna_core::ir::AssetIR, String> {
    let prog = aitna_core::parse(src).map_err(|e| e.message())?;
    let errors: Vec<_> = aitna_core::sem::check(&prog).into_iter().filter(|d| d.code.starts_with("E-")).collect();
    assert!(errors.is_empty(), "{src}: {errors:?}");
    let (name, body) = prog
        .iter()
        .rev()
        .find_map(|s| match &s.kind {
            StmtKind::Shape { name, body } => Some((name, body)),
            _ => None,
        })
        .unwrap();
    aitna_core::compile::compile_static_in(name, body, src, None, &Default::default(), &prog, Some(Path::new(".")))
}

fn mesh_box(g: &Value) -> ([f64; 3], [f64; 3]) {
    let m = realize::realize_value(g).unwrap().unwrap();
    let f = |k: usize, up: bool| {
        let all = m.pos.iter().map(|p| p[k]);
        if up { all.fold(f64::NEG_INFINITY, f64::max) } else { all.fold(f64::INFINITY, f64::min) }
    };
    ([0, 1, 2].map(|k| f(k, false)), [0, 1, 2].map(|k| f(k, true)))
}

#[test]
fn the_box_is_exact_and_a_refusal_names_the_repair() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("bounds.json")).unwrap();
    for c in &cases {
        let shape = c["shape"].as_str().unwrap();
        let src = format!("t = shape {{\n  let nut = prism(6, 0.5, 1)\n  let s = {shape}\n  part p = bounds({shape})\n  part q = bounds(s)\n}}\n");
        if let Some(why) = c["check"].as_str() {
            let prog = aitna_core::parse(&src).unwrap();
            let errors: Vec<_> =
                aitna_core::sem::check(&prog).into_iter().filter(|d| d.code.starts_with("E-")).collect();
            assert!(!errors.is_empty() && errors.iter().all(|d| d.code == "E-SORT" && d.msg.contains(why)), "{shape}: {errors:?}");
            continue;
        }
        let built = build(c["source"].as_str().unwrap_or(&src));
        if let Some(says) = c["says"].as_array() {
            let why = built.expect_err(shape);
            for word in says {
                assert!(why.contains(word.as_str().unwrap()), "{shape}: {why}");
            }
            continue;
        }
        let ir = built.unwrap_or_else(|e| panic!("{shape}: {e}"));
        for part in ir.parts.iter().filter(|p| p.id == "p" || p.id == "q") {
            let (lo, hi) = mesh_box(&part.geo);
            for k in 0..3 {
                let want = (c["min"][k].as_f64().unwrap(), c["max"][k].as_f64().unwrap());
                assert!((lo[k] - want.0).abs() < 1e-12 && (hi[k] - want.1).abs() < 1e-12, "{shape}: {lo:?} {hi:?}");
            }
        }
    }
}

/// The box is a box: its faces, its edges and its places work, and its size reaches another part.
#[test]
fn the_faces_and_the_edges_of_the_box_have_names() {
    let ir = build(
        "t = shape {
  let a = cyl(0.1, 1) |> rotx(0.5)
  let box1 = bounds(a)
  let top: Surface = planar(normal: (0, 0, 1)) on box1
  let front: Surface = planar(normal: (0, -1, 0)) on box1
  let edge = (∂ top) ∩ (∂ front)
  part base = a
  part rail = sweep(disc(0.01)) along edge
  part knob = cyl(0.02, 0.1)
  attach knob to: (top @ center)
}
",
    )
    .unwrap();
    let part = |id: &str| ir.parts.iter().find(|p| p.id == id).unwrap();
    let (lo, hi) = mesh_box(&part("rail").geo);
    assert!((hi[0] - lo[0] - 0.2).abs() < 0.03, "the edge runs along x: {lo:?} {hi:?}");
    let top = 0.5 * 0.5f64.cos() + 0.1 * 0.5f64.sin();
    let (lo, hi) = mesh_box(&part("knob").geo);
    assert!(((lo[2] + hi[2]) / 2.0 - top).abs() < 1e-12, "{lo:?} {hi:?}");
}

/// A param of the shape reaches the box, and an empty shape has an empty box.
#[test]
fn the_box_of_nothing_is_nothing() {
    let ir = build("t = shape {\n  part p = cube(1)\n  part q = cube(1) ∪ bounds(group([]))\n}\n").unwrap();
    assert_eq!(mesh_box(&ir.parts[1].geo), ([-0.5; 3], [0.5; 3]));
}

/// `∅` that a boolean leaves follows the laws of `∅`: `∅ ∩ x` and `∅ ∖ x` gave `x` (found by the law
/// below).
#[test]
fn a_boolean_with_an_empty_boolean() {
    let far = "(cube(1) ∩ (cube(1) |> move((5, 0, 0))))";
    let mesh = |e: &str| {
        let ir = build(&format!("t = shape {{\n  part p = {e}\n}}\n")).unwrap();
        realize::realize_value(&ir.parts[0].geo).unwrap().filter(|m| !m.tris.is_empty()).is_some()
    };
    for (e, solid) in [
        (format!("{far} ∩ cube(0.5)"), false),
        (format!("cube(0.5) ∩ {far}"), false),
        (format!("{far} ∖ cube(0.5)"), false),
        (format!("cube(0.5) ∖ {far}"), true),
        (format!("{far} ∪ cube(0.5)"), true),
    ] {
        assert_eq!(mesh(&e), solid, "{e}");
    }
}

/// Random booleans of turned solids: a proven box is that of the mesh, up to its chords.
#[test]
fn a_proven_box_is_the_box_of_the_mesh() {
    let mut seed = 7u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let (mut proven, mut all) = (0, 0);
    for _ in 0..240 {
        let mut solid = |turns: &[&str]| {
            let (a, b, c) = (0.2 + next() * 0.5, 0.2 + next() * 0.5, 0.2 + next() * 0.5);
            let s = match (next() * 6.0) as usize {
                0 => format!("cube(({a}, {b}, {c}))"),
                1 => format!("cyl({a}, {b})"),
                2 => format!("prism({}, {a}, {b})", if a < 0.45 { 5 } else { 6 }),
                3 => format!("sphere({a})"),
                4 => format!("extrude(annulus({}, {a}), {b})", a / 2.0),
                _ => format!("extrude(quad({a}, {b}) ∖ disc({}), {c})", a / 4.0),
            };
            let turn = turns.get((next() * turns.len() as f64) as usize).unwrap_or(&"rotz");
            let off = if turns.is_empty() { 0.0 } else { 0.6 };
            let (x, y, z) = ((next() - 0.5) * off, (next() - 0.5) * off, next() * 0.4 - 0.2);
            format!("({s} |> {turn}({}) |> move(({x}, {y}, {z})))", next() * 3.0)
        };
        // on one axis, on parallel axes, and turned
        let turns: &[&str] = [&[][..], &["rotz"], &["rotx", "roty", "rotz"]][all % 3];
        let (a, b, c) = (solid(turns), solid(turns), solid(turns));
        let op = ["∪", "∩", "∖"];
        let src = format!(
            "t = shape {{\n  part p = ({a} {} {b}) {} {c}\n}}\n",
            op[(next() * 3.0) as usize],
            op[(next() * 3.0) as usize]
        );
        let ir = build(&src).unwrap();
        let g: Geo = serde_json::from_value(ir.parts[0].geo.clone()).unwrap();
        let Ok(mesh) = realize::realize_value(&ir.parts[0].geo) else { continue };
        all += 1;
        let Ok(got) = extent::bounds(&g) else { continue };
        proven += 1;
        match (got, mesh.filter(|m| !m.tris.is_empty())) {
            (Some((lo, hi)), Some(_)) => {
                let m = mesh_box(&ir.parts[0].geo);
                for k in 0..3 {
                    // the kernel has 48 chords round a circle of 0.7: 1.5 mm, and more where a cut is oblique
                    assert!((lo[k] - m.0[k]).abs() < 0.01 && (hi[k] - m.1[k]).abs() < 0.01, "{src}{lo:?} {hi:?}\n{m:?}");
                }
            }
            (None, None) => {}
            (got, _) => panic!("{src}{got:?} and the mesh do not agree on what is empty"),
        }
    }
    eprintln!("{proven} of {all}");
    assert!(all > 180 && proven * 2 > all, "{proven} of {all}");
}

/// A `round` and a `bevel` fill an inside edge, so a small solid near the edge can be inside the
/// fill. A proof that reads the sharp walls alone is wrong there.
#[test]
fn a_fill_takes_a_solid_near_an_inside_edge() {
    let mut seed = 11u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let (mut proven, mut all) = (0, 0);
    for i in 0..120 {
        let cut = ["round", "bevel"][i % 2];
        let (w, turn) = (0.02 + next() * 0.06, (next() - 0.5) * 1.2);
        // the inside edge of the two walls is at x = -0.3, z = 0.1
        let (x, z) = (next() * 0.3 - 0.31, next() * 0.3 + 0.09);
        let (a, b) = (0.01 + next() * 0.06, 0.01 + next() * 0.06);
        let src = format!(
            "t = shape {{\n  let wall = cube((0.2, 1, 1)) |> roty({turn}) |> move((-0.4, 0, 0.4))\n  let bit = \
             cube(({a}, 0.1, {b})) |> move(({x}, 0, {z}))\n  part p = bit ∖ ((cube((1, 1, 0.2)) ∪ wall) |> {cut}({w}))\n}}\n"
        );
        let ir = build(&src).unwrap();
        let g: Geo = serde_json::from_value(ir.parts[0].geo.clone()).unwrap();
        let Ok(mesh) = realize::realize_value(&ir.parts[0].geo) else { continue };
        all += 1;
        let Ok(got) = extent::bounds(&g) else { continue };
        proven += 1;
        assert_eq!(got.is_some(), mesh.is_some_and(|m| !m.tris.is_empty()), "{src}{got:?}");
        if let Some((lo, hi)) = got {
            let m = mesh_box(&ir.parts[0].geo);
            for k in 0..3 {
                assert!((lo[k] - m.0[k]).abs() < 1e-3 && (hi[k] - m.1[k]).abs() < 1e-3, "{src}{lo:?} {hi:?}\n{m:?}");
            }
        }
    }
    eprintln!("{proven} of {all}");
    assert!(all > 90 && proven * 5 > all, "{proven} of {all}");
}

/// Random boards and rods that a path bends. The mesh has chords of the path, so its box is a little
/// smaller on the outside.
#[test]
fn the_box_of_a_bent_solid_is_that_of_its_mesh() {
    let mut seed = 3u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let (mut proven, mut all) = (0, 0);
    for i in 0..120 {
        let way = match i % 4 {
            0 => format!("arc((0, 0, 0), {}, {}, {})", 0.8 + next(), next(), 1.5 + 2.0 * next()),
            1 => format!("catmull([(0, 0, 0), (1, {0}, 0), (2, {1}, 0), (3, 0.3, 0)])", next() - 0.5, next() - 0.5),
            2 => format!("catmull([(0, 0, 0), (1, 0, {0}), (2, 0, {1}), (3, 0, 0.3)])", next() - 0.5, next() - 0.5),
            _ => "elbow(from: (0, 0, 0), via: (1, 0, 0), to: (1, 1, 0), fillet: 0.4)".into(),
        };
        let (a, b, size) = (0.02 + next() * 0.06, 0.02 + next() * 0.06, 0.5 + next() * 0.9);
        let solid = match (next() * 5.0) as usize {
            0 => format!("cube((length(way) * {size}, {a}, {b}))"),
            1 => format!("cyl({a}, length(way) * {size}) |> roty(pi / 2)"),
            2 => format!("cube((length(way) * {size}, {a}, {b})) |> round({})", a.min(b) * 0.2),
            3 => format!("(cube((length(way) * {size}, {a}, {b})) ∖ cyl({}, 1))", a * 0.3),
            _ => format!("(cube((length(way) * {size}, {a}, {b})) ∪ cube((0.1, 0.02, 0.2)))"),
        };
        let (x, y) = (next() * 0.4 - 0.2, next() * 0.1 - 0.05);
        let up = ["", ", up: (0, 0, 1)", ", up: (0, 1, 0)"][(next() * 3.0) as usize];
        let src = format!(
            "t = shape {{\n  let way: Path = {way}\n  part p = {solid} |> move(({x}, {y}, 0)) |> bend(along: way{up}) |> rotx({}) \
             |> rotz({})\n}}\n",
            next(),
            next()
        );
        let Ok(ir) = build(&src) else { continue };
        let g: Geo = serde_json::from_value(ir.parts[0].geo.clone()).unwrap();
        let Ok(Some(_)) = realize::realize_value(&ir.parts[0].geo) else { continue };
        all += 1;
        let Ok(Some((lo, hi))) = extent::bounds(&g) else { continue };
        proven += 1;
        let m = mesh_box(&ir.parts[0].geo);
        for k in 0..3 {
            assert!((lo[k] - m.0[k]).abs() < 4e-3 && (hi[k] - m.1[k]).abs() < 4e-3, "{src}{lo:?} {hi:?}\n{m:?}");
        }
    }
    eprintln!("{proven} of {all}");
    assert!(all > 80 && proven * 2 > all, "{proven} of {all}");
}
